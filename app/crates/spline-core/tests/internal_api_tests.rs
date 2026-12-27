//! Offline tests for the internal web-player API layer: fixture parsing,
//! TOTP/token flow against a local HTTP server, cookie handling, caches, and
//! mock fixtures. No external network is used.

mod support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use spline_core::backend::real::RealBackend;
use spline_core::backend::{Backend, BackendResult};
use spline_core::models::*;
use spline_core::spotify::auth::{TOKEN_STORE_KEY, WEB_TOKEN_STORE_KEY};
use spline_core::spotify::error::SpotifyError;
use spline_core::spotify::http::{RateLimitGate, RateLimitPolicy};
use spline_core::spotify::internal::{
    derive_totp_key, extract_main_bundle_url, parse_bundle_secrets, totp_code, InternalClient,
    InternalEndpoints, InternalRateLimitGates, SessionTokenProvider, SessionTokens, WebToken,
    WEB_COOKIE_KEY,
};
use spline_core::spotify::internal_api::*;
use spline_core::spotify::internal_pq::{
    lookup_operation, persisted_query_body, PERSISTED_QUERIES,
};
use spline_core::storage::{MemorySecretStore, SecretStore};

use support::{test_config, valid_token, Request, Response, TestServer};

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("internal")
        .join(name);
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("read fixture {}: {err}", path.display()));
    serde_json::from_str(&raw).unwrap_or_else(|err| panic!("parse fixture {name}: {err}"))
}

fn temp_cache_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "spline-internal-{tag}-{}-{nanos}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

// ---------------------------------------------------------------------------
// Fixture parsing tests
// ---------------------------------------------------------------------------

#[test]
fn browse_all_fixture_maps_categories_and_sections() {
    let value = fixture("browse_all.json");
    let all = map_browse_all(&value);
    assert!(
        all.categories.len() >= 40,
        "categories: {}",
        all.categories.len()
    );
    let music = all
        .categories
        .iter()
        .find(|c| c.title == "Music")
        .expect("Music category");
    assert_eq!(music.uri, "spotify:page:0JQ5DAqbMKFSi39LMRT0Cy");
    assert!(music.cover.contains("scdn.co"));
    assert_eq!(music.background_color.as_deref(), Some("#e8115b"));
    let new_releases = all
        .categories
        .iter()
        .find(|c| c.title == "New Releases")
        .expect("New Releases category");
    assert_eq!(new_releases.id, "0JQ5DAqbMKFz6FAsUtgAab");
    assert_ne!(all.sections.len(), 0);
    let grid = all
        .sections
        .iter()
        .find(|s| s.kind == "BrowseGridSectionData")
        .expect("grid section");
    assert_eq!(grid.title, "Browse all");
    assert!(grid.items.len() >= 40);
}

#[test]
fn browse_page_fixture_maps_header_and_shelves() {
    let value = fixture("browse_page_music.json");
    let page = map_browse_page(&value, "spotify:page:0JQ5DAqbMKFSi39LMRT0Cy");
    assert_eq!(page.title, "Music");
    assert_eq!(page.color.as_deref(), Some("#DC148C"));
    assert!(
        page.sections.len() >= 6,
        "sections: {}",
        page.sections.len()
    );
    let discover = &page.sections[0];
    assert_eq!(discover.title, "Discover new music");
    assert_ne!(discover.items.len(), 0);
    let playlist_card = &discover.items[0];
    assert_eq!(playlist_card.kind, "playlist");
    assert_eq!(playlist_card.title, "New Music Friday France");
    assert!(playlist_card.cover.contains("scdn.co"));
    let playlist = playlist_card.playlist.as_ref().expect("playlist model");
    assert_eq!(playlist.id, "37i9dQZF1DX742okrrpwah");
    assert_eq!(playlist.owner.name, "Spotify");

    let release_shelf = page
        .sections
        .iter()
        .find(|s| s.title == "Hand-picked new releases")
        .expect("album shelf");
    let album_card = release_shelf
        .items
        .iter()
        .find(|c| c.kind == "album")
        .expect("album card");
    assert_eq!(album_card.title, "Grand Theft Auto VI: Original Score");
    assert!(album_card
        .album
        .as_ref()
        .is_some_and(|a| !a.artists.is_empty()));
}

#[test]
fn browse_section_fixture_maps_items_with_hint_uri() {
    let value = fixture("browse_section_discover.json");
    let section = map_browse_section(&value, "spotify:section:0JQ5IMCbQBLzwPB4c0tWSP");
    assert_eq!(section.title, "Discover new music");
    assert_eq!(
        section.uri.as_deref(),
        Some("spotify:section:0JQ5IMCbQBLzwPB4c0tWSP")
    );
    assert_eq!(section.items.len(), 2);
    assert!(section.items.iter().all(|c| c.kind == "playlist"));
    assert!(section.total.is_some());
}

#[test]
fn related_artists_fixture_maps_artist_models() {
    let value = fixture("artist_related.json");
    let artists = map_related_artists(&value);
    assert!(artists.len() >= 5);
    let shins = artists
        .iter()
        .find(|a| a.name == "The Shins")
        .expect("The Shins");
    assert_eq!(shins.id, "4LG4Bs1Gadht7TCrMytQUO");
    assert_eq!(shins.uri, "spotify:artist:4LG4Bs1Gadht7TCrMytQUO");
    assert!(shins.avatar.contains("scdn.co"));
}

#[test]
fn track_credits_fixture_groups_roles_and_sources() {
    let value = fixture("track_credits.json");
    let credits = map_track_credits(&value, "spotify:track:4cOdK2wGLETKBW3PvgPWqT");
    assert_eq!(credits.contributors.len(), 17);
    let groups: Vec<&str> = credits.groups.iter().map(|g| g.name.as_str()).collect();
    assert!(groups.contains(&"Artist"));
    assert!(groups.contains(&"Composition & Lyrics"));
    assert!(groups.contains(&"Production & Engineering"));
    assert!(groups.contains(&"Performers"));
    let artist_group = credits.groups.iter().find(|g| g.name == "Artist").unwrap();
    assert_eq!(artist_group.contributors[0].name, "Rick Astley");
    assert_eq!(
        artist_group.contributors[0].uri.as_deref(),
        Some("spotify:artist:0gxyHStUsqpMadRV0Di1Qt")
    );
    assert!(credits.sources.iter().any(|s| s.contains("BMG")));
    let total: usize = credits.groups.iter().map(|g| g.contributors.len()).sum();
    assert_eq!(total, credits.contributors.len());
    assert!(!credits.contributors[0].has_ai_attribution);
}

#[test]
fn search_users_fixture_maps_user_refs() {
    let value = fixture("search_users.json");
    let users = map_search_users(&value);
    assert!(users.len() >= 2);
    let spotify = &users[0];
    assert_eq!(spotify.id, "spotify");
    assert_eq!(spotify.uri, "spotify:user:spotify");
    assert_eq!(spotify.name, "Spotify");
    assert!(spotify.avatar.contains("scdn.co"));
    let item = search_user_item(spotify);
    assert_eq!(item.kind, "user");
    assert_eq!(item.subtitle, "@spotify");
    assert!(item.round);
}

#[test]
fn profile_fixture_maps_counts_and_public_playlists() {
    let value = fixture("profile_spotify.json");
    let profile = map_user_profile(&value);
    assert_eq!(profile.id, "spotify");
    assert_eq!(profile.uri, "spotify:user:spotify");
    assert_eq!(profile.username, "spotify");
    assert_eq!(profile.name, "Spotify");
    assert_eq!(profile.followers, Some(12_147_065));
    assert_eq!(profile.following, Some(327));
    assert!(profile.avatar.contains("scdn.co"));
    assert_ne!(profile.public_playlists.len(), 0);
    let first = &profile.public_playlists[0];
    assert_eq!(first.uri, "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M");
    assert_eq!(first.name, "Today’s Top Hits");
    assert_eq!(first.owner.name, "Spotify");
    assert!(profile.total_public_playlists.is_some());
}

#[test]
fn npv_fixtures_map_artist_bio_stats_concerts_credits_and_preview() {
    let npv = fixture("npv_artist.json");
    let about = fixture("artist_about.json");
    let supplemental = fixture("npv_supplemental.json");
    let preview = fixture("track_preview.json");
    let canvas = fixture("canvas.json");
    let panel = map_npv_panel(
        "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
        Some(&npv),
        Some(&about),
        Some(&supplemental),
        Some(&canvas),
        Some(&preview),
        None,
    );
    let artist = panel.artist.as_ref().expect("artist panel");
    assert_eq!(artist.artist.name, "Band of Horses");
    assert_eq!(artist.monthly_listeners, Some(3_340_402));
    assert_eq!(artist.followers, Some(1_107_802));
    assert_eq!(artist.world_rank, None, "worldRank 0 means unranked");
    assert_eq!(artist.top_cities.len(), 5);
    assert_eq!(artist.top_cities[0].city, "London");
    assert!(artist
        .bio
        .as_deref()
        .is_some_and(|b| b.contains("Band of Horses")));
    assert!(artist.external_links.iter().any(|l| l.name == "INSTAGRAM"));
    assert_eq!(artist.verified, Some(true));
    assert!(artist.header_image.is_some());
    assert!(panel.concerts.iter().any(|c| c.city == "Columbia"));
    assert!(panel
        .concerts
        .iter()
        .any(|c| c.title.contains("Zermatt Unplugged")));
    assert!(panel
        .credits
        .contributors
        .iter()
        .any(|c| c.name == "Rick Astley"));
    assert_eq!(
        panel.preview_url.as_deref(),
        Some("https://p.scdn.co/mp3-preview/40a780b231e5ed130483bec7917b6c9a4f8a4708")
    );
    assert_eq!(panel.canvas_url, None);
    assert_eq!(panel.merch.len(), 0);
}

#[test]
fn npv_map_parses_documented_merch_and_related_video_shapes() {
    let npv = json!({
        "data": {
            "artistUnion": {
                "id": "a1",
                "uri": "spotify:artist:a1",
                "profile": {"name": "Test Artist", "externalLinks": {"items": [{"name": "SITE", "url": "https://example.com"}]}},
                "stats": {"followers": 10, "monthlyListeners": 20, "worldRank": 5, "topCities": {"items": []}},
                "goods": {"concerts": {"items": []}}
            },
            "trackUnion": {
                "canvas": {"url": "https://i.scdn.co/canvas.mp4"},
                "creditsTrait": {"contributors": {"items": []}, "sources": {"items": []}},
                "merch": {"items": [{
                    "uri": "https://shop.example.com/item",
                    "nameV2": "Tour Tee",
                    "price": "€28.00",
                    "url": "https://shop.example.com/item",
                    "image": {"sources": [{"height": 300, "url": "https://i.scdn.co/tee.jpg"}]}
                }], "totalCount": 1},
                "relatedVideos": {"items": [{
                    "uri": "spotify:video:v1",
                    "trackOfVideo": {"data": {
                        "uri": "spotify:track:t1",
                        "name": "Official Video",
                        "artists": {"items": [{"profile": {"name": "Test Artist"}}]},
                        "albumOfTrack": {"coverArt": {"sources": [{"height": 300, "url": "https://i.scdn.co/v.jpg"}]}}
                    }}
                }], "totalCount": 1}
            }
        }
    });
    let panel = map_npv_panel("spotify:track:t1", Some(&npv), None, None, None, None, None);
    assert_eq!(panel.merch.len(), 1);
    assert_eq!(panel.merch[0].name, "Tour Tee");
    assert_eq!(panel.merch[0].price.as_deref(), Some("€28.00"));
    assert_eq!(
        panel.merch[0].image.as_deref(),
        Some("https://i.scdn.co/tee.jpg")
    );
    assert_eq!(panel.related_videos.len(), 1);
    assert_eq!(panel.related_videos[0].title, "Official Video");
    assert_eq!(
        panel.related_videos[0].artist.as_deref(),
        Some("Test Artist")
    );
    assert_eq!(
        panel.canvas_url.as_deref(),
        Some("https://i.scdn.co/canvas.mp4")
    );
    assert_eq!(panel.artist.as_ref().unwrap().world_rank, Some(5));
}

#[test]
fn search_desktop_fixture_maps_tracks() {
    let value = fixture("search_desktop.json");
    let tracks = map_search_desktop_tracks(&value);
    assert_eq!(tracks.len(), 4);
    let creep = &tracks[0];
    assert_eq!(creep.id, "70LcF31zb1H0PyJoS1Sx1r");
    assert_eq!(creep.name, "Creep");
    assert_eq!(creep.artists[0].name, "Radiohead");
    assert_eq!(creep.album.name, "Pablo Honey");
    assert_eq!(creep.duration_ms, 238_640);
    assert!(creep.cover.contains("scdn.co"));
}

