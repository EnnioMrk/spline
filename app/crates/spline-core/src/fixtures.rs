//! Realistic fixture data for the mock backend. No network and no credentials.

use crate::models::*;

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if keep {
            out.push(b as char);
        } else {
            use std::fmt::Write as _;
            out.push('%');
            let _ = write!(out, "{b:02X}");
        }
    }
    out
}

#[must_use]
pub fn art(label: &str, hue: u32, kind: &str, glyph: &str) -> String {
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"600\" height=\"600\" viewBox=\"0 0 600 600\">\
         <defs><linearGradient id=\"g\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\">\
         <stop offset=\"0\" stop-color=\"hsl({hue} 48% 38%)\"/>\
         <stop offset=\"0.55\" stop-color=\"hsl({} 42% 22%)\"/>\
         <stop offset=\"1\" stop-color=\"hsl({} 40% 10%)\"/></linearGradient></defs>\
         <rect width=\"600\" height=\"600\" fill=\"url(#g)\"/>\
         <circle cx=\"300\" cy=\"230\" r=\"190\" fill=\"white\" fill-opacity=\"0.07\"/>\
         <path d=\"M60 470 C160 360 260 520 420 400 S560 360 600 390\" stroke=\"white\" stroke-opacity=\"0.16\" stroke-width=\"22\" fill=\"none\" stroke-linecap=\"round\"/>\
         <text x=\"40\" y=\"70\" font-family=\"sans-serif\" font-size=\"34\" fill=\"white\" fill-opacity=\"0.5\">{glyph}</text>\
         </svg>",
        (hue + 40) % 360,
        (hue + 110) % 360
    );
    let _ = label;
    let _ = kind;
    format!("data:image/svg+xml;charset=utf-8,{}", percent_encode(&svg))
}

fn artist(id: &str, name: &str, hue: u32, followers: u64, bio: &str) -> Artist {
    let avatar = art(name, hue, "artist", "★");
    Artist {
        id: id.into(),
        uri: format!("spotify:artist:{id}"),
        name: name.into(),
        avatar: avatar.clone(),
        cover: avatar,
        followers: Some(followers),
        monthly_listeners: Some(followers * 8 / 5),
        bio: Some(bio.into()),
        genres: Some(vec!["Indie Pop".into(), "Electronic".into()]),
    }
}

fn album(
    id: &str,
    name: &str,
    ar: &Artist,
    year: u32,
    album_type: &str,
    hue: u32,
    track_count: u32,
    duration_ms: u64,
) -> Album {
    Album {
        id: id.into(),
        uri: format!("spotify:album:{id}"),
        name: name.into(),
        artists: vec![ArtistRef {
            id: ar.id.clone(),
            uri: ar.uri.clone(),
            name: ar.name.clone(),
            avatar: Some(ar.avatar.clone()),
        }],
        cover: art(name, hue, "album", "◈"),
        year,
        release_date: Some(format!("{year}-05-12")),
        album_type: album_type.into(),
        track_count,
        duration_ms: Some(duration_ms),
        is_liked: Some(false),
    }
}

pub const LYRIC_POOL: [&str; 16] = [
    "Static on the window glass",
    "Streetlights hum a quiet bass",
    "I keep the engine warm",
    "Waiting for the city to turn",
    "Every signal turns to gold",
    "The night is wide enough to hold",
    "Footsteps fade into the rain",
    "Familiar streets repeat the name",
    "We move like light across the wall",
    "A little further from it all",
    "Morning finds a softer tone",
    "A quieter shape of home",
    "Hold the rhythm, let it run",
    "The dark is almost done",
    "Back again to where we start",
    "Fragments settle in the heart",
];

