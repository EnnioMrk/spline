//! Runtime configuration for the real Spotify backend.
//! Environment variables can override each field.

/// Client id for the Spotify Web API OAuth flow (public NCSPOT PKCE client).
pub const WEB_API_CLIENT_ID: &str = "d420a117a32841c2b3474932e49fb54b";
/// Loopback redirect URI registered by the NCSPOT Spotify app for Web API login.
pub const WEB_API_REDIRECT_URI: &str = "http://127.0.0.1:8989/ncspot_login";
/// Client id for the librespot streaming OAuth flow.
pub const STREAMING_CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
/// Loopback redirect URI registered for the streaming OAuth app.
pub const STREAMING_REDIRECT_URI: &str = "http://127.0.0.1:8989/login";
/// The desktop client id that Spotify blocks on `api.spotify.com`.
/// Tokens for this client id must stay on the streaming path only.
pub const BLOCKED_WEB_CLIENT_ID: &str = STREAMING_CLIENT_ID;
/// Default Web API client id. Kept as a stable name for callers.
pub const DEFAULT_CLIENT_ID: &str = WEB_API_CLIENT_ID;
/// Default Web API loopback redirect URI.
pub const DEFAULT_REDIRECT_URI: &str = WEB_API_REDIRECT_URI;
/// Spotify authorize endpoint.
pub const DEFAULT_AUTHORIZE_URL: &str = "https://accounts.spotify.com/authorize";
/// Spotify token endpoint.
pub const DEFAULT_TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
/// Spotify Web API base URL.
pub const DEFAULT_API_BASE: &str = "https://api.spotify.com/v1";
/// LRCLIB API base URL.
pub const DEFAULT_LRCLIB_BASE: &str = "https://lrclib.net/api";
/// Lyrics.ovh base URL.
pub const DEFAULT_LYRICS_OVH_BASE: &str = "https://api.lyrics.ovh/v1";
/// `NetEase` API base URL.
pub const DEFAULT_NETEASE_BASE: &str = "https://music.163.com/api";
/// Apple Music iTunes search base URL.
pub const DEFAULT_ITUNES_BASE: &str = "https://itunes.apple.com/search";
/// Lyrical (Apple Music lyrics proxy) base URL.
pub const DEFAULT_LYRICAL_BASE: &str = "https://lyrics.paxsenix.org";
/// Default Connect device name shown by Spline.
pub const DEFAULT_DEVICE_NAME: &str = "Spline";

/// Scopes for the Spotify Web API OAuth client.
/// `user-personalized` is omitted because the Web API does not support it.
pub const WEB_API_SCOPES: &[&str] = &[
    "streaming",
    "app-remote-control",
    "user-read-email",
    "user-read-private",
    "user-library-read",
    "user-library-modify",
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    "user-read-playback-position",
    "user-top-read",
    "user-read-recently-played",
    "playlist-read-private",
    "playlist-read-collaborative",
    "playlist-modify-public",
    "playlist-modify-private",
    "user-follow-read",
    "user-follow-modify",
];

/// Scopes for the librespot streaming OAuth client.
pub const STREAMING_SCOPES: &[&str] = &[
    "user-read-playback-state",
    "user-modify-playback-state",
    "user-read-currently-playing",
    "app-remote-control",
    "streaming",
    "playlist-read-private",
    "playlist-read-collaborative",
    "playlist-modify-private",
    "playlist-modify-public",
    "user-follow-modify",
    "user-follow-read",
    "user-read-playback-position",
    "user-top-read",
    "user-read-recently-played",
    "user-library-modify",
    "user-library-read",
    "user-personalized",
    "user-read-email",
    "user-read-private",
];

/// Endpoint and identity configuration. Use [`SpotifyConfig::default`] for production.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpotifyConfig {
    /// Web API OAuth client id.
    pub client_id: String,
    /// Web API OAuth loopback redirect URI.
    pub redirect_uri: String,
    /// Web API OAuth scopes.
    pub scopes: Vec<String>,
    /// Streaming/librespot OAuth client id.
    pub streaming_client_id: String,
    /// Streaming/librespot OAuth loopback redirect URI.
    pub streaming_redirect_uri: String,
    /// Streaming/librespot OAuth scopes.
    pub streaming_scopes: Vec<String>,
    pub authorize_url: String,
    pub token_url: String,
    pub api_base: String,
    pub market: String,
    pub device_name: String,
    pub lrclib_base: String,
    pub lyrics_ovh_base: String,
    pub netease_base: String,
    pub itunes_base: String,
    pub lyrical_base: String,
    /// Start the integrated librespot player when streaming is compiled in.
    pub enable_streaming: bool,
    /// Route track-only search to the internal `searchDesktop` query.
    /// The internal query returns up to 50 tracks in one fast request.
    pub prefer_internal_search: bool,
}