#[test]
fn search_desktop_fixture_maps_all_sections_and_filters() {
    let value = fixture("search_desktop_all.json");
    let artists = map_search_desktop_artists(&value);
    assert_eq!(artists.len(), 2);
    assert_eq!(artists[0].name, "Radiohead");
    assert_eq!(artists[0].uri, "spotify:artist:4Z8W4fKeB5YxbusRsdQVPb");
    assert!(
        artists[0].avatar.contains("scdn.co"),
        "avatar: {}",
        artists[0].avatar
    );

    let albums = map_search_desktop_albums(&value);
    assert_eq!(albums.len(), 2);
    assert_eq!(albums[0].name, "OK Computer");
    assert_eq!(albums[0].id, "6dVIqQ8qmQ5GBnJ9shOYGE");
    assert_eq!(albums[0].year, 1997);
    assert_eq!(albums[0].album_type, "album");
    assert_eq!(albums[0].artists[0].name, "Radiohead");
    assert!(albums[0].cover.contains("scdn.co"));

    let playlists = map_search_desktop_playlists(&value);
    assert_eq!(playlists.len(), 2);
    assert_eq!(playlists[0].name, "Radiohead: The Best Of");
    assert_eq!(playlists[0].id, "4nwraBsKCSPIslOKj9532e");
    assert_eq!(playlists[0].owner.name, "manuugl");
    assert_eq!(playlists[0].owner.id, "manu.gimenez-ar");
    assert_eq!(playlists[0].owner.uri, "spotify:user:manu.gimenez-ar");
    assert!(playlists[0].owner.avatar.contains("scdn.co"));
    assert!(playlists[0].cover.contains("spotifycdn"));
    assert!(playlists[0].description.is_some());

    let shows = map_search_desktop_shows(&value);
    assert_eq!(shows.len(), 2);
    assert_eq!(shows[0].name, "Radiohead");
    assert_eq!(shows[0].id, "06EgSE6ofUJLmP3xGk5C90");
    assert_eq!(shows[0].uri, "spotify:show:06EgSE6ofUJLmP3xGk5C90");
    assert_eq!(shows[0].publisher, "Mau Barrera 1");
    assert!(shows[0].cover.contains("scdn.co"));

    let episodes = map_search_desktop_episodes(&value);
    assert_eq!(episodes.len(), 2);
    let episode = &episodes[0];
    assert_eq!(episode.id, "1CpnwB84ArTOeDHhVSexNE");
    assert_eq!(episode.show_id, "1F0CfGx59yll4Tao0ADt5Z");
    assert_eq!(episode.show_name, "C'est Lenoir");
    assert_eq!(episode.publisher, "France Inter");
    assert_eq!(episode.duration_ms, 3_244_382);
    assert_eq!(
        episode.release_date.as_deref(),
        Some("1995-02-21T14:11:00Z")
    );
    assert!(!episode.explicit);
    assert!(episode.is_playable);
    assert_eq!(episode.is_played, Some(false));
    assert!(episode.cover.contains("scdn.co"));

    let books = map_search_desktop_audiobooks(&value);
    assert_eq!(books.len(), 2);
    assert_eq!(books[0].name, "Radiohead: Ok Computer, Not Ok Human");
    assert_eq!(books[0].id, "0G7l6lJyNqUUtyNLdgR8s9");
    assert_eq!(books[0].authors, vec!["David Williams".to_string()]);
    assert!(books[0].description.is_some());
    assert!(books[0].cover.contains("scdn.co"));

    let users = map_search_users(&value);
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].name, "Radiohead Office Charts");
    assert_eq!(users[0].id, "1lraw41j34xwqf7jy3zcsgbdv");
    assert_eq!(users[0].uri, "spotify:user:1lraw41j34xwqf7jy3zcsgbdv");
    assert!(users[0].avatar.contains("scdn.co"));

    let all = map_search_desktop_items(&value, "all");
    let kinds: Vec<&str> = all.iter().map(|item| item.kind.as_str()).collect();
    assert_eq!(
        kinds,
        vec![
            "track",
            "track",
            "track",
            "track",
            "artist",
            "artist",
            "album",
            "album",
            "playlist",
            "playlist",
            "show",
            "show",
            "episode",
            "episode",
            "audiobook",
            "audiobook"
        ]
    );
    assert!(all[0].track.is_some());
    assert_eq!(all[4].meta, None);
    assert_eq!(all[6].subtitle, "Radiohead · 1997");
    assert_eq!(all[6].meta.as_deref(), Some("album"));
    assert_eq!(all[8].subtitle, "Playlist · manuugl");
    assert_eq!(all[10].subtitle, "Podcast · Mau Barrera 1");
    assert_eq!(all[12].subtitle, "Episode · C'est Lenoir");
    assert_eq!(all[12].meta.as_deref(), Some("1995-02-21T14:11:00Z"));
    assert_eq!(all[14].subtitle, "Audiobook · David Williams");

    assert_eq!(map_search_desktop_items(&value, "songs").len(), 4);
    assert!(map_search_desktop_items(&value, "artists")
        .iter()
        .all(|i| i.kind == "artist"));
    assert_eq!(map_search_desktop_items(&value, "albums").len(), 2);
    assert_eq!(map_search_desktop_items(&value, "playlists").len(), 2);
    assert_eq!(map_search_desktop_items(&value, "shows").len(), 2);
    assert_eq!(map_search_desktop_items(&value, "episodes").len(), 2);
    assert_eq!(map_search_desktop_items(&value, "audiobooks").len(), 2);
    let user_items = map_search_desktop_items(&value, "users");
    assert_eq!(user_items.len(), 1);
    assert_eq!(user_items[0].kind, "user");
    assert_eq!(user_items[0].subtitle, "@1lraw41j34xwqf7jy3zcsgbdv");
}

#[test]
fn radio_and_recommendations_fixtures_map_to_models() {
    let radio = fixture("radio_track.json");
    assert_eq!(
        map_radio_seed(&radio).as_deref(),
        Some("spotify:playlist:37i9dQZF1E8NRjNUGTUFgD")
    );
    let recs = fixture("extendp.json");
    let tracks = map_playlist_recommendations(&recs);
    assert_eq!(tracks.len(), 5);
    let first = &tracks[0];
    assert_eq!(first.name, "oh yeah?");
    assert_eq!(first.artists[0].name, "Steve Lacy");
    assert_eq!(
        first.artists[0].uri,
        "spotify:artist:57vWImR43h4CaDao012Ofp"
    );
    assert_eq!(first.album.name, "Oh yeah?");
    assert_eq!(first.duration_ms, 170_584);
    assert!(first.explicit);
    assert_eq!(first.popularity, Some(88));
    assert!(first.cover.contains("scdn.co"));
    assert_eq!(first.uri, "spotify:track:22NHkFYbgxB2Zirj29Gbp8");
}

#[test]
fn friend_feed_and_buddy_list_fixtures_map_and_normalize() {
    let feed = fixture("friend_feed.json");
    let rows = map_friend_feed(&feed);
    assert_eq!(rows.len(), 2, "one row per user, newest kept");
    assert_eq!(rows[0].username, "maya");
    assert_eq!(rows[0].track_uri, "spotify:track:70LcF31zb1H0PyJoS1Sx1r");
    assert!(rows[0].is_playing);
    assert!(rows[0].timestamp_ms > 1_700_000_000_000);
    let jonas = rows.iter().find(|r| r.username == "jonas").unwrap();
    assert_eq!(
        jonas.context_uri.as_deref(),
        Some("spotify:artist:4Z8W4fKeB5YxbusRsdQVPb")
    );

    let buddy = fixture("buddy_list.json");
    let friends = map_buddy_list(&buddy);
    assert_eq!(friends.len(), 1);
    assert_eq!(friends[0].username, "priya");
    assert_eq!(friends[0].user_name, "Priya Nair");
    assert_eq!(friends[0].track_name, "Creep");
    assert_eq!(friends[0].artist_name, "Radiohead");
    assert_eq!(friends[0].context_name.as_deref(), Some("Today's Top Hits"));
}

#[test]
fn hidden_state_and_blend_fixtures_map() {
    let value = fixture("hidden_states.json");
    let visible = map_friend_hidden_state(&value["h"]);
    assert_eq!(visible.state, "VISIBLE_CAN_HIDE");
    assert!(!visible.hidden && visible.can_hide && !visible.can_unhide);
    let hidden = map_friend_hidden_state(&value["h2"]);
    assert!(hidden.hidden && !hidden.can_hide && hidden.can_unhide);
    let not_eligible = map_friend_hidden_state(&value["n"]);
    assert_eq!(not_eligible.state, "NOT_ELIGIBLE");
    assert!(!not_eligible.hidden && !not_eligible.can_hide && !not_eligible.can_unhide);

    let created = map_blend_create(&fixture("blend_create.json")).expect("blend create");
    assert_eq!(created.invite_id.as_deref(), Some("AbCdEf123456"));
    assert_eq!(
        created.invite_url.as_deref(),
        Some("https://open.spotify.com/blend/taste-match/AbCdEf123456")
    );
    assert!(!created.joined);

    let joined = map_blend_join(
        &fixture("blend_join.json"),
        "https://open.spotify.com/blend/invitation/AbCdEf123456",
    );
    assert!(joined.joined);
    assert_eq!(
        joined.playlist_uri.as_deref(),
        Some("spotify:playlist:blend123")
    );
    assert_eq!(joined.members.len(), 2);
    assert_eq!(joined.members[1].name, "Maya Chen");

    let view = map_blend_view(&fixture("blend_view.json"));
    assert_eq!(view.page_type.as_deref(), Some("READY_TO_JOIN_EMPTY_BLEND"));
    assert_eq!(view.title.as_deref(), Some("Join this Blend"));
    assert!(!view.joined);
    assert_eq!(view.members.len(), 1);
}

#[test]
fn account_info_maps_profile_and_plan_attributes() {
    let profile = fixture("profile_attributes_ok.json");
    let account = fixture("account_attributes_ok.json");
    let public = fixture("profile_spotify.json");
    let info = map_account_info(Some(&profile), Some(&account), Some(&public));
    assert_eq!(info.username, "alex");
    assert_eq!(info.name, "Alex Rivera");
    assert_eq!(info.uri, "spotify:user:alex");
    assert_eq!(info.product.as_deref(), Some("PREMIUM"));
    assert_eq!(info.plan_name.as_deref(), Some("Premium · Individual"));
    assert_eq!(
        info.plan_description.as_deref(),
        Some("Ad-free music listening")
    );
    assert_eq!(info.is_premium, Some(true));
    assert_eq!(info.country.as_deref(), Some("US"));
    assert_eq!(info.followers, Some(12_147_065));
    assert!(info.avatar.contains("scdn.co"));

    // Missing account attributes must not invent a plan.
    let unknown = map_account_info(Some(&profile), None, None);
    assert!(unknown.plan_name.is_none());
    assert!(unknown.product.is_none());
    assert!(unknown.is_premium.is_none());
}

#[test]
fn operation_table_and_persisted_query_shape_are_complete() {
    assert!(PERSISTED_QUERIES.len() >= 25);
    let op = lookup_operation("browseAll").unwrap();
    assert_eq!(op.hash.len(), 64);
    let body = persisted_query_body(op.name, op.hash, &json!({"page": 1}));
    assert_eq!(body["operationName"], "browseAll");
    assert_eq!(body["extensions"]["persistedQuery"]["version"], 1);
    let fallback = lookup_operation("queryArtistConcerts").unwrap();
    assert_eq!(fallback.name, "ArtistConcerts");
}

#[test]
fn totp_helpers_match_captured_fragment() {
    let bundle =
        r#"x={secret:"{iOFn;4}<1PFYKPV?5{%u14]M>/V0hDH",version:59};y={secret:"other",version:61}"#;
    let secrets = parse_bundle_secrets(bundle);
    let best = secrets.into_iter().max_by_key(|s| s.version).unwrap();
    assert_eq!(best.version, 61);
    let key = derive_totp_key("{iOFn;4}<1PFYKPV?5{%u14]M>/V0hDH").unwrap();
    assert_eq!(totp_code(&key, 1_798_119_954), "307047");
    // Token Debug never prints the access token.
    let token = WebToken {
        access_token: "secret-access-token".into(),
        client_id: "web-client".into(),
        expires_at_ms: 123,
        is_anonymous: true,
        client_token: None,
    };
    let debug = format!("{token:?}");
    assert!(!debug.contains("secret-access-token"));
    assert!(debug.contains("<redacted>"));
    let html = r#"<script src="/cdn/build/web-player/web-player.abcd1234.js"></script>"#;
    assert!(extract_main_bundle_url(html, "https://open.spotify.com")
        .unwrap()
        .ends_with("web-player.abcd1234.js"));
}

// ---------------------------------------------------------------------------
// InternalClient against a local HTTP server
// ---------------------------------------------------------------------------

struct ServerState {
    html: Arc<AtomicUsize>,
    tokens: Arc<AtomicUsize>,
    clienttokens: Arc<AtomicUsize>,
    rate_limit: Arc<AtomicUsize>,
}

