//! Pure mapping and small helpers for the internal web-player API responses.
//!
//! Every function here takes a parsed `serde_json::Value` and returns Spline
//! models. Keeping the mapping pure lets the tests parse captured responses
//! offline without network access.

use regex::Regex;
use serde_json::{json, Value};

use crate::models::*;

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn text_at(value: &Value, pointer: &str) -> Option<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn u64_at(value: &Value, pointer: &str) -> Option<u64> {
    value.pointer(pointer).and_then(Value::as_u64)
}

fn u32_at(value: &Value, pointer: &str) -> Option<u32> {
    u64_at(value, pointer).and_then(|n| u32::try_from(n).ok())
}

/// Id part after the last `:` of a URI (`spotify:user:x` -> `x`).
#[must_use]
pub fn uri_tail(uri: &str) -> &str {
    uri.rsplit(':').next().unwrap_or(uri)
}

/// Extract the user id/username from `spotify:user:<id>` or a bare value.
#[must_use]
pub fn user_username(value: &str) -> String {
    let trimmed = value.trim();
    trimmed
        .strip_prefix("spotify:user:")
        .unwrap_or(trimmed)
        .to_string()
}

/// Pick the best image URL from a list of `sources` objects (prefers ~300 px).
fn pick_source(sources: &[Value]) -> String {
    let url_of = |s: &Value| s.get("url").and_then(Value::as_str).map(str::to_string);
    let mut best: Option<(u64, String)> = None;
    for source in sources {
        let Some(url) = url_of(source) else { continue };
        let height = source
            .get("height")
            .and_then(Value::as_u64)
            .or_else(|| source.get("maxHeight").and_then(Value::as_u64))
            .unwrap_or(0);
        if height == 300 || height == 320 {
            return url;
        }
        if best.is_none() || height > best.as_ref().map_or(0, |(h, _)| *h) {
            best = Some((height, url));
        }
    }
    best.map_or_default(|(_, url)| url)
}

fn image_url_from_object(value: &Value) -> String {
    if let Some(sources) = value.get("sources").and_then(Value::as_array) {
        return pick_source(sources);
    }
    if let Some(data) = value.get("data") {
        return image_url_from_object(data);
    }
    if let Some(url) = value.as_str() {
        return url.to_string();
    }
    String::new()
}

/// Map one artist-like JSON object (`profile.name`, `uri`, visuals avatar).
fn artist_from_value(data: &Value) -> Artist {
    let uri = text(data, "uri").unwrap_or_default();
    let id = text(data, "id")
        .or_else(|| uri.strip_prefix("spotify:artist:").map(str::to_string))
        .unwrap_or_else(|| uri_tail(&uri).to_string());
    let name = text_at(data, "/profile/name")
        .or_else(|| text(data, "name"))
        .unwrap_or_else(|| id.clone());
    let avatar = data
        .pointer("/visuals/avatarImage/sources")
        .and_then(Value::as_array)
        .map(|s| pick_source(s))
        .or_else(|| {
            data.pointer("/avatar/sources")
                .and_then(Value::as_array)
                .map(|s| pick_source(s))
        })
        .unwrap_or_default();
    Artist {
        id,
        uri: if uri.is_empty() {
            format!("spotify:artist:{}", text(data, "id").unwrap_or_default())
        } else {
            uri
        },
        name,
        avatar: avatar.clone(),
        cover: avatar,
        followers: None,
        monthly_listeners: None,
        bio: None,
        genres: None,
    }
}

fn artists_from_items(artists: Option<&Value>) -> Vec<ArtistRef> {
    let Some(items) = artists
        .and_then(|a| a.get("items"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let data = item.get("data").unwrap_or(item);
            let uri = text(data, "uri")
                .or_else(|| text(data, "id").map(|id| format!("spotify:artist:{id}")))?;
            let id = text(data, "id").unwrap_or_else(|| uri_tail(&uri).to_string());
            let name = text_at(data, "/profile/name")
                .or_else(|| text(data, "name"))
                .unwrap_or_else(|| id.clone());
            let avatar = data
                .pointer("/visuals/avatarImage/sources")
                .and_then(Value::as_array)
                .map(|s| pick_source(s))
                .filter(|s| !s.is_empty());
            Some(ArtistRef {
                id,
                uri,
                name,
                avatar,
            })
        })
        .collect()
}

fn user_ref_from_profile_like(data: &Value, fallback_uri: &str) -> UserRef {
    let uri = text(data, "uri")
        .filter(|u| u.starts_with("spotify:user:"))
        .unwrap_or_else(|| fallback_uri.to_string());
    let id = text_at(data, "/username")
        .or_else(|| text(data, "id"))
        .unwrap_or_else(|| user_username(&uri));
    let name = text_at(data, "/displayName")
        .or_else(|| text(data, "name"))
        .unwrap_or_else(|| id.clone());
    let avatar = data
        .pointer("/avatar/sources")
        .and_then(Value::as_array)
        .map(|s| pick_source(s))
        .or_else(|| {
            data.pointer("/avatarImage/sources")
                .and_then(Value::as_array)
                .map(|s| pick_source(s))
        })
        .or_else(|| text(data, "image_url"))
        .unwrap_or_default();
    UserRef {
        id,
        uri,
        name,
        avatar,
    }
}

// ---------------------------------------------------------------------------
// Browse
// ---------------------------------------------------------------------------

fn playlist_from_browse(data: &Value, outer_uri: Option<&str>) -> Option<Playlist> {
    if text(data, "__typename").as_deref() == Some("NotFound") {
        return None;
    }
    let uri = text(data, "uri").or_else(|| outer_uri.map(str::to_string))?;
    let id = uri
        .split(":playlist:")
        .nth(1)
        .map_or_else(|| uri_tail(&uri).to_string(), str::to_string);
    let name = text(data, "name").unwrap_or_else(|| "Playlist".into());
    let cover = data
        .pointer("/images/items/0/sources")
        .and_then(Value::as_array)
        .map_or_default(|s| pick_source(s));
    let owner_name = text_at(data, "/ownerV2/data/name")
        .or_else(|| text_at(data, "/owner/name"))
        .unwrap_or_else(|| "Spotify".into());
    let owner_uri = text_at(data, "/ownerV2/data/uri").unwrap_or_default();
    let owner_username = text_at(data, "/ownerV2/data/username").unwrap_or_default();
    let owner_id = if owner_username.is_empty() {
        if owner_uri.is_empty() {
            String::new()
        } else {
            user_username(&owner_uri)
        }
    } else {
        user_username(&owner_username)
    };
    let owner_avatar = data
        .pointer("/ownerV2/data/avatar/sources")
        .and_then(Value::as_array)
        .map_or_default(|s| pick_source(s));
    let description = text(data, "description");
    let track_count = u32_at(data, "/content/totalCount")
        .or_else(|| u32_at(data, "/tracks/totalCount"))
        .unwrap_or(0);
    Some(Playlist {
        id,
        uri,
        name,
        description,
        owner: UserRef {
            id: owner_id,
            uri: owner_uri,
            name: owner_name,
            avatar: owner_avatar,
        },
        cover,
        track_count,
        duration_ms: None,
        is_owned: false,
        is_public: None,
        is_external: None,
        is_liked: None,
        is_local_files: None,
    })
}

fn album_from_browse(data: &Value) -> Option<Album> {
    let uri = text(data, "uri")?;
    let id = text(data, "id").unwrap_or_else(|| uri_tail(&uri).to_string());
    let name = text(data, "name").unwrap_or_else(|| "Album".into());
    let cover = data
        .pointer("/coverArt/sources")
        .and_then(Value::as_array)
        .map_or_default(|s| pick_source(s));
    let artists = artists_from_items(data.get("artists"));
    let release = text_at(data, "/date/isoString");
    let year = u32_at(data, "/date/year")
        .or_else(|| {
            release
                .as_deref()
                .and_then(|r| r.get(0..4))
                .and_then(|y| y.parse::<u32>().ok())
        })
        .unwrap_or(0);
    let track_count = u32_at(data, "/tracks/totalCount").unwrap_or(0);
    Some(Album {
        id,
        uri,
        name,
        artists,
        cover,
        year,
        release_date: release,
        album_type: "album".into(),
        track_count,
        duration_ms: None,
        is_liked: None,
    })
}

fn track_album_from(data: &Value) -> TrackAlbum {
    let alb = data.get("albumOfTrack").unwrap_or(data);
    let uri = text(alb, "uri").unwrap_or_default();
    let id = text(alb, "id").unwrap_or_else(|| uri_tail(&uri).to_string());
    let cover = alb
        .pointer("/coverArt/sources")
        .and_then(Value::as_array)
        .map_or_default(|s| pick_source(s));
    TrackAlbum {
        id,
        uri,
        name: text(alb, "name").unwrap_or_default(),
        cover: cover.clone(),
    }
}

/// Map a Spotify internal track object (`Track` from pathfinder) to `Track`.
#[must_use]
pub fn track_from_internal(data: &Value) -> Track {
    let uri = text(data, "uri").unwrap_or_default();
    let id = text(data, "id").unwrap_or_else(|| uri_tail(&uri).to_string());
    let album = track_album_from(data);
    let artists = artists_from_items(data.get("artists"));
    let duration_ms = u64_at(data, "/duration/totalMilliseconds")
        .or_else(|| u64_at(data, "/duration"))
        .unwrap_or(0);
    let explicit =
        text_at(data, "/contentRating/label").is_some_and(|l| l.eq_ignore_ascii_case("EXPLICIT"));
    let playable = data
        .pointer("/playability/playable")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Track {
        id,
        uri,
        name: text(data, "name").unwrap_or_default(),
        artists,
        album: album.clone(),
        cover: album.cover,
        duration_ms,
        explicit,
        is_local: false,
        is_playable: playable,
        added_at: None,
        popularity: None,
        is_liked: None,
    }
}

fn card_from_item(item: &Value) -> Option<BrowseCard> {
    let outer_uri = text(item, "uri");
    let content = item.get("content")?;
    let typename = text(content, "__typename").unwrap_or_default();
    let data = content.get("data")?;
    let kind = match typename.as_str() {
        "PlaylistResponseWrapper" => "playlist",
        "AlbumResponseWrapper" => "album",
        "ArtistResponseWrapper" => "artist",
        "TrackResponseWrapper" => "track",
        "UserResponseWrapper" => "user",
        "BrowseSectionContainerWrapper" | "BrowseSectionContainer" => "category",
        _ => "link",
    };
    match kind {
        "playlist" => {
            let playlist = playlist_from_browse(data, outer_uri.as_deref())?;
            let subtitle = playlist
                .description
                .clone()
                .unwrap_or_else(|| playlist.owner.name.clone());
            Some(BrowseCard {
                id: playlist.id.clone(),
                uri: playlist.uri.clone(),
                kind: kind.into(),
                title: playlist.name.clone(),
                subtitle,
                cover: playlist.cover.clone(),
                round: false,
                background_color: None,
                playlist: Some(playlist),
                album: None,
                artist: None,
                track: None,
            })
        }
        "album" => {
            let album = album_from_browse(data)?;
            let subtitle = album
                .artists
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Some(BrowseCard {
                id: album.id.clone(),
                uri: album.uri.clone(),
                kind: kind.into(),
                title: album.name.clone(),
                subtitle,
                cover: album.cover.clone(),
                round: false,
                background_color: None,
                playlist: None,
                album: Some(album),
                artist: None,
                track: None,
            })
        }
        "artist" => {
            let artist = artist_from_value(data);
            Some(BrowseCard {
                id: artist.id.clone(),
                uri: artist.uri.clone(),
                kind: kind.into(),
                title: artist.name.clone(),
                subtitle: "Artist".into(),
                cover: artist.avatar.clone(),
                round: true,
                background_color: None,
                playlist: None,
                album: None,
                artist: Some(artist),
                track: None,
            })
        }
        "track" => {
            let track = track_from_internal(data);
            let subtitle = track
                .artists
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Some(BrowseCard {
                id: track.id.clone(),
                uri: track.uri.clone(),
                kind: kind.into(),
                title: track.name.clone(),
                subtitle,
                cover: track.cover.clone(),
                round: false,
                background_color: None,
                playlist: None,
                album: None,
                artist: None,
                track: Some(track),
            })
        }
        "user" => {
            let fallback = outer_uri.clone().unwrap_or_default();
            let user = user_ref_from_profile_like(data, &fallback);
            Some(BrowseCard {
                id: user.id.clone(),
                uri: user.uri.clone(),
                kind: kind.into(),
                title: user.name.clone(),
                subtitle: format!("@{}", user.id),
                cover: user.avatar.clone(),
                round: true,
                background_color: None,
                playlist: None,
                album: None,
                artist: None,
                track: None,
            })
        }
        "category" => {
            let rep = data.get("data").and_then(|d| d.get("cardRepresentation"));
            let rep = rep.unwrap_or(data);
            let title = text_at(rep, "/title/transformedLabel")
                .or_else(|| text(rep, "title"))
                .unwrap_or_else(|| "Browse".into());
            let cover = rep
                .pointer("/artwork/sources")
                .and_then(Value::as_array)
                .map_or_default(|s| pick_source(s));
            let background =
                text_at(rep, "/backgroundColor/hex").or_else(|| text_at(rep, "/backgroundColor"));
            let uri = outer_uri.clone().unwrap_or_default();
            let id = uri
                .strip_prefix("spotify:page:")
                .map_or_else(|| uri_tail(&uri).to_string(), str::to_string);
            if uri.is_empty() && title.is_empty() {
                return None;
            }
            Some(BrowseCard {
                id,
                uri,
                kind: kind.into(),
                title,
                subtitle: String::new(),
                cover,
                round: false,
                background_color: background,
                playlist: None,
                album: None,
                artist: None,
                track: None,
            })
        }
        _ => {
            let title = text_at(data, "/title/transformedLabel")
                .or_else(|| text(data, "title"))
                .or_else(|| text(data, "name"))
                .or_else(|| outer_uri.as_deref().map(str::to_string))
                .unwrap_or_else(|| "Spotify".into());
            Some(BrowseCard {
                id: outer_uri
                    .as_deref()
                    .map_or_else(|| title.clone(), |u| uri_tail(u).to_string()),
                uri: outer_uri.unwrap_or_default(),
                kind: "link".into(),
                title,
                subtitle: String::new(),
                cover: String::new(),
                round: false,
                background_color: None,
                playlist: None,
                album: None,
                artist: None,
                track: None,
            })
        }
    }
}

