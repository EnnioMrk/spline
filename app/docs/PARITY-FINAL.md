# Spline visual parity — final report (strand s8, s9 addendum)

Date: 2026-12-24.
Scope: Part 2 of `docs/PARITY-AUDIT.md` (visual parity against the Spline
Spicetify reference in `../spicetify-liner`).
Owned code: `app/crates/spline-app/**`. No commit or push.

## Answer first

All Part 2 audit rows are addressed or documented.

- §2.2 baseline: 32 rows. 27 match the reference geometry and tokens. 5 are
  intentional inventory or data differences (listed below).
- §2.3 mismatch list: 49 rows. 43 are resolved in code and screenshots. 6
  are intentional or host/motion limits. Every row is in the table below.
- §2.4 tokens: all listed color, alpha, radius and type tokens now match
  `tokens.css`. Light `surface`/`elevated` and `text-2`/`text-3` values are in
  `theme/color.ini` and `crates/spline-core/src/theme.rs`.
- §2.5 coverage: 114 fresh script shots (116 PNGs with 2 harness shots) cover every core scene plus tooltip,
  search history, settings search states, tooltip, About artist, toast, menu
  and GPU effects. Remaining gaps are frame-timed motion captures, profile
  wheel scroll, native OS chrome and live backend states.
- §2.6 items 1–10 are answered in section 7.

Intentional deviations come from `INVENTORY` and mock fixture data. They are
not visual regressions: artist avatar/Follow/Share/More/latest-release card,
Settings Playback 5 rows, Settings Account Sign out below the card, language
stored as a preference with translated chrome labels only, Profile footer
note and 3-artist mock data, mock home mix/shelf counts, and CPU-cached blur
for dialog backdrops.

## Evidence

