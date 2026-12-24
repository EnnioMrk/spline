//! Backend, storage, and wire-shape tests. No GUI runtime or network needed.

use std::sync::atomic::{AtomicUsize, Ordering};

use spline_core::backend::mock::MockBackend;
use spline_core::backend::real::RealBackend;
use spline_core::backend::{create, use_mock_from_env, Backend};
use spline_core::models::*;
use spline_core::storage::{FileSecretStore, KvStore, MemorySecretStore, SecretStore};

fn temp_dir(name: &str) -> std::path::PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "spline-test-{}-{}-{}",
        name,
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn mock_starts_with_fixture_track_and_paused() {
    let backend = MockBackend::new();
    let state = backend.player_state();
    assert!(state.paused);
    assert!(state.track.is_some());
    assert_eq!(state.volume, 0.72);
    assert_eq!(state.repeat, "off");
    assert!(state.context.is_some());
    let queue = backend.queue_state();
    assert!(queue.current.is_some());
    assert_ne!(queue.next.len(), 0);
    assert!(queue.can_reorder);
}

#[test]
fn mock_player_controls_and_clamping() {
    let mut b = MockBackend::new();
    b.play().unwrap();
    assert!(!b.player_state().paused);
    b.pause().unwrap();
    assert!(b.player_state().paused);
    b.toggle_play().unwrap();
    assert!(!b.player_state().paused);

    b.seek(10_000_000).unwrap();
    assert_eq!(b.player_state().progress_ms, b.player_state().duration_ms);
    b.seek(1234).unwrap();
    assert_eq!(b.progress_ms(), 1234);

    b.set_volume(3.0).unwrap();
    assert_eq!(b.player_state().volume, 1.0);
    b.set_volume(-2.0).unwrap();
    assert_eq!(b.player_state().volume, 0.0);
    b.toggle_mute().unwrap();
    assert!(b.player_state().muted);
    b.set_volume(0.5).unwrap();
    assert!(!b.player_state().muted);

    b.set_shuffle(true).unwrap();
    assert!(b.player_state().shuffle);
    b.set_repeat("track").unwrap();
    assert_eq!(b.player_state().repeat, "track");
    assert!(b.set_repeat("bogus").is_err());

    let track = b.get_track("glass-06").unwrap().unwrap();
    let uri = track.uri.clone();
    assert!(!b.is_liked(&uri));
    b.set_liked(&uri, true).unwrap();
    assert!(b.is_liked(&uri));
    assert!(b.library_state().liked.track_count >= 1);
    b.set_liked(&uri, false).unwrap();
    assert!(!b.is_liked(&uri));
}

#[test]
fn mock_next_advances_queue_and_back_restores() {
    let mut b = MockBackend::new();
    let first = b.player_state().track.unwrap().uri;
    let next_uri = b.queue_state().next[0].track.uri.clone();
    b.next().unwrap();
    assert_eq!(b.player_state().track.unwrap().uri, next_uri);
    assert_ne!(b.queue_state().previous.len(), 0);
    assert_eq!(b.player_state().context.as_ref().unwrap().kind, "album");

    // Back within 3 seconds goes to the previous track.
    b.back().unwrap();
    assert_eq!(b.player_state().track.unwrap().uri, first);
}

#[test]
fn mock_back_restarts_when_past_three_seconds() {
    let mut b = MockBackend::new();
    b.seek(10_000).unwrap();
    b.back().unwrap();
    assert_eq!(b.player_state().progress_ms, 0);
}

#[test]
fn mock_tick_advances_progress_and_auto_nexts() {
    let mut b = MockBackend::new();
    b.play().unwrap();
    b.seek(0).unwrap();
    let out = b.tick(500);
    assert_eq!(out.progress, Some((500, b.duration_ms())));
    assert!(!out.player_changed);

    let current = b.player_state().track.unwrap().uri;
    let remaining = b.duration_ms();
    b.seek(remaining - 100).unwrap();
    let out = b.tick(500);
    assert!(out.player_changed);
    assert!(out.queue_changed);
    assert_ne!(b.player_state().track.unwrap().uri, current);
}

