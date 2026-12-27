//! Integration tests for the real Spotify backend. A local HTTP server stands in
//! for Spotify, LRCLIB, `NetEase`, iTunes, and Lyrics.ovh. No live account is used.

mod support;

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use spline_core::backend::real::RealBackend;
use spline_core::backend::Backend;
use spline_core::models::*;
use spline_core::spotify::auth::{
    authorize_url_for, AuthManager, Token, TokenKind, TOKEN_STORE_KEY, WEB_TOKEN_STORE_KEY,
};
use spline_core::spotify::config::{
    BLOCKED_WEB_CLIENT_ID, STREAMING_CLIENT_ID, STREAMING_REDIRECT_URI, WEB_API_CLIENT_ID,
    WEB_API_REDIRECT_URI,
};
use spline_core::spotify::error::SpotifyError;
use spline_core::spotify::http::{ApiClient, RateLimitGate, RateLimitPolicy};
use spline_core::spotify::internal::{InternalClient, InternalEndpoints};
use spline_core::spotify::lyrics::LyricsService;
use spline_core::storage::{MemorySecretStore, SecretStore};

use support::{
    backend_with_store, backend_with_token, expired_token, memory_store_with_token, paging,
    test_config, track_json, valid_token, with_identity, Request, Response, TestServer,
};

fn form_pairs(body: &str) -> BTreeMap<String, String> {
    let url = reqwest::Url::parse(&format!("http://localhost/?{body}")).unwrap();
    url.query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

static OAUTH_PORT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn free_loopback_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.local_addr().unwrap().port()
}

enum PendingWait {
    Ready(String),
    Finished,
    TimedOut,
}

fn wait_for_pending_kind(
    auth: &AuthManager,
    expected: TokenKind,
    handle: &std::thread::JoinHandle<Result<Token, SpotifyError>>,
    timeout: Duration,
) -> PendingWait {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some((kind, state)) = auth.pending_login_state() {
            if kind == expected {
                return PendingWait::Ready(state);
            }
        }
        if handle.is_finished() {
            return PendingWait::Finished;
        }
        if Instant::now() >= deadline {
            return PendingWait::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn is_callback_bind_error(err: &SpotifyError) -> bool {
    err.to_string().contains("bind OAuth callback")
}

fn send_oauth_callback(port: u16, path: &str, state: &str, code: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(mut stream) => {
                let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let request = format!(
                    "GET {path}?code={code}&state={state} HTTP/1.1\r\nhost: 127.0.0.1\r\n\r\n"
                );
                stream.write_all(request.as_bytes()).unwrap();
                let mut buf = [0u8; 256];
                let n = stream.read(&mut buf).unwrap_or(0);
                assert!(
                    n > 0,
                    "callback on {path} closed without a response (port {port})"
                );
                return;
            }
            Err(err) => {
                assert!(
                    Instant::now() < deadline,
                    "callback listener on port {port} did not start: {err}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

fn sample_track() -> Track {
    Track {
        id: "t1".into(),
        uri: "spotify:track:t1".into(),
        name: "Neon Weather".into(),
        artists: vec![ArtistRef {
            id: "artist-1".into(),
            uri: "spotify:artist:artist-1".into(),
            name: "Nova Hart".into(),
            avatar: None,
        }],
        album: TrackAlbum {
            id: "album-1".into(),
            uri: "spotify:album:album-1".into(),
            name: "Glass Hours".into(),
            cover: String::new(),
        },
        cover: String::new(),
        duration_ms: 200_000,
        explicit: false,
        is_local: false,
        is_playable: true,
        added_at: None,
        popularity: None,
        is_liked: None,
    }
}

fn sample_playlist(id: &str, name: &str, owner: &str, owner_name: &str, total: u32) -> Value {
    json!({
        "id": id,
        "uri": format!("spotify:playlist:{id}"),
        "name": name,
        "description": "desc",
        "owner": { "id": owner, "display_name": owner_name, "images": [] },
        "images": [{ "url": format!("https://img.example/{id}.jpg") }],
        "tracks": { "total": total },
        "public": true,
        "collaborative": false
    })
}

fn album_json(id: &str, name: &str, album_type: &str, release_date: &str) -> Value {
    json!({
        "id": id,
        "uri": format!("spotify:album:{id}"),
        "name": name,
        "album_type": album_type,
        "release_date": release_date,
        "total_tracks": 2,
        "images": [{ "url": format!("https://img.example/{id}.jpg") }],
        "artists": [{ "id": "artist-1", "uri": "spotify:artist:artist-1", "name": "Nova Hart" }]
    })
}

#[test]
fn oauth_exchange_stores_token_and_emits_login_event() {
    let server = TestServer::start(|req| {
        if req.method == "POST" && req.path == "/api/token" {
            Response::json(
                200,
                json!({
                    "access_token": "access-1",
                    "token_type": "Bearer",
                    "expires_in": 3600,
                    "refresh_token": "refresh-1",
                    "scope": "streaming user-library-read"
                }),
            )
        } else {
            Response::json(404, json!({"error": "not_found"}))
        }
    });
    let store = Arc::new(MemorySecretStore::default());
    let cfg = test_config(&server.base_url());
    let auth = AuthManager::new(cfg.clone(), store.clone());
    assert!(!auth.has_token());
    let token = auth.login_with_code("code-123", "verifier-456").unwrap();
    assert_eq!(token.access_token, "access-1");
    assert_eq!(token.refresh_token.as_deref(), Some("refresh-1"));
    assert!(token.expires_at > auth.now());
    assert!(auth.has_token());
    let stored = store.get(WEB_TOKEN_STORE_KEY).unwrap().unwrap();
    let stored_token: Token = serde_json::from_str(&stored).unwrap();
    assert_eq!(stored_token.access_token, "access-1");
    assert_eq!(stored_token.client_id.as_deref(), Some(WEB_API_CLIENT_ID));
    assert_eq!(
        stored_token.redirect_uri.as_deref(),
        Some(WEB_API_REDIRECT_URI)
    );
    assert!(store.get(TOKEN_STORE_KEY).unwrap().is_none());
    let events = auth.events();
    assert_eq!(events.last().unwrap().kind, "login");

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let req = &requests[0];
    assert_eq!(req.method, "POST");
    let form = form_pairs(&req.body);
    assert_eq!(
        form.get("grant_type").map(String::as_str),
        Some("authorization_code")
    );
    assert_eq!(form.get("code").map(String::as_str), Some("code-123"));
    assert_eq!(
        form.get("code_verifier").map(String::as_str),
        Some("verifier-456")
    );
    assert_eq!(
        form.get("client_id").map(String::as_str),
        Some(cfg.client_id.as_str())
    );
    assert_eq!(
        form.get("redirect_uri").map(String::as_str),
        Some(cfg.redirect_uri.as_str())
    );
}

#[test]
fn expired_token_refreshes_and_preserves_refresh_token() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/token") => Response::json(
            200,
            json!({
                "access_token": "fresh-access",
                "token_type": "Bearer",
                "expires_in": 3600
            }),
        ),
        ("GET", "/v1/me") => {
            if req.header("authorization") == Some("Bearer fresh-access") {
                Response::json(200, json!({ "id": "me1", "display_name": "Alex Rivera" }))
            } else {
                Response::json(
                    401,
                    json!({"error": {"status": 401, "message": "bad token"}}),
                )
            }
        }
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let base = server.base_url();
    let store = memory_store_with_token(&expired_token("old-access", Some("keep-refresh")));
    let backend = backend_with_store(Arc::clone(&store), &base);
    let user = backend.profile().unwrap();
    assert_eq!(user.name, "Alex Rivera");

    let requests = server.requests();
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].path, "/api/token");
    let form = form_pairs(&requests[0].body);
    assert_eq!(
        form.get("grant_type").map(String::as_str),
        Some("refresh_token")
    );
    assert_eq!(
        form.get("refresh_token").map(String::as_str),
        Some("keep-refresh")
    );
    assert_eq!(
        form.get("client_id").map(String::as_str),
        Some(WEB_API_CLIENT_ID)
    );
    assert_eq!(requests[1].path, "/v1/me");
    assert_eq!(
        requests[1].header("authorization"),
        Some("Bearer fresh-access")
    );
    let stored: Token =
        serde_json::from_str(&store.get(WEB_TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    assert_eq!(stored.access_token, "fresh-access");
    assert_eq!(stored.refresh_token.as_deref(), Some("keep-refresh"));
    assert_eq!(stored.client_id.as_deref(), Some(WEB_API_CLIENT_ID));
}

#[test]
fn api_401_triggers_one_refresh_and_retry() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/token") => Response::json(
            200,
            json!({"access_token": "new-token", "expires_in": 3600, "refresh_token": "r2"}),
        ),
        ("GET", "/v1/me") => {
            if req.header("authorization") == Some("Bearer new-token") {
                Response::json(200, json!({"id": "me1", "display_name": "Alex"}))
            } else {
                Response::json(
                    401,
                    json!({"error": {"status": 401, "message": "The access token expired"}}),
                )
            }
        }
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("old-token", Some("r1")));
    let user = backend.profile().unwrap();
    assert_eq!(user.name, "Alex");
    let requests = server.requests();
    let me_requests: Vec<_> = requests.iter().filter(|r| r.path == "/v1/me").collect();
    assert_eq!(me_requests.len(), 2);
    assert_eq!(
        me_requests[0].header("authorization"),
        Some("Bearer old-token")
    );
    assert_eq!(
        me_requests[1].header("authorization"),
        Some("Bearer new-token")
    );
    let auth_reqs: Vec<_> = requests.iter().filter(|r| r.path == "/api/token").collect();
    assert_eq!(auth_reqs.len(), 1);
    let events = backend.auth_events();
    assert!(events.iter().any(|e| e.kind == "token_refreshed"));
}

#[test]
fn refresh_failure_maps_to_auth_error() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/token") => Response::json(
            400,
            json!({"error": "invalid_grant", "error_description": "Refresh token revoked"}),
        ),
        _ => Response::json(401, json!({"error": {"status": 401, "message": "expired"}})),
    });
    let cfg = test_config(&server.base_url());
    let store = memory_store_with_token(&valid_token("old", Some("bad")));
    let typed: Arc<dyn SecretStore> = store.clone();
    let backend = RealBackend::with_config(cfg, Some(typed));
    let err = backend.profile().unwrap_err();
    assert!(err.contains("invalid_grant"), "unexpected error: {err}");
    assert!(backend.auth_events().iter().any(|e| e.kind == "auth_error"));
    assert!(!backend.auth_status().authenticated);
    assert!(store.get(WEB_TOKEN_STORE_KEY).unwrap().is_none());
    assert!(
        store.get(TOKEN_STORE_KEY).unwrap().is_some(),
        "streaming token must survive a Web API refresh failure"
    );
}

