//! Local upcoming-queue overlay used by the integrated Spotify player.
//!
//! The overlay is the source of truth for Spline's own queue edits. It is
//! seeded from the Web API queue and the Connect device state, keeps the
//! provider and uid fields of server entries, and drives playback through
//! librespot when the integrated Spline device is active.

use crate::models::{QueueItem, QueueState, Track, UndoRemoveItem};

/// Provider of a queue entry, matching the Spotify Connect provider names.
pub const PROVIDER_CONTEXT: &str = "context";
/// Provider for a track added with "Add to queue" or "Play next".
pub const PROVIDER_QUEUE: &str = "queue";
/// Provider for tracks appended by autoplay.
pub const PROVIDER_AUTOPLAY: &str = "autoplay";

/// One entry in the local upcoming queue.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueEntry {
    pub queue_id: String,
    pub track: Track,
    pub provider: String,
    pub uid: String,
}

impl QueueEntry {
    /// Build an entry from a full track.
    #[must_use]
    pub fn new(queue_id: String, track: Track, provider: impl Into<String>) -> Self {
        let uid = queue_id.clone();
        Self {
            queue_id,
            track,
            provider: provider.into(),
            uid,
        }
    }

    /// Convert to the wire-facing queue item.
    #[must_use]
    pub fn to_item(&self) -> QueueItem {
        QueueItem {
            queue_id: self.queue_id.clone(),
            track: self.track.clone(),
        }
    }
}

/// Playback request produced by the overlay for the engine thread.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PlayQueueRequest {
    /// Track URIs in playback order. Index 0 is the next track to play.
    pub uris: Vec<String>,
    /// Index into `uris` that must start playing.
    pub start_index: usize,
    /// Whether the player must start playing immediately.
    pub start_playing: bool,
}

/// Resolutions of one overlay mutation.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct QueueEffect {
    /// True when the visible queue changed.
    pub changed: bool,
    /// Playback request to send to the engine, if any.
    pub play: Option<PlayQueueRequest>,
    /// True when the Connect device queue should be updated.
    pub push: bool,
}

/// Local overlay of the upcoming queue and its play history.
#[derive(Clone, Debug, Default)]
pub struct QueueOverlay {
    pub current: Option<QueueEntry>,
    pub previous: Vec<QueueEntry>,
    pub next: Vec<QueueEntry>,
    pub context_uri: String,
    pub context_name: String,
    pub loading: bool,
    /// True after a local mutation that the server queue does not reflect yet.
    pub dirty: bool,
    /// True after the overlay was seeded at least once.
    pub seeded: bool,
    /// Monotonic local revision; increments on every mutation.
    pub revision: u64,
    /// Last removed item and its position, for undo.
    pub last_removed: Option<(usize, QueueEntry)>,
    next_key: u64,
}

impl QueueOverlay {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    fn make_id(&mut self, prefix: &str) -> String {
        self.next_key = self.next_key.wrapping_add(1);
        format!("{prefix}-{}-{}", self.next_key, self.revision)
    }

    /// Seed the overlay from a full snapshot. Clears local undo state.
    pub fn seed(
        &mut self,
        current: Option<QueueEntry>,
        previous: Vec<QueueEntry>,
        next: Vec<QueueEntry>,
        context_uri: impl Into<String>,
        context_name: impl Into<String>,
    ) -> bool {
        let next_context_uri: String = context_uri.into();
        let next_context_name: String = context_name.into();
        let changed =
            Self::visible_uris_changed(self.current.as_ref(), &self.next, current.as_ref(), &next)
                || self.context_uri != next_context_uri;
        self.current = current;
        self.previous = previous;
        self.next = next;
        self.context_uri = next_context_uri;
        self.context_name = next_context_name;
        self.dirty = false;
        self.seeded = true;
        self.last_removed = None;
        self.bump();
        changed
    }

    /// Mark the overlay as unseeded after a context change.
    pub fn reset_for_context(&mut self, context_uri: impl Into<String>) {
        self.context_uri = context_uri.into();
        self.context_name.clear();
        self.dirty = false;
        self.seeded = false;
        self.last_removed = None;
        self.bump();
    }

