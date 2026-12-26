//! Spline native shell (eframe/egui + wgpu).
//! Layout mirrors the extension: 6px inset rounded shell, 56px rail, 28px
//! header, 14px-radius page panel, 66px player bar, queue drawer on the right.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, pos2, vec2, Color32, ColorImage, CursorIcon, Key, Rect, Sense, Stroke, ViewportCommand,
};
use spline_core::backend::{Backend, BackendResult};
use spline_core::models::*;
use spline_core::theme::{self, Color, LayoutMetrics, ThemeMode, ThemeTokens};

use crate::auth::AuthGate;
use crate::backend_worker::is_loading_error;
use crate::collection::CollectionRef;
use crate::covers::CoverCache;
use crate::effects;
use crate::fonts;
use crate::native::{Native, NativeCommand};
use crate::state::*;
use crate::ui::{self, approach, c, corner};

pub struct HoverTip {
    pub text: String,
    pub rect: Rect,
    pub since: f64,
    pub focus: bool,
}

impl Default for HoverTip {
    fn default() -> Self {
        Self {
            text: String::new(),
            rect: Rect::NOTHING,
            since: 0.0,
            focus: false,
        }
    }
}

/// Library sections needed for the active library tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct LibrarySections {
    pub liked: bool,
    pub playlists: bool,
    pub albums: bool,
    pub artists: bool,
    pub shows: bool,
    pub audiobooks: bool,
}

/// Pick the library sections to fetch for one library tab.
pub(crate) fn library_sections_for_tab(tab: LibraryTab) -> LibrarySections {
    match tab {
        LibraryTab::All => LibrarySections {
            liked: true,
            playlists: true,
            albums: true,
            artists: true,
            shows: true,
            audiobooks: true,
        },
        LibraryTab::Playlists => LibrarySections {
            liked: true,
            playlists: true,
            ..LibrarySections::default()
        },
        LibraryTab::Albums => LibrarySections {
            albums: true,
            ..LibrarySections::default()
        },
        LibraryTab::Artists => LibrarySections {
            artists: true,
            ..LibrarySections::default()
        },
        LibraryTab::Shows => LibrarySections {
            shows: true,
            ..LibrarySections::default()
        },
        LibraryTab::Audiobooks => LibrarySections {
            audiobooks: true,
            ..LibrarySections::default()
        },
    }
}

/// True when the route shows the library page.
pub(crate) fn route_needs_library(route: &Route) -> bool {
    matches!(route, Route::Library)
}

/// Screen state for the Home page, in paint order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HomeScreenState {
    Loading,
    Error(String),
    Empty,
    Content,
}

pub(crate) fn home_screen_state(
    state_override: Option<&str>,
    home: &Result<HomeData, String>,
) -> HomeScreenState {
    if state_override == Some("loading") {
        return HomeScreenState::Loading;
    }
    match home {
        Err(err) if is_loading_error(err) => HomeScreenState::Loading,
        Err(err) => HomeScreenState::Error(err.clone()),
        Ok(data)
            if data.mixes.is_empty() && data.shelves.iter().all(|shelf| shelf.items.is_empty()) =>
        {
            HomeScreenState::Empty
        }
        Ok(_) => HomeScreenState::Content,
    }
}

/// True when an error text is a local Spotify rate-limit error.
pub(crate) fn is_rate_limit_text(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("rate limit") || lower.contains("rate limited")
}

/// Format an error with the live shared-gate countdown.
pub(crate) fn format_error_message(
    message: &str,
    rate_limit_hold: bool,
    remaining_secs: u64,
) -> String {
    if rate_limit_hold || is_rate_limit_text(message) {
        if remaining_secs > 0 {
            format!("Spotify rate limit — retry in {remaining_secs}s")
        } else {
            "Spotify rate limit — retry now".to_string()
        }
    } else {
        message.to_string()
    }
}

/// Retry button label while a rate-limit countdown is active.
pub(crate) fn retry_button_label(base: &str, rate_limit_hold: bool, remaining_secs: u64) -> String {
    if rate_limit_hold {
        if remaining_secs > 0 {
            format!("Retry in {remaining_secs}s")
        } else {
            "Retry now".to_string()
        }
    } else {
        base.to_string()
    }
}

/// True when a retry button can act: while the countdown runs it stays off.
#[must_use]
pub(crate) fn retry_button_enabled(rate_limit_hold: bool, remaining_secs: u64) -> bool {
    !(rate_limit_hold && remaining_secs > 0)
}

/// Rate-limit error message for a fresh local error without backend text.
#[must_use]
pub(crate) fn rate_limit_error_text(remaining_secs: u64) -> String {
    format_error_message("", true, remaining_secs)
}

/// Diagnostics text for the shared rate-limit gate.
#[must_use]
pub(crate) fn rate_limit_status_text(rate_limit_hold: bool, remaining_secs: u64) -> String {
    if !rate_limit_hold {
        "None".to_string()
    } else if remaining_secs > 0 {
        format!("Hold — retry in {remaining_secs}s")
    } else {
        "Hold — retry now".to_string()
    }
}

/// True on the single frame when the hold countdown finished and no auto
/// retry ran yet for this hold.
#[must_use]
pub(crate) fn rate_limit_auto_retry_due(
    rate_limit_hold: bool,
    remaining_secs: u64,
    already_retried: bool,
) -> bool {
    rate_limit_hold && remaining_secs == 0 && !already_retried
}

/// One-time toast copy for the optional sp_dc web cookie hint.
pub(crate) const WEB_COOKIE_HINT_TITLE: &str = "Full internal API access needs a web cookie";
pub(crate) const WEB_COOKIE_HINT_SHORT: &str =
    "Paste your sp_dc cookie once in Settings. Steps are there.";
/// Persistent notice copy in Settings > Account > Advanced account.
pub(crate) const WEB_COOKIE_HINT_HEADING: &str = "Full internal API access without rate limits";
pub(crate) const WEB_COOKIE_HINT_BODY: &str = "Spline tries OAuth first. For full internal API access without rate limits, paste your sp_dc cookie once: open open.spotify.com and sign in. In DevTools, open Application > Cookies > sp_dc, copy the value, and paste it below. Stored only in the secure store; sign out clears it.";

/// Settings diagnostics label for the OAuth Web API token presence.
#[must_use]
pub(crate) fn web_api_status_text(auth: &AuthStatus) -> String {
    if auth.authenticated {
        "Token present".to_string()
    } else {
        "No token".to_string()
    }
}

/// Settings diagnostics label for the internal web-player token status.
#[must_use]
pub(crate) fn web_token_status_text(status: &WebTokenStatus) -> String {
    match status {
        WebTokenStatus::Missing => "Missing".to_string(),
        WebTokenStatus::Anonymous => "Anonymous only (no sp_dc)".to_string(),
        WebTokenStatus::User { name: Some(name) } => format!("User session · {name}"),
        WebTokenStatus::User { name: None } => "User session".to_string(),
    }
}

/// Text shown in the player bar while playback is starting or buffering.
#[must_use]
pub(crate) fn playback_loading_text(player: &PlaybackState) -> Option<&'static str> {
    if player.loading {
        Some("Connecting…")
    } else if player.buffering {
        Some("Buffering…")
    } else {
        None
    }
}

/// Loading label with elapsed seconds so a long connect never looks frozen.
#[must_use]
pub(crate) fn playback_loading_label(player: &PlaybackState, elapsed_secs: u64) -> Option<String> {
    playback_loading_text(player).map(|label| format!("{label} {elapsed_secs}s"))
}

/// Full real playback error text for the error toast (rate-limit countdown
/// applied when needed; normal errors stay verbatim).
#[must_use]
pub(crate) fn playback_error_toast_text(
    error: &str,
    rate_limit_hold: bool,
    remaining_secs: u64,
) -> String {
    format_error_message(error, rate_limit_hold, remaining_secs)
}

/// Add captured librespot/core root error detail when the backend error is
/// generic or lacks the captured reason.
#[must_use]
pub(crate) fn enrich_playback_error_message(base: &str, detail: Option<&str>) -> String {
    let Some(detail) = detail.map(str::trim).filter(|value| !value.is_empty()) else {
        return base.to_string();
    };
    if base.contains(detail) {
        return base.to_string();
    }
    if base.contains("Check the connection and the audio output device") {
        format!("Spotify could not play this track: {detail}")
    } else {
        format!("{base} ({detail})")
    }
}

/// True only for a real playing state: a current track, not paused, and not
/// loading or buffering. Optimistic or failed placeholders return false.
#[must_use]
pub(crate) fn real_playing_track(player: &PlaybackState) -> bool {
    player.track.is_some() && !player.paused && !player.loading && !player.buffering
}

pub struct Snapshot {
    pub player: PlaybackState,
    pub queue: QueueState,
    pub library: LibraryData,
    pub library_error: Option<String>,
    pub home: Result<HomeData, String>,
    pub profile: Result<User, String>,
    pub playlist: Option<Result<PlaylistDetails, String>>,
    pub album: Option<Result<AlbumDetails, String>>,
    pub artist: Option<Result<ArtistDetails, String>>,
    pub liked: Option<Result<PlaylistDetails, String>>,
    pub local: Option<Result<Vec<Track>, String>>,
    pub platform: PlatformInfo,
    pub search_history: SearchHistory,
    pub lyrics: Option<Lyrics>,
    pub lyrics_error: Option<String>,
    pub saved_shows: Vec<Show>,
    pub saved_audiobooks: Vec<Audiobook>,
    pub show: Option<Result<ShowDetails, String>>,
    pub audiobook: Option<Result<AudiobookDetails, String>>,
    pub rate_limit_hold: bool,
    pub rate_limit_remaining_secs: u64,
}

pub struct SplineApp {
    pub backend: Box<dyn Backend>,
    pub auth_gate: AuthGate,
    pub theme: ThemeTokens,
    pub theme_base: ThemeTokens,
    pub theme_mode: ThemeMode,
    pub theme_source: String,
    pub layout: LayoutMetrics,
    pub route: Route,
    pub history: Vec<Route>,
    pub history_index: usize,
    pub route_start: f64,
    pub covers: CoverCache,
    pub effects_ready: bool,
    pub effects_enabled: bool,
    pub start_time: f64,
    pub exit_after_ms: Option<f64>,
    pub logged_first_frame: bool,
    pub frame_log: bool,
    pub frame_last: Option<std::time::Instant>,
    pub frame_count: u64,
    pub frame_total_ms: f64,
    pub frame_max_ms: f64,
    pub frame_warmup_max_ms: f64,
    pub frame_settled_count: u64,
    pub frame_settled_total_ms: f64,
    pub frame_settled_max_ms: f64,
    pub frame_settled_over_100: u64,
    pub now: f64,
    pub dt: f32,

    // Overlays and animation progress.
    pub search_open: bool,
    pub search_t: f32,
    pub search_opened_at: f64,
    pub search_query: String,
    pub search_filter: SearchFilter,
    pub search_results: Option<SearchResultSet>,
    pub search_error: Option<String>,
    pub search_loading: bool,
    pub search_has_more: bool,
    pub search_loading_more: bool,
    pub search_debounce_at: f64,
    pub search_debounce_query: String,
    pub search_debounce_filter: Option<SearchFilter>,
    pub search_executed_query: String,
    pub search_executed_filter: Option<SearchFilter>,
    pub search_selected: usize,
    pub search_focus_once: bool,
    pub search_closed_at: Option<f64>,
    pub search_scroll: ScrollState,
    pub search_filter_x: f32,
    pub search_filter_y: f32,
    pub search_filter_w: f32,
    pub search_pill_init: bool,

    pub queue_open: bool,
    pub queue_t: f32,
    pub queue_scroll: ScrollState,
    pub queue_drag: Option<usize>,
    pub queue_remove_pending: Option<(String, f64, UndoRemoveItem, usize)>,
    pub queue_was_open: bool,

    pub fullscreen_open: bool,
    pub fullscreen_t: f32,
    pub fs_scroll: f32,
    pub fs_free_until: f64,
    pub fs_hover_line: Option<usize>,
    pub lyrics_uri: String,
    pub lyrics_provider: Option<String>,
    pub lyrics_offset: i32,
    pub lyrics: Option<Lyrics>,
    pub lyrics_error: Option<String>,
    pub lyrics_loaded_uri: String,

    pub settings: Settings,
    pub settings_open: bool,
    pub settings_t: f32,
    pub settings_opened: f64,
    pub settings_tab: SettingsTab,
    pub settings_search: String,
    pub settings_scroll: f32,
    pub settings_pill: [f32; 4],
    pub settings_pill_init: bool,
    pub recording_shortcut: Option<String>,
    pub shortcut_scope: usize,

    pub profile_open: bool,
    pub profile_t: f32,
    pub profile_opened: f64,

    pub dialog: Option<DialogState>,
    pub dialog_t: f32,
    pub context_menu: Option<ContextMenuState>,
    pub toasts: Vec<ToastState>,
    pub toast_seq: u64,

    pub hover: HoverTip,
    pub next_hover: Option<HoverTip>,

    // Scroll offsets per surface.
    pub home_scroll: ScrollState,
    pub library_scroll: ScrollState,
    pub collection_scroll: ScrollState,
    pub artist_scroll: ScrollState,
    pub local_scroll: ScrollState,
    pub rail_scroll: ScrollState,
    pub shelf_scroll: BTreeMap<String, ScrollState>,
    pub scrollbar_tag_seq: u32,

    // Page-local state.
    pub library_tab: LibraryTab,
    pub library_sort: SortMode,
    pub library_view: ViewMode,
    pub library_query: String,
    pub collection_query: String,
    pub collection_sort: SortMode,
    pub collection_show_search: bool,
    pub collection_search_focus: bool,
    pub collection_edit: Option<(String, String)>,
    pub collection_edit_focus: bool,
    pub collection_sort_menu: bool,
    pub library_sort_menu: bool,
    pub artist_show_all: bool,
    pub artist_about_open: bool,
    pub artist_scroll_to_about: bool,
    pub local_query: String,
    pub local_folder: String,
    pub local_scan: Option<Result<Vec<Track>, String>>,
    pub local_scan_pending: Option<String>,
    pub show_more_pending: Option<(String, u32)>,
    pub audiobook_more_pending: Option<(String, u32)>,
    pub audio_settings: AudioSettings,
    pub cache_path: Option<String>,
    pub mini_open: bool,
    pub last_active_device: Option<String>,
    pub device_check_at: f64,
    pub main_hidden: bool,
    pub native: Native,
    pub home_hint_hover_since: Option<f64>,
    pub home_hint_dismissed: bool,
    pub blend_source: Option<String>,
    pub blend_applying_until: Option<f64>,
    pub blend_status: Option<String>,
    pub state_override: Option<String>,
    /// Last raw playback error already shown as a toast.
    pub last_playback_error: Option<String>,
    /// Persistent playback error shown in the player strip until retry/dismiss.
    pub playback_error: Option<String>,
    /// True when the persistent error came from the backend status API.
    pub playback_error_tracks_backend: bool,
    /// Last requested track/context so Retry can replay it.
    pub last_play_request: Option<(String, Option<String>)>,
    /// When the current connecting/buffering state began.
    pub play_loading_since: Option<f64>,
    /// Copy request queued from a toast or diagnostics action.
    pub pending_clipboard: Option<String>,
    /// Capture marker when the current play attempt starts.
    pub play_log_seq: u64,
    /// True on the previous frame when playback was connecting/buffering.
    pub play_was_loading: bool,
    /// Time of the last play/retry request for capture marker timing.
    pub last_play_request_at: f64,
    /// True after one automatic retry ran for the current rate-limit hold.
    pub rate_limit_auto_retried: bool,
    /// True after the active hold wrote its diagnostic log line.
    pub rate_limit_logged: bool,
    /// True after the web cookie hint toast showed once in this session.
    pub web_cookie_hint_toasted: bool,

    // Feature caches for browse, radio, profiles, credits, panels and friends.
    pub browse_cache: Option<Result<BrowseAll, String>>,
    pub browse_page_cache: Option<Result<BrowsePage, String>>,
    pub browse_page_key: String,
    pub browse_more_pending: Option<(String, String, u32)>,
    pub browse_scroll: ScrollState,
    pub browse_page_scroll: ScrollState,
    pub radio_details: Option<PlaylistDetails>,
    pub radio_pending: Option<(String, String)>,
    pub recommendations_cache: Option<Result<Vec<Track>, String>>,
    pub recommendations_key: String,
    pub related_cache: Option<Result<Vec<Artist>, String>>,
    pub related_key: String,
    pub credits_cache: Option<Result<TrackCredits, String>>,
    pub credits_key: String,
    pub user_profile_cache: Option<Result<UserProfile, String>>,
    pub user_profile_key: String,
    pub user_scroll: ScrollState,
    pub followed_users_cache: Option<Result<Vec<UserRef>, String>>,
    pub followed_at: f64,
    pub follow_pending: Option<(String, bool)>,
    pub account_info_cache: Option<Result<AccountInfo, String>>,
    pub account_at: f64,
    pub web_cookie_input: String,
    pub cookie_pending: Option<bool>,
    pub side_open: bool,
    pub side_t: f32,
    pub side_tab: SideTab,
    pub side_scroll: ScrollState,
    pub side_was_open: bool,
    pub friends_cache: Option<Result<Vec<FriendActivity>, String>>,
    pub friends_at: f64,
    pub friends_loaded: bool,
    pub friends_was_focused: bool,
    pub friend_hidden: BTreeMap<String, FriendHiddenState>,
    pub friend_hide_pending: Option<(String, bool)>,
    pub npv_cache: Option<Result<NpvPanel, String>>,
    pub npv_key: String,
    pub cache_info_cache: Option<Result<CacheInfo, String>>,
    pub cache_at: f64,
    pub cache_clear_pending: bool,
    pub prefetch_pending: Option<Vec<Track>>,
    pub queue_clear_pending: bool,
    pub queue_reorder_pending: Option<(usize, usize)>,
    pub queue_undo_pending: Option<UndoRemoveItem>,

    // Motion tracking for cover/text swap.
    pub last_track_uri: String,
    /// Last track URI that fired a desktop notification (real playing only).
    pub last_notified_track_uri: String,
    pub track_changed_at: f64,
    pub last_cover_url: String,
    pub prev_cover_url: String,
    pub cover_changed_at: f64,
    pub volume_last_nonzero: f64,
    pub reduce_motion_env: bool,
    pub loading_started_at: f64,

    // Motion tracking for lyrics / queue drag / toasts.
    pub lyrics_active_line: usize,
    pub lyrics_active_since: f64,
    pub queue_drag_target: Option<usize>,
    pub toast_drag: Option<(u64, f32, f32)>,
    pub toast_exiting: std::collections::BTreeMap<u64, f64>,
    pub wgpu: Option<eframe::egui_wgpu::RenderState>,
    pub veil_uploaded_url: String,

    // Backdrop blur: one-shot blurred screenshot behind dialog/profile modals.
    pub blur_shot: Arc<Mutex<Option<ColorImage>>>,
    pub blur_tex: Option<egui::TextureHandle>,
    pub blur_key: String,
    pub blur_requested: Option<(String, f64)>,
    pub blur_waiting: bool,

    // Passive animation tracking.
    pub home_hint_clicked: bool,
    pub search_loading_at: f64,
    pub menu_exit: Option<f64>,
    pub lyrics_notch_at: f64,
    pub lyrics_status_key: String,
    pub lyrics_status_at: f64,
    pub player_paused: bool,
    pub player_paused_at: f64,
    pub player_timeline_ms: f64,
    pub player_timeline_from: f64,
    pub player_timeline_target: f64,
    pub player_timeline_at: f64,
    pub player_scrub: bool,
    pub fullscreen_opened_at: f64,
    pub fs_was_open: bool,
    pub hover_tip_focus: bool,
    pub hover_since_typed: Option<f64>,
    pub forced_tip: Option<(String, Rect)>,

    // Snapshot caches keep blocking real-backend fetches off every frame.
    pub home_cache: Option<Result<HomeData, String>>,
    pub library_cache: Option<(LibraryData, Option<String>)>,
    pub profile_cache: Option<Result<User, String>>,
    pub route_cache_key: String,
    pub playlist_cache: Option<Result<PlaylistDetails, String>>,
    pub album_cache: Option<Result<AlbumDetails, String>>,
    pub artist_cache: Option<Result<ArtistDetails, String>>,
    pub liked_cache: Option<Result<PlaylistDetails, String>>,
    pub local_cache: Option<Result<Vec<Track>, String>>,
    pub show_cache: Option<Result<ShowDetails, String>>,
    pub audiobook_cache: Option<Result<AudiobookDetails, String>>,
    pub saved_shows_cache: Option<Vec<Show>>,
    pub saved_audiobooks_cache: Option<Vec<Audiobook>>,
    pub snapshot_cache_at: f64,
}

impl SplineApp {
    pub(crate) fn current_loading_label(&self, player: &PlaybackState, now: f64) -> Option<String> {
        let elapsed = self
            .play_loading_since
            .map_or(0, |started| (now - started).max(0.0).floor() as u64);
        playback_loading_label(player, elapsed)
    }

    /// True while the rate-limit countdown blocks manual retries.
    pub(crate) fn rate_limit_blocked(&self) -> bool {
        self.backend.rate_limit_hold() && self.backend.rate_limit_remaining_secs() > 0
    }

    /// Best-effort Spotify host for the last visible error. Core does not
    /// expose a public last-HTTP-host field, so scan known error text and
    /// captured log lines.
    pub(crate) fn last_error_host(
        &self,
        snap: &Snapshot,
        offline_reason: Option<&str>,
    ) -> Option<String> {
        for text in [
            self.playback_error.as_deref(),
            self.last_playback_error.as_deref(),
            offline_reason,
            snap.library_error.as_deref(),
            self.search_error.as_deref(),
            self.lyrics_error.as_deref(),
            snap.home.as_ref().err().map(String::as_str),
            snap.profile.as_ref().err().map(String::as_str),
            snap.playlist
                .as_ref()
                .and_then(|res| res.as_ref().err())
                .map(String::as_str),
            snap.album
                .as_ref()
                .and_then(|res| res.as_ref().err())
                .map(String::as_str),
            snap.artist
                .as_ref()
                .and_then(|res| res.as_ref().err())
                .map(String::as_str),
            snap.liked
                .as_ref()
                .and_then(|res| res.as_ref().err())
                .map(String::as_str),
            snap.local
                .as_ref()
                .and_then(|res| res.as_ref().err())
                .map(String::as_str),
            snap.show
                .as_ref()
                .and_then(|res| res.as_ref().err())
                .map(String::as_str),
            snap.audiobook
                .as_ref()
                .and_then(|res| res.as_ref().err())
                .map(String::as_str),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(host) = crate::logging::spotify_host_in_text(text) {
                return Some(host);
            }
        }
        crate::logging::last_error_host()
    }

    fn clear_playback_error(&mut self) {
        self.playback_error = None;
        self.playback_error_tracks_backend = false;
        self.last_playback_error = None;
    }

    fn dismiss_rate_limit_toasts(&mut self) {
        let before = self.toasts.len();
        self.toasts
            .retain(|t| !t.rate_limit && !is_rate_limit_text(&t.desc));
        if self.toasts.len() == before {
            return;
        }
        let live: Vec<u64> = self.toasts.iter().map(|t| t.id).collect();
        self.toast_exiting.retain(|id, _| live.contains(id));
        if self
            .toast_drag
            .is_some_and(|(id, _, _)| !live.contains(&id))
        {
            self.toast_drag = None;
        }
    }

    /// Drop cached failures and reset failed UI state before one retry probe.
    fn clear_error_caches(&mut self) {
        self.home_cache = None;
        self.library_cache = None;
        self.profile_cache = None;
        self.playlist_cache = None;
        self.album_cache = None;
        self.artist_cache = None;
        self.liked_cache = None;
        self.local_cache = None;
        self.show_cache = None;
        self.audiobook_cache = None;
        self.saved_shows_cache = None;
        self.saved_audiobooks_cache = None;
        self.lyrics_loaded_uri.clear();
        self.lyrics = None;
        self.lyrics_error = None;
        self.search_error = None;
        self.search_loading = false;
        self.search_loading_more = false;
        self.search_executed_query.clear();
        self.search_executed_filter = None;
        self.search_debounce_at = 0.0;
        self.browse_cache = None;
        self.browse_page_cache = None;
        self.browse_more_pending = None;
        self.recommendations_cache = None;
        self.related_cache = None;
        self.credits_cache = None;
        self.user_profile_cache = None;
        self.followed_users_cache = None;
        self.followed_at = -100.0;
        self.account_info_cache = None;
        self.account_at = -100.0;
        self.npv_cache = None;
        self.friends_cache = None;
        self.friends_at = -100.0;
        self.friends_loaded = false;
        self.cache_info_cache = None;
        self.cache_at = -100.0;
        self.invalidate_snapshot();
    }

    fn retry_all_failed(&mut self) {
        self.backend.retry_failed();
        self.clear_error_caches();
        self.dismiss_rate_limit_toasts();
    }

    /// Replay the last play attempt after a rate-limit or error retry.
    fn replay_playback_after_retry(&mut self, toast_if_empty: bool) {
        self.clear_playback_error();
        if let Some((uri, context)) = self.last_play_request.clone() {
            tracing::info!(target: "spline::playback", uri = %uri, "retry playback");
            self.play_context(&uri, context.as_deref());
            return;
        }
        let player = self.backend.player_state();
        if player.track.is_some() {
            self.last_play_request_at = self.now;
            self.play_log_seq = crate::logging::log_mark();
            if let Err(err) = self.backend.play() {
                self.report_playback_error("Could not play", err, false);
            }
        } else if toast_if_empty {
            self.push_toast(
                "Nothing to retry",
                "Pick a track or album to start playback.",
                None,
                None,
            );
        }
    }

    fn report_playback_error(&mut self, title: &'static str, message: String, from_backend: bool) {
        let raw_error = message;
        let detail = crate::logging::engine_error_detail_since(self.play_log_seq);
        let message = enrich_playback_error_message(&raw_error, detail.as_deref());
        let hold = self.backend.rate_limit_hold();
        let remaining = self.backend.rate_limit_remaining_secs();
        let shown = playback_error_toast_text(&message, hold, remaining);
        self.last_playback_error = Some(raw_error);
        self.playback_error = Some(shown.clone());
        self.playback_error_tracks_backend = from_backend;
        tracing::error!(target: "spline::playback", error = %shown, "playback failed");
        self.push_error_toast(title, &shown);
    }

    /// Refresh live countdown text and run one safe auto retry when the hold
    /// countdown finishes. Call once per UI frame from the poll loop.
    fn poll_rate_limit(&mut self) {
        let mut hold = self.backend.rate_limit_hold();
        let mut remaining = self.backend.rate_limit_remaining_secs();
        if !hold {
            self.rate_limit_auto_retried = false;
            self.rate_limit_logged = false;
        } else if remaining > 0 {
            self.rate_limit_auto_retried = false;
            if !self.rate_limit_logged {
                self.rate_limit_logged = true;
                tracing::warn!(
                    target: "spline::rate_limit",
                    remaining,
                    "spline: Spotify rate limit hold active"
                );
            }
        }
        if rate_limit_auto_retry_due(hold, remaining, self.rate_limit_auto_retried) {
            self.rate_limit_auto_retried = true;
            self.rate_limit_logged = false;
            tracing::info!(
                target: "spline::rate_limit",
                "spline: Spotify rate limit hold ended; auto retry"
            );
            let playback_rate = self
                .playback_error
                .as_deref()
                .is_some_and(is_rate_limit_text)
                || self
                    .last_playback_error
                    .as_deref()
                    .is_some_and(is_rate_limit_text);
            let replay_target =
                self.last_play_request.is_some() || self.backend.player_state().track.is_some();
            self.retry_all_failed();
            if playback_rate {
                if replay_target {
                    self.replay_playback_after_retry(false);
                } else {
                    self.clear_playback_error();
                }
            }
            hold = self.backend.rate_limit_hold();
            remaining = self.backend.rate_limit_remaining_secs();
        }
        self.sync_rate_limit_ui(hold, remaining);
    }

    fn sync_rate_limit_ui(&mut self, hold: bool, remaining: u64) {
        if let Some(error) = &self.playback_error {
            if is_rate_limit_text(error) {
                let shown = format_error_message(error, hold, remaining);
                if *error != shown {
                    self.playback_error = Some(shown);
                }
            }
        }
        for toast in &mut self.toasts {
            if !toast.rate_limit && !is_rate_limit_text(&toast.desc) {
                continue;
            }
            toast.rate_limit = true;
            let shown = format_error_message(&toast.desc, hold, remaining);
            if toast.desc != shown {
                if matches!(toast.action, Some(Action::CopyText(_))) {
                    toast.action = Some(Action::CopyText(shown.clone()));
                }
                toast.desc = shown;
            }
        }
    }

    fn poll_playback_feedback(&mut self) {
        let player = self.backend.player_state();
        if player.loading || player.buffering {
            // A new play attempt replaces the old failed state.
            self.playback_error = None;
            self.playback_error_tracks_backend = false;
        }
        match self.backend.playback_error() {
            Some(error) => {
                if self.last_playback_error.as_deref() == Some(error.as_str()) {
                    return;
                }
                self.report_playback_error("Could not play", error, true);
            }
            None => {
                // Let a later failure with the same message show again.
                self.last_playback_error = None;
                if self.playback_error_tracks_backend {
                    self.playback_error = None;
                    self.playback_error_tracks_backend = false;
                }
            }
        }
    }

    /// Retry the last requested playback after a failure.
    pub fn retry_playback(&mut self) {
        if self.rate_limit_blocked() {
            return;
        }
        self.state_override = None;
        self.retry_all_failed();
        self.replay_playback_after_retry(true);
    }

