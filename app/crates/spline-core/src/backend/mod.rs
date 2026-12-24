//! Backend abstraction used directly by the app (same-process Rust, no IPC).
//! `MockBackend` serves fixtures when the `mock` feature is on (default).
//! `RealBackend` is a stub that returns clear "not configured" errors.

use crate::models::*;

pub mod mock;
pub mod real;

pub type BackendResult<T> = Result<T, String>;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TickOutcome {
    pub progress: Option<(u64, u64)>,
    pub player_changed: bool,
    pub queue_changed: bool,
}

pub trait Backend: Send {
    // player
    fn player_state(&self) -> PlaybackState;
    fn play(&mut self) -> BackendResult<()>;
    fn pause(&mut self) -> BackendResult<()>;
    fn toggle_play(&mut self) -> BackendResult<()>;
    fn next(&mut self) -> BackendResult<()>;
    fn back(&mut self) -> BackendResult<()>;
    fn seek(&mut self, ms: u64) -> BackendResult<()>;
    fn set_volume(&mut self, volume: f64) -> BackendResult<()>;
    fn toggle_mute(&mut self) -> BackendResult<()>;
    fn set_shuffle(&mut self, on: bool) -> BackendResult<()>;
    fn set_repeat(&mut self, mode: &str) -> BackendResult<()>;
    fn set_liked(&mut self, uri: &str, liked: bool) -> BackendResult<()>;
    fn play_uri(&mut self, uri: &str, context: Option<&str>) -> BackendResult<()>;
    fn progress_ms(&mut self) -> u64;
    fn duration_ms(&self) -> u64;
    fn is_liked(&self, uri: &str) -> bool;

    // queue
    fn queue_state(&self) -> QueueState;
    fn queue_add(&mut self, track: Track, position: &str) -> BackendResult<()>;
    /// True when `queue_add(..., "next")` inserts at the front of the queue.
    /// The Spotify Web API can only append, so its live backend returns false.
    fn queue_prepend_supported(&self) -> bool {
        true
    }
    fn queue_remove(&mut self, queue_id: &str) -> BackendResult<()>;
    fn queue_reorder(&mut self, from: usize, to: usize) -> BackendResult<bool>;
    fn queue_undo_remove(&mut self, item: UndoRemoveItem) -> BackendResult<bool>;

    // library
    fn library_state(&self) -> LibraryData;
    /// Library data with an explicit error so the UI can show failures
    /// instead of an empty library. Defaults to the infallible snapshot.
    fn library_result(&self) -> BackendResult<LibraryData> {
        Ok(self.library_state())
    }
    fn save_track(&mut self, track: Track) -> BackendResult<()>;
    fn remove_track(&mut self, track: Track) -> BackendResult<()>;
    fn save_album(&mut self, album: Album) -> BackendResult<()>;
    fn remove_album(&mut self, album: Album) -> BackendResult<()>;
    fn follow_artist(&mut self, artist: Artist) -> BackendResult<()>;
    fn unfollow_artist(&mut self, artist: Artist) -> BackendResult<()>;
    fn is_saved(&self, uri: &str) -> bool;

    // playlists
    fn playlist_get(&self, id: &str) -> BackendResult<PlaylistDetails>;
    fn playlist_create(&mut self, name: &str, description: Option<&str>)
        -> BackendResult<Playlist>;
    fn playlist_update_details(&mut self, id: &str, patch: PlaylistPatch) -> BackendResult<()>;
    fn playlist_add_tracks(&mut self, id: &str, tracks: Vec<Track>) -> BackendResult<()>;
    fn playlist_remove_tracks(&mut self, id: &str, indices: Vec<usize>) -> BackendResult<()>;
    fn playlist_reorder(&mut self, id: &str, from: usize, to: usize) -> BackendResult<()>;
    fn playlist_save(&mut self, id: &str) -> BackendResult<()>;
    fn playlist_unsave(&mut self, id: &str) -> BackendResult<()>;
    fn liked_details(&self) -> BackendResult<PlaylistDetails>;
    fn local_tracks(&self) -> BackendResult<Vec<Track>>;

    // catalog
    fn get_album(&self, id: &str) -> BackendResult<AlbumDetails>;
    fn get_artist(&self, id: &str) -> BackendResult<ArtistDetails>;
    fn get_track(&self, id: &str) -> BackendResult<Option<Track>>;