#[test]
fn rate_limit_retries_with_retry_after() {
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_handler = Arc::clone(&hits);
    let server = TestServer::start(move |req| {
        if req.path == "/v1/me" {
            let n = hits_handler.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                Response::json(429, json!({"error": {"status": 429, "message": "rate"}}))
                    .with_header("Retry-After", "0")
            } else {
                Response::json(200, json!({"id": "me1", "display_name": "After Retry"}))
            }
        } else {
            Response::json(404, json!({"error": "not_found"}))
        }
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let user = backend.profile().unwrap();
    assert_eq!(user.name, "After Retry");
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn rate_limit_exhaustion_returns_typed_error() {
    let server = TestServer::start(|_| {
        Response::json(429, json!({"error": {"status": 429, "message": "rate"}}))
            .with_header("Retry-After", "0")
    });
    let cfg = test_config(&server.base_url());
    let store = memory_store_with_token(&valid_token("tok", None));
    let auth = Arc::new(AuthManager::new(cfg.clone(), store));
    let client = ApiClient::new(cfg, auth).with_max_retries(2);
    let err = client.get("/me", &[]).unwrap_err();
    assert_eq!(
        err,
        SpotifyError::RateLimited {
            status: 429,
            retry_after_secs: 0
        }
    );
    assert_eq!(server.requests().len(), 3);
}

#[test]
fn rate_limit_429_fails_fast_and_shared_gate_blocks_other_clients() {
    let server = TestServer::start(|_| {
        Response::json(429, json!({"error": {"status": 429, "message": "rate"}}))
            .with_header("Retry-After", "30")
    });
    let gate = RateLimitGate::new();
    let store = memory_store_with_token(&valid_token("tok", None));
    let typed: Arc<dyn SecretStore> = store;
    let backend = RealBackend::with_config(test_config(&server.base_url()), Some(typed))
        .with_rate_limit_gate(gate.clone());

    let start = Instant::now();
    let err = backend.profile().unwrap_err();
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "429 request blocked for {:?}",
        start.elapsed()
    );
    assert!(err.contains("Spotify rate limit — retry in "), "{err}");
    assert!(gate.is_hold());
    assert!((60..=64).contains(&gate.retry_after_secs()));
    assert_eq!(server.requests().len(), 1);

    let start = Instant::now();
    let err = backend.home().unwrap_err();
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(err.contains("Spotify rate limit"), "{err}");
    assert_eq!(
        server.requests().len(),
        1,
        "shared gate must block a second Web API request"
    );

    let internal = InternalClient::with_endpoints(
        InternalEndpoints {
            open_base: server.base_url(),
            pathfinder_url: format!("{}/pathfinder/v2/query", server.base_url()),
            spclient_base: server.base_url(),
            buddy_base: server.base_url(),
            clienttoken_url: format!("{}/v1/clienttoken", server.base_url()),
            image_upload_url: format!("{}/v4/playlist", server.base_url()),
            cache_dir: None,
        },
        Arc::new(MemorySecretStore::default()),
    )
    .with_rate_limit_gate(gate);
    let start = Instant::now();
    let err = internal.spclient_get_json("/ping", &[], false).unwrap_err();
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(matches!(err, SpotifyError::RateLimited { .. }), "{err:?}");
    assert_eq!(
        server.requests().len(),
        1,
        "shared gate must block an internal request"
    );
}

#[test]
fn persistent_429_never_auto_probes_and_manual_retry_recovers() {
    let recover = Arc::new(AtomicBool::new(false));
    let recover_handler = Arc::clone(&recover);
    let server = TestServer::start(move |req| {
        if req.path == "/v1/me" {
            if recover_handler.load(Ordering::SeqCst) {
                Response::json(
                    200,
                    json!({"id": "me1", "display_name": "Recovered User", "product": "premium"}),
                )
            } else {
                Response::json(429, json!({"error": {"status": 429, "message": "rate"}}))
                    .with_header("Retry-After", "59")
            }
        } else {
            Response::json(404, json!({"error": "not_found"}))
        }
    });
    let clock = Arc::new(AtomicU64::new(0));
    let clock_gate = Arc::clone(&clock);
    let gate = RateLimitGate::with_clock(
        RateLimitPolicy::default(),
        Arc::new(move || clock_gate.load(Ordering::SeqCst)),
    );
    let store = memory_store_with_token(&valid_token("tok", None));
    let typed: Arc<dyn SecretStore> = store;
    let mut backend = RealBackend::with_config(test_config(&server.base_url()), Some(typed))
        .with_rate_limit_gate(gate.clone());

    let start = Instant::now();
    let err = backend.profile().unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(err.contains("retry in 64s"), "{err}");
    assert_eq!(server.requests().len(), 1);
    assert!(gate.is_hold());
    assert_eq!(gate.retry_after_secs(), 64);
    assert_eq!(gate.backoff_secs(), 64);

    assert!(backend.home().is_err());
    assert!(backend.profile().is_err());
    backend.set_queue_visible(true);
    for _ in 0..5 {
        let _ = backend.tick(1000);
    }
    assert_eq!(
        server.requests().len(),
        1,
        "hold blocks background requests"
    );

    clock.store(32_000, Ordering::SeqCst);
    assert_eq!(gate.retry_after_secs(), 32);
    assert!(gate.begin_manual_retry().is_err());
    let err = backend.profile().unwrap_err();
    assert!(err.contains("retry in 32s"), "{err}");
    assert_eq!(server.requests().len(), 1);

    clock.store(64_000, Ordering::SeqCst);
    assert_eq!(gate.retry_after_secs(), 0);
    assert!(gate.is_hold(), "countdown zero keeps the hold sticky");
    let err = backend.profile().unwrap_err();
    assert!(err.contains("retry in 0s"), "{err}");
    assert_eq!(server.requests().len(), 1, "no auto probe at zero");

    assert!(gate.begin_manual_retry().is_ok());
    let err = backend.profile().unwrap_err();
    assert!(err.contains("Spotify rate limit — retry in "), "{err}");
    assert_eq!(server.requests().len(), 2, "manual retry sends one probe");
    assert!(gate.backoff_secs() >= 128, "backoff doubled");
    assert!(gate.is_hold());

    assert!(gate.begin_manual_retry().is_err());
    let _ = backend.profile().unwrap_err();
    assert_eq!(server.requests().len(), 2, "early retry sends no probe");

    clock.store(400_000, Ordering::SeqCst);
    recover.store(true, Ordering::SeqCst);
    assert!(gate.begin_manual_retry().is_ok());
    let user = backend.profile().unwrap();
    assert_eq!(user.name, "Recovered User");
    assert_eq!(server.requests().len(), 3);
    assert!(!gate.is_hold());
    assert_eq!(gate.retry_after_secs(), 0);
    assert_eq!(gate.backoff_secs(), 0);
}

#[test]
fn auth_token_refresh_respects_shared_rate_limit_gate() {
    let server = TestServer::start(|req| {
        if req.path == "/api/token" {
            Response::json(429, json!({"error": "slow_down"})).with_header("Retry-After", "59")
        } else {
            Response::json(404, json!({"error": "not_found"}))
        }
    });
    let cfg = test_config(&server.base_url());
    let store = memory_store_with_token(&expired_token("old", Some("refresh")));
    let auth = RateLimitGate::new();
    let manager = AuthManager::new(cfg, store);
    manager.set_rate_limit_gate(auth.clone());
    let start = Instant::now();
    let err = manager.refresh_token().unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(
        err.to_string().contains("Spotify rate limit — retry in "),
        "{err}"
    );
    assert!(auth.is_hold());
    let token_requests = server
        .requests()
        .iter()
        .filter(|r| r.path == "/api/token")
        .count();
    assert_eq!(token_requests, 1);
    let err = manager.refresh_token().unwrap_err();
    assert!(err.to_string().contains("Spotify rate limit"), "{err}");
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/api/token")
            .count(),
        1,
        "shared gate must block automatic token refresh retry"
    );
}

#[test]
fn api_get_requests_are_cached_and_coalesce_duplicate_in_flight_calls() {
    let server = TestServer::start(|req| {
        if req.path == "/v1/me" {
            std::thread::sleep(Duration::from_millis(120));
            Response::json(
                200,
                json!({"id": "me1", "display_name": "Cache User", "product": "premium"}),
            )
        } else {
            Response::json(404, json!({"error": "not_found"}))
        }
    });
    let cfg = test_config(&server.base_url());
    let store = memory_store_with_token(&valid_token("tok", None));
    let auth = Arc::new(AuthManager::new(cfg.clone(), store));
    let client = Arc::new(ApiClient::new(cfg, auth).with_rate_limit_gate(RateLimitGate::new()));
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let c = Arc::clone(&client);
        let b = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            b.wait();
            c.get("/me", &[]).unwrap()
        }));
    }
    for handle in handles {
        let value = handle.join().unwrap();
        assert_eq!(value["display_name"], "Cache User");
    }
    let me_calls = server
        .requests()
        .iter()
        .filter(|r| r.path == "/v1/me")
        .count();
    assert_eq!(me_calls, 1, "two in-flight GETs share one request");
    let again = client.get("/me", &[]).unwrap();
    assert_eq!(again["id"], "me1");
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/v1/me")
            .count(),
        1,
        "cached GET sends no second request"
    );
}

#[test]
fn api_mutation_invalidates_cached_get_responses() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => Response::json(
            200,
            json!({"id": "me1", "display_name": "Cache User", "product": "premium"}),
        ),
        ("DELETE", "/v1/me/tracks/t1") => Response::empty(204),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let cfg = test_config(&server.base_url());
    let store = memory_store_with_token(&valid_token("tok", None));
    let auth = Arc::new(AuthManager::new(cfg.clone(), store));
    let client = ApiClient::new(cfg, auth).with_rate_limit_gate(RateLimitGate::new());
    let _ = client.get("/me", &[]).unwrap();
    let _ = client.get("/me", &[]).unwrap();
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/v1/me")
            .count(),
        1
    );
    let _ = client.delete("/me/tracks/t1", &[], None).unwrap();
    let _ = client.get("/me", &[]).unwrap();
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/v1/me")
            .count(),
        2,
        "mutation clears the GET cache"
    );
}

#[test]
fn api_429_auto_retries_once_after_short_retry_after_hold() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_handler = Arc::clone(&calls);
    let server = TestServer::start(move |req| {
        if req.path == "/v1/me" {
            let call = calls_handler.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                Response::json(429, json!({"error": {"status": 429, "message": "slow"}}))
                    .with_header("Retry-After", "1")
            } else {
                Response::json(
                    200,
                    json!({"id": "me1", "display_name": "After Hold", "product": "premium"}),
                )
            }
        } else {
            Response::json(404, json!({"error": "not_found"}))
        }
    });
    let cfg = test_config(&server.base_url());
    let store = memory_store_with_token(&valid_token("tok", None));
    let auth = Arc::new(AuthManager::new(cfg.clone(), store));
    let client = ApiClient::new(cfg, auth)
        .with_rate_limit_gate(RateLimitGate::new())
        .with_max_retries(1);
    let value = client
        .get("/me", &[])
        .expect("retry after Retry-After succeeds");
    assert_eq!(value["display_name"], "After Hold");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn idle_polling_backs_off_and_queue_polls_only_when_visible() {
    let server = TestServer::start(|req| match req.path.as_str() {
        "/v1/me/player" => Response::json(
            200,
            json!({"is_playing": false, "progress_ms": 0, "item": Value::Null, "currently_playing_type": "unknown"}),
        ),
        "/v1/me/player/queue" => {
            Response::json(200, json!({"currently_playing": null, "queue": []}))
        }
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let mut backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    backend.set_queue_visible(false);
    let _ = backend.tick(1000);
    let player_requests = |server: &TestServer| {
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/v1/me/player")
            .count()
    };
    let queue_requests = |server: &TestServer| {
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/v1/me/player/queue")
            .count()
    };
    assert_eq!(player_requests(&server), 1);
    assert_eq!(queue_requests(&server), 0);

    std::thread::sleep(Duration::from_millis(1100));
    let _ = backend.tick(1000);
    assert_eq!(
        player_requests(&server),
        1,
        "paused/no-track poll backoff is slower than 1 s"
    );
    assert_eq!(queue_requests(&server), 0);

    backend.set_queue_visible(true);
    let _ = backend.tick(1000);
    assert_eq!(queue_requests(&server), 1);
    assert_eq!(player_requests(&server), 1);
}

#[test]
fn home_keeps_other_shelves_when_one_endpoint_fails() {
    let server = TestServer::start(|req| match req.path.as_str() {
        "/v1/me" => Response::json(200, json!({"id": "me1", "display_name": "Alex"})),
        "/v1/me/playlists" => Response::json(
            200,
            paging(
                vec![sample_playlist("p1", "Owned Mix", "me1", "Alex", 2)],
                None,
                1,
            ),
        ),
        "/v1/me/player/recently-played" => Response::json(
            200,
            json!({
                "items": [
                    { "played_at": "2024-05-12T10:30:00Z", "track": track_json("r1", "Recent Track") }
                ]
            }),
        ),
        "/v1/me/albums" => Response::json(500, json!({"error": {"message": "boom"}})),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let home = backend.home().expect("partial home still returns");
    let shelf_ids: Vec<&str> = home.shelves.iter().map(|s| s.id.as_str()).collect();
    assert!(shelf_ids.contains(&"recently-played"), "{shelf_ids:?}");
    assert!(shelf_ids.contains(&"your-playlists"), "{shelf_ids:?}");
    assert!(!shelf_ids.contains(&"saved-albums"), "{shelf_ids:?}");
}

#[test]
fn error_status_and_message_are_typed() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => Response::json(
            403,
            json!({"error": {"status": 403, "message": "Player command failed"}}),
        ),
        ("GET", "/v1/tracks/missing") => Response::json(
            404,
            json!({"error": {"status": 404, "message": "Track not found"}}),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let err = backend.profile().unwrap_err();
    assert!(err.contains("spotify api error (403)"), "{err}");
    assert!(err.contains("Player command failed"), "{err}");
    assert!(backend.get_track("missing").unwrap().is_none());
}

#[test]
fn saved_tracks_paging_follows_next_links() {
    let server = TestServer::start(|req| {
        if req.path != "/v1/me/tracks" {
            return Response::json(404, json!({"error": "not_found"}));
        }
        if req.query.get("offset").map(String::as_str) == Some("50") {
            Response::json(
                200,
                paging(
                    vec![json!({
                        "added_at": "2024-05-13T10:30:00Z",
                        "track": track_json("t2", "Second Track")
                    })],
                    None,
                    2,
                ),
            )
        } else {
            let host = req.header("host").unwrap_or("127.0.0.1").to_string();
            Response::json(
                200,
                paging(
                    vec![
                        json!({
                            "added_at": "2024-05-12T10:30:00Z",
                            "track": track_json("t1", "Neon Weather")
                        }),
                        Value::Null,
                    ],
                    Some(&format!("http://{host}/v1/me/tracks?offset=50&limit=50")),
                    2,
                ),
            )
        }
    });
    let cfg = test_config(&server.base_url());
    let store = memory_store_with_token(&valid_token("tok", None));
    let auth = Arc::new(AuthManager::new(cfg.clone(), store));
    let client = ApiClient::new(cfg, auth);
    let tracks = client.saved_tracks().unwrap();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].id, "t1");
    assert_eq!(tracks[0].album.name, "Glass Hours");
    assert_eq!(tracks[0].cover, "https://img.example/album.jpg");
    assert_eq!(tracks[0].added_at, Some(1_715_509_800_000));
    assert_eq!(tracks[0].is_liked, Some(true));
    assert_eq!(tracks[1].id, "t2");
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0].query.get("limit").map(String::as_str),
        Some("50")
    );
    assert_eq!(
        requests[1].query.get("offset").map(String::as_str),
        Some("50")
    );
    assert_eq!(
        requests[1].query.get("limit").map(String::as_str),
        Some("50")
    );
}

