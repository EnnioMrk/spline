//! Blocking Spotify Web API HTTP client with token refresh, 429 retry, and typed errors.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::blocking::{Client, Response};
use reqwest::Method;
use serde_json::Value;

use crate::spotify::auth::AuthManager;
use crate::spotify::config::SpotifyConfig;
use crate::spotify::error::{SpotifyError, SpotifyResult};

const MAX_RETRIES: u32 = 3;
const MAX_BLOCKING_RETRY_AFTER_SECS: u64 = 1;
const REQUEST_TIMEOUT_SECS: u64 = 20;
/// Maximum concurrent Spotify requests across clients.
const MAX_CONCURRENT_REQUESTS: usize = 3;
/// Minimum spacing between Spotify request starts to avoid burst 429s.
const MIN_REQUEST_GAP: Duration = Duration::from_millis(15);
const GET_CACHE_TTL: Duration = Duration::from_mins(5);
const PLAYER_POLL_CACHE_TTL: Duration = Duration::from_secs(0);
const RECENT_CACHE_TTL: Duration = Duration::from_secs(60);

/// Backoff policy for rate-limited requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateLimitPolicy {
    /// Extra safety margin added to the server `Retry-After`.
    pub margin_secs: u64,
    /// Minimum wait before any automatic/manual recovery attempt.
    pub min_backoff_secs: u64,
    /// Maximum exponential backoff.
    pub max_backoff_secs: u64,
    /// Maximum non-negative jitter added to the wait.
    pub jitter_ms: u64,
}

impl Default for RateLimitPolicy {
    fn default() -> Self {
        Self {
            margin_secs: 5,
            min_backoff_secs: 60,
            max_backoff_secs: 15 * 60,
            jitter_ms: 4_000,
        }
    }
}

fn real_now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    let elapsed = START.get_or_init(Instant::now).elapsed();
    let millis = elapsed.as_millis();
    u64::try_from(millis).unwrap_or(u64::MAX)
}

#[derive(Default)]
struct GateState {
    hold: bool,
    blocked_until_ms: u64,
    backoff_ms: u64,
    probe_pending: bool,
    hits: u32,
}

fn ceil_secs(ms: u64) -> u64 {
    if ms == 0 {
        0
    } else {
        ms.div_ceil(1_000)
    }
}

/// Shared rate-limit state for Web API, internal, auth, and lyrics calls.
///
/// A 429 arms a sticky hold with exponential backoff. Background calls fail
/// fast without network while the hold is active, even after the countdown
/// reaches zero. Only an explicit manual retry can issue one probe; success
/// clears the hold and a new 429 doubles the backoff.
#[derive(Clone)]
pub struct RateLimitGate {
    state: Arc<Mutex<GateState>>,
    policy: RateLimitPolicy,
    now_ms: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Optional child gates. A combined gate reports the strictest state of
    /// its children and forwards manual retry probes to all of them.
    members: Vec<RateLimitGate>,
}

impl Default for RateLimitGate {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimitGate {
    /// Create an isolated gate with the real clock (used by tests).
    #[must_use]
    pub fn new() -> Self {
        Self::with_policy(RateLimitPolicy::default())
    }

    /// Create an isolated gate with a custom policy and the real clock.
    #[must_use]
    pub fn with_policy(policy: RateLimitPolicy) -> Self {
        Self::with_clock(policy, Arc::new(real_now_ms))
    }

    /// Create an isolated gate with a custom policy and injected clock in ms.
    #[must_use]
    pub fn with_clock(policy: RateLimitPolicy, now_ms: Arc<dyn Fn() -> u64 + Send + Sync>) -> Self {
        Self {
            state: Arc::new(Mutex::new(GateState::default())),
            policy,
            now_ms,
            members: Vec::new(),
        }
    }

    /// Build a gate that aggregates several host gates. Reads report hold if
    /// any child holds and the maximum remaining time. Manual retry probes
    /// every child at once.
    #[must_use]
    pub fn combined(members: Vec<RateLimitGate>) -> Self {
        let mut gate = Self::new();
        gate.members = members;
        gate
    }

