# Spline desktop architecture

Spline desktop is a pure Rust native application. It renders with
`eframe`/`egui` on the `wgpu` backend. There is no HTML, no JavaScript, no
React, no Tauri and no webview. The UI and the core state run in one process.

## Workspace

```
app/
  Cargo.toml                  Cargo workspace (spline-core + spline-app)
  crates/
    spline-core/              UI-agnostic core library
      src/models.rs           Normalized model structs (wire-compatible with types.ts)
      src/backend/mod.rs      Backend trait + mock/real selection
      src/backend/mock.rs     MockBackend (fixture data, full player/queue/library logic)
      src/backend/real.rs     RealBackend stubs (return "not configured")
      src/fixtures.rs         Fixture catalog, playlists, lyrics generator, SVG art
      src/theme.rs            color.ini parser, theme tokens, layout metrics
      src/cover.rs            SVG data-URI rasterizer (resvg/usvg)
      src/storage.rs          Keyring-style secret store + JSON KV store
      tests/                  Backend and theme integration tests
    spline-app/               Native binary (`spline`)
      src/main.rs             eframe entry point, window options, identity
      src/app.rs              Shell, rail, header, pages, player bar, queue
      src/fonts.rs            Roboto Flex + Montserrat + Phosphor setup
      src/covers.rs           Cover texture cache (resvg + image crate)
      src/effects.rs          egui_wgpu custom paint callback
      src/ribbon.wgsl         Prism ribbon shader
  assets/
    fonts/                    RobotoFlex.ttf, Montserrat.ttf (converted from woff2)
    icon.png                  Window/app icon
  docs/                       Architecture, Android notes, screenshots
  scripts/android-build.sh    Optional Android helper (unverified)
```

## Data flow

1. `main.rs` chooses the backend: real Spotify by default; mock only with
   `SPLINE_BACKEND=mock`, `SPLINE_DEMO=1`, or `--demo`. `SPLINE_MOCK_SIGNED_OUT=1`
   starts the mock signed out for the auth gate. `SPLINE_THEME=dark|light`
   chooses the theme mode.
2. `SplineApp` owns `Box<dyn Backend>`, the parsed `ThemeTokens`, the layout
   metrics, the current route, the auth gate state, and the cover cache. Each
   frame `sync_auth` polls auth events and any non-blocking login. While
   signed out, a full-window sign-in gate replaces the shell. Snapshot data is
   cached for 4 seconds and invalidated by actions so blocking API fetches do
   not run on every frame.
3. Each frame calls `backend.tick(elapsed_ms)` for player progress, then reads
   snapshots (`player_state`, `queue_state`, `library_state`, `home`, profile,
   active playlist) and paints the shell.
4. User input calls backend methods directly (`toggle_play`, `next`, `seek`,
   `play_uri`, `set_liked`, `playlist_get`, `search`, ...). There is no IPC and
   no event bus. The next frame reads the new state.
5. `CoverCache` lazily rasterizes SVG data URIs with `resvg` (via
   `spline-core::cover`) and uploads `egui` textures. Local raster paths decode
   with `image`.
6. `PrismRibbonCallback` is an `egui_wgpu::CallbackTrait` implementation. Its
   pipeline is registered once in `Renderer::callback_resources`; every frame
   updates a uniform buffer and draws one fullscreen triangle inside the page
   panel rect. A painter fallback runs if wgpu is unavailable.

## Component map to the original extension (`src/`)

