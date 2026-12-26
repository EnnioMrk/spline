//! Backend abstraction used directly by the app (same-process Rust, no IPC).
//! `MockBackend` serves fixtures when the `mock` feature is on (default).
//! `RealBackend` is a stub that returns clear "not configured" errors.

use crate::models::*;
use crate::spotify::http::RateLimitGate;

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
    /// Start or prepare the streaming engine before the first play, without
    /// blocking the caller on network or audio setup.
    fn warm_playback(&mut self) {}
    /// Last playback startup or engine error, when available, so the UI can
    /// show a clear message even after the play command has returned.
    fn playback_error(&self) -> Option<String> {
        None
    }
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
    /// Playlists section of the library (lazy library tab fetch).
    fn library_playlists_result(&self) -> BackendResult<Vec<Playlist>> {
        Ok(self.library_result()?.playlists)
    }
    /// Saved albums section of the library (lazy library tab fetch).
    fn library_albums_result(&self) -> BackendResult<Vec<Album>> {
        Ok(self.library_result()?.albums)
    }
    /// Followed artists section of the library (lazy library tab fetch).
    fn library_artists_result(&self) -> BackendResult<Vec<Artist>> {
        Ok(self.library_result()?.artists)
    }
    /// Drop cached failures so the next read starts a new prefetch. Non-blocking.
    /// If rate limited, this only allows one probe after the countdown is done.
    fn retry_failed(&self) {}
    /// Shared rate-limit gate handle when this backend exposes one.
    fn rate_limit_gate(&self) -> Option<RateLimitGate> {
        None
    }
    /// Seconds left on the shared rate-limit countdown.
    fn rate_limit_remaining_secs(&self) -> u64 {
        self.rate_limit_gate()
            .map_or(0, |gate| gate.retry_after_secs())
    }
    /// True while a rate-limit hold is active (also after countdown reaches 0).
    fn rate_limit_hold(&self) -> bool {
        self.rate_limit_gate().is_some_and(|gate| gate.is_hold())
    }
    /// Tell the backend whether the queue drawer is visible. Default: no-op.
    fn set_queue_visible(&self, _visible: bool) {}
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

    // internal web-player API (unofficial, strand s16)
    /// Store or clear the optional `sp_dc` web cookie (stored only in `SecretStore`).
    fn set_web_cookie(&mut self, cookie: Option<&str>) -> BackendResult<()> {
        let _ = cookie;
        Err("web session cookie is not supported by this backend".into())
    }
    /// Remove the stored `sp_dc` web cookie.
    fn clear_web_cookie(&mut self) -> BackendResult<()> {
        self.set_web_cookie(None)
    }
    /// Report whether an anonymous or user web token is available.
    fn web_token_status(&self) -> WebTokenStatus {
        WebTokenStatus::Missing
    }
    /// Cached web token status. Must not perform network I/O.
    fn cached_web_token_status(&self) -> WebTokenStatus {
        self.web_token_status()
    }

    // browse (internal browseAll / browsePage / browseSection)
    fn browse_all(&self) -> BackendResult<BrowseAll> {
        Err("browse categories are not supported by this backend".into())
    }
    fn browse_page(
        &self,
        uri: &str,
        page_offset: u32,
        section_offset: u32,
    ) -> BackendResult<BrowsePage> {
        let _ = (uri, page_offset, section_offset);
        Err("browse pages are not supported by this backend".into())
    }
    fn browse_section(&self, uri: &str, offset: u32, limit: u32) -> BackendResult<BrowseSection> {
        let _ = (uri, offset, limit);
        Err("browse sections are not supported by this backend".into())
    }

    // radio and recommendations
    fn radio_for_seed(&self, seed_uri: &str) -> BackendResult<PlaylistDetails> {
        let _ = seed_uri;
        Err("radio is not supported by this backend".into())
    }
    fn playlist_recommendations(
        &self,
        playlist_uri: &str,
        limit: u32,
    ) -> BackendResult<Vec<Track>> {
        let _ = (playlist_uri, limit);
        Err("playlist recommendations are not supported by this backend".into())
    }

    // related artists and credits
    fn related_artists(&self, artist_id: &str) -> BackendResult<Vec<Artist>> {
        let _ = artist_id;
        Err("related artists are not supported by this backend".into())
    }
    fn track_credits(&self, track_uri: &str) -> BackendResult<TrackCredits> {
        let _ = track_uri;
        Err("track credits are not supported by this backend".into())
    }

    // users
    fn user_profile(&self, user_id_or_uri: &str) -> BackendResult<UserProfile> {
        let _ = user_id_or_uri;
        Err("user profiles are not supported by this backend".into())
    }
    fn search_users(&self, query: &str) -> BackendResult<Vec<UserRef>> {
        let _ = query;
        Err("user search is not supported by this backend".into())
    }
    fn follow_user(&mut self, user_id_or_uri: &str) -> BackendResult<()> {
        let _ = user_id_or_uri;
        Err("following users is not supported by this backend".into())
    }
    fn unfollow_user(&mut self, user_id_or_uri: &str) -> BackendResult<()> {
        let _ = user_id_or_uri;
        Err("following users is not supported by this backend".into())
    }
    fn followed_users(&self) -> BackendResult<Vec<UserRef>> {
        Err("followed users are not supported by this backend".into())
    }

    // now playing panel
    fn now_playing_panel(
        &self,
        track_uri: &str,
        artist_uri: Option<&str>,
    ) -> BackendResult<NpvPanel> {
        let _ = (track_uri, artist_uri);
        Err("the Now Playing panel is not supported by this backend".into())
    }

    // friend / listening activity
    fn friend_activity(&self) -> BackendResult<Vec<FriendActivity>> {
        Err("friend activity is not supported by this backend".into())
    }
    fn friend_hidden_state(&self, username: &str) -> BackendResult<FriendHiddenState> {
        let _ = username;
        Err("friend activity privacy is not supported by this backend".into())
    }
    fn friend_hide(&mut self, username: &str, hide: bool) -> BackendResult<()> {
        let _ = (username, hide);
        Err("friend activity privacy is not supported by this backend".into())
    }

    // account
    fn account_info(&self) -> BackendResult<AccountInfo> {
        Err("account info is not supported by this backend".into())
    }
    /// Private session. Spotify's web player has no supported API for it; the
    /// default is an honest unsupported error (no fake toggle).
    fn set_private_session(&mut self, on: bool) -> BackendResult<()> {
        let _ = on;
        Err("Private session is not available: Spotify's web player exposes no supported API for it, and the Connect device flag needs a patched librespot. A local history toggle is a separate setting.".into())
    }

    // Blend
    fn blend_create(&mut self) -> BackendResult<BlendInfo> {
        Err("Blend creation is not supported by this backend".into())
    }
    fn blend_join(&mut self, invite: &str) -> BackendResult<BlendInfo> {
        let _ = invite;
        Err("Blend joining is not supported by this backend".into())
    }
    fn blend_leave(&mut self, playlist_uri: &str) -> BackendResult<()> {
        let _ = playlist_uri;
        Err("Blend leaving is not supported by this backend".into())
    }

    // autoplay
    fn autoplay_context(&self, last_track_uri: &str) -> BackendResult<AutoplayPlan> {
        let _ = last_track_uri;
        Err("autoplay is not supported by this backend".into())
    }

    // queue clear
    fn queue_clear(&mut self) -> BackendResult<()> {
        Err("queue clear is not supported by this backend".into())
    }

    // cache / offline
    fn cache_info(&self) -> BackendResult<CacheInfo> {
        Err("cache info is not supported by this backend".into())
    }
    fn clear_cache(&mut self) -> BackendResult<()> {
        Err("cache clear is not supported by this backend".into())
    }
    fn prefetch(&mut self, tracks: &[Track]) -> BackendResult<PrefetchReport> {
        let _ = tracks;
        Err("prefetch is not supported by this backend".into())
    }
    fn offline_state(&self) -> OfflineState {
        OfflineState {
            offline: false,
            reason: None,
            engine_connected: None,
            can_play_streaming: true,
            can_play_local: true,
        }
    }

    // search: internal 50-limit track search
    fn search_web_tracks(
        &self,
        query: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        self.search_page(query, "tracks", offset, limit.min(50))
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
