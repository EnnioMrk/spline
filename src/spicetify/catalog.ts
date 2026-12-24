import type { CatalogAdapter } from '../model/adapter';
import type { Album, AlbumDetails, Artist, ArtistDetails, Track } from '../model/types';
import { normalizeAlbum, normalizeArtist, normalizeTrack } from '../model/normalize';
import { cosmosGet, spicetify } from './fetch';
import { isRecord } from './raw';
import {
  discoverOperationHashes,
  fetchSpotifyJson,
  graphQLDefinition,
  graphQLRequest,
  sha256HashOf
} from './internal';

function mapAlbumRaw(raw: any): Album {
  return normalizeAlbum({
    ...raw,
    cover: [raw?.cover, raw?.coverArt, raw?.images],
    albumType: raw?.album_type ?? raw?.albumType ?? raw?.type,
    releaseDate: raw?.release_date ?? raw?.releaseDate,
    trackCount: raw?.total_tracks ?? raw?.tracks?.total ?? raw?.trackCount,
    durationMs: raw?.duration_ms
  });
}

function mapTrackList(raw: any): Track[] {
  return (raw?.tracks?.items ?? raw?.tracks ?? [])
    .map((entry: any) => entry?.track ? entry.track : entry)
    .filter(Boolean)
    .map((t: any) => normalizeTrack(t));
}

function itemsOf(value: any): any[] {
  if (Array.isArray(value)) return value;
  if (!isRecord(value)) return [];
  for (const key of ['items', 'results', 'entries', 'releases', 'tracks']) {
    if (Array.isArray(value[key])) return value[key];
  }
  return [];
}

function findArtistNode(payload: any): any {
  if (!isRecord(payload)) return null;
  const candidates = [
    payload?.data?.artistUnion,
    payload?.artistUnion,
    payload?.data?.artist,
    payload?.artist,
    payload?.data?.artistDetails?.artist,
    payload?.artistDetails?.artist,
    payload?.artistDetails,
    payload?.data?.artistOverview,
    payload?.artistOverview,
    payload?.data?.profile,
    payload?.profile,
    payload?.result,
    payload?.data,
    payload
  ];
  for (const candidate of candidates) {
    if (!isRecord(candidate)) continue;
    if (candidate.profile?.name || candidate.name || candidate.discography || candidate.visuals || String(candidate.uri || '').startsWith('spotify:artist:')) {
      return candidate;
    }
  }
  return null;
}

function collectTrackEntries(node: any): any[] {
  const sources = [
    node?.discography?.topTracks,
    node?.discography?.popularTracks,
    node?.topTracks,
    node?.popularTracks,
    node?.tracks
  ];
  const out: any[] = [];
  for (const source of sources) {
    for (const entry of itemsOf(source)) {
      const candidate = entry?.track ?? entry?.data ?? entry?.item ?? entry;
      const normalized = candidate?.track ?? candidate?.data ?? candidate;
      if (isRecord(normalized) && (normalized.uri || normalized.id || normalized.name)) out.push(normalized);
    }
  }
  return out;
}

function collectAlbumEntries(node: any): any[] {
  const sources = [
    node?.discography?.albums,
    node?.discography?.singles,
    node?.discography?.releases,
    node?.discography?.topReleases,
    node?.discography?.latestRelease,
    node?.albums,
    node?.singles,
    node?.releases
  ];
  const out: any[] = [];
  const add = (entry: any) => {
    const candidate = entry?.album ?? entry?.release ?? entry?.data ?? entry;
    if (isRecord(candidate) && (candidate.uri || candidate.id || candidate.name)) out.push(candidate);
  };
  for (const source of sources) {
    for (const entry of itemsOf(source)) {
      if (isRecord(entry) && entry.releases) {
        const releases = itemsOf(entry.releases);
        if (releases.length) releases.forEach(add);
        else add(entry);
      } else {
        add(entry);
      }
    }
  }
  const popular = itemsOf(node?.discography?.popularReleases);
  for (const entry of popular) {
    if (isRecord(entry) && entry.releases) {
      const releases = itemsOf(entry.releases);
      if (releases.length) releases.forEach(add);
      else add(entry);
    } else {
      add(entry);
    }
  }
  return out;
}

