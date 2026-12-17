import { describe, it, expect } from 'vitest';
import { createFixtures, makeLyrics, makeSearchItems } from '../src/harness/fixtures';

describe('deterministic fixtures', () => {
  it('has unique ids and defined playlist references', () => {
    const fx = createFixtures(false);
    const trackIds = fx.tracks.map((t) => t.id);
    expect(new Set(trackIds).size).toBe(trackIds.length);
    expect(fx.tracks.length).toBeGreaterThan(30);
    for (const [id, list] of fx.playlistTracks) {
      expect(list.every(Boolean), `playlist ${id} has undefined tracks`).toBe(true);
    }
    for (const [id, details] of fx.playlistDetails) {
      expect(details.trackList.every(Boolean), `details ${id}`).toBe(true);
    }
    expect(fx.home.shelves.every((s) => s.items.every(Boolean))).toBe(true);
    expect(fx.likedTracks.every(Boolean)).toBe(true);
  });

  it('covers all lyric state variants', () => {
    const fx = createFixtures(false);
    const types = fx.tracks.map((t) => makeLyrics(t).type);
    expect(types).toContain('word');
    expect(types).toContain('line');
    expect(types).toContain('instrumental');
    expect(types).toContain('none');
    expect(types).toContain('error');
    const word = makeLyrics(fx.tracks[0]);
    expect(word.type).toBe('word');
    expect(word.lines[0].words!.length).toBeGreaterThan(0);
    expect(word.lines[0].words![0].endMs).toBeGreaterThan(word.lines[0].words![0].startMs);
  });

  it('builds worst-case data with long, unbroken, missing-art, and non-Latin values', () => {
    const fx = createFixtures(true);
    expect(fx.tracks.some((t) => t.name.length > 100)).toBe(true);
    expect(fx.tracks.some((t) => /^[a-z0-9]{60,}$/.test(t.name))).toBe(true);
    expect(fx.tracks.some((t) => /[^\u0000-\u024f]/.test(t.name))).toBe(true);
    expect(fx.tracks.some((t) => !t.cover)).toBe(true);
    expect(fx.tracks.some((t) => t.artists.length > 3)).toBe(true);
    expect(fx.playlists.some((p) => p.trackCount > 1000)).toBe(true);
    expect(fx.tracks.some((t) => t.durationMs > 3600000)).toBe(true);
  });

  it('filters search items by query and type', () => {
    const fx = createFixtures(false);
    const all = makeSearchItems(fx, 'nova', 'all');
    expect(all.some((i) => i.type === 'artist')).toBe(true);
    expect(all.some((i) => i.type === 'track')).toBe(true);
    const songs = makeSearchItems(fx, 'glass', 'songs');
    expect(songs.length).toBeGreaterThan(0);
    expect(songs.every((i) => i.type === 'track')).toBe(true);
    expect(makeSearchItems(fx, 'zzzz-no-match', 'all')).toHaveLength(0);
  });
});
