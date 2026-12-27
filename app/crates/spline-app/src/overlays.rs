//! Modals and dialogs: dialog host (create/edit playlist, add to playlist,
//! confirm, share, blend settings, report lyrics, stats, artist about),
//! settings modal and profile modal.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense, Stroke};
use spline_core::backend::BackendResult;
use spline_core::models::{BlendInfo, Playlist, PlaylistPatch, Track};
use spline_core::theme::{Color, ThemeMode};

use crate::app::{
    format_error_message, format_time, playback_error_display, rate_limit_status_text,
    retry_button_enabled, retry_button_label, spotify_link, web_api_status_text,
    web_token_status_text, Snapshot, SplineApp, WEB_COOKIE_HINT_BODY, WEB_COOKIE_HINT_HEADING,
};
use crate::backend_worker::is_loading_error;
use crate::fonts;
use crate::state::*;
use crate::ui;

const DIALOG_BACKDROP: u8 = 38;
const SETTINGS_BACKDROP: u8 = 38;
const BTN_H: f32 = 44.0;

impl SplineApp {
    // ============================== Dialog host ==============================

    pub fn paint_dialog(&mut self, ui: &mut egui::Ui, snap: &Snapshot, screen: Rect, now: f64) {
        let mut dlg = match self.dialog.take() {
            Some(d) => d,
            None => return,
        };
        let ctx = ui.ctx().clone();
        let e = ui::ease_out_calm(self.dialog_t);
        let painter = ui.painter().clone();

        // Backdrop: black/15, click closes only on a click with little movement.
        let backdrop = ui.interact(
            screen,
            egui::Id::new("dialog-backdrop"),
            Sense::click_and_drag(),
        );
        self.paint_blur_layer(&painter, screen, e);
        painter.rect_filled(
            screen,
            egui::CornerRadius::ZERO,
            ui::black((DIALOG_BACKDROP as f32 * e) as u8),
        );
        let busy_block = dialog_busy(&dlg, self, now);
        let close_on_backdrop = matches!(
            dlg.kind,
            DialogKind::Confirm { .. }
                | DialogKind::CreatePlaylist { .. }
                | DialogKind::EditPlaylist { .. }
                | DialogKind::ImportTracks { .. }
                | DialogKind::Share { .. }
                | DialogKind::StatsNerds
                | DialogKind::AboutArtist { .. }
                | DialogKind::Credits { .. }
        );
        if backdrop.clicked() && close_on_backdrop && !busy_block && self.dialog_t > 0.7 {
            let _ = ctx;
            self.dialog = None;
            return;
        }

        let (width, mut height, base_title, subtitle) = self.dialog_chrome(&dlg, snap);
        let mut title = base_title.to_string();
        let mut subtitle = subtitle;
        if let DialogKind::AboutArtist { artist_id } = &dlg.kind {
            if let Ok(d) = self.backend.get_artist(artist_id) {
                title = format!("About {}", d.artist.name);
                subtitle = None;
                let bio = d.artist.bio.clone().unwrap_or_default();
                let mut lines = 0usize;
                if bio.is_empty() {
                    lines = 1;
                } else {
                    for para in bio.split('\n') {
                        let t = para.trim();
                        if t.is_empty() {
                            lines += 1;
                        } else {
                            let tw = ui::text_width(ui, t, fonts::body(13.0));
                            lines += ((tw / 480.0).ceil() as usize).max(1);
                        }
                    }
                }
                height = 342.4 + lines as f32 * 20.15;
            }
        }
        let w = width.min(screen.width() - 32.0);
        let h = height.min(screen.height() - 32.0);
        let center = screen.center() + vec2(0.0, 10.0 * (1.0 - e));
        let rect =
            Rect::from_center_size(center, vec2(w * (0.97 + 0.03 * e), h * (0.97 + 0.03 * e)));
        // Shadow then glass panel.
        painter.rect_filled(
            rect.translate(vec2(0.0, 16.0)),
            ui::corner(20.0),
            ui::black(64),
        );
        painter.rect_filled(rect, ui::corner(20.0), ui::c(self.theme.surface_glass));

        let pad = 20.0;
        let inner = rect.shrink(pad);
        // Header.
        ui::text_left(
            &painter,
            Rect::from_min_size(inner.min, vec2(inner.width() - 36.0, 24.0)),
            &title,
            fonts::semibold(17.0),
            ui::c(self.theme.text),
        );
        if let Some(sub) = subtitle {
            ui::text_left(
                &painter,
                Rect::from_min_size(
                    inner.min + vec2(0.0, 28.0),
                    vec2(inner.width() - 36.0, 17.5),
                ),
                &sub,
                fonts::body(12.5),
                ui::c(self.theme.text_3),
            );
        }
        let close_rect = Rect::from_min_size(
            pos2(inner.right() - 28.0, inner.top() - 2.0),
            vec2(28.0, 28.0),
        );
        let cresp = ui
            .interact(close_rect, egui::Id::new("dialog-close"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if cresp.hovered() && !busy_block {
            painter.rect_filled(close_rect, ui::corner(8.0), ui::c(self.theme.hover));
        }
        ui::icon_center(
            &painter,
            close_rect,
            if busy_block {
                egui_phosphor::regular::SPINNER
            } else {
                egui_phosphor::regular::X
            },
            17.0,
            ui::scale_alpha(ui::c(self.theme.text_2), if busy_block { 0.4 } else { 1.0 }),
        );
        ui::stroke_rect(
            &painter,
            close_rect.expand(2.0),
            10.0,
            2.0,
            ui::c(self.theme.accent),
        );
        if cresp.clicked() && !busy_block {
            self.dialog = None;
            return;
        }

        let body_top = inner.top() + 61.0;
        let mut keep = true;
        match dlg.kind.clone() {
            DialogKind::CreatePlaylist { tracks } => {
                keep = self.paint_create_playlist(
                    ui, &painter, inner, body_top, &mut dlg, snap, now, &tracks,
                );
            }
            DialogKind::EditPlaylist { id } => {
                keep = self
                    .paint_edit_playlist(ui, &painter, inner, body_top, &mut dlg, snap, now, &id);
            }
            DialogKind::ImportTracks { playlist_id } => {
                keep = self.paint_import_tracks(
                    ui,
                    &painter,
                    inner,
                    body_top,
                    &mut dlg,
                    now,
                    &playlist_id,
                );
            }
            DialogKind::AddToPlaylist { tracks } => {
                keep = self.paint_add_to_playlist(
                    ui, &painter, inner, body_top, &mut dlg, snap, now, &tracks,
                );
            }
            DialogKind::Confirm {
                title,
                desc,
                confirm,
                danger,
                then,
            } => {
                ui::text_wrap(
                    &painter,
                    pos2(inner.left(), body_top),
                    inner.width(),
                    4,
                    &desc,
                    fonts::body(13.0),
                    ui::c(self.theme.text_2),
                );
                let actions_y = rect.bottom() - pad - BTN_H;
                let cancel =
                    Rect::from_min_size(pos2(inner.right() - 160.0, actions_y), vec2(72.0, BTN_H));
                let ok =
                    Rect::from_min_size(pos2(inner.right() - 80.0, actions_y), vec2(80.0, BTN_H));
                if self.dialog_button(ui, &painter, cancel, "Cancel", false, false) {
                    self.dialog = None;
                    return;
                }
                let ok_col = if danger {
                    Color32::from_rgb(0xef, 0x44, 0x44)
                } else {
                    ui::c(self.theme.accent)
                };
                let ok_fg = if danger {
                    Color32::WHITE
                } else {
                    ui::c(self.theme.btn_text)
                };
                if custom_button(ui, &painter, ok, confirm.as_str(), ok_col, ok_fg, false) {
                    let action = *then;
                    let _ = title;
                    self.dialog = None;
                    self.apply_action(action);
                    return;
                }
            }
            DialogKind::Share { name, uri } => {
                let _ = name;
                let link = spotify_link(&uri);
                let box_rect = Rect::from_min_size(
                    pos2(inner.left(), body_top + 4.0),
                    vec2(inner.width(), 54.0),
                );
                painter.rect_filled(box_rect, ui::corner(8.0), ui::c(self.theme.elevated));
                ui::outline_rect(&painter, box_rect, 8.0, ui::c(self.theme.border));
                ui::icon_center(
                    &painter,
                    Rect::from_min_size(
                        pos2(box_rect.left() + 8.0, box_rect.top()),
                        vec2(28.0, 54.0),
                    ),
                    egui_phosphor::regular::LINK,
                    18.0,
                    ui::c(self.theme.text_2),
                );
                ui::text_wrap(
                    &painter,
                    pos2(box_rect.left() + 40.0, box_rect.center().y - 9.0),
                    box_rect.width() - 52.0,
                    2,
                    &link,
                    fonts::body(12.0),
                    ui::c(self.theme.text_2),
                );
                let copied = !dlg.input_report.is_empty();
                let actions_y = rect.bottom() - pad - BTN_H;
                let close =
                    Rect::from_min_size(pos2(inner.right() - 236.0, actions_y), vec2(68.0, BTN_H));
                if self.dialog_button(ui, &painter, close, "Close", false, false) {
                    self.dialog = None;
                    return;
                }
                let copy =
                    Rect::from_min_size(pos2(inner.right() - 160.0, actions_y), vec2(160.0, BTN_H));
                let label = if copied { "Copied link" } else { "Copy link" };
                if custom_button(
                    ui,
                    &painter,
                    copy,
                    label,
                    ui::c(self.theme.accent),
                    ui::c(self.theme.btn_text),
                    false,
                ) {
                    ui.output_mut(|o| o.commands.push(egui::OutputCommand::CopyText(link.clone())));
                    dlg.input_report = "copied".into();
                    self.push_toast("Link copied", link.clone(), None, None);
                }
            }
            DialogKind::BlendSettings => {
                keep = self.paint_blend_dialog(ui, &painter, inner, body_top, &mut dlg, snap, now);
            }
            DialogKind::Credits {
                track_uri,
                track_name,
            } => {
                keep = self.paint_credits_dialog(
                    ui,
                    &painter,
                    inner,
                    body_top,
                    &mut dlg,
                    snap,
                    now,
                    &track_uri,
                    &track_name,
                );
            }
            DialogKind::ReportLyrics { track_uri } => {
                keep = self.paint_report_dialog(
                    ui, &painter, inner, body_top, &mut dlg, snap, now, &track_uri,
                );
            }
            DialogKind::StatsNerds => {
                self.paint_stats_dialog(&painter, inner, body_top, snap);
                let close = Rect::from_min_size(
                    pos2(inner.right() - 72.0, rect.bottom() - pad - BTN_H),
                    vec2(72.0, BTN_H),
                );
                if self.dialog_button(ui, &painter, close, "Close", false, false) {
                    self.dialog = None;
                    return;
                }
            }
            DialogKind::AboutArtist { artist_id } => {
                let artist = self.backend.get_artist(&artist_id).ok().map(|d| d.artist);
                if let Some(a) = artist {
                    let cover = Rect::from_min_size(
                        pos2(inner.left(), inner.top() + 42.0),
                        vec2(inner.width(), 130.0),
                    );
                    painter.rect_filled(cover, ui::corner(10.0), ui::c(self.theme.elevated));
                    if let Some(tex) = self.covers.get(ui.ctx(), &a.cover) {
                        ui::rounded_image(&painter, cover, 10.0, tex.id(), Color32::WHITE, 5);
                    }
                    let mut my = cover.bottom() + 12.0;
                    let mut meta: Vec<String> = Vec::new();
                    if let Some(ml) = a.monthly_listeners {
                        meta.push(format!("Monthly listeners: {}", format_commas(ml)));
                    }
                    if let Some(f) = a.followers {
                        meta.push(format!("Followers: {}", format_commas(f)));
                    }
                    if let Some(genres) = &a.genres {
                        if !genres.is_empty() {
                            meta.push(format!("Genres: {}", genres.join(", ")));
                        }
                    }
                    if !meta.is_empty() {
                        for line in &meta {
                            ui::text_left(
                                &painter,
                                Rect::from_min_size(
                                    pos2(inner.left(), my),
                                    vec2(inner.width(), 16.8),
                                ),
                                line,
                                fonts::body(12.0),
                                ui::c(self.theme.text_3),
                            );
                            my += 19.8;
                        }
                        my -= 3.0;
                    }
                    my += 12.0;
                    let bio = a.bio.clone().filter(|b| !b.is_empty());
                    let bio_text = bio
                        .as_deref()
                        .unwrap_or("No biography available for this artist.");
                    let bio_h = ui::text_wrap(
                        &painter,
                        pos2(inner.left(), my),
                        inner.width(),
                        8,
                        bio_text,
                        fonts::body(13.0),
                        ui::c(self.theme.text_2),
                    );
                    my += bio_h + 14.0;
                    let label = "Open in Spotify";
                    let lw = ui::text_width(ui, label, fonts::body(13.0));
                    let btn = Rect::from_min_size(pos2(inner.left(), my), vec2(lw + 50.0, 36.0));
                    let resp = ui
                        .interact(btn, egui::Id::new("about-artist-open"), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    painter.rect_filled(
                        btn,
                        ui::corner(8.0),
                        if resp.hovered() {
                            ui::c(self.theme.border_strong)
                        } else {
                            ui::c(self.theme.border)
                        },
                    );
                    ui::icon_center(
                        &painter,
                        Rect::from_min_size(pos2(btn.left() + 14.0, btn.top()), vec2(14.0, 36.0)),
                        egui_phosphor::regular::ARROW_SQUARE_OUT,
                        14.0,
                        ui::c(self.theme.text),
                    );
                    ui::text_left(
                        &painter,
                        Rect::from_min_size(
                            pos2(btn.left() + 36.0, btn.top()),
                            vec2(lw + 2.0, 36.0),
                        ),
                        label,
                        fonts::body(13.0),
                        ui::c(self.theme.text),
                    );
                    if resp.clicked() {
                        self.apply_action(Action::OpenLink(format!(
                            "https://open.spotify.com/artist/{}",
                            a.id
                        )));
                    }
                }
            }
        }
        if keep {
            self.dialog = Some(dlg);
        }
    }

    fn dialog_chrome(
        &self,
        dlg: &DialogState,
        snap: &Snapshot,
    ) -> (f32, f32, &'static str, Option<String>) {
        match &dlg.kind {
            DialogKind::CreatePlaylist { tracks } => (
                440.0,
                354.0,
                "Create playlist",
                Some(if tracks.is_empty() {
                    "Give your new playlist a name.".into()
                } else {
                    format!(
                        "Add {} {} to a new playlist.",
                        tracks.len(),
                        if tracks.len() == 1 { "track" } else { "tracks" }
                    )
                }),
            ),
            DialogKind::EditPlaylist { .. } => (
                460.0,
                600.0,
                "Edit details",
                Some("Update name, description, cover, visibility, or delete the playlist.".into()),
            ),
            DialogKind::ImportTracks { .. } => (
                440.0,
                300.0,
                "Import tracks",
                Some("Paste a Spotify playlist, album, or track link or URI.".into()),
            ),
            DialogKind::AddToPlaylist { tracks } => (
                460.0,
                500.0,
                "Add to playlist",
                Some(format!(
                    "Add {} {} to your playlists.",
                    tracks.len(),
                    if tracks.len() == 1 { "track" } else { "tracks" }
                )),
            ),
            DialogKind::Confirm { title, .. } => {
                (400.0, 196.0, "Please confirm", Some(title.clone()))
            }
            DialogKind::Share { name, .. } => (420.0, 232.0, "Share", Some(name.clone())),
            DialogKind::BlendSettings => (
                470.0,
                520.0,
                "Blend",
                Some("Create a Blend with a friend or join one from an invite link.".into()),
            ),
            DialogKind::Credits { track_name, .. } => {
                (520.0, 600.0, "Credits", Some(track_name.clone()))
            }
            DialogKind::ReportLyrics { .. } => (
                440.0,
                430.0,
                "Report lyrics",
                Some(
                    snap.player
                        .track
                        .as_ref()
                        .map_or_default(|t| t.name.clone()),
                ),
            ),
            DialogKind::StatsNerds => (
                500.0,
                540.0,
                "Stats for nerds",
                Some("Read-only facts from Spotify and the player adapter.".into()),
            ),
            DialogKind::AboutArtist { artist_id } => {
                let _ = artist_id;
                (520.0, 470.0, "About artist", None)
            }
        }
    }

    fn complete_create_playlist(&mut self, name: &str, tracks: &[Track], pl: Playlist) {
        if !tracks.is_empty() {
            if let Err(e) = self.backend.playlist_add_tracks(&pl.id, tracks.to_vec()) {
                self.push_toast("Could not add tracks", e, None, None);
            }
        }
        self.invalidate_snapshot();
        self.push_toast("Playlist created", name, None, None);
        if tracks.is_empty() {
            self.navigate(Route::Playlist(pl.id));
        }
    }

    fn paint_create_playlist(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        top: f32,
        dlg: &mut DialogState,
        _snap: &Snapshot,
        _now: f64,
        tracks: &[Track],
    ) -> bool {
        if dlg.busy {
            let name = dlg.input_name.trim().to_string();
            let desc = dlg.input_desc.trim().to_string();
            match self.backend.playlist_create(
                &name,
                if desc.is_empty() {
                    None
                } else {
                    Some(desc.as_str())
                },
            ) {
                Ok(pl) => {
                    self.complete_create_playlist(&name, tracks, pl);
                    return false;
                }
                Err(e) if is_loading_error(&e) => {}
                Err(e) => {
                    dlg.error = e;
                    dlg.busy = false;
                }
            }
        }
        field_label(
            painter,
            pos2(inner.left(), top),
            "Name",
            self_theming(self.theme_mode),
        );
        let name_rect =
            Rect::from_min_size(pos2(inner.left(), top + 23.0), vec2(inner.width(), 44.0));
        let resp = text_field(
            ui,
            painter,
            name_rect,
            egui::Id::new("dlg-create-name"),
            &mut dlg.input_name,
            "My playlist",
            &self.theme,
            true,
        );
        if resp.changed() {
            dlg.error.clear();
        }
        if !dlg.error.is_empty() {
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(inner.left(), name_rect.bottom() + 5.0),
                    vec2(inner.width(), 16.0),
                ),
                &dlg.error,
                fonts::body(11.5),
                Color32::from_rgb(0xf8, 0x71, 0x71),
            );
        }
        let desc_label_y = name_rect.bottom() + 14.0;
        field_optional(
            painter,
            pos2(inner.left(), desc_label_y),
            "Description",
            "Optional",
            self_theming(self.theme_mode),
        );
        let desc_rect = Rect::from_min_size(
            pos2(inner.left(), desc_label_y + 23.0),
            vec2(inner.width(), 78.5),
        );
        text_area(
            ui,
            painter,
            desc_rect,
            egui::Id::new("dlg-create-desc"),
            &mut dlg.input_desc,
            "Add an optional description",
            &self.theme,
        );

        let actions_y = inner.bottom() - BTN_H + 20.0 - 20.0;
        let cancel = Rect::from_min_size(pos2(inner.right() - 164.0, actions_y), vec2(76.0, BTN_H));
        let create = Rect::from_min_size(pos2(inner.right() - 80.0, actions_y), vec2(80.0, BTN_H));
        let busy = dlg.busy;
        if self.dialog_button(ui, painter, cancel, "Cancel", false, busy) {
            return false;
        }
        let valid = !dlg.input_name.trim().is_empty() && !busy;
        if custom_button(
            ui,
            painter,
            create,
            if busy { "Creating…" } else { "Create" },
            ui::c(self.theme.accent),
            ui::c(self.theme.btn_text),
            !valid,
        ) {
            let name = dlg.input_name.trim().to_string();
            let desc = dlg.input_desc.trim().to_string();
            match self.backend.playlist_create(
                &name,
                if desc.is_empty() {
                    None
                } else {
                    Some(desc.as_str())
                },
            ) {
                Ok(pl) => {
                    self.complete_create_playlist(&name, tracks, pl);
                    return false;
                }
                Err(e) if is_loading_error(&e) => {
                    dlg.busy = true;
                    return true;
                }
                Err(e) => {
                    dlg.error = e;
                    dlg.busy = false;
                    return true;
                }
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_edit_playlist(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        top: f32,
        dlg: &mut DialogState,
        _snap: &Snapshot,
        _now: f64,
        id: &str,
    ) -> bool {
        let current = self.backend.playlist_get(id).ok();
        let owned = current
            .as_ref()
            .is_some_and(|d| d.playlist.is_owned && d.playlist.id != "liked");
        field_label(
            painter,
            pos2(inner.left(), top),
            "Name",
            self_theming(self.theme_mode),
        );
        let name_rect =
            Rect::from_min_size(pos2(inner.left(), top + 23.0), vec2(inner.width(), 44.0));
        let resp = text_field(
            ui,
            painter,
            name_rect,
            egui::Id::new("dlg-edit-name"),
            &mut dlg.input_name,
            "Playlist name",
            &self.theme,
            true,
        );
        if resp.changed() {
            dlg.error.clear();
        }
        let desc_label_y = name_rect.bottom() + 26.0;
        field_label(
            painter,
            pos2(inner.left(), desc_label_y),
            "Description",
            self_theming(self.theme_mode),
        );
        let desc_rect = Rect::from_min_size(
            pos2(inner.left(), desc_label_y + 23.0),
            vec2(inner.width(), 76.5),
        );
        text_area(
            ui,
            painter,
            desc_rect,
            egui::Id::new("dlg-edit-desc"),
            &mut dlg.input_desc,
            "Add an optional description",
            &self.theme,
        );
        let cover_y = desc_rect.bottom() + 14.0;
        field_label(
            painter,
            pos2(inner.left(), cover_y),
            "Cover image",
            self_theming(self.theme_mode),
        );
        let choose_rect = Rect::from_min_size(
            pos2(inner.right() - 132.0, cover_y - 4.0),
            vec2(132.0, 32.0),
        );
        if self.dialog_button(ui, painter, choose_rect, "Choose JPEG...", false, false) {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("JPEG image", &["jpg", "jpeg"])
                .pick_file()
            {
                match std::fs::read(&path) {
                    Ok(bytes) => {
                        dlg.cover_data = bytes;
                        dlg.cover_name = path.file_name().map_or_else(
                            || "cover.jpg".into(),
                            |n| n.to_string_lossy().to_string(),
                        );
                        dlg.error.clear();
                    }
                    Err(e) => {
                        dlg.error = format!("Could not read cover image: {e}");
                    }
                }
            }
        }
        ui::text_left(
            painter,
            Rect::from_min_size(
                pos2(inner.left(), cover_y + 20.0),
                vec2(inner.width() - 148.0, 16.0),
            ),
            "JPEG only, up to 256 KiB. Validated by the backend.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        if !dlg.cover_data.is_empty() {
            let label = format!("{} ({} bytes)", dlg.cover_name, dlg.cover_data.len());
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(inner.left(), cover_y + 38.0),
                    vec2(inner.width() - 120.0, 18.0),
                ),
                &label,
                fonts::body(12.0),
                ui::c(self.theme.text_2),
            );
            let upload_rect = Rect::from_min_size(
                pos2(inner.right() - 106.0, cover_y + 34.0),
                vec2(106.0, 28.0),
            );
            if self.dialog_button(ui, painter, upload_rect, "Upload cover", false, false) {
                match self.backend.playlist_set_cover(id, &dlg.cover_data) {
                    Ok(()) => {
                        dlg.cover_data.clear();
                        dlg.cover_name.clear();
                        dlg.error.clear();
                        self.invalidate_snapshot();
                        self.push_toast("Playlist cover updated", "", None, None);
                    }
                    Err(e) => {
                        dlg.error = e;
                    }
                }
            }
        }
        let vis_y = cover_y + 68.0;
        if owned {
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(inner.left(), vis_y + 4.0),
                    vec2(inner.width() - 70.0, 18.0),
                ),
                "Public playlist",
                fonts::medium(13.0),
                ui::c(self.theme.text),
            );
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(inner.left(), vis_y + 22.0),
                    vec2(inner.width() - 70.0, 16.0),
                ),
                "Anyone with the link can see this playlist.",
                fonts::body(11.5),
                ui::c(self.theme.text_3),
            );
            let tr =
                Rect::from_min_size(pos2(inner.right() - 38.0, vis_y + 10.0), vec2(38.0, 22.0));
            if toggle(ui, painter, tr, dlg.visibility_public, &self.theme) {
                dlg.visibility_public = !dlg.visibility_public;
            }
        }
        if !dlg.error.is_empty() {
            ui::text_wrap(
                painter,
                pos2(inner.left(), inner.bottom() - BTN_H - 44.0),
                inner.width(),
                2,
                &dlg.error,
                fonts::body(11.5),
                Color32::from_rgb(0xf8, 0x71, 0x71),
            );
        }
        let actions_y = inner.bottom() - BTN_H;
        if owned {
            let delete = Rect::from_min_size(pos2(inner.left(), actions_y), vec2(126.0, BTN_H));
            if self.dialog_button(ui, painter, delete, "Delete playlist", false, false) {
                let name = dlg.input_name.clone();
                self.open_dialog(
                    DialogKind::Confirm {
                        title: "Delete this playlist?".into(),
                        desc: format!(
                            "\"{name}\" will be removed from your library. Spotify does not let apps permanently delete an owned playlist.",
                        ),
                        confirm: "Delete".into(),
                        danger: true,
                        then: Action::DeletePlaylist(id.to_string()).then(),
                    },
                    self.now,
                );
                return false;
            }
        }
        let cancel = Rect::from_min_size(pos2(inner.right() - 164.0, actions_y), vec2(76.0, BTN_H));
        let save = Rect::from_min_size(pos2(inner.right() - 80.0, actions_y), vec2(80.0, BTN_H));
        if self.dialog_button(ui, painter, cancel, "Cancel", false, false) {
            return false;
        }
        let valid = !dlg.input_name.trim().is_empty();
        if custom_button(
            ui,
            painter,
            save,
            "Save",
            ui::c(self.theme.accent),
            ui::c(self.theme.btn_text),
            !valid,
        ) {
            let patch = PlaylistPatch {
                name: Some(dlg.input_name.trim().to_string()),
                description: Some(dlg.input_desc.trim().to_string()),
            };
            match self.backend.playlist_update_details(id, patch) {
                Ok(()) => {
                    if owned {
                        if let Err(e) = self
                            .backend
                            .playlist_set_visibility(id, dlg.visibility_public)
                        {
                            dlg.error = e;
                            return true;
                        }
                    }
                    self.invalidate_snapshot();
                    self.push_toast("Playlist updated", dlg.input_name.trim(), None, None);
                    return false;
                }
                Err(e) => {
                    dlg.error = e;
                    return true;
                }
            }
        }
        true
    }

    fn paint_import_tracks(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        top: f32,
        dlg: &mut DialogState,
        _now: f64,
        playlist_id: &str,
    ) -> bool {
        if dlg.busy {
            let reference = dlg.input_query.trim().to_string();
            if !reference.is_empty() {
                match self.backend.playlist_import(playlist_id, &reference) {
                    Ok(count) => {
                        self.invalidate_snapshot();
                        self.push_toast(
                            "Tracks imported",
                            format!(
                                "Imported {} {}.",
                                count,
                                if count == 1 { "track" } else { "tracks" }
                            ),
                            None,
                            None,
                        );
                        return false;
                    }
                    Err(e) if is_loading_error(&e) => {}
                    Err(e) => {
                        dlg.error = e;
                        dlg.busy = false;
                    }
                }
            }
        }
        field_label(
            painter,
            pos2(inner.left(), top),
            "Spotify link or URI",
            self_theming(self.theme_mode),
        );
        let input_rect =
            Rect::from_min_size(pos2(inner.left(), top + 23.0), vec2(inner.width(), 44.0));
        let resp = text_field(
            ui,
            painter,
            input_rect,
            egui::Id::new("dlg-import-ref"),
            &mut dlg.input_query,
            "https://open.spotify.com/playlist/...",
            &self.theme,
            true,
        );
        if resp.changed() {
            dlg.error.clear();
        }
        ui::text_wrap(
            painter,
            pos2(inner.left(), input_rect.bottom() + 10.0),
            inner.width(),
            2,
            "Playlist, album, and track links work. Tracks are added to the end of this playlist.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        if !dlg.error.is_empty() {
            ui::text_wrap(
                painter,
                pos2(inner.left(), input_rect.bottom() + 42.0),
                inner.width(),
                2,
                &dlg.error,
                fonts::body(11.5),
                Color32::from_rgb(0xf8, 0x71, 0x71),
            );
        }
        let actions_y = inner.bottom() - BTN_H;
        let cancel = Rect::from_min_size(pos2(inner.right() - 164.0, actions_y), vec2(76.0, BTN_H));
        let import = Rect::from_min_size(pos2(inner.right() - 80.0, actions_y), vec2(80.0, BTN_H));
        if self.dialog_button(ui, painter, cancel, "Cancel", false, dlg.busy) {
            return false;
        }
        let reference = dlg.input_query.trim().to_string();
        let valid = !reference.is_empty() && !dlg.busy;
        if custom_button(
            ui,
            painter,
            import,
            if dlg.busy { "Importing…" } else { "Import" },
            ui::c(self.theme.accent),
            ui::c(self.theme.btn_text),
            !valid,
        ) {
            match self.backend.playlist_import(playlist_id, &reference) {
                Ok(count) => {
                    self.invalidate_snapshot();
                    self.push_toast(
                        "Tracks imported",
                        format!(
                            "Imported {} {}.",
                            count,
                            if count == 1 { "track" } else { "tracks" }
                        ),
                        None,
                        None,
                    );
                    return false;
                }
                Err(e) if is_loading_error(&e) => {
                    dlg.busy = true;
                    return true;
                }
                Err(e) => {
                    dlg.error = e;
                    return true;
                }
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_add_to_playlist(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        top: f32,
        dlg: &mut DialogState,
        snap: &Snapshot,
        _now: f64,
        tracks: &[Track],
    ) -> bool {
        let new_btn = Rect::from_min_size(pos2(inner.left(), top), vec2(104.0, 32.0));
        let nresp = ui.interact(new_btn, egui::Id::new("dlg-add-new"), Sense::click());
        painter.rect_filled(
            new_btn,
            ui::corner(8.0),
            if nresp.hovered() {
                ui::c(self.theme.fill_hover)
            } else {
                ui::c(self.theme.fill)
            },
        );
        ui::icon_center(
            painter,
            Rect::from_min_size(pos2(new_btn.left() + 8.0, new_btn.top()), vec2(18.0, 32.0)),
            egui_phosphor::regular::PLUS,
            14.0,
            ui::c(self.theme.text),
        );
        ui::text_left(
            painter,
            Rect::from_min_size(pos2(new_btn.left() + 28.0, new_btn.top()), vec2(72.0, 32.0)),
            "New",
            fonts::body(13.0),
            ui::c(self.theme.text),
        );
        if nresp.clicked() {
            let kind = DialogKind::CreatePlaylist {
                tracks: tracks.to_vec(),
            };
            let _ = kind;
            let new_kind = DialogKind::CreatePlaylist {
                tracks: tracks.to_vec(),
            };
            self.dialog = Some(DialogState::new(new_kind, self.now));
            return false;
        }
        let search_rect = Rect::from_min_size(
            pos2(new_btn.right() + 8.0, top),
            vec2(inner.width() - 112.0, 32.0),
        );
        text_field(
            ui,
            painter,
            search_rect,
            egui::Id::new("dlg-add-query"),
            &mut dlg.input_query,
            "Search playlists",
            &self.theme,
            false,
        );

        let list_rect = Rect::from_min_max(
            pos2(inner.left(), top + 44.0),
            pos2(inner.right(), inner.bottom() - BTN_H - 12.0),
        );
        let query = dlg.input_query.trim().to_lowercase();
        let filtered: Vec<&Playlist> = snap
            .library
            .playlists
            .iter()
            .filter(|p| query.is_empty() || p.name.to_lowercase().contains(&query))
            .collect();
        if filtered.is_empty() {
            ui::text_center(
                painter,
                Rect::from_min_size(
                    pos2(list_rect.left(), list_rect.top() + 24.0),
                    vec2(list_rect.width(), 24.0),
                ),
                "No playlists found",
                fonts::body(13.0),
                ui::c(self.theme.text_3),
            );
        } else {
            let mut y = list_rect.top();
            for (i, pl) in filtered.iter().enumerate() {
                if y + 56.0 > list_rect.bottom() {
                    break;
                }
                let row =
                    Rect::from_min_size(pos2(list_rect.left(), y), vec2(list_rect.width(), 52.0));
                let selected = dlg.selected.contains(&pl.id);
                let resp = ui.interact(
                    row,
                    egui::Id::new(("dlg-add-row", i, &pl.id)),
                    Sense::click(),
                );
                if resp.hovered() {
                    painter.rect_filled(row, ui::corner(8.0), ui::c(self.theme.hover));
                }
                if selected {
                    painter.rect_filled(
                        row,
                        ui::corner(8.0),
                        ui::scale_alpha(ui::c(self.theme.accent), 0.08),
                    );
                    ui::outline_rect(painter, row, 8.0, ui::c(self.theme.accent));
                }
                let art =
                    Rect::from_min_size(pos2(row.left() + 6.0, row.top() + 6.0), vec2(40.0, 40.0));
                painter.rect_filled(art, ui::corner(8.0), ui::c(self.theme.elevated));
                if let Some(tex) = self.covers.get(ui.ctx(), &pl.cover) {
                    ui::paint_cover_tex(painter, art, 8.0, &tex);
                }
                ui::text_left(
                    painter,
                    Rect::from_min_size(
                        pos2(art.right() + 10.0, row.top() + 8.0),
                        vec2(row.width() - 90.0, 18.0),
                    ),
                    &pl.name,
                    fonts::body(13.0),
                    ui::c(self.theme.text),
                );
                ui::text_left(
                    painter,
                    Rect::from_min_size(
                        pos2(art.right() + 10.0, row.top() + 27.0),
                        vec2(row.width() - 90.0, 16.0),
                    ),
                    &format!("{} songs", pl.track_count),
                    fonts::body(12.0),
                    ui::c(self.theme.text_3),
                );
                let check = Rect::from_center_size(
                    pos2(row.right() - 22.0, row.center().y),
                    vec2(20.0, 20.0),
                );
                painter.rect_filled(
                    check,
                    ui::corner(6.0),
                    if selected {
                        ui::c(self.theme.accent)
                    } else {
                        Color32::TRANSPARENT
                    },
                );
                if selected {
                    ui::icon_center(
                        painter,
                        check,
                        egui_phosphor::regular::CHECK,
                        13.0,
                        ui::c(self.theme.btn_text),
                    );
                } else {
                    ui::stroke_rect(painter, check, 6.0, 1.0, ui::c(self.theme.border));
                }
                if resp.clicked() {
                    if selected {
                        dlg.selected.retain(|x| x != &pl.id);
                    } else {
                        dlg.selected.push(pl.id.clone());
                    }
                }
                y += 56.0;
            }
        }
        let actions_y = inner.bottom() - BTN_H;
        let cancel = Rect::from_min_size(pos2(inner.right() - 164.0, actions_y), vec2(76.0, BTN_H));
        let add = Rect::from_min_size(pos2(inner.right() - 80.0, actions_y), vec2(80.0, BTN_H));
        if self.dialog_button(ui, painter, cancel, "Cancel", false, false) {
            return false;
        }
        let can_add = !dlg.selected.is_empty();
        if custom_button(
            ui,
            painter,
            add,
            "Add",
            ui::c(self.theme.accent),
            ui::c(self.theme.btn_text),
            !can_add,
        ) {
            let mut count = 0usize;
            for id in &dlg.selected {
                match self.backend.playlist_add_tracks(id, tracks.to_vec()) {
                    Ok(()) => count += 1,
                    Err(e) => self.push_toast("Could not add to playlist", e, None, None),
                }
            }
            self.invalidate_snapshot();
            if count > 0 {
                self.push_toast(
                    "Added to playlist",
                    format!(
                        "{} {}",
                        tracks.len(),
                        if tracks.len() == 1 { "track" } else { "tracks" }
                    ),
                    None,
                    None,
                );
            }
            return false;
        }
        true
    }

    fn paint_blend_dialog(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        top: f32,
        dlg: &mut DialogState,
        _snap: &Snapshot,
        _now: f64,
    ) -> bool {
        // Retry a pending create/join/leave operation until the worker answers.
        if let Some(op) = dlg.blend_pending.clone() {
            let result: BackendResult<Option<BlendInfo>> = match op.as_str() {
                "create" => self.backend.blend_create().map(Some),
                "join" => {
                    let invite = dlg.input_query.trim().to_string();
                    self.backend.blend_join(&invite).map(Some)
                }
                "leave" => {
                    let uri = dlg
                        .blend_info
                        .as_ref()
                        .and_then(|i| i.playlist_uri.clone())
                        .unwrap_or_default();
                    self.backend.blend_leave(&uri).map(|()| None)
                }
                _ => Ok(None),
            };
            match result {
                Ok(info) => {
                    dlg.blend_pending = None;
                    dlg.busy = false;
                    dlg.error.clear();
                    if let Some(info) = info {
                        dlg.blend_message = Some(if info.joined {
                            "Blend joined".into()
                        } else {
                            "Blend created".into()
                        });
                        dlg.blend_info = Some(info);
                    } else {
                        dlg.blend_info = None;
                        dlg.blend_message = Some("You left the Blend.".into());
                    }
                }
                Err(err) if is_loading_error(&err) => {
                    dlg.busy = true;
                }
                Err(err) => {
                    dlg.blend_pending = None;
                    dlg.busy = false;
                    dlg.error = err.clone();
                    dlg.blend_message = Some(err);
                }
            }
        }
        let busy = dlg.busy;
        let mut action: Option<Action> = None;

        if let Some(info) = dlg.blend_info.clone() {
            // Created or joined Blend summary.
            let mut y = top;
            let title = info.title.clone().unwrap_or_else(|| "Blend".into());
            ui::text_left(
                painter,
                Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 24.0)),
                &title,
                fonts::semibold(17.0),
                ui::c(self.theme.text),
            );
            y += 28.0;
            if let Some(sub) = &info.subtitle {
                let h = ui::text_wrap(
                    painter,
                    pos2(inner.left(), y),
                    inner.width(),
                    2,
                    sub,
                    fonts::body(12.5),
                    ui::c(self.theme.text_2),
                );
                y += h + 10.0;
            }
            if let Some(page) = &info.page_type {
                let label = page.replace('_', " ").to_lowercase();
                ui::text_left(
                    painter,
                    Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 18.0)),
                    &format!("Status: {label}"),
                    fonts::body(12.0),
                    ui::c(self.theme.text_3),
                );
                y += 24.0;
            }
            if let Some(url) = &info.invite_url {
                let label = "Invite link";
                ui::text_left(
                    painter,
                    Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 16.0)),
                    label,
                    fonts::body(11.5),
                    ui::c(self.theme.text_3),
                );
                y += 20.0;
                let box_rect =
                    Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 44.0));
                painter.rect_filled(box_rect, ui::corner(8.0), ui::c(self.theme.elevated));
                ui::outline_rect(painter, box_rect, 8.0, ui::c(self.theme.border));
                ui::text_left(
                    painter,
                    Rect::from_min_size(
                        pos2(box_rect.left() + 10.0, box_rect.top()),
                        vec2(box_rect.width() - 96.0, 44.0),
                    ),
                    url,
                    fonts::body(11.5),
                    ui::c(self.theme.text_2),
                );
                let copy_btn = Rect::from_min_size(
                    pos2(box_rect.right() - 78.0, box_rect.top() + 7.0),
                    vec2(70.0, 30.0),
                );
                let cresp = ui
                    .interact(copy_btn, egui::Id::new("blend-copy-link"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                painter.rect_filled(copy_btn, ui::corner(7.0), ui::c(self.theme.fill));
                ui::text_center(
                    painter,
                    copy_btn,
                    "Copy",
                    fonts::body(12.0),
                    ui::c(self.theme.text),
                );
                if cresp.clicked() {
                    action = Some(Action::CopyLink(url.clone()));
                }
                y += 54.0;
            }
            if !info.members.is_empty() {
                let label = format!("Members · {}", info.members.len());
                ui::text_left(
                    painter,
                    Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 16.0)),
                    &label,
                    fonts::body(11.5),
                    ui::c(self.theme.text_3),
                );
                y += 22.0;
                for member in info.members.iter().take(4) {
                    let av = Rect::from_min_size(pos2(inner.left(), y), vec2(28.0, 28.0));
                    if let Some(url) = &member.avatar {
                        if let Some(tex) = self.covers.get(ui.ctx(), url) {
                            ui::paint_cover_tex(painter, av, 14.0, &tex);
                        } else {
                            painter.circle_filled(av.center(), 14.0, ui::c(self.theme.elevated));
                        }
                    } else {
                        painter.circle_filled(av.center(), 14.0, ui::c(self.theme.elevated));
                    }
                    ui::text_left(
                        painter,
                        Rect::from_min_size(
                            pos2(av.right() + 10.0, y),
                            vec2(inner.width() - 44.0, 28.0),
                        ),
                        &format!("{} (@{})", member.name, member.username),
                        fonts::body(12.5),
                        ui::c(self.theme.text_2),
                    );
                    y += 32.0;
                }
                y += 6.0;
            }
            if let Some(msg) = &dlg.blend_message {
                if !dlg.error.is_empty() {
                    ui::text_wrap(
                        painter,
                        pos2(inner.left(), y),
                        inner.width(),
                        2,
                        msg,
                        fonts::body(12.0),
                        egui::Color32::from_rgb(0xf8, 0x90, 0x90),
                    );
                    y += 30.0;
                }
            }
            let actions_y = inner.bottom() - BTN_H;
            let close =
                Rect::from_min_size(pos2(inner.right() - 190.0, actions_y), vec2(76.0, BTN_H));
            if self.dialog_button(ui, painter, close, "Close", false, busy) {
                return false;
            }
            if let Some(uri) = &info.playlist_uri {
                let open =
                    Rect::from_min_size(pos2(inner.right() - 106.0, actions_y), vec2(106.0, BTN_H));
                if self.dialog_button(ui, painter, open, "Open playlist", true, busy) {
                    if let Some(id) = uri.strip_prefix("spotify:playlist:") {
                        action = Some(Action::Navigate(Route::Playlist(id.to_string())));
                    } else {
                        action = Some(Action::OpenLink(spotify_link(uri)));
                    }
                }
                let leave = Rect::from_min_size(pos2(inner.left(), actions_y), vec2(96.0, BTN_H));
                if self.dialog_button(
                    ui,
                    painter,
                    leave,
                    if busy { "Leaving…" } else { "Leave Blend" },
                    false,
                    busy,
                ) {
                    dlg.blend_pending = Some("leave".into());
                    dlg.busy = true;
                    return true;
                }
            }
            if let Some(act) = action {
                if let Action::Navigate(_) = act {
                    self.dialog = None;
                    self.apply_action(act);
                    return false;
                }
                self.apply_action(act);
            }
            return true;
        }

        // Create or join view.
        let mut y = top;
        ui::text_wrap(
            painter,
            pos2(inner.left(), y),
            inner.width(),
            3,
            "Blend creates a shared Spotify playlist with a friend. This changes your Spotify account. It needs a signed-in web session (sp_dc cookie).",
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        y += 58.0;

        // Create Blend card.
        let create_card = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 96.0));
        painter.rect_filled(create_card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(painter, create_card, 12.0, ui::c(self.theme.border));
        ui::text_left(
            painter,
            Rect::from_min_size(
                pos2(create_card.left() + 14.0, create_card.top() + 12.0),
                vec2(create_card.width() - 28.0, 20.0),
            ),
            "Create a Blend",
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        ui::text_wrap(
            painter,
            pos2(create_card.left() + 14.0, create_card.top() + 36.0),
            create_card.width() - 160.0,
            2,
            "Start a new Blend and share the invite link with a friend.",
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        let create_btn = Rect::from_min_size(
            pos2(create_card.right() - 136.0, create_card.top() + 30.0),
            vec2(122.0, 36.0),
        );
        let create_label = if busy && dlg.blend_pending.as_deref() == Some("create") {
            "Creating…"
        } else {
            "Create Blend"
        };
        if self.dialog_button(ui, painter, create_btn, create_label, true, busy) {
            dlg.blend_pending = Some("create".into());
            dlg.busy = true;
            return true;
        }
        y = create_card.bottom() + 14.0;

        // Join Blend card.
        let join_card = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), 152.0));
        painter.rect_filled(join_card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(painter, join_card, 12.0, ui::c(self.theme.border));
        ui::text_left(
            painter,
            Rect::from_min_size(
                pos2(join_card.left() + 14.0, join_card.top() + 12.0),
                vec2(join_card.width() - 28.0, 20.0),
            ),
            "Join a Blend",
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        ui::text_left(
            painter,
            Rect::from_min_size(
                pos2(join_card.left() + 14.0, join_card.top() + 34.0),
                vec2(join_card.width() - 28.0, 16.0),
            ),
            "Paste an invite link or invite code.",
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        let input_rect = Rect::from_min_size(
            pos2(join_card.left() + 14.0, join_card.top() + 58.0),
            vec2(join_card.width() - 28.0, 42.0),
        );
        text_field(
            ui,
            painter,
            input_rect,
            egui::Id::new("blend-invite-input"),
            &mut dlg.input_query,
            "https://open.spotify.com/blend/... or invite code",
            &self.theme,
            false,
        );
        let join_btn = Rect::from_min_size(
            pos2(join_card.right() - 136.0, join_card.top() + 108.0),
            vec2(122.0, 34.0),
        );
        let join_label = if busy && dlg.blend_pending.as_deref() == Some("join") {
            "Joining…"
        } else {
            "Join Blend"
        };
        let can_join = !busy && !dlg.input_query.trim().is_empty();
        if self.dialog_button(ui, painter, join_btn, join_label, true, !can_join) {
            dlg.blend_pending = Some("join".into());
            dlg.busy = true;
            return true;
        }
        y = join_card.bottom() + 12.0;

        if dlg.blend_message.as_deref().is_some_and(|m| !m.is_empty()) || !dlg.error.is_empty() {
            let msg = if dlg.error.is_empty() {
                dlg.blend_message.clone().unwrap_or_default()
            } else {
                dlg.error.clone()
            };
            let col = if dlg.error.is_empty() {
                ui::c(self.theme.text_3)
            } else {
                egui::Color32::from_rgb(0xf8, 0x90, 0x90)
            };
            ui::text_wrap(
                painter,
                pos2(inner.left(), y),
                inner.width(),
                4,
                &msg,
                fonts::body(12.0),
                col,
            );
            y += 44.0;
        }
        let _ = y;
        let actions_y = inner.bottom() - BTN_H;
        let cancel = Rect::from_min_size(pos2(inner.right() - 72.0, actions_y), vec2(72.0, BTN_H));
        if self.dialog_button(ui, painter, cancel, "Close", false, busy) {
            return false;
        }
        true
    }

    fn paint_report_dialog(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        inner: Rect,
        top: f32,
        dlg: &mut DialogState,
        _snap: &Snapshot,
        _now: f64,
        track_uri: &str,
    ) -> bool {
        field_label(
            painter,
            pos2(inner.left(), top),
            "Issue",
            self_theming(self.theme_mode),
        );
        let issues = ["Timing or sync", "Wrong lyrics", "Missing lines", "Other"];
        let mut x = inner.left();
        let mut y = top + 22.0;
        for issue in issues {
            let tw = ui::text_width(ui, issue, fonts::body(12.5));
            let w = tw + 26.0;
            if x + w > inner.right() {
                x = inner.left();
                y += 40.0;
            }
            let rect = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
            let active = dlg.input_issue == issue;
            let resp = ui.interact(rect, egui::Id::new(("report-issue", issue)), Sense::click());
            painter.rect_filled(
                rect,
                ui::corner(16.0),
                if active {
                    ui::scale_alpha(ui::c(self.theme.accent), 0.14)
                } else if resp.hovered() {
                    ui::c(self.theme.fill_hover)
                } else {
                    ui::c(self.theme.fill)
                },
            );
            if active {
                ui::outline_rect(painter, rect, 16.0, ui::c(self.theme.accent));
            }
            ui::text_center(
                painter,
                rect,
                issue,
                fonts::body(12.5),
                ui::c(self.theme.text),
            );
            if resp.clicked() {
                dlg.input_issue = issue.to_string();
            }
            x += w + 6.0;
        }
        y += 48.0;
        field_label(
            painter,
            pos2(inner.left(), y),
            "Description",
            self_theming(self.theme_mode),
        );
        let desc_rect =
            Rect::from_min_size(pos2(inner.left(), y + 20.0), vec2(inner.width(), 90.0));
        text_area(
            ui,
            painter,
            desc_rect,
            egui::Id::new("report-desc"),
            &mut dlg.input_report,
            "Describe what is wrong with the lyrics",
            &self.theme,
        );
        if !dlg.error.is_empty() {
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(inner.left(), desc_rect.bottom() + 6.0),
                    vec2(inner.width(), 16.0),
                ),
                &dlg.error,
                fonts::body(11.5),
                Color32::from_rgb(0xf8, 0x71, 0x71),
            );
        }
        let actions_y = inner.bottom() - BTN_H;
        let cancel = Rect::from_min_size(pos2(inner.right() - 170.0, actions_y), vec2(76.0, BTN_H));
        let submit = Rect::from_min_size(pos2(inner.right() - 86.0, actions_y), vec2(86.0, BTN_H));
        if self.dialog_button(ui, painter, cancel, "Cancel", false, false) {
            return false;
        }
        let valid = !dlg.input_report.trim().is_empty();
        if custom_button(
            ui,
            painter,
            submit,
            "Submit",
            ui::c(self.theme.accent),
            ui::c(self.theme.btn_text),
            !valid,
        ) {
            let payload = spline_core::models::LyricsReport {
                track_uri: track_uri.to_string(),
                provider: self.lyrics_provider.clone(),
                issue: dlg.input_issue.clone(),
                description: dlg.input_report.trim().to_string(),
            };
            match self.backend.report_lyrics(payload) {
                Ok(()) => {
                    self.push_toast("Lyrics reported", "Thanks for the report.", None, None);
                    return false;
                }
                Err(e) => {
                    dlg.error = e;
                    return true;
                }
            }
        }
        true
    }

    fn paint_stats_dialog(&self, painter: &egui::Painter, inner: Rect, top: f32, snap: &Snapshot) {
        let p = &snap.player;
        let mut rows: Vec<(&str, String)> = Vec::new();
        rows.push((
            "Track",
            p.track
                .as_ref()
                .map_or_else(|| "None".into(), |t| t.name.clone()),
        ));
        rows.push((
            "Artist",
            p.track.as_ref().map_or_default(|t| {
                t.artists
                    .iter()
                    .map(|a| a.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            }),
        ));
        rows.push((
            "Album",
            p.track.as_ref().map_or_default(|t| t.album.name.clone()),
        ));
        rows.push((
            "Track URI",
            p.track.as_ref().map_or_default(|t| t.uri.clone()),
        ));
        rows.push(("Duration", format_time(p.duration_ms)));
        rows.push(("Progress", format_time(p.progress_ms)));
        rows.push((
            "Status",
            if p.loading {
                "Loading".into()
            } else if p.buffering {
                "Buffering".into()
            } else if p.paused {
                "Paused".into()
            } else {
                "Playing".into()
            },
        ));
        rows.push(("Volume", format!("{}%", (p.volume * 100.0).round() as i32)));
        rows.push(("Muted", if p.muted { "Yes".into() } else { "No".into() }));
        rows.push((
            "Shuffle",
            if p.shuffle { "On".into() } else { "Off".into() },
        ));
        rows.push(("Repeat", p.repeat.clone()));
        rows.push((
            "Context",
            p.context
                .as_ref()
                .map_or_else(|| "None".into(), |c| format!("{} ({})", c.name, c.kind)),
        ));
        rows.push((
            "Context URI",
            p.context.as_ref().map_or_default(|c| c.uri.clone()),
        ));
        rows.push((
            "Explicit",
            if p.track.as_ref().is_some_and(|t| t.explicit) {
                "Yes".into()
            } else {
                "No".into()
            },
        ));
        rows.push((
            "Local track",
            if p.track.as_ref().is_some_and(|t| t.is_local) {
                "Yes".into()
            } else {
                "No".into()
            },
        ));
        rows.push(("Queue next", format!("{} items", snap.queue.next.len())));
        let grid = Rect::from_min_size(
            pos2(inner.left(), top),
            vec2(inner.width(), inner.height() - 56.0),
        );
        painter.rect_filled(grid, ui::corner(10.0), ui::c(self.theme.panel));
        ui::outline_rect(painter, grid, 10.0, ui::c(self.theme.border));
        let mut y = grid.top() + 6.0;
        let row_h = (grid.height() - 12.0) / rows.len() as f32;
        for (i, (label, value)) in rows.iter().enumerate() {
            if i > 0 {
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(grid.left() + 10.0, y),
                        vec2(grid.width() - 20.0, 1.0),
                    ),
                    egui::CornerRadius::ZERO,
                    ui::c(self.theme.border),
                );
            }
            ui::text_left(
                painter,
                Rect::from_min_size(pos2(grid.left() + 12.0, y), vec2(104.0, row_h)),
                label,
                fonts::body(11.5),
                ui::c(self.theme.text_3),
            );
            ui::text_left(
                painter,
                Rect::from_min_size(
                    pos2(grid.left() + 122.0, y),
                    vec2(grid.width() - 136.0, row_h),
                ),
                value,
                fonts::body(12.0),
                ui::c(self.theme.text_2),
            );
            y += row_h;
        }
        ui::text_wrap(
            painter,
            pos2(inner.left(), grid.bottom() + 8.0),
            inner.width(),
            2,
            "Read-only facts from the backend. Bitrate, codec, EQ and DSP values are not exposed and are not invented.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
    }

    fn dialog_button(
        &self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        label: &str,
        primary: bool,
        disabled: bool,
    ) -> bool {
        if primary {
            custom_button(
                ui,
                painter,
                rect,
                label,
                ui::c(self.theme.accent),
                ui::c(self.theme.btn_text),
                disabled,
            )
        } else {
            let resp = ui.interact(rect, egui::Id::new(("dlg-btn", label)), Sense::click());
            let bg = if resp.hovered() && !disabled {
                ui::c(self.theme.border_strong)
            } else {
                ui::c(self.theme.border)
            };
            painter.rect_filled(
                rect,
                ui::corner(8.0),
                ui::scale_alpha(bg, if disabled { 0.5 } else { 1.0 }),
            );
            ui::text_center(
                painter,
                rect,
                label,
                fonts::body(13.5),
                ui::scale_alpha(ui::c(self.theme.text), if disabled { 0.5 } else { 1.0 }),
            );
            resp.clicked() && !disabled
        }
    }

    // ============================== Settings modal ==============================

    pub fn paint_settings(&mut self, ui: &mut egui::Ui, snap: &Snapshot, screen: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let e = ui::ease_out_calm(self.settings_t);
        let painter = ui.painter().clone();
        let backdrop = ui.interact(screen, egui::Id::new("settings-backdrop"), Sense::click());
        self.paint_blur_layer(&painter, screen, e);
        painter.rect_filled(
            screen,
            egui::CornerRadius::ZERO,
            ui::black((SETTINGS_BACKDROP as f32 * e) as u8),
        );
        if backdrop.clicked() && self.settings_t > 0.7 {
            self.settings_open = false;
            return;
        }
        let w = (screen.width() * 0.9).min(940.0).min(screen.width() - 32.0);
        let h = (screen.height() * 0.9)
            .min(720.0)
            .min(screen.height() - 32.0);
        let rect = Rect::from_center_size(screen.center() + vec2(0.0, 9.0 * (1.0 - e)), vec2(w, h));
        painter.rect_filled(
            rect.translate(vec2(0.0, 18.0)),
            ui::corner(20.0),
            ui::black(60),
        );
        painter.rect_filled(rect, ui::corner(20.0), ui::c(self.theme.bg));

        let sidebar = Rect::from_min_size(
            rect.min + vec2(12.0, 12.0),
            vec2(216.0, rect.height() - 24.0),
        );
        // Search.
        let search_rect = Rect::from_min_size(sidebar.min, vec2(sidebar.width(), 44.0));
        painter.rect_filled(search_rect, ui::corner(9.0), ui::c(self.theme.elevated));
        ui::icon_center(
            &painter,
            Rect::from_min_size(
                pos2(search_rect.left() + 6.0, search_rect.top()),
                vec2(24.0, 44.0),
            ),
            egui_phosphor::regular::MAGNIFYING_GLASS,
            15.0,
            ui::c(self.theme.text_3),
        );
        let s_input = Rect::from_min_max(
            pos2(search_rect.left() + 30.0, search_rect.top() + 4.0),
            pos2(search_rect.right() - 8.0, search_rect.bottom() - 4.0),
        );
        ui.put(
            s_input,
            ui::singleline_input(
                &mut self.settings_search,
                egui::Id::new("settings-search"),
                fonts::body(13.0),
                ui::c(self.theme.text),
            )
            .hint_text(
                egui::RichText::new("Search settings")
                    .color(ui::c(self.theme.text_3))
                    .font(fonts::body(13.0)),
            )
            .desired_width(s_input.width()),
        );
        // Filter tabs by search.
        let q = self.settings_search.trim().to_lowercase();
        let tabs: Vec<SettingsTab> = SettingsTab::ALL
            .iter()
            .copied()
            .filter(|t| {
                q.is_empty() || t.label().to_lowercase().contains(&q) || t.keywords().contains(&q)
            })
            .collect();
        if !tabs.is_empty() && !tabs.contains(&self.settings_tab) {
            self.settings_tab = tabs[0];
        }
        // Compute item rects for pill animation.
        let mut nav_items: Vec<(Rect, SettingsTab, &'static str)> = Vec::new();
        let mut y = search_rect.bottom() + 10.0;
        let mut last_group = "";
        if tabs.is_empty() {
            ui::text_center(
                &painter,
                Rect::from_min_size(pos2(sidebar.left(), y + 20.0), vec2(sidebar.width(), 40.0)),
                "No settings found",
                fonts::body(12.5),
                ui::c(self.theme.text_3),
            );
        } else {
            for group in ["General", "Support"] {
                let group_tabs: Vec<SettingsTab> = tabs
                    .iter()
                    .copied()
                    .filter(|t| match group {
                        "General" => matches!(
                            t,
                            SettingsTab::Account
                                | SettingsTab::Appearance
                                | SettingsTab::Playback
                                | SettingsTab::Desktop
                        ),
                        _ => matches!(
                            t,
                            SettingsTab::Shortcuts | SettingsTab::Diagnostics | SettingsTab::About
                        ),
                    })
                    .collect();
                if group_tabs.is_empty() {
                    continue;
                }
                if !last_group.is_empty() {
                    y += 8.0;
                }
                ui::text_left(
                    &painter,
                    Rect::from_min_size(
                        pos2(sidebar.left() + 10.0, y),
                        vec2(sidebar.width() - 20.0, 20.0),
                    ),
                    &group.to_uppercase(),
                    fonts::body(10.5),
                    ui::c(self.theme.text_3),
                );
                y += 31.0;
                for t in group_tabs {
                    nav_items.push((
                        Rect::from_min_size(pos2(sidebar.left(), y), vec2(sidebar.width(), 36.0)),
                        t,
                        group,
                    ));
                    y += 37.0;
                }
                last_group = group;
            }
        }
        // Animate pill toward active tab rect.
        if let Some((target_rect, _, _)) =
            nav_items.iter().find(|(_, t, _)| *t == self.settings_tab)
        {
            let target = [
                target_rect.left(),
                target_rect.top(),
                target_rect.width(),
                target_rect.height(),
            ];
            if !self.settings_pill_init || self.reduced() {
                self.settings_pill = target;
                self.settings_pill_init = true;
            } else {
                let dt = self.dt;
                for (slot, t) in self.settings_pill.iter_mut().zip(target) {
                    *slot = ui::approach(*slot, t, 20.0, dt);
                }
            }
        }
        if self.settings_pill_init {
            let pill = Rect::from_min_size(
                pos2(self.settings_pill[0], self.settings_pill[1]),
                vec2(self.settings_pill[2], self.settings_pill[3]),
            );
            painter.rect_filled(pill, ui::corner(8.0), ui::c(self.theme.fill));
        }
        for (r, tab, _group) in &nav_items {
            let active = *tab == self.settings_tab;
            let resp = ui
                .interact(
                    *r,
                    egui::Id::new(("settings-tab", tab.label())),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let col = if active || resp.hovered() {
                ui::c(self.theme.text)
            } else {
                ui::c(self.theme.text_2)
            };
            ui::icon_center(
                &painter,
                Rect::from_min_size(pos2(r.left() + 8.0, r.top()), vec2(22.0, 36.0)),
                tab.icon(),
                16.0,
                if active {
                    ui::c(self.theme.accent)
                } else {
                    col
                },
            );
            ui::text_left(
                &painter,
                Rect::from_min_size(pos2(r.left() + 36.0, r.top()), vec2(r.width() - 42.0, 36.0)),
                crate::i18n::t(&self.settings.language, tab.label()),
                fonts::medium(14.0),
                col,
            );
            if resp.clicked() {
                self.settings_tab = *tab;
                self.settings_search.clear();
                self.settings_scroll = 0.0;
            }
        }
        // Footer.
        let footer_top = sidebar.bottom() - 93.0;
        painter.rect_filled(
            Rect::from_min_size(pos2(sidebar.left(), footer_top), vec2(sidebar.width(), 1.0)),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );
        let user_rect = Rect::from_min_size(
            pos2(sidebar.left(), footer_top + 10.0),
            vec2(sidebar.width(), 50.0),
        );
        let u_resp = ui
            .interact(user_rect, egui::Id::new("settings-user"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if u_resp.hovered() {
            painter.rect_filled(user_rect, ui::corner(8.0), ui::c(self.theme.hover));
        }
        if let Ok(profile) = &snap.profile {
            let av = Rect::from_min_size(
                pos2(user_rect.left() + 4.0, user_rect.top() + 9.0),
                vec2(32.0, 32.0),
            );
            if let Some(tex) = self.covers.get(&ctx, &profile.avatar) {
                ui::paint_cover_tex(&painter, av, 16.0, &tex);
            } else {
                painter.circle_filled(av.center(), 16.0, ui::c(self.theme.panel));
            }
            ui::text_left(
                &painter,
                Rect::from_min_size(
                    pos2(av.right() + 10.0, user_rect.top() + 8.0),
                    vec2(user_rect.width() - 64.0, 18.0),
                ),
                &profile.name,
                fonts::medium(13.0),
                ui::c(self.theme.text),
            );
            let plan = self
                .backend
                .auth_status()
                .product
                .or_else(|| profile.product.clone())
                .map_or_else(
                    || "Spotify".into(),
                    |p| {
                        let mut chars = p.chars();
                        match chars.next() {
                            Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
                            None => "Spotify".into(),
                        }
                    },
                );
            ui::text_left(
                &painter,
                Rect::from_min_size(
                    pos2(av.right() + 10.0, user_rect.top() + 26.0),
                    vec2(user_rect.width() - 72.0, 16.0),
                ),
                &plan,
                fonts::body(11.5),
                ui::c(self.theme.text_3),
            );
            ui::icon_center(
                &painter,
                Rect::from_min_size(
                    pos2(user_rect.right() - 24.0, user_rect.top() + 9.0),
                    vec2(16.0, 28.0),
                ),
                egui_phosphor::regular::CARET_RIGHT,
                13.0,
                ui::c(self.theme.text_3),
            );
        }
        if u_resp.clicked() {
            self.settings_open = false;
            self.open_profile(now);
        }
        let reset_rect = Rect::from_min_size(
            pos2(sidebar.left(), sidebar.bottom() - 38.0),
            vec2(sidebar.width(), 30.0),
        );
        let r_resp = ui.interact(
            reset_rect,
            egui::Id::new("settings-reset-all"),
            Sense::click(),
        );
        if r_resp.hovered() {
            painter.rect_filled(reset_rect, ui::corner(6.0), ui::c(self.theme.hover));
        }
        ui::text_left(
            &painter,
            reset_rect.shrink2(vec2(10.0, 0.0)),
            crate::i18n::t(&self.settings.language, "Reset preferences"),
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        if r_resp.clicked() {
            self.settings = Settings::default();
            self.settings.theme_mode = self.theme_mode;
            self.push_toast("Settings reset", "Defaults restored.", None, None);
        }

        // Content card.
        let content = Rect::from_min_max(
            pos2(sidebar.right() + 12.0, rect.top() + 8.0),
            pos2(rect.right() - 8.0, rect.bottom() - 8.0),
        );
        painter.rect_filled(
            content,
            corner_radii(14, 14, 14, 8),
            ui::c(self.theme.elevated),
        );
        let header = Rect::from_min_size(content.min, vec2(content.width(), 64.0));
        ui::text_left(
            &painter,
            Rect::from_min_size(
                pos2(header.left() + 20.0, header.top() + 18.0),
                vec2(header.width() - 80.0, 26.0),
            ),
            crate::i18n::t(&self.settings.language, "Settings"),
            fonts::semibold(18.0),
            ui::c(self.theme.text),
        );
        let close_rect = Rect::from_min_size(
            pos2(header.right() - 48.0, header.top() + 18.0),
            vec2(28.0, 28.0),
        );
        let c_resp = ui
            .interact(close_rect, egui::Id::new("settings-close"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if c_resp.hovered() {
            painter.rect_filled(close_rect, ui::corner(8.0), ui::c(self.theme.hover));
        }
        ui::icon_center(
            &painter,
            close_rect,
            egui_phosphor::regular::X,
            18.0,
            ui::c(self.theme.text_2),
        );
        if c_resp.clicked() {
            self.settings_open = false;
            return;
        }
        let tab_area = Rect::from_min_max(
            pos2(content.left() + 20.0, header.bottom()),
            pos2(content.right() - 20.0, content.bottom() - 16.0),
        );
        let max_scroll = match self.settings_tab {
            SettingsTab::Playback => 950.0_f32,
            SettingsTab::Account => 340.0_f32,
            SettingsTab::Shortcuts => 360.0_f32,
            SettingsTab::Diagnostics => 420.0_f32,
            _ => 0.0,
        };
        if ui.rect_contains_pointer(tab_area) {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.settings_scroll = (self.settings_scroll - wheel).clamp(0.0, max_scroll);
            }
        }
        self.settings_scroll = self.settings_scroll.clamp(0.0, max_scroll);
        let tp = painter.with_clip_rect(tab_area);
        let scroll_area = Rect::from_min_size(
            pos2(tab_area.left(), tab_area.top() - self.settings_scroll),
            tab_area.size(),
        );
        self.paint_settings_tab(ui, &tp, scroll_area, snap, now);
    }

    fn paint_settings_tab(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        area: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        if self.settings_tab == SettingsTab::About {
            self.paint_settings_about(ui, p, area, snap, now);
            return;
        }
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(area.left(), area.top() + 1.0),
                vec2(area.width() - 120.0, 20.0),
            ),
            crate::i18n::t(&self.settings.language, self.settings_tab.label()),
            fonts::semibold(16.0),
            ui::c(self.theme.text),
        );
        let lead = match self.settings_tab {
            SettingsTab::Account => "Spotify identity, optional web session, and followed users. Account changes happen on Spotify.",
            SettingsTab::Appearance => "Theme, accent, and layout options apply immediately.",
            SettingsTab::Playback => "Audio settings save to the backend and apply to the integrated player.",
            SettingsTab::Shortcuts => "These shortcuts work while the Spotify window is focused. Changes save instantly.",
            SettingsTab::Desktop => "Desktop integrations work when the system supports them.",
            SettingsTab::Diagnostics => "Logs, paths, and playback status for bug reports.",
            SettingsTab::About => "",
        };
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(area.left(), area.top() + 24.0),
                vec2(area.width(), 18.0),
            ),
            lead,
            fonts::body(12.5),
            ui::c(self.theme.text_3),
        );
        if self.settings_tab == SettingsTab::Shortcuts {
            let reset_all = Rect::from_min_size(
                pos2(area.right() - 94.0, area.top() - 2.0),
                vec2(94.0, 34.0),
            );
            let rr = ui
                .interact(
                    reset_all,
                    egui::Id::new("shortcuts-reset-all"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                reset_all,
                ui::corner(8.0),
                if rr.hovered() {
                    ui::c(self.theme.fill_hover)
                } else {
                    ui::c(self.theme.fill)
                },
            );
            ui::text_center(
                p,
                reset_all,
                "Reset all",
                fonts::body(12.5),
                ui::c(self.theme.text),
            );
            if rr.clicked() {
                self.settings.shortcuts = Settings::default().shortcuts;
                self.recording_shortcut = None;
                self.push_toast("Shortcuts reset", "Defaults restored.", None, None);
            }
        }
        let inner = Rect::from_min_max(pos2(area.left(), area.top() + 57.1), area.max);
        match self.settings_tab {
            SettingsTab::Account => self.paint_settings_account(ui, p, inner, snap),
            SettingsTab::Appearance => self.paint_settings_appearance(ui, p, inner),
            SettingsTab::Playback => self.paint_settings_playback(ui, p, inner),
            SettingsTab::Shortcuts => self.paint_settings_shortcuts(ui, p, inner),
            SettingsTab::Desktop => self.paint_settings_desktop(ui, p, inner),
            SettingsTab::Diagnostics => self.paint_settings_diagnostics(ui, p, inner, snap),
            SettingsTab::About => {}
        }
    }

    fn paint_settings_account(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        area: Rect,
        snap: &Snapshot,
    ) {
        let y = area.top();
        let profile = snap.profile.clone();
        let account = self.account_info_cache.clone();
        let account_ok = account.as_ref().and_then(|r| r.as_ref().ok());
        // Card behind 4 fixed rows (Profile, Account type, Followers, Account settings).
        let card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 62.0 * 4.0));
        p.rect_filled(card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, card, 12.0, ui::c(self.theme.border));
        let mut y = y;
        // Row 1: Profile with 32px avatar + name.
        let (row, ny) = settings_row(p, area, y, &self.theme, "Profile", "Signed in with Spotify");
        match &profile {
            Ok(u) => {
                let name_w = ui::text_width(ui, &u.name, fonts::body(12.5));
                let chip_right = row.right() - 15.0;
                let av = Rect::from_min_size(
                    pos2(chip_right - name_w - 8.0 - 32.0, row.center().y - 16.0),
                    vec2(32.0, 32.0),
                );
                if let Some(tex) = self.covers.get(ui.ctx(), &u.avatar) {
                    ui::paint_cover_tex(p, av, 16.0, &tex);
                } else {
                    p.circle_filled(av.center(), 16.0, ui::c(self.theme.panel));
                }
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(av.right() + 8.0, row.top()),
                        vec2(name_w + 2.0, row.height()),
                    ),
                    &u.name,
                    fonts::body(12.5),
                    ui::c(self.theme.text),
                );
            }
            Err(_) => {
                let retry = Rect::from_min_size(
                    pos2(row.right() - 84.0, row.center().y - 14.0),
                    vec2(70.0, 28.0),
                );
                let rr = ui.interact(retry, egui::Id::new("account-retry"), Sense::click());
                ui::text_right(
                    p,
                    Rect::from_min_size(
                        pos2(row.right() - 160.0, row.top()),
                        vec2(146.0, row.height()),
                    ),
                    "Unavailable · Try again",
                    fonts::body(12.0),
                    ui::c(self.theme.text_3),
                );
                if rr.clicked() {
                    self.apply_action(Action::Retry);
                }
            }
        }
        y = ny;
        // Row 2: Account type / plan.
        let account_type = account_ok
            .and_then(|a| a.plan_name.clone())
            .or_else(|| {
                profile
                    .as_ref()
                    .ok()
                    .and_then(|u| u.product.clone())
                    .map(|p| capitalize_label(&p))
            })
            .unwrap_or_else(|| "Spotify".into());
        let plan_desc = account_ok
            .and_then(|a| a.plan_description.clone())
            .unwrap_or_else(|| "Plan managed by Spotify".into());
        let (row, ny) = settings_row(p, area, y, &self.theme, "Account type", &plan_desc);
        let type_text = account_type;
        ui::text_right(
            p,
            Rect::from_min_size(
                pos2(row.right() - 260.0, row.top()),
                vec2(246.0, row.height()),
            ),
            &type_text,
            fonts::body(12.5),
            ui::c(self.theme.text_2),
        );
        y = ny;
        // Row 3: Followers.
        let followers_n = account_ok
            .and_then(|a| a.followers)
            .or_else(|| profile.as_ref().ok().and_then(|u| u.followers));
        let followers = followers_n.map_or_else(|| "Not shared".into(), format_commas);
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Followers",
            "Public followers on Spotify",
        );
        ui::text_right(
            p,
            Rect::from_min_size(
                pos2(row.right() - 230.0, row.top()),
                vec2(216.0, row.height()),
            ),
            &followers,
            fonts::body(12.5),
            ui::c(self.theme.text_2),
        );
        y = ny;
        // Row 4: Account settings button with external icon.
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Account settings",
            "Email, password, devices, and plan are managed on Spotify.",
        );
        let label = "Open Spotify account";
        let lw = ui::text_width(ui, label, fonts::body(13.0));
        let btn_w = lw + 50.0;
        let btn_rect = Rect::from_min_size(
            pos2(row.right() - btn_w - 15.0, row.center().y - 18.0),
            vec2(btn_w, 36.0),
        );
        let resp = ui
            .interact(
                btn_rect,
                egui::Id::new("account-open-spotify"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            btn_rect,
            ui::corner(8.0),
            if resp.hovered() {
                ui::c(self.theme.border_strong)
            } else {
                ui::c(self.theme.border)
            },
        );
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(btn_rect.left() + 14.0, btn_rect.top()),
                vec2(14.0, 36.0),
            ),
            egui_phosphor::regular::ARROW_SQUARE_OUT,
            14.0,
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(btn_rect.left() + 36.0, btn_rect.top()),
                vec2(lw + 2.0, 36.0),
            ),
            label,
            fonts::body(13.0),
            ui::c(self.theme.text),
        );
        if resp.clicked() {
            self.apply_action(Action::OpenLink(
                "https://www.spotify.com/account/overview/".into(),
            ));
        }
        y = ny;
        // Sign out stays below the card as the single reachable sign-out control.
        let signout = Rect::from_min_size(pos2(area.left(), y + 14.0), vec2(132.0, 36.0));
        let sresp = ui
            .interact(signout, egui::Id::new("settings-signout"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            signout,
            ui::corner(8.0),
            if sresp.hovered() {
                ui::c(self.theme.hover)
            } else {
                ui::c(self.theme.fill)
            },
        );
        ui::outline_rect(p, signout, 8.0, ui::c(self.theme.border_strong));
        ui::icon_center(
            p,
            Rect::from_min_size(signout.min, vec2(30.0, 36.0)),
            egui_phosphor::regular::SIGN_OUT,
            15.0,
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(signout.left() + 32.0, signout.top()), vec2(90.0, 36.0)),
            "Sign out",
            fonts::body(12.5),
            ui::c(self.theme.text),
        );
        if sresp.clicked() {
            self.do_logout();
        }
        y += 62.0;

        // ----- Advanced account: optional sp_dc web cookie -----
        let adv_h = 336.0;
        let adv = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), adv_h));
        p.rect_filled(adv, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, adv, 12.0, ui::c(self.theme.border));
        ui::icon_center(
            p,
            Rect::from_min_size(pos2(adv.left() + 14.0, adv.top() + 12.0), vec2(18.0, 18.0)),
            egui_phosphor::regular::LOCK,
            15.0,
            ui::c(self.theme.accent_text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(adv.left() + 38.0, adv.top() + 12.0), vec2(220.0, 20.0)),
            "Advanced account",
            fonts::semibold(14.5),
            ui::c(self.theme.text),
        );
        // Status pill for the optional sp_dc cookie.
        let status = self.backend.web_token_status();
        let (status_label, status_tone) = match &status {
            spline_core::models::WebTokenStatus::Missing => ("Not set".to_string(), 0u8),
            spline_core::models::WebTokenStatus::Anonymous => ("Not set".to_string(), 0u8),
            spline_core::models::WebTokenStatus::User { name } => {
                let label = match name {
                    Some(n) => format!("Set · {n}"),
                    None => "Set".into(),
                };
                (label, 2u8)
            }
        };
        let pill_w = ui::text_width(ui, &status_label, fonts::semibold(11.0)) + 22.0;
        let pill = Rect::from_min_size(
            pos2(adv.right() - pill_w - 14.0, adv.top() + 11.0),
            vec2(pill_w, 22.0),
        );
        let (pill_bg, pill_fg) = match status_tone {
            2 => (
                ui::scale_alpha(egui::Color32::from_rgb(0x1e, 0xd7, 0x60), 0.18),
                egui::Color32::from_rgb(0x6e, 0xe7, 0x9a),
            ),
            1 => (
                ui::scale_alpha(ui::c(self.theme.accent), 0.16),
                ui::c(self.theme.accent_text),
            ),
            _ => (ui::c(self.theme.fill), ui::c(self.theme.text_3)),
        };
        p.rect_filled(pill, ui::corner(11.0), pill_bg);
        ui::text_center(p, pill, &status_label, fonts::semibold(11.0), pill_fg);
        // Notice row: explains the optional web cookie and the exact steps.
        let hint = Rect::from_min_size(
            pos2(adv.left() + 14.0, adv.top() + 40.0),
            vec2(adv.width() - 28.0, 96.0),
        );
        p.rect_filled(hint, ui::corner(10.0), ui::c(self.theme.fill));
        ui::outline_rect(p, hint, 10.0, ui::c(self.theme.border));
        ui::icon_center(
            p,
            Rect::from_min_size(pos2(hint.left() + 10.0, hint.top() + 9.0), vec2(18.0, 18.0)),
            egui_phosphor::regular::INFO,
            15.0,
            ui::c(self.theme.accent_text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(hint.left() + 34.0, hint.top() + 8.0),
                vec2(hint.width() - 44.0, 18.0),
            ),
            WEB_COOKIE_HINT_HEADING,
            fonts::semibold(12.5),
            ui::c(self.theme.text),
        );
        ui::text_wrap(
            p,
            pos2(hint.left() + 34.0, hint.top() + 28.0),
            hint.width() - 44.0,
            4,
            WEB_COOKIE_HINT_BODY,
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        // Secure masked input.
        let input_rect = Rect::from_min_size(
            pos2(adv.left() + 14.0, adv.top() + 148.0),
            vec2(adv.width() - 152.0, 40.0),
        );
        let input_id = egui::Id::new("account-web-cookie");
        let focused = ui.memory(|m| m.has_focus(input_id));
        p.rect_filled(input_rect, ui::corner(10.0), ui::c(self.theme.fill));
        if focused {
            ui::stroke_rect(p, input_rect, 10.0, 1.0, ui::c(self.theme.border_strong));
        }
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(input_rect.left() + 8.0, input_rect.top()),
                vec2(20.0, 40.0),
            ),
            egui_phosphor::regular::LOCK_SIMPLE,
            14.0,
            ui::c(self.theme.text_3),
        );
        let text_rect = Rect::from_min_max(
            pos2(input_rect.left() + 32.0, input_rect.top() + 2.0),
            pos2(input_rect.right() - 8.0, input_rect.bottom() - 2.0),
        );
        ui.put(
            text_rect,
            ui::singleline_input(
                &mut self.web_cookie_input,
                input_id,
                fonts::body(13.0),
                ui::c(self.theme.text),
            )
            .password(true)
            .hint_text(
                egui::RichText::new("Paste sp_dc cookie value (masked)")
                    .color(ui::c(self.theme.text_3))
                    .font(fonts::body(13.0)),
            )
            .desired_width(text_rect.width()),
        );
        let save_label = if self.cookie_pending == Some(true) {
            "Saving…"
        } else {
            "Save"
        };
        let save_btn = Rect::from_min_size(
            pos2(input_rect.right() + 8.0, input_rect.top() + 2.0),
            vec2(62.0, 36.0),
        );
        let save_disabled =
            self.cookie_pending.is_some() || self.web_cookie_input.trim().is_empty();
        if self.dialog_button(ui, p, save_btn, save_label, true, save_disabled) {
            self.apply_action(Action::SaveWebCookie);
        }
        let clear_btn = Rect::from_min_size(
            pos2(save_btn.right() + 6.0, save_btn.top()),
            vec2(58.0, 36.0),
        );
        let clear_label = if self.cookie_pending == Some(false) {
            "…"
        } else {
            "Clear"
        };
        if self.dialog_button(
            ui,
            p,
            clear_btn,
            clear_label,
            false,
            self.cookie_pending.is_some(),
        ) {
            self.apply_action(Action::ClearWebCookie);
        }
        // Session note and private session documentation row.
        let note = match status_tone {
            2 => "Optional sp_dc saved: web session active.",
            _ => "Optional. Internal API uses the playback session automatically.",
        };
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(adv.left() + 14.0, adv.top() + 198.0),
                vec2(adv.width() - 28.0, 18.0),
            ),
            note,
            fonts::body(11.5),
            ui::c(self.theme.text_2),
        );
        p.rect_filled(
            Rect::from_min_size(
                pos2(adv.left() + 14.0, adv.top() + 226.0),
                vec2(adv.width() - 28.0, 1.0),
            ),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(adv.left() + 14.0, adv.top() + 236.0),
                vec2(adv.width() - 28.0, 18.0),
            ),
            "Private session",
            fonts::medium(13.0),
            ui::c(self.theme.text),
        );
        ui::text_wrap(
            p,
            pos2(adv.left() + 14.0, adv.top() + 256.0),
            adv.width() - 28.0,
            4,
            "Not available: Spotify exposes no supported API for private session. Spline does not show a fake toggle.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        y = adv.bottom() + 14.0;

        // ----- Followed users -----
        let followed = self.followed_users_cache.clone();
        let list = followed
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .cloned()
            .unwrap_or_default();
        let list_h = if list.is_empty() {
            70.0
        } else {
            48.0 + list.len().min(6) as f32 * 38.0
        };
        let follow_card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), list_h));
        p.rect_filled(follow_card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, follow_card, 12.0, ui::c(self.theme.border));
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(follow_card.left() + 14.0, follow_card.top() + 12.0),
                vec2(follow_card.width() - 28.0, 20.0),
            ),
            "Following",
            fonts::semibold(14.5),
            ui::c(self.theme.text),
        );
        if list.is_empty() {
            let msg = match &followed {
                Some(Err(_)) => {
                    "Followed users need a signed-in web session. Add your sp_dc cookie above."
                }
                _ => "You are not following any users yet. Search the Users filter to find people.",
            };
            ui::text_wrap(
                p,
                pos2(follow_card.left() + 14.0, follow_card.top() + 38.0),
                follow_card.width() - 28.0,
                2,
                msg,
                fonts::body(11.5),
                ui::c(self.theme.text_3),
            );
        } else {
            let mut fy = follow_card.top() + 40.0;
            for user in list.iter().take(6) {
                let row = Rect::from_min_size(
                    pos2(follow_card.left() + 8.0, fy),
                    vec2(follow_card.width() - 16.0, 34.0),
                );
                let resp = ui
                    .interact(row, egui::Id::new(("following", &user.id)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                if resp.hovered() {
                    p.rect_filled(row, ui::corner(7.0), ui::c(self.theme.hover));
                }
                let av =
                    Rect::from_min_size(pos2(row.left() + 6.0, row.top() + 3.0), vec2(28.0, 28.0));
                if let Some(tex) = self.covers.get(ui.ctx(), &user.avatar) {
                    ui::paint_cover_tex(p, av, 14.0, &tex);
                } else {
                    p.circle_filled(av.center(), 14.0, ui::c(self.theme.panel));
                }
                let handle = user.uri.strip_prefix("spotify:user:").unwrap_or(&user.id);
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(av.right() + 10.0, row.top()),
                        vec2(row.width() - 60.0, 34.0),
                    ),
                    &format!("{} (@{})", user.name, handle),
                    fonts::body(12.5),
                    ui::c(self.theme.text),
                );
                ui::icon_center(
                    p,
                    Rect::from_min_size(pos2(row.right() - 24.0, row.top()), vec2(20.0, 34.0)),
                    egui_phosphor::regular::CARET_RIGHT,
                    13.0,
                    ui::c(self.theme.text_3),
                );
                if resp.clicked() {
                    self.settings_open = false;
                    let target = handle.to_string();
                    self.navigate(Route::User(target));
                }
                fy += 38.0;
            }
        }
    }

    fn paint_settings_appearance(&mut self, ui: &mut egui::Ui, p: &egui::Painter, area: Rect) {
        let mut y = area.top();
        // Card behind all appearance rows.
        let card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 581.0));
        p.rect_filled(card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, card, 12.0, ui::c(self.theme.border));
        // Language selector.
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Language",
            "Language used for Spline labels.",
        );
        let lang_rect = Rect::from_min_size(
            pos2(row.right() - 194.0, row.center().y - 18.0),
            vec2(180.0, 36.0),
        );
        let lang_label = language_label(&self.settings.language);
        let lresp = ui
            .interact(
                lang_rect,
                egui::Id::new("settings-language"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            lang_rect,
            ui::corner(8.0),
            if lresp.hovered() {
                ui::c(self.theme.fill_hover)
            } else {
                ui::c(self.theme.fill)
            },
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(lang_rect.left() + 10.0, lang_rect.top()),
                vec2(lang_rect.width() - 32.0, 36.0),
            ),
            &lang_label,
            fonts::body(12.5),
            ui::c(self.theme.text),
        );
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(lang_rect.right() - 22.0, lang_rect.top()),
                vec2(18.0, 36.0),
            ),
            egui_phosphor::regular::CARET_DOWN,
            12.0,
            ui::c(self.theme.text_3),
        );
        if lresp.clicked() {
            let items: Vec<MenuItem> = LANGUAGES
                .iter()
                .map(|(code, label)| {
                    MenuItem::new(
                        code,
                        label,
                        if self.settings.language == *code {
                            egui_phosphor::regular::CHECK
                        } else {
                            egui_phosphor::regular::GLOBE
                        },
                        Action::SetLanguage((*code).to_string()),
                    )
                })
                .collect();
            self.open_context_menu(
                pos2(lang_rect.left(), lang_rect.bottom() + 4.0),
                items,
                self.now,
            );
        }
        y = ny;
        // Theme segmented.
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Theme",
            "Choose dark, light, or follow the system.",
        );
        let seg = Rect::from_min_size(
            pos2(row.right() - 250.0, row.center().y - 17.0),
            vec2(236.0, 34.0),
        );
        let options: [(&str, Option<&str>); 3] = [
            ("System", Some(egui_phosphor::regular::MONITOR)),
            ("Dark", Some(egui_phosphor::regular::MOON)),
            ("Light", Some(egui_phosphor::regular::SUN)),
        ];
        let cur = if self.settings.theme_follow_system {
            0
        } else if self.theme_mode == ThemeMode::Dark {
            1
        } else {
            2
        };
        if let Some(idx) = segmented_options(ui, p, seg, &options, cur, &self.theme) {
            if idx == 0 {
                self.settings.theme_follow_system = true;
                if let Some(sys) = ui.ctx().system_theme() {
                    let mode = if sys == egui::Theme::Dark {
                        ThemeMode::Dark
                    } else {
                        ThemeMode::Light
                    };
                    self.set_theme(mode);
                }
            } else {
                self.settings.theme_follow_system = false;
                self.set_theme(if idx == 1 {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                });
            }
        }
        y = ny;
        // Accent color block: chips plus inline hue row (no divider inside).
        let block_top = y;
        let block = Rect::from_min_size(pos2(area.left(), block_top), vec2(area.width(), 146.0));
        let bx = area.left() + 16.0;
        let bw = area.width() - 32.0;
        ui::text_left(
            p,
            Rect::from_min_size(pos2(bx, block_top + 14.0), vec2(bw, 17.5)),
            "Accent color",
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(pos2(bx, block_top + 33.5), vec2(bw, 17.5)),
            "Used for highlights, active states, and the hero.",
            fonts::body(12.5),
            ui::c(self.theme.text_3),
        );
        let chip_y = block_top + 63.0;
        let mut chip_x = bx;
        for accent in AccentId::ALL.iter() {
            let active = self.settings.accent == *accent;
            let tw = ui::text_width(ui, accent.label(), fonts::body(12.5));
            let w = tw + if active { 68.0 } else { 46.0 };
            let chip = Rect::from_min_size(pos2(chip_x, chip_y), vec2(w, 34.0));
            let resp = ui
                .interact(
                    chip,
                    egui::Id::new(("accent-chip", accent.label())),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(chip, ui::corner(17.0), ui::c(self.theme.elevated));
            ui::outline_rect(
                p,
                chip,
                17.0,
                if active {
                    ui::c(self.theme.accent)
                } else if resp.hovered() {
                    ui::c(self.theme.border_strong)
                } else {
                    ui::c(self.theme.border)
                },
            );
            let rgb = match self.theme_mode {
                ThemeMode::Dark => accent.dark_color(),
                ThemeMode::Light => accent.light_color(),
            };
            p.circle_filled(
                pos2(chip.left() + 19.0, chip.center().y),
                7.0,
                Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
            );
            ui::text_left(
                p,
                Rect::from_min_size(pos2(chip.left() + 34.0, chip.top()), vec2(tw + 4.0, 34.0)),
                accent.label(),
                fonts::body(12.5),
                if active {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_2)
                },
            );
            if active {
                ui::icon_center(
                    p,
                    Rect::from_min_size(pos2(chip.right() - 26.0, chip.top()), vec2(14.0, 34.0)),
                    egui_phosphor::regular::CHECK,
                    14.0,
                    ui::c(self.theme.text),
                );
            }
            if resp.clicked() {
                self.settings.accent = *accent;
                self.apply_accent();
            }
            chip_x += w + 8.0;
        }
        // Inline hue slider row: label, slider, degree value.
        let hue_row = Rect::from_min_size(pos2(bx, block_top + 109.0), vec2(bw, 22.0));
        let label_w = ui::text_width(ui, "Hue shift", fonts::body(12.0));
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(hue_row.left(), hue_row.top()),
                vec2(label_w + 4.0, 22.0),
            ),
            "Hue shift",
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        let value_rect = Rect::from_min_size(
            pos2(hue_row.right() - 32.0, hue_row.top()),
            vec2(32.0, 22.0),
        );
        let hue = self.settings.accent_hue.unwrap_or(0.0);
        let slider = Rect::from_min_max(
            pos2(hue_row.left() + label_w + 10.0, hue_row.top()),
            pos2(value_rect.left() - 10.0, hue_row.bottom()),
        );
        let sresp = ui
            .interact(slider, egui::Id::new("accent-hue"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        let track = Rect::from_min_size(
            pos2(slider.left(), slider.center().y - 2.0),
            vec2(slider.width(), 4.0),
        );
        p.rect_filled(track, ui::corner(2.0), ui::c(self.theme.elevated));
        let kx = track.left() + track.width() * (hue / 360.0).clamp(0.0, 1.0);
        p.circle_filled(pos2(kx, track.center().y), 6.0, ui::c(self.theme.accent));
        ui::text_right(
            p,
            value_rect,
            &format!("{}°", hue.round() as i32),
            fonts::body(11.5),
            ui::c(self.theme.text_2),
        );
        if sresp.clicked() || sresp.dragged() {
            if let Some(pos) = sresp.interact_pointer_pos() {
                let frac = ((pos.x - track.left()) / track.width()).clamp(0.0, 1.0);
                self.settings.accent_hue = Some((frac * 360.0).round());
                self.apply_accent();
            }
        }
        p.rect_filled(
            Rect::from_min_size(
                pos2(block.left(), block.bottom() - 1.0),
                vec2(block.width(), 1.0),
            ),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );
        y = block_top + 146.0;
        // Sidebar toggles.
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Show sidebar library",
            "Show playlist and album covers in the rail.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.sidebar_show,
            &self.theme,
        ) {
            self.settings.sidebar_show = !self.settings.sidebar_show;
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Pinned only",
            "Show only pinned covers in the rail.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.sidebar_pinned_only,
            &self.theme,
        ) {
            self.settings.sidebar_pinned_only = !self.settings.sidebar_pinned_only;
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Popup morph",
            "Animate popups from their trigger.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.popup_morph,
            &self.theme,
        ) {
            self.settings.popup_morph = !self.settings.popup_morph;
        }
        y = ny;
        // Search animation segmented.
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Search animation",
            "Morph from the search button or slide in.",
        );
        let seg = Rect::from_min_size(
            pos2(row.right() - 190.0, row.center().y - 17.0),
            vec2(174.0, 34.0),
        );
        let options: [(&str, Option<&str>); 2] = [("Morph", None), ("Slide", None)];
        let cur = if self.settings.search_mode == SearchMode::Morph {
            0
        } else {
            1
        };
        if let Some(idx) = segmented_options(ui, p, seg, &options, cur, &self.theme) {
            self.settings.search_mode = if idx == 0 {
                SearchMode::Morph
            } else {
                SearchMode::Slide
            };
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Reduced motion",
            "Minimize transitions and stop continuous animation.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.reduce_motion,
            &self.theme,
        ) {
            self.settings.reduce_motion = !self.settings.reduce_motion;
        }
        let _ = ny;
    }

    fn paint_settings_playback(&mut self, ui: &mut egui::Ui, p: &egui::Painter, area: Rect) {
        let mut y = area.top();
        let dark = self.theme_mode == ThemeMode::Dark;

        // Equalizer card: enable + 6 band sliders + reset.
        let eq_card = Rect::from_min_size(
            pos2(area.left(), y),
            vec2(area.width(), 44.0 + 6.0 * 36.0 + 14.0),
        );
        p.rect_filled(eq_card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, eq_card, 12.0, ui::c(self.theme.border));
        ui::text_left(
            p,
            Rect::from_min_size(pos2(area.left() + 14.0, y + 12.0), vec2(220.0, 20.0)),
            "Equalizer",
            fonts::semibold(14.5),
            ui::c(self.theme.text),
        );
        let reset_rect = Rect::from_min_size(pos2(area.right() - 96.0, y + 10.0), vec2(82.0, 28.0));
        if self.dialog_button(ui, p, reset_rect, "Reset flat", false, false) {
            self.audio_settings.eq_bands_db.fill(0.0);
            let next = self.audio_settings.clone();
            self.save_audio_settings(next);
        }
        let enable_rect =
            Rect::from_min_size(pos2(area.right() - 180.0, y + 12.0), vec2(38.0, 22.0));
        if toggle(
            ui,
            p,
            enable_rect,
            self.audio_settings.eq_enabled,
            &self.theme,
        ) {
            self.audio_settings.eq_enabled = !self.audio_settings.eq_enabled;
            let next = self.audio_settings.clone();
            self.save_audio_settings(next);
        }
        ui::text_right(
            p,
            Rect::from_min_size(pos2(area.right() - 254.0, y + 14.0), vec2(68.0, 18.0)),
            "Enabled",
            fonts::body(12.0),
            ui::c(self.theme.text_2),
        );
        let mut by = y + 46.0;
        let mut eq_changed = false;
        let mut bands = self.audio_settings.eq_bands_db.clone();
        bands.resize(spline_core::models::EQ_BAND_COUNT, 0.0);
        for (i, freq) in spline_core::models::EQ_BAND_FREQS.iter().enumerate() {
            let label = if *freq >= 1000.0 {
                format!("{:.0} kHz", freq / 1000.0)
            } else {
                format!("{freq:.0} Hz")
            };
            ui::text_left(
                p,
                Rect::from_min_size(pos2(area.left() + 16.0, by + 9.0), vec2(70.0, 18.0)),
                &label,
                fonts::body(12.0),
                ui::c(self.theme.text_2),
            );
            let slider_rect = Rect::from_min_size(
                pos2(area.left() + 96.0, by),
                vec2(area.width() - 230.0, 36.0),
            );
            let val_rect =
                Rect::from_min_size(pos2(area.right() - 112.0, by + 9.0), vec2(52.0, 18.0));
            let min = spline_core::models::EQ_GAIN_MIN_DB as f32;
            let max = spline_core::models::EQ_GAIN_MAX_DB as f32;
            let mut value = bands[i] as f32;
            if drag_slider(
                ui,
                p,
                slider_rect,
                &mut value,
                min,
                max,
                1.0,
                &self.theme,
                dark,
                egui::Id::new(("eq-band", i)),
            ) {
                bands[i] = f64::from(value);
                eq_changed = true;
            }
            ui::text_right(
                p,
                val_rect,
                &format!("{:+.0} dB", value.round()),
                fonts::body(12.0),
                ui::c(self.theme.text),
            );
            by += 36.0;
        }
        if eq_changed {
            self.audio_settings.eq_bands_db = bands;
            let next = self.audio_settings.clone();
            self.save_audio_settings(next);
        }
        y = eq_card.bottom() + 14.0;

        // Volume + advanced playback card: 62*4 + 96*3 = 536.
        let card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 536.0));
        p.rect_filled(card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, card, 12.0, ui::c(self.theme.border));

        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Normalize volume",
            "RMS normalization with a peak limiter.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.audio_settings.normalize_volume,
            &self.theme,
        ) {
            self.audio_settings.normalize_volume = !self.audio_settings.normalize_volume;
            let next = self.audio_settings.clone();
            self.save_audio_settings(next);
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Gapless playback",
            "Decode supported tracks without silence between them.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.audio_settings.gapless,
            &self.theme,
        ) {
            self.audio_settings.gapless = !self.audio_settings.gapless;
            let next = self.audio_settings.clone();
            self.save_audio_settings(next);
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Autoplay",
            "Continue with autoplay tracks when the queue and context end.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.audio_settings.autoplay,
            &self.theme,
        ) {
            let next = !self.audio_settings.autoplay;
            self.audio_settings.autoplay = next;
            let next_settings = self.audio_settings.clone();
            self.save_audio_settings(next_settings);
        }
        y = ny;

        // Playback speed: slider on the right side, aligned with the row.
        let speed_row = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 96.0));
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(speed_row.left() + 14.0, speed_row.top() + 12.0),
                vec2(speed_row.width() - 300.0, 17.5),
            ),
            "Playback speed",
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        ui::text_wrap(
            p,
            pos2(speed_row.left() + 14.0, speed_row.top() + 31.5),
            (speed_row.width() - 86.0).max(120.0),
            2,
            "0.5x to 3.5x. Pitch changes with speed; pitch correction is not applied.",
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        let slider_rect = Rect::from_min_size(
            pos2(speed_row.left() + 14.0, speed_row.top() + 62.0),
            vec2((speed_row.width() - 104.0).max(120.0), 24.0),
        );
        let mut speed = self.audio_settings.playback_speed as f32;
        if drag_slider(
            ui,
            p,
            slider_rect,
            &mut speed,
            spline_core::models::PLAYBACK_SPEED_MIN as f32,
            spline_core::models::PLAYBACK_SPEED_MAX as f32,
            0.05,
            &self.theme,
            dark,
            egui::Id::new("playback-speed"),
        ) {
            self.audio_settings.playback_speed = f64::from(speed);
            let next = self.audio_settings.clone();
            self.save_audio_settings(next);
        }
        ui::text_right(
            p,
            Rect::from_min_size(
                pos2(speed_row.right() - 78.0, speed_row.top() + 66.0),
                vec2(64.0, 18.0),
            ),
            &format!("{:.2}x", self.audio_settings.playback_speed),
            fonts::medium(13.0),
            ui::c(self.theme.text),
        );
        p.rect_filled(
            Rect::from_min_size(
                pos2(speed_row.left(), speed_row.bottom() - 1.0),
                vec2(speed_row.width(), 1.0),
            ),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );
        y = speed_row.bottom();

        // Fade in/out (crossfade envelope) slider.
        let fade_row = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 96.0));
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(fade_row.left() + 14.0, fade_row.top() + 12.0),
                vec2(fade_row.width() - 300.0, 17.5),
            ),
            "Fade in/out",
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        ui::text_wrap(
            p,
            pos2(fade_row.left() + 14.0, fade_row.top() + 31.5),
            (fade_row.width() - 86.0).max(120.0),
            2,
            "0 to 12 s fade through silence between tracks. True overlapping crossfade is not available.",
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        let fade_slider = Rect::from_min_size(
            pos2(fade_row.left() + 14.0, fade_row.top() + 62.0),
            vec2((fade_row.width() - 104.0).max(120.0), 24.0),
        );
        let mut fade_s = self.audio_settings.crossfade_ms as f32 / 1000.0;
        if drag_slider(
            ui,
            p,
            fade_slider,
            &mut fade_s,
            0.0,
            spline_core::models::CROSSFADE_MAX_MS as f32 / 1000.0,
            0.5,
            &self.theme,
            dark,
            egui::Id::new("playback-crossfade"),
        ) {
            let ms = (fade_s * 1000.0).round() as u32;
            if ms != self.audio_settings.crossfade_ms {
                self.audio_settings.crossfade_ms = ms;
                let next = self.audio_settings.clone();
                self.save_audio_settings(next);
            }
        }
        let fade_label = if self.audio_settings.crossfade_ms == 0 {
            "Off".to_string()
        } else {
            format!("{:.1} s", self.audio_settings.crossfade_ms as f32 / 1000.0)
        };
        ui::text_right(
            p,
            Rect::from_min_size(
                pos2(fade_row.right() - 78.0, fade_row.top() + 66.0),
                vec2(64.0, 18.0),
            ),
            &fade_label,
            fonts::medium(13.0),
            ui::c(self.theme.text),
        );
        p.rect_filled(
            Rect::from_min_size(
                pos2(fade_row.left(), fade_row.bottom() - 1.0),
                vec2(fade_row.width(), 1.0),
            ),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );
        y = fade_row.bottom();

        // Audio cache folder row.
        let cache_row = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 96.0));
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(cache_row.left() + 14.0, cache_row.top() + 12.0),
                vec2(cache_row.width() - 300.0, 17.5),
            ),
            "Audio cache folder",
            fonts::medium(14.0),
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(cache_row.left() + 14.0, cache_row.top() + 31.5),
                vec2(cache_row.width() - 280.0, 17.5),
            ),
            "Cache folder. Offline downloads are not supported.",
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        let cache_label = self
            .cache_path
            .clone()
            .unwrap_or_else(|| "Default folder".into());
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(cache_row.left() + 14.0, cache_row.top() + 56.0),
                vec2(cache_row.width() - 280.0, 18.0),
            ),
            &cache_label,
            fonts::body(12.0),
            ui::c(self.theme.text_2),
        );
        let choose_cache = Rect::from_min_size(
            pos2(cache_row.right() - 238.0, cache_row.top() + 50.0),
            vec2(112.0, 32.0),
        );
        if self.dialog_button(ui, p, choose_cache, "Choose folder", false, false) {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                let s = path.to_string_lossy().to_string();
                self.save_cache_path(Some(&s));
            }
        }
        if self.cache_path.is_some() {
            let clear_cache = Rect::from_min_size(
                pos2(cache_row.right() - 118.0, cache_row.top() + 50.0),
                vec2(102.0, 32.0),
            );
            if self.dialog_button(ui, p, clear_cache, "Clear folder", false, false) {
                self.save_cache_path(None);
            }
        }
        p.rect_filled(
            Rect::from_min_size(
                pos2(cache_row.left(), cache_row.bottom() - 1.0),
                vec2(cache_row.width(), 1.0),
            ),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );
        y = cache_row.bottom();

        let (row, _ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Pause on device change",
            "Pause when the active Spotify Connect output changes.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.pause_on_device,
            &self.theme,
        ) {
            self.settings.pause_on_device = !self.settings.pause_on_device;
        }
        y = card.bottom() + 14.0;

        // Interaction preferences card: 62 + 62 + 62 = 186.
        let prefs = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 186.0));
        p.rect_filled(prefs, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, prefs, 12.0, ui::c(self.theme.border));
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Double-click action",
            "Action when you double-click a track row.",
        );
        let seg = Rect::from_min_size(
            pos2(row.right() - 250.0, row.center().y - 17.0),
            vec2(234.0, 34.0),
        );
        let options: Vec<(&str, Option<&str>)> = DoubleClickAction::ALL
            .iter()
            .map(|a| (a.label(), None))
            .collect();
        let cur = DoubleClickAction::ALL
            .iter()
            .position(|a| *a == self.settings.double_click)
            .unwrap_or(0);
        if let Some(idx) = segmented_options(ui, p, seg, &options, cur, &self.theme) {
            self.settings.double_click = DoubleClickAction::ALL[idx];
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Default context",
            "What plays when a single track starts.",
        );
        let seg = Rect::from_min_size(
            pos2(row.right() - 250.0, row.center().y - 17.0),
            vec2(234.0, 34.0),
        );
        let options: Vec<(&str, Option<&str>)> = DefaultContext::ALL
            .iter()
            .map(|a| (a.label(), None))
            .collect();
        let cur = DefaultContext::ALL
            .iter()
            .position(|a| *a == self.settings.default_context)
            .unwrap_or(0);
        if let Some(idx) = segmented_options(ui, p, seg, &options, cur, &self.theme) {
            self.settings.default_context = DefaultContext::ALL[idx];
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Audio output",
            "Device selection from Spotify Connect.",
        );
        let devices_result = self.backend.devices();
        let devices = match &devices_result {
            Ok(list) => list.clone(),
            Err(e) => {
                let err_rect = Rect::from_min_size(
                    pos2(row.right() - 280.0, row.center().y + 14.0),
                    vec2(264.0, 20.0),
                );
                ui::text_right(
                    p,
                    err_rect,
                    &format!("Devices unavailable: {e}"),
                    fonts::body(11.0),
                    Color32::from_rgb(0xf8, 0x90, 0x90),
                );
                Vec::new()
            }
        };
        let active_device = devices.iter().find(|d| d.active).cloned();
        let value_rect = Rect::from_min_size(
            pos2(row.right() - 220.0, row.center().y - 16.0),
            vec2(204.0, 32.0),
        );
        let resp = ui
            .interact(
                value_rect,
                egui::Id::new("settings-audio-output"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let label = active_device.as_ref().map_or_else(
            || "This computer".to_string(),
            |d| format!("{} · {}", d.name, d.kind),
        );
        p.rect_filled(
            value_rect,
            ui::corner(8.0),
            if resp.hovered() {
                ui::c(self.theme.fill_hover)
            } else {
                ui::c(self.theme.fill)
            },
        );
        ui::text_left(
            p,
            Rect::from_min_max(
                pos2(value_rect.left() + 10.0, value_rect.top()),
                pos2(value_rect.right() - 24.0, value_rect.bottom()),
            ),
            &label,
            fonts::body(12.5),
            ui::c(self.theme.text),
        );
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(value_rect.right() - 22.0, value_rect.top()),
                vec2(18.0, 32.0),
            ),
            egui_phosphor::regular::CARET_DOWN,
            12.0,
            ui::c(self.theme.text_3),
        );
        if resp.clicked() {
            let mut items = Vec::new();
            for d in &devices {
                items.push(MenuItem::new(
                    &d.id,
                    &format!("{} · {}", d.name, d.kind),
                    if d.active {
                        egui_phosphor::regular::CHECK
                    } else {
                        egui_phosphor::regular::SPEAKER_HIGH
                    },
                    Action::TransferPlayback(d.id.clone()),
                ));
            }
            if items.is_empty() {
                items.push(MenuItem::new(
                    "none",
                    "No Spotify Connect devices",
                    egui_phosphor::regular::SPEAKER_SLASH,
                    Action::None,
                ));
            }
            self.open_context_menu(
                pos2(value_rect.left(), value_rect.bottom() + 4.0),
                items,
                self.now,
            );
        }
        y = ny + 12.0;

        // Storage, cache, and offline card.
        let cache_state = self.cache_info_cache.clone();
        let cache_ok = cache_state.as_ref().and_then(|r| r.as_ref().ok());
        let offline = self.backend.offline_state();
        let storage_h = 322.0;
        let storage = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), storage_h));
        p.rect_filled(storage, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, storage, 12.0, ui::c(self.theme.border));
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(storage.left() + 14.0, storage.top() + 12.0),
                vec2(18.0, 18.0),
            ),
            egui_phosphor::regular::HARD_DRIVES,
            15.0,
            ui::c(self.theme.accent_text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(storage.left() + 38.0, storage.top() + 12.0),
                vec2(280.0, 20.0),
            ),
            "Storage and offline",
            fonts::semibold(14.5),
            ui::c(self.theme.text),
        );
        // Offline state badge.
        let (off_label, off_bg, off_fg) = if offline.offline {
            (
                "Offline",
                ui::scale_alpha(egui::Color32::from_rgb(0xf8, 0x90, 0x90), 0.18),
                egui::Color32::from_rgb(0xf8, 0x90, 0x90),
            )
        } else {
            (
                "Online",
                ui::scale_alpha(egui::Color32::from_rgb(0x1e, 0xd7, 0x60), 0.16),
                egui::Color32::from_rgb(0x6e, 0xe7, 0x9a),
            )
        };
        let badge_w = ui::text_width(ui, off_label, fonts::semibold(11.0)) + 22.0;
        let badge = Rect::from_min_size(
            pos2(storage.right() - badge_w - 14.0, storage.top() + 11.0),
            vec2(badge_w, 22.0),
        );
        p.rect_filled(badge, ui::corner(11.0), off_bg);
        ui::text_center(p, badge, off_label, fonts::semibold(11.0), off_fg);

        let cache_line = match &cache_state {
            None => "Loading cache info…".to_string(),
            Some(Err(e)) => format!("Cache unavailable: {e}"),
            Some(Ok(info)) => {
                let size = format_bytes(info.bytes);
                let files = format!("{} files", info.files);
                let limit = info
                    .limit_bytes
                    .map_or_default(|l| format!(" · limit {}", format_bytes(l)));
                format!("{size} · {files}{limit} · {}", info.path)
            }
        };
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(storage.left() + 14.0, storage.top() + 40.0),
                vec2(storage.width() - 28.0, 18.0),
            ),
            "Encrypted audio cache",
            fonts::medium(12.5),
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(storage.left() + 14.0, storage.top() + 58.0),
                vec2(storage.width() - 28.0, 18.0),
            ),
            &cache_line,
            fonts::body(11.5),
            ui::c(self.theme.text_2),
        );
        let note = cache_ok
            .and_then(|i| i.note.clone())
            .unwrap_or_else(|| {
                "Encrypted cache speeds replay. Playback still needs a network connection; no offline downloads.".into()
            });
        ui::text_wrap(
            p,
            pos2(storage.left() + 14.0, storage.top() + 82.0),
            storage.width() - 28.0,
            2,
            &note,
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(storage.left() + 14.0, storage.top() + 124.0),
                vec2(storage.width() - 28.0, 18.0),
            ),
            &format!(
                "Streaming: {} · Local files: {} · Local files are the only offline-playable content.",
                if offline.can_play_streaming { "ready" } else { "unavailable" },
                if offline.can_play_local { "ready offline" } else { "unavailable" }
            ),
            fonts::body(11.5),
            ui::c(self.theme.text_2),
        );
        if let Some(reason) = &offline.reason {
            let reason = playback_error_display(reason);
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(storage.left() + 14.0, storage.top() + 142.0),
                    vec2(storage.width() - 28.0, 18.0),
                ),
                &reason,
                fonts::body(11.0),
                ui::c(self.theme.text_3),
            );
        }
        // Keep cached action.
        let prefetch_label = if self.prefetch_pending.is_some() {
            "Caching…"
        } else {
            "Keep Liked Songs cached"
        };
        let prefetch_btn = Rect::from_min_size(
            pos2(storage.left() + 14.0, storage.top() + 176.0),
            vec2(196.0, 34.0),
        );
        if self.dialog_button(
            ui,
            p,
            prefetch_btn,
            prefetch_label,
            false,
            self.prefetch_pending.is_some(),
        ) {
            self.apply_action(Action::PrefetchLiked);
        }
        ui::text_wrap(
            p,
            pos2(prefetch_btn.right() + 12.0, storage.top() + 178.0),
            storage.right() - prefetch_btn.right() - 26.0,
            2,
            "Warms the encrypted cache for Liked Songs. Tracks still need network keys to play.",
            fonts::body(11.0),
            ui::c(self.theme.text_3),
        );
        // Clear cache button with confirmation.
        let clear_label = if self.cache_clear_pending {
            "Clearing…"
        } else {
            "Clear cache"
        };
        let clear_btn = Rect::from_min_size(
            pos2(storage.left() + 14.0, storage.top() + 228.0),
            vec2(132.0, 34.0),
        );
        if self.dialog_button(
            ui,
            p,
            clear_btn,
            clear_label,
            false,
            self.cache_clear_pending,
        ) {
            self.apply_action(Action::Confirm {
                title: "Clear audio cache?".into(),
                desc: "Encrypted audio files in the cache folder are removed. They download again on replay.".into(),
                confirm: "Clear cache".into(),
                danger: true,
                then: Action::ClearCache.then(),
            });
        }
        let choose_cache = Rect::from_min_size(
            pos2(clear_btn.right() + 8.0, clear_btn.top()),
            vec2(122.0, 34.0),
        );
        if self.dialog_button(
            ui,
            p,
            choose_cache,
            "Choose folder",
            false,
            self.cache_clear_pending,
        ) {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                let s = path.to_string_lossy().to_string();
                self.save_cache_path(Some(&s));
            }
        }
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(storage.left() + 14.0, storage.top() + 276.0),
                vec2(storage.width() - 28.0, 18.0),
            ),
            "Offline downloads are not supported. Local files remain playable without a connection.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        y = storage.bottom() + 14.0;
        ui::text_wrap(
            p,
            pos2(area.left() + 4.0, y),
            area.width() - 8.0,
            2,
            "Fade in/out fades through silence; true overlapping crossfade and offline streaming are not available.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
    }

    fn paint_settings_desktop(&mut self, ui: &mut egui::Ui, p: &egui::Painter, area: Rect) {
        let mut y = area.top();
        let rows = 5usize;
        let card =
            Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 62.0 * rows as f32));
        p.rect_filled(card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, card, 12.0, ui::c(self.theme.border));
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Desktop notifications",
            "Show a system notification when the track changes.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.native_notifications,
            &self.theme,
        ) {
            self.settings.native_notifications = !self.settings.native_notifications;
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "System tray icon",
            "Keep play/pause, next, previous, show/hide, and quit in the tray.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.native_tray,
            &self.theme,
        ) {
            self.settings.native_tray = !self.settings.native_tray;
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Global shortcuts",
            "Play/Pause, Next, Previous media keys and Ctrl+Shift+S to show or hide.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.native_hotkeys,
            &self.theme,
        ) {
            self.settings.native_hotkeys = !self.settings.native_hotkeys;
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Discord Rich Presence",
            "Show the current track in Discord. Needs the Discord app.",
        );
        if toggle(
            ui,
            p,
            toggle_rect(row),
            self.settings.native_discord,
            &self.theme,
        ) {
            self.settings.native_discord = !self.settings.native_discord;
        }
        y = ny;
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Miniplayer",
            "Open the compact always-on-top player window.",
        );
        let mini = Rect::from_min_size(
            pos2(row.right() - 132.0, row.center().y - 16.0),
            vec2(120.0, 32.0),
        );
        if self.dialog_button(
            ui,
            p,
            mini,
            if self.mini_open {
                "Focus miniplayer"
            } else {
                "Open miniplayer"
            },
            false,
            false,
        ) {
            if !self.mini_open {
                self.mini_open = true;
            }
        }
        y = ny;
        ui::text_wrap(
            p,
            pos2(area.left() + 4.0, y + 12.0),
            area.width() - 8.0,
            3,
            "Native integrations depend on the desktop environment. Unsupported systems are skipped without errors. SPLINE_DISABLE_NATIVE=1 disables them.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
    }

    fn paint_settings_shortcuts(&mut self, ui: &mut egui::Ui, p: &egui::Painter, area: Rect) {
        // Scope pills: 30px tall, radius 999, active elevated pill + border.
        const SCOPES: [&str; 4] = ["All", "Playback", "Search", "Navigation"];
        const ACTIONS: [(&str, &str, &str, usize); 11] = [
            (
                "search",
                "Open search",
                "Open the search overlay from anywhere.",
                2,
            ),
            (
                "queue",
                "Toggle queue",
                "Open or close the queue drawer.",
                3,
            ),
            (
                "fullscreen",
                "Toggle fullscreen player",
                "Open or close the fullscreen player.",
                3,
            ),
            (
                "playPause",
                "Play / pause",
                "Toggle playback for the current track.",
                1,
            ),
            (
                "next",
                "Next track",
                "Skip to the next item in the queue.",
                1,
            ),
            (
                "previous",
                "Previous track",
                "Go back to the previous track.",
                1,
            ),
            (
                "seekForward",
                "Seek forward",
                "Move playback forward by 5 seconds.",
                1,
            ),
            (
                "seekBack",
                "Seek back",
                "Move playback back by 5 seconds.",
                1,
            ),
            (
                "like",
                "Like current track",
                "Save or remove the current track from Liked Songs.",
                1,
            ),
            ("mute", "Mute", "Mute or unmute playback.", 1),
            (
                "back",
                "Back",
                "Close the top overlay or go back in history.",
                3,
            ),
        ];
        let mut y = area.top();
        let mut sx = area.left();
        for (i, scope) in SCOPES.iter().enumerate() {
            let tw = ui::text_width(ui, scope, fonts::body(12.0));
            let w = tw + 24.0;
            let rect = Rect::from_min_size(pos2(sx, y), vec2(w, 30.0));
            let resp = ui
                .interact(
                    rect,
                    egui::Id::new(("shortcut-scope", *scope)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let active = self.shortcut_scope == i;
            if active {
                p.rect_filled(rect, ui::corner(15.0), ui::c(self.theme.elevated));
                ui::outline_rect(p, rect, 15.0, ui::c(self.theme.border));
            } else if resp.hovered() {
                p.rect_filled(rect, ui::corner(15.0), ui::c(self.theme.fill));
            }
            ui::text_center(
                p,
                rect,
                scope,
                fonts::body(12.0),
                if active {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_3)
                },
            );
            if resp.clicked() {
                self.shortcut_scope = i;
            }
            sx += w + 4.0;
        }
        y += 30.0 + 12.0;

        let visible: Vec<(&str, &str, &str, usize)> = ACTIONS
            .iter()
            .copied()
            .filter(|(_, _, _, scope)| self.shortcut_scope == 0 || self.shortcut_scope == *scope)
            .collect();
        let card = Rect::from_min_size(
            pos2(area.left(), y),
            vec2(area.width(), visible.len() as f32 * 62.0),
        );
        p.rect_filled(card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, card, 12.0, ui::c(self.theme.border));
        let card_painter = p.with_clip_rect(Rect::from_min_size(
            card.min,
            vec2(
                card.width(),
                card.height().min(56.0) + (visible.len().saturating_sub(1) as f32) * 62.0 + 6.0,
            ),
        ));
        let p = &card_painter;

        for (id, label, desc, _scope) in visible {
            let (row, ny) = settings_row(p, area, y, &self.theme, label, desc);
            let keys = self.settings.shortcuts.get(id).cloned().unwrap_or_default();
            let recording = self.recording_shortcut.as_deref() == Some(id);
            let change = Rect::from_min_size(
                pos2(row.right() - 14.0 - 68.0, row.center().y - 18.0),
                vec2(68.0, 36.0),
            );
            let c_resp = ui
                .interact(
                    change,
                    egui::Id::new(("shortcut-change", id)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if recording {
                let rec_rect = Rect::from_min_size(
                    pos2(change.left() - 138.0, row.center().y - 15.0),
                    vec2(130.0, 30.0),
                );
                p.rect_filled(
                    rec_rect,
                    ui::corner(8.0),
                    ui::scale_alpha(ui::c(self.theme.accent), 0.14),
                );
                ui::outline_rect(p, rec_rect, 8.0, ui::c(self.theme.accent));
                ui::text_center(
                    p,
                    rec_rect,
                    "Press keys…",
                    fonts::body(12.0),
                    ui::c(self.theme.accent_text),
                );
            } else {
                let tokens: Vec<&str> = keys
                    .split('+')
                    .map(|t| match t {
                        "Mod" => "Ctrl",
                        other => other,
                    })
                    .collect();
                let mut kx = change.left() - 10.0;
                for token in tokens.iter().rev() {
                    let arrow = match *token {
                        "ArrowRight" | "→" => Some(egui_phosphor::regular::ARROW_RIGHT),
                        "ArrowLeft" | "←" => Some(egui_phosphor::regular::ARROW_LEFT),
                        "ArrowUp" | "↑" => Some(egui_phosphor::regular::ARROW_UP),
                        "ArrowDown" | "↓" => Some(egui_phosphor::regular::ARROW_DOWN),
                        _ => None,
                    };
                    let w = if arrow.is_some() {
                        20.0
                    } else {
                        (ui::text_width(ui, token, fonts::medium(11.0)) + 12.0).max(20.0)
                    };
                    let chip =
                        Rect::from_min_size(pos2(kx - w, row.center().y - 11.0), vec2(w, 22.0));
                    p.rect_filled(chip, ui::corner(5.0), ui::c(self.theme.elevated));
                    ui::outline_rect(p, chip, 5.0, ui::c(self.theme.border));
                    if let Some(glyph) = arrow {
                        ui::icon_center(p, chip, glyph, 13.0, ui::c(self.theme.text_2));
                    } else {
                        ui::text_center(
                            p,
                            chip,
                            token,
                            fonts::medium(11.0),
                            ui::c(self.theme.text_2),
                        );
                    }
                    kx -= w + 4.0;
                }
            }
            p.rect_filled(
                change,
                ui::corner(8.0),
                if c_resp.hovered() || recording {
                    ui::c(self.theme.fill_hover)
                } else {
                    ui::c(self.theme.fill)
                },
            );
            ui::outline_rect(p, change, 8.0, ui::c(self.theme.border));
            ui::text_center(
                p,
                change,
                "Change",
                fonts::body(12.0),
                ui::c(self.theme.text),
            );
            if c_resp.clicked() {
                self.recording_shortcut = if recording {
                    None
                } else {
                    Some(id.to_string())
                };
            }
            y = ny;
        }
    }

    fn paint_settings_diagnostics(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        area: Rect,
        snap: &Snapshot,
    ) {
        let mut y = area.top();
        let log_path = crate::logging::log_file_path();
        let log_text = log_path.to_string_lossy().into_owned();

        // Log file card: path, rotation note, and log actions.
        let log_card = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), 166.0));
        p.rect_filled(log_card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, log_card, 12.0, ui::c(self.theme.border));
        ui::icon_center(
            p,
            Rect::from_min_size(
                pos2(log_card.left() + 14.0, log_card.top() + 12.0),
                vec2(20.0, 20.0),
            ),
            egui_phosphor::regular::FILE_TEXT,
            16.0,
            ui::c(self.theme.accent_text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(log_card.left() + 40.0, log_card.top() + 11.0),
                vec2(log_card.width() - 54.0, 22.0),
            ),
            "Playback log file",
            fonts::semibold(14.5),
            ui::c(self.theme.text),
        );
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(log_card.left() + 40.0, log_card.top() + 32.0),
                vec2(log_card.width() - 54.0, 17.0),
            ),
            "Persistent app and playback log. Rotates at 2 MB.",
            fonts::body(12.0),
            ui::c(self.theme.text_3),
        );
        let path_box = Rect::from_min_size(
            pos2(log_card.left() + 14.0, log_card.top() + 58.0),
            vec2(log_card.width() - 28.0, 42.0),
        );
        p.rect_filled(path_box, ui::corner(8.0), ui::c(self.theme.fill));
        let path_font = fonts::body(12.0);
        let path_w = path_box.width() - 20.0;
        let path_h = ui::wrapped_height(p, &log_text, path_font.clone(), path_w, 2);
        let path_y = path_box.center().y - path_h / 2.0;
        let path_job = ui::wrap_job(&log_text, path_font, ui::c(self.theme.text_2), path_w, 2);
        p.galley(
            pos2(path_box.left() + 10.0, path_y),
            p.layout_job(path_job),
            ui::c(self.theme.text_2),
        );

        let btn_h = 34.0;
        let btn_y = log_card.bottom() - 14.0 - btn_h;
        let mut bx = log_card.left() + 14.0;
        for (label, action) in [
            ("Open log folder", Action::OpenLogFolder),
            ("Copy log path", Action::CopyLogPath),
            ("Copy recent log", Action::CopyRecentLog),
        ] {
            let bw = ui::text_width(ui, label, fonts::body(12.5)) + 34.0;
            let rect = Rect::from_min_size(pos2(bx, btn_y), vec2(bw, btn_h));
            if self.dialog_button(ui, p, rect, label, false, false) {
                self.apply_action(action);
            }
            bx += bw + 8.0;
        }
        y = log_card.bottom() + 12.0;

        // Playback state card: current state, engine connection, last error.
        let offline = self.backend.offline_state();
        let last_error = self
            .playback_error
            .as_deref()
            .map(playback_error_display)
            .or_else(|| {
                self.backend
                    .playback_error()
                    .map(|error| playback_error_display(&error))
            });
        let has_error = last_error.is_some();
        let error_text = last_error.unwrap_or_else(|| "None".into());
        let state_text = if snap.player.loading {
            "Connecting"
        } else if snap.player.buffering {
            "Buffering"
        } else if snap.player.track.is_none() {
            "Idle"
        } else if snap.player.paused {
            "Paused"
        } else {
            "Playing"
        };
        let engine_text = match offline.engine_connected {
            Some(true) => "Connected",
            Some(false) => "Not connected",
            None => "Not started",
        };
        let rate_text =
            rate_limit_status_text(snap.rate_limit_hold, snap.rate_limit_remaining_secs);
        let auth_status = self.backend.auth_status();
        let internal_text = web_api_status_text(&auth_status);
        let web_token = self.backend.web_token_status();
        let cookie_text = web_token_status_text(&web_token);
        let host_text = self
            .last_error_host(snap, offline.reason.as_deref())
            .unwrap_or_else(|| "Not available".to_string());
        let source_text = crate::logging::last_error_source().unwrap_or_else(|| "None".to_string());
        let inner_w = area.width() - 28.0;
        let err_h = ui::wrapped_height(p, &error_text, fonts::body(12.0), inner_w, 4).max(15.0);
        let status_h = 228.0 + err_h;
        let status = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), status_h));
        p.rect_filled(status, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, status, 12.0, ui::c(self.theme.border));
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(status.left() + 14.0, status.top() + 12.0),
                vec2(inner_w, 20.0),
            ),
            "Playback status",
            fonts::semibold(14.5),
            ui::c(self.theme.text),
        );
        for (row_i, (label, value)) in [
            ("State", state_text),
            ("Engine", engine_text),
            ("Rate limit", rate_text.as_str()),
            ("Internal API", internal_text.as_str()),
            ("Web cookie (sp_dc)", cookie_text.as_str()),
            ("Last error source", source_text.as_str()),
            ("Last error host", host_text.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            let row_y = status.top() + 40.0 + row_i as f32 * 22.0;
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(status.left() + 14.0, row_y),
                    vec2(inner_w * 0.55, 18.0),
                ),
                label,
                fonts::body(12.0),
                ui::c(self.theme.text_3),
            );
            ui::text_right(
                p,
                Rect::from_min_size(
                    pos2(status.left() + 14.0 + inner_w * 0.45, row_y),
                    vec2(inner_w * 0.55, 18.0),
                ),
                value,
                fonts::body(12.0),
                ui::c(self.theme.text_2),
            );
        }
        let err_label_y = status.top() + 198.0;
        ui::text_left(
            p,
            Rect::from_min_size(pos2(status.left() + 14.0, err_label_y), vec2(inner_w, 16.0)),
            "Last playback error",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        let err_y = err_label_y + 18.0;
        let err_color = if has_error {
            Color32::from_rgb(0xf8, 0x90, 0x90)
        } else {
            ui::c(self.theme.text_2)
        };
        let err_job = ui::wrap_job(&error_text, fonts::body(12.0), err_color, inner_w, 4);
        p.galley(
            pos2(status.left() + 14.0, err_y),
            p.layout_job(err_job),
            err_color,
        );
    }

    fn paint_settings_about(
        &mut self,
        ui: &mut egui::Ui,
        p: &egui::Painter,
        area: Rect,
        snap: &Snapshot,
        now: f64,
    ) {
        let base_p = p;
        let cx = area.center().x;
        let top = area.top() + 2.0;
        // Animated accent backdrop glows (two large radial gradients).
        if !self.reduced() {
            let phase = (now * 0.4).sin() as f32 * 10.0;
            ui::radial_glow(
                p,
                pos2(
                    area.left() + area.width() * 0.22 + phase,
                    top + area.height() * 0.18,
                ),
                360.0,
                ui::scale_alpha(ui::c(self.theme.accent), 0.16),
            );
            ui::radial_glow(
                p,
                pos2(
                    area.left() + area.width() * 0.78 - phase,
                    top + area.height() * 0.60,
                ),
                380.0,
                ui::scale_alpha(Color32::from_rgba_unmultiplied(130, 190, 255, 255), 0.10),
            );
        }
        // Hero: 54px accent logo mark, Spline 16/600, version pill, 2-line lead.
        let col = ui::c(self.theme.accent);
        let logo = Rect::from_center_size(pos2(cx, top + 37.0), vec2(54.0, 54.0));
        ui::icon_fill(p, logo, egui_phosphor::fill::SPOTIFY_LOGO, 54.0, col);
        ui::text_center(
            p,
            Rect::from_center_size(pos2(cx, top + 89.0), vec2(240.0, 22.4)),
            "Spline",
            fonts::semibold(16.0),
            ui::c(self.theme.text),
        );
        let ver = format!("Version {}", env!("CARGO_PKG_VERSION"));
        let vw = ui::text_width(ui, &ver, fonts::semibold(11.5)) + 20.0;
        let pill = Rect::from_center_size(pos2(cx, top + 115.0), vec2(vw, 22.0));
        p.rect_filled(pill, ui::corner(11.0), ui::scale_alpha(col, 0.15));
        ui::text_center(p, pill, &ver, fonts::semibold(11.5), col);
        ui::wrap_centered(
            p,
            Rect::from_min_size(pos2(cx - 210.0, top + 128.0), vec2(420.0, 38.0)),
            "A standalone native Rust desktop client for Spotify.\nSpicetify support is legacy and secondary.",
            fonts::body(12.5),
            ui::c(self.theme.text_3),
        );

        // Info card at area.top + 190 (reference y=352.2 with header).
        let info = &snap.platform;
        let card_top = area.top() + 190.0;
        let card = Rect::from_min_size(
            pos2(area.left(), card_top),
            vec2(area.width(), 62.0 * 2.0 + 42.5 * 3.0),
        );
        p.rect_filled(card, ui::corner(12.0), ui::c(self.theme.fill_subtle));
        ui::outline_rect(p, card, 12.0, ui::c(self.theme.border));
        let cp = p.with_clip_rect(card);
        let p = &cp;
        let mut y = card_top;
        // Row: Client with description.
        let (row, ny) = settings_row(p, area, y, &self.theme, "Client", "Active runtime adapter");
        ui::text_right(
            p,
            Rect::from_min_size(
                pos2(row.right() - 260.0, row.top()),
                vec2(246.0, row.height()),
            ),
            &info.name,
            fonts::body(12.5),
            ui::c(self.theme.text_2),
        );
        y = ny;
        // Row: Spotify version.
        let (row, ny) = settings_row(p, area, y, &self.theme, "Spotify version", "");
        ui::text_right(
            p,
            Rect::from_min_size(
                pos2(row.right() - 260.0, row.top()),
                vec2(246.0, row.height()),
            ),
            if info.spotify_version == "0.0.0" || info.spotify_version.is_empty() {
                "Not detected"
            } else {
                &info.spotify_version
            },
            fonts::body(12.5),
            ui::c(self.theme.text_2),
        );
        y = ny;
        // Row: Spicetify version.
        let (row, ny) = settings_row(p, area, y, &self.theme, "Spicetify version", "");
        ui::text_right(
            p,
            Rect::from_min_size(
                pos2(row.right() - 260.0, row.top()),
                vec2(246.0, row.height()),
            ),
            if info.spicetify_version == "0.0.0" || info.spicetify_version.is_empty() {
                "Not detected"
            } else {
                &info.spicetify_version
            },
            fonts::body(12.5),
            ui::c(self.theme.text_2),
        );
        y = ny;
        // Compact row 42.5: Last probe check (no description).
        let (row, ny) = settings_row(p, area, y, &self.theme, "Last probe check", "");
        let probe_text = format_clock_now();
        ui::text_right(
            p,
            Rect::from_min_size(
                pos2(row.right() - 280.0, row.top()),
                vec2(266.0, row.height()),
            ),
            &probe_text,
            fonts::body(12.5),
            ui::c(self.theme.text_2),
        );
        y = ny;
        // Row: Updates and links with two secondary buttons.
        let (row, ny) = settings_row(
            p,
            area,
            y,
            &self.theme,
            "Updates and links",
            "The native app is the main product; Spicetify support is legacy.",
        );
        let b2_label = "Spotify";
        let b1_label = "Spicetify docs";
        let b2_w = ui::text_width(ui, b2_label, fonts::body(13.0)) + 50.0;
        let b1_w = ui::text_width(ui, b1_label, fonts::body(13.0)) + 50.0;
        let b2 = Rect::from_min_size(
            pos2(row.right() - 15.0 - b2_w, row.center().y - 18.0),
            vec2(b2_w, 36.0),
        );
        let b1 = Rect::from_min_size(
            pos2(b2.left() - 8.0 - b1_w, row.center().y - 18.0),
            vec2(b1_w, 36.0),
        );
        for (brect, label, url) in [
            (
                b1,
                b1_label,
                "https://spicetify.app/docs/development/extensions",
            ),
            (b2, b2_label, "https://open.spotify.com"),
        ] {
            let r = ui
                .interact(brect, egui::Id::new(("about-link", label)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                brect,
                ui::corner(8.0),
                if r.hovered() {
                    ui::c(self.theme.border_strong)
                } else {
                    ui::c(self.theme.border)
                },
            );
            ui::icon_center(
                p,
                Rect::from_min_size(pos2(brect.left() + 14.0, brect.top()), vec2(14.0, 36.0)),
                egui_phosphor::regular::ARROW_SQUARE_OUT,
                14.0,
                ui::c(self.theme.text),
            );
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(brect.left() + 36.0, brect.top()),
                    vec2(brect.width() - 50.0, 36.0),
                ),
                label,
                fonts::body(13.0),
                ui::c(self.theme.text),
            );
            if r.clicked() {
                self.apply_action(Action::OpenLink(url.to_string()));
            }
        }
        y = ny;
        // Centered footer note (outside the clipped info card).
        ui::text_center(
            base_p,
            Rect::from_min_size(pos2(area.left(), y + 16.0), vec2(area.width(), 18.0)),
            "Spline is an independent project. Uses Spotify data and playback.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
    }

    // ============================== Profile modal ==============================

    pub fn paint_profile(&mut self, ui: &mut egui::Ui, snap: &Snapshot, screen: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let e = ui::ease_out_calm(self.profile_t);
        let painter = ui.painter().clone();
        let backdrop = ui.interact(screen, egui::Id::new("profile-backdrop"), Sense::click());
        self.paint_blur_layer(&painter, screen, e);
        painter.rect_filled(
            screen,
            egui::CornerRadius::ZERO,
            ui::black((38.0 * e) as u8),
        );
        if backdrop.clicked() && self.profile_t > 0.7 {
            self.profile_open = false;
            return;
        }
        let w = 820.0_f32.min(screen.width() - 32.0);
        let h = (screen.height() * 0.85)
            .min(765.0)
            .min(screen.height() - 32.0);
        let rect = Rect::from_center_size(screen.center() + vec2(0.0, 9.0 * (1.0 - e)), vec2(w, h));
        painter.rect_filled(
            rect.translate(vec2(0.0, 18.0)),
            ui::corner(20.0),
            ui::black(60),
        );
        painter.rect_filled(rect, ui::corner(20.0), ui::c(self.theme.surface_glass));
        // Header: padding 16/18/14/22, 36 px controls, divider at y+66.
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), 66.0));
        ui::text_left(
            &painter,
            Rect::from_min_size(
                pos2(header.left() + 22.0, header.top() + 16.0),
                vec2(200.0, 24.0),
            ),
            "Profile",
            fonts::semibold(17.0),
            ui::c(self.theme.text),
        );
        let close_rect = Rect::from_min_size(
            pos2(header.right() - 18.0 - 28.0, header.top() + 20.0),
            vec2(28.0, 28.0),
        );
        let settings_w = ui::text_width(ui, "Settings", fonts::body(13.0)) + 50.0;
        let settings_btn_rect = Rect::from_min_size(
            pos2(close_rect.left() - 6.0 - settings_w, header.top() + 16.0),
            vec2(settings_w, 36.0),
        );
        let settings_resp = ui
            .interact(
                settings_btn_rect,
                egui::Id::new("profile-settings"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        painter.rect_filled(
            settings_btn_rect,
            ui::corner(8.0),
            if settings_resp.hovered() {
                ui::c(self.theme.border_strong)
            } else {
                ui::c(self.theme.border)
            },
        );
        ui::icon_center(
            &painter,
            Rect::from_min_size(
                pos2(settings_btn_rect.left() + 14.0, settings_btn_rect.top()),
                vec2(14.0, 36.0),
            ),
            egui_phosphor::regular::GEAR,
            14.0,
            ui::c(self.theme.text),
        );
        ui::text_left(
            &painter,
            Rect::from_min_size(
                pos2(settings_btn_rect.left() + 36.0, settings_btn_rect.top()),
                vec2(settings_w - 50.0, 36.0),
            ),
            "Settings",
            fonts::body(13.0),
            ui::c(self.theme.text),
        );
        ui::stroke_rect(
            &painter,
            settings_btn_rect.expand(2.0),
            10.0,
            2.0,
            ui::c(self.theme.accent),
        );
        if settings_resp.clicked() {
            self.profile_open = false;
            self.open_settings(self.now);
            return;
        }
        let cresp = ui
            .interact(close_rect, egui::Id::new("profile-close"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if cresp.hovered() {
            painter.rect_filled(close_rect, ui::corner(7.0), ui::c(self.theme.hover));
        }
        ui::icon_center(
            &painter,
            close_rect,
            egui_phosphor::regular::X,
            18.0,
            ui::c(self.theme.text_2),
        );
        if cresp.clicked() {
            self.profile_open = false;
            return;
        }
        painter.rect_filled(
            Rect::from_min_size(
                pos2(header.left(), header.bottom() - 1.0),
                vec2(header.width(), 1.0),
            ),
            egui::CornerRadius::ZERO,
            ui::c(self.theme.border),
        );
        // Body: 22 px top inset, 24 px horizontal padding; scroll content
        // clips at the dialog edge like the reference.
        let body_left = rect.left() + 24.0;
        let body_right = rect.right() - 24.0;
        let body_top = header.bottom() + 22.0;
        let clip_rect = Rect::from_min_max(
            pos2(body_left, body_top - 10.0),
            pos2(body_right, rect.bottom()),
        );
        let p = &painter.with_clip_rect(clip_rect);
        let user = match &snap.profile {
            Ok(u) => u.clone(),
            Err(e) if is_loading_error(e) => {
                ui::spinner(
                    p,
                    pos2(body_left + 10.0, body_top + 140.0),
                    7.0,
                    1.8,
                    ui::c(self.theme.accent_text),
                    (now * 0.9) as f32,
                );
                ui::text_left(
                    p,
                    Rect::from_min_size(
                        pos2(body_left + 26.0, body_top + 128.0),
                        vec2(body_right - body_left - 26.0, 26.0),
                    ),
                    "Loading your profile…",
                    fonts::body(14.0),
                    ui::c(self.theme.text_2),
                );
                return;
            }
            Err(e) => {
                let rate_hold = self.backend.rate_limit_hold();
                let remaining = self.backend.rate_limit_remaining_secs();
                let err_text = format_error_message(e, rate_hold, remaining);
                let retry_label = retry_button_label("Try again", rate_hold, remaining);
                let retry_enabled = retry_button_enabled(rate_hold, remaining);
                let desc_w = (body_right - body_left).min(560.0);
                let desc_h =
                    ui::wrapped_height(p, &err_text, fonts::body(13.5), desc_w, 4).max(18.0);
                let desc_rect = Rect::from_min_size(
                    pos2(
                        body_left.midpoint(body_right) - desc_w / 2.0,
                        body_top + 96.0,
                    ),
                    vec2(desc_w, desc_h),
                );
                ui::wrap_centered_rows(
                    p,
                    desc_rect,
                    &err_text,
                    fonts::body(13.5),
                    ui::c(self.theme.text_3),
                    4,
                );
                let btn = Rect::from_center_size(
                    pos2(
                        body_left.midpoint(body_right),
                        (desc_rect.bottom() + 18.0 + 18.0).min(rect.bottom() - 30.0),
                    ),
                    vec2(132.0, 36.0),
                );
                let resp = ui.interact(
                    btn,
                    egui::Id::new("profile-retry"),
                    if retry_enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                painter.rect_filled(
                    btn,
                    ui::corner(8.0),
                    if retry_enabled {
                        ui::c(self.theme.accent)
                    } else {
                        ui::c(self.theme.fill)
                    },
                );
                ui::text_center(
                    p,
                    btn,
                    &retry_label,
                    fonts::body(13.0),
                    if retry_enabled {
                        ui::c(self.theme.btn_text)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if resp.clicked() && retry_enabled {
                    self.apply_action(Action::Retry);
                }
                return;
            }
        };
        let avatar_top = body_top + 12.0;
        let avatar = Rect::from_min_size(pos2(body_left, avatar_top), vec2(112.0, 112.0));
        if let Some(tex) = self.covers.get(&ctx, &user.avatar) {
            ui::paint_cover_tex(p, avatar, 56.0, &tex);
        } else {
            p.circle_filled(avatar.center(), 56.0, ui::c(self.theme.elevated));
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
            55.0,
            Stroke::new(2.0, ui::c(self.theme.border)),
        );
        let tx = avatar.right() + 20.0;
        let tw = (body_right - tx).max(160.0);
        let name_top = body_top + 1.0;
        ui::text_left_top(
            p,
            pos2(tx, name_top),
            tw,
            &user.name,
            fonts::display(26.0),
            ui::c(self.theme.text),
        );
        let meta_top = name_top + 36.4 + 5.0;
        let mut mx = tx;
        if let Some(plan) = &user.product {
            let plan_label = capitalize_label(plan);
            let pw = ui::text_width(ui, &plan_label, fonts::semibold(10.0)) + 12.0;
            let pill = Rect::from_min_size(pos2(mx, meta_top), vec2(pw, 17.0));
            p.rect_filled(
                pill,
                ui::corner(4.0),
                ui::scale_alpha(ui::c(self.theme.accent), 0.16),
            );
            ui::text_center(
                p,
                pill,
                &plan_label,
                fonts::semibold(10.0),
                ui::c(self.theme.accent_text),
            );
            mx += pw + 8.0;
        }
        if let Some(followers) = user.followers {
            let fl = format!("{} followers", format_commas(followers));
            ui::text_left(
                p,
                Rect::from_min_size(pos2(mx, meta_top), vec2(220.0, 17.0)),
                &fl,
                fonts::body(12.0),
                ui::c(self.theme.text_3),
            );
        }
        let bio = user.bio.clone().unwrap_or_default();
        let bio_top = meta_top + 17.0 + 8.0;
        let bio_w = tw.min(520.0);
        let bio_lines = if bio.is_empty() {
            0.0_f32
        } else {
            (ui::text_width(ui, &bio, fonts::body(13.0)) / bio_w)
                .ceil()
                .max(1.0)
        };
        if !bio.is_empty() {
            ui::text_wrap(
                p,
                pos2(tx, bio_top),
                bio_w,
                2,
                &bio,
                fonts::body(13.0),
                ui::c(self.theme.text_2),
            );
        }
        let actions_y = if bio.is_empty() {
            meta_top + 17.0 + 12.0
        } else {
            bio_top + bio_lines * 19.5 + 12.0
        };
        let l1 = "Open in Spotify";
        let l2 = "Copy profile link";
        let w1 = ui::text_width(ui, l1, fonts::body(13.0)) + 50.0;
        let w2 = ui::text_width(ui, l2, fonts::body(13.0)) + 50.0;
        let open_spotify = Rect::from_min_size(pos2(tx, actions_y), vec2(w1, 36.0));
        let copy_link =
            Rect::from_min_size(pos2(open_spotify.right() + 8.0, actions_y), vec2(w2, 36.0));
        for (rect_btn, label, icon, action) in [
            (
                open_spotify,
                l1,
                egui_phosphor::regular::ARROW_SQUARE_OUT,
                Action::OpenLink(spotify_link(&user.uri)),
            ),
            (
                copy_link,
                l2,
                egui_phosphor::regular::LINK_SIMPLE,
                Action::CopyLink(user.uri.clone()),
            ),
        ] {
            let resp = ui
                .interact(
                    rect_btn,
                    egui::Id::new(("profile-action", label)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                rect_btn,
                ui::corner(8.0),
                if resp.hovered() {
                    ui::c(self.theme.border_strong)
                } else {
                    ui::c(self.theme.border)
                },
            );
            ui::icon_center(
                p,
                Rect::from_min_size(
                    pos2(rect_btn.left() + 14.0, rect_btn.top()),
                    vec2(14.0, 36.0),
                ),
                icon,
                14.0,
                ui::c(self.theme.text),
            );
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(rect_btn.left() + 36.0, rect_btn.top()),
                    vec2(rect_btn.width() - 50.0, 36.0),
                ),
                label,
                fonts::body(13.0),
                ui::c(self.theme.text),
            );
            if resp.clicked() {
                self.apply_action(action);
            }
        }
        let hero_bottom = (avatar.bottom()).max(actions_y + 36.0);
        let mut y = hero_bottom + 26.0;
        if let Some(top_artists) = &user.top_artists {
            if !top_artists.is_empty() {
                let head = Rect::from_min_size(
                    pos2(body_left + 24.0, y),
                    vec2((body_right - body_left - 48.0).max(120.0), 30.0),
                );
                ui::text_left_accent(
                    p,
                    head,
                    "Top artists",
                    fonts::heading(30.0),
                    ui::c(self.theme.text),
                    ui::c(self.theme.accent_text),
                );
                let cards_top = y + 30.0;
                let card_w = 175.0;
                let gap = 28.0;
                let mut ax = body_left + 24.0;
                for (i, artist) in top_artists.iter().enumerate() {
                    let art = Rect::from_min_size(pos2(ax, cards_top), vec2(card_w, card_w));
                    if art.left() > body_right + 60.0 {
                        break;
                    }
                    let resp = ui
                        .interact(
                            art,
                            egui::Id::new(("profile-artist", i, &artist.id)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    p.rect_filled(art, ui::corner(8.0), ui::c(self.theme.border));
                    if let Some(tex) = self.covers.get(&ctx, &artist.avatar) {
                        ui::paint_cover_tex(p, art, card_w / 2.0, &tex);
                    } else {
                        p.circle_filled(art.center(), card_w / 2.0, ui::c(self.theme.elevated));
                        ui::icon_center(
                            p,
                            art,
                            egui_phosphor::regular::USER,
                            44.0,
                            ui::c(self.theme.text_3),
                        );
                    }
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(ax, art.bottom() + 8.0), vec2(card_w, 17.5)),
                        &artist.name,
                        fonts::medium(14.0),
                        ui::c(self.theme.text),
                    );
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(ax, art.bottom() + 25.5), vec2(card_w, 16.25)),
                        "Artist",
                        fonts::body(13.0),
                        ui::c(self.theme.text_3),
                    );
                    if resp.clicked() {
                        self.profile_open = false;
                        self.navigate(Route::Artist(artist.id.clone()));
                        return;
                    }
                    ax += card_w + gap;
                }
                y = cards_top + card_w + 8.0 + 17.5 + 16.25 + 2.0 + 26.0;
            }
        }
        if let Some(top_tracks) = &user.top_tracks {
            if !top_tracks.is_empty() {
                let head = Rect::from_min_size(
                    pos2(body_left + 24.0, y),
                    vec2((body_right - body_left - 48.0).max(120.0), 30.0),
                );
                ui::text_left_accent(
                    p,
                    head,
                    "Top tracks",
                    fonts::heading(30.0),
                    ui::c(self.theme.text),
                    ui::c(self.theme.accent_text),
                );
                let panel_top = y + 30.0;
                let max_tracks = top_tracks.len().min(6);
                let panel = Rect::from_min_size(
                    pos2(body_left, panel_top),
                    vec2(body_right - body_left, max_tracks as f32 * 56.0 + 10.0),
                );
                p.rect_filled(panel, ui::corner(12.0), ui::c(self.theme.panel));
                ui::outline_rect(p, panel, 12.0, ui::c(self.theme.border));
                let rows_x = panel.left() + 5.0;
                let rows_w = panel.width() - 10.0;
                for (i, track) in top_tracks.iter().take(max_tracks).enumerate() {
                    let row = Rect::from_min_size(
                        pos2(rows_x, panel_top + 5.0 + i as f32 * 56.0),
                        vec2(rows_w, 56.0),
                    );
                    let resp = ui
                        .interact(
                            row,
                            egui::Id::new(("profile-track", i, &track.uri)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() {
                        p.rect_filled(row, ui::corner(7.0), ui::c(self.theme.hover));
                    }
                    ui::text_center(
                        p,
                        Rect::from_min_size(pos2(row.left() + 10.0, row.top()), vec2(20.0, 56.0)),
                        &format!("{}", i + 1),
                        fonts::body(12.0),
                        ui::c(self.theme.text_3),
                    );
                    let art_x = row.left() + 10.0 + 20.0 + 10.0;
                    let art =
                        Rect::from_min_size(pos2(art_x, row.center().y - 20.0), vec2(40.0, 40.0));
                    if let Some(tex) = self.covers.get(&ctx, &track.cover) {
                        ui::paint_cover_tex(p, art, 6.0, &tex);
                    } else {
                        p.rect_filled(art, ui::corner(6.0), ui::c(self.theme.elevated));
                    }
                    let text_x = art.right() + 10.0;
                    let text_w = (row.right() - 10.0 - text_x).max(60.0);
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(text_x, row.top() + 9.0), vec2(text_w, 18.9)),
                        &track.name,
                        fonts::medium(13.5),
                        ui::c(self.theme.text),
                    );
                    ui::text_left(
                        p,
                        Rect::from_min_size(pos2(text_x, row.top() + 29.0), vec2(text_w, 16.8)),
                        &track
                            .artists
                            .iter()
                            .map(|a| a.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        fonts::body(12.0),
                        ui::c(self.theme.text_3),
                    );
                    if resp.hovered() {
                        let play = Rect::from_center_size(
                            pos2(row.right() - 10.0 - 15.0, row.center().y),
                            vec2(30.0, 30.0),
                        );
                        p.circle_filled(play.center(), 15.0, ui::c(self.theme.hover));
                        ui::icon_fill(
                            p,
                            play,
                            egui_phosphor::fill::PLAY,
                            14.0,
                            ui::c(self.theme.text),
                        );
                    }
                    if resp.clicked() {
                        let ctx_uri = user.uri.clone();
                        let uri = track.uri.clone();
                        self.play_context(&uri, Some(&ctx_uri));
                    }
                }
                y = panel.bottom() + 20.0;
            }
        }
        ui::text_wrap(
            p,
            pos2(body_left, y),
            body_right - body_left,
            2,
            "Profile data is read-only and comes from Spotify. Modules, friends, and editing are not part of Spline.",
            fonts::body(11.5),
            ui::c(self.theme.text_3),
        );
        let _ = now;
    }
}

// ---------------------------- shared controls ----------------------------

const LANGUAGES: [(&str, &str); 6] = [
    ("en", "English"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("ja", "日本語"),
    ("uk", "Українська"),
];

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.2} GB", b / (KB * KB * KB))
    }
}

#[cfg(test)]
mod format_tests {
    use super::format_bytes;

    #[test]
    fn byte_sizes_scale_and_round() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(734_003_200), "700.0 MB");
        assert_eq!(format_bytes(5 * 1024 * 1024 * 1024), "5.00 GB");
    }
}

