//! Non-blocking backend proxy.
//!
//! The real Spotify backend does blocking HTTP. `WorkerBackend` owns that
//! backend on a dedicated worker thread. UI reads are served from a local
//! cache. Cache misses enqueue a prefetch job. Mutations enqueue a command.
//! The UI thread never waits on a network call.

use std::any::Any;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use spline_core::backend::{Backend, BackendResult, TickOutcome};
use spline_core::models::*;

/// Sentinel error returned while a background fetch is still running.
pub const LOADING_ERROR: &str = "__spline_loading__";

/// True when an error means "still loading", not a real failure.
#[must_use]
pub fn is_loading_error(err: &str) -> bool {
    err == LOADING_ERROR
}

type Job = Box<dyn FnOnce(&mut Box<dyn Backend>, &Arc<Mutex<Shared>>) + Send>;

struct SearchJob {
    key: String,
    root: bool,
    job: Job,
}

enum Message {
    Command(Job),
    Tick(u64),
    Prefetch(Job),
    Search(SearchJob),
}

struct CacheEntry {
    value: Option<Box<dyn Any + Send + Sync>>,
    loading: bool,
    loaded_at: Option<Instant>,
    is_error: bool,
    rate_limited: bool,
}

impl CacheEntry {
    fn empty() -> Self {
        Self {
            value: None,
            loading: false,
            loaded_at: None,
            is_error: false,
            rate_limited: false,
        }
    }
}

/// True when an error string is a local Spotify rate-limit error.
fn is_rate_limit_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("rate limit") || lower.contains("rate limited")
}

struct Shared {
    entries: HashMap<String, CacheEntry>,
    epoch: u64,
    generation: u64,
    player: PlaybackState,
    player_at: Instant,
    queue: QueueState,
    queue_visible: bool,
    auth_status: AuthStatus,
    auth_events: Vec<AuthEvent>,
    search_history: SearchHistory,
    audio_settings: AudioSettings,
    cache_path: Option<String>,
    web_token_status: WebTokenStatus,
    rate_limit_hold: bool,
    rate_limit_remaining_secs: u64,
    offline: OfflineState,
    platform: PlatformInfo,
    providers: Vec<LyricsProviderOption>,
    queue_prepend_supported: bool,
    liked_uris: HashSet<String>,
    saved_uris: HashSet<String>,
    episode_saved_uris: HashSet<String>,
    liked_checked: HashSet<String>,
    saved_checked: HashSet<String>,
    episode_checked: HashSet<String>,
    login_started: bool,
    login_poll_result: Option<LoginPoll>,
    login_poll_in_flight: bool,
    /// Number of queued play/resume commands whose spinner must stay visible.
    pending_play_ops: u32,
    /// Last raw value returned by the backend status API, kept so a stale
    /// error from before a new play attempt is not shown again after success.
    raw_engine_error: Option<String>,
    /// Latest new error reported by the backend status API.
    engine_error: Option<String>,
    /// Latest error returned by a queued playback command.
    command_error: Option<String>,
    /// True after the user asks to play once; startup prewarm errors stay quiet.
    play_attempted: bool,
}

impl Shared {
    fn clear_error_entries(&mut self) {
        let before = self.entries.len();
        self.entries.retain(|_, entry| !entry.is_error);
        if self.entries.len() != before {
            self.generation = self.generation.wrapping_add(1);
        }
    }

    fn mark_stale(&mut self, key: &str) {
        if let Some(entry) = self.entries.get_mut(key) {
            entry.loaded_at = None;
        }
    }

    fn mark_stale_prefix(&mut self, prefix: &str) {
        for (key, entry) in &mut self.entries {
            if key.starts_with(prefix) {
                entry.loaded_at = None;
            }
        }
    }

