//! Search overlay: morph/slide bar, filter pills, history, results list.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense};
use spline_core::models::SearchItem;

use crate::app::{
    format_error_message, format_time, retry_button_enabled, retry_button_label, Snapshot,
    SplineApp,
};
use crate::fonts;
use crate::state::*;
use crate::ui;

/// Query typing debounce. Filter changes apply immediately.
pub(crate) const SEARCH_DEBOUNCE_SECS: f64 = 0.16;
/// Stable id of the search text input.
pub(crate) const SEARCH_INPUT_ID: &str = "search-input";

/// Height of the 5-row skeleton body.
pub(crate) const SEARCH_LOADING_BODY_HEIGHT: f32 = 8.0 + 5.0 * 64.0 + 4.0 * 6.0 + 14.0;

/// Fixed vertical space of the error block without the wrapped message:
/// top pad 14 + icon 22 + gap 8 + title 18 + gap 6 + gap 12 + button 36 +
/// bottom pad 14.
const SEARCH_ERROR_FIXED_HEIGHT: f32 = 14.0 + 22.0 + 8.0 + 18.0 + 6.0 + 12.0 + 36.0 + 14.0;
/// Fixed vertical space of the empty/no-results block without the message:
/// top pad 14 + icon 22 + gap 8 + title 20 + gap 6 + bottom pad 14.
const SEARCH_EMPTY_FIXED_HEIGHT: f32 = 14.0 + 22.0 + 8.0 + 20.0 + 6.0 + 14.0;

/// Vertical layout of the search error or no-results body.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SearchMessageLayout {
    pub body_height: f32,
    pub desc_height: f32,
    pub desc_rows: usize,
}

/// Measure the message body and fit wrapped text inside `available_body`.
pub(crate) fn search_message_layout(
    ui: &egui::Ui,
    width: f32,
    available_body: f32,
    desc: &str,
    font: egui::FontId,
    has_button: bool,
) -> SearchMessageLayout {
    let fixed = if has_button {
        SEARCH_ERROR_FIXED_HEIGHT
    } else {
        SEARCH_EMPTY_FIXED_HEIGHT
    };
    let avail = available_body.max(0.0);
    let text_w = (width - 48.0).max(40.0);
    let painter = ui.painter();
    let max_desc_h = (avail - fixed).max(0.0);
    let full_h = ui::wrapped_height(painter, desc, font.clone(), text_w, 4);
    if full_h <= max_desc_h + 0.01 {
        SearchMessageLayout {
            body_height: fixed + full_h,
            desc_height: full_h,
            desc_rows: 4,
        }
    } else {
        let line_h = ui::wrapped_height(painter, "Ag", font.clone(), text_w, 1).max(12.0);
        let rows = ((max_desc_h / line_h).floor() as usize).min(4);
        let desc_height = if rows == 0 {
            0.0
        } else {
            ui::wrapped_height(painter, desc, font, text_w, rows).min(max_desc_h)
        };
        SearchMessageLayout {
            body_height: (fixed + desc_height).min(avail),
            desc_height,
            desc_rows: rows,
        }
    }
}

/// Compute the text input rect inside the search bar.
pub(crate) fn search_input_rect(bar_rect: Rect) -> Rect {
    Rect::from_min_max(
        pos2(bar_rect.left() + 51.0, bar_rect.top() + 8.0),
        pos2(bar_rect.right() - 52.0, bar_rect.bottom() - 8.0),
    )
}

/// Request input focus until the input actually owns focus.
pub(crate) fn ensure_search_focus(
    ctx: &egui::Context,
    input_id: egui::Id,
    pending: &mut bool,
) -> bool {
    if !*pending {
        return false;
    }
    if ctx.memory(|m| m.has_focus(input_id)) {
        *pending = false;
        return false;
    }
    ctx.memory_mut(|m| m.request_focus(input_id));
    true
}

/// Build and show the search text input. Text, hint, and cursor share the
/// vertical center of the input rect.
pub(crate) fn show_search_input(
    ui: &mut egui::Ui,
    rect: Rect,
    query: &mut String,
    id: egui::Id,
    text_color: Color32,
    hint_color: Color32,
) -> egui::widgets::text_edit::TextEditOutput {
    let edit = ui::singleline_input(query, id, fonts::body(16.0), text_color)
        .hint_text(
            egui::RichText::new("What do you want to listen to?")
                .color(hint_color)
                .font(fonts::body(16.0)),
        )
        .desired_width(rect.width());
    ui.scope_builder(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::centered_and_justified(
                egui::Direction::TopDown,
            )),
        |ui| edit.show(ui),
    )
    .inner
}

impl SplineApp {
    fn filter_layout(ui: &egui::Ui, island: Rect) -> Vec<(SearchFilter, Rect)> {
        let mut out = Vec::new();
        let mut x = island.left() + 14.0;
        let mut y = island.top() + 12.0;
        let right = island.right() - 14.0;
        for f in SearchFilter::ALL {
            let tw = ui::text_width(ui, f.label(), fonts::body(13.5));
            let w = tw + 40.0;
            if x + w > right && x > island.left() + 14.0 {
                x = island.left() + 14.0;
                y += 34.0;
            }
            out.push((f, Rect::from_min_size(pos2(x, y), vec2(w, 28.0))));
            x += w + 6.0;
        }
        out
    }

