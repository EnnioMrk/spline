# Spline Compatibility and Limits

This document defines what the Spicetify host can support, how Spline handles the host, and where the host limits apply.

## 1. Distribution and product rules

### 1.1 Distribution

| Rule | Meaning |
| --- | --- |
| Product name | Spline. |
| Public site | Public static landing site at `https://spline.ennio.vip/`, deployed via a Cloudflare Worker. |
| Site source | The site lives in `site/`. |
| Public repository | `https://github.com/EnnioMrk/spline` (branch `main`). |
| Code and design | Spline-owned code, design tokens, and original art. |
| Interface | Complete in-window music interface designed for Spotify desktop with Spicetify. |

Spline bundles Roboto Flex and Montserrat under the SIL Open Font License. Reading text uses the system UI stack. The app uses the Spotify logo mark and original Spline illustrations, covers, and backdrop art. App UI icons use Phosphor Icons (`@phosphor-icons/react`) under the MIT license.

### 1.2 Spotify and Spicetify

Spicetify changes the installed Spotify client files and injects a theme, extensions, and custom apps. See the [Spicetify README](https://github.com/spicetify/cli) and [extension documentation](https://spicetify.app/docs/development/extensions).

- Modifying the client can conflict with Spotify terms. Use only with the user's acceptance.
- Do not bypass ads, DRM, region checks, or subscription limits.
- Spotify updates can break selectors and internal APIs at any time. Pin supported versions and detect breakage.
- Do not collect credentials. Do not copy session tokens into logs, analytics, or remote services.
- No remote code loading. All code ships in the extension bundle.

### 1.3 Public download site

- Live site: `https://spline.ennio.vip/`.
- Hosting: Cloudflare Worker.
- Public GitHub repository: `https://github.com/EnnioMrk/spline` (branch `main`).
- Site source: `site/`.
- Static site assets: `site/index.html`, `site/styles.css`, `site/app.js`, and `site/favicon.svg`.
- Site visuals: Spline lockup and real harness screenshots.
- Download package: `site/download/spline.zip`, 606,825 bytes, SHA-256 `c42b843f1c6c9c85e08dd0fbbe1c2b2122da1fda82f13e8201b363613de1a635`.
- Package contents: `theme/color.ini`, `theme/user.css`, `extensions/spline.js`, `install.sh`, `install.ps1`, `manifest.json`, and `INSTALL.md`.
- Installer for macOS and Linux: `curl -fsSL https://spline.ennio.vip/install.sh | sh`.
- Installer for Windows PowerShell: `irm https://spline.ennio.vip/install.ps1 | iex`.
- Uninstall commands are on the site and in `INSTALL.md`.
- The installers check for the Spicetify CLI and install the official Spicetify CLI automatically when it is missing. They find it at `$HOME/.spicetify/spicetify` or `PATH` on macOS and Linux, and at `%LOCALAPPDATA%\spicetify\spicetify.exe` or `PATH` on Windows.
- During install, after Spotify is closed, the installers run `spicetify spotify-updates block`. Failures are warnings on macOS and Windows; on Linux the installer calls the command and prints the package-manager note.
- Uninstall leaves Spotify automatic updates blocked. The docs give `spicetify spotify-updates unblock` and the Linux package-manager note.

## 2. Spicetify host facts

| Fact | Evidence | Consequence |
| --- | --- | --- |
| Extensions are single JavaScript files loaded into the Spotify page. | Spicetify docs, Extensions; CLI `src/apply/apply.go` adds `<script defer src="extensions/...">` before `</body>`. | Bundle the extension as one file. Use `.mjs` only if module loading is needed and verified. |
| Themes provide `color.ini` and `user.css`. `theme.js` is optional. | Spicetify docs, Themes. | Use `user.css` for native hiding and boot paint. Do not put logic there. |
| Custom apps render in the content route, not over the whole shell. | Spicetify docs, Custom Apps; CLI route insertion. | Do not use a custom app as the main container. |
| Extensions get `Spicetify.Player`, `Platform`, `CosmosAsync`, `Queue`, `Keyboard`, `LocalStorage`, React, and native component wrappers. | Spicetify docs; `globals.d.ts`; `src/jsHelper/spicetifyWrapper/core.js`. | Build adapters on this surface. Use own React for rendering. |
| `Spicetify.Player` exposes playback control, progress, shuffle, repeat, volume, like, and events. | `globals.d.ts` `namespace Player`; `core.js`; `player-events.js`. | Playback parity is feasible. |
| `Spicetify.Platform` is untyped (`const Platform: any`). Public docs list only a subset. | `globals.d.ts`; `src/jsHelper/spicetifyWrapper/platform.js` resolves APIs from a registry at runtime. | Probe every method. Never assume a Platform API exists. |
| Queue exposes `nextTracks`, `prevTracks`, `queueRevision`, `track`, plus `addToQueue` and `removeFromQueue`. Reorder is not documented. | `globals.d.ts`; `player-events.js`. | Queue read and remove are feasible. Reorder needs a probed internal method. |
| `CosmosAsync` wraps Spotify internal endpoints and injects auth headers for Spotify hosts. | `platform.js` `addProxyCosmos`. | Use Spotify GraphQL/Web API only. GraphQL operation IDs are version-sensitive. |
| Native DOM is the live Spotify React tree. | Host behavior and Spicetify injection. | Keep it mounted. Hide it; never remove it. |
| Native Spotify UI uses minified, changing class names; some test IDs and roles survive longer. | Observed in Spicetify selector code such as `topbar.js`, `playbar.js`. | Keep all selectors in one module with fallback probes and a selector health test. |

## 3. Hard host boundaries

| Feature | Why Spicetify cannot match | Decision |
| --- | --- | --- |
| Frameless, transparent window with rounded outer corners | The OS and Spotify window own the frame. Page CSS cannot change the native window style. | Host-only. Spline draws its 28 px header inside the client. In-window minimize, maximize or restore, and close controls toggle native macOS fullscreen through the Fullscreen API on macOS or use Spotify's desktop window-state transport on other platforms when the build exposes it, hide native buttons through the host UI client, and degrade gracefully when the transport is absent. |
| Always-on-top overlay player and its lyrics tray | Spicetify runs only in the main renderer. It cannot create a native window. A browser popup would not be always-on-top and would break playback integration. | Host-only. Optional companion helper. |
| OS-global shortcuts | The renderer cannot register shortcuts outside the Spotify window. | Host-only. In-window shortcuts only. Optional helper for global ones. |
| Tray, taskbar thumbar, touch bar, dock menu | Native process features. | Host-only. |
| Discord Rich Presence | Needs the Discord IPC socket, not available to the renderer. | Host-only. Optional helper can add it. |
| EQ, speed, pitch, reverb, key lock | No supported audio graph API. The playback engine is internal and protected. | Drop the controls. Do not add fake DSP controls. Do not apply `playbackRate` hacks. |
| External account, friends, requests, listening rooms, share inbox | External backend and social graph. | Drop. Use Spotify identity and links. |
| YouTube and SoundCloud playback, auth, import | Spotify only plays its own catalog and local files. | Drop. Accept only Spotify links in import UI. |
| External cache, downloads, storage manager | Spotify owns its cache. | Drop. |
| Auto-update and custom protocol deep links | Native updater and protocol handler. | Drop. Update through the Spicetify extension install path. |
| Native login, sign-up, password reset | Spotify owns authentication. | Host-only. Yield to native login. |
| Word-level karaoke for all tracks | Source timing varies by track and provider. | Adapt. Use word timing from Apple Music, LRCLIB, or NetEase when present. Otherwise use line fill or plain text. |
| Queue reorder | No public queue reorder API. | Adapt. Probe each build. Disable drag when absent. Never show a drop that does nothing. |
| External content and recommendations | Different catalog, taste model, and social data. Lyrics use public sources: Apple Music, LRCLIB, NetEase, Lyrics.ovh, and Spotify. | Adapt to Spotify data or omit. |

## 4. Native UI quarantine

Spline is healthy only if the native client remains hidden and usable after a failure.

### 4.1 Hide, do not destroy

1. Before the shadow host is ready, `theme/user.css` hides the native shell and paints the boot canvas color (`#090c14` dark, `#e6ebf5` light) to prevent a native flash.
2. `theme/user.css` also reveals native Spotify after 15 seconds if the extension never boots.
3. The extension marks native roots with `data-spline-native="hidden"` and sets `inert` where supported. It never calls `remove()` on Spotify nodes.
4. The extension sets `data-spline-state="active"` while healthy. It sets `data-spline-state="released"` on fail-safe, sign-out, or recovery.
5. The shadow host is `#spline-root` with `position: fixed; inset: 0; z-index: 2147483000; pointer-events: auto`. It sits above native app chrome and native portal layers.
6. On sign-out, boot failure, missing API, render failure, or recovery command, the extension removes the native attributes, clears `inert`, unmounts the host, sets `released`, and shows the native client.

### 4.2 Why `display: none` is mostly avoided

`display: none` can stop layout observers and size-dependent Spotify logic. The current source prefers `visibility: hidden; opacity: 0; pointer-events: none;` on the native chrome plus `inert`. Test whether each root can use `display: none` on the current build without breaking playback. Keep the choice in `src/host/selectors.ts`.

### 4.3 Leak sources to test

| Leak | Handling |
| --- | --- |
| Native right-click menu | Capture `contextmenu` on window. If target is editable, let it pass. Otherwise prevent default and open the Spline menu if an entity is under the pointer. |
| Native tooltips | Native controls have pointer events off while hidden. Add `data-no-tooltip` or CSS where a native layer can still trigger. |
| Spotify promo, upsell, error, and confirm dialogs | Portals in `body`. Observe additions. Hide known generic modal overlays while Spline is active. Unknown dialogs get the native layer raised or fail-safe if they block the user. |
| Native notifications and snackbars | Hide the native snackbar region in `theme/user.css`. Spline toasts replace actions that the adapter performs itself. Actions triggered outside Spline can use a bridge that shows a Spline toast. |
| Native search bar focus and shortcuts | The capture-phase key router in `src/app/GlobalKeys.tsx` takes over owned shortcuts. Blur native inputs when the host mounts. |
| Native window title bar | Keep the title bar or overlay it where the OS allows. Never hide controls that are the only way to close or move the window. |
| Native drag ghost for tracks | Prevent native dragstart on Spline elements. Use own drag ghost and drop targets. |

### 4.4 Native recovery

A visible recovery command exists in `src/host/keys.ts`:

- Press `Ctrl+Alt+Shift+R` to toggle Spline off or on.
- Click the top-left 24 px corner three times within 800 ms to toggle Spline off or on.

The disabled state persists under `spline:disabled:v1` in local storage until the user re-enables it. The extension must not cause a permanent black window. On restore, the extension shows a notice and exposes `window.__spline` with failure details. On a boot failure, it writes the exact missing API list to `window.__spline` and the console.

## 5. Runtime probing and version support

`src/spicetify/probes.ts` runs at boot and returns a capability report. `src/host/selectors.ts` checks the native DOM.

| Probe group | Checks |
| --- | --- |
| Host | `Spicetify`, `Spicetify.Player`, `Spicetify.Platform`, `Spicetify.CosmosAsync`, `Spicetify.Queue`, `Spicetify.LocalStorage` |
| Player | Required methods in `Spicetify.Player`; event delivery for song change and play or pause |
| Playback clock | `getProgress`, `getDuration`, pause, and seek behavior |
| Library | `LibraryAPI.add`, `LibraryAPI.remove`, item state query |
| Playlists | List, read, create, add, remove, reorder, edit details, visibility |
| Queue | Read arrays, `addToQueue`, `removeFromQueue`, optional reorder method paths |
| Search and catalog | Spotify Web API calls, Platform SearchAPI and ArtistAPI probes, GraphQL and pathfinder fallback shapes, and 429 retry behavior |
| Lyrics | Apple Music via iTunes Search and the Lyrically endpoint; LRCLIB; NetEase; Lyrics.ovh; Spotify color-lyrics |
| User | Profile, avatar, top items |
| Local files | `LocalFilesAPI` availability and data |
| Native DOM | Required containers for hiding exist; at least one hide strategy is safe |
| Storage | `Spicetify.LocalStorage`, local storage, and Inert support |

**Version policy**

- A Spotify build is supported only after the probe suite passes in a real session.
- The extension waits for delayed Spicetify APIs to initialize. It waits for `Spicetify.Platform`, `CosmosAsync`, and `Player`, and it treats optional APIs such as `Spicetify.Queue` as optional.
- The extension uses compatibility fallbacks through `Platform.PlayerAPI`, `Platform.PlaybackAPI`, `Platform.QueueAPI`, and `Player.origin._queue`.
- A failed optional probe hides or adapts the related UI. It does not crash the shell.
- A failed required probe (Player, host mount, hiding) triggers fail-safe and writes the exact missing API list to `window.__spline` and the console.
- Fixture probes run against recorded response data. A live check runs against the current Spotify build.
- If Spotify changes an operation ID or endpoint shape, ship a new extension build. Do not fetch operation IDs from remote sources at runtime.

**Current environment limit:** live Spotify and Spicetify runtime are not available in this environment. Adapter behavior is fixture-probed only. Live runtime behavior remains untested here. Do not treat fixture probes as live verification.

## 6. API strategy details

### 6.1 Playback

- Use `Spicetify.Player.play`, `pause`, `togglePlay`, `next`, `back`, `seek`, `setVolume`, `toggleMute`, `setShuffle`, `setRepeat`, `getHeart` or `setHeart` (or LibraryAPI for exact state), and `playUri`. The source is in `src/spicetify/player.ts`.
- Use `Platform.PlayerAPI` and `Platform.PlaybackAPI` as compatibility fallbacks when a direct Player method is absent or delayed.
- Build the clock from `getProgress()` and `getDuration()`. `getProgress` extrapolates from Spotify's state timestamp. Re-anchor on events and when the local clock drifts.
- Do not call internal `Player.origin` unless a probe proves the method and the feature has a fallback. Document each use.
- Context changes (play an album versus a playlist) use `playUri(uri, context)` with the full context when supported. Otherwise play the URI and reflect Spotify's real queue.

### 6.2 Queue

- Read current and upcoming items from `Spicetify.Queue` and `Player.data`. Treat `Spicetify.Queue` as optional. The source is in `src/spicetify/queue.ts`.
- Use compatibility fallbacks through `Platform.QueueAPI` and `Player.origin._queue` when `Spicetify.Queue` is delayed or absent.
- Queue reorder uses only a probed reorder API. The probe paths are in `src/spicetify/probes.ts`. If no method exists, do not show a reorder control that does nothing.
- Remove and add use `removeFromQueue`/`addToQueue` with a `ContextTrack[]` array, including `uid` when the queue entry has one. Do not call a generic `remove` method.
- `CosmosAsync` and Platform calls can resolve with an error object on HTTP errors such as 429. Treat that shape as an error before normalizing it.
- `Spicetify.Player.playUri(uri, context)` expects a context object, not a context URI string. Pass a context object or use the contextless fallback.
- Mute uses `setVolume(0)` when a build ignores `toggleMute`.
- Undo can only re-add when exact restore is unavailable. If it cannot restore the original position, the toast says "Added to end of queue". Do not animate a restore that did not happen.

### 6.3 Library and playlists

- Like and save use `LibraryAPI.add` and `remove` with URIs, with Spotify Web API fallback. The source is in `src/spicetify/library.ts`.
- Library listing uses `RootlistAPI` or Spotify Web API. The source is in `src/spicetify/library.ts`.
- Playlist edits use Platform methods first, then Spotify Web API. The source is in `src/spicetify/playlists.ts`. If a write fails, roll back optimistic UI and show a Spline toast.

### 6.4 Catalog, search, and home

- Use Spotify internal data first, then the Web API through `CosmosAsync`. The source is in `src/spicetify/catalog.ts`, `src/spicetify/search.ts`, and `src/spicetify/home.ts`.
- Artist pages try `Platform.ArtistAPI` or `MetadataAPI`, then `Spicetify.GraphQL` definitions, then runtime-discovered pathfinder hashes before Web API fallback. Base and optional requests have in-flight dedupe, a session cache, bounded 429 retry with `Retry-After` backoff, and optional top-track or album failures that do not break the page. Source: `src/spicetify/catalog.ts`, `src/spicetify/internal.ts`.
- Search animation defaults to `slide`. Stored settings from older builds migrate from the old default `morph` to `slide` unless the user explicitly chose an animation in Settings. Source: `src/stores/app.ts`, `src/app/context.tsx`, `src/app/SearchOverlay.tsx`.
- Home shelves use real Spotify data. If a shelf cannot be fetched, omit it. Do not show a heading for a fake empty shelf.
- Jump back in merges Web API and Platform recents, keeps the highest-resolution duplicate, and resolves low-resolution-only covers through internal Platform or GraphQL track metadata with in-flight dedupe, batching, and a session cache. It does not add Web API cover requests. Source: `src/spicetify/home.ts`.
- Cover URLs come from Spotify image CDNs. Placeholder and missing covers (`UNKNOWN_COVER`) never render as page backdrops on any scene. Page cover backdrops fill the full page height on home, artist, and collection scenes and fade only near the bottom. The My Blend accent layer also fills the page height with the ribbon backdrop anchored at the top. For canvas color extraction, fall back to a neutral color when reads fail. Source: `src/effects/PageCoverBackdrop.tsx`, `src/scenes/HomeScene.tsx`, `src/ui/tokens.css`, `src/model/normalize.ts`, `src/effects/colorExtract.ts`.
- All app UI icons use Phosphor Icons through `src/ui/icons.tsx` and `src/ui/playerMorphIcons.tsx`. Player control swaps keep the spring transition with Framer Motion. The logo uses the Spotify mark; non-icon illustrations stay local.

### 6.5 Window controls

- The header capsule and fullscreen top-right notch show minimize, maximize or restore, and close with 26 px buttons in a 32 px capsule.
- Host calls live behind `WindowAdapter` in `src/model/adapter.ts`. The adapter state carries `isMaximized` and `isFullScreen`. The button label uses Exit fullscreen when fullscreen, Restore when maximized, and Maximize otherwise. The restore icon shows for either maximized or fullscreen.
- On macOS, the middle button toggles native macOS fullscreen like the default green button. Spotify's documented Platform `NativeAPI` exposes window buttons only, with no window fullscreen setter. The adapter probes `Platform.NativeAPI.setFullScreen` first for future builds, then calls `document.documentElement.requestFullscreen()` with `webkitRequestFullscreen` fallback in the click gesture. To exit, it calls `document.exitFullscreen()` with `webkitExitFullscreen` and `webkitCancelFullScreen` fallbacks.
- The adapter tracks fullscreen state through `fullscreenchange`, `webkitfullscreenchange`, `mozfullscreenchange`, and `MSFullscreenChange`, plus window `resize`. It re-hides native buttons after fullscreen changes.
- On other platforms, the Spicetify adapter in `src/spicetify/window.ts` tries `Platform.ControlMessageAPI._updateUiClient.transport` and `Platform.Registry.resolve("EsperantoTransport")`, calls `DesktopWindowState` / `SetWindowState` with payload `Uint8Array([8, state])` (1 restore, 2 maximize, 3 minimize, 4 hidden), and calls `CloseWindow` with an empty payload.
- Close falls back to `CosmosAsync.post("sp://desktop/v1/shutdown", {})` and then `window.close()`. Maximized detection reads window and screen bounds and resyncs on resize.
- Native buttons hide through `ControlMessageAPI._updateUiClient.setButtonsVisibility({ showButtons: false })` or `Platform.NativeAPI.setWindowButtonsVisibility(false)`. Every optional host API is probed and absence does not break boot or fail-safe.

### 6.6 Lyrics

- Fetch these sources for the current track: Apple Music, LRCLIB, NetEase, Lyrics.ovh, and Spotify. The adapter is in `src/spicetify/lyrics.ts`.
- Apple Music uses the iTunes Search API and `https://lyrics.paxsenix.org/apple-music/lyrics`. Parse its enhanced LRC syllable tags into word timings. Source: `src/spicetify/appleMusic.ts`.
- LRCLIB uses `https://lrclib.net/api`. It gives word timing in `lyricsfile`, line timing in `syncedLyrics`, or plain text in `plainLyrics`. Source: `src/spicetify/lrclib.ts`.
- NetEase uses `https://music.163.com/api` through `Spicetify.CosmosAsync`. Parse YRC word timing and LRC line timing. Source: `src/spicetify/netease.ts`.
- Lyrics.ovh uses `https://api.lyrics.ovh/v1` for plain text. Source: `src/spicetify/lyricsOvh.ts`.
- Spotify uses its color-lyrics payload through `CosmosAsync`. Source: `src/spicetify/lyrics.ts`.
- Rank results by sync level: word timing first, then line timing, then plain text. Use the same source order for ties: Apple Music, LRCLIB, NetEase, Spotify, Lyrics.ovh.
- The provider control lists every source that returned readable text for the current track. The user can switch sources without a new request.
- Plain lyrics are untimed. They start at the top and do not seek on click.
- Long lines wrap at the stage edge. A word wider than the stage splits across rows.
- No external lyric backend or account. Respect each source's terms.
- Timing offset and the 6-second free scroll are UI state and work in `src/effects/LyricsCanvas.tsx`.
- These sources have no lyric report endpoint. The report dialog copies debug details when no report method exists.

### 6.7 Local files

- Show local entries when the Platform local-files API returns data. The source is in `src/scenes/LocalFilesScene.tsx` and `src/spicetify/playlists.ts`.
- Local file playback goes through `Spicetify.Player.playUri` with the local URI.
- Drop the standalone cache page. Spotify's own cache is not exposed as a managed library view.

## 7. Code, CSP, and security constraints

- Avoid `eval`, `new Function`, remote script tags, and inline scripts injected from HTML. Vite production builds must not need them.
- The shadow root owns all styles. Use one `<style>` node inside the root. Fonts must load under Spotify's CSP; verify `font-src` with local builds and embed as data URLs if needed.
- All network calls go through `CosmosAsync` or `fetch` to allowed Spotify hosts or the lyric sources named in section 6.6. Do not send analytics. The source is in `src/spicetify/fetch.ts`, the lyric source modules, and `src/spicetify/platform.ts`.
- Sanitize any HTML or Markdown from Spotify data. Prefer text nodes.
- External links open only for allowed Spotify or Spicetify hosts through the platform adapter or `<a target="_blank" rel="noopener noreferrer">`.
- Do not log tokens, cookies, full session objects, or user email addresses.
- Persist only Spline settings, caches, and UI state. Use keys prefixed `spline:`.
- Include the original Spline assets and the OFL fonts. All app UI icons use Phosphor Icons (`@phosphor-icons/react`) under the MIT license.

## 8. Companion helper (later option)

If the user approves a native helper later, it can supply only the host-only features:

- a frameless always-on-top overlay window driven by IPC from Spotify or by its own playback adapter;
- global shortcuts;
- Discord Rich Presence;
- tray and icon integration.

This helper is a separate deliverable. It must not read Spotify tokens, bypass DRM, or change playback outside supported APIs. Spline must work fully without it.

## 9. Compatibility test matrix

| Axis | Values |
| --- | --- |
| OS | Windows 10/11, Linux (X11 and Wayland where Spotify supports it), macOS |
| Spotify | Oldest supported build, current stable, newest build after probe pass |
| Spicetify CLI | Pinned version in docs; one newer version before release |
| Theme | Dark, light, reduced motion, 100%, 125%, 150% scaling |
| Window | 1100 x 705, 1200 x 780, 1920 x 1080, maximized |
| Account | Free with ads, Premium, signed out, expired session, offline |
| Locale | Long-string locales such as German and Russian, right-to-left smoke test if added |
| Network | Fast, slow 3G-like throttling, offline, API error, partial failure |

No cell result is recorded here. Verification runs separately. Any failed cell is a blocker or a documented gap.
