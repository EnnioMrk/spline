//! Engine-side tests that need no Spotify account, network, or audio device.

mod support;

use std::sync::Arc;

use spline_core::backend::mock::MockBackend;
use spline_core::backend::real::RealBackend;
use spline_core::backend::Backend;
use spline_core::models::*;
use spline_core::prefetch::{choose_prefetch_format, plan_prefetch, PrefetchFormat};
use spline_core::queue::{QueueEntry, QueueOverlay, PROVIDER_CONTEXT, PROVIDER_QUEUE};
use spline_core::storage::{MemorySecretStore, SecretStore};

use support::{memory_store_with_token, test_config, valid_token};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "spline-engine-{tag}-{}-{nanos}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn track(id: &str) -> Track {
    Track {
        id: id.to_string(),
        uri: format!("spotify:track:{id}"),
        name: id.to_string(),
        artists: vec![],
        album: TrackAlbum {
            id: "al".into(),
            uri: "spotify:album:al".into(),
            name: "Album".into(),
            cover: String::new(),
        },
        cover: String::new(),
        duration_ms: 180_000,
        explicit: false,
        is_local: false,
        is_playable: true,
        added_at: None,
        popularity: None,
        is_liked: None,
    }
}

#[test]
fn cache_stats_and_clear_only_remove_cache_contents() {
    let dir = temp_dir("cache");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/a.bin"), vec![7u8; 120]).unwrap();
    std::fs::write(dir.join("b.bin"), vec![3u8; 30]).unwrap();

    let store: Arc<dyn spline_core::storage::SecretStore> = Arc::new(MemorySecretStore::default());
    let mut backend = RealBackend::with_config(test_config("http://127.0.0.1:1"), Some(store));
    let no_path = backend.cache_info().unwrap();
    assert!(!no_path.exists);
    assert_eq!(no_path.files, 0);
    assert!(backend.clear_cache().is_err());

    backend.set_cache_path(Some(dir.to_str().unwrap())).unwrap();
    let info = backend.cache_info().unwrap();
    assert!(info.exists);
    assert_eq!(info.files, 2);
    assert_eq!(info.bytes, 150);
    assert!(info.note.unwrap_or_default().contains("network"));

    backend.clear_cache().unwrap();
    assert!(dir.is_dir(), "cache directory itself must stay");
    let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert!(entries.is_empty(), "cache contents must be removed");
    let info = backend.cache_info().unwrap();
    assert!(info.exists);
    assert_eq!(info.files, 0);
    assert_eq!(info.bytes, 0);

    // Unsafe roots are refused.
    backend.set_cache_path(Some("/")).unwrap();
    assert!(backend.clear_cache().unwrap_err().contains("Refusing"));
    #[cfg(unix)]
    {
        let link = temp_dir("cache-link").join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        backend
            .set_cache_path(Some(link.to_str().unwrap()))
            .unwrap();
        assert!(backend.clear_cache().unwrap_err().contains("Refusing"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prefetch_reports_honest_error_without_engine_or_session() {
    let store = memory_store_with_token(&valid_token("tok", None));
    let typed: Arc<dyn spline_core::storage::SecretStore> = store;
    let mut cfg = test_config("http://127.0.0.1:1");
    cfg.enable_streaming = true;
    let mut backend = RealBackend::with_config(cfg, Some(typed));
    assert!(backend.prefetch(&[]).unwrap_err().contains("No tracks"));
    let local = Track {
        uri: "file:///tmp/local.mp3".into(),
        id: "local".into(),
        name: "Local".into(),
        artists: vec![],
        album: TrackAlbum {
            id: "al".into(),
            uri: "spotify:album:al".into(),
            name: "Album".into(),
            cover: String::new(),
        },
        cover: String::new(),
        duration_ms: 1000,
        explicit: false,
        is_local: true,
        is_playable: true,
        added_at: None,
        popularity: None,
        is_liked: None,
    };
    let err = backend.prefetch(&[local]).unwrap_err();
    assert!(err.contains("No streamable Spotify tracks"), "{err}");
    let err = backend.prefetch(&[track("t1")]).unwrap_err();
    assert!(
        err.contains("engine") || err.contains("not available") || err.contains("not enabled"),
        "unexpected prefetch error: {err}"
    );
    assert!(
        err.contains("key")
            || err.contains("encrypted")
            || err.contains("engine")
            || err.contains("not available")
    );
}

#[test]
fn queue_edits_and_prefetch_fail_cleanly_without_integrated_player() {
    let store = memory_store_with_token(&valid_token("tok", None));
    let typed: Arc<dyn spline_core::storage::SecretStore> = store;
    let mut backend = RealBackend::with_config(test_config("http://127.0.0.1:1"), Some(typed));
    let err = backend.queue_remove("q1").unwrap_err();
    assert!(err.contains("unsupported"), "{err}");
    assert!(backend.queue_reorder(0, 1).is_err());
    assert!(backend
        .queue_undo_remove(UndoRemoveItem {
            queue_id: "q1".into(),
            track: track("t1"),
            index: 0,
        })
        .is_err());
    assert!(backend.queue_clear().is_err());
    assert!(!backend.queue_prepend_supported());
    let state = backend.offline_state();
    assert!(!state.offline);
    assert_eq!(state.engine_connected, None);
    assert!(state.can_play_streaming);
    assert!(state.can_play_local);
}

#[test]
fn offline_state_reports_missing_auth_without_engine() {
    let store: Arc<dyn spline_core::storage::SecretStore> = Arc::new(MemorySecretStore::default());
    let backend = RealBackend::with_config(test_config("http://127.0.0.1:1"), Some(store));
    let state = backend.offline_state();
    assert!(!state.offline);
    assert_eq!(state.engine_connected, None);
    assert!(!state.can_play_streaming);
    assert!(state.can_play_local);
}

#[test]
fn audio_settings_add_crossfade_and_autoplay_persistence() {
    let old = serde_json::json!({
        "eqEnabled": false,
        "eqBandsDb": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        "normalizeVolume": false,
        "gapless": true,
        "playbackSpeed": 1.0
    });
    let migrated: AudioSettings = serde_json::from_value(old).unwrap();
    assert_eq!(migrated.crossfade_ms, 0);
    assert!(migrated.autoplay);

    let clamped = AudioSettings {
        crossfade_ms: 50_000,
        autoplay: false,
        ..AudioSettings::default()
    }
    .validated();
    assert_eq!(clamped.crossfade_ms, CROSSFADE_MAX_MS);
    assert!(!clamped.autoplay);
    let value = serde_json::to_value(&clamped).unwrap();
    assert_eq!(value["crossfadeMs"], CROSSFADE_MAX_MS);
    assert_eq!(value["autoplay"], false);

    let store = Arc::new(MemorySecretStore::default());
    let typed: Arc<dyn spline_core::storage::SecretStore> = store.clone();
    let mut backend =
        RealBackend::with_config(test_config("http://127.0.0.1:1"), Some(typed.clone()));
    let settings = AudioSettings {
        crossfade_ms: 3500,
        autoplay: false,
        ..AudioSettings::default()
    };
    backend.set_audio_settings(settings.clone()).unwrap();
    assert_eq!(backend.get_audio_settings(), settings);
    let raw = store.get("spline.audio.settings").unwrap().unwrap();
    assert!(raw.contains("crossfadeMs"));
    assert!(raw.contains("autoplay"));
    let reloaded = RealBackend::with_config(test_config("http://127.0.0.1:1"), Some(typed));
    assert_eq!(reloaded.get_audio_settings().crossfade_ms, 3500);
    assert!(!reloaded.get_audio_settings().autoplay);
}

#[test]
fn autoplay_fallback_uses_radio_for_anonymous_and_context_for_user() {
    let guest = MockBackend::signed_out();
    let plan = guest
        .autoplay_context("spotify:track:glass-01-word")
        .unwrap();
    assert_eq!(plan.source, "radio");
    assert!(plan.playlist_uri.is_some());
    assert_ne!(plan.tracks.len(), 0);

    let user = MockBackend::new();
    let plan = user
        .autoplay_context("spotify:track:glass-01-word")
        .unwrap();
    assert_eq!(plan.source, "context-resolve");
    assert_ne!(plan.tracks.len(), 0);
}

#[test]
fn prefetch_and_queue_overlay_pure_logic() {
    let uris = vec![
        "spotify:track:a".to_string(),
        "spotify:track:a".to_string(),
        "spotify:local:x:y:z:10".to_string(),
        "spotify:episode:e".to_string(),
    ];
    assert_eq!(
        plan_prefetch(&uris),
        vec![
            "spotify:track:a".to_string(),
            "spotify:episode:e".to_string()
        ]
    );
    let (format, rate) =
        choose_prefetch_format(160, &[PrefetchFormat::Mp3_160, PrefetchFormat::Ogg96]).unwrap();
    assert_eq!(format, PrefetchFormat::Mp3_160);
    assert_eq!(rate, 20 * 1024);

    let mut overlay = QueueOverlay::new();
    overlay.seed(
        Some(QueueEntry::new("cur".into(), track("a"), PROVIDER_CONTEXT)),
        vec![],
        vec![
            QueueEntry::new("n1".into(), track("b"), PROVIDER_QUEUE),
            QueueEntry::new("n2".into(), track("c"), PROVIDER_CONTEXT),
        ],
        "spotify:album:al",
        "Album",
    );
    let effect = overlay.remove("n1");
    assert!(effect.changed && effect.push);
    assert_eq!(overlay.last_removed.as_ref().unwrap().1.queue_id, "n1");
    let undo = UndoRemoveItem {
        queue_id: "n1".into(),
        track: track("b"),
        index: 0,
    };
    assert!(overlay.undo_remove(&undo).changed);
    let effect = overlay.clear_manual();
    assert!(effect.changed);
    assert_eq!(overlay.next.len(), 1);
    assert_eq!(overlay.next[0].track.id, "c");
}
