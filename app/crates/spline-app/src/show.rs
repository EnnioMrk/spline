//! Show and audiobook pages: hero, save/play actions, episode and chapter
//! lists, paging, context menus, and the audiobook playback speed control.

use std::fmt::Write as _;

use eframe::egui::{self, pos2, vec2, CursorIcon, Rect, Sense};
use spline_core::models::{ArtistRef, Audiobook, Chapter, Episode, Show, Track, TrackAlbum};
use spline_core::theme::ThemeMode;

use crate::app::{format_time, Snapshot, SplineApp};
use crate::fonts;
use crate::state::*;
use crate::ui;

pub fn episode_track(episode: &Episode) -> Track {
    Track {
        id: episode.id.clone(),
        uri: episode.uri.clone(),
        name: episode.name.clone(),
        artists: vec![ArtistRef {
            id: episode.show_id.clone(),
            uri: format!("spotify:show:{}", episode.show_id),
            name: if episode.publisher.is_empty() {
                episode.show_name.clone()
            } else {
                episode.publisher.clone()
            },
            avatar: None,
        }],
        album: TrackAlbum {
            id: episode.show_id.clone(),
            uri: format!("spotify:show:{}", episode.show_id),
            name: episode.show_name.clone(),
            cover: episode.cover.clone(),
        },
        cover: episode.cover.clone(),
        duration_ms: episode.duration_ms,
        explicit: episode.explicit,
        is_local: false,
        is_playable: episode.is_playable,
        added_at: episode.release_date_ms,
        popularity: None,
        is_liked: episode.is_saved,
    }
}

pub fn chapter_track(chapter: &Chapter) -> Track {
    Track {
        id: chapter.id.clone(),
        uri: chapter.uri.clone(),
        name: chapter.name.clone(),
        artists: vec![ArtistRef {
            id: chapter.audiobook_id.clone(),
            uri: format!("spotify:audiobook:{}", chapter.audiobook_id),
            name: if chapter.publisher.is_empty() {
                chapter.audiobook_name.clone()
            } else {
                chapter.publisher.clone()
            },
            avatar: None,
        }],
        album: TrackAlbum {
            id: chapter.audiobook_id.clone(),
            uri: format!("spotify:audiobook:{}", chapter.audiobook_id),
            name: chapter.audiobook_name.clone(),
            cover: chapter.cover.clone(),
        },
        cover: chapter.cover.clone(),
        duration_ms: chapter.duration_ms,
        explicit: false,
        is_local: false,
        is_playable: chapter.is_playable,
        added_at: None,
        popularity: None,
        is_liked: None,
    }
}

fn glass_bg(dark: bool, hovered: bool) -> egui::Color32 {
    match (dark, hovered) {
        (true, false) => ui::white(23),
        (true, true) => ui::white(41),
        (false, false) => ui::black(13),
        (false, true) => ui::black(23),
    }
}

fn action_pill(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    rect: Rect,
    id: egui::Id,
    label: &str,
    icon: &'static str,
    primary: bool,
    theme: &spline_core::theme::ThemeTokens,
) -> bool {
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let bg = if primary {
        if resp.hovered() {
            ui::c(theme.accent).gamma_multiply(0.92)
        } else {
            ui::c(theme.accent)
        }
    } else if resp.hovered() {
        glass_bg(true, true)
    } else {
        glass_bg(true, false)
    };
    let bg = if !primary && theme.text.r > 180 && theme.bg.r > 180 {
        if resp.hovered() {
            ui::black(23)
        } else {
            ui::black(13)
        }
    } else {
        bg
    };
    p.rect_filled(rect, ui::corner(9.0), bg);
    let fg = if primary {
        ui::c(theme.btn_text)
    } else {
        ui::c(theme.text)
    };
    let tw = ui::text_width(ui, label, fonts::body(14.0));
    let content_w = 16.0 + 7.0 + tw;
    let x = rect.center().x - content_w / 2.0;
    ui::icon_center(
        p,
        Rect::from_min_size(pos2(x, rect.top()), vec2(16.0, rect.height())),
        icon,
        16.0,
        fg,
    );
    ui::text_left(
        p,
        Rect::from_min_size(pos2(x + 23.0, rect.top()), vec2(tw + 4.0, rect.height())),
        label,
        fonts::body(14.0),
        fg,
    );
    resp.clicked()
}

