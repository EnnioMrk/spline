import type { HomeAdapter } from '../model/adapter';
import type { HomeData, Playlist, SearchItem, Shelf, Track } from '../model/types';
import { bestImageSource, maxImageWidth, normalizeAlbum, normalizeArtist, normalizePlaylist, normalizeTrack } from '../model/normalize';
import { cosmosGet, spicetify } from './fetch';
import { canPlayUri, playUri as hostPlayUri } from './compat';
import { collectLibraryItems, extractList, isRecord, mapSafe, toErrorMessage, unwrapEntity } from './raw';
import { discoverOperationHashes, fetchSpotifyJson, graphQLDefinition, graphQLRequest, sha256HashOf } from './internal';

function uniqueBy<T>(list: T[], key: (item: T) => string): T[] {
  const seen = new Set<string>();
  const out: T[] = [];
  for (const item of list) {
    const k = key(item);
    if (!k || seen.has(k)) continue;
    seen.add(k);
    out.push(item);
  }
  return out;
}

function normalizePlaylists(value: any): Playlist[] {
  const entries = collectLibraryItems(value);
  const out = mapSafe(entries, (rawEntry: any) => {
    if (!isRecord(rawEntry)) return null;
    const raw = unwrapEntity(rawEntry);
    if (!isRecord(raw)) return null;
    const uri = String(raw.uri || '');
    const type = String(raw.type || raw.__typename || '').toLowerCase();
    if (type === 'folder' || uri.includes(':folder:')) return null;
    if (type && !type.includes('playlist') && !type.includes('collection') && !uri.includes(':playlist:')) return null;
    if (uri === 'spotify:collection:tracks') return null;
    if (!raw.id && !raw.uri && !raw.name) return null;
    const playlist = normalizePlaylist({
      ...raw,
      trackCount: raw.trackCount ?? raw.totalLength ?? raw.tracks?.totalCount ?? raw.tracks?.total ?? raw.contents?.totalLength
    });
    if (!playlist.id && !playlist.uri) return null;
    if (!playlist.uri.startsWith('spotify:playlist:') && !playlist.uri.startsWith('spotify:user:')) return null;
    return playlist;
  });
  return uniqueBy(out, (playlist) => playlist.id || playlist.uri);
}

interface TrackWithCover {
  track: Track;
  coverWidth: number;
}

function uniqueBestCover<T extends { coverWidth: number }>(list: T[], key: (item: T) => string): T[] {
  const out: T[] = [];
  const indexByKey = new Map<string, number>();
  for (const item of list) {
    const k = key(item);
    if (!k) continue;
    const existing = indexByKey.get(k);
    if (existing == null) {
      indexByKey.set(k, out.length);
      out.push(item);
    } else if (item.coverWidth > out[existing].coverWidth) {
      out[existing] = item;
    }
  }
  return out;
}

function normalizeTrackEntries(value: any): TrackWithCover[] {
  const entries = extractList(value, ['items', 'results', 'entries', 'data', 'tracks']);
  const out = mapSafe(entries, (entry: any) => {
    const entity = unwrapEntity(entry);
    if (!isRecord(entity)) return null;
    const raw = unwrapEntity(entity?.track ?? entity);
    if (!isRecord(raw)) return null;
    if (!raw.uri && !raw.id) return null;
    const contributors = raw.contributors ?? raw.artists?.items ?? raw.artists;
    const albumRaw = raw.album ?? raw.albumOfTrack ?? raw.parent;
    const cover = [
      raw.cover,
      raw.images,
      raw.coverArt,
      raw.album?.cover,
      raw.album?.images,
      raw.album?.coverArt,
      raw.albumOfTrack?.images,
      raw.albumOfTrack?.coverArt,
      raw.albumOfTrack?.coverArtAssociation,
      isRecord(albumRaw) ? [albumRaw.cover, albumRaw.images, albumRaw.coverArt] : undefined
    ];
    const track = normalizeTrack({
      ...raw,
      artists: raw.artists ?? (Array.isArray(contributors) ? contributors : undefined),
      artist: raw.artist,
      album: raw.album ?? (isRecord(albumRaw)
        ? {
          id: albumRaw.id,
          uri: albumRaw.uri,
          name: albumRaw.name,
          images: [albumRaw.cover, albumRaw.images, albumRaw.coverArt]
        }
        : undefined),
      cover,
      duration: raw.duration ?? raw.durationMs ?? raw.duration_ms
    });
    if (!track.uri && !track.id) return null;
    return { track, coverWidth: maxImageWidth(cover) };
  });
  return uniqueBestCover(out, (entry) => entry.track.uri || entry.track.id);
}

