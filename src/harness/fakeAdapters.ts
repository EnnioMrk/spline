import type {
  SplineAdapters, PlayerAdapter, QueueAdapter, LibraryAdapter, PlaylistsAdapter, CatalogAdapter,
  HomeAdapter, SearchAdapter, LyricsAdapter, UserAdapter, PlatformAdapter, WindowAdapter, WindowState, Unsubscribe
} from '../model/adapter';
import type {
  Album, AlbumDetails, Artist, ArtistDetails, HomeData, LibraryData, Lyrics, PlaybackState,
  Playlist, PlaylistDetails, QueueItem, QueueState, SearchItem, SearchResultSet, Track, User
} from '../model/types';
import { createFixtures, makeLyrics, makeSearchItems, type Fixtures } from './fixtures';

export interface FakeOptions {
  worstCase?: boolean;
  scenario?: 'normal' | 'empty' | 'error' | 'signedout';
}

function makeEmitter<T>() {
  const listeners = new Set<(v: T) => void>();
  return {
    subscribe(fn: (v: T) => void): Unsubscribe {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    emit(v: T) {
      listeners.forEach((fn) => {
        try { fn(v); } catch { /* listener errors must not break the adapter */ }
      });
    }
  };
}

function cloneTrack(t: Track): Track {
  return { ...t, artists: t.artists.map((a) => ({ ...a })), album: { ...t.album } };
}

function listForContext(fx: Fixtures, detailPlaylists: Map<string, PlaylistDetails>, likedTracks: Track[], contextUri?: string): Track[] {
  if (!contextUri) return [];
  if (contextUri === 'spotify:collection:tracks') return likedTracks;
  if (contextUri.startsWith('spotify:playlist:')) {
    const id = contextUri.split(':').pop()!;
    return detailPlaylists.get(id)?.trackList || [];
  }
  if (contextUri.startsWith('spotify:album:')) {
    const id = contextUri.split(':').pop()!;
    return fx.albumDetails.get(id)?.trackList || [];
  }
  if (contextUri.startsWith('spotify:artist:')) {
    const id = contextUri.split(':').pop()!;
    return fx.artistDetails.get(id)?.popularTracks || [];
  }
  return [];
}

function contextName(fx: Fixtures, detailPlaylists: Map<string, PlaylistDetails>, contextUri?: string): string {
  if (!contextUri) return '';
  if (contextUri === 'spotify:collection:tracks') return 'Liked Songs';
  const id = contextUri.split(':').pop()!;
  return detailPlaylists.get(id)?.name || fx.albumDetails.get(id)?.name || fx.artistDetails.get(id)?.name || fx.home.mixes.find((m) => m.id === id)?.name || '';
}

export function createFakeAdapters(options: FakeOptions = {}): SplineAdapters & { __fixtures: Fixtures } {
  const fx = createFixtures(Boolean(options.worstCase));
  const scenario = options.scenario || 'normal';
  const allTracks = [...fx.tracks, ...fx.localTracks];
  const findTrack = (uri: string): Track | undefined => allTracks.find((t) => t.uri === uri);
  const now = () => performance.now();

  // ---------- Library state ----------
  const likedUris = new Set(fx.likedTracks.map((t) => t.uri));
  const likedList: Track[] = fx.likedTracks.map(cloneTrack);
  const albumUris = new Set(fx.albums.slice(0, 4).map((a) => a.uri));
  const artistUris = new Set(fx.artists.slice(0, 3).map((a) => a.uri));
  const savedPlaylistUris = new Set(fx.playlists.slice(0, 3).map((p) => p.uri));
  const libraryPlaylists: Playlist[] = fx.playlists.slice(0, 3).map((p) => ({ ...p }));
  const libraryAlbums: Album[] = fx.albums.slice(0, 4).map((a) => ({ ...a, isLiked: true }));
  const libraryArtists: Artist[] = fx.artists.slice(0, 3).map((a) => ({ ...a }));
  const libraryEmitter = makeEmitter<LibraryData>();
  let librarySnapshot: LibraryData;

  const buildLikedPlaylist = (): Playlist => ({
    id: 'liked',
    uri: 'spotify:collection:tracks',
    name: 'Liked Songs',
    owner: fx.profile,
    cover: '',
    trackCount: likedList.length,
    isOwned: true,
    isLiked: true
  });

  const rebuildLibrary = () => {
    librarySnapshot = {
      liked: buildLikedPlaylist(),
      playlists: libraryPlaylists.map((p) => ({ ...p })),
      albums: libraryAlbums.map((a) => ({ ...a })),
      artists: libraryArtists.map((a) => ({ ...a })),
      localFiles: scenario === 'empty' ? [] : fx.localTracks.map(cloneTrack)
    };
    libraryEmitter.emit(librarySnapshot);
  };
  rebuildLibrary();

  const library: LibraryAdapter = {
    getState: () => librarySnapshot,
    subscribe: (fn) => libraryEmitter.subscribe(fn),
    async saveTrack(track) {
      if (!likedUris.has(track.uri)) {
        likedUris.add(track.uri);
        likedList.push({ ...cloneTrack(track), isLiked: true });
      }
      rebuildLibrary();
    },
    async removeTrack(track) {
      likedUris.delete(track.uri);
      const i = likedList.findIndex((t) => t.uri === track.uri);
      if (i >= 0) likedList.splice(i, 1);
      rebuildLibrary();
    },
    async saveAlbum(album) {
      if (!albumUris.has(album.uri)) {
        albumUris.add(album.uri);
        libraryAlbums.unshift({ ...album, isLiked: true });
      }
      rebuildLibrary();
    },
    async removeAlbum(album) {
      albumUris.delete(album.uri);
      const i = libraryAlbums.findIndex((a) => a.uri === album.uri);
      if (i >= 0) libraryAlbums.splice(i, 1);
      rebuildLibrary();
    },
    async followArtist(artist) {
      if (!artistUris.has(artist.uri)) {
        artistUris.add(artist.uri);
        libraryArtists.unshift({ ...artist });
      }
      rebuildLibrary();
    },
    async unfollowArtist(artist) {
      artistUris.delete(artist.uri);
      const i = libraryArtists.findIndex((a) => a.uri === artist.uri);
      if (i >= 0) libraryArtists.splice(i, 1);
      rebuildLibrary();
    },
    isSaved(uri) {
      return likedUris.has(uri) || albumUris.has(uri) || artistUris.has(uri) || savedPlaylistUris.has(uri);
    }
  };

  // ---------- Queue state ----------
  const queueEmitter = makeEmitter<QueueState>();
  const initialQueueItems: QueueItem[] = [fx.tracks[1], fx.tracks[2], fx.tracks[10], fx.tracks[20], fx.tracks[27], fx.tracks[3]].map((t, i) => ({ queueId: `q-next-${i}-${t.id}`, track: cloneTrack(t) }));
  let queueState: QueueState = {
    current: { queueId: `q-current-${fx.tracks[0].id}`, track: cloneTrack(fx.tracks[0]) },
    previous: [],
    next: initialQueueItems,
    contextName: 'Glass Hours',
    contextUri: fx.tracks[0].album.uri,
    loading: scenario === 'empty' ? false : false,
    canReorder: true,
    canUndoRemove: true
  };
  let queueSeq = 0;
  let lastRemoved: { item: QueueItem; index: number } | null = null;
  const queueEmitterNotify = () => queueEmitter.emit(queueState);
  const queue: QueueAdapter = {
    getState: () => queueState,
    subscribe: (fn) => queueEmitter.subscribe(fn),
    add(track, position) {
      const item: QueueItem = { queueId: `q-added-${queueSeq++}-${track.id}`, track: cloneTrack(track) };
      queueState = {
        ...queueState,
        next: position === 'next' ? [item, ...queueState.next] : [...queueState.next, item]
      };
      queueEmitterNotify();
    },
    remove(queueId) {
      const index = queueState.next.findIndex((i) => i.queueId === queueId);
      if (index < 0) return;
      const item = queueState.next[index];
      lastRemoved = { item, index };
      queueState = { ...queueState, next: queueState.next.filter((i) => i.queueId !== queueId) };
      queueEmitterNotify();
    },
    reorder(from, to) {
      if (scenario === 'error') return false;
      const next = [...queueState.next];
      if (from < 0 || from >= next.length || to < 0 || to >= next.length) return false;
      const [item] = next.splice(from, 1);
      next.splice(to, 0, item);
      queueState = { ...queueState, next };
      queueEmitterNotify();
      return true;
    },
    undoRemove(item) {
      if (!lastRemoved || lastRemoved.item.queueId !== item.queueId) return false;
      const next = [...queueState.next];
      const index = Math.max(0, Math.min(next.length, item.index));
      next.splice(index, 0, lastRemoved.item);
      queueState = { ...queueState, next };
      lastRemoved = null;
      queueEmitterNotify();
      return true;
    }
  };

  // ---------- Player ----------
  const playerEmitter = makeEmitter<PlaybackState>();
  let anchorProgress = 42000;
  let anchorTime = now();
  let playing = false;
  let playerState: PlaybackState = {
    track: cloneTrack(fx.tracks[0]),
    paused: true,
    loading: false,
    buffering: false,
    progressMs: anchorProgress,
    durationMs: fx.tracks[0].durationMs,
    volume: 0.72,
    muted: false,
    shuffle: false,
    repeat: 'off',
    context: { uri: fx.tracks[0].album.uri, name: fx.tracks[0].album.name, type: 'album' }
  };
  const playerNotify = () => playerEmitter.emit(playerState);
  const setPlayer = (patch: Partial<PlaybackState>) => {
    playerState = { ...playerState, ...patch };
    playerNotify();
  };
  const getProgress = () => {
    if (playerState.paused) return Math.min(playerState.durationMs || anchorProgress, Math.max(0, anchorProgress));
    const p = anchorProgress + (now() - anchorTime);
    return Math.max(0, Math.min(playerState.durationMs || p, p));
  };
  const setTrack = (track: Track, contextUri?: string, autoplay = true) => {
    anchorProgress = 0;
    anchorTime = now();
    playing = autoplay;
    const ctxUri = contextUri || track.album.uri;
    const ctx = ctxUri ? { uri: ctxUri, name: contextName(fx, playlistDetails, ctxUri) || track.album.name, type: ctxUri.split(':')[1] || 'album' } : null;
    playerState = {
      ...playerState,
      track: cloneTrack(track),
      paused: !autoplay,
      progressMs: 0,
      durationMs: track.durationMs,
      loading: false,
      buffering: false,
      context: ctx
    };
    playerNotify();
  };

  const advanceInQueue = (direction: 1 | -1) => {
    const old = playerState.track;
    if (direction === 1) {
      if (queueState.next.length) {
        const [nextItem, ...rest] = queueState.next;
        const prevItem: QueueItem = { queueId: `q-prev-${queueSeq++}`, track: old ? cloneTrack(old) : nextItem.track };
        queueState = {
          ...queueState,
          previous: [prevItem, ...queueState.previous].slice(-20),
          current: nextItem,
          next: rest
        };
      } else {
        const list = listForContext(fx, playlistDetails, likedList, playerState.context?.uri);
        const curIdx = old ? list.findIndex((t) => t.uri === old.uri) : -1;
        const nextTrack = curIdx >= 0 ? list[curIdx + 1] : list[0];
        if (!nextTrack) {
          let autoplay = true;
          try {
            const stored = platform.getStorage<{ autoplay?: boolean }>('spline:settings:v1', {});
            autoplay = stored.autoplay !== false;
          } catch {}
          const candidates = allTracks.filter((t) => t.uri !== old?.uri);
          const pick = candidates[Math.floor(Math.random() * candidates.length)];
          if (autoplay && pick && old) {
            queueState = {
              ...queueState,
              previous: [{ queueId: `q-prev-${queueSeq++}`, track: cloneTrack(old) }, ...queueState.previous].slice(-20),
              current: { queueId: `q-auto-${queueSeq++}`, track: cloneTrack(pick) },
              next: [],
              contextUri: pick.album.uri,
              contextName: pick.album.name
            };
            queueEmitterNotify();
            setTrack(pick, pick.album.uri, true);
            return;
          }
          anchorProgress = playerState.durationMs;
          anchorTime = now();
          playing = false;
          playerState = { ...playerState, paused: true, progressMs: anchorProgress };
          playerNotify();
          return;
        }
        queueState = {
          ...queueState,
          previous: old ? [{ queueId: `q-prev-${queueSeq++}`, track: cloneTrack(old) }, ...queueState.previous].slice(-20) : queueState.previous,
          current: { queueId: `q-cur-${queueSeq++}`, track: cloneTrack(nextTrack) },
          contextName: contextName(fx, playlistDetails, playerState.context?.uri),
          contextUri: playerState.context?.uri || ''
        };
      }
      queueEmitterNotify();
      setTrack(queueState.current!.track, queueState.contextUri || queueState.current!.track.album.uri, true);
    } else {
      if (queueState.previous.length) {
        const [prevItem, ...restPrev] = queueState.previous;
        const curItem = queueState.current;
        queueState = {
          ...queueState,
          previous: restPrev,
          current: prevItem,
          next: curItem ? [curItem, ...queueState.next] : queueState.next
        };
      } else {
        const list = listForContext(fx, playlistDetails, likedList, playerState.context?.uri);
        const curIdx = old ? list.findIndex((t) => t.uri === old.uri) : -1;
        const prevTrack = curIdx > 0 ? list[curIdx - 1] : null;
        if (!prevTrack) {
          anchorProgress = 0;
          anchorTime = now();
          playerState = { ...playerState, progressMs: 0 };
          playerNotify();
          return;
        }
        queueState = {
          ...queueState,
          current: { queueId: `q-cur-${queueSeq++}`, track: cloneTrack(prevTrack) },
          next: old ? [{ queueId: `q-next-${queueSeq++}`, track: cloneTrack(old) }, ...queueState.next] : queueState.next
        };
      }
      queueEmitterNotify();
      setTrack(queueState.current!.track, queueState.contextUri || queueState.current!.track.album.uri, true);
    }
  };

  const player: PlayerAdapter = {
    getState: () => playerState,
    subscribe: (fn) => playerEmitter.subscribe(fn),
    play() {
      if (!playerState.track) return;
      anchorProgress = getProgress();
      anchorTime = now();
      playing = true;
      setPlayer({ paused: false });
    },
    pause() {
      anchorProgress = getProgress();
      anchorTime = now();
      playing = false;
      setPlayer({ paused: true, progressMs: anchorProgress });
    },
    togglePlay() {
      if (playerState.paused) this.play(); else this.pause();
    },
    next() {
      advanceInQueue(1);
    },
    back() {
      if (getProgress() > 3000) {
        anchorProgress = 0; anchorTime = now();
        setPlayer({ progressMs: 0 });
        return;
      }
      advanceInQueue(-1);
    },
    seek(ms) {
      const clamped = Math.max(0, Math.min(playerState.durationMs || ms, ms));
      anchorProgress = clamped;
      anchorTime = now();
      setPlayer({ progressMs: clamped });
    },
    setVolume(v) {
      const volume = Math.max(0, Math.min(1, v));
      setPlayer({ volume, muted: volume > 0 ? false : playerState.muted });
    },
    toggleMute() {
      setPlayer({ muted: !playerState.muted });
    },
    setShuffle(on) {
      setPlayer({ shuffle: on });
    },
    setRepeat(mode) {
      setPlayer({ repeat: mode });
    },
    setLiked(uri, liked) {
      if (liked) likedUris.add(uri); else likedUris.delete(uri);
      rebuildLibrary();
    },
    playUri(uri, contextUri) {
      let track = findTrack(uri);
      let ctxUri = contextUri || (track ? track.album.uri : '');
      const isContextUri = !track && /^spotify:(playlist|album|artist|collection):/.test(uri);
      if (!track && isContextUri) {
        ctxUri = uri;
        const list = listForContext(fx, playlistDetails, likedList, ctxUri);
        track = list[0];
      }
      if (!track) return;
      const old = playerState.track;
      const list = listForContext(fx, playlistDetails, likedList, ctxUri);
      const idx = list.findIndex((t) => t.uri === track!.uri);
      const nextItems = idx >= 0 ? list.slice(idx + 1).map((t, i) => ({ queueId: `q-ctx-${queueSeq++}-${i}`, track: cloneTrack(t) })) : [];
      queueState = {
        ...queueState,
        current: { queueId: `q-current-${queueSeq++}-${track.id}`, track: cloneTrack(track) },
        previous: old ? [{ queueId: `q-prev-${queueSeq++}`, track: cloneTrack(old) }, ...queueState.previous].slice(-20) : queueState.previous,
        next: nextItems,
        contextUri: ctxUri,
        contextName: contextName(fx, playlistDetails, ctxUri) || track.album.name
      };
      queueEmitterNotify();
      setTrack(track, ctxUri, true);
    },
    getProgressMs: getProgress,
    getDurationMs() {
      return playerState.durationMs;
    },
    getLiked(uri) {
      return likedUris.has(uri);
    }
  };

  // Progress timer for the harness player.
  const timer = window.setInterval(() => {
    if (playerState.paused || !playerState.track) return;
    if (getProgress() >= playerState.durationMs) {
      advanceInQueue(1);
    }
  }, 500);

  // ---------- Playlists ----------
  const playlistDetails = new Map<string, PlaylistDetails>();
  for (const [id, d] of fx.playlistDetails) playlistDetails.set(id, { ...d, trackList: d.trackList.map(cloneTrack) });
  let playlistSeq = 0;
  const playlists: PlaylistsAdapter = {
    async getPlaylist(id) {
      if (scenario === 'error') throw new Error('Could not load playlist.');
      const d = playlistDetails.get(id);
      if (!d) throw new Error('Playlist not found');
      return { ...d, trackList: d.trackList.map(cloneTrack), trackCount: d.trackList.length, editable: d.isOwned };
    },
    async create(name, description) {
      const id = `new-playlist-${++playlistSeq}`;
      const owner = fx.profile;
      const playlist: Playlist = {
        id,
        uri: `spotify:playlist:${id}`,
        name,
        description,
        owner: { id: owner.id, uri: owner.uri, name: owner.name, avatar: owner.avatar },
        cover: `data:image/svg+xml;utf8,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="400" height="400"><rect width="400" height="400" fill="#101a33"/><text x="28" y="365" font-family="Inter,sans-serif" font-size="34" font-weight="700" fill="#9dbbff">${name.slice(0, 16)}</text></svg>`)}`,
        trackCount: 0,
        isOwned: true,
        isPublic: false
      };
      playlistDetails.set(id, { ...playlist, trackList: [], editable: true });
      libraryPlaylists.unshift({ ...playlist });
      savedPlaylistUris.add(playlist.uri);
      rebuildLibrary();
      return playlist;
    },
    async updateDetails(id, patch) {
      const d = playlistDetails.get(id);
      if (!d) throw new Error('Playlist not found');
      const next = { ...d, name: patch.name ?? d.name, description: patch.description ?? d.description };
      playlistDetails.set(id, next);
      const lp = libraryPlaylists.find((p) => p.id === id);
      if (lp) { lp.name = next.name; lp.description = next.description; }
      rebuildLibrary();
    },
    async addTracks(id, tracks) {
      const d = playlistDetails.get(id);
      if (!d) throw new Error('Playlist not found');
      if (scenario === 'error') throw new Error('Could not add tracks to this playlist.');
      const next = { ...d, trackList: [...d.trackList, ...tracks.map(cloneTrack)], trackCount: d.trackList.length + tracks.length };
      playlistDetails.set(id, next);
      const lp = libraryPlaylists.find((p) => p.id === id);
      if (lp) { lp.trackCount = next.trackList.length; lp.durationMs = next.trackList.reduce((a, t) => a + t.durationMs, 0); }
      rebuildLibrary();
    },
    async removeTracks(id, indices) {
      const d = playlistDetails.get(id);
      if (!d) throw new Error('Playlist not found');
      const removeSet = new Set(indices);
      const nextList = d.trackList.filter((_, i) => !removeSet.has(i));
      playlistDetails.set(id, { ...d, trackList: nextList, trackCount: nextList.length });
      const lp = libraryPlaylists.find((p) => p.id === id);
      if (lp) { lp.trackCount = nextList.length; lp.durationMs = nextList.reduce((a, t) => a + t.durationMs, 0); }
      rebuildLibrary();
    },
    async reorder(id, from, to) {
      const d = playlistDetails.get(id);
      if (!d) throw new Error('Playlist not found');
      const list = [...d.trackList];
      if (from < 0 || from >= list.length || to < 0 || to >= list.length) return;
      const [t] = list.splice(from, 1);
      list.splice(to, 0, t);
      playlistDetails.set(id, { ...d, trackList: list });
    },
    async save(id) {
      const d = playlistDetails.get(id) || (fx.playlists.find((p) => p.id === id) ? { ...fx.playlists.find((p) => p.id === id)!, trackList: [], editable: false } : null);
      if (!d) throw new Error('Playlist not found');
      if (!playlistDetails.has(id)) playlistDetails.set(id, d as PlaylistDetails);
      if (!savedPlaylistUris.has(d.uri)) {
        savedPlaylistUris.add(d.uri);
        libraryPlaylists.unshift({ ...d, isLiked: true } as Playlist);
      }
      rebuildLibrary();
    },
    async unsave(id) {
      const d = playlistDetails.get(id);
      if (d) savedPlaylistUris.delete(d.uri);
      const i = libraryPlaylists.findIndex((p) => p.id === id);
      if (i >= 0) {
        savedPlaylistUris.delete(libraryPlaylists[i].uri);
        libraryPlaylists.splice(i, 1);
      }
      rebuildLibrary();
    },
    async getLiked() {
      if (scenario === 'error') throw new Error('Could not load Liked Songs.');
      if (scenario === 'empty') {
        return {
          id: 'liked', uri: 'spotify:collection:tracks', name: 'Liked Songs', description: undefined,
          owner: fx.profile, cover: '', trackCount: 0, isOwned: true, isLiked: true, editable: false, trackList: []
        };
      }
      return {
        id: 'liked',
        uri: 'spotify:collection:tracks',
        name: 'Liked Songs',
        owner: fx.profile,
        cover: '',
        trackCount: likedList.length,
        isOwned: true,
        isLiked: true,
        editable: false,
        trackList: likedList.map((t) => ({ ...cloneTrack(t), isLiked: true }))
      };
    },
    async getLocal() {
      if (scenario === 'error') throw new Error('Local files are not available.');
      return fx.localTracks.map(cloneTrack);
    }
  };

  // ---------- Catalog ----------
  const catalog: CatalogAdapter = {
    async getAlbum(id) {
      if (scenario === 'error') throw new Error('Could not load album.');
      const d = fx.albumDetails.get(id);
      if (!d) throw new Error('Album not found');
      return { ...d, trackList: d.trackList.map(cloneTrack), discs: d.discs?.map((disc) => ({ title: disc.title, tracks: disc.tracks.map(cloneTrack) })) };
    },
    async getArtist(id) {
      if (scenario === 'error') throw new Error('Could not load artist.');
      const d = fx.artistDetails.get(id);
      if (!d) throw new Error('Artist not found');
      return {
        ...d,
        popularTracks: d.popularTracks.map(cloneTrack),
        albums: d.albums.map((a) => ({ ...a })),
        singles: d.singles.map((a) => ({ ...a }))
      };
    },
    async getTrack(id) {
      return fx.trackById.get(id) ? cloneTrack(fx.trackById.get(id)!) : null;
    }
  };

  // ---------- Home ----------
  const home: HomeAdapter = {
    async getHome() {
      await new Promise((r) => setTimeout(r, 160));
      if (scenario === 'error') throw new Error('Home feed failed to load.');
      if (scenario === 'empty') return { mixes: [], shelves: [], sourceChoices: [] };
      const hintSeen = adaptersRef.platform.getStorage<boolean>('spline:hintHidden:v1', false);
      return { ...fx.home, hintSeen };
    },
    async startBlend(sourceId) {
      await new Promise((r) => setTimeout(r, 220));
      if (scenario === 'error') return { started: false, message: 'Blend source is not available.' };
      const source = fx.home.sourceChoices.find((s) => s.id === sourceId);
      if (!source) return { started: false, message: 'Choose a source first.' };
      if (sourceId.includes('late-night')) {
        const list = playlistDetails.get('late-night')?.trackList || [];
        if (list[0]) { player.playUri(list[0].uri, 'spotify:playlist:late-night'); return { started: true }; }
      }
      if (sourceId.includes('focus')) {
        const list = playlistDetails.get('focus-flow')?.trackList || [];
        if (list[0]) { player.playUri(list[0].uri, 'spotify:playlist:focus-flow'); return { started: true }; }
      }
      const track = fx.artistDetails.get('nova')?.popularTracks[0] || fx.tracks[0];
      player.playUri(track.uri, 'spotify:artist:nova');
      return { started: true };
    }
  };

  // ---------- Search ----------
  const searchItemOf = (type: string, id: string): SearchItem | null => {
    if (type === 'artist') {
      const a = fx.artists.find((x) => x.id === id);
      return a ? { id: a.id, uri: a.uri, type: 'artist', title: a.name, subtitle: 'Artist', cover: a.avatar, round: true } : null;
    }
    if (type === 'album') {
      const a = fx.albums.find((x) => x.id === id);
      return a ? { id: a.id, uri: a.uri, type: 'album', title: a.name, subtitle: `${a.year} • ${a.artists[0].name}`, cover: a.cover, round: false } : null;
    }
    return fx.tracks.find((x) => x.id === id) ? (makeSearchItems(fx, fx.trackById.get(id)!.name, 'songs')[0] || null) : null;
  };
  let history: { recentQueries: string[]; recentItems: SearchItem[] } = {
    recentQueries: ['Nova Hart', 'Glass Hours'],
    recentItems: [searchItemOf('artist', 'nova'), searchItemOf('album', 'glass-hours')].filter(Boolean) as SearchItem[]
  };
  const search: SearchAdapter = {
    search(query, filter, signal) {
      return new Promise<SearchResultSet>((resolve, reject) => {
        if (scenario === 'error') {
          setTimeout(() => reject(new Error('Search failed.')), 260);
          return;
        }
        const t = setTimeout(() => {
          if (signal?.aborted) { reject(new DOMException('Aborted', 'AbortError')); return; }
          const mapFilter = filter === 'all' ? 'all' : filter;
          const items = makeSearchItems(fx, query, mapFilter);
          resolve({
            items,
            partialWarning: query.toLowerCase().includes('partial') ? 'Some result types could not be loaded from Spotify.' : undefined,
            source: 'harness'
          });
        }, 260);
        signal?.addEventListener('abort', () => {
          clearTimeout(t);
          reject(new DOMException('Aborted', 'AbortError'));
        }, { once: true });
      });
    },
    getHistory() {
      return { recentQueries: [...history.recentQueries], recentItems: [...history.recentItems] };
    },
    addHistory(query, item) {
      const q = query.trim();
      if (q) {
        history.recentQueries = [q, ...history.recentQueries.filter((x) => x !== q)].slice(0, 6);
      }
      if (item) {
        history.recentItems = [item, ...history.recentItems.filter((x) => x.uri !== item.uri)].slice(0, 6);
      }
    },
    clearHistory() {
      history = { recentQueries: [], recentItems: [] };
    }
  };

  // ---------- Lyrics ----------
  const lyricsAdapter: LyricsAdapter = {
    async getLyrics(track) {
      await new Promise((r) => setTimeout(r, 260));
      return makeLyrics(track);
    },
    getProviders() {
      return [{ id: 'spotify', label: 'Spotify' }];
    },
    async reportLyrics(payload) {
      await new Promise((r) => setTimeout(r, 200));
      if (!payload.trackUri) throw new Error('Missing track.');
    }
  };

  // ---------- User ----------
  const userAdapter: UserAdapter = {
    async getProfile() {
      await new Promise((r) => setTimeout(r, 90));
      if (scenario === 'signedout') throw new Error('Not signed in.');
      if (scenario === 'error') throw new Error('Could not load your profile.');
      return { ...fx.profile };
    }
  };

  // ---------- Platform ----------
  const memoryStore = new Map<string, string>();
  const platform: PlatformAdapter = {
    getInfo() {
      return {
        name: options.worstCase ? 'Browser harness (worst case)' : 'Browser harness',
        spotifyVersion: '1.2.99-fake',
        spicetifyVersion: '0.1.0-harness',
        capabilities: {
          userSearch: true,
          audioOutput: false,
          autoplay: true,
          queueReorder: true,
          queueUndoExact: true,
          lyricsReport: true,
          localFiles: true
        },
        native: false
      };
    },
    openExternal(url) {
      (window as any).__spLastExternal = url;
      try { console.info('[harness] openExternal', url); } catch {}
    },
    async copyText(text) {
      (window as any).__spLastCopied = text;
      try {
        if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(text);
        else throw new Error('no clipboard');
      } catch {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        try { document.execCommand('copy'); } catch {}
        document.body.removeChild(ta);
      }
    },
    getStorage<T>(key: string, fallback: T): T {
      try {
        const raw = window.localStorage.getItem(`spline:harness:${key}`) ?? memoryStore.get(key) ?? null;
        if (raw == null) return fallback;
        return JSON.parse(raw) as T;
      } catch {
        return fallback;
      }
    },
    setStorage<T>(key: string, value: T): void {
      try {
        const raw = JSON.stringify(value);
        window.localStorage.setItem(`spline:harness:${key}`, raw);
        memoryStore.set(key, raw);
      } catch {
        memoryStore.set(key, JSON.stringify(value));
      }
    }
  };

  // ---------- Window ----------
  const windowEmitter = makeEmitter<WindowState>();
  let fakeMaximized = false;
  let fakeFullScreen = false;
  const windowState = (): WindowState => ({ isMaximized: fakeMaximized, isFullScreen: fakeFullScreen });
  const recordWindowAction = (action: string) => {
    try { (window as any).__spWindowLastAction = action; } catch {}
  };
  const windowAdapter: WindowAdapter = {
    minimize() {
      recordWindowAction('minimize');
    },
    toggleMaximize() {
      fakeMaximized = !fakeMaximized;
      recordWindowAction(fakeMaximized ? 'maximize' : 'restore');
      windowEmitter.emit(windowState());
    },
    close() {
      recordWindowAction('close');
    },
    isMaximized() {
      return fakeMaximized;
    },
    isFullScreen() {
      return fakeFullScreen;
    },
    subscribe(listener) {
      return windowEmitter.subscribe(listener);
    },
    setNativeButtonsVisible(visible) {
      try { (window as any).__spNativeButtonsVisible = visible; } catch {}
    }
  };

  const adaptersRef: SplineAdapters = {
    player, queue, library, playlists, catalog, home, search, lyrics: lyricsAdapter, user: userAdapter, platform, window: windowAdapter
  };
  return { ...adaptersRef, __fixtures: fx, __dispose: () => window.clearInterval(timer) } as any;
}