#[test]
fn mock_repeat_track_restarts_instead_of_advancing() {
    let mut b = MockBackend::new();
    b.set_repeat("track").unwrap();
    b.play().unwrap();
    let current = b.player_state().track.unwrap().uri;
    let remaining = b.duration_ms();
    b.seek(remaining - 10).unwrap();
    b.tick(50);
    assert_eq!(b.player_state().track.unwrap().uri, current);
    assert_eq!(b.player_state().progress_ms, 0);
    assert!(!b.player_state().paused);
}

#[test]
fn mock_play_uri_context_sets_queue_and_context() {
    let mut b = MockBackend::new();
    b.play_uri("spotify:playlist:late-night-focus", None)
        .unwrap();
    let player = b.player_state();
    assert_eq!(player.context.as_ref().unwrap().name, "Late Night Focus");
    assert_eq!(player.context.as_ref().unwrap().kind, "playlist");
    assert!(!player.paused);
    let queue = b.queue_state();
    assert_eq!(queue.context_name, "Late Night Focus");
    assert_eq!(queue.next.len(), 4);

    b.play_uri(
        "spotify:track:glass-02-word",
        Some("spotify:album:glass-hours"),
    )
    .unwrap();
    assert_eq!(b.player_state().track.unwrap().id, "glass-02-word");
    assert_eq!(b.player_state().context.as_ref().unwrap().kind, "album");
    assert!(b.play_uri("spotify:track:missing", None).is_err());

    // A context URI with no track works too.
    b.play_uri("spotify:collection:tracks", None).unwrap();
    assert_eq!(
        b.player_state().context.as_ref().unwrap().name,
        "Liked Songs"
    );
}

#[test]
fn mock_queue_add_remove_reorder_undo() {
    let mut b = MockBackend::new();
    let track = b.get_track("glass-03-word").unwrap().unwrap();
    let before = b.queue_state().next.len();
    b.queue_add(track.clone(), "next").unwrap();
    assert_eq!(b.queue_state().next.len(), before + 1);
    assert_eq!(b.queue_state().next[0].track.uri, track.uri);
    b.queue_add(track, "end").unwrap();
    assert_eq!(b.queue_state().next.len(), before + 2);
    assert!(b.queue_add(b.player_state().track.unwrap(), "mid").is_err());

    let qid = b.queue_state().next[0].queue_id.clone();
    b.queue_remove(&qid).unwrap();
    assert_eq!(b.queue_state().next.len(), before + 1);
    assert!(!b.queue_state().next.iter().any(|i| i.queue_id == qid));

    let undo = UndoRemoveItem {
        queue_id: "wrong-id".into(),
        track: b.queue_state().next[0].track.clone(),
        index: 0,
    };
    // Wrong queue id does not undo.
    assert!(!b.queue_undo_remove(undo).unwrap());
    b.queue_remove(&qid).unwrap();

    let len = b.queue_state().next.len();
    assert!(b.queue_reorder(0, len - 1).unwrap());
    assert!(!b.queue_reorder(0, 999).unwrap());
}

#[test]
fn mock_queue_undo_restores_last_removed() {
    let mut b = MockBackend::new();
    let item = b.queue_state().next[1].clone();
    b.queue_remove(&item.queue_id).unwrap();
    let restored = b
        .queue_undo_remove(UndoRemoveItem {
            queue_id: item.queue_id.clone(),
            track: item.track.clone(),
            index: 1,
        })
        .unwrap();
    assert!(restored);
    assert_eq!(b.queue_state().next[1].queue_id, item.queue_id);
    // Undo is single-use.
    assert!(!b
        .queue_undo_remove(UndoRemoveItem {
            queue_id: item.queue_id,
            track: item.track,
            index: 1,
        })
        .unwrap());
}

