# Spline parity audit — independent scorecard (strand s6)

Audit date: 2026-12-24. Repository: `/home/openchamber/workspaces/OpenChamber Workspaces/spline`.
Scope: objective feature parity with Spotify desktop (Part 1) and visual parity with the Splice Spicetify reference in `/home/openchamber/workspaces/OpenChamber Workspaces/spicetify-liner` (Part 2).
Read-only for app code. This audit changed only this file; captures went to `/tmp/opencode/ref-shots/`.

## Answer first

**Part 1 (features).** The app covers the core music surface (OAuth sign-in/out with refresh, home feed, 6-filter search, library playlists/albums/artists/likes, playlist CRUD minus cover/visibility, playlists reorder, album pages with discs, artist pages, like, queue view, playback controls, Connect transfer, integrated streaming, lyrics with 4 providers, fullscreen, settings, profile, share, in-window shortcuts). It has **13 P0 items** (85-row matrix in §1.1; includes 8 reference-player-only rows): four live Web API contract breaks (removed `top-tracks`, removed `POST /users/{id}/playlists`, search `limit` 50/default 30 above the new max of 10, profile `product`/`followers` fields removed), the "Add to queue" action inserting at the front like "Play next", missing search paging/load-more, no podcasts/shows/episodes or audiobooks, no queue reorder/save on the real queue path (Web API limit), no real Library/Appearance behaviour for several settings, and the missing DSP/offline/social categories. Counts are in §1.2.

**Part 2 (visual).** 129 reference screenshots were captured from the harness at 1440x900 and 1024x700 in dark and light, plus metrics JSON. The app screenshot set in `app/docs/screenshots/` (66 PNGs, **captured 01:32–01:33**) is **stale**: app sources were modified **01:44–01:53** during this audit (and sibling strand s5 is still working), so every screenshot finding is subject to re-capture. Against the evidence available: **49 mismatch rows — 12 blockers (10 measured, 1 GPU-unverified, 1 screenshot-stale), 27 major, 9 minor, 1 not captured** — are listed in §2.3. The largest are the wrong light-theme surface/elevated tokens, missing cover-tinted hero backdrops on playlist/album/liked, the non-matching track-list structure (header row + number/album/date columns + hearts), queue header/current-row mismatch, fullscreen cover scale (534–544 vs 461 px) and lyrics typography/word-fill, and the settings modal missing its "Settings" content header and resizing rules.

## Evidence and timestamps (read this before using the numbers)

- App screenshots: `app/docs/screenshots/*.png`, 66 files, mtime **2026-12-24 01:32–01:33**.
- App sources: mtime **01:44–01:53** (`home.rs` 01:44, `library.rs`/`search.rs`/`queue.rs`/`fullscreen.rs` 01:48, `collection.rs`/`overlays.rs` 01:51, `app.rs`/`auth.rs`/`ui.rs` 01:53). Treat code as newer than screenshots.
- App screenshot script always sets `SPLINE_DISABLE_EFFECTS=1` (`app/scripts/screenshots.sh`), so the wgpu ribbon and CoverVeil shader output is **not** in any app screenshot; the painter fallback is. No conclusion about shader fidelity can be drawn from the PNGs.
- Reference: Vite harness at `http://127.0.0.1:4173` (dev mode, fake adapters), driven with Chromium 156 headless via CDP at 1440x900 and 1024x700. Captures: `/tmp/opencode/ref-shots/` (129 harness PNGs + 4 copied `site-*.jpg` from `spicetify-liner/site/assets/shots/{home,home-light,lyrics,playlist}.jpg`). Metrics: `/tmp/opencode/ref-metrics*.json`. Fake-adapter data differs from Spline mock fixtures, so copy/data differences are separated from geometry/colour/type findings.
- Source of truth for visual numbers: `spicetify-liner/src/ui/tokens.css` + live DOM measurement (not the docs, which lag in places, e.g. queue header actions exist in the harness but not in INVENTORY prose).

---

# Part 1 — Spotify desktop feature parity matrix

Status vocabulary (only the four requested values; partial implementations are marked **Implemented*** and the gap is in the last column):

- **Implemented** — backend + reachable UI exist; cited.
- **Backend-only** — backend code exists, no reachable UI.
- **Missing** — no code/UI.
- **Not-possible-via-Spotify-API** — cannot be built on the public Web API for the stated technical reason.

Official desktop source keys: S1 Sort/filter, S2 Offline, S3 Lyrics, S4 Shortcuts, S5 Now Playing view, S6 Transitions, S7 Equalizer, S8 Local files, S9 Friend Activity, S10 Jam, S11 Listening Activity, S12 Audiobooks, S13 Podcasts/shows, S14 Miniplayer, S15 fullscreen-in-Now-Playing, S16 Feb-2026 Web API changelog, S17 Dec-2026 Web API changelog, S18 Add-to-queue, S19 Get queue, S20 Nov-2024 Web API restrictions. Reference player: R1 README, R2 config docs. Full source list at the end.

## 1.1 Matrix

