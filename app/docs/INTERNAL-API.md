# Internal Spotify API research for Spline (strand s15)

Date: 2026-12-24. Tree: `937f175` (`main`). Scope: find a way to implement the 15 features the parity
audit (`app/docs/PARITY-AUDIT.md`) marked "Not-possible-via-Spotify-API" or left missing, by reading
open-source clients and by probing Spotify's first-party endpoints live where this sandbox allowed.

This file is the only repository file changed by this strand. No code under `app/crates/**` or `site/**`
was edited. All raw probes, captured responses, bundle extracts and helper scripts are in
`/tmp/opencode/research/` (index at the end of this file).

> **Auth note (strand s22, updated s36/s38/s42):** The internal web-player
> client uses first-party tokens. Production tries the live librespot session
> first: a Login5 bearer plus spclient client token, copied through
> `EngineTokenBridge`. A rejected or expired `sp_dc` cookie cooldown never
> blocks a live session token. When no session token is available, a valid
> `sp_dc` cookie / TOTP bundle token is the fallback. If a session source exists
> and no session token is ready, personalized reads return a clear
> auth/not-ready error; they never mint or use an anonymous token. The public
> Web API is disabled in production (`internal_only = true`). Do not reuse the
> old desktop OAuth token (`65b708073fc0480ea92a077233ca87bd`) on
> `api.spotify.com`: Spotify blocks it with a permanent 429 since 22 Dec 2026.
> See `app/docs/BACKEND.md` "Authentication" and the strand s36/s38 section at
> the end of this file.

## 0. Evidence vocabulary used in this document

- **LIVE (anon)**: executed in this sandbox on 2026-12-24 against production Spotify with an **anonymous
  web-player access token** (`isAnonymous: true`, obtained with the TOTP flow in §2.1). No Spotify user
  account or cookie was available. Output is saved under `/tmp/opencode/research/probes/` (pathfinder)
  and `/tmp/opencode/research/spclient/` (spclient / REST).
- **AUTH-REQUIRED**: tested with the same anonymous token and refused, returned an explicit
  "not authorized"/"user id required" error, or returned an empty result where the web player's code
  shows the endpoint is user-scoped. The endpoint path and request shape come from the live web-player
  bundle or from an open-source repo; success was **not** observed without user credentials.
- **INFERRED / repo-backed**: read from an open-source repo or the live web-player JS bundle, not
  executed. Cited as `repo:path:line`.
- **NEEDS DESIGN**: architecture work inside Spline, described under "Rust notes".

Policy caveat, stated once and not repeated: these are first-party endpoints used by Spotify's own web
player, not the public Web API. The token response literally carries `_notes: "Usage of this endpoint is
not permitted under the Spotify Developer Terms and Developer Policy, and applicable law"`, and the
endpoints can change with any web-player build. Spline should call them directly from the user's
machine, at human pace, with a clear "unofficial features" switch, never through a proxy service, and
must never ship decryption/DRM bypasses (§4.13). This is a technical feasibility report, not legal advice.

## 1. Answer first

All 15 rows can be moved forward, but not the same way:

1. **Seven rows of the 15 have a no-secret path that is live-verified**, using an **anonymous
   web-player token** minted with a TOTP derived from the live web-player bundle: **B4 Browse**
   (`browseAll` / `browsePage` / `browseSection`), **B5 Radio/Stations + playlist recommendations**
   (`inspiredby-mix` and `playlistextender`), **E2 Related artists** (`queryArtistRelated`), **D4 Credits**
   (`queryTrackCreditsGroupedModal`), **C2 public user profiles + user search** (`user-profile-view`,
   `searchUsers`), **A5 follower/following counts**, **H3 Now Playing panel data** (`queryNpvArtist`,
   `npvV2TrackSupplementalSections`, `queryArtistAboutModal`, credits, queue). Search paging (already in
   the audit) was also verified anonymously. The sandbox proved each with HTTP 200 and real data (artists, contributors,
   radio playlists, 72 browse categories, etc.).
2. **Six features need a user-authenticated first-party token** (an `sp_dc` web cookie exchanged for a
   user web token, or a librespot Login5 bearer + client token): **C2 follow/unfollow + followed list**,
   **J2 Friend Activity / Listening Activity** (`listening-activity/v1/feed`, `presence-view/v1/buddylist`),
   **B3 Blend** (`blend-invitation` service), **A5 plan card**, **A6 Private session** (experimental, see
   below), and **user-context autoplay** (`context-resolve/v1/autoplay`, "user id required" anonymously).
   **C11 deletion** and **D8/D9 queue edits** also need either the user's Connect session (Spline's
   librespot device) or a user token. No `sp_dc` value exists in this sandbox and this report does not ask
   for one in chat; the design choice is a Settings/login-flow decision for the owner.
3. **One feature has no real endpoint anywhere**: **C11 "permanently delete playlist"**. Spotify's own
   web player "Delete" only removes the playlist from the user's rootlist (unfollow). The feasible
   substitute is "clear all items + remove from library" for owned playlists, clearly labelled.
4. **Two features are audio-engine work, not API work**: **N1 offline** cannot include downloaded or
   offline-decrypted streaming audio (files are encrypted and the AES key is requested from Spotify on
   every play). What is honest and feasible: the existing 5 GiB librespot **encrypted audio cache**,
   explicit prefetch of upcoming tracks into that cache, a real offline/error state, and offline **local
   files** only. **M2 Crossfade** is not in librespot 0.8.1; it needs either a second `Player` plus a
   shared mixer sink or (cleaner) an own decode/mix pipeline using public `librespot-audio` APIs.
5. **J3 Jam** is real but is the hardest row: a protobuf RPC service (`social-connect`) plus dealer
   push, with no simple REST call for create/join; only the session-info GET was reachable anonymously
   (404 "Session not found"). It is a multi-day reverse-engineering task with Premium/free-account
   restrictions and should come after everything else.

Recommended order: (1) token + persisted-query/spclient client, (2) B4 + E2 + D4 + B5 radio + C2
profile + H3 panel, (3) decide the user-token path (sp_dc setting vs librespot Login5), then C2
follows, J2, B5 autoplay, B3, A5 plan, (4) D8/D9 local queue + `set_queue`, C11 clear+remove, A6
experiment, (5) N1 cache/offline UX, (6) crossfade, (7) Jam.

## 2. Token, transport and query model

### 2.1 Anonymous web-player token (LIVE, reproduced from scratch)

Chain verified end to end in `/tmp/opencode/research/mktoken.mjs` and `flow_probe.mjs`:

1. `GET https://open.spotify.com/` → HTML references the current main bundle
   `https://open.spotifycdn.com/cdn/build/web-player/web-player.702c8a60.js` (build
   `1.3.16.2457.g754b8193fabf`). Lazy chunks are named in the bundle's webpack runtime
   (`<name-or-id>.<hash>.js`, base `.../cdn/build/web-player/`).
2. The bundle contains the obfuscated TOTP secrets as
   `secret:"<chars>",version:<n>` (three were present: versions 61, 60, 59; **version 61 is current**).
   Decode one secret like SpotAPI does (`SpotAPI/spotapi/_protocol/totp.py:32-40`): for each character at
   index `i`, take `ord(ch) ^ (i % 33 + 9)`, concatenate those decimal numbers as an ASCII string, use
   those bytes as the HMAC-SHA1 key, 6 digits, 30 s step. Our computed code matched the code Chromium
   sent, and `/api/token` returned 200.
3. `GET https://open.spotify.com/api/server-time` → `{"serverTime":<unix seconds>}` (the bundle calls
   `/api/server-time`; both were seen).
4. `GET https://open.spotify.com/api/token?reason=init&productType=web-player&totp=<code>&totpServer=<code>&totpVer=61`
   → `{"clientId":"d8a5ed958d274c2e8ee717e6a4b0971d","accessToken":"BQ...","accessTokenExpirationTimestampMs":...,
   "isAnonymous":true,"_notes":"..."}`. Token lifetime was ~52 minutes; the server returned the same token
   for the same cookie/window.
   - Old `GET /get_access_token?...` returned **403 "URL Blocked"** (Varnish) in this sandbox.
   - `/api/token` **without** TOTP returned **400** with the policy `_notes`.
5. Optional client token: `POST https://clienttoken.spotify.com/v1/clienttoken` with
   `{"client_data":{"client_version":"1.3.16.2457.g754b8193fabf","client_id":"d8a5ed958d274c2e8ee717e6a4b0971d",
   "js_sdk_data":{"device_brand":"unknown","device_model":"unknown","os":"Linux","os_version":"unknown",
   "device_id":"<32 hex>","device_type":"computer"}}}` → `granted_token.token` (200, verified in
   `flow_probe.mjs`; same pattern as `SpotAPI/spotapi/session.py:940-990`).

**Headers that worked.** With Node's `fetch`, `authorization: Bearer <token>` alone was enough for
`api-partner.spotify.com/pathfinder/v2/query` and for the spclient endpoints below (200). The web player
additionally sends `client-token`, `app-platform: WebPlayer`, `spotify-app-version`,
`origin`/`referer: https://open.spotify.com/`, `accept-language: en`; include them for safety. **curl
caution:** curl from this sandbox with the full browser header set worked once (captured token +
browser-issued client-token) and later returned 403 `{"error":{"status":403,"message":"Client/request
not allowed"}}` for every header variant, while Node `fetch` kept getting 200 with the same token. The
edge appears to fingerprint the client. In Rust (reqwest/rustls) assume 403 is possible: send
browser-like headers (UA, `sec-ch-ua*`, origin, referer, accept-language, app-platform, app-version,
client-token), use HTTP/2, and degrade gracefully (do not retry in a loop).

### 2.2 User-authenticated first-party tokens (AUTH-REQUIRED; inferred from repos)

- **`sp_dc` cookie → user web token.** The repository `valeriangalliat/spotify-buddylist/index.js:36-77`
  sends `Cookie: sp_dc=<value>` to `/get_access_token?reason=transport&productType=web_player&totp=...&totpVer=5`
  and uses the token on `presence-view/v1/buddylist`. `SpotAPI/spotapi/session.py:891-918` does the same
  against `/api/token` (current totp version). `spotifusion/docs/api/SESSION.md:10-31` documents it from a
  real free-account capture: response has `isAnonymous:false`; the token works on pathfinder and spclient
  as a normal user. This is the **only** way found to get a user web token without librespot, and needs
  the cookie from the user's browser (sensitive secret).
- **librespot Login5 → first-party bearer.** `psst-gui/src/webapi/client.rs:141-156` and `:195-199`:
  "`api-partner.spotify.com` rejects the Web API OAuth token, so those requests carry the first-party
  Login5 bearer + client-token instead." It calls `session.login5().auth_token()` and a client-token
  provider; `spotifast/src/api/gateway.rs:341-345` says the same. librespot 0.8.1 has
  `Session::login5().auth_token()` and `Session::spclient().client_token()`.
  **Caveat for Spline:** `auth_token()` requires `session.auth_data()` to be non-empty
  (`.../spotify-player-librespot-core-0.8.1/src/login5.rs:166-180`). Spline starts librespot with
  `Credentials::with_access_token(...)` (`app/crates/spline-core/src/spotify/streaming.rs:239-240`), so
  there is no stored credential and Login5 would return `NoStoredCredentials`. Spline's own OAuth token
  is a Web API OAuth token and is rejected by api-partner per psst. Changing the streaming login to a
  librespot credential login (which yields `auth_data`) would unlock Login5.
- **What the anonymous token does *not* unlock:** every `/me` GraphQL query
  (`profileAttributes`, `accountAttributes`, `userTopContent`) returned 200 with GraphQL error
  `"User is not authorized"`; `followUsers` returned `"Anonymous user is not authorized to perform
  'follow' operation"`; `listening-activity/v1/feed` returned `{"entities":[]}`;
  `hidden/state` returned `{"state":"NOT_ELIGIBLE"}`; `presence-view/v1/buddylist` returned 400 empty;
  `blend-invitation/v1/generate` returned 400 empty; `context-resolve/v1/autoplay` returned 400
  `"user id required"`.

### 2.3 GraphQL persisted queries (`api-partner.spotify.com`)

- Endpoint: `POST https://api-partner.spotify.com/pathfinder/v2/query`, body
  `{"variables":{...},"operationName":"...","extensions":{"persistedQuery":{"version":1,"sha256Hash":"<64 hex>"}}}`.
- Hashes are **per web-player build**. Extraction used here: download the main bundle and all lazy chunks,
  then regex `new <x>.l("<op>","query","<64hex>"` (and `.l("op","type","hash")`). 189 operations were
  recovered on 2026-12-24 (`/tmp/opencode/research/pq_all.txt`). The live bundle is authoritative over any
  repo's list. One stale duplicate was found (`queryArtistOverview` also had `1ac33dda...` in a lazy
  chunk; the main bundle's `eafb1620...` is the one that returns 200).
- Variables of every operation in §4 were exercised live unless marked inferred. In several cases the
  schema accepts extra/omitted optional variables; the shapes quoted are the ones that returned 200.
- **Search limit finding:** `searchDesktop` with `limit:50` returned 200 with 50 `tracksV2` items
  (76 total) on the web-player token. The audit's "max limit 10" applies to the public Web API and does
  not hold for this internal query as of this date (`probes/search_desktop_limit50.json`).

### 2.4 spclient hosts and REST helpers

