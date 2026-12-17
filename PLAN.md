# Plan: Spline

**Status:** implemented. The public static landing site is in `site/` and is deployed via a Cloudflare Worker at `https://spline.ennio.vip/`. The site provides one-command installers for macOS, Linux, and Windows. Public GitHub repository: `https://github.com/EnnioMrk/spline` (branch `main`).

**Host target:** Spotify desktop with Spicetify CLI. Verified against Spicetify CLI baseline commit `1246195f8ea5d3c4d4233643e81422cff7a54c23` (2026-12-11).

Spline is a Spicetify theme plus one extension. Together they replace the visible Spotify client shell with the Spline interface inside the Spotify window. Spotify supplies authentication, data, and playback.

## 1. Definition of done

The goal is a complete, consistent interface with full feature coverage:

1. **Visual consistency.** Every in-client surface uses the same geometry, color, type, icon, spacing, radius, stacking, and state across the app. Check sizes are `1200 x 780`, `1100 x 705`, and `1920 x 1080`. Dark and light themes are in scope.
2. **Motion consistency.** Entry, exit, interrupt, layout, drag, scroll, and continuous motion use the same trigger, values, duration, curve, and stacking order. Reduced-motion behavior is defined and tested.
3. **Behavior coverage.** Every visible control performs a real Spotify action. No control is decorative or fake.
4. **State coverage.** Loading, empty, error, offline, disabled, hover, focus, pressed, selected, dragging, stacked overlay, long text, and zero-data states are designed and tested.
5. **Documented gaps only.** Every known gap is in the parity ledger with a reason. Unlisted differences are defects.

Host limits and Spotify data shape the interface. Spotify catalog data, lyrics, user names, and recommendations come from Spotify. The OS window frame, login flow, and separate overlay window stay outside the Spicetify renderer. See [COMPATIBILITY.md](docs/COMPATIBILITY.md).

## 2. Distribution and product rules

- The product name is Spline.
- Code, design, and original art are Spline-owned work.
- Public download site: `https://spline.ennio.vip/`.
- Public GitHub repository: `https://github.com/EnnioMrk/spline` (branch `main`).
- The static site is deployed via a Cloudflare Worker at `https://spline.ennio.vip/`.
- Do not use a separate backend. Use Spotify data only.
- Do not add fake DSP controls.
- Keep host-only gaps accurate.
- Do not bypass ads, DRM, region checks, or subscription limits.
- Do not collect credentials or log session tokens.

## 3. What Spicetify can and cannot match

| Area | Spicetify can | Limit |
| --- | --- | --- |
| App UI | Inject CSS and JavaScript into the Spotify renderer. Render a full replacement UI in a fixed, top-layer host. | The native UI stays in the DOM. It must stay mounted and working. |
| Playback | Control and observe playback through `Spicetify.Player`. | No audio graph. No supported EQ, speed, pitch, reverb, or key-lock control. |
| Data | Use `Platform` APIs and `CosmosAsync` for catalog, library, playlists, search, lyrics, and profile data. | APIs are internal and untyped. They change between Spotify versions. Some have no stable equivalent. |
| Chrome | Hide Spotify top bar, side bar, player bar, and page content. Draw the 28 px header and 56 px rail inside the Spotify window. | Cannot make the OS window frameless, transparent, or rounded. In-window minimize, maximize or restore, and close controls toggle native macOS fullscreen or use Spotify's desktop window-state transport when available and degrade gracefully when absent. |
| Separate windows | Nothing. An extension runs in the main Spotify renderer. | The always-on-top overlay player, tray, taskbar thumbar, touch bar, and OS-global shortcuts need a companion native process. |
| Login | Style parts of the native login route. | Spline has no own email/register/reset flow. Native login stays in control. |
| Content | Map Spotify data into Spline layouts. | External recommendation engines, social graphs, listening rooms, global stats, and exact lyrics are not available. |

**Consequence:** this project replaces the in-window Spotify client surface. It does not replace the Spotify window frame, pre-login screens, or native service dialogs.

