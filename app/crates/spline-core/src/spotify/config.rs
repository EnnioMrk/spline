//! Runtime configuration for the real Spotify backend.
//! Environment variables can override each field.

/// Default public client id from the reference Spotify player (PKCE, no secret).
pub const DEFAULT_CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
/// Default loopback redirect URI. Register this exact URI on the Spotify app.
pub const DEFAULT_REDIRECT_URI: &str = "http://127.0.0.1:43827/callback";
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
/// Scopes needed by all backend features.
pub const OAUTH_SCOPES: &[&str] = &[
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
    pub client_id: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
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
}

impl Default for SpotifyConfig {
    fn default() -> Self {
        Self {
            client_id: DEFAULT_CLIENT_ID.into(),
            redirect_uri: DEFAULT_REDIRECT_URI.into(),
            scopes: OAUTH_SCOPES.iter().map(|s| (*s).to_string()).collect(),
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
        }
    }
}

impl SpotifyConfig {
    /// Build config from defaults plus `SPLINE_SPOTIFY_*` environment overrides.
    #[must_use]
    pub fn from_env() -> Self {
        let mut cfg = Self::default();
        apply_env(&mut cfg, "SPLINE_SPOTIFY_CLIENT_ID", |v, cfg| {
            cfg.client_id = v;
        });
        apply_env(&mut cfg, "SPLINE_SPOTIFY_REDIRECT_URI", |v, cfg| {
            cfg.redirect_uri = v;
        });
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
        cfg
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

fn apply_env<F: FnOnce(String, &mut SpotifyConfig)>(cfg: &mut SpotifyConfig, key: &str, f: F) {
    if let Ok(value) = std::env::var(key) {
        let value = value.trim();
        if !value.is_empty() {
            f(value.to_string(), cfg);
        }
    }
}
