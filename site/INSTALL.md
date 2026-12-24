# Spline — install

Spline is a standalone native Rust Spotify desktop client for macOS, Windows,
and Linux. It uses eframe/egui on wgpu, and spotify-player is the reference for
the player backend. A smaller legacy option restyles the official Spotify
desktop window through Spicetify; see [Spicetify option](#spicetify-option).

## Spline desktop app

Spline is a native app in one process. It has no webview and no dependency on
the Spotify desktop client. The real Spotify backend is the default: Spline
opens a sign-in gate and connects with OAuth PKCE. A bundled demo library is
available with `--demo` or `SPLINE_BACKEND=mock`.

### Download

Get the latest build from GitHub:

https://github.com/EnnioMrk/spline/releases/latest

| Platform | Asset | Contents |
| --- | --- | --- |
| macOS universal (Apple silicon + Intel) | `spline-universal-apple-darwin.tar.gz` | `spline` |
| Windows x64 | `spline-x86_64-pc-windows-msvc.zip` | `spline.exe` |
| Linux x64 | `spline-x86_64-unknown-linux-gnu.tar.gz` | `spline` |
| Android | Optional CI artifact `spline-android` | Unverified `.apk` |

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

1. Extract the archive for your system.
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
3. Spline loads your profile, Home shelves, library, playlists, shows,
   audiobooks, and devices. The refresh token is stored under the key
   `spotify.oauth.token` in Spline's secret store.
4. Sign out from **Settings > Account** or **Profile**. Sign-out deletes the
   stored token and clears session caches.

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
  Connect device.
- Other options: `SPLINE_SPOTIFY_MARKET` (default `US`),
  `SPLINE_SPOTIFY_DEVICE_NAME` (default `Spline`), and
  `SPLINE_SPOTIFY_STORE` (secret store path). The full
  `SPLINE_SPOTIFY_*_BASE` endpoint override list is in
  https://github.com/EnnioMrk/spline/blob/main/app/docs/BACKEND.md.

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
is useful for trying Home, Search, Library, playlists, shows, audiobooks,
queue, fullscreen lyrics, Local Files, settings, and themes.
`SPLINE_MOCK_SIGNED_OUT=1` starts the mock backend at the sign-in gate.

### Features

- Home mixes and shelves; Search with 9 filters; Library with 6 tabs.
- Playlist create, edit, reorder, cover upload, public/private visibility,
  link import, and remove from library.
- Album, artist, show, episode, and audiobook pages with chapters and resume
  state.
- librespot in-app streaming, Spotify Connect devices and transfer, queue
  drawer, fullscreen player with synced and word-timed lyrics from 4
  providers.
- Local folder scan and local playback with play/pause, seek, volume, and
  progress.
- 6-band equalizer, normalize volume, gapless playback, speed control, audio
  cache folder, and pause on device change.
- OS media controls, media keys, tray, notifications, global hotkeys,
  miniplayer, Discord Rich Presence, single-instance forwarding, and dark and
  light themes.

For full details and limits, see https://github.com/EnnioMrk/spline.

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
  store file below.
- **No sound on Linux:** install ALSA (`libasound2`), check `aplay -l`, and
  confirm the output device. PipeWire and PulseAudio need their ALSA plugins.
- **Playback control returns an error or no active device:** Spotify Premium
  is required. Start a player or transfer to a Connect device. With
  `SPLINE_SPOTIFY_STREAMING=0`, Spline only controls an active device.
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
- **Local file playback:** plays one file at a time. Next and previous show
  an error for local files. The EQ, speed, and normalize chain does not apply
  to local playback.
- **Playlist delete:** the public Spotify Web API has no true delete for an
  owned playlist. Delete removes the playlist from your library.
- **Missing features:** crossfade, offline downloads, friends feed, Jam,
  Browse, radio/recommendations, and credits are not available through the
  public Spotify Web API. Spline does not show fake switches for them.
- **Search Users:** the public Spotify Web API does not accept a user search
  type. The Users filter shows a partial-result warning instead of returning
  users.
- **Play next:** the public Web API can only append to the queue. Selecting
  Play next adds the track to the end of the queue and shows that it was
  queued at the end.
- **Rate limits:** Spline reads `Retry-After`, caps waits at 30 seconds, and
  retries up to 3 times before it shows a rate-limit error.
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
  `cargo test --workspace` (146 tests pass), and
  `cargo build --release -p spline-app` all pass.
- Headless startup with `SPLINE_BACKEND=mock SPLINE_DISABLE_NATIVE=1
  SPLINE_EXIT_AFTER_MS=3000` exits with code 0 and renders the first frame.
- 114 app screenshots were recaptured from the final release binary on the
  mock demo library across scenes, themes, and window sizes (plus 2 harness
  PNGs, 116 PNGs total).
- The real backend, OAuth PKCE flow, token refresh, Web API request mapping,
  paging, rate-limit handling, playlist mutations, shows, audiobooks, lyrics
  parsers, local folder scan, local decode, and DSP are covered by tests
  against local mock HTTP fixtures and demo files.

Not tested in the build sandbox:

- Live Spotify login, real Web API writes, and librespot audio streaming (no
  Spotify credentials and no audio device were available).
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
2. Delete the secret store file that holds the OAuth token, audio settings,
   and cache path:
   - `$XDG_CONFIG_HOME/spline/secure-store.json`, or
   - `~/.config/spline/secure-store.json` when `XDG_CONFIG_HOME` is not set.
   - If neither variable is set, Spline tries `spline/secure-store.json` in
     the current working directory. If the store cannot be opened, it falls
     back to `spline-secrets.json`.
   - Set `SPLINE_SPOTIFY_STORE=/path/to/file.json` to use a custom path.
3. Delete the audio cache folder if you set one in Settings > Playback. The
   folder holds librespot audio cache files. Spline does not download offline
   tracks.
4. For the Spicetify option, run its uninstall command below.

Spline stores no other data by default. It has no auto-updater; download a new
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

- Spline version: 0.1.2.
- Spicetify package version: 0.1.0 (legacy).
- Host: Spotify desktop with Spicetify CLI.
- Uses Spotify data and playback. No external account or backend.
