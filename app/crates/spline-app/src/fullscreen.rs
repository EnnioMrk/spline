//! Fullscreen player: cover veil backdrop, frame glass, notches, left control
//! column with timeline/transport/volume, and the lyrics stage.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense, Stroke};
use spline_core::theme::ThemeMode;

use crate::app::{
    format_error_message, format_time, next_repeat, retry_button_enabled, retry_button_label,
    Snapshot, SplineApp,
};
use crate::effects;
use crate::fonts;
use crate::state::*;
use crate::ui;

impl SplineApp {
    pub fn paint_fullscreen(&mut self, ui: &mut egui::Ui, snap: &Snapshot, screen: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        // No track: show a centered prompt on the dark base.
        let t = ui::ease_out_calm(self.fullscreen_t);
        let slide = (1.0 - t) * screen.height();
        let overlay = screen.translate(vec2(0.0, slide));
        let clip_p = ui.painter().with_clip_rect(screen);
        let p = &clip_p;
        if overlay.top() > screen.bottom() - 2.0 {
            return;
        }
        // Black base.
        p.rect_filled(
            overlay,
            egui::CornerRadius::ZERO,
            Color32::from_rgb(5, 8, 18),
        );

        let track = snap.player.track.clone();
        // Cover veil: real wgpu blur/swirl shader when a GPU callback exists,
        // otherwise the painter fallback (stretched cover, scrim, accent glows).
        let mut shader_veil = false;
        if let Some(track) = &track {
            if self.effects_ready && self.wgpu.is_some() {
                if self.veil_uploaded_url != track.cover {
                    if let Some(img) = self.covers.image(&ctx, &track.cover) {
                        if let Some(rs) = &self.wgpu {
                            if effects::upload_veil(rs, &img) {
                                self.veil_uploaded_url = track.cover.clone();
                            }
                        }
                    }
                }
                if self.veil_uploaded_url == track.cover && !track.cover.is_empty() {
                    let aspect = (overlay.width() / overlay.height().max(1.0)).max(0.1);
                    let acc = self.theme.accent;
                    p.add(eframe::egui_wgpu::Callback::new_paint_callback(
                        overlay,
                        effects::VeilCallback {
                            time: if self.reduced() { 0.0 } else { now as f32 },
                            aspect,
                            intensity: 1.0,
                            accent: [
                                f32::from(acc.r) / 255.0,
                                f32::from(acc.g) / 255.0,
                                f32::from(acc.b) / 255.0,
                                1.0,
                            ],
                        },
                    ));
                    shader_veil = true;
                }
            }
        }
        if let Some(track) = &track {
            if !shader_veil {
                if let Some(tex) = self.covers.get(&ctx, &track.cover) {
                    ui::rounded_image(p, overlay, 0.0, tex.id(), Color32::from_white_alpha(96), 1);
                }
                let accent = ui::scale_alpha(ui::c(self.theme.accent), 34.0 / 255.0);
                ui::radial_glow(
                    p,
                    pos2(
                        overlay.left() + overlay.width() * 0.25,
                        overlay.top() + overlay.height() * 0.3,
                    ),
                    overlay.width() * 0.45,
                    accent,
                );
                ui::radial_glow(
                    p,
                    pos2(
                        overlay.left() + overlay.width() * 0.78,
                        overlay.top() + overlay.height() * 0.7,
                    ),
                    overlay.width() * 0.4,
                    ui::scale_alpha(ui::c(self.theme.red), 20.0 / 255.0),
                );
            }
        }
        p.rect_filled(overlay, egui::CornerRadius::ZERO, ui::black(116));

        let inner = overlay.shrink(6.0);
        let reduced = self.reduced();

        // ------------------------------ layout ------------------------------
        let has_lyrics_lines = self.lyrics_has_lines(snap);
        let has_stage = has_lyrics_lines && overlay.width() >= 900.0;
        let col_scale = fullscreen_scale_ref(overlay.width(), overlay.height());
        let col_w = (340.0 * col_scale).round();

        // With lyrics: left/right content columns share width after the right
        // column's 8px left and 24px right padding. Without lyrics the UI is a
        // centered horizontal pair (cover col + controls col) with a 56px gap.
        let (left_w, stage_rect) = if has_stage {
            let lw = ((inner.width() - 32.0) / 2.0).max(240.0);
            (
                lw,
                Some(Rect::from_min_max(
                    pos2(inner.left() + lw + 8.0, inner.top()),
                    pos2(inner.right() - 24.0, inner.bottom()),
                )),
            )
        } else {
            (inner.width(), None)
        };

        let dur = snap.player.duration_ms.max(1);
        let shown_ms = self.player_timeline_ms;
        let frac = (shown_ms / dur as f64).clamp(0.0, 1.0) as f32;
        let col_x = if has_stage {
            inner.left() + (left_w - col_w) / 2.0
        } else {
            inner.left()
        };
        // Vertical stack: cover + 24 + info 47.3 + 22 + timeline 44.8 + 20 + transport 44 + 22 + volume 24.
        let stack_h = col_w + 24.0 + 47.3 + 22.0 + 44.8 + 20.0 + 44.0 + 22.0 + 24.0;
        let start_y = if has_stage {
            inner.top() + ((inner.height() - stack_h) / 2.0).max(0.0)
        } else {
            inner.top()
        };
        let mut y = start_y;

        if let Some(track) = &track {
            let compact_cover = if col_scale > 1.0 {
                col_w
            } else {
                360.0_f32
                    .min(overlay.width() * 0.34)
                    .min(overlay.height() - 200.0)
                    .max(160.0)
            };
            let compact_total = compact_cover * 2.0 + 56.0;
            let compact_x0 = inner.left() + ((inner.width() - compact_total) / 2.0).max(0.0);
            let compact_controls_h = 47.3 + 22.0 + 44.8 + 20.0 + 44.0 + 22.0 + 24.0;
            let compact_block_h = compact_cover.max(compact_controls_h);
            let compact_top = inner.top() + ((inner.height() - compact_block_h) / 2.0).max(0.0);

            let cover_size = if has_stage { col_w } else { compact_cover };
            let cover_x = if has_stage { col_x } else { compact_x0 };
            let cover_y = if has_stage {
                start_y
            } else {
                compact_top + (compact_block_h - compact_cover) / 2.0
            };
            let cover = Rect::from_min_size(pos2(cover_x, cover_y), vec2(cover_size, cover_size));
            let c_resp = ui.interact(cover, egui::Id::new("fs-cover"), Sense::click());
            p.rect_filled(cover, ui::corner(12.0), ui::black(51));
            if let Some(tex) = self.covers.get(&ctx, &track.cover) {
                let swap = if reduced {
                    1.0
                } else {
                    ui::progress(now, self.cover_changed_at, 200.0)
                };
                if swap < 1.0 && !self.prev_cover_url.is_empty() {
                    let prev = self.prev_cover_url.clone();
                    if let Some(prev_tex) = self.covers.get(&ctx, &prev) {
                        ui::rounded_image(p, cover, 12.0, prev_tex.id(), Color32::WHITE, 8);
                    }
                }
                ui::rounded_image(p, cover, 12.0, tex.id(), ui::white((swap * 255.0) as u8), 8);
            } else {
                p.rect_filled(cover, ui::corner(12.0), ui::white(13));
                ui::icon_center(
                    p,
                    cover,
                    egui_phosphor::regular::MUSIC_NOTES,
                    64.0,
                    ui::white(102),
                );
            }
            let _ = c_resp;

            let info_x = if has_stage { col_x } else { compact_x0 };
            let info_w = cover_size;
            let controls_top = if has_stage {
                cover.bottom() + 24.0
            } else {
                compact_top + (compact_block_h - compact_controls_h) / 2.0
            };
            let info_top = controls_top;
            let text_x = info_x;

            // Title: Montserrat 600 20px, line-height 24, letter-spacing -0.01em.
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(text_x, info_top),
                    vec2((info_w - 52.0).max(80.0), 24.0),
                ),
                &track.name,
                fonts::time(20.0),
                ui::white(255),
            );
            // Artist row: Montserrat 500 14px, white 70%, 18px avatar, 18px explicit badge.
            let artist_top = info_top + 28.0;
            let loading_text = self.current_loading_label(&snap.player, now);
            let mut ax = text_x;
            if loading_text.is_none() && track.explicit {
                let badge = Rect::from_min_size(pos2(ax, artist_top + 0.6), vec2(18.0, 18.0));
                p.rect_filled(badge, ui::corner(5.0), ui::white(178));
                p.text(
                    badge.center(),
                    egui::Align2::CENTER_CENTER,
                    "E",
                    fonts::body(11.0),
                    Color32::from_rgba_unmultiplied(0, 0, 0, 204),
                );
                ax += 18.0 + 6.0;
            }
            if loading_text.is_none() {
                if let Some(artist) = track.artists.first() {
                    if let Some(url) = &artist.avatar {
                        if let Some(tex) = self.covers.get(&ctx, url) {
                            let av =
                                Rect::from_min_size(pos2(ax, artist_top + 0.6), vec2(18.0, 18.0));
                            ui::rounded_image(p, av, 9.0, tex.id(), Color32::WHITE, 4);
                            ax += 18.0 + 6.0;
                        }
                    }
                }
            }
            let names = loading_text.as_deref().map_or_else(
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
            let artist_rect = Rect::from_min_size(
                pos2(ax, artist_top),
                vec2((info_x + info_w - ax).max(40.0), 19.3),
            );
            ui::text_left(
                p,
                artist_rect,
                &names,
                fonts::time_medium(14.0),
                if loading_text.is_some() {
                    ui::white(255)
                } else {
                    ui::white(178)
                },
            );
            let a_resp = ui.interact(artist_rect, egui::Id::new("fs-artist"), Sense::click());
            if a_resp.clicked() && loading_text.is_none() {
                if let Some(a) = track.artists.first() {
                    self.fullscreen_open = false;
                    self.navigate(Route::Artist(a.id.clone()));
                }
            }

            // Like button 40x40 r11, centered in the info row.
            let liked = self.backend.is_liked(&track.uri);
            let like_rect = Rect::from_min_size(
                pos2(info_x + info_w - 40.0, info_top + 3.65),
                vec2(40.0, 40.0),
            );
            let l_resp = ui
                .interact(like_rect, egui::Id::new("fs-like"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                like_rect,
                ui::corner(11.0),
                if l_resp.hovered() {
                    ui::white(31)
                } else {
                    ui::white(15)
                },
            );
            if liked {
                ui::icon_fill(
                    p,
                    like_rect,
                    egui_phosphor::fill::HEART,
                    20.0,
                    ui::white(255),
                );
            } else {
                ui::icon_center(
                    p,
                    like_rect,
                    egui_phosphor::regular::HEART,
                    20.0,
                    ui::white(255),
                );
            }
            if l_resp.clicked() {
                self.apply_action(Action::ToggleLikeTrack(track.clone()));
            }

            // Timeline section: 22px below info; 24px rail area + 4 gap + 16.8 time row.
            let tl_top = info_top + 47.3 + 22.0;
            let tl_rail_center = tl_top + 12.0;
            let tl_hit = Rect::from_min_size(pos2(info_x, tl_top), vec2(info_w, 24.0));
            let tl_resp = ui
                .interact(
                    tl_hit,
                    egui::Id::new("fs-timeline"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let tl_active = tl_resp.hovered() || tl_resp.dragged();
            let rail_h = if tl_active { 6.0 * 1.35 } else { 6.0 };
            let rail_bg = if tl_active {
                ui::white(77)
            } else {
                ui::white(41)
            };
            let rail = Rect::from_center_size(
                pos2(info_x + info_w / 2.0, tl_rail_center),
                vec2(info_w, rail_h),
            );
            p.rect_filled(rail, ui::corner(rail_h / 2.0), rail_bg);
            p.rect_filled(
                Rect::from_min_size(rail.min, vec2(rail.width() * frac, rail_h)),
                ui::corner(rail_h / 2.0),
                ui::white(255),
            );
            let time_row_top = tl_top + 24.0 + 4.0;
            ui::text_left(
                p,
                Rect::from_min_size(pos2(info_x, time_row_top), vec2(info_w / 2.0, 16.8)),
                &format_time(shown_ms.round().max(0.0) as u64),
                fonts::time_medium(12.0),
                ui::white(178),
            );
            ui::text_right(
                p,
                Rect::from_min_size(
                    pos2(info_x + info_w / 2.0, time_row_top),
                    vec2(info_w / 2.0, 16.8),
                ),
                &format_time(dur),
                fonts::time_medium(12.0),
                ui::white(178),
            );
            if tl_active {
                if let Some(pos) = tl_resp.interact_pointer_pos() {
                    let f = ((pos.x - info_x) / info_w).clamp(0.0, 1.0);
                    let _ = f;
                }
            }
            if (tl_resp.clicked() || tl_resp.dragged()) && dur > 0 {
                if let Some(pos) = tl_resp.interact_pointer_pos() {
                    let f = ((pos.x - info_x) / info_w).clamp(0.0, 1.0);
                    let ms = (f * dur as f32) as u64;
                    self.player_scrub = true;
                    self.player_timeline_ms = ms as f64;
                    self.player_timeline_from = ms as f64;
                    self.player_timeline_target = ms as f64;
                    self.player_timeline_at = now;
                    if let Err(e) = self.backend.seek(ms) {
                        self.push_playback_error_toast("Could not seek", e);
                    }
                }
            }
            if !tl_resp.dragged() {
                self.player_scrub = false;
            }

            // Transport: 36px side buttons, 44px play, 18px gaps, centered.
            let tr_top = tl_top + 44.8 + 20.0;
            let total_w = 36.0 * 4.0 + 44.0 + 18.0 * 4.0;
            let tr_x0 = info_x + (info_w - total_w) / 2.0;
            let tr_cy = tr_top + 22.0;
            let step_factor = |r: Rect, hovered: bool, pressed: bool| -> Rect {
                let s = if pressed {
                    0.94
                } else if hovered {
                    1.04
                } else {
                    1.0
                };
                Rect::from_center_size(r.center(), r.size() * s)
            };
            // Shuffle.
            let r0 = Rect::from_center_size(pos2(tr_x0 + 18.0, tr_cy), vec2(36.0, 36.0));
            let resp = ui.interact(r0, egui::Id::new("fs-shuffle"), Sense::click());
            let pressed = resp.is_pointer_button_down_on();
            let op = if snap.player.shuffle {
                1.0
            } else if resp.hovered() {
                0.8
            } else {
                0.6
            };
            ui::icon_center(
                p,
                step_factor(r0, resp.hovered(), pressed),
                egui_phosphor::regular::SHUFFLE,
                24.0,
                ui::scale_alpha(ui::white(255), op),
            );
            if resp.clicked() {
                if let Err(e) = self.backend.set_shuffle(!snap.player.shuffle) {
                    self.push_playback_error_toast("Could not change shuffle", e);
                }
            }
            // Previous.
            let r1 =
                Rect::from_center_size(pos2(tr_x0 + 36.0 + 18.0 + 18.0, tr_cy), vec2(36.0, 36.0));
            let resp = ui.interact(r1, egui::Id::new("fs-prev"), Sense::click());
            ui::icon_fill(
                p,
                step_factor(r1, resp.hovered(), resp.is_pointer_button_down_on()),
                egui_phosphor::fill::SKIP_BACK,
                24.0,
                ui::scale_alpha(ui::white(255), if resp.hovered() { 1.0 } else { 0.8 }),
            );
            if resp.clicked() {
                if let Err(e) = self.backend.back() {
                    self.push_playback_error_toast("Could not go back", e);
                }
            }
            // Play / pause: white 30px icon, 2px right nudge while paused, morph on change.
            let r2 = Rect::from_center_size(pos2(tr_x0 + 108.0 + 22.0, tr_cy), vec2(44.0, 44.0));
            let resp = ui.interact(r2, egui::Id::new("fs-play"), Sense::click());
            let loading = snap.player.loading || snap.player.buffering;
            let paused = snap.player.paused;
            let morph_t = if reduced {
                1.0
            } else {
                ui::progress(now, self.player_paused_at, 220.0)
            };
            let morph_e = ui::ease_out_calm(morph_t);
            let icon_size = 30.0 * (0.55 + 0.45 * morph_e);
            let icon_alpha = if resp.hovered() { 1.0 } else { 0.95 } * (0.35 + 0.65 * morph_e);
            let r2s = step_factor(r2, resp.hovered(), resp.is_pointer_button_down_on());
            if loading {
                ui::spinner(
                    p,
                    r2s.center(),
                    12.0,
                    2.0,
                    ui::white(255),
                    (now * 0.9) as f32,
                );
            } else {
                let icon_rect = if paused {
                    r2s.translate(vec2(2.0, 0.0))
                } else {
                    r2s
                };
                ui::icon_fill(
                    p,
                    icon_rect,
                    if paused {
                        egui_phosphor::fill::PLAY
                    } else {
                        egui_phosphor::fill::PAUSE
                    },
                    icon_size,
                    ui::scale_alpha(ui::white(255), icon_alpha),
                );
            }
            if resp.clicked() {
                if let Err(e) = self.backend.toggle_play() {
                    self.push_playback_error_toast("Could not change playback", e);
                }
            }
            // Next.
            let r3 = Rect::from_center_size(pos2(tr_x0 + 170.0 + 18.0, tr_cy), vec2(36.0, 36.0));
            let resp = ui.interact(r3, egui::Id::new("fs-next"), Sense::click());
            ui::icon_fill(
                p,
                step_factor(r3, resp.hovered(), resp.is_pointer_button_down_on()),
                egui_phosphor::fill::SKIP_FORWARD,
                24.0,
                ui::scale_alpha(ui::white(255), if resp.hovered() { 1.0 } else { 0.8 }),
            );
            if resp.clicked() {
                if let Err(e) = self.backend.next() {
                    self.push_playback_error_toast("Could not skip track", e);
                }
            }
            // Repeat.
            let r4 = Rect::from_center_size(pos2(tr_x0 + 224.0 + 18.0, tr_cy), vec2(36.0, 36.0));
            let resp = ui.interact(r4, egui::Id::new("fs-repeat"), Sense::click());
            let r_on = snap.player.repeat != "off";
            let op = if r_on {
                1.0
            } else if resp.hovered() {
                0.8
            } else {
                0.6
            };
            ui::icon_center(
                p,
                step_factor(r4, resp.hovered(), resp.is_pointer_button_down_on()),
                if snap.player.repeat == "track" {
                    egui_phosphor::regular::REPEAT_ONCE
                } else {
                    egui_phosphor::regular::REPEAT
                },
                24.0,
                ui::scale_alpha(ui::white(255), op),
            );
            if resp.clicked() {
                let mode = next_repeat(&snap.player.repeat);
                if let Err(e) = self.backend.set_repeat(mode) {
                    self.push_playback_error_toast("Could not change repeat", e);
                }
            }

            // Volume picker: 60% wide, 24px icon + 10 gap + rail.
            let vol_top = tr_top + 44.0 + 22.0;
            let picker_w = info_w * 0.6;
            let picker_x = info_x + (info_w - picker_w) / 2.0;
            let vol_w = if snap.player.muted {
                0.0
            } else {
                snap.player.volume.clamp(0.0, 1.0) as f32
            };
            let mute_rect = Rect::from_min_size(pos2(picker_x, vol_top), vec2(24.0, 24.0));
            let m_resp = ui.interact(mute_rect, egui::Id::new("fs-mute"), Sense::click());
            let icon = if snap.player.muted || snap.player.volume <= 0.001 {
                egui_phosphor::fill::SPEAKER_SLASH
            } else if snap.player.volume < 0.34 {
                egui_phosphor::fill::SPEAKER_LOW
            } else {
                egui_phosphor::fill::SPEAKER_HIGH
            };
            let icon_scale = if m_resp.is_pointer_button_down_on() {
                0.9
            } else if m_resp.hovered() {
                1.1
            } else {
                1.0
            };
            ui::icon_fill(
                p,
                Rect::from_center_size(mute_rect.center(), vec2(24.0, 24.0) * icon_scale),
                icon,
                21.0,
                ui::scale_alpha(ui::white(255), if m_resp.hovered() { 1.0 } else { 0.8 }),
            );
            if m_resp.clicked() {
                if let Err(e) = self.backend.toggle_mute() {
                    self.push_playback_error_toast("Could not change mute", e);
                }
            }
            let rail_x = picker_x + 34.0;
            let rail_w = (picker_w - 34.0).max(20.0);
            let vhit = Rect::from_min_size(pos2(rail_x, vol_top), vec2(rail_w, 24.0));
            let v_resp = ui.interact(vhit, egui::Id::new("fs-volume"), Sense::click_and_drag());
            let v_active = v_resp.hovered() || v_resp.dragged();
            let vh = if v_active { 6.0 * 1.35 } else { 6.0 };
            let v_rail = Rect::from_center_size(
                pos2(rail_x + rail_w / 2.0, vol_top + 12.0),
                vec2(rail_w, vh),
            );
            p.rect_filled(
                v_rail,
                ui::corner(vh / 2.0),
                ui::white(if v_active { 71 } else { 46 }),
            );
            p.rect_filled(
                Rect::from_min_size(v_rail.min, vec2(v_rail.width() * vol_w, vh)),
                ui::corner(vh / 2.0),
                ui::white(255),
            );
            if v_resp.clicked() || v_resp.dragged() {
                if let Some(pos) = v_resp.interact_pointer_pos() {
                    let f = ((pos.x - rail_x) / rail_w).clamp(0.0, 1.0) as f64;
                    if snap.player.muted && f > 0.0 {
                        if let Err(e) = self.backend.toggle_mute() {
                            self.push_playback_error_toast("Could not change mute", e);
                        }
                    }
                    if let Err(e) = self.backend.set_volume(f) {
                        self.push_playback_error_toast("Could not change volume", e);
                    }
                }
            }
            if v_resp.hovered() {
                let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                if wheel.abs() > 0.1 {
                    let vol = (snap.player.volume + f64::from(wheel) * 0.04).clamp(0.0, 1.0);
                    if let Err(e) = self.backend.set_volume(vol) {
                        self.push_playback_error_toast("Could not change volume", e);
                    }
                }
            }
            y = vol_top + 24.0;
        } else {
            // No current track.
            let center = overlay.center();
            ui::icon_center(
                p,
                Rect::from_center_size(pos2(center.x, center.y - 30.0), vec2(48.0, 48.0)),
                egui_phosphor::regular::MUSIC_NOTES,
                36.0,
                ui::white(140),
            );
            ui::text_center(
                p,
                Rect::from_center_size(pos2(center.x, center.y + 18.0), vec2(320.0, 24.0)),
                "Nothing is playing",
                fonts::body(18.0),
                ui::white(230),
            );
        }
        let _ = y;

        // ------------------------------ lyrics stage ------------------------------
        if let Some(stage) = stage_rect {
            self.paint_lyrics_stage(ui, p, stage, snap, now);
        }

        // Frame glass bands.
        let glass = ui::black(90);
        p.rect_filled(
            Rect::from_min_size(inner.min, vec2(inner.width(), 6.0)),
            egui::CornerRadius::ZERO,
            glass,
        );
        p.rect_filled(
            Rect::from_min_size(
                pos2(inner.left(), inner.top() + 6.0),
                vec2(6.0, inner.height() - 24.0),
            ),
            egui::CornerRadius::ZERO,
            glass,
        );
        p.rect_filled(
            Rect::from_min_size(
                pos2(inner.right() - 6.0, inner.top() + 6.0),
                vec2(6.0, inner.height() - 24.0),
            ),
            egui::CornerRadius::ZERO,
            glass,
        );
        p.rect_filled(
            Rect::from_min_size(
                pos2(inner.left() + 18.0, inner.bottom() - 6.0),
                vec2(inner.width() - 36.0, 6.0),
            ),
            egui::CornerRadius::ZERO,
            glass,
        );

        // ------------------------------ notches ------------------------------
        // Close notch top-left: SVG-mask silhouette (square top, rounded bottom, fillets).
        let close_notch = Rect::from_min_size(pos2(inner.left(), inner.top()), vec2(34.0, 30.0));
        paint_notch(p, close_notch, ui::black(90));
        let close_btn = Rect::from_min_size(
            pos2(inner.left() + 4.0, inner.top() + 2.0),
            vec2(26.0, 26.0),
        );
        let c_resp = ui
            .interact(close_btn, egui::Id::new("fs-close"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if c_resp.hovered() {
            p.rect_filled(close_btn, ui::corner(8.0), ui::white(26));
        }
        ui::icon_bold(
            p,
            close_btn,
            egui_phosphor::bold::CARET_DOWN,
            16.0,
            if c_resp.hovered() {
                ui::white(255)
            } else {
                ui::white(180)
            },
        );
        if c_resp.clicked() {
            self.fullscreen_open = false;
        }
        // Now Playing side panel toggle right of the close notch.
        let side_btn = Rect::from_min_size(
            pos2(inner.left() + 38.0, inner.top() + 2.0),
            vec2(26.0, 26.0),
        );
        let s_resp = ui
            .interact(side_btn, egui::Id::new("fs-side"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if s_resp.hovered() {
            p.rect_filled(side_btn, ui::corner(8.0), ui::white(26));
        }
        ui::icon_center(
            p,
            side_btn,
            egui_phosphor::regular::WAVE_SINE,
            15.0,
            if s_resp.hovered() {
                ui::white(255)
            } else {
                ui::white(180)
            },
        );
        if s_resp.clicked() {
            self.fullscreen_open = false;
            self.open_side(SideTab::NowPlaying);
        }

        // Center notch: auto-width content, enters from y -12px over 400ms
        // with a snap ease.
        let center_notch_w = 336.0;
        let notch_e = if reduced {
            1.0
        } else {
            ui::ease_out_cubic(ui::progress(now, self.fullscreen_opened_at, 400.0))
        };
        let center_notch = Rect::from_min_size(
            pos2(
                inner.center().x - center_notch_w / 2.0,
                inner.top() - 12.0 * (1.0 - notch_e),
            ),
            vec2(center_notch_w, 30.0),
        );
        let mut notch_painter = p.clone();
        notch_painter.set_opacity(notch_e.max(0.02));
        paint_notch(&notch_painter, center_notch, ui::black(90));
        let np = &notch_painter;
        self.paint_lyrics_notch(ui, np, center_notch, snap, now);

        // Window controls notch top-right (26px buttons).
        let wc_w = 3.0 * 26.0 + 2.0 * 2.0 + 2.0;
        let wc = Rect::from_min_size(pos2(inner.right() - wc_w, inner.top()), vec2(wc_w, 30.0));
        paint_notch(p, wc, ui::black(90));
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let defs: [(&str, &str); 3] = [
            (egui_phosphor::bold::MINUS, "min"),
            (
                if maximized {
                    egui_phosphor::bold::COPY
                } else {
                    egui_phosphor::bold::SQUARE
                },
                "max",
            ),
            (egui_phosphor::bold::X, "close"),
        ];
        for (i, (icon, id_key)) in defs.into_iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(wc.left() + 1.0 + i as f32 * 28.0, inner.top() + 2.0),
                vec2(26.0, 26.0),
            );
            let resp = ui.interact(r, egui::Id::new(("fs-win", id_key)), Sense::click());
            if resp.hovered() {
                p.rect_filled(r, ui::corner(8.0), ui::white(26));
            }
            ui::icon_bold(p, r, icon, 13.0, ui::white(210));
            if resp.clicked() {
                match id_key {
                    "min" => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                    "max" => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)),
                    "close" => self.fullscreen_open = false,
                    _ => {}
                }
            }
        }
        let _ = theme_dark_hint(self.theme_mode);
    }

    fn lyrics_has_lines(&self, snap: &Snapshot) -> bool {
        snap.lyrics.as_ref().is_some_and(|l| !l.lines.is_empty())
    }

    fn paint_lyrics_notch(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        notch: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        let lyrics = snap.lyrics.clone();
        let provider_label = match &self.lyrics_provider {
            Some(id) => provider_label(id),
            None => provider_label("auto"),
        };
        // State/status key drives the notch status crossfade.
        let status_kind = if lyrics.is_none() && self.lyrics_error.is_none() {
            "loading".to_string()
        } else {
            match lyrics.as_ref().map(|l| l.kind.as_str()) {
                Some("error") => "error".to_string(),
                Some("none") => "none".to_string(),
                Some("instrumental") => "instrumental".to_string(),
                Some("plain") => "plain".to_string(),
                Some("word") => "word".to_string(),
                Some("line") => "line".to_string(),
                _ => "none".to_string(),
            }
        };
        let status_key = format!("{status_kind}:{provider_label}");
        if self.lyrics_status_key != status_key {
            self.lyrics_status_key = status_key;
            self.lyrics_status_at = now;
        }
        let status_t = if self.reduced() {
            1.0
        } else {
            ui::progress(now, self.lyrics_status_at, 180.0)
        };

        // Compute content widths from the center out.
        let prov_tw = ui::text_width(ui, &provider_label, fonts::body(12.0));
        let prov_w = 8.0 + 14.0 + 6.0 + prov_tw + 8.0;
        let offset_label = if self.lyrics_offset == 0 {
            "0.0s".to_string()
        } else {
            format!("{:+.1}s", self.lyrics_offset as f32)
        };
        let off_tw = ui::text_width(ui, &offset_label, fonts::time(12.0));
        let off_val_w = off_tw + 12.0;
        let controls_w = 26.0 + off_val_w + 26.0;
        let status_text = match status_kind.as_str() {
            "loading" => "",
            "error" => "Lyrics unavailable",
            "none" => "No lyrics",
            "instrumental" => "Instrumental",
            "plain" => "Plain lyrics",
            "word" => "Word-timed lyrics",
            _ => "Line-timed lyrics",
        };
        let status_tw = if status_text.is_empty() {
            0.0
        } else {
            ui::text_width(ui, status_text, fonts::body(12.0))
        };
        let status_w = if status_text.is_empty() {
            26.0
        } else {
            26.0 + status_tw + 5.0
        };
        let total_w = (prov_w + 2.0 + controls_w + 2.0 + status_w).max(120.0);
        let left = notch.center().x - total_w / 2.0;
        let cy = notch.center().y;

        // Provider button (mic + label), 26px high, radius 8.
        let prov_rect = Rect::from_min_size(pos2(left, notch.top() + 2.0), vec2(prov_w, 26.0));
        let prov_resp = ui
            .interact(prov_rect, egui::Id::new("fs-provider"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if prov_resp.hovered() {
            p.rect_filled(prov_rect, ui::corner(8.0), ui::white(26));
        }
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(prov_rect.left() + 8.0, prov_rect.top()),
                vec2(14.0, 26.0),
            ),
            egui_phosphor::regular::MICROPHONE,
            14.0,
            ui::white(255),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(prov_rect.left() + 28.0, prov_rect.top()),
                vec2(prov_tw + 2.0, 26.0),
            ),
            &provider_label,
            fonts::body(12.0),
            ui::white(255),
        );
        if prov_resp.clicked() {
            let mut items = vec![MenuItem::new(
                "auto",
                "Auto",
                if self.lyrics_provider.is_none() {
                    egui_phosphor::regular::CHECK
                } else {
                    egui_phosphor::regular::MICROPHONE
                },
                Action::SetLyricsProvider(None),
            )];
            for prov in self.backend.lyrics_providers() {
                let active = self.lyrics_provider.as_deref() == Some(prov.id.as_str());
                items.push(MenuItem::new(
                    &prov.id,
                    &prov.label,
                    if active {
                        egui_phosphor::regular::CHECK
                    } else {
                        egui_phosphor::regular::MICROPHONE
                    },
                    Action::SetLyricsProvider(Some(prov.id.clone())),
                ));
            }
            items.push(MenuItem::new(
                "report",
                "Report lyrics",
                egui_phosphor::regular::FLAG,
                Action::OpenDialog(DialogKind::ReportLyrics {
                    track_uri: snap.player.track.as_ref().map_or_default(|t| t.uri.clone()),
                }),
            ));
            self.open_context_menu(pos2(prov_rect.left(), notch.bottom() + 4.0), items, now);
        }
        // Divider 1x14.
        let mut x = left + prov_w + 1.0;
        p.rect_filled(
            Rect::from_center_size(pos2(x, cy), vec2(1.0, 14.0)),
            egui::CornerRadius::ZERO,
            ui::white(38),
        );
        x += 1.0;
        // Offset controls: minus 26, value, plus 26.
        let minus = Rect::from_min_size(pos2(x, notch.top() + 2.0), vec2(26.0, 26.0));
        let value = Rect::from_min_size(pos2(x + 26.0, notch.top() + 2.0), vec2(off_val_w, 26.0));
        let plus = Rect::from_min_size(
            pos2(x + 26.0 + off_val_w, notch.top() + 2.0),
            vec2(26.0, 26.0),
        );
        for (r, icon, id_key, enabled, delta) in [
            (
                minus,
                egui_phosphor::regular::MINUS,
                "fs-off-minus",
                self.lyrics_offset > -10,
                -1,
            ),
            (
                plus,
                egui_phosphor::regular::PLUS,
                "fs-off-plus",
                self.lyrics_offset < 10,
                1,
            ),
        ] {
            let resp = ui.interact(r, egui::Id::new(id_key), Sense::click());
            if resp.hovered() && enabled {
                p.rect_filled(r, ui::corner(8.0), ui::white(26));
            }
            ui::icon_center(
                p,
                r,
                icon,
                13.0,
                ui::scale_alpha(ui::white(255), if enabled { 0.7 } else { 0.3 }),
            );
            if resp.clicked() && enabled {
                self.apply_action(Action::SetLyricsOffset(self.lyrics_offset + delta));
            }
        }
        let v_resp = ui
            .interact(value, egui::Id::new("fs-off-reset"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if v_resp.hovered() {
            p.rect_filled(value, ui::corner(8.0), ui::white(26));
        }
        ui::text_center(
            p,
            value,
            &offset_label,
            fonts::time(12.0),
            if self.lyrics_offset == 0 {
                ui::white(235)
            } else {
                fs_accent(self.theme_mode, self.theme.accent_text)
            },
        );
        if v_resp.clicked() {
            self.apply_action(Action::SetLyricsOffset(0));
        }
        x += controls_w + 1.0;
        // Divider.
        p.rect_filled(
            Rect::from_center_size(pos2(x, cy), vec2(1.0, 14.0)),
            egui::CornerRadius::ZERO,
            ui::white(38),
        );
        x += 1.0;
        // Status icon + label, or loading spinner.
        let st_alpha = 0.7 * (0.35 + 0.65 * status_t);
        if status_kind == "loading" {
            let wrap = Rect::from_min_size(pos2(x, notch.top() + 2.0), vec2(26.0, 26.0));
            ui::spinner(
                p,
                wrap.center(),
                7.0,
                1.5,
                ui::white(178),
                (now * 0.9) as f32,
            );
        } else {
            let icon_rect = Rect::from_min_size(pos2(x, notch.top() + 2.0), vec2(26.0, 26.0));
            ui::icon_fill(
                p,
                icon_rect,
                egui_phosphor::fill::MUSIC_NOTE,
                16.0,
                ui::scale_alpha(ui::white(255), st_alpha),
            );
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(x + 26.0, notch.top() + 2.0),
                    vec2(status_tw + 4.0, 26.0),
                ),
                status_text,
                fonts::body(12.0),
                ui::scale_alpha(ui::white(255), st_alpha),
            );
        }
    }

    fn paint_loading_dots(&self, p: &egui::Painter, center: egui::Pos2, now: f64, color: Color32) {
        for i in 0..3 {
            let phase = if self.reduced() {
                0.0
            } else {
                ((now * 1.25) - i as f64 * 0.15).rem_euclid(1.0) as f32
            };
            let off = if phase < 0.5 {
                -(phase * 2.0 * std::f32::consts::PI).sin() * 4.0
            } else {
                0.0
            };
            let alpha = if phase < 0.5 {
                0.5 + 0.5 * (phase * 2.0 * std::f32::consts::PI).sin()
            } else {
                0.5
            };
            p.circle_filled(
                pos2(center.x + (i as f32 - 1.0) * 9.0, center.y + off),
                2.5,
                ui::scale_alpha(color, alpha),
            );
        }
    }

    fn paint_lyrics_stage(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        stage: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        let reduced = self.reduced();
        let center = stage.center();
        let Some(lyrics) = snap.lyrics.clone() else {
            // Loading state: 3 dots + "Finding lyrics…" (title 18/600 white).
            let dots_center = pos2(center.x, center.y - 4.0);
            self.paint_loading_dots(painter, dots_center, now, ui::white(178));
            ui::text_center(
                painter,
                Rect::from_center_size(pos2(center.x, center.y + 22.0), vec2(300.0, 24.0)),
                "Finding lyrics…",
                fonts::semibold(18.0),
                ui::white(255),
            );
            return;
        };
        if lyrics.lines.is_empty() {
            match lyrics.kind.as_str() {
                "instrumental" => {
                    ui::icon_center(
                        painter,
                        Rect::from_center_size(pos2(center.x, center.y - 40.0), vec2(28.0, 28.0)),
                        egui_phosphor::regular::WAVEFORM,
                        28.0,
                        ui::white(178),
                    );
                    ui::text_center(
                        painter,
                        Rect::from_center_size(pos2(center.x, center.y - 2.0), vec2(360.0, 24.0)),
                        "Instrumental",
                        fonts::semibold(18.0),
                        ui::white(255),
                    );
                    ui::text_center(
                        painter,
                        Rect::from_center_size(pos2(center.x, center.y + 22.0), vec2(360.0, 18.0)),
                        "This track has no lyrics.",
                        fonts::body(13.0),
                        ui::white(150),
                    );
                }
                "none" => {
                    ui::icon_center(
                        painter,
                        Rect::from_center_size(pos2(center.x, center.y - 40.0), vec2(28.0, 28.0)),
                        egui_phosphor::regular::MICROPHONE,
                        28.0,
                        ui::white(178),
                    );
                    ui::text_center(
                        painter,
                        Rect::from_center_size(pos2(center.x, center.y - 2.0), vec2(400.0, 24.0)),
                        "No lyrics for this track",
                        fonts::semibold(18.0),
                        ui::white(255),
                    );
                    ui::text_center(
                        painter,
                        Rect::from_center_size(pos2(center.x, center.y + 22.0), vec2(420.0, 18.0)),
                        "LRCLIB and Spotify did not return lyrics for this track.",
                        fonts::body(13.0),
                        ui::white(150),
                    );
                }
                _ => {
                    ui::text_center(
                        painter,
                        Rect::from_center_size(pos2(center.x, center.y - 26.0), vec2(360.0, 24.0)),
                        "Lyrics could not load",
                        fonts::semibold(18.0),
                        ui::white(255),
                    );
                    let raw_desc = lyrics
                        .message
                        .clone()
                        .or_else(|| self.lyrics_error.clone())
                        .unwrap_or_else(|| "Try again or check another track.".into());
                    let rate_hold = self.backend.rate_limit_hold();
                    let remaining = self.backend.rate_limit_remaining_secs();
                    let desc = format_error_message(&raw_desc, rate_hold, remaining);
                    let retry_label = retry_button_label("Retry", rate_hold, remaining);
                    let retry_enabled = retry_button_enabled(rate_hold, remaining);
                    ui::wrap_centered(
                        painter,
                        Rect::from_center_size(pos2(center.x, center.y + 6.0), vec2(420.0, 36.0)),
                        &desc,
                        fonts::body(13.0),
                        ui::white(150),
                    );
                    let btn_w =
                        (ui::text_width(ui, &retry_label, fonts::body(13.0)) + 54.0).max(96.0);
                    let btn =
                        Rect::from_center_size(pos2(center.x, center.y + 48.0), vec2(btn_w, 36.0));
                    let resp = ui.interact(
                        btn,
                        egui::Id::new("fs-lyrics-retry"),
                        if retry_enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    let resp = if retry_enabled {
                        resp.on_hover_cursor(CursorIcon::PointingHand)
                    } else {
                        resp
                    };
                    painter.rect_filled(
                        btn,
                        ui::corner(8.0),
                        ui::white(if retry_enabled { 31 } else { 18 }),
                    );
                    let fg = ui::white(if retry_enabled { 235 } else { 105 });
                    ui::icon_center(
                        painter,
                        Rect::from_min_size(pos2(btn.left() + 14.0, btn.top()), vec2(14.0, 36.0)),
                        egui_phosphor::regular::ARROW_CLOCKWISE,
                        14.0,
                        fg,
                    );
                    ui::text_left(
                        painter,
                        Rect::from_min_size(
                            pos2(btn.left() + 34.0, btn.top()),
                            vec2(btn.width() - 38.0, 36.0),
                        ),
                        &retry_label,
                        fonts::body(13.0),
                        fg,
                    );
                    if resp.clicked() && retry_enabled {
                        self.apply_action(Action::Retry);
                    }
                }
            }
            return;
        }

        // Active line from progress + offset.
        let progress = snap.player.progress_ms;
        let offset_ms = i64::from(self.lyrics_offset) * 1000;
        let t_now = progress as i64 + offset_ms;
        let timed = lyrics.kind == "line" || lyrics.kind == "word";
        let mut active: usize = 0;
        for (i, line) in lyrics.lines.iter().enumerate() {
            if timed && t_now >= line.start_ms as i64 {
                active = i;
            }
        }
        if self.lyrics_active_line != active {
            self.lyrics_active_line = active;
            self.lyrics_active_since = now;
        }
        let fade_in = if reduced {
            1.0
        } else {
            ui::progress(now, self.track_changed_at, 220.0)
        };

        // Layout lines: Montserrat SemiBold 32px, line-height 44.8, wrap at
        // stage width - 64; block height = 40 + rows * 44.8, top starts at 32.
        let text_w = (stage.width() - 64.0).max(120.0);
        let line_font = 32.0_f32;
        let layout_top = 32.0_f32;
        let pad_y = 20.0_f32;
        let row_h = 44.8_f32;

        struct Laid {
            galley: std::sync::Arc<egui::Galley>,
            top: f32,
            h: f32,
        }
        let mut laid: Vec<Laid> = Vec::with_capacity(lyrics.lines.len());
        let mut cursor = layout_top;
        for (idx, line) in lyrics.lines.iter().enumerate() {
            let next_start = lyrics
                .lines
                .get(idx + 1)
                .map_or(i64::MAX, |l| l.start_ms as i64);
            let line_end = (line.end_ms as i64)
                .max(next_start)
                .max(line.start_ms as i64 + 50);
            let _ = line_end;
            let exit_fade = if !timed {
                1.0
            } else {
                let end = (line.end_ms as i64).max(line.start_ms as i64 + 50);
                let line_cut = next_start.max(end);
                if t_now < line_cut {
                    1.0
                } else {
                    1.0 - ui::ease_out_calm(((t_now - line_cut) as f32 / 500.0).clamp(0.0, 1.0))
                }
            };

            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = text_w;
            job.wrap.max_rows = 4;
            job.wrap.break_anywhere = false;
            let format = |alpha: f32| egui::TextFormat {
                font_id: fonts::time(line_font),
                color: ui::scale_alpha(ui::white(255), alpha * (0.15 + 0.85 * fade_in)),
                line_height: Some(row_h),
                ..Default::default()
            };
            let base_fmt = format(0.3);
            let played_alpha = (0.3 + 0.7 * exit_fade) * (0.15 + 0.85 * fade_in);
            let played_fmt = format(played_alpha);
            if timed && exit_fade > 0.0 && t_now >= line.start_ms as i64 {
                if let Some(words) = &line.words {
                    if !words.is_empty() {
                        let parts: Vec<&str> = line.text.split(' ').collect();
                        if parts.len() == words.len() {
                            for (wi, w) in words.iter().enumerate() {
                                let wtext = parts[wi];
                                let wstart = w.start_ms as i64;
                                let wend = w.end_ms.max(w.start_ms) as i64;
                                if t_now >= wend {
                                    job.append(wtext, 0.0, played_fmt.clone());
                                } else if t_now <= wstart {
                                    job.append(wtext, 0.0, base_fmt.clone());
                                } else {
                                    let frac = ((t_now - wstart) as f32
                                        / (wend - wstart).max(1) as f32)
                                        .clamp(0.0, 1.0);
                                    let chars: Vec<char> = wtext.chars().collect();
                                    let cut = ((chars.len() as f32 * frac).floor() as usize)
                                        .min(chars.len());
                                    let played: String = chars[..cut].iter().collect();
                                    let rest: String = chars[cut..].iter().collect();
                                    if !played.is_empty() {
                                        job.append(&played, 0.0, played_fmt.clone());
                                    }
                                    if !rest.is_empty() {
                                        job.append(&rest, 0.0, base_fmt.clone());
                                    }
                                }
                                if wi + 1 < words.len() {
                                    job.append(" ", 0.0, base_fmt.clone());
                                }
                            }
                        } else {
                            let alpha = if t_now >= line.end_ms as i64 {
                                exit_fade
                            } else {
                                1.0
                            };
                            job.append(&line.text, 0.0, format(0.3 + 0.7 * alpha));
                        }
                    } else {
                        let alpha = if t_now >= line.end_ms as i64 {
                            exit_fade
                        } else {
                            1.0
                        };
                        job.append(&line.text, 0.0, format(0.3 + 0.7 * alpha));
                    }
                } else {
                    // Line-timed: reveal the line progressively.
                    let elapsed = (t_now - line.start_ms as i64).max(0) as f32;
                    let span = ((line.end_ms.saturating_sub(line.start_ms)).max(400)) as f32;
                    let solid = (-0.2 + 1.6 * (elapsed / span).clamp(0.0, 1.0)).clamp(0.0, 1.0);
                    let chars: Vec<char> = line.text.chars().collect();
                    let cut = ((chars.len() as f32 * solid).floor() as usize).min(chars.len());
                    if cut > 0 {
                        let a: String = chars[..cut].iter().collect();
                        job.append(&a, 0.0, played_fmt.clone());
                    }
                    if cut < chars.len() {
                        let b: String = chars[cut..].iter().collect();
                        job.append(&b, 0.0, base_fmt.clone());
                    }
                }
            } else {
                job.append(&line.text, 0.0, base_fmt.clone());
            }
            let galley = painter.layout_job(job);
            let rows = galley.rows.len().max(1) as f32;
            let h = 40.0 + rows * row_h;
            laid.push(Laid {
                galley,
                top: cursor,
                h,
            });
            cursor += h;
        }
        let content = cursor;

        // Max scroll includes the tail allowance from LyricsCanvas.
        let last = laid.last();
        let max_scroll = if let Some(l) = last {
            let tail = 1.0 - 0.37;
            let bottom = (l.top + l.h / 2.0 + stage.height() * tail - content)
                .max(stage.height() - content)
                .max(stage.height() * tail - l.h / 2.0)
                .max(0.0);
            (content + bottom.ceil() - stage.height()).max(0.0)
        } else {
            0.0
        };

        let active_center = laid.get(active).map_or(0.0, |l| l.top + l.h / 2.0);
        let target = (active_center - stage.height() * 0.37).clamp(0.0, max_scroll);
        if now > self.fs_free_until {
            if reduced {
                self.fs_scroll = target;
            } else {
                self.fs_scroll = ui::approach(self.fs_scroll, target, 7.0, self.dt);
            }
        }
        if ui.rect_contains_pointer(stage) {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.fs_scroll = (self.fs_scroll - wheel).clamp(0.0, max_scroll);
                self.fs_free_until = now + 6.0;
            }
        }
        self.fs_scroll = self.fs_scroll.clamp(0.0, max_scroll);

        let clip_p = painter.with_clip_rect(stage);
        let p = &clip_p;
        let text_x = stage.left() + 32.0;
        let mut click_seek: Option<u64> = None;
        for (i, l) in laid.iter().enumerate() {
            let screen_top = stage.top() + l.top - self.fs_scroll;
            if screen_top < stage.top() - l.h * 1.2 || screen_top > stage.bottom() + l.h * 1.2 {
                continue;
            }
            // Exit fade of the base line happens only after its white tokens fade;
            // keep the dim base at 30% while it is near the viewport.
            let cp = p.with_clip_rect(stage);
            cp.galley(
                pos2(text_x, screen_top + pad_y),
                l.galley.clone(),
                Color32::WHITE,
            );
            let rect =
                Rect::from_min_size(pos2(stage.left(), screen_top), vec2(stage.width(), l.h));
            let resp = ui.interact(rect, egui::Id::new(("fs-line", i)), Sense::click());
            if resp.clicked() {
                let start = lyrics.lines[i].start_ms as i64 - offset_ms;
                click_seek = Some(start.max(0) as u64);
            }
        }
        if let Some(ms) = click_seek {
            if let Err(e) = self.backend.seek(ms) {
                self.push_playback_error_toast("Could not seek", e);
            }
            self.fs_free_until = 0.0;
        }

        // Free scroll chip.
        if now < self.fs_free_until {
            let chip_text = "Lyrics scroll paused";
            let tw = ui::text_width(ui, chip_text, fonts::body(11.0)) + 20.0;
            let chip = Rect::from_center_size(
                pos2(stage.center().x, stage.bottom() - 22.0),
                vec2(tw, 24.0),
            );
            painter.rect_filled(chip, ui::corner(12.0), ui::black(140));
            ui::text_center(painter, chip, chip_text, fonts::body(11.0), ui::white(180));
        }

        // Top/bottom fog bands (approximating the blurred 4px backdrop fog).
        let top_fog = Rect::from_min_size(stage.min, vec2(stage.width(), 120.0));
        ui::blend_rect(
            painter,
            top_fog,
            0.0,
            ui::scale_alpha(ui::black(170), 0.55),
            ui::scale_alpha(ui::black(170), 0.0),
        );
        let bottom_fog = Rect::from_min_size(
            pos2(stage.left(), stage.bottom() - 150.0),
            vec2(stage.width(), 150.0),
        );
        ui::blend_rect(
            painter,
            bottom_fog,
            0.0,
            ui::scale_alpha(ui::black(170), 0.0),
            ui::scale_alpha(ui::black(170), 0.65),
        );
        let _ = Stroke::NONE;
    }
}

fn fs_accent(mode: ThemeMode, accent_text: spline_core::theme::Color) -> Color32 {
    if mode == ThemeMode::Light {
        Color32::from_rgb(0x9d, 0xbb, 0xff)
    } else {
        ui::c(accent_text)
    }
}

fn fullscreen_scale_ref(viewport_w: f32, viewport_h: f32) -> f32 {
    let width_limit = (viewport_w * 0.32) / 340.0;
    let height_limit = (viewport_h - 340.0) / 340.0;
    width_limit.min(height_limit).min(1.6).max(0.5)
}

fn provider_label(id: &str) -> String {
    if id == "spline-mock" || id == "spotify" || id == "auto" {
        return "Spotify".into();
    }
    match id {
        "spline-mock" => "Spline Mock".into(),
        "lrclib" => "LRCLIB".into(),
        other => other.to_string(),
    }
}

fn theme_dark_hint(_mode: ThemeMode) -> bool {
    true
}

// Unused import guard for ThemeMode when compiled on small feature sets.
#[allow(dead_code)]
fn _theme_mode(_m: ThemeMode) {}

fn paint_notch(p: &egui::Painter, rect: Rect, fill: Color32) {
    // Square top flush with the glass frame, rounded bottom corners, plus
    // concave fillets where the tab joins the top edge.
    let r = 11.0_f32.min(rect.height() * 0.5).min(rect.width() * 0.5);
    p.rect_filled(
        rect,
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: r.round() as u8,
            se: r.round() as u8,
        },
        fill,
    );
    // Small shoulder fillets widen the top edge like an SVG mask cutout.
    p.rect_filled(
        Rect::from_min_size(rect.min, vec2(rect.width(), r * 0.55)),
        egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: r.round() as u8,
            se: r.round() as u8,
        },
        fill,
    );
}

