# Spline native UI parity checklist (strand s8 final)

Status legend: **Match** = implemented with the same geometry, colors, typography
and interaction. **Adapt** = same visual language with data/actions from the
Spline Backend trait. **Partial** = surface exists but a listed motion or detail
is simplified. **Drop** = inventory says drop. **Host** = outside the in-window
scope.

Geometry and colors come from `theme/color.ini` + `src/ui/tokens.css`.
Fonts are static instances of Roboto Flex (regular, medium, semibold, bold,
width 134 heading, width 151 heavy display) and Montserrat Medium/Semibold.
Covers render through `resvg` and are painted with a rounded GPU mesh.
Motion values follow `src/ui/motion.ts` (200 ms page/dialog, 100 ms menu,
280 ms drawer/fullscreen, 320 ms search debounce, 6000 ms lyric free scroll,
400/38/0.8 style spring approximations via damped/exponential approach).
Reduced motion is honored (`Settings > Appearance` or `SPLINE_REDUCED_MOTION`).

Screenshots: `docs/screenshots/*.png` (167 files: 165 current script scenes +
2 Linux harness shots, from the v0.5.0 release binary), captured by
`scripts/screenshots.sh` (1440x900 and 1024x700, dark + light, every
scene/overlay/state). Strand s9 added Show, Audiobook, search Shows/Episodes/
Audiobooks, Library Shows/Audiobooks, local scan/error, expanded edit dialog,
Import tracks, expanded Settings Playback + scroll, Settings Desktop, and
Miniplayer shots. Strand s17 added Browse, browse page, radio, recommended
shelf, related artists, credits, user search, user profile, Settings Account
advanced, Friend Activity, Now Playing, Blend, Settings Playback fade/autoplay,
and Settings Storage/offline shots. Strand s29+s30 added play-loading scenes;
v0.3.0 (strands s31+s32) added Settings Diagnostics (1440 dark/light, 1024
dark) and home playback-error scenes (1440/1024 dark). v0.4.0 (strands
s33+s34+s35) kept the same scene set and updated Diagnostics, Advanced account,
and rate-limit states. v0.5.0 (strands s36-s42) kept the same scene set and
updated Diagnostics (Playback session automatic + separate sp_dc cookie) and
Advanced account (optional fallback notice). The set includes
`gate-*` (signed-out,
error, waiting, light, real backend no token), tooltip, search history,
settings search states, About artist, toast, menus, 1024 dialogs, plus GPU
effects shots `home-ribbons-*` and `fullscreen-veil-*` captured under Xvfb
with `SPLINE_EFFECTS=1`. See `docs/PARITY-FINAL.md` for the row-by-row audit
close-out.
Scene selector: `SPLINE_SCENE`, `SPLINE_THEME`, `SPLINE_WINDOW_SIZE`,
`SPLINE_STATE` (`loading`/`error`/`empty`/`play-loading`), `SPLINE_QUERY`,
`SPLINE_SEARCH_FILTER`, `SPLINE_LIBRARY_TAB`, `SPLINE_LIBRARY_VIEW`,
`SPLINE_LOCAL_FOLDER`, `SPLINE_SETTINGS_TAB`, `SPLINE_SETTINGS_QUERY`,
`SPLINE_SETTINGS_SCROLL`, `SPLINE_MINI_POS`, `SPLINE_DISABLE_NATIVE`,
`SPLINE_TOAST`, `SPLINE_MENU`, `SPLINE_PLAY_ERROR`.

Current v0.5.0 test count: 323 tests pass (`cargo test --workspace`; see the
v0.5.0 hotfix addendum in `docs/PARITY-FINAL.md`).

## A. Window, frame, global surfaces