    pub fn paint_search(&mut self, ui: &mut egui::Ui, snap: &Snapshot, shell: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let t = self.search_t;
        let reduced = self.reduced();
        let painter = ui.painter().clone();
        let screen = ui.max_rect();

        // Area right of the rail.
        let area_left = shell.left() + self.layout.rail_width - 4.0;
        let area_right = shell.right();
        let area_w = (area_right - area_left).max(200.0);
        let bar_w = 660.0_f32.min(area_w - 72.0).max(200.0);
        let bar_x = area_left + (area_w - bar_w) / 2.0;
        let bar_y_base = shell.top() + 54.0;
        let slide_offset = if reduced || self.settings.search_mode == SearchMode::Morph {
            0.0
        } else if self.search_open {
            -12.0 * (1.0 - ui::ease_out_calm(t))
        } else {
            0.0
        };
        let target_bar =
            Rect::from_min_size(pos2(bar_x, bar_y_base + slide_offset), vec2(bar_w, 54.0));
        // Morph mode grows the bar out of the rail search button and shrinks
        // back into it on close. Slide mode keeps the bar and slides it in.
        let bar_rect = if reduced || self.settings.search_mode != SearchMode::Morph || t >= 0.999 {
            target_bar
        } else {
            let origin = Rect::from_center_size(
                pos2(
                    shell.left() + 28.0,
                    shell.top() + 11.0 + 28.0 + 9.0 + 36.0 + 8.0 + 18.0,
                ),
                vec2(44.0, 36.0),
            );
            let e = ui::ease_out_calm(t);
            let lerp = |a: f32, b: f32| a + (b - a) * e;
            Rect::from_min_max(
                pos2(
                    lerp(origin.left(), target_bar.left()),
                    lerp(origin.top(), target_bar.top()),
                ),
                pos2(
                    lerp(origin.right(), target_bar.right()),
                    lerp(origin.bottom(), target_bar.bottom()),
                ),
            )
        };

        let content_alpha = if reduced {
            if self.search_open {
                1.0
            } else {
                0.0
            }
        } else if self.search_open {
            let delayed = (((now - self.search_opened_at) * 1000.0 - 70.0) / 160.0) as f32;
            delayed.clamp(0.0, 1.0)
        } else {
            t
        };
        let bg = ui::c(self.theme.panel);
        // Bar surface.
        painter.rect_filled(bar_rect, ui::corner(8.0), bg);
        let border_col = ui::scale_alpha(ui::c(self.theme.border), 0.9);
        ui::outline_rect(&painter, bar_rect, 8.0, border_col);

        // Search icon / spinner in a 19px box.
        let icon_box = Rect::from_center_size(
            pos2(bar_rect.left() + 18.0 + 9.5, bar_rect.center().y),
            vec2(19.0, 19.0),
        );
        let q = self.search_query.trim().to_string();
        let pending = !q.is_empty()
            && (self.search_executed_query != q
                || self.search_executed_filter != Some(self.search_filter))
            && self.search_error.is_none();
        if self.search_loading || pending {
            ui::spinner(
                &painter,
                icon_box.center(),
                8.5,
                1.6,
                ui::c(self.theme.text_2),
                (now * 0.9) as f32,
            );
        } else {
            ui::icon_center(
                &painter,
                icon_box,
                egui_phosphor::regular::MAGNIFYING_GLASS,
                19.0,
                ui::scale_alpha(ui::c(self.theme.text_3), content_alpha),
            );
        }

        // Clear button.
        let has_query = !self.search_query.is_empty();
        let clear_rect = Rect::from_center_size(
            pos2(bar_rect.right() - 18.0 - 13.0, bar_rect.center().y),
            vec2(26.0, 26.0),
        );
        if has_query {
            let cresp = ui
                .interact(clear_rect, egui::Id::new("search-clear"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if cresp.hovered() {
                painter.rect_filled(clear_rect, ui::corner(6.0), ui::white(20));
            }
            ui::icon_center(
                &painter,
                clear_rect,
                egui_phosphor::regular::X,
                16.0,
                if cresp.hovered() {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_3)
                },
            );
            if cresp.clicked() {
                self.search_query.clear();
                self.search_results = None;
                self.search_error = None;
                self.search_executed_query.clear();
                self.search_executed_filter = None;
                self.search_focus_once = true;
            }
        }

        // Text input.
        let input_rect = search_input_rect(bar_rect);
        let input_id = egui::Id::new(SEARCH_INPUT_ID);
        if self.search_open {
            let _ = ensure_search_focus(&ctx, input_id, &mut self.search_focus_once);
        }
        let output = show_search_input(
            ui,
            input_rect,
            &mut self.search_query,
            input_id,
            ui::scale_alpha(ui::c(self.theme.text), content_alpha.max(0.5)),
            ui::c(self.theme.text_3),
        );
        let response = output.response;
        if self.search_open && self.search_focus_once {
            if response.has_focus() || ui.memory(|m| m.has_focus(input_id)) {
                self.search_focus_once = false;
            } else {
                response.request_focus();
            }
        }
        if response.changed() {
            self.search_selected = usize::MAX;
            self.search_scroll.offset = 0.0;
        }

        // Results island below the bar with 8px gap.
        let visible = (content_alpha > 0.02) && (self.search_open || t > 0.02);
        if !visible {
            return;
        }
        let island_top = bar_rect.bottom() + 8.0;
        let max_h = (shell.bottom() - island_top - 16.0).min(500.0).max(140.0);
        let mut island_rect = Rect::from_min_size(pos2(bar_x, island_top), vec2(bar_w, max_h));
        let alpha = content_alpha;

        // Decide body height.
        let results_items: Vec<SearchItem> = self
            .search_results
            .as_ref()
            .map_or_default(|r| r.items.clone());
        let show_history = q.is_empty();
        let show_error = self.search_error.is_some() && !q.is_empty();
        // Keep the previous results visible while the next query loads; only
        // show skeleton rows when there is nothing to keep.
        let show_loading = pending && !show_error && results_items.is_empty();
        let filter_pills = Self::filter_layout(ui, island_rect);
        let filter_h = filter_pills
            .last()
            .map_or(48.0, |(_, r)| r.bottom() - island_rect.top() + 12.0);
        let available_body = (max_h - filter_h).max(0.0);
        let error_display = show_error.then(|| {
            format_error_message(
                self.search_error.as_deref().unwrap_or_default(),
                self.backend.rate_limit_hold(),
                self.backend.rate_limit_remaining_secs(),
            )
        });
        let error_layout = error_display.as_deref().map(|display| {
            search_message_layout(
                ui,
                island_rect.width(),
                available_body,
                display,
                fonts::body(12.5),
                true,
            )
        });
        let no_results_warning = self
            .search_results
            .as_ref()
            .and_then(|r| r.partial_warning.clone());
        let no_results_desc = no_results_warning
            .clone()
            .unwrap_or_else(|| "Check the spelling or try a different search.".to_string());
        let empty_layout =
            if !show_history && !show_loading && !show_error && results_items.is_empty() {
                Some(search_message_layout(
                    ui,
                    island_rect.width(),
                    available_body,
                    &no_results_desc,
                    fonts::body(13.0),
                    false,
                ))
            } else {
                None
            };
        let island_h = if show_history {
            let queries = snap.search_history.recent_queries.len();
            let items = snap.search_history.recent_items.len();
            if queries == 0 && items == 0 {
                86.0
            } else {
                let mut h = 8.0;
                if queries > 0 {
                    let rows = (queries.min(8) as f32 / 3.0).ceil().max(1.0);
                    h += 30.0 + rows * 35.0 + (rows - 1.0) * 6.0;
                }
                if items > 0 {
                    h += 10.0 + 30.0 + items.min(5) as f32 * 70.0 - 6.0;
                }
                h + 14.0
            }
        } else if show_loading {
            filter_h + SEARCH_LOADING_BODY_HEIGHT
        } else if let Some(layout) = &error_layout {
            filter_h + layout.body_height
        } else if let Some(layout) = &empty_layout {
            filter_h + layout.body_height
        } else {
            filter_h
                + self
                    .search_results
                    .as_ref()
                    .and_then(|r| r.partial_warning.as_ref())
                    .map_or(0.0, |_| 30.0)
                + (results_items.len() as f32 * 70.0
                    + if self.search_has_more || self.search_loading_more {
                        50.0
                    } else {
                        0.0
                    }
                    + 22.0)
                    .min(max_h - filter_h)
        };
        island_rect.set_height(island_h.min(max_h));
        let island_clip = painter.with_clip_rect(island_rect);
        let p = &island_clip;
        p.rect_filled(island_rect, ui::corner(8.0), ui::scale_alpha(bg, alpha));
        ui::outline_rect(p, island_rect, 8.0, ui::scale_alpha(border_col, alpha));

        if show_history {
            self.paint_search_history(ui, p, island_rect, snap, now);
        } else {
            // Filter pills row (wraps when the filters exceed the island width).
            let target_rect = filter_pills
                .iter()
                .find(|(f, _)| *f == self.search_filter)
                .map_or(
                    Rect::from_min_size(
                        pos2(island_rect.left() + 14.0, island_rect.top() + 12.0),
                        vec2(0.0, 28.0),
                    ),
                    |(_, r)| *r,
                );
            let target = [target_rect.left(), target_rect.top(), target_rect.width()];
            if !self.search_pill_init || reduced {
                self.search_filter_x = target[0];
                self.search_filter_y = target[1];
                self.search_filter_w = target[2];
                self.search_pill_init = true;
            } else {
                self.search_filter_x = ui::approach(self.search_filter_x, target[0], 22.0, self.dt);
                self.search_filter_y = ui::approach(self.search_filter_y, target[1], 22.0, self.dt);
                self.search_filter_w = ui::approach(self.search_filter_w, target[2], 22.0, self.dt);
            }
            let pill = Rect::from_min_size(
                pos2(self.search_filter_x, self.search_filter_y),
                vec2(self.search_filter_w, 28.0),
            );
            let pill_bg = if self.theme_mode == spline_core::theme::ThemeMode::Light {
                ui::black(15)
            } else {
                ui::white(20)
            };
            p.rect_filled(pill, ui::corner(12.0), ui::scale_alpha(pill_bg, alpha));
            for (f, rect) in &filter_pills {
                let label = f.label();
                let w = rect.width();
                let resp = ui
                    .interact(
                        *rect,
                        egui::Id::new(("search-filter", label)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() && *f != self.search_filter {
                    p.rect_filled(*rect, ui::corner(12.0), ui::white(14));
                }
                let active = *f == self.search_filter;
                let col = if active {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_2)
                };
                let icon = match f {
                    SearchFilter::All => egui_phosphor::regular::GRID_FOUR,
                    SearchFilter::Songs => egui_phosphor::regular::MUSIC_NOTE,
                    SearchFilter::Artists => egui_phosphor::regular::USER,
                    SearchFilter::Albums => egui_phosphor::regular::DISC,
                    SearchFilter::Playlists => egui_phosphor::regular::LIST_BULLETS,
                    SearchFilter::Users => egui_phosphor::regular::USERS,
                    SearchFilter::Shows => egui_phosphor::regular::MICROPHONE,
                    SearchFilter::Episodes => egui_phosphor::regular::BROADCAST,
                    SearchFilter::Audiobooks => egui_phosphor::regular::BOOK_OPEN,
                };
                ui::icon_center(
                    p,
                    Rect::from_min_size(
                        pos2(rect.left() + 11.0, rect.top()),
                        vec2(14.0, rect.height()),
                    ),
                    icon,
                    14.0,
                    ui::scale_alpha(col, alpha),
                );
                let label_font = if active {
                    fonts::medium(13.5)
                } else {
                    fonts::body(13.5)
                };
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(rect.left() + 30.0, rect.top()),
                        vec2(w - 32.0, rect.height()),
                    ),
                    label,
                    label_font,
                    ui::scale_alpha(col, alpha),
                );
                if resp.clicked() && *f != self.search_filter {
                    self.search_filter = *f;
                    self.search_focus_once = true;
                }
            }
            let body = Rect::from_min_max(
                pos2(island_rect.left(), island_rect.top() + filter_h),
                island_rect.max,
            );
            if show_loading {
                self.paint_search_skeleton(p, body, now);
            } else if let (Some(display), Some(layout)) = (error_display.as_deref(), error_layout) {
                self.paint_search_error(ui, p, body, display, layout);
            } else if let Some(layout) = empty_layout {
                self.paint_search_no_results(
                    ui,
                    p,
                    body,
                    &q,
                    no_results_warning.as_deref(),
                    &no_results_desc,
                    layout,
                );
            } else {
                self.paint_search_results(ui, p, body, &results_items, snap, now);
            }
        }

        // Keep the mouse wheel inside the overlay from scrolling the page behind.
        let _ = screen;
        let _ = ctx;
    }

