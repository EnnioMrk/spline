# Spline — install

Spline is a standalone native Rust Spotify desktop client for macOS, Windows,
and Linux. It uses eframe/egui on wgpu, and spotify-player is the reference for
the player backend. A smaller legacy option restyles the official Spotify
desktop window through Spicetify; see [Spicetify option](#spicetify-option).

## Spline desktop app

Spline is a native app in one process. It has no webview and no dependency on
the Spotify desktop client. The real Spotify backend is the default: Spline
opens a sign-in gate and connects with OAuth PKCE. A bundled demo library is
available with `--demo` or `SPLINE_BACKEND=mock`. Version 0.2.3 is a hotfix
release: it fixes the permanent 429 retry loop. The rate-limit hold is sticky,
so nothing retries at 0 s; the live countdown ends at a manual Retry button,
and a failed probe backs off from 60 s up to 900 s. All network paths are
gated, and idle polling is lower. Version 0.2.2 fixed the 429 retry stalls and
blank loading screens, added loading skeletons, failed faster with a retry
action, and loaded library data lazily per route. Version 0.2.1 fixed the real
backend worker prefetch-starvation bug that could leave screens empty or slow
to load while data arrived. Version 0.2.0 added internal web-player discovery
surfaces, optional user-cookie features, queue edits, autoplay, fade controls,
and encrypted cache tools. See the limits below.

### Download

The website serves the platform builds directly from this domain. The main
download buttons detect your OS in JavaScript (macOS is the default for unknown
systems) and link to the same-origin files with the HTML `download` attribute.
Small direct links list all three platforms. The GitHub release is only the
secondary **Release notes** link.

| Platform | Direct file on spline.ennio.vip | CI source asset | Contents |
| --- | --- | --- | --- |
| macOS universal (Apple silicon + Intel) | `download/spline-macos-universal.tar.gz` | `spline-universal-apple-darwin.tar.gz` | `spline` |
| Windows x64 | `download/spline-windows-x64.zip` | `spline-x86_64-pc-windows-msvc.zip` | `spline.exe` |
| Linux x64 | `download/spline-linux-x64.tar.gz` | `spline-x86_64-unknown-linux-gnu.tar.gz` | `spline` |
| Android | Optional CI artifact `spline-android` | `spline-android` | Unverified `.apk` |

- Direct URLs: `https://spline.ennio.vip/download/spline-macos-universal.tar.gz`,
  `https://spline.ennio.vip/download/spline-windows-x64.zip`, and
  `https://spline.ennio.vip/download/spline-linux-x64.tar.gz`.
- v0.2.3 keeps the same direct file names as v0.2.2. Until the v0.2.3 CI
  artifacts replace the v0.2.2 files in `site/download/` and `SHA256SUMS` is
  refreshed, the files currently served and the sizes/SHA-256 values in the
  table below are **v0.2.2 placeholders**. Do not treat the old `SHA256SUMS`
  as v0.2.3; refresh and verify after the v0.2.3 artifacts are attached.
- Direct URLs: `https://spline.ennio.vip/download/spline-macos-universal.tar.gz`,
  `https://spline.ennio.vip/download/spline-windows-x64.zip`, and
  `https://spline.ennio.vip/download/spline-linux-x64.tar.gz`.
- File sizes: the page reads `Content-Length` on load and also shows the
  refreshed static values after the v0.2.3 files are attached. SHA-256
  checksums are published at `https://spline.ennio.vip/download/SHA256SUMS`.
  Verify a download with `sha256sum -c SHA256SUMS` on macOS/Linux or
  `Get-FileHash <file> -Algorithm SHA256` on Windows.

The table below records the v0.2.2 placeholder values. Replace it (and the
site size labels) with the v0.2.3 sizes and hashes after the new artifacts and
`SHA256SUMS` are attached.

| File | Bytes | Display size | SHA-256 |
| --- | ---: | --- | --- |
| `spline-macos-universal.tar.gz` | 22,963,004 | 21.9 MB | `de440050c545c33444c7c6e959cb0608812e7c0dab555c511b16c8a2d119fe0b` |
| `spline-windows-x64.zip` | 12,065,629 | 11.5 MB | `ee9ab8003ce8b318bb8ec1a72c848885a83103d950da7d8ea971bd46bd4bad9c` |
| `spline-linux-x64.tar.gz` | 13,944,575 | 13.3 MB | `9acba761f4f3d3fa00d7cb7a30460ccc4d1d18ede09521b2096bdb3568d0fd21` |
| `SHA256SUMS` | 275 | — | v0.2.2 hashes above (refresh for v0.2.3) |

- The legacy Spicetify zip stays at `download/spline.zip` (version 0.1.0).
- Release notes: https://github.com/EnnioMrk/spline/releases/latest.

The Android job is optional and unverified. It runs only when the repository
variable `ENABLE_ANDROID` is `true`.

### Requirements

- macOS, Windows x64, or Linux x64 desktop.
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
   - macOS and Linux: `tar -xzf spline-*.tar.gz`, then run `./spline`. If the
     file is not executable, run `chmod +x spline`.
   - Windows: extract the zip, then run `spline.exe`.
2. The builds are unsigned, so the operating system can ask you to confirm
   the first launch.
   - **macOS Gatekeeper:** if macOS blocks the app, Control-click or
     right-click `spline`, choose Open, and confirm. You can also approve it in
     System Settings > Privacy & Security > Open Anyway, or remove the
     quarantine flag with `xattr -dr com.apple.quarantine /path/to/spline`.
     Do this only for a build you trust.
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
2. Sign in and approve the requested scopes. The browser returns to the local
   loopback callback at `http://127.0.0.1:8989/login` and shows a
   confirmation page. Keep that page open until it confirms sign-in.
3. Spline loads your profile, Home shelves, Browse, library, playlists, shows,
   audiobooks, and devices. The refresh token is stored under the key
   `spotify.oauth.token` in Spline's secret store.
4. Sign out from **Settings > Account** or **Profile**. Sign-out deletes the
   stored token and the optional sp_dc cookie, and clears session caches.

#### Default client ID and your own Spotify Developer app

Spline uses a default public PKCE client ID
(`65b708073fc0480ea92a077233ca87bd`, from the reference player) and the
redirect URI `http://127.0.0.1:8989/login`. No client secret is used.

If Spotify rejects the default client, or you want your own app:

1. Open <https://developer.spotify.com/dashboard> and create an app.
2. Add the exact redirect URI `http://127.0.0.1:8989/login` to the app
   settings. If you use a different port or path, add that exact URI too.
3. Copy the Client ID (not the secret).
4. Launch Spline with the overrides:

   ```sh
   SPLINE_SPOTIFY_CLIENT_ID=your_client_id \
   SPLINE_SPOTIFY_REDIRECT_URI=http://127.0.0.1:8989/login \
   ./spline
   ```

The redirect URI in `SPLINE_SPOTIFY_REDIRECT_URI` and the URI registered in
the Spotify Developer app must match exactly. The **Trouble signing in?** link
on the gate shows the active redirect URI.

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
  Search with 9 filters; Library with 6 tabs.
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

- **Sign-in fails with `invalid_client` or the default client is rejected:**
  create your own Spotify Developer app as above and set
  `SPLINE_SPOTIFY_CLIENT_ID` and `SPLINE_SPOTIFY_REDIRECT_URI`.
- **Sign-in fails with `invalid_grant` or the code expired:** restart the
  sign-in flow and finish it in the browser without waiting. Check that the
  system clock is correct.
- **Redirect URI error on Spotify:** register the exact URI printed on the
  gate and in `SPLINE_SPOTIFY_REDIRECT_URI`.
- **Sign out / reset login:** use Settings > Account or delete the secret
  store file below. Sign-out clears the OAuth token and the optional sp_dc
  cookie.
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
- **Play next:** the public Web API can only append to the queue. Selecting
  Play next adds the track to the end of the queue and shows that it was
  queued at the end.
- **Playlist delete:** the public Spotify Web API has no true delete for an
  owned playlist. Delete removes the playlist from your library.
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
| `SPLINE_SPOTIFY_CLIENT_ID` | Spotify app client ID (PKCE, no secret). |
| `SPLINE_SPOTIFY_REDIRECT_URI` | OAuth redirect URI. Default `http://127.0.0.1:8989/login`. |
| `SPLINE_SPOTIFY_STORE` | Secret store file path. |
| `SPLINE_SPOTIFY_STREAMING=0` | Disable the integrated librespot player. |
| `SPLINE_SPOTIFY_MARKET` | Market code. Default `US`. |
| `SPLINE_SPOTIFY_DEVICE_NAME` | Connect device name. Default `Spline`. |
| `SPLINE_DISABLE_NATIVE=1` | Disable tray, media controls, notifications, hotkeys, Discord RPC, and single instance. |
| `SPLINE_DISCORD_CLIENT_ID` | Discord application ID for Rich Presence. |
| `SPLINE_THEME=dark\|light` | Start theme mode. |
| `SPLINE_DISABLE_EFFECTS=1` | Disable the wgpu prism ribbon shader. |
| `SPLINE_EXIT_AFTER_MS` | Exit after the given time in milliseconds (tests and screenshots). |
| `SPLINE_FRAME_LOG=1` | Print frame count, average, max, and over-100 ms stats on exit. |

### What was tested

Tested on Linux x64 with a headless Xvfb display:

- `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` (218 tests pass), and
  `cargo build --release -p spline-app` all pass.
- Headless startup with `SPLINE_BACKEND=mock SPLINE_DISABLE_NATIVE=1
  SPLINE_EXIT_AFTER_MS=3000` exits with code 0 and renders the first frame.
- `scripts/slow-server-check.sh` passes against the v0.2.3 binary: with every
  local Web API response delayed by 2 s, settled UI frames stayed under 100 ms
  (settled max 47.70 ms; 0 settled frames over 100 ms; home warmup max
  101.89 ms, library warmup max 79.99 ms), and Home+Search and Library fetch
  only their route data.
- `scripts/rate-limit-check.sh` passes against the v0.2.3 binary: with a
  persistent 429 server (`Retry-After: 59` for 71 s), the app sent 1 request,
  the sticky hold stayed at 0 s without auto-retry or secondary requests, and
  frames stayed under 100 ms (settled max 51.71 ms, 0 over 100 ms).
- 156 app screenshots were recaptured from the v0.2.3 release binary on the
  mock demo library across scenes, themes, and window sizes (plus 2 harness
  PNGs, 158 PNGs total). The About dialog shows Version 0.2.3.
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

- Live Spotify login, real Web API writes, and librespot audio streaming (no
  Spotify credentials and no audio device were available).
- Live production user-token paths with an sp_dc cookie: token mint, follow/
  unfollow and followed list, Friend Activity feed/hide, Blend create/join/
  leave, account attributes/plan fields, and native autoplay context.
- Live queue `set_queue` acceptance, overlay-driven next/back and auto-advance
  redirects, and queue edits syncing to other Spotify clients.
- Live encrypted cache prefetch save timing, live `clear_cache` during engine
  writes, and audible Fade in/out and queue-end autoplay on real hardware.
- Runtime on macOS and Windows. CI builds both targets; the code is
  cfg-gated, but the sandbox could compile and run only Linux.
- Native tray, media controls, notifications, global hotkeys, miniplayer,
  Discord Rich Presence, and single-instance behavior on a real desktop
  session. They degrade without errors when unavailable.
- The Android build path (no Android SDK/NDK or `cargo-apk`).
- The Spicetify runtime against a live Spotify install. Adapters are probed
  against fixtures only.

### Uninstall and data paths

Spline has no installer. To remove it:

1. Delete the `spline` binary (`spline.exe` on Windows) and the extracted
   folder.
2. Delete the secret store file that holds the OAuth token, optional sp_dc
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
4. Delete the audio cache folder if you set one in Settings > Playback. The
   folder holds encrypted librespot cache files. Spline does not download
   offline tracks.
5. For the Spicetify option, run its uninstall command below.

Sign out in the app to clear the OAuth token and sp_dc cookie immediately.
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

- Spline version: 0.2.3.
- Spicetify package version: 0.1.0 (legacy).
- Host: Spotify desktop with Spicetify CLI.
- Uses Spotify data and playback. No external account or backend.
