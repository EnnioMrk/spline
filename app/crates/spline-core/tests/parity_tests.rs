//! Parity tests for podcasts, audiobooks, playlist management, local scan,
//! audio settings persistence, DSP math, and mock backend parity.

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};
use spline_core::backend::mock::MockBackend;
use spline_core::backend::real::RealBackend;
use spline_core::backend::Backend;
use spline_core::dsp::{Biquad, DspChain, Equalizer, Normalizer, SpeedResampler, DSP_SAMPLE_RATE};
use spline_core::models::*;
use spline_core::spotify::api::{
    parse_spotify_reference, validate_playlist_cover, PLAYLIST_COVER_MAX_BYTES,
};
use spline_core::storage::{FileSecretStore, MemorySecretStore, SecretStore};

use support::{
    backend_with_token, paging, test_config, track_json, valid_token, Request, Response, TestServer,
};

fn show_json(id: &str, name: &str) -> Value {
    json!({
        "id": id,
        "uri": format!("spotify:show:{id}"),
        "name": name,
        "publisher": "Spline Audio",
        "description": "A show about sound.",
        "explicit": false,
        "total_episodes": 3,
        "languages": ["en"],
        "images": [{ "url": format!("https://img.example/{id}.jpg") }]
    })
}

fn episode_json(id: &str, name: &str, show_id: &str, played: bool, resume_ms: u64) -> Value {
    json!({
        "id": id,
        "uri": format!("spotify:episode:{id}"),
        "name": name,
        "description": "Episode notes",
        "duration_ms": 1_800_000,
        "explicit": false,
        "is_externally_hosted": false,
        "is_playable": true,
        "release_date": "2026-11-02",
        "images": [{ "url": format!("https://img.example/{id}.jpg") }],
        "resume_point": { "fully_played": played, "resume_position_ms": resume_ms },
        "show": {
            "id": show_id,
            "uri": format!("spotify:show:{show_id}"),
            "name": "Signal and Noise",
            "publisher": "Spline Audio",
            "images": [{ "url": "https://img.example/show.jpg" }]
        }
    })
}

fn audiobook_json(id: &str, name: &str) -> Value {
    json!({
        "id": id,
        "uri": format!("spotify:audiobook:{id}"),
        "name": name,
        "authors": [{ "name": "Mira Sol" }],
        "narrators": [{ "name": "Nora Vale" }],
        "publisher": "Spline Press",
        "description": "A quiet novel.",
        "explicit": false,
        "total_chapters": 2,
        "edition": "Unabridged",
        "languages": ["en"],
        "images": [{ "url": format!("https://img.example/{id}.jpg") }]
    })
}

fn chapter_json(id: &str, name: &str, book_id: &str, number: u32) -> Value {
    json!({
        "id": id,
        "uri": format!("spotify:chapter:{id}"),
        "name": name,
        "duration_ms": 900_000,
        "release_date": "2026-09-15",
        "chapter_number": number,
        "is_playable": true,
        "images": [],
        "resume_point": { "fully_played": false, "resume_position_ms": 5000 },
        "audiobook": {
            "id": book_id,
            "name": "The Glass Horizon",
            "publisher": "Spline Press",
            "images": [{ "url": "https://img.example/book.jpg" }]
        }
    })
}

#[test]
fn shows_episodes_and_saved_shows_endpoints() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/shows/sh1") => {
            let mut show = show_json("sh1", "Signal and Noise");
            show["episodes"] = json!({
                "items": [
                    episode_json("ep1", "Echoes", "sh1", true, 0),
                    episode_json("ep2", "The Frequency", "sh1", false, 42_000)
                ],
                "total": 3,
                "offset": 0,
                "limit": 2,
                "next": "http://127.0.0.1/v1/shows/sh1/episodes?offset=2&limit=2"
            });
            Response::json(200, show)
        }
        ("GET", "/v1/shows/sh1/episodes") => {
            let host = req.header("host").unwrap_or("127.0.0.1").to_string();
            Response::json(
                200,
                json!({
                    "items": [episode_json("ep2", "The Frequency", "sh1", false, 42_000)],
                    "total": 3,
                    "offset": 1,
                    "limit": 50,
                    "next": format!("http://{host}/v1/shows/sh1/episodes?offset=2&limit=50")
                }),
            )
        }
        ("GET", "/v1/shows/missing") => Response::json(
            404,
            json!({"error": {"status": 404, "message": "Show not found"}}),
        ),
        ("GET", "/v1/episodes/ep2") => Response::json(
            200,
            episode_json("ep2", "The Frequency", "sh1", false, 42_000),
        ),
        ("GET", "/v1/me/shows") => Response::json(
            200,
            paging(
                vec![
                    json!({ "added_at": "2026-11-01T00:00:00Z", "show": show_json("sh1", "Signal and Noise") }),
                ],
                None,
                1,
            ),
        ),
        ("PUT" | "DELETE", "/v1/me/library") => Response::empty(204),
        ("PUT" | "DELETE", "/v1/me/shows") => Response::json(
            410,
            json!({"error": {"status": 410, "message": "legacy endpoint removed"}}),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let mut backend = backend_with_token(&server.base_url(), &valid_token("tok", None));

    let details = backend.show_details("sh1").unwrap();
    assert_eq!(details.show.name, "Signal and Noise");
    assert_eq!(details.show.publisher, "Spline Audio");
    assert_eq!(details.show.cover, "https://img.example/sh1.jpg");
    assert_eq!(details.total_episodes, 3);
    assert_eq!(details.episodes.len(), 2);
    assert_eq!(details.episodes[0].is_played, Some(true));
    assert_eq!(details.episodes[1].resume_position_ms, Some(42_000));
    assert_eq!(details.next_offset, Some(2));
    assert_eq!(details.episodes[1].show_id, "sh1");
    assert_eq!(details.episodes[1].release_date_ms, Some(1_793_577_600_000));

    server.clear_requests();
    let page = backend.show_episodes("sh1", 1, 99).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.total, 3);
    assert_eq!(page.offset, 1);
    assert_eq!(page.limit, 50);
    assert_eq!(page.next_offset, Some(2));
    let req = server.requests().remove(0);
    assert_eq!(req.path, "/v1/shows/sh1/episodes");
    assert_eq!(req.query.get("offset").map(String::as_str), Some("1"));
    assert_eq!(req.query.get("limit").map(String::as_str), Some("50"));

    let episode = backend.episode("ep2").unwrap();
    assert_eq!(episode.episode.name, "The Frequency");
    assert_eq!(episode.episode.is_played, Some(false));
    assert_eq!(episode.episode.resume_position_ms, Some(42_000));
    assert_eq!(episode.show.as_ref().unwrap().name, "Signal and Noise");

    let saved = backend.saved_shows().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, "sh1");
    assert_eq!(saved[0].is_saved, Some(true));

    let show_to_save = saved[0].clone();
    backend.save_show(show_to_save.clone()).unwrap();
    assert!(backend.is_saved(&show_to_save.uri));
    backend.remove_show(show_to_save.clone()).unwrap();
    assert!(!backend.is_saved(&show_to_save.uri));
    let requests = server.requests();
    let put = requests
        .iter()
        .find(|r| r.method == "PUT" && r.path == "/v1/me/library")
        .unwrap();
    assert_eq!(
        put.query.get("uris").map(String::as_str),
        Some("spotify:show:sh1")
    );
    let delete = requests
        .iter()
        .find(|r| r.method == "DELETE" && r.path == "/v1/me/library")
        .unwrap();
    assert_eq!(
        delete.query.get("uris").map(String::as_str),
        Some("spotify:show:sh1")
    );
    assert!(!requests
        .iter()
        .any(|r| r.path == "/v1/me/shows" && r.method != "GET"));
    assert!(!requests.iter().any(|r| r.path == "/v1/me/episodes"));

    server.clear_requests();
    let episode = backend.episode("ep2").unwrap().episode;
    backend.save_episode(episode.clone()).unwrap();
    backend.remove_episode(episode).unwrap();
    let requests = server.requests();
    let put = requests
        .iter()
        .find(|r| r.method == "PUT" && r.path == "/v1/me/library")
        .unwrap();
    assert_eq!(
        put.query.get("uris").map(String::as_str),
        Some("spotify:episode:ep2")
    );
    let delete = requests
        .iter()
        .find(|r| r.method == "DELETE" && r.path == "/v1/me/library")
        .unwrap();
    assert_eq!(
        delete.query.get("uris").map(String::as_str),
        Some("spotify:episode:ep2")
    );
    assert!(!requests.iter().any(|r| r.path == "/v1/me/episodes"));

    let err = backend.show_details("missing").unwrap_err();
    assert!(err.contains("spotify api error (404)"), "{err}");
    assert!(err.contains("Show not found"), "{err}");
}

