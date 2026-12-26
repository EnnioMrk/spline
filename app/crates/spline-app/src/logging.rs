//! Persistent file logging for Spline.
//!
//! `Spline.app` starts from Finder without a terminal, so stderr is lost.
//! This module installs one global `tracing` subscriber that writes every
//! event to BOTH stderr and a rotating log file. Core tracing events are
//! captured when the core emits them through `tracing` or `log`.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use tracing::field::{Field, Visit};
use tracing::Level;
use tracing_subscriber::fmt::format::FmtSpan;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::{Context as TracingContext, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

/// Rotate or truncate the active log at 2 MB.
pub const LOG_ROTATE_BYTES: u64 = 2 * 1024 * 1024;
/// Maximum bytes copied by "Copy recent log".
pub const RECENT_LOG_BYTES: usize = 64 * 1024;

/// Platform family for log path selection. Pure helper input for tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogTarget {
    MacOs,
    Linux,
    Windows,
}

/// Resolve the log path for a platform from environment values.
#[must_use]
pub fn resolve_log_path(
    target: LogTarget,
    home: Option<&str>,
    xdg_state_home: Option<&str>,
    local_appdata: Option<&str>,
    fallback_dir: &Path,
) -> PathBuf {
    fn non_empty(value: Option<&str>) -> Option<&str> {
        value.map(str::trim).filter(|v| !v.is_empty())
    }
    match target {
        LogTarget::MacOs => {
            if let Some(home) = non_empty(home) {
                PathBuf::from(home)
                    .join("Library")
                    .join("Logs")
                    .join("Spline")
                    .join("spline.log")
            } else {
                fallback_dir.join("Spline").join("spline.log")
            }
        }
        LogTarget::Linux => {
            if let Some(state) = non_empty(xdg_state_home) {
                PathBuf::from(state).join("Spline").join("spline.log")
            } else if let Some(home) = non_empty(home) {
                PathBuf::from(home)
                    .join(".local")
                    .join("state")
                    .join("Spline")
                    .join("spline.log")
            } else {
                fallback_dir.join("Spline").join("spline.log")
            }
        }
        LogTarget::Windows => {
            if let Some(local) = non_empty(local_appdata) {
                PathBuf::from(local)
                    .join("Spline")
                    .join("logs")
                    .join("spline.log")
            } else if let Some(home) = non_empty(home) {
                PathBuf::from(home)
                    .join("AppData")
                    .join("Local")
                    .join("Spline")
                    .join("logs")
                    .join("spline.log")
            } else {
                fallback_dir.join("Spline").join("logs").join("spline.log")
            }
        }
    }
}

fn current_target() -> LogTarget {
    if cfg!(target_os = "macos") {
        LogTarget::MacOs
    } else if cfg!(target_os = "windows") {
        LogTarget::Windows
    } else {
        LogTarget::Linux
    }
}

/// Active log file path for this process.
///
/// `SPLINE_LOG_FILE` overrides the platform default for tests or custom runs.
#[must_use]
pub fn log_file_path() -> PathBuf {
    if let Ok(path) = std::env::var("SPLINE_LOG_FILE") {
        let path = path.trim();
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }
    resolve_log_path(
        current_target(),
        std::env::var("HOME").ok().as_deref(),
        std::env::var("XDG_STATE_HOME").ok().as_deref(),
        std::env::var("LOCALAPPDATA").ok().as_deref(),
        &std::env::temp_dir(),
    )
}

/// Folder that contains the active log file.
#[must_use]
pub fn log_dir_path() -> PathBuf {
    let path = log_file_path();
    path.parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// Path for the previous rotated log (`spline.log.1`).
#[must_use]
pub fn rotated_log_path(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".1");
    PathBuf::from(os)
}

/// True when writing `incoming_len` more bytes should rotate first.
/// A single oversized line still writes to an empty file once.
#[must_use]
pub fn should_rotate_log(current_size: u64, incoming_len: usize) -> bool {
    current_size > 0 && current_size.saturating_add(incoming_len as u64) > LOG_ROTATE_BYTES
}

/// Rotate `path` to `path.1`. An existing `.1` is replaced. If rename fails,
/// truncate the active file so it cannot grow without limit.
pub fn rotate_log_file(path: &Path) -> io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let rotated = rotated_log_path(path);
    match fs::remove_file(&rotated) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    match fs::rename(path, &rotated) {
        Ok(()) => Ok(()),
        Err(err) => {
            if let Ok(file) = OpenOptions::new().write(true).truncate(true).open(path) {
                drop(file);
            }
            Err(err)
        }
    }
}

