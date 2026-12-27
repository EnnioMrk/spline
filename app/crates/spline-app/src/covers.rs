//! Cover texture cache. Remote art loads on a small background worker pool,
//! raster data URIs and local paths decode on demand, and SVG data URIs render
//! through `resvg` in spline-core. Memory and disk caches keep repeat views
//! non-blocking.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use spline_core::cover::{render_svg_data_uri, CoverImage};

/// Maximum side of a decoded cover texture.
const COVER_MAX_SIDE: u32 = 512;
/// SVG fixture art renders at the original 256 px cap.
const SVG_MAX_SIDE: u32 = 256;
/// Maximum remote image size in bytes.
const MAX_REMOTE_BYTES: usize = 8 * 1024 * 1024;
/// Bounded fetch workers.
const WORKER_COUNT: usize = 4;
const HTTP_TIMEOUT_SECS: u64 = 10;
const CONNECT_TIMEOUT_SECS: u64 = 5;
/// Small bounded disk cache.
const MAX_DISK_FILES: usize = 128;
const MAX_DISK_BYTES: u64 = 32 * 1024 * 1024;

struct LoaderShared {
    queue: Mutex<VecDeque<String>>,
    queue_cv: Condvar,
    results: Mutex<Vec<(String, Option<CoverImage>)>>,
    results_cv: Condvar,
    wake_ctx: Mutex<Option<egui::Context>>,
    closed: Mutex<bool>,
    disk_dir: Option<PathBuf>,
}

struct CoverLoader {
    shared: Arc<LoaderShared>,
    started: bool,
}

/// Texture and pixel cache for covers, avatars, and hero art.
pub struct CoverCache {
    textures: HashMap<String, Option<TextureHandle>>,
    images: HashMap<String, Option<ColorImage>>,
    avg: HashMap<String, Option<[u8; 3]>>,
    pending: HashSet<String>,
    loader: CoverLoader,
    started: bool,
}

impl Default for CoverCache {
    fn default() -> Self {
        Self::with_disk_dir(Some(default_cover_cache_dir()))
    }
}

impl CoverCache {
    /// Create a cache with an explicit disk cache directory (`None` disables
    /// disk caching). Used by tests.
    #[must_use]
    pub fn with_disk_dir(disk_dir: Option<PathBuf>) -> Self {
        let shared = Arc::new(LoaderShared {
            queue: Mutex::new(VecDeque::new()),
            queue_cv: Condvar::new(),
            results: Mutex::new(Vec::new()),
            results_cv: Condvar::new(),
            wake_ctx: Mutex::new(None),
            closed: Mutex::new(false),
            disk_dir,
        });
        Self {
            textures: HashMap::new(),
            images: HashMap::new(),
            avg: HashMap::new(),
            pending: HashSet::new(),
            loader: CoverLoader {
                shared,
                started: false,
            },
            started: false,
        }
    }

    /// Return a cached texture, or start an asynchronous load. Never blocks
    /// the UI thread on remote I/O.
    pub fn get(&mut self, ctx: &egui::Context, url: &str) -> Option<TextureHandle> {
        if url.is_empty() {
            return None;
        }
        self.pump(ctx);
        if let Some(existing) = self.textures.get(url) {
            return existing.clone();
        }
        if self.pending.contains(url) {
            return None;
        }
        if is_remote_url(url) {
            self.request_remote(ctx, url);
            return None;
        }
        let (handle, image) = load_texture_sync(ctx, url);
        self.textures.insert(url.to_string(), handle.clone());
        self.images.insert(url.to_string(), image);
        handle
    }

    /// RGBA pixels for a cover, loaded alongside its egui texture. Used by
    /// the fullscreen backdrop shader.
    pub fn image(&mut self, ctx: &egui::Context, url: &str) -> Option<ColorImage> {
        if url.is_empty() {
            return None;
        }
        self.pump(ctx);
        if !self.textures.contains_key(url) {
            let _ = self.get(ctx, url);
        }
        self.images.get(url).and_then(std::clone::Clone::clone)
    }

    /// Average RGB of a cover, cached. Used for cover-tinted hero backdrops.
    pub fn average_color(&mut self, ctx: &egui::Context, url: &str) -> Option<[u8; 3]> {
        if let Some(existing) = self.avg.get(url) {
            return *existing;
        }
        let image = self.image(ctx, url)?;
        let px = image.pixels();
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
        let avg = [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8];
        self.avg.insert(url.to_string(), Some(avg));
        Some(avg)
    }

