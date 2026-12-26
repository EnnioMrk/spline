//! Browse pages: category grid from `browse_all`, category page from
//! `browse_page`, and shelves with paging from `browse_section`.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense};
use spline_core::models::{BrowseAll, BrowseCard, BrowsePage, BrowseSection};
use spline_core::theme::ThemeMode;

use crate::app::{
    format_error_message, retry_button_enabled, retry_button_label, Snapshot, SplineApp,
};
use crate::fonts;
use crate::state::*;
use crate::ui;

impl SplineApp {
    pub fn paint_browse(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        _snap: &Snapshot,
        now: f64,
    ) {
        let ctx = ui.ctx().clone();
        let cache = self.browse_cache.clone();
        match cache {
            Some(Ok(all)) => {
                self.paint_browse_all_scroll(ui, painter, page, &all, now);
            }
            Some(Err(err)) => {
                self.paint_browse_error(ui, painter, page, &err);
            }
            None => self.paint_browse_skeleton(painter, page, now),
        }
        let _ = ctx;
    }

    fn paint_browse_all_scroll(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        all: &BrowseAll,
        now: f64,
    ) {
        let ctx = ui.ctx().clone();
        if ui.rect_contains_pointer(page) && self.context_menu.is_none() {
            let (dx, dy, shift) = ui.input(|i| {
                (
                    i.smooth_scroll_delta.x,
                    i.smooth_scroll_delta.y,
                    i.modifiers.shift,
                )
            });
            let wheel = ui::route_wheel(dx, dy, shift, false).vertical;
            if wheel.abs() > 0.05 {
                self.browse_scroll.scroll_by(-wheel, now);
            }
        }
        self.browse_scroll.step_inertia(self.dt);
        let left = page.left() + 24.0;
        let right = page.right() - 24.0;
        let content_w = (right - left).max(200.0);
        let off = self.browse_scroll.offset;
        let clip = painter.with_clip_rect(page);
        let p = &clip;
        let mut y = page.top() + 20.0 - off;

        ui::text_left_accent(
            p,
            Rect::from_min_size(pos2(left, y), vec2(content_w, 34.0)),
            "Browse all",
            fonts::heading(30.0),
            ui::c(self.theme.text),
            ui::c(self.theme.accent_text),
        );
        y += 34.0 + 18.0;

        let categories = all.categories.clone();
        if categories.is_empty() && all.sections.is_empty() {
            ui::text_center(
                p,
                Rect::from_min_size(pos2(left, y + 60.0), vec2(content_w, 40.0)),
                "Nothing to browse right now.",
                fonts::body(14.0),
                ui::c(self.theme.text_3),
            );
            self.browse_scroll.max = 0.0;
            return;
        }

        // Category grid: square artwork cards, 5 columns at 1440, 4 at 1024.
        let cols = if content_w >= 900.0 {
            5
        } else if content_w >= 640.0 {
            4
        } else {
            3
        };
        let gap = 20.0;
        let card_w = ((content_w - gap * (cols as f32 - 1.0)) / cols as f32).min(190.0);
        let card_h = card_w + 44.0;
        let mut chosen: Option<Action> = None;
        for (idx, cat) in categories.iter().enumerate() {
            let col = idx % cols;
            let row = idx / cols;
            let card_rect = Rect::from_min_size(
                pos2(
                    left + col as f32 * (card_w + gap),
                    y + row as f32 * (card_h + gap),
                ),
                vec2(card_w, card_w),
            );
            if card_rect.bottom() < page.top() || card_rect.top() > page.bottom() + 40.0 {
                continue;
            }
            let id = egui::Id::new(("browse-category", idx, &cat.uri));
            let resp = ui
                .interact(card_rect, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let tint = cat
                .background_color
                .as_deref()
                .and_then(parse_hex_color)
                .unwrap_or_else(|| {
                    let acc = self.theme.accent;
                    Color32::from_rgb(acc.r, acc.g, acc.b)
                });
            let tex = self.covers.get(&ctx, &cat.cover);
            if let Some(tex) = tex {
                ui::paint_cover_tex(p, card_rect, 10.0, &tex);
            } else {
                p.rect_filled(card_rect, ui::corner(10.0), tint);
                p.rect_filled(
                    card_rect.shrink(1.0),
                    ui::corner(10.0),
                    ui::scale_alpha(ui::black(40), 1.0),
                );
                ui::text_left_top(
                    p,
                    pos2(card_rect.left() + 12.0, card_rect.top() + 12.0),
                    card_w - 24.0,
                    &cat.title,
                    fonts::semibold(16.0),
                    Color32::WHITE,
                );
            }
            if resp.hovered() {
                p.rect_filled(card_rect, ui::corner(10.0), ui::white(20));
            }
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(card_rect.left(), card_rect.bottom() + 8.0),
                    vec2(card_w, 18.0),
                ),
                &cat.title,
                fonts::medium(14.0),
                ui::c(self.theme.text),
            );
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(card_rect.left(), card_rect.bottom() + 26.0),
                    vec2(card_w, 16.0),
                ),
                "Browse",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            if resp.clicked() {
                chosen = Some(Action::Navigate(Route::BrowsePage(cat.uri.clone())));
            }
        }
        let rows = categories.len().div_ceil(cols);
        y += rows as f32 * (card_h + gap) + 8.0;

        // Featured shelves from browse_all sections, when present.
        for section in &all.sections {
            if section.items.is_empty() {
                continue;
            }
            y += self.paint_browse_section(ui, p, page, left, right, y, &section.clone(), "", now);
        }
        if let Some(action) = chosen {
            self.apply_action(action);
        }
        let total = y + 28.0 - page.top() + off;
        self.browse_scroll.max = (total - page.height()).max(0.0);
        self.browse_scroll.offset = self.browse_scroll.offset.clamp(0.0, self.browse_scroll.max);
        let mut sc = std::mem::take(&mut self.browse_scroll);
        ui::overlay_scrollbar(
            ui,
            painter,
            page,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.browse_scroll = sc;
    }

    pub fn paint_browse_page(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        _snap: &Snapshot,
        now: f64,
        uri: &str,
    ) {
        let cache = self.browse_page_cache.clone();
        match cache {
            Some(Ok(page_data)) => {
                self.paint_browse_page_body(ui, painter, page, &page_data, uri, now);
            }
            Some(Err(err)) => {
                self.paint_browse_error(ui, painter, page, &err);
            }
            None => self.paint_browse_skeleton(painter, page, now),
        }
    }

    fn paint_browse_page_body(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        data: &BrowsePage,
        page_uri: &str,
        now: f64,
    ) {
        let ctx = ui.ctx().clone();
        if ui.rect_contains_pointer(page) && self.context_menu.is_none() {
            let (dx, dy, shift) = ui.input(|i| {
                (
                    i.smooth_scroll_delta.x,
                    i.smooth_scroll_delta.y,
                    i.modifiers.shift,
                )
            });
            let wheel = ui::route_wheel(dx, dy, shift, false).vertical;
            if wheel.abs() > 0.05 {
                self.browse_page_scroll.scroll_by(-wheel, now);
            }
        }
        self.browse_page_scroll.step_inertia(self.dt);
        let left = page.left() + 24.0;
        let right = page.right() - 24.0;
        let content_w = (right - left).max(200.0);
        let off = self.browse_page_scroll.offset;
        let clip = painter.with_clip_rect(page);
        let p = &clip;

        // Header band with the category color.
        let band_h = 168.0_f32.min(page.height() * 0.36);
        let tint = data
            .color
            .as_deref()
            .and_then(parse_hex_color)
            .unwrap_or_else(|| {
                let acc = self.theme.accent;
                Color32::from_rgb(acc.r, acc.g, acc.b)
            });
        let band = Rect::from_min_size(
            pos2(page.left(), page.top() - off),
            vec2(page.width(), band_h),
        );
        if let Some(url) = &data.background_image {
            if let Some(tex) = self.covers.get(&ctx, url) {
                ui::rounded_image(p, band, 0.0, tex.id(), ui::white(170), 2);
            }
        }
        let band_alpha = if self.theme_mode == ThemeMode::Light {
            0.22
        } else {
            0.42
        };
        let tinted = Color32::from_rgba_unmultiplied(
            tint.r(),
            tint.g(),
            tint.b(),
            (band_alpha * 255.0) as u8,
        );
        let transparent = ui::scale_alpha(tinted, 0.0);
        ui::blend_rect(p, band, 0.0, tinted, transparent);

        let title_rect = Rect::from_min_size(
            pos2(left, band.top() + band_h - 76.0),
            vec2(content_w, 54.0),
        );
        ui::text_left(
            p,
            title_rect,
            &data.title,
            fonts::bold(44.0),
            ui::c(self.theme.text),
        );
        if let Some(sub) = &data.subtitle {
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(left, band.top() + band_h - 26.0),
                    vec2(content_w, 20.0),
                ),
                sub,
                fonts::body(15.0),
                ui::c(self.theme.text_2),
            );
        }

        let mut y = band.top() + band_h + 24.0;
        let sections = data.sections.clone();
        if sections.is_empty() {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(left, y), vec2(content_w, 24.0)),
                "This page has no sections right now.",
                fonts::body(14.0),
                ui::c(self.theme.text_3),
            );
            y += 40.0;
        }
        for section in &sections {
            y += self.paint_browse_section(ui, p, page, left, right, y, section, page_uri, now);
        }
        let total = y + 24.0 - page.top() + off;
        self.browse_page_scroll.max = (total - page.height()).max(0.0);
        self.browse_page_scroll.offset = self
            .browse_page_scroll
            .offset
            .clamp(0.0, self.browse_page_scroll.max);
        let mut sc = std::mem::take(&mut self.browse_page_scroll);
        ui::overlay_scrollbar(
            ui,
            painter,
            page,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.browse_page_scroll = sc;
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_browse_section(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        left: f32,
        right: f32,
        y: f32,
        section: &BrowseSection,
        _page_uri: &str,
        now: f64,
    ) -> f32 {
        if section.items.is_empty() {
            return 0.0;
        }
        let content_w = (right - left).max(120.0);
        ui::text_left(
            painter,
            Rect::from_min_size(pos2(left, y), vec2(content_w, 30.0)),
            &section.title,
            fonts::medium(22.0),
            ui::c(self.theme.text),
        );
        let card_w = 175.0;
        let gap = 22.0;
        let row_y = y + 34.0;
        let total_items = section.items.len() as f32;
        let row_w = total_items * card_w + (total_items - 1.0).max(0.0) * gap;
        let max_off = (row_w - content_w).max(0.0);
        let key = format!("browse-section-{}", section.id);
        let mut scroll = self.shelf_scroll.remove(&key).unwrap_or_default();
        scroll.max = max_off;
        // Horizontal scroll only for shift+wheel or horizontal trackpad delta.x.
        let shelf_rect = Rect::from_min_size(pos2(left, y), vec2(content_w, 34.0 + card_w + 54.0));
        if ui.rect_contains_pointer(shelf_rect) {
            let (dx, dy, shift) = ui.input(|i| {
                (
                    i.smooth_scroll_delta.x,
                    i.smooth_scroll_delta.y,
                    i.modifiers.shift,
                )
            });
            let wheel = ui::route_wheel(dx, dy, shift, true).horizontal;
            if wheel.abs() > 0.05 {
                scroll.scroll_by(-wheel, now);
            }
        }
        scroll.step_inertia(self.dt);
        let p = &painter.with_clip_rect(page);
        let x_start = left - scroll.offset;
        let mut chosen: Option<Action> = None;
        let mut context: Option<(egui::Pos2, Vec<MenuItem>)> = None;
        for (idx, card) in section.items.iter().enumerate() {
            let card_rect = Rect::from_min_size(
                pos2(x_start + idx as f32 * (card_w + gap), row_y),
                vec2(card_w, card_w + 48.0),
            );
            if card_rect.right() < page.left() - 20.0 || card_rect.left() > page.right() + 20.0 {
                continue;
            }
            self.paint_browse_card(
                ui,
                p,
                card_rect,
                card,
                &key,
                idx,
                now,
                &mut chosen,
                &mut context,
            );
        }
        self.shelf_scroll.insert(key, scroll);
        let mut height = 34.0 + card_w + 48.0 + 18.0;
        if let Some(offset) = section.next_offset {
            let btn = Rect::from_min_size(pos2(left, row_y + card_w + 54.0), vec2(120.0, 32.0));
            let resp = ui
                .interact(
                    btn,
                    egui::Id::new(("browse-load-more", &section.id)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                btn,
                ui::corner(8.0),
                if resp.hovered() {
                    ui::c(self.theme.fill_hover)
                } else {
                    ui::c(self.theme.fill)
                },
            );
            ui::text_center(
                p,
                btn,
                if self.browse_more_pending.is_some() {
                    "Loading…"
                } else {
                    "Load more"
                },
                fonts::body(13.0),
                ui::c(self.theme.text),
            );
            if resp.clicked() && self.browse_more_pending.is_none() {
                let section_uri = section.uri.clone().unwrap_or_else(|| section.id.clone());
                self.browse_more_pending =
                    Some((self.browse_page_key.clone(), section_uri, offset));
            }
            height += 42.0;
        }
        if let Some(action) = chosen {
            self.apply_action(action);
        }
        if let Some((pos, menu)) = context {
            self.open_context_menu(pos, menu, now);
        }
        height + 12.0
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_browse_card(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        card_rect: Rect,
        card: &BrowseCard,
        section_key: &str,
        idx: usize,
        now: f64,
        chosen: &mut Option<Action>,
        context: &mut Option<(egui::Pos2, Vec<MenuItem>)>,
    ) {
        let ctx = ui.ctx().clone();
        let card_w = card_rect.width();
        let art = Rect::from_min_size(card_rect.min, vec2(card_w, card_w));
        let radius = if card.round || card.kind == "artist" {
            card_w / 2.0
        } else {
            8.0
        };
        let resp = ui
            .interact(
                art,
                egui::Id::new(("browse-card", section_key, idx, &card.uri)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if let Some(tex) = self.covers.get(&ctx, &card.cover) {
            if radius > 20.0 {
                ui::paint_cover_tex(painter, art, radius, &tex);
            } else {
                ui::paint_cover_tex(painter, art, radius, &tex);
            }
        } else {
            painter.rect_filled(art, ui::corner(radius), ui::c(self.theme.elevated));
            ui::icon_center(
                painter,
                art,
                if card.kind == "artist" {
                    egui_phosphor::regular::USER
                } else {
                    egui_phosphor::regular::MUSIC_NOTES
                },
                26.0,
                ui::c(self.theme.text_3),
            );
        }
        if resp.hovered() {
            painter.rect_filled(art, ui::corner(radius), ui::white(22));
            if card.kind != "category" && card.kind != "link" {
                let play_rect = Rect::from_center_size(
                    pos2(art.right() - 30.0, art.bottom() - 30.0),
                    vec2(38.0, 38.0),
                );
                let p_resp = ui.interact(
                    play_rect,
                    egui::Id::new(("browse-card-play", section_key, idx)),
                    Sense::click(),
                );
                ui::circle_play(
                    painter,
                    play_rect.center(),
                    34.0,
                    ui::c(self.theme.accent),
                    ui::c(self.theme.btn_text),
                    true,
                    p_resp.hovered(),
                    false,
                    0.0,
                );
                if p_resp.clicked() {
                    *chosen = Some(self.browse_card_play_action(card));
                }
            }
        }
        if resp.clicked() {
            *chosen = Some(self.browse_card_open_action(card));
        }
        if resp.secondary_clicked() {
            let pos = resp.interact_pointer_pos().unwrap_or(card_rect.center());
            let menu = self.browse_card_menu(card);
            *context = Some((pos, menu));
        }
        let text_x = card_rect.left();
        let text_w = card_w;
        ui::text_left(
            painter,
            Rect::from_min_size(pos2(text_x, art.bottom() + 8.0), vec2(text_w, 18.0)),
            &card.title,
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        let sub = if card.subtitle.is_empty() {
            match card.kind.as_str() {
                "playlist" => "Playlist",
                "album" => "Album",
                "artist" => "Artist",
                "track" => "Song",
                _ => "",
            }
        } else {
            card.subtitle.as_str()
        };
        if !sub.is_empty() {
            ui::text_left(
                painter,
                Rect::from_min_size(pos2(text_x, art.bottom() + 26.0), vec2(text_w, 16.0)),
                sub,
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
        }
        let _ = now;
    }

    pub(crate) fn browse_card_open_action(&self, card: &BrowseCard) -> Action {
        match card.kind.as_str() {
            "playlist" => {
                if let Some(p) = &card.playlist {
                    Action::Navigate(Route::Playlist(p.id.clone()))
                } else if let Some(id) = card.uri.strip_prefix("spotify:playlist:") {
                    Action::Navigate(Route::Playlist(id.to_string()))
                } else {
                    Action::None
                }
            }
            "album" => {
                if let Some(a) = &card.album {
                    Action::Navigate(Route::Album(a.id.clone()))
                } else if let Some(id) = card.uri.strip_prefix("spotify:album:") {
                    Action::Navigate(Route::Album(id.to_string()))
                } else {
                    Action::None
                }
            }
            "artist" => {
                if let Some(a) = &card.artist {
                    Action::Navigate(Route::Artist(a.id.clone()))
                } else if let Some(id) = card.uri.strip_prefix("spotify:artist:") {
                    Action::Navigate(Route::Artist(id.to_string()))
                } else {
                    Action::None
                }
            }
            "track" => {
                if let Some(t) = &card.track {
                    Action::PlayTrack(t.uri.clone())
                } else {
                    Action::PlayContext(card.uri.clone())
                }
            }
            "category" | "page" => Action::Navigate(Route::BrowsePage(card.uri.clone())),
            _ => Action::OpenLink(card.uri.clone()),
        }
    }

    fn browse_card_play_action(&self, card: &BrowseCard) -> Action {
        match card.kind.as_str() {
            "track" => {
                if let Some(t) = &card.track {
                    Action::PlayTrack(t.uri.clone())
                } else {
                    Action::PlayContext(card.uri.clone())
                }
            }
            _ => Action::PlayContext(card.uri.clone()),
        }
    }

    pub(crate) fn browse_card_menu(&self, card: &BrowseCard) -> Vec<MenuItem> {
        if let Some(pl) = &card.playlist {
            return self.playlist_menu(pl);
        }
        if let Some(al) = &card.album {
            return self.album_menu(al);
        }
        if let Some(ar) = &card.artist {
            return self.artist_menu(ar);
        }
        if let Some(t) = &card.track {
            return self.track_menu(t, "browse", None);
        }
        let mut items = vec![
            MenuItem::new(
                "play",
                "Play",
                egui_phosphor::regular::PLAY,
                Action::PlayContext(card.uri.clone()),
            ),
            MenuItem::new(
                "open",
                "Open",
                egui_phosphor::regular::ARROW_SQUARE_OUT,
                Action::OpenLink(card.uri.clone()),
            ),
            MenuItem::new(
                "copy",
                "Copy link",
                egui_phosphor::regular::LINK,
                Action::CopyLink(card.uri.clone()),
            ),
        ];
        if card.kind == "category" || card.kind == "page" {
            items.insert(
                0,
                MenuItem::new(
                    "open-page",
                    "Open page",
                    egui_phosphor::regular::COMPASS,
                    Action::Navigate(Route::BrowsePage(card.uri.clone())),
                ),
            );
        }
        items
    }

    fn paint_browse_error(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        message: &str,
    ) {
        let rate_hold = self.backend.rate_limit_hold();
        let remaining = self.backend.rate_limit_remaining_secs();
        let display = format_error_message(message, rate_hold, remaining);
        let retry_label = retry_button_label("Try again", rate_hold, remaining);
        let retry_enabled = retry_button_enabled(rate_hold, remaining);
        let clicked = ui::centered_error_block(
            ui,
            painter,
            page,
            egui_phosphor::regular::WARNING_CIRCLE,
            "Could not load Browse",
            &display,
            &retry_label,
            retry_enabled,
            egui::Id::new("browse-retry"),
            &self.theme,
            fonts::semibold(22.0),
            fonts::body(13.5),
            420.0,
        );
        if clicked && retry_enabled {
            self.apply_action(Action::Retry);
        }
    }

    fn paint_browse_skeleton(&self, painter: &egui::Painter, page: Rect, now: f64) {
        painter.rect_filled(page, egui::CornerRadius::ZERO, ui::c(self.theme.surface));
        let base = ui::c(self.theme.elevated);
        let left = page.left() + 24.0;
        let content_w = (page.width() - 48.0).max(120.0);
        let cols = if content_w >= 900.0 {
            5
        } else if content_w >= 640.0 {
            4
        } else {
            3
        };
        let gap = 20.0;
        let card_w = ((content_w - gap * (cols as f32 - 1.0)) / cols as f32).min(190.0);
        let mut y = page.top() + 20.0;
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left, y), vec2(180.0, 30.0)),
            6.0,
            base,
            now,
        );
        y += 52.0;
        for i in 0..cols * 2 {
            let col = i % cols;
            let row = i / cols;
            if y + row as f32 * (card_w + gap) > page.bottom() - 40.0 {
                break;
            }
            let rect = Rect::from_min_size(
                pos2(
                    left + col as f32 * (card_w + gap),
                    y + row as f32 * (card_w + gap),
                ),
                vec2(card_w, card_w),
            );
            ui::skeleton_rect(painter, rect, 10.0, base, now);
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(
                    pos2(rect.left(), rect.bottom() + 8.0),
                    vec2(card_w * 0.7, 14.0),
                ),
                4.0,
                base,
                now,
            );
        }
    }
}

pub(crate) fn parse_hex_color(value: &str) -> Option<Color32> {
    let s = value.trim().trim_start_matches('#');
    if s.len() < 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_parse_and_reject_bad_values() {
        assert_eq!(
            parse_hex_color("#dc148c"),
            Some(Color32::from_rgb(0xdc, 0x14, 0x8c))
        );
        assert_eq!(
            parse_hex_color("1e3264"),
            Some(Color32::from_rgb(0x1e, 0x32, 0x64))
        );
        assert_eq!(parse_hex_color("bad"), None);
    }
}