fn tail_file(path: &Path, max_bytes: usize) -> Vec<u8> {
    if max_bytes == 0 {
        return Vec::new();
    }
    let Ok(mut file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(meta) = file.metadata() else {
        return Vec::new();
    };
    let len = meta.len();
    let take = len.min(max_bytes as u64);
    if file.seek(SeekFrom::End(-(take as i64))).is_err() {
        return Vec::new();
    }
    let mut buf = vec![0_u8; take as usize];
    if file.read_exact(&mut buf).is_err() {
        return Vec::new();
    }
    buf
}

/// Read the newest `max_bytes` from the active log, then from `spline.log.1`
/// when the active log is shorter. Lossy UTF-8 is fine for diagnostics.
#[must_use]
pub fn recent_log_text_from_path(path: &Path, max_bytes: usize) -> String {
    let current = tail_file(path, max_bytes);
    let mut out = if current.len() >= max_bytes {
        current
    } else {
        let rotated = tail_file(&rotated_log_path(path), max_bytes - current.len());
        let mut combined = rotated;
        combined.extend_from_slice(&current);
        combined
    };
    if out.len() > max_bytes {
        let start = out.len() - max_bytes;
        out.drain(..start);
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Copy of the recent log for the Settings diagnostics button.
#[must_use]
pub fn recent_log_text() -> String {
    recent_log_text_from_path(&log_file_path(), RECENT_LOG_BYTES)
}

struct LogState {
    path: PathBuf,
    file: Option<File>,
    written: u64,
}

impl LogState {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            file: None,
            written: 0,
        }
    }

    fn open_append(&mut self, rotate_at_start: bool) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if rotate_at_start {
            if let Ok(meta) = fs::metadata(&self.path) {
                if meta.len() >= LOG_ROTATE_BYTES {
                    let _ = rotate_log_file(&self.path);
                }
            }
        }
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok();
        self.written = fs::metadata(&self.path).map_or(0, |meta| meta.len());
        self.file = file;
    }

    fn ensure_open(&mut self) {
        if self.file.is_none() {
            self.open_append(true);
        }
    }

    fn rotate(&mut self) {
        self.file = None;
        if rotate_log_file(&self.path).is_err() {
            // Rename failed (for example a locked destination). Truncate to
            // enforce the size cap even without the `.1` backup.
            if let Ok(file) = OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&self.path)
            {
                drop(file);
            }
        }
        self.open_append(false);
        self.written = fs::metadata(&self.path).map_or(0, |meta| meta.len());
    }

    fn write_line(&mut self, line: &[u8]) {
        self.ensure_open();
        if should_rotate_log(self.written, line.len()) {
            self.rotate();
        }
        if let Some(file) = self.file.as_mut() {
            if file.write_all(line).is_ok() {
                self.written = self.written.saturating_add(line.len() as u64);
            } else {
                self.file = None;
            }
        }
    }
}

struct LogSink {
    state: Arc<Mutex<LogState>>,
}

impl LogSink {
    fn new(path: PathBuf) -> Self {
        Self {
            state: Arc::new(Mutex::new(LogState::new(path))),
        }
    }

    fn write_line(&self, line: &[u8]) {
        let mut stderr = io::stderr().lock();
        let _ = stderr.write_all(line);
        let _ = stderr.flush();
        drop(stderr);
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.write_line(line);
    }
}

/// Line-buffered writer for the tracing formatter.
pub struct LogLineWriter {
    sink: Arc<LogSinkInner>,
    buf: Vec<u8>,
}

struct LogSinkInner {
    sink: LogSink,
}

impl Write for LogLineWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        for &byte in buf {
            self.buf.push(byte);
            if byte == b'\n' {
                self.flush_line();
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_line();
        Ok(())
    }
}

impl LogLineWriter {
    fn flush_line(&mut self) {
        if !self.buf.is_empty() {
            self.sink.sink.write_line(&self.buf);
            self.buf.clear();
        }
    }
}

impl Drop for LogLineWriter {
    fn drop(&mut self) {
        self.flush_line();
    }
}

/// Shared `MakeWriter` that mirrors each formatted tracing line to stderr and
/// the rotating log file.
#[derive(Clone)]
pub struct LogMakeWriter {
    inner: Arc<LogSinkInner>,
}

impl LogMakeWriter {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            inner: Arc::new(LogSinkInner {
                sink: LogSink::new(path),
            }),
        }
    }
}

impl<'a> MakeWriter<'a> for LogMakeWriter {
    type Writer = LogLineWriter;