## 4. Architecture

### 4.1 Replace the shell; do not restyle Spotify

A CSS-only reskin fails. Spotify's DOM does not have the nested panels, cards, menus, or motion states the interface needs.

The system renders its own application inside Spotify:

```text
Spotify renderer
├── Native Spotify app (stays mounted; hidden and inert while the host is healthy)
│   ├── authentication, playback engine, catalog and library services
│   └── native login page (shown when signed out or when the host fails safe)
├── Theme CSS (theme/color.ini + theme/user.css)
│   ├── hides native chrome before first paint
│   └── paints the boot canvas so Spotify does not flash
└── Extension host (#spline-root, fixed, full viewport, top layer)
    └── Shadow DOM
        ├── AppFrame: header, rail, page panel, mini player, drawers
        ├── Scene router: home, library, liked, playlist, album, artist, local, fullscreen player
        ├── Overlay layer: dialogs, popovers, context menus, tooltips, toasts
        ├── Effects: PrismRibbons canvas, CoverVeil WebGL layer, lyrics canvas, cover backdrop
        └── Adapters: normalized Spotify data, playback clock, settings
```

### 4.2 Why an extension, not a custom app

A custom app renders one page in Spotify's content area. It cannot draw the rail, header, player, or fullscreen layer on every route. A Spicetify extension loads at startup as one bundle and can render above all routes. The theme handles native hiding and boot paint. No custom app is needed.

### 4.3 Host boundary

| Rule | Reason | Source |
| --- | --- | --- |
| Never unmount or remove the native app root. Hide it with CSS and `inert`; release all changes on sign-out or crash. | Spotify owns playback, auth, and data in that tree. | `src/host/nativeShell.ts` |
| Keep all host selectors in one module with runtime probes. | Minified classes and test IDs change. | `src/host/selectors.ts` |
| Mount inside a Shadow DOM. | Spotify global CSS cannot alter Spline, and Spline CSS cannot leak into native Spotify. | `src/host/mount.tsx` |
| Bundle React, React DOM, and Framer Motion with the extension. Do not build on `Spicetify.ReactComponent`. | Spline uses React 19 and its own primitives. Spotify component APIs are private and unstable. | `package.json`, `src/ui/` |
| Use an internal router and history stack. | Spotify route changes mount native pages and can race the host. Native history stays untouched. | `src/stores/app.ts`, `src/app/AppFrame.tsx` |
| Use a fail-safe recovery. On boot error, missing API, or three render crashes, unmount the host, remove hiding styles, and show native Spotify with a notice. | The user must not lose playback or account access. | `src/main.ts`, `src/host/crashGuard.tsx` |
| Wait for delayed Spicetify APIs to initialize. Wait for `Spicetify.Platform`, `CosmosAsync`, and `Player`. Treat optional APIs such as `Spicetify.Queue` as optional. | Spotify can inject APIs after the extension starts. A missing optional API must not stop boot. | `src/main.ts`, `src/spicetify/` |
| Use compatibility fallbacks through `Platform.PlayerAPI`, `Platform.PlaybackAPI`, `Platform.QueueAPI`, and `Player.origin._queue`. | API names and shapes change between Spotify builds. | `src/spicetify/` |
| Write the exact missing API list to `window.__spline` and the console on a boot failure. | Support needs the exact failed dependency. | `src/main.ts` |
| Listen for auth and route events. On sign-out, yield to the native login page. After sign-in, remount and restore the last route. | Native login and session refresh stay reliable. | `src/main.ts`, `src/host/storage.ts` |
| Accept only Spotify domains for data and images. No remote scripts. | Security, CSP, and privacy. | `src/spicetify/fetch.ts`, `src/spicetify/platform.ts` |

### 4.4 Render and state rules

