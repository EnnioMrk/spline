//! Typed errors for the real Spotify backend.

use std::fmt;

/// Errors from auth, HTTP, playback, and lyrics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpotifyError {
    /// Missing credentials, client id, or config.
    NotConfigured(String),
    /// OAuth or token error that needs a new login.
    Auth(String),
    /// Spotify API returned a non-success status.
    Api { status: u16, message: String },
    /// Rate limited and retries are used up.
    RateLimited { status: u16, retry_after_secs: u64 },
    /// Network or transport error.
    Transport(String),
    /// Response could not be parsed.
    Parse(String),
    /// Operation has no Spotify API equivalent.
    Unsupported(String),
    /// Local audio player error.
    Playback(String),
}

impl fmt::Display for SpotifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotConfigured(msg) => write!(f, "not configured: {msg}"),
            Self::Auth(msg) => write!(f, "spotify auth error: {msg}"),
            Self::Api { status, message } => {
                write!(f, "spotify api error ({status}): {message}")
            }
            Self::RateLimited {
                status,
                retry_after_secs,
            } => write!(
                f,
                "spotify rate limited ({status}) after retries, retry after {retry_after_secs}s"
            ),
            Self::Transport(msg) => write!(f, "spotify transport error: {msg}"),
            Self::Parse(msg) => write!(f, "spotify response parse error: {msg}"),
            Self::Unsupported(msg) => write!(f, "spotify unsupported: {msg}"),
            Self::Playback(msg) => write!(f, "spotify playback error: {msg}"),
        }
    }
}

impl std::error::Error for SpotifyError {}

pub type SpotifyResult<T> = Result<T, SpotifyError>;