fn internal_test_server() -> (TestServer, ServerState) {
    let state = ServerState {
        html: Arc::new(AtomicUsize::new(0)),
        tokens: Arc::new(AtomicUsize::new(0)),
        clienttokens: Arc::new(AtomicUsize::new(0)),
        rate_limit: Arc::new(AtomicUsize::new(0)),
    };
    let html = Arc::clone(&state.html);
    let tokens = Arc::clone(&state.tokens);
    let ct = Arc::clone(&state.clienttokens);
    let rl = Arc::clone(&state.rate_limit);
    let server = TestServer::start(move |req: &Request| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/") => {
                html.fetch_add(1, Ordering::SeqCst);
                Response::text(
                    200,
                    r#"<!doctype html><script src="/web-player.abc123.js"></script>"#,
                )
            }
            ("GET", "/web-player.abc123.js") => {
                Response::text(200, r#"var x={secret:"TESTSECRET",version:61};"#)
            }
            ("GET", "/api/server-time") => {
                Response::json(200, json!({"serverTime": 1_798_119_954u64}))
            }
            ("GET", "/api/token") => {
                tokens.fetch_add(1, Ordering::SeqCst);
                let query = &req.query;
                if query.get("totp").is_none_or(|t| t.len() != 6) {
                    return Response::json(400, json!({"error": "missing or bad totp"}));
                }
                if query.get("totpVer").map(String::as_str) != Some("61") {
                    return Response::json(400, json!({"error": "bad totp version"}));
                }
                let cookie = req.header("cookie").unwrap_or_default();
                let expires = now_ms() + 3_600_000;
                if query.get("reason").map(String::as_str) == Some("transport") {
                    if cookie.contains("sp_dc=cookie123") {
                        return Response::json(
                            200,
                            json!({
                                "accessToken": "user-token-456",
                                "clientId": "0123456789abcdef0123456789abcdef",
                                "accessTokenExpirationTimestampMs": expires,
                                "isAnonymous": false
                            }),
                        );
                    }
                    return Response::json(403, json!({"error": "blocked"}));
                }
                Response::json(
                    200,
                    json!({
                        "accessToken": "anon-token-123",
                        "clientId": "0123456789abcdef0123456789abcdef",
                        "accessTokenExpirationTimestampMs": expires,
                        "isAnonymous": true
                    }),
                )
            }
            ("GET", "/get_access_token") => Response::json(403, json!({"error": "blocked"})),
            ("POST", "/v1/clienttoken") => {
                ct.fetch_add(1, Ordering::SeqCst);
                Response::json(
                    200,
                    json!({
                        "granted_token": {
                            "token": "client-token-789",
                            "refreshAfterTimestampMs": now_ms() + 3_600_000
                        }
                    }),
                )
            }
            ("POST", "/pathfinder/v2/query") => {
                let body = req.json();
                let op = body["operationName"].as_str().unwrap_or_default();
                let vars = &body["variables"];
                if vars["searchTerm"] == "broken" {
                    return Response::json(
                        200,
                        json!({"errors": [{
                            "message": "PersistedQueryNotFound",
                            "extensions": {"code": "PERSISTED_QUERY_NOT_FOUND"}
                        }]}),
                    );
                }
                if vars["searchTerm"] == "ratelimit" {
                    let call = rl.fetch_add(1, Ordering::SeqCst);
                    if call == 0 {
                        return Response::json(
                            429,
                            json!({"error": {"status": 429, "message": "slow down"}}),
                        )
                        .with_header("retry-after", "0");
                    }
                    return Response::json(200, fixture("search_users.json"));
                }
                if vars["searchTerm"] == "ratelimit_slow" {
                    return Response::json(
                        429,
                        json!({"error": {"status": 429, "message": "slow down"}}),
                    )
                    .with_header("retry-after", "30");
                }
                if vars["searchTerm"] == "forbidden" {
                    return Response::json(
                        403,
                        json!({"error": {"status": 403, "message": "Client/request not allowed"}}),
                    );
                }
                match op {
                    "browseAll" => Response::json(200, fixture("browse_all.json")),
                    "browsePage" => Response::json(200, fixture("browse_page_music.json")),
                    "browseSection" => Response::json(200, fixture("browse_section_discover.json")),
                    "queryArtistRelated" => Response::json(200, fixture("artist_related.json")),
                    "queryTrackCreditsGroupedModal" => {
                        Response::json(200, fixture("track_credits.json"))
                    }
                    "searchUsers" => Response::json(200, fixture("search_users.json")),
                    "searchDesktop" => Response::json(200, fixture("search_desktop_all.json")),
                    "queryNpvArtist" => Response::json(200, fixture("npv_artist.json")),
                    "npvV2TrackSupplementalSections" => {
                        Response::json(200, fixture("npv_supplemental.json"))
                    }
                    "queryArtistAboutModal" => Response::json(200, fixture("artist_about.json")),
                    "trackPreview" => Response::json(200, fixture("track_preview.json")),
                    "canvas" => Response::json(200, fixture("canvas.json")),
                    "profileAttributes" => {
                        Response::json(200, fixture("profile_attributes_ok.json"))
                    }
                    "accountAttributes" => {
                        Response::json(200, fixture("account_attributes_ok.json"))
                    }
                    "home" => Response::json(200, fixture("home.json")),
                    "fetchPlaylist" => {
                        if vars["uri"]
                            .as_str()
                            .is_some_and(|u| u == "spotify:playlist:37i9dQZF1E8NRjNUGTUFgD")
                        {
                            Response::json(200, fixture("radio_playlist.json"))
                        } else {
                            Response::json(200, fixture("fetch_playlist.json"))
                        }
                    }
                    "fetchLibraryTracks" => Response::json(200, fixture("library_tracks.json")),
                    "libraryV3" => {
                        let filter = vars["filters"][0].as_str().unwrap_or_default();
                        let file = match filter {
                            "Artists" => "library_artists.json",
                            "Podcasts & Shows" => "library_shows.json",
                            "Audiobooks" => "library_audiobooks.json",
                            _ => "library_albums.json",
                        };
                        Response::json(200, fixture(file))
                    }
                    "getTrack" => Response::json(200, fixture("get_track.json")),
                    "getAudiobooksMetadata" => {
                        Response::json(200, fixture("audiobooks_metadata.json"))
                    }
                    "getAlbum" | "queryAlbumTracks" => Response::json(200, fixture("album.json")),
                    "queryArtistOverview" => Response::json(200, fixture("artist_overview.json")),
                    "queryShowMetadataV2" => {
                        if vars["uri"]
                            .as_str()
                            .is_some_and(|u| u.starts_with("spotify:audiobook:"))
                        {
                            Response::json(200, fixture("audiobook.json"))
                        } else {
                            Response::json(200, fixture("show.json"))
                        }
                    }
                    "queryPodcastEpisodes" => Response::json(200, fixture("show_episodes.json")),
                    "queryBookChapters" => Response::json(200, fixture("audiobook_chapters.json")),
                    "getEpisodeOrChapter" => {
                        if vars["uri"]
                            .as_str()
                            .is_some_and(|u| u.starts_with("spotify:chapter:"))
                        {
                            Response::json(
                                200,
                                json!({"data": {"episodeUnionV2": {
                                    "__typename": "Chapter", "id": "c1", "uri": "spotify:chapter:c1",
                                    "name": "Chapter 1", "duration": {"totalMilliseconds": 120_000},
                                    "audiobookV2": {"data": {"__typename": "Audiobook", "uri": "spotify:audiobook:b1", "name": "Test Book"}}
                                }}}),
                            )
                        } else {
                            Response::json(200, fixture("episode.json"))
                        }
                    }
                    "fetchEntitiesForRecentlyPlayed" => {
                        Response::json(200, fixture("lookup_tracks.json"))
                    }
                    "addToLibrary"
                    | "removeFromLibrary"
                    | "addToPlaylist"
                    | "removeFromPlaylist"
                    | "moveItemsInPlaylist" => Response::json(200, json!({"data": {"ok": true}})),
                    _ => Response::json(200, json!({"data": {}})),
                }
            }
            ("GET", "/connect-state/v1/cluster") => {
                Response::json(200, fixture("cluster_empty.json"))
            }
            ("POST", "/context-resolve/v1/autoplay") => {
                Response::text(200, "\x0a\x10spotify:track:t1")
            }
            ("GET", path)
                if path.starts_with("/recently-played/v3/user/")
                    && path.ends_with("/recently-played") =>
            {
                Response::json(200, fixture("recents.json"))
            }
            ("POST", "/playlist/v2/playlist") => {
                Response::json(200, json!({"uri": "spotify:playlist:new1"}))
            }
            ("POST", path)
                if path.starts_with("/playlist/v2/playlist/") && path.ends_with("/changes") =>
            {
                Response::json(200, json!({"revision": "1"}))
            }
            ("POST", path)
                if path.starts_with("/playlist/v2/playlist/")
                    && path.ends_with("/register-image") =>
            {
                Response::json(200, json!({"picture": "pic1"}))
            }
            ("POST", path)
                if path.starts_with("/playlist/v2/user/")
                    && path.ends_with("/rootlist/changes") =>
            {
                Response::json(200, json!({"revision": "1"}))
            }
            ("POST", "/v4/playlist") => Response::json(200, json!({"uploadToken": "up1"})),
            ("GET", path)
                if path.starts_with("/playlist/v2/user/") && path.ends_with("/rootlist") =>
            {
                Response::json(200, fixture("rootlist.json"))
            }
            ("GET", path) if path.starts_with("/user-profile-view/v3/profile/") => {
                if path.ends_with("/following") {
                    return Response::json(200, fixture("following.json"));
                }
                if path.ends_with("/spotify") {
                    return Response::json(200, fixture("profile_spotify.json"));
                }
                Response::json(
                    200,
                    json!({
                        "uri": "spotify:user:alex",
                        "name": "Alex Rivera",
                        "image_url": "https://i.scdn.co/a.jpg",
                        "followers_count": 128,
                        "following_count": 84,
                        "public_playlists": []
                    }),
                )
            }
            ("POST", "/listening-activity/v1/feed") => {
                Response::json(200, fixture("friend_feed.json"))
            }
            ("POST", "/listening-activity/v1/hidden/state") => {
                Response::json(200, json!({"state": "VISIBLE_CAN_HIDE"}))
            }
            ("PUT", "/listening-activity/v1/hide") => Response::empty(204),
            ("POST", "/blend-invitation/v1/generate") => {
                Response::json(200, fixture("blend_create.json"))
            }
            ("PUT", path) if path.starts_with("/blend-invitation/v2/join/") => {
                Response::json(200, fixture("blend_join.json"))
            }
            ("PUT", "/blend-invitation/v1/leave") => Response::empty(204),
            ("GET", "/v1/search") => Response::json(
                200,
                json!({
                    "tracks": support::paging(
                        vec![support::track_json("fallback-1", "Web Fallback")],
                        None,
                        1
                    )
                }),
            ),
            ("GET", path) if path.starts_with("/inspiredby-mix/v2/seed_to_playlist/") => {
                Response::json(200, fixture("radio_track.json"))
            }
            ("POST", "/playlistextender/extendp/") => Response::json(200, fixture("extendp.json")),
            ("GET", "/v1/playlists/37i9dQZF1E8NRjNUGTUFgD") => Response::json(
                200,
                json!({
                    "id": "37i9dQZF1E8NRjNUGTUFgD",
                    "uri": "spotify:playlist:37i9dQZF1E8NRjNUGTUFgD",
                    "name": "Radio Mix",
                    "description": "mock radio",
                    "owner": {"id": "spotify", "display_name": "Spotify", "images": []},
                    "images": [{"url": "https://img.example/radio.jpg"}],
                    "tracks": {
                        "total": 1,
                        "items": [{
                            "added_at": "2026-01-01T00:00:00Z",
                            "track": {
                                "id": "4cOdK2wGLETKBW3PvgPWqT",
                                "uri": "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
                                "name": "Never Gonna Give You Up",
                                "artists": [{"id": "a1", "uri": "spotify:artist:a1", "name": "Rick Astley"}],
                                "album": {"id": "al1", "uri": "spotify:album:al1", "name": "Whenever You Need Somebody", "images": []},
                                "duration_ms": 212_000,
                                "explicit": false
                            }
                        }]
                    },
                    "public": true
                }),
            ),
            _ => Response::json(
                404,
                json!({"error": {"status": 404, "message": format!("unhandled {} {}", req.method, req.path)}}),
            ),
        }
    });
    (server, state)
}

fn endpoints_for(base: &str, cache_dir: Option<PathBuf>) -> InternalEndpoints {
    InternalEndpoints {
        open_base: base.to_string(),
        pathfinder_url: format!("{base}/pathfinder/v2/query"),
        spclient_base: base.to_string(),
        buddy_base: base.to_string(),
        clienttoken_url: format!("{base}/v1/clienttoken"),
        image_upload_url: format!("{base}/v4/playlist"),
        cache_dir,
    }
}

