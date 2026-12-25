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
use crate::spotify::internal_api;
use crate::spotify::lyrics::{self, LyricsService};
#[cfg(feature = "streaming")]
use crate::spotify::streaming::{EngineQueuePushEntry, EngineQueueSnapshot, StreamingEngine};
use crate::storage::{FileSecretStore, MemorySecretStore, SecretStore};

const REMOTE_POLL: Duration = Duration::from_millis(1000);
const REMOTE_IDLE_POLL: Duration = Duration::from_secs(10);
const STREAM_POLL: Duration = Duration::from_secs(5);
const QUEUE_POLL: Duration = Duration::from_secs(20);
const AUDIO_SETTINGS_KEY: &str = "spline.audio.settings";
const AUDIO_CACHE_PATH_KEY: &str = "spline.audio.cache_path";
const AUDIO_CACHE_LIMIT_BYTES: u64 = 5 * 1024 * 1024 * 1024;
const BROWSE_CACHE_TTL: Duration = Duration::from_mins(15);
const PROFILE_CACHE_TTL: Duration = Duration::from_mins(5);
const LONG_CACHE_TTL: Duration = Duration::from_hours(24);
const FRIEND_CACHE_TTL: Duration = Duration::from_secs(30);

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
    devices: Vec<Device>,
    context_names: HashMap<String, String>,
    last_volume: f64,
    history: SearchHistory,
    reports: Vec<LyricsReport>,
    engine_seq: u64,
    audio_settings: AudioSettings,
    cache_path: Option<String>,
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
        self.devices.clear();
        self.context_names.clear();
        self.engine_seq = 0;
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
    login_task: Option<LoginTask>,
    queue_visible: AtomicBool,
    #[cfg(feature = "streaming")]
    engine: Option<StreamingEngine>,
    local_audio: LocalPlayer,
}

impl RealBackend {
    #[must_use]
    pub fn new() -> Self {
        let config = SpotifyConfig::from_env().normalized();
        let store: Arc<dyn SecretStore> = default_secret_store();
        Self::with_config(config, Some(store))
    }

