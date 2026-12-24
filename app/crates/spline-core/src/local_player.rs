//! Real local-file playback: symphonia decoding inside rodio and cpal/rodio
//! output on a dedicated audio worker thread. Errors are reported as strings
//! and never panic when no output device exists.
//!
//! The public `LocalPlayer` handle is `Send`; the non-`Send` rodio/cpal stream
//! stays on the worker thread.

use std::path::Path;

/// Playback status snapshot for the local audio worker.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalStatus {
    pub active: bool,
    pub paused: bool,
    pub progress_ms: u64,
    pub duration_ms: u64,
    pub ended: bool,
    pub error: Option<String>,
}

#[cfg(feature = "local-audio")]
mod imp {
    use std::fs::File;
    use std::io::BufReader;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink};

    use super::LocalStatus;

    type PlayReply = (
        Sender<Result<LocalStatus, String>>,
        Result<LocalStatus, String>,
    );
    type SeekReply = (Sender<Result<(), String>>, Result<(), String>);

    enum Command {
        Play {
            path: PathBuf,
            duration_ms: u64,
            gain: f32,
            reply: Sender<Result<LocalStatus, String>>,
        },
        Pause {
            reply: Sender<()>,
        },
        Resume {
            reply: Sender<()>,
        },
        Seek {
            ms: u64,
            reply: Sender<Result<(), String>>,
        },
        SetGain(f32),
        Stop {
            reply: Sender<()>,
        },
        Shutdown,
    }

    struct Worker {
        stream: Option<OutputStream>,
        sink: Option<Sink>,
        gain: f32,
        status: Arc<Mutex<LocalStatus>>,
    }

    impl Worker {
        fn new(status: Arc<Mutex<LocalStatus>>) -> Self {
            Self {
                stream: None,
                sink: None,
                gain: 1.0,
                status,
            }
        }

        fn publish(&self) {
            if let Ok(mut st) = self.status.lock() {
                if let Some(sink) = &self.sink {
                    let pos = sink.get_pos().as_millis() as u64;
                    if st.duration_ms > 0 {
                        st.progress_ms = pos.min(st.duration_ms);
                    } else {
                        st.progress_ms = pos;
                    }
                    st.paused = sink.is_paused();
                    if sink.empty() && !sink.is_paused() && st.duration_ms > 0 {
                        st.progress_ms = st.duration_ms;
                        st.ended = true;
                        st.paused = true;
                    }
                }
            }
        }

        fn stop_sink(&mut self) {
            if let Some(sink) = self.sink.take() {
                sink.stop();
            }
            if let Ok(mut st) = self.status.lock() {
                st.active = false;
                st.paused = true;
                st.ended = false;
            }
        }

        fn play(
            &mut self,
            path: &Path,
            duration_ms: u64,
            gain: f32,
        ) -> Result<LocalStatus, String> {
            let file = File::open(path)
                .map_err(|err| format!("Could not open local file {}: {err}", path.display()))?;
            let decoder = Decoder::new(BufReader::new(file))
                .map_err(|err| format!("Unsupported or unreadable local audio file: {err}"))?;
            if self.stream.is_none() {
                match OutputStreamBuilder::open_default_stream() {
                    Ok(mut stream) => {
                        stream.log_on_drop(false);
                        self.stream = Some(stream);
                    }
                    Err(err) => {
                        let msg = format!("No audio output device: {err}");
                        if let Ok(mut st) = self.status.lock() {
                            st.active = false;
                            st.error = Some(msg.clone());
                        }
                        return Err(msg);
                    }
                }
            }
            self.stop_sink();
            let Some(stream) = self.stream.as_ref() else {
                return Err("No audio output stream".into());
            };
            let sink = Sink::connect_new(stream.mixer());
            sink.set_volume(gain);
            sink.append(decoder);
            sink.play();
            self.gain = gain;
            let status = LocalStatus {
                active: true,
                paused: false,
                progress_ms: 0,
                duration_ms,
                ended: false,
                error: None,
            };
            self.sink = Some(sink);
            if let Ok(mut st) = self.status.lock() {
                *st = status.clone();
            }
            Ok(status)
        }
    }

    fn worker_loop(rx: Receiver<Command>, status: Arc<Mutex<LocalStatus>>) {
        let mut worker = Worker::new(status);
        loop {
            let mut play_reply: Option<PlayReply> = None;
            let mut seek_reply: Option<SeekReply> = None;
            let mut control_reply: Option<Sender<()>> = None;
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(Command::Play {
                    path,
                    duration_ms,
                    gain,
                    reply,
                }) => {
                    let result = worker.play(&path, duration_ms, gain);
                    if let Ok(mut st) = worker.status.lock() {
                        if let Err(err) = &result {
                            st.error = Some(err.clone());
                        }
                    }
                    play_reply = Some((reply, result));
                }
                Ok(Command::Pause { reply }) => {
                    if let Some(sink) = &worker.sink {
                        sink.pause();
                    }
                    if let Ok(mut st) = worker.status.lock() {
                        st.paused = true;
                    }
                    control_reply = Some(reply);
                }
                Ok(Command::Resume { reply }) => {
                    if let Some(sink) = &worker.sink {
                        sink.play();
                    }
                    if let Ok(mut st) = worker.status.lock() {
                        st.paused = false;
                        st.ended = false;
                    }
                    control_reply = Some(reply);
                }
                Ok(Command::Seek { ms, reply }) => {
                    let result = match &worker.sink {
                        Some(sink) => sink
                            .try_seek(Duration::from_millis(ms))
                            .map_err(|err| format!("Could not seek local file: {err}")),
                        None => Err("No local file is playing".into()),
                    };
                    if result.is_ok() {
                        if let Ok(mut st) = worker.status.lock() {
                            let dur = st.duration_ms;
                            st.progress_ms = if dur > 0 { ms.min(dur) } else { ms };
                            st.ended = false;
                        }
                    }
                    seek_reply = Some((reply, result));
                }
                Ok(Command::SetGain(gain)) => {
                    worker.gain = gain;
                    if let Some(sink) = &worker.sink {
                        sink.set_volume(gain);
                    }
                }
                Ok(Command::Stop { reply }) => {
                    worker.stop_sink();
                    control_reply = Some(reply);
                }
                Ok(Command::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            // Publish before acknowledging so callers read the settled state.
            worker.publish();
            if let Some((reply, result)) = play_reply {
                let _ = reply.send(result);
            }
            if let Some((reply, result)) = seek_reply {
                let _ = reply.send(result);
            }
            if let Some(reply) = control_reply {
                let _ = reply.send(());
            }
        }
        worker.stop_sink();
    }

    /// Owns a background audio worker and its status snapshot.
    pub struct LocalPlayer {
        tx: Sender<Command>,
        status: Arc<Mutex<LocalStatus>>,
        join: Option<JoinHandle<()>>,
    }

    impl Default for LocalPlayer {
        fn default() -> Self {
            Self::new()
        }
    }

    impl LocalPlayer {
        const CONTROL_TIMEOUT: Duration = Duration::from_secs(1);

        #[must_use]
        pub fn new() -> Self {
            let (tx, rx) = mpsc::channel();
            let status = Arc::new(Mutex::new(LocalStatus::default()));
            let thread_status = Arc::clone(&status);
            let join = std::thread::Builder::new()
                .name("spline-local-audio".into())
                .spawn(move || worker_loop(rx, thread_status))
                .ok();
            Self { tx, status, join }
        }

        /// Start playing `path` with an optional known duration in milliseconds.
        pub fn play(
            &self,
            path: &Path,
            duration_ms: u64,
            volume: f64,
            muted: bool,
        ) -> Result<(), String> {
            let gain = if muted { 0.0 } else { volume.clamp(0.0, 1.0) } as f32;
            let (reply, receiver) = mpsc::channel();
            let result = match self.tx.send(Command::Play {
                path: path.to_path_buf(),
                duration_ms,
                gain,
                reply,
            }) {
                Ok(()) => match receiver.recv_timeout(Duration::from_secs(5)) {
                    Ok(Ok(_)) => Ok(()),
                    Ok(Err(err)) => Err(err),
                    Err(_) => Err("Local audio worker did not respond".into()),
                },
                Err(_) => Err("Local audio worker is not running".to_string()),
            };
            if let Err(err) = &result {
                if let Ok(mut st) = self.status.lock() {
                    st.active = false;
                    st.error = Some(err.clone());
                }
            }
            result
        }

        pub fn pause(&self) {
            if let Ok(mut st) = self.status.lock() {
                st.paused = true;
            }
            let (reply, receiver) = mpsc::channel();
            if self.tx.send(Command::Pause { reply }).is_ok() {
                let _ = receiver.recv_timeout(Self::CONTROL_TIMEOUT);
            }
        }

        pub fn resume(&self) {
            if let Ok(mut st) = self.status.lock() {
                st.paused = false;
                st.ended = false;
            }
            let (reply, receiver) = mpsc::channel();
            if self.tx.send(Command::Resume { reply }).is_ok() {
                let _ = receiver.recv_timeout(Self::CONTROL_TIMEOUT);
            }
        }

        pub fn seek(&self, ms: u64) -> Result<(), String> {
            let (reply, receiver) = mpsc::channel();
            self.tx
                .send(Command::Seek { ms, reply })
                .map_err(|_| "Local audio worker is not running".to_string())?;
            receiver
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| "Local audio worker did not respond".to_string())?
        }

        pub fn set_gain(&self, volume: f64, muted: bool) {
            let gain = if muted { 0.0 } else { volume.clamp(0.0, 1.0) } as f32;
            let _ = self.tx.send(Command::SetGain(gain));
        }

        pub fn stop(&self) {
            if let Ok(mut st) = self.status.lock() {
                st.active = false;
                st.paused = true;
                st.ended = false;
            }
            let (reply, receiver) = mpsc::channel();
            if self.tx.send(Command::Stop { reply }).is_ok() {
                let _ = receiver.recv_timeout(Self::CONTROL_TIMEOUT);
            }
        }

        #[must_use]
        pub fn status(&self) -> LocalStatus {
            self.status.lock().map_or_default(|st| st.clone())
        }

        /// Decode-check a file without opening an audio device.
        pub fn validate_file(path: &Path) -> Result<(), String> {
            let file = File::open(path)
                .map_err(|err| format!("Could not open local file {}: {err}", path.display()))?;
            let _decoder = Decoder::new(BufReader::new(file))
                .map_err(|err| format!("Unsupported or unreadable local audio file: {err}"))?;
            Ok(())
        }
    }

    impl Drop for LocalPlayer {
        fn drop(&mut self) {
            let _ = self.tx.send(Command::Shutdown);
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }
}