| Native file / item | Extension source | Notes |
| --- | --- | --- |
| `spline-core/src/models.rs` | `src/model/types.ts` | One Rust struct per TS interface; camelCase serde fields match the TS shape |
| `spline-core/src/backend/mod.rs` | `src/model/adapter.ts` | One trait method group per adapter (player, queue, library, playlists, catalog, home, search, lyrics, user, platform) |
| `spline-core/src/backend/mock.rs` | `src/harness/fakeAdapters.ts` | Mock player, queue, library, playlists, search history, lyrics branches |
| `spline-core/src/fixtures.rs` | `src/harness/fixtures.ts` | 6 artists, 8 albums, 51 tracks, 4 playlists, liked tracks, local files, home mixes/shelves, SVG art, lyrics pool |
| `spline-core/src/theme.rs` | `src/ui/tokens.css`, `theme/color.ini` | Parses `[Base]` (dark) and `[Light]`; layout metrics from shell CSS |
| `spline-core/src/cover.rs` | `src/assets.ts`, cover handling | `resvg` rasterization of fixture SVG covers |
| `spline-core/src/storage.rs` | `src/host/storage.ts` | KV store and keyring-style secret store interface |
| `spline-app/src/app.rs` shell | `src/app/AppFrame.tsx` | 6px inset, rounded shell, 56px rail + main column |
| `paint_rail` | `src/app/AppFrame.tsx` `SidebarRail` | 44x36 nav buttons, divider, 40x40 playlist covers, avatar |
| `paint_header` | `src/app/WindowControls.tsx`, `HeaderBar` | History island, dark window controls capsule (26px buttons), drag region, double-click maximize |
| `paint_home` | `src/scenes/HomeScene.tsx` | Greeting, display heading, mix cards with play buttons, shelves in two columns |
| `paint_library` | `src/scenes/LibraryScene.tsx` | Playlist and album columns with cover rows |
| `paint_search` | `src/app/SearchOverlay.tsx` | Search input via `egui::TextEdit`, live mock search results |
| `paint_playlist` | `src/scenes/CollectionScene.tsx` | Playlist header, play button, track rows with current-track highlight |
| `paint_queue` | `src/app/QueueDrawer.tsx` | Right-side queue drawer (current + next items, click to play) |
| `paint_player` | `src/app/MiniPlayer.tsx` | 66px bar: cover, title/byline, like, shuffle, prev, play, next, repeat, timeline seek, queue toggle, mute, volume |
| `spline-app/src/fonts.rs` | `src/ui/tokens.css` font faces | Roboto Flex (body), Montserrat (display/time), Phosphor icons (regular/bold/fill) |
| `spline-app/src/covers.rs` | `src/ui` cover layers | Texture cache keyed by cover URL |
| `spline-app/src/effects.rs`, `ribbon.wgsl` | `src/effects/PrismRibbons.tsx` | wgpu custom callback; `LyricsCanvas.tsx` will follow the same callback path |
| `spline-app/src/main.rs` window | `src/app/WindowControls.tsx`, `src/host` | Frameless transparent window, identity `Spline`, app id `vip.ennio.spline` |

State that the extension keeps in `src/stores/app.ts` (route, dialogs,
settings) is reduced in strand s1 to the route, theme mode, queue drawer flag
and search query held by `SplineApp`. Dialog hosts, context menus, toasts and
keyboard shortcut configuration are future strands.

## Shell geometry

`LayoutMetrics::default()` in `spline-core/src/theme.rs` encodes the CSS
constants:

- transparent inset: 6px, shell corner radius: 12px
- rail width: 56px
- header height: 28px, column gap: 4px
- page panel corner radius: 14px
- player bar height: 66px, corner radius: 14px
- cover radius: 8px, control radius: 8px, rail item 44x36 radius 9px
- window capsule: 32px high with 26px buttons (minimize, maximize/restore,
  fullscreen, close)

The window is created with `decorations = false` and `transparent = true`.
The outer 6px margin stays transparent; the shell paints `--sp-bg` with a
12px radius. Window dragging starts from the free header area
(`ViewportCommand::StartDrag`); double-click toggles maximize.

## Theme

`theme/color.ini` is parsed at runtime (`SPLINE_THEME_PATH`, then
`./theme/color.ini`, then ancestors of the executable). If no file is found,
the binary uses the copy embedded at compile time. `[Base]` is the dark theme,
`[Light]` is the light theme. Missing palette entries use the tokens from
`src/ui/tokens.css`. Clicking the settings icon in the rail switches dark and
light live to prove token loading.

## Mock backend and real backend

`MockBackend` implements every adapter method: playback/tick/auto-next,
repeat modes, shuffle/volume/mute, queue add/remove/reorder/undo, library
likes/albums/artists, playlist CRUD and reorder, catalog albums/artists/tracks,
home mixes/shelves, search + history, lyrics branches (`-word`, `-inst`,
`-none`, `-err`), profile, and platform info. `RealBackend` returns
`not configured: Spotify credentials are missing...` for data methods.

