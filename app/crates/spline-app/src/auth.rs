//! Signed-out auth gate: Spline-styled welcome surface with Connect Spotify,
//! waiting state with Cancel, exact error area, help, and event sync.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense, Stroke};
use spline_core::models::{LoginPoll, WebTokenStatus};
use spline_core::spotify::config::{STREAMING_REDIRECT_URI, WEB_API_REDIRECT_URI};
use spline_core::theme::ThemeMode;

use crate::app::{SplineApp, WEB_COOKIE_HINT_SHORT, WEB_COOKIE_HINT_TITLE};
use crate::fonts;
use crate::state::*;
use crate::ui;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthPhase {
    Idle,
    Waiting,
}

#[derive(Clone, Debug)]
pub struct AuthGate {
    pub phase: AuthPhase,
    pub error: Option<String>,
    pub help_open: bool,
    pub seen_events: usize,
    pub opened_at: f64,
    pub signed_out_seen: bool,
}

impl Default for AuthGate {
    fn default() -> Self {
        Self {
            phase: AuthPhase::Idle,
            error: None,
            help_open: false,
            seen_events: 0,
            opened_at: 0.0,
            signed_out_seen: false,
        }
    }
}

impl AuthGate {
    /// Apply a login poll result to the gate state. Returns the transition
    /// name ("signed_in", "failed", "cancelled") when the wait ended.
    pub fn on_poll(&mut self, poll: LoginPoll) -> Option<&'static str> {
        match poll {
            LoginPoll::Pending | LoginPoll::Idle => None,
            LoginPoll::Succeeded => {
                self.phase = AuthPhase::Idle;
                self.error = None;
                Some("signed_in")
            }
            LoginPoll::Failed(message) => {
                self.phase = AuthPhase::Idle;
                self.error = Some(message);
                Some("failed")
            }
            LoginPoll::Cancelled => {
                self.phase = AuthPhase::Idle;
                self.error = None;
                Some("cancelled")
            }
        }
    }
}

impl SplineApp {
    /// Show the optional sp_dc cookie hint once. Never blocks login or use.
    pub(crate) fn prompt_web_cookie_hint(&mut self) {
        if self.web_cookie_hint_toasted {
            return;
        }
        if matches!(self.backend.web_token_status(), WebTokenStatus::User { .. }) {
            return;
        }
        self.web_cookie_hint_toasted = true;
        self.push_toast(
            WEB_COOKIE_HINT_TITLE,
            WEB_COOKIE_HINT_SHORT,
            Some("Open settings"),
            Some(Action::OpenWebCookieSettings),
        );
    }

    /// Poll auth events and any running login every frame. Returns true while
    /// the app is signed out and must show the gate.
    pub fn sync_auth(&mut self, now: f64) -> bool {
        let events = self.backend.auth_events();
        if events.len() < self.auth_gate.seen_events {
            self.auth_gate.seen_events = 0;
        }
        let new_events: Vec<_> = events
            .iter()
            .skip(self.auth_gate.seen_events)
            .cloned()
            .collect();
        self.auth_gate.seen_events = events.len();
        for event in new_events {
            match event.kind.as_str() {
                "auth_error" => {
                    self.auth_gate.error = Some(event.message.clone());
                    self.auth_gate.phase = AuthPhase::Idle;
                    if !event.message.is_empty() {
                        self.push_toast("Spotify session error", event.message, None, None);
                    }
                }
                "logout" => {
                    self.auth_gate.phase = AuthPhase::Idle;
                    self.auth_gate.error = None;
                    self.web_cookie_hint_toasted = false;
                }
                "login" => {
                    self.auth_gate.phase = AuthPhase::Idle;
                    self.auth_gate.error = None;
                }
                "web_cookie_hint" => {
                    self.prompt_web_cookie_hint();
                }
                _ => {}
            }
        }
        let authed = self.backend.auth_status().authenticated;
        if authed {
            if self.auth_gate.phase != AuthPhase::Idle {
                self.auth_gate.phase = AuthPhase::Idle;
            }
            if self.auth_gate.error.is_some() && !events.iter().any(|e| e.kind == "auth_error") {
                self.auth_gate.error = None;
            }
            if self.auth_gate.signed_out_seen {
                self.auth_gate.signed_out_seen = false;
                self.after_sign_in(now);
            }
            return false;
        }
        self.auth_gate.signed_out_seen = true;
        if self.auth_gate.opened_at == 0.0 {
            self.auth_gate.opened_at = now;
        }
        if self.auth_gate.phase == AuthPhase::Waiting {
            let poll = self.backend.login_poll();
            match self.auth_gate.on_poll(poll) {
                Some("signed_in") => self.after_sign_in(now),
                Some("failed") => {}
                Some("cancelled") => {
                    self.push_toast("Sign-in cancelled", "No account was connected", None, None);
                }
                _ => {}
            }
        }
        !self.backend.auth_status().authenticated
    }

