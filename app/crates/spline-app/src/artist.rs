//! Artist page and Local Files page.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense};

use spline_core::theme::ThemeMode;

use crate::app::{format_error_message, format_time, retry_button_label, Snapshot, SplineApp};
use crate::backend_worker::is_loading_error;
use crate::fonts;
use crate::state::*;
use crate::ui;

impl SplineApp {
    pub fn paint_artist(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        snap: &Snapshot,
        now: f64,
        id: &str,
    ) {
        let ctx = ui.ctx().clone();
        if self.state_is("loading") {
            self.paint_artist_skeleton(painter, page, now);
            return;
        }
        let res = match snap.artist.clone() {
            Some(res) => res,
            None => self.backend.get_artist(id),
        };
        let details = match res {
            Ok(d) => d,
            Err(e) => {
                if is_loading_error(&e) {
                    self.paint_artist_skeleton(painter, page, now);
                } else {
                    self.paint_page_error(ui, painter, page, "Could not load artist", &e);
                }
                return;
            }
        };
        if ui.rect_contains_pointer(page) && self.context_menu.is_none() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.artist_scroll.scroll_by(-wheel, now);
            }
        }
        self.artist_scroll.step_inertia(self.dt);
        let viewport = page;
        let off = self.artist_scroll.offset;
        let artist = &details.artist;
        let left = page.left() + 24.0;
        let right = page.right() - 24.0;
        let p = &painter.with_clip_rect(viewport);
        let top = page.top() - off;

        // 340 px photo banner: full cover photo fading into the page surface.
        let banner_h = 340.0;
        let banner = Rect::from_min_size(pos2(page.left(), top), vec2(page.width(), banner_h));
        if let Some(tex) = self.covers.get(&ctx, &artist.cover) {
            ui::rounded_image(p, banner, 0.0, tex.id(), ui::white(255), 1);
        }
        let clear = ui::with_alpha(ui::c(self.theme.surface), 0);
        let surf = ui::c(self.theme.surface);
        ui::blend_rect(
            p,
            Rect::from_min_size(pos2(page.left(), top + 40.0), vec2(page.width(), 200.0)),
            0.0,
            clear,
            surf,
        );
        p.rect_filled(
            Rect::from_min_size(
                pos2(page.left(), top + 240.0),
                vec2(page.width(), banner_h - 240.0),
            ),
            egui::CornerRadius::ZERO,
            surf,
        );

        // Inventory-required 132 px round avatar, kept at the banner's right.
        let avatar = Rect::from_min_size(pos2(right - 132.0, top + 64.0), vec2(132.0, 132.0));
        let av_resp = ui.interact(avatar, egui::Id::new("artist-avatar"), Sense::click());
        if let Some(tex) = self.covers.get(&ctx, &artist.avatar) {
            ui::paint_cover_tex(p, avatar, 66.0, &tex);
        } else if let Some(tex) = self.covers.get(&ctx, &artist.cover) {
            ui::paint_cover_tex(p, avatar, 66.0, &tex);
        } else {
            p.circle_filled(avatar.center(), 66.0, ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                avatar,
                egui_phosphor::regular::USER,
                40.0,
                ui::c(self.theme.text_3),
            );
        }
        if av_resp.hovered() {
            p.circle_stroke(
                avatar.center(),
                65.0,
                egui::Stroke::new(2.0, ui::c(self.theme.border_strong)),
            );
        }

        // The player actions sit on the banner's 20 px bottom padding.
        let actions_top = top + banner_h - 20.0 - 32.0;
        let bio_block_h = 39.0;
        let bio_top = actions_top - 16.0 - bio_block_h;
        let listeners_top = bio_top - 6.0 - 23.4;
        let name_top = listeners_top - 6.0 - 50.4;
        ui::text_left_top(
            p,
            pos2(left, name_top),
            page.width() - 48.0,
            &artist.name,
            fonts::bold(48.0),
            ui::c(self.theme.text),
        );
        let listeners = artist.monthly_listeners.or(artist.followers).unwrap_or(0) as u64;
        let listener_text = if artist.monthly_listeners.is_some() {
            format!("{} monthly listeners", crate::app::format_count(listeners))
        } else {
            format!("{} followers", crate::app::format_count(listeners))
        };
        ui::text_left(
            p,
            Rect::from_min_size(pos2(left, listeners_top), vec2(page.width() - 48.0, 23.4)),
            &listener_text,
            fonts::body(18.0),
            ui::c(self.theme.text_2),
        );
        if let Some(bio) = &artist.bio {
            if !bio.is_empty() {
                ui::text_wrap(
                    p,
                    pos2(left, bio_top),
                    560.0_f32.min(page.width() - 48.0),
                    2,
                    bio,
                    fonts::body(13.0),
                    ui::c(self.theme.text_2),
                );
            }
        }

        // Actions: Play (accent), Shuffle, Follow, Share, More (glass 52x32).
        let playing_ctx = snap
            .player
            .context
            .as_ref()
            .is_some_and(|c| c.uri == artist.uri)
            && !snap.player.paused;
        let play_label = if playing_ctx { "Pause" } else { "Play" };
        let play_tw = ui::text_width(ui, play_label, fonts::body(14.0));
        let play_w = 44.0 + 16.0 + 7.0 + play_tw;
        let play_rect = Rect::from_min_size(pos2(left, actions_top), vec2(play_w, 32.0));
        let play_resp = ui
            .interact(play_rect, egui::Id::new("artist-play"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(play_rect, ui::corner(9.0), ui::c(self.theme.accent));
        ui::icon_fill(
            p,
            Rect::from_min_size(
                pos2(play_rect.left() + 22.0, play_rect.top()),
                vec2(16.0, 32.0),
            ),
            if playing_ctx {
                egui_phosphor::fill::PAUSE
            } else {
                egui_phosphor::fill::PLAY
            },
            14.0,
            ui::c(self.theme.btn_text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(play_rect.left() + 45.0, play_rect.top()),
                vec2(play_tw + 4.0, 32.0),
            ),
            play_label,
            fonts::body(14.0),
            ui::c(self.theme.btn_text),
        );
        if play_resp.clicked() {
            if playing_ctx {
                let r = self.backend.pause();
                let _ = self.act(r, "Could not pause");
            } else {
                let uri = artist.uri.clone();
                self.play_context(&uri, Some(&uri));
            }
        }
        let glass_bg = if self.theme_mode == ThemeMode::Dark {
            ui::white(23)
        } else {
            ui::black(13)
        };
        let glass_hover = if self.theme_mode == ThemeMode::Dark {
            ui::white(41)
        } else {
            ui::black(23)
        };
        let mut ax = play_rect.right() + 8.0;
        let sh = Rect::from_min_size(pos2(ax, actions_top), vec2(52.0, 32.0));
        let sh_resp = ui
            .interact(sh, egui::Id::new("artist-shuffle"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            sh,
            ui::corner(9.0),
            if sh_resp.hovered() {
                glass_hover
            } else {
                glass_bg
            },
        );
        ui::icon_center(
            p,
            sh,
            egui_phosphor::regular::SHUFFLE,
            18.0,
            ui::c(self.theme.text),
        );
        if sh_resp.clicked() {
            let r = self.backend.set_shuffle(true);
            let _ = self.act(r, "Could not change shuffle");
            let uri = artist.uri.clone();
            self.play_context(&uri, Some(&uri));
        }
        ax += 60.0;
        // Follow toggle (inventory-required labeled glass button).
        let following = self.backend.is_saved(&artist.uri);
        let follow_label = if following { "Following" } else { "Follow" };
        let follow_tw = ui::text_width(ui, follow_label, fonts::body(13.0));
        let fw = 32.0 + 14.0 + 7.0 + follow_tw;
        let follow = Rect::from_min_size(pos2(ax, actions_top), vec2(fw, 32.0));
        let f_resp = ui
            .interact(follow, egui::Id::new("artist-follow"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            follow,
            ui::corner(9.0),
            if follow_resp_hover(f_resp.hovered(), following) {
                glass_hover
            } else {
                glass_bg
            },
        );
        ui::icon_center(
            p,
            Rect::from_min_size(pos2(follow.left() + 12.0, follow.top()), vec2(14.0, 32.0)),
            if following {
                egui_phosphor::regular::CHECK
            } else {
                egui_phosphor::regular::USER_PLUS
            },
            14.0,
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(follow.left() + 32.0, follow.top()),
                vec2(follow_tw + 4.0, 32.0),
            ),
            follow_label,
            fonts::body(13.0),
            ui::c(self.theme.text),
        );
        if f_resp.clicked() {
            self.apply_action(Action::FollowArtist(artist.clone(), !following));
        }
        ax += fw + 8.0;
        // Start radio glass button.
        let radio_label = "Start radio";
        let radio_tw = ui::text_width(ui, radio_label, fonts::body(13.0));
        let radio_w = 32.0 + 14.0 + 7.0 + radio_tw;
        let radio_btn = Rect::from_min_size(pos2(ax, actions_top), vec2(radio_w, 32.0));
        let ra_resp = ui
            .interact(radio_btn, egui::Id::new("artist-radio"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            radio_btn,
            ui::corner(9.0),
            if ra_resp.hovered() {
                glass_hover
            } else {
                glass_bg
            },
        );
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(radio_btn.left() + 12.0, radio_btn.top()),
                vec2(14.0, 32.0),
            ),
            egui_phosphor::regular::RADIO,
            14.0,
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(radio_btn.left() + 32.0, radio_btn.top()),
                vec2(radio_tw + 4.0, 32.0),
            ),
            radio_label,
            fonts::body(13.0),
            ui::c(self.theme.text),
        );
        if ra_resp.clicked() {
            self.apply_action(Action::GoToRadio {
                seed_uri: artist.uri.clone(),
                name: artist.name.clone(),
            });
        }
        ax += radio_w + 8.0;
        let share = Rect::from_min_size(pos2(ax, actions_top), vec2(52.0, 32.0));
        let s_resp = ui
            .interact(share, egui::Id::new("artist-share"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            share,
            ui::corner(9.0),
            if s_resp.hovered() {
                glass_hover
            } else {
                glass_bg
            },
        );
        ui::icon_center(
            p,
            share,
            egui_phosphor::regular::SHARE_NETWORK,
            18.0,
            ui::c(self.theme.text),
        );
        if s_resp.clicked() {
            self.apply_action(Action::OpenDialog(DialogKind::Share {
                name: artist.name.clone(),
                uri: artist.uri.clone(),
            }));
        }
        ax += 60.0;
        let more = Rect::from_min_size(pos2(ax, actions_top), vec2(52.0, 32.0));
        let m_resp = ui
            .interact(more, egui::Id::new("artist-more"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            more,
            ui::corner(9.0),
            if m_resp.hovered() {
                glass_hover
            } else {
                glass_bg
            },
        );
        ui::icon_center(
            p,
            more,
            egui_phosphor::regular::DOTS_THREE,
            18.0,
            ui::c(self.theme.text),
        );
        if m_resp.clicked() {
            let menu = self.artist_menu(artist);
            self.open_context_menu(pos2(more.left(), more.bottom() + 4.0), menu, now);
        }

        // Latest-release card (inventory-required) at the right of the banner.
        if let Some(latest) = &details.latest_release {
            if page.width() > 900.0 {
                let card_w = 320.0;
                let card_h = 82.0;
                let card = Rect::from_min_size(
                    pos2(right - card_w, top + banner_h - 20.0 - card_h),
                    vec2(card_w, card_h),
                );
                let resp = ui
                    .interact(card, egui::Id::new("artist-latest"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                p.rect_filled(card, ui::corner(12.0), ui::c(self.theme.panel));
                ui::outline_rect(
                    p,
                    card,
                    12.0,
                    ui::scale_alpha(ui::c(self.theme.border), 0.5),
                );
                let art = Rect::from_min_size(
                    pos2(card.left() + 9.0, card.top() + 9.0),
                    vec2(64.0, 64.0),
                );
                if let Some(tex) = self.covers.get(&ctx, &latest.cover) {
                    ui::paint_cover_tex(p, art, 8.0, &tex);
                } else {
                    p.rect_filled(art, ui::corner(8.0), ui::c(self.theme.elevated));
                }
                if resp.hovered() {
                    p.rect_filled(art, ui::corner(8.0), ui::black(110));
                    ui::circle_play(
                        p,
                        art.center(),
                        28.0,
                        ui::c(self.theme.accent),
                        ui::c(self.theme.btn_text),
                        true,
                        false,
                        false,
                        0.0,
                    );
                }
                let ltx = art.right() + 12.0;
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(ltx, card.top() + 17.0),
                        vec2(card.right() - ltx - 10.0, 14.4),
                    ),
                    "Latest release",
                    fonts::body(12.0),
                    ui::c(self.theme.text_3),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(ltx, card.top() + 32.0),
                        vec2(card.right() - ltx - 10.0, 17.5),
                    ),
                    &latest.name,
                    fonts::medium(14.0),
                    ui::c(self.theme.text),
                );
                let kind = match latest.album_type.as_str() {
                    "album" => "Album",
                    "ep" => "EP",
                    "single" => "Single",
                    "compilation" => "Compilation",
                    other => other,
                };
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(ltx, card.top() + 50.0),
                        vec2(card.right() - ltx - 10.0, 16.25),
                    ),
                    &format!("{kind} • {}", latest.year),
                    fonts::body(13.0),
                    ui::c(self.theme.text_2),
                );
                if resp.clicked() {
                    self.navigate(Route::Album(latest.id.clone()));
                }
            }
        }

        // Body sections start 28 px below the 340 px banner.
        let mut y = top + banner_h + 28.0;
        let popular: Vec<(usize, &spline_core::models::Track)> =
            details.popular_tracks.iter().enumerate().collect();
        if !popular.is_empty() {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(left, y), vec2(260.0, 30.8)),
                "Popular",
                fonts::medium(22.0),
                ui::c(self.theme.text),
            );
            let show_count = if self.artist_show_all {
                popular.len()
            } else {
                popular.len().min(5)
            };
            if popular.len() > 5 {
                let lbl = if self.artist_show_all {
                    "Show less"
                } else {
                    "Show all"
                };
                let sr = Rect::from_min_size(pos2(right - 92.0, y), vec2(92.0, 30.8));
                let sresp = ui
                    .interact(sr, egui::Id::new("artist-show-all"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui::text_right(
                    p,
                    sr,
                    lbl,
                    fonts::body(13.0),
                    if sresp.hovered() {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_2)
                    },
                );
                if sresp.clicked() {
                    self.artist_show_all = !self.artist_show_all;
                }
            }
            let mut row_y = y + 30.8 + 16.0 - 14.0;
            for (idx, track) in popular.iter().take(show_count) {
                let row =
                    Rect::from_min_size(pos2(left - 8.0, row_y), vec2(page.width() - 32.0, 64.0));
                let resp = ui
                    .interact(
                        row,
                        egui::Id::new(("artist-track", idx, &track.uri)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    let bg = if spline_core::theme::ThemeMode::Light == self.theme_mode {
                        ui::black(15)
                    } else {
                        ui::white(20)
                    };
                    p.rect_filled(row, ui::corner(8.0), bg);
                }
                let art_x = row.left() + 8.0;
                let art = Rect::from_min_size(pos2(art_x, row.top() + 8.0), vec2(48.0, 48.0));
                if let Some(tex) = self.covers.get(&ctx, &track.cover) {
                    ui::paint_cover_tex(p, art, 8.0, &tex);
                } else {
                    p.rect_filled(art, ui::corner(8.0), ui::c(self.theme.panel));
                }
                let text_x = art.right() + 16.0;
                let main_top = row.top() + (64.0 - (19.2 + 2.0 + 18.0)) / 2.0;
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(text_x, main_top), vec2(row.width() - 220.0, 20.0)),
                    &track.name,
                    fonts::body(16.0),
                    ui::c(self.theme.text),
                );
                let mut sub_x = text_x;
                if track.explicit {
                    ui::explicit_badge(
                        p,
                        pos2(sub_x + 6.5, main_top + 19.2 + 2.0 + 9.0),
                        13.0,
                        ui::c(self.theme.fill_strong),
                        ui::c(self.theme.text_2),
                    );
                    sub_x += 18.0;
                }
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(sub_x, main_top + 19.2 + 2.0),
                        vec2((row.right() - sub_x - 150.0).max(40.0), 18.0),
                    ),
                    &track
                        .artists
                        .iter()
                        .map(|a| a.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    fonts::body(15.0),
                    ui::c(self.theme.text_2),
                );
                let dur_x = row.right() - 92.0;
                ui::text_right(
                    p,
                    Rect::from_min_size(pos2(dur_x, row.top()), vec2(48.0, 64.0)),
                    &format_time(track.duration_ms),
                    fonts::body(14.0),
                    ui::c(self.theme.text_3),
                );
                let more_rect = Rect::from_center_size(
                    pos2(row.right() - 18.0, row.center().y),
                    vec2(28.0, 28.0),
                );
                let mresp = ui.interact(
                    more_rect,
                    egui::Id::new(("artist-track-more", idx, &track.uri)),
                    Sense::click(),
                );
                ui::icon_center(
                    p,
                    more_rect,
                    egui_phosphor::regular::DOTS_THREE_VERTICAL,
                    20.0,
                    if mresp.hovered() {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if mresp.clicked() {
                    let menu = self.track_menu(track, "artist", None);
                    self.open_context_menu(
                        pos2(more_rect.left(), more_rect.bottom() + 2.0),
                        menu,
                        now,
                    );
                }
                if resp.secondary_clicked() {
                    let menu = self.track_menu(track, "artist", None);
                    let pos = resp.interact_pointer_pos().unwrap_or(row.center());
                    self.open_context_menu(pos, menu, now);
                }
                if resp.clicked() {
                    let ctx_uri = artist.uri.clone();
                    let uri = track.uri.clone();
                    self.play_context(&uri, Some(&ctx_uri));
                }
                row_y += 64.0;
            }
            y = row_y + 40.0;
        }

        // Fans also like (related artists).
        {
            let related = self.related_cache.clone();
            let was_loading = related.is_none();
            let items: Vec<spline_core::models::Artist> = match related {
                Some(Ok(list)) => list,
                Some(Err(_)) | None => Vec::new(),
            };
            if items.is_empty() {
                if was_loading {
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(left, y), vec2(260.0, 20.0)),
                        "Loading related artists…",
                        fonts::body(12.0),
                        ui::c(self.theme.text_3),
                    );
                    y += 30.0;
                }
            } else {
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(left, y), vec2(320.0, 30.8)),
                    "Fans also like",
                    fonts::medium(22.0),
                    ui::c(self.theme.text),
                );
                y += 30.8 + 16.0;
                let card_w = 160.0;
                let gap = 20.0;
                let max_cards = (((page.width() - 48.0) / (card_w + gap)).floor() as usize).max(1);
                let mut chosen: Option<Route> = None;
                let mut menu_pending: Option<(egui::Pos2, Vec<MenuItem>)> = None;
                for (i, rel) in items.iter().take(max_cards).enumerate() {
                    let card_x = left + i as f32 * (card_w + gap);
                    let art = Rect::from_min_size(pos2(card_x, y), vec2(card_w, card_w));
                    let resp = ui
                        .interact(
                            art,
                            egui::Id::new(("related-artist", &rel.id)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    let avatar_url = if rel.avatar.is_empty() {
                        rel.cover.as_str()
                    } else {
                        rel.avatar.as_str()
                    };
                    if let Some(tex) = self.covers.get(&ctx, avatar_url) {
                        ui::paint_cover_tex(p, art, card_w / 2.0, &tex);
                    } else {
                        p.circle_filled(art.center(), card_w / 2.0, ui::c(self.theme.elevated));
                        ui::icon_center(
                            p,
                            art,
                            egui_phosphor::regular::USER,
                            40.0,
                            ui::c(self.theme.text_3),
                        );
                    }
                    if resp.hovered() {
                        p.circle_stroke(
                            art.center(),
                            card_w / 2.0 - 1.0,
                            egui::Stroke::new(2.0, ui::c(self.theme.border_strong)),
                        );
                    }
                    if resp.clicked() {
                        chosen = Some(Route::Artist(rel.id.clone()));
                    }
                    if resp.secondary_clicked() {
                        let pos = resp.interact_pointer_pos().unwrap_or(art.center());
                        menu_pending = Some((pos, self.artist_menu(rel)));
                    }
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(card_x, art.bottom() + 8.0), vec2(card_w, 18.0)),
                        &rel.name,
                        fonts::medium(14.0),
                        ui::c(self.theme.text),
                    );
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(card_x, art.bottom() + 26.0), vec2(card_w, 16.0)),
                        "Artist",
                        fonts::body(13.0),
                        ui::c(self.theme.text_3),
                    );
                }
                y += card_w + 46.0 + 40.0;
                if let Some(route) = chosen {
                    self.navigate(route);
                    return;
                }
                if let Some((pos, menu)) = menu_pending {
                    self.open_context_menu(pos, menu, now);
                }
            }
        }

        // Albums and singles shelves.
        for (section_title, albums) in [
            ("Albums", &details.albums),
            ("Singles and EPs", &details.singles),
        ] {
            if albums.is_empty() {
                continue;
            }
            ui::text_left(
                p,
                Rect::from_min_size(pos2(left, y), vec2(260.0, 30.8)),
                section_title,
                fonts::medium(22.0),
                ui::c(self.theme.text),
            );
            y += 30.8 + 16.0;
            let card_w = 180.0;
            let gap = 16.0;
            for (i, album) in albums.iter().enumerate() {
                let card = Rect::from_min_size(
                    pos2(left + i as f32 * (card_w + gap), y),
                    vec2(card_w, card_w + 46.0),
                );
                if card.left() > page.right() + 40.0 {
                    break;
                }
                let art = Rect::from_min_size(card.min, vec2(card_w, card_w));
                let resp = ui
                    .interact(
                        art,
                        egui::Id::new(("artist-album", &album.id)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if let Some(tex) = self.covers.get(&ctx, &album.cover) {
                    ui::paint_cover_tex(p, art, 8.0, &tex);
                } else {
                    p.rect_filled(art, ui::corner(8.0), ui::c(self.theme.elevated));
                }
                if resp.hovered() {
                    p.rect_filled(art, ui::corner(8.0), ui::white(24));
                    let pr = Rect::from_center_size(
                        pos2(art.right() - 28.0, art.bottom() - 28.0),
                        vec2(36.0, 36.0),
                    );
                    let pr_resp = ui.interact(
                        pr,
                        egui::Id::new(("artist-album-play", &album.id)),
                        Sense::click(),
                    );
                    ui::circle_play(
                        p,
                        pr.center(),
                        32.0,
                        ui::c(self.theme.accent),
                        ui::c(self.theme.btn_text),
                        true,
                        pr_resp.hovered(),
                        false,
                        0.0,
                    );
                    if pr_resp.clicked() {
                        let uri = album.uri.clone();
                        self.play_context(&uri, Some(&uri));
                    }
                }
                if resp.clicked() {
                    self.navigate(Route::Album(album.id.clone()));
                }
                if resp.secondary_clicked() {
                    let menu = self.album_menu(album);
                    let pos = resp.interact_pointer_pos().unwrap_or(art.center());
                    self.open_context_menu(pos, menu, now);
                }
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(card.left(), art.bottom() + 8.0), vec2(card_w, 17.5)),
                    &album.name,
                    fonts::medium(14.0),
                    ui::c(self.theme.text),
                );
                let kind = match album.album_type.as_str() {
                    "album" => "Album",
                    "ep" => "EP",
                    "single" => "Single",
                    "compilation" => "Compilation",
                    other => other,
                };
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(card.left(), art.bottom() + 25.5),
                        vec2(card_w, 16.25),
                    ),
                    &format!("{} • {}", album.year, kind),
                    fonts::body(13.0),
                    ui::c(self.theme.text_3),
                );
            }
            if albums.len() as f32 * (card_w + gap) > page.width() - 48.0 {
                // Overflow shelf: next section starts cleanly; horizontal scroll is available on wide layouts.
            }
            y += card_w + 46.0 + 40.0;
        }

        // About section.
        let bio = artist.bio.clone().unwrap_or_default();
        let about_top = y;
        ui::text_left(
            p,
            Rect::from_min_size(pos2(left, y), vec2(260.0, 32.0)),
            "About",
            fonts::semibold(22.0),
            ui::c(self.theme.text),
        );
        y += 42.0;
        if bio.is_empty() {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(left, y), vec2(page.width() - 48.0, 22.0)),
                "No biography is available for this artist.",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            y += 40.0;
        } else {
            let max_w = 700.0;
            let w = (page.width() - 48.0).min(max_w);
            let max_rows = if self.artist_about_open { 40 } else { 3 };
            let h = ui::text_wrap(
                p,
                pos2(left, y),
                w,
                max_rows,
                &bio,
                fonts::body(13.5),
                ui::c(self.theme.text_2),
            );
            y += h + 10.0;
            let toggles: [(&str, bool); 2] = [
                (
                    if self.artist_about_open {
                        "Show less"
                    } else {
                        "Show more"
                    },
                    true,
                ),
                ("Artist info", false),
            ];
            let mut tx = left;
            for (label, toggle_inline) in toggles {
                let tw = ui::text_width(ui, label, fonts::body(13.0));
                let rect = Rect::from_min_size(pos2(tx, y), vec2(tw + 8.0, 22.0));
                let resp =
                    ui.interact(rect, egui::Id::new(("artist-about", label)), Sense::click());
                ui::text_left(
                    p,
                    rect,
                    label,
                    fonts::body(13.0),
                    if resp.hovered() {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_2)
                    },
                );
                if resp.clicked() {
                    if toggle_inline {
                        self.artist_about_open = !self.artist_about_open;
                    } else {
                        self.apply_action(Action::OpenDialog(DialogKind::AboutArtist {
                            artist_id: artist.id.clone(),
                        }));
                    }
                }
                tx += tw + 24.0;
            }
            y += 30.0;
        }
        let _ = about_top;
        let _ = theme_support(self.theme_mode);

        // Content height.
        let total = y + 20.0 - page.top() + off;
        self.artist_scroll.max = (total - page.height()).max(0.0);
        self.artist_scroll.offset = self.artist_scroll.offset.clamp(0.0, self.artist_scroll.max);

        let mut sc = std::mem::take(&mut self.artist_scroll);
        ui::overlay_scrollbar(
            ui,
            painter,
            viewport,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.artist_scroll = sc;
    }

    fn paint_artist_skeleton(&self, painter: &egui::Painter, page: Rect, now: f64) {
        let base = ui::c(self.theme.panel);
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(page.min, vec2(page.width(), 340.0)),
            0.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(
                pos2(page.left() + 24.0, page.top() + 180.0),
                vec2(132.0, 132.0),
            ),
            66.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(
                pos2(page.left() + 184.0, page.top() + 220.0),
                vec2(280.0, 40.0),
            ),
            8.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(
                pos2(page.left() + 184.0, page.top() + 274.0),
                vec2(200.0, 18.0),
            ),
            4.0,
            base,
            now,
        );
        for i in 0..4 {
            let y = page.top() + 400.0 + i as f32 * 64.0;
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(page.left() + 24.0, y), vec2(48.0, 48.0)),
                8.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(page.left() + 88.0, y + 8.0), vec2(240.0, 14.0)),
                4.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(page.left() + 88.0, y + 28.0), vec2(150.0, 12.0)),
                4.0,
                base,
                now,
            );
        }
    }

    pub fn paint_local_files(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        if ui.rect_contains_pointer(page) && self.context_menu.is_none() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.local_scroll.scroll_by(-wheel, now);
            }
        }
        self.local_scroll.step_inertia(self.dt);
        let p = &painter.with_clip_rect(page);
        let mut scan_error: Option<String> = None;
        let tracks = if let Some(scan) = &self.local_scan {
            match scan {
                Ok(v) => v.clone(),
                Err(e) => {
                    scan_error = Some(e.clone());
                    Vec::new()
                }
            }
        } else {
            match &snap.local {
                Some(Ok(v)) => v.clone(),
                Some(Err(e)) => {
                    scan_error = Some(e.clone());
                    Vec::new()
                }
                None => self.backend.local_tracks().unwrap_or_default(),
            }
        };
        let left = page.left() + 24.0;
        let right = page.right() - 24.0;
        let off = self.local_scroll.offset;
        let offscreen = page.top() + 24.0 - off;
        let ctx = ui.ctx().clone();

        // Cover 140x140 at (left, top) using the bundled Local Files artwork.
        let cover = Rect::from_min_size(pos2(left, offscreen), vec2(140.0, 140.0));
        let cover_url = crate::assets::local_files_cover();
        if let Some(tex) = self.covers.get(&ctx, &cover_url) {
            ui::paint_cover_tex(p, cover, 6.0, &tex);
        } else {
            p.rect_filled(cover, ui::corner(6.0), ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                cover,
                egui_phosphor::regular::FOLDER,
                46.0,
                ui::c(self.theme.text_2),
            );
        }
        let text_x = cover.right() + 20.0;
        let text_w = (right - text_x).max(160.0);
        ui::text_left(
            p,
            Rect::from_min_size(pos2(text_x, offscreen + 34.0), vec2(text_w, 54.0)),
            crate::i18n::t(&self.settings.language, "Local Files"),
            fonts::bold(48.0),
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(text_x, offscreen + 34.0 + 56.0), vec2(text_w, 24.0)),
            crate::i18n::t(&self.settings.language, "From this computer"),
            fonts::body(18.0),
            ui::c(self.theme.text_2),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(text_x, offscreen + 34.0 + 88.0), vec2(text_w, 18.0)),
            &format!(
                "{} {}",
                tracks.len(),
                if tracks.len() == 1 { "track" } else { "tracks" }
            ),
            fonts::body(14.0),
            ui::c(self.theme.text_2),
        );

        // Action row: Play all on the left, local-count chip on the right.
        let actions_y = offscreen + 140.0 + 16.0;
        let glass_bg = if self.theme_mode == ThemeMode::Dark {
            ui::white(23)
        } else {
            ui::black(13)
        };
        let label = crate::i18n::t(&self.settings.language, "Play all");
        let tw = ui::text_width(ui, label, fonts::body(14.0));
        let play_w = tw + 67.0;
        let play_all = Rect::from_min_size(pos2(left, actions_y), vec2(play_w, 32.0));
        let pa_resp = ui
            .interact(play_all, egui::Id::new("local-play-all"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            play_all,
            ui::corner(9.0),
            if pa_resp.hovered() {
                ui::c(self.theme.accent).gamma_multiply(0.92)
            } else {
                ui::c(self.theme.accent)
            },
        );
        ui::icon_fill(
            p,
            Rect::from_min_size(pos2(play_all.left() + 22.0, actions_y), vec2(16.0, 32.0)),
            egui_phosphor::fill::PLAY,
            16.0,
            ui::c(self.theme.btn_text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(play_all.left() + 45.0, actions_y),
                vec2(tw + 4.0, 32.0),
            ),
            label,
            fonts::body(14.0),
            ui::c(self.theme.btn_text),
        );
        if pa_resp.clicked() {
            if let Some(first) = tracks.first() {
                let ctx_uri = "spotify:collection:local".to_string();
                self.play_context(&first.uri, Some(&ctx_uri));
            }
        }
        let mut bx = left + play_w + 8.0;
        let choose = Rect::from_min_size(pos2(bx, actions_y), vec2(132.0, 32.0));
        let c_resp = ui
            .interact(choose, egui::Id::new("local-choose-folder"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            choose,
            ui::corner(9.0),
            if c_resp.hovered() {
                ui::white(41)
            } else {
                glass_bg
            },
        );
        ui::icon_center(
            p,
            Rect::from_min_size(pos2(choose.left() + 12.0, actions_y), vec2(15.0, 32.0)),
            egui_phosphor::regular::FOLDER_OPEN,
            15.0,
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(choose.left() + 33.0, actions_y), vec2(94.0, 32.0)),
            "Choose folder",
            fonts::body(13.0),
            ui::c(self.theme.text),
        );
        if c_resp.clicked() {
            self.apply_action(Action::PickLocalFolder);
        }
        bx += 132.0 + 8.0;
        let scan_btn = Rect::from_min_size(pos2(bx, actions_y), vec2(84.0, 32.0));
        let s_resp = ui
            .interact(scan_btn, egui::Id::new("local-scan"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            scan_btn,
            ui::corner(9.0),
            if s_resp.hovered() {
                ui::c(self.theme.accent).gamma_multiply(0.92)
            } else {
                ui::c(self.theme.accent)
            },
        );
        ui::text_center(
            p,
            scan_btn,
            "Scan",
            fonts::body(13.5),
            ui::c(self.theme.btn_text),
        );
        if s_resp.clicked() {
            self.apply_action(Action::ScanLocalFolder);
        }
        let chip_text = format!("{} local tracks", tracks.len());
        let chip_tw = ui::text_width(ui, &chip_text, fonts::body(13.0));
        let chip_w = chip_tw + 24.0;
        let chip = Rect::from_min_size(pos2(right - chip_w, actions_y), vec2(chip_w, 32.0));
        p.rect_filled(chip, ui::corner(9.0), glass_bg);
        ui::text_center(
            p,
            chip,
            &chip_text,
            fonts::body(13.0),
            ui::c(self.theme.text),
        );

        let mut y = actions_y + 32.0 + 12.0;
        if !self.local_folder.trim().is_empty() {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(left, y), vec2(page.width() - 48.0, 18.0)),
                &format!("Folder: {}", self.local_folder),
                fonts::body(12.0),
                ui::c(self.theme.text_3),
            );
            y += 20.0;
        }
        if let Some(err) = &scan_error {
            let h = ui::text_wrap(
                p,
                pos2(left, y),
                page.width() - 48.0,
                2,
                &format!("Local folder error: {err}"),
                fonts::body(12.0),
                Color32::from_rgb(0xf8, 0x71, 0x71),
            );
            y += h + 6.0;
        }
        y += 8.0;
        if tracks.is_empty() {
            let center_x = page.center().x;
            let icon = Rect::from_center_size(pos2(center_x, y + 60.0), vec2(56.0, 56.0));
            p.circle_filled(icon.center(), 28.0, ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                icon,
                egui_phosphor::regular::FOLDER,
                24.0,
                ui::c(self.theme.text_2),
            );
            p.text(
                pos2(center_x, y + 108.0),
                egui::Align2::CENTER_CENTER,
                "No local files found",
                fonts::semibold(19.0),
                ui::c(self.theme.text),
            );
            p.text(
                pos2(center_x, y + 134.0),
                egui::Align2::CENTER_CENTER,
                "Choose a folder on this computer and press Scan.",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            y += 200.0;
        } else {
            let panel = Rect::from_min_size(
                pos2(left, y),
                vec2(page.width() - 48.0, tracks.len() as f32 * 64.0 + 8.0),
            );
            p.rect_filled(panel, ui::corner(14.0), ui::c(self.theme.fill_subtle));
            let mut ry = y + 4.0;
            for (i, track) in tracks.iter().enumerate() {
                let row = Rect::from_min_size(
                    pos2(panel.left() + 4.0, ry),
                    vec2(panel.width() - 8.0, 64.0),
                );
                let resp = ui
                    .interact(
                        row,
                        egui::Id::new(("local-track", i, &track.uri)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                let hover_bg = if self.theme_mode == ThemeMode::Dark {
                    ui::white(20)
                } else {
                    ui::black(15)
                };
                if resp.hovered() {
                    p.rect_filled(row, ui::corner(8.0), hover_bg);
                }
                let art =
                    Rect::from_min_size(pos2(row.left() + 8.0, row.top() + 8.0), vec2(48.0, 48.0));
                if let Some(tex) = self.covers.get(&ctx, &track.cover) {
                    ui::paint_cover_tex(p, art, 8.0, &tex);
                } else {
                    p.rect_filled(art, ui::corner(8.0), ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        art,
                        egui_phosphor::regular::MUSIC_NOTES,
                        18.0,
                        ui::c(self.theme.text_3),
                    );
                }
                if resp.hovered() {
                    p.rect_filled(art, ui::corner(8.0), ui::black(80));
                    ui::icon_fill(
                        p,
                        art,
                        egui_phosphor::fill::PLAY,
                        16.0,
                        ui::c(self.theme.text),
                    );
                }
                let text_x = art.right() + 16.0;
                let text_right = row.right() - 104.0;
                let main_top = row.top() + (64.0 - (19.2 + 2.0 + 18.0)) / 2.0;
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(text_x, main_top),
                        vec2((text_right - text_x).max(60.0), 20.0),
                    ),
                    &track.name,
                    fonts::body(16.0),
                    ui::c(self.theme.text),
                );
                let mut sub_x = text_x;
                if track.explicit {
                    ui::explicit_badge(
                        p,
                        pos2(text_x + 6.5, main_top + 19.2 + 2.0 + 9.0),
                        13.0,
                        ui::c(self.theme.fill_strong),
                        ui::c(self.theme.text_2),
                    );
                    sub_x += 18.0;
                }
                let artist_text = track
                    .artists
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let sub_text = if track.album.name.is_empty() || track.album.name == "Local files" {
                    artist_text
                } else {
                    format!("{artist_text} · {}", track.album.name)
                };
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(sub_x, main_top + 19.2 + 2.0),
                        vec2((text_right - sub_x).max(40.0), 18.0),
                    ),
                    &sub_text,
                    fonts::body(15.0),
                    ui::c(self.theme.text_2),
                );
                let dur_x = row.right() - 92.0;
                ui::text_right(
                    p,
                    Rect::from_min_size(pos2(dur_x, row.top()), vec2(48.0, 64.0)),
                    &format_time(track.duration_ms),
                    fonts::body(14.0),
                    ui::c(self.theme.text_3),
                );
                let more_rect = Rect::from_center_size(
                    pos2(row.right() - 18.0, row.center().y),
                    vec2(28.0, 28.0),
                );
                let mresp = ui.interact(
                    more_rect,
                    egui::Id::new(("local-more", i, &track.uri)),
                    Sense::click(),
                );
                ui::icon_center(
                    p,
                    more_rect,
                    egui_phosphor::regular::DOTS_THREE_VERTICAL,
                    20.0,
                    if mresp.hovered() {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if mresp.clicked() {
                    let menu = self.track_menu(track, "local", None);
                    self.open_context_menu(
                        pos2(more_rect.left(), more_rect.bottom() + 2.0),
                        menu,
                        now,
                    );
                }
                if resp.secondary_clicked() {
                    let menu = self.track_menu(track, "local", None);
                    let pos = resp.interact_pointer_pos().unwrap_or(row.center());
                    self.open_context_menu(pos, menu, now);
                }
                if resp.clicked() {
                    let uri = track.uri.clone();
                    self.play_context(&uri, Some("spotify:collection:local"));
                }
                ry += 64.0;
            }
            y = panel.bottom();
        }
        self.local_scroll.max = (y + 24.0 - page.top() - page.height()).max(0.0);
        self.local_scroll.offset = self.local_scroll.offset.clamp(0.0, self.local_scroll.max);
    }

    pub fn paint_page_error(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        title: &str,
        message: &str,
    ) {
        let rate_hold = self.backend.rate_limit_hold();
        let remaining = self.backend.rate_limit_remaining_secs();
        let display = format_error_message(message, rate_hold, remaining);
        let retry_label = retry_button_label("Try again", rate_hold, remaining);
        let center = page.center();
        let icon = Rect::from_center_size(pos2(center.x, center.y - 60.0), vec2(62.0, 62.0));
        painter.circle_filled(icon.center(), 31.0, ui::c(self.theme.elevated));
        ui::icon_center(
            painter,
            icon,
            egui_phosphor::regular::WARNING_CIRCLE,
            26.0,
            ui::c(self.theme.text_2),
        );
        painter.text(
            pos2(center.x, center.y - 10.0),
            egui::Align2::CENTER_CENTER,
            title,
            fonts::semibold(22.0),
            ui::c(self.theme.text),
        );
        ui::wrap_centered(
            painter,
            Rect::from_center_size(pos2(center.x, center.y + 20.0), vec2(420.0, 40.0)),
            &display,
            fonts::body(13.5),
            ui::c(self.theme.text_3),
        );
        let btn = Rect::from_center_size(pos2(center.x, center.y + 66.0), vec2(132.0, 36.0));
        let resp = ui.interact(btn, egui::Id::new("page-error-retry"), Sense::click());
        painter.rect_filled(btn, ui::corner(8.0), ui::c(self.theme.accent));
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
}

fn follow_resp_hover(hovered: bool, following: bool) -> bool {
    hovered && !following
}

fn theme_support(mode: ThemeMode) -> bool {
    mode == ThemeMode::Light
}