#[test]
fn search_maps_all_types_and_supports_paging() {
    let server = TestServer::start(|req| match req.path.as_str() {
        "/v1/search" => Response::json(
            200,
            json!({
                "tracks": { "items": [ track_json("t1", "Neon Weather") ] },
                "artists": { "items": [{
                    "id": "ar1", "uri": "spotify:artist:ar1", "name": "Nova Hart",
                    "images": [{ "url": "https://img/artist" }], "followers": { "total": 99 },
                    "genres": ["indie", "electronic"]
                }] },
                "albums": { "items": [ album_json("al1", "Glass Hours", "album", "2024-05-12") ] },
                "playlists": { "items": [ sample_playlist("p1", "Focus", "owner1", "Alex", 4) ] },
                "shows": { "items": [{ "id": "sh1", "name": "Signal", "publisher": "Spline", "total_episodes": 2, "images": [] }] },
                "episodes": { "items": [{ "id": "ep1", "name": "Echo", "duration_ms": 60000, "images": [] }] },
                "audiobooks": { "items": [{ "id": "ab1", "name": "Glass", "authors": [{ "name": "Mira" }], "total_chapters": 3, "images": [] }] }
            }),
        ),
        "/" => Response::text(200, r#"<script src="/web-player.abc123.js"></script>"#),
        "/web-player.abc123.js" => {
            Response::text(200, r#"var x={secret:"TESTSECRET",version:61};"#)
        }
        "/api/server-time" => Response::json(200, json!({"serverTime": 1_798_119_954u64})),
        "/api/token" => Response::json(
            200,
            json!({
                "accessToken": "anon-token",
                "clientId": "web-client",
                "accessTokenExpirationTimestampMs": 4_102_444_800_000u64,
                "isAnonymous": true
            }),
        ),
        "/v1/clienttoken" => Response::json(
            200,
            json!({"granted_token": {"token": "ct", "refreshAfterTimestampMs": 4_102_444_800_000u64}}),
        ),
        "/pathfinder/v2/query" => Response::json(
            200,
            json!({"data": {"searchV2": {"users": {"items": [{
                "__typename": "UserResponseWrapper",
                "data": {"__typename": "User", "uri": "spotify:user:neonfan",
                    "id": "neonfan", "username": "neonfan", "displayName": "Neon Fan",
                    "avatar": {"sources": [{"height": 300, "url": "https://img/user"}]}}
            }], "totalCount": 1}}}}),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let all = backend.search("neon", "all").unwrap();
    assert_eq!(all.source.as_deref(), Some("spotify"));
    let kinds: Vec<&str> = all.items.iter().map(|i| i.kind.as_str()).collect();
    assert_eq!(
        kinds,
        vec![
            "track",
            "artist",
            "album",
            "playlist",
            "show",
            "episode",
            "audiobook"
        ]
    );
    assert_eq!(all.items[0].title, "Neon Weather");
    assert!(all.items[0].track.is_some());
    assert!(all.items[1].round);
    assert_eq!(all.items[1].cover, "https://img/artist");
    assert!(all.items[2].subtitle.contains("2024"));
    assert_eq!(all.items[2].meta.as_deref(), Some("album"));
    assert_eq!(all.items[1].meta, None);
    assert_eq!(all.items[3].meta.as_deref(), Some("4 tracks"));
    assert_eq!(all.items[4].kind, "show");
    assert_eq!(all.items[5].kind, "episode");
    assert_eq!(all.items[6].kind, "audiobook");
    let first_req = server.requests().remove(0);
    assert_eq!(
        first_req.query.get("type").map(String::as_str),
        Some("track,artist,album,playlist,show,episode,audiobook")
    );
    assert_eq!(first_req.query.get("offset").map(String::as_str), Some("0"));
    assert_eq!(first_req.query.get("limit").map(String::as_str), Some("10"));

    server.clear_requests();
    let page = backend.search_page("neon", "artists", 20, 5).unwrap();
    assert!(page.items.iter().all(|i| i.kind == "artist"));
    let req = server.requests().remove(0);
    assert_eq!(req.query.get("type").map(String::as_str), Some("artist"));
    assert_eq!(req.query.get("offset").map(String::as_str), Some("20"));
    assert_eq!(req.query.get("limit").map(String::as_str), Some("5"));

    // Users filter uses the internal searchUsers query, never Web API type=user.
    server.clear_requests();
    let users = backend.search_page("neon", "users", 0, 10).unwrap();
    assert_eq!(users.items.len(), 1);
    assert_eq!(users.items[0].kind, "user");
    assert_eq!(users.items[0].title, "Neon Fan");
    assert_eq!(users.source.as_deref(), Some("spotify-internal"));
    assert!(server.requests().iter().all(|r| r.path != "/v1/search"));
    assert!(server
        .requests()
        .iter()
        .any(|r| r.path == "/pathfinder/v2/query" && r.json()["operationName"] == "searchUsers"));

    for (filter, expected) in [
        ("songs", "track"),
        ("artists", "artist"),
        ("albums", "album"),
        ("playlists", "playlist"),
        ("shows", "show"),
        ("episodes", "episode"),
        ("audiobooks", "audiobook"),
    ] {
        server.clear_requests();
        backend.search("neon", filter).unwrap();
        let req = server.requests().remove(0);
        assert_eq!(
            req.query.get("type").map(String::as_str),
            Some(expected),
            "filter {filter}"
        );
        assert_eq!(req.query.get("limit").map(String::as_str), Some("10"));
    }
}

#[test]
fn library_state_maps_saved_items_and_local_files() {
    let local_track = {
        let mut value = track_json("local-1", "Basement Demo");
        value["uri"] = json!("spotify:local:Demo:Local:Basement:200");
        value["is_local"] = json!(true);
        value
    };
    let server = TestServer::start(move |req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => {
            Response::json(200, json!({ "id": "me1", "display_name": "Alex Rivera" }))
        }
        ("GET", "/v1/me/tracks") => Response::json(
            200,
            paging(
                vec![
                    json!({"added_at": "2024-05-12T10:30:00Z", "track": track_json("t1", "Neon Weather")}),
                    json!({"added_at": "2024-05-12T10:30:00Z", "track": local_track}),
                ],
                None,
                2,
            ),
        ),
        ("GET", "/v1/me/playlists") => Response::json(
            200,
            paging(
                vec![
                    sample_playlist("p-owned", "Mine", "me1", "Alex", 3),
                    sample_playlist("p-ext", "City Pop", "other", "Editor", 5),
                ],
                None,
                2,
            ),
        ),
        ("GET", "/v1/me/albums") => Response::json(
            200,
            paging(
                vec![json!({
                    "added_at": "2024-01-01T00:00:00Z",
                    "album": album_json("al1", "Glass Hours", "album", "2024-05-12")
                })],
                None,
                1,
            ),
        ),
        ("GET", "/v1/me/following") => Response::json(
            200,
            json!({
                "artists": {
                    "items": [{
                        "id": "ar1", "uri": "spotify:artist:ar1", "name": "Nova Hart",
                        "images": [{ "url": "https://img/artist" }],
                        "followers": { "total": 4200 }, "genres": ["indie"]
                    }],
                    "next": null,
                    "total": 1
                }
            }),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let lib = backend.library_state();
    assert_eq!(lib.liked.name, "Liked Songs");
    assert_eq!(lib.liked.track_count, 2);
    assert_eq!(lib.playlists.len(), 2);
    let owned = lib.playlists.iter().find(|p| p.id == "p-owned").unwrap();
    assert!(owned.is_owned);
    assert_eq!(owned.is_external, Some(false));
    let external = lib.playlists.iter().find(|p| p.id == "p-ext").unwrap();
    assert!(!external.is_owned);
    assert_eq!(external.cover, "https://img.example/p-ext.jpg");
    assert_eq!(lib.albums.len(), 1);
    assert_eq!(lib.albums[0].is_liked, Some(true));
    assert_eq!(lib.albums[0].cover, "https://img.example/al1.jpg");
    assert_eq!(lib.artists.len(), 1);
    assert_eq!(lib.artists[0].followers, Some(4200));
    let local = lib.local_files.unwrap();
    assert_eq!(local.len(), 1);
    assert_eq!(local[0].name, "Basement Demo");
    assert!(backend.is_saved("spotify:track:t1"));
    assert!(backend.is_saved("spotify:album:al1"));
    assert!(backend.is_saved("spotify:artist:ar1"));
    assert!(backend.is_saved("spotify:playlist:p-owned"));
    let local_again = backend.local_tracks().unwrap();
    assert_eq!(local_again.len(), 1);
    let following_req = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/v1/me/following")
        .unwrap();
    assert_eq!(
        following_req.query.get("type").map(String::as_str),
        Some("artist")
    );
}

#[test]
fn playlist_payload_with_tracks_and_items_parses() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => Response::json(200, json!({ "id": "me1", "display_name": "Alex" })),
        ("GET", "/v1/me/playlists") => Response::json(
            200,
            paging(
                vec![
                    json!({
                        "id": "both", "name": "Both", "owner": { "id": "me1", "display_name": "Alex" },
                        "images": [{ "url": "https://img/both" }],
                        "tracks": { "total": 1, "items": [{ "track": track_json("t1", "Old Shape") }] },
                        "items": { "total": 1, "items": [{ "track": track_json("t2", "New Shape") }] }
                    }),
                    json!({
                        "id": "both-fallback", "name": "Fallback", "owner": { "id": "me1", "display_name": "Alex" },
                        "images": [{ "url": "https://img/fallback" }],
                        "tracks": { "total": 0, "items": [] },
                        "items": { "total": 1, "items": [{ "track": track_json("t3", "Fallback Item") }] }
                    }),
                    json!({
                        "id": "items-only", "name": "Items", "owner": { "id": "me1", "display_name": "Alex" },
                        "items": { "total": 1, "items": [{ "track": track_json("t4", "Items Only") }] }
                    }),
                    json!({
                        "id": "tracks-only", "name": "Tracks", "owner": { "id": "me1", "display_name": "Alex" },
                        "tracks": { "total": 1, "items": [{ "track": track_json("t5", "Tracks Only") }] }
                    }),
                ],
                None,
                4,
            ),
        ),
        ("GET", "/v1/playlists/both-fallback") => Response::json(
            200,
            json!({
                "id": "both-fallback", "uri": "spotify:playlist:both-fallback", "name": "Fallback",
                "owner": { "id": "me1", "display_name": "Alex" },
                "tracks": { "total": 0, "items": [] },
                "items": { "total": 1, "items": [{ "track": track_json("t3", "Fallback Item") }] },
                "public": false, "collaborative": false
            }),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let playlists = backend
        .library_playlists_result()
        .expect("playlist with both tracks and items must parse");
    assert_eq!(playlists.len(), 4);
    let ids: Vec<&str> = playlists.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["both", "both-fallback", "items-only", "tracks-only"]
    );
    assert_eq!(playlists[0].cover, "https://img/both");
    assert_eq!(playlists[0].track_count, 1);
    assert_eq!(playlists[1].cover, "https://img/fallback");
    assert_eq!(playlists[1].track_count, 1);
    assert_eq!(playlists[2].track_count, 1);
    assert_eq!(playlists[3].track_count, 1);
    let details = backend.playlist_get("both-fallback").unwrap();
    assert_eq!(details.track_list.len(), 1);
    assert_eq!(details.track_list[0].id, "t3");
}

#[test]
fn library_tab_results_parse_all_sections() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => Response::json(200, json!({ "id": "me1", "display_name": "Alex" })),
        ("GET", "/v1/me/playlists") => Response::json(
            200,
            paging(
                vec![
                    json!({ "id": "p1", "name": "Mix", "owner": { "id": "me1" }, "tracks": { "total": 0 } }),
                ],
                None,
                1,
            ),
        ),
        ("GET", "/v1/me/albums") => Response::json(
            200,
            paging(
                vec![json!({
                    "album": album_json("al1", "Glass Hours", "album", "2024-05-12")
                })],
                None,
                1,
            ),
        ),
        ("GET", "/v1/me/following") => Response::json(
            200,
            json!({
                "artists": {
                    "items": [{ "id": "ar1", "name": "Nova Hart", "images": [{ "url": "https://img/ar" }] }],
                    "next": null
                }
            }),
        ),
        ("GET", "/v1/me/shows") => Response::json(
            200,
            paging(
                vec![json!({
                    "show": {
                        "id": "sh1", "name": "Signal", "publisher": "Spline",
                        "images": [{ "url": "https://img/show" }], "total_episodes": 2
                    }
                })],
                None,
                1,
            ),
        ),
        ("GET", "/v1/me/audiobooks") => Response::json(
            200,
            paging(
                vec![json!({
                    "audiobook": {
                        "id": "ab1", "name": "Glass Horizon", "authors": [{ "name": "Mira" }],
                        "images": [{ "url": "https://img/book" }], "total_chapters": 3
                    }
                })],
                None,
                1,
            ),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let playlists = backend.library_playlists_result().unwrap();
    assert_eq!(playlists.len(), 1);
    let albums = backend.library_albums_result().unwrap();
    assert_eq!(albums.len(), 1);
    assert_eq!(albums[0].cover, "https://img.example/al1.jpg");
    let artists = backend.library_artists_result().unwrap();
    assert_eq!(artists.len(), 1);
    assert_eq!(artists[0].avatar, "https://img/ar");
    let shows = backend.saved_shows().unwrap();
    assert_eq!(shows.len(), 1);
    assert_eq!(shows[0].cover, "https://img/show");
    let audiobooks = backend.saved_audiobooks().unwrap();
    assert_eq!(audiobooks.len(), 1);
    assert_eq!(audiobooks[0].cover, "https://img/book");
}

#[test]
fn playlist_crud_and_mutations_call_expected_endpoints() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => Response::json(200, json!({ "id": "me1", "display_name": "Alex" })),
        ("POST", "/v1/me/playlists") => Response::json(
            201,
            json!({
                "id": "new1", "uri": "spotify:playlist:new1", "name": "Mix",
                "description": "Desc", "owner": { "id": "me1", "display_name": "Alex" },
                "tracks": { "total": 0 }, "public": false
            }),
        ),
        ("PUT", "/v1/playlists/p1") => Response::empty(200),
        ("POST", "/v1/playlists/p1/items") => Response::json(201, json!({"snapshot_id": "s1"})),
        ("GET", "/v1/playlists/p1") => Response::json(
            200,
            json!({
                "id": "p1", "uri": "spotify:playlist:p1", "name": "Focus",
                "owner": { "id": "me1", "display_name": "Alex" },
                "images": [{ "url": "https://img/p1" }],
                "tracks": {
                    "total": 2,
                    "items": [
                        { "track": track_json("t1", "One") },
                        { "track": track_json("t2", "Two") }
                    ]
                },
                "public": true,
                "collaborative": false
            }),
        ),
        ("DELETE", "/v1/playlists/p1/items") => Response::json(200, json!({"snapshot_id": "s2"})),
        ("PUT", "/v1/playlists/p1/items") => Response::json(200, json!({"snapshot_id": "s3"})),
        ("PUT" | "DELETE", "/v1/me/library") => Response::empty(204),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let mut backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let created = backend.playlist_create("Mix", Some("Desc")).unwrap();
    assert_eq!(created.id, "new1");
    assert!(created.is_owned);

    backend
        .playlist_update_details(
            "p1",
            PlaylistPatch {
                name: Some("Renamed".into()),
                description: Some("New desc".into()),
            },
        )
        .unwrap();

    let mut t1 = sample_track();
    t1.id = "t1".into();
    t1.uri = "spotify:track:t1".into();
    let mut t2 = sample_track();
    t2.id = "t2".into();
    t2.uri = "spotify:track:t2".into();
    backend.playlist_add_tracks("p1", vec![t1, t2]).unwrap();

    let details = backend.playlist_get("p1").unwrap();
    assert_eq!(details.playlist.id, "p1");
    assert!(details.editable);
    assert_eq!(details.track_list.len(), 2);
    assert_eq!(details.playlist.track_count, 2);
    assert_eq!(details.playlist.duration_ms, Some(400_000));

    backend.playlist_remove_tracks("p1", vec![1]).unwrap();
    backend.playlist_reorder("p1", 0, 2).unwrap();
    backend.playlist_save("p1").unwrap();
    assert!(backend.is_saved("spotify:playlist:p1"));
    backend.playlist_unsave("p1").unwrap();
    assert!(!backend.is_saved("spotify:playlist:p1"));

    let requests = server.requests();
    let find = |method: &str, path: &str| -> Vec<Request> {
        requests
            .iter()
            .filter(|r| r.method == method && r.path == path)
            .cloned()
            .collect()
    };
    let create_req = &find("POST", "/v1/me/playlists")[0];
    assert_eq!(create_req.json()["name"], "Mix");
    assert_eq!(create_req.json()["description"], "Desc");
    let update_req = &find("PUT", "/v1/playlists/p1")[0];
    assert_eq!(update_req.json()["name"], "Renamed");
    assert_eq!(update_req.json()["description"], "New desc");
    let add_req = &find("POST", "/v1/playlists/p1/items")[0];
    assert_eq!(
        add_req.json()["uris"],
        json!(["spotify:track:t1", "spotify:track:t2"])
    );
    let delete_req = &find("DELETE", "/v1/playlists/p1/items")[0];
    assert_eq!(
        delete_req.json()["items"],
        json!([{ "uri": "spotify:track:t2", "positions": [1] }])
    );
    assert!(delete_req.json().get("tracks").is_none());
    let reorder_req = &find("PUT", "/v1/playlists/p1/items")[0];
    assert_eq!(reorder_req.json()["range_start"], 0);
    assert_eq!(reorder_req.json()["insert_before"], 3);
    assert_eq!(reorder_req.json()["range_length"], 1);
    let library_reqs = find("PUT", "/v1/me/library");
    assert_eq!(library_reqs.len(), 1);
    assert_eq!(
        library_reqs[0].query.get("uris").map(String::as_str),
        Some("spotify:playlist:p1")
    );
    let unsave_reqs = find("DELETE", "/v1/me/library");
    assert_eq!(unsave_reqs.len(), 1);
}

#[test]
fn album_artist_and_track_mapping_supports_discs_and_groups() {
    let album_track = |id: &str, name: &str, disc: u32| {
        json!({
            "id": id,
            "uri": format!("spotify:track:{id}"),
            "name": name,
            "duration_ms": 100_000,
            "explicit": false,
            "is_local": false,
            "is_playable": true,
            "disc_number": disc,
            "artists": [{ "id": "artist-1", "uri": "spotify:artist:artist-1", "name": "Nova Hart" }]
        })
    };
    let server = TestServer::start(move |req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/albums/al1") => {
            let mut album = album_json("al1", "Glass Hours", "album", "2024-05-12");
            album["tracks"] = json!({
                "items": [
                    album_track("a1", "Disc One Song", 1),
                    album_track("a2", "Disc Two Song", 2)
                ],
                "total": 2
            });
            Response::json(200, album)
        }
        ("GET", "/v1/artists/ar1") => Response::json(
            200,
            json!({
                "id": "ar1", "uri": "spotify:artist:ar1", "name": "Nova Hart",
                "images": [{ "url": "https://img/artist" }],
                "followers": { "total": 4200 }, "genres": ["indie", "electronic"]
            }),
        ),
        ("GET", "/v1/artists/ar1/top-tracks") => {
            Response::json(200, json!({ "tracks": [ track_json("top1", "Top Song") ] }))
        }
        ("GET", "/v1/artists/ar1/albums") => Response::json(
            200,
            json!({
                "items": [
                    album_json("al-old", "Old Album", "album", "2020-01-01"),
                    album_json("s-new", "New Single", "single", "2025-06-01"),
                    album_json("al-new", "New Album", "album", "2024-05-12")
                ]
            }),
        ),
        ("GET", "/v1/tracks/tr1") => Response::json(200, track_json("tr1", "Single Track")),
        ("GET", "/v1/tracks/missing") => Response::json(
            404,
            json!({"error": {"status": 404, "message": "Track not found"}}),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));

    let album = backend.get_album("spotify:album:al1").unwrap();
    assert_eq!(album.album.name, "Glass Hours");
    assert_eq!(album.album.year, 2024);
    assert_eq!(album.track_list.len(), 2);
    assert_eq!(album.track_list[0].album.name, "Glass Hours");
    assert_eq!(
        album.track_list[0].album.cover,
        "https://img.example/al1.jpg"
    );
    assert_eq!(album.album.duration_ms, Some(200_000));
    let discs = album.discs.unwrap();
    assert_eq!(discs.len(), 2);
    assert_eq!(discs[1].title, "Disc 2");
    assert_eq!(discs[1].tracks[0].id, "a2");

    let artist = backend.get_artist("ar1").unwrap();
    assert_eq!(artist.artist.name, "Nova Hart");
    assert_eq!(artist.artist.followers, Some(4200));
    assert_eq!(artist.popular_tracks.len(), 1);
    assert_eq!(artist.albums.len(), 2);
    assert!(artist.albums.iter().all(|a| a.album_type == "album"));
    assert_eq!(artist.albums[0].id, "al-new");
    assert_eq!(artist.singles.len(), 1);
    assert_eq!(artist.singles[0].id, "s-new");
    assert_eq!(artist.latest_release.unwrap().id, "s-new");

    assert_eq!(
        backend.get_track("tr1").unwrap().unwrap().name,
        "Single Track"
    );
    assert!(backend.get_track("missing").unwrap().is_none());
}

#[test]
fn devices_transfer_queue_and_playback_controls() {
    let server = TestServer::start(|req| {
        let control_paths = [
            "/v1/me/player",
            "/v1/me/player/play",
            "/v1/me/player/pause",
            "/v1/me/player/seek",
            "/v1/me/player/volume",
            "/v1/me/player/shuffle",
            "/v1/me/player/repeat",
            "/v1/me/player/next",
            "/v1/me/player/previous",
            "/v1/me/player/queue",
        ];
        if matches!(req.method.as_str(), "PUT" | "POST")
            && control_paths.contains(&req.path.as_str())
        {
            return Response::empty(204);
        }
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/v1/me/player/devices") => Response::json(
                200,
                json!({
                    "devices": [
                        { "id": "living-room", "name": "Living Room Speaker", "type": "Speaker", "is_active": false, "volume_percent": 45, "is_private_session": false, "is_restricted": false },
                        { "id": "spline-desktop", "name": "Spline", "type": "Computer", "is_active": true, "volume_percent": 72, "is_private_session": false, "is_restricted": false }
                    ]
                }),
            ),
            ("GET", "/v1/me/player/queue") => Response::json(
                200,
                json!({
                    "currently_playing": track_json("qcur", "Current Song"),
                    "queue": [track_json("q1", "Next One"), track_json("q2", "Next Two")]
                }),
            ),
            ("GET", "/v1/me/tracks") => Response::json(
                200,
                paging(
                    vec![
                        json!({"added_at": "2024-05-12T10:30:00Z", "track": track_json("t1", "Neon Weather")}),
                    ],
                    None,
                    1,
                ),
            ),
            _ => Response::json(404, json!({"error": "not_found"})),
        }
    });
    let mut backend = backend_with_token(&server.base_url(), &valid_token("tok", None));

    let devices = backend.devices().unwrap();
    assert_eq!(devices.len(), 2);
    assert_eq!(devices[0].kind, "Speaker");
    assert!(devices[1].active);
    backend.transfer_playback("living-room", true).unwrap();

    backend.pause().unwrap();
    backend.play().unwrap();
    backend.next().unwrap();
    backend.back().unwrap();
    backend.seek(30_000).unwrap();
    backend.set_volume(0.5).unwrap();
    backend.set_shuffle(true).unwrap();
    backend.set_repeat("track").unwrap();
    assert!(backend.set_repeat("bogus").is_err());

    backend.play_uri("spotify:playlist:p1", None).unwrap();
    backend
        .play_uri("spotify:track:t1", Some("spotify:album:a1"))
        .unwrap();
    backend.play_uri("spotify:collection:tracks", None).unwrap();

    let state = backend.player_state();
    assert_eq!(state.volume, 0.5);
    assert!(state.shuffle);
    assert_eq!(state.repeat, "track");
    assert!(!state.paused);

    let queue = backend.queue_state();
    assert_eq!(queue.current.as_ref().unwrap().track.name, "Current Song");
    assert_eq!(queue.next.len(), 2);
    assert!(!queue.can_reorder);
    backend.queue_add(sample_track(), "next").unwrap();
    assert_eq!(backend.queue_state().next.len(), 3);
    assert!(backend.queue_add(sample_track(), "mid").is_err());
    assert!(backend
        .queue_remove("x")
        .unwrap_err()
        .contains("unsupported"));
    assert!(backend
        .queue_reorder(0, 1)
        .unwrap_err()
        .contains("unsupported"));
    assert!(backend
        .queue_undo_remove(UndoRemoveItem {
            queue_id: "x".into(),
            track: sample_track(),
            index: 0
        })
        .unwrap_err()
        .contains("unsupported"));

    let requests = server.requests();
    let find = |method: &str, path: &str| -> Vec<Request> {
        requests
            .iter()
            .filter(|r| r.method == method && r.path == path)
            .cloned()
            .collect()
    };
    let transfer = &find("PUT", "/v1/me/player")[0];
    assert_eq!(transfer.json()["device_ids"], json!(["living-room"]));
    assert_eq!(transfer.json()["play"], true);
    assert_eq!(find("PUT", "/v1/me/player/pause").len(), 1);
    assert_eq!(find("POST", "/v1/me/player/next").len(), 1);
    assert_eq!(find("POST", "/v1/me/player/previous").len(), 1);
    let seek = &find("PUT", "/v1/me/player/seek")[0];
    assert_eq!(
        seek.query.get("position_ms").map(String::as_str),
        Some("30000")
    );
    let volume = &find("PUT", "/v1/me/player/volume")[0];
    assert_eq!(
        volume.query.get("volume_percent").map(String::as_str),
        Some("50")
    );
    let shuffle = &find("PUT", "/v1/me/player/shuffle")[0];
    assert_eq!(shuffle.query.get("state").map(String::as_str), Some("true"));
    let repeat = &find("PUT", "/v1/me/player/repeat")[0];
    assert_eq!(repeat.query.get("state").map(String::as_str), Some("track"));
    let plays = find("PUT", "/v1/me/player/play");
    assert_eq!(plays.len(), 4);
    assert_eq!(plays[1].json()["context_uri"], "spotify:playlist:p1");
    assert_eq!(plays[2].json()["context_uri"], "spotify:album:a1");
    assert_eq!(plays[2].json()["offset"]["uri"], "spotify:track:t1");
    assert_eq!(plays[3].json()["uris"], json!(["spotify:track:t1"]));
    let add_queue = &find("POST", "/v1/me/player/queue")[0];
    assert_eq!(
        add_queue.query.get("uri").map(String::as_str),
        Some("spotify:track:t1")
    );
}

#[test]
fn profile_home_and_recently_played_use_real_endpoints() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => Response::json(
            200,
            json!({
                "id": "me1", "display_name": "Alex Rivera",
                "images": [{ "url": "https://img/avatar" }],
                "followers": { "total": 12 }, "product": "premium"
            }),
        ),
        ("GET", "/v1/me/playlists") => Response::json(
            200,
            paging(
                vec![
                    sample_playlist("p1", "Owned One", "me1", "Alex", 2),
                    sample_playlist("p2", "Owned Two", "me1", "Alex", 2),
                    sample_playlist("p3", "Owned Three", "me1", "Alex", 2),
                    sample_playlist("p4", "External", "other", "Other", 2),
                ],
                None,
                4,
            ),
        ),
        ("GET", "/v1/me/player/recently-played") => Response::json(
            200,
            json!({
                "items": [
                    { "played_at": "2024-05-12T10:30:00Z", "track": track_json("r1", "Recent Track") },
                    { "played_at": "2024-05-12T10:25:00Z", "track": track_json("r1", "Recent Track") }
                ]
            }),
        ),
        ("GET", "/v1/me/albums") => Response::json(
            200,
            paging(
                vec![json!({ "album": album_json("al1", "Saved Album", "album", "2023-01-01") })],
                None,
                1,
            ),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let profile = backend.profile().unwrap();
    assert_eq!(profile.name, "Alex Rivera");
    assert_eq!(profile.avatar, "https://img/avatar");
    assert_eq!(profile.followers, Some(12));
    assert_eq!(profile.product.as_deref(), Some("premium"));
    assert_eq!(profile.uri, "spotify:user:me1");

    let home = backend.home().unwrap();
    assert_eq!(home.mixes.len(), 3);
    assert!(home.mixes.iter().all(|m| m.is_owned));
    let shelf_ids: Vec<&str> = home.shelves.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        shelf_ids,
        vec!["recently-played", "saved-albums", "your-playlists"]
    );
    assert!(home.source_choices.iter().any(|p| p.id == "lrclib"));
    assert_eq!(home.shelves[0].items[0].title, "Recent Track");

    let recent = backend.recently_played().unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].name, "Recent Track");
    let status = backend.auth_status();
    assert!(status.authenticated);
    assert_eq!(status.user_name.as_deref(), Some("Alex Rivera"));
    assert_eq!(status.product.as_deref(), Some("premium"));
}