#[test]
fn token_flow_totp_headers_query_shape_and_disk_cache() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("flow");
    let store = Arc::new(MemorySecretStore::default());
    let client = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    );

    let value = client
        .persisted_query(
            "browseAll",
            json!({"pagePagination": {"offset": 0, "limit": 10}}),
            false,
        )
        .expect("browseAll");
    assert!(value.pointer("/data/browseStart").is_some());

    // Query body has the persisted-query shape and the bundled hash.
    let pathfinder = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/pathfinder/v2/query")
        .expect("pathfinder request");
    let body = pathfinder.json();
    assert_eq!(body["operationName"], "browseAll");
    assert_eq!(body["extensions"]["persistedQuery"]["version"], 1);
    assert_eq!(
        body["extensions"]["persistedQuery"]["sha256Hash"],
        lookup_operation("browseAll").unwrap().hash
    );
    // Browser-like headers, Bearer token, and client-token.
    let auth = pathfinder.header("authorization").unwrap_or_default();
    assert_eq!(auth, "Bearer anon-token-123");
    assert_eq!(pathfinder.header("app-platform"), Some("WebPlayer"));
    assert_eq!(
        pathfinder.header("origin"),
        Some("https://open.spotify.com")
    );
    assert_eq!(
        pathfinder.header("referer"),
        Some("https://open.spotify.com/")
    );
    assert_eq!(pathfinder.header("client-token"), Some("client-token-789"));
    assert!(pathfinder
        .header("user-agent")
        .unwrap_or_default()
        .contains("Mozilla/5.0"));
    assert_eq!(pathfinder.header("accept-language"), Some("en"));

    // Token is cached across calls; bundle is cached on disk.
    let _ = client
        .persisted_query("browseAll", json!({}), false)
        .unwrap();
    assert_eq!(state.tokens.load(Ordering::SeqCst), 1);
    assert_eq!(state.html.load(Ordering::SeqCst), 1);
    assert!(cache_dir.join("web-player.js").exists());
    assert!(cache_dir.join("bundle-meta.json").exists());

    // Calling /api/token saw the computed TOTP for the bundle secret.
    let token_req = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/api/token")
        .unwrap();
    assert_eq!(
        token_req.query.get("totpVer").map(String::as_str),
        Some("61")
    );
    assert!(token_req
        .query
        .get("totp")
        .is_some_and(|code| code.len() == 6 && code.chars().all(|c| c.is_ascii_digit())));

    // A second client reuses the disk bundle without refetching the HTML.
    let store2 = Arc::new(MemorySecretStore::default());
    let client2 =
        InternalClient::with_endpoints(endpoints_for(&base, Some(cache_dir.clone())), store2);
    let _ = client2
        .persisted_query("searchUsers", json!({"searchTerm": "spotify"}), false)
        .unwrap();
    assert_eq!(state.html.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn user_cookie_is_stored_only_in_secret_store_and_mints_user_token() {
    let (server, _state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("cookie");
    let store = Arc::new(MemorySecretStore::default());
    let client = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    );

    // No cookie: a user-scoped call gives the clear Settings hint before any request.
    server.clear_requests();
    let err = client
        .spclient_post_json(
            "/listening-activity/v1/feed",
            &[],
            &json!({"unused": true}),
            true,
        )
        .unwrap_err();
    let text = err.to_string();
    assert!(text.contains("player session"), "{text}");
    assert!(
        !text.contains("oauth-fallback"),
        "bad OAuth fallback client id must be gone: {text}"
    );
    assert!(server
        .requests()
        .iter()
        .all(|r| r.path != "/listening-activity/v1/feed"));

    // Cookie is normalized and stored under the dedicated key; never logged.
    client
        .set_web_cookie(Some("  sp_dc=cookie123; sp_test=1 "))
        .unwrap();
    assert_eq!(
        store.get(WEB_COOKIE_KEY).unwrap().as_deref(),
        Some("cookie123")
    );
    let status = client.web_token_status();
    assert!(matches!(status, WebTokenStatus::User { .. }), "{status:?}");
    let token = client.user_token().unwrap();
    assert!(!token.is_anonymous);
    assert_eq!(token.access_token, "user-token-456");
    assert!(!format!("{token:?}").contains("user-token-456"));
    assert!(!format!("{client:?}").contains("cookie123"));

    server.clear_requests();
    let feed = client
        .spclient_post_json(
            "/listening-activity/v1/feed",
            &[],
            &json!({"unused": true, "resultLimit": 100}),
            true,
        )
        .expect("feed with user token");
    assert!(feed.get("entities").is_some());
    let feed_req = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/listening-activity/v1/feed")
        .unwrap();
    assert_eq!(
        feed_req.header("authorization"),
        Some("Bearer user-token-456")
    );
    assert_eq!(feed_req.method, "POST");

    // A rejected cookie gives a clear error and never echoes the cookie value.
    client.set_web_cookie(Some("sp_dc=badcookie")).unwrap();
    let err = client.user_token().unwrap_err().to_string();
    assert!(err.contains("sp_dc"), "{err}");
    assert!(!err.contains("badcookie"), "{err}");

    // Clearing removes it from the store.
    client.set_web_cookie(None).unwrap();
    assert!(store.get(WEB_COOKIE_KEY).unwrap().is_none());
    assert!(!client.has_web_cookie());
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn handles_persisted_query_not_found_403_and_429_once() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("errors");
    let store = Arc::new(MemorySecretStore::default());
    let client =
        InternalClient::with_endpoints(endpoints_for(&base, Some(cache_dir.clone())), store);

    let stale = client
        .persisted_query("searchDesktop", json!({"searchTerm": "broken"}), false)
        .unwrap_err();
    let text = stale.to_string();
    assert!(text.contains("rotated"), "{text}");
    assert!(text.contains("searchDesktop"), "{text}");
    assert!(text.contains("internal_pq.rs"), "{text}");

    server.clear_requests();
    let forbidden = client
        .persisted_query("searchDesktop", json!({"searchTerm": "forbidden"}), false)
        .unwrap_err();
    assert!(matches!(forbidden, SpotifyError::Api { status: 403, .. }));
    assert!(forbidden.to_string().contains("HTTP 403"));
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/pathfinder/v2/query")
            .count(),
        1,
        "403 is not retried in a loop"
    );

    let slow = client
        .persisted_query("searchUsers", json!({"searchTerm": "ratelimit"}), false)
        .expect("retry after 429 succeeds");
    assert!(slow.pointer("/data/searchV2/users").is_some());
    assert_eq!(state.rate_limit.load(Ordering::SeqCst), 2);
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn internal_429_with_long_retry_after_fails_fast_and_gates_requests() {
    let (server, _state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("slow429");
    let store = Arc::new(MemorySecretStore::default());
    let gate = RateLimitGate::new();
    let client =
        InternalClient::with_endpoints(endpoints_for(&base, Some(cache_dir.clone())), store)
            .with_rate_limit_gate(gate.clone());

    let start = std::time::Instant::now();
    let err = client
        .persisted_query(
            "searchUsers",
            json!({"searchTerm": "ratelimit_slow"}),
            false,
        )
        .unwrap_err();
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "429 blocked for {:?}",
        start.elapsed()
    );
    assert!(
        matches!(
            err,
            SpotifyError::RateLimited {
                status: 429,
                retry_after_secs
            } if (60..=64).contains(&retry_after_secs)
        ),
        "unexpected error: {err:?}"
    );
    let pathfinder_calls = server
        .requests()
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query")
        .count();
    assert_eq!(pathfinder_calls, 1);

    server.clear_requests();
    let start = std::time::Instant::now();
    let err = client
        .persisted_query(
            "searchUsers",
            json!({"searchTerm": "ratelimit_slow"}),
            false,
        )
        .unwrap_err();
    assert!(start.elapsed() < std::time::Duration::from_millis(500));
    assert!(matches!(err, SpotifyError::RateLimited { .. }));
    assert!(
        server.requests().is_empty(),
        "shared gate must stop the second request before HTTP"
    );
    assert!(gate.is_hold());
    assert!((1..=64).contains(&gate.retry_after_secs()));
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn real_backend_internal_methods_use_caches_and_route_users_search() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("backend");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    );
    let mut backend =
        RealBackend::with_config(test_config(&base), Some(store.clone())).with_internal(internal);

    // Browse JSON is mapped and cached.
    let all = backend.browse_all().expect("browse all");
    assert!(all.categories.len() >= 40);
    let page = backend
        .browse_page("spotify:page:0JQ5DAqbMKFSi39LMRT0Cy", 0, 0)
        .expect("browse page");
    assert_eq!(page.title, "Music");
    let section = backend
        .browse_section("spotify:section:0JQ5IMCbQBLzwPB4c0tWSP", 0, 20)
        .expect("browse section");
    assert_eq!(section.title, "Discover new music");
    backend.browse_all().expect("cached browse all");
    let browse_calls = server
        .requests()
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query" && r.json()["operationName"] == "browseAll")
        .count();
    assert_eq!(browse_calls, 1, "browseAll cached for 15 minutes");
    assert_eq!(state.html.load(Ordering::SeqCst), 1);

    // Phase 1 methods map real shapes.
    let related = backend.related_artists("0OdUWJ0sBjDrqHygGUXeCF").unwrap();
    assert!(related.iter().any(|a| a.name == "The Shins"));
    let credits = backend
        .track_credits("spotify:track:4cOdK2wGLETKBW3PvgPWqT")
        .unwrap();
    assert_eq!(credits.contributors.len(), 17);
    let profile = backend.user_profile("spotify").unwrap();
    assert_eq!(profile.followers, Some(12_147_065));
    let users = backend.search_users("spotify").unwrap();
    assert_eq!(users[0].name, "Spotify");
    let user_search = backend.search_page("spotify", "users", 0, 10).unwrap();
    assert_eq!(user_search.source.as_deref(), Some("spotify-internal"));
    assert_eq!(user_search.items[0].kind, "user");
    let tracks = backend.search_web_tracks("creep", 0, 50).unwrap();
    assert_eq!(tracks.items.len(), 4);
    assert_eq!(tracks.items[0].title, "Creep");
    let recs = backend
        .playlist_recommendations("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M", 5)
        .unwrap();
    assert_eq!(recs.len(), 5);
    let radio = backend
        .radio_for_seed("spotify:track:4cOdK2wGLETKBW3PvgPWqT")
        .unwrap();
    assert_eq!(radio.playlist.name, "Radio Mix");
    assert_eq!(radio.track_list.len(), 1);

    // Now Playing panel combines queries and preview.
    let panel = backend
        .now_playing_panel(
            "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
            Some("spotify:artist:0OdUWJ0sBjDrqHygGUXeCF"),
        )
        .unwrap();
    assert_eq!(panel.artist.as_ref().unwrap().artist.name, "Band of Horses");
    assert!(panel
        .credits
        .contributors
        .iter()
        .any(|c| c.name == "Rick Astley"));
    assert!(panel.preview_url.is_some());

    // Web cookie flow: set -> User status -> friend feed/hidden state -> clear -> Anonymous.
    backend.set_web_cookie(Some("sp_dc=cookie123")).unwrap();
    assert_eq!(
        store.get(WEB_COOKIE_KEY).unwrap().as_deref(),
        Some("cookie123")
    );
    let status = backend.web_token_status();
    assert_eq!(
        status,
        WebTokenStatus::User {
            name: Some("Alex Rivera".into())
        }
    );
    let rows = backend.friend_activity().unwrap();
    assert_eq!(rows.len(), 2);
    let hidden = backend.friend_hidden_state("maya").unwrap();
    assert_eq!(hidden.state, "VISIBLE_CAN_HIDE");
    backend.friend_hide("maya", true).unwrap();
    backend.follow_user("maya").unwrap();
    assert_eq!(backend.followed_users().unwrap().len(), 2);
    let account = backend.account_info().unwrap();
    assert_eq!(account.plan_name.as_deref(), Some("Premium · Individual"));
    let blend = backend.blend_create().unwrap();
    assert_eq!(blend.invite_id.as_deref(), Some("AbCdEf123456"));
    let joined = backend
        .blend_join("https://open.spotify.com/blend/taste-match/AbCdEf123456")
        .unwrap();
    assert!(joined.joined);
    backend.blend_leave("spotify:playlist:blend123").unwrap();

    // Autoplay uses the internal context-resolve endpoint.
    let plan = backend
        .autoplay_context("spotify:track:4cOdK2wGLETKBW3PvgPWqT")
        .unwrap();
    assert_eq!(plan.source, "context-resolve");
    assert_ne!(plan.tracks.len(), 0);

    // Cookie clear and logout remove the stored secret.
    backend.clear_web_cookie().unwrap();
    assert!(store.get(WEB_COOKIE_KEY).unwrap().is_none());
    backend.set_web_cookie(Some("sp_dc=cookie123")).unwrap();
    backend.logout().unwrap();
    assert!(store.get(WEB_COOKIE_KEY).unwrap().is_none());
    assert!(store.get(TOKEN_STORE_KEY).unwrap().is_none());
    assert!(store.get(WEB_TOKEN_STORE_KEY).unwrap().is_none());
    let _ = std::fs::remove_dir_all(&cache_dir);
}

// ---------------------------------------------------------------------------
// Mock backend tests
// ---------------------------------------------------------------------------

fn mock() -> spline_core::backend::mock::MockBackend {
    spline_core::backend::mock::MockBackend::new()
}

#[test]
fn mock_internal_fixtures_cover_all_new_screens() {
    let mut backend = mock();
    assert_eq!(
        backend.web_token_status(),
        WebTokenStatus::User {
            name: Some("Alex Rivera".into())
        }
    );
    let all = backend.browse_all().unwrap();
    assert_eq!(all.categories.len(), 2);
    assert_ne!(all.sections.len(), 0);
    let page = backend.browse_page("spotify:page:music", 0, 0).unwrap();
    assert_eq!(page.title, "Music");
    assert!(page.sections.len() >= 2);
    let section = backend
        .browse_section("spotify:section:discover", 0, 2)
        .unwrap();
    assert_eq!(section.items.len(), 2);
    assert!(section.next_offset.is_some());

    let radio = backend
        .radio_for_seed("spotify:track:glass-01-word")
        .unwrap();
    assert!(radio.playlist.name.starts_with("Radio"));
    assert_eq!(radio.track_list[0].uri, "spotify:track:glass-01-word");
    let recs = backend
        .playlist_recommendations("spotify:playlist:demo", 5)
        .unwrap();
    assert_eq!(recs.len(), 5);
    assert!(backend.radio_for_seed("https://bad").is_err());

    let related = backend.related_artists("nova").unwrap();
    assert_ne!(related.len(), 0);
    assert!(related.iter().all(|a| a.id != "nova"));
    let credits = backend
        .track_credits("spotify:track:glass-01-word")
        .unwrap();
    assert_eq!(credits.groups.len(), 4);
    assert_eq!(credits.groups[0].name, "Artist");

    let profile = backend.user_profile("spotify:user:maya").unwrap();
    assert_eq!(profile.name, "Maya Chen");
    let users = backend.search_users("maya").unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].uri, "spotify:user:maya");

    let panel = backend
        .now_playing_panel("spotify:track:glass-01-word", None)
        .unwrap();
    let artist = panel.artist.as_ref().unwrap();
    assert!(artist.bio.as_deref().is_some_and(|b| !b.is_empty()));
    assert_ne!(artist.top_cities.len(), 0);
    assert_ne!(panel.concerts.len(), 0);
    assert_ne!(panel.merch.len(), 0);
    assert_ne!(panel.related_videos.len(), 0);
    assert_ne!(panel.credits.groups.len(), 0);

    let friends = backend.friend_activity().unwrap();
    assert_eq!(friends.len(), 3);
    let state = backend.friend_hidden_state("maya").unwrap();
    assert_eq!(state.state, "VISIBLE_CAN_HIDE");
    backend.friend_hide("maya", true).unwrap();
    let state = backend.friend_hidden_state("maya").unwrap();
    assert!(state.hidden && state.can_unhide);

    let account = backend.account_info().unwrap();
    assert_eq!(account.plan_name.as_deref(), Some("Premium · Individual"));
    assert_eq!(account.is_premium, Some(true));

    let blend = backend.blend_create().unwrap();
    assert!(blend.invite_url.is_some());
    let joined = backend
        .blend_join("https://open.spotify.com/blend/taste-match/SplineMockBlend01")
        .unwrap();
    assert!(joined.joined);
    assert!(joined.playlist_uri.is_some());
    backend
        .blend_leave("spotify:playlist:blend-mock-01")
        .unwrap();

    let plan = backend
        .autoplay_context("spotify:track:glass-01-word")
        .unwrap();
    assert_eq!(plan.source, "context-resolve");
    assert_ne!(plan.tracks.len(), 0);

    let info = backend.cache_info().unwrap();
    assert!(info.bytes > 0);
    let prefetch = backend.prefetch(&backend_tracks(&backend, 3)).unwrap();
    assert_eq!(prefetch.accepted, 3);
    assert!(backend.prefetch(&[]).is_err());
    backend.clear_cache().unwrap();
    let info = backend.cache_info().unwrap();
    assert_eq!(info.bytes, 0);
    assert!(!backend.offline_state().offline);

    // Private session has no fake toggle.
    let err = backend.set_private_session(true).unwrap_err();
    assert!(err.contains("Private session"));

    // Queue clear empties the upcoming queue.
    let before = backend.queue_state().next.len();
    assert!(before > 0);
    backend.queue_clear().unwrap();
    assert_eq!(backend.queue_state().next.len(), 0);

    // User follow / unfollow / list.
    assert_eq!(backend.followed_users().unwrap().len(), 1);
    backend.unfollow_user("maya").unwrap();
    assert_eq!(backend.followed_users().unwrap().len(), 0);
    backend.follow_user("spotify:user:maya").unwrap();
    assert_eq!(
        backend.followed_users().unwrap()[0].uri,
        "spotify:user:maya"
    );

    // Search paging path for tracks up to 50 and users filter.
    let page = backend.search_web_tracks("neon", 0, 50).unwrap();
    assert_eq!(page.source.as_deref(), Some("spline-mock-internal"));
    let users = backend.search_page("maya", "users", 0, 10).unwrap();
    assert!(users.items.iter().all(|i| i.kind == "user"));
    assert!(users.items.iter().any(|i| i.title == "Maya Chen"));
}

