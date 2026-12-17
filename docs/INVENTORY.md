# Spline Surface and Element Inventory

This inventory defines the visual, motion, and behavior requirements for the implemented Spline build. `docs/parity-ledger.md` records the per-ID source status and pending evidence. Each ID uses fixture captures, live captures, status, and gap notes as verification runs.

**Public site:** The public site source is in `site/`. The public GitHub repository is `https://github.com/EnnioMrk/spline` (branch `main`). The site is deployed via a Cloudflare Worker at `https://spline.ennio.vip/`.

**Public install:** The site provides one-command installers:

- macOS and Linux: `curl -fsSL https://spline.ennio.vip/install.sh | sh`
- Windows PowerShell: `irm https://spline.ennio.vip/install.ps1 | iex`

Uninstall commands are on the site and in `INSTALL.md`. The download package `site/download/spline.zip` contains `theme/color.ini`, `theme/user.css`, `extensions/spline.js`, `install.sh`, `install.ps1`, `manifest.json`, and `INSTALL.md`. The archive is 606,790 bytes with SHA-256 `141c684a2165336b2e5cbdbcb7e377d45f163abaed2d2a00ce0148bba8b59aa1`.
The installers bootstrap the official Spicetify CLI when it is missing, find it at `$HOME/.spicetify/spicetify` or `PATH` on macOS and Linux and at `%LOCALAPPDATA%\spicetify\spicetify.exe` or `PATH` on Windows, and run `spicetify spotify-updates block` after Spotify is closed. Uninstall leaves Spotify automatic updates blocked; docs give `spicetify spotify-updates unblock` and the Linux package-manager note. App UI icons use Phosphor Icons; the logo uses the Spotify mark and illustrations stay local.

**Extension boot:** The extension waits for delayed Spicetify APIs to initialize. It waits for `Spicetify.Platform`, `CosmosAsync`, and `Player`. It treats optional APIs such as `Spicetify.Queue` as optional. It uses compatibility fallbacks through `Platform.PlayerAPI`, `Platform.PlaybackAPI`, `Platform.QueueAPI`, and `Player.origin._queue`. Boot failures write the exact missing API list to `window.__spline` and the console. Live Spotify and Spicetify runtime remain untested here.

**Status values**

- **Match:** full visual and behavior parity with Spotify-backed data.
- **Adapt:** same visual language; data or action comes from a different Spotify source.
- **Host-only:** outside the Spicetify renderer. Native or omitted.
- **Drop:** feature with no Spotify meaning or host support. Remove it from the UI.

Geometry is in CSS pixels at 100% scale. Use the running harness and live captures as the final authority when a value here is rounded.

