# Spline — install

Spline is a standalone native Rust Spotify desktop client for macOS, Windows,
and Linux. It uses eframe/egui on wgpu, and spotify-player is the reference for
the player backend. A smaller legacy option restyles the official Spotify
desktop window through Spicetify; see [Spicetify option](#spicetify-option).

## Spline desktop app

Spline is a native app in one process. It has no webview and no dependency on
the Spotify desktop client. The real Spotify backend is the default: Spline
opens a sign-in gate and connects with OAuth PKCE. A bundled demo library is
available with `--demo` or `SPLINE_BACKEND=mock`. **v0.2.4 requires re-login
because the old client ID is blocked by Spotify. Your playback sign-in is
kept; sign in once to reconnect Web API.** Since about 22 Dec 2026, Spotify
gives a permanent fake 429 on `api.spotify.com` for the old desktop client ID
`65b708073fc0480ea92a077233ca87bd`. Waiting cannot clear it. v0.2.4 splits the
OAuth clients: Web API uses the NCSPOT public client ID
`d420a117a32841c2b3474932e49fb54b` with redirect
`http://127.0.0.1:8989/ncspot_login`; streaming keeps the old client ID with
redirect `http://127.0.0.1:8989/login`. Tokens are stored under separate keys
(`spotify.web.token` for Web API and `spotify.oauth.token` for playback), and
an old token migrates to playback. Fresh installs run a sequential combined
login; cancel and sign-out clear both. v0.2.5 fixed a real macOS OAuth callback
race. v0.2.6 fixed the search backdrop, added async remote covers with disk
cache, and fixed playlist `tracks`/`items` parsing. v0.2.7 fixes playback:
`play_uri` plays directly through the local librespot engine (no Web API
device transfer, so no “Device not found”), local controls dispatch engine
commands, startup/shutdown is ordered and panic-safe, and audio-output
failures show a clear error instead of crashing. Library wire parsing is
null-tolerant and skips one bad item instead of failing the list. Search is centered and autofocused with a 160 ms debounce, results stay
visible while the next query runs, and a latest-wins worker queue drops stale
results. The left rail shows playlists on every route from cached/partial
library data. v0.2.8 fixes macOS playback crashes with a safe rodio/cpal
default-config audio sink (`audio_output.rs` + `SplineSink`; no preflight
probe or `supported_output_configs` scan), makes search native-like and
user-authenticated (every non-user filter uses user-token `searchDesktop`
when an sp_dc token exists, else Web API `/search` with the user OAuth token;
never anonymous `searchDesktop`; 60 s cache; 429 keeps the gate armed with no
fallback; rejected cookie gets a 30 s cooldown), fixes search error/button
overflow, opaque loading bleed, centered single-line inputs, wheel axis
routing, and settings/overlay blurred backdrops, and packages macOS as
`Spline.app` so no Terminal window opens. v0.2.9 fixes the macOS notification
application identity (set once at native init with a `__CFBundleIdentifier`
fallback; notifications only for real playing-track changes with dedupe) and
play start: playback loads contexts through the librespot Spirc context URI
(`from_context_uri` + `PlayingTrack::Uri`) without fetching full track lists
first, engine readiness waits for Spirc new/spawn/activate with error
propagation, background prewarm (`Backend::warm_playback`) and optimistic
player state are in place, Spirc task exit is monitored, and the UI shows
immediate Connecting/Buffering feedback plus a one-time real playback error
toast. v0.3.0 adds a persistent log file (`~/Library/Logs/Spline/spline.log`
on macOS, `~/.local/state/Spline/spline.log` on Linux,
`%LOCALAPPDATA%\Spline\logs\spline.log` on Windows; 2 MB rotation; mirrors
stderr) and Settings > Diagnostics with the log path, Copy log path, Copy
recent log, Open log folder, and playback status. It bridges librespot log
records, captures librespot WARN/ERROR into engine status, shows the full real
librespot load error for `PlayerEvent::Unavailable` (12 s toast with Copy
error plus a persistent error strip above the player bar with Retry, Copy
error, and dismiss), shows elapsed Connecting/Buffering seconds, and retries
a failed Spirc context load with resolved tracks via `PlayQueue` plus a 6 s
timeout fallback so loading clears on unavailable, stopped, end, or session
disconnect. v0.4.0 reduces Spotify rate limits: profile, Home, library (liked
tracks, playlists, albums, artists), playlist/track details, and search use
internal-first routing when internal access exists, with internal OAuth
bearer fallback wired from OAuth login and the sp_dc web cookie as the
first-party web token. Per-host rate-limit gates (Web API, internal, accounts,
lyrics) stop one host 429 from blocking other hosts. HTTP request logging
(host/status, 429 always warn, `SPLINE_LOG=debug` verbose), a GET response
cache with TTL, single-flight coalescing, mutation invalidation, a global
concurrency cap of 3 with 15 ms spacing, short `Retry-After` (<=1 s)
auto-retry, and context-only Spirc playback with zero Web API calls at play
start reduce request storms. The UI shows a live "Spotify rate limit — retry
in Ns" countdown, auto-retries once when the hold ends, disables Retry until
0, shows a one-time `web_cookie_hint` toast and Settings > Account > Advanced
account steps, and Settings > Diagnostics shows Web API token, internal API
status, rate-limit remaining, and last error source/host. v0.5.0 makes normal
operation internal-only like the official client: librespot session login5
Bearer plus keymaster client-token (automatic after login/prewarm; session-first
auth, sp_dc cookie only as fallback) over spclient and pathfinder/GraphQL.
Public `api.spotify.com/v1` is unreachable in production (`RealBackend`
`internal_only=true`; all internal call sites guarded; radio/autoplay internal).
Library, home, search, details, records, playlists, likes, mutations, recents,
devices, and transfer are internal; liked songs serve stale cache or defer
retry on 429; playback never shows or is blocked by rate-limit text. Per-host
gates are visible to the UI with a combined countdown and `retry_failed`
recovery; engine token refresh runs in the background with a generation guard;
metadata fallbacks are non-blocking; endpoints use bundle-current queries
(`libraryV3`, `fetchLibraryTracks`, `getAudiobooksMetadata`) with pagination.
The automatic sp_dc paste prompt is removed; the sp_dc notice is an optional
fallback, Diagnostics shows "Playback session (automatic)" plus separate sp_dc
cookie status, and playback errors are sanitized. Version 0.2.4 fixed
the permanent 429 root cause. Version 0.2.3 fixed
the 429 retry loop with a sticky hold and manual Retry. Version 0.2.2 fixed
the 429 retry stalls and blank loading screens and added loading skeletons.
Version 0.2.1 fixed the real backend worker prefetch-starvation bug. Version
0.2.0 added internal web-player discovery surfaces, optional user-cookie
features, queue edits, autoplay, fade controls, and encrypted cache tools.
See the limits below.

### Download

- macOS builds ship as `Spline.app` inside `spline-macos-universal.tar.gz`:
  extract, drag `Spline.app` to Applications, and open it. No Terminal window
  opens. The builds are unsigned; see Gatekeeper steps below.
- The website serves the platform builds directly from this domain. The main
  download buttons detect your OS in JavaScript (macOS is the default for unknown
  systems) and link to the same-origin files with the HTML `download` attribute.
Small direct links list all three platforms. The GitHub release is only the
secondary **Release notes** link.

| Platform | Direct file on spline.ennio.vip | CI source asset | Contents |
| --- | --- | --- | --- |
| macOS universal (Apple silicon + Intel) | `download/spline-macos-universal.tar.gz` | `spline-universal-apple-darwin.tar.gz` | `Spline.app` bundle (`Contents/MacOS/spline`) |
| Windows x64 | `download/spline-windows-x64.zip` | `spline-x86_64-pc-windows-msvc.zip` | `spline.exe` |
| Linux x64 | `download/spline-linux-x64.tar.gz` | `spline-x86_64-unknown-linux-gnu.tar.gz` | `spline` |
| Android | Optional CI artifact `spline-android` | `spline-android` | Unverified `.apk` |

- Direct URLs: `https://spline.ennio.vip/download/spline-macos-universal.tar.gz`,
  `https://spline.ennio.vip/download/spline-windows-x64.zip`, and
  `https://spline.ennio.vip/download/spline-linux-x64.tar.gz`.
- v0.5.0 keeps the same direct file names as v0.4.0. Until the v0.5.0 CI
  artifacts replace the v0.4.0 files in `site/download/` and `SHA256SUMS` is
  refreshed, the files currently served and the sizes/SHA-256 values in the
  table below are **v0.4.0 placeholders**. Do not treat the old `SHA256SUMS`
  as v0.5.0; refresh and verify after the v0.5.0 artifacts are attached.
  The macOS tar contains `Spline.app`, not the raw `spline` binary.
- File sizes: the page reads `Content-Length` on load and also shows the
  refreshed static values after the v0.5.0 files are attached. SHA-256
  checksums are published at `https://spline.ennio.vip/download/SHA256SUMS`.
  Verify a download with `sha256sum -c SHA256SUMS` on macOS/Linux or
  `Get-FileHash <file> -Algorithm SHA256` on Windows.

The table below records the v0.4.0 placeholder values. Replace it (and the
site size labels) with the v0.5.0 sizes and hashes after the new artifacts and
`SHA256SUMS` are attached.

| File | Bytes | Display size | SHA-256 |
| --- | ---: | --- | --- |
| `spline-macos-universal.tar.gz` | 23,772,705 | 22.7 MB | `02d445aab2dbcdf96a8fe869a4302260c17033e4171c7711b1f817883a5cae2a` |
| `spline-windows-x64.zip` | 12,367,444 | 11.8 MB | `09717eb38ee3153c77ed18b957926abfab1b7ef89fe5eae49f7a56fda446c772` |
| `spline-linux-x64.tar.gz` | 14,245,279 | 13.6 MB | `0fc252cf7a7bf349cdc9027b8cdd539bfd87de5418597f1b04637da224a4b615` |
| `SHA256SUMS` | 275 | — | v0.4.0 hashes above (refresh for v0.5.0) |

- The legacy Spicetify zip stays at `download/spline.zip` (version 0.1.0).
- Release notes: https://github.com/EnnioMrk/spline/releases/latest.

The Android job is optional and unverified. It runs only when the repository
variable `ENABLE_ANDROID` is `true`.

### Requirements

- macOS 11 or later, Windows x64, or Linux x64 desktop. The macOS archive
  contains `Spline.app` (universal Apple silicon + Intel).
- A Spotify account. Spotify Premium is needed for playback control and
  in-app streaming through librespot. To control another active Spotify Connect
  device instead of streaming in the app, set `SPLINE_SPOTIFY_STREAMING=0`.
- On Linux, ALSA, D-Bus, GTK 3, librsvg, xkbcommon, Wayland/X11, and XCB
  libraries. On Debian or Ubuntu, install these packages (they also supply the
  runtime libraries):

  ```bash
  sudo apt-get update
  sudo apt-get install -y \
    pkg-config libssl-dev \
    libasound2-dev libdbus-1-dev \
    libgtk-3-dev libxdo-dev librsvg2-dev \
    libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev \
    libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libudev-dev
  ```

  Use the equivalent development packages on other Linux distributions. For
  headless startup tests or screenshots, also install `xvfb`,
  `libgl1-mesa-dri`, `libegl1`, `libgles2`, and `mesa-vulkan-drivers`.
- macOS and Windows need no extra packages. They use system frameworks.

### Install and first launch

1. Extract the downloaded file for your system.
   - **macOS:** `tar -xzf spline-macos-universal.tar.gz` (CI asset name:
     `spline-universal-apple-darwin.tar.gz`). It contains `Spline.app`. Drag
     `Spline.app` to Applications (or leave it in `~/Downloads`), then open
     `Spline.app` like a normal app. No Terminal window opens. The optional
     CLI inside the bundle is `Spline.app/Contents/MacOS/spline` (for example
     with `--demo`). Do not double-click a raw `spline` file on macOS; Finder
     opens Terminal for it.
   - **Linux:** `tar -xzf spline-*.tar.gz`, then run `./spline`. If the file
     is not executable, run `chmod +x spline`.
   - **Windows:** extract the zip, then run `spline.exe`.
2. The builds are unsigned, so the operating system can ask you to confirm
   the first launch.
   - **macOS Gatekeeper:** if macOS blocks `Spline.app`, Control-click or
     right-click `Spline.app`, choose Open, and confirm. You can also approve
     it in System Settings > Privacy & Security > Open Anyway, or remove the
     quarantine flag with
     `xattr -dr com.apple.quarantine /Applications/Spline.app` (use
     `~/Downloads/Spline.app` if you did not move it). Do this only for a
     build you trust.
   - **Windows SmartScreen:** if Windows shows "Windows protected your PC",
     choose More info, then Run anyway.
   - **Linux:** install the packages from Requirements and confirm that ALSA
     audio works (`aplay -l`). PipeWire and PulseAudio provide ALSA
     compatibility.
3. Spline opens on the sign-in gate. Continue with Connect Spotify below, or
   start in demo mode.

### Connect Spotify

1. On the sign-in gate, choose **Connect Spotify**. Your browser opens the
   Spotify consent page.
2. Sign in and approve the requested scopes. For a fresh install, the browser
   runs the playback `/login` flow first, then the Web API `/ncspot_login`
   flow. The loopback listener accepts both paths on port 8989 and shows a
   confirmation page for each. Keep each browser page open until it confirms
   sign-in. The listener uses a blocking stream and reads the request headers
   in a loop, so a delayed or partial callback request is accepted. A bind
   error clears stale pending login state.
3. **After updating to v0.2.4, sign in once more for Web API.** An old stored
   token moves to the playback slot automatically, so playback credentials are
   kept; the Web API slot is empty until this sign-in. Only the
   `/ncspot_login` flow runs on upgrade.
4. Spline loads your profile, Home shelves, Browse, library, playlists, shows,
   audiobooks, and devices. The Web API refresh token is stored under
   `spotify.web.token`, and the playback token under `spotify.oauth.token` in
   Spline's secret store. Sign out deletes both tokens and the optional sp_dc
   cookie, and clears session caches. Login cancel clears pending flow state.

#### Default client IDs and your own Spotify Developer app

Spline uses two default public PKCE clients (no client secret is used):

- **Web API:** NCSPOT public client ID
  `d420a117a32841c2b3474932e49fb54b` with redirect URI
  `http://127.0.0.1:8989/ncspot_login`. Its scopes omit `user-personalized`.
- **Playback (librespot):** the desktop client ID
  `65b708073fc0480ea92a077233ca87bd` with redirect URI
  `http://127.0.0.1:8989/login`.

The old desktop client ID is blocked by Spotify on `api.spotify.com` (it
returns a permanent fake 429), so it is used for playback only. Spline never
sends a Web API token with that client ID.

If the default Web API client is rejected or you want your own app:

1. Open <https://developer.spotify.com/dashboard> and create an app.
2. Add the redirect URI `http://127.0.0.1:8989/login` to the app settings.
   The Web API default redirect for a custom client ID is `/login`; add
   `/ncspot_login` too if you set `SPLINE_SPOTIFY_REDIRECT_URI` to it.
3. Copy the Client ID (not the secret).
4. Launch Spline with the overrides:

   ```sh
   SPLINE_SPOTIFY_CLIENT_ID=your_client_id \
   SPLINE_SPOTIFY_REDIRECT_URI=http://127.0.0.1:8989/login \
   ./spline
   ```

A custom `SPLINE_SPOTIFY_CLIENT_ID` is supported for Web API. To replace the
playback client too, set `SPLINE_SPOTIFY_STREAMING_CLIENT_ID` and
`SPLINE_SPOTIFY_STREAMING_REDIRECT_URI`. The redirect URI in the environment
and the URI registered in the Spotify Developer app must match exactly. The
**Trouble signing in?** link on the gate shows the active redirect URIs and
tells you to sign in again after updating. If custom Web API and streaming
client IDs and redirects match a non-blocked app, one flow stores both tokens.

#### Stream in the app or control another device

- Default: Spline starts the integrated librespot player (default Connect
  device name `Spline`) and transfers playback to it. This needs Spotify
  Premium.
- `SPLINE_SPOTIFY_STREAMING=0`: Spline does not start the integrated player.
  Playback controls use the Spotify Web API against another active Spotify
  Connect device. Queue edits and other integrated-engine features are
  unsupported in this mode and return an honest error.
- Other options: `SPLINE_SPOTIFY_MARKET` (default `US`),
  `SPLINE_SPOTIFY_DEVICE_NAME` (default `Spline`), and
  `SPLINE_SPOTIFY_STORE` (secret store path). The full
  `SPLINE_SPOTIFY_*_BASE` endpoint override list is in
  https://github.com/EnnioMrk/spline/blob/main/app/docs/BACKEND.md.

### Optional user features and the sp_dc cookie

Some features use Spotify's internal web-player endpoints instead of the
public Web API. Browse, radio, playlist recommendations, related artists,
credits, user search/profiles, and the Now Playing panel use an anonymous
web-player token and work without a cookie. They are unofficial and can change
or be blocked.

The optional `sp_dc` web cookie unlocks user-scoped features:

- Friend Activity drawer tab (listening activity, 60 s polling, hide/show;
  kept in memory only, never written to disk).
- Follow and unfollow users and the followed-users list.
- Blend create, join, and leave. Blend changes your Spotify account.
- Account plan details in Settings > Account and native autoplay context
  (`context-resolve`; radio is the anonymous fallback).

#### How to copy sp_dc from a browser

Only do this on your own computer and Spotify account.

1. Open <https://open.spotify.com> in a desktop browser and sign in.
2. Open the browser developer tools (F12 or Inspect).
   - **Chrome, Edge, Brave, Chromium:** Application > Storage > Cookies >
     `https://open.spotify.com`. Find the cookie named `sp_dc` and copy its
     **Value**.
   - **Firefox:** Storage > Cookies > `https://open.spotify.com`. Find
     `sp_dc` and copy its Value.
   - **Safari:** Develop > Show Web Inspector > Storage > Cookies. Find
     `sp_dc` and copy its Value.
3. In Spline open **Settings > Account > Advanced account**, paste the value
   in the masked `sp_dc` field, and choose **Save**. The field accepts a bare
   value or a pasted `sp_dc=...` cookie line. Status changes to the signed-in
   user; the cookie is never shown again.
4. Choose **Clear** to remove the cookie, or sign out of Spotify (sign-out
   clears it and the cached user token).

Security notes:

- Treat `sp_dc` like a password. It grants access to your Spotify account.
  Never share it, paste it into issues or chat, or include it in a screenshot.
- Spline stores the cookie only in its secure store under the key
  `spotify.web.sp_dc` (default `$XDG_CONFIG_HOME/spline/secure-store.json`,
  mode 0600, or the `SPLINE_SPOTIFY_STORE` path). It is masked in the UI and
  never logged. The derived internal web token bundle is cached for up to 12 h
  under `$XDG_CACHE_HOME/spline/internal` (or `~/.cache/spline/internal`).
- The user-scoped internal endpoints are unofficial and can rotate or break.
  Production paths with a real cookie were not tested in the build sandbox.
- **Private session** has no supported API; Spline shows a documented note,
  not a fake toggle. **Jam** is not implemented.

### Demo mode

Use the bundled demo library with no Spotify account and no network:

```sh
./spline --demo
# or
SPLINE_BACKEND=mock ./spline
# or
SPLINE_DEMO=1 ./spline
```

On Windows, run `spline.exe --demo`. The demo library has 51 tracks, 6
artists, 8 albums, 4 playlists, shows, audiobooks, mock lyrics, and covers. It
is useful for trying Home, Browse, Search, Library, playlists, radio, credits,
profiles, users, friend activity, Blend, Now Playing, queue, fullscreen
lyrics, Local Files, Settings, and themes. `SPLINE_MOCK_SIGNED_OUT=1` starts
the mock backend at the sign-in gate.

### Features

- Home mixes and shelves; Browse categories, new releases, and browse pages;
  Search with 9 filters, centered autofocused input, 160 ms debounce, visible
  previous results while loading, fixed error/no-results layout where Try
  again fits the island, and a translucent blurred backdrop (the shell stays
  full opacity and the rail stays sharp); Library with 6 tabs.
- Native-style user-authenticated search: every non-user filter uses one
  user-token `searchDesktop` request when an sp_dc token is present, else Web
  API `/search` with the user OAuth token. Spline never sends anonymous
  `searchDesktop`. Results are cached for 60 s; a 429 stops without fallback
  and keeps the gate armed; a rejected cookie gets a 30 s cooldown.
- Settings and overlays use a blurred dimmed backdrop that keeps the app
  visible; all single-line inputs are vertically centered; vertical wheel
  scrolls the page and shelves scroll with shift+wheel, horizontal trackpad,
  or drag; loading states are opaque so content does not bleed through.
- Left rail playlists load on every route from cached or partial library data
  with wheel + inertia scrolling and placeholder covers. In the library error
  state the rail still shows available playlist rows.
- Library wire parsing treats JSON `null` sequence fields as empty and skips
  one bad playlist/track/album item instead of failing the whole list.
- Playback plays and controls directly through the local librespot engine
  (play/pause/resume/next/back/seek/volume/shuffle/repeat/queue), using one
  safe rodio/cpal default-config audio sink (`audio_output.rs` + `SplineSink`;
  no preflight probe or `supported_output_configs` scan), ordered shutdown,
  and clear errors instead of crashes.
- v0.2.9 playback loads contexts through the Spirc context URI for
  playlist/album/artist/show/audiobook and track+context without fetching full
  track lists first; engine readiness waits for Spirc new/spawn/activate with
  error propagation; background prewarm (`Backend::warm_playback`) and
  optimistic player state are in place; Spirc task exit is monitored; liked
  songs still resolve tracks; queue seeding uses the context snapshot. The UI
  shows immediate Connecting/Buffering in the player bar, fullscreen,
  miniplayer, and hover play buttons, and the worker surfaces real playback
  errors once as a toast.
- v0.2.9 macOS notifications set the application identity once at native init
  with a `__CFBundleIdentifier` fallback; notifications fire only for real
  playing-track changes with dedupe.
- v0.3.0 installs a global tracing subscriber before core starts (stderr info
  by default, `SPLINE_LOG=debug` for debug), bridges librespot log records,
  and captures librespot WARN/ERROR into engine status. A persistent log file
  (`~/Library/Logs/Spline/spline.log` on macOS,
  `~/.local/state/Spline/spline.log` on Linux,
  `%LOCALAPPDATA%\Spline\logs\spline.log` on Windows; 2 MB rotation) mirrors
  stderr. Settings > Diagnostics shows the log path, Copy log path, Copy
  recent log, Open log folder, and playback status (state, engine, last
  playback error).
- v0.3.0 playback errors show the full real librespot text in a 12 s toast
  with Copy error and in a persistent error strip above the player bar with
  Retry, Copy error, and dismiss; `PlayerEvent::Unavailable` reports the real
  load error instead of generic text; Connecting/Buffering labels show elapsed
  seconds. Context loads retry once with resolved tracks via `PlayQueue`
  (playlist/album/artist/show/audiobook/liked, single-track fallback) and use
  a 6 s timeout fallback; loading/buffering clears on unavailable, stopped,
  end, and session disconnect; `clear_error` runs before new loads. Core uses
  the streaming client ID explicitly, and sink parity was verified by code
  comparison with the fork `RodioSink` (live macOS behavior is still
  untested).
- v0.4.0 routes profile, Home, library (liked tracks, playlists, albums,
  artists), playlist/track details, and search through internal endpoints
  first when internal access exists (`searchDesktop` whenever internal access
  exists). Internal OAuth bearer fallback comes from OAuth login; the sp_dc
  web cookie stays the first-party web token. Per-host rate-limit gates (Web
  API, internal, accounts, lyrics) keep a 429 on one host from blocking other
  hosts. HTTP request logs include host/status, always warn on 429, show
  verbose output with `SPLINE_LOG=debug`, and report requests/sec. A GET
  response cache uses TTL, single-flight coalescing, and mutation
  invalidation; global concurrency is capped at 3 with 15 ms spacing; short
  `Retry-After` (<=1 s) auto-retries; playback stays context-only through
  Spirc with zero Web API calls at play start, and a 429 during playback
  defers while keeping the real librespot error.
- v0.4.0 rate-limit UX shows a live "Spotify rate limit — retry in Ns"
  countdown, auto-retries once when the hold ends, disables Retry until 0,
  and makes no request spam during the hold. A `web_cookie_hint` shows a
  one-time toast plus Open settings and an Advanced account notice with sp_dc
  paste steps. Diagnostics rows show Web API token, internal API status, rate
  limit remaining, and last error source/host.
- v0.5.0 routes all normal operation through internal Spotify endpoints like
  the official client: librespot session login5 Bearer plus real keymaster
  client-token (automatic after login/prewarm; session-first auth, sp_dc cookie
  only as fallback) over spclient and pathfinder/GraphQL. Public
  `api.spotify.com/v1` is unreachable in production (`internal_only=true`).
  Library, home, search, details, records, playlists, likes, mutations, recents,
  devices, and transfer use internal endpoints, including bundle-current
  queries (`libraryV3`, `fetchLibraryTracks`, `getAudiobooksMetadata`) with
  pagination. Liked songs serve stale cache or defer retry on 429; playback
  never shows or is blocked by rate-limit text; playback errors are sanitized.
  Per-host gates are visible to the UI with a combined countdown and
  `retry_failed` recovery; engine token refresh runs in the background with a
  generation guard; metadata fallbacks are non-blocking.
- v0.5.0 app removes the automatic sp_dc paste prompt; the sp_dc notice is
  marked optional fallback, and Settings > Diagnostics shows "Playback session
  (automatic)" plus separate sp_dc cookie status. `scripts/slow-server-check.sh`
  and `scripts/rate-limit-check.sh` stub internal endpoints and assert zero
  public Web API calls and smooth frames.
- Remote cover and artwork URLs (album, track, playlist, artist, user, show,
  episode, audiobook, and chapter art) load asynchronously through four
  workers, follow redirects, decode PNG/JPEG/WebP, resize to 512 px, and use a
  bounded memory and disk cache (128 files, 32 MiB). Raster data URIs decode;
  SVG data URIs and local files keep working. A failed cover stays a
  placeholder until restart.
- Playlist create, edit, reorder, cover upload, public/private visibility,
  link import, Recommended shelf, and remove from library.
- Album, artist, show, episode, and audiobook pages with chapters and resume
  state; related artists ("Fans also like" and Start radio); track radio;
  playlist recommendations; track credits dialog.
- User search (Users filter), public profiles with Follow/Unfollow, and a
  followed-users list.
- Now Playing side panel (About the artist, Credits, Next in queue, On tour,
  Merch, related videos); Friend Activity drawer; Blend create/join/leave;
  account plan card.
- librespot in-app streaming, Spotify Connect devices and transfer, queue
  drawer with remove/reorder/undo/clear while the integrated engine is active,
  autoplay toggle, fullscreen player with synced and word-timed lyrics from 4
  providers.
- Fade in/out 0-12 s (fade through silence, not overlapping crossfade).
- Local folder scan and local playback with play/pause, seek, volume, and
  progress.
- 6-band equalizer, normalize volume, gapless playback, speed control, audio
  cache folder, pause on device change, encrypted cache info, Clear cache,
  Keep Liked Songs cached prefetch, and offline state.
- OS media controls, media keys, tray, notifications, global hotkeys,
  miniplayer, Discord Rich Presence, single-instance forwarding, and dark and
  light themes.

For full details and limits, see https://github.com/EnnioMrk/spline and
`app/docs/INTERNAL-API.md`.

### Troubleshooting

- **Web API errors (429, sign-in) after updating from an older version:**
  v0.2.4 requires re-login because the old client ID is blocked by Spotify.
  Your playback sign-in is kept; sign in once to reconnect Web API. The old
  desktop client ID gets a permanent fake 429 on `api.spotify.com`; Spline now
  uses the NCSPOT Web API client and keeps the desktop client for playback.
- **Sign-in fails with `invalid_client` or the default client is rejected:**
  create your own Spotify Developer app as above and set
  `SPLINE_SPOTIFY_CLIENT_ID` and `SPLINE_SPOTIFY_REDIRECT_URI`, plus
  `SPLINE_SPOTIFY_STREAMING_CLIENT_ID` and
  `SPLINE_SPOTIFY_STREAMING_REDIRECT_URI` if you replace playback too.
- **Sign-in fails immediately after updating to v0.2.5:** make sure port 8989
  is free (the callback listener binds it) and start Connect Spotify again. A
  bind error clears stale pending login state. A delayed or partial browser
  callback is accepted on the blocking callback stream.
- **Sign-in fails with `invalid_grant` or the code expired:** restart the
  sign-in flow and finish it in the browser without waiting. Check that the
  system clock is correct.
- **Redirect URI error on Spotify:** register the exact URI printed on the
  gate. Defaults are `http://127.0.0.1:8989/ncspot_login` for Web API and
  `http://127.0.0.1:8989/login` for playback.
- **Sign out / reset login:** use Settings > Account or delete the secret
  store file below. Sign-out clears both OAuth tokens (`spotify.web.token` and
  `spotify.oauth.token`) and the optional sp_dc cookie.
- **No sound on Linux:** install ALSA (`libasound2`), check `aplay -l`, and
  confirm the output device. PipeWire and PulseAudio need their ALSA plugins.
- **Playback control returns an error or no active device:** Spotify Premium
  is required. Start a player or transfer to a Connect device. With
  `SPLINE_SPOTIFY_STREAMING=0`, Spline only controls an active device.
- **Internal feature error or Retry (Browse, radio, related artists, credits,
  profiles, user search, Now Playing):** these use Spotify's unofficial
  web-player persisted queries. They can be blocked on some networks or rotate
  with Spotify web-player builds. Choose Retry; a rotated query needs an
  updated Spline build. They are not public Web API endpoints.
- **sp_dc cookie rejected or user features empty:** copy a fresh `sp_dc` from a
  signed-in `open.spotify.com` browser session and save it again in Settings >
  Account > Advanced account. Clear removes it. Friend Activity polls every
  60 s and stays in memory only. User-scoped paths were not tested against
  production in the build sandbox.
- **Blend fails or is disabled:** Blend needs the optional sp_dc cookie. It
  creates or joins a shared playlist in your Spotify account; confirm the
  dialog before it changes the account.
- **Private session or Jam:** Private session has no supported API and shows a
  documented note, not a fake toggle. Jam is not implemented.
- **Queue edits are unavailable or show an error:** remove, reorder, undo,
  and clear work only while the integrated librespot engine is active. Remote
  mode (`SPLINE_SPOTIFY_STREAMING=0`) returns unsupported. Edits update a
  local queue overlay and push a best-effort Connect `set_queue`; live
  acceptance and sync with other Spotify clients are untested. The queue is
  not persisted across engine restarts.
- **Autoplay:** the toggle stops the running engine so the next play uses the
  new value. Queue-end autoplay uses radio as the anonymous fallback, or
  native `context-resolve` autoplay with an sp_dc cookie. Live queue-end
  playback is untested.
- **Fade in/out:** Fade in/out 0-12 s is a fade-through-silence envelope, not
  an overlapping crossfade. It fades in on track start and fades out over the
  last set time using track duration and position events. Audible timing on
  real hardware is untested.
- **Cache and offline:** the encrypted librespot cache speeds replay. Keep
  Liked Songs cached prefetches up to 20 tracks into the encrypted cache; it
  needs the running engine and a cache folder, and "accepted" means queued,
  not finished. Playback still needs network audio keys for every track.
  Offline streaming and offline downloads are not available; local files are
  the only offline-playable content. Clear cache removes encrypted files and
  keeps the cache folder (unsafe root/shallow/home/symlink paths are refused).
- **Search Users:** the Users filter uses the internal user search; the public
  Web API never sends a user search type. "All" requests tracks, artists,
  albums, playlists, shows, episodes, and audiobooks. Public Web API search
  pages by 10. If the internal endpoint rotates or is blocked, the filter
  shows an error with Retry.
- **Play next:** selecting Play next adds the track to the end of the queue and
  shows that it was queued at the end.
- **Playlist delete:** Spotify has no true delete for an owned playlist.
  Delete removes the playlist from your library.
- **Local file playback:** plays one file at a time. Next and previous show
  an error for local files. The EQ, speed, normalize, and fade chains do not
  apply to local playback.
- **Tray, hotkeys, media controls, or notifications are missing:** on Linux,
  these need a D-Bus session bus. The tray needs a StatusNotifierItem host.
  Global hotkeys need X11 (the crate does not support Wayland). Media controls
  need a working session bus. Set `SPLINE_DISABLE_NATIVE=1` to disable all
  native integrations.
- **Discord Rich Presence does not show:** it needs the Discord desktop app
  and `SPLINE_DISCORD_CLIENT_ID`, and is off by default.
- **Window fails to render on Linux:** install Mesa (`libgl1-mesa-dri`,
  `libegl1`, `libgles2`, `mesa-vulkan-drivers`). Try
  `SPLINE_DISABLE_EFFECTS=1` to skip the prism ribbon shader.
- **Rate limits:** Spline reads `Retry-After` through a shared gate for all
  network paths (Web API, internal, OAuth, and lyrics). After a long
  `Retry-After` the hold is sticky: the live countdown ends at `retry now`
  and a manual Retry button, with no automatic retry at 0 s. A failed probe
  backs off exponentially from 60 s up to 900 s (with margin and jitter). The
  player polls every 1 s while playing and every 10 s when idle; the queue
  polls every 20 s only while the queue or Now Playing view is visible.
- **Single instance:** a second launch sends a show request to the first
  window through local TCP port 47823 and exits.
- **Report a problem:**
  https://github.com/EnnioMrk/spline/issues

### Environment variables

| Variable | Meaning |
| --- | --- |
| `SPLINE_BACKEND=mock\|real` | Backend selection. Default `real`. |
| `--demo`, `SPLINE_DEMO=1` | Use the bundled demo library. |
| `SPLINE_SPOTIFY_CLIENT_ID` | Web API Spotify client ID (PKCE, no secret). Default NCSPOT `d420a117a32841c2b3474932e49fb54b`. |
| `SPLINE_SPOTIFY_REDIRECT_URI` | Web API OAuth redirect URI. Default `http://127.0.0.1:8989/ncspot_login`; with a custom client ID the default is `http://127.0.0.1:8989/login`. |
| `SPLINE_SPOTIFY_STREAMING_CLIENT_ID` | Playback (librespot) client ID. Default `65b708073fc0480ea92a077233ca87bd`. |
| `SPLINE_SPOTIFY_STREAMING_REDIRECT_URI` | Playback OAuth redirect URI. Default `http://127.0.0.1:8989/login`. |
| `SPLINE_SPOTIFY_STORE` | Secret store file path. |
| `SPLINE_COVER_CACHE` | Cover disk cache folder. Default `$XDG_CACHE_HOME/spline/covers` or `~/.cache/spline/covers` (128 files, 32 MiB cap). |
| `SPLINE_INTERNAL_SEARCH=0` | Disable internal search and force Web API `/search` with the user OAuth token. Default uses internal search (`searchDesktop`) with session-first auth (sp_dc fallback; 60 s cache). |
| `SPLINE_SPOTIFY_STREAMING=0` | Disable the integrated librespot player. |
| `SPLINE_SPOTIFY_MARKET` | Market code. Default `US`. |
| `SPLINE_SPOTIFY_DEVICE_NAME` | Connect device name. Default `Spline`. |
| `SPLINE_DISABLE_NATIVE=1` | Disable tray, media controls, notifications, hotkeys, Discord RPC, and single instance. |
| `SPLINE_DISCORD_CLIENT_ID` | Discord application ID for Rich Presence. |
| `SPLINE_THEME=dark\|light` | Start theme mode. |
| `SPLINE_DISABLE_EFFECTS=1` | Disable the wgpu prism ribbon shader. |
| `SPLINE_EXIT_AFTER_MS` | Exit after the given time in milliseconds (tests and screenshots). |
| `SPLINE_FRAME_LOG=1` | Print frame count, average, max, and over-100 ms stats on exit. |
| `SPLINE_LOG=debug` | Log level for the tracing subscriber; default is `info` on stderr and the persistent log file. |

### What was tested

Tested on Linux x64 with a headless Xvfb display:

- `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings` (default and stable),
  `cargo test --workspace` (323 tests pass), and
  `cargo build --release -p spline-app` all pass.
- Headless startup with `SPLINE_BACKEND=mock SPLINE_DISABLE_NATIVE=1
  SPLINE_EXIT_AFTER_MS=3000` exits with code 0 and renders the first frame.
- `scripts/slow-server-check.sh` passes against the v0.5.0 binary: with every
  internal backend response delayed by 2 s, settled UI frames stayed under
  100 ms (settled max 50.69 ms; 0 settled frames over 100 ms; home warmup max
  180.11 ms, library warmup max 86.81 ms), zero public Web API calls fired, and
  Home+Search and Library fetched only their route data.
- `scripts/rate-limit-check.sh` passes against the v0.5.0 binary: with a
  persistent internal 429 (`Retry-After: 59` for 71 s), the app made 2
  pathfinder profile requests (1 initial + 1 auto retry after the countdown
  ended), re-armed the hold, made no secondary requests, fired zero public Web
  API calls, and frames stayed under 100 ms (settled max 45.32 ms, 0 over
  100 ms).
- All 167 screenshots were regenerated from the v0.5.0 release binary on the
  mock demo library across scenes, themes, and window sizes (165 script scenes
  plus 2 harness PNGs). The About dialog shows Version 0.5.0. The scene set is
  the same as v0.4.0; updated v0.5.0 states are
  `settings-diagnostics-1440-dark.png`,
  `settings-diagnostics-1440-light.png`, `settings-diagnostics-1024-dark.png`
  (Playback session automatic, separate sp_dc cookie status, log path),
  `settings-account-advanced-*` (optional fallback sp_dc notice),
  `settings-about-1440-dark.png` (Version 0.5.0), and the earlier play-error,
  play-loading, search, library, and settings scenes.
- v0.5.0 tests cover internal-only routing with login5/keymaster session auth
  and sp_dc fallback, zero public Web API calls, internal library/home/search/
  details/records/mutations/recents/devices/transfer mapping and pagination
  (libraryV3, fetchLibraryTracks, getAudiobooksMetadata), liked-songs stale
  cache and 429 defer, sanitized playback errors with no rate-limit text,
  combined per-host gate countdown and retry_failed recovery, engine token
  refresh generation guard, non-blocking metadata fallbacks, removed automatic
  sp_dc prompt, optional fallback notice, and Diagnostics playback-session/
  sp_dc rows.
- v0.4.0 tests cover internal-first routing for profile, home, library,
  playlist/track details and search, internal OAuth bearer fallback, sp_dc
  first-party web token, per-host rate-limit gates, GET response cache TTL and
  single-flight coalescing, mutation invalidation, concurrency cap and spacing,
  short Retry-After auto-retry, zero Web API calls at play start, long 429
  fast-fail for non-playback reads, live countdown text, Retry disabled until
  0, one auto retry when the hold ends, and `web_cookie_hint` handling.
- v0.3.0 tests cover the tracing/log bridge and librespot log capture into
  engine status, Unavailable real error text, context-load retry with resolved
  tracks and timeout fallback, loading clear paths, log file path/rotation and
  redaction, Settings > Diagnostics rendering and copy actions, error toast
  and error strip actions, elapsed connecting time, and the app capture layer
  preserving the librespot root error selection.
- v0.2.9 playback tests cover Spirc context-URI load for all context kinds and
  track+context, engine readiness/error propagation, background prewarm,
  optimistic player state, playback_error reasons, Spirc task exit monitoring,
  liked-songs track resolution, queue seeding, Connecting/Buffering UI states,
  one-time real playback error toast, notification application-id fallback,
  and playing-track-change dedupe.
- Cover tests use a local HTTP server and prove async fetch, redirects,
  user-agent, 8 MiB cap, PNG/JPEG/WebP decode, 512 px resize, memory and disk
  cache hits, failure placeholder without a retry storm, and raster data URIs.
  Live Spotify image CDN fetch is not tested in this sandbox. A failed cover
  stays a placeholder until restart.
- Playlist parsing tests cover `tracks`-only, `items`-only, and both-present
  responses plus all library tab results, so a page with both keys no longer
  fails with a duplicate-field error.
- OAuth tests cover legacy token migration to playback, rejection of the
  blocked client ID on Web API, separate login and refresh client IDs and
  redirects, authorize URLs, callback paths, combined fresh-install and
  upgrade flows against a local OAuth server, cancel clearing pending flow
  state, Web API refresh failure that keeps the playback token, blocking
  callback reads with partial requests, and clearing pending state on bind
  errors. Test isolation no longer uses fixed port 8989 and no longer flakes
  on callback timing. Live browser login is not tested in this sandbox.
- The real backend, OAuth PKCE flow, token refresh, Web API request mapping,
  paging, rate-limit handling, playlist mutations, shows, audiobooks, lyrics
  parsers, local folder scan, local decode, DSP/fade, queue overlay with a fake
  engine, autoplay selection, cache/prefetch planning and guards, and internal
  endpoint request/response mapping are covered by tests against local mock
  HTTP fixtures and demo files.
- Anonymous live probes succeeded at build time for the internal token mint,
  browseAll, related artists, track credits, user search, user profile,
  inspired-by/radio mix, and playlist extender. Captured responses are used in
  local-server tests. These endpoints are unofficial and can change.

Not tested in the build sandbox:

- Live Spotify login, real internal writes, and librespot audio streaming (no
  Spotify credentials and no audio device were available). Login still uses
  Spotify OAuth (`accounts.spotify.com`) to get the streaming credential, not
  `api.spotify.com`. Live Spotify response shapes for internal endpoints and
  persisted query hashes are untested in this sandbox; the new s36/s38/s42
  fixtures are synthetic and handcrafted from documented shapes, not recorded
  captures. The check scripts do not exercise the librespot bridge path.
- Real macOS/CoreAudio playback and audible device output, real Connect
  device registration, the macOS notification picker/`use_default` identity
  path, and live track search latency/shapes. The root cause of the macOS
  `Unavailable` playback failure that v0.3.0 targets is not confirmed live
  (the hypothesis is a librespot track loader failure — metadata/CDN/audio
  key/decoder — or the Spirc context path versus a reference Web API play);
  the new log and real error text are needed to confirm it. Some core
  `eprintln!` lines remain on stderr only and do not go to the log file. Real
  sp_dc user-token `searchDesktop` responses and real 429/cookie-cooldown
  behavior are also untested. One sign-in after v0.2.4 is still required if not
  done. Search uses a latest-wins queue, but an in-flight request cannot be
  cancelled.
- Live Spotify image CDN cover fetch (redirects and real response headers);
  only the local HTTP test server path was exercised. A failed cover stays a
  placeholder until restart.
- Live production user-token paths with an sp_dc cookie: token mint, follow/
  unfollow and followed list, Friend Activity feed/hide, Blend create/join/
  leave, account attributes/plan fields, and native autoplay context.
- Live queue `set_queue` acceptance, overlay-driven next/back and auto-advance
  redirects, and queue edits syncing to other Spotify clients.
- Live encrypted cache prefetch save timing, live `clear_cache` during engine
  writes, and audible Fade in/out and queue-end autoplay on real hardware.
- Runtime on macOS and Windows. CI builds both targets; the code is
  cfg-gated, but the sandbox could compile and run only Linux. The macOS
  release step creates `Spline.app` and validates its bundle structure and
  archive, but Finder launch, Gatekeeper first-run, and macOS runtime were
  not run in the sandbox.
- Native tray, media controls, notifications, global hotkeys, miniplayer,
  Discord Rich Presence, and single-instance behavior on a real desktop
  session. They degrade without errors when unavailable.
- The Android build path (no Android SDK/NDK or `cargo-apk`).
- The Spicetify runtime against a live Spotify install. Adapters are probed
  against fixtures only.

### Uninstall and data paths

Spline has no installer. To remove it:

1. Delete the app or binary and the extracted folder:
   - **macOS:** delete `Spline.app` (from `/Applications` or `~/Downloads`).
   - **Windows:** delete `spline.exe` and the extracted folder.
   - **Linux:** delete the `spline` binary and the extracted folder.
2. Delete the secret store file that holds the OAuth tokens, optional sp_dc
   cookie, audio settings, and cache path:
   - `$XDG_CONFIG_HOME/spline/secure-store.json`, or
   - `~/.config/spline/secure-store.json` when `XDG_CONFIG_HOME` is not set.
   - If neither variable is set, Spline tries `spline/secure-store.json` in
     the current working directory. If the store cannot be opened, it falls
     back to `spline-secrets.json`.
   - Set `SPLINE_SPOTIFY_STORE=/path/to/file.json` to use a custom path.
3. Delete the internal web-token cache folder:
   `$XDG_CACHE_HOME/spline/internal` or `~/.cache/spline/internal`. Spline
   caches the internal token bundle there for up to 12 h.
4. Delete the cover cache folder:
   `$XDG_CACHE_HOME/spline/covers` or `~/.cache/spline/covers` (or the
   `SPLINE_COVER_CACHE` path). Spline bounds it to 128 files and 32 MiB.
5. Delete the audio cache folder if you set one in Settings > Playback. The
   folder holds encrypted librespot cache files. Spline does not download
   offline tracks.
6. For the Spicetify option, run its uninstall command below.

Sign out in the app to clear both OAuth tokens and the sp_dc cookie
immediately.
Spline stores no other data by default and has no auto-updater; download a new
release to update.

### Build from source

Requirements: stable Rust with `cargo`, `rustfmt`, and `clippy`, plus the Linux
packages from Requirements on Linux.

```bash
cd app
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p spline-app
./target/release/spline --demo
```

Headless smoke test:

```bash
cd app
xvfb-run -a -s "-screen 0 1280x800x24" env \
  SPLINE_BACKEND=mock SPLINE_DISABLE_NATIVE=1 SPLINE_EXIT_AFTER_MS=3000 \
  ./target/release/spline
```

Screenshots:

```bash
cd app
bash scripts/screenshots.sh docs/screenshots ./target/release/spline
```

## Spicetify option

This is the legacy Spicetify theme and extension option. It restyles the
official Spotify desktop window. The standalone desktop app above is the main
product.

Spline is one Spicetify theme and one extension. It draws a smooth, complete
music interface inside the Spotify desktop window. Spotify supplies the
catalog, login, and playback.

### Before you start

Install the Spotify desktop client and open it once so Spotify creates its
files. The Spicetify CLI is optional: the Spline installer checks for it and
installs the official Spicetify CLI automatically when it is missing.

Spicetify setup guide: https://spicetify.app/docs/getting-started/

### One-command install

The installer closes Spotify automatically. Then run the command for your
system.

#### macOS and Linux

```sh
curl -fsSL https://spline.ennio.vip/install.sh | sh
```

#### Windows

```powershell
irm https://spline.ennio.vip/install.ps1 | iex
```

The installer finds Spicetify on `PATH` or at `$HOME/.spicetify/spicetify` on
macOS and Linux, and at `%LOCALAPPDATA%\spicetify\spicetify.exe` or on `PATH`
on Windows. When Spicetify is missing, it runs the official Spicetify installer
non-interactively and adds the install folder to the current session `PATH`. If
that fails, the installer stops with the manual Spicetify install command.

Then the installer downloads `spline.zip` to a temporary folder, copies
`theme/` to `<config>/Themes/spline/` and `extensions/spline.js` to
`<config>/Extensions/spline.js`, closes Spotify, disables Spotify automatic
updates with `spicetify spotify-updates block`, creates the Spicetify backup
when needed, selects Spline, and runs `spicetify apply`. It cleans up its
temporary files. It never uses sudo or prompts for choices.

On macOS and Windows, a `spotify-updates block` failure is a warning and does
not stop the install. On Linux, the Spicetify CLI reports that Spotify
automatic updates must be disabled in the package manager that installed
Spotify; the installer prints that note and continues.

If the official Spicetify install fails, install Spicetify manually, then run
the Spline installer again:

```sh
# macOS and Linux
curl -fsSL https://raw.githubusercontent.com/spicetify/cli/main/install.sh | sh
```

```powershell
# Windows
iwr -useb https://raw.githubusercontent.com/spicetify/cli/main/install.ps1 | iex
```

If `spicetify apply` fails, close Spotify and run:

```sh
spicetify apply
```

Then open Spotify.

#### Uninstall

macOS and Linux:

```sh
curl -fsSL https://spline.ennio.vip/install.sh | sh -s -- --uninstall
```

Windows:

```powershell
iex "& { $(irm https://spline.ennio.vip/install.ps1) } -Uninstall"
```

The uninstaller removes `Themes/spline`, `Extensions/spline.js`, and the
`spline.js` entry in the Spicetify extensions list. If the current theme is
`spline`, it resets the theme to `default`. It does not change other settings.

Uninstall leaves Spotify automatic updates blocked, so it stays simple and
does not change global Spotify update policy. To allow automatic updates again,
run `spicetify spotify-updates unblock`. On Linux, re-enable updates in the
package manager that installed Spotify.

Set `SPICETIFY_CONFIG_DIR` to override the Spicetify config folder. The
installer also checks `SPICETIFY_STATE` and the default state folder for an
existing backup.

### What is in this archive

- `theme/color.ini`
- `theme/user.css`
- `extensions/spline.js`
- `install.sh`
- `install.ps1`
- `manifest.json`
- `INSTALL.md`

### Manual install

Use this fallback when you cannot run the installer script.

1. Install the Spotify desktop client. Install the Spicetify CLI using the
   official installer if it is missing, then run `spicetify backup apply` once
   so the CLI creates its config folder and a backup. The Spline installer
   closes Spotify automatically before applying and runs
   `spicetify spotify-updates block`.
2. Extract this archive.
3. Find your Spicetify config folder:

   ```sh
   spicetify -c
   ```

   This prints the config file path. The config folder is its parent folder.
   Typical default paths: `~/.config/spicetify` on Linux and macOS,
   `%APPDATA%\spicetify` on Windows. Do not run `spicetify config-dir`; it opens
   your file manager.
4. Copy `theme/` to `<config>/Themes/spline/`. The folder must contain
   `color.ini` and `user.css`.
5. Copy `extensions/spline.js` to `<config>/Extensions/spline.js`.
6. Run these commands:

   ```sh
   spicetify config current_theme spline
   spicetify config color_scheme Base
   spicetify config extensions spline.js
   spicetify apply
   ```

7. Open Spotify.

### Install from a repository checkout

If you have the Spline repository and `dist/release` is staged, run:

```sh
node scripts/install-local.mjs
```

The script copies `dist/release/theme` to `<config>/Themes/spline` and
`dist/release/extensions/spline.js` to `<config>/Extensions/spline.js`. It then
runs the config commands above and `spicetify apply`.

Flags:

- `--dry-run` prints the commands and changes no files.
- `--no-apply` copies files and sets config, but skips `spicetify apply`.
- `--uninstall` removes the theme folder and the extension entry.

Set `SPICETIFY_CONFIG_DIR` to override the config folder.

### Roll back

Run the uninstall command for your system above, or do these steps by hand:

```sh
spicetify config extensions spline.js-
spicetify config current_theme default
spicetify restore backup apply
```

Then delete `<config>/Themes/spline` and `<config>/Extensions/spline.js` if you
want the files gone. Use your previous `current_theme` value in place of
`default` if you used another theme before Spline.

### If Spline does not mount

Spline keeps the native Spotify interface reachable. If the window hides
Spotify and does not draw Spline:

- Press `Ctrl+Alt+Shift+R` (`Cmd+Alt+Shift+R` on macOS), or
- Click the top-left 24 px corner three times within 0.8 seconds.

Either action toggles Spline off and restores the native Spotify interface.

### Verification limits

Live Spotify and Spicetify runtime were not available on the build machine
that produced this archive. The adapters are probed against fixtures only.
Spotify updates can change selectors and internal APIs. If Spline does not
mount on your Spotify version, use the recovery steps above and restore the
backup.

### Host-only limits

- No EQ, speed, pitch, reverb, or key-lock controls.
- No external backend, account, friends, rooms, cache, downloads, or updater.
- No OS window frame, native login replacement, separate overlay window,
  OS-global shortcuts, tray, or Discord RPC.
- In-window window controls use Spotify's desktop window-state transport when
  the build provides it and fall back gracefully when it is absent.

### About the Spicetify option

- Spline version: 0.5.0.
- Spicetify package version: 0.1.0 (legacy).
- Host: Spotify desktop with Spicetify CLI.
- Uses Spotify data and playback. No external account or backend.