| # | Feature | Spotify desktop (official) / reference Rust player | Status in our app | Evidence (file:line) | Gap / note |
|---|---|---|---|---|---|
| A1 | Sign in (OAuth 2.0 PKCE, loopback redirect, consent in browser) | Spotify owns sign-in; reference player: `authenticate` + PKCE loopback (R1) | Implemented | `crates/spline-app/src/auth.rs:191` paint gate, `:343` Connect Spotify, `:126` start_login; `crates/spline-core/src/spotify/auth.rs:383` login_interactive; `app.rs:3726` gate routing | LIVE-UNTESTED browser consent (BACKEND.md:202) |
| A2 | Sign out | Desktop menu / reference CLI | Implemented | `crates/spline-app/src/overlays.rs:1840`, `:2715` Sign out; `auth.rs:162` do_logout; `spotify/auth.rs:435` | Clears token, stops engine, logs event |
| A3 | Token refresh / 401 retry / 429 Retry-After | Required by all Spotify clients | Implemented | `spotify/auth.rs` refresh; `spotify/http.rs` shared `RateLimitGate` + 401/429; `spotify/internal.rs`; `spotify/lyrics.rs`; `start`/`tick` | 60 s before expiry; 429 is sticky at 0 s; manual Retry sends one probe; backoff 60 s doubling to 900 s + margin/jitter; short <=1 s retried once |
| A4 | Profile name/avatar | Profile menu, friends, share | Implemented | `overlays.rs:2378` paint_profile; `spotify/api.rs:649` GET /me | On live, `product`/`followers` are gone from `/me` since Feb 2026 (S16) |
| A5 | Account plan + followers display | Desktop shows plan/account page | Not-possible-via-Spotify-API | App reads `user.product`, `user.followers` (`spotify/api.rs:659-660`; `overlays.rs:1656-1755`) | Fields removed from `/me` in Feb 2026 (S16); shows Unknown/0 live |
| A6 | Private session / listening-activity privacy toggle | Desktop Settings > Social (S11) | Not-possible-via-Spotify-API | no code | no public endpoint for private session/audience |
| B1 | Home feed (mixes + shelves) | Desktop Home; reference player home page | Implemented* | `home.rs`; `spotify/api.rs:1232` home; `real.rs:936` | Real: mixes = first 3 owned playlists; shelves = recently played/saved albums/playlists. No Home filter chips (All/Music/Podcasts) |
| B2 | Home filter chips (All/Music/Podcasts) | Desktop Home (S13 context) | Missing | — | no filter state in `home.rs` |
| B3 | My Blend hero + settings | Not a Spotify feature; reference harness my-blend hero with source chips + Discovery segmented | Not-possible-via-Spotify-API | `overlays.rs:820` Blend dialog; `real.rs:941` start_blend returns `started:false` "Spotify has no public Blend API"; `app.rs:296` | Mock works; real shows message. Discovery segmented only in reference |
| B4 | Browse: new releases, categories/genres, featured | Desktop Browse; reference player BrowsePage | Not-possible-via-Spotify-API | no code | `GET /browse/new-releases`, `/browse/categories` removed Feb 2026, not restored Dec 2026 (S16, S17) |
| B5 | Radio / Spotify recommendations / autoplay | Desktop "Go to Radio", autoplay; reference player stations | Not-possible-via-Spotify-API | `state.rs:341` autoplay bool stored locally; `overlays.rs:1971` toggle not sent to backend | Recommendations + related endpoints closed to new apps (S20); autoplay toggle is cosmetic |
| B6 | Podcasts, shows, episodes (browse, save, play) | Desktop plays/saves podcasts; reference player has show/episode models | Missing | no podcast types in `models.rs`; no endpoints | API endpoints exist (`GET /shows/{id}`, `/shows/{id}/episodes`, saved shows/episodes, search types `show`, `episode` per S16/S17) |
| B7 | Audiobooks + chapters + speed/skip | Desktop audiobooks, 1x speed, ±15 s (S12) | Missing | no types/endpoints | API supports audiobooks/chapters (S16, S17) |
| C1 | Library: liked songs, playlists, albums, followed artists | Desktop Your Library; reference player BrowseUserPlaylists/Albums/FollowedArtists (R1) | Implemented | `library.rs`; `real.rs:434` fetch_library_state; `spotify/api.rs:719,765,789` | Uses `/me/tracks`, `/me/albums`, `/me/playlists`, `/me/following` |
| C2 | Followed users / friends | Desktop Friend Activity (S9) | Not-possible-via-Spotify-API | no code | `GET /users/{id}` and `/users/{id}/playlists` removed Feb 2026 (S16); no friend/follow-user API |
| C3 | Library filters (Podcasts, Audiobooks, Downloaded) | Desktop library filters (S1, S2) | Missing | `library.rs:9-17` 4 entries only (Liked/Local/Playlist/Album/Artist) | no podcast/audiobook/download data |
| C4 | Library search, sort, grid/list, pin | Desktop (S1) + reference LIB-02..06 | Implemented* | `library.rs:148-300, 368`; sort modes `state.rs:140` | Sort is 4 modes (Recents/Title/Creator/Duration); no custom order |
| C5 | Custom playlist order + playlist folders | Desktop-only feature (S1; folder = right-click > Create folder) | Missing | — | client-side only; can be stored locally |
| C6 | Create playlist | Desktop +; reference CreatePlaylistDialog | Implemented* | `overlays.rs:397` dialog; `spotify/api.rs:942` `POST /users/{me_id}/playlists` | **P0 live bug:** endpoint removed Feb 2026; must be `POST /me/playlists` (S16) |
| C7 | Edit playlist name + description | Desktop edit details | Implemented | `collection.rs:274-370` inline edit; `overlays.rs:510`; `api.rs:1010` PUT `/playlists/{id}` | Real endpoint still valid |
| C8 | Edit playlist cover image | Desktop hover cover > edit | Missing | `collection.rs:241-261` hover overlay only opens text edit | API has `PUT /playlists/{id}/images` (S16 API list) |
| C9 | Playlist public/private visibility toggle | Desktop edit details | Missing | `PlaylistPatch` has only name/description (`models.rs:362-367`) | API `PUT /playlists/{id}` accepts visibility; display-only now |
| C10 | Playlist add / remove / reorder tracks | Desktop drag/reorder + reference MovePlaylistItemUp/Down | Implemented | `api.rs:977` remove via `/items`; `api.rs:1010` reorder; `real.rs:860-873` | Reorder body `range_start`/`insert_before = to+1` |
| C11 | Delete owned playlist | Desktop delete playlist | Not-possible-via-Spotify-API | `app.rs:1481` DeletePlaylist → `playlist_unsave`; `real.rs:886` `DELETE /me/library` | Web API has no delete; only unfollow/remove from library |
| C12 | Import playlist by Spotify link | Reference ImportPlaylistDialog; desktop opens Spotify links | Missing | no dialog kind in `state.rs:452-481` | desktop auto-links; needs parser + `playlist_save` |
| C13 | Saved albums / follow artists | Desktop library | Implemented | `real.rs:798-834`; `api.rs` save via `PUT /me/library` | matches Dec 2026 endpoint |
| C14 | Liked Songs page | Desktop Liked Songs | Implemented | `collection.rs` Kind::Liked; `state.rs:13` Route::Liked; `real.rs:895` | synthetic `spotify:collection:tracks` |
| D1 | Album page, multi-disc albums | Desktop album; reference album page | Implemented | `collection.rs:31` discs; `spotify/api.rs:1032` album_details disc grouping; `real.rs:924` | app screenshot shows single-disc fixture only |
| D2 | Track like + explicit badge | Desktop | Implemented | `app.rs:838` menu; `set_liked` real `PUT/DELETE /me/library` | — |
| D3 | Track context menu (play, play next, add queue, like, add to playlist, go artist/album, share, copy, stats, remove from playlist) | Desktop track menu + reference menu (play, play next, add to queue, save, add to playlist, go artist/album, copy, share, stats, remove) | Implemented* | `app.rs:838-940`; context-menu builder | Missing credits/radio/Jam entries; remove only inside playlist route |
| D4 | Track credits | Desktop "Show credits" (S5 context) | Not-possible-via-Spotify-API | no code | no public credits endpoint; desktop uses internal GraphQL |
| D5 | Queue: view current + next | Desktop queue; reference queue page | Implemented | `queue.rs`; `real.rs:723` queue_state; `api.rs` GET `/me/player/queue` | Also shows "previous" as empty in real (`BACKEND.md:232`) |
| D6 | Queue: play next | Desktop + reference "Play next" | Implemented* | `app.rs:1036` "Play next" → `Action::AddQueue` → `app.rs:1443` `queue_add(..., "next")` | correct position (front) |
| D7 | Queue: add to queue | Desktop appends to end; reference has Play next + Add to queue separately | Implemented* | `app.rs:1075` "Add to queue" → `Action::AddQueue` → `app.rs:1443` `queue_add(..., "next")` | **bug:** appends at front; `AddQueueTracks` uses "end" (`app.rs:1589`) so playlist/album "Add to queue" is correct |
| D8 | Queue: remove / reorder / undo | Desktop (S? Play queue page); reference QueueDrawer remove/undo/reorder | Not-possible-via-Spotify-API | `real.rs:750-768` returns `Unsupported`; mock implements `mock.rs:583+`; UI `queue.rs` disables when `can_reorder/can_undo_remove` false | Public API has only GET queue and POST add (S18, S19); no remove/reorder/clear |
| D9 | Queue: clear | Desktop "Clear queue" | Missing | no action | no Web API endpoint; only possible for a locally owned queue |
| D10 | Queue drawer: shuffle/repeat/clear header actions | Reference harness header has shuffle, repeat, clear | Missing | `queue.rs:49-90` header only title/context/close | Reference README/inventory miss these; measured in harness |
| E1 | Artist page: top tracks, albums, singles, bio, latest release | Desktop artist page; reference artist page | Implemented* | `artist.rs`; `spotify/api.rs:1086` artist_details; `real.rs:928` | **P0 live bug:** `GET /artists/{id}/top-tracks` removed Feb 2026 (S16) and call is `?`-propagated (`api.rs:1092-1095`) → whole artist page errors live |
| E2 | Related artists | Desktop "Fans Also Like" | Not-possible-via-Spotify-API | no code | endpoint deprecated, closed to new apps Nov 2024, not restored Dec 2026 (S20, S17) |
| E3 | Artist follow/unfollow | Desktop | Implemented | `real.rs:816-832` via `/me/library`; `artist.rs:229` | — |
| F1 | Search overlay: debounce, filters All/Songs/Artists/Albums/Playlists/Users, history, results, states | Desktop search incl. podcasts/episodes/audiobooks/genres; reference SRCH-01..08 | Implemented* | `search.rs`; `state.rs:41` 6 filters; `app.rs:784-806` debounce 320 ms; `real.rs:951` | Missing show/episode/audiobook/genre filters; no paging |
| F2 | Search paging / "load more" | Desktop infinite/paged results | Backend-only | `real.rs:955` search_page; `api.rs:1152`; UI calls once with limit 50 (`app.rs:997`) | **P0 live bug:** Feb 2026 search max limit = 10 (S16); `api.rs:1169` clamps 1..50 and `search()` defaults 30 (`api.rs:1228`) → 400 |
| F3 | Search filters for Shows/Episodes/Audiobooks/Genres/Lyrics | Desktop search categories (S1 community note) | Missing | no models | Episode/show/audiobook search types exist in API (S17); genres categories removed |
| F4 | Search history (recent queries + items, clear) | Reference history panel; desktop recent searches | Implemented | `search.rs:313-; api.rs:965` | persisted in memory / real backend state |
| G1 | Playback controls: play/pause/next/prev/seek/volume/mute/shuffle/repeat/play URI+context | Desktop; reference CLI commands | Implemented | `real.rs:555-705`; `app.rs` actions; mock | — |
| G2 | Integrated streaming playback (librespot Connect device, audio out) | Reference streaming feature (R1) | Implemented* | `spotify/streaming.rs` (301 lines); `real.rs:234` ensure engine; `Cargo.toml` feature `streaming` | LIVE-UNTESTED real audio/Connect (BACKEND.md:210) |
| G3 | Spotify Connect: device list + transfer | Reference Connect (D key) (R1) | Implemented | `settings` Audio output (`overlays.rs:2046`); `real.rs:1014` devices; `:1020` transfer; `api.rs` devices/`PUT /me/player` | Mock devices fixtures |
| G4 | Remote control from other Spotify clients | Reference uses Spirc/librespot | Implemented* | `streaming.rs` Spirc `Computer` device; `BACKEND.md:136-151` | LIVE-UNTESTED |
| G5 | Local files: show local tracks from Spotify payload | Reference? no local files; desktop Local Files (S8) | Implemented* | `real.rs:907` local_tracks; `api.rs` maps `is_local`; `local` route `state.rs` | Only tracks Spotify returns as `is_local`; no disk scan |
| G6 | Local files: scan chosen folders / Show Local Files settings | Desktop Settings > Library (S8) | Missing | no settings row; no filesystem scan | Web API has no local listing; must scan locally |
| H1 | Lyrics: synced lines, word timing, plain, 4 providers (LRCLIB, NetEase, Apple, Lyrics.ovh), provider switch, offset, report | Desktop lyrics (S3); reference lyrics provider menu + report | Implemented* | `spotify/lyrics.rs:1-1678`; `fullscreen.rs:565` notch provider/offset; `report_lyrics` `real.rs:1000` | Rendering of word fill missing visually (Part 2); report stored in memory only (no provider endpoint) |
| H2 | Fullscreen player + fullscreen lyrics | Desktop fullscreen in Now Playing (S15); reference FS-01..08 | Implemented* | `fullscreen.rs:1-1105`; `app.rs:3726`; `state.rs:679` | Visual gaps in Part 2; no GPU veil in screenshot evidence |
| H3 | "Now Playing view" side panel (About artist, On Tour, Merch, podcast transcripts, Next in queue) | Desktop right sidebar (S5) | Missing | no panel; queue drawer only | Needs separate view; credits/merch/tour data internal/no API |
| H4 | Queue drawer layout | Reference QUE-01..07 | Implemented* | `queue.rs` | Header actions missing; see Part 2 |
| I1 | Recently played | Desktop home/search recents; reference `RecentlyPlayedTrackPage` | Implemented | `api.rs:1304` GET `/me/player/recently-played`; `real.rs:1043`; `app.rs:806` adds shelf when home omits it | appears as "recently-played" shelf |
| J1 | Profile dialog, share dialog, copy link | Desktop profile/share; reference OVL-05/09 | Implemented* | `overlays.rs:2378` profile; share dialog `overlays.rs:170-230`; menu copy `app.rs:3304` spotify_link | Missing Open-in-Spotify in app share? (app has copy + open from spotify_link?) Profile actions missing |
| J2 | Friend Activity + Listening Activity feed | Desktop right sidebar + Settings > Display (S9, S11) | Not-possible-via-Spotify-API | no code | no public API for friends/activity |
| J3 | Start/join a Jam, group session | Desktop 3-dot > Start a Jam (S10) | Not-possible-via-Spotify-API | no code (Blend stub only, `real.rs:941`) | no public Jam API; private session only |
| K1 | Settings modal: Account, Appearance, Playback, Shortcuts, About | Reference SET-01..12; desktop Settings long list | Implemented* | `overlays.rs:1307`; tabs `state.rs:177-203` | Missing desktop categories: Library/Local Files, Audio quality, Display, Social, Startup, Storage; shortcuts scope tabs/reset-all missing in screenshot (source may have changed) |
| K2 | In-window keyboard shortcuts | Reference SHELL-22; desktop shortcuts (S4) | Implemented* | `state.rs:350-365` 11 shortcuts; `app.rs:1376` handle_keys; shortcuts UI `overlays.rs:2122` | no scope filter tabs/conflict detection; not full desktop set |
| L1 | Miniplayer (floating always-on-top window, Premium) | Desktop Miniplayer (S14) | Missing | only standard 66 px player bar (`app.rs:2182`) | needs separate native window |
| L2 | Media keys / OS media controls (MPRIS/SMTC/Now Playing) | Desktop media keys; reference media-control feature (R1) | Missing | no code | native integration feasible |
| L3 | Desktop notifications | Reference notify feature (R1) | Missing | no code | native integration feasible |
| L4 | System tray / close-to-tray / taskbar | Desktop/Windows tray | Missing | no code | native |
| L5 | Discord Rich Presence | Desktop "Display what you're listening to" (Discord) | Missing | no code | local IPC, feasible; not a Spotify API matter |
| L6 | Global (OS-wide) shortcuts | Desktop global media keys + reference? (in-window only) | Missing | only in-window (`handle_keys`) | needs global-hotkey |
| M1 | Equalizer (6-band + presets) | Desktop Playback > Equalizer (S7) | Missing | no DSP code | feasible client-side in rodio pipeline; reference player has none |
| M2 | Crossfade / Automix / Gapless / volume normalisation | Desktop Playback (S6) | Missing | no audio graph | feasible locally (Automix needs beat/analysis data) |
| M3 | Playback speed (podcasts/audiobooks) + skip ±15 s | Desktop audiobook/podcast UI (S12) | Missing | no code | feasible locally |
| N1 | Downloads / offline cache / Offline Mode | Desktop Premium download + Offline Mode (S2) | Not-possible-via-Spotify-API | no code | no download endpoint; keeping audio violates "content may not be downloaded" (S18 policy notes) |
| N2 | Auto-update / release check | Desktop; reference About "Check updates" (S? harness) | Missing | no updater; About tab lacks rows | native installer task |
| O1 | Platform specifics: Android / macOS / Windows | Desktop supports Win/macOS (S14); Android optional | Missing | `docs/ANDROID.md` (unverified, no SDK); no Windows/macOS packaging; custom window controls all OS | `scripts/android-build.sh`; Android job `continue-on-error` |
| O2 | Accessibility basics | Desktop keyboard nav/screen reader | Implemented* | in-window keys + reduced motion (`state.rs:339-345`); egui AccessKit in dependency tree only | No visible focus ring on custom widgets (PARITY.md:48); no screen-reader labels verified |
| P1 | Settings persistence | Desktop saves prefs | Implemented | `state.rs` Settings; `storage.rs`; settings saved via egui/app | language/hue now in source (`overlays.rs:1851`, `:1995`) but not in screenshots |
| P2 | Active device picker + pause on device change | Desktop "Connect to a device"; reference has pause on device change | Implemented* | `overlays.rs:2046-2110`; toggle `:2020` stored but no engine hook | pause_on_device not wired to playback code |
| P3 | Search result source badge | Reference SRCH-07 mentions source badge | Missing | `search.rs` rows show title/sub/duration/more | reference harness screenshot has no source badge either |
| P4 | Queue save / rooms | Reference QUE-06 (drop rooms, save queue only if supported) | Missing | no storage of queue snapshots | Web API cannot replace/save live queue |