## A. Window, frame, and global surfaces

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| SHELL-01 | Outer app canvas | 6 px inset around the shell; 6 px gap between rail and main column; 4 px gap between page and player; 12 px shell radius; black canvas behind panels; overflow clipped. | Shell fade-in 200 ms ease-out. | `src/app/AppFrame.tsx` | Match |
| SHELL-02 | OS window frame and outer corners | Native Spotify frame remains. The desktop app is frameless and transparent with its own rounded corners and shadow. | None. | `public/site/index.html` BrowserWindow options | Host-only |
| SHELL-03 | Top header | 28 px tall; drag region across the top; history controls at left with 8 px offset; window controls capsule at top-right. | Buttons hover, press, disabled states. | `src/app/AppFrame.tsx`, `src/app/AppFrame.tsx` | Match (history); Adapt (window controls) |
| SHELL-04 | History buttons | Back and forward chevrons, 18 px icon in 26 px button, 8 px gap; disabled at 25% opacity; hover fill; press scale 0.95; 150 ms. Enabled state follows the internal history stack. | CSS transition 150 ms. | `src/app/AppFrame.tsx` | Match |
| SHELL-05 | Window buttons | Three 26 x 26 buttons in a 32 px capsule: minimize, maximize or restore, close. 14 px Phosphor icons, 0.7 opacity to 1 on hover, active scale 0.95, close hover `#E81123`. On macOS the middle button toggles native fullscreen through the Fullscreen API with webkit fallbacks and updates the Exit fullscreen label and restore icon. On other platforms it uses Spotify desktop window-state transport. Native buttons hide through the host UI client. | 150 ms hover and press. | `src/app/WindowControls.tsx`, `windowControlState.ts` | Adapt |
| SHELL-06 | Left rail | 56 px wide column with one scrolling panel and a bottom avatar. 11 px top pad, 14 px bottom nav pad. | Rail itself is static. | `src/app/AppFrame.tsx`, `src/app/AppFrame.tsx` | Match |
| SHELL-07 | Rail logo | 34 x 26 mark at top, accent color; link to home; 9 px bottom margin; press scale 0.95. Uses the Spotify logo mark. The public site uses the Spline lockup. | Press scale. | `src/ui/icons.tsx` | Match |
| SHELL-08 | Rail navigation | Home, Search, Library, Settings. Items 44 x 36, 8 px apart, 9 px radius; 26 px icons; active fill white/10, inactive 65% icon opacity, hover 95%; search opens overlay; settings opens modal. | Press scale 0.96; background and opacity 150 ms. | `src/app/AppFrame.tsx`, `src/app/AppFrame.tsx` | Match |
| SHELL-09 | Rail library list | 40 x 40 covers in 56 px rail, 6 px gaps, 8 px cover radius; top divider 26 px wide; edge fade mask 16 px only on scrollable sides; pinned covers have a circular cutout and pin badge; active item follows route; hover brightens single cover; press scale 0.96; new item entry animation; right-click menu for pin or hide. | CSS transitions; `sidebar-item-enter`; scroll fade. | `src/app/AppFrame.tsx` | Match or adapt |
| SHELL-10 | Rail avatar and status | 40 px user avatar at bottom; optional small status badge above it; opens profile dialog. | Hover and press states. | `Sidebar.tsx`, `src/app/AppFrame.tsx` | Match or adapt |
| SHELL-11 | Main page panel | Fills space between rail and player; 14 px radius; `#0e131f` dark surface; starts at top under the header; scroll resets on route change; page scroll is clipped; optional cover-glow backdrop inside. | Route entry 200 ms; scroll reset; backdrop fade. | `src/app/AppFrame.tsx`, `src/effects/PageCoverBackdrop.tsx` | Match |
| SHELL-12 | Route transitions | Non-kept routes rise 6 px and fade in 200 ms on `cubic-bezier(0.22, 1, 0.36, 1)`. Home and library stay alive and replay the entry when shown again. No blur during page entry. | `page-enter`. | `src/app/AppFrame.tsx`, `src/ui/tokens.css` | Match |
| SHELL-13 | Custom scrollbar | Native scrollbar hidden. Thin overlay scrollbar appears on demand near the edge, thickens on hover or drag, moves on scroll. | Width and color transitions; RAF position tracking. | `src/ui/primitives/ScrollArea.tsx` | Match |
| SHELL-14 | Cover-glow backdrop | Optional blurred cover backdrop behind pages: fills the full page height, smeared base layer, heavy blurred layer, top layer, dark-cover brightness boost, opacity 0.38 or 0.55, 16 px base blur, 60 px + top blur. All layers fade only near the bottom. Placeholder and missing covers never render as a backdrop. | Crossfade between covers. | `src/effects/PageCoverBackdrop.tsx`, `src/effects/PageCoverBackdrop.tsx` | Adapt |
| SHELL-15 | Tooltips | Follow pointer above and to the left with spring lag; keyboard focus anchors to element. 30 px pill, 4 px radius, 200 ms open delay, 140 ms scale 0.96 entry, arrow; hides on scroll, resize, leave, blur. | See MOTION. | `src/overlays/primitives-overlays.tsx`, `src/overlays/primitives-overlays.tsx` | Match |
| SHELL-16 | Dropdown menus | Minimum 160 px, 4 px padding, 11 px radius, 30 px rows, 1 px gap, icon plus label; panel solid or 90% with blur; opens above or below trigger; dismiss on outside click and Escape. | 100 ms opacity and scale 0.96 with 2 px offset. | `src/overlays/primitives-overlays.tsx` | Match |
| SHELL-17 | Context menus | Right-click on every entity opens the same styled menu at the pointer. Editable text keeps the native menu. All commands call adapter actions. | Same as dropdown. | Entity call sites | Match |
| SHELL-18 | Dialogs | Backdrop black/15 with 2 px blur, 200 ms fade. Panel glass, 20 px radius, scale 0.97 and y 10 to rest, 200 ms. Escape closes topmost only. Backdrop closes only on a click with less than 6 px movement. Focus stays inside. | 200 ms; optional height animation 220 ms. | `src/overlays/primitives-overlays.tsx`, `src/overlays/primitives-overlays.tsx` | Match |
| SHELL-19 | Toast deck | Top center at 44 px. Top card full size; next cards scale 0.96 and 0.92, y 8 and 15, opacity 0.95 and 0.75; spring entry 480/38/0.8; top card can drag up to dismiss with elastic; exit y -48, scale 0.92, 180 ms. Optional action button, description, icon variants. Default lifetime 5 seconds; longer for actions. | See MOTION. | `src/overlays/primitives-overlays.tsx` | Match |
| SHELL-20 | Notches | SVG-masked 30 px notches with 9 px top radius and 14 px bottom flare; corner control clusters; glass or canvas fill; optional 2 px backdrop blur. | Layout morph 280 ms when moved. | `src/ui/primitives/display.tsx`, `src/scenes/FullscreenPlayer.tsx` | Match |
| SHELL-21 | Selection and input rules | No text selection on UI; selection on inputs; brand caret and selection color; no image drag; no native scrollbars; no button focus ring on pointer (keep keyboard focus accessible). | Static. | `src/ui/tokens.css` | Match |
| SHELL-22 | Focus and global shortcuts | In-window shortcuts for search, queue, fullscreen, play/pause, next, previous, seek, like, mute, route back. Spline owns these in capture phase so native shortcuts do not open hidden Spotify UI. | Instant; no entry motion. | `src/app/GlobalKeys.tsx`, `src/overlays/SettingsModal.tsx` | Match (in-window) |