    fn request_remote(&mut self, ctx: &egui::Context, url: &str) {
        if let Ok(mut slot) = self.loader.shared.wake_ctx.lock() {
            *slot = Some(ctx.clone());
        }
        self.ensure_workers();
        self.pending.insert(url.to_string());
        if let Ok(mut queue) = self.loader.shared.queue.lock() {
            queue.push_back(url.to_string());
        }
        self.loader.shared.queue_cv.notify_one();
    }

    fn ensure_workers(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.loader.started = true;
        let client = Arc::new(build_http_client());
        for index in 0..WORKER_COUNT {
            let shared = Arc::clone(&self.loader.shared);
            let client = Arc::clone(&client);
            let _ = thread::Builder::new()
                .name(format!("spline-cover-{index}"))
                .spawn(move || cover_worker(shared, client));
        }
    }

    fn pump(&mut self, ctx: &egui::Context) {
        let results = {
            let Ok(mut guard) = self.loader.shared.results.lock() else {
                return;
            };
            if guard.is_empty() {
                return;
            }
            std::mem::take(&mut *guard)
        };
        for (url, cover) in results {
            self.pending.remove(&url);
            match cover {
                Some(cover) => {
                    let image = cover_to_color_image(cover);
                    let handle = ctx.load_texture(
                        format!("cover:{:016x}", stable_hash(&url)),
                        image.clone(),
                        TextureOptions::LINEAR,
                    );
                    self.textures.insert(url.clone(), Some(handle));
                    self.images.insert(url, Some(image));
                }
                None => {
                    // Cache the failure so the view keeps its placeholder and
                    // does not send a retry request every frame.
                    self.textures.insert(url.clone(), None);
                    self.images.insert(url, None);
                }
            }
        }
    }
}

impl Drop for CoverCache {
    fn drop(&mut self) {
        if let Ok(mut closed) = self.loader.shared.closed.lock() {
            *closed = true;
        }
        self.loader.shared.queue_cv.notify_all();
    }
}

fn cover_worker(shared: Arc<LoaderShared>, client: Arc<reqwest::blocking::Client>) {
    loop {
        let job = {
            let Ok(mut queue) = shared.queue.lock() else {
                return;
            };
            loop {
                if let Some(url) = queue.pop_front() {
                    break Some(url);
                }
                let closed = shared.closed.lock().is_ok_and(|guard| *guard);
                if closed {
                    break None;
                }
                let Ok((guard, _)) = shared
                    .queue_cv
                    .wait_timeout(queue, Duration::from_millis(500))
                else {
                    return;
                };
                queue = guard;
            }
        };
        let Some(url) = job else {
            return;
        };
        let cover = load_remote_cover(&client, &url, shared.disk_dir.as_deref());
        if let Ok(mut results) = shared.results.lock() {
            results.push((url, cover));
        }
        shared.results_cv.notify_all();
        if let Ok(slot) = shared.wake_ctx.lock() {
            if let Some(ctx) = slot.as_ref() {
                ctx.request_repaint();
            }
        }
    }
}

fn cover_to_color_image(cover: CoverImage) -> ColorImage {
    ColorImage::from_rgba_premultiplied([cover.width as usize, cover.height as usize], &cover.rgba)
}

fn is_remote_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn load_texture_sync(
    ctx: &egui::Context,
    url: &str,
) -> (Option<TextureHandle>, Option<ColorImage>) {
    let Some(cover) = load_sync_cover(url) else {
        return (None, None);
    };
    let image = cover_to_color_image(cover);
    let handle = ctx.load_texture(
        format!("cover:{:016x}", stable_hash(url)),
        image.clone(),
        TextureOptions::LINEAR,
    );
    (Some(handle), Some(image))
}

fn load_sync_cover(url: &str) -> Option<CoverImage> {
    if url.starts_with("data:image/svg+xml") {
        return render_svg_data_uri(url, SVG_MAX_SIDE);
    }
    if url.starts_with("data:image/") {
        return decode_raster_data_uri(url);
    }
    if is_remote_url(url) {
        return None;
    }
    let path = Path::new(url.strip_prefix("file://").unwrap_or(url));
    if !path.is_file() {
        return None;
    }
    let img = image::open(path).ok()?.to_rgba8();
    resize_cover(img, COVER_MAX_SIDE)
}

fn decode_raster_data_uri(url: &str) -> Option<CoverImage> {
    let (meta, payload) = url.split_once(',')?;
    let meta = meta.to_ascii_lowercase();
    let supported = meta.starts_with("data:image/png")
        || meta.starts_with("data:image/jpeg")
        || meta.starts_with("data:image/jpg")
        || meta.starts_with("data:image/webp");
    if !supported || !meta.contains(";base64") {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .ok()?;
    decode_image_bytes(&bytes)
}

fn decode_image_bytes(bytes: &[u8]) -> Option<CoverImage> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    resize_cover(img, COVER_MAX_SIDE)
}

