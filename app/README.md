# Spline desktop (native Rust)

Spline is a native desktop music client written in Rust. It uses
`eframe`/`egui` with the `wgpu` renderer and a pure-Rust core. It has no
webview, no HTML/JS, no React and no IPC layer.

This folder is the main Spline product. See the root
[`README.md`](../README.md) for download links, platform support, CI, the
website (`site/`), the legacy Spicetify option (`src/`, `theme/`), and full
licensing. Live site: <https://spline.ennio.vip/>.

- `crates/spline-core`: models, backend trait, mock fixtures, theme parser
  (`theme/color.ini`), SVG cover rendering (resvg), storage, DSP, local folder
  scan, local file playback (symphonia + rodio/cpal), internal web-player API
  client, queue overlay, prefetch, and fade envelope.
- `crates/spline-app`: native shell (6 px inset, 56 px rail, header, page
  panel, 66 px player bar), custom painted widgets, Phosphor icons, wgpu prism
  ribbon and veil shaders, Browse/radio/user pages, Now Playing and Friend
  Activity side panels, show/audiobook pages, miniplayer viewport, dialogs,
  and optional native desktop integrations.

## Run

From the repository root:

```bash
cd app
cargo run -p spline-app            # real Spotify backend (sign-in gate)
cargo run -p spline-app -- --demo  # bundled demo library, no account
```

The release binary is `app/target/release/spline` (`spline.exe` on Windows).
On macOS, CI packages the universal binary as `Spline.app` so Finder users
open a normal app bundle and no Terminal window appears. The raw binary lives
inside the bundle at `Spline.app/Contents/MacOS/spline`.

## System dependencies

Linux needs development packages. macOS and Windows use system frameworks and
need no extra packages.

```bash
# Debian / Ubuntu
sudo apt-get install -y \
  pkg-config libssl-dev \
  libasound2-dev libdbus-1-dev \
  libgtk-3-dev libxdo-dev librsvg2-dev \
  libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev \
  libx11-dev libxcb1-dev libxcb-render0-dev libxcb-shape0-dev \
  libxcb-xfixes0-dev libudev-dev \
  xvfb libgl1-mesa-dri libegl1 libgles2
```

## Check

From the repository root:

```bash
cd app
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p spline-app
```

The test suite has 323 tests.

Headless startup smoke test (from `app/`):

```bash
xvfb-run -a -s "-screen 0 1280x800x24" env \
  SPLINE_BACKEND=mock SPLINE_DISABLE_NATIVE=1 SPLINE_EXIT_AFTER_MS=3000 \
  ./target/release/spline
```

The command must exit 0 and print `spline: first frame rendered`.

Headless screenshots:

```bash
bash scripts/screenshots.sh docs/screenshots ./target/release/spline
```

The current set has 167 PNGs in `docs/screenshots/` (165 recaptured from the
v0.5.0 release binary plus 2 harness PNGs).

**v0.2.4 requires re-login because the old client ID is blocked by Spotify. Your
playback sign-in is kept; sign in once to reconnect Web API.** v0.5.0 uses
internal Spotify endpoints for all normal operation like the official client:
librespot session login5 Bearer plus real keymaster client-token (automatic
after login/prewarm; session-first auth, sp_dc cookie only as fallback) over
spclient and pathfinder/GraphQL. Public `api.spotify.com/v1` is unreachable in
production. Library, home, search, details, records, playlists, likes,
mutations, recents, devices, and transfer use internal endpoints; endpoints
use bundle-current queries (`libraryV3`, `fetchLibraryTracks`,
`getAudiobooksMetadata`) with pagination. Liked songs serve stale cache or defer
retry on 429; playback never shows or is blocked by rate-limit text; per-host
gates drive a combined countdown and `retry_failed` recovery; engine token
refresh runs in the background with a generation guard; metadata fallbacks are
non-blocking. The automatic sp_dc paste prompt is removed; the sp_dc notice is
optional fallback; Diagnostics shows Playback session (automatic) plus separate
sp_dc cookie status; playback errors are sanitized. Limits: live Spotify
internal response shapes and persisted query hashes are untested in this
sandbox (fixtures are synthetic); check scripts do not exercise the librespot
bridge path; login still uses Spotify OAuth (`accounts.spotify.com`) for the
streaming credential; real macOS playback/Connect is untested; one sign-in
after v0.2.4 is still required if not done. v0.3.0 added persistent file
logging and Settings > Diagnostics, real librespot error text, elapsed
Connecting/Buffering seconds, and context-load retry with a 6 s timeout.