fn section_title(data: &Value) -> String {
    text_at(data, "/title/transformedLabel")
        .or_else(|| text(data, "title"))
        .or_else(|| text_at(data, "/subtitle/transformedLabel"))
        .or_else(|| {
            if text(data, "__typename").as_deref() == Some("BrowseRelatedSectionData") {
                Some("Explore all categories".into())
            } else {
                None
            }
        })
        .unwrap_or_else(|| "Browse".into())
}

fn slug(text_value: &str) -> String {
    let mut out = String::with_capacity(text_value.len());
    let mut dash = false;
    for ch in text_value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

fn map_section(raw: &Value, uri_hint: Option<&str>) -> BrowseSection {
    let data = raw.get("data").unwrap_or(raw);
    let title = section_title(data);
    let subtitle = text_at(data, "/subtitle/transformedLabel").or_else(|| text(data, "subtitle"));
    let kind = text(data, "__typename").unwrap_or_default();
    let raw_uri = text(raw, "uri").or_else(|| uri_hint.map(str::to_string));
    let items_raw = raw
        .pointer("/sectionItems/items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let items: Vec<BrowseCard> = items_raw.iter().filter_map(card_from_item).collect();
    let total = u32_at(raw, "/sectionItems/totalCount");
    let next_offset = u32_at(raw, "/sectionItems/pagingInfo/nextOffset");
    let id = raw_uri
        .clone()
        .unwrap_or_else(|| format!("section-{}", slug(&title)));
    BrowseSection {
        id,
        uri: raw_uri,
        title,
        subtitle,
        kind,
        items,
        total,
        next_offset,
    }
}

fn category_from_card(card: &BrowseCard) -> Option<BrowseCategory> {
    if card.kind != "category" || card.uri.is_empty() {
        return None;
    }
    Some(BrowseCategory {
        id: card.id.clone(),
        uri: card.uri.clone(),
        title: card.title.clone(),
        cover: card.cover.clone(),
        background_color: card.background_color.clone(),
    })
}

/// Map a captured `browseAll` response.
#[must_use]
pub fn map_browse_all(value: &Value) -> BrowseAll {
    let sections_raw = value
        .pointer("/data/browseStart/sections/items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let sections: Vec<BrowseSection> = sections_raw
        .iter()
        .map(|raw| map_section(raw, None))
        .collect();
    let mut categories = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for section in &sections {
        let is_grid = section.kind == "BrowseGridSectionData"
            || section.title.eq_ignore_ascii_case("Browse all");
        if is_grid {
            for card in &section.items {
                if let Some(category) = category_from_card(card) {
                    if seen.insert(category.uri.clone()) {
                        categories.push(category);
                    }
                }
            }
        }
    }
    if categories.is_empty() {
        for section in &sections {
            for card in &section.items {
                if let Some(category) = category_from_card(card) {
                    if seen.insert(category.uri.clone()) {
                        categories.push(category);
                    }
                }
            }
        }
    }
    BrowseAll {
        categories,
        sections,
    }
}

/// Map a captured `browsePage` response.
#[must_use]
pub fn map_browse_page(value: &Value, uri_hint: &str) -> BrowsePage {
    let browse = value.pointer("/data/browse").unwrap_or(&Value::Null);
    let title = text_at(browse, "/header/title/transformedLabel")
        .or_else(|| text_at(browse, "/header/title"))
        .unwrap_or_else(|| "Browse".into());
    let subtitle = text_at(browse, "/header/subtitle/transformedLabel")
        .or_else(|| text_at(browse, "/header/subtitle"));
    let color = text_at(browse, "/header/color/hex").or_else(|| text_at(browse, "/header/color"));
    let background_image = text_at(browse, "/header/backgroundImage/url").or_else(|| {
        browse
            .pointer("/header/backgroundImage/sources")
            .map(image_url_from_object)
            .filter(|s| !s.is_empty())
    });
    let sections_raw = browse
        .pointer("/sections/items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let sections: Vec<BrowseSection> = sections_raw
        .iter()
        .map(|raw| {
            let mut section = map_section(raw, None);
            if section.uri.is_none() {
                section.uri = text(raw, "uri").or_else(|| Some(section.id.clone()));
            }
            section
        })
        .collect();
    let next_offset = u32_at(browse, "/sections/pagingInfo/nextOffset");
    let uri = text(browse, "uri").unwrap_or_else(|| uri_hint.to_string());
    BrowsePage {
        uri,
        title,
        subtitle,
        color,
        background_image,
        sections,
        next_offset,
    }
}

/// Map a captured `browseSection` response.
#[must_use]
pub fn map_browse_section(value: &Value, uri_hint: &str) -> BrowseSection {
    let root = value.pointer("/data/browseSection").unwrap_or(&Value::Null);
    let mut section = map_section(root, Some(uri_hint));
    if section.uri.is_none() {
        section.uri = Some(uri_hint.to_string());
    }
    if section.id.is_empty() {
        section.id = uri_hint.to_string();
    }
    if section.kind.is_empty() {
        section.kind = "BrowseSection".into();
    }
    if section.title.is_empty() || section.title == "Browse" {
        section.title = section_title(root.get("data").unwrap_or(root));
    }
    section
}

/// Map `queryArtistRelated`.
#[must_use]
pub fn map_related_artists(value: &Value) -> Vec<Artist> {
    value
        .pointer("/data/artistUnion/relatedContent/relatedArtists/items")
        .and_then(Value::as_array)
        .map_or_default(|items| items.iter().map(artist_from_value).collect())
}

// ---------------------------------------------------------------------------
// Credits
// ---------------------------------------------------------------------------

fn map_credits_trait(credits_trait: &Value, track_uri: &str) -> TrackCredits {
    let mut contributors = Vec::new();
    if let Some(items) = credits_trait
        .pointer("/contributors/items")
        .and_then(Value::as_array)
    {
        for item in items {
            let name = text(item, "name").unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let role = text(item, "role").unwrap_or_default();
            let role_group = text_at(item, "/roleGroup/name").unwrap_or_else(|| "Other".into());
            let uri = item
                .get("uri")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let url = item
                .get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let has_ai_attribution = item
                .pointer("/aiAttribution/hasAiAttribution")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            contributors.push(CreditContributor {
                name,
                role,
                role_group,
                uri,
                url,
                has_ai_attribution,
                avatar: None,
            });
        }
    }
    let mut groups: Vec<CreditGroup> = Vec::new();
    for contributor in &contributors {
        if let Some(group) = groups.iter_mut().find(|g| g.name == contributor.role_group) {
            group.contributors.push(contributor.clone());
        } else {
            groups.push(CreditGroup {
                name: contributor.role_group.clone(),
                contributors: vec![contributor.clone()],
            });
        }
    }
    let sources = credits_trait
        .pointer("/sources/items")
        .and_then(Value::as_array)
        .map_or_default(|items| items.iter().filter_map(|item| text(item, "name")).collect());
    TrackCredits {
        track_uri: track_uri.to_string(),
        groups,
        contributors,
        sources,
    }
}

/// Map `queryTrackCreditsGroupedModal`.
#[must_use]
pub fn map_track_credits(value: &Value, track_uri: &str) -> TrackCredits {
    let credits = value
        .pointer("/data/trackUnion/creditsTrait")
        .cloned()
        .unwrap_or(Value::Null);
    map_credits_trait(&credits, track_uri)
}

// ---------------------------------------------------------------------------
// Profiles and users
// ---------------------------------------------------------------------------

/// Map a public profile JSON from `user-profile-view/v3/profile/{id}`.
#[must_use]
pub fn map_user_profile(value: &Value) -> UserProfile {
    let uri = text(value, "uri").unwrap_or_default();
    let username = user_username(&uri);
    let id = if username.is_empty() {
        text(value, "account_id").unwrap_or_default()
    } else {
        username.clone()
    };
    let public_playlists = value
        .get("public_playlists")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let uri = text(item, "uri")?;
                    let id = uri
                        .split(":playlist:")
                        .nth(1)
                        .map_or_else(|| uri_tail(&uri).to_string(), str::to_string);
                    let owner_uri = text(item, "owner_uri").unwrap_or_default();
                    let owner_name = text(item, "owner_name").unwrap_or_else(|| "Spotify".into());
                    Some(Playlist {
                        id,
                        uri,
                        name: text(item, "name").unwrap_or_else(|| "Playlist".into()),
                        description: None,
                        owner: UserRef {
                            id: user_username(&owner_uri),
                            uri: owner_uri,
                            name: owner_name,
                            avatar: String::new(),
                        },
                        cover: text(item, "image_url").unwrap_or_default(),
                        track_count: 0,
                        duration_ms: None,
                        is_owned: false,
                        is_public: Some(true),
                        is_external: None,
                        is_liked: None,
                        is_local_files: None,
                    })
                })
                .collect()
        });
    UserProfile {
        id,
        uri: if uri.is_empty() {
            format!("spotify:user:{username}")
        } else {
            uri
        },
        username,
        name: text(value, "name").unwrap_or_else(|| "Spotify user".into()),
        avatar: text(value, "image_url").unwrap_or_default(),
        followers: u64_at(value, "/followers_count"),
        following: u64_at(value, "/following_count"),
        public_playlists,
        total_public_playlists: u32_at(value, "/total_public_playlists_count"),
    }
}

/// Map `searchUsers` (or `searchV2.users`) into user references.
#[must_use]
pub fn map_search_users(value: &Value) -> Vec<UserRef> {
    let Some(items) = value
        .pointer("/data/searchV2/users/items")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let data = item.get("data").unwrap_or(item);
            let uri = text(data, "uri")?;
            if !uri.starts_with("spotify:user:") {
                return None;
            }
            Some(user_ref_from_profile_like(data, &uri))
        })
        .collect()
}

/// Map `searchDesktop` track results.
#[must_use]
pub fn map_search_desktop_tracks(value: &Value) -> Vec<Track> {
    let Some(items) = value
        .pointer("/data/searchV2/tracksV2/items")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|entry| {
            let content = entry.get("item").unwrap_or(entry);
            let data = content.get("data").unwrap_or(content);
            if text(data, "__typename").as_deref() == Some("NotFound") {
                return None;
            }
            let uri = text(data, "uri")?;
            if !uri.starts_with("spotify:track:") {
                return None;
            }
            Some(track_from_internal(data))
        })
        .collect()
}

fn search_section_items<'a>(value: &'a Value, section: &str) -> Vec<&'a Value> {
    let Some(items) = value
        .pointer(&format!("/data/searchV2/{section}/items"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|entry| {
            if entry.is_null() {
                return None;
            }
            let content = entry.get("item").unwrap_or(entry);
            let data = content.get("data").unwrap_or(content);
            if text(data, "__typename").as_deref() == Some("NotFound") {
                return None;
            }
            Some(data)
        })
        .collect()
}

/// Map `searchDesktop` artist results.
#[must_use]
pub fn map_search_desktop_artists(value: &Value) -> Vec<Artist> {
    search_section_items(value, "artists")
        .into_iter()
        .filter_map(|data| {
            let uri = text(data, "uri")?;
            if !uri.starts_with("spotify:artist:") {
                return None;
            }
            Some(artist_from_value(data))
        })
        .collect()
}

/// Map `searchDesktop` album results.
#[must_use]
pub fn map_search_desktop_albums(value: &Value) -> Vec<Album> {
    search_section_items(value, "albumsV2")
        .into_iter()
        .filter_map(|data| {
            let uri = text(data, "uri")?;
            if !uri.starts_with("spotify:album:") {
                return None;
            }
            let mut album = album_from_browse(data)?;
            if let Some(kind) = text(data, "type") {
                album.album_type = kind.to_ascii_lowercase();
            }
            Some(album)
        })
        .collect()
}

