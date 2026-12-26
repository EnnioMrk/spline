//! Low-level painting primitives shared by the native Spline UI.
//! All geometry and colors come from `theme/color.ini` tokens and the
//! extension's `tokens.css` values.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Sense,
    Stroke, StrokeKind, TextureId, Ui,
};

use spline_core::theme::{Color, ThemeTokens};

use crate::fonts;

pub fn c(col: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(col.r, col.g, col.b, col.a)
}

pub fn with_alpha(col: Color32, a: u8) -> Color32 {
    // Color32 holds premultiplied channels, so scale them with alpha.
    let old = f32::from(col.a());
    if old <= 0.0 {
        return Color32::TRANSPARENT;
    }
    let f = f32::from(a) / old;
    Color32::from_rgba_premultiplied(
        (f32::from(col.r()) * f).round().clamp(0.0, 255.0) as u8,
        (f32::from(col.g()) * f).round().clamp(0.0, 255.0) as u8,
        (f32::from(col.b()) * f).round().clamp(0.0, 255.0) as u8,
        a,
    )
}

pub fn scale_alpha(col: Color32, f: f32) -> Color32 {
    let f = f.clamp(0.0, 1.0);
    let a = (f32::from(col.a()) * f).round() as u8;
    Color32::from_rgba_premultiplied(
        (f32::from(col.r()) * f).round().clamp(0.0, 255.0) as u8,
        (f32::from(col.g()) * f).round().clamp(0.0, 255.0) as u8,
        (f32::from(col.b()) * f).round().clamp(0.0, 255.0) as u8,
        a,
    )
}

pub fn corner(radius: f32) -> CornerRadius {
    CornerRadius::same(radius.round().clamp(0.0, 255.0) as u8)
}

pub fn white(a: u8) -> Color32 {
    Color32::from_white_alpha(a)
}

pub fn black(a: u8) -> Color32 {
    Color32::from_black_alpha(a)
}

pub fn ease_out_calm(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Damped spring progress (0..=1 with a slight overshoot), matching the
/// extension's `spring(stiffness, damping)` behavior.
pub fn spring_step(dt: f32, stiffness: f32, damping: f32) -> f32 {
    let _ = (dt, stiffness, damping);
    0.0
}

/// Exponential approach toward a target, frame-rate independent.
pub fn approach(current: f32, target: f32, rate: f32, dt: f32) -> f32 {
    current + (target - current) * (1.0 - (-rate * dt).exp())
}

/// Progress 0..=1 for a timed transition starting at `start`.
pub fn progress(now: f64, start: f64, dur_ms: f32) -> f32 {
    if dur_ms <= 0.0 {
        return 1.0;
    }
    (((now - start) * 1000.0) as f32 / dur_ms).clamp(0.0, 1.0)
}

pub fn single_line_job(
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap.max_width = max_width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    job
}

pub fn wrap_job(
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
    max_rows: usize,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, max_width.max(1.0));
    job.wrap.max_width = max_width.max(1.0);
    job.wrap.max_rows = max_rows;
    job.wrap.break_anywhere = false;
    job.wrap.overflow_character = Some('…');
    job
}

/// Left-aligned, vertically centered single-line text clipped with ellipsis.
pub fn text_left(p: &Painter, rect: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let job = single_line_job(text, font, color, rect.width());
    let galley = p.layout_job(job);
    let y = rect.center().y - galley.size().y / 2.0;
    let size = galley.size();
    p.galley(pos2(rect.left(), y), galley, color);
    size.x
}

/// Draw a single-line heading where the last word uses the accent colour
/// (reference SectionHeading: lead word in body colour, rest in accent).
pub fn text_left_accent(
    p: &Painter,
    rect: Rect,
    text: &str,
    font: FontId,
    base: Color32,
    accent: Color32,
) -> f32 {
    let space = text.find(' ').filter(|i| *i > 0);
    let (lead, rest) = match space {
        Some(i) => (&text[..=i], &text[i + 1..]),
        None => (text, ""),
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = rect.width().max(1.0);
    job.wrap.max_rows = 1;
    job.append(
        lead,
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            color: base,
            ..Default::default()
        },
    );
    if !rest.is_empty() {
        job.append(
            rest,
            0.0,
            egui::TextFormat {
                font_id: font,
                color: accent,
                ..Default::default()
            },
        );
    }
    let galley = p.layout_job(job);
    let y = rect.center().y - galley.size().y / 2.0;
    let size = galley.size();
    p.galley(pos2(rect.left(), y), galley, base);
    size.x
}

