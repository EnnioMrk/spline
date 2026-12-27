//! Real Spotify backend: OAuth PKCE auth, Web API calls, LRCLIB/fallback lyrics,
//! and optional integrated librespot playback (feature `streaming`).
//! Without a stored token, every network method returns a "not configured" error.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::backend::{Backend, BackendResult, TickOutcome};
use crate::local_player::LocalPlayer;
use crate::models::*;
use crate::prefetch::plan_prefetch;
#[cfg(feature = "streaming")]
use crate::prefetch::PREFETCH_MAX_TRACKS;
use crate::queue::{QueueEffect, QueueOverlay};
#[cfg(feature = "streaming")]
use crate::queue::{QueueEntry, PROVIDER_CONTEXT};
#[cfg(feature = "streaming")]
use crate::spotify::api::track_id_from_uri;
use crate::spotify::api::{bare_id, parse_spotify_reference};
use crate::spotify::auth::AuthManager;
use crate::spotify::config::SpotifyConfig;
use crate::spotify::error::{SpotifyError, SpotifyResult};
use crate::spotify::http::{ApiClient, RateLimitGate};
use crate::spotify::internal::InternalClient;
#[cfg(feature = "streaming")]
use crate::spotify::internal::SessionTokenProvider;
use crate::spotify::internal_api;
use crate::spotify::lyrics::{self, LyricsService};
#[cfg(feature = "streaming")]
use crate::spotify::streaming::{
    EngineQueuePushEntry, EngineQueueSnapshot, EngineStatus, EngineTokenBridge, StreamingEngine,
};
use crate::storage::{FileSecretStore, MemorySecretStore, SecretStore};

const REMOTE_POLL: Duration = Duration::from_millis(1000);
const REMOTE_IDLE_POLL: Duration = Duration::from_secs(10);
const STREAM_POLL: Duration = Duration::from_secs(5);
const QUEUE_POLL: Duration = Duration::from_secs(20);
/// Wait at most this long for a Connect context load before retrying once with
/// a Web API resolved track list.
#[cfg(feature = "streaming")]
const CONTEXT_FALLBACK_TIMEOUT: Duration = Duration::from_secs(6);
const AUDIO_SETTINGS_KEY: &str = "spline.audio.settings";
const AUDIO_CACHE_PATH_KEY: &str = "spline.audio.cache_path";
const AUDIO_CACHE_LIMIT_BYTES: u64 = 5 * 1024 * 1024 * 1024;
const BROWSE_CACHE_TTL: Duration = Duration::from_mins(15);
const PROFILE_CACHE_TTL: Duration = Duration::from_mins(5);
const LONG_CACHE_TTL: Duration = Duration::from_hours(24);
const FRIEND_CACHE_TTL: Duration = Duration::from_secs(30);
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(60);
const HOME_CACHE_TTL: Duration = Duration::from_mins(5);
const LIBRARY_CACHE_TTL: Duration = Duration::from_mins(5);

#[cfg(feature = "streaming")]
trait EngineBackend: Send {
    fn device_id(&self) -> String;
    fn status(&self) -> EngineStatus;
    fn play_queue(
        &self,
        uris: Vec<String>,
        start_index: usize,
        start_playing: bool,
    ) -> SpotifyResult<()>;
    fn play_context(
        &self,
        context_uri: String,
        playing_uri: Option<String>,
        start_playing: bool,
    ) -> SpotifyResult<()>;
    fn push_set_queue(
        &self,
        next: Vec<EngineQueuePushEntry>,
        prev: Vec<EngineQueuePushEntry>,
        queue_revision: String,
    ) -> SpotifyResult<()>;
    fn pause(&self) -> SpotifyResult<()>;
    fn resume(&self) -> SpotifyResult<()>;
    fn next(&self) -> SpotifyResult<()>;
    fn previous(&self) -> SpotifyResult<()>;
    fn seek(&self, position_ms: u64) -> SpotifyResult<()>;
    fn set_volume(&self, volume: f64) -> SpotifyResult<()>;
    fn set_shuffle(&self, on: bool) -> SpotifyResult<()>;
    fn set_repeat(&self, mode: &str) -> SpotifyResult<()>;
    fn set_audio_settings(&mut self, settings: AudioSettings);
    fn prefetch_tracks(&mut self, uris: Vec<String>) -> SpotifyResult<u32>;
    fn clear_error(&self) {}
    fn shutdown(&mut self);
}

#[cfg(feature = "streaming")]
impl EngineBackend for StreamingEngine {
    fn device_id(&self) -> String {
        StreamingEngine::device_id(self).to_string()
    }

    fn status(&self) -> EngineStatus {
        StreamingEngine::status(self)
    }

    fn play_queue(
        &self,
        uris: Vec<String>,
        start_index: usize,
        start_playing: bool,
    ) -> SpotifyResult<()> {
        StreamingEngine::play_queue(self, uris, start_index, start_playing)
    }

    fn play_context(
        &self,
        context_uri: String,
        playing_uri: Option<String>,
        start_playing: bool,
    ) -> SpotifyResult<()> {
        StreamingEngine::play_context(self, context_uri, playing_uri, start_playing)
    }

    fn push_set_queue(
        &self,
        next: Vec<EngineQueuePushEntry>,
        prev: Vec<EngineQueuePushEntry>,
        queue_revision: String,
    ) -> SpotifyResult<()> {
        StreamingEngine::push_set_queue(self, next, prev, queue_revision)
    }

    fn pause(&self) -> SpotifyResult<()> {
        StreamingEngine::pause(self)
    }

    fn resume(&self) -> SpotifyResult<()> {
        StreamingEngine::resume(self)
    }

    fn next(&self) -> SpotifyResult<()> {
        StreamingEngine::next(self)
    }

    fn previous(&self) -> SpotifyResult<()> {
        StreamingEngine::previous(self)
    }

    fn seek(&self, position_ms: u64) -> SpotifyResult<()> {
        StreamingEngine::seek(self, position_ms)
    }

    fn set_volume(&self, volume: f64) -> SpotifyResult<()> {
        StreamingEngine::set_volume(self, volume)
    }

    fn set_shuffle(&self, on: bool) -> SpotifyResult<()> {
        StreamingEngine::set_shuffle(self, on)
    }

    fn set_repeat(&self, mode: &str) -> SpotifyResult<()> {
        StreamingEngine::set_repeat(self, mode)
    }

    fn set_audio_settings(&mut self, settings: AudioSettings) {
        StreamingEngine::set_audio_settings(self, settings);
    }

    fn prefetch_tracks(&mut self, uris: Vec<String>) -> SpotifyResult<u32> {
        StreamingEngine::prefetch_tracks(self, uris)
    }

    fn clear_error(&self) {
        StreamingEngine::clear_error(self);
    }

    fn shutdown(&mut self) {
        StreamingEngine::shutdown(self);
    }
}

#[cfg(feature = "streaming")]
#[derive(Clone, Debug)]
enum LocalPlayLoad {
    Tracks {
        uris: Vec<String>,
        start_index: usize,
    },
    Context {
        context_uri: String,
        playing_uri: Option<String>,
    },
}

#[cfg(feature = "streaming")]
#[derive(Clone, Debug)]
struct PendingContextFallback {
    context_uri: String,
    item_uri: Option<String>,
    armed_seq: u64,
    started_at: Instant,
    /// True after the one allowed resolved-track `PlayQueue` retry was sent.
    retrying: bool,
    /// Retry fallback resolution only after this instant (rate-limit hold).
    resolve_after: Option<Instant>,
}

#[cfg(feature = "streaming")]
#[derive(Clone, Debug)]
struct PendingLikedPlay {
    uri: String,
    /// Retry after this instant (rate-limit hold countdown).
    resolve_after: Option<Instant>,
}

#[cfg(feature = "streaming")]
#[derive(Clone, Debug)]
struct LocalPlayPlan {
    context_uri: String,
    context_name: String,
    tracks: Vec<Track>,
    start_index: usize,
    current_track: Option<Track>,
    load: LocalPlayLoad,
}

#[cfg(feature = "streaming")]
struct EngineWarmer {
    rx: std::sync::mpsc::Receiver<Result<StreamingEngine, String>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

struct BackendState {
    player: PlaybackState,
    player_valid: bool,
    last_poll: Option<Instant>,
    queue: QueueState,
    queue_valid: bool,
    last_queue_poll: Option<Instant>,
    queue_overlay: QueueOverlay,
    autoplay_handled_seq: u64,
    me: Option<User>,
    liked_uris: HashSet<String>,
    saved_album_uris: HashSet<String>,
    followed_artist_uris: HashSet<String>,
    saved_playlist_uris: HashSet<String>,
    saved_show_uris: HashSet<String>,
    saved_episode_uris: HashSet<String>,
    saved_audiobook_uris: HashSet<String>,
    local_tracks: Vec<Track>,
    track_cache: HashMap<String, Track>,
    devices: Vec<Device>,
    context_names: HashMap<String, String>,
    last_volume: f64,
    history: SearchHistory,
    reports: Vec<LyricsReport>,
    engine_seq: u64,
    audio_settings: AudioSettings,
    cache_path: Option<String>,
    last_playback_error: Option<String>,
}

impl BackendState {
    fn new() -> Self {
        Self {
            player: PlaybackState {
                track: None,
                paused: true,
                loading: false,
                buffering: false,
                progress_ms: 0,
                duration_ms: 0,
                volume: 0.72,
                muted: false,
                shuffle: false,
                repeat: "off".into(),
                context: None,
            },
            player_valid: false,
            last_poll: None,
            queue: QueueState {
                current: None,
                previous: vec![],
                next: vec![],
                context_name: String::new(),
                context_uri: String::new(),
                loading: false,
                can_reorder: false,
                can_undo_remove: false,
            },
            queue_valid: false,
            last_queue_poll: None,
            queue_overlay: QueueOverlay::new(),
            autoplay_handled_seq: 0,
            me: None,
            liked_uris: HashSet::new(),
            saved_album_uris: HashSet::new(),
            followed_artist_uris: HashSet::new(),
            saved_playlist_uris: HashSet::new(),
            saved_show_uris: HashSet::new(),
            saved_episode_uris: HashSet::new(),
            saved_audiobook_uris: HashSet::new(),
            local_tracks: Vec::new(),
            track_cache: HashMap::new(),
            devices: Vec::new(),
            context_names: HashMap::new(),
            last_volume: 0.72,
            history: SearchHistory {
                recent_queries: vec![],
                recent_items: vec![],
            },
            reports: Vec::new(),
            engine_seq: 0,
            audio_settings: AudioSettings::default(),
            cache_path: None,
            last_playback_error: None,
        }
    }

    fn reset_session(&mut self) {
        self.player = BackendState::new().player;
        self.player_valid = false;
        self.last_poll = None;
        self.queue = BackendState::new().queue;
        self.queue_valid = false;
        self.last_queue_poll = None;
        self.queue_overlay = QueueOverlay::new();
        self.autoplay_handled_seq = 0;
        self.me = None;
        self.liked_uris.clear();
        self.saved_album_uris.clear();
        self.followed_artist_uris.clear();
        self.saved_playlist_uris.clear();
        self.saved_show_uris.clear();
        self.saved_episode_uris.clear();
        self.saved_audiobook_uris.clear();
        self.local_tracks.clear();
        self.track_cache.clear();
        self.devices.clear();
        self.context_names.clear();
        self.engine_seq = 0;
        self.last_playback_error = None;
    }
}

#[derive(Default)]
struct InternalCache {
    browse_all: Option<(Instant, BrowseAll)>,
    browse_pages: HashMap<(String, u32, u32), (Instant, BrowsePage)>,
    browse_sections: HashMap<(String, u32, u32), (Instant, BrowseSection)>,
    related: HashMap<String, (Instant, Vec<Artist>)>,
    credits: HashMap<String, (Instant, TrackCredits)>,
    profiles: HashMap<String, (Instant, UserProfile)>,
    panels: HashMap<String, (Instant, NpvPanel)>,
    friends: Option<(Instant, Vec<FriendActivity>)>,
    search: HashMap<(String, String, u32, u32), (Instant, SearchResultSet)>,
    profile: Option<(Instant, User)>,
    home: Option<(Instant, HomeData)>,
    playlist_details: HashMap<String, (Instant, PlaylistDetails)>,
    tracks: HashMap<String, (Instant, Option<Track>)>,
    liked_tracks: Option<(Instant, Vec<Track>)>,
    library_playlists: Option<(Instant, Vec<Playlist>)>,
    library_albums: Option<(Instant, Vec<Album>)>,
    library_artists: Option<(Instant, Vec<Artist>)>,
}

impl InternalCache {
    fn clear(&mut self) {
        self.browse_all = None;
        self.browse_pages.clear();
        self.browse_sections.clear();
        self.related.clear();
        self.credits.clear();
        self.profiles.clear();
        self.panels.clear();
        self.friends = None;
        self.search.clear();
        self.profile = None;
        self.home = None;
        self.playlist_details.clear();
        self.tracks.clear();
        self.liked_tracks = None;
        self.library_playlists = None;
        self.library_albums = None;
        self.library_artists = None;
    }
}

struct LoginTask {
    cancel: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Result<(), String>>>>,
}

/// Real Spotify backend.
pub struct RealBackend {
    #[cfg_attr(not(feature = "streaming"), allow(dead_code))]
    config: SpotifyConfig,
    store: Arc<dyn SecretStore>,
    auth: Arc<AuthManager>,
    api: ApiClient,
    lyrics: LyricsService,
    state: Mutex<BackendState>,
    internal: InternalClient,
    internal_cache: Mutex<InternalCache>,
    /// Tracks the last session-ready transition so caches clear when the live
    /// librespot token bridge becomes available.
    session_ready_seen: AtomicBool,
    /// When true, never call the public Web API. Set by the production constructor.
    internal_only: bool,
    login_task: Option<LoginTask>,
    queue_visible: AtomicBool,
    #[cfg(feature = "streaming")]
    token_bridge: Arc<EngineTokenBridge>,
    #[cfg(feature = "streaming")]
    engine: Option<Box<dyn EngineBackend>>,
    #[cfg(feature = "streaming")]
    engine_warmer: Option<EngineWarmer>,
    #[cfg(feature = "streaming")]
    prewarm_attempts: u32,
    #[cfg(feature = "streaming")]
    context_fallback: Option<PendingContextFallback>,
    #[cfg(feature = "streaming")]
    pending_liked_play: Option<PendingLikedPlay>,
    local_audio: LocalPlayer,
}

impl RealBackend {
    #[must_use]
    pub fn new() -> Self {
        let config = SpotifyConfig::from_env().normalized();
        let store: Arc<dyn SecretStore> = default_secret_store();
        let backend = Self::with_config(config, Some(store));
        backend.finish_production_wiring()
    }

    /// Use the internal endpoints for all normal operation. Tests use this to
    /// prove no public Web API request is sent when a session token is present.
    #[must_use]
    pub fn with_internal_only(mut self, internal_only: bool) -> Self {
        self.internal_only = internal_only;
        self
    }

    /// True when normal operation may use the public Web API. Production sets
    /// `internal_only = true`, so this is false there.
    #[must_use]
    pub fn web_api_allowed(&self) -> bool {
        !self.internal_only && !self.internal.has_session_source()
    }

    /// True when the internal client has a live session token source attached.
    #[must_use]
    pub fn has_session_source(&self) -> bool {
        self.internal.has_session_source()
    }

    /// Clear personalized caches when the session bridge becomes ready.
    fn sync_session_cache(&self) {
        let ready = self.internal.session_ready();
        let was_ready = self.session_ready_seen.swap(ready, Ordering::SeqCst);
        if ready && !was_ready {
            self.internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
        }
    }

    /// True when user-scoped internal Spotify endpoints are available.
    fn prefer_internal(&self) -> bool {
        self.sync_session_cache();
        self.internal_only || self.internal.has_user_access() || self.internal.has_session_source()
    }

    /// Combined view over the Web API, auth, lyrics, and internal per-host gates.
    fn combined_rate_limit_gate(&self) -> RateLimitGate {
        let mut gates = vec![
            self.api.rate_limit_gate(),
            self.auth.rate_limit_gate(),
            self.lyrics.rate_limit_gate(),
        ];
        gates.extend(self.internal.rate_limit_gates());
        RateLimitGate::combined(gates)
    }

    /// Drop cached read data after a mutation or account change.
    fn invalidate_data_caches(&self) {
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.api.clear_cache();
    }

    /// Build with an explicit config and optional secret store. Used by tests.
    #[must_use]
    pub fn with_config(config: SpotifyConfig, store: Option<Arc<dyn SecretStore>>) -> Self {
        let config = config.normalized();
        let store: Arc<dyn SecretStore> = store.unwrap_or_else(default_secret_store);
        let auth = Arc::new(AuthManager::new(config.clone(), Arc::clone(&store)));
        let api = ApiClient::new(config.clone(), Arc::clone(&auth));
        #[cfg(feature = "streaming")]
        let token_bridge = Arc::new(EngineTokenBridge::new());
        let internal = InternalClient::new(Arc::clone(&store));
        let lyrics = LyricsService::new(config.clone());
        let mut state = BackendState::new();
        if let Ok(Some(raw)) = store.get(AUDIO_SETTINGS_KEY) {
            if let Ok(settings) = serde_json::from_str::<AudioSettings>(&raw) {
                state.audio_settings = settings.validated();
            }
        }
        if let Ok(Some(path)) = store.get(AUDIO_CACHE_PATH_KEY) {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                state.cache_path = Some(trimmed.to_string());
            }
        }
        Self {
            config,
            store,
            auth,
            api,
            lyrics,
            state: Mutex::new(state),
            internal,
            internal_cache: Mutex::new(InternalCache::default()),
            session_ready_seen: AtomicBool::new(false),
            internal_only: false,
            login_task: None,
            queue_visible: AtomicBool::new(true),
            #[cfg(feature = "streaming")]
            token_bridge,
            #[cfg(feature = "streaming")]
            engine: None,
            #[cfg(feature = "streaming")]
            engine_warmer: None,
            #[cfg(feature = "streaming")]
            prewarm_attempts: 0,
            #[cfg(feature = "streaming")]
            context_fallback: None,
            #[cfg(feature = "streaming")]
            pending_liked_play: None,
            local_audio: LocalPlayer::new(),
        }
    }

    /// Build with an explicit secret store and config, infallible for callers.
    #[must_use]
    pub fn with_store(config: SpotifyConfig, store: Arc<dyn SecretStore>) -> Self {
        Self::with_config(config, Some(store))
    }

    /// Replace the internal web-player client. Used by tests with a local server.
    #[must_use]
    pub fn with_internal(mut self, internal: InternalClient) -> Self {
        self.internal = internal;
        self.session_ready_seen.store(false, Ordering::SeqCst);
        self
    }

    /// Production-like constructor for tests: use the internal client and
    /// attach the live session token bridge when the client has no other source.
    #[must_use]
    pub fn production_with_internal(mut self, internal: InternalClient) -> Self {
        self.internal = internal;
        self.finish_production_wiring()
    }

    fn finish_production_wiring(mut self) -> Self {
        #[cfg(feature = "streaming")]
        if !self.internal.has_session_source() {
            let bridge = Arc::clone(&self.token_bridge);
            self.internal = self
                .internal
                .with_session_tokens(bridge as Arc<dyn SessionTokenProvider>);
        }
        self.internal_only = true;
        self.session_ready_seen.store(false, Ordering::SeqCst);
        self
    }

    /// Share one rate-limit gate between the Web API and internal clients.
    #[must_use]
    pub fn with_rate_limit_gate(mut self, gate: RateLimitGate) -> Self {
        self.auth.set_rate_limit_gate(gate.clone());
        self.api = self.api.with_rate_limit_gate(gate.clone());
        self.lyrics = self.lyrics.with_rate_limit_gate(gate.clone());
        self.internal = self.internal.with_rate_limit_gate(gate);
        self
    }

    fn poll_interval(&self) -> Duration {
        if self.engine_running() {
            STREAM_POLL
        } else {
            let playing = {
                let st = self.lock();
                st.player.track.is_some() && !st.player.paused
            };
            if playing {
                REMOTE_POLL
            } else {
                REMOTE_IDLE_POLL
            }
        }
    }

    fn current_is_local(&self) -> bool {
        self.lock()
            .player
            .track
            .as_ref()
            .is_some_and(|t| t.uri.starts_with("file://"))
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
        let (volume, muted) = {
            let st = self.lock();
            (st.player.volume, st.player.muted)
        };
        self.local_audio
            .play(&path, track.duration_ms, volume, muted)?;
        let mut st = self.lock();
        if let Some(old) = st.queue.current.take() {
            st.queue.previous.insert(0, old);
            st.queue.previous.truncate(20);
        }
        st.queue.next.clear();
        st.queue.context_uri = "spotify:collection:local".into();
        st.queue.context_name = "Local Files".into();
        st.queue.current = Some(QueueItem {
            queue_id: format!("q-local-{}", st.engine_seq.saturating_add(1)),
            track: track.clone(),
        });
        st.player.track = Some(track.clone());
        st.player.paused = false;
        st.player.loading = false;
        st.player.buffering = false;
        st.player.progress_ms = 0;
        st.player.duration_ms = track.duration_ms;
        st.player.context = Some(PlaybackContext {
            uri: "spotify:collection:local".into(),
            name: "Local Files".into(),
            kind: "local".into(),
        });
        Ok(())
    }

    fn apply_local_volume(&mut self, volume: f64) {
        let clamped = volume.clamp(0.0, 1.0);
        let mut st = self.lock();
        st.player.volume = clamped;
        if clamped > 0.0 {
            st.player.muted = false;
            st.last_volume = clamped;
        } else {
            st.player.muted = true;
        }
        let muted = st.player.muted;
        drop(st);
        self.local_audio.set_gain(clamped, muted);
    }

