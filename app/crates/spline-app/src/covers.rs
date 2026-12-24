//! Cover texture cache. SVG data URIs render through `resvg` (in spline-core);
//! raster paths decode through `image`.

use std::collections::HashMap;
use std::path::Path;

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use spline_core::cover::{render_svg_data_uri, CoverImage};

#[derive(Default)]
pub struct CoverCache {
    textures: HashMap<String, Option<TextureHandle>>,
    images: HashMap<String, Option<ColorImage>>,
    avg: HashMap<String, Option<[u8; 3]>>,
}

impl CoverCache {
    pub fn get(&mut self, ctx: &egui::Context, url: &str) -> Option<TextureHandle> {
        if !self.textures.contains_key(url) {
            let (handle, image) = load_texture(ctx, url);
            self.textures.insert(url.to_string(), handle);
            self.images.insert(url.to_string(), image);
        }
        self.textures.get(url).and_then(std::clone::Clone::clone)
    }

    /// RGBA pixels for a cover, loaded alongside its egui texture. Used by
    /// the fullscreen backdrop shader.
    pub fn image(&mut self, ctx: &egui::Context, url: &str) -> Option<ColorImage> {
        if !self.textures.contains_key(url) {
            let _ = self.get(ctx, url);
        }
        self.images.get(url).and_then(std::clone::Clone::clone)
    }

    /// Average RGB of a cover, cached. Used for cover-tinted hero backdrops.
    pub fn average_color(&mut self, ctx: &egui::Context, url: &str) -> Option<[u8; 3]> {
        if !self.avg.contains_key(url) {
            let image = self.image(ctx, url);
            let avg = image.and_then(|img| {
                let px = img.pixels();
                if px.is_empty() {
                    return None;
                }
                let mut sum = [0u64; 3];
                for p in px {
                    sum[0] += u64::from(p.r());
                    sum[1] += u64::from(p.g());
                    sum[2] += u64::from(p.b());
                }
                let n = px.len() as u64;
                Some([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8])
            });
            self.avg.insert(url.to_string(), avg);
        }
        self.avg.get(url).copied().flatten()
    }
}

fn cover_to_color_image(cover: CoverImage) -> ColorImage {
    ColorImage::from_rgba_premultiplied([cover.width as usize, cover.height as usize], &cover.rgba)
}

fn load_texture(ctx: &egui::Context, url: &str) -> (Option<TextureHandle>, Option<ColorImage>) {
    if url.is_empty() {
        return (None, None);
    }
    let cover = if url.starts_with("data:image/svg+xml") {
        let Some(c) = render_svg_data_uri(url, 256) else {
            return (None, None);
        };
        c
    } else if url.starts_with("data:image/")
        || url.starts_with("http://")
        || url.starts_with("https://")
    {
        // Raster data URIs and remote art are not fetched in the offline foundation.
        return (None, None);
    } else {
        let path = Path::new(url.strip_prefix("file://").unwrap_or(url));
        if !path.is_file() {
            return (None, None);
        }
        let Ok(img) = image::open(path).map(|i| i.to_rgba8()) else {
            return (None, None);
        };
        let (w, h) = img.dimensions();
        let max = 256u32;
        let (tw, th) = if w > max || h > max {
            let scale = max as f32 / w.max(h) as f32;
            (
                (w as f32 * scale).round() as u32,
                (h as f32 * scale).round() as u32,
            )
        } else {
            (w, h)
        };
        let resized = if (tw, th) == (w, h) {
            img
        } else {
            image::imageops::resize(&img, tw, th, image::imageops::FilterType::Lanczos3)
        };
        CoverImage {
            width: tw,
            height: th,
            rgba: resized.into_raw(),
        }
    };
    let image = cover_to_color_image(cover);
    let handle = ctx.load_texture(
        format!("cover:{url}"),
        image.clone(),
        TextureOptions::LINEAR,
    );
    (Some(handle), Some(image))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spline_core::fixtures::art;

    #[test]
    fn loads_multiple_fixture_covers() {
        let ctx = egui::Context::default();
        let mut cache = CoverCache::default();
        let mut ok = 0;
        for hue in [30u32, 150, 215, 332, 95, 190] {
            let url = art("cover", hue, "album", "◈");
            let got = cache.get(&ctx, &url);
            if got.is_some() {
                ok += 1;
            }
            let again = cache.get(&ctx, &url);
            assert!(again.is_some(), "cached cover for hue {hue} should exist");
        }
        assert_eq!(ok, 6);
    }
}
