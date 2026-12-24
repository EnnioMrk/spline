//! Blocking Spotify Web API HTTP client with token refresh, 429 retry, and typed errors.

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, Response};
use reqwest::Method;
use serde_json::Value;

use crate::spotify::auth::AuthManager;
use crate::spotify::config::SpotifyConfig;
use crate::spotify::error::{SpotifyError, SpotifyResult};

const MAX_RETRIES: u32 = 3;
const MAX_BLOCKING_RETRY_AFTER_SECS: u64 = 1;
const REQUEST_TIMEOUT_SECS: u64 = 20;

/// Shared rate-limit deadline for Web API and internal web-player calls.
///
/// A 429 response with a long `Retry-After` arms this gate. Later requests
/// return [`SpotifyError::RateLimited`] immediately instead of sleeping in
/// every queued job. Short waits (1 second or less) are still honored once.
#[derive(Clone, Default)]
pub struct RateLimitGate {
    until: Arc<Mutex<Option<Instant>>>,
}

impl RateLimitGate {
    /// Create an isolated gate (used by tests).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Return the process-wide gate shared by all HTTP clients.
    #[must_use]
    pub fn global() -> Self {
        static GLOBAL: OnceLock<RateLimitGate> = OnceLock::new();
        GLOBAL.get_or_init(Self::new).clone()
    }

    /// Time left before requests may run again.
    #[must_use]
    pub fn remaining(&self) -> Duration {
        let mut guard = self.until.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(until) = *guard else {
            return Duration::ZERO;
        };
        let now = Instant::now();
        if until > now {
            until - now
        } else {
            *guard = None;
            Duration::ZERO
        }
    }

    /// Whole seconds left, rounded up. Returns 0 when the gate is open.
    #[must_use]
    pub fn retry_after_secs(&self) -> u64 {
        let remaining = self.remaining();
        if remaining.is_zero() {
            0
        } else {
            remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0)
        }
    }

    /// Record a `Retry-After` deadline. A longer deadline wins.
    pub fn arm(&self, retry_after_secs: u64) {
        if retry_after_secs == 0 {
            return;
        }
        let deadline = Instant::now() + Duration::from_secs(retry_after_secs);
        let mut guard = self.until.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.is_none_or(|current| deadline > current) {
            *guard = Some(deadline);
        }
    }

    /// Clear the gate (used by tests and explicit recovery).
    pub fn clear(&self) {
        *self.until.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Wait for a short deadline, or fail fast when the deadline is far away.
    pub fn wait_or_rate_limited(&self) -> SpotifyResult<()> {
        let remaining = self.remaining();
        if remaining.is_zero() {
            return Ok(());
        }
        let secs = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
        if secs > MAX_BLOCKING_RETRY_AFTER_SECS {
            return Err(SpotifyError::RateLimited {
                status: 429,
                retry_after_secs: secs,
            });
        }
        std::thread::sleep(remaining);
        Ok(())
    }
}

/// Blocking HTTP client for Spotify Web API calls.
pub struct ApiClient {
    config: SpotifyConfig,
    auth: Arc<AuthManager>,
    http: Client,
    max_retries: u32,
    rate_limit: RateLimitGate,
}

