//! Spotify OAuth 2.0 Authorization Code with PKCE, loopback redirect,
//! token refresh, secure storage, and auth events.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::models::{AuthEvent, AuthStatus};
use crate::spotify::config::SpotifyConfig;
use crate::spotify::error::{SpotifyError, SpotifyResult};
use crate::spotify::http::{log_rate_limit, parse_retry_after, RateLimitGate};
use crate::storage::SecretStore;

/// Secret store key for the OAuth token JSON.
pub const TOKEN_STORE_KEY: &str = "spotify.oauth.token";
const EVENT_LIMIT: usize = 50;
const EXPIRY_SKEW_SECS: u64 = 60;
const HTTP_TIMEOUT_SECS: u64 = 15;

/// Stored OAuth token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub access_token: String,
    #[serde(default)]
    pub token_type: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    /// Unix seconds when the access token expires.
    pub expires_at: u64,
}

impl Token {
    #[must_use]
    pub fn is_expired(&self, now: u64) -> bool {
        now.saturating_add(EXPIRY_SKEW_SECS) >= self.expires_at
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    token_type: Option<String>,
    #[serde(default)]
    expires_in: u64,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Deserialize)]
struct TokenErrorResponse {
    error: Option<String>,
    error_description: Option<String>,
}

/// PKCE verifier and S256 challenge pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PkcePair {
    pub verifier: String,
    pub challenge: String,
}

/// Create a PKCE pair with a 32-byte random verifier.
#[must_use]
pub fn pkce_pair() -> PkcePair {
    let verifier = random_url_safe(32);
    PkcePair {
        challenge: s256_challenge(&verifier),
        verifier,
    }
}

/// Compute the S256 PKCE challenge for a verifier.
#[must_use]
pub fn s256_challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Encode random bytes as URL-safe base64 without padding.
#[must_use]
pub fn random_url_safe(len: usize) -> String {
    use rand::RngCore as _;
    let mut bytes = vec![0u8; len];
    rand::thread_rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Build the Spotify authorize URL for the PKCE flow.
#[must_use]
pub fn build_authorize_url(config: &SpotifyConfig, challenge: &str, state: &str) -> String {
    let scope = config.scopes.join(" ");
    let params = [
        ("response_type", "code"),
        ("client_id", config.client_id.as_str()),
        ("redirect_uri", config.redirect_uri.as_str()),
        ("scope", scope.as_str()),
        ("code_challenge_method", "S256"),
        ("code_challenge", challenge),
        ("state", state),
    ];
    match reqwest::Url::parse_with_params(&config.authorize_url, &params) {
        Ok(url) => url.to_string(),
        Err(_) => config.authorize_url.clone(),
    }
}

/// Extract `code`, `state`, or `error` from a redirect target or full URL.
#[must_use]
pub fn parse_callback_target(target: &str) -> CallbackParams {
    let url = reqwest::Url::parse(target)
        .or_else(|_| reqwest::Url::parse(&format!("http://localhost{target}")));
    let Ok(url) = url else {
        return CallbackParams::default();
    };
    let mut out = CallbackParams::default();
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" => out.code = Some(value.into_owned()),
            "state" => out.state = Some(value.into_owned()),
            "error" => out.error = Some(value.into_owned()),
            "error_description" => out.error_description = Some(value.into_owned()),
            _ => {}
        }
    }
    out
}

/// Query parameters from an OAuth loopback redirect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

#[derive(Clone, Debug)]
struct PendingLogin {
    verifier: String,
}

/// Holds OAuth state, token storage, and auth events. Safe to share between threads.
pub struct AuthManager {
    config: SpotifyConfig,
    store: Arc<dyn SecretStore>,
    http: reqwest::blocking::Client,
    token: Mutex<Option<Token>>,
    events: Mutex<Vec<AuthEvent>>,
    pending: Mutex<Option<PendingLogin>>,
    now: Box<dyn Fn() -> u64 + Send + Sync>,
    rate_limit: Mutex<RateLimitGate>,
}