## B. Mini player and playback controls

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| PLAY-01 | Mini player shell | 66 px tall; full width under page; 4 px gap from page; dark glass/canvas; three-column grid: track, transport, tools plus volume. Hidden when no current track and status is idle. | Cover and text swap on track change. | `src/app/MiniPlayer.tsx` | Match |
| PLAY-02 | Cover | 50 x 50, 8 px radius; old cover stays until new cover loads; crossfade 250 ms; loading pulse only when nothing is ready. Click opens fullscreen. | Crossfade; pulse. | `src/app/MiniPlayer.tsx` | Match |
| PLAY-03 | Title and byline | Title 15 px regular; second line 13 px light/tertiary with explicit badge, artist avatar, and artist links. Old title and byline exit up 4 px while new enter from below 4 px, 200 ms; one grid cell prevents reflow. Long text scrolls on hover. | Text swap 200 ms. | `src/app/MiniPlayer.tsx`, `src/ui/primitives/display.tsx` | Match |
| PLAY-04 | Like button | Heart line or fill; liked color follows brand or accent; 150 ms color; press feedback; hidden for local tracks when not applicable. | Color 150 ms. | `src/app/MiniPlayer.tsx` | Match |
| PLAY-05 | Transport row | Shuffle, previous, play/pause, next, repeat. 8 px gaps. Play is a 34 px brand circle with dark icon; hover scale 1.05, press 0.96. Shuffle and repeat active states get a 3.5 px dot under the icon. Loading replaces the play glyph with a spinner without layout shift. | Icon morph; hover/press. | `src/app/MiniPlayer.tsx`, `src/ui/playerMorphIcons.tsx` | Match |
| PLAY-06 | Timeline | Thin bar with drag thumb behavior and elapsed/total time. Max width 460 px centered. Seek updates during drag; 1 second steps glide 600 ms, direct drag follows. | Width/position transitions. | `src/app/MiniPlayer.tsx` | Match |
| PLAY-07 | Volume | Speaker icon with zero/low/high states; 80 px track; track thickens 1.5x on hover or drag; wheel adjusts by 0.04; keys adjust by 0.05; click mutes; mute restores previous level. | Spring on track thickness and color. | `src/app/MiniPlayer.tsx` `HorizontalVolumeControl` | Match |
| PLAY-08 | Equalizer button and popover | Icon and active dot. Popover 300 px wide, opens above player, morphs from toggle with background spring and content blur-in; tabs and presets. | Popup morph. | `src/app/MiniPlayer.tsx`, `src/app/MiniPlayer.tsx` | Drop audio effect; popover only if read-only data is real |
| PLAY-09 | Speed and pitch popover | Icon, popover shell, preset chips, ruler controls, steppers, link switch, save-for-track row. | Popup morph, stepper and ruler motion. | `src/app/MiniPlayer.tsx`, `src/app/MiniPlayer.tsx` | Drop audio effect |
| PLAY-10 | Queue button and fullscreen button | Toggle queue drawer; open fullscreen player. Hover and active states match tool buttons. | 150 ms color; press. | `src/app/MiniPlayer.tsx` | Match |
| PLAY-11 | Track context menu | Three-dot and right-click on player info open the same track menu as cards, with like, queue, playlist, library, artist, album, and stats entries supported by adapters. | Dropdown motion. | `src/app/actions.tsx` | Match or adapt |
| PLAY-12 | Stats for nerds | Read-only modal with available playback facts. Do not invent bitrate, codec, or DSP values that Spotify does not expose. | Dialog motion. | `src/overlays/DialogHost.tsx` | Adapt |

