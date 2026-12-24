# Spline real Spotify backend (strand s3)

This document describes the real backend in `spline-core`. The backend is
UI-agnostic and implements the same `Backend` trait as `MockBackend`.

## Module map

```
crates/spline-core/src/backend/real.rs      RealBackend: trait methods, caches, tick loop
crates/spline-core/src/spotify/mod.rs       module exports
crates/spline-core/src/spotify/config.rs    endpoints, scopes, env overrides
crates/spline-core/src/spotify/error.rs     typed SpotifyError
crates/spline-core/src/spotify/auth.rs      OAuth 2.0 PKCE, loopback redirect, refresh, events
crates/spline-core/src/spotify/http.rs      blocking reqwest API client, 401/429 handling
crates/spline-core/src/spotify/api.rs       Web API endpoints and model mapping
crates/spline-core/src/spotify/lyrics.rs    LRCLIB, Lyrics.ovh, NetEase, Apple Music parsers/fetchers
crates/spline-core/src/spotify/streaming.rs librespot Connect + rodio/cpal player + DSP sink (feature `streaming`)
crates/spline-core/src/dsp.rs               pure PCM DSP: 6-band EQ, RMS limiter, speed resampler
crates/spline-core/src/local.rs             local folder scan (walkdir + symphonia tags/duration/cover)
```

## Features and build

`crates/spline-core/Cargo.toml`:

```
[features]
default = ["mock", "streaming"]
mock = []
streaming = ["dep:librespot-core", "dep:librespot-playback", "dep:librespot-connect", "dep:tokio"]
```

- The Web API client, OAuth auth, and lyrics providers are always compiled.
  There is no separate `real` feature; `SPLINE_BACKEND=real` selects the real
  backend at runtime.
- The integrated player uses the librespot fork crates
  `spotify-player-librespot-*` 0.8.1 with the `rodio-backend` (rodio/cpal/ALSA
  on Linux). It is gated by the `streaming` feature.
- Headless CI without ALSA development headers can build and test with
  `cargo test --no-default-features --features mock`. Streaming is off then;
  playback controls use the Spotify Web API against an active Connect device.
- `SPLINE_SPOTIFY_STREAMING=0` disables the integrated player at runtime but
  keeps the Web API remote control path.

## Authentication (OAuth 2.0 PKCE)

Flow: Authorization Code with PKCE, S256 challenge, `state` parameter, local
loopback HTTP redirect, browser opened with the `open` crate. The loopback
server ignores stray requests (favicon, prefetch) and rejects a mismatched
`state` or an `error` callback.

- Default client id: `65b708073fc0480ea92a077233ca87bd` (public PKCE client
  from the reference player). Override with `SPLINE_SPOTIFY_CLIENT_ID`.
- Default redirect URI: `http://127.0.0.1:8989/login`. A custom Spotify
  Developer app must register this exact URI, or set `SPLINE_SPOTIFY_REDIRECT_URI`
  to one you registered on that app.
- Scopes: Connect/playback state, streaming/app-remote-control, private and
  collaborative playlist read, playlist read/write, follow read/write, library
  read/write, top/recently played, user profile/email/personalized.
- Token JSON (`access_token`, `token_type`, `refresh_token`, `scope`,
  `expires_at` unix seconds) is stored under key `spotify.oauth.token` in the
  `SecretStore` abstraction. The default store is
  `$XDG_CONFIG_HOME/spline/secure-store.json` (or `~/.config/spline/secure-store.json`),
  opened with mode 0600. Override the path with `SPLINE_SPOTIFY_STORE`.
- Refresh runs 60 seconds before expiry, and again once on an API 401. A
  refresh response without `refresh_token` keeps the old refresh token.
  `invalid_grant`/`invalid_client` clears the token and records an `auth_error`
  event.
- Logout deletes the stored token, shuts down the integrated player, clears
  session caches, and records a `logout` event.
- Auth events (`login`, `logout`, `token_refreshed`, `auth_error`) are kept in
  memory (last 50) and exposed through `Backend::auth_events`.

Environment overrides (`SpotifyConfig::from_env`):

