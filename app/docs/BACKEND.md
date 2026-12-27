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

Spline uses two OAuth clients. The Web API and the streaming engine have
separate tokens. Since about 22 Dec 2026, Spotify returns a permanent fake 429
("API rate limit exceeded") for the desktop client id
`65b708073fc0480ea92a077233ca87bd` on `api.spotify.com`. Spline never uses a
token for that client id on the Web API. The streaming engine still uses that
client id because Spotify does not block it on spclient/librespot paths.

Flow: Authorization Code with PKCE, S256 challenge, `state` parameter, local
loopback HTTP redirect, browser opened with the `open` crate. The loopback
server ignores stray requests (favicon, prefetch), accepts both callback paths
(`/login` and `/ncspot_login`), and rejects a mismatched `state` or an `error`
callback. Each accepted stream is set back to blocking (macOS/BSD can inherit
nonblocking mode from the listener). The request callback is read in a loop
until the HTTP headers end (`\r\n\r\n` or `\n\n`), with a 5 s deadline and
16 KiB cap, so delayed or partial browser requests are accepted. A bind or
config error clears pending login state at flow start.

### Web API client (NCSPOT)
- Default client id: `d420a117a32841c2b3474932e49fb54b` (NCSPOT public PKCE
  client). Override with `SPLINE_SPOTIFY_CLIENT_ID`.
- Default redirect URI: `http://127.0.0.1:8989/ncspot_login`. When you set a
  custom `SPLINE_SPOTIFY_CLIENT_ID`, the default redirect becomes
  `http://127.0.0.1:8989/login` unless you set `SPLINE_SPOTIFY_REDIRECT_URI`.
  Register the exact URI on your Spotify Developer app.
- Scopes: `streaming`, `app-remote-control`, `user-read-email`,
  `user-read-private`, library read/write, playback read/write,
  `user-read-currently-playing`, `user-read-playback-position`,
  `user-top-read`, `user-read-recently-played`, private and collaborative
  playlist read, playlist public/private write, follow read/write. The Web API
  scope set drops `user-personalized`.
- Token JSON is stored under key `spotify.web.token`.

### Streaming client (librespot)
- Default client id: `65b708073fc0480ea92a077233ca87bd`.
- Default redirect URI: `http://127.0.0.1:8989/login`. Override with
  `SPLINE_SPOTIFY_STREAMING_CLIENT_ID` and
  `SPLINE_SPOTIFY_STREAMING_REDIRECT_URI`.
- Scopes: the existing streaming set, including `streaming` and
  `user-personalized`.
- Token JSON is stored under key `spotify.oauth.token`. This is the same key
  that older single-token releases used.

### Token storage and migration
- Token JSON fields: `access_token`, `token_type`, `refresh_token`, `scope`,
  `expires_at` (unix seconds), `client_id`, `redirect_uri`. The last two use
  serde defaults, so old token JSON still loads.
- The default store is `$XDG_CONFIG_HOME/spline/secure-store.json` (or
  `~/.config/spline/secure-store.json`), opened with mode 0600. Override the
  path with `SPLINE_SPOTIFY_STORE`.
- On load, a token under `spotify.oauth.token` with no `client_id` becomes the
  streaming token. Spline adds the streaming client id and redirect URI and
  keeps access and refresh tokens for playback. The Web API has no token, so
  the app shows the sign-in gate and asks for a sign-in again.
- A stored Web API token with no `client_id`, or with the blocked client id,
  is rejected. If the streaming slot is empty, Spline moves that token to the
  streaming slot. It deletes `spotify.web.token` and records an `auth_error`
  event that tells the user to sign in again.
- Logout deletes both token keys, shuts down the integrated player, clears the
  internal web cookie and session caches, and records a `logout` event.
- Required user-facing wording for the next release: "v0.2.4 requires re-login
  because the old client ID is blocked by Spotify. Your playback sign-in is
  kept; sign in once to reconnect Web API." Do not ship the old default client
  id as the Web API client.

### Refresh
- Web API refresh runs 60 seconds before expiry, and again once on an API 401.
  It sends the stored Web API `client_id` (NCSPOT by default). Streaming refresh
  sends the stored streaming `client_id` (65b708 by default).
- A refresh response without `refresh_token` keeps the old refresh token.
- `invalid_grant`/`invalid_client` clears only that token kind and records an
  `auth_error` event. The Web API error text tells the user to sign in again.
  The streaming token stays intact when only the Web API token fails.
- Login state machine: one Connect Spotify action starts the combined flow.
  When streaming is enabled and the streaming token is missing, the browser
  runs the 65b708 `/login` flow first. Then it runs the NCSPOT
  `/ncspot_login` flow. The loopback listener accepts both paths on port 8989
  (or the chosen port) and finishes both flows. On upgrade with an old token,
  only the `/ncspot_login` flow runs. When custom Web API and streaming client
  ids and redirects match a non-blocked app, one flow stores both tokens.
- Login cancel sets the cancel flag and clears pending flow state. Auth events
  (`login`, `logout`, `token_refreshed`, `auth_error`) are kept in memory (last
  50) and exposed through `Backend::auth_events`. The `login` event fires once,
  after the Web API login finishes.

Environment overrides (`SpotifyConfig::from_env`):

| Variable | Field |
| --- | --- |
| `SPLINE_SPOTIFY_CLIENT_ID` | `client_id` (Web API; default NCSPOT) |
| `SPLINE_SPOTIFY_REDIRECT_URI` | `redirect_uri` (Web API; custom client id defaults to `/login`) |
| `SPLINE_SPOTIFY_STREAMING_CLIENT_ID` | `streaming_client_id` (default desktop id) |
| `SPLINE_SPOTIFY_STREAMING_REDIRECT_URI` | `streaming_redirect_uri` (default `/login`) |
| `SPLINE_SPOTIFY_AUTHORIZE_URL` | `authorize_url` |
| `SPLINE_SPOTIFY_TOKEN_URL` | `token_url` |
| `SPLINE_SPOTIFY_API_BASE` | `api_base` |
| `SPLINE_SPOTIFY_MARKET` | `market` (default `US`) |
| `SPLINE_SPOTIFY_DEVICE_NAME` | `device_name` (default `Spline`) |
| `SPLINE_SPOTIFY_STREAMING` | `enable_streaming` (`0`/`false`/`off` disables) |
| `SPLINE_INTERNAL_SEARCH` | `prefer_internal_search` (`0`/`false`/`off` disables internal track search) |
| `SPLINE_SPOTIFY_LRCLIB_BASE` | `lrclib_base` |
| `SPLINE_SPOTIFY_LYRICS_OVH_BASE` | `lyrics_ovh_base` |
| `SPLINE_SPOTIFY_NETEASE_BASE` | `netease_base` |
| `SPLINE_SPOTIFY_ITUNES_BASE` | `itunes_base` |
| `SPLINE_SPOTIFY_LYRICAL_BASE` | `lyrical_base` |
| `SPLINE_SPOTIFY_STORE` | secret store file path |