| R1 | Reference player: daemon mode (`-d`, streaming + audio backend; not Windows) | R1 README (Daemon) | Missing | no daemon/background process | GUI app only; tray/background row L4 |
| R2 | Reference player: CLI subcommands (`get`, `playback`, `search`, `connect`, `like`, `authenticate`, `playlist`) and client socket | R1 README (CLI commands) | Missing | no CLI binary; no socket | main.rs only opens GUI |
| R3 | Reference player: terminal image rendering (Kitty/iTerm2/Sixel/block chars, pixelate option) | R1 README (Image) | Missing | covers render as GUI textures (`covers.rs`) | terminal image protocols not applicable to GUI, but no CLI/image export exists |
| R4 | Reference player: 64-band audio visualization | R1 README (Audio Visualization) | Missing | no spectrum analysis code | could be added in rodio path |
| R5 | Reference player: desktop notify feature | R1 README (Notify) | Missing | no notifications | same as L3 |
| R6 | Reference player: fuzzy search (fzf feature) | R1 README (Fuzzy search) | Missing | search sends server query only (`search.rs`) | substring server search; no local fuzzy ranking |
| R7 | Reference player: config file + theme switching (themes, config.md) | R1 README, R2 config.md; THEMES.md | Missing | `state.rs` settings in memory/app store; no config file or theme picker | also missing theme switch popup (`T` in reference) |
| R8 | Reference player: mouse click seek on progress bar | R1 README (Mouse support) | Implemented | `app.rs` timeline click/drag; `fullscreen.rs` timeline | matches |

## 1.2 Counts

| Status | Rows |
|---|---|
| Implemented (19 clean + 19 Implemented*) | 38 |
| Backend-only | 1 |
| Missing | 33 |
| Not-possible-via-Spotify-API | 13 |
| **Total** | **85** |

Implemented*-with-defect rows: B1, C4, C6, D3, D6, D7, E1, F1, G2, G4, G5, H1, H2, H4, J1, K1, K2, O2, P2 (19 of the 38) — these are not clean "done" rows.

## 1.3 Prioritised gap list

### P0 — blocks "all Spotify features" or breaks live Spotify use

1. **Search request will be rejected live.** `app.rs:997` calls `search_page(..., 0, 50)`; `api.rs:1169` clamps to 50 and default search uses 30 (`api.rs:1228`). February 2026 Web API changelog: search `limit` max reduced 50 → 10 (S16). Fix: clamp to 10, page with offset, and add load-more/paging to `search.rs`; then make search paging reachable (F2 is Backend-only today).
2. **Artist page fails on live API.** `GET /artists/{id}/top-tracks` removed Feb 2026 (S16) and `api.rs:1092-1095` uses `?`, aborting `artist_details`. Fix: drop top-tracks call, derive "Popular" from album tracks / user top items (`GET /me/top/tracks` exists per S16 "Personalisation"), or hide section when unavailable.
3. **Create playlist uses removed endpoint.** `api.rs:942` `POST /users/{me_id}/playlists`; Feb 2026 removed in favor of `POST /me/playlists` (S16; Dec 2026 changelog did not restore it). Fix endpoint + tests.
4. **"Add to queue" inserts at front.** `app.rs:1075` → `Action::AddQueue` → `queue_add(..., "next")` (`app.rs:1443`). Use `"end"` for Add to queue and keep `"next"` only for Play next; add backend test.
5. **Live profile fields removed.** `product`, `followers`, `email` removed from User in Feb 2026 (S16); Account tab/profile read them (`overlays.rs:1700-1745`). Show only name/avatar/URI; move plan display to auth/private info if available.
6. **Podcasts/shows/episodes missing** (models, endpoints, library, search filters, player rows) even though Web API supports them (S13, S16, S17). Blocks "all Spotify desktop content".
7. **Audiobooks missing** (same; S12).
8. **Search filters and paging incomplete** (6 filters; no load more; no shows/episodes/audiobooks).
9. **Queue real-path mutations** (remove/reorder/undo/clear) are Not-possible on the Web API's active queue; if requirement means feature parity, the only route is a locally owned queue (streaming engine) with Spotify queue only as source. Document/decide.
10. **Real settings coverage**: Desktop Playback settings (Equalizer, Crossfade, Automix, Gapless, Normalize volume) and Library (Show Local Files + sources) are absent; the local "Autoplay"/"Pause on device change" toggles do nothing (`overlays.rs:1971`, `:2020`).
11. **L1–L6, M1–M3 missing**: miniplayer window, media keys, notifications, tray, Discord RPC, global shortcuts, EQ, transitions/normalise, podcast speed. These are native/client features, feasible without Spotify API; currently absent.
12. **C8/C9/C12 missing**: cover edit, visibility toggle, link import.
13. **E2/D4/B4/B5/J2/J3/N1 Not-possible**: browser/new releases/categories, related artists, credits, recommendations/radio, friend activity, Jam, downloads — cannot be built on public Web API (S16, S17, S20); the UI must say so rather than fake them (currently absent, which is honest).

### P1 — parity-blocking but not API-limited

- Library C5 (custom order + folders).
- H3 Now Playing side panel.
- K1 missing settings categories; shortcuts reset-all/scope tabs.
- O1 packaging/platform support (Android unverified, no macOS/Windows targets).
- P2 pause-on-device-change wiring.
- F3 search filters where API still supports (show/episode/audiobook search types).

### P2 — polish / secondary

- P3 search source badge.
- P4 queue save.
- B2 home filter chips (requires podcast data).
- D9 queue clear (local queue only).
- A6 private session (internal API only).

## 1.4 Live-contract risks worth a test (not visible in mock)

| Risk | App code | Contract |
|---|---|---|
| Search limit >10 | `api.rs:1169`, `:1228`; `app.rs:997` | S16: max 10 |
| Artist top-tracks removed | `api.rs:1092` | S16 |
| Create playlist old path | `api.rs:942` | S16 |
| `/me` user fields removed (`product`, `followers`, `email`) | `api.rs:649-660` | S16 |
| `GET /playlists/{id}` response uses `items` (handled by alias `api.rs:288`) | `api.rs:288, 896` | S16 |
| Playlist mutations use `/items` (correct) | `api.rs:977, 1010`; `real.rs:865-876` | S16 |
| Library save/remove uses `/me/library` (correct) | `spotify/api.rs` library_save/remove | S16 |

---

# Part 2 — Visual parity vs the Splice Spicetify reference

## 2.1 Method and coverage

- Reference harness: Vite dev `npm run dev` port 4173, CDP Chromium 156 (`--headless=new --disable-gpu`). Cadence: 1440x900 and 1024x700, theme dark/light for 18 core scenes; overlays/dialogs/menus/toasts/tooltips at 1440 dark+light and 1024 dark; 10 state variants at 1440 dark (`case=worst`, `scenario=empty|error|signedout`, no-results, errors).
- Captures: `/tmp/opencode/ref-shots/` (129 files). Reference site shots: `spicetify-liner/site/assets/shots/home.jpg`, `home-light.jpg`, `lyrics.jpg`, `playlist.jpg` (real Spline-client screenshots, 2026-12-23 20:57).
- App screenshots read directly from `app/docs/screenshots/` (66 files). Where an app scene has no screenshot (loading/search history/tooltips etc.) it is marked N/A below, not passed.
- Computed metrics from the harness are in `/tmp/opencode/ref-metrics.json`, `ref-metrics2.json`, `ref-metrics3.json`.

## 2.2 Reference baseline (measured in Chromium at 1440x900, dark)