fn format_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_clock_now() -> String {
    // Local probe time is not needed for parity; show a stable local-time
    // style stamp derived from the system clock in UTC.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn capitalize_label(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn language_label(code: &str) -> String {
    LANGUAGES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or_else(|| "English".to_string(), |(_, label)| (*label).to_string())
}

fn custom_button(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    bg: Color32,
    fg: Color32,
    disabled: bool,
) -> bool {
    let resp = ui
        .interact(
            rect,
            egui::Id::new(("btn", label, rect.left() as i32, rect.top() as i32)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let col = if disabled {
        ui::scale_alpha(bg, 0.45)
    } else if resp.hovered() {
        bg.gamma_multiply(1.06)
    } else {
        bg
    };
    painter.rect_filled(rect, ui::corner(8.0), col);
    ui::text_center(
        painter,
        rect,
        label,
        fonts::body(13.5),
        ui::scale_alpha(fg, if disabled { 0.7 } else { 1.0 }),
    );
    resp.clicked() && !disabled
}

fn dialog_busy(dlg: &DialogState, app: &SplineApp, now: f64) -> bool {
    let applying = matches!(dlg.kind, DialogKind::BlendSettings)
        && app.blend_applying_until.is_some_and(|u| now < u);
    dlg.busy || applying
}

fn corner_radii(tl: u8, tr: u8, br: u8, bl: u8) -> egui::CornerRadius {
    egui::CornerRadius {
        nw: tl,
        ne: tr,
        sw: bl,
        se: br,
    }
}

fn field_label(painter: &egui::Painter, pos: egui::Pos2, text: &str, _light: bool) {
    painter.text(
        pos,
        egui::Align2::LEFT_TOP,
        text,
        fonts::medium(12.0),
        ui::c(Color {
            r: 235,
            g: 241,
            b: 255,
            a: 184,
        }),
    );
}

fn field_optional(
    painter: &egui::Painter,
    pos: egui::Pos2,
    text: &str,
    optional: &str,
    _light: bool,
) {
    painter.text(
        pos,
        egui::Align2::LEFT_TOP,
        text,
        fonts::medium(12.0),
        ui::c(Color {
            r: 235,
            g: 241,
            b: 255,
            a: 184,
        }),
    );
    let w = painter
        .layout_no_wrap(text.to_owned(), fonts::body(12.0), Color32::WHITE)
        .size()
        .x;
    painter.text(
        pos + vec2(w + 6.0, 1.0),
        egui::Align2::LEFT_TOP,
        optional,
        fonts::body(11.0),
        ui::c(Color {
            r: 220,
            g: 230,
            b: 250,
            a: 128,
        }),
    );
}

fn text_field(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    id: egui::Id,
    value: &mut String,
    hint: &str,
    theme: &spline_core::theme::ThemeTokens,
    autofocus: bool,
) -> egui::Response {
    let focused = ui.memory(|m| m.has_focus(id));
    if autofocus && !focused && ui.memory(|m| m.focused().is_none()) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    painter.rect_filled(rect, ui::corner(12.0), ui::c(theme.fill));
    if focused {
        ui::stroke_rect(painter, rect, 12.0, 1.0, ui::c(theme.border_strong));
    }
    let input = rect.shrink2(vec2(12.0, 10.0));
    ui.put(
        input,
        ui::singleline_input(value, id, fonts::body(14.0), ui::c(theme.text))
            .hint_text(
                egui::RichText::new(hint)
                    .color(ui::c(theme.text_3))
                    .font(fonts::body(14.0)),
            )
            .desired_width(input.width()),
    )
}

fn text_area(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    id: egui::Id,
    value: &mut String,
    hint: &str,
    theme: &spline_core::theme::ThemeTokens,
) {
    let focused = ui.memory(|m| m.has_focus(id));
    painter.rect_filled(rect, ui::corner(12.0), ui::c(theme.fill));
    if focused {
        ui::stroke_rect(painter, rect, 12.0, 1.0, ui::c(theme.border_strong));
    }
    let input = rect.shrink2(vec2(12.0, 8.0));
    ui.put(
        input,
        egui::TextEdit::multiline(value)
            .id(id)
            .frame(egui::Frame::NONE)
            .align(egui::Align2::LEFT_TOP)
            .font(fonts::body(13.0))
            .text_color(ui::c(theme.text))
            .hint_text(
                egui::RichText::new(hint)
                    .color(ui::c(theme.text_3))
                    .font(fonts::body(13.0)),
            )
            .desired_width(input.width())
            .desired_rows(3),
    );
}

fn self_theming(mode: ThemeMode) -> bool {
    mode == ThemeMode::Light
}

/// Horizontal slider control with drag and click support. Returns true when changed.
#[allow(clippy::too_many_arguments)]
fn drag_slider(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    rect: Rect,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    theme: &spline_core::theme::ThemeTokens,
    dark: bool,
    id: egui::Id,
) -> bool {
    let hit = Rect::from_center_size(rect.center(), vec2(rect.width(), 22.0));
    let resp = ui
        .interact(hit, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let track_w = (rect.width() - 16.0).max(20.0);
    let x0 = rect.left() + 8.0;
    let frac = if (max - min).abs() < f32::EPSILON {
        0.0
    } else {
        ((*value - min) / (max - min)).clamp(0.0, 1.0)
    };
    let rail = Rect::from_min_size(pos2(x0, rect.center().y - 2.0), vec2(track_w, 4.0));
    p.rect_filled(
        rail,
        ui::corner(2.0),
        if dark { ui::white(46) } else { ui::black(26) },
    );
    let fill = Rect::from_min_size(rail.min, vec2(rail.width() * frac, rail.height()));
    p.rect_filled(fill, ui::corner(2.0), ui::c(theme.accent));
    p.circle_filled(
        pos2(x0 + track_w * frac, rect.center().y),
        if resp.dragged() || resp.hovered() {
            7.0
        } else {
            6.0
        },
        ui::c(theme.text),
    );
    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let mut next = min + ((pos.x - x0) / track_w).clamp(0.0, 1.0) * (max - min);
            if step > 0.0 {
                next = (next / step).round() * step;
            }
            next = next.clamp(min, max);
            if (next - *value).abs() > f32::EPSILON {
                *value = next;
                return true;
            }
        }
    }
    false
}

fn settings_row(
    p: &egui::Painter,
    area: Rect,
    y: f32,
    theme: &spline_core::theme::ThemeTokens,
    title: &str,
    desc: &str,
) -> (Rect, f32) {
    let has_desc = !desc.is_empty();
    let row_h = if has_desc { 62.0 } else { 42.5 };
    let row = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), row_h));
    ui::text_left(
        p,
        Rect::from_min_size(
            pos2(row.left() + 14.0, row.top() + 12.0),
            vec2(row.width() - 300.0, 17.5),
        ),
        title,
        fonts::medium(14.0),
        ui::c(theme.text),
    );
    if has_desc {
        ui::text_left(
            p,
            Rect::from_min_size(
                pos2(row.left() + 14.0, row.top() + 31.5),
                vec2(row.width() - 300.0, 17.5),
            ),
            desc,
            fonts::body(12.5),
            ui::c(theme.text_3),
        );
    }
    p.rect_filled(
        Rect::from_min_size(pos2(row.left(), row.bottom() - 1.0), vec2(row.width(), 1.0)),
        egui::CornerRadius::ZERO,
        ui::c(theme.border),
    );
    (row, row.bottom())
}