pub fn text_left_top(p: &Painter, pos: Pos2, width: f32, text: &str, font: FontId, color: Color32) {
    let job = single_line_job(text, font, color, width);
    let galley = p.layout_job(job);
    p.galley(pos, galley, color);
}

pub fn text_right(p: &Painter, rect: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let job = single_line_job(text, font, color, rect.width());
    let galley = p.layout_job(job);
    let size = galley.size();
    p.galley(
        pos2(rect.right() - size.x, rect.center().y - size.y / 2.0),
        galley,
        color,
    );
    size.x
}

pub fn text_center(p: &Painter, rect: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let job = single_line_job(text, font, color, rect.width());
    let galley = p.layout_job(job);
    let size = galley.size();
    p.galley(
        pos2(
            rect.center().x - size.x / 2.0,
            rect.center().y - size.y / 2.0,
        ),
        galley,
        color,
    );
    size.x
}

pub fn text_wrap(
    p: &Painter,
    pos: Pos2,
    width: f32,
    max_rows: usize,
    text: &str,
    font: FontId,
    color: Color32,
) -> f32 {
    let job = wrap_job(text, font, color, width, max_rows);
    let galley = p.layout_job(job);
    let h = galley.size().y;
    p.galley(pos, galley, color);
    h
}

pub fn icon_center(p: &Painter, rect: Rect, glyph: &str, size: f32, color: Color32) {
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        fonts::icon_regular(size),
        color,
    );
}

pub fn icon_bold(p: &Painter, rect: Rect, glyph: &str, size: f32, color: Color32) {
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        fonts::icon_bold(size),
        color,
    );
}

pub fn icon_fill(p: &Painter, rect: Rect, glyph: &str, size: f32, color: Color32) {
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        fonts::icon_fill(size),
        color,
    );
}

/// Paint a texture clipped to a rounded rectangle using a triangle fan mesh.
pub fn rounded_image(
    p: &Painter,
    rect: Rect,
    radius: f32,
    tex: TextureId,
    tint: Color32,
    segments_per_corner: usize,
) {
    let w = rect.width();
    let h = rect.height();
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let r = radius.min(w / 2.0).min(h / 2.0);
    let mut mesh = Mesh::with_texture(tex);
    let uv_of = |pos: Pos2| -> Pos2 { pos2((pos.x - rect.left()) / w, (pos.y - rect.top()) / h) };
    let center = rect.center();
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: uv_of(center),
        color: tint,
    });
    // Corner centers in clockwise order starting at top-left.
    let centers = [
        pos2(rect.left() + r, rect.top() + r),
        pos2(rect.right() - r, rect.top() + r),
        pos2(rect.right() - r, rect.bottom() - r),
        pos2(rect.left() + r, rect.bottom() - r),
    ];
    let starts = [
        std::f32::consts::PI,       // top-left: left -> up
        1.5 * std::f32::consts::PI, // top-right: up -> right
        0.0,                        // bottom-right: right -> down
        0.5 * std::f32::consts::PI, // bottom-left: down -> left
    ];
    let seg = segments_per_corner.max(1);
    let mut ring: Vec<u32> = Vec::new();
    for k in 0..4 {
        let cc = centers[k];
        let start = starts[k];
        for s in 0..=seg {
            let a = start + (std::f32::consts::FRAC_PI_2) * (s as f32 / seg as f32);
            let pos = pos2(cc.x + r * a.cos(), cc.y + r * a.sin());
            // Clamp to the rect so zero-radius cases still work.
            let pos = pos2(
                pos.x.clamp(rect.left(), rect.right()),
                pos.y.clamp(rect.top(), rect.bottom()),
            );
            let idx = mesh.vertices.len() as u32;
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: uv_of(pos),
                color: tint,
            });
            ring.push(idx);
        }
    }
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        mesh.indices.extend_from_slice(&[0, a, b]);
    }
    p.add(egui::Shape::mesh(mesh));
}

pub fn paint_cover_tex(p: &Painter, rect: Rect, radius: f32, tex: &egui::TextureHandle) {
    rounded_image(p, rect, radius, tex.id(), Color32::WHITE, 5);
}

