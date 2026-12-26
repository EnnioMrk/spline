//! Native desktop integrations: OS media controls (MPRIS/SMTC/Now Playing),
//! desktop notifications, system tray, global shortcuts, Discord Rich
//! Presence, and single-instance focus forwarding.
//!
//! Every integration degrades gracefully when the environment does not
//! provide D-Bus, tray host, audio devices, or Discord. Set
//! `SPLINE_DISABLE_NATIVE=1` to skip all native integrations.
//!
//! On macOS `notify-rust` must be given the notification application bundle
//! before the first notification. Otherwise `mac-notification-sys` looks up
//! an app named `use_default` and macOS opens a "Where is use_default?" app
//! picker. `Native::new` sets the bundle once from `__CFBundleIdentifier`,
//! with `com.apple.Terminal` as the fallback.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use spline_core::models::{PlaybackState, Track};

const SINGLE_INSTANCE_PORT: u16 = 47823;
static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Commands raised by native integrations and applied by the app loop.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeCommand {
    Play,
    Pause,
    TogglePlay,
    Next,
    Previous,
    SeekToMs(u64),
    SeekByMs(i64),
    SetVolume(f64),
    ToggleMute,
    ShowWindow,
    ToggleWindow,
    ToggleMiniplayer,
    Quit,
}

/// Hotkey actions registered as OS global shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyAction {
    PlayPause,
    Next,
    Previous,
    ToggleWindow,
}

/// Returns the global hotkey binding for an action.
#[must_use]
pub fn hotkey_binding(action: HotkeyAction) -> global_hotkey::hotkey::HotKey {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    match action {
        HotkeyAction::PlayPause => HotKey::new(None, Code::MediaPlayPause),
        HotkeyAction::Next => HotKey::new(None, Code::MediaTrackNext),
        HotkeyAction::Previous => HotKey::new(None, Code::MediaTrackPrevious),
        HotkeyAction::ToggleWindow => {
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyS)
        }
    }
}

/// Maps one OS media control event to a native command.
#[must_use]
pub fn media_event_to_command(event: souvlaki::MediaControlEvent) -> Option<NativeCommand> {
    use souvlaki::{MediaControlEvent, SeekDirection};
    match event {
        MediaControlEvent::Play => Some(NativeCommand::Play),
        MediaControlEvent::Pause => Some(NativeCommand::Pause),
        MediaControlEvent::Toggle => Some(NativeCommand::TogglePlay),
        MediaControlEvent::Next => Some(NativeCommand::Next),
        MediaControlEvent::Previous => Some(NativeCommand::Previous),
        MediaControlEvent::Stop => Some(NativeCommand::Pause),
        MediaControlEvent::Seek(direction) => {
            let step = 10_000_i64;
            Some(NativeCommand::SeekByMs(match direction {
                SeekDirection::Forward => step,
                SeekDirection::Backward => -step,
            }))
        }
        MediaControlEvent::SeekBy(direction, duration) => {
            let ms = duration.as_millis().min(i64::MAX as u128) as i64;
            Some(NativeCommand::SeekByMs(match direction {
                SeekDirection::Forward => ms,
                SeekDirection::Backward => -ms,
            }))
        }
        MediaControlEvent::SetPosition(position) => Some(NativeCommand::SeekToMs(
            position.0.as_millis().min(u128::from(u64::MAX)) as u64,
        )),
        MediaControlEvent::SetVolume(volume) => Some(NativeCommand::SetVolume(volume)),
        MediaControlEvent::Raise => Some(NativeCommand::ShowWindow),
        MediaControlEvent::Quit => Some(NativeCommand::Quit),
        _ => None,
    }
}

/// Build the two Discord presence lines for a track. Both are limited to
/// Discord's 128-character limit.
#[must_use]
pub fn discord_presence_text(track: &Track, paused: bool) -> (String, String) {
    fn truncate(text: &str) -> String {
        text.chars().take(128).collect()
    }
    let title = truncate(&track.name);
    let artists = track
        .artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let state = if paused {
        if artists.is_empty() {
            "Paused".to_string()
        } else {
            format!("Paused · {artists}")
        }
    } else if artists.is_empty() {
        "Playing on Spline".to_string()
    } else {
        artists
    };
    (title, truncate(&state))
}