`spclient.wg.spotify.com` worked for every non-playback endpoint in §4. Session-bound services
(connect-state, track-playback, listening-activity pushes) use regional hosts from
`GET https://apresolve.spotify.com/?type=dealer-g2&type=spclient`
(`spotifusion/docs/api/SESSION.md:77-95`); `guc-spclient.spotify.com` is the desktop buddy-list host
(`spotifusion/.../SpotifyMore.kt:209`). Accept `application/json` for JSON endpoints; `application/x-protobuf`
for profile protobuf; `application/x-protobuf` request body for `context-resolve/v1/autoplay` (librespot's
`AutoplayContextRequest`: field 1 string `context_uri`, field 2 repeated string `recent_track_uri`; see
`psst-gui/src/webapi/client.rs:1383-1406`).

## 3. Summary table

| # | Audit row | Feature | Verdict | Live evidence in this sandbox | Implementation approach |
|---|---|---|---|---|---|
| 1 | B4 | Browse: new releases, categories/genres, featured playlists | **LIVE (anon)** | `browseAll` 200 (72 categories incl. `New Releases` `spotify:page:0JQ5DAqbMKFz6FAsUtgAab`, `Music` page `spotify:page:0JQ5DAqbMKFSi39LMRT0Cy`); `browsePage` for Music / New Releases / Hip-Hop 200; `browseSection` 200 | Internal PQ client; map sections/items to existing `SearchItem`/`Playlist`/`Album` models; new Browse page + category page |
| 2 | B5 | Radio/stations, Spotify recommendations, Autoplay | **LIVE (anon) for radio + playlist recs; autoplay continuation feasible without user token; native context autoplay AUTH-REQUIRED** | `GET inspiredby-mix/v2/seed_to_playlist/<seed>?response-format=json` 200 for track/artist/album; `fetchPlaylist` of returned radio playlist 200 (25 tracks, seed first); `POST playlistextender/extendp/` 200 (recommendedTracks); `context-resolve/v1/autoplay` 400 "user id required" | "Go to Radio" = seed_to_playlist + fetchPlaylist. Queue-end autoplay = on EndOfTrack with empty queue, seed radio from last track and enqueue. Playlist "Recommended songs" = extendp. Native autoplay if user token enabled or librespot `SessionConfig.autoplay=Some(true)` (uses context-resolve/autoplay) |
| 3 | E2 | Related artists ("Fans Also Like") | **LIVE (anon)** | `queryArtistRelated {uri}` 200: Band of Horses → The Shins, Arcade Fire…; Radiohead → The Smiths, Nirvana… | Pathfinder `queryArtistRelated`; render on artist page |
| 4 | D4 | Track credits ("Show credits") | **LIVE (anon)** | `queryTrackCreditsGroupedModal {trackUri,...}` 200: 17 contributors with role/roleGroup/uri (Artist, Composition & Lyrics, Production & Engineering, Performers); legacy `track-credits-view/.../credits` 200 but empty anonymously | Pathfinder credits query; modal with grouped roles, AI attribution flag, report link unchanged |
| 5 | C11 | Permanently delete owned playlist | **NO TRUE DELETE ENDPOINT FOUND; unfollow (rootlist REM) works with user session; workaround = remove all items + unfollow** | Rootlist not testable anonymously; web bundle's delete dialog calls RootlistAPI.remove; SpotAPI `playlist.delete()` = rootlist remove | "Remove from library" always; owned playlists get "Delete" = remove every item (playlist changes) then rootlist REM, labelled "Delete playlist (clears and removes)" |
| 6 | C2 | Followed users / user profiles | **Profile + user search LIVE (anon); follow/unfollow + followed list AUTH-REQUIRED** | `user-profile-view/v3/profile/spotify?...` JSON 200 (name, image, followers_count 12,147,065, following_count 327, public_playlists); protobuf 200; `/followers` 200 protobuf; `/following` 401; `searchUsers` 200; `followUsers` → "Anonymous user is not authorized" | Public profile page via spclient JSON + `searchUsers`; follow state/mutations via `followUsers`/`unfollowUsers`/`isFollowingUsers` and `profile/{me}/following` once user token exists |
| 7 | J2 | Friend Activity / listening activity feed | **AUTH-REQUIRED (endpoints and shapes known from bundle + repo)** | `POST listening-activity/v1/feed {"unused":true,"resultLimit":100}` 200 `{"entities":[]}` anon; `hidden/state` 200 `NOT_ELIGIBLE`; `presence-view/v1/buddylist` 400 empty (both hosts) | With user token: `listening-activity/v1/feed` + `/subscribe|/unsubscribe` with dealer connection id and dealer push `hm://listening-activity/`; older `buddylist` as fallback; hide/show activity via `/hidden/state` + `/hide` |
| 8 | J3 | Start/join a Jam | **HARD / NOT FEASIBLE SHORT-TERM** | `GET social-connect/v2/sessions/info/test` → 404 `Session not found` (endpoint exists; no auth rejection before lookup); create/join are protobuf RPCs in the bundle | Needs reverse-engineering the `social-connect` protobuf service and dealer transport; free accounts get `RESTRICTED` (`spotifusion` docs). Defer |
| 9 | A6 | Private session toggle | **NO WEB API; only lead is Connect DeviceInfo `is_private_session` (needs librespot patch, unverified)** | `PrivateSessionAPI.getCapabilities().isSupported === false` in bundle; settings key `social.privateSession`; `connect.proto` `DeviceInfo.is_private_session = 11`; librespot always sends default false | Either patch librespot `ConnectState::new` to publish `is_private_session` and verify from a second account, or ship only a local "don't record in Spline history" toggle and say so |
| 10 | A5 | Account plan / product / followers | **Followers LIVE (anon); plan AUTH-REQUIRED** | `followers_count`/`following_count` in profile JSON 200; `accountAttributes {}` → "User is not authorized" | Followers from profile JSON. Plan from SpotAPI's account overview page (`PlanCard`) with sp_dc cookie, or `accountAttributes` with a user token; remove fake "Unknown/0" |
| 11 | B3 | Blend creation | **AUTH-REQUIRED; endpoints fully documented in two repos** | `POST blend-invitation/v1/generate` 400 empty anon | `blend-invitation` + `blend-writer` endpoints (generate/view/join/leave/rename); needs user token; UI already exists in mock |
| 12 | D8/D9 | Queue remove/reorder/undo/clear | **NO WEB API; FEASIBLE via Connect `set_queue` command and/or local queue** | `connect-state/v1/player/command/from/{id}/to/{id}` returned 500 with bogus ids (route exists); librespot's Spirc already handles incoming `SetQueueCommand` | Local queue mirror as source of truth + push `set_queue` (next_tracks/prev_tracks/queue_revision) to Spline's own librespot device; undo stack client-side; ncspot's local queue is the reference |
| 13 | N1 | Downloads / offline cache / offline mode | **STREAMING OFFLINE NOT FEASIBLE HONESTLY; encrypted cache + prefetch + local files are** | Static analysis of librespot 0.8.1: audio cached encrypted; audio key requested over access-point connection for every play (`audio_key.rs:81-125`, `player.rs:1113`); spotifast doc | Keep/expand librespot encrypted cache; prefetch via `AudioFile::open`; show cache size/clear; real offline state; local files play offline; do not store decrypted audio or keys |
| 14 | H3 | "Now Playing" side panel | **LIVE (anon) data sources** | `queryNpvArtist` 200 (artist stats: followers, monthly listeners, top cities, world rank; goods.concerts); `npvV2TrackSupplementalSections` 200 (artists goods.concerts, merch, relatedVideos, creditsTrait); `queryArtistAboutModal` 200 (bio, links, stats); credits; queue | New right-hand panel: About artist, credits, next in queue, concerts/merch when present; `queryNpvArtist` + supplemental + credits + existing queue state |
| 15 | M2 | Crossfade | **NOT IN LIBRESPOT 0.8.1; FEASIBLE ONLY WITH ENGINE WORK** | Public APIs exist: `Player::new/load/play` and `AudioFile::open`; librespot preloads next track only near end (`player.rs:1425-1445`, `:1610-1617`); psst has own player with queue | Two-stage: (a) fade-out/fade-in envelope in DspSink; (b) true overlap with second `Player` feeding a shared mixer sink, or own decode/mix pipeline using `AudioFile::open` + `audio_key().request` + symphonia/rodio |

## 4. Feature dossiers

### 4.1 B4 — Browse (new releases, categories/genres, featured playlists) — LIVE (anon)

- `browseAll` (`dbd8b55e09a58afc52eab438bc228ba28fd72ac2f2148c6c26354980e4579001`), variables
  `{"pagePagination":{"offset":0,"limit":10},"sectionPagination":{"offset":0,"limit":99},"browseEndUserIntegration":"INTEGRATION_WEB_PLAYER"}`
  → `data.browseStart.sections[0]` is a `BrowseGridSectionData` "Browse all" with 72 items:
  `Music` (`spotify:page:0JQ5DAqbMKFSi39LMRT0Cy`), `Podcasts`, `Audiobooks`, `Made For You`, `New Releases`
  (`spotify:page:0JQ5DAqbMKFz6FAsUtgAab`), genre pages (`Hip-Hop`, `Pop`, `Rock`, `Indie`, `Jazz`, `Classical`,
  `Country`, `Metal`, …), moods (`Chill`, `Focus`, `Sleep`, `Workout Music`, …), charts (`Charts`), etc.
  (probe `probes/browse_all.json`).
- `browsePage` (`b59fec47e2f28e739e0932e3213132c4feea2d7b0c931872d7d636e83f9d4796`), variables
  `{"pagePagination":{"offset":0,"limit":10},"sectionPagination":{"offset":0,"limit":10},"uri":"spotify:page:<id>","browseEndUserIntegration":"INTEGRATION_WEB_PLAYER","includeEpisodeContentRatingsV2":true}`
  → `data.browse.header.{title,color,backgroundImage}` and `sections.items[]`.
  - Music page sections: "Discover new music", "Playlists from our Editors", "Music Video Playlists",
    "Browse all", "Uniquely yours", "Hand-picked new releases", "Featured Charts", "Your Daily Mixes",
    "Popular EQUAL playlists".
  - New Releases page sections: "The best new releases", "Hand-picked new releases", genre "main new
    releases" (PlaylistResponseWrapper, AlbumResponseWrapper items; 92 items).
  - Hip-Hop page: "Hip-Hop: popular playlists", genre new releases, etc.
- `browseSection` (`aedbffb7d84e1d6cad0f77800c8d5d1e489044dc269e9ffe445a55ee2a9b1247`), variables
  `{"pagination":{"offset":0,"limit":20},"uri":"spotify:section:<id>","browseEndUserIntegration":"INTEGRATION_WEB_PLAYER","isAgeAssuranceEpisodesEnabled":true}`
  → `data.browseSection.sectionItems.items[]` (used for "see all"/paging inside a section).
- Rust notes: new `backend` methods `browse_all()`, `browse_page(uri, page_offset, section_offset)`,
  `browse_section(uri, offset, limit)`. Map item wrappers by `__typename`:
  `PlaylistResponseWrapper` → playlist card; `AlbumResponseWrapper` → album card; `BrowseSectionContainerWrapper`
  → category card (`content.data.data.cardRepresentation.{title,artwork,backgroundColor}`); skip
  `BrowseXlinkResponseWrapper` or open `uri` externally. Use 10/10 page sizes like the web player and
  `nextOffset` from `sections.pagingInfo`/`sectionItems.pagingInfo` when present.
- UI fields: category grid (title, 300px artwork, `backgroundColor`), category page header
  (title, color), shelves titled from `data.title.transformedLabel`; reuse existing playlist/album cards.

### 4.2 B5 — Radio/stations, recommendations, Autoplay

**Radio (LIVE anon).**
- `GET https://spclient.wg.spotify.com/inspiredby-mix/v2/seed_to_playlist/spotify:track:4cOdK2wGLETKBW3PvgPWqT?response-format=json`
  → `{"total":1,"mediaItems":[{"uri":"spotify:playlist:37i9dQZF1E8NRjNUGTUFgD"}]}`. Artist and album seeds
  also returned 200 with a playlist URI (`spclient/radio_artist.out`, `radio_album.out`).
- The returned playlist is a normal generated radio playlist. `fetchPlaylist` on it returned 116 KB,
  name "Never Gonna Give You Up Radio", owner Spotify, 25 items (limit 25 requested), first track = seed.
  So "Go to Radio" = seed_to_playlist → open as a playlist page using existing playlist code. Re-issuing
  the seed gives a fresh mix (per Spotifast docs).
- librespot has the same call: `core/src/spclient.rs:716-732` (`get_radio_for_track`), and an Apollo
  station endpoint `GET /radio-apollo/v3/{scope}/{context_uri}?autoplay=<bool>&count=<n>&prev_tracks=<ids>`
  (`:735-762`) which returned **400 empty** with the anon web token (it expects the logged-in session
  token; used by librespot, `spotify-player` uses `hm://autoplay-enabled/query` +
  `hm://radio-apollo/v3/stations/<id>`, `client/mod.rs:1033-1062`).