## Web API client

`ApiClient` (`spotify/http.rs`, `spotify/api.rs`) uses blocking `reqwest` with
rustls. It adds bearer auth, handles 401 by refreshing once and retrying, and
handles 429 with a per-host `RateLimitGate` shared across clients for the same
host (Web API, internal, accounts, lyrics). A short `Retry-After` (1 s or less)
is retried a bounded number of times. A longer `Retry-After` arms the host's
deadline and returns `SpotifyError::RateLimited` immediately without sleeping.
The hold is sticky: after the countdown reaches 0 s, background calls still
fail fast until a manual Retry or the UI one-time auto retry at countdown end.
One probe is allowed; if it gets 429, the backoff doubles. Backoff starts at
60 s, doubles, caps at 900 s, and adds a 5 s margin and 0–4 s jitter. A
successful request clears the hold and resets the backoff. Later requests fail
fast with the remaining seconds instead of stacking sleeps. HTTP request logs
show host/status and requests/sec (429 always warns; `SPLINE_LOG=debug` is
verbose). GET responses use a TTL cache with single-flight coalescing and
mutation invalidation; global concurrency is capped at 3 with 15 ms spacing.
Set `SPLINE_RATE_LOG=1` to log each 429 source without token data.
`RateLimited` displays as `Spotify rate limit — retry in Ns`, or `Spotify rate
limit — retry now` at 0 s. Errors are typed:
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

On the first `play_uri` with streaming enabled, the backend starts the engine
and plays through the local librespot Connect device. It resolves the target
URIs and start index for track, episode, and chapter items and for playlist,
album, artist, show, audiobook, liked-songs, and context+offset requests.
`RealBackend` calls `EngineCommand::PlayQueue` (`Spirc::load` with
`LoadRequest::from_tracks`) and seeds the local player and queue overlay.
Pause, resume, next, previous, seek, volume, shuffle, repeat, and queue
mutations also use local engine commands while the engine runs. The Web API
device commands and transfer are used only when streaming is disabled or no
local engine is available.

Playback diagnostics go to stderr with the prefix `spline: playback:` and, from
v0.3.0, through the global tracing subscriber to the persistent log file
(`~/Library/Logs/Spline/spline.log` macOS,
`~/.local/state/Spline/spline.log` Linux,
`%LOCALAPPDATA%\Spline\logs\spline.log` Windows; 2 MB rotation; `SPLINE_LOG=debug`
for debug). A bridge forwards librespot log records and captures librespot
WARN/ERROR into engine status. Some core `eprintln!` lines still write only to
stderr. A failed Spirc `from_context_uri` load retries with resolved tracks
via `PlayQueue` (playlist/album/artist/show/audiobook/liked, single-track
fallback) and has a 6 s context timeout fallback; loading/buffering clears on
unavailable/stopped/end/session disconnect; `PlayerEvent::Unavailable` reports
the real librespot load error. The engine worker catches panics and sends them
as a start error. Before starting the player thread it checks the audio output;
the librespot rodio backend panics when no output device exists, so the check
catches that and returns a clear error. The sink factory also catches a late
output failure and returns a failing sink instead of panicking. Shutdown
awaits the `Spirc` task, drops the player thread, and joins the engine thread.

Local engine playback, clean audio-output failure, and queue selection are
tested with a fake engine command layer on a local HTTP server. Actual audio
output on macOS and librespot Connect behavior with a real Spotify account
remain LIVE-UNTESTED (see the list below).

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
- Crossfade is `AudioSettings.crossfade_ms` (0..=12000, default 0). Strand s18
  ships option 1: a smooth fade-out over the last `crossfade_ms` before track
  end and fade-in on the new track start, driven by player position/duration
  events in `DspChain`/`FadeEnvelope`. It works with gapless transitions. It is
  fade-through-silence, NOT overlapping crossfade; librespot still plays one
  track at a time and option 2 (dual Player mixer) is not shipped.
- EQ band and speed math are unit tested with synthetic PCM; audible output
  on a real device remains LIVE-UNTESTED.

### Audio cache path (strand s7)

`Backend::get_cache_path`/`set_cache_path` persist the optional folder under
secret-store key `spline.audio.cache_path`. On engine start the backend
passes `Cache::new(None, None, Some(dir), Some(5 GiB))` to `Session::new`, so
librespot stores encrypted audio files there. Changing the path stops the
running engine; the new folder applies on the next play request.

What the cache does: librespot reuses cached encrypted audio files when the
same file is needed again, and evicts the oldest files above 5 GiB. Strand s18
adds background encrypted-cache prefetch, cache statistics, and cache contents
clear (strand s18 section below).
What it does NOT do: Spline still needs a valid OAuth token, a network session,
and Web API metadata/playback commands. Encrypted cache bytes speed up replay
only; every play still fetches the audio key online. There is no Offline Mode,
no download status, and no user-visible download management. Spline makes no
claim that tracks play with the network off. Only Spotify-permitted encrypted
librespot audio is cached; nothing is exported or decrypted and no audio key is
saved.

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

- `queue_remove`, `queue_reorder`, `queue_undo_remove`, `queue_clear`: in the
  real backend these work while the integrated Spline engine is the active
  device (local overlay, strand s18). Without the integrated engine (remote
  Web API mode) they return `spotify unsupported` because the Web API has no
  queue mutation endpoints.
- `start_blend`: returns `started: false` with a message; Spotify has no public
  Blend creation endpoint.
- In remote mode `queue_state` reports `previous: []`, `can_reorder: false`,
  `can_undo_remove: false`. With the integrated engine active the local queue
  overlay sets both capability flags to true.

## Non-blocking login and auth gate (strand s5)