#[test]
fn mock_library_save_remove_album_artist() {
    let mut b = MockBackend::new();
    let album = b.get_album("paper-tiger").unwrap();
    let album_uri = album.album.uri.clone();
    assert!(!b.is_saved(&album_uri));
    b.save_album(album.album.clone()).unwrap();
    assert!(b.is_saved(&album_uri));
    assert!(b.library_state().albums.iter().any(|a| a.uri == album_uri));
    b.remove_album(album.album).unwrap();
    assert!(!b.is_saved(&album_uri));

    let artist = b.get_artist("mira").unwrap();
    assert!(!b.is_saved(&artist.artist.uri));
    b.follow_artist(artist.artist.clone()).unwrap();
    assert!(b.is_saved(&artist.artist.uri));
    let artist_uri = artist.artist.uri.clone();
    b.unfollow_artist(artist.artist).unwrap();
    assert!(!b.is_saved(&artist_uri));

    let track = b.get_album("salt-static").unwrap().track_list[0].clone();
    b.save_track(track.clone()).unwrap();
    assert!(b.library_state().liked.track_count >= 1);
    let liked = b.liked_details().unwrap();
    assert!(liked.track_list.iter().any(|t| t.uri == track.uri));
    b.remove_track(track).unwrap();
}

#[test]
fn mock_playlists_crud_and_reorder() {
    let mut b = MockBackend::new();
    let p = b.playlist_get("late-night-focus").unwrap();
    assert_eq!(p.playlist.track_count, 5);
    assert!(p.editable);

    let created = b.playlist_create("Test Mix", Some("desc")).unwrap();
    assert_eq!(created.name, "Test Mix");
    assert_eq!(created.track_count, 0);
    assert!(b
        .library_state()
        .playlists
        .iter()
        .any(|x| x.id == created.id));

    b.playlist_update_details(
        &created.id,
        PlaylistPatch {
            name: Some("Renamed Mix".into()),
            description: Some("new desc".into()),
        },
    )
    .unwrap();
    let got = b.playlist_get(&created.id).unwrap();
    assert_eq!(got.playlist.name, "Renamed Mix");
    assert_eq!(got.playlist.description.as_deref(), Some("new desc"));

    let tracks = b.get_album("salt-static").unwrap().track_list;
    b.playlist_add_tracks(&created.id, tracks.clone()).unwrap();
    let got = b.playlist_get(&created.id).unwrap();
    assert_eq!(got.track_list.len(), tracks.len());
    assert_eq!(got.playlist.track_count, tracks.len() as u32);

    b.playlist_reorder(&created.id, 0, 2).unwrap();
    let after = b.playlist_get(&created.id).unwrap();
    assert_eq!(after.track_list[2].id, tracks[0].id);

    b.playlist_remove_tracks(&created.id, vec![0, 1]).unwrap();
    let after = b.playlist_get(&created.id).unwrap();
    assert_eq!(after.track_list.len(), tracks.len() - 2);

    b.playlist_unsave(&created.id).unwrap();
    assert!(!b
        .library_state()
        .playlists
        .iter()
        .any(|x| x.id == created.id));
    b.playlist_save(&created.id).unwrap();
    assert!(b
        .library_state()
        .playlists
        .iter()
        .any(|x| x.id == created.id));

    // External playlist can be saved and unsaved too.
    b.playlist_save("city-pop-essentials").unwrap();
    assert!(b
        .library_state()
        .playlists
        .iter()
        .any(|x| x.id == "city-pop-essentials"));
    b.playlist_unsave("city-pop-essentials").unwrap();

    assert!(b.playlist_get("missing").is_err());
    assert!(b.liked_details().unwrap().track_list.len() >= 8);
    assert_eq!(b.local_tracks().unwrap().len(), 3);
}