The future real implementation replaces only the backend. The reference
player at `/tmp/ref-spotify-player` uses `librespot` (Connect/playback) and
`rspotify` (Web API). Its `Cargo.toml` dependency set and auth flow define the
interface: OAuth/token storage through `spline-core::storage`, Web API calls
for catalog/library/playlists/home/search, librespot for playback, and a
provider layer for lyrics (LRCLIB / NetEase / Apple Music, corresponding to
`src/spicetify/*`).

## UI parity status (strand s4)

The full scene/overlay implementation lives in `crates/spline-app/src/{app,home,search,library,collection,artist,queue,fullscreen,overlays,ui,state}.rs`:
shell, rail, header, mini player, home, search overlay, library, playlist,
album, liked, artist, local files, queue drawer, fullscreen player + lyrics,
settings modal (Account, Appearance, Playback, Shortcuts, About), profile
modal, dialogs, context menus, toasts, tooltips and overlay scrollbars.
`docs/PARITY.md` maps each `docs/INVENTORY.md` ID to its status and gaps.
`scripts/screenshots.sh` captures every scene at 1440x900 and 1024x700 in dark
and light into `docs/screenshots/`. Scene selection uses `SPLINE_SCENE` (see
`state.rs::parse_scene`), plus `SPLINE_THEME`, `SPLINE_WINDOW_SIZE`,
`SPLINE_STATE`, `SPLINE_QUERY` and `SPLINE_SETTINGS_TAB`.

## Verification commands

```
export RUSTUP_HOME=/root/.rustup CARGO_HOME=/root/.cargo PATH=/root/.cargo/bin:$PATH
cd app
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
xvfb-run -a -s "-screen 0 1280x800x24" ./target/debug/spline
```

`SPLINE_EXIT_AFTER_MS=12000` makes the app exit after 12 seconds for
headless checks. `SPLINE_DISABLE_EFFECTS=1` skips the wgpu ribbon callback.

Linux screenshot evidence: `docs/screenshots/shell-linux-xvfb.png`.

## Auth gate and non-blocking login (strand s5)

`auth.rs` paints the signed-out gate: brand mark, title, copy, Connect
Spotify, Premium/streaming note, error area, help panel, waiting state, and
Cancel. `Backend::login_start` / `login_poll` / `login_cancel` run OAuth in a
background thread (`RealBackend`), or resolve immediately (`MockBackend`).
`AuthManager::login_interactive_cancellable` checks a cancel flag in the
loopback wait. Auth events (`auth_error`) update the gate error and return to
the gate when the session is cleared. Sign out in Settings > Account or the
Profile modal calls `Backend::logout`.

Fullscreen veil uses `veil.wgsl` through an `egui_wgpu` callback with the cover
uploaded as a texture; the painter fallback stays for headless builds without
a GPU callback.

## Known gaps (strand s5)

- Live Spotify login, Web API responses, and librespot audio are untested
  without Premium credentials and an audio device (see `docs/BACKEND.md`).
- Bulk operations that Spotify's Web API does not expose (queue remove/reorder
  and undo, Blend creation, real playlist delete) show the backend error or
  remain disabled.
- Settings language is a stored preference; UI strings are not translated.
- Android build config is documented and scripted but unverified.

## Strand s9: feature UI and native client

New modules and changes:

- `spline-core/src/local_player.rs`: dedicated audio worker thread. The
  non-`Send` rodio/cpal output stream stays on the worker. `LocalPlayer` is
  `Send` and exposes play, pause, resume, seek, gain, stop, status, and
  `validate_file`. It is built with the default `local-audio` feature and
  returns clear errors when the feature is off or no output device exists.
- `spline-core/src/local.rs`: adds `path_from_file_uri` and
  `track_from_file_uri`. File playback reuses the scan metadata reader.
- `spline-core/src/backend/{mock,real}.rs`: `play_uri` routes `file://` URIs to
  `LocalPlayer` and stops the streaming engine. Spotify URIs stop local audio.
  Play, pause, seek, volume, mute, and tick follow the active source. Player
  `next`/`back` stay Spotify-only for local tracks (error/to-start).
  `spline-core/src/backend/mod.rs` adds `save_episode`, `remove_episode`, and
  `is_episode_saved`; `spotify/api.rs` adds `PUT`/`DELETE /me/episodes`.