    fn lock(&self) -> MutexGuard<'_, BackendState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn is_authed(&self) -> bool {
        self.auth.has_token()
    }

    fn require_authed(&self) -> SpotifyResult<()> {
        if self.is_authed() {
            Ok(())
        } else {
            Err(SpotifyError::NotConfigured(
                "Spotify credentials are missing. Log in with Spotify first.".into(),
            ))
        }
    }

    fn me_id(&self) -> SpotifyResult<String> {
        self.me_profile().map(|user| user.id)
    }

    fn me_profile(&self) -> SpotifyResult<User> {
        self.require_authed()?;
        if let Some(user) = self.lock().me.clone() {
            return Ok(user);
        }
        if self.prefer_internal() {
            if let Some((at, user)) = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .profile
                .clone()
            {
                if at.elapsed() < PROFILE_CACHE_TTL {
                    self.lock().me = Some(user.clone());
                    return Ok(user);
                }
            }
            match self.internal_profile() {
                Ok(user) => {
                    self.internal_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .profile = Some((Instant::now(), user.clone()));
                    self.lock().me = Some(user.clone());
                    return Ok(user);
                }
                Err(SpotifyError::RateLimited {
                    status,
                    retry_after_secs,
                }) => {
                    return Err(SpotifyError::RateLimited {
                        status,
                        retry_after_secs,
                    });
                }
                Err(err) => {
                    if !self.web_api_allowed() {
                        return Err(err);
                    }
                    eprintln!("spline: internal profile failed ({err}); using Web API");
                }
            }
        }
        let user = self.api.profile()?;
        self.lock().me = Some(user.clone());
        Ok(user)
    }

    fn internal_profile(&self) -> SpotifyResult<User> {
        let profile = match self
            .internal
            .persisted_query("profileAttributes", json!({}), true)
        {
            Ok(value) => value,
            Err(err) => {
                if let Some(username) = self.internal.session_username() {
                    if let Ok(public) = self.fetch_internal_profile_json(&username) {
                        let info = internal_api::map_account_info(None, None, Some(&public));
                        return Ok(User {
                            id: info.id,
                            uri: info.uri,
                            name: info.name,
                            avatar: info.avatar,
                            bio: None,
                            followers: info.followers,
                            product: info.product,
                            top_artists: None,
                            top_tracks: None,
                        });
                    }
                }
                return Err(err);
            }
        };
        let account = self
            .internal
            .persisted_query("accountAttributes", json!({}), true)
            .ok();
        let info = internal_api::map_account_info(Some(&profile), account.as_ref(), None);
        Ok(User {
            id: info.id,
            uri: info.uri,
            name: info.name,
            avatar: info.avatar,
            bio: None,
            followers: info.followers,
            product: info.product,
            top_artists: None,
            top_tracks: None,
        })
    }

    #[cfg_attr(
        not(feature = "streaming"),
        allow(clippy::unused_self, clippy::unnecessary_wraps)
    )]
    fn engine_running(&self) -> bool {
        #[cfg(feature = "streaming")]
        {
            self.engine.is_some()
        }
        #[cfg(not(feature = "streaming"))]
        {
            false
        }
    }

    #[cfg_attr(
        not(feature = "streaming"),
        allow(clippy::unused_self, clippy::unnecessary_wraps)
    )]
    fn target_device(&self) -> Option<String> {
        #[cfg(feature = "streaming")]
        {
            self.engine.as_ref().map(|e| e.device_id())
        }
        #[cfg(not(feature = "streaming"))]
        {
            None
        }
    }

    #[cfg(feature = "streaming")]
    fn start_engine_prewarm(&mut self) -> bool {
        if !self.config.enable_streaming
            || !self.is_authed()
            || self.engine.is_some()
            || self.engine_warmer.is_some()
        {
            return false;
        }
        let (settings, cache_path) = {
            let st = self.lock();
            (st.audio_settings.clone(), st.cache_path.clone())
        };
        let cache = cache_path.as_deref().map(PathBuf::from);
        let config = self.config.clone();
        let auth = Arc::clone(&self.auth);
        let bridge = Arc::clone(&self.token_bridge);
        let (tx, rx) = std::sync::mpsc::channel();
        eprintln!(
            "spline: playback: prewarming engine in background (cache={})",
            cache.is_some()
        );
        let spawned = std::thread::Builder::new()
            .name("spline-engine-prewarm".into())
            .spawn(move || {
                let started = Instant::now();
                let result = StreamingEngine::start_with_bridge(
                    &config,
                    &auth,
                    &settings,
                    cache,
                    Some(Arc::clone(&bridge)),
                )
                .map_err(|err| err.to_string());
                match &result {
                    Ok(_) => eprintln!(
                        "spline: playback: prewarm finished in {} ms",
                        started.elapsed().as_millis()
                    ),
                    Err(err) => eprintln!(
                        "spline: playback: prewarm failed in {} ms: {err}",
                        started.elapsed().as_millis()
                    ),
                }
                let _ = tx.send(result);
            });
        match spawned {
            Ok(handle) => {
                self.prewarm_attempts = self.prewarm_attempts.saturating_add(1);
                self.engine_warmer = Some(EngineWarmer {
                    rx,
                    handle: Some(handle),
                });
                true
            }
            Err(err) => {
                eprintln!("spline: playback: could not start engine prewarm thread: {err}");
                false
            }
        }
    }

    #[cfg(feature = "streaming")]
    fn poll_engine_prewarm(&mut self) {
        let Some(warmer) = self.engine_warmer.as_ref() else {
            return;
        };
        let outcome = match warmer.rx.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(Err(
                "engine prewarm thread disconnected before returning".into(),
            )),
        };
        let Some(outcome) = outcome else {
            return;
        };
        let mut warmer = self
            .engine_warmer
            .take()
            .expect("engine warmer exists while receiving");
        if let Some(handle) = warmer.handle.take() {
            let _ = handle.join();
        }
        match outcome {
            Ok(engine) => {
                eprintln!("spline: playback: prewarmed engine adopted");
                self.engine = Some(Box::new(engine));
                self.lock().last_playback_error = None;
            }
            Err(err) => {
                eprintln!("spline: playback: prewarm result error: {err}");
                self.lock().last_playback_error = Some(err);
            }
        }
    }

    #[cfg(feature = "streaming")]
    fn wait_for_prewarm(&mut self) -> BackendResult<()> {
        let Some(mut warmer) = self.engine_warmer.take() else {
            return Ok(());
        };
        eprintln!("spline: playback: waiting for prewarmed engine");
        let outcome = warmer.rx.recv_timeout(Duration::from_secs(25));
        match outcome {
            Ok(result) => {
                if let Some(handle) = warmer.handle.take() {
                    let _ = handle.join();
                }
                match result {
                    Ok(engine) => {
                        self.engine = Some(Box::new(engine));
                        eprintln!("spline: playback: prewarmed engine ready");
                        Ok(())
                    }
                    Err(err) => {
                        let message = format!("Spotify engine start failed: {err}");
                        eprintln!("spline: playback: {message}");
                        self.lock().last_playback_error = Some(message.clone());
                        Err(message)
                    }
                }
            }
            Err(err) => {
                let message = format!("timed out waiting for the prewarmed Spotify engine: {err}");
                eprintln!("spline: playback: {message}");
                self.lock().last_playback_error = Some(message.clone());
                Err(message)
            }
        }
    }

    #[cfg(feature = "streaming")]
    fn reset_engine_prewarm(&mut self) {
        self.engine_warmer = None;
        self.prewarm_attempts = 0;
        self.context_fallback = None;
        self.pending_liked_play = None;
    }

    #[cfg_attr(
        not(feature = "streaming"),
        allow(clippy::unused_self, clippy::unnecessary_wraps)
    )]
    fn ensure_streaming_engine(&mut self) -> BackendResult<Option<String>> {
        #[cfg(feature = "streaming")]
        {
            if !self.config.enable_streaming {
                return Ok(None);
            }
            if self.engine.is_none() {
                self.poll_engine_prewarm();
            }
            if self.engine.is_none() && self.engine_warmer.is_some() {
                self.wait_for_prewarm()?;
            }
            if self.engine.is_none() {
                let (settings, cache_path) = {
                    let st = self.lock();
                    (st.audio_settings.clone(), st.cache_path.clone())
                };
                let cache = cache_path.as_deref().map(PathBuf::from);
                eprintln!(
                    "spline: playback: starting local streaming engine synchronously (cache={})",
                    cache.is_some()
                );
                let started = Instant::now();
                match StreamingEngine::start_with_bridge(
                    &self.config,
                    &self.auth,
                    &settings,
                    cache,
                    Some(Arc::clone(&self.token_bridge)),
                ) {
                    Ok(engine) => {
                        eprintln!(
                            "spline: playback: local streaming engine ready in {} ms",
                            started.elapsed().as_millis()
                        );
                        self.engine = Some(Box::new(engine));
                    }
                    Err(err) => {
                        let message = err.to_string();
                        eprintln!("spline: playback: engine start error: {message}");
                        self.lock().last_playback_error = Some(message.clone());
                        return Err(message);
                    }
                }
            }
            Ok(self.engine.as_ref().map(|e| e.device_id()))
        }
        #[cfg(not(feature = "streaming"))]
        {
            Ok(None)
        }
    }

    #[cfg_attr(
        not(feature = "streaming"),
        allow(clippy::unused_self, clippy::unnecessary_wraps)
    )]
    fn shutdown_engine(&mut self) {
        #[cfg(feature = "streaming")]
        {
            self.context_fallback = None;
            self.pending_liked_play = None;
            if let Some(mut engine) = self.engine.take() {
                eprintln!("spline: playback: shutting down local engine");
                engine.shutdown();
            }
        }
    }

    fn poll_player(&self, force: bool) -> SpotifyResult<bool> {
        if !self.web_api_allowed() {
            // Production uses the local engine and internal metadata only.
            return Ok(false);
        }
        if !self.is_authed() || self.api.rate_limit_gate().is_hold() {
            return Ok(false);
        }
        let interval = self.poll_interval();
        {
            let st = self.lock();
            if !force && st.last_poll.is_some_and(|t| t.elapsed() < interval) {
                return Ok(false);
            }
        }
        self.lock().last_poll = Some(Instant::now());
        let mut incoming = self.api.player_state()?;
        let Some(mut new_state) = incoming.take() else {
            let mut st = self.lock();
            let changed = st.player.track.is_some() || !st.player.paused;
            if changed {
                st.player.track = None;
                st.player.paused = true;
                st.player.progress_ms = 0;
                st.player.duration_ms = 0;
                st.player.context = None;
            }
            st.player_valid = false;
            return Ok(changed);
        };
        if let Some(context) = new_state.context.as_mut() {
            if context.name.is_empty() {
                let uri = context.uri.clone();
                let cached = self.lock().context_names.get(&uri).cloned();
                let name = match cached {
                    Some(name) => Some(name),
                    None => self.context_name_for(&uri).inspect(|name| {
                        self.lock().context_names.insert(uri.clone(), name.clone());
                    }),
                };
                if let Some(name) = name {
                    context.name = name;
                }
            }
        }
        let mut st = self.lock();
        let changed = if st.player_valid {
            let old = &st.player;
            let old_uri = old.track.as_ref().map(|t| t.uri.as_str());
            let new_uri = new_state.track.as_ref().map(|t| t.uri.as_str());
            let old_ctx = old.context.as_ref().map(|c| c.uri.as_str());
            let new_ctx = new_state.context.as_ref().map(|c| c.uri.as_str());
            old_uri != new_uri
                || old.paused != new_state.paused
                || old.shuffle != new_state.shuffle
                || old.repeat != new_state.repeat
                || old_ctx != new_ctx
                || old.duration_ms != new_state.duration_ms
                || (new_state.paused && old.progress_ms.abs_diff(new_state.progress_ms) > 2000)
        } else {
            new_state.track.is_some()
        };
        st.player = new_state;
        st.player_valid = true;
        Ok(changed)
    }

    #[cfg(feature = "streaming")]
    fn apply_engine_status(&self) -> bool {
        let Some(engine) = self.engine.as_ref() else {
            return false;
        };
        let status = engine.status();
        let last_seq = self.lock().engine_seq;
        if status.seq == 0 || status.seq == last_seq {
            return false;
        }
        let current_uri = self.lock().player.track.as_ref().map(|t| t.uri.clone());
        let mut resolved = None;
        if status.track_uri != current_uri {
            if let Some(uri) = status.track_uri.as_deref() {
                let cached = self.lock().track_cache.get(uri).cloned();
                resolved = cached.or_else(|| self.resolve_engine_track(uri));
                if let Some(track) = resolved.as_ref() {
                    self.lock()
                        .track_cache
                        .insert(uri.to_string(), track.clone());
                }
            }
        }
        let mut st = self.lock();
        st.engine_seq = status.seq;
        if let Some(track) = resolved {
            st.player.duration_ms = track.duration_ms;
            st.player.track = Some(track);
        }
        if status.track_uri.is_some() {
            st.player.paused = status.paused;
            let duration = st.player.duration_ms;
            st.player.progress_ms = if duration > 0 {
                status.position_ms.min(duration)
            } else {
                status.position_ms
            };
        }
        match status.last_event.as_deref() {
            Some("loading") => st.player.loading = true,
            Some("playing") => {
                st.player.loading = false;
                st.last_playback_error = None;
            }
            Some("paused" | "stopped" | "end_of_track") => st.player.loading = false,
            Some("session_disconnected") => {
                st.player.loading = false;
                st.player.paused = true;
                if st.last_playback_error.is_none() {
                    st.last_playback_error = Some("Spotify session disconnected.".into());
                }
            }
            Some("unavailable") => {
                st.player.loading = false;
                if let Some(err) = status.error.clone() {
                    st.last_playback_error = Some(err);
                }
            }
            _ => {}
        }
        st.player_valid = true;
        true
    }

    fn track_by_id(&self, id: &str) -> SpotifyResult<Option<Track>> {
        self.require_authed()?;
        if self.prefer_internal() {
            return self.internal_track(id);
        }
        self.api.track(bare_id(id, "track"))
    }

    fn playlist_details_data(&self, id: &str) -> SpotifyResult<PlaylistDetails> {
        self.require_authed()?;
        let playlist_id = bare_id(id, "playlist");
        if self.prefer_internal() {
            return self.internal_playlist_details(playlist_id);
        }
        let me = self.me_id().ok();
        self.api.playlist_get(playlist_id, me.as_deref())
    }

    fn context_name_for(&self, uri: &str) -> Option<String> {
        if self.prefer_internal() {
            if let Some(id) = uri.strip_prefix("spotify:playlist:") {
                if let Ok(details) = self.playlist_details_data(id) {
                    return Some(details.playlist.name);
                }
            }
            if let Some(id) = uri.strip_prefix("spotify:track:") {
                if let Ok(Some(track)) = self.track_by_id(id) {
                    return Some(track.name);
                }
            }
            if let Some(id) = uri.strip_prefix("spotify:album:") {
                if let Ok(details) = self.internal_album_details(id) {
                    return Some(details.album.name);
                }
            }
            if let Some(id) = uri.strip_prefix("spotify:artist:") {
                if let Ok(details) = self.internal_artist_details(id) {
                    return Some(details.artist.name);
                }
            }
            if let Some(id) = uri.strip_prefix("spotify:show:") {
                if let Ok(show) = self.internal_show_metadata(id) {
                    return Some(show.name);
                }
            }
            if let Some(id) = uri.strip_prefix("spotify:audiobook:") {
                if let Ok(book) = self.internal_audiobook(id) {
                    return Some(book.name);
                }
            }
            return None;
        }
        self.api.context_name(uri)
    }

    #[cfg(feature = "streaming")]
    fn resolve_engine_track(&self, uri: &str) -> Option<Track> {
        if let Some(id) = track_id_from_uri(uri) {
            return self.track_by_id(id).ok().flatten();
        }
        if let Some(id) = uri.strip_prefix("spotify:episode:") {
            let details = if self.prefer_internal() {
                self.internal_episode(id).ok()
            } else {
                self.api.episode(id).ok()
            };
            return details.map(|details| episode_to_track(&details.episode));
        }
        None
    }

    #[cfg(not(feature = "streaming"))]
    #[allow(clippy::unused_self)]
    fn apply_engine_status(&self) -> bool {
        false
    }

    fn refresh_queue(&self, force: bool) -> SpotifyResult<bool> {
        if !self.web_api_allowed() {
            if !self.is_authed() || self.internal.spclient_gate().is_hold() {
                return Ok(false);
            }
        } else if !self.is_authed() || self.api.rate_limit_gate().is_hold() {
            return Ok(false);
        }
        if !force {
            let st = self.lock();
            if st.queue_valid && st.last_queue_poll.is_some_and(|t| t.elapsed() < QUEUE_POLL) {
                return Ok(false);
            }
        }
        self.lock().last_queue_poll = Some(Instant::now());
        let (current, next) = if self.web_api_allowed() {
            self.api.queue()?
        } else {
            #[cfg(feature = "streaming")]
            {
                let Some(snapshot) = self.engine_queue_snapshot() else {
                    return Ok(false);
                };
                let current = snapshot
                    .current
                    .as_ref()
                    .and_then(|entry| self.resolve_engine_track(&entry.uri));
                let next = snapshot
                    .next
                    .iter()
                    .filter_map(|entry| self.resolve_engine_track(&entry.uri))
                    .collect();
                (current, next)
            }
            #[cfg(not(feature = "streaming"))]
            {
                return Ok(false);
            }
        };
        let (context_name, context_uri) = {
            let st = self.lock();
            st.player
                .context
                .as_ref()
                .map_or((String::new(), String::new()), |c| {
                    (c.name.clone(), c.uri.clone())
                })
        };
        #[cfg(feature = "streaming")]
        {
            let snapshot = self.engine_queue_snapshot();
            if self.engine_running() {
                let mut st = self.lock();
                if st.queue_overlay.seeded && st.queue_overlay.dirty {
                    return Ok(false);
                }
                let same_context = !st.queue_overlay.context_uri.is_empty()
                    && st.queue_overlay.context_uri == context_uri;
                let previous = if same_context {
                    st.queue_overlay.previous.clone()
                } else {
                    Vec::new()
                };
                let current_entry = current.map(|track| {
                    let provider = snapshot
                        .as_ref()
                        .and_then(|s| s.current.as_ref())
                        .filter(|entry| entry.uri == track.uri)
                        .map_or(PROVIDER_CONTEXT, |entry| entry.provider.as_str());
                    QueueEntry::new(format!("queue-current-{}", track.id), track, provider)
                });
                let mut next_entries = Vec::new();
                for (index, track) in next.into_iter().enumerate() {
                    let provider = snapshot
                        .as_ref()
                        .and_then(|s| {
                            s.next
                                .get(index)
                                .filter(|entry| entry.uri == track.uri)
                                .or_else(|| s.next.iter().find(|entry| entry.uri == track.uri))
                        })
                        .map_or(PROVIDER_CONTEXT, |entry| entry.provider.as_str());
                    let queue_id = format!("queue-{index}-{}", track.id);
                    next_entries.push(QueueEntry::new(queue_id, track, provider));
                }
                let effective_context = if context_uri.is_empty() {
                    snapshot
                        .as_ref()
                        .map(|s| s.context_uri.clone())
                        .filter(|uri| !is_placeholder_context(uri))
                        .unwrap_or_default()
                } else {
                    context_uri
                };
                let old = st.queue_overlay.to_queue_state(true);
                let was_seeded = st.queue_overlay.seeded;
                st.queue_overlay.seed(
                    current_entry,
                    previous,
                    next_entries,
                    effective_context,
                    context_name,
                );
                let new_state = st.queue_overlay.to_queue_state(true);
                let changed = !was_seeded || queue_differs(&old, &new_state);
                st.queue = new_state;
                st.queue_valid = true;
                return Ok(changed);
            }
        }
        #[cfg(not(feature = "streaming"))]
        let _ = &context_name;
        let new_queue = QueueState {
            current: current.map(|track| QueueItem {
                queue_id: format!("queue-current-{}", track.id),
                track,
            }),
            previous: vec![],
            next: next
                .into_iter()
                .enumerate()
                .map(|(index, track)| QueueItem {
                    queue_id: format!("queue-{index}-{}", track.id),
                    track,
                })
                .collect(),
            context_name,
            context_uri,
            loading: false,
            can_reorder: false,
            can_undo_remove: false,
        };
        let mut st = self.lock();
        let changed = !st.queue_valid || queue_differs(&st.queue, &new_queue);
        st.queue = new_queue;
        st.queue_valid = true;
        Ok(changed)
    }

    #[cfg(feature = "streaming")]
    fn engine_queue_snapshot(&self) -> Option<EngineQueueSnapshot> {
        self.engine
            .as_ref()
            .and_then(|engine| engine.status().queue_snapshot)
    }

    fn ensure_overlay_seeded(&mut self) {
        if !self.engine_running() {
            return;
        }
        if !self.lock().queue_overlay.seeded {
            let _ = self.sync_engine_overlay();
        }
        let seeded = self.lock().queue_overlay.seeded;
        if !seeded && self.is_authed() {
            let _ = self.refresh_queue(true);
        }
    }

    #[cfg_attr(not(feature = "streaming"), allow(clippy::unused_self))]
    fn push_overlay_to_engine(&self) {
        #[cfg(feature = "streaming")]
        {
            let Some(engine) = self.engine.as_ref() else {
                return;
            };
            let revision = engine
                .status()
                .queue_snapshot
                .map_or_default(|snapshot| snapshot.queue_revision);
            let (next_entries, prev_entries) = {
                let st = self.lock();
                let convert = |entry: &QueueEntry| EngineQueuePushEntry {
                    uri: entry.track.uri.clone(),
                    provider: if entry.provider.is_empty() {
                        PROVIDER_CONTEXT.to_string()
                    } else {
                        entry.provider.clone()
                    },
                    uid: entry.uid.clone(),
                };
                (
                    st.queue_overlay
                        .next
                        .iter()
                        .map(convert)
                        .collect::<Vec<_>>(),
                    st.queue_overlay
                        .previous
                        .iter()
                        .rev()
                        .map(convert)
                        .collect::<Vec<_>>(),
                )
            };
            let _ = engine.push_set_queue(next_entries, prev_entries, revision);
        }
    }

    #[cfg_attr(not(feature = "streaming"), allow(clippy::unnecessary_wraps))]
    fn apply_queue_effect(&mut self, effect: QueueEffect) -> BackendResult<()> {
        if effect.changed {
            let mut st = self.lock();
            st.queue = st.queue_overlay.to_queue_state(true);
        }
        if let Some(play) = effect.play {
            #[cfg(feature = "streaming")]
            if let Some(engine) = self.engine.as_ref() {
                map_err(engine.play_queue(play.uris, play.start_index, play.start_playing))?;
            }
            #[cfg(not(feature = "streaming"))]
            let _ = play;
        }
        if effect.push {
            self.push_overlay_to_engine();
        }
        Ok(())
    }

    #[cfg(feature = "streaming")]
    fn sync_engine_overlay(&mut self) -> bool {
        let Some(engine) = self.engine.as_ref() else {
            return false;
        };
        let status = engine.status();
        let Some(snapshot) = status.queue_snapshot.clone() else {
            return false;
        };
        let mut changed = false;
        let mut need_refresh = false;
        let mut wrong_auto_advance = None;
        {
            let mut st = self.lock();
            if !st.queue_overlay.seeded {
                if is_placeholder_context(&snapshot.context_uri)
                    && snapshot.current.is_none()
                    && snapshot.next.is_empty()
                    && snapshot.prev.is_empty()
                {
                    return false;
                }
                let context_name = if snapshot.context_uri == st.queue_overlay.context_uri {
                    st.queue_overlay.context_name.clone()
                } else if let Some(context) = st.player.context.as_ref() {
                    if context.uri == snapshot.context_uri && !context.name.is_empty() {
                        context.name.clone()
                    } else {
                        st.context_names
                            .get(&snapshot.context_uri)
                            .cloned()
                            .unwrap_or_default()
                    }
                } else {
                    st.context_names
                        .get(&snapshot.context_uri)
                        .cloned()
                        .unwrap_or_default()
                };
                let current = snapshot.current.as_ref().map(|entry| {
                    let tail = entry.uri.rsplit(':').next().unwrap_or(&entry.uri);
                    snapshot_queue_entry(&st, entry, format!("queue-current-{tail}"))
                });
                let previous: Vec<QueueEntry> = snapshot
                    .prev
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| {
                        let tail = entry.uri.rsplit(':').next().unwrap_or(&entry.uri);
                        snapshot_queue_entry(&st, entry, format!("queue-prev-{index}-{tail}"))
                    })
                    .collect();
                let next: Vec<QueueEntry> = snapshot
                    .next
                    .iter()
                    .enumerate()
                    .map(|(index, entry)| {
                        let tail = entry.uri.rsplit(':').next().unwrap_or(&entry.uri);
                        snapshot_queue_entry(&st, entry, format!("queue-{index}-{tail}"))
                    })
                    .collect();
                st.queue_overlay.loading = false;
                st.queue_overlay.seed(
                    current,
                    previous,
                    next,
                    snapshot.context_uri.clone(),
                    context_name,
                );
                st.queue = st.queue_overlay.to_queue_state(true);
                st.queue_valid = true;
                return true;
            }
            let context_changed = !is_placeholder_context(&snapshot.context_uri)
                && snapshot.context_uri != st.queue_overlay.context_uri;
            if context_changed {
                st.queue_overlay.context_uri = snapshot.context_uri.clone();
                st.queue_overlay.seeded = false;
                st.queue_overlay.dirty = false;
                st.queue_overlay.last_removed = None;
                need_refresh = true;
            } else {
                let current_provider = snapshot.current.as_ref().map(|c| c.provider.as_str());
                let next_pairs: Vec<(String, String)> = snapshot
                    .next
                    .iter()
                    .map(|t| (t.uri.clone(), t.provider.clone()))
                    .collect();
                st.queue_overlay
                    .apply_engine_providers(current_provider, &next_pairs);

                if let Some(uri) = status.track_uri.as_deref() {
                    let overlay_current = st
                        .queue_overlay
                        .current
                        .as_ref()
                        .map(|e| e.track.uri.clone());
                    if overlay_current.as_deref() != Some(uri) {
                        let expected = st.queue_overlay.next_uri().map(str::to_string);
                        let is_wrong_auto = st.queue_overlay.dirty
                            && expected.as_deref().is_some_and(|entry| entry != uri);
                        if is_wrong_auto && expected.is_some() {
                            let effect = st.queue_overlay.advance_next();
                            st.queue = st.queue_overlay.to_queue_state(true);
                            changed = true;
                            wrong_auto_advance = Some(effect);
                        } else {
                            let track = st.player.track.clone().filter(|t| t.uri == uri);
                            let provider = snapshot
                                .current
                                .as_ref()
                                .filter(|c| c.uri == uri)
                                .map(|c| c.provider.clone());
                            let did =
                                st.queue_overlay
                                    .on_track_changed(uri, track, provider.as_deref());
                            if did {
                                changed = true;
                                st.queue = st.queue_overlay.to_queue_state(true);
                            }
                        }
                    } else if let (Some(current), Some(snapshot_current)) =
                        (st.queue_overlay.current.as_mut(), snapshot.current.as_ref())
                    {
                        if current.track.uri == snapshot_current.uri
                            && current.provider != snapshot_current.provider
                            && !snapshot_current.provider.is_empty()
                        {
                            current.provider = snapshot_current.provider.clone();
                            changed = true;
                        }
                    }
                }
                let snapshot_uris: Vec<&str> =
                    snapshot.next.iter().map(|t| t.uri.as_str()).collect();
                let overlay_uris: Vec<&str> = st
                    .queue_overlay
                    .next
                    .iter()
                    .map(|e| e.track.uri.as_str())
                    .collect();
                if !st.queue_overlay.dirty && snapshot_uris != overlay_uris {
                    need_refresh = true;
                }
            }
        }
        if let Some(effect) = wrong_auto_advance {
            if let Some(play) = effect.play {
                if let Some(engine) = self.engine.as_ref() {
                    let _ = engine.play_queue(play.uris, play.start_index, play.start_playing);
                }
            }
            self.push_overlay_to_engine();
        }
        if need_refresh {
            let _ = self.refresh_queue(true);
            changed = true;
        }
        changed
    }

    #[cfg(not(feature = "streaming"))]
    #[allow(clippy::unused_self)]
    fn sync_engine_overlay(&mut self) -> bool {
        false
    }

    #[cfg(feature = "streaming")]
    fn maybe_autoplay(&mut self) -> bool {
        let Some(engine) = self.engine.as_ref() else {
            return false;
        };
        let status = engine.status();
        if status.last_event.as_deref() != Some("stopped") {
            return false;
        }
        let (enabled, seeded, next_empty, last_uri) = {
            let st = self.lock();
            if st.autoplay_handled_seq == status.seq {
                return false;
            }
            let last_uri = st
                .queue_overlay
                .current
                .as_ref()
                .map(|entry| entry.track.uri.clone())
                .or_else(|| status.track_uri.clone());
            (
                st.audio_settings.autoplay,
                st.queue_overlay.seeded,
                st.queue_overlay.next.is_empty(),
                last_uri,
            )
        };
        if !enabled || !seeded || !next_empty {
            return false;
        }
        let Some(last_uri) = last_uri else {
            return false;
        };
        // Tick must never mint a cookie token with synchronous HTTP. Wait for
        // a cached session/cookie token; the next tick retries when ready.
        if self.internal.cached_user_token().is_none() {
            return false;
        }
        self.lock().autoplay_handled_seq = status.seq;
        let Ok(plan) = self.autoplay_context(&last_uri) else {
            return false;
        };
        if plan.tracks.is_empty() {
            return false;
        }
        let effect = {
            let mut st = self.lock();
            let effect = st.queue_overlay.start_autoplay(plan.tracks);
            st.queue = st.queue_overlay.to_queue_state(true);
            effect
        };
        if effect.changed {
            let _ = self.apply_queue_effect(effect);
            self.lock().player.progress_ms = 0;
            return true;
        }
        false
    }

    #[cfg(not(feature = "streaming"))]
    #[allow(clippy::unused_self)]
    fn maybe_autoplay(&mut self) -> bool {
        false
    }

    fn search_cache_get(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
    ) -> Option<SearchResultSet> {
        let key = (
            query.trim().to_ascii_lowercase(),
            filter.to_ascii_lowercase(),
            offset,
            limit,
        );
        let cache = self
            .internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (at, value) = cache.search.get(&key)?;
        if at.elapsed() < SEARCH_CACHE_TTL {
            Some(value.clone())
        } else {
            None
        }
    }

    fn search_cache_put(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
        value: &SearchResultSet,
    ) {
        let key = (
            query.trim().to_ascii_lowercase(),
            filter.to_ascii_lowercase(),
            offset,
            limit,
        );
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .search
            .insert(key, (Instant::now(), value.clone()));
    }

    fn search_internal(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
        require_user: bool,
    ) -> SpotifyResult<SearchResultSet> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(SearchResultSet {
                items: vec![],
                partial_warning: None,
                source: Some("spotify-internal".into()),
            });
        }
        let variables = internal_api::search_desktop_variables(q, offset, limit);
        let value = self
            .internal
            .persisted_query("searchDesktop", variables, require_user)?;
        let items = internal_api::map_search_desktop_items(&value, filter);
        Ok(SearchResultSet {
            items,
            partial_warning: None,
            source: Some("spotify-internal".into()),
        })
    }

    fn search_internal_tracks(
        &self,
        query: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        let require_user = self.internal.has_user_access();
        map_err(self.search_internal(query, "tracks", offset, limit, require_user))
    }

    fn fetch_library_state(&self) -> SpotifyResult<LibraryData> {
        let me = self.me_id()?;
        let tracks = self.saved_tracks_data()?;
        let playlists = self.playlists_data(&me)?;
        let albums = self.saved_albums_data()?;
        let artists = self.followed_artists_data(&me)?;
        let data = self.build_library_data(&me, tracks.clone(), playlists, albums, artists);
        {
            let mut st = self.lock();
            st.liked_uris = tracks
                .iter()
                .filter(|t| !t.is_local)
                .map(|t| t.uri.clone())
                .collect();
            st.local_tracks = tracks.into_iter().filter(|t| t.is_local).collect();
            st.saved_album_uris = data.albums.iter().map(|a| a.uri.clone()).collect();
            st.followed_artist_uris = data.artists.iter().map(|a| a.uri.clone()).collect();
            st.saved_playlist_uris = data.playlists.iter().map(|p| p.uri.clone()).collect();
        }
        Ok(data)
    }

    fn build_library_data(
        &self,
        me_id: &str,
        tracks: Vec<Track>,
        playlists: Vec<Playlist>,
        albums: Vec<Album>,
        artists: Vec<Artist>,
    ) -> LibraryData {
        let total: u64 = tracks.iter().map(|t| t.duration_ms).sum();
        let owner = UserRef {
            id: me_id.to_string(),
            uri: format!("spotify:user:{me_id}"),
            name: self
                .lock()
                .me
                .as_ref()
                .map_or_else(|| me_id.to_string(), |u| u.name.clone()),
            avatar: String::new(),
        };
        let local: Vec<Track> = tracks.iter().filter(|t| t.is_local).cloned().collect();
        LibraryData {
            liked: Playlist {
                id: "liked".into(),
                uri: "spotify:collection:tracks".into(),
                name: "Liked Songs".into(),
                description: None,
                owner,
                cover: String::new(),
                track_count: u32::try_from(tracks.len()).unwrap_or(u32::MAX),
                duration_ms: Some(total),
                is_owned: true,
                is_public: None,
                is_external: None,
                is_liked: Some(true),
                is_local_files: None,
            },
            playlists,
            albums,
            artists,
            local_files: Some(local),
        }
    }

    fn internal_saved_tracks(&self) -> SpotifyResult<Vec<Track>> {
        let mut all = Vec::new();
        for page in 0..50u32 {
            let offset = page * 100;
            let value = self.internal.persisted_query(
                "fetchLibraryTracks",
                json!({"offset": offset, "limit": 100}),
                true,
            )?;
            let items = internal_api::map_collection_tracks(&value);
            let count = items.len();
            let total = value
                .pointer("/data/me/library/tracks/totalCount")
                .and_then(Value::as_u64);
            all.extend(items);
            if count < 100 || total.is_some_and(|total| all.len() as u64 >= total) {
                break;
            }
        }
        Ok(all)
    }

    fn internal_playlists(&self, me_id: &str) -> SpotifyResult<Vec<Playlist>> {
        let username = internal_api::user_username(me_id);
        let path = format!(
            "/playlist/v2/user/{}/rootlist",
            encode_path_segment(&username)
        );
        let value = self.internal.spclient_get_json(
            &path,
            &[("decorate", "true".into()), ("market", "from_token".into())],
            true,
        )?;
        Ok(internal_api::map_rootlist_playlists(&value, me_id))
    }

    fn fetch_library_v3_pages<T>(
        &self,
        filter: &str,
        map: impl Fn(&Value) -> Vec<T>,
    ) -> SpotifyResult<Vec<T>> {
        let mut all = Vec::new();
        for page in 0..50u32 {
            let offset = page * 100;
            let value = self.internal.persisted_query(
                "libraryV3",
                json!({
                    "filters": [filter],
                    "order": null,
                    "textFilter": null,
                    "features": [],
                    "limit": 100,
                    "offset": offset,
                    "flatten": false,
                    "expandedFolders": null,
                    "folderUri": null,
                    "includeFoldersWhenFlattening": true
                }),
                true,
            )?;
            let items = map(&value);
            let count = items.len();
            let total = value
                .pointer("/data/me/libraryV3/totalCount")
                .and_then(Value::as_u64);
            all.extend(items);
            if count < 100 || total.is_some_and(|total| all.len() as u64 >= total) {
                break;
            }
        }
        Ok(all)
    }

    fn internal_saved_albums(&self) -> SpotifyResult<Vec<Album>> {
        self.fetch_library_v3_pages("Albums", internal_api::map_library_v3_albums)
    }

    fn internal_followed_artists(&self) -> SpotifyResult<Vec<Artist>> {
        self.fetch_library_v3_pages("Artists", internal_api::map_library_v3_artists)
    }

    fn internal_or_web<T>(
        &self,
        label: &str,
        internal: SpotifyResult<T>,
        web: impl FnOnce() -> SpotifyResult<T>,
    ) -> SpotifyResult<T> {
        match internal {
            Ok(value) => Ok(value),
            Err(SpotifyError::RateLimited {
                status,
                retry_after_secs,
            }) => Err(SpotifyError::RateLimited {
                status,
                retry_after_secs,
            }),
            Err(err) => {
                if !self.web_api_allowed() {
                    eprintln!("spline: internal {label} failed ({err}); Web API fallback disabled");
                    return Err(err);
                }
                eprintln!("spline: internal {label} failed ({err}); using Web API fallback");
                web()
            }
        }
    }

    fn cached_liked_tracks(&self) -> Option<Vec<Track>> {
        let cache = self
            .internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (at, tracks) = cache.liked_tracks.as_ref()?;
        (at.elapsed() < LIBRARY_CACHE_TTL).then(|| tracks.clone())
    }

    fn saved_tracks_data(&self) -> SpotifyResult<Vec<Track>> {
        if self.prefer_internal() {
            if let Some(tracks) = self.cached_liked_tracks() {
                return Ok(tracks);
            }
            let stale = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .liked_tracks
                .as_ref()
                .map(|(_, tracks)| tracks.clone());
            let result = self.internal_or_web("liked songs", self.internal_saved_tracks(), || {
                self.api.saved_tracks()
            });
            match &result {
                Ok(tracks) => {
                    self.internal_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .liked_tracks = Some((Instant::now(), tracks.clone()));
                }
                Err(SpotifyError::RateLimited { .. }) => {
                    if let Some(stale) = stale {
                        return Ok(stale);
                    }
                }
                Err(_) => {}
            }
            return result;
        }
        self.api.saved_tracks()
    }

    fn playlists_data(&self, me_id: &str) -> SpotifyResult<Vec<Playlist>> {
        if self.prefer_internal() {
            if let Some((at, list)) = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .library_playlists
                .clone()
            {
                if at.elapsed() < LIBRARY_CACHE_TTL {
                    return Ok(list);
                }
            }
            let stale = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .library_playlists
                .as_ref()
                .map(|(_, list)| list.clone());
            let result = self.internal_or_web("playlists", self.internal_playlists(me_id), || {
                self.api.playlists(me_id)
            });
            match &result {
                Ok(list) => {
                    self.internal_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .library_playlists = Some((Instant::now(), list.clone()));
                }
                Err(SpotifyError::RateLimited { .. }) => {
                    if let Some(stale) = stale {
                        return Ok(stale);
                    }
                }
                Err(_) => {}
            }
            return result;
        }
        self.api.playlists(me_id)
    }

    fn saved_albums_data(&self) -> SpotifyResult<Vec<Album>> {
        if self.prefer_internal() {
            if let Some((at, list)) = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .library_albums
                .clone()
            {
                if at.elapsed() < LIBRARY_CACHE_TTL {
                    return Ok(list);
                }
            }
            let stale = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .library_albums
                .as_ref()
                .map(|(_, list)| list.clone());
            let result = self.internal_or_web("saved albums", self.internal_saved_albums(), || {
                self.api.saved_albums()
            });
            match &result {
                Ok(list) => {
                    self.internal_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .library_albums = Some((Instant::now(), list.clone()));
                }
                Err(SpotifyError::RateLimited { .. }) => {
                    if let Some(stale) = stale {
                        return Ok(stale);
                    }
                }
                Err(_) => {}
            }
            return result;
        }
        self.api.saved_albums()
    }

    fn followed_artists_data(&self, me_id: &str) -> SpotifyResult<Vec<Artist>> {
        if self.prefer_internal() {
            if let Some((at, list)) = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .library_artists
                .clone()
            {
                if at.elapsed() < LIBRARY_CACHE_TTL {
                    return Ok(list);
                }
            }
            let stale = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .library_artists
                .as_ref()
                .map(|(_, list)| list.clone());
            let result =
                self.internal_or_web("followed artists", self.internal_followed_artists(), || {
                    self.api.followed_artists()
                });
            match &result {
                Ok(list) => {
                    self.internal_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .library_artists = Some((Instant::now(), list.clone()));
                }
                Err(SpotifyError::RateLimited { .. }) => {
                    if let Some(stale) = stale {
                        return Ok(stale);
                    }
                }
                Err(_) => {}
            }
            return result;
        }
        let _ = me_id;
        self.api.followed_artists()
    }

    fn internal_home(&self) -> SpotifyResult<HomeData> {
        let variables = json!({
            "includeHomeChapterVideoCards": false,
            "homeEndUserIntegration": "INTEGRATION_WEB_PLAYER",
            "timeZone": "UTC",
            "sp_t": "",
            "facet": "",
            "sectionItemsLimit": 10,
            "includeEpisodeContentRatingsV2": true
        });
        let value =
            self.internal
                .persisted_query("home", variables, self.internal.has_user_access())?;
        Ok(internal_api::map_home(&value))
    }

    fn internal_playlist_details(&self, id: &str) -> SpotifyResult<PlaylistDetails> {
        let playlist_id = bare_id(id, "playlist");
        let uri = format!("spotify:playlist:{playlist_id}");
        if let Some((at, details)) = self
            .internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .playlist_details
            .get(&uri)
            .cloned()
        {
            if at.elapsed() < LIBRARY_CACHE_TTL {
                return Ok(details);
            }
        }
        let me_id = self.me_id().unwrap_or_default();
        let value = match self.internal_playlist_raw(playlist_id) {
            Ok(value) => value,
            Err(err) => {
                if internal_fallback_allowed(&err) {
                    if let Some(provider) = self.internal.session_provider() {
                        if let Some(details) =
                            provider.session_playlist_details(playlist_id, &me_id)
                        {
                            self.internal_cache
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .playlist_details
                                .insert(uri.clone(), (Instant::now(), details.clone()));
                            return Ok(details);
                        }
                    }
                }
                return Err(err);
            }
        };
        let Some(details) = internal_api::map_playlist_details(&value, playlist_id, &me_id) else {
            if let Some(provider) = self.internal.session_provider() {
                if let Some(details) = provider.session_playlist_details(playlist_id, &me_id) {
                    self.internal_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .playlist_details
                        .insert(uri, (Instant::now(), details.clone()));
                    return Ok(details);
                }
            }
            return Err(SpotifyError::Parse(
                "internal playlist details are empty".into(),
            ));
        };
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .playlist_details
            .insert(uri, (Instant::now(), details.clone()));
        Ok(details)
    }

    fn internal_track(&self, id: &str) -> SpotifyResult<Option<Track>> {
        let track_id = bare_id(id, "track");
        let uri = format!("spotify:track:{track_id}");
        if let Some((at, track)) = self
            .internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tracks
            .get(&uri)
            .cloned()
        {
            if at.elapsed() < LIBRARY_CACHE_TTL {
                return Ok(track);
            }
        }
        let value = match self.internal.persisted_query(
            "getTrack",
            json!({
                "uri": uri,
                "includeVideoAssociationItems": false,
                "includeMusicVideoPreviews": false
            }),
            self.internal.has_user_access(),
        ) {
            Ok(value) => value,
            Err(err) => {
                if internal_fallback_allowed(&err) {
                    if let Some(provider) = self.internal.session_provider() {
                        if let Some(track) = provider.session_track(track_id) {
                            self.internal_cache
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .tracks
                                .insert(uri, (Instant::now(), Some(track.clone())));
                            return Ok(Some(track));
                        }
                    }
                }
                return Err(err);
            }
        };
        let track = internal_api::map_track_details(&value);
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .tracks
            .insert(uri, (Instant::now(), track.clone()));
        Ok(track)
    }

    fn internal_album_details(&self, id: &str) -> SpotifyResult<AlbumDetails> {
        let album_id = bare_id(id, "album");
        let uri = format!("spotify:album:{album_id}");
        let result = self.internal.persisted_query(
            "getAlbum",
            json!({"uri": uri, "locale": "", "offset": 0, "limit": 50}),
            self.internal.has_user_access(),
        );
        match result {
            Ok(value) => {
                if let Some(details) = internal_api::map_album_details(&value) {
                    return Ok(details);
                }
                if let Some(provider) = self.internal.session_provider() {
                    if let Some(details) = provider.session_album_details(album_id) {
                        return Ok(details);
                    }
                }
                Err(SpotifyError::Parse(
                    "internal album details are empty".into(),
                ))
            }
            Err(err) => {
                if internal_fallback_allowed(&err) {
                    if let Some(provider) = self.internal.session_provider() {
                        if let Some(details) = provider.session_album_details(album_id) {
                            return Ok(details);
                        }
                    }
                }
                Err(err)
            }
        }
    }

    fn internal_artist_details(&self, id: &str) -> SpotifyResult<ArtistDetails> {
        let artist_id = bare_id(id, "artist");
        let uri = format!("spotify:artist:{artist_id}");
        let result = self.internal.persisted_query(
            "queryArtistOverview",
            json!({
                "uri": uri,
                "locale": "",
                "preReleaseV2": false,
                "includeMusicVideoPreviews": false
            }),
            self.internal.has_user_access(),
        );
        match result {
            Ok(value) => {
                if let Some(details) = internal_api::map_artist_details(&value) {
                    return Ok(details);
                }
                if let Some(provider) = self.internal.session_provider() {
                    if let Some(details) = provider.session_artist_details(artist_id) {
                        return Ok(details);
                    }
                }
                Err(SpotifyError::Parse(
                    "internal artist details are empty".into(),
                ))
            }
            Err(err) => {
                if internal_fallback_allowed(&err) {
                    if let Some(provider) = self.internal.session_provider() {
                        if let Some(details) = provider.session_artist_details(artist_id) {
                            return Ok(details);
                        }
                    }
                }
                Err(err)
            }
        }
    }

    fn internal_show_metadata(&self, id: &str) -> SpotifyResult<Show> {
        let show_id = bare_id(id, "show");
        let uri = format!("spotify:show:{show_id}");
        let result = self.internal.persisted_query(
            "queryShowMetadataV2",
            json!({
                "uri": uri,
                "includeContentCapabilityTrait": false,
                "includeEpisodeContentRatingsV2": true
            }),
            self.internal.has_user_access(),
        );
        match result {
            Ok(value) => internal_api::map_show_metadata(&value)
                .ok_or_else(|| SpotifyError::Parse("internal show metadata is empty".into())),
            Err(err) => Err(err),
        }
    }

    fn internal_show_episodes(
        &self,
        id: &str,
        offset: u32,
        limit: u32,
    ) -> SpotifyResult<ShowEpisodes> {
        let show_id = bare_id(id, "show");
        let effective = limit.clamp(1, 50);
        let uri = format!("spotify:show:{show_id}");
        let result = self.internal.persisted_query(
            "queryPodcastEpisodes",
            json!({
                "uri": uri,
                "offset": offset,
                "limit": effective,
                "includeEpisodeContentRatingsV2": true
            }),
            self.internal.has_user_access(),
        );
        match result {
            Ok(value) => internal_api::map_show_episodes_page(&value, show_id, offset, effective)
                .ok_or_else(|| SpotifyError::Parse("internal show episodes are empty".into())),
            Err(err) => {
                if internal_fallback_allowed(&err) {
                    if let Some(provider) = self.internal.session_provider() {
                        if let Some(details) = provider.session_show_details(show_id) {
                            let start = offset as usize;
                            let end = start.saturating_add(effective as usize);
                            let items = details
                                .episodes
                                .into_iter()
                                .skip(start)
                                .take(end.saturating_sub(start))
                                .collect();
                            let total = details.total_episodes;
                            let next_offset =
                                (offset + effective < total).then_some(offset + effective);
                            return Ok(ShowEpisodes {
                                show_id: show_id.to_string(),
                                items,
                                total,
                                offset,
                                limit: effective,
                                next_offset,
                            });
                        }
                    }
                }
                Err(err)
            }
        }
    }

    fn internal_show_details(&self, id: &str) -> SpotifyResult<ShowDetails> {
        let show_id = bare_id(id, "show");
        let show = match self.internal_show_metadata(show_id) {
            Ok(show) => show,
            Err(err) => {
                if internal_fallback_allowed(&err) {
                    if let Some(provider) = self.internal.session_provider() {
                        if let Some(details) = provider.session_show_details(show_id) {
                            return Ok(details);
                        }
                    }
                }
                return Err(err);
            }
        };
        let page = match self.internal_show_episodes(show_id, 0, 50) {
            Ok(page) => page,
            Err(err) => {
                if internal_fallback_allowed(&err) {
                    if let Some(provider) = self.internal.session_provider() {
                        if let Some(details) = provider.session_show_details(show_id) {
                            return Ok(details);
                        }
                    }
                }
                return Err(err);
            }
        };
        Ok(ShowDetails {
            show: Show {
                total_episodes: page.total,
                ..show
            },
            episodes: page.items,
            total_episodes: page.total,
            offset: page.offset,
            limit: page.limit,
            next_offset: page.next_offset,
            saved: None,
        })
    }

    fn internal_episode(&self, id: &str) -> SpotifyResult<EpisodeDetails> {
        let episode_id = bare_id(id, "episode");
        let uri = format!("spotify:episode:{episode_id}");
        let result = self.internal.persisted_query(
            "getEpisodeOrChapter",
            json!({"uri": uri, "includeEpisodeContentRatingsV2": true}),
            self.internal.has_user_access(),
        );
        match result {
            Ok(value) => {
                if let Some(details) = internal_api::map_episode_details(&value) {
                    return Ok(details);
                }
                if let Some(provider) = self.internal.session_provider() {
                    if let Some(details) = provider.session_episode(episode_id) {
                        return Ok(details);
                    }
                }
                Err(SpotifyError::Parse(
                    "internal episode details are empty".into(),
                ))
            }
            Err(err) => {
                if internal_fallback_allowed(&err) {
                    if let Some(provider) = self.internal.session_provider() {
                        if let Some(details) = provider.session_episode(episode_id) {
                            return Ok(details);
                        }
                    }
                }
                Err(err)
            }
        }
    }

    fn internal_audiobook(&self, id: &str) -> SpotifyResult<Audiobook> {
        let book_id = bare_id(id, "audiobook");
        let uri = format!("spotify:audiobook:{book_id}");
        let value =
            self.internal
                .persisted_query("getAudiobooksMetadata", json!({"uris": [uri]}), true)?;
        internal_api::map_audiobooks_metadata(&value, &uri)
            .ok_or_else(|| SpotifyError::Parse("internal audiobook metadata is empty".into()))
    }

    fn internal_audiobook_chapters(
        &self,
        id: &str,
        offset: u32,
        limit: u32,
    ) -> SpotifyResult<ChapterPage> {
        let book_id = bare_id(id, "audiobook");
        let effective = limit.clamp(1, 50);
        let uri = format!("spotify:audiobook:{book_id}");
        let value = self.internal.persisted_query(
            "queryBookChapters",
            json!({"uri": uri, "offset": offset, "limit": effective}),
            self.internal.has_user_access(),
        )?;
        internal_api::map_chapter_page(&value, book_id, offset, effective)
            .ok_or_else(|| SpotifyError::Parse("internal audiobook chapters are empty".into()))
    }

    fn internal_audiobook_details(&self, id: &str) -> SpotifyResult<AudiobookDetails> {
        let book_id = bare_id(id, "audiobook");
        let audiobook = self.internal_audiobook(book_id)?;
        let page = self.internal_audiobook_chapters(book_id, 0, 50)?;
        Ok(AudiobookDetails {
            audiobook: Audiobook {
                total_chapters: page.total,
                ..audiobook
            },
            chapters: page.items,
            total_chapters: page.total,
            offset: page.offset,
            limit: page.limit,
            next_offset: page.next_offset,
            saved: None,
        })
    }

    fn internal_saved_shows(&self) -> SpotifyResult<Vec<Show>> {
        self.fetch_library_v3_pages("Podcasts & Shows", internal_api::map_library_v3_shows)
    }

    fn internal_saved_audiobooks(&self) -> SpotifyResult<Vec<Audiobook>> {
        self.fetch_library_v3_pages("Audiobooks", internal_api::map_library_v3_audiobooks)
    }

    fn internal_library_mutate(&self, uri: &str, save: bool) -> SpotifyResult<()> {
        let label = if save {
            "addToLibrary"
        } else {
            "removeFromLibrary"
        };
        self.internal.persisted_query(
            label,
            json!({"libraryItemUris": [uri], "interactionId": null}),
            true,
        )?;
        Ok(())
    }

    fn internal_rootlist_change(&self, ops: Vec<Value>) -> SpotifyResult<()> {
        let username = self.internal_own_username().map_err(SpotifyError::Auth)?;
        let body = json!({
            "deltas": [{
                "ops": ops,
                "info": {"source": {"client": "WEBPLAYER"}}
            }],
            "wantResultingRevisions": false,
            "wantSyncResult": false,
            "nonces": []
        });
        let path = format!(
            "/playlist/v2/user/{}/rootlist/changes",
            encode_path_segment(&username)
        );
        self.internal.spclient_post_json(&path, &[], &body, true)?;
        Ok(())
    }

    fn internal_library_save_remove(&self, uri: &str, save: bool) -> SpotifyResult<()> {
        if let Some(playlist_id) = uri.strip_prefix("spotify:playlist:") {
            let full = format!("spotify:playlist:{}", bare_id(playlist_id, "playlist"));
            let ops = if save {
                vec![json!({
                    "kind": "ADD",
                    "add": {"addFirst": true, "items": [{"uri": full}]}
                })]
            } else {
                vec![json!({
                    "kind": "REM",
                    "rem": {"itemsAsKey": true, "items": [{"uri": full}]}
                })]
            };
            return self.internal_rootlist_change(ops);
        }
        self.internal_library_mutate(uri, save)
    }

    fn internal_playlist_changes(&self, id: &str, ops: Vec<Value>) -> SpotifyResult<()> {
        let playlist_id = bare_id(id, "playlist");
        let body = json!({
            "deltas": [{
                "ops": ops,
                "info": {"source": {"client": "WEBPLAYER"}}
            }],
            "wantResultingRevisions": false,
            "wantSyncResult": false,
            "nonces": []
        });
        let path = format!(
            "/playlist/v2/playlist/{}/changes",
            encode_path_segment(playlist_id)
        );
        self.internal.spclient_post_json(&path, &[], &body, true)?;
        Ok(())
    }

    fn internal_playlist_raw(&self, id: &str) -> SpotifyResult<Value> {
        const PAGE_LIMIT: u32 = 100;
        let playlist_id = bare_id(id, "playlist");
        let uri = format!("spotify:playlist:{playlist_id}");
        let mut merged: Option<Value> = None;
        let mut all_items: Vec<Value> = Vec::new();
        let mut total: Option<u64> = None;
        for page in 0..100u32 {
            let offset = page * PAGE_LIMIT;
            let value = self.internal.persisted_query(
                "fetchPlaylist",
                json!({
                    "uri": uri,
                    "offset": offset,
                    "limit": PAGE_LIMIT,
                    "enableWatchFeedEntrypoint": false,
                    "includeEpisodeContentRatingsV2": true
                }),
                self.internal.has_user_access(),
            )?;
            let pointer_items = value
                .pointer("/data/playlistV2/content/items")
                .or_else(|| value.pointer("/data/playlistV2/tracks/items"))
                .or_else(|| value.pointer("/data/playlistV2/items"))
                .or_else(|| value.pointer("/data/playlist/content/items"))
                .or_else(|| value.pointer("/data/playlist/tracks/items"))
                .or_else(|| value.pointer("/playlistV2/content/items"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let count = pointer_items.len();
            if total.is_none() {
                total = value
                    .pointer("/data/playlistV2/content/totalCount")
                    .or_else(|| value.pointer("/data/playlist/content/totalCount"))
                    .or_else(|| value.pointer("/playlistV2/content/totalCount"))
                    .or_else(|| value.pointer("/data/playlistV2/totalCount"))
                    .and_then(Value::as_u64);
            }
            all_items.extend(pointer_items);
            if merged.is_none() {
                merged = Some(value);
            }
            if count < PAGE_LIMIT as usize || total.is_some_and(|t| all_items.len() as u64 >= t) {
                break;
            }
        }
        let Some(mut merged) = merged else {
            return Err(SpotifyError::Parse(
                "internal playlist details are empty".into(),
            ));
        };
        let items_value = Value::Array(all_items);
        let root_path = if merged.pointer("/data/playlistV2").is_some() {
            Some("/data/playlistV2")
        } else if merged.pointer("/data/playlist").is_some() {
            Some("/data/playlist")
        } else if merged.pointer("/playlistV2").is_some() {
            Some("/playlistV2")
        } else {
            None
        };
        if let Some(root) = root_path.and_then(|path| merged.pointer_mut(path)) {
            if let Some(content) = root.get_mut("content").and_then(Value::as_object_mut) {
                content.insert("items".into(), items_value.clone());
            } else if let Some(tracks) = root.get_mut("tracks").and_then(Value::as_object_mut) {
                tracks.insert("items".into(), items_value.clone());
            } else if let Some(object) = root.as_object_mut() {
                object.insert("items".into(), items_value);
            }
        } else if let Some(data) = merged.get_mut("data").and_then(Value::as_object_mut) {
            data.insert("items".into(), items_value);
        } else if let Some(object) = merged.as_object_mut() {
            object.insert("items".into(), items_value);
        }
        Ok(merged)
    }

    fn internal_playlist_create(
        &self,
        me_id: &str,
        name: &str,
        description: Option<&str>,
    ) -> SpotifyResult<Playlist> {
        let mut values = serde_json::Map::new();
        values.insert("name".into(), Value::String(name.to_string()));
        if let Some(desc) = description.filter(|d| !d.is_empty()) {
            values.insert("description".into(), Value::String(desc.to_string()));
        }
        values.insert("formatAttributes".into(), json!([]));
        values.insert("pictureSize".into(), json!([]));
        let body = json!({
            "deltas": [{
                "ops": [{
                    "kind": "UPDATE_LIST_ATTRIBUTES",
                    "updateListAttributes": {
                        "newAttributes": {"values": values, "noValue": []}
                    }
                }],
                "info": {"source": {"client": "WEBPLAYER"}}
            }],
            "wantResultingRevisions": false,
            "wantSyncResult": false,
            "nonces": []
        });
        let value = self.internal.spclient_post_json(
            "/playlist/v2/playlist",
            &[("base-permission", "BLOCKED".into())],
            &body,
            true,
        )?;
        let uri = value
            .get("uri")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("spotify:playlist:"))
            .map(str::to_string)
            .ok_or_else(|| SpotifyError::Parse("playlist create returned no URI".into()))?;
        let id = uri
            .split(":playlist:")
            .nth(1)
            .map_or_else(String::new, str::to_string);
        let username = internal_api::user_username(me_id);
        let me = self.lock().me.clone();
        Ok(Playlist {
            id,
            uri,
            name: name.to_string(),
            description: description.filter(|d| !d.is_empty()).map(str::to_string),
            owner: UserRef {
                id: username.clone(),
                uri: format!("spotify:user:{username}"),
                name: me
                    .as_ref()
                    .map_or_else(|| username.clone(), |u| u.name.clone()),
                avatar: me.as_ref().map_or_else(String::new, |u| u.avatar.clone()),
            },
            cover: String::new(),
            track_count: 0,
            duration_ms: Some(0),
            is_owned: true,
            is_public: Some(false),
            is_external: None,
            is_liked: None,
            is_local_files: None,
        })
    }

    fn internal_playlist_update(&self, id: &str, patch: &PlaylistPatch) -> SpotifyResult<()> {
        let mut values = serde_json::Map::new();
        let mut no_value = Vec::new();
        if let Some(name) = patch.name.as_deref() {
            if name.trim().is_empty() {
                return Err(SpotifyError::Parse("playlist name cannot be empty".into()));
            }
            values.insert("name".into(), Value::String(name.to_string()));
        }
        if let Some(desc) = patch.description.as_deref() {
            if desc.trim().is_empty() {
                no_value.push("LIST_DESCRIPTION");
            } else {
                values.insert("description".into(), Value::String(desc.to_string()));
            }
        }
        if values.is_empty() && no_value.is_empty() {
            return Ok(());
        }
        values.insert("formatAttributes".into(), json!([]));
        values.insert("pictureSize".into(), json!([]));
        let ops = vec![json!({
            "kind": "UPDATE_LIST_ATTRIBUTES",
            "updateListAttributes": {
                "newAttributes": {"values": values, "noValue": no_value}
            }
        })];
        self.internal_playlist_changes(id, ops)
    }

    fn internal_playlist_add_tracks(&self, id: &str, uris: &[String]) -> SpotifyResult<()> {
        if uris.is_empty() {
            return Ok(());
        }
        let playlist_uri = format!("spotify:playlist:{}", bare_id(id, "playlist"));
        for chunk in uris.chunks(100) {
            self.internal.persisted_query(
                "addToPlaylist",
                json!({
                    "playlistUri": playlist_uri,
                    "playlistItemUris": chunk,
                    "newPosition": {
                        "moveType": "BOTTOM_OF_PLAYLIST",
                        "fromUid": null
                    },
                    "interactionId": null
                }),
                true,
            )?;
        }
        Ok(())
    }

    fn internal_playlist_remove_indices(&self, id: &str, indices: &[usize]) -> SpotifyResult<()> {
        if indices.is_empty() {
            return Ok(());
        }
        let raw = self.internal_playlist_raw(id)?;
        let uids = internal_api::playlist_item_uids(&raw);
        let mut selected = Vec::new();
        let mut seen = HashSet::new();
        for index in indices {
            if !seen.insert(*index) {
                continue;
            }
            let uid = uids
                .get(*index)
                .filter(|uid| !uid.is_empty())
                .ok_or_else(|| {
                    SpotifyError::Unsupported(format!(
                    "Playlist item {index} has no removable UID. Reload the playlist and retry."
                ))
                })?;
            selected.push(uid.clone());
        }
        let playlist_uri = format!("spotify:playlist:{}", bare_id(id, "playlist"));
        self.internal.persisted_query(
            "removeFromPlaylist",
            json!({"playlistUri": playlist_uri, "uids": selected}),
            true,
        )?;
        Ok(())
    }

    fn internal_playlist_reorder(&self, id: &str, from: usize, to: usize) -> SpotifyResult<()> {
        let raw = self.internal_playlist_raw(id)?;
        let uids = internal_api::playlist_item_uids(&raw);
        let from_uid = uids
            .get(from)
            .filter(|uid| !uid.is_empty())
            .ok_or_else(|| {
                SpotifyError::Unsupported(format!(
                    "Playlist item {from} has no movable UID. Reload the playlist and retry."
                ))
            })?;
        let to_uid = uids.get(to).filter(|uid| !uid.is_empty()).ok_or_else(|| {
            SpotifyError::Unsupported(format!(
                "Playlist target {to} has no movable UID. Reload the playlist and retry."
            ))
        })?;
        if from == to {
            return Ok(());
        }
        let moved = from_uid.clone();
        let new_position = if to == 0 && from > 0 {
            json!({"moveType": "TOP_OF_PLAYLIST", "fromUid": null})
        } else if from < to {
            json!({"moveType": "AFTER_UID", "fromUid": to_uid})
        } else {
            json!({"moveType": "BEFORE_UID", "fromUid": to_uid})
        };
        let playlist_uri = format!("spotify:playlist:{}", bare_id(id, "playlist"));
        self.internal.persisted_query(
            "moveItemsInPlaylist",
            json!({
                "playlistUri": playlist_uri,
                "uids": [moved],
                "newPosition": new_position
            }),
            true,
        )?;
        Ok(())
    }

    fn internal_playlist_set_cover(&self, id: &str, image: &[u8]) -> SpotifyResult<()> {
        let _ = crate::spotify::api::validate_playlist_cover(image)?;
        let upload_token = self.internal.upload_playlist_cover_image(image)?;
        let playlist_id = bare_id(id, "playlist");
        let response = self.internal.spclient_post_json(
            &format!(
                "/playlist/v2/playlist/{}/register-image",
                encode_path_segment(playlist_id)
            ),
            &[],
            &json!({"uploadToken": upload_token}),
            true,
        )?;
        let picture = response
            .get("picture")
            .or_else(|| response.get("image"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                SpotifyError::Parse("playlist image registration returned no picture".into())
            })?
            .to_string();
        let ops = vec![json!({
            "kind": "UPDATE_LIST_ATTRIBUTES",
            "updateListAttributes": {
                "newAttributes": {
                    "values": {
                        "picture": picture,
                        "formatAttributes": [],
                        "pictureSize": []
                    },
                    "noValue": []
                }
            }
        })];
        self.internal_playlist_changes(playlist_id, ops)
    }

    fn internal_playlist_set_visibility(&self, id: &str, public: bool) -> SpotifyResult<()> {
        let uri = format!("spotify:playlist:{}", bare_id(id, "playlist"));
        let ops = vec![json!({
            "kind": "UPDATE_ITEM_ATTRIBUTES",
            "updateItemAttributes": {
                "newAttributes": {
                    "values": {"public": public},
                    "noValue": []
                },
                "item": {"uri": uri}
            }
        })];
        self.internal_rootlist_change(ops)
    }

    fn internal_recently_played(&self) -> SpotifyResult<Vec<Track>> {
        let username = self.internal_own_username().map_err(SpotifyError::Auth)?;
        let path = format!(
            "/recently-played/v3/user/{}/recently-played",
            encode_path_segment(&username)
        );
        let value = self.internal.spclient_get_json(
            &path,
            &[
                ("format", "json".into()),
                ("offset", "0".into()),
                ("limit", "50".into()),
                ("filter", "default,collection-new-episodes".into()),
            ],
            true,
        )?;
        let rows = value
            .get("playContexts")
            .or_else(|| value.pointer("/data/playContexts"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut uris = Vec::new();
        let mut seen = HashSet::new();
        for row in rows {
            let uri = row
                .get("uri")
                .or_else(|| row.get("contextUri"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if uri.starts_with("spotify:track:") && seen.insert(uri.to_string()) {
                uris.push(uri.to_string());
            }
        }
        if uris.is_empty() {
            return Ok(Vec::new());
        }
        let lookup = self.internal.persisted_query(
            "fetchEntitiesForRecentlyPlayed",
            json!({"uris": uris}),
            self.internal.has_user_access(),
        )?;
        Ok(internal_api::map_lookup_tracks(&lookup)
            .into_iter()
            .flatten()
            .collect())
    }

    fn internal_devices(&self) -> SpotifyResult<Vec<Device>> {
        let value = self
            .internal
            .spclient_get_json("/connect-state/v1/cluster", &[], true)?;
        let active_id = value
            .get("active_device_id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let mut devices = Vec::new();
        if let Some(map) = value.get("devices").and_then(Value::as_object) {
            for (id, device) in map {
                let name = device
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .unwrap_or(id);
                let kind = match device
                    .get("device_type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                {
                    "COMPUTER" => "Computer",
                    "SMARTPHONE" => "Smartphone",
                    "SPEAKER" => "Speaker",
                    "TV" => "TV",
                    "GAME_CONSOLE" => "GameConsole",
                    "CAST_AUDIO" => "CastAudio",
                    "AUDIO_DONGLE" => "AudioDongle",
                    "AUTOMOBILE" => "Automobile",
                    _ => "Unknown",
                };
                let volume_percent = device
                    .get("volume")
                    .and_then(Value::as_u64)
                    .map(|value| u8::try_from((value.saturating_mul(100)) / 65_535).unwrap_or(100));
                devices.push(Device {
                    id: id.clone(),
                    name: name.to_string(),
                    kind: kind.to_string(),
                    active: *id == active_id,
                    volume_percent,
                    is_private_session: device.get("is_private_session").and_then(Value::as_bool),
                    is_restricted: device.get("is_restricted").and_then(Value::as_bool),
                });
            }
        }
        #[cfg(feature = "streaming")]
        if let Some(engine) = self.engine.as_ref() {
            let id = engine.device_id();
            if !devices.iter().any(|device| device.id == id) {
                let status = engine.status();
                let volume = status
                    .volume
                    .map(|value| u8::try_from((u32::from(value) * 100) / 65_535).unwrap_or(100));
                devices.push(Device {
                    id,
                    name: self.config.device_name.clone(),
                    kind: "Computer".into(),
                    active: active_id.is_empty(),
                    volume_percent: volume,
                    is_private_session: Some(false),
                    is_restricted: Some(false),
                });
            }
        }
        Ok(devices)
    }

    fn empty_library_state(&self) -> LibraryData {
        let me = self.lock().me.clone();
        let owner = me.map_or_else(
            || UserRef {
                id: String::new(),
                uri: String::new(),
                name: String::new(),
                avatar: String::new(),
            },
            |u| UserRef {
                id: u.id,
                uri: u.uri,
                name: u.name,
                avatar: u.avatar,
            },
        );
        LibraryData {
            liked: Playlist {
                id: "liked".into(),
                uri: "spotify:collection:tracks".into(),
                name: "Liked Songs".into(),
                description: None,
                owner,
                cover: String::new(),
                track_count: 0,
                duration_ms: Some(0),
                is_owned: true,
                is_public: None,
                is_external: None,
                is_liked: Some(true),
                is_local_files: None,
            },
            playlists: vec![],
            albums: vec![],
            artists: vec![],
            local_files: Some(vec![]),
        }
    }

    fn fetch_internal_profile_json(&self, username: &str) -> SpotifyResult<Value> {
        let path = format!(
            "/user-profile-view/v3/profile/{}",
            encode_path_segment(username)
        );
        self.internal.spclient_get_json(
            &path,
            &[
                ("playlist_limit", "10".into()),
                ("artist_limit", "10".into()),
                ("episode_limit", "10".into()),
                ("market", "from_token".into()),
            ],
            false,
        )
    }

    fn internal_own_username(&self) -> BackendResult<String> {
        if let Some(name) = self.internal.session_username() {
            return Ok(name);
        }
        let value = map_err(
            self.internal
                .persisted_query("profileAttributes", json!({}), true),
        )?;
        value
            .pointer("/data/me/profile/username")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .or_else(|| {
                value
                    .pointer("/data/me/profile/uri")
                    .and_then(Value::as_str)
                    .map(internal_api::user_username)
                    .filter(|name| !name.is_empty())
            })
            .ok_or_else(|| "Spotify profile has no username".into())
    }

    fn resolve_track_artist_uri(&self, track_uri: &str) -> Option<String> {
        if self.is_authed() {
            if let Some(id) = crate::spotify::api::track_id_from_uri(track_uri) {
                if let Ok(Some(track)) = self.track_by_id(id) {
                    if let Some(first) = track.artists.first() {
                        return Some(first.uri.clone());
                    }
                }
            }
        }
        let value = self
            .internal
            .persisted_query(
                "getTrack",
                json!({
                    "uri": track_uri,
                    "includeVideoAssociationItems": false,
                    "includeMusicVideoPreviews": false
                }),
                false,
            )
            .ok()?;
        value
            .pointer("/data/trackUnion/artists/items/0/uri")
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    fn track_id_arg<'a>(id: &'a str, uri: &'a str) -> &'a str {
        if id.is_empty() {
            bare_id(uri, "track")
        } else {
            bare_id(id, "track")
        }
    }

    #[cfg(feature = "streaming")]
    fn resolve_context_tracks(&self, uri: &str) -> Result<(Vec<Track>, String), SpotifyError> {
        if uri == "spotify:collection:tracks"
            || uri == "spotify:liked"
            || uri == "spotify:collection:liked"
        {
            let tracks = self.saved_tracks_data()?;
            if tracks.is_empty() {
                return Err(SpotifyError::Unsupported("No liked songs to play".into()));
            }
            return Ok((tracks, "Liked Songs".into()));
        }
        if let Some(id) = uri.strip_prefix("spotify:playlist:") {
            let details = self.playlist_details_data(id)?;
            if details.track_list.is_empty() {
                return Err(SpotifyError::Unsupported(
                    "This playlist has no tracks to play".into(),
                ));
            }
            return Ok((details.track_list, details.playlist.name));
        }
        if let Some(id) = uri.strip_prefix("spotify:album:") {
            let album_id = bare_id(id, "album");
            let details = if self.prefer_internal() {
                self.internal_album_details(album_id)?
            } else {
                self.api.album_details(album_id)?
            };
            if details.track_list.is_empty() {
                return Err(SpotifyError::Unsupported(
                    "This album has no tracks to play".into(),
                ));
            }
            return Ok((details.track_list, details.album.name));
        }
        if let Some(id) = uri.strip_prefix("spotify:artist:") {
            let artist_id = bare_id(id, "artist");
            let details = if self.prefer_internal() {
                self.internal_artist_details(artist_id)?
            } else {
                self.api.artist_details(artist_id)?
            };
            if details.popular_tracks.is_empty() {
                return Err(SpotifyError::Unsupported(
                    "This artist has no playable tracks".into(),
                ));
            }
            return Ok((details.popular_tracks, details.artist.name));
        }
        if let Some(id) = uri.strip_prefix("spotify:show:") {
            let show_id = bare_id(id, "show");
            let details = if self.prefer_internal() {
                self.internal_show_details(show_id)?
            } else {
                self.api.show_details(show_id)?
            };
            let tracks: Vec<Track> = details.episodes.iter().map(episode_to_track).collect();
            if tracks.is_empty() {
                return Err(SpotifyError::Unsupported(
                    "This show has no episodes to play".into(),
                ));
            }
            return Ok((tracks, details.show.name));
        }
        if let Some(id) = uri.strip_prefix("spotify:audiobook:") {
            let book_id = bare_id(id, "audiobook");
            let details = if self.prefer_internal() {
                self.internal_audiobook_details(book_id)?
            } else {
                self.api.audiobook_details(book_id)?
            };
            let tracks: Vec<Track> = details.chapters.iter().map(chapter_to_track).collect();
            if tracks.is_empty() {
                return Err(SpotifyError::Unsupported(
                    "This audiobook has no chapters to play".into(),
                ));
            }
            return Ok((tracks, details.audiobook.name));
        }
        Err(SpotifyError::Unsupported(format!(
            "Unsupported playback context: {uri}"
        )))
    }

    #[cfg(feature = "streaming")]
    fn single_track_placeholder(&self, uri: &str) -> Track {
        self.lock()
            .track_cache
            .get(uri)
            .cloned()
            .unwrap_or_else(|| placeholder_track_for_uri(uri))
    }

    #[cfg(feature = "streaming")]
    fn cached_context_name(&self, uri: &str) -> String {
        let st = self.lock();
        if let Some(name) = st.context_names.get(uri) {
            return name.clone();
        }
        if let Some(context) = st.player.context.as_ref() {
            if context.uri == uri && !context.name.is_empty() {
                return context.name.clone();
            }
        }
        if st.queue.context_uri == uri && !st.queue.context_name.is_empty() {
            return st.queue.context_name.clone();
        }
        String::new()
    }

    #[cfg(feature = "streaming")]
    fn resolve_local_play_plan(
        &self,
        uri: &str,
        context: Option<&str>,
    ) -> BackendResult<LocalPlayPlan> {
        fn is_liked(uri: &str) -> bool {
            uri == "spotify:collection:tracks"
                || uri == "spotify:liked"
                || uri == "spotify:collection:liked"
        }
        fn is_context(uri: &str) -> bool {
            uri.starts_with("spotify:playlist:")
                || uri.starts_with("spotify:album:")
                || uri.starts_with("spotify:artist:")
                || uri.starts_with("spotify:show:")
                || uri.starts_with("spotify:audiobook:")
        }
        fn tracks_plan(
            context_uri: String,
            context_name: String,
            tracks: Vec<Track>,
            start_index: usize,
        ) -> LocalPlayPlan {
            let current_track = tracks.get(start_index).cloned();
            LocalPlayPlan {
                context_uri,
                context_name,
                tracks,
                start_index,
                current_track,
                load: LocalPlayLoad::Tracks {
                    uris: Vec::new(),
                    start_index,
                },
            }
        }
        let normalized = if uri.starts_with("spotify:") {
            uri.to_string()
        } else {
            normalize_track_uri(uri)
        };
        if is_liked(&normalized) {
            let (tracks, name) = self
                .resolve_context_tracks(&normalized)
                .map_err(|err| err.to_string())?;
            let mut plan = tracks_plan(normalized.clone(), name, tracks, 0);
            if let LocalPlayLoad::Tracks { uris, .. } = &mut plan.load {
                *uris = plan.tracks.iter().map(|track| track.uri.clone()).collect();
            }
            return Ok(plan);
        }
        if is_context(&normalized) {
            let name = self.cached_context_name(&normalized);
            return Ok(LocalPlayPlan {
                context_uri: normalized.clone(),
                context_name: name,
                tracks: Vec::new(),
                start_index: 0,
                current_track: None,
                load: LocalPlayLoad::Context {
                    context_uri: normalized,
                    playing_uri: None,
                },
            });
        }
        let is_item = normalized.starts_with("spotify:track:")
            || normalized.starts_with("spotify:episode:")
            || normalized.starts_with("spotify:chapter:");
        if !is_item {
            return Err(format!("Unsupported playback URI: {uri}"));
        }
        let context = context.map(str::trim).filter(|c| !c.is_empty());
        if let Some(ctx) = context {
            if is_liked(ctx) {
                if let Ok((tracks, name)) = self.resolve_context_tracks(ctx) {
                    if let Some(start_index) =
                        tracks.iter().position(|track| track.uri == normalized)
                    {
                        let mut plan = tracks_plan(ctx.to_string(), name, tracks, start_index);
                        if let LocalPlayLoad::Tracks { uris, .. } = &mut plan.load {
                            *uris = plan.tracks.iter().map(|track| track.uri.clone()).collect();
                        }
                        return Ok(plan);
                    }
                }
            } else if is_context(ctx) {
                let track = self.single_track_placeholder(&normalized);
                let name = self.cached_context_name(ctx);
                return Ok(LocalPlayPlan {
                    context_uri: ctx.to_string(),
                    context_name: name,
                    tracks: Vec::new(),
                    start_index: 0,
                    current_track: Some(track),
                    load: LocalPlayLoad::Context {
                        context_uri: ctx.to_string(),
                        playing_uri: Some(normalized.clone()),
                    },
                });
            } else if let Ok((tracks, name)) = self.resolve_context_tracks(ctx) {
                if let Some(start_index) = tracks.iter().position(|track| track.uri == normalized) {
                    let mut plan = tracks_plan(ctx.to_string(), name, tracks, start_index);
                    if let LocalPlayLoad::Tracks { uris, .. } = &mut plan.load {
                        *uris = plan.tracks.iter().map(|track| track.uri.clone()).collect();
                    }
                    return Ok(plan);
                }
            }
        }
        let track = self.single_track_placeholder(&normalized);
        Ok(LocalPlayPlan {
            context_uri: context.unwrap_or(&normalized).to_string(),
            context_name: String::new(),
            tracks: vec![track.clone()],
            start_index: 0,
            current_track: Some(track),
            load: LocalPlayLoad::Tracks {
                uris: vec![normalized],
                start_index: 0,
            },
        })
    }

    #[cfg(feature = "streaming")]
    fn apply_local_play_plan(&mut self, plan: LocalPlayPlan) {
        let mut st = self.lock();
        for track in &plan.tracks {
            st.track_cache.insert(track.uri.clone(), track.clone());
        }
        if let Some(track) = plan.current_track.as_ref() {
            st.track_cache.insert(track.uri.clone(), track.clone());
        }
        st.player.paused = false;
        st.player.buffering = false;
        st.player.progress_ms = 0;
        st.player.context = Some(PlaybackContext {
            uri: plan.context_uri.clone(),
            name: plan.context_name.clone(),
            kind: context_kind(&plan.context_uri),
        });
        match &plan.load {
            LocalPlayLoad::Tracks { .. } => {
                st.player.loading = false;
                let start_index = plan.start_index.min(plan.tracks.len().saturating_sub(1));
                let current_track = plan
                    .current_track
                    .clone()
                    .or_else(|| plan.tracks.get(start_index).cloned());
                if let Some(track) = current_track.as_ref() {
                    st.player.track = Some(track.clone());
                    st.player.duration_ms = track.duration_ms;
                }
                let entry = |index: usize, track: &Track| {
                    QueueEntry::new(
                        format!("queue-{index}-{}", track.id),
                        track.clone(),
                        PROVIDER_CONTEXT,
                    )
                };
                let current = current_track
                    .as_ref()
                    .map(|track| entry(start_index, track));
                let previous: Vec<QueueEntry> = plan.tracks[..start_index]
                    .iter()
                    .enumerate()
                    .rev()
                    .take(20)
                    .map(|(index, track)| entry(index, track))
                    .collect();
                let next: Vec<QueueEntry> = plan.tracks[start_index.saturating_add(1)..]
                    .iter()
                    .enumerate()
                    .map(|(offset, track)| entry(start_index + 1 + offset, track))
                    .collect();
                st.queue_overlay.loading = false;
                st.queue_overlay.seed(
                    current,
                    previous,
                    next,
                    plan.context_uri.clone(),
                    plan.context_name.clone(),
                );
                st.queue = st.queue_overlay.to_queue_state(true);
                st.queue_valid = true;
                st.last_queue_poll = Some(Instant::now());
            }
            LocalPlayLoad::Context { context_uri, .. } => {
                st.player.loading = plan.current_track.is_none();
                if let Some(track) = plan.current_track.as_ref() {
                    st.player.track = Some(track.clone());
                    st.player.duration_ms = track.duration_ms;
                } else {
                    st.player.track = None;
                    st.player.duration_ms = 0;
                }
                st.queue_overlay.reset_for_context(context_uri.clone());
                st.queue_overlay.context_name = plan.context_name.clone();
                st.queue_overlay.current = plan.current_track.as_ref().map(|track| {
                    QueueEntry::new(
                        format!("queue-current-{}", track.id),
                        track.clone(),
                        PROVIDER_CONTEXT,
                    )
                });
                st.queue_overlay.previous.clear();
                st.queue_overlay.next.clear();
                st.queue_overlay.loading = true;
                st.queue = st.queue_overlay.to_queue_state(true);
                st.queue_valid = true;
                st.last_queue_poll = Some(Instant::now());
            }
        }
    }

    #[cfg(feature = "streaming")]
    fn fail_context_fallback(&mut self, message: String) -> bool {
        eprintln!("spline: playback: playback failure: {message}");
        self.context_fallback = None;
        let mut st = self.lock();
        st.player.loading = false;
        st.player.buffering = false;
        st.player.paused = true;
        st.last_playback_error = Some(message);
        true
    }

    /// Retry a deferred liked-songs play after the internal rate-limit
    /// countdown finishes. The error text never contains rate-limit wording.
    #[cfg(feature = "streaming")]
    fn maybe_retry_pending_liked(&mut self) -> bool {
        let Some(mut pending) = self.pending_liked_play.clone() else {
            return false;
        };
        if let Some(after) = pending.resolve_after {
            if Instant::now() < after {
                return false;
            }
            let wait = self.internal.begin_manual_retry_all();
            if wait > 0 {
                pending.resolve_after = Some(Instant::now() + Duration::from_secs(wait));
                self.pending_liked_play = Some(pending);
                return false;
            }
            pending.resolve_after = None;
        }
        let uri = pending.uri.clone();
        self.pending_liked_play = None;
        match self.play_uri(&uri, None) {
            Ok(()) => {
                if self.pending_liked_play.is_some() {
                    return true;
                }
                self.lock().last_playback_error = None;
                true
            }
            Err(err) => {
                let message = context_failure_message(&err);
                let mut st = self.lock();
                st.player.loading = false;
                st.player.buffering = false;
                st.player.paused = true;
                st.last_playback_error = Some(message);
                true
            }
        }
    }

    /// Retry once with an explicit Web API track list when a Connect context
    /// load fails, reports Unavailable, or stalls before loading. The second
    /// failure clears the loading state and keeps the real error for the UI.
    #[cfg(feature = "streaming")]
    fn maybe_retry_context_fallback(&mut self) -> bool {
        let Some(mut pending) = self.context_fallback.clone() else {
            return false;
        };
        if let Some(after) = pending.resolve_after {
            if Instant::now() < after {
                return false;
            }
            let mut wait = Duration::ZERO;
            let mut gates = vec![self.api.rate_limit_gate()];
            gates.extend(self.internal.rate_limit_gates());
            for gate in gates {
                if gate.is_hold() {
                    if let Err(SpotifyError::RateLimited {
                        retry_after_secs, ..
                    }) = gate.begin_manual_retry()
                    {
                        wait = wait.max(Duration::from_secs(retry_after_secs.max(1)));
                    }
                }
            }
            if wait > Duration::ZERO {
                pending.resolve_after = Some(Instant::now() + wait);
                self.context_fallback = Some(pending);
                return false;
            }
            pending.resolve_after = None;
            self.context_fallback = Some(pending.clone());
        }
        let Some(engine) = self.engine.as_ref() else {
            self.context_fallback = None;
            return false;
        };
        let status = engine.status();
        let event = status.last_event.as_deref();
        let after_arm = status.seq > pending.armed_seq;
        if after_arm && event == Some("playing") {
            eprintln!(
                "spline: playback: context playback started context={} after_fallback={}",
                pending.context_uri, pending.retrying
            );
            self.context_fallback = None;
            return false;
        }
        let command_failed = status
            .last_command_error
            .as_deref()
            .is_some_and(|err| err.starts_with("engine play_context"));
        let failure =
            if after_arm && event == Some("unavailable") {
                Some(status.error.clone().unwrap_or_else(|| {
                    "the Spotify player reported the track as unavailable".into()
                }))
            } else if command_failed {
                Some(
                    status
                        .last_command_error
                        .clone()
                        .unwrap_or_else(|| "the Spotify Connect load command failed".into()),
                )
            } else if pending.started_at.elapsed() >= CONTEXT_FALLBACK_TIMEOUT
                && !(after_arm && event == Some("paused"))
            {
                Some(
                    status
                        .last_log
                        .clone()
                        .unwrap_or_else(|| "timed out loading the Spotify context".into()),
                )
            } else {
                None
            };
        let Some(detail) = failure else {
            return false;
        };
        if pending.retrying {
            eprintln!(
                "spline: playback: fallback play_queue failed context={} detail={detail}",
                pending.context_uri
            );
            let message = context_failure_message(&detail);
            return self.fail_context_fallback(message);
        }
        eprintln!(
            "spline: playback: context load failed context={} item={:?} detail={detail}; retrying with resolved tracks",
            pending.context_uri, pending.item_uri
        );
        let item_uri = pending.item_uri.clone();
        let (tracks, context_name) = match self.resolve_context_tracks(&pending.context_uri) {
            Ok((tracks, name)) => (tracks, name),
            Err(SpotifyError::RateLimited {
                retry_after_secs, ..
            }) => {
                let wait = Duration::from_secs(retry_after_secs.max(1));
                let mut deferred = pending.clone();
                deferred.resolve_after = Some(Instant::now() + wait);
                self.context_fallback = Some(deferred);
                let message = context_failure_message(&detail);
                {
                    let mut st = self.lock();
                    st.player.loading = false;
                    st.player.buffering = false;
                    st.player.paused = true;
                    st.last_playback_error = Some(message);
                }
                eprintln!(
                    "spline: playback: context fallback deferred for rate-limit hold retry_after={retry_after_secs}s context={}",
                    pending.context_uri
                );
                return true;
            }
            Err(err) => {
                let err_text = err.to_string();
                if let Some(item) = item_uri.as_deref() {
                    eprintln!(
                        "spline: playback: context resolve failed ({err_text}); retrying single track {item}"
                    );
                    let track = self.single_track_placeholder(item);
                    (vec![track], self.cached_context_name(&pending.context_uri))
                } else {
                    let message =
                        context_failure_message(&format!("{detail} (context list: {err_text})"));
                    eprintln!(
                        "spline: playback: context fallback could not resolve tracks: {err_text}"
                    );
                    return self.fail_context_fallback(message);
                }
            }
        };
        if tracks.is_empty() {
            let message = context_failure_message(&format!("{detail} (context list is empty)"));
            return self.fail_context_fallback(message);
        }
        let start_index = item_uri
            .as_deref()
            .and_then(|uri| tracks.iter().position(|track| track.uri == uri))
            .unwrap_or(0);
        let uris: Vec<String> = tracks.iter().map(|track| track.uri.clone()).collect();
        let current_track = tracks.get(start_index).cloned();
        let track_count = tracks.len();
        let plan = LocalPlayPlan {
            context_uri: pending.context_uri.clone(),
            context_name,
            tracks,
            start_index,
            current_track,
            load: LocalPlayLoad::Tracks {
                uris: uris.clone(),
                start_index,
            },
        };
        self.apply_local_play_plan(plan);
        let result = self
            .engine
            .as_ref()
            .map(|engine| engine.play_queue(uris.clone(), start_index, true));
        match result {
            Some(Ok(())) => {
                let armed_seq = self.engine.as_ref().map_or(0, |engine| {
                    engine.clear_error();
                    engine.status().seq
                });
                self.lock().last_playback_error = None;
                eprintln!(
                    "spline: playback: fallback play_queue queued context={} start_index={start_index} tracks={track_count} item={item_uri:?}",
                    pending.context_uri
                );
                self.context_fallback = Some(PendingContextFallback {
                    context_uri: pending.context_uri,
                    item_uri,
                    armed_seq,
                    started_at: Instant::now(),
                    retrying: true,
                    resolve_after: None,
                });
                true
            }
            Some(Err(err)) => {
                let message = context_failure_message(&format!(
                    "{detail} (fallback play_queue failed: {err})"
                ));
                self.fail_context_fallback(message)
            }
            None => {
                let message = context_failure_message(&detail);
                self.fail_context_fallback(message)
            }
        }
    }
}

fn internal_fallback_allowed(err: &SpotifyError) -> bool {
    !matches!(err, SpotifyError::RateLimited { .. })
}

fn sanitize_playback_error(error: Option<String>) -> Option<String> {
    error.map(|message| {
        if message.to_ascii_lowercase().contains("rate limit") {
            "Spotify is not ready yet. Spline will retry shortly.".into()
        } else {
            message
        }
    })
}

#[cfg(feature = "streaming")]
fn context_failure_message(detail: &str) -> String {
    let trimmed = detail.trim();
    if trimmed.is_empty() {
        "Spotify could not play this track. Check the connection and the audio output device."
            .into()
    } else if trimmed.starts_with("Spotify could not play") {
        trimmed.to_string()
    } else {
        format!("Spotify could not play this track: {trimmed}")
    }
}

#[cfg(feature = "streaming")]
fn is_placeholder_context(uri: &str) -> bool {
    matches!(
        uri,
        "" | "-" | "spotify:webapi" | "spotify:web-api" | "spotify:unknown"
    ) || uri.starts_with("spotify:webapi:")
}

#[cfg(feature = "streaming")]
fn is_liked_uri(uri: &str) -> bool {
    matches!(
        uri,
        "spotify:collection:tracks" | "spotify:liked" | "spotify:collection:liked"
    )
}

fn normalize_track_uri(input: &str) -> String {
    let trimmed = input.trim();
    format!("spotify:track:{}", bare_id(trimmed, "track"))
}

#[cfg(feature = "streaming")]
fn context_kind(uri: &str) -> String {
    if uri == "spotify:collection:tracks" {
        return "playlist".into();
    }
    uri.split(':')
        .nth(1)
        .filter(|kind| !kind.is_empty())
        .unwrap_or("context")
        .to_string()
}

#[cfg(feature = "streaming")]
fn placeholder_track_for_uri(uri: &str) -> Track {
    let id = uri.rsplit(':').next().unwrap_or(uri).to_string();
    Track {
        id,
        uri: uri.to_string(),
        name: String::new(),
        artists: Vec::new(),
        album: TrackAlbum {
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

#[cfg(feature = "streaming")]
fn snapshot_queue_entry(
    st: &BackendState,
    entry: &crate::spotify::streaming::EngineQueueTrack,
    queue_id: String,
) -> QueueEntry {
    let track = st
        .track_cache
        .get(&entry.uri)
        .cloned()
        .or_else(|| {
            st.player
                .track
                .as_ref()
                .filter(|track| track.uri == entry.uri)
                .cloned()
        })
        .unwrap_or_else(|| placeholder_track_for_uri(&entry.uri));
    let provider = if entry.provider.is_empty() {
        PROVIDER_CONTEXT.to_string()
    } else {
        entry.provider.clone()
    };
    QueueEntry::new(queue_id, track, provider)
}

#[cfg(feature = "streaming")]
fn episode_to_track(episode: &Episode) -> Track {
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

#[cfg(feature = "streaming")]
fn chapter_to_track(chapter: &Chapter) -> Track {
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

fn normalize_artist_uri(input: &str) -> String {
    let trimmed = input.trim();
    format!("spotify:artist:{}", bare_id(trimmed, "artist"))
}

fn normalize_playlist_uri(input: &str) -> String {
    let trimmed = input.trim();
    format!("spotify:playlist:{}", bare_id(trimmed, "playlist"))
}

fn encode_path_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let keep = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if keep {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn queue_differs(a: &QueueState, b: &QueueState) -> bool {
    let cur_a = a.current.as_ref().map(|i| i.track.uri.as_str());
    let cur_b = b.current.as_ref().map(|i| i.track.uri.as_str());
    if cur_a != cur_b || a.next.len() != b.next.len() {
        return true;
    }
    a.next
        .iter()
        .zip(b.next.iter())
        .any(|(x, y)| x.track.uri != y.track.uri)
}

fn default_store_path() -> PathBuf {
    if let Ok(path) = std::env::var("SPLINE_SPOTIFY_STORE") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .ok()
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|home| PathBuf::from(home).join(".config"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("spline").join("secure-store.json")
}

fn default_secret_store() -> Arc<dyn SecretStore> {
    match FileSecretStore::open(&default_store_path()) {
        Ok(store) => Arc::new(store),
        Err(_) => match FileSecretStore::open(std::path::Path::new("spline-secrets.json")) {
            Ok(store) => Arc::new(store),
            Err(_) => Arc::new(MemorySecretStore::default()),
        },
    }
}

fn map_err<T>(result: SpotifyResult<T>) -> BackendResult<T> {
    result.map_err(|err| err.to_string())
}

impl Default for RealBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend for RealBackend {
    fn player_state(&self) -> PlaybackState {
        let mut player = self.lock().player.clone();
        if player
            .track
            .as_ref()
            .is_some_and(|t| t.uri.starts_with("file://"))
        {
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
        if self.current_is_local() {
            self.local_audio.resume();
            self.lock().player.paused = false;
            return Ok(());
        }
        #[cfg(feature = "streaming")]
        if self.engine_running() {
            if let Some(engine) = self.engine.as_ref() {
                map_err(engine.resume())?;
            }
            self.lock().player.paused = false;
            return Ok(());
        }
        if !self.web_api_allowed() {
            self.require_authed().map_err(|e| e.to_string())?;
            #[cfg(feature = "streaming")]
            {
                self.ensure_streaming_engine()?;
                if let Some(engine) = self.engine.as_ref() {
                    map_err(engine.resume())?;
                }
                self.lock().player.paused = false;
                return Ok(());
            }
            #[cfg(not(feature = "streaming"))]
            {
                return Err(
                    "The Spline Spotify player is not available. Enable streaming playback and sign in with Spotify."
                        .into(),
                );
            }
        }
        let device = self.target_device();
        map_err(self.api.player_play(device.as_deref(), None))?;
        self.lock().player.paused = false;
        Ok(())
    }

    fn pause(&mut self) -> BackendResult<()> {
        if self.current_is_local() {
            self.local_audio.pause();
            self.lock().player.paused = true;
            return Ok(());
        }
        #[cfg(feature = "streaming")]
        if self.engine_running() {
            if let Some(engine) = self.engine.as_ref() {
                map_err(engine.pause())?;
            }
            self.lock().player.paused = true;
            return Ok(());
        }
        if !self.web_api_allowed() {
            self.lock().player.paused = true;
            return Ok(());
        }
        let device = self.target_device();
        map_err(self.api.player_pause(device.as_deref()))?;
        self.lock().player.paused = true;
        Ok(())
    }

    fn toggle_play(&mut self) -> BackendResult<()> {
        if self.lock().player.paused {
            self.play()
        } else {
            self.pause()
        }
    }

    fn next(&mut self) -> BackendResult<()> {
        #[cfg(feature = "streaming")]
        {
            self.context_fallback = None;
        }
        if self.current_is_local() {
            return Err("Local files play one track at a time".into());
        }
        if self.engine_running() {
            let effect = {
                let mut st = self.lock();
                if st.queue_overlay.seeded {
                    let effect = st.queue_overlay.advance_next();
                    st.queue = st.queue_overlay.to_queue_state(true);
                    effect
                } else {
                    QueueEffect::default()
                }
            };
            if effect.changed {
                self.apply_queue_effect(effect)?;
                self.lock().player.progress_ms = 0;
                return Ok(());
            }
            #[cfg(feature = "streaming")]
            if self.engine_running() {
                if let Some(engine) = self.engine.as_ref() {
                    map_err(engine.next())?;
                }
                self.lock().player.progress_ms = 0;
                return Ok(());
            }
        }
        if !self.web_api_allowed() {
            return Err("The Spline Spotify player is not running. Start a track first.".into());
        }
        let device = self.target_device();
        map_err(self.api.player_next(device.as_deref()))?;
        self.lock().player.progress_ms = 0;
        Ok(())
    }

    fn back(&mut self) -> BackendResult<()> {
        #[cfg(feature = "streaming")]
        {
            self.context_fallback = None;
        }
        if self.current_is_local() {
            self.local_audio.seek(0)?;
            self.lock().player.progress_ms = 0;
            return Ok(());
        }
        if self.engine_running() && self.lock().player.progress_ms < 3000 {
            let effect = {
                let mut st = self.lock();
                if st.queue_overlay.seeded {
                    let effect = st.queue_overlay.go_back();
                    st.queue = st.queue_overlay.to_queue_state(true);
                    effect
                } else {
                    QueueEffect::default()
                }
            };
            if effect.changed {
                self.apply_queue_effect(effect)?;
                self.lock().player.progress_ms = 0;
                return Ok(());
            }
        }
        #[cfg(feature = "streaming")]
        if self.engine_running() {
            if let Some(engine) = self.engine.as_ref() {
                map_err(engine.previous())?;
            }
            self.lock().player.progress_ms = 0;
            return Ok(());
        }
        if !self.web_api_allowed() {
            return Err("The Spline Spotify player is not running. Start a track first.".into());
        }
        let device = self.target_device();
        map_err(self.api.player_previous(device.as_deref()))?;
        self.lock().player.progress_ms = 0;
        Ok(())
    }

    fn seek(&mut self, ms: u64) -> BackendResult<()> {
        if self.current_is_local() {
            let duration = self.lock().player.duration_ms;
            let clamped = if duration > 0 { ms.min(duration) } else { ms };
            self.local_audio.seek(clamped)?;
            self.lock().player.progress_ms = clamped;
            return Ok(());
        }
        #[cfg(feature = "streaming")]
        if self.engine_running() {
            let duration = self.lock().player.duration_ms;
            let clamped = if duration > 0 { ms.min(duration) } else { ms };
            if let Some(engine) = self.engine.as_ref() {
                map_err(engine.seek(clamped))?;
            }
            self.lock().player.progress_ms = clamped;
            return Ok(());
        }
        if !self.web_api_allowed() {
            return Err("The Spline Spotify player is not running. Start a track first.".into());
        }
        let device = self.target_device();
        map_err(self.api.player_seek(ms, device.as_deref()))?;
        let mut st = self.lock();
        st.player.progress_ms = if st.player.duration_ms > 0 {
            ms.min(st.player.duration_ms)
        } else {
            ms
        };
        Ok(())
    }

    fn set_volume(&mut self, volume: f64) -> BackendResult<()> {
        if self.current_is_local() {
            self.apply_local_volume(volume);
            return Ok(());
        }
        let clamped = volume.clamp(0.0, 1.0);
        #[cfg(feature = "streaming")]
        if self.engine_running() {
            if let Some(engine) = self.engine.as_ref() {
                map_err(engine.set_volume(clamped))?;
            }
            let mut st = self.lock();
            st.player.volume = clamped;
            if clamped > 0.0 {
                st.player.muted = false;
                st.last_volume = clamped;
            } else {
                st.player.muted = true;
            }
            return Ok(());
        }
        if !self.web_api_allowed() {
            let mut st = self.lock();
            st.player.volume = clamped;
            if clamped > 0.0 {
                st.player.muted = false;
                st.last_volume = clamped;
            } else {
                st.player.muted = true;
            }
            return Ok(());
        }
        let device = self.target_device();
        let percent = (clamped * 100.0).round() as u8;
        map_err(self.api.player_volume(percent, device.as_deref()))?;
        let mut st = self.lock();
        st.player.volume = clamped;
        if clamped > 0.0 {
            st.player.muted = false;
            st.last_volume = clamped;
        } else {
            st.player.muted = true;
        }
        Ok(())
    }

    fn toggle_mute(&mut self) -> BackendResult<()> {
        let (muted, last) = {
            let st = self.lock();
            (st.player.muted, st.last_volume)
        };
        let target = if muted {
            if last > 0.0 {
                last
            } else {
                0.72
            }
        } else {
            0.0
        };
        if self.current_is_local() {
            self.apply_local_volume(target);
            return Ok(());
        }
        self.set_volume(target)
    }

    fn set_shuffle(&mut self, on: bool) -> BackendResult<()> {
        #[cfg(feature = "streaming")]
        if self.engine_running() {
            if let Some(engine) = self.engine.as_ref() {
                map_err(engine.set_shuffle(on))?;
            }
            self.lock().player.shuffle = on;
            return Ok(());
        }
        if !self.web_api_allowed() {
            self.lock().player.shuffle = on;
            return Ok(());
        }
        let device = self.target_device();
        map_err(self.api.player_shuffle(on, device.as_deref()))?;
        self.lock().player.shuffle = on;
        Ok(())
    }

    fn set_repeat(&mut self, mode: &str) -> BackendResult<()> {
        if !matches!(mode, "off" | "context" | "track") {
            return Err(format!("Invalid repeat mode: {mode}"));
        }
        #[cfg(feature = "streaming")]
        if self.engine_running() {
            if let Some(engine) = self.engine.as_ref() {
                map_err(engine.set_repeat(mode))?;
            }
            self.lock().player.repeat = mode.to_string();
            return Ok(());
        }
        if !self.web_api_allowed() {
            self.lock().player.repeat = mode.to_string();
            return Ok(());
        }
        let device = self.target_device();
        map_err(self.api.player_repeat(mode, device.as_deref()))?;
        self.lock().player.repeat = mode.to_string();
        Ok(())
    }

    fn set_liked(&mut self, uri: &str, liked: bool) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(uri, "track").to_string();
        let full = format!("spotify:track:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&full, liked))?;
        } else if liked {
            map_err(self.api.save_track(&id))?;
        } else {
            map_err(self.api.remove_track(&id))?;
        }
        self.invalidate_data_caches();
        if liked {
            self.lock().liked_uris.insert(full);
        } else {
            self.lock().liked_uris.remove(&full);
            self.lock().liked_uris.remove(uri);
        }
        Ok(())
    }

    fn warm_playback(&mut self) {
        #[cfg(feature = "streaming")]
        {
            self.poll_engine_prewarm();
            if self.config.enable_streaming
                && self.is_authed()
                && self.engine.is_none()
                && self.engine_warmer.is_none()
                && self.prewarm_attempts == 0
            {
                let _ = self.start_engine_prewarm();
            }
        }
    }

    fn playback_error(&self) -> Option<String> {
        #[cfg(feature = "streaming")]
        if let Some(engine) = self.engine.as_ref() {
            let status = engine.status();
            if let Some(err) = status.error.or(status.last_command_error) {
                return sanitize_playback_error(Some(err));
            }
        }
        sanitize_playback_error(self.lock().last_playback_error.clone())
    }

    fn play_uri(&mut self, uri: &str, context: Option<&str>) -> BackendResult<()> {
        let uri = uri.trim();
        if uri.is_empty() {
            return Err("No URI to play".into());
        }
        if uri.starts_with("file://") {
            self.shutdown_engine();
            return self.start_local_file(uri);
        }
        self.local_audio.stop();
        #[cfg(feature = "streaming")]
        if self.config.enable_streaming {
            self.context_fallback = None;
            self.pending_liked_play = None;
            if is_liked_uri(uri) && self.prefer_internal() {
                if let Err(SpotifyError::RateLimited {
                    retry_after_secs, ..
                }) = self.saved_tracks_data()
                {
                    let wait = Duration::from_secs(retry_after_secs.max(1));
                    self.pending_liked_play = Some(PendingLikedPlay {
                        uri: uri.to_string(),
                        resolve_after: Some(Instant::now() + wait),
                    });
                    let mut st = self.lock();
                    st.player.loading = false;
                    st.player.buffering = false;
                    st.player.paused = true;
                    st.last_playback_error = Some(
                        "Liked Songs will start when Spotify is ready. Spline will retry shortly."
                            .into(),
                    );
                    eprintln!(
                        "spline: playback: liked songs deferred for rate-limit hold retry_after={retry_after_secs}s"
                    );
                    return Ok(());
                }
            }
            let plan = match self.resolve_local_play_plan(uri, context) {
                Ok(plan) => plan,
                Err(err) => {
                    self.lock().last_playback_error = Some(err.clone());
                    return Err(err);
                }
            };
            // Show the known track and context immediately, before the engine
            // connects. Context loads do not resolve full track lists.
            self.apply_local_play_plan(plan.clone());
            self.lock().last_playback_error = None;
            let device = match self.ensure_streaming_engine() {
                Ok(device) => device,
                Err(err) => {
                    self.lock().last_playback_error = Some(err.clone());
                    let mut st = self.lock();
                    st.player.paused = true;
                    st.player.loading = false;
                    return Err(err);
                }
            };
            if device.is_some() && self.engine.is_some() {
                if let Some(engine) = self.engine.as_ref() {
                    engine.clear_error();
                }
                let result = match &plan.load {
                    LocalPlayLoad::Tracks { uris, start_index } => {
                        let start_index = (*start_index).min(uris.len().saturating_sub(1));
                        eprintln!(
                            "spline: playback: local play_queue start_index={start_index} tracks={} context={}",
                            uris.len(),
                            plan.context_uri
                        );
                        self.engine
                            .as_ref()
                            .map(|engine| engine.play_queue(uris.clone(), start_index, true))
                    }
                    LocalPlayLoad::Context {
                        context_uri,
                        playing_uri,
                    } => {
                        eprintln!(
                            "spline: playback: local play_context context={context_uri} track={playing_uri:?}"
                        );
                        let result = self.engine.as_ref().map(|engine| {
                            engine.play_context(context_uri.clone(), playing_uri.clone(), true)
                        });
                        if result.as_ref().is_some_and(Result::is_ok) {
                            let armed_seq =
                                self.engine.as_ref().map_or(0, |engine| engine.status().seq);
                            self.context_fallback = Some(PendingContextFallback {
                                context_uri: context_uri.clone(),
                                item_uri: playing_uri.clone(),
                                armed_seq,
                                started_at: Instant::now(),
                                retrying: false,
                                resolve_after: None,
                            });
                        }
                        result
                    }
                };
                if let Some(Err(err)) = result {
                    let message = err.to_string();
                    self.shutdown_engine();
                    self.lock().last_playback_error = Some(message.clone());
                    let mut st = self.lock();
                    st.player.paused = true;
                    st.player.loading = false;
                    return Err(message);
                }
                return Ok(());
            }
        }
        if !self.web_api_allowed() {
            return Err(
                "The Spline Spotify player is not available. Enable streaming playback and sign in with Spotify."
                    .into(),
            );
        }
        let body = if uri == "spotify:collection:tracks" || uri == "spotify:liked" {
            let tracks = map_err(self.saved_tracks_data())?;
            if tracks.is_empty() {
                return Err("No liked songs to play".into());
            }
            let uris: Vec<String> = tracks.into_iter().map(|t| t.uri).collect();
            json!({ "uris": uris })
        } else if uri.starts_with("spotify:playlist:")
            || uri.starts_with("spotify:album:")
            || uri.starts_with("spotify:artist:")
            || uri.starts_with("spotify:show:")
            || uri.starts_with("spotify:audiobook:")
        {
            json!({ "context_uri": uri })
        } else if uri.starts_with("spotify:track:")
            || uri.starts_with("spotify:episode:")
            || uri.starts_with("spotify:chapter:")
        {
            match context.filter(|c| !c.is_empty()) {
                Some(ctx) => json!({
                    "context_uri": ctx,
                    "offset": { "uri": uri },
                }),
                None => json!({ "uris": [uri] }),
            }
        } else {
            let track_uri = format!("spotify:track:{}", bare_id(uri, "track"));
            match context.filter(|c| !c.is_empty()) {
                Some(ctx) => json!({
                    "context_uri": ctx,
                    "offset": { "uri": track_uri },
                }),
                None => json!({ "uris": [track_uri] }),
            }
        };
        let device = self.ensure_streaming_engine()?;
        if let Some(id) = device.as_deref() {
            eprintln!("spline: playback: remote transfer to device {id}");
            map_err(self.api.transfer_playback(id, false))?;
        }
        map_err(self.api.player_play(device.as_deref(), Some(&body)))?;
        {
            let mut st = self.lock();
            st.player.paused = false;
            let context_uri = context.filter(|c| !c.is_empty()).unwrap_or(uri);
            st.queue_overlay.reset_for_context(context_uri);
            st.queue_valid = false;
        }
        Ok(())
    }

    fn progress_ms(&mut self) -> u64 {
        self.lock().player.progress_ms
    }

    fn duration_ms(&self) -> u64 {
        self.lock().player.duration_ms
    }

    fn is_liked(&self, uri: &str) -> bool {
        let st = self.lock();
        st.liked_uris.contains(uri)
            || st
                .liked_uris
                .contains(&format!("spotify:track:{}", bare_id(uri, "track")))
    }

    fn queue_state(&self) -> QueueState {
        if self.engine_running() {
            let seeded = self.lock().queue_overlay.seeded;
            if !seeded && self.is_authed() && self.queue_visible.load(Ordering::Relaxed) {
                let _ = self.refresh_queue(false);
            }
            let st = self.lock();
            if st.queue_overlay.seeded {
                return st.queue_overlay.to_queue_state(true);
            }
        }
        if self.is_authed() && self.queue_visible.load(Ordering::Relaxed) {
            let _ = self.refresh_queue(false);
        }
        self.lock().queue.clone()
    }

    fn set_queue_visible(&self, visible: bool) {
        let was_visible = self.queue_visible.swap(visible, Ordering::Relaxed);
        if visible && !was_visible {
            let mut st = self.lock();
            st.last_queue_poll = None;
        }
    }

    fn queue_prepend_supported(&self) -> bool {
        self.engine_running()
    }

    fn queue_add(&mut self, track: Track, position: &str) -> BackendResult<()> {
        if !matches!(position, "next" | "end") {
            return Err(format!("Invalid queue position: {position}"));
        }
        if self.engine_running() {
            self.ensure_overlay_seeded();
            let effect = {
                let mut st = self.lock();
                if st.queue_overlay.seeded {
                    let effect = st.queue_overlay.add(track.clone(), position);
                    st.queue = st.queue_overlay.to_queue_state(true);
                    effect
                } else {
                    QueueEffect::default()
                }
            };
            if effect.changed {
                self.push_overlay_to_engine();
            }
            return Ok(());
        }
        if !self.web_api_allowed() {
            return Err(SpotifyError::Unsupported(
                "Queue add needs the integrated Spline player as the active device".into(),
            )
            .to_string());
        }
        map_err(self.api.player_queue_add(&track.uri))?;
        let mut st = self.lock();
        if st.queue_valid {
            let item = QueueItem {
                queue_id: format!("queue-added-{}", track.id),
                track,
            };
            // The Web API only appends to the queue; keep the cache in sync
            // with the server for both positions.
            let _ = position;
            st.queue.next.push(item);
        }
        Ok(())
    }

    fn queue_remove(&mut self, queue_id: &str) -> BackendResult<()> {
        if !self.engine_running() {
            return Err(SpotifyError::Unsupported(
                "Queue edits need the integrated Spline player as the active device".into(),
            )
            .to_string());
        }
        self.ensure_overlay_seeded();
        let effect = {
            let mut st = self.lock();
            let effect = st.queue_overlay.remove(queue_id);
            st.queue = st.queue_overlay.to_queue_state(true);
            effect
        };
        if effect.changed {
            self.push_overlay_to_engine();
        }
        Ok(())
    }

    fn queue_reorder(&mut self, from: usize, to: usize) -> BackendResult<bool> {
        if !self.engine_running() {
            return Err(SpotifyError::Unsupported(
                "Queue edits need the integrated Spline player as the active device".into(),
            )
            .to_string());
        }
        self.ensure_overlay_seeded();
        let effect = {
            let mut st = self.lock();
            let effect = st.queue_overlay.reorder(from, to);
            st.queue = st.queue_overlay.to_queue_state(true);
            effect
        };
        if effect.changed {
            self.push_overlay_to_engine();
        }
        Ok(effect.changed)
    }

    fn queue_undo_remove(&mut self, item: UndoRemoveItem) -> BackendResult<bool> {
        if !self.engine_running() {
            return Err(SpotifyError::Unsupported(
                "Queue edits need the integrated Spline player as the active device".into(),
            )
            .to_string());
        }
        self.ensure_overlay_seeded();
        let effect = {
            let mut st = self.lock();
            let effect = st.queue_overlay.undo_remove(&item);
            st.queue = st.queue_overlay.to_queue_state(true);
            effect
        };
        if effect.changed {
            self.push_overlay_to_engine();
        }
        Ok(effect.changed)
    }

    fn library_state(&self) -> LibraryData {
        match self.fetch_library_state() {
            Ok(data) => data,
            Err(_) => self.empty_library_state(),
        }
    }

    fn library_result(&self) -> BackendResult<LibraryData> {
        map_err(self.fetch_library_state())
    }

    fn library_playlists_result(&self) -> BackendResult<Vec<Playlist>> {
        let me = map_err(self.me_id())?;
        let playlists = map_err(self.playlists_data(&me))?;
        let mut st = self.lock();
        st.saved_playlist_uris = playlists.iter().map(|p| p.uri.clone()).collect();
        Ok(playlists)
    }

    fn library_albums_result(&self) -> BackendResult<Vec<Album>> {
        let albums = map_err(self.saved_albums_data())?;
        let mut st = self.lock();
        st.saved_album_uris = albums.iter().map(|a| a.uri.clone()).collect();
        Ok(albums)
    }

    fn library_artists_result(&self) -> BackendResult<Vec<Artist>> {
        let me = map_err(self.me_id())?;
        let artists = map_err(self.followed_artists_data(&me))?;
        let mut st = self.lock();
        st.followed_artist_uris = artists.iter().map(|a| a.uri.clone()).collect();
        Ok(artists)
    }

    fn save_track(&mut self, track: Track) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = Self::track_id_arg(&track.id, &track.uri).to_string();
        let uri = format!("spotify:track:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, true))?;
        } else {
            map_err(self.api.save_track(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().liked_uris.insert(uri);
        Ok(())
    }

    fn remove_track(&mut self, track: Track) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = Self::track_id_arg(&track.id, &track.uri).to_string();
        let uri = format!("spotify:track:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, false))?;
        } else {
            map_err(self.api.remove_track(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().liked_uris.remove(&uri);
        Ok(())
    }

    fn save_album(&mut self, album: Album) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&album.id, "album").to_string();
        let uri = format!("spotify:album:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, true))?;
        } else {
            map_err(self.api.save_album(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().saved_album_uris.insert(uri);
        Ok(())
    }

    fn remove_album(&mut self, album: Album) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&album.id, "album").to_string();
        let uri = format!("spotify:album:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, false))?;
        } else {
            map_err(self.api.remove_album(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().saved_album_uris.remove(&uri);
        Ok(())
    }

    fn follow_artist(&mut self, artist: Artist) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&artist.id, "artist").to_string();
        let uri = format!("spotify:artist:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, true))?;
        } else {
            map_err(self.api.follow_artist(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().followed_artist_uris.insert(uri);
        Ok(())
    }

    fn unfollow_artist(&mut self, artist: Artist) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&artist.id, "artist").to_string();
        let uri = format!("spotify:artist:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, false))?;
        } else {
            map_err(self.api.unfollow_artist(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().followed_artist_uris.remove(&uri);
        Ok(())
    }

    fn is_saved(&self, uri: &str) -> bool {
        let st = self.lock();
        st.liked_uris.contains(uri)
            || st.saved_album_uris.contains(uri)
            || st.followed_artist_uris.contains(uri)
            || st.saved_playlist_uris.contains(uri)
            || st.saved_show_uris.contains(uri)
            || st.saved_audiobook_uris.contains(uri)
    }

    fn playlist_get(&self, id: &str) -> BackendResult<PlaylistDetails> {
        map_err(self.playlist_details_data(id))
    }

    fn playlist_create(
        &mut self,
        name: &str,
        description: Option<&str>,
    ) -> BackendResult<Playlist> {
        self.require_authed().map_err(|e| e.to_string())?;
        let me = map_err(self.me_id())?;
        let created = if self.prefer_internal() {
            map_err(self.internal_playlist_create(&me, name, description))?
        } else {
            map_err(self.api.playlist_create(&me, name, description))?
        };
        self.invalidate_data_caches();
        Ok(created)
    }

    fn playlist_update_details(&mut self, id: &str, patch: PlaylistPatch) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_playlist_update(id, &patch))?;
        } else {
            map_err(self.api.playlist_update(bare_id(id, "playlist"), &patch))?;
        }
        self.invalidate_data_caches();
        Ok(())
    }

    fn playlist_add_tracks(&mut self, id: &str, tracks: Vec<Track>) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let uris: Vec<String> = tracks.into_iter().map(|t| t.uri).collect();
        if self.prefer_internal() {
            map_err(self.internal_playlist_add_tracks(id, &uris))?;
        } else {
            map_err(self.api.playlist_add_tracks(bare_id(id, "playlist"), &uris))?;
        }
        self.invalidate_data_caches();
        Ok(())
    }

    fn playlist_remove_tracks(&mut self, id: &str, indices: Vec<usize>) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_playlist_remove_indices(id, &indices))?;
        } else {
            let me = map_err(self.me_id())?;
            map_err(
                self.api
                    .playlist_remove_indices(bare_id(id, "playlist"), &me, &indices),
            )?;
        }
        self.invalidate_data_caches();
        Ok(())
    }

    fn playlist_reorder(&mut self, id: &str, from: usize, to: usize) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_playlist_reorder(id, from, to))?;
        } else {
            map_err(self.api.playlist_reorder(bare_id(id, "playlist"), from, to))?;
        }
        self.invalidate_data_caches();
        Ok(())
    }

    fn playlist_save(&mut self, id: &str) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let key = bare_id(id, "playlist").to_string();
        let uri = format!("spotify:playlist:{key}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, true))?;
        } else {
            map_err(self.api.playlist_save(&key))?;
        }
        self.invalidate_data_caches();
        self.lock().saved_playlist_uris.insert(uri);
        Ok(())
    }

    fn playlist_unsave(&mut self, id: &str) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let key = bare_id(id, "playlist").to_string();
        let uri = format!("spotify:playlist:{key}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, false))?;
        } else {
            map_err(self.api.playlist_unsave(&key))?;
        }
        self.invalidate_data_caches();
        self.lock().saved_playlist_uris.remove(&uri);
        Ok(())
    }

    fn liked_details(&self) -> BackendResult<PlaylistDetails> {
        self.require_authed().map_err(|e| e.to_string())?;
        let me = map_err(self.me_id())?;
        let details = if self.prefer_internal() {
            match self.saved_tracks_data() {
                Ok(tracks) => {
                    let data = self.build_library_data(&me, tracks.clone(), vec![], vec![], vec![]);
                    PlaylistDetails {
                        playlist: data.liked,
                        track_list: tracks,
                        editable: true,
                    }
                }
                Err(err @ SpotifyError::RateLimited { .. }) => return Err(err.to_string()),
                Err(err) => {
                    if !self.web_api_allowed() {
                        return Err(err.to_string());
                    }
                    eprintln!("spline: internal liked songs failed ({err}); using Web API");
                    map_err(self.api.liked_details(&me))?
                }
            }
        } else {
            map_err(self.api.liked_details(&me))?
        };
        self.lock().liked_uris = details
            .track_list
            .iter()
            .filter(|t| !t.is_local)
            .map(|t| t.uri.clone())
            .collect();
        Ok(details)
    }

    fn local_tracks(&self) -> BackendResult<Vec<Track>> {
        if !self.is_authed() {
            return Err(SpotifyError::NotConfigured(
                "Spotify credentials are missing. Log in with Spotify first.".into(),
            )
            .to_string());
        }
        let cached = self.lock().local_tracks.clone();
        if !cached.is_empty() {
            return Ok(cached);
        }
        let tracks = map_err(self.saved_tracks_data())?;
        let local: Vec<Track> = tracks.into_iter().filter(|t| t.is_local).collect();
        self.lock().local_tracks.clone_from(&local);
        Ok(local)
    }

    fn get_album(&self, id: &str) -> BackendResult<AlbumDetails> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_album_details(id))
        } else {
            map_err(self.api.album_details(bare_id(id, "album")))
        }
    }

    fn get_artist(&self, id: &str) -> BackendResult<ArtistDetails> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_artist_details(id))
        } else {
            map_err(self.api.artist_details(bare_id(id, "artist")))
        }
    }

    fn get_track(&self, id: &str) -> BackendResult<Option<Track>> {
        map_err(self.track_by_id(id))
    }

    fn show_details(&self, id: &str) -> BackendResult<ShowDetails> {
        self.require_authed().map_err(|e| e.to_string())?;
        let details = if self.prefer_internal() {
            map_err(self.internal_show_details(id))?
        } else {
            map_err(self.api.show_details(bare_id(id, "show")))?
        };
        let saved = self
            .lock()
            .saved_show_uris
            .contains(&format!("spotify:show:{}", bare_id(id, "show")));
        Ok(ShowDetails {
            saved: Some(saved || details.show.is_saved == Some(true)),
            ..details
        })
    }

    fn show_episodes(&self, id: &str, offset: u32, limit: u32) -> BackendResult<ShowEpisodes> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_show_episodes(id, offset, limit))
        } else {
            map_err(
                self.api
                    .show_episodes_page(bare_id(id, "show"), offset, limit),
            )
        }
    }

    fn episode(&self, id: &str) -> BackendResult<EpisodeDetails> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_episode(id))
        } else {
            map_err(self.api.episode(bare_id(id, "episode")))
        }
    }

    fn saved_shows(&self) -> BackendResult<Vec<Show>> {
        self.require_authed().map_err(|e| e.to_string())?;
        let shows = if self.prefer_internal() {
            map_err(self.internal_saved_shows())?
        } else {
            map_err(self.api.saved_shows())?
        };
        let mut st = self.lock();
        st.saved_show_uris = shows.iter().map(|s| s.uri.clone()).collect();
        Ok(shows)
    }

    fn save_show(&mut self, show: Show) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&show.id, "show").to_string();
        let uri = format!("spotify:show:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, true))?;
        } else {
            map_err(self.api.save_show(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().saved_show_uris.insert(uri);
        Ok(())
    }

    fn remove_show(&mut self, show: Show) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&show.id, "show").to_string();
        let uri = format!("spotify:show:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, false))?;
        } else {
            map_err(self.api.remove_show(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().saved_show_uris.remove(&uri);
        Ok(())
    }

    fn save_episode(&mut self, episode: Episode) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&episode.id, "episode").to_string();
        let uri = format!("spotify:episode:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, true))?;
        } else {
            map_err(self.api.save_episode(&id))?;
        }
        self.invalidate_data_caches();
        {
            let mut st = self.lock();
            st.saved_episode_uris.insert(uri);
            st.saved_episode_uris.insert(episode.uri);
        }
        Ok(())
    }

    fn remove_episode(&mut self, episode: Episode) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&episode.id, "episode").to_string();
        let uri = format!("spotify:episode:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, false))?;
        } else {
            map_err(self.api.remove_episode(&id))?;
        }
        self.invalidate_data_caches();
        {
            let mut st = self.lock();
            st.saved_episode_uris.remove(&uri);
            st.saved_episode_uris.remove(&episode.uri);
        }
        Ok(())
    }

    fn is_episode_saved(&self, uri: &str) -> bool {
        self.lock().saved_episode_uris.contains(uri)
    }

    fn audiobook(&self, id: &str) -> BackendResult<Audiobook> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_audiobook(id))
        } else {
            map_err(self.api.audiobook(bare_id(id, "audiobook")))
        }
    }

    fn audiobook_details(&self, id: &str) -> BackendResult<AudiobookDetails> {
        self.require_authed().map_err(|e| e.to_string())?;
        let details = if self.prefer_internal() {
            map_err(self.internal_audiobook_details(id))?
        } else {
            map_err(self.api.audiobook_details(bare_id(id, "audiobook")))?
        };
        let saved = self
            .lock()
            .saved_audiobook_uris
            .contains(&format!("spotify:audiobook:{}", bare_id(id, "audiobook")));
        Ok(AudiobookDetails {
            saved: Some(saved || details.audiobook.is_saved == Some(true)),
            ..details
        })
    }

    fn audiobook_chapters(&self, id: &str, offset: u32, limit: u32) -> BackendResult<ChapterPage> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_audiobook_chapters(id, offset, limit))
        } else {
            map_err(
                self.api
                    .audiobook_chapters_page(bare_id(id, "audiobook"), offset, limit),
            )
        }
    }

    fn saved_audiobooks(&self) -> BackendResult<Vec<Audiobook>> {
        self.require_authed().map_err(|e| e.to_string())?;
        let books = if self.prefer_internal() {
            map_err(self.internal_saved_audiobooks())?
        } else {
            map_err(self.api.saved_audiobooks())?
        };
        let mut st = self.lock();
        st.saved_audiobook_uris = books.iter().map(|b| b.uri.clone()).collect();
        Ok(books)
    }

    fn save_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&audiobook.id, "audiobook").to_string();
        let uri = format!("spotify:audiobook:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, true))?;
        } else {
            map_err(self.api.save_audiobook(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().saved_audiobook_uris.insert(uri);
        Ok(())
    }

    fn remove_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        let id = bare_id(&audiobook.id, "audiobook").to_string();
        let uri = format!("spotify:audiobook:{id}");
        if self.prefer_internal() {
            map_err(self.internal_library_save_remove(&uri, false))?;
        } else {
            map_err(self.api.remove_audiobook(&id))?;
        }
        self.invalidate_data_caches();
        self.lock().saved_audiobook_uris.remove(&uri);
        Ok(())
    }

    fn playlist_set_cover(&mut self, id: &str, image: &[u8]) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_playlist_set_cover(id, image))
        } else {
            map_err(self.api.playlist_set_cover(bare_id(id, "playlist"), image))
        }
    }

    fn playlist_set_visibility(&mut self, id: &str, public: bool) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_playlist_set_visibility(id, public))
        } else {
            map_err(
                self.api
                    .playlist_set_visibility(bare_id(id, "playlist"), public),
            )
        }
    }

    fn playlist_delete(&mut self, id: &str) -> BackendResult<()> {
        self.playlist_unsave(id)
    }

    fn playlist_import(&mut self, id: &str, reference: &str) -> BackendResult<usize> {
        self.require_authed().map_err(|e| e.to_string())?;
        let parsed = parse_spotify_reference(reference)
            .ok_or_else(|| format!("Not a Spotify playlist, album, or track link: {reference}"))?;
        let me = map_err(self.me_id())?;
        let uris = if self.prefer_internal() {
            match parsed.kind.as_str() {
                "playlist" => {
                    let details = map_err(self.playlist_details_data(&parsed.id))?;
                    details
                        .track_list
                        .into_iter()
                        .map(|t| t.uri)
                        .filter(|uri| !uri.is_empty())
                        .collect::<Vec<_>>()
                }
                "album" => {
                    let details = map_err(self.internal_album_details(&parsed.id))?;
                    details
                        .track_list
                        .into_iter()
                        .map(|t| t.uri)
                        .filter(|uri| !uri.is_empty())
                        .collect::<Vec<_>>()
                }
                "track" => {
                    map_err(self.track_by_id(&parsed.id))?.map_or_default(|track| vec![track.uri])
                }
                _ => Vec::new(),
            }
        } else {
            map_err(self.api.resolve_import_reference(&parsed, Some(&me)))?
        };
        let count = uris.len();
        if self.prefer_internal() {
            map_err(self.internal_playlist_add_tracks(id, &uris))?;
        } else {
            map_err(self.api.playlist_add_tracks(bare_id(id, "playlist"), &uris))?;
        }
        self.invalidate_data_caches();
        Ok(count)
    }

    fn local_scan(&self, folder: &str) -> BackendResult<Vec<Track>> {
        crate::local::scan_folder(std::path::Path::new(folder))
    }

    fn home(&self) -> BackendResult<HomeData> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            if let Some((at, home)) = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .home
                .clone()
            {
                if at.elapsed() < HOME_CACHE_TTL {
                    return Ok(home);
                }
            }
            match self.internal_home() {
                Ok(home) => {
                    self.internal_cache
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .home = Some((Instant::now(), home.clone()));
                    return Ok(home);
                }
                Err(err @ SpotifyError::RateLimited { .. }) => return Err(err.to_string()),
                Err(err) => {
                    if !self.web_api_allowed() {
                        return Err(err.to_string());
                    }
                    eprintln!("spline: internal home failed ({err}); using Web API");
                }
            }
        }
        let me = map_err(self.me_id())?;
        map_err(self.api.home(&me))
    }

    fn start_blend(&mut self, _source_id: &str) -> BackendResult<BlendSourceResult> {
        Ok(BlendSourceResult {
            started: false,
            message: Some(
                "Spotify has no public Blend API. Create a Blend in Spotify and open it here."
                    .into(),
            ),
        })
    }

    fn search(&self, query: &str, filter: &str) -> BackendResult<SearchResultSet> {
        self.search_page(query, filter, 0, 10)
    }

    fn search_page(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        self.require_authed().map_err(|e| e.to_string())?;
        let q = query.trim();
        if q.is_empty() {
            return Ok(SearchResultSet {
                items: vec![],
                partial_warning: None,
                source: Some("spotify".into()),
            });
        }
        if let Some(cached) = self.search_cache_get(q, filter, offset, limit) {
            return Ok(cached);
        }
        let filter_lower = filter.to_ascii_lowercase();
        let result = if filter_lower == "users" || filter_lower == "user" {
            let users = self.search_users(q)?;
            let items = users.iter().map(internal_api::search_user_item).collect();
            Ok(SearchResultSet {
                items,
                partial_warning: None,
                source: Some("spotify-internal".into()),
            })
        } else if self.prefer_internal()
            && (self.config.prefer_internal_search || !self.web_api_allowed())
        {
            let require_user = self.internal.has_user_access();
            match self.search_internal(q, filter, offset, limit, require_user) {
                Ok(result) => Ok(result),
                Err(SpotifyError::RateLimited {
                    retry_after_secs, ..
                }) => Err(SpotifyError::RateLimited {
                    status: 429,
                    retry_after_secs,
                }
                .to_string()),
                Err(internal_err) => {
                    if !self.web_api_allowed() {
                        return Err(internal_err.to_string());
                    }
                    eprintln!(
                        "spline: search: internal search failed ({internal_err}); using Web API"
                    );
                    map_err(self.api.search_page(q, filter, offset, limit))
                }
            }
        } else {
            map_err(self.api.search_page(q, filter, offset, limit))
        };
        if let Ok(value) = &result {
            self.search_cache_put(q, filter, offset, limit, value);
        }
        result
    }

    fn search_web_tracks(
        &self,
        query: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        let q = query.trim();
        let limit = limit.min(50);
        if q.is_empty() {
            return Ok(SearchResultSet {
                items: vec![],
                partial_warning: None,
                source: Some("spotify-internal".into()),
            });
        }
        if let Some(cached) = self.search_cache_get(q, "web-tracks", offset, limit) {
            return Ok(cached);
        }
        let result = self.search_internal_tracks(q, offset, limit)?;
        self.search_cache_put(q, "web-tracks", offset, limit, &result);
        Ok(result)
    }

    fn search_history(&self) -> SearchHistory {
        self.lock().history.clone()
    }

    fn add_search_history(&mut self, query: &str, item: Option<SearchItem>) {
        let mut st = self.lock();
        let q = query.trim();
        if !q.is_empty() {
            st.history.recent_queries.retain(|x| x != q);
            st.history.recent_queries.insert(0, q.to_string());
            st.history.recent_queries.truncate(20);
        }
        if let Some(item) = item {
            st.history.recent_items.retain(|x| x.uri != item.uri);
            st.history.recent_items.insert(0, item);
            st.history.recent_items.truncate(20);
        }
    }

    fn clear_search_history(&mut self) {
        let mut st = self.lock();
        st.history = SearchHistory {
            recent_queries: vec![],
            recent_items: vec![],
        };
    }

    fn lyrics(&self, track: &Track, provider: Option<&str>) -> BackendResult<Lyrics> {
        Ok(self.lyrics.fetch(track, provider))
    }

    fn lyrics_providers(&self) -> Vec<LyricsProviderOption> {
        lyrics::providers()
    }

    fn report_lyrics(&mut self, payload: LyricsReport) -> BackendResult<()> {
        if payload.description.trim().is_empty() {
            return Err("Lyrics report needs a description".into());
        }
        let mut st = self.lock();
        st.reports.push(payload);
        st.reports.truncate(100);
        Ok(())
    }

    fn profile(&self) -> BackendResult<User> {
        map_err(self.me_profile())
    }

    fn devices(&self) -> BackendResult<Vec<Device>> {
        self.require_authed().map_err(|e| e.to_string())?;
        let devices = if self.prefer_internal() {
            map_err(self.internal_devices())?
        } else {
            map_err(self.api.devices())?
        };
        self.lock().devices = devices.clone();
        Ok(devices)
    }

    fn transfer_playback(&mut self, device_id: &str, play: bool) -> BackendResult<()> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            let local_id = self.target_device();
            if local_id.as_deref() != Some(device_id) {
                if let Some(from) = local_id {
                    let path = format!(
                        "/connect-state/v1/connect/transfer/from/{}/to/{}",
                        encode_path_segment(&from),
                        encode_path_segment(device_id)
                    );
                    map_err(self.internal.spclient_post_json(
                        &path,
                        &[],
                        &json!({"transfer_options": {}}),
                        true,
                    ))
                    .map_err(|err| format!("Could not transfer playback: {err}"))?;
                } else {
                    return Err(
                        "The Spline Spotify player is not running. Start it first and retry."
                            .into(),
                    );
                }
            }
            if play {
                #[cfg(feature = "streaming")]
                if let Some(engine) = self.engine.as_ref() {
                    let _ = engine.resume();
                }
            }
            let devices = map_err(self.internal_devices())?;
            let mut st = self.lock();
            st.devices = devices;
            for device in &mut st.devices {
                device.active = device.id == device_id;
            }
            if play {
                st.player.paused = false;
            }
            return Ok(());
        }
        map_err(self.api.transfer_playback(device_id, play))?;
        {
            let mut st = self.lock();
            if st.devices.is_empty() {
                drop(st);
                if let Ok(devices) = self.api.devices() {
                    st = self.lock();
                    st.devices = devices;
                } else {
                    return Ok(());
                }
            }
            for device in &mut st.devices {
                device.active = device.id == device_id;
            }
            if play {
                st.player.paused = false;
            }
        }
        Ok(())
    }

    fn recently_played(&self) -> BackendResult<Vec<Track>> {
        self.require_authed().map_err(|e| e.to_string())?;
        if self.prefer_internal() {
            map_err(self.internal_recently_played())
        } else {
            map_err(self.api.recently_played())
        }
    }

    fn auth_status(&self) -> AuthStatus {
        let st = self.lock();
        let name = st.me.as_ref().map(|u| u.name.clone());
        let product = st.me.as_ref().and_then(|u| u.product.clone());
        drop(st);
        self.auth.status(name, product)
    }

    fn auth_events(&self) -> Vec<AuthEvent> {
        self.auth.events()
    }

    fn login(&mut self) -> BackendResult<()> {
        map_err(self.auth.login_interactive())?;
        self.lock().reset_session();
        self.invalidate_data_caches();
        #[cfg(feature = "streaming")]
        {
            self.reset_engine_prewarm();
            self.warm_playback();
        }
        Ok(())
    }

    fn logout(&mut self) -> BackendResult<()> {
        self.shutdown_engine();
        self.local_audio.stop();
        if let Some(task) = self.login_task.take() {
            task.cancel.store(true, Ordering::SeqCst);
        }
        let auth_result = self.auth.logout();
        let _ = self.internal.clear_web_cookie();
        self.invalidate_data_caches();
        self.lock().reset_session();
        #[cfg(feature = "streaming")]
        self.reset_engine_prewarm();
        map_err(auth_result)
    }

    fn login_start(&mut self) -> BackendResult<()> {
        if self.login_task.as_ref().is_some_and(|task| {
            !task.cancel.load(Ordering::SeqCst) && task.result.lock().is_ok_and(|r| r.is_none())
        }) {
            return Err("A Spotify login is already in progress.".into());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let result: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
        let auth = Arc::clone(&self.auth);
        let thread_cancel = Arc::clone(&cancel);
        let thread_result = Arc::clone(&result);
        std::thread::Builder::new()
            .name("spline-oauth".into())
            .spawn(move || {
                let outcome = auth
                    .login_interactive_cancellable(thread_cancel)
                    .map(|_| ())
                    .map_err(|err| err.to_string());
                if let Ok(mut slot) = thread_result.lock() {
                    *slot = Some(outcome);
                }
            })
            .map_err(|err| format!("could not start the login thread: {err}"))?;
        self.login_task = Some(LoginTask { cancel, result });
        Ok(())
    }

    fn login_poll(&mut self) -> LoginPoll {
        let Some(task) = self.login_task.as_ref() else {
            return LoginPoll::Idle;
        };
        let finished = task.result.lock().ok().and_then(|mut slot| slot.take());
        let Some(outcome) = finished else {
            return LoginPoll::Pending;
        };
        self.login_task = None;
        match outcome {
            Ok(()) => {
                self.lock().reset_session();
                self.invalidate_data_caches();
                #[cfg(feature = "streaming")]
                {
                    self.reset_engine_prewarm();
                    self.warm_playback();
                }
                LoginPoll::Succeeded
            }
            Err(message) => {
                if message.to_ascii_lowercase().contains("cancelled") {
                    LoginPoll::Cancelled
                } else {
                    LoginPoll::Failed(message)
                }
            }
        }
    }

    fn login_cancel(&mut self) -> BackendResult<()> {
        if let Some(task) = self.login_task.as_ref() {
            task.cancel.store(true, Ordering::SeqCst);
        }
        self.auth.clear_pending();
        Ok(())
    }

    fn get_audio_settings(&self) -> AudioSettings {
        self.lock().audio_settings.clone()
    }

    fn set_audio_settings(&mut self, settings: AudioSettings) -> BackendResult<()> {
        let settings = settings.validated();
        let previous = self.lock().audio_settings.clone();
        let json = serde_json::to_string(&settings).map_err(|err| err.to_string())?;
        self.store
            .set(AUDIO_SETTINGS_KEY, &json)
            .map_err(|err| format!("could not save audio settings: {err}"))?;
        self.lock().audio_settings = settings.clone();
        if previous.autoplay == settings.autoplay {
            #[cfg(feature = "streaming")]
            if let Some(engine) = self.engine.as_mut() {
                engine.set_audio_settings(settings);
            }
        } else {
            // Autoplay is a librespot `SessionConfig` field read at engine start.
            // Stop the engine so the next play starts it with the new setting.
            self.shutdown_engine();
        }
        Ok(())
    }

    fn get_cache_path(&self) -> Option<String> {
        self.lock().cache_path.clone()
    }

    fn set_cache_path(&mut self, path: Option<&str>) -> BackendResult<()> {
        let cleaned = match path {
            Some(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return Err("Cache path cannot be empty".into());
                }
                Some(trimmed.to_string())
            }
            None => None,
        };
        match &cleaned {
            Some(path) => self
                .store
                .set(AUDIO_CACHE_PATH_KEY, path)
                .map_err(|err| format!("could not save cache path: {err}"))?,
            None => self
                .store
                .delete(AUDIO_CACHE_PATH_KEY)
                .map_err(|err| format!("could not clear cache path: {err}"))?,
        }
        self.lock().cache_path = cleaned;
        // The librespot cache is bound to the session at start. Stop the
        // engine so the next play request starts with the new cache folder.
        self.shutdown_engine();
        Ok(())
    }

    fn set_web_cookie(&mut self, cookie: Option<&str>) -> BackendResult<()> {
        map_err(self.internal.set_web_cookie(cookie))?;
        self.invalidate_data_caches();
        Ok(())
    }

    fn clear_web_cookie(&mut self) -> BackendResult<()> {
        map_err(self.internal.clear_web_cookie())?;
        self.invalidate_data_caches();
        Ok(())
    }

    fn web_token_status(&self) -> WebTokenStatus {
        self.internal.web_token_status()
    }

    fn cached_web_token_status(&self) -> WebTokenStatus {
        self.internal.cached_web_token_status()
    }

    fn retry_failed(&self) {
        let _ = self.combined_rate_limit_gate().begin_manual_retry();
    }

    fn rate_limit_gate(&self) -> Option<RateLimitGate> {
        Some(self.combined_rate_limit_gate())
    }

    fn rate_limit_remaining_secs(&self) -> u64 {
        self.combined_rate_limit_gate().retry_after_secs()
    }

    fn rate_limit_hold(&self) -> bool {
        self.combined_rate_limit_gate().is_hold()
    }

    fn browse_all(&self) -> BackendResult<BrowseAll> {
        {
            let cache = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((at, value)) = cache.browse_all.as_ref() {
                if at.elapsed() < BROWSE_CACHE_TTL {
                    return Ok(value.clone());
                }
            }
        }
        let variables = json!({
            "pagePagination": {"offset": 0, "limit": 10},
            "sectionPagination": {"offset": 0, "limit": 99},
            "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER"
        });
        let value = map_err(self.internal.persisted_query("browseAll", variables, false))?;
        let mapped = internal_api::map_browse_all(&value);
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .browse_all = Some((Instant::now(), mapped.clone()));
        Ok(mapped)
    }

    fn browse_page(
        &self,
        uri: &str,
        page_offset: u32,
        section_offset: u32,
    ) -> BackendResult<BrowsePage> {
        if uri.trim().is_empty() {
            return Err("Browse page URI is empty".into());
        }
        let key = (uri.to_string(), page_offset, section_offset);
        {
            let cache = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((at, value)) = cache.browse_pages.get(&key) {
                if at.elapsed() < BROWSE_CACHE_TTL {
                    return Ok(value.clone());
                }
            }
        }
        let variables = json!({
            "pagePagination": {"offset": page_offset, "limit": 10},
            "sectionPagination": {"offset": section_offset, "limit": 10},
            "uri": uri,
            "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER",
            "includeEpisodeContentRatingsV2": true
        });
        let value = map_err(
            self.internal
                .persisted_query("browsePage", variables, false),
        )?;
        let mapped = internal_api::map_browse_page(&value, uri);
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .browse_pages
            .insert(key, (Instant::now(), mapped.clone()));
        Ok(mapped)
    }

    fn browse_section(&self, uri: &str, offset: u32, limit: u32) -> BackendResult<BrowseSection> {
        if uri.trim().is_empty() {
            return Err("Browse section URI is empty".into());
        }
        let limit = limit.clamp(1, 50);
        let key = (uri.to_string(), offset, limit);
        {
            let cache = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((at, value)) = cache.browse_sections.get(&key) {
                if at.elapsed() < BROWSE_CACHE_TTL {
                    return Ok(value.clone());
                }
            }
        }
        let variables = json!({
            "pagination": {"offset": offset, "limit": limit},
            "uri": uri,
            "browseEndUserIntegration": "INTEGRATION_WEB_PLAYER",
            "isAgeAssuranceEpisodesEnabled": true
        });
        let value = map_err(
            self.internal
                .persisted_query("browseSection", variables, false),
        )?;
        let mapped = internal_api::map_browse_section(&value, uri);
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .browse_sections
            .insert(key, (Instant::now(), mapped.clone()));
        Ok(mapped)
    }

    fn radio_for_seed(&self, seed_uri: &str) -> BackendResult<PlaylistDetails> {
        let seed = seed_uri.trim();
        if !(seed.starts_with("spotify:track:")
            || seed.starts_with("spotify:artist:")
            || seed.starts_with("spotify:album:"))
        {
            return Err(format!(
                "Radio seed must be a Spotify track, artist, or album URI: {seed}"
            ));
        }
        let path = format!("/inspiredby-mix/v2/seed_to_playlist/{seed}");
        let value = map_err(self.internal.spclient_get_json(
            &path,
            &[("response-format", "json".into())],
            false,
        ))?;
        let playlist_uri = internal_api::map_radio_seed(&value)
            .ok_or_else(|| format!("Spotify returned no radio playlist for {seed}"))?;
        let playlist_id = bare_id(&playlist_uri, "playlist");
        if self.prefer_internal() {
            return map_err(self.internal_playlist_details(playlist_id));
        }
        let me = if self.is_authed() {
            self.me_id().ok()
        } else {
            None
        };
        map_err(self.api.playlist_get(playlist_id, me.as_deref()))
    }

    fn playlist_recommendations(
        &self,
        playlist_uri: &str,
        limit: u32,
    ) -> BackendResult<Vec<Track>> {
        let uri = normalize_playlist_uri(playlist_uri);
        let body = json!({
            "playlistURI": uri,
            "trackSkipIDs": [],
            "numResults": limit.clamp(1, 50)
        });
        let value = map_err(self.internal.spclient_post_json(
            "/playlistextender/extendp/",
            &[],
            &body,
            false,
        ))?;
        Ok(internal_api::map_playlist_recommendations(&value))
    }

    fn related_artists(&self, artist_id: &str) -> BackendResult<Vec<Artist>> {
        let uri = normalize_artist_uri(artist_id);
        {
            let cache = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((at, value)) = cache.related.get(&uri) {
                if at.elapsed() < LONG_CACHE_TTL {
                    return Ok(value.clone());
                }
            }
        }
        let value = map_err(self.internal.persisted_query(
            "queryArtistRelated",
            json!({"uri": uri}),
            false,
        ))?;
        let related = internal_api::map_related_artists(&value);
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .related
            .insert(uri, (Instant::now(), related.clone()));
        Ok(related)
    }

    fn track_credits(&self, track_uri: &str) -> BackendResult<TrackCredits> {
        let uri = normalize_track_uri(track_uri);
        {
            let cache = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((at, value)) = cache.credits.get(&uri) {
                if at.elapsed() < LONG_CACHE_TTL {
                    return Ok(value.clone());
                }
            }
        }
        let variables = json!({
            "trackUri": uri,
            "contributorsLimit": 100,
            "contributorsOffset": 0,
            "enableAiDisclosure": false
        });
        let value = map_err(self.internal.persisted_query(
            "queryTrackCreditsGroupedModal",
            variables,
            false,
        ))?;
        let credits = internal_api::map_track_credits(&value, &uri);
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .credits
            .insert(uri, (Instant::now(), credits.clone()));
        Ok(credits)
    }

    fn user_profile(&self, user_id_or_uri: &str) -> BackendResult<UserProfile> {
        let username = internal_api::user_username(user_id_or_uri);
        if username.is_empty() {
            return Err("User id is empty".into());
        }
        {
            let cache = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((at, value)) = cache.profiles.get(&username) {
                if at.elapsed() < PROFILE_CACHE_TTL {
                    return Ok(value.clone());
                }
            }
        }
        let value = map_err(self.fetch_internal_profile_json(&username))?;
        let profile = internal_api::map_user_profile(&value);
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .profiles
            .insert(username, (Instant::now(), profile.clone()));
        Ok(profile)
    }

    fn search_users(&self, query: &str) -> BackendResult<Vec<UserRef>> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let value = map_err(self.internal.persisted_query(
            "searchUsers",
            json!({
                "searchTerm": q,
                "offset": 0,
                "limit": 20,
                "numberOfTopResults": 5
            }),
            false,
        ))?;
        Ok(internal_api::map_search_users(&value))
    }

    fn follow_user(&mut self, user_id_or_uri: &str) -> BackendResult<()> {
        let username = internal_api::user_username(user_id_or_uri);
        if username.is_empty() {
            return Err("User id is empty".into());
        }
        map_err(self.internal.persisted_query(
            "followUsers",
            json!({"usernames": [username]}),
            true,
        ))?;
        Ok(())
    }

    fn unfollow_user(&mut self, user_id_or_uri: &str) -> BackendResult<()> {
        let username = internal_api::user_username(user_id_or_uri);
        if username.is_empty() {
            return Err("User id is empty".into());
        }
        map_err(self.internal.persisted_query(
            "unfollowUsers",
            json!({"usernames": [username]}),
            true,
        ))?;
        Ok(())
    }

    fn followed_users(&self) -> BackendResult<Vec<UserRef>> {
        let username = self.internal_own_username()?;
        let path = format!(
            "/user-profile-view/v3/profile/{}/following",
            encode_path_segment(&username)
        );
        let value = map_err(self.internal.spclient_get_json(
            &path,
            &[("market", "from_token".into())],
            true,
        ))?;
        let rows = value
            .get("profiles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(rows
            .iter()
            .filter_map(|row| {
                let uri = row.get("uri").and_then(Value::as_str)?.to_string();
                let id = internal_api::user_username(&uri);
                Some(UserRef {
                    id: id.clone(),
                    uri,
                    name: row
                        .get("name")
                        .and_then(Value::as_str)
                        .map_or_else(|| id.clone(), str::to_string),
                    avatar: row
                        .get("image_url")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                })
            })
            .collect())
    }

    fn now_playing_panel(
        &self,
        track_uri: &str,
        artist_uri: Option<&str>,
    ) -> BackendResult<NpvPanel> {
        let track_uri = normalize_track_uri(track_uri);
        let artist_uri = artist_uri
            .map(normalize_artist_uri)
            .or_else(|| self.resolve_track_artist_uri(&track_uri));
        let cache_key = format!("{track_uri}|{}", artist_uri.clone().unwrap_or_default());
        {
            let cache = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((at, value)) = cache.panels.get(&cache_key) {
                if at.elapsed() < LONG_CACHE_TTL {
                    return Ok(value.clone());
                }
            }
        }
        let npv_artist = if let Some(artist) = artist_uri.as_deref() {
            Some(map_err(self.internal.persisted_query(
                "queryNpvArtist",
                json!({
                    "artistUri": artist,
                    "trackUri": track_uri,
                    "enableRelatedAudioTracks": true,
                    "enableRelatedVideos": true
                }),
                false,
            ))?)
        } else {
            None
        };
        let supplemental = Some(map_err(self.internal.persisted_query(
            "npvV2TrackSupplementalSections",
            json!({
                "uri": track_uri,
                "trackUri": track_uri,
                "enableRelatedVideos": true
            }),
            false,
        ))?);
        let has_bio = npv_artist
            .as_ref()
            .and_then(|v| v.pointer("/data/artistUnion/profile/biography/text"))
            .and_then(Value::as_str)
            .is_some_and(|t| !t.is_empty());
        let about = if let (Some(artist), false) = (artist_uri.as_deref(), has_bio) {
            self.internal
                .persisted_query("queryArtistAboutModal", json!({"artistUri": artist}), false)
                .ok()
        } else {
            None
        };
        let canvas = self
            .internal
            .persisted_query("canvas", json!({"trackUri": track_uri}), false)
            .ok();
        let preview = self
            .internal
            .persisted_query("trackPreview", json!({"uris": [track_uri]}), false)
            .ok();
        let mut panel = internal_api::map_npv_panel(
            &track_uri,
            npv_artist.as_ref(),
            about.as_ref(),
            supplemental.as_ref(),
            canvas.as_ref(),
            preview.as_ref(),
            None,
        );
        if panel.credits.contributors.is_empty() {
            if let Ok(credits) = self.track_credits(&track_uri) {
                panel.credits = credits;
            }
        }
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .panels
            .insert(cache_key, (Instant::now(), panel.clone()));
        Ok(panel)
    }

    fn friend_activity(&self) -> BackendResult<Vec<FriendActivity>> {
        {
            let cache = self
                .internal_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((at, rows)) = cache.friends.as_ref() {
                if at.elapsed() < FRIEND_CACHE_TTL {
                    return Ok(rows.clone());
                }
            }
        }
        let feed = self.internal.spclient_post_json(
            "/listening-activity/v1/feed",
            &[],
            &json!({"unused": true, "resultLimit": 100}),
            true,
        );
        let mut rows = match feed {
            Ok(value) => internal_api::map_friend_feed(&value),
            Err(feed_err) => {
                let buddy = self
                    .internal
                    .buddy_get_json("/presence-view/v1/buddylist", &[], true);
                match buddy {
                    Ok(value) => internal_api::map_buddy_list(&value),
                    Err(_) => return map_err(Err(feed_err)),
                }
            }
        };
        if rows.is_empty() {
            if let Ok(value) =
                self.internal
                    .buddy_get_json("/presence-view/v1/buddylist", &[], true)
            {
                rows = internal_api::map_buddy_list(&value);
            }
        }
        let mut track_cache: HashMap<String, Option<Track>> = HashMap::new();
        let mut profile_cache: HashMap<String, Option<UserProfile>> = HashMap::new();
        for row in &mut rows {
            if !row.track_uri.is_empty() && row.track_name.is_empty() {
                let maybe = track_cache.entry(row.track_uri.clone()).or_insert_with(|| {
                    row.track_uri
                        .strip_prefix("spotify:track:")
                        .and_then(|id| self.track_by_id(id).ok().flatten())
                });
                if let Some(track) = maybe.as_ref() {
                    row.track_name = track.name.clone();
                    row.artist_name = track
                        .artists
                        .first()
                        .map_or_else(String::new, |a| a.name.clone());
                    row.artist_uri = track.artists.first().map(|a| a.uri.clone());
                    row.cover = Some(track.cover.clone());
                    if row.context_uri.is_none() {
                        row.context_uri = Some(track.album.uri.clone());
                        row.context_name = Some(track.album.name.clone());
                    } else if row.context_name.is_none()
                        && row.context_uri.as_deref() == Some(track.album.uri.as_str())
                    {
                        row.context_name = Some(track.album.name.clone());
                    }
                }
            }
            if (row.user_name.is_empty() || row.user_name == row.username) && row.avatar.is_empty()
            {
                let maybe = profile_cache
                    .entry(row.username.clone())
                    .or_insert_with(|| {
                        self.fetch_internal_profile_json(&row.username)
                            .ok()
                            .map(|value| internal_api::map_user_profile(&value))
                    });
                if let Some(profile) = maybe.as_ref() {
                    if !profile.name.is_empty() {
                        row.user_name = profile.name.clone();
                    }
                    row.avatar = profile.avatar.clone();
                }
            }
            if row.context_name.is_none() {
                if let Some(context_uri) = row.context_uri.as_deref() {
                    if context_uri.starts_with("spotify:playlist:")
                        || context_uri.starts_with("spotify:album:")
                        || context_uri.starts_with("spotify:artist:")
                    {
                        row.context_name = self.context_name_for(context_uri);
                    }
                }
            }
        }
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .friends = Some((Instant::now(), rows.clone()));
        Ok(rows)
    }

    fn friend_hidden_state(&self, username: &str) -> BackendResult<FriendHiddenState> {
        let username = internal_api::user_username(username);
        if username.is_empty() {
            return Err("Username is empty".into());
        }
        let value = map_err(self.internal.spclient_post_json(
            "/listening-activity/v1/hidden/state",
            &[],
            &json!({"username": username}),
            true,
        ))?;
        Ok(internal_api::map_friend_hidden_state(&value))
    }

    fn friend_hide(&mut self, username: &str, hide: bool) -> BackendResult<()> {
        let username = internal_api::user_username(username);
        if username.is_empty() {
            return Err("Username is empty".into());
        }
        map_err(self.internal.spclient_put_json(
            "/listening-activity/v1/hide",
            &[],
            &json!({"username": username, "hide": hide}),
            true,
        ))?;
        Ok(())
    }

    fn account_info(&self) -> BackendResult<AccountInfo> {
        let profile_attributes = map_err(self.internal.persisted_query(
            "profileAttributes",
            json!({}),
            true,
        ))?;
        let account_attributes = self
            .internal
            .persisted_query("accountAttributes", json!({}), true)
            .ok();
        let username = profile_attributes
            .pointer("/data/me/profile/username")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                profile_attributes
                    .pointer("/data/me/profile/uri")
                    .and_then(Value::as_str)
                    .map(internal_api::user_username)
            })
            .unwrap_or_default();
        let public = if username.is_empty() {
            None
        } else {
            self.fetch_internal_profile_json(&username).ok()
        };
        Ok(internal_api::map_account_info(
            Some(&profile_attributes),
            account_attributes.as_ref(),
            public.as_ref(),
        ))
    }

    fn blend_create(&mut self) -> BackendResult<BlendInfo> {
        let value = map_err(self.internal.spclient_post_json(
            "/blend-invitation/v1/generate",
            &[("market", "from_token".into())],
            &json!({}),
            true,
        ))?;
        internal_api::map_blend_create(&value)
            .ok_or_else(|| "Spotify returned no Blend invitation".into())
    }

    fn blend_join(&mut self, invite: &str) -> BackendResult<BlendInfo> {
        let invite_id = map_err(internal_api::parse_blend_invite_id(invite))?;
        let path = format!(
            "/blend-invitation/v2/join/{}",
            encode_path_segment(&invite_id)
        );
        let value = map_err(self.internal.spclient_put_json(
            &path,
            &[("market", "from_token".into())],
            &json!({}),
            true,
        ))?;
        let info = internal_api::map_blend_join(&value, invite);
        if info.playlist_uri.is_none() {
            return Err("Spotify returned no Blend playlist after joining".into());
        }
        Ok(info)
    }

    fn blend_leave(&mut self, playlist_uri: &str) -> BackendResult<()> {
        let uri = normalize_playlist_uri(playlist_uri);
        if !playlist_uri.contains(':') || uri == "spotify:playlist:" {
            return Err("Blend leave needs a playlist URI".into());
        }
        map_err(self.internal.spclient_put_json(
            "/blend-invitation/v1/leave",
            &[],
            &json!({"playlist_uri": uri}),
            true,
        ))?;
        Ok(())
    }

    fn autoplay_context(&self, last_track_uri: &str) -> BackendResult<AutoplayPlan> {
        let uri = normalize_track_uri(last_track_uri);
        if uri == "spotify:track:" {
            return Err("Autoplay needs a track URI".into());
        }
        if self.internal.cached_user_token().is_some() {
            let body = internal_api::encode_autoplay_request(&uri, std::slice::from_ref(&uri));
            if let Ok(bytes) =
                self.internal
                    .spclient_post_proto("/context-resolve/v1/autoplay", &[], &body, true)
            {
                let uris = internal_api::extract_track_uris_from_proto(&bytes);
                let mut tracks = Vec::new();
                for id in internal_api::track_ids_from_uris(&uris)
                    .into_iter()
                    .take(20)
                {
                    if let Ok(Some(track)) = self.track_by_id(&id) {
                        tracks.push(track);
                    }
                }
                if !tracks.is_empty() {
                    return Ok(AutoplayPlan {
                        source: "context-resolve".into(),
                        context_uri: Some(uri),
                        playlist_uri: None,
                        tracks,
                        message: None,
                    });
                }
            }
        }
        let details = self.radio_for_seed(&uri)?;
        let playlist_uri = details.playlist.uri.clone();
        Ok(AutoplayPlan {
            source: "radio".into(),
            context_uri: Some(uri),
            playlist_uri: Some(playlist_uri),
            tracks: details.track_list,
            message: Some("Used Spotify track radio as the autoplay fallback.".into()),
        })
    }

    fn queue_clear(&mut self) -> BackendResult<()> {
        if !self.engine_running() {
            return Err(SpotifyError::Unsupported(
                "Queue clear needs the integrated Spline player as the active device".into(),
            )
            .to_string());
        }
        self.ensure_overlay_seeded();
        let effect = {
            let mut st = self.lock();
            let effect = st.queue_overlay.clear_manual();
            st.queue = st.queue_overlay.to_queue_state(true);
            effect
        };
        if effect.changed {
            self.push_overlay_to_engine();
        }
        Ok(())
    }

    fn cache_info(&self) -> BackendResult<CacheInfo> {
        let Some(raw) = self.lock().cache_path.clone() else {
            return Ok(CacheInfo {
                path: String::new(),
                exists: false,
                bytes: 0,
                files: 0,
                limit_bytes: Some(AUDIO_CACHE_LIMIT_BYTES),
                note: Some("No audio cache folder is set. Choose a cache folder in Settings to enable the encrypted audio cache.".into()),
            });
        };
        let path = PathBuf::from(&raw);
        let exists = path.exists();
        let mut files = 0u64;
        let mut bytes = 0u64;
        if path.is_dir() {
            for entry in walkdir::WalkDir::new(&path)
                .into_iter()
                .filter_map(Result::ok)
            {
                if entry.file_type().is_file() {
                    files = files.saturating_add(1);
                    bytes = bytes.saturating_add(entry.metadata().map_or(0, |m| m.len()));
                }
            }
        }
        Ok(CacheInfo {
            path: raw,
            exists,
            bytes,
            files,
            limit_bytes: Some(AUDIO_CACHE_LIMIT_BYTES),
            note: Some("Encrypted audio cache: speeds up replay. Tracks still need a network connection to play.".into()),
        })
    }

    fn clear_cache(&mut self) -> BackendResult<()> {
        let Some(raw) = self.lock().cache_path.clone() else {
            return Err("No audio cache folder is set. Choose a cache folder first.".into());
        };
        let path = PathBuf::from(&raw);
        let home = std::env::var("HOME").ok().map(PathBuf::from);
        let is_symlink =
            std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_symlink());
        let shallow_system_path = path.parent().is_none_or(|parent| parent.parent().is_none());
        if raw.trim().is_empty()
            || path == std::path::Path::new("/")
            || path.parent().is_none()
            || shallow_system_path
            || is_symlink
            || home.as_deref() == Some(path.as_path())
        {
            return Err("Refusing to clear this cache path.".into());
        }
        self.shutdown_engine();
        if path.exists() && !path.is_dir() {
            return Err(format!("Cache path is not a directory: {}", path.display()));
        }
        if path.is_dir() {
            let entries = std::fs::read_dir(&path)
                .map_err(|err| format!("could not read cache {}: {err}", path.display()))?;
            for entry in entries {
                let entry = entry.map_err(|err| format!("could not read cache entry: {err}"))?;
                let entry_path = entry.path();
                let meta = std::fs::symlink_metadata(&entry_path)
                    .map_err(|err| format!("could not inspect {}: {err}", entry_path.display()))?;
                if meta.file_type().is_symlink() || meta.is_file() {
                    std::fs::remove_file(&entry_path).map_err(|err| {
                        format!("could not remove {}: {err}", entry_path.display())
                    })?;
                } else if meta.is_dir() {
                    std::fs::remove_dir_all(&entry_path).map_err(|err| {
                        format!("could not remove {}: {err}", entry_path.display())
                    })?;
                }
            }
        }
        Ok(())
    }

    fn prefetch(&mut self, tracks: &[Track]) -> BackendResult<PrefetchReport> {
        if tracks.is_empty() {
            return Err("No tracks to prefetch".into());
        }
        let requested = tracks.len() as u32;
        let uris: Vec<String> = tracks.iter().map(|track| track.uri.clone()).collect();
        let plan = plan_prefetch(&uris);
        if plan.is_empty() {
            return Err("No streamable Spotify tracks to prefetch".into());
        }
        #[cfg(feature = "streaming")]
        {
            if !self.config.enable_streaming {
                return Err("Prefetch needs streaming playback enabled in this build and settings. Encrypted cache bytes still need a network connection for playback keys.".into());
            }
            let Some(engine) = self.engine.as_mut() else {
                return Err("Prefetch needs the integrated Spotify engine. Start playback on Spline first so its session and audio cache are available. Cached bytes stay encrypted and still need network audio keys.".into());
            };
            let accepted = map_err(engine.prefetch_tracks(plan))?;
            let accepted = accepted.min(PREFETCH_MAX_TRACKS as u32);
            Ok(PrefetchReport {
                requested,
                accepted,
                message: Some("Warming the encrypted audio cache in the background. Cached audio speeds up replay only; playback still fetches audio keys online.".into()),
            })
        }
        #[cfg(not(feature = "streaming"))]
        {
            let _ = (requested, plan);
            Err("Prefetch is not available in this build (streaming feature is off). Encrypted cache bytes still need a network connection for playback keys.".into())
        }
    }

    fn offline_state(&self) -> OfflineState {
        #[cfg(feature = "streaming")]
        if let Some(engine) = self.engine.as_ref() {
            let status = engine.status();
            let error = sanitize_playback_error(
                status
                    .error
                    .clone()
                    .or_else(|| self.lock().last_playback_error.clone()),
            );
            if status.connected {
                return OfflineState {
                    offline: false,
                    reason: error,
                    engine_connected: Some(true),
                    can_play_streaming: self.is_authed(),
                    can_play_local: true,
                };
            }
            let offline =
                error.is_some() || status.last_event.as_deref() == Some("session_disconnected");
            return OfflineState {
                offline,
                reason: error.or_else(|| {
                    if offline {
                        Some("Spotify streaming engine is not connected.".into())
                    } else {
                        None
                    }
                }),
                engine_connected: Some(false),
                can_play_streaming: !offline && self.is_authed(),
                can_play_local: true,
            };
        }
        OfflineState {
            offline: false,
            reason: sanitize_playback_error(self.lock().last_playback_error.clone()),
            engine_connected: None,
            can_play_streaming: self.is_authed(),
            can_play_local: true,
        }
    }

    fn platform_info(&self) -> PlatformInfo {
        let mut capabilities = std::collections::BTreeMap::new();
        capabilities.insert("native".into(), true);
        capabilities.insert("spotify".into(), self.is_authed());
        capabilities.insert("streaming".into(), cfg!(feature = "streaming"));
        capabilities.insert("devices".into(), true);
        capabilities.insert("lyrics".into(), true);
        capabilities.insert("search".into(), true);
        capabilities.insert("playlists".into(), true);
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
            let st = self.local_audio.status();
            let mut player = self.lock();
            if st.duration_ms > 0 {
                player.player.duration_ms = st.duration_ms;
            }
            player.player.progress_ms = if st.ended && player.player.duration_ms > 0 {
                player.player.duration_ms
            } else {
                st.progress_ms
            };
            let next_paused = st.paused || !st.active || st.ended;
            let changed = player.player.paused != next_paused;
            player.player.paused = next_paused;
            if st.ended {
                drop(player);
                self.local_audio.stop();
            }
            let progress = {
                let st = self.lock();
                (st.player.progress_ms, st.player.duration_ms)
            };
            return TickOutcome {
                progress: Some(progress),
                player_changed: changed,
                queue_changed: false,
            };
        }
        if !self.is_authed() {
            return TickOutcome::default();
        }
        #[cfg(feature = "streaming")]
        self.warm_playback();
        let mut player_changed = self.apply_engine_status();
        let mut queue_changed = false;
        #[cfg(feature = "streaming")]
        if self.engine_running() && self.maybe_retry_context_fallback() {
            player_changed = true;
        }
        #[cfg(feature = "streaming")]
        if self.maybe_retry_pending_liked() {
            player_changed = true;
        }
        if self.engine_running() {
            queue_changed |= self.sync_engine_overlay();
            if self.maybe_autoplay() {
                queue_changed = true;
                player_changed = true;
            }
        }
        {
            let mut st = self.lock();
            if st.player.track.is_some() && !st.player.paused {
                let dur = st.player.duration_ms;
                let next = st.player.progress_ms.saturating_add(elapsed_ms);
                st.player.progress_ms = if dur > 0 { next.min(dur) } else { next };
            }
        }
        let interval = self.poll_interval();
        let api_hold = self.api.rate_limit_gate().is_hold();
        let due = {
            let st = self.lock();
            st.last_poll.is_none_or(|t| t.elapsed() >= interval)
        };
        if due && !api_hold {
            if let Ok(changed) = self.poll_player(true) {
                player_changed |= changed;
            }
        }
        let queue_visible = self.queue_visible.load(Ordering::Relaxed);
        let queue_due = queue_visible && !self.internal.spclient_gate().is_hold() && {
            let st = self.lock();
            st.last_queue_poll.is_none_or(|t| t.elapsed() >= QUEUE_POLL)
        };
        if queue_due {
            if let Ok(changed) = self.refresh_queue(true) {
                queue_changed |= changed;
            }
        }
        let st = self.lock();
        let progress = if st.player.track.is_some() {
            Some((st.player.progress_ms, st.player.duration_ms))
        } else {
            None
        };
        TickOutcome {
            progress,
            player_changed,
            queue_changed,
        }
    }
}

