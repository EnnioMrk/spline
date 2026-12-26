//! Right-hand side panel with tabs for the Now Playing panel (H3) and Friend
//! Activity (J2). Opens and closes with the same motion as the queue drawer.

use eframe::egui::{self, pos2, vec2, CursorIcon, Rect, Sense};
use spline_core::models::{Concert, FriendActivity, MerchItem, NpvPanel};
use spline_core::theme::ThemeMode;

use crate::app::{
    format_count, format_error_message, format_time, retry_button_enabled, retry_button_label,
    spotify_link, Snapshot, SplineApp,
};
use crate::fonts;
use crate::state::*;
use crate::ui;

impl SplineApp {
    pub fn paint_side(&mut self, ui: &mut egui::Ui, snap: &Snapshot, page: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let t = ui::ease_out_calm(self.side_t);
        if t <= 0.005 {
            return;
        }
        if self.side_open && !self.side_was_open {
            self.side_scroll.offset = 0.0;
            self.side_scroll.vel = 0.0;
        }
        self.side_was_open = self.side_open;
        let width = if page.width() < 700.0 {
            340.0_f32.min(page.width() - 20.0)
        } else {
            380.0
        };
        let slide = (1.0 - t) * 386.0;
        let drawer = Rect::from_min_size(
            pos2(page.right() - width + slide, page.top()),
            vec2(width, page.height()),
        );
        let painter = ui.painter().clone();
        let p = &painter.with_clip_rect(Rect::from_min_max(
            page.min,
            pos2(page.right() + 6.0, page.bottom()),
        ));
        p.rect_filled(
            Rect::from_min_size(
                pos2(drawer.left() - 1.0, drawer.top() + 12.0),
                vec2(1.0, drawer.height() - 24.0),
            ),
            egui::CornerRadius::ZERO,
            ui::scale_alpha(ui::c(self.theme.border), t),
        );

        // Header with two tabs and close button.
        let head = Rect::from_min_size(
            drawer.min + vec2(12.0, 10.0),
            vec2(drawer.width() - 24.0, 44.0),
        );
        let mut tx = head.left();
        for tab in [SideTab::NowPlaying, SideTab::Friends] {
            let label = tab.label();
            let tw = ui::text_width(ui, label, fonts::body(12.5));
            let tab_w = tw + 38.0;
            let rect = Rect::from_min_size(pos2(tx, head.top() + 6.0), vec2(tab_w, 32.0));
            let active = self.side_tab == tab;
            let resp = ui
                .interact(
                    rect,
                    egui::Id::new(("side-tab", tab.label())),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                rect,
                ui::corner(9.0),
                if active {
                    ui::c(self.theme.fill)
                } else if resp.hovered() {
                    ui::c(self.theme.hover)
                } else {
                    egui::Color32::TRANSPARENT
                },
            );
            if active {
                ui::outline_rect(p, rect, 9.0, ui::c(self.theme.border_strong));
            }
            ui::icon_center(
                p,
                Rect::from_min_size(pos2(rect.left() + 8.0, rect.top()), vec2(16.0, 32.0)),
                tab.icon(),
                14.0,
                if active {
                    ui::c(self.theme.accent_text)
                } else {
                    ui::c(self.theme.text_2)
                },
            );
            ui::text_left(
                p,
                Rect::from_min_size(pos2(rect.left() + 28.0, rect.top()), vec2(tw + 4.0, 32.0)),
                label,
                fonts::body(12.5),
                if active {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_2)
                },
            );
            if resp.clicked() && !active {
                self.side_tab = tab;
                self.side_scroll.offset = 0.0;
                self.side_scroll.vel = 0.0;
                if tab == SideTab::Friends && !self.friends_loaded {
                    self.friends_at = -100.0;
                    self.friends_cache = None;
                }
            }
            tx += tab_w + 6.0;
        }
        let close_rect =
            Rect::from_center_size(pos2(head.right() - 15.0, head.center().y), vec2(30.0, 30.0));
        let cresp = ui
            .interact(close_rect, egui::Id::new("side-close"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if cresp.hovered() {
            p.rect_filled(close_rect, ui::corner(7.0), ui::c(self.theme.hover));
        }
        ui::icon_center(
            p,
            close_rect,
            egui_phosphor::regular::X,
            16.0,
            ui::c(self.theme.text_2),
        );
        if cresp.clicked() {
            self.side_open = false;
        }
        p.rect_filled(
            Rect::from_min_size(
                pos2(drawer.left() + 12.0, head.bottom() + 4.0),
                vec2(drawer.width() - 24.0, 1.0),
            ),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );

        let list = Rect::from_min_max(
            pos2(drawer.left() + 8.0, head.bottom() + 10.0),
            pos2(drawer.right() - 8.0, drawer.bottom() - 8.0),
        );
        if ui.rect_contains_pointer(list) {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.side_scroll.scroll_by(-wheel, now);
            }
        }
        self.side_scroll.step_inertia(self.dt);
        let mut sc = std::mem::take(&mut self.side_scroll);
        let list_painter = painter.with_clip_rect(list);
        let total = match self.side_tab {
            SideTab::NowPlaying => {
                self.paint_now_playing_tab(ui, &list_painter, &painter, list, &mut sc, snap, now)
            }
            SideTab::Friends => self.paint_friends_tab(ui, &list_painter, list, &mut sc, now),
        };
        sc.max = (total - list.height()).max(0.0);
        sc.offset = sc.offset.clamp(0.0, sc.max);
        ui::overlay_scrollbar(
            ui,
            &painter,
            list,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.side_scroll = sc;
        let _ = ctx;
    }

    fn paint_now_playing_tab(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        _raw: &egui::Painter,
        list: Rect,
        sc: &mut ScrollState,
        snap: &Snapshot,
        now: f64,
    ) -> f32 {
        let ctx = ui.ctx().clone();
        let mut y = list.top() + 6.0 - sc.offset;
        let Some(track) = &snap.player.track else {
            self.paint_side_empty(
                p,
                list,
                egui_phosphor::regular::WAVE_SINE,
                "Nothing playing",
                "Start a track to see artist info, credits, tour dates, and merch here.",
            );
            return list.height();
        };
        let track = track.clone();

        // Track header.
        let cover = Rect::from_min_size(pos2(list.left() + 6.0, y), vec2(72.0, 72.0));
        if let Some(tex) = self.covers.get(&ctx, &track.cover) {
            ui::paint_cover_tex(p, cover, 8.0, &tex);
        } else {
            p.rect_filled(cover, ui::corner(8.0), ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                cover,
                egui_phosphor::regular::MUSIC_NOTES,
                26.0,
                ui::c(self.theme.text_3),
            );
        }
        let tx = cover.right() + 12.0;
        let tw = (list.right() - tx - 32.0).max(80.0);
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, y + 6.0), vec2(tw, 20.0)),
            &track.name,
            fonts::semibold(15.0),
            ui::c(self.theme.text),
        );
        let artists = track
            .artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, y + 28.0), vec2(tw, 18.0)),
            &artists,
            fonts::body(13.0),
            ui::c(self.theme.text_2),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, y + 48.0), vec2(tw, 16.0)),
            &track.album.name,
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        // More menu on the track row.
        let more_rect =
            Rect::from_center_size(pos2(list.right() - 14.0, y + 20.0), vec2(28.0, 28.0));
        let mresp = ui
            .interact(more_rect, egui::Id::new("side-track-more"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if mresp.hovered() {
            p.rect_filled(more_rect, ui::corner(7.0), ui::c(self.theme.hover));
        }
        ui::icon_center(
            p,
            more_rect,
            egui_phosphor::regular::DOTS_THREE,
            16.0,
            ui::c(self.theme.text_2),
        );
        if mresp.clicked() {
            let menu = self.track_menu(&track, "side", None);
            self.open_context_menu(
                pos2(more_rect.left() - 130.0, more_rect.bottom() + 2.0),
                menu,
                now,
            );
        }
        y += 86.0;
        p.rect_filled(
            Rect::from_min_size(
                pos2(list.left() + 6.0, y - 6.0),
                vec2(list.width() - 12.0, 1.0),
            ),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );

        let panel = match self.npv_cache.clone() {
            None => {
                ui::spinner(
                    p,
                    pos2(list.center().x, y + 30.0),
                    9.0,
                    1.8,
                    ui::c(self.theme.text_3),
                    (now * 0.9) as f32,
                );
                ui::text_center(
                    p,
                    Rect::from_min_size(pos2(list.left(), y + 52.0), vec2(list.width(), 20.0)),
                    "Loading artist info…",
                    fonts::body(12.5),
                    ui::c(self.theme.text_3),
                );
                return y + 96.0 - list.top() + sc.offset;
            }
            Some(Err(err)) => {
                let rate_hold = self.backend.rate_limit_hold();
                let remaining = self.backend.rate_limit_remaining_secs();
                let display = format_error_message(&err, rate_hold, remaining);
                let retry_label = retry_button_label("Try again", rate_hold, remaining);
                let retry_enabled = retry_button_enabled(rate_hold, remaining);
                ui::icon_center(
                    p,
                    Rect::from_min_size(pos2(list.left() + 8.0, y + 14.0), vec2(18.0, 18.0)),
                    egui_phosphor::regular::WARNING_CIRCLE,
                    16.0,
                    ui::c(self.theme.text_2),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(list.left() + 32.0, y + 14.0),
                        vec2(list.width() - 40.0, 18.0),
                    ),
                    "Could not load the Now Playing panel",
                    fonts::medium(13.0),
                    ui::c(self.theme.text),
                );
                let h = ui::text_wrap(
                    p,
                    pos2(list.left() + 8.0, y + 40.0),
                    list.width() - 16.0,
                    4,
                    &display,
                    fonts::body(12.0),
                    ui::c(self.theme.text_3),
                );
                let bw = (ui::text_width(ui, &retry_label, fonts::body(12.5)) + 32.0)
                    .max(100.0)
                    .min(list.width() - 16.0);
                let btn =
                    Rect::from_min_size(pos2(list.left() + 8.0, y + 48.0 + h), vec2(bw, 30.0));
                let resp = ui.interact(
                    btn,
                    egui::Id::new("npv-retry"),
                    if retry_enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                p.rect_filled(btn, ui::corner(8.0), ui::c(self.theme.fill));
                ui::text_center(
                    p,
                    btn,
                    &retry_label,
                    fonts::body(12.5),
                    if retry_enabled {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if resp.clicked() && retry_enabled {
                    self.apply_action(Action::Retry);
                }
                return y + 98.0 + h - list.top() + sc.offset;
            }
            Some(Ok(panel)) => panel,
        };
        let end_y = self.paint_npv_sections(ui, p, list, y, &track, &panel, snap, now);
        end_y - list.top() + sc.offset + 20.0
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_npv_sections(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        list: Rect,
        mut y: f32,
        track: &spline_core::models::Track,
        panel: &NpvPanel,
        snap: &Snapshot,
        now: f64,
    ) -> f32 {
        let x = list.left() + 6.0;
        let w = list.width() - 12.0;
        let mut pending_action: Option<Action> = None;

        // ----- About the artist -----
        if let Some(artist_panel) = &panel.artist {
            let artist = &artist_panel.artist;
            y += self.side_section_title(p, x, y, w, "About the artist");
            let av = Rect::from_min_size(pos2(x, y), vec2(44.0, 44.0));
            if let Some(tex) = self.covers.get(ui.ctx(), &artist.avatar) {
                ui::paint_cover_tex(p, av, 22.0, &tex);
            } else {
                p.circle_filled(av.center(), 22.0, ui::c(self.theme.elevated));
                ui::icon_center(
                    p,
                    av,
                    egui_phosphor::regular::USER,
                    18.0,
                    ui::c(self.theme.text_3),
                );
            }
            let name_w = (w - 66.0).max(80.0);
            ui::text_left(
                p,
                Rect::from_min_size(pos2(av.right() + 10.0, y + 2.0), vec2(name_w, 20.0)),
                &artist.name,
                fonts::medium(15.0),
                ui::c(self.theme.text),
            );
            let artist_w = ui::text_width(ui, &artist.name, fonts::medium(15.0));
            if artist_panel.verified.unwrap_or(false) && av.right() + 10.0 + artist_w + 24.0 < x + w
            {
                ui::icon_center(
                    p,
                    Rect::from_min_size(
                        pos2(av.right() + 14.0 + artist_w, y + 4.0),
                        vec2(16.0, 16.0),
                    ),
                    egui_phosphor::regular::SEAL_CHECK,
                    14.0,
                    ui::c(self.theme.accent_text),
                );
            }
            ui::text_left(
                p,
                Rect::from_min_size(pos2(av.right() + 10.0, y + 24.0), vec2(name_w, 16.0)),
                "Artist",
                fonts::body(12.0),
                ui::c(self.theme.text_3),
            );
            let open_rect = Rect::from_min_size(pos2(x + w - 54.0, y + 8.0), vec2(54.0, 28.0));
            let oresp = ui
                .interact(open_rect, egui::Id::new("npv-open-artist"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if oresp.hovered() {
                p.rect_filled(open_rect, ui::corner(7.0), ui::c(self.theme.hover));
            }
            ui::text_center(
                p,
                open_rect,
                "Open",
                fonts::body(11.5),
                ui::c(self.theme.accent_text),
            );
            if oresp.clicked() {
                pending_action = Some(Action::Navigate(Route::Artist(artist.id.clone())));
            }
            y += 52.0;

            // Stats rows.
            let mut stats: Vec<(String, String)> = Vec::new();
            if let Some(ml) = artist_panel.monthly_listeners {
                stats.push(("Monthly listeners".into(), format_count(ml)));
            }
            if let Some(f) = artist_panel.followers {
                stats.push(("Followers".into(), format_count(f)));
            }
            if let Some(rank) = artist_panel.world_rank {
                stats.push(("World rank".into(), format!("#{rank}")));
            }
            if !stats.is_empty() {
                let panel_rect =
                    Rect::from_min_size(pos2(x, y), vec2(w, stats.len() as f32 * 26.0 + 10.0));
                p.rect_filled(panel_rect, ui::corner(8.0), ui::c(self.theme.fill_subtle));
                let mut sy = y + 5.0;
                for (label, value) in &stats {
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(x + 10.0, sy), vec2(w * 0.62, 26.0)),
                        label,
                        fonts::body(12.0),
                        ui::c(self.theme.text_3),
                    );
                    ui::text_right(
                        p,
                        Rect::from_min_size(pos2(x + w * 0.6, sy), vec2(w * 0.4 - 10.0, 26.0)),
                        value,
                        fonts::medium(12.5),
                        ui::c(self.theme.text),
                    );
                    sy += 26.0;
                }
                y += panel_rect.height() + 10.0;
            }
            if let Some(bio) = &artist_panel.bio {
                if !bio.is_empty() {
                    let h = ui::text_wrap(
                        p,
                        pos2(x, y),
                        w,
                        5,
                        bio,
                        fonts::body(12.0),
                        ui::c(self.theme.text_2),
                    );
                    y += h + 10.0;
                }
            }
            if !artist_panel.top_cities.is_empty() {
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(x, y), vec2(w, 16.0)),
                    "Top cities",
                    fonts::semibold(11.5),
                    ui::c(self.theme.text_3),
                );
                y += 20.0;
                for city in &artist_panel.top_cities {
                    let label = match &city.country {
                        Some(country) => format!("{}, {country}", city.city),
                        None => city.city.clone(),
                    };
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(x, y), vec2(w * 0.7, 18.0)),
                        &label,
                        fonts::body(12.0),
                        ui::c(self.theme.text_2),
                    );
                    if let Some(l) = city.listeners {
                        ui::text_right(
                            p,
                            Rect::from_min_size(pos2(x + w * 0.6, y), vec2(w * 0.4, 18.0)),
                            &format_count(l),
                            fonts::body(12.0),
                            ui::c(self.theme.text_3),
                        );
                    }
                    y += 20.0;
                }
                y += 6.0;
            }
            // External links as clickable chips.
            if !artist_panel.external_links.is_empty() {
                let mut lx = x;
                let mut row_y = y;
                let mut row_lowest = y;
                for (i, link) in artist_panel.external_links.iter().enumerate() {
                    let label = link.name.to_lowercase();
                    let lw = ui::text_width(ui, &label, fonts::body(11.5)) + 44.0;
                    if lx + lw > x + w {
                        lx = x;
                        row_y += 28.0;
                    }
                    let rect = Rect::from_min_size(pos2(lx, row_y), vec2(lw, 24.0));
                    let resp = ui
                        .interact(
                            rect,
                            egui::Id::new(("npv-link", i, &link.url)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    p.rect_filled(
                        rect,
                        ui::corner(12.0),
                        if resp.hovered() {
                            ui::c(self.theme.fill_hover)
                        } else {
                            ui::c(self.theme.fill)
                        },
                    );
                    ui::outline_rect(p, rect, 12.0, ui::c(self.theme.border));
                    ui::icon_center(
                        p,
                        Rect::from_min_size(pos2(rect.left() + 6.0, rect.top()), vec2(14.0, 24.0)),
                        egui_phosphor::regular::LINK,
                        11.0,
                        ui::c(self.theme.text_2),
                    );
                    ui::text_left(
                        p,
                        Rect::from_min_size(
                            pos2(rect.left() + 22.0, rect.top()),
                            vec2(lw - 26.0, 24.0),
                        ),
                        &label,
                        fonts::body(11.5),
                        ui::c(self.theme.text),
                    );
                    if resp.clicked() {
                        pending_action = Some(Action::OpenLink(link.url.clone()));
                    }
                    row_lowest = row_y;
                    lx += lw + 6.0;
                }
                y = row_lowest + 28.0;
            }
        }
        y += 6.0;

        // ----- Credits -----
        y += self.side_section_title(p, x, y, w, "Credits");
        let total_contrib: usize = panel
            .credits
            .groups
            .iter()
            .map(|g| g.contributors.len())
            .sum();
        if total_contrib == 0 && panel.credits.contributors.is_empty() {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(x, y), vec2(w, 18.0)),
                "No credits are available.",
                fonts::body(12.0),
                ui::c(self.theme.text_3),
            );
            y += 24.0;
        } else {
            let mut shown = 0usize;
            'outer: for group in &panel.credits.groups {
                for c in &group.contributors {
                    if shown >= 4 {
                        break 'outer;
                    }
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(x, y), vec2(w * 0.42, 20.0)),
                        &c.role,
                        fonts::body(11.5),
                        ui::c(self.theme.text_3),
                    );
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(x + w * 0.42, y), vec2(w * 0.58, 20.0)),
                        &c.name,
                        fonts::body(12.0),
                        ui::c(self.theme.text_2),
                    );
                    y += 21.0;
                    shown += 1;
                }
            }
            let btn = Rect::from_min_size(pos2(x, y + 2.0), vec2(136.0, 28.0));
            let resp = ui.interact(btn, egui::Id::new("side-show-credits"), Sense::click());
            if resp.hovered() {
                p.rect_filled(btn, ui::corner(7.0), ui::c(self.theme.fill_hover));
            } else {
                p.rect_filled(btn, ui::corner(7.0), ui::c(self.theme.fill));
            }
            ui::text_center(
                p,
                btn,
                "Show all credits",
                fonts::body(12.0),
                ui::c(self.theme.text),
            );
            if resp.clicked() {
                pending_action = Some(Action::OpenCredits {
                    track_uri: track.uri.clone(),
                    track_name: track.name.clone(),
                });
            }
            y += 38.0;
        }

        // ----- Next in queue -----
        y += self.side_section_title(p, x, y, w, "Next in queue");
        let next: Vec<_> = snap.queue.next.iter().take(5).cloned().collect();
        if next.is_empty() {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(x, y), vec2(w, 18.0)),
                "Nothing is queued next.",
                fonts::body(12.0),
                ui::c(self.theme.text_3),
            );
            y += 26.0;
        } else {
            for (i, item) in next.iter().enumerate() {
                let row = Rect::from_min_size(pos2(x, y), vec2(w, 48.0));
                let resp = ui
                    .interact(
                        row,
                        egui::Id::new(("side-queue", i, &item.queue_id)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    p.rect_filled(row, ui::corner(6.0), ui::c(self.theme.hover));
                }
                let art = Rect::from_min_size(pos2(x + 4.0, y + 6.0), vec2(36.0, 36.0));
                if let Some(tex) = self.covers.get(ui.ctx(), &item.track.cover) {
                    ui::paint_cover_tex(p, art, 6.0, &tex);
                } else {
                    p.rect_filled(art, ui::corner(6.0), ui::c(self.theme.elevated));
                }
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(art.right() + 10.0, y + 6.0), vec2(w - 66.0, 18.0)),
                    &item.track.name,
                    fonts::body(12.5),
                    ui::c(self.theme.text),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(art.right() + 10.0, y + 24.0), vec2(w - 66.0, 16.0)),
                    &item
                        .track
                        .artists
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    fonts::body(11.5),
                    ui::c(self.theme.text_3),
                );
                ui::text_right(
                    p,
                    Rect::from_min_size(pos2(row.right() - 44.0, row.top()), vec2(40.0, 48.0)),
                    &format_time(item.track.duration_ms),
                    fonts::body(11.0),
                    ui::c(self.theme.text_3),
                );
                if resp.clicked() {
                    let ctx = if snap.queue.context_uri.is_empty() {
                        None
                    } else {
                        Some(snap.queue.context_uri.clone())
                    };
                    self.play_context(&item.track.uri, ctx.as_deref());
                }
                y += 50.0;
            }
        }
        y += 4.0;

        // ----- On tour -----
        if !panel.concerts.is_empty() {
            y += self.side_section_title(p, x, y, w, "On tour");
            for (i, concert) in panel.concerts.iter().enumerate() {
                let (ny, action) = self.paint_concert_row(ui, p, x, y, w, i, concert);
                if action.is_some() {
                    pending_action = action;
                }
                y = ny;
            }
            y += 4.0;
        }

        // ----- Merch -----
        if !panel.merch.is_empty() {
            y += self.side_section_title(p, x, y, w, "Merch");
            for (i, item) in panel.merch.iter().enumerate() {
                let (ny, action) = self.paint_merch_row(ui, p, x, y, w, i, item);
                if action.is_some() {
                    pending_action = action;
                }
                y = ny;
            }
            y += 4.0;
        }

        // ----- Related videos / canvas / preview -----
        if !panel.related_videos.is_empty() {
            y += self.side_section_title(p, x, y, w, "Related videos");
            for (i, video) in panel.related_videos.iter().enumerate() {
                let row = Rect::from_min_size(pos2(x, y), vec2(w, 48.0));
                let resp = ui
                    .interact(
                        row,
                        egui::Id::new(("side-video", i, &video.uri)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    p.rect_filled(row, ui::corner(6.0), ui::c(self.theme.hover));
                }
                let thumb = Rect::from_min_size(pos2(x + 4.0, y + 6.0), vec2(56.0, 36.0));
                if let Some(url) = &video.thumbnail {
                    if let Some(tex) = self.covers.get(ui.ctx(), url) {
                        ui::paint_cover_tex(p, thumb, 6.0, &tex);
                    } else {
                        p.rect_filled(thumb, ui::corner(6.0), ui::c(self.theme.elevated));
                    }
                } else {
                    p.rect_filled(thumb, ui::corner(6.0), ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        thumb,
                        egui_phosphor::regular::PLAY_CIRCLE,
                        18.0,
                        ui::c(self.theme.text_3),
                    );
                }
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(thumb.right() + 10.0, y + 6.0), vec2(w - 76.0, 18.0)),
                    &video.title,
                    fonts::body(12.5),
                    ui::c(self.theme.text),
                );
                if let Some(artist) = &video.artist {
                    ui::text_left(
                        p,
                        Rect::from_min_size(
                            pos2(thumb.right() + 10.0, y + 24.0),
                            vec2(w - 76.0, 16.0),
                        ),
                        artist,
                        fonts::body(11.5),
                        ui::c(self.theme.text_3),
                    );
                }
                if resp.clicked() {
                    pending_action = Some(Action::OpenLink(spotify_link(&video.uri)));
                }
                y += 50.0;
            }
            y += 4.0;
        }
        if panel.canvas_url.is_some() || panel.preview_url.is_some() {
            y += self.side_section_title(p, x, y, w, "Extras");
            if let Some(url) = &panel.canvas_url {
                let row = Rect::from_min_size(pos2(x, y), vec2(w, 36.0));
                let resp = ui
                    .interact(row, egui::Id::new("side-canvas"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    p.rect_filled(row, ui::corner(6.0), ui::c(self.theme.hover));
                }
                ui::icon_center(
                    p,
                    Rect::from_min_size(pos2(x + 6.0, y), vec2(18.0, 36.0)),
                    egui_phosphor::regular::CIRCLE,
                    14.0,
                    ui::c(self.theme.accent_text),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(x + 30.0, y), vec2(w - 40.0, 36.0)),
                    "Canvas loop · Open",
                    fonts::body(12.0),
                    ui::c(self.theme.text),
                );
                if resp.clicked() {
                    pending_action = Some(Action::OpenLink(url.clone()));
                }
                y += 38.0;
            }
            if let Some(url) = &panel.preview_url {
                let row = Rect::from_min_size(pos2(x, y), vec2(w, 36.0));
                let resp = ui
                    .interact(row, egui::Id::new("side-preview"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    p.rect_filled(row, ui::corner(6.0), ui::c(self.theme.hover));
                }
                ui::icon_center(
                    p,
                    Rect::from_min_size(pos2(x + 6.0, y), vec2(18.0, 36.0)),
                    egui_phosphor::regular::PLAY,
                    14.0,
                    ui::c(self.theme.accent_text),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(x + 30.0, y), vec2(w - 40.0, 36.0)),
                    "30-second preview · Open",
                    fonts::body(12.0),
                    ui::c(self.theme.text),
                );
                if resp.clicked() {
                    pending_action = Some(Action::OpenLink(url.clone()));
                }
                y += 38.0;
            }
        }
        if let Some(action) = pending_action {
            self.apply_action(action);
        }
        let _ = now;
        y
    }

    fn side_section_title(&self, p: &egui::Painter, x: f32, y: f32, w: f32, title: &str) -> f32 {
        p.rect_filled(
            Rect::from_min_size(pos2(x, y), vec2(w, 1.0)),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(x, y + 8.0), vec2(w, 20.0)),
            title,
            fonts::semibold(13.0),
            ui::c(self.theme.text),
        );
        34.0
    }

    fn paint_concert_row(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        x: f32,
        y: f32,
        w: f32,
        idx: usize,
        concert: &Concert,
    ) -> (f32, Option<Action>) {
        let row = Rect::from_min_size(pos2(x, y), vec2(w, 52.0));
        let resp = ui
            .interact(
                row,
                egui::Id::new(("side-concert", idx, &concert.uri)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() {
            p.rect_filled(row, ui::corner(6.0), ui::c(self.theme.hover));
        }
        ui::icon_center(
            p,
            Rect::from_min_size(pos2(x + 4.0, y), vec2(24.0, 52.0)),
            egui_phosphor::regular::TICKET,
            16.0,
            ui::c(self.theme.accent_text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(x + 32.0, y + 8.0), vec2(w - 40.0, 18.0)),
            &concert.title,
            fonts::body(12.5),
            ui::c(self.theme.text),
        );
        let mut sub = concert.city.clone();
        if let Some(venue) = &concert.venue {
            if !sub.is_empty() {
                sub.push_str(" · ");
            }
            sub.push_str(venue);
        }
        if !concert.date.is_empty() {
            let date = &concert.date[..concert.date.len().min(10)];
            if !sub.is_empty() {
                sub.push_str(" · ");
            }
            sub.push_str(date);
        }
        ui::text_left(
            p,
            Rect::from_min_size(pos2(x + 32.0, y + 27.0), vec2(w - 40.0, 16.0)),
            &sub,
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        let action = if resp.clicked() {
            let target = if concert.uri.is_empty() {
                concert.title.clone()
            } else {
                spotify_link(&concert.uri)
            };
            Some(Action::OpenLink(target))
        } else {
            None
        };
        (y + 54.0, action)
    }

    fn paint_merch_row(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        x: f32,
        y: f32,
        w: f32,
        idx: usize,
        item: &MerchItem,
    ) -> (f32, Option<Action>) {
        let row = Rect::from_min_size(pos2(x, y), vec2(w, 56.0));
        let resp = ui
            .interact(
                row,
                egui::Id::new(("side-merch", idx, &item.name)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() {
            p.rect_filled(row, ui::corner(6.0), ui::c(self.theme.hover));
        }
        let art = Rect::from_min_size(pos2(x + 4.0, y + 6.0), vec2(44.0, 44.0));
        if let Some(url) = &item.image {
            if let Some(tex) = self.covers.get(ui.ctx(), url) {
                ui::paint_cover_tex(p, art, 6.0, &tex);
            } else {
                p.rect_filled(art, ui::corner(6.0), ui::c(self.theme.elevated));
            }
        } else {
            p.rect_filled(art, ui::corner(6.0), ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                art,
                egui_phosphor::regular::T_SHIRT,
                18.0,
                ui::c(self.theme.text_3),
            );
        }
        ui::text_left(
            p,
            Rect::from_min_size(pos2(art.right() + 10.0, y + 10.0), vec2(w - 120.0, 18.0)),
            &item.name,
            fonts::body(12.5),
            ui::c(self.theme.text),
        );
        if let Some(price) = &item.price {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(art.right() + 10.0, y + 29.0), vec2(w - 120.0, 16.0)),
                price,
                fonts::body(11.5),
                ui::c(self.theme.text_3),
            );
        }
        ui::icon_center(
            p,
            Rect::from_min_size(pos2(x + w - 26.0, y), vec2(20.0, 56.0)),
            egui_phosphor::regular::ARROW_SQUARE_OUT,
            14.0,
            ui::c(self.theme.text_3),
        );
        let action = if resp.clicked() {
            item.url.clone().map(Action::OpenLink)
        } else {
            None
        };
        (y + 58.0, action)
    }

    fn paint_side_empty(&self, p: &egui::Painter, list: Rect, icon: &str, title: &str, body: &str) {
        let cx = list.center().x;
        let cy = list.top() + 96.0;
        let icon_rect = Rect::from_center_size(pos2(cx, cy), vec2(56.0, 56.0));
        p.circle_filled(icon_rect.center(), 28.0, ui::c(self.theme.elevated));
        ui::icon_center(p, icon_rect, icon, 24.0, ui::c(self.theme.text_2));
        ui::text_center(
            p,
            Rect::from_center_size(pos2(cx, cy + 48.0), vec2(list.width() - 40.0, 24.0)),
            title,
            fonts::medium(15.0),
            ui::c(self.theme.text),
        );
        ui::wrap_centered(
            p,
            Rect::from_center_size(pos2(cx, cy + 86.0), vec2(list.width() - 60.0, 54.0)),
            body,
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
    }

    fn paint_friends_tab(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        list: Rect,
        sc: &mut ScrollState,
        now: f64,
    ) -> f32 {
        let ctx = ui.ctx().clone();
        let cache = self.friends_cache.clone();
        match cache {
            None => {
                ui::spinner(
                    p,
                    pos2(list.center().x, list.top() + 70.0),
                    9.0,
                    1.8,
                    ui::c(self.theme.text_3),
                    (now * 0.9) as f32,
                );
                ui::text_center(
                    p,
                    Rect::from_min_size(
                        pos2(list.left(), list.top() + 92.0),
                        vec2(list.width(), 20.0),
                    ),
                    "Loading friend activity…",
                    fonts::body(12.5),
                    ui::c(self.theme.text_3),
                );
                list.height()
            }
            Some(Err(err)) => {
                let rate_hold = self.backend.rate_limit_hold();
                let remaining = self.backend.rate_limit_remaining_secs();
                let display = format_error_message(&err, rate_hold, remaining);
                let retry_label = retry_button_label("Try again", rate_hold, remaining);
                let retry_enabled = retry_button_enabled(rate_hold, remaining);
                ui::icon_center(
                    p,
                    Rect::from_min_size(
                        pos2(list.left() + 10.0, list.top() + 18.0),
                        vec2(20.0, 20.0),
                    ),
                    egui_phosphor::regular::WARNING_CIRCLE,
                    18.0,
                    ui::c(self.theme.text_2),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(list.left() + 36.0, list.top() + 18.0),
                        vec2(list.width() - 44.0, 20.0),
                    ),
                    "Could not load friend activity",
                    fonts::medium(14.0),
                    ui::c(self.theme.text),
                );
                let mut y = list.top() + 48.0;
                let h = ui::text_wrap(
                    p,
                    pos2(list.left() + 10.0, y),
                    list.width() - 20.0,
                    5,
                    &display,
                    fonts::body(12.0),
                    ui::c(self.theme.text_3),
                );
                y += h + 12.0;
                let bw = (ui::text_width(ui, &retry_label, fonts::body(12.5)) + 32.0)
                    .max(96.0)
                    .min(list.width() - 20.0);
                let retry = Rect::from_min_size(pos2(list.left() + 10.0, y), vec2(bw, 30.0));
                let resp = ui.interact(
                    retry,
                    egui::Id::new("friends-retry"),
                    if retry_enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                p.rect_filled(retry, ui::corner(8.0), ui::c(self.theme.fill));
                ui::text_center(
                    p,
                    retry,
                    &retry_label,
                    fonts::body(12.5),
                    if retry_enabled {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if resp.clicked() && retry_enabled {
                    self.apply_action(Action::RefreshFriends);
                }
                y += 42.0;
                ui::text_wrap(
                    p,
                    pos2(list.left() + 10.0, y),
                    list.width() - 20.0,
                    4,
                    "Friend Activity uses Spotify's optional web session. Add your sp_dc cookie in Settings > Account > Advanced account.",
                    fonts::body(11.5),
                    ui::c(self.theme.text_3),
                );
                y + 50.0 - list.top() + sc.offset
            }
            Some(Ok(list_data)) => {
                if list_data.is_empty() {
                    let cx = list.center().x;
                    let cy = list.top() + 86.0;
                    let icon_rect = Rect::from_center_size(pos2(cx, cy), vec2(56.0, 56.0));
                    p.circle_filled(icon_rect.center(), 28.0, ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        icon_rect,
                        egui_phosphor::regular::USERS,
                        24.0,
                        ui::c(self.theme.text_2),
                    );
                    ui::text_center(
                        p,
                        Rect::from_center_size(
                            pos2(cx, cy + 48.0),
                            vec2(list.width() - 40.0, 24.0),
                        ),
                        "No friend activity",
                        fonts::medium(15.0),
                        ui::c(self.theme.text),
                    );
                    ui::wrap_centered(
                        p,
                        Rect::from_center_size(pos2(cx, cy + 88.0), vec2(list.width() - 60.0, 62.0)),
                        "Friend Activity needs a signed-in Spotify web session. Add your optional sp_dc cookie in Settings > Account > Advanced account.",
                        fonts::body(12.0),
                        ui::c(self.theme.text_3),
                    );
                    let btn = Rect::from_center_size(pos2(cx, cy + 146.0), vec2(178.0, 32.0));
                    let resp =
                        ui.interact(btn, egui::Id::new("friends-open-account"), Sense::click());
                    p.rect_filled(btn, ui::corner(8.0), ui::c(self.theme.fill));
                    ui::outline_rect(p, btn, 8.0, ui::c(self.theme.border_strong));
                    ui::text_center(
                        p,
                        btn,
                        "Open Advanced account",
                        fonts::body(12.5),
                        ui::c(self.theme.text),
                    );
                    if resp.clicked() {
                        self.side_open = false;
                        self.open_settings(now);
                        self.settings_tab = SettingsTab::Account;
                        self.settings_scroll = 330.0;
                    }
                    return list.height();
                }
                let mut y = list.top() + 2.0 - sc.offset;
                let x = list.left() + 4.0;
                let w = list.width() - 8.0;
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(x, y), vec2(w - 110.0, 26.0)),
                    &format!(
                        "{} {} listening",
                        list_data.len(),
                        if list_data.len() == 1 {
                            "friend"
                        } else {
                            "friends"
                        }
                    ),
                    fonts::body(12.0),
                    ui::c(self.theme.text_3),
                );
                let refresh = Rect::from_min_size(pos2(x + w - 96.0, y - 1.0), vec2(96.0, 28.0));
                let rresp = ui.interact(refresh, egui::Id::new("friends-refresh"), Sense::click());
                if rresp.hovered() {
                    p.rect_filled(refresh, ui::corner(6.0), ui::c(self.theme.hover));
                }
                ui::icon_center(
                    p,
                    Rect::from_min_size(refresh.min, vec2(24.0, 28.0)),
                    egui_phosphor::regular::ARROWS_CLOCKWISE,
                    13.0,
                    ui::c(self.theme.text_2),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(refresh.left() + 22.0, refresh.top()),
                        vec2(70.0, 28.0),
                    ),
                    "Refresh",
                    fonts::body(11.5),
                    ui::c(self.theme.text_2),
                );
                if rresp.clicked() {
                    self.apply_action(Action::RefreshFriends);
                }
                y += 32.0;
                let mut action: Option<Action> = None;
                for (idx, friend) in list_data.iter().enumerate() {
                    let row = Rect::from_min_size(
                        pos2(list.left() + 4.0, y),
                        vec2(list.width() - 8.0, 82.0),
                    );
                    if let Some(act) = self.paint_friend_row(ui, p, row, idx, friend, &ctx) {
                        action = Some(act);
                    }
                    y += 86.0;
                }
                if let Some(act) = action {
                    self.apply_action(act);
                }
                y - list.top() + sc.offset + 12.0
            }
        }
    }

    fn paint_friend_row(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        row: Rect,
        idx: usize,
        friend: &FriendActivity,
        ctx: &egui::Context,
    ) -> Option<Action> {
        p.rect_filled(row, ui::corner(10.0), ui::c(self.theme.fill_subtle));
        if let std::collections::btree_map::Entry::Vacant(entry) =
            self.friend_hidden.entry(friend.username.clone())
        {
            if let Ok(st) = self.backend.friend_hidden_state(&friend.username) {
                entry.insert(st);
            }
        }
        let av = Rect::from_min_size(pos2(row.left() + 10.0, row.top() + 10.0), vec2(44.0, 44.0));
        if let Some(tex) = self.covers.get(ctx, &friend.avatar) {
            ui::paint_cover_tex(p, av, 22.0, &tex);
        } else {
            p.circle_filled(av.center(), 22.0, ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                av,
                egui_phosphor::regular::USER,
                18.0,
                ui::c(self.theme.text_3),
            );
        }
        if friend.is_playing {
            let dot = pos2(av.right() - 3.0, av.bottom() - 3.0);
            p.circle_filled(dot, 7.0, ui::c(self.theme.bg));
            p.circle_filled(dot, 5.0, egui::Color32::from_rgb(0x1e, 0xd7, 0x60));
        }
        let tx = av.right() + 10.0;
        let text_w = (row.right() - tx - 58.0).max(80.0);
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, row.top() + 8.0), vec2(text_w, 18.0)),
            &friend.user_name,
            fonts::medium(13.0),
            ui::c(self.theme.text),
        );
        let ago = relative_ago(friend.timestamp_ms);
        ui::text_right(
            p,
            Rect::from_min_size(pos2(row.right() - 78.0, row.top() + 8.0), vec2(34.0, 18.0)),
            &ago,
            fonts::body(10.5),
            ui::c(self.theme.text_3),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, row.top() + 28.0), vec2(text_w, 18.0)),
            &friend.track_name,
            fonts::body(12.5),
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, row.top() + 46.0), vec2(text_w, 16.0)),
            &friend.artist_name,
            fonts::body(11.5),
            ui::c(self.theme.text_2),
        );
        let mut context_line = String::new();
        if let Some(ctx_name) = &friend.context_name {
            if !ctx_name.is_empty() {
                context_line.push_str(ctx_name);
            }
        }
        if friend.is_playing {
            if !context_line.is_empty() {
                context_line.push_str(" · ");
            }
            context_line.push_str("Playing");
        } else if !context_line.is_empty() {
            context_line.push_str(" · Paused");
        }
        if !context_line.is_empty() {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(tx, row.top() + 62.0), vec2(text_w, 14.0)),
                &context_line,
                fonts::body(10.5),
                ui::c(self.theme.text_3),
            );
        }
        let more =
            Rect::from_center_size(pos2(row.right() - 16.0, row.center().y), vec2(28.0, 28.0));
        let mresp = ui
            .interact(
                more,
                egui::Id::new(("friend-more", idx, &friend.username)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if mresp.hovered() {
            p.rect_filled(more, ui::corner(6.0), ui::c(self.theme.hover));
        }
        ui::icon_center(
            p,
            more,
            egui_phosphor::regular::DOTS_THREE_VERTICAL,
            16.0,
            ui::c(self.theme.text_2),
        );
        if mresp.clicked() {
            let cached = self.friend_hidden.get(&friend.username).cloned();
            let state = cached.or_else(|| self.backend.friend_hidden_state(&friend.username).ok());
            if let Some(st) = &state {
                self.friend_hidden
                    .insert(friend.username.clone(), st.clone());
            }
            let hidden = state
                .as_ref()
                .is_some_and(|s| s.hidden || s.can_unhide || s.state.contains("HIDDEN"));
            let hide = !hidden;
            let label = if hide {
                format!("Hide my activity from {}", friend.user_name)
            } else {
                format!("Show my activity to {}", friend.user_name)
            };
            let items = vec![
                MenuItem::new(
                    "friend-hide",
                    &label,
                    if hide {
                        egui_phosphor::regular::EYE_SLASH
                    } else {
                        egui_phosphor::regular::EYE
                    },
                    Action::FriendSetHidden {
                        username: friend.username.clone(),
                        hide,
                    },
                ),
                MenuItem::new(
                    "friend-profile",
                    "Open profile",
                    egui_phosphor::regular::USER,
                    Action::OpenUserProfile(friend.username.clone()),
                )
                .sep(),
            ];
            self.open_context_menu(
                pos2(more.left() - 170.0, more.bottom() + 2.0),
                items,
                self.now,
            );
        }
        let _ = ui;
        None
    }
}

fn relative_ago_at(timestamp_ms: u64, now_ms: u64) -> String {
    let diff = now_ms.saturating_sub(timestamp_ms) / 1000;
    if diff < 60 {
        "now".into()
    } else if diff < 3600 {
        format!("{}m", diff / 60)
    } else if diff < 86_400 {
        format!("{}h", diff / 3600)
    } else {
        format!("{}d", diff / 86_400)
    }
}

fn relative_ago(timestamp_ms: u64) -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    relative_ago_at(timestamp_ms, now_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_ago_formats_friend_timestamps() {
        let now = 1_700_000_000_000u64;
        assert_eq!(relative_ago_at(now - 5_000, now), "now");
        assert_eq!(relative_ago_at(now - 120_000, now), "2m");
        assert_eq!(relative_ago_at(now - 3_600_000 * 3, now), "3h");
        assert_eq!(relative_ago_at(now - 86_400_000 * 2, now), "2d");
        assert_eq!(relative_ago_at(now, now), "now");
    }
}
