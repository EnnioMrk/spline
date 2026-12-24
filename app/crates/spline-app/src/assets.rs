//! Bundled brand and scene illustrations from the reference extension.

/// Liked Songs cover illustration (blue heart).
pub const LIKES_SVG: &str = include_str!("../assets/likes-cover.svg");
/// Local Files cover illustration (folder with headphones).
pub const LOCAL_FILES_SVG: &str = include_str!("../assets/local-files-cover.svg");
/// Home hero backdrop ribbon mask used behind the greeting.
pub const BLEND_BACKDROP_SVG: &str = include_str!("../assets/my-blend-backdrop.svg");
/// Backdrop SVG aspect ratio (1220 x 513).
pub const BLEND_BACKDROP_ASPECT: f32 = 1220.0 / 513.0;

/// Build a raw SVG data URI that `CoverCache` and the core renderer accept.
#[must_use]
pub fn svg_uri(svg: &str) -> String {
    format!("data:image/svg+xml;charset=utf-8,{svg}")
}

#[must_use]
pub fn likes_cover() -> String {
    svg_uri(LIKES_SVG)
}

#[must_use]
pub fn local_files_cover() -> String {
    svg_uri(LOCAL_FILES_SVG)
}

#[must_use]
pub fn blend_backdrop() -> String {
    svg_uri(BLEND_BACKDROP_SVG)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spline_core::cover::render_svg_data_uri;

    #[test]
    fn bundled_svgs_render_to_rgba() {
        for (name, svg, dims) in [
            ("likes", LIKES_SVG, (1000, 1000)),
            ("local", LOCAL_FILES_SVG, (1000, 1000)),
            ("blend", BLEND_BACKDROP_SVG, (1220, 513)),
        ] {
            let uri = svg_uri(svg);
            assert!(uri.starts_with("data:image/svg+xml"));
            let img = render_svg_data_uri(&uri, 256)
                .unwrap_or_else(|| panic!("{name} svg should rasterize"));
            let expect_w = if dims.0 >= dims.1 { 256 } else { 0 };
            if expect_w > 0 {
                assert_eq!(img.width, expect_w, "{name} width");
            }
            assert_eq!(img.rgba.len() as u32, img.width * img.height * 4);
            assert!(img.rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
        }
    }

    #[test]
    fn backdrop_aspect_matches_svg_size() {
        assert!((BLEND_BACKDROP_ASPECT - 2.378).abs() < 0.01);
    }
}
