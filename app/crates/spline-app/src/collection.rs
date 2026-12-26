//! Collection pages: playlist, album, and Liked Songs share the hero header,
//! action row, filter/sort tools, sticky header and track list.

use eframe::egui::{self, pos2, vec2, Color32, CursorIcon, Rect, Sense};
use spline_core::models::{Album, Playlist, Track, TrackDisc};
use spline_core::theme::ThemeMode;

use crate::app::{
    format_error_message, format_time, retry_button_enabled, retry_button_label, Snapshot,
    SplineApp,
};
use crate::backend_worker::is_loading_error;
use crate::fonts;
use crate::state::*;
use crate::ui;

#[derive(Clone, Debug)]
pub enum CollectionRef {
    Playlist(String),
    Album(String),
    Liked,
}

struct CollectionView {
    kind_label: &'static str,
    title: String,
    description: Option<String>,
    owner_line: String,
    meta_line: String,
    cover: String,
    uri: String,
    playlist: Option<Playlist>,
    album: Option<Album>,
    tracks: Vec<Track>,
    discs: Option<Vec<TrackDisc>>,
    editable: bool,
    is_liked_page: bool,
    track_count: u32,
    total_ms: u64,
}

impl SplineApp {
    fn resolve_collection(
        &self,
        snap: &Snapshot,
        which: &CollectionRef,
    ) -> Result<CollectionView, String> {
        match which {
            CollectionRef::Playlist(id) => {
                let res = snap
                    .playlist
                    .clone()
                    .unwrap_or_else(|| self.backend.playlist_get(id));
                match res {
                    Ok(d) => {
                        let p = d.playlist.clone();
                        let total = p
                            .duration_ms
                            .unwrap_or_else(|| d.track_list.iter().map(|t| t.duration_ms).sum());
                        Ok(CollectionView {
                            kind_label: if p.is_external == Some(true) {
                                "Public Playlist"
                            } else {
                                "Playlist"
                            },
                            title: p.name.clone(),
                            description: p.description.clone(),
                            owner_line: p.owner.name.clone(),
                            meta_line: {
                                let mut m = format!(
                                    "{} {} · {}",
                                    d.track_list.len(),
                                    if d.track_list.len() == 1 {
                                        "track"
                                    } else {
                                        "tracks"
                                    },
                                    format_min_sec(total)
                                );
                                if p.is_owned
                                    && p.is_public == Some(false)
                                    && !p.is_local_files.unwrap_or(false)
                                {
                                    m.push_str(" · Private");
                                }
                                m
                            },
                            cover: p.cover.clone(),
                            uri: p.uri.clone(),
                            playlist: Some(p),
                            album: None,
                            tracks: d.track_list,
                            discs: None,
                            editable: d.editable,
                            is_liked_page: false,
                            track_count: d.playlist.track_count,
                            total_ms: total,
                        })
                    }
                    Err(e) => Err(e),
                }
            }
            CollectionRef::Album(id) => match snap
                .album
                .clone()
                .unwrap_or_else(|| self.backend.get_album(id))
            {
                Ok(d) => {
                    let a = d.album.clone();
                    let total = a
                        .duration_ms
                        .unwrap_or_else(|| d.track_list.iter().map(|t| t.duration_ms).sum());
                    Ok(CollectionView {
                        kind_label: album_kind_label(&a.album_type),
                        title: a.name.clone(),
                        description: None,
                        owner_line: a
                            .artists
                            .iter()
                            .map(|x| x.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        meta_line: format!(
                            "{} · {} {} · {}",
                            a.year,
                            d.track_list.len(),
                            if d.track_list.len() == 1 {
                                "track"
                            } else {
                                "tracks"
                            },
                            format_min_sec(total)
                        ),
                        cover: a.cover.clone(),
                        uri: a.uri.clone(),
                        playlist: None,
                        album: Some(a),
                        tracks: d.track_list,
                        discs: d.discs,
                        editable: false,
                        is_liked_page: false,
                        track_count: d.album.track_count,
                        total_ms: total,
                    })
                }
                Err(e) => Err(e),
            },
            CollectionRef::Liked => match snap
                .liked
                .clone()
                .unwrap_or_else(|| self.backend.liked_details())
            {
                Ok(d) => {
                    let total = d
                        .playlist
                        .duration_ms
                        .unwrap_or_else(|| d.track_list.iter().map(|t| t.duration_ms).sum());
                    Ok(CollectionView {
                        kind_label: "Playlist",
                        title: "Liked Songs".into(),
                        description: Some(d.playlist.description.clone().unwrap_or_default())
                            .filter(|s| !s.is_empty()),
                        owner_line: d.playlist.owner.name.clone(),
                        meta_line: format!(
                            "{} {} · {}",
                            d.track_list.len(),
                            if d.track_list.len() == 1 {
                                "track"
                            } else {
                                "tracks"
                            },
                            format_min_sec(total)
                        ),
                        cover: String::new(),
                        uri: d.playlist.uri.clone(),
                        playlist: Some(d.playlist.clone()),
                        album: None,
                        tracks: d.track_list,
                        discs: None,
                        editable: false,
                        is_liked_page: true,
                        track_count: d.playlist.track_count,
                        total_ms: total,
                    })
                }
                Err(e) => Err(e),
            },
        }
    }

    #[allow(clippy::needless_late_init)]
    pub fn paint_collection(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        snap: &Snapshot,
        now: f64,
        which: CollectionRef,
    ) {
        let ctx = ui.ctx().clone();
        let loading = self.state_is("loading");
        if loading {
            self.paint_collection_skeleton(ui, painter, page, now);
            return;
        }
        let view = match self.resolve_collection(snap, &which) {
            Ok(v) => v,
            Err(e) => {
                if is_loading_error(&e) {
                    self.paint_collection_skeleton(ui, painter, page, now);
                } else {
                    self.paint_collection_error(ui, painter, page, &e);
                }
                return;
            }
        };

        // Scroll input.
        if ui.rect_contains_pointer(page) && self.context_menu.is_none() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel.abs() > 0.05 {
                self.collection_scroll.scroll_by(-wheel, now);
            }
        }
        self.collection_scroll.step_inertia(self.dt);
        let viewport = page;

        // Cover-tinted hero backdrop: 232 px layer derived from the cover art.
        let band_h = 232.0_f32.min(page.height() * 0.45);
        let top_band = Rect::from_min_size(page.min, vec2(page.width(), band_h));
        let tint_rgb = if view.is_liked_page {
            [0x31, 0x57, 0xff]
        } else {
            self.covers.average_color(&ctx, &view.cover).map_or_else(
                || {
                    let col = self.theme.accent;
                    [col.r, col.g, col.b]
                },
                |rgb| {
                    [
                        rgb[0].saturating_add(18),
                        rgb[1].saturating_add(18),
                        rgb[2].saturating_add(18),
                    ]
                },
            )
        };
        let tint_alpha = if self.theme_mode == ThemeMode::Light {
            0.26
        } else {
            0.44
        };
        let tint = Color32::from_rgba_unmultiplied(
            tint_rgb[0],
            tint_rgb[1],
            tint_rgb[2],
            (tint_alpha * 255.0) as u8,
        );
        ui::blend_rect(painter, top_band, 0.0, tint, ui::scale_alpha(tint, 0.0));

        let left = page.left() + 24.0;
        let right = page.right() - 24.0;
        let content_w = right - left;
        let off = self.collection_scroll.offset;
        let hero_top = page.top() + 24.0 - off;

        let p = &painter.with_clip_rect(viewport);

        // Cover 140x140 radius 6.
        let cover = Rect::from_min_size(pos2(left, hero_top), vec2(140.0, 140.0));
        let cover_resp = ui.interact(cover, egui::Id::new("col-cover"), Sense::click());
        let hero_cover_url = if view.is_liked_page {
            crate::assets::likes_cover()
        } else {
            view.cover.clone()
        };
        if let Some(tex) = self.covers.get(&ctx, &hero_cover_url) {
            ui::paint_cover_tex(p, cover, 6.0, &tex);
        } else {
            p.rect_filled(cover, ui::corner(6.0), ui::c(self.theme.elevated));
            ui::icon_center(
                p,
                cover,
                if view.is_liked_page {
                    egui_phosphor::regular::HEART
                } else {
                    egui_phosphor::regular::MUSIC_NOTES
                },
                36.0,
                ui::c(self.theme.text_3),
            );
        }
        if view.editable && cover_resp.hovered() {
            p.rect_filled(cover, ui::corner(6.0), ui::black(122));
            ui::icon_center(
                p,
                cover,
                egui_phosphor::regular::PENCIL_SIMPLE,
                24.0,
                ui::white(240),
            );
            self.tip(ui, "Edit details", cover);
        }
        if view.editable && cover_resp.clicked() {
            if let Some(pl) = &view.playlist {
                self.apply_action(Action::OpenDialog(DialogKind::EditPlaylist {
                    id: pl.id.clone(),
                }));
            }
        }

        // Hero text.
        let text_x = cover.right() + 20.0;
        let text_w = (right - text_x).max(120.0);
        let _editing = self.collection_edit.is_some();
        if let Some((edit_name, edit_desc)) = self.collection_edit.as_mut() {
            // Inline edit mode for owned playlists.
            let name_rect =
                Rect::from_min_size(pos2(text_x, hero_top + 2.0), vec2(text_w.min(560.0), 40.0));
            let name_input_rect = name_rect.shrink2(vec2(12.0, 0.0));
            ui.put(
                name_input_rect,
                ui::singleline_input(
                    edit_name,
                    egui::Id::new("col-edit-name"),
                    fonts::body(20.0),
                    ui::c(self.theme.text),
                )
                .desired_width(name_input_rect.width()),
            );
            if self.collection_edit_focus {
                ui.memory_mut(|m| m.request_focus(egui::Id::new("col-edit-name")));
                self.collection_edit_focus = false;
            }
            let desc_rect =
                Rect::from_min_size(pos2(text_x, hero_top + 50.0), vec2(text_w.min(560.0), 30.0));
            p.rect_filled(desc_rect, ui::corner(8.0), ui::c(self.theme.fill));
            let desc_input_rect = desc_rect.shrink2(vec2(8.0, 2.0));
            ui.put(
                desc_input_rect,
                ui::singleline_input(
                    edit_desc,
                    egui::Id::new("col-edit-desc"),
                    fonts::body(13.0),
                    ui::c(self.theme.text),
                )
                .hint_text(
                    egui::RichText::new("Add an optional description")
                        .color(ui::c(self.theme.text_3))
                        .font(fonts::body(13.0)),
                )
                .desired_width(desc_input_rect.width()),
            );
            let btn_y = hero_top + 88.0;
            let save = Rect::from_min_size(pos2(text_x, btn_y), vec2(76.0, 32.0));
            let cancel = Rect::from_min_size(pos2(text_x + 84.0, btn_y), vec2(84.0, 32.0));
            let sresp = ui.interact(save, egui::Id::new("col-edit-save"), Sense::click());
            let cresp = ui.interact(cancel, egui::Id::new("col-edit-cancel"), Sense::click());
            p.rect_filled(save, ui::corner(8.0), ui::c(self.theme.accent));
            ui::text_center(
                p,
                save,
                "Save",
                fonts::body(13.0),
                ui::c(self.theme.btn_text),
            );
            p.rect_filled(cancel, ui::corner(8.0), ui::c(self.theme.fill));
            ui::text_center(
                p,
                cancel,
                "Cancel",
                fonts::body(13.0),
                ui::c(self.theme.text),
            );
            let valid = self
                .collection_edit
                .as_ref()
                .is_some_and(|(n, _)| !n.trim().is_empty());
            if sresp.clicked() && valid {
                if let (Some((name, desc)), Some(pl)) =
                    (self.collection_edit.clone(), view.playlist.clone())
                {
                    let patch = spline_core::models::PlaylistPatch {
                        name: Some(name.trim().to_string()),
                        description: Some(desc.trim().to_string()),
                    };
                    match self.backend.playlist_update_details(&pl.id, patch) {
                        Ok(()) => {
                            self.collection_edit = None;
                            self.invalidate_snapshot();
                            self.push_toast("Playlist updated", name.trim(), None, None);
                        }
                        Err(e) => self.push_toast("Could not save playlist", e, None, None),
                    }
                }
            }
            if cresp.clicked() {
                self.collection_edit = None;
            }
        } else {
            // Title (48px bold, line-height 1.05) and subtitle/meta stack.
            let title_y = hero_top + 34.0;
            let title_hit = ui.interact(
                Rect::from_min_size(pos2(text_x, title_y), vec2(text_w, 54.0)),
                egui::Id::new("col-title"),
                Sense::click(),
            );
            let title_clip = p.with_clip_rect(Rect::from_min_size(
                pos2(text_x, title_y),
                vec2(text_w, 58.0),
            ));
            ui::text_left(
                &title_clip,
                Rect::from_min_size(pos2(text_x, title_y), vec2(text_w, 52.0)),
                &view.title,
                fonts::bold(48.0),
                ui::c(self.theme.text),
            );
            let sub_y = title_y + 56.0;
            ui::text_left(
                p,
                Rect::from_min_size(pos2(text_x, sub_y), vec2(text_w, 24.0)),
                &view.owner_line,
                fonts::body(18.0),
                ui::c(self.theme.text_2),
            );
            ui::text_left(
                p,
                Rect::from_min_size(pos2(text_x, sub_y + 32.0), vec2(text_w, 18.0)),
                &view.meta_line,
                fonts::body(14.0),
                ui::c(self.theme.text_2),
            );
            if view.editable && title_hit.clicked() {
                self.collection_edit = Some((
                    view.title.clone(),
                    view.description.clone().unwrap_or_default(),
                ));
                self.collection_edit_focus = true;
            }
            if view.editable && title_hit.hovered() {
                self.tip(ui, "Click to edit", title_hit.rect);
            }
        }

        // Action row: left Play all + Shuffle, right search, Add to queue, Sort, Save, More.
        let actions_y = hero_top + 140.0 + 16.0;
        let is_playing_ctx = snap
            .player
            .context
            .as_ref()
            .is_some_and(|c| c.uri == view.uri)
            && !snap.player.paused;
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

        // Play all button (accent, pad 0 22, icon 16 + gap 7 + label 14).
        let play_label = crate::i18n::t(&self.settings.language, "Play all");
        let play_tw = ui::text_width(ui, play_label, fonts::body(14.0));
        let play_w = play_tw + 67.0;
        let play_rect = Rect::from_min_size(pos2(left, actions_y), vec2(play_w, 32.0));
        let play_resp = ui
            .interact(play_rect, egui::Id::new("col-play"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let play_bg = if play_resp.hovered() {
            ui::c(self.theme.accent).gamma_multiply(0.92)
        } else {
            ui::c(self.theme.accent)
        };
        p.rect_filled(play_rect, ui::corner(9.0), play_bg);
        ui::icon_fill(
            p,
            Rect::from_min_size(
                pos2(play_rect.left() + 22.0, play_rect.top()),
                vec2(16.0, 32.0),
            ),
            egui_phosphor::fill::PLAY,
            16.0,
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
            let uri = view.uri.clone();
            self.play_context(&uri, Some(&uri));
        }

        // Shuffle icon button 52x32.
        let shuffle_rect =
            Rect::from_min_size(pos2(play_rect.right() + 8.0, actions_y), vec2(52.0, 32.0));
        let shuffle_resp = ui
            .interact(shuffle_rect, egui::Id::new("col-shuffle"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            shuffle_rect,
            ui::corner(9.0),
            if shuffle_resp.hovered() {
                glass_hover
            } else {
                glass_bg
            },
        );
        ui::icon_center(
            p,
            shuffle_rect,
            egui_phosphor::regular::SHUFFLE,
            18.0,
            if snap.player.shuffle {
                ui::c(self.theme.accent_text)
            } else {
                ui::c(self.theme.text)
            },
        );
        if shuffle_resp.hovered() {
            self.tip(ui, "Shuffle", shuffle_rect);
        }
        if shuffle_resp.clicked() {
            if !snap.player.shuffle {
                let r = self.backend.set_shuffle(true);
                let _ = self.act(r, "Could not change shuffle");
            }
            let uri = view.uri.clone();
            self.play_context(&uri, Some(&uri));
        }

        // Right group: search, Add to queue, Sort, Save, More, gap 12.
        let mut rx = right;
        // More options (52x32).
        let more_rect = Rect::from_min_size(pos2(rx - 52.0, actions_y), vec2(52.0, 32.0));
        let more_resp = ui
            .interact(more_rect, egui::Id::new("col-more"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        p.rect_filled(
            more_rect,
            ui::corner(9.0),
            if more_resp.hovered() {
                glass_hover
            } else {
                glass_bg
            },
        );
        ui::icon_center(
            p,
            more_rect,
            egui_phosphor::regular::DOTS_THREE_VERTICAL,
            20.0,
            ui::c(self.theme.text),
        );
        if more_resp.hovered() {
            self.tip(ui, "More", more_rect);
        }
        if more_resp.clicked() {
            let items = if let Some(pl) = &view.playlist {
                self.playlist_menu(pl)
            } else if let Some(al) = &view.album {
                self.album_menu(al)
            } else {
                vec![]
            };
            self.open_context_menu(
                pos2(more_rect.right() - 210.0, more_rect.bottom() + 4.0),
                items,
                now,
            );
        }
        rx -= 52.0 + 12.0;

        // Save to library (album or non-editable, non-liked playlist).
        let album_saved = view.album.as_ref().map(|a| self.backend.is_saved(&a.uri));
        let playlist_saved = view.playlist.as_ref().and_then(|pl| {
            if !view.editable && !view.is_liked_page && pl.is_liked != Some(true) {
                Some(self.backend.is_saved(&pl.uri))
            } else {
                None
            }
        });
        let show_save = album_saved.is_some() || playlist_saved.is_some();
        if show_save {
            let saved = album_saved.or(playlist_saved).unwrap_or(false);
            let save_rect = Rect::from_min_size(pos2(rx - 52.0, actions_y), vec2(52.0, 32.0));
            let sresp = ui
                .interact(save_rect, egui::Id::new("col-save"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                save_rect,
                ui::corner(9.0),
                if sresp.hovered() {
                    glass_hover
                } else {
                    glass_bg
                },
            );
            if saved {
                ui::icon_fill(
                    p,
                    save_rect,
                    egui_phosphor::fill::BOOKMARK_SIMPLE,
                    18.0,
                    ui::c(self.theme.accent_text),
                );
            } else {
                ui::icon_center(
                    p,
                    save_rect,
                    egui_phosphor::regular::BOOKMARK_SIMPLE,
                    18.0,
                    ui::c(self.theme.text),
                );
            }
            if sresp.hovered() {
                self.tip(
                    ui,
                    if saved {
                        "Remove from library"
                    } else {
                        "Save to library"
                    },
                    save_rect,
                );
            }
            if sresp.clicked() {
                if let Some(al) = view.album.clone() {
                    if saved {
                        self.apply_action(Action::RemoveAlbum(al));
                    } else {
                        self.apply_action(Action::SaveAlbum(al));
                    }
                } else if let Some(pl) = view.playlist.clone() {
                    self.apply_action(Action::SavePlaylist(pl.id, !saved));
                }
            }
            rx -= 52.0 + 12.0;
        }

        // Sort icon button (52x32).
        {
            let sort_rect = Rect::from_min_size(pos2(rx - 52.0, actions_y), vec2(52.0, 32.0));
            let resp = ui
                .interact(sort_rect, egui::Id::new("col-sort"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                sort_rect,
                ui::corner(9.0),
                if resp.hovered() {
                    glass_hover
                } else {
                    glass_bg
                },
            );
            ui::icon_center(
                p,
                sort_rect,
                egui_phosphor::regular::SORT_ASCENDING,
                18.0,
                ui::c(self.theme.text),
            );
            if resp.hovered() {
                self.tip(ui, "Sort", sort_rect);
            }
            if resp.clicked() {
                let items: Vec<MenuItem> = SortMode::ALL
                    .iter()
                    .map(|m| {
                        MenuItem::new(
                            m.label(),
                            m.label(),
                            if self.collection_sort == *m {
                                egui_phosphor::regular::CHECK
                            } else {
                                egui_phosphor::regular::SORT_ASCENDING
                            },
                            Action::SetSort {
                                library: false,
                                mode: *m,
                            },
                        )
                    })
                    .collect();
                self.open_context_menu(
                    pos2(sort_rect.right() - 190.0, sort_rect.bottom() + 4.0),
                    items,
                    now,
                );
            }
            rx -= 52.0 + 12.0;
        }

        // Add to queue (pad 0 22, plus 16 gap 7, label 14).
        {
            let label = crate::i18n::t(&self.settings.language, "Add to queue");
            let tw = ui::text_width(ui, label, fonts::body(14.0));
            let w = tw + 67.0;
            let rect = Rect::from_min_size(pos2(rx - w, actions_y), vec2(w, 32.0));
            let resp = ui
                .interact(rect, egui::Id::new("col-add-queue"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            p.rect_filled(
                rect,
                ui::corner(9.0),
                if resp.hovered() {
                    glass_hover
                } else {
                    glass_bg
                },
            );
            ui::icon_center(
                p,
                Rect::from_min_size(pos2(rect.left() + 22.0, rect.top()), vec2(16.0, 32.0)),
                egui_phosphor::regular::PLUS,
                16.0,
                ui::c(self.theme.text),
            );
            ui::text_left(
                p,
                Rect::from_min_size(pos2(rect.left() + 45.0, rect.top()), vec2(tw + 4.0, 32.0)),
                label,
                fonts::body(14.0),
                ui::c(self.theme.text),
            );
            if resp.hovered() {
                self.tip(ui, "Add to queue", rect);
            }
            if resp.clicked() {
                let tracks = view.tracks.clone();
                self.apply_action(Action::AddQueueTracks(tracks));
            }
            rx -= w + 12.0;
        }

        // Search in playlist/album field 220x32 (pad 0 10, icon 16, gap 8).
        if rx - left > 300.0 {
            let w = 220.0_f32.min(rx - left - 120.0);
            let rect = Rect::from_min_size(pos2(rx - w, actions_y), vec2(w, 32.0));
            p.rect_filled(rect, ui::corner(9.0), glass_bg);
            ui::icon_center(
                p,
                Rect::from_min_size(pos2(rect.left() + 10.0, rect.top()), vec2(16.0, 32.0)),
                egui_phosphor::regular::MAGNIFYING_GLASS,
                16.0,
                ui::c(self.theme.text_2),
            );
            let active = !self.collection_query.trim().is_empty();
            let mut input_right = rect.right() - 10.0;
            if active {
                let clear = Rect::from_center_size(
                    pos2(rect.right() - 18.0, rect.center().y),
                    vec2(24.0, 24.0),
                );
                let cresp = ui.interact(clear, egui::Id::new("col-search-clear"), Sense::click());
                ui::icon_center(
                    p,
                    clear,
                    egui_phosphor::regular::X,
                    15.0,
                    if cresp.hovered() {
                        ui::c(self.theme.text)
                    } else {
                        ui::c(self.theme.text_3)
                    },
                );
                if cresp.clicked() {
                    self.collection_query.clear();
                }
                let total = view.tracks.len();
                let matching = if active {
                    filter_tracks(
                        &view.tracks,
                        &TrackListQuery {
                            query: self.collection_query.clone(),
                            sort: SortMode::Default,
                        },
                    )
                    .len()
                } else {
                    total
                };
                let count_text = format!("{matching}/{total}");
                let count_w = ui::text_width(ui, &count_text, fonts::body(12.0));
                ui::text_right(
                    p,
                    Rect::from_min_size(
                        pos2(clear.left() - count_w - 4.0, rect.top()),
                        vec2(count_w + 2.0, 32.0),
                    ),
                    &count_text,
                    fonts::body(12.0),
                    ui::c(self.theme.text_3),
                );
                input_right = clear.left() - count_w - 8.0;
            }
            let input_rect = Rect::from_min_max(
                pos2(rect.left() + 34.0, rect.top() + 2.0),
                pos2(input_right.max(rect.left() + 60.0), rect.bottom() - 2.0),
            );
            let placeholder = if view.album.is_some() {
                crate::i18n::t(&self.settings.language, "Search in album")
            } else {
                crate::i18n::t(&self.settings.language, "Search in playlist")
            };
            ui.put(
                input_rect,
                ui::singleline_input(
                    &mut self.collection_query,
                    egui::Id::new("col-search"),
                    fonts::body(14.0),
                    ui::c(self.theme.text),
                )
                .hint_text(
                    egui::RichText::new(placeholder)
                        .color(ui::c(self.theme.text_2))
                        .font(fonts::body(14.0)),
                )
                .desired_width(input_rect.width()),
            );
        }

        // Track list.
        let query = TrackListQuery {
            query: self.collection_query.clone(),
            sort: self.collection_sort,
        };
        let filtered = filter_tracks(&view.tracks, &query);
        let discs_present = view.discs.as_ref().is_some_and(|d| !d.is_empty());
        let mut list_top = actions_y + 32.0 + 20.0;
        if self.collection_edit.is_some() {
            list_top += 40.0;
        }
        let panel_left = left;
        let panel_w = content_w;
        let is_album_page = view.album.is_some();
        let row_h = if is_album_page { 56.0 } else { 64.0 };
        let rows_h = if discs_present {
            let total_tracks: usize = view
                .discs
                .as_ref()
                .map_or(0, |d| d.iter().map(|x| x.tracks.len()).sum());
            total_tracks as f32 * row_h
        } else {
            filtered.len() as f32 * row_h
        };
        let list_h = rows_h + 8.0;
        let panel =
            Rect::from_min_size(pos2(panel_left, list_top), vec2(panel_w, list_h.max(80.0)));
        let content_bottom = panel.bottom() + 24.0;
        let rec_reserve = if view.playlist.is_some() && !view.is_liked_page {
            38.0 + 5.0 * 52.0 + 24.0
        } else {
            0.0
        };
        self.collection_scroll.max = (content_bottom + rec_reserve + off - page.bottom()).max(0.0);
        self.collection_scroll.offset = self
            .collection_scroll
            .offset
            .clamp(0.0, self.collection_scroll.max);
        let p = &painter.with_clip_rect(viewport);

        p.rect_filled(panel, ui::corner(14.0), ui::c(self.theme.fill_subtle));

        let mut row_y = panel.top() + 4.0;

        // Build a unified row list with original indices for actions.
        let row_list: Vec<TrackRow> = if discs_present {
            let mut out = Vec::new();
            if let Some(discs) = &view.discs {
                let mut idx = 0usize;
                for disc in discs {
                    let mut first = true;
                    for t in &disc.tracks {
                        out.push(TrackRow {
                            track: t.clone(),
                            orig_index: idx,
                            display_index: idx + 1,
                            disc_header: if first {
                                Some(disc.title.clone())
                            } else {
                                None
                            },
                        });
                        idx += 1;
                        first = false;
                    }
                }
            }
            out
        } else {
            filtered
                .iter()
                .enumerate()
                .map(|(di, (orig, t))| TrackRow {
                    track: t.clone(),
                    orig_index: *orig,
                    display_index: di + 1,
                    disc_header: None,
                })
                .collect()
        };

        // Empty search result inside the panel.
        if !discs_present && filtered.is_empty() {
            let center = pos2(panel.center().x, panel.top() + 73.0);
            ui::icon_center(
                p,
                Rect::from_center_size(pos2(center.x, center.y - 18.0), vec2(32.0, 32.0)),
                egui_phosphor::regular::MAGNIFYING_GLASS,
                24.0,
                ui::c(self.theme.text_3),
            );
            ui::text_center(
                p,
                Rect::from_center_size(pos2(center.x, center.y + 18.0), vec2(400.0, 24.0)),
                "No tracks match your search",
                fonts::semibold(17.0),
                ui::c(self.theme.text),
            );
            let clear = Rect::from_center_size(pos2(center.x, center.y + 52.0), vec2(112.0, 34.0));
            let cresp = ui.interact(clear, egui::Id::new("col-empty-clear"), Sense::click());
            p.rect_filled(clear, ui::corner(8.0), ui::c(self.theme.fill));
            ui::text_center(
                p,
                clear,
                "Clear search",
                fonts::body(13.0),
                ui::c(self.theme.text),
            );
            if cresp.clicked() {
                self.collection_query.clear();
            }
            return;
        }

        for row_data in &row_list {
            if let Some(disc_title) = &row_data.disc_header {
                if row_y + 28.0 > viewport.top() - 20.0 && row_y < viewport.bottom() + 20.0 {
                    ui::text_left(
                        p,
                        Rect::from_min_size(
                            pos2(panel.left() + 20.0, row_y + 4.0),
                            vec2(panel.width() - 40.0, 24.0),
                        ),
                        disc_title,
                        fonts::body(11.5),
                        ui::c(self.theme.text_3),
                    );
                }
                row_y += 24.0;
            }
            if row_y + row_h < viewport.top() - 8.0 || row_y > viewport.bottom() + 8.0 {
                row_y += row_h;
                continue;
            }
            let row = Rect::from_min_size(
                pos2(panel.left() + 4.0, row_y),
                vec2(panel.width() - 8.0, row_h),
            );
            let row_id = egui::Id::new(("col-track", &row_data.track.uri, row_data.display_index));
            let resp = ui
                .interact(row, row_id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.hovered() {
                let bg = if support_alias_light(self.theme_mode) {
                    ui::black(15)
                } else {
                    ui::white(20)
                };
                p.rect_filled(row, ui::corner(8.0), bg);
            }
            // Album rows: 48 px number box, no cover. Playlist rows: 48 px cover.
            let art_top = row.top() + (row_h - 48.0) / 2.0;
            let text_x;
            if is_album_page {
                let num_rect =
                    Rect::from_min_size(pos2(row.left() + 8.0, art_top), vec2(48.0, 48.0));
                ui::text_center(
                    p,
                    num_rect,
                    &format!("{}", row_data.display_index),
                    fonts::body(16.0),
                    ui::c(self.theme.text_3),
                );
                text_x = num_rect.right() + 16.0;
            } else {
                let art = Rect::from_min_size(pos2(row.left() + 8.0, art_top), vec2(48.0, 48.0));
                if let Some(tex) = self.covers.get(&ctx, &row_data.track.cover) {
                    ui::paint_cover_tex(p, art, 8.0, &tex);
                } else {
                    p.rect_filled(art, ui::corner(8.0), ui::c(self.theme.panel));
                }
                text_x = art.right() + 16.0;
            }
            // Text: title 16/1.2 and sub 15/1.2, 2px apart, centered in row.
            let duration_right = row.right() - 92.0;
            let text_right = duration_right - 12.0;
            let main_h = 19.2 + 2.0 + 18.0;
            let main_top = row.top() + (row_h - main_h) / 2.0;
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(text_x, main_top),
                    vec2((text_right - text_x).max(60.0), 20.0),
                ),
                &row_data.track.name,
                fonts::body(16.0),
                ui::c(self.theme.text),
            );
            let mut sub_x = text_x;
            if row_data.track.explicit {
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
                    vec2((text_right - sub_x).max(40.0), 18.0),
                ),
                &row_data
                    .track
                    .artists
                    .iter()
                    .map(|a| a.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                fonts::body(15.0),
                ui::c(self.theme.text_2),
            );
            // Duration.
            ui::text_right(
                p,
                Rect::from_min_size(pos2(duration_right, row.top()), vec2(48.0, row_h)),
                &format_time(row_data.track.duration_ms),
                fonts::body(14.0),
                ui::c(self.theme.text_3),
            );
            // More.
            let more =
                Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), vec2(28.0, 28.0));
            let mresp = ui.interact(
                more,
                egui::Id::new(("col-more-row", &row_data.track.uri, row_data.display_index)),
                Sense::click(),
            );
            ui::icon_center(
                p,
                more,
                egui_phosphor::regular::DOTS_THREE_VERTICAL,
                20.0,
                if mresp.hovered() {
                    ui::c(self.theme.text)
                } else {
                    ui::c(self.theme.text_3)
                },
            );
            if mresp.clicked() {
                let menu = self.collection_row_menu(&view, row_data);
                self.open_context_menu(pos2(more.left(), more.bottom() + 2.0), menu, now);
            }
            if resp.secondary_clicked() {
                let pos = resp.interact_pointer_pos().unwrap_or(row.center());
                let menu = self.collection_row_menu(&view, row_data);
                self.open_context_menu(pos, menu, now);
            }
            if resp.clicked() || (resp.double_clicked()) {
                let ctx_uri = if view.uri.is_empty() {
                    None
                } else {
                    Some(view.uri.clone())
                };
                if resp.double_clicked() && self.settings.double_click == DoubleClickAction::Like {
                    self.apply_action(Action::ToggleLikeTrack(row_data.track.clone()));
                } else {
                    self.play_context(&row_data.track.uri, ctx_uri.as_deref());
                }
            }
            row_y += row_h;
        }

        // Playlist recommendations shelf.
        let mut rec_bottom = panel.bottom() + 24.0;
        if let Some(pl) = &view.playlist {
            let is_radio = self
                .radio_details
                .as_ref()
                .is_some_and(|r| r.playlist.id == pl.id || r.playlist.uri == pl.uri);
            if !view.is_liked_page && !is_radio {
                let key_prefix = format!("{}|", pl.id);
                let has_key = self.recommendations_key.starts_with(&key_prefix);
                let rec = if has_key {
                    self.recommendations_cache.clone()
                } else {
                    None
                };
                let rec_top = panel.bottom() + 28.0;
                ui::text_left(
                    p,
                    Rect::from_min_size(pos2(left, rec_top), vec2(content_w, 30.0)),
                    "Recommended",
                    fonts::medium(22.0),
                    ui::c(self.theme.text),
                );
                let mut ry = rec_top + 38.0;
                match rec {
                    None => {
                        ui::text_left(
                            p,
                            Rect::from_min_size(pos2(left, ry), vec2(content_w, 20.0)),
                            "Loading recommendations…",
                            fonts::body(12.5),
                            ui::c(self.theme.text_3),
                        );
                        ry += 28.0;
                    }
                    Some(Err(err)) => {
                        let rate_hold = self.backend.rate_limit_hold();
                        let remaining = self.backend.rate_limit_remaining_secs();
                        let display = format_error_message(&err, rate_hold, remaining);
                        let retry_label = retry_button_label("Try again", rate_hold, remaining);
                        let retry_enabled = retry_button_enabled(rate_hold, remaining);
                        let rw = (ui::text_width(ui, &retry_label, fonts::body(12.0)) + 24.0)
                            .clamp(96.0, 180.0);
                        ui::text_left(
                            p,
                            Rect::from_min_size(
                                pos2(left, ry),
                                vec2((content_w - rw - 12.0).max(80.0), 20.0),
                            ),
                            &format!("Could not load recommendations: {display}"),
                            fonts::body(12.5),
                            ui::c(self.theme.text_3),
                        );
                        let retry = Rect::from_min_size(pos2(right - rw, ry - 4.0), vec2(rw, 28.0));
                        let rresp = ui.interact(
                            retry,
                            egui::Id::new("col-recs-retry"),
                            if retry_enabled {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        p.rect_filled(retry, ui::corner(7.0), ui::c(self.theme.fill));
                        ui::text_center(
                            p,
                            retry,
                            &retry_label,
                            fonts::body(12.0),
                            if retry_enabled {
                                ui::c(self.theme.text)
                            } else {
                                ui::c(self.theme.text_3)
                            },
                        );
                        if rresp.clicked() && retry_enabled {
                            self.apply_action(Action::Retry);
                        }
                        ry += 32.0;
                    }
                    Some(Ok(tracks)) => {
                        if tracks.is_empty() {
                            ui::text_left(
                                p,
                                Rect::from_min_size(pos2(left, ry), vec2(content_w, 20.0)),
                                "No recommendations for this playlist yet.",
                                fonts::body(12.5),
                                ui::c(self.theme.text_3),
                            );
                            ry += 28.0;
                        } else {
                            let rec_panel = Rect::from_min_size(
                                pos2(left, ry - 4.0),
                                vec2(content_w, tracks.len().min(5) as f32 * 52.0 + 8.0),
                            );
                            p.rect_filled(
                                rec_panel,
                                ui::corner(12.0),
                                ui::c(self.theme.fill_subtle),
                            );
                            let mut rrow_y = rec_panel.top() + 4.0;
                            let playlist_ctx = pl.uri.clone();
                            for (ri, track) in tracks.iter().take(5).enumerate() {
                                let rrow = Rect::from_min_size(
                                    pos2(rec_panel.left() + 4.0, rrow_y),
                                    vec2(rec_panel.width() - 8.0, 52.0),
                                );
                                let resp = ui
                                    .interact(
                                        rrow,
                                        egui::Id::new(("col-rec", ri, &track.uri)),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                if resp.hovered() {
                                    let bg = if support_alias_light(self.theme_mode) {
                                        ui::black(15)
                                    } else {
                                        ui::white(20)
                                    };
                                    p.rect_filled(rrow, ui::corner(8.0), bg);
                                }
                                let art = Rect::from_min_size(
                                    pos2(rrow.left() + 6.0, rrow.center().y - 20.0),
                                    vec2(40.0, 40.0),
                                );
                                if let Some(tex) = self.covers.get(&ctx, &track.cover) {
                                    ui::paint_cover_tex(p, art, 6.0, &tex);
                                } else {
                                    p.rect_filled(art, ui::corner(6.0), ui::c(self.theme.panel));
                                }
                                let tx = art.right() + 12.0;
                                ui::text_left(
                                    p,
                                    Rect::from_min_size(
                                        pos2(tx, rrow.top() + 8.0),
                                        vec2(rrow.width() - 300.0, 18.0),
                                    ),
                                    &track.name,
                                    fonts::body(14.0),
                                    ui::c(self.theme.text),
                                );
                                ui::text_left(
                                    p,
                                    Rect::from_min_size(
                                        pos2(tx, rrow.top() + 27.0),
                                        vec2(rrow.width() - 300.0, 16.0),
                                    ),
                                    &track
                                        .artists
                                        .iter()
                                        .map(|a| a.name.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", "),
                                    fonts::body(12.5),
                                    ui::c(self.theme.text_2),
                                );
                                // Add to playlist button.
                                let add_btn = Rect::from_min_size(
                                    pos2(rrow.right() - 228.0, rrow.center().y - 15.0),
                                    vec2(112.0, 30.0),
                                );
                                let aresp = ui
                                    .interact(
                                        add_btn,
                                        egui::Id::new(("col-rec-add", ri, &track.uri)),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                p.rect_filled(
                                    add_btn,
                                    ui::corner(7.0),
                                    if aresp.hovered() {
                                        ui::c(self.theme.fill_hover)
                                    } else {
                                        ui::c(self.theme.fill)
                                    },
                                );
                                ui::icon_center(
                                    p,
                                    Rect::from_min_size(
                                        pos2(add_btn.left() + 8.0, add_btn.top()),
                                        vec2(14.0, 30.0),
                                    ),
                                    egui_phosphor::regular::PLUS,
                                    12.0,
                                    ui::c(self.theme.text),
                                );
                                ui::text_left(
                                    p,
                                    Rect::from_min_size(
                                        pos2(add_btn.left() + 24.0, add_btn.top()),
                                        vec2(84.0, 30.0),
                                    ),
                                    "Add to playlist",
                                    fonts::body(11.5),
                                    ui::c(self.theme.text),
                                );
                                if aresp.clicked() {
                                    self.apply_action(Action::OpenDialog(
                                        DialogKind::AddToPlaylist {
                                            tracks: vec![track.clone()],
                                        },
                                    ));
                                }
                                // Add to queue button.
                                let queue_btn = Rect::from_center_size(
                                    pos2(rrow.right() - 92.0, rrow.center().y),
                                    vec2(28.0, 28.0),
                                );
                                let qresp = ui
                                    .interact(
                                        queue_btn,
                                        egui::Id::new(("col-rec-queue", ri, &track.uri)),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                if qresp.hovered() {
                                    p.rect_filled(
                                        queue_btn,
                                        ui::corner(6.0),
                                        ui::c(self.theme.fill),
                                    );
                                }
                                ui::icon_center(
                                    p,
                                    queue_btn,
                                    egui_phosphor::regular::QUEUE,
                                    16.0,
                                    if qresp.hovered() {
                                        ui::c(self.theme.text)
                                    } else {
                                        ui::c(self.theme.text_2)
                                    },
                                );
                                if qresp.clicked() {
                                    self.apply_action(Action::AddQueueEnd(track.clone()));
                                }
                                let more_btn = Rect::from_center_size(
                                    pos2(rrow.right() - 22.0, rrow.center().y),
                                    vec2(28.0, 28.0),
                                );
                                let mresp = ui.interact(
                                    more_btn,
                                    egui::Id::new(("col-rec-more", ri, &track.uri)),
                                    Sense::click(),
                                );
                                ui::icon_center(
                                    p,
                                    more_btn,
                                    egui_phosphor::regular::DOTS_THREE_VERTICAL,
                                    18.0,
                                    if mresp.hovered() {
                                        ui::c(self.theme.text)
                                    } else {
                                        ui::c(self.theme.text_3)
                                    },
                                );
                                if mresp.clicked() {
                                    let menu = self.track_menu(track, "recommended", None);
                                    self.open_context_menu(
                                        pos2(more_btn.left(), more_btn.bottom() + 2.0),
                                        menu,
                                        now,
                                    );
                                }
                                if resp.clicked() {
                                    self.play_context(&track.uri, Some(&playlist_ctx));
                                }
                                if resp.secondary_clicked() {
                                    let menu = self.track_menu(track, "recommended", None);
                                    let pos = resp.interact_pointer_pos().unwrap_or(rrow.center());
                                    self.open_context_menu(pos, menu, now);
                                }
                                rrow_y += 52.0;
                            }
                            ry = rec_panel.bottom() + 12.0;
                        }
                    }
                }
                rec_bottom = ry.max(panel.bottom() + 24.0);
                self.collection_scroll.max = (rec_bottom + off - page.bottom()).max(0.0);
                self.collection_scroll.offset = self
                    .collection_scroll
                    .offset
                    .clamp(0.0, self.collection_scroll.max);
            }
        }
        let _ = rec_bottom;

        // Sticky compact header when scrolled, fading in over 40 px.
        if self.collection_scroll.offset > 170.0 {
            let sticky_t = ((self.collection_scroll.offset - 170.0) / 40.0).clamp(0.0, 1.0);
            let sticky_alpha = ui::ease_out_calm(sticky_t);
            let sticky = Rect::from_min_size(page.min, vec2(page.width(), 56.0));
            p.rect_filled(
                sticky,
                egui::CornerRadius::ZERO,
                ui::scale_alpha(ui::c(self.theme.panel), sticky_alpha),
            );
            p.rect_filled(
                Rect::from_min_size(
                    pos2(sticky.left(), sticky.bottom() - 1.0),
                    vec2(sticky.width(), 1.0),
                ),
                egui::CornerRadius::ZERO,
                ui::c(self.theme.border),
            );
            let sart = Rect::from_min_size(
                pos2(sticky.left() + 24.0, sticky.top() + 8.0),
                vec2(40.0, 40.0),
            );
            let sticky_url = if view.is_liked_page {
                crate::assets::likes_cover()
            } else {
                view.cover.clone()
            };
            if let Some(tex) = self.covers.get(&ctx, &sticky_url) {
                ui::paint_cover_tex(p, sart, 6.0, &tex);
            } else if view.is_liked_page {
                p.rect_filled(sart, ui::corner(6.0), ui::c(self.theme.accent));
                ui::icon_fill(p, sart, egui_phosphor::fill::HEART, 18.0, ui::white(240));
            }
            ui::text_left(
                p,
                Rect::from_min_size(
                    pos2(sart.right() + 12.0, sticky.top()),
                    vec2(sticky.width() - 220.0, 56.0),
                ),
                &view.title,
                fonts::medium(14.0),
                ui::c(self.theme.text),
            );
            let play = Rect::from_center_size(
                pos2(sticky.right() - 42.0, sticky.center().y),
                vec2(32.0, 32.0),
            );
            let presp = ui.interact(play, egui::Id::new("col-sticky-play"), Sense::click());
            ui::circle_play(
                p,
                play.center(),
                32.0,
                ui::c(self.theme.accent),
                ui::c(self.theme.btn_text),
                !is_playing_ctx,
                presp.hovered(),
                snap.player.loading || snap.player.buffering,
                (now * 0.9) as f32,
            );
            if presp.clicked() {
                if is_playing_ctx {
                    let r = self.backend.pause();
                    let _ = self.act(r, "Could not pause");
                } else {
                    let uri = view.uri.clone();
                    self.play_context(&uri, Some(&uri));
                }
            }
        }

        let mut sc = std::mem::take(&mut self.collection_scroll);
        ui::overlay_scrollbar(
            ui,
            painter,
            viewport,
            &mut sc,
            now,
            true,
            self.theme_mode == ThemeMode::Light,
        );
        self.collection_scroll = sc;
    }

    fn collection_row_menu(&self, view: &CollectionView, row: &TrackRow) -> Vec<MenuItem> {
        let context_kind = if view.playlist.is_some() {
            "playlist"
        } else {
            "album"
        };
        let mut items = self.track_menu(&row.track, context_kind, Some(row.orig_index));
        if let Some(pl) = &view.playlist {
            if pl.is_local_files == Some(true) {
                items.retain(|i| i.id != "remove");
            }
        }
        items
    }

    fn paint_collection_error(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        message: &str,
    ) {
        let not_found = message.to_lowercase().contains("not found");
        let rate_hold = self.backend.rate_limit_hold();
        let remaining = self.backend.rate_limit_remaining_secs();
        let display = if not_found {
            message.to_string()
        } else {
            format_error_message(message, rate_hold, remaining)
        };
        let retry_label = if not_found {
            "Go Home".to_string()
        } else {
            retry_button_label("Try again", rate_hold, remaining)
        };
        let retry_enabled = not_found || retry_button_enabled(rate_hold, remaining);
        let clicked = ui::centered_error_block(
            ui,
            painter,
            page,
            if not_found {
                egui_phosphor::regular::MUSIC_NOTES
            } else {
                egui_phosphor::regular::WARNING_CIRCLE
            },
            if not_found {
                "Playlist not found"
            } else {
                "Could not load this page"
            },
            &display,
            &retry_label,
            retry_enabled,
            egui::Id::new("col-retry"),
            &self.theme,
            fonts::semibold(22.0),
            fonts::body(13.5),
            420.0,
        );
        if clicked {
            if not_found {
                self.navigate(Route::Home);
            } else if retry_enabled {
                self.collection_scroll.offset = 0.0;
                self.apply_action(Action::Retry);
            }
        }
    }

    fn paint_collection_skeleton(
        &self,
        _ui: &mut egui::Ui,
        painter: &egui::Painter,
        page: Rect,
        now: f64,
    ) {
        painter.rect_filled(page, egui::CornerRadius::ZERO, ui::c(self.theme.surface));
        let base = ui::c(self.theme.panel);
        let left = page.left() + 24.0;
        let top = page.top() + 24.0;
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left, top), vec2(140.0, 140.0)),
            6.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left + 160.0, top + 20.0), vec2(90.0, 14.0)),
            4.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left + 160.0, top + 46.0), vec2(360.0, 44.0)),
            8.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left + 160.0, top + 102.0), vec2(240.0, 16.0)),
            4.0,
            base,
            now,
        );
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left, top + 170.0), vec2(104.0, 32.0)),
            9.0,
            base,
            now,
        );
        let list_top = top + 230.0;
        ui::skeleton_rect(
            painter,
            Rect::from_min_size(pos2(left, list_top), vec2(page.width() - 48.0, 420.0)),
            14.0,
            base,
            now,
        );
        for i in 0..5 {
            let y = list_top + 16.0 + i as f32 * 64.0;
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(left + 24.0, y), vec2(44.0, 44.0)),
                8.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(left + 84.0, y + 8.0), vec2(220.0, 14.0)),
                4.0,
                base,
                now,
            );
            ui::skeleton_rect(
                painter,
                Rect::from_min_size(pos2(left + 84.0, y + 28.0), vec2(140.0, 12.0)),
                4.0,
                base,
                now,
            );
        }
    }
}