#[test]
fn audiobooks_chapters_and_saved_audiobooks_endpoints() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/audiobooks/ab1") => {
            let mut book = audiobook_json("ab1", "The Glass Horizon");
            book["chapters"] = json!({
                "items": [
                    chapter_json("ch1", "The Lighthouse", "ab1", 1),
                    chapter_json("ch2", "Salt Air", "ab1", 2)
                ],
                "total": 3,
                "offset": 0,
                "limit": 2,
                "next": null
            });
            Response::json(200, book)
        }
        ("GET", "/v1/audiobooks/ab1/chapters") => {
            let host = req.header("host").unwrap_or("127.0.0.1").to_string();
            Response::json(
                200,
                json!({
                    "items": [chapter_json("ch2", "Salt Air", "ab1", 2)],
                    "total": 3,
                    "offset": 1,
                    "limit": 50,
                    "next": format!("http://{host}/v1/audiobooks/ab1/chapters?offset=2&limit=50")
                }),
            )
        }
        ("GET", "/v1/audiobooks/missing") => Response::json(
            404,
            json!({"error": {"status": 404, "message": "Audiobook not found"}}),
        ),
        ("GET", "/v1/me/audiobooks") => Response::json(
            200,
            paging(
                vec![
                    json!({ "added_at": "2026-09-20T00:00:00Z", "audiobook": audiobook_json("ab1", "The Glass Horizon") }),
                ],
                None,
                1,
            ),
        ),
        ("PUT" | "DELETE", "/v1/me/library") => Response::empty(204),
        ("PUT" | "DELETE", "/v1/me/audiobooks") => Response::json(
            410,
            json!({"error": {"status": 410, "message": "legacy endpoint removed"}}),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let mut backend = backend_with_token(&server.base_url(), &valid_token("tok", None));

    let book = backend.audiobook("ab1").unwrap();
    assert_eq!(book.name, "The Glass Horizon");
    assert_eq!(book.authors, vec!["Mira Sol".to_string()]);
    assert_eq!(book.narrators, vec!["Nora Vale".to_string()]);
    assert_eq!(book.total_chapters, 2);
    assert_eq!(book.edition.as_deref(), Some("Unabridged"));

    let details = backend.audiobook_details("ab1").unwrap();
    assert_eq!(details.chapters.len(), 2);
    assert_eq!(details.total_chapters, 3);
    assert_eq!(details.chapters[0].chapter_number, Some(1));
    assert_eq!(details.chapters[0].resume_position_ms, Some(5000));
    assert_eq!(details.chapters[0].audiobook_id, "ab1");
    assert_eq!(details.chapters[0].cover, "https://img.example/book.jpg");

    server.clear_requests();
    let page = backend.audiobook_chapters("ab1", 1, 500).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.limit, 50);
    assert_eq!(page.next_offset, Some(2));
    let req = server.requests().remove(0);
    assert_eq!(req.query.get("offset").map(String::as_str), Some("1"));
    assert_eq!(req.query.get("limit").map(String::as_str), Some("50"));

    let saved = backend.saved_audiobooks().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, "ab1");
    backend.save_audiobook(saved[0].clone()).unwrap();
    assert!(backend.is_saved(&saved[0].uri));
    backend.remove_audiobook(saved[0].clone()).unwrap();
    assert!(!backend.is_saved(&saved[0].uri));
    let requests = server.requests();
    assert!(requests.iter().any(|r| r.method == "PUT"
        && r.path == "/v1/me/library"
        && r.query.get("uris").map(String::as_str) == Some("spotify:audiobook:ab1")));
    assert!(requests.iter().any(|r| r.method == "DELETE"
        && r.path == "/v1/me/library"
        && r.query.get("uris").map(String::as_str) == Some("spotify:audiobook:ab1")));
    assert!(!requests
        .iter()
        .any(|r| r.path == "/v1/me/audiobooks" && r.method != "GET"));

    let err = backend.audiobook_details("missing").unwrap_err();
    assert!(err.contains("spotify api error (404)"), "{err}");
}

