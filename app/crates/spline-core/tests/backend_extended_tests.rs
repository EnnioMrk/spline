//! Parity tests for the new backend trait methods (mock backend + models).

use spline_core::backend::mock::MockBackend;
use spline_core::backend::Backend;
use spline_core::models::*;

#[test]
fn mock_devices_transfer_and_recently_played() {
    let mut b = MockBackend::new();
    let devices = b.devices().unwrap();
    assert!(devices.len() >= 3);
    assert!(devices
        .iter()
        .any(|d| d.active && d.name == "Spline Desktop"));
    assert!(devices.iter().any(|d| d.kind == "Speaker" && !d.active));
    let first_id = devices[0].id.clone();
    b.transfer_playback("living-room", true).unwrap();
    let after = b.devices().unwrap();
    assert!(after.iter().find(|d| d.id == "living-room").unwrap().active);
    assert!(!after.iter().find(|d| d.id == first_id).unwrap().active);
    assert!(!b.player_state().paused);
    assert!(b.transfer_playback("missing", false).is_err());

    let recent = b.recently_played().unwrap();
    assert_eq!(recent.len(), 8);
    let mut uris: Vec<&str> = recent.iter().map(|t| t.uri.as_str()).collect();
    uris.sort_unstable();
    uris.dedup();
    assert_eq!(uris.len(), recent.len());
}

#[test]
fn mock_search_page_slices_search_results() {
    let b = MockBackend::new();
    let all = b.search("glass", "all").unwrap();
    assert!(all.items.len() >= 2);
    let page = b.search_page("glass", "all", 1, 1).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].uri, all.items[1].uri);
    assert_eq!(page.source.as_deref(), Some("spline-mock"));
    let past_end = b.search_page("glass", "all", 999, 10).unwrap();
    assert_eq!(past_end.items.len(), 0);
}

#[test]
fn mock_auth_status_login_logout_events() {
    let mut b = MockBackend::new();
    let status = b.auth_status();
    assert!(status.authenticated);
    assert_eq!(status.user_name.as_deref(), Some("Alex Rivera"));
    assert_eq!(status.product.as_deref(), Some("premium"));
    assert_eq!(b.auth_events().len(), 0);
    b.logout().unwrap();
    assert!(!b.auth_status().authenticated);
    assert_eq!(b.auth_events().last().unwrap().kind, "logout");
    b.login().unwrap();
    assert!(b.auth_status().authenticated);
    assert_eq!(b.auth_events().last().unwrap().kind, "login");
}

#[test]
fn mock_library_and_catalog_details_are_realistic() {
    let b = MockBackend::new();
    let artist = b.get_artist("nova").unwrap();
    assert!(artist.latest_release.is_some());
    assert_ne!(artist.popular_tracks.len(), 0);
    let album = b.get_album("glass-hours").unwrap();
    assert_eq!(album.track_list.len(), 10);
    assert_eq!(album.album.track_count, 10);
    let local = b.local_tracks().unwrap();
    assert_eq!(local.len(), 3);
    assert!(local.iter().all(|t| t.is_local));
    let lib = b.library_state();
    assert_eq!(lib.local_files.unwrap().len(), 3);
    assert_ne!(lib.albums.len(), 0);
    assert_ne!(lib.artists.len(), 0);
}

#[test]
fn new_models_serde_roundtrip_camel_case() {
    let device = Device {
        id: "d1".into(),
        name: "Spline Desktop".into(),
        kind: "Computer".into(),
        active: true,
        volume_percent: Some(72),
        is_private_session: Some(false),
        is_restricted: Some(false),
    };
    let value = serde_json::to_value(&device).unwrap();
    assert_eq!(value["type"], "Computer");
    assert!(value.get("kind").is_none());
    assert_eq!(value["isPrivateSession"], false);
    let back: Device = serde_json::from_value(value).unwrap();
    assert_eq!(back, device);

    let status = AuthStatus {
        authenticated: true,
        user_name: Some("Alex".into()),
        product: Some("premium".into()),
        streaming: Some(true),
    };
    let value = serde_json::to_value(&status).unwrap();
    assert_eq!(value["userName"], "Alex");
    assert_eq!(value["streaming"], true);
    let back: AuthStatus = serde_json::from_value(value).unwrap();
    assert_eq!(back, status);

    let event = AuthEvent {
        kind: "login".into(),
        message: "Signed in".into(),
    };
    let value = serde_json::to_value(&event).unwrap();
    assert_eq!(value["kind"], "login");
    let back: AuthEvent = serde_json::from_value(value).unwrap();
    assert_eq!(back, event);
}

#[test]
fn mock_signed_out_waits_for_non_blocking_login() {
    use spline_core::models::LoginPoll;
    let mut b = MockBackend::signed_out();
    assert!(!b.auth_status().authenticated);
    assert!(b.profile().is_ok());
    assert_eq!(b.login_poll(), LoginPoll::Idle);
    b.login_start().unwrap();
    assert_eq!(b.login_poll(), LoginPoll::Succeeded);
    assert!(b.auth_status().authenticated);
    assert_eq!(b.auth_events().last().unwrap().kind, "login");
}
