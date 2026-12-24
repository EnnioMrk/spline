//! Theme tokens and layout metrics for the native Spline shell.
//! Colors are parsed from `theme/color.ini` ([Base] = dark, [Light] = light).
//! Missing palette entries come from the extension's `tokens.css` defaults.

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

/// Small RGBA color type, independent from egui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[must_use]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Parse `#rrggbb`, `rrggbb`, `#rrggbbaa`, or `rrggbbaa`.
    #[must_use]
    pub fn from_hex(value: &str) -> Option<Self> {
        let s = value.trim().trim_start_matches('#');
        let parse = |range: std::ops::Range<usize>| u8::from_str_radix(s.get(range)?, 16).ok();
        match s.len() {
            6 => Some(Self::rgb(parse(0..2)?, parse(2..4)?, parse(4..6)?)),
            8 => Some(Self::rgba(
                parse(0..2)?,
                parse(2..4)?,
                parse(4..6)?,
                parse(6..8)?,
            )),
            _ => None,
        }
    }

    #[must_use]
    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    #[must_use]
    pub fn section(self) -> &'static str {
        match self {
            Self::Dark => "Base",
            Self::Light => "Light",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "dark" | "base" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThemeError {
    MissingSection(String),
    MissingKey {
        section: String,
        key: String,
    },
    BadColor {
        section: String,
        key: String,
        value: String,
    },
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingSection(s) => write!(f, "missing section [{s}] in theme/color.ini"),
            Self::MissingKey { section, key } => {
                write!(f, "missing key {key} in [{section}]")
            }
            Self::BadColor {
                section,
                key,
                value,
            } => write!(f, "invalid color for {key} in [{section}]: {value}"),
        }
    }
}

impl std::error::Error for ThemeError {}

/// Complete Spline color token set. Field names match `src/ui/tokens.css`
/// custom properties without the `--sp-` prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeTokens {
    pub bg: Color,
    pub surface: Color,
    pub primary: Color,
    pub elevated: Color,
    pub panel: Color,
    pub panel_2: Color,
    pub text: Color,
    pub text_2: Color,
    pub text_3: Color,
    pub border: Color,
    pub border_strong: Color,
    pub hover: Color,
    pub hover_strong: Color,
    pub active: Color,
    pub fill_subtle: Color,
    pub fill: Color,
    pub fill_hover: Color,
    pub fill_strong: Color,
    pub glass: Color,
    pub glass_solid: Color,
    pub surface_glass: Color,
    pub overlay: Color,
    pub red: Color,
    pub red_soft: Color,
    pub warning: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub btn_text: Color,
    pub scrollbar: Color,
}