- `spline-app/src/show.rs`: Show and Audiobook pages, paging, hero layout,
  episode/chapter context menus, playback speed presets.
- `spline-app/src/mini.rs`: immediate egui viewport for the compact
  miniplayer. `SPLINE_MINI_POS` places it for screenshot capture.
- `spline-app/src/native.rs`: native integration manager. It owns media
  controls, notifications, tray, global hotkeys, Discord IPC, and single
  instance forwarding. Events enter a `Vec<NativeCommand>` polled by the app
  loop. Every integration is wrapped so missing D-Bus, tray hosts, Discord, or
  audio devices do not panic. `SPLINE_DISABLE_NATIVE=1` skips all of them.
- `spline-app/src/{search,library,overlays,artist,app}.rs`: search filters
  wrap to two rows; library adds Shows and Audiobooks tabs/entries; dialogs add
  cover upload/visibility/delete/import; Local Files adds folder picker, Scan,
  and error rows; Settings adds a scrollable Playback page with real controls
  and a Desktop tab. The player bar adds a miniplayer button. Settings persist
  through `get/set_audio_settings` and `get/set_cache_path`.
- `main.rs` acquires the single-instance listener before creating the backend
  unless a test/scene environment skips it.

Native media controls use one global event source per platform. Hotkeys use
`global-hotkey`; tray uses `muda` menu ids mapped to `NativeCommand`. Single
instance is a local TCP listener on port 47823; the second process writes
`show` and exits.