| ID | Status | Notes |
| --- | --- | --- |
| SHELL-01 | Match | 6 px inset, 12 px shell radius, 6 px gaps, bg canvas, 200 ms fade |
| SHELL-02 | Host | Frameless transparent window with own rounded corners |
| SHELL-03 | Match | 28 px header, drag region, history island, window capsule |
| SHELL-04 | Match | 26 px back/forward, 18 px bold icons, 25% disabled, hover fill, history stack |
| SHELL-05 | Adapt | Minimize/maximize/close 26 px in 32 px capsule, 14 px icons, close hover `#E81123`; macOS middle-button fullscreen API path not applicable natively |
| SHELL-06 | Match | 56 px rail, 11 px top pad, bottom avatar |
| SHELL-07 | Match | 28 px accent mark, press scales the mark to 25.5 px |
| SHELL-08 | Match | 44x36 items, 9 px radius, 26 px icons, active fill, hover opacity, press scales the icon to 23.5 px |
| SHELL-09 | Match | 40 px covers, 6 px gap, divider, active state, pinned-first, right-click pin/hide for playlists, edge fade, circular pin cutout with accent badge, 280 ms staggered entry slide/fade |
| SHELL-10 | Match | 40 px avatar opens profile; auth status dot badge (green active, muted signed out) |
| SHELL-11 | Match | 14 px radius page surface, route scroll reset, clipped scroll |
| SHELL-12 | Match | Route change slides content 6 px and fades the whole page content over 200 ms |
| SHELL-13 | Match | Overlay scrollbar: 4 px thumb, 7 px hover/drag, idle fade, drag seek |
| SHELL-14 | Drop | Plain surface, no cover-glow backdrop |
| SHELL-15 | Match | 200 ms delay, 30 px pill, 4 px radius, pointer formula x=px+14-w (flip <8), y=py-12-h (flip <8), side-aware arrow and focus-anchored variant; spring lag is approximated |
| SHELL-16 | Match | >=160 px (220 px), 4 px pad, 11 px radius, 30 px rows, icons, hover, outside/Escape dismiss, 100 ms fade + 0.96 to 1 scale rise |
| SHELL-17 | Match | Right-click menus on rail items, mixes, shelves, library entries, tracks, search rows, queue rows, player info, album/artist/playlist actions |
| SHELL-18 | Match | Backdrop dim 0.15 with cached 2 px CPU-blurred frame for dialogs/Profile (Settings stays dim-only), 20 px radius glass panel, 200 ms rise/fade tween, Escape closes topmost, backdrop click closes |
| SHELL-19 | Match | Top-centre 44 px deck, stacked scale 0.96/0.92 + y 8/15 + opacity, action, close, 5 s / 8 s lifetimes, drag-up/down dismiss and 180 ms exit shrink/fade |
| SHELL-20 | Match | Fullscreen close/centre/window notches use SVG-mask silhouette (square top, rounded bottom, shoulder fillets); layout entry slides up 280 ms |
| SHELL-21 | Partial | No native scrollbars, no image drag, caret color follows text; explicit keyboard focus ring not drawn on custom widgets |
| SHELL-22 | Match | In-window shortcuts: search Mod+K, queue Mod+Q, fullscreen F, play Space, next/prev Mod+Arrows (N/P), seek arrows, like Mod+L, mute M, back Escape; editable fields own keys |

## B. Mini player

| ID | Status | Notes |
| --- | --- | --- |
| PLAY-01 | Match | 66 px bar, grid 280/1fr/280, primary surface; empty prompt when no track |
| PLAY-02 | Match | 50x50 cover, 8 px radius; previous cover stays underneath while the new cover fades in over 250 ms |
| PLAY-03 | Match | 15 px title, 13 px byline, explicit badge, 200 ms text swap rise/fade, hover scroll for long titles, artist byline opens the artist page |
| PLAY-04 | Match | Like toggle, accent colour, fill/outline heart |
| PLAY-05 | Partial | Shuffle/prev/play 34 px accent/next/repeat, active dots, loading spinner; hover/press scale and icon morph not animated |
| PLAY-06 | Partial | Timeline max 460 px, 36 px time columns (Montserrat), click+drag seek, thumb on hover; 1 s glide transition not animated |
| PLAY-07 | Partial | Speaker zero/low/high, 80 px rail thickens to 6 px, wheel 0.04, click mute, drag; key volume steps (0.05) not bound |
| PLAY-08 | Drop | No equalizer/DSP controls |
| PLAY-09 | Drop | No speed/pitch controls |
| PLAY-10 | Match | Queue toggle + fullscreen button with active states |
| PLAY-11 | Match | Three-dot button and right-click on player info open the full track menu |
| PLAY-12 | Match | Read-only Stats for nerds dialog from player/queue state, no invented DSP values |

## C. Search overlay

