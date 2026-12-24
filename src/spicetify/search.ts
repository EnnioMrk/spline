import type { SearchAdapter } from '../model/adapter';
import type { SearchItem, SearchResultSet } from '../model/types';
import { normalizeSearchItem } from '../model/normalize';
import { cosmosGet, spicetify } from './fetch';
import { hostStorage } from '../host/storage';
import { extractList, isRecord, mapSafe, unwrapEntity } from './raw';

interface SearchHistory {
  recentQueries: string[];
  recentItems: SearchItem[];
}

const HISTORY_KEY = 'searchHistory:v1';

const TYPE_MAP: Record<string, string> = {
  all: 'track,artist,album,playlist',
  songs: 'track',
  artists: 'artist',
  albums: 'album',
  playlists: 'playlist',
  users: 'playlist'
};

const CATEGORY_MAP: Record<string, string> = {
  songs: 'tracks',
  artists: 'artists',
  albums: 'albums',
  playlists: 'playlists'
};

const CATEGORY_TYPE: Record<string, string> = {
  tracks: 'track',
  artists: 'artist',
  albums: 'album',
  playlists: 'playlist'
};

const GROUP_KEYS: Record<string, string[]> = {
  track: ['tracksV2', 'tracks'],
  artist: ['artistsV2', 'artists'],
  album: ['albumsV2', 'albums'],
  playlist: ['playlistsV2', 'playlists']
};

const PERSISTED_SEARCH = [
  { operation: 'searchDesktop', hash: '841750deaa0a25991df1437c43b1c7188da731ca311039581a6543c96dd07dfa' },
  { operation: 'searchDesktop', hash: '21969b655b795601fb2d2204a4243188e75fdc6d3520e7b9cd3f4db2aff9591e' },
  { operation: 'searchTracks', hash: '59ee4a659c32e9ad894a71308207594a65ba67bb6b632b183abe97303a51fa55' }
];

function loadHistory(): SearchHistory {
  return hostStorage.get<SearchHistory>(HISTORY_KEY, { recentQueries: [], recentItems: [] });
}
function saveHistory(h: SearchHistory) {
  hostStorage.set(HISTORY_KEY, h);
}

function searchEntries(value: any): any[] {
  if (Array.isArray(value)) return value;
  if (!isRecord(value)) return [];
  if (Array.isArray(value.itemsV2)) return value.itemsV2;
  if (Array.isArray(value.items)) return value.items;
  return extractList(value, ['itemsV2', 'items', 'results', 'entries', 'data']);
}

function normalizeEntries(entries: any[], fallbackType?: string): SearchItem[] {
  return mapSafe(entries, (entry: any) => {
    const entity = unwrapEntity(entry);
    if (!isRecord(entity)) return null;
    const typename = entity.__typename
      ?? entry?.__typename
      ?? entry?.item?.__typename
      ?? entry?.item?.data?.__typename
      ?? entry?.data?.__typename;
    const candidate = typename && !entity.__typename ? { ...entity, __typename: typename } : entity;
    if (!candidate.uri && !candidate.id) return null;
    const item = normalizeSearchItem(candidate, fallbackType);
    if (!item) return null;
    if (!item.uri && !item.id) return null;
    return item;
  });
}

function interleave(groups: Record<string, SearchItem[]>): SearchItem[] {
  const order = ['track', 'artist', 'album', 'playlist'];
  const maxLen = Math.max(0, ...order.map((key) => (groups[key] || []).length));
  const out: SearchItem[] = [];
  for (let i = 0; i < maxLen; i++) {
    for (const key of order) {
      const item = groups[key]?.[i];
      if (item) out.push(item);
    }
  }
  return out;
}

