//! Internal Spotify web-player client: live TOTP token minting, bundle cache,
//! persisted-query transport, and `spclient` REST helpers.
//!
//! This module implements the first-party endpoints documented in
//! `app/docs/INTERNAL-API.md`. Tokens, TOTP secrets, and the `sp_dc` cookie are
//! never logged. The `sp_dc` cookie is kept only in the injected
//! [`SecretStore`] under [`WEB_COOKIE_KEY`].

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hmac::{Hmac, Mac};
use regex::Regex;
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header::{HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE};
use reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha1::Sha1;

use crate::models::{
    AlbumDetails, ArtistDetails, EpisodeDetails, PlaylistDetails, ShowDetails, Track,
    WebTokenStatus,
};
use crate::spotify::error::{SpotifyError, SpotifyResult};
use crate::spotify::http::{parse_error_message, RateLimitGate};
use crate::spotify::internal_pq::{
    check_graphql_errors, is_persisted_query_not_found, persisted_query_body, require_operation,
};
use crate::storage::SecretStore;

/// `SecretStore` key for the optional `sp_dc` web cookie. Never log the value.
pub const WEB_COOKIE_KEY: &str = "spotify.web.sp_dc";
/// Default web-player bundle build shown in request headers.
pub const DEFAULT_WEB_APP_VERSION: &str = "1.3.16.2457.g754b8193fabf";
/// Keymaster client id used by librespot on Linux and as the token bridge identity.
pub const SESSION_KEYMASTER_CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
/// Browser-like user agent used for web-player endpoints.
pub const WEB_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// Bundle cache lifetime (12 hours). A 400/403 token answer refetches it early.
const BUNDLE_CACHE_TTL_SECS: u64 = 12 * 60 * 60;
/// Refresh tokens this long before expiry.
const TOKEN_EXPIRY_SKEW_MS: u64 = 120_000;
/// Do not retry a rejected web cookie on every call; wait this long first.
const USER_TOKEN_FAILURE_COOLDOWN_MS: u64 = 30_000;
/// Client token refresh skew.
const CLIENT_TOKEN_SKEW_MS: u64 = 60_000;
/// HTTP request timeout.
const REQUEST_TIMEOUT_SECS: u64 = 20;
/// Connect timeout.
const CONNECT_TIMEOUT_SECS: u64 = 10;

/// Base URLs for the internal endpoints. Tests override these with a local server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InternalEndpoints {
    /// `https://open.spotify.com`
    pub open_base: String,
    /// `https://api-partner.spotify.com/pathfinder/v2/query`
    pub pathfinder_url: String,
    /// `https://spclient.wg.spotify.com`
    pub spclient_base: String,
    /// `https://guc-spclient.spotify.com` (desktop buddy list host)
    pub buddy_base: String,
    /// `https://clienttoken.spotify.com/v1/clienttoken`
    pub clienttoken_url: String,
    /// `https://image-upload.spotify.com/v4/playlist`
    pub image_upload_url: String,
    /// Folder for cached web-player bundle files. `None` uses the default cache dir.
    pub cache_dir: Option<PathBuf>,
}

impl Default for InternalEndpoints {
    fn default() -> Self {
        Self {
            open_base: "https://open.spotify.com".into(),
            pathfinder_url: "https://api-partner.spotify.com/pathfinder/v2/query".into(),
            spclient_base: "https://spclient.wg.spotify.com".into(),
            buddy_base: "https://guc-spclient.spotify.com".into(),
            clienttoken_url: "https://clienttoken.spotify.com/v1/clienttoken".into(),
            image_upload_url: "https://image-upload.spotify.com/v4/playlist".into(),
            cache_dir: Some(default_internal_cache_dir()),
        }
    }
}

fn env_internal(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
}

impl InternalEndpoints {
    /// Build endpoints from environment overrides. `SPLINE_INTERNAL_BASE`
    /// points every internal service at one local stub. The specific variables
    /// override one service at a time when needed.
    #[must_use]
    pub fn from_env() -> Self {
        let mut endpoints = Self::default();
        if let Some(base) = env_internal("SPLINE_INTERNAL_BASE") {
            endpoints.open_base = base.clone();
            endpoints.pathfinder_url = format!("{base}/pathfinder/v2/query");
            endpoints.spclient_base = base.clone();
            endpoints.buddy_base = base.clone();
            endpoints.clienttoken_url = format!("{base}/v1/clienttoken");
            endpoints.image_upload_url = format!("{base}/v4/playlist");
        }
        if let Some(value) = env_internal("SPLINE_INTERNAL_OPEN_BASE") {
            endpoints.open_base = value;
        }
        if let Some(value) = env_internal("SPLINE_INTERNAL_PATHFINDER_URL") {
            endpoints.pathfinder_url = value;
        }
        if let Some(value) = env_internal("SPLINE_INTERNAL_SPCLIENT_BASE") {
            endpoints.spclient_base = value;
        }
        if let Some(value) = env_internal("SPLINE_INTERNAL_BUDDY_BASE") {
            endpoints.buddy_base = value;
        }
        if let Some(value) = env_internal("SPLINE_INTERNAL_CLIENTTOKEN_URL") {
            endpoints.clienttoken_url = value;
        }
        if let Some(value) = env_internal("SPLINE_INTERNAL_IMAGE_UPLOAD_URL") {
            endpoints.image_upload_url = value;
        }
        endpoints
    }
}

/// Per-host rate-limit gates used by the internal client. A 429 on one host
/// must not block requests to another host.
#[derive(Clone)]
pub struct InternalRateLimitGates {
    pub open: RateLimitGate,
    pub partner: RateLimitGate,
    pub spclient: RateLimitGate,
    /// Desktop buddy-list host (`guc-spclient.spotify.com`).
    pub buddy: RateLimitGate,
    pub clienttoken: RateLimitGate,
    pub image_upload: RateLimitGate,
}

impl Default for InternalRateLimitGates {
    fn default() -> Self {
        Self {
            open: RateLimitGate::for_host("open.spotify.com"),
            partner: RateLimitGate::for_host("api-partner.spotify.com"),
            spclient: RateLimitGate::for_host("spclient.wg.spotify.com"),
            buddy: RateLimitGate::for_host("guc-spclient.spotify.com"),
            clienttoken: RateLimitGate::for_host("clienttoken.spotify.com"),
            image_upload: RateLimitGate::for_host("image-upload.spotify.com"),
        }
    }
}

impl InternalRateLimitGates {
    /// Share one gate across all internal hosts (used by tests).
    #[must_use]
    pub fn shared(gate: RateLimitGate) -> Self {
        Self {
            open: gate.clone(),
            partner: gate.clone(),
            spclient: gate.clone(),
            buddy: gate.clone(),
            clienttoken: gate.clone(),
            image_upload: gate,
        }
    }

    fn all(&self) -> [RateLimitGate; 6] {
        [
            self.open.clone(),
            self.partner.clone(),
            self.spclient.clone(),
            self.buddy.clone(),
            self.clienttoken.clone(),
            self.image_upload.clone(),
        ]
    }
}

/// Default disk folder for the internal bundle cache.
#[must_use]
pub fn default_internal_cache_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SPLINE_INTERNAL_CACHE") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let base = std::env::var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .ok()
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|home| PathBuf::from(home).join(".cache"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("spline").join("internal")
}

/// One obfuscated TOTP secret found in the web-player bundle.
#[derive(Clone, PartialEq, Eq)]
pub struct BundleSecret {
    pub version: u32,
    pub secret: String,
}

impl std::fmt::Debug for BundleSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BundleSecret")
            .field("version", &self.version)
            .field("secret", &"<redacted>")
            .finish()
    }
}

/// First-party tokens from the live librespot session.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionTokens {
    pub bearer: String,
    pub client_token: String,
    pub expires_at_ms: u64,
}