function normalizeTracks(value: any): Track[] {
  return normalizeTrackEntries(value).map((entry) => entry.track);
}

function findTrackNode(payload: any): any {
  if (!isRecord(payload)) return null;
  const candidates = [
    payload?.data?.trackUnion,
    payload?.trackUnion,
    payload?.data?.track,
    payload?.track,
    payload?.data?.trackDetails,
    payload?.trackDetails,
    payload?.result,
    payload?.data,
    payload
  ];
  for (const candidate of candidates) {
    if (!isRecord(candidate)) continue;
    if (candidate.albumOfTrack || candidate.album || candidate.coverArt || candidate.images || String(candidate.uri || '').includes(':track:')) {
      return candidate;
    }
  }
  return null;
}

function highResCoverFromTrackPayload(payload: any): string {
  const node = findTrackNode(payload);
  if (!node) return '';
  const sources = [
    node.coverArt,
    node.images,
    node.cover,
    node.albumOfTrack?.coverArt,
    node.albumOfTrack?.images,
    node.albumOfTrack?.cover,
    node.album?.coverArt,
    node.album?.images,
    node.album?.cover
  ];
  const best = bestImageSource(sources, 640);
  if (!best?.url) return '';
  if (best.width > 0 && best.width < 640) return '';
  return best.url;
}

const TRACK_COVER_OPERATIONS = ['getTrack', 'queryTrack', 'getTrackDetails', 'track'];
const TRACK_COVER_BUNDLES = ['/xpui-routes-track.js', '/xpui-routes-album.js', '/xpui-routes-search.js'];