impl Default for SpotifyConfig {
    fn default() -> Self {
        Self {
            client_id: WEB_API_CLIENT_ID.into(),
            redirect_uri: WEB_API_REDIRECT_URI.into(),
            scopes: WEB_API_SCOPES.iter().map(|s| (*s).to_string()).collect(),
            streaming_client_id: STREAMING_CLIENT_ID.into(),
            streaming_redirect_uri: STREAMING_REDIRECT_URI.into(),
            streaming_scopes: STREAMING_SCOPES.iter().map(|s| (*s).to_string()).collect(),
            authorize_url: DEFAULT_AUTHORIZE_URL.into(),
            token_url: DEFAULT_TOKEN_URL.into(),
            api_base: DEFAULT_API_BASE.into(),
            market: "US".into(),
            device_name: DEFAULT_DEVICE_NAME.into(),
            lrclib_base: DEFAULT_LRCLIB_BASE.into(),
            lyrics_ovh_base: DEFAULT_LYRICS_OVH_BASE.into(),
            netease_base: DEFAULT_NETEASE_BASE.into(),
            itunes_base: DEFAULT_ITUNES_BASE.into(),
            lyrical_base: DEFAULT_LYRICAL_BASE.into(),
            enable_streaming: true,
            prefer_internal_search: true,
        }
    }
}

impl SpotifyConfig {
    /// Build config from defaults plus `SPLINE_SPOTIFY_*` environment overrides.
    #[must_use]
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        let custom_web_id = env_string("SPLINE_SPOTIFY_CLIENT_ID");
        if let Some(value) = custom_web_id.clone() {
            cfg.client_id = value;
        }
        let custom_web_redirect = env_string("SPLINE_SPOTIFY_REDIRECT_URI");
        if let Some(value) = custom_web_redirect.clone() {
            cfg.redirect_uri = value;
        }
        // A custom Spotify Developer app registers `/login` by default.
        if custom_web_id.is_some()
            && custom_web_redirect.is_none()
            && cfg.client_id != WEB_API_CLIENT_ID
        {
            cfg.redirect_uri = STREAMING_REDIRECT_URI.into();
        }
        apply_env(&mut cfg, "SPLINE_SPOTIFY_STREAMING_CLIENT_ID", |v, cfg| {
            cfg.streaming_client_id = v;
        });
        apply_env(
            &mut cfg,
            "SPLINE_SPOTIFY_STREAMING_REDIRECT_URI",
            |v, cfg| {
                cfg.streaming_redirect_uri = v;
            },
        );
        apply_env(&mut cfg, "SPLINE_SPOTIFY_AUTHORIZE_URL", |v, cfg| {
            cfg.authorize_url = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_TOKEN_URL", |v, cfg| {
            cfg.token_url = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_API_BASE", |v, cfg| {
            cfg.api_base = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_MARKET", |v, cfg| {
            cfg.market = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_DEVICE_NAME", |v, cfg| {
            cfg.device_name = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_LRCLIB_BASE", |v, cfg| {
            cfg.lrclib_base = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_LYRICS_OVH_BASE", |v, cfg| {
            cfg.lyrics_ovh_base = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_NETEASE_BASE", |v, cfg| {
            cfg.netease_base = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_ITUNES_BASE", |v, cfg| {
            cfg.itunes_base = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_LYRICAL_BASE", |v, cfg| {
            cfg.lyrical_base = v;
        });
        if let Ok(value) = std::env::var("SPLINE_SPOTIFY_STREAMING") {
            let off = matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "off" | "no"
            );
            cfg.enable_streaming = !off;
        }
        if let Ok(value) = std::env::var("SPLINE_INTERNAL_SEARCH") {
            let off = matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "0" | "false" | "off" | "no"
            );
            cfg.prefer_internal_search = !off;
        }
        cfg
    }

    /// True when Web API and streaming OAuth use the same app and redirect.
    /// In that case one consent flow unlocks both tokens.
    #[must_use]
    pub fn shared_client_flow(&self) -> bool {
        !self.client_id.is_empty()
            && self.client_id != BLOCKED_WEB_CLIENT_ID
            && self.client_id == self.streaming_client_id
            && self.redirect_uri == self.streaming_redirect_uri
    }

    /// True when the configured Web API client id is the blocked desktop id.
    #[must_use]
    pub fn web_client_id_is_blocked(&self) -> bool {
        self.client_id == BLOCKED_WEB_CLIENT_ID
    }

    /// Trim trailing slashes from base URLs.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        self.api_base = trim_end(self.api_base);
        self.token_url = trim_end(self.token_url);
        self.authorize_url = trim_end(self.authorize_url);
        self.lrclib_base = trim_end(self.lrclib_base);
        self.lyrics_ovh_base = trim_end(self.lyrics_ovh_base);
        self.netease_base = trim_end(self.netease_base);
        self.itunes_base = trim_end(self.itunes_base);
        self.lyrical_base = trim_end(self.lyrical_base);
        self
    }
}

