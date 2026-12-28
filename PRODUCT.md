# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

static HTML/CSS/JS

## Users

People who want a native, smooth Spotify desktop client for macOS or Windows. Visitors need to see the Spline client, download the build for their platform, and connect Spotify. A secondary audience uses the official Spotify desktop window with Spicetify and wants the Spline theme and extension.

## Product Purpose

Spline is a native Spotify desktop client built on Spotifast and restyled with the Spline design language. The client lives at https://github.com/EnnioMrk/spline and ships macOS universal and Windows x64 builds. This repository carries the Spicetify theme and extension, the smaller option for the official Spotify desktop window. The website is a public landing page hosted via a Cloudflare Worker at https://spline.ennio.vip/. It focuses on the Spline desktop client, provides macOS and Windows downloads, gives the Spotify connection steps, and keeps the Spicetify option as a small section. The Spicetify repository is https://github.com/EnnioMrk/spicetify-spline on branch `main`.

## Positioning

A smooth, focused music interface for the desktop. Spline combines a drafting-sheet design language with a cobalt signal, a prism-ribbon hero, rounded floating panels, flat layered surfaces, Roboto Flex display type, Montserrat lyrics, and Phosphor icons. The client plays through Spotify Soloist or its built-in librespot player and has no browser engine. The Spicetify option is one theme and one extension, with no separate backend. Spotify supplies the data, login state, and playback.

## Operating Context

Visitors use the site on desktop web. On the site they download the Spline client build for macOS or Windows from the `EnnioMrk/spline` release v0.18.1-beta.3, then follow the Spotify connection steps. The Spicetify option remains below. Its one-command installers are:

- macOS and Linux: `curl -fsSL https://spline.ennio.vip/install.sh | sh`
- Windows PowerShell: `irm https://spline.ennio.vip/install.ps1 | iex`

Uninstall commands are on the site and in `INSTALL.md`. The installers bootstrap the official Spicetify CLI automatically when it is missing and run `spicetify spotify-updates block` after Spotify is closed; uninstall leaves automatic updates blocked and documents `spicetify spotify-updates unblock`. The extension waits for delayed Spicetify APIs to initialize. It treats optional APIs such as `Spicetify.Queue` as optional. It uses compatibility fallbacks through `Platform.PlayerAPI`, `Platform.PlaybackAPI`, `Platform.QueueAPI`, and `Player.origin._queue`. Boot failures write the exact missing API list to `window.__spline` and the console. The build has a fixture harness for local checks because live Spotify and Spicetify runtimes are unavailable in this environment.

## Capabilities and Constraints

- The Spline client ships as one Rust application for macOS and Windows; the build is a restyled Spotifast 0.18.1 beta fork. The Spicetify option ships its own theme, extension, and fixture harness.
- Host-only gaps remain: no EQ, speed, pitch, reverb, or key-lock controls. Do not add fake DSP controls.
- There is no external backend, account system, friends, rooms, cache, downloads, or updater.
- There is no OS window frame, native login replacement, separate overlay window, OS-global shortcut layer, tray, or Discord RPC. In-window window controls on macOS toggle native fullscreen; other platforms use Spotify's desktop window-state transport when available.
- All app UI icons use Phosphor Icons. The app uses the Spotify logo mark; brand wordmark and non-icon illustrations are original Spline assets.
- Live Spotify and Spicetify runtime behavior remains untested here. Adapter behavior is fixture-probed only.
- The public download site at https://spline.ennio.vip/ is deployed via a Cloudflare Worker from the public GitHub repository https://github.com/EnnioMrk/spicetify-spline (branch `main`).
- The site is built with plain static HTML, CSS, and JavaScript.
- The product name is Spline. The site uses the Spline mark and lockup.
- The site offers macOS and Windows downloads for the Spline client from https://github.com/EnnioMrk/spline/releases/tag/v0.18.1-beta.3. As a smaller option, it offers `site/download/spline.zip` for the Spicetify theme and extension, with one-command installers for macOS, Linux, and Windows.
- The palette defaults to cobalt: dark ground `#090c14` with signal `#9dbbff`, light ground `#e6ebf5` with signal `#3157ff`, and site blueprint paper `#e7ecf5` with ultramarine signal `#3157ff`.

## Brand Commitments

- Product name: Spline.
- Mark: the Spotify logo mark (circle with three curved arcs) paired with a geometric Spline wordmark.
- Visual language: a drafting sheet on pale blueprint paper, hard cut corners, one cobalt signal, and small ember registration marks.
- Typography: Roboto Flex for display and labels, the system UI stack for reading text, and Montserrat for lyric specimens. Only OFL fonts are bundled.

## Evidence on Hand

- Theme source: `theme/`.
- Extension source: `src/main.ts`.
- Fixture harness: `src/harness/main.tsx`.
- Built theme and extension: `dist/release/`.
- Extension bundle: `dist/extension/spline.js`.
- Spline client repository: `https://github.com/EnnioMrk/spline` (branch `main`), a fork of `crmne/spotifast`.
- Client downloads: `https://github.com/EnnioMrk/spline/releases/tag/v0.18.1-beta.3` (`Spline-v0.18.1-beta.3-macos-universal.zip`, `Spline-v0.18.1-beta.3-windows-x64.zip`).
- Spicetify repository: `https://github.com/EnnioMrk/spicetify-spline` (branch `main`).
- Public site source: `site/`.
- Live site: `https://spline.ennio.vip/` (Cloudflare Worker).
- Public download: `site/download/spline.zip`, 622,869 bytes, SHA-256 `abc43575d948a5db22f74d321230ec1767ef05da99a38ea08989797b1f664814`.
- Download contents: `theme/color.ini`, `theme/user.css`, `extensions/spline.js`, `install.sh`, `install.ps1`, `manifest.json`, and `INSTALL.md`.
- Installer commands: `curl -fsSL https://spline.ennio.vip/install.sh | sh` for macOS and Linux; `irm https://spline.ennio.vip/install.ps1 | iex` for Windows PowerShell.
- Uninstall commands: on the site and in `INSTALL.md`. Uninstall leaves Spotify automatic updates blocked; docs give `spicetify spotify-updates unblock` and the Linux package-manager note.
- Installers bootstrap the official Spicetify CLI when missing and run `spicetify spotify-updates block` after Spotify closes.
- App UI icons: Phosphor Icons (`@phosphor-icons/react`). Brand marks and non-icon art remain local.
- Site visuals: Spline mark and real screenshots of the Spline desktop client in demo mode (`site/assets/shots/`).
- Product docs: `README.md`, `PLAN.md`, `PRODUCT.md`, `DESIGN.md`, `docs/`.
- Font licenses: `LICENSES/OFL-1.1.txt`, `LICENSES/RobotoFlex.txt`, `LICENSES/Montserrat.txt`.
- No testimonials, press coverage, customer counts, benchmarks, or external proof exist. Do not invent them.

## Product Principles

- Show the interface in use instead of making broad claims.
- State what works and where the host limits are.
- Make the download and installation path direct.
- Keep the copy short, concrete, and free of unsupported promises.
- Treat motion and fine interface details as part of the product.