impl std::fmt::Debug for SessionTokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionTokens")
            .field("bearer", &"<redacted>")
            .field("client_token", &"<redacted>")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Synchronous bridge to the live librespot session.
///
/// `cached` must never block. `refresh` may block briefly to fetch a new token.
pub trait SessionTokenProvider: Send + Sync {
    /// True when a connected session can supply first-party tokens.
    fn is_available(&self) -> bool;
    /// Last cached tokens, or `None` when missing or expired.
    fn cached(&self) -> Option<SessionTokens>;
    /// Fetch fresh tokens from the live session.
    fn refresh(&self) -> Option<SessionTokens>;
    /// Drop the cached tokens after an auth failure.
    fn invalidate(&self);
    /// Spotify username of the connected session, when known.
    fn username(&self) -> Option<String> {
        None
    }
    /// Session-backed fallback for track details when pathfinder rejects the session token.
    fn session_track(&self, _id: &str) -> Option<Track> {
        None
    }
    /// Session-backed fallback for album details.
    fn session_album_details(&self, _id: &str) -> Option<AlbumDetails> {
        None
    }
    /// Session-backed fallback for artist details.
    fn session_artist_details(&self, _id: &str) -> Option<ArtistDetails> {
        None
    }
    /// Session-backed fallback for show details.
    fn session_show_details(&self, _id: &str) -> Option<ShowDetails> {
        None
    }
    /// Session-backed fallback for episode details.
    fn session_episode(&self, _id: &str) -> Option<EpisodeDetails> {
        None
    }
    /// Session-backed fallback for playlist details.
    fn session_playlist_details(&self, _id: &str, _me_id: &str) -> Option<PlaylistDetails> {
        None
    }
}

/// An access token from the web-player token endpoint. `Debug` hides the token.
#[derive(Clone, PartialEq, Eq)]
pub struct WebToken {
    pub access_token: String,
    pub client_id: String,
    pub expires_at_ms: u64,
    pub is_anonymous: bool,
    /// Real first-party client token supplied by the live librespot session.
    pub client_token: Option<String>,
}

impl std::fmt::Debug for WebToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebToken")
            .field("access_token", &"<redacted>")
            .field("client_id", &self.client_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("is_anonymous", &self.is_anonymous)
            .field(
                "client_token",
                &self.client_token.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl WebToken {
    fn is_fresh(&self, now_ms: u64) -> bool {
        now_ms.saturating_add(TOKEN_EXPIRY_SKEW_MS) < self.expires_at_ms
    }
}

#[derive(Clone, Debug)]
struct BundleCacheEntry {
    version: u32,
    secret: String,
    fetched_at: u64,
    bundle_url: String,
    app_version: String,
}

#[derive(Clone, Debug)]
struct ClientTokenEntry {
    client_id: String,
    token: String,
    refresh_after_ms: u64,
}

#[derive(Debug, Default)]
struct InternalState {
    anon_token: Option<WebToken>,
    user_token: Option<WebToken>,
    user_token_failed_until_ms: u64,
    client_token: Option<ClientTokenEntry>,
    bundle: Option<BundleCacheEntry>,
    user_name: Option<String>,
    device_id: String,
}

impl InternalState {
    fn ensure_device_id(&mut self) -> String {
        if self.device_id.len() != 32 {
            self.device_id = random_hex_32();
        }
        self.device_id.clone()
    }
}

#[derive(Serialize, Deserialize)]
struct BundleMeta {
    url: String,
    version: u32,
    fetched_at: u64,
    #[serde(default)]
    app_version: Option<String>,
}

/// Blocking internal API client with token management and caches.
pub struct InternalClient {
    endpoints: InternalEndpoints,
    http: Client,
    store: Arc<dyn SecretStore>,
    state: Mutex<InternalState>,
    gates: InternalRateLimitGates,
    session_tokens: Option<Arc<dyn SessionTokenProvider>>,
}

impl std::fmt::Debug for InternalClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InternalClient")
            .field("endpoints", &self.endpoints)
            .finish_non_exhaustive()
    }
}

impl InternalClient {
    /// Build a client for production Spotify with the default bundle cache dir.
    #[must_use]
    pub fn new(store: Arc<dyn SecretStore>) -> Self {
        Self::with_endpoints(InternalEndpoints::from_env(), store)
    }