impl AuthManager {
    /// Create a manager and load any stored token.
    #[must_use]
    pub fn new(config: SpotifyConfig, store: Arc<dyn SecretStore>) -> Self {
        let http = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
            .use_rustls_tls()
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new());
        let manager = Self {
            config,
            store,
            http,
            token: Mutex::new(None),
            events: Mutex::new(Vec::new()),
            pending: Mutex::new(None),
            now: Box::new(unix_now),
            rate_limit: Mutex::new(RateLimitGate::global()),
        };
        let loaded = manager.load_stored_token();
        if let Ok(mut guard) = manager.token.lock() {
            *guard = loaded;
        }
        manager
    }

    /// Replace the clock. Intended for tests.
    #[must_use]
    pub fn with_clock(mut self, now: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        self.now = Box::new(now);
        self
    }

    /// Replace the shared rate-limit gate.
    pub fn set_rate_limit_gate(&self, gate: RateLimitGate) {
        if let Ok(mut guard) = self.rate_limit.lock() {
            *guard = gate;
        }
    }

    fn rate_limit_gate(&self) -> RateLimitGate {
        self.rate_limit
            .lock()
            .map_or_else(|_| RateLimitGate::global(), |guard| guard.clone())
    }

    #[must_use]
    pub fn config(&self) -> &SpotifyConfig {
        &self.config
    }

    #[must_use]
    pub fn has_token(&self) -> bool {
        self.token.lock().is_ok_and(|t| t.is_some())
    }

    /// Current unix time from the configured clock.
    #[must_use]
    pub fn now(&self) -> u64 {
        (self.now)()
    }

    /// Stored token clone, if any.
    #[must_use]
    pub fn token(&self) -> Option<Token> {
        self.token.lock().ok().and_then(|t| t.clone())
    }

    /// Auth event log, oldest first.
    #[must_use]
    pub fn events(&self) -> Vec<AuthEvent> {
        self.events.lock().map_or_default(|e| e.clone())
    }

    fn push_event(&self, kind: &str, message: impl Into<String>) {
        if let Ok(mut events) = self.events.lock() {
            events.push(AuthEvent {
                kind: kind.into(),
                message: message.into(),
            });
            if events.len() > EVENT_LIMIT {
                let extra = events.len() - EVENT_LIMIT;
                events.drain(0..extra);
            }
        }
    }

    fn load_stored_token(&self) -> Option<Token> {
        let raw = self.store.get(TOKEN_STORE_KEY).ok().flatten()?;
        match serde_json::from_str::<Token>(&raw) {
            Ok(token) => Some(token),
            Err(err) => {
                self.push_event("auth_error", format!("stored token is invalid: {err}"));
                None
            }
        }
    }

    fn store_token(&self, token: Token) -> SpotifyResult<()> {
        let raw = serde_json::to_string(&token)
            .map_err(|e| SpotifyError::Parse(format!("serialize token: {e}")))?;
        self.store
            .set(TOKEN_STORE_KEY, &raw)
            .map_err(|e| SpotifyError::Auth(format!("save token: {e}")))?;
        *self
            .token
            .lock()
            .map_err(|_| SpotifyError::Auth("token lock poisoned".into()))? = Some(token);
        Ok(())
    }

    fn clear_token(&self) -> SpotifyResult<()> {
        *self
            .token
            .lock()
            .map_err(|_| SpotifyError::Auth("token lock poisoned".into()))? = None;
        self.store
            .delete(TOKEN_STORE_KEY)
            .map_err(|e| SpotifyError::Auth(format!("delete token: {e}")))?;
        Ok(())
    }

    fn emit_event(&self, kind: &str, message: String) {
        self.push_event(kind, message);
    }

    /// Return a valid access token. Refresh it first if it is expired.
    pub fn access_token(&self) -> SpotifyResult<String> {
        let token = self
            .token
            .lock()
            .map_err(|_| SpotifyError::Auth("token lock poisoned".into()))?
            .clone()
            .ok_or_else(|| {
                SpotifyError::NotConfigured(
                    "Spotify credentials are missing. Log in with Spotify first.".into(),
                )
            })?;
        if token.is_expired(self.now()) {
            let refreshed = self.refresh_token()?;
            return Ok(refreshed.access_token);
        }
        Ok(token.access_token)
    }

    /// Refresh the access token with the stored refresh token.
    pub fn refresh_token(&self) -> SpotifyResult<Token> {
        let old = self
            .token
            .lock()
            .map_err(|_| SpotifyError::Auth("token lock poisoned".into()))?
            .clone();
        let refresh = old
            .as_ref()
            .and_then(|t| t.refresh_token.clone())
            .ok_or_else(|| {
                SpotifyError::Auth("no refresh token is available; log in again".into())
            })?;
        let params = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
            ("client_id", self.config.client_id.as_str()),
        ];
        match self.request_token(&params) {
            Ok(response) => {
                let mut token = self.token_from_response(response, old.as_ref());
                if token.refresh_token.is_none() {
                    token.refresh_token = Some(refresh);
                }
                self.store_token(token.clone())?;
                self.emit_event("token_refreshed", "Spotify access token refreshed".into());
                Ok(token)
            }
            Err(err) => {
                let fatal = matches!(&err, SpotifyError::Auth(_));
                self.emit_event("auth_error", err.to_string());
                if fatal {
                    let _ = self.clear_token();
                }
                Err(err)
            }
        }
    }

    fn request_token(&self, params: &[(&str, &str)]) -> SpotifyResult<TokenResponse> {
        let gate = self.rate_limit_gate();
        gate.wait_or_rate_limited()?;
        let response = self
            .http
            .post(&self.config.token_url)
            .form(params)
            .send()
            .map_err(|e| SpotifyError::Transport(format!("token request: {e}")))?;
        let status = response.status();
        if status.as_u16() == 429 {
            let retry_after = parse_retry_after(response.headers().get("retry-after")).unwrap_or(5);
            let wait_secs = gate.arm(retry_after);
            log_rate_limit("auth token", retry_after, wait_secs);
            return Err(SpotifyError::RateLimited {
                status: 429,
                retry_after_secs: if wait_secs > 0 {
                    wait_secs
                } else {
                    retry_after
                },
            });
        }
        gate.record_success();
        let body = response
            .text()
            .map_err(|e| SpotifyError::Transport(format!("read token response: {e}")))?;
        if !status.is_success() {
            let parsed: Option<TokenErrorResponse> = serde_json::from_str(&body).ok();
            let code = parsed
                .as_ref()
                .and_then(|p| p.error.clone())
                .unwrap_or_else(|| format!("http {}", status.as_u16()));
            let desc = parsed
                .as_ref()
                .and_then(|p| p.error_description.clone())
                .unwrap_or(body);
            let message = format!("{code}: {desc}");
            if matches!(
                code.as_str(),
                "invalid_grant" | "invalid_client" | "unauthorized_client"
            ) {
                return Err(SpotifyError::Auth(message));
            }
            return Err(SpotifyError::Api {
                status: status.as_u16(),
                message,
            });
        }
        serde_json::from_str(&body).map_err(|e| SpotifyError::Parse(format!("token response: {e}")))
    }

    fn token_from_response(&self, response: TokenResponse, old: Option<&Token>) -> Token {
        let expires_at = self.now().saturating_add(response.expires_in.max(1));
        Token {
            access_token: response.access_token,
            token_type: response
                .token_type
                .or_else(|| old.map(|t| t.token_type.clone()))
                .unwrap_or_else(|| "Bearer".into()),
            refresh_token: response
                .refresh_token
                .or_else(|| old.and_then(|t| t.refresh_token.clone())),
            scope: response.scope.or_else(|| old.and_then(|t| t.scope.clone())),
            expires_at,
        }
    }

    /// Start an interactive PKCE login: open the browser and wait for the loopback redirect.
    pub fn login_interactive(&self) -> SpotifyResult<Token> {
        self.login_interactive_cancellable(Arc::new(AtomicBool::new(false)))
    }

    /// Start an interactive PKCE login that can be cancelled from another thread.
    /// The cancel flag stops the loopback wait and clears the pending login.
    pub fn login_interactive_cancellable(&self, cancel: Arc<AtomicBool>) -> SpotifyResult<Token> {
        let pair = pkce_pair();
        let state = random_url_safe(16);
        let listener = bind_callback_listener(&self.config.redirect_uri)?;
        let url = build_authorize_url(&self.config, &pair.challenge, &state);
        *self
            .pending
            .lock()
            .map_err(|_| SpotifyError::Auth("pending login lock poisoned".into()))? =
            Some(PendingLogin {
                verifier: pair.verifier,
            });
        // Opening the browser is best effort. The caller can still read the error state.
        let _ = open::that_in_background(&url);
        let result = wait_for_callback_cancellable(
            listener,
            Some(&state),
            Duration::from_secs(300),
            Some(&cancel),
        );
        match result {
            Ok(_) if cancel.load(Ordering::SeqCst) => {
                if let Ok(mut pending) = self.pending.lock() {
                    *pending = None;
                }
                Err(SpotifyError::Auth("login cancelled".into()))
            }
            Ok(code) => self.complete_login(&code),
            Err(err) => {
                if let Ok(mut pending) = self.pending.lock() {
                    *pending = None;
                }
                Err(err)
            }
        }
    }

    /// Exchange an authorization code with the pending PKCE verifier and store the token.
    pub fn complete_login(&self, code: &str) -> SpotifyResult<Token> {
        let pending = self
            .pending
            .lock()
            .map_err(|_| SpotifyError::Auth("pending login lock poisoned".into()))?
            .take()
            .ok_or_else(|| SpotifyError::Auth("no login is in progress".into()))?;
        self.login_with_code(code, &pending.verifier)
    }

    /// Exchange an authorization code with an explicit verifier, store it, and emit a login event.
    pub fn login_with_code(&self, code: &str, verifier: &str) -> SpotifyResult<Token> {
        let token = self.exchange_code(code, verifier)?;
        self.store_token(token.clone())?;
        self.emit_event("login", "Signed in with Spotify".into());
        Ok(token)
    }

    /// Exchange an authorization code for tokens with the given PKCE verifier.
    pub fn exchange_code(&self, code: &str, verifier: &str) -> SpotifyResult<Token> {
        let params = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.config.redirect_uri.as_str()),
            ("client_id", self.config.client_id.as_str()),
            ("code_verifier", verifier),
        ];
        let response = self.request_token(&params)?;
        Ok(self.token_from_response(response, None))
    }

    /// Remove the stored token and emit a logout event.
    pub fn logout(&self) -> SpotifyResult<()> {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = None;
        }
        let result = self.clear_token();
        self.emit_event("logout", "Signed out of Spotify".into());
        result
    }

    /// Auth status with optional profile details. Does not call the network.
    #[must_use]
    pub fn status(&self, user_name: Option<String>, product: Option<String>) -> AuthStatus {
        let authenticated = self.has_token();
        AuthStatus {
            authenticated,
            user_name: if authenticated { user_name } else { None },
            product: if authenticated { product } else { None },
            streaming: Some(cfg!(feature = "streaming")),
        }
    }
}