fn pill(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    rect: Rect,
    id: egui::Id,
    label: &str,
    icon: &'static str,
    theme: &spline_core::theme::ThemeTokens,
    dark: bool,
) -> bool {
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    p.rect_filled(rect, ui::corner(9.0), glass_bg(dark, resp.hovered()));
    let tw = ui::text_width(ui, label, fonts::body(14.0));
    let content_w = 16.0 + 7.0 + tw;
    let x = rect.center().x - content_w / 2.0;
    ui::icon_center(
        p,
        Rect::from_min_size(pos2(x, rect.top()), vec2(16.0, rect.height())),
        icon,
        16.0,
        ui::c(theme.text),
    );
    ui::text_left(
        p,
        Rect::from_min_size(pos2(x + 23.0, rect.top()), vec2(tw + 4.0, rect.height())),
        label,
        fonts::body(14.0),
        ui::c(theme.text),
    );
    resp.clicked()
}

impl SplineApp {
    fn paint_media_hero(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        left: f32,
        right: f32,
        top: f32,
        title: &str,
        kind_label: &str,
        creator: &str,
        description: &str,
        cover_url: &str,
        cover_icon: &'static str,
    ) -> f32 {
        let ctx = ui.ctx().clone();
        let cover = Rect::from_min_size(pos2(left, top), vec2(180.0, 180.0));
        if let Some(tex) = self.covers.get(&ctx, cover_url) {
            ui::paint_cover_tex(p, cover, 8.0, &tex);
        } else {
            p.rect_filled(cover, ui::corner(8.0), ui::c(self.theme.elevated));
            ui::icon_center(p, cover, cover_icon, 42.0, ui::c(self.theme.text_3));
        }
        let text_x = cover.right() + 24.0;
        let text_w = (right - text_x).max(160.0);
        ui::text_left(
            p,
            Rect::from_min_size(pos2(text_x, top + 4.0), vec2(220.0, 18.0)),
            kind_label,
            fonts::medium(12.0),
            ui::c(self.theme.text_2),
        );
        let title_rect = Rect::from_min_size(pos2(text_x, top + 24.0), vec2(text_w, 72.0));
        let title_g = ui::single_line_job(title, fonts::bold(44.0), ui::c(self.theme.text), text_w);
        let title_p = p.with_clip_rect(title_rect);
        title_p.galley(
            pos2(text_x, top + 30.0),
            title_p.layout_job(title_g),
            ui::c(self.theme.text),
        );
        let mut y = top + 30.0 + 56.0;
        ui::text_left(
            p,
            Rect::from_min_size(pos2(text_x, y), vec2(text_w, 22.0)),
            creator,
            fonts::body(17.0),
            ui::c(self.theme.text_2),
        );
        y += 28.0;
        if !description.trim().is_empty() {
            let h = ui::text_wrap(
                p,
                pos2(text_x, y),
                text_w,
                3,
                description.trim(),
                fonts::body(13.0),
                ui::c(self.theme.text_2),
            );
            y += h.min(58.0) + 10.0;
        }
        (top + 180.0 + 14.0).max(y + 8.0)
    }