#[test]
fn tick_polls_player_interpolates_progress_and_resolves_context_name() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_handler = Arc::clone(&calls);
    let server = TestServer::start(move |req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me/player") => {
            let n = calls_handler.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                Response::json(
                    200,
                    json!({
                        "is_playing": true,
                        "progress_ms": 1000,
                        "shuffle_state": false,
                        "repeat_state": "off",
                        "device": { "id": "d1", "name": "Spline", "type": "Computer", "is_active": true, "volume_percent": 70 },
                        "context": { "uri": "spotify:playlist:p1", "type": "playlist" },
                        "item": track_json("t1", "Neon Weather")
                    }),
                )
            } else {
                Response::json(
                    200,
                    json!({
                        "is_playing": false,
                        "progress_ms": 5000,
                        "shuffle_state": false,
                        "repeat_state": "off",
                        "device": { "id": "d1", "name": "Spline", "type": "Computer", "is_active": true, "volume_percent": 70 },
                        "context": { "uri": "spotify:playlist:p1", "type": "playlist" },
                        "item": track_json("t1", "Neon Weather")
                    }),
                )
            }
        }
        ("GET", "/v1/playlists/p1") => Response::json(200, json!({ "name": "Focus Mix" })),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let mut backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let out = backend.tick(0);
    assert!(out.player_changed);
    assert_eq!(out.progress, Some((1000, 200_000)));
    let state = backend.player_state();
    assert_eq!(state.track.as_ref().unwrap().id, "t1");
    assert_eq!(state.context.as_ref().unwrap().name, "Focus Mix");
    assert_eq!(state.context.as_ref().unwrap().kind, "playlist");

    let out = backend.tick(500);
    assert_eq!(out.progress, Some((1500, 200_000)));
    assert!(!out.player_changed);
    assert_eq!(backend.progress_ms(), 1500);

    std::thread::sleep(Duration::from_millis(1050));
    let out = backend.tick(0);
    assert!(out.player_changed);
    assert_eq!(out.progress, Some((5000, 200_000)));
    assert!(backend.player_state().paused);
}