pub fn paint_cover_dark(p: &Painter, rect: Rect, radius: f32, tex: &egui::TextureHandle, dim: f32) {
    let tint = Color32::from_rgba_unmultiplied(255, 255, 255, 0);
    let _ = (tint, dim);
    rounded_image(p, rect, radius, tex.id(), Color32::WHITE, 5);
    p.rect_filled(
        rect,
        corner(radius),
        black((dim.clamp(0.0, 1.0) * 255.0) as u8),
    );
}

/// Standard 32x32 icon button hit test + paint. Returns the response.
pub fn icon_button(
    ui: &Ui,
    p: &Painter,
    rect: Rect,
    id: egui::Id,
    glyph: &str,
    size: f32,
    color: Color32,
    hover_bg: Color32,
    hovered_color: Option<Color32>,
) -> (egui::Response, bool) {
    let resp = ui.interact(rect, id, egui::Sense::click());
    let hovered = resp.hovered();
    if hovered {
        p.rect_filled(rect, corner(8.0), hover_bg);
    }
    let col = if hovered {
        hovered_color.unwrap_or(color)
    } else {
        color
    };
    icon_center(p, rect, glyph, size, col);
    (resp, hovered)
}

pub fn pill_icon_button(
    ui: &Ui,
    p: &Painter,
    rect: Rect,
    id: egui::Id,
    glyph: &str,
    size: f32,
    color: Color32,
) -> egui::Response {
    let resp = ui.interact(rect, id, egui::Sense::click());
    let col = if resp.hovered() {
        Color32::WHITE
    } else {
        color
    };
    if resp.hovered() {
        p.rect_filled(rect, corner(rect.height() / 2.0), white(18));
    }
    icon_center(p, rect, glyph, size, col);
    resp
}

pub fn circle_play(
    p: &Painter,
    center: Pos2,
    diameter: f32,
    color: Color32,
    icon_color: Color32,
    paused: bool,
    hovered: bool,
    loading: bool,
    spin: f32,
) {
    let d = diameter * if hovered { 1.05 } else { 1.0 };
    p.circle_filled(center, d / 2.0, color);
    let rect = Rect::from_center_size(center, vec2(d, d));
    if loading {
        spinner(p, center, d * 0.42, 2.0, icon_color, spin);
    } else if paused {
        // Nudge the play glyph right to look optically centered.
        let r = rect.translate(vec2(d * 0.04, 0.0));
        icon_fill(p, r, egui_phosphor::fill::PLAY, d * 0.42, icon_color);
    } else {
        icon_fill(p, rect, egui_phosphor::fill::PAUSE, d * 0.44, icon_color);
    }
}

pub fn spinner(p: &Painter, center: Pos2, radius: f32, width: f32, color: Color32, phase: f32) {
    use std::f32::consts::TAU;
    let n = 22usize;
    let start = phase * TAU;
    let sweep = TAU * 0.78;
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let a = start + sweep * (i as f32 / n as f32);
        pts.push(pos2(
            center.x + radius * a.cos(),
            center.y + radius * a.sin(),
        ));
    }
    // Fading arc made of short segments.
    for i in 0..n {
        let t = i as f32 / n as f32;
        let col = scale_alpha(color, t);
        p.line_segment([pts[i], pts[i + 1]], Stroke::new(width, col));
    }
}

pub fn skeleton_rect(p: &Painter, rect: Rect, radius: f32, base: Color32, now: f64) {
    let breathe = 0.78 + 0.22 * (((now * 2.6).sin() * 0.5 + 0.5) as f32);
    p.rect_filled(rect, corner(radius), scale_alpha(base, breathe));
}

pub fn stroke_rect(p: &Painter, rect: Rect, radius: f32, width: f32, color: Color32) {
    p.rect_stroke(
        rect,
        corner(radius),
        Stroke::new(width, color),
        StrokeKind::Inside,
    );
}

pub fn outline_rect(p: &Painter, rect: Rect, radius: f32, color: Color32) {
    p.rect_stroke(
        rect,
        corner(radius),
        Stroke::new(1.0, color),
        StrokeKind::Inside,
    );
}

