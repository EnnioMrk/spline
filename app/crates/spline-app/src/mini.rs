//! Compact always-on-top miniplayer viewport (separate egui viewport).

use eframe::egui::{self, pos2, vec2, CursorIcon, Rect, Sense, ViewportCommand, ViewportId};
use spline_core::theme::ThemeMode;

use crate::app::{format_time, Snapshot, SplineApp};
use crate::fonts;
use crate::ui;

impl SplineApp {
    pub fn paint_miniplayer(&mut self, ctx: &egui::Context, snap: &Snapshot, now: f64) {
        if !self.mini_open {
            return;
        }
        let mut builder = egui::ViewportBuilder::default()
            .with_title("Spline Miniplayer")
            .with_app_id("vip.ennio.spline.miniplayer")
            .with_inner_size([380.0, 148.0])
            .with_min_inner_size([340.0, 136.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_transparent(true);
        if let Ok(pos) = std::env::var("SPLINE_MINI_POS") {
            if let Some((x, y)) = pos.split_once(',') {
                if let (Ok(x), Ok(y)) = (x.trim().parse::<f32>(), y.trim().parse::<f32>()) {
                    builder = builder.with_position([x, y]);
                }
            }
        }
        ctx.show_viewport_immediate(
            ViewportId::from_hash_of("spline-miniplayer"),
            builder,
            |ui, _class| {
                let ctx = ui.ctx().clone();
                if ctx.input(|i| i.viewport().close_requested()) {
                    self.mini_open = false;
                    return;
                }
                let screen = ui.max_rect();
                let p = ui.painter().clone();
                let bg = if self.theme_mode == ThemeMode::Dark {
                    ui::c(self.theme.bg)
                } else {
                    ui::c(self.theme.bg)
                };
                p.rect_filled(screen, ui::corner(12.0), bg);
                ui::outline_rect(&p, screen.shrink(0.5), 12.0, ui::c(self.theme.border));

                // Close button.
                let close = Rect::from_center_size(
                    pos2(screen.right() - 18.0, screen.top() + 16.0),
                    vec2(22.0, 22.0),
                );
                let c_resp = ui
                    .interact(close, egui::Id::new("mini-close"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if c_resp.hovered() {
                    p.rect_filled(close, ui::corner(6.0), ui::white(24));
                }
                ui::icon_center(
                    &p,
                    close,
                    egui_phosphor::regular::X,
                    13.0,
                    ui::c(self.theme.text_2),
                );
                if c_resp.clicked() {
                    self.mini_open = false;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    return;
                }

                let player = &snap.player;
                let Some(track) = &player.track else {
                    let label = self.current_loading_label(player, now);
                    ui::text_center(
                        &p,
                        Rect::from_center_size(screen.center(), vec2(screen.width() - 32.0, 24.0)),
                        label.as_deref().unwrap_or("Nothing playing"),
                        fonts::body(13.0),
                        ui::c(self.theme.text_3),
                    );
                    return;
                };
                let art = Rect::from_min_size(
                    pos2(screen.left() + 14.0, screen.top() + 14.0),
                    vec2(72.0, 72.0),
                );
                if let Some(tex) = self.covers.get(&ctx, &track.cover) {
                    ui::paint_cover_tex(&p, art, 8.0, &tex);
                } else {
                    p.rect_filled(art, ui::corner(8.0), ui::c(self.theme.elevated));
                    ui::icon_center(
                        &p,
                        art,
                        egui_phosphor::regular::MUSIC_NOTES,
                        22.0,
                        ui::c(self.theme.text_3),
                    );
                }
                let text_x = art.right() + 12.0;
                let text_w = (screen.right() - 38.0 - text_x).max(80.0);
                ui::text_left(
                    &p,
                    Rect::from_min_size(pos2(text_x, screen.top() + 18.0), vec2(text_w, 20.0)),
                    &track.name,
                    fonts::medium(14.5),
                    ui::c(self.theme.text),
                );
                let loading_text = self.current_loading_label(player, now);
                let artist = loading_text.as_deref().map_or_else(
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
                ui::text_left(
                    &p,
                    Rect::from_min_size(pos2(text_x, screen.top() + 38.0), vec2(text_w, 18.0)),
                    &artist,
                    fonts::body(12.5),
                    if loading_text.is_some() {
                        ui::c(self.theme.accent_text)
                    } else {
                        ui::c(self.theme.text_2)
                    },
                );

                // Transport controls.
                let transport_y = screen.top() + 86.0;
                let prev =
                    Rect::from_center_size(pos2(text_x + 14.0, transport_y), vec2(28.0, 28.0));
                let play =
                    Rect::from_center_size(pos2(text_x + 48.0, transport_y), vec2(34.0, 34.0));
                let next =
                    Rect::from_center_size(pos2(text_x + 84.0, transport_y), vec2(28.0, 28.0));
                let prev_resp = ui
                    .interact(prev, egui::Id::new("mini-prev"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if prev_resp.hovered() {
                    p.rect_filled(prev, ui::corner(7.0), ui::white(23));
                }
                ui::icon_fill(
                    &p,
                    prev,
                    egui_phosphor::fill::SKIP_BACK,
                    17.0,
                    ui::c(self.theme.text),
                );
                if prev_resp.clicked() {
                    let res = self.backend.back();
                    let _ = self.act(res, "Could not go back");
                }
                let play_resp = ui
                    .interact(play, egui::Id::new("mini-play"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                p.circle_filled(play.center(), 17.0, ui::c(self.theme.accent));
                if loading_text.is_some() {
                    ui::spinner(
                        &p,
                        play.center(),
                        6.0,
                        1.6,
                        ui::c(self.theme.btn_text),
                        (now * 0.9) as f32,
                    );
                } else {
                    ui::icon_fill(
                        &p,
                        play,
                        if player.paused {
                            egui_phosphor::fill::PLAY
                        } else {
                            egui_phosphor::fill::PAUSE
                        },
                        15.0,
                        ui::c(self.theme.btn_text),
                    );
                }
                if play_resp.clicked() {
                    let res = self.backend.toggle_play();
                    let _ = self.act(res, "Could not change playback");
                }
                let next_resp = ui
                    .interact(next, egui::Id::new("mini-next"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if next_resp.hovered() {
                    p.rect_filled(next, ui::corner(7.0), ui::white(23));
                }
                ui::icon_fill(
                    &p,
                    next,
                    egui_phosphor::fill::SKIP_FORWARD,
                    17.0,
                    ui::c(self.theme.text),
                );
                if next_resp.clicked() {
                    let res = self.backend.next();
                    let _ = self.act(res, "Could not skip track");
                }

                // Timeline with seek.
                let rail_x = screen.left() + 14.0;
                let rail_w = (screen.width() - 28.0).max(80.0);
                let rail_y = screen.bottom() - 22.0;
                ui::text_left(
                    &p,
                    Rect::from_min_size(pos2(rail_x, rail_y - 20.0), vec2(48.0, 14.0)),
                    &format_time(player.progress_ms),
                    fonts::body(10.5),
                    ui::c(self.theme.text_3),
                );
                ui::text_right(
                    &p,
                    Rect::from_min_size(
                        pos2(rail_x + rail_w - 48.0, rail_y - 20.0),
                        vec2(48.0, 14.0),
                    ),
                    &format_time(player.duration_ms),
                    fonts::body(10.5),
                    ui::c(self.theme.text_3),
                );
                let frac = if player.duration_ms > 0 {
                    (player.progress_ms as f32 / player.duration_ms as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let hit = Rect::from_min_size(pos2(rail_x, rail_y - 8.0), vec2(rail_w, 16.0));
                let t_resp = ui
                    .interact(hit, egui::Id::new("mini-timeline"), Sense::click_and_drag())
                    .on_hover_cursor(CursorIcon::PointingHand);
                p.rect_filled(
                    Rect::from_center_size(pos2(rail_x + rail_w / 2.0, rail_y), vec2(rail_w, 4.0)),
                    ui::corner(2.0),
                    if self.theme_mode == ThemeMode::Dark {
                        ui::white(46)
                    } else {
                        ui::black(26)
                    },
                );
                p.rect_filled(
                    Rect::from_min_size(pos2(rail_x, rail_y - 2.0), vec2(rail_w * frac, 4.0)),
                    ui::corner(2.0),
                    ui::c(self.theme.accent),
                );
                if (t_resp.clicked() || t_resp.dragged()) && player.duration_ms > 0 {
                    if let Some(pos) = t_resp.interact_pointer_pos() {
                        let f = ((pos.x - rail_x) / rail_w).clamp(0.0, 1.0);
                        let target = (f * player.duration_ms as f32) as u64;
                        if let Err(e) = self.backend.seek(target) {
                            self.push_playback_error_toast("Could not seek", e);
                        }
                    }
                }
            },
        );
    }
}