function parseSearchPayload(raw: any, filter: string, fallbackType?: string): { result: SearchResultSet | null; recognized: boolean } {
  if (raw == null) return { result: null, recognized: false };
  if (Array.isArray(raw)) {
    const items = normalizeEntries(raw, fallbackType);
    return { result: { items, source: 'spotify' }, recognized: true };
  }
  if (!isRecord(raw)) return { result: null, recognized: false };

  const root = isRecord(raw.searchV2)
    ? raw
    : isRecord(raw.data?.searchV2)
      ? raw.data
      : isRecord(raw.search)
        ? raw.search
        : isRecord(raw.data) && !raw.tracks && !raw.artists && !raw.albums && !raw.playlists && !raw.items && !raw.itemsV2
          ? raw.data
          : raw;
  const search = isRecord(root.searchV2) ? root.searchV2 : isRecord(root.search) ? root.search : root;

  const groupValues: Record<string, any> = {
    track: isRecord(search.tracksV2) || Array.isArray(search.tracksV2) ? search.tracksV2 : search.tracks,
    artist: isRecord(search.artistsV2) || Array.isArray(search.artistsV2) ? search.artistsV2 : search.artists,
    album: isRecord(search.albumsV2) || Array.isArray(search.albumsV2) ? search.albumsV2 : search.albums,
    playlist: isRecord(search.playlistsV2) || Array.isArray(search.playlistsV2) ? search.playlistsV2 : search.playlists
  };

  const expectedTypes = filter === 'all'
    ? ['track', 'artist', 'album', 'playlist']
    : [fallbackType || (filter === 'songs' ? 'track' : filter === 'artists' ? 'artist' : filter === 'albums' ? 'album' : filter === 'playlists' ? 'playlist' : '')].filter(Boolean);

  const hasGroups = expectedTypes.some((type) => groupValues[type] != null);
  const hasKnown = hasGroups
    || 'topResultsV2' in search
    || 'itemsV2' in search
    || 'items' in search;
  if (!hasKnown) return { result: null, recognized: false };

  const groups: Record<string, SearchItem[]> = {};
  let missing = false;
  for (const type of expectedTypes) {
    const group = groupValues[type];
    if (group == null) {
      missing = true;
      continue;
    }
    groups[type] = normalizeEntries(searchEntries(group), type);
  }

  if (filter === 'all' && expectedTypes.some((type) => !groups[type]?.length) && isRecord(search.topResultsV2)) {
    const mixed = normalizeEntries(searchEntries(search.topResultsV2), undefined);
    for (const item of mixed) {
      if (!groups[item.type]) groups[item.type] = [];
      if (!groups[item.type].some((existing) => existing.uri === item.uri)) groups[item.type].push(item);
    }
  }

  if (filter === 'all' && !Object.values(groups).some((list) => list.length) && (Array.isArray(search.itemsV2) || Array.isArray(search.items))) {
    const mixed = normalizeEntries(searchEntries(search), undefined);
    if (mixed.length) {
      for (const item of mixed) {
        if (!groups[item.type]) groups[item.type] = [];
        groups[item.type].push(item);
      }
      missing = false;
    }
  }

  const items = filter === 'all'
    ? interleave(groups)
    : expectedTypes.flatMap((type) => groups[type] || []);

  return {
    result: {
      items,
      partialWarning: missing ? 'Some result types could not be loaded.' : undefined,
      source: 'spotify'
    },
    recognized: true
  };
}

function parseCategoryPayload(raw: any, type: string): SearchResultSet {
  const entries = searchEntries(raw);
  const result = { items: normalizeEntries(entries, type), source: 'spotify-platform' };
  if (Array.isArray(raw)) return result;
  if (!isRecord(raw)) return { items: [], source: 'spotify-platform' };
  return result;
}

function abortError(): DOMException {
  return new DOMException('Aborted', 'AbortError');
}

function checkAborted(signal?: AbortSignal) {
  if (signal?.aborted) throw abortError();
}

async function searchPlatform(query: string, filter: string): Promise<SearchResultSet | null> {
  const api: any = spicetify()?.Platform?.SearchAPI;
  if (!api) return null;
  const limit = filter === 'all' ? 20 : 40;

  if (typeof api.getSearchCategoryResults === 'function') {
    const categories = filter === 'all'
      ? ['tracks', 'artists', 'albums', 'playlists']
      : [CATEGORY_MAP[filter] || 'tracks'];
    const groups: Record<string, SearchItem[]> = {};
    let anyOk = false;
    let partial = false;
    let firstFailure: any = null;
    for (const category of categories) {
      const type = CATEGORY_TYPE[category] || 'track';
      try {
        let response = await api.getSearchCategoryResults(category, {
          searchTerm: query,
          offset: 0,
          limit,
          includeAudiobooks: false,
          includePreReleases: false,
          includeAuthors: false
        });
        if (response == null) {
          response = await api.getSearchCategoryResults(category, { searchTerm: query, offset: 0, limit });
        }
        if (response == null) {
          partial = true;
          continue;
        }
        const parsed = parseCategoryPayload(response, type);
        groups[type] = parsed.items;
        anyOk = true;
      } catch (error) {
        firstFailure = firstFailure || error;
        partial = true;
      }
    }
    if (!anyOk) {
      if (firstFailure) throw firstFailure;
      return null;
    }
    const items = filter === 'all'
      ? interleave(groups)
      : Object.values(groups).flat();
    return {
      items,
      partialWarning: partial ? 'Some result types could not be loaded.' : undefined,
      source: 'spotify-platform'
    };
  }

  for (const method of ['getSearchResults', 'search', 'getSearch']) {
    const fn = api[method];
    if (typeof fn !== 'function') continue;
    const argumentSets: any[][] = [
      [query, { limit, offset: 0, numberOfTopResults: 5, includeAudiobooks: false, filter }],
      [query, { searchTerm: query, limit, offset: 0 }],
      [query],
      [{ searchTerm: query, query, limit, offset: 0 }]
    ];
    for (const args of argumentSets) {
      try {
        const response = await fn.apply(api, args);
        if (response == null) continue;
        const parsed = parseSearchPayload(response, filter, CATEGORY_TYPE[CATEGORY_MAP[filter]] || (filter === 'all' ? undefined : filter));
        if (parsed.recognized && parsed.result) {
          return { ...parsed.result, source: 'spotify-platform' };
        }
      } catch {
        // Try the next method signature.
      }
    }
  }
  return null;
}