- Normalize all Spotify entities into a small model (`Track`, `Artist`, `Album`, `Playlist`, `User`, `Cover`, `Lyrics`). Scenes do not read Spotify objects directly.
- Keep playback position in a clock object. Use `Spicetify.Player.getProgress()` as the anchor. Extrapolate from `performance.now()` while playing. Resync on `songchange`, `onplaypause`, seek, and periodic checks. Do not rerender a page every progress event.
- Send 60 fps values (timeline, karaoke fill, volume drag) through refs, CSS variables, or motion values. React state holds discrete UI values only.
- Put UI state in small stores: player, queue, library cache, scene data, overlays, settings, toasts. Persist settings and caches under a `spline:` key.
- Page transitions are 200 ms and short. Do not add a route-level animation framework that remounts whole trees. Keep pages alive only where needed (home and library).
- Fonts, icons, and styles live inside the shadow root. Spline bundles Roboto Flex and Montserrat (OFL); reading text uses the system UI stack.

## 5. Data and API map

Detailed API notes and probes are in [COMPATIBILITY.md](docs/COMPATIBILITY.md). The adapter layer is the only code that calls Spicetify.

| Capability | Current source | Risk | Behavior |
| --- | --- | --- | --- |
| Playback state and control | `src/spicetify/player.ts` | Low | Required. Fail-safe if missing. |
| Queue read | `src/spicetify/queue.ts` | Medium | Read current, previous, and next items. |
| Queue remove and add | `src/spicetify/queue.ts` | Medium | Remove uses the build queue shape. Undo re-adds when exact restore is unavailable. |
| Queue reorder | `src/spicetify/probes.ts`, `src/spicetify/queue.ts` | High | Probe known reorder methods per build. Disable drag when no method exists. |
| Library save/remove | `src/spicetify/library.ts` | Medium | Use Platform API first, then Spotify Web API fallback. |
| Playlists | `src/spicetify/playlists.ts` | Medium | Use Platform API first, then Spotify Web API fallback. |
| Search and catalog | `src/spicetify/search.ts`, `src/spicetify/catalog.ts`, `src/spicetify/internal.ts` | High | Prefer internal Platform, GraphQL, and pathfinder data. Artist pages cache and dedupe requests, retry 429 with `Retry-After`, and keep optional failures non-fatal. Parse into normalized models. |
| Home feed | `src/spicetify/home.ts` | High | Use Spotify playlists, recent items, top items, and saved albums. Jump back in keeps high-resolution covers and resolves low-res covers through cached internal batching. |
| Window controls | `src/spicetify/window.ts`, `src/app/WindowControls.tsx`, `src/app/windowControlState.ts`, `src/model/adapter.ts` | Low | On macOS toggle native fullscreen through the HTML Fullscreen API with webkit fallbacks and track fullscreenchange and resize. On other platforms use Spotify desktop window-state transport. Close fallback posts shutdown then closes the window. Probe every optional API. |
| Lyrics | `src/spicetify/lyrics.ts`, `src/spicetify/appleMusic.ts`, `src/spicetify/lrclib.ts`, `src/spicetify/netease.ts`, `src/spicetify/lyricsOvh.ts` | High | Fetch Apple Music, LRCLIB, NetEase, Lyrics.ovh, and Spotify. List every source that returns lyrics. Use word fill when word timing exists. |
| Cover art and colors | `src/effects/colorExtract.ts`, `src/effects/PageCoverBackdrop.tsx` | Low | Preload the next cover. Use a neutral cover when extraction fails. Never use placeholder covers as a page backdrop. Cover backdrops fill the page height and fade only near the bottom. |
| App icons | `src/ui/icons.tsx`, `src/ui/playerMorphIcons.tsx` | Low | Use `@phosphor-icons/react` for all app UI icons. Use the Spotify logo mark and keep original illustrations local. |
| Local files | `src/spicetify/library.ts`, `src/spicetify/playlists.ts`, `src/scenes/LocalFilesScene.tsx` | Medium | Show local data when the Platform API returns it. |
| User and profile | `src/spicetify/user.ts` | Medium | Read-only Spotify profile, top artists, and top tracks. |
| Settings and shortcuts | `src/stores/app.ts`, `src/app/GlobalKeys.tsx` | Low | In-window shortcuts only. Persist own settings only. |
| Login | Native Spotify login | Host | Yield to native login. No separate credentials. |