    pub fn paint_show(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        let details = match &snap.show {
            Some(Ok(d)) => d.clone(),
            Some(Err(e)) => {
                self.paint_page_error(ui, painter, page, "Could not load this show", e);
                return;
            }
            None => {
                self.paint_media_loading(painter, page, now);
                return;
            }
        };
        if ui.rect_contains_pointer(page) && self.context_menu.is_none() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.collection_scroll.scroll_by(-wheel, now);
            }
        }
        self.collection_scroll.step_inertia(self.dt);
        let ctx = ui.ctx().clone();
        let p = painter.with_clip_rect(page);
        let left = page.left() + 24.0;
        let right = page.right() - 24.0;
        let off = self.collection_scroll.offset;
        let top = page.top() + 24.0 - off;
        let show = &details.show;
        let saved = details.saved == Some(true) || show.is_saved == Some(true);
        let desc = show.description.clone().unwrap_or_default();
        let hero_bottom = self.paint_media_hero(
            ui,
            &p,
            left,
            right,
            top,
            &show.name,
            "PODCAST SHOW",
            if show.publisher.is_empty() {
                "Podcast"
            } else {
                &show.publisher
            },
            &desc,
            &show.cover,
            egui_phosphor::regular::MICROPHONE,
        );
        let actions_y = hero_bottom;
        let mut x = left;
        let latest = details
            .episodes
            .iter()
            .max_by(|a, b| {
                a.release_date_ms
                    .unwrap_or(0)
                    .cmp(&b.release_date_ms.unwrap_or(0))
                    .then_with(|| a.release_date.cmp(&b.release_date))
            })
            .cloned()
            .or_else(|| details.episodes.first().cloned());
        let play_w = 156.0;
        if action_pill(
            ui,
            &p,
            Rect::from_min_size(pos2(x, actions_y), vec2(play_w, 32.0)),
            egui::Id::new("show-play-latest"),
            "Play latest",
            egui_phosphor::fill::PLAY,
            true,
            &self.theme,
        ) {
            if let Some(ep) = &latest {
                self.apply_action(Action::PlayWithContext {
                    uri: ep.uri.clone(),
                    context: Some(show.uri.clone()),
                });
            } else {
                self.play_context(&show.uri, Some(&show.uri));
            }
        }
        x += play_w + 8.0;
        let save_label = if saved { "Remove show" } else { "Save show" };
        if pill(
            ui,
            &p,
            Rect::from_min_size(pos2(x, actions_y), vec2(132.0, 32.0)),
            egui::Id::new("show-save"),
            save_label,
            if saved {
                egui_phosphor::regular::CHECK
            } else {
                egui_phosphor::regular::PLUS_CIRCLE
            },
            &self.theme,
            self.theme_mode == ThemeMode::Dark,
        ) {
            self.apply_action(Action::SaveShow(show.clone(), !saved));
        }
        x += 132.0 + 8.0;
        if pill(
            ui,
            &p,
            Rect::from_min_size(pos2(x, actions_y), vec2(54.0, 32.0)),
            egui::Id::new("show-more"),
            "",
            egui_phosphor::regular::DOTS_THREE,
            &self.theme,
            self.theme_mode == ThemeMode::Dark,
        ) {
            let items = self.show_menu(show);
            self.open_context_menu(pos2(x, actions_y + 36.0), items, now);
        }
        let list_top = actions_y + 32.0 + 20.0;
        let total_eps = details.total_episodes.max(details.episodes.len() as u32);
        ui::text_left(
            &p,
            Rect::from_min_size(pos2(left, list_top), vec2(300.0, 22.0)),
            &format!(
                "{} {} · {}",
                total_eps,
                if total_eps == 1 {
                    "episode"
                } else {
                    "episodes"
                },
                if show.publisher.is_empty() {
                    ""
                } else {
                    &show.publisher
                }
            ),
            fonts::semibold(16.0),
            ui::c(self.theme.text),
        );
        let panel_top = list_top + 32.0;
        let rows = details.episodes.len();
        let panel_h = (rows as f32 * 64.0 + 12.0).max(64.0);
        let panel = Rect::from_min_size(pos2(left, panel_top), vec2(right - left, panel_h));
        p.rect_filled(panel, ui::corner(14.0), ui::c(self.theme.fill_subtle));
        if details.episodes.is_empty() {
            ui::text_center(
                &p,
                Rect::from_min_size(
                    pos2(panel.left(), panel.top() + 18.0),
                    vec2(panel.width(), 24.0),
                ),
                "No episodes available",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
        }
        let mut y = panel.top() + 4.0;
        for (i, ep) in details.episodes.iter().enumerate() {
            let row =
                Rect::from_min_size(pos2(panel.left() + 4.0, y), vec2(panel.width() - 8.0, 64.0));
            let resp = ui
                .interact(
                    row,
                    egui::Id::new(("episode-row", i, &ep.uri)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                p.rect_filled(
                    row,
                    ui::corner(8.0),
                    glass_bg(self.theme_mode == ThemeMode::Dark, true),
                );
            }
            let art =
                Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 8.0), vec2(48.0, 48.0));
            if let Some(tex) = self.covers.get(&ctx, &ep.cover) {
                ui::paint_cover_tex(&p, art, 8.0, &tex);
            } else {
                p.rect_filled(art, ui::corner(8.0), ui::c(self.theme.panel));
                ui::icon_center(
                    &p,
                    art,
                    egui_phosphor::regular::MICROPHONE,
                    18.0,
                    ui::c(self.theme.text_3),
                );
            }
            if resp.hovered() {
                p.rect_filled(art, ui::corner(8.0), ui::black(80));
                ui::icon_fill(
                    &p,
                    art,
                    egui_phosphor::fill::PLAY,
                    16.0,
                    ui::c(self.theme.text),
                );
            }
            let text_x = art.right() + 16.0;
            let right_lock = row.right() - 98.0;
            let main_top = row.top() + 11.0;
            let mut title_x = text_x;
            if ep.explicit {
                ui::explicit_badge(
                    &p,
                    pos2(text_x + 6.5, main_top + 9.5),
                    13.0,
                    ui::c(self.theme.fill_strong),
                    ui::c(self.theme.text_2),
                );
                title_x += 20.0;
            }
            ui::text_left(
                &p,
                Rect::from_min_size(
                    pos2(title_x, main_top),
                    vec2((right_lock - title_x).max(60.0), 20.0),
                ),
                &ep.name,
                fonts::body(15.5),
                ui::c(self.theme.text),
            );
            let mut sub = String::new();
            if let Some(date) = ep.release_date.as_deref().filter(|d| !d.is_empty()) {
                sub.push_str(date);
                sub.push_str(" · ");
            }
            if ep.is_played == Some(true) {
                sub.push_str("Played · ");
            } else if let Some(resume) = ep.resume_position_ms.filter(|r| *r > 0) {
                let _ = write!(sub, "Resume {} · ", format_time(resume));
            }
            sub.push_str(if ep.is_externally_hosted {
                "External"
            } else {
                "Episode"
            });
            ui::text_left(
                &p,
                Rect::from_min_size(
                    pos2(text_x, main_top + 21.0),
                    vec2((right_lock - text_x).max(60.0), 18.0),
                ),
                &sub,
                fonts::body(13.0),
                ui::c(self.theme.text_2),
            );
            if ep.is_played == Some(true) {
                ui::icon_center(
                    &p,
                    Rect::from_center_size(
                        pos2(row.right() - 78.0, row.center().y),
                        vec2(16.0, 16.0),
                    ),
                    egui_phosphor::regular::CHECK_CIRCLE,
                    15.0,
                    ui::c(self.theme.text_3),
                );
            }
            ui::text_right(
                &p,
                Rect::from_min_size(pos2(row.right() - 66.0, row.top()), vec2(38.0, 64.0)),
                &format_time(ep.duration_ms),
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            let more =
                Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), vec2(28.0, 28.0));
            let mresp = ui.interact(
                more,
                egui::Id::new(("episode-more", i, &ep.uri)),
                Sense::click(),
            );
            ui::icon_center(
                &p,
                more,
                egui_phosphor::regular::DOTS_THREE_VERTICAL,
                18.0,
                if mresp.hovered() {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_3)
                },
            );
            if mresp.clicked() {
                let items = self.episode_menu(ep, &show);
                self.open_context_menu(pos2(more.left(), more.bottom() + 2.0), items, now);
            }
            if resp.secondary_clicked() {
                let pos = resp.interact_pointer_pos().unwrap_or(row.center());
                let items = self.episode_menu(ep, &show);
                self.open_context_menu(pos, items, now);
            }
            if resp.clicked() {
                self.play_context(&ep.uri, Some(&show.uri));
            }
            y += 64.0;
        }
        let mut footer = panel.bottom() + 12.0;
        if details.next_offset.is_some() {
            let btn = Rect::from_min_size(pos2(left, footer), vec2(132.0, 36.0));
            if pill(
                ui,
                &p,
                btn,
                egui::Id::new("show-load-more"),
                "Load more episodes",
                egui_phosphor::regular::ARROW_DOWN,
                &self.theme,
                self.theme_mode == ThemeMode::Dark,
            ) {
                self.load_more_show_episodes(&show.id);
            }
            footer += 48.0;
        }
        self.collection_scroll.max = (footer + 24.0 - page.top() - page.height()).max(0.0);
        self.collection_scroll.offset = self
            .collection_scroll
            .offset
            .clamp(0.0, self.collection_scroll.max);
    }

    pub fn paint_audiobook(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        let details = match &snap.audiobook {
            Some(Ok(d)) => d.clone(),
            Some(Err(e)) => {
                self.paint_page_error(ui, painter, page, "Could not load this audiobook", e);
                return;
            }
            None => {
                self.paint_media_loading(painter, page, now);
                return;
            }
        };
        if ui.rect_contains_pointer(page) && self.context_menu.is_none() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.collection_scroll.scroll_by(-wheel, now);
            }
        }
        self.collection_scroll.step_inertia(self.dt);
        let p = painter.with_clip_rect(page);
        let left = page.left() + 24.0;
        let right = page.right() - 24.0;
        let off = self.collection_scroll.offset;
        let top = page.top() + 24.0 - off;
        let book = &details.audiobook;
        let saved = details.saved == Some(true) || book.is_saved == Some(true);
        let author = if book.authors.is_empty() {
            "Unknown author".to_string()
        } else {
            book.authors.join(", ")
        };
        let narrator = if book.narrators.is_empty() {
            String::new()
        } else {
            format!("Narrated by {}", book.narrators.join(", "))
        };
        let creator = if narrator.is_empty() {
            author
        } else {
            format!("{author} · {narrator}")
        };
        let desc = book.description.clone().unwrap_or_default();
        let hero_bottom = self.paint_media_hero(
            ui,
            &p,
            left,
            right,
            top,
            &book.name,
            "AUDIOBOOK",
            &creator,
            &desc,
            &book.cover,
            egui_phosphor::regular::BOOK_OPEN,
        );
        let actions_y = hero_bottom;
        let mut x = left;
        let play_w = 118.0;
        if action_pill(
            ui,
            &p,
            Rect::from_min_size(pos2(x, actions_y), vec2(play_w, 32.0)),
            egui::Id::new("audiobook-play"),
            "Play",
            egui_phosphor::fill::PLAY,
            true,
            &self.theme,
        ) {
            if let Some(ch) = &details.chapters.first().cloned() {
                self.apply_action(Action::PlayWithContext {
                    uri: ch.uri.clone(),
                    context: Some(book.uri.clone()),
                });
            } else {
                self.play_context(&book.uri, Some(&book.uri));
            }
        }
        x += play_w + 8.0;
        let save_label = if saved { "Remove" } else { "Save" };
        if pill(
            ui,
            &p,
            Rect::from_min_size(pos2(x, actions_y), vec2(108.0, 32.0)),
            egui::Id::new("audiobook-save"),
            save_label,
            if saved {
                egui_phosphor::regular::CHECK
            } else {
                egui_phosphor::regular::PLUS_CIRCLE
            },
            &self.theme,
            self.theme_mode == ThemeMode::Dark,
        ) {
            self.apply_action(Action::SaveAudiobook(book.clone(), !saved));
        }
        x += 108.0 + 8.0;
        let speed = self.audio_settings.playback_speed;
        let speed_label = format!("Speed {speed:.2}x");
        if pill(
            ui,
            &p,
            Rect::from_min_size(pos2(x, actions_y), vec2(132.0, 32.0)),
            egui::Id::new("audiobook-speed"),
            &speed_label,
            egui_phosphor::regular::GAUGE,
            &self.theme,
            self.theme_mode == ThemeMode::Dark,
        ) {
            let mut items = Vec::new();
            for preset in [0.75_f64, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
                items.push(MenuItem::new(
                    &format!("speed-{preset}"),
                    &format!("{preset:.2}x"),
                    if (speed - preset).abs() < 0.005 {
                        egui_phosphor::regular::CHECK
                    } else {
                        egui_phosphor::regular::GAUGE
                    },
                    Action::SetPlaybackSpeed(preset),
                ));
            }
            self.open_context_menu(pos2(x, actions_y + 36.0), items, now);
        }
        x += 132.0 + 8.0;
        if pill(
            ui,
            &p,
            Rect::from_min_size(pos2(x, actions_y), vec2(54.0, 32.0)),
            egui::Id::new("audiobook-more"),
            "",
            egui_phosphor::regular::DOTS_THREE,
            &self.theme,
            self.theme_mode == ThemeMode::Dark,
        ) {
            let items = self.audiobook_menu(book);
            self.open_context_menu(pos2(x, actions_y + 36.0), items, now);
        }
        let list_top = actions_y + 32.0 + 20.0;
        let total_ch = details.total_chapters.max(details.chapters.len() as u32);
        ui::text_left(
            &p,
            Rect::from_min_size(pos2(left, list_top), vec2(360.0, 22.0)),
            &format!(
                "{} {}",
                total_ch,
                if total_ch == 1 { "chapter" } else { "chapters" }
            ),
            fonts::semibold(16.0),
            ui::c(self.theme.text),
        );
        let panel_top = list_top + 32.0;
        let rows = details.chapters.len();
        let panel = Rect::from_min_size(
            pos2(left, panel_top),
            vec2(right - left, (rows as f32 * 64.0 + 12.0).max(64.0)),
        );
        p.rect_filled(panel, ui::corner(14.0), ui::c(self.theme.fill_subtle));
        if details.chapters.is_empty() {
            ui::text_center(
                &p,
                Rect::from_min_size(
                    pos2(panel.left(), panel.top() + 18.0),
                    vec2(panel.width(), 24.0),
                ),
                "No chapters available",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
        }
        let mut y = panel.top() + 4.0;
        for (i, chapter) in details.chapters.iter().enumerate() {
            let row =
                Rect::from_min_size(pos2(panel.left() + 4.0, y), vec2(panel.width() - 8.0, 64.0));
            let resp = ui
                .interact(
                    row,
                    egui::Id::new(("chapter-row", i, &chapter.uri)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                p.rect_filled(
                    row,
                    ui::corner(8.0),
                    glass_bg(self.theme_mode == ThemeMode::Dark, true),
                );
            }
            let num =
                Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 8.0), vec2(48.0, 48.0));
            p.rect_filled(num, ui::corner(8.0), ui::c(self.theme.panel));
            ui::text_center(
                &p,
                num,
                &format!("{}", chapter.chapter_number.unwrap_or((i + 1) as u32)),
                fonts::semibold(16.0),
                ui::c(self.theme.text_2),
            );
            if resp.hovered() {
                p.rect_filled(num, ui::corner(8.0), ui::black(80));
                ui::icon_fill(
                    &p,
                    num,
                    egui_phosphor::fill::PLAY,
                    16.0,
                    ui::c(self.theme.text),
                );
            }
            let text_x = num.right() + 16.0;
            let right_lock = row.right() - 96.0;
            ui::text_left(
                &p,
                Rect::from_min_size(
                    pos2(text_x, row.top() + 11.0),
                    vec2((right_lock - text_x).max(60.0), 20.0),
                ),
                &chapter.name,
                fonts::body(15.5),
                ui::c(self.theme.text),
            );
            let mut sub = String::new();
            if let Some(date) = chapter.release_date.as_deref().filter(|d| !d.is_empty()) {
                sub.push_str(date);
                sub.push_str(" · ");
            }
            if chapter.is_played == Some(true) {
                sub.push_str("Played · ");
            } else if let Some(resume) = chapter.resume_position_ms.filter(|r| *r > 0) {
                let _ = write!(sub, "Resume {} · ", format_time(resume));
            }
            sub.push_str(if chapter.is_played == Some(true) {
                "Chapter"
            } else {
                "Chapter"
            });
            ui::text_left(
                &p,
                Rect::from_min_size(
                    pos2(text_x, row.top() + 32.0),
                    vec2((right_lock - text_x).max(60.0), 18.0),
                ),
                &sub,
                fonts::body(13.0),
                ui::c(self.theme.text_2),
            );
            if chapter.is_played == Some(true) {
                ui::icon_center(
                    &p,
                    Rect::from_center_size(
                        pos2(row.right() - 76.0, row.center().y),
                        vec2(16.0, 16.0),
                    ),
                    egui_phosphor::regular::CHECK_CIRCLE,
                    15.0,
                    ui::c(self.theme.text_3),
                );
            }
            ui::text_right(
                &p,
                Rect::from_min_size(pos2(row.right() - 64.0, row.top()), vec2(38.0, 64.0)),
                &format_time(chapter.duration_ms),
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            let more =
                Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), vec2(28.0, 28.0));
            let mresp = ui.interact(
                more,
                egui::Id::new(("chapter-more", i, &chapter.uri)),
                Sense::click(),
            );
            ui::icon_center(
                &p,
                more,
                egui_phosphor::regular::DOTS_THREE_VERTICAL,
                18.0,
                if mresp.hovered() {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_3)
                },
            );
            if mresp.clicked() {
                let items = self.chapter_menu(chapter, book);
                self.open_context_menu(pos2(more.left(), more.bottom() + 2.0), items, now);
            }
            if resp.secondary_clicked() {
                let pos = resp.interact_pointer_pos().unwrap_or(row.center());
                let items = self.chapter_menu(chapter, book);
                self.open_context_menu(pos, items, now);
            }
            if resp.clicked() {
                self.play_context(&chapter.uri, Some(&book.uri));
            }
            y += 64.0;
        }
        let mut footer = panel.bottom() + 12.0;
        if let Some(_next) = details.next_offset {
            let btn = Rect::from_min_size(pos2(left, footer), vec2(132.0, 36.0));
            if pill(
                ui,
                &p,
                btn,
                egui::Id::new("audiobook-load-more"),
                "Load more chapters",
                egui_phosphor::regular::ARROW_DOWN,
                &self.theme,
                self.theme_mode == ThemeMode::Dark,
            ) {
                self.load_more_audiobook_chapters(&book.id);
            }
            footer += 48.0;
        }
        self.collection_scroll.max = (footer + 24.0 - page.top() - page.height()).max(0.0);
        self.collection_scroll.offset = self
            .collection_scroll
            .offset
            .clamp(0.0, self.collection_scroll.max);
    }

    fn paint_media_loading(&self, painter: &egui::Painter, page: Rect, now: f64) {
        painter.rect_filled(page, ui::corner(12.0), ui::c(self.theme.surface));
        ui::spinner(
            painter,
            page.center(),
            14.0,
            2.2,
            ui::c(self.theme.accent),
            (now * 0.9) as f32,
        );
    }

    fn load_more_show_episodes(&mut self, id: &str) {
        let next = match self.show_cache.as_ref() {
            Some(Ok(d)) => d.next_offset,
            _ => None,
        };
        let Some(offset) = next else { return };
        match self.backend.show_episodes(id, offset, 50) {
            Ok(page) => {
                if let Some(Ok(details)) = self.show_cache.as_mut() {
                    details.episodes.extend(page.items);
                    details.next_offset = page.next_offset;
                    details.offset = page.offset;
                    details.limit = page.limit;
                    details.total_episodes = page.total;
                }
                self.snapshot_cache_at = self.now;
            }
            Err(e) => self.push_toast("Could not load more episodes", e, None, None),
        }
    }

    fn load_more_audiobook_chapters(&mut self, id: &str) {
        let next = match self.audiobook_cache.as_ref() {
            Some(Ok(d)) => d.next_offset,
            _ => None,
        };
        let Some(offset) = next else { return };
        match self.backend.audiobook_chapters(id, offset, 50) {
            Ok(page) => {
                if let Some(Ok(details)) = self.audiobook_cache.as_mut() {
                    details.chapters.extend(page.items);
                    details.next_offset = page.next_offset;
                    details.offset = page.offset;
                    details.limit = page.limit;
                    details.total_chapters = page.total;
                }
                self.snapshot_cache_at = self.now;
            }
            Err(e) => self.push_toast("Could not load more chapters", e, None, None),
        }
    }

    pub fn show_menu(&self, show: &Show) -> Vec<MenuItem> {
        let saved = show.is_saved == Some(true);
        vec![
            MenuItem::new(
                "play",
                "Play latest episode",
                egui_phosphor::regular::PLAY,
                Action::PlayContext(show.uri.clone()),
            ),
            MenuItem::new(
                "save",
                if saved { "Remove show" } else { "Save show" },
                if saved {
                    egui_phosphor::regular::CHECK
                } else {
                    egui_phosphor::regular::PLUS_CIRCLE
                },
                Action::SaveShow(show.clone(), !saved),
            ),
            MenuItem::new(
                "share",
                "Share",
                egui_phosphor::regular::SHARE_NETWORK,
                Action::OpenDialog(DialogKind::Share {
                    name: show.name.clone(),
                    uri: show.uri.clone(),
                }),
            ),
            MenuItem::new(
                "copy",
                "Copy link",
                egui_phosphor::regular::LINK,
                Action::CopyLink(show.uri.clone()),
            ),
        ]
    }

    pub fn audiobook_menu(&self, book: &Audiobook) -> Vec<MenuItem> {
        let saved = book.is_saved == Some(true);
        vec![
            MenuItem::new(
                "play",
                "Play",
                egui_phosphor::regular::PLAY,
                Action::PlayContext(book.uri.clone()),
            ),
            MenuItem::new(
                "save",
                if saved {
                    "Remove audiobook"
                } else {
                    "Save audiobook"
                },
                if saved {
                    egui_phosphor::regular::CHECK
                } else {
                    egui_phosphor::regular::PLUS_CIRCLE
                },
                Action::SaveAudiobook(book.clone(), !saved),
            ),
            MenuItem::new(
                "share",
                "Share",
                egui_phosphor::regular::SHARE_NETWORK,
                Action::OpenDialog(DialogKind::Share {
                    name: book.name.clone(),
                    uri: book.uri.clone(),
                }),
            ),
            MenuItem::new(
                "copy",
                "Copy link",
                egui_phosphor::regular::LINK,
                Action::CopyLink(book.uri.clone()),
            ),
        ]
    }

    pub fn episode_menu(&self, episode: &Episode, show: &Show) -> Vec<MenuItem> {
        let track = episode_track(episode);
        let saved = episode.is_saved == Some(true) || self.backend.is_episode_saved(&episode.uri);
        vec![
            MenuItem::new(
                "play",
                "Play",
                egui_phosphor::regular::PLAY,
                Action::PlayWithContext {
                    uri: episode.uri.clone(),
                    context: Some(show.uri.clone()),
                },
            ),
            MenuItem::new(
                "save",
                if saved {
                    "Remove saved episode"
                } else {
                    "Save episode"
                },
                if saved {
                    egui_phosphor::regular::CHECK
                } else {
                    egui_phosphor::regular::PLUS_CIRCLE
                },
                Action::SaveEpisode(episode.clone(), !saved),
            ),
            MenuItem::new(
                "next",
                "Play next",
                egui_phosphor::regular::SKIP_FORWARD,
                Action::AddQueue(track.clone()),
            ),
            MenuItem::new(
                "queue",
                "Add to queue",
                egui_phosphor::regular::QUEUE,
                Action::AddQueueEnd(track),
            ),
            MenuItem::new(
                "share",
                "Share",
                egui_phosphor::regular::SHARE_NETWORK,
                Action::OpenDialog(DialogKind::Share {
                    name: episode.name.clone(),
                    uri: episode.uri.clone(),
                }),
            ),
            MenuItem::new(
                "copy",
                "Copy link",
                egui_phosphor::regular::LINK,
                Action::CopyLink(episode.uri.clone()),
            ),
        ]
    }

    pub fn chapter_menu(&self, chapter: &Chapter, book: &Audiobook) -> Vec<MenuItem> {
        let track = chapter_track(chapter);
        vec![
            MenuItem::new(
                "play",
                "Play",
                egui_phosphor::regular::PLAY,
                Action::PlayWithContext {
                    uri: chapter.uri.clone(),
                    context: Some(book.uri.clone()),
                },
            ),
            MenuItem::new(
                "next",
                "Play next",
                egui_phosphor::regular::SKIP_FORWARD,
                Action::AddQueue(track.clone()),
            ),
            MenuItem::new(
                "queue",
                "Add to queue",
                egui_phosphor::regular::QUEUE,
                Action::AddQueueEnd(track),
            ),
            MenuItem::new(
                "share",
                "Share",
                egui_phosphor::regular::SHARE_NETWORK,
                Action::OpenDialog(DialogKind::Share {
                    name: chapter.name.clone(),
                    uri: chapter.uri.clone(),
                }),
            ),
            MenuItem::new(
                "copy",
                "Copy link",
                egui_phosphor::regular::LINK,
                Action::CopyLink(chapter.uri.clone()),
            ),
        ]
    }
}