| ID | Status | Notes |
| --- | --- | --- |
| SRCH-01 | Match | Full-window dim 20%, 54 px bar (max 660, area minus 72), 8 px gap island, slide y -12 + content opacity delay; Morph mode grows/shrinks from the rail search button |
| SRCH-02 | Match | Slide default; Morph choice persists in Settings; reduced motion removes animation; both modes wired |
| SRCH-03 | Match | 19 px icon box swaps to spinner, clear button, autofocus, Escape/outside closes except rail button, query kept 60 s |
| SRCH-04 | Match | Rounded island, filter row, history/results switch, scroll state |
| SRCH-05 | Match | 9 filters (All/Songs/Artists/Albums/Playlists/Users/Shows/Episodes/Audiobooks) as 28 px pills with 15 px Phosphor icons and smooth moving highlight; the Users filter shows an honest partial warning and never sends `type=user` |
| SRCH-06 | Match | Recent search chips, recent items, Clear, empty hint, chip click fills query |
| SRCH-07 | Match | 15 px inset, 64 px rows at 70 px pitch, 48 px covers, title 16/sub 15 (bullets), explicit badge before title, duration, more button, right-click menu, Load more paging; list is not virtualized |
| SRCH-08 | Match | 320 ms debounce, skeleton rows, error + Retry, no-results text, partial warning row |

## D. Home

| ID | Status | Notes |
| --- | --- | --- |
| HOME-01 | Partial | Scrollable page with ribbon backdrop, accent glow and lowered dark/light scrim; no cover-art-derived blurred backdrop layer |
| HOME-02 | Match | 50/80 display title with line-height .93; 42/64 at <=1100, 34/52 at <=820; actions 20 px below; 132x32 Play/Pause pill, 52x32 settings button |
| HOME-03 | Match | Prism ribbon wgpu shader (7 tilted glowing strands) when GPU callback available, thicker painter halo/core fallback; hover intensity, continuous animation, static under reduced motion; GPU vs fallback differs in 6.1% pixels at 1440 |
| HOME-04 | Partial | 30 px `New!` hint bubble with accent badge, arrow, `Click to configure blend`, opens blend dialog; Hide collapse has no width tween |
| HOME-05 | Adapt | 440 px blend dialog, source chips from real `source_choices`, status line, Cancel / Play blend with spinner and busy lock; 3-way Discovery segmented omitted (no real source model) |
| HOME-06 | Match | `Your Mixes` 34 px two-tone heading; mosaic from real covers (2x2, repeats to fill), MIX n labels, brand mark, title + owner; mock fixture has 3 mixes |
| HOME-07 | Match | Shelves with backend titles at 30 px two-tone, 175 px cards, gap 28, hover play/context menu, drag + wheel horizontal scroll with inertia, empty sections hidden |
| HOME-08 | Partial | Skeleton and error + Try again exist; skeleton is selector-driven, no automatic 400 ms hold |
| HOME-09 | Match | Empty feed panel with action |

## E. Library and collection pages

| ID | Status | Notes |
| --- | --- | --- |
| LIB-01 | Match | Full-height scroll, 24 px padding, tabs/controls header |
| LIB-02 | Partial | All/Playlists/Albums/Artists 14 px r9 pills, accent active, gap 8, no counts; active pill is immediate (no sliding spring) |
| LIB-03 | Adapt | Search 220x32, grid/list 52x32, Create playlist; library sort control removed (reference hides it on All); collection pages keep sort icon button |
| LIB-04 | Match | Grid (min 165, gap 24) and 64 px list rows, cover 48, hover/context menu, pinned first, skeletons and empty state |
| LIB-05 | Match | Liked Songs card/row opens Liked Songs page; bundled blue heart cover |
| LIB-06 | Match | Create playlist dialog with validation, description, library + sidebar update, toast, navigate |
| LIB-07 | Adapt | Local Files page: title, `From this computer`, Play all, `N local tracks` chip, rows with More, guidance empty state; no drop zone |
| LIB-08 | Drop | Cache/offline pages removed |
| PL-01 | Match | 232 px cover-tinted hero layer, 140 px cover r6, 48 px bold title, 18 px owner, 14 px meta, Play all + Shuffle left, Search/Add to queue/Sort/Save/More right, cover edit overlay |
| PL-02 | Match | Inline title edit and Edit details dialog for name + description |
| PL-03 | Match | Rounded 14 px panel, 4 px pad; 64 px playlist rows (title x=168) and 56 px number-only album rows; 48 cover, title 16/sub 15, duration 14, More; no header row, columns or persistent hearts |
| PL-04 | Match | Search filter + clear + sort menu; row count and duration text in the list header |
| PL-05 | Match | 56 px sticky header with cover/title/play after 170 px scroll, fades in over 40 px |
| PL-06 | Match | Skeleton, error + retry, not found + Go Home, empty playlist, empty likes, private/external labels |
| ALB-01 | Match | Album/EP/single/compilation labels, year + type + count + duration, like/queue/more, disc headers when present |
| ALB-02 | Match | External playlist hero with Public Playlist label and share/copy/queue actions |

