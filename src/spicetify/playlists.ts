import type { PlaylistsAdapter } from '../model/adapter';
import type { Playlist, PlaylistDetails, Track } from '../model/types';
import { normalizePlaylist, normalizePlaylistDetails, normalizeTrack, normalizeUser } from '../model/normalize';
import { assertNoSpotifyError, cosmosDel, cosmosGet, cosmosPost, cosmosPut, spicetify } from './fetch';

async function currentUserId(): Promise<string> {
  const sp = spicetify();
  try {
    const apiUser: any = sp?.Platform?.UserAPI;
    if (typeof apiUser?.getUser === 'function') {
      const u = await apiUser.getUser();
      if (u?.username) return String(u.username);
      if (u?.id) return String(u.id);
    }
  } catch {}
  try {
    const me = await cosmosGet<any>('https://api.spotify.com/v1/me');
    if (me?.id) return String(me.id);
  } catch {}
  return '';
}

async function fetchPlaylistRaw(id: string): Promise<any> {
  const sp = spicetify();
  const api: any = sp?.Platform?.PlaylistAPI;
  if (typeof api?.getPlaylist === 'function') {
    try {
      const res = await api.getPlaylist(`spotify:playlist:${id}`);
      if (res && !res.error && (res.metadata || res.contents || res.tracks || res.uri)) return res;
    } catch {}
  }
  return await cosmosGet<any>(`https://api.spotify.com/v1/playlists/${encodeURIComponent(id)}`);
}

function getPlaylistDetailsFromPlatform(raw: any): { playlist: Playlist; trackList: Track[] } | null {
  if (!raw || typeof raw !== 'object') return null;
  if (!raw.metadata && !raw.contents) return null;
  const meta = raw.metadata ?? raw;
  const contents = raw.contents ?? raw.tracks ?? {};
  const items = Array.isArray(contents.items) ? contents.items : [];
  const trackList = items
    .filter((entry: any) => !entry?.type || entry.type === 'track' || entry.type === 'local')
    .map((entry: any) => {
      const rawTrack = entry?.track ? entry.track : entry;
      if (!rawTrack || typeof rawTrack !== 'object') return null;
      const track = normalizeTrack({
        ...rawTrack,
        cover: [rawTrack.album?.cover, rawTrack.album?.images, rawTrack.album?.coverArt, rawTrack.images, rawTrack.coverArt, rawTrack.cover],
        duration: rawTrack.duration?.milliseconds ?? rawTrack.durationMs ?? rawTrack.duration
      });
      return track.uri ? track : null;
    })
    .filter(Boolean) as Track[];
  const ownerRaw = meta.owner ?? {};
  const ownedBySelf = Boolean(
    meta.isOwnedBySelf ?? meta.isOwned ?? (meta.permissions?.canView && meta.owner?.username === 'me')
  );
  const publicValue = typeof meta.isPublic === 'boolean'
    ? meta.isPublic
    : meta.permissions?.isPrivate === false
      ? true
      : undefined;
  const playlist = normalizePlaylist({
    ...meta,
    id: meta.id || idFromUriSafe(meta.uri) || raw.id,
    uri: meta.uri || raw.uri || '',
    description: meta.description ?? meta.descriptionHTML?.replace?.(/<[^>]+>/g, ''),
    images: meta.images ?? meta.cover,
    owner: ownerRaw,
    trackCount: meta.totalLength ?? contents.totalLength ?? trackList.length,
    isOwned: ownedBySelf,
    isPublic: publicValue
  });
  return {
    playlist,
    trackList
  };
}

function idFromUriSafe(uri: unknown): string {
  const value = String(uri ?? '');
  const parts = value.split(':').filter(Boolean);
  return value.startsWith('spotify:playlist:') ? (parts[2] || '') : '';
}

