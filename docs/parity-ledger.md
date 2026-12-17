# Spline Parity Ledger

This ledger records the structural source status for each ID in [INVENTORY.md](INVENTORY.md). It does not record a visual, motion, or behavior pass. Run verification separately and add evidence before you change a pending status.

## Columns

| Column | Meaning |
| --- | --- |
| ID | Inventory ID, for example `SHELL-01` |
| Class | Target parity class: `Match`, `Adapt`, `Host-only`, `Drop`, or a split |
| Source status | What exists in the local source tree |
| Evidence | Recorded verification evidence. `Pending` means no evidence is recorded here. |
| Gap note | Required for every difference or host limit |

## Rules

- `Pending` does not mean pass.
- A row marked `Implemented in source` needs visual, motion, and behavior evidence before it becomes `pass`.
- An `Adapt` row must name the Spotify source and the user-visible difference.
- A `Host-only` or `Drop` row must have no rendered element.
- Do not record a pass without a capture, recording, or test result.
- Re-run the ledger when a supported Spotify build changes.
- Spline has an approved public download site at `https://spline.ennio.vip/`, deployed via a Cloudflare Worker. The site source is in `site/`. The public GitHub repository is `https://github.com/EnnioMrk/spline` (branch `main`).
- The site provides one-command installers: `curl -fsSL https://spline.ennio.vip/install.sh | sh` for macOS and Linux, and `irm https://spline.ennio.vip/install.ps1 | iex` for Windows PowerShell. Uninstall commands are on the site and in `INSTALL.md`.
- The installers install the official Spicetify CLI automatically when it is missing, find it at `$HOME/.spicetify/spicetify` or `PATH` on macOS and Linux and at `%LOCALAPPDATA%\spicetify\spicetify.exe` or `PATH` on Windows, and run `spicetify spotify-updates block` after Spotify is closed. Uninstall leaves Spotify automatic updates blocked; docs give `spicetify spotify-updates unblock` and the Linux package-manager note.
- All app UI icons use Phosphor Icons (`@phosphor-icons/react`) through `src/ui/icons.tsx` and `src/ui/playerMorphIcons.tsx`. Brand marks and non-icon illustrations remain local. Fixture regression: icon source audit passes in `test/regressions.test.ts`.
- The download package `site/download/spline.zip` is 606,825 bytes with SHA-256 `c42b843f1c6c9c85e08dd0fbbe1c2b2122da1fda82f13e8201b363613de1a635`.
- The extension waits for delayed Spicetify APIs to initialize. It treats optional APIs such as `Spicetify.Queue` as optional. It uses compatibility fallbacks through `Platform.PlayerAPI`, `Platform.PlaybackAPI`, `Platform.QueueAPI`, and `Player.origin._queue`. Boot failures write the exact missing API list to `window.__spline` and the console.
- Live Spotify and Spicetify runtime remain untested here. Fixture tests do not replace live runtime checks or visual and motion evidence.
- Public GitHub repository: `https://github.com/EnnioMrk/spline` (branch `main`).