## C. Search overlay

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| SRCH-01 | Open and close morph | Dimmable whole-window layer at 20% black. Search bar is 54 px tall, up to 660 px wide or viewport minus 72 px, centered in the area right of the rail; top at 6 px; bar top at 54 px inside. Background starts as the sidebar search button rectangle and springs to the bar; it shrinks back on close. | Spring 520/41/0.8; content blur 6 to 0, 160 ms with 70 ms delay; exit content 80 ms; dim 220 ms. | `src/app/AppFrame.tsx` | Match |
| SRCH-02 | Search modes | Slide is the default. Slide mode: bar drops y -12, scale 0.99, 180 ms; no grow. Morph is an explicit Settings choice and stays selected for that user. Old stored default morph settings migrate to slide. Reduced motion: opacity only. | See MOTION. | `src/app/SearchOverlay.tsx`, `src/stores/app.ts` | Adapt |
| SRCH-03 | Search field | Search icon swaps to 17 px spinner while loading; 19 px icon box avoids shift; 16 px input; clear button appears with scale 0.85 to 1, 120 ms; autofocus and select; Escape closes; outside click closes except sidebar. | Icon swap 100 ms; clear 120 ms. | `src/app/AppFrame.tsx` | Match |
| SRCH-04 | Results island | Rises below bar with 8 px gap; same background as bar; separate rounded 8 px surface. Content switches from history to results. Scroll masks fade top and bottom only when more content exists. | Spring; content blur. | `src/app/AppFrame.tsx`, `src/app/SearchOverlay.tsx` | Match |
| SRCH-05 | Filter tabs | All, Songs, Artists, Albums, Playlists, Users. Active pill moves with spring 450/35; labels swap with blur and y 4 in 120 ms. Hide Users if Spotify has no supported user search. | Pill and label motion. | `src/app/AppFrame.tsx` | Match or adapt |
| SRCH-06 | Search history | Recent queries and items; clear action; empty hint asks user to type; clicking history fills and runs the query. | List item states. | `src/app/SearchOverlay.tsx` | Match |
| SRCH-07 | Results list | 64 px row estimate plus 6 px gap; virtualized; square covers for non-artists, circles for artists, profile rows with avatar; title, subtitle, badge, duration, source badge for tracks; play on click for tracks, open for entities; right-click menu. | Hover 150 ms; press 0.99; row visibility via virtualizer. | `src/app/SearchOverlay.tsx`, `src/scenes/shared.tsx` | Match or adapt |
| SRCH-08 | Search states | Typing debounce 320 ms; partial-warning row; no-results text; loading skeleton rows; error with retry; query kept for 60 seconds after close, then cleared. | Spinner, fade. | `src/app/AppFrame.tsx` | Match |

## D. Home

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| HOME-01 | Page shell and backdrop | Scrollable page, transparent over main panel; blurred accent backdrop and My Blend ribbon layer fill the full page height, ribbon shape anchored at the top, gradient fade only near the bottom; scale 1.06, blur 18 to 22 px, 50 to 55% opacity. | Backdrop fades with content. | `src/scenes/HomeScene.tsx`, `src/scenes/HomeScene.tsx` | Adapt |
| HOME-02 | Hero title and buttons | Two-line title: 50 px first line, 80 px second line in brand accent; tight 0.93 line height; heavy wide display face. Primary Play/Pause pill at least 132 px; 52 px settings icon button. | Icon and label swap 320 ms with 12 px rise/fall and 3 px blur. | `src/scenes/HomeScene.tsx` | Adapt (Spotify radio or mix source) |
| HOME-03 | Hero ribbons | Prism-ribbon canvas: six orbiting harmonic ribbon paths with travelling bright heads and layered glow strokes. Canvas DPR capped at 2; hover grows 5%, playing energy 4%; idle 24 fps, active or hover 60 fps; stop when hidden, unfocused, or reduced motion (draw one frame). | Continuous canvas loop. | `src/effects/PrismRibbons.tsx` | Match |
| HOME-04 | Hero hint bubble | 30 px tooltip under the ribbons, badge plus text; click opens settings; Hide action expands in with width and opacity over 220 ms; whole bubble moves with layout. | 200 ms entry; 220 ms hide expansion. | `src/scenes/HomeScene.tsx` | Match |
| HOME-05 | Blend settings dialog | 440 px dialog; source chips with loading skeleton and status text; three-part Discovery segmented control with moving highlight (250 ms); Cancel and Play blend; applying shows spinner and disables close. | Dialog, chips, segmented, button swap. | `BlendSettingsDialog` in `src/overlays/DialogHost.tsx` | Adapt (Spotify source choice) |
| HOME-06 | Your Mixes | Section heading and horizontal card row; Daily Mix covers use generated mosaic tile art and large "MIX n"; title and artist list below. | Card hover; menu motion; section fade. | `src/scenes/HomeScene.tsx`, `src/scenes/HomeScene.tsx`, `src/effects/DailyMixCover.tsx` | Adapt (Spotify Daily Mix playlists) |
| HOME-07 | Shelves | Popular albums, listening now, jump back in, most listened, most saved. Heading 22 to 24 px; album or track cards; horizontal scroll with drag inertia; context menu per card; empty section is absent. Jump back in picks the highest-resolution cover across all sources and resolves low-res-only covers through cached internal batching. | Card hover; scroll inertia; menu. | `src/scenes/HomeScene.tsx`, `src/scenes/HomeScene.tsx` | Adapt |
| HOME-08 | Skeleton and errors | Skeleton of hero, mixes, and shelves; 400 ms delay after data is ready, then 300 ms fade out; if loading takes long, skeleton holds. Load failure gives full-page centered title, description, and Try again button. | Skeleton breathe and sweep; fade. | `src/scenes/HomeScene.tsx`, `src/scenes/HomeScene.tsx` | Match |
| HOME-09 | Empty feed | If no shelves have data, show the error/empty panel instead of a blank page. | Static. | `src/scenes/HomeScene.tsx` | Match |

