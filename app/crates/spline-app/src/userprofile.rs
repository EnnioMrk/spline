//! Public user profile page: avatar, name, follower/following counts, public
//! playlists and a follow toggle.

use eframe::egui::{self, pos2, vec2, CursorIcon, Rect, Sense};
use spline_core::models::UserProfile;
use spline_core::theme::ThemeMode;

use crate::app::{format_error_message, retry_button_label, spotify_link, Snapshot, SplineApp};
use crate::fonts;
use crate::state::*;
use crate::ui;

/// True when `list` (the signed-in user's followed accounts) contains
/// `profile`. Matching accepts id, URI, or the username suffix.
pub(crate) fn is_following_user(
    profile: &UserProfile,
    list: &[spline_core::models::UserRef],
) -> bool {
    list.iter().any(|u| {
        u.id.eq_ignore_ascii_case(&profile.id)
            || u.uri.eq_ignore_ascii_case(&profile.uri)
            || u.uri
                .strip_prefix("spotify:user:")
                .is_some_and(|h| h.eq_ignore_ascii_case(&profile.username))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str, uri: &str) -> spline_core::models::UserRef {
        spline_core::models::UserRef {
            id: id.into(),
            uri: uri.into(),
            name: id.into(),
            avatar: String::new(),
        }
    }

    fn profile() -> UserProfile {
        UserProfile {
            id: "maya".into(),
            uri: "spotify:user:maya".into(),
            username: "maya".into(),
            name: "Maya Chen".into(),
            avatar: String::new(),
            followers: None,
            following: None,
            public_playlists: vec![],
            total_public_playlists: None,
        }
    }

    #[test]
    fn follow_match_uses_id_uri_or_handle() {
        let p = profile();
        assert!(!is_following_user(&p, &[]));
        assert!(is_following_user(&p, &[user("maya", "spotify:user:maya")]));
        assert!(is_following_user(&p, &[user("other", "spotify:user:maya")]));
        assert!(!is_following_user(
            &p,
            &[user("other", "spotify:user:other")]
        ));
    }
}

impl SplineApp {
    pub fn paint_user_profile(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        _snap: &Snapshot,
        now: f64,
        id: &str,
    ) {
        let cache = self.user_profile_cache.clone();
        match cache {
            Some(Ok(profile)) => self.paint_user_profile_body(ui, painter, page, &profile, id, now),
            Some(Err(err)) => {
                let center = page.center();
                let icon =
                    Rect::from_center_size(pos2(center.x, center.y - 60.0), vec2(62.0, 62.0));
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
                    "Could not load this profile",
                    fonts::semibold(22.0),
                    ui::c(self.theme.text),
                );
                let rate_hold = self.backend.rate_limit_hold();
                let remaining = self.backend.rate_limit_remaining_secs();
                let display = format_error_message(&err, rate_hold, remaining);
                let retry_label = retry_button_label("Try again", rate_hold, remaining);
                ui::wrap_centered(
                    painter,
                    Rect::from_center_size(pos2(center.x, center.y + 20.0), vec2(440.0, 40.0)),
                    &display,
                    fonts::body(13.5),
                    ui::c(self.theme.text_3),
                );
                let btn =
                    Rect::from_center_size(pos2(center.x, center.y + 66.0), vec2(132.0, 36.0));
                let resp = ui.interact(btn, egui::Id::new("user-retry"), Sense::click());
                painter.rect_filled(btn, ui::corner(8.0), ui::c(self.theme.accent));
                ui::text_center(
                    painter,
                    btn,
                    &retry_label,
                    fonts::body(13.0),
                    ui::c(self.theme.btn_text),
                );
                if resp.clicked() {
                    if !(self.backend.rate_limit_hold()
                        && self.backend.rate_limit_remaining_secs() > 0)
                    {
                        self.apply_action(Action::Retry);
                        self.user_profile_cache = None;
                    }
                }
            }
            None => self.paint_user_skeleton(painter, page, now),
        }
    }

    fn paint_user_profile_body(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        profile: &UserProfile,
        requested_id: &str,
        now: f64,
    ) {
        let ctx = ui.ctx().clone();
        if ui.rect_contains_pointer(page) && self.context_menu.is_none() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.user_scroll.scroll_by(-wheel, now);
            }
        }
        self.user_scroll.step_inertia(self.dt);
        let left = page.left() + 24.0;
        let right = page.right() - 24.0;
        let content_w = (right - left).max(200.0);
        let off = self.user_scroll.offset;
        let clip = painter.with_clip_rect(page);
        let p = &clip;

        // Tinted header band.
        let band_h = 220.0_f32.min(page.height() * 0.42);
        let band = Rect::from_min_size(
            pos2(page.left(), page.top() - off),
            vec2(page.width(), band_h),
        );
        let acc = self.theme.accent;
        let tint = spline_core::theme::Color {
            r: acc.r,
            g: acc.g,
            b: acc.b,
            a: if self.theme_mode == ThemeMode::Light {
                56
            } else {
                92
            },
        };
        let top_col = ui::c(tint);
        ui::blend_rect(p, band, 0.0, top_col, ui::scale_alpha(top_col, 0.0));

        let avatar = Rect::from_min_size(pos2(left, band.top() + 42.0), vec2(120.0, 120.0));
        if let Some(tex) = self.covers.get(&ctx, &profile.avatar) {
            ui::paint_cover_tex(p, avatar, 60.0, &tex);
        } else {
            p.circle_filled(avatar.center(), 60.0, ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                avatar,
                egui_phosphor::regular::USER,
                44.0,
                ui::c(self.theme.text_3),
            );
        }
        p.circle_stroke(
            avatar.center(),
            59.0,
            egui::Stroke::new(2.0, ui::c(self.theme.border)),
        );

        let tx = avatar.right() + 20.0;
        let tw = (right - tx).max(180.0);
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, avatar.top() + 4.0), vec2(tw, 44.0)),
            &profile.name,
            fonts::bold(38.0),
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, avatar.top() + 52.0), vec2(tw, 20.0)),
            &format!("@{}", profile.username),
            fonts::body(14.0),
            ui::c(self.theme.text_2),
        );
        let mut meta = Vec::new();
        if let Some(f) = profile.followers {
            meta.push(format!("{} followers", crate::app::format_count(f)));
        }
        if let Some(f) = profile.following {
            meta.push(format!("{} following", crate::app::format_count(f)));
        }
        if let Some(total) = profile
            .total_public_playlists
            .or(Some(profile.public_playlists.len() as u32))
        {
            meta.push(format!("{total} public playlists"));
        }
        ui::text_left(
            p,
            Rect::from_min_size(pos2(tx, avatar.top() + 76.0), vec2(tw, 18.0)),
            &meta.join(" · "),
            fonts::body(13.0),
            ui::c(self.theme.text_3),
        );

        // Follow state from the followed-users list.
        let is_following = self
            .followed_users_cache
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .is_some_and(|list| is_following_user(profile, list));
        let follow_id = if profile.username.is_empty() {
            profile.id.clone()
        } else {
            profile.username.clone()
        };
        let pending = self
            .follow_pending
            .as_ref()
            .is_some_and(|(pid, _)| pid.eq_ignore_ascii_case(&follow_id));
        let actions_y = band.top() + band_h - 46.0;
        let follow_label = if pending {
            "Working…"
        } else if is_following {
            "Following"
        } else {
            "Follow"
        };
        let glow = if self.theme_mode == ThemeMode::Dark {
            ui::white(23)
        } else {
            ui::black(13)
        };
        let fw = ui::text_width(ui, follow_label, fonts::body(13.0)) + 46.0;
        let follow_btn = Rect::from_min_size(pos2(tx, actions_y), vec2(fw, 32.0));
        let fresp = ui
            .interact(follow_btn, egui::Id::new("user-follow"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let follow_bg = if is_following {
            if fresp.hovered() {
                ui::white(41)
            } else {
                glow
            }
        } else {
            ui::c(self.theme.accent)
        };
        p.rect_filled(follow_btn, ui::corner(9.0), follow_bg);
        let fg = if is_following {
            ui::c(self.theme.text)
        } else {
            ui::c(self.theme.btn_text)
        };
        let ficon = if is_following {
            egui_phosphor::regular::CHECK
        } else {
            egui_phosphor::regular::USER_PLUS
        };
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(follow_btn.left() + 12.0, follow_btn.top()),
                vec2(14.0, 32.0),
            ),
            ficon,
            14.0,
            fg,
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(follow_btn.left() + 32.0, follow_btn.top()),
                vec2(fw - 36.0, 32.0),
            ),
            follow_label,
            fonts::body(13.0),
            fg,
        );
        if fresp.clicked() && !pending {
            self.apply_action(Action::FollowUser {
                id: follow_id.clone(),
                follow: !is_following,
            });
        }

        let mut ax = follow_btn.right() + 8.0;
        let link_label = "Open in Spotify";
        let lw = ui::text_width(ui, link_label, fonts::body(13.0)) + 44.0;
        let link_btn = Rect::from_min_size(pos2(ax, actions_y), vec2(lw, 32.0));
        let lresp = ui
            .interact(link_btn, egui::Id::new("user-open-spotify"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            link_btn,
            ui::corner(9.0),
            if lresp.hovered() { ui::white(41) } else { glow },
        );
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(link_btn.left() + 10.0, link_btn.top()),
                vec2(14.0, 32.0),
            ),
            egui_phosphor::regular::ARROW_SQUARE_OUT,
            14.0,
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(link_btn.left() + 30.0, link_btn.top()),
                vec2(lw - 34.0, 32.0),
            ),
            link_label,
            fonts::body(13.0),
            ui::c(self.theme.text),
        );
        if lresp.clicked() {
            self.apply_action(Action::OpenLink(spotify_link(&profile.uri)));
        }
        ax += lw + 8.0;
        let copy_label = "Copy link";
        let cw = ui::text_width(ui, copy_label, fonts::body(13.0)) + 46.0;
        if ax + cw < right {
            let copy_btn = Rect::from_min_size(pos2(ax, actions_y), vec2(cw, 32.0));
            let cresp = ui
                .interact(copy_btn, egui::Id::new("user-copy-link"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                copy_btn,
                ui::corner(9.0),
                if cresp.hovered() { ui::white(41) } else { glow },
            );
            ui::icon_center(
                p,
                Rect::from_min_size(
                    pos2(copy_btn.left() + 11.0, copy_btn.top()),
                    vec2(14.0, 32.0),
                ),
                egui_phosphor::regular::LINK,
                14.0,
                ui::c(self.theme.text),
            );
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(copy_btn.left() + 31.0, copy_btn.top()),
                    vec2(cw - 34.0, 32.0),
                ),
                copy_label,
                fonts::body(13.0),
                ui::c(self.theme.text),
            );
            if cresp.clicked() {
                self.apply_action(Action::CopyLink(profile.uri.clone()));
            }
        }

        // Public playlists grid.
        let mut y = band.top() + band_h + 16.0;
        ui::text_left(
            p,
            Rect::from_min_size(pos2(left, y), vec2(content_w, 30.0)),
            "Public playlists",
            fonts::medium(22.0),
            ui::c(self.theme.text),
        );
        y += 38.0;
        let playlists = profile.public_playlists.clone();
        if playlists.is_empty() {
            ui::text_left(
                p,
                Rect::from_min_size(pos2(left, y), vec2(content_w, 22.0)),
                "No public playlists to show.",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
            y += 38.0;
        } else {
            let cols = if content_w >= 760.0 { 5 } else { 4 };
            let gap = 20.0;
            let card_w = ((content_w - gap * (cols as f32 - 1.0)) / cols as f32).min(180.0);
            let card_h = card_w + 44.0;
            let mut chosen: Option<Action> = None;
            let mut context: Option<(egui::Pos2, Vec<MenuItem>)> = None;
            for (idx, pl) in playlists.iter().enumerate() {
                let col = idx % cols;
                let row = idx / cols;
                let card_rect = Rect::from_min_size(
                    pos2(
                        left + col as f32 * (card_w + gap),
                        y + row as f32 * (card_h + gap),
                    ),
                    vec2(card_w, card_w),
                );
                if card_rect.bottom() < page.top() || card_rect.top() > page.bottom() + 30.0 {
                    continue;
                }
                let resp = ui
                    .interact(
                        card_rect,
                        egui::Id::new(("user-playlist", idx, &pl.id)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if let Some(tex) = self.covers.get(&ctx, &pl.cover) {
                    ui::paint_cover_tex(p, card_rect, 8.0, &tex);
                } else {
                    p.rect_filled(card_rect, ui::corner(8.0), ui::c(self.theme.elevated));
                    ui::icon_center(
                        p,
                        card_rect,
                        egui_phosphor::regular::PLAYLIST,
                        30.0,
                        ui::c(self.theme.text_3),
                    );
                }
                if resp.hovered() {
                    p.rect_filled(card_rect, ui::corner(8.0), ui::white(20));
                }
                if resp.clicked() {
                    chosen = Some(Action::Navigate(Route::Playlist(pl.id.clone())));
                }
                if resp.secondary_clicked() {
                    context = Some((
                        resp.interact_pointer_pos().unwrap_or(card_rect.center()),
                        self.playlist_menu(pl),
                    ));
                }
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(card_rect.left(), card_rect.bottom() + 8.0),
                        vec2(card_w, 18.0),
                    ),
                    &pl.name,
                    fonts::medium(14.0),
                    ui::c(self.theme.text),
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(card_rect.left(), card_rect.bottom() + 26.0),
                        vec2(card_w, 16.0),
                    ),
                    &format!(
                        "{} {}",
                        pl.track_count,
                        if pl.track_count == 1 { "song" } else { "songs" }
                    ),
                    fonts::body(13.0),
                    ui::c(self.theme.text_3),
                );
            }
            let rows = playlists.len().div_ceil(cols);
            y += rows as f32 * (card_h + gap);
            if let Some(action) = chosen {
                self.apply_action(action);
            }
            if let Some((pos, menu)) = context {
                self.open_context_menu(pos, menu, now);
            }
        }
        let _ = requested_id;
        let total = y + 20.0 - page.top() + off;
        self.user_scroll.max = (total - page.height()).max(0.0);
        self.user_scroll.offset = self.user_scroll.offset.clamp(0.0, self.user_scroll.max);
        let mut sc = std::mem::take(&mut self.user_scroll);
        ui::overlay_scrollbar(
            ui,
            painter,
            page,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.user_scroll = sc;
    }

    fn paint_user_skeleton(&self, painter: &egui::Painter, page: Rect, now: f64) {
        let base = ui::c(self.theme.elevated);
        let left = page.left() + 24.0;
        let avatar = Rect::from_min_size(pos2(left, page.top() + 64.0), vec2(120.0, 120.0));
        ui::skeleton_rect(painter, avatar, 60.0, base, now);
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left + 144.0, page.top() + 82.0), vec2(240.0, 30.0)),
            6.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left + 144.0, page.top() + 124.0), vec2(160.0, 16.0)),
            4.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left, page.top() + 260.0), vec2(180.0, 24.0)),
            5.0,
            base,
            now,
        );
        for i in 0..4 {
            let art = Rect::from_min_size(
                pos2(left + i as f32 * 200.0, page.top() + 310.0),
                vec2(175.0, 175.0),
            );
            if art.right() > page.right() {
                break;
            }
            ui::skeleton_rect(painter, art, 8.0, base, now);
        }
    }
}