#[cfg(all(test, feature = "streaming"))]
mod playback_tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{
        AtomicBool as TestAtomicBool, AtomicU64, AtomicUsize, Ordering as TestOrdering,
    };
    use std::sync::Mutex as TestMutex;

    use crate::spotify::auth::{unix_now, Token, TOKEN_STORE_KEY, WEB_TOKEN_STORE_KEY};
    use crate::spotify::config::{
        SpotifyConfig, STREAMING_CLIENT_ID, STREAMING_REDIRECT_URI, WEB_API_CLIENT_ID,
        WEB_API_REDIRECT_URI,
    };
    use crate::spotify::http::RateLimitPolicy;
    use crate::spotify::internal::{
        InternalEndpoints, SessionTokenProvider, SessionTokens, WEB_COOKIE_KEY,
    };
    use crate::storage::{MemorySecretStore, SecretStore};

    struct StaticSessionProvider;

    impl SessionTokenProvider for StaticSessionProvider {
        fn is_available(&self) -> bool {
            true
        }

        fn cached(&self) -> Option<SessionTokens> {
            Some(SessionTokens {
                bearer: "session-bearer-test".into(),
                client_token: "session-client-test".into(),
                expires_at_ms: u64::MAX,
            })
        }

        fn refresh(&self) -> Option<SessionTokens> {
            self.cached()
        }

        fn invalidate(&self) {}

        fn username(&self) -> Option<String> {
            Some("alex".into())
        }
    }

    struct MiniServer {
        base: String,
        requests: Arc<TestMutex<Vec<String>>>,
        stop: Arc<TestAtomicBool>,
        handle: Option<std::thread::JoinHandle<()>>,
    }

    impl MiniServer {
        fn start<F>(handler: F) -> Self
        where
            F: Fn(&str) -> (u16, String) + Send + Sync + 'static,
        {
            let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind test server");
            listener.set_nonblocking(true).expect("nonblocking");
            let addr = listener.local_addr().expect("addr");
            let requests = Arc::new(TestMutex::new(Vec::new()));
            let stop = Arc::new(TestAtomicBool::new(false));
            let handler = Arc::new(handler);
            let reqs = Arc::clone(&requests);
            let stop_worker = Arc::clone(&stop);
            let handle = std::thread::spawn(move || {
                while !stop_worker.load(TestOrdering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                            let mut buf = Vec::new();
                            let mut tmp = [0u8; 4096];
                            let deadline = Instant::now() + Duration::from_secs(2);
                            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                                if stop_worker.load(TestOrdering::SeqCst)
                                    || Instant::now() >= deadline
                                {
                                    break;
                                }
                                match stream.read(&mut tmp) {
                                    Ok(0) => break,
                                    Ok(n) => buf.extend_from_slice(&tmp[..n]),
                                    Err(err)
                                        if matches!(
                                            err.kind(),
                                            std::io::ErrorKind::WouldBlock
                                                | std::io::ErrorKind::TimedOut
                                                | std::io::ErrorKind::Interrupted
                                        ) =>
                                    {
                                        continue;
                                    }
                                    Err(_) => break,
                                }
                                if buf.len() > 65_536 {
                                    break;
                                }
                            }
                            let head = String::from_utf8_lossy(&buf);
                            let target = head
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .unwrap_or("/");
                            let path = target.split('?').next().unwrap_or("/").to_string();
                            if let Ok(mut list) = reqs.lock() {
                                list.push(path.clone());
                            }
                            let (status, body) = handler(&path);
                            let reason = match status {
                                200 => "OK",
                                404 => "Not Found",
                                _ => "Status",
                            };
                            let retry_header = if status == 429 {
                                "retry-after: 2\r\n"
                            } else {
                                ""
                            };
                            let response = format!(
                                "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\n{retry_header}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                                body.len()
                            );
                            let _ = stream.write_all(response.as_bytes());
                            let _ = stream.flush();
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                base: format!("http://{addr}"),
                requests,
                stop,
                handle: Some(handle),
            }
        }

        fn requests(&self) -> Vec<String> {
            self.requests
                .lock()
                .map_or_else(|err| err.into_inner().clone(), |list| list.clone())
        }
    }

    impl Drop for MiniServer {
        fn drop(&mut self) {
            self.stop.store(true, TestOrdering::SeqCst);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    #[derive(Default)]
    struct FakeEngineState {
        play_queues: Mutex<Vec<(Vec<String>, usize, bool)>>,
        play_contexts: Mutex<Vec<(String, Option<String>, bool)>>,
        commands: Mutex<Vec<String>>,
        status: Mutex<EngineStatus>,
    }

    impl FakeEngineState {
        fn last_play(&self) -> (Vec<String>, usize, bool) {
            self.play_queues
                .lock()
                .map_or_else(|err| err.into_inner().clone(), |list| list.clone())
                .last()
                .cloned()
                .expect("a play_queue command")
        }

        fn play_count(&self) -> usize {
            self.play_queues
                .lock()
                .map_or_else(|err| err.into_inner().len(), |list| list.len())
        }

        fn last_context(&self) -> (String, Option<String>, bool) {
            self.play_contexts
                .lock()
                .map_or_else(|err| err.into_inner().clone(), |list| list.clone())
                .last()
                .cloned()
                .expect("a play_context command")
        }

        fn context_count(&self) -> usize {
            self.play_contexts
                .lock()
                .map_or_else(|err| err.into_inner().len(), |list| list.len())
        }

        fn commands(&self) -> Vec<String> {
            self.commands
                .lock()
                .map_or_else(|err| err.into_inner().clone(), |list| list.clone())
        }
    }

    struct FakeEngine {
        state: Arc<FakeEngineState>,
    }

    impl FakeEngine {
        fn record(&self, label: &str) {
            if let Ok(mut list) = self.state.commands.lock() {
                list.push(label.to_string());
            }
        }
    }

    impl EngineBackend for FakeEngine {
        fn device_id(&self) -> String {
            "fake-device".into()
        }

        fn status(&self) -> EngineStatus {
            self.state
                .status
                .lock()
                .map_or_else(|err| err.into_inner().clone(), |status| status.clone())
        }

        fn play_queue(
            &self,
            uris: Vec<String>,
            start_index: usize,
            start_playing: bool,
        ) -> SpotifyResult<()> {
            if let Ok(mut list) = self.state.play_queues.lock() {
                list.push((uris, start_index, start_playing));
            }
            Ok(())
        }

        fn play_context(
            &self,
            context_uri: String,
            playing_uri: Option<String>,
            start_playing: bool,
        ) -> SpotifyResult<()> {
            if let Ok(mut list) = self.state.play_contexts.lock() {
                list.push((context_uri, playing_uri, start_playing));
            }
            Ok(())
        }

        fn push_set_queue(
            &self,
            _next: Vec<EngineQueuePushEntry>,
            _prev: Vec<EngineQueuePushEntry>,
            _queue_revision: String,
        ) -> SpotifyResult<()> {
            self.record("set_queue");
            Ok(())
        }

        fn pause(&self) -> SpotifyResult<()> {
            self.record("pause");
            Ok(())
        }

        fn resume(&self) -> SpotifyResult<()> {
            self.record("resume");
            Ok(())
        }

        fn next(&self) -> SpotifyResult<()> {
            self.record("next");
            Ok(())
        }

        fn previous(&self) -> SpotifyResult<()> {
            self.record("previous");
            Ok(())
        }

        fn seek(&self, _position_ms: u64) -> SpotifyResult<()> {
            self.record("seek");
            Ok(())
        }

        fn set_volume(&self, _volume: f64) -> SpotifyResult<()> {
            self.record("set_volume");
            Ok(())
        }

        fn set_shuffle(&self, _on: bool) -> SpotifyResult<()> {
            self.record("shuffle");
            Ok(())
        }

        fn set_repeat(&self, _mode: &str) -> SpotifyResult<()> {
            self.record("repeat");
            Ok(())
        }

        fn set_audio_settings(&mut self, _settings: AudioSettings) {}

        fn prefetch_tracks(&mut self, _uris: Vec<String>) -> SpotifyResult<u32> {
            Ok(0)
        }

        fn clear_error(&self) {
            if let Ok(mut status) = self.state.status.lock() {
                status.error = None;
                status.last_command_error = None;
            }
        }

        fn shutdown(&mut self) {
            self.record("shutdown");
        }
    }

    fn wire_track(id: &str, name: &str) -> Value {
        json!({
            "id": id,
            "uri": format!("spotify:track:{id}"),
            "name": name,
            "artists": [],
            "duration_ms": 1000
        })
    }

    fn token_for(client_id: &str, redirect_uri: &str) -> Token {
        Token {
            access_token: "test-token".into(),
            token_type: "Bearer".into(),
            refresh_token: None,
            scope: Some("streaming".into()),
            expires_at: unix_now() + 3600,
            client_id: Some(client_id.into()),
            redirect_uri: Some(redirect_uri.into()),
        }
    }

    fn backend_with_fake_engine(base: &str, state: Arc<FakeEngineState>) -> RealBackend {
        let mut config = SpotifyConfig::default().normalized();
        config.api_base = format!("{base}/v1");
        config.enable_streaming = true;
        config.prefer_internal_search = false;
        let store = Arc::new(MemorySecretStore::default());
        let web = token_for(WEB_API_CLIENT_ID, WEB_API_REDIRECT_URI);
        let streaming = token_for(STREAMING_CLIENT_ID, STREAMING_REDIRECT_URI);
        store
            .set(WEB_TOKEN_STORE_KEY, &serde_json::to_string(&web).unwrap())
            .unwrap();
        store
            .set(TOKEN_STORE_KEY, &serde_json::to_string(&streaming).unwrap())
            .unwrap();
        let typed: Arc<dyn SecretStore> = store;
        let mut backend = RealBackend::with_config(config, Some(typed));
        backend.engine = Some(Box::new(FakeEngine { state }));
        backend
    }

    #[test]
    fn local_play_queue_selection_for_track_context_liked_and_offset() {
        let server = MiniServer::start(|path| match path {
            "/v1/me/tracks" => (
                200,
                json!({
                    "items": [
                        { "track": wire_track("t1", "One") },
                        { "track": wire_track("t2", "Two") }
                    ],
                    "total": 2,
                    "next": null
                })
                .to_string(),
            ),
            _ => (
                404,
                json!({ "error": { "status": 404, "message": "Device not found" } }).to_string(),
            ),
        });
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));

        backend.play_uri("spotify:track:t9", None).unwrap();
        let (uris, index, playing) = state.last_play();
        assert_eq!(uris, vec!["spotify:track:t9".to_string()]);
        assert_eq!(index, 0);
        assert!(playing);
        assert_eq!(state.context_count(), 0);
        let player = backend.player_state();
        assert_eq!(player.track.as_ref().unwrap().uri, "spotify:track:t9");
        assert!(!player.paused, "optimistic state shows the track playing");

        backend.next().unwrap();
        backend.back().unwrap();

        // A playlist context loads directly by URI and never fetches its tracks.
        backend.play_uri("spotify:playlist:p1", None).unwrap();
        let (context_uri, playing_uri, playing) = state.last_context();
        assert_eq!(context_uri, "spotify:playlist:p1");
        assert_eq!(playing_uri, None);
        assert!(playing);
        assert_eq!(state.play_count(), 1, "context load does not use PlayQueue");
        assert_eq!(
            backend.player_state().context.unwrap().uri,
            "spotify:playlist:p1"
        );

        // Liked songs resolve to explicit track URIs.
        backend.play_uri("spotify:collection:tracks", None).unwrap();
        let (uris, index, _) = state.last_play();
        assert_eq!(
            uris,
            vec![
                "spotify:track:t1".to_string(),
                "spotify:track:t2".to_string()
            ]
        );
        assert_eq!(index, 0);
        assert_eq!(state.context_count(), 1);

        // A track with an album context uses PlayingTrack::Uri and no album fetch.
        backend
            .play_uri("spotify:track:t2", Some("spotify:album:a1"))
            .unwrap();
        let (context_uri, playing_uri, playing) = state.last_context();
        assert_eq!(context_uri, "spotify:album:a1");
        assert_eq!(playing_uri.as_deref(), Some("spotify:track:t2"));
        assert!(playing);
        assert_eq!(
            state.play_count(),
            2,
            "context offset does not resolve the album"
        );
        let player = backend.player_state();
        assert_eq!(player.track.as_ref().unwrap().uri, "spotify:track:t2");
        assert_eq!(player.context.unwrap().uri, "spotify:album:a1");
        assert!(!player.paused);

        backend.pause().unwrap();
        backend.play().unwrap();
        backend.seek(1234).unwrap();
        backend.set_volume(0.5).unwrap();
        backend.set_shuffle(true).unwrap();
        backend.set_repeat("track").unwrap();
        let commands = state.commands();
        for expected in [
            "next",
            "previous",
            "pause",
            "resume",
            "seek",
            "set_volume",
            "shuffle",
            "repeat",
        ] {
            assert!(
                commands.iter().any(|c| c == expected),
                "missing command {expected}: {commands:?}"
            );
        }
        assert_eq!(
            server.requests(),
            vec!["/v1/me/tracks".to_string()],
            "only liked songs resolve a list; playlist and album contexts load by URI"
        );
        assert!(
            server
                .requests()
                .iter()
                .all(|path| !path.starts_with("/v1/me/player")),
            "local controls must not use Web API device commands: {:?}",
            server.requests()
        );
    }

    #[test]
    fn context_only_snapshot_seeds_overlay_and_queue_controls() {
        use crate::spotify::streaming::EngineQueueTrack;

        let server = MiniServer::start(|_| (404, "{}".to_string()));
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));
        {
            let mut status = state.status.lock().unwrap();
            status.queue_snapshot = Some(EngineQueueSnapshot {
                context_uri: "spotify:playlist:p1".into(),
                current: Some(EngineQueueTrack {
                    uri: "spotify:track:t1".into(),
                    provider: "context".into(),
                }),
                next: vec![
                    EngineQueueTrack {
                        uri: "spotify:track:t2".into(),
                        provider: "context".into(),
                    },
                    EngineQueueTrack {
                        uri: "spotify:track:t3".into(),
                        provider: "context".into(),
                    },
                ],
                prev: Vec::new(),
                queue_revision: "rev".into(),
            });
        }
        let _ = backend.tick(0);
        let queue = backend.queue_state();
        assert_eq!(queue.context_uri, "spotify:playlist:p1");
        assert_eq!(queue.current.unwrap().track.uri, "spotify:track:t1");
        assert_eq!(queue.next.len(), 2);
        assert_eq!(queue.next[0].track.uri, "spotify:track:t2");
        assert!(queue.can_reorder);

        backend
            .queue_add(placeholder_track_for_uri("spotify:track:t4"), "next")
            .unwrap();
        let queue = backend.queue_state();
        assert_eq!(queue.next[0].track.uri, "spotify:track:t4");

        backend.next().unwrap();
        let queue = backend.queue_state();
        assert_eq!(queue.current.unwrap().track.uri, "spotify:track:t4");
        assert!(state
            .commands()
            .iter()
            .any(|command| command == "set_queue"));
        assert!(
            server.requests().iter().all(|path| !path.starts_with("/v1/playlists/")
                && !path.starts_with("/v1/albums/")),
            "snapshot queue seeding needs no context list fetch: {:?}",
            server.requests()
        );
    }

    #[test]
    fn context_unavailable_falls_back_to_resolved_tracks_once() {
        let server = MiniServer::start(|path| match path {
            "/v1/playlists/p1" => (
                200,
                json!({
                    "id": "p1",
                    "uri": "spotify:playlist:p1",
                    "name": "Road Trip",
                    "owner": { "id": "me1", "display_name": "Alex" },
                    "tracks": {
                        "total": 3,
                        "items": [
                            { "track": wire_track("t1", "One") },
                            { "track": wire_track("t2", "Two") },
                            { "track": wire_track("t3", "Three") }
                        ]
                    },
                    "public": false,
                    "collaborative": false
                })
                .to_string(),
            ),
            _ => (
                404,
                json!({ "error": { "status": 404, "message": "Not Found" } }).to_string(),
            ),
        });
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));

        backend.play_uri("spotify:playlist:p1", None).unwrap();
        assert_eq!(state.context_count(), 1);
        assert_eq!(state.play_count(), 0);
        assert!(
            backend.player_state().loading,
            "context playback starts loading"
        );

        {
            let mut status = state.status.lock().unwrap();
            status.seq = 1;
            status.last_event = Some("unavailable".into());
            status.error = Some(
                "Spotify could not play this track: Fetching https://cdn failed with error StatusCode(403)"
                    .into(),
            );
        }
        let _ = backend.tick(0);
        assert_eq!(state.play_count(), 1, "one fallback PlayQueue retry");
        let (uris, index, playing) = state.last_play();
        assert_eq!(
            uris,
            vec![
                "spotify:track:t1".to_string(),
                "spotify:track:t2".to_string(),
                "spotify:track:t3".to_string()
            ]
        );
        assert_eq!(index, 0);
        assert!(playing);
        assert_eq!(
            backend.player_state().track.as_ref().unwrap().uri,
            "spotify:track:t1"
        );
        assert!(!backend.player_state().loading);
        assert!(
            backend.playback_error().is_none(),
            "retry hides the old error while it runs"
        );
        assert_eq!(
            server
                .requests()
                .iter()
                .filter(|path| path.as_str() == "/v1/playlists/p1")
                .count(),
            1
        );

        {
            let mut status = state.status.lock().unwrap();
            status.seq = 2;
            status.last_event = Some("unavailable".into());
            status.error = Some(
                "Spotify could not play this track: Unable to read audio file: Symphonia decode failed"
                    .into(),
            );
        }
        let _ = backend.tick(0);
        assert_eq!(state.play_count(), 1, "fallback retries only once");
        let player = backend.player_state();
        assert!(!player.loading);
        assert!(player.paused);
        let error = backend.playback_error().expect("final playback error");
        assert!(error.contains("Symphonia decode failed"), "{error}");
        assert_eq!(
            server
                .requests()
                .iter()
                .filter(|path| path.as_str() == "/v1/playlists/p1")
                .count(),
            1,
            "no second context fetch"
        );
    }

    #[test]
    fn context_fallback_uses_single_track_when_context_list_fails() {
        let server = MiniServer::start(|_| {
            (
                404,
                json!({ "error": { "status": 404, "message": "Not Found" } }).to_string(),
            )
        });
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));

        backend
            .play_uri("spotify:track:t2", Some("spotify:album:a1"))
            .unwrap();
        assert_eq!(state.context_count(), 1);
        assert_eq!(state.play_count(), 0);

        {
            let mut status = state.status.lock().unwrap();
            status.seq = 1;
            status.last_event = Some("unavailable".into());
            status.error = Some(
                "Spotify could not play this track: Unable to load encrypted file: Connection refused"
                    .into(),
            );
        }
        let _ = backend.tick(0);
        assert_eq!(state.play_count(), 1, "single-track fallback PlayQueue");
        let (uris, index, playing) = state.last_play();
        assert_eq!(uris, vec!["spotify:track:t2".to_string()]);
        assert_eq!(index, 0);
        assert!(playing);
        assert!(server.requests().iter().any(|path| path == "/v1/albums/a1"));
        assert!(backend.playback_error().is_none());
    }

    #[test]
    fn context_timeout_falls_back_and_clears_loading_on_failure() {
        let server = MiniServer::start(|path| match path {
            "/v1/playlists/p1" => (
                200,
                json!({
                    "id": "p1",
                    "uri": "spotify:playlist:p1",
                    "name": "Road Trip",
                    "tracks": {
                        "total": 1,
                        "items": [{ "track": wire_track("t1", "One") }]
                    }
                })
                .to_string(),
            ),
            _ => (
                404,
                json!({ "error": { "status": 404, "message": "Not Found" } }).to_string(),
            ),
        });
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));

        backend.play_uri("spotify:playlist:p1", None).unwrap();
        {
            // A stale "playing" event from the previous track must not block timeout.
            let mut status = state.status.lock().unwrap();
            status.seq = 0;
            status.last_event = Some("playing".into());
        }
        backend
            .context_fallback
            .as_mut()
            .expect("context fallback armed")
            .started_at = Instant::now()
            .checked_sub(CONTEXT_FALLBACK_TIMEOUT + Duration::from_millis(1))
            .expect("test clock supports subtraction");
        let _ = backend.tick(0);
        assert_eq!(state.play_count(), 1, "timeout retries once with tracks");
        assert_eq!(state.last_play().0, vec!["spotify:track:t1".to_string()]);

        // A context that cannot resolve keeps the clear error and stops loading.
        let failing_server = MiniServer::start(|_| {
            (
                404,
                json!({ "error": { "status": 404, "message": "Not Found" } }).to_string(),
            )
        });
        let fail_state = Arc::new(FakeEngineState::default());
        let mut failing = backend_with_fake_engine(&failing_server.base, Arc::clone(&fail_state));
        failing.play_uri("spotify:playlist:p1", None).unwrap();
        assert!(failing.player_state().loading);
        failing
            .context_fallback
            .as_mut()
            .expect("context fallback armed")
            .started_at = Instant::now()
            .checked_sub(CONTEXT_FALLBACK_TIMEOUT + Duration::from_millis(1))
            .expect("test clock supports subtraction");
        let _ = failing.tick(0);
        assert_eq!(fail_state.play_count(), 0);
        let player = failing.player_state();
        assert!(!player.loading, "loading stops after fallback failure");
        assert!(player.paused);
        let error = failing.playback_error().expect("clear error");
        assert!(
            error.contains("Spotify could not play this track:"),
            "{error}"
        );
        assert!(
            error.contains("context list") || error.contains("timed out"),
            "{error}"
        );
        assert!(failing.context_fallback.is_none());
    }

    #[test]
    fn web_api_429_does_not_block_spirc_load_and_defers_fallback_with_real_error() {
        let server = MiniServer::start(|_| {
            (
                429,
                json!({"error": {"status": 429, "message": "rate"}}).to_string(),
            )
        });
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));
        let gate = RateLimitGate::new();
        backend = backend.with_rate_limit_gate(gate.clone());

        backend.play_uri("spotify:playlist:p1", None).unwrap();
        assert_eq!(
            state.context_count(),
            1,
            "Spirc context load still runs without Web API"
        );
        assert_eq!(state.play_count(), 0);
        assert!(
            server.requests().is_empty(),
            "context play path must not call Web API first"
        );

        {
            let mut status = state.status.lock().unwrap();
            status.seq = 1;
            status.last_event = Some("unavailable".into());
            status.error = Some(
                "Spotify could not play this track: Fetching https://cdn failed with error StatusCode(403)"
                    .into(),
            );
        }
        let _ = backend.tick(0);
        let error = backend
            .playback_error()
            .expect("real librespot error shown");
        assert!(
            error.contains("StatusCode(403)"),
            "real error must stay visible: {error}"
        );
        assert!(
            !error.to_lowercase().contains("rate limit"),
            "Web API 429 must not replace the librespot error: {error}"
        );
        let pending = backend
            .context_fallback
            .as_ref()
            .expect("fallback stays queued while rate limited");
        assert!(pending.resolve_after.is_some());
        assert_eq!(
            state.play_count(),
            0,
            "fallback waits for Web API availability"
        );
        assert!(gate.is_hold() || !server.requests().is_empty());
    }

    #[test]
    fn engine_unavailable_error_clears_loading_and_reaches_playback_error() {
        let server = MiniServer::start(|_| {
            (
                404,
                json!({ "error": { "status": 404, "message": "Not Found" } }).to_string(),
            )
        });
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));
        backend.play_uri("spotify:track:t1", None).unwrap();
        {
            let mut status = state.status.lock().unwrap();
            status.seq = 1;
            status.last_event = Some("unavailable".into());
            status.error = Some(
                "Spotify could not play this track: Unable to load encrypted file: 403 Forbidden"
                    .into(),
            );
        }
        let _ = backend.tick(0);
        let player = backend.player_state();
        assert!(!player.loading);
        assert_eq!(
            backend.playback_error().as_deref(),
            Some("Spotify could not play this track: Unable to load encrypted file: 403 Forbidden")
        );
        assert_eq!(
            backend.offline_state().reason.as_deref(),
            backend.playback_error().as_deref()
        );
    }

    #[test]
    fn playback_prewarm_is_background_and_idempotent() {
        let server = MiniServer::start(|_| (404, "{}".to_string()));
        let state = Arc::new(FakeEngineState::default());
        let mut warm = backend_with_fake_engine(&server.base, Arc::clone(&state));
        warm.warm_playback();
        let _ = warm.tick(0);
        assert_eq!(
            warm.prewarm_attempts, 0,
            "an existing engine is not started again"
        );

        let store = Arc::new(MemorySecretStore::default());
        let web = token_for(WEB_API_CLIENT_ID, WEB_API_REDIRECT_URI);
        store
            .set(WEB_TOKEN_STORE_KEY, &serde_json::to_string(&web).unwrap())
            .unwrap();
        let typed: Arc<dyn SecretStore> = store;
        let mut config = SpotifyConfig::default().normalized();
        config.api_base = format!("{}/v1", server.base);
        config.enable_streaming = true;
        let mut cold = RealBackend::with_config(config, Some(typed));
        cold.warm_playback();
        cold.warm_playback();
        assert_eq!(cold.prewarm_attempts, 1, "prewarm starts only once");
        let started = Instant::now();
        let _ = cold.tick(0);
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "tick stays fast while the engine starts in the background"
        );
        cold.poll_engine_prewarm();
        cold.warm_playback();
        assert_eq!(cold.prewarm_attempts, 1, "prewarm stays idempotent");
    }

    #[test]
    fn local_playback_error_is_exposed_to_ui() {
        let mut config = SpotifyConfig::default().normalized();
        config.api_base = "http://127.0.0.1:1/v1".into();
        config.enable_streaming = true;
        let store: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
        let mut backend = RealBackend::with_config(config, Some(store));
        let _ = backend.play_uri("spotify:track:t1", None).unwrap_err();
        let error = backend.playback_error().expect("playback error");
        assert!(
            error.contains("missing") || error.contains("credentials"),
            "{error}"
        );
        assert_eq!(
            backend.offline_state().reason.as_deref(),
            Some(error.as_str())
        );
    }

    #[test]
    fn local_engine_start_failure_returns_clear_error() {
        let mut config = SpotifyConfig::default().normalized();
        config.api_base = "http://127.0.0.1:1/v1".into();
        config.enable_streaming = true;
        let store: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::default());
        let mut backend = RealBackend::with_config(config, Some(store));
        let err = backend.play_uri("spotify:track:t1", None).unwrap_err();
        assert!(
            err.contains("missing") || err.contains("credentials"),
            "unexpected error: {err}"
        );
        assert!(!err.contains("Device not found"), "{err}");
        assert!(!backend.engine_running());
    }

    #[test]
    fn local_engine_never_sends_remote_device_command() {
        let server = MiniServer::start(|_| {
            (
                404,
                json!({ "error": { "status": 404, "message": "Device not found" } }).to_string(),
            )
        });
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));
        backend.play_uri("spotify:track:t1", None).unwrap();
        assert_eq!(state.play_count(), 1);
        assert!(
            server.requests().is_empty(),
            "no Web API request, especially no remote device play: {:?}",
            server.requests()
        );
    }

    #[test]
    fn internal_only_play_429_still_attempts_spirc_and_keeps_librespot_error() {
        let server = MiniServer::start(|path| {
            if path.starts_with("/v1/") {
                (
                    429,
                    json!({"error": {"status": 429, "message": "web api blocked"}}).to_string(),
                )
            } else {
                (
                    429,
                    json!({"error": {"status": 429, "message": "slow down"}}).to_string(),
                )
            }
        });
        let state = Arc::new(FakeEngineState::default());
        let mut backend = backend_with_fake_engine(&server.base, Arc::clone(&state));
        let endpoints = InternalEndpoints {
            open_base: server.base.clone(),
            pathfinder_url: format!("{}/pathfinder/v2/query", server.base),
            spclient_base: server.base.clone(),
            buddy_base: server.base.clone(),
            clienttoken_url: format!("{}/v1/clienttoken", server.base),
            image_upload_url: format!("{}/v4/playlist", server.base),
            cache_dir: None,
        };
        let internal =
            InternalClient::with_endpoints(endpoints, Arc::new(MemorySecretStore::default()))
                .with_session_tokens(Arc::new(StaticSessionProvider));
        backend = backend.with_internal(internal).with_internal_only(true);

        // Single-track play starts Spirc with no network request at all, even
        // while every HTTP endpoint answers 429.
        backend.play_uri("spotify:track:t1", None).unwrap();
        assert_eq!(state.play_count(), 1, "Spirc load was attempted");
        assert_eq!(state.last_play().0, vec!["spotify:track:t1".to_string()]);
        assert!(
            server.requests().is_empty(),
            "single-track play must not call the network: {:?}",
            server.requests()
        );

        {
            let mut status = state.status.lock().unwrap();
            status.seq = 1;
            status.last_event = Some("unavailable".into());
            status.error = Some(
                "Spotify could not play this track: Unable to load encrypted file: Connection refused"
                    .into(),
            );
        }
        let _ = backend.tick(0);
        let error = backend.playback_error().expect("playback error");
        assert!(error.contains("Connection refused"), "{error}");
        assert!(!error.to_lowercase().contains("rate limit"), "{error}");
        assert!(
            server.requests().is_empty(),
            "tick must not poll the Web API: {:?}",
            server.requests()
        );

        // Context play still attempts Spirc. A later internal 429 defers the
        // fallback and keeps the real librespot error visible.
        backend.play_uri("spotify:playlist:p1", None).unwrap();
        assert_eq!(state.context_count(), 1, "context Spirc load was attempted");
        {
            let mut status = state.status.lock().unwrap();
            status.seq = 2;
            status.last_event = Some("unavailable".into());
            status.error = Some(
                "Spotify could not play this track: Fetching https://cdn failed with error StatusCode(403)"
                    .into(),
            );
        }
        let _ = backend.tick(0);
        let error = backend.playback_error().expect("fallback error");
        assert!(error.contains("StatusCode(403)"), "{error}");
        assert!(
            !error.to_lowercase().contains("spotify rate limit"),
            "rate-limit text must not reach the user: {error}"
        );
        assert!(
            backend
                .context_fallback
                .as_ref()
                .is_some_and(|pending| pending.resolve_after.is_some()),
            "internal 429 defers fallback resolution"
        );
        let paths: Vec<String> = server.requests();
        assert!(
            paths.iter().all(|path| !path.starts_with("/v1/")),
            "playback fallback must not call api.spotify.com/v1: {paths:?}"
        );
    }

    #[test]
    fn tick_autoplay_defers_when_only_uncached_cookie_token_exists() {
        let server = MiniServer::start(|_| (200, "{}".to_string()));
        let state = Arc::new(FakeEngineState::default());
        {
            let mut status = state.status.lock().unwrap();
            status.seq = 1;
            status.last_event = Some("stopped".into());
            status.connected = true;
        }
        let mut config = SpotifyConfig::default().normalized();
        config.api_base = format!("{}/v1", server.base);
        config.enable_streaming = true;
        config.prefer_internal_search = false;
        let store = Arc::new(MemorySecretStore::default());
        store
            .set(
                WEB_TOKEN_STORE_KEY,
                &serde_json::to_string(&token_for(WEB_API_CLIENT_ID, WEB_API_REDIRECT_URI))
                    .unwrap(),
            )
            .unwrap();
        store
            .set(
                TOKEN_STORE_KEY,
                &serde_json::to_string(&token_for(STREAMING_CLIENT_ID, STREAMING_REDIRECT_URI))
                    .unwrap(),
            )
            .unwrap();
        store.set(WEB_COOKIE_KEY, "stale-cookie").unwrap();
        let typed: Arc<dyn SecretStore> = store;
        let endpoints = InternalEndpoints {
            open_base: server.base.clone(),
            pathfinder_url: format!("{}/pathfinder/v2/query", server.base),
            spclient_base: server.base.clone(),
            buddy_base: server.base.clone(),
            clienttoken_url: format!("{}/v1/clienttoken", server.base),
            image_upload_url: format!("{}/v4/playlist", server.base),
            cache_dir: None,
        };
        let internal = InternalClient::with_endpoints(endpoints, Arc::clone(&typed));
        let mut backend = RealBackend::with_config(config, Some(typed))
            .with_internal(internal)
            .with_internal_only(true);
        backend.engine = Some(Box::new(FakeEngine {
            state: Arc::clone(&state),
        }));
        let track = Track {
            id: "t1".into(),
            uri: "spotify:track:t1".into(),
            name: "One".into(),
            artists: vec![],
            album: TrackAlbum {
                id: String::new(),
                uri: String::new(),
                name: String::new(),
                cover: String::new(),
            },
            cover: String::new(),
            duration_ms: 1000,
            explicit: false,
            is_local: false,
            is_playable: true,
            added_at: None,
            popularity: None,
            is_liked: None,
        };
        {
            let mut st = backend.lock();
            st.queue_overlay.seed(
                Some(QueueEntry::new("cur".into(), track, PROVIDER_CONTEXT)),
                vec![],
                vec![],
                "spotify:track:t1",
                "One",
            );
        }
        let _ = backend.tick(0);
        assert!(
            server.requests().is_empty(),
            "worker tick must not mint a cookie token: {:?}",
            server.requests()
        );
        assert_eq!(
            backend.lock().autoplay_handled_seq,
            0,
            "deferred autoplay retries when a cached token is ready"
        );
    }

    #[test]
    fn internal_only_liked_429_defers_retry_then_starts_without_rate_limit_text() {
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_handler = Arc::clone(&calls);
        let ok_body = json!({
            "data": {"me": {"library": {"tracks": {
                "totalCount": 1,
                "pagingInfo": {"offset": 0, "limit": 100},
                "items": [{
                    "addedAt": "2026-01-01T00:00:00Z",
                    "track": {"_uri": "spotify:track:t1", "data": {
                        "__typename": "Track", "id": "t1", "uri": "spotify:track:t1",
                        "name": "Liked One",
                        "artists": {"items": [{"uri": "spotify:artist:a1", "profile": {"name": "Nova Hart"}}]},
                        "albumOfTrack": {"uri": "spotify:album:al1", "name": "Glass Hours",
                            "coverArt": {"sources": [{"url": "https://img/a.jpg", "width": 300, "height": 300}]}},
                        "duration": {"totalMilliseconds": 180_000},
                        "contentRating": {"label": "NONE"},
                        "playability": {"playable": true}
                    }}
                }]
            }}}}
        })
        .to_string();
        let server = MiniServer::start(move |path| {
            if path == "/pathfinder/v2/query" {
                let call = calls_handler.fetch_add(1, TestOrdering::SeqCst);
                if call == 0 {
                    return (
                        429,
                        json!({"error": {"status": 429, "message": "slow down"}}).to_string(),
                    );
                }
                return (200, ok_body.clone());
            }
            (404, "{}".to_string())
        });
        let state = Arc::new(FakeEngineState::default());
        let now_ms = Arc::new(AtomicU64::new(0));
        let clock = Arc::clone(&now_ms);
        let gate = RateLimitGate::with_clock(
            RateLimitPolicy {
                margin_secs: 0,
                min_backoff_secs: 0,
                max_backoff_secs: 3600,
                jitter_ms: 0,
            },
            Arc::new(move || clock.load(TestOrdering::SeqCst)),
        );
        let mut config = SpotifyConfig::default().normalized();
        config.api_base = format!("{}/v1", server.base);
        config.enable_streaming = true;
        config.prefer_internal_search = false;
        let store = Arc::new(MemorySecretStore::default());
        store
            .set(
                WEB_TOKEN_STORE_KEY,
                &serde_json::to_string(&token_for(WEB_API_CLIENT_ID, WEB_API_REDIRECT_URI))
                    .unwrap(),
            )
            .unwrap();
        store
            .set(
                TOKEN_STORE_KEY,
                &serde_json::to_string(&token_for(STREAMING_CLIENT_ID, STREAMING_REDIRECT_URI))
                    .unwrap(),
            )
            .unwrap();
        let typed: Arc<dyn SecretStore> = store;
        let endpoints = InternalEndpoints {
            open_base: server.base.clone(),
            pathfinder_url: format!("{}/pathfinder/v2/query", server.base),
            spclient_base: server.base.clone(),
            buddy_base: server.base.clone(),
            clienttoken_url: format!("{}/v1/clienttoken", server.base),
            image_upload_url: format!("{}/v4/playlist", server.base),
            cache_dir: None,
        };
        let internal = InternalClient::with_endpoints(endpoints, Arc::clone(&typed))
            .with_session_tokens(Arc::new(StaticSessionProvider))
            .with_rate_limit_gate(gate.clone());
        let mut backend = RealBackend::with_config(config, Some(typed))
            .with_internal(internal)
            .with_internal_only(true);
        backend.engine = Some(Box::new(FakeEngine {
            state: Arc::clone(&state),
        }));

        backend
            .play_uri("spotify:collection:tracks", None)
            .expect("deferred liked play returns without error");
        assert_eq!(calls.load(TestOrdering::SeqCst), 1);
        assert_eq!(
            state.play_count(),
            0,
            "no Spirc load before liked tracks resolve"
        );
        assert!(!backend.player_state().loading, "loading is not stuck");
        let error = backend.playback_error().expect("non-rate-limit message");
        assert!(!error.to_lowercase().contains("rate limit"), "{error}");
        assert!(backend.pending_liked_play.is_some());
        assert!(gate.is_hold());

        // Before the hold ends, tick must not retry or call the network.
        let _ = backend.tick(0);
        assert_eq!(calls.load(TestOrdering::SeqCst), 1);
        assert_eq!(state.play_count(), 0);

        // End the countdown and let the deferred retry probe once and start.
        now_ms.store(5_000, TestOrdering::SeqCst);
        backend
            .pending_liked_play
            .as_mut()
            .expect("deferred liked play")
            .resolve_after = Some(
            Instant::now()
                .checked_sub(Duration::from_millis(1))
                .expect("test clock supports subtraction"),
        );
        let _ = backend.tick(0);
        assert_eq!(calls.load(TestOrdering::SeqCst), 2);
        assert_eq!(state.play_count(), 1, "deferred liked play starts Spirc");
        let (uris, index, playing) = state.last_play();
        assert_eq!(uris, vec!["spotify:track:t1".to_string()]);
        assert_eq!(index, 0);
        assert!(playing);
        assert!(backend.pending_liked_play.is_none());
        assert!(!backend.player_state().loading);
        assert!(
            backend.playback_error().is_none(),
            "deferred retry clears error"
        );
        assert!(
            server
                .requests()
                .iter()
                .all(|path| !path.starts_with("/v1/")),
            "liked retry must not call api.spotify.com/v1: {:?}",
            server.requests()
        );
    }
}