## F. Artist and Local pages

| ID | Status | Notes |
| --- | --- | --- |
| ART-01 | Adapt | 340 px photo banner with scrim; name 48 bold at x=92,y=185; listeners 18; bio 13 two-line clamp; actions 32 bottom-left (Play, Shuffle, Follow, Share, More). 132 px avatar and latest-release card are intentional INVENTORY additions; no banner fade-in |
| ART-02 | Match | Popular medium 22 + Show all/less; 64 px rows with 48 cover, title 16, sub 15 (explicit badge before sub), duration 14, More; play on click, context menu, empty hidden |
| ART-03 | Match | Albums/Singles medium 22 headings; 180 px cards gap 16, title 14/500 + `Year / Type` bullets; play/navigate/context menus |
| ART-04 | Match | About section with Show more/less + About {name} dialog: 130 px cover, labeled listeners/followers/genres with comma counts, full bio, Open in Spotify border button; dynamic height |
| ART-05 | Match | Loading skeleton, error + Retry, missing sections hidden |
| Local page | Match | 160 px folder art, count, list rows, empty guidance |

## G. Queue drawer

| ID | Status | Notes |
| --- | --- | --- |
| QUE-01 | Match | 440 px right drawer, page clip inset animated over 280 ms; header `Queue` 16/600 + `N tracks` 12 + shuffle/repeat/clear 36x32 actions |
| QUE-02 | Match | 64 px rows aligned alike (no EQ bars or +18 art offset), cover 48, title 16, artist 15, duration, hover grip/remove, current fill |
| QUE-03 | Match | Current track is first row and scroll resets to it when the drawer opens |
| QUE-04 | Match | Remove fades/shifts row, sibling rows collapse upward during 180 ms, then the mutation runs and the toast Undo restores; errors surface as toasts |
| QUE-05 | Match | Grip drag reorders via `queue_reorder`, lifted row follows pointer, 64 px gap placeholder, neighbor rows shift, edge auto-scroll, Esc cancels; frame-timed capture not made |
| QUE-06 | Drop | Rooms dropped; save queue not exposed by backend |
| QUE-07 | Match | Skeleton rows and empty state |

## H. Fullscreen player and lyrics

| ID | Status | Notes |
| --- | --- | --- |
| FS-01 | Match | Full-window overlay slides up 280 ms, black base, shell hidden after entry |
| FS-02 | Match | wgpu `veil.wgsl` callback blurs/swirls the cover texture with accent veil and vignette; painter fallback when no GPU callback; GPU vs fallback differs in 83.3% pixels at 1440 |
| FS-03 | Partial | 6 px glass top/left/right, bottom inset 18 px; SVG-style flare masks cover notches, corner frame clip stays approximated |
| FS-04 | Match | Close notch 26 px, centre provider + offset controls/status, window controls notch, SVG-mask silhouettes, slide-up entry |
| FS-05 | Match | Cover scale formula yields 461x461 at (124.5,95.5) on 1440x900 and about 328 px at 1024x700 (reference about 325 px), radius 12; title 20 Montserrat 600; avatar + explicit; like 40; timeline; transport 44; volume 60%; compact below 760 px |
| FS-06 | Match | Montserrat SemiBold 32, row 44.8, pitch 84.8, inactive alpha .30, active accent with word-timed karaoke split, click seek, wheel free scroll + 6 s return, edge fogs, 320 ms colour tween, reduced-motion safe |
| FS-07 | Partial | 336x30 centre notch with provider menu, offset -/+/reset, status (`Word-timed lyrics`, `Line-timed lyrics`, `Instrumental`, `No lyrics`); loading dots, `No lyrics for this track`, `This track has no lyrics.`, retry and report; compact timeline x offset approximate |
| FS-08 | Partial | Track change refreshes cover/title/artist/like/lyrics together; 200 ms cover crossfade over previous cover and 220 ms lyric fade; next-cover preload not built |