    /// Build a client with explicit endpoints (also used by tests).
    #[must_use]
    pub fn with_endpoints(endpoints: InternalEndpoints, store: Arc<dyn SecretStore>) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
            .user_agent(WEB_USER_AGENT)
            .use_rustls_tls()
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            endpoints,
            http,
            store,
            state: Mutex::new(InternalState::default()),
            gates: InternalRateLimitGates::default(),
            session_tokens: None,
        }
    }

    /// Attach the live librespot session token bridge. Normal operation uses
    /// the first-party session tokens when no `sp_dc` web cookie is set.
    #[must_use]
    pub fn with_session_tokens(mut self, provider: Arc<dyn SessionTokenProvider>) -> Self {
        self.session_tokens = Some(provider);
        self
    }

    /// True when a librespot session token bridge is attached.
    #[must_use]
    pub fn has_session_source(&self) -> bool {
        self.session_tokens.is_some()
    }

    /// Attached session token provider, when present.
    #[must_use]
    pub fn session_provider(&self) -> Option<Arc<dyn SessionTokenProvider>> {
        self.session_tokens.clone()
    }

    /// True when user-scoped internal calls can use a web cookie or a live
    /// librespot session.
    #[must_use]
    pub fn has_user_access(&self) -> bool {
        self.has_web_cookie()
            || self
                .session_tokens
                .as_ref()
                .is_some_and(|p| p.is_available())
    }

    fn session_web_token(tokens: SessionTokens) -> Option<WebToken> {
        if tokens.bearer.trim().is_empty() || tokens.client_token.trim().is_empty() {
            return None;
        }
        let now = unix_now_ms();
        let expires = if tokens.expires_at_ms > now {
            tokens.expires_at_ms
        } else {
            now.saturating_add(300_000)
        };
        Some(WebToken {
            access_token: tokens.bearer,
            client_id: SESSION_KEYMASTER_CLIENT_ID.into(),
            expires_at_ms: expires,
            is_anonymous: false,
            client_token: Some(tokens.client_token),
        })
    }

    fn session_token(&self) -> Option<WebToken> {
        let provider = self.session_tokens.as_ref()?;
        let tokens = provider.cached().or_else(|| provider.refresh())?;
        Self::session_web_token(tokens)
    }

    fn cached_session_token(&self) -> Option<WebToken> {
        let provider = self.session_tokens.as_ref()?;
        let tokens = provider.cached()?;
        Self::session_web_token(tokens)
    }

    fn cached_cookie_user_token(&self) -> Option<WebToken> {
        let now = unix_now_ms();
        let st = self.state();
        st.user_token
            .as_ref()
            .filter(|token| !token.is_anonymous && token.is_fresh(now))
            .cloned()
    }

    /// Return a user token only from caches or a synchronous session cache.
    /// This never mints an `sp_dc` token and never starts network work.
    #[must_use]
    pub fn cached_user_token(&self) -> Option<WebToken> {
        if let Some(token) = self.cached_session_token() {
            return Some(token);
        }
        self.cached_cookie_user_token()
    }

    fn has_session_token(&self) -> bool {
        self.session_tokens
            .as_ref()
            .is_some_and(|p| p.is_available())
    }

    /// True when the live session bridge is ready to supply tokens.
    #[must_use]
    pub fn session_ready(&self) -> bool {
        self.has_session_token()
    }

    /// Use one explicit rate-limit gate for all internal hosts (tests or
    /// shared backend override).
    #[must_use]
    pub fn with_rate_limit_gate(mut self, gate: RateLimitGate) -> Self {
        self.gates = InternalRateLimitGates::shared(gate);
        self
    }

    /// Use explicit per-host rate-limit gates.
    #[must_use]
    pub fn with_rate_limit_gates(mut self, gates: InternalRateLimitGates) -> Self {
        self.gates = gates;
        self
    }

    #[must_use]
    pub fn endpoints(&self) -> &InternalEndpoints {
        &self.endpoints
    }

    /// Shared rate-limit gate for pathfinder (compatibility handle).
    #[must_use]
    pub fn rate_limit_gate(&self) -> RateLimitGate {
        self.gates.partner.clone()
    }

    /// All internal per-host rate-limit gates.
    #[must_use]
    pub fn rate_limit_gates(&self) -> Vec<RateLimitGate> {
        self.gates.all().to_vec()
    }

    /// Gate for spclient requests.
    #[must_use]
    pub fn spclient_gate(&self) -> RateLimitGate {
        self.gates.spclient.clone()
    }

    /// True when any internal host is under a rate-limit hold.
    #[must_use]
    pub fn rate_limit_hold(&self) -> bool {
        self.gates.all().iter().any(RateLimitGate::is_hold)
    }

    /// Maximum countdown seconds across all internal host holds.
    #[must_use]
    pub fn rate_limit_remaining_secs(&self) -> u64 {
        self.gates
            .all()
            .iter()
            .map(RateLimitGate::retry_after_secs)
            .max()
            .unwrap_or(0)
    }

    /// Send one manual retry probe to every internal host gate that may have
    /// finished its countdown. Returns the maximum remaining seconds.
    pub fn begin_manual_retry_all(&self) -> u64 {
        let mut wait = 0;
        for gate in self.gates.all() {
            if let Err(SpotifyError::RateLimited {
                retry_after_secs, ..
            }) = gate.begin_manual_retry()
            {
                wait = wait.max(retry_after_secs);
            }
        }
        wait
    }

    fn state(&self) -> MutexGuard<'_, InternalState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// True when the secret store holds a non-empty `sp_dc` cookie.
    #[must_use]
    pub fn has_web_cookie(&self) -> bool {
        self.store
            .get(WEB_COOKIE_KEY)
            .ok()
            .flatten()
            .is_some_and(|value| !value.is_empty())
    }

    fn web_cookie(&self) -> Option<String> {
        self.store
            .get(WEB_COOKIE_KEY)
            .ok()
            .flatten()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    /// Save the `sp_dc` cookie in the [`SecretStore`]. `None` clears it.
    ///
    /// Accepts either the bare cookie value or text that contains `sp_dc=...`
    /// (for example a copied browser cookie header). The value is never logged.
    pub fn set_web_cookie(&self, cookie: Option<&str>) -> SpotifyResult<()> {
        match cookie {
            None => self.clear_web_cookie(),
            Some(raw) => {
                let cleaned = normalize_sp_dc(raw)?;
                self.store.set(WEB_COOKIE_KEY, &cleaned).map_err(|err| {
                    SpotifyError::Auth(format!("could not save sp_dc cookie: {err}"))
                })?;
                let mut st = self.state();
                st.user_token = None;
                st.user_name = None;
                st.user_token_failed_until_ms = 0;
                Ok(())
            }
        }
    }

    /// Remove the stored `sp_dc` cookie and the cached user token.
    pub fn clear_web_cookie(&self) -> SpotifyResult<()> {
        self.store
            .delete(WEB_COOKIE_KEY)
            .map_err(|err| SpotifyError::Auth(format!("could not clear sp_dc cookie: {err}")))?;
        let mut st = self.state();
        st.user_token = None;
        st.user_name = None;
        st.user_token_failed_until_ms = 0;
        Ok(())
    }

    /// Best-effort web token status for Settings > Account. May mint a token.
    /// A live session source never mints an anonymous token.
    #[must_use]
    pub fn web_token_status(&self) -> WebTokenStatus {
        if self.session_tokens.is_some() {
            if self.session_token().is_some() {
                return WebTokenStatus::User {
                    name: self.session_username(),
                };
            }
            if let Some(cookie) = self.web_cookie() {
                if self.cookie_user_token(&cookie).is_ok() {
                    return WebTokenStatus::User {
                        name: self.user_display_name(),
                    };
                }
            }
            return WebTokenStatus::Missing;
        }
        if self.has_web_cookie() && self.user_token().is_ok() {
            let name = self.user_display_name();
            return WebTokenStatus::User { name };
        }
        if self.anonymous_token().is_ok() {
            WebTokenStatus::Anonymous
        } else {
            WebTokenStatus::Missing
        }
    }

    /// Cached web token status. Never performs network I/O.
    #[must_use]
    pub fn cached_web_token_status(&self) -> WebTokenStatus {
        let now = unix_now_ms();
        if self.session_tokens.is_some() {
            let ready = self
                .session_tokens
                .as_ref()
                .is_some_and(|provider| provider.cached().is_some());
            if ready {
                return WebTokenStatus::User {
                    name: self.session_username(),
                };
            }
            if self.cached_cookie_user_token().is_some() {
                let st = self.state();
                return WebTokenStatus::User {
                    name: st.user_name.clone(),
                };
            }
            return WebTokenStatus::Missing;
        }
        if self.has_web_cookie() {
            let st = self.state();
            let has_user = st
                .user_token
                .as_ref()
                .is_some_and(|token| !token.is_anonymous && token.is_fresh(now));
            if has_user {
                return WebTokenStatus::User {
                    name: st.user_name.clone(),
                };
            }
        }
        let st = self.state();
        if st
            .anon_token
            .as_ref()
            .is_some_and(|token| token.is_anonymous && token.is_fresh(now))
        {
            WebTokenStatus::Anonymous
        } else {
            WebTokenStatus::Missing
        }
    }

    fn user_display_name(&self) -> Option<String> {
        {
            let st = self.state();
            if let Some(name) = st.user_name.clone() {
                return Some(name);
            }
        }
        let value = self
            .persisted_query("profileAttributes", json!({}), true)
            .ok()?;
        let name = value
            .pointer("/data/me/profile/name")
            .and_then(Value::as_str)
            .or_else(|| {
                value
                    .pointer("/data/me/profile/username")
                    .and_then(Value::as_str)
            })?
            .to_string();
        let mut st = self.state();
        st.user_name = Some(name.clone());
        Some(name)
    }

    /// Return a valid user web token. The live librespot session is always
    /// tried first; the stored `sp_dc` cookie is the fallback.
    ///
    /// A rejected cookie enters a short failure cooldown so search and other
    /// callers do not mint again on every request. A live session token is
    /// still used during that cooldown.
    pub fn user_token(&self) -> SpotifyResult<WebToken> {
        if let Some(token) = self.session_token() {
            return Ok(token);
        }
        if let Some(cookie) = self.web_cookie() {
            return self.cookie_user_token(&cookie);
        }
        if self.session_tokens.is_some() {
            return Err(SpotifyError::Auth(
                "The Spotify player session is not ready yet. Wait for the player to connect and try again.".into(),
            ));
        }
        Err(SpotifyError::Auth(user_token_hint()))
    }

    fn cookie_user_token(&self, cookie: &str) -> SpotifyResult<WebToken> {
        let now = unix_now_ms();
        {
            let st = self.state();
            if let Some(tok) = st
                .user_token
                .as_ref()
                .filter(|t| !t.is_anonymous && t.is_fresh(now))
            {
                return Ok(tok.clone());
            }
            if now < st.user_token_failed_until_ms {
                drop(st);
                if let Some(session) = self.session_token() {
                    return Ok(session);
                }
                return Err(SpotifyError::Auth(
                    "Spotify rejected the stored sp_dc cookie recently. Wait a moment or paste a fresh sp_dc cookie in Settings > Account > Advanced account.".into(),
                ));
            }
        }
        let tok = match self.mint_with_bundle_retry(Some(cookie)) {
            Ok(tok) => tok,
            Err(err) => {
                if !matches!(err, SpotifyError::RateLimited { .. }) {
                    self.state().user_token_failed_until_ms =
                        unix_now_ms().saturating_add(USER_TOKEN_FAILURE_COOLDOWN_MS);
                }
                if let Some(session) = self.session_token() {
                    return Ok(session);
                }
                return Err(err);
            }
        };
        if tok.is_anonymous {
            self.state().user_token_failed_until_ms =
                unix_now_ms().saturating_add(USER_TOKEN_FAILURE_COOLDOWN_MS);
            return Err(SpotifyError::Auth(
                "Spotify did not accept the stored sp_dc cookie. Copy a fresh sp_dc cookie from open.spotify.com in your browser and save it again in Settings > Account > Advanced account.".into(),
            ));
        }
        let mut st = self.state();
        st.user_token = Some(tok.clone());
        st.user_token_failed_until_ms = 0;
        Ok(tok)
    }

    /// Return the user web token when an `sp_dc` cookie is configured and accepted.
    /// Returns `None` without minting an anonymous token.
    #[must_use]
    pub fn optional_user_token(&self) -> Option<WebToken> {
        self.user_token().ok()
    }

    /// Return the anonymous web-player token.
    pub fn anonymous_token(&self) -> SpotifyResult<WebToken> {
        let now = unix_now_ms();
        {
            let st = self.state();
            if let Some(tok) = st
                .anon_token
                .as_ref()
                .filter(|t| t.is_anonymous && t.is_fresh(now))
            {
                return Ok(tok.clone());
            }
        }
        let tok = self.mint_with_bundle_retry(None)?;
        self.state().anon_token = Some(tok.clone());
        Ok(tok)
    }

    /// Return a token; `require_user` demands a user token. The live session
    /// is tried first, then a valid `sp_dc` cookie, then anonymous if allowed.
    pub fn token(&self, require_user: bool) -> SpotifyResult<WebToken> {
        if require_user {
            return self.user_token();
        }
        if let Some(tok) = self.session_token() {
            return Ok(tok);
        }
        if let Some(cookie) = self.web_cookie() {
            if let Ok(tok) = self.cookie_user_token(&cookie) {
                return Ok(tok);
            }
        }
        if self.session_tokens.is_some() {
            return Err(SpotifyError::Auth(
                "The Spotify player session is not ready yet. Wait for the player to connect."
                    .into(),
            ));
        }
        self.anonymous_token()
    }

    fn mint_token_once(&self, cookie: Option<&str>, force_bundle: bool) -> SpotifyResult<WebToken> {
        let bundle = self.ensure_bundle(force_bundle)?;
        let server_time = self.fetch_server_time().unwrap_or_else(unix_now_secs);
        let key = derive_totp_key(&bundle.secret)?;
        let code = totp_code(&key, server_time);
        let (access, client_id, expires, is_anonymous) =
            self.request_web_token(cookie, &bundle, &code)?;
        if cookie.is_some() && is_anonymous {
            return Err(SpotifyError::Auth(
                "Spotify returned an anonymous token for the stored sp_dc cookie. Copy a fresh sp_dc cookie from open.spotify.com and save it again.".into(),
            ));
        }
        Ok(WebToken {
            access_token: access,
            client_id,
            expires_at_ms: expires,
            is_anonymous,
            client_token: None,
        })
    }

    #[allow(clippy::type_complexity)]
    fn request_web_token(
        &self,
        cookie: Option<&str>,
        bundle: &BundleCacheEntry,
        code: &str,
    ) -> SpotifyResult<(String, String, u64, bool)> {
        let (primary_path, primary_params, fallback) = match cookie {
            Some(_) => (
                "/api/token",
                format!(
                    "reason=transport&productType=web_player&totp={code}&totpServer={code}&totpVer={}",
                    bundle.version
                ),
                Some(format!(
                    "/get_access_token?reason=transport&productType=web_player&totp={code}&totpServer={code}&totpVer={}",
                    bundle.version
                )),
            ),
            None => (
                "/api/token",
                format!(
                    "reason=init&productType=web-player&totp={code}&totpServer={code}&totpVer={}",
                    bundle.version
                ),
                None,
            ),
        };
        let primary = format!(
            "{}{primary_path}?{primary_params}",
            self.endpoints.open_base
        );
        let mut result = self.get_token_json(&primary, cookie);
        if let Err(SpotifyError::Api { status, .. }) = &result {
            if let Some(fallback_path) = fallback {
                if *status == 400 {
                    let url = format!("{}{fallback_path}", self.endpoints.open_base);
                    result = self.get_token_json(&url, cookie);
                }
            }
        }
        let value = result?;
        let access = value
            .get("accessToken")
            .or_else(|| value.get("access_token"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| SpotifyError::Parse("web token response has no accessToken".into()))?;
        let client_id = value
            .get("clientId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let expires = value
            .get("accessTokenExpirationTimestampMs")
            .and_then(Value::as_u64)
            .unwrap_or_else(|| unix_now_ms() + 45 * 60 * 1000);
        let is_anonymous = value
            .get("isAnonymous")
            .and_then(Value::as_bool)
            .unwrap_or(cookie.is_none());
        Ok((access.to_string(), client_id, expires, is_anonymous))
    }

    fn get_token_json(&self, url: &str, cookie: Option<&str>) -> SpotifyResult<Value> {
        let gate = self.gates.open.clone();
        gate.wait_or_rate_limited()?;
        let host = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "open.spotify.com".into());
        let log_path = Url::parse(url)
            .ok()
            .map_or_else(|| "/api/token".into(), |u| u.path().to_string());
        let mut builder = self
            .http
            .get(url)
            .header(ACCEPT, "application/json")
            .header("app-platform", "WebPlayer")
            .header("spotify-app-version", DEFAULT_WEB_APP_VERSION)
            .header("origin", "https://open.spotify.com")
            .header("referer", "https://open.spotify.com/")
            .header("accept-language", "en");
        if let Some(cookie) = cookie {
            builder = builder.header(COOKIE, format!("sp_dc={cookie}"));
        }
        let response = builder.send().map_err(|e| {
            SpotifyError::Transport(format!("web token request failed: {}", short_error(&e)))
        })?;
        let status = response.status().as_u16();
        let retry_after_header = retry_after_secs(response.headers().get("retry-after"));
        let text = response
            .text()
            .map_err(|e| SpotifyError::Transport(format!("web token read failed: {e}")))?;
        if status != 429 {
            gate.record_success();
        }
        crate::spotify::http::log_http_request(&host, "GET", &log_path, status, retry_after_header);
        if !(200..300).contains(&status) {
            if status == 429 {
                let retry_after = retry_after_header.unwrap_or(5);
                let wait_secs = gate.arm(retry_after);
                crate::spotify::http::log_rate_limit("internal token", retry_after, wait_secs);
                return Err(SpotifyError::RateLimited {
                    status,
                    retry_after_secs: if wait_secs > 0 {
                        wait_secs
                    } else {
                        retry_after
                    },
                });
            }
            if status == 401 || status == 403 {
                return Err(SpotifyError::Api {
                    status,
                    message: "Spotify refused the web token request (blocked or invalid cookie)"
                        .into(),
                });
            }
            return Err(SpotifyError::Api {
                status,
                message: "Spotify rejected the web token request".into(),
            });
        }
        serde_json::from_str(&text)
            .map_err(|e| SpotifyError::Parse(format!("web token response: {e}")))
    }

    fn ensure_bundle(&self, force: bool) -> SpotifyResult<BundleCacheEntry> {
        let now = unix_now_secs();
        if !force {
            let st = self.state();
            if let Some(bundle) = st.bundle.as_ref() {
                if now.saturating_sub(bundle.fetched_at) < BUNDLE_CACHE_TTL_SECS {
                    return Ok(bundle.clone());
                }
            }
        }
        if let Some(bundle) = self.load_disk_bundle(force) {
            let mut st = self.state();
            st.bundle = Some(bundle.clone());
            return Ok(bundle);
        }
        let (bundle, js) = self.fetch_live_bundle()?;
        self.save_disk_bundle(&bundle, Some(&js));
        let mut st = self.state();
        st.bundle = Some(bundle.clone());
        Ok(bundle)
    }

    fn cache_dir(&self) -> PathBuf {
        self.endpoints
            .cache_dir
            .clone()
            .unwrap_or_else(default_internal_cache_dir)
    }

    fn load_disk_bundle(&self, force: bool) -> Option<BundleCacheEntry> {
        if force {
            return None;
        }
        let dir = self.cache_dir();
        let meta_raw = fs::read_to_string(dir.join("bundle-meta.json")).ok()?;
        let meta: BundleMeta = serde_json::from_str(&meta_raw).ok()?;
        let now = unix_now_secs();
        if now.saturating_sub(meta.fetched_at) >= BUNDLE_CACHE_TTL_SECS {
            return None;
        }
        let bundle_js = fs::read_to_string(dir.join("web-player.js")).ok()?;
        let secrets = parse_bundle_secrets(&bundle_js);
        let best = secrets.into_iter().max_by_key(|s| s.version)?;
        Some(BundleCacheEntry {
            version: best.version,
            secret: best.secret,
            fetched_at: meta.fetched_at,
            bundle_url: meta.url,
            app_version: meta
                .app_version
                .unwrap_or_else(|| DEFAULT_WEB_APP_VERSION.to_string()),
        })
    }

    fn save_disk_bundle(&self, bundle: &BundleCacheEntry, js: Option<&str>) {
        let dir = self.cache_dir();
        if fs::create_dir_all(&dir).is_err() {
            return;
        }
        if let Some(text) = js {
            let _ = fs::write(dir.join("web-player.js"), text);
        }
        let meta = BundleMeta {
            url: bundle.bundle_url.clone(),
            version: bundle.version,
            fetched_at: bundle.fetched_at,
            app_version: Some(bundle.app_version.clone()),
        };
        if let Ok(json) = serde_json::to_string(&meta) {
            let _ = fs::write(dir.join("bundle-meta.json"), json);
        }
    }

    fn fetch_live_bundle(&self) -> SpotifyResult<(BundleCacheEntry, String)> {
        let home_url = format!("{}/", self.endpoints.open_base);
        let html = self.open_get_text(&home_url).map_err(|e| match e {
            SpotifyError::RateLimited { .. } => e,
            other => SpotifyError::Transport(format!("open.spotify.com fetch failed: {other}")),
        })?;
        let bundle_url =
            extract_main_bundle_url(&html, &self.endpoints.open_base).ok_or_else(|| {
                SpotifyError::Parse("open.spotify.com HTML has no web-player bundle URL".into())
            })?;
        let bundle_js = self.open_get_text(&bundle_url).map_err(|e| match e {
            SpotifyError::RateLimited { .. } => e,
            other => SpotifyError::Transport(format!("web-player bundle download failed: {other}")),
        })?;
        let secrets = parse_bundle_secrets(&bundle_js);
        let best = secrets
            .into_iter()
            .max_by_key(|s| s.version)
            .ok_or_else(|| SpotifyError::Parse("web-player bundle has no TOTP secret".into()))?;
        let app_version =
            extract_app_version(&bundle_js).unwrap_or_else(|| DEFAULT_WEB_APP_VERSION.to_string());
        let entry = BundleCacheEntry {
            version: best.version,
            secret: best.secret,
            fetched_at: unix_now_secs(),
            bundle_url,
            app_version,
        };
        Ok((entry, bundle_js))
    }

    fn open_get_text(&self, url: &str) -> SpotifyResult<String> {
        let gate = self.gates.open.clone();
        gate.wait_or_rate_limited()?;
        let host = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "open.spotify.com".into());
        let log_path = Url::parse(url)
            .ok()
            .map_or_else(|| "/".into(), |u| u.path().to_string());
        let response = self
            .http
            .get(url)
            .header(
                ACCEPT,
                "text/html,application/xhtml+xml,application/json;q=0.9,*/*;q=0.8",
            )
            .header("accept-language", "en")
            .send()
            .map_err(|e| SpotifyError::Transport(short_error(&e)))?;
        let status = response.status();
        let retry_after_hdr = retry_after_secs(response.headers().get("retry-after"));
        crate::spotify::http::log_http_request(
            &host,
            "GET",
            &log_path,
            status.as_u16(),
            retry_after_hdr,
        );
        if status.as_u16() == 429 {
            let retry_after = retry_after_hdr.unwrap_or(5);
            let wait_secs = gate.arm(retry_after);
            crate::spotify::http::log_rate_limit("internal bundle", retry_after, wait_secs);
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
        if !status.is_success() {
            return Err(SpotifyError::Api {
                status: status.as_u16(),
                message: format!("open.spotify.com returned HTTP {}", status.as_u16()),
            });
        }
        response
            .text()
            .map_err(|e| SpotifyError::Transport(short_error(&e)))
    }

    fn fetch_server_time(&self) -> Option<u64> {
        let gate = self.gates.open.clone();
        if gate.wait_or_rate_limited().is_err() {
            return None;
        }
        let url = format!("{}/api/server-time", self.endpoints.open_base);
        let response = self
            .http
            .get(&url)
            .header(ACCEPT, "application/json")
            .header("app-platform", "WebPlayer")
            .header("referer", "https://open.spotify.com/")
            .send()
            .ok()?;
        let server_time_retry = retry_after_secs(response.headers().get("retry-after"));
        crate::spotify::http::log_http_request(
            "open.spotify.com",
            "GET",
            "/api/server-time",
            response.status().as_u16(),
            server_time_retry,
        );
        if response.status().as_u16() == 429 {
            let retry_after = server_time_retry.unwrap_or(5);
            let wait_secs = gate.arm(retry_after);
            crate::spotify::http::log_rate_limit("internal server-time", retry_after, wait_secs);
            return None;
        }
        gate.record_success();
        let value: Value = response.error_for_status().ok()?.json().ok()?;
        value.get("serverTime").and_then(Value::as_u64)
    }

    fn client_token(&self, token: &WebToken) -> Option<String> {
        if let Some(client_token) = token.client_token.as_deref() {
            let trimmed = client_token.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        if !is_valid_web_client_id(&token.client_id) {
            return None;
        }
        let gate = self.gates.clienttoken.clone();
        if gate.wait_or_rate_limited().is_err() {
            return None;
        }
        let now = unix_now_ms();
        {
            let st = self.state();
            if let Some(entry) = st.client_token.as_ref() {
                if entry.client_id == token.client_id
                    && now + CLIENT_TOKEN_SKEW_MS < entry.refresh_after_ms
                {
                    return Some(entry.token.clone());
                }
            }
        }
        let app_version = self.state().bundle.as_ref().map_or_else(
            || DEFAULT_WEB_APP_VERSION.to_string(),
            |b| b.app_version.clone(),
        );
        let device_id = {
            let mut st = self.state();
            st.ensure_device_id()
        };
        let body = json!({
            "client_data": {
                "client_version": app_version,
                "client_id": token.client_id,
                "js_sdk_data": {
                    "device_brand": "unknown",
                    "device_model": "unknown",
                    "os": "Linux",
                    "os_version": "unknown",
                    "device_id": device_id,
                    "device_type": "computer"
                }
            }
        });
        let response = self
            .http
            .post(&self.endpoints.clienttoken_url)
            .header(ACCEPT, "application/json")
            .header(CONTENT_TYPE, "application/json")
            .header("origin", "https://open.spotify.com")
            .header("referer", "https://open.spotify.com/")
            .json(&body)
            .send()
            .ok()?;
        let ct_retry = retry_after_secs(response.headers().get("retry-after"));
        crate::spotify::http::log_http_request(
            "clienttoken.spotify.com",
            "POST",
            "/v1/clienttoken",
            response.status().as_u16(),
            ct_retry,
        );
        if response.status().as_u16() == 429 {
            let retry_after = ct_retry.unwrap_or(5);
            let wait_secs = gate.arm(retry_after);
            crate::spotify::http::log_rate_limit("internal client-token", retry_after, wait_secs);
            return None;
        }
        gate.record_success();
        if !response.status().is_success() {
            return None;
        }
        let value: Value = response.json().ok()?;
        if value.get("error").is_some() {
            return None;
        }
        let granted = value.get("granted_token")?;
        let token_str = granted
            .get("token")
            .and_then(Value::as_str)?
            .trim()
            .to_string();
        if token_str.is_empty() {
            return None;
        }
        let refresh_after = granted
            .get("refreshAfterTimestampMs")
            .and_then(Value::as_u64)
            .unwrap_or_else(|| now + 60 * 60 * 1000);
        let mut st = self.state();
        st.client_token = Some(ClientTokenEntry {
            client_id: token.client_id.clone(),
            token: token_str.clone(),
            refresh_after_ms: refresh_after,
        });
        Some(token_str)
    }

    fn clear_tokens(&self, require_user: bool) {
        let mut st = self.state();
        if require_user {
            st.user_token = None;
        } else {
            st.anon_token = None;
            st.user_token = None;
            st.client_token = None;
        }
    }

    fn base_headers(
        &self,
        builder: RequestBuilder,
        token: &WebToken,
        accept: &str,
    ) -> RequestBuilder {
        let app_version = self.state().bundle.as_ref().map_or_else(
            || DEFAULT_WEB_APP_VERSION.to_string(),
            |b| b.app_version.clone(),
        );
        let mut builder = builder
            .header(ACCEPT, accept)
            .header("authorization", format!("Bearer {}", token.access_token))
            .header("app-platform", "WebPlayer")
            .header("spotify-app-version", app_version)
            .header("origin", "https://open.spotify.com")
            .header("referer", "https://open.spotify.com/")
            .header("accept-language", "en")
            .header(
                "sec-ch-ua",
                "\"Chromium\";v=\"131\", \"Not_A Brand\";v=\"24\"",
            )
            .header("sec-ch-ua-mobile", "?0")
            .header("sec-ch-ua-platform", "\"Linux\"");
        if let Some(client_token) = self.client_token(token) {
            builder = builder.header("client-token", client_token);
        }
        builder
    }

    #[allow(clippy::too_many_lines)]
    fn send_authorized(
        &self,
        gate: RateLimitGate,
        method: Method,
        url: &str,
        require_user: bool,
        accept: &str,
        content_type: Option<&str>,
        body: Option<Vec<u8>>,
    ) -> SpotifyResult<(u16, Vec<u8>, Option<u64>)> {
        let mut auth_retried = false;
        let mut rate_retried = false;
        loop {
            gate.wait_or_rate_limited()?;
            let token = self.token(require_user)?;
            let mut builder = self.http.request(method.clone(), url);
            builder = self.base_headers(builder, &token, accept);
            if let Some(ct) = content_type {
                builder = builder.header(CONTENT_TYPE, ct);
            }
            if let Some(bytes) = body.clone() {
                builder = builder.body(bytes);
            }
            let response = {
                let _permit = crate::spotify::http::RequestPermit::acquire();
                builder.send().map_err(|e| {
                    SpotifyError::Transport(format!("internal request failed: {}", short_error(&e)))
                })?
            };
            let status = response.status().as_u16();
            let retry_hdr = retry_after_secs(response.headers().get("retry-after"));
            let parsed = Url::parse(url).ok();
            let host = parsed
                .as_ref()
                .and_then(|u| u.host_str())
                .unwrap_or("internal.spotify.com");
            let log_path = parsed
                .as_ref()
                .map_or_else(|| "/".to_string(), |u| u.path().to_string());
            crate::spotify::http::log_http_request(
                host,
                method.as_str(),
                &log_path,
                status,
                retry_hdr,
            );
            if status != 429 {
                gate.record_success();
            }
            if status == 401 && !auth_retried {
                auth_retried = true;
                self.clear_tokens(require_user);
                if let Some(provider) = self.session_tokens.as_ref() {
                    provider.invalidate();
                }
                continue;
            }
            if status == 429 {
                let wait = retry_hdr.unwrap_or(1);
                if !rate_retried && wait <= 1 {
                    rate_retried = true;
                    if wait > 0 {
                        std::thread::sleep(Duration::from_secs(wait));
                    }
                    continue;
                }
                let wait_secs = gate.arm(wait);
                crate::spotify::http::log_rate_limit("internal request", wait, wait_secs);
                return Err(SpotifyError::RateLimited {
                    status,
                    retry_after_secs: if wait_secs > 0 { wait_secs } else { wait },
                });
            }
            let retry_after = retry_after_secs(response.headers().get("retry-after"));
            let bytes = response.bytes().map_err(|e| {
                SpotifyError::Transport(format!("internal response read failed: {e}"))
            })?;
            return Ok((status, bytes.to_vec(), retry_after));
        }
    }

    fn parse_json_response(
        op: &str,
        status: u16,
        bytes: &[u8],
        retry_after: Option<u64>,
    ) -> SpotifyResult<Value> {
        let text = String::from_utf8_lossy(bytes);
        if !(200..300).contains(&status) {
            let message = parse_error_message(&text).unwrap_or_else(|| {
                if text.trim().is_empty() {
                    "request refused or returned no body".to_string()
                } else {
                    text.chars().take(160).collect::<String>()
                }
            });
            if status == 401 {
                return Err(SpotifyError::Auth(format!("{op}: {message}")));
            }
            if status == 429 {
                return Err(SpotifyError::RateLimited {
                    status,
                    retry_after_secs: retry_after.unwrap_or(1),
                });
            }
            if status == 403 {
                return Err(SpotifyError::Api {
                    status,
                    message: format!(
                        "{op}: Spotify refused the internal request (HTTP 403). \
                         Internal features may be blocked on this network: {message}"
                    ),
                });
            }
            return Err(SpotifyError::Api {
                status,
                message: format!("{op}: {message}"),
            });
        }
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&text).map_err(|e| SpotifyError::Parse(format!("{op}: {e}")))
    }

    /// Call a persisted query by operation name. `require_user` demands the user token.
    pub fn persisted_query(
        &self,
        operation_name: &str,
        variables: Value,
        require_user: bool,
    ) -> SpotifyResult<Value> {
        let op = require_operation(operation_name)?;
        let body = persisted_query_body(op.name, op.hash, &variables);
        let bytes = serde_json::to_vec(&body)
            .map_err(|e| SpotifyError::Parse(format!("persisted query body: {e}")))?;
        let (status, raw, retry_after) = self.send_authorized(
            self.gates.partner.clone(),
            Method::POST,
            &self.endpoints.pathfinder_url,
            require_user,
            "application/json",
            Some("application/json"),
            Some(bytes),
        )?;
        let value = Self::parse_json_response(op.name, status, &raw, retry_after)?;
        if is_persisted_query_not_found(&value) {
            check_graphql_errors(op.name, &value)?;
        }
        check_graphql_errors(op.name, &value)?;
        Ok(value)
    }

    /// GET JSON from spclient (path relative to the spclient base).
    pub fn spclient_get_json(
        &self,
        path: &str,
        query: &[(&str, String)],
        require_user: bool,
    ) -> SpotifyResult<Value> {
        let url = build_url(&self.endpoints.spclient_base, path, query)?;
        let (status, raw, retry_after) = self.send_authorized(
            self.gates.spclient.clone(),
            Method::GET,
            url.as_str(),
            require_user,
            "application/json",
            None,
            None,
        )?;
        Self::parse_json_response("spclient GET", status, &raw, retry_after)
    }

    /// POST JSON to spclient.
    pub fn spclient_post_json(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: &Value,
        require_user: bool,
    ) -> SpotifyResult<Value> {
        let url = build_url(&self.endpoints.spclient_base, path, query)?;
        let bytes = serde_json::to_vec(body)
            .map_err(|e| SpotifyError::Parse(format!("spclient body: {e}")))?;
        let (status, raw, retry_after) = self.send_authorized(
            self.gates.spclient.clone(),
            Method::POST,
            url.as_str(),
            require_user,
            "application/json",
            Some("application/json"),
            Some(bytes),
        )?;
        Self::parse_json_response("spclient POST", status, &raw, retry_after)
    }

    /// PUT JSON to spclient.
    pub fn spclient_put_json(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: &Value,
        require_user: bool,
    ) -> SpotifyResult<Value> {
        let url = build_url(&self.endpoints.spclient_base, path, query)?;
        let bytes = serde_json::to_vec(body)
            .map_err(|e| SpotifyError::Parse(format!("spclient body: {e}")))?;
        let (status, raw, retry_after) = self.send_authorized(
            self.gates.spclient.clone(),
            Method::PUT,
            url.as_str(),
            require_user,
            "application/json",
            Some("application/json"),
            Some(bytes),
        )?;
        Self::parse_json_response("spclient PUT", status, &raw, retry_after)
    }

    /// GET JSON from the desktop buddy-list host.
    pub fn buddy_get_json(
        &self,
        path: &str,
        query: &[(&str, String)],
        require_user: bool,
    ) -> SpotifyResult<Value> {
        let url = build_url(&self.endpoints.buddy_base, path, query)?;
        let (status, raw, retry_after) = self.send_authorized(
            self.gates.buddy.clone(),
            Method::GET,
            url.as_str(),
            require_user,
            "application/json",
            None,
            None,
        )?;
        Self::parse_json_response("buddy GET", status, &raw, retry_after)
    }

    /// POST a protobuf body to spclient and return the raw response bytes.
    pub fn spclient_post_proto(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: &[u8],
        require_user: bool,
    ) -> SpotifyResult<Vec<u8>> {
        let url = build_url(&self.endpoints.spclient_base, path, query)?;
        let (status, raw, retry_after) = self.send_authorized(
            self.gates.spclient.clone(),
            Method::POST,
            url.as_str(),
            require_user,
            "application/x-protobuf",
            Some("application/x-protobuf"),
            Some(body.to_vec()),
        )?;
        if !(200..300).contains(&status) {
            let _ = Self::parse_json_response("spclient proto POST", status, &raw, retry_after)?;
        }
        Ok(raw)
    }

    /// Username from the live session provider, when known.
    #[must_use]
    pub fn session_username(&self) -> Option<String> {
        self.session_tokens
            .as_ref()
            .and_then(|provider| provider.username())
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
    }

    /// Upload raw JPEG bytes to the playlist image upload host and return the
    /// `uploadToken` string. The caller registers the token on the playlist.
    pub fn upload_playlist_cover_image(&self, image: &[u8]) -> SpotifyResult<String> {
        let mut auth_retried = false;
        let gate = self.gates.image_upload.clone();
        loop {
            gate.wait_or_rate_limited()?;
            let token = self.token(true)?;
            let mut builder = self.http.post(&self.endpoints.image_upload_url);
            builder = self.base_headers(builder, &token, "application/json");
            builder = builder
                .header(CONTENT_TYPE, "image/jpeg")
                .body(image.to_vec());
            let response = {
                let _permit = crate::spotify::http::RequestPermit::acquire();
                builder.send().map_err(|e| {
                    SpotifyError::Transport(format!("image upload failed: {}", short_error(&e)))
                })?
            };
            let status = response.status().as_u16();
            let retry_hdr = retry_after_secs(response.headers().get("retry-after"));
            let parsed = Url::parse(&self.endpoints.image_upload_url).ok();
            let host = parsed
                .as_ref()
                .and_then(|u| u.host_str())
                .unwrap_or("image-upload.spotify.com");
            let log_path = parsed
                .as_ref()
                .map_or_else(|| "/playlist".to_string(), |u| u.path().to_string());
            crate::spotify::http::log_http_request(host, "POST", &log_path, status, retry_hdr);
            if status == 401 && !auth_retried {
                auth_retried = true;
                self.clear_tokens(true);
                if let Some(provider) = self.session_tokens.as_ref() {
                    provider.invalidate();
                }
                continue;
            }
            if status == 429 {
                let wait = retry_hdr.unwrap_or(1);
                let wait_secs = gate.arm(wait);
                return Err(SpotifyError::RateLimited {
                    status,
                    retry_after_secs: if wait_secs > 0 { wait_secs } else { wait },
                });
            }
            gate.record_success();
            let bytes = response
                .bytes()
                .map_err(|e| SpotifyError::Transport(format!("image upload read failed: {e}")))?;
            let value = Self::parse_json_response("image upload", status, &bytes, retry_hdr)?;
            return value
                .get("uploadToken")
                .or_else(|| value.get("upload_token"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .filter(|token| !token.is_empty())
                .ok_or_else(|| {
                    SpotifyError::Parse("image upload response has no uploadToken".into())
                });
        }
    }
}

/// User-facing hint shown when a user-scoped internal call has no `sp_dc` cookie.
#[must_use]
pub fn user_token_hint() -> String {
    "This Spotify feature needs the signed-in Spotify player session. Sign in with Spotify and wait for the player to connect.".into()
}

/// True for a real 32-hex web client id. Never let a placeholder reach clienttoken.
fn is_valid_web_client_id(client_id: &str) -> bool {
    let trimmed = client_id.trim();
    trimmed.len() == 32
        && trimmed.chars().all(|c| c.is_ascii_hexdigit())
        && !trimmed.eq_ignore_ascii_case("oauth-fallback")
}

fn normalize_sp_dc(raw: &str) -> SpotifyResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(SpotifyError::Auth("sp_dc cookie is empty".into()));
    }
    let value = if let Some(idx) = trimmed.find("sp_dc=") {
        let rest = &trimmed[idx + "sp_dc=".len()..];
        rest.split([';', '\n', '\r', ' ', '\t'])
            .next()
            .unwrap_or_default()
    } else {
        trimmed
    };
    let value = value.trim();
    if value.is_empty()
        || value.len() > 4096
        || !value
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b';' && b != b'"')
    {
        return Err(SpotifyError::Auth(
            "invalid sp_dc cookie value; paste only the sp_dc cookie from open.spotify.com".into(),
        ));
    }
    Ok(value.to_string())
}