fn resize_cover(img: image::RgbaImage, max_side: u32) -> Option<CoverImage> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let (tw, th) = if w > max_side || h > max_side {
        let scale = max_side as f32 / w.max(h) as f32;
        (
            ((w as f32 * scale).round() as u32).max(1),
            ((h as f32 * scale).round() as u32).max(1),
        )
    } else {
        (w, h)
    };
    let resized = if (tw, th) == (w, h) {
        img
    } else {
        image::imageops::resize(&img, tw, th, image::imageops::FilterType::Lanczos3)
    };
    Some(CoverImage {
        width: tw,
        height: th,
        rgba: resized.into_raw(),
    })
}

fn build_http_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .user_agent(concat!(
            "Spline/",
            env!("CARGO_PKG_VERSION"),
            " (+https://ennio.vip)"
        ))
        .build()
        .unwrap_or_else(|_| reqwest::blocking::Client::new())
}

fn load_remote_cover(
    client: &reqwest::blocking::Client,
    url: &str,
    disk_dir: Option<&Path>,
) -> Option<CoverImage> {
    if let Some(dir) = disk_dir {
        if let Some(cover) = read_disk_cover(dir, url) {
            return Some(cover);
        }
    }
    let response = client.get(url).send().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut limited = response.take(MAX_REMOTE_BYTES as u64 + 1);
    let mut bytes = Vec::new();
    limited.read_to_end(&mut bytes).ok()?;
    if bytes.len() > MAX_REMOTE_BYTES {
        return None;
    }
    let cover = decode_image_bytes(&bytes)?;
    if let Some(dir) = disk_dir {
        write_disk_cover(dir, url, &cover);
    }
    Some(cover)
}

fn stable_hash(input: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn cover_disk_path(dir: &Path, url: &str) -> PathBuf {
    dir.join(format!("{:016x}.png", stable_hash(url)))
}

fn read_disk_cover(dir: &Path, url: &str) -> Option<CoverImage> {
    let path = cover_disk_path(dir, url);
    let img = image::open(&path).ok().map(|img| img.to_rgba8());
    let Some(img) = img else {
        let _ = std::fs::remove_file(&path);
        return None;
    };
    resize_cover(img, COVER_MAX_SIDE)
}

fn write_disk_cover(dir: &Path, url: &str, cover: &CoverImage) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let hash = stable_hash(url);
    let tmp = dir.join(format!("{hash:016x}.tmp"));
    let path = cover_disk_path(dir, url);
    let saved = image::save_buffer_with_format(
        &tmp,
        &cover.rgba,
        cover.width,
        cover.height,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    );
    if saved.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    prune_disk_cache(dir);
}

fn prune_disk_cache(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, SystemTime, u64)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let meta = entry.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let ext = path.extension().and_then(|e| e.to_str())?;
            if ext != "png" && ext != "tmp" {
                return None;
            }
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            Some((path, modified, meta.len()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|file| file.2).sum();
    if files.len() <= MAX_DISK_FILES && total <= MAX_DISK_BYTES {
        return;
    }
    files.sort_by_key(|file| file.1);
    let mut remaining = files.len();
    for (path, _, len) in files {
        if remaining <= MAX_DISK_FILES && total <= MAX_DISK_BYTES {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            remaining = remaining.saturating_sub(1);
            total = total.saturating_sub(len);
        }
    }
}