#[test]
fn search_extended_types_clamps_limit_and_pages() {
    let server = TestServer::start(|req| {
        if req.path != "/v1/search" {
            return Response::json(404, json!({"error": "not_found"}));
        }
        Response::json(
            200,
            json!({
                "shows": { "items": [ show_json("sh1", "Signal and Noise") ] },
                "episodes": { "items": [ episode_json("ep1", "Echoes", "sh1", true, 0) ] },
                "audiobooks": { "items": [ audiobook_json("ab1", "The Glass Horizon") ] },
                "tracks": { "items": [ track_json("t1", "Neon Weather") ] }
            }),
        )
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));

    let shows = backend.search("signal", "shows").unwrap();
    assert_eq!(shows.items.len(), 1);
    assert_eq!(shows.items[0].kind, "show");
    assert_eq!(shows.items[0].meta.as_deref(), Some("3 episodes"));
    let req = server.requests().remove(0);
    assert_eq!(req.query.get("type").map(String::as_str), Some("show"));
    assert_eq!(req.query.get("limit").map(String::as_str), Some("10"));
    assert_eq!(req.query.get("offset").map(String::as_str), Some("0"));

    server.clear_requests();
    let episodes = backend.search_episodes("echoes", 10, 50).unwrap();
    assert_eq!(episodes.items[0].kind, "episode");
    assert_eq!(episodes.items[0].duration_ms, Some(1_800_000));
    let req = server.requests().remove(0);
    assert_eq!(req.query.get("type").map(String::as_str), Some("episode"));
    assert_eq!(req.query.get("offset").map(String::as_str), Some("10"));
    assert_eq!(req.query.get("limit").map(String::as_str), Some("10"));

    server.clear_requests();
    let books = backend.search_audiobooks("horizon", 0, 3).unwrap();
    assert_eq!(books.items[0].kind, "audiobook");
    assert_eq!(books.items[0].title, "The Glass Horizon");
    let req = server.requests().remove(0);
    assert_eq!(req.query.get("type").map(String::as_str), Some("audiobook"));
    assert_eq!(req.query.get("limit").map(String::as_str), Some("3"));

    server.clear_requests();
    let page = backend.search_shows("signal", 20, 5).unwrap();
    assert_eq!(page.items[0].kind, "show");
    let req = server.requests().remove(0);
    assert_eq!(req.query.get("offset").map(String::as_str), Some("20"));
    assert_eq!(req.query.get("limit").map(String::as_str), Some("5"));

    server.clear_requests();
    let all = backend.search("neon", "all").unwrap();
    let types = server
        .requests()
        .remove(0)
        .query
        .get("type")
        .cloned()
        .unwrap();
    assert_eq!(types, "track,artist,album,playlist,show,episode,audiobook");
    assert!(all.items.iter().any(|i| i.kind == "track"));
}

#[test]
fn playlist_cover_visibility_delete_and_import() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => Response::json(200, json!({ "id": "me1", "display_name": "Alex" })),
        ("PUT", "/v1/playlists/p1/images") => Response::empty(202),
        ("PUT", "/v1/playlists/p1") => Response::empty(200),
        ("PATCH", "/v1/playlists/p1") => Response::json(
            405,
            json!({"error": {"status": 405, "message": "method not allowed"}}),
        ),
        ("DELETE", "/v1/me/library") => Response::empty(204),
        ("GET", "/v1/playlists/srcp") => Response::json(
            200,
            json!({
                "id": "srcp",
                "uri": "spotify:playlist:srcp",
                "name": "Source",
                "owner": { "id": "other", "display_name": "Other" },
                "tracks": {
                    "total": 2,
                    "items": [
                        { "track": track_json("t1", "One") },
                        { "track": track_json("t2", "Two") }
                    ]
                }
            }),
        ),
        ("GET", "/v1/albums/srcal") => Response::json(
            200,
            json!({
                "id": "srcal", "uri": "spotify:album:srcal", "name": "Source Album",
                "album_type": "album", "release_date": "2024-05-12",
                "total_tracks": 1, "artists": [],
                "images": [{ "url": "https://img.example/srcal.jpg" }],
                "tracks": { "items": [ track_json("t3", "Three") ], "total": 1 }
            }),
        ),
        ("GET", "/v1/tracks/srct") => Response::json(200, track_json("srct", "Single")),
        ("POST", "/v1/playlists/p1/items") => Response::json(201, json!({"snapshot_id": "s1"})),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let mut backend = backend_with_token(&server.base_url(), &valid_token("tok", None));

    let jpeg: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0xFF, 0xD9];
    backend.playlist_set_cover("p1", &jpeg).unwrap();
    let req = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/v1/playlists/p1/images")
        .unwrap();
    assert_eq!(req.method, "PUT");
    let image = req.json()["image"].as_str().unwrap().to_string();
    assert_eq!(image, validate_playlist_cover(&jpeg).unwrap());
    assert!(!image.contains('\n'));

    assert!(backend.playlist_set_cover("p1", b"not a jpeg").is_err());
    let too_big = {
        let mut v = vec![0u8; PLAYLIST_COVER_MAX_BYTES + 1];
        v[0] = 0xFF;
        v[1] = 0xD8;
        v[2] = 0xFF;
        v
    };
    assert!(backend.playlist_set_cover("p1", &too_big).is_err());
    assert!(backend.playlist_set_cover("p1", &[]).is_err());

    backend.playlist_set_visibility("p1", false).unwrap();
    let req = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/v1/playlists/p1" && r.method == "PUT")
        .unwrap();
    assert_eq!(req.json()["public"], false);
    assert!(!server
        .requests()
        .iter()
        .any(|r| r.path == "/v1/playlists/p1" && r.method == "PATCH"));

    backend.playlist_delete("p1").unwrap();
    let req = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/v1/me/library" && r.method == "DELETE")
        .unwrap();
    assert_eq!(
        req.query.get("uris").map(String::as_str),
        Some("spotify:playlist:p1")
    );

    let count = backend
        .playlist_import("p1", "https://open.spotify.com/playlist/srcp?si=abc123")
        .unwrap();
    assert_eq!(count, 2);
    let add_req = server
        .requests()
        .into_iter()
        .find(|r| r.method == "POST" && r.path == "/v1/playlists/p1/items")
        .unwrap();
    assert_eq!(
        add_req.json()["uris"],
        json!(["spotify:track:t1", "spotify:track:t2"])
    );

    let count = backend
        .playlist_import("p1", "spotify:album:srcal")
        .unwrap();
    assert_eq!(count, 1);
    let adds: Vec<Request> = server
        .requests()
        .into_iter()
        .filter(|r| r.method == "POST" && r.path == "/v1/playlists/p1/items")
        .collect();
    assert_eq!(adds[1].json()["uris"], json!(["spotify:track:t3"]));

    let count = backend
        .playlist_import("p1", "https://open.spotify.com/intl-en/track/srct?si=x")
        .unwrap();
    assert_eq!(count, 1);
    let adds: Vec<Request> = server
        .requests()
        .into_iter()
        .filter(|r| r.method == "POST" && r.path == "/v1/playlists/p1/items")
        .collect();
    assert_eq!(adds[2].json()["uris"], json!(["spotify:track:srct"]));

    assert!(backend
        .playlist_import("p1", "https://example.com/playlist/abc")
        .is_err());
    assert!(backend.playlist_import("p1", "not a link").is_err());
}

