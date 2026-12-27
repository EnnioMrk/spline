//! Lyrics providers and parsers ported from the Spline extension:
//! LRCLIB (word/synced/plain), Lyrics.ovh (plain fallback), `NetEase` (yrc/lrc),
//! and Apple Music (enhanced LRC via the iTunes search proxy).

use std::collections::BTreeSet;
use std::time::Duration;

use reqwest::blocking::Client;
use serde::Deserialize;
use serde_json::Value;

use crate::models::{LyricLine, LyricWord, Lyrics, LyricsProviderOption, Track};
use crate::spotify::config::SpotifyConfig;
use crate::spotify::error::{SpotifyError, SpotifyResult};
use crate::spotify::http::{log_rate_limit, parse_retry_after, RateLimitGate};

pub const PROVIDER_LRCLIB: &str = "lrclib";
pub const PROVIDER_NETEASE: &str = "netease";
pub const PROVIDER_APPLE: &str = "apple-music";
pub const PROVIDER_OVH: &str = "lyrics-ovh";

const LRCLIB_CLIENT: &str = "Spline (https://spline.ennio.vip)";
const TIMEOUT_SECS: u64 = 8;
const PROVIDER_ORDER: [&str; 4] = [
    PROVIDER_LRCLIB,
    PROVIDER_NETEASE,
    PROVIDER_APPLE,
    PROVIDER_OVH,
];

/// Provider list shown by the app.
#[must_use]
pub fn providers() -> Vec<LyricsProviderOption> {
    vec![
        LyricsProviderOption {
            id: PROVIDER_LRCLIB.into(),
            label: "LRCLIB".into(),
        },
        LyricsProviderOption {
            id: PROVIDER_NETEASE.into(),
            label: "NetEase".into(),
        },
        LyricsProviderOption {
            id: PROVIDER_APPLE.into(),
            label: "Apple Music".into(),
        },
        LyricsProviderOption {
            id: PROVIDER_OVH.into(),
            label: "Lyrics.ovh".into(),
        },
    ]
}

#[derive(Clone)]
pub struct LyricsService {
    config: SpotifyConfig,
    http: Client,
    rate_limit: RateLimitGate,
}