    fn is_combined(&self) -> bool {
        !self.members.is_empty()
    }

    /// Return the process-wide gate shared by all HTTP clients.
    #[must_use]
    pub fn global() -> Self {
        Self::for_host("shared")
    }

    /// Return the process-wide gate for one endpoint host. A 429 from one host
    /// must not block requests to another host.
    #[must_use]
    pub fn for_host(host: &str) -> Self {
        static GATES: OnceLock<Mutex<HashMap<String, RateLimitGate>>> = OnceLock::new();
        let map = GATES.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = map.lock().unwrap_or_else(PoisonError::into_inner);
        guard.entry(host.to_string()).or_default().clone()
    }

    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// True while a rate-limit hold is active. This stays true after the
    /// countdown reaches zero until a manual retry succeeds.
    #[must_use]
    pub fn is_hold(&self) -> bool {
        if self.is_combined() {
            return self.members.iter().any(Self::is_hold);
        }
        self.lock().hold
    }

    /// Time left before a manual retry may probe. Zero when the countdown is
    /// finished; zero also when no hold is active.
    #[must_use]
    pub fn remaining(&self) -> Duration {
        if self.is_combined() {
            return self
                .members
                .iter()
                .map(Self::remaining)
                .max()
                .unwrap_or(Duration::ZERO);
        }
        let state = self.lock();
        if !state.hold {
            return Duration::ZERO;
        }
        let now = (self.now_ms)();
        Duration::from_millis(state.blocked_until_ms.saturating_sub(now))
    }

    /// Whole seconds left, rounded up. Returns 0 when the countdown is done.
    #[must_use]
    pub fn retry_after_secs(&self) -> u64 {
        if self.is_combined() {
            return self
                .members
                .iter()
                .map(Self::retry_after_secs)
                .max()
                .unwrap_or(0);
        }
        ceil_secs(self.remaining().as_millis().try_into().unwrap_or(u64::MAX))
    }

    /// Current exponential backoff in whole seconds.
    #[must_use]
    pub fn backoff_secs(&self) -> u64 {
        if self.is_combined() {
            return self
                .members
                .iter()
                .map(Self::backoff_secs)
                .max()
                .unwrap_or(0);
        }
        ceil_secs(self.lock().backoff_ms)
    }

    /// Record a 429 deadline and apply exponential backoff with jitter.
    /// Returns the new wait in seconds (0 for a zero-delay test response).
    #[must_use]
    pub fn arm(&self, retry_after_secs: u64) -> u64 {
        if self.is_combined() {
            return self
                .members
                .iter()
                .map(|gate| gate.arm(retry_after_secs))
                .max()
                .unwrap_or(0);
        }
        let now = (self.now_ms)();
        let mut state = self.lock();
        if retry_after_secs == 0 && !state.hold {
            return 0;
        }
        let margin_ms = self.policy.margin_secs.saturating_mul(1_000);
        let min_ms = self.policy.min_backoff_secs.saturating_mul(1_000);
        let max_ms = self.policy.max_backoff_secs.saturating_mul(1_000);
        let retry_ms = retry_after_secs.saturating_mul(1_000);
        let from_retry = retry_ms.saturating_add(margin_ms);
        let doubled = if state.backoff_ms > 0 {
            state.backoff_ms.saturating_mul(2)
        } else {
            0
        };
        let base = from_retry.max(doubled).max(min_ms).min(max_ms);
        let jitter_max = self.policy.jitter_ms.min(max_ms.saturating_sub(base));
        let jitter = if jitter_max == 0 {
            0
        } else {
            let mixed = now
                .wrapping_mul(1_103_515_245)
                .wrapping_add(u64::from(state.hits).wrapping_mul(12_345))
                .wrapping_add(7);
            (mixed >> 16) % (jitter_max.saturating_add(1))
        };
        let wait_ms = base.saturating_add(jitter).min(max_ms);
        state.blocked_until_ms = now.saturating_add(wait_ms);
        state.backoff_ms = base;
        state.hold = true;
        state.probe_pending = false;
        state.hits = state.hits.saturating_add(1);
        ceil_secs(wait_ms)
    }