## I. Settings modal

| ID | Status | Notes |
| --- | --- | --- |
| SET-01 | Match | 940x720 capped 90vw/90vh, bg canvas, 240 px sidebar, content card at (490,98) 692x704 at 1440, 64 px `Settings` head, 16/600 tab title |
| SET-02 | Match | Grouped tabs with active pill, 44 px search filter, footer avatar + name + plan + arrow, `Reset preferences`, closed by close/X/Escape |
| SET-03 | Match | Toggle, width-aware segmented with icons, accent chips with check, language select, 0-360 hue shift, shortcut recorder rows, tab keyword search |
| SET-04 | Adapt | 4-row card: Profile (avatar/name), Account type, Followers comma count, Account settings with `Open Spotify account` border button; Sign out stays below the card (intentional single sign-out control) |
| SET-05 | Adapt | 5 rows: Autoplay, Double-click action, Default context, Pause on device change, Audio output with real device picker + `transfer_playback`; extra 2 rows are intentional INVENTORY parity |
| SET-06 | Adapt | Scope pills (All/Playback/Search/Navigation), `Reset all`, split keycap chips with Phosphor arrow icons for arrow keys, 68x32 `Change` buttons, recorder with Escape cancel, scroll; conflict state not flagged |
| SET-07 | Adapt | System/Dark/Light with icons, five accent chips + Hue shift 0-360° rotating the base accent live, language selector (stored preference; chrome labels translate, body copy stays English), sidebar toggles, popup morph, Morph/Slide search, reduced motion |
| SET-08 | Drop | Overlay helper options dropped |
| SET-09 | Drop | Discord dropped |
| SET-10 | Drop | YouTube dropped |
| SET-11 | Drop | Storage manager dropped |
| SET-12 | Adapt | 54 px accent logo mark, `Spline`, `Version 0.5.0` pill, 2-line lead describing the standalone native Rust desktop client (Spicetify is legacy/secondary), 5 info rows (Client, Spotify version, Spicetify version, Last probe check, Updates and links with `Spicetify docs` + `Spotify` border buttons), footer; update check omitted (no updater) |
| SET-13 | Adapt | Support > Diagnostics tab: Playback log file card (path, 2 MB rotation, Open log folder, Copy log path, Copy recent log), Playback status card (state, engine, rate limit, Internal API = Playback session (automatic), separate Web cookie (sp_dc) status, last error source/host, last playback error); added in v0.3.0, expanded in v0.4.0/v0.5.0, not in reference inventory |

## J. Other dialogs and overlays

| ID | Status | Notes |
| --- | --- | --- |
| OVL-01 | Match | Play, play next, queue, like, add to playlist, remove, go to artist/album, share, copy, pin/hide, rename, delete with confirm |
| OVL-02 | Match | Searchable multi-select playlist picker, New playlist shortcut, toast |
| OVL-03 | Match | Confirmation dialog + toast on removal |
| OVL-04 | Drop | Import/likes review removed |
| OVL-05 | Adapt | Share dialog with link preview, Copy link, toast |
| OVL-06 | Match | `About {name}` dialog: 130 px cover, labeled listeners/followers/genres with comma counts, full bio, `Open in Spotify` border button; height 342.4 + lines*20.15 |
| OVL-07 | Adapt | Report lyrics: issue chips, description, validation, provider payload, toast |
| OVL-08 | Drop | Update/connection/human-check notices removed |
| OVL-09 | Adapt | 820x765 profile modal: header with Settings button + close, 112 avatar, name 26/800, plan badge + comma followers, bio, Open in Spotify / Copy profile link, 175 px tinted artist cards, top tracks panel with rank/cover/hover play, footer note flows and clips; no friends/modules/editor or wheel scroll |
| OVL-10 | Drop | Friends/requests removed |