fn recoverable_token_error(err: &SpotifyError) -> bool {
    matches!(
        err,
        SpotifyError::Api { status, .. } if matches!(*status, 400 | 401 | 403)
    )
}

impl InternalClient {
    /// Mint a token, refetch the bundle once if the TOTP secret or cookie is
    /// refused, and return the refreshed token.
    fn mint_with_bundle_retry(&self, cookie: Option<&str>) -> SpotifyResult<WebToken> {
        match self.mint_token_once(cookie, false) {
            Ok(token) => Ok(token),
            Err(err) if recoverable_token_error(&err) => {
                let second = self.mint_token_once(cookie, true);
                second.map_err(|retry_err| match retry_err {
                    SpotifyError::Api { status, .. } if cookie.is_some() => SpotifyError::Auth(
                        format!(
                            "Spotify rejected the stored sp_dc web cookie (HTTP {status}). Copy a fresh sp_dc cookie from open.spotify.com in your browser and save it again in Settings > Account > Advanced account."
                        ),
                    ),
                    other => other,
                })
            }
            Err(err) => Err(err),
        }
    }
}

/// Build a URL from a base, a path, and query pairs.
fn build_url(base: &str, path: &str, query: &[(&str, String)]) -> SpotifyResult<Url> {
    let full = if path.starts_with("http://") || path.starts_with("https://") {
        path.to_string()
    } else {
        format!(
            "{}/{}",
            base.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    };
    let mut url =
        Url::parse(&full).map_err(|e| SpotifyError::Parse(format!("invalid internal url: {e}")))?;
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in query {
            pairs.append_pair(key, value);
        }
    }
    Ok(url)
}

