//! Integrated Spotify Connect player using librespot (forked 0.8.1 crates).
//! Audio streams through rodio/cpal. Playback also appears as a Connect device
//! that Spotify clients can control remotely.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use librespot_connect::{ConnectConfig, Spirc};
use librespot_core::authentication::Credentials;
use librespot_core::cache::Cache;
use librespot_core::config::{DeviceType, SessionConfig};
use librespot_core::Session;
use librespot_playback::audio_backend::{self, Sink, SinkResult};
use librespot_playback::config::{AudioFormat, Bitrate, PlayerConfig};
use librespot_playback::convert::Converter;
use librespot_playback::decoder::AudioPacket;
use librespot_playback::mixer::softmixer::SoftMixer;
use librespot_playback::mixer::{Mixer, MixerConfig};
use librespot_playback::player::{self, Player};
use tokio::sync::mpsc as tokio_mpsc;

use crate::dsp::{DspChain, DSP_SAMPLE_RATE};
use crate::models::AudioSettings;
use crate::spotify::auth::AuthManager;
use crate::spotify::config::SpotifyConfig;
use crate::spotify::error::{SpotifyError, SpotifyResult};

/// Audio cache size limit (5 GiB) for the librespot encrypted audio cache.
const AUDIO_CACHE_LIMIT_BYTES: u64 = 5 * 1024 * 1024 * 1024;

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

/// Snapshot updated from librespot player events.
#[derive(Clone, Debug, Default)]
pub struct EngineStatus {
    pub connected: bool,
    pub error: Option<String>,
    pub track_uri: Option<String>,
    pub paused: bool,
    pub position_ms: u64,
    pub volume: Option<u16>,
    pub last_event: Option<String>,
    pub seq: u64,
}

/// Shared state between the worker thread and the backend.
#[derive(Debug, Default)]
pub struct EngineShared {
    pub device_id: String,
    pub status: Mutex<EngineStatus>,
}

enum EngineCommand {
    Shutdown,
}