/// Map `searchDesktop` playlist results.
#[must_use]
pub fn map_search_desktop_playlists(value: &Value) -> Vec<Playlist> {
    search_section_items(value, "playlists")
        .into_iter()
        .filter_map(|data| {
            let uri = text(data, "uri")?;
            if !uri.starts_with("spotify:playlist:") {
                return None;
            }
            playlist_from_browse(data, None)
        })
        .collect()
}

/// Map `searchDesktop` podcast/show results.
#[must_use]
pub fn map_search_desktop_shows(value: &Value) -> Vec<Show> {
    search_section_items(value, "podcasts")
        .into_iter()
        .filter_map(|data| {
            let uri = text(data, "uri")?;
            if !uri.starts_with("spotify:show:") {
                return None;
            }
            let id = text(data, "id").unwrap_or_else(|| uri_tail(&uri).to_string());
            let cover = data
                .pointer("/coverArt/sources")
                .and_then(Value::as_array)
                .map_or_default(|s| pick_source(s));
            let publisher = text_at(data, "/publisher/name").unwrap_or_default();
            let explicit = text_at(data, "/contentRating/label")
                .is_some_and(|label| label.eq_ignore_ascii_case("EXPLICIT"));
            Some(Show {
                id,
                uri,
                name: text(data, "name").unwrap_or_else(|| "Podcast".into()),
                publisher,
                cover,
                description: text(data, "description"),
                explicit,
                total_episodes: u32_at(data, "/episodes/totalCount").unwrap_or(0),
                languages: Vec::new(),
                is_saved: None,
            })
        })
        .collect()
}

/// Map `searchDesktop` episode results.
#[must_use]
pub fn map_search_desktop_episodes(value: &Value) -> Vec<Episode> {
    search_section_items(value, "episodes")
        .into_iter()
        .filter_map(|data| {
            let uri = text(data, "uri")?;
            if !uri.starts_with("spotify:episode:") {
                return None;
            }
            let id = text(data, "id").unwrap_or_else(|| uri_tail(&uri).to_string());
            let podcast = data.pointer("/podcastV2/data");
            let show_uri = podcast.and_then(|p| text(p, "uri")).unwrap_or_default();
            let show_id = podcast.and_then(|p| text(p, "id")).unwrap_or_else(|| {
                if show_uri.is_empty() {
                    String::new()
                } else {
                    uri_tail(&show_uri).to_string()
                }
            });
            let show_name = podcast.and_then(|p| text(p, "name")).unwrap_or_default();
            let publisher = podcast
                .and_then(|p| text_at(p, "/publisher/name"))
                .unwrap_or_default();
            let own_cover = data
                .pointer("/coverArt/sources")
                .and_then(Value::as_array)
                .map_or_default(|s| pick_source(s));
            let cover = if own_cover.is_empty() {
                podcast
                    .and_then(|p| p.pointer("/coverArt/sources"))
                    .and_then(Value::as_array)
                    .map_or_default(|s| pick_source(s))
            } else {
                own_cover
            };
            let played_state = text_at(data, "/playedState/state");
            let is_played = played_state.as_deref().map(|state| state != "NOT_STARTED");
            let resume_position_ms = if is_played == Some(true) {
                u64_at(data, "/playedState/playPositionMilliseconds")
            } else {
                None
            };
            Some(Episode {
                id,
                uri,
                name: text(data, "name").unwrap_or_default(),
                description: text(data, "description").unwrap_or_default(),
                show_id,
                show_name,
                publisher,
                cover,
                duration_ms: u64_at(data, "/duration/totalMilliseconds").unwrap_or(0),
                release_date: text_at(data, "/releaseDate/isoString"),
                release_date_ms: None,
                explicit: text_at(data, "/contentRating/label")
                    .is_some_and(|label| label.eq_ignore_ascii_case("EXPLICIT")),
                is_playable: data
                    .pointer("/playability/playable")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
                is_externally_hosted: false,
                is_played,
                resume_position_ms,
                is_saved: None,
            })
        })
        .collect()
}

/// Map `searchDesktop` audiobook results.
#[must_use]
pub fn map_search_desktop_audiobooks(value: &Value) -> Vec<Audiobook> {
    search_section_items(value, "audiobooks")
        .into_iter()
        .filter_map(|data| {
            let uri = text(data, "uri")?;
            let id = text(data, "id").unwrap_or_else(|| uri_tail(&uri).to_string());
            let cover = data
                .pointer("/coverArt/sources")
                .and_then(Value::as_array)
                .map_or_default(|s| pick_source(s));
            let authors = data
                .get("authorsV2")
                .and_then(Value::as_array)
                .map_or_default(|authors| {
                    authors
                        .iter()
                        .filter_map(|author| text(author, "name"))
                        .collect()
                });
            Some(Audiobook {
                id,
                uri,
                name: text(data, "name").unwrap_or_else(|| "Audiobook".into()),
                authors,
                narrators: Vec::new(),
                publisher: text_at(data, "/publisher/name").unwrap_or_default(),
                cover,
                description: text(data, "description"),
                explicit: text_at(data, "/contentRating/label")
                    .is_some_and(|label| label.eq_ignore_ascii_case("EXPLICIT")),
                total_chapters: u32_at(data, "/chapters/totalCount").unwrap_or(0),
                edition: None,
                languages: Vec::new(),
                is_saved: None,
            })
        })
        .collect()
}

/// Map `searchDesktop` results for any public search filter.
///
/// `all` (or an unknown filter) returns tracks, artists, albums, playlists,
/// shows, episodes, and audiobooks in the same order as the Web API search.
#[must_use]
pub fn map_search_desktop_items(value: &Value, filter: &str) -> Vec<SearchItem> {
    use crate::spotify::api::{
        search_album_item, search_artist_item, search_audiobook_item, search_episode_item,
        search_playlist_item, search_show_item, search_track_item,
    };
    let mut items = Vec::new();
    let filter = filter.to_ascii_lowercase();
    let push_tracks = |items: &mut Vec<SearchItem>| {
        items.extend(
            map_search_desktop_tracks(value)
                .iter()
                .map(search_track_item),
        );
    };
    let push_artists = |items: &mut Vec<SearchItem>| {
        items.extend(
            map_search_desktop_artists(value)
                .iter()
                .map(search_artist_item),
        );
    };
    let push_albums = |items: &mut Vec<SearchItem>| {
        items.extend(
            map_search_desktop_albums(value)
                .iter()
                .map(search_album_item),
        );
    };
    let push_playlists = |items: &mut Vec<SearchItem>| {
        items.extend(
            map_search_desktop_playlists(value)
                .iter()
                .map(search_playlist_item),
        );
    };
    let push_shows = |items: &mut Vec<SearchItem>| {
        items.extend(map_search_desktop_shows(value).iter().map(search_show_item));
    };
    let push_episodes = |items: &mut Vec<SearchItem>| {
        items.extend(
            map_search_desktop_episodes(value)
                .iter()
                .map(search_episode_item),
        );
    };
    let push_audiobooks = |items: &mut Vec<SearchItem>| {
        items.extend(
            map_search_desktop_audiobooks(value)
                .iter()
                .map(search_audiobook_item),
        );
    };
    match filter.as_str() {
        "songs" | "tracks" => push_tracks(&mut items),
        "artists" | "artist" => push_artists(&mut items),
        "albums" | "album" => push_albums(&mut items),
        "playlists" | "playlist" => push_playlists(&mut items),
        "shows" | "show" | "podcasts" => push_shows(&mut items),
        "episodes" | "episode" => push_episodes(&mut items),
        "audiobooks" | "audiobook" => push_audiobooks(&mut items),
        "users" | "user" => items.extend(map_search_users(value).iter().map(search_user_item)),
        _ => {
            push_tracks(&mut items);
            push_artists(&mut items);
            push_albums(&mut items);
            push_playlists(&mut items);
            push_shows(&mut items);
            push_episodes(&mut items);
            push_audiobooks(&mut items);
        }
    }
    items
}

/// Convert a `UserRef` into a `SearchItem` for the `"users"` search filter.
#[must_use]
pub fn search_user_item(user: &UserRef) -> SearchItem {
    SearchItem {
        id: user.id.clone(),
        uri: user.uri.clone(),
        kind: "user".into(),
        title: user.name.clone(),
        subtitle: format!("@{}", user.id),
        cover: user.avatar.clone(),
        round: true,
        duration_ms: None,
        explicit: None,
        meta: None,
        track: None,
    }
}

// ---------------------------------------------------------------------------
// Now Playing panel
// ---------------------------------------------------------------------------

fn map_concerts(value: &Value) -> Vec<Concert> {
    let Some(items) = value
        .pointer("/goods/concerts/items")
        .or_else(|| value.pointer("/concerts/items"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|entry| {
            let data = entry.get("data").unwrap_or(entry);
            let title = text(data, "title")?;
            let artists = data
                .pointer("/artists/items")
                .and_then(Value::as_array)
                .map_or_default(|list| {
                    list.iter()
                        .filter_map(|a| {
                            let item = a.get("data").unwrap_or(a);
                            let uri = text(item, "uri")?;
                            Some(ArtistRef {
                                id: text(item, "id").unwrap_or_else(|| uri_tail(&uri).to_string()),
                                uri,
                                name: text_at(item, "/profile/name").unwrap_or_default(),
                                avatar: None,
                            })
                        })
                        .collect()
                });
            Some(Concert {
                title,
                uri: text(data, "uri").unwrap_or_default(),
                city: text_at(data, "/location/city").unwrap_or_default(),
                venue: text_at(data, "/location/name"),
                date: text(data, "startDateIsoString").unwrap_or_default(),
                artists,
            })
        })
        .collect()
}

fn map_merch(value: &Value) -> Vec<MerchItem> {
    let Some(items) = value.pointer("/merch/items").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = text(item, "nameV2")
                .or_else(|| text(item, "name"))
                .or_else(|| text(item, "title"))?;
            let price = text(item, "price")
                .or_else(|| text(item, "displayPrice"))
                .or_else(|| text_at(item, "/price/formatted"))
                .or_else(|| {
                    item.get("price").and_then(|p| {
                        let value = p.get("value").and_then(Value::as_str)?;
                        let currency = p.get("currency").and_then(Value::as_str).unwrap_or("");
                        Some(format!("{value} {currency}").trim().to_string())
                    })
                });
            let image = item
                .pointer("/image/sources")
                .and_then(Value::as_array)
                .map(|s| pick_source(s))
                .or_else(|| text(item, "imageUrl"))
                .or_else(|| text(item, "image"));
            Some(MerchItem {
                name,
                price,
                url: text(item, "url").or_else(|| text(item, "uri")),
                image,
            })
        })
        .collect()
}

fn map_related_videos(value: &Value) -> Vec<RelatedVideo> {
    let Some(items) = value
        .pointer("/relatedVideos/items")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let data = item.pointer("/trackOfVideo/data").unwrap_or(item);
            let uri = text(data, "uri")
                .or_else(|| text(item, "uri"))
                .unwrap_or_default();
            let title = text(data, "name")
                .or_else(|| text(item, "title"))
                .or_else(|| text(item, "name"))
                .unwrap_or_else(|| "Music video".into());
            let thumbnail = data
                .pointer("/albumOfTrack/coverArt/sources")
                .and_then(Value::as_array)
                .map(|s| pick_source(s))
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    item.pointer("/thumbnail/sources")
                        .and_then(Value::as_array)
                        .map(|s| pick_source(s))
                });
            let artist = data
                .pointer("/artists/items/0/profile/name")
                .and_then(Value::as_str)
                .map(str::to_string);
            RelatedVideo {
                uri,
                title,
                thumbnail,
                artist,
            }
        })
        .collect()
}