## Strand s9 verification

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p spline-app
bash scripts/screenshots.sh docs/screenshots ./target/release/spline
```

The screenshot set is 116 files (114 current script scenes + 2 Linux harness
shots). New s9 scenes: `show-*`, `audiobook-*`, `search-shows-*`,
`search-episodes-*`, `search-audiobooks-*`, `library-shows-*`,
`library-audiobooks-*`, `local-scan-*`, `local-scan-error-*`,
`dialog-edit-*` (expanded), `dialog-import-*`, `settings-playback-*`
(expanded), `settings-playback-scroll-*`, `settings-desktop-*`, and
`miniplayer-1440-dark`.

## Strand s18: engine queue, autoplay, cache/prefetch, crossfade

Engine-only changes in `spline-core` (no `spline-app`/`site` edits, version
0.1.2):

- `queue.rs` adds `QueueOverlay` (entries keep `provider` and `uid`) with
  remove/reorder/undo/clear, add next/end, advance/back, track-change sync,
  autoplay append, and fake-engine tests. `RealBackend` seeds it from
  `GET /me/player/queue` plus the librespot `SetQueue` snapshot while the
  integrated engine is active. `QueueState.can_reorder` and
  `can_undo_remove` become true only then; remote mode keeps them false and
  queue edits return `spotify unsupported`.
- `streaming.rs` engine commands:
  - `PlayQueue` calls `Spirc::load(LoadRequest::from_tracks(...))` on the
    librespot thread so overlay next/back/autoplay control real playback.
  - `SetQueue` sends a best-effort Connect `player/command/from/{id}/to/{id}`
    with `set_queue` using the engine session token and a Spirc-compatible
    queue revision hash. Failure is recorded and local overlay control remains.
  - `Prefetch` warms the encrypted librespot cache with bounded concurrency 2
    through `AudioFile::open` and `fetch_next_and_wait`; cancellation token is
    replaced on a new prefetch and set on shutdown.
  - Event task now also stores duration, Connect queue snapshots, and pushes
    fade events into `DspChain`; `ConnectConfig.emit_set_queue_events` is on.
- `DspChain`/`FadeEnvelope`: `crossfade_ms` (0..=12000) fades in at track
  start and out over the last interval from player position/duration events.
  Harmonic fade through silence only; no overlapping dual-player mix is
  shipped. Speed-aware per-source-frame gain runs after the normalizer.
- `prefetch.rs` pure planning (max 20 track/episode URIs, concurrency 2,
  format preference/rate). `AudioSettings` adds `crossfade_ms` (serde default
  0) and `autoplay` (serde default true); `SessionConfig.autoplay` gets
  `Some(bool)` at engine start, and toggling autoplay stops the engine so the
  next play starts with the new session config.
- Cache/offline: `cache_info` path/bytes/files; `clear_cache` removes cache
  folder contents only (keeps folder, refuses root/shallow/home/symlink);
  `prefetch` returns honest errors when no engine/cache folder/session/streaming;
  `offline_state` reflects engine connected/error and auth. Encrypted cache
  speeds replay only; playback still fetches audio keys online; no decrypted
  audio or keys are saved and no offline streaming is claimed.
- `RealBackend::tick` synchronizes the overlay with engine track/context/queue
  changes, redirects wrong Spirc auto-advance when local edits are dirty, and on
  queue-end `stopped` calls `autoplay_context(last_track)` once per event
  sequence to append/play autoplay tracks when enabled.
- Verification: `cargo fmt -p spline-core -- --check`; clippy for default and
  `--no-default-features --features mock`; core unit/integration tests both
  feature sets; `cargo build --release -p spline-core`; `cargo check -p
  spline-app`. Live-device items remain LIVE-UNTESTED: Connect `set_queue`
  acceptance, overlay-driven real audio next/back/auto-advance, queue-end
  autoplay playback, live cache prefetch timing, and audible crossfade timing.


## Strand s17: internal-API UI, side panels, and advanced settings

New UI modules: `browse.rs` (Browse grid/category page and shelves),
`side.rs` (right-hand drawer with Now Playing and Friend Activity tabs),
`userprofile.rs` (public profile page with follow toggle), `credits.rs`
(track credits dialog). Additions: `state.rs` routes `Browse`,
`BrowsePage(uri)`, `User(id)`, side overlay scenes and dialog state;
`app.rs` feature caches (browse, recommendations, related artists, credits,
profiles, account, cache, NPV, friends), action polling, rail Browse entry,
player-bar/fullscreen side panel toggles and route dispatch; `collection.rs`
Recommended shelf; `artist.rs` Fans also like + Start radio; `search.rs` user
results open profiles; `overlays.rs` real Blend dialog, Account advanced
cookie/token status/followed users, Storage and offline card, Autoplay and
Fade in/out controls; `fullscreen.rs` panel toggle. `backend_worker.rs`
proxies the s16 internal API methods and queue mutations with memory caches
and invalidation; friend activity is never persisted.

Screenshots: `scripts/screenshots.sh` now captures 156 scenes (158 PNGs with
the 2 harness shots), including the new Browse, radio, recommendations,
related artists, credits, user search/profile, advanced account, friend
activity, Now Playing panel, Blend, storage/offline and fade shots in dark and
light at 1440x900 and a key 1024x700 dark set.

## Strand s20: rate-limit gate and route-scoped startup loads

`spotify/http.rs` defines `RateLimitGate`, a shared deadline used by both
`ApiClient` and `InternalClient`. A 429 with a long `Retry-After` arms the
gate and returns `RateLimited` immediately; later requests fail fast with the
remaining seconds. Short `Retry-After` (1 s or less) keeps a bounded retry.
`SpotifyError::RateLimited` displays as `Spotify rate limit — retry in Ns`.

The app snapshot fetches only data for the visible route and library tab.
Home calls `home()` (no separate `recently_played()` duplicate) and keeps
already rendered Home content if a refresh fails. Library exposes lazy
`library_playlists_result`, `library_albums_result`, and
`library_artists_result` methods; shows and audiobooks load only for their
tabs. `WorkerBackend` caches rate-limit errors until their `Retry-After`
deadline, and `Backend::retry_failed()` clears error entries for Retry
buttons. Home, library, and profile paint a visible skeleton/spinner while
loading, and all error surfaces show the rate-limit message with Try again.

## Strand s21: sticky rate-limit hold, backoff, and lower poll load

The rate-limit hold is now sticky. When a 429 countdown reaches 0 s, the gate
keeps the hold and does not probe again by itself. Only a manual Retry sends
one probe. If that probe also gets 429, the backoff doubles. Backoff starts at
60 s, doubles, caps at 900 s, and adds a 5 s margin plus 0–4 s jitter. A
successful request clears the hold and resets the backoff. The gate uses an
injectable clock in tests. Set `SPLINE_RATE_LOG=1` to log the 429 source
without tokens.

Every network path now consults the shared gate: Web API, internal web-player
API (token, bundle, server time, client token, persisted queries), OAuth token
refresh, and lyrics. The app no longer calls `web_token_status()` on a path
that mints a token; `cached_web_token_status()` reads the cache only.

Background load is smaller. Player poll uses 1 s while a track plays and 10 s
when paused or idle. Queue poll runs only while the queue drawer or the Now
Playing panel is visible, at 20 s. Player and queue polls skip while the gate
hold is active. `WorkerBackend` caches rate-limit errors as sticky and never
auto-refetches them. Retry clears the error entries only when the gate permits
a manual probe.

The UI counts down from the shared gate deadline, not from frozen error text.
It shows `Spotify rate limit — retry in Ns` and the button label `Retry in Ns`
until 0 s, then shows `Spotify rate limit — retry now` and `Retry`. A click
during the countdown is a no-op. `scripts/rate-limit-check.sh` runs an
always-429 server with `Retry-After: 59` for 71 s and checks that the request
count stays 1–2 and that no secondary requests fire. `scripts/slow-server-check.sh`
still checks route-scoped loading and UI frame time.

## Strand s22: split Web API and streaming OAuth

Since about 22 Dec 2026, Spotify returns a permanent fake 429 with
`Retry-After` ~30-60 s for the desktop client id
`65b708073fc0480ea92a077233ca87bd` on `api.spotify.com`. Waiting cannot clear
it. The same token still works on streaming/spclient paths. Spline's earlier
single token used that client id for both paths, so every Web API call stayed
rate-limited.

Spline now separates the two OAuth clients. The Web API client defaults to the
NCSPOT id `d420a117a32841c2b3474932e49fb54b` with redirect
`http://127.0.0.1:8989/ncspot_login` and a Web API scope set without
`user-personalized`. The streaming client keeps `65b708...` with redirect
`http://127.0.0.1:8989/login`. Tokens are stored under separate keys:
`spotify.web.token` for Web API and `spotify.oauth.token` for streaming. `Token`
now stores `client_id` and `redirect_uri` (serde defaults) so each refresh
uses the client id that minted it.