#[test]
fn real_backend_without_credentials_returns_not_configured() {
    let store = Arc::new(MemorySecretStore::default());
    let mut backend = backend_with_store(store, "http://127.0.0.1:1");
    assert!(backend.profile().unwrap_err().contains("not configured"));
    assert!(backend.home().unwrap_err().contains("not configured"));
    assert!(backend.play().unwrap_err().contains("not configured"));
    assert!(backend.devices().unwrap_err().contains("not configured"));
    assert!(backend
        .playlist_get("x")
        .unwrap_err()
        .contains("not configured"));
    assert_eq!(backend.tick(500), Default::default());
    assert!(!backend.auth_status().authenticated);
    assert_eq!(backend.lyrics_providers().len(), 4);
    let info = backend.platform_info();
    assert!(info.native);
    assert_eq!(info.capabilities.get("spotify"), Some(&false));
    assert_eq!(backend.search_history().recent_queries.len(), 0);
}

#[test]
fn logout_clears_token_and_emits_event() {
    let store = memory_store_with_token(&valid_token("tok", Some("ref")));
    let cfg = test_config("http://127.0.0.1:1");
    let backend = RealBackend::with_config(cfg, Some(Arc::clone(&store) as Arc<dyn SecretStore>));
    assert!(backend.auth_status().authenticated);
    let mut backend = backend;
    backend.logout().unwrap();
    assert!(!backend.auth_status().authenticated);
    assert!(store.get(TOKEN_STORE_KEY).unwrap().is_none());
    assert!(store.get(WEB_TOKEN_STORE_KEY).unwrap().is_none());
    assert_eq!(backend.auth_events().last().unwrap().kind, "logout");
}

