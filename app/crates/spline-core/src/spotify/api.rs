//! Spotify Web API endpoints mapped to Spline models.

use std::collections::{BTreeMap, HashMap, HashSet};

use base64::Engine as _;
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};

use crate::models::*;
use crate::spotify::config::{SpotifyConfig, WEB_API_SCOPES};
use crate::spotify::error::{SpotifyError, SpotifyResult};
use crate::spotify::http::ApiClient;
use crate::spotify::lyrics;

/// Deserialize a field as `Option<T>` and use `T::default()` for JSON null.
/// Spotify sometimes sends `null` for array fields such as `images`, `tracks`,
/// `items`, `artists`, and `genres`.
fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

const PAGE_LIMIT: u32 = 50;
const MAX_PAGES: usize = 40;
/// Search `limit` maximum after the Feb 2026 Web API change.
const SEARCH_LIMIT_MAX: u32 = 10;
/// Show episodes and audiobook chapters page limit maximum.
const PAGED_SECTION_LIMIT_MAX: u32 = 50;
/// Maximum playlist cover JPEG size accepted by Spotify.
pub const PLAYLIST_COVER_MAX_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Default, Deserialize)]
struct WireImage {
    #[serde(default)]
    url: String,
}

fn image_url(images: &[WireImage]) -> String {
    images.first().map_or_default(|i| i.url.clone())
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireArtist {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
    #[serde(default)]
    followers: Option<WireFollowers>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    genres: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireFollowers {
    #[serde(default)]
    total: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireUser {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
    #[serde(default)]
    followers: Option<WireFollowers>,
    #[serde(default)]
    product: Option<String>,
}

impl WireUser {
    fn to_ref(&self) -> UserRef {
        UserRef {
            id: self.id.clone(),
            uri: self
                .uri
                .clone()
                .unwrap_or_else(|| format!("spotify:user:{}", self.id)),
            name: self
                .display_name
                .clone()
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| self.id.clone()),
            avatar: image_url(&self.images),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireAlbum {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    artists: Vec<WireArtist>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    album_type: Option<String>,
    #[serde(default)]
    total_tracks: Option<u32>,
    #[serde(default)]
    tracks: Option<WirePaging<WireTrack>>,
}

impl WireAlbum {
    fn cover(&self) -> String {
        image_url(&self.images)
    }

    fn year(&self) -> u32 {
        self.release_date
            .as_deref()
            .and_then(|d| d.get(0..4))
            .and_then(|y| y.parse::<u32>().ok())
            .unwrap_or(0)
    }

    fn to_album(&self, is_liked: Option<bool>) -> Album {
        Album {
            id: self.id.clone(),
            uri: self
                .uri
                .clone()
                .unwrap_or_else(|| format!("spotify:album:{}", self.id)),
            name: self.name.clone(),
            artists: self.artists.iter().map(artist_ref).collect(),
            cover: self.cover(),
            year: self.year(),
            release_date: self.release_date.clone(),
            album_type: self.album_type.clone().unwrap_or_else(|| "album".into()),
            track_count: self
                .total_tracks
                .or_else(|| self.tracks.as_ref().and_then(|p| p.total))
                .or_else(|| self.tracks.as_ref().map(|p| p.items.len() as u32))
                .unwrap_or(0),
            duration_ms: None,
            is_liked,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireTrack {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    artists: Vec<WireArtist>,
    #[serde(default)]
    album: Option<Box<WireAlbum>>,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    explicit: bool,
    #[serde(default)]
    is_local: bool,
    #[serde(default)]
    is_playable: Option<bool>,
    #[serde(default)]
    popularity: Option<u32>,
    #[serde(default)]
    disc_number: Option<u32>,
}

fn artist_ref(a: &WireArtist) -> ArtistRef {
    ArtistRef {
        id: a.id.clone(),
        uri: a
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:artist:{}", a.id)),
        name: a.name.clone(),
        avatar: if a.images.is_empty() {
            None
        } else {
            Some(image_url(&a.images))
        },
    }
}

fn to_track(
    wire: &WireTrack,
    album_override: Option<&WireAlbum>,
    added_at: Option<u64>,
    is_liked: Option<bool>,
) -> Track {
    let id = wire
        .id
        .clone()
        .or_else(|| {
            wire.uri
                .as_deref()
                .and_then(|u| u.rsplit(':').next())
                .map(str::to_string)
        })
        .unwrap_or_default();
    let uri = wire
        .uri
        .clone()
        .unwrap_or_else(|| format!("spotify:track:{id}"));
    let album_wire = wire.album.as_deref().or(album_override);
    let album = match album_wire {
        Some(a) => TrackAlbum {
            id: a.id.clone(),
            uri: a
                .uri
                .clone()
                .unwrap_or_else(|| format!("spotify:album:{}", a.id)),
            name: a.name.clone(),
            cover: a.cover(),
        },
        None => TrackAlbum {
            id: String::new(),
            uri: String::new(),
            name: String::new(),
            cover: String::new(),
        },
    };
    let cover = if album.cover.is_empty() {
        album_wire.map_or_default(WireAlbum::cover)
    } else {
        album.cover.clone()
    };
    Track {
        id,
        uri,
        name: wire.name.clone().unwrap_or_default(),
        artists: wire.artists.iter().map(artist_ref).collect(),
        album,
        cover,
        duration_ms: wire.duration_ms.unwrap_or(0),
        explicit: wire.explicit,
        is_local: wire.is_local,
        is_playable: wire.is_playable.unwrap_or(true),
        added_at,
        popularity: wire.popularity,
        is_liked,
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
struct WirePaging<T> {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    items: Vec<Option<T>>,
    #[serde(default)]
    next: Option<String>,
    #[serde(default)]
    total: Option<u32>,
    #[serde(default)]
    offset: Option<u32>,
    #[serde(default)]
    limit: Option<u32>,
}

impl<T> WirePaging<T> {
    fn present(self) -> Vec<T> {
        self.items.into_iter().flatten().collect()
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireSavedTrack {
    #[serde(default)]
    added_at: Option<String>,
    #[serde(default)]
    track: Option<WireTrack>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireSavedAlbum {
    #[serde(default)]
    album: Option<WireAlbum>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WirePlaylist {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    owner: Option<WireUser>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
    #[serde(default)]
    tracks: Option<WirePaging<WirePlaylistTrack>>,
    #[serde(default)]
    items: Option<WirePaging<WirePlaylistTrack>>,
    #[serde(default)]
    public: Option<bool>,
    #[serde(default)]
    collaborative: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WirePlaylistTrack {
    #[serde(default)]
    track: Option<WireTrack>,
}

impl WirePlaylist {
    /// Pick the playlist track page. Old responses use `tracks`, new
    /// responses use `items`, and some responses include both keys. Never
    /// alias both keys to one serde field: serde rejects duplicate fields.
    fn tracks_page(&self) -> Option<&WirePaging<WirePlaylistTrack>> {
        let tracks_has_content = self.tracks.as_ref().is_some_and(|page| {
            page.items.iter().flatten().next().is_some()
                || page.next.is_some()
                || page.total.is_some_and(|total| total > 0)
        });
        if tracks_has_content {
            return self.tracks.as_ref();
        }
        if self.items.is_some() {
            return self.items.as_ref();
        }
        self.tracks.as_ref()
    }

    fn to_playlist(&self, me_id: Option<&str>, is_liked: Option<bool>) -> Playlist {
        let owner = self.owner.as_ref().map_or(
            UserRef {
                id: "spotify".into(),
                uri: "spotify:user:spotify".into(),
                name: "Spotify".into(),
                avatar: String::new(),
            },
            WireUser::to_ref,
        );
        let owned = me_id.is_some_and(|me| owner.id == me);
        let track_count = self
            .tracks_page()
            .and_then(|t| t.total)
            .or_else(|| self.tracks.as_ref().and_then(|t| t.total))
            .or_else(|| self.items.as_ref().and_then(|t| t.total))
            .or_else(|| {
                self.tracks_page()
                    .map(|t| t.items.iter().flatten().count() as u32)
            })
            .unwrap_or(0);
        Playlist {
            id: self.id.clone(),
            uri: self
                .uri
                .clone()
                .unwrap_or_else(|| format!("spotify:playlist:{}", self.id)),
            name: self.name.clone(),
            description: self.description.clone(),
            owner,
            cover: image_url(&self.images),
            track_count,
            duration_ms: None,
            is_owned: owned,
            is_public: self.public,
            is_external: Some(!owned && !self.collaborative),
            is_liked,
            is_local_files: None,
        }
    }
}

fn to_show(wire: &WireShow, is_saved: Option<bool>) -> Show {
    let id = if wire.id.is_empty() {
        wire.uri
            .as_deref()
            .and_then(|u| u.rsplit(':').next())
            .unwrap_or_default()
            .to_string()
    } else {
        wire.id.clone()
    };
    Show {
        id: id.clone(),
        uri: wire
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:show:{id}")),
        name: wire.name.clone(),
        publisher: wire.publisher.clone(),
        cover: image_url(&wire.images),
        description: if wire.description.is_empty() {
            None
        } else {
            Some(wire.description.clone())
        },
        explicit: wire.explicit,
        total_episodes: wire.total_episodes.unwrap_or_else(|| {
            wire.episodes
                .as_ref()
                .and_then(|p| p.total)
                .unwrap_or_default()
        }),
        languages: wire.languages.clone(),
        is_saved,
    }
}

fn show_from_ref(reference: &WireShowRef) -> Show {
    Show {
        id: reference.id.clone(),
        uri: reference
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:show:{}", reference.id)),
        name: reference.name.clone(),
        publisher: reference.publisher.clone(),
        cover: image_url(&reference.images),
        description: None,
        explicit: false,
        total_episodes: 0,
        languages: vec![],
        is_saved: None,
    }
}

fn to_episode(wire: &WireEpisode, is_saved: Option<bool>) -> Episode {
    let id = if wire.id.is_empty() {
        wire.uri
            .as_deref()
            .and_then(|u| u.rsplit(':').next())
            .unwrap_or_default()
            .to_string()
    } else {
        wire.id.clone()
    };
    let show = wire.show.as_ref();
    let cover = {
        let own = image_url(&wire.images);
        if own.is_empty() {
            show.map_or_else(String::new, |s| image_url(&s.images))
        } else {
            own
        }
    };
    let (is_played, resume_position_ms) =
        wire.resume_point.as_ref().map_or((None, None), |point| {
            (point.fully_played, point.resume_position_ms)
        });
    Episode {
        id: id.clone(),
        uri: wire
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:episode:{id}")),
        name: wire.name.clone(),
        description: wire.description.clone(),
        show_id: show.map_or_default(|s| s.id.clone()),
        show_name: show.map_or_default(|s| s.name.clone()),
        publisher: show.map_or_default(|s| s.publisher.clone()),
        cover,
        duration_ms: wire.duration_ms.unwrap_or(0),
        release_date: wire.release_date.clone(),
        release_date_ms: wire
            .release_date
            .as_deref()
            .and_then(parse_rfc3339_ms)
            .or_else(|| wire.release_date.as_deref().and_then(parse_release_date_ms)),
        explicit: wire.explicit,
        is_playable: wire.is_playable.unwrap_or(true),
        is_externally_hosted: wire.is_externally_hosted,
        is_played,
        resume_position_ms,
        is_saved,
    }
}

fn parse_release_date_ms(raw: &str) -> Option<u64> {
    // Spotify release_date is YYYY, YYYY-MM, or YYYY-MM-DD.
    let padded = match raw.len() {
        4 => format!("{raw}-01-01T00:00:00Z"),
        7 => format!("{raw}-01T00:00:00Z"),
        10 => format!("{raw}T00:00:00Z"),
        _ => return parse_rfc3339_ms(raw),
    };
    parse_rfc3339_ms(&padded)
}

fn to_audiobook(wire: &WireAudiobook, is_saved: Option<bool>) -> Audiobook {
    let id = if wire.id.is_empty() {
        wire.uri
            .as_deref()
            .and_then(|u| u.rsplit(':').next())
            .unwrap_or_default()
            .to_string()
    } else {
        wire.id.clone()
    };
    Audiobook {
        id: id.clone(),
        uri: wire
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:audiobook:{id}")),
        name: wire.name.clone(),
        authors: wire
            .authors
            .iter()
            .map(|a| a.name.clone())
            .filter(|name| !name.is_empty())
            .collect(),
        narrators: wire
            .narrators
            .iter()
            .map(|n| n.name.clone())
            .filter(|name| !name.is_empty())
            .collect(),
        publisher: wire.publisher.clone(),
        cover: image_url(&wire.images),
        description: if wire.description.is_empty() {
            None
        } else {
            Some(wire.description.clone())
        },
        explicit: wire.explicit,
        total_chapters: wire.total_chapters.unwrap_or_else(|| {
            wire.chapters
                .as_ref()
                .and_then(|p| p.total)
                .unwrap_or_default()
        }),
        edition: wire.edition.clone(),
        languages: wire.languages.clone(),
        is_saved,
    }
}

fn to_chapter(wire: &WireChapter) -> Chapter {
    let id = if wire.id.is_empty() {
        wire.uri
            .as_deref()
            .and_then(|u| u.rsplit(':').next())
            .unwrap_or_default()
            .to_string()
    } else {
        wire.id.clone()
    };
    let book = wire.audiobook.as_ref();
    let cover = {
        let own = image_url(&wire.images);
        if own.is_empty() {
            book.map_or_else(String::new, |b| image_url(&b.images))
        } else {
            own
        }
    };
    let (is_played, resume_position_ms) =
        wire.resume_point.as_ref().map_or((None, None), |point| {
            (point.fully_played, point.resume_position_ms)
        });
    Chapter {
        id: id.clone(),
        uri: wire
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:chapter:{id}")),
        name: wire.name.clone(),
        audiobook_id: book.map_or_default(|b| b.id.clone()),
        audiobook_name: book.map_or_default(|b| b.name.clone()),
        publisher: book.map_or_default(|b| b.publisher.clone()),
        cover,
        duration_ms: wire.duration_ms.unwrap_or(0),
        release_date: wire.release_date.clone(),
        chapter_number: wire.chapter_number,
        is_playable: wire.is_playable.unwrap_or(true),
        is_played,
        resume_position_ms,
    }
}

pub(crate) fn search_show_item(show: &Show) -> SearchItem {
    SearchItem {
        id: show.id.clone(),
        uri: show.uri.clone(),
        kind: "show".into(),
        title: show.name.clone(),
        subtitle: if show.publisher.is_empty() {
            "Podcast".into()
        } else {
            format!("Podcast · {}", show.publisher)
        },
        cover: show.cover.clone(),
        round: false,
        duration_ms: None,
        explicit: Some(show.explicit),
        meta: Some(format!("{} episodes", show.total_episodes)),
        track: None,
    }
}

pub(crate) fn search_episode_item(episode: &Episode) -> SearchItem {
    SearchItem {
        id: episode.id.clone(),
        uri: episode.uri.clone(),
        kind: "episode".into(),
        title: episode.name.clone(),
        subtitle: if episode.show_name.is_empty() {
            "Episode".into()
        } else {
            format!("Episode · {}", episode.show_name)
        },
        cover: episode.cover.clone(),
        round: false,
        duration_ms: Some(episode.duration_ms),
        explicit: Some(episode.explicit),
        meta: episode.release_date.clone(),
        track: None,
    }
}

pub(crate) fn search_audiobook_item(book: &Audiobook) -> SearchItem {
    SearchItem {
        id: book.id.clone(),
        uri: book.uri.clone(),
        kind: "audiobook".into(),
        title: book.name.clone(),
        subtitle: if book.authors.is_empty() {
            "Audiobook".into()
        } else {
            format!("Audiobook · {}", book.authors.join(", "))
        },
        cover: book.cover.clone(),
        round: false,
        duration_ms: None,
        explicit: Some(book.explicit),
        meta: Some(format!("{} chapters", book.total_chapters)),
        track: None,
    }
}

fn map_search_type(filter: &str) -> Vec<&'static str> {
    match filter {
        "songs" | "tracks" => vec!["track"],
        "artists" | "artist" => vec!["artist"],
        "albums" | "album" => vec!["album"],
        "playlists" | "playlist" => vec!["playlist"],
        // The Feb 2026 Web API changelog removed the `user` search type.
        // Never put it on the request; callers show the warning instead.
        "users" | "user" => vec![],
        "shows" | "show" | "podcasts" => vec!["show"],
        "episodes" | "episode" => vec!["episode"],
        "audiobooks" | "audiobook" => vec!["audiobook"],
        _ => vec![
            "track",
            "artist",
            "album",
            "playlist",
            "show",
            "episode",
            "audiobook",
        ],
    }
}

fn next_offset_from_next(next: Option<&str>, offset: u32, limit: u32) -> Option<u32> {
    let url = next?;
    if url.is_empty() {
        return None;
    }
    if let Ok(parsed) = reqwest::Url::parse(url) {
        for (key, value) in parsed.query_pairs() {
            if key == "offset" {
                if let Ok(parsed_offset) = value.parse::<u32>() {
                    return Some(parsed_offset);
                }
            }
        }
    }
    Some(offset.saturating_add(limit))
}

/// Validate a JPEG playlist cover image and return its base64 encoding.
pub fn validate_playlist_cover(bytes: &[u8]) -> SpotifyResult<String> {
    if bytes.is_empty() {
        return Err(SpotifyError::Unsupported(
            "playlist cover image is empty".into(),
        ));
    }
    if bytes.len() > PLAYLIST_COVER_MAX_BYTES {
        return Err(SpotifyError::Unsupported(format!(
            "playlist cover image is {} bytes; the maximum is {PLAYLIST_COVER_MAX_BYTES} bytes",
            bytes.len()
        )));
    }
    if !bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Err(SpotifyError::Unsupported(
            "playlist cover image must be a JPEG".into(),
        ));
    }
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Parse a Spotify playlist, album, or track link/URI into a kind and id.
#[must_use]
pub fn parse_spotify_reference(input: &str) -> Option<SpotifyRef> {
    let raw = input.trim();
    if raw.is_empty() {
        return None;
    }
    let allowed = ["playlist", "album", "track"];
    if raw.starts_with("spotify:") {
        let parts: Vec<&str> = raw.split(':').collect();
        let (kind, id) = if parts.len() >= 5 && parts[1] == "user" && parts[3] == "playlist" {
            ("playlist", parts[4])
        } else if parts.len() >= 3 {
            (parts[1], parts[2])
        } else {
            return None;
        };
        let id = id.split('?').next().unwrap_or("").trim();
        if id.is_empty() || !allowed.contains(&kind) {
            return None;
        }
        return Some(SpotifyRef {
            kind: kind.to_string(),
            id: id.to_string(),
        });
    }
    let url = reqwest::Url::parse(raw).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if !(host == "spotify.com"
        || host.ends_with(".spotify.com")
        || host == "spotify.link"
        || host.ends_with(".spotify.link"))
    {
        return None;
    }
    if host.ends_with("spotify.link") {
        return None;
    }
    let segments: Vec<&str> = url.path_segments().map_or_default(|segments| {
        segments
            .filter(|segment| !segment.is_empty() && !segment.starts_with("intl-"))
            .collect()
    });
    let kind = segments.iter().find(|segment| allowed.contains(segment))?;
    let position = segments.iter().position(|segment| *segment == *kind)?;
    let id = segments.get(position + 1)?;
    if id.is_empty() {
        return None;
    }
    Some(SpotifyRef {
        kind: (*kind).to_string(),
        id: (*id).to_string(),
    })
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireDevice {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    is_active: bool,
    #[serde(default)]
    volume_percent: Option<u8>,
    #[serde(default)]
    is_private_session: Option<bool>,
    #[serde(default)]
    is_restricted: Option<bool>,
}

impl WireDevice {
    fn to_device(&self) -> Device {
        Device {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.kind.clone().unwrap_or_else(|| "Unknown".into()),
            active: self.is_active,
            volume_percent: self.volume_percent,
            is_private_session: self.is_private_session,
            is_restricted: self.is_restricted,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireContext {
    #[serde(default)]
    uri: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WirePlayback {
    #[serde(default)]
    device: Option<WireDevice>,
    #[serde(default)]
    is_playing: bool,
    #[serde(default)]
    progress_ms: Option<u64>,
    #[serde(default)]
    item: Option<WireTrack>,
    #[serde(default)]
    shuffle_state: Option<bool>,
    #[serde(default)]
    repeat_state: Option<String>,
    #[serde(default)]
    context: Option<WireContext>,
}

/// Map a Spotify playback payload to the normalized state.
#[must_use]
pub fn map_playback(value: &Value) -> Option<PlaybackState> {
    if value.is_null() {
        return None;
    }
    let wire: WirePlayback = serde_json::from_value(value.clone()).ok()?;
    let track = wire.item.as_ref().map(|t| to_track(t, None, None, None));
    let duration_ms = track.as_ref().map_or(0, |t| t.duration_ms);
    let context = wire.context.and_then(|c| {
        let uri = c.uri?;
        let kind = c
            .kind
            .or_else(|| uri.split(':').nth(1).map(str::to_string))
            .unwrap_or_else(|| "context".into());
        Some(PlaybackContext {
            uri,
            name: String::new(),
            kind,
        })
    });
    let volume = wire
        .device
        .as_ref()
        .and_then(|d| d.volume_percent)
        .map_or(0.72, |v| f64::from(v) / 100.0);
    Some(PlaybackState {
        track,
        paused: !wire.is_playing,
        loading: false,
        buffering: false,
        progress_ms: wire.progress_ms.unwrap_or(0).min(duration_ms.max(1)),
        duration_ms,
        volume: volume.clamp(0.0, 1.0),
        muted: volume <= 0.01,
        shuffle: wire.shuffle_state.unwrap_or(false),
        repeat: wire.repeat_state.unwrap_or_else(|| "off".into()),
        context,
    })
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireSearch {
    #[serde(default)]
    tracks: Option<WirePaging<WireTrack>>,
    #[serde(default)]
    artists: Option<WirePaging<WireArtist>>,
    #[serde(default)]
    albums: Option<WirePaging<WireAlbum>>,
    #[serde(default)]
    playlists: Option<WirePaging<WirePlaylist>>,
    #[serde(default)]
    shows: Option<WirePaging<WireShow>>,
    #[serde(default)]
    episodes: Option<WirePaging<WireEpisode>>,
    #[serde(default)]
    audiobooks: Option<WirePaging<WireAudiobook>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireResumePoint {
    #[serde(default)]
    fully_played: Option<bool>,
    #[serde(default)]
    resume_position_ms: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireShowRef {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    publisher: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireShow {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    publisher: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
    #[serde(default)]
    explicit: bool,
    #[serde(default)]
    total_episodes: Option<u32>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    languages: Vec<String>,
    #[serde(default)]
    episodes: Option<WirePaging<WireEpisode>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireEpisode {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    explicit: bool,
    #[serde(default)]
    is_externally_hosted: bool,
    #[serde(default)]
    is_playable: Option<bool>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
    #[serde(default)]
    resume_point: Option<WireResumePoint>,
    #[serde(default)]
    show: Option<WireShowRef>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireNamed {
    #[serde(default)]
    name: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireAudiobookRef {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    publisher: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireChapter {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration_ms: Option<u64>,
    #[serde(default)]
    release_date: Option<String>,
    #[serde(default)]
    chapter_number: Option<u32>,
    #[serde(default)]
    is_playable: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
    #[serde(default)]
    resume_point: Option<WireResumePoint>,
    #[serde(default)]
    audiobook: Option<WireAudiobookRef>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireAudiobook {
    #[serde(default)]
    id: String,
    #[serde(default)]
    uri: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    authors: Vec<WireNamed>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    narrators: Vec<WireNamed>,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    explicit: bool,
    #[serde(default)]
    edition: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    languages: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    images: Vec<WireImage>,
    #[serde(default)]
    total_chapters: Option<u32>,
    #[serde(default)]
    chapters: Option<WirePaging<WireChapter>>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireSavedShow {
    #[serde(default)]
    show: Option<WireShow>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireSavedAudiobook {
    #[serde(default)]
    audiobook: Option<WireAudiobook>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireRecentlyPlayed {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    items: Vec<WirePlayHistory>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WirePlayHistory {
    #[serde(default)]
    played_at: Option<String>,
    #[serde(default)]
    track: Option<WireTrack>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireQueue {
    #[serde(default)]
    currently_playing: Option<WireTrack>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    queue: Vec<WireTrack>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireArtistAlbums {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    items: Vec<WireAlbum>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireTopTracks {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    tracks: Vec<WireTrack>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct WireFollowing {
    #[serde(default)]
    artists: Option<WirePaging<WireArtist>>,
}

fn parse_rfc3339_ms(raw: &str) -> Option<u64> {
    // Format: YYYY-MM-DDTHH:MM:SSZ (or with fractional seconds / offset).
    let bytes = raw.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let year: i64 = raw.get(0..4)?.parse().ok()?;
    let month: i64 = raw.get(5..7)?.parse().ok()?;
    let day: i64 = raw.get(8..10)?.parse().ok()?;
    let hour: i64 = raw.get(11..13)?.parse().ok()?;
    let minute: i64 = raw.get(14..16)?.parse().ok()?;
    let second: i64 = raw.get(17..19)?.parse().ok()?;
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second;
    if secs < 0 {
        return None;
    }
    Some(secs as u64 * 1000)
}

pub(crate) fn search_track_item(track: &Track) -> SearchItem {
    SearchItem {
        id: track.id.clone(),
        uri: track.uri.clone(),
        kind: "track".into(),
        title: track.name.clone(),
        subtitle: format!(
            "{} · {}",
            track.artists.first().map_or("Unknown", |a| a.name.as_str()),
            track.album.name
        ),
        cover: track.cover.clone(),
        round: false,
        duration_ms: Some(track.duration_ms),
        explicit: Some(track.explicit),
        meta: None,
        track: Some(track.clone()),
    }
}

pub(crate) fn search_artist_item(artist: &Artist) -> SearchItem {
    SearchItem {
        id: artist.id.clone(),
        uri: artist.uri.clone(),
        kind: "artist".into(),
        title: artist.name.clone(),
        subtitle: "Artist".into(),
        cover: artist.avatar.clone(),
        round: true,
        duration_ms: None,
        explicit: None,
        meta: None,
        track: None,
    }
}

pub(crate) fn search_album_item(album: &Album) -> SearchItem {
    SearchItem {
        id: album.id.clone(),
        uri: album.uri.clone(),
        kind: "album".into(),
        title: album.name.clone(),
        subtitle: format!(
            "{} · {}",
            album.artists.first().map_or("Unknown", |a| a.name.as_str()),
            album.year
        ),
        cover: album.cover.clone(),
        round: false,
        duration_ms: None,
        explicit: None,
        meta: Some(album.album_type.clone()),
        track: None,
    }
}

pub(crate) fn search_playlist_item(playlist: &Playlist) -> SearchItem {
    SearchItem {
        id: playlist.id.clone(),
        uri: playlist.uri.clone(),
        kind: "playlist".into(),
        title: playlist.name.clone(),
        subtitle: format!("Playlist · {}", playlist.owner.name),
        cover: playlist.cover.clone(),
        round: false,
        duration_ms: None,
        explicit: None,
        meta: Some(format!("{} tracks", playlist.track_count)),
        track: None,
    }
}

fn artist_from_wire(a: &WireArtist) -> Artist {
    let avatar = image_url(&a.images);
    Artist {
        id: a.id.clone(),
        uri: a
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:artist:{}", a.id)),
        name: a.name.clone(),
        avatar: avatar.clone(),
        cover: avatar,
        followers: a.followers.as_ref().map(|f| f.total),
        monthly_listeners: None,
        bio: None,
        genres: if a.genres.is_empty() {
            None
        } else {
            Some(a.genres.clone())
        },
    }
}

impl ApiClient {
    /// Current user's profile.
    pub fn profile(&self) -> SpotifyResult<User> {
        let value = self.get("/me", &[])?;
        let user: WireUser = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("profile: {e}")))?;
        let uref = user.to_ref();
        Ok(User {
            id: uref.id,
            uri: uref.uri,
            name: uref.name,
            avatar: uref.avatar,
            bio: None,
            followers: user.followers.map(|f| f.total),
            product: user.product,
            top_artists: None,
            top_tracks: None,
        })
    }

    /// Current user id.
    pub fn user_id(&self) -> SpotifyResult<String> {
        let value = self.get("/me", &[("fields", "id".into())])?;
        value
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| SpotifyError::Parse("profile has no id".into()))
    }

    fn get_paged(&self, path: &str, query: &[(&str, String)]) -> SpotifyResult<Vec<Value>> {
        let mut out = Vec::new();
        let mut next: Option<String> = None;
        let mut first = true;
        let mut pages = 0usize;
        loop {
            pages += 1;
            if pages > MAX_PAGES {
                return Err(SpotifyError::Parse(
                    "too many pages in paged response".into(),
                ));
            }
            let value = if first {
                first = false;
                let mut full_query = query.to_vec();
                if !full_query.iter().any(|(k, _)| *k == "limit") {
                    full_query.push(("limit", PAGE_LIMIT.to_string()));
                }
                self.get(path, &full_query)?
            } else {
                let Some(url) = next.clone() else {
                    break;
                };
                self.get(&url, &[])?
            };
            let page: WirePaging<Value> = serde_json::from_value(value)
                .map_err(|e| SpotifyError::Parse(format!("paging {path}: {e}")))?;
            let WirePaging {
                items,
                next: page_next,
                ..
            } = page;
            out.extend(items.into_iter().flatten());
            next = page_next.filter(|n| !n.is_empty());
            if next.is_none() {
                break;
            }
        }
        Ok(out)
    }

    /// All saved (liked) tracks, including local tracks when Spotify returns them.
    pub fn saved_tracks(&self) -> SpotifyResult<Vec<Track>> {
        let items = self.get_paged("/me/tracks", &[("market", self.config().market.clone())])?;
        let mut tracks = Vec::with_capacity(items.len());
        for item in items {
            let saved: WireSavedTrack = match serde_json::from_value(item) {
                Ok(saved) => saved,
                Err(err) => {
                    eprintln!("spline: skipping unreadable saved track: {err}");
                    continue;
                }
            };
            if let Some(track) = saved.track.as_ref() {
                let added = saved.added_at.as_deref().and_then(parse_rfc3339_ms);
                tracks.push(to_track(track, None, added, Some(true)));
            }
        }
        Ok(tracks)
    }

    /// Synthetic liked songs playlist details.
    pub fn liked_details(&self, me_id: &str) -> SpotifyResult<PlaylistDetails> {
        let tracks = self.saved_tracks()?;
        let total: u64 = tracks.iter().map(|t| t.duration_ms).sum();
        let liked = Playlist {
            id: "liked".into(),
            uri: "spotify:collection:tracks".into(),
            name: "Liked Songs".into(),
            description: None,
            owner: UserRef {
                id: me_id.to_string(),
                uri: format!("spotify:user:{me_id}"),
                name: me_id.to_string(),
                avatar: String::new(),
            },
            cover: String::new(),
            track_count: tracks.len() as u32,
            duration_ms: Some(total),
            is_owned: true,
            is_public: None,
            is_external: None,
            is_liked: Some(true),
            is_local_files: None,
        };
        Ok(PlaylistDetails {
            playlist: liked,
            track_list: tracks,
            editable: true,
        })
    }

    /// User's playlists (owned, followed, and collaborative).
    /// One unreadable playlist is skipped so the rest of the library still loads.
    pub fn playlists(&self, me_id: &str) -> SpotifyResult<Vec<Playlist>> {
        let items = self.get_paged("/me/playlists", &[])?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let wire: WirePlaylist = match serde_json::from_value(item) {
                Ok(wire) => wire,
                Err(err) => {
                    eprintln!("spline: skipping unreadable playlist: {err}");
                    continue;
                }
            };
            out.push(wire.to_playlist(Some(me_id), None));
        }
        Ok(out)
    }

    /// Saved albums for the current user.
    pub fn saved_albums(&self) -> SpotifyResult<Vec<Album>> {
        let items = self.get_paged("/me/albums", &[])?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let saved: WireSavedAlbum = match serde_json::from_value(item) {
                Ok(saved) => saved,
                Err(err) => {
                    eprintln!("spline: skipping unreadable saved album: {err}");
                    continue;
                }
            };
            if let Some(album) = saved.album.as_ref() {
                out.push(album.to_album(Some(true)));
            }
        }
        Ok(out)
    }

    /// Followed artists for the current user.
    pub fn followed_artists(&self) -> SpotifyResult<Vec<Artist>> {
        let mut out = Vec::new();
        let mut next: Option<String> = None;
        let mut first = true;
        let mut pages = 0usize;
        loop {
            pages += 1;
            if pages > MAX_PAGES {
                return Err(SpotifyError::Parse(
                    "too many pages in followed artists".into(),
                ));
            }
            let value = if first {
                first = false;
                self.get(
                    "/me/following",
                    &[("type", "artist".into()), ("limit", PAGE_LIMIT.to_string())],
                )?
            } else if let Some(url) = next.clone() {
                self.get(&url, &[])?
            } else {
                break;
            };
            let following: WireFollowing = serde_json::from_value(value)
                .map_err(|e| SpotifyError::Parse(format!("followed artists: {e}")))?;
            if let Some(page) = following.artists {
                next = page.next.clone().filter(|n| !n.is_empty());
                for artist in page.present() {
                    out.push(artist_from_wire(&artist));
                }
            } else {
                next = None;
            }
            if next.is_none() {
                break;
            }
        }
        Ok(out)
    }

    /// Full library state plus the liked track list.
    pub fn library_snapshot(&self, me_id: &str) -> SpotifyResult<(LibraryData, Vec<Track>)> {
        let liked = self.liked_details(me_id)?;
        let playlists = self.playlists(me_id)?;
        let albums = self.saved_albums()?;
        let artists = self.followed_artists()?;
        let tracks = liked.track_list;
        let local: Vec<Track> = tracks.iter().filter(|t| t.is_local).cloned().collect();
        let data = LibraryData {
            liked: liked.playlist,
            playlists,
            albums,
            artists,
            local_files: Some(local),
        };
        Ok((data, tracks))
    }

    /// Full library state using the Web API.
    pub fn library_state(&self, me_id: &str) -> SpotifyResult<LibraryData> {
        Ok(self.library_snapshot(me_id)?.0)
    }

    /// Save a track, album, artist, or playlist to the current user's library.
    pub fn library_save(&self, uri: &str) -> SpotifyResult<()> {
        self.put("/me/library", &[("uris", uri.to_string())], None)?;
        Ok(())
    }

    /// Remove a track, album, artist, or playlist from the current user's library.
    pub fn library_remove(&self, uri: &str) -> SpotifyResult<()> {
        self.delete("/me/library", &[("uris", uri.to_string())], None)?;
        Ok(())
    }

    /// Save a track.
    pub fn save_track(&self, id: &str) -> SpotifyResult<()> {
        self.library_save(&format!("spotify:track:{id}"))
    }

    /// Remove a saved track.
    pub fn remove_track(&self, id: &str) -> SpotifyResult<()> {
        self.library_remove(&format!("spotify:track:{id}"))
    }

    /// Save an album.
    pub fn save_album(&self, id: &str) -> SpotifyResult<()> {
        self.library_save(&format!("spotify:album:{id}"))
    }

    /// Remove a saved album.
    pub fn remove_album(&self, id: &str) -> SpotifyResult<()> {
        self.library_remove(&format!("spotify:album:{id}"))
    }

    /// Follow an artist.
    pub fn follow_artist(&self, id: &str) -> SpotifyResult<()> {
        self.library_save(&format!("spotify:artist:{id}"))
    }

    /// Unfollow an artist.
    pub fn unfollow_artist(&self, id: &str) -> SpotifyResult<()> {
        self.library_remove(&format!("spotify:artist:{id}"))
    }

    /// Get a playlist with its tracks.
    pub fn playlist_get(&self, id: &str, me_id: Option<&str>) -> SpotifyResult<PlaylistDetails> {
        let value = self.get(
            &format!("/playlists/{id}"),
            &[("market", self.config().market.clone())],
        )?;
        let wire: WirePlaylist = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("playlist {id}: {e}")))?;
        let playlist = wire.to_playlist(me_id, None);
        let editable = playlist.is_owned || wire.collaborative;
        let track_list: Vec<Track> = wire.tracks_page().map_or_default(|page| {
            page.items
                .iter()
                .flatten()
                .filter_map(|item| item.track.as_ref())
                .map(|t| {
                    let added = None;
                    to_track(t, None, added, None)
                })
                .collect()
        });
        let mut playlist = playlist;
        playlist.track_count = track_list.len() as u32;
        playlist.duration_ms = Some(track_list.iter().map(|t| t.duration_ms).sum());
        Ok(PlaylistDetails {
            playlist,
            track_list,
            editable,
        })
    }

    /// Create a playlist for the given user.
    pub fn playlist_create(
        &self,
        me_id: &str,
        name: &str,
        description: Option<&str>,
    ) -> SpotifyResult<Playlist> {
        let body = json!({
            "name": name,
            "description": description.unwrap_or(""),
            "public": false,
        });
        let _ = me_id;
        let value = self.post("/me/playlists", &[], Some(&body))?;
        let wire: WirePlaylist = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("create playlist: {e}")))?;
        Ok(wire.to_playlist(Some(me_id), Some(true)))
    }

    /// Update a playlist's name and/or description.
    pub fn playlist_update(&self, id: &str, patch: &PlaylistPatch) -> SpotifyResult<()> {
        let mut body = serde_json::Map::new();
        if let Some(name) = &patch.name {
            body.insert("name".into(), Value::String(name.clone()));
        }
        if let Some(description) = &patch.description {
            body.insert("description".into(), Value::String(description.clone()));
        }
        if body.is_empty() {
            return Ok(());
        }
        self.put(&format!("/playlists/{id}"), &[], Some(&Value::Object(body)))?;
        Ok(())
    }

    /// Add tracks to a playlist.
    pub fn playlist_add_tracks(&self, id: &str, uris: &[String]) -> SpotifyResult<()> {
        if uris.is_empty() {
            return Ok(());
        }
        for chunk in uris.chunks(100) {
            let body = json!({ "uris": chunk });
            self.post(&format!("/playlists/{id}/items"), &[], Some(&body))?;
        }
        Ok(())
    }

    /// Remove tracks at the given indices from a playlist.
    pub fn playlist_remove_indices(
        &self,
        id: &str,
        me_id: &str,
        indices: &[usize],
    ) -> SpotifyResult<()> {
        if indices.is_empty() {
            return Ok(());
        }
        let details = self.playlist_get(id, Some(me_id))?;
        let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut seen_indices: HashSet<usize> = HashSet::new();
        for index in indices {
            if !seen_indices.insert(*index) {
                continue;
            }
            if let Some(track) = details.track_list.get(*index) {
                grouped.entry(track.uri.clone()).or_default().push(*index);
            }
        }
        if grouped.is_empty() {
            return Ok(());
        }
        let items: Vec<Value> = grouped
            .into_iter()
            .map(|(uri, positions)| json!({ "uri": uri, "positions": positions }))
            .collect();
        let body = json!({ "items": items });
        self.delete(&format!("/playlists/{id}/items"), &[], Some(&body))?;
        Ok(())
    }

    /// Move a playlist item from one index to another.
    pub fn playlist_reorder(&self, id: &str, from: usize, to: usize) -> SpotifyResult<()> {
        let insert_before = if from < to { to + 1 } else { to };
        let body = json!({
            "range_start": from,
            "insert_before": insert_before,
            "range_length": 1,
        });
        self.put(&format!("/playlists/{id}/items"), &[], Some(&body))?;
        Ok(())
    }

    /// Save (follow) a playlist.
    pub fn playlist_save(&self, id: &str) -> SpotifyResult<()> {
        self.library_save(&format!("spotify:playlist:{id}"))
    }

    /// Unsave (unfollow) a playlist.
    pub fn playlist_unsave(&self, id: &str) -> SpotifyResult<()> {
        self.library_remove(&format!("spotify:playlist:{id}"))
    }

    /// Get an album with its tracks.
    pub fn album_details(&self, id: &str) -> SpotifyResult<AlbumDetails> {
        let value = self.get(
            &format!("/albums/{id}"),
            &[("market", self.config().market.clone())],
        )?;
        let wire: WireAlbum = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("album {id}: {e}")))?;
        let album = wire.to_album(None);
        let raw_tracks = wire
            .tracks
            .as_ref()
            .map_or_default(|p| p.items.iter().flatten().collect::<Vec<_>>());
        let total: u64 = raw_tracks.iter().filter_map(|t| t.duration_ms).sum::<u64>();
        let mut album = album;
        if album.duration_ms.is_none() {
            album.duration_ms = Some(total);
        }
        let mut disc_numbers: Vec<u32> = raw_tracks
            .iter()
            .map(|t| t.disc_number.unwrap_or(1))
            .collect();
        disc_numbers.sort_unstable();
        disc_numbers.dedup();
        let track_list: Vec<Track> = raw_tracks
            .iter()
            .map(|t| to_track(t, Some(&wire), None, None))
            .collect();
        let discs = if disc_numbers.len() > 1 {
            Some(
                disc_numbers
                    .iter()
                    .map(|disc| TrackDisc {
                        title: format!("Disc {disc}"),
                        tracks: raw_tracks
                            .iter()
                            .zip(track_list.iter())
                            .filter(|(wire, _)| wire.disc_number.unwrap_or(1) == *disc)
                            .map(|(_, track)| track.clone())
                            .collect(),
                    })
                    .collect(),
            )
        } else {
            None
        };
        Ok(AlbumDetails {
            album,
            track_list,
            discs,
        })
    }

    /// Get artist details: top tracks, albums, singles, latest release.
    pub fn artist_details(&self, id: &str) -> SpotifyResult<ArtistDetails> {
        let value = self.get(&format!("/artists/{id}"), &[])?;
        let artist_wire: WireArtist = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("artist {id}: {e}")))?;
        let artist = artist_from_wire(&artist_wire);
        let market = self.config().market.clone();
        // Spotify removed GET /artists/{id}/top-tracks in Feb 2026. Try it for
        // compatibility, then derive popular tracks from albums if unavailable.
        let mut popular_tracks: Vec<Track> = match self.get(
            &format!("/artists/{id}/top-tracks"),
            &[("market", market.clone())],
        ) {
            Ok(top_value) => {
                serde_json::from_value::<WireTopTracks>(top_value).map_or_default(|top| {
                    top.tracks
                        .iter()
                        .map(|t| to_track(t, None, None, None))
                        .collect()
                })
            }
            Err(_) => Vec::new(),
        };
        let albums_value = self.get(
            &format!("/artists/{id}/albums"),
            &[
                ("include_groups", "album,single,compilation".into()),
                ("limit", "50".into()),
                ("market", market),
            ],
        )?;
        let albums_wire: WireArtistAlbums = serde_json::from_value(albums_value)
            .map_err(|e| SpotifyError::Parse(format!("artist albums: {e}")))?;
        let all_albums: Vec<Album> = albums_wire.items.iter().map(|a| a.to_album(None)).collect();
        let mut albums: Vec<Album> = all_albums
            .iter()
            .filter(|a| a.album_type == "album")
            .cloned()
            .collect();
        let singles: Vec<Album> = all_albums
            .iter()
            .filter(|a| a.album_type != "album")
            .cloned()
            .collect();
        albums.sort_by(|a, b| b.release_date.cmp(&a.release_date));
        if popular_tracks.is_empty() {
            if let Some(first) = all_albums.first() {
                if let Ok(details) = self.album_details(&first.id) {
                    popular_tracks = details.track_list.into_iter().take(5).collect();
                }
            }
        }
        let mut releases = all_albums.clone();
        releases.sort_by(|a, b| b.release_date.cmp(&a.release_date));
        let latest_release = releases.first().cloned();
        Ok(ArtistDetails {
            artist,
            popular_tracks,
            albums,
            singles,
            latest_release,
        })
    }

    /// Get a track by id. Returns `None` on 404.
    pub fn track(&self, id: &str) -> SpotifyResult<Option<Track>> {
        let value = self.get_optional(
            &format!("/tracks/{id}"),
            &[("market", self.config().market.clone())],
        )?;
        let Some(value) = value else {
            return Ok(None);
        };
        let wire: WireTrack = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("track {id}: {e}")))?;
        Ok(Some(to_track(&wire, None, None, None)))
    }

    /// Search Spotify with paging.
    pub fn search_page(
        &self,
        query: &str,
        filter: &str,
        offset: u32,
        limit: u32,
    ) -> SpotifyResult<SearchResultSet> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(SearchResultSet {
                items: vec![],
                partial_warning: None,
                source: Some("spotify".into()),
            });
        }
        let types = map_search_type(filter);
        if types.is_empty() {
            return Ok(SearchResultSet {
                items: vec![],
                partial_warning: Some("Spotify Web API does not support user search.".into()),
                source: Some("spotify".into()),
            });
        }
        let type_param = types.join(",");
        let effective_limit = limit.clamp(1, SEARCH_LIMIT_MAX);
        let value = self.get(
            "/search",
            &[
                ("q", q.to_string()),
                ("type", type_param),
                ("offset", offset.to_string()),
                ("limit", effective_limit.to_string()),
                ("market", self.config().market.clone()),
            ],
        )?;
        let wire: WireSearch = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("search: {e}")))?;
        let mut items = Vec::new();
        if types.contains(&"track") {
            if let Some(page) = wire.tracks {
                for track in page.present() {
                    let track = to_track(&track, None, None, None);
                    items.push(search_track_item(&track));
                }
            }
        }
        if types.contains(&"artist") {
            if let Some(page) = wire.artists {
                for artist in page.present() {
                    items.push(search_artist_item(&artist_from_wire(&artist)));
                }
            }
        }
        if types.contains(&"album") {
            if let Some(page) = wire.albums {
                for album in page.present() {
                    items.push(search_album_item(&album.to_album(None)));
                }
            }
        }
        if types.contains(&"playlist") {
            if let Some(page) = wire.playlists {
                for playlist in page.present() {
                    items.push(search_playlist_item(&playlist.to_playlist(None, None)));
                }
            }
        }
        if types.contains(&"show") {
            if let Some(page) = wire.shows {
                for show in page.present() {
                    items.push(search_show_item(&to_show(&show, None)));
                }
            }
        }
        if types.contains(&"episode") {
            if let Some(page) = wire.episodes {
                for episode in page.present() {
                    items.push(search_episode_item(&to_episode(&episode, None)));
                }
            }
        }
        if types.contains(&"audiobook") {
            if let Some(page) = wire.audiobooks {
                for book in page.present() {
                    items.push(search_audiobook_item(&to_audiobook(&book, None)));
                }
            }
        }
        Ok(SearchResultSet {
            items,
            partial_warning: None,
            source: Some("spotify".into()),
        })
    }

    /// Search results for one filter at offset 0.
    pub fn search(&self, query: &str, filter: &str) -> SpotifyResult<SearchResultSet> {
        self.search_page(query, filter, 0, SEARCH_LIMIT_MAX)
    }

    /// Home data: mixes from the user's playlists and shelves from real history.
    pub fn home(&self, me_id: &str) -> SpotifyResult<HomeData> {
        let playlists = self.playlists(me_id).unwrap_or_default();
        let mixes: Vec<Playlist> = playlists
            .iter()
            .filter(|p| p.is_owned)
            .take(3)
            .cloned()
            .collect();
        let recent_tracks = self.recently_played().unwrap_or_default();
        let recent_items: Vec<SearchItem> = recent_tracks
            .iter()
            .take(12)
            .map(search_track_item)
            .collect();
        let albums = self.saved_albums().unwrap_or_default();
        let album_items: Vec<SearchItem> = albums.iter().take(12).map(search_album_item).collect();
        let mut shelves = Vec::new();
        if !recent_items.is_empty() {
            shelves.push(Shelf {
                id: "recently-played".into(),
                title: "Recently played".into(),
                items: recent_items,
            });
        }
        if !album_items.is_empty() {
            shelves.push(Shelf {
                id: "saved-albums".into(),
                title: "Saved albums".into(),
                items: album_items,
            });
        }
        let playlist_items: Vec<SearchItem> = playlists
            .iter()
            .take(12)
            .map(search_playlist_item)
            .collect();
        if !playlist_items.is_empty() {
            shelves.push(Shelf {
                id: "your-playlists".into(),
                title: "Your playlists".into(),
                items: playlist_items,
            });
        }
        Ok(HomeData {
            mixes,
            shelves,
            source_choices: lyrics::providers(),
            blend_title: None,
            blend_subtitle: None,
            hint_seen: None,
        })
    }

    /// Available Spotify Connect devices.
    pub fn devices(&self) -> SpotifyResult<Vec<Device>> {
        let value = self.get("/me/player/devices", &[])?;
        let devices: Vec<WireDevice> = value
            .get("devices")
            .cloned()
            .map_or_default(|v| serde_json::from_value(v).unwrap_or_default());
        Ok(devices.iter().map(WireDevice::to_device).collect())
    }

    /// Transfer playback to a device.
    pub fn transfer_playback(&self, device_id: &str, play: bool) -> SpotifyResult<()> {
        let body = json!({ "device_ids": [device_id], "play": play });
        self.put("/me/player", &[], Some(&body))?;
        Ok(())
    }

    /// Recently played tracks.
    pub fn recently_played(&self) -> SpotifyResult<Vec<Track>> {
        let value = self.get("/me/player/recently-played", &[("limit", "50".into())])?;
        let wire: WireRecentlyPlayed = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("recently played: {e}")))?;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for item in &wire.items {
            if let Some(track) = &item.track {
                let mapped = to_track(
                    track,
                    None,
                    item.played_at.as_deref().and_then(parse_rfc3339_ms),
                    None,
                );
                if seen.insert(mapped.uri.clone()) {
                    out.push(mapped);
                }
            }
        }
        Ok(out)
    }

    /// Current playback state, or `None` when no player is active (204).
    pub fn player_state(&self) -> SpotifyResult<Option<PlaybackState>> {
        let value = self.get("/me/player", &[])?;
        Ok(map_playback(&value))
    }

    /// Current track and next items from the player queue.
    pub fn queue(&self) -> SpotifyResult<(Option<Track>, Vec<Track>)> {
        let value = self.get("/me/player/queue", &[])?;
        let wire: WireQueue = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("queue: {e}")))?;
        let current = wire
            .currently_playing
            .as_ref()
            .map(|t| to_track(t, None, None, None));
        let next = wire
            .queue
            .iter()
            .map(|t| to_track(t, None, None, None))
            .collect();
        Ok((current, next))
    }

    /// Start or resume playback.
    pub fn player_play(&self, device_id: Option<&str>, body: Option<&Value>) -> SpotifyResult<()> {
        let query: Vec<(&str, String)> =
            device_id.map_or_default(|id| vec![("device_id", id.to_string())]);
        self.put("/me/player/play", &query, body)?;
        Ok(())
    }

    /// Pause playback.
    pub fn player_pause(&self, device_id: Option<&str>) -> SpotifyResult<()> {
        let query: Vec<(&str, String)> =
            device_id.map_or_default(|id| vec![("device_id", id.to_string())]);
        self.put("/me/player/pause", &query, None)?;
        Ok(())
    }

    /// Skip to next track.
    pub fn player_next(&self, device_id: Option<&str>) -> SpotifyResult<()> {
        let query: Vec<(&str, String)> =
            device_id.map_or_default(|id| vec![("device_id", id.to_string())]);
        self.post("/me/player/next", &query, None)?;
        Ok(())
    }

    /// Skip to previous track.
    pub fn player_previous(&self, device_id: Option<&str>) -> SpotifyResult<()> {
        let query: Vec<(&str, String)> =
            device_id.map_or_default(|id| vec![("device_id", id.to_string())]);
        self.post("/me/player/previous", &query, None)?;
        Ok(())
    }

    /// Seek to a position in milliseconds.
    pub fn player_seek(&self, position_ms: u64, device_id: Option<&str>) -> SpotifyResult<()> {
        let mut query = vec![("position_ms", position_ms.to_string())];
        if let Some(id) = device_id {
            query.push(("device_id", id.to_string()));
        }
        self.put("/me/player/seek", &query, None)?;
        Ok(())
    }

    /// Set the volume percentage.
    pub fn player_volume(&self, percent: u8, device_id: Option<&str>) -> SpotifyResult<()> {
        let mut query = vec![("volume_percent", percent.min(100).to_string())];
        if let Some(id) = device_id {
            query.push(("device_id", id.to_string()));
        }
        self.put("/me/player/volume", &query, None)?;
        Ok(())
    }

    /// Set shuffle.
    pub fn player_shuffle(&self, on: bool, device_id: Option<&str>) -> SpotifyResult<()> {
        let mut query = vec![("state", on.to_string())];
        if let Some(id) = device_id {
            query.push(("device_id", id.to_string()));
        }
        self.put("/me/player/shuffle", &query, None)?;
        Ok(())
    }

    /// Set repeat mode: `off`, `context`, or `track`.
    pub fn player_repeat(&self, mode: &str, device_id: Option<&str>) -> SpotifyResult<()> {
        let mut query = vec![("state", mode.to_string())];
        if let Some(id) = device_id {
            query.push(("device_id", id.to_string()));
        }
        self.put("/me/player/repeat", &query, None)?;
        Ok(())
    }

    /// Add a track URI to the playback queue.
    pub fn player_queue_add(&self, uri: &str) -> SpotifyResult<()> {
        self.post("/me/player/queue", &[("uri", uri.to_string())], None)?;
        Ok(())
    }

    /// Get a show by id.
    pub fn show(&self, id: &str) -> SpotifyResult<Show> {
        let value = self.get(
            &format!("/shows/{id}"),
            &[("market", self.config().market.clone())],
        )?;
        let wire: WireShow = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("show {id}: {e}")))?;
        Ok(to_show(&wire, None))
    }

    /// One page of show episodes. `limit` is clamped to 1..=50.
    pub fn show_episodes_page(
        &self,
        id: &str,
        offset: u32,
        limit: u32,
    ) -> SpotifyResult<ShowEpisodes> {
        let effective_limit = limit.clamp(1, PAGED_SECTION_LIMIT_MAX);
        let value = self.get(
            &format!("/shows/{id}/episodes"),
            &[
                ("market", self.config().market.clone()),
                ("offset", offset.to_string()),
                ("limit", effective_limit.to_string()),
            ],
        )?;
        let page: WirePaging<WireEpisode> = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("show episodes {id}: {e}")))?;
        let items: Vec<Episode> = page
            .items
            .into_iter()
            .flatten()
            .map(|episode| to_episode(&episode, None))
            .collect();
        let total = page.total.unwrap_or(items.len() as u32);
        let page_offset = page.offset.unwrap_or(offset);
        let page_limit = page.limit.unwrap_or(effective_limit);
        Ok(ShowEpisodes {
            show_id: id.to_string(),
            items,
            total,
            offset: page_offset,
            limit: page_limit,
            next_offset: next_offset_from_next(page.next.as_deref(), page_offset, page_limit),
        })
    }

    /// Show details with the first page of episodes.
    pub fn show_details(&self, id: &str) -> SpotifyResult<ShowDetails> {
        let value = self.get(
            &format!("/shows/{id}"),
            &[("market", self.config().market.clone())],
        )?;
        let wire: WireShow = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("show {id}: {e}")))?;
        let show = to_show(&wire, None);
        if let Some(episodes) = wire.episodes.as_ref() {
            let items: Vec<Episode> = episodes
                .items
                .iter()
                .flatten()
                .map(|episode| to_episode(episode, None))
                .collect();
            let offset = episodes.offset.unwrap_or(0);
            let limit = episodes.limit.unwrap_or(items.len() as u32);
            let total = episodes.total.unwrap_or(show.total_episodes);
            return Ok(ShowDetails {
                show: Show {
                    total_episodes: total,
                    ..show
                },
                episodes: items,
                total_episodes: total,
                offset,
                limit,
                next_offset: next_offset_from_next(episodes.next.as_deref(), offset, limit),
                saved: None,
            });
        }
        let page = self.show_episodes_page(id, 0, PAGED_SECTION_LIMIT_MAX)?;
        Ok(ShowDetails {
            show: Show {
                total_episodes: page.total,
                ..show
            },
            episodes: page.items,
            total_episodes: page.total,
            offset: page.offset,
            limit: page.limit,
            next_offset: page.next_offset,
            saved: None,
        })
    }

    /// Get one episode by id, with its parent show when present.
    pub fn episode(&self, id: &str) -> SpotifyResult<EpisodeDetails> {
        let value = self.get(
            &format!("/episodes/{id}"),
            &[("market", self.config().market.clone())],
        )?;
        let wire: WireEpisode = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("episode {id}: {e}")))?;
        let episode = to_episode(&wire, None);
        let show = wire.show.as_ref().map(show_from_ref);
        Ok(EpisodeDetails { episode, show })
    }

    /// Saved shows for the current user.
    pub fn saved_shows(&self) -> SpotifyResult<Vec<Show>> {
        let items = self.get_paged("/me/shows", &[("market", self.config().market.clone())])?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let saved: WireSavedShow = serde_json::from_value(item)
                .map_err(|e| SpotifyError::Parse(format!("saved show: {e}")))?;
            if let Some(show) = saved.show.as_ref() {
                out.push(to_show(show, Some(true)));
            }
        }
        Ok(out)
    }

    /// Save a show to the current user's library.
    pub fn save_show(&self, id: &str) -> SpotifyResult<()> {
        self.library_save(&format!("spotify:show:{id}"))
    }

    /// Remove a show from the current user's library.
    pub fn remove_show(&self, id: &str) -> SpotifyResult<()> {
        self.library_remove(&format!("spotify:show:{id}"))
    }

    /// Save an episode to the current user's library.
    pub fn save_episode(&self, id: &str) -> SpotifyResult<()> {
        self.library_save(&format!("spotify:episode:{id}"))
    }

    /// Remove an episode from the current user's library.
    pub fn remove_episode(&self, id: &str) -> SpotifyResult<()> {
        self.library_remove(&format!("spotify:episode:{id}"))
    }

    /// Get an audiobook by id.
    pub fn audiobook(&self, id: &str) -> SpotifyResult<Audiobook> {
        let value = self.get(
            &format!("/audiobooks/{id}"),
            &[("market", self.config().market.clone())],
        )?;
        let wire: WireAudiobook = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("audiobook {id}: {e}")))?;
        Ok(to_audiobook(&wire, None))
    }

    /// One page of audiobook chapters. `limit` is clamped to 1..=50.
    pub fn audiobook_chapters_page(
        &self,
        id: &str,
        offset: u32,
        limit: u32,
    ) -> SpotifyResult<ChapterPage> {
        let effective_limit = limit.clamp(1, PAGED_SECTION_LIMIT_MAX);
        let value = self.get(
            &format!("/audiobooks/{id}/chapters"),
            &[
                ("market", self.config().market.clone()),
                ("offset", offset.to_string()),
                ("limit", effective_limit.to_string()),
            ],
        )?;
        let page: WirePaging<WireChapter> = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("audiobook chapters {id}: {e}")))?;
        let items: Vec<Chapter> = page
            .items
            .into_iter()
            .flatten()
            .map(|c| to_chapter(&c))
            .collect();
        let total = page.total.unwrap_or(items.len() as u32);
        let page_offset = page.offset.unwrap_or(offset);
        let page_limit = page.limit.unwrap_or(effective_limit);
        Ok(ChapterPage {
            audiobook_id: id.to_string(),
            items,
            total,
            offset: page_offset,
            limit: page_limit,
            next_offset: next_offset_from_next(page.next.as_deref(), page_offset, page_limit),
        })
    }

    /// Audiobook details with the first page of chapters.
    pub fn audiobook_details(&self, id: &str) -> SpotifyResult<AudiobookDetails> {
        let value = self.get(
            &format!("/audiobooks/{id}"),
            &[("market", self.config().market.clone())],
        )?;
        let wire: WireAudiobook = serde_json::from_value(value)
            .map_err(|e| SpotifyError::Parse(format!("audiobook {id}: {e}")))?;
        let audiobook = to_audiobook(&wire, None);
        if let Some(chapters) = wire.chapters.as_ref() {
            let items: Vec<Chapter> = chapters.items.iter().flatten().map(to_chapter).collect();
            let offset = chapters.offset.unwrap_or(0);
            let limit = chapters.limit.unwrap_or(items.len() as u32);
            let total = chapters.total.unwrap_or(audiobook.total_chapters);
            return Ok(AudiobookDetails {
                audiobook: Audiobook {
                    total_chapters: total,
                    ..audiobook
                },
                chapters: items,
                total_chapters: total,
                offset,
                limit,
                next_offset: next_offset_from_next(chapters.next.as_deref(), offset, limit),
                saved: None,
            });
        }
        let page = self.audiobook_chapters_page(id, 0, PAGED_SECTION_LIMIT_MAX)?;
        Ok(AudiobookDetails {
            audiobook: Audiobook {
                total_chapters: page.total,
                ..audiobook
            },
            chapters: page.items,
            total_chapters: page.total,
            offset: page.offset,
            limit: page.limit,
            next_offset: page.next_offset,
            saved: None,
        })
    }

    /// Saved audiobooks for the current user.
    pub fn saved_audiobooks(&self) -> SpotifyResult<Vec<Audiobook>> {
        let items = self.get_paged(
            "/me/audiobooks",
            &[("market", self.config().market.clone())],
        )?;
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            let saved: WireSavedAudiobook = serde_json::from_value(item)
                .map_err(|e| SpotifyError::Parse(format!("saved audiobook: {e}")))?;
            if let Some(book) = saved.audiobook.as_ref() {
                out.push(to_audiobook(book, Some(true)));
            }
        }
        Ok(out)
    }

    /// Save an audiobook to the current user's library.
    pub fn save_audiobook(&self, id: &str) -> SpotifyResult<()> {
        self.library_save(&format!("spotify:audiobook:{id}"))
    }

    /// Remove an audiobook from the current user's library.
    pub fn remove_audiobook(&self, id: &str) -> SpotifyResult<()> {
        self.library_remove(&format!("spotify:audiobook:{id}"))
    }

    /// Upload a base64 JPEG playlist cover image (validated, max 256 KiB).
    pub fn playlist_set_cover(&self, id: &str, image: &[u8]) -> SpotifyResult<()> {
        let encoded = validate_playlist_cover(image)?;
        let body = json!({ "image": encoded });
        self.put(&format!("/playlists/{id}/images"), &[], Some(&body))?;
        Ok(())
    }

    /// Set playlist visibility (public/private) with PUT.
    pub fn playlist_set_visibility(&self, id: &str, public: bool) -> SpotifyResult<()> {
        let body = json!({ "public": public });
        self.put(&format!("/playlists/{id}"), &[], Some(&body))?;
        Ok(())
    }

    /// Remove a playlist from the library (the Web API has no owned delete).
    pub fn playlist_delete(&self, id: &str) -> SpotifyResult<()> {
        self.library_remove(&format!("spotify:playlist:{id}"))
    }

    /// Resolve a pasted Spotify playlist/album/track reference to track URIs.
    pub fn resolve_import_reference(
        &self,
        reference: &SpotifyRef,
        me_id: Option<&str>,
    ) -> SpotifyResult<Vec<String>> {
        match reference.kind.as_str() {
            "playlist" => {
                let details = self.playlist_get(&reference.id, me_id)?;
                Ok(details
                    .track_list
                    .into_iter()
                    .map(|t| t.uri)
                    .filter(|uri| !uri.is_empty())
                    .collect())
            }
            "album" => {
                let details = self.album_details(&reference.id)?;
                Ok(details
                    .track_list
                    .into_iter()
                    .map(|t| t.uri)
                    .filter(|uri| !uri.is_empty())
                    .collect())
            }
            "track" => {
                let track = self.track(&reference.id)?;
                Ok(track
                    .into_iter()
                    .map(|t| t.uri)
                    .filter(|uri| !uri.is_empty())
                    .collect())
            }
            other => Err(SpotifyError::Unsupported(format!(
                "cannot import Spotify reference type: {other}"
            ))),
        }
    }

    /// Resolve a display name for a context URI.
    #[must_use]
    pub fn context_name(&self, uri: &str) -> Option<String> {
        let parts: Vec<&str> = uri.split(':').collect();
        let kind = parts.get(1).copied().unwrap_or("");
        let id = parts.get(2).copied().unwrap_or("");
        if id.is_empty() {
            return None;
        }
        match kind {
            "playlist" => self
                .get(&format!("/playlists/{id}"), &[("fields", "name".into())])
                .ok()
                .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_string)),
            "album" => self
                .get(&format!("/albums/{id}"), &[])
                .ok()
                .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_string)),
            "artist" => self
                .get(&format!("/artists/{id}"), &[])
                .ok()
                .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_string)),
            "show" => self
                .get(&format!("/shows/{id}"), &[])
                .ok()
                .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_string)),
            "audiobook" => self
                .get(&format!("/audiobooks/{id}"), &[])
                .ok()
                .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_string)),
            _ => None,
        }
    }
}

