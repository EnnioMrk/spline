//! UI state types, pure navigation/scroll helpers, and the scene selector
//! used by tests and headless screenshots.

use std::collections::BTreeMap;

use eframe::egui;
use spline_core::models::{Album, Artist, Audiobook, Episode, Show, Track, UndoRemoveItem};
use spline_core::theme::ThemeMode;

use crate::ui::approach;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    Home,
    Browse,
    BrowsePage(String),
    Library,
    Playlist(String),
    Album(String),
    Liked,
    Artist(String),
    Show(String),
    Audiobook(String),
    LocalFiles,
    User(String),
}

pub const ROUTE_KEYS: [&str; 12] = [
    "home",
    "browse",
    "browse-page",
    "library",
    "playlist",
    "album",
    "liked",
    "artist",
    "show",
    "audiobook",
    "local",
    "user",
];

impl Route {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Browse => "browse",
            Self::BrowsePage(_) => "browse-page",
            Self::Library => "library",
            Self::Playlist(_) => "playlist",
            Self::Album(_) => "album",
            Self::Liked => "liked",
            Self::Artist(_) => "artist",
            Self::Show(_) => "show",
            Self::Audiobook(_) => "audiobook",
            Self::LocalFiles => "local",
            Self::User(_) => "user",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideTab {
    NowPlaying,
    Friends,
}

impl SideTab {
    pub fn label(self) -> &'static str {
        match self {
            Self::NowPlaying => "Now Playing",
            Self::Friends => "Friend Activity",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::NowPlaying => egui_phosphor::regular::WAVE_SINE,
            Self::Friends => egui_phosphor::regular::USERS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchFilter {
    All,
    Songs,
    Artists,
    Albums,
    Playlists,
    Users,
    Shows,
    Episodes,
    Audiobooks,
}

impl SearchFilter {
    pub const ALL: [Self; 9] = [
        Self::All,
        Self::Songs,
        Self::Artists,
        Self::Albums,
        Self::Playlists,
        Self::Users,
        Self::Shows,
        Self::Episodes,
        Self::Audiobooks,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Songs => "Songs",
            Self::Artists => "Artists",
            Self::Albums => "Albums",
            Self::Playlists => "Playlists",
            Self::Users => "Users",
            Self::Shows => "Shows",
            Self::Episodes => "Episodes",
            Self::Audiobooks => "Audiobooks",
        }
    }

    pub fn api_key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Songs => "songs",
            Self::Artists => "artists",
            Self::Albums => "albums",
            Self::Playlists => "playlists",
            Self::Users => "users",
            Self::Shows => "shows",
            Self::Episodes => "episodes",
            Self::Audiobooks => "audiobooks",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScrollState {
    pub offset: f32,
    pub max: f32,
    pub vel: f32,
    pub show_until: f64,
    pub dragging: bool,
    pub drag_anchor_y: f32,
    pub drag_anchor_offset: f32,
    pub tag: u32,
}

impl Default for ScrollState {
    fn default() -> Self {
        Self {
            offset: 0.0,
            max: 0.0,
            vel: 0.0,
            show_until: 0.0,
            dragging: false,
            drag_anchor_y: 0.0,
            drag_anchor_offset: 0.0,
            tag: 0,
        }
    }
}

impl ScrollState {
    pub fn clamp(&mut self) {
        self.offset = self.offset.clamp(0.0, self.max.max(0.0));
    }

    pub fn scroll_by(&mut self, delta: f32, now: f64) {
        self.offset += delta;
        self.clamp();
        self.show_until = now + 0.9;
    }

    /// Apply kinetic friction after a drag release.
    pub fn step_inertia(&mut self, dt: f32) {
        if self.dragging || self.vel.abs() < 1.0 {
            self.vel = 0.0;
            return;
        }
        self.offset += self.vel * dt;
        self.vel *= (-6.0 * dt).exp();
        self.clamp();
    }

    pub fn scroll_to(&mut self, value: f32) {
        self.offset = value;
        self.clamp();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortMode {
    Default,
    Title,
    Creator,
    Duration,
}

impl SortMode {
    pub const ALL: [Self; 4] = [Self::Default, Self::Title, Self::Creator, Self::Duration];

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Recents",
            Self::Title => "Title",
            Self::Creator => "Creator",
            Self::Duration => "Duration",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryTab {
    All,
    Playlists,
    Albums,
    Artists,
    Shows,
    Audiobooks,
}

impl LibraryTab {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Playlists,
        Self::Albums,
        Self::Artists,
        Self::Shows,
        Self::Audiobooks,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Playlists => "Playlists",
            Self::Albums => "Albums",
            Self::Artists => "Artists",
            Self::Shows => "Shows",
            Self::Audiobooks => "Audiobooks",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Grid,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Account,
    Appearance,
    Playback,
    Shortcuts,
    Desktop,
    Diagnostics,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 7] = [
        Self::Account,
        Self::Appearance,
        Self::Playback,
        Self::Shortcuts,
        Self::Desktop,
        Self::Diagnostics,
        Self::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Appearance => "Appearance",
            Self::Playback => "Playback",
            Self::Shortcuts => "Shortcuts",
            Self::Desktop => "Desktop",
            Self::Diagnostics => "Diagnostics",
            Self::About => "About",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Account => egui_phosphor::regular::USER,
            Self::Appearance => egui_phosphor::regular::PALETTE,
            Self::Playback => egui_phosphor::regular::PLAY,
            Self::Shortcuts => egui_phosphor::regular::KEYBOARD,
            Self::Desktop => egui_phosphor::regular::MONITOR,
            Self::Diagnostics => egui_phosphor::regular::STETHOSCOPE,
            Self::About => egui_phosphor::regular::INFO,
        }
    }

    pub fn keywords(self) -> &'static str {
        match self {
            Self::Account => {
                "profile email account spotify identity followers plan web cookie sp_dc friends following blend advanced private session locked"
            }
            Self::Appearance => {
                "theme dark light accent color sidebar language popup morph motion reduced search animation"
            }
            Self::Playback => {
                "autoplay double click context pause device action audio equalizer eq normalize speed gapless cache folder offline storage clear prefetch crossfade fade"
            }
            Self::Shortcuts => "keyboard keys hotkeys recorder reset search queue play pause next previous seek like mute back",
            Self::Desktop => "desktop notifications tray system global shortcuts hotkeys discord rich presence miniplayer window",
            Self::Diagnostics => "diagnostics logs log file folder path copy recent error playback troubleshoot debug",
            Self::About => "version updates links build spotify spicetify",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentId {
    Cobalt,
    Red,
    Sky,
    Amber,
    Violet,
}

impl AccentId {
    pub const ALL: [Self; 5] = [
        Self::Cobalt,
        Self::Red,
        Self::Sky,
        Self::Amber,
        Self::Violet,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cobalt => "Cobalt",
            Self::Red => "Red",
            Self::Sky => "Sky",
            Self::Amber => "Amber",
            Self::Violet => "Violet",
        }
    }

    pub fn dark_color(self) -> [u8; 3] {
        match self {
            Self::Cobalt => [0x9d, 0xbb, 0xff],
            Self::Red => [0xf2, 0x6b, 0x6b],
            Self::Sky => [0x9f, 0xd8, 0xff],
            Self::Amber => [0xff, 0xd5, 0x8a],
            Self::Violet => [0xc9, 0xb8, 0xff],
        }
    }

    pub fn light_color(self) -> [u8; 3] {
        match self {
            Self::Cobalt => [0x31, 0x57, 0xff],
            Self::Red => [0xd9, 0x43, 0x43],
            Self::Sky => [0x24, 0x78, 0xd4],
            Self::Amber => [0xb4, 0x53, 0x09],
            Self::Violet => [0x6d, 0x3a, 0xd9],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchMode {
    Morph,
    Slide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoubleClickAction {
    Play,
    Queue,
    Like,
}

impl DoubleClickAction {
    pub const ALL: [Self; 3] = [Self::Play, Self::Queue, Self::Like];

    pub fn label(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Queue => "Queue",
            Self::Like => "Like",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultContext {
    Album,
    TrackOnly,
}

impl DefaultContext {
    pub const ALL: [Self; 2] = [Self::Album, Self::TrackOnly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Album => "Album",
            Self::TrackOnly => "Track only",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme_mode: ThemeMode,
    pub theme_follow_system: bool,
    pub accent: AccentId,
    pub language: String,
    pub sidebar_show: bool,
    pub sidebar_pinned_only: bool,
    pub popup_morph: bool,
    pub reduce_motion: bool,
    pub search_mode: SearchMode,
    pub double_click: DoubleClickAction,
    pub default_context: DefaultContext,
    pub pause_on_device: bool,
    pub native_notifications: bool,
    pub native_tray: bool,
    pub native_hotkeys: bool,
    pub native_discord: bool,
    pub shortcuts: BTreeMap<String, String>,
    pub accent_hue: Option<f32>,
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let mut shortcuts = BTreeMap::new();
        for (k, v) in [
            ("search", "Mod+K"),
            ("queue", "Mod+Q"),
            ("fullscreen", "F"),
            ("playPause", "Space"),
            ("next", "Mod+ArrowRight"),
            ("previous", "Mod+ArrowLeft"),
            ("seekForward", "ArrowRight"),
            ("seekBack", "ArrowLeft"),
            ("like", "Mod+L"),
            ("mute", "M"),
            ("back", "Escape"),
        ] {
            shortcuts.insert(k.to_string(), v.to_string());
        }
        Self {
            theme_mode: ThemeMode::Dark,
            theme_follow_system: false,
            accent: AccentId::Cobalt,
            language: "en".into(),
            sidebar_show: true,
            sidebar_pinned_only: false,
            popup_morph: true,
            reduce_motion: false,
            search_mode: SearchMode::Slide,
            double_click: DoubleClickAction::Play,
            default_context: DefaultContext::Album,
            pause_on_device: false,
            native_notifications: true,
            native_tray: true,
            native_hotkeys: false,
            native_discord: false,
            shortcuts,
            accent_hue: None,
            pinned: Vec::new(),
            hidden: Vec::new(),
        }
    }
}

impl Settings {
    pub fn matches_search(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        SettingsTab::ALL
            .iter()
            .any(|t| t.keywords().contains(&q) || t.label().to_lowercase().contains(&q))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    None,
    PlayTrack(String),
    PlayContext(String),
    Navigate(Route),
    ToggleLikeTrack(Track),
    SetLiked(String, bool),
    SaveAlbum(Album),
    RemoveAlbum(Album),
    SavePlaylist(String, bool),
    FollowArtist(Artist, bool),
    AddQueue(Track),
    AddQueueEnd(Track),
    QueueRemove(String),
    QueueUndo(UndoRemoveItem),
    Share(String, String),
    CopyLink(String),
    CopyText(String),
    OpenLogFolder,
    CopyLogPath,
    CopyRecentLog,
    OpenDialog(DialogKind),
    Confirm {
        title: String,
        desc: String,
        confirm: String,
        danger: bool,
        then: Box<Action>,
    },
    ToggleQueue,
    OpenFullscreen,
    OpenSettings,
    OpenWebCookieSettings,
    CloseOverlay,
    PinSidebar(String),
    HideSidebar(String),
    RestoreSidebar(String),
    RemoveFromPlaylist(String, usize),
    PlayPlaylistFrom(String, usize),
    DeletePlaylist(String),
    OpenProfile,
    AddQueueTracks(Vec<Track>),
    SetSort {
        library: bool,
        mode: SortMode,
    },
    SetLyricsProvider(Option<String>),
    SetLyricsOffset(i32),
    TransferPlayback(String),
    PlaylistReorder(String, usize, usize),
    SetLanguage(String),
    SetAccentHue(f32),
    OpenLink(String),
    SetPlaybackSpeed(f64),
    SaveShow(Show, bool),
    SaveAudiobook(Audiobook, bool),
    SaveEpisode(Episode, bool),
    PlayWithContext {
        uri: String,
        context: Option<String>,
    },
    OpenImportTracks(String),
    ScanLocalFolder,
    PickLocalFolder,
    ToggleMiniplayer,
    GoToRadio {
        seed_uri: String,
        name: String,
    },
    OpenUserProfile(String),
    FollowUser {
        id: String,
        follow: bool,
    },
    OpenCredits {
        track_uri: String,
        track_name: String,
    },
    PrefetchLiked,
    ClearCache,
    SaveWebCookie,
    ClearWebCookie,
    FriendSetHidden {
        username: String,
        hide: bool,
    },
    BlendCreate,
    BlendJoin(String),
    BlendLeave(String),
    SetAutoplay(bool),
    OpenSide(SideTab),
    ToggleSide(SideTab),
    RefreshFriends,
    Retry,
    Toast(String, String),
}

impl Action {
    pub fn then(self) -> Box<Action> {
        Box::new(self)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DialogKind {
    CreatePlaylist {
        tracks: Vec<Track>,
    },
    EditPlaylist {
        id: String,
    },
    AddToPlaylist {
        tracks: Vec<Track>,
    },
    Confirm {
        title: String,
        desc: String,
        confirm: String,
        danger: bool,
        then: Box<Action>,
    },
    Share {
        name: String,
        uri: String,
    },
    BlendSettings,
    ReportLyrics {
        track_uri: String,
    },
    StatsNerds,
    AboutArtist {
        artist_id: String,
    },
    ImportTracks {
        playlist_id: String,
    },
    Credits {
        track_uri: String,
        track_name: String,
    },
}

pub struct DialogState {
    pub kind: DialogKind,
    pub opened: f64,
    pub input_name: String,
    pub input_desc: String,
    pub input_query: String,
    pub selected: Vec<String>,
    pub input_issue: String,
    pub input_report: String,
    pub error: String,
    pub busy: bool,
    pub cover_data: Vec<u8>,
    pub cover_name: String,
    pub visibility_public: bool,
    pub blend_info: Option<spline_core::models::BlendInfo>,
    pub blend_message: Option<String>,
    pub blend_pending: Option<String>,
}

impl DialogState {
    pub fn new(kind: DialogKind, opened: f64) -> Self {
        Self {
            kind,
            opened,
            input_name: String::new(),
            input_desc: String::new(),
            input_query: String::new(),
            selected: Vec::new(),
            input_issue: "Timing or sync".into(),
            input_report: String::new(),
            error: String::new(),
            busy: false,
            cover_data: Vec::new(),
            cover_name: String::new(),
            visibility_public: true,
            blend_info: None,
            blend_message: None,
            blend_pending: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MenuItem {
    pub id: String,
    pub label: String,
    pub icon: &'static str,
    pub danger: bool,
    pub disabled: bool,
    pub action: Action,
    pub separator_before: bool,
}

impl MenuItem {
    pub fn new(id: &str, label: &str, icon: &'static str, action: Action) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon,
            danger: false,
            disabled: false,
            action,
            separator_before: false,
        }
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn disabled(mut self, v: bool) -> Self {
        self.disabled = v;
        self
    }

    pub fn sep(mut self) -> Self {
        self.separator_before = true;
        self
    }
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub pos: egui::Pos2,
    pub items: Vec<MenuItem>,
    pub opened: f64,
}

pub struct ToastState {
    pub id: u64,
    pub title: String,
    pub desc: String,
    pub action_label: Option<&'static str>,
    pub action: Option<Action>,
    pub created: f64,
    pub kind: &'static str,
    /// True when the toast text is driven by the shared rate-limit countdown.
    pub rate_limit: bool,
}

impl ToastState {
    pub fn lifetime(&self) -> f64 {
        if self.kind == "error" {
            12.0
        } else if self.action.is_some() {
            8.0
        } else {
            5.0
        }
    }
}

fn is_rate_limit_message(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("rate limit") || lower.contains("rate limited")
}

/// Error toast with the full text and a Copy error action.
pub(crate) fn error_toast_state(id: u64, title: &str, desc: &str, created: f64) -> ToastState {
    ToastState {
        id,
        title: title.to_string(),
        desc: desc.to_string(),
        action_label: Some("Copy error"),
        action: Some(Action::CopyText(desc.to_string())),
        created,
        kind: "error",
        rate_limit: is_rate_limit_message(desc),
    }
}

#[derive(Clone, Debug)]
pub struct TrackListQuery {
    pub query: String,
    pub sort: SortMode,
}

impl Default for TrackListQuery {
    fn default() -> Self {
        Self {
            query: String::new(),
            sort: SortMode::Default,
        }
    }
}

/// Filter and sort tracks for the collection list or library search.
pub fn filter_tracks(tracks: &[Track], query: &TrackListQuery) -> Vec<(usize, Track)> {
    let q = query.query.trim().to_lowercase();
    let mut rows: Vec<(usize, Track)> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            if q.is_empty() {
                return true;
            }
            let hay = format!(
                "{} {} {}",
                t.name,
                t.artists
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                t.album.name
            )
            .to_lowercase();
            hay.contains(&q)
        })
        .map(|(i, t)| (i, t.clone()))
        .collect();
    match query.sort {
        SortMode::Default => {}
        SortMode::Title => rows.sort_by_key(|a| a.1.name.to_lowercase()),
        SortMode::Creator => rows.sort_by(|a, b| {
            let an =
                a.1.artists
                    .first()
                    .map_or("", |x| x.name.as_str())
                    .to_lowercase();
            let bn =
                b.1.artists
                    .first()
                    .map_or("", |x| x.name.as_str())
                    .to_lowercase();
            an.cmp(&bn)
        }),
        SortMode::Duration => rows.sort_by_key(|r| r.1.duration_ms),
    }
    rows
}

/// Stacked toast transform: scale and downward y offset by stack depth.
pub fn toast_stack_style(depth: usize) -> (f32, f32, f32) {
    match depth {
        0 => (1.0, 0.0, 1.0),
        1 => (0.96, 8.0, 0.95),
        _ => (0.92, 15.0, 0.75),
    }
}

/// Smooth animated position for a pill/tab indicator.
pub fn animate_toward(current: f32, target: f32, dt: f32, reduced: bool) -> f32 {
    if reduced {
        target
    } else {
        approach(current, target, 16.0, dt)
    }
}

/// Parse a `SPLINE_SCENE` description into route + overlay flags.
#[derive(Clone, Debug, Default)]
pub struct SceneSpec {
    pub route: Option<Route>,
    pub overlay: Option<String>,
    pub dialog: Option<String>,
    pub state: Option<String>,
}

pub fn parse_scene(spec: &str) -> SceneSpec {
    let mut out = SceneSpec::default();
    let s = spec.trim();
    match s {
        "home" | "" => out.route = Some(Route::Home),
        "browse" => out.route = Some(Route::Browse),
        "browse-page" => out.route = Some(Route::BrowsePage("spotify:page:music".into())),
        "new-releases" | "browse-new-releases" => {
            out.route = Some(Route::BrowsePage("spotify:page:new-releases".into()));
        }
        "user" | "user-profile" => out.route = Some(Route::User("maya".into())),
        "library" => out.route = Some(Route::Library),
        "liked" => out.route = Some(Route::Liked),
        "local" => out.route = Some(Route::LocalFiles),
        "search" => {
            out.route = Some(Route::Home);
            out.overlay = Some("search".into());
        }
        "queue" => {
            out.route = Some(Route::Home);
            out.overlay = Some("queue".into());
        }
        "fullscreen" | "lyrics" => {
            out.route = Some(Route::Home);
            out.overlay = Some("fullscreen".into());
        }
        "fullscreen-none" => {
            out.route = Some(Route::Home);
            out.overlay = Some("fullscreen-none".into());
        }
        "fullscreen-error" => {
            out.route = Some(Route::Home);
            out.overlay = Some("fullscreen-error".into());
        }
        "fullscreen-inst" => {
            out.route = Some(Route::Home);
            out.overlay = Some("fullscreen-inst".into());
        }
        "show" => out.route = Some(Route::Show("signal-noise".into())),
        "audiobook" => out.route = Some(Route::Audiobook("glass-horizon".into())),
        "miniplayer" => out.overlay = Some("miniplayer".into()),
        "nowplaying" | "now-playing" | "side-nowplaying" => {
            out.overlay = Some("nowplaying".into());
        }
        "friends" | "friend-activity" | "side-friends" => {
            out.overlay = Some("friends".into());
        }
        "gate" | "auth" | "login" => out.overlay = Some("gate".into()),
        "settings" => out.overlay = Some("settings".into()),
        "profile" => out.overlay = Some("profile".into()),
        "create" => out.dialog = Some("create".into()),
        "edit" => out.dialog = Some("edit".into()),
        "add" => out.dialog = Some("add".into()),
        "share" => out.dialog = Some("share".into()),
        "blend" => out.dialog = Some("blend".into()),
        "credits" => out.dialog = Some("credits".into()),
        "stats" => out.dialog = Some("stats".into()),
        "report" => out.dialog = Some("report".into()),
        "confirm" => out.dialog = Some("confirm".into()),
        "playlist" => out.route = Some(Route::Playlist("late-night-focus".into())),
        "playlist-shared" => {
            out.route = Some(Route::Playlist("city-pop-essentials".into()));
        }
        "album" => {
            out.route = Some(Route::Album("glass-hours".into()));
        }
        "artist" => {
            out.route = Some(Route::Artist("nova".into()));
        }
        other => {
            if let Some(id) = other.strip_prefix("playlist:") {
                out.route = Some(Route::Playlist(id.to_string()));
            } else if let Some(id) = other.strip_prefix("browse-page:") {
                let uri = if id.starts_with("spotify:") {
                    id.to_string()
                } else {
                    format!("spotify:page:{id}")
                };
                out.route = Some(Route::BrowsePage(uri));
            } else if let Some(id) = other.strip_prefix("user:") {
                out.route = Some(Route::User(id.to_string()));
            } else if let Some(id) = other.strip_prefix("album:") {
                out.route = Some(Route::Album(id.to_string()));
            } else if let Some(id) = other.strip_prefix("artist:") {
                out.route = Some(Route::Artist(id.to_string()));
            } else if let Some(id) = other.strip_prefix("show:") {
                out.route = Some(Route::Show(id.to_string()));
            } else if let Some(id) = other.strip_prefix("audiobook:") {
                out.route = Some(Route::Audiobook(id.to_string()));
            } else if let Some(rest) = other.strip_prefix("dialog:") {
                out.dialog = Some(rest.to_string());
            } else if let Some(rest) = other.strip_prefix("overlay:") {
                out.overlay = Some(rest.to_string());
            } else if let Some(rest) = other.strip_prefix("state:") {
                out.state = Some(rest.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use spline_core::models::{ArtistRef, TrackAlbum};

    fn track(id: &str, name: &str, artist: &str, dur: u64) -> Track {
        Track {
            id: id.into(),
            uri: format!("spotify:track:{id}"),
            name: name.into(),
            artists: vec![ArtistRef {
                id: "a".into(),
                uri: "spotify:artist:a".into(),
                name: artist.into(),
                avatar: None,
            }],
            album: TrackAlbum {
                id: "alb".into(),
                uri: "spotify:album:alb".into(),
                name: "Album".into(),
                cover: String::new(),
            },
            cover: String::new(),
            duration_ms: dur,
            explicit: false,
            is_local: false,
            is_playable: true,
            added_at: None,
            popularity: None,
            is_liked: None,
        }
    }

    #[test]
    fn track_filter_matches_title_artist_album_and_sorts() {
        let tracks = vec![
            track("1", "Neon Weather", "Nova Hart", 200),
            track("2", "Afterimage", "Kori Lane", 100),
            track("3", "Quiet Hours", "Nova Hart", 300),
        ];
        let q = TrackListQuery::default();
        assert_eq!(filter_tracks(&tracks, &q).len(), 3);

        let mut q = TrackListQuery {
            query: "nova".into(),
            sort: SortMode::Default,
        };
        assert_eq!(filter_tracks(&tracks, &q).len(), 2);

        q.query = "after".into();
        let rows = filter_tracks(&tracks, &q);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, 1);

        let q = TrackListQuery {
            query: String::new(),
            sort: SortMode::Title,
        };
        let rows = filter_tracks(&tracks, &q);
        assert_eq!(rows[0].1.name, "Afterimage");

        let q = TrackListQuery {
            query: String::new(),
            sort: SortMode::Duration,
        };
        let rows = filter_tracks(&tracks, &q);
        assert_eq!(rows[0].1.name, "Afterimage");
        assert_eq!(rows[2].1.name, "Quiet Hours");
    }

    #[test]
    fn scroll_state_clamps_and_applies_inertia() {
        let mut s = ScrollState {
            max: 300.0,
            ..Default::default()
        };
        s.scroll_by(120.0, 1.0);
        assert_eq!(s.offset, 120.0);
        s.scroll_by(1000.0, 2.0);
        assert_eq!(s.offset, 300.0);
        s.vel = -300.0;
        s.step_inertia(0.016);
        assert!(s.offset < 300.0);
        s.offset = -50.0;
        s.clamp();
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn toast_stack_scales_with_depth() {
        assert_eq!(toast_stack_style(0), (1.0, 0.0, 1.0));
        assert_eq!(toast_stack_style(1), (0.96, 8.0, 0.95));
        assert_eq!(toast_stack_style(2), (0.92, 15.0, 0.75));
        assert_eq!(toast_stack_style(5), (0.92, 15.0, 0.75));
    }

    #[test]
    fn parse_scene_maps_routes_and_overlays() {
        assert_eq!(parse_scene("home").route, Some(Route::Home));
        assert_eq!(parse_scene("library").route, Some(Route::Library));
        assert_eq!(
            parse_scene("playlist").route,
            Some(Route::Playlist("late-night-focus".into()))
        );
        assert_eq!(
            parse_scene("playlist:long-drive").route,
            Some(Route::Playlist("long-drive".into()))
        );
        assert_eq!(
            parse_scene("artist:satellites").route,
            Some(Route::Artist("satellites".into()))
        );
        assert_eq!(
            parse_scene("album:signals").route,
            Some(Route::Album("signals".into()))
        );
        assert_eq!(parse_scene("browse").route, Some(Route::Browse));
        assert_eq!(
            parse_scene("browse-page:new-releases").route,
            Some(Route::BrowsePage("spotify:page:new-releases".into()))
        );
        assert_eq!(parse_scene("friends").overlay.as_deref(), Some("friends"));
        assert_eq!(
            parse_scene("nowplaying").overlay.as_deref(),
            Some("nowplaying")
        );
        assert_eq!(parse_scene("credits").dialog.as_deref(), Some("credits"));
        assert_eq!(
            parse_scene("user:maya").route,
            Some(Route::User("maya".into()))
        );
        assert_eq!(parse_scene("search").overlay.as_deref(), Some("search"));
        assert_eq!(parse_scene("queue").overlay.as_deref(), Some("queue"));
        assert_eq!(parse_scene("settings").overlay.as_deref(), Some("settings"));
        assert_eq!(
            parse_scene("fullscreen").overlay.as_deref(),
            Some("fullscreen")
        );
    }

    #[test]
    fn default_settings_match_extension_defaults() {
        let s = Settings::default();
        assert_eq!(s.theme_mode, ThemeMode::Dark);
        assert_eq!(s.search_mode, SearchMode::Slide);
        assert_eq!(s.accent, AccentId::Cobalt);
        assert!(s.sidebar_show);
        assert!(!s.reduce_motion);
        assert_eq!(s.shortcuts.get("search").map(String::as_str), Some("Mod+K"));
        assert_eq!(s.double_click, DoubleClickAction::Play);
        assert!(s.matches_search("queue"));
        assert!(s.matches_search(""));
    }

    #[test]
    fn search_filters_use_expected_api_keys() {
        assert_eq!(SearchFilter::Songs.api_key(), "songs");
        assert_eq!(SearchFilter::All.api_key(), "all");
        assert_eq!(SearchFilter::Shows.api_key(), "shows");
        assert_eq!(SearchFilter::Episodes.api_key(), "episodes");
        assert_eq!(SearchFilter::Audiobooks.api_key(), "audiobooks");
        assert_eq!(SearchFilter::ALL.len(), 9);
        assert_eq!(SearchFilter::Shows.label(), "Shows");
    }

    #[test]
    fn library_tabs_and_routes_cover_shows_and_audiobooks() {
        assert_eq!(LibraryTab::ALL.len(), 6);
        assert_eq!(LibraryTab::Shows.label(), "Shows");
        assert_eq!(LibraryTab::Audiobooks.label(), "Audiobooks");
        assert_eq!(Route::Show("s".into()).key(), "show");
        assert_eq!(Route::Audiobook("b".into()).key(), "audiobook");
        assert_eq!(Route::Browse.key(), "browse");
        assert_eq!(
            Route::BrowsePage("spotify:page:music".into()).key(),
            "browse-page"
        );
        assert_eq!(Route::User("maya".into()).key(), "user");
        assert_eq!(ROUTE_KEYS.len(), 12);
        assert_eq!(SideTab::NowPlaying.label(), "Now Playing");
        assert_eq!(SideTab::Friends.label(), "Friend Activity");
        assert_eq!(
            parse_scene("show").route,
            Some(Route::Show("signal-noise".into()))
        );
        assert_eq!(
            parse_scene("audiobook").route,
            Some(Route::Audiobook("glass-horizon".into()))
        );
        assert_eq!(
            parse_scene("show:quiet-hour").route,
            Some(Route::Show("quiet-hour".into()))
        );
        assert_eq!(
            parse_scene("audiobook:glass-horizon").route,
            Some(Route::Audiobook("glass-horizon".into()))
        );
        assert_eq!(
            parse_scene("miniplayer").overlay.as_deref(),
            Some("miniplayer")
        );
    }

    #[test]
    fn desktop_settings_and_dialog_state_defaults() {
        let s = Settings::default();
        assert!(s.native_notifications);
        assert!(s.native_tray);
        assert!(!s.native_hotkeys);
        assert!(!s.native_discord);
        assert!(s.matches_search("discord"));
        assert_eq!(SettingsTab::ALL.len(), 7);
        assert_eq!(SettingsTab::Desktop.label(), "Desktop");
        assert_eq!(SettingsTab::Diagnostics.label(), "Diagnostics");
        assert!(SettingsTab::Diagnostics.keywords().contains("logs"));
        let dlg = DialogState::new(
            DialogKind::ImportTracks {
                playlist_id: "p1".into(),
            },
            1.0,
        );
        assert!(dlg.visibility_public);
        assert_eq!(dlg.cover_data.len(), 0);
        assert_eq!(dlg.cover_name.len(), 0);
    }

    #[test]
    fn error_toast_keeps_full_text_copy_action_and_long_lifetime() {
        let full = "Librespot playback failed: audio key request timed out after 10s while starting the Connect device";
        let toast = error_toast_state(7, "Could not play", full, 12.5);
        assert_eq!(toast.kind, "error");
        assert_eq!(toast.desc, full);
        assert_eq!(toast.action_label, Some("Copy error"));
        assert_eq!(toast.action, Some(Action::CopyText(full.to_string())));
        assert_eq!(toast.lifetime(), 12.0);
        assert!(!toast.rate_limit);
        let rate = error_toast_state(
            8,
            "Could not play",
            "Spotify rate limit — retry in 51s",
            0.0,
        );
        assert!(rate.rate_limit);
        let normal = ToastState {
            id: 1,
            title: "Saved".into(),
            desc: String::new(),
            action_label: None,
            action: None,
            created: 0.0,
            kind: "info",
            rate_limit: false,
        };
        assert_eq!(normal.lifetime(), 5.0);
    }
}