**macOS release packages are `Spline.app` inside
`spline-macos-universal.tar.gz`.** Extract, drag `Spline.app` to Applications,
and open it (no Terminal window). It is unsigned: right-click Open on first
launch, or run `xattr -dr com.apple.quarantine /Applications/Spline.app` (or
`~/Downloads/Spline.app`). Do not double-click a raw `spline` file on macOS;
Finder opens Terminal for it.

## Features

- Spotify OAuth PKCE sign-in/out with separate Web API (NCSPOT) and playback
  (librespot) clients, separate token keys, refresh, cancel, legacy token
  migration to playback, blocking callback stream with looped header reads,
  and the signed-out gate. v0.2.4 requires one Web API sign-in after update;
  your playback sign-in is kept. v0.2.5 fixed the macOS callback race and
  cleared stale pending login state on bind errors.
- Search overlay with a translucent blurred backdrop (shell stays full
  opacity, rail stays sharp, only search bar/results island are opaque),
  centered autofocused input, 160 ms debounce, visible previous results, a
  latest-wins worker queue, fixed error/no-results layout (Try again fits the
  island), and internal search: session-first auth (login5/keymaster or sp_dc
  fallback), `searchDesktop` whenever internal access exists, and Web API
  `/search` only when `SPLINE_INTERNAL_SEARCH=0`; never anonymous
  `searchDesktop`.
- v0.5.0 internal-only normal operation like the official client: librespot
  session login5 Bearer plus real keymaster client-token (automatic after
  login/prewarm; session-first auth, sp_dc cookie only as fallback) over
  spclient and pathfinder/GraphQL. Public `api.spotify.com/v1` is unreachable
  in production (`internal_only=true`); library, home, search, details,
  records, playlists, likes, mutations, recents, devices, and transfer use
  internal endpoints, with `libraryV3`, `fetchLibraryTracks`, and
  `getAudiobooksMetadata` queries and pagination. Liked songs serve stale cache
  or defer retry on 429; playback errors are sanitized and never show
  rate-limit text; per-host gates are visible to the UI with combined countdown
  and `retry_failed` recovery; engine token refresh runs in the background with
  a generation guard; metadata fallbacks are non-blocking. The automatic sp_dc
  prompt is removed; Advanced account marks sp_dc as optional fallback;
  Diagnostics shows Playback session (automatic) plus separate sp_dc status.
  `scripts/slow-server-check.sh` and `scripts/rate-limit-check.sh` stub internal
  endpoints and assert zero public Web API calls and smooth frames.
- v0.4.0 internal-first data routing for profile, Home, library (liked tracks,
  playlists, albums, artists), playlist details, track details, and search.
  Internal OAuth bearer fallback is wired from OAuth login; the sp_dc cookie
  remains the first-party web token. Per-host rate-limit gates isolate Web API,
  internal, accounts, and lyrics hosts. GET responses use a TTL cache with
  single-flight coalescing and mutation invalidation; global concurrency is
  capped at 3 with 15 ms spacing; `Retry-After` <=1 s auto-retries; HTTP logs
  show host/status and requests/sec (429 always warns; `SPLINE_LOG=debug`
  verbose). Playback stays context-only through Spirc with zero Web API calls
  at play start; a 429 defers and keeps the real librespot error.
- v0.4.0 rate-limit UX shows a live "Spotify rate limit — retry in Ns"
  countdown, auto-retries once when the hold ends, disables Retry until 0, and
  does not spam requests during the hold. A `web_cookie_hint` event shows a
  one-time toast with Open settings and an Advanced account notice with sp_dc
  paste steps.