    /// Clear the hold and backoff (used by tests and explicit recovery).
    pub fn clear(&self) {
        if self.is_combined() {
            for gate in &self.members {
                gate.clear();
            }
            return;
        }
        *self.lock() = GateState::default();
    }

    /// Remember a successful non-429 response. While a probe is in flight,
    /// only a response after the old deadline clears the hold.
    pub fn record_success(&self) {
        if self.is_combined() {
            for gate in &self.members {
                gate.record_success();
            }
            return;
        }
        let now = (self.now_ms)();
        let mut state = self.lock();
        if state.hold && now >= state.blocked_until_ms {
            *state = GateState::default();
        }
    }

    /// Allow one probe after the countdown finished. While the countdown is
    /// still running this returns the remaining seconds and allows no probe.
    pub fn begin_manual_retry(&self) -> SpotifyResult<()> {
        if self.is_combined() {
            let mut wait = 0u64;
            for gate in &self.members {
                if let Err(SpotifyError::RateLimited {
                    retry_after_secs, ..
                }) = gate.begin_manual_retry()
                {
                    wait = wait.max(retry_after_secs);
                }
            }
            if wait > 0 {
                return Err(SpotifyError::RateLimited {
                    status: 429,
                    retry_after_secs: wait,
                });
            }
            return Ok(());
        }
        let now = (self.now_ms)();
        let mut state = self.lock();
        if !state.hold {
            return Ok(());
        }
        let remaining = state.blocked_until_ms.saturating_sub(now);
        if remaining > 0 {
            return Err(SpotifyError::RateLimited {
                status: 429,
                retry_after_secs: ceil_secs(remaining),
            });
        }
        state.probe_pending = true;
        Ok(())
    }

    /// Gate a network request. Background callers fail fast for the whole
    /// hold, including after the countdown reaches zero. One manually
    /// permitted probe is allowed to proceed.
    pub fn wait_or_rate_limited(&self) -> SpotifyResult<()> {
        if self.is_combined() {
            for gate in &self.members {
                gate.wait_or_rate_limited()?;
            }
            return Ok(());
        }
        let now = (self.now_ms)();
        let mut state = self.lock();
        if !state.hold {
            return Ok(());
        }
        if state.probe_pending && now >= state.blocked_until_ms {
            state.probe_pending = false;
            return Ok(());
        }
        let remaining = state.blocked_until_ms.saturating_sub(now);
        Err(SpotifyError::RateLimited {
            status: 429,
            retry_after_secs: ceil_secs(remaining),
        })
    }
}

/// Log a 429 source when `SPLINE_RATE_LOG=1`. Never logs tokens or query data.
pub fn log_rate_limit(source: &str, retry_after_secs: u64, wait_secs: u64) {
    let enabled = std::env::var("SPLINE_RATE_LOG")
        .is_ok_and(|value| value == "1" || value.eq_ignore_ascii_case("true"));
    if enabled {
        eprintln!(
            "spline: rate limit 429 source={source} retry_after={retry_after_secs}s wait={wait_secs}s"
        );
    }
}

// ---------------------------------------------------------------------------
// Request metrics and logging (no tokens, no query strings)
// ---------------------------------------------------------------------------

static HTTP_REQUEST_TOTAL: AtomicU64 = AtomicU64::new(0);

fn unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn debug_http_logging() -> bool {
    std::env::var("SPLINE_LOG").is_ok_and(|value| {
        let level = value.trim().to_ascii_lowercase();
        level == "debug" || level == "trace" || level.contains("spline_core=debug")
    })
}

struct RateWindow {
    second: u64,
    count: u64,
    hosts: HashMap<String, u64>,
}

static RATE_WINDOW: OnceLock<Mutex<RateWindow>> = OnceLock::new();

fn rate_window() -> &'static Mutex<RateWindow> {
    RATE_WINDOW.get_or_init(|| {
        Mutex::new(RateWindow {
            second: 0,
            count: 0,
            hosts: HashMap::new(),
        })
    })
}