/// Build the canonical scope list.
#[must_use]
pub fn oauth_scopes() -> Vec<String> {
    WEB_API_SCOPES.iter().map(|s| (*s).to_string()).collect()
}

/// Normalize a URI or bare id to a bare id for a given resource type.
#[must_use]
pub fn bare_id<'a>(uri_or_id: &'a str, kind: &str) -> &'a str {
    let prefix = format!("spotify:{kind}:");
    uri_or_id.strip_prefix(&prefix).unwrap_or(uri_or_id)
}

/// Extract a track id from a URI.
#[must_use]
pub fn track_id_from_uri(uri: &str) -> Option<&str> {
    let rest = uri.strip_prefix("spotify:track:")?;
    if rest.is_empty() {
        None
    } else {
        Some(rest)
    }
}

/// Build a configuration with a custom API base and scopes. Used by tests.
#[must_use]
pub fn config_with_api(api_base: &str) -> SpotifyConfig {
    SpotifyConfig {
        api_base: api_base.trim_end_matches('/').to_string(),
        ..SpotifyConfig::default()
    }
}

/// Collect duplicate-free track URIs from a track list.
#[must_use]
pub fn unique_uris(tracks: &[Track]) -> Vec<String> {
    let mut seen = HashSet::new();
    tracks
        .iter()
        .filter(|t| seen.insert(t.uri.clone()))
        .map(|t| t.uri.clone())
        .collect()
}