#[test]
fn spotify_reference_parsing_supports_urls_and_uris() {
    let parsed = parse_spotify_reference("spotify:playlist:abc123").unwrap();
    assert_eq!(parsed.kind, "playlist");
    assert_eq!(parsed.id, "abc123");
    let parsed = parse_spotify_reference("spotify:album:alb1").unwrap();
    assert_eq!(parsed.kind, "album");
    assert_eq!(parsed.id, "alb1");
    let parsed = parse_spotify_reference("spotify:track:trk1").unwrap();
    assert_eq!(parsed.kind, "track");
    assert_eq!(parsed.id, "trk1");
    let parsed = parse_spotify_reference("spotify:user:me:playlist:legacy1").unwrap();
    assert_eq!(parsed.kind, "playlist");
    assert_eq!(parsed.id, "legacy1");
    let parsed =
        parse_spotify_reference("https://open.spotify.com/intl-de/album/alb2?si=123&nd=1").unwrap();
    assert_eq!(parsed.kind, "album");
    assert_eq!(parsed.id, "alb2");
    let parsed = parse_spotify_reference("https://open.spotify.com/track/trk2").unwrap();
    assert_eq!(parsed.kind, "track");
    assert_eq!(parsed.id, "trk2");
    assert!(parse_spotify_reference("https://example.com/track/trk2").is_none());
    assert!(parse_spotify_reference("spotify:artist:ar1").is_none());
    assert!(parse_spotify_reference("").is_none());
    assert!(parse_spotify_reference("spotify:playlist:").is_none());
}

#[test]
fn audio_settings_and_cache_path_persist_in_storage() {
    let store = Arc::new(MemorySecretStore::default());
    let cfg = test_config("http://127.0.0.1:1");
    let mut backend = RealBackend::with_config(cfg.clone(), Some(store.clone()));

    assert_eq!(backend.get_audio_settings(), AudioSettings::default());
    assert_eq!(backend.get_cache_path(), None);
    let scan_err = backend.local_scan("/no/such/folder").unwrap_err();
    let scan_prefix = "Cannot read local folder /no/such/folder:";
    assert!(
        scan_err.starts_with(scan_prefix),
        "unexpected local scan error: {scan_err}"
    );
    assert!(
        scan_err.len() > scan_prefix.len(),
        "local scan error should include an OS reason: {scan_err}"
    );

    let settings = AudioSettings {
        eq_enabled: true,
        eq_bands_db: vec![6.0, -3.0, 12.0, -12.0, 0.0, 2.5],
        normalize_volume: true,
        gapless: false,
        playback_speed: 1.25,
        crossfade_ms: 0,
        autoplay: true,
    };
    backend.set_audio_settings(settings.clone()).unwrap();
    assert_eq!(backend.get_audio_settings(), settings);
    let raw = store.get("spline.audio.settings").unwrap().unwrap();
    assert!(raw.contains("playbackSpeed"));

    // Out-of-range values are clamped before saving.
    backend
        .set_audio_settings(AudioSettings {
            eq_enabled: false,
            eq_bands_db: vec![40.0, -40.0],
            normalize_volume: false,
            gapless: true,
            playback_speed: 9.0,
            crossfade_ms: 0,
            autoplay: true,
        })
        .unwrap();
    let clamped = backend.get_audio_settings();
    assert_eq!(clamped.eq_bands_db.len(), 6);
    assert_eq!(clamped.eq_bands_db[0], 12.0);
    assert_eq!(clamped.eq_bands_db[1], -12.0);
    assert_eq!(clamped.playback_speed, 3.5);

    backend
        .set_cache_path(Some("  /tmp/spline-audio-cache  "))
        .unwrap();
    assert_eq!(
        backend.get_cache_path().as_deref(),
        Some("/tmp/spline-audio-cache")
    );
    assert!(backend.set_cache_path(Some("   ")).is_err());

    // A new backend with the same store loads both persisted values.
    let reloaded = RealBackend::with_config(cfg.clone(), Some(store.clone()));
    let loaded = reloaded.get_audio_settings();
    assert!(!loaded.eq_enabled);
    assert_eq!(loaded.playback_speed, 3.5);
    assert_eq!(loaded.eq_bands_db.len(), 6);
    assert_eq!(
        reloaded.get_cache_path().as_deref(),
        Some("/tmp/spline-audio-cache")
    );

    let mut backend = reloaded;
    backend.set_cache_path(None).unwrap();
    assert_eq!(backend.get_cache_path(), None);
    let reloaded = RealBackend::with_config(cfg, Some(store));
    assert_eq!(reloaded.get_cache_path(), None);
}