fn map_artist_panel(artist_union: &Value, fallback: Option<&Value>) -> Option<ArtistPanel> {
    if artist_union.is_null() && fallback.is_none() {
        return None;
    }
    let primary = if artist_union.is_null() {
        fallback.unwrap_or(&Value::Null)
    } else {
        artist_union
    };
    let fallback = fallback.filter(|_| !artist_union.is_null());
    let mut artist = artist_from_value(primary);
    if artist.avatar.is_empty() {
        if let Some(fb) = fallback {
            let alt = artist_from_value(fb);
            if !alt.avatar.is_empty() {
                artist.avatar = alt.avatar.clone();
                artist.cover = alt.avatar;
            }
        }
    }
    if artist.name.is_empty() || artist.name == artist.id {
        if let Some(fb) = fallback {
            let alt = artist_from_value(fb);
            if !alt.name.is_empty() {
                artist.name = alt.name;
            }
        }
    }
    let bio = text_at(primary, "/profile/biography/text")
        .or_else(|| fallback.and_then(|fb| text_at(fb, "/profile/biography/text")));
    let followers = u64_at(primary, "/stats/followers")
        .or_else(|| fallback.and_then(|fb| u64_at(fb, "/stats/followers")));
    let monthly_listeners = u64_at(primary, "/stats/monthlyListeners")
        .or_else(|| fallback.and_then(|fb| u64_at(fb, "/stats/monthlyListeners")));
    let world_rank = u32_at(primary, "/stats/worldRank")
        .or_else(|| fallback.and_then(|fb| u32_at(fb, "/stats/worldRank")))
        .filter(|rank| *rank > 0);
    let cities_source = primary
        .pointer("/stats/topCities/items")
        .or_else(|| fallback.and_then(|fb| fb.pointer("/stats/topCities/items")));
    let top_cities = cities_source
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(ArtistCity {
                        city: text(item, "city")?,
                        country: text(item, "country"),
                        region: text(item, "region"),
                        listeners: u64_at(item, "/numberOfListeners"),
                    })
                })
                .collect()
        });
    let links_source = primary
        .pointer("/profile/externalLinks/items")
        .or_else(|| fallback.and_then(|fb| fb.pointer("/profile/externalLinks/items")));
    let external_links = links_source
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(ExternalLink {
                        name: text(item, "name")?,
                        url: text(item, "url")?,
                    })
                })
                .collect()
        });
    let header_image = primary
        .pointer("/headerImage/data/sources")
        .and_then(Value::as_array)
        .map(|s| pick_source(s))
        .filter(|s| !s.is_empty());
    let verified = primary
        .pointer("/onPlatformReputationTrait/verification/isVerified")
        .and_then(Value::as_bool)
        .or_else(|| {
            fallback.and_then(|fb| {
                fb.pointer("/onPlatformReputationTrait/verification/isVerified")
                    .and_then(Value::as_bool)
            })
        });
    artist.followers = followers;
    artist.monthly_listeners = monthly_listeners;
    artist.bio = bio.clone();
    Some(ArtistPanel {
        artist,
        bio,
        monthly_listeners,
        followers,
        world_rank,
        top_cities,
        external_links,
        header_image,
        verified,
    })
}

fn canvas_url_from(value: &Value) -> Option<String> {
    let canvas = value
        .pointer("/trackUnion/canvas")
        .or_else(|| value.pointer("/data/trackUnion/canvas"))?;
    if let Some(url) = canvas.as_str() {
        return Some(url.to_string()).filter(|s| !s.is_empty());
    }
    text(canvas, "url").or_else(|| {
        canvas
            .pointer("/sources")
            .and_then(Value::as_array)
            .map(|s| pick_source(s))
            .filter(|s| !s.is_empty())
    })
}

fn credits_from_npv(value: &Value, track_uri: &str) -> TrackCredits {
    let credits = value
        .pointer("/data/trackUnion/creditsTrait")
        .or_else(|| value.pointer("/trackUnion/creditsTrait"))
        .cloned()
        .unwrap_or(Value::Null);
    map_credits_trait(&credits, track_uri)
}

/// Build a Now Playing panel from the responses of `queryNpvArtist`,
/// `npvV2TrackSupplementalSections`, and optionally `queryArtistAboutModal`.
#[must_use]
pub fn map_npv_panel(
    track_uri: &str,
    npv_artist: Option<&Value>,
    about: Option<&Value>,
    supplemental: Option<&Value>,
    canvas: Option<&Value>,
    preview: Option<&Value>,
    credits_fallback: Option<&TrackCredits>,
) -> NpvPanel {
    let artist_union = npv_artist
        .and_then(|v| v.pointer("/data/artistUnion"))
        .unwrap_or(&Value::Null);
    let about_union = about
        .and_then(|v| v.pointer("/data/artistUnion"))
        .unwrap_or(&Value::Null);
    let artist = map_artist_panel(
        artist_union,
        if about_union.is_null() {
            None
        } else {
            Some(about_union)
        },
    );
    let mut concerts = map_concerts(artist_union);
    let mut merch = npv_artist
        .and_then(|v| v.pointer("/data/trackUnion"))
        .map_or_default(map_merch);
    let mut related_videos = npv_artist
        .and_then(|v| v.pointer("/data/trackUnion"))
        .map_or_default(map_related_videos);
    let mut credits = npv_artist.map_or_default(|v| credits_from_npv(v, track_uri));
    if let Some(supp) = supplemental {
        if let Some(track_union) = supp.pointer("/data/trackUnion") {
            if let Some(artists) = track_union
                .pointer("/artists/items")
                .and_then(Value::as_array)
            {
                for artist_item in artists {
                    concerts.extend(map_concerts(artist_item));
                }
            }
            let supp_merch = map_merch(track_union);
            if merch.is_empty() {
                merch = supp_merch;
            }
            let supp_videos = map_related_videos(track_union);
            if related_videos.is_empty() {
                related_videos = supp_videos;
            }
            let supp_credits = map_credits_trait(
                track_union.get("creditsTrait").unwrap_or(&Value::Null),
                track_uri,
            );
            if credits.contributors.is_empty() && !supp_credits.contributors.is_empty() {
                credits = supp_credits;
            }
        }
        if let Some(supp) = supplemental {
            concerts.extend(map_concerts(supp));
        }
    }
    if credits.contributors.is_empty() {
        if let Some(fallback) = credits_fallback {
            credits = fallback.clone();
        }
    }
    let canvas_url = npv_artist
        .and_then(canvas_url_from)
        .or_else(|| supplemental.and_then(canvas_url_from))
        .or_else(|| canvas.and_then(canvas_url_from));
    let preview_url = preview.and_then(preview_url_from);
    NpvPanel {
        artist,
        credits,
        canvas_url,
        preview_url,
        concerts,
        merch,
        related_videos,
    }
}

/// Map `trackPreview` response to the first preview URL.
#[must_use]
pub fn preview_url_from(value: &Value) -> Option<String> {
    value
        .pointer("/data/lookup")
        .and_then(Value::as_array)
        .and_then(|items| {
            items.iter().find_map(|item| {
                item.pointer("/data/previews/audioPreviewsV2/items")
                    .and_then(Value::as_array)
                    .and_then(|list| list.iter().find_map(|preview| text(preview, "url")))
            })
        })
}

// ---------------------------------------------------------------------------
// Radio / recommendations
// ---------------------------------------------------------------------------

/// Map `inspiredby-mix/seed_to_playlist` to the radio playlist URI.
#[must_use]
pub fn map_radio_seed(value: &Value) -> Option<String> {
    value
        .pointer("/mediaItems/0/uri")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Map `playlistextender/extendp` `recommendedTracks` to tracks.
#[must_use]
pub fn map_playlist_recommendations(value: &Value) -> Vec<Track> {
    let Some(items) = value.get("recommendedTracks").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = text(item, "id")?;
            let uri = text(item, "originalId")
                .filter(|u| u.starts_with("spotify:track:"))
                .unwrap_or_else(|| format!("spotify:track:{id}"));
            let artists = item
                .get("artists")
                .and_then(Value::as_array)
                .map_or_default(|list| {
                    list.iter()
                        .filter_map(|a| {
                            let id = text(a, "id")?;
                            Some(ArtistRef {
                                id: id.clone(),
                                uri: format!("spotify:artist:{id}"),
                                name: text(a, "name").unwrap_or_else(|| id.clone()),
                                avatar: None,
                            })
                        })
                        .collect()
                });
            let album_json = item.get("album").unwrap_or(&Value::Null);
            let album_id = text(album_json, "id").unwrap_or_default();
            let cover = text(album_json, "largeImageUrl")
                .or_else(|| text(album_json, "imageUrl"))
                .or_else(|| text(album_json, "smallImageUrl"))
                .unwrap_or_default();
            let album = TrackAlbum {
                id: album_id.clone(),
                uri: if album_id.is_empty() {
                    String::new()
                } else {
                    format!("spotify:album:{album_id}")
                },
                name: text(album_json, "name").unwrap_or_default(),
                cover: cover.clone(),
            };
            let duration_ms = item
                .get("duration")
                .or_else(|| item.get("durationMs"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            Some(Track {
                id,
                uri,
                name: text(item, "name").unwrap_or_default(),
                artists,
                album,
                cover,
                duration_ms,
                explicit: item
                    .get("explicit")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                is_local: false,
                is_playable: true,
                added_at: None,
                popularity: u64_at(item, "/popularity").and_then(|n| u32::try_from(n).ok()),
                is_liked: None,
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Friend activity
// ---------------------------------------------------------------------------

/// Map the listening-activity feed into friend rows. Track/user names are
/// filled by the backend from metadata/profile lookups when available.
#[must_use]
pub fn map_friend_feed(value: &Value) -> Vec<FriendActivity> {
    let Some(entities) = value.get("entities").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut latest: std::collections::HashMap<String, FriendActivity> =
        std::collections::HashMap::new();
    for entry in entities {
        let entity = entry
            .get("userEntity")
            .or_else(|| entry.get("followEntity"));
        let Some(entity) = entity else { continue };
        let Some(user_uri) = text(entity, "uri").filter(|u| u.starts_with("spotify:user:")) else {
            continue;
        };
        let Some(activity) = entity.get("activity") else {
            continue;
        };
        let Some(track_uri) =
            text(activity, "entityUri").filter(|u| u.starts_with("spotify:track:"))
        else {
            continue;
        };
        let timestamp_ms = parse_timestamp_ms(activity.get("timestamp")).unwrap_or(0);
        let context_uri = text(activity, "contextUri").map(|uri| {
            if let Some(id) =
                uri.strip_prefix("spotify:list:popular-release-segments-main-roles:artist_")
            {
                format!("spotify:artist:{id}")
            } else {
                uri
            }
        });
        let username = user_username(&user_uri);
        let row = FriendActivity {
            username: username.clone(),
            user_uri: user_uri.clone(),
            user_name: text(entity, "name")
                .or_else(|| text_at(entity, "/profile/name"))
                .unwrap_or_else(|| username.clone()),
            avatar: text(entity, "imageUrl").unwrap_or_else(|| {
                entity
                    .pointer("/image/sources")
                    .and_then(Value::as_array)
                    .map_or_default(|s| pick_source(s))
            }),
            track_uri,
            track_name: String::new(),
            artist_name: String::new(),
            artist_uri: None,
            cover: None,
            context_uri,
            context_name: None,
            is_playing: activity
                .get("isPlaying")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            timestamp_ms,
        };
        let replace = latest
            .get(&user_uri)
            .is_none_or(|known| known.timestamp_ms <= timestamp_ms);
        if replace {
            latest.insert(user_uri, row);
        }
    }
    let mut rows: Vec<FriendActivity> = latest.into_values().collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.timestamp_ms));
    rows
}

fn parse_timestamp_ms(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    if let Some(ms) = value.as_u64() {
        return Some(if ms < 10_000_000_000 { ms * 1000 } else { ms });
    }
    let raw = value.as_str()?;
    parse_rfc3339_ms(raw)
}

fn parse_rfc3339_ms(raw: &str) -> Option<u64> {
    // Parse `YYYY-MM-DDTHH:MM:SS[.fff][Z|+HH:MM]` without a date crate.
    if raw.len() < 19 {
        return None;
    }
    let year: i64 = raw.get(0..4)?.parse().ok()?;
    let month: i64 = raw.get(5..7)?.parse().ok()?;
    let day: i64 = raw.get(8..10)?.parse().ok()?;
    let hour: i64 = raw.get(11..13)?.parse().ok()?;
    let minute: i64 = raw.get(14..16)?.parse().ok()?;
    let second: i64 = raw.get(17..19)?.parse().ok()?;
    let days = days_from_civil(year, month, day);
    let mut secs = days * 86_400 + hour * 3600 + minute * 60 + second;
    let rest = raw.get(19..).unwrap_or("");
    if let Some(zone_idx) = rest.find(['+', '-']) {
        let zone = &rest[zone_idx..];
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let zh: i64 = zone.get(1..3)?.parse().ok()?;
        let zm: i64 = zone.get(4..6).unwrap_or("00").parse().ok()?;
        secs -= sign * (zh * 3600 + zm * 60);
    }
    u64::try_from(secs * 1000).ok()
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Map the older `presence-view/v1/buddylist` response.
#[must_use]
pub fn map_buddy_list(value: &Value) -> Vec<FriendActivity> {
    let Some(friends) = value.get("friends").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut rows: Vec<FriendActivity> = friends
        .iter()
        .filter_map(|friend| {
            let user = friend.get("user")?;
            let track = friend.get("track")?;
            let user_uri = text(user, "uri").filter(|u| u.starts_with("spotify:user:"))?;
            let username = user_username(&user_uri);
            let context = track.get("context");
            let artist = track.get("artist");
            Some(FriendActivity {
                username,
                user_uri: user_uri.clone(),
                user_name: text(user, "name").unwrap_or_else(|| "Spotify user".into()),
                avatar: text(user, "imageUrl").unwrap_or_default(),
                track_uri: text(track, "uri").unwrap_or_default(),
                track_name: text(track, "name").unwrap_or_default(),
                artist_name: artist.and_then(|a| text(a, "name")).unwrap_or_default(),
                artist_uri: artist.and_then(|a| text(a, "uri")),
                cover: text(track, "imageUrl"),
                context_uri: context.and_then(|c| text(c, "uri")),
                context_name: context.and_then(|c| text(c, "name")),
                is_playing: false,
                timestamp_ms: friend
                    .get("timestamp")
                    .and_then(Value::as_u64)
                    .map_or(0, |t| if t < 10_000_000_000 { t * 1000 } else { t }),
            })
        })
        .collect();
    rows.sort_by_key(|a| std::cmp::Reverse(a.timestamp_ms));
    rows
}

/// Map `hidden/state` response.
#[must_use]
pub fn map_friend_hidden_state(value: &Value) -> FriendHiddenState {
    let state = text(value, "state").unwrap_or_else(|| "UNKNOWN".into());
    let hidden = state.starts_with("HIDDEN");
    let can_hide = state == "VISIBLE_CAN_HIDE";
    let can_unhide = state == "HIDDEN_CAN_UNHIDE";
    FriendHiddenState {
        state,
        hidden,
        can_hide,
        can_unhide,
    }
}

// ---------------------------------------------------------------------------
// Account / Blend
// ---------------------------------------------------------------------------

/// Map `profileAttributes` and `accountAttributes` responses into `AccountInfo`.
/// Missing fields stay `None`; no value is invented.
#[must_use]
pub fn map_account_info(
    profile_attributes: Option<&Value>,
    account_attributes: Option<&Value>,
    public_profile: Option<&Value>,
) -> AccountInfo {
    let profile = profile_attributes
        .and_then(|v| v.pointer("/data/me/profile"))
        .unwrap_or(&Value::Null);
    let account = account_attributes
        .and_then(|v| v.pointer("/data/me/account"))
        .or_else(|| account_attributes.and_then(|v| v.pointer("/data/me/profile")))
        .unwrap_or(&Value::Null);
    let public = public_profile.unwrap_or(&Value::Null);
    let uri = text(profile, "uri").unwrap_or_default();
    let username = text(profile, "username")
        .or_else(|| text(profile, "id"))
        .unwrap_or_else(|| user_username(&uri));
    let id = text(profile, "id")
        .or_else(|| text(profile, "accountId"))
        .unwrap_or_else(|| username.clone());
    let name = text(profile, "name")
        .or_else(|| text_at(public, "/name"))
        .unwrap_or_else(|| username.clone());
    let avatar = profile
        .pointer("/avatar/sources")
        .and_then(Value::as_array)
        .map(|s| pick_source(s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| text(public, "image_url").unwrap_or_default());
    let product = text(account, "product")
        .or_else(|| text(profile, "product"))
        .or_else(|| text(account, "productType"));
    let plan_name = text(account, "planName")
        .or_else(|| text(account, "plan"))
        .or_else(|| text(account, "plan_name"))
        .or_else(|| {
            product
                .as_ref()
                .map(|p| match p.to_ascii_uppercase().as_str() {
                    "PREMIUM" => "Premium".into(),
                    "FREE" => "Free".into(),
                    other => other.to_string(),
                })
        });
    let plan_description = text(account, "planDescription")
        .or_else(|| text(account, "subDescription"))
        .or_else(|| text(account, "description"));
    let is_premium = account
        .get("isPremium")
        .or_else(|| account.get("premium"))
        .and_then(Value::as_bool)
        .or_else(|| product.as_ref().map(|p| !p.eq_ignore_ascii_case("FREE")));
    AccountInfo {
        id,
        uri: if uri.is_empty() {
            format!("spotify:user:{username}")
        } else {
            uri
        },
        username,
        name,
        avatar,
        followers: u64_at(public, "/followers_count")
            .or_else(|| u64_at(profile, "/followers_count")),
        following: u64_at(public, "/following_count")
            .or_else(|| u64_at(profile, "/following_count")),
        product,
        plan_name,
        plan_description,
        is_premium,
        country: text(account, "country"),
        email: text(account, "email").or_else(|| text(profile, "email")),
    }
}

/// Parse a Blend invitation URL, `/blend/.../<id>` path, or bare id.
pub fn parse_blend_invite_id(input: &str) -> crate::spotify::error::SpotifyResult<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(crate::spotify::error::SpotifyError::Parse(
            "Blend invitation is empty".into(),
        ));
    }
    let re = Regex::new(r"/blend/(?:taste-match|invitation)/([A-Za-z0-9]+)")
        .map_err(|e| crate::spotify::error::SpotifyError::Parse(e.to_string()))?;
    if let Some(cap) = re.captures(trimmed) {
        if let Some(id) = cap.get(1) {
            return Ok(id.as_str().to_string());
        }
    }
    let bare = Regex::new(r"^[A-Za-z0-9]{8,}$")
        .map_err(|e| crate::spotify::error::SpotifyError::Parse(e.to_string()))?;
    if bare.is_match(trimmed) {
        return Ok(trimmed.to_string());
    }
    Err(crate::spotify::error::SpotifyError::Parse(format!(
        "not a Blend invitation: {trimmed}"
    )))
}

fn blend_members(value: &Value) -> Vec<BlendMember> {
    value
        .get("members")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let username = text(item, "username")?;
                    Some(BlendMember {
                        name: text(item, "name").unwrap_or_else(|| username.clone()),
                        username,
                        avatar: text(item, "image_url"),
                    })
                })
                .collect()
        })
}