fn backend_tracks(backend: &spline_core::backend::mock::MockBackend, count: usize) -> Vec<Track> {
    let queue = backend.queue_state();
    queue
        .next
        .iter()
        .map(|i| i.track.clone())
        .take(count)
        .collect()
}

#[test]
fn mock_signed_out_states_and_auth_required_calls() {
    let mut backend = spline_core::backend::mock::MockBackend::signed_out();
    assert_eq!(backend.web_token_status(), WebTokenStatus::Missing);
    assert!(backend.friend_activity().is_err());
    assert!(backend.account_info().is_err());
    assert!(backend.blend_create().is_err());
    assert!(backend.followed_users().is_err());
    assert!(backend.follow_user("maya").is_err());
    let plan = backend
        .autoplay_context("spotify:track:glass-01-word")
        .unwrap();
    assert_eq!(plan.source, "radio");
    assert_ne!(plan.tracks.len(), 0);
    // Setting and clearing a cookie works without exposing it.
    backend.set_web_cookie(Some("mock-cookie")).unwrap();
    assert_eq!(backend.web_token_status(), WebTokenStatus::Anonymous);
    backend.set_web_cookie(Some("  ")).unwrap_err();
    backend.clear_web_cookie().unwrap();
    assert_eq!(backend.web_token_status(), WebTokenStatus::Missing);
}

#[test]
fn token_refreshes_before_expiry_and_user_token_has_get_access_token_fallback() {
    let tokens = Arc::new(AtomicUsize::new(0));
    let tokens_handler = Arc::clone(&tokens);
    let server = TestServer::start(move |req: &Request| {
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/") => Response::text(200, r#"<script src="/web-player.abc123.js"></script>"#),
            ("GET", "/web-player.abc123.js") => {
                Response::text(200, r#"var x={secret:"TESTSECRET",version:61};"#)
            }
            ("GET", "/api/server-time") => {
                Response::json(200, json!({"serverTime": 1_798_119_954u64}))
            }
            ("GET", "/api/token") => {
                tokens_handler.fetch_add(1, Ordering::SeqCst);
                if req.query.get("reason").map(String::as_str) == Some("transport") {
                    // Force the /get_access_token fallback for the user cookie path.
                    return Response::json(400, json!({"error": "use fallback"}));
                }
                Response::json(
                    200,
                    json!({
                        "accessToken": "short-lived",
                        "clientId": "0123456789abcdef0123456789abcdef",
                        // Inside the 120 s refresh skew, so every call refreshes.
                        "accessTokenExpirationTimestampMs": now_ms() + 5_000,
                        "isAnonymous": true
                    }),
                )
            }
            ("GET", "/get_access_token") => {
                if req
                    .header("cookie")
                    .unwrap_or_default()
                    .contains("sp_dc=cookie123")
                {
                    return Response::json(
                        200,
                        json!({
                            "accessToken": "fallback-user-token",
                            "clientId": "0123456789abcdef0123456789abcdef",
                            "accessTokenExpirationTimestampMs": now_ms() + 3_600_000,
                            "isAnonymous": false
                        }),
                    );
                }
                Response::json(403, json!({"error": "blocked"}))
            }
            ("POST", "/v1/clienttoken") => Response::json(
                200,
                json!({"granted_token": {"token": "ct", "refreshAfterTimestampMs": now_ms() + 3_600_000}}),
            ),
            ("POST", "/pathfinder/v2/query") => Response::json(200, json!({"data": {}})),
            _ => Response::json(404, json!({"error": "not_found"})),
        }
    });
    let base = server.base_url();
    let cache_dir = temp_cache_dir("refresh");
    let store = Arc::new(MemorySecretStore::default());
    let client =
        InternalClient::with_endpoints(endpoints_for(&base, Some(cache_dir.clone())), store);
    client
        .persisted_query("searchUsers", json!({"searchTerm": "a"}), false)
        .unwrap();
    client
        .persisted_query("searchUsers", json!({"searchTerm": "b"}), false)
        .unwrap();
    assert_eq!(
        tokens.load(Ordering::SeqCst),
        2,
        "short-lived token refreshes before expiry"
    );

    client.set_web_cookie(Some("sp_dc=cookie123")).unwrap();
    tokens.store(0, Ordering::SeqCst);
    let token = client.user_token().expect("fallback user token");
    assert_eq!(token.access_token, "fallback-user-token");
    assert!(!token.is_anonymous);
    assert_eq!(
        tokens.load(Ordering::SeqCst),
        1,
        "primary token endpoint attempted before fallback"
    );
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn search_desktop_null_fields_map_to_empty_track_fields() {
    let value = json!({
        "data": {
            "searchV2": {
                "tracksV2": {
                    "items": [
                        {
                            "item": {
                                "data": {
                                    "__typename": "Track",
                                    "uri": "spotify:track:t1",
                                    "name": "No Artists",
                                    "artists": null,
                                    "albumOfTrack": null,
                                    "duration": null,
                                    "contentRating": null,
                                    "playability": null
                                }
                            }
                        },
                        null
                    ]
                }
            }
        }
    });
    let tracks = map_search_desktop_tracks(&value);
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].name, "No Artists");
    assert_eq!(tracks[0].artists, Vec::new());
    assert_eq!(tracks[0].album.uri, "");
    assert_eq!(tracks[0].duration_ms, 0);
    assert_eq!(
        map_search_desktop_tracks(&json!({
            "data": { "searchV2": { "tracksV2": { "items": null } } }
        })),
        Vec::new()
    );
}