function parseArtistPayload(raw: any, id: string): { artist: Artist; topTracks: Track[]; albums: Album[] } | null {
  const node = findArtistNode(raw);
  if (!node) return null;
  const name = node.name ?? node.profile?.name ?? node.profile?.displayName;
  if (!name) return null;
  const avatarImage = node.visuals?.avatarImage ?? node.avatarImage;
  const headerImage = node.visuals?.headerImage ?? node.headerImage;
  const artist = normalizeArtist({
    ...node,
    id: node.id ?? id,
    uri: node.uri || `spotify:artist:${id}`,
    name,
    avatar: avatarImage,
    cover: headerImage,
    images: [avatarImage, headerImage, node.images],
    followers: node.stats?.followers ?? node.followers?.total ?? node.followers,
    monthlyListeners: node.stats?.monthlyListeners ?? node.monthlyListeners,
    bio: node.profile?.biography?.text ?? node.profile?.biography ?? node.bio,
    genres: node.profile?.genres?.items ?? node.profile?.genres ?? node.genres?.items ?? node.genres
  });
  const topTracks = collectTrackEntries(node)
    .map((entry) => normalizeTrack(entry))
    .filter((track) => Boolean(track.uri || track.id));
  const seenAlbums = new Set<string>();
  const albums: Album[] = [];
  for (const entry of collectAlbumEntries(node)) {
    const album = mapAlbumRaw({ ...entry, artists: entry.artists ?? [artist] });
    const key = album.id || album.uri || album.name;
    if (!key || seenAlbums.has(key)) continue;
    seenAlbums.add(key);
    albums.push(album);
  }
  return { artist, topTracks, albums };
}

const ARTIST_OPERATIONS = ['queryArtistOverview', 'queryArtist', 'getArtist', 'artist', 'profile'];
const ARTIST_BUNDLES = ['/xpui-routes-artist.js', '/xpui-routes-artist-experience.js', '/xpui-routes-profile.js'];

function artistVariables(id: string): any[] {
  const uri = `spotify:artist:${id}`;
  return [
    { uri, locale: '', includePrerelease: false },
    { uri, locale: 'en', includePrerelease: false },
    { uri, includePrerelease: false },
    { uri },
    { id }
  ];
}

async function tryPlatformArtist(sp: any, id: string): Promise<{ artist: Artist; topTracks: Track[]; albums: Album[] } | null> {
  const api = sp?.Platform?.ArtistAPI ?? sp?.Platform?.MetadataAPI;
  if (!api) return null;
  const uri = `spotify:artist:${id}`;
  const argumentSets: any[][] = [[uri], [id], [{ uri }], [{ id, uri }]];
  for (const method of ['getArtist', 'getArtistOverview', 'getArtistDetails', 'getArtistInfo', 'get']) {
    const fn = api[method];
    if (typeof fn !== 'function') continue;
    for (const args of argumentSets) {
      try {
        const response = await fn.apply(api, args);
        if (response == null) continue;
        const parsed = parseArtistPayload(response, id);
        if (parsed) return parsed;
      } catch {
        // Try the next method signature.
      }
    }
  }
  return null;
}

async function tryGraphQLArtist(sp: any, id: string): Promise<{ artist: Artist; topTracks: Track[]; albums: Album[] } | null> {
  const request = graphQLRequest(sp);
  if (!request) return null;
  const definitions = sp?.GraphQL?.Definitions || {};
  for (const name of ARTIST_OPERATIONS) {
    const definition = definitions[name] || graphQLDefinition(sp, name, sha256HashOf(definitions[name]));
    if (!definition) continue;
    for (const variables of artistVariables(id)) {
      try {
        const response = await request(definition, variables);
        const parsed = parseArtistPayload(response, id);
        if (parsed) return parsed;
      } catch {
        // Try the next variable set or operation.
      }
    }
  }
  return null;
}