## A. Window, frame, and global surfaces

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| SHELL-01 | Match | Implemented in source, `src/app/AppFrame.tsx` | Pending | Run visual and motion checks. |
| SHELL-02 | Host-only | Not rendered | N/A in renderer | Native Spotify frame stays. |
| SHELL-03 | Match / Adapt | Header history and window-control capsule in source, `src/app/AppFrame.tsx` | Fixture regression: window controls tests pass in `test/regressions.test.ts`; live check pending | Native OS frame stays. Window controls toggle native macOS fullscreen or use Spotify desktop window-state transport when available. |
| SHELL-04 | Match | Implemented in source, `src/app/AppFrame.tsx` | Pending | Run behavior check. |
| SHELL-05 | Adapt | Implemented in source, `src/app/WindowControls.tsx`, `src/app/windowControlState.ts`, and `src/spicetify/window.ts`; 26 px buttons in 32 px capsule, 14 px Phosphor icons, restore/maximize/Exit fullscreen states, close hover `#E81123` | Fixture regressions: macOS fullscreen toggle, fullscreenchange and resize tracking, Exit fullscreen label and restore icon, non-mac SetWindowState payload, close fallback, capsule CSS, and Phosphor icon checks pass in `test/regressions.test.ts`; live check pending | On macOS toggles native fullscreen with `requestFullscreen`/`exitFullscreen` and webkit fallbacks; on other platforms uses `Platform.ControlMessageAPI._updateUiClient.transport` or `EsperantoTransport`; degrades gracefully when absent. |
| SHELL-06 | Match | Implemented in source, `SidebarRail` in `src/app/AppFrame.tsx` | Pending | Run visual check. |
| SHELL-07 | Match | Implemented in source, `BrandMark` in `src/ui/icons.tsx` | Pending | Uses the Spotify logo mark. The public site uses the Spline lockup. |
| SHELL-08 | Match | Implemented in source, `SidebarRail` | Pending | Run behavior check. |
| SHELL-09 | Match | Implemented in source, `SidebarRail` | Pending | Pin, hide, and entry animation need live checks. |
| SHELL-10 | Adapt | Implemented in source, `SidebarRail` and `ProfileModal` | Pending | Uses read-only Spotify identity. |
| SHELL-11 | Match | Implemented in source, `src/app/AppFrame.tsx` | Pending | Run visual check. |
| SHELL-12 | Match | Implemented in source, `src/app/AppFrame.tsx` | Pending | Run motion check. |
| SHELL-13 | Match | Implemented in source, `src/ui/primitives/ScrollArea.tsx`; wrapper height no longer overridden inline | Fixture regression: scroll container CSS check in `test/regressions.test.ts` passes; live check pending | Run interaction check. |
| SHELL-14 | Adapt | Implemented in source, `src/effects/PageCoverBackdrop.tsx`, `src/scenes/HomeScene.tsx`, and `src/ui/tokens.css`; full-page height, bottom-only fades, placeholder covers excluded | Fixture regression: placeholder backdrop guard and full-page backdrop CSS checks pass in `test/regressions.test.ts`; visual harness check confirmed; live check pending | `UNKNOWN_COVER` and missing covers never render as page backdrops. Backdrops fill the full page height and fade only near the bottom. |
| SHELL-15 | Match | Implemented in source, `src/overlays/primitives-overlays.tsx` | Pending | Run motion and pointer check. |
| SHELL-16 | Match | Implemented in source, `DropdownMenu` in `primitives-overlays` | Pending | Run visual and motion check. |
| SHELL-17 | Match | Implemented in source, `src/app/actions.tsx` and `ContextMenuHost` | Pending | Run interaction check. |
| SHELL-18 | Match | Implemented in source, `Dialog` in `primitives-overlays` | Pending | Run motion and focus check. |
| SHELL-19 | Match | Implemented in source, `ToastDeck` in `primitives-overlays` | Pending | Run motion and drag check. |
| SHELL-20 | Match | Implemented in source, `Notch` and `FullscreenPlayer` | Pending | Run visual and motion check. |
| SHELL-21 | Match | Implemented in source, `src/ui/tokens.css` | Pending | Run input and selection check. |
| SHELL-22 | Match | Implemented in source, `src/app/GlobalKeys.tsx`; editable detection uses `composedPath()` across the shadow root | Fixture regression: shadow-root input guard passes in `test/regressions.test.ts`; live check pending | In-window shortcuts only. Run live check. |