/// True when native integrations are disabled for this process.
#[must_use]
pub fn env_disabled() -> bool {
    std::env::var("SPLINE_DISABLE_NATIVE").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

fn desktop_bus_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            return true;
        }
        if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
            return std::path::Path::new(&runtime).join("bus").exists();
        }
        false
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// Acquire the single-instance listener. Returns `false` when another
/// instance is already running (after forwarding a show request to it).
pub fn acquire_single_instance() -> bool {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    let address = SocketAddr::from(([127, 0, 0, 1], SINGLE_INSTANCE_PORT));
    if let Ok(listener) = TcpListener::bind(address) {
        let _ = std::thread::Builder::new()
            .name("spline-single-instance".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let mut buffer = [0_u8; 64];
                    let mut stream = stream;
                    let _ = stream.read(&mut buffer);
                    SHOW_REQUESTED.store(true, Ordering::SeqCst);
                }
            });
        return true;
    }
    if let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(300)) {
        let _ = stream.write_all(b"show\n");
    }
    false
}

/// Consume a pending show/focus request from a second launch.
#[must_use]
pub fn take_show_request() -> bool {
    SHOW_REQUESTED.swap(false, Ordering::SeqCst)
}

/// True when single-instance handling should be skipped for test harnesses.
#[must_use]
pub fn skip_single_instance() -> bool {
    env_disabled()
        || std::env::var("SPLINE_EXIT_AFTER_MS").is_ok()
        || std::env::var("SPLINE_SCENE").is_ok()
        || std::env::var("SPLINE_MULTI_INSTANCE").is_ok_and(|v| v == "1")
}

/// Fallback macOS notification bundle when `__CFBundleIdentifier` is absent.
/// `Spline.app` exports its own bundle id. The fallback prevents the literal
/// `use_default` lookup that opens the macOS app picker.
pub const MACOS_NOTIFICATION_FALLBACK_BUNDLE: &str = "com.apple.Terminal";

/// Resolve the macOS notification application bundle id from an optional
/// `__CFBundleIdentifier` value. Empty or whitespace-only values use the
/// Terminal fallback.
#[must_use]
pub fn notification_application_bundle_from(cf_bundle: Option<&str>) -> String {
    cf_bundle
        .map(str::trim)
        .filter(|bundle| !bundle.is_empty())
        .unwrap_or(MACOS_NOTIFICATION_FALLBACK_BUNDLE)
        .to_string()
}

/// Resolve the macOS notification application bundle id from the process
/// environment. Unit tests cover the pure resolver directly.
#[must_use]
pub fn notification_application_bundle() -> String {
    notification_application_bundle_from(std::env::var("__CFBundleIdentifier").ok().as_deref())
}

/// Set the macOS notification application once before any notification can
/// run. `notify_rust::set_application` only honors its first call, so a failure
/// cannot be retried with another bundle id. Log it and continue; the
/// `use_default` picker still does not open.
#[cfg(target_os = "macos")]
fn configure_macos_notifications() {
    let bundle = notification_application_bundle();
    if let Err(err) = notify_rust::set_application(&bundle) {
        tracing::warn!(
            bundle = %bundle,
            error = %err,
            "spline: macOS notification application setup failed"
        );
    }
}

pub struct Native {
    disabled: bool,
    notifications: bool,
    tray_enabled: bool,
    tray_attempted: bool,
    hotkeys_enabled: bool,
    hotkeys_attempted: bool,
    discord_enabled: bool,
    discord_client_id: Option<String>,
    tray: Option<tray_icon::TrayIcon>,
    tray_menu: Vec<(tray_icon::menu::MenuId, NativeCommand)>,
    hotkey_manager: Option<global_hotkey::GlobalHotKeyManager>,
    hotkeys: Vec<(u32, NativeCommand)>,
    media: Option<souvlaki::MediaControls>,
    media_rx: Arc<Mutex<Vec<NativeCommand>>>,
    media_attempted: bool,
    last_media_sig: String,
    discord: Option<discord_rich_presence::DiscordIpcClient>,
    last_discord_sig: String,
}