struct TrackRow {
    track: Track,
    orig_index: usize,
    display_index: usize,
    disc_header: Option<String>,
}

fn support_alias_light(mode: ThemeMode) -> bool {
    mode == ThemeMode::Light
}

/// Reference collection metadata duration: `{min} min {sec} sec`.
pub fn format_min_sec(ms: u64) -> String {
    let total_sec = ms / 1000;
    format!("{} min {} sec", total_sec / 60, total_sec % 60)
}

fn album_kind_label(kind: &str) -> &'static str {
    match kind {
        "single" => "Single",
        "ep" => "EP",
        "compilation" => "Compilation",
        _ => "Album",
    }
}

fn format_added(added_at: Option<u64>, now_secs: f64) -> String {
    let Some(ms) = added_at else {
        return String::new();
    };
    let now_ms = (now_secs * 1000.0) as i64;
    let wall_ms = if ms > 1_000_000_000_000 {
        ms as i64
    } else {
        ms as i64
    };
    let now_wall = if wall_ms > 1_000_000_000_000 {
        // System epoch based timestamps from fixtures are compared to wall clock.
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(wall_ms, |d| d.as_millis() as i64)
    } else {
        now_ms
    };
    let diff = now_wall.saturating_sub(wall_ms);
    if diff < 0 {
        return "Just now".into();
    }
    let secs = diff / 1000;
    if secs < 60 {
        format!("{secs} seconds ago")
    } else if secs < 3600 {
        let m = secs / 60;
        format!("{m} minute{} ago", if m == 1 { "" } else { "s" })
    } else if secs < 86400 {
        let h = secs / 3600;
        format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
    } else if secs < 7 * 86400 {
        let d = secs / 86400;
        format!("{d} day{} ago", if d == 1 { "" } else { "s" })
    } else {
        let days = wall_ms / 86_400_000;
        let (y, m, d) = civil_from_days(days);
        let month = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][(m as usize).saturating_sub(1).min(11)];
        format!("{month} {d}, {y}")
    }
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as i64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn album_kinds_map_to_labels() {
        assert_eq!(album_kind_label("album"), "Album");
        assert_eq!(album_kind_label("ep"), "EP");
        assert_eq!(album_kind_label("single"), "Single");
        assert_eq!(album_kind_label("compilation"), "Compilation");
    }

    #[test]
    fn civil_dates_convert_correctly() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    }
}

fn format_duration_precise(ms: u64) -> String {
    let total_s = ms / 1000;
    let h = total_s / 3600;
    let m = (total_s % 3600) / 60;
    let s = total_s % 60;
    if h > 0 {
        format!("{h} hr {m} min {s} sec")
    } else if m > 0 {
        format!("{m} min {s} sec")
    } else {
        format!("{s} sec")
    }
}