impl ThemeTokens {
    pub fn from_ini(ini: &str, mode: ThemeMode) -> Result<Self, ThemeError> {
        let sections = parse_ini(ini);
        let section_name = mode.section();
        let sec = sections
            .get(section_name)
            .ok_or_else(|| ThemeError::MissingSection(section_name.to_string()))?;
        let get = |key: &str| -> Result<Color, ThemeError> {
            let raw = sec.get(key).ok_or_else(|| ThemeError::MissingKey {
                section: section_name.to_string(),
                key: key.to_string(),
            })?;
            Color::from_hex(raw).ok_or_else(|| ThemeError::BadColor {
                section: section_name.to_string(),
                key: key.to_string(),
                value: raw.clone(),
            })
        };

        let bg = get("main")?;
        let surface = get("sidebar")?;
        let primary = get("player")?;
        let elevated = get("card")?;
        let panel = get("selected-row")?;
        let panel_2 = elevated;
        let text = get("text")?;
        // tokens.css alpha values for --sp-text-2 / --sp-text-3.
        let _subtext = get("subtext")?;
        let (text_2, text_3) = if mode == ThemeMode::Dark {
            (
                Color::rgba(235, 241, 255, 184),
                Color::rgba(220, 230, 250, 128),
            )
        } else {
            (Color::rgba(15, 21, 36, 184), Color::rgba(15, 21, 36, 133))
        };
        let accent = get("button")?;
        let accent_text = get("tab-active")?;
        let red = get("notification-error")?;
        let red_soft = if mode == ThemeMode::Dark {
            Color::rgb(0xff, 0x8f, 0x8f)
        } else {
            red
        };
        let fill_base = if mode == ThemeMode::Dark {
            Color::rgb(180, 202, 255)
        } else {
            Color::rgb(15, 21, 36)
        };
        let border_base = fill_base;
        let glass_solid = get("misc")?;
        // Keep alpha-only tokens consistent with tokens.css.
        let (border_a, strong_a, hover_a, hover_s_a, active_a) = if mode == ThemeMode::Dark {
            (31, 61, 20, 33, 36)
        } else {
            (23, 51, 15, 23, 26)
        };

        Ok(Self {
            bg,
            surface,
            primary,
            elevated,
            panel,
            panel_2,
            text,
            text_2,
            text_3,
            border: border_base.with_alpha(border_a),
            border_strong: border_base.with_alpha(strong_a),
            hover: fill_base.with_alpha(hover_a),
            hover_strong: fill_base.with_alpha(hover_s_a),
            active: fill_base.with_alpha(active_a),
            fill_subtle: fill_base.with_alpha(if mode == ThemeMode::Dark { 13 } else { 9 }),
            fill: fill_base.with_alpha(hover_a),
            fill_hover: fill_base.with_alpha(hover_s_a),
            fill_strong: fill_base.with_alpha(if mode == ThemeMode::Dark { 46 } else { 36 }),
            glass: if mode == ThemeMode::Dark {
                Color::rgba(32, 44, 72, 90)
            } else {
                Color::rgba(255, 255, 255, 163)
            },
            glass_solid,
            surface_glass: if mode == ThemeMode::Dark {
                Color::rgba(20, 28, 46, 235)
            } else {
                Color::rgba(244, 247, 252, 240)
            },
            overlay: bg.with_alpha(247),
            red,
            red_soft,
            warning: if mode == ThemeMode::Dark {
                Color::rgb(0xff, 0xd0, 0x8a)
            } else {
                Color::rgb(0xb8, 0x7a, 0x1e)
            },
            accent,
            accent_text,
            btn_text: if mode == ThemeMode::Dark {
                Color::rgb(0x0a, 0x11, 0x24)
            } else {
                Color::rgb(0xf4, 0xf7, 0xff)
            },
            scrollbar: fill_base.with_alpha(if mode == ThemeMode::Dark { 36 } else { 28 }),
        })
    }

    #[must_use]
    pub fn embedded(mode: ThemeMode) -> Self {
        // Compile-time fallback so the binary works outside the repo checkout.
        const INI: &str = include_str!("../../../../theme/color.ini");
        Self::from_ini(INI, mode).expect("embedded theme/color.ini is valid")
    }
}

/// Path used for the runtime theme file.
#[must_use]
pub fn resolve_theme_path() -> Option<std::path::PathBuf> {
    if let Ok(path) = std::env::var("SPLINE_THEME_PATH") {
        let p = std::path::PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    let cwd = std::env::current_dir()
        .ok()
        .map(|d| d.join("theme/color.ini"));
    if let Some(p) = cwd.filter(|p| p.is_file()) {
        return Some(p);
    }
    if let Ok(exe) = std::env::current_exe() {
        for dir in exe.ancestors().skip(1).take(6) {
            let candidate = dir.join("theme/color.ini");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Load the theme from `theme/color.ini` at runtime, or the embedded copy.
/// Returns the tokens and the source label.
#[must_use]
pub fn load_runtime_theme(mode: ThemeMode) -> (ThemeTokens, String) {
    if let Some(path) = resolve_theme_path() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(tokens) = ThemeTokens::from_ini(&text, mode) {
                return (tokens, path.display().to_string());
            }
        }
    }
    (
        ThemeTokens::embedded(mode),
        "embedded theme/color.ini".into(),
    )
}

pub fn load_theme_from(path: &Path, mode: ThemeMode) -> Result<ThemeTokens, ThemeError> {
    let text = std::fs::read_to_string(path)
        .map_err(|_| ThemeError::MissingSection(path.display().to_string()))?;
    ThemeTokens::from_ini(&text, mode)
}

/// Minimal INI parser for Spicetify color.ini: `[Section]` and `key = value`,
/// ignoring blank lines and `;`/`#` comments.
#[must_use]
pub fn parse_ini(ini: &str) -> BTreeMap<String, BTreeMap<String, String>> {
    let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    let mut current = String::new();
    for line in ini.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            current = trimmed[1..trimmed.len() - 1].trim().to_string();
            sections.entry(current.clone()).or_default();
            continue;
        }
        if let Some((key, value)) = trimmed.split_once('=') {
            if !current.is_empty() {
                sections
                    .entry(current.clone())
                    .or_default()
                    .insert(key.trim().to_string(), value.trim().to_string());
            }
        }
    }
    sections
}