The app starts on the real backend by default. Without a stored Web API token
it shows the sign-in gate. `Backend::login_start` spawns the combined OAuth
PKCE flow in a background thread. The flow runs the streaming `/login` step
when the streaming token is missing, then the Web API `/ncspot_login` step.
An upgrade with an old streaming token runs only the Web API step.
`Backend::login_poll` returns `Idle`, `Pending`, `Succeeded`, `Failed(message)`,
or `Cancelled`, and `Backend::login_cancel` sets the cancel flag and clears
pending flow state. Errors show the exact message in the gate (client
id/redirect URI configuration, `invalid_grant`, network, timeout). Auth events
with `kind = "auth_error"` update the gate error, and the session returns to
the gate when the Web API token is cleared. `Backend::logout` from Settings >
Account or Profile deletes both tokens and returns to the gate.

Mock mode is opt-in: `SPLINE_BACKEND=mock`, `SPLINE_DEMO=1`, or `--demo`. Add
`SPLINE_MOCK_SIGNED_OUT=1` to start the mock backend signed out and test the
gate. `SPLINE_GATE_ERROR` and `SPLINE_GATE_WAITING=1` (with mock signed out)
set gate screenshot states.

`Backend::library_result` returns errors instead of an empty library so the
library page can show an inline error with Retry. Snapshot data is cached for
4 seconds and invalidated by actions.

## Manual live verification steps (Premium account; LIVE-UNTESTED)

1. Default sign-in uses the built-in NCSPOT Web API client and desktop
   streaming client. To use a custom Spotify Developer app, set
   `SPLINE_SPOTIFY_CLIENT_ID` and register `http://127.0.0.1:8989/login` (or
   set `SPLINE_SPOTIFY_REDIRECT_URI` to your registered URI). Streaming keeps
   `http://127.0.0.1:8989/login`.
2. Run `cargo run -p spline-app` (real backend is the default; `--demo` or
   `SPLINE_BACKEND=mock` selects the demo library). The sign-in gate appears.
   Choose Connect Spotify. On a fresh install the browser first asks for
   streaming scopes (`/login`), then Web API scopes (`/ncspot_login`). On an
   upgrade with an old token only the Web API page opens. Approve all scopes.
   Confirm the UI stays responsive and Cancel clears the pending wait.
3. Check the token file is created with mode 0600, both `spotify.oauth.token`
   and `spotify.web.token` exist, and `auth_status()` shows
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
8. Call logout. Confirm both token keys are removed, playback stops, and the
   auth event log has `logout`.
9. Let the Web API token expire (or shorten its `expires_at` in the store) and
   confirm API calls refresh with the NCSPOT client id and continue. Revoke the
   app and confirm an `auth_error` event, that the gate returns, and that the
   streaming token key remains.
10. Use Settings > Account or Profile > Sign out. Confirm the gate returns
   and both token keys are gone.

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
  failure auth error, Web API/streaming token split, legacy token migration,
  blocked Web API client id rejection, combined and upgrade login flows against
  a mock OAuth server, login cancel pending clear, 429 retry/exhaustion, typed
  API errors, saved-tracks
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
- Without the integrated Spline engine, queue mutations stay unsupported
  (`queue_remove`, `queue_reorder`, `queue_undo_remove`, `queue_clear`); the
  Web API only appends with `POST /me/player/queue`. With the engine active,
  strand s18 uses a local queue overlay (see below).
- Overlapping crossfade is not available in the librespot single-track player.
  Strand s18 ships fade-through-silence only.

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
- Crossfade and autoplay were absent in strand s9; strand s18 adds fade-through-silence crossfade and queue-end autoplay.
- Playlist delete on Spotify removes the playlist from the user's library; the
  public API has no permanent delete.
- Global hotkeys use X11 on Linux only. Tray needs StatusNotifierItem and
  D-Bus. Media controls need a session bus. Discord needs
  `SPLINE_DISCORD_CLIENT_ID`.
- Single instance uses local port 47823 and is skipped by scene/screenshot
  harness settings.
- Cover upload is JPEG only, up to 256 KiB, validated by the backend. Import
  accepts playlist, album, or track links/URIs.

## Strand s16 additions: internal web-player API

This strand adds the first-party web-player API layer from `docs/INTERNAL-API.md`.
It covers browse, radio and recommendations, related artists, track credits,
public profiles and user search, the Now Playing panel, and the optional
user-token features.

### Module map additions

```
crates/spline-core/src/spotify/internal.rs       token minting, TOTP, bundle cache, pathfinder/spclient HTTP
crates/spline-core/src/spotify/internal_pq.rs    persisted-query operation table, body builder, error detection
crates/spline-core/src/spotify/internal_api.rs   pure JSON/protobuf mapping into models
crates/spline-core/examples/internal_live_probe.rs  opt-in live anonymous probe
crates/spline-core/tests/internal_api_tests.rs   offline fixture, local-server, and mock tests
crates/spline-core/tests/fixtures/internal/      recorded research fixtures + synthetic s36/s38/s42 fixtures
```

New dependencies in `crates/spline-core/Cargo.toml`: `hmac = "0.12"`,
`sha1 = "0.10"`, and `regex = "1"`. `app/Cargo.lock` was updated.

### Token flow and transport

- The anonymous web-player token is minted live from the current web-player
  bundle. The client fetches `https://open.spotify.com/`, extracts the main
  bundle URL, downloads the bundle, and takes the highest
  `secret:"...",version:N` pair. The TOTP key uses per-character
  `ord(ch) ^ (i % 33 + 9)` with decimal concatenation. The code is a 6-digit
  HMAC-SHA1 30 s TOTP. The client then calls `/api/server-time`, then
  `/api/token?reason=init&productType=web-player&totp=...&totpServer=...&totpVer=N`.
- An optional client token is fetched from `clienttoken.spotify.com/v1/clienttoken`.
  A failure to get it is not fatal. It is sent as `client-token` when present.
- Bundle cache: parsed secret/version live in memory. The bundle JS and a small
  meta JSON are also stored under `$XDG_CACHE_HOME/spline/internal` (or
  `~/.cache/spline/internal`; override with `SPLINE_INTERNAL_CACHE`). The cache
  lives for 12 hours. A refused token request refetches the bundle once, then
  fails with a clear message. No TOTP secret is hardcoded.
- Access tokens refresh 120 s before expiry. Tokens, TOTP secrets, and the
  `sp_dc` cookie are never logged. `WebToken` and `BundleSecret` Debug output
  redacts secrets.
- Request headers: browser-like user agent, `app-platform: WebPlayer`,
  `spotify-app-version`, `origin`/`referer: https://open.spotify.com/`,
  `accept-language: en`, `Authorization: Bearer`, optional `client-token`,
  and `sec-ch-ua*`. The HTTP client uses rustls with 20 s timeout and 10 s
  connect timeout.