/// Default disk cache folder. Override with `SPLINE_COVER_CACHE`.
#[must_use]
pub fn default_cover_cache_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("SPLINE_COVER_CACHE") {
        let trimmed = dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let base = std::env::var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .ok()
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|home| PathBuf::from(home).join(".cache"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("spline").join("covers")
}

#[cfg(test)]
mod tests {
    use super::*;
    use spline_core::fixtures::art;
    use std::io::{Cursor, Write as _};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread::JoinHandle;
    use std::time::Instant;

    fn tiny_png(width: u32, height: u32) -> Vec<u8> {
        let mut img = image::RgbaImage::new(width, height);
        for pixel in img.pixels_mut() {
            *pixel = image::Rgba([220, 30, 40, 255]);
        }
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    struct TinyServer {
        addr: SocketAddr,
        requests: Arc<AtomicUsize>,
        user_agent: Arc<Mutex<String>>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl TinyServer {
        fn start() -> Self {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let requests = Arc::new(AtomicUsize::new(0));
            let user_agent = Arc::new(Mutex::new(String::new()));
            let stop = Arc::new(AtomicBool::new(false));
            let png = Arc::new(tiny_png(8, 8));
            let requests_bg = Arc::clone(&requests);
            let ua_bg = Arc::clone(&user_agent);
            let stop_bg = Arc::clone(&stop);
            let handle = thread::spawn(move || {
                while !stop_bg.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            let _ = stream.set_nodelay(true);
                            // Read the full request header. One read call can
                            // return only part of the header, especially on
                            // Windows loopback. Closing with unread request
                            // bytes can send RST and lose the response.
                            let mut head = Vec::new();
                            let mut buf = [0u8; 4096];
                            let deadline = Instant::now() + Duration::from_secs(2);
                            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                                if stop_bg.load(Ordering::SeqCst) || Instant::now() >= deadline {
                                    break;
                                }
                                match stream.read(&mut buf) {
                                    Ok(0) => break,
                                    Ok(n) => {
                                        head.extend_from_slice(&buf[..n]);
                                        if head.len() > 65_536 {
                                            break;
                                        }
                                    }
                                    Err(err)
                                        if matches!(
                                            err.kind(),
                                            std::io::ErrorKind::WouldBlock
                                                | std::io::ErrorKind::TimedOut
                                                | std::io::ErrorKind::Interrupted
                                        ) =>
                                    {
                                        // Retry the read until headers are complete.
                                    }
                                    Err(_) => break,
                                }
                            }
                            let text = String::from_utf8_lossy(&head).to_string();
                            let path = text
                                .lines()
                                .next()
                                .and_then(|line| line.split_whitespace().nth(1))
                                .unwrap_or("/")
                                .to_string();
                            for line in text.lines() {
                                if let Some((name, value)) = line.split_once(':') {
                                    if name.eq_ignore_ascii_case("user-agent") {
                                        if let Ok(mut slot) = ua_bg.lock() {
                                            *slot = value.trim().to_string();
                                        }
                                    }
                                }
                            }
                            requests_bg.fetch_add(1, Ordering::SeqCst);
                            let (status, extra, body): (&str, &str, Vec<u8>) = match path.as_str() {
                                "/cover.png" => ("200 OK", "", (*png).clone()),
                                "/redirect" => {
                                    ("302 Found", "Location: /cover.png\r\n", Vec::new())
                                }
                                _ => ("500 Internal Server Error", "", Vec::new()),
                            };
                            let header = format!(
                                "HTTP/1.1 {status}\r\nContent-Type: image/png\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n",
                                body.len()
                            );
                            let _ = stream.write_all(header.as_bytes());
                            let _ = stream.write_all(&body);
                            let _ = stream.flush();
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => {
                            if stop_bg.load(Ordering::SeqCst) {
                                break;
                            }
                            // A nonblocking accept can fail with a transient
                            // connection error on Windows. Keep serving.
                            thread::sleep(Duration::from_millis(5));
                        }
                    }
                }
            });
            Self {
                addr,
                requests,
                user_agent,
                stop,
                handle: Some(handle),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("http://{}{path}", self.addr)
        }

        fn requests(&self) -> usize {
            self.requests.load(Ordering::SeqCst)
        }
    }

    impl Drop for TinyServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            let _ = TcpStream::connect(self.addr);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    /// Wait for a background cover result with a condition variable. Returns
    /// `Some(handle)` on success and `None` when the fetch failed (a cached
    /// placeholder). The timeout is a safety net only.
    fn wait_for_cover_result(
        cache: &mut CoverCache,
        ctx: &egui::Context,
        url: &str,
        timeout: Duration,
    ) -> Option<TextureHandle> {
        let deadline = Instant::now() + timeout;
        if !cache.textures.contains_key(url) && !cache.pending.contains(url) {
            let _ = cache.get(ctx, url);
        }
        loop {
            cache.pump(ctx);
            if let Some(entry) = cache.textures.get(url) {
                return entry.clone();
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            assert!(
                !remaining.is_zero(),
                "cover {url} did not finish; pending={}",
                cache.pending.contains(url)
            );
            let guard = cache
                .loader
                .shared
                .results
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !guard.is_empty() {
                continue;
            }
            let _ = cache
                .loader
                .shared
                .results_cv
                .wait_timeout(guard, remaining);
        }
    }

    fn wait_for_cover(cache: &mut CoverCache, ctx: &egui::Context, url: &str) -> TextureHandle {
        match wait_for_cover_result(cache, ctx, url, Duration::from_secs(10)) {
            Some(handle) => handle,
            None => panic!("cover {url} fetch failed (cached failure placeholder)"),
        }
    }

    fn temp_disk_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "spline-cover-test-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn loads_multiple_fixture_covers() {
        let ctx = egui::Context::default();
        let mut cache = CoverCache::with_disk_dir(None);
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

    #[test]
    fn raster_data_uri_decodes_synchronously() {
        let png = tiny_png(3, 2);
        let uri = format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        );
        let ctx = egui::Context::default();
        let mut cache = CoverCache::with_disk_dir(None);
        assert!(cache.get(&ctx, &uri).is_some());
        let image = cache.image(&ctx, &uri).unwrap();
        assert_eq!(image.size(), [3, 2]);
        assert_eq!(image.pixels()[0].r(), 220);
        assert_eq!(image.pixels()[0].g(), 30);
        assert!(cache
            .get(&ctx, "data:image/png;base64,not-base64")
            .is_none());
    }

    #[test]
    fn remote_cover_fetches_async_and_caches_in_memory_and_disk() {
        let server = TinyServer::start();
        let disk = temp_disk_dir("remote");
        let ctx = egui::Context::default();
        let mut cache = CoverCache::with_disk_dir(Some(disk.clone()));
        let url = server.url("/redirect");
        // A blocking get would fetch the image and return a handle here.
        assert!(cache.get(&ctx, &url).is_none(), "first get is non-blocking");
        assert!(cache.pending.contains(&url), "remote fetch must be queued");
        let _handle = wait_for_cover(&mut cache, &ctx, &url);
        let image = cache.image(&ctx, &url).unwrap();
        assert_eq!(image.size(), [8, 8]);
        assert_eq!(image.pixels()[0].r(), 220);
        assert_eq!(image.pixels()[0].g(), 30);
        assert!(server.user_agent.lock().unwrap().contains("Spline/"));
        assert_eq!(server.requests(), 2, "redirect plus final image request");
        for _ in 0..5 {
            assert!(cache.get(&ctx, &url).is_some());
        }
        assert_eq!(server.requests(), 2, "memory hit must not refetch");
        assert_eq!(cache.average_color(&ctx, &url), Some([220, 30, 40]));

        // A second cache with the same disk folder loads without HTTP.
        let mut disk_cache = CoverCache::with_disk_dir(Some(disk.clone()));
        assert!(disk_cache.get(&ctx, &url).is_none());
        let _ = wait_for_cover(&mut disk_cache, &ctx, &url);
        let image = disk_cache.image(&ctx, &url).unwrap();
        assert_eq!(image.size(), [8, 8]);
        assert_eq!(server.requests(), 2, "disk hit must not refetch");
        let _ = std::fs::remove_dir_all(&disk);
    }

    #[test]
    fn remote_cover_failure_caches_placeholder_without_retry_storm() {
        let server = TinyServer::start();
        let ctx = egui::Context::default();
        let mut cache = CoverCache::with_disk_dir(None);
        let url = server.url("/missing");
        assert!(cache.get(&ctx, &url).is_none());
        assert!(
            wait_for_cover_result(&mut cache, &ctx, &url, Duration::from_secs(10)).is_none(),
            "failure must cache a placeholder"
        );
        for _ in 0..10 {
            assert!(cache.get(&ctx, &url).is_none());
            assert!(cache.image(&ctx, &url).is_none());
        }
        thread::sleep(Duration::from_millis(40));
        assert_eq!(server.requests(), 1, "failure must not retry every frame");
    }

    #[test]
    fn large_raster_is_resized_to_max_side() {
        let img = image::RgbaImage::from_pixel(1024, 512, image::Rgba([1, 2, 3, 255]));
        let cover = resize_cover(img, COVER_MAX_SIDE).expect("resize works");
        assert_eq!((cover.width, cover.height), (512, 256));
        assert_eq!(cover.rgba.len(), 512 * 256 * 4);
    }

    #[test]
    fn local_file_cover_still_loads_synchronously() {
        let path = temp_disk_dir("file").with_extension("png");
        let bytes = tiny_png(4, 4);
        let _ = std::fs::write(&path, bytes);
        let ctx = egui::Context::default();
        let mut cache = CoverCache::with_disk_dir(None);
        let url = format!("file://{}", path.display());
        assert!(cache.get(&ctx, &url).is_some());
        assert_eq!(cache.image(&ctx, &url).unwrap().size(), [4, 4]);
        let _ = std::fs::remove_file(path);
    }
}
