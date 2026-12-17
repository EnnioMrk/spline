import type {
  Album,
  AlbumDetails,
  Artist,
  ArtistDetails,
  ArtistRef,
  HomeData,
  LibraryData,
  LyricLine,
  Lyrics,
  PlaybackState,
  Playlist,
  PlaylistDetails,
  QueueItem,
  QueueState,
  SearchItem,
  SearchResultSet,
  Track,
  User
} from './types';

export const UNKNOWN_COVER = 'data:image/svg+xml;utf8,%3Csvg xmlns=%22http://www.w3.org/2000/svg%22 width=%22400%22 height=%22400%22%3E%3Crect width=%22400%22 height=%22400%22 fill=%22%23222%22/%3E%3Cpath d=%22M150 270V150l110-26v108%22 fill=%22none%22 stroke=%22%23666%22 stroke-width=%2212%22 stroke-linejoin=%22round%22/%3E%3Ccircle cx=%22140%22 cy=%22272%22 r=%2220%22 fill=%22%23666%22/%3E%3Ccircle cx=%22250%22 cy=%22244%22 r=%2220%22 fill=%22%23666%22/%3E%3C/svg%3E';

export function isPlaceholderCover(cover?: string | null): boolean {
  if (!cover) return true;
  const value = cover.trim();
  if (!value) return true;
  if (value === UNKNOWN_COVER) return true;
  if (value.startsWith('data:image/svg+xml')) return true;
  return false;
}

export function pickBackdropCover(...covers: Array<string | null | undefined>): string {
  for (const cover of covers) {
    if (cover && !isPlaceholderCover(cover)) return cover;
  }
  return '';
}

export function str(...values: any[]): string {
  for (const v of values) {
    if (typeof v === 'string' && v.length) return v;
    if (typeof v === 'number' && Number.isFinite(v)) return String(v);
  }
  return '';
}

export function num(...values: any[]): number {
  for (const v of values) {
    if (typeof v === 'number' && Number.isFinite(v)) return v;
    if (typeof v === 'string' && v.trim() && Number.isFinite(Number(v))) return Number(v);
  }
  return 0;
}

export function idFromUri(uri: string): string {
  if (!uri) return '';
  const parts = uri.split(':');
  return parts[parts.length - 1] || uri;
}

export function uriFor(type: string, id: string): string {
  return id.startsWith('spotify:') ? id : `spotify:${type}:${id}`;
}

function collectImageSources(input: any, out: Array<{ url: string; width: number }>, depth = 0): void {
  if (input == null || depth > 8) return;
  if (typeof input === 'string') {
    if (input) out.push({ url: input, width: 0 });
    return;
  }
  if (Array.isArray(input)) {
    for (const entry of input) collectImageSources(entry, out, depth + 1);
    return;
  }
  if (typeof input !== 'object') return;
  const direct = typeof input.url === 'string' ? input.url : typeof input.src === 'string' ? input.src : '';
  if (direct) {
    out.push({ url: direct, width: num(input.width, input.height, 0) });
    return;
  }
  for (const key of ['sources', 'images', 'items', 'coverArt', 'album']) {
    if (input[key] != null) collectImageSources(input[key], out, depth + 1);
  }
}

export function imageSources(input: any): Array<{ url: string; width: number }> {
  const sources: Array<{ url: string; width: number }> = [];
  collectImageSources(input, sources);
  return sources.filter((source) => Boolean(source.url));
}

export function bestImageSource(input: any, size = 400): { url: string; width: number } | null {
  const sources = imageSources(input);
  if (!sources.length) return null;
  const sorted = sources.slice().sort((a, b) => a.width - b.width);
  return sorted.find((source) => source.width >= size) || sorted[sorted.length - 1] || null;
}

export function maxImageWidth(input: any): number {
  const sources = imageSources(input);
  if (!sources.length) return 0;
  return sources.reduce((max, source) => Math.max(max, source.width || 0), 0);
}

export function imageUrl(input: any, size = 400): string {
  return bestImageSource(input, size)?.url || '';
}

export function normalizeArtistRef(raw: any): ArtistRef {
  const uri = str(raw?.uri, raw?.id ? uriFor('artist', raw.id) : '');
  return {
    id: str(raw?.id, idFromUri(uri)),
    uri,
    name: str(raw?.name, raw?.profile?.name, 'Unknown Artist'),
    avatar: imageUrl([raw?.avatar, raw?.images, raw?.profile?.image, raw?.profile?.avatar, raw?.imageUrl], 200) || undefined
  };
}