/// Map `blend-invitation/v1/generate` response.
#[must_use]
pub fn map_blend_create(value: &Value) -> Option<BlendInfo> {
    let invite_url = text(value, "invite")?;
    let invite_id = parse_blend_invite_id(&invite_url).ok();
    Some(BlendInfo {
        invite_url: Some(invite_url),
        invite_id,
        playlist_uri: None,
        title: None,
        subtitle: None,
        page_type: None,
        members: Vec::new(),
        joined: false,
    })
}

/// Map `blend-invitation/v3/view-invitation/{id}` response.
#[must_use]
pub fn map_blend_view(value: &Value) -> BlendInfo {
    let page_type = text(value, "page_type");
    let playlist_uri = text(value, "playlist_uri");
    let mut members = blend_members(value);
    if let Some(recipient) = value.get("recipient") {
        if let Some(username) = text(recipient, "username") {
            members.insert(
                0,
                BlendMember {
                    username,
                    name: text(recipient, "name").unwrap_or_default(),
                    avatar: text(recipient, "image_url"),
                },
            );
        }
    }
    BlendInfo {
        invite_url: text(value, "invitation_link"),
        invite_id: None,
        joined: page_type.as_deref() == Some("ALREADY_JOINED") || playlist_uri.is_some(),
        playlist_uri,
        title: text(value, "title"),
        subtitle: text(value, "subtitle"),
        page_type,
        members,
    }
}

/// Map `blend-invitation/v2/join/{id}` response.
#[must_use]
pub fn map_blend_join(value: &Value, invite: &str) -> BlendInfo {
    let playlist_uri = text(value, "playlist_uri");
    BlendInfo {
        invite_url: Some(invite.to_string()),
        invite_id: parse_blend_invite_id(invite).ok(),
        joined: playlist_uri.is_some(),
        playlist_uri,
        title: text(value, "title"),
        subtitle: text(value, "subtitle"),
        page_type: text(value, "page_type"),
        members: blend_members(value),
    }
}

// ---------------------------------------------------------------------------
// Autoplay protobuf helpers
// ---------------------------------------------------------------------------

fn push_varint(buf: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        buf.push((value as u8) | 0x80);
        value >>= 7;
    }
    buf.push(value as u8);
}

fn push_string_field(buf: &mut Vec<u8>, field: u8, value: &str) {
    buf.push(field << 3 | 2);
    push_varint(buf, value.len() as u64);
    buf.extend_from_slice(value.as_bytes());
}

/// Encode `AutoplayContextRequest`: `context_uri = 1`, repeated `recent_track_uri = 2`.
#[must_use]
pub fn encode_autoplay_request(context_uri: &str, recent_track_uris: &[String]) -> Vec<u8> {
    let mut body = Vec::new();
    push_string_field(&mut body, 1, context_uri);
    for uri in recent_track_uris {
        push_string_field(&mut body, 2, uri);
    }
    body
}

fn read_varint(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        result |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(result);
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
}

fn collect_uris_from_proto(bytes: &[u8], depth: usize, out: &mut Vec<String>) {
    if depth > 8 {
        return;
    }
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(key) = read_varint(bytes, &mut pos) else {
            return;
        };
        let field = key >> 3;
        let wire = key & 0x7;
        match wire {
            0 => {
                if read_varint(bytes, &mut pos).is_none() {
                    return;
                }
            }
            1 => {
                if pos + 8 > bytes.len() {
                    return;
                }
                pos += 8;
            }
            2 => {
                let Some(len) = read_varint(bytes, &mut pos) else {
                    return;
                };
                let Ok(len) = usize::try_from(len) else {
                    return;
                };
                if pos + len > bytes.len() {
                    return;
                }
                let slice = &bytes[pos..pos + len];
                pos += len;
                if field == 0 {
                    continue;
                }
                if let Ok(text) = std::str::from_utf8(slice) {
                    let trimmed = text.trim_matches('\0');
                    if trimmed.starts_with("spotify:track:")
                        && !trimmed.contains(char::is_whitespace)
                    {
                        if !out.iter().any(|u| u == trimmed) {
                            out.push(trimmed.to_string());
                        }
                        continue;
                    }
                }
                collect_uris_from_proto(slice, depth + 1, out);
            }
            5 => {
                if pos + 4 > bytes.len() {
                    return;
                }
                pos += 4;
            }
            _ => return,
        }
    }
}

/// Extract every `spotify:track:` URI from an autoplay protobuf response,
/// independent of the exact nested schema variant.
#[must_use]
pub fn extract_track_uris_from_proto(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    collect_uris_from_proto(bytes, 0, &mut out);
    out
}

/// Convert a list of track URIs into Web API track lookups (ids only).
#[must_use]
pub fn track_ids_from_uris(uris: &[String]) -> Vec<String> {
    uris.iter()
        .filter_map(|uri| uri.strip_prefix("spotify:track:").map(str::to_string))
        .collect()
}

/// Build the `searchDesktop` variables object.
#[must_use]
pub fn search_desktop_variables(search_term: &str, offset: u32, limit: u32) -> Value {
    json!({
        "searchTerm": search_term,
        "offset": offset,
        "limit": limit.clamp(1, 50),
        "numberOfTopResults": 5,
        "includeAudiobooks": true,
        "includeArtistHasConcertsField": false,
        "includePreReleases": true,
        "includeAlbumPreReleases": false,
        "includeAuthors": false,
        "includeEpisodeContentRatingsV2": true,
        "isPrefix": null,
        "sectionFilters": ["GENERIC"]
    })
}

// ---------------------------------------------------------------------------
// Internal-first core read mappers (home, playlist/track details, library)
// ---------------------------------------------------------------------------

fn candidate_array<'a>(value: &'a Value, pointers: &[&str]) -> Vec<&'a Value> {
    for pointer in pointers {
        if let Some(items) = value.pointer(pointer).and_then(Value::as_array) {
            return items.iter().collect();
        }
    }
    if let Some(items) = value.as_array() {
        return items.iter().collect();
    }
    Vec::new()
}

fn unwrap_item_data(item: &Value) -> &Value {
    let node = item
        .get("itemV2")
        .or_else(|| item.get("item"))
        .or_else(|| item.get("track"))
        .unwrap_or(item);
    node.get("data").unwrap_or(node)
}

fn search_item_from_card(card: &BrowseCard) -> SearchItem {
    if let Some(playlist) = &card.playlist {
        return crate::spotify::api::search_playlist_item(playlist);
    }
    if let Some(album) = &card.album {
        return crate::spotify::api::search_album_item(album);
    }
    if let Some(artist) = &card.artist {
        return crate::spotify::api::search_artist_item(artist);
    }
    if let Some(track) = &card.track {
        return crate::spotify::api::search_track_item(track);
    }
    SearchItem {
        id: card.id.clone(),
        uri: card.uri.clone(),
        kind: card.kind.clone(),
        title: card.title.clone(),
        subtitle: card.subtitle.clone(),
        cover: card.cover.clone(),
        round: card.round,
        duration_ms: None,
        explicit: None,
        meta: None,
        track: None,
    }
}