    fn push_error_toast(&mut self, title: &str, shown: &str) {
        self.toast_seq += 1;
        let toast = error_toast_state(self.toast_seq, title, shown, self.now);
        self.toasts.push(toast);
        while self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn new(
        cc: &eframe::CreationContext<'_>,
        backend: Box<dyn Backend>,
        theme_mode: ThemeMode,
    ) -> Self {
        fonts::install(&cc.egui_ctx);
        let (theme, theme_source) = theme::load_runtime_theme(theme_mode);
        let disable_effects = std::env::var("SPLINE_DISABLE_EFFECTS").ok();
        let effects_enabled = effects_enabled_from(disable_effects.as_deref());
        let effects_ready = effects_enabled
            && cc
                .wgpu_render_state
                .as_ref()
                .is_some_and(|rs| effects::init(rs) && effects::init_veil(rs));
        let start_time = cc.egui_ctx.input(|i| i.time);
        let exit_after_ms = std::env::var("SPLINE_EXIT_AFTER_MS")
            .ok()
            .and_then(|v| v.parse::<f64>().ok());
        let backend_name = std::env::var("SPLINE_BACKEND").unwrap_or_else(|_| "real".into());
        tracing::info!(
            backend = %backend_name,
            theme = %theme_source,
            mode = ?theme_mode,
            wgpu_effects = effects_ready,
            "spline: app created"
        );

        let player = backend.player_state();
        let first_uri = player.track.as_ref().map_or_default(|t| t.uri.clone());
        let first_notified_uri = first_uri.clone();
        let first_cover = player.track.as_ref().map_or_default(|t| t.cover.clone());
        let settings = Settings {
            theme_mode,
            ..Settings::default()
        };
        let audio_settings = backend.get_audio_settings();
        let cache_path = backend.get_cache_path();
        let native = Native::new(
            settings.native_notifications,
            settings.native_tray,
            settings.native_hotkeys,
            settings.native_discord,
        );
        let wgpu = cc.wgpu_render_state.clone();
        let mut app = Self {
            backend,
            auth_gate: AuthGate::default(),
            theme: theme.clone(),
            theme_base: theme,
            theme_mode,
            theme_source,
            layout: LayoutMetrics::default(),
            route: Route::Home,
            history: vec![Route::Home],
            history_index: 0,
            route_start: start_time - 1.0,
            covers: CoverCache::default(),
            effects_ready,
            effects_enabled,
            start_time,
            exit_after_ms,
            logged_first_frame: false,
            frame_log: std::env::var("SPLINE_FRAME_LOG").is_ok_and(|v| v == "1"),
            frame_last: None,
            frame_count: 0,
            frame_total_ms: 0.0,
            frame_max_ms: 0.0,
            frame_warmup_max_ms: 0.0,
            frame_settled_count: 0,
            frame_settled_total_ms: 0.0,
            frame_settled_max_ms: 0.0,
            frame_settled_over_100: 0,
            now: start_time,
            dt: 0.016,
            search_open: false,
            search_t: 0.0,
            search_opened_at: start_time,
            search_query: String::new(),
            search_filter: SearchFilter::All,
            search_results: None,
            search_error: None,
            search_loading: false,
            search_has_more: false,
            search_loading_more: false,
            search_debounce_at: 0.0,
            search_debounce_query: String::new(),
            search_debounce_filter: None,
            search_executed_filter: None,
            search_executed_query: String::new(),
            search_selected: usize::MAX,
            search_focus_once: false,
            search_closed_at: None,
            search_scroll: ScrollState::default(),
            search_filter_x: 0.0,
            search_filter_y: 0.0,
            search_filter_w: 0.0,
            search_pill_init: false,
            queue_open: false,
            queue_t: 0.0,
            queue_scroll: ScrollState {
                tag: 1,
                ..Default::default()
            },
            queue_drag: None,
            queue_remove_pending: None,
            queue_was_open: false,
            fullscreen_open: false,
            fullscreen_t: 0.0,
            fs_scroll: 0.0,
            fs_free_until: 0.0,
            fs_hover_line: None,
            lyrics_uri: String::new(),
            lyrics_provider: None,
            lyrics_offset: 0,
            lyrics: None,
            lyrics_error: None,
            lyrics_loaded_uri: String::new(),
            settings,
            settings_open: false,
            settings_t: 0.0,
            settings_opened: 0.0,
            settings_tab: SettingsTab::Account,
            settings_search: String::new(),
            settings_scroll: 0.0,
            settings_pill: [0.0; 4],
            settings_pill_init: false,
            recording_shortcut: None,
            shortcut_scope: 0,
            profile_open: false,
            profile_t: 0.0,
            profile_opened: 0.0,
            dialog: None,
            dialog_t: 0.0,
            context_menu: None,
            toasts: Vec::new(),
            toast_seq: 0,
            hover: HoverTip::default(),
            next_hover: None,
            home_scroll: ScrollState {
                tag: 2,
                ..Default::default()
            },
            library_scroll: ScrollState {
                tag: 3,
                ..Default::default()
            },
            collection_scroll: ScrollState {
                tag: 4,
                ..Default::default()
            },
            artist_scroll: ScrollState {
                tag: 5,
                ..Default::default()
            },
            local_scroll: ScrollState {
                tag: 6,
                ..Default::default()
            },
            rail_scroll: ScrollState {
                tag: 24,
                ..Default::default()
            },
            shelf_scroll: BTreeMap::new(),
            scrollbar_tag_seq: 10,
            library_tab: LibraryTab::All,
            library_sort: SortMode::Default,
            library_view: ViewMode::Grid,
            library_query: String::new(),
            collection_query: String::new(),
            collection_sort: SortMode::Default,
            collection_show_search: false,
            collection_search_focus: false,
            collection_edit: None,
            collection_edit_focus: false,
            collection_sort_menu: false,
            library_sort_menu: false,
            artist_show_all: false,
            artist_about_open: false,
            artist_scroll_to_about: false,
            local_query: String::new(),
            local_folder: std::env::var("SPLINE_LOCAL_FOLDER").unwrap_or_default(),
            local_scan: None,
            local_scan_pending: None,
            show_more_pending: None,
            audiobook_more_pending: None,
            audio_settings,
            cache_path,
            mini_open: false,
            last_active_device: None,
            device_check_at: start_time,
            main_hidden: false,
            native,
            home_hint_hover_since: None,
            home_hint_dismissed: false,
            blend_source: None,
            blend_applying_until: None,
            blend_status: None,
            state_override: std::env::var("SPLINE_STATE").ok(),
            last_playback_error: None,
            playback_error: None,
            playback_error_tracks_backend: false,
            last_play_request: None,
            play_loading_since: None,
            pending_clipboard: None,
            play_log_seq: 0,
            play_was_loading: false,
            last_play_request_at: -100.0,
            rate_limit_auto_retried: false,
            rate_limit_logged: false,
            web_cookie_hint_toasted: false,
            browse_cache: None,
            browse_page_cache: None,
            browse_page_key: String::new(),
            browse_more_pending: None,
            browse_scroll: ScrollState {
                tag: 20,
                ..Default::default()
            },
            browse_page_scroll: ScrollState {
                tag: 21,
                ..Default::default()
            },
            radio_details: None,
            radio_pending: None,
            recommendations_cache: None,
            recommendations_key: String::new(),
            related_cache: None,
            related_key: String::new(),
            credits_cache: None,
            credits_key: String::new(),
            user_profile_cache: None,
            user_profile_key: String::new(),
            user_scroll: ScrollState {
                tag: 22,
                ..Default::default()
            },
            followed_users_cache: None,
            followed_at: -100.0,
            follow_pending: None,
            account_info_cache: None,
            account_at: -100.0,
            web_cookie_input: String::new(),
            cookie_pending: None,
            side_open: false,
            side_t: 0.0,
            side_tab: SideTab::NowPlaying,
            side_scroll: ScrollState {
                tag: 23,
                ..Default::default()
            },
            side_was_open: false,
            friends_cache: None,
            friends_at: -100.0,
            friends_loaded: false,
            friends_was_focused: false,
            friend_hidden: BTreeMap::new(),
            friend_hide_pending: None,
            npv_cache: None,
            npv_key: String::new(),
            cache_info_cache: None,
            cache_at: -100.0,
            cache_clear_pending: false,
            prefetch_pending: None,
            queue_clear_pending: false,
            queue_reorder_pending: None,
            queue_undo_pending: None,
            last_track_uri: first_uri,
            last_notified_track_uri: first_notified_uri,
            track_changed_at: start_time - 1.0,
            last_cover_url: first_cover.clone(),
            prev_cover_url: String::new(),
            cover_changed_at: start_time - 1.0,
            volume_last_nonzero: 0.72,
            reduce_motion_env: std::env::var("SPLINE_REDUCED_MOTION").is_ok(),
            loading_started_at: start_time,
            lyrics_active_line: usize::MAX,
            lyrics_active_since: start_time,
            queue_drag_target: None,
            toast_drag: None,
            toast_exiting: BTreeMap::new(),
            wgpu,
            veil_uploaded_url: String::new(),
            blur_shot: Arc::new(Mutex::new(None)),
            blur_tex: None,
            blur_key: String::new(),
            blur_requested: None,
            blur_waiting: false,
            home_hint_clicked: std::env::var("SPLINE_HINT_CLICKED").is_ok(),
            search_loading_at: start_time,
            menu_exit: None,
            lyrics_notch_at: start_time,
            lyrics_status_key: String::new(),
            lyrics_status_at: start_time,
            player_paused: player.paused,
            player_paused_at: start_time - 1.0,
            player_timeline_ms: player.progress_ms as f64,
            player_timeline_from: player.progress_ms as f64,
            player_timeline_target: player.progress_ms as f64,
            player_timeline_at: start_time - 1.0,
            player_scrub: false,
            fullscreen_opened_at: start_time,
            fs_was_open: false,
            hover_tip_focus: false,
            hover_since_typed: None,
            forced_tip: None,
            home_cache: None,
            library_cache: None,
            profile_cache: None,
            route_cache_key: String::new(),
            playlist_cache: None,
            album_cache: None,
            artist_cache: None,
            liked_cache: None,
            local_cache: None,
            show_cache: None,
            audiobook_cache: None,
            saved_shows_cache: None,
            saved_audiobooks_cache: None,
            snapshot_cache_at: -100.0,
        };
        if let Ok(error) = std::env::var("SPLINE_PLAY_ERROR") {
            let error = error.replace("%20", " ");
            let error = error.trim().to_string();
            if !error.is_empty() {
                app.playback_error = Some(error.clone());
                app.push_error_toast("Could not play", &error);
            }
        }
        if std::env::var("SPLINE_MOCK_SIGNED_OUT").is_ok_and(|v| v == "1") {
            if let Ok(err) = std::env::var("SPLINE_GATE_ERROR") {
                app.auth_gate.error = Some(err);
            }
            if std::env::var("SPLINE_GATE_WAITING").is_ok_and(|v| v == "1") {
                app.auth_gate.phase = crate::auth::AuthPhase::Waiting;
                app.auth_gate.error = None;
            }
        } else if let Ok(err) = std::env::var("SPLINE_GATE_ERROR") {
            app.auth_gate.error = Some(err);
        }
        app.apply_scene();
        app
    }

    fn apply_scene(&mut self) {
        let mut spec_text = std::env::var("SPLINE_SCENE").unwrap_or_default();
        if spec_text.is_empty() {
            if let Some(arg) = std::env::args().nth(1) {
                spec_text = arg;
            }
        }
        if spec_text.is_empty() {
            return;
        }
        let spec = parse_scene(&spec_text);
        if spec_text.trim() == "tooltip" {
            let cx = self.layout.inset + self.layout.rail_width / 2.0;
            let top = self.layout.inset + 11.0 + self.layout.rail_logo + 9.0 + 8.0;
            let rect = Rect::from_min_size(
                pos2(cx - self.layout.rail_item_width / 2.0, top),
                vec2(self.layout.rail_item_width, self.layout.rail_item_height),
            );
            self.forced_tip = Some(("Home".to_string(), rect));
        }
        if let Some(route) = spec.route {
            self.route = route.clone();
            self.history = vec![route];
            self.history_index = 0;
        }
        if let Some(overlay) = &spec.overlay {
            match overlay.as_str() {
                "search" => {
                    self.open_search(self.now);
                    if let Ok(q) = std::env::var("SPLINE_QUERY") {
                        self.search_query = q;
                    }
                }
                "queue" => self.queue_open = true,
                "fullscreen" => {
                    self.fullscreen_open = true;
                }
                "fullscreen-none" => {
                    let _ = self.backend.play_uri("spotify:track:glass-09-none", None);
                    let _ = self.backend.seek(42_000);
                    let _ = self.backend.pause();
                    self.fullscreen_open = true;
                }
                "fullscreen-error" => {
                    let _ = self.backend.play_uri("spotify:track:night-07-err", None);
                    let _ = self.backend.seek(42_000);
                    let _ = self.backend.pause();
                    self.fullscreen_open = true;
                }
                "fullscreen-inst" => {
                    let _ = self.backend.play_uri("spotify:track:glass-05-inst", None);
                    let _ = self.backend.seek(42_000);
                    let _ = self.backend.pause();
                    self.fullscreen_open = true;
                }
                "settings" => self.open_settings(self.now),
                "profile" => self.open_profile(self.now),
                "miniplayer" => self.mini_open = true,
                "nowplaying" => {
                    self.side_open = true;
                    self.side_was_open = true;
                    self.side_tab = SideTab::NowPlaying;
                    self.side_t = 1.0;
                }
                "friends" => {
                    self.side_open = true;
                    self.side_was_open = true;
                    self.side_tab = SideTab::Friends;
                    self.side_t = 1.0;
                }
                _ => {}
            }
        }
        if let Ok(q) = std::env::var("SPLINE_SETTINGS_QUERY") {
            self.settings_search = q;
        }
        if let Ok(v) = std::env::var("SPLINE_SETTINGS_SCROLL") {
            if let Ok(scroll) = v.parse::<f32>() {
                self.settings_scroll = scroll;
            }
        }
        if std::env::var("SPLINE_LIBRARY_VIEW").is_ok_and(|v| v == "list") {
            self.library_view = ViewMode::List;
        }
        if let Ok(tab) = std::env::var("SPLINE_LIBRARY_TAB") {
            self.library_tab = match tab.as_str() {
                "playlists" => LibraryTab::Playlists,
                "albums" => LibraryTab::Albums,
                "artists" => LibraryTab::Artists,
                "shows" => LibraryTab::Shows,
                "audiobooks" => LibraryTab::Audiobooks,
                _ => LibraryTab::All,
            };
        }
        if let Ok(filter) = std::env::var("SPLINE_SEARCH_FILTER") {
            self.search_filter = match filter.as_str() {
                "songs" => SearchFilter::Songs,
                "artists" => SearchFilter::Artists,
                "albums" => SearchFilter::Albums,
                "playlists" => SearchFilter::Playlists,
                "users" => SearchFilter::Users,
                "shows" => SearchFilter::Shows,
                "episodes" => SearchFilter::Episodes,
                "audiobooks" => SearchFilter::Audiobooks,
                _ => SearchFilter::All,
            };
        }
        if let Ok(q) = std::env::var("SPLINE_LOCAL_FOLDER") {
            self.local_folder = q;
        }
        if let Ok(folder) = std::env::var("SPLINE_LOCAL_FOLDER") {
            match self.backend.local_scan(&folder) {
                Err(err) if is_loading_error(&err) => {
                    self.local_scan = None;
                    self.local_scan_pending = Some(folder);
                }
                other => self.local_scan = Some(other),
            }
        }
        if let Ok(tab) = std::env::var("SPLINE_SETTINGS_TAB") {
            self.settings_tab = match tab.as_str() {
                "appearance" => SettingsTab::Appearance,
                "playback" => SettingsTab::Playback,
                "shortcuts" => SettingsTab::Shortcuts,
                "desktop" => SettingsTab::Desktop,
                "diagnostics" => SettingsTab::Diagnostics,
                "about" => SettingsTab::About,
                _ => SettingsTab::Account,
            };
        }
        if let Ok(tab) = std::env::var("SPLINE_SIDE_TAB") {
            self.side_open = true;
            self.side_was_open = true;
            self.side_t = 1.0;
            self.side_tab = match tab.as_str() {
                "friends" => SideTab::Friends,
                _ => SideTab::NowPlaying,
            };
        }
        if std::env::var("SPLINE_TOAST").is_ok() {
            self.push_toast(
                "Link copied",
                "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
                None,
                None,
            );
        }
        if std::env::var("SPLINE_TOAST_STACK").is_ok() {
            self.push_toast("Playlist created", "Late Night Focus", None, None);
            self.push_toast("Saved to Liked Songs", "Quiet Hours", None, None);
            self.push_toast(
                "Removed from queue",
                "Paper Moon",
                Some("Undo"),
                Some(Action::None),
            );
        }
        if std::env::var("SPLINE_MENU").is_ok() {
            if let Some(track) = self.backend.player_state().track {
                let items = self.track_menu(&track, "screenshot", None);
                let now = self.now;
                self.open_context_menu(pos2(360.0, 380.0), items, now);
            }
        }
        if let Some(dialog) = &spec.dialog {
            let track = self.backend.player_state().track;
            let kind = match dialog.as_str() {
                "create" => DialogKind::CreatePlaylist { tracks: vec![] },
                "edit" => DialogKind::EditPlaylist {
                    id: "late-night-focus".into(),
                },
                "add" => DialogKind::AddToPlaylist {
                    tracks: track.into_iter().collect(),
                },
                "share" => DialogKind::Share {
                    name: "Late Night Focus".into(),
                    uri: "spotify:playlist:late-night-focus".into(),
                },
                "blend" => DialogKind::BlendSettings,
                "stats" => DialogKind::StatsNerds,
                "report" => DialogKind::ReportLyrics {
                    track_uri: track.map_or_default(|t| t.uri),
                },
                "aboutartist" | "artist-about" => DialogKind::AboutArtist {
                    artist_id: "nova".into(),
                },
                "confirm" => DialogKind::Confirm {
                    title: "Remove from Liked Songs?".into(),
                    desc: "This track will be removed from your Liked Songs.".into(),
                    confirm: "Remove".into(),
                    danger: true,
                    then: Action::None.then(),
                },
                "importtracks" | "import" => DialogKind::ImportTracks {
                    playlist_id: "late-night-focus".into(),
                },
                "credits" => DialogKind::Credits {
                    track_uri: track.as_ref().map_or_default(|t| t.uri.clone()),
                    track_name: track.as_ref().map_or_default(|t| t.name.clone()),
                },
                _ => DialogKind::CreatePlaylist { tracks: vec![] },
            };
            let prev_dialog = self.dialog.as_ref().map(|d| d.kind.clone());
            self.open_dialog(kind, self.now);
            if dialog == "credits" && prev_dialog.is_none() {
                // Credits data is fetched through the normal frame poll.
            }
            if matches!(dialog.as_str(), "blend" | "blend-joined")
                && std::env::var("SPLINE_BLEND_JOINED").is_ok()
            {
                if let Ok(info) = self
                    .backend
                    .blend_join("https://open.spotify.com/blend/taste-match/SplineMockBlend01")
                {
                    if let Some(d) = self.dialog.as_mut() {
                        d.blend_info = Some(info);
                    }
                }
            }
        }
        if spec_text.trim() == "radio" {
            let seed = self.backend.player_state().track.as_ref().map_or_else(
                || ("spotify:track:glass-01".into(), "Neon".into()),
                |t| (t.uri.clone(), t.name.clone()),
            );
            match self.backend.radio_for_seed(&seed.0) {
                Ok(details) => {
                    let id = details
                        .playlist
                        .uri
                        .strip_prefix("spotify:playlist:")
                        .unwrap_or(&details.playlist.id)
                        .to_string();
                    self.radio_details = Some(details);
                    let route = Route::Playlist(id);
                    self.route = route.clone();
                    self.history = vec![route];
                    self.history_index = 0;
                }
                Err(err) if is_loading_error(&err) => {
                    self.radio_pending = Some(seed);
                }
                Err(err) => {
                    self.push_toast("Could not start radio", err, None, None);
                }
            }
        }
        if let Ok(v) = std::env::var("SPLINE_ARTIST_SCROLL") {
            if let Ok(scroll) = v.parse::<f32>() {
                self.artist_scroll.offset = scroll;
            }
        }
        if let Ok(v) = std::env::var("SPLINE_COLLECTION_SCROLL") {
            if let Ok(scroll) = v.parse::<f32>() {
                self.collection_scroll.offset = scroll;
            }
        }
        if let Ok(v) = std::env::var("SPLINE_BROWSE_SCROLL") {
            if let Ok(scroll) = v.parse::<f32>() {
                self.browse_page_scroll.offset = scroll;
                self.browse_scroll.offset = scroll;
            }
        }
        if let Ok(v) = std::env::var("SPLINE_USER_SCROLL") {
            if let Ok(scroll) = v.parse::<f32>() {
                self.user_scroll.offset = scroll;
            }
        }
        if let Ok(v) = std::env::var("SPLINE_SIDE_SCROLL") {
            if let Ok(scroll) = v.parse::<f32>() {
                self.side_scroll.offset = scroll;
            }
        }
    }

    pub fn reduced(&self) -> bool {
        self.settings.reduce_motion || self.reduce_motion_env
    }

    pub fn state_is(&self, s: &str) -> bool {
        self.state_override.as_deref() == Some(s)
    }

    pub fn apply_accent(&mut self) {
        let base = self.theme_base.clone();
        self.theme = base;
        let shift = self.settings.accent_hue.unwrap_or(0.0);
        let base_rgb = match self.theme_mode {
            ThemeMode::Dark => self.settings.accent.dark_color(),
            ThemeMode::Light => self.settings.accent.light_color(),
        };
        let accent_rgb = rotate_hue_rgb(base_rgb, shift);
        let accent = Color::rgb(accent_rgb[0], accent_rgb[1], accent_rgb[2]);
        let text_color = match self.theme_mode {
            ThemeMode::Dark => accent,
            ThemeMode::Light => {
                if self.settings.accent == AccentId::Cobalt {
                    let t = rotate_hue_rgb([0x24, 0x43, 0xd4], shift);
                    Color::rgb(t[0], t[1], t[2])
                } else {
                    accent
                }
            }
        };
        self.theme.accent = accent;
        self.theme.accent_text = text_color;
    }

    pub fn set_theme(&mut self, mode: ThemeMode) {
        self.settings.theme_mode = mode;
        self.theme_mode = mode;
        let (tokens, source) = theme::load_runtime_theme(mode);
        self.theme_base = tokens;
        self.theme_source = source;
        self.apply_accent();
    }

    pub fn navigate(&mut self, route: Route) {
        if self.route == route {
            self.route_start = self.now;
            self.reset_route_scroll();
            return;
        }
        self.history.truncate(self.history_index + 1);
        self.history.push(route.clone());
        self.history_index = self.history.len() - 1;
        self.route = route;
        self.route_start = self.now;
        self.queue_open = false;
        self.search_open = false;
        self.fullscreen_open = false;
        self.context_menu = None;
        self.collection_edit = None;
        self.collection_query.clear();
        self.collection_sort = SortMode::Default;
        self.collection_show_search = false;
        self.collection_scroll.offset = 0.0;
        self.artist_show_all = false;
        self.artist_about_open = false;
        self.reset_route_scroll();
    }

    fn reset_route_scroll(&mut self) {
        match self.route {
            Route::Home => {
                self.home_scroll.offset = 0.0;
                for s in self.shelf_scroll.values_mut() {
                    s.offset = 0.0;
                }
            }
            Route::Browse => self.browse_scroll.offset = 0.0,
            Route::BrowsePage(_) => self.browse_page_scroll.offset = 0.0,
            Route::Library => self.library_scroll.offset = 0.0,
            Route::Playlist(_) | Route::Album(_) | Route::Liked => {
                self.collection_scroll.offset = 0.0;
            }
            Route::Artist(_) => self.artist_scroll.offset = 0.0,
            Route::Show(_) | Route::Audiobook(_) => self.collection_scroll.offset = 0.0,
            Route::LocalFiles => self.local_scroll.offset = 0.0,
            Route::User(_) => self.user_scroll.offset = 0.0,
        }
    }

    pub fn go_back(&mut self) {
        if self.history_index > 0 {
            self.history_index -= 1;
            self.route = self.history[self.history_index].clone();
            self.route_start = self.now;
            self.queue_open = false;
            self.search_open = false;
            self.fullscreen_open = false;
            self.collection_edit = None;
        }
    }

    pub fn go_forward(&mut self) {
        if self.history_index + 1 < self.history.len() {
            self.history_index += 1;
            self.route = self.history[self.history_index].clone();
            self.route_start = self.now;
            self.queue_open = false;
            self.search_open = false;
            self.fullscreen_open = false;
        }
    }

    pub fn can_back(&self) -> bool {
        self.history_index > 0
    }

    pub fn can_forward(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }

    pub fn open_settings(&mut self, now: f64) {
        self.settings_open = true;
        self.settings_opened = now;
        self.settings_pill_init = false;
        self.settings_scroll = 0.0;
        self.context_menu = None;
        self.search_open = false;
        self.profile_open = false;
        self.dialog = None;
    }

    pub fn open_profile(&mut self, now: f64) {
        self.profile_open = true;
        self.profile_opened = now;
        self.context_menu = None;
        self.settings_open = false;
    }

    pub fn open_search(&mut self, now: f64) {
        if !self.search_open {
            self.search_opened_at = now;
        }
        self.search_open = true;
        self.search_focus_once = true;
        self.context_menu = None;
        self.settings_open = false;
        self.profile_open = false;
        self.dialog = None;
        if let Some(closed) = self.search_closed_at {
            if now - closed > 60.0 {
                self.search_query.clear();
                self.search_results = None;
            }
        }
        self.search_closed_at = None;
    }

    pub fn close_search(&mut self, now: f64) {
        if self.search_open {
            self.search_open = false;
            self.search_focus_once = false;
            self.search_closed_at = Some(now);
        }
    }

    pub fn open_dialog(&mut self, kind: DialogKind, now: f64) {
        let mut state = DialogState::new(kind, now);
        if let DialogKind::EditPlaylist { id } = &state.kind {
            if let Ok(d) = self.backend.playlist_get(id) {
                state.input_name = d.playlist.name.clone();
                state.input_desc = d.playlist.description.clone().unwrap_or_default();
                state.visibility_public = d.playlist.is_public.unwrap_or(true);
            }
        }
        if let DialogKind::ReportLyrics { .. } = &state.kind {
            state.input_issue = "Timing or sync".into();
        }
        if let DialogKind::Share { .. } = &state.kind {
            state.input_report = "Copied to clipboard".into();
        }
        self.dialog = Some(state);
        self.context_menu = None;
        self.search_open = false;
        self.settings_open = false;
        self.profile_open = false;
    }

    pub fn close_dialog(&mut self) {
        self.dialog = None;
    }

    pub fn open_context_menu(&mut self, pos: egui::Pos2, items: Vec<MenuItem>, now: f64) {
        self.context_menu = Some(ContextMenuState {
            pos,
            items,
            opened: now,
        });
    }

    pub fn push_toast(
        &mut self,
        title: impl Into<String>,
        desc: impl Into<String>,
        action_label: Option<&'static str>,
        action: Option<Action>,
    ) {
        self.toast_seq += 1;
        let now = self.now;
        let desc: String = desc.into();
        let rate_limit = is_rate_limit_text(&desc);
        let desc = if rate_limit {
            let hold = self.backend.rate_limit_hold();
            let remaining = self.backend.rate_limit_remaining_secs();
            format_error_message(&desc, hold, remaining)
        } else {
            desc
        };
        self.toasts.push(ToastState {
            id: self.toast_seq,
            title: title.into(),
            desc,
            action_label,
            action,
            created: now,
            kind: "info",
            rate_limit,
        });
        while self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn tip(&mut self, ui: &egui::Ui, text: &str, rect: Rect) {
        if self.settings_open || self.profile_open || self.dialog.is_some() {
            return;
        }
        if !ui.rect_contains_pointer(rect) {
            return;
        }
        let now = ui.input(|i| i.time);
        let since = if self.hover.text == text && self.hover.rect == rect {
            self.hover.since
        } else {
            now
        };
        self.next_hover = Some(HoverTip {
            text: text.to_string(),
            rect,
            since,
            focus: false,
        });
    }

    /// Focus-anchored tooltip (centered arrow). Shows only while the element
    /// holds keyboard focus and no modal is open.
    pub fn tip_focus(&mut self, ui: &egui::Ui, text: &str, rect: Rect, focused: bool) {
        if !focused || self.settings_open || self.profile_open || self.dialog.is_some() {
            return;
        }
        let now = ui.input(|i| i.time);
        if self.next_hover.is_some() {
            return;
        }
        let since = if self.hover.text == text && self.hover.rect == rect {
            self.hover.since
        } else {
            now
        };
        self.next_hover = Some(HoverTip {
            text: text.to_string(),
            rect,
            since,
            focus: true,
        });
    }

    fn snapshot(&mut self, now: f64) -> Snapshot {
        let mut player = self.backend.player_state();
        if self.state_is("play-loading") {
            player.loading = true;
        }
        let queue_visible =
            self.queue_open || (self.side_open && self.side_tab == SideTab::NowPlaying);
        self.backend.set_queue_visible(queue_visible);
        let queue = self.backend.queue_state();
        let rate_limit_hold = self.backend.rate_limit_hold();
        let rate_limit_remaining_secs = self.backend.rate_limit_remaining_secs();

        // Backend reads are non-blocking cached reads (the real backend runs
        // behind WorkerBackend). Loading misses return LOADING_ERROR and the
        // UI shows its loading state. Only fetch the data the visible route
        // needs so startup does not fire a large request burst.
        let route = self.route.clone();
        let on_home = route == Route::Home;
        let on_library = route_needs_library(&route);

        let cached_library_error = self.library_cache.as_ref().and_then(|(_, err)| err.clone());
        let mut library = self
            .library_cache
            .as_ref()
            .map_or_else(empty_library, |(lib, _)| lib.clone());
        let mut library_error: Option<String> = None;
        let mut saved_shows = self.saved_shows_cache.clone().unwrap_or_default();
        let mut saved_audiobooks = self.saved_audiobooks_cache.clone().unwrap_or_default();
        let mut fetched_playlists = false;
        if on_library {
            let sections = library_sections_for_tab(self.library_tab);
            let mut errors: Vec<String> = Vec::new();
            if sections.liked {
                match self.backend.liked_details() {
                    Ok(details) => {
                        library.liked = details.playlist;
                        library.local_files = Some(
                            details
                                .track_list
                                .iter()
                                .filter(|t| t.is_local)
                                .cloned()
                                .collect(),
                        );
                    }
                    Err(err) => errors.push(err),
                }
            }
            if sections.playlists {
                fetched_playlists = true;
                let result = self.backend.library_playlists_result();
                if let Err(err) = &result {
                    errors.push(err.clone());
                }
                apply_rail_playlists(&mut library, result);
            }
            if sections.albums {
                match self.backend.library_albums_result() {
                    Ok(albums) => library.albums = albums,
                    Err(err) => errors.push(err),
                }
            }
            if sections.artists {
                match self.backend.library_artists_result() {
                    Ok(artists) => library.artists = artists,
                    Err(err) => errors.push(err),
                }
            }
            if sections.shows {
                match self.backend.saved_shows() {
                    Ok(shows) => {
                        saved_shows = shows;
                        self.saved_shows_cache = Some(saved_shows.clone());
                    }
                    Err(err) => errors.push(err),
                }
            }
            if sections.audiobooks {
                match self.backend.saved_audiobooks() {
                    Ok(books) => {
                        saved_audiobooks = books;
                        self.saved_audiobooks_cache = Some(saved_audiobooks.clone());
                    }
                    Err(err) => errors.push(err),
                }
            }
            library_error = errors
                .iter()
                .find(|err| !is_loading_error(err))
                .cloned()
                .or_else(|| {
                    if errors.iter().any(|err| is_loading_error(err)) {
                        Some(crate::backend_worker::LOADING_ERROR.to_string())
                    } else {
                        None
                    }
                });
        }
        // The rail shows playlists on every route, not only on the Library
        // page. Keep the last good list when the request fails or another
        // library tab is in error.
        if self.settings.sidebar_show && !fetched_playlists {
            let playlists = self.backend.library_playlists_result();
            apply_rail_playlists(&mut library, playlists);
        }
        let library_error = if self.state_is("error") && library_error.is_none() {
            Some("Could not load your library. Check your connection and try again.".into())
        } else {
            library_error
        };
        let cache_error = if on_library {
            library_error.clone()
        } else {
            cached_library_error
        };
        self.library_cache = Some((library.clone(), cache_error));

        let home = if self.state_is("error") {
            Err("Could not reach the Spline catalog. Check your connection and try again.".into())
        } else if self.state_is("empty") {
            Ok(HomeData {
                mixes: vec![],
                shelves: vec![],
                source_choices: vec![],
                blend_title: None,
                blend_subtitle: None,
                hint_seen: Some(true),
            })
        } else if on_home {
            match self.backend.home() {
                Ok(h) => {
                    self.home_cache = Some(Ok(h.clone()));
                    Ok(h)
                }
                Err(err) if is_loading_error(&err) => {
                    self.home_cache = Some(Err(err.clone()));
                    Err(err)
                }
                Err(err) => {
                    // Keep already rendered Home content if a refresh fails.
                    if let Some(Ok(previous)) = &self.home_cache {
                        if !previous.mixes.is_empty()
                            || previous.shelves.iter().any(|s| !s.items.is_empty())
                        {
                            Ok(previous.clone())
                        } else {
                            self.home_cache = Some(Err(err.clone()));
                            Err(err)
                        }
                    } else {
                        self.home_cache = Some(Err(err.clone()));
                        Err(err)
                    }
                }
            }
        } else {
            self.home_cache
                .clone()
                .unwrap_or_else(|| Err(crate::backend_worker::LOADING_ERROR.to_string()))
        };
        self.home_cache = Some(home.clone());

        let want_profile = on_home || on_library || self.profile_open || self.settings_open;
        let profile = if want_profile {
            self.backend.profile()
        } else {
            self.profile_cache
                .clone()
                .unwrap_or_else(|| Err(crate::backend_worker::LOADING_ERROR.to_string()))
        };
        self.profile_cache = Some(profile.clone());

        let route_key = format!("{:?}", self.route);
        if self.route_cache_key != route_key {
            self.route_cache_key = route_key;
            self.playlist_cache = None;
            self.album_cache = None;
            self.artist_cache = None;
            self.liked_cache = None;
            self.local_cache = None;
            self.show_cache = None;
            self.audiobook_cache = None;
            self.recommendations_cache = None;
            self.recommendations_key.clear();
            self.related_cache = None;
            self.related_key.clear();
            self.user_profile_cache = None;
            self.user_profile_key.clear();
            self.credits_cache = None;
            self.credits_key.clear();
        }

        match &self.route {
            Route::Playlist(id) => {
                if self.state_is("error") {
                    self.playlist_cache = Some(Err("Could not load this playlist.".into()));
                } else if self.state_is("loading") {
                    self.playlist_cache = None;
                } else if let Some(details) = self.radio_details.as_ref().filter(|d| {
                    d.playlist.id == *id || d.playlist.uri == format!("spotify:playlist:{id}")
                }) {
                    self.playlist_cache = Some(Ok(details.clone()));
                } else {
                    let res = self.backend.playlist_get(id);
                    self.playlist_cache = match res {
                        Ok(value) => Some(Ok(value)),
                        Err(err) if is_loading_error(&err) => None,
                        Err(err) => Some(Err(err)),
                    };
                }
            }
            _ => self.playlist_cache = None,
        }
        match &self.route {
            Route::Album(id) => {
                let res = self.backend.get_album(id);
                self.album_cache = match res {
                    Ok(value) => Some(Ok(value)),
                    Err(err) if is_loading_error(&err) => None,
                    Err(err) => Some(Err(err)),
                };
            }
            _ => self.album_cache = None,
        }
        match &self.route {
            Route::Artist(id) => {
                let res = self.backend.get_artist(id);
                self.artist_cache = match res {
                    Ok(value) => Some(Ok(value)),
                    Err(err) if is_loading_error(&err) => None,
                    Err(err) => Some(Err(err)),
                };
            }
            _ => self.artist_cache = None,
        }
        match &self.route {
            Route::Liked => {
                let res = self.backend.liked_details();
                self.liked_cache = match res {
                    Ok(value) => Some(Ok(value)),
                    Err(err) if is_loading_error(&err) => None,
                    Err(err) => Some(Err(err)),
                };
            }
            _ => self.liked_cache = None,
        }
        match &self.route {
            Route::LocalFiles => {
                let res = self.backend.local_tracks();
                self.local_cache = match res {
                    Ok(value) => Some(Ok(value)),
                    Err(err) if is_loading_error(&err) => None,
                    Err(err) => Some(Err(err)),
                };
            }
            _ => self.local_cache = None,
        }
        match &self.route {
            Route::Show(id) => {
                if self.state_is("error") {
                    self.show_cache = Some(Err("Could not load this show.".into()));
                } else if self.state_is("loading") {
                    self.show_cache = None;
                } else {
                    let old = self.show_cache.clone();
                    let res = self.backend.show_details(id);
                    self.show_cache = match res {
                        Ok(value) => Some(Ok(merge_show_details(old.as_ref(), value))),
                        Err(err) if is_loading_error(&err) => None,
                        Err(err) => Some(Err(err)),
                    };
                }
            }
            _ => self.show_cache = None,
        }
        match &self.route {
            Route::Audiobook(id) => {
                if self.state_is("error") {
                    self.audiobook_cache = Some(Err("Could not load this audiobook.".into()));
                } else if self.state_is("loading") {
                    self.audiobook_cache = None;
                } else {
                    let old = self.audiobook_cache.clone();
                    let res = self.backend.audiobook_details(id);
                    self.audiobook_cache = match res {
                        Ok(value) => Some(Ok(merge_audiobook_details(old.as_ref(), value))),
                        Err(err) if is_loading_error(&err) => None,
                        Err(err) => Some(Err(err)),
                    };
                }
            }
            _ => self.audiobook_cache = None,
        }

        // Refresh lyrics when the track or provider changes.
        if self.fullscreen_open {
            if let Some(track) = &player.track {
                let key = format!(
                    "{}|{}|{}",
                    track.uri,
                    self.lyrics_provider.as_deref().unwrap_or(""),
                    self.lyrics_offset
                );
                if self.lyrics_loaded_uri != key {
                    let res = self.backend.lyrics(track, self.lyrics_provider.as_deref());
                    match res {
                        Ok(l) => {
                            self.lyrics_uri = track.uri.clone();
                            self.lyrics = Some(l);
                            self.lyrics_error = None;
                            self.lyrics_loaded_uri = key;
                        }
                        Err(e) if is_loading_error(&e) => {
                            self.lyrics = None;
                            self.lyrics_error = None;
                        }
                        Err(e) => {
                            self.lyrics_uri = track.uri.clone();
                            self.lyrics = None;
                            self.lyrics_error = Some(e);
                            self.lyrics_loaded_uri = key;
                        }
                    }
                }
            }
        }
        self.refresh_feature_caches(now, &player, &queue);
        let _ = now;
        Snapshot {
            player,
            queue,
            library,
            library_error,
            home,
            profile,
            playlist: match &self.route {
                Route::Playlist(_) => self.playlist_cache.clone(),
                _ => None,
            },
            album: match &self.route {
                Route::Album(_) => self.album_cache.clone(),
                _ => None,
            },
            artist: match &self.route {
                Route::Artist(_) => self.artist_cache.clone(),
                _ => None,
            },
            liked: match &self.route {
                Route::Liked => self.liked_cache.clone(),
                _ => None,
            },
            local: match &self.route {
                Route::LocalFiles => self.local_cache.clone(),
                _ => None,
            },
            platform: self.backend.platform_info(),
            search_history: self.backend.search_history(),
            lyrics: self.lyrics.clone(),
            lyrics_error: self.lyrics_error.clone(),
            saved_shows,
            saved_audiobooks,
            show: match &self.route {
                Route::Show(_) => self.show_cache.clone(),
                _ => None,
            },
            audiobook: match &self.route {
                Route::Audiobook(_) => self.audiobook_cache.clone(),
                _ => None,
            },
            rate_limit_hold,
            rate_limit_remaining_secs,
        }
    }

    pub(crate) fn refresh_feature_caches(
        &mut self,
        now: f64,
        player: &PlaybackState,
        queue: &QueueState,
    ) {
        // Browse: category grid.
        if self.route == Route::Browse && self.browse_cache.is_none() {
            match self.backend.browse_all() {
                Ok(all) => self.browse_cache = Some(Ok(all)),
                Err(err) if is_loading_error(&err) => {}
                Err(err) => self.browse_cache = Some(Err(err)),
            }
        }
        // Browse category page.
        if let Route::BrowsePage(uri) = self.route.clone() {
            if self.browse_page_key != uri {
                self.browse_page_key = uri.clone();
                self.browse_page_cache = None;
            }
            if self.browse_page_cache.is_none() {
                match self.backend.browse_page(&uri, 0, 0) {
                    Ok(page) => self.browse_page_cache = Some(Ok(page)),
                    Err(err) if is_loading_error(&err) => {}
                    Err(err) => self.browse_page_cache = Some(Err(err)),
                }
            }
        }
        if let Some((page_uri, section_uri, offset)) = self.browse_more_pending.clone() {
            match self.backend.browse_section(&section_uri, offset, 10) {
                Ok(more) => {
                    self.browse_more_pending = None;
                    if let Some(Ok(mut page)) = self.browse_page_cache.clone() {
                        if let Some(section) = page.sections.iter_mut().find(|s| {
                            s.uri.as_deref() == Some(section_uri.as_str()) || s.id == section_uri
                        }) {
                            section.items.extend(more.items);
                            section.next_offset = more.next_offset;
                        }
                        let _ = page_uri;
                        self.browse_page_cache = Some(Ok(page));
                    }
                }
                Err(err) if is_loading_error(&err) => {}
                Err(err) => {
                    self.browse_more_pending = None;
                    self.push_toast("Could not load more", err, None, None);
                }
            }
        }
        // Playlist recommendations.
        if let Some(Ok(details)) = &self.playlist_cache {
            let is_radio = self.radio_details.as_ref().is_some_and(|r| {
                r.playlist.id == details.playlist.id || r.playlist.uri == details.playlist.uri
            });
            if is_radio {
                self.recommendations_key.clear();
                self.recommendations_cache = None;
            } else {
                let key = format!("{}|{}", details.playlist.id, details.playlist.uri);
                if self.recommendations_key != key {
                    self.recommendations_key = key;
                    self.recommendations_cache = None;
                }
                if self.recommendations_cache.is_none() {
                    match self
                        .backend
                        .playlist_recommendations(&details.playlist.uri, 10)
                    {
                        Ok(tracks) => self.recommendations_cache = Some(Ok(tracks)),
                        Err(err) if is_loading_error(&err) => {}
                        Err(err) => self.recommendations_cache = Some(Err(err)),
                    }
                }
            }
        }
        // Related artists on artist pages.
        if let Route::Artist(id) = self.route.clone() {
            if self.related_key != id {
                self.related_key = id.clone();
                self.related_cache = None;
            }
            if self.related_cache.is_none() {
                match self.backend.related_artists(&id) {
                    Ok(list) => self.related_cache = Some(Ok(list)),
                    Err(err) if is_loading_error(&err) => {}
                    Err(err) => self.related_cache = Some(Err(err)),
                }
            }
        }
        // Credits dialog.
        if let Some(dlg) = &self.dialog {
            if let DialogKind::Credits { track_uri, .. } = &dlg.kind {
                if self.credits_key != *track_uri {
                    self.credits_key = track_uri.clone();
                    self.credits_cache = None;
                }
                if self.credits_cache.is_none() {
                    match self.backend.track_credits(track_uri) {
                        Ok(credits) => self.credits_cache = Some(Ok(credits)),
                        Err(err) if is_loading_error(&err) => {}
                        Err(err) => self.credits_cache = Some(Err(err)),
                    }
                }
            }
        }
        // User profile page.
        if let Route::User(id) = self.route.clone() {
            if self.user_profile_key != id {
                self.user_profile_key = id.clone();
                self.user_profile_cache = None;
            }
            if self.user_profile_cache.is_none() {
                match self.backend.user_profile(&id) {
                    Ok(profile) => self.user_profile_cache = Some(Ok(profile)),
                    Err(err) if is_loading_error(&err) => {}
                    Err(err) => self.user_profile_cache = Some(Err(err)),
                }
            }
            if self.followed_users_cache.is_none() && now - self.followed_at > 30.0 {
                self.followed_at = now;
                match self.backend.followed_users() {
                    Ok(list) => self.followed_users_cache = Some(Ok(list)),
                    Err(err) if is_loading_error(&err) => self.followed_at = -100.0,
                    Err(err) => self.followed_users_cache = Some(Err(err)),
                }
            }
        }
        // Account settings data.
        if self.settings_open && self.settings_tab == SettingsTab::Account {
            if self.followed_users_cache.is_none() && now - self.followed_at > 30.0 {
                self.followed_at = now;
                match self.backend.followed_users() {
                    Ok(list) => self.followed_users_cache = Some(Ok(list)),
                    Err(err) if is_loading_error(&err) => self.followed_at = -100.0,
                    Err(err) => self.followed_users_cache = Some(Err(err)),
                }
            }
            if self.account_info_cache.is_none() && now - self.account_at > 4.0 {
                self.account_at = now;
                match self.backend.account_info() {
                    Ok(info) => self.account_info_cache = Some(Ok(info)),
                    Err(err) if is_loading_error(&err) => self.account_at = -100.0,
                    Err(err) => self.account_info_cache = Some(Err(err)),
                }
            }
        }
        // Cache and offline panel.
        if self.settings_open && self.settings_tab == SettingsTab::Playback {
            if self.cache_info_cache.is_none() && now - self.cache_at > 2.0 {
                self.cache_at = now;
                match self.backend.cache_info() {
                    Ok(info) => self.cache_info_cache = Some(Ok(info)),
                    Err(err) if is_loading_error(&err) => self.cache_at = -100.0,
                    Err(err) => self.cache_info_cache = Some(Err(err)),
                }
            }
        }
        // Now Playing side panel.
        if self.side_open && self.side_tab == SideTab::NowPlaying {
            if let Some(track) = &player.track {
                let artist_uri = track.artists.first().map(|a| a.uri.clone());
                let key = format!("{}|{}", track.uri, artist_uri.as_deref().unwrap_or(""));
                if self.npv_key != key {
                    self.npv_key = key;
                    self.npv_cache = None;
                }
                if self.npv_cache.is_none() {
                    match self
                        .backend
                        .now_playing_panel(&track.uri, artist_uri.as_deref())
                    {
                        Ok(panel) => self.npv_cache = Some(Ok(panel)),
                        Err(err) if is_loading_error(&err) => {}
                        Err(err) => self.npv_cache = Some(Err(err)),
                    }
                }
            } else {
                self.npv_key.clear();
                self.npv_cache = None;
            }
        }
        // Friend activity poll: every 60 s while visible, refreshed on focus.
        if self.side_open && self.side_tab == SideTab::Friends {
            let due = !self.friends_loaded || now - self.friends_at >= 60.0;
            if due {
                match self.backend.friend_activity() {
                    Ok(list) => {
                        self.friends_cache = Some(Ok(list));
                        self.friends_loaded = true;
                        self.friends_at = now;
                    }
                    Err(err) if is_loading_error(&err) => {}
                    Err(err) => {
                        if self.friends_cache.is_none() || !self.friends_loaded {
                            self.friends_cache = Some(Err(err));
                        }
                        self.friends_loaded = true;
                        self.friends_at = now;
                    }
                }
            }
        }
        let _ = queue;
    }

    fn finish_local_scan(&mut self, result: BackendResult<Vec<Track>>) {
        match &result {
            Ok(tracks) => {
                self.invalidate_snapshot();
                self.push_toast(
                    "Local scan complete",
                    format!(
                        "{} {} found",
                        tracks.len(),
                        if tracks.len() == 1 { "track" } else { "tracks" }
                    ),
                    None,
                    None,
                );
            }
            Err(err) => {
                self.push_toast("Local scan failed", err.clone(), None, None);
            }
        }
        self.local_scan = Some(result);
    }

    fn poll_local_scan(&mut self) {
        let Some(folder) = self.local_scan_pending.clone() else {
            return;
        };
        let result = self.backend.local_scan(&folder);
        if let Err(err) = &result {
            if is_loading_error(err) {
                return;
            }
        }
        self.local_scan_pending = None;
        self.finish_local_scan(result);
    }

    pub(crate) fn apply_show_page(&mut self, page: ShowEpisodes) {
        if let Some(Ok(details)) = self.show_cache.as_mut() {
            details.episodes.extend(page.items);
            details.next_offset = page.next_offset;
            details.offset = page.offset;
            details.limit = page.limit;
            details.total_episodes = page.total;
        }
        self.snapshot_cache_at = self.now;
    }

    pub(crate) fn apply_audiobook_page(&mut self, page: ChapterPage) {
        if let Some(Ok(details)) = self.audiobook_cache.as_mut() {
            details.chapters.extend(page.items);
            details.next_offset = page.next_offset;
            details.offset = page.offset;
            details.limit = page.limit;
            details.total_chapters = page.total;
        }
        self.snapshot_cache_at = self.now;
    }

    fn poll_paging(&mut self) {
        if let Some((id, offset)) = self.show_more_pending.clone() {
            match self.backend.show_episodes(&id, offset, 50) {
                Ok(page) => {
                    self.show_more_pending = None;
                    self.apply_show_page(page);
                }
                Err(err) if is_loading_error(&err) => {}
                Err(err) => {
                    self.show_more_pending = None;
                    self.push_toast("Could not load more episodes", err, None, None);
                }
            }
        }
        if let Some((id, offset)) = self.audiobook_more_pending.clone() {
            match self.backend.audiobook_chapters(&id, offset, 50) {
                Ok(page) => {
                    self.audiobook_more_pending = None;
                    self.apply_audiobook_page(page);
                }
                Err(err) if is_loading_error(&err) => {}
                Err(err) => {
                    self.audiobook_more_pending = None;
                    self.push_toast("Could not load more chapters", err, None, None);
                }
            }
        }
    }

    pub fn load_more_search(&mut self) {
        if self.search_loading_more || !self.search_has_more || self.rate_limit_blocked() {
            return;
        }
        let q = self.search_query.trim().to_string();
        if q.is_empty() || self.search_error.is_some() {
            return;
        }
        self.search_loading_more = true;
    }

    fn poll_search_more(&mut self) {
        if !self.search_loading_more {
            return;
        }
        let q = self.search_executed_query.clone();
        let filter = self.search_executed_filter.unwrap_or(self.search_filter);
        if q.is_empty() || self.search_query.trim() != q || self.search_filter != filter {
            self.search_loading_more = false;
            return;
        }
        if self.rate_limit_blocked() {
            self.search_loading_more = false;
            self.search_error = Some(rate_limit_error_text(
                self.backend.rate_limit_remaining_secs(),
            ));
            return;
        }
        let offset = self.search_results.as_ref().map_or(0, |r| r.items.len()) as u32;
        match self.backend.search_page(&q, filter.api_key(), offset, 10) {
            Ok(page) => {
                self.search_has_more = page.items.len() >= 10;
                if let Some(results) = self.search_results.as_mut() {
                    results.items.extend(page.items);
                }
                self.search_loading_more = false;
            }
            Err(err) if is_loading_error(&err) => {}
            Err(err) => {
                self.search_loading_more = false;
                self.search_error = Some(err);
            }
        }
    }

    fn update_search(&mut self, now: f64) {
        let q = self.search_query.trim().to_string();
        if !self.search_open {
            return;
        }
        if q.is_empty() {
            self.search_results = None;
            self.search_loading = false;
            self.search_has_more = false;
            self.search_loading_more = false;
            self.search_selected = usize::MAX;
            self.search_error = None;
            self.search_executed_query.clear();
            self.search_executed_filter = None;
            self.search_debounce_query.clear();
            self.search_debounce_filter = None;
            return;
        }
        if self.search_executed_query != q
            || self.search_executed_filter != Some(self.search_filter)
        {
            let query_changed = self.search_debounce_query != q;
            if query_changed || self.search_debounce_filter != Some(self.search_filter) {
                self.search_debounce_query = q.clone();
                self.search_debounce_filter = Some(self.search_filter);
                // Query typing waits for the short debounce; filter changes
                // apply immediately.
                self.search_debounce_at = if query_changed {
                    now + crate::search::SEARCH_DEBOUNCE_SECS
                } else {
                    now
                };
            }
            if now >= self.search_debounce_at {
                self.search_loading = true;
                let rate_hold = self.backend.rate_limit_hold();
                let rate_remaining = self.backend.rate_limit_remaining_secs();
                if rate_hold && rate_remaining > 0 {
                    self.search_error = Some(rate_limit_error_text(rate_remaining));
                    self.search_results = None;
                    self.search_executed_query = q;
                    self.search_executed_filter = Some(self.search_filter);
                    self.search_loading = false;
                    self.search_loading_more = false;
                    self.search_selected = usize::MAX;
                    self.search_scroll.offset = 0.0;
                } else if self.state_is("error") {
                    self.search_error =
                        Some("Search failed. Check your connection and try again.".into());
                    self.search_results = None;
                    self.search_executed_query = q;
                    self.search_executed_filter = Some(self.search_filter);
                    self.search_loading = false;
                    self.search_loading_more = false;
                    self.search_selected = usize::MAX;
                    self.search_scroll.offset = 0.0;
                } else {
                    match self
                        .backend
                        .search_page(&q, self.search_filter.api_key(), 0, 10)
                    {
                        Ok(r) => {
                            self.search_has_more = r.items.len() >= 10;
                            self.search_results = Some(r);
                            self.search_error = None;
                            self.search_executed_query = q;
                            self.search_executed_filter = Some(self.search_filter);
                            self.search_loading = false;
                            self.search_loading_more = false;
                            self.search_selected = usize::MAX;
                            self.search_scroll.offset = 0.0;
                        }
                        Err(e) if is_loading_error(&e) => {
                            self.search_error = None;
                        }
                        Err(e) => {
                            self.search_error = Some(e);
                            self.search_results = None;
                            self.search_has_more = false;
                            self.search_executed_query = q;
                            self.search_executed_filter = Some(self.search_filter);
                            self.search_loading = false;
                            self.search_loading_more = false;
                            self.search_selected = usize::MAX;
                            self.search_scroll.offset = 0.0;
                        }
                    }
                }
            }
        }
    }

    // -------------------------- menu builders --------------------------

    pub fn track_menu(
        &self,
        track: &Track,
        context_kind: &str,
        index: Option<usize>,
    ) -> Vec<MenuItem> {
        let liked = self.backend.is_liked(&track.uri);
        let mut items = vec![
            MenuItem::new(
                "play",
                "Play",
                egui_phosphor::regular::PLAY,
                Action::PlayTrack(track.uri.clone()),
            ),
            MenuItem::new(
                "next",
                if self.backend.queue_prepend_supported() {
                    "Play next"
                } else {
                    "Play next (adds to queue end on Spotify)"
                },
                egui_phosphor::regular::SKIP_FORWARD,
                Action::AddQueue(track.clone()),
            ),
            MenuItem::new(
                "queue",
                "Add to queue",
                egui_phosphor::regular::QUEUE,
                Action::AddQueueEnd(track.clone()),
            ),
            MenuItem::new(
                "like",
                if liked {
                    "Remove from Liked Songs"
                } else {
                    "Save to Liked Songs"
                },
                egui_phosphor::regular::HEART,
                Action::ToggleLikeTrack(track.clone()),
            )
            .sep(),
            MenuItem::new(
                "addpl",
                "Add to playlist",
                egui_phosphor::regular::PLUS_CIRCLE,
                Action::OpenDialog(DialogKind::AddToPlaylist {
                    tracks: vec![track.clone()],
                }),
            ),
        ];
        if let Some(id) = &track.artists.first().map(|a| a.id.clone()) {
            items.push(MenuItem::new(
                "artist",
                "Go to artist",
                egui_phosphor::regular::USER,
                Action::Navigate(Route::Artist(id.clone())),
            ));
        }
        items.push(MenuItem::new(
            "album",
            "Go to album",
            egui_phosphor::regular::DISC,
            Action::Navigate(Route::Album(track.album.id.clone())),
        ));
        items.push(MenuItem::new(
            "radio",
            "Go to radio",
            egui_phosphor::regular::RADIO,
            Action::GoToRadio {
                seed_uri: track.uri.clone(),
                name: track.name.clone(),
            },
        ));
        items.push(MenuItem::new(
            "credits",
            "Show credits",
            egui_phosphor::regular::USERS_THREE,
            Action::OpenCredits {
                track_uri: track.uri.clone(),
                track_name: track.name.clone(),
            },
        ));
        items.push(
            MenuItem::new(
                "copy",
                "Copy link",
                egui_phosphor::regular::LINK,
                Action::CopyLink(track.uri.clone()),
            )
            .sep(),
        );
        items.push(MenuItem::new(
            "share",
            "Share",
            egui_phosphor::regular::SHARE_NETWORK,
            Action::OpenDialog(DialogKind::Share {
                name: track.name.clone(),
                uri: track.uri.clone(),
            }),
        ));
        items.push(MenuItem::new(
            "stats",
            "Stats for nerds",
            egui_phosphor::regular::INFO,
            Action::OpenDialog(DialogKind::StatsNerds),
        ));
        if context_kind == "playlist" {
            if let Some(i) = index {
                if let Route::Playlist(id) = &self.route {
                    let pid = id.clone();
                    if i > 0 {
                        items.push(MenuItem::new(
                            "move-up",
                            "Move up",
                            egui_phosphor::regular::ARROW_UP,
                            Action::PlaylistReorder(pid.clone(), i, i - 1),
                        ));
                    }
                    items.push(MenuItem::new(
                        "move-down",
                        "Move down",
                        egui_phosphor::regular::ARROW_DOWN,
                        Action::PlaylistReorder(pid.clone(), i, i + 1),
                    ));
                    items.push(
                        MenuItem::new(
                            "remove",
                            "Remove from this playlist",
                            egui_phosphor::regular::MINUS_CIRCLE,
                            Action::Confirm {
                                title: "Remove from playlist?".into(),
                                desc: format!("Remove \"{}\" from this playlist.", track.name),
                                confirm: "Remove".into(),
                                danger: true,
                                then: Action::RemoveFromPlaylist(pid, i).then(),
                            },
                        )
                        .danger()
                        .sep(),
                    );
                }
            }
        }
        items
    }

    pub fn album_menu(&self, album: &Album) -> Vec<MenuItem> {
        let saved = self.backend.is_saved(&album.uri);
        vec![
            MenuItem::new(
                "play",
                "Play",
                egui_phosphor::regular::PLAY,
                Action::PlayContext(album.uri.clone()),
            ),
            MenuItem::new(
                "queue",
                "Add to queue",
                egui_phosphor::regular::QUEUE,
                Action::AddQueueEnd(self.album_first_track(album)),
            ),
            MenuItem::new(
                "save",
                if saved {
                    "Remove from library"
                } else {
                    "Save to library"
                },
                egui_phosphor::regular::HEART,
                if saved {
                    Action::RemoveAlbum(album.clone())
                } else {
                    Action::SaveAlbum(album.clone())
                },
            ),
            MenuItem::new(
                "open",
                "Go to album",
                egui_phosphor::regular::DISC,
                Action::Navigate(Route::Album(album.id.clone())),
            ),
            MenuItem::new(
                "radio",
                "Go to radio",
                egui_phosphor::regular::RADIO,
                Action::GoToRadio {
                    seed_uri: album.uri.clone(),
                    name: album.name.clone(),
                },
            ),
            MenuItem::new(
                "share",
                "Share",
                egui_phosphor::regular::SHARE_NETWORK,
                Action::OpenDialog(DialogKind::Share {
                    name: album.name.clone(),
                    uri: album.uri.clone(),
                }),
            ),
        ]
    }

    fn album_first_track(&self, album: &Album) -> Track {
        if let Ok(details) = self.backend.get_album(&album.id) {
            if let Some(t) = details.track_list.first() {
                return t.clone();
            }
        }
        Track {
            id: album.id.clone(),
            uri: album.uri.clone(),
            name: album.name.clone(),
            artists: album
                .artists
                .iter()
                .map(|a| ArtistRef {
                    id: a.id.clone(),
                    uri: a.uri.clone(),
                    name: a.name.clone(),
                    avatar: a.avatar.clone(),
                })
                .collect(),
            album: TrackAlbum {
                id: album.id.clone(),
                uri: album.uri.clone(),
                name: album.name.clone(),
                cover: album.cover.clone(),
            },
            cover: album.cover.clone(),
            duration_ms: album.duration_ms.unwrap_or(0),
            explicit: false,
            is_local: false,
            is_playable: true,
            added_at: None,
            popularity: None,
            is_liked: None,
        }
    }

    pub fn playlist_menu(&self, playlist: &Playlist) -> Vec<MenuItem> {
        let mut items = vec![MenuItem::new(
            "play",
            "Play",
            egui_phosphor::regular::PLAY,
            Action::PlayContext(playlist.uri.clone()),
        )];
        if playlist.is_owned {
            items.push(MenuItem::new(
                "edit",
                "Edit details",
                egui_phosphor::regular::PENCIL_SIMPLE,
                Action::OpenDialog(DialogKind::EditPlaylist {
                    id: playlist.id.clone(),
                }),
            ));
            items.push(MenuItem::new(
                "import",
                "Import tracks from link...",
                egui_phosphor::regular::DOWNLOAD_SIMPLE,
                Action::OpenImportTracks(playlist.id.clone()),
            ));
        }
        items.push(MenuItem::new(
            "open",
            "Open playlist",
            egui_phosphor::regular::PLAYLIST,
            Action::Navigate(Route::Playlist(playlist.id.clone())),
        ));
        items.push(MenuItem::new(
            "share",
            "Share",
            egui_phosphor::regular::SHARE_NETWORK,
            Action::OpenDialog(DialogKind::Share {
                name: playlist.name.clone(),
                uri: playlist.uri.clone(),
            }),
        ));
        items.push(MenuItem::new(
            "copy",
            "Copy link",
            egui_phosphor::regular::LINK,
            Action::CopyLink(playlist.uri.clone()),
        ));
        if !playlist.is_owned {
            let saved = self.backend.is_saved(&playlist.uri);
            items.push(MenuItem::new(
                "save",
                if saved {
                    "Remove from library"
                } else {
                    "Save to library"
                },
                egui_phosphor::regular::HEART,
                Action::SavePlaylist(playlist.id.clone(), !saved),
            ));
        }
        if playlist.is_owned && playlist.id != "liked" {
            items.push(
                MenuItem::new(
                    "delete",
                    "Delete playlist",
                    egui_phosphor::regular::TRASH,
                    Action::Confirm {
                        title: "Delete playlist?".into(),
                        desc: format!("\"{}\" will be removed from your library.", playlist.name),
                        confirm: "Delete".into(),
                        danger: true,
                        then: Action::DeletePlaylist(playlist.id.clone()).then(),
                    },
                )
                .danger()
                .sep(),
            );
        }
        items
    }

    pub fn artist_menu(&self, artist: &Artist) -> Vec<MenuItem> {
        let following = self.backend.is_saved(&artist.uri);
        vec![
            MenuItem::new(
                "play",
                "Play",
                egui_phosphor::regular::PLAY,
                Action::PlayContext(artist.uri.clone()),
            ),
            MenuItem::new(
                "open",
                "Go to artist",
                egui_phosphor::regular::USER,
                Action::Navigate(Route::Artist(artist.id.clone())),
            ),
            MenuItem::new(
                "radio",
                "Go to radio",
                egui_phosphor::regular::RADIO,
                Action::GoToRadio {
                    seed_uri: artist.uri.clone(),
                    name: artist.name.clone(),
                },
            ),
            MenuItem::new(
                "follow",
                if following { "Unfollow" } else { "Follow" },
                egui_phosphor::regular::USER_PLUS,
                Action::FollowArtist(artist.clone(), !following),
            ),
            MenuItem::new(
                "share",
                "Share",
                egui_phosphor::regular::SHARE_NETWORK,
                Action::OpenDialog(DialogKind::Share {
                    name: artist.name.clone(),
                    uri: artist.uri.clone(),
                }),
            ),
            MenuItem::new(
                "copy",
                "Copy link",
                egui_phosphor::regular::LINK,
                Action::CopyLink(artist.uri.clone()),
            ),
        ]
    }

    // -------------------------- action handling --------------------------

    /// Run a backend action and surface a failure as a toast. Returns true on success.
    pub fn act(&mut self, result: BackendResult<()>, title: &str) -> bool {
        match result {
            Ok(()) => true,
            Err(err) => {
                self.push_toast(title, err, None, None);
                false
            }
        }
    }

    pub fn play_context(&mut self, uri: &str, context: Option<&str>) {
        self.last_play_request = Some((uri.to_string(), context.map(str::to_string)));
        self.playback_error = None;
        self.playback_error_tracks_backend = false;
        self.last_playback_error = None;
        self.last_play_request_at = self.now;
        self.play_log_seq = crate::logging::log_mark();
        tracing::info!(
            target: "spline::playback",
            uri = %uri,
            context = %context.unwrap_or(""),
            "play requested"
        );
        let res = self.backend.play_uri(uri, context);
        if let Err(err) = res {
            self.report_playback_error("Could not play", err, false);
        }
    }

    pub fn show_main_window(&mut self, ctx: &egui::Context) {
        self.main_hidden = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    pub fn toggle_main_window(&mut self, ctx: &egui::Context) {
        if self.main_hidden {
            self.show_main_window(ctx);
        } else {
            self.main_hidden = true;
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }

    fn process_native_commands(&mut self, ctx: &egui::Context, now: f64) {
        let commands = self.native.poll();
        for command in commands {
            match command {
                NativeCommand::Play => {
                    let res = self.backend.play();
                    let _ = self.act(res, "Could not play");
                }
                NativeCommand::Pause => {
                    let res = self.backend.pause();
                    let _ = self.act(res, "Could not pause");
                }
                NativeCommand::TogglePlay => {
                    let res = self.backend.toggle_play();
                    let _ = self.act(res, "Could not change playback");
                }
                NativeCommand::Next => {
                    let res = self.backend.next();
                    let _ = self.act(res, "Could not skip track");
                }
                NativeCommand::Previous => {
                    let res = self.backend.back();
                    let _ = self.act(res, "Could not go back");
                }
                NativeCommand::SeekToMs(ms) => {
                    let res = self.backend.seek(ms);
                    let _ = self.act(res, "Could not seek");
                }
                NativeCommand::SeekByMs(delta) => {
                    let state = self.backend.player_state();
                    let target = if delta >= 0 {
                        state.progress_ms.saturating_add(delta.unsigned_abs())
                    } else {
                        state.progress_ms.saturating_sub(delta.unsigned_abs())
                    };
                    let target = if state.duration_ms > 0 {
                        target.min(state.duration_ms)
                    } else {
                        target
                    };
                    let res = self.backend.seek(target);
                    let _ = self.act(res, "Could not seek");
                }
                NativeCommand::SetVolume(volume) => {
                    let res = self.backend.set_volume(volume.clamp(0.0, 1.0));
                    let _ = self.act(res, "Could not change volume");
                }
                NativeCommand::ToggleMute => {
                    let res = self.backend.toggle_mute();
                    let _ = self.act(res, "Could not change mute");
                }
                NativeCommand::ShowWindow => self.show_main_window(ctx),
                NativeCommand::ToggleWindow => self.toggle_main_window(ctx),
                NativeCommand::ToggleMiniplayer => self.mini_open = !self.mini_open,
                NativeCommand::Quit => {
                    self.native.shutdown();
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
        }
        let _ = now;
    }

    pub fn save_audio_settings(&mut self, settings: AudioSettings) {
        let validated = settings.validated();
        match self.backend.set_audio_settings(validated.clone()) {
            Ok(()) => {
                self.audio_settings = validated;
            }
            Err(e) => self.push_toast("Could not save audio settings", e, None, None),
        }
    }

    pub fn save_cache_path(&mut self, path: Option<&str>) {
        match self.backend.set_cache_path(path) {
            Ok(()) => {
                self.cache_path = self.backend.get_cache_path();
                let desc = self
                    .cache_path
                    .clone()
                    .unwrap_or_else(|| "Default cache folder".into());
                self.push_toast("Audio cache folder updated", desc, None, None);
            }
            Err(e) => self.push_toast("Could not set cache folder", e, None, None),
        }
    }

    pub fn invalidate_snapshot(&mut self) {
        self.snapshot_cache_at = -100.0;
    }

    pub fn apply_action(&mut self, action: Action) {
        let now = self.now;
        self.invalidate_snapshot();
        match action {
            Action::None => {}
            Action::PlayTrack(uri) => {
                let ctx = if self.settings.default_context == DefaultContext::Album {
                    self.backend
                        .get_track(&uri)
                        .ok()
                        .flatten()
                        .map(|t| t.album.uri)
                } else {
                    None
                };
                self.play_context(&uri, ctx.as_deref());
            }
            Action::PlayContext(uri) => {
                self.play_context(&uri, Some(&uri));
            }
            Action::Navigate(route) => self.navigate(route),
            Action::ToggleLikeTrack(track) => {
                let liked = self.backend.is_liked(&track.uri);
                let res = self.backend.set_liked(&track.uri, !liked);
                match res {
                    Ok(()) => {
                        if liked {
                            self.push_toast("Removed from Liked Songs", &track.name, None, None);
                        } else {
                            self.push_toast("Saved to Liked Songs", &track.name, None, None);
                        }
                    }
                    Err(e) => self.push_toast("Could not update liked songs", e, None, None),
                }
            }
            Action::SetLiked(uri, liked) => {
                if let Err(e) = self.backend.set_liked(&uri, liked) {
                    self.push_toast("Could not update liked songs", e, None, None);
                }
            }
            Action::SaveAlbum(album) => match self.backend.save_album(album.clone()) {
                Ok(()) => self.push_toast("Saved to library", &album.name, None, None),
                Err(e) => self.push_toast("Could not save album", e, None, None),
            },
            Action::RemoveAlbum(album) => match self.backend.remove_album(album.clone()) {
                Ok(()) => self.push_toast("Removed from library", &album.name, None, None),
                Err(e) => self.push_toast("Could not remove album", e, None, None),
            },
            Action::SavePlaylist(id, save) => {
                let res = if save {
                    self.backend.playlist_save(&id)
                } else {
                    self.backend.playlist_unsave(&id)
                };
                match res {
                    Ok(()) => self.push_toast(
                        if save {
                            "Saved to library"
                        } else {
                            "Removed from library"
                        },
                        "",
                        None,
                        None,
                    ),
                    Err(e) => self.push_toast("Could not update library", e, None, None),
                }
            }
            Action::FollowArtist(artist, follow) => {
                let res = if follow {
                    self.backend.follow_artist(artist.clone())
                } else {
                    self.backend.unfollow_artist(artist.clone())
                };
                match res {
                    Ok(()) => self.push_toast(
                        if follow { "Following" } else { "Unfollowed" },
                        &artist.name,
                        None,
                        None,
                    ),
                    Err(e) => self.push_toast("Could not update artist", e, None, None),
                }
            }
            Action::AddQueue(track) => match self.backend.queue_add(track.clone(), "next") {
                Ok(()) => {
                    let desc = if self.backend.queue_prepend_supported() {
                        track.name.clone()
                    } else {
                        format!("{} · Spotify Web API queues it at the end", track.name)
                    };
                    self.push_toast("Play next", &desc, None, None);
                }
                Err(e) => self.push_toast("Could not play next", e, None, None),
            },
            Action::AddQueueEnd(track) => match self.backend.queue_add(track.clone(), "end") {
                Ok(()) => self.push_toast("Added to queue", &track.name, None, None),
                Err(e) => self.push_toast("Could not add to queue", e, None, None),
            },
            Action::PlaylistReorder(pid, from, to) => {
                match self.backend.playlist_reorder(&pid, from, to) {
                    Ok(()) => self.push_toast("Playlist reordered", "", None, None),
                    Err(e) => self.push_toast("Could not reorder playlist", e, None, None),
                }
            }
            Action::SetLanguage(code) => {
                self.settings.language = code;
                let lang = self.settings.language.clone();
                self.push_toast("Language updated", lang, None, None);
            }
            Action::SetAccentHue(hue) => {
                self.settings.accent_hue = Some(hue.rem_euclid(360.0));
                self.apply_accent();
            }
            Action::OpenLink(url) => {
                if !spline_core::open_external(&url) {
                    self.push_toast("Could not open link", &url, None, None);
                }
            }
            Action::Retry => {
                if !self.rate_limit_blocked() {
                    self.state_override = None;
                    self.retry_all_failed();
                }
            }
            Action::QueueRemove(queue_id) => {
                let queue = self.backend.queue_state();
                let found = queue
                    .next
                    .iter()
                    .chain(queue.previous.iter())
                    .find(|q| q.queue_id == queue_id)
                    .cloned();
                if let Some(item) = found {
                    let index = queue
                        .next
                        .iter()
                        .position(|q| q.queue_id == queue_id)
                        .unwrap_or(0);
                    let undo = UndoRemoveItem {
                        queue_id: queue_id.clone(),
                        track: item.track.clone(),
                        index,
                    };
                    self.queue_remove_pending = Some((queue_id, now + 0.18, undo, index));
                }
            }
            Action::QueueUndo(undo) => match self.backend.queue_undo_remove(undo.clone()) {
                Ok(_) => {
                    self.push_toast("Restored to queue", &undo.track.name, None, None);
                }
                Err(e) if is_loading_error(&e) => {
                    self.queue_undo_pending = Some(undo);
                }
                Err(e) => self.push_toast("Could not restore", e, None, None),
            },
            Action::Share(name, uri) => {
                self.open_dialog(DialogKind::Share { name, uri }, now);
            }
            Action::CopyLink(uri) => {
                let link = spotify_link(&uri);
                self.push_toast("Link copied", link, None, None);
            }
            Action::CopyText(text) => {
                if text.trim().is_empty() {
                    self.push_toast("Nothing to copy", "", None, None);
                } else {
                    self.pending_clipboard = Some(text);
                    self.push_toast(
                        "Error copied",
                        "Full playback error is on the clipboard.",
                        None,
                        None,
                    );
                }
            }
            Action::OpenLogFolder => {
                let dir = crate::logging::log_dir_path();
                if let Err(err) = std::fs::create_dir_all(&dir) {
                    self.push_toast("Could not open log folder", err.to_string(), None, None);
                } else if open::that_detached(&dir).is_err() {
                    self.push_toast(
                        "Could not open log folder",
                        dir.display().to_string(),
                        None,
                        None,
                    );
                }
            }
            Action::CopyLogPath => {
                let path = crate::logging::log_file_path();
                self.pending_clipboard = Some(path.to_string_lossy().into_owned());
                self.push_toast("Log path copied", "Path copied to clipboard.", None, None);
            }
            Action::CopyRecentLog => {
                let text = crate::logging::recent_log_text();
                if text.trim().is_empty() {
                    self.push_toast(
                        "No log entries yet",
                        "Play a track, then copy the log again.",
                        None,
                        None,
                    );
                } else {
                    self.pending_clipboard = Some(text);
                    self.push_toast(
                        "Recent log copied",
                        "Last 64 KB of the Spline log is on the clipboard.",
                        None,
                        None,
                    );
                }
            }
            Action::OpenDialog(kind) => self.open_dialog(kind, now),
            Action::Confirm {
                title,
                desc,
                confirm,
                danger,
                then,
            } => {
                self.open_dialog(
                    DialogKind::Confirm {
                        title,
                        desc,
                        confirm,
                        danger,
                        then,
                    },
                    now,
                );
            }
            Action::ToggleQueue => self.queue_open = !self.queue_open,
            Action::OpenFullscreen => self.fullscreen_open = true,
            Action::OpenSettings => self.open_settings(now),
            Action::OpenWebCookieSettings => {
                self.open_settings(now);
                self.settings_tab = SettingsTab::Account;
                self.settings_scroll = 150.0;
            }
            Action::CloseOverlay => {
                if self.context_menu.is_some() {
                    self.context_menu = None;
                } else if self.dialog.is_some() {
                    self.close_dialog();
                } else if self.settings_open {
                    self.settings_open = false;
                } else if self.profile_open {
                    self.profile_open = false;
                }
            }
            Action::PinSidebar(id) => {
                if let Some(pos) = self.settings.pinned.iter().position(|x| x == &id) {
                    self.settings.pinned.remove(pos);
                    self.push_toast("Unpinned", "", None, None);
                } else {
                    self.settings.pinned.push(id);
                    self.push_toast("Pinned to sidebar", "", None, None);
                }
            }
            Action::HideSidebar(id) => {
                if !self.settings.hidden.contains(&id) {
                    self.settings.hidden.push(id.clone());
                    self.push_toast(
                        "Hidden from sidebar",
                        "",
                        Some("Undo"),
                        Some(Action::RestoreSidebar(id)),
                    );
                }
            }
            Action::RestoreSidebar(id) => {
                if let Some(pos) = self.settings.hidden.iter().position(|x| x == &id) {
                    self.settings.hidden.remove(pos);
                }
            }
            Action::RemoveFromPlaylist(pid, index) => {
                match self.backend.playlist_remove_tracks(&pid, vec![index]) {
                    Ok(()) => self.push_toast("Removed from playlist", "", None, None),
                    Err(e) => self.push_toast("Could not remove track", e, None, None),
                }
            }
            Action::PlayPlaylistFrom(pid, index) => {
                if let Ok(details) = self.backend.playlist_get(&pid) {
                    if let Some(track) = details.track_list.get(index).cloned() {
                        let ctx = details.playlist.uri.clone();
                        self.play_context(&track.uri, Some(&ctx));
                    }
                }
            }
            Action::DeletePlaylist(id) => match self.backend.playlist_delete(&id) {
                Ok(()) => {
                    self.push_toast("Playlist deleted", "", None, None);
                    if self.route == Route::Playlist(id) {
                        self.navigate(Route::Library);
                    }
                    self.invalidate_snapshot();
                }
                Err(e) => self.push_toast("Could not delete playlist", e, None, None),
            },
            Action::OpenProfile => self.open_profile(now),
            Action::AddQueueTracks(tracks) => {
                let mut count = 0usize;
                for t in &tracks {
                    if self.backend.queue_add(t.clone(), "end").is_ok() {
                        count += 1;
                    }
                }
                if count > 0 {
                    let desc = if count == 1 {
                        tracks.first().map_or_default(|t| t.name.clone())
                    } else {
                        format!("{count} tracks")
                    };
                    self.push_toast("Added to queue", desc, None, None);
                }
            }
            Action::SetSort { library, mode } => {
                if library {
                    self.library_sort = mode;
                } else {
                    self.collection_sort = mode;
                }
            }
            Action::SetLyricsProvider(p) => {
                self.lyrics_provider = p;
                self.lyrics_loaded_uri.clear();
                self.lyrics = None;
                self.lyrics_error = None;
            }
            Action::SetLyricsOffset(v) => {
                self.lyrics_offset = v;
                self.lyrics_loaded_uri.clear();
            }
            Action::TransferPlayback(device_id) => {
                match self.backend.transfer_playback(&device_id, false) {
                    Ok(()) => self.push_toast("Playback moved", device_id, None, None),
                    Err(e) => self.push_toast("Could not change output", e, None, None),
                }
            }
            Action::SaveShow(show, save) => {
                let res = if save {
                    self.backend.save_show(show.clone())
                } else {
                    self.backend.remove_show(show.clone())
                };
                match res {
                    Ok(()) => self.push_toast(
                        if save {
                            "Show saved to library"
                        } else {
                            "Show removed from library"
                        },
                        &show.name,
                        None,
                        None,
                    ),
                    Err(e) => self.push_toast("Could not update show", e, None, None),
                }
            }
            Action::SaveAudiobook(book, save) => {
                let res = if save {
                    self.backend.save_audiobook(book.clone())
                } else {
                    self.backend.remove_audiobook(book.clone())
                };
                match res {
                    Ok(()) => self.push_toast(
                        if save {
                            "Audiobook saved to library"
                        } else {
                            "Audiobook removed from library"
                        },
                        &book.name,
                        None,
                        None,
                    ),
                    Err(e) => self.push_toast("Could not update audiobook", e, None, None),
                }
            }
            Action::SaveEpisode(episode, save) => {
                let res = if save {
                    self.backend.save_episode(episode.clone())
                } else {
                    self.backend.remove_episode(episode.clone())
                };
                match res {
                    Ok(()) => self.push_toast(
                        if save {
                            "Episode saved"
                        } else {
                            "Episode removed"
                        },
                        &episode.name,
                        None,
                        None,
                    ),
                    Err(e) => self.push_toast("Could not update episode", e, None, None),
                }
            }
            Action::PlayWithContext { uri, context } => {
                self.play_context(&uri, context.as_deref());
            }
            Action::OpenImportTracks(id) => {
                self.open_dialog(DialogKind::ImportTracks { playlist_id: id }, now);
            }
            Action::PickLocalFolder => {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    let folder = path.to_string_lossy().to_string();
                    self.local_folder = folder.clone();
                    self.push_toast("Local folder selected", folder, None, None);
                }
            }
            Action::ScanLocalFolder => {
                let folder = self.local_folder.trim().to_string();
                if folder.is_empty() {
                    self.local_scan = Some(Err("Choose a local audio folder first.".into()));
                } else {
                    let result = self.backend.local_scan(&folder);
                    if let Err(err) = &result {
                        if is_loading_error(err) {
                            self.local_scan = None;
                            self.local_scan_pending = Some(folder);
                        } else {
                            self.finish_local_scan(result);
                        }
                    } else {
                        self.finish_local_scan(result);
                    }
                }
            }
            Action::ToggleMiniplayer => {
                self.mini_open = !self.mini_open;
            }
            Action::SetPlaybackSpeed(speed) => {
                let mut next = self.audio_settings.clone();
                next.playback_speed = speed;
                self.save_audio_settings(next);
            }
            Action::GoToRadio { seed_uri, name } => match self.backend.radio_for_seed(&seed_uri) {
                Ok(details) => {
                    let id = details
                        .playlist
                        .uri
                        .strip_prefix("spotify:playlist:")
                        .unwrap_or(&details.playlist.id)
                        .to_string();
                    self.radio_details = Some(details);
                    self.push_toast("Radio ready", &name, None, None);
                    self.navigate(Route::Playlist(id));
                }
                Err(e) if is_loading_error(&e) => {
                    self.radio_pending = Some((seed_uri, name));
                }
                Err(e) => self.push_toast("Could not start radio", e, None, None),
            },
            Action::OpenUserProfile(id) => {
                self.settings_open = false;
                self.profile_open = false;
                self.search_open = false;
                self.side_open = false;
                self.navigate(Route::User(id));
            }
            Action::FollowUser { id, follow } => {
                self.follow_pending = Some((id, follow));
                self.poll_follow_pending();
            }
            Action::OpenCredits {
                track_uri,
                track_name,
            } => {
                self.open_dialog(
                    DialogKind::Credits {
                        track_uri,
                        track_name,
                    },
                    now,
                );
            }
            Action::PrefetchLiked => {
                self.prefetch_pending = Some(Vec::new());
                self.poll_prefetch_pending();
            }
            Action::ClearCache => {
                self.cache_clear_pending = true;
                self.poll_cache_clear_pending();
            }
            Action::SaveWebCookie => {
                let val = self.web_cookie_input.trim().to_string();
                if val.is_empty() {
                    self.push_toast(
                        "Cookie is empty",
                        "Paste your sp_dc value from open.spotify.com.",
                        None,
                        None,
                    );
                } else {
                    self.cookie_pending = Some(true);
                    self.poll_cookie_pending();
                }
            }
            Action::ClearWebCookie => {
                self.cookie_pending = Some(false);
                self.poll_cookie_pending();
            }
            Action::FriendSetHidden { username, hide } => {
                self.friend_hide_pending = Some((username, hide));
                self.poll_friend_hide_pending();
            }
            Action::BlendCreate => {
                if let Some(dlg) = self.dialog.as_mut() {
                    dlg.blend_pending = Some("create".into());
                    dlg.busy = true;
                }
            }
            Action::BlendJoin(invite) => {
                if let Some(dlg) = self.dialog.as_mut() {
                    dlg.input_query = invite;
                    dlg.blend_pending = Some("join".into());
                    dlg.busy = true;
                }
            }
            Action::BlendLeave(_uri) => {
                if let Some(dlg) = self.dialog.as_mut() {
                    dlg.blend_pending = Some("leave".into());
                    dlg.busy = true;
                }
            }
            Action::SetAutoplay(on) => {
                self.audio_settings.autoplay = on;
                let next = self.audio_settings.clone();
                self.save_audio_settings(next);
                self.push_toast(
                    if on { "Autoplay on" } else { "Autoplay off" },
                    "Saved in audio settings.",
                    None,
                    None,
                );
            }
            Action::OpenSide(tab) => {
                self.open_side(tab);
            }
            Action::ToggleSide(tab) => {
                if self.side_open && self.side_tab == tab {
                    self.side_open = false;
                } else {
                    self.open_side(tab);
                }
            }
            Action::RefreshFriends => {
                if self.rate_limit_blocked() {
                    return;
                }
                self.backend.retry_failed();
                self.friends_cache = None;
                self.friends_at = -100.0;
                self.friends_loaded = false;
            }
            Action::Toast(title, desc) => self.push_toast(title, desc, None, None),
        }
    }

    pub fn open_side(&mut self, tab: SideTab) {
        self.side_open = true;
        self.side_tab = tab;
        self.queue_open = false;
        if tab == SideTab::Friends {
            self.friends_at = -100.0;
            if !self.friends_loaded {
                self.friends_cache = None;
            }
        }
    }

    fn poll_follow_pending(&mut self) {
        let Some((id, follow)) = self.follow_pending.clone() else {
            return;
        };
        let res = if follow {
            self.backend.follow_user(&id)
        } else {
            self.backend.unfollow_user(&id)
        };
        match res {
            Ok(()) => {
                self.follow_pending = None;
                self.followed_users_cache = None;
                self.followed_at = -100.0;
                self.user_profile_cache = None;
                self.push_toast(
                    if follow { "Following" } else { "Unfollowed" },
                    &id,
                    None,
                    None,
                );
            }
            Err(e) if is_loading_error(&e) => {}
            Err(e) => {
                self.follow_pending = None;
                self.push_toast(
                    if follow {
                        "Could not follow user"
                    } else {
                        "Could not unfollow user"
                    },
                    e,
                    None,
                    None,
                );
            }
        }
    }

    fn poll_cache_clear_pending(&mut self) {
        if !self.cache_clear_pending {
            return;
        }
        match self.backend.clear_cache() {
            Ok(()) => {
                self.cache_clear_pending = false;
                self.cache_info_cache = None;
                self.cache_at = -100.0;
                self.push_toast(
                    "Audio cache cleared",
                    "Encrypted audio files removed.",
                    None,
                    None,
                );
            }
            Err(e) if is_loading_error(&e) => {}
            Err(e) => {
                self.cache_clear_pending = false;
                self.push_toast("Could not clear cache", e, None, None);
            }
        }
    }

    fn poll_prefetch_pending(&mut self) {
        let Some(tracks) = self.prefetch_pending.clone() else {
            return;
        };
        let tracks = if tracks.is_empty() {
            match self.backend.liked_details() {
                Ok(details) => details.track_list,
                Err(e) if is_loading_error(&e) => return,
                Err(e) => {
                    self.prefetch_pending = None;
                    self.push_toast("Could not read Liked Songs", e, None, None);
                    return;
                }
            }
        } else {
            tracks
        };
        if tracks.is_empty() {
            self.prefetch_pending = None;
            self.push_toast("No liked songs to cache", "", None, None);
            return;
        }
        match self.backend.prefetch(&tracks) {
            Ok(report) => {
                self.prefetch_pending = None;
                self.cache_info_cache = None;
                self.cache_at = -100.0;
                let desc = report.message.unwrap_or_else(|| {
                    format!(
                        "Kept {} of {} tracks in the encrypted cache.",
                        report.accepted, report.requested
                    )
                });
                self.push_toast("Keep cached", desc, None, None);
            }
            Err(e) if is_loading_error(&e) => {
                self.prefetch_pending = Some(tracks);
            }
            Err(e) => {
                self.prefetch_pending = None;
                self.push_toast("Could not prefetch tracks", e, None, None);
            }
        }
    }

    fn poll_cookie_pending(&mut self) {
        let Some(save) = self.cookie_pending else {
            return;
        };
        let res = if save {
            let val = self.web_cookie_input.trim().to_string();
            if val.is_empty() {
                self.cookie_pending = None;
                return;
            }
            self.backend.set_web_cookie(Some(&val))
        } else {
            self.backend.clear_web_cookie()
        };
        match res {
            Ok(()) => {
                self.cookie_pending = None;
                if save {
                    self.web_cookie_input.clear();
                    self.push_toast(
                        "Web session saved",
                        "Optional cookie stored in the secure store. Sign out clears it.",
                        None,
                        None,
                    );
                } else {
                    self.push_toast(
                        "Web session cleared",
                        "Stored sp_dc cookie removed.",
                        None,
                        None,
                    );
                }
                self.account_info_cache = None;
                self.account_at = -100.0;
                self.followed_users_cache = None;
                self.friends_cache = None;
                self.friends_loaded = false;
                self.friends_at = -100.0;
            }
            Err(e) if is_loading_error(&e) => {}
            Err(e) => {
                self.cookie_pending = None;
                self.push_toast(
                    if save {
                        "Could not save web session"
                    } else {
                        "Could not clear web session"
                    },
                    e,
                    None,
                    None,
                );
            }
        }
    }

    fn poll_friend_hide_pending(&mut self) {
        let Some((username, hide)) = self.friend_hide_pending.clone() else {
            return;
        };
        match self.backend.friend_hide(&username, hide) {
            Ok(()) => {
                self.friend_hide_pending = None;
                self.friend_hidden.insert(
                    username.clone(),
                    FriendHiddenState {
                        state: if hide {
                            "HIDDEN_CAN_UNHIDE".into()
                        } else {
                            "VISIBLE_CAN_HIDE".into()
                        },
                        hidden: hide,
                        can_hide: !hide,
                        can_unhide: hide,
                    },
                );
                self.friends_cache = None;
                self.friends_at = -100.0;
                self.push_toast(
                    if hide {
                        "Activity hidden from friend"
                    } else {
                        "Activity visible to friend"
                    },
                    &username,
                    None,
                    None,
                );
            }
            Err(e) if is_loading_error(&e) => {}
            Err(e) => {
                self.friend_hide_pending = None;
                self.push_toast("Could not update listening activity privacy", e, None, None);
            }
        }
    }

    fn poll_feature_actions(&mut self) {
        if let Some((seed_uri, name)) = self.radio_pending.clone() {
            match self.backend.radio_for_seed(&seed_uri) {
                Ok(details) => {
                    self.radio_pending = None;
                    let id = details
                        .playlist
                        .uri
                        .strip_prefix("spotify:playlist:")
                        .unwrap_or(&details.playlist.id)
                        .to_string();
                    self.radio_details = Some(details);
                    self.push_toast("Radio ready", &name, None, None);
                    self.navigate(Route::Playlist(id));
                }
                Err(e) if is_loading_error(&e) => {}
                Err(e) => {
                    self.radio_pending = None;
                    self.push_toast("Could not start radio", e, None, None);
                }
            }
        }
        self.poll_follow_pending();
        self.poll_cache_clear_pending();
        self.poll_prefetch_pending();
        self.poll_cookie_pending();
        self.poll_friend_hide_pending();
        if let Some((from, to)) = self.queue_reorder_pending {
            match self.backend.queue_reorder(from, to) {
                Ok(_) => {
                    self.queue_reorder_pending = None;
                }
                Err(e) if is_loading_error(&e) => {}
                Err(e) => {
                    self.queue_reorder_pending = None;
                    self.push_toast("Could not reorder queue", e, None, None);
                }
            }
        }
        if let Some(undo) = self.queue_undo_pending.clone() {
            match self.backend.queue_undo_remove(undo.clone()) {
                Ok(_) => {
                    self.queue_undo_pending = None;
                    self.push_toast("Restored to queue", &undo.track.name, None, None);
                }
                Err(e) if is_loading_error(&e) => {}
                Err(e) => {
                    self.queue_undo_pending = None;
                    self.push_toast("Could not restore", e, None, None);
                }
            }
        }
        if self.queue_clear_pending {
            match self.backend.queue_clear() {
                Ok(()) => {
                    self.queue_clear_pending = false;
                    self.push_toast("Queue cleared", "", None, None);
                }
                Err(e) if is_loading_error(&e) => {}
                Err(e) => {
                    self.queue_clear_pending = false;
                    self.push_toast("Could not clear queue", e, None, None);
                }
            }
        }
    }

    // -------------------------- frame --------------------------

    fn handle_keys(&mut self, ctx: &egui::Context) {
        if !self.backend.auth_status().authenticated {
            return;
        }
        let mods = ctx.input(|i| i.modifiers);
        let mod_key = mods.command || mods.ctrl || mods.mac_cmd;
        let typing = ctx.memory(|m| m.focused()).is_some();
        let now = self.now;

        if let Some(rec) = self.recording_shortcut.clone() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.recording_shortcut = None;
                return;
            }
            let pressed = first_pressed_key(ctx);
            if let Some(k) = pressed {
                let combo = format_combo(mods, k);
                self.settings.shortcuts.insert(rec, combo);
                self.recording_shortcut = None;
                self.push_toast("Shortcut updated", "", None, None);
                return;
            }
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.queue_drag.is_some() {
                self.queue_drag = None;
                self.queue_drag_target = None;
            } else if self.context_menu.is_some() {
                self.context_menu = None;
            } else if self.dialog.is_some() {
                self.close_dialog();
            } else if self.settings_open {
                self.settings_open = false;
                self.recording_shortcut = None;
            } else if self.profile_open {
                self.profile_open = false;
            } else if self.search_open {
                self.close_search(now);
            } else if self.fullscreen_open {
                self.fullscreen_open = false;
            } else if self.queue_open {
                self.queue_open = false;
            } else if self.side_open {
                self.side_open = false;
            } else if !typing && self.can_back() {
                self.go_back();
            } else if typing && self.search_open {
                self.close_search(now);
            }
            return;
        }

        // Modal dialogs own the keyboard while open.
        if self.dialog.is_some() || self.settings_open || self.profile_open {
            return;
        }

        // The search shortcut works even while the search input owns focus:
        // it re-focuses the open input instead of closing it.
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "search") {
            if self.search_open {
                self.search_focus_once = true;
            } else {
                self.open_search(now);
            }
            return;
        }

        if typing {
            if self.search_open {
                let (down, up, enter) = ctx.input(|i| {
                    (
                        i.key_pressed(Key::ArrowDown),
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::Enter),
                    )
                });
                let count = self.search_results.as_ref().map_or(0, |r| r.items.len());
                if down && count > 0 {
                    self.search_selected = if self.search_selected >= count {
                        0
                    } else {
                        (self.search_selected + 1) % count
                    };
                }
                if up && count > 0 {
                    self.search_selected = if self.search_selected >= count {
                        count - 1
                    } else {
                        (self.search_selected + count - 1) % count
                    };
                }
                if enter {
                    self.activate_search_selection();
                }
            }
            return;
        }

        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "queue") {
            self.queue_open = !self.queue_open;
            return;
        }
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "fullscreen") {
            if self.backend.player_state().track.is_some() {
                self.fullscreen_open = !self.fullscreen_open;
            }
            return;
        }
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "playPause") {
            if self.backend.player_state().track.is_some() {
                let _ = {
                    let r = self.backend.toggle_play();
                    self.act(r, "Could not change playback")
                };
            }
            return;
        }
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "next")
            || (!mod_key && ctx.input(|i| i.key_pressed(Key::N)))
        {
            let _ = {
                let r = self.backend.next();
                self.act(r, "Could not skip track")
            };
            return;
        }
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "previous")
            || (!mod_key && ctx.input(|i| i.key_pressed(Key::P)))
        {
            let _ = {
                let r = self.backend.back();
                self.act(r, "Could not go back")
            };
            return;
        }
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "seekForward") {
            let p = self.backend.progress_ms();
            let d = self.backend.duration_ms();
            if let Err(e) = self.backend.seek((p + 5000).min(d.max(p))) {
                self.push_toast("Could not seek", e, None, None);
            }
            return;
        }
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "seekBack") {
            let p = self.backend.progress_ms();
            if let Err(e) = self.backend.seek(p.saturating_sub(5000)) {
                self.push_toast("Could not seek", e, None, None);
            }
            return;
        }
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "like") {
            if let Some(track) = self.backend.player_state().track {
                let liked = self.backend.is_liked(&track.uri);
                if self.backend.set_liked(&track.uri, !liked).is_ok() {
                    self.push_toast(
                        if liked {
                            "Removed from Liked Songs"
                        } else {
                            "Saved to Liked Songs"
                        },
                        &track.name,
                        None,
                        None,
                    );
                }
            }
            return;
        }
        if combo_matches_shortcut(&self.settings, ctx, mods, mod_key, "mute") {
            let _ = {
                let r = self.backend.toggle_mute();
                self.act(r, "Could not change mute")
            };
        }
    }

    pub fn activate_search_selection(&mut self) {
        let Some(results) = self.search_results.clone() else {
            return;
        };
        let Some(item) = results.items.get(self.search_selected).cloned() else {
            return;
        };
        self.backend
            .add_search_history(self.search_query.trim(), Some(item.clone()));
        match item.kind.as_str() {
            "track" => {
                if let Some(track) = &item.track {
                    let ctx = if self.settings.default_context == DefaultContext::Album {
                        Some(item.uri.clone())
                    } else {
                        None
                    };
                    self.play_context(&track.uri, ctx.as_deref());
                }
            }
            "album" => {
                if let Some(id) = item.uri.strip_prefix("spotify:album:") {
                    self.navigate(Route::Album(id.to_string()));
                }
            }
            "artist" => {
                if let Some(id) = item.uri.strip_prefix("spotify:artist:") {
                    self.navigate(Route::Artist(id.to_string()));
                }
            }
            "playlist" => {
                if let Some(id) = item.uri.strip_prefix("spotify:playlist:") {
                    self.navigate(Route::Playlist(id.to_string()));
                }
            }
            "user" => {
                let id = item
                    .uri
                    .strip_prefix("spotify:user:")
                    .unwrap_or(&item.id)
                    .to_string();
                self.close_search(self.now);
                self.navigate(Route::User(id));
            }
            _ => {}
        }
    }

    fn paint_rail(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        snap: &Snapshot,
        shell: Rect,
        now: f64,
    ) {
        let rail = Rect::from_min_size(shell.min, vec2(self.layout.rail_width, shell.height()));
        let cx = rail.center().x;

        // Brand mark: 28x28 at top with 11px top padding and 9px bottom margin.
        let logo_rect =
            Rect::from_center_size(pos2(cx, rail.top() + 11.0 + 14.0), vec2(28.0, 28.0));
        let logo_id = egui::Id::new("rail-logo");
        let logo_resp = ui.interact(logo_rect, logo_id, Sense::click());
        if logo_resp.hovered() {
            ui::rounded_image(
                painter,
                logo_rect,
                8.0,
                egui::TextureId::Managed(0),
                Color32::TRANSPARENT,
                1,
            );
        }
        let logo_rect_pressed = if logo_resp.is_pointer_button_down_on() {
            Rect::from_center_size(logo_rect.center(), vec2(25.5, 25.5))
        } else {
            logo_rect
        };
        self.paint_brand_mark(painter, logo_rect_pressed);
        if logo_resp.clicked() {
            self.navigate(Route::Home);
        }
        if logo_resp.hovered() {
            self.tip(ui, "Home", logo_rect);
        }

        // Navigation items 44x36 radius 9 with 8px gap, top after logo+9.
        let mut y = rail.top() + 11.0 + 28.0 + 9.0 + 8.0;
        let nav: [(&str, &str, &str, bool, &str); 5] = [
            (
                egui_phosphor::regular::HOUSE,
                "Home",
                "home",
                self.route == Route::Home,
                "",
            ),
            (
                egui_phosphor::regular::COMPASS,
                "Browse",
                "browse",
                matches!(self.route, Route::Browse | Route::BrowsePage(_)),
                "",
            ),
            (
                egui_phosphor::regular::MAGNIFYING_GLASS,
                "Search",
                "search",
                self.search_open,
                "tooltip:Open search",
            ),
            (
                egui_phosphor::regular::BOOKS,
                "Library",
                "library",
                self.route == Route::Library,
                "",
            ),
            (
                egui_phosphor::regular::GEAR,
                "Settings",
                "settings",
                self.settings_open,
                "",
            ),
        ];
        for (icon, label, id_key, active, _) in nav {
            let rect = Rect::from_min_size(
                pos2(cx - self.layout.rail_item_width / 2.0, y),
                vec2(self.layout.rail_item_width, self.layout.rail_item_height),
            );
            let id = egui::Id::new(("rail-nav", id_key));
            let resp = ui
                .interact(rect, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if active {
                painter.rect_filled(
                    rect,
                    corner(self.layout.rail_item_radius),
                    c(self.theme.active),
                );
            } else if resp.hovered() {
                painter.rect_filled(
                    rect,
                    corner(self.layout.rail_item_radius),
                    c(self.theme.hover),
                );
            }
            let opacity = if active || resp.hovered() { 1.0 } else { 0.65 };
            let icon_size = if resp.is_pointer_button_down_on() {
                23.5
            } else {
                26.0
            };
            if resp.hovered() && !active {
                // hover opacity 0.95
                ui::icon_center(
                    painter,
                    rect,
                    icon,
                    icon_size,
                    ui::scale_alpha(c(self.theme.text), 0.95),
                );
            } else {
                ui::icon_center(
                    painter,
                    rect,
                    icon,
                    icon_size,
                    ui::scale_alpha(c(self.theme.text), opacity),
                );
            }
            let tip_label = crate::i18n::t(&self.settings.language, label);
            if resp.hovered() {
                self.tip(ui, tip_label, rect);
            }
            if resp.has_focus() && !resp.hovered() {
                self.tip_focus(ui, tip_label, rect, true);
            }
            if resp.clicked() {
                match id_key {
                    "home" => self.navigate(Route::Home),
                    "browse" => self.navigate(Route::Browse),
                    "search" => {
                        if self.search_open {
                            self.close_search(now);
                        } else {
                            self.open_search(now);
                        }
                    }
                    "library" => self.navigate(Route::Library),
                    "settings" => self.open_settings(now),
                    _ => {}
                }
            }
            y += self.layout.rail_item_height + 8.0;
        }
        y += 12.0; // top of nav pad bottom 14 + divider spacing.

        // Divider 26x1.
        let divider = Rect::from_center_size(
            pos2(
                cx,
                rail.top() + 11.0 + 28.0 + 9.0 + 8.0 + 5.0 * 36.0 + 4.0 * 8.0 + 14.0,
            ),
            vec2(26.0, 1.0),
        );
        let divider_col = if self.theme_mode == ThemeMode::Dark {
            ui::white(36)
        } else {
            ui::black(36)
        };
        painter.rect_filled(divider, egui::CornerRadius::ZERO, divider_col);

        // Library list from below divider to above avatar.
        let list_top = divider.bottom() + 12.0;
        let avatar_size = 40.0;
        let list_bottom = shell.bottom() - 6.0 - avatar_size - 12.0;
        let list_rect =
            Rect::from_min_max(pos2(rail.left(), list_top), pos2(rail.right(), list_bottom));
        let items = rail_entries(&snap.library, &self.settings);
        if self.settings.sidebar_show {
            let pitch = 46.0;
            let total_h = items.len() as f32 * pitch - 6.0;
            self.rail_scroll.max = (total_h - list_rect.height()).max(0.0);
            if self.rail_scroll.max > 0.0 && ui.rect_contains_pointer(list_rect) {
                let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                if wheel.abs() > 0.05 {
                    self.rail_scroll.scroll_by(-wheel, now);
                }
            }
            self.rail_scroll.clamp();
            let scroll = self.rail_scroll.offset;
            let clip = painter.with_clip_rect(list_rect);
            for (idx, entry) in items.iter().enumerate() {
                let key = entry.key.as_str();
                let cover = entry.cover.as_str();
                let pinned = entry.pinned;
                let kind = entry.kind;
                let y = list_top + idx as f32 * pitch - scroll;
                let item_rect = Rect::from_min_size(pos2(cx - 20.0, y), vec2(40.0, 40.0));
                if item_rect.bottom() <= list_top || item_rect.top() >= list_bottom {
                    continue;
                }
                // Staggered entry: each cover slides in 6px and fades over 280 ms.
                let enter = if self.reduced() {
                    1.0
                } else {
                    ui::ease_out_calm(ui::progress(
                        now,
                        self.start_time + idx as f64 * 0.035,
                        280.0,
                    ))
                };
                let item_rect = item_rect.translate(vec2(-6.0 * (1.0 - enter), 0.0));
                let mut ip = clip.clone();
                ip.set_opacity(enter.max(0.01));
                let id = egui::Id::new(("rail-item", key));
                let resp = ui
                    .interact(item_rect, id, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let is_active = match kind {
                    Some("liked") => self.route == Route::Liked,
                    Some("local") => self.route == Route::LocalFiles,
                    _ => matches!(&self.route, Route::Playlist(id) if id == key),
                };
                // Draw cover.
                let tex = if cover == "liked" {
                    None
                } else if cover == "local" {
                    None
                } else {
                    self.covers.get(ui.ctx(), cover)
                };
                if cover == "liked" {
                    ip.rect_filled(item_rect, corner(8.0), c(self.theme.accent));
                    ui::icon_fill(
                        &ip,
                        item_rect,
                        egui_phosphor::fill::HEART,
                        18.0,
                        c(self.theme.btn_text),
                    );
                } else if cover == "local" {
                    ip.rect_filled(item_rect, corner(8.0), c(self.theme.elevated));
                    ui::icon_center(
                        &ip,
                        item_rect,
                        egui_phosphor::regular::FOLDER,
                        18.0,
                        c(self.theme.text_2),
                    );
                } else if let Some(tex) = tex {
                    ui::paint_cover_tex(&ip, item_rect, 8.0, &tex);
                } else {
                    ip.rect_filled(item_rect, corner(8.0), c(self.theme.elevated));
                    ui::icon_center(
                        &ip,
                        item_rect,
                        egui_phosphor::regular::MUSIC_NOTES,
                        18.0,
                        c(self.theme.text_3),
                    );
                }
                // Pinned badge: circular cutout in the shell background with an accent pin.
                if pinned {
                    let corner_pt = item_rect.right_bottom() - vec2(1.0, 1.0);
                    ip.circle_filled(corner_pt, 11.0, c(self.theme.bg));
                    ip.circle_filled(corner_pt, 7.5, c(self.theme.accent));
                    ui::icon_center(
                        &ip,
                        Rect::from_center_size(corner_pt, vec2(12.0, 12.0)),
                        egui_phosphor::regular::PUSH_PIN,
                        9.0,
                        c(self.theme.btn_text),
                    );
                }
                if resp.hovered() {
                    ip.rect_stroke(
                        item_rect,
                        corner(8.0),
                        Stroke::new(1.0, c(self.theme.border_strong)),
                        egui::StrokeKind::Inside,
                    );
                }
                if is_active {
                    ip.rect_filled(item_rect, corner(8.0), ui::white(20));
                }
                if resp.hovered() || resp.has_focus() {
                    self.tip(ui, &key_label(snap, key, cover), item_rect);
                }
                if resp.clicked() {
                    match kind {
                        Some("liked") => self.navigate(Route::Liked),
                        Some("local") => self.navigate(Route::LocalFiles),
                        _ => self.navigate(Route::Playlist(key.to_string())),
                    }
                }
                if resp.secondary_clicked() {
                    let pos = resp.interact_pointer_pos().unwrap_or(item_rect.center());
                    let mut menu = Vec::new();
                    if let Some("local") = kind {
                        menu.push(MenuItem::new(
                            "hide",
                            "Hide",
                            egui_phosphor::regular::EYE_SLASH,
                            Action::HideSidebar("local".into()),
                        ));
                    } else if kind.is_none() {
                        let mut pin = MenuItem::new(
                            "pin",
                            if pinned { "Unpin" } else { "Pin" },
                            egui_phosphor::regular::PUSH_PIN,
                            Action::PinSidebar(key.to_string()),
                        );
                        menu.push(pin);
                        pin = MenuItem::new(
                            "hide",
                            "Hide",
                            egui_phosphor::regular::EYE_SLASH,
                            Action::HideSidebar(key.to_string()),
                        );
                        menu.push(pin);
                    }
                    if !menu.is_empty() {
                        self.open_context_menu(pos, menu, now);
                    }
                }
            }
            // Edge fades when the list can scroll.
            if total_h > list_rect.height() {
                for i in 0..8 {
                    let a = (1.0 - i as f32 / 8.0) * 0.65;
                    let top_band =
                        Rect::from_min_size(pos2(rail.left(), list_top), vec2(rail.width(), 2.0));
                    painter.rect_filled(
                        top_band.translate(vec2(0.0, i as f32 * 2.0)),
                        egui::CornerRadius::ZERO,
                        ui::scale_alpha(c(self.theme.surface), a),
                    );
                    let bot_band = Rect::from_min_size(
                        pos2(rail.left(), list_bottom - (i as f32 + 1.0) * 2.0),
                        vec2(rail.width(), 2.0),
                    );
                    painter.rect_filled(
                        bot_band,
                        egui::CornerRadius::ZERO,
                        ui::scale_alpha(c(self.theme.surface), a),
                    );
                }
            }
        }

        // Avatar at the bottom, 40x40 radius 8.
        let avatar_rect = Rect::from_min_size(
            pos2(cx - 20.0, shell.bottom() - 6.0 - avatar_size),
            vec2(avatar_size, avatar_size),
        );
        let avatar_resp = ui
            .interact(avatar_rect, egui::Id::new("rail-avatar"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let profile_ok = snap.profile.as_ref().ok();
        let profile_name = profile_ok.map_or("Profile", |p| p.name.as_str());
        if let Some(url) = profile_ok.map(|p| p.avatar.as_str()) {
            if let Some(tex) = self.covers.get(ui.ctx(), url) {
                ui::paint_cover_tex(painter, avatar_rect, 8.0, &tex);
            } else {
                painter.rect_filled(avatar_rect, corner(8.0), c(self.theme.elevated));
            }
        } else {
            painter.rect_filled(avatar_rect, corner(8.0), c(self.theme.elevated));
            ui::icon_center(
                painter,
                avatar_rect,
                egui_phosphor::regular::USER,
                18.0,
                c(self.theme.text_3),
            );
        }
        // Auth status badge on the avatar (green when a session is active).
        let authed = self.backend.auth_status().authenticated;
        let dot = avatar_rect.right_bottom() - vec2(2.0, 2.0);
        painter.circle_filled(dot, 7.0, c(self.theme.bg));
        painter.circle_filled(
            dot,
            5.0,
            if authed {
                Color32::from_rgb(0x1e, 0xd7, 0x60)
            } else {
                c(self.theme.text_3)
            },
        );
        if avatar_resp.hovered() {
            painter.rect_stroke(
                avatar_rect,
                corner(8.0),
                Stroke::new(1.0, c(self.theme.border_strong)),
                egui::StrokeKind::Inside,
            );
            self.tip(ui, profile_name, avatar_rect);
        }
        if avatar_resp.clicked() {
            self.open_profile(now);
        }
    }

    pub(crate) fn paint_brand_mark_pub(&self, painter: &egui::Painter, rect: Rect) {
        self.paint_brand_mark(painter, rect);
    }

    fn paint_brand_mark(&self, painter: &egui::Painter, rect: Rect) {
        // Three orbiting arcs and a dot form the Spline mark in the accent color.
        let col = c(self.theme.accent_text);
        let center = rect.center();
        for i in 0..3 {
            let r = 11.0 - i as f32 * 3.2;
            let pts = 18;
            let mut prev = None;
            for k in 0..=pts {
                let a = -0.6 + (k as f32 / pts as f32) * std::f32::consts::TAU * 0.78;
                let pos = pos2(
                    center.x + r * a.cos(),
                    center.y + r * 0.62 * a.sin() - i as f32 * 1.4,
                );
                if let Some(p) = prev {
                    painter.line_segment(
                        [p, pos],
                        Stroke::new(2.2, ui::scale_alpha(col, 0.9 - i as f32 * 0.2)),
                    );
                }
                prev = Some(pos);
            }
        }
        painter.circle_filled(
            pos2(rect.right() - 7.0, rect.top() + 7.0),
            2.4,
            c(self.theme.accent),
        );
    }

    fn paint_header(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        _snap: &Snapshot,
        shell: Rect,
        now: f64,
    ) {
        let ctx = ui.ctx().clone();
        let (mx, _, mw, _) = self
            .layout
            .main_rect((shell.width() + 12.0, shell.height() + 12.0));
        let header = Rect::from_min_size(
            pos2(shell.left() + mx - self.layout.inset, shell.top()),
            vec2(mw, self.layout.header_height),
        );
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let _fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));

        // Window controls capsule top-right: 32px tall, 26px buttons, 2px gap, 3px pad.
        let btn = self.layout.window_button;
        let gap = 2.0;
        let pad = 3.0;
        let count = 3.0;
        let capsule_w = count * btn + (count - 1.0) * gap + pad * 2.0;
        let capsule = Rect::from_min_size(
            pos2(header.right() - 6.0 - capsule_w, shell.top() + 6.0),
            vec2(capsule_w, self.layout.window_capsule_height),
        );
        painter.rect_filled(
            capsule,
            corner(8.0),
            Color32::from_rgba_unmultiplied(0, 0, 0, 128),
        );
        let buttons: [(&str, &str, &str); 3] = [
            (egui_phosphor::bold::MINUS, "Minimize", "min"),
            (
                if maximized {
                    egui_phosphor::bold::COPY
                } else {
                    egui_phosphor::bold::SQUARE
                },
                if maximized { "Restore" } else { "Maximize" },
                "max",
            ),
            (egui_phosphor::bold::X, "Close", "close"),
        ];
        let mut bx = capsule.left() + pad;
        for (icon, label, id) in buttons {
            let rect = Rect::from_min_size(
                pos2(bx, capsule.top() + (capsule.height() - btn) / 2.0),
                vec2(btn, btn),
            );
            let resp = ui
                .interact(rect, egui::Id::new(("win", id)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                let fill = if id == "close" {
                    Color32::from_rgb(0xE8, 0x11, 0x23)
                } else {
                    ui::white(31)
                };
                painter.rect_filled(rect, corner(8.0), fill);
            }
            let col = Color32::from_white_alpha(if resp.hovered() { 255 } else { 178 });
            ui::icon_bold(painter, rect, icon, 14.0, col);
            if resp.hovered() {
                self.tip(ui, label, rect);
            }
            if resp.clicked() {
                match id {
                    "min" => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                    "max" => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                    "close" => ctx.send_viewport_cmd(ViewportCommand::Close),
                    _ => {}
                }
            }
            bx += btn + gap;
        }

        // Drag region.
        let drag_rect = Rect::from_min_max(header.min, pos2(capsule.left() - 8.0, header.max.y));
        let drag_resp = ui.interact(
            drag_rect,
            egui::Id::new("header-drag"),
            Sense::click_and_drag(),
        );
        if drag_resp.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag_resp.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }

        // History island at left, 8px offset, 8px gap, 26px buttons.
        let island_x = header.left() + 8.0;
        let can_back = self.can_back();
        let can_forward = self.can_forward();
        let defs: [(&str, bool, &str, &str); 2] = [
            (
                egui_phosphor::bold::ARROW_LEFT,
                can_back,
                "Back",
                "hist-back",
            ),
            (
                egui_phosphor::bold::ARROW_RIGHT,
                can_forward,
                "Forward",
                "hist-fwd",
            ),
        ];
        for (i, (icon, enabled, label, id_key)) in defs.into_iter().enumerate() {
            let rect = Rect::from_min_size(
                pos2(island_x + i as f32 * (26.0 + 8.0), shell.top() + 1.0),
                vec2(26.0, 26.0),
            );
            let resp = ui
                .interact(rect, egui::Id::new(id_key), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if enabled && resp.hovered() {
                painter.rect_filled(rect, corner(8.0), c(self.theme.hover_strong));
            }
            let opacity = if !enabled {
                0.25
            } else if resp.hovered() {
                1.0
            } else {
                0.7
            };
            ui::icon_bold(
                painter,
                rect,
                icon,
                18.0,
                ui::scale_alpha(c(self.theme.text), opacity),
            );
            if enabled && resp.hovered() {
                self.tip(ui, label, rect);
            }
            if resp.clicked() && enabled {
                if i == 0 {
                    self.go_back();
                } else {
                    self.go_forward();
                }
            }
        }
        let _ = now;
    }

    fn paint_page(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        snap: &Snapshot,
        shell: Rect,
        now: f64,
    ) {
        let vp = (shell.width() + 12.0, shell.height() + 12.0);
        let (mx, my, mw, mh) = self.layout.page_rect(vp);
        let full_page = Rect::from_min_size(
            shell.min + vec2(mx - self.layout.inset, my - self.layout.inset),
            vec2(mw, mh),
        );
        let queue_inset = 446.0 * ui::ease_out_calm(self.queue_t);
        let side_inset = 386.0 * ui::ease_out_calm(self.side_t);
        let inset = queue_inset.max(side_inset);
        let page = if inset > 0.5 {
            Rect::from_min_max(
                full_page.min,
                pos2(
                    (full_page.right() - inset).max(full_page.left() + 10.0),
                    full_page.bottom(),
                ),
            )
        } else {
            full_page
        };

        painter.rect_filled(
            page,
            corner(self.layout.panel_radius),
            c(self.theme.surface),
        );
        let content_clip = painter.with_clip_rect(page);

        // Page entry motion: fade with the shell; slide content by 6px during the first 200ms.
        let entry_t = if self.reduced() {
            1.0
        } else {
            ui::progress(now, self.route_start, 200.0)
        };
        let entry = ui::ease_out_calm(entry_t);
        let slide = 6.0 * (1.0 - entry);

        // Clip to the page and apply entry slide + 200 ms route fade.
        let visible = Rect::from_min_max(page.min, pos2(page.max.x, page.max.y + slide));
        let mut fade_painter = content_clip.clone();
        fade_painter.set_opacity(entry);
        let clipped = fade_painter.with_clip_rect(visible);
        let p = &clipped;

        let before_route = self.route.clone();
        match before_route {
            Route::Home => self.paint_home(ui, &p, page, snap, now, entry, slide),
            Route::Browse => self.paint_browse(ui, &p, page, snap, now),
            Route::BrowsePage(uri) => self.paint_browse_page(ui, &p, page, snap, now, &uri),
            Route::Library => self.paint_library(ui, &p, page, snap, now),
            Route::Playlist(id) => {
                self.paint_collection(ui, &p, page, snap, now, CollectionRef::Playlist(id));
            }
            Route::Album(id) => {
                self.paint_collection(ui, &p, page, snap, now, CollectionRef::Album(id));
            }
            Route::Liked => self.paint_collection(ui, &p, page, snap, now, CollectionRef::Liked),
            Route::Artist(id) => self.paint_artist(ui, &p, page, snap, now, &id),
            Route::Show(_) => self.paint_show(ui, &p, page, snap, now),
            Route::Audiobook(_) => self.paint_audiobook(ui, &p, page, snap, now),
            Route::LocalFiles => self.paint_local_files(ui, &p, page, snap, now),
            Route::User(id) => self.paint_user_profile(ui, &p, page, snap, now, &id),
        }
        if self.queue_t > 0.01 || self.queue_open {
            self.paint_queue(ui, snap, full_page, now);
        }
        if self.side_t > 0.01 || self.side_open {
            self.paint_side(ui, snap, full_page, now);
        }
    }

    /// Persistent playback error line above the player bar with Copy, Retry,
    /// and Dismiss. The full text also lives in the error toast and log.
    fn paint_playback_error_strip(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        bar: Rect,
    ) {
        let Some(error) = self.playback_error.clone() else {
            return;
        };
        let strip_h = 46.0;
        let strip = Rect::from_min_max(
            pos2(bar.left() + 8.0, bar.top() - strip_h - 6.0),
            pos2(bar.right() - 8.0, bar.top() - 6.0),
        );
        painter.rect_filled(strip, corner(10.0), c(self.theme.elevated));
        ui::outline_rect(painter, strip, 10.0, c(self.theme.border));
        let warning = Color32::from_rgb(0xf8, 0x90, 0x90);
        ui::icon_center(
            painter,
            Rect::from_center_size(
                pos2(strip.left() + 22.0, strip.center().y),
                vec2(24.0, 24.0),
            ),
            egui_phosphor::regular::WARNING_CIRCLE,
            18.0,
            warning,
        );
        let copy_label = "Copy error";
        let rate_hold = self.backend.rate_limit_hold();
        let rate_remaining = self.backend.rate_limit_remaining_secs();
        let retry_label = retry_button_label("Retry now", rate_hold, rate_remaining);
        let retry_enabled = retry_button_enabled(rate_hold, rate_remaining);
        let copy_w = ui::text_width(ui, copy_label, fonts::body(12.5)) + 24.0;
        let retry_w = ui::text_width(ui, &retry_label, fonts::semibold(12.5)) + 28.0;
        let close_w = 26.0;
        let gap = 8.0;
        let close_rect = Rect::from_center_size(
            pos2(strip.right() - 12.0 - close_w / 2.0, strip.center().y),
            vec2(close_w, 26.0),
        );
        let copy_rect = Rect::from_center_size(
            pos2(close_rect.left() - gap - copy_w / 2.0, strip.center().y),
            vec2(copy_w, 30.0),
        );
        let retry_rect = Rect::from_center_size(
            pos2(copy_rect.left() - gap - retry_w / 2.0, strip.center().y),
            vec2(retry_w, 30.0),
        );
        let text_x = strip.left() + 42.0;
        let text_w = (retry_rect.left() - 10.0 - text_x).max(120.0);
        ui::text_left(
            painter,
            Rect::from_min_size(pos2(text_x, strip.top() + 6.0), vec2(text_w, 15.0)),
            "Playback failed",
            fonts::semibold(11.5),
            c(self.theme.text),
        );
        let err_job = ui::single_line_job(&error, fonts::body(12.5), c(self.theme.text_2), text_w);
        let galley = painter.layout_job(err_job);
        painter.galley(
            pos2(text_x, strip.top() + 23.0),
            galley,
            c(self.theme.text_2),
        );

        let copy_resp = ui
            .interact(
                copy_rect,
                egui::Id::new("player-error-copy"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        painter.rect_filled(
            copy_rect,
            corner(8.0),
            if copy_resp.hovered() {
                c(self.theme.border_strong)
            } else {
                c(self.theme.border)
            },
        );
        ui::text_center(
            painter,
            copy_rect,
            copy_label,
            fonts::body(12.5),
            c(self.theme.text),
        );
        if copy_resp.clicked() {
            self.apply_action(Action::CopyText(error.clone()));
        }

        let retry_resp = ui.interact(
            retry_rect,
            egui::Id::new("player-error-retry"),
            if retry_enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let retry_resp = if retry_enabled {
            retry_resp.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            retry_resp
        };
        let retry_col = if !retry_enabled {
            c(self.theme.fill)
        } else if retry_resp.hovered() {
            c(self.theme.accent).gamma_multiply(0.92)
        } else {
            c(self.theme.accent)
        };
        let retry_text_col = if retry_enabled {
            c(self.theme.btn_text)
        } else {
            c(self.theme.text_3)
        };
        painter.rect_filled(retry_rect, corner(8.0), retry_col);
        ui::text_center(
            painter,
            retry_rect,
            &retry_label,
            fonts::semibold(12.5),
            retry_text_col,
        );
        if retry_resp.clicked() && retry_enabled {
            self.retry_playback();
        }

        let close_resp = ui
            .interact(
                close_rect,
                egui::Id::new("player-error-dismiss"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if close_resp.hovered() {
            painter.rect_filled(close_rect, corner(7.0), c(self.theme.hover));
        }
        ui::icon_center(
            painter,
            close_rect,
            egui_phosphor::regular::X,
            15.0,
            if close_resp.hovered() {
                c(self.theme.text)
            } else {
                c(self.theme.text_3)
            },
        );
        if close_resp.clicked() {
            self.playback_error = None;
            self.playback_error_tracks_backend = false;
        }
    }

    fn paint_player(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        snap: &Snapshot,
        shell: Rect,
        now: f64,
    ) {
        let ctx = ui.ctx().clone();
        let vp = (shell.width() + 12.0, shell.height() + 12.0);
        let (mx, my, mw, mh) = self.layout.player_rect(vp);
        let bar = Rect::from_min_size(
            shell.min + vec2(mx - self.layout.inset, my - self.layout.inset),
            vec2(mw, mh),
        );
        self.paint_playback_error_strip(ui, painter, bar);
        let p = &snap.player;
        let loading_label = self.current_loading_label(p, now);
        let Some(track) = &p.track else {
            painter.rect_filled(bar, corner(self.layout.panel_radius), c(self.theme.primary));
            if let Some(label) = &loading_label {
                let spin_x = bar.left() + 28.0;
                ui::spinner(
                    painter,
                    pos2(spin_x, bar.center().y),
                    7.5,
                    1.8,
                    c(self.theme.text_2),
                    (now * 0.9) as f32,
                );
                ui::text_left(
                    painter,
                    Rect::from_min_size(
                        pos2(spin_x + 20.0, bar.center().y - 9.0),
                        vec2((bar.width() - 76.0).max(40.0), 18.0),
                    ),
                    label.as_str(),
                    fonts::body(13.0),
                    c(self.theme.text_2),
                );
            } else {
                ui::text_center(
                    painter,
                    bar,
                    "Pick a track to start listening",
                    fonts::body(13.0),
                    c(self.theme.text_3),
                );
            }
            return;
        };
        painter.rect_filled(bar, corner(self.layout.panel_radius), c(self.theme.primary));

        // Grid: 280px | 1fr | 280px (relaxes at narrow widths).
        let side_w = if bar.width() < 900.0 {
            220.0_f32.min(bar.width() * 0.3)
        } else {
            280.0_f32.min(bar.width() * 0.32)
        };

        // Cover crossfade: keep the previous texture visible until new has loaded.
        let cover = Rect::from_min_size(
            pos2(
                bar.left() + 8.0,
                bar.center().y - self.layout.player_cover / 2.0,
            ),
            vec2(self.layout.player_cover, self.layout.player_cover),
        );
        let cover_resp = ui
            .interact(cover, egui::Id::new("player-cover"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let swap_t = if self.reduced() {
            1.0
        } else {
            ui::progress(now, self.cover_changed_at, 250.0)
        };
        let prev_url = self.prev_cover_url.clone();
        if swap_t < 1.0 && !prev_url.is_empty() {
            if let Some(prev_tex) = self.covers.get(&ctx, &prev_url) {
                ui::paint_cover_tex(painter, cover, self.layout.cover_radius, &prev_tex);
            }
        }
        let tex = self.covers.get(&ctx, &track.cover);
        if let Some(tex) = tex {
            let tint = if swap_t < 1.0 {
                ui::white((swap_t.clamp(0.0, 1.0) * 255.0) as u8)
            } else {
                Color32::WHITE
            };
            ui::rounded_image(painter, cover, self.layout.cover_radius, tex.id(), tint, 6);
        } else {
            painter.rect_filled(
                cover,
                corner(self.layout.cover_radius),
                c(self.theme.elevated),
            );
            ui::icon_center(
                painter,
                cover,
                egui_phosphor::regular::MUSIC_NOTES,
                22.0,
                c(self.theme.text_3),
            );
        }
        if cover_resp.hovered() {
            painter.rect_filled(cover, corner(self.layout.cover_radius), ui::black(40));
            self.tip(ui, "Open fullscreen player", cover);
        }
        if cover_resp.clicked() {
            self.fullscreen_open = true;
        }

        // Title and byline.
        let text_x = cover.right() + 12.0;
        let like_rect = Rect::from_center_size(
            pos2(bar.left() + side_w - 26.0, bar.center().y),
            vec2(28.0, 28.0),
        );
        let more_rect = Rect::from_center_size(
            pos2(like_rect.left() - 26.0, bar.center().y),
            vec2(26.0, 26.0),
        );
        let text_right = more_rect.left() - 6.0;
        let title_swap = if self.reduced() {
            1.0
        } else {
            ui::progress(now, self.track_changed_at, 200.0)
        };
        let swap_dy = 4.0 * (1.0 - ui::ease_out_calm(title_swap));
        let title_rect = Rect::from_min_size(
            pos2(text_x, bar.top() + 15.0),
            vec2((text_right - text_x).max(10.0), 17.0),
        );
        let byline_rect = Rect::from_min_size(
            pos2(text_x, bar.top() + 35.0),
            vec2((text_right - text_x).max(10.0), 15.0),
        );
        let title_clip = painter.with_clip_rect(Rect::from_min_max(
            pos2(screen_left(text_x), bar.top()),
            pos2(text_right, bar.top() + 33.0),
        ));
        ui::text_left(
            &title_clip,
            title_rect.translate(vec2(0.0, swap_dy)),
            &track.name,
            fonts::body(15.0),
            ui::scale_alpha(c(self.theme.text), 0.12 + 0.88 * title_swap),
        );
        let loading_text = loading_label;
        let byline = loading_text.as_deref().map_or_else(
            || {
                track
                    .artists
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            str::to_string,
        );
        let byline_clip = painter.with_clip_rect(Rect::from_min_max(
            pos2(screen_left(text_x), bar.top() + 33.0),
            pos2(text_right, bar.bottom()),
        ));
        // Byline: optional explicit badge (13px), artist avatar (15px circle),
        // then artist names only (no album), 13px / line-height 15.
        let mut ax = text_x;
        if loading_text.is_none() && track.explicit {
            let badge = Rect::from_min_size(pos2(ax, byline_rect.top() + 0.0), vec2(13.0, 13.0));
            ui::explicit_badge(
                &byline_clip,
                badge.center(),
                13.0,
                c(self.theme.fill_strong),
                c(self.theme.text_2),
            );
            ax += 13.0 + 5.0;
        }
        let mut av_tex: Option<egui::TextureHandle> = None;
        if loading_text.is_none() && !track.is_local {
            if let Some(art) = track.artists.first() {
                if let Some(url) = &art.avatar {
                    av_tex = self.covers.get(&ctx, url);
                }
            }
        }
        if let Some(tex) = &av_tex {
            let av = Rect::from_min_size(pos2(ax, byline_rect.top() + 1.0), vec2(15.0, 15.0));
            ui::rounded_image(
                &byline_clip,
                av,
                7.5,
                tex.id(),
                ui::scale_alpha(Color32::WHITE, 0.05 + 0.95 * title_swap),
                4,
            );
            ax += 15.0 + 5.0;
        }
        let byline_text_x = ax;
        let byline_color = if loading_text.is_some() {
            c(self.theme.accent_text)
        } else {
            c(self.theme.text_3)
        };
        ui::text_left(
            &byline_clip,
            Rect::from_min_max(
                pos2(byline_text_x, byline_rect.top()),
                pos2(text_right, byline_rect.bottom()),
            )
            .translate(vec2(0.0, swap_dy)),
            &byline,
            fonts::body(13.0),
            ui::scale_alpha(byline_color, 0.12 + 0.88 * title_swap),
        );
        // Hovering title opens the track menu on right-click; left click opens fullscreen.
        let title_hit = Rect::from_min_max(
            pos2(text_x, bar.top() + 8.0),
            pos2(text_right, bar.top() + 32.0),
        );
        let title_resp = ui
            .interact(title_hit, egui::Id::new("player-info"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        // Artist byline is a separate clickable link; right-click opens the track menu.
        let artist_start_x = byline_text_x;
        let artist_w = ui::text_width(ui, &byline, fonts::body(13.0));
        let byline_hit = Rect::from_min_max(
            pos2(artist_start_x, bar.top() + 34.0),
            pos2(
                (artist_start_x + artist_w + 4.0).min(text_right),
                bar.top() + 52.0,
            ),
        );
        let byline_resp = ui
            .interact(
                byline_hit,
                egui::Id::new("player-artist-link"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if byline_resp.clicked() && loading_text.is_none() {
            if let Some(artist) = track.artists.first() {
                let id = artist.id.clone();
                self.navigate(Route::Artist(id));
            }
        }
        if byline_resp.secondary_clicked() {
            let pos = byline_resp
                .interact_pointer_pos()
                .unwrap_or(byline_hit.center());
            let items = self.track_menu(track, "player", None);
            self.open_context_menu(pos, items, now);
        }
        if byline_resp.hovered() && loading_text.is_none() {
            self.tip(ui, "Go to artist", byline_hit);
        }
        if title_resp.clicked() {
            self.fullscreen_open = true;
        }
        if title_resp.secondary_clicked() {
            let pos = title_resp
                .interact_pointer_pos()
                .unwrap_or(title_hit.center());
            let items = self.track_menu(track, "player", None);
            self.open_context_menu(pos, items, now);
        }
        // Scrolling long title on hover.
        if title_resp.hovered() {
            let avail = title_rect.width();
            let full_w = ui::text_width(ui, &track.name, fonts::body(15.0));
            if full_w > avail {
                let rect = Rect::from_min_max(
                    pos2(text_x, bar.top() + 10.0),
                    pos2(text_right, bar.top() + 34.0),
                );
                let clip = painter.with_clip_rect(rect);
                let extra = full_w - avail + 8.0;
                let cycle = ((now * 0.35) % 1.0) as f32;
                let x = if cycle > 0.6 {
                    -(cycle - 0.6) / 0.4 * extra
                } else {
                    0.0
                };
                let p2 = painter.with_clip_rect(rect);
                let _ = &clip;
                let job = ui::single_line_job(
                    &track.name,
                    fonts::body(15.0),
                    c(self.theme.text),
                    full_w + 10.0,
                );
                p2.galley(
                    pos2(text_x + x, title_rect.center().y - 9.0),
                    p2.layout_job(job),
                    c(self.theme.text),
                );
            }
        }

        // Like button.
        let liked = self.backend.is_liked(&track.uri);
        let like_resp = ui
            .interact(like_rect, egui::Id::new("player-like"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if like_resp.hovered() {
            painter.rect_filled(
                like_rect,
                corner(8.0),
                if self.theme_mode == ThemeMode::Dark {
                    ui::white(23)
                } else {
                    ui::black(13)
                },
            );
            self.tip(
                ui,
                if liked {
                    "Remove from Liked Songs"
                } else {
                    "Save to Liked Songs"
                },
                like_rect,
            );
        }
        let like_col = if liked {
            c(self.theme.accent_text)
        } else {
            c(self.theme.text_2)
        };
        if liked {
            ui::icon_fill(
                painter,
                like_rect,
                egui_phosphor::fill::HEART,
                17.0,
                like_col,
            );
        } else {
            ui::icon_center(
                painter,
                like_rect,
                egui_phosphor::regular::HEART,
                17.0,
                like_col,
            );
        }
        if like_resp.clicked() {
            self.apply_action(Action::ToggleLikeTrack(track.clone()));
        }

        // Three-dot track menu button.
        let more_resp = ui
            .interact(more_rect, egui::Id::new("player-more"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if more_resp.hovered() {
            painter.rect_filled(
                more_rect,
                corner(8.0),
                if self.theme_mode == ThemeMode::Dark {
                    ui::white(23)
                } else {
                    ui::black(13)
                },
            );
            self.tip(ui, "More options", more_rect);
        }
        ui::icon_center(
            painter,
            more_rect,
            egui_phosphor::regular::DOTS_THREE,
            17.0,
            if more_resp.hovered() {
                c(self.theme.text)
            } else {
                c(self.theme.text_3)
            },
        );
        if more_resp.clicked() {
            let items = self.track_menu(track, "player", None);
            self.open_context_menu(pos2(more_rect.left(), more_rect.bottom() + 4.0), items, now);
        }

        // Center transport + timeline.
        let center_left = bar.left() + side_w;
        let center_w = bar.width() - side_w * 2.0;
        let hidden_center = center_w < 140.0;
        let icon_col = c(self.theme.text_2);
        let hover_bg = if self.theme_mode == ThemeMode::Dark {
            ui::white(23)
        } else {
            ui::black(13)
        };
        if !hidden_center {
            let cx = center_left + center_w / 2.0;
            let transport_y = bar.top() + 25.0;
            let tl_y = bar.top() + 51.0;
            // Transport widths: 30 + 32 + 34 + 32 + 30 with 8px gaps = 190.
            let x0 = cx - 95.0;
            let shuffle_r = Rect::from_center_size(pos2(x0 + 15.0, transport_y), vec2(30.0, 30.0));
            let prev_r =
                Rect::from_center_size(pos2(x0 + 38.0 + 16.0, transport_y), vec2(32.0, 32.0));
            let play_r =
                Rect::from_center_size(pos2(x0 + 78.0 + 17.0, transport_y), vec2(34.0, 34.0));
            let next_r =
                Rect::from_center_size(pos2(x0 + 120.0 + 16.0, transport_y), vec2(32.0, 32.0));
            let repeat_r =
                Rect::from_center_size(pos2(x0 + 160.0 + 15.0, transport_y), vec2(30.0, 30.0));
            let scale_pressed = |r: Rect, pressed: bool| -> Rect {
                if pressed {
                    Rect::from_center_size(r.center(), r.size() * 0.96)
                } else {
                    r
                }
            };
            // Shuffle.
            let resp = ui
                .interact(shuffle_r, egui::Id::new("player-shuffle"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                painter.rect_filled(shuffle_r, corner(8.0), hover_bg);
                self.tip(ui, "Shuffle", shuffle_r);
            }
            ui::icon_center(
                painter,
                scale_pressed(shuffle_r, resp.is_pointer_button_down_on()),
                egui_phosphor::regular::SHUFFLE,
                17.0,
                if p.shuffle {
                    c(self.theme.accent_text)
                } else {
                    icon_col
                },
            );
            if p.shuffle {
                painter.circle_filled(
                    pos2(shuffle_r.center().x, shuffle_r.bottom() - 3.0),
                    1.75,
                    c(self.theme.accent_text),
                );
            }
            if resp.clicked() {
                let res = self.backend.set_shuffle(!p.shuffle);
                if let Err(e) = res {
                    self.push_toast("Could not change shuffle", e, None, None);
                }
            }
            // Previous.
            let resp = ui
                .interact(prev_r, egui::Id::new("player-prev"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                painter.rect_filled(prev_r, corner(8.0), hover_bg);
                self.tip(ui, "Previous", prev_r);
            }
            ui::icon_fill(
                painter,
                scale_pressed(prev_r, resp.is_pointer_button_down_on()),
                egui_phosphor::fill::SKIP_BACK,
                20.0,
                c(self.theme.text),
            );
            if resp.clicked() {
                let r = self.backend.back();
                let _ = self.act(r, "Could not go back");
            }
            // Play / pause with morph (scale + opacity on icon swap).
            let resp = ui
                .interact(play_r, egui::Id::new("player-play"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let hover_scale = if resp.hovered() { 1.05 } else { 1.0 };
            let press_s = if resp.is_pointer_button_down_on() {
                0.96
            } else {
                1.0
            };
            let play_size = 34.0 * hover_scale * press_s;
            let play_rect = Rect::from_center_size(play_r.center(), vec2(play_size, play_size));
            if resp.hovered() {
                self.tip(ui, if p.paused { "Play" } else { "Pause" }, play_r);
            }
            let morph_t = if self.reduced() {
                1.0
            } else {
                ui::progress(now, self.player_paused_at, 220.0)
            };
            let morph_e = ui::ease_out_calm(morph_t);
            let loading = p.loading || p.buffering;
            painter.circle_filled(play_rect.center(), play_size / 2.0, c(self.theme.accent));
            if loading {
                ui::spinner(
                    painter,
                    play_rect.center(),
                    play_size * 0.2,
                    1.8,
                    c(self.theme.btn_text),
                    (now * 0.9) as f32,
                );
            } else {
                let icon_size = 16.0 * (0.55 + 0.45 * morph_e);
                let icon_rect = if p.paused {
                    play_rect.translate(vec2(0.5, 0.0))
                } else {
                    play_rect
                };
                ui::icon_fill(
                    painter,
                    icon_rect,
                    if p.paused {
                        egui_phosphor::fill::PLAY
                    } else {
                        egui_phosphor::fill::PAUSE
                    },
                    icon_size,
                    ui::scale_alpha(c(self.theme.btn_text), 0.35 + 0.65 * morph_e),
                );
            }
            if resp.clicked() {
                let r = self.backend.toggle_play();
                let _ = self.act(r, "Could not change playback");
            }
            // Next.
            let resp = ui
                .interact(next_r, egui::Id::new("player-next"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                painter.rect_filled(next_r, corner(8.0), hover_bg);
                self.tip(ui, "Next", next_r);
            }
            ui::icon_fill(
                painter,
                scale_pressed(next_r, resp.is_pointer_button_down_on()),
                egui_phosphor::fill::SKIP_FORWARD,
                20.0,
                c(self.theme.text),
            );
            if resp.clicked() {
                let r = self.backend.next();
                let _ = self.act(r, "Could not skip track");
            }
            // Repeat.
            let resp = ui
                .interact(repeat_r, egui::Id::new("player-repeat"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                painter.rect_filled(repeat_r, corner(8.0), hover_bg);
                self.tip(
                    ui,
                    &format!("Repeat: {}", repeat_label(&p.repeat)),
                    repeat_r,
                );
            }
            let repeat_on = p.repeat != "off";
            let icon = if p.repeat == "track" {
                egui_phosphor::regular::REPEAT_ONCE
            } else {
                egui_phosphor::regular::REPEAT
            };
            ui::icon_center(
                painter,
                scale_pressed(repeat_r, resp.is_pointer_button_down_on()),
                icon,
                18.0,
                if repeat_on {
                    c(self.theme.accent_text)
                } else {
                    icon_col
                },
            );
            if repeat_on {
                painter.circle_filled(
                    pos2(repeat_r.center().x, repeat_r.bottom() - 3.0),
                    1.75,
                    c(self.theme.accent_text),
                );
            }
            if resp.clicked() {
                let mode = next_repeat(&p.repeat);
                let r = self.backend.set_repeat(mode);
                let _ = self.act(r, "Could not change repeat");
            }

            // Timeline: total max 460 including 36px time boxes each side.
            let tl_total = (center_w - 96.0).clamp(140.0, 460.0);
            let rail_w = (tl_total - 72.0).max(60.0);
            let rail_x = cx - rail_w / 2.0;
            let p_frac_now = if p.duration_ms > 0 {
                (self.player_timeline_ms / p.duration_ms as f64).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let progress = p_frac_now;
            let time_font = fonts::time_medium(11.0);
            ui::text_right(
                painter,
                Rect::from_min_size(pos2(rail_x - 36.0, tl_y - 7.0), vec2(28.0, 14.0)),
                &format_time(self.player_timeline_ms.round().max(0.0) as u64),
                time_font.clone(),
                c(self.theme.text_3),
            );
            ui::text_left(
                painter,
                Rect::from_min_size(pos2(rail_x + rail_w + 8.0, tl_y - 7.0), vec2(30.0, 14.0)),
                &format_time(p.duration_ms),
                time_font,
                c(self.theme.text_3),
            );
            let hit = Rect::from_min_size(pos2(rail_x, tl_y - 7.0), vec2(rail_w, 14.0));
            let resp = ui
                .interact(
                    hit,
                    egui::Id::new("player-timeline"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let active = resp.hovered() || resp.dragged();
            let thick_base = if self.theme_mode == ThemeMode::Dark {
                4.0
            } else {
                4.0
            };
            let rail = Rect::from_center_size(
                pos2(rail_x + rail_w / 2.0, tl_y),
                vec2(rail_w, if active { thick_base * 1.5 } else { thick_base }),
            );
            let rail_bg = if self.theme_mode == ThemeMode::Dark {
                if active {
                    ui::white(87)
                } else {
                    ui::white(46)
                }
            } else if active {
                ui::black(46)
            } else {
                ui::black(26)
            };
            painter.rect_filled(rail, corner(rail.height() / 2.0), rail_bg);
            let fill_col = if self.theme_mode == ThemeMode::Light {
                c(self.theme.accent_text)
            } else {
                c(self.theme.accent)
            };
            painter.rect_filled(
                Rect::from_min_size(rail.min, vec2(rail.width() * progress, rail.height())),
                corner(rail.height() / 2.0),
                fill_col,
            );
            let (resp_clicked_drag, resp_pos) = (
                resp.clicked() || resp.dragged(),
                resp.interact_pointer_pos(),
            );
            if (resp_clicked_drag) && p.duration_ms > 0 {
                if let Some(pos) = resp_pos {
                    let frac = ((pos.x - rail_x) / rail_w).clamp(0.0, 1.0);
                    let ms = (frac * p.duration_ms as f32) as u64;
                    self.player_scrub = true;
                    self.player_timeline_ms = ms as f64;
                    self.player_timeline_from = ms as f64;
                    self.player_timeline_target = ms as f64;
                    self.player_timeline_at = now;
                    if let Err(e) = self.backend.seek(ms) {
                        self.push_toast("Could not seek", e, None, None);
                    }
                }
            }
            if !resp.dragged() {
                self.player_scrub = false;
            }
        }

        // Right tools: Miniplayer 30, Queue 30, Now Playing panel 30,
        // Volume (mute 28 + rail 80), Fullscreen 30, right padding 12.
        let tools_w = 258.0_f32;
        let tools_x = bar.right() - 12.0 - tools_w;
        let tools_y = bar.center().y;
        let mini_rect = Rect::from_center_size(pos2(tools_x + 15.0, tools_y), vec2(30.0, 30.0));
        let mini_resp = ui
            .interact(
                mini_rect,
                egui::Id::new("player-miniplayer"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if mini_resp.hovered() || self.mini_open {
            painter.rect_filled(mini_rect, corner(8.0), hover_bg);
        }
        ui::icon_center(
            painter,
            mini_rect,
            egui_phosphor::regular::PICTURE_IN_PICTURE,
            18.0,
            if self.mini_open {
                c(self.theme.accent_text)
            } else if mini_resp.hovered() {
                c(self.theme.text)
            } else {
                icon_col
            },
        );
        if mini_resp.hovered() {
            self.tip(ui, "Miniplayer", mini_rect);
        }
        if mini_resp.clicked() {
            self.mini_open = !self.mini_open;
        }
        let queue_rect =
            Rect::from_center_size(pos2(tools_x + 34.0 + 15.0, tools_y), vec2(30.0, 30.0));
        let q_resp = ui
            .interact(queue_rect, egui::Id::new("player-queue"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if q_resp.hovered() || self.queue_open {
            painter.rect_filled(queue_rect, corner(8.0), hover_bg);
        }
        ui::icon_center(
            painter,
            queue_rect,
            egui_phosphor::regular::SIDEBAR_SIMPLE,
            18.0,
            if self.queue_open {
                c(self.theme.accent_text)
            } else if q_resp.hovered() {
                c(self.theme.text)
            } else {
                icon_col
            },
        );
        if q_resp.hovered() {
            self.tip(ui, "Queue", queue_rect);
        }
        if q_resp.clicked() {
            if !self.queue_open {
                self.side_open = false;
            }
            self.queue_open = !self.queue_open;
        }
        let side_rect = Rect::from_center_size(
            pos2(tools_x + 34.0 + 34.0 + 15.0, tools_y),
            vec2(30.0, 30.0),
        );
        let side_resp = ui
            .interact(side_rect, egui::Id::new("player-side"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if side_resp.hovered() || self.side_open {
            painter.rect_filled(side_rect, corner(8.0), hover_bg);
        }
        ui::icon_center(
            painter,
            side_rect,
            egui_phosphor::regular::WAVE_SINE,
            18.0,
            if self.side_open {
                c(self.theme.accent_text)
            } else if side_resp.hovered() {
                c(self.theme.text)
            } else {
                icon_col
            },
        );
        if side_resp.hovered() {
            self.tip(ui, "Now Playing panel", side_rect);
        }
        if side_resp.clicked() {
            if !self.side_open {
                self.queue_open = false;
            }
            self.side_open = !self.side_open;
        }

        // Volume.
        let mute_rect = Rect::from_center_size(
            pos2(tools_x + 34.0 + 34.0 + 34.0 + 14.0, tools_y),
            vec2(28.0, 30.0),
        );
        let vol_x = tools_x + 34.0 + 34.0 + 34.0 + 28.0 + 4.0;
        let vol_w = 80.0_f32;
        let vol_rail_rect =
            Rect::from_center_size(pos2(vol_x + vol_w / 2.0, tools_y), vec2(vol_w, 4.0));
        let muted = p.muted || p.volume <= 0.001;
        let vol_frac = if muted {
            0.0
        } else {
            p.volume.clamp(0.0, 1.0) as f32
        };
        let vol_resp = ui
            .interact(
                Rect::from_center_size(pos2(vol_x + vol_w / 2.0, tools_y), vec2(vol_w + 8.0, 20.0)),
                egui::Id::new("player-volume"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let thick = if vol_resp.hovered() || vol_resp.dragged() {
            6.0
        } else {
            4.0
        };
        let rail = Rect::from_center_size(vol_rail_rect.center(), vec2(vol_w, thick));
        let v_rail_bg = if self.theme_mode == ThemeMode::Dark {
            if vol_resp.hovered() || vol_resp.dragged() {
                ui::white(87)
            } else {
                ui::white(46)
            }
        } else if vol_resp.hovered() || vol_resp.dragged() {
            ui::black(46)
        } else {
            ui::black(26)
        };
        painter.rect_filled(rail, corner(thick / 2.0), v_rail_bg);
        let v_fill = if self.theme_mode == ThemeMode::Light {
            c(self.theme.accent_text)
        } else {
            c(self.theme.accent)
        };
        painter.rect_filled(
            Rect::from_min_size(rail.min, vec2(rail.width() * vol_frac, thick)),
            corner(thick / 2.0),
            v_fill,
        );
        if vol_resp.clicked() || vol_resp.dragged() {
            if let Some(pos) = vol_resp.interact_pointer_pos() {
                let frac = ((pos.x - rail.left()) / rail.width()).clamp(0.0, 1.0) as f64;
                if frac > 0.001 {
                    self.volume_last_nonzero = frac;
                }
                if p.muted && frac > 0.001 {
                    let _ = {
                        let r = self.backend.toggle_mute();
                        self.act(r, "Could not unmute")
                    };
                }
                if let Err(e) = self.backend.set_volume(frac) {
                    self.push_toast("Could not change volume", e, None, None);
                }
            }
        }
        if vol_resp.hovered() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.1 {
                let target = (p.volume + f64::from(wheel) * 0.04).clamp(0.0, 1.0);
                if let Err(e) = self.backend.set_volume(target) {
                    self.push_toast("Could not change volume", e, None, None);
                }
            }
            self.tip(
                ui,
                &format!("Volume {}%", (p.volume * 100.0).round() as i32),
                vol_rail_rect,
            );
        }
        let vol_icon = if muted {
            egui_phosphor::fill::SPEAKER_SLASH
        } else if p.volume < 0.34 {
            egui_phosphor::fill::SPEAKER_LOW
        } else {
            egui_phosphor::fill::SPEAKER_HIGH
        };
        let m_resp = ui
            .interact(mute_rect, egui::Id::new("player-mute"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if m_resp.hovered() {
            painter.rect_filled(mute_rect, corner(8.0), hover_bg);
            self.tip(ui, if p.muted { "Unmute" } else { "Mute" }, mute_rect);
        }
        ui::icon_fill(
            painter,
            mute_rect,
            vol_icon,
            18.0,
            if m_resp.hovered() {
                c(self.theme.text)
            } else {
                icon_col
            },
        );
        if m_resp.clicked() {
            let r = self.backend.toggle_mute();
            let _ = self.act(r, "Could not change mute");
        }

        let fs_rect = Rect::from_center_size(
            pos2(tools_x + 34.0 + 34.0 + 150.0 + 15.0, tools_y),
            vec2(30.0, 30.0),
        );
        let fs_resp = ui
            .interact(fs_rect, egui::Id::new("player-fullscreen"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if fs_resp.hovered() {
            painter.rect_filled(fs_rect, corner(8.0), hover_bg);
        }
        ui::icon_center(
            painter,
            fs_rect,
            egui_phosphor::regular::CORNERS_OUT,
            18.0,
            if fs_resp.hovered() {
                c(self.theme.text)
            } else {
                icon_col
            },
        );
        if fs_resp.hovered() {
            self.tip(ui, "Open player", fs_rect);
        }
        if fs_resp.clicked() {
            self.fullscreen_open = true;
        }
    }

    fn paint_toasts_and_tips(&mut self, ui: &mut egui::Ui, screen: Rect, now: f64) {
        let _ctx = ui.ctx().clone();
        let painter = ui.painter().clone();

        // Toast deck at top center, 44px from top.
        // Enter rise, stack scale, exit fade, and vertical drag to dismiss.
        let exiting = &mut self.toast_exiting;
        for (id, started) in exiting.iter_mut() {
            let _ = (id, started);
        }
        let finished_exit: Vec<u64> = self
            .toast_exiting
            .iter()
            .filter(|(_, started)| self.reduced() || ui::progress(now, **started, 180.0) >= 1.0)
            .map(|(id, _)| *id)
            .collect();
        for id in finished_exit {
            self.toast_exiting.remove(&id);
            self.toasts.retain(|t| t.id != id);
        }
        let rate_hold = self.backend.rate_limit_hold();
        self.toasts.retain(|t| {
            self.toast_exiting.contains_key(&t.id)
                || (t.rate_limit && rate_hold)
                || now - t.created < t.lifetime()
        });
        if !self.toasts.is_empty() {
            let normal_w = 440.0_f32.min(screen.width() - 32.0);
            let error_w = 620.0_f32.min(screen.width() - 32.0);
            let cx = screen.center().x;
            let top = screen.top() + 44.0;
            let mut dismiss: Option<u64> = None;
            let mut run_action: Option<(u64, Action)> = None;
            let drag_state = self.toast_drag;
            let mut next_drag = drag_state;
            let n = self.toasts.len();
            for depth in (0..n.min(3)).rev() {
                let t = &self.toasts[n - 1 - depth];
                let (stack_scale, stack_dy, stack_alpha) = toast_stack_style(depth);
                let is_error = t.kind == "error";
                let width = if is_error { error_w } else { normal_w };
                let has_desc = !t.desc.is_empty();
                let action_reserve = t.action_label.map_or(0.0, |label| {
                    ui::text_width(ui, label, fonts::semibold(12.5)) + 28.0
                });
                let text_w = (width - 60.0 - action_reserve).max(140.0);
                let desc_h = if is_error && has_desc {
                    ui::wrapped_height(&painter, &t.desc, fonts::body(12.5), text_w, 10).max(15.0)
                } else {
                    15.0
                };
                let card_h = if is_error && has_desc {
                    (12.0 + 15.6 + 4.0 + desc_h + 12.0).max(38.0)
                } else if has_desc {
                    41.6
                } else {
                    38.0
                };
                let w = width * stack_scale;
                let h = card_h * stack_scale;
                let enter = if self.reduced() {
                    1.0
                } else {
                    ui::progress(now, t.created, 420.0)
                };
                let enter_e = ui::ease_out_calm(enter);
                let enter_scale =
                    0.92 + 0.08 * (enter_e + 0.08 * (enter * std::f32::consts::PI).sin());
                let enter_alpha = (enter_e * 1.6).clamp(0.0, 1.0);
                let exit_t = self.toast_exiting.get(&t.id).map_or(0.0, |started| {
                    if self.reduced() {
                        1.0
                    } else {
                        ui::progress(now, *started, 180.0)
                    }
                });
                let drag_dy = if depth == 0 {
                    drag_state
                        .filter(|(id, _, _)| *id == t.id)
                        .map_or(0.0, |(_, offset, _)| offset)
                } else {
                    0.0
                };
                let scale = enter_scale * (1.0 - 0.08 * exit_t);
                let rect = Rect::from_center_size(
                    pos2(
                        cx,
                        top + stack_dy + h / 2.0 + 10.0 * (1.0 - enter_e) + drag_dy - 48.0 * exit_t,
                    ),
                    vec2(w * scale, h * scale),
                );
                let alpha = (stack_alpha * enter_alpha * (1.0 - exit_t)).clamp(0.0, 1.0);
                let col = c(self.theme.elevated);
                if depth == 0 && exit_t <= 0.0 {
                    painter.rect_filled(rect, corner(12.0), ui::scale_alpha(col, alpha));
                    // Drag: elastic upward, strongly damped downward.
                    let drag_resp = ui.interact(
                        rect,
                        egui::Id::new(("toast-drag", t.id)),
                        Sense::click_and_drag(),
                    );
                    if drag_resp.dragged() {
                        let dy = drag_resp.drag_delta().y;
                        let resistance = if dy < 0.0 { 0.85 } else { 0.08 };
                        let offset = drag_dy + dy * resistance;
                        let vel = dy * resistance / self.dt.max(0.001);
                        next_drag = Some((t.id, offset, vel));
                    } else if drag_resp.drag_stopped() {
                        let vel = drag_state
                            .filter(|(id, _, _)| *id == t.id)
                            .map_or(0.0, |(_, _, v)| v);
                        let offset = drag_dy;
                        if offset < -12.0 || vel < -120.0 {
                            dismiss = Some(t.id);
                        }
                        // Settle back with a fast spring-like approach.
                        if drag_dy.abs() > 0.5 {
                            next_drag = Some((t.id, drag_dy * 0.5, 0.0));
                        } else {
                            next_drag = None;
                        }
                    } else if drag_state.is_some_and(|(id, _, _)| id == t.id) && drag_dy.abs() > 0.5
                    {
                        next_drag = Some((t.id, ui::approach(drag_dy, 0.0, 22.0, self.dt), 0.0));
                    }
                    // Content geometry uses unscaled dimensions from the center.
                    let full = Rect::from_center_size(
                        rect.center(),
                        vec2(
                            width * (1.0 - 0.08 * exit_t),
                            card_h * (1.0 - 0.08 * exit_t),
                        ),
                    );
                    let close_rect = Rect::from_center_size(
                        pos2(full.right() - 12.0 - 14.0, full.center().y),
                        vec2(28.0, 28.0),
                    );
                    let mut right_x = close_rect.left() - 8.0;
                    if let Some(label) = t.action_label {
                        let lw = ui::text_width(ui, label, fonts::semibold(12.5)) + 20.0;
                        let act_rect = Rect::from_center_size(
                            pos2(right_x - lw / 2.0, full.center().y),
                            vec2(lw, 28.0),
                        );
                        let resp = ui
                            .interact(
                                act_rect,
                                egui::Id::new(("toast-action", t.id)),
                                Sense::click(),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        painter.rect_filled(act_rect, corner(8.0), c(self.theme.border));
                        ui::text_center(
                            &painter,
                            act_rect,
                            label,
                            fonts::semibold(12.5),
                            c(self.theme.text),
                        );
                        if resp.clicked() {
                            run_action = Some((t.id, t.action.clone().unwrap_or(Action::None)));
                        }
                        right_x = act_rect.left() - 8.0;
                    }
                    let close_resp = ui
                        .interact(
                            close_rect,
                            egui::Id::new(("toast-close", t.id)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if close_resp.hovered() {
                        painter.rect_filled(close_rect, corner(8.0), c(self.theme.hover));
                    }
                    ui::icon_center(
                        &painter,
                        close_rect,
                        egui_phosphor::regular::X,
                        14.0,
                        if close_resp.hovered() {
                            c(self.theme.text)
                        } else {
                            c(self.theme.text_3)
                        },
                    );
                    if close_resp.clicked() {
                        dismiss = Some(t.id);
                    }
                    let text_rect = Rect::from_min_max(
                        pos2(full.left() + 12.0, full.top()),
                        pos2(right_x, full.bottom()),
                    );
                    if is_error && has_desc {
                        let text_top = full.top() + 12.0;
                        ui::text_left(
                            &painter,
                            Rect::from_min_size(
                                pos2(text_rect.left(), text_top),
                                vec2(text_rect.width().max(10.0), 15.6),
                            ),
                            &t.title,
                            fonts::medium(13.0),
                            c(self.theme.text),
                        );
                        let desc_top = text_top + 15.6 + 4.0;
                        let job = ui::wrap_job(
                            &t.desc,
                            fonts::body(12.5),
                            c(self.theme.text_2),
                            text_rect.width().max(10.0),
                            10,
                        );
                        let galley = painter.layout_job(job);
                        painter.galley(
                            pos2(text_rect.left(), desc_top),
                            galley,
                            c(self.theme.text_2),
                        );
                    } else if has_desc {
                        let text_top = (card_h - (15.6 + 1.0 + 15.0)) / 2.0 + full.top();
                        ui::text_left(
                            &painter,
                            Rect::from_min_size(
                                pos2(text_rect.left(), text_top),
                                vec2(text_rect.width().max(10.0), 15.6),
                            ),
                            &t.title,
                            fonts::medium(13.0),
                            c(self.theme.text),
                        );
                        ui::text_left(
                            &painter,
                            Rect::from_min_size(
                                pos2(text_rect.left(), text_top + 15.6 + 1.0),
                                vec2(text_rect.width().max(10.0), 15.0),
                            ),
                            &t.desc,
                            fonts::body(12.5),
                            c(self.theme.text_3),
                        );
                    } else {
                        let text_top = (card_h - 15.6) / 2.0 + full.top();
                        ui::text_left(
                            &painter,
                            Rect::from_min_size(
                                pos2(text_rect.left(), text_top),
                                vec2(text_rect.width().max(10.0), 15.6),
                            ),
                            &t.title,
                            fonts::medium(13.0),
                            c(self.theme.text),
                        );
                    }
                } else {
                    painter.rect_filled(rect, corner(12.0), ui::scale_alpha(col, alpha));
                }
            }
            self.toast_drag = next_drag;
            if let Some(id) = dismiss {
                if self.reduced() {
                    self.toasts.retain(|t| t.id != id);
                } else {
                    self.toast_exiting.entry(id).or_insert(now);
                }
            }
            if let Some((id, action)) = run_action {
                self.toasts.retain(|t| t.id != id);
                self.apply_action(action);
            }
        }

        // Tooltip: 30px pill, 4px radius, 13px medium label, 8px diamond arrow.
        // Pointer mode anchors near the cursor; focus mode centers the arrow
        // and places the bubble above (or below) the focused element.
        let forced = self.forced_tip.clone();
        let hover = if let Some((text, rect)) = forced {
            Some((text, rect, self.start_time + 0.1, false, true))
        } else if self.hover.text.is_empty() {
            None
        } else {
            Some((
                self.hover.text.clone(),
                self.hover.rect,
                self.hover.since,
                self.hover.focus,
                false,
            ))
        };
        let Some((text, anchor_rect, since, focus_mode, forced)) = hover else {
            return;
        };
        let waited = now - since;
        if waited < 0.2 {
            return;
        }
        let enter = if self.reduced() {
            1.0
        } else {
            ui::progress(now, since + 0.2, 140.0)
        };
        let enter_e = ui::ease_out_calm(enter);
        let job = ui::single_line_job(&text, fonts::medium(13.0), c(self.theme.text), 320.0);
        let galley = painter.layout_job(job);
        let tip_w = galley.size().x + 24.0;
        let tip_h = 30.0;
        let pointer = if forced {
            anchor_rect.center()
        } else {
            ui.ctx().pointer_hover_pos().unwrap_or(anchor_rect.center())
        };
        let mut side_x_right = false;
        let mut side_y_below = false;
        let (mut x, mut y) = if focus_mode {
            let x = (anchor_rect.center().x - tip_w / 2.0).clamp(
                screen.left() + 4.0,
                (screen.right() - tip_w - 4.0).max(screen.left() + 4.0),
            );
            let below = anchor_rect.top() - screen.top() < tip_h + 12.0;
            side_y_below = below;
            let y = if below {
                anchor_rect.bottom() + 8.0
            } else {
                anchor_rect.top() - tip_h - 8.0
            };
            (x, y)
        } else {
            let mut x = pointer.x + 14.0 - tip_w;
            if x < screen.left() + 8.0 {
                side_x_right = true;
                x = pointer.x - 14.0;
            }
            let mut y = pointer.y - 12.0 - tip_h;
            if y < screen.top() + 8.0 {
                side_y_below = true;
                y = pointer.y + 24.0;
            }
            (x, y)
        };
        x = x.clamp(
            screen.left() + 8.0,
            (screen.right() - tip_w - 8.0).max(screen.left() + 8.0),
        );
        y = y.clamp(
            screen.top() + 8.0,
            (screen.bottom() - tip_h - 8.0).max(screen.top() + 8.0),
        );
        let rect = Rect::from_center_size(
            pos2(x + tip_w / 2.0, y + tip_h / 2.0),
            vec2(
                tip_w * (0.96 + 0.04 * enter_e),
                tip_h * (0.96 + 0.04 * enter_e),
            ),
        );
        let mut tp = painter.clone();
        tp.set_opacity(enter_e);
        tp.rect_filled(rect, corner(4.0), c(self.theme.elevated));
        ui::outline_rect(&tp, rect, 4.0, c(self.theme.panel));
        // 8x8 square rotated 45deg (diamond) arrow.
        let below_target = if focus_mode {
            side_y_below
        } else {
            side_y_below
        };
        let ax = if focus_mode {
            rect.center().x
        } else if side_x_right {
            rect.left() + 14.0
        } else {
            rect.right() - 14.0
        };
        let ay = if below_target {
            rect.top() + 1.0
        } else {
            rect.bottom() - 1.0
        };
        let d = 5.6_f32;
        let diamond = vec![
            pos2(ax, ay - d),
            pos2(ax + d, ay),
            pos2(ax, ay + d),
            pos2(ax - d, ay),
        ];
        tp.add(egui::Shape::convex_polygon(
            diamond,
            c(self.theme.elevated),
            Stroke::new(1.0, c(self.theme.panel)),
        ));
        tp.galley(
            pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0),
            galley,
            c(self.theme.text),
        );
    }

    /// Backdrop blur: capture the shell once, blur it on the CPU, cache as a
    /// texture. While the capture is pending (or fails) the modal waits one
    /// frame and then paints with a short fallback timeout.
    fn prepare_blur(&mut self, ctx: &egui::Context, screen: Rect, now: f64) {
        let key = if let Some(d) = &self.dialog {
            Some(format!(
                "dialog:{:?}:{:.2}:{}:{}x{}",
                std::mem::discriminant(&d.kind),
                d.opened,
                self.theme_mode == ThemeMode::Light,
                screen.width().round() as i32,
                screen.height().round() as i32
            ))
        } else if self.settings_open {
            Some(format!(
                "settings:{:.2}:{}:{}x{}",
                self.settings_opened,
                self.theme_mode == ThemeMode::Light,
                screen.width().round() as i32,
                screen.height().round() as i32
            ))
        } else if self.profile_open {
            Some(format!(
                "profile:{:.2}:{}:{}x{}",
                self.profile_opened,
                self.theme_mode == ThemeMode::Light,
                screen.width().round() as i32,
                screen.height().round() as i32
            ))
        } else if self.search_open {
            Some(search_backdrop_key(
                self.search_opened_at,
                self.theme_mode == ThemeMode::Light,
                screen,
            ))
        } else {
            None
        };
        self.blur_waiting = false;
        let Some(key) = key else {
            return;
        };
        if self.blur_key != key {
            if let Ok(mut slot) = self.blur_shot.lock() {
                *slot = None;
            }
            let slot = Arc::clone(&self.blur_shot);
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |img: Arc<ColorImage>| {
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some((*img).clone());
                }
                ctx2.request_repaint();
            });
            self.blur_key = key.clone();
            self.blur_requested = Some((key, now));
            self.blur_waiting = true;
            return;
        }
        let captured = self.blur_shot.lock().ok().and_then(|mut g| g.take());
        if let Some(img) = captured {
            let radius = ((2.5 * ctx.pixels_per_point()).round() as usize).clamp(2, 8);
            let blurred = blur_image(&img, radius);
            self.blur_tex = Some(ctx.load_texture(
                "modal-backdrop-blur",
                blurred,
                egui::TextureOptions::LINEAR,
            ));
            self.blur_requested = None;
            return;
        }
        if let Some((_, at)) = self.blur_requested {
            if now - at < 0.12 {
                self.blur_waiting = true;
            } else {
                self.blur_requested = None;
            }
        }
    }

    /// Paint the cached blurred backdrop copy over the whole window.
    pub fn paint_blur_layer(&self, painter: &egui::Painter, screen: Rect, opacity: f32) {
        if let Some(tex) = &self.blur_tex {
            let mut mesh = egui::Mesh::with_texture(tex.id());
            mesh.add_rect_with_uv(
                screen,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                ui::white((opacity.clamp(0.0, 1.0) * 255.0) as u8),
            );
            painter.add(egui::Shape::mesh(mesh));
        }
    }

    fn has_modal(&self) -> bool {
        self.dialog.is_some() || self.settings_open || self.profile_open
    }

    fn paint_search_overlay_if_open(
        &mut self,
        ui: &mut egui::Ui,
        snap: &Snapshot,
        shell: Rect,
        now: f64,
    ) {
        if self.search_t <= 0.01 && !self.search_open {
            return;
        }
        let screen = ui.max_rect();
        // Blurred shell copy behind a translucent dim. The shell keeps full
        // opacity while search is open, so content stays visible behind it.
        // The rail stays sharp, like the reference search overlay.
        let dim = ui.painter().clone();
        let blur_alpha = ui::ease_out_calm(self.search_t);
        let blur_clip = Rect::from_min_max(
            pos2(shell.left() + self.layout.rail_width - 4.0, screen.top()),
            screen.max,
        );
        let blur_painter = dim.with_clip_rect(blur_clip);
        self.paint_blur_layer(&blur_painter, screen, blur_alpha);
        dim.rect_filled(
            screen,
            corner(12.0),
            ui::scale_alpha(ui::black(51), self.search_t),
        );
        // Click outside closes (except the rail search button area).
        let back = ui.interact(
            Rect::from_min_max(shell.min + vec2(self.layout.rail_width, 0.0), shell.max),
            egui::Id::new("search-outside"),
            Sense::click(),
        );
        let rail_search = Rect::from_center_size(
            pos2(
                shell.left() + 28.0,
                shell.top() + 11.0 + 28.0 + 9.0 + 8.0 + 2.0 * 44.0 + 18.0,
            ),
            vec2(44.0, 36.0),
        );
        let rail_btn = ui.interact(
            rail_search,
            egui::Id::new("search-rail-toggle"),
            Sense::click(),
        );
        if back.clicked() || rail_btn.clicked() {
            self.close_search(now);
            return;
        }
        self.paint_search(ui, snap, shell, now);
    }

    fn paint_modals(&mut self, ui: &mut egui::Ui, snap: &Snapshot, screen: Rect, now: f64) {
        if self.settings_t > 0.01 || self.settings_open {
            self.paint_settings(ui, snap, screen, now);
        }
        if self.profile_t > 0.01 || self.profile_open {
            self.paint_profile(ui, snap, screen, now);
        }
        if self.dialog_t > 0.01 || self.dialog.is_some() {
            self.paint_dialog(ui, snap, screen, now);
        }
    }

    fn paint_context_menu_if_open(&mut self, ui: &mut egui::Ui, screen: Rect, now: f64) {
        let Some(menu) = self.context_menu.clone() else {
            return;
        };
        let painter = ui.painter().clone();
        // Backdrop that closes the menu.
        let back = ui.interact(
            Rect::from_min_max(screen.min, screen.max),
            egui::Id::new("ctx-backdrop"),
            Sense::click(),
        );
        if back.clicked() || back.secondary_clicked() {
            self.context_menu = None;
            return;
        }
        let max_label = menu
            .items
            .iter()
            .map(|i| ui::text_width(ui, &i.label, fonts::body(13.0)))
            .fold(0.0_f32, f32::max);
        let w = (max_label + 50.0)
            .max(160.0)
            .min((screen.width() - 16.0).max(160.0));
        let row_h = 30.0;
        let pad = 4.0;
        let mut h = pad * 2.0;
        for item in &menu.items {
            if item.separator_before {
                h += 9.0;
            }
            h += row_h + 1.0;
        }
        let mut x = menu.pos.x;
        let mut y = menu.pos.y + 2.0;
        if x + w > screen.right() - 8.0 {
            x = (screen.right() - w - 8.0).max(screen.left() + 8.0);
        }
        if y + h > screen.bottom() - 8.0 {
            y = (menu.pos.y - h - 2.0).max(screen.top() + 8.0);
        }
        let enter = if self.reduced() {
            1.0
        } else {
            let t = ui::progress(now, menu.opened, 100.0);
            ui::ease_out_calm(t)
        };
        let scale = 0.96 + 0.04 * enter;
        let menu_w = w * scale;
        let menu_h = h * scale;
        let rect = Rect::from_min_size(pos2(x, y + 3.0 * (1.0 - enter)), vec2(menu_w, menu_h));
        let surface = c(self.theme.panel);
        let mut menu_painter = painter.clone();
        menu_painter.set_opacity(enter.max(0.05));
        let painter = menu_painter;
        painter.rect_filled(rect, corner(11.0), surface);
        let mut ry = rect.top() + pad;
        let mut chosen: Option<Action> = None;
        for item in &menu.items {
            if item.separator_before {
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(rect.left() + 8.0, ry + 4.0),
                        vec2(rect.width() - 16.0, 1.0),
                    ),
                    egui::CornerRadius::ZERO,
                    c(self.theme.border),
                );
                ry += 9.0;
            }
            let row = Rect::from_min_size(
                pos2(rect.left() + pad, ry),
                vec2(rect.width() - pad * 2.0, row_h),
            );
            let resp = ui.interact(
                row,
                egui::Id::new(("ctx-item", &item.id, &item.label)),
                Sense::click(),
            );
            if resp.hovered() && !item.disabled {
                painter.rect_filled(
                    row,
                    corner(8.0),
                    if item.danger {
                        Color32::from_rgba_unmultiplied(239, 68, 68, 26)
                    } else {
                        c(self.theme.fill)
                    },
                );
            }
            let text_col = if item.danger {
                Color32::from_rgb(0xf8, 0x71, 0x71)
            } else {
                c(self.theme.text)
            };
            let col = if item.disabled {
                ui::scale_alpha(text_col, 0.4)
            } else {
                text_col
            };
            let icon_col = if item.danger {
                col
            } else {
                c(self.theme.text_2)
            };
            ui::icon_center(
                &painter,
                Rect::from_min_size(pos2(row.left() + 9.0, row.top()), vec2(16.0, row_h)),
                item.icon,
                16.0,
                icon_col,
            );
            ui::text_left(
                &painter,
                Rect::from_min_max(
                    pos2(row.left() + 33.0, row.top()),
                    pos2(row.right() - 4.0, row.bottom()),
                ),
                &item.label,
                fonts::body(13.0),
                col,
            );
            if resp.clicked() && !item.disabled {
                chosen = Some(item.action.clone());
            }
            ry += row_h + 1.0;
        }
        if let Some(action) = chosen {
            self.context_menu = None;
            self.apply_action(action);
        }
    }
}

fn merge_show_details(
    old: Option<&Result<ShowDetails, String>>,
    fresh: ShowDetails,
) -> ShowDetails {
    if let Some(Ok(prev)) = old {
        if prev.show.id == fresh.show.id && prev.episodes.len() > fresh.episodes.len() {
            let mut merged = fresh;
            merged.episodes = prev.episodes.clone();
            merged.offset = prev.offset;
            merged.limit = prev.limit;
            merged.total_episodes = prev.total_episodes;
            merged.next_offset = prev.next_offset;
            return merged;
        }
    }
    fresh
}

fn merge_audiobook_details(
    old: Option<&Result<AudiobookDetails, String>>,
    fresh: AudiobookDetails,
) -> AudiobookDetails {
    if let Some(Ok(prev)) = old {
        if prev.audiobook.id == fresh.audiobook.id && prev.chapters.len() > fresh.chapters.len() {
            let mut merged = fresh;
            merged.chapters = prev.chapters.clone();
            merged.offset = prev.offset;
            merged.limit = prev.limit;
            merged.total_chapters = prev.total_chapters;
            merged.next_offset = prev.next_offset;
            return merged;
        }
    }
    fresh
}

fn screen_left(x: f32) -> f32 {
    x
}

fn first_pressed_key(ctx: &egui::Context) -> Option<Key> {
    const KEYS: [Key; 44] = [
        Key::A,
        Key::B,
        Key::C,
        Key::D,
        Key::E,
        Key::F,
        Key::G,
        Key::H,
        Key::I,
        Key::J,
        Key::K,
        Key::L,
        Key::M,
        Key::N,
        Key::O,
        Key::P,
        Key::Q,
        Key::R,
        Key::S,
        Key::T,
        Key::U,
        Key::V,
        Key::W,
        Key::X,
        Key::Y,
        Key::Z,
        Key::Num0,
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
        Key::Space,
        Key::ArrowLeft,
        Key::ArrowRight,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::Enter,
        Key::Escape,
        Key::Tab,
    ];
    ctx.input(|i| KEYS.iter().copied().find(|k| i.key_pressed(*k)))
}

/// Keep the last good playlist list when a load fails.
pub(crate) fn apply_rail_playlists(
    library: &mut LibraryData,
    result: BackendResult<Vec<Playlist>>,
) {
    if let Ok(playlists) = result {
        library.playlists = playlists;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RailEntry {
    pub key: String,
    pub cover: String,
    pub pinned: bool,
    pub kind: Option<&'static str>,
}

/// Entries shown in the rail sidebar list: liked, local files, and playlists
/// ordered pinned-first. Playlists are kept even while the Library page has an
/// error, so a failing tab never empties the rail.
pub(crate) fn rail_entries(library: &LibraryData, settings: &Settings) -> Vec<RailEntry> {
    let mut items = Vec::new();
    items.push(RailEntry {
        key: "liked".into(),
        cover: "liked".into(),
        pinned: false,
        kind: Some("liked"),
    });
    if !settings.hidden.contains(&"local".to_string()) {
        items.push(RailEntry {
            key: "local".into(),
            cover: "local".into(),
            pinned: false,
            kind: Some("local"),
        });
    }
    let mut playlists: Vec<&Playlist> = library
        .playlists
        .iter()
        .filter(|p| {
            !settings.hidden.contains(&p.id)
                && !settings.hidden.contains(&format!("playlist:{}", p.id))
        })
        .collect();
    playlists.sort_by_key(|p| !settings.pinned.contains(&p.id));
    if settings.sidebar_pinned_only {
        playlists.retain(|p| settings.pinned.contains(&p.id));
    }
    for p in playlists {
        items.push(RailEntry {
            key: p.id.clone(),
            cover: p.cover.clone(),
            pinned: settings.pinned.contains(&p.id),
            kind: None,
        });
    }
    items
}

fn key_label(snap: &Snapshot, key: &str, cover: &str) -> String {
    if cover == "liked" {
        return "Liked Songs".into();
    }
    if cover == "local" {
        return "Local Files".into();
    }
    snap.library
        .playlists
        .iter()
        .find(|p| p.id == key)
        .map_or_else(|| key.to_string(), |p| p.name.clone())
}

fn combo_matches_shortcut(
    settings: &Settings,
    ctx: &egui::Context,
    mods: egui::Modifiers,
    mod_key: bool,
    combo_key: &str,
) -> bool {
    let combo = settings
        .shortcuts
        .get(combo_key)
        .cloned()
        .unwrap_or_default();
    if let Some(key) = combo.strip_prefix("Mod+") {
        mod_key && key_match(ctx, key)
    } else if let Some(key) = combo.strip_prefix("Alt+") {
        mods.alt && key_match(ctx, key)
    } else if combo == "Space" {
        ctx.input(|i| i.key_pressed(Key::Space))
    } else {
        !mod_key && key_match(ctx, &combo)
    }
}

fn key_match(ctx: &egui::Context, key: &str) -> bool {
    let mapped = match key {
        "Space" => Key::Space,
        "ArrowRight" => Key::ArrowRight,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        other => {
            if other.len() == 1 {
                let ch = other.chars().next().unwrap_or('A');
                match ch.to_ascii_uppercase() {
                    'A' => Key::A,
                    'B' => Key::B,
                    'C' => Key::C,
                    'D' => Key::D,
                    'E' => Key::E,
                    'F' => Key::F,
                    'G' => Key::G,
                    'H' => Key::H,
                    'I' => Key::I,
                    'J' => Key::J,
                    'K' => Key::K,
                    'L' => Key::L,
                    'M' => Key::M,
                    'N' => Key::N,
                    'O' => Key::O,
                    'P' => Key::P,
                    'Q' => Key::Q,
                    'R' => Key::R,
                    'S' => Key::S,
                    'T' => Key::T,
                    'U' => Key::U,
                    'V' => Key::V,
                    'W' => Key::W,
                    'X' => Key::X,
                    'Y' => Key::Y,
                    'Z' => Key::Z,
                    '0' => Key::Num0,
                    '1' => Key::Num1,
                    '2' => Key::Num2,
                    '3' => Key::Num3,
                    '4' => Key::Num4,
                    '5' => Key::Num5,
                    '6' => Key::Num6,
                    '7' => Key::Num7,
                    '8' => Key::Num8,
                    '9' => Key::Num9,
                    _ => return false,
                }
            } else {
                return false;
            }
        }
    };
    ctx.input(|i| i.key_pressed(mapped))
}

fn format_combo(mods: egui::Modifiers, key: Key) -> String {
    let mut out = String::new();
    if mods.command || mods.ctrl || mods.mac_cmd {
        out.push_str("Mod+");
    }
    if mods.alt {
        out.push_str("Alt+");
    }
    if mods.shift {
        out.push_str("Shift+");
    }
    let name = match key {
        Key::Space => "Space",
        Key::ArrowRight => "ArrowRight",
        Key::ArrowLeft => "ArrowLeft",
        Key::ArrowUp => "ArrowUp",
        Key::ArrowDown => "ArrowDown",
        Key::Enter => "Enter",
        Key::Escape => "Escape",
        Key::A => "A",
        Key::B => "B",
        Key::C => "C",
        Key::D => "D",
        Key::E => "E",
        Key::F => "F",
        Key::G => "G",
        Key::H => "H",
        Key::I => "I",
        Key::J => "J",
        Key::K => "K",
        Key::L => "L",
        Key::M => "M",
        Key::N => "N",
        Key::O => "O",
        Key::P => "P",
        Key::Q => "Q",
        Key::R => "R",
        Key::S => "S",
        Key::T => "T",
        Key::U => "U",
        Key::V => "V",
        Key::W => "W",
        Key::X => "X",
        Key::Y => "Y",
        Key::Z => "Z",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        _ => "?",
    };
    out.push_str(name);
    out
}

pub(crate) fn spotify_link(uri: &str) -> String {
    let parts: Vec<&str> = uri.split(':').collect();
    if parts.len() >= 3 && parts[0] == "spotify" {
        format!("https://open.spotify.com/{}/{}", parts[1], parts[2])
    } else {
        uri.to_string()
    }
}

impl eframe::App for SplineApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(text) = self.pending_clipboard.take() {
            ctx.copy_text(text);
        }
        let now = ctx.input(|i| i.time);
        if self.frame_log {
            let instant = std::time::Instant::now();
            if let Some(last) = self.frame_last {
                let ms = instant.duration_since(last).as_secs_f64() * 1000.0;
                self.frame_count += 1;
                self.frame_total_ms += ms;
                if ms > self.frame_max_ms {
                    self.frame_max_ms = ms;
                }
                if self.frame_count <= 3 {
                    if ms > self.frame_warmup_max_ms {
                        self.frame_warmup_max_ms = ms;
                    }
                } else {
                    self.frame_settled_count += 1;
                    self.frame_settled_total_ms += ms;
                    if ms > self.frame_settled_max_ms {
                        self.frame_settled_max_ms = ms;
                    }
                    if ms > 100.0 {
                        self.frame_settled_over_100 += 1;
                    }
                }
            }
            self.frame_last = Some(instant);
        }
        self.native.ensure_media_for_frame(frame);
        let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.1);
        self.dt = dt;
        self.now = now;
        if self.settings.theme_follow_system {
            if let Some(sys) = ctx.system_theme() {
                let mode = if sys == egui::Theme::Dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                };
                if self.theme_mode != mode {
                    self.set_theme(mode);
                }
            }
        }
        let elapsed_ms = (dt * 1000.0).round() as u64;
        let _ = self.backend.tick(elapsed_ms);

        // Signed-out gate replaces the whole shell.
        let gate = self.sync_auth(now);
        let screen = ui.max_rect();
        if gate {
            let mut gate_child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(screen)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            self.paint_auth_gate(&mut gate_child, screen, now);
            if let Some(limit) = self.exit_after_ms {
                let elapsed = (now - self.start_time) * 1000.0;
                if elapsed >= limit {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
            if !self.logged_first_frame {
                tracing::info!(
                    width = screen.width().round() as u32,
                    height = screen.height().round() as u32,
                    backend_authenticated = false,
                    "spline: first frame auth-gate"
                );
                self.logged_first_frame = true;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return;
        }
        if self.auth_gate.opened_at == 0.0 {
            self.auth_gate.opened_at = self.start_time;
        }
        self.native.sync(
            self.settings.native_notifications,
            self.settings.native_tray,
            self.settings.native_hotkeys,
            self.settings.native_discord,
        );
        self.process_native_commands(&ctx, now);
        self.poll_playback_feedback();
        self.poll_rate_limit();
        if crate::native::take_show_request() {
            self.show_main_window(&ctx);
        }

        // Apply pending queue removal after fade delay.
        if let Some((qid, due, undo, idx)) = self.queue_remove_pending.clone() {
            if now >= due {
                let result = self.backend.queue_remove(&qid);
                match result {
                    Ok(()) => {
                        self.queue_remove_pending = None;
                        self.push_toast(
                            "Removed from queue",
                            undo.track.name.clone(),
                            Some("Undo"),
                            Some(Action::QueueUndo(undo)),
                        );
                    }
                    Err(err) if is_loading_error(&err) => {
                        let _ = idx;
                    }
                    Err(err) => {
                        self.queue_remove_pending = None;
                        let _ = idx;
                        self.push_toast("Could not remove from queue", err, None, None);
                    }
                }
            }
        }

        // Animation progress values.
        let rate = if self.reduced() { 60.0 } else { 18.0 };
        self.queue_t = approach(
            self.queue_t,
            if self.queue_open { 1.0 } else { 0.0 },
            rate,
            dt,
        );
        if !self.queue_open && self.queue_t < 0.01 {
            self.queue_t = 0.0;
        }
        self.side_t = approach(
            self.side_t,
            if self.side_open { 1.0 } else { 0.0 },
            if self.reduced() { 60.0 } else { 16.0 },
            dt,
        );
        if !self.side_open && self.side_t < 0.01 {
            self.side_t = 0.0;
        }
        self.search_t = approach(
            self.search_t,
            if self.search_open { 1.0 } else { 0.0 },
            if self.reduced() { 60.0 } else { 16.0 },
            dt,
        );
        if !self.search_open && self.search_t < 0.01 {
            self.search_t = 0.0;
        }
        self.fullscreen_t = approach(
            self.fullscreen_t,
            if self.fullscreen_open { 1.0 } else { 0.0 },
            if self.reduced() { 60.0 } else { 14.0 },
            dt,
        );
        if !self.fullscreen_open && self.fullscreen_t < 0.01 {
            self.fullscreen_t = 0.0;
        }
        self.settings_t = approach(
            self.settings_t,
            if self.settings_open { 1.0 } else { 0.0 },
            if self.reduced() { 60.0 } else { 16.0 },
            dt,
        );
        if !self.settings_open && self.settings_t < 0.01 {
            self.settings_t = 0.0;
        }
        self.profile_t = approach(
            self.profile_t,
            if self.profile_open { 1.0 } else { 0.0 },
            if self.reduced() { 60.0 } else { 16.0 },
            dt,
        );
        if !self.profile_open && self.profile_t < 0.01 {
            self.profile_t = 0.0;
        }
        self.dialog_t = approach(
            self.dialog_t,
            if self.dialog.is_some() { 1.0 } else { 0.0 },
            if self.reduced() { 60.0 } else { 18.0 },
            dt,
        );
        if self.dialog.is_none() && self.dialog_t < 0.01 {
            self.dialog_t = 0.0;
        }

        // Scroll inertia for pages and horizontal shelves.
        self.home_scroll.step_inertia(dt);
        self.library_scroll.step_inertia(dt);
        self.collection_scroll.step_inertia(dt);
        self.artist_scroll.step_inertia(dt);
        self.local_scroll.step_inertia(dt);
        self.rail_scroll.step_inertia(dt);
        for s in self.shelf_scroll.values_mut() {
            s.step_inertia(dt);
        }

        self.handle_keys(&ctx);
        self.update_search(now);
        self.poll_search_more();
        self.poll_local_scan();
        self.poll_paging();
        self.poll_feature_actions();
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        if focused
            && !self.friends_was_focused
            && self.side_open
            && self.side_tab == SideTab::Friends
        {
            self.friends_at = -100.0;
            self.friends_loaded = false;
        }
        self.friends_was_focused = focused;

        // Track change animations and notifications.
        let snap_before = self.backend.player_state();
        if let Some(t) = &snap_before.track {
            if t.uri != self.last_track_uri {
                self.last_track_uri = t.uri.clone();
                self.track_changed_at = now;
                self.fs_scroll = 0.0;
                self.fs_free_until = 0.0;
            }
            // Notify only when a real track is playing. Paused, loading,
            // buffering or failed optimistic states do not notify; the separate
            // marker allows the notification when that track later plays.
            if t.uri != self.last_notified_track_uri && real_playing_track(&snap_before) {
                let had_previous = !self.last_notified_track_uri.is_empty();
                self.last_notified_track_uri = t.uri.clone();
                if had_previous {
                    let body = t
                        .artists
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    self.native.notify(&t.name, &body);
                }
            }
            if t.cover != self.last_cover_url {
                self.prev_cover_url = std::mem::replace(&mut self.last_cover_url, t.cover.clone());
                self.cover_changed_at = now;
            }
        }
        if let Some(t) = &snap_before.track {
            if !snap_before.muted && snap_before.volume > 0.0 {
                self.volume_last_nonzero = snap_before.volume;
            }
            let _ = t;
        }

        let snap = self.snapshot(now);
        let now_loading = snap.player.loading || snap.player.buffering;
        if now_loading {
            if self.play_loading_since.is_none() {
                self.play_loading_since = Some(now);
            }
            if !self.play_was_loading && now - self.last_play_request_at > 1.0 {
                self.play_log_seq = crate::logging::log_mark();
            }
        } else {
            self.play_loading_since = None;
        }
        self.play_was_loading = now_loading;
        self.native.publish_media(&snap.player);
        self.native.publish_discord(&snap.player);
        if self.settings.pause_on_device && now >= self.device_check_at {
            self.device_check_at = now + 2.0;
            if let Ok(devices) = self.backend.devices() {
                let active = devices
                    .iter()
                    .find(|d| d.active)
                    .map(|d| (d.id.clone(), d.name.clone()));
                if let (Some(prev), Some((current, name))) = (&self.last_active_device, &active) {
                    if prev != current && !snap.player.paused {
                        let res = self.backend.pause();
                        if res.is_ok() {
                            self.push_toast(
                                "Paused on device change",
                                format!("Active output: {name}"),
                                None,
                                None,
                            );
                        }
                    }
                }
                self.last_active_device = active.map(|(id, _)| id);
            }
        }

        // Backdrop blur capture for dialogs and profile; Settings stays dim-only.
        self.prepare_blur(&ctx, screen, now);

        if ctx.input(|i| i.key_pressed(Key::F11)) {
            let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!fs));
        }

        // Display position: whole-second quantization with a 600ms glide,
        // matching the reference Timeline fill transition.
        {
            let quant = ((snap.player.progress_ms / 1000) * 1000) as f64;
            if self.player_paused != snap.player.paused {
                self.player_paused = snap.player.paused;
                self.player_paused_at = now;
            }
            if self.fullscreen_open && !self.fs_was_open {
                self.fullscreen_opened_at = now;
                self.fs_was_open = true;
                self.lyrics_notch_at = now;
            } else if !self.fullscreen_open {
                self.fs_was_open = false;
            }
            if !self.player_scrub {
                if quant != self.player_timeline_target {
                    self.player_timeline_from = self.player_timeline_ms;
                    self.player_timeline_target = quant;
                    self.player_timeline_at = now;
                }
                let t = if self.reduced() {
                    1.0
                } else {
                    ((now - self.player_timeline_at) / 0.6).clamp(0.0, 1.0) as f32
                };
                let e = 1.0 - (1.0 - t).powi(5);
                self.player_timeline_ms = self.player_timeline_from
                    + (self.player_timeline_target - self.player_timeline_from) * f64::from(e);
            }
        }

        // Shell is disabled (non-interactive) while a modal or the search overlay is open.
        // Search keeps shell opacity: it sits under a translucent blur and dim,
        // so the app content must stay visible behind the overlay.
        let blocking = self.has_modal() || self.search_open;
        if self.fullscreen_t < 0.999 {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(Color32::TRANSPARENT))
                .show_inside(ui, |ui| {
                    let screen = ui.max_rect();
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(screen)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    if blocking {
                        // The backdrop dim/blur owns the visual change. Keep the
                        // shell at full opacity so app content stays visible.
                        child.visuals_mut().disabled_alpha = 1.0;
                        child.disable();
                    }
                    // Paint shell background first.
                    let shell_rect = Rect::from_min_size(
                        screen.min + vec2(self.layout.inset, self.layout.inset),
                        vec2(
                            (screen.width() - self.layout.inset * 2.0).max(0.0),
                            (screen.height() - self.layout.inset * 2.0).max(0.0),
                        ),
                    );
                    let p = child.painter().clone();
                    let fade = if self.reduced() {
                        1.0
                    } else {
                        ui::progress(now, self.start_time, 200.0)
                    };
                    p.rect_filled(
                        shell_rect,
                        corner(self.layout.shell_radius),
                        ui::scale_alpha(c(self.theme.bg), fade),
                    );
                    let shell_clip_painter = p.with_clip_rect(shell_rect);
                    self.paint_rail(&mut child, &shell_clip_painter, &snap, shell_rect, now);
                    self.paint_header(&mut child, &shell_clip_painter, &snap, shell_rect, now);
                    self.paint_page(&mut child, &shell_clip_painter, &snap, shell_rect, now);
                    self.paint_player(&mut child, &shell_clip_painter, &snap, shell_rect, now);
                });
        }
        if self.fullscreen_t > 0.01 || self.fullscreen_open {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(screen)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            if blocking {
                child.visuals_mut().disabled_alpha = 1.0;
                child.disable();
            }
            self.paint_fullscreen(&mut child, &snap, screen, now);
        }
        if self.search_open || self.has_modal() {
            // Search or a modal can open during shell painting (rail buttons),
            // after the first blur pass. Request the clean backdrop capture
            // here, before the overlay paints this frame.
            self.prepare_blur(&ctx, screen, now);
        }
        let search_blur_waiting =
            self.blur_waiting && self.search_open && !self.has_modal() && !self.settings_open;
        if (self.search_t > 0.01 || self.search_open) && !search_blur_waiting {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(screen)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            if self.has_modal() {
                child.disable();
            }
            let shell_rect = Rect::from_min_size(
                screen.min + vec2(self.layout.inset, self.layout.inset),
                vec2(
                    (screen.width() - self.layout.inset * 2.0).max(0.0),
                    (screen.height() - self.layout.inset * 2.0).max(0.0),
                ),
            );
            self.paint_search_overlay_if_open(&mut child, &snap, shell_rect, now);
        } else if self.search_open && search_blur_waiting {
            // The overlay paints again after the backdrop frame; keep asking
            // for focus until the input actually owns it.
            self.search_focus_once = true;
        }

        // Modals.
        let mut modal_child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(screen)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        if self.search_open && !self.has_modal() {
            // Search overlay sits below modals; nothing extra.
        }
        if self.has_modal()
            && !(self.blur_waiting
                && (self.dialog.is_some() || self.profile_open || self.settings_open))
        {
            self.paint_modals(&mut modal_child, &snap, screen, now);
        }

        // Context menu, toasts, tooltip.
        let mut top_child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(screen)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        self.paint_context_menu_if_open(&mut top_child, screen, now);
        self.paint_toasts_and_tips(&mut top_child, screen, now);
        self.hover = self.next_hover.take().unwrap_or_default();

        if let Some(limit) = self.exit_after_ms {
            let elapsed = (now - self.start_time) * 1000.0;
            if elapsed >= limit {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }

        if !self.logged_first_frame {
            let playing = !snap.player.paused;
            tracing::info!(
                width = screen.width().round() as u32,
                height = screen.height().round() as u32,
                theme = %self.theme_source,
                mode = ?self.theme_mode,
                wgpu_effects = self.effects_ready,
                playing,
                track = %snap.player.track.as_ref().map_or("-", |t| t.name.as_str()),
                "spline: first frame rendered"
            );
            self.logged_first_frame = true;
        }

        self.paint_miniplayer(&ctx, &snap, now);
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }

    fn on_exit(&mut self) {
        if self.frame_log {
            let avg = if self.frame_count > 0 {
                self.frame_total_ms / self.frame_count as f64
            } else {
                0.0
            };
            let settled_avg = if self.frame_settled_count > 0 {
                self.frame_settled_total_ms / self.frame_settled_count as f64
            } else {
                0.0
            };
            tracing::info!(
                frames = self.frame_count,
                avg_ms = avg,
                max_ms = self.frame_max_ms,
                warmup_max_ms = self.frame_warmup_max_ms,
                settled_frames = self.frame_settled_count,
                settled_avg_ms = settled_avg,
                settled_max_ms = self.frame_settled_max_ms,
                settled_over_100ms = self.frame_settled_over_100,
                "spline: frame stats"
            );
        }
        self.native.shutdown();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

/// Cache key for the blurred shell backdrop behind the search overlay.
fn search_backdrop_key(opened_at: f64, light: bool, screen: Rect) -> String {
    format!(
        "search:{opened_at:.2}:{light}:{}x{}",
        screen.width().round() as i32,
        screen.height().round() as i32
    )
}

/// Separable two-pass box blur over premultiplied RGBA pixels. With a radius
/// near 2.5 px this closely matches a 2 px CSS `backdrop-filter: blur()`.
pub fn blur_image(img: &ColorImage, radius: usize) -> ColorImage {
    let [w, h] = img.size();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let r = radius.max(1);
    let mut src: Vec<[f32; 4]> = img
        .pixels()
        .iter()
        .map(|p| [p.r() as f32, p.g() as f32, p.b() as f32, p.a() as f32])
        .collect();
    let mut tmp = vec![[0f32; 4]; w * h];
    let mut pref = vec![[0f32; 4]; w.max(h) + 1];
    for _pass in 0..2 {
        // Horizontal pass over rows.
        for y in 0..h {
            pref[0] = [0.0; 4];
            for x in 0..w {
                let p = src[y * w + x];
                let prev = pref[x];
                pref[x + 1] = [
                    prev[0] + p[0],
                    prev[1] + p[1],
                    prev[2] + p[2],
                    prev[3] + p[3],
                ];
            }
            for x in 0..w {
                let lo = x.saturating_sub(r);
                let hi = (x + r).min(w - 1);
                let inv = 1.0 / (hi - lo + 1) as f32;
                let a = pref[hi + 1];
                let b = pref[lo];
                tmp[y * w + x] = [
                    (a[0] - b[0]) * inv,
                    (a[1] - b[1]) * inv,
                    (a[2] - b[2]) * inv,
                    (a[3] - b[3]) * inv,
                ];
            }
        }
        // Vertical pass over columns.
        for x in 0..w {
            pref[0] = [0.0; 4];
            for y in 0..h {
                let p = tmp[y * w + x];
                let prev = pref[y];
                pref[y + 1] = [
                    prev[0] + p[0],
                    prev[1] + p[1],
                    prev[2] + p[2],
                    prev[3] + p[3],
                ];
            }
            for y in 0..h {
                let lo = y.saturating_sub(r);
                let hi = (y + r).min(h - 1);
                let inv = 1.0 / (hi - lo + 1) as f32;
                let a = pref[hi + 1];
                let b = pref[lo];
                src[y * w + x] = [
                    (a[0] - b[0]) * inv,
                    (a[1] - b[1]) * inv,
                    (a[2] - b[2]) * inv,
                    (a[3] - b[3]) * inv,
                ];
            }
        }
    }
    let pixels: Vec<Color32> = src
        .into_iter()
        .map(|c| {
            Color32::from_rgba_premultiplied(
                c[0].round().clamp(0.0, 255.0) as u8,
                c[1].round().clamp(0.0, 255.0) as u8,
                c[2].round().clamp(0.0, 255.0) as u8,
                c[3].round().clamp(0.0, 255.0) as u8,
            )
        })
        .collect();
    ColorImage::new([w, h], pixels)
}

/* ----------------------------- shared helpers ----------------------------- */

pub fn c_theme(col: Color) -> Color32 {
    c(col)
}

pub fn empty_library() -> LibraryData {
    LibraryData {
        liked: Playlist {
            id: "liked".into(),
            uri: "spotify:collection:tracks".into(),
            name: "Liked Songs".into(),
            description: None,
            owner: UserRef {
                id: String::new(),
                uri: String::new(),
                name: String::new(),
                avatar: String::new(),
            },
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
        local_files: None,
    }
}

pub fn next_repeat(current: &str) -> &'static str {
    match current {
        "off" => "context",
        "context" => "track",
        _ => "off",
    }
}

pub fn repeat_label(mode: &str) -> &'static str {
    match mode {
        "context" => "context",
        "track" => "track",
        _ => "off",
    }
}

pub fn format_time(ms: u64) -> String {
    let total = ms / 1000;
    let h = total / 3600;
    if h > 0 {
        format!("{}:{:02}:{:02}", h, (total / 60) % 60, total % 60)
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

pub fn format_duration_long(ms: u64) -> String {
    let total = ms / 1000;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    if h > 0 {
        format!("{h} hr {m} min")
    } else {
        format!("{m} min")
    }
}

pub fn format_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Parse `SPLINE_DISABLE_EFFECTS`: only 1/true/yes turns the GPU effects off.
/// An empty value keeps them on, matching the `SPLINE_EFFECTS=1` screenshot path.
fn effects_enabled_from(value: Option<&str>) -> bool {
    !matches!(
        value.unwrap_or("").trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_playback_state(
        track: Option<&str>,
        paused: bool,
        loading: bool,
        buffering: bool,
    ) -> PlaybackState {
        let track = track.map(|uri| Track {
            id: "t1".into(),
            uri: uri.into(),
            name: "Neon Weather".into(),
            artists: vec![],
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
        });
        PlaybackState {
            track,
            paused,
            loading,
            buffering,
            progress_ms: 0,
            duration_ms: 180_000,
            volume: 0.72,
            muted: false,
            shuffle: false,
            repeat: "off".into(),
            context: None,
        }
    }

    #[test]
    fn playback_loading_text_covers_connecting_and_buffering_only() {
        let ready = test_playback_state(Some("spotify:track:t1"), false, false, false);
        assert_eq!(playback_loading_text(&ready), None);
        let connecting = test_playback_state(Some("spotify:track:t1"), true, true, false);
        assert_eq!(playback_loading_text(&connecting), Some("Connecting…"));
        let buffering = test_playback_state(Some("spotify:track:t1"), false, false, true);
        assert_eq!(playback_loading_text(&buffering), Some("Buffering…"));
        // Even without a track, the connecting state is visible.
        let empty = test_playback_state(None, true, true, false);
        assert_eq!(playback_loading_text(&empty), Some("Connecting…"));
    }

    #[test]
    fn playback_loading_label_adds_elapsed_seconds() {
        let ready = test_playback_state(Some("spotify:track:t1"), false, false, false);
        assert_eq!(playback_loading_label(&ready, 12), None);
        let connecting = test_playback_state(Some("spotify:track:t1"), true, true, false);
        assert_eq!(
            playback_loading_label(&connecting, 12).as_deref(),
            Some("Connecting… 12s")
        );
        let buffering = test_playback_state(Some("spotify:track:t1"), false, false, true);
        assert_eq!(
            playback_loading_label(&buffering, 3).as_deref(),
            Some("Buffering… 3s")
        );
    }

    #[test]
    fn enrich_playback_error_adds_captured_root_detail() {
        let generic =
            "Spotify could not play this track. Check the connection and the audio output device.";
        let detail = "ERROR librespot_audio::fetch: fetch failed StatusCode(403)";
        assert_eq!(
            enrich_playback_error_message(generic, Some(detail)),
            format!("Spotify could not play this track: {detail}")
        );
        assert_eq!(
            enrich_playback_error_message("Engine failed to start", Some(detail)),
            format!("Engine failed to start ({detail})")
        );
        let already = format!("Spotify could not play this track: {detail}");
        assert_eq!(
            enrich_playback_error_message(&already, Some(detail)),
            already
        );
        assert_eq!(
            enrich_playback_error_message("plain error", None),
            "plain error"
        );
        assert_eq!(
            enrich_playback_error_message("plain error", Some("   ")),
            "plain error"
        );
    }

    #[test]
    fn playback_error_toast_text_keeps_full_real_error() {
        let full = "Librespot playback error: audio key request failed: the request timed out after 10s while starting the Connect device";
        assert_eq!(playback_error_toast_text(full, false, 0), full);
        assert_eq!(
            playback_error_toast_text("rate limit reached", true, 59),
            "Spotify rate limit — retry in 59s"
        );
    }

    #[test]
    fn real_playing_track_rejects_paused_loading_and_placeholder_states() {
        assert!(real_playing_track(&test_playback_state(
            Some("spotify:track:t1"),
            false,
            false,
            false
        )));
        assert!(!real_playing_track(&test_playback_state(
            Some("spotify:track:t1"),
            true,
            false,
            false
        )));
        assert!(!real_playing_track(&test_playback_state(
            Some("spotify:track:t1"),
            false,
            true,
            false
        )));
        assert!(!real_playing_track(&test_playback_state(
            Some("spotify:track:t1"),
            false,
            false,
            true
        )));
        assert!(!real_playing_track(&test_playback_state(
            None, false, false, false
        )));
    }

    #[test]
    fn repeat_cycles_off_context_track() {
        assert_eq!(next_repeat("off"), "context");
        assert_eq!(next_repeat("context"), "track");
        assert_eq!(next_repeat("track"), "off");
        assert_eq!(next_repeat("unknown"), "off");
    }

    #[test]
    fn search_backdrop_key_tracks_open_time_theme_and_size() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0));
        let dark = search_backdrop_key(12.5, false, screen);
        assert!(dark.starts_with("search:12.50:false:1440x900"));
        assert_ne!(dark, search_backdrop_key(13.5, false, screen));
        assert_ne!(dark, search_backdrop_key(12.5, true, screen));
        let small = Rect::from_min_size(pos2(0.0, 0.0), vec2(1024.0, 700.0));
        assert_ne!(dark, search_backdrop_key(12.5, false, small));
    }

    #[test]
    fn blur_image_softens_a_single_bright_pixel() {
        let mut pixels = vec![0u8; 5 * 5 * 4];
        let center = (2 * 5 + 2) * 4;
        pixels[center..center + 4].copy_from_slice(&[255, 255, 255, 255]);
        let img = ColorImage::from_rgba_premultiplied([5, 5], &pixels);
        let blurred = blur_image(&img, 1);
        let out = blurred.pixels();
        let center_px = out[center / 4];
        assert!(
            center_px.r() > 0 && center_px.r() < 255,
            "center={center_px:?}"
        );
        let neighbor = 2 * 5 + 3;
        assert!(out[neighbor].r() > 0, "neighbor should receive blur");
    }

    #[test]
    fn disable_effects_env_only_disables_on_truthy_values() {
        assert!(effects_enabled_from(None));
        assert!(effects_enabled_from(Some("")));
        assert!(effects_enabled_from(Some("0")));
        assert!(effects_enabled_from(Some("false")));
        assert!(!effects_enabled_from(Some("1")));
        assert!(!effects_enabled_from(Some("true")));
        assert!(!effects_enabled_from(Some("yes")));
    }

    #[test]
    fn formats_track_times() {
        assert_eq!(format_time(0), "0:00");
        assert_eq!(format_time(59_000), "0:59");
        assert_eq!(format_time(212_000), "3:32");
        assert_eq!(format_time(3_600_000), "1:00:00");
        assert_eq!(format_time(3_672_000), "1:01:12");
    }

    #[test]
    fn formats_long_durations_and_counts() {
        assert_eq!(format_duration_long(3_720_000), "1 hr 2 min");
        assert_eq!(format_duration_long(120_000), "2 min");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(12_500), "12.5K");
        assert_eq!(format_count(4_200_000), "4.2M");
    }

    #[test]
    fn spotify_uri_becomes_link() {
        assert_eq!(
            spotify_link("spotify:track:abc"),
            "https://open.spotify.com/track/abc"
        );
        assert_eq!(spotify_link("other"), "other");
    }

    #[test]
    fn empty_library_has_liked_playlist_and_no_items() {
        let lib = empty_library();
        assert_eq!(lib.liked.id, "liked");
        assert_eq!(lib.playlists.len(), 0);
        assert_eq!(lib.albums.len(), 0);
        assert_eq!(lib.artists.len(), 0);
        assert!(lib.local_files.is_none());
    }

    #[test]
    fn rotate_hue_zero_is_identity_and_negative_wraps() {
        let base = [0x9d, 0xbb, 0xff];
        assert_eq!(rotate_hue_rgb(base, 0.0), base);
        assert_eq!(rotate_hue_rgb(base, 360.0), base);
        let shifted = rotate_hue_rgb(base, 180.0);
        assert_ne!(shifted, base);
        let back = rotate_hue_rgb(shifted, 180.0);
        for i in 0..3 {
            assert!((f32::from(back[i]) - f32::from(base[i])).abs() <= 2.0);
        }
    }

    #[test]
    fn hsv_to_rgb_matches_primary_hues() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), [255, 0, 0]);
        assert_eq!(hsv_to_rgb(120.0, 1.0, 1.0), [0, 255, 0]);
        assert_eq!(hsv_to_rgb(240.0, 1.0, 1.0), [0, 0, 255]);
        let pastel = hsv_to_rgb(360.0, 0.5, 0.8);
        assert_eq!(pastel, hsv_to_rgb(0.0, 0.5, 0.8));
    }

    #[test]
    fn rect_from_shell_metrics() {
        let m = LayoutMetrics::default();
        let vp = (1180.0, 760.0);
        let (px, py, pw, ph) = m.page_rect(vp);
        assert_eq!((px, py), (68.0, 38.0));
        assert_eq!((pw, ph), (1106.0, 646.0));
        let (qx, qy, qw, qh) = m.player_rect(vp);
        assert_eq!((qx, qy, qw, qh), (68.0, 688.0, 1106.0, 66.0));
    }

    #[test]
    fn home_screen_state_shows_loading_quickly_and_rate_limit_error() {
        let loading = Err(crate::backend_worker::LOADING_ERROR.to_string());
        assert_eq!(home_screen_state(None, &loading), HomeScreenState::Loading);

        let rate = Err("Spotify rate limit — retry in 29s".to_string());
        assert_eq!(
            home_screen_state(None, &rate),
            HomeScreenState::Error("Spotify rate limit — retry in 29s".into())
        );

        let empty = Ok(HomeData {
            mixes: vec![],
            shelves: vec![],
            source_choices: vec![],
            blend_title: None,
            blend_subtitle: None,
            hint_seen: None,
        });
        assert_eq!(home_screen_state(None, &empty), HomeScreenState::Empty);
        assert_eq!(
            home_screen_state(Some("loading"), &empty),
            HomeScreenState::Loading
        );
    }

    #[test]
    fn live_rate_limit_message_uses_live_remaining_countdown() {
        assert_eq!(
            format_error_message("frozen retry in 59s", true, 42),
            "Spotify rate limit — retry in 42s"
        );
        assert_eq!(
            format_error_message("Spotify rate limit — retry in 59s", true, 0),
            "Spotify rate limit — retry now"
        );
        assert_eq!(
            format_error_message("Spotify rate limit — retry in 5s", false, 0),
            "Spotify rate limit — retry now"
        );
        assert_eq!(
            format_error_message("network error", false, 0),
            "network error"
        );
        assert_eq!(retry_button_label("Try again", true, 9), "Retry in 9s");
        assert_eq!(retry_button_label("Try again", true, 0), "Retry now");
        assert_eq!(retry_button_label("Try again", false, 0), "Try again");
        assert_eq!(
            rate_limit_error_text(51),
            "Spotify rate limit — retry in 51s"
        );
        assert_eq!(rate_limit_error_text(0), "Spotify rate limit — retry now");
    }

    #[test]
    fn rate_limit_retry_gate_and_status_follow_countdown() {
        assert!(!retry_button_enabled(true, 51));
        assert!(retry_button_enabled(true, 0));
        assert!(retry_button_enabled(false, 0));
        assert!(retry_button_enabled(false, 51));
        assert_eq!(rate_limit_status_text(false, 0), "None");
        assert_eq!(rate_limit_status_text(true, 51), "Hold — retry in 51s");
        assert_eq!(rate_limit_status_text(true, 0), "Hold — retry now");
    }

    #[test]
    fn rate_limit_auto_retry_fires_once_when_hold_ends() {
        assert!(!rate_limit_auto_retry_due(true, 51, false));
        assert!(rate_limit_auto_retry_due(true, 0, false));
        assert!(!rate_limit_auto_retry_due(true, 0, true));
        assert!(!rate_limit_auto_retry_due(false, 0, false));
    }

    #[test]
    fn diagnostics_web_status_labels_are_readable() {
        let signed_in = AuthStatus {
            authenticated: true,
            user_name: Some("Alex".into()),
            product: None,
            streaming: Some(true),
        };
        let signed_out = AuthStatus {
            authenticated: false,
            user_name: None,
            product: None,
            streaming: Some(true),
        };
        assert_eq!(web_api_status_text(&signed_in), "Token present");
        assert_eq!(web_api_status_text(&signed_out), "No token");
        assert_eq!(web_token_status_text(&WebTokenStatus::Missing), "Missing");
        assert_eq!(
            web_token_status_text(&WebTokenStatus::Anonymous),
            "Anonymous only (no sp_dc)"
        );
        assert_eq!(
            web_token_status_text(&WebTokenStatus::User {
                name: Some("Alex".into())
            }),
            "User session · Alex"
        );
        assert_eq!(
            web_token_status_text(&WebTokenStatus::User { name: None }),
            "User session"
        );
        assert_ne!(WEB_COOKIE_HINT_TITLE, "");
        assert!(WEB_COOKIE_HINT_BODY.contains("sp_dc"));
        assert!(WEB_COOKIE_HINT_BODY.contains("Application > Cookies"));
    }

    fn test_playlist(id: &str, name: &str, cover: &str) -> Playlist {
        Playlist {
            id: id.into(),
            uri: format!("spotify:playlist:{id}"),
            name: name.into(),
            description: None,
            owner: UserRef {
                id: "alex".into(),
                uri: "spotify:user:alex".into(),
                name: "Alex Rivera".into(),
                avatar: String::new(),
            },
            cover: cover.into(),
            track_count: 12,
            duration_ms: None,
            is_owned: true,
            is_public: Some(true),
            is_external: None,
            is_liked: None,
            is_local_files: None,
        }
    }

    #[test]
    fn rail_entries_keep_playlists_when_library_errors_partially() {
        let settings = Settings::default();
        assert!(settings.sidebar_show);
        let mut library = empty_library();
        apply_rail_playlists(
            &mut library,
            Ok(vec![
                test_playlist("focus", "Late Night Focus", "https://img/focus.jpg"),
                test_playlist("drive", "Long Drive", "https://img/drive.jpg"),
            ]),
        );
        // A later failure (parse error or another library tab) must not clear
        // the cached playlist list.
        let library_error = Some("Could not parse playlist page".to_string());
        apply_rail_playlists(&mut library, Err(library_error.clone().unwrap()));
        assert!(library_error.is_some());

        let entries = rail_entries(&library, &settings);
        let keys: Vec<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(keys, vec!["liked", "local", "focus", "drive"]);
        let focus = entries
            .iter()
            .find(|entry| entry.key == "focus")
            .expect("focus playlist entry");
        assert_eq!(focus.cover, "https://img/focus.jpg");
        assert!(focus.kind.is_none());
    }

    #[test]
    fn rail_entries_order_pinned_playlists_first() {
        let mut library = empty_library();
        apply_rail_playlists(
            &mut library,
            Ok(vec![
                test_playlist("one", "One", "cover-1"),
                test_playlist("two", "Two", "cover-2"),
            ]),
        );
        let mut settings = Settings::default();
        settings.pinned.push("two".into());
        let entries = rail_entries(&library, &settings);
        let playlist_keys: Vec<&str> = entries
            .iter()
            .filter(|entry| entry.kind.is_none())
            .map(|entry| entry.key.as_str())
            .collect();
        assert_eq!(playlist_keys, vec!["two", "one"]);
    }

    #[test]
    fn lazy_library_sections_follow_route_and_tab() {
        assert!(!route_needs_library(&Route::Home));
        assert!(route_needs_library(&Route::Library));

        let playlists = library_sections_for_tab(LibraryTab::Playlists);
        assert!(playlists.liked && playlists.playlists);
        assert!(!playlists.albums && !playlists.artists);
        assert!(!playlists.shows && !playlists.audiobooks);

        let albums = library_sections_for_tab(LibraryTab::Albums);
        assert!(albums.albums);
        assert!(!albums.liked && !albums.playlists && !albums.artists);

        let shows = library_sections_for_tab(LibraryTab::Shows);
        assert!(shows.shows && !shows.audiobooks);

        let all = library_sections_for_tab(LibraryTab::All);
        assert!(all.liked && all.playlists && all.albums);
        assert!(all.artists && all.shows && all.audiobooks);
    }
}

/// Convert HSV (hue 0..360, s/v 0..1) to 8-bit RGB.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Rotate the hue of an RGB color by `deg` degrees, keeping saturation and
/// lightness (the reference `rotateHue` helper).
pub fn rotate_hue_rgb(rgb: [u8; 3], deg: f32) -> [u8; 3] {
    if deg.rem_euclid(360.0) == 0.0 {
        return rgb;
    }
    let r = f32::from(rgb[0]) / 255.0;
    let g = f32::from(rgb[1]) / 255.0;
    let b = f32::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let light = max.midpoint(min);
    let delta = max - min;
    let mut hue = 0.0;
    let mut sat = 0.0;
    if delta > 0.0 {
        sat = if light > 0.5 {
            delta / (2.0 - max - min)
        } else {
            delta / (max + min)
        };
        if (max - r).abs() < 0.0001 {
            hue = (g - b) / delta + if g < b { 6.0 } else { 0.0 };
        } else if (max - g).abs() < 0.0001 {
            hue = (b - r) / delta + 2.0;
        } else {
            hue = (r - g) / delta + 4.0;
        }
        hue /= 6.0;
    }
    hue = ((hue * 360.0 + deg) % 360.0 + 360.0) % 360.0 / 360.0;
    let q = if light < 0.5 {
        light * (1.0 + sat)
    } else {
        light + sat - light * sat
    };
    let p = 2.0 * light - q;
    let hue2rgb = |mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };
    let nr = hue2rgb(hue + 1.0 / 3.0);
    let ng = hue2rgb(hue);
    let nb = hue2rgb(hue - 1.0 / 3.0);
    [
        (nr * 255.0).round().clamp(0.0, 255.0) as u8,
        (ng * 255.0).round().clamp(0.0, 255.0) as u8,
        (nb * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}
