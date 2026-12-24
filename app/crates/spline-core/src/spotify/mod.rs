//! Real Spotify backend internals: OAuth PKCE auth, Web API client, mapping,
//! lyrics providers, and librespot streaming behind the `streaming` feature.

pub mod api;
pub mod auth;
pub mod config;
pub mod error;
pub mod http;
pub mod lyrics;
#[cfg(feature = "streaming")]
pub mod streaming;