**Playlist recommendations (LIVE anon).**
- `POST https://spclient.wg.spotify.com/playlistextender/extendp/` JSON
  `{"playlistURI":"spotify:playlist:<id>","trackSkipIDs":[],"numResults":5}` → 200 with
  `recommendedTracks[] {id, originalId, name, artists[], album{...}, ...}` (2.6 KB for 5).
  Verified on Today's Top Hits. This is the "Recommended songs" list under a playlist; useful as an
  infinite-playlist / autoplay source when the context is a playlist (works anonymously for public
  playlists; a user's private playlist likely needs a user token).

**Autoplay at queue end.**
- Without any user token: when the librespot engine emits `EndOfTrack` and the Connect state has no next
  track (`connect-state` queue empty), take the last track URI, call `seed_to_playlist`, fetch the radio
  playlist, and enqueue/play it. This uses only LIVE-verified anonymous endpoints and matches
  "continue with similar music" closely (not Spotify's exact context-resolve autoplay).
- Native autoplay (AUTH-REQUIRED): `POST /context-resolve/v1/autoplay` (protobuf) with an anonymous token
  returned **400 "user id required"**. librespot already implements it: `Session::autoplay()`
  (`core/src/session.rs:586-...`) reads `SessionConfig.autoplay: Option<bool>`, defaults to the account
  attribute; `Spirc` appends autoplay context when next tracks drop below a threshold
  (`connect/src/spirc.rs:1706`, `connect/src/state/tracks.rs:310-330`,
  `connect/src/context_resolver.rs:228-242`). Spline currently passes `SessionConfig::default()`
  (`streaming.rs:102`), so autoplay follows the account attribute; to honour Spline's toggle set
  `autoplay: Some(settings.autoplay)` at engine start and restart the engine on change. This needs
  the session token to be a real user token (Spline's librespot login already is, in production).
- Rust notes: `spclient.rs` internal GET helper; new `radio_playlist(seed_uri) -> Playlist`,
  `playlist_recommendations(playlist_uri, limit) -> Vec<Track>`; engine hook on `EndOfTrack`.

### 4.3 E2 — Related artists — LIVE (anon)

- `queryArtistRelated` hash `3d031d6cb22a2aa7c8d203d49b49df731f58b1e2799cc38d9876d58771aa66f3`,
  variables `{"uri":"spotify:artist:<id>"}` → `data.artistUnion.profile.name` and
  `data.artistUnion.relatedContent.relatedArtists.items[]` with `{uri, profile.name, visuals.avatarImage.sources}`.
  Verified: Band of Horses → The Shins, Arcade Fire, Manchester Orchestra, Death Cab for Cutie, James Mercer,
  José González, The xx, Radical Face; Radiohead → The Smiths, Nirvana, Jeff Buckley, Pixies, Arctic Monkeys.
  Size ~18 KB per artist.
- Repos corroborate: `SpotAPI/spotapi/operations.py:71`; `spotifusion/docs/api/feature-inventory.md:50`;
  `psst` uses `api-partner` for related artists (`psst-gui/src/webapi/client.rs:1238-1250`) with Login5.
- UI: "Fans Also Like" row on artist page (avatar, name, follow button optional).

### 4.4 D4 — Track credits — LIVE (anon)

- `queryTrackCreditsGroupedModal` hash `c5ac6204bd7548b8c191923166af82bd119ae3ac6d775354d56ed0dbe54bba3d`,
  variables `{"trackUri":"spotify:track:<id>","contributorsLimit":100,"contributorsOffset":0,"enableAiDisclosure":false}`
  (SpotAPI sends just `{trackUri}`; extra fields were accepted) → `data.trackUnion.creditsTrait.contributors.items[]`
  with `{name, role, roleGroup.name, uri, url, aiAttribution.hasAiAttribution}` and `artists` summary.
  Verified on "Never Gonna Give You Up": 17 contributors, role groups "Artist", "Composition & Lyrics",
  "Production & Engineering", "Performers"; names Rick Astley, Matt Aitken, Mike Stock, Pete Waterman, etc.
- Legacy `GET /track-credits-view/v0/experimental/<track_id>/credits` (`psst-gui/src/webapi/client.rs:1420-1432`)
  returned 200 but empty role credits with the anon token; prefer the persisted query.
- UI: modal/side panel with grouped roles (role group → rows: name, link to artist URI if present, AI badge
  when `hasAiAttribution` true), plus existing "report an error" link.

### 4.5 C11 — Delete owned playlist

Findings (repo-backed + bundle):
- The web player's delete dialog calls `RootlistAPI.remove`, i.e. a rootlist REM change (bundle module
  40655 / 88015). `SpotAPI/spotapi/playlist.py:257-272, 674-681` implements `delete()` as
  `remove_items(playlist_uri)` and pushes rootlist changes; its docstring says "Remove this playlist from
  the user's library rootlist". `spotifusion/docs/api/feature-inventory.md:104` says "Delete a playlist |
  exposed | rootlist REM; for owned playlists the Web Player may do more, not confirmed".
- No separate permanent-delete endpoint was found in 189 operations, in SpotAPI routes, or in the
  spots checked (kyledickey/sptui docs quoted in the web search: "Spotify has no real delete: its own
  apps just have the owner unfollow the playlist").
- Rootlist change request (needs user token, not tested live):
  `POST https://spclient.wg.spotify.com/playlist/v2/user/{username}/rootlist/changes` with
  `{"deltas":[{"ops":[{"kind":"REM","rem":{"items":[{"uri":"spotify:playlist:<id>"}],"itemsAsKey":true}}],"info":{"source":{"client":"WEBPLAYER"}}}]}`
  (`SpotAPI/spotapi/playlist.py:109-117, 175-190`). Username comes from the profile (`profileAttributes`
  or `me`).
- Rust/UI plan: keep Web API "remove from library" (`DELETE /me/library` in `real.rs`) as the safe
  default. For owned playlists offer "Delete playlist": (1) fetch playlist items, (2) remove all in
  batches through the existing playlist-items path (Web API `DELETE /playlists/{id}/items` or internal
  `removeFromPlaylist`), (3) rootlist REM via the user-token spclient call when available, else Web API
  unfollow. Label the result honestly ("playlist cleared and removed from your library"). No way to
  destroy the playlist object itself was found.

### 4.6 C2 — Followed users / public profiles

LIVE (anon):
- `GET https://spclient.wg.spotify.com/user-profile-view/v3/profile/spotify?playlist_limit=10&artist_limit=10&episode_limit=10&market=FR`
  with `Accept: application/json` → 200:
  `{"uri":"spotify:user:spotify","name":"Spotify","image_url":"...","followers_count":12147065,"following_count":327,"public_playlists":[{"uri","name",...}]}`.
  With `Accept: application/x-protobuf` → 200 `application/vnd.spotify.user-profile-view` (1728 bytes;
  fields decoded in `SpotAPI/spotapi/profiles.py:27-46`: uri 1, name 2, image 3, followers_count 4,
  following_count 5, public_playlists 8, total_public_playlists_count 9). JSON is easier.
- `GET .../profile/spotify/followers` → 200 protobuf (196 KB); `.../following` → **401** with anon token.
  librespot exposes both `get_user_profile`, `get_user_followers`, `get_user_following`
  (`librespot/core/src/spclient.rs:675-715`).
- `searchUsers` hash `8f358dd82e62f61dd4ceaa9f8cd0889e644c9b707f1b724fbfb356a757cb7e5a`, variables
  `{"searchTerm":"spotify","offset":0,"limit":10,"numberOfTopResults":5}` → 200; returns
  `data.searchV2.users.items[]` `UserResponseWrapper` `{uri, username, displayName, avatar.sources}`;
  `limit:20` returned 200.
- `userAccountId` (`c56c2b33c2ded49960530771844ed482ffc1518169fb3d0dda91ac1608b019e2`, `{"uri":"spotify:user:spotify"}`)
  → 200 `{"user":{"accountId":"y84kXNyOqb",...}}` (account ids appear in profile URLs).

AUTH-REQUIRED:
- `followUsers` / `unfollowUsers` hash `c00e0cb6c7766e7230fc256cf4fe07aec63b53d1160a323940fce7b664e95596`,
  variables `{"usernames":["<username>"]}`. Anonymous call returned
  `"Anonymous user is not authorized to perform 'follow' operation"`. `isFollowingUsers` shares the hash
  and takes `{"uris":["spotify:user:<id>"]}` (missing-variable error proved the name).
- `profileAttributes` hash `08ffb4730af3746e04a8301396f20875dbbce10c75243803091a9274eacc8ac0`,
  variables `{}` → `data.me.profile` for the logged-in user (anon → "User is not authorized").
- Followed-users list: `GET user-profile-view/v3/profile/{own_username}/following` with the user's token
  (this is the same endpoint librespot's `get_user_following` calls; 401 for anon on another user).
  SpotAPI's `Profiles.followers/following` uses `/profile/{user}/followers|following`
  (`SpotAPI/spotapi/profiles.py:164-170`).
- `spotifusion/.../SpotifyMore.kt:273-276` uses `followUsers` with `{"usernames": [...]}` and
  `isFollowingUsers`.

- Public playlists page (LIVE anon): `GET https://spclient.wg.spotify.com/user-profile-view/v3/profile/spotify/playlists?market=from_token&limit=50&offset=0`
  with `Accept: application/json` → 200 `{"public_playlists":[{uri,name,image_url,followers_count,owner_name,owner_uri}],
  "total_public_playlists_count":1545}` (46 items returned for limit 50; SpotAPI `get_playlists` uses the
  same route, `SpotAPI/spotapi/profiles.py:112-140`). Paging: `offset`/`limit` (1-200 per SpotAPI).

UI: profile page (avatar, display name, username, follower/following counts, paged public playlists),
follow/unfollow button, user search results, "Following" list in Library/Profile.

### 4.7 J2 — Friend Activity / Listening Activity

Sources: live bundle block at offset ~1,434,520 of `web-player.js` (extracted in
`/tmp/opencode/research/chunks/xpui-routes-buddy-feed.eb923862.js` + main bundle), plus
`spotifast/src/session_reads.rs:1385-1625`, `spotify-buddylist/index.js:78-95`,
`spotifusion/.../SpotifyMore.kt:303-320`.

Endpoints (`base = https://spclient.wg.spotify.com/listening-activity/v1`, all user-token):
- `POST /feed` body `{"unused":true,"resultLimit":100}` → `{"entities":[...]}`; each entity has
  `userEntity` or `followEntity` with `uri` (`spotify:user:<username>`), `activity {entityUri,
  contextUri, isPlaying, timestamp}`, plus traits resolved separately (names, images). LIVE anon:
  200 `{"entities":[]}` (empty because no followers are visible to an anonymous session, not an error).
- `POST /subscribe` / `POST /unsubscribe` body
  `{"subscriptions":[{"username":"<u>","pusher":{"connectionId":"<dealer conn id>"},"webhook":null}]}`
  → subscription expiry; the web player refreshes before expiry. Dealer pushes arrive on
  `hm://listening-activity/` with JSON payload `{username, activity:{uri, contextUri, isPlaying, timestamp}}`.
- `POST /hidden/state` body `{"username":"<u>"}` → `{"state":"VISIBLE_CAN_HIDE"|"HIDDEN_CAN_UNHIDE"|"NOT_ELIGIBLE"|...}`
  (anon: `NOT_ELIGIBLE`).
- `PUT /hide` body `{"username":"<u>","hide":true|false}` → hides/shows your activity for that follower.
- Older fallback: `GET https://spclient.wg.spotify.com/presence-view/v1/buddylist` or
  `https://guc-spclient.spotify.com/presence-view/v1/buddylist` →
  `{"friends":[{"timestamp":..., "user":{uri,name,imageUrl}, "track":{uri,name,imageUrl,artist{uri,name},album{uri},context{uri,name}}}]}`.
  It only reports a track after it ends and is the older desktop feed (`spotifast/src/session_reads.rs:1582-1625`;
  `spotify-buddylist/index.js:78-95`). LIVE anon: 400 empty on both hosts.
- Related privacy keys in the web player SettingsAPI: `social.shareListeningActivity`,
  `social.shareListeningActivityInChats`; Settings deep-link `/preferences?highlight=publish_listening_activity`
  (`web-player.js` offset ~2,804,818 and chunk 64195). These control whether the feed is published; the
  account page toggle is the same privacy setting.

Rust notes: with a user web token (sp_dc) or Login5 bearer, add an `internal_friend_activity()` call; a
dealer WebSocket connection id is needed only for live pushes (the feed itself is pollable). For the
dealer, see `spotifusion/docs/api/SESSION.md:262-300` (connect
`wss://{dealer-host}/?access_token={token}`, first frame carries the connection id; ping every 30 s).
Simplest first version: poll `/feed` every 60 s, no dealer. UI: right sidebar list with avatar, name,
track/artist/context, playing indicator, timestamp; "Hide my activity from this user" menu using
`/hidden/state` + `/hide`; refresh on focus.

### 4.8 J3 — Jam (group session)

- The web player's Jam UI is in chunk `xpui-routes-buddy-feed.eb923862.js`: `listen-along`, `join jam`,
  `jam with <name>` actions call a `socialConnectServiceClient` and a `SocialConnectAPI` store.
- HTTP part: `GET https://spclient.wg.spotify.com/social-connect/v2/sessions/info/{sessionId}` (web
  transport path `@webgate/social-connect/v2/sessions/info/{id}`, bundle ~3,195,976). LIVE anon:
  `404 {"error_type":"NOT FOUND","message":"Session not found"}` — the public route exists.
- Everything else (current session, create, join, leave, delete, kick, queue-only mode, participant
  volume, listening-activity lookup, get short links) is a **protobuf RPC** (`GetSessionState`,
  `CreateSession`, `DeleteSession`, `UpdateContext`, `UpdateViewUri`, `Play`, `Pause`, …) sent through
  the web player's `transport.callSingle({service, method, payload})`. The bundle contains the message
  schemas (generated protobuf code) and the client methods, but reconstructing the request envelopes,
  service path and dealer integration was out of scope for this pass.
- `spotifusion/docs/api/feature-inventory.md:155`: SocialConnectAPI exposed through the desktop
  bridge; **free accounts get `RESTRICTED`, start refused**.
- Verdict: technically real, but high-effort RE + Premium/region constraints. No safe recommendation
  beyond "defer". A degraded "shared queue" could be built by sharing a collaborative playlist and
  using Connect `set_queue`, but that is not a Spotify Jam session and must be labelled as such.

### 4.9 A6 — Private session toggle

- Web player: `PrivateSessionAPI` is a stub — `getCapabilities()` returns `{isSupported:false}` and
  `setPrivateSession()` does nothing (bundle ~1,052,600 and `web-player.js` search for
  `setPrivateSession`); the UI row "Private session" only appears when supported. Settings key exists:
  `social.privateSession` (`new aO("social.privateSession")`, bundle ~2,804,818) and the local settings
  UI shows "Private Session" (`mikec-1/mixtape-desktop`, `makkiattoo/obsidian-spicetify` search hits;
  `spotifusion/docs/api/feature-inventory.md:129` states "not possible").
- Connect protocol lead: `librespot-protocol/proto/connect.proto` `message DeviceInfo` has
  `bool is_private_session = 11;` and `bool is_offline = 21;`. librespot's `ConnectState::new`
  (`spotify-player-librespot-connect-0.8.1/src/state.rs:143-200`) builds `DeviceInfo` with defaults
  (`is_private_session: false`) and publishes it with
  `PUT /connect-state/v1/devices/{device_id}` (`put_connect_state_request`, `spclient.rs:552-558`).
  Spotify's Web API device objects expose `is_private_session` as a read-only flag
  (`/me/player/devices`), which proves the server stores the flag per device.
- Not verified: whether setting `is_private_session: true` in our device info makes Spotify actually
  hide listening activity / recently played for that device. It is the only first-party-protocol lever
  found. Doing it requires a patched/custom librespot (crates.io 0.8.1 does not expose the field) or
  sending our own connect-state device update (risky while Spirc also PUTs state).
- Honest fallback: Spline-local "private session" that only stops Spline from recording its own local
  history and hides Spline's UI; it does not change what Spotify publishes. If shipped, the label must
  say so. Do not claim parity until verified from a second Spotify account.

### 4.10 A5 — Account plan / product / followers

- Followers counts: LIVE (anon) in profile JSON (`followers_count`, `following_count`). Replace
  "Unknown/0" in profile with these.
- Plan/product: Web API `/me` no longer returns `product`; internal options:
  - `accountAttributes` GraphQL hash `01805c22bd969e0b50158df8de742772f9f6b8c8dc8fd3ba874431f153acec0c`
    (variables empty or with extra fields; anon test gave "User is not authorized", so variable check
    stopped at auth). Web bundle usage near offset 3,109,694 also lists mutations
    `changeAttributes` (`c51f514c143b5a4ff830bb2e85c3bef7441814ae4e3392a671f476c903c487ac`) for product
    state keys; response shape for plan not verified.
  - `SpotAPI/spotapi/account.py:114-121` + `models/account.py:82-110`: with an `sp_dc`-based account
    session, open `https://www.spotify.com/account/overview/?locale=...`, read the embedded JSON and take
    the `PlanCard` props (`planName`, `description`, `subDescription`); `is_premium` is inferred from the
    plan name. Also `GET https://www.spotify.com/api/account-settings/v1/profile` for account settings.
    This is the most concrete verified-by-repo path but needs the sp_dc cookie.
- Recommendation: show username, avatar, profile URI, follower/following counts without new secrets;
  add plan card only when the user-token path exists (sp_dc account session or accountAttributes).

### 4.11 B3 — Blend creation

Endpoints from `SpotAPI/spotapi/blend.py` and `spotifusion/.../SpotifyBlends.kt:20-110` (both current):
- `POST https://spclient.wg.spotify.com/blend-invitation/v1/generate?market=from_token` → `{"invite": "<url>"}`
  (`SpotAPI/blend.py:31-49`; `SpotifyBlends.kt:38-40`). LIVE anon: **400 empty** (auth required).
- `GET /blend-invitation/v3/view-invitation/{inviteId}` → invitation state (`page_type`:
  `PENDING_INVITATION`, `READY_TO_JOIN_EMPTY_BLEND`, `READY_TO_JOIN_ALREADY_CREATED_BLEND`, `MAX_MEMBERS`,
  `ALREADY_JOINED`, `DELETED`; `title`, `subtitle`, `recipient`, `members[]`, `playlist_uri`).
- `PUT /blend-invitation/v2/join/{inviteId}?market=from_token` → `{"playlist_uri": "spotify:playlist:..."}`
  (LIVE anon not tested to avoid creating state; auth required).
- `GET /blend-invitation/v3/get-invitation/{playlistId}`, `GET /blend-invitation/v3/data-stories/{playlistId}`,
  `PUT /blend-writer/v1/rename/{playlistId}` body `{"name":"..."}`, `PUT /blend-invitation/v1/leave`
  body `{"playlist_uri":"spotify:playlist:..."}`.
- Invite id parsing: `/blend/(taste-match|invitation)/([A-Za-z0-9]+)` or a bare id.
- Rust/UI: a `blend.rs` internal module; my-blend dialog gets real invite creation + join-by-link; needs
  user token and an explicit "creates data on your Spotify account" confirmation. Not verified with a
  user token in this sandbox.

### 4.12 D8/D9 — Queue remove / reorder / undo / clear

- Public Web API has only `GET /me/player/queue` and `POST /me/player/queue` (append). Current
  `real.rs:890-939` returns `Unsupported` for remove/reorder/undo.
- SpotAPI implements queue editing over **Connect state commands** (`SpotAPI/spotapi/player.py:447-507`):
  - `set_queue` command: `{"command":{"endpoint":"set_queue","next_tracks":[<entries>],"prev_tracks":[<entries>],
    "queue_revision":"<state.queue_revision>","logging_params":{...}}}` sent to
    `POST https://spclient.wg.spotify.com/connect-state/v1/player/command/from/{sourceDevice}/to/{targetDevice}`.
    Entries are `{"uri":"spotify:track:...","provider":"queue"|"context"|"autoplay","metadata":{"is_queued":"true"}?, "uid": "..."}`.
  - `clear_queue` = keep only non-`queue` provider entries and send `set_queue`.
  - `remove_from_queue` = drop one occurrence (by `uid` if present, else URI) and send `set_queue`.
  - `reorder` is not in SpotAPI but is trivially the same `next_tracks` permutation.
  - LIVE anon with bogus device ids: route returned **500** (route exists; needs valid device ids and
    authenticated Connect session).
- librespot's Connect state already handles incoming `SetQueueCommand`:
  `connect/src/state/handle.rs:37-41` (`set_next_tracks`, `set_prev_tracks`, `update_queue_revision`),
  dispatched in `connect/src/spirc.rs:1150-1151`. `Spirc` exposes `add_to_queue(uri)` and `clear_queue()`
  (`spirc.rs:408-435`) but no general `set_queue`; the command path above fills that gap.
- Local-queue reference: `ncspot/src/queue.rs` owns a `Vec<Playable>` with `insert_after_current`, `append`,
  `insert_at`, `remove(index)`, `clear`, `shift(from,to)` (`:138-285`) and drives librespot playback from
  it. No server-side queue edits needed.
- Recommended design for Spline (works with its own librespot device and does not depend on Spotify's
  remote queue):
  1. Maintain a **local upcoming-queue overlay** (`Vec<QueueItem>`) whenever Spline's librespot device
     is the active device: seed it from Connect state (or Web API `GET /me/player/queue`), keep
     `provider` and `uid` fields for server-originated entries.
  2. `remove`, `reorder`, `clear`, `undo` mutate the overlay only; undo stores `(index, QueueItem)`.
  3. After each mutation push the full list with a `set_queue` command from/to our own device id
     (using the engine's `spclient`/session token) so librespot's Spirc and the server queue revision
     agree. If the POST fails (403/500), fall back to local-only control of the next track via
     `Spirc::load`/`play` (still functional, but other Spotify clients will not see the edit).
  4. When another device is active: queue edits stay disabled (or open the device picker), because
     `source` must be a registered controller; do not fake it.
  5. Clear semantics: match SpotAPI — remove manually queued (`provider == "queue"`) items, keep context
     tracks; "Clear queue" in desktop removes the manually added items.
- Needs verification with a real account: whether `from == to == <our device_id>` is accepted by
  `player/command`, and whether `queue_revision` must be the current one from `EngineStatus`/Connect
  state. `EngineStatus` in `streaming.rs` would need to expose current track/queue revision (Spirc
  already receives cluster updates; add fields to the event task).

### 4.13 N1 — Downloads / offline cache / offline mode

What librespot 0.8.1 actually does (read from the exact crate Spline builds against,
`spotify-player-librespot-* 0.8.1` in `~/.cargo/registry` and upstream `librespot`):
- Audio files are fetched encrypted (AES-CTR) from Spotify's CDN and optionally saved encrypted to the
  audio cache (`audio/src/fetch/mod.rs:379-410`; Spline configures a 5 GiB cache in
  `streaming.rs:32, 227-236`).
- For every track play the player asks for the track's **audio key** over the Spotify access-point
  connection (`playback/src/player.rs:1113`, `core/src/audio_key.rs:40-125`). The key is never cached
  on disk. If the key request fails, the player continues "without decryption", which fails for
  encrypted files (`player.rs:1108-1115`). Therefore **cached files cannot be played without network**,
  even though their bytes are already on disk.
- DOWNLOAD/offline support is explicitly absent from librespot (issues #598 "support for offline
  playback", #152 "Support saving audio files", #22 "Cache metadata and audio keys") and
  `spotifast/docs/_reference/what-spotify-allows.md:280-282` ("Offline listening and downloads.
  Spotify's DRM and the project's scope rule these out").
- `Player::preload(track_id)` exists (`player.rs:572`), and Spirc calls it near track end
  (`spirc.rs:1655-1680`, triggered when remaining time < threshold and the stream buffer has the rest,
  `player.rs:1610-1617`). It loads/decodes the next track so the following track starts instantly.

Honest, policy-safe design:
1. **"Cache" / "Offline cache"** settings panel: show librespot cache path, size, track count, limit
   slider (currently fixed 5 GiB in `streaming.rs:32`), Clear cache. State clearly: "Keeps encrypted
   audio to speed up replay; tracks cannot play without a connection." This is just the existing
   `Cache::new(..., Some(audio_dir), Some(limit))`.
2. **Prefetch / "Download for offline"**: do NOT decrypt or save decrypted audio. Optionally warm the
   encrypted cache for tracks/albums by calling `spotify_player_librespot_audio::AudioFile::open(&session,
   file_id, bytes_per_second).await` (public, `audio/src/fetch/mod.rs:379-410`) for each file id from
   metadata; this still requires network on playback for the audio key, so label it "Keep cached".
   Do not store audio keys to enable offline decryption (that is DRM circumvention and outside scope).
3. **Offline mode**: track network/engine state (`EngineStatus.connected`, errors, `Unavailable`
   events). When offline: show an offline badge, disable streaming play/queue actions, keep local files
   (`local_player.rs`) and library metadata from the last successful fetch playable/viewable. Local
   files are the only content Spline can truly play offline.
4. Free/Premium: librespot streaming needs Premium; for free accounts there is no playback path at all
   (Spotifast doc: "Spotify Premium is required. librespot cannot play audio with a free account").
   Do not add third-party audio sources (Spotube-style YouTube matching violates Spotify's terms and
   the app's own scope).

### 4.14 H3 — "Now Playing" side panel — LIVE (anon) data

All queries below returned 200 anonymously against real track/artist:
- `queryNpvArtist` (`79984b3f170e702f3bcb165fd9a615909969bf765c16d5cbed2a85ee8cc5abfa`), variables
  `{"artistUri":"spotify:artist:<id>","trackUri":"spotify:track:<id>","enableRelatedAudioTracks":true,"enableRelatedVideos":true}`
  → `data.artistUnion` with `profile.name`, `stats.{followers,monthlyListeners,worldRank,topCities.items[]}`,
  `goods.concerts.items[]` (title, location.city, startDateIsoString), `visuals`; plus `trackUnion`
  (supplemental sections: `canvas`, `creditsTrait`, `merch`, `relatedVideos`).
- `npvV2TrackSupplementalSections` (`c6872e5de609e2ef41dac4d652de4f4b89a372dfbedb147d675043fb2c34d065`),
  variables `{"uri":"spotify:track:<id>","trackUri":"spotify:track:<id>","enableRelatedVideos":true}`
  → `trackUnion.{artists[].goods.concerts.items[], merch.items[], relatedVideos, creditsTrait}`.
- `queryArtistAboutModal` (`702e29a866e0b4b4fabdf974454512a2c32d93643b1969b7a3a0dd92084f05f6`), variables
  `{"artistUri":"spotify:artist:<id>"}` → `artistUnion.profile.{biography,externalLinks,name}`,
  `stats.{followers,monthlyListeners,worldRank,topCities}`, `visuals`, `onPlatformReputationTrait`.
- `ArtistConcerts` (`ef53c43b865496b9890b7167eab1dc614a8949ef9451b3c41184ea888de8bd2b`), variables
  `{"artistUri":"spotify:artist:<id>","includeNearby":false}` → 200 (concerts list absent for the test artist).
- `queryAlbumMerch` (`3ef44ed6f17be67299538fe77faffab4075aeaf9e1085f10fc835592266711b5`), variables
  `{"uri":"spotify:album:<id>"}` → `albumUnion.merch.items[]`.
- `trackPreview` (`fc26ffc7a1a4f93bd4c2d705649f7dba1de34005b3dc2915549847a9959405d8`), variables
  `{"uris":["spotify:track:<id>"]}` → 30 s preview MP3 URL (`p.scdn.co/mp3-preview/...`).
- `canvas` (`575138ab27cd5c1b3e54da54d0a7cc8d85485402de26340c2145f0f6bb5e7a9f`), variables
  `{"trackUri":"spotify:track:<id>"}` → `trackUnion.canvas` (`null` for the test track; use for optional
  loops).
- Credits: §4.4. Queue: existing queue state / §4.12.

Suggested panel (right sidebar, toggle button near queue):
- Header: track/artist/album cover, follow button.
- **About the artist**: name, avatar, monthly listeners, followers, world rank (`queryNpvArtist` /
  `queryArtistAboutModal`), biography (collapsed, from `queryArtistAboutModal`).
- **Credits**: grouped roles (§4.4), "Show all" into modal.
- **Next in queue**: next 5 items from local/remote queue.
- **On tour / Merch**: concert rows (city, venue, date, `spotify:concert:` URI → open externally) and
  merch rows (`merch.items[].{name, price, url, image}`) only when non-empty.
- Data from `npvV2TrackSupplementalSections` already carries concerts/merch/related videos for the
  current track, so one request per track plus one `queryNpvArtist` per artist is enough; cache by URI.

### 4.15 M2 — Crossfade (and engine work)

Current state: `streaming.rs` has a single librespot `Player` with `SoftMixer` and one `DspSink`
(`streaming.rs:31-59`) wrapping the cpal backend; `DspChain` already applies EQ/normalise/speed
resampling in `dsp.rs`. Gapless is passed as `PlayerConfig.gapless` (`streaming.rs:248-256`). No
crossfade exists; `librespot` has no crossfade feature (also `spotifast` doc: "Playback speed and
crossfade. librespot supports neither").

What is possible with the current crates (all public APIs in
`spotify-player-librespot-playback-0.8.1` / `-audio-0.8.1` / `-core-0.8.1`):
- `Player::new(...)` can be called more than once on the same `Session`; `Player::load(track_id,
  start_playing, position_ms)`, `play`, `pause`, `stop`, `seek` are public (`player.rs:455-590`).
  A second "next" player can therefore stream the next track into a second sink while the first player
  is still fading out.
- `AudioFile::open(&session, file_id, bytes_per_second)` (`audio/src/fetch/mod.rs:379-410`),
  `session.audio_key().request(track_id, file_id)` (`core/src/audio_key.rs:81`) and metadata
  (`librespot-metadata`) are public; Spline already depends on `symphonia` and `rodio`. So an own
  decode pipeline with sample-accurate mixing is feasible without librespot internals.

Design options (in increasing effort/quality):
1. **Fade-through-silence (small, safe).** Keep one Player. In `DspSink`, add a time-based gain
   envelope driven by `EngineStatus` position/duration: multiply the last `crossfade_ms` before track
   end by a 1→0 curve and the first `crossfade_ms` of the next track by 0→1. No overlap, but removes
   abrupt ends; works with gapless. Can reuse `DspChain`/a new `Fade` stage; zero player conflicts.
2. **Dual Player overlap (medium).** Keep the Spirc-driven Player A as the authoritative player. Create
   a second `Player` B with its own `SoftMixer` and a sink that feeds a **shared mixer sink** together
   with A's sink (one cpal stream; do not open two cpal devices). When A reaches `duration -
   crossfade_ms`, call `B.load(next_track_uri, true, 0)` and ramp A down / B up over `crossfade_ms`.
   When A ends, Spirc advances to the next track and loads it into A — mute A and keep B as the audible
   source; when B ends, swap roles. Risks: Spirc's state may lag the audible track by the fade length;
   pause/seek/volume/skip must be broadcast to both players; Spotify sees two overlapping streams
   briefly; gapless + preload already started the next track in A near the end, so A's preloaded track
   must be discarded/avoided. Prototype behind a setting and fall back to option 1 on any error.
3. **Own mixer pipeline (large, clean).** Stop using `librespot Player` as the decoder; use
   `librespot-audio` + `librespot-metadata` + `session.audio_key()` to fetch/decrypt tracks, decode with
   symphonia into a ring buffer, and mix/crossfade/EQ in one output thread (`rodio` or cpal). Librespot
   is still used as Connect device/state (keep its Player running muted, or patch Spirc to drive our
   queue). This is the path psst took (`psst-core/src/player/mod.rs`, own `audio/` module) and what a
   clean crossfade, better prefetch and offline-cache UX ultimately need. Biggest effort, highest
   control.

Recommendation: ship option 1 with the existing engine when the crossfade setting is enabled (honest
label "Fade in/out"), then evaluate option 2 in a spike; do not attempt option 3 inside this strand.
True overlap crossfade must be tested by ear and with server playback state; the DspSink change alone
cannot overlap two tracks.

## 5. Rust implementation notes (Spline)

Current touch points (read-only inspection on tree `937f175`):
- `app/crates/spline-core/src/spotify/streaming.rs`: `StreamingEngine` owns the librespot `Session`,
  `Player`, `Spirc`, `DspSink` (lines 31-59, 94-283). `SessionConfig::default()` line 102; `Cache::new`
  lines 227-236; `Player::new` 248-266; `Spirc::new` 268-281. It exposes only device id and a small
  `EngineStatus`; no token/session accessor.
- `app/crates/spline-core/src/spotify/api.rs`: Web API client (`ApiClient`), search limit 10
  (`SEARCH_LIMIT_MAX` line 18, `search_page` 1690+), queue add 1980, queue get 1889, playlist create
  1469. OAuth client id `65b708073fc0480ea92a077233ca87bd` in `config.rs:5`; access token minted by
  PKCE (`auth.rs`).
- `app/crates/spline-core/src/backend/real.rs`: `RealBackend` orchestrates Web API + engine
  (`ensure_streaming_engine` ~330, queue methods 890-939, `start_blend` 1262).
- `app/crates/spline-core/src/models.rs`: `QueueState` 246-255 (`can_reorder`, `can_undo_remove`),
  `AudioSettings` 647-658 (eq, normalize, gapless, speed).
- `app/crates/spline-core/src/dsp.rs`: `DspChain` (EQ, normalizer, speed resampler) at 271+.

New module layout (suggested):
- `spotify/internal.rs`: `WebToken` (access token, client id, expiry, client token), `TokenSource`
  enum { Anonymous, SpDc(String) / user cookie, Login5(...) }, async `token(&self)` that refreshes
  before expiry. TOTP: fetch main bundle URL from `https://open.spotify.com/`, download bundle, find
  highest `version:<n>` near `secret:"..."`, compute HMAC-SHA1 (add `hmac` + `sha1` crates or implement
  HMAC-SHA1 with existing `sha2`? SHA-1 is a different hash — add `sha1`+`hmac`; avoid a regex crate by
  scanning for `"secret"`/`"version"`). Cache bundle by hash; never hardcode the secret. Fetch
  `/api/token` and optionally `clienttoken`.
- `spotify/internal_pq.rs`: `persisted_query(op_name, variables) -> Result<Value>`; enum/table of
  operation names → current 64-hex hashes (from §4/appendix); on `PersistedQueryNotFound` report
  "Spotify updated its web player; refresh query hashes". Header set as in §2.1; timeouts, one retry
  for 429 only.
- `spotify/internal_api.rs`: typed wrappers for each LIVE-verified endpoint (browse, radio,
  recommendations, related, credits, profile, searchUsers, npv, previews/canvas, listening activity
  with user token, blend). All parsed into existing `models.rs` structs where possible (add
  `BrowseCategory`, `CreditRole`, `RelatedArtist`, `ArtistPanel`, `FriendActivity`, `NpvPanel`).
- `spotify/totp.rs` and `spotify/internal_bundle.rs` optional split; keep `internal.rs` under ~900 lines.
- Engine additions (`streaming.rs`): wrap `Session` in `Arc` exposed to `RealBackend`; methods
  `user_web_token_via_login5_if_available()` (returns Option, checks `auth_data`), `set_queue(...)`,
  `autoplay(bool)`, `cache_stats()`, `prefetch_track(uri)`, `crossfade_fade_ms`. Add `EngineCommand`
  variants handled on the runtime thread (Spirc lives there). `EngineStatus` should also carry the
  current queue revision and upcoming next-track URI (Spirc's ConnectState has it; expose through a new
  event or shared state).
- Backend trait (`backend/mod.rs`) additions — keep mock implementations trivial:
  `browse_all/browse_page/browse_section`, `radio_for_seed`, `playlist_recommendations`,
  `related_artists`, `track_credits`, `user_profile`, `search_users`, `follow_user/unfollow_user`,
  `friend_activity`, `blend_create/join/leave`, `artist_panel`, `now_playing_panel`,
  `set_private_session`, `queue_remove/reorder/undo` (already exist), `queue_clear` (add),
  `cache_info/clear_cache`, `prefetch`.
- Persistence: cache browse pages 15 min, profiles 5 min, related/credits 24 h keyed by URI (they
  rarely change); cache TOTP secret per bundle hash and tokens until expiry; store any `sp_dc` only in
  the existing `SecretStore` (keyring-style) with a clear "Sign out removes it" path.
- Network policy: single shared blocking client thread pool in `RealBackend` (UI calls already go
  through `backend_worker`); rate limit to human actions; never fetch bundle/chunks on every query
  (check cached bundle max-age).

## 6. Suggested order and effort

| Phase | Work | Needs user secret? | Est. |
|---|---|---|---|
| 1 | `internal.rs` (TOTP + token + PQ + spclient helpers) with unit tests from recorded fixtures | No | 1-1.5 d |
| 2 | B4 Browse UI + E2 Related artists + D4 Credits + B5 Radio + C2 profile/searchUsers + H3 panel data + A5 follower counts | No | 2-3 d |
| 3 | Decide user-token route: add `sp_dc` field in Settings → user web token, **or** switch librespot login to stored credentials for Login5. Blocked until the owner picks and a real account can test | Yes (one of them) | decision + 1 d |
| 3b | C2 follow/unfollow + followed list; J2 friend activity (poll first, dealer later); B5 native autoplay; B3 Blend; A5 plan card | Yes | 2-3 d |
| 4 | D8/D9 local queue overlay + Connect `set_queue`; C11 clear+remove; queue revision in EngineStatus | Engine session (already exists if streaming works) | 2-3 d |
| 5 | N1 cache/offline UX (cache info/clear, offline state, prefetch), A6 private-session experiment (patched librespot, verify from second account) | No for N1; Yes for A6 verification | 1-2 d + experiment |
| 6 | Crossfade option 1 (fade in/out), then option 2 spike | No | 1-2 d + spike |
| 7 | J3 Jam: reconstruct social-connect protobuf RPCs + dealer | Yes + Premium | multi-day/unknown |

## 7. Security and privacy notes

- **`sp_dc` cookie** is equivalent to a long-lived login for the account's web session. If added, accept
  it only in a dedicated "Advanced / Connect account" field, store in the OS keyring via
  `SecretStore`, never log or display it, never send it anywhere except `open.spotify.com` and
  `accounts.spotify.com`, and delete on sign-out. Prefer librespot Login5 if the login flow can be
  changed, since no extra secret is then handled by Spline.
- **Tokens** (web access token, client token) must not appear in logs, crash reports, or the repo.
  Bundle extraction code must fetch from `open.spotify.com`/`open.spotifycdn.com` only.
- **Rate limits / bans**: these endpoints are not rate-limit documented; be conservative (cache,
  debounce, no background scraping). The web token response itself warns that use is outside the
  Developer Terms; expose the feature as opt-in "unofficial" and show a one-time notice.
- **Privacy truthfulness**: `A6` local-only mode must not be labelled "Private session" as if Spotify
  stops publishing. `J2` hide/show must call `/hidden/state` + `/hide` rather than hiding UI rows.
  Friend activity shows other people's data: fetch only for users the account follows, cache briefly,
  no persistence to disk.
- **DRM**: audio files stay encrypted; never save decrypted audio, never persist audio keys, never
  proxy/stream Spotify audio through third-party sources. `Canvas` videos are public CDN URLs returned
  by Spotify's query; playing them is fine, do not cache or re-host.
- **Account changes**: Blend creation, follow/unfollow, queue changes, playlist clear, Jam are
  server-side mutations. Require an explicit user click, confirm in the UI, never batch silently;
  show failures instead of optimistic success.

## 8. Manual test steps

Setup (Node 26; writes `/tmp/opencode/research/token.json`):

```bash
cd /tmp/opencode/research
node mktoken.mjs       # fetches bundle, derives TOTP v61, calls /api/token, saves token.json
export TOKEN=$(node -e 'console.log(JSON.parse(require("fs").readFileSync("/tmp/opencode/research/token.json","utf8")).accessToken)')
```

If `mktoken.mjs` is missing, it is reproduced by the rules in §2.1 (secret decode = per char
`ord(c) ^ (i % 33 + 9)`, decimal concat, ASCII bytes; HMAC-SHA1, 30 s step, 6 digits, server time from
`https://open.spotify.com/api/server-time`; request
`https://open.spotify.com/api/token?reason=init&productType=web-player&totp=<code>&totpServer=<code>&totpVer=<n>`).

Pathfinder helper:

```bash
pq() { # $1 operationName, $2 sha256Hash, $3 variables JSON
  printf '{"variables":%s,"operationName":"%s","extensions":{"persistedQuery":{"version":1,"sha256Hash":"%s"}}}' "$3" "$1" "$2" > /tmp/pq.json
  curl -sS -X POST 'https://api-partner.spotify.com/pathfinder/v2/query' \
    -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' -H 'accept: application/json' \
    -H 'app-platform: WebPlayer' -H 'spotify-app-version: 1.3.16.2457.g754b8193fabf' \
    -H 'origin: https://open.spotify.com' -H 'referer: https://open.spotify.com/' \
    --data-binary @/tmp/pq.json
}
```

Examples verified on 2026-12-24 (curl may return 403 "Client/request not allowed" from some edges; if so
use the Node helper `node runpq_node.mjs batch.json`, which is what produced the saved probes):

```bash
pq queryArtistRelated 3d031d6cb22a2aa7c8d203d49b49df731f58b1e2799cc38d9876d58771aa66f3 '{"uri":"spotify:artist:0OdUWJ0sBjDrqHygGUXeCF"}' | head -c 300
pq queryTrackCreditsGroupedModal c5ac6204bd7548b8c191923166af82bd119ae3ac6d775354d56ed0dbe54bba3d '{"trackUri":"spotify:track:4cOdK2wGLETKBW3PvgPWqT","contributorsLimit":100,"contributorsOffset":0,"enableAiDisclosure":false}' | head -c 300
pq browseAll dbd8b55e09a58afc52eab438bc228ba28fd72ac2f2148c6c26354980e4579001 '{"pagePagination":{"offset":0,"limit":10},"sectionPagination":{"offset":0,"limit":99},"browseEndUserIntegration":"INTEGRATION_WEB_PLAYER"}' | head -c 300
pq browseSection aedbffb7d84e1d6cad0f77800c8d5d1e489044dc269e9ffe445a55ee2a9b1247 '{"pagination":{"offset":0,"limit":20},"uri":"spotify:section:0JQ5IMCbQBLzwPB4c0tWSP","browseEndUserIntegration":"INTEGRATION_WEB_PLAYER","isAgeAssuranceEpisodesEnabled":true}' | head -c 300
pq searchUsers 8f358dd82e62f61dd4ceaa9f8cd0889e644c9b707f1b724fbfb356a757cb7e5a '{"searchTerm":"spotify","offset":0,"limit":10,"numberOfTopResults":5}' | head -c 300
```

spclient examples (auth header alone is enough from Node; curl worked with full browser headers at
first capture and is worth retrying with `-A` browser UA if refused):

```bash
# Radio for a track (JSON) -> radio playlist URI
curl -sS "https://spclient.wg.spotify.com/inspiredby-mix/v2/seed_to_playlist/spotify:track:4cOdK2wGLETKBW3PvgPWqT?response-format=json" -H "authorization: Bearer $TOKEN"

# Playlist recommendations
curl -sS -X POST 'https://spclient.wg.spotify.com/playlistextender/extendp/' -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' --data '{"playlistURI":"spotify:playlist:37i9dQZF1DXcBWIGoYBM5M","trackSkipIDs":[],"numResults":5}' | head -c 300

# Public profile (JSON; switch Accept to application/x-protobuf for protobuf)
curl -sS 'https://spclient.wg.spotify.com/user-profile-view/v3/profile/spotify?playlist_limit=10&artist_limit=10&episode_limit=10&market=FR' \
  -H "authorization: Bearer $TOKEN" -H 'accept: application/json'

# Listening activity (anon returns {"entities":[]}; requires user token for data)
curl -sS -X POST 'https://spclient.wg.spotify.com/listening-activity/v1/feed' -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' --data '{"unused":true,"resultLimit":100}'
curl -sS -X POST 'https://spclient.wg.spotify.com/listening-activity/v1/hidden/state' -H "authorization: Bearer $TOKEN" \
  -H 'content-type: application/json' --data '{"username":"spotify"}'

# Buddy list (anon returns 400; needs user token)
curl -sS 'https://guc-spclient.spotify.com/presence-view/v1/buddylist' -H "authorization: Bearer $TOKEN"

# Blend create (anon returns 400; needs user token)
curl -sS -X POST 'https://spclient.wg.spotify.com/blend-invitation/v1/generate?market=from_token' -H "authorization: Bearer $TOKEN"

# Track metadata protobuf (hex id for 4cOdK2wGLETKBW3PvgPWqT is 8a37517ba69f47c3aeeee164eecee933)
curl -sS 'https://spclient.wg.spotify.com/metadata/4/track/8a37517ba69f47c3aeeee164eecee933?market=from_token' \
  -H "authorization: Bearer $TOKEN" -H 'accept: application/x-protobuf' -o track.pb
```

User-token tests once a credential exists: add `Cookie: sp_dc=<value>` to the `/api/token` request
(`reason=transport&productType=web_player`, same TOTP; do not paste cookies into chat/logs), then repeat
the listening-activity, buddylist, blend, followUsers, rootlist-changes and connect-state probes above
and expect non-empty bodies instead of 400/"not authorized". Login5 test needs a librespot login that
stores credentials.

## 9. Limits, open questions, and what was not verified

- No Spotify user account/cookie was available: every "user-token" feature is AUTH-REQUIRED by
  evidence, not success-verified. Whether `sp_dc`→web-token succeeds on `blend-invitation`,
  `listening-activity/v1/feed`, `set_queue`, and `context-resolve/v1/autoplay` is inferred from the
  web player's own calls and from SpotAPI/psst/spotifusion code.
- Edge fingerprinting: curl got 403 on api-partner from this host after an initial success while Node
  fetch stayed 200. Rust reqwest/rustls behaviour is unknown; plan a graceful "internal features
  unavailable" state.
- Hash churn: all 64-hex hashes are for web-player build `1.3.16.2457.g754b8193fabf` (2026-12-24).
  Extraction must run against the live bundle; add a diagnostic when a query returns
  `PersistedQueryNotFound`.
- `queryArtistRelated` etc. may be region/market influenced (the sandbox resolved market FR for
  profiles; search results showed French editorial playlists). Pass `market`/`locale` where the schema
  accepts it; otherwise label content as Spotify's default for the request IP.
- `set_queue` acceptance when source == target == our device id, and required `queue_revision`, are
  unverified; `Spirc` already handles incoming `SetQueueCommand`.
- `DeviceInfo.is_private_session` effect on server-side privacy is unverified and needs a librespot
  patch plus a second account to observe.
- Jam's protobuf RPC transport was mapped only at the surface (method names, session-info GET).
- Account plan via `accountAttributes` shape was not verified; SpotAPI's account-page scraping is the
  documented alternative.
- `searchDesktop` variables were verified with limit 10 and 50; whether the Web API's 10-limit applies
  to other clients is not relevant here since Spline would use this internal query.
- `profile/{user}/following` returned 401 anonymously even for `spotify`; own following list requires
  the user token and was not tested.
- No true "delete playlist object" endpoint was found; absolute deletion may not exist for third-party
  clients at all.

## 10. Sources and citations

Live probe files (all under `/tmp/opencode/research/`): `capture_out.json` (Chromium capture of
`/api/token` + home queries + headers), `flow_probe.mjs` (TOTP → token → clienttoken → pathfinder),
`mktoken.mjs`, `probes/*.json` (pathfinder responses), `spclient/*.out|hdr` (REST responses),
`pq_all.txt` (189 operations), `chunk_map.json` (chunk URLs), `pages_summary.txt`, `batch*.json`,
`runbatch.mjs`, `probe.sh`, `sp.sh`, `np.mjs`, `runpq_node.mjs`.

Repositories cloned under `/tmp/opencode/refs/` (shallow, HEAD on 2026-12-24):
- `librespot-org/librespot` @15e02e8 (2026-11-07): `core/src/spclient.rs:158,675-762,879-925`;
  `core/src/cache.rs:264`; `core/src/audio_key.rs:81-125`;
  `playback/src/player.rs:564-596,1113,1425-1445,1610-1617`; `connect/src/spirc.rs:408-435,1150-1151,1655-1680`;
  `connect/src/state/handle.rs:37-41`; `connect/src/context_resolver.rs:228-242`.
- `aome510/spotify-player` @076cf9a (2026-12-23), also at `/tmp/ref-spotify-player`:
  `spotify_player/src/client/mod.rs:1033-1062` (radio via hm://autoplay-enabled + radio-apollo),
  `spotify_player/src/auth.rs:58-86` (Cache::new audio cache), `spotify_player/src/config/mod.rs:224,506`
  (autoplay config).
- `Aran404/SpotAPI` @5ca1e91 (2026-12-23): `spotapi/_protocol/routes.py:13-53`;
  `spotapi/_protocol/totp.py:13-90`; `spotapi/session.py:891-990`; `spotapi/blend.py:31-70`;
  `spotapi/playlist.py:82-190,257-272,674-681`; `spotapi/profiles.py:27-46,164-170`;
  `spotapi/player.py:447-507`; `spotapi/catalogue.py:1145-1215`; `spotapi/stats.py:1-90`;
  `spotapi/account.py:114-121`; `spotapi/models/account.py:82-110`.
- `redretep/spotifusion` @ddb3814 (2026-11-08): `docs/api/feature-inventory.md` (all rows; related :50, delete :104, private :129, Jam :155),
  `docs/api/SESSION.md:10-95,305-380` (tokens, hosts, dealer, connect-state commands),
  `base/api-spotify/src/main/kotlin/app/myspoti/spotify/SpotifyBlends.kt:20-110`,
  `.../SpotifyMore.kt:209-335` (buddy list hosts, private session stub, friend activity).
- `crmne/spotifast` @ba12842 (2026-12-23): `docs/_reference/what-spotify-allows.md:138-289` (new releases :138, radio/autoplay :150, listening activity :159, offline :280, crossfade :282, private session :287)
  (radio/autoplay via context resolver, listening activity, new releases, offline/crossfade limits);
  `src/session_reads.rs:1385-1625` (live listening activity + buddy list fallback);
  `src/new_releases.rs:75-130` (queryWhatsNewFeed); `src/api/gateway.rs:341-345`.
- `jpochyla/psst` @8f7da60 (2026-12-20): `psst-gui/src/webapi/client.rs:141-156,195-199,1238-1250,
  1359-1432,2086-2100` (Login5 partner auth, OAuth rejection, autoplay protobuf, legacy credits, radio);
  `psst-core/src/player/mod.rs` and `psst-core/src/audio/` (own decode/queue pipeline).
- `valeriangalliat/spotify-buddylist` @cddceed (2025-05-31): `index.js:36-95` (TOTP v5, sp_dc token,
  buddylist endpoint).
- `hrkfdn/ncspot` @5a58037 (2026-12-19): `src/queue.rs:138-285` (local queue remove/clear/shift).
- `Lelonio/Square` @6f77d78 (2026-12-22): `docs/playback-core.md` (Soloist handover, own queue vs
  librespot; queue lived in Soloist, not librespot).
- `spicetify/cli` @b86c277 (2026-12-22): `src/jsHelper/spicetifyWrapper/platform.js:1-120`
  (`Spicetify.Platform` proxies internal Platform APIs/Registry; no direct endpoint logic for these
  features).
- `KRTirtho/spotube` @8fbb86e (2026-12-07), `Spotifyd/spotifyd` @6af1e48 (2026-02-10): checked; Spotube plays third-party audio sources (not used,
  policy), spotifyd only exposes librespot's `cache_path`/`max_cache_size`/`no_audio_cache` config
  (`spotifyd/src/config.rs`), confirming the encrypted-cache model.

External URLs referenced above:
- https://github.com/librespot-org/librespot/issues/598 (offline playback)
- https://github.com/librespot-org/librespot/issues/152 (support saving audio files)
- https://github.com/librespot-org/librespot/issues/22 (cache metadata and audio keys)
- https://github.com/kyledickey/sptui (web search quote: "Spotify has no real delete… owner unfollow")
- https://github.com/Aran404/SpotAPI · https://github.com/redretep/spotifusion ·
  https://github.com/crmne/spotifast · https://github.com/valeriangalliat/spotify-buddylist ·
  https://github.com/jpochyla/psst · https://github.com/aome510/spotify-player ·
  https://github.com/librespot-org/librespot · https://github.com/hrkfdn/ncspot ·
  https://github.com/Lelonio/Square · https://github.com/spicetify/cli

## Appendix A — Operation hashes used or relevant (web-player build 1.3.16.2457.g754b8193fabf)

| operationName | sha256Hash | variables (verified shape; extras may exist) | live |
|---|---|---|---|
| queryArtistRelated | `3d031d6cb22a2aa7c8d203d49b49df731f58b1e2799cc38d9876d58771aa66f3` | `{uri}` | 200 anon |
| queryArtistOverview | `eafb1620d783ece118e72fbfede2b0064483e029d3c1aafafa1c2de0e25a89e7` | `{uri,locale:"",preReleaseV2:false,includeMusicVideoPreviews:true}` | 200 anon |
| queryArtistAboutModal | `702e29a866e0b4b4fabdf974454512a2c32d93643b1969b7a3a0dd92084f05f6` | `{artistUri}` | 200 anon |
| queryArtistAppearsOn | `9a4bb7a20d6720fe52d7b47bc001cfa91940ddf5e7113761460b4a288d18a4c1` | `{uri,offset,limit}` | 200 anon |
| queryArtistPlaylists | `54f7e5a5a2af05b7dc98526df376a46c6b15c05440c8dfdc8f6cecb1a807eca7` | `{uri,offset,limit}` | 200 anon |
| queryArtistDiscoveredOn | `71c2392e4cecf6b48b9ad1311ae08838cbdabcfd189c6bf0c66c2430b8dcfdb1` | `{uri,offset,limit}` | 200 anon |
| queryArtistFeaturing | `20842d6d9d2d28ef945984b68cb927bb33edd00eab84a8da1667def21f1f2c54` | `{uri,offset,limit}` | 200 anon |
| queryArtistDiscographyAlbums | `5e07d323febb57b4a56a42abbf781490e58764aa45feb6e3dc0591564fc56599` | `{uri,offset,limit}` | 200 anon |
| queryArtistRelatedVideos | `7c391a047143eff8a698121b8b55e92cdc2c862f92870f10899bd3ed7d1a9f01` | `{uri,showMapped,showUnmapped,limit,offset}` | 200 anon |
| queryArtistMinimal | `53d3f76582c49ad0a05dc685955f20dc2a5f2209b192e5446e5e4e623ce23a48` | `{uri}` | 200 anon |
| ArtistConcerts | `ef53c43b865496b9890b7167eab1dc614a8949ef9451b3c41184ea888de8bd2b` | `{artistUri,includeNearby:false}` | 200 anon |
| queryTrackCreditsGroupedModal | `c5ac6204bd7548b8c191923166af82bd119ae3ac6d775354d56ed0dbe54bba3d` | `{trackUri,contributorsLimit,contributorsOffset,enableAiDisclosure}` | 200 anon |
| getTrack | `e7b1bf4e95cb3d733d48b442f93006e9712fd504e8b88d7a82e6e3bac9306a6b` | `{uri,includeVideoAssociationItems,includeMusicVideoPreviews}` | 200 anon |
| queryAlbumMerch | `3ef44ed6f17be67299538fe77faffab4075aeaf9e1085f10fc835592266711b5` | `{uri}` (album) | 200 anon |
| trackPreview | `fc26ffc7a1a4f93bd4c2d705649f7dba1de34005b3dc2915549847a9959405d8` | `{uris:[...]}` | 200 anon |
| canvas | `575138ab27cd5c1b3e54da54d0a7cc8d85485402de26340c2145f0f6bb5e7a9f` | `{trackUri}` | 200 anon |
| browseAll | `dbd8b55e09a58afc52eab438bc228ba28fd72ac2f2148c6c26354980e4579001` | `{pagePagination,sectionPagination,browseEndUserIntegration}` | 200 anon |
| browsePage | `b59fec47e2f28e739e0932e3213132c4feea2d7b0c931872d7d636e83f9d4796` | `{pagePagination,sectionPagination,uri,browseEndUserIntegration,includeEpisodeContentRatingsV2}` | 200 anon |
| browseSection | `aedbffb7d84e1d6cad0f77800c8d5d1e489044dc269e9ffe445a55ee2a9b1247` | `{pagination,uri,browseEndUserIntegration,isAgeAssuranceEpisodesEnabled}` | 200 anon |
| searchDesktop | `dd4baf2c2759133c5422531bda654eadd8363589991778e0496abb8b9d9a40bc` | `{searchTerm,offset,limit,numberOfTopResults,includeAudiobooks,includeArtistHasConcertsField,includePreReleases,includeAlbumPreReleases,includeAuthors,includeEpisodeContentRatingsV2,isPrefix,sectionFilters:["GENERIC"]}` | 200 anon (limit 10 & 50) |
| searchUsers | `8f358dd82e62f61dd4ceaa9f8cd0889e644c9b707f1b724fbfb356a757cb7e5a` | `{searchTerm,offset,limit,numberOfTopResults}` | 200 anon |
| searchGenres | `9e1c0e056c46239dd1956ea915b988913c87c04ce3dadccdb537774490266f46` | `{searchTerm,offset,limit}` | 200 anon |
| searchAlbums | `202cb3305e31e5a0767ba7925f28bd728cf8f8b0217e6da43909056071cd70e9` | `{searchTerm,offset,limit,...}` | not run (repo) |
| fetchPlaylist | `5c94045b048151be305a86df3e5c339309cbe07082e2f7975dbf14b055b06e6b` | `{uri,offset,limit,enableWatchFeedEntrypoint,includeEpisodeContentRatingsV2}` | 200 anon |
| home | `b15801631eddd11480e2ffff75f2e7e68678c3f2fa4e9893829ee6b7dff1ff0b` | `{includeHomeChapterVideoCards:false,homeEndUserIntegration:"INTEGRATION_WEB_PLAYER",timeZone,sp_t,facet:"",sectionItemsLimit:10,includeEpisodeContentRatingsV2:true}` | 200 anon |
| queryNpvArtist | `79984b3f170e702f3bcb165fd9a615909969bf765c16d5cbed2a85ee8cc5abfa` | `{artistUri,trackUri,enableRelatedAudioTracks:true,enableRelatedVideos:true}` | 200 anon |
| npvV2TrackSupplementalSections | `c6872e5de609e2ef41dac4d652de4f4b89a372dfbedb147d675043fb2c34d065` | `{uri,trackUri,enableRelatedVideos:true}` | 200 anon |
| npvPageContent | `6e58365b05723c3f917b0df611cbd11dae31d36cc3e71a8dd73d72300b663b46` | `{uri,endUserIntegration:"INTEGRATION_WEB_PLAYER",playContextUri,nowPlayingUri}` | 200 anon (empty sections) |
| queryShowMetadataV2 | `7bf63b90dd8f0390e0973bf9ad40ee340732153ee45d942d251183aaa35d4714` | `{uri}` | not run |
| queryPodcastEpisodes | `3539d746cf882f3909660de40b4ef472b3f5893a0761d617c282541de5d412c5` | `{uri,offset,limit}` | not run |
| profileAttributes | `08ffb4730af3746e04a8301396f20875dbbce10c75243803091a9274eacc8ac0` | `{}` | auth required |
| accountAttributes | `01805c22bd969e0b50158df8de742772f9f6b8c8dc8fd3ba874431f153acec0c` | `{}` (inferred) | auth required |
| userTopContent | `61b7353d3625780022dbc63d459eb64cd609e7e5e2a820f9160d65030efe2e15` | `{includeTopArtists,topArtistsInput:{offset,limit,sortBy:"AFFINITY",timeRange},includeTopTracks,topTracksInput:{...}}` | auth required |
| followUsers / unfollowUsers / isFollowingUsers | `c00e0cb6c7766e7230fc256cf4fe07aec63b53d1160a323940fce7b664e95596` | `{usernames:[...]}` / `{uris:[...]}` | auth required ("Anonymous user is not authorized to perform 'follow'") |
| userAccountId | `c56c2b33c2ded49960530771844ed482ffc1518169fb3d0dda91ac1608b019e2` | `{uri}` | 200 anon |
| queryWhatsNewFeed | `d889c8c936ab192af8ced595427f5ba2acdf63478fdc0a181c8d477f8322630e` | from Spotifast `new_releases.rs:121` | not run |
| similarAlbumsBasedOnThisTrack | `1d1f93a737498adca2c892c73af87fc0b052afe4e1a33c989540c32413dfae17` | `{uri,limit,albumsOnly}` | 200 anon (captured in page) |
| internalLinkRecommenderTrack | `642923b2e705fceb9984697c1620fecd42615fd8b116b8a9faf2786b389d3e4a` | `{uri,limit}` | 200 anon (captured in page) |

The complete 189-operation list is in `/tmp/opencode/research/pq_all.txt`; hashes must be refreshed
from the live web-player build for any release.

## Appendix B — auth-required behavioural evidence (anonymous token) and what to expect with a user token

| Probe | Anonymous result | Expected with user token |
|---|---|---|
| `profileAttributes {}` | 200 + GraphQL error "User is not authorized" | `{me:{profile:{uri,username,name,avatar,accountId,...}}}` |
| `accountAttributes {}` | same "User is not authorized" | account/product fields (shape not verified) |
| `followUsers {usernames:["spotify"]}` | 200 + "Anonymous user is not authorized to perform 'follow' operation" | mutation success |
| `listening-activity/v1/feed` | 200 `{"entities":[]}` | entities array with userEntity/followEntity activities |
| `listening-activity/v1/hidden/state` | 200 `{"state":"NOT_ELIGIBLE"}` | `VISIBLE_CAN_HIDE` / `HIDDEN_CAN_UNHIDE` |
| `presence-view/v1/buddylist` (spclient + guc) | 400 empty | `{"friends":[...]}` |
| `blend-invitation/v1/generate` | 400 empty | `{"invite":"https://open.spotify.com/blend/..."}` |
| `context-resolve/v1/autoplay` (POST protobuf) | 400 "user id required" | autoplay `Context` pages |
| `radio-apollo/v3/tracks/{uri}` | 400 empty | station JSON (librespot path) |
| `social-connect/v2/sessions/info/{id}` | 404 `"Session not found"` | session info JSON |
| `connect-state/v1/player/command/from/x/to/x` | 500 (bogus ids) | `{"ack_id":...}` and dealer push |
| `user-profile-view/.../following` (for `spotify`) | 401 | following list protobuf |
| `user-profile-view/.../followers` | 200 protobuf | same |

## 11. Implementation status (strand s16)

Implemented in `app/crates/spline-core` without edits to `spline-app` or `site/`.
New files: `spotify/internal.rs`, `spotify/internal_pq.rs`,
`spotify/internal_api.rs`, `examples/internal_live_probe.rs`,
`tests/internal_api_tests.rs`, `tests/fixtures/internal/`.
New crates: `hmac`, `sha1`, `regex` in `spline-core` (`app/Cargo.lock` updated).

Live Rust probe output (2026-12-24, anonymous token, reqwest/rustls + browser
headers + HTTP/2, no 403):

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

### Status table

| # | Feature | Core trait methods | Auth | Status | Notes / remaining strand |
| --- | --- | --- | --- | --- | --- |
| 1 | B4 Browse | `browse_all`, `browse_page`, `browse_section` | anon | Implemented + fixtures + local-server test; live anon probe `browseAll` 200 | `browsePage`/`browseSection` request shapes tested locally; captured Node responses mapped. UI needed. Cache 15 min. |
| 2 | B5 Radio + playlist recs | `radio_for_seed`, `playlist_recommendations` | anon | Implemented; live anon probe seed + extendp 200 | Radio fetches playlist via existing Web API. UI needed. |
| 2b | B5 Autoplay | `autoplay_context` | user for native; anon fallback | Implemented; radio fallback live-verified; native protobuf parser unit-tested; engine hook added in strand s18 | User-token `context-resolve/v1/autoplay` response not captured live. Engine calls it on queue-end `stopped` when enabled, appends/plays autoplay tracks; `SessionConfig.autoplay = Some(bool)` set at engine start; setting toggle restarts engine. Live playback untested. |
| 3 | E2 Related artists | `related_artists` | anon | Implemented; live anon probe 200 | UI row needed. Cache 24 h. |
| 4 | D4 Credits | `track_credits` | anon | Implemented; live anon probe 200 | UI modal/panel needed. Cache 24 h. |
| 4b | C11 Delete owned playlist | (existing paths) | user for rootlist | Not changed | Clear+remove workaround still needs UI/engine work; no true delete endpoint found. |
| 5 | C2 Profiles + user search | `user_profile`, `search_users`; `search_page(..., "users", ...)` routes internal | anon | Implemented; live anon probe profile + searchUsers 200 | UI pages/search filter needed. Cache 5 min profiles. |
| 5b | C2 Follow/unfollow/followed | `follow_user`, `unfollow_user`, `followed_users` | user (`sp_dc`) | Implemented; local-server tested | Production with user token untested (no cookie). Clear auth hint implemented. |
| 6 | J2 Friend Activity | `friend_activity`, `friend_hidden_state`, `friend_hide` | user (`sp_dc`) | Implemented; feed + buddy fallback + traits enrichment; local-server tested | Production user token untested. Polling only, no dealer. Cache 30 s, no disk. Name resolution via profile endpoint and track via Web API. UI needed. |
| 7 | J3 Jam | none | user + Premium | Not implemented | Deferred per research; protobuf/dealer RE still needed. |
| 8 | A6 Private session | `set_private_session` | none | Honest unsupported error (default trait) | No web API. Needs patched librespot `DeviceInfo.is_private_session` or local-only toggle; UI must label honestly. |
| 9 | A5 Account plan/followers | `account_info` | user (`sp_dc`) | Implemented; followers via public profile live-verified; plan via `accountAttributes` local-tested | Production `accountAttributes` shape and web plan card untested. Plan falls back to product name. UI card needed. |
| 10 | B3 Blend | `blend_create`, `blend_join`, `blend_leave` | user (`sp_dc`) | Implemented; local-server tested | Production user token untested; bodies/shapes inferred from SpotAPI/spotifusion. UI dialog already exists in mock; needs real wiring + explicit confirm. |
| 11 | D8/D9 Queue edits | `queue_clear` (+ existing remove/reorder/undo) | engine / user session | Strand s18: local `QueueOverlay` implemented; `set_queue` best-effort push implemented; remote/no-engine mode returns honest unsupported | Works only while integrated Spline engine is active: remove/reorder/undo/clear mutate overlay, `Spirc::load` drives next/back, Connect `set_queue` from/to own device attempted with Spirc-compatible revision hash. `can_reorder`/`can_undo_remove` true when local control active. Live set_queue acceptance untested. |
| 12 | N1 Cache/offline | `cache_info`, `clear_cache`, `prefetch`, `offline_state` | none | Strand s18: real prefetch implemented through librespot `AudioFile::open`/`fetch_next_and_wait`; cache clear contents-only; offline state engine/auth/error | Prefetch needs running engine + cache folder; bounded concurrency 2, cancellable, max 20 tracks, accepted = queued. Encrypted cache speeds replay only; playback still fetches audio key online; NO decrypted audio saved, NO offline streaming claim. Live cache warm untested. |
| 13 | H3 Now Playing panel | `now_playing_panel` | anon | Implemented; fixtures + local-server tested; live anon endpoints captured in research | Combines `queryNpvArtist`, supplemental, optional about, preview, canvas, credits; cache 24 h. UI panel needed. |
| 14 | M2 Crossfade | `AudioSettings.crossfade_ms` | none | Strand s18: fade-through-silence envelope (option 1) shipped in DspChain; option 2 overlap not shipped | Fade-in on track start, fade-out over last `crossfade_ms` from position/duration events, works with gapless; no overlapping tracks. Audible quality/fade boundary untested live. |
| 15 | Token/transport client | `set_web_cookie`, `clear_web_cookie`, `web_token_status` | none | Implemented; live anon mint verified; `sp_dc` user token local-tested | Bundle cache 12 h in `$XDG_CACHE_HOME/spline/internal`; `sp_dc` only in `SecretStore` key `spotify.web.sp_dc`; logout clears. |

### Search pagination note (s16)

`search_web_tracks(query, offset, limit)` uses `searchDesktop` with limit clamped
to 50 and returns `SearchResultSet`. `search_page(query, "users", ...)` routes to
the internal `searchUsers` query and maps results to `SearchItem { kind: "user" }`;
the public Web API `/search` still never receives `type=user`. Public behaviour
for other filters stays unchanged.

### Operation table note

All hashes used are in `PERSISTED_QUERIES` in `spotify/internal_pq.rs`. The table
now includes every operation from Appendix A plus `changeAttributes` and
fallback names for shared/alternate operations. Spotify can rotate hashes:
`PersistedQueryNotFound` returns an error naming the operation and saying to
refresh `internal_pq.rs`. Live bundle parsing for secrets is done at token mint
time. The full bundle is cached for 12 h.

### Untested items (honest list)

- Any user-token production path (`sp_dc` cookie): token mint, follow/unfollow,
  followed list, friend feed/hide, Blend, account attributes, native autoplay.
- Production `accountAttributes` plan fields; account overview web plan card is
  not implemented.
- `context-resolve/v1/autoplay` response protobuf schema on a real account.
- Real backend prefetch and queue clear/set_queue are implemented in strand s18 but were not tested against a live Premium account/device (no audio output or account in this sandbox).
- Corners of `queryNpvArtist`/supplemental merch and related-video shapes with
  non-empty production data (mapped from documented shapes; empty in captures).
- `browsePage`/`browseSection`/`searchDesktop` Rust live calls were not repeated
  in the probe; their captured Node responses and request shapes are tested
  offline, and the live Rust client worked on eight other operations without 403.

### Engine status addition (strand s18)

Strand s18 implemented the engine-side work from §4.12, §4.2, §4.13, and
§4.15 in `spline-core` only (`spline-app`/`site` untouched, version 0.1.2):

- **Queue (D8/D9):** `src/queue.rs` queue overlay + fake-engine unit tests;
  `RealBackend` remove/reorder/undo/clear and `queue_add` overlay updates when
  the integrated engine is active; `can_reorder`/`can_undo_remove` true only
  when local queue control is active; next/back/autoplay drive
  `Spirc::load(LoadRequest::from_tracks(...))` through an engine command; Connect
  `set_queue` best-effort POST from/to own device id with Spirc-compatible queue
  revision hash. No engine (remote Web API) still returns honest unsupported.
- **Autoplay (B5):** `AudioSettings.autoplay` persisted (default true);
  `SessionConfig.autoplay = Some(bool)` at engine start; toggle stops the engine
  so next play picks up the new value; queue-end `stopped` event triggers
  `autoplay_context(last_track)` and overlay playback. Tests cover radio
  fallback vs context-resolve selection; live autoplay untested.
- **Cache/offline/prefetch (N1):** `cache_info` path/bytes/files; `clear_cache`
  removes cache folder contents only with root/shallow/home/symlink guards;
  `prefetch` warms encrypted librespot cache via public `AudioFile::open` +
  `fetch_next_and_wait` with concurrency 2, cap 20, cancellation, honest errors
  without engine/cache; `offline_state` reports engine/auth/error. No decrypted
  audio or keys saved, no offline streaming claim.
- **Crossfade (M2):** `AudioSettings.crossfade_ms` (0..=12000) + smooth
  fade-in/out envelope in `DspChain` driven by position/duration events and
  DSP tests. Option 1 only (fade through silence); dual-player overlap is not
  shipped and no half-wired code remains.
- **Tests added:** `src/queue.rs` (5 state-machine/fake-engine tests),
  `src/dsp.rs` (3 fade tests), `src/prefetch.rs` (2 plan/format tests), and
  `tests/engine_tests.rs` (7 tests: cache stats/clear guards, prefetch errors,
  queue/prefetch no-engine errors, offline state, settings persistence/migration,
  autoplay fallback selection, pure overlay/prefetch logic).
- **Live-untested:** Connect `set_queue` from/to own device acceptance and
  queue_revision behaviour; actual overlay-driven playback/auto-advance redirect
  on a real audio device; live autoplay queue-end playback; live encrypted
  prefetch save timing; audible crossfade quality/timing on real hardware.

### Search all filters and safe audio sink (strand s26)

- `search_page(query, filter, offset, limit)` routes every non-user filter to a
  single `searchDesktop` persisted query when `prefer_internal_search` is true
  and the `sp_dc` cookie gives a first-party user token. Without that token it
  uses Web API `/search` with the user OAuth token. The response parser covers
  `tracksV2`, `artists`, `albumsV2`, `playlists`, `podcasts`, `episodes`,
  `audiobooks`, and `users`; `map_search_desktop_items` preserves the Web API
  `all` order: track, artist, album, playlist, show, episode, audiobook.
- The live probe on Dec 25 2026 returned HTTP 200 for `searchDesktop` with
  native variables (`includeAudiobooks: true`, `includeAlbumPreReleases:
  false`, `isPrefix: null`, `sectionFilters: ["GENERIC"]`) and all sections
  populated. A trimmed live fixture is in
  `tests/fixtures/internal/search_desktop_all.json`.
- A rejected `sp_dc` cookie enters a 30 s token failure cooldown to prevent
  token mint spam. `/get_access_token` fallback runs only after HTTP 400.
- A 429 from internal search is returned as `RateLimited` without a Web API
  fallback; the shared gate blocks further requests until the deadline.
- Audio: the fork rodio backend probe was removed. `audio_output.rs` opens one
  default-config stream without `supported_output_configs`, and
  `streaming.rs::SplineSink` holds it for the player lifetime. macOS CoreAudio
  behavior remains LIVE-UNTESTED.


## Strand s36/s38 notes — internal-only production (v0.4.0)

This section supersedes the intermediate internal-first notes above.

### Wiring and authentication

- `RealBackend::new()` calls `finish_production_wiring()`: it sets
  `internal_only = true` and attaches an `EngineTokenBridge` when the internal
  client has no session source. `web_api_allowed()` is false in production, so
  normal reads, library flows, search, radio, autoplay, details, mutations, and
  playback metadata never call `api.spotify.com/v1`.
- `EngineTokenBridge` copies the live librespot session tokens:
  `session.login5().auth_token()` for the bearer and
  `session.spclient().client_token()` for the client token. Token refresh runs
  in the background: a 30 s maintenance loop refreshes when near expiry, with
  a 6 s timeout; the initial engine-install token fetch also has a 6 s timeout.
  A generation counter changes on install and clear. Background tasks check it
  before they write tokens or reset the refresh flag, so tasks from a previous
  engine session cannot overwrite a new session. `BridgeClearGuard` clears the
  bridge on engine exit or panic.
- Authentication is session-first. `user_token()`, `token()`, and
  `web_token_status()` try the live session token first and use the `sp_dc`
  cookie only as fallback. A rejected cookie cooldown does not block a live
  session. With a session source attached, Spline never mints an anonymous
  token. A not-ready session gives a typed auth error. Personalized caches
  clear when the session bridge first becomes ready. The optional `sp_dc`
  cookie still works for user tokens when no session source exists.
- Worker ticks never mint a cookie token. Autoplay requires a cached session
  or cached cookie user token; otherwise it defers to a later tick. Session
  metadata fallbacks are skipped on internal `RateLimited` errors and have a
  3 s timeout.
- `InternalEndpoints::from_env()` reads `SPLINE_INTERNAL_BASE` (points every
  internal service at one stub) plus per-service overrides:
  `SPLINE_INTERNAL_OPEN_BASE`, `SPLINE_INTERNAL_PATHFINDER_URL`,
  `SPLINE_INTERNAL_SPCLIENT_BASE`, `SPLINE_INTERNAL_BUDDY_BASE`,
  `SPLINE_INTERNAL_CLIENTTOKEN_URL`, and
  `SPLINE_INTERNAL_IMAGE_UPLOAD_URL`. `SPLINE_INTERNAL_CACHE` sets the bundle
  cache folder.

### Endpoint map (bundle-current)

| Area | Endpoint / persisted query |
|---|---|
| Home, profile, account | `home`, `profileAttributes`, `accountAttributes` |
| Search | `searchDesktop` (all non-user filters), `searchUsers` |
| Liked songs | `fetchLibraryTracks`, `addToLibrary`, `removeFromLibrary` (rootlist changes) |
| Saved library | `libraryV3` with filters `Albums`, `Artists`, `Podcasts & Shows`, `Audiobooks`; `getAudiobooksMetadata` |
| Playlists | `fetchPlaylist` (100-item pages, up to 100 pages), spclient `/playlist/v2/user/{user}/rootlist`, `/rootlist/changes`, `/playlist/v2/playlist`, `/playlist/v2/playlist/{id}/changes`, `/playlist/v2/playlist/{id}/register-image`, `addToPlaylist`, `removeFromPlaylist`, `moveItemsInPlaylist` |
| Track / album / artist / show / episode | `getTrack`, `getAlbum`, `queryAlbumTracks`, `queryArtistOverview`, `queryArtistRelated`, `queryArtistAboutModal`, `queryShowMetadataV2`, `queryPodcastEpisodes`, `getEpisodeOrChapter`, `queryBookChapters` |
| Radio / autoplay | spclient `/inspiredby-mix/v2/seed_to_playlist/{seed}`, `/playlistextender/extendp/`, proto `/context-resolve/v1/autoplay` |
| Recently played | spclient `/recently-played/v3/user/{user}/recently-played`, `fetchEntitiesForRecentlyPlayed` |
| Devices | spclient `/connect-state/v1/cluster` (local engine device appended when present) |
| Browse / credits / panels | `browseAll`, `browsePage`, `browseSection`, `queryTrackCreditsGroupedModal`, `queryNpvArtist`, `npvV2TrackSupplementalSections`, `trackPreview`, `canvas` |
| Social / Blend | `followUsers`, `unfollowUsers`, `/listening-activity/v1/*`, `/blend-invitation/*` |

Saved library lists (`fetchLibraryTracks`, `libraryV3`) and playlist tracks
(`fetchPlaylist`) paginate 100 items per page and stop on the reported total or
a short page. Saved library lists have a 50-page cap; playlist tracks have a
100-page cap. Playlist remove and reorder error when an item or target has no
UID; they do not silently succeed. Queue add without the integrated engine
returns an unsupported error; it does not fake a local queue.

### Rate limits and failure behavior

- Internal calls use per-host `RateLimitGates`: `open.spotify.com`,
  `api-partner.spotify.com`, `spclient.wg.spotify.com`,
  `guc-spclient.spotify.com` (buddy list), `clienttoken.spotify.com`, and
  `image-upload.spotify.com`. A 429 on one host does not block another host.
  Tests may share one gate with `with_rate_limit_gate`.
- `RealBackend::rate_limit_gate()`, `rate_limit_hold()`,
  `rate_limit_remaining_secs()`, and `retry_failed()` use the combined gate
  (Web API, auth, lyrics, and all internal host gates). The hold shows the max
  countdown, stays sticky at 0 s, and recovers with one manual probe after
  `retry_failed()` succeeds.
- Internal 429 responses return typed `SpotifyError::RateLimited`. Internal
  HTTP reads do not fall back to the public Web API.
- Liked Songs playback on an internal 429 serves stale cached tracks when
  available; otherwise it stores `PendingLikedPlay`, clears loading, shows a
  non-rate-limit "will retry shortly" message, and retries from `tick()` after
  the countdown and a successful gate probe. Playback errors and offline state
  sanitize any rate-limit wording, so playback never shows rate-limit text.
- Person/session metadata fallbacks run in parallel through a `JoinSet` capped
  at 8 concurrent tasks; album/playlist fallbacks cap at 200 tracks, episodes
  at 50, artist top tracks at 10, albums/singles at 12.

### Verification

- `cargo fmt --check`; `cargo clippy -p spline-core --all-targets -- -D warnings`;
  `cargo test -p spline-core` (including `tests/internal_api_tests.rs` with
  production-wiring, session token, per-host gate, radio/autoplay, liked 429,
  pagination, UID, queue-add, cluster devices, and delayed-session tests);
  `cargo test -p spline-core --no-default-features --features mock`;
  `cargo check -p spline-app`; `cargo build --release -p spline-core`.
- `scripts/slow-server-check.sh` uses a local internal stub and asserts zero
  public Web API calls, only route-scoped Home+Search and Library(Playlists)
  operations, and smooth settled frames.
- `scripts/rate-limit-check.sh` uses a local internal 429 stub and asserts zero
  public Web API calls, one sticky internal hold with at most one auto retry,
  no secondary request burst, and smooth settled frames.

Live acceptance of Login5, keymaster, pathfinder, spclient, and bundle rotation
on a real Premium account cannot be verified in this sandbox. The captured
bundle and the recorded research fixtures cover some shapes. New s36/s38/s42
fixtures (`library_tracks.json`, `library_albums.json`,
`library_artists.json`, `library_shows.json`, `library_audiobooks.json`,
`audiobooks_metadata.json`, `radio_playlist.json`, `cluster_empty.json`) are
synthetic and handcrafted from documented shapes; they are not recorded
Spotify responses.
