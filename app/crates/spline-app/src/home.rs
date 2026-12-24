//! Home scene: greeting hero with prism ribbons, hint bubble, Daily Mix
//! mosaic cards, and horizontal shelves.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense, Stroke};
use spline_core::models::HomeData;
use spline_core::theme::ThemeMode;

use crate::app::{
    format_error_message, home_screen_state, retry_button_label, HomeScreenState, Snapshot,
    SplineApp,
};
use crate::effects::{RibbonCallback, RibbonPalette};
use crate::fonts;
use crate::state::*;
use crate::ui;

impl SplineApp {
    pub fn paint_home(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        snap: &Snapshot,
        now: f64,
        entry: f32,
        slide: f32,
    ) {
        let bg = painter.with_clip_rect(page);

        // Accent-colored blend backdrop made from the bundled mask shape,
        // faded out toward the bottom like the reference hero backdrop.
        let blend_url = crate::assets::blend_backdrop();
        let ctx = ui.ctx().clone();
        let mut drew_backdrop = false;
        if let Some(tex) = self.covers.get(&ctx, &blend_url) {
            let h = (page.width() / crate::assets::BLEND_BACKDROP_ASPECT).min(page.height());
            let base = Rect::from_min_size(pos2(page.left(), page.top()), vec2(page.width(), h));
            let rect = base.expand2(vec2(base.width() * 0.03, base.height() * 0.03));
            let acc = self.theme.accent;
            let peak = if self.theme_mode == ThemeMode::Light {
                0.16
            } else {
                0.34
            };
            let (top_a, mid_a, bot_a) = (peak * 0.95, peak * 0.72, 0.0);
            let col = |a: f32| {
                Color32::from_rgba_unmultiplied(
                    acc.r,
                    acc.g,
                    acc.b,
                    (a.clamp(0.0, 1.0) * 255.0) as u8,
                )
            };
            let uv = |x: f32, y: f32| pos2(x, y);
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let v = |pos: egui::Pos2, uv: egui::Pos2, c: Color32| egui::epaint::Vertex {
                pos,
                uv,
                color: c,
            };
            mesh.vertices = vec![
                v(rect.left_top(), uv(0.0, 0.0), col(top_a)),
                v(rect.right_top(), uv(1.0, 0.0), col(top_a)),
                v(
                    pos2(rect.right(), rect.top() + rect.height() * 0.55),
                    uv(1.0, 0.55),
                    col(mid_a),
                ),
                v(
                    pos2(rect.left(), rect.top() + rect.height() * 0.55),
                    uv(0.0, 0.55),
                    col(mid_a),
                ),
                v(pos2(rect.right(), rect.bottom()), uv(1.0, 1.0), col(bot_a)),
                v(pos2(rect.left(), rect.bottom()), uv(0.0, 1.0), col(bot_a)),
            ];
            mesh.indices = vec![0, 1, 2, 0, 2, 3, 3, 2, 4, 3, 4, 5];
            bg.add(egui::Shape::mesh(mesh));
            drew_backdrop = true;
        }
        if !drew_backdrop {
            let glow_col = ui::c(self.theme.accent);
            ui::radial_glow(
                &bg,
                pos2(page.left() + page.width() * 0.74, page.top() + 20.0),
                page.width() * 0.42,
                ui::scale_alpha(
                    glow_col,
                    if self.theme_mode == ThemeMode::Light {
                        0.12
                    } else {
                        0.34
                    },
                ),
            );
        }

        match home_screen_state(self.state_override.as_deref(), &snap.home) {
            HomeScreenState::Loading => {
                self.paint_home_skeleton(ui, &bg, page, now);
                return;
            }
            HomeScreenState::Error(msg) => {
                self.paint_home_error(
                    ui,
                    &bg,
                    page,
                    &msg,
                    snap.rate_limit_hold,
                    snap.rate_limit_remaining_secs,
                );
                return;
            }
            HomeScreenState::Empty => {
                self.paint_home_empty(ui, &bg, page);
                return;
            }
            HomeScreenState::Content => {}
        }

        let data: Result<HomeData, String> = snap.home.clone();
        let home = match data {
            Ok(h) => h,
            Err(msg) => {
                self.paint_home_error(
                    ui,
                    &bg,
                    page,
                    &msg,
                    snap.rate_limit_hold,
                    snap.rate_limit_remaining_secs,
                );
                return;
            }
        };

        // Scroll handling.
        let viewport = page;
        let scroll_total = self.home_view_content_height(&home, page.width());
        self.home_scroll.max = (scroll_total - viewport.height()).max(0.0);
        self.home_scroll.offset = self.home_scroll.offset.clamp(0.0, self.home_scroll.max);
        self.home_scroll.step_inertia(self.dt);
        let hovered = ui.rect_contains_pointer(viewport);
        if hovered && (self.context_menu.is_none()) {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.home_scroll.scroll_by(-wheel, now);
            }
        }
        let off = self.home_scroll.offset - slide * 2.0;
        let clip = bg.with_clip_rect(Rect::from_min_size(viewport.min, viewport.size()));
        let p = &clip;