#[test]
fn internal_track_search_caches_results_and_does_not_remint_tokens() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("search-cache");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    );
    internal
        .set_web_cookie(Some("sp_dc=cookie123"))
        .expect("set cookie");
    let mut cfg = test_config(&base);
    cfg.prefer_internal_search = true;
    let backend = RealBackend::with_config(cfg, Some(store.clone())).with_internal(internal);

    let first = backend.search_page("creep", "songs", 0, 10).unwrap();
    assert_eq!(first.source.as_deref(), Some("spotify-internal"));
    assert_eq!(first.items.len(), 4);
    let pathfinder_calls = || {
        server
            .requests()
            .into_iter()
            .filter(|r| r.path == "/pathfinder/v2/query")
            .count()
    };
    assert_eq!(pathfinder_calls(), 1, "one request per search");
    assert_eq!(state.tokens.load(Ordering::SeqCst), 1);
    assert_eq!(state.clienttokens.load(Ordering::SeqCst), 1);
    assert!(server.requests().iter().all(|r| r.path != "/v1/search"));

    let cached = backend.search_page("creep", "songs", 0, 10).unwrap();
    assert_eq!(cached, first);
    assert_eq!(pathfinder_calls(), 1, "cached search makes no request");

    let second = backend.search_page("radiohead", "songs", 0, 10).unwrap();
    assert_eq!(second.items.len(), 4);
    assert_eq!(pathfinder_calls(), 2);
    assert_eq!(
        state.tokens.load(Ordering::SeqCst),
        1,
        "the user token is reused across searches"
    );
    assert_eq!(
        state.clienttokens.load(Ordering::SeqCst),
        1,
        "the client token is reused across searches"
    );
    assert!(server.requests().iter().all(|r| r.path != "/api/token"
        || r.header("cookie")
            .is_some_and(|cookie| cookie.contains("sp_dc=cookie123"))));

    let users = backend.search_page("spotify", "users", 0, 10).unwrap();
    assert_eq!(users.items[0].kind, "user");
    assert_eq!(state.tokens.load(Ordering::SeqCst), 1);
    assert_eq!(state.html.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn internal_search_routes_all_filters_with_one_user_token_and_cache() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("search-all");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    );
    internal
        .set_web_cookie(Some("sp_dc=cookie123"))
        .expect("set cookie");
    let mut cfg = test_config(&base);
    cfg.prefer_internal_search = true;
    let backend = RealBackend::with_config(cfg, Some(store.clone())).with_internal(internal);

    let expectations: [(&str, usize, &str); 8] = [
        ("songs", 4, "track"),
        ("artists", 2, "artist"),
        ("albums", 2, "album"),
        ("playlists", 2, "playlist"),
        ("shows", 2, "show"),
        ("episodes", 2, "episode"),
        ("audiobooks", 2, "audiobook"),
        ("all", 16, "track"),
    ];
    for (index, (filter, expected_len, expected_kind)) in expectations.iter().enumerate() {
        let page = backend.search_page("radiohead", filter, 0, 10).unwrap();
        assert_eq!(
            page.source.as_deref(),
            Some("spotify-internal"),
            "filter {filter}"
        );
        assert_eq!(page.items.len(), *expected_len, "filter {filter}");
        assert_eq!(page.items[0].kind, *expected_kind, "filter {filter}");
        let pathfinder_calls = server
            .requests()
            .iter()
            .filter(|r| r.path == "/pathfinder/v2/query")
            .count();
        assert_eq!(
            pathfinder_calls,
            index + 1,
            "one pathfinder request for filter {filter}"
        );
        assert!(server
            .requests()
            .iter()
            .all(|r| r.path != "/v1/search" && r.path != "/search"));
    }
    let requests = server.requests();
    let search_requests: Vec<_> = requests
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query")
        .collect();
    assert_eq!(search_requests.len(), 8);
    assert!(search_requests.iter().all(|r| {
        let body = r.json();
        body["operationName"] == "searchDesktop"
            && body["variables"]["searchTerm"] == "radiohead"
            && body["variables"]["includeAudiobooks"] == true
            && body["variables"]["includeAlbumPreReleases"] == false
            && body["variables"]["isPrefix"].is_null()
            && body["variables"]["limit"] == 10
            && body["variables"]["offset"] == 0
    }));
    assert_eq!(state.tokens.load(Ordering::SeqCst), 1);
    assert_eq!(state.clienttokens.load(Ordering::SeqCst), 1);
    assert_eq!(state.html.load(Ordering::SeqCst), 1);
    let user_headers: Vec<_> = requests
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query")
        .map(|r| r.header("authorization").unwrap_or_default().to_string())
        .collect();
    assert!(
        user_headers
            .iter()
            .all(|header| header == "Bearer user-token-456"),
        "searchDesktop must use the first-party user token: {user_headers:?}"
    );

    let cached = backend.search_page("radiohead", "all", 0, 10).unwrap();
    assert_eq!(cached.items.len(), 16);
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/pathfinder/v2/query")
            .count(),
        8,
        "cached repeat makes no request"
    );
    assert_eq!(state.tokens.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn search_without_user_cookie_uses_web_api_and_never_mints_anonymous_search_token() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("search-web-fallback");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    )
    .with_rate_limit_gate(RateLimitGate::new());
    let mut cfg = test_config(&base);
    cfg.prefer_internal_search = true;
    let backend = RealBackend::with_config(cfg, Some(store.clone())).with_internal(internal);

    let page = backend.search_page("fallback", "artists", 0, 10).unwrap();
    assert_eq!(page.source.as_deref(), Some("spotify"));
    let requests = server.requests();
    let web_search: Vec<_> = requests.iter().filter(|r| r.path == "/v1/search").collect();
    assert_eq!(web_search.len(), 1);
    assert_eq!(
        web_search[0].query.get("type").map(String::as_str),
        Some("artist")
    );
    assert!(requests.iter().all(|r| r.path != "/pathfinder/v2/query"));
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0);
    assert_eq!(state.html.load(Ordering::SeqCst), 0);

    let cached = backend.search_page("fallback", "artists", 0, 10).unwrap();
    assert_eq!(cached, page);
    assert_eq!(server.requests().len(), requests.len());
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn internal_search_429_does_not_fall_back_to_web_api_and_gates_followup() {
    let (server, _state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("search-429");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let gate = RateLimitGate::new();
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    )
    .with_rate_limit_gate(gate.clone());
    internal
        .set_web_cookie(Some("sp_dc=cookie123"))
        .expect("set cookie");
    let mut cfg = test_config(&base);
    cfg.prefer_internal_search = true;
    let backend = RealBackend::with_config(cfg, Some(store.clone())).with_internal(internal);

    let err = backend
        .search_page("ratelimit_slow", "artists", 0, 10)
        .unwrap_err();
    assert!(err.contains("rate limit"), "{err}");
    assert!(server
        .requests()
        .iter()
        .all(|r| r.path != "/v1/search" && r.path != "/search"));
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/pathfinder/v2/query")
            .count(),
        1
    );
    assert!(gate.is_hold());
    let before = server.requests().len();
    let err = backend
        .search_page("ratelimit_slow", "artists", 0, 10)
        .unwrap_err();
    assert!(err.contains("rate limit"), "{err}");
    assert_eq!(
        server.requests().len(),
        before,
        "shared gate blocks the second search before HTTP"
    );
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn internal_web_token_routes_core_reads_without_web_api() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("internal-core-reads");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    )
    .with_rate_limit_gate(RateLimitGate::new());
    internal
        .set_web_cookie(Some("sp_dc=cookie123"))
        .expect("set web cookie");
    let mut cfg = test_config(&base);
    cfg.prefer_internal_search = true;
    let backend = RealBackend::with_config(cfg, Some(store.clone())).with_internal(internal);

    let profile = backend.profile().expect("internal profile");
    assert_eq!(profile.name, "Alex Rivera");
    assert_eq!(profile.id, "alex");

    let home = backend.home().expect("internal home");
    assert!(!home.mixes.is_empty(), "home mixes: {home:?}");
    assert_eq!(home.mixes[0].name, "Road Trip");
    assert!(home.shelves.iter().any(|s| s.title == "Your playlists"));
    let total_after_home = server.requests().len();
    let home_again = backend.home().expect("cached home");
    assert_eq!(home_again, home);
    assert_eq!(
        server.requests().len(),
        total_after_home,
        "second home snapshot is cached"
    );

    let library = backend.library_result().expect("internal library");
    assert_eq!(library.liked.track_count, 2);
    assert_eq!(library.playlists.len(), 1);
    assert_eq!(library.playlists[0].name, "Road Trip");
    assert_eq!(library.albums.len(), 1);
    assert_eq!(library.albums[0].name, "Glass Hours");
    assert_eq!(library.artists.len(), 1);
    assert_eq!(library.artists[0].name, "Nova Hart");
    let total_after_library = server.requests().len();
    let library_again = backend.library_result().expect("cached library");
    assert_eq!(library_again, library);
    assert_eq!(
        server.requests().len(),
        total_after_library,
        "second library snapshot is cached"
    );

    let details = backend.playlist_get("p1").expect("internal playlist");
    assert_eq!(details.playlist.name, "Road Trip");
    assert_eq!(details.track_list.len(), 2);
    assert_eq!(details.track_list[0].name, "One");
    let total_after_playlist = server.requests().len();
    let details_again = backend.playlist_get("p1").expect("cached playlist");
    assert_eq!(details_again, details);
    assert_eq!(server.requests().len(), total_after_playlist);

    let track = backend
        .get_track("t2")
        .expect("internal track")
        .expect("track exists");
    assert_eq!(track.name, "Two");
    assert!(track.explicit);
    assert_eq!(track.album.name, "Glass Hours");

    let search = backend.search_page("creep", "songs", 0, 10).unwrap();
    assert_eq!(search.source.as_deref(), Some("spotify-internal"));

    let requests = server.requests();
    let web_api: Vec<_> = requests
        .iter()
        .filter(|r| r.path.starts_with("/v1/") && r.path != "/v1/clienttoken")
        .map(|r| r.path.clone())
        .collect();
    assert!(
        web_api.is_empty(),
        "internal mode must not touch api.spotify.com/v1: {web_api:?}"
    );
    let pathfinder_ops: Vec<String> = requests
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query")
        .filter_map(|r| r.json()["operationName"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        pathfinder_ops
            .iter()
            .filter(|op| *op == "profileAttributes")
            .count(),
        1,
        "profile once and cached: {pathfinder_ops:?}"
    );
    assert_eq!(
        pathfinder_ops.iter().filter(|op| *op == "home").count(),
        1,
        "home once and cached: {pathfinder_ops:?}"
    );
    assert_eq!(
        pathfinder_ops
            .iter()
            .filter(|op| *op == "fetchPlaylist")
            .count(),
        1,
        "playlist once and cached: {pathfinder_ops:?}"
    );
    assert_eq!(
        pathfinder_ops
            .iter()
            .filter(|op| *op == "fetchLibraryTracks")
            .count(),
        1,
        "liked tracks cached"
    );
    assert_eq!(state.rate_limit.load(Ordering::SeqCst), 0);
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn rejected_cookie_cooldown_prevents_token_spam() {
    let (server, _state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("cookie-cooldown");
    let store = Arc::new(MemorySecretStore::default());
    let client = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    );
    client.set_web_cookie(Some("sp_dc=badcookie")).unwrap();
    let err = client.user_token().unwrap_err();
    assert!(err.to_string().contains("sp_dc"));
    let token_calls = server
        .requests()
        .iter()
        .filter(|r| r.path == "/api/token" || r.path == "/get_access_token")
        .count();
    assert_eq!(token_calls, 2, "one mint plus one bundle retry");
    assert!(client.optional_user_token().is_none());
    assert_eq!(
        server
            .requests()
            .iter()
            .filter(|r| r.path == "/api/token" || r.path == "/get_access_token")
            .count(),
        token_calls,
        "failure cooldown prevents another token endpoint call"
    );
    assert!(server
        .requests()
        .iter()
        .all(|r| r.path != "/get_access_token"));
    let _ = std::fs::remove_dir_all(&cache_dir);
}

struct FakeSessionProvider {
    cached: Mutex<Option<SessionTokens>>,
    next: Mutex<Vec<SessionTokens>>,
    refreshes: AtomicUsize,
    invalidates: AtomicUsize,
    username: Option<String>,
}

impl FakeSessionProvider {
    fn new(tokens: SessionTokens, next: Vec<SessionTokens>) -> Self {
        Self {
            cached: Mutex::new(Some(tokens)),
            next: Mutex::new(next),
            refreshes: AtomicUsize::new(0),
            invalidates: AtomicUsize::new(0),
            username: Some("alex".into()),
        }
    }
}

impl SessionTokenProvider for FakeSessionProvider {
    fn is_available(&self) -> bool {
        true
    }

    fn cached(&self) -> Option<SessionTokens> {
        self.cached.lock().unwrap().clone()
    }

    fn refresh(&self) -> Option<SessionTokens> {
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        let mut next = self.next.lock().unwrap();
        let tokens = if next.is_empty() {
            self.cached.lock().unwrap().clone()
        } else {
            Some(next.remove(0))
        };
        if let Some(tokens) = tokens.clone() {
            *self.cached.lock().unwrap() = Some(tokens.clone());
        }
        tokens
    }

    fn invalidate(&self) {
        self.invalidates.fetch_add(1, Ordering::SeqCst);
        *self.cached.lock().unwrap() = None;
    }

    fn username(&self) -> Option<String> {
        self.username.clone()
    }
}

fn session_tokens(tag: &str) -> SessionTokens {
    SessionTokens {
        bearer: format!("session-bearer-{tag}"),
        client_token: format!("session-client-{tag}"),
        expires_at_ms: now_ms() + 3_600_000,
    }
}

#[test]
fn token_bridge_uses_login5_bearer_and_keymaster_client_token_without_clienttoken() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("session-bridge");
    let store = Arc::new(MemorySecretStore::default());
    let provider = Arc::new(FakeSessionProvider::new(session_tokens("one"), vec![]));
    let client =
        InternalClient::with_endpoints(endpoints_for(&base, Some(cache_dir.clone())), store)
            .with_session_tokens(provider);
    let value = client
        .persisted_query("browseAll", json!({}), true)
        .expect("session token routes pathfinder");
    assert!(value.pointer("/data/browseStart").is_some());
    let result = client
        .spclient_post_json("/listening-activity/v1/feed", &[], &json!({}), true)
        .expect("session token routes spclient");
    assert!(result.is_object());

    let requests = server.requests();
    assert!(
        requests.iter().all(|r| r.path != "/v1/clienttoken"
            && r.path != "/api/token"
            && !r.path.starts_with("/v1/")),
        "session tokens must not mint web tokens or call clienttoken: {:?}",
        requests.iter().map(|r| r.path.clone()).collect::<Vec<_>>()
    );
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0);
    assert_eq!(state.clienttokens.load(Ordering::SeqCst), 0);
    let pathfinder = requests
        .iter()
        .find(|r| r.path == "/pathfinder/v2/query")
        .expect("pathfinder request");
    assert_eq!(
        pathfinder.header("authorization"),
        Some("Bearer session-bearer-one")
    );
    assert_eq!(
        pathfinder.header("client-token"),
        Some("session-client-one")
    );
    assert!(!pathfinder
        .header("authorization")
        .unwrap_or_default()
        .contains("oauth-fallback"));
    let feed = requests
        .iter()
        .find(|r| r.path == "/listening-activity/v1/feed")
        .expect("spclient request");
    assert_eq!(
        feed.header("authorization"),
        Some("Bearer session-bearer-one")
    );
    assert_eq!(feed.header("client-token"), Some("session-client-one"));
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn session_token_401_refreshes_once_and_retries_with_new_bearer() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_handler = Arc::clone(&calls);
    let server = TestServer::start(move |req: &Request| {
        if req.path == "/pathfinder/v2/query" {
            let call = calls_handler.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                return Response::json(
                    401,
                    json!({"error": {"status": 401, "message": "expired"}}),
                );
            }
            return Response::json(200, json!({"data": {"ok": true}}));
        }
        Response::json(404, json!({"error": "not found"}))
    });
    let store = Arc::new(MemorySecretStore::default());
    let provider = Arc::new(FakeSessionProvider::new(
        session_tokens("one"),
        vec![session_tokens("two")],
    ));
    let client = InternalClient::with_endpoints(endpoints_for(&server.base_url(), None), store)
        .with_session_tokens(Arc::clone(&provider) as Arc<dyn SessionTokenProvider>);
    let value = client
        .persisted_query("searchUsers", json!({"searchTerm": "x"}), true)
        .expect("retry after session refresh succeeds");
    assert!(value.is_object());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(provider.invalidates.load(Ordering::SeqCst), 1);
    assert_eq!(provider.refreshes.load(Ordering::SeqCst), 1);
    let auth: Vec<String> = server
        .requests()
        .into_iter()
        .filter(|r| r.path == "/pathfinder/v2/query")
        .map(|r| r.header("authorization").unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        auth,
        vec!["Bearer session-bearer-one", "Bearer session-bearer-two"]
    );
}