An old token under `spotify.oauth.token` with no client id migrates to the
streaming token. Spline keeps playback credentials and adds streaming
metadata. The app still needs a Web API token, so the user signs in again.
A Web API token with a missing or blocked client id is never sent to
`api.spotify.com`; Spline moves it to the streaming slot only when that slot
is empty. The Web API returns a clear "log in again" error when its token is
missing, and a fatal refresh records an `auth_error` event.

One Connect Spotify action runs the combined login. When streaming is enabled
and its token is missing, the browser opens the streaming `/login` flow first,
then the Web API `/ncspot_login` flow. The loopback listener accepts both
paths on the same port. On upgrade only the Web API flow runs. Login cancel
clears pending flow state. Logout clears both tokens and all session caches.
The gate help text tells the user to sign in again after update. The required
release wording is "v0.2.4 requires re-login because the old client ID is
blocked by Spotify. Your playback sign-in is kept; sign in once to reconnect
Web API."

Tests cover legacy migration, blocked client id rejection, separate
login/refresh client ids and redirects, authorize URLs, callback paths,
combined and upgrade flows against a local OAuth server, cancel pending
clear, and Web API refresh failure that keeps the streaming token. The
rate-limit and slow-server scripts now seed both a Web API token and a legacy
streaming token. Live browser login is not tested in this sandbox.

## Strand s22 follow-up: macOS callback race and pending login cleanup

On macOS/BSD, a socket accepted from a nonblocking listener can inherit
`O_NONBLOCK`. `wait_for_callback_cancellable` now sets each accepted stream
back to blocking before reading. The browser callback request can also arrive
in pieces or late, so `read_request_target` reads in a loop until the end of
the HTTP headers (`\r\n\r\n` or `\n\n`) or a 5 s deadline (16 KiB cap) instead
of a single read. Retriable `Interrupted` errors are ignored.