- One short retry (1 s or less) is allowed on HTTP 429; a longer `Retry-After`
  arms the shared `RateLimitGate` and fails fast. HTTP 403 is not retried in a
  loop; it returns a clear "blocked on this network" error. One token refresh
  retry is allowed on HTTP 401.
- Persisted queries post to
  `https://api-partner.spotify.com/pathfinder/v2/query` with the
  `extensions.persistedQuery` shape from the research spec. All hashes are in
  `PERSISTED_QUERIES` in `spotify/internal_pq.rs` (web-player build
  `1.3.16.2457.g754b8193fabf`). The table includes fallback operation names.
  `PersistedQueryNotFound` returns an error that names the operation and says
  to refresh the hashes in `internal_pq.rs`.
- spclient helpers cover GET/POST/PUT JSON and POST protobuf. A separate
  buddy-list GET helper uses `guc-spclient.spotify.com`.

### User token (`sp_dc` cookie)

- `Backend::set_web_cookie(Option<&str>)` stores or clears the cookie.
  `clear_web_cookie()` clears it. The cookie goes only into `SecretStore` under
  key `spotify.web.sp_dc`. `logout()` clears it. It is never returned by a
  getter, shown in UI, or written to logs.
- Accepted input: a bare value or text that contains `sp_dc=...`. Newlines and
  invalid characters are rejected.
- User token mint: `/api/token?reason=transport&productType=web_player` with
  `Cookie: sp_dc=...`. If the primary call returns 400/403/404, the client tries
  `/get_access_token?reason=transport&productType=web_player` once. If the
  server returns an anonymous token for the cookie, the method returns a clear
  "cookie not accepted" error.
- User-scoped methods without a cookie return:
  "This Spotify feature needs a signed-in web session. In Settings > Account >
  Advanced account, paste your sp_dc cookie from open.spotify.com ...".
- `web_token_status()` returns `Missing`, `Anonymous`, or `User { name }`.
- Mock backend returns `User { name: Some("Alex Rivera") }` when signed in,
  `Anonymous` after `set_web_cookie` in signed-out mode, and `Missing` when
  neither applies.

### New Backend trait methods

All methods have defaults in `backend/mod.rs`, so old callers and
`spline-app` compile without changes.

| Method | Auth | Notes |
| --- | --- | --- |
| `set_web_cookie(Option<&str>)`, `clear_web_cookie()` | none | Stores only in `SecretStore` (`spotify.web.sp_dc`). |
| `web_token_status()` | none | Best effort status enum. |
| `browse_all()` | anon | `browseAll`; cache 15 min. |
| `browse_page(uri, page_offset, section_offset)` | anon | `browsePage`; cache 15 min per key. |
| `browse_section(uri, offset, limit)` | anon | `browseSection`; limit 1..50; cache 15 min. |
| `radio_for_seed(seed_uri)` | anon | `inspiredby-mix/v2/seed_to_playlist` then existing playlist API. Seed must be track/artist/album URI. |
| `playlist_recommendations(playlist_uri, limit)` | anon for public playlists | `playlistextender/extendp/`; limit 1..50. |
| `related_artists(artist_id)` | anon | `queryArtistRelated`; cache 24 h. |
| `track_credits(track_uri)` | anon | `queryTrackCreditsGroupedModal`; cache 24 h; groups, roles, URI, AI flag, sources. |
| `user_profile(user_id_or_uri)` | anon | `user-profile-view/v3/profile/{id}` JSON; cache 5 min. |
| `search_users(query)` | anon | `searchUsers`; limit 20. |
| `follow_user(id)`, `unfollow_user(id)` | user | `followUsers` / `unfollowUsers` mutation. |
| `followed_users()` | user | Own username from `profileAttributes`, then `/profile/{me}/following`. |
| `now_playing_panel(track_uri, artist_uri)` | anon | `queryNpvArtist`, `npvV2TrackSupplementalSections`, optional `queryArtistAboutModal` when bio is missing, `trackPreview`, `canvas`, credits fallback; cache 24 h. |
| `friend_activity()` | user | `listening-activity/v1/feed`, then buddy-list fallback; cache 30 s; enriches tracks via Web API and names via profile endpoint. |
| `friend_hidden_state(username)` | user | `listening-activity/v1/hidden/state`. |
| `friend_hide(username, hide)` | user | `PUT listening-activity/v1/hide`. |
| `account_info()` | user | `profileAttributes`, optional `accountAttributes`, public profile counts. Plan name falls back to product name when account attributes have no plan. |
| `set_private_session(on)` | none | Honest unsupported error. No web API exists; no fake toggle. |
| `blend_create()` | user | `blend-invitation/v1/generate`. |
| `blend_join(invite)` | user | `blend-invitation/v2/join/{id}`. Invite URL or ID accepted. |
| `blend_leave(playlist_uri)` | user | `PUT blend-invitation/v1/leave`. |
| `autoplay_context(last_track_uri)` | user or anon | `context-resolve/v1/autoplay` when user token exists; falls back to track radio. Returns `AutoplayPlan`. |
| `queue_clear()` | none | Mock clears next queue. Real backend returns honest unsupported until engine exposes local queue / `set_queue`. |
| `cache_info()` | none | Reads configured cache folder: path, exists, bytes, files, 5 GiB limit, note. |
| `clear_cache()` | none | Stops engine, guards root/home/symlink, removes configured cache folder. |
| `prefetch(tracks)` | none | Real backend returns honest unsupported until engine exposes its libresound session. Mock simulates cache growth. |
| `offline_state()` | none | Uses engine status and last error when running; otherwise reports no engine and local playback available. |
| `search_web_tracks(query, offset, limit)` | anon | `searchDesktop` with limit up to 50; returns `SearchResultSet`. |
| `search_page(query, "users", ...)` | anon | Routes to `search_users` and maps to `SearchItem` kind `user`; Web API `/search` never gets `type=user`. |

### Models added (`models.rs`)

`WebTokenStatus`, `BrowseCategory`, `BrowseCard`, `BrowseSection`, `BrowseAll`,
`BrowsePage`, `CreditContributor`, `CreditGroup`, `TrackCredits`, `UserProfile`,
`ArtistCity`, `Concert`, `MerchItem`, `RelatedVideo`, `ExternalLink`,
`ArtistPanel`, `NpvPanel`, `FriendActivity`, `FriendHiddenState`, `AccountInfo`,
`BlendMember`, `BlendInfo`, `AutoplayPlan`, `CacheInfo`, `PrefetchReport`, and
`OfflineState`. All use camelCase serde names.