- Left rail playlists load on every route from cached/partial library data
  with wheel + inertia scrolling and placeholder covers.
- Local librespot playback and controls (`play_uri`, play/pause/resume, next,
  back, seek, volume, shuffle, repeat, queue) through one safe rodio/cpal
  default-config audio sink (`audio_output.rs`, `SplineSink`; no preflight or
  `supported_output_configs` scan), ordered shutdown, panic guards, and clear
  errors instead of crashes. v0.2.9 loads contexts through the Spirc context
  URI (no full track-list fetch first), waits for Spirc new/spawn/activate
  with error propagation, prewarms the engine, monitors Spirc task exit, and
  shows Connecting/Buffering feedback plus a one-time real error toast. v0.3.0
  retries a failed context load with resolved tracks via `PlayQueue` and a 6 s
  timeout fallback, clears loading on unavailable/stopped/end/session
  disconnect, shows the real librespot load error for `PlayerEvent::Unavailable`
  and librespot WARN/ERROR in engine status, and shows Connecting/Buffering
  elapsed seconds.
- Settings > Diagnostics tab shows the persistent log file path
  (`spline.log`, 2 MB rotation, mirrors stderr), Open log folder, Copy log
  path, Copy recent log, playback status (state, engine, last playback error),
  Playback session (automatic), separate sp_dc web cookie status, rate-limit
  remaining, and last error source/host. Playback errors show the full real
  error in a 12 s toast with Copy error and a persistent error strip above the
  player bar with Retry, Copy error, and dismiss.
- Single-line inputs are vertically centered; vertical wheel scrolls the page,
  shelves scroll horizontally with shift+wheel, horizontal trackpad, or drag;
  settings and overlays use a blurred dimmed backdrop while the shell stays
  visible; loading states are opaque to stop content bleed.
- Null-tolerant wire parsing and resilient playlist/track/album lists (one
  bad item is skipped instead of failing the whole list).
- Home mixes and shelves, search overlay with 9 filters (All, Songs, Artists,
  Albums, Playlists, Users, Shows, Episodes, Audiobooks), history, paging
  "Load more", and result actions.
- Library with 6 tabs (All, Playlists, Albums, Artists, Shows, Audiobooks),
  grid/list views, search, counts, context menus, and empty/error states.
  Playlist pages parse both legacy `tracks` and new `items` payloads.
- Playlist CRUD, track remove/reorder, cover upload (JPEG, up to 256 KiB,
  validated by the backend), public/private visibility for owned playlists,
  delete confirmation, and track import from a pasted Spotify link or URI.
- Show pages with cover, publisher, description, Save/Remove, Play latest,
  episode list with played/resume state, release date, duration, paging, and
  episode context menus (play, save/remove episode, play next, add to queue,
  share, copy link).
- Audiobook pages with cover, author/narrator, description, Save/Remove, Play,
  chapter list, and playback speed control wired to `AudioSettings`.
- Local Files page with folder picker (rfd), Scan, found tracks
  (title/artist/album/duration), Play all, per-track play, context menus, and
  inline scan errors. File URIs play through the real local audio path
  (symphonia decode + rodio/cpal output) with play/pause, seek, volume, and
  progress. The path switches cleanly from and to the librespot Spotify
  engine.
- Settings > Playback: real 6-band equalizer (60, 150, 400, 1000, 2400,
  15000 Hz; ±12 dB; Reset flat; enable toggle), Normalize volume, Gapless,
  Playback speed (0.5x to 3.5x, pitch changes with speed), audio cache folder
  picker/clear, Pause on device change, and existing interaction/device rows.
  All audio settings and the cache path persist through the backend.
- Player bar, fullscreen player with synced/word lyrics and 4 providers,
  queue drawer, profile, shortcuts, appears tabs, toasts, menus, and tooltips.