#[test]
fn settings_persist_in_file_secret_store() {
    let dir = temp_dir("audio-settings");
    let path = dir.join("secure-store.json");
    let store: Arc<dyn SecretStore> = Arc::new(FileSecretStore::open(&path).unwrap());
    let cfg = test_config("http://127.0.0.1:1");
    let mut backend = RealBackend::with_config(cfg.clone(), Some(store));
    backend
        .set_audio_settings(AudioSettings {
            eq_enabled: true,
            eq_bands_db: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            normalize_volume: true,
            gapless: true,
            playback_speed: 0.75,
            crossfade_ms: 0,
            autoplay: true,
        })
        .unwrap();
    backend.set_cache_path(Some("/tmp/spline-cache-2")).unwrap();
    drop(backend);

    let store: Arc<dyn SecretStore> = Arc::new(FileSecretStore::open(&path).unwrap());
    let backend = RealBackend::with_config(cfg, Some(store));
    assert!(backend.get_audio_settings().eq_enabled);
    assert_eq!(backend.get_audio_settings().playback_speed, 0.75);
    assert_eq!(
        backend.get_cache_path().as_deref(),
        Some("/tmp/spline-cache-2")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mock_podcast_and_audiobook_parity() {
    let mut backend = MockBackend::new();
    let saved = backend.saved_shows().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].id, "signal-noise");
    let details = backend.show_details("signal-noise").unwrap();
    assert_eq!(details.episodes.len(), 4);
    assert_eq!(details.saved, Some(true));
    assert_eq!(details.total_episodes, 4);
    let page = backend.show_episodes("signal-noise", 1, 2).unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.total, 4);
    assert_eq!(page.next_offset, Some(3));
    assert_eq!(page.items[0].id, "signal-ep-2");
    let ep = backend.episode("signal-ep-2").unwrap();
    assert_eq!(ep.episode.resume_position_ms, Some(485_000));
    assert_eq!(ep.episode.is_played, Some(false));
    assert_eq!(ep.show.unwrap().id, "signal-noise");

    let other = backend.show_details("quiet-hour").unwrap().show;
    backend.save_show(other.clone()).unwrap();
    assert_eq!(backend.saved_shows().unwrap().len(), 2);
    assert!(backend.is_saved(&other.uri));
    backend.remove_show(other.clone()).unwrap();
    assert_eq!(backend.saved_shows().unwrap().len(), 1);
    assert!(!backend.is_saved(&other.uri));
    assert!(backend.show_details("missing").is_err());
    assert!(backend.episode("missing").is_err());

    let shows = backend.search_shows("signal", 0, 10).unwrap();
    assert_eq!(shows.items.len(), 1);
    assert_eq!(shows.items[0].kind, "show");
    let episodes = backend.search_episodes("echoes", 0, 10).unwrap();
    assert_eq!(episodes.items[0].kind, "episode");
    let paged = backend.search_page("signal", "shows", 0, 1).unwrap();
    assert_eq!(paged.items.len(), 1);

    let book = backend.audiobook("glass-horizon").unwrap();
    assert_eq!(book.authors, vec!["Mira Sol".to_string()]);
    let book_details = backend.audiobook_details("glass-horizon").unwrap();
    assert_eq!(book_details.chapters.len(), 4);
    assert_eq!(book_details.saved, Some(true));
    let chapters = backend.audiobook_chapters("glass-horizon", 2, 50).unwrap();
    assert_eq!(chapters.items.len(), 2);
    assert_eq!(chapters.next_offset, None);
    assert_eq!(chapters.items[0].chapter_number, Some(3));
    let books = backend.search_audiobooks("horizon", 0, 10).unwrap();
    assert_eq!(books.items.len(), 1);
    assert_eq!(books.items[0].kind, "audiobook");

    assert!(backend.is_saved(&book.uri));
    let mut saved_book = book.clone();
    saved_book.id = "glass-horizon".into();
    backend.save_audiobook(saved_book.clone()).unwrap();
    assert_eq!(backend.saved_audiobooks().unwrap().len(), 1);
    backend.remove_audiobook(saved_book).unwrap();
    assert_eq!(backend.saved_audiobooks().unwrap().len(), 0);
    assert!(!backend.is_saved(&book.uri));
    assert!(backend.audiobook("missing").is_err());
}

#[test]
fn mock_playlist_cover_visibility_delete_import_and_episode_playback() {
    let mut backend = MockBackend::new();
    let jpeg: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0xFF, 0xD9];
    backend.playlist_set_cover("long-drive", &jpeg).unwrap();
    let details = backend.playlist_get("long-drive").unwrap();
    assert!(details
        .playlist
        .cover
        .starts_with("data:image/jpeg;base64,"));
    assert!(backend.playlist_set_cover("long-drive", b"nope").is_err());
    assert!(backend.playlist_set_cover("missing", &jpeg).is_err());

    backend
        .playlist_set_visibility("long-drive", false)
        .unwrap();
    assert_eq!(
        backend
            .playlist_get("long-drive")
            .unwrap()
            .playlist
            .is_public,
        Some(false)
    );
    backend.playlist_set_visibility("long-drive", true).unwrap();
    assert_eq!(
        backend
            .playlist_get("long-drive")
            .unwrap()
            .playlist
            .is_public,
        Some(true)
    );

    let before = backend.playlist_get("long-drive").unwrap().track_list.len();
    let added = backend
        .playlist_import(
            "long-drive",
            "https://open.spotify.com/playlist/late-night-focus?si=x",
        )
        .unwrap();
    assert_eq!(added, 5);
    assert_eq!(
        backend.playlist_get("long-drive").unwrap().track_list.len(),
        before + 5
    );
    let added = backend
        .playlist_import("long-drive", "spotify:album:glass-hours")
        .unwrap();
    assert_eq!(added, 10);
    let added = backend
        .playlist_import("long-drive", "spotify:track:glass-01-word")
        .unwrap();
    assert_eq!(added, 1);
    let added = backend
        .playlist_import(
            "slow-morning",
            "https://open.spotify.com/track/glass-02-word",
        )
        .unwrap();
    assert_eq!(added, 1);
    assert!(backend
        .playlist_import("long-drive", "https://example.com/x")
        .is_err());
    assert!(backend
        .playlist_import("missing", "spotify:track:glass-01-word")
        .is_err());

    backend.playlist_delete("slow-morning").unwrap();
    assert!(backend.playlist_get("slow-morning").is_err());
    assert!(!backend
        .library_state()
        .playlists
        .iter()
        .any(|p| p.id == "slow-morning"));
    backend.playlist_delete("city-pop-essentials").unwrap();
    assert!(!backend
        .library_state()
        .playlists
        .iter()
        .any(|p| p.id == "city-pop-essentials"));

    backend
        .play_uri(
            "spotify:episode:signal-ep-2",
            Some("spotify:show:signal-noise"),
        )
        .unwrap();
    let state = backend.player_state();
    assert_eq!(state.track.unwrap().uri, "spotify:episode:signal-ep-2");
    assert_eq!(state.context.as_ref().unwrap().kind, "show");
    assert_eq!(state.context.as_ref().unwrap().name, "Signal and Noise");
    assert!(backend
        .queue_state()
        .next
        .iter()
        .any(|i| i.track.uri == "spotify:episode:signal-ep-3"));

    backend.play_uri("spotify:show:signal-noise", None).unwrap();
    assert_eq!(
        backend.player_state().track.unwrap().uri,
        "spotify:episode:signal-ep-1"
    );
    backend
        .play_uri("spotify:audiobook:glass-horizon", None)
        .unwrap();
    assert_eq!(
        backend.player_state().track.unwrap().uri,
        "spotify:chapter:glass-horizon-ch-1"
    );
    assert_eq!(
        backend.player_state().context.as_ref().unwrap().kind,
        "audiobook"
    );
}

