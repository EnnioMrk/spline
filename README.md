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
  loopback callback (`http://127.0.0.1:8989/login`), token refresh, sign
  out, and a signed-out sign-in gate. The OAuth token is stored in
  `$XDG_CONFIG_HOME/spline/secure-store.json` (or
  `~/.config/spline/secure-store.json`), mode 0600. Override the path with
  `SPLINE_SPOTIFY_STORE`.
- **Home** — greeting, mix cards from the first three owned playlists,
  recently played, saved albums, and playlists.
- **Search** — overlay with 9 filters: All, Songs, Artists, Albums, Playlists,
  Users, Shows, Episodes, Audiobooks. Search history, paging with Load more,
  and actions on results.
- **Library** — 6 tabs: All, Playlists, Albums, Artists, Shows, Audiobooks;
  grid and list views, search, counts, context menus, and empty/error states.
- **Playlists** — create, edit, reorder, remove tracks, upload a cover (JPEG
  up to 256 KiB), set public or private visibility, import tracks from a
  Spotify link or URI, and remove playlists from the library.
- **Catalog pages** — albums, artists, shows with episode lists and played or
  resume state, and audiobooks with chapters and playback speed.
- **Playback** — native in-app streaming with the librespot fork from
  `spotify-player` (device name default `Spline`), Spotify Connect transfer
  and device list, player bar, queue drawer, fullscreen player with synced and
  word-timed lyrics from 4 providers (LRCLIB, Lyrics.ovh, NetEase, Apple Music
  / Lyrical), shuffle, repeat, like, volume, and mute. Set
  `SPLINE_SPOTIFY_STREAMING=0` to use Web API remote control only.
- **Local files** — folder picker, recursive scan with tags and duration,
  found track list, Play all, per-track play, and real local audio output
  (symphonia decode + rodio/cpal) with play/pause, seek, volume, and progress.
- **Audio controls** — real 6-band equalizer (60, 150, 400, 1000, 2400,
  15000 Hz; ±12 dB; enable toggle; reset flat), normalize volume, gapless
  playback, playback speed (0.5x to 3.5x), audio cache folder, and pause on
  device change. Settings persist.
- **Desktop integration** — OS media controls (MPRIS on Linux, SMTC on
  Windows, Now Playing on macOS), desktop notifications, system tray,
  global media hotkeys, always-on-top miniplayer, Discord Rich Presence, and
  single-instance forwarding. All degrade without errors when unavailable;
  set `SPLINE_DISABLE_NATIVE=1` to disable them.
- **Themes** — dark and light themes parsed from `theme/color.ini` at runtime
  (embedded fallback when no file is found), wgpu prism ribbon, Phosphor
  icons, Roboto Flex display type, and Montserrat lyric type.
- **Demo mode** — `--demo`, `SPLINE_DEMO=1`, or `SPLINE_BACKEND=mock` runs the
  complete UI on a bundled demo library (51 tracks, 6 artists, 8 albums, 4
  playlists, shows, audiobooks, lyrics) with no account or network.

## Platform support

| Platform | Status | Release asset |
| --- | --- | --- |
| macOS (Apple silicon + Intel, universal) | Built by CI | `spline-universal-apple-darwin.tar.gz` (`spline`) |
| Windows x64 | Built by CI | `spline-x86_64-pc-windows-msvc.zip` (`spline.exe`) |
| Linux x64 | Built by CI | `spline-x86_64-unknown-linux-gnu.tar.gz` (`spline`) |
| Android | Optional CI job, unverified | `spline-android` workflow artifact |

The Android path is unverified. See [`app/docs/ANDROID.md`](app/docs/ANDROID.md).
macOS and Windows native paths are cfg-gated and compile checked, but were not
run on macOS or Windows in the build sandbox.

## Download and run

Get the latest release from <https://github.com/EnnioMrk/spline/releases/latest>
or the website <https://spline.ennio.vip/>.

- **macOS / Linux:** extract the `.tar.gz` and run `spline`.
- **Windows:** extract the `.zip` and run `spline.exe`.
- The builds are unsigned. macOS Gatekeeper and Windows SmartScreen can ask
  you to confirm the first launch. See [`site/INSTALL.md`](site/INSTALL.md).
