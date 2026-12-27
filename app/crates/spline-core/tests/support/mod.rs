//! Small local HTTP server for Spotify backend tests. No external network.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::Value;
use spline_core::backend::real::RealBackend;
use spline_core::spotify::auth::{unix_now, Token, TOKEN_STORE_KEY, WEB_TOKEN_STORE_KEY};
use spline_core::spotify::config::{
    SpotifyConfig, STREAMING_CLIENT_ID, STREAMING_REDIRECT_URI, WEB_API_CLIENT_ID,
    WEB_API_REDIRECT_URI,
};
use spline_core::spotify::internal::{InternalClient, InternalEndpoints};
use spline_core::storage::{MemorySecretStore, SecretStore};

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: String,
}

impl Request {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(&name.to_lowercase()).map(String::as_str)
    }
}

#[derive(Clone, Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn json(status: u16, value: Value) -> Self {
        Self {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: value.to_string(),
        }
    }

    pub fn empty(status: u16) -> Self {
        Self {
            status,
            headers: vec![],
            body: String::new(),
        }
    }

    pub fn text(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec![("content-type".into(), "text/plain".into())],
            body: body.to_string(),
        }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

pub struct TestServer {
    addr: SocketAddr,
    requests: Arc<Mutex<Vec<Request>>>,
    stop: Arc<AtomicBool>,
    connections: Arc<Mutex<Vec<JoinHandle<()>>>>,
    handle: Option<JoinHandle<()>>,
}

impl TestServer {
    pub fn start<F>(handler: F) -> Self
    where
        F: Fn(&Request) -> Response + Send + Sync + 'static,
    {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind test server");
        let addr = listener.local_addr().expect("local addr");
        listener.set_nonblocking(true).expect("nonblocking");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let requests_worker = Arc::clone(&requests);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop);
        let connections = Arc::new(Mutex::new(Vec::new()));
        let connections_worker = Arc::clone(&connections);
        let handler = Arc::new(handler);
        let handle = std::thread::spawn(move || {
            while !stop_worker.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let handler = Arc::clone(&handler);
                        let requests = Arc::clone(&requests_worker);
                        let stop = Arc::clone(&stop_worker);
                        let spawned = std::thread::Builder::new()
                            .name("spline-test-http".into())
                            .spawn(move || {
                                handle_connection(stream, &handler, &requests, &stop);
                            });
                        if let Ok(thread) = spawned {
                            if let Ok(mut list) = connections_worker.lock() {
                                list.push(thread);
                            }
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            requests,
            stop,
            connections,
            handle: Some(handle),
        }
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    pub fn clear_requests(&self) {
        self.requests.lock().unwrap().clear();
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        let threads = {
            let mut list = self
                .connections
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            std::mem::take(&mut *list)
        };
        for thread in threads {
            let _ = thread.join();
        }
    }
}

fn is_timeout(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::Interrupted
    )
}

fn read_request(
    stream: &mut TcpStream,
    buffer: &mut Vec<u8>,
    stop: &AtomicBool,
) -> Option<(Request, bool)> {
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_bytes(buffer, b"\r\n\r\n") {
            break pos;
        }
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(err) if is_timeout(&err) => continue,
            Err(_) => return None,
        }
        if buffer.len() > 1_000_000 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let version = parts.next().unwrap_or("HTTP/1.1").to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_lowercase(), value.trim().to_string());
        }
    }
    let content_length: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let body_start = header_end + 4;
    let total_len = body_start + content_length;
    while buffer.len() < total_len {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(err) if is_timeout(&err) => continue,
            Err(_) => return None,
        }
        if buffer.len() > 2_000_000 {
            return None;
        }
    }
    let body = String::from_utf8_lossy(&buffer[body_start..total_len]).to_string();
    buffer.drain(..total_len);
    let connection = headers
        .get("connection")
        .map_or_default(|v| v.to_ascii_lowercase());
    let client_close = if version.eq_ignore_ascii_case("HTTP/1.0") {
        !connection.contains("keep-alive")
    } else {
        connection.contains("close")
    };
    let (path, query) = split_target(&target);
    let request = Request {
        method,
        target,
        path,
        query,
        headers,
        body,
    };
    Some((request, client_close))
}

