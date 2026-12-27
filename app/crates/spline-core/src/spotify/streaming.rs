//! Integrated Spotify Connect player using librespot (forked 0.8.1 crates).
//! Audio streams through rodio/cpal. Playback also appears as a Connect device
//! that Spotify clients can control remotely.

use std::any::Any;
use std::collections::hash_map::DefaultHasher;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex, Once, OnceLock, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tracing::field::{Field, Visit};
use tracing::Level;
use tracing_subscriber::layer::{Context as TracingContext, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

use librespot_audio::AudioFile;
use librespot_connect::{ConnectConfig, LoadRequest, LoadRequestOptions, PlayingTrack, Spirc};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::config::{DeviceType, SessionConfig};
use librespot_core::Session;
use librespot_core::SpotifyUri;
use librespot_metadata::audio::{AudioFileFormat, AudioItem};
use librespot_metadata::{
    Album as MetadataAlbum, Artist as MetadataArtist, Episode as MetadataEpisode, Metadata as _,
    Playlist as MetadataPlaylist, Show as MetadataShow, Track as MetadataTrack,
};
use librespot_playback::audio_backend::{Sink, SinkError, SinkResult};
use librespot_playback::config::{Bitrate, PlayerConfig};
use librespot_playback::convert::Converter;
use librespot_playback::decoder::AudioPacket;
use librespot_playback::mixer::softmixer::SoftMixer;
use librespot_playback::mixer::{Mixer, MixerConfig};
use librespot_playback::player::{self, Player};
use rodio::buffer::SamplesBuffer;
use tokio::sync::mpsc as tokio_mpsc;
use tokio::sync::Semaphore;

use crate::audio_output::open_default_output;
use crate::dsp::{DspChain, DSP_SAMPLE_RATE};
use crate::models::{
    Album, AlbumDetails, Artist, ArtistDetails, ArtistRef, AudioSettings, Episode, EpisodeDetails,
    Playlist, PlaylistDetails, Show, ShowDetails, Track, TrackAlbum, TrackDisc, UserRef,
};
use crate::prefetch::{
    choose_prefetch_format, PrefetchFormat, PREFETCH_CONCURRENCY, PREFETCH_MAX_TRACKS,
};
use crate::spotify::auth::AuthManager;
use crate::spotify::config::SpotifyConfig;
use crate::spotify::error::{SpotifyError, SpotifyResult};
use crate::spotify::internal::{SessionTokenProvider, SessionTokens};

const NUM_CHANNELS: u16 = 2;
const SAMPLE_RATE: u32 = 44_100;
const SINK_BUFFER_CHUNKS: usize = 26;
/// Maximum time to wait for the engine session, Connect device, and activation.
const ENGINE_START_TIMEOUT_SECS: u64 = 20;

/// Audio cache size limit (5 GiB) for the librespot encrypted audio cache.
const AUDIO_CACHE_LIMIT_BYTES: u64 = 5 * 1024 * 1024 * 1024;

const LOG_CAPTURE_LIMIT: usize = 64;
const LOG_MESSAGE_LIMIT: usize = 500;
const GENERIC_UNAVAILABLE_MESSAGE: &str =
    "Spotify could not play this track. Check the connection and the audio output device.";

/// One captured librespot/log warning or error.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CapturedLog {
    level: &'static str,
    target: String,
    message: String,
}

impl CapturedLog {
    fn display(&self) -> String {
        if self.target.is_empty() || self.target == "log" {
            format!("{}: {}", self.level, self.message)
        } else {
            format!("{} {}: {}", self.level, self.target, self.message)
        }
    }
}

/// Shared buffer of the latest WARN and ERROR log lines from librespot.
#[derive(Debug, Default)]
struct LogSink {
    entries: Mutex<VecDeque<CapturedLog>>,
}

impl LogSink {
    fn push(&self, entry: CapturedLog) {
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        entries.push_back(entry);
        while entries.len() > LOG_CAPTURE_LIMIT {
            entries.pop_front();
        }
    }

    fn snapshot(&self) -> Vec<CapturedLog> {
        self.entries.lock().map_or_else(
            |err| err.into_inner().iter().cloned().collect(),
            |entries| entries.iter().cloned().collect(),
        )
    }

    fn latest(&self) -> Option<CapturedLog> {
        self.entries
            .lock()
            .ok()
            .and_then(|entries| entries.back().cloned())
    }

    fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }

    /// Pick the most useful error detail: a root ERROR before the player's
    /// generic skip line, then a WARN, and never the generic skip line alone.
    fn root_error(&self) -> Option<CapturedLog> {
        let entries = self.snapshot();
        let not_skip_wrapper = |entry: &&CapturedLog| {
            !entry
                .message
                .contains("Skipping to next track, unable to load track")
        };
        entries
            .iter()
            .rev()
            .find(|entry| entry.level == "ERROR" && not_skip_wrapper(entry))
            .or_else(|| entries.iter().rev().find(|entry| entry.level == "WARN"))
            .or_else(|| {
                entries
                    .iter()
                    .rev()
                    .find(|entry| entry.level == "ERROR" && !entry.message.trim().is_empty())
            })
            .cloned()
    }
}

/// Subscriber-side registry of active engine log sinks. A global subscriber is
/// installed once and fans WARN/ERROR events out to every live engine.
#[derive(Default)]
struct CaptureState {
    sinks: Mutex<Vec<Weak<LogSink>>>,
}

impl CaptureState {
    fn register(&self, sink: &Arc<LogSink>) {
        let Ok(mut sinks) = self.sinks.lock() else {
            return;
        };
        sinks.retain(|weak| weak.strong_count() > 0);
        sinks.push(Arc::downgrade(sink));
    }

    fn push(&self, entry: CapturedLog) {
        let Ok(mut sinks) = self.sinks.lock() else {
            return;
        };
        sinks.retain(|weak| {
            if let Some(sink) = weak.upgrade() {
                sink.push(entry.clone());
                true
            } else {
                false
            }
        });
    }
}

static CAPTURE_STATE: OnceLock<Arc<CaptureState>> = OnceLock::new();
static TRACING_INIT: Once = Once::new();

fn capture_state() -> Arc<CaptureState> {
    Arc::clone(CAPTURE_STATE.get_or_init(|| Arc::new(CaptureState::default())))
}

#[derive(Default)]
struct LogVisitor {
    message: String,
    target: String,
}

impl Visit for LogVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" => self.message = value.to_string(),
            "log.target" => self.target = value.to_string(),
            _ => {}
        }
    }
}

struct CaptureLayer {
    state: Arc<CaptureState>,
}

impl<S: tracing::Subscriber> Layer<S> for CaptureLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: TracingContext<'_, S>) {
        let level = match *event.metadata().level() {
            Level::ERROR => "ERROR",
            Level::WARN => "WARN",
            _ => return,
        };
        let metadata = event.metadata();
        let mut visitor = LogVisitor::default();
        event.record(&mut visitor);
        let target = if metadata.target() == "log" && !visitor.target.is_empty() {
            visitor.target
        } else {
            metadata.target().to_string()
        };
        if !target.starts_with("librespot") {
            return;
        }
        self.state.push(CapturedLog {
            level,
            target,
            message: sanitize_log_message(&visitor.message),
        });
    }
}

fn sanitize_log_message(message: &str) -> String {
    let single_line: String = message
        .chars()
        .map(|ch| match ch {
            '\n' | '\r' | '\t' => ' ',
            other => other,
        })
        .collect();
    let trimmed = single_line.trim();
    if trimmed.chars().count() > LOG_MESSAGE_LIMIT {
        let mut cut: String = trimmed.chars().take(LOG_MESSAGE_LIMIT).collect();
        cut.push_str("...");
        cut
    } else {
        trimmed.to_string()
    }
}

/// Install the process-wide tracing subscriber once. `SPLINE_LOG` selects the
/// level (`info` by default, `debug` for librespot connection/load details).
/// The subscriber also bridges `log` records, which the librespot fork crates use.
fn init_engine_tracing() {
    TRACING_INIT.call_once(|| {
        let filter = std::env::var("SPLINE_LOG")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "info".to_string());
        let env_filter = match tracing_subscriber::EnvFilter::try_new(&filter) {
            Ok(env_filter) => env_filter,
            Err(err) => {
                eprintln!("spline: logging: invalid SPLINE_LOG={filter:?}: {err}; using info");
                tracing_subscriber::EnvFilter::new("info")
            }
        };
        let subscriber = tracing_subscriber::registry()
            .with(env_filter)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(std::io::stderr)
                    .with_ansi(false),
            )
            .with(CaptureLayer {
                state: capture_state(),
            });
        if let Err(err) = subscriber.try_init() {
            eprintln!("spline: logging: could not install tracing subscriber: {err}");
        }
    });
}

fn register_log_sink() -> Arc<LogSink> {
    let sink = Arc::new(LogSink::default());
    capture_state().register(&sink);
    init_engine_tracing();
    sink
}

fn unavailable_message(detail: Option<&str>) -> String {
    match detail.map(str::trim).filter(|value| !value.is_empty()) {
        Some(detail) => format!("Spotify could not play this track: {detail}"),
        None => GENERIC_UNAVAILABLE_MESSAGE.to_string(),
    }
}

fn mark_player_unavailable(
    status: &mut EngineStatus,
    uri: String,
    shared: &EngineShared,
) -> String {
    let detail = shared.root_log_detail();
    let latest_log = shared.latest_log();
    let message = unavailable_message(detail.as_deref());
    eprintln!(
        "spline: playback: player event unavailable uri={uri} detail={detail:?} log={latest_log:?} message={message}"
    );
    status.paused = true;
    status.last_log = latest_log;
    status.error = Some(message.clone());
    status.last_event = Some("unavailable".into());
    message
}

/// Sink wrapper that applies the real PCM DSP chain before the audio backend.
struct DspSink {
    inner: Box<dyn Sink>,
    chain: Arc<Mutex<DspChain>>,
}

impl Sink for DspSink {
    fn start(&mut self) -> SinkResult<()> {
        self.inner.start()
    }

    fn stop(&mut self) -> SinkResult<()> {
        self.inner.stop()
    }

    fn write(&mut self, mut packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        if let AudioPacket::Samples(samples) = &mut packet {
            if let Ok(mut chain) = self.chain.lock() {
                chain.process(samples);
            }
        }
        self.inner.write(packet, converter)
    }
}

/// Sink that reports an audio output error instead of panicking.
struct FailingSink {
    message: String,
}

impl Sink for FailingSink {
    fn start(&mut self) -> SinkResult<()> {
        Err(SinkError::ConnectionRefused(self.message.clone()))
    }

    fn stop(&mut self) -> SinkResult<()> {
        Ok(())
    }

    fn write(&mut self, _packet: AudioPacket, _converter: &mut Converter) -> SinkResult<()> {
        Err(SinkError::OnWrite(self.message.clone()))
    }
}

/// Rodio/cpal sink opened once with the device's default config.
///
/// The librespot fork backend scans `supported_output_configs`, asks for a
/// custom 44.1 kHz stereo stream, and panics in `create_sink().unwrap()`. On
/// `macOS`, cpal 0.16's `CoreAudio` supported-config scan can segfault. This sink
/// uses [`crate::audio_output::open_default_output`] instead and keeps the
/// output stream alive for the player lifetime.
struct SplineSink {
    sink: rodio::Sink,
    _stream: rodio::OutputStream,
}

impl SplineSink {
    fn open() -> Result<Self, String> {
        let stream = open_default_output()?;
        let sink = rodio::Sink::connect_new(stream.mixer());
        Ok(Self {
            sink,
            _stream: stream,
        })
    }
}