    fn make_writer(&'a self) -> Self::Writer {
        LogLineWriter {
            sink: Arc::clone(&self.inner),
            buf: Vec::with_capacity(256),
        }
    }
}

/// One captured WARN or ERROR event for playback diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
struct CapturedEvent {
    seq: u64,
    level: &'static str,
    target: String,
    message: String,
}

/// Bounded buffer of recent WARN/ERROR events from core and librespot.
#[derive(Default)]
struct CaptureState {
    next_seq: u64,
    entries: VecDeque<CapturedEvent>,
}

impl CaptureState {
    fn push(&mut self, level: &'static str, target: String, message: String) {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.entries.push_back(CapturedEvent {
            seq: self.next_seq,
            level,
            target,
            message,
        });
        while self.entries.len() > 128 {
            self.entries.pop_front();
        }
    }
}

static CAPTURE_STATE: OnceLock<Arc<Mutex<CaptureState>>> = OnceLock::new();

fn capture_state() -> Arc<Mutex<CaptureState>> {
    Arc::clone(CAPTURE_STATE.get_or_init(|| Arc::new(Mutex::new(CaptureState::default()))))
}

/// Monotonic marker for events captured after the current point.
#[must_use]
pub fn log_mark() -> u64 {
    capture_state().lock().map_or(0, |state| state.next_seq)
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
    const MAX: usize = 500;
    if trimmed.chars().count() > MAX {
        let mut cut: String = trimmed.chars().take(MAX).collect();
        cut.push_str("...");
        cut
    } else {
        trimmed.to_string()
    }
}

fn select_error_detail(
    entries: &VecDeque<CapturedEvent>,
    after_seq: u64,
) -> Option<&CapturedEvent> {
    let recent: Vec<&CapturedEvent> = entries
        .iter()
        .filter(|entry| entry.seq > after_seq)
        .collect();
    let not_skip_wrapper = |entry: &&CapturedEvent| {
        !entry
            .message
            .contains("Skipping to next track, unable to load track")
    };
    recent
        .iter()
        .rev()
        .find(|entry| entry.level == "ERROR" && not_skip_wrapper(entry))
        .copied()
        .or_else(|| {
            recent
                .iter()
                .rev()
                .find(|entry| entry.level == "WARN")
                .copied()
        })
        .or_else(|| {
            recent
                .iter()
                .rev()
                .find(|entry| entry.level == "ERROR" && !entry.message.trim().is_empty())
                .copied()
        })
}

fn detail_text(entry: &CapturedEvent) -> String {
    if entry.target.is_empty() || entry.target == "log" {
        format!("{}: {}", entry.level, entry.message)
    } else {
        format!("{} {}: {}", entry.level, entry.target, entry.message)
    }
}

/// Most useful recent WARN/ERROR detail recorded after `after_seq`.
/// Mirrors core's root-error selection because the app installs the global
/// subscriber first and owns the process-wide capture.
#[must_use]
pub fn engine_error_detail_since(after_seq: u64) -> Option<String> {
    let state = capture_state();
    let guard = state.lock().unwrap_or_else(PoisonError::into_inner);
    select_error_detail(&guard.entries, after_seq).map(detail_text)
}

fn last_error_source_from(entries: &VecDeque<CapturedEvent>) -> Option<String> {
    let entry = entries
        .iter()
        .rev()
        .find(|entry| {
            entry.level == "ERROR"
                && !entry
                    .message
                    .contains("Skipping to next track, unable to load track")
        })
        .or_else(|| entries.iter().rev().find(|entry| entry.level == "ERROR"))
        .or_else(|| entries.iter().rev().find(|entry| entry.level == "WARN"))?;
    if entry.target.is_empty() || entry.target == "log" {
        Some(entry.level.to_string())
    } else {
        Some(format!("{} ({})", entry.target, entry.level))
    }
}

/// Target and level of the most useful recent WARN/ERROR log event.
#[must_use]
pub fn last_error_source() -> Option<String> {
    let state = capture_state();
    let guard = state.lock().unwrap_or_else(PoisonError::into_inner);
    last_error_source_from(&guard.entries)
}

/// Find a known Spotify host inside an error or log message.
#[must_use]
pub(crate) fn spotify_host_in_text(text: &str) -> Option<String> {
    const HOSTS: [&str; 7] = [
        "guc-spclient.spotify.com",
        "api-partner.spotify.com",
        "spclient.wg.spotify.com",
        "accounts.spotify.com",
        "api.spotify.com",
        "open.spotify.com",
        "spotifycdn.com",
    ];
    let lower = text.to_ascii_lowercase();
    HOSTS
        .iter()
        .find(|host| lower.contains(**host))
        .map(|host| (*host).to_string())
}