    fn visible_uris_changed(
        old_current: Option<&QueueEntry>,
        old_next: &[QueueEntry],
        new_current: Option<&QueueEntry>,
        new_next: &[QueueEntry],
    ) -> bool {
        old_current.map(|e| e.track.uri.as_str()) != new_current.map(|e| e.track.uri.as_str())
            || old_next.len() != new_next.len()
            || old_next
                .iter()
                .zip(new_next.iter())
                .any(|(a, b)| a.track.uri != b.track.uri)
    }

    /// Resolve provider and uid metadata from an engine queue snapshot.
    /// Entries stay in their current order; providers are matched by URI.
    pub fn apply_engine_providers(
        &mut self,
        current_provider: Option<&str>,
        next: &[(String, String)],
    ) {
        if let (Some(current), Some(provider)) = (self.current.as_mut(), current_provider) {
            if !provider.is_empty() {
                current.provider = provider.to_string();
            }
        }
        for entry in &mut self.next {
            if let Some((_, provider)) = next.iter().find(|(uri, _)| uri == &entry.track.uri) {
                if !provider.is_empty() {
                    entry.provider = provider.clone();
                }
            }
        }
    }

    /// Add a track at the front ("next") or end ("end") of the upcoming queue.
    pub fn add(&mut self, track: Track, position: &str) -> QueueEffect {
        let prefix = if position == "next" {
            "q-next"
        } else {
            "q-end"
        };
        let queue_id = self.make_id(prefix);
        let entry = QueueEntry::new(queue_id, track, PROVIDER_QUEUE);
        if position == "next" {
            self.next.insert(0, entry);
        } else {
            self.next.push(entry);
        }
        self.dirty = true;
        self.bump();
        QueueEffect {
            changed: true,
            play: None,
            push: true,
        }
    }

    /// Remove an entry from the upcoming queue by queue id.
    pub fn remove(&mut self, queue_id: &str) -> QueueEffect {
        let Some(index) = self.next.iter().position(|e| e.queue_id == queue_id) else {
            return QueueEffect::default();
        };
        let removed = self.next.remove(index);
        self.last_removed = Some((index, removed));
        self.dirty = true;
        self.bump();
        QueueEffect {
            changed: true,
            play: None,
            push: true,
        }
    }

    /// Move an entry inside the upcoming queue.
    pub fn reorder(&mut self, from: usize, to: usize) -> QueueEffect {
        let len = self.next.len();
        if from >= len || to >= len || from == to {
            return QueueEffect::default();
        }
        let entry = self.next.remove(from);
        self.next.insert(to, entry);
        self.dirty = true;
        self.bump();
        QueueEffect {
            changed: true,
            play: None,
            push: true,
        }
    }

    /// Restore the last removed entry at its original position.
    pub fn undo_remove(&mut self, item: &UndoRemoveItem) -> QueueEffect {
        let Some((index, removed)) = self.last_removed.clone() else {
            return QueueEffect::default();
        };
        if removed.queue_id != item.queue_id {
            return QueueEffect::default();
        }
        let at = index.min(self.next.len());
        self.next.insert(at, removed);
        self.last_removed = None;
        self.dirty = true;
        self.bump();
        QueueEffect {
            changed: true,
            play: None,
            push: true,
        }
    }

    /// Clear manually queued items, keeping context and autoplay entries.
    pub fn clear_manual(&mut self) -> QueueEffect {
        let before = self.next.len();
        self.next.retain(|e| e.provider != PROVIDER_QUEUE);
        let changed = self.next.len() != before;
        self.last_removed = None;
        if changed {
            self.dirty = true;
            self.bump();
        }
        QueueEffect {
            changed,
            play: None,
            push: changed,
        }
    }

    /// Clear every upcoming item. Used for local-only queue reset.
    pub fn clear_all(&mut self) -> QueueEffect {
        let changed = !self.next.is_empty();
        self.next.clear();
        self.last_removed = None;
        if changed {
            self.dirty = true;
            self.bump();
        }
        QueueEffect {
            changed,
            play: None,
            push: changed,
        }
    }