#[test]
fn bad_oauth_fallback_client_id_never_calls_clienttoken() {
    let server =
        TestServer::start(
            |req: &Request| match (req.method.as_str(), req.path.as_str()) {
                ("GET", "/") => {
                    Response::text(200, r#"<script src="/web-player.abc123.js"></script>"#)
                }
                ("GET", "/web-player.abc123.js") => {
                    Response::text(200, r#"var x={secret:"TESTSECRET",version:61};"#)
                }
                ("GET", "/api/server-time") => {
                    Response::json(200, json!({"serverTime": 1_798_119_954u64}))
                }
                ("GET", "/api/token") => Response::json(
                    200,
                    json!({
                        "accessToken": "bad-token",
                        "clientId": "oauth-fallback",
                        "accessTokenExpirationTimestampMs": now_ms() + 3_600_000,
                        "isAnonymous": false
                    }),
                ),
                ("POST", "/pathfinder/v2/query") => {
                    Response::json(200, json!({"data": {"ok": true}}))
                }
                ("POST", "/v1/clienttoken") => {
                    Response::json(200, json!({"granted_token": {"token": "should-not-mint"}}))
                }
                _ => Response::json(404, json!({"error": "not found"})),
            },
        );
    let store = Arc::new(MemorySecretStore::default());
    let client = InternalClient::with_endpoints(endpoints_for(&server.base_url(), None), store);
    client.set_web_cookie(Some("sp_dc=cookie123")).unwrap();
    client
        .persisted_query("searchUsers", json!({"searchTerm": "x"}), true)
        .expect("request continues without a bogus client-token");
    let requests = server.requests();
    assert!(
        requests.iter().all(|r| r.path != "/v1/clienttoken"),
        "bad client id must never reach clienttoken"
    );
    let pathfinder = requests
        .iter()
        .find(|r| r.path == "/pathfinder/v2/query")
        .expect("pathfinder request");
    assert!(
        pathfinder.header("client-token").is_none(),
        "no fake client-token header is sent"
    );
}

#[test]
fn session_token_routes_reads_details_mutations_playback_metadata_without_web_api() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("session-routing");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let provider = Arc::new(FakeSessionProvider::new(session_tokens("one"), vec![]));
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    )
    .with_session_tokens(provider);
    let mut cfg = test_config(&base);
    cfg.prefer_internal_search = true;
    let mut backend = RealBackend::with_config(cfg, Some(store))
        .with_internal(internal)
        .with_internal_only(true);

    let profile = backend.profile().expect("profile");
    assert_eq!(profile.name, "Alex Rivera");
    let home = backend.home().expect("home");
    assert_ne!(home.mixes.len(), 0);
    let library = backend.library_result().expect("library");
    assert_ne!(library.playlists.len(), 0);
    let playlists = backend.library_playlists_result().expect("playlists");
    assert_eq!(playlists[0].name, "Road Trip");
    let albums = backend.library_albums_result().expect("albums");
    assert_ne!(albums.len(), 0);
    let artists = backend.library_artists_result().expect("artists");
    assert_ne!(artists.len(), 0);
    let search = backend
        .search_page("creep", "songs", 0, 10)
        .expect("search");
    assert_eq!(search.source.as_deref(), Some("spotify-internal"));
    assert_ne!(search.items.len(), 0);

    let album = backend.get_album("a1").expect("album");
    assert_eq!(album.album.name, "Glass Hours");
    assert_eq!(album.track_list.len(), 1);
    let artist = backend.get_artist("a1").expect("artist");
    assert_eq!(artist.artist.name, "Nova Hart");
    let track = backend
        .get_track("t1")
        .expect("track")
        .expect("track present");
    assert_eq!(track.name, "Two");
    let show = backend.show_details("s1").expect("show");
    assert_eq!(show.show.name, "Test Show");
    assert_eq!(show.episodes.len(), 1);
    let episodes = backend.show_episodes("s1", 0, 50).expect("episodes");
    assert_eq!(episodes.items.len(), 1);
    let episode = backend.episode("e1").expect("episode");
    assert_eq!(episode.episode.name, "Ep 1");
    let book = backend.audiobook("b1").expect("audiobook");
    assert_eq!(book.name, "Test Book");
    let book_details = backend.audiobook_details("b1").expect("audiobook details");
    assert_eq!(book_details.chapters.len(), 1);
    let chapters = backend.audiobook_chapters("b1", 0, 50).expect("chapters");
    assert_eq!(chapters.items.len(), 1);
    assert_eq!(backend.saved_shows().expect("saved shows").len(), 1);
    assert_eq!(
        backend.saved_audiobooks().expect("saved audiobooks").len(),
        1
    );
    assert_eq!(backend.recently_played().expect("recents").len(), 1);
    assert_eq!(backend.devices().expect("devices").len(), 0);

    let queue_err = backend
        .queue_add(track.clone(), "next")
        .expect_err("queue add without engine must not silently succeed");
    assert!(
        queue_err.contains("integrated Spline player"),
        "{queue_err}"
    );
    let track_arg = track.clone();
    backend.save_track(track_arg.clone()).expect("save track");
    backend
        .remove_track(track_arg.clone())
        .expect("remove track");
    backend.set_liked(&track_arg.uri, true).expect("like");
    backend.set_liked(&track_arg.uri, false).expect("unlike");
    let album_arg = album.album.clone();
    backend.save_album(album_arg.clone()).expect("save album");
    backend.remove_album(album_arg).expect("remove album");
    let artist_arg = artist.artist.clone();
    backend.follow_artist(artist_arg.clone()).expect("follow");
    backend.unfollow_artist(artist_arg).expect("unfollow");

    let created = backend
        .playlist_create("New List", Some("desc"))
        .expect("create");
    assert_eq!(created.uri, "spotify:playlist:new1");
    backend
        .playlist_update_details(
            "new1",
            PlaylistPatch {
                name: Some("Renamed".into()),
                description: Some("new desc".into()),
            },
        )
        .expect("update details");
    backend
        .playlist_add_tracks("new1", vec![track_arg.clone()])
        .expect("add tracks");
    backend
        .playlist_remove_tracks("p1", vec![1])
        .expect("remove tracks");
    backend.playlist_reorder("p1", 0, 1).expect("reorder");
    backend.playlist_save("new1").expect("save playlist");
    backend.playlist_unsave("new1").expect("unsave playlist");
    backend
        .playlist_set_visibility("new1", false)
        .expect("visibility");
    backend
        .playlist_set_cover("new1", &[0xFF, 0xD8, 0xFF, 0xE0])
        .expect("cover");
    let imported = backend
        .playlist_import("new1", "spotify:playlist:p1")
        .expect("import");
    assert_eq!(imported, 2);
    backend
        .playlist_update_details(
            "p1",
            PlaylistPatch {
                name: None,
                description: Some(String::new()),
            },
        )
        .expect("clear description");

    // Playback metadata never needs Web API: single-track resolve only uses cache/internal.
    let _ = backend.play_uri("spotify:track:t1", None);

    let requests = server.requests();
    let paths: Vec<String> = requests.iter().map(|r| r.path.clone()).collect();
    assert!(
        paths
            .iter()
            .all(|path| !path.starts_with("/v1/") && path != "/api/token"),
        "normal operation must not call api.spotify.com/v1 or open token: {paths:?}"
    );
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0, "no web token mint");
    assert_eq!(
        state.clienttokens.load(Ordering::SeqCst),
        0,
        "no clienttoken call"
    );
    for path in [
        "/pathfinder/v2/query",
        "/connect-state/v1/cluster",
        "/playlist/v2/playlist",
        "/playlist/v2/playlist/new1/changes",
        "/v4/playlist",
    ] {
        assert!(
            paths.iter().any(|p| p == path),
            "missing internal path {path} in {paths:?}"
        );
    }
    assert!(
        paths.iter().all(|path| !path.starts_with("/collection/")),
        "collection/v1 endpoints are not current: {paths:?}"
    );
    let ops: Vec<String> = requests
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query")
        .filter_map(|r| r.json()["operationName"].as_str().map(str::to_string))
        .collect();
    for op in [
        "fetchLibraryTracks",
        "libraryV3",
        "fetchPlaylist",
        "getTrack",
        "getAlbum",
        "queryArtistOverview",
        "queryShowMetadataV2",
        "queryPodcastEpisodes",
        "getAudiobooksMetadata",
        "getEpisodeOrChapter",
        "fetchEntitiesForRecentlyPlayed",
    ] {
        assert!(
            ops.iter().any(|item| item == op),
            "missing internal operation {op} in {ops:?}"
        );
    }
    assert!(paths
        .iter()
        .any(|p| p.starts_with("/playlist/v2/user/") && p.ends_with("/rootlist")));
    assert!(paths
        .iter()
        .any(|p| p.starts_with("/playlist/v2/user/") && p.ends_with("/rootlist/changes")));
    assert!(paths
        .iter()
        .any(|p| p.starts_with("/recently-played/v3/user/")));
    let pathfinder_headers: Vec<_> = requests
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query")
        .collect();
    assert!(!pathfinder_headers.is_empty());
    for req in pathfinder_headers {
        assert_eq!(
            req.header("authorization"),
            Some("Bearer session-bearer-one")
        );
        assert_eq!(req.header("client-token"), Some("session-client-one"));
    }
    let spclient_reqs: Vec<_> = requests
        .iter()
        .filter(|r| {
            r.path.starts_with("/playlist/v2/")
                || r.path.starts_with("/recently-played/")
                || r.path.starts_with("/connect-state/")
        })
        .collect();
    assert!(!spclient_reqs.is_empty());
    for req in spclient_reqs {
        assert_eq!(
            req.header("authorization"),
            Some("Bearer session-bearer-one")
        );
        assert_eq!(req.header("client-token"), Some("session-client-one"));
    }
    let _ = std::fs::remove_dir_all(&cache_dir);
}

struct DelayedSessionProvider {
    ready: std::sync::atomic::AtomicBool,
    tokens: Mutex<Option<SessionTokens>>,
}

impl DelayedSessionProvider {
    fn new() -> Self {
        Self {
            ready: std::sync::atomic::AtomicBool::new(false),
            tokens: Mutex::new(None),
        }
    }

    fn start(&self, tokens: SessionTokens) {
        *self.tokens.lock().unwrap() = Some(tokens);
        self.ready.store(true, Ordering::SeqCst);
    }
}

impl SessionTokenProvider for DelayedSessionProvider {
    fn is_available(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    fn cached(&self) -> Option<SessionTokens> {
        self.ready
            .load(Ordering::SeqCst)
            .then(|| self.tokens.lock().unwrap().clone())
            .flatten()
    }

    fn refresh(&self) -> Option<SessionTokens> {
        self.cached()
    }

    fn invalidate(&self) {
        *self.tokens.lock().unwrap() = None;
    }

    fn username(&self) -> Option<String> {
        Some("alex".into())
    }
}

#[test]
fn production_with_internal_attaches_bridge_and_disables_web_api() {
    let (server, _state) = internal_test_server();
    let base = server.base_url();
    let store = Arc::new(MemorySecretStore::default());
    let typed: Arc<dyn SecretStore> = store;
    let mut cfg = test_config(&base);
    cfg.enable_streaming = true;
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(temp_cache_dir("prod-wire"))),
        typed.clone(),
    );
    let backend = RealBackend::with_config(cfg, Some(typed)).production_with_internal(internal);
    assert!(!backend.web_api_allowed());
    #[cfg(feature = "streaming")]
    assert!(backend.has_session_source());
    #[cfg(not(feature = "streaming"))]
    assert!(!backend.has_session_source());
}

#[test]
fn internal_only_radio_and_autoplay_use_session_tokens_without_web_api() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("radio-autoplay");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let provider = Arc::new(FakeSessionProvider::new(session_tokens("one"), vec![]));
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    )
    .with_session_tokens(provider);
    let mut cfg = test_config(&base);
    cfg.prefer_internal_search = true;
    let backend = RealBackend::with_config(cfg, Some(store)).production_with_internal(internal);
    assert!(!backend.web_api_allowed());
    assert!(backend.has_session_source());

    let radio = backend
        .radio_for_seed("spotify:track:4cOdK2wGLETKBW3PvgPWqT")
        .expect("internal radio playlist");
    assert_eq!(radio.playlist.name, "Radio Mix");
    assert_eq!(radio.track_list.len(), 1);
    let plan = backend
        .autoplay_context("spotify:track:4cOdK2wGLETKBW3PvgPWqT")
        .expect("internal autoplay");
    assert_eq!(plan.source, "context-resolve");
    assert_ne!(plan.tracks.len(), 0);

    let requests = server.requests();
    let paths: Vec<String> = requests.iter().map(|r| r.path.clone()).collect();
    assert!(
        paths
            .iter()
            .all(|path| !path.starts_with("/v1/") && path != "/api/token"),
        "radio and autoplay must not call api.spotify.com/v1: {paths:?}"
    );
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0);
    assert_eq!(state.clienttokens.load(Ordering::SeqCst), 0);
    assert!(paths.iter().any(|p| p == "/pathfinder/v2/query"));
    assert!(paths.iter().any(|p| p == "/context-resolve/v1/autoplay"));
    for req in requests
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query" || r.path == "/context-resolve/v1/autoplay")
    {
        assert_eq!(
            req.header("authorization"),
            Some("Bearer session-bearer-one")
        );
        assert_eq!(req.header("client-token"), Some("session-client-one"));
    }
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn rate_limit_state_is_visible_and_recovers_through_backend() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_handler = Arc::clone(&calls);
    let search_fixture = fixture("search_desktop_all.json");
    let server = TestServer::start(move |req: &Request| {
        if req.path == "/pathfinder/v2/query" {
            let call = calls_handler.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                return Response::json(
                    429,
                    json!({"error": {"status": 429, "message": "slow down"}}),
                )
                .with_header("retry-after", "30");
            }
            return Response::json(200, search_fixture.clone());
        }
        Response::json(404, json!({"error": "not found"}))
    });
    let now_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let clock = Arc::clone(&now_ms);
    let gate = RateLimitGate::with_clock(
        RateLimitPolicy {
            margin_secs: 0,
            min_backoff_secs: 0,
            max_backoff_secs: 3600,
            jitter_ms: 0,
        },
        Arc::new(move || clock.load(Ordering::SeqCst)),
    );
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let provider = Arc::new(FakeSessionProvider::new(session_tokens("one"), vec![]));
    let internal =
        InternalClient::with_endpoints(endpoints_for(&server.base_url(), None), store.clone())
            .with_session_tokens(provider)
            .with_rate_limit_gate(gate.clone());
    let mut cfg = test_config(&server.base_url());
    cfg.prefer_internal_search = true;
    let backend = RealBackend::with_config(cfg, Some(store)).production_with_internal(internal);

    let err = backend
        .search_page("creep", "songs", 0, 10)
        .expect_err("first request is rate limited");
    assert!(err.to_lowercase().contains("rate limit"), "{err}");
    assert!(backend.rate_limit_hold(), "internal hold is visible");
    assert_eq!(backend.rate_limit_remaining_secs(), 30);
    assert!(backend.rate_limit_gate().is_some_and(|gate| gate.is_hold()));
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // The hold is sticky and manual retry before countdown end stays blocked.
    backend.retry_failed();
    let err = backend
        .search_page("creep", "songs", 0, 10)
        .expect_err("blocked while countdown runs");
    assert!(err.to_lowercase().contains("rate limit"), "{err}");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "no HTTP while countdown runs"
    );

    // Countdown end still holds until retry_failed allows one probe.
    now_ms.store(30_000, Ordering::SeqCst);
    assert_eq!(backend.rate_limit_remaining_secs(), 0);
    assert!(backend.rate_limit_hold(), "sticky hold remains");
    let err = backend
        .search_page("creep", "songs", 0, 10)
        .expect_err("sticky hold blocks background calls");
    assert!(err.to_lowercase().contains("rate limit"), "{err}");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    backend.retry_failed();
    let result = backend
        .search_page("creep", "songs", 0, 10)
        .expect("manual retry request recovers");
    assert_eq!(result.source.as_deref(), Some("spotify-internal"));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(
        !backend.rate_limit_hold(),
        "successful probe clears the hold"
    );
    assert_eq!(backend.rate_limit_remaining_secs(), 0);
}