## K. Host-owned and dropped surfaces

All HOST-01..09 visual items stay outside the native window or are dropped
(login screens, OS overlay player, external sync, external caches, updater).
Strand s9 replaces the old no-DSP note: Settings > Playback now has real
6-band EQ, normalize volume, gapless, and speed controls wired to the backend
DSP. It adds a Desktop tab for native tray, notifications, global shortcuts,
Discord Rich Presence, and the miniplayer. Crossfade, offline downloads,
friends, Jam, Browse, radio/recommendations, and permanent playlist delete
remain unsupported and have no fake toggles.

## Known gaps (final)

Remaining `Partial` items are motion or host limits:

- SHELL-07 / SHELL-08: press scale is a pressed icon size, not a spring tween.
- SHELL-15: tooltip geometry, delay and pointer formula match; spring lag is
  approximated.
- SHELL-21: custom widgets have no native overlay scrollbar beyond the painted
  bar and no image drag-out; focus ring is the host focus state.
- PLAY-03 / PLAY-05 / PLAY-06 / PLAY-07: rise/fade swap exists; icon morph,
  1 s timeline glide and keyboard volume step binding are not animated.
- HOME-01 / HOME-04 / HOME-08: no cover-art blurred backdrop, hint collapse
  width tween, or automatic 400 ms skeleton hold.
- LIB-02: active pill is immediate, not a sliding spring.
- PL-02: inline edit covers title; description uses the dialog.
- QUE-05 and FS-07/08: motion exists but has no frame-timed capture; compact
  fullscreen timeline x offset is approximate and next-cover preload is not
  built.
- Profile: content clips at the modal edge; wheel scroll is not wired.
- Settings language: stored preference; chrome labels translate, body copy
  stays English.
- Dialog/Profile blur uses a cached one-shot CPU blurred frame, not a live GPU
  backdrop pass. Settings stays dim-only.
- Live Spotify login, Web API data and librespot audio remain LIVE-UNTESTED
  without credentials (see `BACKEND.md`). OS-native window controls, DPI
  scaling and frame-timed motion parity are not captured.

## Final status (strand s8)

The row-by-row close-out against `docs/PARITY-AUDIT.md` Part 2 is in
`docs/PARITY-FINAL.md`. Key final values:

- Fresh evidence: 114 script shots plus 2 harness shots (116 PNGs) from the
  final release binary in `docs/screenshots/`; GPU ribbon/veil shots via Xvfb
  + `SPLINE_EFFECTS=1` and visibly different from the fallback (ribbon 6.1%
  changed pixels, veil 83.3% changed pixels at 1440).
- Tokens: light `surface` #f4f7fc, `elevated` #e2e8f3; text-2/text-3 use the
  reference RGBA values in both themes.
- Collection: 232 px tinted hero, 48/700 title, 140 cover, action split with
  Sort/Save/More right, no columns/header/hearts, 64 playlist / 56 album rows.
- Search: 660x54 bar at x=417, island y=122, 28 px filter pills with 15 px
  icons, 15 px inset, 64 rows at 70 pitch, Load more.
- Queue: `Queue` + `N tracks`, 3 header actions, aligned 64 px rows, current
  fill, drag gap/placeholders, Esc cancel.
- Fullscreen: 461 px cover at (124.5,95.5), 32 Montserrat SemiBold lyrics at
  84.8 pitch, word-timed fill, .30 inactive alpha, 336x30 notch, flare masks.
- Settings: 90vw/90vh clamp, content card (490,98) 692x704, 64 px Settings
  head, 4-row Account + Sign out below, Appearance System/Dark/Light + hue
  shift 0°, Shortcuts scopes + Change, rebuilt About with unclipped footer.
- Dialogs/Profile: cached 2 px CPU blur backdrop, 44 px buttons, 78.5 textarea,
  dynamic About artist height, rebuilt Profile with Settings/actions/cards.
- Menu order: Play, Play next, Add to queue, Liked, Add to playlist, artist,
  album, Copy link, Share, Stats (and playlist remove); `Add to queue` appends
  to the end.


## Native client and feature UI parity (strand s9)