    #[must_use]
    pub fn next_uri(&self) -> Option<&str> {
        self.next.first().map(|e| e.track.uri.as_str())
    }

    /// Build a play request from the current entry and all upcoming entries.
    #[must_use]
    pub fn play_request_from_current(&self) -> Option<PlayQueueRequest> {
        let current = self.current.as_ref()?;
        let mut uris = Vec::with_capacity(self.next.len() + 1);
        uris.push(current.track.uri.clone());
        uris.extend(self.next.iter().map(|e| e.track.uri.clone()));
        Some(PlayQueueRequest {
            uris,
            start_index: 0,
            start_playing: true,
        })
    }

    /// Advance to the first upcoming entry.
    pub fn advance_next(&mut self) -> QueueEffect {
        let Some(entry) = self.next.first().cloned() else {
            return QueueEffect::default();
        };
        self.next.remove(0);
        if let Some(old) = self.current.take() {
            self.previous.insert(0, old);
            self.previous.truncate(20);
        }
        self.current = Some(entry);
        self.dirty = true;
        self.bump();
        QueueEffect {
            changed: true,
            play: self.play_request_from_current(),
            push: true,
        }
    }

    /// Go back to the last played entry. The old current becomes the first
    /// upcoming entry so a later `next` returns to it.
    pub fn go_back(&mut self) -> QueueEffect {
        let Some(entry) = self.previous.first().cloned() else {
            return QueueEffect::default();
        };
        self.previous.remove(0);
        if let Some(old) = self.current.take() {
            self.next.insert(0, old);
        }
        self.current = Some(entry);
        self.dirty = true;
        self.bump();
        QueueEffect {
            changed: true,
            play: self.play_request_from_current(),
            push: true,
        }
    }

    /// React to a playback track change reported by the player.
    /// If the new track is in the upcoming queue it becomes current; otherwise
    /// the queue is treated as changed by an external context and marked for
    /// resync from the server (`dirty = false`).
    pub fn on_track_changed(
        &mut self,
        uri: &str,
        track: Option<Track>,
        provider_hint: Option<&str>,
    ) -> bool {
        if self.current.as_ref().is_some_and(|e| e.track.uri == uri) {
            return false;
        }
        let mut from_next = false;
        let entry = if let Some(index) = self.next.iter().position(|e| e.track.uri == uri) {
            from_next = true;
            let entry = self.next.remove(index);
            // Tracks skipped before this one are dropped from the upcoming queue.
            self.next.drain(0..index);
            entry
        } else {
            let track = track.unwrap_or_else(|| placeholder_track(uri));
            let queue_id = self.make_id("q-current");
            QueueEntry::new(queue_id, track, provider_hint.unwrap_or(PROVIDER_CONTEXT))
        };
        if let Some(old) = self.current.take() {
            self.previous.insert(0, old);
            self.previous.truncate(20);
        }
        self.current = Some(entry);
        if !from_next {
            self.dirty = false;
        }
        self.bump();
        true
    }

    /// Append autoplay tracks and start the first one.
    pub fn start_autoplay(&mut self, tracks: Vec<Track>) -> QueueEffect {
        if tracks.is_empty() {
            return QueueEffect::default();
        }
        for track in tracks {
            let queue_id = self.make_id("q-autoplay");
            self.next
                .push(QueueEntry::new(queue_id, track, PROVIDER_AUTOPLAY));
        }
        let mut effect = self.advance_next();
        effect.push = true;
        effect
    }

    /// Append tracks without starting playback.
    pub fn append_autoplay(&mut self, tracks: Vec<Track>) -> bool {
        if tracks.is_empty() {
            return false;
        }
        for track in tracks {
            let queue_id = self.make_id("q-autoplay");
            self.next
                .push(QueueEntry::new(queue_id, track, PROVIDER_AUTOPLAY));
        }
        self.dirty = true;
        self.bump();
        true
    }

    /// Convert into the public `QueueState`.
    #[must_use]
    pub fn to_queue_state(&self, local_control: bool) -> QueueState {
        QueueState {
            current: self.current.as_ref().map(QueueEntry::to_item),
            previous: self.previous.iter().map(QueueEntry::to_item).collect(),
            next: self.next.iter().map(QueueEntry::to_item).collect(),
            context_name: self.context_name.clone(),
            context_uri: self.context_uri.clone(),
            loading: self.loading,
            can_reorder: local_control,
            can_undo_remove: local_control,
        }
    }