| Surface | Reference value (computed / tokens.css) | App value (current source) | Match? |
|---|---|---|---|
| Shell inset / radius / gap | 6 / 12 / 6 px; page radius 14 | 6 / 12 / 6; 14 (`theme.rs:362-383`) | Yes |
| Rail / nav item / cover | 56; 44×36 r9; cover 40 r8; avatar 40 r8 | 56; 44×36 r9; 40 r8; avatar 40 r8 | Yes |
| Header / history btn / window btn capsule | 28; 26 r8; capsule 32, 3×26 | 28; 26; capsule 32, 26 | Yes |
| Player bar / cover / title / byline / time | 66; 50 r8; 15/17; 13 w300; 11 Montserrat | 66; 50 r8; 15; 13; 11 | Yes |
| Timeline / volume | rail 388×4 at 1440 (max 460 overall); volume 80×4 | max 460; 80 | Yes |
| Dark tokens | bg #090c14, surface #0e131f, elevated #151c2d, panel #1a2235, accent #9dbbff, text #f4f7ff | same (`theme/color.ini` [Base]) | Yes |
| Light tokens | bg #e6ebf5, **surface #f4f7fc**, **elevated #e2e8f3**, panel #d8e0ee, accent #3157ff | bg #e6ebf5, **surface #e6ebf5**, **elevated #ffffff**, panel #d8e0ee | **No** (surface/elevated) |
| Text-2 / text-3 dark | rgba(235,241,255,.72) / rgba(220,230,250,.5) | #b7c3dc opaque / #b7c3dc@50% | **No** (slightly lighter/bluer t2, darker t3) |
| Text-2 / text-3 light | rgba(15,21,36,.72) / rgba(15,21,36,.52) | #4a566f opaque / #4a566f@52% | **No** |
| Home hero title | 50 px / 80 px, weight 771, wdth 151, line-height .93, block 120.9 px; actions at y=212.9 | 50/80, heading face, line-height 1.0 → 130 px block; actions ~222 (9 px lower) | **No** (line-height) |
| Home mixes heading | 34 px (`is-mixes`), shelf headings 30 px, weight 515, wdth 134 | both 30 px; shelf title duplicates "Made for you" | **No** |
| Home cards | 175×175 r8, gap 28, row padding 24 | 175×175, gap 28, pad 24 | Yes |
| Hint bubble | 202.6×30, r8, bg #151c2d, border #1a2235, badge "New!" | ~164×27 per screenshot; source has badge "New" | **No/pending** (screenshot stale) |
| Search bar | 660×54 at x=416,y=60; r8; bg #1a2235; input 16 px | 654×54 at x=418,y=60; r8 | minor |
| Search island | y=122; filters 28 px pills with **15 px icons**; results rows x=431 w=630 (15 px inset), 64 px + 6 gap | y=124; 8 px inset; rows 64 contiguous (no gap); no icons | **No** |
| Search rows | title 16/400, sub 15/350, duration 14, 48 cover r8 | same fonts; layout differs above | partial |
| Library tabs | 59.6×32 r9, accent fill, text #0a1124, 14 px, gap 8, labels "All/Playlists/Albums/Artists" | counts appended "All 12", 13 px, r16, elevated fill, gap 4 | **No** |
| Library cards | 167.7×167.7 r8, gap 24, title 14/500, sub 13/400 | min 165 + 24 gap → 167.7 at 1440; title 14; sub 13 | card geometry yes; card cover art/icons differ (Liked/Local) |
| Collection hero | 232 px tall; tinted cover-derived layer (#22675d sample); cover 140 r6; title 48/700; owner subtitle 18/400; meta 14; actions 32 px at y+16 | flat surface; cover 140; title 44/700; subtitle; meta; actions 32 | **No** |
| Collection list | margin 24, r14, pad 4, row 64 pad 8, cover 48 gap 16, title x=168 (48 from left), title 16, sub 15, duration 14, more 20; no header row, no columns/hearts | panel r14 pad 4; header row 36 px; index col 48 + 16 gap; title x≈226; album/date columns at 50%/68%; heart per row; album rows also covers | **No** |
| Artist banner | 340 px photo banner; name 48/700 at x=92,y=185; listeners 18; bio 13×2 clamp; action row 32; no avatar in current harness | 340 px; name 42/700; avatar circle 132; bio 1 line; Follow/Share/More + latest release card | **No** |
| Queue | drawer 440×786 r14; header title 16/600 + "N tracks" 12 + 3 action btns 36×32; rows 68 wrap/64 inner r8, cover 48; current row is `fill`, same alignment | 440; title 16 + "Playing from X" + close X only; current row +eq bars and +18 px art offset | **No** |
| Fullscreen | cover 461×461 at (124.5,95.5); title 20/600; like 40 r11; transport 44; volume 60% rail 242.6×6; lyrics stage x=712 w=698; text 32 px Montserrat 600; line pitch 84.8 (single-row); notch centre 336×30 | cover 534×534 at (67,42) in the PNG; current source formula yields 544×544 at (61.5,48) (scale clamp 1.6); title 20/600; like 40; transport 44; volume; text system 34 px (active 35.0/inactive 32.6), pitch ≈70; notch 236×30 | **No** |
| Dialogs | backdrop rgba(0,0,0,.15) + blur 2 px; panel radius 20; title 17/600; subtitle 12.5; inputs 44 r12; textarea 78.5; buttons 44 h r8 13.5; create 440×353.6 | no backdrop blur; title 17; PNG inputs ~40 (current source 44 at `overlays.rs:416`); buttons 36 (`BTN_H=36`); create 440×380 | **No** |
| Menus | 195×375; r11; bg #1a2235; padding 4; row 30, pad 0 9, icon 16, gap 8, label 13; sep 1 px | app menu row ~33; icon+label; missing remove item on card menu | **No** (sizes) |
| Toast | 440 wide top 44; title 15 (measured look); desc 12.5; r10; close 14 | width 440 top 44; title ~13; desc ~11.5; action pill | **No** (type) |
| Settings shell | 940×720 at 1440; 90vw×90vh cap (922×630 at 1024); sidebar search 216×44; nav 216×36 r8 font 14; content card 692×704 r14 14 14 8 at (490,98); content head 64 px with "Settings" 18 + close; tab title 16/600 at y=164; cards r12, rows 62 pad 12 14, title 14/500, desc 12.5 | modal 940×720; at 1024 940×668; sidebar search 216×36; nav 36; content 696×704 at (486,98); **no "Settings" head**; tab title 18/600 at y=116; rows similar | **No** |
| Profile dialog | 820×765 (90vh max), r20, glass; header 56; avatar 112; name 26/800; Settings button in header; actions Open in Spotify / Copy profile link; 4 top artists cards; top tracks rows | 820×717; header; avatar 112; name 26; no Settings btn; no actions; 3 top artists circles; footer note | **No** |
| Settings About | Spotify mark circle 48; "Spline"; version pill "Version 0.1.0"; 2-line desc; card rows Client, Spotify version, Spicetify version, Last probe check, Updates and links (2 buttons); footer line | custom swirl mark; "v0.1.0"; 1-line desc; rows Client, Spotify version "Not detected", Spicetify "Not detected", Features; no update rows/links/footer | **No** |
| Appearance | Language select 180×36 w/ caret; Theme 3-seg (System/Dark/Light); Accent chips + **Hue shift slider 0°**; sidebar toggles; Search animation; Reduced motion | screenshots show Language text only + 2-seg theme, no hue slider; **current source (01:51) now has language select + hue slider** | **stale screenshot** — re-capture |
| Settings Shortcuts | Reset all button; scope tabs All/Playback/Search/Navigation; fine keycap chips ("Ctrl" "K") + "Change" buttons; 8 rows visible | no Reset all/tabs/Change; combined "Ctrl + K" chip | **No** |
| Library Local Files | title "Local Files"; subtitle "From this computer"; "3 tracks"; Play all; "3 local tracks" chip; 3 rows w/ more | "Local files"; "3 songs from this computer" + extra hint; no Play all/chip/more | **No** |
| Liked page | title 48; owner "Alex Rivera"; meta "8 tracks · 26 min 54 sec"; no columns | title 44; "By Alex Rivera"; "8 songs · 26 min"; columns | **No** |

## 2.3 Mismatch list by inventory ID

Severity: **blocker** = user-visible structural break or contradicts a required value; **major** = clear visual difference; **minor** = detail.

| ID | Sev | Evidence | Measured difference | Exact fix |
|---|---|---|---|---|
| SHELL-11, LIB-01, SET-01, all light pages | blocker | App `home-1440-light.png`/`library-1440-light.png` page pixel (230,235,245); ref (244,247,252). `tokens.css:102-112` vs `theme/color.ini` [Light] + `theme.rs:155-180` | App light surface #e6ebf5 vs ref #f4f7fc (Δ+14,+12,+7); app elevated #ffffff vs ref #e2e8f3 | Map [Light] surface/player→#f4f7fc and elevated→#e2e8f3 (or read tokens.css values for light); add token test |
| SHELL-11, all themes | major | Light text pixels; tokens above | app text-2 #b7c3dc vs ref rgba(235,241,255,.72) on #0e131f ≈ #adb2c0; light text-3 #4a566f@52% ≈ #686e82 vs ref rgba(15,21,36,.52) ≈ #7d818c | Derive text2/text3 from ref rgba values; keep alpha compositing |
| PL-01, ALB-01, ALB-02, LIB-05 | blocker | Ref playlist hero 232 px colored layer vs app `playlist-1440-dark.png` flat #0e131f; `collection.rs:204` only draws small gradient? | Missing full-width cover-tinted hero backdrop (ref samples #22675d at top-left; 232 px tall) | Paint 232 px tinted hero layer from cover dominant/accent (linear alpha fade to surface) before cover |
| PL-01 etc. | major | Ref hero title 48/700 (`tokens.css:724`), app `collection.rs:389` 44/700 | 4 px smaller; subtitle app "By X" 16? vs ref 18 px | Set title 48 px; subtitle 18 px; meta 14 px; remove "Playlist"/"Album" eyebrow if matching ref (stale source check) |
| PL-01 | major | Ref action row: Play all, Shuffle left; Search in playlist, Add to queue, Sort (icon), Save/More right (`sp-cover-banner-actions-right`). App: Play, Shuffle, More left; search, Add to queue, "Recents" dropdown right and no save button on album | Structure differs; sort label text vs 32 px icon button; save button absent | Match action split/gaps (12 px right group); make sort icon button 32×32 and add Save button to album; move More to right group |
| PL-03, ALB-01, LIB-05, PL-06 | blocker | App `playlist-1440-dark.png`/`album-1440-dark.png` header row + 4 columns + hearts; source `collection.rs:750-830`, rows `:960-1055`; ref rows title x=168 | Header row (36 px) + 48 px index col + two 16 px gaps push title to x=228 vs 168 (+60 px); extra ALBUM/DATE ADDED columns; hearts on every row; app album rows show covers+numbers while ref album rows are number-only 56 px (`metrics3`: ref album row 56, pad 4 8) | Remove column header row and ALBUM/DATE ADDED columns; drop index column on playlist rows (keep hover play swap on row? ref playlist has no index), keep number-only 48 px box on album rows without covers (or per inventory adapt); remove persistent hearts (keep like in menu) |
| ALB-01 | major | Ref album row y=274 h=56; app album row y=… 64; ref number at x=104 w=48; app overlays cover | Album rows taller (64 vs 56) and include cover | Use album row height 56, pad 4 8; number column x=104; no cover; title x=168 |
| LIB-02 | blocker | Ref `.sp-library-tab` 32 h r9 accent fill #9dbbff text #0a1124 14 px gap 8, no counts; app `library.rs:116-148` | App adds counts, 13 px, r16, elevated fill #151c2d + border, gap 4 | Remove counts from labels; font 14; r9; active bg accent/text btn_text; inactive text-2; width text+44; gap 8 |
| LIB-03 | minor | Ref All tab controls: search 220×32 r9 bg white/9%, grid/list 52×32, create 154.7×32; app shows sort "Recents" in All + search/create same | Sort button shown in All although reference hides it on All; search text 14 vs 14; sizes roughly match | Show sort only on tabs where ref shows it (e.g. Playlists); confirm 220/52/154 widths |
| LIB-07, local page | major | App `local-1440-dark.png` vs ref `local-1440x900-dark.png` | Copy "Local files"/"3 songs from this computer"/extra hint vs "Local Files"/"From this computer"/"3 tracks"; missing Play all, "3 local tracks" chip, row more buttons | Match copy and actions; add Play all + count chip; row subtitle per ref |
| LIB-05 | major | App Liked cover pink/red gradient; ref blue heart illustration (`LIKES_COVER`) | Fixed artwork/colors differ (gradient #ffadad→…) | Use reference LIKES art asset or equivalent blue cover |
| HOME-02 | major | Ref block 120.9 px, actions y=212.9; app `home.rs:141-155` line boxes 50+80=130, actions y≈222 | +9.1 px shift of actions/below content; line-height ref .93 | Draw display lines with line-height 0.93 (46.5/74.4) and keep 20 px gap to actions |
| HOME-06 | major | App mixes heading "Made for you" 30 (`home.rs:421`); ref "Your Mixes" 34 px `is-mixes` | Heading text and 4 px size; app has 3 mixes (fixture/mock) | Mixes heading 34 px; data-driven title; if mixes <4 adapt layout rather than shrinking cards |
| HOME-07 | major | App shelf heading "Made for you" duplicates mixes heading (`home-1440-dark.png`); ref shelf "Popular albums" 30 px | Duplicate heading; shelf title from mock backend | Mock labels should mirror "Popular albums" or real data; keep 30 px |
| HOME-04 | minor/pending | Ref bubble 202.6×30 at (1113.6,256.9) with "New!" badge; app screenshot ~164×27 no badge; current `home.rs:291` writes "New" | 24 px narrower; badge absent in PNG (source changed 01:44); text "New" vs "New!" | Re-capture; use "New!" badge + 30 px height + ref padding 12 |
| HOME-03, FS-02 | blocker (unverified) | App screenshots run `SPLINE_DISABLE_EFFECTS=1`; painter fallback shows thin line loop + stray dot (`home-1440-dark.png`), flat gradient veil (`fullscreen-1440-dark.png`); ref shows thick glowing prism band and blurred cover veil | PNG fallback is not parity; wgpu output never captured in app PNGs | Capture current build with effects ON at 1440/1024; compare ribbon thickness/glow and veil blur; keep fallback closer (thicker multi-stroke + no stray head dot) |
| SRCH-05 | major | Ref filter pills include 15 px icons (All grid, Songs note, Artists user, Albums disc, Playlists list, Users users); app `search.rs:235-310` text only | 6 missing icons; pill width text+26 vs ref icon+label+padding; active pill added in source 01:48 (not in 01:32 PNG) | Add Phosphor icons 15 px; pill height 28 r12; re-capture active pill |
| SRCH-07, SRCH-04 | major | Ref rows inset 15 px, 64 + 6 gap per INVENTORY; app `search.rs:530-533` 8 px inset, contiguous 64 | 7 px inset and 6 px gap difference; app uses 70 px? PNG shows 64; ref pitch 70 | `list_rect` inset 14 px; row pitch 70 (64 row + 6 gap); add source badge only if data exists |
| SRCH-01 | minor | Ref bar x=416,y=60,660×54; app x=418,y=60,654×54; island ref y=122 vs app 124 | 2–6 px bar placement and 2 px island offset | Center bar to 660 max in window (x = (1440-660)/2=390? measured 416 due to rail-safe area) — match measured 416/122 |
| QUE-01 | blocker | Ref header actions (shuffle, repeat, clear) x=…36×32; app `queue.rs:49-90` only close X | Missing 3 action buttons; subtitle "Playing from {context}" vs "7 tracks"; extra close X | Header: title 16/600 + "N tracks" 12; right actions shuffle/repeat/clear 36×32; remove close X (drawer closes via toggle/Esc) or keep only if ref has |
| QUE-02 | major | App `queue-1440-dark.png` current row has eq bars + art starts +18 px; `queue.rs:286-303` | Current row art offset +18 px vs other rows; ref all rows align, current only `fill` | Remove eq bars & +18 offset; keep row fill `--sp-fill` r8 |
| QUE-05 | minor | Current `queue.rs:200-219` draws gap placeholder (newer than PARITY.md) | Esc cancel absent; check motion | Add Esc cancel + 180 ms row shifts; re-capture |
| FS-05 | blocker | Ref cover 461×461 at (124.5,95.5); app PNG 534×534 at (67,42); current source `fullscreen.rs:113-116` scale clamp 1.6 gives 544×544 at (61.5,48) | Cover +73 px (PNG) / +83 px (source) larger; 57 px left, 53 px up; column/lyrics column boundary differs | Cap scale at ≈1.356 at 1440×900 (461 px), center column so cover starts at x≈124.5,y≈95.5 (source column currently 0.46 width, lyrics stage starts at 0.48) |
| FS-06 | blocker | Ref canvas `LyricsCanvas.tsx:15-32` Montserrat 600 32 px, LINE_HEIGHT 44.8, PADDING_Y 20, inactive alpha 0.3; app `fullscreen.rs:969-999` `fonts::body`, size clamp 34, active ×1.03, pitch `size*0.92`, active accent color, no word fill | Font family/weight wrong; size 34 (+2); pitch ≈70 vs 84.8 (−15); no word-level fill; inactive color 0.36 vs 0.30; no blur/tween | Use `fonts::time` Montserrat SemiBold 32 px; line pitch 84.8 (each line block 40 + rows*44.8); active white→accent word fill using word timings; inactive alpha 0.30; add 320 ms tween + blur |
| FS-04 | blocker | Ref centre notch 336×30; app `fullscreen.rs:514` 236×30; app notch lacks lyric-type label | 100 px narrower; missing "Word-timed lyrics"/type status; provider label "Auto" vs ref "Spotify" etc. (adapt data OK) | Width 336; show `{provider} · {offset} · {Word-timed lyrics|Line-synced|Plain}` with SVG notch mask |
| FS-04, SHELL-20 | major | App notches plain rounded pills (`fullscreen.rs:485-525`) vs ref SVG flare masks | Shape mismatch (9 px top radius, 14 px bottom flare missing) | Draw notch path with flare per SHELL-20 |
| FS-07 | minor | Ref loading dots 3, none/instrumental/error copy + retry; app has states but copy "Auto" notch + states; check copy | copy/labels differ | Match strings "No lyrics for this track", "Instrumental", "This track has no lyrics." |
| SHELL-18 | blocker | Ref `.sp-dialog-backdrop.has-blur` blur(2px); app `overlays.rs:30-46` no blur (sample backdrop sharp) | Backdrop blur missing on every dialog | Add blurred backdrop (egui blur shader or pre-blurred screen texture) at 2 px, rgba(0,0,0,.15) |
| SHELL-18, dialogs | major | Ref create 440×353.6; app `overlays.rs:330` 440×380; buttons ref 44 h (`sp-btn` y=562.8 h=44) vs app `BTN_H=36`; inputs ref 44 vs PNG ~40 (current source now 44 at `overlays.rs:416/531`) | App dialog +26.4 px tall; buttons 8 px shorter; PNG inputs 4 px shorter | Content-driven height or update per-dialog heights; BTN_H=44; input/textarea h 44/78.5; button font 13.5 pad 8 18 |
| SHELL-16 | major | Ref menu 195×375 r11 pad 4; rows 30, pad 0 9, gap 8, icon 16, label 13; app menu rows ~33 px, labels 15 px? (`menu-1440-dark.png`) | Row height +3 px, label font +2 px; corner/sep ok | Row h 30, label 13, icon 16, gap 8, pad 0 9; width auto min 160 |
| SHELL-19 | major | Ref toast 440 wide, title 15, desc 12.5, no action in sample; app title ~13/desc 11.5, undo pill 40×22 | Title +2 px, desc +1 px difference; app close X smaller | Title 15/500, desc 12.5, padding 16, close 14; keep action pill only when used |
| SHELL-15 | not captured | Ref tooltip 60×26 at x=20,y=36 (30 px pill → measured 26 h, r4) | App never captured tooltips in docs/screenshots | Add tooltip capture scene; implement 30 px pill r4 + 200 ms delay + arrow |
| SET-01, SET-02 | blocker | Ref content card (490,98) 692×704 with 64 px head "Settings" + 16/600 tab title at y=164; app `overlays.rs:1585-1600` content (486,98) 696×704, no Settings head, 18/600 title at y=116 | Missing 64 px header row; title +2 px and 48 px higher; content 4 px wider left; everything below shifts ~50 px up | Add 64 px content head with "Settings" 18 + close; tab title 16/600 at 164; content left 490 (sidebar +8); match row y=219 |
| SET-01, SET-02, SET-03 | major | Ref sidebar search 216×44 at y=102; app 216×36; ref nav y=156; app 150; ref footer "Alex Rivera/Premium" + arrow, "Reset preferences"; app "Open profile", "Reset settings", no arrow | search 8 px shorter; footer strings/arrow differ | Search h 44; nav starts 156; footer sub = plan ("Premium") and arrow; "Reset preferences" |
| SET-01 (1024) | major | Ref 1024 modal ≈922×630 (90vw/90vh); app `overlays.rs:1336-1337` min(940,screen-32) → 940×668 | +18 px wide, +38 px tall at 1024×700 | Clamp to `min(940, 0.9*w)` × `min(720, 0.9*h)` |
| SET-04 | major | App Account rows: Session, Account type, Followers, Account settings ("Managed externally"), Profile ("View profile") + profile chip; ref: Profile row w/ avatar+name, Account type, Followers 1,284, Account settings button "Open Spotify account" | Extra Session row; "Open Spotify account" becomes text; order/label differ | Match 4-row layout + action button; drop Session row or move to About; button label "Open Spotify account" with external icon |
| SET-07 | blocker (stale) | App screenshot appearance lacks language caret/3-way theme/hue slider; current `overlays.rs:1851,1995` adds language select + hue slider but theme still 2-way Dark/Light (`:1928`) | Screenshot stale; source now has 2 of 3 gaps; theme segmented still missing "System" | Add System option; re-capture all settings PNGs |
| SET-06 | major | Ref Shortcuts: Reset all, scope tabs All/Playback/Search/Navigation, keycap chips + Change buttons; app screenshot lacks all (`settings-shortcuts-1440-dark.png`); current source `overlays.rs:2122` check | Missing header button, tabs, Change label, split keycaps | Add Reset all, 4 scope tabs with spring indicator, split keycap chips 20×22 r5, Change button 68×32 |
| SET-12 | major | App About: swirl logo, v0.1.0 pill, 1-line desc, rows Client/Spotify version/Spicetify version/Features; ref: Spotify mark in 48 circle, "Spline", "Version 0.1.0" pill, 2-line desc, Last probe check row, Updates and links row with 2 buttons, footer | Missing mark and 3 rows/buttons; copy/version text differ | Replace mark with brand asset (Spotify mark in circle), version pill "Version 0.1.0", add Last probe check + Updates/links row, footer |
| SET-05 | minor | Ref Playback 3 rows; app 5 rows (adds Pause on device change, Audio output) | Extra rows vs harness (inventory asks for them, so keep unless harness is truth) | Reconcile INVENTORY vs harness; if kept wire pause toggle |
| OVL-09, profile | major | Ref 820×765, header 56 with Settings button; actions Open in Spotify / Copy profile link; 4 artist cards ~150×150; app 820×717, no Settings, no actions, 3 circles 112, footer note | Height −48; missing buttons; top artist layout circle vs square card; 3 vs 4 items (data) | Match header/actions/height; card style 150 r8 with round avatar inside (ref `sp-profile-card`) |
| OVL-05, share/create/etc. | minor | Ref share dialog 420 wide; app 420×232; copy/labels differ | Close; verify spacing | re-capture after dialog fixes |
| OVL-07, report | minor | Ref report dialog has chips + description + submit; app 440×430 | size/content likely close; check copy | compare after recapture |
| OVL-01, menu | major | Ref card/track menu lacks "Remove from this playlist" outside playlist (correct); app menu has Play next/Add queue semantics bug; ref menu item order: Play, Play next, Add to queue, Save…, Add to playlist, Go to artist, Go to album, seps, Copy link, Share, Stats, Remove | Order differs (app: Add to queue after Go to album, no separator groups where ref has them) | Match order/sections: Play, Play next, Add to queue, like, sep, Add to playlist, artist, album, sep, Copy link, Share, Stats, sep, Remove |
| Likes page copy | major | app "8 songs · 26 min" + columns vs ref "8 tracks · 26 min 54 sec" | copy/format | Use tracks + long duration format |
| Artist page | major | ref no avatar, bio 2 lines, Play/Shuffle/2 icon buttons; app avatar 132, bio 1 line, Follow pill, Share, More, latest-release card | extra elements vs harness (inventory asks for them); name 42 vs 48; bio clamp 1 vs 2 | Name 48; bio 2-line clamp; decide avatar/latest card against INVENTORY (present) vs harness (absent) — document in ledger |
| Artist popular rows | major | App rows have number column + hover/current fill + 3-dot; ref no numbers, 48 cover, title 16 | +48 px column | Same row component fix as collection |
| HOME-02 responsive | major | Ref media queries reduce hero to 42/64 at ≤1100 px (`tokens.css:1137-1150`); app keeps 50/80 (`home.rs:144-155`) | App hero 50/80 at 1024 vs ref 42/64 | Scale hero display at ≤1100 and ≤820 like ref |
| SHELL-05 window controls | minor | App screenshot shows 3 controls (− □ ×); ref same; close hover color not verifiable in still | — | capture hover state |

## 2.4 Token mismatches (machine-checkable)

| Token | Reference `tokens.css` (dark/light) | App `theme.rs` derived | Verdict |
|---|---|---|---|
| surface | #0e131f / #f4f7fc | #0e131f / #e6ebf5 | light wrong |
| elevated | #151c2d / #e2e8f3 | #151c2d / #ffffff | light wrong |
| panel / selected-row | #1a2235 / #d8e0ee | #1a2235 / #d8e0ee | match |
| primary (player) | #0e131f / #f4f7fc | #0e131f / #f4f7fc | match |
| text-2 | rgba(235,241,255,.72) / rgba(15,21,36,.72) | #b7c3dc / #4a566f | wrong (opaque) |
| text-3 | rgba(220,230,250,.5) / rgba(15,21,36,.52) | #b7c3dc@128 / #4a566f@132 | wrong (hue/alpha) |
| border | rgba(180,202,255,.12) | b7c3dc@31 | near, hue off |
| accent / accent-text | #9dbbff / #9dbbff; light #3157ff/#2443d4 | same | match |
| hover/fill/active | 180,202,255 @ .08/.10/.14 | 180,202,255 @ .08/.10/.14 | match |
| success/warning | #ffd08a / #ffd08a (dark) | #ffd08a / #ffd08a | match |
| radii | item 12, panel 14, dialog 20, control 8 | same | match |
| search bar fill | #1a2235 | #1a2235 | match |
| light lyrics | rgb(15,21,36) | uses white? (`fullscreen.rs` `fs_accent`/white) | check light lyrics contrast |

## 2.5 App screenshot coverage gaps

Scenes in reference captures with no app screenshot: tooltip, search history, queue drag/undo, settings search/no-results, import dialog, artist about dialog (`dialog-about` not in app list), settings appearance after 01:51, account signed-out gate, signed-out/empty/error states for several scenes (only home/library/playlist/search/fullscreen errors + queue-empty exist), 1024 overlays except settings/queue/fullscreen/search/playlist/home/artist/profile/album/library, hover/focus/pressed/drag states. Any "Match" claim for those is unverified.

## 2.6 Not yet verified at final build (must re-capture after s5 fixes)

1. **All app screenshot evidence** is from 01:32–01:33; sources changed 01:44–01:53. Re-run `app/scripts/screenshots.sh` on the final binary and re-compare every row in §2.3.
2. **GPU effects**: ribbons (HOME-03), fullscreen cover veil (FS-02), settings About backdrop, skeletons. Current PNGs use `SPLINE_DISABLE_EFFECTS=1`. Capture with effects enabled via Xvfb (not headless no-GPU) and compare to the reference canvas/WebGL output.
3. **Settings appearance** (language select, hue slider, System theme) — source now contains language+hue; needs re-capture and System option check.
4. **Search active pill** — source added pill highlight at 01:48; PNG predates it.
5. **Auth gate** (signed-out surface) — no app PNG; source `auth.rs` added 01:53.
6. **Queue drag placeholder / Esc cancel / remove-undo sequence** — source moved after PARITY.md; needs motion capture.
7. **Motion values** (M-SHELL-*, M-SRCH-*, M-OVL-*, M-FS-*): this audit verified only static frames and source constants; no frame-timed recordings were made. Reference springs (520/41/0.8, 480/38/0.8, 450/32/1 etc.) vs app `ui::approach` approximations remain unverified at 60/120 Hz.
8. **1024 modal sizing and responsive hero** — fix in source then re-shoot at 1024x700 both themes.
9. **Tooltip, menus near edges, nested dialogs, 3-toast stack, drag/undo** — not captured for the app.
10. **Platform rendering** (macOS/Windows native window controls, DPI 125/150%) — never captured.

---

# Sources

1. Spotify Support — Sort and filter. https://support.spotify.com/us/article/sort-and-filter/
2. Spotify Support — Listen offline. https://support.spotify.com/us/article/listen-offline/
3. Spotify Support — View lyrics. https://support.spotify.com/us/article/lyrics/
4. Spotify Support — Keyboard shortcuts. https://support.spotify.com/us/article/keyboard-shortcuts/
5. Spotify Support — Now Playing view. https://support.spotify.com/us/article/now-playing/
6. Spotify Support — Transitions between tracks (Crossfade/Automix/Gapless). https://support.spotify.com/us/article/tracks-transitions/
7. Spotify Support — Equalizer. https://support.spotify.com/us/article/equalizer/
8. Spotify Support — Local files. https://support.spotify.com/us/article/local-files/
9. Spotify Support — Friend Activity. https://support.spotify.com/us/article/friend-activity/
10. Spotify Support — Start or join a Jam. https://support.spotify.com/us/article/jam
11. Spotify Support — Listening Activity. https://support.spotify.com/us/article/listening-activity
12. Spotify Support — Unlock Audiobooks (desktop speed 1x, ±15 s). https://support.spotify.com/us/article/audiobooks-unlock/
13. Spotify Support — Podcasts and shows. https://support.spotify.com/us/article/podcasts-and-shows/
14. Spotify Community Blog — Introducing the Spotify Miniplayer to Spotify Desktop (2024-03-21). https://community.spotify.com/t5/Community-Blog/Introducing-the-Spotify-Miniplayer-to-Spotify-Desktop/bc-p/5958783
15. Spotify Community — fullscreen mode moved into Now Playing view (2025-02-19). https://community.spotify.com/t5/Desktop-Windows/fullscreen-button-not-showing/m-p/6735561
16. Spotify for Developers — Web API Changelog February 2026 (removed top-tracks, new-releases, browse categories, user playlists/profile; search limit 50→10; /me fields removed; items endpoints; /me/library). https://developer.spotify.com/documentation/web-api/references/changes/february-2026
17. Spotify for Developers — Web API Changelog December 2026 (restored several endpoints; top-tracks/new-releases/browse not restored). https://developer.spotify.com/documentation/web-api/references/changes/december-2026
18. Spotify for Developers — Add Item to Playback Queue (only add; original-form policy). https://developer.spotify.com/documentation/web-api/reference/add-to-queue
19. Spotify for Developers — Get the User's Queue. https://developer.spotify.com/documentation/web-api/reference/get-queue
20. Spotify for Developers blog — Introducing some changes to our Web API (2024-11-27: Related Artists, Recommendations, Audio Features/Analysis closed to new apps). https://developer.spotify.com/blog/2024-11-27-changes-to-the-web-api
21. Reference player README — /tmp/ref-spotify-player/README.md (features: Connect, streaming, audio visualization, media control, image, notify, daemon, fuzzy search, CLI; commands table).
22. Reference player config docs — /tmp/ref-spotify-player/docs/config.md.
23. spicetify-liner docs/INVENTORY.md (2026-12-23 21:03).
24. spicetify-liner docs/MOTION.md (2026-12-17 20:51) and docs/motion-audit.json.
25. spicetify-liner docs/parity-ledger.md.
26. spicetify-liner src/ui/tokens.css (token values, component CSS measured lines).
27. spicetify-liner src/effects/LyricsCanvas.tsx (32 px Montserrat 600, 44.8 line, padding 20, alpha 0.3).
28. Reference harness screenshots — /tmp/opencode/ref-shots/*.png (129 harness PNGs captured 2026-12-24 ~01:40–01:55 via CDP against http://127.0.0.1:4173; plus site-*.jpg copies of spicetify-liner/site/assets/shots/).
29. Reference metrics — /tmp/opencode/ref-metrics.json, ref-metrics2.json, ref-metrics3.json.
30. Reference site real-client shots — spicetify-liner/site/assets/shots/{home,home-light,lyrics,playlist}.jpg (2026-12-23 20:57).
31. Spline app sources — app/crates/spline-app/src/{auth,app,state,home,search,library,collection,artist,queue,fullscreen,overlays,ui,fonts}.rs; app/crates/spline-core/src/{backend/real.rs,backend/mock.rs,spotify/api.rs,spotify/auth.rs,spotify/lyrics.rs,spotify/streaming.rs,theme.rs,models.rs}.
32. Spline app docs — app/docs/{PARITY.md,ARCHITECTURE.md,BACKEND.md,ANDROID.md}; app/scripts/screenshots.sh.
33. Spline app screenshots — app/docs/screenshots/*.png (66 files, 2026-12-24 01:32–01:33).


---

# Final verification (strand s6 follow-up)

Date: 2026-12-24. Scope: independent re-check of the final build claimed by
`PARITY-FINAL.md` and the s5/s7/s8/s9 strands. No app code, site, or commit
was changed; this section is append-only.

## Final verdict

**Not a clean pass.** The app is substantially implemented and the mock/unit
paths are healthy. The audit re-ran `cargo test --workspace`: **139 passed,
0 failed, EXIT 0** (`/tmp/opencode/final-tests.log`). The fresh 116-PNG set
(including 2 harness shots) verifies most of the visual rewrite. But two
classes of defect remain:

1. **Live Web API contract bugs (feasible P0 fixes)** that mock/HTTP-fixture
   tests cannot catch because the tests assert the same wrong contract.
2. **Visual blockers/major defects**: the ribbon and fullscreen veil GPU
   shots do not show the claimed GPU difference, and shortcut arrow keycaps
   render as tofu boxes.

"Feature-complete on our side" is therefore true for the mock paths only;
it is not true for a live Spotify account yet.

## Part 1 — final feature re-check

### Reclassified counts (85 rows)

Final statuses use: **Implemented** = code exists with tests/screenshots
(live-external unverified where noted); **Partial** = implemented with a
known defect, missing subpart, or API-limited part; **Missing** = absent
and feasible; **Not-possible** = public API/policy blocks it.

| Final status | All rows (85) | Desktop rows (77) | Reference-player rows (8) |
|---|---:|---:|---:|
| Implemented | 42 | 40 | 2 |
| Partial | 16 | 16 | 0 |
| Missing | 13 | 7 | 6 |
| Not-possible-via-Spotify-API | 14 | 14 | 0 |
| **Total** | **85** | **77** | **8** |

`Backend-only` is now 0 (F2 search paging is wired). The original §1.2 table
(38 implemented incl. 19 partial, 1 backend-only, 33 missing, 13 not-possible)
is superseded by this table.

- Partial rows: B1, B6, B7, C3, C9, C10, D6, D10, F1, F3, H2, K1, K2, M2,
  M3, O2.
- Missing desktop rows: B2, C5, H3, N2, O1, P3, P4.
- Not-possible rows: A5, A6, B3, B4, B5, C2, C11, D4, D8, D9, E2, J2, J3,
  N1.
- Reference-only missing: R1, R2, R3, R4, R6, R7 (R5 notifications and R8
  click-seek are implemented).

### Original P0 items — re-check

| # | Original P0 | Final state | Evidence / test |
|---|---|---|---|
| 1 | Search `limit` > 10 rejected live | **Fixed (paging), new contract bug below** | `spotify/api.rs:18` `SEARCH_LIMIT_MAX=10`; `:1724` clamp 1..10; `app.rs:1197` `search_page(..., offset, 10)`; load-more UI `search.rs:540-630`; `search_extended_types_clamps_limit_and_pages` passes. |
| 2 | Artist page fails on removed `/artists/{id}/top-tracks` | **Fixed** | `spotify/api.rs:1635-1680` tries top-tracks optionally and falls back to first-album tracks; no `?` propagation. |
| 3 | Create playlist used removed `/users/{me}/playlists` | **Fixed** | `spotify/api.rs:1485` uses `POST /me/playlists`; mock/real tests pass. |
| 4 | Add to queue inserted at front | **Fixed** | `Action::AddQueueEnd` (`app.rs:1298,1411,1814`); `real.rs:897-915` sends `"end"`. `Play next` still appends on live because the API only appends (D6 partial). |
| 5 | `/me` `product`/`followers`/email removed | **Fixed UI handling** | A4 profile handles optional fields; account/profile shows "Not exposed"/absent rather than fake values. A5 remains not-possible. |
| 6 | Podcasts/shows/episodes missing | **Implemented, live save bug remains / Partial** | Models/search/view/library/episode play: `models.rs:437-620`, `api.rs:1775-1789`, `state.rs:50-105,185-197`, `show.rs`, `real.rs:1152`; tests `shows_episodes_and_saved_shows_endpoints`, `mock_podcast_and_audiobook_parity`. **Save/remove still use removed `/me/shows` + `/me/episodes`** (`api.rs:2130-2152`) — see remaining P0. |
| 7 | Audiobooks missing | **Implemented, live save bug remains / Partial** | `models.rs` audiobook/chapter models; `show.rs`; `audiobook-*`, `library-audiobooks-*` shots. **Save/remove use removed `/me/audiobooks`** (`api.rs:2261-2268`). |
| 8 | Search filters/paging incomplete | **Mostly fixed / Partial** | 9 filters (`state.rs:50-105`), 2-row pills, search types show/episode/audiobook (`api.rs:631-633`), load-more. **Still `map_search_type("all")` includes `user` and omits show/episode/audiobook** (`api.rs:625-635`); see remaining P0. Genre/lyrics filters remain unavailable. |
| 9 | Queue remove/reorder/undo not possible via API | **Not-possible (public Web API)** | Active queue has GET + POST add only. `real.rs:917+` returns Unsupported; queue UI disables remove/reorder when flags false; Clear shows explicit "Clear queue is not supported" toast (`queue.rs:127`). No fake. |
| 10 | Settings coverage; fake/unwired toggles | **Mostly fixed / Partial** | 6 tabs (`state.rs:223-230`: Account/Appearance/Playback/Shortcuts/Desktop/About); real EQ/normalize/speed/gapless wired via `DspChain` (`dsp.rs`, `streaming.rs:35-52,105,254`); Pause on device change wired (`app.rs:4839`); crossfade/offline/autoplay are explanatory text only (`overlays.rs:3086`). Missing desktop categories remain (K1 partial). |
| 11 | L1–L6, M1–M3 missing | **Implemented/Partial, live-native unverified** | L1–L6: `native.rs` (souvlaki, notify-rust, tray-icon/ksni, global-hotkey, Discord, single-instance), `mini.rs`, `main.rs:108`; M1 EQ and speed/normalize/gapless DSP tests pass. M2 partial (crossfade/automix absent); M3 partial (skip ±15 s absent). |
| 12 | C8/C9/C12 missing | **Cover + import fixed; visibility bug remains / Partial** | C8 `playlist_set_cover` `PUT /playlists/{id}/images` (`api.rs:2273-2278`); C12 import dialog/reference resolver (`overlays.rs:819`, `api.rs:2293+`); C9 UI exists but sends PATCH (see remaining P0). |
| 13 | Not-possible list (E2/D4/B4/B5/J2/J3/N1) | **Remains not-possible; no fake controls** | No code for related artists, credits, browse/new releases/categories, radio, friends, Jam, downloads. B3 Blend shows a real "not available" message (`overlays.rs:1294`). |

### Remaining feasible P0 (must fix before calling live parity done)

1. **Playlist visibility uses `PATCH`, official endpoint is `PUT`.**
   `spotify/api.rs:2281-2285` calls `self.patch("/playlists/{id}", ...)`.
   Spotify's Change Playlist Details reference specifies `PUT
   /v1/playlists/{playlist_id}`. The fixture test also expects PATCH
   (`parity_tests.rs:369,430`), so tests pass while live likely returns
   405/400. Fix method + test.
2. **Playlist remove sends the wrong body key.**
   `spotify/api.rs:1535-1548` sends `{"tracks":[{"uri":...,"positions":[...]}]}`
   to `DELETE /playlists/{id}/items`. The current Remove Playlist Items
   endpoint body uses `{"items":[{"uri": ...}]}` (positions optional).
   Fix body shape + test.
3. **Show/episode/audiobook save/remove target removed endpoints.**
   `api.rs:2130-2152` uses `PUT/DELETE /me/shows` and `/me/episodes`;
   `api.rs:2261-2268` uses `PUT/DELETE /me/audiobooks`. These were removed
   in the Feb 2026 changelog in favour of `PUT/DELETE /me/library` with
   `uris=`; the generic helpers already do this correctly
   (`api.rs:1396-1405`). Route saves through `library_save`/`library_remove`
   with `spotify:show:`, `spotify:episode:`, `spotify:audiobook:` URIs and
   update the tests that currently expect the legacy paths.
4. **Search type `user` is sent live and `All` does not request the new
   content types.**
   `api.rs:625-635`: `"users"` -> `["user"]`; `_`/`all` ->
   `["track","artist","album","playlist","user"]`. Current Search reference
   documents `album, artist, playlist, track, show, episode, audiobook`; no
   `user` type. If the live API rejects `type=user`, both **All** and
   **Users** fail with 400. Remove `user` from the request (hide/disable the
   Users filter or label it unavailable) and include show/episode/audiobook
   in All. Verify live. This is feasible and P0 because it can break the
   default search.
5. **Play next cannot insert at the front via Web API (documented limit).**
   `queue_add(..., "next")` still sends `POST /me/player/queue`, which only
   appends, so Play next and Add to queue behave identically on live. This is
   not fixable on the Spotify active queue; either relabel/document it or
   implement a locally owned queue. Not a hidden fake control, but a live
   semantic gap.

### P1 re-check

| P1 item | Final state |
|---|---|
| C5 custom playlist order + folders | **Missing, feasible locally** (no source; local preference/storage). |
| H3 Now Playing side panel | **Missing**; queue drawer exists, About artist is a dialog; merch/tour/live data not available via public API. Partly feasible locally. |
| K1 settings categories + shortcuts reset/scope | Shortcuts Reset all + 4 scopes exist (`overlays.rs:2046,3213`); settings now 6 tabs. Missing several desktop categories (Audio quality, Display, Social, Startup, Storage) — partly impossible (Social), partly feasible local. K2 conflict detection absent; arrow glyph bug is visual (below). |
| O1 Android/macOS/Windows packaging | **Missing**; Linux/Xvfb only; macOS/Windows paths compile-gated, not built. Feasible platform work. |

Other feasible non-P0 gaps: local playback is one file at a time, no DSP
chain, local next returns an error (`local_player.rs`); profile wheel scroll
not wired; crossfade/automix not implemented; skip ±15 s absent; auto-update
absent; reference-player CLI/daemon/etc. absent.

### No fake controls — confirmed

Grep/source check found no fake toggles or dead stand-ins for unavailable
features:

- Crossfade, offline downloads, autoplay: one explanatory string
  (`overlays.rs:3086`), no switch.
- Offline downloads in cache row: explicit "Offline downloads are not
  supported" (`overlays.rs:2863`).
- Queue Clear: toast "Clear queue is not supported" (`queue.rs:127`);
  remove/reorder are gated on backend capabilities and not drawn as fake
  actions.
- Blend on real: "Blend creation is not available for this account"
  (`overlays.rs:1294`).
- Product/followers removed from `/me`: shown as not exposed/absent, not a
  fake number.

Caveat: the live-contract bugs above mean some buttons (visibility, remove,
show/episode/audiobook save) are real controls wired to the wrong endpoints;
they are not fake, but they may fail live until fixed.

## Part 2 — final visual re-check

Re-checked the 49 §2.3 rows against the 116 PNGs in `docs/screenshots/` and
the current source; reference is `/tmp/opencode/ref-shots/` (129 harness
PNGs + 4 copied site JPGs). Most prior blockers are visibly resolved:
light tokens, cover-tinted collection hero (232 px), no column header/hearts,
title x≈168, 64/56 rows, library tabs, search 9 filters + paged rows, queue
header/current-row alignment, fullscreen 461 px cover / Montserrat lyrics /
word fill / 336 px notch at 1440, settings content x=490, appearance/about/
shortcuts/profile rebuilds, dialog blur/44 px buttons, profile cards,
show/audiobook/local/miniplayer shots.

Remaining mismatches (measured):

| ID / area | Severity | Evidence and measurement |
|---|---|---|
| Settings > Shortcuts arrow keycaps (new) | **major** | `settings-shortcuts-1440-dark.png`: Next track / Previous / Seek forward / Seek back keycaps render `▯` tofu instead of arrows (crop `/tmp/opencode/crop-shortcuts.png`). Contradicts `PARITY-FINAL.md` "arrows show as →/←". Use Phosphor arrow glyphs or a font with arrows. |
| HOME-03 ribbons | **blocker remains** | `home-1440-dark.png` vs `home-ribbons-1440-dark.png` differ only inside bbox (1067,94)-(1363,198): 0.122% of pixels changed, mean diff 0.022, max 56. Both remain a thin outline; reference `/tmp/opencode/ref-shots/home-1440x900-dark.png` has the thick glowing prism band. GPU shot does not deliver the claimed ribbon. |
| FS-02 veil | **blocker remains / unverified** | `fullscreen-veil-1440-dark.png` is **pixel-identical** to `fullscreen-1440-dark.png` (`ImageChops` bbox None, mean 0, max 0, changed 0.0%). Reference `fullscreen-1440x900-dark.png` shows a blurred cover veil; app fallback is flatter/darker. The s8 "GPU veil verified" claim is not evidenced by these PNGs. |
| FS-05 at 1024 | minor | `fullscreen-1024-dark.png` cover ≈341 px (x≈84..425) vs reference `fullscreen-1024x700-dark.png` ≈325 px (x≈89..414): +16 px (4.9%). 1440 measurement matches at 461 px. |
| Settings > Playback text | minor | `settings-playback-1440-dark.png`: long descriptions end in ellipsis ("...RMS normalization and a ...", "...Offline downloads are not sup..."). No horizontal space for full copy; reflow or shorten copy. |
| Library All active pill (new surface) | minor/unverified | `library-1440-dark.png` active All pill appears to include a small icon; reference tab is text-only. Confirm against reference tokens/intent. |

No other new structural blocker was measured at 1440 or 1024 in the fresh
shots. Motion remains unverified because stills cannot prove frame behaviour
(drag/reorder, undo collapse, hover, wheel scroll, 60/120 Hz easing).

Evidence-timing note: the 116 PNGs are timestamped 04:49–04:54; `native.rs`
was modified at 04:55:50 and `target/release/spline` at 04:57:32. Most visual
sources are earlier than the shots, and the late change is native wiring, but
the PNGs are not literally from the last 04:57 binary. Recapture after fixes
and after the final build, with `SPLINE_EFFECTS=1` verified to actually
enable wgpu (not just write a duplicate fallback).

## Not verifiable in this environment

- **Live Spotify account / Web API writes**: OAuth consent, token refresh,
  `/me` live payload, search `type=user` rejection, playlist visibility
  PATCH vs PUT, remove-items `tracks` vs `items`, playlist cover upload
  response, show/episode/audiobook save/remove `/me/library`, import and
  delete/unfollow semantics, episode/chapter playback.
- **Real audio output**: librespot Connect streaming, Premium/account
  restrictions, DspSink output on hardware, EQ/normalizer/speed quality,
  gapless transitions, audio cache reuse/eviction, local file decode/device
  output.
- **Native runtime**: MPRIS/SMTC/Now Playing, tray menu, notifications,
  global hotkeys (Linux X11 only), Discord RPC (requires
  `SPLINE_DISCORD_CLIENT_ID` and a running Discord), miniplayer window under
  a real desktop session; macOS/Windows native builds, window controls, DPI
  125/150%.
- **Motion**: frame-timed 60/120 Hz easing, drag/reorder, undo, hover/pressed
  states, profile wheel scroll.
- **True GPU path**: Xvfb screenshots did not distinguish the veil shot from
  fallback; need a new capture with a rendered difference or a wgpu backend
  log.

### Manual test steps for a live-capable machine

1. Run the release binary with a live Premium account (`SPLINE_BACKEND` unset
   or `real`); complete OAuth in the browser; verify token refresh by waiting
   past expiry and restarting.
2. **Search**: query `nova`; confirm All returns tracks/artists/albums/
   playlists and contains no 400 from `type=user`; scroll/press Load more
   (limit 10 offsets); test Shows/Episodes/Audiobooks filters; test Users
   filter (expected unavailable or fixed).
3. **Playlist writes**: create a playlist (expect 201 from
   `POST /me/playlists`); edit name/details; toggle visibility and capture
   request/response (currently PATCH → expect failure; fix should use PUT);
   remove a track (currently `tracks` body → expect failure; fix should use
   `items`); upload a cover (PUT `/playlists/{id}/images`); import a
   playlist/album/track URL; delete (observe unfollow only).
4. **Podcasts/audiobooks**: open a show, save/remove it; open an episode,
   save/remove it; open an audiobook, save/remove it; verify against
   `GET /me/shows`, `/me/episodes`, `/me/audiobooks` and `/me/library`.
   Currently expect 400/404 on legacy save/remove paths.
5. **Audio**: connect as a Spotify Connect device, play a track, verify
   audio output; enable EQ bands, Normalize volume, playback speed, gapless;
   restart to verify cache reuse; check state survives restart. For local
   files, pick a folder, scan, play one file (known limits: single file, no
   DSP, next errors).
6. **Native (Linux desktop)**: check MPRIS/media keys, tray icon/menu,
   track-change notification, global hotkeys (X11), Discord presence with
   env client ID, miniplayer; then build/run macOS and Windows if available.
7. **Visual**: fix the shortcut arrow font/icons and re-capture
   `settings-shortcuts-*`; fix true GPU ribbon/veil and capture with
   `SPLINE_EFFECTS=1`, confirming a non-identical veil/ribbon PNG; re-check
   1024 fullscreen cover scale (target ≈325 px vs 341), playback row
   ellipsis, library All pill icon; then recapture all 116 shots from the
   final 04:5x binary.
8. **Motion/perf**: record 60/120 Hz traversal of queue drag/reorder,
   remove/undo, tooltip, profile scroll, and settings scope indicator;
   verify reduced-motion off/on.

### Additional sources used in this verification

34. Spotify for Developers — Change Playlist Details (PUT `/playlists/{id}`). https://developer.spotify.com/documentation/web-api/reference/change-playlist-details
35. Spotify for Developers — Remove Playlist Items (body `items`). https://developer.spotify.com/documentation/web-api/reference/remove-items-playlist
36. Spotify for Developers — Add Items to Playlist. https://developer.spotify.com/documentation/web-api/reference/add-items-to-playlist
37. Spotify for Developers — Reorder or Replace Playlist Items. https://developer.spotify.com/documentation/web-api/reference/reorder-or-replace-playlists-items
38. Spotify for Developers — Search for Item (album/artist/playlist/track/show/episode/audiobook types). https://developer.spotify.com/documentation/web-api/reference/search
39. Final workspace test log — `/tmp/opencode/final-tests.log` (139 pass, EXIT 0).
40. Final app screenshots — `app/docs/screenshots/*.png` (116 PNGs, 2026-12-24 04:49–04:54); shortcut crop `/tmp/opencode/crop-shortcuts.png`; reference `/tmp/opencode/ref-shots/*.png`.

## Strand s23 fix notes (post-audit)

- **Search backdrop (SRCH):** the search overlay now paints a blurred copy of
  the shell behind a translucent `black/20` dim; the rail stays sharp and the
  shell keeps full opacity. Only the search bar and results island are opaque.
  This replaces the washed-out shell state that read as an opaque background.
  New `search-1440-dark.png` and `search-1440-light.png` screenshots were
  recaptured and visually checked against the reference captures.
- **Covers:** remote Spotify http/https cover and avatar URLs now load
  asynchronously through four bounded workers, decode PNG/JPEG/WebP, resize to
  512 px, and cache in memory plus a bounded disk folder. Raster data URIs
  decode too. All views call the shared `CoverCache`, and API image mappings
  feed album, track, playlist, artist, user, show, episode, audiobook, and
  chapter art. Local HTTP tests prove async load, redirect, user-agent,
  memory/disk hits, failure placeholder without a retry storm, raster data URI,
  and resize. Mock screenshot fixtures still use SVG data URIs; live Spotify
  CDN images remain live-untested. `scripts/screenshots.sh` was re-run (156
  scenes, no failures) and cover art is visible across the captured views.
- **Library parse error:** `WirePlaylist` no longer aliases `items` onto
  `tracks`, so responses with both keys parse instead of failing with
  `duplicate field tracks`. Regression tests cover old `tracks`, new `items`,
  both-present payloads, and all library tab endpoints.
- **Remaining risk:** real Spotify image CDN redirects/headers were not
  exercised live; only the local HTTP server path was tested. The existing
  `SRCH-*` pixel/layout rows above are not changed by the blur fix.