impl Sink for SplineSink {
    fn start(&mut self) -> SinkResult<()> {
        self.sink.play();
        Ok(())
    }

    fn stop(&mut self) -> SinkResult<()> {
        self.sink.sleep_until_end();
        self.sink.pause();
        Ok(())
    }

    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        let samples = packet
            .samples()
            .map_err(|err| SinkError::OnWrite(format!("audio samples: {err}")))?;
        let samples_f32: &[f32] = &converter.f64_to_f32(samples);
        let source = SamplesBuffer::new(NUM_CHANNELS, SAMPLE_RATE, samples_f32);
        self.sink.append(source);
        while self.sink.len() > SINK_BUFFER_CHUNKS {
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}

/// Turn a sink open attempt into a live DSP sink or a failing sink.
///
/// Reports the result to the engine start waiter and records the error in the
/// shared status. A panic inside the audio backend becomes a clear error
/// instead of unwinding the player thread.
fn finish_sink_open(
    opened: Result<Result<Box<dyn Sink>, String>, Box<dyn Any + Send>>,
    chain: Arc<Mutex<DspChain>>,
    shared: &Arc<EngineShared>,
    ready: &mut Option<std_mpsc::Sender<Result<(), String>>>,
) -> Box<dyn Sink> {
    match opened {
        Ok(Ok(sink)) => {
            if let Some(tx) = ready.take() {
                let _ = tx.send(Ok(()));
            }
            Box::new(DspSink { inner: sink, chain })
        }
        Ok(Err(err)) => {
            let message = format!(
                "Could not open the audio output device: {err}. Connect an output device and try again."
            );
            eprintln!("spline: playback: {message}");
            if let Ok(mut status) = shared.status.lock() {
                status.error = Some(message.clone());
                status.last_event = Some("unavailable".into());
            }
            if let Some(tx) = ready.take() {
                let _ = tx.send(Err(message.clone()));
            }
            Box::new(FailingSink { message })
        }
        Err(payload) => {
            let message = format!(
                "The audio backend stopped while opening the output device: {}",
                panic_message(payload.as_ref())
            );
            eprintln!("spline: playback: {message}");
            if let Ok(mut status) = shared.status.lock() {
                status.error = Some(message.clone());
                status.last_event = Some("unavailable".into());
            }
            if let Some(tx) = ready.take() {
                let _ = tx.send(Err(message.clone()));
            }
            Box::new(FailingSink { message })
        }
    }
}

/// A track URI with its Connect provider name.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EngineQueueTrack {
    pub uri: String,
    pub provider: String,
}

/// Queue snapshot emitted by librespot's Connect state.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EngineQueueSnapshot {
    pub context_uri: String,
    pub current: Option<EngineQueueTrack>,
    pub next: Vec<EngineQueueTrack>,
    pub prev: Vec<EngineQueueTrack>,
    /// Revision hash computed with the same algorithm as librespot Spirc.
    pub queue_revision: String,
}

/// One entry sent in a Connect `set_queue` command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineQueuePushEntry {
    pub uri: String,
    pub provider: String,
    pub uid: String,
}

/// Snapshot updated from librespot player events.
#[derive(Clone, Debug, Default)]
pub struct EngineStatus {
    pub connected: bool,
    pub error: Option<String>,
    pub track_uri: Option<String>,
    pub duration_ms: u64,
    pub paused: bool,
    pub position_ms: u64,
    pub volume: Option<u16>,
    pub last_event: Option<String>,
    pub seq: u64,
    /// Last queue snapshot from Connect state.
    pub queue_snapshot: Option<EngineQueueSnapshot>,
    /// Increments when Connect emits a queue snapshot.
    pub queue_seq: u64,
    /// Error of the last best-effort Connect `set_queue` push.
    pub last_queue_push_error: Option<String>,
    /// Error of the last engine command.
    pub last_command_error: Option<String>,
    /// Last captured librespot WARN/ERROR line, for diagnostics and UI details.
    pub last_log: Option<String>,
}

/// Shared state between the worker thread and the backend.
#[derive(Debug)]
pub struct EngineShared {
    pub device_id: String,
    pub status: Mutex<EngineStatus>,
    log_sink: Arc<LogSink>,
}

impl Default for EngineShared {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            status: Mutex::new(EngineStatus::default()),
            log_sink: Arc::new(LogSink::default()),
        }
    }
}

impl EngineShared {
    fn new(device_id: String) -> Self {
        Self {
            device_id,
            status: Mutex::new(EngineStatus::default()),
            log_sink: register_log_sink(),
        }
    }

    fn root_log_detail(&self) -> Option<String> {
        self.log_sink.root_error().map(|entry| entry.display())
    }

    fn latest_log(&self) -> Option<String> {
        self.log_sink.latest().map(|entry| entry.display())
    }

    fn snapshot_status(&self) -> EngineStatus {
        let mut status = self.status.lock().map_or_default(|status| status.clone());
        if let Some(log) = self.latest_log() {
            status.last_log = Some(log);
        }
        status
    }
}

struct BridgeSession {
    handle: tokio::runtime::Handle,
    session: Session,
}

/// Token refresh runs when cached tokens enter this window before expiry.
const SESSION_REFRESH_AHEAD_MS: u64 = 5 * 60 * 1000;
/// Cap concurrent librespot metadata fallback fetches.
const SESSION_METADATA_CONCURRENCY: usize = 8;
/// Cap the first-party token fetch during engine start and background refresh.
const SESSION_TOKEN_FETCH_TIMEOUT_SECS: u64 = 6;
/// Cap a blocking session metadata fallback on a worker path.
const SESSION_FALLBACK_TIMEOUT_SECS: u64 = 3;

/// Synchronous token bridge from the live librespot session to `InternalClient`.
#[derive(Default)]
pub struct EngineTokenBridge {
    inner: Arc<Mutex<Option<BridgeSession>>>,
    cached: Arc<Mutex<Option<SessionTokens>>>,
    refreshing: Arc<AtomicBool>,
    /// Session identity. Install and clear increment it so old background
    /// tasks cannot write their tokens into a newer session cache.
    generation: Arc<AtomicU64>,
}

fn lock_cached_slot(
    cached: &Arc<Mutex<Option<SessionTokens>>>,
) -> std::sync::MutexGuard<'_, Option<SessionTokens>> {
    cached
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn try_start_refresh_for_generation(
    cached: &Arc<Mutex<Option<SessionTokens>>>,
    generation: &Arc<AtomicU64>,
    refreshing: &Arc<AtomicBool>,
    expected_generation: u64,
) -> bool {
    let _slot = lock_cached_slot(cached);
    if generation.load(Ordering::SeqCst) != expected_generation {
        return false;
    }
    !refreshing.swap(true, Ordering::SeqCst)
}

fn commit_refresh_for_generation(
    cached: &Arc<Mutex<Option<SessionTokens>>>,
    generation: &Arc<AtomicU64>,
    refreshing: &Arc<AtomicBool>,
    expected_generation: u64,
    tokens: Option<SessionTokens>,
) -> bool {
    let mut slot = lock_cached_slot(cached);
    if generation.load(Ordering::SeqCst) != expected_generation {
        return false;
    }
    if let Some(tokens) = tokens {
        *slot = Some(tokens);
    }
    refreshing.store(false, Ordering::SeqCst);
    true
}

struct BridgeClearGuard(Option<Arc<EngineTokenBridge>>);

impl Drop for BridgeClearGuard {
    fn drop(&mut self) {
        if let Some(bridge) = &self.0 {
            bridge.clear();
        }
    }
}

impl EngineTokenBridge {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn install(
        &self,
        handle: tokio::runtime::Handle,
        session: Session,
        tokens: Option<SessionTokens>,
    ) {
        // Lock order is always cached -> inner. Generation changes under the
        // cached lock so background commits cannot race with install/clear.
        let mut cached = lock_cached_slot(&self.cached);
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *inner = Some(BridgeSession { handle, session });
        *cached = tokens;
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.refreshing.store(false, Ordering::SeqCst);
    }

    fn clear(&self) {
        let mut cached = lock_cached_slot(&self.cached);
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *inner = None;
        *cached = None;
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.refreshing.store(false, Ordering::SeqCst);
    }

    fn spawn_refresh(&self) {
        let Some((generation, handle, session)) = self.lock_session() else {
            return;
        };
        if !try_start_refresh_for_generation(
            &self.cached,
            &self.generation,
            &self.refreshing,
            generation,
        ) {
            return;
        }
        let cached = Arc::clone(&self.cached);
        let generation_counter = Arc::clone(&self.generation);
        let refreshing = Arc::clone(&self.refreshing);
        handle.spawn(async move {
            let tokens = fetch_session_tokens_bounded(
                &session,
                Duration::from_secs(SESSION_TOKEN_FETCH_TIMEOUT_SECS),
            )
            .await;
            let _ = commit_refresh_for_generation(
                &cached,
                &generation_counter,
                &refreshing,
                generation,
                tokens,
            );
        });
    }

    fn spawn_maintenance(&self) {
        let Some((generation, handle, session)) = self.lock_session() else {
            return;
        };
        let cached = Arc::clone(&self.cached);
        let generation_counter = Arc::clone(&self.generation);
        let refreshing = Arc::clone(&self.refreshing);
        handle.spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(30)).await;
                if generation_counter.load(Ordering::SeqCst) != generation {
                    break;
                }
                let now = crate::spotify::internal::unix_now_ms();
                let needs_refresh = {
                    let slot = lock_cached_slot(&cached);
                    slot.as_ref()
                        .is_none_or(|tokens| tokens.expires_at_ms <= now + SESSION_REFRESH_AHEAD_MS)
                };
                if !needs_refresh {
                    continue;
                }
                if !try_start_refresh_for_generation(
                    &cached,
                    &generation_counter,
                    &refreshing,
                    generation,
                ) {
                    if generation_counter.load(Ordering::SeqCst) != generation {
                        break;
                    }
                    continue;
                }
                let tokens = fetch_session_tokens_bounded(
                    &session,
                    Duration::from_secs(SESSION_TOKEN_FETCH_TIMEOUT_SECS),
                )
                .await;
                if !commit_refresh_for_generation(
                    &cached,
                    &generation_counter,
                    &refreshing,
                    generation,
                    tokens,
                ) {
                    break;
                }
            }
        });
    }

    fn lock_session(&self) -> Option<(u64, tokio::runtime::Handle, Session)> {
        let _cached = lock_cached_slot(&self.cached);
        let generation = self.generation.load(Ordering::SeqCst);
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner
            .as_ref()
            .map(|bridge| (generation, bridge.handle.clone(), bridge.session.clone()))
    }

    fn lock_inner(&self) -> Option<(tokio::runtime::Handle, Session)> {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .as_ref()
            .map(|bridge| (bridge.handle.clone(), bridge.session.clone()))
    }

    fn lock_cached(&self) -> Option<SessionTokens> {
        self.cached
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn run_session<T, F, Fut>(&self, make: F) -> Option<T>
    where
        T: Send + 'static,
        F: FnOnce(Session) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = Option<T>> + Send + 'static,
    {
        let (handle, session) = self.lock_inner()?;
        let run = move || {
            handle.block_on(async move {
                tokio::time::timeout(
                    Duration::from_secs(SESSION_FALLBACK_TIMEOUT_SECS),
                    make(session),
                )
                .await
                .unwrap_or_default()
            })
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            std::thread::spawn(run).join().ok().flatten()
        } else {
            run()
        }
    }
}

impl SessionTokenProvider for EngineTokenBridge {
    fn is_available(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }

    fn cached(&self) -> Option<SessionTokens> {
        let Some(tokens) = self.lock_cached() else {
            if self.lock_inner().is_some() {
                self.spawn_refresh();
            }
            return None;
        };
        let now = crate::spotify::internal::unix_now_ms();
        if tokens.expires_at_ms <= now + SESSION_REFRESH_AHEAD_MS {
            self.spawn_refresh();
        }
        (tokens.expires_at_ms > now).then_some(tokens)
    }

    fn refresh(&self) -> Option<SessionTokens> {
        // Never block the caller on token refresh. A background task updates
        // the cache; this call returns the current cached token when valid.
        self.spawn_refresh();
        let tokens = self.lock_cached()?;
        let now = crate::spotify::internal::unix_now_ms();
        (tokens.expires_at_ms > now).then_some(tokens)
    }

    fn invalidate(&self) {
        if let Ok(mut cached) = self.cached.lock() {
            *cached = None;
        }
    }

    fn username(&self) -> Option<String> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner
            .as_ref()
            .map(|bridge| bridge.session.username())
            .filter(|name| !name.is_empty())
    }

    fn session_track(&self, id: &str) -> Option<Track> {
        let uri = format!("spotify:track:{id}");
        self.run_session(move |session| async move {
            let parsed = SpotifyUri::from_uri(&uri).ok()?;
            let track = MetadataTrack::get(&session, &parsed).await.ok()?;
            Some(track_model_from_meta(&track))
        })
    }

    fn session_album_details(&self, id: &str) -> Option<AlbumDetails> {
        let uri = format!("spotify:album:{id}");
        self.run_session(move |session| async move {
            let parsed = SpotifyUri::from_uri(&uri).ok()?;
            let album = MetadataAlbum::get(&session, &parsed).await.ok()?;
            let album_model = album_model_from_meta(&album);
            let mut track_uris = Vec::new();
            let mut disc_numbers = Vec::new();
            for disc in album.discs.iter() {
                for track_uri in disc.tracks.iter() {
                    if track_uris.len() >= 200 {
                        break;
                    }
                    track_uris.push(track_uri.clone());
                    disc_numbers.push(u32::try_from(disc.number).unwrap_or(1));
                }
            }
            let fetched = fetch_tracks_bounded(&session, track_uris, 200).await;
            let mut track_list = Vec::new();
            let mut kept_discs = Vec::new();
            for (mapped_opt, disc_number) in fetched.into_iter().zip(disc_numbers) {
                let Some(mut mapped) = mapped_opt else {
                    continue;
                };
                if mapped.album.uri.is_empty() {
                    mapped.album = TrackAlbum {
                        id: album_model.id.clone(),
                        uri: album_model.uri.clone(),
                        name: album_model.name.clone(),
                        cover: album_model.cover.clone(),
                    };
                    mapped.cover = album_model.cover.clone();
                }
                kept_discs.push(disc_number);
                track_list.push(mapped);
            }
            let disc_numbers = kept_discs;
            let mut result = AlbumDetails {
                album: album_model,
                track_list,
                discs: None,
            };
            let mut unique: Vec<u32> = disc_numbers.clone();
            unique.sort_unstable();
            unique.dedup();
            if unique.len() > 1 {
                result.discs = Some(
                    unique
                        .iter()
                        .map(|disc| TrackDisc {
                            title: format!("Disc {disc}"),
                            tracks: result
                                .track_list
                                .iter()
                                .zip(disc_numbers.iter())
                                .filter(|(_, n)| *n == disc)
                                .map(|(track, _)| track.clone())
                                .collect(),
                        })
                        .collect(),
                );
            }
            Some(result)
        })
    }

    fn session_artist_details(&self, id: &str) -> Option<ArtistDetails> {
        let uri = format!("spotify:artist:{id}");
        self.run_session(move |session| async move {
            let parsed = SpotifyUri::from_uri(&uri).ok()?;
            let artist = MetadataArtist::get(&session, &parsed).await.ok()?;
            let mut artist_model = artist_model_from_meta(&artist);
            artist_model.bio = artist
                .biographies
                .first()
                .map(|bio| bio.text.clone())
                .filter(|text| !text.is_empty());
            let artist_ref = ArtistRef {
                id: artist_model.id.clone(),
                uri: artist_model.uri.clone(),
                name: artist_model.name.clone(),
                avatar: (!artist_model.avatar.is_empty()).then(|| artist_model.avatar.clone()),
            };
            let country = session.country().clone();
            let top_uris: Vec<SpotifyUri> = artist
                .top_tracks
                .for_country(&country)
                .iter()
                .take(10)
                .cloned()
                .collect();
            let popular_tracks: Vec<Track> = fetch_tracks_bounded(&session, top_uris, 10)
                .await
                .into_iter()
                .flatten()
                .collect();
            let mut albums = Vec::new();
            let mut singles = Vec::new();
            let current_albums: Vec<SpotifyUri> =
                artist.albums.current_releases().take(12).cloned().collect();
            for mut mapped in fetch_albums_bounded(&session, current_albums, 12)
                .await
                .into_iter()
                .flatten()
            {
                if mapped.artists.is_empty() {
                    mapped.artists = vec![artist_ref.clone()];
                }
                albums.push(mapped);
            }
            let current_singles: Vec<SpotifyUri> = artist
                .singles
                .current_releases()
                .take(12)
                .cloned()
                .collect();
            for mut mapped in fetch_albums_bounded(&session, current_singles, 12)
                .await
                .into_iter()
                .flatten()
            {
                if mapped.artists.is_empty() {
                    mapped.artists = vec![artist_ref.clone()];
                }
                singles.push(mapped);
            }
            albums.sort_by(|a, b| b.release_date.cmp(&a.release_date));
            singles.sort_by(|a, b| b.release_date.cmp(&a.release_date));
            let mut releases: Vec<Album> = albums.iter().chain(singles.iter()).cloned().collect();
            releases.sort_by(|a, b| b.release_date.cmp(&a.release_date));
            let latest_release = releases.first().cloned();
            Some(ArtistDetails {
                artist: artist_model,
                popular_tracks,
                albums,
                singles,
                latest_release,
            })
        })
    }

    fn session_show_details(&self, id: &str) -> Option<ShowDetails> {
        let uri = format!("spotify:show:{id}");
        self.run_session(move |session| async move {
            let parsed = SpotifyUri::from_uri(&uri).ok()?;
            let show = MetadataShow::get(&session, &parsed).await.ok()?;
            let show_model = show_model_from_meta(&show);
            let episode_uris: Vec<SpotifyUri> = show.episodes.iter().take(50).cloned().collect();
            let episodes: Vec<Episode> =
                fetch_episodes_bounded(&session, episode_uris, 50, &show_model)
                    .await
                    .into_iter()
                    .flatten()
                    .collect();
            let total = u32::try_from(show.episodes.len()).unwrap_or(u32::MAX);
            let limit = 50;
            let next_offset = (episodes.len() as u32 >= limit && total > limit).then_some(limit);
            Some(ShowDetails {
                show: Show {
                    total_episodes: total,
                    ..show_model
                },
                episodes,
                total_episodes: total,
                offset: 0,
                limit,
                next_offset,
                saved: None,
            })
        })
    }

    fn session_episode(&self, id: &str) -> Option<EpisodeDetails> {
        let uri = format!("spotify:episode:{id}");
        self.run_session(move |session| async move {
            let parsed = SpotifyUri::from_uri(&uri).ok()?;
            let episode = MetadataEpisode::get(&session, &parsed).await.ok()?;
            let episode_model = episode_model_from_meta(
                &episode,
                &Show {
                    id: String::new(),
                    uri: String::new(),
                    name: episode.show_name.clone(),
                    publisher: String::new(),
                    cover: String::new(),
                    description: None,
                    explicit: false,
                    total_episodes: 0,
                    languages: Vec::new(),
                    is_saved: None,
                },
                None,
            );
            Some(EpisodeDetails {
                episode: episode_model,
                show: None,
            })
        })
    }

    fn session_playlist_details(&self, id: &str, me_id: &str) -> Option<PlaylistDetails> {
        let uri = format!("spotify:playlist:{id}");
        let fallback_id = id.to_string();
        let me_id = me_id.to_string();
        self.run_session(move |session| async move {
            let parsed = SpotifyUri::from_uri(&uri).ok()?;
            let playlist = MetadataPlaylist::get(&session, &parsed).await.ok()?;
            let playlist_uri = playlist.id.to_uri();
            let playlist_id = playlist_uri
                .rsplit(':')
                .next()
                .map_or_else(|| fallback_id.clone(), str::to_string);
            let owner_id = playlist
                .id
                .to_uri()
                .split('@')
                .nth(1)
                .unwrap_or(me_id.as_str())
                .to_string();
            let cover = if playlist.attributes.picture.is_empty() {
                String::new()
            } else {
                format!(
                    "https://i.scdn.co/image/{}",
                    hex_bytes(&playlist.attributes.picture)
                )
            };
            let track_uris: Vec<SpotifyUri> = playlist
                .contents
                .items
                .iter()
                .take(200)
                .map(|item| item.id.clone())
                .collect();
            let track_list: Vec<Track> = fetch_tracks_bounded(&session, track_uris, 200)
                .await
                .into_iter()
                .flatten()
                .collect();
            let playlist_model = Playlist {
                id: playlist_id,
                uri: playlist_uri,
                name: playlist.attributes.name.clone(),
                description: (!playlist.attributes.description.is_empty())
                    .then(|| playlist.attributes.description.clone()),
                owner: UserRef {
                    id: owner_id.clone(),
                    uri: format!("spotify:user:{owner_id}"),
                    name: owner_id,
                    avatar: String::new(),
                },
                cover,
                track_count: u32::try_from(playlist.contents.items.len()).unwrap_or(u32::MAX),
                duration_ms: Some(track_list.iter().map(|t| t.duration_ms).sum()),
                is_owned: true,
                is_public: None,
                is_external: None,
                is_liked: None,
                is_local_files: None,
            };
            Some(PlaylistDetails {
                playlist: playlist_model,
                track_list,
                editable: true,
            })
        })
    }
}

async fn fetch_tracks_bounded(
    session: &Session,
    uris: Vec<SpotifyUri>,
    cap: usize,
) -> Vec<Option<Track>> {
    let uris: Vec<SpotifyUri> = uris.into_iter().take(cap).collect();
    let mut out = vec![None; uris.len()];
    for (chunk_index, chunk) in uris.chunks(SESSION_METADATA_CONCURRENCY).enumerate() {
        let mut set = tokio::task::JoinSet::new();
        for (offset, uri) in chunk.iter().cloned().enumerate() {
            let index = chunk_index * SESSION_METADATA_CONCURRENCY + offset;
            let session = session.clone();
            set.spawn(async move {
                let track = MetadataTrack::get(&session, &uri)
                    .await
                    .ok()
                    .map(|track| track_model_from_meta(&track));
                (index, track)
            });
        }
        while let Some(joined) = set.join_next().await {
            if let Ok((index, track)) = joined {
                if let Some(slot) = out.get_mut(index) {
                    *slot = track;
                }
            }
        }
    }
    out
}

async fn fetch_albums_bounded(
    session: &Session,
    uris: Vec<SpotifyUri>,
    cap: usize,
) -> Vec<Option<Album>> {
    let uris: Vec<SpotifyUri> = uris.into_iter().take(cap).collect();
    let mut out = vec![None; uris.len()];
    for (chunk_index, chunk) in uris.chunks(SESSION_METADATA_CONCURRENCY).enumerate() {
        let mut set = tokio::task::JoinSet::new();
        for (offset, uri) in chunk.iter().cloned().enumerate() {
            let index = chunk_index * SESSION_METADATA_CONCURRENCY + offset;
            let session = session.clone();
            set.spawn(async move {
                let album = MetadataAlbum::get(&session, &uri)
                    .await
                    .ok()
                    .map(|album| album_model_from_meta(&album));
                (index, album)
            });
        }
        while let Some(joined) = set.join_next().await {
            if let Ok((index, album)) = joined {
                if let Some(slot) = out.get_mut(index) {
                    *slot = album;
                }
            }
        }
    }
    out
}