### Cache policy

- In-memory in `RealBackend` (`InternalCache`):
  browse responses 15 min; public profiles 5 min; related artists, credits, and
  Now Playing panels 24 h; friend activity 30 s.
- Token cache: per token type until 120 s before expiry.
- Bundle cache: disk + parsed memory cache for 12 h; force refresh on a refused
  token request.
- Friend activity is not persisted to disk. Cache clears on cookie change,
  cookie clear, and logout.
- Radio mixes are not cached (each seed gives a fresh mix).

### Rate limits and network policy

- No background scraping. Internal calls happen only on user actions or
  engine calls that request them.
- A 429 with a long `Retry-After` arms the shared `RateLimitGate` and fails
  fast. The hold stays sticky at 0 s and needs a manual Retry probe. No retry
  loop for 403.
- Background polling is bounded. Player poll is 1 s while playing and 10 s
  when paused or idle. Queue poll is 20 s and runs only while the queue drawer
  or Now Playing panel is visible. Polls skip while the rate-limit hold is
  active. `WorkerBackend` caches rate-limit errors and does not auto-refetch
  them.
- Startup fetches only the visible route: Home loads Home/Search data, and
  Library fetches only the active tab (`liked`/playlists, albums, artists,
  shows, or audiobooks). Secondary library tabs load when opened.
- Browse, profile, related, credits, and panel results are cached to keep
  request count low.
- Internal failures show typed errors. A 403 reports that the network may block
  internal features.

### Live verification (2026-12-24, anonymous token, Rust client)

Command:

```bash
cargo run -p spline-core --no-default-features --features mock --example internal_live_probe
```

Output:

```
anonymous token: OK (anonymous=true, expires_in=1979s)
browseAll: OK (categories=70, sections=1)
queryArtistRelated: OK (artists=40)
queryTrackCreditsGroupedModal: OK (contributors=17, groups=4)
searchUsers: OK (users=6)
user-profile-view spotify: OK (followers=Some(12147086), playlists=3)
inspiredby-mix seed_to_playlist: OK (playlist=Some("spotify:playlist:37i9dQZF1E8NRjNUGTUFgD"))
playlistextender: OK (tracks=5)
```

The Rust reqwest/rustls client with browser headers and HTTP/2 passed live
without a 403. `client-token` was fetched and sent. Headers and persisted-query
request shape are covered by the local-server tests.

### Live-verified vs untested

Live-verified with anonymous token (Rust probe plus captured fixtures):
anonymous token mint, `browseAll`, `queryArtistRelated`,
`queryTrackCreditsGroupedModal`, `searchUsers`, `user-profile-view`,
`inspiredby-mix/seed_to_playlist`, `playlistextender/extendp`.
`browsePage`, `browseSection`, `searchDesktop`, `queryNpvArtist`,
`npvV2TrackSupplementalSections`, `queryArtistAboutModal`, `trackPreview`,
and `canvas` map captured responses and their request shapes match the research
spec; the Rust probe did not call each one live (the captured probes are Node
calls).

Untested live because no `sp_dc` cookie or Premium account was available:

- user token mint from `sp_dc`, user token refresh, `/get_access_token`
  fallback on production, and rejected-cookie behavior;
- `followUsers`, `unfollowUsers`, `followed_users`;
- `friend_activity` feed with real friends, `hidden/state`, `/hide`;
- `accountAttributes` shape and plan card on production;
- Blend generate/join/leave on production (request bodies and response shapes
  are inferred from SpotAPI/spotifusion and documented in the research file);
- `context-resolve/v1/autoplay` protobuf response parsing. The URI extractor
  walks length-delimited protobuf fields generically and has unit tests, but a
  real user-token response is not captured. The radio fallback is live-verified.
- `search_users` paging beyond 20 (method uses limit 20 at offset 0).
- The account overview web page plan card (SpotAPI path) is not implemented.

### Engine and UI work still needed

- Strand s18 engine work closes the queue, prefetch, autoplay hook, and
  fade-through-silence crossfade gaps (see "Strand s18 additions" below).
- `set_private_session` remains unsupported. It needs either a patched librespot
  `DeviceInfo.is_private_session` or a clearly labelled local-only setting.
- The UI strand must add screens/actions for browse, radio/recommendations,
  related artists, credits, profiles/user search/follow, Now Playing panel,
  friend activity, account card, Blend, cache/offline, crossfade/autoplay
  controls, and web cookie settings. `spline-app` was not edited by this
  strand.

### Privacy and security

- `sp_dc` is a long-lived web login secret. Store it only in `SecretStore`,
  never log it, never display it, and send it only to `open.spotify.com`.
- Bundle and token requests go only to Spotify hosts from `InternalEndpoints`
  (overridable only by tests). No proxy service is used.
- Friend activity is other users' data. Do not persist it; the cache is 30 s
  memory only.
- Canvas URLs are public Spotify CDN URLs; do not cache or re-host them.
- Mutations (follow, hide, Blend, future queue clear) require an explicit user
  click and must show failures, not optimistic success.

### Automated tests

- `cargo test -p spline-core --no-default-features --features mock`: all pass.
  New file `tests/internal_api_tests.rs` has 23 tests:
  - fixture mapping for browseAll, browsePage, browseSection, related artists,
    credits, searchUsers, public profile, Now Playing artist/about/supplemental/
    preview/canvas, merch and related-video documented shapes, searchDesktop
    tracks, radio seed, extendp recommendations, friend feed, buddy list,
    hidden states, Blend create/join/view, account attributes, operation table,
    TOTP vector, and Debug redaction;
  - local HTTP server tests for token mint, TOTP query, headers, client token,
    persisted-query body, disk bundle cache, cookie storage and secret-store
    isolation, user token fallback, refresh before expiry, 403 no-loop, 429
    retry once, `PersistedQueryNotFound`, RealBackend caching and routing,
    `search_page("users")`, autoplay fallback, and logout cookie clearing;
  - mock backend feature coverage and signed-out auth-required behavior.
- New unit tests in `internal_pq.rs`, `internal.rs`, and `internal_api.rs`.
- `tests/support/mod.rs` now injects a local-server `InternalClient` into
  `RealBackend` test helpers, so existing tests never call production internal
  endpoints.


## Strand s18 additions: engine queue, autoplay, cache/prefetch, crossfade