/// Handle to the background librespot streaming player.
pub struct StreamingEngine {
    shared: Arc<EngineShared>,
    dsp: Arc<Mutex<DspChain>>,
    commands: tokio_mpsc::UnboundedSender<EngineCommand>,
    join: Option<JoinHandle<()>>,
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
        let access_token = auth.access_token()?;
        let settings = settings.validated();
        let session_config = SessionConfig::default();
        let device_id = session_config.device_id.clone();
        let device_name = config.device_name.clone();
        let dsp = Arc::new(Mutex::new(DspChain::new(settings.clone(), DSP_SAMPLE_RATE)));
        let dsp_worker = Arc::clone(&dsp);
        let shared = Arc::new(EngineShared {
            device_id: device_id.clone(),
            status: Mutex::new(EngineStatus::default()),
        });
        let shared_worker = Arc::clone(&shared);
        let (commands, mut command_rx) = tokio_mpsc::unbounded_channel();
        let (ready_tx, ready_rx) = std_mpsc::channel::<Result<(), String>>();
        let seq = Arc::new(AtomicU64::new(0));
        let seq_worker = Arc::clone(&seq);
        let join = std::thread::Builder::new()
            .name("spline-spotify-engine".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        let _ = ready_tx.send(Err(format!("tokio runtime: {err}")));
                        return;
                    }
                };
                runtime.block_on(async move {
                    let result = start_inner(
                        session_config,
                        device_name,
                        access_token,
                        Arc::clone(&shared_worker),
                        Arc::clone(&seq_worker),
                        settings,
                        cache_dir,
                        dsp_worker,
                    )
                    .await;
                    match result {
                        Ok((spirc, spirc_task, _player)) => {
                            if let Ok(mut status) = shared_worker.status.lock() {
                                status.connected = true;
                            }
                            let _ = ready_tx.send(Ok(()));
                            tokio::spawn(spirc_task);
                            if command_rx.recv().await.is_some() {
                                let _ = spirc.shutdown();
                            }
                        }
                        Err(err) => {
                            if let Ok(mut status) = shared_worker.status.lock() {
                                status.error = Some(err.clone());
                            }
                            let _ = ready_tx.send(Err(err));
                        }
                    }
                });
            })
            .map_err(|e| SpotifyError::Playback(format!("spawn engine thread: {e}")))?;
        match ready_rx.recv_timeout(Duration::from_secs(12)) {
            Ok(Ok(())) => Ok(Self {
                shared,
                dsp,
                commands,
                join: Some(join),
            }),
            Ok(Err(err)) => Err(SpotifyError::Playback(err)),
            Err(_) => Err(SpotifyError::Playback(
                "timed out starting the integrated Spotify player".into(),
            )),
        }
    }

    #[must_use]
    pub fn device_id(&self) -> &str {
        &self.shared.device_id
    }

    #[must_use]
    pub fn status(&self) -> EngineStatus {
        self.shared
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    /// Apply new DSP settings to the running player without restarting.
    pub fn set_audio_settings(&mut self, settings: AudioSettings) {
        if let Ok(mut chain) = self.dsp.lock() {
            chain.update_settings(settings);
        }
    }

    pub fn shutdown(&mut self) {
        let _ = self.commands.send(EngineCommand::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for StreamingEngine {
    fn drop(&mut self) {
        let _ = self.commands.send(EngineCommand::Shutdown);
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
) -> Result<
    (
        Spirc,
        impl std::future::Future<Output = ()> + Send + 'static,
        Arc<Player>,
    ),
    String,
> {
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
    let backend = audio_backend::find(None).ok_or_else(|| {
        "no librespot audio backend is compiled (enable the streaming feature)".to_string()
    })?;
    let player_config = PlayerConfig {
        bitrate: Bitrate::default(),
        gapless: settings.gapless,
        normalisation: false,
        position_update_interval: Some(Duration::from_millis(1000)),
        ..Default::default()
    };
    let player = Player::new(
        player_config,
        session.clone(),
        mixer.get_soft_volume(),
        move || -> Box<dyn Sink> {
            let inner = backend(None, AudioFormat::default());
            Box::new(DspSink {
                inner,
                chain: Arc::clone(&dsp),
            })
        },
    );
    spawn_event_task(player.clone(), Arc::clone(&shared), seq);
    let connect_config = ConnectConfig {
        name: device_name,
        device_type: DeviceType::Computer,
        initial_volume,
        is_group: false,
        disable_volume: false,
        volume_steps: 64,
        emit_set_queue_events: false,
    };
    let (spirc, spirc_task) =
        Spirc::new(connect_config, session, credentials, player.clone(), mixer)
            .await
            .map_err(|e| format!("initialize spirc: {e}"))?;
    Ok((spirc, spirc_task, player))
}

fn spawn_event_task(player: Arc<Player>, shared: Arc<EngineShared>, seq: Arc<AtomicU64>) {
    let mut channel = player.get_player_event_channel();
    tokio::spawn(async move {
        while let Some(event) = channel.recv().await {
            let next_seq = seq.fetch_add(1, Ordering::SeqCst) + 1;
            if let Ok(mut status) = shared.status.lock() {
                status.seq = next_seq;
                match event {
                    player::PlayerEvent::Playing {
                        track_id,
                        position_ms,
                        ..
                    } => {
                        status.connected = true;
                        status.paused = false;
                        status.track_uri = Some(track_id.to_uri());
                        status.position_ms = u64::from(position_ms);
                        status.last_event = Some("playing".into());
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
                    }
                    player::PlayerEvent::Loading {
                        track_id,
                        position_ms,
                        ..
                    } => {
                        status.track_uri = Some(track_id.to_uri());
                        status.position_ms = u64::from(position_ms);
                        status.last_event = Some("loading".into());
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
                    }
                    player::PlayerEvent::TrackChanged { audio_item } => {
                        status.track_uri = Some(audio_item.track_id.to_uri());
                        status.last_event = Some("track_changed".into());
                    }
                    player::PlayerEvent::VolumeChanged { volume } => {
                        status.volume = Some(volume);
                        status.last_event = Some("volume".into());
                    }
                    player::PlayerEvent::SessionConnected { .. } => {
                        status.connected = true;
                        status.last_event = Some("session_connected".into());
                    }
                    player::PlayerEvent::SessionDisconnected { .. } => {
                        status.connected = false;
                        status.last_event = Some("session_disconnected".into());
                    }
                    player::PlayerEvent::Stopped { .. } => {
                        status.paused = true;
                        status.last_event = Some("stopped".into());
                    }
                    player::PlayerEvent::EndOfTrack { .. } => {
                        status.last_event = Some("end_of_track".into());
                    }
                    player::PlayerEvent::Unavailable { .. } => {
                        status.paused = true;
                        status.last_event = Some("unavailable".into());
                    }
                    _ => {}
                }
            }
        }
    });
}