#[test]
fn internal_host_rate_limits_are_independent() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_handler = Arc::clone(&calls);
    let users_fixture = fixture("search_users.json");
    let server = TestServer::start(move |req: &Request| {
        if req.path == "/pathfinder/v2/query" {
            let call = calls_handler.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                return Response::json(
                    429,
                    json!({"error": {"status": 429, "message": "slow down"}}),
                )
                .with_header("retry-after", "30");
            }
            return Response::json(200, users_fixture.clone());
        }
        if req.path == "/connect-state/v1/cluster" {
            return Response::json(200, fixture("cluster_empty.json"));
        }
        Response::json(404, json!({"error": "not found"}))
    });
    let now_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let make_gate = || {
        let clock = Arc::clone(&now_ms);
        RateLimitGate::with_clock(
            RateLimitPolicy {
                margin_secs: 0,
                min_backoff_secs: 0,
                max_backoff_secs: 3600,
                jitter_ms: 0,
            },
            Arc::new(move || clock.load(Ordering::SeqCst)),
        )
    };
    let gates = InternalRateLimitGates {
        open: make_gate(),
        partner: make_gate(),
        spclient: make_gate(),
        buddy: make_gate(),
        clienttoken: make_gate(),
        image_upload: make_gate(),
    };
    let partner = gates.partner.clone();
    let spclient = gates.spclient.clone();
    let store = Arc::new(MemorySecretStore::default());
    let client = InternalClient::with_endpoints(endpoints_for(&server.base_url(), None), store)
        .with_session_tokens(Arc::new(FakeSessionProvider::new(
            session_tokens("one"),
            vec![],
        )))
        .with_rate_limit_gates(gates);

    let err = client
        .persisted_query("searchUsers", json!({"searchTerm": "spotify"}), false)
        .unwrap_err();
    assert!(matches!(err, SpotifyError::RateLimited { .. }));
    assert!(partner.is_hold());
    assert!(!spclient.is_hold(), "partner 429 must not block spclient");
    assert_eq!(client.rate_limit_remaining_secs(), 30);
    assert!(client.rate_limit_hold());

    // A request on another internal host still passes.
    let cluster = client
        .spclient_get_json("/connect-state/v1/cluster", &[], false)
        .expect("spclient remains available during partner hold");
    assert!(cluster.get("devices").is_some());

    // Countdown end plus manual probe recovers the partner host.
    now_ms.store(30_000, Ordering::SeqCst);
    assert_eq!(client.begin_manual_retry_all(), 0);
    let ok = client
        .persisted_query("searchUsers", json!({"searchTerm": "spotify"}), false)
        .expect("probe succeeds");
    assert!(ok.pointer("/data/searchV2/users").is_some());
    assert!(!partner.is_hold());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn session_source_never_falls_back_to_anonymous_token_and_status_avoids_mint() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("session-delayed");
    let store = Arc::new(MemorySecretStore::default());
    let provider = Arc::new(DelayedSessionProvider::new());
    let client =
        InternalClient::with_endpoints(endpoints_for(&base, Some(cache_dir.clone())), store)
            .with_session_tokens(Arc::clone(&provider) as Arc<dyn SessionTokenProvider>);
    assert_eq!(client.web_token_status(), WebTokenStatus::Missing);
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0);
    assert_eq!(client.cached_web_token_status(), WebTokenStatus::Missing);

    let err = client
        .persisted_query("home", json!({}), false)
        .expect_err("not-ready session must not use an anonymous token");
    assert!(matches!(err, SpotifyError::Auth(_)), "{err:?}");
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0);
    assert!(
        server.requests().iter().all(|r| r.path != "/api/token"),
        "no anonymous token mint while session bridge is starting"
    );

    provider.start(session_tokens("ready"));
    assert_eq!(
        client.web_token_status(),
        WebTokenStatus::User {
            name: Some("alex".into())
        }
    );
    assert_eq!(
        client.cached_web_token_status(),
        WebTokenStatus::User {
            name: Some("alex".into())
        }
    );
    let value = client
        .persisted_query("home", json!({}), false)
        .expect("ready session token works");
    assert!(value.pointer("/data/home").is_some());
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0);
    assert_eq!(state.clienttokens.load(Ordering::SeqCst), 0);
    let pathfinder = server
        .requests()
        .into_iter()
        .find(|r| r.path == "/pathfinder/v2/query")
        .expect("pathfinder request");
    assert_eq!(
        pathfinder.header("authorization"),
        Some("Bearer session-bearer-ready")
    );
    assert_eq!(
        pathfinder.header("client-token"),
        Some("session-client-ready")
    );
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn playlist_remove_and_reorder_error_when_uids_are_missing() {
    let server = TestServer::start(|req: &Request| {
        if req.path == "/pathfinder/v2/query"
            && req.json()["operationName"].as_str() == Some("fetchPlaylist")
        {
            return Response::json(
                200,
                json!({"data": {"playlistV2": {
                    "uri": "spotify:playlist:p1",
                    "name": "No UID Playlist",
                    "content": {
                        "totalCount": 1,
                        "items": [{
                            "itemV2": {"data": {
                                "__typename": "Track",
                                "uri": "spotify:track:t1",
                                "name": "One",
                                "duration": {"totalMilliseconds": 1000}
                            }}
                        }]
                    }
                }}}),
            );
        }
        Response::json(404, json!({"error": "not found"}))
    });
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let internal =
        InternalClient::with_endpoints(endpoints_for(&server.base_url(), None), store.clone())
            .with_session_tokens(Arc::new(FakeSessionProvider::new(
                session_tokens("one"),
                vec![],
            )));
    let cfg = test_config(&server.base_url());
    let mut backend = RealBackend::with_config(cfg, Some(store))
        .with_internal(internal)
        .with_internal_only(true);
    let remove_err = backend
        .playlist_remove_tracks("p1", vec![0])
        .expect_err("missing UID must fail remove");
    assert!(remove_err.contains("no removable UID"), "{remove_err}");
    let reorder_err = backend
        .playlist_reorder("p1", 0, 0)
        .expect_err("missing UID must fail reorder");
    assert!(reorder_err.contains("no movable UID"), "{reorder_err}");
}

#[test]
fn internal_devices_map_connect_state_cluster() {
    let server = TestServer::start(|req: &Request| {
        if req.path == "/connect-state/v1/cluster" {
            return Response::json(
                200,
                json!({
                    "active_device_id": "dev1",
                    "devices": {
                        "dev1": {"name": "Living Room", "device_type": "SPEAKER", "volume": 32768},
                        "dev2": {"name": "Phone", "device_type": "SMARTPHONE", "is_restricted": true}
                    }
                }),
            );
        }
        Response::json(404, json!({"error": "not found"}))
    });
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let internal =
        InternalClient::with_endpoints(endpoints_for(&server.base_url(), None), store.clone())
            .with_session_tokens(Arc::new(FakeSessionProvider::new(
                session_tokens("one"),
                vec![],
            )));
    let cfg = test_config(&server.base_url());
    let backend = RealBackend::with_config(cfg, Some(store))
        .with_internal(internal)
        .with_internal_only(true);
    let devices = backend.devices().expect("cluster devices");
    assert_eq!(devices.len(), 2);
    let living = devices.iter().find(|d| d.id == "dev1").expect("dev1");
    assert_eq!(living.name, "Living Room");
    assert_eq!(living.kind, "Speaker");
    assert!(living.active);
    assert_eq!(living.volume_percent, Some(50));
    let phone = devices.iter().find(|d| d.id == "dev2").expect("dev2");
    assert_eq!(phone.kind, "Smartphone");
    assert!(!phone.active);
    assert_eq!(phone.is_restricted, Some(true));
}

#[test]
fn delayed_session_home_waits_for_bridge_instead_of_caching_anonymous() {
    let (server, state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("delayed-home");
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let provider = Arc::new(DelayedSessionProvider::new());
    let internal = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    )
    .with_session_tokens(Arc::clone(&provider) as Arc<dyn SessionTokenProvider>);
    let mut cfg = test_config(&base);
    cfg.prefer_internal_search = true;
    let backend = RealBackend::with_config(cfg, Some(store)).production_with_internal(internal);
    let err = backend
        .home()
        .expect_err("not-ready session must not fetch anonymous home");
    assert!(
        err.contains("not ready") || err.contains("session"),
        "{err}"
    );
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0);
    assert!(server.requests().iter().all(|r| r.path != "/api/token"));

    provider.start(session_tokens("late"));
    let home = backend.home().expect("home after session ready");
    assert_ne!(home.shelves.len(), 0);
    let requests = server.requests();
    assert_eq!(state.tokens.load(Ordering::SeqCst), 0);
    let home_req = requests
        .iter()
        .find(|r| {
            r.path == "/pathfinder/v2/query" && r.json()["operationName"].as_str() == Some("home")
        })
        .expect("home query after session ready");
    assert_eq!(
        home_req.header("authorization"),
        Some("Bearer session-bearer-late")
    );
    let _ = std::fs::remove_dir_all(&cache_dir);
}

#[test]
fn session_tokens_win_over_rejected_cookie_and_valid_cookie_works_alone() {
    let (server, _state) = internal_test_server();
    let base = server.base_url();
    let cache_dir = temp_cache_dir("session-cookie-priority");
    let store = Arc::new(MemorySecretStore::default());
    let client = InternalClient::with_endpoints(
        endpoints_for(&base, Some(cache_dir.clone())),
        store.clone(),
    );
    client.set_web_cookie(Some("sp_dc=badcookie")).unwrap();
    let err = client.user_token().expect_err("bad cookie primes cooldown");
    assert!(err.to_string().contains("sp_dc"), "{err}");
    let token_calls_after_bad = server
        .requests()
        .iter()
        .filter(|r| r.path == "/api/token" || r.path == "/get_access_token")
        .count();
    assert!(token_calls_after_bad >= 1, "bad cookie tried token mint");

    // Attach a live session while the rejected cookie is still in cooldown.
    let provider = Arc::new(FakeSessionProvider::new(session_tokens("live"), vec![]));
    let client = client.with_session_tokens(provider);
    assert_eq!(
        client.cached_user_token().map(|t| t.access_token),
        Some("session-bearer-live".to_string())
    );
    assert_eq!(
        client.web_token_status(),
        WebTokenStatus::User {
            name: Some("alex".into())
        }
    );
    let token = client
        .user_token()
        .expect("live session must work during cookie cooldown");
    assert_eq!(token.access_token, "session-bearer-live");
    assert_eq!(token.client_token.as_deref(), Some("session-client-live"));

    let home = client
        .persisted_query("home", json!({}), true)
        .expect("require_user read works with live session");
    assert!(home.pointer("/data/home").is_some());
    let cluster = client
        .spclient_get_json("/connect-state/v1/cluster", &[], false)
        .expect("non-user read works with live session");
    assert!(cluster.get("devices").is_some());
    let token_calls = server
        .requests()
        .iter()
        .filter(|r| r.path == "/api/token" || r.path == "/get_access_token")
        .count();
    assert_eq!(
        token_calls, token_calls_after_bad,
        "session token must not mint the stale cookie token"
    );
    for req in server
        .requests()
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query" || r.path == "/connect-state/v1/cluster")
    {
        assert_eq!(
            req.header("authorization"),
            Some("Bearer session-bearer-live")
        );
        assert_eq!(req.header("client-token"), Some("session-client-live"));
    }

    // Without a session source, a valid cookie is still the user token source.
    let store2 = Arc::new(MemorySecretStore::default());
    let cookie_only =
        InternalClient::with_endpoints(endpoints_for(&base, Some(cache_dir.clone())), store2);
    cookie_only.set_web_cookie(Some("sp_dc=cookie123")).unwrap();
    let cookie_token = cookie_only
        .user_token()
        .expect("valid cookie works without a session");
    assert_eq!(cookie_token.access_token, "user-token-456");
    let home = cookie_only
        .persisted_query("home", json!({}), true)
        .expect("cookie user read");
    assert!(home.pointer("/data/home").is_some());
    let cluster = cookie_only
        .spclient_get_json("/connect-state/v1/cluster", &[], false)
        .expect("cookie non-user read");
    assert!(cluster.get("devices").is_some());
    let _ = std::fs::remove_dir_all(&cache_dir);
}

struct FallbackProbeProvider {
    calls: Arc<AtomicUsize>,
}

impl SessionTokenProvider for FallbackProbeProvider {
    fn is_available(&self) -> bool {
        true
    }

    fn cached(&self) -> Option<SessionTokens> {
        Some(session_tokens("probe"))
    }

    fn refresh(&self) -> Option<SessionTokens> {
        self.cached()
    }

    fn invalidate(&self) {}

    fn username(&self) -> Option<String> {
        Some("probe".into())
    }

    fn session_track(&self, _id: &str) -> Option<Track> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        None
    }

    fn session_album_details(&self, _id: &str) -> Option<AlbumDetails> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        None
    }

    fn session_artist_details(&self, _id: &str) -> Option<ArtistDetails> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        None
    }

    fn session_show_details(&self, _id: &str) -> Option<ShowDetails> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        None
    }

    fn session_episode(&self, _id: &str) -> Option<EpisodeDetails> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        None
    }

    fn session_playlist_details(&self, _id: &str, _me_id: &str) -> Option<PlaylistDetails> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        None
    }
}

#[test]
fn rate_limited_details_skip_blocking_session_fallbacks() {
    let server = TestServer::start(|req: &Request| {
        if req.path == "/pathfinder/v2/query" {
            Response::json(
                429,
                json!({"error": {"status": 429, "message": "slow down"}}),
            )
            .with_header("retry-after", "30")
        } else {
            Response::json(200, json!({"data": {}}))
        }
    });
    let store = support::memory_store_with_token(&valid_token("oauth-token", None));
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(FallbackProbeProvider {
        calls: Arc::clone(&calls),
    });
    let internal =
        InternalClient::with_endpoints(endpoints_for(&server.base_url(), None), store.clone())
            .with_session_tokens(provider)
            .with_rate_limit_gate(RateLimitGate::new());
    let backend = RealBackend::with_config(test_config(&server.base_url()), Some(store))
        .with_internal(internal)
        .with_internal_only(true);

    let errors: [BackendResult<()>; 7] = [
        backend.playlist_get("p1").map(|_| ()),
        backend.get_track("t1").map(|_| ()),
        backend.get_album("al1").map(|_| ()),
        backend.get_artist("ar1").map(|_| ()),
        backend.show_details("s1").map(|_| ()),
        backend.show_episodes("s1", 0, 50).map(|_| ()),
        backend.episode("e1").map(|_| ()),
    ];
    for result in errors {
        let err = result.expect_err("internal 429 must stay an error");
        assert!(err.to_lowercase().contains("rate limit"), "{err}");
    }
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "RateLimited detail errors must not run session metadata fallbacks"
    );
    let pathfinder_calls = server
        .requests()
        .iter()
        .filter(|r| r.path == "/pathfinder/v2/query")
        .count();
    assert_eq!(
        pathfinder_calls, 1,
        "one 429 arms the hold; later calls stay local"
    );
}