#[must_use]
pub fn make_lyrics(track: &Track) -> Lyrics {
    if track.id.ends_with("-inst") {
        return Lyrics {
            kind: "instrumental".into(),
            lines: vec![],
            provider: Some("spline-mock".into()),
            message: None,
            available_providers: None,
        };
    }
    if track.id.ends_with("-none") {
        return Lyrics {
            kind: "none".into(),
            lines: vec![],
            provider: Some("spline-mock".into()),
            message: None,
            available_providers: None,
        };
    }
    if track.id.ends_with("-err") {
        return Lyrics {
            kind: "error".into(),
            lines: vec![],
            provider: Some("spline-mock".into()),
            message: Some("Lyrics could not load for this track.".into()),
            available_providers: None,
        };
    }
    let seed: usize = track.name.bytes().map(|b| b as usize).sum();
    let word_timed = track.id.ends_with("-word");
    let mut lines = Vec::with_capacity(18);
    for i in 0..18usize {
        let text = LYRIC_POOL[(i + seed) % LYRIC_POOL.len()].to_string();
        let start_ms = 2500 + i as u64 * 4600;
        let end_ms = start_ms + 4000;
        let words = if word_timed {
            let parts: Vec<&str> = text.split(' ').collect();
            let total_chars: usize = parts.iter().map(|p| p.len()).sum();
            let per_char = (end_ms - start_ms) as f64 / (total_chars.max(1) as f64);
            let mut cursor = start_ms as f64;
            let mut out = Vec::with_capacity(parts.len());
            for w in parts {
                let dur = w.len() as f64 * per_char;
                out.push(LyricWord {
                    start_ms: cursor.round() as u64,
                    end_ms: (cursor + dur).round() as u64,
                    text: w.to_string(),
                });
                cursor += dur + 60.0;
            }
            Some(out)
        } else {
            None
        };
        lines.push(LyricLine {
            start_ms,
            end_ms,
            text,
            words,
        });
    }
    Lyrics {
        kind: if word_timed {
            "word".into()
        } else {
            "line".into()
        },
        lines,
        provider: Some("spline-mock".into()),
        message: None,
        available_providers: None,
    }
}

pub struct Fixtures {
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub playlist_details: Vec<PlaylistDetails>,
    pub liked_tracks: Vec<Track>,
    pub local_tracks: Vec<Track>,
    pub user: User,
    pub home: HomeData,
    pub shows: Vec<Show>,
    pub episodes: Vec<Episode>,
    pub saved_show_ids: Vec<String>,
    pub audiobooks: Vec<Audiobook>,
    pub chapters: Vec<Chapter>,
    pub saved_audiobook_ids: Vec<String>,
}

fn clone_track(t: &Track) -> Track {
    t.clone()
}

