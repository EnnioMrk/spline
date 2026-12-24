//! SVG cover rendering with resvg. Fixture covers are SVG data URIs.

use resvg::tiny_skia;
use resvg::usvg;
use std::sync::OnceLock;

fn font_resolver() -> &'static usvg::FontdbResolver {
    static RESOLVER: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    RESOLVER.get_or_init(usvg::FontdbResolver::system)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverImage {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA pixels, ready for an egui texture.
    pub rgba: Vec<u8>,
}

fn percent_decode(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(v) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// Extract SVG source from a `data:image/svg+xml` URI (percent-encoded or raw).
#[must_use]
pub fn svg_source_from_data_uri(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("data:image/svg+xml")?;
    let payload = rest.split_once(',')?.1;
    if rest.starts_with(";base64") {
        return None;
    }
    if payload.trim_start().starts_with('<') {
        return Some(payload.to_string());
    }
    String::from_utf8(percent_decode(payload)).ok()
}

/// Rasterize a `data:image/svg+xml` URI at up to `max_side` pixels.
#[must_use]
pub fn render_svg_data_uri(uri: &str, max_side: u32) -> Option<CoverImage> {
    let svg = svg_source_from_data_uri(uri)?;
    render_svg(&svg, max_side)
}

/// Rasterize SVG source to premultiplied RGBA.
#[must_use]
pub fn render_svg(svg: &str, max_side: u32) -> Option<CoverImage> {
    let opts = usvg::Options::default();
    let resolver = font_resolver();
    let resolvers = usvg::Resolvers {
        font: resolver,
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &opts, &resolvers).ok()?;
    let size = tree.size();
    let source_w = size.width().max(1.0);
    let source_h = size.height().max(1.0);
    let scale = (max_side as f32 / source_w.max(source_h)).min(1.0);
    let width = (source_w * scale).round().max(1.0) as u32;
    let height = (source_h * scale).round().max(1.0) as u32;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(width as f32 / source_w, height as f32 / source_h),
        &mut pixmap.as_mut(),
    );
    Some(CoverImage {
        width,
        height,
        rgba: pixmap.take(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_fixture_svg_to_rgba() {
        let uri = crate::fixtures::art("cover", 150, "album", "◈");
        let cover = render_svg_data_uri(&uri, 64).expect("svg renders");
        assert_eq!(cover.width, 64);
        assert_eq!(cover.height, 64);
        assert_eq!(cover.rgba.len(), 64 * 64 * 4);
        assert!(cover.rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
    }

    #[test]
    fn rejects_non_svg_uris() {
        assert!(render_svg_data_uri("data:image/png;base64,AAAA", 32).is_none());
        assert!(svg_source_from_data_uri("not a data uri").is_none());
    }

    #[test]
    fn decodes_percent_encoded_svg() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##;
        let mut encoded = String::new();
        for b in svg.bytes() {
            use std::fmt::Write as _;
            let _ = write!(encoded, "%{b:02X}");
        }
        let uri = format!("data:image/svg+xml;charset=utf-8,{encoded}");
        let cover = render_svg_data_uri(&uri, 16).unwrap();
        assert_eq!(cover.width, 10);
        assert_eq!(cover.rgba[0..4], [255, 0, 0, 255]);
    }
}