## B. Mini player and playback controls

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| PLAY-01 | Match | Implemented in source, `src/app/MiniPlayer.tsx` | Pending | Run visual check. |
| PLAY-02 | Match | Implemented in source, `CoverLayers` in `MiniPlayer` | Pending | Run motion check. |
| PLAY-03 | Match | Implemented in source, `MiniPlayer` and `ScrollableText` | Pending | Run motion and long-text check. |
| PLAY-04 | Match | Implemented in source, `MiniPlayer` | Pending | Run state check. |
| PLAY-05 | Match | Implemented in source, `MiniPlayer` and `playerMorphIcons` | Pending | Run motion check. |
| PLAY-06 | Match | Implemented in source, `Timeline` in `MiniPlayer` | Pending | Run seek and drag check. |
| PLAY-07 | Match | Implemented in source, `HorizontalVolume` in `MiniPlayer` | Pending | Run pointer and key check. |
| PLAY-08 | Drop | Not rendered | N/A in renderer | No audio graph API. No EQ control and no fake DSP. |
| PLAY-09 | Drop | Not rendered | N/A in renderer | No audio graph API. No speed or pitch control and no fake DSP. |
| PLAY-10 | Match | Implemented in source, `MiniPlayer` | Pending | Queue and fullscreen buttons open local overlays. |
| PLAY-11 | Match | Implemented in source, `src/app/actions.tsx` | Pending | Run menu check. |
| PLAY-12 | Adapt | Implemented in source, `StatsNerdsDialog` in `DialogHost` | Pending | Shows only facts from Spotify and the adapter. |

## C. Search overlay

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| SRCH-01 | Match | Implemented in source, `src/app/SearchOverlay.tsx` | Pending | Run motion check. |
| SRCH-02 | Adapt | Implemented in source, `SearchOverlay`, `src/stores/app.ts`, and `src/app/context.tsx`; slide default, explicit Morph preference preserved, old stored morph migrated | Fixture regression: default and migration checks pass in `test/regressions.test.ts`; live check pending | Old builds defaulted to morph; migration moves stored default to slide while explicit choice is kept. |
| SRCH-03 | Match | Implemented in source, `SearchOverlay` | Pending | Run behavior check. |
| SRCH-04 | Match | Implemented in source, `SearchOverlay` | Pending | Run visual and motion check. |
| SRCH-05 | Adapt | Implemented in source, `SearchOverlay` | Pending | Users filter hides when the adapter reports no user search. |
| SRCH-06 | Match | Implemented in source, search adapter in `src/spicetify/search.ts` with Platform, GraphQL, and Web API fallbacks | Fixture regressions: Platform, GraphQL, Web API, and all-failed search tests pass in `test/regressions.test.ts`; live check pending | History uses local storage. Run check. |
| SRCH-07 | Match | Implemented in source, `SearchOverlay` with windowed list | Pending | Run visual and interaction check. |
| SRCH-08 | Match | Implemented in source, `SearchOverlay` | Pending | Run state and timing check. |

## D. Home

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| HOME-01 | Adapt | Implemented in source, `src/scenes/HomeScene.tsx` and `src/ui/tokens.css`; cover backdrop and My Blend ribbon layer fill the page height | Fixture regression: full-page backdrop CSS check passes in `test/regressions.test.ts`; live check pending | Run visual check. Full-page backdrop and bottom-only fade fill the page height. |
| HOME-02 | Adapt | Implemented in source, `HomeScene` and `src/spicetify/home.ts` with Platform fallbacks | Fixture regressions: Platform source choices pass in `test/regressions.test.ts`; live check pending | Hero starts Spotify artist, liked, or playlist context. No external taste engine. |
| HOME-03 | Match | Implemented in source, `src/effects/PrismRibbons.tsx` | Pending | Run frame and state check. |
| HOME-04 | Match | Implemented in source, `HomeScene` | Pending | Run motion check. |
| HOME-05 | Adapt | Implemented in source, `BlendSettingsDialog` in `DialogHost` | Pending | Uses real Spotify source choices. |
| HOME-06 | Adapt | Implemented in source, `HomeScene` and `DailyMixCover` | Pending | Uses Spotify Daily Mix playlists. |
| HOME-07 | Adapt | Implemented in source, `HomeScene` and `src/spicetify/home.ts` with Platform library and recents fallbacks; Jump back in picks highest-resolution cover and resolves low-res covers through cached internal GraphQL batching | Fixture regressions: home fallback, undefined-response, and low-resolution Jump back in cover tests pass in `test/regressions.test.ts`; live check pending | Uses Spotify recent, top, and saved data; no extra Web API cover requests. |
| HOME-08 | Match | Implemented in source, `HomeScene` | Pending | Run state and timing check. |
| HOME-09 | Match | Implemented in source, `HomeScene` | Pending | Run empty state check. |

