# Spline

Spline is a Spicetify theme and one extension. It draws a smooth, complete music interface inside the Spotify desktop window. Spotify supplies the catalog, login, and playback.

**Status:** implemented. The theme is in `theme/`. The extension starts at `src/main.ts`. The fixture harness starts at `src/harness/main.tsx`. Build outputs go to `dist/`. The public static landing site is in `site/` and is deployed via a Cloudflare Worker at `https://spline.ennio.vip/`.

## Project and distribution

- The product name is Spline.
- The design, code, and original art belong to Spline.
- The public download site is `https://spline.ennio.vip/`.
- Public GitHub repository: `https://github.com/EnnioMrk/spline` (branch `main`).
- The app uses the Spotify logo mark and the Phosphor Icons set. The site mark, illustrations, covers, and effects are original Spline art.
- Fonts: Roboto Flex and Montserrat are bundled under the SIL Open Font License 1.1. License and attribution files are in `LICENSES/` and `site/assets/fonts/`.

## Public download site

- Site source: `site/`.
- Live site: `https://spline.ennio.vip/`.
- Hosting: Cloudflare Worker.
- Download package: `site/download/spline.zip`.
- Package contents: `theme/color.ini`, `theme/user.css`, `extensions/spline.js`, `install.sh`, `install.ps1`, `manifest.json`, and `INSTALL.md`.
- Package size: `606,825` bytes.
- SHA-256: `c42b843f1c6c9c85e08dd0fbbe1c2b2122da1fda82f13e8201b363613de1a635`.
- The site uses the Spline/Spotify mark and real harness screenshots.

## One-command install

Use the installer for your system:

- macOS and Linux: `curl -fsSL https://spline.ennio.vip/install.sh | sh`
- Windows PowerShell: `irm https://spline.ennio.vip/install.ps1 | iex`

Uninstall commands are on the site and in `INSTALL.md`.

The installers check for the Spicetify CLI and install the official Spicetify CLI automatically when it is missing. They find `spicetify` at `$HOME/.spicetify/spicetify` or on `PATH` on macOS and Linux, and at `%LOCALAPPDATA%\spicetify\spicetify.exe` or `PATH` on Windows. After Spotify is closed, they run `spicetify spotify-updates block`. Uninstall leaves Spotify automatic updates blocked; run `spicetify spotify-updates unblock` (or re-enable updates in the Linux package manager) to allow them again.

The extension waits for delayed Spicetify APIs to initialize. It waits for `Spicetify.Platform`, `CosmosAsync`, and `Player`, and it treats optional APIs such as `Spicetify.Queue` as optional. It uses compatibility fallbacks through `Platform.PlayerAPI`, `Platform.PlaybackAPI`, `Platform.QueueAPI`, and `Player.origin._queue`. On a boot failure, it writes the exact missing API list to `window.__spline` and the console.

The header and fullscreen player include working window controls. On macOS the middle button toggles native fullscreen with the Fullscreen API, and the icon and label follow the fullscreen state. Other platforms use Spotify's desktop window-state transport when available. Artist pages prefer internal Platform or GraphQL data with session caching, dedupe, and bounded 429 retry. Search animation defaults to slide and preserves an explicit Morph choice. Jump back in resolves high-resolution covers through cached internal batching. Page cover backdrops fill the full page height and fade only near the bottom. All app UI icons use Phosphor Icons; brand marks and illustrations stay local.

## Host limits

Spicetify runs inside the Spotify renderer. Some desktop-shell and service features stay outside this scope:

- No EQ, speed, pitch, reverb, or key-lock controls. Do not add fake DSP controls.
- No external backend, account, friends, rooms, cache, downloads, or updater.
- No OS window frame, native login replacement, separate overlay window, OS-global shortcuts, tray, or Discord RPC. In-window window controls toggle native macOS fullscreen or use Spotify's desktop window-state transport and degrade gracefully when it is absent.
- Live Spotify and Spicetify runtime are not available in this environment. Adapter behavior is fixture-probed only. Live runtime behavior remains untested here.

`docs/parity-ledger.md` records each surface, its source state, and the remaining verification work.

## Verification

Run verification separately from documentation edits.

- `test/` contains fixture, normalization, contract, fake-adapter, and motion-token tests.
- `src/harness/main.tsx` renders the UI with fake adapters for demo, worst-case, empty, error, and signed-out states.
- `scripts/screenshot-diff.mjs` captures harness screenshots and compares PNG files.
- `scripts/extract-motion-audit.mjs` writes `docs/motion-audit.json` from `src/ui/motion.ts`.
- `scripts/build-extension.mjs` builds and stages the theme and the single extension file.
- `scripts/install-local.mjs` is a local developer helper for a staged build. It supports `--dry-run`, `--no-apply`, and `--uninstall`. Public users use the one-command installers.

Visual and motion parity evidence is still pending. Treat source presence as structural status only.

## Documents

- [PLAN.md](PLAN.md): scope, architecture, status, and verification plan.
- [PRODUCT.md](PRODUCT.md): product definition, public site context, and evidence on hand.
- [docs/INVENTORY.md](docs/INVENTORY.md): surface-by-surface visual and behavior requirements.
- [docs/MOTION.md](docs/MOTION.md): motion tokens, animation catalog, and motion test rules.
- [docs/COMPATIBILITY.md](docs/COMPATIBILITY.md): Spicetify API map, hard limits, distribution rules, and fail-safe rules.
- [docs/parity-ledger.md](docs/parity-ledger.md): per-ID structural status and pending evidence.
- [docs/motion-audit.json](docs/motion-audit.json): machine-readable copy of the motion tokens in `src/ui/motion.ts`.
