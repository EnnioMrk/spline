//! Library page: tabs, controls, grid/list of playlists, albums, artists,
//! Liked Songs and Local Files entries.

use eframe::egui::{self, pos2, vec2, CursorIcon, Rect, Sense};
use spline_core::models::{Album, Artist, Audiobook, LibraryData, Playlist, Show};
use spline_core::theme::ThemeMode;

use crate::app::{Snapshot, SplineApp};
use crate::backend_worker::is_loading_error;
use crate::fonts;
use crate::state::*;
use crate::ui;

#[derive(Clone, Debug)]
pub enum LibEntry {
    Liked(Playlist),
    Local,
    Playlist(Playlist),
    Album(Album),
    Artist(Artist),
    Show(Show),
    Audiobook(Audiobook),
}

/// Column count for the library loading skeleton at a given content width.
pub(crate) fn library_skeleton_columns(width: f32) -> usize {
    const GAP: f32 = 24.0;
    (((width + GAP) / (165.0 + GAP)).floor() as usize).max(1)
}

impl LibEntry {
    fn key(&self) -> String {
        match self {
            Self::Liked(_) => "liked".into(),
            Self::Local => "local".into(),
            Self::Playlist(p) => p.id.clone(),
            Self::Album(a) => a.id.clone(),
            Self::Artist(a) => a.id.clone(),
            Self::Show(s) => format!("show-{}", s.id),
            Self::Audiobook(b) => format!("audiobook-{}", b.id),
        }
    }

    fn title(&self) -> &str {
        match self {
            Self::Liked(_) => "Liked Songs",
            Self::Local => "Local Files",
            Self::Playlist(p) => &p.name,
            Self::Album(a) => &a.name,
            Self::Artist(a) => &a.name,
            Self::Show(s) => &s.name,
            Self::Audiobook(b) => &b.name,
        }
    }