fn retry_after_secs(header: Option<&HeaderValue>) -> Option<u64> {
    let raw = header?.to_str().ok()?.trim();
    raw.parse::<u64>().ok()
}

fn short_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "timeout".into()
    } else if err.is_connect() {
        "connection failed".into()
    } else if err.is_request() {
        "request failed".into()
    } else {
        err.to_string()
    }
}

/// Unix time in seconds.
#[must_use]
pub fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Unix time in milliseconds.
#[must_use]
pub fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn random_hex_32() -> String {
    use rand::RngCore as _;
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    let mut out = String::with_capacity(32);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Decode an obfuscated bundle TOTP secret to the HMAC-SHA1 key bytes:
/// each character at index `i` becomes `ord(ch) ^ (i % 33 + 9)`, decimal
/// concatenated as ASCII.
pub fn derive_totp_key(secret: &str) -> SpotifyResult<Vec<u8>> {
    if secret.is_empty() {
        return Err(SpotifyError::Parse("empty TOTP secret".into()));
    }
    let mut digits = String::with_capacity(secret.len() * 3);
    for (i, ch) in secret.chars().enumerate() {
        let code = (ch as u32) ^ ((i % 33 + 9) as u32);
        let _ = write!(digits, "{code}");
    }
    Ok(digits.into_bytes())
}

/// Compute the 6-digit TOTP code for a unix second timestamp with a 30 s step.
#[must_use]
pub fn totp_code(key: &[u8], unix_secs: u64) -> String {
    let counter = unix_secs / 30;
    let msg = counter.to_be_bytes();
    let mut mac = Hmac::<Sha1>::new_from_slice(key).expect("HMAC accepts any key length");
    mac.update(&msg);
    let digest = mac.finalize().into_bytes();
    let offset = usize::from(digest[digest.len() - 1] & 0x0f);
    let binary = ((u32::from(digest[offset]) & 0x7f) << 24)
        | (u32::from(digest[offset + 1]) << 16)
        | (u32::from(digest[offset + 2]) << 8)
        | u32::from(digest[offset + 3]);
    format!("{:06}", binary % 1_000_000)
}

/// Extract every `secret:"...",version:N` pair (in either order) from a bundle.
#[must_use]
pub fn parse_bundle_secrets(bundle: &str) -> Vec<BundleSecret> {
    let mut out = Vec::new();
    let forward = Regex::new(r#"secret\s*:\s*["']([^"']+)["']\s*,\s*version\s*:\s*(\d+)"#).ok();
    if let Some(re) = forward {
        for cap in re.captures_iter(bundle) {
            if let (Some(secret), Some(version)) = (cap.get(1), cap.get(2)) {
                if let Ok(version) = version.as_str().parse::<u32>() {
                    out.push(BundleSecret {
                        version,
                        secret: secret.as_str().to_string(),
                    });
                }
            }
        }
    }
    let reverse = Regex::new(r#"version\s*:\s*(\d+)\s*,\s*secret\s*:\s*["']([^"']+)["']"#).ok();
    if let Some(re) = reverse {
        for cap in re.captures_iter(bundle) {
            if let (Some(version), Some(secret)) = (cap.get(1), cap.get(2)) {
                if let Ok(version) = version.as_str().parse::<u32>() {
                    out.push(BundleSecret {
                        version,
                        secret: secret.as_str().to_string(),
                    });
                }
            }
        }
    }
    out.sort_by_key(|s| s.version);
    out.dedup_by(|a, b| a.version == b.version && a.secret == b.secret);
    out
}

/// Find the main web-player bundle URL in the open.spotify.com HTML.
#[must_use]
pub fn extract_main_bundle_url(html: &str, open_base: &str) -> Option<String> {
    let re = Regex::new(r#"https://[^"'\s]+/web-player\.[0-9a-f]+\.js"#).ok()?;
    if let Some(m) = re.find(html) {
        return Some(m.as_str().to_string());
    }
    let rel = Regex::new(r#"["']([^"']*/web-player\.[0-9a-f]+\.js)["']"#).ok()?;
    let cap = rel.captures(html)?;
    let path = cap.get(1)?.as_str();
    if path.starts_with("http://") || path.starts_with("https://") {
        Some(path.to_string())
    } else {
        Some(format!(
            "{}/{}",
            open_base.trim_end_matches('/'),
            path.trim_start_matches('/')
        ))
    }
}

/// Try to read an app version string from the bundle. Falls back to the constant.
#[must_use]
pub fn extract_app_version(bundle: &str) -> Option<String> {
    let re =
        Regex::new(r#"spotify-app-version["']?\s*[:=]\s*["']([0-9][0-9A-Za-z.\-]+)["']"#).ok()?;
    re.captures(bundle)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Captured bundle fragment from web-player build 1.3.16.2457.g754b8193fabf.
    const CAPTURED_SECRET_V59: &str = "{iOFn;4}<1PFYKPV?5{%u14]M>/V0hDH";

    #[test]
    fn parses_secret_and_version_in_both_orders() {
        let bundle = r#"a secret:"abc",version:61 b version:60,secret:"def" "#;
        let found = parse_bundle_secrets(bundle);
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].version, 61);
        assert_eq!(found[1].secret, "abc");
        assert_eq!(found[0].version, 60);
        assert_eq!(found[0].secret, "def");
    }

    #[test]
    fn derives_key_and_matches_captured_totp_vector() {
        let key = derive_totp_key(CAPTURED_SECRET_V59).expect("key");
        assert_eq!(
            String::from_utf8_lossy(&key),
            "1149968749953591094535678276937178384796571044743125108281211421789996"
        );
        // Vector computed from the captured bundle secret and unix second 1798119954.
        assert_eq!(totp_code(&key, 1_798_119_954), "307047");
        assert_eq!(totp_code(&key, 1_798_119_984), "591976");
    }

    #[test]
    fn extracts_bundle_url_from_html() {
        let html = r#"<script src="https://open.spotifycdn.com/cdn/build/web-player/web-player.702c8a60.js"></script>"#;
        assert_eq!(
            extract_main_bundle_url(html, "https://open.spotify.com").as_deref(),
            Some("https://open.spotifycdn.com/cdn/build/web-player/web-player.702c8a60.js")
        );
        let rel = r#"<script src="/cdn/build/web-player/web-player.702c8a60.js">"#;
        assert_eq!(
            extract_main_bundle_url(rel, "https://open.spotify.com").as_deref(),
            Some("https://open.spotify.com/cdn/build/web-player/web-player.702c8a60.js")
        );
        assert!(extract_main_bundle_url("<html></html>", "https://open.spotify.com").is_none());
    }

    #[test]
    fn sp_dc_normalization_accepts_cookie_forms_and_rejects_injection() {
        assert_eq!(
            normalize_sp_dc("  sp_dc=abc123; sp_xyz=1 ").unwrap(),
            "abc123"
        );
        assert_eq!(normalize_sp_dc("abc123").unwrap(), "abc123");
        assert!(normalize_sp_dc("").is_err());
        assert!(normalize_sp_dc("abc\r\nX-Evil: 1").is_err());
        assert_eq!(normalize_sp_dc("sp_dc=abc;def").unwrap(), "abc");
    }

    #[test]
    fn build_url_encodes_query_pairs() {
        let url = build_url(
            "https://spclient.wg.spotify.com",
            "/profile/spotify",
            &[("market", "from_token".into())],
        )
        .unwrap();
        assert_eq!(
            url.as_str(),
            "https://spclient.wg.spotify.com/profile/spotify?market=from_token"
        );
        let radio = build_url(
            "https://spclient.wg.spotify.com",
            "/inspiredby-mix/v2/seed_to_playlist/spotify:track:abc",
            &[("response-format", "json".into())],
        )
        .unwrap();
        assert!(radio.path().contains("spotify:track:abc"));
    }
}
