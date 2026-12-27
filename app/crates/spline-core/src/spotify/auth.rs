//! Spotify OAuth 2.0 Authorization Code with PKCE, loopback redirect,
//! token refresh, secure storage, and auth events.
//!
//! Spline uses two OAuth clients: the NCSPOT client for the Web API and the
//! librespot streaming client for playback. Tokens are stored separately and
//! refresh with their own client id.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::models::{AuthEvent, AuthStatus};
use crate::spotify::config::{SpotifyConfig, BLOCKED_WEB_CLIENT_ID};
use crate::spotify::error::{SpotifyError, SpotifyResult};
use crate::spotify::http::{log_rate_limit, parse_retry_after, RateLimitGate};
use crate::storage::SecretStore;

/// Secret store key for the streaming (librespot) token JSON.
/// This key also held the legacy single token before the s22 split.
pub const TOKEN_STORE_KEY: &str = "spotify.oauth.token";
/// Secret store key for the Spotify Web API token JSON.
pub const WEB_TOKEN_STORE_KEY: &str = "spotify.web.token";
const EVENT_LIMIT: usize = 50;
const EXPIRY_SKEW_SECS: u64 = 60;
const HTTP_TIMEOUT_SECS: u64 = 15;

/// Which OAuth client a token belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    /// Spotify Web API client (NCSPOT by default).
    WebApi,
    /// Librespot streaming client (desktop client id by default).
    Streaming,
}

impl TokenKind {
    /// Secret store key for this token kind.
    #[must_use]
    pub fn store_key(self) -> &'static str {
        match self {
            Self::WebApi => WEB_TOKEN_STORE_KEY,
            Self::Streaming => TOKEN_STORE_KEY,
        }
    }
}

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
    /// OAuth client id that minted this token. Old tokens have no value.
    #[serde(default)]
    pub client_id: Option<String>,
    /// OAuth redirect URI used for this token flow.
    #[serde(default)]
    pub redirect_uri: Option<String>,
}

impl Token {
    #[must_use]
    pub fn is_expired(&self, now: u64) -> bool {
        now.saturating_add(EXPIRY_SKEW_SECS) >= self.expires_at
    }
}