Scope: `spline-core` only (`spotify/streaming.rs`, `dsp.rs`, `queue.rs`,
`prefetch.rs`, `backend/real.rs`, `models.rs`). `spline-app` and `site/` were
not edited. Version stays 0.1.2. Feature flags stay backward compatible;
`streaming` now also enables `librespot-audio`, `librespot-metadata`, and
`http` (already transitive dependencies).

### Queue (D8/D9)

- New `src/queue.rs` `QueueOverlay` is the local source of truth for Spline's
  own playback queue. It stores `QueueEntry { queue_id, track, provider, uid }`
  and keeps provider names (`context`, `queue`, `autoplay`) from the Connect
  `SetQueue` player event (enabled through `ConnectConfig.emit_set_queue_events`).
- Seeding: `RealBackend::refresh_queue` still reads `GET /me/player/queue` for
  full track metadata. While the integrated engine runs it seeds the overlay
  instead of the old read-only `QueueState`, and maps server providers from the
  engine queue snapshot by URI. Local edits mark the overlay dirty and periodic
  polls do not overwrite them until a track/context synchronization.
- `queue_state` returns the overlay with `can_reorder = true` and
  `can_undo_remove = true` while the integrated engine is running. Remote-only
  real mode keeps both false.
- `queue_remove(queue_id)` removes from the upcoming queue and stores
  `(index, entry)` for undo. `queue_reorder(from, to)` mutates the overlay.
  `queue_undo_remove(item)` restores the last removed item when the queue id
  matches. `queue_clear()` follows the Spotify desktop/SpotAPI clear semantics:
  it drops manually queued entries (`provider == "queue"`) and keeps context
  and autoplay entries. `queue_add("next" | "end")` updates the overlay as well
  as calling the Web API append endpoint.
- Every local mutation pushes the full next/previous list with a best-effort
  Connect `set_queue` command (`POST
  /connect-state/v1/player/command/from/{id}/to/{id}`) from the engine session
  to our own device id, using the last queue revision hash computed with the
  same algorithm as librespot Spirc. The request uses the engine's own
  librespot session token, not the OAuth Web API token. A failed push is stored
  in `EngineStatus.last_queue_push_error` and does not fail the local edit.
- `next()` and `back()` (when position < 3 s) drive the librespot `Spirc` thread
  from the overlay through new `EngineCommand::PlayQueue`:
  `Spirc::load(LoadRequest::from_tracks(remaining_overlay_uris, ...))`, which
  makes the pending overlay queue the actual playback context. Automatic Spirc
  track advances are synchronized back into the overlay; if a local queue edit
  is dirty and Spirc auto-advances to a different track than the overlay's
  first pending item, the engine is redirected to the overlay next item.
- Without the integrated engine (remote Web API mode, or builds without the
  `streaming` feature), queue mutations still return `spotify unsupported`.
- `QueueOverlay` unit tests in `queue.rs` cover remove/reorder/undo/clear,
  capabilities, track-change sync, autoplay append, provider sync, and a fake
  engine that records `PlayQueueRequest` and push effects.
- Limits / LIVE-UNTESTED: `set_queue` from our device to our device with a
  computed revision is not verified against a real Spotify account. If Spotify
  rejects it, local overlay still drives Spline next/back and redirects wrong
  auto advances, but other Spotify clients may not see queue edits. Queue state
  is not persisted across engine restarts, and after engine restart the overlay
  is reseeded from the Web API queue.

### Autoplay (B5)

- `AudioSettings.autoplay` (serde default true) is persisted with the other
  audio settings. `StreamingEngine::start` passes
  `SessionConfig { autoplay: Some(settings.autoplay), .. }`. Changing the
  autoplay toggle stops the running engine through `shutdown_engine` so the
  next play starts it with the new session config (changing it while playing
  interrupts playback).
- On a queue end (`EngineStatus.last_event == "stopped"` with the overlay
  seeded and its upcoming queue empty), `RealBackend::tick` calls the existing
  `autoplay_context(last_track_uri)` (user token -> `context-resolve/v1/autoplay`,
  else radio via `seed_to_playlist`) once per stopped event sequence, appends
  the returned tracks to the overlay with provider `autoplay`, and plays the
  first through the engine overlay play path. `track_radio` fallback already
  works anonymously; native `context-resolve` needs a user web cookie and is
  LIVE-UNTESTED.
- Tests: `engine_tests.rs` checks anonymous radio fallback vs signed-in
  context-resolve on the mock backend; `internal_api_tests.rs` covers real
  radio fallback. Engine stop-to-autoplay playback on a live device is
  LIVE-UNTESTED.

### Cache / offline / prefetch (N1)

- `cache_info` reports the configured folder path, existence, total bytes,
  file count, 5 GiB limit, and the caveat note. `clear_cache` now removes only
  the directory contents (files, symlinks, subdirectories inside the cache
  folder) and keeps the cache folder itself; it refuses empty/root/shallow
  system paths, the home directory, and a symlinked cache path. It stops the
  engine first.