fn trim_end(url: String) -> String {
    url.trim_end_matches('/').to_string()
}

fn env_string(key: &str) -> Option<String> {
    let value = std::env::var(key).ok()?;
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn apply_env<F: FnOnce(String, &mut SpotifyConfig)>(cfg: &mut SpotifyConfig, key: &str, f: F) {
    if let Some(value) = env_string(key) {
        f(value, cfg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn defaults_use_separate_web_and_streaming_clients() {
        let cfg = SpotifyConfig::default();
        assert_eq!(cfg.client_id, WEB_API_CLIENT_ID);
        assert_eq!(cfg.redirect_uri, WEB_API_REDIRECT_URI);
        assert_eq!(cfg.streaming_client_id, STREAMING_CLIENT_ID);
        assert_eq!(cfg.streaming_redirect_uri, STREAMING_REDIRECT_URI);
        assert!(!cfg.shared_client_flow());
        assert!(!cfg.web_client_id_is_blocked());
        assert!(cfg.scopes.iter().any(|s| s == "streaming"));
        assert!(!cfg.scopes.iter().any(|s| s == "user-personalized"));
        assert!(cfg
            .streaming_scopes
            .iter()
            .any(|s| s == "user-personalized"));
    }

    #[test]
    fn custom_web_client_id_defaults_redirect_to_login() {
        let _guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let saved_id = std::env::var("SPLINE_SPOTIFY_CLIENT_ID").ok();
        let saved_redirect = std::env::var("SPLINE_SPOTIFY_REDIRECT_URI").ok();
        let saved_stream_id = std::env::var("SPLINE_SPOTIFY_STREAMING_CLIENT_ID").ok();
        std::env::set_var("SPLINE_SPOTIFY_CLIENT_ID", "custom-web-client");
        std::env::remove_var("SPLINE_SPOTIFY_REDIRECT_URI");
        std::env::remove_var("SPLINE_SPOTIFY_STREAMING_CLIENT_ID");
        let cfg = SpotifyConfig::from_env();
        assert_eq!(cfg.client_id, "custom-web-client");
        assert_eq!(cfg.redirect_uri, STREAMING_REDIRECT_URI);
        assert_eq!(cfg.streaming_client_id, STREAMING_CLIENT_ID);
        match saved_id {
            Some(value) => std::env::set_var("SPLINE_SPOTIFY_CLIENT_ID", value),
            None => std::env::remove_var("SPLINE_SPOTIFY_CLIENT_ID"),
        }
        match saved_redirect {
            Some(value) => std::env::set_var("SPLINE_SPOTIFY_REDIRECT_URI", value),
            None => std::env::remove_var("SPLINE_SPOTIFY_REDIRECT_URI"),
        }
        match saved_stream_id {
            Some(value) => std::env::set_var("SPLINE_SPOTIFY_STREAMING_CLIENT_ID", value),
            None => std::env::remove_var("SPLINE_SPOTIFY_STREAMING_CLIENT_ID"),
        }
    }
}