/// Map the internal `home` persisted query to `HomeData`.
#[must_use]
pub fn map_home(value: &Value) -> HomeData {
    let root = value.pointer("/data/home").unwrap_or(&Value::Null);
    let sections = candidate_array(
        root,
        &[
            "/sectionContainer/sections/items",
            "/sections/items",
            "/body/sections/items",
            "/sections",
        ],
    );
    let mut shelves = Vec::new();
    let mut mixes: Vec<Playlist> = Vec::new();
    for (index, raw) in sections.iter().enumerate() {
        let raw = raw
            .get("data")
            .filter(|_| raw.get("title").is_none())
            .unwrap_or(raw);
        let title = section_title(raw);
        let items = {
            let direct = candidate_array(
                raw,
                &[
                    "/items",
                    "/sectionItems/items",
                    "/sectionItems",
                    "/content/items",
                ],
            );
            if direct.is_empty() {
                candidate_array(raw, &["/sections/items"])
            } else {
                direct
            }
        };
        let mut mapped = Vec::new();
        for item in items {
            if let Some(card) = card_from_item(item) {
                if let Some(playlist) = card.playlist.clone() {
                    if mixes.len() < 3 && !mixes.iter().any(|p| p.uri == playlist.uri) {
                        mixes.push(playlist);
                    }
                }
                mapped.push(search_item_from_card(&card));
            } else {
                let data = unwrap_item_data(item);
                let uri = text(data, "uri").unwrap_or_default();
                if uri.starts_with("spotify:track:") && text(data, "name").is_some() {
                    mapped.push(crate::spotify::api::search_track_item(
                        &track_from_internal(data),
                    ));
                }
            }
        }
        if !mapped.is_empty() {
            shelves.push(Shelf {
                id: format!("home-section-{index}"),
                title,
                items: mapped,
            });
        }
    }
    HomeData {
        mixes,
        shelves,
        source_choices: crate::spotify::lyrics::providers(),
        blend_title: None,
        blend_subtitle: None,
        hint_seen: None,
    }
}

/// Map `fetchPlaylist` (internal playlist details) to `PlaylistDetails`.
#[must_use]
pub fn map_playlist_details(
    value: &Value,
    playlist_id: &str,
    me_id: &str,
) -> Option<PlaylistDetails> {
    let root = value
        .pointer("/data/playlistV2")
        .or_else(|| value.pointer("/data/playlist"))
        .or_else(|| value.pointer("/playlistV2"))
        .unwrap_or(&Value::Null);
    if root.is_null() {
        return None;
    }
    let uri = text(root, "uri")
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| format!("spotify:playlist:{playlist_id}"));
    let mut playlist = playlist_from_browse(root, Some(&uri))?;
    playlist.uri.clone_from(&uri);
    playlist.id = uri
        .split(":playlist:")
        .nth(1)
        .map_or_else(|| playlist_id.to_string(), str::to_string);
    let owner_id = playlist.owner.id.clone();
    let me_tail = user_username(me_id);
    playlist.is_owned = !me_tail.is_empty() && (owner_id == me_tail || owner_id == me_id);
    playlist.is_public = text_at(root, "/attributes/public")
        .or_else(|| text_at(root, "/public"))
        .and_then(|v| v.parse::<bool>().ok())
        .or_else(|| root.pointer("/attributes/public").and_then(Value::as_bool));
    let items = candidate_array(
        root,
        &[
            "/content/items",
            "/tracks/items",
            "/items",
            "/content/items/items",
        ],
    );
    let track_list: Vec<Track> = items
        .into_iter()
        .filter_map(|item| {
            let data = unwrap_item_data(item);
            if text(data, "__typename").as_deref() == Some("NotFound") {
                return None;
            }
            if let Some(track) = data.get("track") {
                let inner = track.get("data").unwrap_or(track);
                let mapped = track_from_internal(inner);
                return (!mapped.uri.is_empty()).then_some(mapped);
            }
            let uri = text(data, "uri").unwrap_or_default();
            if uri.starts_with("spotify:track:") {
                let mapped = track_from_internal(data);
                return (!mapped.uri.is_empty()).then_some(mapped);
            }
            None
        })
        .collect();
    if playlist.track_count == 0 {
        playlist.track_count = u32::try_from(track_list.len()).unwrap_or(u32::MAX);
    }
    let duration: u64 = track_list.iter().map(|t| t.duration_ms).sum();
    if duration > 0 {
        playlist.duration_ms = Some(duration);
    }
    Some(PlaylistDetails {
        playlist,
        track_list,
        editable: true,
    })
}

/// Map the internal `getTrack` persisted query to one `Track`.
#[must_use]
pub fn map_track_details(value: &Value) -> Option<Track> {
    let root = value
        .pointer("/data/trackUnion")
        .or_else(|| value.pointer("/data/track"))
        .or_else(|| value.pointer("/trackUnion"))?;
    if root.is_null() {
        return None;
    }
    if text(root, "__typename").as_deref() == Some("NotFound") {
        return None;
    }
    let track = track_from_internal(root);
    (!track.uri.is_empty()).then_some(track)
}

fn map_generic_track(data: &Value) -> Option<Track> {
    let uri =
        text(data, "uri").or_else(|| text(data, "id").map(|id| format!("spotify:track:{id}")))?;
    if !uri.starts_with("spotify:track:") {
        return None;
    }
    let mut track = track_from_internal(data);
    if track.name.is_empty() {
        track.name = text(data, "name").unwrap_or_default();
    }
    if track.artists.is_empty() {
        if let Some(items) = data.get("artists").and_then(Value::as_array) {
            track.artists = items
                .iter()
                .filter_map(|artist| {
                    let node = artist.get("data").unwrap_or(artist);
                    let uri = text(node, "uri")
                        .or_else(|| text(node, "id").map(|id| format!("spotify:artist:{id}")))?;
                    let id = text(node, "id").unwrap_or_else(|| uri_tail(&uri).to_string());
                    Some(ArtistRef {
                        id,
                        uri,
                        name: text_at(node, "/profile/name")
                            .or_else(|| text(node, "name"))
                            .unwrap_or_default(),
                        avatar: None,
                    })
                })
                .collect();
        }
    }
    if track.duration_ms == 0 {
        track.duration_ms = u64_at(data, "/durationMs")
            .or_else(|| u64_at(data, "/duration_ms"))
            .or_else(|| u64_at(data, "/duration/totalMilliseconds"))
            .unwrap_or(0);
    }
    if track.album.uri.is_empty() {
        if let Some(album) = data.get("album").or_else(|| data.get("albumOfTrack")) {
            let album = album.get("data").unwrap_or(album);
            let album_uri = text(album, "uri")
                .or_else(|| text(album, "id").map(|id| format!("spotify:album:{id}")))
                .unwrap_or_default();
            track.album = TrackAlbum {
                id: text(album, "id").unwrap_or_else(|| uri_tail(&album_uri).to_string()),
                uri: album_uri,
                name: text(album, "name").unwrap_or_default(),
                cover: album
                    .pointer("/images/items/0/sources")
                    .or_else(|| album.pointer("/images/0"))
                    .map(|v| {
                        v.as_array()
                            .map_or_else(String::new, |sources| pick_source(sources))
                    })
                    .or_else(|| text(album, "/images/0/url"))
                    .or_else(|| {
                        album
                            .pointer("/coverArt/sources")
                            .and_then(Value::as_array)
                            .map(|s| pick_source(s))
                    })
                    .unwrap_or_default(),
            };
            if track.cover.is_empty() {
                track.cover = track.album.cover.clone();
            }
        }
    }
    Some(track)
}

/// Map an internal collection tracks response to tracks.
#[must_use]
pub fn map_collection_tracks(value: &Value) -> Vec<Track> {
    let items = candidate_array(
        value,
        &[
            "/data/me/library/tracks/items",
            "/items",
            "/tracks/items",
            "/data/items",
            "/collection/items",
            "/data/collection/items",
        ],
    );
    items
        .into_iter()
        .filter_map(|item| {
            let data = unwrap_item_data(item);
            if data.is_null() {
                return None;
            }
            map_generic_track(data)
        })
        .collect()
}

/// Map one `libraryV3` response into album entries.
#[must_use]
pub fn map_library_v3_albums(value: &Value) -> Vec<Album> {
    let Some(items) = value
        .pointer("/data/me/libraryV3/items")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|entry| {
            let wrapper = entry.get("item").unwrap_or(entry);
            let typename = text(wrapper, "__typename").unwrap_or_default();
            let data = wrapper.get("data").unwrap_or(wrapper);
            let outer_uri = text(wrapper, "_uri")
                .or_else(|| text(entry, "_uri"))
                .unwrap_or_default();
            if typename == "AlbumResponseWrapper" || outer_uri.starts_with("spotify:album:") {
                let mut data = data.clone();
                if text(&data, "uri").is_none() && !outer_uri.is_empty() {
                    data["uri"] = Value::String(outer_uri);
                }
                return album_from_browse(&data);
            }
            None
        })
        .collect()
}

/// Map one `libraryV3` response into followed artist entries.
#[must_use]
pub fn map_library_v3_artists(value: &Value) -> Vec<Artist> {
    let Some(items) = value
        .pointer("/data/me/libraryV3/items")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|entry| {
            let wrapper = entry.get("item").unwrap_or(entry);
            let typename = text(wrapper, "__typename").unwrap_or_default();
            let data = wrapper.get("data").unwrap_or(wrapper);
            let outer_uri = text(wrapper, "_uri")
                .or_else(|| text(entry, "_uri"))
                .unwrap_or_default();
            if typename == "ArtistResponseWrapper" || outer_uri.starts_with("spotify:artist:") {
                let mut data = data.clone();
                if text(&data, "uri").is_none() && !outer_uri.is_empty() {
                    data["uri"] = Value::String(outer_uri);
                }
                let artist = artist_from_value(&data);
                return (!artist.uri.is_empty() || !artist.id.is_empty()).then_some(artist);
            }
            None
        })
        .collect()
}

/// Map one `libraryV3` response into saved show entries.
#[must_use]
pub fn map_library_v3_shows(value: &Value) -> Vec<Show> {
    let Some(items) = value
        .pointer("/data/me/libraryV3/items")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|entry| {
            let wrapper = entry.get("item").unwrap_or(entry);
            let typename = text(wrapper, "__typename").unwrap_or_default();
            let data = wrapper.get("data").unwrap_or(wrapper);
            let outer_uri = text(wrapper, "_uri")
                .or_else(|| text(entry, "_uri"))
                .unwrap_or_default();
            if matches!(
                typename.as_str(),
                "PodcastResponseWrapper" | "PodcastOrAudiobookResponseWrapper"
            ) || outer_uri.starts_with("spotify:show:")
            {
                let mut data = data.clone();
                if text(&data, "uri").is_none() && !outer_uri.is_empty() {
                    data["uri"] = Value::String(outer_uri);
                }
                return show_from_union(&data);
            }
            None
        })
        .collect()
}

/// Map one `libraryV3` response into saved audiobook entries.
#[must_use]
pub fn map_library_v3_audiobooks(value: &Value) -> Vec<Audiobook> {
    let Some(items) = value
        .pointer("/data/me/libraryV3/items")
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|entry| {
            let wrapper = entry.get("item").unwrap_or(entry);
            let typename = text(wrapper, "__typename").unwrap_or_default();
            let data = wrapper.get("data").unwrap_or(wrapper);
            let outer_uri = text(wrapper, "_uri")
                .or_else(|| text(entry, "_uri"))
                .unwrap_or_default();
            if matches!(
                typename.as_str(),
                "AudiobookResponseWrapper" | "PodcastOrAudiobookResponseWrapper"
            ) || outer_uri.starts_with("spotify:audiobook:")
            {
                let mut data = data.clone();
                if text(&data, "uri").is_none() && !outer_uri.is_empty() {
                    data["uri"] = Value::String(outer_uri);
                }
                return audiobook_from_union(&data);
            }
            None
        })
        .collect()
}

/// Map an internal rootlist response to playlists.
#[must_use]
pub fn map_rootlist_playlists(value: &Value, me_id: &str) -> Vec<Playlist> {
    let items = candidate_array(
        value,
        &[
            "/playlists/items",
            "/playlists",
            "/items",
            "/rootlist/items",
            "/uri/items",
            "/data/playlists",
        ],
    );
    let me = user_username(me_id);
    items
        .into_iter()
        .filter_map(|item| {
            if let Some(uri) = item.as_str() {
                if !uri.starts_with("spotify:playlist:") {
                    return None;
                }
                let id = uri_tail(uri).to_string();
                return Some(Playlist {
                    id,
                    uri: uri.to_string(),
                    name: "Playlist".into(),
                    description: None,
                    owner: UserRef {
                        id: me.clone(),
                        uri: format!("spotify:user:{me}"),
                        name: me.clone(),
                        avatar: String::new(),
                    },
                    cover: String::new(),
                    track_count: 0,
                    duration_ms: None,
                    is_owned: true,
                    is_public: None,
                    is_external: None,
                    is_liked: None,
                    is_local_files: None,
                });
            }
            let node = item.get("playlist").unwrap_or(item);
            let data = node.get("data").unwrap_or(node);
            let mut playlist = playlist_from_browse(data, text(data, "uri").as_deref())?;
            if !playlist.uri.starts_with("spotify:playlist:") {
                return None;
            }
            playlist.is_owned = !me.is_empty() && playlist.owner.id == me;
            Some(playlist)
        })
        .collect()
}

/// Map an internal collection albums response to albums.
#[must_use]
pub fn map_collection_albums(value: &Value) -> Vec<Album> {
    let items = candidate_array(
        value,
        &[
            "/items",
            "/albums/items",
            "/data/items",
            "/data/albums/items",
        ],
    );
    items
        .into_iter()
        .filter_map(|item| {
            let data = unwrap_item_data(item);
            let node = data.get("album").unwrap_or(data);
            album_from_browse(node)
        })
        .collect()
}