/// Unix time in seconds.
#[must_use]
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Bind the loopback TCP listener for a redirect URI such as `http://127.0.0.1:8989/login`.
pub fn bind_callback_listener(redirect_uri: &str) -> SpotifyResult<TcpListener> {
    let url = reqwest::Url::parse(redirect_uri)
        .map_err(|e| SpotifyError::Auth(format!("invalid redirect URI: {e}")))?;
    if url.scheme() != "http" {
        return Err(SpotifyError::Auth(
            "redirect URI must use http on loopback".into(),
        ));
    }
    let host = url.host_str().unwrap_or("127.0.0.1");
    if !matches!(host, "127.0.0.1" | "localhost" | "::1") {
        return Err(SpotifyError::Auth(format!(
            "redirect host {host} is not a loopback address"
        )));
    }
    let port = url.port().unwrap_or(80);
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .or_else(|_| format!("127.0.0.1:{port}").parse())
        .map_err(|e| SpotifyError::Auth(format!("invalid redirect address: {e}")))?;
    TcpListener::bind(addr)
        .map_err(|e| SpotifyError::Auth(format!("bind OAuth callback on {addr}: {e}")))
}

/// Wait for the OAuth redirect on the listener. Stray browser requests are ignored.
pub fn wait_for_callback(
    listener: TcpListener,
    expected_state: Option<&str>,
    timeout: Duration,
) -> SpotifyResult<String> {
    wait_for_callback_cancellable(listener, expected_state, timeout, None)
}