## E. Library and collection pages

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| LIB-01 | Library page shell | Full-height page with scroll; content padding 24 px; hidden h1 for accessibility; tabs left, search and create controls right. | Page entry 200 ms; kept page replays entry. | `src/scenes/LibraryScene.tsx` | Match |
| LIB-02 | Library tabs | All, Playlists, Albums, Artists. Pill tabs with sliding indicator spring 450/32; counts and labels match locale. | Pill indicator. | `src/scenes/LibraryScene.tsx`, `src/ui/primitives/controls.tsx` | Match |
| LIB-03 | Controls | Search field, sort menu, grid/list toggle, create playlist button. Visible controls depend on active tab. | Dropdown, hover, press. | `src/scenes/LibraryScene.tsx`, `src/scenes/shared.tsx` | Match |
| LIB-04 | Grid and list | Square cover cards with 8 px radius, title and subtitle, hover, context menu; list rows 48 px cover with 8 px radius, title 16 px, subtitle; pinned items first; optimistic add/remove; loading skeletons; empty state with action. | Hover; stagger none; menu. | `src/scenes/LibraryScene.tsx`, `src/scenes/LibraryScene.tsx` | Match |
| LIB-05 | Liked Songs card and row | Fixed likes cover, title, track count; opens Liked Songs page. | Hover, press. | `src/scenes/LibraryScene.tsx` | Match |
| LIB-06 | Create playlist | Dialog with name, description optional, Create action; creates in Spotify; adds to library and sidebar; success toast; input error when empty. | Dialog motion; toast deck. | `src/overlays/DialogHost.tsx` | Match or adapt |
| LIB-07 | Local files entry | Card and page for local files when Spotify provides them; empty state with folder guidance; drop zone only if Spotify accepts drops. | Page and hover states. | `src/scenes/LocalFilesScene.tsx` | Adapt (hide if no API) |
| LIB-08 | Cached and offline cache pages | External cache and download controls. No equivalent in Spotify. | — | — | Drop |
| PL-01 | Playlist / album hero | Cover banner with tinted background from art, cover with hover edit overlay for owned playlists, editable title, byline with owner/artist links, stats (year, tracks, duration), action row: Play, Shuffle, search-in-list, Add to queue, sort, more. | Hero fade; hover cover overlay; menu motion. | `src/scenes/CollectionScene.tsx`, `src/scenes/CollectionScene.tsx`, `src/scenes/CollectionScene.tsx`, `src/scenes/CollectionScene.tsx` | Match or adapt |
| PL-02 | Title and description edit | Inline edit for owned playlist name and description; empty name rejected; save and cancel; focus management. | Control transitions. | `src/scenes/CollectionScene.tsx` | Adapt (Spotify API) |
| PL-03 | Track list | Rounded 14 px list panel inset 24 px; 4 px padding; rows with index or play, cover or explicit badge, title, artist links, album, duration, three-dot menu; current track highlight; hover play swap. | Row hover; play icon swap; menu. | `src/scenes/shared.tsx`, `src/scenes/shared.tsx`, `src/ui/primitives/display.tsx` | Match |
| PL-04 | List tools | Search in playlist filters rows; sort menu (default, added, title, duration, popularity where data exists); row count; clear search. | Dropdown; list update. | `src/scenes/CollectionScene.tsx`, `src/scenes/shared.tsx` | Match or adapt |
| PL-05 | Sticky header | Compact header with cover, title, play button appears based on scroll. | Fade and threshold. | `src/scenes/CollectionScene.tsx` | Match |
| PL-06 | Playlist states | Loading skeleton; not found; load failed with retry; empty playlist; likes empty; likes load failed; private playlist handling; read-only external playlist. | Entry and skeleton. | `src/scenes/CollectionScene.tsx`, `src/scenes/CollectionScene.tsx` | Match |
| ALB-01 | Album, EP, single page | Uses the collection hero and list layout. Header shows album type, artist links, year, track count, total time. Disc headers when multiple discs. Album artist rows stay compact. Add to queue, save, more. | Same as PL-01 and PL-03. | `src/scenes/CollectionScene.tsx`, `src/scenes/CollectionScene.tsx` | Match |
| ALB-02 | External playlist page | Collection layout for Spotify/editorial playlists; owner byline; save/remove; open in Spotify as fallback. | Same as PL-01. | `src/scenes/CollectionScene.tsx` | Match |

## F. Artist page

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| ART-01 | Artist banner | Wide banner with cover-derived tint, circular avatar, name, monthly listeners or followers, play, save/follow, share, more; tinted background from banner image. Artist data uses internal Platform or GraphQL first, with session cache, dedupe, and bounded 429 retry on Web API fallback. | Banner image fade; hover states. | `src/scenes/ArtistScene.tsx`, `src/scenes/ArtistScene.tsx` | Match or adapt |
| ART-02 | Popular songs | Section title 22 px; top rows; first row may show plays or popularity fact if real; Show all expands to a dialog or full list; hide when empty. Optional top-track and album failures do not break the artist page. | Expand and dialog motion. | `src/scenes/ArtistScene.tsx`, `src/overlays/DialogHost.tsx` | Match or adapt |
| ART-03 | Albums and singles | Separate sections; horizontal cards; latest release card; context menus; hide sections with no items. | Horizontal scroll; card hover. | `src/scenes/ArtistScene.tsx`, `LatestReleaseCard.tsx` | Match |
| ART-04 | About | Short biography with Show more/less; modal with full text and links; skeleton while loading. | Expand transitions. | `src/scenes/ArtistScene.tsx`, `src/overlays/DialogHost.tsx` | Match or adapt |
| ART-05 | Artist states | Loading skeleton; not found; no popular songs; no singles; image failure fallback. | Skeleton. | `src/scenes/ArtistScene.tsx` | Match |