- Browse rail entry with categories, new releases, category pages, shelves,
  paging, and Load more.
- Radio for a track, playlist recommendations shelf, Start radio and related
  artists ("Fans also like") on artist pages, and a track credits dialog.
- Public user search (Users filter), user profile pages with Follow/Unfollow,
  followed-users list, and Settings > Account account/plan card.
- Now Playing side panel: About the artist, Credits, Next in queue, On tour,
  Merch, related videos/extras. Friend Activity drawer tab with 60 s polling
  and hide/show; Blend create/join/leave dialog (needs the optional sp_dc
  cookie; Blend changes the Spotify account).
- Queue edits while the integrated engine runs: remove, reorder, undo, clear
  through a local queue overlay and best-effort Connect `set_queue`; autoplay
  toggle with queue-end autoplay; Fade in/out 0-12 s.
- Storage and offline card: encrypted cache info, Clear cache, Keep Liked
  Songs cached prefetch, offline state badge; Settings > Account > Advanced
  account has a masked optional sp_dc cookie field.

## Native desktop integrations

These are optional and degrade without errors when the system does not
support them. Set `SPLINE_DISABLE_NATIVE=1` to skip all native integrations
(tests and screenshots use it).

- OS media controls through `souvlaki`: MPRIS on Linux, SMTC on Windows, Now
  Playing on macOS. Publishes title, artist, album, duration, cover URL, and
  playback state; handles play/pause/toggle/next/previous/seek/volume/raise.
- Desktop notifications through `notify-rust` on real playing-track changes
  only (deduped). Default on. `set_application` is called once at native init
  with a `__CFBundleIdentifier` fallback so macOS does not show the
  use_default / Choose Application picker.
- System tray icon through `tray-icon` (StatusNotifierItem on Linux) with
  Play/Pause, Next, Previous, Show/Hide window, and Quit. Default on.
- Global shortcuts through `global-hotkey`: Play/Pause, Next, Previous media
  keys and Ctrl+Shift+S to show/hide (X11 on Linux). Default off.
- Miniplayer: compact always-on-top frameless egui viewport with cover, title,
  artist, transport, seek timeline, and close button. Toggle it from the
  player bar button, Settings > Desktop, or the global shortcut.
- Discord Rich Presence through `discord-rich-presence`. Default off. Needs the
  Discord desktop app and `SPLINE_DISCORD_CLIENT_ID`. It silently ignores a
  missing Discord socket.
- Single instance: a second launch forwards a show request to the running
  window and exits. Control uses local TCP port 47823. It is skipped in tests
  and scene screenshots.

## Environment variables

- `SPLINE_BACKEND=mock|real` (default real; mock is the demo backend)
- `SPLINE_DEMO=1` or `--demo` (use the mock demo library)
- `SPLINE_SPOTIFY_CLIENT_ID` (override the Web API default NCSPOT client id)
- `SPLINE_SPOTIFY_REDIRECT_URI` (Web API redirect; default
  `http://127.0.0.1:8989/ncspot_login`, or `http://127.0.0.1:8989/login` when
  a custom client id is set; a custom Spotify Developer app must register this
  exact URI)
- `SPLINE_SPOTIFY_STREAMING_CLIENT_ID` (override the playback client id;
  default `65b708073fc0480ea92a077233ca87bd`)
- `SPLINE_SPOTIFY_STREAMING_REDIRECT_URI` (playback redirect; default
  `http://127.0.0.1:8989/login`)
- `SPLINE_SPOTIFY_STREAMING=0` (disable the integrated librespot player and
  use Web API remote control only)
- `SPLINE_SPOTIFY_MARKET` (market code, default `US`),
  `SPLINE_SPOTIFY_DEVICE_NAME` (Connect device name, default `Spline`)