## E. Library and collection pages

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| LIB-01 | Match | Implemented in source, `src/scenes/LibraryScene.tsx` | Pending | Run visual check. |
| LIB-02 | Match | Implemented in source, `LibraryScene` and `PillTabs` | Pending | Run motion check. |
| LIB-03 | Match | Implemented in source, `LibraryScene` | Pending | Run behavior check. |
| LIB-04 | Match | Implemented in source, `LibraryScene` | Pending | Run grid and list check. |
| LIB-05 | Match | Implemented in source, `LibraryScene` and `shared.tsx` | Pending | Run state check. |
| LIB-06 | Adapt | Implemented in source, `CreatePlaylistDialog` in `DialogHost` | Pending | Uses Spotify playlist create API. |
| LIB-07 | Adapt | Implemented in source, `LocalFilesScene` | Pending | Rail entry exists. Verify the hide rule when the local API is absent. |
| LIB-08 | Drop | Not rendered | N/A in renderer | No external cache or downloads. |
| PL-01 | Match | Implemented in source, `src/scenes/CollectionScene.tsx` | Pending | Run visual check. |
| PL-02 | Adapt | Implemented in source, `CollectionScene` | Pending | Uses Spotify playlist edit API. |
| PL-03 | Match | Implemented in source, `TrackRow` in `src/scenes/shared.tsx` | Pending | Run visual check. |
| PL-04 | Match | Implemented in source, `CollectionScene` | Pending | Run search and sort check. |
| PL-05 | Match | Implemented in source, `CollectionScene`; `ScrollArea` wrapper height fix in `src/ui/primitives/ScrollArea.tsx` and `src/ui/tokens.css` | Fixture regression: scroll container CSS check passes in `test/regressions.test.ts`; live scroll check pending | Run scroll check. |
| PL-06 | Match | Implemented in source, `CollectionScene` | Pending | Run state check. |
| ALB-01 | Match | Implemented in source, `CollectionScene` album mode | Pending | Run disc and layout check. |
| ALB-02 | Match | Implemented in source, `CollectionScene` playlist mode | Pending | External playlists use Spotify data. |

## F. Artist page

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| ART-01 | Adapt | Implemented in source, `src/scenes/ArtistScene.tsx`, `src/spicetify/catalog.ts`, and `src/spicetify/internal.ts`; Platform/GraphQL first, session cache, in-flight dedupe, bounded 429 retry with `Retry-After` | Fixture regressions: internal-first, dedupe/cache, 429 retry, and optional failure tests pass in `test/regressions.test.ts`; live check pending | Uses Spotify internal artist data first, then Web API fallback. |
| ART-02 | Adapt | Implemented in source, `ArtistScene` and `src/spicetify/catalog.ts` | Fixture regression: optional top-track and album failure test passes in `test/regressions.test.ts`; live check pending | Shows real Spotify top tracks; optional sections fail without breaking the page. Full list expands in place. |
| ART-03 | Match | Implemented in source, `ArtistScene` | Pending | Run card check. |
| ART-04 | Adapt | Implemented in source, `ArtistScene` and `ArtistAboutDialog` | Pending | Uses Spotify artist data and biography when present. |
| ART-05 | Match | Implemented in source, `ArtistScene` | Pending | Run state check. |