**Hard rule:** no external Spline backend or account. No YouTube or SoundCloud resolver. Public lyric sources and Spotify are the only lyric backends. Spotify is the only catalog backend.

Live Spotify and Spicetify runtime are not available in this environment. Adapter behavior is fixture-probed only. See the latest test run for the current test count. Do not treat fixture probes as live verification.

## 6. Surface scope and status

Full requirements and IDs are in [docs/INVENTORY.md](docs/INVENTORY.md). Per-ID status is in [docs/parity-ledger.md](docs/parity-ledger.md).

| Surface | Source | Status |
| --- | --- | --- |
| Theme boot and native hiding | `theme/`, `src/host/` | Present in source. Live check pending. |
| App frame, header history, rail, page panel, scrollbar, backdrop | `src/app/AppFrame.tsx`, `src/ui/primitives/ScrollArea.tsx`, `src/effects/PageCoverBackdrop.tsx` | Present in source. Verification pending. |
| Mini player, cover, text swap, transport, volume, timeline | `src/app/MiniPlayer.tsx`, `src/ui/playerMorphIcons.tsx` | Present in source. Verification pending. |
| EQ, speed, and pitch controls | Host limit | Absent by design. No fake DSP. |
| Queue drawer, rows, remove, undo, drag reorder | `src/app/QueueDrawer.tsx` | Present in source. Reorder and undo depend on runtime probes. |
| Search overlay, morph, filters, history, results | `src/app/SearchOverlay.tsx` | Present in source. Users filter hides when the adapter reports no user search. |
| Dialogs, dropdowns, context menus, tooltips, toasts | `src/overlays/`, `src/ui/primitives/` | Present in source. Verification pending. |
| Home hero, PrismRibbons, My Blend, shelves, states | `src/scenes/HomeScene.tsx`, `src/effects/PrismRibbons.tsx`, `src/effects/DailyMixCover.tsx` | Present in source. Uses Spotify-backed sources. |
| Library, Liked Songs, playlist, album, artist, local files | `src/scenes/LibraryScene.tsx`, `src/scenes/CollectionScene.tsx`, `src/scenes/ArtistScene.tsx`, `src/scenes/LocalFilesScene.tsx` | Present in source. Verification pending. |
| Fullscreen player, frame glass, notches, CoverVeil, lyrics | `src/scenes/FullscreenPlayer.tsx`, `src/effects/CoverVeil.tsx`, `src/effects/veilEngine.ts`, `src/effects/LyricsCanvas.tsx` | Present in source. Original color veil effect and lyrics canvas. |
| Settings and profile modals | `src/overlays/SettingsModal.tsx`, `src/overlays/ProfileModal.tsx` | Present in source. Account and profile stay read-only. |
| External account, friends, rooms, YouTube/SoundCloud, cache, updater, connectivity wall | Host limit | Absent by design. |
| Native login and OS window chrome | Host-only | Native Spotify stays in control. |
| Separate overlay, global shortcuts, Discord RPC, tray | Host-only | Needs a companion process. Not part of this build. |
| Public landing site and download | `site/` | Present and deployed via a Cloudflare Worker at `https://spline.ennio.vip/`. |

## 7. Design and motion system

Spline uses its own tokens, motion values, and original art. Roboto Flex and Montserrat are OFL fonts; reading text uses the system UI stack.