fn wait_for_callback_cancellable(
    listener: TcpListener,
    expected_state: Option<&str>,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> SpotifyResult<String> {
    listener
        .set_nonblocking(true)
        .map_err(|e| SpotifyError::Auth(format!("callback listener nonblocking: {e}")))?;
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            return Err(SpotifyError::Auth("login cancelled".into()));
        }
        if Instant::now() >= deadline {
            return Err(SpotifyError::Auth(
                "timed out waiting for OAuth callback".into(),
            ));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let Ok(target) = read_request_target(&mut stream) else {
                    respond(&mut stream, 400, "Bad request");
                    continue;
                };
                let params = parse_callback_target(&target);
                if let Some(error) = params.error {
                    let desc = params.error_description.unwrap_or_default();
                    respond(
                        &mut stream,
                        400,
                        "Authentication failed. You can close this tab.",
                    );
                    return Err(SpotifyError::Auth(format!("{error}: {desc}")));
                }
                let Some(code) = params.code else {
                    respond(&mut stream, 404, "Not found");
                    continue;
                };
                if let Some(expected) = expected_state {
                    if params.state.as_deref() != Some(expected) {
                        respond(&mut stream, 400, "State mismatch");
                        return Err(SpotifyError::Auth("OAuth state mismatch".into()));
                    }
                }
                respond(
                    &mut stream,
                    200,
                    "Authentication successful. You can close this tab and return to Spline.",
                );
                return Ok(code);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                return Err(SpotifyError::Auth(format!("callback accept: {err}")));
            }
        }
    }
}