## G. Queue drawer

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| QUE-01 | Match | Implemented in source, `src/app/QueueDrawer.tsx` and `AppFrame` | Pending | Run motion check. |
| QUE-02 | Match | Implemented in source, `QueueDrawer` | Pending | Run visual check. |
| QUE-03 | Match | Implemented in source, `QueueDrawer` | Pending | Run scroll check. |
| QUE-04 | Adapt | Implemented in source, `QueueDrawer` and `src/app/actions.tsx` | Pending | Undo depends on adapter support. Without exact undo, the action adds to the queue end. |
| QUE-05 | Adapt | Implemented in source, `QueueDrawer` and `src/spicetify/queue.ts` | Pending | Probe-dependent. No reorder method means no reorder action. |
| QUE-06 | Drop | Not rendered | N/A in renderer | No listening rooms or social queue. |
| QUE-07 | Match | Implemented in source, `QueueDrawer` | Pending | Run state check. |

## H. Fullscreen player and lyrics

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| FS-01 | Match | Implemented in source, `src/scenes/FullscreenPlayer.tsx` | Pending | Run motion check. |
| FS-02 | Match | Implemented in source, `src/effects/CoverVeil.tsx` and `veilEngine.ts` | Pending | Original Gaussian blur and swirl-veil engine. |
| FS-03 | Match | Implemented in source, `FullscreenPlayer` and `tokens.css` | Pending | Run visual check. |
| FS-04 | Match / Adapt | Implemented in source, `FullscreenPlayer`, `Notch`, and `WindowControlsNotch` | Fixture regression: fullscreen window-control notch check passes in `test/regressions.test.ts`; live check pending | Window controls notch uses the same window-state adapter; only one real provider exists in the Spotify adapter. |
| FS-05 | Match | Implemented in source, `FullscreenPlayer` | Pending | Run layout and motion check. |
| FS-06 | Match / Adapt | Implemented in source, `src/effects/LyricsCanvas.tsx` | Pending | Line timing is the normal path. Word fill needs word or syllable timing. |
| FS-07 | Adapt | Implemented in source, `FullscreenPlayer` and `DialogHost` | Pending | One provider. Report copies debug details when no report endpoint exists. |
| FS-08 | Match | Implemented in source, `FullscreenPlayer` | Pending | Run rapid track-change check. |

## I. Settings modal

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| SET-01 | Match | Implemented in source, `src/overlays/SettingsModal.tsx` | Pending | Run visual and motion check. |
| SET-02 | Match | Implemented in source, `SettingsModal` | Pending | Run search and motion check. |
| SET-03 | Match | Implemented in source, `SettingsModal` and `src/ui/primitives/controls.tsx` | Pending | Run behavior check. |
| SET-04 | Adapt | Implemented in source, `SettingsModal` account tab | Pending | Read-only Spotify identity. No edits, devices, or deletion. |
| SET-05 | Adapt | Partial in source, `SettingsModal` playback tab | Pending | Shows only Spotify-backed options. No audio output or device-change control unless an adapter supports it. |
| SET-06 | Adapt | Implemented in source, `SettingsModal` shortcuts tab and `GlobalKeys` | Pending | In-window shortcuts only. Run recorder conflict check. |
| SET-07 | Adapt | Implemented in source, `SettingsModal` appearance tab and `src/stores/app.ts` | Fixture regression: search animation default and migration checks pass in `test/regressions.test.ts`; live check pending | Theme, accent, hue, language, sidebar options, cover glow, popup morph, search animation with slide default, reduced motion exist. |
| SET-08 | Drop | Not rendered | N/A in renderer | Host-only overlay settings. |
| SET-09 | Drop | Not rendered | N/A in renderer | Host-only Discord Rich Presence. |
| SET-10 | Drop | Not rendered | N/A in renderer | No YouTube account or playback. |
| SET-11 | Drop | Not rendered | N/A in renderer | No external cache or downloads. |
| SET-12 | Adapt | Implemented in source, `SettingsModal` about tab | Pending | Shows Spline and runtime versions. No updater. |