impl ApiClient {
    /// Create a client for the given config and auth manager.
    #[must_use]
    pub fn new(config: SpotifyConfig, auth: Arc<AuthManager>) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
            .use_rustls_tls()
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            config,
            auth,
            http,
            max_retries: MAX_RETRIES,
            rate_limit: RateLimitGate::global(),
        }
    }

    /// Use an explicit rate-limit gate (for tests or shared backend clients).
    #[must_use]
    pub fn with_rate_limit_gate(mut self, gate: RateLimitGate) -> Self {
        self.rate_limit = gate;
        self
    }

    #[must_use]
    pub fn config(&self) -> &SpotifyConfig {
        &self.config
    }

    #[must_use]
    pub fn auth(&self) -> &Arc<AuthManager> {
        &self.auth
    }

    /// Override the retry count. Intended for tests.
    #[must_use]
    pub fn with_max_retries(mut self, retries: u32) -> Self {
        self.max_retries = retries;
        self
    }

    /// Build a full URL from an API path or an absolute URL.
    pub fn resolve_url(
        &self,
        path_or_url: &str,
        query: &[(&str, String)],
    ) -> SpotifyResult<reqwest::Url> {
        let full = if path_or_url.starts_with("http://") || path_or_url.starts_with("https://") {
            path_or_url.to_string()
        } else if path_or_url.starts_with('/') {
            format!("{}{}", self.config.api_base, path_or_url)
        } else {
            format!("{}/{}", self.config.api_base, path_or_url)
        };
        let mut url = reqwest::Url::parse(&full)
            .map_err(|e| SpotifyError::Parse(format!("invalid url {full}: {e}")))?;
        if !query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query {
                pairs.append_pair(key, value);
            }
        }
        Ok(url)
    }

    /// GET a JSON document.
    pub fn get(&self, path: &str, query: &[(&str, String)]) -> SpotifyResult<Value> {
        self.request(Method::GET, path, query, None)
    }

    /// GET a JSON document and map 404 to `None`.
    pub fn get_optional(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> SpotifyResult<Option<Value>> {
        match self.request(Method::GET, path, query, None) {
            Ok(value) => Ok(Some(value)),
            Err(SpotifyError::Api { status: 404, .. }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// POST a JSON body.
    pub fn post(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> SpotifyResult<Value> {
        self.request(Method::POST, path, query, body)
    }

    /// PUT a JSON body.
    pub fn put(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> SpotifyResult<Value> {
        self.request(Method::PUT, path, query, body)
    }

    /// PATCH a JSON body.
    pub fn patch(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> SpotifyResult<Value> {
        self.request(Method::PATCH, path, query, body)
    }

    /// DELETE with an optional JSON body.
    pub fn delete(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> SpotifyResult<Value> {
        self.request(Method::DELETE, path, query, body)
    }

    fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> SpotifyResult<Value> {
        let url = self.resolve_url(path, query)?;
        let mut auth_retried = false;
        let mut rate_retries = 0u32;
        loop {
            self.rate_limit.wait_or_rate_limited()?;
            let token = self.auth.access_token()?;
            let mut builder = self
                .http
                .request(method.clone(), url.clone())
                .header("authorization", format!("Bearer {token}"))
                .header("accept", "application/json")
                .header("user-agent", "Spline/0.1");
            if let Some(body) = body {
                builder = builder.json(body);
            }
            let response = builder
                .send()
                .map_err(|e| SpotifyError::Transport(format!("{method} {url}: {e}")))?;
            let status = response.status();
            if status.as_u16() == 401 && !auth_retried {
                auth_retried = true;
                self.auth.refresh_token()?;
                continue;
            }
            if status.as_u16() == 429 {
                let retry_after =
                    parse_retry_after(response.headers().get("retry-after")).unwrap_or(1);
                self.rate_limit.arm(retry_after);
                if retry_after <= MAX_BLOCKING_RETRY_AFTER_SECS && rate_retries < self.max_retries {
                    rate_retries += 1;
                    if retry_after > 0 {
                        std::thread::sleep(Duration::from_secs(retry_after));
                    }
                    continue;
                }
                return Err(SpotifyError::RateLimited {
                    status: status.as_u16(),
                    retry_after_secs: retry_after,
                });
            }
            return handle_response(response, &method, &url);
        }
    }
}

fn handle_response(
    response: Response,
    method: &Method,
    url: &reqwest::Url,
) -> SpotifyResult<Value> {
    let status = response.status();
    let text = response
        .text()
        .map_err(|e| SpotifyError::Transport(format!("read response: {e}")))?;
    if status.is_success() {
        if status.as_u16() == 204 || text.trim().is_empty() {
            return Ok(Value::Null);
        }
        return serde_json::from_str(&text)
            .map_err(|e| SpotifyError::Parse(format!("{method} {url}: {e}")));
    }
    let message = parse_error_message(&text).unwrap_or_else(|| {
        status
            .canonical_reason()
            .unwrap_or("request failed")
            .to_string()
    });
    match status.as_u16() {
        401 => Err(SpotifyError::Auth(message)),
        code => Err(SpotifyError::Api {
            status: code,
            message,
        }),
    }
}

/// Parse a `Retry-After` header value as seconds.
#[must_use]
pub fn parse_retry_after(header: Option<&reqwest::header::HeaderValue>) -> Option<u64> {
    let raw = header?.to_str().ok()?.trim();
    raw.parse::<u64>().ok()
}

/// Extract a readable message from a Spotify error response.
#[must_use]
pub fn parse_error_message(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let err = value.get("error")?;
    if let Some(obj) = err.as_object() {
        if let Some(message) = obj.get("message").and_then(Value::as_str) {
            return Some(message.to_string());
        }
    }
    if let Some(text) = err.as_str() {
        if let Some(desc) = value.get("error_description").and_then(Value::as_str) {
            return Some(format!("{text}: {desc}"));
        }
        return Some(text.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_parses_seconds() {
        let value = reqwest::header::HeaderValue::from_static("7");
        assert_eq!(parse_retry_after(Some(&value)), Some(7));
        let bad = reqwest::header::HeaderValue::from_static("soon");
        assert_eq!(parse_retry_after(Some(&bad)), None);
        assert_eq!(parse_retry_after(None), None);
    }

    #[test]
    fn error_message_supports_spotify_and_oauth_shapes() {
        let api = r#"{"error":{"status":404,"message":"Device not found"}}"#;
        assert_eq!(
            parse_error_message(api).as_deref(),
            Some("Device not found")
        );
        let oauth = r#"{"error":"invalid_grant","error_description":"Refresh token revoked"}"#;
        assert_eq!(
            parse_error_message(oauth).as_deref(),
            Some("invalid_grant: Refresh token revoked")
        );
        assert_eq!(parse_error_message("not json"), None);
    }

    #[test]
    fn rate_limit_gate_fails_fast_for_far_deadlines() {
        let gate = RateLimitGate::new();
        gate.arm(30);
        let start = Instant::now();
        let err = gate.wait_or_rate_limited().unwrap_err();
        assert!(start.elapsed() < Duration::from_millis(100));
        assert!(
            matches!(
                err,
                SpotifyError::RateLimited {
                    status: 429,
                    retry_after_secs
                } if (29..=30).contains(&retry_after_secs)
            ),
            "unexpected error: {err:?}"
        );
        gate.clear();
        assert!(gate.wait_or_rate_limited().is_ok());
    }

    #[test]
    fn resolve_url_keeps_query_and_absolute_links() {
        let cfg = SpotifyConfig::default().normalized();
        let store = std::sync::Arc::new(crate::storage::MemorySecretStore::default());
        let auth = std::sync::Arc::new(AuthManager::new(cfg.clone(), store));
        let client = ApiClient::new(cfg, auth);
        let url = client
            .resolve_url(
                "/me/tracks",
                &[("limit", "50".into()), ("offset", "0".into())],
            )
            .unwrap();
        assert_eq!(url.host_str(), Some("api.spotify.com"));
        assert!(url.query().unwrap().contains("limit=50"));
        let next = client
            .resolve_url(
                "https://api.spotify.com/v1/me/tracks?offset=50&limit=50",
                &[],
            )
            .unwrap();
        assert_eq!(next.query(), Some("offset=50&limit=50"));
    }
}