fn read_request_target(stream: &mut TcpStream) -> std::io::Result<String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut buf = [0u8; 2048];
    let n = stream.read(&mut buf)?;
    let text = String::from_utf8_lossy(&buf[..n]);
    let line = text.lines().next().unwrap_or("");
    Ok(line.split_whitespace().nth(1).unwrap_or("").to_string())
}

fn respond(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Error",
    };
    let html = format!("<!doctype html><html><body><p>{body}</p></body></html>");
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{html}",
        html.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_rfc7636_example() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            s256_challenge(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let pair = pkce_pair();
        assert!(pair.verifier.len() >= 43);
        assert_eq!(pair.challenge, s256_challenge(&pair.verifier));
    }

    #[test]
    fn parse_callback_target_accepts_bare_target_and_full_url() {
        let a = parse_callback_target("/login?code=abc123&state=xyz");
        assert_eq!(a.code.as_deref(), Some("abc123"));
        assert_eq!(a.state.as_deref(), Some("xyz"));
        let b = parse_callback_target("http://127.0.0.1:8989/login?code=abc&state=s");
        assert_eq!(b.code.as_deref(), Some("abc"));
        let stray = parse_callback_target("/favicon.ico");
        assert_eq!(stray.code, None);
        let err = parse_callback_target("/login?error=access_denied&error_description=denied");
        assert_eq!(err.error.as_deref(), Some("access_denied"));
        assert_eq!(err.error_description.as_deref(), Some("denied"));
    }

    #[test]
    fn authorize_url_contains_pkce_and_scopes() {
        let cfg = SpotifyConfig::default();
        let url = build_authorize_url(&cfg, "challenge", "state123");
        let parsed = reqwest::Url::parse(&url).unwrap();
        let pairs: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(pairs.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(
            pairs.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            pairs.get("code_challenge").map(String::as_str),
            Some("challenge")
        );
        assert_eq!(pairs.get("state").map(String::as_str), Some("state123"));
        assert!(pairs.get("scope").unwrap().contains("streaming"));
        assert!(pairs
            .get("scope")
            .unwrap()
            .contains("playlist-modify-private"));
    }

    #[test]
    fn default_redirect_uri_is_spotify_player_loopback_login() {
        let cfg = SpotifyConfig::default();
        assert_eq!(cfg.redirect_uri, "http://127.0.0.1:8989/login");
        let url = build_authorize_url(&cfg, "challenge", "state123");
        let parsed = reqwest::Url::parse(&url).unwrap();
        let redirect = parsed
            .query_pairs()
            .find_map(|(key, value)| (key == "redirect_uri").then(|| value.into_owned()));
        assert_eq!(redirect.as_deref(), Some("http://127.0.0.1:8989/login"));
        let listener = bind_callback_listener(&cfg.redirect_uri)
            .expect("default redirect URI must bind its loopback listener");
        let addr = listener.local_addr().unwrap();
        assert_eq!(addr.ip().to_string(), "127.0.0.1");
        assert_eq!(addr.port(), 8989);
    }

    #[test]
    fn token_expiry_uses_skew() {
        let token = Token {
            access_token: "a".into(),
            token_type: "Bearer".into(),
            refresh_token: None,
            scope: None,
            expires_at: 1000,
        };
        assert!(!token.is_expired(939));
        assert!(token.is_expired(940));
        assert!(!token.is_expired(900));
    }

    #[test]
    fn callback_listener_ignores_stray_requests() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            wait_for_callback(listener, Some("st"), Duration::from_secs(5))
        });
        {
            let mut a = TcpStream::connect(addr).unwrap();
            a.write_all(b"GET /favicon.ico HTTP/1.1\r\nhost: x\r\n\r\n")
                .unwrap();
            let mut buf = [0u8; 64];
            let _ = a.read(&mut buf);
        }
        {
            let mut b = TcpStream::connect(addr).unwrap();
            b.write_all(b"GET /login?code=thecode&state=st HTTP/1.1\r\nhost: x\r\n\r\n")
                .unwrap();
            let mut buf = [0u8; 256];
            let _ = b.read(&mut buf);
        }
        assert_eq!(handle.join().unwrap().unwrap(), "thecode");
    }

    #[test]
    fn callback_listener_rejects_bad_state() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            wait_for_callback(listener, Some("right"), Duration::from_secs(5))
        });
        let mut b = TcpStream::connect(addr).unwrap();
        b.write_all(b"GET /login?code=c&state=wrong HTTP/1.1\r\nhost: x\r\n\r\n")
            .unwrap();
        let mut buf = [0u8; 256];
        let _ = b.read(&mut buf);
        assert!(handle.join().unwrap().is_err());
    }

    #[test]
    fn bind_callback_listener_rejects_non_loopback() {
        assert!(bind_callback_listener("https://example.com/cb").is_err());
        assert!(bind_callback_listener("http://192.168.1.5:8989/cb").is_err());
    }
}
