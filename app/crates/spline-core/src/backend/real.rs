//! Real Spotify backend: OAuth PKCE auth, Web API calls, LRCLIB/fallback lyrics,
//! and optional integrated librespot playback (feature `streaming`).
//! Without a stored token, every network method returns a "not configured" error.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::backend::{Backend, BackendResult, TickOutcome};
use crate::local_player::LocalPlayer;
use crate::models::*;
#[cfg(feature = "streaming")]
use crate::spotify::api::track_id_from_uri;
use crate::spotify::api::{bare_id, parse_spotify_reference};
use crate::spotify::auth::AuthManager;
use crate::spotify::config::SpotifyConfig;
use crate::spotify::error::{SpotifyError, SpotifyResult};
use crate::spotify::http::ApiClient;
use crate::spotify::lyrics::{self, LyricsService};
#[cfg(feature = "streaming")]
use crate::spotify::streaming::StreamingEngine;
use crate::storage::{FileSecretStore, MemorySecretStore, SecretStore};

const REMOTE_POLL: Duration = Duration::from_millis(1000);
const STREAM_POLL: Duration = Duration::from_secs(5);
const QUEUE_POLL: Duration = Duration::from_secs(5);
const AUDIO_SETTINGS_KEY: &str = "spline.audio.settings";
const AUDIO_CACHE_PATH_KEY: &str = "spline.audio.cache_path";

struct BackendState {
    player: PlaybackState,
    player_valid: bool,
    last_poll: Option<Instant>,
    queue: QueueState,
    queue_valid: bool,
    last_queue_poll: Option<Instant>,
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
    login_task: Option<LoginTask>,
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
            login_task: None,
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
        if !self.is_authed() {
            return Ok(false);
        }
        let interval = if self.engine_running() {
            STREAM_POLL
        } else {
            REMOTE_POLL
        };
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
        if !self.is_authed() {
            return Ok(false);
        }
        if !force {
            let st = self.lock();
            if st.queue_valid
                && st
                    .last_queue_poll
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(4))
            {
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

    fn track_id_arg<'a>(id: &'a str, uri: &'a str) -> &'a str {
        if id.is_empty() {
            bare_id(uri, "track")
        } else {
            bare_id(id, "track")
        }
    }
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
        self.lock().player.paused = false;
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
        if self.is_authed() {
            let _ = self.refresh_queue(false);
        }
        self.lock().queue.clone()
    }

    fn queue_prepend_supported(&self) -> bool {
        false
    }

    fn queue_add(&mut self, track: Track, position: &str) -> BackendResult<()> {
        if !matches!(position, "next" | "end") {
            return Err(format!("Invalid queue position: {position}"));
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

    fn queue_remove(&mut self, _queue_id: &str) -> BackendResult<()> {
        Err(SpotifyError::Unsupported(
            "Spotify Web API cannot remove items from the active device queue".into(),
        )
        .to_string())
    }

    fn queue_reorder(&mut self, _from: usize, _to: usize) -> BackendResult<bool> {
        Err(SpotifyError::Unsupported(
            "Spotify Web API cannot reorder the active device queue".into(),
        )
        .to_string())
    }

    fn queue_undo_remove(&mut self, _item: UndoRemoveItem) -> BackendResult<bool> {
        Err(
            SpotifyError::Unsupported("Spotify Web API cannot restore removed queue items".into())
                .to_string(),
        )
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
        map_err(self.api.search_page(query, filter, offset, limit))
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
        map_err(self.auth.logout())?;
        self.lock().reset_session();
        Ok(())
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
        Ok(())
    }

    fn get_audio_settings(&self) -> AudioSettings {
        self.lock().audio_settings.clone()
    }

    fn set_audio_settings(&mut self, settings: AudioSettings) -> BackendResult<()> {
        let settings = settings.validated();
        let json = serde_json::to_string(&settings).map_err(|err| err.to_string())?;
        self.store
            .set(AUDIO_SETTINGS_KEY, &json)
            .map_err(|err| format!("could not save audio settings: {err}"))?;
        self.lock().audio_settings = settings.clone();
        #[cfg(feature = "streaming")]
        if let Some(engine) = self.engine.as_mut() {
            engine.set_audio_settings(settings);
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
        {
            let mut st = self.lock();
            if st.player.track.is_some() && !st.player.paused {
                let dur = st.player.duration_ms;
                let next = st.player.progress_ms.saturating_add(elapsed_ms);
                st.player.progress_ms = if dur > 0 { next.min(dur) } else { next };
            }
        }
        let interval = if self.engine_running() {
            STREAM_POLL
        } else {
            REMOTE_POLL
        };
        let due = {
            let st = self.lock();
            st.last_poll.is_none_or(|t| t.elapsed() >= interval)
        };
        if due {
            if let Ok(changed) = self.poll_player(true) {
                player_changed |= changed;
            }
        }
        let queue_due = {
            let st = self.lock();
            st.queue_valid && st.last_queue_poll.is_none_or(|t| t.elapsed() >= QUEUE_POLL)
        };
        let mut queue_changed = false;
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