#[test]
fn mock_audio_settings_cache_and_local_scan() {
    let dir = temp_dir("local-scan");
    let cover = tiny_jpeg();
    write_test_mp3(
        &dir.join("One Song.mp3"),
        Some(("Neon Demo", "Nova Hart", "Glass Hours")),
        Some(&cover),
    );
    std::fs::create_dir_all(dir.join("nested")).unwrap();
    write_test_mp3(&dir.join("nested").join("untagged.mp3"), None, None);
    std::fs::write(dir.join("notes.txt"), "not audio").unwrap();

    let mut backend = MockBackend::new();
    let tracks = backend.local_scan(dir.to_str().unwrap()).unwrap();
    assert_eq!(tracks.len(), 2, "tracks: {tracks:?}");
    let tagged = tracks
        .iter()
        .find(|t| t.name == "Neon Demo")
        .expect("tagged track");
    assert_eq!(tagged.artists[0].name, "Nova Hart");
    assert_eq!(tagged.album.name, "Glass Hours");
    assert!(tagged.duration_ms > 0);
    assert!(tagged.is_local);
    assert!(tagged.is_playable);
    assert!(tagged.uri.starts_with("file://"));
    assert!(tagged.cover.starts_with("data:image/jpeg;base64,"));
    let untagged = tracks
        .iter()
        .find(|t| t.name == "untagged")
        .expect("untagged track");
    assert_eq!(untagged.artists[0].name, "Unknown Artist");
    assert!(untagged.is_playable);
    assert!(backend
        .local_scan(dir.join("missing").to_str().unwrap())
        .is_err());

    // The real backend uses the same scanner without a login.
    let real = RealBackend::with_config(
        test_config("http://127.0.0.1:1"),
        Some(Arc::new(MemorySecretStore::default())),
    );
    let real_tracks = real.local_scan(dir.to_str().unwrap()).unwrap();
    assert_eq!(real_tracks.len(), 2);

    assert_eq!(backend.get_audio_settings(), AudioSettings::default());
    backend
        .set_audio_settings(AudioSettings {
            eq_enabled: true,
            eq_bands_db: vec![99.0, -99.0],
            normalize_volume: true,
            gapless: false,
            playback_speed: 5.0,
            crossfade_ms: 0,
            autoplay: true,
        })
        .unwrap();
    let saved = backend.get_audio_settings();
    assert_eq!(saved.eq_bands_db.len(), 6);
    assert_eq!(saved.eq_bands_db[0], 12.0);
    assert_eq!(saved.eq_bands_db[1], -12.0);
    assert_eq!(saved.playback_speed, 3.5);

    assert_eq!(backend.get_cache_path(), None);
    backend.set_cache_path(Some(" /tmp/mock-cache ")).unwrap();
    assert_eq!(backend.get_cache_path().as_deref(), Some("/tmp/mock-cache"));
    assert!(backend.set_cache_path(Some("")).is_err());
    backend.set_cache_path(None).unwrap();
    assert_eq!(backend.get_cache_path(), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dsp_math_works_on_public_api_with_synthetic_pcm() {
    let filter = Biquad::peaking(1000.0, 1.0, 6.0, DSP_SAMPLE_RATE);
    assert!((filter.magnitude_at(1000.0, DSP_SAMPLE_RATE) - 2.0).abs() < 0.05);
    let mut eq = Equalizer::new(&[0.0; 6], DSP_SAMPLE_RATE);
    let mut pcm = vec![0.25_f64; 64];
    eq.process(&mut pcm);
    // A flat EQ is identity.
    assert!(pcm.iter().all(|s| (*s - 0.25).abs() < 1e-9));

    let mut norm = Normalizer::with_params(0.2, 0.9, 0.0, 1.0);
    let mut quiet = vec![0.05_f64; 128];
    norm.process(&mut quiet);
    let rms = (quiet.iter().map(|s| s * s).sum::<f64>() / quiet.len() as f64).sqrt();
    assert!((rms - 0.2).abs() < 0.01);

    let mut resampler = SpeedResampler::new(2.0);
    let mut ramp: Vec<f64> = (0..64u32)
        .flat_map(|i| [f64::from(i), f64::from(i)])
        .collect();
    resampler.process(&mut ramp);
    assert!((ramp.len() / 2) <= 33);

    let mut chain = DspChain::new(
        AudioSettings {
            eq_enabled: true,
            eq_bands_db: vec![3.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            normalize_volume: true,
            gapless: true,
            playback_speed: 1.5,
            crossfade_ms: 0,
            autoplay: true,
        },
        DSP_SAMPLE_RATE,
    );
    let mut samples = vec![0.1_f64; 512];
    chain.process(&mut samples);
    assert_ne!(samples.len(), 0);
    assert!(samples.iter().all(|s| s.abs() <= 1.0));
}

#[test]
fn new_models_serde_roundtrip_camel_case() {
    let show = Show {
        id: "sh1".into(),
        uri: "spotify:show:sh1".into(),
        name: "Signal and Noise".into(),
        publisher: "Spline Audio".into(),
        cover: "https://img/show.jpg".into(),
        description: Some("desc".into()),
        explicit: false,
        total_episodes: 4,
        languages: vec!["en".into()],
        is_saved: Some(true),
    };
    let value = serde_json::to_value(&show).unwrap();
    assert_eq!(value["totalEpisodes"], 4);
    assert_eq!(value["isSaved"], true);
    assert_eq!(serde_json::from_value::<Show>(value).unwrap(), show);

    let episode = Episode {
        id: "ep1".into(),
        uri: "spotify:episode:ep1".into(),
        name: "Echoes".into(),
        description: "notes".into(),
        show_id: "sh1".into(),
        show_name: "Signal and Noise".into(),
        publisher: "Spline Audio".into(),
        cover: "https://img/ep.jpg".into(),
        duration_ms: 1234,
        release_date: Some("2026-11-02".into()),
        release_date_ms: Some(1),
        explicit: false,
        is_playable: true,
        is_externally_hosted: false,
        is_played: Some(false),
        resume_position_ms: Some(42_000),
        is_saved: None,
    };
    let value = serde_json::to_value(&episode).unwrap();
    assert_eq!(value["resumePositionMs"], 42_000);
    assert_eq!(value["isPlayed"], false);
    assert_eq!(serde_json::from_value::<Episode>(value).unwrap(), episode);

    let details = ShowDetails {
        show,
        episodes: vec![episode.clone()],
        total_episodes: 4,
        offset: 0,
        limit: 50,
        next_offset: Some(50),
        saved: Some(true),
    };
    let value = serde_json::to_value(&details).unwrap();
    assert_eq!(value["show"]["name"], "Signal and Noise");
    assert_eq!(value["totalEpisodes"], 4);
    assert_eq!(
        serde_json::from_value::<ShowDetails>(value).unwrap(),
        details
    );

    let episode_details = EpisodeDetails {
        episode: episode.clone(),
        show: None,
    };
    let value = serde_json::to_value(&episode_details).unwrap();
    assert_eq!(value["uri"], "spotify:episode:ep1");
    assert_eq!(
        serde_json::from_value::<EpisodeDetails>(value).unwrap(),
        episode_details
    );

    let book = Audiobook {
        id: "ab1".into(),
        uri: "spotify:audiobook:ab1".into(),
        name: "The Glass Horizon".into(),
        authors: vec!["Mira Sol".into()],
        narrators: vec!["Nora Vale".into()],
        publisher: "Spline Press".into(),
        cover: "https://img/book.jpg".into(),
        description: Some("desc".into()),
        explicit: false,
        total_chapters: 4,
        edition: Some("Unabridged".into()),
        languages: vec!["en".into()],
        is_saved: Some(true),
    };
    let value = serde_json::to_value(&book).unwrap();
    assert_eq!(value["totalChapters"], 4);
    assert_eq!(serde_json::from_value::<Audiobook>(value).unwrap(), book);

    let chapter = Chapter {
        id: "ch1".into(),
        uri: "spotify:chapter:ch1".into(),
        name: "The Lighthouse".into(),
        audiobook_id: "ab1".into(),
        audiobook_name: "The Glass Horizon".into(),
        publisher: "Spline Press".into(),
        cover: "https://img/book.jpg".into(),
        duration_ms: 900_000,
        release_date: Some("2026-09-15".into()),
        chapter_number: Some(1),
        is_playable: true,
        is_played: Some(false),
        resume_position_ms: Some(5000),
    };
    let value = serde_json::to_value(&chapter).unwrap();
    assert_eq!(value["chapterNumber"], 1);
    assert_eq!(value["resumePositionMs"], 5000);
    assert_eq!(serde_json::from_value::<Chapter>(value).unwrap(), chapter);

    let book_details = AudiobookDetails {
        audiobook: book,
        chapters: vec![chapter],
        total_chapters: 4,
        offset: 0,
        limit: 50,
        next_offset: None,
        saved: Some(true),
    };
    let value = serde_json::to_value(&book_details).unwrap();
    assert_eq!(value["audiobook"]["name"], "The Glass Horizon");
    assert_eq!(value["totalChapters"], 4);
    assert_eq!(
        serde_json::from_value::<AudiobookDetails>(value).unwrap(),
        book_details
    );

    let settings = AudioSettings {
        eq_enabled: true,
        eq_bands_db: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        normalize_volume: true,
        gapless: false,
        playback_speed: 1.25,
        crossfade_ms: 0,
        autoplay: true,
    };
    let value = serde_json::to_value(&settings).unwrap();
    assert_eq!(value["eqEnabled"], true);
    assert_eq!(value["normalizeVolume"], true);
    assert_eq!(value["playbackSpeed"], 1.25);
    assert!(value.get("crossfadeSecs").is_none());
    assert_eq!(
        serde_json::from_value::<AudioSettings>(value).unwrap(),
        settings
    );

    let reference = SpotifyRef {
        kind: "playlist".into(),
        id: "abc".into(),
    };
    let value = serde_json::to_value(&reference).unwrap();
    assert_eq!(value["kind"], "playlist");
    assert_eq!(value["id"], "abc");
    assert_eq!(
        serde_json::from_value::<SpotifyRef>(value).unwrap(),
        reference
    );
}

// --- helpers ---

fn temp_dir(name: &str) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "spline-parity-{}-{}-{}",
        name,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn tiny_jpeg() -> Vec<u8> {
    vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xFF, 0xD9,
    ]
}

fn synchsafe(size: usize) -> [u8; 4] {
    [
        ((size >> 21) & 0x7F) as u8,
        ((size >> 14) & 0x7F) as u8,
        ((size >> 7) & 0x7F) as u8,
        (size & 0x7F) as u8,
    ]
}

fn id3_text_frame(id: [u8; 4], text: &str) -> Vec<u8> {
    let mut body = vec![0x00];
    body.extend_from_slice(text.as_bytes());
    let mut frame = Vec::with_capacity(10 + body.len());
    frame.extend_from_slice(&id);
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0x00, 0x00]);
    frame.extend_from_slice(&body);
    frame
}

