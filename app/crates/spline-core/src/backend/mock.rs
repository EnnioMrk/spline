//! Mock backend with fixture data. It implements every adapter method so the app
//! and the tests run without Spotify credentials.

use std::collections::{BTreeMap, HashSet};

use crate::backend::{Backend, BackendResult, TickOutcome};
use crate::fixtures::{self, art, make_lyrics};
use crate::local_player::LocalPlayer;
use crate::models::*;
use crate::spotify::api::{parse_spotify_reference, validate_playlist_cover};

pub struct MockBackend {
    tracks: Vec<Track>,
    artists: Vec<Artist>,
    albums: Vec<Album>,
    playlist_details: BTreeMap<String, PlaylistDetails>,
    liked_tracks: Vec<Track>,
    liked_uris: HashSet<String>,
    album_uris: HashSet<String>,
    artist_uris: HashSet<String>,
    saved_playlist_uris: HashSet<String>,
    local_tracks: Vec<Track>,
    library: LibraryData,
    user: User,
    home: HomeData,
    player: PlaybackState,
    queue: QueueState,
    last_removed: Option<(QueueItem, usize)>,
    history: SearchHistory,
    devices: Vec<Device>,
    auth: AuthStatus,
    auth_events: Vec<AuthEvent>,
    login_pending: bool,
    seq: u64,
    shows: Vec<Show>,
    episodes: Vec<Episode>,
    saved_show_uris: HashSet<String>,
    saved_episode_uris: HashSet<String>,
    audiobooks: Vec<Audiobook>,
    chapters: Vec<Chapter>,
    saved_audiobook_uris: HashSet<String>,
    audio_settings: AudioSettings,
    cache_path: Option<String>,
    local_audio: LocalPlayer,
}

