//! Local audio folder scanning: walks a folder with `walkdir`, reads tags and
//! duration with `symphonia`, and returns playable `Track` entries with
//! `file://` URIs.

use std::fmt::Write as _;
use std::fs::File;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use sha2::{Digest as _, Sha256};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey, StandardVisualKey, Tag};
use symphonia::core::probe::Hint;
use walkdir::WalkDir;

use crate::models::{ArtistRef, Track, TrackAlbum};

const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "ogg", "oga"];
const MAX_FILES: usize = 5000;
const MAX_COVER_BYTES: usize = 2 * 1024 * 1024;

/// Scan a folder for audio files. Unsupported or unreadable files are skipped.
pub fn scan_folder(folder: &Path) -> Result<Vec<Track>, String> {
    let meta = std::fs::metadata(folder)
        .map_err(|err| format!("Cannot read local folder {}: {err}", folder.display()))?;
    if !meta.is_dir() {
        return Err(format!("Not a folder: {}", folder.display()));
    }
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in WalkDir::new(folder)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let supported = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                AUDIO_EXTENSIONS
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(ext))
            });
        if supported {
            paths.push(path.to_path_buf());
            if paths.len() >= MAX_FILES {
                break;
            }
        }
    }
    paths.sort();
    let mut tracks = Vec::with_capacity(paths.len());
    for path in paths {
        if let Some(track) = read_track(&path) {
            tracks.push(track);
        }
    }
    Ok(tracks)
}

/// Decode a `file://` URI into a local filesystem path.
#[must_use]
pub fn path_from_file_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let mut bytes = Vec::with_capacity(rest.len());
    let raw = rest.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            let hi = (raw[i + 1] as char).to_digit(16);
            let lo = (raw[i + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                bytes.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        bytes.push(raw[i]);
        i += 1;
    }
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

/// Read metadata for a `file://` URI as a playable local track.
#[must_use]
pub fn track_from_file_uri(uri: &str) -> Option<Track> {
    let path = path_from_file_uri(uri)?;
    let mut track = read_track(&path)?;
    track.uri = uri.to_string();
    Some(track)
}

/// Read metadata for one local audio file.
#[must_use]
pub fn read_track(path: &Path) -> Option<Track> {
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions {
                enable_gapless: true,
                ..FormatOptions::default()
            },
            &MetadataOptions::default(),
        )
        .ok()?;
    let mut format = probed.format;
    let mut probed_meta = probed.metadata;
    let mut tags: Vec<Tag> = Vec::new();
    let mut cover: Option<String> = None;
    if let Some(meta) = probed_meta.get() {
        if let Some(rev) = meta.current() {
            tags.extend(rev.tags().iter().cloned());
            cover = visual_cover(rev.visuals());
        }
    }
    {
        let meta = format.metadata();
        if let Some(rev) = meta.current() {
            tags.extend(rev.tags().iter().cloned());
            if cover.is_none() {
                cover = visual_cover(rev.visuals());
            }
        }
    }
    let codec_params = format.default_track().map(|t| t.codec_params.clone());
    let mut duration_ms = codec_params.as_ref().map_or(0, duration_from_params);
    if duration_ms == 0 {
        duration_ms = scan_duration(&mut format, codec_params.as_ref());
    }
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown track")
        .to_string();
    let title = tag_value(&tags, StandardTagKey::TrackTitle)
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| stem.clone());
    let artist = tag_value(&tags, StandardTagKey::Artist)
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "Unknown Artist".into());
    let album = tag_value(&tags, StandardTagKey::Album)
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "Local files".into());
    let cover = cover.unwrap_or_default();
    let absolute = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let uri = file_uri(&absolute);
    let id = stable_id(&absolute);
    let album_ref = TrackAlbum {
        id: "local".into(),
        uri: String::new(),
        name: album,
        cover: cover.clone(),
    };
    Some(Track {
        id,
        uri,
        name: title,
        artists: vec![ArtistRef {
            id: "local-artist".into(),
            uri: format!("file://{artist}"),
            name: artist,
            avatar: None,
        }],
        album: album_ref,
        cover,
        duration_ms,
        explicit: false,
        is_local: true,
        is_playable: true,
        added_at: None,
        popularity: None,
        is_liked: None,
    })
}