        // Hero area: inner padding 10, hero padding 24 top / 14 bottom.
        let hero_box_top = page.top() + 10.0 - off;
        let inner_left = page.left();
        let hero_x = inner_left + 24.0;
        let title_y = hero_box_top + 24.0;
        let (line1, line2) = ("My", "Blend");
        let title_col = ui::c(self.theme.text);
        let accent_col = ui::c(self.theme.accent_text);
        let (size1, size2) = if page.width() <= 820.0 {
            (34.0, 52.0)
        } else if page.width() <= 1100.0 {
            (42.0, 64.0)
        } else {
            (50.0, 80.0)
        };
        let line1_h = size1 * 0.93;
        let line2_h = size2 * 0.93;
        let hero_h: f32 = 24.0 + line1_h + line2_h + 20.0 + 32.0 + 14.0;

        // Ribbons visual: absolute right 24, full hero height, aspect 1.85.
        let visual_h: f32 = hero_h;
        let visual_w: f32 = (visual_h * 1.85).min(page.width() * 0.56);
        let visual = Rect::from_min_size(
            pos2(page.right() - 24.0 - visual_w, hero_box_top),
            vec2(visual_w, visual_h),
        );
        let visual_resp = ui.interact(visual, egui::Id::new("home-ribbons"), Sense::click());
        if visual_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if self.effects_ready {
            let time = if self.reduced() { 0.0 } else { now as f32 };
            let palette = RibbonPalette {
                accent: [
                    self.theme.accent.r,
                    self.theme.accent.g,
                    self.theme.accent.b,
                    255,
                ]
                .map(|v| f32::from(v) / 255.0),
                accent_secondary: [self.theme.red.r, self.theme.red.g, self.theme.red.b, 255]
                    .map(|v| f32::from(v) / 255.0),
                base: [0.0, 0.0, 0.0, 0.0],
            };
            // Paint slightly beyond the visual box so the halo fades inside.
            let paint_rect = visual.expand2(vec2(20.0, 10.0));
            let aspect = (paint_rect.width() / paint_rect.height().max(1.0)).max(0.1);
            let energy = if visual_resp.hovered() { 1.2 } else { 1.0 };
            painter.add(eframe::egui_wgpu::Callback::new_paint_callback(
                paint_rect,
                RibbonCallback {
                    time,
                    aspect,
                    intensity: if self.theme_mode == ThemeMode::Dark {
                        1.0
                    } else {
                        0.82
                    } * energy,
                    palette,
                },
            ));
        } else {
            // Painter fallback: six orbiting elliptical ribbons.
            self.paint_ribbon_fallback(p, visual, now, visual_resp.hovered());
        }
        if visual_resp.clicked() {
            let _ = ctx;
            self.apply_action(Action::OpenDialog(DialogKind::BlendSettings));
        }

        p.text(
            pos2(hero_x, title_y),
            egui::Align2::LEFT_TOP,
            line1,
            fonts::display(size1),
            ui::scale_alpha(title_col, 0.2 + 0.8 * entry),
        );
        p.text(
            pos2(hero_x, title_y + line1_h),
            egui::Align2::LEFT_TOP,
            line2,
            fonts::display(size2),
            ui::scale_alpha(accent_col, 0.2 + 0.8 * entry),
        );

