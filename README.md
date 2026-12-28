# Spline

Spline is a standalone native Rust Spotify desktop client for macOS, Windows,
and Linux. It uses `eframe`/`egui` on `wgpu` and runs in one process. It has
no webview, no HTML/JS, no React, no Tauri, and no IPC layer.

- Live site and downloads: <https://spline.ennio.vip/>
- Releases: <https://github.com/EnnioMrk/spline/releases>
- Desktop app source: [`app/`](app/) (main product)
- Website source: [`site/`](site/) (Cloudflare Worker, static files)
- Legacy Spicetify theme and extension: [`src/`](src/) and [`theme/`](theme/)
  (secondary option, restyles the official Spotify desktop client)

Spline is not affiliated with Spotify AB. Spotify is a trademark of Spotify AB.

> **v0.2.4 requires re-login because the old client ID is blocked by Spotify.
> Your playback sign-in is kept; sign in once to reconnect Web API.** Spotify
> returns a permanent fake 429 on `api.spotify.com` for the old desktop client
> ID `65b708073fc0480ea92a077233ca87bd`. v0.2.4 splits the OAuth clients: the
> Web API uses the NCSPOT public client ID
> `d420a117a32841c2b3474932e49fb54b` with redirect
> `http://127.0.0.1:8989/ncspot_login`; playback keeps the old client ID with
> redirect `http://127.0.0.1:8989/login`. Tokens are stored separately under
> `spotify.web.token` and `spotify.oauth.token`. v0.2.5 fixed a macOS OAuth
> callback race. v0.2.6 fixed the search backdrop, async remote covers with a
> disk cache, and playlist `tracks`/`items` parsing. v0.2.7 fixes playback
> (play directly through the local librespot engine, no “Device not found”
> device transfer; crash-hardened startup/shutdown; local controls), makes
> library parsing null-tolerant, centers and autofocuses a faster search
> (160 ms debounce, latest-wins queue), and loads left-rail playlists on every
> route. v0.2.8 fixes macOS playback crashes with a safe rodio/cpal default-config
> audio sink (`SplineSink`, no preflight/open-drop scan) and makes search
> native-like and user-authenticated: non-user filters use user-token
> `searchDesktop` when an sp_dc token exists, else Web API `/search` with the
> user OAuth token, never anonymous `searchDesktop`; 429 keeps the gate armed
> with no fallback and a rejected cookie has a 30 s cooldown. v0.2.8 also fixes
> search error/button overflow, opaque loading bleed, input centering, wheel
> axis routing, and settings/overlay blurred backdrops. v0.2.9 fixes the macOS
> notification permission picker (application identity set once at native init
> with a `__CFBundleIdentifier` fallback; notifications only for real
> playing-track changes with dedupe), loads contexts through the librespot
> Spirc context URI (no full track-list fetch first), waits for engine
> readiness with error propagation, prewarms the engine, and shows immediate
> Connecting/Buffering feedback plus one real playback error toast. v0.3.0 adds
> a persistent log file (`~/Library/Logs/Spline/spline.log` macOS,
> `~/.local/state/Spline/spline.log` Linux,
> `%LOCALAPPDATA%\Spline\logs\spline.log` Windows; 2 MB rotation; mirrors
> stderr) and Settings > Diagnostics with log path, Copy log path/recent log,
> Open log folder, and playback status. It shows the full real librespot
> playback error in a 12 s toast with Copy error plus a persistent error strip
> with Retry/Copy error/dismiss, shows elapsed Connecting/Buffering seconds,
> and retries context loads with resolved tracks plus a 6 s timeout fallback so
> loading never sticks. A tracing bridge captures librespot WARN/ERROR into
> engine status. v0.4.0 cuts Spotify rate limits with internal-first routing for
> profile, Home, library, playlist/track details, and search, per-host
> rate-limit gates, GET response caching with single-flight coalescing and
> mutation invalidation, a global concurrency cap with spacing, short
> Retry-After auto-retry, context-only Spirc playback, and a live rate-limit
> countdown. v0.5.0 makes normal operation internal-only like the official
> client: librespot session login5 Bearer plus real keymaster client-token
> (automatic after login/prewarm; session-first auth, sp_dc cookie only as
> fallback) over spclient and pathfinder/GraphQL. Public `api.spotify.com/v1`
> is unreachable in production; library, home, search, details, records,
> playlists, likes, mutations, recents, devices, and transfer use internal
> endpoints. Liked songs serve stale cache or defer retry on 429; playback
> never shows or is blocked by rate-limit text. Per-host gates show a combined
> countdown with `retry_failed` recovery; engine token refresh has a generation
> guard; metadata fallbacks are non-blocking. The automatic sp_dc prompt is
> removed; Settings > Account > Advanced account marks sp_dc as optional
> fallback and Diagnostics shows Playback session (automatic) plus separate
> sp_dc status. Limits: live Spotify internal response shapes and persisted
> query hashes are untested in this sandbox (fixtures are synthetic); check
> scripts do not exercise the librespot bridge path; login still uses Spotify
> OAuth (`accounts.spotify.com`) for the streaming credential; one sign-in
> after v0.2.4 is still required if not done. The root cause of the macOS
> `Unavailable` playback failure is not confirmed live; live macOS/CoreAudio
> playback, real Connect registration, the macOS notification picker,
> `Spline.app` Finder launch/Gatekeeper, and real sp_dc search/429 behavior are
> untested in this sandbox; an in-flight search request cannot be cancelled;
> and some core `eprintln!` lines stay on stderr only.
>
> **macOS downloads are now `Spline.app`** (inside `spline-macos-universal.tar.gz`).
> Extract, drag `Spline.app` to Applications, and open it like a normal app:
> no Terminal window opens. The app is unsigned; on first launch right-click
> `Spline.app` and choose Open, or run
> `xattr -dr com.apple.quarantine /Applications/Spline.app`. Do not
> double-click a raw `spline` file on macOS; Finder opens Terminal for it.

