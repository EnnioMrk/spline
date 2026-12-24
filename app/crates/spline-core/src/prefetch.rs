//! Pure planning logic for encrypted audio-cache prefetch.
//!
//! Prefetch warms librespot's encrypted audio cache. It never downloads,
//! stores, or decrypts audio keys or plain audio. The cached bytes still need
//! a network audio-key request before playback.

/// Maximum number of tracks accepted by one prefetch request.
pub const PREFETCH_MAX_TRACKS: usize = 20;
/// Maximum concurrent cache-warm downloads.
pub const PREFETCH_CONCURRENCY: usize = 2;

/// Supported encrypted audio formats for cache warming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefetchFormat {
    Ogg96,
    Ogg160,
    Ogg320,
    Mp3_256,
    Mp3_320,
    Mp3_160,
    Mp3_96,
}

impl PrefetchFormat {
    /// Data-rate estimate in bytes per second used by librespot's stream buffer.
    #[must_use]
    pub fn bytes_per_second(self) -> usize {
        let kib_per_second = match self {
            Self::Ogg96 | Self::Mp3_96 => 12.0_f32,
            Self::Ogg160 | Self::Mp3_160 => 20.0_f32,
            Self::Ogg320 | Self::Mp3_320 => 40.0_f32,
            Self::Mp3_256 => 32.0_f32,
        };
        (kib_per_second * 1024.0).ceil() as usize
    }

    /// Format preference order for a nominal bitrate in kbps.
    #[must_use]
    pub fn preference_order(bitrate_kbps: u16) -> [Self; 7] {
        match bitrate_kbps {
            96 => [
                Self::Ogg96,
                Self::Mp3_96,
                Self::Ogg160,
                Self::Mp3_160,
                Self::Mp3_256,
                Self::Ogg320,
                Self::Mp3_320,
            ],
            320 => [
                Self::Ogg320,
                Self::Mp3_320,
                Self::Mp3_256,
                Self::Ogg160,
                Self::Mp3_160,
                Self::Ogg96,
                Self::Mp3_96,
            ],
            // librespot's default bitrate is 160 kbps.
            _ => [
                Self::Ogg160,
                Self::Mp3_160,
                Self::Ogg96,
                Self::Mp3_96,
                Self::Mp3_256,
                Self::Ogg320,
                Self::Mp3_320,
            ],
        }
    }
}

/// Choose the best available format for prefetch.
/// Returns the format and its estimated bytes per second.
#[must_use]
pub fn choose_prefetch_format(
    bitrate_kbps: u16,
    available: &[PrefetchFormat],
) -> Option<(PrefetchFormat, usize)> {
    let order = PrefetchFormat::preference_order(bitrate_kbps);
    order
        .into_iter()
        .find(|format| available.contains(format))
        .map(|format| (format, format.bytes_per_second()))
}

/// Filter, de-duplicate, and cap prefetch track URIs.
/// Only Spotify track and episode URIs can be warmed; local files are skipped.
#[must_use]
pub fn plan_prefetch(uris: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in uris {
        let uri = raw.trim();
        if !(uri.starts_with("spotify:track:") || uri.starts_with("spotify:episode:")) {
            continue;
        }
        if uri.ends_with(':') {
            continue;
        }
        if out.iter().any(|existing: &String| existing == uri) {
            continue;
        }
        out.push(uri.to_string());
        if out.len() >= PREFETCH_MAX_TRACKS {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_deduplicates_filters_and_caps_tracks() {
        let mut uris = vec![
            "  spotify:track:a  ".to_string(),
            "spotify:track:a".into(),
            "file:///tmp/a.mp3".into(),
            "spotify:album:x".into(),
            "spotify:track:".into(),
            "spotify:episode:e1".into(),
        ];
        for i in 0..30 {
            uris.push(format!("spotify:track:t{i}"));
        }
        let plan = plan_prefetch(&uris);
        assert_eq!(plan.len(), PREFETCH_MAX_TRACKS);
        assert_eq!(plan[0], "spotify:track:a");
        assert_eq!(plan[1], "spotify:episode:e1");
        assert!(!plan.iter().any(|uri| uri.starts_with("file:")));
    }

    #[test]
    fn format_selection_follows_bitrate_preference() {
        let all = [
            PrefetchFormat::Ogg320,
            PrefetchFormat::Mp3_160,
            PrefetchFormat::Ogg96,
        ];
        let (format, rate) = choose_prefetch_format(160, &all).unwrap();
        assert_eq!(format, PrefetchFormat::Mp3_160);
        assert_eq!(rate, 20 * 1024);

        let (format, rate) = choose_prefetch_format(320, &all).unwrap();
        assert_eq!(format, PrefetchFormat::Ogg320);
        assert_eq!(rate, 40 * 1024);

        let (format, _) = choose_prefetch_format(96, &all).unwrap();
        assert_eq!(format, PrefetchFormat::Ogg96);

        assert!(choose_prefetch_format(160, &[]).is_none());
    }
}