| Area | Status | Evidence / notes |
| --- | --- | --- |
| Search Shows/Episodes/Audiobooks filters + paging | Implemented | `state.rs` 9 `SearchFilter`s; `search.rs` two-row pills, icons, Load more, result row kinds, open show/audiobook, play episode; shots `search-shows-*`, `search-episodes-*`, `search-audiobooks-*` |
| Show page | Implemented | `show.rs` cover/title/publisher/description, Save/Remove show, Play latest, episode rows with played/resume/date/duration, paging, episode menu play/save/next/queue/share/copy; shots `show-*` |
| Audiobook page | Implemented | `show.rs` cover/title/author/narrator/description, Save/Remove, Play, chapter rows, paging, speed presets wired to `AudioSettings`; shots `audiobook-*` |
| Library Shows/Audiobooks tabs | Implemented | 6 tabs, grid/list cards, counts in subtitles, context menus, empty state Find shows/audiobooks; shots `library-shows-*`, `library-audiobooks-*` |
| Playlist cover/visibility/delete/import | Implemented | Edit dialog cover picker (rfd) + upload (backend JPEG/256 KiB validation), public toggle for owned, delete confirm -> `playlist_delete`; Import tracks dialog -> `playlist_import`; playlist context menu exposes Import; shots `dialog-edit-*`, `dialog-import-*` |
| Local Files folder/scan/playback | Implemented* | Choose folder (rfd), Scan, folder echo, inline errors, tracks with title/artist/album/duration, real `file://` playback path; shots `local-scan-*`, `local-scan-error-*`. Local path does not apply DSP and plays one file at a time |
| Settings > Playback | Implemented | 6-band EQ sliders (-12..+12 dB), Reset flat, enable toggle; Normalize; Gapless; Autoplay; speed 0.5..3.5x with pitch note; Fade in/out 0..12 s; cache folder choose/clear; Pause on device change; Storage & offline card; persisted via backend; shots `settings-playback-*`, `settings-playback-crossfade-*`, `settings-storage-*` |
| OS media controls (souvlaki) | Implemented* | MPRIS/SMTC/Now Playing metadata/playback publication and command mapping; headless-safe; Linux runtime verified without session bus; real desktop sessions LIVE-UNTESTED |
| Desktop notifications | Implemented* | notify-rust on track change; Settings > Desktop toggle, default on; headless-safe |
| System tray | Implemented* | tray-icon StatusNotifierItem menu Play/Pause, Next, Previous, Show/Hide, Quit; Settings > Desktop toggle, default on; needs tray host + D-Bus |
| Global shortcuts | Implemented* | global-hotkey media keys + Ctrl+Shift+S show/hide; Settings > Desktop toggle, default off; X11 on Linux only |
| Miniplayer | Implemented | `mini.rs` separate frameless always-on-top viewport with cover/title/artist/transport/seek/close; player bar button, Settings > Desktop button, global shortcut; shot `miniplayer-1440-dark` |
| Discord Rich Presence | Implemented* | optional toggle default off; presence lines from track/paused; clears on quit/toggle; needs Discord app and `SPLINE_DISCORD_CLIENT_ID`; missing socket ignored |
| Single instance | Implemented | local TCP port 47823 forwards show request; second launch exits; skipped in scene/test harnesses |
| Desktop settings tab | Implemented | toggle rows + miniplayer + limits note; shots `settings-desktop-1440-dark/light` |

Remaining gaps after s9: live Spotify writes for episodes/playlists are
untested without credentials; macOS/Windows native media paths are compile
gated but unverified; tray/hotkeys/notifications depend on the desktop
session; local playback has no queue/DSP; speed has no pitch correction;
crossfade, offline, friends, Jam, Browse, radio/recommendations, credits, and
permanent playlist delete remain unavailable through the public API. Queue
mutation endpoints stay unsupported. Visual reference parity items from s8
keep their earlier notes.


## UI feature parity (strand s17)

Screens: `crates/spline-app/src/browse.rs` (Browse grid and category page),
`side.rs` (Now Playing panel and Friend Activity drawer), `userprofile.rs`
(public user profile), `credits.rs` (track credits dialog), plus additions in
`artist.rs`, `collection.rs`, `search.rs`, `overlays.rs`, `queue.rs`,
`fullscreen.rs`, `state.rs` and `backend_worker.rs`.