fn fs_lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

fn lyric_fill_fraction(line: &spline_core::models::LyricLine, progress_ms: i64) -> f32 {
    if let Some(words) = &line.words {
        if !words.is_empty() {
            let mut done = 0.0_f32;
            for word in words {
                let start = word.start_ms as i64;
                let end = word.end_ms.max(word.start_ms + 1) as i64;
                let word_progress =
                    ((progress_ms - start) as f32 / (end - start) as f32).clamp(0.0, 1.0);
                done += word_progress;
                if progress_ms < end {
                    return done / words.len() as f32;
                }
            }
            return 1.0;
        }
    }
    let start = line.start_ms as i64;
    let end = line.end_ms.max(line.start_ms + 1) as i64;
    ((progress_ms - start) as f32 / (end - start) as f32).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::fullscreen_scale_ref;

    #[test]
    fn cover_scale_matches_reference_at_1440_and_1024() {
        // 1440x900: 461 px cover (reference 461 px).
        let scale = fullscreen_scale_ref(1440.0, 900.0);
        assert!((scale * 340.0 - 460.8).abs() < 0.5, "scale={scale}");
        // 1024x700: about 325-328 px cover (reference about 325 px).
        let scale = fullscreen_scale_ref(1024.0, 700.0);
        let cover = (340.0 * scale).round();
        assert!((320.0..=331.0).contains(&cover), "cover={cover}");
        // Width-limited curve uses the full 0.32 ratio at both sizes.
        assert!(fullscreen_scale_ref(1024.0, 700.0) < 1.0);
        assert!(fullscreen_scale_ref(1440.0, 900.0) > 1.0);
    }
}