- Spline opens on a sign-in gate. Choose Connect Spotify. The browser opens
  the Spotify consent page and returns to the local callback.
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
The test suite has 146 tests.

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

The current set has 116 PNGs in
[`app/docs/screenshots/`](app/docs/screenshots/) (114 recaptured from the
final release binary plus 2 harness PNGs).

### CI workflows

- [`.github/workflows/test.yml`](.github/workflows/test.yml) runs format,
  clippy, tests, and build on Ubuntu, macOS, and Windows. It runs a Linux Xvfb
  smoke test on the built binary.
- [`.github/workflows/release.yml`](.github/workflows/release.yml) runs on a
  `v*` tag. It builds Linux x64, Windows x64, and macOS universal binaries,
  runs a Linux Xvfb smoke test, uploads the release assets, and publishes a
  GitHub Release with generated notes.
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
| `SPLINE_SPOTIFY_CLIENT_ID` | Override the default public PKCE client ID. |
| `SPLINE_SPOTIFY_REDIRECT_URI` | Override the redirect URI. Default `http://127.0.0.1:8989/login`. A custom Spotify Developer app must register this exact URI, or set this variable to one you registered there. |
| `SPLINE_SPOTIFY_STORE` | Secret store file path. Default `$XDG_CONFIG_HOME/spline/secure-store.json` or `~/.config/spline/secure-store.json`. |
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
| `SPLINE_MULTI_INSTANCE=1` | Skip the single-instance listener (test harnesses). |

Other `SPLINE_SPOTIFY_*_BASE` variables override API base URLs for tests and
self-hosted proxies. See [`app/docs/BACKEND.md`](app/docs/BACKEND.md).

## Honest limits

- The public Spotify Web API does not offer these features, so Spline does not
  show them: crossfade, offline downloads, friends feed, Jam, Browse/new
  releases/categories, radio/recommendations, credits, and real deletion of an
  owned playlist (remove deletes it from your library only).
- Search "All" requests tracks, artists, albums, playlists, shows, episodes,
  and audiobooks. The public Spotify Web API does not accept a user search
  type; the Users filter shows a partial-result warning. Search results page
  by 10.
- Play next is append-only on the public Web API. Selecting Play next adds the
  track to the end of the queue.
- In-app streaming needs Spotify Premium. Login, Web API writes, and librespot
  audio were not tested live in the build sandbox (no Spotify credentials and
  no audio device).
- Local playback plays one file at a time. Next/previous show an error for
  local files. Local playback has play/pause, seek, volume, and progress, but
  does not apply the EQ, speed, or normalization chain.
- Playback speed changes pitch. Pitch correction is not applied.
- The audio cache folder is for the integrated librespot player. It is not an
  offline download store.
- Gapless applies to supported decoded tracks. Crossfade is not implemented.
- On Linux, global shortcuts need X11 (the crate does not support Wayland).
  Tray needs a StatusNotifierItem host and a D-Bus session. Media controls
  need a working session bus. Linux also needs ALSA and the system libraries
  above.
- Discord Rich Presence needs the Discord desktop app and
  `SPLINE_DISCORD_CLIENT_ID`.
- Settings language is a preference; UI labels translate only in part.
- Android files are unverified.
- The direct-download builds are unsigned.

See [`app/README.md`](app/README.md) for detailed behavior and
[`app/docs/BACKEND.md`](app/docs/BACKEND.md) for endpoints and error handling.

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
  zip is the built extension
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
  endpoints, streaming, DSP, local scan
- [`app/docs/PARITY.md`](app/docs/PARITY.md),
  [`app/docs/PARITY-FINAL.md`](app/docs/PARITY-FINAL.md), and
  [`app/docs/PARITY-AUDIT.md`](app/docs/PARITY-AUDIT.md) — feature parity
  notes
- [`app/docs/ANDROID.md`](app/docs/ANDROID.md) — unverified Android notes
- [`app/docs/screenshots/`](app/docs/screenshots/) — 116 current screenshots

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