fn duration_from_params(params: &CodecParameters) -> u64 {
    if let (Some(frames), Some(tb)) = (params.n_frames, params.time_base) {
        let time = tb.calc_time(frames);
        return time.seconds * 1000 + (time.frac * 1000.0).round() as u64;
    }
    if let (Some(frames), Some(rate)) = (params.n_frames, params.sample_rate) {
        if rate > 0 {
            return frames * 1000 / u64::from(rate);
        }
    }
    0
}

fn scan_duration(
    format: &mut Box<dyn symphonia::core::formats::FormatReader>,
    params: Option<&CodecParameters>,
) -> u64 {
    let time_base = params.and_then(|p| p.time_base);
    let sample_rate = params.and_then(|p| p.sample_rate);
    let mut end_ts = 0u64;
    let mut count = 0usize;
    while let Ok(packet) = format.next_packet() {
        end_ts = end_ts.max(packet.ts.saturating_add(packet.dur));
        count += 1;
        if count > 200_000 {
            break;
        }
    }
    if let Some(tb) = time_base {
        let time = tb.calc_time(end_ts);
        return time.seconds * 1000 + (time.frac * 1000.0).round() as u64;
    }
    if let Some(rate) = sample_rate {
        if rate > 0 {
            return end_ts * 1000 / u64::from(rate);
        }
    }
    0
}

fn tag_value(tags: &[Tag], key: StandardTagKey) -> Option<String> {
    tags.iter()
        .find(|tag| tag.std_key == Some(key))
        .map(|tag| tag.value.to_string())
}

fn visual_cover(visuals: &[symphonia::core::meta::Visual]) -> Option<String> {
    let visual = visuals
        .iter()
        .find(|v| v.usage == Some(StandardVisualKey::FrontCover))
        .or_else(|| visuals.first())?;
    if visual.data.is_empty() || visual.data.len() > MAX_COVER_BYTES {
        return None;
    }
    let mime = if visual.media_type.trim().is_empty() {
        "image/jpeg"
    } else {
        visual.media_type.as_str()
    };
    let encoded = base64::engine::general_purpose::STANDARD.encode(&visual.data);
    Some(format!("data:{mime};base64,{encoded}"))
}

fn stable_id(path: &Path) -> String {
    let digest = Sha256::digest(path.to_string_lossy().as_bytes());
    let mut hex = String::with_capacity(16);
    for byte in digest.iter().take(8) {
        let _ = write!(hex, "{byte:02x}");
    }
    format!("local-{hex}")
}

/// Build a `file://` URI for an absolute path.
#[must_use]
pub fn file_uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for ch in path.to_string_lossy().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '/' | '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            let mut buf = [0u8; 4];
            for byte in ch.encode_utf8(&mut buf).as_bytes() {
                out.push('%');
                let _ = write!(out, "{byte:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_encodes_spaces_and_unicode() {
        let uri = file_uri(Path::new("/tmp/My Music/One Song.mp3"));
        assert_eq!(uri, "file:///tmp/My%20Music/One%20Song.mp3");
        assert!(file_uri(Path::new("/a/b")).starts_with("file:///"));
    }

    #[test]
    fn file_uri_round_trips_to_path() {
        assert_eq!(
            path_from_file_uri("file:///tmp/My%20Music/One%20Song.mp3"),
            Some(PathBuf::from("/tmp/My Music/One Song.mp3"))
        );
        assert_eq!(
            path_from_file_uri("file://localhost/a/b.ogg"),
            Some(PathBuf::from("/a/b.ogg"))
        );
        assert_eq!(path_from_file_uri("spotify:track:abc"), None);
    }

    #[test]
    fn missing_folder_is_an_error() {
        let missing = std::env::temp_dir().join("spline-no-such-folder-xyz");
        assert!(scan_folder(&missing).is_err());
    }
}