export function normalizeTrack(raw: any): Track {
  const uri = str(raw?.uri, raw?.id ? uriFor('track', raw.id) : '');
  const albumRaw = raw?.album || raw?.albumOfTrack || {};
  const images = [
    raw?.cover,
    raw?.images,
    raw?.coverArt,
    raw?.album?.cover,
    raw?.album?.images,
    raw?.album?.coverArt,
    albumRaw?.cover,
    albumRaw?.images,
    albumRaw?.coverArt,
    raw?.albumOfTrack?.images,
    raw?.albumOfTrack?.coverArtAssociation,
    raw?.albumOfTrack?.coverArt
  ];
  const cover = imageUrl(images, 640) || UNKNOWN_COVER;
  const artistsRaw = Array.isArray(raw?.artists)
    ? raw.artists
    : Array.isArray(raw?.artists?.items)
      ? raw.artists.items
      : Array.isArray(raw?.firstArtist?.items)
        ? raw.firstArtist.items
        : Array.isArray(raw?.track?.artists)
          ? raw.track.artists
          : Array.isArray(raw?.contributors)
            ? raw.contributors
            : [];
  let artists = artistsRaw.map((artist: any) => normalizeArtistRef(artist?.data ?? artist));
  if (!artists.length && raw?.artist) artists = [normalizeArtistRef(raw.artist)];
  if (!artists.length && Array.isArray(raw?.artists?.items)) artists = raw.artists.items.map((a: any) => normalizeArtistRef(a?.data ?? a));
  if (!artists.length) artists = [{ id: '', uri: '', name: 'Unknown Artist' }];
  const isLocal = Boolean(raw?.isLocal || uri.startsWith('spotify:local:'));
  const duration = raw?.duration ?? raw?.durationMs ?? raw?.track?.duration ?? raw?.trackDuration;
  let durationMs = 0;
  if (typeof duration === 'object' && duration) {
    durationMs = num(duration.totalMilliseconds, duration.milliseconds, duration.ms, duration.total_ms, raw?.duration_ms, raw?.durationMs, 0);
  } else {
    durationMs = num(duration, raw?.duration_ms, raw?.durationMs, 0);
    if (typeof duration === 'number' && duration > 0 && duration < 12000) durationMs *= 1000;
  }
  return {
    id: str(raw?.id, idFromUri(uri)),
    uri,
    name: str(raw?.name, raw?.title, 'Untitled'),
    artists,
    album: {
      id: str(albumRaw?.id, idFromUri(str(albumRaw?.uri, ''))),
      uri: str(albumRaw?.uri, albumRaw?.id ? uriFor('album', albumRaw.id) : ''),
      name: str(albumRaw?.name, raw?.albumName, isLocal ? 'Local files' : 'Unknown Album'),
      cover
    },
    cover,
    durationMs: Math.max(0, Math.round(durationMs)),
    explicit: Boolean(raw?.explicit ?? (raw?.contentRating?.label === 'EXPLICIT' || raw?.isExplicit)),
    isLocal,
    isPlayable: raw?.isPlayable !== false && raw?.playable !== false && raw?.isPlayable !== false,
    addedAt: raw?.addedAt ? num(raw.addedAt) : undefined,
    popularity: raw?.popularity != null ? num(raw.popularity) : undefined,
    isLiked: raw?.isLiked
  };
}

export function normalizeArtist(raw: any): Artist {
  const uri = str(raw?.uri, raw?.id ? uriFor('artist', raw.id) : '');
  const avatar = imageUrl([raw?.avatar, raw?.images, raw?.visuals?.headerImage, raw?.visuals?.avatarImage], 640) || UNKNOWN_COVER;
  const stats = raw?.stats || {};
  const genreRaw = raw?.genres?.items ?? raw?.genres;
  const genres = Array.isArray(genreRaw)
    ? genreRaw.map((genre: any) => typeof genre === 'string' ? genre : str(genre?.name, genre?.label, '')).filter(Boolean)
    : undefined;
  return {
    id: str(raw?.id, idFromUri(uri)),
    uri,
    name: str(raw?.name, raw?.profile?.name, 'Unknown Artist'),
    avatar,
    cover: imageUrl([raw?.cover, raw?.images, raw?.visuals?.headerImage], 1200) || avatar,
    followers: raw?.followers != null ? num(raw.followers) : stats.followers != null ? num(stats.followers) : undefined,
    monthlyListeners: raw?.monthlyListeners != null ? num(raw.monthlyListeners) : stats.monthlyListeners != null ? num(stats.monthlyListeners) : undefined,
    bio: raw?.bio ?? raw?.profile?.biography?.text ?? raw?.profile?.biography ?? raw?.profile?.bio?.text ?? raw?.biography,
    genres: genres?.length ? genres : undefined
  };
}

