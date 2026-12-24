import type {
  Album, AlbumDetails, Artist, ArtistDetails, HomeData, LibraryData, Lyrics, Playlist,
  PlaylistDetails, SearchItem, Track, User
} from '../model/types';

function svg(label: string, hue: number, kind: 'track' | 'album' | 'artist' | 'playlist' = 'album', glyph = '♪'): string {
  const svgText = `<svg xmlns="http://www.w3.org/2000/svg" width="600" height="600" viewBox="0 0 600 600">
    <defs>
      <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0" stop-color="hsl(${hue} 48% 38%)"/>
        <stop offset="0.55" stop-color="hsl(${(hue + 40) % 360} 42% 22%)"/>
        <stop offset="1" stop-color="hsl(${(hue + 110) % 360} 40% 10%)"/>
      </linearGradient>
      <radialGradient id="r" cx="0.7" cy="0.25" r="0.8">
        <stop offset="0" stop-color="white" stop-opacity="0.2"/>
        <stop offset="1" stop-color="white" stop-opacity="0"/>
      </radialGradient>
    </defs>
    <rect width="600" height="600" fill="url(#g)"/>
    <rect width="600" height="600" fill="url(#r)"/>
    <circle cx="${kind === 'artist' ? 300 : 420}" cy="${kind === 'artist' ? 230 : 170}" r="${kind === 'playlist' ? 150 : 190}" fill="white" fill-opacity="0.07"/>
    <path d="M60 470 C160 360 260 520 420 400 S560 360 600 390" stroke="white" stroke-opacity="0.16" stroke-width="22" fill="none" stroke-linecap="round"/>
    <text x="40" y="60" font-family="Inter, sans-serif" font-size="34" fill="white" fill-opacity="0.35">${glyph}</text>
  </svg>`;
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svgText)}`;
}

export interface FixtureNote {
  id: string;
  text: string;
}

function makeArtist(id: string, name: string, hue: number, followers: number, bio: string): Artist {
  return {
    id,
    uri: `spotify:artist:${id}`,
    name,
    avatar: svg(name, hue, 'artist', '★'),
    cover: svg(name, hue, 'artist', '★'),
    followers,
    monthlyListeners: Math.round(followers * 1.6),
    bio,
    genres: ['Indie Pop', 'Electronic']
  };
}

function makeAlbum(id: string, name: string, artist: Artist, year: number, type: Album['albumType'], hue: number, trackCount: number, durationMs: number): Album {
  return {
    id,
    uri: `spotify:album:${id}`,
    name,
    artists: [{ id: artist.id, uri: artist.uri, name: artist.name, avatar: artist.avatar }],
    cover: svg(name, hue, 'album', '◈'),
    year,
    releaseDate: `${year}-05-12`,
    albumType: type,
    trackCount,
    durationMs,
    isLiked: false
  };
}

const LYRIC_POOL = [
  'Static on the window glass',
  'Streetlights hum a quiet bass',
  'I keep the engine warm',
  'Waiting for the city to turn',
  'Every signal turns to gold',
  'The night is wide enough to hold',
  'Footsteps fade into the rain',
  'Familiar streets repeat the name',
  'We move like light across the wall',
  'A little further from it all',
  'Morning finds a softer tone',
  'A quieter shape of home',
  'Hold the rhythm, let it run',
  'The dark is almost done',
  'Back again to where we start',
  'Fragments settle in the heart'
];

export function makeLyrics(track: Track): Lyrics {
  if (track.id.endsWith('-inst')) return { type: 'instrumental', lines: [], provider: 'spotify' };
  if (track.id.endsWith('-none')) return { type: 'none', lines: [], provider: 'spotify' };
  if (track.id.endsWith('-err')) return { type: 'error', lines: [], provider: 'spotify', message: 'Lyrics could not load for this track.' };
  const seed = Array.from(track.name).reduce((a, c) => a + c.charCodeAt(0), 0);
  const count = 18;
  const wordsTimed = track.id.endsWith('-word');
  const lines = Array.from({ length: count }).map((_, i) => {
    const text = `${LYRIC_POOL[(i + seed) % LYRIC_POOL.length]}${i > 2 && i % 5 === 0 ? ' ' + LYRIC_POOL[(i * 3 + seed) % LYRIC_POOL.length] : ''}`;
    const startMs = 2500 + i * 4600;
    const endMs = startMs + 4000;
    let words: Lyrics['lines'][number]['words'];
    if (wordsTimed) {
      const parts = text.split(' ');
      const totalChars = parts.reduce((a, p) => a + p.length, 0);
      let cursor = startMs;
      const perChar = (endMs - startMs) / Math.max(1, totalChars);
      words = parts.map((w) => {
        const dur = w.length * perChar;
        const item = { startMs: Math.round(cursor), endMs: Math.round(cursor + dur), text: w };
        cursor += dur + 60;
        return item;
      });
    }
    return { startMs, endMs, text, words };
  });
  return { type: wordsTimed ? 'word' : 'line', lines, provider: 'spotify' };
}

export interface Fixtures {
  tracks: Track[];
  trackById: Map<string, Track>;
  artists: Artist[];
  albums: Album[];
  playlists: Playlist[];
  playlistTracks: Map<string, Track[]>;
  likedTracks: Track[];
  localTracks: Track[];
  user: User;
  home: HomeData;
  playlistDetails: Map<string, PlaylistDetails>;
  albumDetails: Map<string, AlbumDetails>;
  artistDetails: Map<string, ArtistDetails>;
  profile: User;
}

export function createFixtures(worstCase = false): Fixtures {
  const artists = [
    makeArtist('nova', worstCase ? 'Nova Hart 🎧 音楽 المجموعة' : 'Nova Hart', 148, worstCase ? 987654321 : 4200000, 'Nova Hart writes luminous electronic pop from a small studio by the coast. The project began as a set of late-night sketches and grew into a full live band.\n\nThe new record explores memory, transit, and the quiet hours between cities. Recorded over two winters, it pairs analog synthesizers with close, unpolished vocals.'),
    makeArtist('satellites', worstCase ? 'The Paper Satellites With A Very Long Artist Name That Should Never Break The Layout 🙃' : 'The Paper Satellites', 210, 1280000, 'The Paper Satellites are a five-piece band known for layered guitars and patient, building arrangements.'),
    makeArtist('kori', 'Kori Lane', 330, 860000, 'Kori Lane blends acoustic textures with warm electronic pulses.'),
    makeArtist('orchard', 'Blue Orchard', 190, 540000, 'Blue Orchard makes mercurial ambient pop.'),
    makeArtist('mira', 'Mira Sol', 30, 290000, 'Mira Sol is a singer and multi-instrumentalist.'),
    makeArtist('fern', 'Fable & Fern', 95, 150000, 'Fable & Fern record between a cabin and a greenhouse.')
  ];

  const albums: Album[] = [
    makeAlbum('glass-hours', 'Glass Hours', artists[0], 2024, 'album', 150, 10, 2410000),
    makeAlbum('night-transit', 'Night Transit', artists[1], 2023, 'album', 215, 8, 2080000),
    makeAlbum('salt-static', 'Salt and Static', artists[2], 2025, 'ep', 332, 6, 1120000),
    makeAlbum('soft-machines', 'Soft Machines', artists[3], 2022, 'album', 190, 9, 2190000),
    makeAlbum('low-light', 'Low Light', artists[4], 2024, 'single', 30, 3, 620000),
    makeAlbum('signals', 'Collected Signals', artists[0], 2021, 'compilation', 170, 6, 1010000),
    makeAlbum('paper-tiger', 'Paper Tiger', artists[1], 2025, 'single', 260, 2, 470000),
    makeAlbum('greenhouse', 'Greenhouse', artists[5], 2023, 'album', 95, 7, 1710000)
  ];

  const tracks: Track[] = [];
  const addTracks = (album: Album, count: number, prefix: string, baseHue: number, suffixes: string[] = []) => {
    const artist = album.artists[0];
    for (let i = 0; i < count; i++) {
      const suffix = suffixes[i] || '';
      const id = `${prefix}-${String(i + 1).padStart(2, '0')}${suffix}`;
      let name = worstCase && i === 0
        ? 'A Really Long Track Title That Keeps Going And Going Without Any Reason To Stop Because We Need To Test Text Overflow With Long Words Supercalifragilisticexpialidocious'
        : worstCase && i === 1
          ? 'thisisaverylongunbreakablestringthatmustneverpushcontrolsoutoftheviewport0123456789abcdefghijklmnopqrstuvwxyz'
          : worstCase && i === 2
            ? '夜のドライブ 🚗 — نسخة طويلة جداً لاختبار النص العربي واللغة اليابانية'
            : `${['Neon Weather', 'Quiet Hours', 'Parallel Lines', 'Soft Signal', 'Afterimage', 'Low Tide', 'Open Windows', 'Slow Motion', 'Paper Moon', 'Northbound', 'Static Bloom', 'Harbor Lights'][(i + Math.floor(baseHue / 10)) % 12]}`;
      if (i === 0 && prefix === 'glass') name = worstCase ? name : 'Neon Weather';
      if (i === 1 && prefix === 'glass') name = worstCase ? 'thisisaverylongunbreakablestringthatmustneverpushcontrolsoutoftheviewport0123456789abcdefghijklmnopqrstuvwxyz' : 'Quiet Hours';
      const durationMs = worstCase && i === 0 ? 3 * 3600 * 1000 + 72000 : 172000 + i * 17000;
      tracks.push({
        id,
        uri: `spotify:track:${id}`,
        name,
        artists: worstCase && i === 1
          ? [...Array.from({ length: 6 }).map((_, k) => ({ id: artists[k % artists.length].id, uri: artists[k % artists.length].uri, name: `${artists[k % artists.length].name}` }))]
          : [{ id: artist.id, uri: artist.uri, name: artist.name, avatar: artist.avatar }],
        album: { id: album.id, uri: album.uri, name: album.name, cover: album.cover },
        cover: album.cover,
        durationMs,
        explicit: i === 2,
        isLocal: false,
        isPlayable: true,
        addedAt: 1700000000000 + i * 100000,
        popularity: 30 + ((i * 7 + Math.floor(baseHue / 10)) % 70)
      });
    }
  };
  addTracks(albums[0], 10, 'glass', 150, ['-word', '-word', '-word', '', '-inst', '', '', '', '-none', '']);
  addTracks(albums[1], 8, 'night', 215, ['-word', '-word', '', '', '', '', '-err', '']);
  addTracks(albums[2], 6, 'salt', 332, ['', '', '', '', '', '']);
  addTracks(albums[3], 9, 'soft', 190, ['', '', '', '', '', '', '', '', '']);
  addTracks(albums[4], 3, 'low', 30, ['', '', '']);
  addTracks(albums[5], 6, 'sig', 170, ['', '', '', '', '', '']);
  addTracks(albums[6], 2, 'tiger', 260, ['', '']);
  addTracks(albums[7], 7, 'green', 95, ['', '', '', '', '', '', '']);

  if (worstCase) {
    // Missing art and extreme explicit metadata.
    tracks[4].cover = '';
    tracks[4].album = { ...tracks[4].album, cover: '' };
  }

  const trackById = new Map(tracks.map((t) => [t.id, t]));
  const byAlbum = (albumId: string) => tracks.filter((t) => t.album.id === albumId);

  const likedTracks = tracks.filter((t) => ['glass-01-word', 'glass-02-word', 'night-01-word', 'salt-03', 'soft-04', 'low-01', 'green-02', 'glass-08'].includes(t.id));
  const localTracks: Track[] = Array.from({ length: worstCase ? 0 : 3 }).map((_, i) => {
    const raw = tracks[i];
    return {
      ...raw,
      id: `local-${i + 1}`,
      uri: `spotify:local:Demo:Local:${encodeURIComponent(raw.name)}:${Math.round(raw.durationMs / 1000)}`,
      name: ['Basement Demo', 'Voice Memo 04', 'Field Recording — Rain'][i],
      isLocal: true,
      album: { id: 'local', uri: '', name: 'Local files', cover: svg('Local files', 40, 'playlist', '▤') },
      cover: svg('Local files', 40, 'playlist', '▤')
    };
  });

  const userRef = { id: 'demo', uri: 'spotify:user:demo', name: 'Alex Rivera', avatar: svg('AR', 140, 'artist', '●') };
  const ownedPlaylistBase = (id: string, name: string, desc: string, hue: number, owned: boolean, external: boolean, isPublic = true): Playlist => ({
    id,
    uri: `spotify:playlist:${id}`,
    name,
    description: desc,
    owner: owned ? userRef : { id: 'spotify', uri: 'spotify:user:spotify', name: 'Spotify', avatar: svg('S', 140, 'artist', '●') },
    cover: svg(name, hue, 'playlist', '≡'),
    trackCount: 0,
    isOwned: owned,
    isPublic,
    isExternal: external,
    isLiked: !owned && !external
  });

  const playlists: Playlist[] = [
    ownedPlaylistBase('late-night', worstCase ? 'Late Night Coding With A Very Long Playlist Name That Tests Wrapping Behavior' : 'Late Night Coding', 'Gentle electronic and ambient tracks for deep work.', 150, true, false, false),
    ownedPlaylistBase('road-trip', 'Road Trip', 'Big skies and long roads.', 40, false, true),
    ownedPlaylistBase('focus-flow', 'Focus Flow', 'Steady beats for a clear head.', 200, false, false),
    ownedPlaylistBase('daily-1', 'Daily Mix 1', 'Nova Hart, Blue Orchard, Kori Lane and more.', 150, false, false),
    ownedPlaylistBase('daily-2', 'Daily Mix 2', 'The Paper Satellites, Fable & Fern and more.', 215, false, false),
    ownedPlaylistBase('daily-3', 'Daily Mix 3', 'Mira Sol, Kori Lane and more.', 30, false, false),
    ownedPlaylistBase('daily-4', 'Daily Mix 4', 'Fable & Fern, Blue Orchard and more.', 95, false, false)
  ];

  const playlistTracks = new Map<string, Track[]>();
  playlistTracks.set('late-night', [tracks[3], tracks[0], tracks[11], tracks[24], tracks[27], tracks[42], tracks[50]].filter(Boolean));
  playlistTracks.set('road-trip', [tracks[10], tracks[11], tracks[12], tracks[13], tracks[40], tracks[41]]);
  playlistTracks.set('focus-flow', [tracks[20], tracks[21], tracks[22], tracks[30], tracks[31], tracks[49]].filter(Boolean));
  playlistTracks.set('daily-1', [tracks[0], tracks[1], tracks[3], tracks[27], tracks[28], tracks[29], tracks[36], tracks[37]]);
  playlistTracks.set('daily-2', [tracks[10], tracks[11], tracks[14], tracks[48], tracks[49], tracks[50]]);
  playlistTracks.set('daily-3', [tracks[20], tracks[21], tracks[30], tracks[31], tracks[32], tracks[24]]);
  playlistTracks.set('daily-4', [tracks[44], tracks[45], tracks[27], tracks[28], tracks[40]].filter(Boolean));
  for (const p of playlists) {
    const list = playlistTracks.get(p.id) || [];
    p.trackCount = worstCase && p.id === 'late-night' ? 2500 : list.length;
    p.durationMs = list.reduce((a, t) => a + t.durationMs, 0);
  }

  const playlistDetails = new Map<string, PlaylistDetails>();
  for (const p of playlists) {
    const list = playlistTracks.get(p.id) || [];
    playlistDetails.set(p.id, { ...p, trackList: list, editable: p.isOwned });
  }

  const albumDetails = new Map<string, AlbumDetails>();
  for (const a of albums) {
    const list = byAlbum(a.id);
    if (a.id === 'signals' && !worstCase) {
      albumDetails.set(a.id, {
        ...a,
        trackList: list,
        trackCount: list.length,
        discs: [
          { title: 'Disc 1', tracks: list.slice(0, 3) },
          { title: 'Disc 2', tracks: list.slice(3) }
        ]
      });
    } else {
      albumDetails.set(a.id, { ...a, trackList: list, trackCount: list.length });
    }
  }

  const artistDetails = new Map<string, ArtistDetails>();
  for (const artist of artists) {
    const artistAlbums = albums.filter((a) => a.artists[0].id === artist.id && a.albumType !== 'single');
    const singles = albums.filter((a) => a.artists[0].id === artist.id && a.albumType === 'single');
    const popularTracks = tracks.filter((t) => t.artists.some((a) => a.id === artist.id)).slice(0, worstCase ? 12 : 8);
    artistDetails.set(artist.id, {
      ...artist,
      popularTracks,
      albums: artistAlbums,
      singles,
      latestRelease: [...artistAlbums, ...singles].sort((a, b) => b.year - a.year)[0]
    });
  }

  const likedPlaylist: Playlist = {
    id: 'liked',
    uri: 'spotify:collection:tracks',
    name: 'Liked Songs',
    owner: userRef,
    cover: '',
    trackCount: likedTracks.length,
    isOwned: true,
    isLiked: true
  };

  const localFilesAPI = true;
  const library: LibraryData = {
    liked: likedPlaylist,
    playlists: playlists.slice(0, 3),
    albums: albums.slice(0, 4),
    artists: artists.slice(0, 3),
    localFiles: localFilesAPI ? localTracks : null
  };

  const shelfItems = (type: string, list: any[]): SearchItem[] => list.map((it) => {
    if (type === 'track') {
      return { id: it.id, uri: it.uri, type: 'track', title: it.name, subtitle: `${it.artists.map((a: any) => a.name).join(', ')} • ${it.album.name}`, cover: it.cover, round: false, durationMs: it.durationMs, explicit: it.explicit, meta: 'Song', track: it };
    }
    if (type === 'artist') {
      return { id: it.id, uri: it.uri, type: 'artist', title: it.name, subtitle: 'Artist', cover: it.avatar, round: true };
    }
    if (type === 'album') {
      return { id: it.id, uri: it.uri, type: 'album', title: it.name, subtitle: `${it.year} • ${it.artists[0].name}`, cover: it.cover, round: false, meta: it.albumType };
    }
    return { id: it.id, uri: it.uri, type: 'playlist', title: it.name, subtitle: `Playlist • ${it.owner.name}`, cover: it.cover, round: false, meta: `${it.trackCount} tracks` };
  });

  const home: HomeData = {
    mixes: playlists.slice(3, 7),
    shelves: [
      { id: 'popular-albums', title: 'Popular albums', items: shelfItems('album', albums.slice(0, 6)) },
      { id: 'jump-back', title: 'Jump back in', items: shelfItems('playlist', [playlists[0], playlists[1], playlists[2], playlists[3], playlists[4]]) },
      { id: 'most-listened', title: 'Most listened', items: shelfItems('track', [tracks[0], tracks[1], tracks[10], tracks[20], tracks[3], tracks[46]]) },
      { id: 'artists-you-like', title: 'Artists you like', items: shelfItems('artist', artists) },
      ...(worstCase ? [{ id: 'long', title: 'Zero counts and long text', items: [{ id: 'long-1', uri: 'spotify:playlist:late-night', type: 'playlist' as const, title: 'thisisaverylongunbreakableplaylisttitle0123456789abcdefghijklmnopqrstuvwxyz', subtitle: '0 tracks • ' + 'Long subtitle text '.repeat(6), cover: '', round: false }, { id: 'long-2', uri: 'spotify:track:missing', type: 'track' as const, title: '夜のドライブ 🚗', subtitle: 'امتداد النص العربي الطويل جداً', cover: '', round: false, track: tracks[2] }] }] : [])
    ],
    sourceChoices: [
      { id: 'radio:nova', label: 'Nova Hart radio' },
      { id: 'radio:late-night', label: 'Late Night Coding blend' },
      { id: 'radio:focus', label: 'Focus Flow blend' }
    ],
    blendTitle: 'Your\nBlend',
    blendSubtitle: 'A radio blend built from a Spotify source. Pick a seed, then press play.'
  };

  const profile: User = {
    ...userRef,
    bio: 'Listening from Berlin. Mostly synths, guitars, and long walks with headphones.',
    followers: 1284,
    product: 'premium',
    topArtists: artists.slice(0, 4),
    topTracks: [tracks[0], tracks[10], tracks[27], tracks[3]]
  };

  return {
    tracks, trackById, artists, albums, playlists, playlistTracks, likedTracks, localTracks,
    user: userRef, home, playlistDetails, albumDetails, artistDetails, profile
  };
}

export function makeSearchItems(fx: Fixtures, query: string, filter: string): SearchItem[] {
  const q = query.trim().toLowerCase();
  const tracks = fx.tracks.filter((t) => t.name.toLowerCase().includes(q) || t.artists.some((a) => a.name.toLowerCase().includes(q)) || t.album.name.toLowerCase().includes(q));
  const albums = fx.albums.filter((a) => a.name.toLowerCase().includes(q) || a.artists.some((x) => x.name.toLowerCase().includes(q)));
  const artists = fx.artists.filter((a) => a.name.toLowerCase().includes(q));
  const playlists = fx.playlists.filter((p) => p.name.toLowerCase().includes(q) || (p.description || '').toLowerCase().includes(q));
  const users = [fx.profile].filter((u) => u.name.toLowerCase().includes(q) || u.id.toLowerCase().includes(q));
  const mapTrack = (t: Track): SearchItem => ({ id: t.id, uri: t.uri, type: 'track', title: t.name, subtitle: `${t.artists.map((a) => a.name).join(', ')} • ${t.album.name}`, cover: t.cover, round: false, durationMs: t.durationMs, explicit: t.explicit, meta: 'Song', track: t });
  const mapArtist = (a: Artist): SearchItem => ({ id: a.id, uri: a.uri, type: 'artist', title: a.name, subtitle: 'Artist', cover: a.avatar, round: true });
  const mapAlbum = (a: Album): SearchItem => ({ id: a.id, uri: a.uri, type: 'album', title: a.name, subtitle: `${a.year} • ${a.artists.map((x) => x.name).join(', ')}`, cover: a.cover, round: false, meta: a.albumType });
  const mapPlaylist = (p: Playlist): SearchItem => ({ id: p.id, uri: p.uri, type: 'playlist', title: p.name, subtitle: `Playlist • ${p.owner.name}`, cover: p.cover, round: false, meta: `${p.trackCount} tracks` });
  const mapUser = (u: User): SearchItem => ({ id: u.id, uri: u.uri, type: 'user', title: u.name, subtitle: 'Profile', cover: u.avatar, round: true });
  let out: SearchItem[];
  if (filter === 'songs') out = tracks.slice(0, 60).map(mapTrack);
  else if (filter === 'artists') out = artists.map(mapArtist);
  else if (filter === 'albums') out = albums.map(mapAlbum);
  else if (filter === 'playlists') out = playlists.map(mapPlaylist);
  else if (filter === 'users') out = users.map(mapUser);
  else {
    out = [
      ...tracks.slice(0, 8).map(mapTrack),
      ...artists.slice(0, 4).map(mapArtist),
      ...albums.slice(0, 4).map(mapAlbum),
      ...playlists.slice(0, 4).map(mapPlaylist),
      ...users.map(mapUser)
    ];
  }
  return out;
}