async fn fetch_episodes_bounded(
    session: &Session,
    uris: Vec<SpotifyUri>,
    cap: usize,
    show: &Show,
) -> Vec<Option<Episode>> {
    let uris: Vec<SpotifyUri> = uris.into_iter().take(cap).collect();
    let mut out = vec![None; uris.len()];
    for (chunk_index, chunk) in uris.chunks(SESSION_METADATA_CONCURRENCY).enumerate() {
        let mut set = tokio::task::JoinSet::new();
        for (offset, uri) in chunk.iter().cloned().enumerate() {
            let index = chunk_index * SESSION_METADATA_CONCURRENCY + offset;
            let session = session.clone();
            let show = show.clone();
            set.spawn(async move {
                let episode = MetadataEpisode::get(&session, &uri)
                    .await
                    .ok()
                    .map(|episode| episode_model_from_meta(&episode, &show, None));
                (index, episode)
            });
        }
        while let Some(joined) = set.join_next().await {
            if let Ok((index, episode)) = joined {
                if let Some(slot) = out.get_mut(index) {
                    *slot = episode;
                }
            }
        }
    }
    out
}

fn hex_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn image_url_from_librespot(sources: &[librespot_metadata::image::Image]) -> String {
    let best = sources
        .iter()
        .max_by_key(|image| (image.width, image.height))
        .or_else(|| sources.first());
    best.map_or_else(String::new, |image| {
        format!("https://i.scdn.co/image/{}", image.id.to_base16())
    })
}