pub fn create() -> Fixtures {
    let artists = vec![
        artist(
            "nova",
            "Nova Hart",
            148,
            4_200_000,
            "Nova Hart writes luminous electronic pop from a small studio by the coast.",
        ),
        artist(
            "satellites",
            "The Paper Satellites",
            210,
            1_280_000,
            "The Paper Satellites are a five-piece band known for layered guitars.",
        ),
        artist(
            "kori",
            "Kori Lane",
            330,
            860_000,
            "Kori Lane blends acoustic textures with warm electronic pulses.",
        ),
        artist(
            "orchard",
            "Blue Orchard",
            190,
            540_000,
            "Blue Orchard makes mercurial ambient pop.",
        ),
        artist(
            "mira",
            "Mira Sol",
            30,
            290_000,
            "Mira Sol is a singer and multi-instrumentalist.",
        ),
        artist(
            "fern",
            "Fable & Fern",
            95,
            150_000,
            "Fable & Fern record between a cabin and a greenhouse.",
        ),
    ];

    let albums = vec![
        album(
            "glass-hours",
            "Glass Hours",
            &artists[0],
            2024,
            "album",
            150,
            10,
            2_410_000,
        ),
        album(
            "night-transit",
            "Night Transit",
            &artists[1],
            2023,
            "album",
            215,
            8,
            2_080_000,
        ),
        album(
            "salt-static",
            "Salt and Static",
            &artists[2],
            2025,
            "ep",
            332,
            6,
            1_120_000,
        ),
        album(
            "soft-machines",
            "Soft Machines",
            &artists[3],
            2022,
            "album",
            190,
            9,
            2_190_000,
        ),
        album(
            "low-light",
            "Low Light",
            &artists[4],
            2024,
            "single",
            30,
            3,
            620_000,
        ),
        album(
            "signals",
            "Collected Signals",
            &artists[0],
            2021,
            "compilation",
            170,
            6,
            1_010_000,
        ),
        album(
            "paper-tiger",
            "Paper Tiger",
            &artists[1],
            2025,
            "single",
            260,
            2,
            470_000,
        ),
        album(
            "greenhouse",
            "Greenhouse",
            &artists[5],
            2023,
            "album",
            95,
            7,
            1_710_000,
        ),
    ];

    let names = [
        "Neon Weather",
        "Quiet Hours",
        "Parallel Lines",
        "Soft Signal",
        "Afterimage",
        "Low Tide",
        "Open Windows",
        "Slow Motion",
        "Paper Moon",
        "Northbound",
        "Static Bloom",
        "Harbor Lights",
    ];

    let mut tracks: Vec<Track> = Vec::new();
    let album_specs: [(&str, usize, &str, u32, &[&str]); 8] = [
        (
            "glass",
            10,
            "glass-hours",
            150,
            &["-word", "-word", "-word", "", "", "", "", "", "-none", ""],
        ),
        (
            "night",
            8,
            "night-transit",
            215,
            &["-word", "-word", "", "", "", "", "-err", ""],
        ),
        ("salt", 6, "salt-static", 332, &["", "", "", "", "", ""]),
        (
            "soft",
            9,
            "soft-machines",
            190,
            &["", "", "", "", "", "", "", "", ""],
        ),
        ("low", 3, "low-light", 30, &["", "", ""]),
        ("sig", 6, "signals", 170, &["", "", "", "", "", ""]),
        ("tiger", 2, "paper-tiger", 260, &["", ""]),
        ("green", 7, "greenhouse", 95, &["", "", "", "", "", "", ""]),
    ];
    for (prefix, count, album_id, hue, suffixes) in album_specs {
        let alb = albums
            .iter()
            .find(|a| a.id == album_id)
            .expect("album fixture");
        let artist = alb.artists[0].clone();
        for i in 0..count {
            let suffix = suffixes.get(i).copied().unwrap_or("");
            let idx = i + (hue as usize / 10);
            let name = if prefix == "glass" && i == 4 {
                "Afterimage"
            } else {
                names[idx % names.len()]
            };
            let id = format!("{prefix}-{:02}{suffix}", i + 1);
            tracks.push(Track {
                id: id.clone(),
                uri: format!("spotify:track:{id}"),
                name: name.into(),
                artists: vec![artist.clone()],
                album: TrackAlbum {
                    id: alb.id.clone(),
                    uri: alb.uri.clone(),
                    name: alb.name.clone(),
                    cover: alb.cover.clone(),
                },
                cover: alb.cover.clone(),
                duration_ms: 172_000 + i as u64 * 17_000,
                explicit: i == 2,
                is_local: false,
                is_playable: true,
                added_at: Some(1_700_000_000_000 + i as u64 * 100_000),
                popularity: Some(30 + ((i * 7 + hue as usize / 10) % 70) as u32),
                is_liked: None,
            });
        }
    }
    // Mark one instrumental track fixture for lyric coverage.
    if let Some(t) = tracks.iter_mut().find(|t| t.id == "glass-05") {
        t.id = "glass-05-inst".into();
        t.uri = "spotify:track:glass-05-inst".into();
    }

    let liked_ids = [
        "glass-01-word",
        "glass-02-word",
        "night-01-word",
        "salt-03",
        "soft-04",
        "low-01",
        "green-02",
        "glass-08",
    ];
    let liked_tracks: Vec<Track> = tracks
        .iter()
        .filter(|t| liked_ids.contains(&t.id.as_str()))
        .map(clone_track)
        .collect();

    let user_ref = UserRef {
        id: "demo".into(),
        uri: "spotify:user:demo".into(),
        name: "Alex Rivera".into(),
        avatar: art("AR", 140, "artist", "●"),
    };
    let user = User {
        id: user_ref.id.clone(),
        uri: user_ref.uri.clone(),
        name: user_ref.name.clone(),
        avatar: user_ref.avatar.clone(),
        bio: Some("Spline demo listener".into()),
        followers: Some(128),
        product: Some("premium".into()),
        top_artists: Some(artists.iter().take(3).cloned().collect()),
        top_tracks: Some(tracks.iter().take(5).map(clone_track).collect()),
    };

    let playlist = |id: &str,
                    name: &str,
                    desc: &str,
                    hue: u32,
                    owned: bool,
                    external: bool,
                    is_public: bool,
                    list: &[&str]|
     -> (Playlist, PlaylistDetails) {
        let list_tracks: Vec<Track> = list
            .iter()
            .filter_map(|tid| tracks.iter().find(|t| t.id == *tid))
            .map(clone_track)
            .collect();
        let p = Playlist {
            id: id.into(),
            uri: format!("spotify:playlist:{id}"),
            name: name.into(),
            description: Some(desc.into()),
            owner: user_ref.clone(),
            cover: art(name, hue, "playlist", "♫"),
            track_count: list_tracks.len() as u32,
            duration_ms: Some(list_tracks.iter().map(|t| t.duration_ms).sum()),
            is_owned: owned,
            is_public: Some(is_public),
            is_external: Some(external),
            is_liked: None,
            is_local_files: None,
        };
        let details = PlaylistDetails {
            playlist: p.clone(),
            track_list: list_tracks,
            editable: owned,
        };
        (p, details)
    };

    let (p_focus, d_focus) = playlist(
        "late-night-focus",
        "Late Night Focus",
        "Slow synths for the quiet hours.",
        150,
        true,
        false,
        true,
        &[
            "glass-01-word",
            "glass-02-word",
            "glass-03-word",
            "night-01-word",
            "soft-04",
        ],
    );
    let (p_drive, d_drive) = playlist(
        "long-drive",
        "Long Drive",
        "Windows down, city lights behind.",
        215,
        true,
        false,
        true,
        &["night-02-word", "glass-06", "salt-03", "low-01"],
    );
    let (p_morning, d_morning) = playlist(
        "slow-morning",
        "Slow Morning",
        "Coffee and soft light.",
        30,
        true,
        false,
        false,
        &["green-02", "soft-04", "salt-01"],
    );
    let (p_shared, d_shared) = playlist(
        "city-pop-essentials",
        "City Pop Essentials",
        "Curated by the Spline editors.",
        260,
        false,
        true,
        true,
        &["sig-01", "sig-02", "tiger-01", "green-01"],
    );

    let playlists = vec![
        p_focus.clone(),
        p_drive.clone(),
        p_morning.clone(),
        p_shared.clone(),
    ];
    let playlist_details = vec![d_focus, d_drive, d_morning, d_shared];

    let local_tracks: Vec<Track> = (0..3)
        .map(|i| {
            let base = tracks[i].clone();
            let names = ["Basement Demo", "Voice Memo 04", "Field Recording — Rain"];
            let cover = art("Local files", 40, "playlist", "▤");
            Track {
                id: format!("local-{}", i + 1),
                uri: format!(
                    "spotify:local:Demo:Local:{}:{}",
                    names[i],
                    base.duration_ms / 1000
                ),
                name: names[i].into(),
                album: TrackAlbum {
                    id: "local".into(),
                    uri: String::new(),
                    name: "Local files".into(),
                    cover: cover.clone(),
                },
                cover,
                is_local: true,
                ..base
            }
        })
        .collect();

    let item_from_track = |t: &Track| SearchItem {
        id: t.id.clone(),
        uri: t.uri.clone(),
        kind: "track".into(),
        title: t.name.clone(),
        subtitle: format!(
            "{} · {}",
            t.artists.first().map_or("Unknown", |a| a.name.as_str()),
            t.album.name
        ),
        cover: t.cover.clone(),
        round: false,
        duration_ms: Some(t.duration_ms),
        explicit: Some(t.explicit),
        meta: None,
        track: Some(t.clone()),
    };

    let shelf_items = |ids: &[&str]| -> Vec<SearchItem> {
        ids.iter()
            .filter_map(|id| tracks.iter().find(|t| t.id == *id))
            .map(item_from_track)
            .collect()
    };

    let home = HomeData {
        mixes: vec![p_focus.clone(), p_morning.clone(), p_drive.clone()],
        shelves: vec![
            Shelf {
                id: "made-for-you".into(),
                title: "Popular albums".into(),
                items: shelf_items(&[
                    "glass-01-word",
                    "glass-02-word",
                    "night-01-word",
                    "salt-03",
                    "soft-04",
                ]),
            },
            Shelf {
                id: "recently-played".into(),
                title: "Recently played".into(),
                items: shelf_items(&["low-01", "green-02", "glass-08", "soft-01"]),
            },
            Shelf {
                id: "new-releases".into(),
                title: "New releases".into(),
                items: shelf_items(&["salt-02", "tiger-01", "night-03", "glass-04"]),
            },
        ],
        source_choices: vec![
            LyricsProviderOption {
                id: "spline-mock".into(),
                label: "Spline Mock".into(),
            },
            LyricsProviderOption {
                id: "lrclib".into(),
                label: "LRCLIB".into(),
            },
        ],
        blend_title: Some("Blend with Alex".into()),
        blend_subtitle: Some("A mix tuned to your listening".into()),
        hint_seen: Some(false),
    };

    let _ = p_shared;

    let shows = vec![
        Show {
            id: "signal-noise".into(),
            uri: "spotify:show:signal-noise".into(),
            name: "Signal and Noise".into(),
            publisher: "Spline Audio".into(),
            cover: art("Signal and Noise", 205, "show", "◉"),
            description: Some(
                "Short stories about sound, cities, and the people between them.".into(),
            ),
            explicit: false,
            total_episodes: 4,
            languages: vec!["en".into()],
            is_saved: Some(true),
        },
        Show {
            id: "quiet-hour".into(),
            uri: "spotify:show:quiet-hour".into(),
            name: "The Quiet Hour".into(),
            publisher: "Lamplight Studio".into(),
            cover: art("The Quiet Hour", 32, "show", "◐"),
            description: Some("Slow conversations for late evenings.".into()),
            explicit: false,
            total_episodes: 2,
            languages: vec!["en".into()],
            is_saved: Some(false),
        },
    ];

    let episode = |id: &str,
                   show: &Show,
                   name: &str,
                   duration_ms: u64,
                   release: &str,
                   played: bool,
                   resume: Option<u64>|
     -> Episode {
        Episode {
            id: id.into(),
            uri: format!("spotify:episode:{id}"),
            name: name.into(),
            description: format!("{name} — an episode of {}.", show.name),
            show_id: show.id.clone(),
            show_name: show.name.clone(),
            publisher: show.publisher.clone(),
            cover: show.cover.clone(),
            duration_ms,
            release_date: Some(release.into()),
            release_date_ms: Some(1_735_689_600_000),
            explicit: false,
            is_playable: true,
            is_externally_hosted: false,
            is_played: Some(played),
            resume_position_ms: resume,
            is_saved: None,
        }
    };
    let episodes = vec![
        episode(
            "signal-ep-1",
            &shows[0],
            "Echoes in the Underpass",
            1_860_000,
            "2026-11-02",
            true,
            Some(0),
        ),
        episode(
            "signal-ep-2",
            &shows[0],
            "The Tuesday Frequency",
            2_340_000,
            "2026-11-09",
            false,
            Some(485_000),
        ),
        episode(
            "signal-ep-3",
            &shows[0],
            "A Map Made of Rain",
            1_560_000,
            "2026-11-16",
            true,
            Some(1_250_000),
        ),
        episode(
            "signal-ep-4",
            &shows[0],
            "Last Train, First Light",
            1_980_000,
            "2026-11-23",
            false,
            None,
        ),
        episode(
            "quiet-ep-1",
            &shows[1],
            "Small Rooms",
            1_200_000,
            "2026-10-14",
            false,
            Some(120_000),
        ),
        episode(
            "quiet-ep-2",
            &shows[1],
            "Open Window",
            1_320_000,
            "2026-10-21",
            true,
            Some(0),
        ),
    ];

    let audiobooks = vec![Audiobook {
        id: "glass-horizon".into(),
        uri: "spotify:audiobook:glass-horizon".into(),
        name: "The Glass Horizon".into(),
        authors: vec!["Mira Sol".into()],
        narrators: vec!["Nora Vale".into()],
        publisher: "Spline Press".into(),
        cover: art("The Glass Horizon", 145, "audiobook", "▣"),
        description: Some("A quiet novel about a town that listens to the sea.".into()),
        explicit: false,
        total_chapters: 4,
        edition: Some("Unabridged".into()),
        languages: vec!["en".into()],
        is_saved: Some(true),
    }];
    let chapter = |book: &Audiobook,
                   number: u32,
                   name: &str,
                   duration_ms: u64,
                   played: bool,
                   resume: Option<u64>|
     -> Chapter {
        Chapter {
            id: format!("{}-ch-{number}", book.id),
            uri: format!("spotify:chapter:{}-ch-{number}", book.id),
            name: name.into(),
            audiobook_id: book.id.clone(),
            audiobook_name: book.name.clone(),
            publisher: book.publisher.clone(),
            cover: book.cover.clone(),
            duration_ms,
            release_date: Some("2026-09-15".into()),
            chapter_number: Some(number),
            is_playable: true,
            is_played: Some(played),
            resume_position_ms: resume,
        }
    };
    let chapters = vec![
        chapter(
            &audiobooks[0],
            1,
            "The Lighthouse",
            1_440_000,
            true,
            Some(0),
        ),
        chapter(
            &audiobooks[0],
            2,
            "Salt Air",
            1_560_000,
            false,
            Some(240_000),
        ),
        chapter(&audiobooks[0], 3, "Low Water", 1_380_000, false, None),
        chapter(&audiobooks[0], 4, "Homecoming", 1_620_000, false, None),
    ];

    Fixtures {
        artists,
        albums,
        tracks,
        playlists,
        playlist_details,
        liked_tracks,
        local_tracks,
        user,
        home,
        shows,
        episodes,
        saved_show_ids: vec!["signal-noise".into()],
        audiobooks,
        chapters,
        saved_audiobook_ids: vec!["glass-horizon".into()],
    }
}

/// Realistic Spotify Connect devices for the mock backend.
#[must_use]
pub fn devices() -> Vec<Device> {
    vec![
        Device {
            id: "spline-desktop".into(),
            name: "Spline Desktop".into(),
            kind: "Computer".into(),
            active: true,
            volume_percent: Some(72),
            is_private_session: Some(false),
            is_restricted: Some(false),
        },
        Device {
            id: "living-room".into(),
            name: "Living Room Speaker".into(),
            kind: "Speaker".into(),
            active: false,
            volume_percent: Some(45),
            is_private_session: Some(false),
            is_restricted: Some(false),
        },
        Device {
            id: "alex-phone".into(),
            name: "Alex's Phone".into(),
            kind: "Smartphone".into(),
            active: false,
            volume_percent: Some(60),
            is_private_session: Some(false),
            is_restricted: Some(false),
        },
    ]
}