| Variable | Field |
| --- | --- |
| `SPLINE_SPOTIFY_CLIENT_ID` | `client_id` |
| `SPLINE_SPOTIFY_REDIRECT_URI` | `redirect_uri` |
| `SPLINE_SPOTIFY_AUTHORIZE_URL` | `authorize_url` |
| `SPLINE_SPOTIFY_TOKEN_URL` | `token_url` |
| `SPLINE_SPOTIFY_API_BASE` | `api_base` |
| `SPLINE_SPOTIFY_MARKET` | `market` (default `US`) |
| `SPLINE_SPOTIFY_DEVICE_NAME` | `device_name` (default `Spline`) |
| `SPLINE_SPOTIFY_STREAMING` | `enable_streaming` (`0`/`false`/`off` disables) |
| `SPLINE_SPOTIFY_LRCLIB_BASE` | `lrclib_base` |
| `SPLINE_SPOTIFY_LYRICS_OVH_BASE` | `lyrics_ovh_base` |
| `SPLINE_SPOTIFY_NETEASE_BASE` | `netease_base` |
| `SPLINE_SPOTIFY_ITUNES_BASE` | `itunes_base` |
| `SPLINE_SPOTIFY_LYRICAL_BASE` | `lyrical_base` |
| `SPLINE_SPOTIFY_STORE` | secret store file path |

## Web API client

`ApiClient` (`spotify/http.rs`, `spotify/api.rs`) uses blocking `reqwest` with
rustls. It adds bearer auth, handles 401 by refreshing once and retrying, and
handles 429 by reading `Retry-After` seconds (capped at 30 s, up to 3 retries).
Exhausted retries return `SpotifyError::RateLimited`. Errors are typed:
`NotConfigured`, `Auth`, `Api { status, message }`, `RateLimited`,
`Transport`, `Parse`, `Unsupported`, `Playback`. `NotConfigured` displays as
`not configured: ...` so the unauthenticated UI message is unchanged.

Implemented endpoints:

- Profile: `GET /me`.
- Library: `GET /me/tracks` (paged), `GET /me/albums` (paged),
  `GET /me/playlists` (paged), `GET /me/following?type=artist` (paged nested
  paging). Save/remove actions use the current unified library endpoint
  `PUT/DELETE /me/library?uris=...` for tracks, albums, artists, playlists,
  shows (`spotify:show:`), episodes (`spotify:episode:`), and audiobooks
  (`spotify:audiobook:`).
- Playlists: `GET /playlists/{id}`, `POST /me/playlists` (the
  `/users/{me}/playlists` endpoint was removed in Feb 2026), `PUT
  /playlists/{id}` for name, description, and visibility, add `POST
  /playlists/{id}/items`, remove `DELETE /playlists/{id}/items` with body
  `{"items":[{"uri": ..., "positions": [...]}]}` (the Feb 2026 field name),
  reorder `PUT /playlists/{id}/items` (`range_start`, `insert_before = to + 1`
  when moving down, `range_length = 1`).
- Catalog: `GET /albums/{id}` (disc grouping when more than one disc),
  `GET /artists/{id}`, `GET /artists/{id}/top-tracks`,
  `GET /artists/{id}/albums`, `GET /tracks/{id}` (404 maps to `Ok(None)`).