function createCoverResolver() {
  const cache = new Map<string, string>();
  const inFlight = new Map<string, Promise<string>>();

  const tryPlatformTrack = async (sp: any, uri: string): Promise<string> => {
    const apis = [sp?.Platform?.MetadataAPI, sp?.Platform?.TrackAPI, sp?.Platform?.TrackMetadataAPI].filter(Boolean);
    if (!apis.length) return '';
    const id = uri.split(':').pop() || uri;
    for (const api of apis) {
      for (const method of ['getTrack', 'getTrackMetadata', 'getTrackDetails', 'getMetadata', 'get']) {
        const fn = api[method];
        if (typeof fn !== 'function') continue;
        for (const args of [[uri], [id], [{ uri }]]) {
          try {
            const response = await fn.apply(api, args);
            const cover = highResCoverFromTrackPayload(response);
            if (cover) return cover;
          } catch {
            // Try the next method signature.
          }
        }
      }
    }
    return '';
  };

  const tryGraphQLTrack = async (sp: any, uri: string): Promise<string> => {
    const request = graphQLRequest(sp);
    if (!request) return '';
    const definitions = sp?.GraphQL?.Definitions || {};
    const variableSets = [{ uri }, { uri, locale: '' }, { uri, includePrerelease: false }];
    for (const name of TRACK_COVER_OPERATIONS) {
      const definition = definitions[name] || graphQLDefinition(sp, name, sha256HashOf(definitions[name]));
      if (!definition) continue;
      for (const variables of variableSets) {
        try {
          const response = await request(definition, variables);
          const cover = highResCoverFromTrackPayload(response);
          if (cover) return cover;
        } catch {
          // Try the next variable set or operation.
        }
      }
    }
    return '';
  };

  const tryPathfinderTrack = async (sp: any, uri: string): Promise<string> => {
    const definitions = sp?.GraphQL?.Definitions || {};
    const discovered = await discoverOperationHashes(TRACK_COVER_BUNDLES, /track/i);
    const hashes: Record<string, string> = { ...discovered };
    for (const [name, definition] of Object.entries(definitions)) {
      const hash = sha256HashOf(definition);
      if (hash) hashes[name] = hash;
    }
    const names = [...new Set([...TRACK_COVER_OPERATIONS, ...Object.keys(hashes)])].filter((name) => /track/i.test(name) || TRACK_COVER_OPERATIONS.includes(name));
    for (const name of names) {
      const hash = hashes[name];
      if (!hash) continue;
      for (const variables of [{ uri }, { uri, locale: '' }]) {
        const url = 'https://api-partner.spotify.com/pathfinder/v1/query'
          + `?operationName=${encodeURIComponent(name)}`
          + `&variables=${encodeURIComponent(JSON.stringify(variables))}`
          + `&extensions=${encodeURIComponent(JSON.stringify({ persistedQuery: { version: 1, sha256Hash: hash } }))}`;
        try {
          const response = await fetchSpotifyJson(url);
          const cover = highResCoverFromTrackPayload(response);
          if (cover) return cover;
        } catch {
          // Try the next variable set or operation.
        }
      }
    }
    return '';
  };

  const resolveOne = (uri: string): Promise<string> => {
    if (!uri) return Promise.resolve('');
    if (cache.has(uri)) return Promise.resolve(cache.get(uri) || '');
    const pending = inFlight.get(uri);
    if (pending) return pending;
    const promise = (async () => {
      const sp = spicetify();
      const cover = (await tryPlatformTrack(sp, uri).catch(() => ''))
        || (await tryGraphQLTrack(sp, uri).catch(() => ''))
        || (await tryPathfinderTrack(sp, uri).catch(() => ''));
      cache.set(uri, cover);
      inFlight.delete(uri);
      return cover;
    })().catch(() => {
      inFlight.delete(uri);
      return '';
    });
    inFlight.set(uri, promise);
    return promise;
  };

  return {
    async resolveMany(uris: string[], concurrency = 4): Promise<Map<string, string>> {
      const unique = [...new Set(uris.filter(Boolean))];
      const results = new Map<string, string>();
      let cursor = 0;
      const worker = async () => {
        while (cursor < unique.length) {
          const uri = unique[cursor++];
          const cover = await resolveOne(uri);
          if (cover) results.set(uri, cover);
        }
      };
      await Promise.all(Array.from({ length: Math.min(concurrency, unique.length) }, () => worker()));
      return results;
    }
  };
}

function normalizeAlbums(value: any): any[] {
  const entries = collectLibraryItems(value);
  const out = mapSafe(entries, (entry: any) => {
    const entity = unwrapEntity(entry);
    if (!isRecord(entity)) return null;
    const raw = unwrapEntity(entity?.album ?? entity);
    if (!isRecord(raw)) return null;
    if (!raw.uri && !raw.id) return null;
    const album = normalizeAlbum({
      ...raw,
      cover: [raw.cover, raw.coverArt, raw.images],
      albumType: raw.album_type ?? raw.albumType,
      releaseDate: raw.release_date ?? raw.releaseDate,
      trackCount: raw.total_tracks ?? raw.tracks?.total ?? raw.tracks?.totalCount ?? raw.trackCount
    });
    return album.id || album.uri ? album : null;
  });
  return out;
}

function normalizeArtists(value: any): any[] {
  const entries = collectLibraryItems(value);
  const out = mapSafe(entries, (entry: any) => {
    const raw = unwrapEntity(entry);
    if (!isRecord(raw)) return null;
    if (!raw.uri && !raw.id) return null;
    const artist = normalizeArtist(raw);
    return artist.id || artist.uri ? artist : null;
  });
  return out;
}

async function platformRootlist(sp: any): Promise<any> {
  const api = sp?.Platform?.RootlistAPI;
  if (typeof api?.getContents !== 'function') return null;
  let lastError: any = null;
  for (const args of [{ flatten: true }, {}]) {
    try {
      return await api.getContents(args);
    } catch (error) {
      lastError = error;
    }
  }
  throw lastError;
}

