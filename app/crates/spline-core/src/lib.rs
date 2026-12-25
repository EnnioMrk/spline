//! Spline core library: models, backend abstraction, mock fixtures, theme
//! tokens, and cover rendering. UI-agnostic so both the egui app and tests use it.

#[cfg(any(feature = "streaming", feature = "local-audio"))]
pub mod audio_output;
pub mod backend;
pub mod cover;
pub mod dsp;
pub mod fixtures;
pub mod local;
pub mod local_player;
pub mod models;
pub mod prefetch;
pub mod queue;
pub mod spotify;
pub mod storage;
pub mod theme;

/// Open an external http(s) URL in the system browser. Returns false when
/// the URL is not http(s) or the browser could not be started.
#[must_use]
pub fn open_external(url: &str) -> bool {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return false;
    }
    open::that_detached(url).is_ok()
}