- Search: `GET /search` with types mapped from the UI filter
  (`songs`/`tracks` -> `track`; `artists`, `albums`, `playlists`; `shows`,
  `episodes`, `audiobooks` with `show`/`episode`/`audiobook`/`podcasts`
  aliases). `all` requests `track,artist,album,playlist,show,episode,audiobook`.
  The removed `user` type is never sent: the `users`/`user` filter returns no
  request and an empty result with a `partial_warning` ("Spotify Web API does
  not support user search."). `search_page(query, filter, offset, limit)`
  pages with `offset`/`limit`; the limit is clamped to 1..=10 (Feb 2026 Web
  API maximum; `search()` defaults to 10).
- Home: `GET /me/player/recently-played?limit=50`, saved albums, and user
  playlists. Mixes are the first three owned playlists; shelves are
  `recently-played`, `saved-albums`, `your-playlists`. If an endpoint fails,
  that section is empty instead of hiding the whole home screen.
- Playback: `GET /me/player`, `PUT /me/player/play`, `PUT /me/player/pause`,
  `POST /me/player/next`, `POST /me/player/previous`, `PUT /me/player/seek`,
  `PUT /me/player/volume`, `PUT /me/player/shuffle`, `PUT /me/player/repeat`,
  `GET /me/player/queue`, `POST /me/player/queue`, `GET /me/player/devices`,
  `PUT /me/player` (transfer).
- Liked songs: the synthetic playlist keeps id `liked` and URI
  `spotify:collection:tracks`; play sends the saved track URIs.
- Podcasts/shows/episodes (strand s7): `GET /shows/{id}?market=`,
  `GET /shows/{id}/episodes?market=&offset=&limit=` (limit clamped to 1..=50),
  `GET /episodes/{id}?market=`, `GET /me/shows` (paged),
  save/remove show and episode with `PUT/DELETE /me/library?uris=spotify:show:{id}`
  and `spotify:episode:{id}`, search types `show` and `episode`. Models
  map `resume_point.fully_played`/`resume_position_ms` to `Episode.is_played`
  and `Episode.resume_position_ms`; `release_date` also maps to epoch ms.
- Audiobooks/chapters (strand s7): `GET /audiobooks/{id}?market=`,
  `GET /audiobooks/{id}/chapters?market=&offset=&limit=` (limit clamped to
  1..=50), `GET /me/audiobooks` (paged), save/remove with
  `PUT/DELETE /me/library?uris=spotify:audiobook:{id}`, search type
  `audiobook`.
- Playlist management (strand s7): cover upload
  `PUT /playlists/{id}/images` with body `{"image": base64}` (JPEG only,
  validated before request, max 256 KiB); visibility
  `PUT /playlists/{id}` with body `{"public": bool}`; delete removes the
  playlist with `DELETE /me/library?uris=spotify:playlist:{id}` (the Web API
  has no true delete for owned playlists); import resolves a pasted
  Spotify playlist/album/track link or URI and adds its track URIs with
  `POST /playlists/{id}/items`.

`RealBackend::tick` polls `/me/player` at most once per second (remote mode) or
every five seconds (integrated player), advances progress locally between
polls, updates auth state from librespot events, and refreshes the queue every
five seconds after the first fetch. `player_state` is a cached read; the app
calls `tick` first each frame.

## Integrated playback (feature `streaming`)

`spotify/streaming.rs` starts a background thread with a tokio runtime. It
creates a librespot `Session` with `Credentials::with_access_token` from the
OAuth token, a `SoftMixer`, a `Player` with `rodio-backend`, and a
`Spirc` Connect device (device type `Computer`, name from config). Player
events update a shared snapshot: `Playing`, `Paused`, `Loading`, `Seeked`,
`PositionChanged`, `PositionCorrection`, `TrackChanged`, `VolumeChanged`,
`SessionConnected`, `SessionDisconnected`, `Stopped`, `EndOfTrack`,
`Unavailable`. `RealBackend::tick` applies new events as `player_changed` and
resolves a new track URI through `GET /tracks/{id}`.

On the first `play_uri`, the backend starts the engine, gets the librespot
`device_id`, calls `PUT /me/player` to transfer playback to it, then sends the
play request with `device_id`. Controls use the Web API with that device id,
so Spotify clients can also remote-control the Spline Connect device.

Episode, chapter, show, and audiobook URIs are sent to the Web API the same
way tracks are: a single episode/chapter sends `uris` (or `context_uri` with
`offset.uri` when a context is given); `spotify:show:` and
`spotify:audiobook:` send `context_uri`. The mock backend maps episodes and
chapters to synthetic `Track` values so playback state and queue stay typed.

### Real DSP chain (strand s7, feature `streaming`)

`DspSink` wraps the selected librespot audio backend and applies
`crate::dsp::DspChain` to every decoded stereo `f64` packet before the sink:
6-band peaking EQ at 60/150/400/1000/2400/15000 Hz (-12..+12 dB), linear
interpolation speed resampler 0.5..3.5x, and an RMS normalizer with a peak
limiter. Settings are validated/clamped (`AudioSettings::validated`) and
pushed live to the running chain through `StreamingEngine::set_audio_settings`.

- `gapless` is passed to librespot `PlayerConfig.gapless` at engine start.
- `playback_speed` changes the resampling ratio. It does NOT preserve pitch:
  speeding up raises pitch and lowers duration; slowing down lowers pitch and
  raises duration. True time-stretch without pitch shift is not implemented.
- `normalize_volume` uses the Spline RMS/limiter DSP (target -20 dBFS, ceiling
  -1 dBFS). librespot's own normalisation is disabled to avoid double gain.
- Crossfade is deliberately NOT in `AudioSettings`: librespot plays one track
  at a time and exposes no overlapping stream or next-track cue, so a
  crossfade setting would be a fake switch. No crossfade field exists.
- EQ band and speed math are unit tested with synthetic PCM; audible output
  on a real device remains LIVE-UNTESTED.

### Audio cache path (strand s7)

`Backend::get_cache_path`/`set_cache_path` persist the optional folder under
secret-store key `spline.audio.cache_path`. On engine start the backend
passes `Cache::new(None, None, Some(dir), Some(5 GiB))` to `Session::new`, so
librespot stores encrypted audio files there. Changing the path stops the
running engine; the new folder applies on the next play request.

What the cache does: librespot reuses cached encrypted audio files when the
same file is needed again, and evicts the oldest files above 5 GiB.
What it does NOT do: Spline still needs a valid OAuth token, a network session,
and Web API metadata/playback commands. There is no Offline Mode, no download
status, and no user-visible download management. Spline makes no claim that
tracks play with the network off. Only Spotify-permitted encrypted librespot
audio is cached; nothing is exported or decrypted.

### Local folder scan (strand s7)

`local::scan_folder` walks the chosen folder with `walkdir`, supports `.mp3`,
`.flac`, `.ogg`, `.oga`, and reads tags/duration/cover with `symphonia`.
Tracks get stable `file://` URIs, `is_local: true`, `is_playable: true`, and
title/artist/album fallbacks from the filename when tags are absent. Embedded
front-cover art becomes a `data:` URL. Files that cannot be probed are skipped.
Limited to paths visible to the process; no watch mode and no m4a/aac/wav
support (only the compiled symphonia codecs are enabled).

## Lyrics

Providers (id, label): `lrclib` (LRCLIB), `netease` (`NetEase`), `apple-music`
(Apple Music), `lyrics-ovh` (Lyrics.ovh). They are listed in
`lyrics_providers()` and `HomeData::source_choices`.

- LRCLIB: exact `GET /get` then search `GET /search`, matching title/artist
  coverage and duration (<= 12 s), preferring word-synced records. Parses
  `lyricsfile` YAML words, LRC synced lines (repeated timestamps supported),
  plain lines, and instrumentals. Sends the `Lrclib-Client` header.
- NetEase: search then lyric; parses YRC word timing and LRC fallback.
- Apple Music: iTunes search then Lyrical proxy; parses enhanced LRC word tags,
  LRC, and plain fallback.
- Lyrics.ovh: plain text fallback.
- Auto mode fetches all four concurrently, ranks word > line > plain, and
  breaks ties by provider order (`lrclib`, `netease`, `apple-music`,
  `lyrics-ovh`). `availableProviders` lists the usable text providers.
  Instrumental/none/error results match the mock `Lyrics.type` values.
- Local tracks return `none`. Unknown provider ids return `error` with the
  provider list. `report_lyrics` validates the description and keeps the report
  in memory; no provider exposes a public report endpoint.

## Trait additions and mock parity

New default methods on `Backend` (backward compatible for existing callers):

- `search_page(query, filter, offset, limit)` — defaults to `search`.
- `devices()` -> `Vec<Device>`.
- `transfer_playback(device_id, play)`.
- `recently_played()` -> `Vec<Track>`.
- `auth_status()` -> `AuthStatus`.
- `auth_events()` -> `Vec<AuthEvent>`.
- `login()` / `logout()`.
- Strand s7: `search_shows`, `search_episodes`, `search_audiobooks`
  (default to `search_page`), `show_details`, `show_episodes`, `episode`,
  `saved_shows`, `save_show`, `remove_show`, `audiobook`,
  `audiobook_details`, `audiobook_chapters`, `saved_audiobooks`,
  `save_audiobook`, `remove_audiobook`, `playlist_set_cover`,
  `playlist_set_visibility`, `playlist_delete`, `playlist_import`,
  `local_scan(folder)`, `get_audio_settings`, `set_audio_settings`,
  `get_cache_path`, `set_cache_path`.

`MockBackend` implements all of them: fixture devices
(`Spline Desktop` active, `Living Room Speaker`, `Alex's Phone`), transfer
validation, recently played (8 unique tracks), auth login/logout state and
events, search paging, and fixture artists/albums/local files.

New models: `Device`, `AuthStatus`, `AuthEvent` in `models.rs` (camelCase
serde). `Device.kind` serializes as `"type"` to match Spotify and the
frontend wire shape.

## Honest limitations and untested live behavior

The following cannot be verified without a Premium Spotify account and a real
audio output device. They are marked **LIVE-UNTESTED** and should be checked
manually before release:

1. **Interactive OAuth login in a browser** (`login()` / `login_interactive`):
   opening the browser, waiting for the real redirect, and exchanging the code.
   The callback parsing, PKCE vector, exchange, and refresh are unit/integration
   tested; the real Spotify consent screen is **LIVE-UNTESTED**.
2. **Real Web API responses against api.spotify.com**: mapping is tested against
   captured-shape fixtures on a local server; live market restrictions,
   relinking, and pagination shapes are **LIVE-UNTESTED**.
3. **Integrated audio playback** (librespot Connect, rodio/cpal output, track
   audio, Connect transfer, remote control from the Spotify app): code compiles
   and links with the streaming feature; actual audio and Connect session are
   **LIVE-UNTESTED**.
4. **Unified `/me/library` save/remove** and `/playlists/{id}/items` playlist
   mutations follow the December 2026 Web API reference; live responses are
   **LIVE-UNTESTED**.
5. **Home shelves** use recently played, saved albums, and user playlists; a
   live account's section mix is **LIVE-UNTESTED**.
6. **Lyrics network fetches** to LRCLIB, NetEase, Apple Music proxy, and
   Lyrics.ovh are tested against local mock responses; live availability,
   rate limits, and matching quality are **LIVE-UNTESTED**.
7. **Local files**: the Web API has no endpoint to list a device's local
   library. Spline returns local tracks from Spotify `is_local: true` payloads
   and now also scans a folder locally with `local_scan`. Playback of scanned
   `file://` tracks through Spotify is not wired to librespot local files; the
   scan returns playable metadata entries and the codec/tag mapping is tested
   with generated MP3 files, but audible local-file playback is
   LIVE-UNTESTED. Symphonia is built with mp3/flac/vorbis/ogg only.

Known unsupported operations (return a clear `spotify unsupported` error):

- `queue_remove`, `queue_reorder`, `queue_undo_remove`: the Web API has no
  queue mutation endpoints.
- `start_blend`: returns `started: false` with a message; Spotify has no public
  Blend creation endpoint.
- `queue_state` reports `previous: []`, `can_reorder: false`,
  `can_undo_remove: false`.

## Non-blocking login and auth gate (strand s5)

The app starts on the real backend by default. Without a stored token it
shows the sign-in gate. `Backend::login_start` spawns the OAuth PKCE flow in a
background thread; `Backend::login_poll` returns `Idle`, `Pending`, `Succeeded`,
`Failed(message)`, or `Cancelled`, and `Backend::login_cancel` sets the cancel
flag checked by the loopback callback wait. Errors show the exact message in
the gate (client id/redirect URI configuration, `invalid_grant`, network,
timeout). Auth events with `kind = "auth_error"` update the gate error and the
session returns to the gate when the token is cleared. `Backend::logout` from
Settings > Account or Profile deletes the token and returns to the gate.

Mock mode is opt-in: `SPLINE_BACKEND=mock`, `SPLINE_DEMO=1`, or `--demo`. Add
`SPLINE_MOCK_SIGNED_OUT=1` to start the mock backend signed out and test the
gate. `SPLINE_GATE_ERROR` and `SPLINE_GATE_WAITING=1` (with mock signed out)
set gate screenshot states.

`Backend::library_result` returns errors instead of an empty library so the
library page can show an inline error with Retry. Snapshot data is cached for
4 seconds and invalidated by actions.

## Manual live verification steps (Premium account; LIVE-UNTESTED)

1. Create a Spotify app in the developer dashboard. Add
   `http://127.0.0.1:8989/login` as a redirect URI. Set
   `SPLINE_SPOTIFY_CLIENT_ID` (and optionally `SPLINE_SPOTIFY_REDIRECT_URI`).
2. Run `cargo run -p spline-app` (real backend is the default; `--demo` or
   `SPLINE_BACKEND=mock` selects the demo library). The sign-in gate appears.
   Choose Connect Spotify. The browser opens the Spotify consent page.
   Approve all scopes. Confirm the UI stays responsive and Cancel stops the
   wait.
3. Check the token file is created with mode 0600 and `auth_status()` shows
   `authenticated: true`, your name, and `premium`. Confirm Home, Library, and
   Profile load after sign-in.
4. Check `profile()`, `home()`, `search("test", "all")`, an album, an artist,
   a playlist, liked songs, saved albums, followed artists, and local files
   (if you have local tracks in saved items).
5. Click play on a playlist. Confirm the Spline device appears in Spotify
   Connect, audio plays from the default output device, progress moves, and
   pause/next/previous/seek/volume/shuffle/repeat work. Control Spline from the
   Spotify app and confirm `tick` picks up the state change.
6. With `SPLINE_SPOTIFY_STREAMING=0`, confirm the app controls another active
   Spotify device through the Web API.
7. Read lyrics for a word-synced track, a line-synced track, and a plain track.
8. Call logout. Confirm the token file key is removed, playback stops, and the
   auth event log has `logout`.
9. Let the token expire (or shorten `expires_at` in the store) and confirm API
   calls refresh and continue; revoke the app and confirm an `auth_error` event
   and that the gate returns with the error.
10. Use Settings > Account or Profile > Sign out. Confirm the gate returns
   and the token key is gone.

## Automated tests

Run from `app/`:

```
export RUSTUP_HOME=/root/.rustup CARGO_HOME=/root/.cargo PATH=/root/.cargo/bin:$PATH
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release
```

Test coverage without live credentials:

- Unit tests: PKCE RFC vector, authorize URL, callback parsing/state checks,
  token expiry skew, Retry-After parsing, error body parsing, LRC/enhanced/
  NetEase/lyricsfile parsers, LRCLIB record selection, playback mapping,
  RFC3339 parsing, trade helpers.
- `tests/spotify_tests.rs` (local HTTP server): OAuth exchange and login event,
  expired-token refresh preserving refresh token, 401 refresh+retry, refresh
  failure auth error, 429 retry/exhaustion, typed API errors, saved-tracks
  paging via `next`, search mapping and paging, library mapping + local files,
  playlist CRUD and mutation bodies, album/artist/track mapping and discs,
  devices/transfer/queue/playback controls, profile/home/recently played, tick
  interpolation and context name resolution, unauthenticated errors, logout,
  LRCLIB/NetEase/Apple/Lyrics.ovh HTTP flows and provider ranking.
- `tests/backend_extended_tests.rs`: mock parity for devices, transfer,
  recently played, search paging, auth status/events, realistic fixtures, and
  serde round-trips for new models.
- Existing `tests/backend_tests.rs`: unchanged mock behavior and the real stub
  "not configured" contract.


## Strand s7 additions: tests and live-untested list

New test file `tests/parity_tests.rs` covers:

- Local HTTP mock for shows/episodes/saved shows, audiobooks/chapters/saved
  audiobooks, extended search filters + limit clamp + paging, playlist cover
  upload validation/body, visibility PUT body, `items` remove body, library
  save/remove URIs for shows/episodes/audiobooks, delete through `/me/library`,
  and link/URI import for playlist/album/track (including invalid links and
  expired/oversized/non-JPEG cover rejection).
- `parse_spotify_reference` for URIs, legacy user playlist URIs, and
  `open.spotify.com` URLs with locale prefixes/query strings.
- Local scan with generated MP3 files (ID3v2 title/artist/album + APIC cover,
  untagged fallback, ignored non-audio files, missing folder error) through
  both mock and real backends.
- Audio settings and cache path persistence through `MemorySecretStore` and
  `FileSecretStore`, clamping of EQ/speed, and cache path reload/clear.
- Mock parity for shows/episodes/audiobooks, playlist cover/visibility/delete/
  import, episode/show/audiobook playback contexts, audio settings, cache path,
  and local scan.
- Serde camelCase round-trips for all new models.
- DSP math in `dsp::tests` and `parity_tests.rs` (biquad coefficients,
  peaking gain, 6-band EQ, RMS normalizer/limiter, speed resampler scaling and
  interpolation, full chain).

`cargo test -p spline-core` and `cargo test -p spline-core
--no-default-features --features mock` pass. Commands checked from `app/`:
`cargo fmt --check`; `cargo clippy -p spline-core --all-targets -- -D warnings`
with default features and with `--no-default-features --features mock`;
`cargo build --release -p spline-core`.

LIVE-UNTESTED (strand s7 additions):

1. Real `GET /shows/*`, `/episodes/*`, `/audiobooks/*`, saved-list reads
   (`GET /me/shows`, `GET /me/audiobooks`), `/me/library` save/remove for
   show/episode/audiobook URIs, and search types show/episode/audiobook against
   a live Premium account and market.
2. Episode/chapter/show/audiobook playback through librespot Connect and the
   playback payload mapping for episode items.
3. `PUT /playlists/{id}` visibility, `DELETE /playlists/{id}/items` with
   `items`, and `PUT /playlists/{id}/images` cover upload on live Spotify
   (response codes and cover refresh timing).
4. Playlist delete semantics: removing an owned playlist only unfollows it from
   the library; the playlist and its URI remain on Spotify. Import of a
   playlist/album/track link resolves with normal market restrictions.
5. DSP audio quality on real output hardware (EQ response, RMS normalizer
   behavior, speed resampling artifacts), gapless transitions, and live DspSink
   packet behavior. Crossfade is not offered.
6. Audio cache reuse after restart and eviction behavior with a real Spotify
   session; offline playback is not claimed.
7. Local folder scan tag edge cases on real files (multi-value tags, unusual
   Ogg/FLAC covers, very long files).

Honest API limits added in strand s7:

- Playlist cover: JPEG only, max 256 KiB; base64 body.
- Show episodes and audiobook chapters: `limit` clamped to 1..=50.
- Search: `limit` clamped to 1..=10; `all` requests `track,artist,album,
  playlist,show,episode,audiobook`; `user` is never requested and the Users
  filter shows an honest partial warning.
- Playlist delete is unfollow/remove-from-library only; no public endpoint
  deletes a playlist owned by the user.
- Queue mutations stay unsupported (`queue_remove`, `queue_reorder`,
  `queue_undo_remove`); `queue_add("next")` and `queue_add("end")` both call
  `POST /me/player/queue` because the Web API only appends. The real cache
  does not fake a local queue.
- Crossfade is not available in the librespot single-track player.

## UI coverage of every Backend method (strand s5)

| Method group | UI entry point |
| --- | --- |
| `player_state`, play, pause, toggle_play, next, back, seek, set_volume, toggle_mute, set_shuffle, set_repeat, progress_ms, duration_ms | Player bar, fullscreen player, keyboard shortcuts |
| `is_liked`, `set_liked`, save_track, remove_track | Like button, track context menu, track row heart |
| `play_uri` | Track rows, cards, hero Play/Shuffle, queue rows, context menus, search results, local files, recently played |
| `queue_state`, queue_add | Queue drawer, queue toggle, Add to queue, Play next, Add to queue buttons |
| `queue_remove`, `queue_reorder`, `queue_undo_remove` | Hidden when `can_undo_remove` / `can_reorder` is false; toast shows real error if backend refuses |
| `library_result` | Library page with inline error + Retry |
| `save_album`, `remove_album`, `is_saved` | Album context menu, album page More menu (Save to library / Remove) |
| `follow_artist`, `unfollow_artist` | Artist page Follow button, artist context menu |
| `playlist_get` | Playlist / Liked pages, edit dialogs, mix covers |
| `playlist_create` | Create playlist dialog, Library Create playlist, Add to playlist > New playlist |
| `playlist_update_details` | Inline playlist title edit, Edit details dialog |
| `playlist_add_tracks` | Add to playlist dialog, track context menu |
| `playlist_remove_tracks` | Remove from playlist confirm, playlist row menu |
| `playlist_reorder` | Track context menu Move up / Move down in playlist pages |
| `playlist_save`, `playlist_unsave` | Playlist context menu Save / Remove from library, Delete playlist |
| `liked_details` | Liked Songs page |
| `local_tracks` | Local Files page with inline error |
| `get_album`, `get_artist`, `get_track` | Album/Artist routes, search context menus, Default context playback |
| `home` | Home mixes and shelves |
| `start_blend` | Blend dialog; `started: false` shows the backend message and no fake success |
| `search`, `search_page` | Search overlay with 320 ms debounce, all filters, paging call |
| `search_history`, `add_search_history`, `clear_search_history` | Recent searches/items, selection records history, Clear |
| `lyrics`, `lyrics_providers`, `report_lyrics` | Fullscreen lyrics stage, provider menu, offset controls, Report lyrics dialog |
| `devices`, `transfer_playback` | Settings > Playback Audio output picker; device list errors shown inline |
| `recently_played` | Home Recently played shelf |
| `profile` | Rail avatar, Settings > Account, Profile modal (Retry on error) |
| `auth_status`, `auth_events`, `login_start`, `login_poll`, `login_cancel`, `logout` | Auth gate, Settings > Account Sign out, Profile Sign out |
| `platform_info` | Settings > About rows |
| `tick` | Main frame loop |

## Spotify desktop feature areas not in this strand

Strand s7 closed the backend gaps for podcasts, shows, episodes, audiobooks,
playlist cover/visibility/import, local folder scanning, real DSP (EQ,
normalization, speed, gapless) and the librespot audio cache folder.
Still absent in spline-core/UI (follow-up strands if full parity is required):
Browse / new releases / categories; radio, recommendations and autoplay
queues; other user profiles and following users; top artists/tracks pages
beyond profile top lists; downloads/offline mode (not possible on public Web
API); crossfade (not possible in librespot single-track player); media keys,
tray and notifications; collaborative playlist editing UI; true owned-playlist
delete (no public API).


## API contract follow-up (strand s5)

- Create playlist uses `POST /me/playlists` (the `/users/{id}/playlists`
  endpoint was removed in the Feb 2026 Web API changelog).
- Artist details try `GET /artists/{id}/top-tracks` for compatibility, but a
  404 now falls back to tracks from the artist's first album, so the artist
  page no longer fails live.
- Search requests clamp `limit` to 1..10 and the default `search()` asks for
  10; the search overlay pages with Load more (offset + 10).
- `/me` `product` and `followers` are optional; the Account UI shows
  "Not exposed by Spotify API" when Spotify omits them.
- "Add to queue" calls `queue_add(track, "end")`; "Play next" keeps `"next"`.
  The Web API queue endpoint only appends, so `Backend::queue_prepend_supported`
  returns false on the real backend, the track menu labels it "Play next (adds
  to queue end on Spotify)", and the toast says the track was queued at the end.