    pub fn start_login(&mut self) {
        if self.auth_gate.phase == AuthPhase::Waiting {
            return;
        }
        match self.backend.login_start() {
            Ok(()) => {
                self.auth_gate.error = None;
                self.auth_gate.phase = AuthPhase::Waiting;
            }
            Err(err) => {
                self.auth_gate.phase = AuthPhase::Idle;
                self.auth_gate.error = Some(err);
            }
        }
    }

    pub fn cancel_login(&mut self) {
        if self.auth_gate.phase != AuthPhase::Waiting {
            return;
        }
        let _ = self.backend.login_cancel();
        self.auth_gate.phase = AuthPhase::Idle;
        self.push_toast("Sign-in cancelled", "No account was connected", None, None);
    }

    fn after_sign_in(&mut self, now: f64) {
        self.auth_gate.signed_out_seen = false;
        self.route = Route::Home;
        self.history = vec![Route::Home];
        self.history_index = 0;
        self.route_start = now;
        self.start_time = now;
        self.auth_gate.opened_at = now;
        self.invalidate_snapshot();
        self.push_toast("Signed in to Spotify", "Loading your library", None, None);
        self.prompt_web_cookie_hint();
    }

    pub fn do_logout(&mut self) {
        match self.backend.logout() {
            Ok(()) => {
                let now = self.now;
                self.auth_gate.opened_at = now;
                self.auth_gate.phase = AuthPhase::Idle;
                self.auth_gate.error = None;
                self.auth_gate.help_open = false;
                self.route = Route::Home;
                self.history = vec![Route::Home];
                self.history_index = 0;
                self.queue_open = false;
                self.search_open = false;
                self.fullscreen_open = false;
                self.settings_open = false;
                self.profile_open = false;
                self.dialog = None;
                self.context_menu = None;
                self.side_open = false;
                self.web_cookie_input.clear();
                self.cookie_pending = None;
                self.friends_cache = None;
                self.friends_loaded = false;
                self.friend_hidden.clear();
                self.account_info_cache = None;
                self.followed_users_cache = None;
                self.user_profile_cache = None;
                self.toasts.clear();
                self.web_cookie_hint_toasted = false;
                self.lyrics = None;
                self.lyrics_error = None;
                self.lyrics_loaded_uri.clear();
                self.invalidate_snapshot();
                self.push_toast("Signed out", "Spotify session cleared", None, None);
            }
            Err(err) => self.push_toast("Could not sign out", err, None, None),
        }
    }