#[test]
fn lyrics_lrclib_synced_search_fallback_and_providers() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/lrclib/get") => Response::json(404, json!({"code": "not_found"})),
        ("GET", "/lrclib/search") => Response::json(
            200,
            json!([
                {
                    "trackName": "Neon Weather", "artistName": "Other Band",
                    "duration": 200.0, "syncedLyrics": "[00:01.00]Wrong"
                },
                {
                    "trackName": "Neon Weather", "artistName": "Nova Hart",
                    "albumName": "Glass Hours", "duration": 200.0,
                    "plainLyrics": "Hello\nWorld",
                    "syncedLyrics": "[00:01.00]Hello\n[00:04.00]World"
                }
            ]),
        ),
        ("GET", "/ovh/Nova%20Hart/Neon%20Weather") => {
            Response::json(200, json!({ "lyrics": "Line one\nLine two\n\nLine three" }))
        }
        ("GET", "/netease/search/get") => Response::json(
            200,
            json!({
                "result": {
                    "songs": [{
                        "id": 42, "name": "Neon Weather",
                        "artists": [{ "name": "Nova Hart" }],
                        "album": { "name": "Glass Hours" },
                        "duration": 200_000
                    }]
                }
            }),
        ),
        ("GET", "/netease/song/lyric") => Response::json(
            200,
            json!({ "yrc": { "lyric": "[1000,3000](1000,500,0)Hello (1500,500,0)world" } }),
        ),
        ("GET", "/itunes") => Response::json(
            200,
            json!({
                "results": [{
                    "trackId": 7, "trackName": "Neon Weather", "artistName": "Nova Hart",
                    "collectionName": "Glass Hours", "trackTimeMillis": 200_000
                }]
            }),
        ),
        ("GET", "/lyrical/apple-music/lyrics") => Response::json(
            200,
            json!({ "elrc": "[00:01.00]<00:01.00>Hello <00:01.50>world\n[00:03.00]Plain line" }),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let service = LyricsService::new(test_config(&server.base_url()));
    let track = sample_track();

    let lrclib = service.fetch(&track, Some("lrclib"));
    assert_eq!(lrclib.kind, "line");
    assert_eq!(lrclib.provider.as_deref(), Some("lrclib"));
    assert_eq!(lrclib.lines.len(), 2);
    assert_eq!(lrclib.lines[1].text, "World");
    let requests = server.requests();
    let exact = requests.iter().find(|r| r.path == "/lrclib/get").unwrap();
    assert_eq!(
        exact.query.get("track_name").map(String::as_str),
        Some("Neon Weather")
    );
    assert_eq!(
        exact.query.get("artist_name").map(String::as_str),
        Some("Nova Hart")
    );
    assert_eq!(
        exact.query.get("album_name").map(String::as_str),
        Some("Glass Hours")
    );
    assert_eq!(exact.query.get("duration").map(String::as_str), Some("200"));

    let ovh = service.fetch(&track, Some("lyrics-ovh"));
    assert_eq!(ovh.kind, "plain");
    assert_eq!(ovh.lines.len(), 3);
    assert_eq!(ovh.provider.as_deref(), Some("lyrics-ovh"));

    let netease = service.fetch(&track, Some("netease"));
    assert_eq!(netease.kind, "word");
    assert_eq!(netease.lines[0].text, "Hello world");
    assert_eq!(netease.lines[0].words.as_ref().unwrap().len(), 2);

    let apple = service.fetch(&track, Some("apple-music"));
    assert_eq!(apple.kind, "word");
    assert_eq!(apple.lines.len(), 2);
    assert_eq!(apple.lines[0].words.as_ref().unwrap().len(), 2);

    server.clear_requests();
    let auto = service.fetch(&track, None);
    assert_eq!(auto.kind, "word");
    assert_eq!(auto.provider.as_deref(), Some("netease"));
    let available = auto.available_providers.unwrap();
    assert!(available.iter().any(|p| p.id == "lrclib"));
    assert!(available.iter().any(|p| p.id == "apple-music"));
    assert!(available.iter().any(|p| p.id == "netease"));
}

#[test]
fn lyrics_provider_error_returns_error_lyrics() {
    let server = TestServer::start(|_| Response::text(500, "server error"));
    let service = LyricsService::new(test_config(&server.base_url()));
    let result = service.fetch(&sample_track(), Some("lrclib"));
    assert_eq!(result.kind, "error");
    assert!(result.message.is_some());
}

#[test]
fn library_result_reports_errors_instead_of_empty_library() {
    let store = Arc::new(MemorySecretStore::default());
    let backend = backend_with_store(store, "http://127.0.0.1:1");
    let err = backend.library_result().unwrap_err();
    assert!(err.contains("not configured"), "got: {err}");
}

#[test]
fn non_blocking_login_reports_config_error() {
    let store = Arc::new(MemorySecretStore::default());
    let mut cfg = test_config("http://127.0.0.1:1");
    cfg.redirect_uri = "https://example.com/callback".into();
    let mut backend = RealBackend::with_config(cfg, Some(store));
    assert_eq!(backend.login_poll(), LoginPoll::Idle);
    backend.login_start().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        match backend.login_poll() {
            LoginPoll::Pending => {
                assert!(std::time::Instant::now() < deadline, "login poll timed out");
                std::thread::sleep(Duration::from_millis(10));
            }
            LoginPoll::Failed(message) => {
                assert!(
                    message.contains("redirect URI"),
                    "unexpected login error: {message}"
                );
                break;
            }
            other => panic!("unexpected login poll result: {other:?}"),
        }
    }
    assert_eq!(backend.login_poll(), LoginPoll::Idle);
}

#[test]
fn non_blocking_login_can_be_cancelled() {
    let store = Arc::new(MemorySecretStore::default());
    let mut cfg = test_config("http://127.0.0.1:1");
    cfg.redirect_uri = "http://127.0.0.1:0/callback".into();
    let mut backend = RealBackend::with_config(cfg, Some(store));
    backend.login_start().unwrap();
    assert_eq!(backend.login_poll(), LoginPoll::Pending);
    backend.login_cancel().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        match backend.login_poll() {
            LoginPoll::Pending => {
                assert!(
                    std::time::Instant::now() < deadline,
                    "cancelled login did not finish"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            LoginPoll::Cancelled => break,
            other => panic!("unexpected login poll result: {other:?}"),
        }
    }
    assert!(!backend.auth_status().authenticated);
}

#[test]
fn artist_missing_top_tracks_falls_back_to_album_tracks() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/artists/ar1") => Response::json(
            200,
            json!({
                "id": "ar1", "uri": "spotify:artist:ar1", "name": "Nova Hart",
                "images": [{ "url": "https://img/artist" }],
                "followers": { "total": 10 }
            }),
        ),
        ("GET", "/v1/artists/ar1/albums") => Response::json(
            200,
            json!({
                "items": [{
                    "id": "al1", "uri": "spotify:album:al1", "name": "Glass Hours",
                    "album_type": "album", "release_date": "2024-05-01",
                    "total_tracks": 1, "artists": [],
                    "images": [{ "url": "https://img/al1" }]
                }]
            }),
        ),
        ("GET", "/v1/albums/al1") => Response::json(
            200,
            json!({
                "id": "al1", "uri": "spotify:album:al1", "name": "Glass Hours",
                "album_type": "album", "release_date": "2024-05-01",
                "total_tracks": 1, "artists": [],
                "images": [{ "url": "https://img/al1" }],
                "tracks": { "items": [track_json("t1", "Neon Weather")] }
            }),
        ),
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let details = backend.get_artist("ar1").unwrap();
    assert_eq!(details.artist.name, "Nova Hart");
    assert_eq!(details.popular_tracks.len(), 1);
    assert_eq!(details.popular_tracks[0].name, "Neon Weather");
}

#[test]
fn search_limit_is_clamped_to_ten() {
    let server = TestServer::start(|_| Response::json(200, json!({"tracks": {"items": []}})));
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    backend.search_page("neon", "songs", 0, 50).unwrap();
    let req = server.requests().remove(0);
    assert_eq!(req.query.get("limit").map(String::as_str), Some("10"));
}