- Mock and real backend tests cover the new endpoint paths, search clamp,
  top-track fallback, library_result errors and non-blocking login poll/cancel.

## Strand s9 additions (local playback, episode saves, UI wiring)

### Core changes

- `crates/spline-core/src/local_player.rs`: worker-thread local audio player
  using symphonia decode inside rodio and cpal/rodio output. It supports
  play/pause/resume/seek/gain/stop/status and a decode-only file validation.
  Default feature `local-audio` enables it; without the feature the player
  returns "Local audio playback is not enabled in this build".
- `crates/spline-core/src/local.rs`: `path_from_file_uri` and
  `track_from_file_uri` decode percent-encoded `file://` URIs and reuse
  `read_track` for title/artist/album/duration/cover metadata.
- `MockBackend` and `RealBackend`: a `file://` URI or context in `play_uri`
  starts local playback. The real backend stops the librespot engine first.
  Spotify URIs stop local audio. `play`/`pause`/`toggle_play`/`seek`/
  `set_volume`/`toggle_mute` and `tick` route to the active local player.
  `next` on a local track returns an error (one file at a time). `back` seeks
  to the start. Local scan errors and unsupported file errors are strings.
- Episode library saves: `Backend::save_episode`, `remove_episode`,
  `is_episode_saved` with default errors/false. Mock stores saved episode URIs
  and reflects them in `episode`, `show_details`, and `show_episodes`. Real
  calls `PUT/DELETE /me/library?uris=spotify:episode:{id}` and keeps a session
  set.