    fn subtitle(&self, snap: &Snapshot) -> String {
        match self {
            Self::Liked(p) => format!(
                "{} {}",
                p.track_count,
                if p.track_count == 1 { "song" } else { "songs" }
            ),
            Self::Local => {
                let n = snap
                    .library
                    .local_files
                    .as_ref()
                    .map_or(0, std::vec::Vec::len);
                format!("{} {}", n, if n == 1 { "track" } else { "tracks" })
            }
            Self::Playlist(p) => {
                let mut s = format!("Playlist • {}", p.owner.name);
                if p.track_count > 0 {
                    let extra = format!(" • {} songs", p.track_count);
                    s.push_str(&extra);
                }
                s
            }
            Self::Album(a) => {
                let kind = match a.album_type.as_str() {
                    "album" => "Album",
                    "single" => "Single",
                    "ep" => "EP",
                    _ => "Release",
                };
                format!(
                    "{kind} • {}",
                    a.artists
                        .iter()
                        .map(|x| x.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
            Self::Artist(_) => "Artist".into(),
            Self::Show(s) => {
                let n = s.total_episodes;
                let pub_name = if s.publisher.is_empty() {
                    "Podcast"
                } else {
                    &s.publisher
                };
                format!(
                    "{pub_name} • {n} {}",
                    if n == 1 { "episode" } else { "episodes" }
                )
            }
            Self::Audiobook(b) => {
                let author = if b.authors.is_empty() {
                    "Unknown author"
                } else {
                    b.authors.first().map_or("Unknown author", String::as_str)
                };
                let n = b.total_chapters;
                format!(
                    "{author} • {n} {}",
                    if n == 1 { "chapter" } else { "chapters" }
                )
            }
        }
    }

    fn round(&self) -> bool {
        matches!(self, Self::Artist(_))
    }
}

impl SplineApp {
    pub fn paint_library(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        let content_clip = painter.with_clip_rect(page);
        let p = &content_clip;

        let library_loading = snap.library_error.as_deref().is_some_and(is_loading_error);
        if let Some(err) = snap.library_error.clone() {
            if !library_loading {
                self.paint_page_error(ui, painter, page, "Could not load your library", &err);
                return;
            }
        }
        // Loading replaces the whole page with a clean opaque skeleton state.
        // No real header controls or stale entries paint underneath.
        if self.state_is("loading") || library_loading {
            self.paint_library_skeleton(p, page, now);
            return;
        }

        // Scroll input over the page.
        if ui.rect_contains_pointer(page)
            && self.context_menu.is_none()
            && ui.input(|i| i.pointer.hover_pos()).is_some()
        {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.library_scroll.scroll_by(-wheel, now);
            }
        }
        self.library_scroll.step_inertia(self.dt);

        let viewport = page;
        let head_top = page.top() + 24.0 - self.library_scroll.offset;
        let head_h = 32.0;
        let content_top = head_top + head_h + 24.0;
        let content_left = page.left() + 24.0;
        let content_w = page.width() - 48.0;

        // Header: tabs left (reference pill style: 14 px, r9, accent active, gap 8).
        // Narrow windows use tighter padding so all six tabs and controls fit.
        let compact = content_w < 1080.0;
        let tab_pad = if compact { 18.0 } else { 32.0 };
        let tab_gap = if compact { 5.0 } else { 8.0 };
        let mut x = content_left;
        for tab in LibraryTab::ALL {
            let label = crate::i18n::t(&self.settings.language, tab.label());
            let tw = ui::text_width(ui, label, fonts::body(14.0));
            let w = tw + tab_pad;
            let rect = Rect::from_min_size(pos2(x, head_top), vec2(w, 32.0));
            let resp = ui
                .interact(
                    rect,
                    egui::Id::new(("lib-tab", tab.label())),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let active = self.library_tab == tab;
            let glass = if self.theme_mode == ThemeMode::Dark {
                ui::white(23)
            } else {
                ui::black(13)
            };
            let glass_hover = if self.theme_mode == ThemeMode::Dark {
                ui::white(41)
            } else {
                ui::black(23)
            };
            p.rect_filled(
                rect,
                ui::corner(9.0),
                if active {
                    ui::c(self.theme.accent)
                } else if resp.hovered() {
                    glass_hover
                } else {
                    glass
                },
            );
            ui::text_center(
                p,
                rect,
                label,
                fonts::body(14.0),
                if active {
                    ui::c(self.theme.btn_text)
                } else {
                    ui::c(self.theme.text)
                },
            );
            if resp.clicked() {
                self.library_tab = tab;
                self.library_scroll.offset = 0.0;
            }
            x += w + tab_gap;
        }
        let tabs_end = x - tab_gap;

        // Controls right, right-to-left: Create playlist (All/Playlists),
        // List, Grid, Search. All buttons are 32px tall glass pills.
        let mut right_x = content_left + content_w;
        let glass = if self.theme_mode == ThemeMode::Dark {
            ui::white(23)
        } else {
            ui::black(13)
        };
        let glass_hover = if self.theme_mode == ThemeMode::Dark {
            ui::white(41)
        } else {
            ui::black(23)
        };
        let show_create = matches!(self.library_tab, LibraryTab::All | LibraryTab::Playlists);
        if show_create {
            let label = crate::i18n::t(&self.settings.language, "Create playlist");
            let tw = ui::text_width(ui, label, fonts::body(14.0));
            let w = tw + 55.0;
            let rect = Rect::from_min_size(pos2(right_x - w, head_top), vec2(w, 32.0));
            let resp = ui
                .interact(rect, egui::Id::new("lib-create"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let base = ui::c(self.theme.accent);
            p.rect_filled(
                rect,
                ui::corner(9.0),
                if resp.hovered() {
                    base.gamma_multiply(0.92)
                } else {
                    base
                },
            );
            ui::icon_center(
                p,
                Rect::from_min_size(pos2(rect.left() + 16.0, rect.top()), vec2(16.0, 32.0)),
                egui_phosphor::regular::PLUS,
                16.0,
                ui::c(self.theme.btn_text),
            );
            ui::text_left(
                p,
                Rect::from_min_size(pos2(rect.left() + 39.0, rect.top()), vec2(tw + 4.0, 32.0)),
                label,
                fonts::body(14.0),
                ui::c(self.theme.btn_text),
            );
            if resp.clicked() {
                self.apply_action(Action::OpenDialog(DialogKind::CreatePlaylist {
                    tracks: vec![],
                }));
            }
            right_x -= w + 8.0;
        }
        // View toggle: list then grid, each 52x32 with 8px gap.
        if self.library_tab != LibraryTab::Artists {
            for (i, view) in [ViewMode::List, ViewMode::Grid].iter().enumerate() {
                let rect = Rect::from_min_size(pos2(right_x - 52.0, head_top), vec2(52.0, 32.0));
                let resp = ui
                    .interact(rect, egui::Id::new(("lib-view", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                p.rect_filled(
                    rect,
                    ui::corner(9.0),
                    if resp.hovered() { glass_hover } else { glass },
                );
                let active = self.library_view == *view;
                ui::icon_center(
                    p,
                    rect,
                    if matches!(view, ViewMode::Grid) {
                        egui_phosphor::regular::SQUARES_FOUR
                    } else {
                        egui_phosphor::regular::LIST
                    },
                    16.0,
                    if active {
                        ui::c(self.theme.text)
                    } else if resp.hovered() {
                        ui::c(self.theme.text_2)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if resp.clicked() {
                    self.library_view = *view;
                }
                right_x -= 52.0 + 8.0;
            }
        }
        // Search field 220x32. Skip it when it would overlap the tabs.
        if right_x - tabs_end >= 232.0 {
            let w = 220.0_f32.min(right_x - content_left - 8.0);
            let rect = Rect::from_min_size(pos2(right_x - w, head_top), vec2(w, 32.0));
            let bg = if self.theme_mode == ThemeMode::Dark {
                ui::white(23)
            } else {
                ui::black(13)
            };
            p.rect_filled(rect, ui::corner(9.0), bg);
            ui::icon_center(
                p,
                Rect::from_min_size(pos2(rect.left() + 10.0, rect.top()), vec2(16.0, 32.0)),
                egui_phosphor::regular::MAGNIFYING_GLASS,
                16.0,
                ui::c(self.theme.text_2),
            );
            if !self.library_query.is_empty() {
                let clear = Rect::from_center_size(
                    pos2(rect.right() - 18.0, rect.center().y),
                    vec2(24.0, 24.0),
                );
                let cresp = ui.interact(clear, egui::Id::new("lib-search-clear"), Sense::click());
                ui::icon_center(
                    p,
                    clear,
                    egui_phosphor::regular::X,
                    16.0,
                    if cresp.hovered() {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if cresp.clicked() {
                    self.library_query.clear();
                }
            }
            let input_rect = Rect::from_min_max(
                pos2(rect.left() + 34.0, rect.top() + 2.0),
                pos2(rect.right() - 30.0, rect.bottom() - 2.0),
            );
            ui.put(
                input_rect,
                ui::singleline_input(
                    &mut self.library_query,
                    egui::Id::new("lib-search"),
                    fonts::body(14.0),
                    ui::c(self.theme.text),
                )
                .hint_text(
                    egui::RichText::new(match self.library_tab {
                        LibraryTab::Albums => "Search albums",
                        LibraryTab::Artists => "Search artists",
                        LibraryTab::Playlists => "Search playlists",
                        LibraryTab::Shows => "Search shows",
                        LibraryTab::Audiobooks => "Search audiobooks",
                        LibraryTab::All => "Search library",
                    })
                    .color(ui::c(self.theme.text_2))
                    .font(fonts::body(14.0)),
                )
                .desired_width(input_rect.width()),
            );
        }

        // Content entries.
        let entries = self.library_entries(snap);
        if entries.is_empty() {
            self.paint_library_empty(ui, p, page, content_left, content_w);
            return;
        }

        match self.library_view {
            ViewMode::Grid => {
                let min_w = 165.0;
                let gap = 24.0;
                let cols = (((content_w + gap) / (min_w + gap)).floor() as usize).max(1);
                let card_w = (content_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32;
                let rows = entries.len().div_ceil(cols);
                let card_h = card_w + 46.0;
                let total_h = rows as f32 * card_h + (rows.saturating_sub(1) as f32) * gap;
                self.library_scroll.max =
                    (content_top + total_h + 24.0 - viewport.top() - viewport.height()).max(0.0);
                self.library_scroll.offset = self
                    .library_scroll
                    .offset
                    .clamp(0.0, self.library_scroll.max);
                let p = &painter.with_clip_rect(viewport);
                let mut clicked: Option<Action> = None;
                for (i, entry) in entries.iter().enumerate() {
                    let col = i % cols;
                    let row = i / cols;
                    let x = content_left + col as f32 * (card_w + gap);
                    let y = content_top + row as f32 * (card_h + gap) - self.library_scroll.offset;
                    if y + card_h < viewport.top() - 10.0 || y > viewport.bottom() + 10.0 {
                        continue;
                    }
                    let art = Rect::from_min_size(pos2(x, y), vec2(card_w, card_w));
                    let resp = ui
                        .interact(
                            art,
                            egui::Id::new(("lib-card", entry.key())),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    self.paint_library_art(ui, p, snap, art, entry, 8.0, resp.hovered());
                    if resp.hovered() {
                        // Play button on hover for playable entries.
                        if matches!(
                            entry,
                            LibEntry::Liked(_)
                                | LibEntry::Playlist(_)
                                | LibEntry::Album(_)
                                | LibEntry::Show(_)
                                | LibEntry::Audiobook(_)
                        ) {
                            let pr = Rect::from_center_size(
                                pos2(art.right() - 30.0, art.bottom() - 30.0),
                                vec2(40.0, 40.0),
                            );
                            let presp = ui.interact(
                                pr,
                                egui::Id::new(("lib-card-play", entry.key())),
                                Sense::click(),
                            );
                            ui::circle_play(
                                p,
                                pr.center(),
                                36.0,
                                ui::c(self.theme.accent),
                                ui::c(self.theme.btn_text),
                                true,
                                presp.hovered(),
                                snap.player.loading || snap.player.buffering,
                                0.0,
                            );
                            if presp.clicked() {
                                clicked = Some(self.entry_play_action(snap, entry));
                            }
                        }
                    }
                    if resp.clicked() {
                        clicked = Some(self.entry_open_action(entry));
                    }
                    if resp.secondary_clicked() {
                        let pos = resp.interact_pointer_pos().unwrap_or(art.center());
                        let items = self.entry_menu(snap, entry);
                        if !items.is_empty() {
                            self.open_context_menu(pos, items, now);
                        }
                    }
                    let title_rect =
                        Rect::from_min_size(pos2(x, y + card_w + 8.0), vec2(card_w, 18.0));
                    let sub_rect =
                        Rect::from_min_size(pos2(x, y + card_w + 26.0), vec2(card_w, 16.0));
                    if entry.round() {
                        // Center text for round artist cards.
                        let tw = ui::text_width(ui, entry.title(), fonts::medium(14.0)).min(card_w);
                        let tx = x + (card_w - tw) / 2.0;
                        ui::text_left(
                            p,
                            Rect::from_min_size(pos2(tx, title_rect.top()), vec2(tw, 18.0)),
                            entry.title(),
                            fonts::medium(14.0),
                            ui::c(self.theme.text),
                        );
                        let sub = entry.subtitle(snap);
                        let sw = ui::text_width(ui, &sub, fonts::body(13.0)).min(card_w);
                        ui::text_left(
                            p,
                            Rect::from_min_size(
                                pos2(x + (card_w - sw) / 2.0, sub_rect.top()),
                                vec2(sw, 16.0),
                            ),
                            &sub,
                            fonts::body(13.0),
                            ui::c(self.theme.text_3),
                        );
                        let _ = content_clip;
                    } else {
                        ui::text_left(
                            p,
                            title_rect,
                            entry.title(),
                            fonts::medium(14.0),
                            ui::c(self.theme.text),
                        );
                        ui::text_left(
                            p,
                            sub_rect,
                            &entry.subtitle(snap),
                            fonts::body(13.0),
                            ui::c(self.theme.text_3),
                        );
                    }
                    if let Some(a) = clicked.take() {
                        self.apply_action(a);
                    }
                }
            }
            ViewMode::List => {
                let row_h = 64.0;
                let total_h = entries.len() as f32 * row_h;
                self.library_scroll.max =
                    (content_top + total_h + 24.0 - viewport.top() - viewport.height()).max(0.0);
                self.library_scroll.offset = self
                    .library_scroll
                    .offset
                    .clamp(0.0, self.library_scroll.max);
                let p = &painter.with_clip_rect(viewport);
                for (i, entry) in entries.iter().enumerate() {
                    let y = content_top + i as f32 * row_h - self.library_scroll.offset;
                    if y + row_h < viewport.top() - 4.0 || y > viewport.bottom() + 4.0 {
                        continue;
                    }
                    let row = Rect::from_min_size(
                        pos2(content_left - 8.0, y),
                        vec2(content_w + 16.0, row_h),
                    );
                    let resp = ui
                        .interact(row, egui::Id::new(("lib-row", entry.key())), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() {
                        let bg = if self.theme_mode == ThemeMode::Dark {
                            ui::white(20)
                        } else {
                            ui::black(15)
                        };
                        p.rect_filled(row, ui::corner(8.0), bg);
                    }
                    let art =
                        Rect::from_min_size(pos2(row.left() + 8.0, y + 8.0), vec2(48.0, 48.0));
                    self.paint_library_art(ui, p, snap, art, entry, 8.0, resp.hovered());
                    let text_x = art.right() + 16.0;
                    let text_w = (row.right() - text_x - 40.0).max(60.0);
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(text_x, y + 13.0), vec2(text_w, 20.0)),
                        entry.title(),
                        fonts::body(16.0),
                        ui::c(self.theme.text),
                    );
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(text_x, y + 34.0), vec2(text_w, 18.0)),
                        &entry.subtitle(snap),
                        fonts::body(15.0),
                        ui::c(self.theme.text_2),
                    );
                    let more = Rect::from_center_size(
                        pos2(row.right() - 26.0, row.center().y),
                        vec2(28.0, 28.0),
                    );
                    let mresp = ui
                        .interact(
                            more,
                            egui::Id::new(("lib-row-more", entry.key())),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    ui::icon_center(
                        p,
                        more,
                        egui_phosphor::regular::DOTS_THREE,
                        18.0,
                        if mresp.hovered() {
                            ui::c(self.theme.text)
                        } else {
                            ui::c(self.theme.text_2)
                        },
                    );
                    if resp.clicked() {
                        let action = self.entry_open_action(entry);
                        self.apply_action(action);
                    }
                    let menu_pos = if mresp.clicked() {
                        Some(more.left_bottom())
                    } else if resp.secondary_clicked() {
                        resp.interact_pointer_pos()
                    } else {
                        None
                    };
                    if let Some(pos) = menu_pos {
                        let items = self.entry_menu(snap, entry);
                        if !items.is_empty() {
                            self.open_context_menu(pos, items, now);
                        }
                    }
                }
            }
        }

        let mut sc = std::mem::take(&mut self.library_scroll);
        ui::overlay_scrollbar(
            ui,
            painter,
            viewport,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.library_scroll = sc;
    }

    fn paint_library_art(
        &mut self,
        ui: &egui::Ui,
        p: &egui::Painter,
        _snap: &Snapshot,
        art: Rect,
        entry: &LibEntry,
        radius: f32,
        hovered: bool,
    ) {
        let ctx = ui.ctx().clone();
        match entry {
            LibEntry::Liked(_) => {
                let url = crate::assets::likes_cover();
                if let Some(tex) = self.covers.get(&ctx, &url) {
                    ui::paint_cover_tex(p, art, radius, &tex);
                } else {
                    ui::blend_rect(
                        p,
                        art,
                        radius,
                        ui::c(self.theme.accent),
                        ui::c(self.theme.red),
                    );
                    ui::icon_fill(
                        p,
                        art,
                        egui_phosphor::fill::HEART,
                        art.height() * 0.3,
                        ui::white(235),
                    );
                }
            }
            LibEntry::Local => {
                let url = crate::assets::local_files_cover();
                if let Some(tex) = self.covers.get(&ctx, &url) {
                    ui::paint_cover_tex(p, art, radius, &tex);
                } else {
                    p.rect_filled(art, ui::corner(radius), ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        art,
                        egui_phosphor::regular::FOLDER,
                        art.height() * 0.3,
                        ui::c(self.theme.text_2),
                    );
                }
            }
            LibEntry::Playlist(pl) => {
                if let Some(tex) = self.covers.get(&ctx, &pl.cover) {
                    ui::paint_cover_tex(p, art, radius, &tex);
                } else {
                    p.rect_filled(art, ui::corner(radius), ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        art,
                        egui_phosphor::regular::PLAYLIST,
                        art.height() * 0.3,
                        ui::c(self.theme.text_3),
                    );
                }
            }
            LibEntry::Album(al) => {
                if let Some(tex) = self.covers.get(&ctx, &al.cover) {
                    ui::paint_cover_tex(p, art, radius, &tex);
                } else {
                    p.rect_filled(art, ui::corner(radius), ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        art,
                        egui_phosphor::regular::DISC,
                        art.height() * 0.3,
                        ui::c(self.theme.text_3),
                    );
                }
            }
            LibEntry::Artist(ar) => {
                let r = art.width() / 2.0;
                if let Some(tex) = self.covers.get(&ctx, &ar.avatar) {
                    ui::paint_cover_tex(p, art, r, &tex);
                } else if let Some(tex) = self.covers.get(&ctx, &ar.cover) {
                    ui::paint_cover_tex(p, art, r, &tex);
                } else {
                    p.circle_filled(art.center(), r, ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        art,
                        egui_phosphor::regular::USER,
                        art.height() * 0.3,
                        ui::c(self.theme.text_3),
                    );
                }
            }
            LibEntry::Show(show) => {
                if let Some(tex) = self.covers.get(&ctx, &show.cover) {
                    ui::paint_cover_tex(p, art, radius, &tex);
                } else {
                    p.rect_filled(art, ui::corner(radius), ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        art,
                        egui_phosphor::regular::MICROPHONE,
                        art.height() * 0.3,
                        ui::c(self.theme.text_3),
                    );
                }
            }
            LibEntry::Audiobook(book) => {
                if let Some(tex) = self.covers.get(&ctx, &book.cover) {
                    ui::paint_cover_tex(p, art, radius, &tex);
                } else {
                    p.rect_filled(art, ui::corner(radius), ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        art,
                        egui_phosphor::regular::BOOK_OPEN,
                        art.height() * 0.3,
                        ui::c(self.theme.text_3),
                    );
                }
            }
        }
        if hovered {
            if matches!(entry, LibEntry::Artist(_)) {
                p.circle_filled(art.center(), art.width() / 2.0, ui::white(22));
            } else {
                p.rect_filled(art, ui::corner(radius), ui::white(24));
            }
        }
        // Pinned badge on playlists.
        if let LibEntry::Playlist(pl) = entry {
            if self.settings.pinned.contains(&pl.id) {
                let pin = Rect::from_center_size(
                    pos2(art.right() - 12.0, art.top() + 12.0),
                    vec2(20.0, 20.0),
                );
                p.circle_filled(pin.center(), 10.0, ui::c(self.theme.text));
                ui::icon_fill(
                    p,
                    pin,
                    egui_phosphor::fill::PUSH_PIN,
                    11.0,
                    ui::c(self.theme.bg),
                );
            }
        }
    }

    fn paint_library_skeleton(&self, painter: &egui::Painter, page: Rect, now: f64) {
        let base = ui::c(self.theme.panel);
        // Opaque clean surface: no old grid, controls, or text can show through.
        painter.rect_filled(page, egui::CornerRadius::ZERO, ui::c(self.theme.surface));
        let left = page.left() + 24.0;
        let top = page.top() + 24.0;
        let width = (page.width() - 48.0).max(120.0);
        ui::spinner(
            painter,
            pos2(left + 8.0, top + 14.0),
            7.0,
            1.8,
            ui::c(self.theme.accent_text),
            (now * 0.9) as f32,
        );
        ui::text_left(
            painter,
            Rect::from_min_size(pos2(left + 24.0, top), vec2(width - 32.0, 28.0)),
            "Loading your library…",
            fonts::body(14.0),
            ui::c(self.theme.text_2),
        );
        let gap = 24.0;
        let cols = library_skeleton_columns(width);
        let card_w = (width - gap * (cols.saturating_sub(1) as f32)) / cols as f32;
        let card_h = card_w + 46.0;
        let grid_top = top + 56.0;
        let rows =
            (((page.bottom() - 24.0 - grid_top + gap) / (card_h + gap)).floor() as usize).max(1);
        for i in 0..cols * rows.min(3) {
            let col = i % cols;
            let row = i / cols;
            let x = left + col as f32 * (card_w + gap);
            let y = grid_top + row as f32 * (card_h + gap);
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(x, y), vec2(card_w, card_w)),
                8.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(x, y + card_w + 8.0), vec2(card_w * 0.72, 14.0)),
                4.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(x, y + card_w + 28.0), vec2(card_w * 0.48, 12.0)),
                4.0,
                base,
                now,
            );
        }
    }

    fn paint_library_empty(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        page: Rect,
        left: f32,
        width: f32,
    ) {
        let center_x = left + width / 2.0;
        let center_y = page.top() + 220.0;
        let query = self.library_query.trim().to_string();
        let has_query = !query.is_empty();
        let tab = self.library_tab;
        let title = if has_query {
            format!("No results for \"{query}\"")
        } else {
            match tab {
                LibraryTab::Albums => "No saved albums".into(),
                LibraryTab::Artists => "No followed artists".into(),
                LibraryTab::Shows => "No saved shows".into(),
                LibraryTab::Audiobooks => "No saved audiobooks".into(),
                _ => "Your library is empty".into(),
            }
        };
        let desc = if has_query {
            "Try a different search."
        } else {
            match tab {
                LibraryTab::Albums => "Save albums to find them here.",
                LibraryTab::Artists => "Follow artists to find them here.",
                LibraryTab::Shows => "Save podcasts to find them here.",
                LibraryTab::Audiobooks => "Save audiobooks to find them here.",
                _ => "Create a playlist or save music from Spotify.",
            }
        };
        let icon = Rect::from_center_size(pos2(center_x, center_y), vec2(56.0, 56.0));
        p.circle_filled(icon.center(), 28.0, ui::c(self.theme.elevated));
        ui::icon_center(
            p,
            icon,
            if has_query {
                egui_phosphor::regular::MAGNIFYING_GLASS
            } else {
                egui_phosphor::regular::BOOKS
            },
            24.0,
            ui::c(self.theme.text_2),
        );
        p.text(
            pos2(center_x, center_y + 44.0),
            egui::Align2::CENTER_CENTER,
            &title,
            fonts::semibold(19.0),
            ui::c(self.theme.text),
        );
        p.text(
            pos2(center_x, center_y + 68.0),
            egui::Align2::CENTER_CENTER,
            desc,
            fonts::body(13.0),
            ui::c(self.theme.text_3),
        );
        let btn = Rect::from_center_size(pos2(center_x, center_y + 108.0), vec2(146.0, 36.0));
        let resp = ui.interact(btn, egui::Id::new("lib-empty-action"), Sense::click());
        if has_query {
            p.rect_filled(btn, ui::corner(8.0), ui::c(self.theme.fill));
            ui::text_center(
                p,
                btn,
                "Clear search",
                fonts::body(13.0),
                ui::c(self.theme.text),
            );
            if resp.clicked() {
                self.library_query.clear();
            }
        } else if matches!(
            tab,
            LibraryTab::Albums | LibraryTab::Artists | LibraryTab::Shows | LibraryTab::Audiobooks
        ) {
            p.rect_filled(btn, ui::corner(8.0), ui::c(self.theme.accent));
            ui::text_center(
                p,
                btn,
                match tab {
                    LibraryTab::Albums => "Find albums",
                    LibraryTab::Artists => "Find artists",
                    LibraryTab::Shows => "Find shows",
                    LibraryTab::Audiobooks => "Find audiobooks",
                    _ => "Find",
                },
                fonts::body(13.0),
                ui::c(self.theme.btn_text),
            );
            if resp.clicked() {
                match tab {
                    LibraryTab::Shows => self.search_filter = SearchFilter::Shows,
                    LibraryTab::Audiobooks => self.search_filter = SearchFilter::Audiobooks,
                    _ => {}
                }
                self.open_search(self.now);
            }
        } else {
            p.rect_filled(btn, ui::corner(8.0), ui::c(self.theme.accent));
            ui::icon_center(
                p,
                Rect::from_min_size(pos2(btn.left() + 14.0, btn.top()), vec2(16.0, 36.0)),
                egui_phosphor::regular::PLUS,
                15.0,
                ui::c(self.theme.btn_text),
            );
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(btn.left() + 36.0, btn.top()),
                    vec2(btn.width() - 40.0, 36.0),
                ),
                "Create playlist",
                fonts::body(13.0),
                ui::c(self.theme.btn_text),
            );
            if resp.clicked() {
                self.apply_action(Action::OpenDialog(DialogKind::CreatePlaylist {
                    tracks: vec![],
                }));
            }
        }
    }

    fn open_library_sort_menu(&mut self, pos: egui::Pos2, items_in: Vec<MenuItem>) {
        // Replace generic items with concrete actions by mapping labels back to sort modes.
        let mut items = Vec::new();
        for item in items_in {
            let mode = SortMode::ALL
                .iter()
                .find(|m| m.label() == item.label)
                .copied()
                .unwrap_or(SortMode::Default);
            let mi = MenuItem::new(
                &item.label,
                &item.label,
                if self.library_sort == mode {
                    egui_phosphor::regular::CHECK
                } else {
                    egui_phosphor::regular::SORT_ASCENDING
                },
                Action::SetSort {
                    library: true,
                    mode,
                },
            );
            items.push(mi);
        }
        self.open_context_menu(pos, items, self.now);
    }

    fn library_count(&self, snap: &Snapshot, tab: LibraryTab) -> usize {
        let lib = &snap.library;
        match tab {
            LibraryTab::All => {
                lib.playlists.len()
                    + lib.albums.len()
                    + lib.artists.len()
                    + snap.saved_shows.len()
                    + snap.saved_audiobooks.len()
                    + 1
                    + usize::from(lib.local_files.is_some())
            }
            LibraryTab::Playlists => lib.playlists.len() + 1,
            LibraryTab::Albums => lib.albums.len(),
            LibraryTab::Artists => lib.artists.len(),
            LibraryTab::Shows => snap.saved_shows.len(),
            LibraryTab::Audiobooks => snap.saved_audiobooks.len(),
        }
    }

    fn library_entries(&self, snap: &Snapshot) -> Vec<LibEntry> {
        let lib: &LibraryData = &snap.library;
        let q = self.library_query.trim().to_lowercase();
        let matches = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        let mut out: Vec<LibEntry> = Vec::new();
        let include_playlists = matches!(self.library_tab, LibraryTab::All | LibraryTab::Playlists);
        let include_albums = matches!(self.library_tab, LibraryTab::All | LibraryTab::Albums);
        let include_artists = matches!(self.library_tab, LibraryTab::All | LibraryTab::Artists);
        if include_playlists {
            if matches("liked songs") {
                out.push(LibEntry::Liked(lib.liked.clone()));
            }
            if lib.local_files.is_some()
                && matches("local files")
                && self.library_tab == LibraryTab::All
            {
                out.push(LibEntry::Local);
            }
        }
        let mut playlists: Vec<&Playlist> = lib.playlists.iter().collect();
        if include_playlists {
            playlists.sort_by_key(|p| {
                (
                    !self.settings.pinned.contains(&p.id),
                    match self.library_sort {
                        SortMode::Title => p.name.to_lowercase(),
                        _ => String::new(),
                    },
                )
            });
            if self.library_sort == SortMode::Title {
                playlists.sort_by(|a, b| {
                    let pa = self.settings.pinned.contains(&a.id);
                    let pb = self.settings.pinned.contains(&b.id);
                    pb.cmp(&pa)
                        .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
            }
            for p in playlists {
                if matches(&p.name) || matches(&p.owner.name) {
                    out.push(LibEntry::Playlist(p.clone()));
                }
            }
        }
        if include_albums {
            let mut albums: Vec<&Album> = lib.albums.iter().filter(|a| matches(&a.name)).collect();
            match self.library_sort {
                SortMode::Title => albums.sort_by_key(|a| a.name.to_lowercase()),
                SortMode::Creator => albums.sort_by(|a, b| {
                    let an = a
                        .artists
                        .first()
                        .map_or(String::new(), |x| x.name.to_lowercase());
                    let bn = b
                        .artists
                        .first()
                        .map_or(String::new(), |x| x.name.to_lowercase());
                    an.cmp(&bn)
                }),
                _ => {}
            }
            for a in albums {
                out.push(LibEntry::Album(a.clone()));
            }
        }
        if include_artists {
            let mut artists: Vec<&Artist> =
                lib.artists.iter().filter(|a| matches(&a.name)).collect();
            if self.library_sort == SortMode::Title {
                artists.sort_by_key(|a| a.name.to_lowercase());
            }
            for a in artists {
                out.push(LibEntry::Artist(a.clone()));
            }
        }
        if include_playlists && self.library_tab == LibraryTab::Playlists {
            if let Some(lib) = &snap.library.local_files {
                if !lib.is_empty() && matches("local files") {
                    out.push(LibEntry::Local);
                }
            }
        }
        let include_shows = matches!(self.library_tab, LibraryTab::All | LibraryTab::Shows);
        if include_shows {
            for show in &snap.saved_shows {
                if matches(&show.name) || matches(&show.publisher) {
                    out.push(LibEntry::Show(show.clone()));
                }
            }
        }
        let include_books = matches!(self.library_tab, LibraryTab::All | LibraryTab::Audiobooks);
        if include_books {
            for book in &snap.saved_audiobooks {
                let author_match = book.authors.iter().any(|a| matches(a));
                if matches(&book.name) || author_match {
                    out.push(LibEntry::Audiobook(book.clone()));
                }
            }
        }
        out
    }

    fn entry_play_action(&self, snap: &Snapshot, entry: &LibEntry) -> Action {
        let _ = snap;
        match entry {
            LibEntry::Liked(p) => Action::PlayContext(p.uri.clone()),
            LibEntry::Playlist(p) => Action::PlayContext(p.uri.clone()),
            LibEntry::Album(a) => Action::PlayContext(a.uri.clone()),
            LibEntry::Artist(a) => Action::PlayContext(a.uri.clone()),
            LibEntry::Show(s) => Action::PlayContext(s.uri.clone()),
            LibEntry::Audiobook(b) => Action::PlayContext(b.uri.clone()),
            LibEntry::Local => Action::None,
        }
    }

    fn entry_open_action(&self, entry: &LibEntry) -> Action {
        match entry {
            LibEntry::Liked(_) => Action::Navigate(Route::Liked),
            LibEntry::Local => Action::Navigate(Route::LocalFiles),
            LibEntry::Playlist(p) => Action::Navigate(Route::Playlist(p.id.clone())),
            LibEntry::Album(a) => Action::Navigate(Route::Album(a.id.clone())),
            LibEntry::Artist(a) => Action::Navigate(Route::Artist(a.id.clone())),
            LibEntry::Show(s) => Action::Navigate(Route::Show(s.id.clone())),
            LibEntry::Audiobook(b) => Action::Navigate(Route::Audiobook(b.id.clone())),
        }
    }

    fn entry_menu(&self, snap: &Snapshot, entry: &LibEntry) -> Vec<MenuItem> {
        match entry {
            LibEntry::Liked(p) => vec![
                MenuItem::new(
                    "play",
                    "Play",
                    egui_phosphor::regular::PLAY,
                    Action::PlayContext(p.uri.clone()),
                ),
                MenuItem::new(
                    "open",
                    "Open",
                    egui_phosphor::regular::PLAYLIST,
                    Action::Navigate(Route::Liked),
                ),
            ],
            LibEntry::Local => {
                let mut items = vec![MenuItem::new(
                    "open",
                    "Open local files",
                    egui_phosphor::regular::FOLDER,
                    Action::Navigate(Route::LocalFiles),
                )];
                if snap.library.local_files.is_some() {
                    items.push(MenuItem::new(
                        "hide",
                        "Hide from sidebar",
                        egui_phosphor::regular::EYE_SLASH,
                        Action::HideSidebar("local".into()),
                    ));
                }
                items
            }
            LibEntry::Playlist(p) => self.playlist_menu(p),
            LibEntry::Album(a) => self.album_menu(a),
            LibEntry::Artist(a) => self.artist_menu(a),
            LibEntry::Show(s) => self.show_menu(s),
            LibEntry::Audiobook(b) => self.audiobook_menu(b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_skeleton_columns_fit_1440_and_1024() {
        for width in [1224.0_f32, 880.0, 600.0, 200.0] {
            let cols = library_skeleton_columns(width);
            let gap = 24.0;
            let card_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
            assert!(card_w > 100.0, "width={width} cols={cols} card={card_w}");
            assert!(
                gap * (cols as f32 - 1.0) + card_w * cols as f32 <= width + 0.01,
                "skeleton grid overflow at width={width}"
            );
        }
        assert_eq!(library_skeleton_columns(1224.0), 6);
        assert_eq!(library_skeleton_columns(880.0), 4);
    }
}