/// Group tracks by album id. Used by tests and future cache code.
#[must_use]
pub fn group_by_album(tracks: &[Track]) -> HashMap<String, Vec<Track>> {
    let mut map: HashMap<String, Vec<Track>> = HashMap::new();
    for track in tracks {
        map.entry(track.album.id.clone())
            .or_default()
            .push(track.clone());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rfc3339_to_epoch_ms() {
        assert_eq!(parse_rfc3339_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_rfc3339_ms("2024-05-12T10:30:00Z"),
            Some(1_715_509_800_000)
        );
        assert_eq!(parse_rfc3339_ms("bad"), None);
    }

    #[test]
    fn maps_playback_state() {
        let value = json!({
            "is_playing": true,
            "progress_ms": 1234,
            "shuffle_state": true,
            "repeat_state": "context",
            "device": { "id": "d1", "name": "Spline", "type": "Computer", "is_active": true, "volume_percent": 55 },
            "context": { "uri": "spotify:album:a1", "type": "album" },
            "item": {
                "id": "t1", "uri": "spotify:track:t1", "name": "Song", "duration_ms": 200_000,
                "explicit": false, "is_local": false,
                "artists": [{ "id": "ar1", "uri": "spotify:artist:ar1", "name": "Artist" }],
                "album": { "id": "a1", "uri": "spotify:album:a1", "name": "Album", "images": [{ "url": "https://img/a" }] }
            }
        });
        let state = map_playback(&value).unwrap();
        assert!(!state.paused);
        assert_eq!(state.progress_ms, 1234);
        assert_eq!(state.volume, 0.55);
        assert!(state.shuffle);
        assert_eq!(state.repeat, "context");
        assert_eq!(state.track.unwrap().cover, "https://img/a");
        assert_eq!(state.context.unwrap().kind, "album");
        assert_eq!(map_playback(&Value::Null), None);
    }

    #[test]
    fn maps_search_filter_types() {
        assert_eq!(
            map_search_type("all"),
            vec![
                "track",
                "artist",
                "album",
                "playlist",
                "show",
                "episode",
                "audiobook"
            ]
        );
        assert_eq!(map_search_type("users").len(), 0);
        assert_eq!(map_search_type("user").len(), 0);
        assert_eq!(map_search_type("songs"), vec!["track"]);
        assert_eq!(map_search_type("tracks"), vec!["track"]);
        assert_eq!(map_search_type("artists"), vec!["artist"]);
        assert_eq!(map_search_type("shows"), vec!["show"]);
        assert_eq!(map_search_type("episodes"), vec!["episode"]);
        assert_eq!(map_search_type("audiobooks"), vec!["audiobook"]);
        assert!(map_search_type("all").iter().all(|t| *t != "user"));
    }

    #[test]
    fn bare_id_strips_prefix() {
        assert_eq!(bare_id("spotify:playlist:123", "playlist"), "123");
        assert_eq!(bare_id("123", "playlist"), "123");
        assert_eq!(track_id_from_uri("spotify:track:abc"), Some("abc"));
        assert_eq!(track_id_from_uri("spotify:album:abc"), None);
    }
}