fn id3_apic_frame(cover: &[u8]) -> Vec<u8> {
    let mut body = vec![0x00];
    body.extend_from_slice(b"image/jpeg\0");
    body.push(0x03);
    body.push(0x00);
    body.extend_from_slice(cover);
    let mut frame = Vec::with_capacity(10 + body.len());
    frame.extend_from_slice(b"APIC");
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0x00, 0x00]);
    frame.extend_from_slice(&body);
    frame
}

fn write_test_mp3(path: &std::path::Path, tags: Option<(&str, &str, &str)>, cover: Option<&[u8]>) {
    let mut tag_body = Vec::new();
    if let Some((title, artist, album)) = tags {
        tag_body.extend(id3_text_frame(*b"TIT2", title));
        tag_body.extend(id3_text_frame(*b"TPE1", artist));
        tag_body.extend(id3_text_frame(*b"TALB", album));
    }
    if let Some(cover) = cover {
        tag_body.extend(id3_apic_frame(cover));
    }
    let mut bytes = Vec::new();
    if !tag_body.is_empty() {
        bytes.extend_from_slice(b"ID3");
        bytes.extend_from_slice(&[0x03, 0x00, 0x00]);
        bytes.extend_from_slice(&synchsafe(tag_body.len()));
        bytes.extend_from_slice(&tag_body);
    }
    // MPEG1 Layer III, 128 kbps, 44.1 kHz, stereo frames (417 bytes each).
    let frame_len = 417usize;
    for _ in 0..12 {
        let start = bytes.len();
        bytes.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        bytes.resize(start + frame_len, 0x00);
    }
    std::fs::write(path, bytes).unwrap();
}