impl Native {
    #[must_use]
    #[allow(clippy::fn_params_excessive_bools)]
    pub fn new(notifications: bool, tray: bool, hotkeys: bool, discord: bool) -> Self {
        let disabled = env_disabled();
        // Configure macOS notifications even when notifications start disabled:
        // Settings can enable them later, and set_application only works once.
        #[cfg(target_os = "macos")]
        if !disabled {
            configure_macos_notifications();
        }
        let mut native = Self {
            disabled,
            notifications,
            tray_enabled: false,
            tray_attempted: false,
            hotkeys_enabled: false,
            hotkeys_attempted: false,
            discord_enabled: false,
            discord_client_id: std::env::var("SPLINE_DISCORD_CLIENT_ID")
                .ok()
                .filter(|v| !v.trim().is_empty()),
            tray: None,
            tray_menu: Vec::new(),
            hotkey_manager: None,
            hotkeys: Vec::new(),
            media: None,
            media_rx: Arc::new(Mutex::new(Vec::new())),
            media_attempted: false,
            last_media_sig: String::new(),
            discord: None,
            last_discord_sig: String::new(),
        };
        if !disabled {
            native.sync(notifications, tray, hotkeys, discord);
            #[cfg(not(target_os = "windows"))]
            native.create_media_controls(None);
        }
        native
    }

    /// Update notification and integration toggles from Settings.
    #[allow(clippy::fn_params_excessive_bools)]
    pub fn sync(&mut self, notifications: bool, tray: bool, hotkeys: bool, discord: bool) {
        self.notifications = notifications && !self.disabled;
        if self.disabled {
            return;
        }
        if tray != self.tray_enabled {
            if tray {
                self.enable_tray();
            } else {
                self.tray = None;
                self.tray_menu.clear();
                self.tray_enabled = false;
                self.tray_attempted = false;
            }
        }
        if hotkeys != self.hotkeys_enabled {
            if hotkeys {
                self.enable_hotkeys();
            } else {
                self.disable_hotkeys();
            }
        }
        if discord != self.discord_enabled {
            if discord {
                self.discord_enabled = true;
                self.last_discord_sig.clear();
            } else {
                self.discord_enabled = false;
                self.clear_discord();
            }
        }
    }

    #[must_use]
    pub fn discord_configured(&self) -> bool {
        self.discord_client_id.is_some()
    }

    /// Show a desktop notification on track change.
    pub fn notify(&self, title: &str, body: &str) {
        if self.disabled || !self.notifications {
            return;
        }
        let _ = notify_rust::Notification::new()
            .appname("Spline")
            .summary(title)
            .body(body)
            .show();
    }