async function tryPathfinderArtist(sp: any, id: string): Promise<{ artist: Artist; topTracks: Track[]; albums: Album[] } | null> {
  const definitions = sp?.GraphQL?.Definitions || {};
  const discovered = await discoverOperationHashes(ARTIST_BUNDLES, /artist|profile|overview/i);
  const hashes: Record<string, string> = { ...discovered };
  for (const [name, definition] of Object.entries(definitions)) {
    const hash = sha256HashOf(definition);
    if (hash) hashes[name] = hash;
  }
  const names = [...new Set([...ARTIST_OPERATIONS, ...Object.keys(hashes)])].filter((name) => /artist|profile|overview/i.test(name) || ARTIST_OPERATIONS.includes(name));
  for (const name of names) {
    const hash = hashes[name];
    if (!hash) continue;
    for (const variables of artistVariables(id)) {
      const url = 'https://api-partner.spotify.com/pathfinder/v1/query'
        + `?operationName=${encodeURIComponent(name)}`
        + `&variables=${encodeURIComponent(JSON.stringify(variables))}`
        + `&extensions=${encodeURIComponent(JSON.stringify({ persistedQuery: { version: 1, sha256Hash: hash } }))}`;
      try {
        const response = await fetchSpotifyJson(url);
        const parsed = parseArtistPayload(response, id);
        if (parsed) return parsed;
      } catch {
        // Try the next variable set or operation.
      }
    }
  }
  return null;
}

function retryAfterMs(error: any): number | null {
  const sources = [error, error?.response, error?.body];
  for (const source of sources) {
    if (!source) continue;
    const headers = source.headers;
    let raw: any = source.retryAfter ?? source.retry_after;
    if (raw == null && headers) {
      if (typeof headers.get === 'function') {
        try { raw = headers.get('retry-after'); } catch {}
      }
      if (raw == null && typeof headers === 'object') {
        for (const key of Object.keys(headers)) {
          if (key.toLowerCase() === 'retry-after') { raw = headers[key]; break; }
        }
      }
    }
    if (raw == null || raw === '') continue;
    if (typeof raw === 'number' && Number.isFinite(raw) && raw >= 0) return raw * 1000;
    const text = String(raw).trim();
    if (/^\d+(?:\.\d+)?$/.test(text)) return Number(text) * 1000;
    const date = Date.parse(text);
    if (Number.isFinite(date)) return Math.max(0, date - Date.now());
  }
  return null;
}

function isRateLimit(error: any): boolean {
  const status = Number(error?.status ?? error?.statusCode ?? error?.code ?? error?.response?.status ?? error?.body?.error?.status);
  return status === 429 || /429|too many requests/i.test(String(error?.message || ''));
}

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function retryCosmosGet<T>(url: string): Promise<T> {
  const maxAttempts = 3;
  let lastError: any = null;
  for (let attempt = 0; attempt < maxAttempts; attempt++) {
    try {
      return await cosmosGet<T>(url);
    } catch (error: any) {
      lastError = error;
      if (!isRateLimit(error) || attempt === maxAttempts - 1) throw error;
      const retryAfter = retryAfterMs(error);
      const backoff = retryAfter != null ? Math.min(retryAfter, 5000) : Math.min(200 * 2 ** attempt, 1500);
      if (backoff > 0) await sleep(backoff);
    }
  }
  throw lastError || new Error('Spotify request failed');
}