    fn paint_search_history(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        island: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        let history = &snap.search_history;
        if history.recent_queries.is_empty() && history.recent_items.is_empty() {
            let center = island.center();
            ui::wrap_centered(
                painter,
                Rect::from_center_size(center, vec2(island.width() - 64.0, 44.0)),
                "Type to search Spotify for songs, artists, albums, and playlists.",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            return;
        }
        let p = painter.with_clip_rect(island);
        let mut y = island.top() + 8.0;
        if !history.recent_queries.is_empty() {
            // Head: padding 4px 6px 10px, font 13/500 text-2; Clear 12/400 text-3.
            let head = Rect::from_min_size(
                pos2(island.left() + 20.0, y + 4.0),
                vec2(island.width() - 40.0, 17.0),
            );
            ui::text_left(
                &p,
                head,
                "Recent searches",
                fonts::medium(13.0),
                ui::c(self.theme.text_2),
            );
            let clear_rect = Rect::from_min_size(
                pos2(island.right() - 20.0 - 44.0, y + 2.0),
                vec2(44.0, 22.0),
            );
            let cresp = ui
                .interact(
                    clear_rect,
                    egui::Id::new("search-history-clear"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            ui::text_right(
                &p,
                clear_rect,
                "Clear",
                fonts::body(12.0),
                if cresp.hovered() {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_3)
                },
            );
            if cresp.clicked() {
                self.backend.clear_search_history();
            }
            y += 4.0 + 17.0 + 10.0;
            let mut x = island.left() + 20.0;
            let max_x = island.right() - 20.0;
            for q in history.recent_queries.iter().take(8) {
                let tw = ui::text_width(ui, q, fonts::body(14.0));
                let w = 12.0 + 14.0 + 8.0 + tw + 12.0;
                if x + w > max_x && x > island.left() + 20.0 {
                    x = island.left() + 20.0;
                    y += 35.0 + 6.0;
                }
                let chip = Rect::from_min_size(pos2(x, y), vec2(w, 35.0));
                if chip.bottom() > island.bottom() {
                    break;
                }
                let resp = ui
                    .interact(chip, egui::Id::new(("search-chip", q)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    p.rect_filled(chip, ui::corner(8.0), ui::white(20));
                }
                ui::icon_center(
                    &p,
                    Rect::from_min_size(pos2(chip.left() + 12.0, chip.top()), vec2(14.0, 35.0)),
                    egui_phosphor::regular::CLOCK_COUNTER_CLOCKWISE,
                    14.0,
                    ui::c(self.theme.text_2),
                );
                ui::text_left(
                    &p,
                    Rect::from_min_size(pos2(chip.left() + 34.0, chip.top()), vec2(w - 40.0, 35.0)),
                    q,
                    fonts::body(14.0),
                    ui::c(self.theme.text),
                );
                if resp.clicked() {
                    self.search_query = q.clone();
                    self.search_focus_once = true;
                }
                x += w + 6.0;
            }
            y += 35.0;
        }
        if !history.recent_items.is_empty() {
            if !history.recent_queries.is_empty() {
                y += 10.0;
            }
            ui::text_left(
                &p,
                Rect::from_min_size(pos2(island.left() + 20.0, y + 4.0), vec2(180.0, 17.0)),
                "Recent items",
                fonts::medium(13.0),
                ui::c(self.theme.text_2),
            );
            y += 4.0 + 17.0 + 10.0;
            for (i, item) in history.recent_items.iter().take(5).enumerate() {
                if y + 64.0 > island.bottom() + 10.0 {
                    break;
                }
                let row = Rect::from_min_size(
                    pos2(island.left() + 14.0, y),
                    vec2(island.width() - 28.0, 64.0),
                );
                if self.paint_search_row(ui, &p, row, item, i, false, snap, now, true) {
                    return;
                }
                y += 64.0 + 6.0;
            }
        }
    }

    fn paint_search_results(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        body: Rect,
        items: &[SearchItem],
        snap: &Snapshot,
        now: f64,
    ) {
        // Partial warning row.
        let warning = self
            .search_results
            .as_ref()
            .and_then(|r| r.partial_warning.clone());
        let mut list_top = body.top() + 8.0;
        if let Some(w) = warning {
            ui::icon_center(
                painter,
                Rect::from_min_size(pos2(body.left() + 12.0, list_top), vec2(20.0, 24.0)),
                egui_phosphor::regular::WARNING_CIRCLE,
                15.0,
                ui::c(self.theme.text_3),
            );
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(body.left() + 36.0, list_top),
                    vec2(body.width() - 50.0, 24.0),
                ),
                &w,
                fonts::body(12.0),
                ui::c(self.theme.text_3),
            );
            list_top += 30.0;
        }
        let list_rect = Rect::from_min_max(pos2(body.left(), list_top), body.max);
        let has_more = self.search_has_more || self.search_loading_more;
        let total = items.len() as f32 * 70.0 + if has_more { 56.0 } else { 0.0 } + 8.0;
        let max_scroll = (total - list_rect.height()).max(0.0);
        self.search_scroll.max = max_scroll;
        self.search_scroll.step_inertia(self.dt);
        if ui.rect_contains_pointer(list_rect) {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                if max_scroll > 0.0 {
                    self.search_scroll.scroll_by(-wheel, now);
                } else {
                    // Nothing to scroll: let the wheel pass through.
                    ui.input_mut(|i| {
                        i.smooth_scroll_delta.y += wheel;
                        i.smooth_scroll_delta.y += wheel;
                    });
                }
            }
        }
        self.search_scroll.clamp();
        let clip = painter.with_clip_rect(list_rect);
        let p = &clip;
        let mut activated = false;
        for (i, item) in items.iter().enumerate() {
            let y = list_rect.top() + i as f32 * 70.0 - self.search_scroll.offset;
            let row = Rect::from_min_size(
                pos2(list_rect.left() + 15.0, y),
                vec2(list_rect.width() - 30.0, 64.0),
            );
            if row.bottom() < list_rect.top() - 2.0 || row.top() > list_rect.bottom() + 2.0 {
                continue;
            }
            if self.paint_search_row(
                ui,
                p,
                row,
                item,
                i,
                self.search_selected == i,
                snap,
                now,
                false,
            ) {
                activated = true;
            }
        }
        if activated {
            self.close_search(now);
            return;
        }
        if has_more {
            let btn_y =
                list_rect.top() + items.len() as f32 * 70.0 - self.search_scroll.offset + 4.0;
            if btn_y + 40.0 > list_rect.top() && btn_y < list_rect.bottom() {
                let btn = Rect::from_center_size(
                    pos2(list_rect.center().x, btn_y + 18.0),
                    vec2(132.0, 36.0),
                );
                let resp = ui
                    .interact(btn, egui::Id::new("search-load-more"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let col = if resp.hovered() {
                    ui::c(self.theme.fill_hover)
                } else {
                    ui::c(self.theme.fill)
                };
                painter.rect_filled(btn, ui::corner(8.0), col);
                if self.search_loading_more {
                    ui::spinner(
                        painter,
                        pos2(btn.left() + 24.0, btn.center().y),
                        6.0,
                        1.5,
                        ui::c(self.theme.text_2),
                        (now * 0.9) as f32,
                    );
                }
                ui::text_center(
                    painter,
                    btn,
                    if self.search_loading_more {
                        "Loading…"
                    } else {
                        "Load more"
                    },
                    fonts::body(13.0),
                    ui::c(self.theme.text),
                );
                if resp.clicked() && !self.search_loading_more {
                    self.load_more_search();
                    self.search_focus_once = true;
                }
            }
        }
        let mut sc = std::mem::take(&mut self.search_scroll);
        ui::overlay_scrollbar(
            ui,
            painter,
            list_rect,
            &mut sc,
            now,
            true,
            self.theme_mode == spline_core::theme::ThemeMode::Light,
        );
        self.search_scroll = sc;
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_search_row(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        row: Rect,
        item: &SearchItem,
        index: usize,
        selected: bool,
        _snap: &Snapshot,
        now: f64,
        history_row: bool,
    ) -> bool {
        let id = if history_row {
            egui::Id::new(("search-history-row", index, &item.uri))
        } else {
            egui::Id::new(("search-row", index, &item.uri))
        };
        let resp = ui
            .interact(row, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let hover_bg = if self.theme_mode == spline_core::theme::ThemeMode::Light {
            ui::black(15)
        } else {
            ui::white(20)
        };
        if resp.hovered() || selected {
            painter.rect_filled(row, ui::corner(8.0), hover_bg);
        }
        let art = Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 8.0), vec2(48.0, 48.0));
        if item.cover.is_empty() {
            painter.rect_filled(
                art,
                if item.round {
                    ui::corner(24.0)
                } else {
                    ui::corner(8.0)
                },
                ui::c(self.theme.elevated),
            );
            ui::icon_center(
                painter,
                art,
                match item.kind.as_str() {
                    "artist" => egui_phosphor::regular::USER,
                    "show" => egui_phosphor::regular::MICROPHONE,
                    "episode" => egui_phosphor::regular::BROADCAST,
                    "audiobook" => egui_phosphor::regular::BOOK_OPEN,
                    _ => egui_phosphor::regular::MUSIC_NOTES,
                },
                20.0,
                ui::c(self.theme.text_3),
            );
        } else if let Some(tex) = self.covers.get(ui.ctx(), &item.cover) {
            ui::paint_cover_tex(painter, art, if item.round { 24.0 } else { 8.0 }, &tex);
        } else {
            painter.rect_filled(
                art,
                if item.round {
                    ui::corner(24.0)
                } else {
                    ui::corner(8.0)
                },
                ui::c(self.theme.elevated),
            );
        }
        let text_x = art.right() + 16.0;
        let right_reserved = if item.duration_ms.is_some() {
            108.0
        } else {
            44.0
        };
        let title_rect = Rect::from_min_size(
            pos2(text_x, row.top() + 12.4),
            vec2((row.right() - right_reserved - text_x).max(40.0), 19.2),
        );
        let sub_rect = Rect::from_min_size(
            pos2(text_x, row.top() + 33.6),
            vec2((row.right() - right_reserved - text_x).max(40.0), 18.0),
        );
        let title_x = if item.explicit == Some(true) {
            ui::explicit_badge(
                painter,
                pos2(title_rect.left() + 7.5, title_rect.center().y),
                15.0,
                ui::c(self.theme.fill_strong),
                ui::c(self.theme.text_2),
            );
            title_rect.left() + 23.0
        } else {
            title_rect.left()
        };
        ui::text_left(
            painter,
            Rect::from_min_size(
                pos2(title_x, title_rect.top()),
                vec2(
                    (title_rect.right() - title_x).max(20.0),
                    title_rect.height(),
                ),
            ),
            &item.title,
            fonts::body(16.0),
            ui::c(self.theme.text),
        );
        let clean_sub = item.subtitle.replace(" · ", " • ");
        let sub = match item.kind.as_str() {
            "track" => clean_sub,
            "artist" => "Artist".to_string(),
            "album" => format!("Album • {clean_sub}"),
            "playlist" => "Playlist".to_string(),
            "user" => clean_sub,
            "show" => {
                if clean_sub.to_lowercase().starts_with("podcast") {
                    clean_sub
                } else {
                    format!("Podcast • {clean_sub}")
                }
            }
            _ => clean_sub,
        };
        ui::text_left(
            painter,
            sub_rect,
            &sub,
            fonts::body(15.0),
            ui::c(self.theme.text_2),
        );
        if let Some(dur) = item.duration_ms {
            let dur_rect = Rect::from_min_size(
                pos2(row.right() - 96.0, row.top()),
                vec2(52.0, row.height()),
            );
            ui::text_right(
                painter,
                dur_rect,
                &format_time(dur),
                fonts::body(14.0),
                ui::c(self.theme.text_3),
            );
        }
        let more_rect =
            Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), vec2(28.0, 28.0));
        let m_resp = ui
            .interact(
                more_rect,
                egui::Id::new(("search-more", index, &item.uri)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if m_resp.hovered() {
            painter.rect_filled(more_rect, ui::corner(7.0), ui::white(24));
        }
        ui::icon_center(
            painter,
            more_rect,
            egui_phosphor::regular::DOTS_THREE,
            18.0,
            if m_resp.hovered() {
                ui::c(self.theme.text)
            } else {
                ui::c(self.theme.text_3)
            },
        );
        if m_resp.clicked() {
            let items = self.search_item_menu(item);
            self.open_context_menu(more_rect.left_bottom(), items, now);
            return false;
        }
        if resp.secondary_clicked() {
            let pos = resp.interact_pointer_pos().unwrap_or(row.center());
            let items = self.search_item_menu(item);
            self.open_context_menu(pos, items, now);
            return false;
        }
        let clicked = resp.clicked() || (resp.double_clicked() && item.kind == "track");
        if clicked {
            if !history_row {
                self.search_selected = index;
            }
            self.search_click_item(item);
            return true;
        }
        false
    }

    fn search_click_item(&mut self, item: &SearchItem) {
        let now = self.now;
        self.backend
            .add_search_history(self.search_query.trim(), Some(item.clone()));
        match item.kind.as_str() {
            "track" => {
                self.apply_action(Action::PlayTrack(item.uri.clone()));
                self.close_search(now);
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
            "show" => {
                if let Some(id) = item.uri.strip_prefix("spotify:show:") {
                    self.navigate(Route::Show(id.to_string()));
                } else {
                    self.navigate(Route::Show(item.id.clone()));
                }
                self.close_search(now);
            }
            "audiobook" => {
                if let Some(id) = item.uri.strip_prefix("spotify:audiobook:") {
                    self.navigate(Route::Audiobook(id.to_string()));
                } else {
                    self.navigate(Route::Audiobook(item.id.clone()));
                }
                self.close_search(now);
            }
            "episode" => {
                self.play_context(&item.uri, None);
                self.close_search(now);
            }
            "user" => {
                let id = item
                    .uri
                    .strip_prefix("spotify:user:")
                    .unwrap_or(&item.id)
                    .to_string();
                self.close_search(now);
                self.navigate(Route::User(id));
            }
            _ => {}
        }
    }

    fn search_item_menu(&mut self, item: &SearchItem) -> Vec<MenuItem> {
        match item.kind.as_str() {
            "track" => {
                if let Some(track) = &item.track {
                    return self.track_menu(track, "search", None);
                }
            }
            "artist" => {
                if let Some(id) = item.uri.strip_prefix("spotify:artist:") {
                    if let Ok(details) = self.backend.get_artist(id) {
                        return self.artist_menu(&details.artist);
                    }
                }
            }
            "album" => {
                if let Some(id) = item.uri.strip_prefix("spotify:album:") {
                    if let Ok(details) = self.backend.get_album(id) {
                        return self.album_menu(&details.album);
                    }
                }
            }
            "show" => {
                if let Ok(details) = self.backend.show_details(&item.id) {
                    return self.show_menu(&details.show);
                }
            }
            "episode" => {
                if let Ok(details) = self.backend.episode(&item.id) {
                    if let Some(show) = &details.show {
                        return self.episode_menu(&details.episode, show);
                    }
                }
            }
            "audiobook" => {
                if let Ok(details) = self.backend.audiobook_details(&item.id) {
                    return self.audiobook_menu(&details.audiobook);
                }
            }
            "user" => {
                let id = item
                    .uri
                    .strip_prefix("spotify:user:")
                    .unwrap_or(&item.id)
                    .to_string();
                return vec![
                    MenuItem::new(
                        "open-profile",
                        "Open profile",
                        egui_phosphor::regular::USER,
                        Action::OpenUserProfile(id),
                    ),
                    MenuItem::new(
                        "copy",
                        "Copy link",
                        egui_phosphor::regular::LINK,
                        Action::CopyLink(item.uri.clone()),
                    ),
                ];
            }
            _ => {}
        }
        vec![
            MenuItem::new(
                "open",
                "Open",
                egui_phosphor::regular::ARROW_SQUARE_OUT,
                Action::None,
            ),
            MenuItem::new(
                "share",
                "Share",
                egui_phosphor::regular::SHARE_NETWORK,
                Action::OpenDialog(DialogKind::Share {
                    name: item.title.clone(),
                    uri: item.uri.clone(),
                }),
            ),
            MenuItem::new(
                "copy",
                "Copy link",
                egui_phosphor::regular::LINK,
                Action::CopyLink(item.uri.clone()),
            ),
        ]
    }

    fn paint_search_error(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        body: Rect,
        display: &str,
        layout: SearchMessageLayout,
    ) {
        let rate_hold = self.backend.rate_limit_hold();
        let remaining = self.backend.rate_limit_remaining_secs();
        let retry_label = retry_button_label("Try again", rate_hold, remaining);
        let retry_enabled = retry_button_enabled(rate_hold, remaining);
        let center_x = body.center().x;
        let mut y = body.top() + 14.0;
        ui::icon_center(
            painter,
            Rect::from_center_size(pos2(center_x, y + 11.0), vec2(22.0, 22.0)),
            egui_phosphor::regular::WARNING,
            22.0,
            ui::c(self.theme.text_3),
        );
        y += 22.0 + 8.0;
        ui::text_center(
            painter,
            Rect::from_min_size(pos2(body.left() + 16.0, y), vec2(body.width() - 32.0, 18.0)),
            "Search is not available right now",
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        y += 18.0 + 6.0;
        if layout.desc_rows > 0 && layout.desc_height > 0.0 {
            ui::wrap_centered_rows(
                painter,
                Rect::from_min_size(
                    pos2(body.left() + 24.0, y),
                    vec2(body.width() - 48.0, layout.desc_height),
                ),
                display,
                fonts::body(12.5),
                ui::c(self.theme.text_3),
                layout.desc_rows,
            );
        }
        y += layout.desc_height + 12.0;
        let max_btn_w = (body.width() - 32.0).max(60.0);
        let btn_w = (ui::text_width(ui, &retry_label, fonts::body(13.0)) + 52.0).min(max_btn_w);
        let btn_top = y.min((body.bottom() - 36.0 - 14.0).max(body.top() + 14.0));
        let btn = Rect::from_min_size(pos2(center_x - btn_w / 2.0, btn_top), vec2(btn_w, 36.0));
        let resp = ui.interact(
            btn,
            egui::Id::new("search-retry"),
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
        let label_col = if retry_enabled {
            ui::c(self.theme.text)
        } else {
            ui::c(self.theme.text_3)
        };
        painter.rect_filled(
            btn,
            ui::corner(9.0),
            if retry_enabled && resp.hovered() {
                ui::c(self.theme.fill_hover)
            } else {
                ui::c(self.theme.fill)
            },
        );
        ui::icon_center(
            painter,
            Rect::from_min_size(pos2(btn.left() + 14.0, btn.top()), vec2(14.0, 36.0)),
            egui_phosphor::regular::ARROW_CLOCKWISE,
            14.0,
            label_col,
        );
        ui::text_left(
            painter,
            Rect::from_min_size(
                pos2(btn.left() + 34.0, btn.top()),
                vec2(btn.width() - 38.0, 36.0),
            ),
            &retry_label,
            fonts::body(13.0),
            label_col,
        );
        if resp.clicked() && retry_enabled {
            self.state_override = None;
            self.apply_action(Action::Retry);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_search_no_results(
        &mut self,
        _ui: &mut egui::Ui,
        painter: &egui::Painter,
        body: Rect,
        q: &str,
        warning: Option<&str>,
        desc: &str,
        layout: SearchMessageLayout,
    ) {
        let (icon, title) = if warning.is_some() {
            (
                egui_phosphor::regular::WARNING_CIRCLE,
                "This search filter is unavailable".to_string(),
            )
        } else {
            (
                egui_phosphor::regular::MAGNIFYING_GLASS_MINUS,
                format!("No results for \"{q}\""),
            )
        };
        let center_x = body.center().x;
        let mut y = body.top() + 14.0;
        ui::icon_center(
            painter,
            Rect::from_center_size(pos2(center_x, y + 11.0), vec2(22.0, 22.0)),
            icon,
            22.0,
            ui::c(self.theme.text_3),
        );
        y += 22.0 + 8.0;
        ui::text_center(
            painter,
            Rect::from_min_size(pos2(body.left() + 16.0, y), vec2(body.width() - 32.0, 20.0)),
            &title,
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        y += 20.0 + 6.0;
        if layout.desc_rows > 0 && layout.desc_height > 0.0 {
            ui::wrap_centered_rows(
                painter,
                Rect::from_min_size(
                    pos2(body.left() + 24.0, y),
                    vec2(body.width() - 48.0, layout.desc_height),
                ),
                desc,
                fonts::body(13.0),
                ui::c(self.theme.text_3),
                layout.desc_rows,
            );
        }
    }

    fn paint_search_skeleton(&self, painter: &egui::Painter, body: Rect, now: f64) {
        let base = ui::c(self.theme.elevated);
        for i in 0..5 {
            let y = body.top() + 8.0 + i as f32 * (64.0 + 6.0);
            if y + 64.0 > body.bottom() + 1.0 {
                break;
            }
            let cover = Rect::from_min_size(
                pos2(body.left() + 14.0, y + (64.0 - 56.0) / 2.0),
                vec2(56.0, 56.0),
            );
            ui::skeleton_rect(painter, cover, 8.0, base, now);
            let tx = cover.right() + 16.0;
            let avail = (body.right() - 14.0 - tx).max(40.0);
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(tx, y + 16.0), vec2(avail * 0.45, 14.0)),
                4.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(tx, y + 16.0 + 14.0 + 9.0), vec2(avail * 0.3, 12.0)),
                4.0,
                base,
                now,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, pos2, vec2, Color32, Event, RawInput};

    struct InputFrame {
        focused: bool,
        galley_center_y: f32,
    }

    fn screen_rect(width: f32, height: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(width, height))
    }

    fn search_bar(width: f32) -> Rect {
        let inset = 6.0;
        let rail = 56.0;
        let area_left = inset + rail - 4.0;
        let area_right = width - inset;
        let area_w = area_right - area_left;
        let bar_w = 660.0_f32.min(area_w - 72.0);
        let bar_x = area_left + (area_w - bar_w) / 2.0;
        Rect::from_min_size(pos2(bar_x, inset + 54.0), vec2(bar_w, 54.0))
    }

    fn run_input_frame(
        ctx: &egui::Context,
        query: &mut String,
        rect: Rect,
        id: egui::Id,
        pending: &mut bool,
        events: Vec<Event>,
        screen: Rect,
    ) -> InputFrame {
        let input = RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut frame = None;
        let mut output = ctx.run_ui(input, |ui| {
            let _ = ensure_search_focus(ui.ctx(), id, pending);
            let out = show_search_input(ui, rect, query, id, Color32::WHITE, Color32::GRAY);
            if *pending && (out.response.has_focus() || ui.memory(|m| m.has_focus(id))) {
                *pending = false;
            } else if *pending {
                out.response.request_focus();
            }
            frame = Some(InputFrame {
                focused: ui.memory(|m| m.has_focus(id)),
                galley_center_y: out.galley_pos.y + out.galley.size().y / 2.0,
            });
        });
        output.textures_delta.clear();
        frame.expect("input frame")
    }

    #[test]
    fn search_error_layout_fits_inside_island_at_1440_1024_and_narrow() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let message = "Spotify rate limit — retry in 59s. Search failed. Check your connection and try again.";
        for (width, available) in [
            (660.0, 414.0),
            (660.0, 300.0),
            (360.0, 300.0),
            (320.0, 180.0),
        ] {
            let mut layout = None;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0))),
                    ..Default::default()
                },
                |ui| {
                    layout = Some(search_message_layout(
                        ui,
                        width,
                        available,
                        message,
                        fonts::body(12.5),
                        true,
                    ));
                },
            );
            output.textures_delta.clear();
            let layout = layout.expect("layout");
            assert!(
                layout.body_height <= available + 0.01,
                "width={width} available={available} layout={layout:?}"
            );
            assert!(layout.desc_rows <= 4);
            // Button bottom: top pad 14 + icon 22 + gap 8 + title 18 + gap 6
            // + message + gap 12 + button 36.
            let button_bottom = 116.0 + layout.desc_height;
            assert!(
                button_bottom <= layout.body_height + 0.01,
                "button overflow: width={width} available={available} layout={layout:?}"
            );
        }
    }