        let actions_y = title_y + line1_h + line2_h + 20.0;
        let playing_hero = snap
            .player
            .context
            .as_ref()
            .is_some_and(|c| home.mixes.iter().any(|m| m.uri == c.uri))
            && !snap.player.paused;
        let play_rect = Rect::from_min_size(pos2(hero_x, actions_y), vec2(132.0, 32.0));
        let play_resp = ui
            .interact(play_rect, egui::Id::new("home-hero-play"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let pcol = if play_resp.hovered() {
            ui::c(self.theme.accent).gamma_multiply(0.92)
        } else {
            ui::c(self.theme.accent)
        };
        p.rect_filled(play_rect, ui::corner(9.0), pcol);
        let label_x = if playing_hero { "Pause" } else { "Play" };
        let icon = if playing_hero {
            egui_phosphor::fill::PAUSE
        } else {
            egui_phosphor::fill::PLAY
        };
        ui::icon_fill(
            p,
            Rect::from_min_size(
                pos2(play_rect.left() + 22.0, play_rect.top()),
                vec2(16.0, 32.0),
            ),
            icon,
            15.0,
            ui::c(self.theme.btn_text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(play_rect.left() + 45.0, play_rect.top()),
                vec2(76.0, 32.0),
            ),
            label_x,
            fonts::body(14.0),
            ui::c(self.theme.btn_text),
        );
        if play_resp.clicked() {
            if snap.player.track.is_none() {
                if let Some(m) = home.mixes.first() {
                    self.apply_action(Action::PlayContext(m.uri.clone()));
                }
            } else if playing_hero {
                let r = self.backend.pause();
                let _ = self.act(r, "Could not pause");
            } else if let Some(m) = home.mixes.first() {
                let uri = m.uri.clone();
                self.play_context(&uri, Some(&uri));
            }
        }
        if play_resp.hovered() {
            self.tip(ui, label_x, play_rect);
        }

        let gear_rect =
            Rect::from_min_size(pos2(play_rect.right() + 8.0, actions_y), vec2(52.0, 32.0));
        let gear_resp = ui
            .interact(gear_rect, egui::Id::new("home-hero-gear"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let gear_bg = if self.theme_mode == ThemeMode::Dark {
            if gear_resp.hovered() {
                ui::white(41)
            } else {
                ui::white(26)
            }
        } else if gear_resp.hovered() {
            ui::black(23)
        } else {
            ui::black(13)
        };
        p.rect_filled(gear_rect, ui::corner(9.0), gear_bg);
        ui::icon_center(
            p,
            gear_rect,
            egui_phosphor::regular::SLIDERS,
            18.0,
            ui::c(self.theme.text),
        );
        if gear_resp.clicked() {
            if !self.home_hint_clicked {
                self.home_hint_clicked = true;
            }
            self.apply_action(Action::OpenDialog(DialogKind::BlendSettings));
        }
        if gear_resp.hovered() {
            self.tip(ui, "Blend settings", gear_rect);
        }

        // Hint bubble below the ribbons: anchor at visual bottom - 2px,
        // centered on the visual. Shows `New! Click to configure blend`;
        // after the first click a divider + Hide control appears.
        if home.hint_seen == Some(false) && !self.home_hint_dismissed {
            let main_text = "Click to configure blend";
            let badge_w = ui::text_width(ui, "New!", fonts::medium(13.0));
            let main_tw = ui::text_width(ui, main_text, fonts::medium(13.0));
            let hide_tw = ui::text_width(ui, "Hide", fonts::medium(13.0));
            let mut bubble_w = 12.0 + badge_w + 6.0 + main_tw + 12.0;
            if self.home_hint_clicked {
                bubble_w += 1.0 + 14.0 + hide_tw;
            }
            let bubble = Rect::from_min_size(
                pos2(
                    (visual.center().x - bubble_w / 2.0)
                        .clamp(page.left() + 4.0, page.right() - bubble_w - 4.0),
                    visual.bottom() - 2.0,
                ),
                vec2(bubble_w, 30.0),
            );
            let b_resp = ui.interact(bubble, egui::Id::new("home-hint"), Sense::hover());
            if b_resp.hovered() {
                if self.home_hint_hover_since.is_none() {
                    self.home_hint_hover_since = Some(now);
                }
            } else {
                self.home_hint_hover_since = None;
            }
            p.rect_filled(bubble, ui::corner(8.0), ui::c(self.theme.elevated));
            ui::outline_rect(p, bubble, 8.0, ui::c(self.theme.panel));
            // Little arrow pointing up.
            p.add(egui::Shape::convex_polygon(
                vec![
                    pos2(bubble.center().x - 6.0, bubble.top() + 0.5),
                    pos2(bubble.center().x, bubble.top() - 5.5),
                    pos2(bubble.center().x + 6.0, bubble.top() + 0.5),
                ],
                ui::c(self.theme.elevated),
                Stroke::NONE,
            ));
            let main_w = badge_w + 6.0 + main_tw;
            let main_hit =
                Rect::from_min_size(pos2(bubble.left() + 12.0, bubble.top()), vec2(main_w, 30.0));
            let m_resp = ui
                .interact(main_hit, egui::Id::new("home-hint-main"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(bubble.left() + 12.0, bubble.top()),
                    vec2(badge_w + 2.0, 30.0),
                ),
                "New!",
                fonts::medium(13.0),
                ui::c(self.theme.accent_text),
            );
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(bubble.left() + 12.0 + badge_w + 6.0, bubble.top()),
                    vec2(main_tw + 4.0, 30.0),
                ),
                main_text,
                fonts::medium(13.0),
                ui::c(self.theme.text),
            );
            if self.home_hint_clicked {
                let div_x = bubble.left() + 12.0 + badge_w + 6.0 + main_tw + 7.0;
                p.rect_filled(
                    Rect::from_min_size(pos2(div_x, bubble.center().y - 6.0), vec2(1.0, 12.0)),
                    egui::CornerRadius::ZERO,
                    ui::scale_alpha(ui::c(self.theme.text), 0.15),
                );
                let hide_hit = Rect::from_min_size(
                    pos2(div_x + 1.0 + 7.0, bubble.top()),
                    vec2(hide_tw + 4.0, 30.0),
                );
                let h_resp = ui
                    .interact(hide_hit, egui::Id::new("home-hint-hide"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui::text_left(
                    p,
                    hide_hit,
                    "Hide",
                    fonts::medium(13.0),
                    if h_resp.hovered() {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_2)
                    },
                );
                if h_resp.clicked() {
                    self.home_hint_dismissed = true;
                }
            }
            if m_resp.clicked() {
                self.home_hint_clicked = true;
                self.apply_action(Action::OpenDialog(DialogKind::BlendSettings));
            }
        }

        // Sections: mixes then shelves. Section padding-top is 22px; heading
        // line-height is 1, cards start 22px below the heading.
        let mut section_y = hero_box_top + hero_h + 22.0;
        if !home.mixes.is_empty() {
            let (row_h, _) = self.paint_home_mixes(ui, p, page, snap, &home, section_y, now);
            section_y += row_h + 22.0;
        }
        for shelf in &home.shelves {
            if shelf.items.is_empty() {
                continue;
            }
            let (row_h, _) = self.paint_shelf_row(ui, p, page, snap, shelf, section_y, now);
            section_y += row_h + 22.0;
        }

        // Overlay scrollbar.
        let mut sc = std::mem::take(&mut self.home_scroll);
        ui::overlay_scrollbar(
            ui,
            &bg,
            viewport,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.home_scroll = sc;
    }

    fn paint_ribbon_fallback(&self, painter: &egui::Painter, rect: Rect, now: f64, hovered: bool) {
        let center = rect.center();
        let base = ui::c(self.theme.accent_text);
        let white = Color32::from_rgb(244, 247, 255);
        let lerp = |t: f32| -> Color32 {
            let mix =
                |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
            Color32::from_rgba_unmultiplied(
                mix(base.r(), white.r()),
                mix(base.g(), white.g()),
                mix(base.b(), white.b()),
                255,
            )
        };
        let core_col = lerp(0.58);
        let halo_col = base;
        let scale = if hovered { 1.05 } else { 1.0 };
        let reduced = self.reduced();
        // Two passes: soft halo strokes, then bright thin core strokes.
        for pass in 0..2 {
            for ring in 0..5 {
                let fi = ring as f32;
                let phase = fi * 1.31;
                let speed = if reduced {
                    0.0
                } else {
                    (now * 0.22) as f32 * (0.55 + fi * 0.08)
                };
                let tilt = -0.16 + 0.10 * fi + 0.10 * (phase + speed * 0.6).sin();
                let rx = rect.width() * (0.450 - fi * 0.014) * scale;
                let ry = rect.height() * (0.355 + fi * 0.012) * scale;
                let pts = 72;
                let mut prev: Option<egui::Pos2> = None;
                for i in 0..=pts {
                    let a = (i as f32 / pts as f32) * std::f32::consts::TAU + speed;
                    let wob = 1.0 + 0.045 * (2.0 * a + phase).sin();
                    let ex = rx * wob * a.cos();
                    let ey = ry * wob * a.sin() * (1.0 + 0.08 * (2.0 * a + phase * 1.7).sin());
                    let pos = pos2(
                        center.x + ex * tilt.cos() - ey * tilt.sin(),
                        center.y + ex * tilt.sin() + ey * tilt.cos(),
                    );
                    if let Some(prev) = prev {
                        if pass == 0 {
                            painter.line_segment(
                                [prev, pos],
                                Stroke::new(10.0, ui::scale_alpha(halo_col, 0.05)),
                            );
                        } else {
                            let flow = 0.55
                                + 0.45
                                    * ((a * 2.0 + phase * 2.1 + speed * 2.0).sin() * 0.5 + 0.5)
                                        .powi(2);
                            let width = 2.2 + 1.3 * (0.5 + 0.5 * (phase * 2.0).sin());
                            let alpha = (0.72 + 0.26 * flow).min(0.97);
                            painter.line_segment(
                                [prev, pos],
                                Stroke::new(
                                    width,
                                    ui::scale_alpha(core_col, alpha * (0.95 - fi * 0.06)),
                                ),
                            );
                        }
                    }
                    prev = Some(pos);
                }
            }
        }
    }

    fn paint_home_mixes(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        snap: &Snapshot,
        home: &HomeData,
        y: f32,
        now: f64,
    ) -> (f32, f32) {
        let heading_rect =
            Rect::from_min_size(pos2(page.left() + 24.0, y), vec2(page.width() - 48.0, 34.0));
        ui::text_left_accent(
            painter,
            heading_rect,
            crate::i18n::t(&self.settings.language, "Your Mixes"),
            fonts::heading(34.0),
            ui::c(self.theme.text),
            ui::c(self.theme.accent_text),
        );
        let row_y = y + 34.0 + 22.0;
        let padding = 24.0;
        let card_w = 175.0;
        let gap = 28.0;
        let art_h = card_w;
        let total_w = padding * 2.0
            + home.mixes.len() as f32 * card_w
            + (home.mixes.len().saturating_sub(1)) as f32 * gap;
        let max_off = (total_w - page.width()).max(0.0);
        let key = "home-mixes".to_string();
        let mut scroll = self.shelf_scroll.remove(&key).unwrap_or_default();
        scroll.max = max_off;
        self.home_shelf_interaction(
            ui,
            page,
            &key,
            &mut scroll,
            max_off,
            now,
            y,
            34.0 + 22.0 + card_w + 54.0,
        );
        scroll.step_inertia(self.dt);
        let x_start = page.left() + padding - scroll.offset;
        let mut i = 0usize;
        for (idx, mix) in home.mixes.iter().enumerate() {
            let card = Rect::from_min_size(
                pos2(x_start + idx as f32 * (card_w + gap), row_y),
                vec2(card_w, art_h + 50.0),
            );
            if card.right() < page.left() - 40.0 || card.left() > page.right() + 40.0 {
                continue;
            }
            let art = Rect::from_min_size(card.min, vec2(card_w, art_h));
            let resp = ui
                .interact(art, egui::Id::new(("mix-card", &mix.id)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            self.paint_mix_cover(
                ui,
                painter,
                art,
                snap,
                &mix.id,
                idx + 1,
                &mix.cover,
                resp.hovered(),
                now,
            );
            if resp.hovered() {
                let play_rect = Rect::from_center_size(
                    pos2(art.right() - 34.0, art.bottom() - 34.0),
                    vec2(40.0, 40.0),
                );
                let p_resp = ui.interact(
                    play_rect,
                    egui::Id::new(("mix-play", &mix.id)),
                    Sense::click(),
                );
                ui::circle_play(
                    painter,
                    play_rect.center(),
                    36.0,
                    ui::c(self.theme.accent),
                    ui::c(self.theme.btn_text),
                    true,
                    p_resp.hovered(),
                    false,
                    0.0,
                );
                if p_resp.clicked() {
                    self.apply_action(Action::PlayContext(mix.uri.clone()));
                } else if resp.clicked() {
                    self.apply_action(Action::PlayContext(mix.uri.clone()));
                }
            } else if resp.clicked() {
                self.navigate(Route::Playlist(mix.id.clone()));
            }
            if resp.secondary_clicked() {
                let menu = self.playlist_menu(mix);
                let pos = resp.interact_pointer_pos().unwrap_or(card.center());
                self.open_context_menu(pos, menu, now);
            }
            ui::text_left(
                painter,
                Rect::from_min_size(pos2(card.left(), art.bottom() + 8.0), vec2(card_w, 18.0)),
                &mix.name,
                fonts::medium(14.0),
                ui::c(self.theme.text),
            );
            ui::text_left(
                painter,
                Rect::from_min_size(pos2(card.left(), art.bottom() + 27.0), vec2(card_w, 16.0)),
                &mix.owner.name,
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            i += 1;
        }
        let _ = i;
        self.shelf_scroll.insert(key, scroll);
        (34.0 + 22.0 + art_h + 43.0, 0.0)
    }

    fn paint_mix_cover(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        _snap: &Snapshot,
        mix_id: &str,
        number: usize,
        fallback_cover: &str,
        hovered: bool,
        now: f64,
    ) {
        let ctx = ui.ctx().clone();
        // Daily Mix mosaic built from the real cover art of the mix tracks.
        let mut tiles: Vec<String> = Vec::new();
        if let Ok(details) = self.backend.playlist_get(mix_id) {
            for t in details.track_list.iter().take(4) {
                tiles.push(t.cover.clone());
            }
        }
        let tint = ui::c(self.theme.panel);
        if tiles.is_empty() {
            if let Some(tex) = self.covers.get(&ctx, fallback_cover) {
                ui::paint_cover_tex(painter, rect, 8.0, &tex);
            } else {
                painter.rect_filled(rect, ui::corner(8.0), ui::c(self.theme.elevated));
            }
        } else {
            // Always fill a 2x2 mosaic; repeat covers when the mix has fewer than four tracks.
            let base_tiles = tiles.clone();
            let mut idx = 0usize;
            while tiles.len() < 4 {
                tiles.push(base_tiles[idx % base_tiles.len()].clone());
                idx += 1;
            }
            let half = rect.width() / 2.0;
            for (i, url) in tiles.iter().take(4).enumerate() {
                let tx = rect.left() + (i % 2) as f32 * half;
                let ty = rect.top() + (i / 2) as f32 * half;
                let cell = Rect::from_min_size(pos2(tx, ty), vec2(half + 0.5, half + 0.5));
                let tex = self.covers.get(&ctx, url);
                if let Some(tex) = tex {
                    ui::rounded_image(
                        painter,
                        cell,
                        if i < 2 { 8.0 } else { 0.0 },
                        tex.id(),
                        Color32::WHITE,
                        4,
                    );
                } else {
                    painter.rect_filled(cell, egui::CornerRadius::ZERO, tint);
                }
            }
            painter.rect_filled(rect, ui::corner(8.0), ui::black(48));
        }
        if hovered {
            painter.rect_filled(rect, ui::corner(8.0), ui::white(24));
        }
        // Brand mark top-left and MIX label bottom-left.
        let mark = Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(18.0, 18.0));
        self.paint_brand_mark_small(painter, mark);
        let mix_label = format!("MIX {number}");
        painter.text(
            pos2(rect.left() + 10.0, rect.bottom() - 8.0),
            egui::Align2::LEFT_BOTTOM,
            "MIX",
            fonts::display(40.0),
            ui::white(240),
        );
        painter.text(
            pos2(rect.right() - 10.0, rect.bottom() - 8.0),
            egui::Align2::RIGHT_BOTTOM,
            format!("{number}"),
            fonts::display(42.0),
            ui::white(240),
        );
        let _ = (mix_label, now);
    }

    fn paint_brand_mark_small(&self, painter: &egui::Painter, rect: Rect) {
        let center = rect.center();
        let col = ui::white(230);
        for i in 0..3 {
            let r = 8.0 - i as f32 * 2.2;
            let pts = 14;
            let mut prev = None;
            for k in 0..=pts {
                let a = -0.6 + (k as f32 / pts as f32) * std::f32::consts::TAU * 0.78;
                let pos = pos2(
                    center.x + r * a.cos(),
                    center.y + r * 0.62 * a.sin() - i as f32,
                );
                if let Some(pp) = prev {
                    painter.line_segment([pp, pos], Stroke::new(1.8, col));
                }
                prev = Some(pos);
            }
        }
    }

    fn home_view_content_height(&self, home: &HomeData, _width: f32) -> f32 {
        let mut h = 10.0 + (24.0 + 46.5 + 74.4 + 20.0 + 32.0 + 14.0);
        if !home.mixes.is_empty() {
            h += 22.0 + (34.0 + 22.0 + 175.0 + 43.0) + 22.0;
        }
        for shelf in &home.shelves {
            if shelf.items.is_empty() {
                continue;
            }
            h += 22.0 + (30.0 + 22.0 + 175.0 + 43.0) + 22.0;
        }
        h + 16.0
    }

    fn home_shelf_interaction(
        &mut self,
        ui: &mut egui::Ui,
        page: Rect,
        _key: &str,
        scroll: &mut ScrollState,
        max_off: f32,
        now: f64,
        y: f32,
        h: f32,
    ) {
        let row = Rect::from_min_size(pos2(page.left(), y), vec2(page.width(), h.min(300.0)));
        let resp = ui.interact(
            row,
            egui::Id::new(("home-row", _key)),
            Sense::click_and_drag(),
        );
        if resp.hovered() && max_off > 0.0 {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
            let dx = ui.input(|i| i.smooth_scroll_delta.x);
            let dy = ui.input(|i| i.smooth_scroll_delta.y);
            let delta = if dx.abs() > 0.01 {
                dx
            } else if ui.input(|i| i.modifiers.shift) {
                dy
            } else {
                0.0
            };
            if delta.abs() > 0.01 {
                scroll.scroll_by(-delta, now);
            }
        }
        if resp.dragged() && max_off > 0.0 {
            let dx = resp.drag_delta().x;
            scroll.offset = (scroll.offset - dx).clamp(0.0, max_off);
            scroll.vel = -dx / self.dt.max(0.001) * 0.4;
            scroll.dragging = true;
        } else {
            scroll.dragging = false;
        }
        scroll.max = max_off;
        scroll.clamp();
    }

    fn paint_shelf_row(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        _snap: &Snapshot,
        shelf: &shelf_model::Shelf,
        y: f32,
        now: f64,
    ) -> (f32, f32) {
        let heading_rect =
            Rect::from_min_size(pos2(page.left() + 24.0, y), vec2(page.width() - 48.0, 30.0));
        ui::text_left_accent(
            painter,
            heading_rect,
            &shelf.title,
            fonts::heading(30.0),
            ui::c(self.theme.text),
            ui::c(self.theme.accent_text),
        );
        let row_y = y + 30.0 + 22.0;
        let padding = 24.0;
        let card_w = 175.0;
        let gap = 28.0;
        let total_w = padding * 2.0
            + shelf.items.len() as f32 * card_w
            + (shelf.items.len().saturating_sub(1)) as f32 * gap;
        let max_off = (total_w - page.width()).max(0.0);
        let key = format!("shelf-{}", shelf.id);
        let mut scroll = self.shelf_scroll.remove(&key).unwrap_or_default();
        scroll.max = max_off;
        self.home_shelf_interaction(
            ui,
            page,
            &key,
            &mut scroll,
            max_off,
            now,
            y,
            34.0 + 22.0 + card_w + 56.0,
        );
        scroll.step_inertia(self.dt);
        let x_start = page.left() + padding - scroll.offset;
        for (idx, item) in shelf.items.iter().enumerate() {
            let card_rect = Rect::from_min_size(
                pos2(x_start + idx as f32 * (card_w + gap), row_y),
                vec2(card_w, card_w + 50.0),
            );
            if card_rect.right() < page.left() - 30.0 || card_rect.left() > page.right() + 30.0 {
                continue;
            }
            let art = Rect::from_min_size(card_rect.min, vec2(card_w, card_w));
            let id = egui::Id::new(("shelf-card", &shelf.id, idx));
            let resp = ui
                .interact(art, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let tex = self.covers.get(ui.ctx(), &item.cover);
            if let Some(tex) = tex {
                ui::paint_cover_tex(painter, art, 8.0, &tex);
                if resp.hovered() {
                    painter.rect_filled(art, ui::corner(8.0), ui::white(26));
                    let play_rect = Rect::from_center_size(art.center(), vec2(42.0, 42.0));
                    let p_resp = ui.interact(
                        play_rect,
                        egui::Id::new(("shelf-play", &shelf.id, idx)),
                        Sense::click(),
                    );
                    ui::circle_play(
                        painter,
                        play_rect.center(),
                        38.0,
                        ui::c(self.theme.accent),
                        ui::c(self.theme.btn_text),
                        true,
                        p_resp.hovered(),
                        false,
                        0.0,
                    );
                    if p_resp.clicked() {
                        if let Some(track) = &item.track {
                            self.apply_action(Action::PlayTrack(track.uri.clone()));
                        }
                    }
                }
            } else {
                painter.rect_filled(art, ui::corner(8.0), ui::c(self.theme.elevated));
                ui::icon_center(
                    painter,
                    art,
                    egui_phosphor::regular::MUSIC_NOTES,
                    26.0,
                    ui::c(self.theme.text_3),
                );
            }
            if resp.clicked() {
                match item.kind.as_str() {
                    "track" => {
                        if let Some(track) = &item.track {
                            self.apply_action(Action::PlayTrack(track.uri.clone()));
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
                    _ => {}
                }
            }
            if resp.secondary_clicked() {
                let pos = resp.interact_pointer_pos().unwrap_or(card_rect.center());
                let menu = if let Some(track) = &item.track {
                    self.track_menu(track, "shelf", None)
                } else {
                    vec![MenuItem::new(
                        "play",
                        "Play",
                        egui_phosphor::regular::PLAY,
                        Action::PlayTrack(item.uri.clone()),
                    )]
                };
                self.open_context_menu(pos, menu, now);
            }
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(card_rect.left(), art.bottom() + 8.0),
                    vec2(card_w, 18.0),
                ),
                &item.title,
                fonts::medium(14.0),
                ui::c(self.theme.text),
            );
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(card_rect.left(), art.bottom() + 27.0),
                    vec2(card_w, 16.0),
                ),
                &item.subtitle,
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
        }
        self.shelf_scroll.insert(key, scroll);
        (30.0 + 22.0 + card_w + 43.0, 0.0)
    }

    fn paint_home_error(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        message: &str,
        rate_limit_hold: bool,
        remaining_secs: u64,
    ) {
        let display = format_error_message(message, rate_limit_hold, remaining_secs);
        let retry_label = retry_button_label("Try again", rate_limit_hold, remaining_secs);
        let center = page.center();
        let icon = Rect::from_center_size(pos2(center.x, center.y - 70.0), vec2(62.0, 62.0));
        painter.circle_filled(icon.center(), 31.0, ui::c(self.theme.elevated));
        ui::icon_center(
            painter,
            icon,
            egui_phosphor::regular::WARNING_CIRCLE,
            28.0,
            ui::c(self.theme.text_2),
        );
        painter.text(
            pos2(center.x, center.y - 15.0),
            egui::Align2::CENTER_CENTER,
            "Could not load Home",
            fonts::semibold(22.0),
            ui::c(self.theme.text),
        );
        let desc_rect = Rect::from_center_size(pos2(center.x, center.y + 18.0), vec2(420.0, 40.0));
        ui::wrap_centered(
            painter,
            desc_rect,
            &display,
            fonts::body(13.5),
            ui::c(self.theme.text_3),
        );
        let btn = Rect::from_center_size(pos2(center.x, center.y + 66.0), vec2(132.0, 36.0));
        let resp = ui
            .interact(btn, egui::Id::new("home-retry"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        painter.rect_filled(
            btn,
            ui::corner(8.0),
            ui::c(self.theme.accent).gamma_multiply(if resp.hovered() { 1.0 } else { 0.9 }),
        );
        ui::text_center(
            painter,
            btn,
            &retry_label,
            fonts::body(13.0),
            ui::c(self.theme.btn_text),
        );
        if resp.clicked() {
            self.apply_action(Action::Retry);
        }
    }

    fn paint_home_empty(&mut self, ui: &mut egui::Ui, painter: &egui::Painter, page: Rect) {
        let center = page.center();
        let icon = Rect::from_center_size(pos2(center.x, center.y - 60.0), vec2(62.0, 62.0));
        painter.circle_filled(icon.center(), 31.0, ui::c(self.theme.elevated));
        ui::icon_center(
            painter,
            icon,
            egui_phosphor::regular::HOUSE,
            26.0,
            ui::c(self.theme.text_2),
        );
        painter.text(
            pos2(center.x, center.y - 10.0),
            egui::Align2::CENTER_CENTER,
            "Nothing to show yet",
            fonts::semibold(22.0),
            ui::c(self.theme.text),
        );
        let desc = Rect::from_center_size(pos2(center.x, center.y + 18.0), vec2(380.0, 20.0));
        ui::wrap_centered(
            painter,
            desc,
            "Play music on Spotify and recommendations will appear here.",
            fonts::body(13.5),
            ui::c(self.theme.text_3),
        );
        let btn = Rect::from_center_size(pos2(center.x, center.y + 62.0), vec2(120.0, 36.0));
        let resp = ui.interact(btn, egui::Id::new("home-empty-btn"), Sense::click());
        painter.rect_filled(btn, ui::corner(8.0), ui::c(self.theme.accent));
        ui::text_center(
            painter,
            btn,
            "Open Library",
            fonts::body(13.0),
            ui::c(self.theme.btn_text),
        );
        if resp.clicked() {
            self.navigate(Route::Library);
        }
    }

    fn paint_home_skeleton(
        &self,
        _ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        now: f64,
    ) {
        let base = ui::c(self.theme.elevated);
        let label_col = ui::c(self.theme.text_2);
        ui::spinner(
            painter,
            pos2(page.left() + 36.0, page.top() + 34.0),
            7.0,
            1.8,
            ui::c(self.theme.accent_text),
            (now * 0.9) as f32,
        );
        ui::text_left(
            painter,
            Rect::from_min_size(
                pos2(page.left() + 54.0, page.top() + 20.0),
                vec2(220.0, 28.0),
            ),
            "Loading Home…",
            fonts::body(14.0),
            label_col,
        );
        let x = page.left() + 24.0;
        let y = page.top() + 58.0;
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(x, y), vec2(160.0, 42.0)),
            6.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(x, y + 52.0), vec2(320.0, 68.0)),
            6.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(x, y + 150.0), vec2(132.0, 32.0)),
            9.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(x + 140.0, y + 150.0), vec2(52.0, 32.0)),
            9.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(page.right() - 404.0, y), vec2(380.0, 200.0)),
            110.0,
            base,
            now,
        );
        let sec_y = y + 250.0;
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(x, sec_y), vec2(220.0, 30.0)),
            6.0,
            base,
            now,
        );
        for i in 0..5 {
            let cx = x + i as f32 * 203.0;
            if cx + 175.0 > page.right() {
                break;
            }
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(cx, sec_y + 56.0), vec2(175.0, 175.0)),
                8.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(cx, sec_y + 239.0), vec2(120.0, 14.0)),
                4.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(cx, sec_y + 259.0), vec2(90.0, 12.0)),
                4.0,
                base,
                now,
            );
        }
    }
}

use spline_core::models as shelf_model;