    pub fn paint_auth_gate(&mut self, ui: &mut egui::Ui, screen: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter().clone();
        // Full-window backdrop.
        painter.rect_filled(screen, ui::corner(12.0), ui::c(self.theme.bg));
        let accent = ui::c(self.theme.accent);
        let glow = if self.theme_mode == ThemeMode::Dark {
            ui::scale_alpha(accent, 0.18)
        } else {
            ui::scale_alpha(accent, 0.14)
        };
        ui::radial_glow(
            &painter,
            pos2(screen.center().x, screen.top() + 80.0),
            screen.width() * 0.38,
            glow,
        );
        if !self.reduced() {
            let phase = (now * 0.35) as f32;
            ui::radial_glow(
                &painter,
                pos2(
                    screen.left() + 120.0 + phase.sin() * 20.0,
                    screen.bottom() - 100.0,
                ),
                220.0,
                ui::scale_alpha(ui::c(self.theme.red), 0.07),
            );
        }

        let card_w = 520.0_f32.min(screen.width() - 48.0);
        let mut card_h = 384.0_f32;
        if self.auth_gate.error.is_some() {
            card_h += 78.0;
        }
        if self.auth_gate.help_open {
            card_h += 156.0;
        }
        if self.auth_gate.phase == AuthPhase::Waiting {
            card_h += 30.0;
        }
        let card = Rect::from_center_size(
            screen.center() + vec2(0.0, -10.0),
            vec2(card_w, card_h.min(screen.height() - 40.0)),
        );
        let e = if self.reduced() {
            1.0
        } else {
            ui::ease_out_calm(ui::progress(now, self.auth_gate.opened_at, 320.0))
        };
        let card = Rect::from_center_size(card.center() + vec2(0.0, 12.0 * (1.0 - e)), card.size());
        painter.rect_filled(
            card,
            ui::corner(20.0),
            ui::scale_alpha(ui::c(self.theme.elevated), 0.55 + 0.45 * e),
        );
        ui::outline_rect(
            &painter,
            card,
            20.0,
            ui::scale_alpha(ui::c(self.theme.border), 0.8),
        );

        let cx = card.center().x;
        let mut y = card.top() + 34.0;

        // Brand mark, 56px.
        let logo = Rect::from_center_size(pos2(cx, y + 28.0), vec2(56.0, 56.0));
        let mark = Rect::from_center_size(logo.center(), vec2(48.0, 48.0));
        self.paint_brand_mark_pub(&painter, mark);
        y += 68.0;

        painter.text(
            pos2(cx, y + 16.0),
            egui::Align2::CENTER_CENTER,
            "Spline",
            fonts::display(38.0),
            ui::c(self.theme.text),
        );
        y += 44.0;
        ui::wrap_centered(
            &painter,
            Rect::from_center_size(pos2(cx, y + 16.0), vec2(card_w - 72.0, 32.0)),
            "Your Spotify library, queue and lyrics in one quiet native window.",
            fonts::body(14.0),
            ui::c(self.theme.text_2),
        );
        y += 44.0;

        let authenticated_hint = if self.backend.auth_status().streaming.unwrap_or(false) {
            "Playback streams from Spotify Premium through Spotify Connect. \
             A Premium account is required for in-app audio."
        } else {
            "Controls use Spotify Connect remote playback. \
             A Premium account is required for playback control."
        };
        let note =
            Rect::from_min_size(pos2(card.left() + 28.0, y), vec2(card.width() - 56.0, 56.0));
        painter.rect_filled(note, ui::corner(10.0), ui::c(self.theme.fill_subtle));
        ui::icon_center(
            &painter,
            Rect::from_min_size(note.min + vec2(10.0, 0.0), vec2(20.0, 56.0)),
            egui_phosphor::regular::SPOTIFY_LOGO,
            18.0,
            ui::c(self.theme.accent_text),
        );
        ui::text_wrap(
            &painter,
            pos2(note.left() + 38.0, note.top() + 10.0),
            note.width() - 52.0,
            2,
            authenticated_hint,
            fonts::body(12.5),
            ui::c(self.theme.text_2),
        );
        y += 74.0;

        // Error area.
        if let Some(err) = &self.auth_gate.error {
            let err = err.clone();
            let err_rect =
                Rect::from_min_size(pos2(card.left() + 28.0, y), vec2(card.width() - 56.0, 66.0));
            let err_bg = Color32::from_rgba_unmultiplied(0xf8, 0x71, 0x71, 26);
            painter.rect_filled(err_rect, ui::corner(10.0), err_bg);
            ui::outline_rect(
                &painter,
                err_rect,
                10.0,
                Color32::from_rgba_unmultiplied(0xf8, 0x71, 0x71, 90),
            );
            ui::icon_center(
                &painter,
                Rect::from_min_size(err_rect.min + vec2(10.0, 0.0), vec2(20.0, 20.0)),
                egui_phosphor::regular::WARNING_CIRCLE,
                16.0,
                Color32::from_rgb(0xf8, 0x90, 0x90),
            );
            ui::text_left(
                &painter,
                Rect::from_min_size(
                    pos2(err_rect.left() + 38.0, err_rect.top() + 2.0),
                    vec2(err_rect.width() - 50.0, 18.0),
                ),
                "Spotify sign-in failed",
                fonts::medium(12.5),
                Color32::from_rgb(0xf8, 0xa0, 0xa0),
            );
            ui::text_wrap(
                &painter,
                pos2(err_rect.left() + 38.0, err_rect.top() + 22.0),
                err_rect.width() - 50.0,
                2,
                &err,
                fonts::body(12.0),
                ui::c(self.theme.text_2),
            );
            y += 78.0;
        }

        // Primary action / waiting state.
        let btn_w = 232.0_f32.min(card.width() - 56.0);
        let btn = Rect::from_center_size(pos2(cx, y + 22.0), vec2(btn_w, 44.0));
        match self.auth_gate.phase {
            AuthPhase::Idle => {
                let resp = ui
                    .interact(btn, egui::Id::new("gate-connect"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let col = if resp.hovered() {
                    accent.gamma_multiply(1.08)
                } else {
                    accent
                };
                painter.rect_filled(btn, ui::corner(10.0), col);
                ui::icon_fill(
                    &painter,
                    Rect::from_min_size(pos2(btn.left() + 22.0, btn.top()), vec2(22.0, 44.0)),
                    egui_phosphor::fill::SPOTIFY_LOGO,
                    18.0,
                    ui::c(self.theme.btn_text),
                );
                ui::text_left(
                    &painter,
                    Rect::from_min_size(
                        pos2(btn.left() + 48.0, btn.top()),
                        vec2(btn.width() - 60.0, 44.0),
                    ),
                    "Connect Spotify",
                    fonts::medium(14.5),
                    ui::c(self.theme.btn_text),
                );
                if resp.clicked() {
                    self.start_login();
                }
            }
            AuthPhase::Waiting => {
                painter.rect_filled(btn, ui::corner(10.0), ui::c(self.theme.fill));
                ui::spinner(
                    &painter,
                    pos2(btn.left() + 32.0, btn.center().y),
                    7.0,
                    1.7,
                    ui::c(self.theme.accent_text),
                    (now * 0.9) as f32,
                );
                ui::text_left(
                    &painter,
                    Rect::from_min_size(
                        pos2(btn.left() + 48.0, btn.top()),
                        vec2(btn.width() - 58.0, 44.0),
                    ),
                    "Waiting for browser…",
                    fonts::body(13.5),
                    ui::c(self.theme.text),
                );
                let cancel =
                    Rect::from_center_size(pos2(cx, btn.bottom() + 30.0), vec2(104.0, 32.0));
                let resp = ui
                    .interact(cancel, egui::Id::new("gate-cancel"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                painter.rect_filled(
                    cancel,
                    ui::corner(8.0),
                    if resp.hovered() {
                        ui::c(self.theme.hover)
                    } else {
                        ui::c(self.theme.fill)
                    },
                );
                ui::text_center(
                    &painter,
                    cancel,
                    "Cancel",
                    fonts::body(13.0),
                    ui::c(self.theme.text),
                );
                if resp.clicked() {
                    self.cancel_login();
                }
                y += 44.0;
            }
        }
        y += 72.0;

        // Help link and help panel.
        let link_rect = Rect::from_center_size(pos2(cx, y + 10.0), vec2(160.0, 24.0));
        let lresp = ui
            .interact(link_rect, egui::Id::new("gate-help"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        ui::text_center(
            &painter,
            link_rect,
            "Trouble signing in?",
            fonts::body(12.5),
            ui::scale_alpha(
                ui::c(self.theme.accent_text),
                if lresp.hovered() { 1.0 } else { 0.85 },
            ),
        );
        if lresp.clicked() {
            self.auth_gate.help_open = !self.auth_gate.help_open;
        }
        if self.auth_gate.help_open {
            let help_h = 132.0;
            let help_rect = Rect::from_min_size(
                pos2(card.left() + 28.0, y + 28.0),
                vec2(card.width() - 56.0, help_h),
            );
            painter.rect_filled(help_rect, ui::corner(10.0), ui::c(self.theme.fill_subtle));
            let web_redirect = std::env::var("SPLINE_SPOTIFY_REDIRECT_URI")
                .unwrap_or_else(|_| WEB_API_REDIRECT_URI.into());
            let streaming_redirect = std::env::var("SPLINE_SPOTIFY_STREAMING_REDIRECT_URI")
                .unwrap_or_else(|_| STREAMING_REDIRECT_URI.into());
            let text = format!(
                "1. Keep each browser page open until it confirms sign-in.\n\
                 2. After updating, sign in again: old tokens now cover playback only.\n\
                 3. Default redirects: {web_redirect} (Web API), {streaming_redirect} (playback).\n\
                 4. Set SPLINE_SPOTIFY_CLIENT_ID only for a custom Spotify Developer app."
            );
            ui::text_wrap(
                &painter,
                help_rect.min + vec2(12.0, 10.0),
                help_rect.width() - 24.0,
                6,
                &text,
                fonts::body(11.5),
                ui::c(self.theme.text_2),
            );
        }
        let _ = (&ctx, Stroke::NONE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_poll_state_machine_handles_all_outcomes() {
        let mut gate = AuthGate {
            phase: AuthPhase::Waiting,
            ..AuthGate::default()
        };
        assert_eq!(gate.on_poll(LoginPoll::Pending), None);
        assert_eq!(gate.phase, AuthPhase::Waiting);

        assert_eq!(
            gate.on_poll(LoginPoll::Failed("invalid_grant: bad code".into())),
            Some("failed")
        );
        assert_eq!(gate.phase, AuthPhase::Idle);
        assert_eq!(gate.error.as_deref(), Some("invalid_grant: bad code"));

        gate.phase = AuthPhase::Waiting;
        assert_eq!(gate.on_poll(LoginPoll::Succeeded), Some("signed_in"));
        assert_eq!(gate.phase, AuthPhase::Idle);
        assert!(gate.error.is_none());

        gate.error = Some("old".into());
        gate.phase = AuthPhase::Waiting;
        assert_eq!(gate.on_poll(LoginPoll::Cancelled), Some("cancelled"));
        assert_eq!(gate.phase, AuthPhase::Idle);
        assert!(gate.error.is_none());
    }
}