#[test]
fn legacy_token_migrates_to_streaming_and_web_api_requires_login() {
    let server = TestServer::start(|_| {
        Response::json(200, json!({"id": "me1", "display_name": "Should Not Call"}))
    });
    let store = Arc::new(MemorySecretStore::default());
    let legacy = Token {
        access_token: "legacy-access".into(),
        token_type: "Bearer".into(),
        refresh_token: Some("legacy-refresh".into()),
        scope: Some("streaming".into()),
        expires_at: spline_core::spotify::auth::unix_now() + 3600,
        client_id: None,
        redirect_uri: None,
    };
    store
        .set(TOKEN_STORE_KEY, &serde_json::to_string(&legacy).unwrap())
        .unwrap();
    let cfg = test_config(&server.base_url());
    let auth = Arc::new(AuthManager::new(
        cfg.clone(),
        Arc::clone(&store) as Arc<dyn SecretStore>,
    ));
    assert!(!auth.has_web_token());
    assert!(auth.has_streaming_token());
    assert_eq!(auth.streaming_access_token().unwrap(), "legacy-access");
    let err = auth.access_token().unwrap_err();
    assert!(err.to_string().contains("not configured"), "{err}");
    assert!(auth
        .events()
        .iter()
        .any(|e| e.kind == "auth_error" && e.message.contains("Sign in again")));

    let stored: Token =
        serde_json::from_str(&store.get(TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    assert_eq!(stored.access_token, "legacy-access");
    assert_eq!(stored.client_id.as_deref(), Some(STREAMING_CLIENT_ID));
    assert_eq!(stored.redirect_uri.as_deref(), Some(STREAMING_REDIRECT_URI));
    assert!(store.get(WEB_TOKEN_STORE_KEY).unwrap().is_none());

    let api = ApiClient::new(cfg.clone(), Arc::clone(&auth));
    let err = api.get("/me", &[]).unwrap_err();
    assert!(matches!(err, SpotifyError::NotConfigured(_)), "{err:?}");
    assert_eq!(
        server.requests().len(),
        0,
        "API must not use the legacy token"
    );

    let backend = RealBackend::with_config(cfg, Some(Arc::clone(&store) as Arc<dyn SecretStore>));
    assert!(!backend.auth_status().authenticated);
    let err = backend.profile().unwrap_err();
    assert!(err.contains("not configured"), "{err}");
    assert_eq!(server.requests().len(), 0);
}

#[test]
fn blocked_web_token_is_rejected_and_migrated_to_streaming() {
    let server = TestServer::start(|_| {
        Response::json(200, json!({"id": "me1", "display_name": "Should Not Call"}))
    });
    let store = Arc::new(MemorySecretStore::default());
    let blocked = with_identity(
        valid_token("blocked-access", Some("blocked-refresh")),
        BLOCKED_WEB_CLIENT_ID,
        WEB_API_REDIRECT_URI,
    );
    store
        .set(
            WEB_TOKEN_STORE_KEY,
            &serde_json::to_string(&blocked).unwrap(),
        )
        .unwrap();
    let cfg = test_config(&server.base_url());
    let auth = Arc::new(AuthManager::new(
        cfg.clone(),
        Arc::clone(&store) as Arc<dyn SecretStore>,
    ));
    assert!(!auth.has_web_token());
    assert!(auth.has_streaming_token());
    assert!(store.get(WEB_TOKEN_STORE_KEY).unwrap().is_none());
    let stored: Token =
        serde_json::from_str(&store.get(TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    assert_eq!(stored.access_token, "blocked-access");
    assert_eq!(stored.client_id.as_deref(), Some(STREAMING_CLIENT_ID));
    assert!(auth
        .events()
        .iter()
        .any(|e| e.kind == "auth_error" && e.message.contains("Sign in")));
    let api = ApiClient::new(cfg, auth);
    assert!(matches!(
        api.get("/me", &[]).unwrap_err(),
        SpotifyError::NotConfigured(_)
    ));
    assert_eq!(server.requests().len(), 0);
}

#[test]
fn separate_web_and_streaming_tokens_use_own_client_ids_and_redirects() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/token") => {
            let form = form_pairs(&req.body);
            match form.get("grant_type").map(String::as_str) {
                Some("authorization_code") => match form.get("client_id").map(String::as_str) {
                    Some(WEB_API_CLIENT_ID) => Response::json(
                        200,
                        json!({
                            "access_token": "web-access",
                            "token_type": "Bearer",
                            "expires_in": 3600,
                            "refresh_token": "web-refresh"
                        }),
                    ),
                    Some(STREAMING_CLIENT_ID) => Response::json(
                        200,
                        json!({
                            "access_token": "stream-access",
                            "token_type": "Bearer",
                            "expires_in": 3600,
                            "refresh_token": "stream-refresh"
                        }),
                    ),
                    _ => Response::json(400, json!({"error": "invalid_client"})),
                },
                Some("refresh_token") => match form.get("refresh_token").map(String::as_str) {
                    Some("web-refresh") => Response::json(
                        200,
                        json!({
                            "access_token": "web-refreshed",
                            "token_type": "Bearer",
                            "expires_in": 3600
                        }),
                    ),
                    Some("stream-refresh") => Response::json(
                        200,
                        json!({
                            "access_token": "stream-refreshed",
                            "token_type": "Bearer",
                            "expires_in": 3600
                        }),
                    ),
                    _ => Response::json(400, json!({"error": "invalid_grant"})),
                },
                _ => Response::json(400, json!({"error": "unsupported_grant_type"})),
            }
        }
        ("GET", "/v1/me") => {
            if req.header("authorization") == Some("Bearer web-access") {
                Response::json(200, json!({"id": "me1", "display_name": "Web User"}))
            } else {
                Response::json(
                    401,
                    json!({"error": {"status": 401, "message": "bad token"}}),
                )
            }
        }
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let cfg = test_config(&server.base_url());
    let store = Arc::new(MemorySecretStore::default());
    let auth = Arc::new(AuthManager::new(cfg.clone(), store.clone()));

    let stream_token = auth
        .login_streaming_with_code("stream-code", "stream-ver")
        .unwrap();
    assert_eq!(stream_token.access_token, "stream-access");
    assert_eq!(stream_token.client_id.as_deref(), Some(STREAMING_CLIENT_ID));
    assert_eq!(
        stream_token.redirect_uri.as_deref(),
        Some(STREAMING_REDIRECT_URI)
    );
    assert!(!auth.has_web_token());
    assert!(auth.has_streaming_token());

    let web_token = auth.login_with_code("web-code", "web-ver").unwrap();
    assert_eq!(web_token.access_token, "web-access");
    assert_eq!(web_token.client_id.as_deref(), Some(WEB_API_CLIENT_ID));
    assert_eq!(
        web_token.redirect_uri.as_deref(),
        Some(WEB_API_REDIRECT_URI)
    );
    assert!(auth.has_web_token());

    let stored_web: Token =
        serde_json::from_str(&store.get(WEB_TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    let stored_stream: Token =
        serde_json::from_str(&store.get(TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    assert_eq!(stored_web.access_token, "web-access");
    assert_eq!(stored_web.client_id.as_deref(), Some(WEB_API_CLIENT_ID));
    assert_eq!(
        stored_web.redirect_uri.as_deref(),
        Some(WEB_API_REDIRECT_URI)
    );
    assert_eq!(stored_stream.access_token, "stream-access");
    assert_eq!(
        stored_stream.client_id.as_deref(),
        Some(STREAMING_CLIENT_ID)
    );
    assert_eq!(
        stored_stream.redirect_uri.as_deref(),
        Some(STREAMING_REDIRECT_URI)
    );

    let token_requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.path == "/api/token")
        .collect();
    assert_eq!(token_requests.len(), 2);
    let stream_form = form_pairs(&token_requests[0].body);
    assert_eq!(
        stream_form.get("client_id").map(String::as_str),
        Some(STREAMING_CLIENT_ID)
    );
    assert_eq!(
        stream_form.get("redirect_uri").map(String::as_str),
        Some(STREAMING_REDIRECT_URI)
    );
    assert_eq!(
        stream_form.get("code").map(String::as_str),
        Some("stream-code")
    );
    assert_eq!(
        stream_form.get("code_verifier").map(String::as_str),
        Some("stream-ver")
    );
    let web_form = form_pairs(&token_requests[1].body);
    assert_eq!(
        web_form.get("client_id").map(String::as_str),
        Some(WEB_API_CLIENT_ID)
    );
    assert_eq!(
        web_form.get("redirect_uri").map(String::as_str),
        Some(WEB_API_REDIRECT_URI)
    );
    assert_eq!(web_form.get("code").map(String::as_str), Some("web-code"));
    assert_eq!(
        web_form.get("code_verifier").map(String::as_str),
        Some("web-ver")
    );

    let api = ApiClient::new(cfg.clone(), Arc::clone(&auth));
    let me = api.get("/me", &[]).unwrap();
    assert_eq!(me["display_name"], "Web User");

    let expired_web = Token {
        access_token: "old-web".into(),
        token_type: "Bearer".into(),
        refresh_token: Some("web-refresh".into()),
        scope: None,
        expires_at: 0,
        client_id: Some(WEB_API_CLIENT_ID.into()),
        redirect_uri: Some(WEB_API_REDIRECT_URI.into()),
    };
    let expired_stream = Token {
        access_token: "old-stream".into(),
        token_type: "Bearer".into(),
        refresh_token: Some("stream-refresh".into()),
        scope: None,
        expires_at: 0,
        client_id: Some(STREAMING_CLIENT_ID.into()),
        redirect_uri: Some(STREAMING_REDIRECT_URI.into()),
    };
    store
        .set(
            WEB_TOKEN_STORE_KEY,
            &serde_json::to_string(&expired_web).unwrap(),
        )
        .unwrap();
    store
        .set(
            TOKEN_STORE_KEY,
            &serde_json::to_string(&expired_stream).unwrap(),
        )
        .unwrap();
    let refreshed = Arc::new(AuthManager::new(cfg, store.clone()).with_clock(|| 1_000));
    assert_eq!(refreshed.access_token().unwrap(), "web-refreshed");
    assert_eq!(
        refreshed.streaming_access_token().unwrap(),
        "stream-refreshed"
    );
    let stored_web: Token =
        serde_json::from_str(&store.get(WEB_TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    let stored_stream: Token =
        serde_json::from_str(&store.get(TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    assert_eq!(stored_web.access_token, "web-refreshed");
    assert_eq!(stored_web.client_id.as_deref(), Some(WEB_API_CLIENT_ID));
    assert_eq!(stored_web.refresh_token.as_deref(), Some("web-refresh"));
    assert_eq!(stored_stream.access_token, "stream-refreshed");
    assert_eq!(
        stored_stream.client_id.as_deref(),
        Some(STREAMING_CLIENT_ID)
    );
    assert_eq!(
        stored_stream.refresh_token.as_deref(),
        Some("stream-refresh")
    );
    let refreshes: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.path == "/api/token" && r.body.contains("grant_type=refresh_token"))
        .collect();
    assert_eq!(refreshes.len(), 2);
    let web_refresh = form_pairs(&refreshes[0].body);
    assert_eq!(
        web_refresh.get("client_id").map(String::as_str),
        Some(WEB_API_CLIENT_ID)
    );
    assert_eq!(
        web_refresh.get("refresh_token").map(String::as_str),
        Some("web-refresh")
    );
    let stream_refresh = form_pairs(&refreshes[1].body);
    assert_eq!(
        stream_refresh.get("client_id").map(String::as_str),
        Some(STREAMING_CLIENT_ID)
    );
    assert_eq!(
        stream_refresh.get("refresh_token").map(String::as_str),
        Some("stream-refresh")
    );
}

#[test]
fn combined_login_runs_streaming_then_web_against_mock_oauth_server() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/token") => {
            let form = form_pairs(&req.body);
            match form.get("client_id").map(String::as_str) {
                Some(WEB_API_CLIENT_ID) => Response::json(
                    200,
                    json!({
                        "access_token": "web-access",
                        "token_type": "Bearer",
                        "expires_in": 3600,
                        "refresh_token": "web-refresh"
                    }),
                ),
                Some(STREAMING_CLIENT_ID) => Response::json(
                    200,
                    json!({
                        "access_token": "stream-access",
                        "token_type": "Bearer",
                        "expires_in": 3600,
                        "refresh_token": "stream-refresh"
                    }),
                ),
                _ => Response::json(400, json!({"error": "invalid_client"})),
            }
        }
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let _port_guard = OAUTH_PORT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let base = server.base_url();
    let (port, auth, store, token) = 'attempts: {
        for attempt in 1..=20 {
            server.clear_requests();
            let port = free_loopback_port();
            let mut cfg = test_config(&base);
            cfg.enable_streaming = true;
            cfg.redirect_uri = format!("http://127.0.0.1:{port}/ncspot_login");
            cfg.streaming_redirect_uri = format!("http://127.0.0.1:{port}/login");
            let store = Arc::new(MemorySecretStore::default());
            let auth = Arc::new(AuthManager::new(cfg, store.clone()));
            let cancel = Arc::new(AtomicBool::new(false));
            let auth_thread = Arc::clone(&auth);
            let cancel_thread = Arc::clone(&cancel);
            let handle = std::thread::spawn(move || {
                auth_thread.login_interactive_cancellable(cancel_thread)
            });
            let state = match wait_for_pending_kind(
                &auth,
                TokenKind::Streaming,
                &handle,
                Duration::from_secs(10),
            ) {
                PendingWait::Ready(state) => state,
                PendingWait::Finished => {
                    let outcome = handle.join().unwrap();
                    if outcome.as_ref().err().is_some_and(is_callback_bind_error) && attempt < 20 {
                        continue;
                    }
                    panic!("streaming login ended before callback: {outcome:?}");
                }
                PendingWait::TimedOut => {
                    cancel.store(true, Ordering::SeqCst);
                    let outcome = handle.join().unwrap();
                    panic!("pending Streaming login did not appear: {outcome:?}");
                }
            };
            send_oauth_callback(port, "/login", &state, "stream-code");
            let state = match wait_for_pending_kind(
                &auth,
                TokenKind::WebApi,
                &handle,
                Duration::from_secs(10),
            ) {
                PendingWait::Ready(state) => state,
                PendingWait::Finished => {
                    let outcome = handle.join().unwrap();
                    if outcome.as_ref().err().is_some_and(is_callback_bind_error) && attempt < 20 {
                        continue;
                    }
                    panic!("web login ended before callback: {outcome:?}");
                }
                PendingWait::TimedOut => {
                    cancel.store(true, Ordering::SeqCst);
                    let outcome = handle.join().unwrap();
                    panic!("pending WebApi login did not appear: {outcome:?}");
                }
            };
            send_oauth_callback(port, "/ncspot_login", &state, "web-code");
            let token = handle.join().unwrap().unwrap();
            break 'attempts (port, auth, store, token);
        }
        panic!("combined login did not bind a callback port after retries");
    };
    assert_eq!(token.access_token, "web-access");
    assert_eq!(token.client_id.as_deref(), Some(WEB_API_CLIENT_ID));
    assert!(auth.has_web_token());
    assert!(auth.has_streaming_token());
    assert!(auth.pending_login_state().is_none());
    let stored_web: Token =
        serde_json::from_str(&store.get(WEB_TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    let stored_stream: Token =
        serde_json::from_str(&store.get(TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    assert_eq!(stored_web.access_token, "web-access");
    assert_eq!(stored_stream.access_token, "stream-access");
    let token_requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.path == "/api/token")
        .collect();
    assert_eq!(token_requests.len(), 2);
    let stream_form = form_pairs(&token_requests[0].body);
    assert_eq!(
        stream_form.get("client_id").map(String::as_str),
        Some(STREAMING_CLIENT_ID)
    );
    let expected_stream_redirect = format!("http://127.0.0.1:{port}/login");
    assert_eq!(
        stream_form.get("redirect_uri").map(String::as_str),
        Some(expected_stream_redirect.as_str())
    );
    assert_eq!(
        stream_form.get("code").map(String::as_str),
        Some("stream-code")
    );
    let web_form = form_pairs(&token_requests[1].body);
    assert_eq!(
        web_form.get("client_id").map(String::as_str),
        Some(WEB_API_CLIENT_ID)
    );
    let expected_web_redirect = format!("http://127.0.0.1:{port}/ncspot_login");
    assert_eq!(
        web_form.get("redirect_uri").map(String::as_str),
        Some(expected_web_redirect.as_str())
    );
    assert_eq!(web_form.get("code").map(String::as_str), Some("web-code"));
    assert_eq!(
        auth.events()
            .iter()
            .filter(|event| event.kind == "login")
            .count(),
        1,
        "the gate receives one login event after both flows finish"
    );
}

#[test]
fn upgrade_with_legacy_token_runs_only_web_login() {
    let server = TestServer::start(|req| match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/api/token") => {
            let form = form_pairs(&req.body);
            if form.get("client_id").map(String::as_str) == Some(WEB_API_CLIENT_ID) {
                Response::json(
                    200,
                    json!({
                        "access_token": "web-access",
                        "token_type": "Bearer",
                        "expires_in": 3600,
                        "refresh_token": "web-refresh"
                    }),
                )
            } else {
                Response::json(400, json!({"error": "unexpected_client"}))
            }
        }
        _ => Response::json(404, json!({"error": "not_found"})),
    });
    let _port_guard = OAUTH_PORT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let base = server.base_url();
    let legacy = Token {
        access_token: "legacy-access".into(),
        token_type: "Bearer".into(),
        refresh_token: Some("legacy-refresh".into()),
        scope: Some("streaming".into()),
        expires_at: spline_core::spotify::auth::unix_now() + 3600,
        client_id: None,
        redirect_uri: None,
    };
    let (port, _auth, store, token) = 'attempts: {
        for attempt in 1..=20 {
            server.clear_requests();
            let port = free_loopback_port();
            let mut cfg = test_config(&base);
            cfg.enable_streaming = true;
            cfg.redirect_uri = format!("http://127.0.0.1:{port}/ncspot_login");
            cfg.streaming_redirect_uri = format!("http://127.0.0.1:{port}/login");
            let store = Arc::new(MemorySecretStore::default());
            store
                .set(TOKEN_STORE_KEY, &serde_json::to_string(&legacy).unwrap())
                .unwrap();
            let auth = Arc::new(AuthManager::new(cfg, store.clone()));
            assert!(auth.has_streaming_token());
            assert!(!auth.has_web_token());
            let cancel = Arc::new(AtomicBool::new(false));
            let auth_thread = Arc::clone(&auth);
            let cancel_thread = Arc::clone(&cancel);
            let handle = std::thread::spawn(move || {
                auth_thread.login_interactive_cancellable(cancel_thread)
            });
            let state = match wait_for_pending_kind(
                &auth,
                TokenKind::WebApi,
                &handle,
                Duration::from_secs(10),
            ) {
                PendingWait::Ready(state) => state,
                PendingWait::Finished => {
                    let outcome = handle.join().unwrap();
                    if outcome.as_ref().err().is_some_and(is_callback_bind_error) && attempt < 20 {
                        continue;
                    }
                    panic!("web login ended before callback: {outcome:?}");
                }
                PendingWait::TimedOut => {
                    cancel.store(true, Ordering::SeqCst);
                    let outcome = handle.join().unwrap();
                    panic!("pending WebApi login did not appear: {outcome:?}");
                }
            };
            send_oauth_callback(port, "/ncspot_login", &state, "web-code");
            let token = handle.join().unwrap().unwrap();
            break 'attempts (port, auth, store, token);
        }
        panic!("upgrade login did not bind a callback port after retries");
    };
    assert_eq!(token.access_token, "web-access");
    let token_requests: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|r| r.path == "/api/token")
        .collect();
    assert_eq!(token_requests.len(), 1, "streaming flow must be skipped");
    let form = form_pairs(&token_requests[0].body);
    assert_eq!(
        form.get("client_id").map(String::as_str),
        Some(WEB_API_CLIENT_ID)
    );
    let expected_web_redirect = format!("http://127.0.0.1:{port}/ncspot_login");
    assert_eq!(
        form.get("redirect_uri").map(String::as_str),
        Some(expected_web_redirect.as_str())
    );
    let stored_stream: Token =
        serde_json::from_str(&store.get(TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    assert_eq!(stored_stream.access_token, "legacy-access");
    assert_eq!(
        stored_stream.client_id.as_deref(),
        Some(STREAMING_CLIENT_ID)
    );
    let stored_web: Token =
        serde_json::from_str(&store.get(WEB_TOKEN_STORE_KEY).unwrap().unwrap()).unwrap();
    assert_eq!(stored_web.access_token, "web-access");
}

#[test]
fn login_cancel_clears_pending_flow() {
    let mut cfg = test_config("http://127.0.0.1:1");
    cfg.enable_streaming = false;
    // Port 0 lets the OS pick a free port, so this test has no port race.
    cfg.redirect_uri = "http://127.0.0.1:0/ncspot_login".into();
    let auth = Arc::new(AuthManager::new(
        cfg,
        Arc::new(MemorySecretStore::default()),
    ));
    let cancel = Arc::new(AtomicBool::new(false));
    let auth_thread = Arc::clone(&auth);
    let cancel_thread = Arc::clone(&cancel);
    let handle =
        std::thread::spawn(move || auth_thread.login_web_interactive_cancellable(cancel_thread));
    match wait_for_pending_kind(&auth, TokenKind::WebApi, &handle, Duration::from_secs(10)) {
        PendingWait::Ready(_) => {}
        PendingWait::Finished => {
            let outcome = handle.join().unwrap();
            panic!("login ended before pending state: {outcome:?}");
        }
        PendingWait::TimedOut => {
            cancel.store(true, Ordering::SeqCst);
            let outcome = handle.join().unwrap();
            panic!("pending WebApi login did not appear: {outcome:?}");
        }
    }
    assert!(auth.pending_login_state().is_some());
    cancel.store(true, Ordering::SeqCst);
    let result = handle.join().unwrap();
    let err = result.unwrap_err();
    assert!(err.to_string().contains("cancelled"), "{err}");
    assert!(auth.pending_login_state().is_none());
    assert!(!auth.has_web_token());
    assert!(!auth.has_streaming_token());
}

#[test]
fn blocked_web_client_id_login_fails_before_any_flow() {
    let mut cfg = test_config("http://127.0.0.1:1");
    cfg.enable_streaming = true;
    cfg.client_id = BLOCKED_WEB_CLIENT_ID.into();
    let auth = AuthManager::new(cfg, Arc::new(MemorySecretStore::default()));
    let err = auth
        .login_interactive_cancellable(Arc::new(AtomicBool::new(false)))
        .unwrap_err();
    assert!(err.to_string().contains("blocked"), "{err}");
    assert!(auth.pending_login_state().is_none());
}

#[test]
fn authorize_urls_use_expected_clients_and_redirects() {
    let cfg = test_config("http://127.0.0.1:1");
    let web = authorize_url_for(&cfg, TokenKind::WebApi, "c", "s");
    let web_url = reqwest::Url::parse(&web).unwrap();
    let web_pairs: BTreeMap<_, _> = web_url.query_pairs().into_owned().collect();
    assert_eq!(
        web_pairs.get("client_id").map(String::as_str),
        Some(WEB_API_CLIENT_ID)
    );
    assert_eq!(
        web_pairs.get("redirect_uri").map(String::as_str),
        Some(cfg.redirect_uri.as_str())
    );
    assert!(web_pairs.get("scope").unwrap().contains("streaming"));
    assert!(!web_pairs
        .get("scope")
        .unwrap()
        .contains("user-personalized"));
    let stream = authorize_url_for(&cfg, TokenKind::Streaming, "c", "s");
    let stream_url = reqwest::Url::parse(&stream).unwrap();
    let stream_pairs: BTreeMap<_, _> = stream_url.query_pairs().into_owned().collect();
    assert_eq!(
        stream_pairs.get("client_id").map(String::as_str),
        Some(STREAMING_CLIENT_ID)
    );
    assert_eq!(
        stream_pairs.get("redirect_uri").map(String::as_str),
        Some(cfg.streaming_redirect_uri.as_str())
    );
    assert!(stream_pairs
        .get("scope")
        .unwrap()
        .contains("user-personalized"));
}

#[test]
fn null_sequence_fields_parse_in_library_playlists_and_search() {
    let null_track = json!({
        "id": "t1",
        "uri": "spotify:track:t1",
        "name": "Null Track",
        "artists": null,
        "album": {
            "id": "al1",
            "uri": "spotify:album:al1",
            "name": "Album",
            "artists": null,
            "images": null,
            "tracks": { "items": null, "total": null, "next": null }
        },
        "duration_ms": 1234,
        "explicit": false,
        "is_local": false,
        "is_playable": true,
        "popularity": null,
        "disc_number": null
    });
    let server = TestServer::start(move |req| match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/me") => Response::json(200, json!({ "id": "me1", "display_name": "Alex" })),
        ("GET", "/v1/me/tracks") => Response::json(
            200,
            paging(
                vec![json!({ "added_at": null, "track": null_track.clone() })],
                None,
                1,
            ),
        ),
        ("GET", "/v1/me/playlists") => Response::json(
            200,
            paging(
                vec![
                    json!({
                        "id": "p1", "uri": "spotify:playlist:p1", "name": "Nulls",
                        "owner": null, "description": null, "images": null,
                        "tracks": null, "items": null, "public": null,
                        "collaborative": false
                    }),
                    json!({
                        "id": "bad", "name": { "unexpected": true }, "images": null
                    }),
                ],
                None,
                2,
            ),
        ),
        ("GET", "/v1/playlists/p1") => Response::json(
            200,
            json!({
                "id": "p1", "uri": "spotify:playlist:p1", "name": "Nulls",
                "owner": null, "images": null, "tracks": null,
                "items": {
                    "items": [
                        { "track": null },
                        { "track": {
                            "id": "t2", "uri": "spotify:track:t2", "name": "In Playlist",
                            "artists": null, "album": null, "duration_ms": 900
                        } }
                    ],
                    "total": 2
                }
            }),
        ),
        ("GET", "/v1/me/albums") => Response::json(
            200,
            paging(
                vec![json!({
                    "added_at": null,
                    "album": {
                        "id": "al1", "name": "Album", "artists": null, "images": null,
                        "release_date": "2024", "album_type": null, "total_tracks": null,
                        "tracks": { "items": null, "total": null }
                    }
                })],
                None,
                1,
            ),
        ),
        ("GET", "/v1/me/following") => Response::json(
            200,
            json!({
                "artists": {
                    "items": [{
                        "id": "ar1", "name": "Artist", "images": null, "genres": null,
                        "followers": null
                    }],
                    "next": null,
                    "total": 1
                }
            }),
        ),
        ("GET", "/v1/search") => Response::json(
            200,
            json!({
                "tracks": { "items": [null_track] },
                "artists": { "items": [{ "id": "ar1", "name": "Artist", "images": null, "genres": null }] },
                "albums": { "items": [{ "id": "al1", "name": "Album", "images": null, "artists": null, "tracks": null }] },
                "playlists": { "items": [{ "id": "p1", "name": "Nulls", "images": null, "tracks": null, "items": null }] },
                "shows": { "items": [{ "id": "sh1", "name": "Show", "images": null, "languages": null }] },
                "episodes": { "items": [{ "id": "ep1", "name": "Episode", "images": null }] },
                "audiobooks": { "items": [{ "id": "ab1", "name": "Book", "authors": null, "narrators": null, "languages": null, "images": null }] }
            }),
        ),
        _ => Response::json(404, json!({ "error": "not_found" })),
    });
    let backend = backend_with_token(&server.base_url(), &valid_token("tok", None));
    let lib = backend
        .library_result()
        .expect("null fields and one bad playlist must not fail the library");
    assert_eq!(lib.liked.track_count, 1);
    assert_eq!(lib.playlists.len(), 1, "the unreadable playlist is skipped");
    assert_eq!(lib.playlists[0].id, "p1");
    assert_eq!(lib.playlists[0].cover, "");
    assert_eq!(lib.albums.len(), 1);
    assert_eq!(lib.albums[0].cover, "");
    assert_eq!(lib.artists.len(), 1);

    let details = backend.playlist_get("p1").unwrap();
    assert_eq!(details.track_list.len(), 1);
    assert_eq!(details.track_list[0].id, "t2");

    let all = backend.search("nulls", "all").unwrap();
    assert_eq!(all.items.len(), 7);
    assert_eq!(all.items[0].kind, "track");
    assert_eq!(all.items[0].track.as_ref().unwrap().artists, Vec::new());
}