export function normalizeAlbum(raw: any, artistFallback?: any): Album {
  const uri = str(raw?.uri, raw?.id ? uriFor('album', raw.id) : '');
  const albumTypeRaw = str(raw?.albumType, raw?.album_type, raw?.type, raw?.__typename, 'album').toLowerCase();
  const albumType = albumTypeRaw.includes('single') ? 'single' : albumTypeRaw.includes('ep') ? 'ep' : albumTypeRaw.includes('compilation') ? 'compilation' : 'album';
  const artistsRaw = Array.isArray(raw?.artists)
    ? raw.artists
    : Array.isArray(raw?.artists?.items)
      ? raw.artists.items
      : Array.isArray(raw?.contributors)
        ? raw.contributors
        : [];
  let artists = artistsRaw.map((artist: any) => normalizeArtistRef(artist?.data ?? artist));
  if (!artists.length && raw?.artist) artists = [normalizeArtistRef(raw.artist)];
  if (!artists.length && artistFallback) artists = [normalizeArtistRef(artistFallback)];
  const date = str(
    raw?.releaseDate?.isoString,
    raw?.releaseDate?.year ? `${raw.releaseDate.year}-01-01` : '',
    raw?.date?.isoString,
    raw?.date?.year ? `${raw.date.year}-01-01` : '',
    raw?.releaseDate,
    raw?.release_date,
    raw?.year,
    ''
  );
  const year = num(str(date).slice(0, 4), raw?.year, raw?.date?.year, 0);
  const tracks = raw?.tracks?.items ?? raw?.tracks ?? [];
  return {
    id: str(raw?.id, idFromUri(uri)),
    uri,
    name: str(raw?.name, 'Untitled Album'),
    artists,
    cover: imageUrl([raw?.cover, raw?.coverArt, raw?.images], 600) || UNKNOWN_COVER,
    year,
    releaseDate: date || undefined,
    albumType,
    trackCount: num(raw?.trackCount, raw?.total_tracks, raw?.tracks?.totalCount, raw?.tracks?.total, Array.isArray(tracks) ? tracks.length : 0),
    durationMs: raw?.durationMs != null ? num(raw.durationMs) : raw?.duration?.totalMilliseconds != null ? num(raw.duration.totalMilliseconds) : undefined,
    isLiked: Boolean(raw?.isLiked ?? raw?.saved)
  };
}

export function normalizePlaylist(raw: any): Playlist {
  const uri = str(raw?.uri, raw?.id ? uriFor('playlist', raw.id) : '');
  const ownerRaw = raw?.owner ?? raw?.ownerV2?.data ?? {};
  const images = [raw?.cover, raw?.coverArt, raw?.images];
  return {
    id: str(raw?.id, idFromUri(uri)),
    uri,
    name: str(raw?.name, 'Untitled Playlist'),
    description: raw?.description ?? raw?.descriptionHTML?.replace?.(/<[^>]+>/g, '') ?? undefined,
    owner: {
      id: str(ownerRaw?.id, ownerRaw?.username, idFromUri(str(ownerRaw?.uri, ''))),
      uri: str(ownerRaw?.uri, ''),
      name: str(ownerRaw?.name, ownerRaw?.displayName, ownerRaw?.display_name, ownerRaw?.profile?.name, ownerRaw?.username, 'Spotify'),
      avatar: imageUrl([ownerRaw?.avatar, ownerRaw?.image, ownerRaw?.images, ownerRaw?.profile?.image], 100)
    },
    cover: imageUrl(images, 600) || UNKNOWN_COVER,
    trackCount: num(raw?.trackCount, raw?.totalLength, raw?.tracks?.totalCount, raw?.tracks?.total, raw?.tracks?.items?.length, raw?.contents?.totalLength, raw?.contents?.items?.length, 0),
    durationMs: raw?.durationMs != null ? num(raw.durationMs) : undefined,
    isOwned: Boolean(raw?.isOwned ?? (raw?.owner?.username === 'me')),
    isPublic: raw?.isPublic,
    isExternal: Boolean(raw?.isExternal ?? (!raw?.isOwned && raw?.owner?.id && raw?.owner?.id !== 'me')),
    isLiked: Boolean(raw?.isLiked),
    isLocalFiles: Boolean(raw?.isLocalFiles)
  };
}