impl LyricsService {
    #[must_use]
    pub fn new(config: SpotifyConfig) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(TIMEOUT_SECS))
            .use_rustls_tls()
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            config,
            http,
            rate_limit: RateLimitGate::for_host("lyrics"),
        }
    }

    /// Use an explicit shared rate-limit gate (for tests or shared backend).
    #[must_use]
    pub fn with_rate_limit_gate(mut self, gate: RateLimitGate) -> Self {
        self.rate_limit = gate;
        self
    }

    /// Shared rate-limit gate used by lyrics providers.
    #[must_use]
    pub fn rate_limit_gate(&self) -> RateLimitGate {
        self.rate_limit.clone()
    }

    /// Fetch lyrics for a track. A specific provider is honored; `None`/`auto` tries all.
    #[must_use]
    pub fn fetch(&self, track: &Track, provider: Option<&str>) -> Lyrics {
        if track.is_local {
            return none_lyrics(provider.unwrap_or("lrclib"));
        }
        let requested = provider.filter(|p| !p.is_empty() && *p != "auto");
        if let Some(id) = requested {
            if !PROVIDER_ORDER.contains(&id) {
                return Lyrics {
                    kind: "error".into(),
                    lines: vec![],
                    provider: Some(id.to_string()),
                    message: Some(format!("Unknown lyrics provider: {id}")),
                    available_providers: Some(providers()),
                };
            }
            let result = self.fetch_one(id, track);
            let mut available = Vec::new();
            if has_text(&result) {
                available.push(provider_option(id));
            }
            return Lyrics {
                available_providers: Some(available),
                ..result
            };
        }
        self.fetch_best(track)
    }

    fn fetch_best(&self, track: &Track) -> Lyrics {
        let mut results: Vec<(&'static str, Lyrics)> = Vec::with_capacity(PROVIDER_ORDER.len());
        std::thread::scope(|scope| {
            let handles: Vec<_> = PROVIDER_ORDER
                .iter()
                .map(|id| {
                    let this = self.clone();
                    let track = track.clone();
                    scope.spawn(move || (*id, this.fetch_one(id, &track)))
                })
                .collect();
            for handle in handles {
                if let Ok(pair) = handle.join() {
                    results.push(pair);
                }
            }
        });
        let mut usable: Vec<(&'static str, Lyrics)> = results
            .iter()
            .filter(|(_, lyrics)| has_text(lyrics))
            .cloned()
            .collect();
        usable.sort_by(|a, b| {
            sync_rank(&b.1)
                .cmp(&sync_rank(&a.1))
                .then_with(|| order_of(a.0).cmp(&order_of(b.0)))
        });
        let available_providers: Vec<LyricsProviderOption> =
            usable.iter().map(|(id, _)| provider_option(id)).collect();
        if let Some((_, best)) = usable.first() {
            return Lyrics {
                available_providers: Some(available_providers),
                ..best.clone()
            };
        }
        if let Some((id, _)) = results.iter().find(|(_, l)| l.kind == "instrumental") {
            return Lyrics {
                kind: "instrumental".into(),
                lines: vec![],
                provider: Some((*id).to_string()),
                message: None,
                available_providers: Some(vec![]),
            };
        }
        if let Some((id, _)) = results.iter().find(|(_, l)| l.kind == "none") {
            return Lyrics {
                kind: "none".into(),
                lines: vec![],
                provider: Some((*id).to_string()),
                message: None,
                available_providers: Some(vec![]),
            };
        }
        let (id, lyrics) = results
            .iter()
            .find(|(_, l)| l.kind == "error")
            .cloned()
            .unwrap_or_else(|| {
                (
                    PROVIDER_LRCLIB,
                    error_lyrics(PROVIDER_LRCLIB, "No lyrics provider answered."),
                )
            });
        Lyrics {
            provider: Some(id.to_string()),
            available_providers: Some(vec![]),
            ..lyrics
        }
    }

    fn fetch_one(&self, id: &str, track: &Track) -> Lyrics {
        let result = match id {
            PROVIDER_LRCLIB => self.fetch_lrclib(track),
            PROVIDER_NETEASE => self.fetch_netease(track),
            PROVIDER_APPLE => self.fetch_apple_music(track),
            PROVIDER_OVH => self.fetch_lyrics_ovh(track),
            other => Err(SpotifyError::Unsupported(format!("provider {other}"))),
        };
        match result {
            Ok(Some(mut lyrics)) => {
                lyrics.provider = Some(id.to_string());
                lyrics
            }
            Ok(None) => none_lyrics(id),
            Err(_) => error_lyrics(
                id,
                &format!("{} did not return lyrics for this track.", label_for(id)),
            ),
        }
    }

    fn get_json(&self, url: &str, headers: &[(&str, &str)]) -> SpotifyResult<Option<Value>> {
        self.rate_limit.wait_or_rate_limited()?;
        let mut req = self.http.get(url).header("accept", "application/json");
        for (key, value) in headers {
            req = req.header(*key, *value);
        }
        let res = req
            .send()
            .map_err(|e| SpotifyError::Transport(e.to_string()))?;
        let status = res.status();
        let parsed_url = reqwest::Url::parse(url).ok();
        let host = parsed_url
            .as_ref()
            .and_then(|u| u.host_str())
            .unwrap_or("lyrics");
        let log_path = parsed_url
            .as_ref()
            .map_or_else(|| "/".to_string(), |u| u.path().to_string());
        let retry_hdr = parse_retry_after(res.headers().get("retry-after"));
        crate::spotify::http::log_http_request(host, "GET", &log_path, status.as_u16(), retry_hdr);
        if status.as_u16() == 429 {
            let retry_after = retry_hdr.unwrap_or(5);
            let wait_secs = self.rate_limit.arm(retry_after);
            log_rate_limit("lyrics", retry_after, wait_secs);
            return Err(SpotifyError::RateLimited {
                status: 429,
                retry_after_secs: if wait_secs > 0 {
                    wait_secs
                } else {
                    retry_after
                },
            });
        }
        self.rate_limit.record_success();
        if status.as_u16() == 404 {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(SpotifyError::Api {
                status: status.as_u16(),
                message: status
                    .canonical_reason()
                    .unwrap_or("lyrics request failed")
                    .into(),
            });
        }
        let value: Value = res.json().map_err(|e| SpotifyError::Parse(e.to_string()))?;
        Ok(Some(value))
    }

    fn fetch_lrclib(&self, track: &Track) -> SpotifyResult<Option<Lyrics>> {
        let artist = track.artists.first().map_or("", |a| a.name.as_str());
        if track.name.trim().is_empty() || artist.trim().is_empty() {
            return Ok(None);
        }
        let exact_url = build_url(
            &format!("{}/get", self.config.lrclib_base),
            &[
                ("artist_name", artist),
                ("track_name", track.name.as_str()),
                ("album_name", track.album.name.as_str()),
                ("duration", &(track.duration_ms / 1000).to_string()),
            ],
        );
        let headers = [("Lrclib-Client", LRCLIB_CLIENT)];
        if let Some(Value::Object(map)) = self.get_json(&exact_url, &headers)? {
            let record: Option<LrclibRecord> = serde_json::from_value(Value::Object(map)).ok();
            if let Some(record) = record {
                let parsed = parse_lrclib_record(&record);
                if parsed.kind != "none" {
                    return Ok(Some(parsed));
                }
            }
        }
        let search_url = build_url(
            &format!("{}/search", self.config.lrclib_base),
            &[("track_name", track.name.as_str()), ("artist_name", artist)],
        );
        if let Some(Value::Array(items)) = self.get_json(&search_url, &headers)? {
            let records: Vec<LrclibRecord> = items
                .into_iter()
                .filter_map(|v| serde_json::from_value(v).ok())
                .collect();
            if let Some(record) = pick_lrclib_record(&records, track) {
                return Ok(Some(parse_lrclib_record(record)));
            }
        }
        Ok(None)
    }

    fn fetch_lyrics_ovh(&self, track: &Track) -> SpotifyResult<Option<Lyrics>> {
        let artist = track.artists.first().map_or("", |a| a.name.as_str());
        if track.name.trim().is_empty() || artist.trim().is_empty() {
            return Ok(None);
        }
        let url = format!(
            "{}/{}/{}",
            self.config.lyrics_ovh_base,
            percent_encode(artist),
            percent_encode(&track.name)
        );
        let Some(value) = self.get_json(&url, &[])? else {
            return Ok(None);
        };
        let raw = value.get("lyrics").and_then(Value::as_str).unwrap_or("");
        let lines = plain_lines(raw);
        if lines.is_empty() {
            return Ok(None);
        }
        Ok(Some(Lyrics {
            kind: "plain".into(),
            lines,
            provider: Some(PROVIDER_OVH.into()),
            message: None,
            available_providers: None,
        }))
    }

    fn fetch_netease(&self, track: &Track) -> SpotifyResult<Option<Lyrics>> {
        let artist = track.artists.first().map_or("", |a| a.name.as_str());
        if track.name.trim().is_empty() || artist.trim().is_empty() {
            return Ok(None);
        }
        let search_url = build_url(
            &format!("{}/search/get", self.config.netease_base),
            &[
                ("s", &format!("{} {}", track.name, artist)),
                ("type", "1"),
                ("limit", "10"),
            ],
        );
        let headers = [
            ("Referer", "https://music.163.com/"),
            (
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/124.0.0.0 Safari/537.36",
            ),
        ];
        let Some(search) = self.get_json(&search_url, &headers)? else {
            return Ok(None);
        };
        let songs: Vec<NeteaseSong> = search
            .get("result")
            .and_then(|r| r.get("songs"))
            .and_then(|s| serde_json::from_value(s.clone()).ok())
            .unwrap_or_default();
        let Some(song) = pick_netease_song(&songs, track) else {
            return Ok(None);
        };
        let Some(id) = song.id else {
            return Ok(None);
        };
        let lyric_url = build_url(
            &format!("{}/song/lyric", self.config.netease_base),
            &[
                ("id", &id.to_string()),
                ("lv", "-1"),
                ("kv", "-1"),
                ("tv", "-1"),
                ("yv", "-1"),
            ],
        );
        let Some(payload) = self.get_json(&lyric_url, &headers)? else {
            return Ok(None);
        };
        let yrc = payload
            .get("yrc")
            .and_then(|y| y.get("lyric"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !yrc.trim().is_empty() {
            let lines = parse_netease_yrc(yrc);
            if !lines.is_empty() {
                let has_words = lines
                    .iter()
                    .any(|l| l.words.as_ref().is_some_and(|w| !w.is_empty()));
                return Ok(Some(Lyrics {
                    kind: if has_words {
                        "word".into()
                    } else {
                        "line".into()
                    },
                    lines,
                    provider: Some(PROVIDER_NETEASE.into()),
                    message: None,
                    available_providers: None,
                }));
            }
        }
        let lrc = payload
            .get("lrc")
            .and_then(|l| l.get("lyric"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !lrc.trim().is_empty() {
            let lines: Vec<LyricLine> = parse_synced_lrc(lrc)
                .into_iter()
                .filter(|l| !is_credit_line(&l.text))
                .collect();
            if !lines.is_empty() {
                return Ok(Some(Lyrics {
                    kind: "line".into(),
                    lines,
                    provider: Some(PROVIDER_NETEASE.into()),
                    message: None,
                    available_providers: None,
                }));
            }
        }
        Ok(None)
    }

    fn fetch_apple_music(&self, track: &Track) -> SpotifyResult<Option<Lyrics>> {
        let artist = track.artists.first().map_or("", |a| a.name.as_str());
        if track.name.trim().is_empty() || artist.trim().is_empty() {
            return Ok(None);
        }
        let search_url = build_url(
            &self.config.itunes_base,
            &[
                ("term", &format!("{} {}", track.name, artist)),
                ("entity", "song"),
                ("limit", "10"),
                ("country", "US"),
            ],
        );
        let Some(results) = self.get_json(&search_url, &[])? else {
            return Ok(None);
        };
        let songs: Vec<ItunesSong> = results
            .get("results")
            .and_then(|r| serde_json::from_value(r.clone()).ok())
            .unwrap_or_default();
        let Some(song) = pick_itunes_song(&songs, track) else {
            return Ok(None);
        };
        let Some(track_id) = song.track_id else {
            return Ok(None);
        };
        let lyric_url = format!(
            "{}/apple-music/lyrics?id={}",
            self.config.lyrical_base, track_id
        );
        let Some(payload) = self.get_json(&lyric_url, &[])? else {
            return Ok(None);
        };
        let elrc = payload.get("elrc").and_then(Value::as_str).unwrap_or("");
        if !elrc.trim().is_empty() {
            let lines = parse_apple_enhanced_lrc(elrc);
            if !lines.is_empty() {
                let has_words = lines
                    .iter()
                    .any(|l| l.words.as_ref().is_some_and(|w| !w.is_empty()));
                return Ok(Some(Lyrics {
                    kind: if has_words {
                        "word".into()
                    } else {
                        "line".into()
                    },
                    lines,
                    provider: Some(PROVIDER_APPLE.into()),
                    message: None,
                    available_providers: None,
                }));
            }
        }
        let lrc = payload.get("lrc").and_then(Value::as_str).unwrap_or("");
        if !lrc.trim().is_empty() {
            let lines: Vec<LyricLine> = parse_synced_lrc(lrc)
                .into_iter()
                .filter(|l| !is_credit_line(&l.text))
                .collect();
            if !lines.is_empty() {
                return Ok(Some(Lyrics {
                    kind: "line".into(),
                    lines,
                    provider: Some(PROVIDER_APPLE.into()),
                    message: None,
                    available_providers: None,
                }));
            }
        }
        let plain = payload.get("plain").and_then(Value::as_str).unwrap_or("");
        if !plain.trim().is_empty() {
            let lines = plain_lines(plain);
            if !lines.is_empty() {
                return Ok(Some(Lyrics {
                    kind: "plain".into(),
                    lines,
                    provider: Some(PROVIDER_APPLE.into()),
                    message: None,
                    available_providers: None,
                }));
            }
        }
        Ok(None)
    }
}

fn label_for(id: &str) -> &str {
    match id {
        PROVIDER_LRCLIB => "LRCLIB",
        PROVIDER_NETEASE => "NetEase",
        PROVIDER_APPLE => "Apple Music",
        PROVIDER_OVH => "Lyrics.ovh",
        _ => id,
    }
}

fn provider_option(id: &str) -> LyricsProviderOption {
    LyricsProviderOption {
        id: id.to_string(),
        label: label_for(id).to_string(),
    }
}

fn order_of(id: &str) -> usize {
    PROVIDER_ORDER
        .iter()
        .position(|p| *p == id)
        .unwrap_or(usize::MAX)
}

fn sync_rank(lyrics: &Lyrics) -> u8 {
    match lyrics.kind.as_str() {
        "word" => 3,
        "line" => 2,
        "plain" => 1,
        _ => 0,
    }
}

fn has_text(lyrics: &Lyrics) -> bool {
    matches!(lyrics.kind.as_str(), "line" | "word" | "plain") && !lyrics.lines.is_empty()
}

fn none_lyrics(provider: &str) -> Lyrics {
    Lyrics {
        kind: "none".into(),
        lines: vec![],
        provider: Some(provider.into()),
        message: None,
        available_providers: None,
    }
}

fn error_lyrics(provider: &str, message: &str) -> Lyrics {
    Lyrics {
        kind: "error".into(),
        lines: vec![],
        provider: Some(provider.into()),
        message: Some(message.into()),
        available_providers: None,
    }
}

/// LRCLIB API record.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrclibRecord {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default, alias = "name")]
    pub track_name: Option<String>,
    #[serde(default)]
    pub artist_name: Option<String>,
    #[serde(default)]
    pub album_name: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub instrumental: bool,
    #[serde(default)]
    pub has_word_sync: bool,
    #[serde(default)]
    pub plain_lyrics: Option<String>,
    #[serde(default)]
    pub synced_lyrics: Option<String>,
    #[serde(default)]
    pub lyricsfile: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct NeteaseArtist {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct NeteaseAlbum {
    #[serde(default)]
    name: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseSong {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    artists: Option<Vec<NeteaseArtist>>,
    #[serde(default)]
    album: Option<NeteaseAlbum>,
    #[serde(default)]
    pub duration: Option<u64>,
}

impl NeteaseSong {
    fn title(&self) -> &str {
        self.name.as_deref().unwrap_or("")
    }

    fn artist_names(&self) -> String {
        self.artists.as_ref().map_or_default(|artists| {
            artists
                .iter()
                .filter_map(|a| a.name.as_deref())
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
    }

    fn album_title(&self) -> &str {
        self.album
            .as_ref()
            .and_then(|a| a.name.as_deref())
            .unwrap_or("")
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItunesSong {
    #[serde(default)]
    pub track_id: Option<u64>,
    #[serde(default)]
    pub track_name: Option<String>,
    #[serde(default)]
    pub artist_name: Option<String>,
    #[serde(default)]
    pub collection_name: Option<String>,
    #[serde(default)]
    pub track_time_millis: Option<u64>,
}

fn build_url(base: &str, params: &[(&str, &str)]) -> String {
    match reqwest::Url::parse_with_params(base, params) {
        Ok(url) => url.to_string(),
        Err(_) => base.to_string(),
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if keep {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn fraction_ms(frac: Option<&str>) -> u64 {
    match frac {
        None => 0,
        Some(f) if f.len() == 1 => f.parse::<u64>().unwrap_or(0) * 100,
        Some(f) if f.len() == 2 => f.parse::<u64>().unwrap_or(0) * 10,
        Some(f) => f
            .chars()
            .take(3)
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0),
    }
}

fn timestamp_ms(min: &str, sec: &str, frac: Option<&str>) -> u64 {
    min.parse::<u64>().unwrap_or(0) * 60_000
        + sec.parse::<u64>().unwrap_or(0) * 1000
        + fraction_ms(frac)
}

fn parse_time_tag(tag: &str) -> Option<u64> {
    let (min, rest) = tag.split_once(':')?;
    if min.is_empty() || !min.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (sec, frac) = match rest.find(['.', ':']) {
        Some(idx) => (&rest[..idx], Some(&rest[idx + 1..])),
        None => (rest, None),
    };
    if sec.is_empty() || !sec.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if let Some(f) = frac {
        if f.is_empty() || !f.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    Some(timestamp_ms(min, sec, frac))
}

fn finalize_lines(mut lines: Vec<LyricLine>) -> Vec<LyricLine> {
    lines.retain(|line| !line.text.trim().is_empty());
    lines.sort_by_key(|l| l.start_ms);
    let starts: Vec<u64> = lines.iter().map(|l| l.start_ms).collect();
    for (index, line) in lines.iter_mut().enumerate() {
        let min_end = line.start_ms + 1;
        let given = if line.end_ms > min_end {
            line.end_ms
        } else {
            0
        };
        let next = starts.get(index + 1).copied();
        let end = if given > 0 {
            given
        } else if let Some(next) = next.filter(|n| *n > line.start_ms) {
            next
        } else {
            line.start_ms + 6000
        };
        line.end_ms = end.max(min_end);
        if line.words.as_ref().is_some_and(Vec::is_empty) {
            line.words = None;
        }
    }
    lines
}

/// Parse standard LRC text into timed lines.
#[must_use]
pub fn parse_synced_lrc(raw: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let mut rest = raw_line.trim_start();
        let mut times = Vec::new();
        loop {
            if !rest.starts_with('[') {
                break;
            }
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some(ms) = parse_time_tag(tag) {
                times.push(ms);
                rest = &rest[close + 1..];
            } else {
                // Metadata tag such as [ar:Artist]; skip to the next tag.
                rest = &rest[close + 1..];
            }
        }
        if times.is_empty() {
            continue;
        }
        let stripped = strip_angle_tags(rest);
        let text = stripped.trim();
        if text.is_empty() {
            continue;
        }
        for start in times {
            lines.push(LyricLine {
                start_ms: start,
                end_ms: 0,
                text: text.to_string(),
                words: None,
            });
        }
    }
    finalize_lines(lines)
}

fn strip_angle_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '<' {
            let mut buf = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == '>' {
                    closed = true;
                    break;
                }
                buf.push(next);
            }
            if !closed || parse_time_tag(&buf).is_none() {
                out.push('<');
                out.push_str(&buf);
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[derive(Clone, Debug)]
struct Segment {
    text: String,
    start_ms: u64,
}

fn build_timed_words(segments: &[Segment], line_text: &str) -> Option<Vec<LyricWord>> {
    let raw_words: Vec<&str> = line_text.split_whitespace().collect();
    let mut words: Vec<LyricWord> = Vec::new();
    let mut current: Option<(String, u64)> = None;
    let push_current = |current: &mut Option<(String, u64)>, words: &mut Vec<LyricWord>| {
        if let Some((text, start)) = current.take() {
            if !text.is_empty() {
                words.push(LyricWord {
                    start_ms: start,
                    end_ms: start + 1,
                    text,
                });
            }
        }
    };
    for segment in segments {
        let mut chars = segment.text.chars().peekable();
        while let Some(c) = chars.next() {
            if c.is_whitespace() {
                push_current(&mut current, &mut words);
                while let Some(&n) = chars.peek() {
                    if n.is_whitespace() {
                        chars.next();
                    } else {
                        break;
                    }
                }
                continue;
            }
            let mut piece = String::new();
            piece.push(c);
            while let Some(&n) = chars.peek() {
                if n.is_whitespace() {
                    break;
                }
                piece.push(n);
                chars.next();
            }
            if let Some((text, _)) = current.as_mut() {
                text.push_str(&piece);
            } else {
                current = Some((piece, segment.start_ms));
            }
            if chars.peek().is_some_and(|n| n.is_whitespace()) {
                push_current(&mut current, &mut words);
            }
        }
    }
    push_current(&mut current, &mut words);
    if words.len() != raw_words.len() {
        return None;
    }
    for (word, raw) in words.iter_mut().zip(raw_words) {
        word.text = raw.to_string();
    }
    Some(words)
}

fn parse_words_from_segments(segments: &[Segment], line_end: u64) -> Option<Vec<LyricWord>> {
    let line_text: String = segments.iter().map(|s| s.text.as_str()).collect();
    let line_text = line_text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line_text.is_empty() {
        return None;
    }
    let mut words = build_timed_words(segments, &line_text)?;
    for index in 0..words.len() {
        if let Some(next) = words.get(index + 1).map(|w| w.start_ms) {
            words[index].end_ms = next;
        } else {
            words[index].end_ms = line_end.max(words[index].start_ms + 1);
        }
    }
    Some(words)
}

/// Parse enhanced LRC with `<mm:ss.xx>` word tags.
#[must_use]
pub fn parse_enhanced_lrc(raw: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let trimmed = raw_line.trim_start();
        let Some(rest) = trimmed.strip_prefix('[') else {
            continue;
        };
        let Some(close) = rest.find(']') else {
            continue;
        };
        let Some(start) = parse_time_tag(&rest[..close]) else {
            continue;
        };
        let rest = &rest[close + 1..];
        let mut segments: Vec<Segment> = Vec::new();
        let mut cursor = 0usize;
        let mut found_tag = false;
        while cursor < rest.len() {
            let Some(rel_open) = rest[cursor..].find('<') else {
                break;
            };
            let open = cursor + rel_open;
            let Some(rel_close) = rest[open..].find('>') else {
                break;
            };
            let close = open + rel_close;
            let tag = &rest[open + 1..close];
            if let Some(ts) = parse_time_tag(tag) {
                found_tag = true;
                let text_start = close + 1;
                let next_open = rest[text_start..]
                    .find('<')
                    .map_or(rest.len(), |rel| text_start + rel);
                let text = &rest[text_start..next_open];
                if !text.is_empty() {
                    segments.push(Segment {
                        text: text.to_string(),
                        start_ms: ts,
                    });
                }
                cursor = next_open;
            } else {
                cursor = close + 1;
            }
        }
        if found_tag {
            let line_text = segments
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            if line_text.is_empty() {
                continue;
            }
            let words = parse_words_from_segments(&segments, start);
            lines.push(LyricLine {
                start_ms: start,
                end_ms: 0,
                text: line_text,
                words,
            });
        } else {
            let text = strip_angle_tags(rest).trim().to_string();
            if text.is_empty() {
                continue;
            }
            lines.push(LyricLine {
                start_ms: start,
                end_ms: 0,
                text,
                words: None,
            });
        }
    }
    finalize_lines(lines)
}

fn unquote_yaml(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        return trimmed[1..trimmed.len() - 1].replace("''", "'");
    }
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        if let Ok(serde_json::Value::String(text)) = serde_json::from_str(trimmed) {
            return text;
        }
        return trimmed[1..trimmed.len() - 1].to_string();
    }
    trimmed.to_string()
}

/// Parse LRCLIB `lyricsfile` YAML into lines with word timing.
#[must_use]
pub fn parse_lyricsfile(raw: &str) -> (Vec<LyricLine>, bool) {
    struct DraftWord {
        text: String,
        start_ms: Option<u64>,
    }
    struct DraftLine {
        text: String,
        start_ms: Option<u64>,
        end_ms: Option<u64>,
        words: Vec<DraftWord>,
    }
    let mut drafts: Vec<DraftLine> = Vec::new();
    let mut in_words = false;
    for raw_line in raw.lines() {
        if let Some(rest) = raw_line.strip_prefix("- text:") {
            drafts.push(DraftLine {
                text: unquote_yaml(rest).trim().to_string(),
                start_ms: None,
                end_ms: None,
                words: Vec::new(),
            });
            in_words = false;
            continue;
        }
        if raw_line.trim() == "words:" {
            in_words = true;
            continue;
        }
        if in_words && raw_line.starts_with(' ') {
            if let Some(idx) = raw_line.find("- text:") {
                if let Some(line) = drafts.last_mut() {
                    line.words.push(DraftWord {
                        text: unquote_yaml(&raw_line[idx + "- text:".len()..])
                            .trim()
                            .to_string(),
                        start_ms: None,
                    });
                }
                continue;
            }
        }
        let trimmed = raw_line.trim();
        if let Some(value) = trimmed.strip_prefix("start_ms:") {
            let Ok(ms) = value.trim().parse::<f64>() else {
                continue;
            };
            let ms = ms.max(0.0).round() as u64;
            if let Some(line) = drafts.last_mut() {
                if in_words {
                    if let Some(word) = line.words.last_mut() {
                        word.start_ms = Some(ms);
                    }
                } else {
                    line.start_ms = Some(ms);
                }
            }
            continue;
        }
        if let Some(value) = trimmed.strip_prefix("end_ms:") {
            if !in_words {
                if let (Some(line), Ok(ms)) = (drafts.last_mut(), value.trim().parse::<f64>()) {
                    line.end_ms = Some(ms.max(0.0).round() as u64);
                }
            }
        }
    }
    let mut lines = Vec::new();
    let mut has_words = false;
    for draft in drafts {
        let text = draft.text.trim().to_string();
        if text.is_empty() {
            continue;
        }
        let start = draft.start_ms.unwrap_or(0);
        let end = draft.end_ms.unwrap_or(0);
        let raw_words: Vec<&str> = text.split_whitespace().collect();
        let mut words = None;
        let cleaned: Vec<(String, Option<u64>)> = draft
            .words
            .into_iter()
            .map(|w| {
                (
                    w.text
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect::<String>(),
                    w.start_ms,
                )
            })
            .filter(|(w, _)| !w.is_empty())
            .collect();
        if !cleaned.is_empty() && cleaned.len() == raw_words.len() {
            let mut built = Vec::with_capacity(cleaned.len());
            for (index, (_, word_start)) in cleaned.iter().enumerate() {
                let ws = word_start.unwrap_or(start);
                let next = cleaned.get(index + 1).and_then(|(_, s)| *s);
                let we = if let Some(next) = next.filter(|n| *n > ws) {
                    next
                } else if end > ws {
                    end
                } else {
                    ws + 400
                };
                built.push(LyricWord {
                    start_ms: ws,
                    end_ms: we.max(ws + 1),
                    text: raw_words[index].to_string(),
                });
            }
            has_words = true;
            words = Some(built);
        }
        lines.push(LyricLine {
            start_ms: start,
            end_ms: end,
            text,
            words,
        });
    }
    (finalize_lines(lines), has_words)
}

fn plain_lines(raw: &str) -> Vec<LyricLine> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_credit_line(line))
        .map(|text| LyricLine {
            start_ms: 0,
            end_ms: 0,
            text: text.to_string(),
            words: None,
        })
        .collect()
}

/// Convert an LRCLIB record into the normalized lyrics model.
#[must_use]
pub fn parse_lrclib_record(record: &LrclibRecord) -> Lyrics {
    let provider = Some(PROVIDER_LRCLIB.to_string());
    if record.instrumental {
        return Lyrics {
            kind: "instrumental".into(),
            lines: vec![],
            provider,
            message: None,
            available_providers: None,
        };
    }
    if let Some(file) = record
        .lyricsfile
        .as_deref()
        .filter(|f| !f.trim().is_empty())
    {
        let (lines, has_words) = parse_lyricsfile(file);
        if has_words && !lines.is_empty() {
            return Lyrics {
                kind: "word".into(),
                lines,
                provider,
                message: None,
                available_providers: None,
            };
        }
    }
    if let Some(synced) = record
        .synced_lyrics
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let lines = parse_synced_lrc(synced);
        if !lines.is_empty() {
            return Lyrics {
                kind: "line".into(),
                lines,
                provider,
                message: None,
                available_providers: None,
            };
        }
    }
    if let Some(plain) = record
        .plain_lyrics
        .as_deref()
        .filter(|p| !p.trim().is_empty())
    {
        let lines = plain_lines(plain);
        if !lines.is_empty() {
            return Lyrics {
                kind: "plain".into(),
                lines,
                provider,
                message: None,
                available_providers: None,
            };
        }
    }
    none_lyrics(PROVIDER_LRCLIB)
}

/// Parse `NetEase` YRC lines with word timing.
#[must_use]
pub fn parse_netease_yrc(raw: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in raw.lines() {
        let trimmed = raw_line.trim();
        let Some(rest) = trimmed.strip_prefix('[') else {
            continue;
        };
        let Some(close) = rest.find(']') else {
            continue;
        };
        let header = &rest[..close];
        let Some((start_str, dur_str)) = header.split_once(',') else {
            continue;
        };
        let (Ok(start), Ok(dur)) = (start_str.parse::<u64>(), dur_str.parse::<u64>()) else {
            continue;
        };
        let body = &rest[close + 1..];
        let mut segments: Vec<Segment> = Vec::new();
        let mut cursor = 0usize;
        while cursor < body.len() {
            let Some(rel_open) = body[cursor..].find('(') else {
                break;
            };
            let open = cursor + rel_open;
            let Some(rel_close) = body[open..].find(')') else {
                break;
            };
            let close_tag = open + rel_close;
            let tag = &body[open + 1..close_tag];
            let parts: Vec<&str> = tag.split(',').collect();
            if parts.len() >= 2 {
                if let (Ok(seg_start), Ok(_seg_dur)) =
                    (parts[0].parse::<u64>(), parts[1].parse::<u64>())
                {
                    let text_start = close_tag + 1;
                    let next_open = body[text_start..]
                        .find('(')
                        .map_or(body.len(), |rel| text_start + rel);
                    let text = &body[text_start..next_open];
                    if !text.is_empty() {
                        segments.push(Segment {
                            text: text.to_string(),
                            start_ms: seg_start,
                        });
                    }
                    cursor = next_open;
                    continue;
                }
            }
            cursor = close_tag + 1;
        }
        let text = segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.is_empty() || is_credit_line(&text) {
            continue;
        }
        let line_end = (start + dur).max(start + 1);
        let words = parse_words_from_segments(&segments, line_end);
        lines.push(LyricLine {
            start_ms: start,
            end_ms: line_end,
            text,
            words,
        });
    }
    lines
}

/// Parse Apple Music enhanced LRC.
#[must_use]
pub fn parse_apple_enhanced_lrc(raw: &str) -> Vec<LyricLine> {
    parse_enhanced_lrc(raw)
        .into_iter()
        .filter(|l| !is_credit_line(&l.text))
        .collect()
}

/// Pick the best LRCLIB search record for a track.
#[must_use]
pub fn pick_lrclib_record<'a>(
    records: &'a [LrclibRecord],
    track: &Track,
) -> Option<&'a LrclibRecord> {
    let title = track.name.as_str();
    let artists: Vec<String> = track.artists.iter().map(|a| a.name.clone()).collect();
    let mut best: Option<(&LrclibRecord, f64)> = None;
    for record in records {
        let name = record.track_name.as_deref().unwrap_or("");
        let rec_artist = record.artist_name.as_deref().unwrap_or("");
        let title_score = text_coverage(title, name);
        if title_score < 0.5 || !artist_matches(&artists, rec_artist) {
            continue;
        }
        let rec_duration = record.duration.unwrap_or(0.0);
        let delta = if track.duration_ms > 0 && rec_duration > 0.0 {
            (track.duration_ms as f64 / 1000.0 - rec_duration).abs()
        } else {
            0.0
        };
        if delta > 12.0 {
            continue;
        }
        let quality = if record.instrumental {
            0.0
        } else if record
            .lyricsfile
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            3.0
        } else if record
            .synced_lyrics
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            2.0
        } else if record
            .plain_lyrics
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            1.0
        } else {
            0.0
        };
        if quality == 0.0 {
            continue;
        }
        let score = title_score * 4.0 + 3.0 + quality * 3.0 - delta.min(12.0) * 0.35
            + if record.has_word_sync && quality >= 2.0 {
                0.5
            } else {
                0.0
            };
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((record, score));
        }
    }
    best.map(|(record, _)| record)
}

fn pick_netease_song<'a>(songs: &'a [NeteaseSong], track: &Track) -> Option<&'a NeteaseSong> {
    let artists: Vec<String> = track.artists.iter().map(|a| a.name.clone()).collect();
    let mut best: Option<(&NeteaseSong, f64)> = None;
    for song in songs {
        if song.id.is_none() || song.name.is_none() {
            continue;
        }
        let title_score = text_coverage(&track.name, song.title());
        if title_score < 0.5 || !artist_matches(&artists, &song.artist_names()) {
            continue;
        }
        let duration = song.duration.unwrap_or(0) as f64;
        let delta = if track.duration_ms > 0 && duration > 0.0 {
            (track.duration_ms as f64 - duration).abs() / 1000.0
        } else {
            0.0
        };
        if delta > 12.0 {
            continue;
        }
        let album = song.album_title();
        let album_bonus = if !album.is_empty()
            && !track.album.name.is_empty()
            && text_coverage(&track.album.name, album) >= 0.8
        {
            0.5
        } else {
            0.0
        };
        let score = title_score * 4.0 + 3.0 + album_bonus - delta.min(12.0) * 0.25;
        if best.is_none_or(|(_, s)| score > s) {
            best = Some((song, score));
        }
    }
    best.map(|(song, _)| song)
}