export function createCatalogAdapter(): CatalogAdapter {
  const artistCache = new Map<string, ArtistDetails>();
  const artistInFlight = new Map<string, Promise<ArtistDetails>>();

  async function loadArtist(id: string): Promise<ArtistDetails> {
    const sp = spicetify();
    const internal = (await tryPlatformArtist(sp, id).catch(() => null))
      || (await tryGraphQLArtist(sp, id).catch(() => null))
      || (await tryPathfinderArtist(sp, id).catch(() => null));

    let artist: Artist;
    let internalTop: Track[] = [];
    let internalAlbums: Album[] = [];
    if (internal) {
      artist = internal.artist;
      internalTop = internal.topTracks;
      internalAlbums = internal.albums;
    } else {
      const raw = await retryCosmosGet<any>(`https://api.spotify.com/v1/artists/${encodeURIComponent(id)}`);
      artist = normalizeArtist({
        ...raw,
        images: raw?.images,
        followers: raw?.followers?.total ?? raw?.followers,
        monthlyListeners: raw?.monthlyListeners ?? raw?.stats?.monthlyListeners
      });
    }

    const topTracksPromise: Promise<Track[]> = internalTop.length
      ? Promise.resolve(internalTop)
      : retryCosmosGet<any>(`https://api.spotify.com/v1/artists/${encodeURIComponent(id)}/top-tracks?market=from_token`)
          .catch(() => retryCosmosGet<any>(`https://api.spotify.com/v1/artists/${encodeURIComponent(id)}/top-tracks`))
          .then((top) => (top?.tracks ?? []).map((t: any) => normalizeTrack(t)))
          .catch(() => [] as Track[]);

    const albumsPromise: Promise<Album[]> = internalAlbums.length
      ? Promise.resolve(internalAlbums)
      : retryCosmosGet<any>(`https://api.spotify.com/v1/artists/${encodeURIComponent(id)}/albums?include_groups=album,single&limit=50&market=from_token`)
          .catch(() => retryCosmosGet<any>(`https://api.spotify.com/v1/artists/${encodeURIComponent(id)}/albums?include_groups=album,single&limit=50`))
          .then((albums) => (albums?.items ?? []).map((a: any) => mapAlbumRaw({ ...a, artists: a.artists ?? [artist] })))
          .catch(() => [] as Album[]);

    const [popularTracks, allAlbums]: [Track[], Album[]] = await Promise.all([topTracksPromise, albumsPromise]);
    const albums = allAlbums.filter((a) => a.albumType === 'album' || a.albumType === 'compilation' || a.albumType === 'ep');
    const singles = allAlbums.filter((a) => a.albumType === 'single');
    const latestRelease = [...albums, ...singles].sort((a, b) => (b.releaseDate || '').localeCompare(a.releaseDate || '') || b.year - a.year)[0];
    return { ...artist, popularTracks, albums, singles, latestRelease };
  }

  return {
    async getAlbum(id): Promise<AlbumDetails> {
      const raw = await cosmosGet<any>(`https://api.spotify.com/v1/albums/${encodeURIComponent(id)}`);
      const album = mapAlbumRaw(raw);
      const items = raw?.tracks?.items ?? [];
      const trackList = items.map((t: any) => normalizeTrack(t));
      const discMap = new Map<number, Track[]>();
      items.forEach((rawTrack: any, i: number) => {
        const num = Number(rawTrack?.disc_number || 1);
        if (!discMap.has(num)) discMap.set(num, []);
        discMap.get(num)!.push(trackList[i]);
      });
      const discs = discMap.size > 1 ? [...discMap.entries()].sort((a, b) => a[0] - b[0]).map(([n, tracks]) => ({ title: `Disc ${n}`, tracks })) : undefined;
      const durationMs = Number(raw?.duration_ms) || trackList.reduce((a: number, t: Track) => a + t.durationMs, 0);
      return { ...album, cover: album.cover || normalizeAlbum(raw).cover, trackList, discs, trackCount: Number(raw?.total_tracks ?? trackList.length) || trackList.length, durationMs };
    },
    async getArtist(id): Promise<ArtistDetails> {
      const key = String(id || '');
      const cached = artistCache.get(key);
      if (cached) return cached;
      const pending = artistInFlight.get(key);
      if (pending) return pending;
      const promise = loadArtist(key).then((details) => {
        artistCache.set(key, details);
        artistInFlight.delete(key);
        return details;
      }).catch((error) => {
        artistInFlight.delete(key);
        throw error;
      });
      artistInFlight.set(key, promise);
      return promise;
    },
    async getTrack(id) {
      try {
        const raw = await cosmosGet<any>(`https://api.spotify.com/v1/tracks/${encodeURIComponent(id)}`);
        return normalizeTrack(raw);
      } catch {
        return null;
      }
    }
  };
}

export { mapTrackList };