fn toggle_rect(row: Rect) -> Rect {
    Rect::from_min_size(
        pos2(row.right() - 46.0, row.center().y - 11.0),
        vec2(38.0, 22.0),
    )
}

/// 38x22 toggle with 18px thumb. Returns true when clicked.
fn toggle(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    rect: Rect,
    on: bool,
    theme: &spline_core::theme::ThemeTokens,
) -> bool {
    let resp = ui
        .interact(
            rect,
            egui::Id::new(("toggle", rect.left() as i32, rect.top() as i32)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let bg = if on {
        ui::c(theme.accent)
    } else if resp.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 26)
    };
    p.rect_filled(rect, ui::corner(11.0), bg);
    let thumb_x = if on {
        rect.right() - 2.0 - 18.0
    } else {
        rect.left() + 2.0
    };
    let thumb = Rect::from_min_size(pos2(thumb_x, rect.top() + 2.0), vec2(18.0, 18.0));
    p.circle_filled(
        thumb.center(),
        9.0,
        if on {
            ui::c(theme.btn_text)
        } else {
            Color32::WHITE
        },
    );
    resp.clicked()
}

/// Segmented control: pill background with active segment highlight.
fn segmented_options(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    rect: Rect,
    options: &[(&str, Option<&str>)],
    current: usize,
    theme: &spline_core::theme::ThemeTokens,
) -> Option<usize> {
    if options.is_empty() {
        return None;
    }
    let font = fonts::medium(13.0);
    let widths: Vec<f32> = options
        .iter()
        .map(|(label, icon)| {
            let tw = ui::text_width(ui, label, font.clone());
            24.0 + if icon.is_some() { 19.0 } else { 0.0 } + tw
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 6.0;
    let outer = Rect::from_min_size(pos2(rect.right() - total, rect.top()), vec2(total, 34.0));
    p.rect_filled(outer, ui::corner(12.0), ui::c(theme.fill));
    let inner = outer.shrink(3.0);
    let mut chosen = None;
    let mut ix = inner.left();
    for (i, (label, icon)) in options.iter().enumerate() {
        let w = widths[i];
        let r = Rect::from_min_size(pos2(ix, inner.top()), vec2(w, inner.height()));
        let active = i == current;
        if active {
            p.rect_filled(r, ui::corner(8.0), ui::c(theme.fill_hover));
        }
        let resp = ui
            .interact(
                r,
                egui::Id::new(("seg", outer.left() as i32, outer.top() as i32, i)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let col = if active || resp.hovered() {
            ui::c(theme.text)
        } else {
            ui::c(theme.text_2)
        };
        let tw = ui::text_width(ui, label, font.clone());
        let content_w = tw + if icon.is_some() { 19.0 } else { 0.0 };
        let start = r.center().x - content_w / 2.0;
        if let Some(glyph) = icon {
            ui::icon_center(
                p,
                Rect::from_min_size(pos2(start, r.top()), vec2(14.0, r.height())),
                glyph,
                14.0,
                col,
            );
            ui::text_left(
                p,
                Rect::from_min_size(pos2(start + 19.0, r.top()), vec2(tw + 2.0, r.height())),
                label,
                font.clone(),
                col,
            );
        } else {
            ui::text_center(p, r, label, font.clone(), col);
        }
        if resp.clicked() && i != current {
            chosen = Some(i);
        }
        ix += w;
    }
    chosen
}

fn format_combo_keys(combo: &str) -> String {
    let parts: Vec<String> = combo
        .split('+')
        .map(|p| match p {
            "Mod" => "Ctrl".to_string(),
            "Alt" => "Alt".to_string(),
            "Shift" => "Shift".to_string(),
            other => other.to_string(),
        })
        .collect();
    parts.join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_labels_round_trip() {
        assert_eq!(language_label("en"), "English");
        assert_eq!(language_label("de"), "Deutsch");
        assert_eq!(language_label("unknown"), "English");
    }
}