- **Theme tokens:** `src/ui/tokens.css` defines the dark and light tokens. `theme/color.ini` and `theme/user.css` handle Spicetify theme colors, native hiding, and boot paint.
- **Typography and fonts:** `src/assets/fonts/` bundles Roboto Flex and Montserrat (OFL). `src/ui/tokens.css` declares the font faces, stacks, and the system UI fallback.
- **Icons:** `src/ui/icons.tsx` and `src/ui/playerMorphIcons.tsx` use `@phosphor-icons/react`. The logo uses the Spotify mark. Non-icon illustrations and covers are original Spline assets. The public site uses the Spline lockup.
- **Primitives and overlays:** `src/ui/primitives/` and `src/overlays/` implement the shared controls, dialogs, menus, tooltips, and toasts.
- **Motion:** [docs/MOTION.md](docs/MOTION.md) lists the shared curves, springs, and every animation family. `src/ui/motion.ts` is the single motion module. `docs/motion-audit.json` is the generated token audit. `test/motion.test.ts` checks token values when run separately.
- **Effects:** `src/effects/` contains the prism-ribbon hero canvas, the CoverVeil WebGL veil engine, the lyrics canvas, Daily Mix mosaic art, original color extraction, and the cover backdrop. Placeholder covers never render as a page backdrop. Page and My Blend backdrops fill the full page height.

## 8. Repository layout

```text
theme/
  color.ini
  user.css
src/
  main.ts                    # extension entry; waits for Spicetify; owns lifecycle
  host/
    selectors.ts             # every native selector and probe
    nativeShell.ts           # hide, inert, release, restore notice
    mount.tsx                # shadow root, style injection, portal target
    crashGuard.tsx           # error boundary and fail-safe counter
    keys.ts                  # recovery chord and corner-click fallback
    storage.ts               # local storage under spline:
  spicetify/
    index.ts                 # adapter factory
    fetch.ts                 # CosmosAsync wrapper
    probes.ts                # runtime API and selector checks
    player.ts queue.ts library.ts playlists.ts catalog.ts home.ts
    search.ts lyrics.ts user.ts platform.ts window.ts internal.ts
  model/
    types.ts normalize.ts adapter.ts
  stores/
    app.ts
  ui/
    tokens.css motion.ts icons.tsx playerMorphIcons.tsx portal.tsx
    primitives/
  app/
    AppFrame.tsx MiniPlayer.tsx QueueDrawer.tsx SearchOverlay.tsx
    GlobalKeys.tsx actions.tsx clock.ts context.tsx
  scenes/
    HomeScene.tsx LibraryScene.tsx CollectionScene.tsx ArtistScene.tsx
    LocalFilesScene.tsx FullscreenPlayer.tsx shared.tsx
  overlays/
    DialogHost.tsx SettingsModal.tsx ProfileModal.tsx primitives-overlays.tsx
  effects/
    PrismRibbons.tsx CoverVeil.tsx veilEngine.ts LyricsCanvas.tsx
    PageCoverBackdrop.tsx DailyMixCover.tsx colorExtract.ts
  harness/
    main.tsx fakeAdapters.ts fixtures.ts
  assets/
    fonts/ likes-cover.svg local-files-cover.svg my-blend-backdrop.svg
test/
  motion.test.ts normalize.test.ts fixtures.test.ts contract.test.ts
  fake-adapters.test.ts fixtures/
scripts/
  build-extension.mjs install-local.mjs
  extract-motion-audit.mjs screenshot-diff.mjs
site/
  index.html app.js styles.css favicon.svg
  assets/                    # new Spline logo and site images
  download/spline.zip        # public download package
docs/
  INVENTORY.md MOTION.md COMPATIBILITY.md parity-ledger.md motion-audit.json
PRODUCT.md
```

## 9. Implementation status

The project exists as a local implementation and a public site:

- The theme files exist in `theme/`.
- The extension host, fail-safe, recovery, and adapters exist in `src/`.
- The shell, scenes, overlays, effects, and motion module exist in `src/`.
- The browser harness with fake adapters and fixtures exists in `src/harness/` and `test/`.
- The build, install, motion-audit, and screenshot-diff scripts exist in `scripts/`.
- The public static landing site exists in `site/` and is deployed via a Cloudflare Worker at `https://spline.ennio.vip/`.
- The site provides one-command installers:
  - macOS and Linux: `curl -fsSL https://spline.ennio.vip/install.sh | sh`
  - Windows PowerShell: `irm https://spline.ennio.vip/install.ps1 | iex`