Commands, run from `app/` with the Rust toolchain:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p spline-app
bash scripts/screenshots.sh /tmp/opencode/shots-final ./target/release/spline
```

- Final shots: `docs/screenshots/*.png` (114 fresh shots plus 2 harness shots,
  116 PNGs from the final release binary, captured 2026-12-24). The two Linux harness shots
  `shell-linux-xvfb.png` and `shell-light-linux-xvfb.png` stay in the folder.
- Reference truth: `../spicetify-liner/src/ui/tokens.css`,
  `/tmp/opencode/ref-shots/` (129 files) and `/tmp/opencode/ref-metrics*.json`.
- GPU effects: `SPLINE_EFFECTS=1` under Xvfb (not `--headless`). Output:
  `home-ribbons-1440-dark.png`, `home-ribbons-1440-light.png`,
  `home-ribbons-1024-dark.png`, `fullscreen-veil-1440-dark.png`,
  `fullscreen-veil-1024-dark.png`. Fallback output stays in the regular
  `home-*` and `fullscreen-*` shots.
- Pointer/paint fixes: `ui::scale_alpha` and `ui::with_alpha` now scale
  premultiplied channels correctly. All final shots include that fix.

## 1. §2.1 Method and coverage

| Audit point | Final state |
| --- | --- |
| 66 stale app screenshots | Replaced by 114 fresh shots (116 PNGs with 2 harness shots) from the final release binary. |
| No tooltip/search-history/GPU/1024 modal shots | Added `tooltip-1440-dark`, `search-history-1440-dark`, `search-history-1024-dark`, `settings-search-empty-1440-dark`, `settings-search-account-1440-dark`, `dialog-aboutartist-1440-dark`, `dialog-create-1024-dark`, `menu-1024-dark`, `toast-1024-dark`, `fullscreen-inst-1440-dark`, `fullscreen-inst-1024-dark`, `library-list-1440-dark` and the ribbon/veil GPU shots. |
| Reference data differs from mock fixtures | Recorded as fixture differences in section 6. Geometry and tokens are compared against `tokens.css` and measured reference boxes. |
| Static frames only | Static geometry is verified. Motion uses the documented ease helpers and reduced-motion guard; frame-timed 60/120 Hz capture is still not done (section 7, item 7). |

## 2. §2.2 Reference baseline — row by row

| Surface | Reference | Final app | Result |
| --- | --- | --- | --- |
| Shell inset / radius / gap | 6 / 12 / 6; page 14 | 6 / 12 / 6; page 14 | Match |
| Rail / nav / cover | 56; 44×36 r9; 40 r8; avatar 40 r8 | 56; 44×36 r9; 40 r8; avatar 40 r8 | Match |
| Header / history / capsule | 28; 26 r8; capsule 32 with 3×26 | Same. Close button hover keeps `#E81123`. | Match |
| Player bar / cover / text | 66; 50 r8; 15/17; 13; 11 Montserrat | 66; 50 r8; 15/17; 13; 11 | Match |
| Timeline / volume | max 460; volume 80×4 | max 460; volume 80×4 | Match |
| Dark tokens | bg `#090c14`, surface `#0e131f`, elevated `#151c2d`, panel `#1a2235`, accent `#9dbbff`, text `#f4f7ff` | Same | Match |
| Light tokens | bg `#e6ebf5`, surface `#f4f7fc`, elevated `#e2e8f3`, panel `#d8e0ee`, accent `#3157ff` | Same (`theme/color.ini` [Light]) | Match |
| Text-2 / text-3 (dark) | rgba(235,241,255,.72) / rgba(220,230,250,.50) | Same (`theme.rs:177`) | Match |
| Text-2 / text-3 (light) | rgba(15,21,36,.72) / rgba(15,21,36,.52) | Same | Match |
| Home hero | 50/80, weight 771, line-height .93; 42/64 at ≤1100; 34/52 at ≤820; actions 20 below | Same (`home.rs:140-158`) | Match |
| Home mixes / shelf headings | Mixes 34; shelves 30; two-tone lead/accent | `Your Mixes` 34; shelf 30; `ui::text_left_accent` | Match |
| Home cards | 175×175 r8, gap 28, pad 24 | Same | Match |
| Hint bubble | 202.6×30 r8, `New!` badge, accent border | `New!` badge, 30 px height, dynamic width (`home.rs:309`) | Match |
| Search bar | 660×54 at x≈416, y=60, r8 | 660×54 at x=417, y=60, r8 | Match |
| Search island / filters | y=122; 28 px pills, 15 px icons; rows x=431 w=630, 64 h + 6 gap | y=122; 28 px pills with 15 px icons; inset 15, row 630×64 at 70 pitch | Match |
| Search rows | title 16/400, sub 15/350, duration 14, 48 cover r8, explicit before title, bullets | Same | Match |
| Library tabs | 59.6×32 r9, accent active, text `#0a1124`, 14 px, gap 8, no counts | Same (`library.rs:127-182`) | Match |
| Library cards | 167.7 r8, gap 24, title 14/500, sub 13 | Same; rounded artist covers | Match |
| Collection hero | 232 px tinted layer; cover 140 r6; title 48/700; owner 18; meta 14; actions 32 at +16 | Same (`collection.rs:221-470`) | Match |
| Collection list | No header/columns/hearts; row 64 playlist, 56 album; pad 4; cover 48; title x=168 | Same (`collection.rs:838-1060`) | Match |
| Artist banner | 340 px photo; name 48 at x=92, y=185; listeners 18; bio 13×2; actions 32 | Same. Avatar 132, Follow/Share/More and latest-release card are inventory extras. | Match + Intentional |
| Queue | 440×786 r14; title 16/600 + count 12; 3 actions 36×32; rows 64; current fill; no offset | Same (`queue.rs:25-380`) | Match |
| Fullscreen | Cover 461 at (124.5, 95.5); title 20/600; like 40; transport 44; volume 60%; lyrics 32 Montserrat 600, 44.8 row, 84.8 pitch, inactive .30; notch 336×30 | Same (`fullscreen.rs`) | Match |
| Dialogs | 2 px blur + dim .15; panel r20; title 17/600; subtitle 12.5; input 44; textarea 78.5; buttons 44 r8; create 440×353.6 | Same. Blur uses a cached CPU-blurred frame. Create is 440×354. | Match |
| Menus | 195×375 r11; pad 4; row 30; icon 16; label 13; sep 1 | Same structure; width auto min 160; row 30, icon 16, label 13 (`app.rs:3938`) | Match |
| Toast | 440 top 44; title 15; desc 12.5; r10; close 14 | 440 top 44; height 41.6; title 15; desc 12.5 | Match |
| Settings shell | 940×720 capped 90vw/90vh; 240 sidebar; content (490,98) 692×704; 64 px head; title 16/600 | Same. At 1024 it clamps to 921.6×630. | Match |
| Profile | 820×765 max; header; 112 avatar; name 26/800; Settings; Open in Spotify / Copy profile link; artist cards; top tracks | Same; 3 artists from mock data; footer note flows at end | Match + fixture |
| Settings About | 54 logo mark; Spline; Version pill; 2-line lead; 5 rows; 2 link buttons; footer | Same (`overlays.rs:2787-2990`) | Match |
| Appearance | Language select; System/Dark/Light; accent chips; Hue shift 0°; toggles; morph/slide; reduced motion | Same; hue shift rotates the base accent and starts at 0° | Match |
| Shortcuts | Reset all; scope tabs; keycap chips; Change buttons | Same; arrow keys use Phosphor arrow icons; recording conflict state is not flagged | Match + limit |
| Local Files | Title; From this computer; Play all; count chip; rows with More | Same (`artist.rs:860-1040`) | Match |
| Liked page | Title 48; owner; "N tracks · duration"; no columns; blue cover | Same (`collection.rs:140-160`; `assets.rs` likes cover) | Match |

## 3. §2.3 Mismatch list — row by row

| Audit row | Final status | Evidence / change |
| --- | --- | --- |
| Light tokens (surface/elevated) | Resolved | `theme/color.ini` [Light] sidebar `#f4f7fc`, card `#e2e8f3`; `crates/spline-core/src/theme.rs` reads them. `theme_tests::light_tokens_come_from_light_section`. |
| Text-2/3 tokens | Resolved | `theme.rs:177-186` uses the reference RGBA values. |
| Cover-tinted hero | Resolved | 232 px cover-derived layer in `collection.rs:221-254`. Liked uses accent blue. Shots: `playlist-1440-dark`, `liked-1440-dark`, `album-1440-dark`. |
| Collection hero type | Resolved | Title 48/700, owner 18, meta 14; cover 140 r6; actions y=hero+156 (`collection.rs:392-440`). |
| Action row structure | Resolved | Left Play all + Shuffle; right Search in…, Add to queue, Sort 52×32, Save to library when applicable, More (`collection.rs:437-810`). Shots: `playlist-1440-dark`, `album-1440-dark`. |
| List header/columns/hearts | Resolved | Header, columns, index, album/date, hearts and row covers removed; title x=168; More per row. |
| Album rows 56 px | Resolved | `row_h = 56` on album page, number-only, pad 4 8 (`collection.rs:838`). |
| Library tabs | Resolved | No counts; 14 px, r9, accent active, gap 8 (`library.rs:127-182`). Shot: `library-1440-dark`. |
| Library control sort in All | Resolved | Sort removed from the library header; controls are Search 220×32, Grid/List 52×32, Create playlist (`library.rs:183-333`). |
| Local Files page | Resolved | Copy, Play all, count chip, per-row More and artist-only subtitle (`artist.rs:860-1040`). Shot: `local-1440-dark`. |
| Liked cover art | Resolved | Bundled blue heart/folder-style illustration via `assets::likes_cover()`. Shot: `liked-1440-dark`. |
| Home hero block | Resolved | Line-height .93 and 20 px action gap; responsive 42/64 and 34/52 (`home.rs:135-215`). |
| Mixes heading | Resolved | `Your Mixes`, 34 px, two-tone (`home.rs:470-495`). Mock has 3 mixes. |
| Shelf heading duplicate | Resolved | Shelf uses backend title (`Recently played` in mock), 30 px, two-tone. |
| Hint bubble | Resolved | `New!` badge, 30 px height, 8 r, panel border (`home.rs:309-380`). |
| GPU effects (HOME-03/FS-02) | Resolved + fallback | GPU shots captured under Xvfb with effects truly enabled: `home-ribbons-*`, `fullscreen-veil-*`. Measured GPU vs fallback at 1440: ribbon 6.13% changed pixels (bbox 1002,40–1428,267), veil 83.23% changed pixels (full screen). Painter fallback stays for no-GPU runs. |
| Search filter pills | Resolved | All 6 icons 15 px; 28 px pills r12; moving highlight (`search.rs:255-335`). Shots: `search-1440-dark/light`. |
| Search rows inset/pitch | Resolved | Inset 15 px, row 630×64, pitch 70, 48 cover, explicit before title, bullets (`search.rs:520-620`). |
| Search bar placement | Resolved | 660×54, x=417 at 1440, y=60; island y=122 (`search.rs:23-182`). |
| Queue header | Resolved | `Queue` 16/600 + `N tracks` 12 + shuffle/repeat/clear 36×32 (`queue.rs:50-132`). |
| Queue current row | Resolved | Same alignment for all rows; current uses `fill`; no EQ bars or +18 offset (`queue.rs:260-380`). |
| Queue reorder/remove/Esc | Resolved + limit | Gap placeholder, drag reorder, remove collapse/undo, Esc cancel (`queue.rs:180-260`). Frame-timed motion not recorded. |
| Fullscreen cover scale | Resolved | `fullscreen_scale_ref`: 461×461 at (124.5, 95.5) on 1440×900 (`fullscreen.rs:1394`). |
| Fullscreen lyrics | Resolved | Montserrat SemiBold 32, row 44.8, pitch 84.8, inactive .30, active accent, word-timed karaoke cut, 220 ms fade (`fullscreen.rs:1150-1300`). |
| Fullscreen notch | Resolved | 336×30 centre notch with provider, offset, `Word-timed lyrics` status (`fullscreen.rs:677-990`). |
| Notch flare masks | Resolved | `paint_notch` draws the SVG-like square top, rounded bottom and shoulder fillets for close/centre/window notches. |
| Fullscreen state copy | Resolved | `No lyrics for this track`, `Instrumental`, `This track has no lyrics.`, retry and provider menu (`fullscreen.rs:1030-1130`). |
| Dialog backdrop blur | Resolved (CPU cache) | `prepare_blur`/`paint_blur_layer` capture one shell frame, run a separable box blur (~2 px) and cache the texture (`app.rs:3800-3870`). Dialogs and Profile paint it; Settings stays dim-only. |
| Create dialog size/buttons | Resolved | Button height 44, inputs 44, textarea 78.5, description gap 14, dialog 440×354 (`overlays.rs`). Shot: `dialog-create-1024-dark`, `dialog-create-1440-dark`. |
| Menu geometry | Resolved | r11, pad 4, row 30, icon 16, label 13, separators 1 px inside 9 px gap (`app.rs:3938-4080`). |
| Toast metrics | Resolved | 440 wide, top 44, height 41.6, title 15, desc 12.5, close 14. Shots: `toast-1440-dark`, `toast-1024-dark`. |
| Tooltip | Resolved | Pointer formula x=px+14-w (flip <8), y=py-12-h (flip <8), side-aware arrow, 30 px pill, 200 ms delay; focus-anchored variant. Shot: `tooltip-1440-dark`. |
| Settings content header | Resolved | 64 px `Settings` header with title 16/600 tab heading under it; content card at (490,98) 692×704 at 1440 (`overlays.rs:1675-1720`). |
| Settings sidebar | Resolved | Search 44 px; nav starts at 156; footer name + `Premium` + arrow; `Reset preferences` (`overlays.rs:1393-1670`). |
| Settings 1024 clamp | Resolved | `0.9*w × 0.9*h`, 921.6×630 at 1024×700 (`overlays.rs:1393`). Shot: `settings-1024-light`. |
| Settings Account | Resolved + Intentional | 4-row card: Profile avatar/name, Account type, Followers comma count, Account settings with `Open Spotify account` border button. Sign out stays below the card as the single reachable sign-out control. |
| Settings Appearance | Resolved | Language select; System/Dark/Light with icons; accent chips + check; Hue shift 0–360° rotating base accent; toggles; Morph/Slide; Reduced motion (`overlays.rs:2025-2289`). Shots: `settings-appearance-*`. |
| Settings Shortcuts | Resolved + limit | Reset all; All/Playback/Search/Navigation scope pills; split keycaps; Change 68×32; arrow tokens drawn with Phosphor arrow icons. Shortcut conflict state is not flagged. |
| Settings About | Resolved | 54 px accent logo mark, `Spline`, `Version 0.1.2` pill, 2-line lead naming the standalone native Rust desktop client with Spicetify as legacy/secondary, 5 info rows (Client, Spotify, Spicetify, Last probe check, Updates and links), 2 border buttons and unclipped footer. |
| Settings Playback rows | Intentional | Real 6-band EQ, Normalize volume, Gapless, Playback speed, Audio cache folder, Pause on device change, and Audio output rows; copy is shortened so no row ends in an ellipsis. `INVENTORY` requires device controls; the reference has 3 rows. |
| Profile dialog | Resolved + Intentional | 820×765 cap, header 66, Settings border button + accent focus ring, close 28, hero, actions, 175 px tinted artist cards, top tracks panel, footer note. Mock returns 3 artists; note clips at the panel edge on overflow and wheel scroll is not wired. |
| Share/create dialog verify | Resolved | `dialog-share-*`, `dialog-create-*`; 420 share width, 440 create width, matching padding. |
| Report dialog verify | Resolved | `dialog-report-*`; issue chips, description, validation, provider payload. |
| Track menu order | Resolved | `Play, Play next, Add to queue, Save/Remove Liked, | Add to playlist, Go to artist, Go to album, | Copy link, Share, Stats for nerds` (+ playlist remove with separator). `Add to queue` uses `AddQueueEnd`. Shot: `menu-1440-dark`. |
| Likes page copy | Resolved | `N tracks · M min S sec`; owner line; no columns/hearts (`collection.rs:140-160`). |
| Artist page | Resolved + Intentional | Banner 340, name 48 at x=92 y=185, listeners 18, 2-line bio, actions bottom-left, Popular rows 64, albums 180 with bullets, About. Avatar 132, Follow/Share/More and latest-release card are intentional. |
| Artist popular rows | Resolved | No index column; 48 cover, title 16, sub 15, explicit before sub, duration 14, More; empty duration column removed. Shot: `artist-1440-dark`. |
| Home responsive hero | Resolved | 42/64 at ≤1100, 34/52 at ≤820 (`home.rs:140-150`). Shot: `home-1024-light`. |
| Window controls hover | Not captured | Close hover uses `#E81123`; minimize/maximize use hover fill. Still frames cannot show hover; code verified. |

## 4. §2.4 Token mismatches

| Token | Reference | Final app | Verdict |
| --- | --- | --- | --- |
| surface | `#0e131f` / `#f4f7fc` | Same | Match |
| elevated | `#151c2d` / `#e2e8f3` | Same | Match |
| panel / selected-row | `#1a2235` / `#d8e0ee` | Same | Match |
| primary (player) | `#0e131f` / `#f4f7fc` | Same | Match |
| text-2 | rgba(235,241,255,.72) / rgba(15,21,36,.72) | Same | Match |
| text-3 | rgba(220,230,250,.50) / rgba(15,21,36,.52) | Same | Match |
| border | rgba(180,202,255,.12) | Derived from `#b4caff` at alpha | Match |
| accent / accent-text | `#9dbbff`/`#9dbbff`; light `#3157ff`/`#2443d4` | Same | Match |
| hover/fill/active | 180,202,255 @ .08/.10/.14 | Same | Match |
| success/warning | `#ffd08a` | Same | Match |
| radii | item 12, panel 14, dialog 20, control 8 | Same | Match |
| search bar fill | `#1a2235` | Same | Match |
| light lyrics | rgb(15,21,36) on light surface | Light lyrics now use dark text on the light veil | Match |

`ui::scale_alpha` and `ui::with_alpha` keep premultiplied alpha correct.
Before this fix, translucent colors lost about half their brightness.

## 5. §2.5 Coverage gaps

Released in `docs/screenshots/`:

- Tooltip (`tooltip-1440-dark`).
- Search history (`search-history-1440-dark`, `search-history-1024-dark`).
- Settings search states (`settings-search-empty-1440-dark`,
  `settings-search-account-1440-dark`).
- About artist dialog (`dialog-aboutartist-1440-dark`).
- Settings appearance after the layout rewrite (`settings-appearance-1440-dark`,
  `settings-1024-light`).
- 1024 overlays: `dialog-create-1024-dark`, `toast-1024-dark`,
  `menu-1024-dark`, `fullscreen-inst-1024-dark`, `search-history-1024-dark`.
- States: error/empty/loading/signed-out shots in `gate-real-*`, `home-*`,
  `library-*`, `playlist-*`, `search-*`, `fullscreen-*`, `artist-error-*`.
- GPU effects: ribbon and veil shots listed in Evidence.

Still not covered by app stills: frame-timed drag/reorder motion, hover and
pressed variants of window/player controls, profile wheel scroll, OS
window-frame/DPI scaling, and live Spotify account states.

## 6. Intentional deviations and fixture differences

| Item | Reason |
| --- | --- |
| Artist page keeps 132 px avatar, labelled Follow, Share, More, latest-release card | `INVENTORY` requires artist follow/share/menu and release discovery. The harness omits them. Main banner text and action positions follow the reference CSS. |
| Playback has 5 rows | `INVENTORY` requires device controls (`Pause on device change`, `Audio output`). The harness shows 3 rows. |
| Sign out below the Account card | The account card keeps the 4 reference rows and a border `Open Spotify account` button. Sign out stays below as the only sign-out control. |
| Language is a stored preference; chrome labels translate, body copy stays English | Inventory parity: keys exist for chrome labels and route labels; long settings descriptions stay English. |
| Profile footer note flows and clips at panel edge | Matches the reference footnote text. Mock data has 3 artists and 4 tracks, not 4/6; profile wheel scroll is not wired. |
| Home shows 3 mixes and `Recently played`; reference shows 4 mixes and `Popular albums` | Mock fixture data. Heading size, card size, spacing and two-tone `Your Mixes` match. |
| Track, playlist, artist counts, bio length, search query scene (`neon` vs `nova`) | Mock/reference fixture data; not layout differences. |
| Dialog/Profile backdrop uses a cached CPU blur | Visual match for the 2 px blur with no extra GPU pass. Settings keeps dim-only per modal styling. |
| Motion uses eased approaches instead of reference springs | `SHELL-07/08`, `PLAY-05/06`, `HOME-02/04`, `LIB-02` keep documented ease timings; reduced motion turns them off. |
| GPU effects fall back to painter ribbons/veil | Headless/no-GPU runs still draw a close fallback. GPU shots verify the wgpu path under Xvfb. |

## 7. §2.6 Final-build checks (1–10)

1. **Fresh screenshots**: done. 114 script shots plus 2 harness shots
   captured from the final release binary; every §2.3 row references a shot or
   source file.
2. **GPU effects**: done under Xvfb with `SPLINE_EFFECTS=1`; ribbons and
   fullscreen veil shots are in `docs/screenshots/`. The fallback is also
   captured.
3. **Settings appearance**: done. Language select, System/Dark/Light,
   accent chips, hue shift at 0°, sidebar toggles, search animation and
   reduced motion are in `settings-appearance-1440-dark` and
   `settings-1024-light`.
4. **Search active pill**: done. Sliding highlight is visible in
   `search-1440-dark` and `search-1440-light`.
5. **Auth gate**: done. `gate-real-1440-dark` covers the signed-out state.
6. **Queue drag/placeholder/Esc/undo**: implemented in `queue.rs` (placeholder
   gap, neighbor shifts, Esc cancel, remove/undo). Still frames cover the
   resting states; frame-timed motion capture is not done.
7. **Motion at 60/120 Hz**: not frame-timed. Eased helpers and reduced-motion
   branches are code-verified; spring parity is an approximation.
8. **1024 modal and responsive hero**: done. `home-1024-light`,
   `settings-1024-light`, `dialog-create-1024-dark`, `fullscreen-1024-*`,
   `search-1024-light` and `artist-1024-*` cover the resized layouts.
9. **Tooltip, menus near edges, nested dialogs, stacked toasts, drag/undo**:
   tooltip, menu 1024, stacked toasts (`SPLINE_TOAST_STACK`), create/edit/
   share/report/confirm dialogs and About artist are captured. Menus clamp to
   the screen edges (`app.rs:3970`). Drag/undo remains motion-only.
10. **Platform rendering**: not testable here. Linux Xvfb captures exist;
    macOS/Windows native window controls and 125/150% DPI are not captured.


# Strand s9 addendum — feature UI and native client

Date: 2026-12-24. Scope: feature parity UI and native desktop integrations
(strand s9). No visual tokens or geometry changed outside the new surfaces.

## Outcome

- New UI surfaces: Show page, Audiobook page, search filters Shows/Episodes/
  Audiobooks with two-row pills and paging, Library Shows/Audiobooks tabs and
  entries, Local Files folder picker/Scan/real playback, expanded Edit
  playlist dialog (cover upload, public toggle, delete), Import tracks dialog,
  expanded Settings > Playback, Settings > Desktop, Miniplayer viewport.
- Native integrations: OS media controls (souvlaki), notifications
  (notify-rust), tray (tray-icon/ksni), global hotkeys (global-hotkey),
  Discord Rich Presence, single instance, and `SPLINE_DISABLE_NATIVE=1`.
- Backend/core support: local audio worker (`local_player.rs`), file URI
  helpers, local source routing and source switching in mock/real backends,
  episode save/remove APIs (`/me/episodes`), audio settings/cache persistence
  wired to UI.
- Proof commands from `app/`:
  `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`;
  `cargo test --workspace`; `cargo build --release -p spline-app`;
  `bash scripts/screenshots.sh docs/screenshots ./target/release/spline`.
- Test results: core unit/integration and app tests pass. Workspace test totals
  include 36 core lib tests, 6 backend_extended, 21 backend, 16 parity, 24
  spotify, 7 theme, and 29 app tests. Screenshot run: 114 ok, 0 ERR; 116 PNGs
  in `docs/screenshots/` (plus 2 harness shots).
- Visual inspection: Show/Audiobook pages, search filter wrapping, Library
  Shows/Audiobooks in dark and light, Settings Playback (top + scrolled),
  Settings Desktop, expanded Edit dialog, Import dialog, Local scan and error,
  Miniplayer, and light variants were inspected. Playback slider and cache
  label overlaps found during review were fixed before the final capture.

## New screenshots

Dark 1440x900: `show-1440-dark`, `audiobook-1440-dark`,
`search-shows-1440-dark`, `search-episodes-1440-dark`,
`search-audiobooks-1440-dark`, `library-shows-1440-dark`,
`library-audiobooks-1440-dark`, `local-scan-1440-dark`,
`local-scan-error-1440-dark`, `dialog-edit-1440-dark`,
`dialog-import-1440-dark`, `settings-playback-1440-dark`,
`settings-playback-scroll-1440-dark`, `settings-desktop-1440-dark`,
`miniplayer-1440-dark`.

Light 1440x900: `show-1440-light`, `audiobook-1440-light`,
`search-shows-1440-light`, `library-shows-1440-light`,
`library-audiobooks-1440-light`, `local-scan-1440-light`,
`dialog-edit-1440-light`, `dialog-import-1440-light`,
`settings-desktop-1440-light`, `settings-playback-1440-light`.

Dark 1024x700: `show-1024-dark`, `audiobook-1024-dark`,
`search-shows-1024-dark`, `library-shows-1024-dark`.

## Remaining gaps (honest)

- Crossfade, offline downloads, friends/following, Jam, Browse/new releases/
  categories, radio/recommendations, credits, and permanent playlist delete
  are not possible through the public Web API. No fake switches exist for
  crossfade, offline, or autoplay.
- Local playback is one file at a time and has no DSP chain. Local next
  returns an error. Local output hardware was not available on this headless
  host; tests cover decode/validation and the missing-device path.
- Native MPRIS/SMTC/Now Playing, tray menus, global keys, notifications, and
  Discord were not tested on a live desktop session or with Discord running.
  Windows/macOS native paths are compile-gated and were not built on those
  hosts here. Global hotkeys are X11-only on Linux.
- `SPLINE_DISCORD_CLIENT_ID` is required for Discord presence.
- Live Spotify writes (`PUT/DELETE /me/library` for show/episode/audiobook
  URIs, `PUT /playlists/{id}` visibility, `DELETE /playlists/{id}/items` with
  `items`, playlist cover/import/delete response codes) remain LIVE-UNTESTED
  without credentials. Playlist delete on Spotify removes the playlist from
  the library only. Search `type=user` is never sent; the Users filter shows a
  partial warning, and `all` requests track/artist/album/playlist/show/
  episode/audiobook.


# Strand s11 final-fix addendum

Date: 2026-12-24. Scope: fix remaining live-contract bugs and visual blockers
from the s6 follow-up audit. No commit or push.

## Live Web API contract fixes (spline-core)

- Playlist visibility uses `PUT /playlists/{id}` with `{"public": bool}`
  (`spotify/api.rs::playlist_set_visibility`). Test asserts PUT and rejects a
  PATCH fallback (`parity_tests::playlist_cover_visibility_delete_and_import`).
- Playlist remove sends body `{"items":[{"uri": ..., "positions": [...]}]}` to
  `DELETE /playlists/{id}/items`. Test asserts `items` and no `tracks` key
  (`spotify_tests::playlist_crud_and_mutations_call_expected_endpoints`).
- Show/episode/audiobook save and remove call `PUT/DELETE
  /me/library?uris=spotify:show|episode|audiobook:{id}`. Saved-list reads keep
  `GET /me/shows` and `GET /me/audiobooks`. Wiremock tests fail on the legacy
  endpoints and assert the library URI query (`shows_episodes_and_saved_shows_endpoints`,
  `audiobooks_chapters_and_saved_audiobooks_endpoints`).
- Search never sends `type=user` (`map_search_type("users")` is empty and
  `search_page` returns an empty result with a partial warning without a
  request). `all` requests `track,artist,album,playlist,show,episode,audiobook`.
  Limit stays clamped to 1..=10. Tests assert exact type query strings for every
  filter and the 10 limit (`search_maps_all_types_and_supports_paging`,
  `search_extended_types_clamps_limit_and_pages`,
  `search_limit_is_clamped_to_ten`).
- Play next stays append-only on the real API. `Backend::queue_prepend_supported`
  is false on `RealBackend`, so the live track menu says "Play next (adds to
  queue end on Spotify)" and the toast states the track is queued at the end.
  Test `queue_prepend_capability_matches_backend_contract`.

## Visual fixes (spline-app)

- GPU effects were silently disabled in `scripts/screenshots.sh`: the
  `SPLINE_EFFECTS=1` branch set `SPLINE_DISABLE_EFFECTS=` (empty), while the app
  treated any set value as disabled. `app.rs::effects_enabled_from` now treats
  only 1/true/yes as disabled (unit tested), and the script omits the variable.
- Ribbon: `ribbon.wgsl` was rewritten from horizontal bands to 7 tilted glowing
  elliptical strands with white-hot cores and a soft halo; the callback rect
  adds a 20/10 px margin so the halo fades inside the clip. Painter fallback is
  thicker with halo and core passes. Measured at 1440 dark: fallback vs GPU
  differs in 6.13% of pixels (bbox 1002,40–1428,267, max 173); 1024: 9.03%;
  light 1440: 6.02%.
- Fullscreen veil: `veil.wgsl` brightens and swirls the sampled cover texture
  with a smaller blur radius; the scrim stays. Measured at 1440 dark: fallback
  vs GPU differs in 83.23% of pixels (bbox full screen, max 95); 1024: 84.47%.
  Fallback stays visible for no-GPU runs.
- Shortcut arrow keycaps draw Phosphor `ARROW_RIGHT/LEFT/UP/DOWN` icons instead
  of missing font glyphs; `settings-shortcuts-*` recaptured with no tofu.
- Fullscreen cover scale removes the 1.0 lower clamp:
  `fullscreen_scale_ref` gives 461 px at 1440×900 and 328 px at 1024×700
  (reference about 325 px; measured threshold box 317 px vs reference 318 px).
  Unit test `cover_scale_matches_reference_at_1440_and_1024`.
- Settings > Playback descriptions are shortened so rows fit without ellipsis;
  Settings > About lead copy describes the standalone native Rust desktop client
  (Spicetify support is legacy/secondary) and keeps `Version 0.1.2`.
- Library "All" pill was verified text-only in source and in the recaptured
  1440/1024 dark and 1440 light shots, matching the reference tab; no icon was
  present in the stale audit surface.

## Final commands (from app/)

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p spline-app
bash scripts/screenshots.sh docs/screenshots ./target/release/spline
```

Results: fmt/clippy clean; workspace tests 146 passed at strand s11, 0 failed
(current v0.5.0 suite: 323 passed; see the v0.5.0 hotfix addendum); release
build ok; strand s11 screenshot run 114 ok, 0 ERR, 116 PNGs in
`docs/screenshots/` (2 harness shots kept; current v0.5.0 set: 165 script
scenes, 167 PNGs). Recaptured GPU shots: `home-ribbons-1440-dark`,
`home-ribbons-1440-light`, `home-ribbons-1024-dark`, `fullscreen-veil-1440-dark`,
`fullscreen-veil-1024-dark`; recaptured `fullscreen-1024-dark`,
`settings-shortcuts-*`, `settings-playback-*`, `settings-about-*`.


# Strand s17 addendum — UI feature parity (internal API, side panels, settings)

Date: 2026-12-24. Scope: `app/crates/spline-app/**`, UI docs, screenshots
script. No commit or push. Version stays 0.1.2.

## Outcome

- New surfaces: Browse rail entry + category grid + category page with
  shelves/Load more; radio playlist flow; playlist Recommended shelf; artist
  Fans also like shelf + Start radio; Credits dialog; Users search opening
  public user profiles with Follow/Unfollow; Settings Account account card,
  masked Advanced account sp_dc cookie field with status pill and followed
  users list; Friend Activity drawer tab with 60 s polling and hide/show
  controls; Now Playing side panel (About the artist, Credits, Next in queue,
  On tour, Merch, related videos/extras) with drawer motion; real Blend
  create/join/leave dialog; Storage and offline card (cache info, Clear cache
  confirm, Keep Liked Songs cached, offline badge); Fade in/out slider 0-12 s;
  Autoplay toggle wired to `AudioSettings.autoplay`.
- `WorkerBackend` now proxies the s16 Backend methods (cookie, browse, radio,
  recommendations, related, credits, profiles/user search/follow, Now Playing
  panel, friend activity/hide, account info, Blend, autoplay context, cache,
  prefetch, offline, search_web_tracks) and queue mutations, with in-memory
  caches and stale invalidation.
- Side panel clips its scrolled content under the header; collection/artist/
  browse/user scroll maxima were corrected for scroll offset.

## New screenshots (156 script shots; 158 PNGs with 2 harness shots)

Dark 1440x900: `browse-1440-dark`, `browse-page-1440-dark`,
`radio-1440-dark`, `playlist-recommended-1440-dark`,
`artist-related-1440-dark`, `dialog-credits-1440-dark`,
`search-users-1440-dark`, `user-profile-1440-dark`,
`settings-account-advanced-1440-dark`, `friends-1440-dark`,
`nowplaying-1440-dark`, `nowplaying-scroll-1440-dark`,
`dialog-blend-1440-dark`, `dialog-blend-joined-1440-dark`,
`settings-playback-crossfade-1440-dark`, `settings-storage-1440-dark`.

Light 1440x900: `browse-1440-light`, `browse-page-1440-light`,
`radio-1440-light`, `playlist-recommended-1440-light`,
`artist-related-1440-light`, `dialog-credits-1440-light`,
`search-users-1440-light`, `user-profile-1440-light`,
`settings-account-advanced-1440-light`, `friends-1440-light`,
`nowplaying-1440-light`, `dialog-blend-1440-light`,
`settings-playback-crossfade-1440-light`, `settings-storage-1440-light`.

Dark 1024x700: `browse-1024-dark`, `browse-page-1024-dark`,
`playlist-recommended-1024-dark`, `artist-related-1024-dark`,
`dialog-credits-1024-dark`, `search-users-1024-dark`,
`user-profile-1024-dark`, `settings-account-advanced-1024-dark`,
`friends-1024-dark`, `nowplaying-1024-dark`, `dialog-blend-1024-dark`,
`settings-playback-crossfade-1024-dark`, `settings-storage-1024-dark`.

## Tests and checks

- App unit tests 37 passed (new: scene/route parsing for Browse/User/side
  overlays, follow-match helper, friend relative timestamps, byte formatting,
  browse hex color parsing).
- `cargo fmt --check` (spline-app formatted), `cargo clippy -p spline-app
  --all-targets -- -D warnings` clean, `cargo test -p spline-app` clean,
  `cargo build --release -p spline-app`, screenshot script 156 scenes, 0 ERR (158 PNGs with 2 harness shots).

## Honest limits (s17)

- `sp_dc` web cookie is optional and unlocks Friend Activity, follow/unfollow
  and followed users, Blend, and account plan details. These user-token paths
  are implemented and local-tested in core but untested against production
  without a real cookie. Spline never shows or logs the cookie and clears it
  on sign-out.
- Internal web-player calls (Browse, radio, recommendations, related artists,
  credits, profiles, Now Playing panel) use Spotify's unofficial web-player
  persisted queries; a blocked network or rotated query hash shows an inline
  error with Retry.
- Jam is not implemented. Private session has no toggle (documented row only;
  backend returns unsupported).
- Offline streaming/downloads are not available. The encrypted cache speeds
  replay and can be prefetched for Liked Songs, but playback still needs
  network audio keys; local files remain the only offline-playable content.
- Fade in/out is a fade-through-silence envelope, not overlapping crossfade.
- Queue clear/remove/reorder/undo call the backend and surface errors; mock
  works, real behavior depends on the engine's queue mirror and `set_queue`.
- Friend Activity polls every 60 s and on window focus; it is memory-only and
  never written to disk.

# Strand s10 release-prep addendum — v0.2.0

Date: 2026-12-24. Version bumped from 0.1.2 to 0.2.0 in `Cargo.toml` and
`Cargo.lock`. Release binary rebuilt; `scripts/screenshots.sh` ran 156 scenes
with 0 ERR and kept 2 harness PNGs (158 PNGs in `docs/screenshots/`). Recaptured
`settings-about-1440-dark.png` shows `Version 0.2.0`.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(205 tests passed, 0 failed), `cargo build --release -p spline-app`, and
`bash scripts/screenshots.sh docs/screenshots ./target/release/spline`
(156 ok, 0 ERR, 158 PNGs).

Docs and site: root `README.md`, `app/README.md`, and `site/INSTALL.md`
describe the v0.2.0 feature set and limits (internal web-player endpoints,
optional sp_dc cookie, fade-through-silence, encrypted cache, queue edits).
`site/index.html` uses direct same-origin downloads from `site/download/`
(`spline-macos-universal.tar.gz`, `spline-windows-x64.zip`,
`spline-linux-x64.tar.gz`, plus `SHA256SUMS`) with JS OS selection; GitHub
links are secondary Release notes only. Site shots refreshed to 20 selected
v0.2.0 screenshots and `provenance.json` updated. No commit or push.

# Strand s10 hotfix addendum — v0.2.1

Date: 2026-12-24. Version bumped 0.2.0 -> 0.2.1 in `Cargo.toml`/`Cargo.lock`
for the s19 real-backend worker prefetch-starvation fix (screens load while a
slow API responds). Release binary rebuilt.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(205 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS, and
`bash scripts/screenshots.sh docs/screenshots ./target/release/spline`
(156 ok, 0 ERR, 158 PNGs; About shows Version 0.2.1).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.1 / 205 tests / loading hotfix note. 13 of 20 site shots whose
bytes changed were refreshed (7 unchanged); `provenance.json` updated to
v0.2.1. Download file names are unchanged; the existing `site/download/`
binaries and `SHA256SUMS` were not modified. The v0.2.0 size/SHA-256 labels are
marked stale placeholders to refresh after the v0.2.1 CI artifacts are
attached. No Worker deploy, no commit or push.

# Strand s20 hotfix addendum — v0.2.2

Date: 2026-12-24. Version bumped 0.2.1 -> 0.2.2 in `Cargo.toml`/`Cargo.lock`
for the s20 rate-limit and blank-loading fix (shared fail-fast
`RateLimitGate` for Web and internal clients, `Retry-After` error caching and
`retry_failed`, route-scoped lazy startup fetches, loading skeletons, fast
rate-limit error with Try again). Release binary rebuilt.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(212 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS (home
warmup max 103.50 ms, library warmup max 76.91 ms, 0 settled frames over
100 ms), `scripts/rate-limit-check.sh` PASS (1 request, settled max 40.51 ms,
0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (156 ok, 0 ERR, 158 PNGs; About shows
Version 0.2.2).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.2 / 212 tests / rate-limit hotfix note. 19 of 20 site shots
whose bytes changed were refreshed (1 unchanged); `provenance.json` updated to
v0.2.2. Download file names are unchanged; the existing `site/download/`
binaries and `SHA256SUMS` were not modified. The v0.2.1 size/SHA-256 labels are
marked stale placeholders to refresh after the v0.2.2 CI artifacts are
attached. No Worker deploy, no commit or push.

# Strand s21 hotfix addendum — v0.2.3

Date: 2026-12-24. Version bumped 0.2.2 -> 0.2.3 in `Cargo.toml`/`Cargo.lock`
for the s21 permanent 429 loop fix: sticky `RateLimitGate` hold with a
manual-only probe after the countdown reaches 0 s, exponential backoff 60 s to
900 s with margin and jitter, all network paths gated (Web API, internal,
OAuth, lyrics), sticky worker error cache, and lower idle polling (1 s only
while playing, 10 s idle; queue 20 s only while queue/Now Playing visible).
Release binary rebuilt.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(218 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS (home
warmup max 101.89 ms, library warmup max 79.99 ms, settled max 47.70 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS (persistent
429 `Retry-After: 59` for 71 s: 1 request, hold sticky at 0 s, no retry storm
or secondary requests, settled max 51.71 ms, 0 over 100 ms), and
`bash scripts/screenshots.sh docs/screenshots ./target/release/spline`
(156 ok, 0 ERR, 158 PNGs; About shows Version 0.2.3).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.3 / 218 tests / permanent-429-loop hotfix note. 14 of 20 site
shots whose bytes changed were refreshed (6 unchanged); `provenance.json`
updated to v0.2.3. Download file names are unchanged; the existing
`site/download/` binaries and `SHA256SUMS` were not modified. The v0.2.2
size/SHA-256 labels are marked stale placeholders to refresh after the v0.2.3
CI artifacts are attached. No Worker deploy, no commit or push.

# Strand s22 hotfix addendum — v0.2.4

Date: 2026-12-25. Version bumped 0.2.3 -> 0.2.4 in `Cargo.toml`/`Cargo.lock`
for the permanent 429 root cause: Spotify blocks the old desktop client ID
`65b708073fc0480ea92a077233ca87bd` on `api.spotify.com`. Web API OAuth now
uses the NCSPOT client ID `d420a117a32841c2b3474932e49fb54b` with redirect
`http://127.0.0.1:8989/ncspot_login` and scopes without `user-personalized`.
Playback keeps `65b708...` with `/login` and separate token keys
(`spotify.web.token` and `spotify.oauth.token`); old tokens migrate to
playback, fresh installs run a sequential combined login, and cancel/logout
clears both. Release binary rebuilt.

Required wording: "v0.2.4 requires re-login because the old client ID is
blocked by Spotify. Your playback sign-in is kept; sign in once to reconnect
Web API."

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(231 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS (home
warmup max 155.76 ms, library warmup max 95.29 ms, settled max 48.43 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS (persistent
429 `Retry-After: 59` for 71 s: 1 request, hold sticky at 0 s, settled max
67.24 ms, 0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (156 ok, 0 ERR, 158 PNGs; About shows
Version 0.2.4).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.4 / 231 tests, with the prominent re-login note, the blocked
client ID cause, and the split Web API `/ncspot_login` + playback `/login`
redirect URIs (custom client ID overrides documented). 14 of 20 site shots
whose bytes changed were refreshed (6 unchanged); `provenance.json` updated to
v0.2.4. Download file names are unchanged; the existing `site/download/`
binaries and `SHA256SUMS` were not modified. The v0.2.3 size/SHA-256 labels
are marked stale placeholders to refresh after the v0.2.4 CI artifacts are
attached. No Worker deploy, no commit or push.

# Strand s22 follow-up hotfix addendum — v0.2.5

Date: 2026-12-25. Version bumped 0.2.4 -> 0.2.5 in `Cargo.toml`/`Cargo.lock`
for the macOS OAuth callback race: an accepted socket could inherit
nonblocking mode, and a single read could miss a partial or delayed browser
callback request. The callback listener now makes the stream blocking and
reads headers in a loop (5 s timeout, 16 KiB cap). A bind/config error now
clears stale pending login state before the flow starts, and flaky callback
and login tests are fixed (ephemeral ports, synchronous request writes,
callback waiting helpers). The v0.2.4 re-login requirement stays prominent.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(233 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS (home
warmup max 166.28 ms, library warmup max 86.34 ms, settled max 45.75 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS (persistent
429 `Retry-After: 59` for 71 s: 1 request, hold sticky at 0 s, settled max
65.06 ms, 0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (156 ok, 0 ERR, 158 PNGs; About shows
Version 0.2.5).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.5 / 233 tests, with the v0.2.4 re-login note kept prominent
and the short v0.2.5 callback-race, bind-error, and flaky-test note added.
14 of 20 site shots whose bytes changed were refreshed (6 unchanged);
`provenance.json` updated to v0.2.5. Download file names are unchanged; the
existing `site/download/` binaries and `SHA256SUMS` were not modified. The
v0.2.4 size/SHA-256 labels are marked stale placeholders to refresh after the
v0.2.5 CI artifacts are attached. No Worker deploy, no commit or push.

# Strand s23 hotfix addendum — v0.2.6

Date: 2026-12-25. Version bumped 0.2.5 -> 0.2.6 in `Cargo.toml`/`Cargo.lock`
for three user bug fixes: (1) the search overlay uses a translucent blurred
shell backdrop with a sharp rail and opaque bar/island only (no dead opaque
background); (2) remote HTTP/HTTPS covers load asynchronously through four
workers with redirects, user agent, 8 MiB cap, PNG/JPEG/WebP decode, 512 px
resize, memory + bounded 128-file/32 MiB disk cache, raster data URI decode,
and a placeholder on failure; (3) `WirePlaylist` keeps `tracks` and `items`
separate so pages with both keys parse. Release binary rebuilt.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(242 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS (home
warmup max 172.68 ms, library warmup max 78.65 ms, settled max 61.72 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS (persistent
429 `Retry-After: 59` for 71 s: 1 request, hold sticky at 0 s, settled max
57.33 ms, 0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (156 ok, 0 ERR, 158 PNGs; About shows
Version 0.2.6; search backdrop visually checked).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.6 / 242 tests, with the v0.2.4 re-login note kept prominent and
the v0.2.6 search/cover/playlist note added. Honest limit recorded: live
Spotify image CDN fetch is untested in the sandbox (local HTTP server tests
prove the fetch path); a failed cover stays a placeholder until restart.
14 of 20 site shots whose bytes changed were refreshed (6 unchanged);
`provenance.json` updated to v0.2.6. Download file names are unchanged; the
existing `site/download/` binaries and `SHA256SUMS` were not modified. The
v0.2.6 size/SHA-256 labels are marked stale placeholders to refresh after the
v0.2.7 CI artifacts are attached. No Worker deploy, no commit or push.

# Strand s26+s27+s28 hotfix addendum — v0.2.8

Date: 2026-12-25. Version bumped 0.2.7 -> 0.2.8 in `Cargo.toml`/`Cargo.lock`.
s26 added `audio_output.rs` + `SplineSink` (one safe rodio/cpal default-config
output stream, no preflight or `supported_output_configs` scan) to fix macOS
playback crashes, and made search native-style: every non-user filter uses
user-token `searchDesktop` when an sp_dc user token exists, else Web API
`/search` with user OAuth, never anonymous `searchDesktop`; 60 s cache, 429
keeps the gate armed with no fallback, 30 s cookie cooldown, full section
mapping. s27 fixed search error/no-results layout (Try again fits the island),
opaque loading states, centered single-line inputs, wheel axis routing, and
settings/overlay blurred dimmed backdrops. s28 packages macOS as `Spline.app`
inside `spline-universal-apple-darwin.tar.gz` (no Terminal window; see
`.github/workflows/release.yml`). Release binary rebuilt.

Honest limits: live macOS audio/CoreAudio playback, `Spline.app` Finder
launch/Gatekeeper, and real sp_dc user-token search/429 behavior are untested
in this sandbox. An in-flight search request cannot be cancelled.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(264 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS (home
warmup max 178.75 ms, library warmup max 94.42 ms, settled max 50.15 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS (persistent
429 `Retry-After: 59` for 71 s: 1 request, hold sticky at 0 s, settled max
42.65 ms, 0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (156 ok, 0 ERR, 158 PNGs; About shows
Version 0.2.8; search-error, library-loading, library search centering, and
settings blur visually checked).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.8 / 264 tests, with the v0.2.4 re-login note kept prominent
and the v0.2.8 safe-sink/search/UI/`Spline.app` notes plus honest limits
added. 14 of 20 site shots whose bytes changed were refreshed (6 unchanged);
`provenance.json` updated to v0.2.8. Download file names are unchanged;
`site/download/` binaries and `SHA256SUMS` were not modified. The v0.2.7
size/SHA-256 labels are marked stale placeholders to refresh after the v0.2.8
CI artifacts are attached; the macOS tar now contains `Spline.app`. No Worker
deploy, no commit or push.

# Strand s24+s25 hotfix addendum — v0.2.7

Date: 2026-12-25. Version bumped 0.2.6 -> 0.2.7 in `Cargo.toml`/`Cargo.lock`
for s24+s25 user bug fixes: `play_uri` plays directly through the local
librespot engine (no Web API device transfer, so no “Device not found”), local
controls dispatch engine commands, and engine startup/shutdown is ordered,
panic-safe, and has an audio-output preflight with `FailingSink`; library wire
fields tolerate JSON null and skip bad playlist/track/album items; search is
centered/autofocused with 160 ms debounce, visible previous results, and a
latest-wins worker queue (track search via internal `searchDesktop`, 60 s
cache, `SPLINE_INTERNAL_SEARCH` override); the left rail loads playlists on
every route from cached/partial library data with wheel+inertia scroll and
placeholder covers. Release binary rebuilt.

Honest limits: real macOS/CoreAudio playback, real Connect registration, real
Spotify search latency/runtime parse shapes are live-untested; an in-flight
search request cannot be cancelled.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(253 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS (home
warmup max 169.86 ms, library warmup max 91.00 ms, settled max 51.54 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS (persistent
429 `Retry-After: 59` for 71 s: 1 request, hold sticky at 0 s, settled max
53.68 ms, 0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (156 ok, 0 ERR, 158 PNGs; About shows
Version 0.2.7; search and library-error rail visually checked).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.7 / 253 tests, with the v0.2.4 re-login note kept prominent
and the v0.2.7 playback/parse/search/rail note plus honest limits added.
19 of 20 site shots whose bytes changed were refreshed (1 unchanged);
`provenance.json` updated to v0.2.7. Download file names are unchanged; the
existing `site/download/` binaries and `SHA256SUMS` were not modified. The
v0.2.6 size/SHA-256 labels are marked stale placeholders to refresh after the
v0.2.7 CI artifacts are attached. No Worker deploy, no commit or push.


# Strand s29+s30 hotfix addendum — v0.2.9

Date: 2026-12-26. Version bumped 0.2.8 -> 0.2.9 in `Cargo.toml`/`Cargo.lock`.
s30 core play: `RealBackend::play_uri` loads contexts through librespot Spirc
context URI (`from_context_uri` + `PlayingTrack::Uri`) for
playlist/album/artist/show/audiobook and track+context without fetching full
track lists first; engine readiness waits for Spirc new/spawn/activate with
error propagation; failed startup/connect/token errors are surfaced;
`Backend::warm_playback` prewarms the engine; optimistic player state,
`playback_error`/`offline_state` reasons, Spirc task exit monitoring, timing
and event logs are added; liked songs still resolve tracks and queue seeding
uses the context snapshot. s29 UI: macOS `notify-rust` `set_application` runs
once at native init with a `__CFBundleIdentifier` fallback
(`com.apple.Terminal`), fixing the use_default / Choose Application picker;
notifications fire only for real playing-track changes with dedupe; immediate
Connecting/Buffering spinner appears in the player bar, fullscreen,
miniplayer, and hover play buttons; worker play sets loading and surfaces
real playback errors once via toast. Release binary rebuilt.

Honest limits: live macOS playback/CoreAudio, real Connect registration, and
the macOS notification permission picker are untested in this sandbox.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(275 tests passed, 0 failed), `cargo build --release -p spline-app`,
`cargo fmt --all -- --check`, `scripts/slow-server-check.sh` PASS (home
warmup max 164.33 ms, library warmup max 98.62 ms, settled max 41.70 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS (persistent
429 `Retry-After: 59` for 71 s: 1 request, hold sticky at 0 s, settled max
41.21 ms, 0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (160 ok, 0 ERR, 162 PNGs with 4 new play-loading
scenes; About shows Version 0.2.9).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`
updated to 0.2.9 / 275 tests / 162 screenshots, with the v0.2.4 re-login note
kept prominent and the v0.2.9 notification/context-play/Connecting notes plus
honest limits added. 13 of 20 site shots whose bytes changed were refreshed
(7 unchanged); `provenance.json` updated to v0.2.9 (20 selected of 162 PNGs).
Download file names are unchanged; `site/download/` binaries and
`SHA256SUMS` were not modified. The v0.2.8 size/SHA-256 labels are marked
stale placeholders to refresh after the v0.2.9 CI artifacts are attached; the
macOS tar contains `Spline.app`. No Worker deploy, no commit or push.


# Strand s31+s32 hotfix addendum — v0.3.0

Date: 2026-12-26. Version bumped 0.2.9 -> 0.3.0 in `Cargo.toml`/`Cargo.lock`.
s31 core: global tracing subscriber (stderr info, `SPLINE_LOG=debug`) with a
bridge for librespot log records and librespot WARN/ERROR captured into engine
status; `PlayerEvent::Unavailable` shows the real librespot load error
instead of generic text; a failed Spirc `from_context_uri` load gets one retry
with resolved tracks via `PlayQueue` (playlist/album/artist/show/audiobook/
liked, single-track fallback) and a 6 s context timeout fallback;
loading/buffering clears on unavailable/stopped/end/session disconnect;
`clear_error` runs before loads; explicit streaming client ID; sink parity
verified by code comparison with the fork `RodioSink`. s32 app: persistent
log file (`~/Library/Logs/Spline/spline.log` macOS,
`~/.local/state/Spline/spline.log` Linux, `%LOCALAPPDATA%\Spline\logs\spline.log`
Windows, 2 MB rotation, mirrors stderr; tracing installed before core);
Settings > Diagnostics tab with log path, Copy log path/Recent log, Open log
folder, and playback status; 12 s real-error toast with Copy error; persistent
error strip above the player bar with Retry/Copy error/dismiss; Connecting/
Buffering elapsed seconds; app `eprintln!` replaced with tracing. Known gap:
many core `eprintln!` lines stay on stderr only and do not go to the log
file. Root cause of the user's `Unavailable` is not yet confirmed live
(hypothesis: librespot track loader failure — metadata/CDN/audio key/decoder —
or the Spirc context path versus a reference Web API play).

Honest limits: live macOS playback/CoreAudio, real Connect registration, and
the macOS notification picker are untested in this sandbox; the root cause of
the macOS `Unavailable` failure is unconfirmed.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(293 tests passed, 0 failed; core 217, app 76), `cargo build --release -p
spline-app`, `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `scripts/slow-server-check.sh` PASS (home
warmup max 202.12 ms, library warmup max 81.65 ms, settled max 54.45 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS (persistent
429 `Retry-After: 59` for 71 s: 1 request, hold sticky at 0 s, settled max
45.29 ms, 0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (165 ok, 0 ERR, 167 PNGs with 5 new Diagnostics and
home playback-error scenes; About shows Version 0.3.0).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`,
`app/docs/PARITY.md` updated to 0.3.0 / 293 tests / 167 screenshots, with the
v0.2.4 re-login note kept prominent and the v0.3.0 logging/Diagnostics,
real-error toast + error strip, elapsed Connecting seconds, context-load retry
and tracing notes plus honest limits added. 14 of 20 site shots whose bytes
changed were refreshed (6 unchanged); `provenance.json` updated to v0.3.0
(20 selected of 167 PNGs). Download file names are unchanged;
`site/download/` binaries and `SHA256SUMS` were not modified. The v0.2.9
size/SHA-256 labels are marked stale placeholders to refresh after the v0.3.0
CI artifacts are attached; the macOS tar contains `Spline.app`. No Worker
deploy, no commit or push.


# Strand s33+s34+s35 hotfix addendum — v0.4.0

Date: 2026-12-26. Version bumped 0.3.0 -> 0.4.0 in `Cargo.toml`/`Cargo.lock`.
s33/s35 core: internal-first routing for profile, home, library (liked tracks,
playlists, albums, artists), playlist details, track details, and search
(`searchDesktop` whenever internal access exists). Internal OAuth bearer
fallback is wired from OAuth login; the sp_dc web cookie remains the
first-party web token. Per-host rate-limit gates (api.spotify.com, internal,
accounts, lyrics) keep a Web API 429 from blocking internal calls. HTTP request
logging shows host/status, always warns on 429, is verbose with
`SPLINE_LOG=debug`, and reports requests/sec. GET response cache has TTL,
single-flight coalescing, and mutation invalidation. Global concurrency cap is
3 with 15 ms spacing. Playback stays context-only through Spirc with zero Web
API calls at play start; a 429 during playback defers and keeps the real
librespot error. `Retry-After` <=1 s auto-retries. A `web_cookie_hint` auth
event fires when no cookie is present. s34 app: live countdown "Spotify rate
limit — retry in Ns", one auto retry when the hold ends, Retry now disabled
until 0, no request spam during hold; `web_cookie_hint` shows a one-time toast
with Open settings and an Advanced account notice with sp_dc paste steps;
Diagnostics rows show Web API token, internal API status, rate limit
remaining, and last error source/host.

Known limits: live internal endpoint shapes and whether Spotify accepts the
OAuth streaming bearer on internal endpoints are untested in the sandbox (if
rejected, a one-time sp_dc cookie paste in Settings > Account > Advanced
account is needed, as told in the hint); mutations (save/unsave, playlist
edit/create) and remote Connect player state/commands still use Web API;
album/artist/show/episode/audiobook details still use Web API; holds longer
than 1 s still fast-fail for non-playback reads per existing tests. Live macOS
playback/CoreAudio, real Connect registration, and the macOS notification
picker remain untested; the macOS `Unavailable` root cause is unconfirmed;
core `eprintln!` lines stay on stderr only.

Checks (from `app/`): `cargo check --workspace`, `cargo test --workspace`
(302 tests passed, 0 failed; core 223, app 79), `cargo build --release -p
spline-app`, `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings` on default 1.98 and stable 1.100 (a new test
assertion `assert!(!WEB_COOKIE_HINT_TITLE.is_empty())` was changed to
`assert_ne!` for stable clippy's `assert_is_empty` lint; test-only),
`scripts/slow-server-check.sh` PASS (home
warmup max 177.90 ms, library warmup max 92.67 ms, settled max 59.69 ms,
0 settled frames over 100 ms), `scripts/rate-limit-check.sh` PASS after its
stale no-auto-retry assertion was updated for v0.4.0 (2 requests over 71 s:
1 initial + 1 auto retry when the countdown ended; hold re-armed; no secondary
requests; settled max 44.78 ms, 0 over 100 ms), and `bash
scripts/screenshots.sh docs/screenshots ./target/release/spline` (165 ok,
0 ERR, 167 PNGs; same scene set, About shows Version 0.4.0; Diagnostics and
Advanced account scenes updated).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`,
`app/docs/PARITY.md` updated to 0.4.0 / 302 tests / 167 screenshots, with the
v0.2.4 re-login note kept prominent and v0.4.0 internal-first routing,
per-host gates, caching/coalescing/limiter, countdown auto-retry, one-time
sp_dc hint, and Diagnostics notes plus honest limits added. 14 of 20 site
shots whose bytes changed were refreshed (6 unchanged); `provenance.json`
updated to v0.4.0 (20 selected of 167 PNGs). Download file names are unchanged;
`site/download/` binaries and `SHA256SUMS` were not modified. The v0.3.0
size/SHA-256 labels are marked stale placeholders to refresh after the v0.4.0
CI artifacts are attached; the macOS tar contains `Spline.app`. No Worker
deploy, no commit or push.


# Strand s36-s42 hotfix addendum — v0.5.0

Date: 2026-12-27. Version bumped 0.4.0 -> 0.5.0 in `Cargo.toml`/`Cargo.lock`.
Independent audits s38/s41/s43 completed with final verdict SHIP.

- All normal operation uses internal Spotify endpoints like the official
  client: librespot session login5 Bearer plus real keymaster client-token
  (automatic after login/prewarm; session-first auth, sp_dc cookie only as
  fallback) via spclient + pathfinder/GraphQL. Public `api.spotify.com/v1` is
  unreachable in production (`RealBackend` `internal_only=true`; all
  `self.api` call sites guarded; radio/autoplay internal).
- Library, home, search, details, records, playlists, likes, mutations,
  recents, devices, and transfer are internal; liked songs serve stale cache or
  defer retry on 429; playback never shows or is blocked by rate-limit text.
  Per-host rate-limit gates (open, api-partner, spclient, guc-spclient buddy,
  clienttoken, image-upload, auth, lyrics) are visible to the UI with a
  combined countdown and `retry_failed` recovery; engine token refresh runs in
  the background with a generation guard; metadata fallbacks are non-blocking.
  Endpoints updated to bundle-current queries (`libraryV3`,
  `fetchLibraryTracks`, `getAudiobooksMetadata`) with pagination.
- App removed the automatic sp_dc paste prompt; the sp_dc notice is optional
  fallback; Diagnostics shows "Playback session (automatic)" plus separate
  sp_dc cookie status; playback errors never show rate-limit text (sanitized);
  the worker uses combined backend rate-limit state.
- `scripts/slow-server-check.sh` and `scripts/rate-limit-check.sh` stub internal
  endpoints, assert zero public Web API calls, and check smooth frames.

Honest limits: live Spotify response shapes for internal endpoints and
persisted query hashes are untested in this sandbox (new fixtures are synthetic
and handcrafted); the scripts do not exercise the librespot bridge path; login
still uses Spotify OAuth (`accounts.spotify.com`) to get the streaming
credential (not `api.spotify.com`); real macOS playback/Connect is still
untested; one sign-in after v0.2.4 is still required if not done; some core
`eprintln!` lines stay on stderr only.

Checks (from `app/`): `cargo fmt --all -- --check`, `cargo clippy --workspace
--all-targets -- -D warnings` on default 1.98 and stable 1.100,
`cargo test --workspace` (323 tests passed, 0 failed; core 242, app 81),
`cargo build --release -p spline-app`, `scripts/slow-server-check.sh` PASS
(home warmup max 180.11 ms, library warmup max 86.81 ms, settled max 50.69 ms,
0 settled frames over 100 ms, zero public Web API calls),
`scripts/rate-limit-check.sh` PASS (internal 429 `Retry-After: 59`: 1 initial
plus 1 auto retry after countdown, pathfinder profile requests 2, hold
re-armed, no secondary requests, zero public Web API calls, settled max
45.32 ms, 0 over 100 ms), and `bash scripts/screenshots.sh docs/screenshots
./target/release/spline` (165 ok, 0 ERR, 167 PNGs; same scene set, About shows
Version 0.5.0; Diagnostics and Advanced account scenes inspected).

Site prep: `site/index.html`, `site/INSTALL.md`, `README.md`, `app/README.md`,
`app/docs/PARITY.md` updated to 0.5.0 / 323 tests / 167 screenshots, with the
v0.2.4 re-login note and v0.3.0 log/Diagnostics notes kept prominent, and
v0.5.0 internal-only/session-auth/optional-fallback/Diagnostics notes plus
honest limits added. 14 of 20 site shots whose bytes changed were refreshed
(6 unchanged); `provenance.json` updated to v0.5.0 (20 selected of 167 PNGs).
Download file names are unchanged; `site/download/` binaries and
`SHA256SUMS` were not modified. The v0.4.0 size/SHA-256 labels are marked
stale placeholders to refresh after the v0.5.0 CI artifacts are attached; the
macOS tar contains `Spline.app`. No Worker deploy, no commit or push.
