# Spline 0.1.0 — install

Spline is one Spicetify theme and one extension. It draws a smooth, complete music interface inside the Spotify desktop window. Spotify supplies the catalog, login, and playback.

## Before you start

Install the Spotify desktop client and open it once so Spotify creates its files. The Spicetify CLI is optional: the Spline installer checks for it and installs the official Spicetify CLI automatically when it is missing.

Spicetify setup guide: https://spicetify.app/docs/getting-started/

## One-command install

The installer closes Spotify automatically. Then run the command for your system.

### macOS and Linux

```sh
curl -fsSL https://spline.ennio.vip/install.sh | sh
```

### Windows

```powershell
irm https://spline.ennio.vip/install.ps1 | iex
```

The installer finds Spicetify on `PATH` or at `$HOME/.spicetify/spicetify` on macOS and Linux, and at `%LOCALAPPDATA%\spicetify\spicetify.exe` or on `PATH` on Windows. When Spicetify is missing, it runs the official Spicetify installer non-interactively and adds the install folder to the current session `PATH`. If that fails, the installer stops with the manual Spicetify install command.

Then the installer downloads `spline.zip` to a temporary folder, copies `theme/` to `<config>/Themes/spline/` and `extensions/spline.js` to `<config>/Extensions/spline.js`, closes Spotify, disables Spotify automatic updates with `spicetify spotify-updates block`, creates the Spicetify backup when needed, selects Spline, and runs `spicetify apply`. It cleans up its temporary files. It never uses sudo or prompts for choices.

On macOS and Windows, a `spotify-updates block` failure is a warning and does not stop the install. On Linux, the Spicetify CLI reports that Spotify automatic updates must be disabled in the package manager that installed Spotify; the installer prints that note and continues.

If the official Spicetify install fails, install Spicetify manually, then run the Spline installer again:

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

### Uninstall

macOS and Linux:

```sh
curl -fsSL https://spline.ennio.vip/install.sh | sh -s -- --uninstall
```

Windows:

```powershell
iex "& { $(irm https://spline.ennio.vip/install.ps1) } -Uninstall"
```

The uninstaller removes `Themes/spline`, `Extensions/spline.js`, and the `spline.js` entry in the Spicetify extensions list. If the current theme is `spline`, it resets the theme to `default`. It does not change other settings.

Uninstall leaves Spotify automatic updates blocked, so it stays simple and does not change global Spotify update policy. To allow automatic updates again, run `spicetify spotify-updates unblock`. On Linux, re-enable updates in the package manager that installed Spotify.

Set `SPICETIFY_CONFIG_DIR` to override the Spicetify config folder. The installer also checks `SPICETIFY_STATE` and the default state folder for an existing backup.

## What is in this archive

- `theme/color.ini`
- `theme/user.css`
- `extensions/spline.js`
- `install.sh`
- `install.ps1`
- `manifest.json`
- `INSTALL.md`

## Manual install

Use this fallback when you cannot run the installer script.

1. Install the Spotify desktop client. Install the Spicetify CLI using the official installer if it is missing, then run `spicetify backup apply` once so the CLI creates its config folder and a backup. The Spline installer closes Spotify automatically before applying and runs `spicetify spotify-updates block`.
2. Extract this archive.
3. Find your Spicetify config folder:

   ```sh
   spicetify -c
   ```

   This prints the config file path. The config folder is its parent folder. Typical default paths: `~/.config/spicetify` on Linux and macOS, `%APPDATA%\spicetify` on Windows. Do not run `spicetify config-dir`; it opens your file manager.
4. Copy `theme/` to `<config>/Themes/spline/`. The folder must contain `color.ini` and `user.css`.
5. Copy `extensions/spline.js` to `<config>/Extensions/spline.js`.
6. Run these commands:

   ```sh
   spicetify config current_theme spline
   spicetify config color_scheme Base
   spicetify config extensions spline.js
   spicetify apply
   ```

7. Open Spotify.

## Install from a repository checkout

If you have the Spline repository and `dist/release` is staged, run:

```sh
node scripts/install-local.mjs
```

The script copies `dist/release/theme` to `<config>/Themes/spline` and `dist/release/extensions/spline.js` to `<config>/Extensions/spline.js`. It then runs the config commands above and `spicetify apply`.

Flags:

- `--dry-run` prints the commands and changes no files.
- `--no-apply` copies files and sets config, but skips `spicetify apply`.
- `--uninstall` removes the theme folder and the extension entry.

Set `SPICETIFY_CONFIG_DIR` to override the config folder.

## Roll back

Run the uninstall command for your system above, or do these steps by hand:

```sh
spicetify config extensions spline.js-
spicetify config current_theme default
spicetify restore backup apply
```

Then delete `<config>/Themes/spline` and `<config>/Extensions/spline.js` if you want the files gone. Use your previous `current_theme` value in place of `default` if you used another theme before Spline.

## If Spline does not mount

Spline keeps the native Spotify interface reachable. If the window hides Spotify and does not draw Spline:

- Press `Ctrl+Alt+Shift+R` (`Cmd+Alt+Shift+R` on macOS), or
- Click the top-left 24 px corner three times within 0.8 seconds.

Either action toggles Spline off and restores the native Spotify interface.

## Verification limits

Live Spotify and Spicetify runtime were not available on the build machine that produced this archive. The adapters are probed against fixtures only. Spotify updates can change selectors and internal APIs. If Spline does not mount on your Spotify version, use the recovery steps above and restore the backup.

## Host-only limits

- No EQ, speed, pitch, reverb, or key-lock controls.
- No external backend, account, friends, rooms, cache, downloads, or updater.
- No OS window frame, native login replacement, separate overlay window, OS-global shortcuts, tray, or Discord RPC.
- In-window window controls use Spotify's desktop window-state transport when the build provides it and fall back gracefully when it is absent.

## About this build

- Spline version: 0.1.0.
- Host: Spotify desktop with Spicetify CLI.
- Uses Spotify data and playback. No external account or backend.