#[cfg(not(feature = "local-audio"))]
mod imp {
    use std::path::Path;

    use super::LocalStatus;

    /// Stub local player used when the `local-audio` feature is disabled.
    pub struct LocalPlayer;

    impl Default for LocalPlayer {
        fn default() -> Self {
            Self::new()
        }
    }

    impl LocalPlayer {
        #[must_use]
        pub fn new() -> Self {
            Self
        }

        pub fn play(
            &self,
            _path: &Path,
            _duration_ms: u64,
            _volume: f64,
            _muted: bool,
        ) -> Result<(), String> {
            Err("Local audio playback is not enabled in this build".into())
        }

        pub fn pause(&self) {}

        pub fn resume(&self) {}

        pub fn seek(&self, _ms: u64) -> Result<(), String> {
            Err("Local audio playback is not enabled in this build".into())
        }

        pub fn set_gain(&self, _volume: f64, _muted: bool) {}

        pub fn stop(&self) {}

        #[must_use]
        pub fn status(&self) -> LocalStatus {
            LocalStatus::default()
        }

        pub fn validate_file(_path: &Path) -> Result<(), String> {
            Err("Local audio playback is not enabled in this build".into())
        }
    }
}

pub use imp::LocalPlayer;

/// Decode-check a local file with the configured local-audio backend.
pub fn validate_local_file(path: &Path) -> Result<(), String> {
    LocalPlayer::validate_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_status_is_idle() {
        let st = LocalStatus::default();
        assert!(!st.active);
        assert!(!st.paused);
        assert_eq!(st.progress_ms, 0);
        assert_eq!(st.duration_ms, 0);
        assert!(st.error.is_none());
    }

    #[test]
    fn missing_file_is_an_error() {
        let missing = std::env::temp_dir().join("spline-no-such-audio-file.mp3");
        let _ = std::fs::remove_file(&missing);
        assert!(validate_local_file(&missing).is_err());
    }

    #[test]
    fn player_creation_does_not_panic_without_device() {
        let player = LocalPlayer::new();
        let st = player.status();
        assert!(!st.active);
        player.stop();
        assert!(!player.status().active);
    }

    #[cfg(feature = "local-audio")]
    #[test]
    fn control_operations_update_status_synchronously() {
        let player = LocalPlayer::new();
        player.pause();
        assert!(player.status().paused);
        player.resume();
        assert!(!player.status().paused);
        player.stop();
        let st = player.status();
        assert!(!st.active);
        assert!(st.paused);
    }
}