## J. Other dialogs and overlays

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| OVL-01 | Match | Implemented in source, `src/app/actions.tsx` | Pending | Commands call adapter actions. Run menu matrix check. |
| OVL-02 | Adapt | Implemented in source, `AddToPlaylistDialog` in `DialogHost` | Pending | Uses Spotify playlists. |
| OVL-03 | Adapt | Implemented in source, `ConfirmDialog` in `DialogHost` | Pending | Uses Spotify remove actions. |
| OVL-04 | Drop | Not rendered | N/A in renderer | No external likes import. A separate dialog saves public Spotify playlist links only. |
| OVL-05 | Adapt | Implemented in source, `ShareDialog` in `DialogHost` | Pending | Copies or opens Spotify links. No external share inbox. |
| OVL-06 | Adapt | Implemented in source, `ArtistAboutDialog` in `DialogHost` | Pending | Uses Spotify artist data. |
| OVL-07 | Adapt | Implemented in source, `ReportLyricsDialog` in `DialogHost` | Pending | Copies debug details when the adapter has no report endpoint. |
| OVL-08 | Drop | Not rendered | N/A in renderer | No external updater, connectivity wall, human check, or YouTube sign-in. |
| OVL-09 | Adapt | Partial in source, `src/overlays/ProfileModal.tsx` and `src/spicetify/user.ts` with Platform.UserAPI fallback | Fixture regressions: profile Platform and wrapped-shape tests pass in `test/regressions.test.ts`; live check pending | Keeps identity, avatar, and top items. Drops modules, editor, friends, and social sharing. |
| OVL-10 | Drop | Not rendered | N/A in renderer | No Spotify equivalent for external friends and requests. |

## K. Host-owned and out-of-shell surfaces

| ID | Class | Source status | Evidence | Gap note |
| --- | --- | --- | --- | --- |
| HOST-01 | Host-only | Not rendered | N/A in renderer | Native Spotify login stays in control. Yield to native login. |
| HOST-02 | Host-only | Not rendered | N/A in renderer | Separate overlay player needs a companion helper. |
| HOST-03 | Host-only | Not rendered | N/A in renderer | OS-global shortcuts, tray, thumbar, and touch bar need a companion helper. |
| HOST-04 | Host-only | Not rendered | N/A in renderer | Discord RPC needs a companion helper. |
| HOST-05 | Drop | Not rendered | N/A in renderer | No SoundCloud or YouTube import. Only Spotify playlist links are accepted. |
| HOST-06 | Drop | Not rendered | N/A in renderer | No external account services, social graph, rooms, or global stats. |
| HOST-07 | Drop | Not rendered | N/A in renderer | No external cache, downloads, or storage manager. |
| HOST-08 | Drop | Not rendered | N/A in renderer | No external updater or deep-link handler. |
| HOST-09 | Drop | Not rendered | N/A in renderer | No EQ, speed, pitch, reverb, key lock, or per-track audio override. No fake DSP. |

## L. State coverage matrix

Verification evidence is pending for all state families. Use the harness and live client on a target machine:

| State family | Required cases |
| --- | --- |
| Theme | Dark system, light system, explicit dark, explicit light, cover glow on and off |
| Viewport | 1100 x 705, 1200 x 780, 1920 x 1080, narrow and wide aspect, 125% and 150% OS scale |
| Playback | Idle, loading, playing, paused, buffering, local track, unavailable track, explicit track, long duration |
| Player controls | Shuffle off/on, repeat off/all/one, volume 0/low/high, liked/unliked, seeking, muted |
| Content | Loaded, loading skeleton, empty, no results, error with retry, offline, partial data |
| Text | Normal, long title, long artist list, long unbroken string, non-Latin, emoji, zero counts, huge counts |
| Interaction | Hover, keyboard focus, pressed, selected, dragging, open, closing, disabled |
| Overlays | Single, nested dialog, dropdown over dialog, tooltip near edge, three stacked toasts, toast with action, context menu near edge |
| Motion | Normal and reduced; interrupted entry and exit; rapid track change; rapid route change |
| Session | Signed in, signed out, expired token, session refresh, start during playback, start offline |