    fn clear_data(&mut self) {
        self.entries.clear();
        self.liked_uris.clear();
        self.saved_uris.clear();
        self.episode_saved_uris.clear();
        self.liked_checked.clear();
        self.saved_checked.clear();
        self.episode_checked.clear();
        self.queue = empty_queue_state();
        self.epoch = self.epoch.wrapping_add(1);
        self.generation = self.generation.wrapping_add(1);
        self.login_poll_result = None;
        self.login_poll_in_flight = false;
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn empty_queue_state() -> QueueState {
    QueueState {
        current: None,
        previous: vec![],
        next: vec![],
        context_name: String::new(),
        context_uri: String::new(),
        loading: false,
        can_reorder: false,
        can_undo_remove: false,
    }
}

fn default_player() -> PlaybackState {
    PlaybackState {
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
    }
}

fn store_result<T>(
    shared: &Arc<Mutex<Shared>>,
    key: &str,
    epoch: u64,
    res: BackendResult<T>,
    after: impl FnOnce(&mut Shared, &BackendResult<T>),
) where
    T: Send + Sync + 'static,
{
    let rate_limited = res
        .as_ref()
        .err()
        .is_some_and(|message| is_rate_limit_error(message));
    let is_error = res.is_err();
    let mut state = lock(shared);
    if state.epoch != epoch {
        return;
    }
    after(&mut state, &res);
    let entry = state
        .entries
        .entry(key.to_string())
        .or_insert_with(CacheEntry::empty);
    entry.value = Some(Box::new(res));
    entry.loading = false;
    entry.loaded_at = Some(Instant::now());
    entry.is_error = is_error;
    entry.rate_limited = rate_limited;
    state.generation = state.generation.wrapping_add(1);
}

pub struct WorkerBackend {
    shared: Arc<Mutex<Shared>>,
    tx: Sender<Message>,
    tick_accum_ms: u64,
    tick_sent_at: Instant,
}

impl WorkerBackend {
    /// Move `backend` to a worker thread and return a non-blocking proxy.
    #[must_use]
    pub fn spawn(mut backend: Box<dyn Backend>) -> Self {
        // Start engine preparation in the background before the first play.
        // The real backend warms its streaming engine without blocking here.
        backend.warm_playback();
        // Only cheap, local state is read here. No network call runs on the
        // UI thread.
        let player = backend.player_state();
        let audio_settings = backend.get_audio_settings();
        let cache_path = backend.get_cache_path();
        let web_token_status = backend.cached_web_token_status();
        let rate_limit_hold = backend.rate_limit_hold();
        let rate_limit_remaining_secs = backend.rate_limit_remaining_secs();
        let offline = backend.offline_state();
        let platform = backend.platform_info();
        let search_history = backend.search_history();
        let auth_status = backend.auth_status();
        let auth_events = backend.auth_events();
        let providers = backend.lyrics_providers();
        let queue_prepend_supported = backend.queue_prepend_supported();
        let initial_playback_error = backend.playback_error();
        let mut initial_queue = empty_queue_state();
        initial_queue.loading = true;
        let shared = Arc::new(Mutex::new(Shared {
            entries: HashMap::new(),
            epoch: 0,
            generation: 0,
            player,
            player_at: Instant::now(),
            queue: initial_queue,
            queue_visible: false,
            auth_status,
            auth_events,
            search_history,
            audio_settings,
            cache_path,
            web_token_status,
            rate_limit_hold,
            rate_limit_remaining_secs,
            offline,
            platform,
            providers,
            queue_prepend_supported,
            liked_uris: HashSet::new(),
            saved_uris: HashSet::new(),
            episode_saved_uris: HashSet::new(),
            liked_checked: HashSet::new(),
            saved_checked: HashSet::new(),
            episode_checked: HashSet::new(),
            login_started: false,
            login_poll_result: None,
            login_poll_in_flight: false,
            pending_play_ops: 0,
            raw_engine_error: initial_playback_error.clone(),
            engine_error: initial_playback_error,
            command_error: None,
            play_attempted: false,
        }));
        let (tx, rx) = mpsc::channel::<Message>();
        let shared_worker = Arc::clone(&shared);
        let _ = thread::Builder::new()
            .name("spline-backend-worker".into())
            .spawn(move || worker_loop(backend, shared_worker, rx));
        Self {
            shared,
            tx,
            tick_accum_ms: 0,
            tick_sent_at: Instant::now(),
        }
    }

    fn send_command<F>(&self, job: F)
    where
        F: FnOnce(&mut Box<dyn Backend>) + Send + 'static,
    {
        let _ = self
            .tx
            .send(Message::Command(Box::new(move |backend, _shared| {
                job(backend);
            })));
    }

    fn fetch_cached<T, F>(&self, key: String, ttl: Duration, fetch: F) -> BackendResult<T>
    where
        T: Clone + Send + Sync + 'static,
        F: FnOnce(&dyn Backend) -> BackendResult<T> + Send + 'static,
    {
        self.fetch_cached_after(key, ttl, fetch, |_, _| {})
    }

    fn fetch_cached_after<T, F, A>(
        &self,
        key: String,
        ttl: Duration,
        fetch: F,
        after: A,
    ) -> BackendResult<T>
    where
        T: Clone + Send + Sync + 'static,
        F: FnOnce(&dyn Backend) -> BackendResult<T> + Send + 'static,
        A: FnOnce(&mut Shared, &BackendResult<T>) + Send + 'static,
    {
        let (cached, need_fetch, epoch) = {
            let mut state = lock(&self.shared);
            let state_epoch = state.epoch;
            let entry = state
                .entries
                .entry(key.clone())
                .or_insert_with(CacheEntry::empty);
            let now = Instant::now();
            let fresh = entry.rate_limited
                || entry.loaded_at.is_some_and(|at| {
                    let effective = if entry.is_error {
                        ttl.min(Duration::from_secs(2))
                    } else {
                        ttl
                    };
                    now.duration_since(at) < effective
                });
            let need_fetch = !entry.loading && !fresh;
            if need_fetch {
                entry.loading = true;
            }
            let cached = entry
                .value
                .as_ref()
                .and_then(|value| value.downcast_ref::<BackendResult<T>>().cloned());
            (cached, need_fetch, state_epoch)
        };
        if need_fetch {
            let shared = Arc::clone(&self.shared);
            let key_worker = key.clone();
            let job: Job = Box::new(move |backend, _| {
                if lock(&shared).epoch != epoch {
                    return;
                }
                let res = fetch(&**backend);
                sync_rate_limit(backend.as_ref(), &shared);
                store_result(&shared, &key_worker, epoch, res, after);
            });
            if key.starts_with("search:") {
                let root = is_root_search_key(&key);
                let _ = self.tx.send(Message::Search(SearchJob { key, root, job }));
            } else {
                let _ = self.tx.send(Message::Prefetch(job));
            }
        }
        match cached {
            Some(Ok(value)) => Ok(value),
            Some(Err(err)) => Err(err),
            None => Err(LOADING_ERROR.to_string()),
        }
    }

    /// Submit a one-shot mutation and return its cached result on later polls.
    fn submit_cached_result<T, F>(&self, key: String, job: F) -> BackendResult<T>
    where
        T: Send + Sync + 'static,
        F: FnOnce(&mut Box<dyn Backend>) -> BackendResult<T> + Send + 'static,
    {
        let epoch = {
            let mut state = lock(&self.shared);
            if let Some(entry) = state.entries.remove(&key) {
                if entry.loading {
                    state.entries.insert(key.clone(), entry);
                    return Err(LOADING_ERROR.to_string());
                }
                if let Some(value) = entry.value {
                    if let Ok(boxed) = value.downcast::<BackendResult<T>>() {
                        return *boxed;
                    }
                }
            }
            state.entries.insert(
                key.clone(),
                CacheEntry {
                    value: None,
                    loading: true,
                    loaded_at: None,
                    is_error: false,
                    rate_limited: false,
                },
            );
            state.epoch
        };
        let shared = Arc::clone(&self.shared);
        let key_worker = key;
        let _ = self.tx.send(Message::Command(Box::new(move |backend, _| {
            let res = job(backend);
            store_result(&shared, &key_worker, epoch, res, |_, _| {});
        })));
        Err(LOADING_ERROR.to_string())
    }
}

const QUEUE_SYNC_INTERVAL: Duration = Duration::from_secs(15);

fn run_tick(
    backend: &mut Box<dyn Backend>,
    shared: &Arc<Mutex<Shared>>,
    elapsed_ms: u64,
    last_queue_sync: &mut Instant,
) {
    let queue_visible = lock(shared).queue_visible;
    backend.set_queue_visible(queue_visible);
    let outcome = backend.tick(elapsed_ms);
    sync_player(backend, shared);
    if outcome.queue_changed || (queue_visible && last_queue_sync.elapsed() >= QUEUE_SYNC_INTERVAL)
    {
        sync_queue(backend, shared);
        *last_queue_sync = Instant::now();
    }
    sync_meta(backend, shared);
}

const TICK_MIN_MS: u64 = 250;
const TICK_MIN_WALL: Duration = Duration::from_millis(250);
const MAX_PENDING_TICK_MS: u64 = 5_000;
const PREFETCHES_PER_TICK: u32 = 4;

/// True for a root search page key (offset 0). Key shape is
/// `search:{query}|{filter}|{offset}|{limit}`.
fn is_root_search_key(key: &str) -> bool {
    key.rsplit('|').nth(1) == Some("0")
}

/// Clear the loading marker of a dropped search job so a later request for
/// that query can enqueue a fresh fetch instead of waiting forever.
fn cancel_search_cache_entry(shared: &Arc<Mutex<Shared>>, key: &str) {
    let mut state = lock(shared);
    let remove = match state.entries.get_mut(key) {
        Some(entry) if entry.loading => {
            entry.loading = false;
            entry.value.is_none()
        }
        _ => false,
    };
    if remove {
        state.entries.remove(key);
    }
}

/// Queue a search job with latest-wins coalescing for root queries.
fn enqueue_search_job(
    pending: &mut VecDeque<SearchJob>,
    shared: &Arc<Mutex<Shared>>,
    job: SearchJob,
) {
    if job.root {
        while let Some(old) = pending.pop_front() {
            cancel_search_cache_entry(shared, &old.key);
        }
        pending.push_back(job);
    } else if pending.iter().any(|queued| queued.root) {
        cancel_search_cache_entry(shared, &job.key);
    } else {
        pending.push_back(job);
    }
}

fn add_tick_time(pending_tick_ms: &mut u64, elapsed_ms: u64) {
    *pending_tick_ms = pending_tick_ms
        .saturating_add(elapsed_ms)
        .min(MAX_PENDING_TICK_MS);
}

fn run_due_tick(
    backend: &mut Box<dyn Backend>,
    shared: &Arc<Mutex<Shared>>,
    pending_tick_ms: &mut u64,
    last_tick_run: &mut Instant,
    last_queue_sync: &mut Instant,
) {
    let elapsed = std::mem::take(pending_tick_ms);
    *last_tick_run = Instant::now();
    run_tick(backend, shared, elapsed, last_queue_sync);
}

fn worker_loop(backend: Box<dyn Backend>, shared: Arc<Mutex<Shared>>, rx: Receiver<Message>) {
    let mut backend = backend;
    let mut pending_prefetch: VecDeque<Job> = VecDeque::new();
    let mut pending_search: VecDeque<SearchJob> = VecDeque::new();
    let mut pending_tick_ms = 0u64;
    let mut last_queue_sync = Instant::now();
    let mut last_tick_run = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .unwrap_or_else(Instant::now);
    let mut prefetches_since_tick = 0u32;
    loop {
        // Drain pending messages. Commands run first. Ticks coalesce, search
        // jobs coalesce latest-wins, and other prefetches wait in FIFO order.
        loop {
            match rx.try_recv() {
                Ok(Message::Command(job)) => {
                    job(&mut backend, &shared);
                    sync_player(&backend, &shared);
                    sync_queue(&backend, &shared);
                    sync_meta(&backend, &shared);
                    last_queue_sync = Instant::now();
                }
                Ok(Message::Tick(elapsed_ms)) => {
                    add_tick_time(&mut pending_tick_ms, elapsed_ms);
                }
                Ok(Message::Prefetch(job)) => pending_prefetch.push_back(job),
                Ok(Message::Search(job)) => {
                    enqueue_search_job(&mut pending_search, &shared, job);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if pending_prefetch.is_empty() && pending_search.is_empty() {
                        return;
                    }
                    break;
                }
            }
        }

        // Search runs before background prefetches so a typed query is not
        // stuck behind home/library/cover-adjacent route work.
        if let Some(job) = pending_search.pop_front() {
            (job.job)(&mut backend, &shared);
            sync_player(&backend, &shared);
            sync_rate_limit(backend.as_ref(), &shared);
            prefetches_since_tick = prefetches_since_tick.saturating_add(1);
            let tick_due =
                pending_tick_ms >= TICK_MIN_MS && last_tick_run.elapsed() >= TICK_MIN_WALL;
            if tick_due && prefetches_since_tick >= PREFETCHES_PER_TICK {
                prefetches_since_tick = 0;
                run_due_tick(
                    &mut backend,
                    &shared,
                    &mut pending_tick_ms,
                    &mut last_tick_run,
                    &mut last_queue_sync,
                );
            }
            continue;
        }

        // Prefetch jobs (home, library, profile, route data) have priority
        // over coalesced ticks. Ticks from the UI can arrive every frame, so a
        // tick-first schedule can starve them forever.
        if let Some(job) = pending_prefetch.pop_front() {
            job(&mut backend, &shared);
            sync_player(&backend, &shared);
            sync_rate_limit(backend.as_ref(), &shared);
            prefetches_since_tick = prefetches_since_tick.saturating_add(1);
            let tick_due =
                pending_tick_ms >= TICK_MIN_MS && last_tick_run.elapsed() >= TICK_MIN_WALL;
            if tick_due && prefetches_since_tick >= PREFETCHES_PER_TICK {
                // At most one tick per N prefetches keeps player state fresh
                // during a long prefetch batch without starving the queue.
                prefetches_since_tick = 0;
                run_due_tick(
                    &mut backend,
                    &shared,
                    &mut pending_tick_ms,
                    &mut last_tick_run,
                    &mut last_queue_sync,
                );
            }
            continue;
        }

        // Ticks run only when no prefetch is pending and the coalesced time
        // and wall clock are both due.
        let tick_due = pending_tick_ms >= TICK_MIN_MS && last_tick_run.elapsed() >= TICK_MIN_WALL;
        if tick_due {
            prefetches_since_tick = 0;
            run_due_tick(
                &mut backend,
                &shared,
                &mut pending_tick_ms,
                &mut last_tick_run,
                &mut last_queue_sync,
            );
            continue;
        }

        // Idle wait. Wake when the next tick is due, otherwise poll at a low
        // rate so an idle worker still wakes and drains commands.
        let wait = if pending_tick_ms >= TICK_MIN_MS {
            TICK_MIN_WALL
                .saturating_sub(last_tick_run.elapsed())
                .max(Duration::from_millis(1))
        } else {
            Duration::from_millis(250)
        };
        match rx.recv_timeout(wait) {
            Ok(Message::Command(job)) => {
                job(&mut backend, &shared);
                sync_player(&backend, &shared);
                sync_queue(&backend, &shared);
                sync_meta(&backend, &shared);
                last_queue_sync = Instant::now();
            }
            Ok(Message::Tick(elapsed_ms)) => {
                add_tick_time(&mut pending_tick_ms, elapsed_ms);
            }
            Ok(Message::Prefetch(job)) => pending_prefetch.push_back(job),
            Ok(Message::Search(job)) => {
                enqueue_search_job(&mut pending_search, &shared, job);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if pending_prefetch.is_empty() && pending_search.is_empty() {
                    return;
                }
            }
        }
    }
}

fn sync_player(backend: &Box<dyn Backend>, shared: &Arc<Mutex<Shared>>) {
    let mut player = backend.player_state();
    let mut state = lock(shared);
    // Prefetch and tick syncs must not clear the connecting spinner while a
    // queued play command is still waiting for the worker.
    if state.pending_play_ops > 0 {
        player.loading = true;
    }
    state.player = player;
    state.player_at = Instant::now();
}

fn sync_queue(backend: &Box<dyn Backend>, shared: &Arc<Mutex<Shared>>) {
    let queue = backend.queue_state();
    let mut state = lock(shared);
    state.queue = queue;
}

fn sync_rate_limit(backend: &dyn Backend, shared: &Arc<Mutex<Shared>>) {
    let hold = backend.rate_limit_hold();
    let remaining = backend.rate_limit_remaining_secs();
    let mut state = lock(shared);
    state.rate_limit_hold = hold;
    state.rate_limit_remaining_secs = remaining;
}

fn sync_meta(backend: &Box<dyn Backend>, shared: &Arc<Mutex<Shared>>) {
    let auth_status = backend.auth_status();
    let auth_events = backend.auth_events();
    let search_history = backend.search_history();
    let platform = backend.platform_info();
    let audio_settings = backend.get_audio_settings();
    let cache_path = backend.get_cache_path();
    let web_token_status = backend.cached_web_token_status();
    let rate_limit_hold = backend.rate_limit_hold();
    let rate_limit_remaining_secs = backend.rate_limit_remaining_secs();
    let offline = backend.offline_state();
    let playback_error = backend.playback_error();
    let mut state = lock(shared);
    state.auth_status = auth_status;
    state.auth_events = auth_events;
    state.search_history = search_history;
    state.platform = platform;
    state.audio_settings = audio_settings;
    state.cache_path = cache_path;
    state.web_token_status = web_token_status;
    state.rate_limit_hold = rate_limit_hold;
    state.rate_limit_remaining_secs = rate_limit_remaining_secs;
    state.offline = offline;
    // Only surface a new backend error transition. An old error that the
    // backend keeps reporting after a successful retry stays cleared.
    if playback_error != state.raw_engine_error {
        state.raw_engine_error = playback_error.clone();
        state.engine_error = playback_error;
    }
}

fn invalidate_library_related(state: &mut Shared) {
    for key in [
        "library",
        "library_playlists",
        "library_albums",
        "library_artists",
        "liked_details",
        "home",
    ] {
        state.mark_stale(key);
    }
}

fn invalidate_web_session_caches(state: &mut Shared) {
    for key in [
        "followed_users",
        "account_info",
        "friend_activity",
        "library",
        "library_playlists",
        "library_albums",
        "library_artists",
        "home",
        "profile",
    ] {
        state.mark_stale(key);
    }
    for prefix in [
        "user_profile:",
        "friend_hidden:",
        "npv:",
        "blend_",
        "search_users:",
        "radio:",
    ] {
        state.mark_stale_prefix(prefix);
    }
    state.generation = state.generation.wrapping_add(1);
}

fn invalidate_playlist(state: &mut Shared, id: &str) {
    state.mark_stale(&format!("playlist:{id}"));
    invalidate_library_related(state);
}

fn log_mutation_error(label: &str, err: String) {
    tracing::error!(target: "spline::playback", command = label, error = %err, "spline: backend command failed");
}

impl WorkerBackend {
    fn progress_extrapolated(&self) -> (u64, u64, bool) {
        let state = lock(&self.shared);
        let player = &state.player;
        let mut progress = player.progress_ms;
        if player.track.is_some() && !player.paused {
            let elapsed = state.player_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
            let next = progress.saturating_add(elapsed);
            progress = if player.duration_ms > 0 {
                next.min(player.duration_ms)
            } else {
                next
            };
        }
        (progress, player.duration_ms, player.paused)
    }
}

impl Backend for WorkerBackend {
    fn player_state(&self) -> PlaybackState {
        let state = lock(&self.shared);
        let mut player = state.player.clone();
        if player.track.is_some() && !player.paused && !player.loading && !player.buffering {
            let elapsed = state.player_at.elapsed().as_millis().min(u64::MAX as u128) as u64;
            let next = player.progress_ms.saturating_add(elapsed);
            player.progress_ms = if player.duration_ms > 0 {
                next.min(player.duration_ms)
            } else {
                next
            };
        }
        player
    }

    fn play(&mut self) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.player.paused = false;
            state.player.loading = true;
            state.player_at = Instant::now();
            state.pending_play_ops = state.pending_play_ops.saturating_add(1);
            state.play_attempted = true;
            state.command_error = None;
            state.engine_error = None;
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            let result = backend.play();
            match &result {
                Ok(()) => tracing::info!(
                    target: "spline::playback",
                    "spline: playback: resume ok"
                ),
                Err(err) => {
                    tracing::error!(
                        target: "spline::playback",
                        error = %err,
                        "spline: playback: resume failed"
                    );
                    log_mutation_error("play", err.clone());
                }
            }
            let mut state = lock(&shared);
            state.pending_play_ops = state.pending_play_ops.saturating_sub(1);
            state.player.loading = false;
            if let Err(err) = result {
                state.command_error = Some(err);
            } else {
                state.command_error = None;
            }
        });
        Ok(())
    }

    fn pause(&mut self) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.player.paused = true;
            state.player.loading = false;
            state.player_at = Instant::now();
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.pause() {
                log_mutation_error("pause", err);
            }
            let mut state = lock(&shared);
            state.player.paused = true;
        });
        Ok(())
    }

    fn toggle_play(&mut self) -> BackendResult<()> {
        let resuming = {
            let mut state = lock(&self.shared);
            let resuming = state.player.paused;
            state.player.paused = !resuming;
            state.player_at = Instant::now();
            if resuming {
                state.player.loading = true;
                state.pending_play_ops = state.pending_play_ops.saturating_add(1);
                state.play_attempted = true;
                state.command_error = None;
                state.engine_error = None;
                tracing::info!(target: "spline::playback", "spline: playback: resume requested");
            }
            resuming
        };
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            let result = backend.toggle_play();
            if let Err(err) = &result {
                log_mutation_error("toggle_play", err.clone());
            }
            let mut state = lock(&shared);
            if resuming {
                state.pending_play_ops = state.pending_play_ops.saturating_sub(1);
                state.player.loading = false;
                if let Err(err) = result {
                    state.command_error = Some(err);
                } else {
                    state.command_error = None;
                }
            }
        });
        Ok(())
    }

    fn next(&mut self) -> BackendResult<()> {
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.next() {
                log_mutation_error("next", err);
            }
            let mut state = lock(&shared);
            state.player.progress_ms = 0;
            state.player_at = Instant::now();
        });
        Ok(())
    }

    fn back(&mut self) -> BackendResult<()> {
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.back() {
                log_mutation_error("back", err);
            }
            let mut state = lock(&shared);
            state.player.progress_ms = 0;
            state.player_at = Instant::now();
        });
        Ok(())
    }

    fn seek(&mut self, ms: u64) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            let duration = state.player.duration_ms;
            state.player.progress_ms = if duration > 0 { ms.min(duration) } else { ms };
            state.player_at = Instant::now();
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.seek(ms) {
                log_mutation_error("seek", err);
            }
            let mut state = lock(&shared);
            let duration = state.player.duration_ms;
            state.player.progress_ms = if duration > 0 { ms.min(duration) } else { ms };
            state.player_at = Instant::now();
        });
        Ok(())
    }

    fn set_volume(&mut self, volume: f64) -> BackendResult<()> {
        let clamped = volume.clamp(0.0, 1.0);
        {
            let mut state = lock(&self.shared);
            state.player.volume = clamped;
            state.player.muted = clamped == 0.0;
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.set_volume(clamped) {
                log_mutation_error("set_volume", err);
            }
            let mut state = lock(&shared);
            state.player.volume = clamped;
            state.player.muted = clamped == 0.0;
        });
        Ok(())
    }

    fn toggle_mute(&mut self) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.player.muted = !state.player.muted;
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.toggle_mute() {
                log_mutation_error("toggle_mute", err);
            }
            let mut state = lock(&shared);
            state.player.muted = !state.player.muted;
        });
        Ok(())
    }

    fn set_shuffle(&mut self, on: bool) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.player.shuffle = on;
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.set_shuffle(on) {
                log_mutation_error("set_shuffle", err);
            }
            let mut state = lock(&shared);
            state.player.shuffle = on;
        });
        Ok(())
    }

    fn set_repeat(&mut self, mode: &str) -> BackendResult<()> {
        if !matches!(mode, "off" | "context" | "track") {
            return Err(format!("Invalid repeat mode: {mode}"));
        }
        let mode_owned = mode.to_string();
        {
            let mut state = lock(&self.shared);
            state.player.repeat = mode_owned.clone();
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.set_repeat(&mode_owned) {
                log_mutation_error("set_repeat", err);
            }
            let mut state = lock(&shared);
            state.player.repeat = mode_owned;
        });
        Ok(())
    }

    fn set_liked(&mut self, uri: &str, liked: bool) -> BackendResult<()> {
        let key = uri.to_string();
        let liked_key = key.clone();
        {
            let mut state = lock(&self.shared);
            if liked {
                state.liked_uris.insert(liked_key.clone());
            } else {
                state.liked_uris.remove(&liked_key);
            }
            state.liked_checked.insert(liked_key);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.set_liked(&key, liked) {
                log_mutation_error("set_liked", err);
            }
            let mut state = lock(&shared);
            state.mark_stale("liked_details");
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn play_uri(&mut self, uri: &str, context: Option<&str>) -> BackendResult<()> {
        let uri = uri.to_string();
        let context = context.map(str::to_string);
        {
            let mut state = lock(&self.shared);
            state.player.paused = false;
            state.player.loading = true;
            state.player_at = Instant::now();
            state.pending_play_ops = state.pending_play_ops.saturating_add(1);
            state.play_attempted = true;
            state.command_error = None;
            state.engine_error = None;
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            let result = backend.play_uri(&uri, context.as_deref());
            match &result {
                Ok(()) => tracing::info!(
                    target: "spline::playback",
                    uri = %uri,
                    "spline: playback: play_uri ok"
                ),
                Err(err) => {
                    tracing::error!(
                        target: "spline::playback",
                        uri = %uri,
                        error = %err,
                        "spline: playback: play_uri failed"
                    );
                    log_mutation_error("play_uri", err.clone());
                }
            }
            let mut state = lock(&shared);
            state.pending_play_ops = state.pending_play_ops.saturating_sub(1);
            state.player.loading = false;
            if let Err(err) = result {
                state.command_error = Some(err);
            } else {
                state.command_error = None;
            }
        });
        Ok(())
    }

    fn progress_ms(&mut self) -> u64 {
        self.progress_extrapolated().0
    }

    fn duration_ms(&self) -> u64 {
        lock(&self.shared).player.duration_ms
    }

    fn is_liked(&self, uri: &str) -> bool {
        {
            let state = lock(&self.shared);
            if state.liked_uris.contains(uri) {
                return true;
            }
            if state.liked_checked.contains(uri) {
                return false;
            }
        }
        {
            let mut state = lock(&self.shared);
            state.liked_checked.insert(uri.to_string());
        }
        let uri_owned = uri.to_string();
        let shared = Arc::clone(&self.shared);
        let job: Job = Box::new(move |backend, _| {
            if backend.is_liked(&uri_owned) {
                let mut state = lock(&shared);
                state.liked_uris.insert(uri_owned);
                state.generation = state.generation.wrapping_add(1);
            }
        });
        let _ = self.tx.send(Message::Prefetch(job));
        false
    }

    fn queue_state(&self) -> QueueState {
        lock(&self.shared).queue.clone()
    }

    fn set_queue_visible(&self, visible: bool) {
        lock(&self.shared).queue_visible = visible;
    }

    fn queue_add(&mut self, track: Track, position: &str) -> BackendResult<()> {
        if !matches!(position, "next" | "end") {
            return Err(format!("Invalid queue position: {position}"));
        }
        let position = position.to_string();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.queue_add(track, &position) {
                log_mutation_error("queue_add", err);
            }
            let mut state = lock(&shared);
            state.generation = state.generation.wrapping_add(1);
        });
        Ok(())
    }

    fn queue_prepend_supported(&self) -> bool {
        lock(&self.shared).queue_prepend_supported
    }

    fn queue_remove(&mut self, queue_id: &str) -> BackendResult<()> {
        let id_owned = queue_id.to_string();
        self.submit_cached_result(format!("queue_remove:{id_owned}"), move |backend| {
            backend.queue_remove(&id_owned)
        })
    }

    fn queue_reorder(&mut self, from: usize, to: usize) -> BackendResult<bool> {
        self.submit_cached_result(format!("queue_reorder:{from}:{to}"), move |backend| {
            backend.queue_reorder(from, to)
        })
    }

    fn queue_undo_remove(&mut self, item: UndoRemoveItem) -> BackendResult<bool> {
        let key = format!("queue_undo:{}:{}", item.queue_id, item.index);
        self.submit_cached_result(key, move |backend| backend.queue_undo_remove(item))
    }

    fn queue_clear(&mut self) -> BackendResult<()> {
        self.submit_cached_result("queue_clear".into(), |backend| backend.queue_clear())
    }

    fn library_state(&self) -> LibraryData {
        match self.library_result() {
            Ok(data) => data,
            Err(_) => crate::app::empty_library(),
        }
    }

    fn library_result(&self) -> BackendResult<LibraryData> {
        self.fetch_cached_after(
            "library".into(),
            Duration::from_secs(30),
            |backend| backend.library_result(),
            |state, res| {
                if let Ok(data) = res {
                    state.saved_uris.retain(|uri| {
                        !uri.starts_with("spotify:playlist:")
                            && !uri.starts_with("spotify:album:")
                            && !uri.starts_with("spotify:artist:")
                    });
                    state
                        .saved_uris
                        .extend(data.playlists.iter().map(|p| p.uri.clone()));
                    state
                        .saved_uris
                        .extend(data.albums.iter().map(|a| a.uri.clone()));
                    state
                        .saved_uris
                        .extend(data.artists.iter().map(|a| a.uri.clone()));
                }
            },
        )
    }

    fn library_playlists_result(&self) -> BackendResult<Vec<Playlist>> {
        self.fetch_cached_after(
            "library_playlists".into(),
            Duration::from_secs(30),
            |backend| backend.library_playlists_result(),
            |state, res| {
                if let Ok(playlists) = res {
                    state
                        .saved_uris
                        .retain(|uri| !uri.starts_with("spotify:playlist:"));
                    state
                        .saved_uris
                        .extend(playlists.iter().map(|p| p.uri.clone()));
                }
            },
        )
    }

    fn library_albums_result(&self) -> BackendResult<Vec<Album>> {
        self.fetch_cached_after(
            "library_albums".into(),
            Duration::from_secs(30),
            |backend| backend.library_albums_result(),
            |state, res| {
                if let Ok(albums) = res {
                    state
                        .saved_uris
                        .retain(|uri| !uri.starts_with("spotify:album:"));
                    state
                        .saved_uris
                        .extend(albums.iter().map(|a| a.uri.clone()));
                }
            },
        )
    }

    fn library_artists_result(&self) -> BackendResult<Vec<Artist>> {
        self.fetch_cached_after(
            "library_artists".into(),
            Duration::from_secs(30),
            |backend| backend.library_artists_result(),
            |state, res| {
                if let Ok(artists) = res {
                    state
                        .saved_uris
                        .retain(|uri| !uri.starts_with("spotify:artist:"));
                    state
                        .saved_uris
                        .extend(artists.iter().map(|a| a.uri.clone()));
                }
            },
        )
    }

    fn retry_failed(&self) {
        let shared = Arc::clone(&self.shared);
        let _ = self.tx.send(Message::Command(Box::new(move |backend, _| {
            backend.retry_failed();
            let hold = backend.rate_limit_hold();
            let remaining = backend.rate_limit_remaining_secs();
            let mut state = lock(&shared);
            state.rate_limit_hold = hold;
            state.rate_limit_remaining_secs = remaining;
            if !(hold && remaining > 0) {
                state.clear_error_entries();
            }
        })));
        let mut state = lock(&self.shared);
        if !(state.rate_limit_hold && state.rate_limit_remaining_secs > 0) {
            state.clear_error_entries();
        }
    }

    fn rate_limit_remaining_secs(&self) -> u64 {
        lock(&self.shared).rate_limit_remaining_secs
    }

    fn rate_limit_hold(&self) -> bool {
        lock(&self.shared).rate_limit_hold
    }

    fn save_track(&mut self, track: Track) -> BackendResult<()> {
        let uri = track.uri.clone();
        {
            let mut state = lock(&self.shared);
            state.liked_uris.insert(uri.clone());
            state.liked_checked.insert(uri);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.save_track(track) {
                log_mutation_error("save_track", err);
            }
            let mut state = lock(&shared);
            state.mark_stale("liked_details");
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn remove_track(&mut self, track: Track) -> BackendResult<()> {
        let uri = track.uri.clone();
        {
            let mut state = lock(&self.shared);
            state.liked_uris.remove(&uri);
            state.liked_checked.insert(uri);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.remove_track(track) {
                log_mutation_error("remove_track", err);
            }
            let mut state = lock(&shared);
            state.mark_stale("liked_details");
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn save_album(&mut self, album: Album) -> BackendResult<()> {
        let uri = album.uri.clone();
        {
            let mut state = lock(&self.shared);
            state.saved_uris.insert(uri.clone());
            state.saved_checked.insert(uri);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.save_album(album) {
                log_mutation_error("save_album", err);
            }
            let mut state = lock(&shared);
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn remove_album(&mut self, album: Album) -> BackendResult<()> {
        let uri = album.uri.clone();
        {
            let mut state = lock(&self.shared);
            state.saved_uris.remove(&uri);
            state.saved_checked.insert(uri);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.remove_album(album) {
                log_mutation_error("remove_album", err);
            }
            let mut state = lock(&shared);
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn follow_artist(&mut self, artist: Artist) -> BackendResult<()> {
        let uri = artist.uri.clone();
        {
            let mut state = lock(&self.shared);
            state.saved_uris.insert(uri.clone());
            state.saved_checked.insert(uri);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.follow_artist(artist) {
                log_mutation_error("follow_artist", err);
            }
            let mut state = lock(&shared);
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn unfollow_artist(&mut self, artist: Artist) -> BackendResult<()> {
        let uri = artist.uri.clone();
        {
            let mut state = lock(&self.shared);
            state.saved_uris.remove(&uri);
            state.saved_checked.insert(uri);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.unfollow_artist(artist) {
                log_mutation_error("unfollow_artist", err);
            }
            let mut state = lock(&shared);
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn is_saved(&self, uri: &str) -> bool {
        {
            let state = lock(&self.shared);
            if state.liked_uris.contains(uri) || state.saved_uris.contains(uri) {
                return true;
            }
            if state.saved_checked.contains(uri) {
                return false;
            }
        }
        {
            let mut state = lock(&self.shared);
            state.saved_checked.insert(uri.to_string());
        }
        let uri_owned = uri.to_string();
        let shared = Arc::clone(&self.shared);
        let job: Job = Box::new(move |backend, _| {
            if backend.is_saved(&uri_owned) {
                let mut state = lock(&shared);
                if uri_owned.starts_with("spotify:track:") {
                    state.liked_uris.insert(uri_owned);
                } else {
                    state.saved_uris.insert(uri_owned);
                }
                state.generation = state.generation.wrapping_add(1);
            }
        });
        let _ = self.tx.send(Message::Prefetch(job));
        false
    }

    fn playlist_get(&self, id: &str) -> BackendResult<PlaylistDetails> {
        let key = format!("playlist:{id}");
        let id_owned = id.to_string();
        self.fetch_cached(key, Duration::from_secs(30), move |backend| {
            backend.playlist_get(&id_owned)
        })
    }

    fn playlist_create(
        &mut self,
        name: &str,
        description: Option<&str>,
    ) -> BackendResult<Playlist> {
        let key = format!(
            "create-playlist:{}|{}",
            name,
            description.unwrap_or_default()
        );
        let name = name.to_string();
        let description = description.map(str::to_string);
        self.submit_cached_result(key, move |backend| {
            backend.playlist_create(&name, description.as_deref())
        })
    }

    fn playlist_update_details(&mut self, id: &str, patch: PlaylistPatch) -> BackendResult<()> {
        let id_owned = id.to_string();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_update_details(&id_owned, patch) {
                log_mutation_error("playlist_update_details", err);
            }
            let mut state = lock(&shared);
            invalidate_playlist(&mut state, &id_owned);
        });
        Ok(())
    }

    fn playlist_add_tracks(&mut self, id: &str, tracks: Vec<Track>) -> BackendResult<()> {
        let id_owned = id.to_string();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_add_tracks(&id_owned, tracks) {
                log_mutation_error("playlist_add_tracks", err);
            }
            let mut state = lock(&shared);
            invalidate_playlist(&mut state, &id_owned);
        });
        Ok(())
    }

    fn playlist_remove_tracks(&mut self, id: &str, indices: Vec<usize>) -> BackendResult<()> {
        let id_owned = id.to_string();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_remove_tracks(&id_owned, indices) {
                log_mutation_error("playlist_remove_tracks", err);
            }
            let mut state = lock(&shared);
            invalidate_playlist(&mut state, &id_owned);
        });
        Ok(())
    }

    fn playlist_reorder(&mut self, id: &str, from: usize, to: usize) -> BackendResult<()> {
        let id_owned = id.to_string();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_reorder(&id_owned, from, to) {
                log_mutation_error("playlist_reorder", err);
            }
            let mut state = lock(&shared);
            invalidate_playlist(&mut state, &id_owned);
        });
        Ok(())
    }

    fn playlist_save(&mut self, id: &str) -> BackendResult<()> {
        let id_owned = id.to_string();
        let uri = format!(
            "spotify:playlist:{}",
            id.trim_start_matches("spotify:playlist:")
        );
        {
            let mut state = lock(&self.shared);
            state.saved_uris.insert(uri);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_save(&id_owned) {
                log_mutation_error("playlist_save", err);
            }
            let mut state = lock(&shared);
            invalidate_playlist(&mut state, &id_owned);
        });
        Ok(())
    }

    fn playlist_unsave(&mut self, id: &str) -> BackendResult<()> {
        let id_owned = id.to_string();
        let uri = format!(
            "spotify:playlist:{}",
            id.trim_start_matches("spotify:playlist:")
        );
        {
            let mut state = lock(&self.shared);
            state.saved_uris.remove(&uri);
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_unsave(&id_owned) {
                log_mutation_error("playlist_unsave", err);
            }
            let mut state = lock(&shared);
            invalidate_playlist(&mut state, &id_owned);
        });
        Ok(())
    }

    fn liked_details(&self) -> BackendResult<PlaylistDetails> {
        self.fetch_cached_after(
            "liked_details".into(),
            Duration::from_secs(30),
            |backend| backend.liked_details(),
            |state, res| {
                if let Ok(details) = res {
                    state.liked_uris = details
                        .track_list
                        .iter()
                        .filter(|t| !t.is_local)
                        .map(|t| t.uri.clone())
                        .collect();
                    state.liked_checked.clear();
                }
            },
        )
    }

    fn local_tracks(&self) -> BackendResult<Vec<Track>> {
        self.fetch_cached("local_tracks".into(), Duration::from_secs(60), |backend| {
            backend.local_tracks()
        })
    }

    fn get_album(&self, id: &str) -> BackendResult<AlbumDetails> {
        let key = format!("album:{id}");
        let id_owned = id.to_string();
        self.fetch_cached(key, Duration::from_secs(30), move |backend| {
            backend.get_album(&id_owned)
        })
    }

    fn get_artist(&self, id: &str) -> BackendResult<ArtistDetails> {
        let key = format!("artist:{id}");
        let id_owned = id.to_string();
        self.fetch_cached(key, Duration::from_secs(30), move |backend| {
            backend.get_artist(&id_owned)
        })
    }

    fn get_track(&self, id: &str) -> BackendResult<Option<Track>> {
        let key = format!("track:{id}");
        let id_owned = id.to_string();
        self.fetch_cached(key, Duration::from_secs(60), move |backend| {
            backend.get_track(&id_owned)
        })
    }

    fn show_details(&self, id: &str) -> BackendResult<ShowDetails> {
        let key = format!("show_details:{id}");
        let id_owned = id.to_string();
        self.fetch_cached_after(
            key,
            Duration::from_secs(30),
            move |backend| backend.show_details(&id_owned),
            |state, res| {
                if let Ok(details) = res {
                    match details.saved.or(details.show.is_saved) {
                        Some(true) => {
                            state.saved_uris.insert(details.show.uri.clone());
                        }
                        Some(false) => {
                            state.saved_uris.remove(&details.show.uri);
                        }
                        None => {}
                    }
                }
            },
        )
    }

    fn show_episodes(&self, id: &str, offset: u32, limit: u32) -> BackendResult<ShowEpisodes> {
        let key = format!("show_episodes:{id}|{offset}|{limit}");
        let id_owned = id.to_string();
        let id_after = id.to_string();
        self.fetch_cached_after(
            key,
            Duration::from_secs(60),
            move |backend| backend.show_episodes(&id_owned, offset, limit),
            move |state, res| {
                if let Ok(page) = res {
                    let details_key = format!("show_details:{id_after}");
                    if let Some(entry) = state.entries.get_mut(&details_key) {
                        if let Some(Ok(details)) = entry
                            .value
                            .as_mut()
                            .and_then(|value| value.downcast_mut::<BackendResult<ShowDetails>>())
                        {
                            let known: HashSet<String> =
                                details.episodes.iter().map(|e| e.id.clone()).collect();
                            for episode in &page.items {
                                if !known.contains(&episode.id) {
                                    details.episodes.push(episode.clone());
                                }
                            }
                            details.offset = page.offset;
                            details.limit = page.limit;
                            details.total_episodes = page.total;
                            details.next_offset = page.next_offset;
                        }
                    }
                }
            },
        )
    }

    fn episode(&self, id: &str) -> BackendResult<EpisodeDetails> {
        let key = format!("episode:{id}");
        let id_owned = id.to_string();
        self.fetch_cached(key, Duration::from_secs(30), move |backend| {
            backend.episode(&id_owned)
        })
    }

    fn saved_shows(&self) -> BackendResult<Vec<Show>> {
        self.fetch_cached_after(
            "saved_shows".into(),
            Duration::from_secs(30),
            |backend| backend.saved_shows(),
            |state, res| {
                if let Ok(shows) = res {
                    state
                        .saved_uris
                        .retain(|uri| !uri.starts_with("spotify:show:"));
                    state
                        .saved_uris
                        .extend(shows.iter().map(|show| show.uri.clone()));
                }
            },
        )
    }

    fn save_show(&mut self, show: Show) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.saved_uris.insert(show.uri.clone());
            state.saved_checked.insert(show.uri.clone());
        }
        let key = format!("show_details:{}", show.id);
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.save_show(show) {
                log_mutation_error("save_show", err);
            }
            let mut state = lock(&shared);
            state.mark_stale(&key);
            state.mark_stale("saved_shows");
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn remove_show(&mut self, show: Show) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.saved_uris.remove(&show.uri);
            state.saved_checked.insert(show.uri.clone());
        }
        let key = format!("show_details:{}", show.id);
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.remove_show(show) {
                log_mutation_error("remove_show", err);
            }
            let mut state = lock(&shared);
            state.mark_stale(&key);
            state.mark_stale("saved_shows");
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn save_episode(&mut self, episode: Episode) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.episode_saved_uris.insert(episode.uri.clone());
            state.episode_checked.insert(episode.uri.clone());
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.save_episode(episode) {
                log_mutation_error("save_episode", err);
            }
            let mut state = lock(&shared);
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn remove_episode(&mut self, episode: Episode) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.episode_saved_uris.remove(&episode.uri);
            state.episode_checked.insert(episode.uri.clone());
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.remove_episode(episode) {
                log_mutation_error("remove_episode", err);
            }
            let mut state = lock(&shared);
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn is_episode_saved(&self, uri: &str) -> bool {
        {
            let state = lock(&self.shared);
            if state.episode_saved_uris.contains(uri) {
                return true;
            }
            if state.episode_checked.contains(uri) {
                return false;
            }
        }
        {
            let mut state = lock(&self.shared);
            state.episode_checked.insert(uri.to_string());
        }
        let uri_owned = uri.to_string();
        let shared = Arc::clone(&self.shared);
        let job: Job = Box::new(move |backend, _| {
            if backend.is_episode_saved(&uri_owned) {
                let mut state = lock(&shared);
                state.episode_saved_uris.insert(uri_owned);
                state.generation = state.generation.wrapping_add(1);
            }
        });
        let _ = self.tx.send(Message::Prefetch(job));
        false
    }

    fn audiobook(&self, id: &str) -> BackendResult<Audiobook> {
        let key = format!("audiobook:{id}");
        let id_owned = id.to_string();
        self.fetch_cached(key, Duration::from_secs(30), move |backend| {
            backend.audiobook(&id_owned)
        })
    }

    fn audiobook_details(&self, id: &str) -> BackendResult<AudiobookDetails> {
        let key = format!("audiobook_details:{id}");
        let id_owned = id.to_string();
        self.fetch_cached_after(
            key,
            Duration::from_secs(30),
            move |backend| backend.audiobook_details(&id_owned),
            |state, res| {
                if let Ok(details) = res {
                    match details.saved.or(details.audiobook.is_saved) {
                        Some(true) => {
                            state.saved_uris.insert(details.audiobook.uri.clone());
                        }
                        Some(false) => {
                            state.saved_uris.remove(&details.audiobook.uri);
                        }
                        None => {}
                    }
                }
            },
        )
    }

    fn audiobook_chapters(&self, id: &str, offset: u32, limit: u32) -> BackendResult<ChapterPage> {
        let key = format!("audiobook_chapters:{id}|{offset}|{limit}");
        let id_owned = id.to_string();
        self.fetch_cached_after(
            key,
            Duration::from_secs(60),
            move |backend| backend.audiobook_chapters(&id_owned, offset, limit),
            |state, res| {
                if let Ok(page) = res {
                    let details_key = format!("audiobook_details:{}", page.audiobook_id);
                    if let Some(entry) = state.entries.get_mut(&details_key) {
                        if let Some(Ok(details)) = entry.value.as_mut().and_then(|value| {
                            value.downcast_mut::<BackendResult<AudiobookDetails>>()
                        }) {
                            let known: HashSet<String> =
                                details.chapters.iter().map(|c| c.id.clone()).collect();
                            for chapter in &page.items {
                                if !known.contains(&chapter.id) {
                                    details.chapters.push(chapter.clone());
                                }
                            }
                            details.offset = page.offset;
                            details.limit = page.limit;
                            details.total_chapters = page.total;
                            details.next_offset = page.next_offset;
                        }
                    }
                }
            },
        )
    }

    fn saved_audiobooks(&self) -> BackendResult<Vec<Audiobook>> {
        self.fetch_cached_after(
            "saved_audiobooks".into(),
            Duration::from_secs(30),
            |backend| backend.saved_audiobooks(),
            |state, res| {
                if let Ok(books) = res {
                    state
                        .saved_uris
                        .retain(|uri| !uri.starts_with("spotify:audiobook:"));
                    state
                        .saved_uris
                        .extend(books.iter().map(|book| book.uri.clone()));
                }
            },
        )
    }

    fn save_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.saved_uris.insert(audiobook.uri.clone());
            state.saved_checked.insert(audiobook.uri.clone());
        }
        let key = format!("audiobook_details:{}", audiobook.id);
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.save_audiobook(audiobook) {
                log_mutation_error("save_audiobook", err);
            }
            let mut state = lock(&shared);
            state.mark_stale(&key);
            state.mark_stale("saved_audiobooks");
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn remove_audiobook(&mut self, audiobook: Audiobook) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.saved_uris.remove(&audiobook.uri);
            state.saved_checked.insert(audiobook.uri.clone());
        }
        let key = format!("audiobook_details:{}", audiobook.id);
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.remove_audiobook(audiobook) {
                log_mutation_error("remove_audiobook", err);
            }
            let mut state = lock(&shared);
            state.mark_stale(&key);
            state.mark_stale("saved_audiobooks");
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn playlist_set_cover(&mut self, id: &str, image: &[u8]) -> BackendResult<()> {
        let id_owned = id.to_string();
        let image = image.to_vec();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_set_cover(&id_owned, &image) {
                log_mutation_error("playlist_set_cover", err);
            }
            let mut state = lock(&shared);
            invalidate_playlist(&mut state, &id_owned);
        });
        Ok(())
    }

    fn playlist_set_visibility(&mut self, id: &str, public: bool) -> BackendResult<()> {
        let id_owned = id.to_string();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_set_visibility(&id_owned, public) {
                log_mutation_error("playlist_set_visibility", err);
            }
            let mut state = lock(&shared);
            invalidate_playlist(&mut state, &id_owned);
        });
        Ok(())
    }

    fn playlist_delete(&mut self, id: &str) -> BackendResult<()> {
        let id_owned = id.to_string();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.playlist_delete(&id_owned) {
                log_mutation_error("playlist_delete", err);
            }
            let mut state = lock(&shared);
            state.mark_stale_prefix("playlist:");
            invalidate_library_related(&mut state);
        });
        Ok(())
    }

    fn playlist_import(&mut self, id: &str, reference: &str) -> BackendResult<usize> {
        let key = format!("import-playlist:{id}|{reference}");
        let id_owned = id.to_string();
        let reference_owned = reference.to_string();
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result(key, move |backend| {
            let result = backend.playlist_import(&id_owned, &reference_owned);
            if result.is_ok() {
                let mut state = lock(&shared);
                invalidate_playlist(&mut state, &id_owned);
            }
            result
        })
    }

    fn local_scan(&self, folder: &str) -> BackendResult<Vec<Track>> {
        let key = format!("local_scan:{folder}");
        let folder_owned = folder.to_string();
        self.fetch_cached(key, Duration::from_secs(30), move |backend| {
            backend.local_scan(&folder_owned)
        })
    }

    fn get_audio_settings(&self) -> AudioSettings {
        lock(&self.shared).audio_settings.clone()
    }

    fn set_audio_settings(&mut self, settings: AudioSettings) -> BackendResult<()> {
        let settings = settings.validated();
        {
            let mut state = lock(&self.shared);
            state.audio_settings = settings.clone();
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.set_audio_settings(settings) {
                log_mutation_error("set_audio_settings", err);
            }
            let audio = backend.get_audio_settings();
            let mut state = lock(&shared);
            state.audio_settings = audio;
        });
        Ok(())
    }

    fn get_cache_path(&self) -> Option<String> {
        lock(&self.shared).cache_path.clone()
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
        {
            let mut state = lock(&self.shared);
            state.cache_path = cleaned.clone();
        }
        let path_for_job = cleaned.clone();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.set_cache_path(path_for_job.as_deref()) {
                log_mutation_error("set_cache_path", err);
            }
            let cache = backend.get_cache_path();
            let mut state = lock(&shared);
            state.cache_path = cache;
        });
        Ok(())
    }

    fn home(&self) -> BackendResult<HomeData> {
        self.fetch_cached("home".into(), Duration::from_secs(30), |backend| {
            backend.home()
        })
    }

    fn start_blend(&mut self, _source_id: &str) -> BackendResult<BlendSourceResult> {
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.start_blend("") {
                log_mutation_error("start_blend", err);
            }
            let mut state = lock(&shared);
            state.generation = state.generation.wrapping_add(1);
        });
        Ok(BlendSourceResult {
            started: false,
            message: Some(
                "Spotify has no public Blend API. Create a Blend in Spotify and open it here."
                    .into(),
            ),
        })
    }

    fn search(&self, query: &str, filter: &str) -> BackendResult<SearchResultSet> {
        self.search_page(query, filter, 0, 20)
    }

    fn search_page(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        let key = format!("search:{query}|{filter}|{offset}|{limit}");
        let query_owned = query.to_string();
        let filter_owned = filter.to_string();
        self.fetch_cached(key, Duration::from_secs(60), move |backend| {
            backend.search_page(&query_owned, &filter_owned, offset, limit)
        })
    }

    fn search_history(&self) -> SearchHistory {
        lock(&self.shared).search_history.clone()
    }

    fn add_search_history(&mut self, query: &str, item: Option<SearchItem>) {
        {
            let mut state = lock(&self.shared);
            let trimmed = query.trim();
            if !trimmed.is_empty() {
                state
                    .search_history
                    .recent_queries
                    .retain(|existing| existing != trimmed);
                state
                    .search_history
                    .recent_queries
                    .insert(0, trimmed.to_string());
                state.search_history.recent_queries.truncate(20);
            }
            if let Some(item) = &item {
                state
                    .search_history
                    .recent_items
                    .retain(|existing| existing.uri != item.uri);
                state.search_history.recent_items.insert(0, item.clone());
                state.search_history.recent_items.truncate(20);
            }
        }
        let query = query.to_string();
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            backend.add_search_history(&query, item);
            let history = backend.search_history();
            let mut state = lock(&shared);
            state.search_history = history;
        });
    }

    fn clear_search_history(&mut self) {
        {
            let mut state = lock(&self.shared);
            state.search_history = SearchHistory {
                recent_queries: vec![],
                recent_items: vec![],
            };
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            backend.clear_search_history();
            let history = backend.search_history();
            let mut state = lock(&shared);
            state.search_history = history;
        });
    }

    fn lyrics(&self, track: &Track, provider: Option<&str>) -> BackendResult<Lyrics> {
        let key = format!("lyrics:{}|{}", track.uri, provider.unwrap_or(""));
        let track_owned = track.clone();
        let provider_owned = provider.map(str::to_string);
        self.fetch_cached(key, Duration::from_secs(300), move |backend| {
            backend.lyrics(&track_owned, provider_owned.as_deref())
        })
    }

    fn lyrics_providers(&self) -> Vec<LyricsProviderOption> {
        lock(&self.shared).providers.clone()
    }

    fn report_lyrics(&mut self, payload: LyricsReport) -> BackendResult<()> {
        if payload.description.trim().is_empty() {
            return Err("Lyrics report needs a description".into());
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.report_lyrics(payload) {
                log_mutation_error("report_lyrics", err);
            }
            let mut state = lock(&shared);
            state.generation = state.generation.wrapping_add(1);
        });
        Ok(())
    }

    fn profile(&self) -> BackendResult<User> {
        self.fetch_cached("profile".into(), Duration::from_secs(60), |backend| {
            backend.profile()
        })
    }

    fn devices(&self) -> BackendResult<Vec<Device>> {
        match self.fetch_cached("devices".into(), Duration::from_secs(15), |backend| {
            backend.devices()
        }) {
            Err(err) if is_loading_error(&err) => Ok(vec![]),
            other => other,
        }
    }

    fn transfer_playback(&mut self, device_id: &str, play: bool) -> BackendResult<()> {
        let device_id = device_id.to_string();
        {
            let mut state = lock(&self.shared);
            if let Some(entry) = state.entries.get_mut("devices") {
                if let Some(Ok(devices)) = entry
                    .value
                    .as_mut()
                    .and_then(|value| value.downcast_mut::<BackendResult<Vec<Device>>>())
                {
                    for device in devices.iter_mut() {
                        device.active = device.id == device_id;
                    }
                }
            }
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.transfer_playback(&device_id, play) {
                log_mutation_error("transfer_playback", err);
            }
            let mut state = lock(&shared);
            state.mark_stale("devices");
        });
        Ok(())
    }

    fn recently_played(&self) -> BackendResult<Vec<Track>> {
        self.fetch_cached(
            "recently_played".into(),
            Duration::from_secs(30),
            |backend| backend.recently_played(),
        )
    }

    // ---------------- internal web-player API (strand s16/s17) ----------------

    fn set_web_cookie(&mut self, cookie: Option<&str>) -> BackendResult<()> {
        let trimmed = match cookie {
            Some(raw) => {
                let t = raw.trim();
                if t.is_empty() {
                    return Err("sp_dc cookie is empty".into());
                }
                if t.chars().any(|c| c.is_control()) {
                    return Err("sp_dc cookie contains invalid characters".into());
                }
                Some(t.to_string())
            }
            None => None,
        };
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result("web_cookie_set".into(), move |backend| {
            let result = backend.set_web_cookie(trimmed.as_deref());
            let mut state = lock(&shared);
            state.web_token_status = backend.web_token_status();
            if result.is_ok() {
                invalidate_web_session_caches(&mut state);
            }
            result
        })
    }

    fn clear_web_cookie(&mut self) -> BackendResult<()> {
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result("web_cookie_clear".into(), move |backend| {
            let result = backend.clear_web_cookie();
            let mut state = lock(&shared);
            state.web_token_status = backend.web_token_status();
            if result.is_ok() {
                invalidate_web_session_caches(&mut state);
            }
            result
        })
    }

    fn web_token_status(&self) -> WebTokenStatus {
        lock(&self.shared).web_token_status.clone()
    }

    fn browse_all(&self) -> BackendResult<BrowseAll> {
        self.fetch_cached("browse_all".into(), Duration::from_secs(300), |backend| {
            backend.browse_all()
        })
    }

    fn browse_page(
        &self,
        uri: &str,
        page_offset: u32,
        section_offset: u32,
    ) -> BackendResult<BrowsePage> {
        let key = format!("browse_page:{uri}|{page_offset}|{section_offset}");
        let uri_owned = uri.to_string();
        self.fetch_cached(key, Duration::from_secs(300), move |backend| {
            backend.browse_page(&uri_owned, page_offset, section_offset)
        })
    }

    fn browse_section(&self, uri: &str, offset: u32, limit: u32) -> BackendResult<BrowseSection> {
        let key = format!("browse_section:{uri}|{offset}|{limit}");
        let uri_owned = uri.to_string();
        self.fetch_cached(key, Duration::from_secs(300), move |backend| {
            backend.browse_section(&uri_owned, offset, limit)
        })
    }

    fn radio_for_seed(&self, seed_uri: &str) -> BackendResult<PlaylistDetails> {
        let key = format!("radio:{seed_uri}");
        let seed_owned = seed_uri.to_string();
        self.fetch_cached(key, Duration::from_secs(5), move |backend| {
            backend.radio_for_seed(&seed_owned)
        })
    }

    fn playlist_recommendations(
        &self,
        playlist_uri: &str,
        limit: u32,
    ) -> BackendResult<Vec<Track>> {
        let key = format!("playlist_recs:{playlist_uri}|{limit}");
        let uri_owned = playlist_uri.to_string();
        self.fetch_cached(key, Duration::from_secs(600), move |backend| {
            backend.playlist_recommendations(&uri_owned, limit)
        })
    }

    fn related_artists(&self, artist_id: &str) -> BackendResult<Vec<Artist>> {
        let key = format!("related_artists:{artist_id}");
        let id_owned = artist_id.to_string();
        self.fetch_cached(key, Duration::from_secs(3600), move |backend| {
            backend.related_artists(&id_owned)
        })
    }

    fn track_credits(&self, track_uri: &str) -> BackendResult<TrackCredits> {
        let key = format!("credits:{track_uri}");
        let uri_owned = track_uri.to_string();
        self.fetch_cached(key, Duration::from_secs(3600), move |backend| {
            backend.track_credits(&uri_owned)
        })
    }

    fn user_profile(&self, user_id_or_uri: &str) -> BackendResult<UserProfile> {
        let key = format!("user_profile:{user_id_or_uri}");
        let id_owned = user_id_or_uri.to_string();
        self.fetch_cached(key, Duration::from_secs(300), move |backend| {
            backend.user_profile(&id_owned)
        })
    }

    fn search_users(&self, query: &str) -> BackendResult<Vec<UserRef>> {
        let key = format!("search_users:{query}");
        let query_owned = query.to_string();
        self.fetch_cached(key, Duration::from_secs(60), move |backend| {
            backend.search_users(&query_owned)
        })
    }

    fn follow_user(&mut self, user_id_or_uri: &str) -> BackendResult<()> {
        let id_owned = user_id_or_uri.to_string();
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result(format!("follow:{id_owned}"), move |backend| {
            let result = backend.follow_user(&id_owned);
            if result.is_ok() {
                let mut state = lock(&shared);
                state.mark_stale("followed_users");
                state.mark_stale_prefix("user_profile:");
                state.mark_stale_prefix("npv:");
            }
            result
        })
    }

    fn unfollow_user(&mut self, user_id_or_uri: &str) -> BackendResult<()> {
        let id_owned = user_id_or_uri.to_string();
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result(format!("unfollow:{id_owned}"), move |backend| {
            let result = backend.unfollow_user(&id_owned);
            if result.is_ok() {
                let mut state = lock(&shared);
                state.mark_stale("followed_users");
                state.mark_stale_prefix("user_profile:");
                state.mark_stale_prefix("npv:");
            }
            result
        })
    }

    fn followed_users(&self) -> BackendResult<Vec<UserRef>> {
        self.fetch_cached(
            "followed_users".into(),
            Duration::from_secs(60),
            |backend| backend.followed_users(),
        )
    }

    fn now_playing_panel(
        &self,
        track_uri: &str,
        artist_uri: Option<&str>,
    ) -> BackendResult<NpvPanel> {
        let key = format!("npv:{track_uri}|{}", artist_uri.unwrap_or(""));
        let track_owned = track_uri.to_string();
        let artist_owned = artist_uri.map(str::to_string);
        self.fetch_cached(key, Duration::from_secs(3600), move |backend| {
            backend.now_playing_panel(&track_owned, artist_owned.as_deref())
        })
    }

    fn friend_activity(&self) -> BackendResult<Vec<FriendActivity>> {
        self.fetch_cached(
            "friend_activity".into(),
            Duration::from_secs(1),
            |backend| backend.friend_activity(),
        )
    }

    fn friend_hidden_state(&self, username: &str) -> BackendResult<FriendHiddenState> {
        let key = format!("friend_hidden:{username}");
        let user_owned = username.to_string();
        self.fetch_cached(key, Duration::from_secs(60), move |backend| {
            backend.friend_hidden_state(&user_owned)
        })
    }

    fn friend_hide(&mut self, username: &str, hide: bool) -> BackendResult<()> {
        let key = format!("friend_hide:{username}:{hide}");
        let user_owned = username.to_string();
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result(key, move |backend| {
            let result = backend.friend_hide(&user_owned, hide);
            if result.is_ok() {
                let mut state = lock(&shared);
                state.mark_stale("friend_activity");
                state.mark_stale(&format!("friend_hidden:{user_owned}"));
            }
            result
        })
    }

    fn account_info(&self) -> BackendResult<AccountInfo> {
        self.fetch_cached("account_info".into(), Duration::from_secs(60), |backend| {
            backend.account_info()
        })
    }

    fn blend_create(&mut self) -> BackendResult<BlendInfo> {
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result("blend_create".into(), move |backend| {
            let result = backend.blend_create();
            if result.is_ok() {
                let mut state = lock(&shared);
                state.mark_stale_prefix("playlist:");
                state.mark_stale("library");
            }
            result
        })
    }

    fn blend_join(&mut self, invite: &str) -> BackendResult<BlendInfo> {
        let invite_owned = invite.trim().to_string();
        let key = format!("blend_join:{invite_owned}");
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result(key, move |backend| {
            let result = backend.blend_join(&invite_owned);
            if result.is_ok() {
                let mut state = lock(&shared);
                state.mark_stale_prefix("playlist:");
                state.mark_stale("library");
            }
            result
        })
    }

    fn blend_leave(&mut self, playlist_uri: &str) -> BackendResult<()> {
        let uri_owned = playlist_uri.trim().to_string();
        let key = format!("blend_leave:{uri_owned}");
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result(key, move |backend| {
            let result = backend.blend_leave(&uri_owned);
            if result.is_ok() {
                let mut state = lock(&shared);
                state.mark_stale_prefix("playlist:");
                state.mark_stale("library");
            }
            result
        })
    }

    fn autoplay_context(&self, last_track_uri: &str) -> BackendResult<AutoplayPlan> {
        let key = format!("autoplay_context:{last_track_uri}");
        let uri_owned = last_track_uri.to_string();
        self.fetch_cached(key, Duration::from_secs(30), move |backend| {
            backend.autoplay_context(&uri_owned)
        })
    }

    fn cache_info(&self) -> BackendResult<CacheInfo> {
        self.fetch_cached("cache_info".into(), Duration::from_secs(2), |backend| {
            backend.cache_info()
        })
    }

    fn clear_cache(&mut self) -> BackendResult<()> {
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result("clear_cache".into(), move |backend| {
            let result = backend.clear_cache();
            if result.is_ok() {
                let mut state = lock(&shared);
                state.mark_stale("cache_info");
            }
            result
        })
    }

    fn prefetch(&mut self, tracks: &[Track]) -> BackendResult<PrefetchReport> {
        let tracks = tracks.to_vec();
        let shared = Arc::clone(&self.shared);
        self.submit_cached_result("prefetch".into(), move |backend| {
            let result = backend.prefetch(&tracks);
            if result.is_ok() {
                let mut state = lock(&shared);
                state.mark_stale("cache_info");
            }
            result
        })
    }

    fn playback_error(&self) -> Option<String> {
        let state = lock(&self.shared);
        if state.pending_play_ops > 0 || !state.play_attempted {
            return None;
        }
        state
            .command_error
            .as_deref()
            .or(state.engine_error.as_deref())
            .map(crate::app::playback_error_display)
    }

    fn offline_state(&self) -> OfflineState {
        let state = lock(&self.shared);
        let mut offline = state.offline.clone();
        if let Some(reason) = offline.reason.take() {
            let shown = crate::app::playback_error_display(&reason);
            if !shown.trim().is_empty() {
                offline.reason = Some(shown);
            }
        }
        if let Some(error) = state
            .command_error
            .as_deref()
            .or(state.engine_error.as_deref())
        {
            offline.reason = Some(crate::app::playback_error_display(error));
        }
        offline
    }

    fn search_web_tracks(
        &self,
        query: &str,
        offset: u32,
        limit: u32,
    ) -> BackendResult<SearchResultSet> {
        let key = format!("search_web:{query}|{offset}|{limit}");
        let query_owned = query.to_string();
        self.fetch_cached(key, Duration::from_secs(120), move |backend| {
            backend.search_web_tracks(&query_owned, offset, limit)
        })
    }

    fn auth_status(&self) -> AuthStatus {
        lock(&self.shared).auth_status.clone()
    }

    fn auth_events(&self) -> Vec<AuthEvent> {
        lock(&self.shared).auth_events.clone()
    }

    fn login(&mut self) -> BackendResult<()> {
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.login() {
                log_mutation_error("login", err);
            }
            let mut state = lock(&shared);
            state.clear_data();
            let auth_status = backend.auth_status();
            let auth_events = backend.auth_events();
            state.auth_status = auth_status;
            state.auth_events = auth_events;
        });
        Ok(())
    }

    fn logout(&mut self) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.auth_status.authenticated = false;
            state.auth_status.user_name = None;
            state.auth_status.product = None;
            state.login_started = false;
            state.clear_data();
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.logout() {
                log_mutation_error("logout", err);
            }
            let mut state = lock(&shared);
            state.clear_data();
            let auth_status = backend.auth_status();
            let auth_events = backend.auth_events();
            state.auth_status = auth_status;
            state.auth_events = auth_events;
        });
        Ok(())
    }

    fn login_start(&mut self) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.login_started = true;
            state.login_poll_result = None;
            state.login_poll_in_flight = false;
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            if let Err(err) = backend.login_start() {
                log_mutation_error("login_start", err.clone());
                let mut state = lock(&shared);
                state.login_poll_result = Some(LoginPoll::Failed(err));
            }
            let auth_events = backend.auth_events();
            let mut state = lock(&shared);
            state.auth_events = auth_events;
        });
        Ok(())
    }

    fn login_poll(&mut self) -> LoginPoll {
        {
            let mut state = lock(&self.shared);
            if let Some(result) = state.login_poll_result.take() {
                return result;
            }
            if !state.login_started {
                return LoginPoll::Idle;
            }
            if state.login_poll_in_flight {
                return LoginPoll::Pending;
            }
            state.login_poll_in_flight = true;
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            let poll = backend.login_poll();
            let auth_status = backend.auth_status();
            let auth_events = backend.auth_events();
            let mut state = lock(&shared);
            state.login_poll_in_flight = false;
            state.auth_status = auth_status;
            state.auth_events = auth_events;
            if matches!(poll, LoginPoll::Succeeded) {
                state.login_started = false;
                state.clear_data();
            }
            if !matches!(poll, LoginPoll::Idle | LoginPoll::Pending) {
                state.login_poll_result = Some(poll);
            }
        });
        LoginPoll::Pending
    }

    fn login_cancel(&mut self) -> BackendResult<()> {
        {
            let mut state = lock(&self.shared);
            state.login_started = false;
            state.login_poll_result = None;
            state.login_poll_in_flight = false;
        }
        let shared = Arc::clone(&self.shared);
        self.send_command(move |backend| {
            let _ = backend.login_cancel();
            let auth_events = backend.auth_events();
            let mut state = lock(&shared);
            state.auth_events = auth_events;
        });
        Ok(())
    }

    fn platform_info(&self) -> PlatformInfo {
        let mut platform = lock(&self.shared).platform.clone();
        let authed = lock(&self.shared).auth_status.authenticated;
        platform.capabilities.insert("spotify".into(), authed);
        platform
    }

    fn tick(&mut self, elapsed_ms: u64) -> TickOutcome {
        let (progress, duration, paused) = {
            let mut state = lock(&self.shared);
            if state.player.track.is_some() && !state.player.paused {
                let duration = state.player.duration_ms;
                let next = state.player.progress_ms.saturating_add(elapsed_ms);
                state.player.progress_ms = if duration > 0 {
                    next.min(duration)
                } else {
                    next
                };
                state.player_at = Instant::now();
            }
            (
                state.player.progress_ms,
                state.player.duration_ms,
                state.player.paused,
            )
        };
        let _ = paused;
        self.tick_accum_ms = self.tick_accum_ms.saturating_add(elapsed_ms);
        if self.tick_sent_at.elapsed() >= Duration::from_millis(250) {
            let elapsed = std::mem::take(&mut self.tick_accum_ms);
            self.tick_sent_at = Instant::now();
            let _ = self.tx.send(Message::Tick(elapsed));
        }
        TickOutcome {
            progress: Some((progress, duration)),
            player_changed: false,
            queue_changed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spline_core::spotify::http::{RateLimitGate, RateLimitPolicy};
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

    struct SlowBackend {
        delay: Duration,
        authed: bool,
        login_stage: u8,
        tick_delay: Duration,
        ticks: Option<Arc<AtomicUsize>>,
        rate_gate: Option<RateLimitGate>,
        extra_rate_gate: Option<RateLimitGate>,
        retry_failed_calls: Arc<AtomicUsize>,
        home_calls: Option<Arc<AtomicUsize>>,
        recover_home: Option<Arc<AtomicBool>>,
        search_log: Option<Arc<Mutex<Vec<String>>>>,
        play_error: Option<String>,
        offline_reason: Option<String>,
        backend_error: Arc<Mutex<Option<String>>>,
    }

    impl SlowBackend {
        fn new(delay: Duration, authed: bool) -> Self {
            Self {
                delay,
                authed,
                login_stage: 0,
                tick_delay: Duration::ZERO,
                ticks: None,
                rate_gate: None,
                extra_rate_gate: None,
                retry_failed_calls: Arc::new(AtomicUsize::new(0)),
                home_calls: None,
                recover_home: None,
                search_log: None,
                play_error: None,
                offline_reason: None,
                backend_error: Arc::new(Mutex::new(None)),
            }
        }

        fn with_play_error(mut self, error: &str) -> Self {
            self.play_error = Some(error.to_string());
            self
        }

        fn with_offline_reason(mut self, reason: &str) -> Self {
            self.offline_reason = Some(reason.to_string());
            self
        }

        fn with_backend_error(self, error: &str) -> (Self, Arc<Mutex<Option<String>>>) {
            *self
                .backend_error
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(error.to_string());
            let handle = Arc::clone(&self.backend_error);
            (self, handle)
        }

        fn with_search_log(mut self, log: Arc<Mutex<Vec<String>>>) -> Self {
            self.search_log = Some(log);
            self
        }

        fn with_slow_tick(mut self, tick_delay: Duration, ticks: Arc<AtomicUsize>) -> Self {
            self.tick_delay = tick_delay;
            self.ticks = Some(ticks);
            self
        }

        fn with_rate_limited_home(
            mut self,
            gate: RateLimitGate,
            calls: Arc<AtomicUsize>,
            recover: Arc<AtomicBool>,
        ) -> Self {
            self.rate_gate = Some(gate);
            self.home_calls = Some(calls);
            self.recover_home = Some(recover);
            self
        }

        fn with_extra_rate_gate(mut self, gate: RateLimitGate) -> Self {
            self.extra_rate_gate = Some(gate);
            self
        }

        fn with_retry_counter(mut self, counter: Arc<AtomicUsize>) -> Self {
            self.retry_failed_calls = counter;
            self
        }
    }

    impl Backend for SlowBackend {
        fn player_state(&self) -> PlaybackState {
            default_player()
        }

        fn play(&mut self) -> BackendResult<()> {
            thread::sleep(self.delay);
            Ok(())
        }

        fn pause(&mut self) -> BackendResult<()> {
            Ok(())
        }

        fn toggle_play(&mut self) -> BackendResult<()> {
            Ok(())
        }

        fn next(&mut self) -> BackendResult<()> {
            Ok(())
        }

        fn back(&mut self) -> BackendResult<()> {
            Ok(())
        }

        fn seek(&mut self, _ms: u64) -> BackendResult<()> {
            Ok(())
        }

        fn set_volume(&mut self, _volume: f64) -> BackendResult<()> {
            Ok(())
        }

        fn toggle_mute(&mut self) -> BackendResult<()> {
            Ok(())
        }

        fn set_shuffle(&mut self, _on: bool) -> BackendResult<()> {
            Ok(())
        }

        fn set_repeat(&mut self, _mode: &str) -> BackendResult<()> {
            Ok(())
        }

        fn set_liked(&mut self, _uri: &str, _liked: bool) -> BackendResult<()> {
            Ok(())
        }

        fn playback_error(&self) -> Option<String> {
            self.backend_error
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        }

        fn play_uri(&mut self, _uri: &str, _context: Option<&str>) -> BackendResult<()> {
            thread::sleep(self.delay);
            if let Some(err) = &self.play_error {
                return Err(err.clone());
            }
            Ok(())
        }

        fn progress_ms(&mut self) -> u64 {
            0
        }

        fn duration_ms(&self) -> u64 {
            0
        }

        fn is_liked(&self, _uri: &str) -> bool {
            false
        }

        fn queue_state(&self) -> QueueState {
            empty_queue_state()
        }

        fn queue_add(&mut self, _track: Track, _position: &str) -> BackendResult<()> {
            Ok(())
        }

        fn queue_remove(&mut self, _queue_id: &str) -> BackendResult<()> {
            Ok(())
        }

        fn queue_reorder(&mut self, _from: usize, _to: usize) -> BackendResult<bool> {
            Ok(true)
        }

        fn queue_undo_remove(&mut self, _item: UndoRemoveItem) -> BackendResult<bool> {
            Ok(true)
        }

        fn library_state(&self) -> LibraryData {
            crate::app::empty_library()
        }

        fn library_result(&self) -> BackendResult<LibraryData> {
            thread::sleep(self.delay);
            Ok(crate::app::empty_library())
        }

        fn save_track(&mut self, _track: Track) -> BackendResult<()> {
            Ok(())
        }

        fn remove_track(&mut self, _track: Track) -> BackendResult<()> {
            Ok(())
        }

        fn save_album(&mut self, _album: Album) -> BackendResult<()> {
            Ok(())
        }

        fn remove_album(&mut self, _album: Album) -> BackendResult<()> {
            Ok(())
        }

        fn follow_artist(&mut self, _artist: Artist) -> BackendResult<()> {
            Ok(())
        }

        fn unfollow_artist(&mut self, _artist: Artist) -> BackendResult<()> {
            Ok(())
        }

        fn is_saved(&self, _uri: &str) -> bool {
            false
        }

        fn playlist_get(&self, _id: &str) -> BackendResult<PlaylistDetails> {
            Err("unsupported".into())
        }

        fn playlist_create(
            &mut self,
            _name: &str,
            _description: Option<&str>,
        ) -> BackendResult<Playlist> {
            Err("unsupported".into())
        }

        fn playlist_update_details(
            &mut self,
            _id: &str,
            _patch: PlaylistPatch,
        ) -> BackendResult<()> {
            Ok(())
        }

        fn playlist_add_tracks(&mut self, _id: &str, _tracks: Vec<Track>) -> BackendResult<()> {
            Ok(())
        }

        fn playlist_remove_tracks(&mut self, _id: &str, _indices: Vec<usize>) -> BackendResult<()> {
            Ok(())
        }

        fn playlist_reorder(&mut self, _id: &str, _from: usize, _to: usize) -> BackendResult<()> {
            Ok(())
        }

        fn playlist_save(&mut self, _id: &str) -> BackendResult<()> {
            Ok(())
        }

        fn playlist_unsave(&mut self, _id: &str) -> BackendResult<()> {
            Ok(())
        }

        fn liked_details(&self) -> BackendResult<PlaylistDetails> {
            Err("unsupported".into())
        }

        fn local_tracks(&self) -> BackendResult<Vec<Track>> {
            Ok(vec![])
        }

        fn get_album(&self, _id: &str) -> BackendResult<AlbumDetails> {
            Err("unsupported".into())
        }

        fn get_artist(&self, _id: &str) -> BackendResult<ArtistDetails> {
            Err("unsupported".into())
        }

        fn get_track(&self, _id: &str) -> BackendResult<Option<Track>> {
            Ok(None)
        }

        fn home(&self) -> BackendResult<HomeData> {
            if let Some(gate) = &self.rate_gate {
                if let Some(calls) = &self.home_calls {
                    calls.fetch_add(1, Ordering::SeqCst);
                }
                gate.wait_or_rate_limited().map_err(|err| err.to_string())?;
                let recover = self
                    .recover_home
                    .as_ref()
                    .is_none_or(|flag| flag.load(Ordering::SeqCst));
                if !recover {
                    let wait = gate.arm(59);
                    return Err(format!("Spotify rate limit — retry in {wait}s"));
                }
                gate.record_success();
            }
            thread::sleep(self.delay);
            Ok(HomeData {
                mixes: vec![],
                shelves: vec![],
                source_choices: vec![],
                blend_title: None,
                blend_subtitle: None,
                hint_seen: None,
            })
        }

        fn retry_failed(&self) {
            if let Some(gate) = &self.rate_gate {
                let _ = gate.begin_manual_retry();
            }
            if let Some(gate) = &self.extra_rate_gate {
                let _ = gate.begin_manual_retry();
            }
            self.retry_failed_calls.fetch_add(1, Ordering::SeqCst);
        }

        fn rate_limit_gate(&self) -> Option<RateLimitGate> {
            self.rate_gate.clone()
        }

        fn rate_limit_remaining_secs(&self) -> u64 {
            let primary = self
                .rate_gate
                .as_ref()
                .map_or(0, RateLimitGate::retry_after_secs);
            let extra = self
                .extra_rate_gate
                .as_ref()
                .map_or(0, RateLimitGate::retry_after_secs);
            primary.max(extra)
        }

        fn rate_limit_hold(&self) -> bool {
            self.rate_gate.as_ref().is_some_and(RateLimitGate::is_hold)
                || self
                    .extra_rate_gate
                    .as_ref()
                    .is_some_and(RateLimitGate::is_hold)
        }

        fn start_blend(&mut self, _source_id: &str) -> BackendResult<BlendSourceResult> {
            Ok(BlendSourceResult {
                started: false,
                message: None,
            })
        }

        fn search(&self, _query: &str, _filter: &str) -> BackendResult<SearchResultSet> {
            Err("unsupported".into())
        }

        fn search_page(
            &self,
            query: &str,
            _filter: &str,
            _offset: u32,
            _limit: u32,
        ) -> BackendResult<SearchResultSet> {
            thread::sleep(self.delay);
            if let Some(log) = &self.search_log {
                log.lock().expect("search log").push(query.to_string());
            }
            Ok(SearchResultSet {
                items: vec![],
                partial_warning: None,
                source: Some(format!("slow:{query}")),
            })
        }

        fn search_history(&self) -> SearchHistory {
            SearchHistory {
                recent_queries: vec![],
                recent_items: vec![],
            }
        }

        fn add_search_history(&mut self, _query: &str, _item: Option<SearchItem>) {}

        fn clear_search_history(&mut self) {}

        fn lyrics(&self, _track: &Track, _provider: Option<&str>) -> BackendResult<Lyrics> {
            Err("unsupported".into())
        }

        fn lyrics_providers(&self) -> Vec<LyricsProviderOption> {
            vec![]
        }

        fn report_lyrics(&mut self, _payload: LyricsReport) -> BackendResult<()> {
            Ok(())
        }

        fn profile(&self) -> BackendResult<User> {
            thread::sleep(self.delay);
            Ok(User {
                id: "slowuser".into(),
                uri: "spotify:user:slowuser".into(),
                name: "Slow User".into(),
                avatar: String::new(),
                bio: None,
                followers: None,
                product: Some("premium".into()),
                top_artists: None,
                top_tracks: None,
            })
        }

        fn auth_status(&self) -> AuthStatus {
            AuthStatus {
                authenticated: self.authed,
                user_name: None,
                product: None,
                streaming: Some(false),
            }
        }

        fn login_start(&mut self) -> BackendResult<()> {
            thread::sleep(self.delay);
            self.login_stage = 1;
            Ok(())
        }

        fn login_poll(&mut self) -> LoginPoll {
            match self.login_stage {
                0 => LoginPoll::Idle,
                1 => {
                    self.login_stage = 2;
                    LoginPoll::Pending
                }
                _ => {
                    self.login_stage = 0;
                    self.authed = true;
                    LoginPoll::Succeeded
                }
            }
        }

        fn login_cancel(&mut self) -> BackendResult<()> {
            self.login_stage = 0;
            Ok(())
        }

        fn logout(&mut self) -> BackendResult<()> {
            self.authed = false;
            Ok(())
        }

        fn offline_state(&self) -> OfflineState {
            OfflineState {
                offline: false,
                reason: self.offline_reason.clone(),
                engine_connected: None,
                can_play_streaming: true,
                can_play_local: true,
            }
        }

        fn platform_info(&self) -> PlatformInfo {
            PlatformInfo {
                name: "Spline".into(),
                spotify_version: "0.0.0".into(),
                spicetify_version: "0.0.0".into(),
                capabilities: std::collections::BTreeMap::new(),
                native: true,
            }
        }

        fn tick(&mut self, _elapsed_ms: u64) -> TickOutcome {
            if let Some(ticks) = &self.ticks {
                ticks.fetch_add(1, Ordering::SeqCst);
            }
            if !self.tick_delay.is_zero() {
                thread::sleep(self.tick_delay);
            }
            TickOutcome::default()
        }
    }

    #[test]
    fn worker_never_blocks_ui_while_backend_sleeps() {
        let mut worker =
            WorkerBackend::spawn(Box::new(SlowBackend::new(Duration::from_millis(250), true)));

        let start = Instant::now();
        let library = worker.library_result();
        assert!(is_loading_error(&library.unwrap_err()));
        assert!(
            start.elapsed() < Duration::from_millis(80),
            "library_result blocked for {:?}",
            start.elapsed()
        );

        let start = Instant::now();
        let _ = worker.player_state();
        let _ = worker.tick(16);
        let played = worker.play();
        assert!(played.is_ok());
        assert!(
            start.elapsed() < Duration::from_millis(80),
            "UI calls blocked for {:?}",
            start.elapsed()
        );

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if worker.library_result().is_ok() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "library prefetch did not finish in time"
            );
            thread::sleep(Duration::from_millis(10));
        }

        let start = Instant::now();
        let home = worker.home();
        assert!(is_loading_error(&home.unwrap_err()));
        assert!(
            start.elapsed() < Duration::from_millis(80),
            "home blocked for {:?}",
            start.elapsed()
        );

        let start = Instant::now();
        let _ = worker.player_state();
        let _ = worker.tick(16);
        assert!(
            start.elapsed() < Duration::from_millis(80),
            "tick blocked while home fetch slept for {:?}",
            start.elapsed()
        );

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if worker.home().is_ok() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "home prefetch did not finish in time"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn worker_login_success_and_followup_loads_do_not_block() {
        let mut worker = WorkerBackend::spawn(Box::new(SlowBackend::new(
            Duration::from_millis(250),
            false,
        )));
        assert!(!worker.auth_status().authenticated);

        let start = Instant::now();
        worker.login_start().expect("login_start enqueues");
        assert!(
            start.elapsed() < Duration::from_millis(80),
            "login_start blocked for {:?}",
            start.elapsed()
        );

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let call = Instant::now();
            let poll = worker.login_poll();
            assert!(
                call.elapsed() < Duration::from_millis(80),
                "login_poll blocked for {:?}",
                call.elapsed()
            );
            if matches!(poll, LoginPoll::Succeeded) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "login did not succeed in time, last poll={poll:?}"
            );
            thread::sleep(Duration::from_millis(10));
        }
        assert!(worker.auth_status().authenticated);

        // The signed-in transition queues data loads; reads return at once
        // with a loading state while the slow backend responds.
        let start = Instant::now();
        let library = worker.library_result();
        let home = worker.home();
        let played = worker.play();
        assert!(
            start.elapsed() < Duration::from_millis(80),
            "post-login reads blocked for {:?}",
            start.elapsed()
        );
        assert!(is_loading_error(&library.unwrap_err()));
        assert!(is_loading_error(&home.unwrap_err()));
        assert!(played.is_ok());

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if worker.library_result().is_ok() && worker.home().is_ok() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "post-login prefetches did not finish in time"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_until(mut condition: impl FnMut() -> bool, message: &str) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !condition() {
            assert!(Instant::now() < deadline, "{message}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn pump_rate_until(
        worker: &mut WorkerBackend,
        condition: impl Fn(&WorkerBackend) -> bool,
        message: &str,
    ) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if condition(worker) {
                return;
            }
            worker.tick(16);
            assert!(Instant::now() < deadline, "{message}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn rate_limited_cache_is_sticky_and_manual_retry_recovers() {
        let clock = Arc::new(AtomicU64::new(0));
        let clock_gate = Arc::clone(&clock);
        let gate = RateLimitGate::with_clock(
            RateLimitPolicy::default(),
            Arc::new(move || clock_gate.load(Ordering::SeqCst)),
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let recover = Arc::new(AtomicBool::new(false));
        let backend = SlowBackend::new(Duration::from_millis(1), true).with_rate_limited_home(
            gate.clone(),
            Arc::clone(&calls),
            Arc::clone(&recover),
        );
        let mut worker = WorkerBackend::spawn(Box::new(backend));

        let _ = worker.home();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match worker.home() {
                Err(err) if is_loading_error(&err) => {}
                Err(err) => {
                    assert!(err.contains("retry in 64s"), "{err}");
                    break;
                }
                Ok(_) => panic!("first home fetch unexpectedly succeeded"),
            }
            assert!(Instant::now() < deadline, "rate limit error did not arrive");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(worker.rate_limit_hold());
        assert_eq!(worker.rate_limit_remaining_secs(), 64);
        assert_eq!(gate.retry_after_secs(), 64);

        clock.store(64_000, Ordering::SeqCst);
        pump_rate_until(
            &mut worker,
            |worker| worker.rate_limit_remaining_secs() == 0,
            "combined countdown did not reach zero",
        );
        for _ in 0..10 {
            let err = worker.home().unwrap_err();
            assert!(err.contains("Spotify rate limit"), "{err}");
            assert_eq!(worker.rate_limit_remaining_secs(), 0);
        }
        thread::sleep(Duration::from_millis(20));
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "cached rate-limit error must not refetch at countdown zero"
        );
        assert!(worker.rate_limit_hold());
        assert_eq!(gate.retry_after_secs(), 0);

        worker.retry_failed();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match worker.home() {
                Err(err) if is_loading_error(&err) => {}
                Err(err) => {
                    assert!(err.contains("Spotify rate limit"), "{err}");
                    break;
                }
                Ok(_) => panic!("probe unexpectedly succeeded while server is 429"),
            }
            assert!(Instant::now() < deadline, "manual probe did not finish");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2, "one manual probe");
        assert!(worker.rate_limit_hold());
        assert!(worker.rate_limit_remaining_secs() >= 128);

        worker.retry_failed();
        thread::sleep(Duration::from_millis(20));
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "early retry during countdown must not send a probe"
        );

        clock.store(400_000, Ordering::SeqCst);
        recover.store(true, Ordering::SeqCst);
        worker.retry_failed();
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if worker.home().is_ok() {
                break;
            }
            assert!(Instant::now() < deadline, "manual retry did not recover");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert!(!worker.rate_limit_hold());
        assert_eq!(worker.rate_limit_remaining_secs(), 0);
    }

    #[test]
    fn combined_rate_limit_gates_show_max_countdown_and_one_retry_resets_both() {
        let clock = Arc::new(AtomicU64::new(0));
        let clock_primary = Arc::clone(&clock);
        let clock_extra = Arc::clone(&clock);
        let primary = RateLimitGate::with_clock(
            RateLimitPolicy::default(),
            Arc::new(move || clock_primary.load(Ordering::SeqCst)),
        );
        let extra = RateLimitGate::with_clock(
            RateLimitPolicy::default(),
            Arc::new(move || clock_extra.load(Ordering::SeqCst)),
        );
        assert_eq!(extra.arm(95), 100, "extra gate holds 95s + 5s margin");
        let calls = Arc::new(AtomicUsize::new(0));
        let recover = Arc::new(AtomicBool::new(false));
        let retries = Arc::new(AtomicUsize::new(0));
        let backend = SlowBackend::new(Duration::from_millis(1), true)
            .with_rate_limited_home(primary.clone(), Arc::clone(&calls), Arc::clone(&recover))
            .with_extra_rate_gate(extra.clone())
            .with_retry_counter(Arc::clone(&retries));
        let mut worker = WorkerBackend::spawn(Box::new(backend));

        let _ = worker.home();
        wait_until(
            || {
                matches!(
                    worker.home(),
                    Err(err) if !is_loading_error(&err) && err.contains("retry in 64s")
                )
            },
            "primary gate error did not arrive",
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(worker.rate_limit_hold());
        assert_eq!(worker.rate_limit_remaining_secs(), 100);

        // Primary countdown ends at 64s, but the extra gate still holds 36s.
        clock.store(64_000, Ordering::SeqCst);
        pump_rate_until(
            &mut worker,
            |worker| worker.rate_limit_remaining_secs() == 36,
            "combined countdown did not show the extra gate",
        );
        assert!(worker.rate_limit_hold());
        assert!(!crate::app::rate_limit_auto_retry_due(
            worker.rate_limit_hold(),
            worker.rate_limit_remaining_secs(),
            false
        ));

        // Both gates reach zero: hold stays active and auto retry is due once.
        clock.store(100_000, Ordering::SeqCst);
        pump_rate_until(
            &mut worker,
            |worker| worker.rate_limit_remaining_secs() == 0,
            "combined countdown did not reach zero",
        );
        assert!(worker.rate_limit_hold());
        assert!(crate::app::rate_limit_auto_retry_due(
            worker.rate_limit_hold(),
            worker.rate_limit_remaining_secs(),
            false
        ));
        assert!(!crate::app::rate_limit_auto_retry_due(
            worker.rate_limit_hold(),
            worker.rate_limit_remaining_secs(),
            true
        ));

        // One retry goes through the backend and opens a probe on both gates.
        worker.retry_failed();
        wait_until(
            || retries.load(Ordering::SeqCst) == 1,
            "backend retry_failed was not called",
        );
        assert!(primary.wait_or_rate_limited().is_ok());
        assert!(extra.wait_or_rate_limited().is_ok());
        assert!(worker.rate_limit_hold());
    }

    #[test]
    fn worker_playback_and_offline_errors_never_show_rate_limit_text() {
        let mut worker = WorkerBackend::spawn(Box::new(
            SlowBackend::new(Duration::from_millis(20), false)
                .with_play_error("Spotify rate limit — retry in 59s")
                .with_offline_reason("Spotify rate limited: retry in 12s"),
        ));
        let initial = worker.offline_state();
        assert_eq!(
            initial.reason.as_deref(),
            Some(crate::app::PLAYBACK_RATE_LIMIT_FALLBACK)
        );
        worker.play_uri("spotify:track:t1", None).expect("queued");
        let deadline = Instant::now() + Duration::from_secs(2);
        let error = loop {
            if let Some(error) = worker.playback_error() {
                break error;
            }
            assert!(Instant::now() < deadline, "play error did not arrive");
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(error, crate::app::PLAYBACK_RATE_LIMIT_FALLBACK);
        assert!(!error.to_ascii_lowercase().contains("rate limit"));
        let offline_reason = worker.offline_state().reason.unwrap_or_default();
        assert_eq!(offline_reason, crate::app::PLAYBACK_RATE_LIMIT_FALLBACK);
        assert!(!offline_reason.to_ascii_lowercase().contains("rate limit"));
    }

    #[test]
    fn rate_limit_error_messages_are_detected() {
        assert!(is_rate_limit_error("Spotify rate limit — retry in 29s"));
        assert!(is_rate_limit_error(
            "spotify rate limited (429) after retries, retry after 12s"
        ));
        assert!(!is_rate_limit_error("network error"));
    }

    fn check_resolved<T>(name: &str, result: BackendResult<T>) -> bool {
        match result {
            Ok(_) => true,
            Err(err) if is_loading_error(&err) => false,
            Err(err) => panic!("{name} prefetch failed: {err}"),
        }
    }

    #[test]
    fn worker_coalesces_rapid_search_queries_to_latest() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let worker = WorkerBackend::spawn(Box::new(
            SlowBackend::new(Duration::from_millis(80), true).with_search_log(Arc::clone(&log)),
        ));

        // Start one search so the worker is busy, then queue many stale root
        // queries and the latest query while old work is still in flight.
        assert!(is_loading_error(
            &worker.search_page("first", "all", 0, 10).unwrap_err()
        ));
        thread::sleep(Duration::from_millis(20));
        let start = Instant::now();
        for i in 0..12 {
            let query = format!("stale-{i}");
            assert!(is_loading_error(
                &worker.search_page(&query, "all", 0, 10).unwrap_err()
            ));
        }
        assert!(is_loading_error(
            &worker.search_page("latest", "all", 0, 10).unwrap_err()
        ));

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match worker.search_page("latest", "all", 0, 10) {
                Ok(result) => {
                    assert_eq!(result.source.as_deref(), Some("slow:latest"));
                    break;
                }
                Err(err) if is_loading_error(&err) => {}
                Err(err) => panic!("latest search failed: {err}"),
            }
            assert!(
                Instant::now() < deadline,
                "latest search did not resolve in time"
            );
            thread::sleep(Duration::from_millis(5));
        }
        let elapsed = start.elapsed();
        assert!(
            elapsed < Duration::from_millis(600),
            "latest search was blocked by stale queue for {elapsed:?}"
        );

        let entries = log.lock().expect("search log").clone();
        assert!(
            !entries.iter().any(|query| query.starts_with("stale-")),
            "stale search jobs ran before the latest query: {entries:?}"
        );
        assert_eq!(
            entries
                .iter()
                .filter(|query| query.as_str() == "latest")
                .count(),
            1,
            "latest query must run exactly once despite repeated polls: {entries:?}"
        );

        // A fresh query is served from the cache without another backend call.
        let cached = worker
            .search_page("latest", "all", 0, 10)
            .expect("cached search result");
        assert_eq!(cached.source.as_deref(), Some("slow:latest"));
        assert_eq!(
            log.lock()
                .expect("search log")
                .iter()
                .filter(|query| query.as_str() == "latest")
                .count(),
            1
        );

        // A dropped stale query is not left stuck in the loading state.
        assert!(is_loading_error(
            &worker.search_page("stale-11", "all", 0, 10).unwrap_err()
        ));
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match worker.search_page("stale-11", "all", 0, 10) {
                Ok(result) => {
                    assert_eq!(result.source.as_deref(), Some("slow:stale-11"));
                    break;
                }
                Err(err) if is_loading_error(&err) => {}
                Err(err) => panic!("dropped search query stayed failed: {err}"),
            }
            assert!(
                Instant::now() < deadline,
                "dropped search query stayed loading forever"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn prefetches_resolve_under_continuous_tick_flood() {
        let ticks = Arc::new(AtomicUsize::new(0));
        let backend = SlowBackend::new(Duration::from_millis(150), true)
            .with_slow_tick(Duration::from_millis(1_100), Arc::clone(&ticks));
        let worker = WorkerBackend::spawn(Box::new(backend));

        let tx = worker.tx.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flood = Arc::clone(&stop);
        let flood = thread::spawn(move || {
            while !stop_flood.load(Ordering::Relaxed) {
                let _ = tx.send(Message::Tick(250));
                thread::sleep(Duration::from_millis(4));
            }
        });

        let start = Instant::now();
        assert!(is_loading_error(&worker.library_result().unwrap_err()));
        assert!(is_loading_error(&worker.home().unwrap_err()));
        assert!(is_loading_error(&worker.profile().unwrap_err()));
        assert!(is_loading_error(
            &worker.search_page("slow", "track", 0, 10).unwrap_err()
        ));

        let deadline = start + Duration::from_secs(5);
        loop {
            let library = check_resolved("library", worker.library_result());
            let home = check_resolved("home", worker.home());
            let profile = check_resolved("profile", worker.profile());
            let search = check_resolved("search", worker.search_page("slow", "track", 0, 10));
            if library && home && profile && search {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "prefetches stayed loading under tick flood; ticks={}",
                ticks.load(Ordering::Relaxed)
            );
            thread::sleep(Duration::from_millis(10));
        }

        // Ticks must still be processed after the prefetch queue drains.
        let tick_deadline = Instant::now() + Duration::from_secs(4);
        while ticks.load(Ordering::SeqCst) == 0 {
            assert!(
                Instant::now() < tick_deadline,
                "worker did not process any tick under prefetch load"
            );
            thread::sleep(Duration::from_millis(10));
        }

        stop.store(true, Ordering::Relaxed);
        flood.join().expect("tick flood thread");
    }

    #[test]
    fn worker_play_shows_loading_and_reports_real_error_once() {
        let mut worker = WorkerBackend::spawn(Box::new(
            SlowBackend::new(Duration::from_millis(180), false)
                .with_play_error("engine start failed: no audio output device"),
        ));
        assert!(!worker.player_state().loading);

        worker
            .play_uri("spotify:track:t1", None)
            .expect("queued command returns at once");
        assert!(
            worker.player_state().loading,
            "loading spinner must start immediately while the worker is busy"
        );
        // A tick sync must not clear the queued play spinner.
        let _ = worker.tick(16);
        assert!(worker.player_state().loading);

        let deadline = Instant::now() + Duration::from_secs(3);
        let error = loop {
            if let Some(error) = worker.playback_error() {
                break error;
            }
            assert!(
                Instant::now() < deadline,
                "worker play error did not arrive"
            );
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(error, "engine start failed: no audio output device");
        assert_eq!(
            worker.playback_error().as_deref(),
            Some("engine start failed: no audio output device")
        );
        assert_eq!(
            worker.offline_state().reason.as_deref(),
            Some("engine start failed: no audio output device")
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        while worker.player_state().loading {
            assert!(
                Instant::now() < deadline,
                "loading stayed stuck after the command failed"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn worker_successful_play_clears_loading_without_error() {
        let mut worker =
            WorkerBackend::spawn(Box::new(SlowBackend::new(Duration::from_millis(80), false)));
        worker.play_uri("spotify:track:t1", None).expect("queued");
        assert!(worker.player_state().loading);
        let deadline = Instant::now() + Duration::from_secs(2);
        while worker.player_state().loading {
            assert!(
                Instant::now() < deadline,
                "loading stayed stuck after successful play"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert!(worker.playback_error().is_none());
    }

    #[test]
    fn worker_ignores_stale_error_and_surfaces_new_engine_error() {
        let (backend, backend_error) = SlowBackend::new(Duration::from_millis(40), false)
            .with_backend_error("stale prewarm error");
        let mut worker = WorkerBackend::spawn(Box::new(backend));
        assert!(
            worker.playback_error().is_none(),
            "startup status error stays quiet before any play attempt"
        );
        worker.play_uri("spotify:track:t1", None).expect("queued");
        let deadline = Instant::now() + Duration::from_secs(2);
        while worker.player_state().loading {
            assert!(Instant::now() < deadline, "play did not finish");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            worker.playback_error().is_none(),
            "the old backend error must not resurface after a successful play"
        );
        *backend_error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some("engine disconnected: audio device lost".into());
        worker.pause().expect("queued pause");
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if worker.playback_error().as_deref() == Some("engine disconnected: audio device lost")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "new engine error did not reach the UI"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }
}