- Uninstall commands are on the site and in `INSTALL.md`.
- The installers check for the Spicetify CLI and install the official CLI automatically when missing, find it at `$HOME/.spicetify/spicetify` or `PATH` on macOS and Linux and at `%LOCALAPPDATA%\spicetify\spicetify.exe` or `PATH` on Windows, and run `spicetify spotify-updates block` after Spotify is closed. Uninstall leaves automatic updates blocked and documents `spicetify spotify-updates unblock`.
- The site offers `site/download/spline.zip` (606,825 bytes; SHA-256 `c42b843f1c6c9c85e08dd0fbbe1c2b2122da1fda82f13e8201b363613de1a635`) with `theme/color.ini`, `theme/user.css`, `extensions/spline.js`, `install.sh`, `install.ps1`, `manifest.json`, and `INSTALL.md`.
- The site uses the new Spline logo and real harness screenshots.
- The extension waits for delayed Spicetify APIs. It waits for `Spicetify.Platform`, `CosmosAsync`, and `Player`. It treats optional APIs such as `Spicetify.Queue` as optional and uses compatibility fallbacks through `Platform.PlayerAPI`, `Platform.PlaybackAPI`, `Platform.QueueAPI`, and `Player.origin._queue`.
- Boot failures write the exact missing API list to `window.__spline` and the console.
- The current automated test suite reports 11 files and 106 tests passing.
- Live Spotify and Spicetify runtime remain untested here.
- Public GitHub repository: `https://github.com/EnnioMrk/spline` (branch `main`).

The implementation is structurally complete for many in-window surfaces. These items remain open:

- Record real visual, motion, and behavior evidence. No parity result is recorded here.
- Run live Spotify and Spicetify probes on a target machine.
- Verify queue reorder and undo against the real queue API.
- Verify native hide, leak suppression, and recovery in a live client.
- Verify font loading under the Spotify CSP.
- Confirm the public site, installer scripts, and download package match the current Spline build.

## 10. Verification plan

### 10.1 Visual

- Use deterministic fixtures in the browser harness for pixel tests. Use the same data in every capture.
- Capture `1200 x 780`, `1100 x 705`, and `1920 x 1080` in dark and light. Cover all captures listed by ID in the inventory.
- Compare geometry and color with a small per-channel tolerance. Ignore glyph antialiasing only after a separate font metric check passes.
- Use live Spotify only for smoke and data tests. Never use a live changing feed for a pixel gate.
- Maintain `docs/parity-ledger.md`: ID, source, capture, diff result, status, and gap note.

### 10.2 Motion

- Use `test/motion.test.ts` for shared token and named transition checks. Run it separately.
- Record Spline motion at a fixed frame rate. Check start delay, midpoint, overshoot, settle time, and exit completion.
- Interrupt tests: close search while opening; open queue while page transitions; change track while cover fades; close fullscreen during entry; drag queue row and remove; open dialog over dialog; stack three toasts and dismiss the top one.
- Reduced-motion tests: no transform or blur animation; state changes remain instant and readable.

### 10.3 Behavior and integration

- Adapter tests use recorded API fixtures. The current suite reports 11 files and 106 tests passing. Run it separately after changes.
- Harness tests use fake adapters for search, play, like, add to queue, reorder, remove, undo, create playlist, add to playlist, edit details, open artist, open album, fullscreen, settings persistence.
- Live smoke tests need a real Spotify and Spicetify session. Run them on the target OS and Spotify build. Live runtime remains untested here.

### 10.4 Performance budgets

| Metric | Budget |
| --- | --- |
| Time from Spotify window ready to Spline first paint | 400 ms or less on a target machine |
| Idle CPU in Spline | 1% or less after 30 seconds idle |
| Idle animation frame rate | 24 fps idle and 60 fps active for the hero ribbons; no loops for static pages |
| Active motion | 60 fps sustained; no frame over 34 ms during normal transitions |
| Lyrics stage at 1080p | 60 fps sustained; render layer at or below 50% scale |
| Extension bundle | 600 KB compressed or less, excluding fonts |
| Memory after 30 minutes | Stable; no growth over 50 MB after cache warm-up |