fn pick_itunes_song<'a>(songs: &'a [ItunesSong], track: &Track) -> Option<&'a ItunesSong> {
    let artists: Vec<String> = track.artists.iter().map(|a| a.name.clone()).collect();
    let mut best: Option<(&ItunesSong, f64)> = None;
    for song in songs {
        if song.track_id.is_none() {
            continue;
        }
        let title = song.track_name.as_deref().unwrap_or("");
        let title_score = text_coverage(&track.name, title);
        if title_score < 0.5 || !artist_matches(&artists, song.artist_name.as_deref().unwrap_or(""))
        {
            continue;
        }
        let delta = if track.duration_ms > 0 && song.track_time_millis.unwrap_or(0) > 0 {
            (track.duration_ms as f64 - song.track_time_millis.unwrap_or(0) as f64).abs() / 1000.0
        } else {
            0.0
        };
        if delta > 12.0 {
            continue;
        }
        let album_bonus = match (song.collection_name.as_deref(), track.album.name.as_str()) {
            (Some(album), expected)
                if !album.is_empty()
                    && !expected.is_empty()
                    && text_coverage(expected, album) >= 0.8 =>
            {
                0.5
            }
            _ => 0.0,
        };
        let score = title_score * 4.0 + 3.0 + album_bonus - delta.min(12.0) * 0.25;
        if best.is_none_or(|(_, s)| score > s) {
            best = Some((song, score));
        }
    }
    best.map(|(song, _)| song)
}