/// Host named by the most recent captured error that includes one.
#[must_use]
pub fn last_error_host() -> Option<String> {
    let state = capture_state();
    let guard = state.lock().unwrap_or_else(PoisonError::into_inner);
    guard
        .entries
        .iter()
        .rev()
        .find_map(|entry| spotify_host_in_text(&entry.message))
}

#[derive(Default)]
struct EventVisitor {
    message: String,
    target: String,
}

impl Visit for EventVisitor {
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
    state: Arc<Mutex<CaptureState>>,
}

impl<S: tracing::Subscriber> Layer<S> for CaptureLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: TracingContext<'_, S>) {
        let level = match *event.metadata().level() {
            Level::ERROR => "ERROR",
            Level::WARN => "WARN",
            _ => return,
        };
        let metadata = event.metadata();
        let mut visitor = EventVisitor::default();
        event.record(&mut visitor);
        let target = if metadata.target() == "log" && !visitor.target.is_empty() {
            visitor.target
        } else {
            metadata.target().to_string()
        };
        if !(target.starts_with("librespot")
            || target.starts_with("spline_core")
            || target.starts_with("spline"))
        {
            return;
        }
        let message = sanitize_log_message(&visitor.message);
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        guard.push(level, target, message);
    }
}

/// Install the global tracing subscriber. Returns the log path for startup
/// diagnostics. A second call in the same process is a no-op after `try_init`
/// fails; the first subscriber stays active.
pub fn init_logging() -> PathBuf {
    let path = log_file_path();
    let filter = EnvFilter::try_from_env("SPLINE_LOG")
        .unwrap_or_else(|_| EnvFilter::new("info,spline_core=debug"));
    let writer = LogMakeWriter::new(path.clone());
    let subscriber = tracing_subscriber::registry()
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(writer)
                .with_ansi(false)
                .with_target(true)
                .with_span_events(FmtSpan::NONE),
        )
        .with(CaptureLayer {
            state: capture_state(),
        });
    if let Err(err) = subscriber.try_init() {
        eprintln!(
            "spline: could not install file logger at {}: {err}",
            path.display()
        );
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        std::env::temp_dir().join(format!(
            "spline-log-test-{}-{name}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn log_paths_cover_macos_linux_and_windows() {
        let fallback = Path::new("/fallback");
        assert_eq!(
            resolve_log_path(LogTarget::MacOs, Some("/Users/alex"), None, None, fallback),
            PathBuf::from("/Users/alex/Library/Logs/Spline/spline.log")
        );
        assert_eq!(
            resolve_log_path(
                LogTarget::Linux,
                Some("/home/alex"),
                Some("/state"),
                None,
                fallback
            ),
            PathBuf::from("/state/Spline/spline.log")
        );
        assert_eq!(
            resolve_log_path(LogTarget::Linux, Some("/home/alex"), None, None, fallback),
            PathBuf::from("/home/alex/.local/state/Spline/spline.log")
        );
        assert_eq!(
            resolve_log_path(
                LogTarget::Windows,
                Some("/home/alex"),
                None,
                Some("/local-data"),
                fallback
            ),
            PathBuf::from("/local-data/Spline/logs/spline.log")
        );
        assert_eq!(
            resolve_log_path(LogTarget::Windows, Some("/home/alex"), None, None, fallback),
            PathBuf::from("/home/alex/AppData/Local/Spline/logs/spline.log")
        );
        assert_eq!(
            resolve_log_path(LogTarget::MacOs, None, None, None, fallback),
            PathBuf::from("/fallback/Spline/spline.log")
        );
        assert_eq!(
            resolve_log_path(LogTarget::Windows, None, None, None, fallback),
            PathBuf::from("/fallback/Spline/logs/spline.log")
        );
        // Empty or whitespace environment values use the fallback.
        assert_eq!(
            resolve_log_path(LogTarget::MacOs, Some("  "), None, None, fallback),
            PathBuf::from("/fallback/Spline/spline.log")
        );
    }

    #[test]
    fn log_rotation_threshold_and_backup_path() {
        let path = Path::new("/tmp/logs/spline.log");
        assert_eq!(
            rotated_log_path(path),
            PathBuf::from("/tmp/logs/spline.log.1")
        );
        assert!(!should_rotate_log(0, 500));
        assert!(!should_rotate_log(100, 100));
        assert!(should_rotate_log(LOG_ROTATE_BYTES, 1));
        assert!(should_rotate_log(LOG_ROTATE_BYTES - 10, 20));
    }

    #[test]
    fn rotate_log_file_moves_current_to_backup_and_keeps_data() {
        let dir = temp_dir("rotate");
        fs::create_dir_all(&dir).expect("test dir");
        let path = dir.join("spline.log");
        fs::write(&path, b"first line\n").expect("write log");
        let rotated = rotated_log_path(&path);
        fs::write(&rotated, b"older backup\n").expect("write old backup");

        rotate_log_file(&path).expect("rotate");

        assert!(!path.exists());
        assert_eq!(fs::read(&rotated).expect("backup"), b"first line\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_log_combines_backup_tail_and_current() {
        let dir = temp_dir("recent");
        fs::create_dir_all(&dir).expect("test dir");
        let path = dir.join("spline.log");
        fs::write(rotated_log_path(&path), b"0123456789").expect("backup");
        fs::write(&path, b"abc").expect("current");

        let text = recent_log_text_from_path(&path, 6);
        assert_eq!(text, "789abc");
        let all = recent_log_text_from_path(&path, 100);
        assert_eq!(all, "0123456789abc");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn capture_layer_prefers_root_error_and_skips_generic_wrapper() {
        let state = Arc::new(Mutex::new(CaptureState::default()));
        let subscriber = tracing_subscriber::registry().with(CaptureLayer {
            state: Arc::clone(&state),
        });
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "librespot_playback::player", "Ignored info line");
            tracing::warn!(
                target: "librespot_core::audio_key",
                "Audio key response timeout"
            );
            tracing::error!(
                target: "librespot_audio::fetch",
                "Fetching https://cdn failed with StatusCode(403)"
            );
            tracing::error!(
                target: "librespot_playback::player",
                "Skipping to next track, unable to load track <Track {{ id: 1 }}>: ()"
            );
            tracing::error!(target: "egui_wgpu", "unrelated renderer warning");
        });
        let guard = state.lock().expect("capture state");
        assert!(
            guard
                .entries
                .iter()
                .all(|entry| !entry.target.starts_with("egui_wgpu")),
            "unrelated targets must not reach playback error detail"
        );
        let detail = select_error_detail(&guard.entries, 0).expect("captured detail");
        let text = detail_text(detail);
        assert!(
            text.contains("StatusCode(403)"),
            "real root error must win: {text}"
        );
        assert_eq!(
            last_error_source_from(&guard.entries).as_deref(),
            Some("librespot_audio::fetch (ERROR)")
        );
        assert_eq!(
            spotify_host_in_text("spclient GET https://spclient.wg.spotify.com/path failed"),
            Some("spclient.wg.spotify.com".to_string())
        );
        assert_eq!(
            spotify_host_in_text("Spotify Web API https://api.spotify.com/v1/me -> 429"),
            Some("api.spotify.com".to_string())
        );
        assert_eq!(spotify_host_in_text("plain playback error"), None);
        assert!(!text.contains("Skipping to next track"), "{text}");
        assert!(select_error_detail(&guard.entries, guard.next_seq).is_none());
    }

    #[test]
    fn capture_detail_falls_back_to_warn_then_generic_error() {
        let mut state = CaptureState::default();
        state.push(
            "WARN",
            "librespot_core::audio_key".into(),
            "Unable to load key: timeout".into(),
        );
        let detail = select_error_detail(&state.entries, 0).expect("warn detail");
        assert_eq!(
            detail_text(detail),
            "WARN librespot_core::audio_key: Unable to load key: timeout"
        );
        let mut only_error = CaptureState::default();
        only_error.push("ERROR", String::new(), "Fetch failed".into());
        let detail = select_error_detail(&only_error.entries, 0).expect("error detail");
        assert_eq!(detail_text(detail), "ERROR: Fetch failed");
    }

    #[test]
    fn log_writer_mirrors_lines_and_rotates_oversized_file() {
        let dir = temp_dir("writer");
        fs::create_dir_all(&dir).expect("test dir");
        let path = dir.join("spline.log");
        fs::write(&path, vec![b'x'; LOG_ROTATE_BYTES as usize]).expect("seed large log");
        let make = LogMakeWriter::new(path.clone());
        {
            let mut writer = make.make_writer();
            writer.write_all(b"hello world\n").expect("write");
            writer.flush().expect("flush");
        }
        assert!(path.exists());
        assert_eq!(fs::metadata(&path).expect("meta").len(), 12);
        assert_eq!(fs::read(&path).expect("new log"), b"hello world\n");
        assert!(rotated_log_path(&path).exists());
        assert_eq!(
            fs::metadata(rotated_log_path(&path))
                .expect("old meta")
                .len(),
            LOG_ROTATE_BYTES
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