    // podcasts, shows, and episodes
    fn search_shows(&self, query: &str, offset: u32, limit: u32) -> BackendResult<SearchResultSet> {
        self.search_page(query, "shows", offset, limit)
    }
    fn search_episodes(
        &self,
        query: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        self.search_page(query, "episodes", offset, limit)
    }
    fn show_details(&self, id: &str) -> BackendResult<ShowDetails> {
        let _ = id;
        Err("podcasts are not supported by this backend".into())
    }
    fn show_episodes(&self, id: &str, offset: u32, limit: u32) -> BackendResult<ShowEpisodes> {
        let _ = (id, offset, limit);
        Err("podcasts are not supported by this backend".into())
    }
    fn episode(&self, id: &str) -> BackendResult<EpisodeDetails> {
        let _ = id;
        Err("podcasts are not supported by this backend".into())
    }
    fn saved_shows(&self) -> BackendResult<Vec<Show>> {
        Err("podcasts are not supported by this backend".into())
    }
    fn save_show(&mut self, show: Show) -> BackendResult<()> {
        let _ = show;
        Err("podcasts are not supported by this backend".into())
    }
    fn remove_show(&mut self, show: Show) -> BackendResult<()> {
        let _ = show;
        Err("podcasts are not supported by this backend".into())
    }
    fn save_episode(&mut self, episode: Episode) -> BackendResult<()> {
        let _ = episode;
        Err("episode saving is not supported by this backend".into())
    }
    fn remove_episode(&mut self, episode: Episode) -> BackendResult<()> {
        let _ = episode;
        Err("episode saving is not supported by this backend".into())
    }
    fn is_episode_saved(&self, uri: &str) -> bool {
        let _ = uri;
        false
    }