fn handle_connection<F>(
    mut stream: TcpStream,
    handler: &Arc<F>,
    requests: &Arc<Mutex<Vec<Request>>>,
    stop: &AtomicBool,
) where
    F: Fn(&Request) -> Response + Send + Sync + 'static,
{
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let mut buffer: Vec<u8> = Vec::new();
    while let Some((request, client_close)) = read_request(&mut stream, &mut buffer, stop) {
        requests.lock().unwrap().push(request.clone());
        let response = handler(&request);
        let keep_alive = !client_close && !stop.load(Ordering::SeqCst);
        let reason = match response.status {
            200 => "OK",
            201 => "Created",
            204 => "No Content",
            400 => "Bad Request",
            401 => "Unauthorized",
            403 => "Forbidden",
            404 => "Not Found",
            429 => "Too Many Requests",
            500 => "Internal Server Error",
            _ => "Status",
        };
        let mut out = format!(
            "HTTP/1.1 {} {reason}\r\ncontent-length: {}\r\nconnection: {}\r\n",
            response.status,
            response.body.len(),
            if keep_alive { "keep-alive" } else { "close" }
        );
        for (name, value) in &response.headers {
            let _ = write!(out, "{name}: {value}\r\n");
        }
        out.push_str("\r\n");
        out.push_str(&response.body);
        if stream.write_all(out.as_bytes()).is_err() || stream.flush().is_err() {
            break;
        }
        if !keep_alive {
            let _ = stream.shutdown(std::net::Shutdown::Write);
            break;
        }
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn split_target(target: &str) -> (String, BTreeMap<String, String>) {
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    let mut map = BTreeMap::new();
    if let Ok(url) = reqwest::Url::parse(&format!("http://localhost{target}")) {
        for (k, v) in url.query_pairs() {
            map.insert(k.into_owned(), v.into_owned());
        }
    } else if !query.is_empty() {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                map.insert(percent_decode(k), percent_decode(v));
            }
        }
    }
    (path.to_string(), map)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(byte) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Test config with all base URLs pointing to the local server.
pub fn test_config(base: &str) -> SpotifyConfig {
    let mut cfg = SpotifyConfig::default().normalized();
    cfg.api_base = format!("{base}/v1");
    cfg.token_url = format!("{base}/api/token");
    cfg.authorize_url = format!("{base}/authorize");
    cfg.lrclib_base = format!("{base}/lrclib");
    cfg.lyrics_ovh_base = format!("{base}/ovh");
    cfg.netease_base = format!("{base}/netease");
    cfg.itunes_base = format!("{base}/itunes");
    cfg.lyrical_base = format!("{base}/lyrical");
    cfg.enable_streaming = false;
    // Keep existing Web API search tests on /v1/search; new tests enable this.
    cfg.prefer_internal_search = false;
    cfg
}

pub fn memory_store_with_token(token: &Token) -> Arc<MemorySecretStore> {
    let store = MemorySecretStore::default();
    let web = with_identity(token.clone(), WEB_API_CLIENT_ID, WEB_API_REDIRECT_URI);
    let streaming = with_identity(token.clone(), STREAMING_CLIENT_ID, STREAMING_REDIRECT_URI);
    store
        .set(WEB_TOKEN_STORE_KEY, &serde_json::to_string(&web).unwrap())
        .unwrap();
    store
        .set(TOKEN_STORE_KEY, &serde_json::to_string(&streaming).unwrap())
        .unwrap();
    Arc::new(store)
}

pub fn with_identity(mut token: Token, client_id: &str, redirect_uri: &str) -> Token {
    token.client_id = Some(client_id.to_string());
    token.redirect_uri = Some(redirect_uri.to_string());
    token
}

pub fn valid_token(access: &str, refresh: Option<&str>) -> Token {
    Token {
        access_token: access.to_string(),
        token_type: "Bearer".into(),
        refresh_token: refresh.map(str::to_string),
        scope: Some("streaming".into()),
        expires_at: unix_now() + 3600,
        client_id: None,
        redirect_uri: None,
    }
}

pub fn expired_token(access: &str, refresh: Option<&str>) -> Token {
    Token {
        access_token: access.to_string(),
        token_type: "Bearer".into(),
        refresh_token: refresh.map(str::to_string),
        scope: None,
        expires_at: unix_now().saturating_sub(30),
        client_id: None,
        redirect_uri: None,
    }
}

pub fn backend_with_token(base: &str, token: &Token) -> RealBackend {
    let store = memory_store_with_token(token);
    let typed: Arc<dyn SecretStore> = store;
    attach_local_internal(
        RealBackend::with_config(test_config(base), Some(Arc::clone(&typed))),
        base,
        typed,
    )
}

pub fn backend_with_store(store: Arc<MemorySecretStore>, base: &str) -> RealBackend {
    let typed: Arc<dyn SecretStore> = store;
    attach_local_internal(
        RealBackend::with_config(test_config(base), Some(Arc::clone(&typed))),
        base,
        typed,
    )
}

fn attach_local_internal(
    backend: RealBackend,
    base: &str,
    store: Arc<dyn SecretStore>,
) -> RealBackend {
    static NEXT_ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let cache_dir =
        std::env::temp_dir().join(format!("spline-test-internal-{}-{id}", std::process::id()));
    let endpoints = InternalEndpoints {
        open_base: base.to_string(),
        pathfinder_url: format!("{base}/pathfinder/v2/query"),
        spclient_base: base.to_string(),
        buddy_base: base.to_string(),
        clienttoken_url: format!("{base}/v1/clienttoken"),
        image_upload_url: format!("{base}/v4/playlist"),
        cache_dir: Some(cache_dir),
    };
    backend.with_internal(InternalClient::with_endpoints(endpoints, store))
}

/// Minimal normalized track JSON helper for responses.
pub fn track_json(id: &str, name: &str) -> Value {
    serde_json::json!({
        "id": id,
        "uri": format!("spotify:track:{id}"),
        "name": name,
        "duration_ms": 200_000,
        "explicit": false,
        "is_local": false,
        "is_playable": true,
        "popularity": 50,
        "artists": [{ "id": "artist-1", "uri": "spotify:artist:artist-1", "name": "Nova Hart" }],
        "album": {
            "id": "album-1",
            "uri": "spotify:album:album-1",
            "name": "Glass Hours",
            "album_type": "album",
            "release_date": "2024-05-12",
            "total_tracks": 2,
            "images": [{ "url": "https://img.example/album.jpg" }],
            "artists": [{ "id": "artist-1", "uri": "spotify:artist:artist-1", "name": "Nova Hart" }]
        }
    })
}

pub fn paging(items: Vec<Value>, next: Option<&str>, total: u32) -> Value {
    serde_json::json!({
        "items": items,
        "next": next,
        "total": total,
        "limit": 50,
        "offset": 0,
    })
}
