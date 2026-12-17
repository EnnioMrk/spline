import { beforeAll, describe, it, expect } from 'vitest';
import { createFakeAdapters } from '../src/harness/fakeAdapters';

class MemoryStorage {
  map = new Map<string, string>();
  getItem(k: string) { return this.map.has(k) ? this.map.get(k)! : null; }
  setItem(k: string, v: string) { this.map.set(k, String(v)); }
  removeItem(k: string) { this.map.delete(k); }
  clear() { this.map.clear(); }
}

beforeAll(() => {
  if (!(globalThis as any).window) {
    const storage = new MemoryStorage();
    (globalThis as any).window = {
      localStorage: storage,
      setInterval: globalThis.setInterval.bind(globalThis),
      clearInterval: globalThis.clearInterval.bind(globalThis),
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis)
    };
  }
});

function make(options?: any) {
  const adapters = createFakeAdapters(options);
  return adapters as any;
}

describe('fake adapters implement the full adapter contract', () => {
  it('controls playback and context playback', () => {
    const a = make();
    try {
      const s0 = a.player.getState();
      expect(s0.track?.id).toBe('glass-01-word');
      expect(s0.paused).toBe(true);
      expect(s0.durationMs).toBe(s0.track?.durationMs);
      a.player.togglePlay();
      expect(a.player.getState().paused).toBe(false);
      a.player.seek(120000);
      expect(a.player.getProgressMs()).toBeGreaterThanOrEqual(120000);
      a.player.setVolume(0.5);
      expect(a.player.getState().volume).toBe(0.5);
      a.player.toggleMute();
      expect(a.player.getState().muted).toBe(true);
      a.player.toggleMute();
      expect(a.player.getState().muted).toBe(false);
      a.player.setShuffle(true);
      expect(a.player.getState().shuffle).toBe(true);
      a.player.setRepeat('track');
      expect(a.player.getState().repeat).toBe('track');

      a.player.playUri('spotify:playlist:late-night');
      const s1 = a.player.getState();
      expect(s1.track?.name).toBe('Open Windows');
      expect(s1.paused).toBe(false);
      expect(s1.context?.uri).toBe('spotify:playlist:late-night');
      expect(a.queue.getState().current?.track.name).toBe('Open Windows');
      expect(a.queue.getState().next[0].track.name).toBe('Neon Weather');

      const prev = a.player.getState().track?.name;
      a.player.next();
      expect(a.player.getState().track?.name).not.toBe(prev);
      a.player.back();
      expect(a.player.getState().track?.name).toBe(prev);
    } finally {
      a.__dispose();
    }
  });

  it('supports queue add, remove, undo and reorder', () => {
    const a = make();
    try {
      const track = a.__fixtures.tracks[5];
      const before = a.queue.getState().next.length;
      a.queue.add(track, 'next');
      expect(a.queue.getState().next.length).toBe(before + 1);
      expect(a.queue.getState().next[0].track.uri).toBe(track.uri);
      a.queue.add(track, 'end');
      expect(a.queue.getState().next[a.queue.getState().next.length - 1].track.uri).toBe(track.uri);

      const added = a.queue.getState().next[0];
      a.queue.remove(added.queueId);
      expect(a.queue.getState().next.some((i: any) => i.queueId === added.queueId)).toBe(false);
      const restored = a.queue.undoRemove?.({ queueId: added.queueId, track: added.track, index: 0 });
      expect(restored).toBe(true);
      expect(a.queue.getState().next[0].queueId).toBe(added.queueId);

      const first = a.queue.getState().next[0].track.uri;
      expect(a.queue.reorder(0, 2)).toBe(true);
      expect(a.queue.getState().next[2].track.uri).toBe(first);
      expect(a.queue.reorder(-1, 2)).toBe(false);
    } finally {
      a.__dispose();
    }
  });

  it('updates library state and subscriptions', async () => {
    const a = make();
    try {
      let calls = 0;
      const unsub = a.library.subscribe(() => calls++);
      const track = a.__fixtures.tracks[4];
      expect(a.library.isSaved(track.uri)).toBe(false);
      await a.library.saveTrack(track);
      expect(a.library.isSaved(track.uri)).toBe(true);
      expect(calls).toBeGreaterThan(0);
      expect(a.library.getState().liked.trackCount).toBe(9);
      await a.library.removeTrack(track);
      expect(a.library.isSaved(track.uri)).toBe(false);
      const album = a.__fixtures.albums[5];
      await a.library.saveAlbum(album);
      expect(a.library.isSaved(album.uri)).toBe(true);
      expect(a.library.getState().albums.some((x: any) => x.uri === album.uri)).toBe(true);
      await a.library.removeAlbum(album);
      expect(a.library.getState().albums.some((x: any) => x.uri === album.uri)).toBe(false);
      const artist = a.__fixtures.artists[4];
      await a.library.followArtist(artist);
      expect(a.library.isSaved(artist.uri)).toBe(true);
      await a.library.unfollowArtist(artist);
      expect(a.library.isSaved(artist.uri)).toBe(false);
      unsub();
    } finally {
      a.__dispose();
    }
  });

  it('runs playlist operations and notifications', async () => {
    const a = make();
    try {
      const detail = await a.playlists.getPlaylist('late-night');
      expect(detail.name).toBe('Late Night Coding');
      expect(detail.editable).toBe(true);
      expect(detail.trackList.length).toBeGreaterThan(0);

      const created = await a.playlists.create('Test List', 'from test');
      expect(created.name).toBe('Test List');
      expect(created.isOwned).toBe(true);
      expect(a.library.getState().playlists.some((p: any) => p.id === created.id)).toBe(true);

      await a.playlists.updateDetails(created.id, { name: 'Renamed', description: 'new' });
      const updated = await a.playlists.getPlaylist(created.id);
      expect(updated.name).toBe('Renamed');
      expect(updated.description).toBe('new');

      const tracks = a.__fixtures.tracks.slice(0, 2);
      await a.playlists.addTracks(created.id, tracks);
      expect((await a.playlists.getPlaylist(created.id)).trackList).toHaveLength(2);
      await a.playlists.removeTracks(created.id, [0]);
      expect((await a.playlists.getPlaylist(created.id)).trackList).toHaveLength(1);
      await a.playlists.reorder(created.id, 0, 0);

      const liked = await a.playlists.getLiked();
      expect(liked.trackList.length).toBeGreaterThan(0);
      expect(liked.isLiked).toBe(true);
      const local = await a.playlists.getLocal();
      expect(local.every((t: any) => t.isLocal)).toBe(true);

      await a.playlists.save('road-trip');
      await a.playlists.unsave('road-trip');
      await expect(a.playlists.getPlaylist('missing-id')).rejects.toThrow(/not found/i);
    } finally {
      a.__dispose();
    }
  });

  it('loads catalog, home and user data and handles errors', async () => {
    const a = make();
    try {
      const album = await a.catalog.getAlbum('signals');
      expect(album.discs?.length).toBeGreaterThan(1);
      const artist = await a.catalog.getArtist('nova');
      expect(artist.popularTracks.length).toBeGreaterThan(0);
      expect((await a.catalog.getTrack(a.__fixtures.tracks[0].id))?.name).toBe('Neon Weather');
      await expect(a.catalog.getArtist('nope')).rejects.toThrow(/not found/i);

      const home = await a.home.getHome();
      expect(home.mixes.length).toBeGreaterThan(0);
      expect(home.sourceChoices.length).toBeGreaterThan(0);
      const wave = await a.home.startBlend('radio:late-night');
      expect(wave.started).toBe(true);
      expect(a.player.getState().context?.uri).toBe('spotify:playlist:late-night');
      const bad = await a.home.startBlend('radio:nope');
      expect(bad.started).toBe(false);

      const user = await a.user.getProfile();
      expect(user.name).toBe('Alex Rivera');
      expect(user.topTracks?.length).toBeGreaterThan(0);

      const errA = make({ scenario: 'error' });
      try {
        await expect(errA.home.getHome()).rejects.toThrow();
        await expect(errA.search.search('nova', 'all')).rejects.toThrow();
        await expect(errA.user.getProfile()).rejects.toThrow();
        expect(errA.queue.reorder(0, 1)).toBe(false);
      } finally {
        errA.__dispose();
      }
      const outA = make({ scenario: 'signedout' });
      try { await expect(outA.user.getProfile()).rejects.toThrow(/not signed/i); } finally { outA.__dispose(); }
      const emptyHome = make({ scenario: 'empty' });
      try {
        const h = await emptyHome.home.getHome();
        expect(h.mixes).toHaveLength(0);
        expect((await emptyHome.playlists.getLiked()).trackList).toHaveLength(0);
      } finally { emptyHome.__dispose(); }
    } finally {
      a.__dispose();
    }
  });

  it('searches with filters, writes history and supports abort', async () => {
    const a = make();
    try {
      const songs = await a.search.search('glass', 'songs');
      expect(songs.items.length).toBeGreaterThan(0);
      expect(songs.items.every((i: any) => i.type === 'track')).toBe(true);
      const artists = await a.search.search('nova', 'artists');
      expect(artists.items[0].type).toBe('artist');
      const partial = await a.search.search('partial', 'all');
      expect(partial.partialWarning).toBeTruthy();
      expect(partial.items).toHaveLength(0);

      a.search.addHistory('glass', songs.items[0]);
      let h = a.search.getHistory();
      expect(h.recentQueries[0]).toBe('glass');
      expect(h.recentItems[0].uri).toBe(songs.items[0].uri);
      a.search.clearHistory();
      h = a.search.getHistory();
      expect(h.recentQueries).toHaveLength(0);

      const ctrl = new AbortController();
      const pending = a.search.search('nx', 'all', ctrl.signal);
      ctrl.abort();
      await expect(pending).rejects.toMatchObject({ name: 'AbortError' });
    } finally {
      a.__dispose();
    }
  });

  it('returns every lyric state and reports', async () => {
    const a = make();
    try {
      const byId = (id: string) => a.__fixtures.trackById.get(id);
      expect((await a.lyrics.getLyrics(byId('glass-01-word'))).type).toBe('word');
      expect((await a.lyrics.getLyrics(byId('salt-01'))).type).toBe('line');
      expect((await a.lyrics.getLyrics(byId('glass-05-inst'))).type).toBe('instrumental');
      expect((await a.lyrics.getLyrics(byId('glass-09-none'))).type).toBe('none');
      expect((await a.lyrics.getLyrics(byId('night-07-err'))).type).toBe('error');
      expect(a.lyrics.getProviders().length).toBeGreaterThan(0);
      await expect(a.lyrics.reportLyrics?.({ trackUri: 'spotify:track:x', issue: 'timing', description: '' })).resolves.toBeUndefined();
    } finally {
      a.__dispose();
    }
  });

  it('supports worst-case data and platform services', async () => {
    const a = make({ worstCase: true });
    try {
      expect(a.platform.getInfo().name).toContain('worst case');
      expect(a.platform.getInfo().capabilities.userSearch).toBe(true);
      a.platform.setStorage('k', { a: 1 });
      expect(a.platform.getStorage('k', null)).toEqual({ a: 1 });
      const artists = await a.search.search('nova', 'artists');
      expect(artists.items[0].title.length).toBeGreaterThan(20);
      const home = await a.home.getHome();
      expect(home.shelves.some((s: any) => s.items.some((i: any) => i.title.includes('夜')))).toBe(true);
    } finally {
      a.__dispose();
    }
  });
});