#[test]
fn mock_catalog_home_search_lyrics_user() {
    let b = MockBackend::new();
    let album = b.get_album("glass-hours").unwrap();
    assert_eq!(album.track_list.len(), 10);
    assert_eq!(album.album.album_type, "album");

    let artist = b.get_artist("nova").unwrap();
    assert_ne!(artist.popular_tracks.len(), 0);
    assert_ne!(artist.albums.len(), 0);
    assert!(artist.latest_release.is_some());

    assert!(b.get_track("glass-01-word").unwrap().is_some());
    assert!(b
        .get_track("spotify:track:glass-01-word")
        .unwrap()
        .is_some());
    assert!(b.get_track("nope").unwrap().is_none());

    let home = b.home().unwrap();
    assert_eq!(home.mixes.len(), 3);
    assert_eq!(home.shelves.len(), 3);
    assert!(home.blend_title.is_some());

    let all = b.search("glass", "all").unwrap();
    assert!(all.items.iter().any(|i| i.kind == "album"));
    assert!(all.items.iter().any(|i| i.kind == "track"));
    assert_eq!(b.search("", "all").unwrap().items.len(), 0);
    let artists_only = b.search("nova", "artists").unwrap();
    assert!(artists_only.items.iter().all(|i| i.kind == "artist"));
    assert_ne!(artists_only.items.len(), 0);
    assert!(b
        .search("alex", "users")
        .unwrap()
        .items
        .iter()
        .any(|i| i.kind == "user"));

    let track = b.get_track("glass-01-word").unwrap().unwrap();
    let lyrics = b.lyrics(&track, None).unwrap();
    assert_eq!(lyrics.kind, "word");
    assert_eq!(lyrics.lines.len(), 18);
    assert!(lyrics.lines[0].words.is_some());

    let inst = b.get_track("glass-05-inst").unwrap().unwrap();
    assert_eq!(b.lyrics(&inst, None).unwrap().kind, "instrumental");
    let none_track = b.get_track("glass-09-none").unwrap().unwrap();
    assert_eq!(b.lyrics(&none_track, None).unwrap().kind, "none");
    let err_track = b.get_track("night-07-err").unwrap().unwrap();
    assert_eq!(b.lyrics(&err_track, None).unwrap().kind, "error");
    assert_eq!(b.lyrics(&track, Some("unknown")).unwrap().kind, "error");
    assert_eq!(b.lyrics_providers().len(), 2);

    let user = b.profile().unwrap();
    assert_eq!(user.name, "Alex Rivera");
    assert!(b.platform_info().native);
}

#[test]
fn mock_search_history_and_report_validation() {
    let mut b = MockBackend::new();
    assert_eq!(b.search_history().recent_queries.len(), 0);
    b.add_search_history("glass", None);
    b.add_search_history(
        "nova",
        Some(b.search("nova", "artists").unwrap().items[0].clone()),
    );
    assert_eq!(b.search_history().recent_queries.len(), 2);
    assert_eq!(b.search_history().recent_items.len(), 1);
    b.clear_search_history();
    assert_eq!(b.search_history().recent_queries.len(), 0);

    let report = LyricsReport {
        track_uri: "spotify:track:glass-01-word".into(),
        provider: Some("spline-mock".into()),
        issue: "timing".into(),
        description: String::new(),
    };
    assert!(b.report_lyrics(report).is_err());
    let ok = LyricsReport {
        track_uri: "spotify:track:glass-01-word".into(),
        provider: None,
        issue: "timing".into(),
        description: "Line 2 is late".into(),
    };
    b.report_lyrics(ok).unwrap();
}

#[test]
fn mock_blend_starts() {
    let mut b = MockBackend::new();
    let res = b.start_blend("alex").unwrap();
    assert!(res.started);
    assert!(res.message.is_some());
}

#[test]
fn real_backend_returns_not_configured_errors() {
    let mut b = RealBackend::new();
    let err = b.play().unwrap_err();
    assert!(err.contains("not configured"));
    assert!(b.home().unwrap_err().contains("not configured"));
    assert!(b.get_album("x").unwrap_err().contains("not configured"));
    assert!(b.playlist_get("x").unwrap_err().contains("not configured"));
    assert!(b.profile().unwrap_err().contains("not configured"));
    assert!(b
        .save_track(b.player_state().track.unwrap_or_else(|| Track {
            id: "x".into(),
            uri: "spotify:track:x".into(),
            name: "x".into(),
            artists: vec![],
            album: TrackAlbum {
                id: "a".into(),
                uri: "spotify:album:a".into(),
                name: "a".into(),
                cover: String::new(),
            },
            cover: String::new(),
            duration_ms: 0,
            explicit: false,
            is_local: false,
            is_playable: false,
            added_at: None,
            popularity: None,
            is_liked: None,
        }))
        .unwrap_err()
        .contains("not configured"));
    assert!(b.platform_info().native);
    assert!(!b
        .platform_info()
        .capabilities
        .get("spotify")
        .copied()
        .unwrap_or(true));
    assert_eq!(b.tick(1000), Default::default());
}

#[test]
fn backend_factory_selects_mock_or_real() {
    let mock = create(true);
    assert!(mock.home().is_ok());
    let real = create(false);
    assert!(real.home().is_err());
}