/// Normalize text for title and artist comparison.
#[must_use]
pub fn normalize_lyrics_text(value: &str) -> String {
    let mut cleaned = String::with_capacity(value.len());
    let mut depth_paren = 0u32;
    let mut depth_bracket = 0u32;
    for c in value.to_lowercase().chars() {
        match c {
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            '[' => depth_bracket += 1,
            ']' => depth_bracket = depth_bracket.saturating_sub(1),
            _ if depth_paren == 0 && depth_bracket == 0 => cleaned.push(c),
            _ => {}
        }
    }
    let mut tokens: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in cleaned.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else if !word.is_empty() {
            tokens.push(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        tokens.push(word);
    }
    if let Some(cut) = tokens
        .iter()
        .position(|t| matches!(t.as_str(), "feat" | "ft" | "featuring" | "with"))
    {
        tokens.truncate(cut);
    }
    tokens.join(" ")
}

fn lyrics_tokens(value: &str) -> Vec<String> {
    normalize_lyrics_text(value)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn text_coverage(expected: &str, candidate: &str) -> f64 {
    let wanted = lyrics_tokens(expected);
    let found: BTreeSet<String> = lyrics_tokens(candidate).into_iter().collect();
    if wanted.is_empty() || found.is_empty() {
        return 0.0;
    }
    let common = wanted.iter().filter(|t| found.contains(*t)).count();
    common as f64 / wanted.len() as f64
}

fn artist_matches(expected: &[String], candidate: &str) -> bool {
    if expected.is_empty() {
        return true;
    }
    let cand_tokens: BTreeSet<String> = lyrics_tokens(candidate).into_iter().collect();
    if cand_tokens.is_empty() {
        return false;
    }
    let joined = normalize_lyrics_text(candidate);
    expected.iter().any(|artist| {
        let norm = normalize_lyrics_text(artist);
        if norm.is_empty() {
            return false;
        }
        if joined.contains(&norm) {
            return true;
        }
        let wanted = lyrics_tokens(artist);
        !wanted.is_empty() && wanted.iter().all(|t| cand_tokens.contains(t))
    })
}

/// Detect a credit line that should not be shown as a lyric.
#[must_use]
pub fn is_credit_line(text: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "lyrics by",
        "written by",
        "composed by",
        "produced by",
        "arranged by",
        "mixed by",
        "mastered by",
        "producer",
        "composer",
        "arranger",
    ];
    const CJK_PREFIXES: &[&str] = &[
        "作词",
        "作曲",
        "编曲",
        "制作人",
        "制作",
        "监制",
        "混音",
        "母带",
        "录音",
        "吉他",
        "贝斯",
        "鼓",
        "弦乐",
        "和声",
        "出品",
        "发行",
        "词",
        "曲",
        "演唱",
    ];
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_lowercase();
    for prefix in PREFIXES {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let rest = rest.trim_start();
            if rest.starts_with(':') || rest.starts_with('：') {
                return true;
            }
        }
    }
    for prefix in CJK_PREFIXES {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let rest = rest.trim_start();
            if rest.starts_with(':') || rest.starts_with('：') {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ArtistRef, TrackAlbum};

    fn sample_track() -> Track {
        Track {
            id: "t1".into(),
            uri: "spotify:track:t1".into(),
            name: "Neon Weather".into(),
            artists: vec![ArtistRef {
                id: "a1".into(),
                uri: "spotify:artist:a1".into(),
                name: "Nova Hart".into(),
                avatar: None,
            }],
            album: TrackAlbum {
                id: "al1".into(),
                uri: "spotify:album:al1".into(),
                name: "Glass Hours".into(),
                cover: String::new(),
            },
            cover: String::new(),
            duration_ms: 200_000,
            explicit: false,
            is_local: false,
            is_playable: true,
            added_at: None,
            popularity: None,
            is_liked: None,
        }
    }

    #[test]
    fn parses_synced_lrc_with_repeated_timestamps_and_ends() {
        let raw = "[ar:Nova Hart]\n[00:01.00]First line\n[00:05.50][00:12.25]Second line\n[00:20.123]Third line";
        let lines = parse_synced_lrc(raw);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].start_ms, 1000);
        assert_eq!(lines[0].end_ms, 5500);
        assert_eq!(lines[1].start_ms, 5500);
        assert_eq!(lines[1].end_ms, 12250);
        assert_eq!(lines[2].start_ms, 12250);
        assert_eq!(lines[2].end_ms, 20123);
        assert_eq!(lines[3].text, "Third line");
    }

    #[test]
    fn parses_lrclib_lyricsfile_words() {
        let raw = "- text: Neon weather\n  start_ms: 1000\n  end_ms: 4000\n  words:\n    - text: Neon\n      start_ms: 1000\n    - text: weather\n      start_ms: 2200\n- text: Quiet hours\n  start_ms: 4100\n  end_ms: 6000\n";
        let (lines, has_words) = parse_lyricsfile(raw);
        assert!(has_words);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].words.as_ref().unwrap().len(), 2);
        assert_eq!(lines[0].words.as_ref().unwrap()[1].start_ms, 2200);
        assert_eq!(lines[0].end_ms, 4000);
    }

    #[test]
    fn parses_enhanced_lrc_word_timing() {
        let raw = "[00:01.00]<00:01.00>Hello <00:01.50>world\n[00:03.00]Plain line";
        let lines = parse_enhanced_lrc(raw);
        assert_eq!(lines.len(), 2);
        let words = lines[0].words.as_ref().unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Hello");
        assert_eq!(words[1].start_ms, 1500);
        assert_eq!(lines[1].words, None);
    }

    #[test]
    fn parses_netease_yrc() {
        let raw = "[1200,3000](1200,500,0)Hello (1700,800,0)world";
        let lines = parse_netease_yrc(raw);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].start_ms, 1200);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].words.as_ref().unwrap().len(), 2);
    }

    #[test]
    fn lrclib_record_prefers_words_then_synced_then_plain() {
        let base = LrclibRecord {
            track_name: Some("Neon Weather".into()),
            artist_name: Some("Nova Hart".into()),
            duration: Some(200.0),
            ..Default::default()
        };
        let inst = LrclibRecord {
            instrumental: true,
            ..base.clone()
        };
        assert_eq!(parse_lrclib_record(&inst).kind, "instrumental");
        let plain = LrclibRecord {
            plain_lyrics: Some("Line one\nLine two".into()),
            ..base.clone()
        };
        let parsed = parse_lrclib_record(&plain);
        assert_eq!(parsed.kind, "plain");
        assert_eq!(parsed.lines.len(), 2);
        let synced = LrclibRecord {
            synced_lyrics: Some("[00:01.00]Hello\n[00:04.00]World".into()),
            plain_lyrics: plain.plain_lyrics.clone(),
            ..base.clone()
        };
        assert_eq!(parse_lrclib_record(&synced).kind, "line");
        let words = LrclibRecord {
            lyricsfile: Some(
                "- text: Hello world\n  start_ms: 1000\n  end_ms: 4000\n  words:\n    - text: Hello\n      start_ms: 1000\n    - text: world\n      start_ms: 2000\n".into(),
            ),
            ..base
        };
        assert_eq!(parse_lrclib_record(&words).kind, "word");
    }

    #[test]
    fn picks_best_matching_lrclib_record() {
        let track = sample_track();
        let wrong_artist = LrclibRecord {
            track_name: Some("Neon Weather".into()),
            artist_name: Some("Other Band".into()),
            synced_lyrics: Some("[00:01.00]Hello".into()),
            duration: Some(200.0),
            ..Default::default()
        };
        let wrong_duration = LrclibRecord {
            track_name: Some("Neon Weather".into()),
            artist_name: Some("Nova Hart".into()),
            synced_lyrics: Some("[00:01.00]Hello".into()),
            duration: Some(260.0),
            ..Default::default()
        };
        let good = LrclibRecord {
            track_name: Some("Neon Weather".into()),
            artist_name: Some("Nova Hart".into()),
            synced_lyrics: Some("[00:01.00]Hello".into()),
            duration: Some(200.0),
            ..Default::default()
        };
        let records = vec![wrong_artist, wrong_duration, good.clone()];
        let picked = pick_lrclib_record(&records, &track).unwrap();
        assert_eq!(picked.synced_lyrics, good.synced_lyrics);
    }

    #[test]
    fn credit_lines_and_text_normalization() {
        assert!(is_credit_line("Lyrics by: Someone"));
        assert!(is_credit_line("作词：Someone"));
        assert!(!is_credit_line("Lyrics are just words"));
        assert_eq!(
            normalize_lyrics_text("Neon Weather (feat. Guest) [Live]"),
            "neon weather"
        );
        assert_eq!(text_coverage("Neon Weather", "neon weather"), 1.0);
        assert!(artist_matches(&["Nova Hart".into()], "Nova Hart, Guest"));
    }

    #[test]
    fn local_track_returns_none() {
        let service = LyricsService::new(SpotifyConfig::default().normalized());
        let mut track = sample_track();
        track.is_local = true;
        assert_eq!(service.fetch(&track, None).kind, "none");
        assert_eq!(service.fetch(&track, Some("bogus")).kind, "none");
        track.is_local = false;
        assert_eq!(service.fetch(&track, Some("bogus")).kind, "error");
    }
}