export function normalizeUser(raw: any): User {
  const uri = str(raw?.uri, raw?.id ? uriFor('user', raw.id) : raw?.username ? uriFor('user', raw.username) : '');
  const followersRaw = raw?.followers;
  const followers = typeof followersRaw === 'number'
    ? followersRaw
    : followersRaw && typeof followersRaw === 'object' && followersRaw.total != null
      ? num(followersRaw.total)
      : undefined;
  return {
    id: str(raw?.id, raw?.username, idFromUri(uri)),
    uri,
    name: str(raw?.name, raw?.displayName, raw?.display_name, raw?.profile?.name, raw?.username, 'Listener'),
    avatar: imageUrl([raw?.avatar, raw?.images, raw?.imageUrl, raw?.profile?.image, raw?.profile?.avatar], 400) || UNKNOWN_COVER,
    bio: raw?.bio ?? raw?.profile?.biography ?? raw?.profile?.bio?.text,
    followers,
    product: raw?.product ?? raw?.productState?.product,
    topArtists: Array.isArray(raw?.topArtists) ? raw.topArtists.map(normalizeArtist) : undefined,
    topTracks: Array.isArray(raw?.topTracks) ? raw.topTracks.map(normalizeTrack) : undefined
  };
}

export function normalizeSearchItem(raw: any, fallbackType?: string): SearchItem | null {
  const kind = str(raw?.type, raw?.__typename, fallbackType, '').toLowerCase();
  const isArtist = kind.includes('artist');
  const isAlbum = kind.includes('album');
  const isPlaylist = kind.includes('playlist');
  const isUser = kind.includes('user') || kind.includes('profile');
  const isTrack = !isArtist && !isAlbum && !isPlaylist && !isUser;
  const uri = str(raw?.uri, raw?.id ? uriFor(isArtist ? 'artist' : isAlbum ? 'album' : isPlaylist ? 'playlist' : isUser ? 'user' : 'track', raw.id) : '');
  let item: SearchItem;
  if (isArtist) {
    const a = normalizeArtist(raw);
    item = { id: a.id, uri: a.uri, type: 'artist', title: a.name, subtitle: 'Artist', cover: a.avatar, round: true };
  } else if (isAlbum) {
    const a = normalizeAlbum(raw);
    item = { id: a.id, uri: a.uri, type: 'album', title: a.name, subtitle: `${a.year ? `${a.year} • ` : ''}${a.artists.map((x) => x.name).join(', ')}`, cover: a.cover, round: false, meta: a.albumType };
  } else if (isPlaylist) {
    const p = normalizePlaylist(raw);
    item = { id: p.id, uri: p.uri, type: 'playlist', title: p.name, subtitle: `Playlist • ${p.owner.name}`, cover: p.cover, round: false, meta: `${p.trackCount} tracks` };
  } else if (isUser) {
    const u = normalizeUser(raw);
    item = { id: u.id, uri: u.uri, type: 'user', title: u.name, subtitle: 'Profile', cover: u.avatar, round: true };
  } else {
    const t = normalizeTrack(raw);
    item = {
      id: t.id,
      uri: t.uri,
      type: 'track',
      title: t.name,
      subtitle: `${t.artists.map((x) => x.name).join(', ')}${t.album?.name ? ` • ${t.album.name}` : ''}`,
      cover: t.cover,
      round: false,
      durationMs: t.durationMs,
      explicit: t.explicit,
      meta: 'Song',
      track: t
    };
  }
  return item;
}