### Tests added

- `local_playback_selection_decodes_and_rejects_unsupported_files`: generated
  MP3 reads metadata, round-trips its `file://` URI, passes decode validation,
  and invalid files return "Unsupported or unreadable local audio file" in both
  mock and real backends.
- `local_player_play_reports_output_or_starts`: starts local playback when an
  output device exists, or accepts the explicit "No audio output device" error
  on headless hosts.
- `audio_settings_json_round_trip_and_clamp`: EQ/speed clamping and camelCase
  JSON round trip.
- `mock_episode_save_and_unsave`: saved episode state reflects in show pages.
- App tests: 9 search filters and API keys, 6 library tabs, Show/Audiobook
  routes, miniplayer scene, Desktop settings defaults, dialog defaults,
  global hotkey bindings, media event mapping, and Discord presence strings.

Commands checked from `app/`:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p spline-app
```

### UI wiring covered by s9

| Backend surface | UI path |
| --- | --- |
| `search_shows`, `search_episodes`, `search_audiobooks` and paging | Search filters Shows/Episodes/Audiobooks, two-row pills, Load more, context menus |
| `show_details`, `show_episodes`, `episode`, `save_show`, `remove_show`, `save_episode`, `remove_episode` | Show page, Play latest, episode rows/menus, Save/Remove show, Library Shows tab |
| `audiobook_details`, `audiobook_chapters`, `audiobook`, `saved_audiobooks`, `save_audiobook`, `remove_audiobook` | Audiobook page, chapters, speed menu, Library Audiobooks tab |
| `saved_shows`, `saved_audiobooks` | Library All/Shows/Audiobooks entries with counts |
| `playlist_set_cover`, `playlist_set_visibility`, `playlist_delete`, `playlist_import` | Edit dialog cover picker/upload, public toggle, Delete confirm, Import tracks dialog, playlist context menu |
| `local_scan`, `local_tracks` | Local Files Choose folder/Scan, result list, scan errors, Play all/track |
| `get_audio_settings`, `set_audio_settings` | Settings > Playback EQ/normalize/speed/gapless; Audiobook speed menu; persisted on change |
| `get_cache_path`, `set_cache_path` | Settings > Playback choose/clear cache folder |
| Native integrations | Settings > Desktop toggles; media controls; track-change notifications; tray; global hotkeys; miniplayer; Discord; single instance |

### LIVE-UNTESTED (strand s9 additions)

1. Real local output through a real sound device, seek on all MP3/FLAC/Ogg
   encodings, and the exact progress timing of the local worker.
2. `PUT/DELETE /me/library` for show, episode, and audiobook URIs with a live
   Premium account.
3. MPRIS/SMTC/Now Playing event delivery, tray menu clicks, global media keys,
   and notifications on a real desktop session (this host is headless).
4. Discord Rich Presence against the Discord desktop app with a real client id.
5. Windows HWND media controls and macOS Now Playing (cfg-gated only here).

### Honest limits (strand s9)

- Local files play one at a time; the local path does not apply EQ, speed, or
  normalization. No offline download mode exists.
- Crossfade and autoplay remain absent; no fake toggles are shown.
- Playlist delete on Spotify removes the playlist from the user's library; the
  public API has no permanent delete.
- Global hotkeys use X11 on Linux only. Tray needs StatusNotifierItem and
  D-Bus. Media controls need a session bus. Discord needs
  `SPLINE_DISCORD_CLIENT_ID`.
- Single instance uses local port 47823 and is skipped by scene/screenshot
  harness settings.
- Cover upload is JPEG only, up to 256 KiB, validated by the backend. Import
  accepts playlist, album, or track links/URIs.