## 11. Risks

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Public download contents change | Manifest and site facts go stale | Rebuild the package and update the version, size, and SHA-256 facts. |
| Public download becomes stale | Visitors install an old package | Record the archive size and SHA-256. Update the package and installer scripts when the build changes. |
| One-command installer runs remote scripts | Users trust the site URL | Serve `install.sh` and `install.ps1` only from `https://spline.ennio.vip/`. Keep uninstall commands on the site and in `INSTALL.md`. |
| Delayed or optional APIs break boot | Blank UI or failed startup | Wait for `Spicetify.Platform`, `CosmosAsync`, and `Player`. Treat `Queue` as optional. Use `Platform.PlayerAPI`, `Platform.PlaybackAPI`, `Platform.QueueAPI`, and `Player.origin._queue` fallbacks. Write the exact missing API list to `window.__spline` and the console. |
| Spotify updates break selectors or APIs | Blank UI or broken controls | Single selector module, runtime probes, contract fixtures, fail-safe restore, pinned versions. |
| Native dialogs or promos render over Spline | Visual break and blocked controls | Suppress known layers, observe DOM additions, test leak matrix, keep a native recovery path. |
| Font and platform rasterization differ | Pixel diff fails on Windows or Linux | Separate geometry gate from glyph raster gate. Check bundled fonts under the Spotify CSP. |
| Data has no Spotify equivalent | Missing shelves, social features, blends | Adapt or omit. List every difference. Never fake content. |
| Audio controls have no API | Temptation to add fake EQ or speed controls | Do not add those controls. Keep only read-only facts that are real. |
| Lyrics are line-level only | Karaoke word fill is not available | Use word fill only with timed words. Use line-level fade and active scale otherwise. List the gap. |
| Fixture probes differ from live Spotify | Adapter works in harness but fails in the client | Run live probes before claiming support. Keep fail-safe active. |
| Visual effects cost too much | Dropped frames on the player and lyrics | Precompute, cap DPR, pause offscreen, avoid filters on moving layers, profile in target Spotify builds. |
| Native Spotify account or playback damage | User harm | No DRM or ads bypass, fail-safe, no credential capture, no token logging. |
| Scope grows into a separate window app | Project loses focus | Keep host-only features out of this build. Add them only as a separate helper if the user asks. |

## 12. Decisions

1. **Use Spotify data only.** Do not connect to external services.
2. **Replace the shell in a shadow-root extension.** Do not restyle the native DOM and do not use a custom app as the main container.
3. **Bundle own React and UI primitives.** Do not depend on native Spotify components.
4. **Use Spline-owned code, design, and art.** The product name is Spline.
5. **Keep unsupported audio controls out.** Do not show controls that do nothing.
6. **Keep the in-window scope.** The separate overlay player, OS-global shortcuts, tray, and Discord RPC stay host-only.
7. **Target dark theme first, then light.** Both are in scope.
8. **Pin supported Spotify builds.** Each new build needs a probe run before support is claimed.
9. **Use the browser harness for pixel and motion gates.** Live Spotify checks behavior and integration.
10. **Write a parity ledger.** A difference without a ledger entry is a bug.
11. **Publish the Spline landing site, one-command installers, and download at `https://spline.ennio.vip/` via a Cloudflare Worker.** Use the public GitHub repository `https://github.com/EnnioMrk/spline` on branch `main`.

## 13. Open items for the user

- Run live verification on a machine with Spotify and Spicetify.
- Capture fixture states for visual diff.
- Decide whether a separate companion helper is needed for the overlay player, global shortcuts, and Discord RPC. Default: keep it out of this build.
- Confirm the public site copy, installer scripts, and download package match the current Spline build.