## G. Queue drawer

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| QUE-01 | Drawer shell and push | 440 px wide on the right; page is not resized, its clip-path right inset becomes 446 px with rounded edge. Drawer slides x 446 to 0. Header with title, playing-from context, close. | 280 ms `cubic-bezier(0.22, 1, 0.36, 1)`. | `src/app/QueueDrawer.tsx`, `src/app/QueueDrawer.tsx`, `src/app/AppFrame.tsx` | Match |
| QUE-02 | Queue rows | 68 px rows; 8 px padding; 8 px radius; current row fill; hover subtle; cover, title, artist, duration, reorder handle, remove. | Hover 150 ms. | `src/app/QueueDrawer.tsx`, `src/scenes/shared.tsx` | Match |
| QUE-03 | Scroll to current | Scrolls current row to the center of the drawer when open or when current changes. | Immediate or native smooth scrolling. | `src/app/QueueDrawer.tsx` | Match |
| QUE-04 | Remove and undo | Row fades, blurs 4 px, shifts left 6 px and scales 0.98 over 180 ms; following rows shift up 260 ms after a 90 ms delay; then the queue mutates; toast with track title and Undo; Undo restores row with reverse motion. | 180/90/260 ms sequence. | `src/app/QueueDrawer.tsx` | Match or adapt |
| QUE-05 | Drag reorder | Pointer drag row lifts as floating card; gap placeholder follows drop index; other rows shift 180 ms; auto-scroll near edges; Esc cancels. | 180 ms row shift; RAF auto-scroll. | `src/app/QueueDrawer.tsx`, `src/app/QueueDrawer.tsx` | Adapt (only if queue reorder API exists) |
| QUE-06 | Saved queue / rooms | Save queue toast and social listening room card. Room has avatars, member modal, allow-control toggle, copy link, invite, end. | Avatar stack motion 200 ms; control morph. | `src/app/QueueDrawer.tsx`, `src/app/QueueDrawer.tsx` | Drop rooms; save queue only if supported |
| QUE-07 | Empty and loading | Skeleton rows while queue loads; empty title and subtitle; next-up context. | Skeleton pulse. | `src/app/QueueDrawer.tsx` | Match |

## H. Fullscreen player and lyrics

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| FS-01 | Fullscreen overlay | Covers whole shell, dark theme forced, black base. Slides up from 100% in 280 ms. Interruptible exit. Shell hidden underneath after entry completes. | 280 ms. | `src/app/AppFrame.tsx`, `src/scenes/FullscreenPlayer.tsx` | Match |
| FS-02 | Warp background | Artwork-driven WebGL veil: separable Gaussian blur passes into FBO albums, swirl-and-ripple color wash, cover crossfade, saturation 1.3, scale 1.18, grain 0.008, render scale 0.5, DPR cap 2, 30 fps cap; 1000 ms image transition; fades in 500 ms after load. A 64 px blur image fallback shows before load. | Continuous shader; fade-in. | `src/effects/CoverVeil.tsx`, `src/effects/veilEngine.ts` | Match |
| FS-03 | Frame glass | 6 px translucent black bands on top and sides, bottom 6 px inset by 18 px, and 18 px corner clips. Sits above background and below content. | Static. | `src/scenes/FullscreenPlayer.tsx` | Match |
| FS-04 | Top notches | Close notch at top left with 26 px button; center lyrics notch with provider/offset controls, loading, missing, or instrumental status; window controls notch at top right. Center notch enters y -12 over 400 ms, exits over 240 ms. | Notch and window-control layout morph 280 ms. | `src/scenes/FullscreenPlayer.tsx`, `src/scenes/FullscreenPlayer.tsx` | Match or adapt |
| FS-05 | Left column | Cover art 1:1 in rounded 12 px tile; title 20 px semibold; artist row with avatar and explicit badge; like button 40 px with pop animation when liked; timeline; transport with 44 px play target; volume at 60% width. Column scales with viewport. | Layout 500 ms; cover crossfade 200 ms with 8 px blur; heart 320 ms. | `src/scenes/FullscreenPlayer.tsx`, `src/scenes/FullscreenPlayer.tsx`, `src/scenes/FullscreenPlayer.tsx`, `src/scenes/FullscreenPlayer.tsx` | Match |
| FS-06 | Lyrics stage | Right side fills remaining width; canvas lines; active line scaled 1.03, full opacity; inactive 0.96 and 0.35 opacity with 0.4 px blur; hover inactive 0.98 and 0.75; 320 ms transitions. Lines animate fill as playback advances when word timing exists. Click line seeks. Mouse wheel frees scroll, then returns to the active line after 6 seconds. Top and bottom edge blur layers fade by 450 ms when at edge. Context menu reports lyrics. | Canvas loop; line transitions; fog opacity. | `src/effects/LyricsCanvas.tsx`, `src/effects/LyricsCanvas.tsx`, `src/ui/tokens.css` | Match (line); Adapt (word fill) |
| FS-07 | Lyrics states and controls | Top notch provider selector, line offset minus/plus/reset, report dialog; loading dots; no-lyrics message; instrumental message; retry. When there is no lyric stage or the result is narrow, the left column becomes a compact horizontal layout. | Dots 0.8 s loop; notch; layout 500 ms. | `src/scenes/FullscreenPlayer.tsx`, `src/scenes/FullscreenPlayer.tsx`, `src/overlays/DialogHost.tsx` | Match or adapt |
| FS-08 | Track change | Cover, title, artist, like state, background image, and lyrics change together. Preload current and next covers. Old lyrics fade out 220 ms; new fade in. | 220 ms lyric fade; 1 s warp transition. | `src/scenes/FullscreenPlayer.tsx` | Match |