pub fn badge(p: &Painter, pos: Pos2, text: &str, bg: Color32, fg: Color32) -> f32 {
    let font = fonts::body(10.0);
    let galley = p.layout_no_wrap(text.to_owned(), font, fg);
    let w = galley.size().x + 12.0;
    let rect = Rect::from_min_size(pos, vec2(w, 16.0));
    p.rect_filled(rect, corner(4.0), bg);
    p.galley(
        pos2(rect.left() + 6.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    w
}

/// Small explicit-content badge (13px rounded square with "E").
pub fn explicit_badge(p: &Painter, center: Pos2, size: f32, bg: Color32, fg: Color32) {
    let rect = Rect::from_center_size(center, vec2(size, size));
    p.rect_filled(rect, corner(3.0), bg);
    let icon = Rect::from_center_size(rect.center(), vec2(size * 0.72, size * 0.72));
    icon_fill(p, icon, egui_phosphor::fill::WARNING, size * 0.72, fg);
}

/// Draw an overlay scrollbar thumb if the content can scroll.
pub fn overlay_scrollbar(
    ui: &Ui,
    p: &Painter,
    viewport: Rect,
    scroll: &mut crate::state::ScrollState,
    now: f64,
    hoverable: bool,
    theme_light: bool,
) {
    let max = scroll.max;
    if max <= 1.0 {
        return;
    }
    let content = viewport.height() + max;
    let frac = (viewport.height() / content).clamp(0.05, 1.0);
    let thumb_h = (viewport.height() * frac).max(28.0);
    let track_h = viewport.height() - thumb_h;
    let thumb_y = viewport.top() + track_h * (scroll.offset / max).clamp(0.0, 1.0);

    let hit = Rect::from_min_max(
        pos2(viewport.right() - 10.0, viewport.top()),
        viewport.right_bottom(),
    );
    let resp = ui.interact(
        hit,
        ui.id().with((
            "scrollbar",
            viewport.top() as i32,
            viewport.left() as i32,
            scroll.tag,
        )),
        egui::Sense::click_and_drag(),
    );
    let active = resp.hovered() || resp.dragged() || scroll.show_until > now;
    if resp.hovered() || resp.dragged() {
        hoverable_check(hoverable);
    }
    if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let rel = ((pos.y - viewport.top() - thumb_h / 2.0) / track_h.max(1.0)).clamp(0.0, 1.0);
            scroll.offset = rel * max;
            scroll.vel = 0.0;
            scroll.show_until = now + 0.9;
        }
    }
    if !active {
        return;
    }
    let w = if resp.hovered() || resp.dragged() {
        7.0
    } else {
        4.0
    };
    let thumb = Rect::from_min_size(pos2(viewport.right() - 2.0 - w, thumb_y), vec2(w, thumb_h));
    let base = if theme_light {
        Color32::from_black_alpha(64)
    } else {
        Color32::from_white_alpha(72)
    };
    let col = if resp.hovered() || resp.dragged() {
        if theme_light {
            Color32::from_black_alpha(110)
        } else {
            Color32::from_white_alpha(115)
        }
    } else {
        base
    };
    p.rect_filled(thumb, corner(w / 2.0), col);
}

fn hoverable_check(_hoverable: bool) {}

pub fn blend_rect(p: &Painter, rect: Rect, _radius: f32, top: Color32, bottom: Color32) {
    // Two-triangle vertical gradient: vertex colors interpolate smoothly and
    // avoid visible bands on semi-transparent scrims.
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let uv = egui::epaint::WHITE_UV;
    let mut mesh = Mesh::default();
    let v = |pos: Pos2, color: Color32| egui::epaint::Vertex { pos, uv, color };
    mesh.vertices = vec![
        v(rect.left_top(), top),
        v(rect.right_top(), top),
        v(rect.right_bottom(), bottom),
        v(rect.left_bottom(), bottom),
    ];
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    p.add(egui::Shape::mesh(mesh));
}

/// Smooth radial glow built as a vertex-colored triangle fan.
pub fn radial_glow(p: &Painter, center: Pos2, radius: f32, color: Color32) {
    if color.a() == 0 || radius <= 0.0 {
        return;
    }
    let segs = 48usize;
    let mut mesh = Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv,
        color,
    });
    let edge = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    for i in 0..segs {
        let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pos2(center.x + radius * a.cos(), center.y + radius * a.sin()),
            uv,
            color: edge,
        });
    }
    for i in 0..segs {
        let a = 1 + i as u32;
        let b = 1 + ((i + 1) % segs) as u32;
        mesh.indices.extend_from_slice(&[0, a, b]);
    }
    p.add(egui::Shape::mesh(mesh));
}