#[test]
fn backend_defaults_to_real_unless_demo_is_requested() {
    let expected = match std::env::var("SPLINE_BACKEND") {
        Ok(v) if v.eq_ignore_ascii_case("real") => false,
        Ok(v) if v.eq_ignore_ascii_case("mock") => true,
        _ => {
            std::env::var("SPLINE_DEMO")
                .is_ok_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
                || std::env::args().any(|a| a == "--demo")
        }
    };
    assert_eq!(use_mock_from_env(), expected);
    if std::env::var("SPLINE_BACKEND").is_err() && std::env::var("SPLINE_DEMO").is_err() {
        assert!(
            !use_mock_from_env(),
            "shipped default must be the real backend"
        );
    }
}

#[test]
fn wire_shapes_match_typescript_names() {
    let b = MockBackend::new();
    let player = serde_json::to_value(b.player_state()).unwrap();
    assert!(player.get("progressMs").is_some());
    assert!(player.get("durationMs").is_some());
    let track = b.get_track("glass-01-word").unwrap().unwrap();
    let track_json = serde_json::to_value(&track).unwrap();
    assert!(track_json.get("durationMs").is_some());
    assert!(track_json.get("isLocal").is_some());
    assert!(track_json.get("album").unwrap().get("name").is_some());

    let queue = serde_json::to_value(b.queue_state()).unwrap();
    assert!(queue.get("contextName").is_some());
    assert!(queue.get("canUndoRemove").is_some());

    let lib = serde_json::to_value(b.library_state()).unwrap();
    assert!(lib.get("localFiles").is_some());

    let item = serde_json::to_value(b.search("glass", "all").unwrap().items[0].clone()).unwrap();
    assert!(item.get("type").is_some());
    assert!(item.get("title").is_some());

    let lyrics = serde_json::to_value(b.lyrics(&track, None).unwrap()).unwrap();
    assert!(lyrics.get("type").is_some());

    let playlist = serde_json::to_value(b.playlist_get("late-night-focus").unwrap()).unwrap();
    assert!(playlist.get("trackList").is_some());
    assert!(playlist.get("trackCount").is_some());
    assert!(playlist.get("isOwned").is_some());

    let album = serde_json::to_value(b.get_album("glass-hours").unwrap()).unwrap();
    assert!(album.get("trackList").is_some());
    assert!(album.get("albumType").is_some());
}

#[test]
fn memory_secret_store_roundtrip() {
    let store = MemorySecretStore::default();
    assert_eq!(store.get("token").unwrap(), None);
    store.set("token", "secret").unwrap();
    assert_eq!(store.get("token").unwrap().as_deref(), Some("secret"));
    store.delete("token").unwrap();
    assert_eq!(store.get("token").unwrap(), None);
}

#[test]
fn file_secret_store_roundtrip_and_permissions() {
    let dir = temp_dir("secrets");
    let path = dir.join("secure-store.json");
    {
        let store = FileSecretStore::open(&path).unwrap();
        store.set("refresh", "abc123").unwrap();
        store.set("refresh", "abc456").unwrap();
        assert_eq!(store.get("refresh").unwrap().as_deref(), Some("abc456"));
    }
    let reopened = FileSecretStore::open(&path).unwrap();
    assert_eq!(reopened.get("refresh").unwrap().as_deref(), Some("abc456"));
    reopened.delete("refresh").unwrap();
    assert_eq!(reopened.get("refresh").unwrap(), None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn kv_store_roundtrip() {
    let dir = temp_dir("kv");
    let path = dir.join("storage.json");
    {
        let kv = KvStore::open(&path).unwrap();
        assert_eq!(
            kv.get_or("settings", serde_json::json!({"theme": "dark"}))
                .unwrap(),
            serde_json::json!({"theme": "dark"})
        );
        kv.set("settings", serde_json::json!({"theme": "light"}))
            .unwrap();
    }
    let kv = KvStore::open(&path).unwrap();
    assert_eq!(
        kv.get_or("settings", serde_json::json!({})).unwrap(),
        serde_json::json!({"theme": "light"})
    );
    let _ = std::fs::remove_dir_all(&dir);
}