`AuthManager` clears pending login state at the start of the login flow, so a
bind or config error never leaves stale pending state. Callback and login
tests use ephemeral ports, synchronous request writes, and a wait helper; they
no longer share fixed port 8989 or depend on timing. The v0.2.4 re-login
requirement remains in force.

## Strand s23: search backdrop, remote covers, playlist parse

Search no longer washes out or hides the shell. The shell keeps full opacity
while the search overlay is open; the overlay paints the cached blurred shell
copy (the rail stays sharp) behind a translucent `black/20` dim, then paints
only the opaque search bar and results island. `prepare_blur` now captures a
search key from `search_opened_at`, theme mode, and viewport size, and the
overlay waits one frame for that capture like dialogs and profile. The
backdrop key and blur helper have unit tests.

`crates/spline-app/src/covers.rs` now loads remote http/https art on a
bounded pool of four worker threads with one in-flight load per URL. Workers
follow redirects, send a Spline user agent and no auth headers, cap responses
at 8 MiB, decode PNG/JPEG/WebP with `image`, resize to a 512 px maximum side,
and write a bounded PNG disk cache (128 files, 32 MiB) under
`$XDG_CACHE_HOME/spline/covers` (`SPLINE_COVER_CACHE` override). Results return
to the UI thread through a channel; `CoverCache::pump` uploads textures on the
UI thread and calls `ctx.request_repaint`. Failures store a placeholder once
and never retry every frame. Raster `data:image/png|jpeg|webp;base64,...` URIs
decode synchronously; SVG data URIs and local `file://` paths keep their
existing paths. Tests use a local HTTP server for async fetch, redirect,
user-agent, memory/disk hits, failure caching, raster data URI, and large
image resize.

The Web API now parses playlist pages that contain both legacy `tracks` and
new `items` keys without serde's duplicate-field error. `WirePlaylist` keeps
both fields separate and chooses the populated page (legacy `tracks` first,
new `items` fallback). Regression tests cover tracks-only, items-only, and
both-present payloads plus all library tab results.


## Strand s24 playback and search notes

`RealBackend::play_uri` plays through the local librespot engine when streaming
is enabled: it resolves context track URIs and a start index, sends
`play_queue` to the engine command channel, and seeds the local player/queue
state. Local controls dispatch engine commands while the engine runs; Web API
device commands stay on the remote-only path. The engine checks audio output
and catches panics so startup failures return an error instead of crashing.
Library wire parsing treats JSON null arrays as empty. Track search uses the
internal `searchDesktop` query with a 60 second cache; other filters use the
Web API.

Strand s25 follow-up: the search input is vertically centered and keeps a
persistent focus request (shortcut refocus; blur frame handled), debounce is
160 ms, previous results stay visible, and `WorkerBackend` runs one coalesced
latest-wins search with priority and skips stale jobs. Track search uses
internal `searchDesktop` with a 60 s cache and token reuse;
`SPLINE_INTERNAL_SEARCH=0` forces Web API search. Left-rail playlists load on
every route from cached/partial library data with wheel+inertia scrolling and
placeholder covers. An in-flight search request cannot be cancelled.

## Strand s26: safe audio sink and all-filter search

The streaming engine opens exactly one rodio/cpal output stream through
`audio_output::open_default_output`. That helper uses only
`OutputStreamBuilder::from_device` and `open_stream` with the device default
config. It avoids cpal 0.16's CoreAudio `supported_output_configs` scan and
the librespot fork rodio backend's `create_sink().unwrap()`. There is no
preflight probe and no open-then-drop path. The `SplineSink` wrapper owns the
`OutputStream` on the player thread for the engine lifetime; a sink-open
failure or panic is reported through a channel and becomes a clear engine
start error. Local file playback shares the same opener.

`RealBackend::search_page` uses one internal `searchDesktop` request for all
non-user filters when a first-party user web token is available. Without the
user token it uses Web API `/search` with the user OAuth token, so normal
search does not depend on an anonymous shared token. The response maps every
search section, and users still route to internal `searchUsers`. Results are
cached for 60 seconds. A 429 stops without Web API fallback and keeps the
rate-limit gate armed; a rejected cookie has a 30 s cooldown; token fallback
runs only after HTTP 400.