## I. Settings modal

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| SET-01 | Modal shell | 940 x 720, max 90 vh, 90 vw; black canvas with side navigation; content card rounded 14 px, right and vertical 8 px inset, left radius 8 px; open and close with dialog motion but no backdrop blur. | Dialog 200 ms. | `src/overlays/SettingsModal.tsx` | Match |
| SET-02 | Settings sidebar | Grouped tabs with icons and labels; active pill uses shared layout spring 520/40; search field at top; user footer with avatar, name, profile menu; no results state. | Pill spring; tab content 160 ms y 6. | `src/overlays/SettingsModal.tsx` | Match or adapt |
| SET-03 | Sidebar options UI | Toggle, select, segmented, slider, text input rows with title, description, right control; search filters rows; settings search finds tab matches and switches to the first match. | Shared controls. | `src/ui/primitives/controls.tsx`, settings tabs | Match |
| SET-04 | Account tab | Account details, email, password, connected methods, devices, deletion. | Roll and dialog motion. | `src/overlays/SettingsModal.tsx` | Adapt to read-only Spotify identity; drop edits, devices, deletion |
| SET-05 | Playback tab | Autoplay, double-click action, default context, pause on device change, audio output device. | Controls. | `src/overlays/SettingsModal.tsx` | Adapt to Spotify-backed options only |
| SET-06 | Shortcuts tab | Search, scope tabs, key recorder rows, reset all, conflict states. In-window only. | Pill indicator; recorder transitions. | `src/overlays/SettingsModal.tsx` | Adapt (in-window) |
| SET-07 | Appearance tab | Theme mode, accent picker with hue control and preview, language, sidebar visibility and pinned-only, popup morph, search animation with slide default. | Accent preview and theme reveal. | `src/overlays/SettingsModal.tsx`, `src/overlays/SettingsModal.tsx` | Adapt |
| SET-08 | Overlay tab | Overlay enable, position, lyrics, auto-show, always-on-top, shortcut, mascot, remember position, open-main behavior. | Preview and toggle transitions. | `src/overlays/SettingsModal.tsx` | Drop (or move to companion helper) |
| SET-09 | Discord tab | Rich Presence enable, fields, buttons, link account. | Toggle transitions. | `src/overlays/SettingsModal.tsx` | Drop |
| SET-10 | YouTube tab | Account playback, sign-in, library sync. | Toggle transitions. | `src/overlays/SettingsModal.tsx` | Drop |
| SET-11 | Storage tab | Usage ring, categories, cache and download limits, location, clear cache, Lottie empty state. | Usage progress 700 ms; Lottie; row roll. | `—`, `src/overlays/SettingsModal.tsx` | Drop |
| SET-12 | About tab | Brand logo, version pill, client and check time, Check updates, link grid, animated backdrop. | Backdrop loops; button spinner. | `src/overlays/SettingsModal.tsx` | Adapt (show Spline and Spicetify version; no updater) |

## J. Other dialogs and overlays