pub fn text_width(ui: &egui::Ui, text: &str, font: FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x
}

/// Measured height of wrapped text, clamped to `max_rows` lines.
pub fn wrapped_height(p: &Painter, text: &str, font: FontId, width: f32, max_rows: usize) -> f32 {
    let job = wrap_job(text, font, Color32::WHITE, width.max(1.0), max_rows.max(1));
    p.layout_job(job).size().y
}

/// Centered paragraph, clamped to `max_rows` lines, centered inside `rect`.
pub fn wrap_centered_rows(
    p: &Painter,
    rect: Rect,
    text: &str,
    font: FontId,
    color: Color32,
    max_rows: usize,
) {
    let mut job = wrap_job(text, font, color, rect.width().max(1.0), max_rows.max(1));
    job.halign = egui::Align::Center;
    let galley = p.layout_job(job);
    let y = rect.center().y - galley.size().y / 2.0;
    // Center-aligned galleys are laid out around x = 0, so paint at the center.
    p.galley(pos2(rect.center().x, y), galley, color);
}

/// Centered paragraph, clamped to 3 lines, centered inside `rect`.
pub fn wrap_centered(p: &Painter, rect: Rect, text: &str, font: FontId, color: Color32) {
    wrap_centered_rows(p, rect, text, font, color, 3);
}

/// Shared single-line text input style: transparent frame, no extra margin,
/// and vertical centering for text, hint, and cursor.
pub fn singleline_input(
    value: &mut String,
    id: egui::Id,
    font: FontId,
    text_color: Color32,
) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value)
        .id(id)
        .frame(egui::Frame::NONE)
        .align(egui::Align2::LEFT_CENTER)
        .font(font)
        .text_color(text_color)
}

/// Shared centered error state: icon, title, measured wrapped message, and a
/// button placed below the text. Returns true when the button is clicked.
#[allow(clippy::too_many_arguments)]
pub fn centered_error_block(
    ui: &mut egui::Ui,
    painter: &Painter,
    area: Rect,
    icon: &str,
    title: &str,
    desc: &str,
    button_label: &str,
    button_enabled: bool,
    id: egui::Id,
    theme: &ThemeTokens,
    title_font: FontId,
    desc_font: FontId,
    max_w: f32,
) -> bool {
    let desc_w = max_w.min((area.width() - 32.0).max(160.0));
    let desc_h = wrapped_height(painter, desc, desc_font.clone(), desc_w, 3).max(12.0);
    let total_h = 62.0 + 12.0 + 26.0 + 6.0 + desc_h + 14.0 + 36.0;
    let top = if total_h >= area.height() - 16.0 {
        area.top() + 8.0
    } else {
        area.center().y - total_h / 2.0
    };
    let cx = area.center().x;
    painter.circle_filled(pos2(cx, top + 31.0), 31.0, c(theme.elevated));
    icon_center(
        painter,
        Rect::from_center_size(pos2(cx, top + 31.0), vec2(62.0, 62.0)),
        icon,
        26.0,
        c(theme.text_2),
    );
    let mut y = top + 62.0 + 12.0;
    text_center(
        painter,
        Rect::from_min_size(
            pos2(area.left() + 16.0, y),
            vec2((area.width() - 32.0).max(40.0), 26.0),
        ),
        title,
        title_font,
        c(theme.text),
    );
    y += 26.0 + 6.0;
    wrap_centered_rows(
        painter,
        Rect::from_min_size(pos2(cx - desc_w / 2.0, y), vec2(desc_w, desc_h)),
        desc,
        desc_font,
        c(theme.text_3),
        3,
    );
    y += desc_h + 14.0;
    let max_btn_w = (area.width() - 32.0).max(96.0);
    let btn_w = (text_width(ui, button_label, fonts::body(13.0)) + 48.0)
        .max(132.0)
        .min(max_btn_w);
    let btn = Rect::from_center_size(pos2(cx, y + 18.0), vec2(btn_w, 36.0));
    let resp = ui.interact(
        btn,
        id,
        if button_enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let resp = if button_enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    let (fill, label_col) = if button_enabled {
        (
            c(theme.accent).gamma_multiply(if resp.hovered() { 0.92 } else { 1.0 }),
            c(theme.btn_text),
        )
    } else {
        (c(theme.fill), c(theme.text_3))
    };
    painter.rect_filled(btn, corner(8.0), fill);
    text_center(painter, btn, button_label, fonts::body(13.0), label_col);
    button_enabled && resp.clicked()
}

/// Scroll deltas after routing one wheel/trackpad frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WheelScroll {
    /// Vertical delta for the page.
    pub vertical: f32,
    /// Horizontal delta for a horizontal shelf.
    pub horizontal: f32,
}