export function normalizeLyrics(raw: any): Lyrics {
  if (!raw) return { type: 'none', lines: [] };
  const status = str(raw?.type, raw?.lyrics?.syncType, raw?.syncType, '').toLowerCase();
  if (status === 'instrumental' || raw?.instrumental) return { type: 'instrumental', lines: [] };
  if (raw?.error || status === 'error') return { type: 'error', lines: [], message: str(raw?.message, 'Lyrics could not load.') };
  const linesRaw = raw?.lines ?? raw?.lyrics?.lines ?? [];
  if (!Array.isArray(linesRaw) || !linesRaw.length) {
    if (raw?.text) {
      return {
        type: 'line',
        provider: raw?.provider,
        lines: String(raw.text).split('\n').filter((l) => l.trim()).map((text, i, arr) => ({
          startMs: i * 4000,
          endMs: (i + 1) * 4000,
          text
        }))
      };
    }
    return { type: 'none', lines: [], provider: raw?.provider };
  }
  const lines: LyricLine[] = linesRaw.map((l: any) => {
    const startMs = num(l.start, l.startMs, l.time, l.startTimeMs, 0) * (num(l.start) > 0 && num(l.start) < 3600000 && !l.startMs ? 1 : 1);
    const endMs = num(l.end, l.endMs, l.endTimeMs, startMs + 5000);
    const wordsRaw = l.words ?? l.syllables ?? l.wordTimings;
    return {
      startMs: Math.max(0, startMs),
      endMs: endMs > startMs ? endMs : startMs + 5000,
      text: str(l.text, l.content, ''),
      words: Array.isArray(wordsRaw)
        ? wordsRaw.map((w: any) => ({ startMs: num(w.start, w.startMs, 0), endMs: num(w.end, w.endMs, 0), text: str(w.text, w.word, '') }))
        : undefined
    };
  });
  const hasWords = lines.some((l) => l.words && l.words.length > 0);
  return { type: hasWords ? 'word' : 'line', lines, provider: raw?.provider };
}

export function normalizePlaybackState(raw: any): PlaybackState {
  const data = raw?.data ?? raw ?? {};
  const item = raw?.item ?? data?.item ?? data?.track ?? null;
  const track = item ? normalizeTrack(item) : null;
  const durationMs = num(raw?.durationMs, data?.duration, raw?.duration, track?.durationMs, 0);
  return {
    track,
    paused: raw?.paused ?? data?.paused ?? true,
    loading: Boolean(raw?.loading ?? false),
    buffering: Boolean(raw?.buffering ?? false),
    progressMs: num(raw?.progressMs, 0),
    durationMs,
    volume: Math.max(0, Math.min(1, num(raw?.volume, 1))),
    muted: Boolean(raw?.muted ?? false),
    shuffle: Boolean(raw?.shuffle ?? data?.shuffle ?? false),
    repeat: (raw?.repeat ?? data?.repeat ?? 'off') as PlaybackState['repeat'],
    context: raw?.context ?? null
  };
}

function normalizeQueueTrack(entry: any): Track {
  const raw = entry?.contextTrack ? entry.contextTrack : entry?.track ? entry.track : entry;
  const md = raw?.metadata;
  if (md && (md.title || md.name || md.artist_name)) {
    const uri = str(raw?.uri, md.uri, raw?.contextTrack?.uri, '');
    return normalizeTrack({
      uri,
      name: str(md.title, md.name, 'Untitled'),
      artists: [{ name: str(md.artist_name, md.artistName, md.artist, 'Unknown Artist'), uri: str(md.artist_uri, md.artistUri, '') }],
      album: { name: str(md.album_name, md.albumName, ''), images: [{ url: str(md.image_url, md.image_xlarge_url, md.imageUrl, '') }] },
      cover: { url: str(md.image_url, md.image_xlarge_url, md.imageUrl, '') },
      duration: num(md.duration, md.duration_ms, 0),
      explicit: md.is_explicit === 'true' || md.is_explicit === true
    });
  }
  return normalizeTrack(entry?.track ?? entry ?? {});
}

export function normalizeQueue(raw: any): QueueState {
  const toItem = (entry: any, index: number): QueueItem => {
    const t = normalizeQueueTrack(entry);
    return { queueId: str(entry?.queueId, `${t.uri}#${index}`), track: t };
  };
  const nextRaw = raw?.next ?? raw?.nextTracks ?? [];
  const prevRaw = raw?.previous ?? raw?.prevTracks ?? [];
  const curRaw = raw?.current ?? raw?.track;
  return {
    current: curRaw ? toItem(curRaw, -1) : null,
    previous: Array.isArray(prevRaw) ? prevRaw.map(toItem) : [],
    next: Array.isArray(nextRaw) ? nextRaw.map(toItem) : [],
    contextName: str(raw?.contextName, raw?.context?.name, ''),
    contextUri: str(raw?.contextUri, raw?.context?.uri, ''),
    loading: Boolean(raw?.loading ?? false),
    canReorder: Boolean(raw?.canReorder ?? false),
    canUndoRemove: Boolean(raw?.canUndoRemove ?? false)
  };
}