/// Shell layout metrics, matching the extension CSS in `src/ui/tokens.css`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutMetrics {
    /// Outer transparent inset around the rounded shell.
    pub inset: f32,
    /// Left sidebar rail width.
    pub rail_width: f32,
    /// Header strip height above the page panel.
    pub header_height: f32,
    /// Bottom player bar height.
    pub player_height: f32,
    /// Gap between shell children (rail and main column).
    pub gap: f32,
    /// Gap inside the main column (header, page, player).
    pub column_gap: f32,
    pub shell_radius: f32,
    pub panel_radius: f32,
    pub control_radius: f32,
    pub rail_item_radius: f32,
    pub cover_radius: f32,
    pub rail_item_width: f32,
    pub rail_item_height: f32,
    pub rail_logo: f32,
    pub rail_cover: f32,
    pub player_cover: f32,
    pub window_capsule_height: f32,
    pub window_button: f32,
}

impl Default for LayoutMetrics {
    fn default() -> Self {
        Self {
            inset: 6.0,
            rail_width: 56.0,
            header_height: 28.0,
            player_height: 66.0,
            gap: 6.0,
            column_gap: 4.0,
            shell_radius: 12.0,
            panel_radius: 14.0,
            control_radius: 8.0,
            rail_item_radius: 9.0,
            cover_radius: 8.0,
            rail_item_width: 44.0,
            rail_item_height: 36.0,
            rail_logo: 28.0,
            rail_cover: 40.0,
            player_cover: 50.0,
            window_capsule_height: 32.0,
            window_button: 26.0,
        }
    }
}

impl LayoutMetrics {
    /// Inner shell rect: the viewport minus the transparent inset.
    #[must_use]
    pub fn shell_rect(&self, viewport: (f32, f32)) -> (f32, f32, f32, f32) {
        (
            self.inset,
            self.inset,
            (viewport.0 - self.inset * 2.0).max(0.0),
            (viewport.1 - self.inset * 2.0).max(0.0),
        )
    }

    /// Left rail rect inside the shell.
    #[must_use]
    pub fn rail_rect(&self, viewport: (f32, f32)) -> (f32, f32, f32, f32) {
        let (sx, sy, sw, sh) = self.shell_rect(viewport);
        (sx, sy, self.rail_width.min(sw), sh)
    }

    /// Main column rect (header + page + player) inside the shell.
    #[must_use]
    pub fn main_rect(&self, viewport: (f32, f32)) -> (f32, f32, f32, f32) {
        let (sx, sy, sw, sh) = self.shell_rect(viewport);
        let x = sx + self.rail_width + self.gap;
        let w = (sw - self.rail_width - self.gap).max(0.0);
        (x, sy, w, sh)
    }

    /// Player bar rect at the bottom of the main column.
    #[must_use]
    pub fn player_rect(&self, viewport: (f32, f32)) -> (f32, f32, f32, f32) {
        let (mx, my, mw, mh) = self.main_rect(viewport);
        (
            mx,
            my + (mh - self.player_height).max(0.0),
            mw,
            self.player_height,
        )
    }

    /// Page panel rect between header and player bar.
    #[must_use]
    pub fn page_rect(&self, viewport: (f32, f32)) -> (f32, f32, f32, f32) {
        let (mx, my, mw, mh) = self.main_rect(viewport);
        let top = self.header_height + self.column_gap;
        let h = (mh - top - self.column_gap - self.player_height).max(0.0);
        (mx, my + top, mw, h)
    }
}