async function platformLibraryContents(sp: any, filters: string[]): Promise<any> {
  const api = sp?.Platform?.LibraryAPI;
  if (typeof api?.getContents !== 'function') return null;
  let lastError: any = null;
  for (const args of [
    { filters, limit: 200, offset: 0, flattenTree: true },
    { filters, limit: 50, offset: 0 },
    { filters }
  ]) {
    try {
      return await api.getContents(args);
    } catch (error) {
      lastError = error;
    }
  }
  throw lastError;
}

async function platformLikedTracks(sp: any): Promise<any> {
  const api = sp?.Platform?.LibraryAPI;
  if (typeof api?.getTracks !== 'function') return null;
  let lastError: any = null;
  for (const args of [{ limit: 50, offset: 0 }, { limit: 50 }, {}]) {
    try {
      const result = await api.getTracks(args);
      if (result != null) return result;
    } catch (error) {
      lastError = error;
    }
  }
  if (lastError) throw lastError;
  return null;
}

async function platformRecents(sp: any): Promise<any> {
  const api = sp?.Platform?.RecentsAPI ?? sp?.Platform?.RecentlyPlayedAPI;
  if (!api) return null;
  let attempted = false;
  let lastError: any = null;
  for (const method of ['getContents', 'getRecentlyPlayed', 'getRecents']) {
    if (typeof api[method] !== 'function') continue;
    attempted = true;
    for (const args of [[], [{ limit: 24, offset: 0 }]]) {
      try {
        const result = await api[method](...args);
        if (result != null) return result;
      } catch (error) {
        lastError = error;
      }
    }
  }
  if (attempted && lastError) throw lastError;
  return null;
}

function firstTrackUri(value: any, depth = 0): string {
  if (!value || depth > 10) return '';
  if (Array.isArray(value)) {
    for (const entry of value) {
      const uri = firstTrackUri(entry, depth + 1);
      if (uri) return uri;
    }
    return '';
  }
  if (!isRecord(value)) return '';
  const direct = String(value.uri || '');
  if (direct.startsWith('spotify:track:')) return direct;
  const unwrapped = unwrapEntity(value);
  if (unwrapped && unwrapped !== value) {
    const uri = firstTrackUri(unwrapped, depth + 1);
    if (uri) return uri;
  }
  for (const key of ['track', 'tracks', 'contents', 'items', 'itemsV2', 'results', 'entries', 'data']) {
    if (value[key] != null) {
      const uri = firstTrackUri(value[key], depth + 1);
      if (uri) return uri;
    }
  }
  return '';
}