/// Map an internal collection artists response to artists.
#[must_use]
pub fn map_collection_artists(value: &Value) -> Vec<Artist> {
    let items = candidate_array(
        value,
        &[
            "/items",
            "/artists/items",
            "/data/items",
            "/data/artists/items",
        ],
    );
    items
        .into_iter()
        .filter_map(|item| {
            let data = unwrap_item_data(item);
            let uri = text(data, "uri").unwrap_or_default();
            if !uri.starts_with("spotify:artist:") {
                return None;
            }
            Some(artist_from_value(data))
        })
        .collect()
}

/// Find an entity object with a URI prefix inside wrappers such as `data`,
/// `track`, `itemV2`, or `itemV3`.
fn find_entity<'a>(value: &'a Value, uri_prefix: &str, depth: usize) -> Option<&'a Value> {
    if depth > 5 || value.is_null() {
        return None;
    }
    if let Some(uri) = text(value, "uri") {
        if uri.starts_with(uri_prefix) {
            return Some(value);
        }
    }
    for key in [
        "data", "track", "itemV2", "itemV3", "item", "content", "__entity",
    ] {
        if let Some(inner) = value.get(key) {
            if let Some(found) = find_entity(inner, uri_prefix, depth + 1) {
                return Some(found);
            }
        }
    }
    None
}

fn entity_items<'a>(root: &'a Value, pointers: &[&str]) -> Vec<&'a Value> {
    let mut out = Vec::new();
    for pointer in pointers {
        if let Some(items) = root.pointer(pointer).and_then(Value::as_array) {
            out.extend(items.iter());
        }
    }
    out
}

fn uri_id(uri: &str) -> String {
    uri.rsplit(':').next().unwrap_or(uri).to_string()
}

fn first_image_from_paths(value: &Value, paths: &[&str]) -> String {
    for path in paths {
        if let Some(node) = value.pointer(path) {
            if let Some(sources) = node.as_array() {
                let picked = pick_source(sources);
                if !picked.is_empty() {
                    return picked;
                }
            } else {
                let picked = image_url_from_object(node);
                if !picked.is_empty() {
                    return picked;
                }
            }
        }
    }
    String::new()
}

fn show_from_union(data: &Value) -> Option<Show> {
    if text(data, "__typename").as_deref() == Some("NotFound") {
        return None;
    }
    let uri = text(data, "uri")?;
    if !uri.starts_with("spotify:show:") {
        return None;
    }
    let id = text(data, "id").unwrap_or_else(|| uri_id(&uri));
    let name = text(data, "name").unwrap_or_else(|| "Show".into());
    let cover = first_image_from_paths(
        data,
        &[
            "/coverArt/sources",
            "/images/items/0/sources",
            "/images/0/sources",
            "/images/0/url",
        ],
    );
    let publisher = text_at(data, "/publisher/name")
        .or_else(|| text(data, "publisher"))
        .unwrap_or_default();
    let description = text(data, "description")
        .or_else(|| text(data, "htmlDescription"))
        .or_else(|| text_at(data, "/htmlDescription/description"));
    let labels = data
        .pointer("/contentRatingV2/labels")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let explicit = labels.iter().any(|v| {
        v.as_str()
            .is_some_and(|l| l.eq_ignore_ascii_case("EXPLICIT"))
    }) || text_at(data, "/contentRating/label")
        .is_some_and(|l| l.eq_ignore_ascii_case("EXPLICIT"));
    let total_episodes = u32_at(data, "/episodesV2/totalCount")
        .or_else(|| u32_at(data, "/episodes/totalCount"))
        .unwrap_or(0);
    let languages = data
        .get("language")
        .and_then(|l| text(l, "code").or_else(|| l.as_str().map(str::to_string)))
        .into_iter()
        .collect();
    Some(Show {
        id,
        uri,
        name,
        publisher,
        cover,
        description,
        explicit,
        total_episodes,
        languages,
        is_saved: data.get("saved").and_then(Value::as_bool),
    })
}

fn episode_from_union(data: &Value) -> Option<Episode> {
    if text(data, "__typename").as_deref() == Some("NotFound") {
        return None;
    }
    let uri = text(data, "uri")?;
    if !uri.starts_with("spotify:episode:") {
        return None;
    }
    let id = text(data, "id").unwrap_or_else(|| uri_id(&uri));
    let parent = data
        .pointer("/podcastV2/data")
        .or_else(|| data.get("podcast"))
        .filter(|v| !v.is_null());
    let show_uri = parent.and_then(|p| text(p, "uri")).unwrap_or_default();
    let show_id = uri_id(&show_uri);
    let show_name = parent.and_then(|p| text(p, "name")).unwrap_or_default();
    let publisher = parent
        .and_then(|p| text_at(p, "/publisher/name").or_else(|| text(p, "publisher")))
        .unwrap_or_default();
    let cover = first_image_from_paths(
        data,
        &[
            "/coverArt/sources",
            "/coverArt/items/0/sources",
            "/visualIdentity/squareCoverImage/image/data/sources",
        ],
    );
    let show_cover = parent
        .map(|p| {
            first_image_from_paths(
                p,
                &[
                    "/coverArt/sources",
                    "/images/items/0/sources",
                    "/images/0/url",
                ],
            )
        })
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| cover.clone());
    let duration_ms = u64_at(data, "/duration/totalMilliseconds")
        .or_else(|| u64_at(data, "/durationMs"))
        .unwrap_or(0);
    let release_date =
        text_at(data, "/releaseDate/isoString").or_else(|| text(data, "release_date"));
    let explicit = text_at(data, "/contentRating/label")
        .is_some_and(|l| l.eq_ignore_ascii_case("EXPLICIT"))
        || data
            .pointer("/contentRatingV2/labels")
            .and_then(Value::as_array)
            .is_some_and(|labels| {
                labels.iter().any(|v| {
                    v.as_str()
                        .is_some_and(|l| l.eq_ignore_ascii_case("EXPLICIT"))
                })
            });
    let is_playable = data
        .pointer("/playability/playable")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Some(Episode {
        id,
        uri,
        name: text(data, "name").unwrap_or_default(),
        description: text(data, "description")
            .or_else(|| text(data, "htmlDescription"))
            .unwrap_or_default(),
        show_id,
        show_name,
        publisher,
        cover,
        duration_ms,
        release_date,
        release_date_ms: None,
        explicit,
        is_playable,
        is_externally_hosted: false,
        is_played: data
            .pointer("/playedState/playPositionMilliseconds")
            .and_then(Value::as_u64)
            .map(|_| true),
        resume_position_ms: data
            .pointer("/playedState/playPositionMilliseconds")
            .and_then(Value::as_u64),
        is_saved: data.get("saved").and_then(Value::as_bool),
    })
    .inspect(|_episode| {
        // Ensure parent metadata is available on the show reference in details.
        let _ = show_cover;
    })
}

fn chapter_from_union(data: &Value) -> Option<Chapter> {
    if text(data, "__typename").as_deref() == Some("NotFound") {
        return None;
    }
    let uri = text(data, "uri")?;
    if !uri.starts_with("spotify:chapter:") {
        return None;
    }
    let id = text(data, "id").unwrap_or_else(|| uri_id(&uri));
    let parent = data
        .pointer("/audiobookV2/data")
        .or_else(|| data.get("audiobook"))
        .filter(|v| !v.is_null());
    let audiobook_uri = parent.and_then(|p| text(p, "uri")).unwrap_or_default();
    let cover = first_image_from_paths(
        data,
        &[
            "/coverArt/sources",
            "/coverArt/items/0/sources",
            "/visualIdentity/squareCoverImage/image/data/sources",
        ],
    );
    let duration_ms = u64_at(data, "/duration/totalMilliseconds")
        .or_else(|| u64_at(data, "/durationMs"))
        .unwrap_or(0);
    Some(Chapter {
        id,
        uri,
        name: text(data, "name").unwrap_or_default(),
        audiobook_id: uri_id(&audiobook_uri),
        audiobook_name: parent.and_then(|p| text(p, "name")).unwrap_or_default(),
        publisher: parent
            .and_then(|p| text_at(p, "/publisher/name").or_else(|| text(p, "publisher")))
            .unwrap_or_default(),
        cover,
        duration_ms,
        release_date: text_at(data, "/releaseDate/isoString"),
        chapter_number: u32_at(data, "/chapterNumber").or_else(|| u32_at(data, "/number")),
        is_playable: data
            .pointer("/playability/playable")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        is_played: None,
        resume_position_ms: data
            .pointer("/playedState/playPositionMilliseconds")
            .and_then(Value::as_u64),
    })
}

fn audiobook_from_union(data: &Value) -> Option<Audiobook> {
    if text(data, "__typename").as_deref() == Some("NotFound") {
        return None;
    }
    let uri = text(data, "uri")?;
    if !uri.starts_with("spotify:audiobook:") {
        return None;
    }
    let id = text(data, "id").unwrap_or_else(|| uri_id(&uri));
    let mut authors: Vec<String> = data
        .get("authorsV2")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| text(item, "name").or_else(|| item.as_str().map(str::to_string)))
                .collect()
        });
    if authors.is_empty() {
        authors = data
            .get("authors")
            .and_then(Value::as_array)
            .map_or_default(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        text(item, "name").or_else(|| item.as_str().map(str::to_string))
                    })
                    .collect()
            });
    }
    let narrators = data
        .get("narrators")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| text(item, "name").or_else(|| item.as_str().map(str::to_string)))
                .collect()
        });
    let cover = first_image_from_paths(
        data,
        &[
            "/coverArt/sources",
            "/images/items/0/sources",
            "/images/0/url",
            "/visualIdentity/squareCoverImage/image/data/sources",
        ],
    );
    let labels = data
        .pointer("/contentRatingV2/labels")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let explicit = labels.iter().any(|v| {
        v.as_str()
            .is_some_and(|l| l.eq_ignore_ascii_case("EXPLICIT"))
    });
    let total_chapters = u32_at(data, "/chaptersV2/totalCount")
        .or_else(|| u32_at(data, "/chapters/totalCount"))
        .unwrap_or(0);
    Some(Audiobook {
        id,
        uri,
        name: text(data, "name").unwrap_or_default(),
        authors,
        narrators,
        publisher: text_at(data, "/publisher/name")
            .or_else(|| text(data, "publisher"))
            .unwrap_or_default(),
        cover,
        description: text(data, "description")
            .or_else(|| text(data, "htmlDescriptionPlain"))
            .or_else(|| text(data, "htmlDescription")),
        explicit,
        total_chapters,
        edition: text(data, "edition"),
        languages: data
            .get("language")
            .and_then(|l| text(l, "code"))
            .into_iter()
            .collect(),
        is_saved: data.get("saved").and_then(Value::as_bool),
    })
}

/// Map a `getAlbum` / `queryAlbumTracks` persisted-query response.
#[must_use]
pub fn map_album_details(value: &Value) -> Option<AlbumDetails> {
    let root = value
        .pointer("/data/albumUnion")
        .or_else(|| value.pointer("/data/album"))
        .or_else(|| value.pointer("/albumUnion"))?;
    if root.is_null() || text(root, "__typename").as_deref() == Some("NotFound") {
        return None;
    }
    let mut album = album_from_browse(root)?;
    if let Some(kind) = text(root, "type") {
        album.album_type = kind.to_ascii_lowercase();
    }
    if album.artists.is_empty() {
        album.artists = artists_from_items(root.get("artists"));
    }
    let raw_items = entity_items(
        root,
        &[
            "/tracksV2/items",
            "/tracks/items",
            "/items",
            "/content/items",
        ],
    );
    let mut track_list = Vec::new();
    let mut disc_numbers = Vec::new();
    for item in raw_items {
        let Some(track_node) = find_entity(item, "spotify:track:", 0) else {
            continue;
        };
        let mut track = track_from_internal(track_node);
        if track.uri.is_empty() {
            continue;
        }
        if track.album.uri.is_empty() {
            track.album = TrackAlbum {
                id: album.id.clone(),
                uri: album.uri.clone(),
                name: album.name.clone(),
                cover: album.cover.clone(),
            };
            if track.cover.is_empty() {
                track.cover = album.cover.clone();
            }
        }
        let disc = u32_at(item, "/discNumber")
            .or_else(|| u32_at(track_node, "/discNumber"))
            .unwrap_or(1);
        disc_numbers.push(disc);
        track_list.push(track);
    }
    let total_duration: u64 = track_list.iter().map(|t| t.duration_ms).sum();
    if album.duration_ms.is_none() {
        album.duration_ms = Some(total_duration);
    }
    if album.track_count == 0 {
        album.track_count = u32::try_from(track_list.len()).unwrap_or(u32::MAX);
    }
    let mut unique_discs = disc_numbers.clone();
    unique_discs.sort_unstable();
    unique_discs.dedup();
    let discs = if unique_discs.len() > 1 {
        Some(
            unique_discs
                .iter()
                .map(|disc| TrackDisc {
                    title: format!("Disc {disc}"),
                    tracks: track_list
                        .iter()
                        .zip(disc_numbers.iter())
                        .filter(|(_, n)| *n == disc)
                        .map(|(track, _)| track.clone())
                        .collect(),
                })
                .collect(),
        )
    } else {
        None
    };
    Some(AlbumDetails {
        album,
        track_list,
        discs,
    })
}