- `SPLINE_MOCK_SIGNED_OUT=1` (start the mock backend at the sign-in gate)
- `SPLINE_GATE_ERROR`, `SPLINE_GATE_WAITING=1` (gate states)
- `SPLINE_THEME=dark|light`, `SPLINE_THEME_PATH=/path/to/color.ini`
- `SPLINE_STATE=loading|error|empty|play-loading` (mock surface states)
- `SPLINE_PLAY_ERROR=<text>` (mock playback error toast/strip state for screenshots)
- `SPLINE_SCENE=...` (scene selector; see `state.rs::parse_scene`)
- `SPLINE_QUERY`, `SPLINE_SEARCH_FILTER`, `SPLINE_LIBRARY_TAB`,
  `SPLINE_LIBRARY_VIEW`, `SPLINE_SETTINGS_TAB`, `SPLINE_SETTINGS_QUERY`,
  `SPLINE_SETTINGS_SCROLL`, `SPLINE_LOCAL_FOLDER`, `SPLINE_TOAST`,
  `SPLINE_MENU`, `SPLINE_REDUCED_MOTION`, `SPLINE_HINT_CLICKED`,
  `SPLINE_COLLECTION_SCROLL`, `SPLINE_ARTIST_SCROLL`, `SPLINE_BROWSE_SCROLL`,
  `SPLINE_USER_SCROLL`, `SPLINE_SIDE_SCROLL`, `SPLINE_BLEND_JOINED`
- `SPLINE_WINDOW_SIZE=WxH`, `SPLINE_MINI_POS=X,Y`
- `SPLINE_EFFECTS=1`, `SPLINE_DISABLE_EFFECTS=1`
- `SPLINE_DISABLE_NATIVE=1` (disable tray, media controls, notifications,
  hotkeys, Discord, single instance)
- `SPLINE_DISCORD_CLIENT_ID` (Discord application id for Rich Presence)
- `SPLINE_MULTI_INSTANCE=1`, `SPLINE_EXIT_AFTER_MS=12000`, `SPLINE_FRAME_LOG=1`
  (test harnesses and frame timing log)
- `SPLINE_LOG=debug` (tracing subscriber log level; default `info` on stderr
  and the persistent log file)
- `SPLINE_COVER_CACHE=/path/to/covers` (cover disk cache folder; default
  `$XDG_CACHE_HOME/spline/covers` or `~/.cache/spline/covers`, bounded to 128
  files and 32 MiB; failed covers stay placeholders until restart)
- `SPLINE_INTERNAL_SEARCH=0` (disable internal search and force Web API search
  with the user OAuth token; default uses internal search `searchDesktop` with
  session-first auth and a 60 s cache)
- `SPLINE_INTERNAL_BASE=/url` (internal endpoint base override for tests and
  scripts; per-service overrides are in `docs/BACKEND.md`)
- `SPLINE_INTERNAL_CACHE=/path/to/cache` (internal web bundle cache folder;
  default `$XDG_CACHE_HOME/spline/internal` or `~/.cache/spline/internal`)
- `SPLINE_SPOTIFY_STORE=/path/to/store.json` (secret store path for tests;
  default `$XDG_CONFIG_HOME/spline/secure-store.json` or
  `~/.config/spline/secure-store.json`, mode 0600)

The full `SPLINE_SPOTIFY_*_BASE` endpoint override list is in
[docs/BACKEND.md](docs/BACKEND.md).

## Honest limits

- Browse/new releases/categories, radio/playlist recommendations, related
  artists, track credits, user search/profiles, and the Now Playing panel use
  Spotify's internal web-player persisted queries. v0.5.0 uses the live
  playback session (login5/keymaster) first and sp_dc only as fallback; these
  endpoints are unofficial and can change with web-player builds or be blocked
  on some networks; errors show inline with Retry.
- Optional user web cookie (`sp_dc`): paste it in Settings > Account >
  Advanced account (masked field, never shown or logged, stored only in the
  secure store under `spotify.web.sp_dc`, cleared on sign-out). It unlocks
  Friend Activity, follow/unfollow and followed users, Blend create/join/leave,
  and account plan details. Those user-token paths are untested against
  production without a real cookie. The internal web token bundle is cached
  for 12 h under `$XDG_CACHE_HOME/spline/internal`. Private session has no
  supported API and shows a documented note, not a fake toggle. Jam is not
  implemented. Blend changes your Spotify account.