    /// Build with an explicit config and optional secret store. Used by tests.
    #[must_use]
    pub fn with_config(config: SpotifyConfig, store: Option<Arc<dyn SecretStore>>) -> Self {
        let config = config.normalized();
        let store: Arc<dyn SecretStore> = store.unwrap_or_else(default_secret_store);
        let auth = Arc::new(AuthManager::new(config.clone(), Arc::clone(&store)));
        let api = ApiClient::new(config.clone(), Arc::clone(&auth));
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
            login_task: None,
            queue_visible: AtomicBool::new(true),
            #[cfg(feature = "streaming")]
            engine: None,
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

    fn me_id(&self) -> SpotifyResult<String> {
        if let Some(user) = self.lock().me.as_ref() {
            return Ok(user.id.clone());
        }
        let user = self.api.profile()?;
        let id = user.id.clone();
        self.lock().me = Some(user);
        Ok(id)
    }

    fn me_profile(&self) -> SpotifyResult<User> {
        if let Some(user) = self.lock().me.clone() {
            return Ok(user);
        }
        let user = self.api.profile()?;
        self.lock().me = Some(user.clone());
        Ok(user)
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
            self.engine.as_ref().map(|e| e.device_id().to_string())
        }
        #[cfg(not(feature = "streaming"))]
        {
            None
        }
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
                let (settings, cache_path) = {
                    let st = self.lock();
                    (st.audio_settings.clone(), st.cache_path.clone())
                };
                let cache = cache_path.as_deref().map(PathBuf::from);
                match StreamingEngine::start(&self.config, &self.auth, &settings, cache) {
                    Ok(engine) => self.engine = Some(engine),
                    Err(err) => return Err(err.to_string()),
                }
            }
            Ok(self.engine.as_ref().map(|e| e.device_id().to_string()))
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
            if let Some(mut engine) = self.engine.take() {
                engine.shutdown();
            }
        }
    }

    fn poll_player(&self, force: bool) -> SpotifyResult<bool> {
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
                    None => self.api.context_name(&uri).inspect(|name| {
                        self.lock()
                            .context_names
                            .insert(uri.clone(), (*name).clone());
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
                if let Some(id) = track_id_from_uri(uri) {
                    if let Ok(track) = self.api.track(id) {
                        resolved = track;
                    }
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
        st.player_valid = true;
        true
    }

    #[cfg(not(feature = "streaming"))]
    #[allow(clippy::unused_self)]
    fn apply_engine_status(&self) -> bool {
        false
    }

    fn refresh_queue(&self, force: bool) -> SpotifyResult<bool> {
        if !self.is_authed() || self.api.rate_limit_gate().is_hold() {
            return Ok(false);
        }
        if !force {
            let st = self.lock();
            if st.queue_valid && st.last_queue_poll.is_some_and(|t| t.elapsed() < QUEUE_POLL) {
                return Ok(false);
            }
        }
        self.lock().last_queue_poll = Some(Instant::now());
        let (current, next) = self.api.queue()?;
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

    fn ensure_overlay_seeded(&self) {
        if !self.engine_running() {
            return;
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
                return false;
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
            let mut st = self.lock();
            if st.autoplay_handled_seq == status.seq {
                return false;
            }
            st.autoplay_handled_seq = status.seq;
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

    fn fetch_library_state(&self) -> SpotifyResult<LibraryData> {
        let me = self.me_id()?;
        let (data, tracks) = self.api.library_snapshot(&me)?;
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
                if let Ok(Some(track)) = self.api.track(id) {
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
}

#[cfg(feature = "streaming")]
fn is_placeholder_context(uri: &str) -> bool {
    matches!(
        uri,
        "" | "-" | "spotify:webapi" | "spotify:web-api" | "spotify:unknown"
    ) || uri.starts_with("spotify:webapi:")
}

fn normalize_track_uri(input: &str) -> String {
    let trimmed = input.trim();
    format!("spotify:track:{}", bare_id(trimmed, "track"))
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
        if self.current_is_local() {
            return Err("Local files play one track at a time".into());
        }
        if self.engine_running() {
            self.ensure_overlay_seeded();
            let effect = {
                let mut st = self.lock();
                let effect = st.queue_overlay.advance_next();
                st.queue = st.queue_overlay.to_queue_state(true);
                effect
            };
            if effect.changed {
                self.apply_queue_effect(effect)?;
                self.lock().player.progress_ms = 0;
                return Ok(());
            }
        }
        let device = self.target_device();
        map_err(self.api.player_next(device.as_deref()))?;
        self.lock().player.progress_ms = 0;
        Ok(())
    }

    fn back(&mut self) -> BackendResult<()> {
        if self.current_is_local() {
            self.local_audio.seek(0)?;
            self.lock().player.progress_ms = 0;
            return Ok(());
        }
        if self.engine_running() && self.lock().player.progress_ms < 3000 {
            self.ensure_overlay_seeded();
            let effect = {
                let mut st = self.lock();
                let effect = st.queue_overlay.go_back();
                st.queue = st.queue_overlay.to_queue_state(true);
                effect
            };
            if effect.changed {
                self.apply_queue_effect(effect)?;
                self.lock().player.progress_ms = 0;
                return Ok(());
            }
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
        let device = self.target_device();
        map_err(self.api.player_shuffle(on, device.as_deref()))?;
        self.lock().player.shuffle = on;
        Ok(())
    }

    fn set_repeat(&mut self, mode: &str) -> BackendResult<()> {
        if !matches!(mode, "off" | "context" | "track") {
            return Err(format!("Invalid repeat mode: {mode}"));
        }
        let device = self.target_device();
        map_err(self.api.player_repeat(mode, device.as_deref()))?;
        self.lock().player.repeat = mode.to_string();
        Ok(())
    }

    fn set_liked(&mut self, uri: &str, liked: bool) -> BackendResult<()> {
        let id = bare_id(uri, "track").to_string();
        if liked {
            map_err(self.api.save_track(&id))?;
            self.lock().liked_uris.insert(format!("spotify:track:{id}"));
        } else {
            map_err(self.api.remove_track(&id))?;
            self.lock()
                .liked_uris
                .remove(&format!("spotify:track:{id}"));
            self.lock().liked_uris.remove(uri);
        }
        Ok(())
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
        let body = if uri == "spotify:collection:tracks" || uri == "spotify:liked" {
            let tracks = map_err(self.api.saved_tracks())?;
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
        map_err(self.api.player_queue_add(&track.uri))?;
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
        let playlists = map_err(self.api.playlists(&me))?;
        let mut st = self.lock();
        st.saved_playlist_uris = playlists.iter().map(|p| p.uri.clone()).collect();
        Ok(playlists)
    }

    fn library_albums_result(&self) -> BackendResult<Vec<Album>> {
        let albums = map_err(self.api.saved_albums())?;
        let mut st = self.lock();
        st.saved_album_uris = albums.iter().map(|a| a.uri.clone()).collect();
        Ok(albums)
    }

    fn library_artists_result(&self) -> BackendResult<Vec<Artist>> {
        let artists = map_err(self.api.followed_artists())?;
        let mut st = self.lock();
        st.followed_artist_uris = artists.iter().map(|a| a.uri.clone()).collect();
        Ok(artists)
    }

    fn save_track(&mut self, track: Track) -> BackendResult<()> {
        let id = Self::track_id_arg(&track.id, &track.uri).to_string();
        map_err(self.api.save_track(&id))?;
        self.lock().liked_uris.insert(format!("spotify:track:{id}"));
        Ok(())
    }

    fn remove_track(&mut self, track: Track) -> BackendResult<()> {
        let id = Self::track_id_arg(&track.id, &track.uri).to_string();
        map_err(self.api.remove_track(&id))?;
        self.lock()
            .liked_uris
            .remove(&format!("spotify:track:{id}"));
        Ok(())
    }

    fn save_album(&mut self, album: Album) -> BackendResult<()> {
        let id = bare_id(&album.id, "album").to_string();
        map_err(self.api.save_album(&id))?;
        self.lock()
            .saved_album_uris
            .insert(format!("spotify:album:{id}"));
        Ok(())
    }

    fn remove_album(&mut self, album: Album) -> BackendResult<()> {
        let id = bare_id(&album.id, "album").to_string();
        map_err(self.api.remove_album(&id))?;
        self.lock()
            .saved_album_uris
            .remove(&format!("spotify:album:{id}"));
        Ok(())
    }

    fn follow_artist(&mut self, artist: Artist) -> BackendResult<()> {
        let id = bare_id(&artist.id, "artist").to_string();
        map_err(self.api.follow_artist(&id))?;
        self.lock()
            .followed_artist_uris
            .insert(format!("spotify:artist:{id}"));
        Ok(())
    }

    fn unfollow_artist(&mut self, artist: Artist) -> BackendResult<()> {
        let id = bare_id(&artist.id, "artist").to_string();
        map_err(self.api.unfollow_artist(&id))?;
        self.lock()
            .followed_artist_uris
            .remove(&format!("spotify:artist:{id}"));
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
        let me = map_err(self.me_id())?;
        map_err(self.api.playlist_get(bare_id(id, "playlist"), Some(&me)))
    }

    fn playlist_create(
        &mut self,
        name: &str,
        description: Option<&str>,
    ) -> BackendResult<Playlist> {
        let me = map_err(self.me_id())?;
        map_err(self.api.playlist_create(&me, name, description))
    }

    fn playlist_update_details(&mut self, id: &str, patch: PlaylistPatch) -> BackendResult<()> {
        map_err(self.api.playlist_update(bare_id(id, "playlist"), &patch))
    }

    fn playlist_add_tracks(&mut self, id: &str, tracks: Vec<Track>) -> BackendResult<()> {
        let uris: Vec<String> = tracks.into_iter().map(|t| t.uri).collect();
        map_err(self.api.playlist_add_tracks(bare_id(id, "playlist"), &uris))
    }

    fn playlist_remove_tracks(&mut self, id: &str, indices: Vec<usize>) -> BackendResult<()> {
        let me = map_err(self.me_id())?;
        map_err(
            self.api
                .playlist_remove_indices(bare_id(id, "playlist"), &me, &indices),
        )
    }

    fn playlist_reorder(&mut self, id: &str, from: usize, to: usize) -> BackendResult<()> {
        map_err(self.api.playlist_reorder(bare_id(id, "playlist"), from, to))
    }

    fn playlist_save(&mut self, id: &str) -> BackendResult<()> {
        let key = bare_id(id, "playlist").to_string();
        map_err(self.api.playlist_save(&key))?;
        self.lock()
            .saved_playlist_uris
            .insert(format!("spotify:playlist:{key}"));
        Ok(())
    }

    fn playlist_unsave(&mut self, id: &str) -> BackendResult<()> {
        let key = bare_id(id, "playlist").to_string();
        map_err(self.api.playlist_unsave(&key))?;
        self.lock()
            .saved_playlist_uris
            .remove(&format!("spotify:playlist:{key}"));
        Ok(())
    }

    fn liked_details(&self) -> BackendResult<PlaylistDetails> {
        let me = map_err(self.me_id())?;
        let details = map_err(self.api.liked_details(&me))?;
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
        let tracks = map_err(self.api.saved_tracks())?;
        let local: Vec<Track> = tracks.into_iter().filter(|t| t.is_local).collect();
        self.lock().local_tracks.clone_from(&local);
        Ok(local)
    }

    fn get_album(&self, id: &str) -> BackendResult<AlbumDetails> {
        map_err(self.api.album_details(bare_id(id, "album")))
    }

    fn get_artist(&self, id: &str) -> BackendResult<ArtistDetails> {
        map_err(self.api.artist_details(bare_id(id, "artist")))
    }

    fn get_track(&self, id: &str) -> BackendResult<Option<Track>> {
        map_err(self.api.track(bare_id(id, "track")))
    }

    fn show_details(&self, id: &str) -> BackendResult<ShowDetails> {
        let details = map_err(self.api.show_details(bare_id(id, "show")))?;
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
        map_err(
            self.api
                .show_episodes_page(bare_id(id, "show"), offset, limit),
        )
    }

    fn episode(&self, id: &str) -> BackendResult<EpisodeDetails> {
        map_err(self.api.episode(bare_id(id, "episode")))
    }

    fn saved_shows(&self) -> BackendResult<Vec<Show>> {
        let shows = map_err(self.api.saved_shows())?;
        let mut st = self.lock();
        st.saved_show_uris = shows.iter().map(|s| s.uri.clone()).collect();
        Ok(shows)
    }

    fn save_show(&mut self, show: Show) -> BackendResult<()> {
        let id = bare_id(&show.id, "show").to_string();
        map_err(self.api.save_show(&id))?;
        self.lock()
            .saved_show_uris
            .insert(format!("spotify:show:{id}"));
        Ok(())
    }

    fn remove_show(&mut self, show: Show) -> BackendResult<()> {
        let id = bare_id(&show.id, "show").to_string();
        map_err(self.api.remove_show(&id))?;
        self.lock()
            .saved_show_uris
            .remove(&format!("spotify:show:{id}"));
        Ok(())
    }

    fn save_episode(&mut self, episode: Episode) -> BackendResult<()> {
        let id = bare_id(&episode.id, "episode").to_string();
        map_err(self.api.save_episode(&id))?;
        self.lock()
            .saved_episode_uris
            .insert(format!("spotify:episode:{id}"));
        self.lock().saved_episode_uris.insert(episode.uri);
        Ok(())
    }

    fn remove_episode(&mut self, episode: Episode) -> BackendResult<()> {
        let id = bare_id(&episode.id, "episode").to_string();
        map_err(self.api.remove_episode(&id))?;
        self.lock()
            .saved_episode_uris
            .remove(&format!("spotify:episode:{id}"));
        self.lock().saved_episode_uris.remove(&episode.uri);
        Ok(())
    }

    fn is_episode_saved(&self, uri: &str) -> bool {
        self.lock().saved_episode_uris.contains(uri)
    }

    fn audiobook(&self, id: &str) -> BackendResult<Audiobook> {
        map_err(self.api.audiobook(bare_id(id, "audiobook")))
    }

    fn audiobook_details(&self, id: &str) -> BackendResult<AudiobookDetails> {
        let details = map_err(self.api.audiobook_details(bare_id(id, "audiobook")))?;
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
        map_err(
            self.api
                .audiobook_chapters_page(bare_id(id, "audiobook"), offset, limit),
        )
    }

    fn saved_audiobooks(&self) -> BackendResult<Vec<Audiobook>> {
        let books = map_err(self.api.saved_audiobooks())?;
        let mut st = self.lock();
        st.saved_audiobook_uris = books.iter().map(|b| b.uri.clone()).collect();
        Ok(books)
    }

    fn save_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        let id = bare_id(&audiobook.id, "audiobook").to_string();
        map_err(self.api.save_audiobook(&id))?;
        self.lock()
            .saved_audiobook_uris
            .insert(format!("spotify:audiobook:{id}"));
        Ok(())
    }

    fn remove_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        let id = bare_id(&audiobook.id, "audiobook").to_string();
        map_err(self.api.remove_audiobook(&id))?;
        self.lock()
            .saved_audiobook_uris
            .remove(&format!("spotify:audiobook:{id}"));
        Ok(())
    }

    fn playlist_set_cover(&mut self, id: &str, image: &[u8]) -> BackendResult<()> {
        map_err(self.api.playlist_set_cover(bare_id(id, "playlist"), image))
    }

    fn playlist_set_visibility(&mut self, id: &str, public: bool) -> BackendResult<()> {
        map_err(
            self.api
                .playlist_set_visibility(bare_id(id, "playlist"), public),
        )
    }

    fn playlist_delete(&mut self, id: &str) -> BackendResult<()> {
        self.playlist_unsave(id)
    }

    fn playlist_import(&mut self, id: &str, reference: &str) -> BackendResult<usize> {
        let parsed = parse_spotify_reference(reference)
            .ok_or_else(|| format!("Not a Spotify playlist, album, or track link: {reference}"))?;
        let me = map_err(self.me_id())?;
        let uris = map_err(self.api.resolve_import_reference(&parsed, Some(&me)))?;
        let count = uris.len();
        map_err(self.api.playlist_add_tracks(bare_id(id, "playlist"), &uris))?;
        Ok(count)
    }

    fn local_scan(&self, folder: &str) -> BackendResult<Vec<Track>> {
        crate::local::scan_folder(std::path::Path::new(folder))
    }

    fn home(&self) -> BackendResult<HomeData> {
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
        map_err(self.api.search(query, filter))
    }

    fn search_page(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        if filter.eq_ignore_ascii_case("users") || filter.eq_ignore_ascii_case("user") {
            let users = self.search_users(query)?;
            let items = users.iter().map(internal_api::search_user_item).collect();
            return Ok(SearchResultSet {
                items,
                partial_warning: None,
                source: Some("spotify-internal".into()),
            });
        }
        map_err(self.api.search_page(query, filter, offset, limit))
    }

    fn search_web_tracks(
        &self,
        query: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(SearchResultSet {
                items: vec![],
                partial_warning: None,
                source: Some("spotify-internal".into()),
            });
        }
        let variables = internal_api::search_desktop_variables(q, offset, limit);
        let value = map_err(
            self.internal
                .persisted_query("searchDesktop", variables, false),
        )?;
        let tracks = internal_api::map_search_desktop_tracks(&value);
        let items = tracks
            .iter()
            .map(crate::spotify::api::search_track_item)
            .collect();
        Ok(SearchResultSet {
            items,
            partial_warning: None,
            source: Some("spotify-internal".into()),
        })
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
        let devices = map_err(self.api.devices())?;
        self.lock().devices = devices.clone();
        Ok(devices)
    }

    fn transfer_playback(&mut self, device_id: &str, play: bool) -> BackendResult<()> {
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
        map_err(self.api.recently_played())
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
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.lock().reset_session();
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
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        Ok(())
    }

    fn clear_web_cookie(&mut self) -> BackendResult<()> {
        map_err(self.internal.clear_web_cookie())?;
        self.internal_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        Ok(())
    }

    fn web_token_status(&self) -> WebTokenStatus {
        self.internal.web_token_status()
    }

    fn cached_web_token_status(&self) -> WebTokenStatus {
        self.internal.cached_web_token_status()
    }

    fn rate_limit_gate(&self) -> Option<RateLimitGate> {
        Some(self.api.rate_limit_gate())
    }

    fn rate_limit_remaining_secs(&self) -> u64 {
        self.api.rate_limit_gate().retry_after_secs()
    }

    fn rate_limit_hold(&self) -> bool {
        self.api.rate_limit_gate().is_hold()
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
        let me = if self.is_authed() {
            self.me_id().ok()
        } else {
            None
        };
        map_err(
            self.api
                .playlist_get(bare_id(&playlist_uri, "playlist"), me.as_deref()),
        )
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
                        .and_then(|id| self.api.track(id).ok().flatten())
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
                        row.context_name = self.api.context_name(context_uri);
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
        if self.internal.has_web_cookie() && self.internal.user_token().is_ok() {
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
                    if let Ok(Some(track)) = self.api.track(&id) {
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
            if status.connected {
                return OfflineState {
                    offline: false,
                    reason: None,
                    engine_connected: Some(true),
                    can_play_streaming: self.is_authed(),
                    can_play_local: true,
                };
            }
            let offline = status.error.is_some()
                || status.last_event.as_deref() == Some("session_disconnected");
            return OfflineState {
                offline,
                reason: status.error.or_else(|| {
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
            reason: None,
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
        let mut player_changed = self.apply_engine_status();
        let mut queue_changed = false;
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
        let gate_hold = self.api.rate_limit_gate().is_hold();
        let due = {
            let st = self.lock();
            st.last_poll.is_none_or(|t| t.elapsed() >= interval)
        };
        if due && !gate_hold {
            if let Ok(changed) = self.poll_player(true) {
                player_changed |= changed;
            }
        }
        let queue_visible = self.queue_visible.load(Ordering::Relaxed);
        let queue_due = queue_visible && !gate_hold && {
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