/// Map a `queryArtistOverview` persisted-query response.
#[must_use]
pub fn map_artist_details(value: &Value) -> Option<ArtistDetails> {
    let root = value
        .pointer("/data/artistUnion")
        .or_else(|| value.pointer("/data/artist"))
        .or_else(|| value.pointer("/artistUnion"))?;
    if root.is_null() || text(root, "__typename").as_deref() == Some("NotFound") {
        return None;
    }
    let mut artist = artist_from_value(root);
    artist.followers = u64_at(root, "/stats/followers").or_else(|| u64_at(root, "/followers"));
    artist.monthly_listeners =
        u64_at(root, "/stats/monthlyListeners").or_else(|| u64_at(root, "/monthlyListeners"));
    artist.bio = text_at(root, "/profile/biography/text");
    if artist.avatar.is_empty() {
        artist.avatar = first_image_from_paths(
            root,
            &[
                "/visuals/avatarImage/sources",
                "/visuals/avatarImage/data/sources",
                "/headerImage/data/sources",
            ],
        );
        artist.cover.clone_from(&artist.avatar);
    }
    let popular_tracks: Vec<Track> = root
        .pointer("/discography/topTracks/items")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| find_entity(item, "spotify:track:", 0))
                .map(track_from_internal)
                .filter(|t| !t.uri.is_empty())
                .collect()
        });
    let artist_ref = ArtistRef {
        id: artist.id.clone(),
        uri: artist.uri.clone(),
        name: artist.name.clone(),
        avatar: (!artist.avatar.is_empty()).then(|| artist.avatar.clone()),
    };
    let fill_artist = |mut album: Album| {
        if album.artists.is_empty() {
            album.artists = vec![artist_ref.clone()];
        }
        if album.cover.is_empty() {
            album.cover = artist.avatar.clone();
        }
        album
    };
    let collect_group = |name: &str| -> Vec<Album> {
        let pointer = format!("/discography/{name}/items");
        let mut out = Vec::new();
        if let Some(items) = root.pointer(&pointer).and_then(Value::as_array) {
            for item in items {
                if let Some(releases) = item.pointer("/releases/items").and_then(Value::as_array) {
                    for release in releases {
                        if let Some(album) = album_from_browse(release) {
                            out.push(fill_artist(album));
                        }
                    }
                } else if let Some(album) = album_from_browse(item) {
                    out.push(fill_artist(album));
                }
            }
        }
        out
    };
    let mut albums = collect_group("albums");
    let mut singles = collect_group("singles");
    albums.sort_by(|a, b| b.release_date.cmp(&a.release_date));
    singles.sort_by(|a, b| b.release_date.cmp(&a.release_date));
    let mut all: Vec<Album> = albums.iter().chain(singles.iter()).cloned().collect();
    all.sort_by(|a, b| b.release_date.cmp(&a.release_date));
    let latest_release = all.first().cloned();
    Some(ArtistDetails {
        artist,
        popular_tracks,
        albums,
        singles,
        latest_release,
    })
}

/// Map `queryShowMetadataV2` into show details with no episode page yet.
#[must_use]
pub fn map_show_metadata(value: &Value) -> Option<Show> {
    let root = value
        .pointer("/data/podcastUnionV2")
        .or_else(|| value.pointer("/podcastUnionV2"))?;
    show_from_union(root)
}

/// Map one page of `queryPodcastEpisodes`.
#[must_use]
pub fn map_show_episodes_page(
    value: &Value,
    show_id: &str,
    page_offset: u32,
    page_limit: u32,
) -> Option<ShowEpisodes> {
    let root = value.pointer("/data/podcastUnionV2")?;
    let page = root.pointer("/episodesV2").unwrap_or(root);
    let items: Vec<Episode> = page
        .get("items")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| find_entity(item, "spotify:episode:", 0))
                .filter_map(episode_from_union)
                .collect()
        });
    let offset = u32_at(page, "/offset").unwrap_or(page_offset);
    let limit = u32_at(page, "/limit").unwrap_or(page_limit.max(1));
    let total = u32_at(page, "/totalCount")
        .unwrap_or_else(|| u32::try_from(items.len()).unwrap_or(u32::MAX));
    let next_offset = (offset.saturating_add(limit) < total).then_some(offset + limit);
    Some(ShowEpisodes {
        show_id: show_id.to_string(),
        items,
        total,
        offset,
        limit,
        next_offset,
    })
}

/// Map `getEpisodeOrChapter` for podcast episodes.
#[must_use]
pub fn map_episode_details(value: &Value) -> Option<EpisodeDetails> {
    let root = value
        .pointer("/data/episodeUnionV2")
        .or_else(|| value.pointer("/data/episode"))
        .or_else(|| value.pointer("/episodeUnionV2"))?;
    let episode = episode_from_union(root)?;
    let show = root
        .pointer("/podcastV2/data")
        .or_else(|| root.get("podcast"))
        .and_then(show_from_union);
    Some(EpisodeDetails { episode, show })
}

/// Map `queryShowMetadataV2` audiobook metadata.
#[must_use]
pub fn map_audiobook_metadata(value: &Value) -> Option<Audiobook> {
    let root = value
        .pointer("/data/podcastUnionV2")
        .or_else(|| value.pointer("/podcastUnionV2"))?;
    audiobook_from_union(root)
}

/// Map `getAudiobooksMetadata` for one audiobook URI. The query returns a
/// `data.podcasts` list; pick the matching URI or the first audiobook entry.
#[must_use]
pub fn map_audiobooks_metadata(value: &Value, uri: &str) -> Option<Audiobook> {
    let entries = value
        .pointer("/data/podcasts")
        .or_else(|| value.get("podcasts"))
        .and_then(Value::as_array);
    if let Some(entries) = entries {
        let mut first = None;
        for entry in entries {
            let data = entry.get("data").unwrap_or(entry);
            if let Some(book) = audiobook_from_union(data) {
                if book.uri == uri {
                    return Some(book);
                }
                if first.is_none() {
                    first = Some(book);
                }
            }
        }
        if first.is_some() {
            return first;
        }
    }
    map_audiobook_metadata(value)
}

/// Map one page of `queryBookChapters`.
#[must_use]
pub fn map_chapter_page(
    value: &Value,
    audiobook_id: &str,
    page_offset: u32,
    page_limit: u32,
) -> Option<ChapterPage> {
    let root = value.pointer("/data/podcastUnionV2")?;
    let page = root.pointer("/chaptersV2").unwrap_or(root);
    let items: Vec<Chapter> = page
        .get("items")
        .and_then(Value::as_array)
        .map_or_default(|items| {
            items
                .iter()
                .filter_map(|item| find_entity(item, "spotify:chapter:", 0))
                .filter_map(chapter_from_union)
                .collect()
        });
    let offset = u32_at(page, "/offset").unwrap_or(page_offset);
    let limit = u32_at(page, "/limit").unwrap_or(page_limit.max(1));
    let total = u32_at(page, "/totalCount")
        .unwrap_or_else(|| u32::try_from(items.len()).unwrap_or(u32::MAX));
    let next_offset = (offset.saturating_add(limit) < total).then_some(offset + limit);
    Some(ChapterPage {
        audiobook_id: audiobook_id.to_string(),
        items,
        total,
        offset,
        limit,
        next_offset,
    })
}

/// Map a `getEpisodeOrChapter` response for an audiobook chapter.
#[must_use]
pub fn map_chapter_details(value: &Value) -> Option<Chapter> {
    let root = value
        .pointer("/data/episodeUnionV2")
        .or_else(|| value.pointer("/episodeUnionV2"))?;
    chapter_from_union(root)
}

/// Map a collection shows payload to shows.
#[must_use]
pub fn map_collection_shows(value: &Value) -> Vec<Show> {
    let mut out = Vec::new();
    let items = entity_items(
        value,
        &["/items", "/shows/items", "/data/items", "/data/shows/items"],
    );
    for item in items {
        let data = find_entity(item, "spotify:show:", 0).unwrap_or(item);
        if let Some(show) = show_from_union(data) {
            out.push(show);
        }
    }
    out
}

/// Map a collection audiobooks payload to audiobooks.
#[must_use]
pub fn map_collection_audiobooks(value: &Value) -> Vec<Audiobook> {
    let mut out = Vec::new();
    let items = entity_items(
        value,
        &[
            "/items",
            "/audiobooks/items",
            "/data/items",
            "/data/audiobooks/items",
        ],
    );
    for item in items {
        let data = find_entity(item, "spotify:audiobook:", 0).unwrap_or(item);
        if let Some(book) = audiobook_from_union(data) {
            out.push(book);
        }
    }
    out
}

/// Extract playlist item UIDs from a raw `fetchPlaylist` response by index.
#[must_use]
pub fn playlist_item_uids(value: &Value) -> Vec<String> {
    let root = value
        .pointer("/data/playlistV2")
        .or_else(|| value.pointer("/data/playlist"))
        .or_else(|| value.pointer("/playlistV2"));
    let Some(root) = root else {
        return Vec::new();
    };
    let items = entity_items(
        root,
        &[
            "/content/items",
            "/tracks/items",
            "/items",
            "/content/items/items",
        ],
    );
    items
        .into_iter()
        .map(|item| {
            let data = unwrap_item_data(item);
            if text(data, "__typename").as_deref() == Some("NotFound") {
                return String::new();
            }
            text(item, "uid")
                .or_else(|| text(data, "uid"))
                .unwrap_or_default()
        })
        .collect()
}

/// Map `fetchEntitiesForRecentlyPlayed` lookup entries to optional tracks.
#[must_use]
pub fn map_lookup_tracks(value: &Value) -> Vec<Option<Track>> {
    value
        .pointer("/data/lookup")
        .and_then(Value::as_array)
        .map_or_default(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let typename = text(entry, "__typename").unwrap_or_default();
                    if typename == "UnknownTypeWrapper"
                        || typename == "PreReleaseResponseWrapper"
                        || typename == "AuthorResponseWrapper"
                    {
                        return None;
                    }
                    let data = entry.get("data").unwrap_or(entry);
                    if text(data, "__typename").as_deref() == Some("Track")
                        || text(data, "uri").is_some_and(|u| u.starts_with("spotify:track:"))
                    {
                        let track = track_from_internal(data);
                        return (!track.uri.is_empty()).then_some(track);
                    }
                    None
                })
                .collect()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_autoplay_request_uses_expected_fields() {
        let bytes =
            encode_autoplay_request("spotify:track:abc", &["spotify:track:def".to_string()]);
        assert_eq!(bytes[0], 0x0a);
        assert_eq!(bytes[1], 17);
        assert!(bytes.windows(17).any(|w| w == b"spotify:track:abc"));
        assert!(bytes.windows(17).any(|w| w == b"spotify:track:def"));
    }

    #[test]
    fn extracts_track_uris_from_nested_proto() {
        // Context { pages: [ ContextPage { tracks: [ ContextTrack { uri: x } ] } ] }
        let mut inner = Vec::new();
        push_string_field(&mut inner, 1, "spotify:track:aaa");
        let mut page = Vec::new();
        push_string_field(&mut page, 1, "");
        // manual nested message: field 1 length-delimited = inner
        let mut track_msg = Vec::new();
        push_string_field(&mut track_msg, 1, "spotify:track:aaa");
        let mut page_msg = Vec::new();
        page_msg.push(0x0a);
        push_varint(&mut page_msg, track_msg.len() as u64);
        page_msg.extend_from_slice(&track_msg);
        let mut ctx = Vec::new();
        ctx.push(0x0a);
        push_varint(&mut ctx, page_msg.len() as u64);
        ctx.extend_from_slice(&page_msg);
        let uris = extract_track_uris_from_proto(&ctx);
        assert_eq!(uris, vec!["spotify:track:aaa".to_string()]);
    }

    #[test]
    fn blend_invite_id_parses_links_and_bare_ids() {
        assert_eq!(
            parse_blend_invite_id("https://open.spotify.com/blend/taste-match/AbCdEf123456")
                .unwrap(),
            "AbCdEf123456"
        );
        assert_eq!(
            parse_blend_invite_id("https://open.spotify.com/blend/invitation/XYZ12345").unwrap(),
            "XYZ12345"
        );
        assert_eq!(parse_blend_invite_id("ABCDEFGH").unwrap(), "ABCDEFGH");
        assert!(parse_blend_invite_id("bad link").is_err());
    }

    #[test]
    fn search_desktop_variables_clamp_limit_to_fifty() {
        let vars = search_desktop_variables("radiohead", 0, 99);
        assert_eq!(vars["limit"], 50);
        assert_eq!(vars["includeAudiobooks"], true);
        assert_eq!(vars["includeAlbumPreReleases"], false);
        assert!(vars["isPrefix"].is_null());
        assert_eq!(vars["sectionFilters"][0], "GENERIC");
    }
}