    // audiobooks and chapters
    fn search_audiobooks(
        &self,
        query: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        self.search_page(query, "audiobooks", offset, limit)
    }
    fn audiobook(&self, id: &str) -> BackendResult<Audiobook> {
        let _ = id;
        Err("audiobooks are not supported by this backend".into())
    }
    fn audiobook_details(&self, id: &str) -> BackendResult<AudiobookDetails> {
        let _ = id;
        Err("audiobooks are not supported by this backend".into())
    }
    fn audiobook_chapters(&self, id: &str, offset: u32, limit: u32) -> BackendResult<ChapterPage> {
        let _ = (id, offset, limit);
        Err("audiobooks are not supported by this backend".into())
    }
    fn saved_audiobooks(&self) -> BackendResult<Vec<Audiobook>> {
        Err("audiobooks are not supported by this backend".into())
    }
    fn save_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        let _ = audiobook;
        Err("audiobooks are not supported by this backend".into())
    }
    fn remove_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        let _ = audiobook;
        Err("audiobooks are not supported by this backend".into())
    }

    // playlist management additions
    fn playlist_set_cover(&mut self, id: &str, image: &[u8]) -> BackendResult<()> {
        let _ = (id, image);
        Err("playlist cover upload is not supported by this backend".into())
    }
    fn playlist_set_visibility(&mut self, id: &str, public: bool) -> BackendResult<()> {
        let _ = (id, public);
        Err("playlist visibility is not supported by this backend".into())
    }
    fn playlist_delete(&mut self, id: &str) -> BackendResult<()> {
        let _ = id;
        Err("playlist delete is not supported by this backend".into())
    }
    /// Import tracks from a pasted Spotify playlist/album/track link or URI.
    /// Returns the number of tracks added.
    fn playlist_import(&mut self, id: &str, reference: &str) -> BackendResult<usize> {
        let _ = (id, reference);
        Err("playlist import is not supported by this backend".into())
    }

    // local disk files
    /// Scan a local folder for playable audio files.
    fn local_scan(&self, folder: &str) -> BackendResult<Vec<Track>> {
        let _ = folder;
        Err("local folder scan is not supported by this backend".into())
    }

    // integrated audio engine settings and cache
    fn get_audio_settings(&self) -> AudioSettings {
        AudioSettings::default()
    }
    fn set_audio_settings(&mut self, settings: AudioSettings) -> BackendResult<()> {
        let _ = settings;
        Err("audio settings are not supported by this backend".into())
    }
    fn get_cache_path(&self) -> Option<String> {
        None
    }
    fn set_cache_path(&mut self, path: Option<&str>) -> BackendResult<()> {
        let _ = path;
        Err("audio cache path is not supported by this backend".into())
    }

    // home
    fn home(&self) -> BackendResult<HomeData>;
    fn start_blend(&mut self, source_id: &str) -> BackendResult<BlendSourceResult>;

    // search
    fn search(&self, query: &str, filter: &str) -> BackendResult<SearchResultSet>;
    /// Search with an explicit offset and page size. Defaults to the plain search.
    fn search_page(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        let _ = (offset, limit);
        self.search(query, filter)
    }
    fn search_history(&self) -> SearchHistory;
    fn add_search_history(&mut self, query: &str, item: Option<SearchItem>);
    fn clear_search_history(&mut self);

    // lyrics
    fn lyrics(&self, track: &Track, provider: Option<&str>) -> BackendResult<Lyrics>;
    fn lyrics_providers(&self) -> Vec<LyricsProviderOption>;
    fn report_lyrics(&mut self, payload: LyricsReport) -> BackendResult<()>;

    // devices and playback transfer
    fn devices(&self) -> BackendResult<Vec<Device>> {
        Err("devices are not supported by this backend".into())
    }
    fn transfer_playback(&mut self, device_id: &str, play: bool) -> BackendResult<()> {
        let _ = (device_id, play);
        Err("playback transfer is not supported by this backend".into())
    }

    // listening history
    fn recently_played(&self) -> BackendResult<Vec<Track>> {
        Err("recently played is not supported by this backend".into())
    }

    // user and auth
    fn profile(&self) -> BackendResult<User>;
    fn auth_status(&self) -> AuthStatus {
        AuthStatus {
            authenticated: true,
            user_name: None,
            product: None,
            streaming: Some(false),
        }
    }
    fn auth_events(&self) -> Vec<AuthEvent> {
        vec![]
    }
    fn login(&mut self) -> BackendResult<()> {
        Err("login is not supported by this backend".into())
    }
    fn logout(&mut self) -> BackendResult<()> {
        Err("logout is not supported by this backend".into())
    }
    /// Start a non-blocking login (for example an OAuth browser flow in a
    /// background thread). Poll progress with `login_poll`.
    fn login_start(&mut self) -> BackendResult<()> {
        Err("non-blocking login is not supported by this backend".into())
    }
    /// Poll the login started by `login_start`. Returns `Idle` when none runs.
    fn login_poll(&mut self) -> LoginPoll {
        LoginPoll::Idle
    }
    /// Cancel an in-progress login. Safe to call when no login runs.
    fn login_cancel(&mut self) -> BackendResult<()> {
        Ok(())
    }

    // platform
    fn platform_info(&self) -> PlatformInfo;

    // background progress tick
    fn tick(&mut self, elapsed_ms: u64) -> TickOutcome;
}

/// Select the backend at startup. The shipped app uses the real Spotify
/// backend by default; mock fixtures are opt-in.
#[must_use]
pub fn create(use_mock: bool) -> Box<dyn Backend> {
    if use_mock {
        if mock_signed_out_from_env() {
            Box::new(mock::MockBackend::signed_out())
        } else {
            Box::new(mock::MockBackend::new())
        }
    } else {
        Box::new(real::RealBackend::new())
    }
}

/// Choose the real backend unless the user explicitly asks for demo data:
/// `SPLINE_BACKEND=mock`, `SPLINE_DEMO=1`, or the `--demo` argument.
#[must_use]
pub fn use_mock_from_env() -> bool {
    match std::env::var("SPLINE_BACKEND") {
        Ok(v) if v.eq_ignore_ascii_case("real") => false,
        Ok(v) if v.eq_ignore_ascii_case("mock") => true,
        _ => {
            let demo_env = std::env::var("SPLINE_DEMO")
                .is_ok_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"));
            let demo_arg = std::env::args().any(|a| a == "--demo");
            demo_env || demo_arg
        }
    }
}

/// Mock signed-out mode for testing the auth gate: `SPLINE_MOCK_SIGNED_OUT=1`.
#[must_use]
pub fn mock_signed_out_from_env() -> bool {
    std::env::var("SPLINE_MOCK_SIGNED_OUT")
        .is_ok_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}
