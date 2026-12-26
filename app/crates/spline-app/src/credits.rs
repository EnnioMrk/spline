//! Track credits dialog: grouped roles and contributors from `track_credits`.

use eframe::egui::{self, pos2, vec2, CursorIcon, Rect, Sense};

use crate::app::{
    format_error_message, retry_button_enabled, retry_button_label, Snapshot, SplineApp,
};
use crate::fonts;
use crate::state::*;
use crate::ui;

impl SplineApp {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_credits_dialog(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        top: f32,
        _dlg: &mut DialogState,
        _snap: &Snapshot,
        _now: f64,
        track_uri: &str,
        track_name: &str,
    ) -> bool {
        let _ = (track_uri, track_name);
        let clip = painter.with_clip_rect(inner);
        let p = &clip;
        let mut action: Option<Action> = None;
        let mut y = top;
        match self.credits_cache.clone() {
            None => {
                ui::spinner(
                    p,
                    pos2(inner.center().x, y + 60.0),
                    9.0,
                    1.8,
                    ui::c(self.theme.text_3),
                    (self.now * 0.9) as f32,
                );
                ui::text_center(
                    p,
                    Rect::from_min_size(pos2(inner.left(), y + 82.0), vec2(inner.width(), 20.0)),
                    "Loading credits…",
                    fonts::body(12.5),
                    ui::c(self.theme.text_3),
                );
            }
            Some(Err(err)) => {
                let rate_hold = self.backend.rate_limit_hold();
                let remaining = self.backend.rate_limit_remaining_secs();
                let display = format_error_message(&err, rate_hold, remaining);
                let retry_label = retry_button_label("Try again", rate_hold, remaining);
                let retry_enabled = retry_button_enabled(rate_hold, remaining);
                ui::icon_center(
                    p,
                    Rect::from_min_size(pos2(inner.left(), y + 16.0), vec2(20.0, 20.0)),
                    egui_phosphor::regular::WARNING_CIRCLE,
                    18.0,
                    ui::c(self.theme.text_2),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(inner.left() + 26.0, y + 16.0),
                        vec2(inner.width() - 30.0, 20.0),
                    ),
                    "Could not load credits",
                    fonts::medium(14.0),
                    ui::c(self.theme.text),
                );
                let msg_h = ui::text_wrap(
                    p,
                    pos2(inner.left(), y + 44.0),
                    inner.width(),
                    4,
                    &display,
                    fonts::body(12.5),
                    ui::c(self.theme.text_3),
                );
                y += 44.0 + msg_h + 10.0;
                let bw = (ui::text_width(ui, &retry_label, fonts::body(13.0)) + 32.0)
                    .max(104.0)
                    .min(inner.width());
                let retry = Rect::from_min_size(pos2(inner.left(), y), vec2(bw, 32.0));
                let resp = ui.interact(
                    retry,
                    egui::Id::new("credits-retry"),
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
                    fonts::body(13.0),
                    if retry_enabled {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if resp.clicked() && retry_enabled {
                    self.apply_action(Action::Retry);
                }
            }
            Some(Ok(credits)) => {
                if credits.groups.is_empty() && credits.contributors.is_empty() {
                    ui::text_center(
                        p,
                        Rect::from_min_size(
                            pos2(inner.left(), y + 40.0),
                            vec2(inner.width(), 24.0),
                        ),
                        "No credits are available for this track.",
                        fonts::body(13.0),
                        ui::c(self.theme.text_3),
                    );
                }
                let groups = if credits.groups.is_empty() {
                    vec![spline_core::models::CreditGroup {
                        name: "Contributors".into(),
                        contributors: credits.contributors.clone(),
                    }]
                } else {
                    credits.groups.clone()
                };
                for group in &groups {
                    if y > inner.bottom() - 26.0 {
                        break;
                    }
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 18.0)),
                        &group.name.to_uppercase(),
                        fonts::semibold(10.5),
                        ui::c(self.theme.text_3),
                    );
                    y += 22.0;
                    for (ci, c) in group.contributors.iter().enumerate() {
                        if y > inner.bottom() - 24.0 {
                            break;
                        }
                        let row =
                            Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 28.0));
                        let clickable = c.uri.is_some() || c.url.is_some();
                        let resp = ui
                            .interact(
                                row,
                                egui::Id::new(("credit-row", &group.name, ci, &c.name)),
                                Sense::click(),
                            )
                            .on_hover_cursor(if clickable {
                                CursorIcon::PointingHand
                            } else {
                                CursorIcon::Default
                            });
                        if resp.hovered() && clickable {
                            p.rect_filled(row, ui::corner(6.0), ui::c(self.theme.hover));
                        }
                        // Small role pill on the left, name on the right.
                        let role_label = &c.role;
                        let role_w = ui::text_width(ui, role_label, fonts::body(11.0)) + 14.0;
                        let pill = Rect::from_min_size(
                            pos2(row.left(), row.center().y - 10.0),
                            vec2(role_w.min(row.width() * 0.42), 20.0),
                        );
                        p.rect_filled(pill, ui::corner(5.0), ui::c(self.theme.fill));
                        ui::text_center(
                            p,
                            pill,
                            role_label,
                            fonts::body(11.0),
                            ui::c(self.theme.text_2),
                        );
                        let name_x = pill.right() + 10.0;
                        let name_w = (row.right() - name_x - 6.0).max(40.0);
                        ui::text_left(
                            p,
                            Rect::from_min_size(pos2(name_x, row.top()), vec2(name_w, 28.0)),
                            &c.name,
                            fonts::body(13.0),
                            if clickable {
                                ui::c(self.theme.accent_text)
                            } else {
                                ui::c(self.theme.text)
                            },
                        );
                        if c.has_ai_attribution {
                            let ai = Rect::from_min_size(
                                pos2(name_x, row.bottom() - 18.0),
                                vec2(74.0, 14.0),
                            );
                            ui::badge(
                                p,
                                ai.min,
                                "AI",
                                ui::scale_alpha(ui::c(self.theme.accent), 0.2),
                                ui::c(self.theme.accent_text),
                            );
                        }
                        if resp.clicked() && clickable {
                            if let Some(uri) = &c.uri {
                                if let Some(id) = uri.strip_prefix("spotify:artist:") {
                                    action = Some(Action::Navigate(Route::Artist(id.to_string())));
                                } else if let Some(url) = &c.url {
                                    action = Some(Action::OpenLink(url.clone()));
                                }
                            } else if let Some(url) = &c.url {
                                action = Some(Action::OpenLink(url.clone()));
                            }
                        }
                        y += 30.0;
                    }
                    y += 8.0;
                }
                if !credits.sources.is_empty() && y < inner.bottom() - 20.0 {
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 16.0)),
                        &format!("Sources: {}", credits.sources.join(", ")),
                        fonts::body(11.5),
                        ui::c(self.theme.text_3),
                    );
                }
            }
        }
        let close = Rect::from_min_size(
            pos2(inner.right() - 72.0, inner.bottom() - 40.0),
            vec2(72.0, 38.0),
        );
        let cresp = ui
            .interact(close, egui::Id::new("credits-close"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        painter.rect_filled(
            close,
            ui::corner(8.0),
            if cresp.hovered() {
                ui::c(self.theme.border_strong)
            } else {
                ui::c(self.theme.fill)
            },
        );
        ui::text_center(
            painter,
            close,
            "Close",
            fonts::body(13.0),
            ui::c(self.theme.text),
        );
        if cresp.clicked() {
            return false;
        }
        if let Some(act) = action {
            self.dialog = None;
            self.apply_action(act);
            return false;
        }
        true
    }
}