- `prefetch(tracks)` filters/deduplicates/caps to 20 Spotify track/episode URIs
  (`src/prefetch.rs`), requires the integrated engine running with an audio
  cache folder, cancels an older prefetch job, and warms the encrypted cache in
  the background with concurrency 2. It fetches metadata with
  `AudioItem::get_file`, picks a format using the same bitrate preference as
  librespot's player, then calls `AudioFile::open(session, file_id,
  bytes_per_second)` and drains the stream loader with
  `fetch_next_and_wait` so librespot saves the encrypted file to its cache.
  It does not request audio keys, does not decrypt, and does not save keys.
  With no engine, no cache folder, streaming off, or an empty/non-Spotify list
  it returns an honest error. `PrefetchReport.accepted` is the number of URIs
  queued for background warming, not a completion count.
- `offline_state` reports engine connection/error state when the engine runs;
  without an engine it reports `engine_connected: None` and auth-gated
  streaming availability. Local files stay playable. There is NO offline
  streaming claim, no decrypted audio saved, and no key storage. Encrypted cache
  speeds up replay only; playback still fetches audio keys online.
- Tests: `engine_tests.rs` covers cache stats/clear in a temp dir (directory
  kept, files/subdir removed, unsafe paths refused), honest prefetch errors
  without engine/session, offline state auth/no-engine. `prefetch.rs` unit
  tests cover URI planning and format preference. Live cache warming with a
  real Spotify session is LIVE-UNTESTED.

### Crossfade (M2)

- Shipped option 1 only: `AudioSettings.crossfade_ms` (serde default 0,
  clamped 0..=12000) drives a real fade envelope in `DspChain`
  (`FadeEnvelope`). Fade-in starts at a new track's `Playing` event; fade-out
  uses the track duration from `TrackChanged` and the playback position events
  (interval reduced to 500 ms for finer sync). The envelope uses a smoothstep
  curve, advances per processed source frame (speed resampler aware), and runs
  after the normalizer so the limiter does not undo fades. A gapless track
  transition resets the envelope on the next `TrackChanged`/`Playing` pair.
  `set_audio_settings` updates the running DSP chain live.
- Option 2 (dual librespot `Player` shared mixer overlap) was not shipped: it
  needs a shared mixer sink and coordinated pause/seek/volume/skip/Spirc state
  and could not be verified without a real audio device. No half-wired code
  remains. This is fade-through-silence, not overlapping crossfade.
- Tests: `dsp.rs` unit tests cover smoothstep timing, fade-in/out gain values,
  synthetic PCM scaling, position advancement, zero-crossfade unity, and
  DspChain integration from settings/track events. Audible output on real
  hardware and gapless boundary behavior are LIVE-UNTESTED.

### Strand s18 verification and live-untested list

Commands checked from `app/`:

```
cargo fmt -p spline-core -- --check
cargo clippy -p spline-core --all-targets -- -D warnings
cargo clippy -p spline-core --no-default-features --features mock --all-targets -- -D warnings
cargo test -p spline-core
cargo test -p spline-core --no-default-features --features mock
cargo build --release -p spline-core
cargo check -p spline-app
```

LIVE-UNTESTED (engine s18):

1. Connect `set_queue` from/to our own device id with computed `queue_revision`
   on a real account, and whether Spotify pushes the edit to the local Spirc
   queue and other Spotify clients. Local overlay fallback is unit tested.
2. Actual next/back/auto-advance playback from overlay through librespot
   `Spirc::load` and the wrong-auto-advance redirect on a real audio device.
3. `SessionConfig.autoplay = Some(bool)` behaviour plus our queue-end autoplay
   hook on a real account (including user-token `context-resolve` autoplay).
4. Encrypted cache prefetch through `AudioFile::open`/`fetch_next_and_wait`
   with a live session, cache save timing, and format/rate selection on real
   tracks. No offline playback is claimed.
5. Audible crossfade quality, fade timing against real track durations,
   gapless transition envelope resets, and pause/seek interactions on real
   output hardware.
6. `clear_cache` while a real engine was writing cache files (engine is
   stopped first, but live filesystem timing is untested).

## Covers and playlist parsing (strand s23)

### Cover images
`crates/spline-app/src/covers.rs` loads cover, avatar, and hero art.

- Remote `http://` and `https://` URLs load off the UI thread on four bounded
  workers. Duplicate URLs share one in-flight job. `CoverCache::get` returns
  `None` until the texture is ready and never blocks on network I/O.
- The worker follows redirects, sends a Spline user agent and no auth headers,
  limits responses to 8 MiB, decodes PNG/JPEG/WebP through `image`, and
  resizes to a 512 px maximum side.
- Results upload as egui textures on the UI thread, notify `request_repaint`,
  and stay in memory. A bounded PNG disk cache (128 files, 32 MiB) lives under
  `$XDG_CACHE_HOME/spline/covers` (`SPLINE_COVER_CACHE` override).
- A failed URL stores a placeholder once. Later frames do not retry it.
- Raster `data:image/png|jpeg|webp;base64,...` URIs decode synchronously. SVG
  data URIs render through `resvg` at 256 px. Local paths and `file://` URLs
  still decode synchronously.
- Web API images arrays use the first URL for album, track, playlist, artist,
  user, show, episode, audiobook, and chapter covers. Tests cover a local HTTP
  PNG server (async load, redirect, user agent, memory and disk hit, failure
  cache, raster data URI, resize). Live Spotify CDN loading is not tested in
  this sandbox.

### Playlist `tracks` and `items`
Spotify returns a playlist page under `tracks` (older) or `items` (newer); some
responses include both keys. `WirePlaylist` used `alias = "items"` on one
field, which made serde reject both-present payloads with duplicate field
`tracks`. `WirePlaylist` now stores `tracks` and `items` separately and
`tracks_page()` picks the populated page (`tracks` when it has items, total > 0,
or a next link; otherwise `items`, with a fallback to `tracks`). Tests cover
tracks-only, items-only, both-present, and all library tab result endpoints.


## Strand s24 hardening notes

- Wire structs in `spotify/api.rs` use `deserialize_null_default` for every
  sequence field, so JSON `null` becomes an empty list. Unreadable playlist,
  saved-track, and saved-album items are skipped with a stderr warning instead
  of failing the whole library response.
- Track-only search (`songs`/`tracks`) uses the internal `searchDesktop`
  persisted query by default (up to 50 tracks in one request) and falls back
  to the Web API if the internal call fails. `all` and other filters stay on
  the Web API. Search results are cached for 60 seconds in memory; repeated
  queries make no request. Search tests assert one network request per new
  query and one token mint across calls. Set `SPLINE_INTERNAL_SEARCH=0` to
  force Web API track search.
- Live macOS/CoreAudio playback, real audio output, real Connect registration,
  and clean Connect shutdown on a real Spotify account are LIVE-UNTESTED in
  this sandbox. Real Spotify search latency and runtime parse shapes are also
  LIVE-UNTESTED.
- Strand s25 search: 160 ms debounce, 160 ms input centering, persistent focus
  requests, latest-wins worker queue with stale-job skipping, and 60 s
  `searchDesktop` cache. An in-flight search request cannot be cancelled.
- Strand s25 left rail: playlist rows come from cached/partial library data
  on every route, with wheel + inertia scrolling and placeholder covers; the
  library-error screenshot verifies this.

## Strand s26 audio output and search notes

### Audio output

- The streaming engine no longer opens and drops an audio probe before start.
  That probe called the librespot fork rodio backend, which scans
  `supported_output_configs` and unwraps `create_sink`. On macOS, cpal 0.16's
  CoreAudio supported-config path can segfault, and `catch_unwind` cannot catch
  SIGSEGV.
- `crates/spline-core/src/audio_output.rs` opens one output stream with the
  device's default config (`default_output_config` then `open_stream`). It does
  not call `supported_output_configs` or `open_stream_or_fallback`, and it
  never opens then drops a device.