/// Total HTTP requests sent by Spotify clients since process start.
#[must_use]
pub fn http_request_total() -> u64 {
    HTTP_REQUEST_TOTAL.load(Ordering::Relaxed)
}

/// Log one HTTP request result. Never logs tokens or query data.
pub fn log_http_request(
    host: &str,
    method: &str,
    path: &str,
    status: u16,
    retry_after_secs: Option<u64>,
) {
    HTTP_REQUEST_TOTAL.fetch_add(1, Ordering::Relaxed);
    let now_sec = unix_secs();
    let mut window = rate_window().lock().unwrap_or_else(PoisonError::into_inner);
    if window.second != now_sec {
        if window.count > 0 {
            let hosts = window
                .hosts
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(",");
            eprintln!("spline: http: {} requests/s hosts={hosts}", window.count);
        }
        window.second = now_sec;
        window.count = 0;
        window.hosts.clear();
    }
    window.count += 1;
    *window.hosts.entry(host.to_string()).or_insert(0) += 1;
    drop(window);
    if status == 429 {
        eprintln!(
            "spline: warn: http 429 {method} {host}{path} retry_after={}s",
            retry_after_secs.unwrap_or(0)
        );
    } else if debug_http_logging() {
        eprintln!("spline: http: {method} {host}{path} -> {status}");
    }
}

// ---------------------------------------------------------------------------
// Concurrency cap and request spacing
// ---------------------------------------------------------------------------

struct LimiterState {
    active: usize,
    next_start_ms: u64,
}

static LIMITER: OnceLock<(Mutex<LimiterState>, Condvar)> = OnceLock::new();

fn limiter() -> &'static (Mutex<LimiterState>, Condvar) {
    LIMITER.get_or_init(|| {
        (
            Mutex::new(LimiterState {
                active: 0,
                next_start_ms: 0,
            }),
            Condvar::new(),
        )
    })
}

fn monotonic_ms() -> u64 {
    real_now_ms()
}

pub(crate) struct RequestPermit;

impl RequestPermit {
    pub(crate) fn acquire() -> Self {
        let (lock, cond) = limiter();
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if state.active < MAX_CONCURRENT_REQUESTS {
                let now = monotonic_ms();
                if now >= state.next_start_ms {
                    state.active += 1;
                    state.next_start_ms =
                        now.saturating_add(u64::try_from(MIN_REQUEST_GAP.as_millis()).unwrap_or(0));
                    return Self;
                }
                let wait = Duration::from_millis(state.next_start_ms.saturating_sub(now));
                let (guard, _) = cond
                    .wait_timeout(state, wait)
                    .unwrap_or_else(PoisonError::into_inner);
                state = guard;
            } else {
                state = cond.wait(state).unwrap_or_else(PoisonError::into_inner);
            }
        }
    }
}

impl Drop for RequestPermit {
    fn drop(&mut self) {
        let (lock, cond) = limiter();
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        state.active = state.active.saturating_sub(1);
        cond.notify_all();
    }
}

/// Cache TTL for one Web API GET URL. `None` disables caching.
fn get_cache_ttl(path: &str) -> Option<Duration> {
    let path = path.trim();
    let path = path.strip_prefix("/v1").unwrap_or(path);
    if path == "/me" || path.starts_with("/me/") {
        if path.starts_with("/me/player") && !path.starts_with("/me/player/recently-played") {
            return None;
        }
        if path.starts_with("/me/player/recently-played") {
            return Some(RECENT_CACHE_TTL);
        }
        return Some(GET_CACHE_TTL);
    }
    for prefix in [
        "/playlists/",
        "/albums/",
        "/artists/",
        "/tracks/",
        "/shows/",
        "/episodes/",
        "/audiobooks/",
        "/browse/",
    ] {
        if path.starts_with(prefix) {
            return Some(GET_CACHE_TTL);
        }
    }
    let _ = PLAYER_POLL_CACHE_TTL;
    None
}