/// True when a token can be used on `api.spotify.com`.
#[must_use]
pub fn is_usable_web_token(token: &Token) -> bool {
    token
        .client_id
        .as_deref()
        .is_some_and(|id| !id.is_empty() && id != BLOCKED_WEB_CLIENT_ID)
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

/// Build the authorize URL for the Web API OAuth flow.
#[must_use]
pub fn build_authorize_url(config: &SpotifyConfig, challenge: &str, state: &str) -> String {
    authorize_url_for(config, TokenKind::WebApi, challenge, state)
}

/// Build the authorize URL for a specific OAuth client.
#[must_use]
pub fn authorize_url_for(
    config: &SpotifyConfig,
    kind: TokenKind,
    challenge: &str,
    state: &str,
) -> String {
    let (client_id, redirect_uri, scopes) = oauth_client_params(config, kind);
    let scope = scopes.join(" ");
    let params = [
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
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

fn oauth_client_params(config: &SpotifyConfig, kind: TokenKind) -> (&str, &str, &[String]) {
    match kind {
        TokenKind::WebApi => (&config.client_id, &config.redirect_uri, &config.scopes),
        TokenKind::Streaming => (
            &config.streaming_client_id,
            &config.streaming_redirect_uri,
            &config.streaming_scopes,
        ),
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
    kind: TokenKind,
    state: String,
}

/// Holds OAuth state, token storage, and auth events. Safe to share between threads.
pub struct AuthManager {
    config: SpotifyConfig,
    store: Arc<dyn SecretStore>,
    http: reqwest::blocking::Client,
    web_token: Mutex<Option<Token>>,
    streaming_token: Mutex<Option<Token>>,
    events: Mutex<Vec<AuthEvent>>,
    pending: Mutex<Option<PendingLogin>>,
    now: Box<dyn Fn() -> u64 + Send + Sync>,
    rate_limit: Mutex<RateLimitGate>,
}

impl AuthManager {
    /// Create a manager and load any stored tokens.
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
            web_token: Mutex::new(None),
            streaming_token: Mutex::new(None),
            events: Mutex::new(Vec::new()),
            pending: Mutex::new(None),
            now: Box::new(unix_now),
            rate_limit: Mutex::new(RateLimitGate::for_host("accounts.spotify.com")),
        };
        manager.load_stored_tokens();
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

    /// Shared rate-limit gate for the accounts host.
    #[must_use]
    pub fn rate_limit_gate(&self) -> RateLimitGate {
        self.rate_limit.lock().map_or_else(
            |_| RateLimitGate::for_host("accounts.spotify.com"),
            |guard| guard.clone(),
        )
    }

    #[must_use]
    pub fn config(&self) -> &SpotifyConfig {
        &self.config
    }

    /// True when a usable Web API token is stored (the app is signed in).
    #[must_use]
    pub fn has_token(&self) -> bool {
        self.has_web_token()
    }

    /// True when a Web API token is stored.
    #[must_use]
    pub fn has_web_token(&self) -> bool {
        self.web_token.lock().is_ok_and(|t| t.is_some())
    }

    /// True when a streaming token is stored.
    #[must_use]
    pub fn has_streaming_token(&self) -> bool {
        self.streaming_token.lock().is_ok_and(|t| t.is_some())
    }

    /// Current unix time from the configured clock.
    #[must_use]
    pub fn now(&self) -> u64 {
        (self.now)()
    }

    /// Stored Web API token clone, if any.
    #[must_use]
    pub fn web_token(&self) -> Option<Token> {
        self.web_token.lock().ok().and_then(|t| t.clone())
    }

    /// Stored streaming token clone, if any.
    #[must_use]
    pub fn streaming_token(&self) -> Option<Token> {
        self.streaming_token.lock().ok().and_then(|t| t.clone())
    }

    /// Stored Web API token clone, if any. Same as [`Self::web_token`].
    #[must_use]
    pub fn token(&self) -> Option<Token> {
        self.web_token()
    }

    /// Auth event log, oldest first.
    #[must_use]
    pub fn events(&self) -> Vec<AuthEvent> {
        self.events.lock().map_or_default(|e| e.clone())
    }

    /// Current pending callback state and token kind. Used by tests.
    #[must_use]
    pub fn pending_login_state(&self) -> Option<(TokenKind, String)> {
        self.pending
            .lock()
            .ok()
            .and_then(|pending| pending.as_ref().map(|p| (p.kind, p.state.clone())))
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

    fn read_stored_token(&self, key: &str) -> Option<Token> {
        let raw = self.store.get(key).ok().flatten()?;
        match serde_json::from_str::<Token>(&raw) {
            Ok(token) => Some(token),
            Err(err) => {
                self.push_event("auth_error", format!("stored token is invalid: {err}"));
                None
            }
        }
    }

    fn write_token_raw(&self, key: &str, token: &Token) -> SpotifyResult<()> {
        let raw = serde_json::to_string(token)
            .map_err(|e| SpotifyError::Parse(format!("serialize token: {e}")))?;
        self.store
            .set(key, &raw)
            .map_err(|e| SpotifyError::Auth(format!("save token: {e}")))
    }

    fn load_stored_tokens(&self) {
        let mut web = self.read_stored_token(WEB_TOKEN_STORE_KEY);
        let mut streaming = self.read_stored_token(TOKEN_STORE_KEY);
        let mut legacy_streaming = false;
        let mut rejected_web = false;

        if let Some(token) = streaming.as_mut() {
            let mut changed = false;
            if token.client_id.as_deref().is_none_or(str::is_empty) {
                token.client_id = Some(self.config.streaming_client_id.clone());
                changed = true;
                legacy_streaming = true;
            }
            if token.redirect_uri.as_deref().is_none_or(str::is_empty) {
                token.redirect_uri = Some(self.config.streaming_redirect_uri.clone());
                changed = true;
            }
            if changed {
                let _ = self.write_token_raw(TOKEN_STORE_KEY, token);
            }
        }

        if let Some(token) = web.clone() {
            if !is_usable_web_token(&token) {
                rejected_web = true;
                if streaming.is_none() {
                    let mut moved = token.clone();
                    moved.client_id = Some(self.config.streaming_client_id.clone());
                    moved.redirect_uri = Some(self.config.streaming_redirect_uri.clone());
                    if self.write_token_raw(TOKEN_STORE_KEY, &moved).is_ok() {
                        streaming = Some(moved);
                    }
                }
                let _ = self.store.delete(WEB_TOKEN_STORE_KEY);
                web = None;
            }
        }

        if self.config.shared_client_flow() {
            if web.is_none() {
                if let Some(st) = streaming.as_ref() {
                    if st.client_id.as_deref() == Some(self.config.client_id.as_str())
                        && is_usable_web_token(st)
                    {
                        let copy = st.clone();
                        if self.write_token_raw(WEB_TOKEN_STORE_KEY, &copy).is_ok() {
                            web = Some(copy);
                        }
                    }
                }
            } else if streaming.is_none() {
                if let Some(copy) = web.clone() {
                    if self.write_token_raw(TOKEN_STORE_KEY, &copy).is_ok() {
                        streaming = Some(copy);
                    }
                }
            }
        }

        if let Ok(mut guard) = self.streaming_token.lock() {
            *guard = streaming;
        }
        if let Ok(mut guard) = self.web_token.lock() {
            *guard = web;
        }

        if web_missing_needs_login(&self.web_token) && (legacy_streaming || rejected_web) {
            let message = if rejected_web {
                "The stored Spotify Web API sign-in is not valid. Sign in with Spotify again."
            } else {
                "Sign in again: the old Spotify client ID is blocked for Web API. Playback sign-in is kept."
            };
            self.push_event("auth_error", message);
        }
    }

    fn token_slot(&self, kind: TokenKind) -> &Mutex<Option<Token>> {
        match kind {
            TokenKind::WebApi => &self.web_token,
            TokenKind::Streaming => &self.streaming_token,
        }
    }

    fn stored_token_clone(&self, kind: TokenKind) -> SpotifyResult<Option<Token>> {
        self.token_slot(kind)
            .lock()
            .map(|guard| guard.clone())
            .map_err(|_| SpotifyError::Auth("token lock poisoned".into()))
    }

    fn store_token(&self, kind: TokenKind, token: Token) -> SpotifyResult<()> {
        if kind == TokenKind::WebApi && !is_usable_web_token(&token) {
            return Err(SpotifyError::Auth(
                "refusing to store a blocked Spotify Web API token; log in with Spotify again"
                    .into(),
            ));
        }
        self.write_token_raw(kind.store_key(), &token)?;
        *self
            .token_slot(kind)
            .lock()
            .map_err(|_| SpotifyError::Auth("token lock poisoned".into()))? = Some(token.clone());
        if self.config.shared_client_flow() {
            let other = match kind {
                TokenKind::WebApi => TokenKind::Streaming,
                TokenKind::Streaming => TokenKind::WebApi,
            };
            if other != TokenKind::WebApi || is_usable_web_token(&token) {
                self.write_token_raw(other.store_key(), &token)?;
                if let Ok(mut guard) = self.token_slot(other).lock() {
                    *guard = Some(token);
                }
            }
        }
        Ok(())
    }

    fn clear_for_kind(&self, kind: TokenKind) -> SpotifyResult<()> {
        *self
            .token_slot(kind)
            .lock()
            .map_err(|_| SpotifyError::Auth("token lock poisoned".into()))? = None;
        self.store
            .delete(kind.store_key())
            .map_err(|e| SpotifyError::Auth(format!("delete token: {e}")))?;
        if self.config.shared_client_flow() {
            let other = match kind {
                TokenKind::WebApi => TokenKind::Streaming,
                TokenKind::Streaming => TokenKind::WebApi,
            };
            if let Ok(mut guard) = self.token_slot(other).lock() {
                *guard = None;
            }
            self.store
                .delete(other.store_key())
                .map_err(|e| SpotifyError::Auth(format!("delete token: {e}")))?;
        }
        Ok(())
    }

    fn emit_event(&self, kind: &str, message: String) {
        self.push_event(kind, message);
    }

    /// Record a user-visible auth event from the backend.
    pub fn record_event(&self, kind: &str, message: impl Into<String>) {
        self.push_event(kind, message);
    }

    fn missing_token_error(kind: TokenKind) -> SpotifyError {
        match kind {
            TokenKind::WebApi => SpotifyError::NotConfigured(
                "Spotify Web API credentials are missing. Log in with Spotify again.".into(),
            ),
            TokenKind::Streaming => SpotifyError::NotConfigured(
                "Spotify playback credentials are missing. Log in with Spotify again.".into(),
            ),
        }
    }

    fn access_token_for(&self, kind: TokenKind) -> SpotifyResult<String> {
        let token = self
            .stored_token_clone(kind)?
            .ok_or_else(|| Self::missing_token_error(kind))?;
        if token.is_expired(self.now()) {
            let refreshed = self.refresh_token_for(kind)?;
            return Ok(refreshed.access_token);
        }
        Ok(token.access_token)
    }

    /// Return a valid Web API access token. Refresh it first if it is expired.
    pub fn access_token(&self) -> SpotifyResult<String> {
        self.access_token_for(TokenKind::WebApi)
    }

    /// Return a valid streaming access token. Refresh it first if it is expired.
    pub fn streaming_access_token(&self) -> SpotifyResult<String> {
        if !self.has_streaming_token() {
            if self.config.shared_client_flow() && self.has_web_token() {
                return self.access_token_for(TokenKind::WebApi);
            }
            return Err(Self::missing_token_error(TokenKind::Streaming));
        }
        self.access_token_for(TokenKind::Streaming)
    }

    /// Refresh the Web API access token with its stored refresh token.
    pub fn refresh_token(&self) -> SpotifyResult<Token> {
        self.refresh_token_for(TokenKind::WebApi)
    }

    /// Refresh the streaming access token with its stored refresh token.
    pub fn refresh_streaming_token(&self) -> SpotifyResult<Token> {
        self.refresh_token_for(TokenKind::Streaming)
    }

    fn refresh_token_for(&self, kind: TokenKind) -> SpotifyResult<Token> {
        let old = self.stored_token_clone(kind)?.ok_or_else(|| {
            SpotifyError::Auth("no token is available; log in with Spotify again".into())
        })?;
        let refresh = old.refresh_token.clone().ok_or_else(|| {
            SpotifyError::Auth("no refresh token is available; log in again".into())
        })?;
        let client_id = match kind {
            TokenKind::WebApi => {
                let Some(id) = old
                    .client_id
                    .clone()
                    .filter(|id| !id.is_empty() && id != BLOCKED_WEB_CLIENT_ID)
                else {
                    let err = SpotifyError::Auth(
                        "the stored Spotify Web API token is not valid; log in again".into(),
                    );
                    self.emit_event("auth_error", format!("{err}. Sign in with Spotify again."));
                    let _ = self.clear_for_kind(kind);
                    return Err(err);
                };
                id
            }
            TokenKind::Streaming => old
                .client_id
                .clone()
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| self.config.streaming_client_id.clone()),
        };
        let params = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
            ("client_id", client_id.as_str()),
        ];
        match self.request_token(&params) {
            Ok(response) => {
                let mut token = self.token_from_response(kind, response, Some(&old));
                if token.refresh_token.is_none() {
                    token.refresh_token = Some(refresh);
                }
                self.store_token(kind, token.clone())?;
                self.emit_event("token_refreshed", "Spotify access token refreshed".into());
                Ok(token)
            }
            Err(err) => {
                let fatal = matches!(&err, SpotifyError::Auth(_));
                let message = match kind {
                    TokenKind::WebApi => format!("{err}. Sign in with Spotify again."),
                    TokenKind::Streaming => format!("{err}. Log in again to restore playback."),
                };
                self.emit_event("auth_error", message);
                if fatal {
                    let _ = self.clear_for_kind(kind);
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
            crate::spotify::http::log_http_request(
                "accounts.spotify.com",
                "POST",
                "/api/token",
                429,
                Some(retry_after),
            );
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
        crate::spotify::http::log_http_request(
            "accounts.spotify.com",
            "POST",
            "/api/token",
            status.as_u16(),
            None,
        );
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

    fn token_from_response(
        &self,
        kind: TokenKind,
        response: TokenResponse,
        old: Option<&Token>,
    ) -> Token {
        let expires_at = self.now().saturating_add(response.expires_in.max(1));
        let (default_client_id, default_redirect) = match kind {
            TokenKind::WebApi => (
                self.config.client_id.clone(),
                self.config.redirect_uri.clone(),
            ),
            TokenKind::Streaming => (
                self.config.streaming_client_id.clone(),
                self.config.streaming_redirect_uri.clone(),
            ),
        };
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
            client_id: old
                .and_then(|t| t.client_id.clone())
                .filter(|id| !id.is_empty())
                .or(Some(default_client_id)),
            redirect_uri: old
                .and_then(|t| t.redirect_uri.clone())
                .filter(|uri| !uri.is_empty())
                .or(Some(default_redirect)),
        }
    }

    fn validate_login_config(&self, need_streaming: bool, need_web: bool) -> SpotifyResult<()> {
        if need_web {
            if self.config.web_client_id_is_blocked() {
                return Err(SpotifyError::Auth(
                    "the desktop Spotify client ID is blocked for Web API. Use the default client ID or set SPLINE_SPOTIFY_CLIENT_ID".into(),
                ));
            }
            if self.config.client_id.trim().is_empty() {
                return Err(SpotifyError::Auth(
                    "Spotify Web API client ID is missing".into(),
                ));
            }
            validate_redirect_uri(&self.config.redirect_uri)?;
        }
        if need_streaming {
            if self.config.streaming_client_id.trim().is_empty() {
                return Err(SpotifyError::Auth(
                    "Spotify streaming client ID is missing".into(),
                ));
            }
            validate_redirect_uri(&self.config.streaming_redirect_uri)?;
        }
        Ok(())
    }

    /// Clear any pending login callback state.
    pub fn clear_pending(&self) {
        if let Ok(mut pending) = self.pending.lock() {
            *pending = None;
        }
    }

    /// Start the Web API interactive PKCE login with an explicit cancel flag.
    pub fn login_web_interactive_cancellable(
        &self,
        cancel: Arc<AtomicBool>,
    ) -> SpotifyResult<Token> {
        self.validate_login_config(false, true)?;
        self.login_kind_interactive_cancellable(TokenKind::WebApi, cancel)
    }

    /// Start the streaming interactive PKCE login with an explicit cancel flag.
    pub fn login_streaming_interactive_cancellable(
        &self,
        cancel: Arc<AtomicBool>,
    ) -> SpotifyResult<Token> {
        self.validate_login_config(true, false)?;
        self.login_kind_interactive_cancellable(TokenKind::Streaming, cancel)
    }

    /// Start the combined login flow: streaming first when it is missing, then
    /// the Web API login. On upgrade the old token is already the streaming
    /// token, so only the Web API login runs.
    pub fn login_interactive(&self) -> SpotifyResult<Token> {
        self.login_interactive_cancellable(Arc::new(AtomicBool::new(false)))
    }

    /// Start a combined PKCE login that can be cancelled from another thread.
    /// The cancel flag stops the loopback wait and clears the pending flow.
    pub fn login_interactive_cancellable(&self, cancel: Arc<AtomicBool>) -> SpotifyResult<Token> {
        let shared = self.config.shared_client_flow();
        let need_streaming = self.config.enable_streaming && !self.has_streaming_token() && !shared;
        let need_web = !self.has_web_token();
        self.validate_login_config(need_streaming, need_web)?;
        if need_streaming {
            self.login_kind_interactive_cancellable(TokenKind::Streaming, Arc::clone(&cancel))?;
        }
        if need_web {
            self.login_kind_interactive_cancellable(TokenKind::WebApi, cancel)?;
        }
        self.web_token()
            .ok_or_else(|| SpotifyError::Auth("Spotify Web API login did not complete".into()))
    }

    fn login_kind_interactive_cancellable(
        &self,
        kind: TokenKind,
        cancel: Arc<AtomicBool>,
    ) -> SpotifyResult<Token> {
        // Start clean so a bind or config error never leaves stale state.
        self.clear_pending();
        let pair = pkce_pair();
        let state = random_url_safe(16);
        let (_, redirect_uri, _) = oauth_client_params(&self.config, kind);
        let listener = bind_callback_listener(redirect_uri)?;
        let url = authorize_url_for(&self.config, kind, &pair.challenge, &state);
        *self
            .pending
            .lock()
            .map_err(|_| SpotifyError::Auth("pending login lock poisoned".into()))? =
            Some(PendingLogin {
                verifier: pair.verifier,
                kind,
                state: state.clone(),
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
                self.clear_pending();
                Err(SpotifyError::Auth("login cancelled".into()))
            }
            Ok(code) => self.complete_login(&code),
            Err(err) => {
                self.clear_pending();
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
        let token = self.exchange_code_for(pending.kind, code, &pending.verifier)?;
        self.store_token(pending.kind, token.clone())?;
        if pending.kind == TokenKind::WebApi {
            self.emit_event("login", "Signed in with Spotify".into());
        }
        Ok(token)
    }

    /// Exchange a Web API authorization code with an explicit verifier, store it, and emit a login event.
    pub fn login_with_code(&self, code: &str, verifier: &str) -> SpotifyResult<Token> {
        self.login_with_code_for(TokenKind::WebApi, code, verifier)
    }

    /// Exchange a streaming authorization code with an explicit verifier and store it.
    pub fn login_streaming_with_code(&self, code: &str, verifier: &str) -> SpotifyResult<Token> {
        self.login_with_code_for(TokenKind::Streaming, code, verifier)
    }

    fn login_with_code_for(
        &self,
        kind: TokenKind,
        code: &str,
        verifier: &str,
    ) -> SpotifyResult<Token> {
        let token = self.exchange_code_for(kind, code, verifier)?;
        self.store_token(kind, token.clone())?;
        if kind == TokenKind::WebApi {
            self.emit_event("login", "Signed in with Spotify".into());
        }
        Ok(token)
    }

    /// Exchange a Web API authorization code for tokens with the given PKCE verifier.
    pub fn exchange_code(&self, code: &str, verifier: &str) -> SpotifyResult<Token> {
        self.exchange_code_for(TokenKind::WebApi, code, verifier)
    }

    fn exchange_code_for(
        &self,
        kind: TokenKind,
        code: &str,
        verifier: &str,
    ) -> SpotifyResult<Token> {
        let (client_id, redirect_uri, _) = oauth_client_params(&self.config, kind);
        if kind == TokenKind::WebApi && self.config.web_client_id_is_blocked() {
            return Err(SpotifyError::Auth(
                "the desktop Spotify client ID is blocked for Web API. Use the default client ID or set SPLINE_SPOTIFY_CLIENT_ID".into(),
            ));
        }
        let params = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", client_id),
            ("code_verifier", verifier),
        ];
        let response = self.request_token(&params)?;
        Ok(self.token_from_response(kind, response, None))
    }

    /// Remove both stored tokens and emit a logout event.
    pub fn logout(&self) -> SpotifyResult<()> {
        self.clear_pending();
        let web_result = self.clear_for_kind(TokenKind::WebApi);
        let streaming_result = if self.config.shared_client_flow() {
            Ok(())
        } else {
            self.clear_for_kind(TokenKind::Streaming)
        };
        self.emit_event("logout", "Signed out of Spotify".into());
        web_result.and(streaming_result)
    }

    /// Auth status with optional profile details. Does not call the network.
    #[must_use]
    pub fn status(&self, user_name: Option<String>, product: Option<String>) -> AuthStatus {
        let authenticated = self.has_web_token();
        AuthStatus {
            authenticated,
            user_name: if authenticated { user_name } else { None },
            product: if authenticated { product } else { None },
            streaming: Some(cfg!(feature = "streaming")),
        }
    }
}

fn web_missing_needs_login(slot: &Mutex<Option<Token>>) -> bool {
    slot.lock().is_ok_and(|token| token.is_none())
}

/// Unix time in seconds.
#[must_use]
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn callback_socket_addr(redirect_uri: &str) -> SpotifyResult<SocketAddr> {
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
    format!("{host}:{port}")
        .parse()
        .or_else(|_| format!("127.0.0.1:{port}").parse())
        .map_err(|e| SpotifyError::Auth(format!("invalid redirect address: {e}")))
}

fn validate_redirect_uri(redirect_uri: &str) -> SpotifyResult<()> {
    callback_socket_addr(redirect_uri).map(|_| ())
}

/// Bind the loopback TCP listener for a redirect URI such as
/// `http://127.0.0.1:8989/login` or `http://127.0.0.1:8989/ncspot_login`.
pub fn bind_callback_listener(redirect_uri: &str) -> SpotifyResult<TcpListener> {
    let addr = callback_socket_addr(redirect_uri)?;
    TcpListener::bind(addr)
        .map_err(|e| SpotifyError::Auth(format!("bind OAuth callback on {addr}: {e}")))
}

/// Wait for the OAuth redirect on the listener. The listener accepts either
/// callback path; stray requests without a code are ignored.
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
                // On BSD/macOS, an accepted socket can inherit O_NONBLOCK from
                // the listening socket. Make the stream blocking before reading.
                if let Err(err) = stream.set_nonblocking(false) {
                    return Err(SpotifyError::Auth(format!(
                        "callback stream blocking: {err}"
                    )));
                }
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
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => {
                return Err(SpotifyError::Auth(format!("callback accept: {err}")));
            }
        }
    }
}

fn read_request_target(stream: &mut TcpStream) -> std::io::Result<String> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                let header_end = buf.windows(4).any(|w| w == b"\r\n\r\n")
                    || buf.windows(2).any(|w| w == b"\n\n");
                if header_end || buf.len() >= 16 * 1024 {
                    break;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if Instant::now() >= deadline {
                    return Err(err);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(err) => return Err(err),
        }
    }
    let text = String::from_utf8_lossy(&buf);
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
        let ncspot = parse_callback_target("/ncspot_login?code=xyz&state=st");
        assert_eq!(ncspot.code.as_deref(), Some("xyz"));
        assert_eq!(ncspot.state.as_deref(), Some("st"));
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
        let scope = pairs.get("scope").unwrap();
        assert!(scope.contains("streaming"));
        assert!(scope.contains("playlist-modify-private"));
        assert!(scope.contains("user-read-email"));
        assert!(scope.contains("user-read-private"));
        assert!(!scope.contains("user-personalized"));
        assert_eq!(
            pairs.get("client_id").map(String::as_str),
            Some("d420a117a32841c2b3474932e49fb54b")
        );
        assert_eq!(
            pairs.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:8989/ncspot_login")
        );
    }

    #[test]
    fn streaming_authorize_url_uses_desktop_client_and_login_redirect() {
        let cfg = SpotifyConfig::default();
        let url = authorize_url_for(&cfg, TokenKind::Streaming, "challenge", "state123");
        let parsed = reqwest::Url::parse(&url).unwrap();
        let pairs: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(
            pairs.get("client_id").map(String::as_str),
            Some("65b708073fc0480ea92a077233ca87bd")
        );
        assert_eq!(
            pairs.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:8989/login")
        );
        let scope = pairs.get("scope").unwrap();
        assert!(scope.contains("streaming"));
        assert!(scope.contains("user-personalized"));
    }

    #[test]
    fn default_redirect_uri_is_ncspot_loopback_login() {
        let cfg = SpotifyConfig::default();
        assert_eq!(cfg.redirect_uri, "http://127.0.0.1:8989/ncspot_login");
        assert_eq!(cfg.streaming_redirect_uri, "http://127.0.0.1:8989/login");
        let url = build_authorize_url(&cfg, "challenge", "state123");
        let parsed = reqwest::Url::parse(&url).unwrap();
        let redirect = parsed
            .query_pairs()
            .find_map(|(key, value)| (key == "redirect_uri").then(|| value.into_owned()));
        assert_eq!(
            redirect.as_deref(),
            Some("http://127.0.0.1:8989/ncspot_login")
        );
        let addr = callback_socket_addr(&cfg.redirect_uri)
            .expect("default redirect URI must be a valid loopback address");
        assert_eq!(addr.ip().to_string(), "127.0.0.1");
        assert_eq!(addr.port(), 8989);
        // Bind an ephemeral port so the test never owns fixed port 8989.
        let listener = bind_callback_listener("http://127.0.0.1:0/ncspot_login")
            .expect("ephemeral loopback listener must bind");
        let bound = listener.local_addr().unwrap();
        assert_eq!(bound.ip().to_string(), "127.0.0.1");
        assert_ne!(bound.port(), 0);
    }

    #[test]
    fn token_expiry_uses_skew() {
        let token = Token {
            access_token: "a".into(),
            token_type: "Bearer".into(),
            refresh_token: None,
            scope: None,
            expires_at: 1000,
            client_id: Some("client".into()),
            redirect_uri: Some("http://127.0.0.1:8989/ncspot_login".into()),
        };
        assert!(!token.is_expired(939));
        assert!(token.is_expired(940));
        assert!(!token.is_expired(900));
    }

    fn spawn_callback_wait(
        listener: TcpListener,
        expected_state: &'static str,
    ) -> (
        std::sync::mpsc::Receiver<()>,
        std::thread::JoinHandle<SpotifyResult<String>>,
    ) {
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let _ = ready_tx.send(());
            wait_for_callback(listener, Some(expected_state), Duration::from_secs(10))
        });
        (ready_rx, handle)
    }

    fn send_http_request(addr: SocketAddr, request: &[u8]) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match TcpStream::connect(addr) {
                Ok(mut stream) => {
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    stream.write_all(request).unwrap();
                    let mut buf = [0u8; 512];
                    let _ = stream.read(&mut buf);
                    return;
                }
                Err(err) => {
                    assert!(
                        Instant::now() < deadline,
                        "callback listener on {addr} did not start: {err}"
                    );
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    #[test]
    fn callback_listener_ignores_stray_requests() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (ready, handle) = spawn_callback_wait(listener, "st");
        ready.recv().unwrap();
        send_http_request(addr, b"GET /favicon.ico HTTP/1.1\r\nhost: x\r\n\r\n");
        send_http_request(
            addr,
            b"GET /login?code=thecode&state=st HTTP/1.1\r\nhost: x\r\n\r\n",
        );
        assert_eq!(handle.join().unwrap().unwrap(), "thecode");
    }

    #[test]
    fn callback_listener_accepts_ncspot_login_path() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (ready, handle) = spawn_callback_wait(listener, "st2");
        ready.recv().unwrap();
        send_http_request(
            addr,
            b"GET /ncspot_login?code=nccode&state=st2 HTTP/1.1\r\nhost: x\r\n\r\n",
        );
        assert_eq!(handle.join().unwrap().unwrap(), "nccode");
    }

    #[test]
    fn callback_listener_rejects_bad_state() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (ready, handle) = spawn_callback_wait(listener, "right");
        ready.recv().unwrap();
        send_http_request(
            addr,
            b"GET /login?code=c&state=wrong HTTP/1.1\r\nhost: x\r\n\r\n",
        );
        assert!(handle.join().unwrap().is_err());
    }

    #[test]
    fn callback_listener_waits_for_delayed_partial_request() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (ready, handle) = spawn_callback_wait(listener, "st3");
        ready.recv().unwrap();
        let mut stream = TcpStream::connect(addr).unwrap();
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        // The server accepts the stream before the request bytes arrive.
        std::thread::sleep(Duration::from_millis(100));
        stream
            .write_all(b"GET /ncspot_login?code=partial&")
            .unwrap();
        stream.flush().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        stream
            .write_all(b"state=st3 HTTP/1.1\r\nhost: x\r\n\r\n")
            .unwrap();
        let mut buf = [0u8; 512];
        let _ = stream.read(&mut buf);
        assert_eq!(handle.join().unwrap().unwrap(), "partial");
    }

    #[test]
    fn login_bind_error_clears_pending_and_returns_error() {
        let held = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        let cfg = SpotifyConfig {
            enable_streaming: false,
            redirect_uri: format!("http://127.0.0.1:{port}/ncspot_login"),
            ..SpotifyConfig::default()
        };
        let store = Arc::new(crate::storage::MemorySecretStore::default());
        let auth = AuthManager::new(cfg, store);
        let err = auth
            .login_web_interactive_cancellable(Arc::new(AtomicBool::new(false)))
            .unwrap_err();
        assert!(
            err.to_string().contains("bind OAuth callback"),
            "unexpected error: {err}"
        );
        assert!(auth.pending_login_state().is_none());
        drop(held);
    }

    #[test]
    fn bind_callback_listener_rejects_non_loopback() {
        assert!(bind_callback_listener("https://example.com/cb").is_err());
        assert!(bind_callback_listener("http://192.168.1.5:8989/cb").is_err());
    }

    #[test]
    fn blocked_web_client_id_is_rejected() {
        assert!(!is_usable_web_token(&Token {
            access_token: "a".into(),
            token_type: "Bearer".into(),
            refresh_token: None,
            scope: None,
            expires_at: 1000,
            client_id: Some(BLOCKED_WEB_CLIENT_ID.into()),
            redirect_uri: None,
        }));
        assert!(!is_usable_web_token(&Token {
            access_token: "a".into(),
            token_type: "Bearer".into(),
            refresh_token: None,
            scope: None,
            expires_at: 1000,
            client_id: None,
            redirect_uri: None,
        }));
    }
}