- `SplineSink` in `crates/spline-core/src/spotify/streaming.rs` wraps rodio
  `OutputStream` and `Sink` and keeps the stream alive for the player lifetime
  on the librespot player thread. `start_inner` waits for the sink-open result
  and returns a clear error if the device fails or the backend panics. Local
  file playback uses the same safe opener.
- Tests cover sink open error and panic handling, engine start without
  credentials, and the existing fake-engine playback paths. Live macOS audio,
  CoreAudio device open, and audible playback remain LIVE-UNTESTED.

### Search

- `RealBackend::search_page` sends one `searchDesktop` request for every
  non-user filter (`songs`/`tracks`, artists, albums, playlists, shows,
  episodes, audiobooks, and `all`) when `prefer_internal_search` is true and
  the configured `sp_dc` cookie yields a first-party user token. Without that
  token it uses Web API `/search` with the user OAuth token. The normal search
  path never sends `searchDesktop` with an anonymous token.
- `searchDesktop` mapping covers all sections and keeps the Web API `all`
  order. Users stay on the internal `searchUsers` query.
- An internal 429 fails fast without a Web API fallback and leaves the shared
  rate-limit gate armed. A rejected cookie enters a 30 s failure cooldown, and
  `/get_access_token` fallback runs only after HTTP 400.
- The search cache lasts 60 seconds. Tests assert one pathfinder request per
  new query/filter, zero requests for cached repeats, one user token mint, no
  anonymous `searchDesktop` fallback, and no 429 request spam.


## Strand s33/s34/s35 notes — v0.4.0

- Internal-first routing: profile, home, library (liked tracks, playlists,
  albums, artists), playlist details, track details, and search try internal
  endpoints first when internal access exists (`searchDesktop` whenever
  internal access exists). Internal OAuth bearer fallback is wired from OAuth
  login; the sp_dc cookie remains the first-party web token. `SPLINE_INTERNAL_SEARCH=0`
  still forces Web API `/search`.
- Rate-limit gates are per host (`api.spotify.com`, internal, accounts,
  lyrics), so a Web API 429 does not block internal calls. Long `Retry-After`
  holds (>1 s) fail fast for non-playback reads. Short `Retry-After` (<=1 s)
  auto-retries once. The UI shows a live countdown, disables Retry until 0,
  and auto-retries once when the hold ends.
- GET responses use a TTL cache with single-flight coalescing and mutation
  invalidation. Global concurrency is capped at 3 with 15 ms spacing. HTTP
  logs show host/status and requests/sec (429 always warns;
  `SPLINE_LOG=debug` verbose).
- Playback stays context-only through Spirc with zero Web API calls at play
  start; on a 429 it defers and keeps the real librespot error. A
  `web_cookie_hint` auth event fires when no cookie is present; the app shows a
  one-time toast with Open settings and an Advanced account notice with sp_dc
  paste steps. Diagnostics shows Web API token, internal API status,
  rate-limit remaining, and last error source/host.
- Known limits: live internal endpoint shapes and whether Spotify accepts the
  OAuth streaming bearer on internal endpoints are untested in the sandbox; if
  rejected, the user pastes the sp_dc cookie once in Settings > Account >
  Advanced account. Mutations (save/unsave, playlist edit/create), remote
  Connect player state/commands, and album/artist/show/episode/audiobook
  details still use Web API. Holds longer than 1 s still fast-fail for
  non-playback reads.


## Strand s36/s38 notes — internal-only production (v0.4.0)

These notes supersede the earlier internal-first and Web API fallback notes
above for normal production operation.

- `RealBackend::new()` enables `internal_only` and attaches the librespot
  `EngineTokenBridge` when needed. Normal operation does not call
  `api.spotify.com/v1`: home, profile, library, search, details, radio,
  autoplay, mutations, and playback metadata use the internal endpoints in
  `docs/INTERNAL-API.md`.
- Internal authentication is session-first: Spline tries the live player
  session (Login5 bearer plus spclient client token) before the `sp_dc`
  cookie. A rejected cookie cooldown never blocks a live session token. The
  `sp_dc` cookie is the fallback when no session token is available. Token
  refresh runs in the background with a 6 s timeout, including initial engine
  install; a bridge generation counter stops background tasks from an old
  session writing tokens into a new session. A drop guard clears credentials
  on engine exit or panic. When a session source exists, Spline never mints or
  uses an anonymous token for personalized reads. Caches clear when the bridge
  first becomes ready. Worker ticks never mint cookie tokens; autoplay uses
  only cached session/cookie tokens and otherwise defers. Session metadata
  fallbacks are skipped on internal `RateLimited` errors and capped at 3 s.
- Internal endpoints are overridable for tests and scripts with
  `SPLINE_INTERNAL_BASE` plus per-service variables; `SPLINE_INTERNAL_CACHE`
  sets the bundle cache folder.
- Saved library uses `fetchLibraryTracks` and `libraryV3` (Albums, Artists,
  Podcasts & Shows, Audiobooks) with 100-item pagination and a 50-page cap.
  Playlist tracks paginate `fetchPlaylist` in 100-item pages with a 100-page
  cap. Playlists with missing item or target UIDs return a clear error on
  remove/reorder. Remote devices come from spclient
  `/connect-state/v1/cluster`; the local engine device is appended when
  present. Queue add without the integrated engine returns an unsupported
  error.
- Internal rate limits use per-host gates (open, api-partner, spclient,
  guc-spclient buddy, clienttoken, image-upload). The backend reports the
  combined hold and countdown through `rate_limit_hold()`,
  `rate_limit_remaining_secs()`, and recovers with `retry_failed()`. Per-host
  gates stay independent.
- Liked Songs playback on an internal 429 serves stale cached tracks when
  possible, or defers one retry with loading cleared and no rate-limit text.
  Playback errors and offline state sanitize rate-limit wording.
- Metadata fallbacks run in a bounded parallel `JoinSet` (cap 8; album/playlist
  200 tracks, episodes 50, artist top tracks 10, albums/singles 12).
- Verification: `cargo fmt --check`, strict clippy, default and mock test
  suites, `cargo check -p spline-app`, release build, and the two internal-stub
  scripts (`scripts/slow-server-check.sh`, `scripts/rate-limit-check.sh`) that
  assert zero public Web API calls and smooth frames.
- Live account acceptance of the Login5/keymaster/pathfinder/spclient shapes
  remains untested in the sandbox. New s36/s38/s42 internal fixtures are
  synthetic and handcrafted from documented shapes, not recorded Spotify
  responses; older research fixtures are recorded captures.