- Crossfade is Fade in/out 0-12 s implemented as a fade-through-silence
  envelope in the DSP sink, not an overlapping crossfade. Autoplay is a real
  `AudioSettings.autoplay` toggle; native context autoplay needs the user
  token, with track radio as the anonymous fallback.
- Offline streaming/downloads are not available. The encrypted audio cache
  speeds replay and can be prefetched for Liked Songs, but playback still
  needs network audio keys for every track; local files are the only
  offline-playable content. Clear cache removes encrypted files.
- Queue edits (remove/reorder/undo/clear) are wired to the backend and enabled
  by capability flags. Mock edits work; real edits depend on the engine's
  queue mirror and Connect `set_queue`, and show backend errors otherwise.
- Search "All" requests tracks, artists, albums, playlists, shows, episodes,
  and audiobooks. The Users filter uses the internal user search and pages
  through `search_users`; public Web API search never sends type=user.
  Search results page by 10.
- Play next adds the track to the end of the queue.
- Local playback plays one file at a time. The next/previous buttons show an
  error for local files. Local playback has play/pause/seek/volume/progress;
  it does not apply the EQ, speed, or normalization chain.
- Playback speed changes pitch. Pitch correction is not applied.
- The audio cache folder applies to the integrated librespot player. It is not
  an offline download store.
- Gapless applies to supported decoded tracks. Fade in/out fades through
  silence and does not overlap two tracks.
- Global shortcuts need X11 on Linux (the crate does not support Wayland).
  Tray needs a StatusNotifierItem host and a D-Bus session. Media controls
  need a working session bus. On Windows the media controls need the native
  window handle. macOS and Windows native paths are cfg-gated and compile
  checked, but unverified on this Linux host.
- Discord Rich Presence needs `SPLINE_DISCORD_CLIENT_ID`. Without it the
  toggle has no visible effect.
- Settings language is a preference; UI labels translate only in part. Live
  Spotify login, live internal writes, and librespot audio remain untested
  without Premium credentials and an audio device. See `docs/BACKEND.md`.
- v0.3.0 playback diagnostics: the persistent log and real librespot error
  text are tested with local/fake engines, not on a live macOS session. The
  root cause of the macOS `Unavailable` failure is still unconfirmed (likely a
  librespot track loader failure or the Spirc context path). Some core
  `eprintln!` lines stay on stderr only and are not written to the log file.
- v0.4.0 rate-limit changes are superseded by v0.5.0 internal-only normal
  operation. v0.5.0 limits: live Spotify response shapes for internal endpoints
  and persisted query hashes are untested in this sandbox (new fixtures are
  synthetic and handcrafted from documented shapes); the check scripts do not
  exercise the librespot bridge path; login still uses Spotify OAuth
  (`accounts.spotify.com`) for the streaming credential, not
  `api.spotify.com`; real macOS playback/Connect is still untested; one sign-in
  after v0.2.4 is still required if not done.
- Android files are unverified. See `docs/ANDROID.md`.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md),
[docs/PARITY.md](docs/PARITY.md), [docs/PARITY-FINAL.md](docs/PARITY-FINAL.md),
[docs/PARITY-AUDIT.md](docs/PARITY-AUDIT.md), [docs/BACKEND.md](docs/BACKEND.md),
[docs/INTERNAL-API.md](docs/INTERNAL-API.md), and
[docs/ANDROID.md](docs/ANDROID.md). For install steps, requirements,
troubleshooting, and what was tested, see
[`../site/INSTALL.md`](../site/INSTALL.md).

## License

Spline is MIT licensed. See [`../LICENSE`](../LICENSE). Bundled Roboto Flex
and Montserrat fonts are under SIL OFL 1.1; license files are in
[`assets/fonts/LICENSES/`](assets/fonts/LICENSES/). Third-party crate licenses
are in their Cargo package metadata (`Cargo.lock`).
