//! Opt-in live probe for the internal Spotify web-player client (strand s16).
//!
//! Run from `app/`:
//! `cargo run -p spline-core --no-default-features --features mock --example internal_live_probe`
//!
//! This talks to Spotify production endpoints, mints an anonymous web-player
//! token from the live bundle, and prints only statuses/counts (no tokens).

use std::sync::Arc;

use serde_json::json;
use spline_core::spotify::internal::InternalClient;
use spline_core::spotify::internal_api;
use spline_core::storage::MemorySecretStore;

fn main() {
    let store = Arc::new(MemorySecretStore::default());
    let client = InternalClient::new(store);

    match client.anonymous_token() {
        Ok(token) => {
            let now = spline_core::spotify::internal::unix_now_ms();
            let ttl = token.expires_at_ms.saturating_sub(now) / 1000;
            println!(
                "anonymous token: OK (anonymous={}, expires_in={}s)",
                token.is_anonymous, ttl
            );
        }
        Err(err) => {
            println!("anonymous token: FAILED: {err}");
            return;
        }
    }

    let steps: [(&str, serde_json::Value); 4] = [
        (
            "browseAll",
            json!({
                "pagePagination": {"offset": 0, "limit": 10},
                "sectionPagination": {"offset": 0, "limit": 99},
                "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER"
            }),
        ),
        (
            "queryArtistRelated",
            json!({"uri": "spotify:artist:0OdUWJ0sBjDrqHygGUXeCF"}),
        ),
        (
            "queryTrackCreditsGroupedModal",
            json!({
                "trackUri": "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
                "contributorsLimit": 100,
                "contributorsOffset": 0,
                "enableAiDisclosure": false
            }),
        ),
        (
            "searchUsers",
            json!({"searchTerm": "spotify", "offset": 0, "limit": 10, "numberOfTopResults": 5}),
        ),
    ];

    for (op, variables) in steps {
        match client.persisted_query(op, variables, false) {
            Ok(value) => {
                let summary = match op {
                    "browseAll" => {
                        let all = internal_api::map_browse_all(&value);
                        format!(
                            "categories={}, sections={}",
                            all.categories.len(),
                            all.sections.len()
                        )
                    }
                    "queryArtistRelated" => {
                        let artists = internal_api::map_related_artists(&value);
                        format!("artists={}", artists.len())
                    }
                    "queryTrackCreditsGroupedModal" => {
                        let credits = internal_api::map_track_credits(
                            &value,
                            "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
                        );
                        format!(
                            "contributors={}, groups={}",
                            credits.contributors.len(),
                            credits.groups.len()
                        )
                    }
                    "searchUsers" => {
                        let users = internal_api::map_search_users(&value);
                        format!("users={}", users.len())
                    }
                    _ => "ok".to_string(),
                };
                println!("{op}: OK ({summary})");
            }
            Err(err) => println!("{op}: FAILED: {err}"),
        }
    }

    match client.spclient_get_json(
        "/user-profile-view/v3/profile/spotify",
        &[("market", "from_token".into())],
        false,
    ) {
        Ok(value) => {
            let profile = internal_api::map_user_profile(&value);
            println!(
                "user-profile-view spotify: OK (followers={:?}, playlists={})",
                profile.followers,
                profile.public_playlists.len()
            );
        }
        Err(err) => println!("user-profile-view spotify: FAILED: {err}"),
    }

    match client.spclient_get_json(
        "/inspiredby-mix/v2/seed_to_playlist/spotify:track:4cOdK2wGLETKBW3PvgPWqT",
        &[("response-format", "json".into())],
        false,
    ) {
        Ok(value) => {
            println!(
                "inspiredby-mix seed_to_playlist: OK (playlist={:?})",
                internal_api::map_radio_seed(&value)
            );
        }
        Err(err) => println!("inspiredby-mix seed_to_playlist: FAILED: {err}"),
    }

    match client.spclient_post_json(
        "/playlistextender/extendp/",
        &[],
        &json!({
            "playlistURI": "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M",
            "trackSkipIDs": [],
            "numResults": 5
        }),
        false,
    ) {
        Ok(value) => {
            let tracks = internal_api::map_playlist_recommendations(&value);
            println!("playlistextender: OK (tracks={})", tracks.len());
        }
        Err(err) => println!("playlistextender: FAILED: {err}"),
    }
}