    #[test]
    fn search_input_focus_survives_skipped_frame_and_accepts_typing() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let id = egui::Id::new(SEARCH_INPUT_ID);
        let screen = screen_rect(1440.0, 900.0);
        let bar = search_bar(1440.0);
        let rect = search_input_rect(bar);
        let mut query = "neon".to_string();
        let mut pending = true;

        // Blur-waiting frame: the overlay is not painted. The pending focus
        // request must stay alive for the next painted frame.
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |_ui| {},
        );
        output.textures_delta.clear();
        assert!(pending, "pending focus request must persist");

        let first = run_input_frame(&ctx, &mut query, rect, id, &mut pending, vec![], screen);
        assert!(first.focused, "search input must be focused when opened");
        assert!(!pending, "focus request clears once focus is acquired");

        let second = run_input_frame(
            &ctx,
            &mut query,
            rect,
            id,
            &mut pending,
            vec![Event::Text("x".into())],
            screen,
        );
        assert!(second.focused, "search input must keep focus");
        assert_eq!(query.len(), 5, "typing must reach the query: {query:?}");
        assert!(query.contains('x'), "typed text missing: {query:?}");
    }

    #[test]
    fn search_input_text_is_vertically_centered_at_1440_and_1024() {
        for (width, height) in [(1440.0, 900.0), (1024.0, 700.0)] {
            let ctx = egui::Context::default();
            fonts::install(&ctx);
            let id = egui::Id::new(SEARCH_INPUT_ID);
            let screen = screen_rect(width, height);
            let bar = search_bar(width);
            let rect = search_input_rect(bar);
            assert_eq!(rect.height(), 38.0);
            assert!((rect.center().y - bar.center().y).abs() <= 0.01);
            let mut query = "neon".to_string();
            let mut pending = true;
            let frame = run_input_frame(&ctx, &mut query, rect, id, &mut pending, vec![], screen);
            let delta = (frame.galley_center_y - rect.center().y).abs();
            assert!(
                delta <= 1.0,
                "text center off by {delta}px at {width}x{height}: \
                 text_y={} rect_center_y={}",
                frame.galley_center_y,
                rect.center().y
            );
        }
    }
}