struct CachedResponse {
    expires: Instant,
    value: Value,
}

type FlightSlot = Arc<(Mutex<Option<Result<Value, SpotifyError>>>, Condvar)>;

#[derive(Default)]
struct GetCache {
    entries: HashMap<String, CachedResponse>,
    flights: HashMap<String, FlightSlot>,
}

/// Blocking HTTP client for Spotify Web API calls.
pub struct ApiClient {
    config: SpotifyConfig,
    auth: Arc<AuthManager>,
    http: Client,
    max_retries: u32,
    rate_limit: RateLimitGate,
    cache: Mutex<GetCache>,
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
            rate_limit: RateLimitGate::for_host("api.spotify.com"),
            cache: Mutex::new(GetCache::default()),
        }
    }

    /// Drop all cached Web API GET responses.
    pub fn clear_cache(&self) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.entries.clear();
    }

    /// Use an explicit rate-limit gate (for tests or shared backend clients).
    #[must_use]
    pub fn with_rate_limit_gate(mut self, gate: RateLimitGate) -> Self {
        self.rate_limit = gate;
        self
    }

    /// Shared rate-limit gate used by this client.
    #[must_use]
    pub fn rate_limit_gate(&self) -> RateLimitGate {
        self.rate_limit.clone()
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
        let cache_ttl = if method == Method::GET {
            get_cache_ttl(url.path())
        } else {
            None
        };
        if let Some(ttl) = cache_ttl {
            let key = url.as_str().to_string();
            let flight = {
                let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(entry) = cache.entries.get(&key) {
                    if Instant::now() < entry.expires {
                        return Ok(entry.value.clone());
                    }
                    cache.entries.remove(&key);
                }
                if let Some(slot) = cache.flights.get(&key) {
                    Arc::clone(slot)
                } else {
                    let slot: FlightSlot = Arc::new((Mutex::new(None), Condvar::new()));
                    cache.flights.insert(key.clone(), Arc::clone(&slot));
                    drop(cache);
                    let result = self.request_uncached(method.clone(), &url, body, path, query);
                    let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
                    cache.flights.remove(&key);
                    if let Ok(value) = &result {
                        cache.entries.insert(
                            key,
                            CachedResponse {
                                expires: Instant::now() + ttl,
                                value: value.clone(),
                            },
                        );
                    }
                    let (lock, cond) = &*slot;
                    *lock.lock().unwrap_or_else(PoisonError::into_inner) = Some(result.clone());
                    cond.notify_all();
                    return result;
                }
            };
            // Another request for the same URL is in flight: wait for it.
            let (lock, cond) = &*flight;
            let mut guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
            loop {
                if let Some(result) = guard.clone() {
                    return result;
                }
                guard = cond.wait(guard).unwrap_or_else(PoisonError::into_inner);
            }
        }
        let result = self.request_uncached(method.clone(), &url, body, path, query);
        if method != Method::GET && result.is_ok() {
            self.clear_cache();
        }
        result
    }

    fn request_uncached(
        &self,
        method: Method,
        url: &reqwest::Url,
        body: Option<&Value>,
        path: &str,
        query: &[(&str, String)],
    ) -> SpotifyResult<Value> {
        let _ = (path, query);
        let host = url.host_str().unwrap_or("api.spotify.com").to_string();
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
            let response = {
                let _permit = RequestPermit::acquire();
                builder
                    .send()
                    .map_err(|e| SpotifyError::Transport(format!("{method} {url}: {e}")))?
            };
            let status = response.status();
            let status_code = status.as_u16();
            if status_code != 429 {
                self.rate_limit.record_success();
            }
            if status_code == 429 {
                let retry_after =
                    parse_retry_after(response.headers().get("retry-after")).unwrap_or(1);
                log_http_request(
                    &host,
                    method.as_str(),
                    url.path(),
                    status_code,
                    Some(retry_after),
                );
                if retry_after <= MAX_BLOCKING_RETRY_AFTER_SECS && rate_retries < self.max_retries {
                    rate_retries += 1;
                    if retry_after > 0 {
                        std::thread::sleep(Duration::from_secs(retry_after));
                    }
                    continue;
                }
                let wait_secs = self.rate_limit.arm(retry_after);
                let source = format!("{} {}", method, url.path());
                log_rate_limit(&source, retry_after, wait_secs);
                return Err(SpotifyError::RateLimited {
                    status: status_code,
                    retry_after_secs: if wait_secs > 0 {
                        wait_secs
                    } else {
                        retry_after
                    },
                });
            }
            log_http_request(&host, method.as_str(), url.path(), status_code, None);
            if status_code == 401 && !auth_retried {
                auth_retried = true;
                self.auth.refresh_token()?;
                continue;
            }
            return handle_response(response, &method, url);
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

    fn manual_gate() -> (RateLimitGate, Arc<std::sync::atomic::AtomicU64>) {
        let clock = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let clock_ref = Arc::clone(&clock);
        let gate = RateLimitGate::with_clock(
            RateLimitPolicy::default(),
            Arc::new(move || clock_ref.load(std::sync::atomic::Ordering::SeqCst)),
        );
        (gate, clock)
    }

    #[test]
    fn rate_limit_gate_fails_fast_for_far_deadlines() {
        let (gate, clock) = manual_gate();
        assert_eq!(gate.arm(30), 60);
        let start = Instant::now();
        let err = gate.wait_or_rate_limited().unwrap_err();
        assert!(start.elapsed() < Duration::from_millis(100));
        assert!(
            matches!(
                err,
                SpotifyError::RateLimited {
                    status: 429,
                    retry_after_secs: 60
                }
            ),
            "unexpected error: {err:?}"
        );
        assert_eq!(gate.retry_after_secs(), 60);
        clock.store(20_000, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(gate.retry_after_secs(), 40);
        clock.store(60_000, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(gate.retry_after_secs(), 0);
        assert!(gate.is_hold());
        assert!(matches!(
            gate.wait_or_rate_limited(),
            Err(SpotifyError::RateLimited {
                retry_after_secs: 0,
                ..
            })
        ));
        gate.clear();
        assert!(!gate.is_hold());
        assert!(gate.wait_or_rate_limited().is_ok());
    }

    #[test]
    fn rate_limit_gate_requires_manual_probe_and_doubles_backoff() {
        let (gate, clock) = manual_gate();
        assert_eq!(gate.arm(59), 64);
        clock.store(64_000, std::sync::atomic::Ordering::SeqCst);
        assert!(gate.begin_manual_retry().is_ok());
        assert!(gate.wait_or_rate_limited().is_ok());
        assert!(
            gate.wait_or_rate_limited().is_err(),
            "only one probe is allowed per manual retry"
        );
        let second_wait = gate.arm(59);
        assert!((128..=132).contains(&second_wait), "{second_wait}");
        assert_eq!(gate.backoff_secs(), 128);
        assert!(gate.is_hold());
        assert!(gate.begin_manual_retry().is_err());
        for _ in 0..8 {
            let _ = gate.arm(59);
        }
        assert_eq!(
            gate.backoff_secs(),
            RateLimitPolicy::default().max_backoff_secs
        );
        clock.store(1_000_000, std::sync::atomic::Ordering::SeqCst);
        assert!(gate.begin_manual_retry().is_ok());
        assert!(gate.wait_or_rate_limited().is_ok());
        gate.record_success();
        assert!(!gate.is_hold());
        assert_eq!(gate.backoff_secs(), 0);
    }

    #[test]
    fn rate_limit_gates_are_separate_per_host() {
        let a = RateLimitGate::for_host("s33-test-a.example");
        let b = RateLimitGate::for_host("s33-test-b.example");
        a.clear();
        b.clear();
        let _ = a.arm(30);
        assert!(a.wait_or_rate_limited().is_err());
        assert!(
            b.wait_or_rate_limited().is_ok(),
            "a 429 on one host must not block another host"
        );
        a.clear();
        b.clear();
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