export function createHomeAdapter(): HomeAdapter {
  const coverResolver = createCoverResolver();
  return {
    async getHome(): Promise<HomeData> {
      const sp = spicetify();
      const [
        playlistsR,
        recentR,
        topTracksR,
        topArtistsR,
        albumsR,
        likedR,
        rootlistR,
        libPlaylistsR,
        libAlbumsR,
        libArtistsR,
        recentsR,
        likedPlatformR
      ] = await Promise.allSettled([
        cosmosGet<any>('https://api.spotify.com/v1/me/playlists?limit=50'),
        cosmosGet<any>('https://api.spotify.com/v1/me/player/recently-played?limit=24'),
        cosmosGet<any>('https://api.spotify.com/v1/me/top/tracks?limit=20&time_range=medium_term'),
        cosmosGet<any>('https://api.spotify.com/v1/me/top/artists?limit=12&time_range=long_term'),
        cosmosGet<any>('https://api.spotify.com/v1/me/albums?limit=20'),
        cosmosGet<any>('https://api.spotify.com/v1/me/tracks?limit=12'),
        platformRootlist(sp),
        platformLibraryContents(sp, ['2']),
        platformLibraryContents(sp, ['0']),
        platformLibraryContents(sp, ['1']),
        platformRecents(sp),
        platformLikedTracks(sp)
      ]);

      const fulfilledValue = (result: PromiseSettledResult<any>) =>
        result.status === 'fulfilled' ? result.value : null;

      const playlists = uniqueBy([
        ...normalizePlaylists(fulfilledValue(playlistsR)),
        ...normalizePlaylists(fulfilledValue(rootlistR)),
        ...normalizePlaylists(fulfilledValue(libPlaylistsR))
      ], (playlist) => playlist.id || playlist.uri);
      const mixes = playlists.filter((playlist) => /daily\s*mix/i.test(playlist.name)).slice(0, 8);

      const recentEntries = uniqueBestCover([
        ...normalizeTrackEntries(fulfilledValue(recentR)),
        ...normalizeTrackEntries(fulfilledValue(recentsR))
      ], (entry) => entry.track.uri || entry.track.id).slice(0, 12);
      const lowResUris = recentEntries
        .filter((entry) => entry.coverWidth < 640 && entry.track.uri)
        .map((entry) => entry.track.uri);
      const resolvedCovers = lowResUris.length ? await coverResolver.resolveMany(lowResUris) : new Map<string, string>();
      const recentTracks = recentEntries.map((entry) => {
        const better = resolvedCovers.get(entry.track.uri);
        if (!better) return entry.track;
        return { ...entry.track, cover: better, album: { ...entry.track.album, cover: better } };
      });
      const topTracks = normalizeTracks(fulfilledValue(topTracksR)).slice(0, 20);
      const likedTracks = uniqueBy([
        ...normalizeTracks(fulfilledValue(likedR)),
        ...normalizeTracks(fulfilledValue(likedPlatformR))
      ], (track) => track.uri || track.id);
      const albums = uniqueBy([
        ...normalizeAlbums(fulfilledValue(albumsR)),
        ...normalizeAlbums(fulfilledValue(libAlbumsR))
      ], (album) => album.id || album.uri);
      const topArtists = normalizeArtists(fulfilledValue(topArtistsR)).slice(0, 12);
      const followedArtists = normalizeArtists(fulfilledValue(libArtistsR)).slice(0, 12);
      const artists = topArtists.length ? topArtists : followedArtists;

      const shelves: Shelf[] = [];
      const toTrackItem = (t: Track): SearchItem => ({
        id: t.id, uri: t.uri, type: 'track', title: t.name,
        subtitle: `${t.artists.map((a) => a.name).join(', ')}${t.album?.name ? ` • ${t.album.name}` : ''}`,
        cover: t.cover, round: false, durationMs: t.durationMs, explicit: t.explicit, meta: 'Song', track: t
      });
      const toAlbumItem = (album: any): SearchItem => ({
        id: album.id, uri: album.uri, type: 'album', title: album.name,
        subtitle: `${album.year} • ${album.artists.map((x: any) => x.name).join(', ')}`,
        cover: album.cover, round: false, meta: album.albumType
      });
      const toArtistItem = (artist: any): SearchItem => ({
        id: artist.id, uri: artist.uri, type: 'artist', title: artist.name,
        subtitle: 'Artist', cover: artist.avatar, round: true
      });
      const toPlaylistItem = (playlist: Playlist): SearchItem => ({
        id: playlist.id, uri: playlist.uri, type: 'playlist', title: playlist.name,
        subtitle: `Playlist • ${playlist.owner.name}`, cover: playlist.cover, round: false, meta: `${playlist.trackCount} tracks`
      });

      if (recentTracks.length) shelves.push({ id: 'jump-back', title: 'Jump back in', items: recentTracks.slice(0, 12).map(toTrackItem) });
      if (topTracks.length) shelves.push({ id: 'most-listened', title: 'Most listened', items: topTracks.slice(0, 12).map(toTrackItem) });
      if (likedTracks.length) shelves.push({ id: 'liked-songs', title: 'Liked Songs', items: likedTracks.slice(0, 12).map(toTrackItem) });
      if (albums.length) shelves.push({ id: 'saved-albums', title: 'Saved albums', items: albums.slice(0, 12).map(toAlbumItem) });
      if (artists.length) shelves.push({ id: 'artists-you-like', title: 'Artists you like', items: artists.slice(0, 12).map(toArtistItem) });
      if (playlists.length) shelves.push({ id: 'your-playlists', title: 'Your playlists', items: playlists.slice(0, 12).map(toPlaylistItem) });

      const sourceChoices: { id: string; label: string }[] = [];
      for (const artist of artists.slice(0, 3)) {
        if (artist.id) sourceChoices.push({ id: `radio:artist:${artist.id}`, label: `${artist.name} blend` });
      }
      const likedTotal = Math.max(
        Number(fulfilledValue(likedR)?.total ?? 0) || 0,
        Number(fulfilledValue(likedPlatformR)?.totalLength ?? fulfilledValue(likedPlatformR)?.unfilteredTotalLength ?? fulfilledValue(likedPlatformR)?.total ?? 0) || 0,
        likedTracks.length
      );
      if (likedTotal > 0) sourceChoices.push({ id: 'radio:liked', label: 'Liked Songs blend' });
      if (!sourceChoices.length && playlists.length) {
        sourceChoices.push({ id: `radio:playlist:${playlists[0].id}`, label: `${playlists[0].name} blend` });
      }

      const hasContent = Boolean(mixes.length || shelves.length || sourceChoices.length);
      if (!hasContent) {
        const failed = [
          playlistsR, recentR, topTracksR, topArtistsR, albumsR, likedR,
          rootlistR, libPlaylistsR, libAlbumsR, libArtistsR, recentsR, likedPlatformR
        ].find((result) => result.status === 'rejected');
        if (failed && failed.status === 'rejected') {
          const reason = failed.reason;
          throw reason instanceof Error ? reason : new Error(toErrorMessage(reason, 'Spotify did not return your home feed.'));
        }
      }
      return {
        mixes,
        shelves,
        sourceChoices,
        blendTitle: 'Your\nBlend',
        blendSubtitle: 'A radio blend built from a Spotify source.'
      };
    },
    async startBlend(sourceId) {
      const sp = spicetify();
      if (!canPlayUri(sp)) return { started: false, message: 'Playback is not available.' };
      try {
        if (sourceId.startsWith('radio:artist:')) {
          const artistId = sourceId.slice('radio:artist:'.length);
          const top = await cosmosGet<any>(`https://api.spotify.com/v1/artists/${encodeURIComponent(artistId)}/top-tracks?market=from_token`).catch(() => null);
          const first = top?.tracks?.[0];
          if (first?.uri) { hostPlayUri(sp, first.uri, `spotify:artist:${artistId}`); return { started: true }; }
          hostPlayUri(sp, `spotify:artist:${artistId}`);
          return { started: true };
        }
        if (sourceId === 'radio:liked') {
          let likedRaw: any = null;
          try {
            likedRaw = await cosmosGet<any>('https://api.spotify.com/v1/me/tracks?limit=1');
          } catch {
            // Fall back to Spotify's own Library API.
          }
          const platformLiked = await platformLikedTracks(sp).catch(() => null);
          const uri = firstTrackUri(likedRaw) || firstTrackUri(platformLiked);
          if (uri) { hostPlayUri(sp, uri, 'spotify:collection:tracks'); return { started: true }; }
          return { started: false, message: 'Liked Songs is empty.' };
        }
        if (sourceId.startsWith('radio:playlist:')) {
          const id = sourceId.slice('radio:playlist:'.length);
          let url = '';
          try {
            const playlist = await cosmosGet<any>(`https://api.spotify.com/v1/playlists/${encodeURIComponent(id)}`);
            url = firstTrackUri(playlist);
          } catch {
            // Fall back to Spotify's Playlist API.
          }
          if (!url) {
            const api: any = sp?.Platform?.PlaylistAPI;
            if (typeof api?.getPlaylist === 'function') {
              try {
                const playlist = await api.getPlaylist(`spotify:playlist:${id}`);
                url = firstTrackUri(playlist);
              } catch {}
            }
          }
          if (url) { hostPlayUri(sp, url, `spotify:playlist:${id}`); return { started: true }; }
          hostPlayUri(sp, `spotify:playlist:${id}`);
          return { started: true };
        }
        return { started: false, message: 'Choose a blend source.' };
      } catch (e: any) {
        return { started: false, message: e?.message || 'Could not start the blend.' };
      }
    }
  };
}