export function createPlaylistsAdapter(): PlaylistsAdapter {
  const api = () => (spicetify() as any)?.Platform?.PlaylistAPI;

  return {
    async getPlaylist(id) {
      const raw = await fetchPlaylistRaw(id);
      const platformDetails = getPlaylistDetailsFromPlatform(raw);
      if (platformDetails) {
        const { playlist, trackList } = platformDetails;
        const owned = Boolean(
          playlist.isOwned ||
          raw?.metadata?.isOwnedBySelf ||
          raw?.metadata?.owner?.username === 'me' ||
          (playlist.uri && raw?.metadata?.permissions?.canAdd && raw?.metadata?.owner?.uri?.includes('spotify:user:'))
        );
        const editable = Boolean(raw?.metadata?.isOwnedBySelf ?? raw?.metadata?.canAdd ?? owned);
        return {
          ...playlist,
          id: playlist.id || id,
          trackList,
          trackCount: raw?.metadata?.totalLength ?? raw?.contents?.totalLength ?? trackList.length,
          editable
        };
      }
      if (raw && raw.tracks?.items) {
        const userId = await currentUserId().catch(() => '');
        const playlist = normalizePlaylist({
          ...raw,
          id: raw.id || id,
          trackCount: raw.tracks?.total ?? raw.tracks.items.length,
          isOwned: Boolean(userId && raw.owner?.id === userId),
          isExternal: Boolean(raw.owner?.id === 'spotify'),
          isPublic: raw.public
        });
        const trackList = (raw.tracks.items || [])
          .map((entry: any) => entry?.track ? normalizeTrack(entry.track) : null)
          .filter(Boolean) as Track[];
        return { ...playlist, trackList, trackCount: trackList.length || playlist.trackCount, editable: playlist.isOwned };
      }
      const details = normalizePlaylistDetails(raw);
      return { ...details, editable: details.isOwned };
    },
    async create(name, description) {
      const fromCreated = (created: any) => {
        const info = created?.metadata ?? created;
        const uri = String(info?.uri || '');
        const id = String(info?.id || (uri.startsWith('spotify:playlist:') ? uri.split(':').pop() : '') || '');
        if (!uri && !id) {
          throw new Error('Spotify did not create the playlist. Check your connection and try again.');
        }
        const base = normalizePlaylist({
          ...info,
          id: id || info?.id,
          uri: uri || undefined,
          description: info?.description ?? description
        });
        return {
          ...base,
          id: id || base.id,
          uri: uri || (id ? `spotify:playlist:${id}` : base.uri),
          name: String(info?.name || name),
          description: description ?? info?.description,
          isOwned: true,
          trackCount: 0,
          isPublic: false
        };
      };
      const pApi = api();
      if (typeof pApi?.createPlaylist === 'function') {
        const created = await pApi.createPlaylist(name, { description: description || '' });
        assertNoSpotifyError(created, 'Could not create playlist.');
        return fromCreated(created);
      }
      const userId = await currentUserId();
      if (!userId) throw new Error('Cannot create a playlist: Spotify user is not available.');
      const created = await cosmosPost<any>(`https://api.spotify.com/v1/users/${encodeURIComponent(userId)}/playlists`, { name, description: description || '', public: false });
      assertNoSpotifyError(created, 'Could not create playlist.');
      return fromCreated(created);
    },
    async updateDetails(id, patch) {
      const pApi = api();
      if (typeof pApi?.updateDetails === 'function') {
        try {
          const res = await pApi.updateDetails(`spotify:playlist:${id}`, patch);
          assertNoSpotifyError(res, 'Could not save playlist.');
          return;
        } catch (e) {
          if (e instanceof Error && /Spotify request failed/.test(e.message)) throw e;
        }
      }
      await cosmosPut(`https://api.spotify.com/v1/playlists/${encodeURIComponent(id)}`, {
        ...(patch.name != null ? { name: patch.name } : {}),
        ...(patch.description != null ? { description: patch.description } : {})
      });
    },
    async addTracks(id, tracks) {
      if (!tracks.length) return;
      const uris = tracks.map((t) => t.uri).filter(Boolean);
      const pApi = api();
      if (typeof pApi?.add === 'function') {
        try {
          const res = await pApi.add(`spotify:playlist:${id}`, uris);
          assertNoSpotifyError(res, 'Could not add tracks to the playlist.');
          return;
        } catch (e) {
          if (e instanceof Error && /Spotify request failed/.test(e.message)) throw e;
        }
      }
      await cosmosPost(`https://api.spotify.com/v1/playlists/${encodeURIComponent(id)}/tracks`, { uris });
    },
    async removeTracks(id, indices) {
      if (!indices.length) return;
      let details: any = null;
      try { details = await fetchPlaylistRaw(id); } catch {}
      const items = details?.tracks?.items ?? [];
      const byIndex = new Map<number, Track>();
      indices.forEach((idx) => {
        const raw = items[idx]?.track;
        if (raw) byIndex.set(idx, normalizeTrack(raw));
      });
      const pApi = api();
      if (typeof pApi?.remove === 'function' && byIndex.size) {
        try {
          const payload = [...byIndex.entries()].map(([position, track]) => ({ uri: track.uri, positions: [position] }));
          const res = await pApi.remove(`spotify:playlist:${id}`, payload);
          assertNoSpotifyError(res, 'Could not remove tracks from the playlist.');
          return;
        } catch (e) {
          if (e instanceof Error && /Spotify request failed/.test(e.message)) throw e;
        }
      }
      if (!byIndex.size) throw new Error('Could not find tracks to remove.');
      const payload = [...byIndex.entries()].map(([position, track]) => ({ uri: track.uri, positions: [position] }));
      await cosmosDel(`https://api.spotify.com/v1/playlists/${encodeURIComponent(id)}/tracks`, { tracks: payload });
    },
    async reorder(id, from, to) {
      if (from === to) return;
      const pApi = api();
      if (typeof pApi?.move === 'function') {
        try {
          const res = await pApi.move(`spotify:playlist:${id}`, from, to);
          assertNoSpotifyError(res, 'Could not reorder the playlist.');
          return;
        } catch (e) {
          if (e instanceof Error && /Spotify request failed/.test(e.message)) throw e;
        }
      }
      const insertBefore = to > from ? to + 1 : to;
      await cosmosPut(`https://api.spotify.com/v1/playlists/${encodeURIComponent(id)}/tracks`, {
        range_start: from,
        insert_before: insertBefore,
        range_length: 1
      });
    },
    async save(id) {
      const uri = `spotify:playlist:${id}`;
      const lib: any = (spicetify() as any)?.Platform?.LibraryAPI;
      if (typeof lib?.add === 'function') {
        const shapes: any[] = [{ uri }, { uris: [uri] }, uri];
        let lastError: any = null;
        for (const shape of shapes) {
          try {
            const res = await lib.add(shape);
            assertNoSpotifyError(res, 'Could not save playlist.');
            return;
          } catch (e) { lastError = e; }
        }
        throw lastError || new Error('Could not save playlist.');
      }
      const userId = await currentUserId();
      await cosmosPut(`https://api.spotify.com/v1/playlists/${encodeURIComponent(id)}/followers`, { public: true });
      void userId;
    },
    async unsave(id) {
      const uri = `spotify:playlist:${id}`;
      const lib: any = (spicetify() as any)?.Platform?.LibraryAPI;
      if (typeof lib?.remove === 'function') {
        const shapes: any[] = [{ uri }, { uris: [uri] }, uri];
        let lastError: any = null;
        for (const shape of shapes) {
          try {
            const res = await lib.remove(shape);
            assertNoSpotifyError(res, 'Could not remove playlist from library.');
            return;
          } catch (e) { lastError = e; }
        }
        throw lastError || new Error('Could not remove playlist from library.');
      }
      await cosmosDel(`https://api.spotify.com/v1/playlists/${encodeURIComponent(id)}/followers`);
    },
    async getLiked() {
      const sp = spicetify();
      const libApi: any = sp?.Platform?.LibraryAPI;
      const toTrack = (entry: any): Track | null => {
        const raw = entry?.track ? entry.track : entry;
        if (!raw || typeof raw !== 'object') return null;
        const track = normalizeTrack({ ...raw, isLiked: true });
        return track.uri ? { ...track, isLiked: true } : null;
      };

      let trackList: Track[] | null = null;
      let total = 0;

      // Spotify's own Library API is the canonical source for Liked Songs.
      if (typeof libApi?.getTracks === 'function') {
        for (const request of [{ limit: 9999999, offset: 0 }, { limit: 9999999 }, {}]) {
          try {
            const res = await libApi.getTracks(request);
            const list = Array.isArray(res) ? res : res?.items;
            if (!Array.isArray(list)) continue;
            const tracks = list.map(toTrack).filter(Boolean) as Track[];
            trackList = tracks;
            total = Number(
              res?.totalLength ?? res?.unfilteredTotalLength ?? res?.total ?? tracks.length
            ) || tracks.length;
            break;
          } catch {}
        }
      }

      // Fall back to the Web API with paging when LibraryAPI is absent or fails.
      if (!trackList) {
        try {
          const all: Track[] = [];
          let offset = 0;
          let reportedTotal = 0;
          do {
            const raw = await cosmosGet<any>(`https://api.spotify.com/v1/me/tracks?limit=50&offset=${offset}`);
            const items = raw?.items ?? [];
            const page = items.map(toTrack).filter(Boolean) as Track[];
            all.push(...page);
            reportedTotal = Number(raw?.total ?? all.length) || all.length;
            offset += items.length;
            if (!items.length || offset >= reportedTotal || offset >= 100000) break;
          } while (true);
          trackList = all;
          total = reportedTotal || all.length;
        } catch (e) {
          // Last fallback: Spotify's internal playlist view for the collection URI.
          const pApi: any = sp?.Platform?.PlaylistAPI;
          if (typeof pApi?.getPlaylist === 'function') {
            const raw = await pApi.getPlaylist('spotify:collection:tracks').catch(() => null);
            const items = raw?.tracks?.items ?? raw?.items ?? raw?.contents?.items ?? [];
            if (Array.isArray(items)) {
              trackList = items.map(toTrack).filter(Boolean) as Track[];
              total = Number(raw?.tracks?.total ?? raw?.total ?? trackList.length) || trackList.length;
            }
          }
          if (!trackList) throw e;
        }
      }

      let owner = { id: '', uri: '', name: 'You', avatar: '' };
      try {
        const apiUser: any = sp?.Platform?.UserAPI;
        const me = typeof apiUser?.getUser === 'function'
          ? await apiUser.getUser()
          : await cosmosGet<any>('https://api.spotify.com/v1/me');
        if (me) {
          const user = normalizeUser({
            ...me,
            name: me.displayName ?? me.display_name ?? me.name ?? me.username ?? me.id,
            avatar: me.images ?? me.avatar,
            followers: me.followers?.total ?? me.followers
          });
          owner = { id: user.id, uri: user.uri, name: user.name, avatar: user.avatar };
        }
      } catch {}

      return {
        id: 'liked',
        uri: 'spotify:collection:tracks',
        name: 'Liked Songs',
        owner,
        cover: '',
        trackCount: total || trackList.length,
        isOwned: true,
        isLiked: true,
        editable: false,
        trackList
      };
    },
    async getLocal() {
      const sp = spicetify();
      const localApi: any = sp?.Platform?.LocalFilesAPI;
      if (!localApi) return [];
      try {
        const raw = typeof localApi.getTracks === 'function' ? await localApi.getTracks() : typeof localApi.getLocalFiles === 'function' ? await localApi.getLocalFiles() : [];
        const list = Array.isArray(raw) ? raw : raw?.items ?? [];
        return list.map((t: any) => normalizeTrack({ ...t, isLocal: true, album: t.album || { name: 'Local files' } }));
      } catch {
        return [];
      }
    }
  };
}

export type { PlaylistDetails };