const SEARCH_BUNDLE_PATH = '/xpui-routes-search.js';
const SEARCH_BUNDLE_TTL_MS = 10 * 60_000;
let searchBundleHashes: Record<string, string> | null = null;
let searchBundleReadAt = 0;

async function loadSearchBundleHashes(): Promise<Record<string, string>> {
  if (searchBundleHashes && Date.now() - searchBundleReadAt < SEARCH_BUNDLE_TTL_MS) {
    return searchBundleHashes;
  }
  searchBundleReadAt = Date.now();
  const hashes: Record<string, string> = {};
  try {
    const res = await fetch(SEARCH_BUNDLE_PATH, { cache: 'force-cache' });
    if (res.ok) {
      const text = await res.text();
      for (const match of text.matchAll(/Definitions\[["']([^"']+)["']\]\s*=\s*new\s+[\w$.]+\(\s*["']([^"']+)["']\s*,\s*["']query["']\s*,\s*["']([0-9a-f]{64})["']/g)) {
        if (match[1]?.startsWith('search')) hashes[match[1]] = match[3];
      }
      for (const match of text.matchAll(/["'](search[A-Za-z0-9_]+)["']\s*,\s*["']query["']\s*,\s*["']([0-9a-f]{64})["']/g)) {
        if (!hashes[match[1]]) hashes[match[1]] = match[2];
      }
    }
  } catch {
    // The bundled app script is optional; use any registered definitions next.
  }
  searchBundleHashes = hashes;
  return hashes;
}

function graphQLRequest(sp: any): ((definition: any, variables?: any, context?: any) => Promise<any>) | null {
  const graphql = sp?.GraphQL;
  if (!graphql) return null;
  if (typeof graphql.Request === 'function') return graphql.Request.bind(graphql);
  if (typeof graphql.request === 'function') return graphql.request.bind(graphql);
  if (typeof graphql.Handler === 'function') return graphql.Handler(graphql.Context || {});
  return null;
}

function definitionFromHash(sp: any, name: string, hash: string): any {
  const defs = sp?.GraphQL?.Definitions || {};
  if (defs[name]) return defs[name];
  const sibling = defs.getTrack ?? defs.getAlbum ?? Object.values(defs).find((value: any) => value && typeof value === 'object' && 'sha256Hash' in value);
  const Construct = sibling ? Object.getPrototypeOf(sibling)?.constructor : null;
  if (typeof Construct === 'function' && Construct !== Object) {
    try {
      return new Construct(name, 'query', hash, null);
    } catch {
      // Use the plain definition shape below.
    }
  }
  return { name, operation: 'query', sha256Hash: hash, value: null };
}

function searchOperationForFilter(filter: string): string {
  if (filter === 'songs') return 'searchTracks';
  if (filter === 'artists') return 'searchArtists';
  if (filter === 'albums') return 'searchAlbums';
  if (filter === 'playlists') return 'searchPlaylists';
  return 'searchDesktop';
}

async function fetchPathfinderJson(url: string): Promise<any> {
  const sp: any = spicetify();
  const token = sp?.Platform?.AuthorizationAPI?.getState?.()?.token?.accessToken
    || sp?.Platform?.Session?.accessToken;
  if (typeof token === 'string' && token) {
    try {
      const headers: Record<string, string> = { Authorization: `Bearer ${token}` };
      const version = sp?.Platform?.version ?? sp?.Config?.version;
      if (version) headers['Spotify-App-Version'] = String(version);
      const platform = sp?.Platform?.PlatformData?.app_platform;
      if (platform) headers['App-Platform'] = String(platform);
      const res = await fetch(url, { headers });
      if (res.ok) return await res.json();
    } catch {
      // Fall through to CosmosAsync.
    }
  }
  return cosmosGet<any>(url);
}

async function searchGraphQL(query: string, filter: string): Promise<SearchResultSet | null> {
  const sp: any = spicetify();
  const graphql = sp?.GraphQL;
  const request = graphQLRequest(sp);
  if (!graphql || !request) return null;
  const definitions = graphql.Definitions || {};
  const hashes = await loadSearchBundleHashes();
  const limit = filter === 'all' ? 20 : 40;
  const fallbackType = filter === 'songs' ? 'track' : filter === 'artists' ? 'artist' : filter === 'albums' ? 'album' : filter === 'playlists' ? 'playlist' : undefined;
  const variableSets = [
    {
      searchTerm: query,
      offset: 0,
      limit,
      numberOfTopResults: filter === 'all' ? 20 : 5,
      includeAudiobooks: false,
      includePreReleases: false,
      includeAlbumPreReleases: false,
      includeAuthors: false,
      includeEpisodeContentRatingsV2: false
    },
    {
      searchTerm: query,
      query,
      offset: 0,
      limit,
      numberOfTopResults: 5,
      includeAudiobooks: false,
      includePreReleases: false,
      includeAuthors: false,
      includeArtistHasConcertsField: false,
      includeLocalConcertsField: false
    },
    { searchTerm: query, offset: 0, limit, numberOfTopResults: 5 },
    { query, offset: 0, limit, numberOfTopResults: 5 }
  ];

  const tryDefinition = async (name: string, definition: any): Promise<SearchResultSet | null> => {
    for (const variables of variableSets) {
      try {
        const response = await request(definition, variables);
        const parsed = parseSearchPayload(response, filter, fallbackType);
        if (parsed.recognized && parsed.result) {
          return { ...parsed.result, source: 'spotify-graphql' };
        }
      } catch {
        // Try the next variable set or operation.
      }
    }
    return null;
  };

  const preferred = searchOperationForFilter(filter);
  const orderedNames = [
    preferred,
    'searchDesktop',
    'searchTracks',
    'searchAlbums',
    'searchArtists',
    'searchPlaylists',
    'search'
  ].filter((name, index, all) => name && all.indexOf(name) === index);

  for (const name of orderedNames) {
    const definition = definitions[name] || (hashes[name] ? definitionFromHash(sp, name, hashes[name]) : null);
    if (!definition) continue;
    if (filter === 'all' && name !== 'searchDesktop' && name !== 'search') {
      continue;
    }
    const found = await tryDefinition(name, definition);
    if (found) return found;
  }

  if (filter === 'all') {
    const categoryOps: Array<[string, string]> = [
      ['searchTracks', 'track'],
      ['searchArtists', 'artist'],
      ['searchAlbums', 'album'],
      ['searchPlaylists', 'playlist']
    ];
    const groups: Record<string, SearchItem[]> = {};
    let anyOk = false;
    for (const [name, type] of categoryOps) {
      const definition = definitions[name] || (hashes[name] ? definitionFromHash(sp, name, hashes[name]) : null);
      if (!definition) continue;
      for (const variables of variableSets) {
        try {
          const response = await request(definition, variables);
          const parsed = parseSearchPayload(response, type === 'track' ? 'songs' : `${type}s`, type);
          if (parsed.recognized && parsed.result) {
            groups[type] = parsed.result.items;
            anyOk = true;
            break;
          }
        } catch {
          // Try the next variable set.
        }
      }
    }
    if (anyOk) {
      return { items: interleave(groups), source: 'spotify-graphql' };
    }
  }
  return null;
}

async function searchPersistedPathfinder(query: string, filter: string): Promise<SearchResultSet | null> {
  const limit = filter === 'all' ? 20 : 40;
  const fallbackType = filter === 'songs' ? 'track' : filter === 'artists' ? 'artist' : filter === 'albums' ? 'album' : filter === 'playlists' ? 'playlist' : undefined;
  const variableSets = [
    {
      searchTerm: query,
      offset: 0,
      limit,
      numberOfTopResults: filter === 'all' ? 20 : 5,
      includeAudiobooks: false,
      includePreReleases: false,
      includeAlbumPreReleases: false,
      includeAuthors: false,
      includeEpisodeContentRatingsV2: false
    },
    {
      searchTerm: query,
      query,
      offset: 0,
      limit,
      numberOfTopResults: 5,
      includeAudiobooks: false,
      includePreReleases: false,
      includeAuthors: false
    },
    { query, offset: 0, limit, numberOfTopResults: 5, includeAudiobooks: false }
  ];
  const hashes = await loadSearchBundleHashes();
  const entries = [
    ...Object.entries(hashes).map(([operation, hash]) => ({ operation, hash })),
    ...PERSISTED_SEARCH
  ];
  const seen = new Set<string>();
  const uniqueEntries = entries.filter((entry) => {
    const key = `${entry.operation}:${entry.hash}`;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
  const preferred = searchOperationForFilter(filter);
  uniqueEntries.sort((a, b) => {
    const rank = (op: string) => (op === preferred ? 0 : op === 'searchDesktop' ? 1 : op.startsWith('search') ? 2 : 3);
    return rank(a.operation) - rank(b.operation);
  });

  let lastError: any = null;
  for (const entry of uniqueEntries) {
    for (const variables of variableSets) {
      const url = 'https://api-partner.spotify.com/pathfinder/v1/query'
        + `?operationName=${encodeURIComponent(entry.operation)}`
        + `&variables=${encodeURIComponent(JSON.stringify(variables))}`
        + `&extensions=${encodeURIComponent(JSON.stringify({ persistedQuery: { version: 1, sha256Hash: entry.hash } }))}`;
      try {
        const response = await fetchPathfinderJson(url);
        const parsed = parseSearchPayload(response, filter, fallbackType);
        if (parsed.recognized && parsed.result) {
          return { ...parsed.result, source: 'spotify-pathfinder' };
        }
      } catch (error) {
        lastError = error;
      }
    }
  }
  if (lastError) throw lastError;
  return null;
}

async function searchWebAPI(query: string, filter: string): Promise<SearchResultSet> {
  const types = TYPE_MAP[filter] || TYPE_MAP.all;
  const url = `https://api.spotify.com/v1/search?q=${encodeURIComponent(query)}&type=${types}&limit=${filter === 'all' ? 20 : 40}&market=from_token`;
  const raw = await cosmosGet<any>(url);
  const fallbackType = filter === 'songs' ? 'track' : filter === 'artists' ? 'artist' : filter === 'albums' ? 'album' : filter === 'playlists' ? 'playlist' : undefined;
  const parsed = parseSearchPayload(raw, filter, fallbackType);
  if (!parsed.recognized || !parsed.result) {
    throw new Error('Spotify returned an unexpected search response.');
  }
  return { ...parsed.result, source: 'spotify-web-api' };
}

export function createSearchAdapter(): SearchAdapter {
  return {
    async search(query, filter, signal): Promise<SearchResultSet> {
      const q = query.trim();
      if (!q) return { items: [] };
      if (filter === 'users') return { items: [], partialWarning: 'Spotify does not expose user search to the client renderer.' };
      checkAborted(signal);

      const strategies: Array<() => Promise<SearchResultSet | null>> = [
        () => searchPlatform(q, filter),
        () => searchGraphQL(q, filter),
        () => searchWebAPI(q, filter),
        () => searchPersistedPathfinder(q, filter)
      ];
      const errors: any[] = [];
      for (const strategy of strategies) {
        checkAborted(signal);
        try {
          const result = await strategy();
          checkAborted(signal);
          if (result) return result;
        } catch (error: any) {
          if (error?.name === 'AbortError') throw error;
          errors.push(error);
        }
      }
      if (errors.length) throw errors[errors.length - 1];
      return { items: [], source: 'spotify-web-api' };
    },
    getHistory() {
      const h = loadHistory();
      return { recentQueries: [...(h.recentQueries || [])], recentItems: [...(h.recentItems || [])] };
    },
    addHistory(query, item) {
      const h = loadHistory();
      const q = query.trim();
      if (q) h.recentQueries = [q, ...(h.recentQueries || []).filter((x) => x !== q)].slice(0, 6);
      if (item) h.recentItems = [item, ...(h.recentItems || []).filter((x) => x.uri !== item.uri)].slice(0, 6);
      saveHistory(h);
    },
    clearHistory() {
      saveHistory({ recentQueries: [], recentItems: [] });
    }
  };
}