| ID | Surface / element | Required parity | Motion | Module | Status |
| --- | --- | --- | --- | --- | --- |
| OVL-01 | Track, album, artist, playlist menus | Full item set supported by adapters: play, play next, add to queue, like/save, add to playlist, remove, go to artist/album, share, copy link, pin, hide, rename, delete. Destructive items confirm. | Dropdown motion; dialog for confirmation. | `src/app/actions.tsx`, entity cards | Match or adapt |
| OVL-02 | Add to playlist / library | Searchable playlist picker; multi-select or single selection; new playlist shortcut; success toast; error path. | Dialog; selection; toast. | `src/overlays/DialogHost.tsx` | Match or adapt |
| OVL-03 | Remove from playlist / library | Confirmation dialog and success toast; optional undo if API allows. | Dialog; toast. | `src/overlays/DialogHost.tsx` | Match or adapt |
| OVL-04 | Import likes / import review | Source selection, progress, review table, match score, approve, deny, apply. | Status transitions; table. | — | Drop external import; keep no equivalent unless Spotify liked-sync has a real UI |
| OVL-05 | Share dialog | Spline copies or opens a Spotify link and shows copied feedback. | Dialog; toast. | `ShareDialog` in `src/overlays/DialogHost.tsx` | Adapt |
| OVL-06 | Artist profile dialog | Full biography and links over the artist page. | Dialog. | `src/overlays/DialogHost.tsx` | Match or adapt |
| OVL-07 | Report lyrics dialog | Provider, issue choice, description, submit. If Spotify has no report endpoint, replace with copy-debug action or omit. | Dialog. | `src/overlays/DialogHost.tsx` | Adapt or drop |
| OVL-08 | Settings update, connection issue, human check, YouTube sign-in, update toast | External backend and infrastructure states. | Dialog and notice motion. | — | Drop |
| OVL-09 | Profile dialog | 820 px card; identity, avatar, bio, badge, actions, modules, editor panel. Spline keeps identity/avatar/top items and drops modules, editor, friends, and sharing. | Module glide, editor panel width 300 ms, dialog. | `src/overlays/ProfileModal.tsx` | Adapt (basic) or drop |
| OVL-10 | Friends, requests, and user search | Friends tabs, requests, search, remove, accept. No Spotify equivalent in the client renderer. | Person row layout and tap. | — | Drop |

## K. Host-owned and out-of-shell surfaces

| ID | Surface / element | Required parity | Module | Status |
| --- | --- | --- | --- | --- |
| HOST-01 | Login, register, password reset, onboarding | Two-panel brand canvas with backdrop glows, form cards, provider buttons, validation, toasts. Spotify owns identity and session creation. Style only if safe. | — | Host-only |
| HOST-02 | Separate overlay player | Always-on-top 48 px mini card plus optional 30 px lyrics tray, mascot animation, draggable window, snap positions, auto-show on minimize or blur. | — | Host-only (companion helper) |
| HOST-03 | OS-global shortcuts, tray, taskbar thumbar, touch bar, app icon sync, media integration | Native process features. Playback media keys remain Spotify's. | — | Host-only |
| HOST-04 | Discord Rich Presence | Native IPC integration. | — | Host-only |
| HOST-05 | SoundCloud, YouTube, and external playlist import and sync | External accounts and external backend; not part of Spotify playback. | — | Drop |
| HOST-06 | External account services, notifications, friends, listening rooms, sharing inbox, global charts and stats | External API and social graph. | — | Drop |
| HOST-07 | External cache, downloads, storage manager, local library copies, image proxy | External storage and media pipeline. | — | Drop |
| HOST-08 | Auto-update and deep-link protocol | Native updater and custom scheme. | — | Drop |
| HOST-09 | DSP: equalizer, speed, pitch, reverb, key lock, per-track overrides | External audio graph. No supported Spotify API. | — | Drop |

## L. State coverage matrix

Capture and test each applicable surface in these states. Mark not-applicable as N/A in the ledger.

| State family | Cases |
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

## M. Content adaptation rules

| Content | Spotify adaptation | Rule |
| --- | --- | --- |
| My Blend | Spotify radio or Daily Mix station from a seed the adapter can prove exists | Keep the hero. Do not claim an external taste model. Hide style chips without a real source choice. |
| Daily Mixes | Spotify Daily Mix playlists when present | Use the generated mosaic tile cover art in the same layout. |
| Listening Now / Most Saved / popular global shelves | Nearest Spotify shelf or omit | Do not invent listeners, plays, or global counts. |
| External profiles and friends | Spotify identity and public top items, read-only | Drop modules, requests, and social actions. |
| Playlists and likes | Spotify library, liked songs, and playlists | Use names and data from Spotify. |
| Lyrics | Apple Music, LRCLIB, NetEase, Lyrics.ovh, and Spotify color-lyrics | Word timing from Apple Music, LRCLIB, or NetEase when present. Plain text is untimed. No external backend. |
| Song plays and audio facts | Show only values present in Spotify data | Never estimate codec, bitrate, or loudness. |
| UI strings | Spline English copy | Keep copy consistent and test longer locales. |

## N. Verification checklist

- [x] Public download site documented in `README.md`, `PLAN.md`, and `docs/COMPATIBILITY.md`.
- [ ] Every ID above has a capture or a documented N/A.
- [ ] Every `Match` ID has visual, motion, and behavior evidence.
- [ ] Every `Adapt` ID has a gap note that names the Spotify source.
- [ ] Every `Drop` and `Host-only` ID is absent from the built UI.
- [ ] State matrix cells are covered or marked N/A.
- [ ] No unlisted visible element exists in the built UI.