export function normalizeLibrary(raw: any): LibraryData {
  return {
    liked: normalizePlaylist(raw?.liked ?? { name: 'Liked Songs', id: 'liked', uri: 'spotify:collection:tracks', trackCount: raw?.likedCount ?? 0, isLocalFiles: false }),
    playlists: (raw?.playlists ?? []).map(normalizePlaylist),
    albums: (raw?.albums ?? []).map((a: any) => normalizeAlbum(a)),
    artists: (raw?.artists ?? []).map(normalizeArtist),
    localFiles: Array.isArray(raw?.localFiles) ? raw.localFiles.map(normalizeTrack) : null
  };
}

export function normalizeHome(raw: any): HomeData {
  return {
    mixes: (raw?.mixes ?? []).map(normalizePlaylist),
    shelves: (raw?.shelves ?? []).map((s: any) => ({
      id: str(s.id, s.title),
      title: str(s.title, ''),
      items: (s.items ?? []).map((it: any) => normalizeSearchItem(it, s.type)).filter(Boolean) as SearchItem[]
    })).filter((s: any) => s.title && s.items.length > 0),
    sourceChoices: (raw?.sourceChoices ?? []).map((s: any) => ({ id: str(s.id), label: str(s.label) })),
    blendTitle: raw?.blendTitle,
    blendSubtitle: raw?.blendSubtitle,
    hintSeen: Boolean(raw?.hintSeen)
  };
}

export function normalizePlaylistDetails(raw: any): PlaylistDetails {
  const playlist = normalizePlaylist(raw?.playlist ?? raw);
  const tracks = (raw?.tracks ?? raw?.playlist?.tracks ?? []).map(normalizeTrack);
  return { ...playlist, trackList: tracks, trackCount: tracks.length || playlist.trackCount, editable: Boolean(raw?.editable ?? playlist.isOwned) };
}

export function normalizeAlbumDetails(raw: any): AlbumDetails {
  const album = normalizeAlbum(raw?.album ?? raw, raw?.album?.artist);
  const tracks = (raw?.tracks ?? raw?.album?.tracks ?? []).map(normalizeTrack);
  const discs = raw?.discs ? raw.discs.map((d: any, i: number) => ({ title: str(d.title, `Disc ${i + 1}`), tracks: (d.tracks ?? []).map(normalizeTrack) })) : undefined;
  return { ...album, trackList: tracks, trackCount: tracks.length || album.trackCount, discs };
}

export function normalizeArtistDetails(raw: any): ArtistDetails {
  const artist = normalizeArtist(raw?.artist ?? raw);
  return {
    ...artist,
    popularTracks: (raw?.popularTracks ?? raw?.popular ?? []).map(normalizeTrack),
    albums: (raw?.albums ?? []).map((a: any) => normalizeAlbum(a, artist)),
    singles: (raw?.singles ?? []).map((a: any) => normalizeAlbum(a, artist)),
    latestRelease: raw?.latestRelease ? normalizeAlbum(raw.latestRelease, artist) : undefined
  };
}

export function normalizeSearchSet(raw: any): SearchResultSet {
  if (Array.isArray(raw)) return { items: raw.map((r) => normalizeSearchItem(r)).filter(Boolean) as SearchItem[] };
  const itemsRaw = raw?.items ?? raw?.results ?? [];
  return {
    items: itemsRaw.map((r: any) => normalizeSearchItem(r)).filter(Boolean) as SearchItem[],
    partialWarning: raw?.partialWarning,
    source: raw?.source
  };
}

export function formatDuration(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return '0:00';
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export function formatCount(n?: number): string {
  if (n == null || !Number.isFinite(n)) return '';
  return new Intl.NumberFormat('en', { notation: n >= 10000 ? 'compact' : 'standard', maximumFractionDigits: 1 }).format(n);
}