#[cfg(feature = "local-audio")]
#[test]
fn local_playback_selection_decodes_and_rejects_unsupported_files() {
    let dir = temp_dir("local-playback");
    let mp3 = dir.join("Neon Demo.mp3");
    write_test_mp3(&mp3, Some(("Neon Demo", "Nova Hart", "Glass Hours")), None);
    let track = spline_core::local::read_track(&mp3).expect("mp3 track");
    assert!(track.uri.starts_with("file://"));
    let from_uri = spline_core::local::track_from_file_uri(&track.uri).expect("uri track");
    assert_eq!(from_uri.name, "Neon Demo");
    assert_eq!(from_uri.uri, track.uri);
    assert!(spline_core::local_player::validate_local_file(&mp3).is_ok());

    let bad = dir.join("not-audio.mp3");
    std::fs::write(&bad, b"this is not audio data").unwrap();
    assert!(spline_core::local_player::validate_local_file(&bad).is_err());
    let bad_uri = spline_core::local::file_uri(&bad);
    let mut mock = MockBackend::new();
    let err = mock.play_uri(&bad_uri, None).unwrap_err();
    assert!(
        err.contains("Unsupported or unreadable local audio file"),
        "{err}"
    );
    let mut real = RealBackend::with_config(
        test_config("http://127.0.0.1:1"),
        Some(Arc::new(MemorySecretStore::default())),
    );
    let err = real.play_uri(&bad_uri, None).unwrap_err();
    assert!(
        err.contains("Unsupported or unreadable local audio file"),
        "{err}"
    );
    let missing_uri = "file:///no/such/folder/missing.flac";
    assert!(mock.play_uri(missing_uri, None).is_err());
}

#[test]
fn audio_settings_json_round_trip_and_clamp() {
    let settings = AudioSettings {
        eq_enabled: true,
        eq_bands_db: vec![24.0, -24.0, 3.0, -2.5, 0.0, 12.0, 99.0],
        normalize_volume: true,
        gapless: false,
        playback_speed: 9.0,
        crossfade_ms: 0,
        autoplay: true,
    }
    .validated();
    assert_eq!(
        settings.eq_bands_db,
        vec![12.0, -12.0, 3.0, -2.5, 0.0, 12.0]
    );
    assert!((settings.playback_speed - 3.5).abs() < 1e-9);
    let json = serde_json::to_string(&settings).unwrap();
    let back: AudioSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(back, settings);
    assert!(json.contains("eqBandsDb"));
    assert!(json.contains("normalizeVolume"));
    assert!(json.contains("playbackSpeed"));
}

#[test]
fn mock_episode_save_and_unsave() {
    let mut backend = MockBackend::new();
    let ep = backend.episode("signal-ep-2").unwrap().episode;
    assert!(!backend.is_episode_saved(&ep.uri));
    backend.save_episode(ep.clone()).unwrap();
    assert!(backend.is_episode_saved(&ep.uri));
    let loaded = backend.episode("signal-ep-2").unwrap().episode;
    assert_eq!(loaded.is_saved, Some(true));
    let details = backend.show_details("signal-noise").unwrap();
    assert_eq!(
        details
            .episodes
            .iter()
            .find(|e| e.id == "signal-ep-2")
            .and_then(|e| e.is_saved),
        Some(true)
    );
    backend.remove_episode(ep).unwrap();
    assert!(backend
        .episode("signal-ep-2")
        .unwrap()
        .episode
        .is_saved
        .is_none_or(|v| !v));
}

#[cfg(feature = "local-audio")]
fn wait_local_status(
    player: &spline_core::local_player::LocalPlayer,
    predicate: impl Fn(&spline_core::local_player::LocalStatus) -> bool,
) -> spline_core::local_player::LocalStatus {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let status = player.status();
        if predicate(&status) || Instant::now() >= deadline {
            return status;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(feature = "local-audio")]
#[test]
fn local_player_play_reports_output_or_starts() {
    let dir = temp_dir("local-play");
    let mp3 = dir.join("Quiet Demo.mp3");
    write_test_mp3(&mp3, Some(("Quiet Demo", "Nova Hart", "Glass Hours")), None);
    let player = spline_core::local_player::LocalPlayer::new();
    match player.play(&mp3, 12_000, 0.0, false) {
        Ok(()) => {
            let status = player.status();
            assert!(
                status.active || status.ended,
                "unexpected status after play: {status:?}"
            );
            player.pause();
            let status = wait_local_status(&player, |st| st.paused || st.error.is_some());
            assert!(
                status.paused || status.error.is_some(),
                "unexpected status after pause: {status:?}"
            );
            let _ = player.seek(100);
            player.stop();
            let status = wait_local_status(&player, |st| !st.active);
            assert!(!status.active, "unexpected status after stop: {status:?}");
        }
        Err(err) => {
            assert!(
                err.contains("No audio output device"),
                "unexpected local playback error: {err}"
            );
        }
    }
}

#[test]
fn queue_prepend_capability_matches_backend_contract() {
    use spline_core::backend::Backend as _;
    let mock = MockBackend::new();
    assert!(mock.queue_prepend_supported());
    let dir = std::env::temp_dir().join(format!("spline-queue-cap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("store.json");
    let store: Arc<dyn SecretStore> = Arc::new(FileSecretStore::open(&path).unwrap());
    let real = RealBackend::with_config(
        spline_core::spotify::config::SpotifyConfig::default(),
        Some(store),
    );
    assert!(!real.queue_prepend_supported());
    let _ = std::fs::remove_dir_all(&dir);
}