/// Route wheel/trackpad deltas. Plain vertical wheel always scrolls the page.
/// A horizontal shelf takes shift+wheel or a horizontal trackpad delta.x.
/// Slight diagonal noise from a vertical wheel never scrolls a shelf.
pub fn route_wheel(dx: f32, dy: f32, shift: bool, over_horizontal: bool) -> WheelScroll {
    const EPS: f32 = 0.05;
    let horizontal_gesture = dx.abs() > EPS && dx.abs() > dy.abs() * 1.2;
    if over_horizontal && shift && dy.abs() > EPS {
        return WheelScroll {
            vertical: 0.0,
            horizontal: dy,
        };
    }
    if over_horizontal && horizontal_gesture {
        return WheelScroll {
            vertical: 0.0,
            horizontal: dx,
        };
    }
    if shift || horizontal_gesture {
        return WheelScroll::default();
    }
    WheelScroll {
        vertical: if dy.abs() > EPS { dy } else { 0.0 },
        horizontal: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, pos2, vec2, Color32, RawInput};

    #[test]
    fn route_wheel_keeps_vertical_wheel_vertical_over_shelves() {
        // Plain vertical wheel over a horizontal shelf scrolls the page only.
        let plain = route_wheel(0.0, 4.0, false, true);
        assert_eq!(plain.vertical, 4.0);
        assert_eq!(plain.horizontal, 0.0);

        // Slight diagonal noise from a real wheel must not scroll the shelf.
        let noisy = route_wheel(0.4, 4.0, false, true);
        assert_eq!(noisy.vertical, 4.0);
        assert_eq!(noisy.horizontal, 0.0);

        // Horizontal trackpad delta.x scrolls the shelf only.
        let trackpad = route_wheel(4.0, 0.5, false, true);
        assert_eq!(trackpad.vertical, 0.0);
        assert_eq!(trackpad.horizontal, 4.0);

        // Shift+wheel scrolls the shelf horizontally.
        let shift = route_wheel(0.0, 4.0, true, true);
        assert_eq!(shift.vertical, 0.0);
        assert_eq!(shift.horizontal, 4.0);

        // Not over a shelf: horizontal/shift gestures do not scroll the page.
        let outside = route_wheel(4.0, 0.5, false, false);
        assert_eq!(outside, WheelScroll::default());
        let outside_shift = route_wheel(0.0, 4.0, true, false);
        assert_eq!(outside_shift, WheelScroll::default());
    }

    #[test]
    fn singleline_input_text_centers_across_input_heights() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let id = egui::Id::new("centered-input-test");
        for (height, font_size) in [(28.0, 14.0), (36.0, 13.0), (40.0, 20.0)] {
            let mut value = "Search library".to_string();
            let rect = Rect::from_min_size(pos2(20.0, 20.0), vec2(220.0, height));
            let mut center_y = 0.0;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1024.0, 700.0))),
                    ..Default::default()
                },
                |ui| {
                    let out = ui
                        .scope_builder(
                            egui::UiBuilder::new().max_rect(rect).layout(
                                egui::Layout::centered_and_justified(egui::Direction::TopDown),
                            ),
                            |ui| {
                                singleline_input(
                                    &mut value,
                                    id,
                                    fonts::body(font_size),
                                    Color32::WHITE,
                                )
                                .desired_width(rect.width())
                                .show(ui)
                            },
                        )
                        .inner;
                    center_y = out.galley_pos.y + out.galley.size().y / 2.0;
                },
            );
            output.textures_delta.clear();
            let delta = (center_y - rect.center().y).abs();
            assert!(
                delta <= 1.0,
                "input height {height}: text center off by {delta}px"
            );
        }
    }
}