## Two deliverables

1. **Spline desktop app (main product, `app/`)** — a standalone native Rust
   app. Connect a Spotify account through browser OAuth (PKCE), then use
   Spotify Web API data and the integrated librespot player. It also scans and
   plays local audio folders, and has no dependency on the Spotify desktop
   client.
2. **Spline Spicetify option (legacy, `src/` + `theme/`)** — one Spicetify
   theme and one extension. It runs inside the official Spotify desktop window
   and uses Spotify data and playback. It has no EQ, speed control, external
   backend, tray, or Discord RPC. The standalone app is the recommended
   install. See [Spicetify option](#spicetify-option-legacy).

## Features

- **Spotify connection** — OAuth 2.0 Authorization Code with PKCE, local
  loopback callbacks (`http://127.0.0.1:8989/ncspot_login` for Web API and
  `http://127.0.0.1:8989/login` for playback), separate Web API and streaming
  client IDs, token refresh, a sequential combined login on fresh installs,
  cancel, sign out, and a signed-out sign-in gate. Tokens are stored under
  `spotify.web.token` (Web API) and `spotify.oauth.token` (playback); an old
  single token migrates to playback, so v0.2.4 asks for one Web API sign-in.
  Internal API access uses the playback session automatically (login5/keymaster);
  the optional sp_dc web cookie is only a fallback and can be pasted in
  Settings > Account > Advanced account (masked field, stored only in the
  secret store, cleared on sign-out).
  The OAuth tokens and cookie are stored in
  `$XDG_CONFIG_HOME/spline/secure-store.json` (or
  `~/.config/spline/secure-store.json`), mode 0600. Override the path with
  `SPLINE_SPOTIFY_STORE`.
- **Home and Browse** — Home greeting, mix cards from the first three owned
  playlists, recently played, saved albums, and playlists. Browse rail entry
  with categories, new releases, category pages with shelves, paging, and
  Load more.
- **Search** — overlay with 9 filters: All, Songs, Artists, Albums, Playlists,
  Users, Shows, Episodes, Audiobooks. Search uses internal endpoints with
  session-first auth (login5/keymaster or sp_dc fallback), `searchDesktop`
  whenever internal access exists, per-host rate-limit gates, and
  cached/coalesced GET responses. The Users filter uses Spotify's internal user
  search. Search history, paging, and actions on results.
- **Internal Spotify endpoints** — all normal operation uses internal
  endpoints like the official client: librespot session login5 Bearer plus
  keymaster client-token over spclient and pathfinder/GraphQL. Public
  `api.spotify.com/v1` is unreachable in production. Library, home, search,
  details, records, playlists, likes, mutations, recents, devices, and transfer
  are internal, with `libraryV3`, `fetchLibraryTracks`, and
  `getAudiobooksMetadata` bundle-current queries and pagination. Per-host gates
  drive a combined countdown and `retry_failed` recovery; liked songs serve
  stale cache or defer retry on 429; playback never shows rate-limit text;
  engine token refresh uses a generation guard; metadata fallbacks are
  non-blocking. The automatic sp_dc prompt is removed; Advanced account shows
  sp_dc as optional fallback and Diagnostics shows Playback session (automatic)
  plus separate sp_dc status.
- **Rate limits and caching** — all normal operation calls internal endpoints
  and makes zero `api.spotify.com` calls. Per-host rate-limit gates (open,
  api-partner, spclient, guc-spclient buddy, clienttoken, image-upload, auth,
  lyrics) stay independent and feed a combined countdown and `retry_failed`
  recovery; a GET response cache with TTL and single-flight coalescing reduces
  duplicate calls; mutations invalidate cached entries; global concurrency is
  capped at 3 with 15 ms spacing; short Retry-After (<=1 s) auto-retries; a
  live countdown shows "Spotify rate limit — retry in Ns", auto-retries once
  when the hold ends, and disables Retry until 0. Liked songs serve stale cache
  or defer retry on 429; playback errors are sanitized and never show rate-limit
  text. The automatic sp_dc prompt is removed; the optional fallback notice
  points to Settings > Account > Advanced account. HTTP request logs show
  host/status (requests/sec; 429 always warn; `SPLINE_LOG=debug` verbose).
- **Library and playlists** — 6 tabs (All, Playlists, Albums, Artists, Shows,
  Audiobooks) with grid/list views, search, counts, context menus, and
  empty/error states. Create, edit, reorder, remove tracks, upload a cover
  (JPEG up to 256 KiB), set public or private visibility, import tracks from a
  Spotify link or URI, and remove playlists from the library.
- **Catalog, radio, and credits** — albums, artists (related artists "Fans also
  like" and Start radio), shows/episodes with played and resume state, and
  audiobooks with chapters and speed control. Track radio, playlist
  recommendations shelf, credits dialog, public users/profiles with
  Follow/Unfollow and a followed-users list.
- **Friends, Blend, and Now Playing** — the optional sp_dc cookie unlocks the
  Friend Activity drawer tab (listening activity, 60 s polling, hide/show;
  memory only), the Blend create/join/leave dialog, and account plan details.
  The Now Playing side panel shows About the artist, Credits, Next in queue, On
  tour, Merch, and related videos/extras. Private session has no supported API
  (documented note only); Jam is not implemented.
- **Playback and lyrics** — native in-app streaming with the librespot fork
  from `spotify-player` (device name default `Spline`). Contexts load through
  the Spirc context URI (no full track-list fetch first), a failed context load
  retries with resolved tracks and a 6 s timeout fallback, the engine prewarms
  in the background, and playback controls show immediate Connecting/Buffering
  feedback with elapsed seconds. Errors show the full real librespot text in a
  12 s toast with Copy error and a persistent error strip with Retry/Copy
  error/dismiss. Settings > Diagnostics shows the persistent log path, copy
  and open actions, and playback status. Spotify Connect transfer and device
  list, player bar, queue drawer
  with remove, reorder, undo, and clear while the integrated engine is active,
  autoplay toggle (queue-end radio fallback; native context with sp_dc),
  fullscreen player with synced and word-timed lyrics from 4 providers (LRCLIB,
  Lyrics.ovh, NetEase, Apple Music / Lyrical), shuffle, repeat, like, volume,
  and mute. Set `SPLINE_SPOTIFY_STREAMING=0` to use Web API remote control
  only.
- **Audio controls, cache, and offline state** — real 6-band equalizer (60,
  150, 400, 1000, 2400, 15000 Hz; ±12 dB; enable toggle; reset flat),
  normalize volume, gapless playback, playback speed (0.5x to 3.5x), Fade
  in/out 0-12 s (fade-through-silence envelope), pause on device change,
  encrypted audio cache info/prefetch/clear, offline state, and audio cache
  folder. Settings persist. No offline streaming or downloads.
- **Local files** — folder picker, recursive scan with tags and duration,
  found track list, Play all, per-track play, and real local audio output
  (symphonia decode + rodio/cpal) with play/pause, seek, volume, and progress.
  Local files are the only offline-playable content.
- **Desktop integration** — OS media controls (MPRIS on Linux, SMTC on
  Windows, Now Playing on macOS), desktop notifications, system tray, global
  media hotkeys, always-on-top miniplayer, Discord Rich Presence, and
  single-instance forwarding. All degrade without errors when unavailable;
  set `SPLINE_DISABLE_NATIVE=1` to disable them.
- **Themes** — dark and light themes parsed from `theme/color.ini` at runtime
  (embedded fallback when no file is found), wgpu prism ribbon and fullscreen
  veil shaders, Phosphor icons, Roboto Flex display type, and Montserrat lyric
  type.
- **Demo mode** — `--demo`, `SPLINE_DEMO=1`, or `SPLINE_BACKEND=mock` runs the
  complete UI on a bundled demo library with no account or network.

## Platform support

| Platform | Status | Release asset |
| --- | --- | --- |
| macOS (Apple silicon + Intel, universal) | Built by CI | `spline-universal-apple-darwin.tar.gz` (`Spline.app` bundle) |
| Windows x64 | Built by CI | `spline-x86_64-pc-windows-msvc.zip` (`spline.exe`) |
| Linux x64 | Built by CI | `spline-x86_64-unknown-linux-gnu.tar.gz` (`spline`) |
| Android | Optional CI job, unverified | `spline-android` workflow artifact |

The Android path is unverified. See [`app/docs/ANDROID.md`](app/docs/ANDROID.md).
macOS and Windows native paths are cfg-gated and compile checked, but were not
run on macOS or Windows in the build sandbox.

## Download and run

Get the latest release from <https://github.com/EnnioMrk/spline/releases/latest>
or the website <https://spline.ennio.vip/>.

- **macOS:** extract `spline-macos-universal.tar.gz` (CI asset
  `spline-universal-apple-darwin.tar.gz`). It contains `Spline.app`. Drag
  `Spline.app` to Applications and open it. It opens as a normal app with no
  Terminal window. The optional CLI inside the bundle is
  `Spline.app/Contents/MacOS/spline` (for example `--demo`).
- **Linux:** extract the `.tar.gz` and run `spline` (the CLI binary on Linux).
- **Windows:** extract the `.zip` and run `spline.exe`.
- The website serves direct downloads from
  `https://spline.ennio.vip/download/`:
  `spline-macos-universal.tar.gz`, `spline-windows-x64.zip`, and
  `spline-linux-x64.tar.gz`. The GitHub release is the secondary Release notes
  link and holds the same CI assets.
- The builds are unsigned. **macOS Gatekeeper:** if the first launch is
  blocked, Control-click or right-click `Spline.app`, choose Open, and confirm
  (or approve in System Settings > Privacy & Security > Open Anyway). You can
  also run `xattr -dr com.apple.quarantine /Applications/Spline.app` (or
  `~/Downloads/Spline.app` if you did not move it). Do this only for a build
  you trust. **Windows SmartScreen:** choose More info, then Run anyway. See
  [`site/INSTALL.md`](site/INSTALL.md).
- Spline opens on a sign-in gate. Choose Connect Spotify. The browser opens
  the Spotify consent page and returns to the local callbacks
  (`http://127.0.0.1:8989/ncspot_login` for Web API, `/login` for playback).
  Fresh installs run both steps; on upgrade, one Web API sign-in reconnects
  after the old token is kept for playback.
- **v0.2.4 requires re-login because the old client ID is blocked by Spotify.
  Your playback sign-in is kept; sign in once to reconnect Web API.**
- v0.5.0 uses internal Spotify endpoints for all normal operation like the
  official client: librespot session login5 Bearer plus real keymaster
  client-token (automatic after login/prewarm; session-first auth, sp_dc cookie
  only as fallback) over spclient and pathfinder/GraphQL. Public
  `api.spotify.com/v1` is unreachable in production (`internal_only=true`).
  Library, home, search, details, records, playlists, likes, mutations,
  recents, devices, and transfer use internal endpoints; radio/autoplay are
  internal; endpoints use bundle-current queries (`libraryV3`,
  `fetchLibraryTracks`, `getAudiobooksMetadata`) with pagination. Liked songs
  serve stale cache or defer retry on 429; playback never shows or is blocked
  by rate-limit text; per-host gates drive a combined countdown and
  `retry_failed` recovery; engine token refresh runs in the background with a
  generation guard; metadata fallbacks are non-blocking. The automatic sp_dc
  paste prompt is removed, the sp_dc notice is optional fallback, Diagnostics
  shows Playback session (automatic) and separate sp_dc cookie status, and
  playback errors are sanitized. Limits: live Spotify internal response shapes
  and persisted query hashes are untested (fixtures synthetic); check scripts
  do not exercise the librespot bridge path; login still uses Spotify OAuth
  (`accounts.spotify.com`) for the streaming credential; real macOS
  playback/Connect is untested; one sign-in after v0.2.4 is still required if
  not done.
- v0.4.0 reduces Spotify rate limits. Profile, Home, library (liked tracks,
  playlists, albums, artists), playlist/track details, and search use
  internal-first routing when internal access exists, with internal OAuth
  bearer fallback and the sp_dc cookie as the first-party web token. Per-host
  rate-limit gates, GET response caching with TTL and single-flight coalescing,
  mutation invalidation, a global concurrency cap (3) with 15 ms spacing,
  short Retry-After auto-retry, and zero Web API calls at play start stop
  request storms. The UI shows a live "Spotify rate limit — retry in Ns"
  countdown with one auto retry when the hold ends, disables Retry until 0,
  shows a one-time sp_dc cookie hint and Settings > Account > Advanced account
  steps, and Diagnostics shows Web API token, internal API status, rate-limit
  remaining, and last error source/host. Live internal endpoint shapes and
  whether Spotify accepts the OAuth streaming bearer on internal endpoints are
  untested; if rejected, paste the sp_dc cookie once. Mutations, remote
  Connect player state/commands, and album/artist/show/episode/audiobook
  details still use Web API; holds longer than 1 s still fast-fail for
  non-playback reads.
- v0.3.0 adds persistent file logging and Settings > Diagnostics, surfaces the
  full real librespot playback error (12 s toast with Copy error plus a
  persistent error strip with Retry/Copy error/dismiss), shows elapsed
  Connecting/Buffering seconds, and retries context loads with resolved tracks
  plus a 6 s timeout fallback so loading clears. It installs a tracing
  subscriber before core starts (`SPLINE_LOG=debug`), bridges librespot log
  records, captures librespot WARN/ERROR into engine status, and uses the real
  Unavailable load error instead of generic text. The root cause of the macOS
  `Unavailable` failure is not confirmed live; live macOS playback and Connect
  are untested in this sandbox, and some core `eprintln!` lines stay on stderr
  only. The log file lives at `~/Library/Logs/Spline/spline.log` on macOS,
  `~/.local/state/Spline/spline.log` on Linux, and
  `%LOCALAPPDATA%\Spline\logs\spline.log` on Windows (2 MB rotation).
- v0.2.9 fixes the macOS notification application identity (set once at native
  init with a `__CFBundleIdentifier` fallback; notifications fire only for
  real playing-track changes with dedupe) and play start: contexts load through
  the Spirc context URI (`from_context_uri` + `PlayingTrack::Uri`) for
  playlist/album/artist/show/audiobook and track+context without fetching full
  track lists first; engine readiness waits for Spirc new/spawn/activate with
  error propagation; background prewarm (`Backend::warm_playback`) and
  optimistic player state are in place; Spirc task exit is monitored; the UI
  shows immediate Connecting/Buffering in the player bar, fullscreen,
  miniplayer, and hover play buttons and surfaces real playback errors once as
  a toast. Live macOS playback/Connect and the notification picker are
  untested in this sandbox.
- v0.2.8 fixes macOS playback crashes with a safe rodio/cpal default-config
  audio sink (no preflight/open-drop scan; clear engine error instead of
  crash), uses native-style user-authenticated search (user-token
  `searchDesktop` with an sp_dc token, else Web API `/search` with user OAuth;
  no anonymous `searchDesktop`, 60 s cache, 429 no fallback, 30 s cookie
  cooldown), fixes search error/button overflow, opaque loading bleed, centered
  single-line inputs, wheel axis routing, and settings/overlay blurred
  backdrops, and ships macOS as `Spline.app` (no Terminal window). Live macOS
  audio/CoreAudio, `Spline.app` Finder launch/Gatekeeper, and real sp_dc
  search/429 are untested in this sandbox.
- v0.2.7 fixes playback, library parsing, search, and left-rail playlists:
  play_uri plays directly through the local librespot engine (no Web API
  device transfer, so no “Device not found”), local controls use engine
  commands, and engine startup/shutdown is hardened against panics and
  audio-output errors. Library wire parsing treats null arrays as empty and
  skips one bad item. Search is centered and autofocused with a 160 ms
  debounce, previous results stay visible, and a latest-wins queue drops stale
  jobs; track search uses internal `searchDesktop` with a 60 s cache. The
  left rail loads playlists on every route from cached/partial library data.
  Live macOS audio, real Connect registration, and real Spotify search
  latency/shapes are untested; an in-flight search request cannot be
  cancelled.
- v0.2.6 fixed the search backdrop (translucent blurred backdrop, sharp rail),
  loaded remote cover and artwork URLs asynchronously with a bounded disk
  cache, and fixed playlist `tracks`/`items` parsing. Live Spotify image CDN
  fetch is not tested in this sandbox; a failed cover stays a placeholder
  until restart.
- v0.2.5 fixed a macOS sign-in callback race with a blocking callback stream
  and looped header read, cleared stale pending login state after bind errors,
  and fixed flaky auth tests.
- v0.2.3 fixed the permanent 429 loop with a sticky rate-limit hold and manual
  Retry. v0.2.2 fixed the 429 retry stalls and blank loading screens, added
  loading skeletons, failed faster with a retry action, and loaded library
  data lazily per route. Version 0.2.1 fixed the real backend worker prefetch
  starvation that could leave screens empty or slow to load while data
  arrived.
- Spotify Premium is needed for playback control and in-app streaming. For
  remote control of another active Spotify Connect device, set
  `SPLINE_SPOTIFY_STREAMING=0`.
- For the bundled demo library, run `spline --demo` or set
  `SPLINE_BACKEND=mock`.
- On Linux, the binary needs ALSA (`libasound2`), D-Bus (`libdbus-1-3`), and
  the graphics/display libraries listed below.

## Build from source

### Toolchain and system dependencies

Install a stable Rust toolchain (rustup) with `cargo`, `rustfmt`, and `clippy`.

- **Linux (Debian/Ubuntu):**

  ```bash
  sudo apt-get update
  sudo apt-get install -y \
    pkg-config libssl-dev \
    libasound2-dev libdbus-1-dev \
    libgtk-3-dev libxdo-dev librsvg2-dev \
    libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev \
    libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev \
    libxcb-xfixes0-dev libudev-dev \
    xvfb libgl1-mesa-dri libegl1 libgles2
  ```

- **macOS:** install the Xcode Command Line Tools (`xcode-select --install`).
  No extra system packages are needed. `cargo` links the system frameworks.
- **Windows:** install the MSVC Rust toolchain and the Visual Studio Build
  Tools with the Windows SDK. No extra system packages are needed.

### Commands

```bash
cd app

# Format check, lint, tests, build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p spline-app

# Run from source (real Spotify backend)
cargo run -p spline-app

# Run with the bundled demo library
cargo run -p spline-app -- --demo
```

The release binary is `app/target/release/spline` (`spline.exe` on Windows).
The test suite has 323 tests.

Headless startup smoke test (Linux, Xvfb):

```bash
cd app
xvfb-run -a -s "-screen 0 1280x800x24" env \
  SPLINE_BACKEND=mock SPLINE_DISABLE_NATIVE=1 SPLINE_EXIT_AFTER_MS=3000 \
  ./target/release/spline
```

It must exit with code 0 and print `spline: first frame rendered`.

Screenshots (Linux, Xvfb, ImageMagick `import`):

```bash
cd app
bash scripts/screenshots.sh docs/screenshots ./target/release/spline
```

The current set has 167 PNGs in
[`app/docs/screenshots/`](app/docs/screenshots/) (165 recaptured from the
v0.5.0 release binary plus 2 harness PNGs).

### CI workflows

- [`.github/workflows/test.yml`](.github/workflows/test.yml) runs format,
  clippy, tests, and build on Ubuntu, macOS, and Windows. It runs a Linux Xvfb
  smoke test on the built binary.
- [`.github/workflows/release.yml`](.github/workflows/release.yml) runs on a
  `v*` tag. It builds Linux x64, Windows x64, and macOS universal binaries,
  packages macOS as `Spline.app` (with `Info.plist`, `PkgInfo`, optional
  `Spline.icns`, and the universal binary at `Contents/MacOS/spline`) inside
  `spline-universal-apple-darwin.tar.gz`, runs a Linux Xvfb smoke test,
  uploads the release assets, and publishes a GitHub Release with generated
  notes.
- The Android job is optional and unverified. It runs only when the repository
  variable `ENABLE_ANDROID` is `true`, and it uses `continue-on-error`.

## Environment variables

The app reads these common variables. The full list is in
[`app/README.md`](app/README.md) and [`app/docs/BACKEND.md`](app/docs/BACKEND.md).

| Variable | Meaning |
| --- | --- |
| `SPLINE_BACKEND=mock\|real` | Select backend. Default is `real`. |
| `--demo`, `SPLINE_DEMO=1` | Use the bundled demo library (mock backend). |
| `SPLINE_MOCK_SIGNED_OUT=1` | Start the mock backend at the sign-in gate. |
| `SPLINE_SPOTIFY_CLIENT_ID` | Override the default Web API public PKCE client ID (NCSPOT `d420a117a32841c2b3474932e49fb54b`). |
| `SPLINE_SPOTIFY_REDIRECT_URI` | Override the Web API redirect URI. Default `http://127.0.0.1:8989/ncspot_login`; a custom client ID defaults to `http://127.0.0.1:8989/login`. A custom Spotify Developer app must register this exact URI. |
| `SPLINE_SPOTIFY_STREAMING_CLIENT_ID` | Override the playback (librespot) client ID. Default `65b708073fc0480ea92a077233ca87bd`. |
| `SPLINE_SPOTIFY_STREAMING_REDIRECT_URI` | Override the playback redirect URI. Default `http://127.0.0.1:8989/login`. |
| `SPLINE_SPOTIFY_STORE` | Secret store file path. Default `$XDG_CONFIG_HOME/spline/secure-store.json` or `~/.config/spline/secure-store.json`. |
| `SPLINE_COVER_CACHE` | Cover disk cache folder. Default `$XDG_CACHE_HOME/spline/covers` or `~/.cache/spline/covers` (128 files, 32 MiB cap). |
| `SPLINE_INTERNAL_SEARCH=0` | Disable internal search and force Web API `/search` with the user OAuth token. Default uses internal search (`searchDesktop`) with session-first auth (sp_dc fallback; 60 s cache). |
| `SPLINE_INTERNAL_BASE` | Override internal endpoint base URL for tests and scripts (per-service variables also exist in `app/docs/BACKEND.md`). |
| `SPLINE_INTERNAL_CACHE` | Internal web bundle cache folder. Default `$XDG_CACHE_HOME/spline/internal` or `~/.cache/spline/internal`. |
| `SPLINE_SPOTIFY_STREAMING=0` | Disable the integrated librespot player. Use Web API remote control only. |
| `SPLINE_SPOTIFY_MARKET` | Spotify market code. Default `US`. |
| `SPLINE_SPOTIFY_DEVICE_NAME` | Connect device name. Default `Spline`. |
| `SPLINE_DISABLE_NATIVE=1` | Disable tray, media controls, notifications, hotkeys, Discord RPC, and single instance. |
| `SPLINE_DISCORD_CLIENT_ID` | Discord application ID for Rich Presence. |
| `SPLINE_THEME=dark\|light` | Start in dark or light theme. |
| `SPLINE_THEME_PATH` | Path to a `color.ini` theme file. |
| `SPLINE_DISABLE_EFFECTS=1` | Disable the wgpu prism ribbon shader. |
| `SPLINE_EXIT_AFTER_MS` | Exit after the given milliseconds (smoke tests and screenshots). |
| `SPLINE_FRAME_LOG=1` | Print frame count, average, max, and over-100 ms stats on exit. |
| `SPLINE_LOG=debug` | Log level for the tracing subscriber; default is `info` on stderr and the persistent log file. |
| `SPLINE_MULTI_INSTANCE=1` | Skip the single-instance listener (test harnesses). |

Other `SPLINE_SPOTIFY_*_BASE` variables override API base URLs for tests and
self-hosted proxies. See [`app/docs/BACKEND.md`](app/docs/BACKEND.md).

## Honest limits

- **Unofficial internal endpoints:** Browse/new releases/categories, radio and
  playlist recommendations, related artists, credits, user search/profiles,
  and the Now Playing panel use Spotify's internal web-player persisted
  queries. They are not part of the public Web API and can change with
  web-player builds or be blocked on some networks. Errors show inline with
  Retry. Live anonymous probes passed for several endpoints; edge shapes can
  still differ. v0.5 uses the live playback session first and sp_dc only as
  fallback.
- **Optional sp_dc cookie:** internal API access works automatically from the
  playback session (login5/keymaster); the sp_dc cookie is an optional fallback
  when internal calls fail. User-scoped features (Friend Activity,
  follow/unfollow and followed users, Blend create/join/leave, account plan
  details, and native autoplay context) use internal endpoints; those
  production paths are untested without a real session/cookie. The cookie is
  stored only in Spline's secret store (`spotify.web.sp_dc`), masked in the UI,
  never shown or logged again, and cleared on sign-out. Treat it like a
  password; never share it. Private session has no supported API and shows a
  documented note (no fake toggle). Jam is not implemented. Blend changes your
  Spotify account.
- **Fade in/out:** Fade in/out 0-12 s is a fade-through-silence envelope in the
  DSP chain, not an overlapping crossfade. Audible timing and gapless boundary
  behavior were not tested on real audio hardware. Toggling autoplay stops the
  running engine so the next play uses the new value; queue-end autoplay is
  implemented but live playback is untested.
- **Cache and offline:** No offline streaming or downloads. The encrypted
  librespot audio cache speeds up replay and can be prefetched for Liked Songs
  (up to 20 tracks queued; needs the running engine and a cache folder), but
  playback still needs network audio keys for every track. Local files are the
  only offline-playable content. Clear cache removes encrypted files and keeps
  the folder; live cache warming is untested.
- **Queue edits:** Remove, reorder, undo, and clear work while the integrated
  engine is active through a local queue overlay plus a best-effort Connect
  `set_queue` push. Live acceptance and cross-client sync are untested; the
  remote-only mode (`SPLINE_SPOTIFY_STREAMING=0`) returns unsupported. The
  queue is not persisted across engine restarts. Play next adds the track to
  the end of the queue.
- **Search:** search uses internal endpoints with session-first auth (login5/
  keymaster or sp_dc fallback) and one `searchDesktop` request whenever internal
  access exists; `SPLINE_INTERNAL_SEARCH=0` forces Web API `/search` with the
  user OAuth token. It never sends anonymous `searchDesktop`. Users use internal
  user search. Results are cached for 60 s; a rejected cookie has a 30 s
  cooldown. Live Spotify response shapes for internal endpoints and persisted
  query hashes are untested in this sandbox (fixtures are synthetic), and real
  sp_dc search/429 behavior is untested. Search has a 160 ms debounce and a
  latest-wins queue; an in-flight request cannot be cancelled.
- **Rate limits:** a 429 arms a per-host gate (open, api-partner, spclient,
  guc-spclient buddy, clienttoken, image-upload, auth, lyrics) with
  margin/backoff;
  per-host gates stay independent and the UI combines the hold and countdown
  with `retry_failed` recovery. Short Retry-After (<=1 s) auto-retries; the UI
  shows a live countdown and auto-retries once when the hold ends; Retry is
  disabled until 0. Liked songs serve stale cache or defer retry on 429;
  playback errors are sanitized and never show rate-limit text. GET caching uses
  TTL + single-flight coalescing; mutations invalidate cached entries. Normal
  operation is internal-only and makes zero `api.spotify.com` calls; login still
  uses Spotify OAuth (`accounts.spotify.com`) for the streaming credential.
  The check scripts do not exercise the librespot bridge path.
- **Playback:** `play_uri` loads contexts through the Spirc context URI
  (`from_context_uri` + `PlayingTrack::Uri`) without fetching full track lists
  first, with zero public Web API calls at play start; a failed load retries
  with resolved tracks via `PlayQueue` plus a 6 s timeout fallback; engine
  readiness waits for Spirc new/spawn/activate with error propagation;
  `Backend::warm_playback` prewarms the engine; Spirc task exit is monitored. A
  429 during playback defers and is never shown as rate-limit text. v0.3.0
  surfaces the real librespot load error for `PlayerEvent::Unavailable`,
  captures librespot WARN/ERROR into engine status, and clears loading on
  unavailable/stopped/end/session disconnect.
  `audio_output.rs` opens one rodio/cpal output stream with the device default
  config (no preflight probe and no `supported_output_configs` scan);
  `SplineSink` owns the stream for the engine lifetime and failures show a
  clear error instead of crashing. The root cause of the macOS `Unavailable`
  playback failure is not confirmed live (the hypothesis is a librespot track
  loader failure or the Spirc context path); live macOS/CoreAudio audio
  output, real Connect registration, and the macOS notification permission
  picker (`set_application` / `use_default`) are untested in this sandbox. The
  UI shows Connecting/Buffering immediately with elapsed seconds; notifications
  fire only on real playing-track changes with dedupe. Core log lines that
  still use `eprintln!` stay on stderr only, not in the persistent log file.
- **Playlist delete:** Spotify has no true delete for an owned playlist.
  Delete removes it from your library only.
- **Covers:** remote HTTP/HTTPS cover and artwork URLs load asynchronously
  (four workers, redirects, 8 MiB cap, PNG/JPEG/WebP decode, 512 px resize)
  with a bounded memory and disk cache (128 files, 32 MiB under
  `$XDG_CACHE_HOME/spline/covers`). Live Spotify image CDN fetch is not tested
  in the build sandbox; local HTTP tests prove the fetch path. A failed cover
  stays a placeholder until restart.
- **Live Spotify paths:** live login, live internal writes, librespot audio,
  queue mutations, cache prefetch, audible fade/autoplay, and native
  integrations were not tested in the build sandbox (no Spotify credentials or
  audio device). macOS and Windows runtime paths were not run here; the Android
  path is unverified. In-app streaming and playback control need Spotify
  Premium. Builds are unsigned.
- **Local playback:** one file at a time. Next/previous show an error for local
  files. Local playback has play/pause, seek, volume, and progress, but does
  not apply the EQ, speed, normalize, or fade chain. Playback speed changes
  pitch (no pitch correction). Gapless applies to supported decoded tracks.
- **Platform and native details:** on Linux, global shortcuts need X11 (no
  Wayland), tray needs a StatusNotifierItem host and a D-Bus session, and
  media controls need a working session bus; Linux also needs ALSA and the
  system libraries above. Discord Rich Presence needs the Discord desktop app
  and `SPLINE_DISCORD_CLIENT_ID`. Settings language is a preference and UI
  labels translate only in part (body copy stays English).

See [`app/README.md`](app/README.md) for detailed behavior and
[`app/docs/BACKEND.md`](app/docs/BACKEND.md) for endpoints and error handling.
Internal endpoint notes are in [`app/docs/INTERNAL-API.md`](app/docs/INTERNAL-API.md).

## Website (`site/`)

[`site/`](site/) holds the static landing page for <https://spline.ennio.vip/>.
It is plain HTML, CSS, and JS with local fonts and no trackers, cookies, or
external requests. Screenshots in `site/assets/shots/` come from
`app/docs/screenshots/`; provenance is in
[`site/assets/shots/provenance.json`](site/assets/shots/provenance.json).

Deploy the Worker from `site/`:

```bash
cd site
npx wrangler deploy --assets . --compatibility-date 2025-08-13 \
  --name spline --no-bundle
```

The deploy needs Cloudflare credentials. Do not store keys in the repository.

## Spicetify option (legacy)

The legacy option restyles the official Spotify desktop window. It is one
theme and one extension in `site/download/spline.zip`:

- `theme/color.ini` and `theme/user.css` — the Spline palette and CSS
- `src/` — TypeScript source for the extension; `extensions/spline.js` in the
  zip is the built extension (`node scripts/build-extension.mjs` rebuilds it)
- `site/install.sh` and `site/install.ps1` — one-command installers

Install steps, manual install, rollback, and host-only limits are in
[`site/INSTALL.md`](site/INSTALL.md#spicetify-option). The Spicetify option
uses Spotify for catalog, login, and playback. It has no EQ, speed control,
external backend, tray, or Discord RPC. Spotify updates can change internal
selectors; the Spicetify runtime was probed against fixtures only.

## Repository layout

```
app/                  Native Rust desktop app (Cargo workspace: spline-core + spline-app)
  crates/spline-core/ UI-agnostic core: models, backend, mock fixtures, real Spotify client, DSP, local audio
  crates/spline-app/  Native egui shell, widgets, themes, desktop integrations
  assets/fonts/       Bundled fonts and LICENSES/
  docs/               Architecture, backend, parity, Android notes, screenshots
  scripts/            Screenshot and optional Android build helpers
site/                 Landing page, INSTALL.md, Spicetify zip and installers
src/                  Legacy Spicetify extension source (TypeScript)
theme/                Runtime theme (color.ini) and legacy Spicetify user.css
scripts/              Legacy extension build, guards, and install helpers
test/                 Legacy extension test suite and fixtures
docs/                 Legacy compatibility, inventory, motion, and parity notes
.github/workflows/    Test and release CI
```

## Documentation

- [`app/README.md`](app/README.md) — app features, run and check commands,
  native integration details, environment variables, limits
- [`site/INSTALL.md`](site/INSTALL.md) — end-user install, requirements,
  Spotify Developer app setup, demo mode, troubleshooting, uninstall, what
  was tested, Spicetify option
- [`app/docs/ARCHITECTURE.md`](app/docs/ARCHITECTURE.md) — workspace, data
  flow, component map, shell geometry, theme loading
- [`app/docs/BACKEND.md`](app/docs/BACKEND.md) — real backend, OAuth, Web API
  endpoints, streaming, queue, autoplay, cache, fade, DSP, local scan
- [`app/docs/INTERNAL-API.md`](app/docs/INTERNAL-API.md) — internal web-player
  endpoints, anonymous/user tokens, optional sp_dc cookie, risks and limits
- [`app/docs/PARITY.md`](app/docs/PARITY.md),
  [`app/docs/PARITY-FINAL.md`](app/docs/PARITY-FINAL.md), and
  [`app/docs/PARITY-AUDIT.md`](app/docs/PARITY-AUDIT.md) — feature parity
  notes
- [`app/docs/ANDROID.md`](app/docs/ANDROID.md) — unverified Android notes
- [`app/docs/screenshots/`](app/docs/screenshots/) — 158 current screenshots

## License and third-party notices

Spline is released under the MIT License. See [`LICENSE`](LICENSE).

- **Fonts:** Roboto Flex and Montserrat are bundled under the SIL Open Font
  License 1.1. License and attribution files are in
  [`app/assets/fonts/LICENSES/`](app/assets/fonts/LICENSES/) and in
  [`site/assets/fonts/`](site/assets/fonts/).
- **Rust crates:** Spline uses third-party crates including the
  `spotify-player-librespot-*` librespot fork (0.8.1), `eframe`/`egui`,
  `wgpu`, `rodio`, `symphonia`, `resvg`, `reqwest`, `serde`, `image`, `rfd`,
  `souvlaki`, `notify-rust`, `tray-icon`, `global-hotkey`,
  `discord-rich-presence`, and others listed in `app/Cargo.lock`. Each crate
  keeps its own license in its package metadata.
- **Spicetify option:** uses Spotify desktop and the Spicetify CLI under their
  own terms.