    /// Push payload entries (uri, provider, uid) for Connect `set_queue`.
    #[must_use]
    pub fn push_entries(&self) -> Vec<(String, String, String)> {
        self.next
            .iter()
            .map(|e| {
                let provider = if e.provider.is_empty() {
                    PROVIDER_CONTEXT.to_string()
                } else {
                    e.provider.clone()
                };
                (e.track.uri.clone(), provider, e.uid.clone())
            })
            .collect()
    }
}

fn placeholder_track(uri: &str) -> Track {
    let id = uri.rsplit(':').next().unwrap_or(uri).to_string();
    Track {
        id,
        uri: uri.to_string(),
        name: String::new(),
        artists: Vec::new(),
        album: crate::models::TrackAlbum {
            id: String::new(),
            uri: String::new(),
            name: String::new(),
            cover: String::new(),
        },
        cover: String::new(),
        duration_ms: 0,
        explicit: false,
        is_local: false,
        is_playable: true,
        added_at: None,
        popularity: None,
        is_liked: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ArtistRef, TrackAlbum};

    fn track(id: &str) -> Track {
        Track {
            id: id.to_string(),
            uri: format!("spotify:track:{id}"),
            name: id.to_string(),
            artists: vec![ArtistRef {
                id: "a".into(),
                uri: "spotify:artist:a".into(),
                name: "A".into(),
                avatar: None,
            }],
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

    fn seeded() -> QueueOverlay {
        let mut overlay = QueueOverlay::new();
        overlay.seed(
            Some(QueueEntry::new("cur".into(), track("a"), PROVIDER_CONTEXT)),
            vec![],
            vec![
                QueueEntry::new("n1".into(), track("b"), PROVIDER_CONTEXT),
                QueueEntry::new("n2".into(), track("c"), PROVIDER_QUEUE),
                QueueEntry::new("n3".into(), track("d"), PROVIDER_CONTEXT),
            ],
            "spotify:album:x",
            "Album",
        );
        overlay
    }

    /// Fake engine used by deterministic queue tests.
    #[derive(Default)]
    struct FakeEngine {
        played: Vec<PlayQueueRequest>,
        pushed: Vec<Vec<String>>,
    }

    impl FakeEngine {
        fn apply(&mut self, overlay: &QueueOverlay, effect: &QueueEffect) {
            if let Some(play) = &effect.play {
                self.played.push(play.clone());
            }
            if effect.push {
                self.pushed.push(
                    overlay
                        .push_entries()
                        .into_iter()
                        .map(|(uri, _, _)| uri)
                        .collect(),
                );
            }
        }
    }

    #[test]
    fn remove_reorder_undo_and_clear_follow_overlay_order() {
        let mut overlay = seeded();
        let mut engine = FakeEngine::default();

        let effect = overlay.remove("n2");
        engine.apply(&overlay, &effect);
        assert_eq!(overlay.next_uris_for_test(), vec!["b", "d"]);
        assert_eq!(overlay.last_removed.as_ref().unwrap().1.queue_id, "n2");
        assert!(effect.push);

        let effect = overlay.reorder(0, 1);
        engine.apply(&overlay, &effect);
        assert_eq!(overlay.next_uris_for_test(), vec!["d", "b"]);
        assert!(!overlay.reorder(0, 99).changed);

        let undo = UndoRemoveItem {
            queue_id: "n2".into(),
            track: track("c"),
            index: 1,
        };
        let effect = overlay.undo_remove(&undo);
        engine.apply(&overlay, &effect);
        assert_eq!(overlay.next_uris_for_test(), vec!["d", "c", "b"]);
        assert!(!overlay.undo_remove(&undo).changed);

        // Clear keeps context entries and drops manual queue entries.
        assert_eq!(overlay.next[0].provider, PROVIDER_CONTEXT);
        assert_eq!(overlay.next[1].provider, PROVIDER_QUEUE);
        assert_eq!(overlay.next[2].provider, PROVIDER_CONTEXT);
        let effect = overlay.clear_manual();
        engine.apply(&overlay, &effect);
        assert_eq!(overlay.next_uris_for_test(), vec!["d", "b"]);
        assert_eq!(engine.pushed.len(), 4);
    }

    #[test]
    fn next_and_back_drive_engine_queue_from_overlay() {
        let mut overlay = seeded();
        let mut engine = FakeEngine::default();

        let effect = overlay.advance_next();
        engine.apply(&overlay, &effect);
        let play = engine.played.last().unwrap();
        assert_eq!(
            play.uris,
            vec!["spotify:track:b", "spotify:track:c", "spotify:track:d"]
        );
        assert_eq!(play.start_index, 0);
        assert!(play.start_playing);
        assert_eq!(overlay.current.as_ref().unwrap().track.id, "b");
        assert_eq!(overlay.previous[0].track.id, "a");

        let effect = overlay.go_back();
        engine.apply(&overlay, &effect);
        let play = engine.played.last().unwrap();
        assert_eq!(
            play.uris,
            vec![
                "spotify:track:a",
                "spotify:track:b",
                "spotify:track:c",
                "spotify:track:d"
            ]
        );
        assert_eq!(overlay.current.as_ref().unwrap().track.id, "a");
        assert_eq!(overlay.next_uris_for_test(), vec!["b", "c", "d"]);
    }

    #[test]
    fn queue_state_capabilities_reflect_local_control() {
        let overlay = seeded();
        let local = overlay.to_queue_state(true);
        assert!(local.can_reorder);
        assert!(local.can_undo_remove);
        assert_eq!(local.next.len(), 3);
        assert_eq!(local.current.unwrap().track.id, "a");

        let remote = overlay.to_queue_state(false);
        assert!(!remote.can_reorder);
        assert!(!remote.can_undo_remove);
    }

    #[test]
    fn track_change_advances_overlay_and_keeps_undo_state() {
        let mut overlay = seeded();
        assert!(overlay.on_track_changed("spotify:track:b", Some(track("b")), None));
        assert_eq!(overlay.current.as_ref().unwrap().track.id, "b");
        assert_eq!(overlay.previous[0].track.id, "a");
        assert_eq!(overlay.next_uris_for_test(), vec!["c", "d"]);

        // A track outside the overlay is a context change and needs a resync.
        assert!(overlay.on_track_changed("spotify:track:zzz", Some(track("zzz")), None));
        assert_eq!(overlay.current.as_ref().unwrap().track.id, "zzz");
        assert!(!overlay.dirty);
    }

    #[test]
    fn autoplay_appends_and_starts_first_track() {
        let mut overlay = QueueOverlay::new();
        overlay.seed(
            Some(QueueEntry::new("cur".into(), track("a"), PROVIDER_CONTEXT)),
            vec![],
            vec![],
            "spotify:playlist:x",
            "X",
        );
        let effect = overlay.start_autoplay(vec![track("r1"), track("r2")]);
        let play = effect.play.unwrap();
        assert_eq!(play.uris, vec!["spotify:track:r1", "spotify:track:r2"]);
        assert_eq!(overlay.current.as_ref().unwrap().track.id, "r1");
        assert_eq!(overlay.next[0].provider, PROVIDER_AUTOPLAY);
        assert_eq!(overlay.previous[0].track.id, "a");
    }

    #[test]
    fn engine_providers_update_matching_entries_only() {
        let mut overlay = seeded();
        overlay.apply_engine_providers(
            Some("context"),
            &[
                ("spotify:track:b".into(), "context".into()),
                ("spotify:track:c".into(), "queue".into()),
                ("spotify:track:other".into(), "queue".into()),
            ],
        );
        assert_eq!(overlay.next[0].provider, "context");
        assert_eq!(overlay.next[1].provider, "queue");
        assert_eq!(overlay.next[2].provider, "context");
    }

    impl QueueOverlay {
        fn next_uris_for_test(&self) -> Vec<&str> {
            self.next.iter().map(|e| e.track.id.as_str()).collect()
        }
    }
}