    fn enable_tray(&mut self) {
        if self.tray_attempted {
            return;
        }
        self.tray_attempted = true;
        if !desktop_bus_available() {
            return;
        }
        use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
        let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let menu = Menu::new();
            let play_pause = MenuItem::with_id("tray-play-pause", "Play/Pause", true, None);
            let next = MenuItem::with_id("tray-next", "Next", true, None);
            let previous = MenuItem::with_id("tray-previous", "Previous", true, None);
            let separator = PredefinedMenuItem::separator();
            let show = MenuItem::with_id("tray-toggle-window", "Show/Hide window", true, None);
            let separator2 = PredefinedMenuItem::separator();
            let quit = MenuItem::with_id("tray-quit", "Quit", true, None);
            menu.append(&play_pause).ok()?;
            menu.append(&next).ok()?;
            menu.append(&previous).ok()?;
            menu.append(&separator).ok()?;
            menu.append(&show).ok()?;
            menu.append(&separator2).ok()?;
            menu.append(&quit).ok()?;
            let ids = vec![
                (play_pause.id().clone(), NativeCommand::TogglePlay),
                (next.id().clone(), NativeCommand::Next),
                (previous.id().clone(), NativeCommand::Previous),
                (show.id().clone(), NativeCommand::ToggleWindow),
                (quit.id().clone(), NativeCommand::Quit),
            ];
            let mut builder = tray_icon::TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("Spline");
            if let Some(icon) = load_tray_icon() {
                builder = builder.with_icon(icon);
            }
            let tray = builder.build().ok()?;
            Some((tray, ids))
        }));
        if let Ok(Some((tray, ids))) = built {
            self.tray = Some(tray);
            self.tray_menu = ids;
            self.tray_enabled = true;
        }
    }

    fn enable_hotkeys(&mut self) {
        if self.hotkeys_attempted {
            return;
        }
        self.hotkeys_attempted = true;
        let Ok(manager) = global_hotkey::GlobalHotKeyManager::new() else {
            return;
        };
        let mut registered = Vec::new();
        for (action, command) in [
            (HotkeyAction::PlayPause, NativeCommand::TogglePlay),
            (HotkeyAction::Next, NativeCommand::Next),
            (HotkeyAction::Previous, NativeCommand::Previous),
            (HotkeyAction::ToggleWindow, NativeCommand::ToggleWindow),
        ] {
            let hotkey = hotkey_binding(action);
            if manager.register(hotkey).is_ok() {
                registered.push((hotkey.id(), command));
            }
        }
        if !registered.is_empty() {
            self.hotkey_manager = Some(manager);
            self.hotkeys = registered;
            self.hotkeys_enabled = true;
        }
    }

    fn disable_hotkeys(&mut self) {
        if let Some(manager) = self.hotkey_manager.take() {
            for action in [
                HotkeyAction::PlayPause,
                HotkeyAction::Next,
                HotkeyAction::Previous,
                HotkeyAction::ToggleWindow,
            ] {
                let _ = manager.unregister(hotkey_binding(action));
            }
        }
        self.hotkeys.clear();
        self.hotkeys_enabled = false;
        self.hotkeys_attempted = false;
    }

    /// Poll native event sources for app commands.
    pub fn poll(&mut self) -> Vec<NativeCommand> {
        let mut out = Vec::new();
        if self.disabled {
            return out;
        }
        if let Ok(mut queue) = self.media_rx.lock() {
            out.append(&mut queue);
        }
        if !self.tray_menu.is_empty() {
            while let Ok(event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                for (id, cmd) in &self.tray_menu {
                    if event.id.0 == id.0 {
                        out.push(cmd.clone());
                    }
                }
            }
            while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
                if let tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } = event
                {
                    out.push(NativeCommand::ShowWindow);
                }
            }
        }
        if !self.hotkeys.is_empty() {
            while let Ok(event) = global_hotkey::GlobalHotKeyEvent::receiver().try_recv() {
                if event.state == global_hotkey::HotKeyState::Pressed {
                    for (id, cmd) in &self.hotkeys {
                        if *id == event.id {
                            out.push(cmd.clone());
                        }
                    }
                }
            }
        }
        out
    }

    #[cfg(not(target_os = "windows"))]
    fn create_media_controls(&mut self, hwnd: Option<*mut std::ffi::c_void>) {
        if self.disabled || self.media.is_some() || self.media_attempted {
            return;
        }
        if !desktop_bus_available() {
            return;
        }
        self.media_attempted = true;
        let config = souvlaki::PlatformConfig {
            display_name: "Spline",
            dbus_name: "vip.ennio.spline",
            hwnd,
        };
        let Ok(mut controls) = souvlaki::MediaControls::new(config) else {
            return;
        };
        let queue = Arc::clone(&self.media_rx);
        let attached = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            controls.attach(move |event| {
                if let Some(cmd) = media_event_to_command(event) {
                    if let Ok(mut q) = queue.lock() {
                        q.push(cmd);
                    }
                }
            })
        }));
        if matches!(attached, Ok(Ok(()))) {
            self.media = Some(controls);
        }
    }

    #[cfg(target_os = "windows")]
    fn create_media_controls(&mut self, hwnd: Option<*mut std::ffi::c_void>) {
        if self.disabled || self.media.is_some() || self.media_attempted {
            return;
        }
        let Some(hwnd) = hwnd else { return };
        self.media_attempted = true;
        let config = souvlaki::PlatformConfig {
            display_name: "Spline",
            dbus_name: "vip.ennio.spline",
            hwnd: Some(hwnd),
        };
        let Ok(mut controls) = souvlaki::MediaControls::new(config) else {
            return;
        };
        let queue = Arc::clone(&self.media_rx);
        let attached = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            controls.attach(move |event| {
                if let Some(cmd) = media_event_to_command(event) {
                    if let Ok(mut q) = queue.lock() {
                        q.push(cmd);
                    }
                }
            })
        }));
        if matches!(attached, Ok(Ok(()))) {
            self.media = Some(controls);
        }
    }

    /// On Windows the media controls need the real HWND, available from the
    /// eframe frame. Other platforms already initialized in `new`.
    pub fn ensure_media_for_frame(&mut self, frame: &eframe::Frame) {
        #[cfg(target_os = "windows")]
        {
            if self.disabled || self.media.is_some() || self.media_attempted {
                return;
            }
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let hwnd = frame
                .window_handle()
                .ok()
                .and_then(|handle| match handle.as_raw() {
                    RawWindowHandle::Win32(win32) => {
                        Some(win32.hwnd.get() as *mut std::ffi::c_void)
                    }
                    _ => None,
                });
            self.create_media_controls(hwnd);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = frame;
        }
    }

    /// Publish current track metadata and playback to the OS media controls.
    #[allow(clippy::too_many_arguments)]
    pub fn publish_media(&mut self, state: &PlaybackState) {
        if self.disabled {
            return;
        }
        let track = state.track.as_ref();
        let sig = format!(
            "{}|{}|{}|{}|{}",
            track.map_or("", |t| t.uri.as_str()),
            state.paused,
            state.progress_ms / 1000,
            (state.volume * 100.0).round() as i32,
            state.muted
        );
        if sig == self.last_media_sig {
            return;
        }
        self.last_media_sig = sig;
        let Some(controls) = self.media.as_mut() else {
            return;
        };
        // souvlaki exposes set_volume only on the Linux/MPRIS backend.
        #[cfg(target_os = "linux")]
        {
            let volume = if state.muted {
                0.0
            } else {
                state.volume.clamp(0.0, 1.0)
            };
            let _ = controls.set_volume(volume);
        }
        if let Some(track) = track {
            let artist = track
                .artists
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let album = if track.album.name.is_empty() {
                None
            } else {
                Some(track.album.name.as_str())
            };
            let cover = if track.cover.starts_with("http://")
                || track.cover.starts_with("https://")
                || track.cover.starts_with("file://")
            {
                Some(track.cover.as_str())
            } else {
                None
            };
            let metadata = souvlaki::MediaMetadata {
                title: Some(track.name.as_str()),
                album,
                artist: if artist.is_empty() {
                    None
                } else {
                    Some(artist.as_str())
                },
                cover_url: cover,
                duration: Some(Duration::from_millis(track.duration_ms)),
            };
            let _ = controls.set_metadata(metadata);
            let progress = Some(souvlaki::MediaPosition(Duration::from_millis(
                state
                    .progress_ms
                    .min(track.duration_ms.max(state.progress_ms)),
            )));
            let playback = if state.paused {
                souvlaki::MediaPlayback::Paused { progress }
            } else {
                souvlaki::MediaPlayback::Playing { progress }
            };
            let _ = controls.set_playback(playback);
        } else {
            let _ = controls.set_metadata(souvlaki::MediaMetadata::default());
            let _ = controls.set_playback(souvlaki::MediaPlayback::Stopped);
        }
    }

    /// Update Discord Rich Presence on track or playback changes.
    pub fn publish_discord(&mut self, state: &PlaybackState) {
        if self.disabled || !self.discord_enabled {
            return;
        }
        let sig = format!(
            "{}|{}",
            state.track.as_ref().map_or("", |t| t.uri.as_str()),
            state.paused
        );
        if sig == self.last_discord_sig {
            return;
        }
        self.last_discord_sig = sig;
        let Some(track) = state.track.as_ref() else {
            self.clear_discord();
            return;
        };
        if self.discord.is_none() {
            let Some(client_id) = self.discord_client_id.clone() else {
                return;
            };
            use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
            let mut client = DiscordIpcClient::new(client_id);
            if client.connect().is_err() {
                return;
            }
            self.discord = Some(client);
        }
        let (details, presence_state) = discord_presence_text(track, state.paused);
        let activity = discord_rich_presence::activity::Activity::new()
            .details(details)
            .state(presence_state)
            .assets(discord_rich_presence::activity::Assets::new().large_text("Spline"));
        if let Some(client) = self.discord.as_mut() {
            use discord_rich_presence::DiscordIpc;
            if client.set_activity(activity).is_err() {
                self.discord = None;
            }
        }
    }

    fn clear_discord(&mut self) {
        if let Some(client) = self.discord.as_mut() {
            use discord_rich_presence::DiscordIpc;
            let _ = client.clear_activity();
            let _ = client.close();
        }
        self.discord = None;
        self.last_discord_sig.clear();
    }

    /// Clear Discord presence and unregister native integrations on exit.
    pub fn shutdown(&mut self) {
        self.clear_discord();
        self.disable_hotkeys();
        self.tray = None;
        self.tray_menu.clear();
        if let Some(mut controls) = self.media.take() {
            let _ = controls.detach();
        }
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn load_tray_icon() -> Option<tray_icon::Icon> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/icon.png");
    let img = image::open(path).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    tray_icon::Icon::from_rgba(img.into_raw(), width, height).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use global_hotkey::hotkey::{Code, Modifiers};
    use spline_core::models::{ArtistRef, TrackAlbum};

    fn sample_track() -> Track {
        Track {
            id: "t1".into(),
            uri: "spotify:track:t1".into(),
            name: "Neon Weather".into(),
            artists: vec![ArtistRef {
                id: "a1".into(),
                uri: "spotify:artist:a1".into(),
                name: "Nova Hart".into(),
                avatar: None,
            }],
            album: TrackAlbum {
                id: "alb".into(),
                uri: "spotify:album:alb".into(),
                name: "Glass Hours".into(),
                cover: String::new(),
            },
            cover: String::new(),
            duration_ms: 180_000,
            explicit: false,
            is_local: false,
            is_playable: true,
            added_at: None,
            popularity: None,
            is_liked: None,
        }
    }

    #[test]
    fn global_hotkey_mapping_is_distinct_and_expected() {
        let play = hotkey_binding(HotkeyAction::PlayPause);
        let next = hotkey_binding(HotkeyAction::Next);
        let previous = hotkey_binding(HotkeyAction::Previous);
        let toggle = hotkey_binding(HotkeyAction::ToggleWindow);
        assert_eq!(play.key, Code::MediaPlayPause);
        assert_eq!(play.mods, Modifiers::empty());
        assert_eq!(next.key, Code::MediaTrackNext);
        assert_eq!(previous.key, Code::MediaTrackPrevious);
        assert_eq!(toggle.key, Code::KeyS);
        assert_eq!(toggle.mods, Modifiers::CONTROL | Modifiers::SHIFT);
        assert_ne!(play.id(), toggle.id());
    }

    #[test]
    fn media_events_map_to_commands() {
        assert_eq!(
            media_event_to_command(souvlaki::MediaControlEvent::Toggle),
            Some(NativeCommand::TogglePlay)
        );
        assert_eq!(
            media_event_to_command(souvlaki::MediaControlEvent::Next),
            Some(NativeCommand::Next)
        );
        assert_eq!(
            media_event_to_command(souvlaki::MediaControlEvent::Seek(
                souvlaki::SeekDirection::Forward
            )),
            Some(NativeCommand::SeekByMs(10_000))
        );
        assert_eq!(
            media_event_to_command(souvlaki::MediaControlEvent::SetPosition(
                souvlaki::MediaPosition(Duration::from_secs(42))
            )),
            Some(NativeCommand::SeekToMs(42_000))
        );
        assert_eq!(
            media_event_to_command(souvlaki::MediaControlEvent::SetVolume(0.4)),
            Some(NativeCommand::SetVolume(0.4))
        );
        assert_eq!(
            media_event_to_command(souvlaki::MediaControlEvent::Raise),
            Some(NativeCommand::ShowWindow)
        );
    }

    #[test]
    fn notification_bundle_uses_app_id_and_terminal_fallback() {
        assert_eq!(
            notification_application_bundle_from(Some("vip.ennio.spline")),
            "vip.ennio.spline"
        );
        assert_eq!(
            notification_application_bundle_from(Some("  vip.ennio.spline  ")),
            "vip.ennio.spline"
        );
        assert_eq!(
            notification_application_bundle_from(None),
            MACOS_NOTIFICATION_FALLBACK_BUNDLE
        );
        assert_eq!(MACOS_NOTIFICATION_FALLBACK_BUNDLE, "com.apple.Terminal");
        assert_eq!(
            notification_application_bundle_from(Some("")),
            MACOS_NOTIFICATION_FALLBACK_BUNDLE
        );
        assert_eq!(
            notification_application_bundle_from(Some("   ")),
            MACOS_NOTIFICATION_FALLBACK_BUNDLE
        );
        let resolved = notification_application_bundle();
        assert_ne!(resolved.trim().len(), 0);
        assert_ne!(resolved, "use_default");
    }

    #[test]
    fn discord_presence_strings_are_bounded_and_show_pause() {
        let mut track = sample_track();
        let (title, state) = discord_presence_text(&track, false);
        assert_eq!(title, "Neon Weather");
        assert_eq!(state, "Nova Hart");
        let (_, paused) = discord_presence_text(&track, true);
        assert_eq!(paused, "Paused · Nova Hart");
        track.name = "x".repeat(300);
        let (long_title, _) = discord_presence_text(&track, false);
        assert_eq!(long_title.chars().count(), 128);
    }
}