| Area | Status | Notes |
| --- | --- | --- |
| Browse rail entry + grid | Implemented | New `Route::Browse` rail item with compass icon; `browse_all` category cards and shelves; loading skeleton, error + retry; opens category pages; context menus on shelf cards; shots `browse-*` |
| Browse category page | Implemented | `browse_page` header title/subtitle/color/image, shelves of playlist/album/artist/track cards, `browse_section` Load more paging, card play/open/context menus; `Route::BrowsePage(uri)` in history/back/forward; shots `browse-page-*` |
| Radio | Implemented | Go to radio in track, album, and artist menus plus Start radio button on artist page; `radio_for_seed` opens the resulting playlist with Play; shots `radio-*` |
| Playlist recommendations | Implemented | Playlist page Recommended shelf from `playlist_recommendations` with Add to playlist, Add to queue, More menu, click-to-play; loading/error/empty; shots `playlist-recommended-*` |
| Autoplay toggle | Implemented | Settings > Playback toggle bound to `AudioSettings.autoplay` and persisted via `set_audio_settings`; engine continuation path; shot `settings-playback-crossfade-*` |
| Related artists | Implemented | Artist page Fans also like round avatar cards from `related_artists`; open artist and context menu; shot `artist-related-*` |
| Track credits | Implemented | Show credits in track menu and Now Playing panel; Credits dialog with grouped roles, contributor rows, artist links, AI badge, sources, loading/error; shots `dialog-credits-*` |
| User search | Implemented | Users filter routes through backend `search_page`/`searchUsers`; user rows with avatar, name, @handle open `Route::User`; shot `search-users-*` |
| User profile | Implemented | `user_profile` page with avatar, name, followers/following, public playlist grid, Follow/Unfollow (`follow_user`/`unfollow_user` with real error toast), Open in Spotify, Copy link; shots `user-profile-*` |
| Account settings | Implemented | Account info plan/followers from `account_info` when available; Advanced account secure masked `sp_dc` field (Save/Clear via `set_web_cookie`/`clear_web_cookie`), `web_token_status` Missing/Anonymous/User pill, help copy, Private session documented as unavailable; followed users list with profile links; shots `settings-account-*` |
| Friend Activity | Implemented | Right drawer tab from player bar/fullscreen; polls `friend_activity` every 60 s while visible and on focus; avatar/name/track/artist/context/timestamp/playing; empty state explains optional web cookie; error + retry; per-friend hide/show via `friend_hidden_state`/`friend_hide`; never persisted; shots `friends-*` |
| Now Playing side panel | Implemented | Toggle from player bar and fullscreen; right sidebar with track header, About the artist (stats, top cities, bio, external links), Credits + Show all, Next in queue, On tour, Merch, related videos/canvas/preview when present; `now_playing_panel` cached per track with loading/error; queue-style drawer motion; shots `nowplaying-*` |
| Blend | Implemented | Real Blend dialog: create (`blend_create`), join by invite link/code (`blend_join`), joined view with members, copy invite, Open playlist, Leave Blend (`blend_leave`); honest account-change note and inline errors; shots `dialog-blend-*` |
| Cache / offline / storage | Implemented | Storage and offline card: `cache_info` path/size/files/limit, Clear cache with confirmation (`clear_cache`), Keep Liked Songs cached (`prefetch`), offline badge and streaming/local readiness (`offline_state`); honest copy that encrypted cache needs network; local files remain the only offline-playable content; shots `settings-storage-*` |
| Queue edits | Implemented | Remove/reorder/undo gated by queue capability flags and wired to backend; header Clear button calls `queue_clear`; async worker polling shows backend errors; mock edits work, real depends on engine queue support |
| Fade in/out | Implemented | Settings > Playback slider 0..12 s bound to `AudioSettings.crossfade_ms`; label explains fade through silence, not overlapping crossfade |

Honest gaps for s17: user-token production paths (`sp_dc` cookie) are untested
without a real cookie; Jam is not implemented; offline streaming is not
available; overlapping crossfade is not available (fade through silence only);
private session has no toggle; real queue edits rely on the engine's queue
mirror and `set_queue`; internal browse/radio/panel calls can fail on networks
that block Spotify's web-player endpoints and show inline errors.