impl MockBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::with_signed_in(true)
    }

    /// A mock backend that starts signed out, to test the auth gate.
    #[must_use]
    pub fn signed_out() -> Self {
        Self::with_signed_in(false)
    }

    #[must_use]
    pub fn with_signed_in(signed_in: bool) -> Self {
        let fx = fixtures::create();
        let liked_uris: HashSet<String> = fx.liked_tracks.iter().map(|t| t.uri.clone()).collect();
        let album_uris: HashSet<String> = fx.albums.iter().take(4).map(|a| a.uri.clone()).collect();
        let artist_uris: HashSet<String> =
            fx.artists.iter().take(3).map(|a| a.uri.clone()).collect();
        let saved_playlist_uris: HashSet<String> =
            fx.playlists.iter().take(3).map(|p| p.uri.clone()).collect();
        let saved_show_uris: HashSet<String> = fx
            .shows
            .iter()
            .filter(|s| fx.saved_show_ids.contains(&s.id))
            .map(|s| s.uri.clone())
            .collect();
        let saved_audiobook_uris: HashSet<String> = fx
            .audiobooks
            .iter()
            .filter(|b| fx.saved_audiobook_ids.contains(&b.id))
            .map(|b| b.uri.clone())
            .collect();
        let mut playlist_details = BTreeMap::new();
        for d in fx.playlist_details {
            playlist_details.insert(d.playlist.id.clone(), d);
        }
        let library = LibraryData {
            liked: Playlist {
                id: "liked".into(),
                uri: "spotify:collection:tracks".into(),
                name: "Liked Songs".into(),
                description: None,
                owner: UserRef {
                    id: fx.user.id.clone(),
                    uri: fx.user.uri.clone(),
                    name: fx.user.name.clone(),
                    avatar: fx.user.avatar.clone(),
                },
                cover: String::new(),
                track_count: fx.liked_tracks.len() as u32,
                duration_ms: Some(fx.liked_tracks.iter().map(|t| t.duration_ms).sum()),
                is_owned: true,
                is_public: None,
                is_external: None,
                is_liked: Some(true),
                is_local_files: None,
            },
            playlists: fx
                .playlists
                .iter()
                .take(3)
                .map(|p| Playlist {
                    is_liked: Some(true),
                    ..p.clone()
                })
                .collect(),
            albums: fx
                .albums
                .iter()
                .take(4)
                .map(|a| Album {
                    is_liked: Some(true),
                    ..a.clone()
                })
                .collect(),
            artists: fx.artists.iter().take(3).cloned().collect(),
            local_files: Some(fx.local_tracks.clone()),
        };

        let first_track = fx.tracks[0].clone();
        let player = PlaybackState {
            track: Some(first_track.clone()),
            paused: true,
            loading: false,
            buffering: false,
            progress_ms: 42_000,
            duration_ms: first_track.duration_ms,
            volume: 0.72,
            muted: false,
            shuffle: false,
            repeat: "off".into(),
            context: Some(PlaybackContext {
                uri: first_track.album.uri.clone(),
                name: first_track.album.name.clone(),
                kind: "album".into(),
            }),
        };

        let queue_next: Vec<QueueItem> = fx
            .tracks
            .iter()
            .skip(1)
            .take(6)
            .enumerate()
            .map(|(i, t)| QueueItem {
                queue_id: format!("q-next-{i}-{}", t.id),
                track: t.clone(),
            })
            .collect();
        let queue = QueueState {
            current: Some(QueueItem {
                queue_id: format!("q-current-{}", first_track.id),
                track: first_track,
            }),
            previous: vec![],
            next: queue_next,
            context_name: "Glass Hours".into(),
            context_uri: fx.tracks[0].album.uri.clone(),
            loading: false,
            can_reorder: true,
            can_undo_remove: true,
        };

        Self {
            tracks: fx.tracks,
            artists: fx.artists,
            albums: fx.albums,
            playlist_details,
            liked_tracks: fx.liked_tracks,
            liked_uris,
            album_uris,
            artist_uris,
            saved_playlist_uris,
            local_tracks: fx.local_tracks,
            library,
            user: fx.user,
            home: fx.home,
            player,
            queue,
            last_removed: None,
            history: SearchHistory {
                recent_queries: vec![],
                recent_items: vec![],
            },
            devices: fixtures::devices(),
            auth: AuthStatus {
                authenticated: signed_in,
                user_name: Some("Alex Rivera".into()),
                product: Some("premium".into()),
                streaming: Some(false),
            },
            auth_events: Vec::new(),
            login_pending: false,
            seq: 0,
            shows: fx.shows,
            episodes: fx.episodes,
            saved_show_uris,
            saved_episode_uris: HashSet::new(),
            audiobooks: fx.audiobooks,
            chapters: fx.chapters,
            saved_audiobook_uris,
            audio_settings: AudioSettings::default(),
            cache_path: None,
            local_audio: LocalPlayer::new(),
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn find_track(&self, uri_or_id: &str) -> Option<Track> {
        self.tracks
            .iter()
            .chain(self.local_tracks.iter())
            .find(|t| t.uri == uri_or_id || t.id == uri_or_id)
            .cloned()
    }

    fn episode_track(episode: &Episode) -> Track {
        Track {
            id: episode.id.clone(),
            uri: episode.uri.clone(),
            name: episode.name.clone(),
            artists: vec![ArtistRef {
                id: episode.show_id.clone(),
                uri: format!("spotify:show:{}", episode.show_id),
                name: if episode.publisher.is_empty() {
                    episode.show_name.clone()
                } else {
                    episode.publisher.clone()
                },
                avatar: None,
            }],
            album: TrackAlbum {
                id: episode.show_id.clone(),
                uri: format!("spotify:show:{}", episode.show_id),
                name: episode.show_name.clone(),
                cover: episode.cover.clone(),
            },
            cover: episode.cover.clone(),
            duration_ms: episode.duration_ms,
            explicit: episode.explicit,
            is_local: false,
            is_playable: episode.is_playable,
            added_at: episode.release_date_ms,
            popularity: None,
            is_liked: episode.is_saved,
        }
    }

    fn chapter_track(chapter: &Chapter) -> Track {
        Track {
            id: chapter.id.clone(),
            uri: chapter.uri.clone(),
            name: chapter.name.clone(),
            artists: vec![ArtistRef {
                id: chapter.audiobook_id.clone(),
                uri: format!("spotify:audiobook:{}", chapter.audiobook_id),
                name: if chapter.publisher.is_empty() {
                    chapter.audiobook_name.clone()
                } else {
                    chapter.publisher.clone()
                },
                avatar: None,
            }],
            album: TrackAlbum {
                id: chapter.audiobook_id.clone(),
                uri: format!("spotify:audiobook:{}", chapter.audiobook_id),
                name: chapter.audiobook_name.clone(),
                cover: chapter.cover.clone(),
            },
            cover: chapter.cover.clone(),
            duration_ms: chapter.duration_ms,
            explicit: false,
            is_local: false,
            is_playable: chapter.is_playable,
            added_at: None,
            popularity: None,
            is_liked: None,
        }
    }

    fn find_playable(&self, uri_or_id: &str) -> Option<Track> {
        if let Some(track) = self.find_track(uri_or_id) {
            return Some(track);
        }
        if let Some(episode) = self
            .episodes
            .iter()
            .find(|e| e.uri == uri_or_id || e.id == uri_or_id)
        {
            return Some(Self::episode_track(episode));
        }
        self.chapters
            .iter()
            .find(|c| c.uri == uri_or_id || c.id == uri_or_id)
            .map(Self::chapter_track)
    }

    fn show_episode_tracks(&self, show_id: &str) -> Vec<Track> {
        self.episodes
            .iter()
            .filter(|e| e.show_id == show_id)
            .map(Self::episode_track)
            .collect()
    }

    fn audiobook_chapter_tracks(&self, book_id: &str) -> Vec<Track> {
        self.chapters
            .iter()
            .filter(|c| c.audiobook_id == book_id)
            .map(Self::chapter_track)
            .collect()
    }

    fn context_list(&self, context_uri: &str) -> Vec<Track> {
        if context_uri == "spotify:collection:tracks" {
            return self.liked_tracks.clone();
        }
        if let Some(id) = context_uri.strip_prefix("spotify:playlist:") {
            return self
                .playlist_details
                .get(id)
                .map(|d| d.track_list.clone())
                .unwrap_or_default();
        }
        if let Some(id) = context_uri.strip_prefix("spotify:album:") {
            return self
                .tracks
                .iter()
                .filter(|t| t.album.id == id)
                .cloned()
                .collect();
        }
        if let Some(id) = context_uri.strip_prefix("spotify:artist:") {
            return self
                .tracks
                .iter()
                .filter(|t| t.artists.iter().any(|a| a.id == id))
                .cloned()
                .collect();
        }
        if let Some(id) = context_uri.strip_prefix("spotify:show:") {
            return self.show_episode_tracks(id);
        }
        if let Some(id) = context_uri.strip_prefix("spotify:audiobook:") {
            return self.audiobook_chapter_tracks(id);
        }
        vec![]
    }

    fn context_name(&self, context_uri: &str) -> String {
        if context_uri == "spotify:collection:tracks" {
            return "Liked Songs".into();
        }
        if let Some(id) = context_uri.strip_prefix("spotify:playlist:") {
            if let Some(d) = self.playlist_details.get(id) {
                return d.playlist.name.clone();
            }
        }
        if let Some(id) = context_uri.strip_prefix("spotify:album:") {
            if let Some(a) = self.albums.iter().find(|a| a.id == id) {
                return a.name.clone();
            }
        }
        if let Some(id) = context_uri.strip_prefix("spotify:artist:") {
            if let Some(a) = self.artists.iter().find(|a| a.id == id) {
                return a.name.clone();
            }
        }
        if let Some(id) = context_uri.strip_prefix("spotify:show:") {
            if let Some(show) = self.shows.iter().find(|s| s.id == id) {
                return show.name.clone();
            }
        }
        if let Some(id) = context_uri.strip_prefix("spotify:audiobook:") {
            if let Some(book) = self.audiobooks.iter().find(|b| b.id == id) {
                return book.name.clone();
            }
        }
        String::new()
    }

    fn make_context(&self, context_uri: &str) -> PlaybackContext {
        PlaybackContext {
            uri: context_uri.to_string(),
            name: self.context_name(context_uri),
            kind: context_uri.split(':').nth(1).unwrap_or("album").to_string(),
        }
    }

    fn set_player_track(&mut self, track: &Track, context_uri: Option<&str>, autoplay: bool) {
        let ctx_uri =
            context_uri.map_or_else(|| track.album.uri.clone(), std::string::ToString::to_string);
        let ctx = if ctx_uri.is_empty() {
            None
        } else {
            Some(self.make_context(&ctx_uri))
        };
        let queue_id = format!("q-cur-{}", self.seq);
        self.queue.current = Some(QueueItem {
            queue_id,
            track: track.clone(),
        });
        self.player.track = Some(track.clone());
        self.player.paused = !autoplay;
        self.player.loading = false;
        self.player.buffering = false;
        self.player.progress_ms = 0;
        self.player.duration_ms = track.duration_ms;
        self.player.context = ctx;
    }

    fn advance_next(&mut self) {
        if self.player.track.is_none() {
            return;
        }
        if self.player.repeat == "track" {
            self.player.progress_ms = 0;
            self.player.paused = false;
            return;
        }
        let old = self.player.track.clone();
        if !self.queue.next.is_empty() {
            let next_item = self.queue.next.remove(0);
            if let Some(prev_track) = old {
                let qid = format!("q-prev-{}", self.next_seq());
                self.queue.previous.insert(
                    0,
                    QueueItem {
                        queue_id: qid,
                        track: prev_track,
                    },
                );
                self.queue.previous.truncate(20);
            }
            let ctx = self.queue.context_uri.clone();
            let track = next_item.track.clone();
            self.queue.current = Some(next_item);
            self.set_player_track(&track, Some(&ctx), true);
            return;
        }
        let ctx = self.queue.context_uri.clone();
        let list = self.context_list(&ctx);
        let idx = old
            .as_ref()
            .and_then(|o| list.iter().position(|t| t.uri == o.uri))
            .unwrap_or(usize::MAX);
        if idx + 1 < list.len() {
            let next_track = list[idx + 1].clone();
            if let Some(prev_track) = old {
                let qid = format!("q-prev-{}", self.next_seq());
                self.queue.previous.insert(
                    0,
                    QueueItem {
                        queue_id: qid,
                        track: prev_track,
                    },
                );
                self.queue.previous.truncate(20);
            }
            self.set_player_track(&next_track, Some(&ctx), true);
            return;
        }
        if self.player.repeat == "context" && !list.is_empty() {
            let first = list[0].clone();
            self.set_player_track(&first, Some(&ctx), true);
            return;
        }
        // End of context.
        self.player.progress_ms = self.player.duration_ms;
        self.player.paused = true;
    }

    fn advance_back(&mut self) {
        if self.player.progress_ms > 3000 {
            self.player.progress_ms = 0;
            return;
        }
        if let Some(prev_item) = self.queue.previous.first().cloned() {
            self.queue.previous.remove(0);
            if let Some(cur) = self.queue.current.take() {
                self.queue.next.insert(0, cur);
            }
            let ctx = self.queue.context_uri.clone();
            self.queue.current = Some(prev_item.clone());
            self.set_player_track(&prev_item.track, Some(&ctx), true);
            return;
        }
        self.player.progress_ms = 0;
    }

    fn rebuild_liked(&mut self) {
        let owner = UserRef {
            id: self.user.id.clone(),
            uri: self.user.uri.clone(),
            name: self.user.name.clone(),
            avatar: self.user.avatar.clone(),
        };
        self.library.liked = Playlist {
            id: "liked".into(),
            uri: "spotify:collection:tracks".into(),
            name: "Liked Songs".into(),
            description: None,
            owner,
            cover: String::new(),
            track_count: self.liked_tracks.len() as u32,
            duration_ms: Some(self.liked_tracks.iter().map(|t| t.duration_ms).sum()),
            is_owned: true,
            is_public: None,
            is_external: None,
            is_liked: Some(true),
            is_local_files: None,
        };
    }

    fn sync_playlist_summary(&mut self, id: &str) {
        let updated = match self.playlist_details.get_mut(id) {
            Some(d) => {
                d.playlist.track_count = d.track_list.len() as u32;
                d.playlist.duration_ms = Some(d.track_list.iter().map(|t| t.duration_ms).sum());
                d.playlist.clone()
            }
            None => return,
        };
        if let Some(lp) = self.library.playlists.iter_mut().find(|p| p.id == id) {
            *lp = Playlist {
                is_liked: lp.is_liked,
                ..updated
            };
        }
    }

    fn current_is_local(&self) -> bool {
        self.player
            .track
            .as_ref()
            .is_some_and(|t| t.uri.starts_with("file://"))
    }

    fn apply_local_to_player(&mut self) {
        let st = self.local_audio.status();
        if st.duration_ms > 0 {
            self.player.duration_ms = st.duration_ms;
        }
        self.player.progress_ms = if st.ended && self.player.duration_ms > 0 {
            self.player.duration_ms
        } else {
            st.progress_ms
        };
        self.player.paused = st.paused || !st.active;
    }

    fn start_local_file(&mut self, uri: &str) -> BackendResult<()> {
        let path = crate::local::path_from_file_uri(uri)
            .ok_or_else(|| format!("Invalid file URI: {uri}"))?;
        let mut track = crate::local::read_track(&path).ok_or_else(|| {
            format!(
                "Unsupported or unreadable local audio file: {}",
                path.display()
            )
        })?;
        track.uri = uri.to_string();
        self.local_audio.play(
            &path,
            track.duration_ms,
            self.player.volume,
            self.player.muted,
        )?;
        let queue_id = format!("q-local-{}", self.next_seq());
        if let Some(old) = self.queue.current.take() {
            self.queue.previous.insert(0, old);
            self.queue.previous.truncate(20);
        }
        self.queue.next.clear();
        self.queue.context_uri = "spotify:collection:local".into();
        self.queue.context_name = "Local Files".into();
        self.queue.current = Some(QueueItem {
            queue_id,
            track: track.clone(),
        });
        self.player.track = Some(track.clone());
        self.player.paused = false;
        self.player.loading = false;
        self.player.buffering = false;
        self.player.progress_ms = 0;
        self.player.duration_ms = track.duration_ms;
        self.player.context = Some(PlaybackContext {
            uri: "spotify:collection:local".into(),
            name: "Local Files".into(),
            kind: "local".into(),
        });
        Ok(())
    }

    fn playlist_or_err_mut(&mut self, id: &str) -> BackendResult<&mut PlaylistDetails> {
        self.playlist_details
            .get_mut(id)
            .ok_or_else(|| format!("Playlist not found: {id}"))
    }
}

impl Default for MockBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend for MockBackend {
    fn player_state(&self) -> PlaybackState {
        let mut player = self.player.clone();
        if self.current_is_local() {
            let st = self.local_audio.status();
            if st.duration_ms > 0 {
                player.duration_ms = st.duration_ms;
            }
            player.progress_ms = if st.ended && player.duration_ms > 0 {
                player.duration_ms
            } else {
                st.progress_ms
            };
            player.paused = st.paused || !st.active;
        }
        player
    }

    fn play(&mut self) -> BackendResult<()> {
        if self.player.track.is_none() {
            return Err("No track loaded".into());
        }
        if self.current_is_local() {
            self.local_audio.resume();
        }
        self.player.paused = false;
        Ok(())
    }

    fn pause(&mut self) -> BackendResult<()> {
        if self.current_is_local() {
            self.local_audio.pause();
        }
        self.player.paused = true;
        Ok(())
    }

    fn toggle_play(&mut self) -> BackendResult<()> {
        if self.player.paused {
            self.play()
        } else {
            self.pause()
        }
    }

    fn next(&mut self) -> BackendResult<()> {
        if self.current_is_local() {
            return Err("Local files play one track at a time".into());
        }
        self.advance_next();
        Ok(())
    }

    fn back(&mut self) -> BackendResult<()> {
        if self.current_is_local() {
            self.local_audio.seek(0)?;
            self.player.progress_ms = 0;
            return Ok(());
        }
        self.advance_back();
        Ok(())
    }

    fn seek(&mut self, ms: u64) -> BackendResult<()> {
        let clamped = ms.min(self.player.duration_ms);
        if self.current_is_local() {
            self.local_audio.seek(clamped)?;
        }
        self.player.progress_ms = clamped;
        Ok(())
    }

    fn set_volume(&mut self, volume: f64) -> BackendResult<()> {
        let v = volume.clamp(0.0, 1.0);
        self.player.volume = v;
        if v > 0.0 {
            self.player.muted = false;
        }
        self.local_audio.set_gain(v, self.player.muted);
        Ok(())
    }

    fn toggle_mute(&mut self) -> BackendResult<()> {
        self.player.muted = !self.player.muted;
        if self.current_is_local() {
            self.local_audio
                .set_gain(self.player.volume, self.player.muted);
        }
        Ok(())
    }

    fn set_shuffle(&mut self, on: bool) -> BackendResult<()> {
        self.player.shuffle = on;
        Ok(())
    }

    fn set_repeat(&mut self, mode: &str) -> BackendResult<()> {
        if !matches!(mode, "off" | "context" | "track") {
            return Err(format!("Invalid repeat mode: {mode}"));
        }
        self.player.repeat = mode.to_string();
        Ok(())
    }

    fn set_liked(&mut self, uri: &str, liked: bool) -> BackendResult<()> {
        if liked {
            self.liked_uris.insert(uri.to_string());
            if !self.liked_tracks.iter().any(|t| t.uri == uri) {
                if let Some(mut t) = self.find_track(uri) {
                    t.is_liked = Some(true);
                    self.liked_tracks.push(t);
                }
            }
        } else {
            self.liked_uris.remove(uri);
            self.liked_tracks.retain(|t| t.uri != uri);
        }
        self.rebuild_liked();
        Ok(())
    }

    fn play_uri(&mut self, uri: &str, context: Option<&str>) -> BackendResult<()> {
        let uri = uri.trim();
        if uri.starts_with("file://") {
            return self.start_local_file(uri);
        }
        self.local_audio.stop();
        let is_context = uri.starts_with("spotify:playlist:")
            || uri.starts_with("spotify:album:")
            || uri.starts_with("spotify:artist:")
            || uri.starts_with("spotify:show:")
            || uri.starts_with("spotify:audiobook:")
            || uri == "spotify:collection:tracks";
        let mut track = if is_context {
            None
        } else {
            self.find_playable(uri)
        };
        let mut ctx_uri = context
            .map(std::string::ToString::to_string)
            .unwrap_or_default();
        if is_context {
            ctx_uri = uri.to_string();
            track = self.context_list(uri).into_iter().next();
        } else if ctx_uri.is_empty() {
            if let Some(t) = &track {
                ctx_uri = t.album.uri.clone();
            }
        }
        let Some(track) = track else {
            return Err(format!("Track not found: {uri}"));
        };
        let list = self.context_list(&ctx_uri);
        let idx = list.iter().position(|t| t.uri == track.uri);
        let next_items: Vec<QueueItem> = match idx {
            Some(i) => list
                .iter()
                .skip(i + 1)
                .map(|t| {
                    self.seq += 1;
                    QueueItem {
                        queue_id: format!("q-ctx-{}-{}", self.seq, t.id),
                        track: t.clone(),
                    }
                })
                .collect(),
            None => vec![],
        };
        if let Some(old) = self.queue.current.take() {
            self.queue.previous.insert(0, old);
            self.queue.previous.truncate(20);
        }
        self.queue.next = next_items;
        self.queue.context_uri = ctx_uri.clone();
        self.queue.context_name = if ctx_uri.is_empty() {
            track.album.name.clone()
        } else {
            self.context_name(&ctx_uri)
        };
        self.set_player_track(&track, Some(&ctx_uri), true);
        Ok(())
    }

    fn progress_ms(&mut self) -> u64 {
        self.player.progress_ms
    }

    fn duration_ms(&self) -> u64 {
        self.player.duration_ms
    }

    fn is_liked(&self, uri: &str) -> bool {
        self.liked_uris.contains(uri)
    }

    fn queue_state(&self) -> QueueState {
        self.queue.clone()
    }

    fn queue_add(&mut self, track: Track, position: &str) -> BackendResult<()> {
        if !matches!(position, "next" | "end") {
            return Err(format!("Invalid queue position: {position}"));
        }
        self.seq += 1;
        let item = QueueItem {
            queue_id: format!("q-added-{}-{}", self.seq, track.id),
            track,
        };
        if position == "next" {
            self.queue.next.insert(0, item);
        } else {
            self.queue.next.push(item);
        }
        Ok(())
    }

    fn queue_remove(&mut self, queue_id: &str) -> BackendResult<()> {
        if let Some(index) = self.queue.next.iter().position(|i| i.queue_id == queue_id) {
            let item = self.queue.next.remove(index);
            self.last_removed = Some((item, index));
        }
        Ok(())
    }

    fn queue_reorder(&mut self, from: usize, to: usize) -> BackendResult<bool> {
        let len = self.queue.next.len();
        if from >= len || to >= len {
            return Ok(false);
        }
        let item = self.queue.next.remove(from);
        self.queue.next.insert(to, item);
        Ok(true)
    }

    fn queue_undo_remove(&mut self, item: UndoRemoveItem) -> BackendResult<bool> {
        let Some((removed, index)) = self.last_removed.clone() else {
            return Ok(false);
        };
        if removed.queue_id != item.queue_id {
            return Ok(false);
        }
        let pos = index.min(self.queue.next.len());
        self.queue.next.insert(pos, removed);
        self.last_removed = None;
        Ok(true)
    }

    fn library_state(&self) -> LibraryData {
        self.library.clone()
    }

    fn save_track(&mut self, track: Track) -> BackendResult<()> {
        if !self.liked_uris.contains(&track.uri) {
            self.liked_uris.insert(track.uri.clone());
            let mut t = track;
            t.is_liked = Some(true);
            self.liked_tracks.push(t);
            self.rebuild_liked();
        }
        Ok(())
    }

    fn remove_track(&mut self, track: Track) -> BackendResult<()> {
        self.liked_uris.remove(&track.uri);
        self.liked_tracks.retain(|t| t.uri != track.uri);
        self.rebuild_liked();
        Ok(())
    }

    fn save_album(&mut self, album: Album) -> BackendResult<()> {
        if !self.album_uris.contains(&album.uri) {
            self.album_uris.insert(album.uri.clone());
            let mut a = album;
            a.is_liked = Some(true);
            self.library.albums.insert(0, a);
        }
        Ok(())
    }

    fn remove_album(&mut self, album: Album) -> BackendResult<()> {
        self.album_uris.remove(&album.uri);
        self.library.albums.retain(|a| a.uri != album.uri);
        Ok(())
    }

    fn follow_artist(&mut self, artist: Artist) -> BackendResult<()> {
        if !self.artist_uris.contains(&artist.uri) {
            self.artist_uris.insert(artist.uri.clone());
            self.library.artists.insert(0, artist);
        }
        Ok(())
    }

    fn unfollow_artist(&mut self, artist: Artist) -> BackendResult<()> {
        self.artist_uris.remove(&artist.uri);
        self.library.artists.retain(|a| a.uri != artist.uri);
        Ok(())
    }

    fn is_saved(&self, uri: &str) -> bool {
        self.liked_uris.contains(uri)
            || self.album_uris.contains(uri)
            || self.artist_uris.contains(uri)
            || self.saved_playlist_uris.contains(uri)
            || self.saved_show_uris.contains(uri)
            || self.saved_audiobook_uris.contains(uri)
    }

    fn playlist_get(&self, id: &str) -> BackendResult<PlaylistDetails> {
        self.playlist_details
            .get(id)
            .cloned()
            .ok_or_else(|| format!("Playlist not found: {id}"))
    }

    fn playlist_create(
        &mut self,
        name: &str,
        description: Option<&str>,
    ) -> BackendResult<Playlist> {
        let n = self.next_seq();
        let id = format!("new-playlist-{n}");
        let playlist = Playlist {
            id: id.clone(),
            uri: format!("spotify:playlist:{id}"),
            name: name.to_string(),
            description: description.map(std::string::ToString::to_string),
            owner: UserRef {
                id: self.user.id.clone(),
                uri: self.user.uri.clone(),
                name: self.user.name.clone(),
                avatar: self.user.avatar.clone(),
            },
            cover: art(name, 220, "playlist", "♫"),
            track_count: 0,
            duration_ms: Some(0),
            is_owned: true,
            is_public: Some(false),
            is_external: Some(false),
            is_liked: Some(true),
            is_local_files: None,
        };
        let details = PlaylistDetails {
            playlist: playlist.clone(),
            track_list: vec![],
            editable: true,
        };
        self.playlist_details.insert(id.clone(), details);
        self.library.playlists.insert(0, playlist.clone());
        self.saved_playlist_uris.insert(playlist.uri.clone());
        Ok(playlist)
    }

    fn playlist_update_details(&mut self, id: &str, patch: PlaylistPatch) -> BackendResult<()> {
        {
            let d = self.playlist_or_err_mut(id)?;
            if let Some(name) = patch.name {
                d.playlist.name = name;
            }
            if let Some(desc) = patch.description {
                d.playlist.description = Some(desc);
            }
        }
        self.sync_playlist_summary(id);
        Ok(())
    }

    fn playlist_add_tracks(&mut self, id: &str, tracks: Vec<Track>) -> BackendResult<()> {
        {
            let d = self.playlist_or_err_mut(id)?;
            d.track_list.extend(tracks);
        }
        self.sync_playlist_summary(id);
        Ok(())
    }

    fn playlist_remove_tracks(&mut self, id: &str, indices: Vec<usize>) -> BackendResult<()> {
        let remove: HashSet<usize> = indices.into_iter().collect();
        {
            let d = self.playlist_or_err_mut(id)?;
            let mut i = 0usize;
            d.track_list.retain(|_| {
                let keep = !remove.contains(&i);
                i += 1;
                keep
            });
        }
        self.sync_playlist_summary(id);
        Ok(())
    }

    fn playlist_reorder(&mut self, id: &str, from: usize, to: usize) -> BackendResult<()> {
        {
            let d = self.playlist_or_err_mut(id)?;
            let len = d.track_list.len();
            if from < len && to < len {
                let t = d.track_list.remove(from);
                d.track_list.insert(to, t);
            }
        }
        self.sync_playlist_summary(id);
        Ok(())
    }

    fn playlist_save(&mut self, id: &str) -> BackendResult<()> {
        let playlist = self
            .playlist_details
            .get(id)
            .map(|d| d.playlist.clone())
            .ok_or_else(|| format!("Playlist not found: {id}"))?;
        if self.saved_playlist_uris.insert(playlist.uri.clone()) {
            let mut p = playlist;
            p.is_liked = Some(true);
            self.library.playlists.insert(0, p);
        }
        Ok(())
    }

    fn playlist_unsave(&mut self, id: &str) -> BackendResult<()> {
        if let Some(d) = self.playlist_details.get(id) {
            self.saved_playlist_uris.remove(&d.playlist.uri);
        }
        self.library.playlists.retain(|p| p.id != id);
        Ok(())
    }

    fn playlist_set_cover(&mut self, id: &str, image: &[u8]) -> BackendResult<()> {
        let encoded = validate_playlist_cover(image).map_err(|err| err.to_string())?;
        let cover = format!("data:image/jpeg;base64,{encoded}");
        {
            let d = self.playlist_or_err_mut(id)?;
            d.playlist.cover = cover;
        }
        self.sync_playlist_summary(id);
        Ok(())
    }

    fn playlist_set_visibility(&mut self, id: &str, public: bool) -> BackendResult<()> {
        {
            let d = self.playlist_or_err_mut(id)?;
            d.playlist.is_public = Some(public);
        }
        self.sync_playlist_summary(id);
        Ok(())
    }

    fn playlist_delete(&mut self, id: &str) -> BackendResult<()> {
        let owned = self
            .playlist_details
            .get(id)
            .is_some_and(|d| d.playlist.is_owned);
        if let Some(d) = self.playlist_details.get(id) {
            self.saved_playlist_uris.remove(&d.playlist.uri);
        }
        self.library.playlists.retain(|p| p.id != id);
        if owned {
            self.playlist_details.remove(id);
        }
        Ok(())
    }

    fn playlist_import(&mut self, id: &str, reference: &str) -> BackendResult<usize> {
        let parsed = parse_spotify_reference(reference)
            .ok_or_else(|| format!("Not a Spotify playlist, album, or track link: {reference}"))?;
        let tracks: Vec<Track> = match parsed.kind.as_str() {
            "playlist" => self
                .playlist_details
                .get(&parsed.id)
                .map(|d| d.track_list.clone())
                .ok_or_else(|| format!("Playlist not found: {}", parsed.id))?,
            "album" => {
                let album = self
                    .albums
                    .iter()
                    .find(|a| a.id == parsed.id)
                    .ok_or_else(|| format!("Album not found: {}", parsed.id))?;
                let _ = album;
                self.tracks
                    .iter()
                    .filter(|t| t.album.id == parsed.id)
                    .cloned()
                    .collect()
            }
            "track" => self.find_playable(&parsed.id).into_iter().collect(),
            other => return Err(format!("Unsupported import reference type: {other}")),
        };
        let count = tracks.len();
        {
            let d = self.playlist_or_err_mut(id)?;
            d.track_list.extend(tracks);
        }
        self.sync_playlist_summary(id);
        Ok(count)
    }

    fn local_scan(&self, folder: &str) -> BackendResult<Vec<Track>> {
        crate::local::scan_folder(std::path::Path::new(folder))
    }

    fn liked_details(&self) -> BackendResult<PlaylistDetails> {
        Ok(PlaylistDetails {
            playlist: self.library.liked.clone(),
            track_list: self.liked_tracks.clone(),
            editable: true,
        })
    }

    fn local_tracks(&self) -> BackendResult<Vec<Track>> {
        Ok(self.local_tracks.clone())
    }

    fn get_album(&self, id: &str) -> BackendResult<AlbumDetails> {
        let key = id.strip_prefix("spotify:album:").unwrap_or(id);
        let album = self
            .albums
            .iter()
            .find(|a| a.id == key)
            .cloned()
            .ok_or_else(|| format!("Album not found: {id}"))?;
        let track_list: Vec<Track> = self
            .tracks
            .iter()
            .filter(|t| t.album.id == key)
            .cloned()
            .collect();
        Ok(AlbumDetails {
            album,
            track_list,
            discs: None,
        })
    }

    fn get_artist(&self, id: &str) -> BackendResult<ArtistDetails> {
        let key = id.strip_prefix("spotify:artist:").unwrap_or(id);
        let artist = self
            .artists
            .iter()
            .find(|a| a.id == key)
            .cloned()
            .ok_or_else(|| format!("Artist not found: {id}"))?;
        let popular_tracks: Vec<Track> = self
            .tracks
            .iter()
            .filter(|t| t.artists.iter().any(|a| a.id == key))
            .take(8)
            .cloned()
            .collect();
        let own_albums: Vec<Album> = self
            .albums
            .iter()
            .filter(|a| a.artists.iter().any(|ar| ar.id == key))
            .cloned()
            .collect();
        let albums: Vec<Album> = own_albums
            .iter()
            .filter(|a| a.album_type == "album")
            .cloned()
            .collect();
        let singles: Vec<Album> = own_albums
            .iter()
            .filter(|a| a.album_type != "album")
            .cloned()
            .collect();
        Ok(ArtistDetails {
            artist,
            popular_tracks,
            latest_release: own_albums.first().cloned(),
            albums,
            singles,
        })
    }

    fn get_track(&self, id: &str) -> BackendResult<Option<Track>> {
        let key = id.strip_prefix("spotify:track:").unwrap_or(id);
        Ok(self.find_track(id).or_else(|| self.find_track(key)))
    }

    fn show_details(&self, id: &str) -> BackendResult<ShowDetails> {
        let key = id.strip_prefix("spotify:show:").unwrap_or(id);
        let show = self
            .shows
            .iter()
            .find(|s| s.id == key)
            .cloned()
            .ok_or_else(|| format!("Show not found: {id}"))?;
        let episodes: Vec<Episode> = self
            .episodes
            .iter()
            .filter(|e| e.show_id == key)
            .cloned()
            .map(|e| Episode {
                is_saved: Some(self.saved_episode_uris.contains(&e.uri)),
                ..e
            })
            .collect();
        let total = episodes.len() as u32;
        let saved = self.saved_show_uris.contains(&show.uri);
        Ok(ShowDetails {
            show: Show {
                is_saved: Some(saved),
                total_episodes: total,
                ..show
            },
            episodes,
            total_episodes: total,
            offset: 0,
            limit: total,
            next_offset: None,
            saved: Some(saved),
        })
    }

    fn show_episodes(&self, id: &str, offset: u32, limit: u32) -> BackendResult<ShowEpisodes> {
        let key = id.strip_prefix("spotify:show:").unwrap_or(id);
        if !self.shows.iter().any(|s| s.id == key) {
            return Err(format!("Show not found: {id}"));
        }
        let limit = limit.clamp(1, 50);
        let all: Vec<Episode> = self
            .episodes
            .iter()
            .filter(|e| e.show_id == key)
            .cloned()
            .collect();
        let total = all.len() as u32;
        let start = (offset as usize).min(all.len());
        let items: Vec<Episode> = all
            .into_iter()
            .skip(start)
            .take(limit as usize)
            .map(|e| Episode {
                is_saved: Some(self.saved_episode_uris.contains(&e.uri)),
                ..e
            })
            .collect();
        let next_offset = if start + items.len() < total as usize {
            Some((start + items.len()) as u32)
        } else {
            None
        };
        Ok(ShowEpisodes {
            show_id: key.to_string(),
            items,
            total,
            offset,
            limit,
            next_offset,
        })
    }

    fn episode(&self, id: &str) -> BackendResult<EpisodeDetails> {
        let key = id.strip_prefix("spotify:episode:").unwrap_or(id);
        let episode = self
            .episodes
            .iter()
            .find(|e| e.id == key || e.uri == id)
            .cloned()
            .ok_or_else(|| format!("Episode not found: {id}"))?;
        let show = self.shows.iter().find(|s| s.id == episode.show_id).cloned();
        let episode = Episode {
            is_saved: Some(self.saved_episode_uris.contains(&episode.uri)),
            ..episode
        };
        Ok(EpisodeDetails { episode, show })
    }

    fn saved_shows(&self) -> BackendResult<Vec<Show>> {
        Ok(self
            .shows
            .iter()
            .filter(|s| self.saved_show_uris.contains(&s.uri))
            .cloned()
            .map(|s| Show {
                is_saved: Some(true),
                ..s
            })
            .collect())
    }

    fn save_show(&mut self, show: Show) -> BackendResult<()> {
        let key = show.id.strip_prefix("spotify:show:").unwrap_or(&show.id);
        if !self.shows.iter().any(|s| s.id == key) {
            return Err(format!("Show not found: {}", show.id));
        }
        self.saved_show_uris.insert(format!("spotify:show:{key}"));
        Ok(())
    }

    fn remove_show(&mut self, show: Show) -> BackendResult<()> {
        let key = show.id.strip_prefix("spotify:show:").unwrap_or(&show.id);
        self.saved_show_uris.remove(&format!("spotify:show:{key}"));
        self.saved_show_uris.remove(&show.uri);
        Ok(())
    }

    fn save_episode(&mut self, episode: Episode) -> BackendResult<()> {
        let key = episode
            .id
            .strip_prefix("spotify:episode:")
            .unwrap_or(&episode.id);
        if !self
            .episodes
            .iter()
            .any(|e| e.id == key || e.uri == episode.uri)
        {
            return Err(format!("Episode not found: {}", episode.id));
        }
        self.saved_episode_uris
            .insert(format!("spotify:episode:{key}"));
        Ok(())
    }

    fn remove_episode(&mut self, episode: Episode) -> BackendResult<()> {
        let key = episode
            .id
            .strip_prefix("spotify:episode:")
            .unwrap_or(&episode.id);
        self.saved_episode_uris.remove(&episode.uri);
        self.saved_episode_uris
            .remove(&format!("spotify:episode:{key}"));
        Ok(())
    }

    fn is_episode_saved(&self, uri: &str) -> bool {
        self.saved_episode_uris.contains(uri)
    }

    fn audiobook(&self, id: &str) -> BackendResult<Audiobook> {
        let key = id.strip_prefix("spotify:audiobook:").unwrap_or(id);
        self.audiobooks
            .iter()
            .find(|b| b.id == key)
            .cloned()
            .map(|b| Audiobook {
                is_saved: Some(self.saved_audiobook_uris.contains(&b.uri)),
                ..b
            })
            .ok_or_else(|| format!("Audiobook not found: {id}"))
    }

    fn audiobook_details(&self, id: &str) -> BackendResult<AudiobookDetails> {
        let key = id.strip_prefix("spotify:audiobook:").unwrap_or(id);
        let book = self
            .audiobooks
            .iter()
            .find(|b| b.id == key)
            .cloned()
            .ok_or_else(|| format!("Audiobook not found: {id}"))?;
        let chapters: Vec<Chapter> = self
            .chapters
            .iter()
            .filter(|c| c.audiobook_id == key)
            .cloned()
            .collect();
        let total = chapters.len() as u32;
        let saved = self.saved_audiobook_uris.contains(&book.uri);
        Ok(AudiobookDetails {
            audiobook: Audiobook {
                is_saved: Some(saved),
                total_chapters: total,
                ..book
            },
            chapters,
            total_chapters: total,
            offset: 0,
            limit: total,
            next_offset: None,
            saved: Some(saved),
        })
    }

    fn audiobook_chapters(&self, id: &str, offset: u32, limit: u32) -> BackendResult<ChapterPage> {
        let key = id.strip_prefix("spotify:audiobook:").unwrap_or(id);
        if !self.audiobooks.iter().any(|b| b.id == key) {
            return Err(format!("Audiobook not found: {id}"));
        }
        let limit = limit.clamp(1, 50);
        let all: Vec<Chapter> = self
            .chapters
            .iter()
            .filter(|c| c.audiobook_id == key)
            .cloned()
            .collect();
        let total = all.len() as u32;
        let start = (offset as usize).min(all.len());
        let items: Vec<Chapter> = all.into_iter().skip(start).take(limit as usize).collect();
        let next_offset = if start + items.len() < total as usize {
            Some((start + items.len()) as u32)
        } else {
            None
        };
        Ok(ChapterPage {
            audiobook_id: key.to_string(),
            items,
            total,
            offset,
            limit,
            next_offset,
        })
    }

    fn saved_audiobooks(&self) -> BackendResult<Vec<Audiobook>> {
        Ok(self
            .audiobooks
            .iter()
            .filter(|b| self.saved_audiobook_uris.contains(&b.uri))
            .cloned()
            .map(|b| Audiobook {
                is_saved: Some(true),
                ..b
            })
            .collect())
    }

    fn save_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        let key = audiobook
            .id
            .strip_prefix("spotify:audiobook:")
            .unwrap_or(&audiobook.id);
        if !self.audiobooks.iter().any(|b| b.id == key) {
            return Err(format!("Audiobook not found: {}", audiobook.id));
        }
        self.saved_audiobook_uris
            .insert(format!("spotify:audiobook:{key}"));
        Ok(())
    }

    fn remove_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        let key = audiobook
            .id
            .strip_prefix("spotify:audiobook:")
            .unwrap_or(&audiobook.id);
        self.saved_audiobook_uris
            .remove(&format!("spotify:audiobook:{key}"));
        self.saved_audiobook_uris.remove(&audiobook.uri);
        Ok(())
    }

    fn home(&self) -> BackendResult<HomeData> {
        Ok(self.home.clone())
    }

    fn start_blend(&mut self, source_id: &str) -> BackendResult<BlendSourceResult> {
        Ok(BlendSourceResult {
            started: true,
            message: Some(format!("Blend started for source {source_id}")),
        })
    }

    fn search_page(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        let all = self.search(query, filter)?;
        let start = offset as usize;
        let items = all
            .items
            .into_iter()
            .skip(start)
            .take(limit as usize)
            .collect();
        Ok(SearchResultSet {
            items,
            partial_warning: None,
            source: all.source,
        })
    }

    fn search(&self, query: &str, filter: &str) -> BackendResult<SearchResultSet> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return Ok(SearchResultSet {
                items: vec![],
                partial_warning: None,
                source: Some("spline-mock".into()),
            });
        }
        let want = |kind: &str| filter == "all" || filter == kind;
        let mut items: Vec<SearchItem> = Vec::new();

        if want("songs") || filter == "tracks" {
            for t in self.tracks.iter().chain(self.local_tracks.iter()) {
                let hay = format!(
                    "{} {} {}",
                    t.name,
                    t.artists
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                    t.album.name
                )
                .to_lowercase();
                if hay.contains(&q) {
                    items.push(SearchItem {
                        id: t.id.clone(),
                        uri: t.uri.clone(),
                        kind: "track".into(),
                        title: t.name.clone(),
                        subtitle: format!(
                            "{} · {}",
                            t.artists.first().map_or("Unknown", |a| a.name.as_str()),
                            t.album.name
                        ),
                        cover: t.cover.clone(),
                        round: false,
                        duration_ms: Some(t.duration_ms),
                        explicit: Some(t.explicit),
                        meta: None,
                        track: Some(t.clone()),
                    });
                }
            }
        }
        if want("artists") {
            for a in &self.artists {
                if a.name.to_lowercase().contains(&q) {
                    items.push(SearchItem {
                        id: a.id.clone(),
                        uri: a.uri.clone(),
                        kind: "artist".into(),
                        title: a.name.clone(),
                        subtitle: "Artist".into(),
                        cover: a.avatar.clone(),
                        round: true,
                        duration_ms: None,
                        explicit: None,
                        meta: None,
                        track: None,
                    });
                }
            }
        }
        if want("albums") {
            for a in &self.albums {
                if a.name.to_lowercase().contains(&q) {
                    items.push(SearchItem {
                        id: a.id.clone(),
                        uri: a.uri.clone(),
                        kind: "album".into(),
                        title: a.name.clone(),
                        subtitle: format!(
                            "{} · {}",
                            a.artists.first().map_or("Unknown", |x| x.name.as_str()),
                            a.year
                        ),
                        cover: a.cover.clone(),
                        round: false,
                        duration_ms: None,
                        explicit: None,
                        meta: Some(a.album_type.clone()),
                        track: None,
                    });
                }
            }
        }
        if want("playlists") {
            for d in self.playlist_details.values() {
                let p = &d.playlist;
                if p.name.to_lowercase().contains(&q) {
                    items.push(SearchItem {
                        id: p.id.clone(),
                        uri: p.uri.clone(),
                        kind: "playlist".into(),
                        title: p.name.clone(),
                        subtitle: "Playlist".into(),
                        cover: p.cover.clone(),
                        round: false,
                        duration_ms: None,
                        explicit: None,
                        meta: Some(format!("{} tracks", p.track_count)),
                        track: None,
                    });
                }
            }
        }
        if want("shows") || filter == "show" || filter == "podcasts" {
            for show in &self.shows {
                let hay = format!("{} {}", show.name, show.publisher).to_lowercase();
                if hay.contains(&q) {
                    items.push(SearchItem {
                        id: show.id.clone(),
                        uri: show.uri.clone(),
                        kind: "show".into(),
                        title: show.name.clone(),
                        subtitle: format!("Podcast · {}", show.publisher),
                        cover: show.cover.clone(),
                        round: false,
                        duration_ms: None,
                        explicit: Some(show.explicit),
                        meta: Some(format!("{} episodes", show.total_episodes)),
                        track: None,
                    });
                }
            }
        }
        if want("episodes") || filter == "episode" {
            for episode in &self.episodes {
                let hay = format!("{} {}", episode.name, episode.show_name).to_lowercase();
                if hay.contains(&q) {
                    items.push(SearchItem {
                        id: episode.id.clone(),
                        uri: episode.uri.clone(),
                        kind: "episode".into(),
                        title: episode.name.clone(),
                        subtitle: format!("Episode · {}", episode.show_name),
                        cover: episode.cover.clone(),
                        round: false,
                        duration_ms: Some(episode.duration_ms),
                        explicit: Some(episode.explicit),
                        meta: episode.release_date.clone(),
                        track: None,
                    });
                }
            }
        }
        if want("audiobooks") || filter == "audiobook" {
            for book in &self.audiobooks {
                let hay = format!("{} {}", book.name, book.authors.join(" ")).to_lowercase();
                if hay.contains(&q) {
                    items.push(SearchItem {
                        id: book.id.clone(),
                        uri: book.uri.clone(),
                        kind: "audiobook".into(),
                        title: book.name.clone(),
                        subtitle: format!("Audiobook · {}", book.authors.join(", ")),
                        cover: book.cover.clone(),
                        round: false,
                        duration_ms: None,
                        explicit: Some(book.explicit),
                        meta: Some(format!("{} chapters", book.total_chapters)),
                        track: None,
                    });
                }
            }
        }
        if (filter == "all" || filter == "users") && self.user.name.to_lowercase().contains(&q) {
            items.push(SearchItem {
                id: self.user.id.clone(),
                uri: self.user.uri.clone(),
                kind: "user".into(),
                title: self.user.name.clone(),
                subtitle: "User".into(),
                cover: self.user.avatar.clone(),
                round: true,
                duration_ms: None,
                explicit: None,
                meta: None,
                track: None,
            });
        }
        Ok(SearchResultSet {
            items,
            partial_warning: None,
            source: Some("spline-mock".into()),
        })
    }

    fn search_history(&self) -> SearchHistory {
        self.history.clone()
    }

    fn add_search_history(&mut self, query: &str, item: Option<SearchItem>) {
        let q = query.trim();
        if !q.is_empty() {
            self.history.recent_queries.retain(|x| x != q);
            self.history.recent_queries.insert(0, q.to_string());
            self.history.recent_queries.truncate(20);
        }
        if let Some(it) = item {
            self.history.recent_items.retain(|x| x.uri != it.uri);
            self.history.recent_items.insert(0, it);
            self.history.recent_items.truncate(20);
        }
    }

    fn clear_search_history(&mut self) {
        self.history = SearchHistory {
            recent_queries: vec![],
            recent_items: vec![],
        };
    }

    fn lyrics(&self, track: &Track, provider: Option<&str>) -> BackendResult<Lyrics> {
        if let Some(p) = provider {
            if !matches!(p, "spline-mock" | "lrclib") {
                return Ok(Lyrics {
                    kind: "error".into(),
                    lines: vec![],
                    provider: Some(p.to_string()),
                    message: Some(format!("Unknown lyrics provider: {p}")),
                    available_providers: Some(self.lyrics_providers()),
                });
            }
        }
        Ok(make_lyrics(track))
    }

    fn lyrics_providers(&self) -> Vec<LyricsProviderOption> {
        self.home.source_choices.clone()
    }

    fn report_lyrics(&mut self, payload: LyricsReport) -> BackendResult<()> {
        if payload.description.trim().is_empty() {
            return Err("Lyrics report needs a description".into());
        }
        Ok(())
    }

    fn profile(&self) -> BackendResult<User> {
        Ok(self.user.clone())
    }

    fn devices(&self) -> BackendResult<Vec<Device>> {
        Ok(self.devices.clone())
    }

    fn transfer_playback(&mut self, device_id: &str, play: bool) -> BackendResult<()> {
        if !self.devices.iter().any(|d| d.id == device_id) {
            return Err(format!("Device not found: {device_id}"));
        }
        for device in &mut self.devices {
            device.active = device.id == device_id;
        }
        if let Some(active) = self.devices.iter().find(|d| d.active) {
            self.player.volume = f64::from(active.volume_percent.unwrap_or(72)) / 100.0;
        }
        if play {
            self.player.paused = false;
        }
        Ok(())
    }

    fn recently_played(&self) -> BackendResult<Vec<Track>> {
        let mut seen = HashSet::new();
        Ok(self
            .tracks
            .iter()
            .rev()
            .filter(|t| seen.insert(t.uri.clone()))
            .take(8)
            .cloned()
            .collect())
    }

    fn auth_status(&self) -> AuthStatus {
        self.auth.clone()
    }

    fn auth_events(&self) -> Vec<AuthEvent> {
        self.auth_events.clone()
    }

    fn login(&mut self) -> BackendResult<()> {
        self.auth.authenticated = true;
        self.login_pending = false;
        self.auth_events.push(AuthEvent {
            kind: "login".into(),
            message: "Signed in as Alex Rivera (mock)".into(),
        });
        Ok(())
    }

    fn login_start(&mut self) -> BackendResult<()> {
        self.login_pending = true;
        Ok(())
    }

    fn login_poll(&mut self) -> LoginPoll {
        if self.login_pending {
            self.login_pending = false;
            match self.login() {
                Ok(()) => LoginPoll::Succeeded,
                Err(err) => LoginPoll::Failed(err),
            }
        } else {
            LoginPoll::Idle
        }
    }

    fn login_cancel(&mut self) -> BackendResult<()> {
        self.login_pending = false;
        Ok(())
    }

    fn logout(&mut self) -> BackendResult<()> {
        self.auth.authenticated = false;
        self.login_pending = false;
        self.auth_events.push(AuthEvent {
            kind: "logout".into(),
            message: "Signed out (mock)".into(),
        });
        Ok(())
    }

    fn get_audio_settings(&self) -> AudioSettings {
        self.audio_settings.clone()
    }

    fn set_audio_settings(&mut self, settings: AudioSettings) -> BackendResult<()> {
        self.audio_settings = settings.validated();
        Ok(())
    }

    fn get_cache_path(&self) -> Option<String> {
        self.cache_path.clone()
    }

    fn set_cache_path(&mut self, path: Option<&str>) -> BackendResult<()> {
        self.cache_path = match path {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err("Cache path cannot be empty".into());
                }
                Some(trimmed.to_string())
            }
            None => None,
        };
        Ok(())
    }

    fn platform_info(&self) -> PlatformInfo {
        let mut capabilities = std::collections::BTreeMap::new();
        capabilities.insert("native".into(), true);
        capabilities.insert("spotify".into(), false);
        capabilities.insert("playlists".into(), true);
        capabilities.insert("lyrics".into(), true);
        capabilities.insert("search".into(), true);
        capabilities.insert("secureStorage".into(), true);
        PlatformInfo {
            name: "Spline".into(),
            spotify_version: "0.0.0".into(),
            spicetify_version: "0.0.0".into(),
            capabilities,
            native: true,
        }
    }

    fn tick(&mut self, elapsed_ms: u64) -> TickOutcome {
        if self.current_is_local() {
            let before = self.player.clone();
            let ended = self.local_audio.status().ended;
            self.apply_local_to_player();
            if ended {
                self.local_audio.stop();
                self.player.paused = true;
            }
            let changed = before.paused != self.player.paused
                || before.progress_ms != self.player.progress_ms;
            return TickOutcome {
                progress: Some((self.player.progress_ms, self.player.duration_ms)),
                player_changed: changed,
                queue_changed: false,
            };
        }
        if self.player.paused || self.player.track.is_none() {
            return TickOutcome::default();
        }
        let dur = self.player.duration_ms;
        let p = (self.player.progress_ms + elapsed_ms).min(dur);
        self.player.progress_ms = p;
        if p >= dur {
            self.advance_next();
            return TickOutcome {
                progress: Some((self.player.progress_ms, self.player.duration_ms)),
                player_changed: true,
                queue_changed: true,
            };
        }
        TickOutcome {
            progress: Some((p, dur)),
            player_changed: false,
            queue_changed: false,
        }
    }
}
