//! Queue drawer on the right side of the page panel.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense, Stroke};
use spline_core::models::QueueItem;
use spline_core::theme::ThemeMode;

use crate::app::{format_time, Snapshot, SplineApp};
use crate::fonts;
use crate::state::*;
use crate::ui;

impl SplineApp {
    pub fn paint_queue(&mut self, ui: &mut egui::Ui, snap: &Snapshot, page: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let t = ui::ease_out_calm(self.queue_t);
        if t <= 0.005 {
            return;
        }
        // The current track is the first row; reset to it when the drawer opens.
        if self.queue_open && !self.queue_was_open {
            self.queue_scroll.offset = 0.0;
            self.queue_scroll.vel = 0.0;
        }
        self.queue_was_open = self.queue_open;
        let width = if page.width() < 700.0 {
            380.0_f32.min(page.width() - 20.0)
        } else {
            440.0
        };
        let slide = (1.0 - t) * 446.0;
        let drawer = Rect::from_min_size(
            pos2(page.right() - width + slide, page.top()),
            vec2(width, page.height()),
        );
        let painter = ui.painter().clone();
        let p = &painter.with_clip_rect(Rect::from_min_max(
            page.min,
            pos2(page.right() + 6.0, page.bottom()),
        ));
        // Soft divider edge on the left side.
        p.rect_filled(
            Rect::from_min_size(
                pos2(drawer.left() - 1.0, drawer.top() + 12.0),
                vec2(1.0, drawer.height() - 24.0),
            ),
            egui::CornerRadius::ZERO,
            ui::scale_alpha(ui::c(self.theme.border), t),
        );

        // Header: title + track count, right shuffle / repeat / clear actions.
        let head = Rect::from_min_size(
            drawer.min + vec2(12.0, 12.0),
            vec2(drawer.width() - 24.0, 50.0),
        );
        let queue_count = if self.state_is("empty") {
            0
        } else {
            usize::from(snap.queue.current.is_some()) + snap.queue.next.len()
        };
        ui::text_left(
            p,
            Rect::from_min_size(head.min, vec2(head.width() - 140.0, 22.0)),
            crate::i18n::t(&self.settings.language, "Queue"),
            fonts::semibold(16.0),
            ui::scale_alpha(ui::c(self.theme.text), t),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(head.left(), head.top() + 20.0),
                vec2(head.width() - 140.0, 16.0),
            ),
            &format!("{queue_count} tracks"),
            fonts::body(12.0),
            ui::scale_alpha(ui::c(self.theme.text_3), t),
        );
        let hit_drawer = ui.interact(
            drawer,
            egui::Id::new("queue-drawer-surface"),
            Sense::click_and_drag(),
        );
        let actions: [(&str, &str, &str); 3] = [
            (egui_phosphor::regular::SHUFFLE, "queue-shuffle", "Shuffle"),
            (egui_phosphor::regular::REPEAT, "queue-repeat", "Repeat"),
            (egui_phosphor::regular::TRASH, "queue-clear", "Clear queue"),
        ];
        for (i, (icon, id_key, tip)) in actions.iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(head.right() - 112.0 + i as f32 * 38.0, head.top() + 4.0),
                vec2(36.0, 32.0),
            );
            let resp = ui
                .interact(r, egui::Id::new(*id_key), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                p.rect_filled(r, ui::corner(7.0), ui::white(20));
                self.tip(ui, tip, r);
            }
            let active = match *id_key {
                "queue-shuffle" => snap.player.shuffle,
                "queue-repeat" => snap.player.repeat != "off",
                _ => false,
            };
            ui::icon_center(
                p,
                r,
                icon,
                16.0,
                if active {
                    ui::c(self.theme.accent_text)
                } else {
                    ui::c(self.theme.text_2)
                },
            );
            if resp.clicked() {
                match *id_key {
                    "queue-shuffle" => {
                        let r = self.backend.set_shuffle(!snap.player.shuffle);
                        let _ = self.act(r, "Could not change shuffle");
                    }
                    "queue-repeat" => {
                        let mode = crate::app::next_repeat(&snap.player.repeat);
                        let r = self.backend.set_repeat(mode);
                        let _ = self.act(r, "Could not change repeat");
                    }
                    _ => {
                        if !self.queue_clear_pending {
                            self.queue_clear_pending = true;
                        }
                    }
                }
            }
        }

        // Scroll region.
        let list = Rect::from_min_max(
            pos2(drawer.left() + 10.0, head.bottom() + 4.0),
            pos2(drawer.right() - 10.0, drawer.bottom() - 10.0),
        );
        if ui.rect_contains_pointer(list) && self.queue_drag.is_none() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.queue_scroll.scroll_by(-wheel, now);
            }
        }
        self.queue_scroll.step_inertia(self.dt);
        let loading = snap.queue.loading || self.state_is("loading");
        if loading {
            self.paint_queue_skeleton(p, list, now);
            return;
        }
        let empty_override = self.state_is("empty");
        let current = if empty_override {
            None
        } else {
            snap.queue.current.clone()
        };
        let next = if empty_override {
            Vec::new()
        } else {
            snap.queue.next.clone()
        };
        if current.is_none() && next.is_empty() {
            let center_x = list.center().x;
            let cy = list.top() + 120.0;
            let icon = Rect::from_center_size(pos2(center_x, cy), vec2(56.0, 56.0));
            p.circle_filled(icon.center(), 28.0, ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                icon,
                egui_phosphor::regular::QUEUE,
                24.0,
                ui::c(self.theme.text_2),
            );
            p.text(
                pos2(center_x, cy + 46.0),
                egui::Align2::CENTER_CENTER,
                "Queue is empty",
                fonts::medium(16.0),
                ui::c(self.theme.text),
            );
            p.text(
                pos2(center_x, cy + 68.0),
                egui::Align2::CENTER_CENTER,
                "Play something to fill the queue.",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            return;
        }

        // Build row list: current then next.
        let mut rows: Vec<(QueueItem, bool)> = Vec::new();
        if let Some(c) = current {
            rows.push((c, true));
        }
        for item in next {
            rows.push((item, false));
        }
        let row_h = 74.0;
        let total_h = rows.len() as f32 * row_h + 60.0;
        self.queue_scroll.max = (total_h - list.height()).max(0.0);
        self.queue_scroll.offset = self.queue_scroll.offset.clamp(0.0, self.queue_scroll.max);
        let lp = painter.with_clip_rect(list);
        let mut pending_remove_row: Option<usize> = None;
        let mut hovered_grip: Option<usize> = None;

        // Pending removal collapses sibling rows upward during the 180 ms fade.
        let pending_remove: Option<(usize, f64)> =
            self.queue_remove_pending
                .as_ref()
                .and_then(|(qid, due, _, _)| {
                    rows.iter()
                        .position(|(it, _)| &it.queue_id == qid)
                        .map(|idx| (idx, *due))
                });
        // Drag reorder target and placeholder gap.
        let drag_from = self.queue_drag;
        let drag_target = if drag_from.is_some() {
            self.queue_drag_target = ui.ctx().pointer_interact_pos().map(|pos| {
                let rel = ((pos.y - list.top() + self.queue_scroll.offset - 2.0) / row_h).floor();
                rel.clamp(0.0, (rows.len().saturating_sub(1)) as f32) as usize
            });
            self.queue_drag_target
        } else {
            None
        };
        if let (Some(from), Some(target)) = (drag_from, drag_target) {
            let gap_y = list.top() + target as f32 * row_h - self.queue_scroll.offset;
            if gap_y + row_h > list.top() && gap_y < list.bottom() {
                let gap = Rect::from_min_size(
                    pos2(list.left() + 4.0, gap_y + 2.0),
                    vec2(list.width() - 8.0, 64.0),
                );
                lp.rect_filled(
                    gap,
                    ui::corner(8.0),
                    ui::scale_alpha(ui::c(self.theme.accent), 0.10),
                );
                ui::outline_rect(
                    &lp,
                    gap,
                    8.0,
                    ui::scale_alpha(ui::c(self.theme.accent), 0.5),
                );
            }
            let _ = from;
        }

        for (i, (item, is_current)) in rows.iter().enumerate() {
            let removing = self
                .queue_remove_pending
                .as_ref()
                .is_some_and(|(qid, _, _, _)| qid == &item.queue_id);
            if removing {
                pending_remove_row = Some(i);
            }
            let mut y = list.top() + i as f32 * row_h - self.queue_scroll.offset;
            if let Some((pi, due)) = pending_remove {
                if i > pi {
                    let collapse = ((due - now) / 0.18).clamp(0.0, 1.0) as f32;
                    y -= row_h * (1.0 - collapse);
                }
            }
            if let (Some(from), Some(target)) = (drag_from, drag_target) {
                if from < target && i > from && i <= target {
                    y -= row_h;
                } else if from > target && i >= target && i < from {
                    y += row_h;
                }
            }
            if y + row_h < list.top() - 4.0 || y > list.bottom() + 4.0 {
                continue;
            }
            let outer = Rect::from_min_size(pos2(list.left(), y + 2.0), vec2(list.width(), 64.0));
            let row = Rect::from_min_size(outer.min, vec2(outer.width(), 64.0));
            let mut row_alpha = 1.0;
            let mut row_shift = 0.0;
            if let Some((_, due, _, _)) = &self.queue_remove_pending {
                if removing {
                    let remain = ((due - now) / 0.18).clamp(0.0, 1.0) as f32;
                    row_alpha = remain;
                    row_shift = -6.0 * (1.0 - remain);
                }
            }
            let resp = ui
                .interact(
                    row,
                    egui::Id::new(("queue-row", i, &item.queue_id)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let mut draw = row.translate(vec2(row_shift, 0.0));
            if let Some(drag_from) = self.queue_drag {
                if drag_from == i {
                    if let Some(pos) = ui.ctx().pointer_interact_pos() {
                        draw = Rect::from_center_size(pos2(draw.center().x, pos.y), draw.size());
                    }
                }
            }
            let bg = if *is_current {
                ui::c(self.theme.fill)
            } else if resp.hovered() {
                ui::c(self.theme.fill_subtle)
            } else if self.queue_drag == Some(i) {
                ui::c(self.theme.elevated)
            } else {
                Color32::TRANSPARENT
            };
            if bg != Color32::TRANSPARENT {
                lp.rect_filled(draw, ui::corner(8.0), ui::scale_alpha(bg, row_alpha));
            }
            let art_x = draw.left() + 8.0;
            let art = Rect::from_min_size(pos2(art_x, draw.top() + 8.0), vec2(48.0, 48.0));
            if let Some(tex) = self.covers.get(&ctx, &item.track.cover) {
                ui::rounded_image(
                    &lp,
                    art,
                    8.0,
                    tex.id(),
                    ui::white((row_alpha * 255.0) as u8),
                    4,
                );
            } else {
                lp.rect_filled(art, ui::corner(8.0), ui::c(self.theme.panel));
            }
            let text_x = art.right() + 16.0;
            let duration_x = row.right() - 116.0;
            let title_col = ui::c(self.theme.text);
            let artist_col = ui::c(self.theme.text_2);
            ui::text_left(
                &lp,
                Rect::from_min_size(
                    pos2(text_x, draw.top() + 12.4),
                    vec2((duration_x - text_x).max(40.0), 19.2),
                ),
                &item.track.name,
                fonts::body(16.0),
                ui::scale_alpha(title_col, row_alpha),
            );
            let mut artist_x = text_x;
            if item.track.explicit {
                ui::explicit_badge(
                    &lp,
                    pos2(artist_x + 6.5, draw.top() + 33.6 + 9.0),
                    13.0,
                    ui::c(self.theme.fill_strong),
                    ui::c(self.theme.text_2),
                );
                artist_x += 18.0;
            }
            ui::text_left(
                &lp,
                Rect::from_min_size(
                    pos2(artist_x, draw.top() + 33.6),
                    vec2((duration_x - artist_x).max(40.0), 18.0),
                ),
                &item
                    .track
                    .artists
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                fonts::body(15.0),
                ui::scale_alpha(artist_col, row_alpha),
            );
            ui::text_right(
                &lp,
                Rect::from_min_size(pos2(duration_x, draw.top()), vec2(52.0, 64.0)),
                &format_time(item.track.duration_ms),
                fonts::body(14.0),
                ui::scale_alpha(ui::c(self.theme.text_3), row_alpha),
            );
            // Hover controls: grip + remove. Hidden when the backend cannot do them.
            let can_remove = snap.queue.can_undo_remove || snap.queue.can_reorder;
            if resp.hovered() && !*is_current && !removing && (can_remove || snap.queue.can_reorder)
            {
                let remove_rect = Rect::from_center_size(
                    pos2(row.right() - 16.0, row.center().y),
                    vec2(28.0, 28.0),
                );
                let grip_rect = Rect::from_center_size(
                    pos2(row.right() - 46.0, row.center().y),
                    vec2(28.0, 28.0),
                );
                if snap.queue.can_undo_remove {
                    let r_resp = ui
                        .interact(
                            remove_rect,
                            egui::Id::new(("queue-remove", i, &item.queue_id)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if r_resp.hovered() {
                        lp.rect_filled(remove_rect, ui::corner(6.0), ui::c(self.theme.fill));
                    }
                    ui::icon_center(
                        &lp,
                        remove_rect,
                        egui_phosphor::regular::X,
                        15.0,
                        if r_resp.hovered() {
                            ui::c(self.theme.text)
                        } else {
                            ui::c(self.theme.text_3)
                        },
                    );
                    if r_resp.clicked() {
                        self.apply_action(Action::QueueRemove(item.queue_id.clone()));
                    }
                }
                if snap.queue.can_reorder {
                    let g_resp = ui.interact(
                        grip_rect,
                        egui::Id::new(("queue-grip", i, &item.queue_id)),
                        Sense::drag(),
                    );
                    hovered_grip = Some(i);
                    if g_resp.drag_started() {
                        self.queue_drag = Some(i);
                    }
                    lp.rect_filled(
                        grip_rect.translate(vec2(6.0, 0.0)),
                        ui::corner(6.0),
                        ui::c(self.theme.fill),
                    );
                    ui::icon_center(
                        &lp,
                        grip_rect.translate(vec2(6.0, 0.0)),
                        egui_phosphor::regular::DOTS_SIX_VERTICAL,
                        17.0,
                        ui::c(self.theme.text_2),
                    );
                }
            }
            // Click plays the row.
            if resp.clicked() && !removing {
                let ctx_uri = if snap.queue.context_uri.is_empty() {
                    None
                } else {
                    Some(snap.queue.context_uri.as_str())
                };
                self.play_context(&item.track.uri, ctx_uri);
            }
            if resp.secondary_clicked() {
                let menu = self.track_menu(&item.track, "queue", None);
                let pos = resp.interact_pointer_pos().unwrap_or(row.center());
                self.open_context_menu(pos, menu, now);
            }
            // Track menu button on hover is not added; right-click covers the menu.
            if resp.hovered() {
                self.tip(ui, &item.track.name, row);
            }
        }
        // Handle drag release reorder.
        if let Some(from) = self.queue_drag {
            let still_down = ui.ctx().input(|i| i.pointer.primary_down());
            if !still_down {
                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                    let rel = ((pos.y - list.top() + self.queue_scroll.offset - 2.0) / row_h)
                        .floor() as isize;
                    let to = rel.clamp(0, rows.len() as isize - 1) as usize;
                    if to != from && snap.queue.can_reorder {
                        match self.backend.queue_reorder(from, to) {
                            Ok(_) => {}
                            Err(e) if crate::backend_worker::is_loading_error(&e) => {
                                self.queue_reorder_pending = Some((from, to));
                            }
                            Err(e) => {
                                self.push_toast("Could not reorder queue", e, None, None);
                            }
                        }
                    }
                }
                self.queue_drag = None;
                self.queue_drag_target = None;
            } else if let Some(pos_y) = ui.ctx().pointer_interact_pos().map(|p| p.y) {
                // Auto-scroll near edges.
                if pos_y < list.top() + 30.0 {
                    self.queue_scroll.scroll_by(-6.0, now);
                } else if pos_y > list.bottom() - 30.0 {
                    self.queue_scroll.scroll_by(6.0, now);
                }
            }
        }
        let _ = (pending_remove_row, hovered_grip, hit_drawer);

        // End of queue label.
        let end_y = list.top() + rows.len() as f32 * row_h - self.queue_scroll.offset + 12.0;
        if end_y < list.bottom() - 10.0 && end_y > list.top() {
            ui::text_center(
                &lp,
                Rect::from_min_size(pos2(list.left(), end_y), vec2(list.width(), 24.0)),
                "End of queue",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
        }

        let mut sc = std::mem::take(&mut self.queue_scroll);
        ui::overlay_scrollbar(
            ui,
            &painter,
            list,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.queue_scroll = sc;
        let _ = Stroke::NONE;
    }

    fn paint_queue_skeleton(&self, p: &egui::Painter, list: Rect, now: f64) {
        let base = ui::c(self.theme.panel);
        for i in 0..5 {
            let y = list.top() + 8.0 + i as f32 * 74.0;
            ui::skeleton_rect(
                p,
                Rect::from_min_size(pos2(list.left() + 8.0, y + 8.0), vec2(48.0, 48.0)),
                8.0,
                base,
                now,
            );
            ui::skeleton_rect(
                p,
                Rect::from_min_size(pos2(list.left() + 72.0, y + 14.0), vec2(180.0, 14.0)),
                4.0,
                base,
                now,
            );
            ui::skeleton_rect(
                p,
                Rect::from_min_size(pos2(list.left() + 72.0, y + 34.0), vec2(120.0, 12.0)),
                4.0,
                base,
                now,
            );
        }
    }
}