fn artist_uri_id(uri: &SpotifyUri) -> String {
    uri.to_uri()
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn track_model_from_meta(track: &MetadataTrack) -> Track {
    let uri = track.id.to_uri();
    let id = uri.rsplit(':').next().unwrap_or_default().to_string();
    let album = track_album_from_meta(&track.album);
    Track {
        id,
        uri,
        name: track.name.clone(),
        artists: track
            .artists
            .iter()
            .map(|artist| ArtistRef {
                id: artist_uri_id(&artist.id),
                uri: artist.id.to_uri(),
                name: artist.name.clone(),
                avatar: None,
            })
            .collect(),
        album: album.clone(),
        cover: album.cover,
        duration_ms: u64::try_from(track.duration).unwrap_or(0),
        explicit: track.is_explicit,
        is_local: false,
        is_playable: true,
        added_at: None,
        popularity: u32::try_from(track.popularity).ok(),
        is_liked: None,
    }
}

fn track_album_from_meta(album: &MetadataAlbum) -> TrackAlbum {
    let uri = album.id.to_uri();
    let id = uri.rsplit(':').next().unwrap_or_default().to_string();
    TrackAlbum {
        id,
        uri,
        name: album.name.clone(),
        cover: image_url_from_librespot(&album.covers),
    }
}

fn album_model_from_meta(album: &MetadataAlbum) -> Album {
    let uri = album.id.to_uri();
    let id = uri.rsplit(':').next().unwrap_or_default().to_string();
    let release_date = format!(
        "{:04}-{:02}-{:02}",
        album.date.year(),
        u8::from(album.date.month()),
        album.date.day()
    );
    Album {
        id,
        uri,
        name: album.name.clone(),
        artists: album
            .artists
            .iter()
            .map(|artist| ArtistRef {
                id: artist_uri_id(&artist.id),
                uri: artist.id.to_uri(),
                name: artist.name.clone(),
                avatar: None,
            })
            .collect(),
        cover: image_url_from_librespot(&album.covers),
        year: u32::try_from(album.date.year()).unwrap_or(0),
        release_date: Some(release_date),
        album_type: format!("{:?}", album.album_type).to_ascii_lowercase(),
        track_count: u32::try_from(album.discs.iter().map(|d| d.tracks.len()).sum::<usize>())
            .unwrap_or(u32::MAX),
        duration_ms: None,
        is_liked: None,
    }
}

fn artist_model_from_meta(artist: &MetadataArtist) -> Artist {
    let uri = artist.id.to_uri();
    let id = uri.rsplit(':').next().unwrap_or_default().to_string();
    let avatar = image_url_from_librespot(&artist.portraits);
    Artist {
        id,
        uri,
        name: artist.name.clone(),
        avatar: avatar.clone(),
        cover: avatar,
        followers: None,
        monthly_listeners: None,
        bio: artist.biographies.first().map(|bio| bio.text.clone()),
        genres: None,
    }
}

fn show_model_from_meta(show: &MetadataShow) -> Show {
    let uri = show.id.to_uri();
    let id = uri.rsplit(':').next().unwrap_or_default().to_string();
    Show {
        id,
        uri,
        name: show.name.clone(),
        publisher: show.publisher.clone(),
        cover: image_url_from_librespot(&show.covers),
        description: (!show.description.is_empty()).then(|| show.description.clone()),
        explicit: show.is_explicit,
        total_episodes: u32::try_from(show.episodes.len()).unwrap_or(u32::MAX),
        languages: if show.language.is_empty() {
            Vec::new()
        } else {
            vec![show.language.clone()]
        },
        is_saved: None,
    }
}

fn episode_model_from_meta(episode: &MetadataEpisode, show: &Show, saved: Option<bool>) -> Episode {
    let uri = episode.id.to_uri();
    let id = uri.rsplit(':').next().unwrap_or_default().to_string();
    let release_date = format!(
        "{:04}-{:02}-{:02}",
        episode.publish_time.year(),
        u8::from(episode.publish_time.month()),
        episode.publish_time.day()
    );
    Episode {
        id,
        uri,
        name: episode.name.clone(),
        description: episode.description.clone(),
        show_id: show.id.clone(),
        show_name: if show.name.is_empty() {
            episode.show_name.clone()
        } else {
            show.name.clone()
        },
        publisher: show.publisher.clone(),
        cover: {
            let cover = image_url_from_librespot(&episode.covers);
            if cover.is_empty() {
                show.cover.clone()
            } else {
                cover
            }
        },
        duration_ms: u64::try_from(episode.duration).unwrap_or(0),
        release_date: Some(release_date),
        release_date_ms: Some(u64::try_from(episode.publish_time.as_timestamp_ms()).unwrap_or(0)),
        explicit: episode.is_explicit,
        is_playable: true,
        is_externally_hosted: false,
        is_played: None,
        resume_position_ms: None,
        is_saved: saved,
    }
}

async fn fetch_tokens_with_timeout<F>(future: F, timeout: Duration) -> Option<SessionTokens>
where
    F: std::future::Future<Output = Option<SessionTokens>>,
{
    tokio::time::timeout(timeout, future)
        .await
        .unwrap_or_default()
}

async fn fetch_session_tokens_bounded(
    session: &Session,
    timeout: Duration,
) -> Option<SessionTokens> {
    fetch_tokens_with_timeout(fetch_session_tokens(session), timeout).await
}

async fn fetch_session_tokens(session: &Session) -> Option<SessionTokens> {
    let bearer = session.login5().auth_token().await.ok()?;
    let access = bearer.access_token.trim().to_string();
    if access.is_empty() {
        return None;
    }
    let client_token = session.spclient().client_token().await.ok()?;
    let client_token = client_token.trim().to_string();
    if client_token.is_empty() {
        return None;
    }
    let now = crate::spotify::internal::unix_now_ms();
    let remaining_ms = bearer.expires_in.as_millis().try_into().unwrap_or(u64::MAX);
    let bearer_expires = now.saturating_add(remaining_ms.saturating_sub(30_000));
    let expires_at_ms = bearer_expires.min(now.saturating_add(55 * 60 * 1000));
    Some(SessionTokens {
        bearer: access,
        client_token,
        expires_at_ms,
    })
}

enum EngineCommand {
    Shutdown,
    PlayQueue {
        uris: Vec<String>,
        start_index: usize,
        start_playing: bool,
    },
    PlayContext {
        context_uri: String,
        playing_uri: Option<String>,
        start_playing: bool,
    },
    Pause,
    Resume,
    Next,
    Previous,
    Seek(u32),
    SetVolume(u16),
    SetShuffle(bool),
    SetRepeat {
        context: bool,
        track: bool,
    },
    SetQueue {
        next: Vec<EngineQueuePushEntry>,
        prev: Vec<EngineQueuePushEntry>,
        queue_revision: String,
    },
    Prefetch {
        uris: Vec<String>,
        cancel: Arc<AtomicBool>,
    },
}

/// Handle to the background librespot streaming player.
pub struct StreamingEngine {
    shared: Arc<EngineShared>,
    dsp: Arc<Mutex<DspChain>>,
    commands: tokio_mpsc::UnboundedSender<EngineCommand>,
    join: Option<JoinHandle<()>>,
    has_audio_cache: bool,
    prefetch_cancel: Option<Arc<AtomicBool>>,
}

impl StreamingEngine {
    /// Start the librespot Connect device and audio player with DSP settings
    /// and an optional encrypted audio cache folder.
    pub fn start(
        config: &SpotifyConfig,
        auth: &AuthManager,
        settings: &AudioSettings,
        cache_dir: Option<PathBuf>,
    ) -> SpotifyResult<Self> {
        Self::start_with_bridge(config, auth, settings, cache_dir, None)
    }

    /// Start the engine and attach a token bridge for the live session.
    pub fn start_with_bridge(
        config: &SpotifyConfig,
        auth: &AuthManager,
        settings: &AudioSettings,
        cache_dir: Option<PathBuf>,
        token_bridge: Option<Arc<EngineTokenBridge>>,
    ) -> SpotifyResult<Self> {
        let access_token = auth.streaming_access_token()?;
        let settings = settings.validated();
        // Match the OAuth client id explicitly, like the reference spotify-player
        // setup. The fork defaults to the keymaster id on desktop, but an explicit
        // value stays aligned when the streaming client id is configured.
        let streaming_client_id = if config.streaming_client_id.trim().is_empty() {
            crate::spotify::config::STREAMING_CLIENT_ID.to_string()
        } else {
            config.streaming_client_id.clone()
        };
        // Honour Spline's autoplay setting as the librespot session override.
        let session_config = SessionConfig {
            client_id: streaming_client_id,
            autoplay: Some(settings.autoplay),
            ..SessionConfig::default()
        };
        let device_id = session_config.device_id.clone();
        let device_name = config.device_name.clone();
        let dsp = Arc::new(Mutex::new(DspChain::new(settings.clone(), DSP_SAMPLE_RATE)));
        let dsp_worker = Arc::clone(&dsp);
        let shared = Arc::new(EngineShared::new(device_id.clone()));
        let shared_worker = Arc::clone(&shared);
        let (commands, mut command_rx) = tokio_mpsc::unbounded_channel();
        let (ready_tx, ready_rx) = std_mpsc::channel::<Result<(), String>>();
        let seq = Arc::new(AtomicU64::new(0));
        let seq_worker = Arc::clone(&seq);
        let has_audio_cache = cache_dir.is_some();
        let started = Instant::now();
        let mut ready_tx = Some(ready_tx);
        let shared_panic = Arc::clone(&shared);
        let bridge_worker = token_bridge.clone();
        let join = std::thread::Builder::new()
            .name("spline-spotify-engine".into())
            .spawn(move || {
                eprintln!("spline: playback: engine worker starting");
                let _bridge_guard = BridgeClearGuard(bridge_worker.clone());
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    let runtime = match tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(2)
                        .enable_all()
                        .build()
                    {
                        Ok(rt) => rt,
                        Err(err) => {
                            let message = format!("tokio runtime: {err}");
                            eprintln!("spline: playback: {message}");
                            if let Some(tx) = ready_tx.take() {
                                let _ = tx.send(Err(message));
                            }
                            return;
                        }
                    };
                    runtime.block_on(async {
                        let result = Box::pin(start_inner(
                            session_config,
                            device_name,
                            access_token,
                            Arc::clone(&shared_worker),
                            Arc::clone(&seq_worker),
                            settings,
                            cache_dir,
                            dsp_worker,
                            bridge_worker.clone(),
                        ))
                        .await;
                        match result {
                            Ok((spirc, spirc_task, player, session)) => {
                                // Spawn the Spirc task first, then queue activation.
                                // Spirc ignores commands until activation runs, so
                                // ready is sent only after both steps are done.
                                let mut spirc_handle = Some(tokio::spawn(spirc_task));
                                if signal_ready_after_activate(
                                    || spirc.activate().map_err(|err| err.to_string()),
                                    &shared_worker,
                                    &mut ready_tx,
                                )
                                .is_err()
                                {
                                    let _ = spirc.shutdown();
                                    if let Some(handle) = spirc_handle.take() {
                                        let mut handle = handle;
                                        if tokio::time::timeout(
                                            Duration::from_secs(3),
                                            &mut handle,
                                        )
                                        .await
                                        .is_err()
                                        {
                                            handle.abort();
                                        }
                                    }
                                    drop(player);
                                    return;
                                }
                                eprintln!(
                                    "spline: playback: engine ready in {} ms",
                                    started.elapsed().as_millis()
                                );
                                let mut shutdown_sent = false;
                                loop {
                                    let command = {
                                        let Some(handle) = spirc_handle.as_mut() else {
                                            break;
                                        };
                                        tokio::select! {
                                            command = command_rx.recv() => command,
                                            outcome = handle => {
                                                let message = match outcome {
                                                    Ok(()) => "Spotify engine task stopped unexpectedly".to_string(),
                                                    Err(err) => format!("Spotify engine task stopped: {err}"),
                                                };
                                                eprintln!("spline: playback: {message}");
                                                if let Ok(mut status) = shared_worker.status.lock() {
                                                    status.connected = false;
                                                    status.paused = true;
                                                    status.error = Some(message);
                                                    status.last_log =
                                                        shared_worker.latest_log();
                                                    status.last_event =
                                                        Some("unavailable".into());
                                                    status.seq =
                                                        status.seq.saturating_add(1);
                                                }
                                                spirc_handle = None;
                                                None
                                            }
                                        }
                                    };
                                    let Some(command) = command else {
                                        break;
                                    };
                                    match command {
                                        EngineCommand::Shutdown => {
                                            eprintln!("spline: playback: engine shutdown requested");
                                            let _ = spirc.shutdown();
                                            shutdown_sent = true;
                                            break;
                                        }
                                        EngineCommand::PlayQueue {
                                            uris,
                                            start_index,
                                            start_playing,
                                        } => {
                                            if uris.is_empty() {
                                                continue;
                                            }
                                            let track_count = uris.len();
                                            let request = LoadRequest::from_tracks(
                                                uris,
                                                LoadRequestOptions {
                                                    start_playing,
                                                    seek_to: 0,
                                                    context_options: None,
                                                    playing_track: Some(PlayingTrack::Index(
                                                        start_index as u32,
                                                    )),
                                                },
                                            );
                                            let _ = spirc.activate();
                                            let load_started = Instant::now();
                                            match spirc.load(request) {
                                                Ok(()) => eprintln!(
                                                    "spline: playback: spirc load result kind=tracks start_index={start_index} tracks={track_count} result=ok in {} us",
                                                    load_started.elapsed().as_micros()
                                                ),
                                                Err(err) => {
                                                    eprintln!(
                                                        "spline: playback: spirc load result kind=tracks start_index={start_index} result=err: {err}"
                                                    );
                                                    record_command_error(
                                                        Err(err),
                                                        "play_queue",
                                                        &shared_worker,
                                                    );
                                                }
                                            }
                                        }
                                        EngineCommand::PlayContext {
                                            context_uri,
                                            playing_uri,
                                            start_playing,
                                        } => {
                                            let request = LoadRequest::from_context_uri(
                                                context_uri.clone(),
                                                LoadRequestOptions {
                                                    start_playing,
                                                    seek_to: 0,
                                                    context_options: None,
                                                    playing_track: playing_uri
                                                        .clone()
                                                        .map(PlayingTrack::Uri),
                                                },
                                            );
                                            let _ = spirc.activate();
                                            let load_started = Instant::now();
                                            match spirc.load(request) {
                                                Ok(()) => eprintln!(
                                                    "spline: playback: spirc load result kind=context context={context_uri} track={playing_uri:?} result=ok in {} us",
                                                    load_started.elapsed().as_micros()
                                                ),
                                                Err(err) => {
                                                    eprintln!(
                                                        "spline: playback: spirc load result kind=context context={context_uri} track={playing_uri:?} result=err: {err}"
                                                    );
                                                    record_command_error(
                                                        Err(err),
                                                        "play_context",
                                                        &shared_worker,
                                                    );
                                                }
                                            }
                                        }
                                        EngineCommand::Pause => {
                                            record_command_error(
                                                spirc.pause(),
                                                "pause",
                                                &shared_worker,
                                            );
                                        }
                                        EngineCommand::Resume => {
                                            record_command_error(
                                                spirc.play(),
                                                "resume",
                                                &shared_worker,
                                            );
                                        }
                                        EngineCommand::Next => {
                                            record_command_error(
                                                spirc.next(),
                                                "next",
                                                &shared_worker,
                                            );
                                        }
                                        EngineCommand::Previous => {
                                            record_command_error(
                                                spirc.prev(),
                                                "previous",
                                                &shared_worker,
                                            );
                                        }
                                        EngineCommand::Seek(position_ms) => {
                                            record_command_error(
                                                spirc.set_position_ms(position_ms),
                                                "seek",
                                                &shared_worker,
                                            );
                                        }
                                        EngineCommand::SetVolume(volume) => {
                                            record_command_error(
                                                spirc.set_volume(volume),
                                                "set_volume",
                                                &shared_worker,
                                            );
                                        }
                                        EngineCommand::SetShuffle(on) => {
                                            record_command_error(
                                                spirc.shuffle(on),
                                                "shuffle",
                                                &shared_worker,
                                            );
                                        }
                                        EngineCommand::SetRepeat { context, track } => {
                                            record_command_error(
                                                spirc.repeat(context),
                                                "repeat_context",
                                                &shared_worker,
                                            );
                                            record_command_error(
                                                spirc.repeat_track(track),
                                                "repeat_track",
                                                &shared_worker,
                                            );
                                        }
                                        EngineCommand::SetQueue {
                                            next,
                                            prev,
                                            queue_revision,
                                        } => {
                                            let session = session.clone();
                                            let shared = Arc::clone(&shared_worker);
                                            tokio::spawn(async move {
                                                let result = push_set_queue(
                                                    &session,
                                                    &next,
                                                    &prev,
                                                    &queue_revision,
                                                )
                                                .await;
                                                if let Ok(mut status) = shared.status.lock() {
                                                    status.last_queue_push_error = result.err();
                                                }
                                            });
                                        }
                                        EngineCommand::Prefetch { uris, cancel } => {
                                            let session = session.clone();
                                            tokio::spawn(async move {
                                                run_prefetch(session, uris, cancel).await;
                                            });
                                        }
                                    }
                                }
                                if !shutdown_sent {
                                    let _ = spirc.shutdown();
                                }
                                if let Some(handle) = spirc_handle.take() {
                                    let mut handle = handle;
                                    if tokio::time::timeout(Duration::from_secs(3), &mut handle)
                                        .await
                                        .is_err()
                                    {
                                        eprintln!(
                                            "spline: playback: spirc shutdown timed out; aborting task"
                                        );
                                        handle.abort();
                                    }
                                }
                                drop(player);
                                eprintln!("spline: playback: engine worker stopped");
                            }
                            Err(err) => {
                                report_engine_start_error(
                                    err,
                                    &shared_worker,
                                    &mut ready_tx,
                                );
                            }
                        }
                    });
                }));
                if let Err(payload) = outcome {
                    let message = panic_message(payload.as_ref());
                    eprintln!("spline: playback: engine worker panicked: {message}");
                    report_engine_start_error(
                        format!("Spotify engine failed: {message}"),
                        &shared_panic,
                        &mut ready_tx,
                    );
                }
            })
            .map_err(|e| SpotifyError::Playback(format!("spawn engine thread: {e}")))?;
        match ready_rx.recv_timeout(Duration::from_secs(ENGINE_START_TIMEOUT_SECS)) {
            Ok(Ok(())) => {
                eprintln!("spline: playback: engine ready device={device_id}");
                Ok(Self {
                    shared,
                    dsp,
                    commands,
                    join: Some(join),
                    has_audio_cache,
                    prefetch_cancel: None,
                })
            }
            Ok(Err(err)) => Err(SpotifyError::Playback(err)),
            Err(_) => {
                eprintln!("spline: playback: engine start timed out");
                Err(SpotifyError::Playback(
                    "timed out starting the integrated Spotify player".into(),
                ))
            }
        }
    }

    #[must_use]
    pub fn device_id(&self) -> &str {
        &self.shared.device_id
    }

    #[must_use]
    pub fn status(&self) -> EngineStatus {
        self.shared.snapshot_status()
    }

    /// True when the engine session was started with an encrypted audio cache.
    #[must_use]
    pub fn has_audio_cache(&self) -> bool {
        self.has_audio_cache
    }

    /// Clear a previous playback error before a retry or a new load.
    pub fn clear_error(&self) {
        if let Ok(mut status) = self.shared.status.lock() {
            status.error = None;
            status.last_command_error = None;
            status.last_log = None;
        }
        self.shared.log_sink.clear();
    }

    /// Replace the librespot playback context with an overlay queue and start
    /// playing at `start_index`.
    pub fn play_queue(
        &self,
        uris: Vec<String>,
        start_index: usize,
        start_playing: bool,
    ) -> SpotifyResult<()> {
        self.commands
            .send(EngineCommand::PlayQueue {
                uris,
                start_index,
                start_playing,
            })
            .map_err(|_| SpotifyError::Playback("Spotify engine is not running".into()))
    }

    /// Load a Spotify context URI directly through Connect and start playback at
    /// an optional track URI offset. This avoids resolving the whole context
    /// list before playback starts.
    pub fn play_context(
        &self,
        context_uri: String,
        playing_uri: Option<String>,
        start_playing: bool,
    ) -> SpotifyResult<()> {
        self.commands
            .send(EngineCommand::PlayContext {
                context_uri,
                playing_uri,
                start_playing,
            })
            .map_err(|_| SpotifyError::Playback("Spotify engine is not running".into()))
    }

    fn send_control(&self, command: EngineCommand) -> SpotifyResult<()> {
        self.commands
            .send(command)
            .map_err(|_| SpotifyError::Playback("Spotify engine is not running".into()))
    }

    /// Pause local playback through the integrated Connect device.
    pub fn pause(&self) -> SpotifyResult<()> {
        self.send_control(EngineCommand::Pause)
    }

    /// Resume local playback through the integrated Connect device.
    pub fn resume(&self) -> SpotifyResult<()> {
        self.send_control(EngineCommand::Resume)
    }

    /// Skip to the next local track.
    pub fn next(&self) -> SpotifyResult<()> {
        self.send_control(EngineCommand::Next)
    }

    /// Go to the previous local track or restart the current one.
    pub fn previous(&self) -> SpotifyResult<()> {
        self.send_control(EngineCommand::Previous)
    }

    /// Seek local playback to `position_ms`.
    pub fn seek(&self, position_ms: u64) -> SpotifyResult<()> {
        let position = u32::try_from(position_ms).unwrap_or(u32::MAX);
        self.send_control(EngineCommand::Seek(position))
    }

    /// Set the local device volume on the Connect 0..65535 scale.
    pub fn set_volume(&self, volume: f64) -> SpotifyResult<()> {
        let clamped = volume.clamp(0.0, 1.0);
        let scaled = (clamped * f64::from(u16::MAX)).round() as u16;
        self.send_control(EngineCommand::SetVolume(scaled))
    }

    /// Set local shuffle mode.
    pub fn set_shuffle(&self, on: bool) -> SpotifyResult<()> {
        self.send_control(EngineCommand::SetShuffle(on))
    }

    /// Set local repeat mode: `off`, `context`, or `track`.
    pub fn set_repeat(&self, mode: &str) -> SpotifyResult<()> {
        let (context, track) = match mode {
            "off" => (false, false),
            "context" => (true, false),
            "track" => (false, true),
            other => {
                return Err(SpotifyError::Playback(format!(
                    "Invalid repeat mode: {other}"
                )))
            }
        };
        self.send_control(EngineCommand::SetRepeat { context, track })
    }

    /// Ask Connect to update the queue with a best-effort `set_queue` command.
    pub fn push_set_queue(
        &self,
        next: Vec<EngineQueuePushEntry>,
        prev: Vec<EngineQueuePushEntry>,
        queue_revision: String,
    ) -> SpotifyResult<()> {
        self.commands
            .send(EngineCommand::SetQueue {
                next,
                prev,
                queue_revision,
            })
            .map_err(|_| SpotifyError::Playback("Spotify engine is not running".into()))
    }

    /// Start warming the encrypted audio cache for the given track URIs.
    /// A previous prefetch job is cancelled. Returns the accepted count.
    pub fn prefetch_tracks(&mut self, uris: Vec<String>) -> SpotifyResult<u32> {
        if !self.has_audio_cache {
            return Err(SpotifyError::Playback(
                "The encrypted audio cache is not enabled. Set a cache folder first.".into(),
            ));
        }
        let status = self.status();
        if !status.connected {
            return Err(SpotifyError::Playback(
                "The Spotify streaming engine is not connected.".into(),
            ));
        }
        if let Some(old) = self.prefetch_cancel.take() {
            old.store(true, Ordering::SeqCst);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let accepted = uris.len().min(PREFETCH_MAX_TRACKS) as u32;
        self.prefetch_cancel = Some(Arc::clone(&cancel));
        self.commands
            .send(EngineCommand::Prefetch { uris, cancel })
            .map_err(|_| SpotifyError::Playback("Spotify engine is not running".into()))?;
        Ok(accepted)
    }

    /// Cancel a running prefetch job.
    pub fn cancel_prefetch(&mut self) {
        if let Some(cancel) = self.prefetch_cancel.take() {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Apply new DSP settings to the running player without restarting.
    pub fn set_audio_settings(&mut self, settings: AudioSettings) {
        if let Ok(mut chain) = self.dsp.lock() {
            chain.update_settings(settings);
        }
    }

    pub fn shutdown(&mut self) {
        self.cancel_prefetch();
        let _ = self.commands.send(EngineCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for StreamingEngine {
    fn drop(&mut self) {
        self.cancel_prefetch();
        let _ = self.commands.send(EngineCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "unknown panic".into()
    }
}

fn record_command_error<E: std::fmt::Display>(
    result: Result<(), E>,
    label: &str,
    shared: &Arc<EngineShared>,
) {
    if let Err(err) = result {
        eprintln!("spline: playback: engine command {label} failed: {err}");
        if let Ok(mut status) = shared.status.lock() {
            status.last_command_error = Some(format!("engine {label}: {err}"));
        }
    }
}

/// Report an engine start failure to both the start waiter and shared status.
fn report_engine_start_error(
    message: String,
    shared: &Arc<EngineShared>,
    ready: &mut Option<std_mpsc::Sender<Result<(), String>>>,
) {
    eprintln!("spline: playback: engine start failed: {message}");
    if let Ok(mut status) = shared.status.lock() {
        status.connected = false;
        status.error = Some(message.clone());
        status.last_event = Some("unavailable".into());
    }
    if let Some(tx) = ready.take() {
        let _ = tx.send(Err(message));
    }
}

/// Queue Connect activation, then report engine readiness.
///
/// The caller must spawn the Spirc task before this call and send the ready
/// signal only when the engine, device, and command loop are all usable.
fn signal_ready_after_activate<F>(
    activate: F,
    shared: &Arc<EngineShared>,
    ready: &mut Option<std_mpsc::Sender<Result<(), String>>>,
) -> Result<(), String>
where
    F: FnOnce() -> Result<(), String>,
{
    let started = Instant::now();
    match activate() {
        Ok(()) => {
            eprintln!(
                "spline: playback: Connect activate queued in {} ms",
                started.elapsed().as_millis()
            );
            if let Ok(mut status) = shared.status.lock() {
                status.connected = true;
                status.error = None;
                status.last_event = Some("engine_started".into());
            }
            if let Some(tx) = ready.take() {
                let _ = tx.send(Ok(()));
            }
            Ok(())
        }
        Err(err) => {
            let message = format!("Could not activate the Spotify Connect device: {err}");
            report_engine_start_error(message.clone(), shared, ready);
            Err(message)
        }
    }
}

#[allow(clippy::type_complexity)]
async fn start_inner(
    session_config: SessionConfig,
    device_name: String,
    access_token: String,
    shared: Arc<EngineShared>,
    seq: Arc<AtomicU64>,
    settings: AudioSettings,
    cache_dir: Option<PathBuf>,
    dsp: Arc<Mutex<DspChain>>,
    token_bridge: Option<Arc<EngineTokenBridge>>,
) -> Result<
    (
        Spirc,
        impl std::future::Future<Output = ()> + Send + 'static,
        Arc<Player>,
        Session,
    ),
    String,
> {
    let session_started = Instant::now();
    eprintln!("spline: playback: opening cache and session");
    let cache = match cache_dir.as_deref() {
        Some(dir) => Some(
            Cache::new(
                None::<&Path>,
                None::<&Path>,
                Some(dir),
                Some(AUDIO_CACHE_LIMIT_BYTES),
            )
            .map_err(|e| format!("open audio cache {}: {e}", dir.display()))?,
        ),
        None => None,
    };
    let session = Session::new(session_config, cache);
    let credentials = Credentials::with_access_token(access_token);
    let mixer = Arc::new(
        SoftMixer::open(MixerConfig::default()).map_err(|e| format!("open softmixer: {e}"))?,
    );
    let initial_volume: u16 = 0x8000;
    mixer.set_volume(initial_volume);
    let player_config = PlayerConfig {
        bitrate: Bitrate::default(),
        gapless: settings.gapless,
        normalisation: false,
        position_update_interval: Some(Duration::from_millis(500)),
        ..Default::default()
    };
    let dsp_sink = Arc::clone(&dsp);
    let status_for_sink = Arc::clone(&shared);
    let (sink_ready_tx, sink_ready_rx) = std_mpsc::channel::<Result<(), String>>();
    let mut sink_ready_tx = Some(sink_ready_tx);
    let player = Player::new(
        player_config,
        session.clone(),
        mixer.get_soft_volume(),
        move || -> Box<dyn Sink> {
            let shared_sink = Arc::clone(&status_for_sink);
            let chain = Arc::clone(&dsp_sink);
            let opened = catch_unwind(AssertUnwindSafe(|| {
                SplineSink::open().map(|sink| Box::new(sink) as Box<dyn Sink>)
            }));
            finish_sink_open(opened, chain, &shared_sink, &mut sink_ready_tx)
        },
    );
    match sink_ready_rx.recv_timeout(Duration::from_secs(8)) {
        Ok(Ok(())) => {
            eprintln!(
                "spline: playback: audio sink ready in {} ms",
                session_started.elapsed().as_millis()
            );
        }
        Ok(Err(err)) => return Err(err),
        Err(_) => {
            let message = "Timed out opening the audio output device. Connect an output device and try again.";
            eprintln!("spline: playback: {message}");
            if let Ok(mut status) = shared.status.lock() {
                status.error = Some(message.into());
                status.last_event = Some("unavailable".into());
            }
            return Err(message.into());
        }
    }
    spawn_event_task(player.clone(), Arc::clone(&shared), seq, Arc::clone(&dsp));
    let connect_config = ConnectConfig {
        name: device_name,
        device_type: DeviceType::Computer,
        initial_volume,
        is_group: false,
        disable_volume: false,
        volume_steps: 64,
        emit_set_queue_events: true,
    };
    let session_for_commands = session.clone();
    eprintln!("spline: playback: connecting session and initializing Connect device");
    let spirc_started = Instant::now();
    let (spirc, spirc_task) =
        Spirc::new(connect_config, session, credentials, player.clone(), mixer)
            .await
            .map_err(|e| {
                eprintln!(
                    "spline: playback: Spirc new (session connect, client token, login5) failed in {} ms: {e}",
                    spirc_started.elapsed().as_millis()
                );
                format!("initialize spirc: {e}")
            })?;
    eprintln!(
        "spline: playback: Spirc new (session connect, client token, login5) took {} ms",
        spirc_started.elapsed().as_millis()
    );
    if let Some(bridge) = token_bridge.as_ref() {
        let tokens = fetch_session_tokens_bounded(
            &session_for_commands,
            Duration::from_secs(SESSION_TOKEN_FETCH_TIMEOUT_SECS),
        )
        .await;
        if tokens.is_some() {
            eprintln!("spline: playback: first-party session tokens ready for internal API");
        } else {
            eprintln!(
                "spline: playback: session token warm-up failed; internal calls will refresh on demand"
            );
        }
        bridge.install(
            tokio::runtime::Handle::current(),
            session_for_commands.clone(),
            tokens,
        );
        bridge.spawn_maintenance();
    }
    Ok((spirc, spirc_task, player, session_for_commands))
}

enum FadeAction {
    TrackChanged(u64),
    TrackStart(u64, u64),
    Position(u64, u64),
    Stopped,
}

fn spawn_event_task(
    player: Arc<Player>,
    shared: Arc<EngineShared>,
    seq: Arc<AtomicU64>,
    dsp: Arc<Mutex<DspChain>>,
) {
    let mut channel = player.get_player_event_channel();
    tokio::spawn(async move {
        while let Some(event) = channel.recv().await {
            let next_seq = seq.fetch_add(1, Ordering::SeqCst) + 1;
            let action = {
                let Ok(mut status) = shared.status.lock() else {
                    continue;
                };
                status.seq = next_seq;
                let prev_track = status.track_uri.clone();
                let prev_event = status.last_event.clone();
                let duration = status.duration_ms;
                match event {
                    player::PlayerEvent::Playing {
                        track_id,
                        position_ms,
                        ..
                    } => {
                        let uri = track_id.to_uri();
                        let is_new_track = prev_track.as_deref() != Some(uri.as_str())
                            || matches!(
                                prev_event.as_deref(),
                                Some(
                                    "loading"
                                        | "track_changed"
                                        | "stopped"
                                        | "end_of_track"
                                        | "unavailable"
                                )
                            );
                        eprintln!(
                            "spline: playback: player event playing uri={uri} position_ms={position_ms}"
                        );
                        status.connected = true;
                        status.paused = false;
                        status.error = None;
                        status.track_uri = Some(uri);
                        status.position_ms = u64::from(position_ms);
                        status.last_event = Some("playing".into());
                        Some(if is_new_track {
                            FadeAction::TrackStart(u64::from(position_ms), duration)
                        } else {
                            FadeAction::Position(u64::from(position_ms), duration)
                        })
                    }
                    player::PlayerEvent::Paused {
                        track_id,
                        position_ms,
                        ..
                    } => {
                        status.paused = true;
                        status.track_uri = Some(track_id.to_uri());
                        status.position_ms = u64::from(position_ms);
                        status.last_event = Some("paused".into());
                        Some(FadeAction::Position(u64::from(position_ms), duration))
                    }
                    player::PlayerEvent::Loading {
                        track_id,
                        position_ms,
                        ..
                    } => {
                        let uri = track_id.to_uri();
                        eprintln!(
                            "spline: playback: player event loading uri={uri} position_ms={position_ms}"
                        );
                        status.track_uri = Some(uri);
                        status.position_ms = u64::from(position_ms);
                        status.last_event = Some("loading".into());
                        Some(FadeAction::Position(u64::from(position_ms), duration))
                    }
                    player::PlayerEvent::Seeked {
                        track_id,
                        position_ms,
                        ..
                    }
                    | player::PlayerEvent::PositionChanged {
                        track_id,
                        position_ms,
                        ..
                    }
                    | player::PlayerEvent::PositionCorrection {
                        track_id,
                        position_ms,
                        ..
                    } => {
                        status.track_uri = Some(track_id.to_uri());
                        status.position_ms = u64::from(position_ms);
                        status.last_event = Some("position".into());
                        Some(FadeAction::Position(u64::from(position_ms), duration))
                    }
                    player::PlayerEvent::TrackChanged { audio_item } => {
                        let duration = u64::from(audio_item.duration_ms);
                        let uri = audio_item.track_id.to_uri();
                        eprintln!(
                            "spline: playback: player event track_changed uri={uri} duration_ms={duration}"
                        );
                        status.track_uri = Some(uri);
                        status.duration_ms = duration;
                        status.last_event = Some("track_changed".into());
                        Some(FadeAction::TrackChanged(duration))
                    }
                    player::PlayerEvent::VolumeChanged { volume } => {
                        status.volume = Some(volume);
                        status.last_event = Some("volume".into());
                        None
                    }
                    player::PlayerEvent::SessionConnected { .. } => {
                        eprintln!("spline: playback: player event session_connected");
                        status.connected = true;
                        status.last_event = Some("session_connected".into());
                        None
                    }
                    player::PlayerEvent::SessionDisconnected { .. } => {
                        eprintln!("spline: playback: player event session_disconnected");
                        status.connected = false;
                        status.last_event = Some("session_disconnected".into());
                        None
                    }
                    player::PlayerEvent::Stopped { track_id, .. } => {
                        eprintln!(
                            "spline: playback: player event stopped uri={}",
                            track_id.to_uri()
                        );
                        status.paused = true;
                        status.last_event = Some("stopped".into());
                        Some(FadeAction::Stopped)
                    }
                    player::PlayerEvent::EndOfTrack { .. } => {
                        eprintln!("spline: playback: player event end_of_track");
                        status.last_event = Some("end_of_track".into());
                        Some(FadeAction::Stopped)
                    }
                    player::PlayerEvent::Unavailable { track_id, .. } => {
                        let _ = mark_player_unavailable(&mut status, track_id.to_uri(), &shared);
                        Some(FadeAction::Stopped)
                    }
                    player::PlayerEvent::SetQueue {
                        context_uri,
                        current_track,
                        next_tracks,
                        prev_tracks,
                    } => {
                        eprintln!(
                            "spline: playback: connect queue resolved context={context_uri} current={:?} next={}",
                            current_track.as_ref().map(|track| track.uri.as_str()),
                            next_tracks.len()
                        );
                        let next: Vec<EngineQueueTrack> = next_tracks
                            .into_iter()
                            .map(|t| EngineQueueTrack {
                                uri: t.uri,
                                provider: t.provider,
                            })
                            .collect();
                        let revision = queue_revision_for(&next);
                        status.queue_snapshot = Some(EngineQueueSnapshot {
                            context_uri,
                            current: current_track.map(|t| EngineQueueTrack {
                                uri: t.uri,
                                provider: t.provider,
                            }),
                            next,
                            prev: prev_tracks
                                .into_iter()
                                .map(|t| EngineQueueTrack {
                                    uri: t.uri,
                                    provider: t.provider,
                                })
                                .collect(),
                            queue_revision: revision,
                        });
                        status.queue_seq = status.queue_seq.saturating_add(1);
                        None
                    }
                    _ => None,
                }
            };
            if let Some(action) = action {
                if let Ok(mut chain) = dsp.lock() {
                    match action {
                        FadeAction::TrackChanged(duration) => chain.on_track_changed(duration),
                        FadeAction::TrackStart(position, duration) => {
                            chain.on_position(position, duration);
                            chain.on_track_start(position, duration);
                        }
                        FadeAction::Position(position, duration) => {
                            chain.on_position(position, duration);
                        }
                        FadeAction::Stopped => chain.on_stopped(),
                    }
                }
            }
        }
    });
}

fn queue_revision_for(next: &[EngineQueueTrack]) -> String {
    let mut state = DefaultHasher::new();
    for track in next {
        track.uri.hash(&mut state);
    }
    state.finish().to_string()
}

fn queue_entry_json(entry: &EngineQueuePushEntry) -> serde_json::Value {
    let provider = if entry.provider.is_empty() {
        "context"
    } else {
        entry.provider.as_str()
    };
    let mut metadata = serde_json::Map::new();
    if provider == "queue" {
        metadata.insert("is_queued".into(), serde_json::Value::String("true".into()));
    }
    serde_json::json!({
        "uri": entry.uri,
        "provider": provider,
        "uid": entry.uid,
        "metadata": serde_json::Value::Object(metadata),
    })
}

async fn push_set_queue(
    session: &Session,
    next: &[EngineQueuePushEntry],
    prev: &[EngineQueuePushEntry],
    queue_revision: &str,
) -> Result<(), String> {
    let device_id = session.device_id().to_string();
    let endpoint = format!("/connect-state/v1/player/command/from/{device_id}/to/{device_id}");
    let command_id = format!(
        "{:016x}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
    );
    let body = serde_json::json!({
        "command": {
            "endpoint": "set_queue",
            "next_tracks": next.iter().map(queue_entry_json).collect::<Vec<_>>(),
            "prev_tracks": prev.iter().map(queue_entry_json).collect::<Vec<_>>(),
            "queue_revision": queue_revision,
            "logging_params": {
                "command_id": command_id,
                "device_id": device_id,
            },
        }
    });
    let body_bytes =
        serde_json::to_vec(&body).map_err(|err| format!("serialize set_queue: {err}"))?;
    let mut headers = http::HeaderMap::new();
    headers.insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/json"),
    );
    session
        .spclient()
        .request(
            &http::Method::POST,
            &endpoint,
            Some(headers),
            Some(&body_bytes),
        )
        .await
        .map_err(|err| format!("Connect set_queue failed: {err}"))?;
    Ok(())
}

fn prefetch_format_to_audio(format: PrefetchFormat) -> AudioFileFormat {
    match format {
        PrefetchFormat::Ogg96 => AudioFileFormat::OGG_VORBIS_96,
        PrefetchFormat::Ogg160 => AudioFileFormat::OGG_VORBIS_160,
        PrefetchFormat::Ogg320 => AudioFileFormat::OGG_VORBIS_320,
        PrefetchFormat::Mp3_256 => AudioFileFormat::MP3_256,
        PrefetchFormat::Mp3_320 => AudioFileFormat::MP3_320,
        PrefetchFormat::Mp3_160 => AudioFileFormat::MP3_160,
        PrefetchFormat::Mp3_96 => AudioFileFormat::MP3_96,
    }
}

fn available_prefetch_formats(item: &AudioItem) -> Vec<PrefetchFormat> {
    let candidates = [
        PrefetchFormat::Ogg96,
        PrefetchFormat::Ogg160,
        PrefetchFormat::Ogg320,
        PrefetchFormat::Mp3_256,
        PrefetchFormat::Mp3_320,
        PrefetchFormat::Mp3_160,
        PrefetchFormat::Mp3_96,
    ];
    candidates
        .into_iter()
        .filter(|format| item.files.get(&prefetch_format_to_audio(*format)).is_some())
        .collect()
}

fn default_bitrate_kbps() -> u16 {
    match Bitrate::default() {
        Bitrate::Bitrate96 => 96,
        Bitrate::Bitrate160 => 160,
        Bitrate::Bitrate320 => 320,
    }
}

/// Warm the encrypted audio cache for one track. No audio key is requested and
/// no decrypted data is written.
async fn warm_one_track(session: &Session, uri: &str, cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("prefetch cancelled".into());
    }
    let cache = session
        .cache()
        .ok_or_else(|| "audio cache is not configured".to_string())?;
    let uri = SpotifyUri::from_uri(uri).map_err(|err| format!("invalid track URI: {err}"))?;
    let item = AudioItem::get_file(session, uri)
        .await
        .map_err(|err| format!("track metadata failed: {err}"))?;
    let available = available_prefetch_formats(&item);
    let (format, bytes_per_second) = choose_prefetch_format(default_bitrate_kbps(), &available)
        .ok_or_else(|| "no supported audio format".to_string())?;
    let audio_format = prefetch_format_to_audio(format);
    let file_id = *item
        .files
        .get(&audio_format)
        .ok_or_else(|| "selected audio format is missing".to_string())?;
    if cache.file(file_id).is_some() {
        return Ok(());
    }
    let file = AudioFile::open(session, file_id, bytes_per_second)
        .await
        .map_err(|err| format!("download start failed: {err}"))?;
    if file.is_cached() {
        return Ok(());
    }
    let controller = file
        .get_stream_loader_controller()
        .map_err(|err| format!("stream controller failed: {err}"))?;
    let length = controller.len();
    tokio::task::spawn_blocking(move || controller.fetch_next_and_wait(length, length))
        .await
        .map_err(|err| format!("download task failed: {err}"))?
        .map_err(|err| format!("encrypted download failed: {err}"))?;
    // AudioFile::open saves the file to the cache from a spawned task after
    // the full range arrives. Wait briefly for that hand-off.
    for _ in 0..100 {
        if cancel.load(Ordering::SeqCst) {
            return Err("prefetch cancelled".into());
        }
        if cache.file(file_id).is_some() {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Err("encrypted cache save did not complete".into())
}

async fn run_prefetch(session: Session, uris: Vec<String>, cancel: Arc<AtomicBool>) {
    let semaphore = Arc::new(Semaphore::new(PREFETCH_CONCURRENCY));
    for uri in uris.into_iter().take(PREFETCH_MAX_TRACKS) {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let Ok(permit) = Arc::clone(&semaphore).acquire_owned().await else {
            break;
        };
        let session = session.clone();
        let cancel = Arc::clone(&cancel);
        tokio::spawn(async move {
            if !cancel.load(Ordering::SeqCst) {
                let _ = warm_one_track(&session, &uri, &cancel).await;
            }
            drop(permit);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::MemorySecretStore;

    fn test_shared() -> Arc<EngineShared> {
        Arc::new(EngineShared {
            device_id: "test-device".into(),
            status: Mutex::new(EngineStatus::default()),
            log_sink: Arc::new(LogSink::default()),
        })
    }

    #[test]
    fn capture_layer_records_warn_and_error_only() {
        let state = Arc::new(CaptureState::default());
        let sink = Arc::new(LogSink::default());
        state.register(&sink);
        let subscriber = tracing_subscriber::registry().with(CaptureLayer {
            state: Arc::clone(&state),
        });
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "librespot_playback::player", "Ignored info line");
            tracing::debug!(target: "librespot_playback::player", "Ignored debug line");
            tracing::warn!(
                target: "librespot_playback::player",
                "Unable to load key, continuing without decryption: audio key response timeout"
            );
            tracing::error!(
                target: "librespot_audio::fetch",
                "Fetching https://cdn failed with error StatusCode(403)"
            );
            tracing::error!(
                target: "librespot_backend",
                "multi line\nerror\nmessage"
            );
        });
        let entries = sink.snapshot();
        assert_eq!(entries.len(), 3, "{entries:?}");
        assert_eq!(entries[0].level, "WARN");
        assert!(entries[0].message.contains("Unable to load key"));
        assert_eq!(entries[1].level, "ERROR");
        assert_eq!(entries[1].target, "librespot_audio::fetch");
        assert!(entries[1].message.contains("StatusCode(403)"));
        assert_eq!(entries[2].message, "multi line error message");
    }

    #[test]
    fn unavailable_event_uses_captured_librespot_error() {
        let shared = test_shared();
        shared.log_sink.push(CapturedLog {
            level: "WARN",
            target: "librespot_core::audio_key".into(),
            message: "Audio key response timeout".into(),
        });
        shared.log_sink.push(CapturedLog {
            level: "ERROR",
            target: "librespot_audio::fetch".into(),
            message: "Fetching https://cdn failed with error StatusCode(403)".into(),
        });
        shared.log_sink.push(CapturedLog {
            level: "ERROR",
            target: "librespot_playback::player".into(),
            message: "Skipping to next track, unable to load track <Track { id: 1 }>: ()".into(),
        });
        let mut status = EngineStatus::default();
        let message = mark_player_unavailable(
            &mut status,
            "spotify:track:4uLU6hMCjMI75M1A2tKUQC".to_string(),
            &shared,
        );
        assert!(
            message.contains("Spotify could not play this track:"),
            "{message}"
        );
        assert!(
            message.contains("StatusCode(403)"),
            "real load error must reach UI: {message}"
        );
        assert!(
            !message.contains("Skipping to next track"),
            "generic player skip line must not hide the root cause: {message}"
        );
        assert_eq!(status.error.as_deref(), Some(message.as_str()));
        assert_eq!(status.last_event.as_deref(), Some("unavailable"));
        assert!(status.paused);
        assert!(status
            .last_log
            .as_deref()
            .unwrap()
            .contains("Skipping to next track"));
        let snapshot = shared.snapshot_status();
        assert!(snapshot
            .last_log
            .as_deref()
            .unwrap()
            .contains("Skipping to next track"));
    }

    #[test]
    fn tracing_bridge_captures_librespot_log_records() {
        let sink = register_log_sink();
        log::warn!(
            target: "librespot_playback::player",
            "Unable to load key, continuing without decryption: audio key response timeout"
        );
        log::error!(
            target: "librespot_playback::player",
            "Skipping to next track, unable to load track <Track {{ id: 1 }}>: ()"
        );
        log::error!(
            target: "librespot_audio::fetch",
            "Fetching https://cdn failed with error StatusCode(403)"
        );
        let entries = sink.snapshot();
        assert!(
            entries.iter().any(|entry| {
                entry.level == "WARN"
                    && entry.target.contains("librespot_playback")
                    && entry.message.contains("Unable to load key")
            }),
            "log bridge must capture librespot warnings: {entries:?}"
        );
        assert!(
            entries.iter().any(|entry| {
                entry.level == "ERROR"
                    && entry.target.contains("librespot_audio")
                    && entry.message.contains("StatusCode(403)")
            }),
            "log bridge must capture librespot errors: {entries:?}"
        );
        let shared = EngineShared {
            device_id: "test-device".into(),
            status: Mutex::new(EngineStatus::default()),
            log_sink: Arc::clone(&sink),
        };
        let detail = shared.root_log_detail().expect("root error detail");
        assert!(
            detail.contains("StatusCode(403)"),
            "root detail must skip the player skip wrapper: {detail}"
        );
    }

    #[test]
    fn sink_open_error_and_panic_return_failing_sink_and_report_error() {
        let shared = test_shared();
        let (tx, rx) = std_mpsc::channel();
        let chain = Arc::new(Mutex::new(DspChain::new(
            AudioSettings::default(),
            DSP_SAMPLE_RATE,
        )));
        let mut ready = Some(tx);
        let mut sink = finish_sink_open(Ok(Err("no device".into())), chain, &shared, &mut ready);
        let reported = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(reported.unwrap_err().contains("no device"));
        assert!(shared
            .status
            .lock()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("no device"));
        assert!(sink.start().is_err());
        assert!(sink.stop().is_ok());

        let shared = test_shared();
        let (tx, rx) = std_mpsc::channel();
        let chain = Arc::new(Mutex::new(DspChain::new(
            AudioSettings::default(),
            DSP_SAMPLE_RATE,
        )));
        let mut ready = Some(tx);
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _: Result<Box<dyn Sink>, String> = Err("never opened".into());
            panic!("coreaudio failed");
        }));
        let mut sink = finish_sink_open(panicked, chain, &shared, &mut ready);
        let reported = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(reported.unwrap_err().contains("coreaudio failed"));
        assert!(shared
            .status
            .lock()
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("coreaudio failed"));
        assert!(sink.start().is_err());
    }

    #[test]
    fn ready_is_sent_only_after_activate_and_errors_propagate() {
        use std::sync::atomic::{AtomicBool as TestAtomicBool, Ordering as TestOrdering};

        let shared = test_shared();
        let (tx, rx) = std_mpsc::channel();
        let mut ready = Some(tx);
        let activated = Arc::new(TestAtomicBool::new(false));
        let flag = Arc::clone(&activated);
        let result = signal_ready_after_activate(
            || {
                flag.store(true, TestOrdering::SeqCst);
                Ok(())
            },
            &shared,
            &mut ready,
        );
        assert!(result.is_ok());
        assert!(
            activated.load(TestOrdering::SeqCst),
            "activate runs before ready"
        );
        let sent = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(sent, Ok(()));
        assert!(ready.is_none());
        let status = shared.status.lock().unwrap();
        assert!(status.connected);
        assert_eq!(status.last_event.as_deref(), Some("engine_started"));
        drop(status);

        let shared = test_shared();
        let (tx, rx) = std_mpsc::channel();
        let mut ready = Some(tx);
        let result = signal_ready_after_activate(
            || Err("Connect device refused".into()),
            &shared,
            &mut ready,
        );
        assert!(result.is_err());
        let sent = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(
            sent.unwrap_err().contains("Connect device refused"),
            "activation error must reach the start waiter"
        );
        let status = shared.status.lock().unwrap();
        assert!(!status.connected);
        assert!(status
            .error
            .as_deref()
            .unwrap()
            .contains("Connect device refused"));
        assert_eq!(status.last_event.as_deref(), Some("unavailable"));
    }

    #[test]
    fn spirc_start_error_reports_status_and_waiter() {
        let shared = test_shared();
        let (tx, rx) = std_mpsc::channel();
        let mut ready = Some(tx);
        report_engine_start_error(
            "initialize spirc: login5 token failed".into(),
            &shared,
            &mut ready,
        );
        let sent = rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(sent.unwrap_err().contains("login5 token failed"));
        assert!(ready.is_none());
        let status = shared.status.lock().unwrap();
        assert!(!status.connected);
        assert!(status
            .error
            .as_deref()
            .unwrap()
            .contains("login5 token failed"));
        assert_eq!(status.last_event.as_deref(), Some("unavailable"));
    }

    #[test]
    fn engine_start_without_streaming_token_fails_cleanly() {
        let config = SpotifyConfig::default();
        let auth = AuthManager::new(config.clone(), Arc::new(MemorySecretStore::default()));
        let err = StreamingEngine::start(&config, &auth, &AudioSettings::default(), None)
            .err()
            .expect("start must fail without credentials");
        assert!(matches!(err, SpotifyError::NotConfigured(_)), "{err}");
        assert!(err.to_string().contains("playback credentials are missing"));
    }

    #[test]
    fn token_bridge_generation_rejects_stale_refresh_and_clear_resets_state() {
        let tokens = |tag: &str| SessionTokens {
            bearer: format!("bearer-{tag}"),
            client_token: format!("client-{tag}"),
            expires_at_ms: u64::MAX,
        };
        let bridge = EngineTokenBridge::new();
        // Simulate an installed session with the first generation.
        let stale_generation = bridge.generation.fetch_add(1, Ordering::SeqCst) + 1;
        *lock_cached_slot(&bridge.cached) = Some(tokens("old"));
        bridge.refreshing.store(true, Ordering::SeqCst);
        let old_before = bridge.lock_cached().expect("old tokens");

        // clear() changes generation, clears cache, and resets refreshing.
        bridge.clear();
        let current_generation = bridge.generation.load(Ordering::SeqCst);
        assert_ne!(stale_generation, current_generation);
        assert!(bridge.lock_cached().is_none());
        assert!(!bridge.refreshing.load(Ordering::SeqCst));

        // A stale refresh commit must not write old tokens or clear a new flag.
        assert!(!commit_refresh_for_generation(
            &bridge.cached,
            &bridge.generation,
            &bridge.refreshing,
            stale_generation,
            Some(old_before.clone()),
        ));
        assert!(bridge.lock_cached().is_none());
        bridge.refreshing.store(true, Ordering::SeqCst);
        assert!(!commit_refresh_for_generation(
            &bridge.cached,
            &bridge.generation,
            &bridge.refreshing,
            stale_generation,
            Some(old_before),
        ));
        assert!(
            bridge.refreshing.load(Ordering::SeqCst),
            "stale task must not reset the new session refresh flag"
        );
        assert!(!try_start_refresh_for_generation(
            &bridge.cached,
            &bridge.generation,
            &bridge.refreshing,
            stale_generation,
        ));

        // The current generation can start and commit a refresh.
        bridge.refreshing.store(false, Ordering::SeqCst);
        assert!(try_start_refresh_for_generation(
            &bridge.cached,
            &bridge.generation,
            &bridge.refreshing,
            current_generation,
        ));
        assert!(commit_refresh_for_generation(
            &bridge.cached,
            &bridge.generation,
            &bridge.refreshing,
            current_generation,
            Some(tokens("new")),
        ));
        assert_eq!(bridge.lock_cached(), Some(tokens("new")));
        assert!(!bridge.refreshing.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn session_token_fetch_timeout_returns_none_instead_of_hanging() {
        let tokens = SessionTokens {
            bearer: "bearer".into(),
            client_token: "client".into(),
            expires_at_ms: u64::MAX,
        };
        let slow = fetch_tokens_with_timeout(
            async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Some(tokens)
            },
            Duration::from_millis(20),
        )
        .await;
        assert!(slow.is_none(), "slow token fetch must time out");

        let fast = fetch_tokens_with_timeout(
            async {
                Some(SessionTokens {
                    bearer: "fast".into(),
                    client_token: "fast-client".into(),
                    expires_at_ms: u64::MAX,
                })
            },
            Duration::from_millis(20),
        )
        .await;
        assert!(fast.is_some(), "fast token fetch must succeed");
    }
}
