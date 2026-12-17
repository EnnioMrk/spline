import type { LibraryAdapter } from '../model/adapter';
import type { Album, Artist, LibraryData, Playlist, Track } from '../model/types';
import { normalizeAlbum, normalizeArtist, normalizePlaylist, normalizeTrack } from '../model/normalize';
import { assertNoSpotifyError, cosmosGet, spicetify } from './fetch';

function emptyLibrary(): LibraryData {
  return {
    liked: { id: 'liked', uri: 'spotify:collection:tracks', name: 'Liked Songs', owner: { id: '', uri: '', name: 'Spotify', avatar: '' }, cover: '', trackCount: 0, isOwned: true, isLiked: true },
    playlists: [],
    albums: [],
    artists: [],
    localFiles: null
  };
}

export function createLibraryAdapter(): LibraryAdapter {
  const listeners = new Set<(s: LibraryData) => void>();
  const saved = new Set<string>();
  let snapshot: LibraryData = emptyLibrary();
  let lastGood = emptyLibrary();
  let mutationSeq = 0;

  const notify = () => {
    snapshot = { ...snapshot };
    listeners.forEach((fn) => { try { fn(snapshot); } catch {} });
  };

  const flattenItems = (items: any): any[] => {
    if (!Array.isArray(items)) return [];
    const out: any[] = [];
    for (const item of items) {
      if (!item) continue;
      if (Array.isArray(item.items)) {
        out.push(...flattenItems(item.items));
      } else {
        out.push(item);
      }
    }
    return out;
  };

  const addLibraryItems = (items: any, target: LibraryData) => {
    const seen = new Set<string>([
      ...target.playlists.map((p) => p.uri),
      ...target.albums.map((a) => a.uri),
      ...target.artists.map((a) => a.uri)
    ]);
    for (const item of flattenItems(items)) {
      const uri = String(item?.uri || item?.contextUri || '');
      if (!uri) continue;
      if (uri.startsWith('spotify:collection:tracks')) {
        target.liked.trackCount = Number(item.totalLength ?? item.trackCount ?? item.count ?? target.liked.trackCount) || target.liked.trackCount;
        continue;
      }
      if (seen.has(uri)) continue;
      if (item.type === 'playlist' || uri.startsWith('spotify:playlist:')) {
        const p = normalizePlaylist(item);
        if (!p.uri) continue;
        target.playlists.push(p);
        saved.add(p.uri);
        seen.add(p.uri);
      } else if (item.type === 'album' || uri.startsWith('spotify:album:')) {
        const a = normalizeAlbum(item);
        if (!a.uri) continue;
        target.albums.push(a);
        saved.add(a.uri);
        seen.add(a.uri);
      } else if (item.type === 'artist' || uri.startsWith('spotify:artist:')) {
        const a = normalizeArtist(item);
        if (!a.uri) continue;
        target.artists.push(a);
        saved.add(a.uri);
        seen.add(a.uri);
      }
    }
  };

  const fetchAllContents = async (sp: any, filters: string[]): Promise<any[]> => {
    const api: any = sp?.Platform?.LibraryAPI;
    if (typeof api?.getContents !== 'function') return [];
    const all: any[] = [];
    let offset = 0;
    for (let page = 0; page < 100; page++) {
      const res = await api.getContents({ filters, limit: 200, offset, flattenTree: true });
      const items = flattenItems(Array.isArray(res) ? res : res?.items ?? []);
      all.push(...items);
      const total = Number(res?.unfilteredTotalLength ?? res?.totalLength ?? 0);
      offset += items.length;
      if (!items.length || (total > 0 && all.length >= total) || items.length < 200) break;
    }
    return all;
  };

  const parseContents = (raw: any, localFilesAvailable: boolean): LibraryData => {
    const next = emptyLibrary();
    next.liked.trackCount = Number(raw?.likedCount ?? raw?.tracksCount ?? 0) || 0;
    next.localFiles = localFilesAvailable ? [] : null;
    addLibraryItems(raw?.items ?? raw?.contents?.items ?? [], next);
    return next;
  };

  const refresh = async () => {
    const sp = spicetify();
    const localFilesAvailable = Boolean(sp?.Platform?.LocalFilesAPI);
    const startedAt = mutationSeq;
    try {
      const result = emptyLibrary();
      result.localFiles = localFilesAvailable ? [] : null;

      // Spotify's own library/rootlist APIs are the canonical source.
      if (typeof sp?.Platform?.RootlistAPI?.getContents === 'function') {
        try {
          const raw = await sp.Platform.RootlistAPI.getContents({ flatten: true });
          addLibraryItems(raw?.items ?? raw?.contents?.items ?? raw, result);
        } catch {}
      }
      try {
        const playlists = await fetchAllContents(sp, ['2']);
        addLibraryItems(playlists, result);
      } catch {}
      try {
        const albums = await fetchAllContents(sp, ['0']);
        addLibraryItems(albums, result);
      } catch {}
      try {
        const artists = await fetchAllContents(sp, ['1']);
        addLibraryItems(artists, result);
      } catch {}

      // Count Liked Songs from Spotify's Library API.
      if (!result.liked.trackCount) {
        try {
          const libApi: any = sp?.Platform?.LibraryAPI;
          if (typeof libApi?.getTracks === 'function') {
            let liked = await libApi.getTracks({ limit: 1, offset: 0 });
            result.liked.trackCount = Number(
              liked?.totalLength ?? liked?.unfilteredTotalLength ?? liked?.total ?? liked?.items?.length ?? 0
            ) || 0;
            if (!result.liked.trackCount) {
              liked = await libApi.getTracks({ limit: 1 });
              result.liked.trackCount = Number(
                liked?.totalLength ?? liked?.unfilteredTotalLength ?? liked?.total ?? 0
              ) || 0;
            }
          }
        } catch {}
      }

      // Fallback to Web API endpoints when the internal APIs return nothing.
      if (result.playlists.length === 0) {
        try {
          const playlists = await cosmosGet<any>('https://api.spotify.com/v1/me/playlists?limit=50');
          addLibraryItems(playlists?.items ?? [], result);
        } catch {}
      }
      if (result.albums.length === 0) {
        try {
          const albums = await cosmosGet<any>('https://api.spotify.com/v1/me/albums?limit=50');
          const items = (albums?.items ?? []).map((x: any) => x?.album ?? x).filter(Boolean);
          addLibraryItems(items, result);
        } catch {}
      }
      if (result.artists.length === 0) {
        try {
          const artists = await cosmosGet<any>('https://api.spotify.com/v1/me/following?type=artist&limit=50');
          addLibraryItems(artists?.artists?.items ?? [], result);
        } catch {}
      }
      if (!result.liked.trackCount) {
        try {
          const liked = await cosmosGet<any>('https://api.spotify.com/v1/me/tracks?limit=1');
          result.liked.trackCount = Number(liked?.total ?? 0) || 0;
        } catch {}
      }

      if (localFilesAvailable || sp?.Platform?.LocalFilesAPI) {
        try {
          const localApi: any = sp?.Platform?.LocalFilesAPI;
          const localRaw = typeof localApi?.getTracks === 'function' ? await localApi.getTracks() : typeof localApi?.getLocalFiles === 'function' ? await localApi.getLocalFiles() : null;
          if (Array.isArray(localRaw)) {
            result.localFiles = localRaw.map((t: any) => normalizeTrack({ ...t, isLocal: true, album: { name: 'Local files' } }));
          } else {
            const items = Array.isArray(localRaw?.items) ? localRaw.items : [];
            result.localFiles = items.map((t: any) => normalizeTrack({ ...t, isLocal: true, album: { name: 'Local files' } }));
          }
        } catch {
          result.localFiles = [];
        }
      }
      // A user mutation ran while this refresh was in flight. Do not let the
      // older response overwrite the newer count or lists.
      if (startedAt !== mutationSeq) {
        void refresh();
        return;
      }
      lastGood = result;
      snapshot = result;
      notify();
    } catch {
      // Keep last good snapshot.
    }
  };

  void refresh();

  const addUri = async (uri: string) => {
    const api: any = spicetify()?.Platform?.LibraryAPI;
    if (typeof api?.add === 'function') {
      let lastError: any = null;
      for (const shape of [{ uris: [uri] }, { uri }, uri]) {
        try {
          const res = await api.add(shape);
          assertNoSpotifyError(res, 'Could not update library.');
          return;
        } catch (e) { lastError = e; }
      }
      throw lastError || new Error('Could not update library.');
    }
    await cosmosPutUri(uri, true);
  };
  const removeUri = async (uri: string) => {
    const api: any = spicetify()?.Platform?.LibraryAPI;
    if (typeof api?.remove === 'function') {
      let lastError: any = null;
      for (const shape of [{ uris: [uri] }, { uri }, uri]) {
        try {
          const res = await api.remove(shape);
          assertNoSpotifyError(res, 'Could not update library.');
          return;
        } catch (e) { lastError = e; }
      }
      throw lastError || new Error('Could not update library.');
    }
    await cosmosPutUri(uri, false);
  };
  const cosmosPutUri = async (uri: string, add: boolean) => {
    const type = uri.split(':')[1];
    const id = uri.split(':').pop();
    if (type === 'track') {
      if (add) await cosmosPut(`https://api.spotify.com/v1/me/tracks?ids=${encodeURIComponent(id || '')}`, {});
      else await cosmosDel(`https://api.spotify.com/v1/me/tracks?ids=${encodeURIComponent(id || '')}`);
    } else if (type === 'album') {
      if (add) await cosmosPut(`https://api.spotify.com/v1/me/albums?ids=${encodeURIComponent(id || '')}`, {});
      else await cosmosDel(`https://api.spotify.com/v1/me/albums?ids=${encodeURIComponent(id || '')}`);
    } else if (type === 'artist') {
      await cosmosPut('https://api.spotify.com/v1/me/following?type=artist', { ids: [id] });
      if (!add) await cosmosDel('https://api.spotify.com/v1/me/following?type=artist', { ids: [id] });
    } else if (type === 'playlist') {
      await cosmosPut('https://api.spotify.com/v1/playlists/' + id + '/followers', { public: add });
      if (!add) await cosmosDel('https://api.spotify.com/v1/playlists/' + id + '/followers');
    }
  };

  const adapter: LibraryAdapter = {
    getState: () => snapshot,
    subscribe(fn) { listeners.add(fn); return () => listeners.delete(fn); },
    async saveTrack(track: Track) {
      await addUri(track.uri);
      mutationSeq++;
      // Mark the track as liked so views know its state.
      saved.add(track.uri);
      snapshot = { ...snapshot, liked: { ...snapshot.liked, trackCount: snapshot.liked.trackCount + 1 } };
      notify();
    },
    async removeTrack(track: Track) {
      await removeUri(track.uri);
      mutationSeq++;
      // Keep the count and track state in sync.
      saved.delete(track.uri);
      snapshot = { ...snapshot, liked: { ...snapshot.liked, trackCount: Math.max(0, snapshot.liked.trackCount - 1) } };
      notify();
    },
    async saveAlbum(album: Album) {
      await addUri(album.uri);
      mutationSeq++;
      saved.add(album.uri);
      if (!snapshot.albums.some((a) => a.uri === album.uri)) snapshot = { ...snapshot, albums: [{ ...album, isLiked: true }, ...snapshot.albums] };
      notify();
    },
    async removeAlbum(album: Album) {
      await removeUri(album.uri);
      mutationSeq++;
      saved.delete(album.uri);
      snapshot = { ...snapshot, albums: snapshot.albums.filter((a) => a.uri !== album.uri) };
      notify();
    },
    async followArtist(artist: Artist) {
      await addUri(artist.uri);
      mutationSeq++;
      saved.add(artist.uri);
      if (!snapshot.artists.some((a) => a.uri === artist.uri)) snapshot = { ...snapshot, artists: [artist, ...snapshot.artists] };
      notify();
    },
    async unfollowArtist(artist: Artist) {
      await removeUri(artist.uri);
      mutationSeq++;
      saved.delete(artist.uri);
      snapshot = { ...snapshot, artists: snapshot.artists.filter((a) => a.uri !== artist.uri) };
      notify();
    },
    isSaved(uri: string) {
      if (saved.has(uri)) return true;
      if (uri === 'spotify:collection:tracks') return true;
      if (snapshot.albums.some((a) => a.uri === uri)) return true;
      if (snapshot.artists.some((a) => a.uri === uri)) return true;
      if (snapshot.playlists.some((p) => p.uri === uri)) return true;
      return false;
    }
  };
  void lastGood;
  return adapter;
}

import { cosmosPut, cosmosDel } from './fetch';
