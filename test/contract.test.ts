import { describe, it, expect } from 'vitest';
import playback from './fixtures/playback.json';
import queue from './fixtures/queue.json';
import playlist from './fixtures/playlist.json';
import album from './fixtures/album.json';
import search from './fixtures/search.json';
import colorLyrics from './fixtures/color-lyrics.json';
import colorLyricsSyllable from './fixtures/color-lyrics-syllable.json';
import { normalizePlaybackState, normalizeQueue, normalizePlaylist, normalizeTrack, normalizeSearchSet, normalizePlaylistDetails, normalizeAlbumDetails } from '../src/model/normalize';
import { parseColorLyrics } from '../src/spicetify/lyrics';

describe('recorded Spotify response fixtures', () => {
  it('maps playback data from Spicetify.Player.data shape', () => {
    const state = normalizePlaybackState(playback);
    expect(state.track?.name).toBe('Contract Track');
    expect(state.track?.explicit).toBe(true);
    expect(state.track?.durationMs).toBe(201000);
    expect(state.paused).toBe(false);
    expect(state.volume).toBeCloseTo(0.64);
    expect(state.shuffle).toBe(true);
    expect(state.repeat).toBe('context');
    expect(state.context?.uri).toBe('spotify:playlist:pl1');
  });

  it('maps queue context track metadata', () => {
    const q = normalizeQueue(queue);
    expect(q.current?.track.name).toBe('Now');
    expect(q.next).toHaveLength(2);
    expect(q.previous).toHaveLength(1);
    expect(q.next[0].track.uri).toBe('spotify:track:t1');
    expect(q.next[0].track.name).toBe('Next One');
    expect(q.next[0].track.durationMs).toBe(180000);
    expect(q.next[0].track.cover).toContain('https://i.scdn.co/image/n1');
    expect(q.next[1].track.name).toBe('Next Two');
    expect(q.contextName).toBe('Mix');
    expect(q.canReorder).toBe(true);
  });

  it('maps Web API playlist and album shapes', () => {
    const p = normalizePlaylist({ ...playlist, trackCount: playlist.tracks.total, isOwned: true, isPublic: false });
    expect(p.id).toBe('pl1');
    expect(p.description).toBe('Fixture playlist');
    expect(p.owner.name).toBe('Me');
    expect(p.trackCount).toBe(2);
    expect(p.isOwned).toBe(true);

    const tracks = playlist.tracks.items.map((entry: any) => normalizeTrack(entry.track));
    expect(tracks.map((t) => t.name)).toEqual(['One', 'Two']);
    expect(tracks[0].album.name).toBe('Album');
    expect(tracks[0].durationMs).toBe(120000);
    expect(tracks[1].explicit).toBe(true);

    const details = normalizePlaylistDetails({ playlist, tracks });
    expect(details.trackList).toHaveLength(2);
    expect(details.editable).toBe(false);

    const albumDetails = normalizeAlbumDetails({ album, tracks: album.tracks.items.map((t) => normalizeTrack(t)) });
    expect(albumDetails.name).toBe('Multi Disc');
    expect(albumDetails.year).toBe(2024);
    expect(albumDetails.trackList).toHaveLength(3);
    expect(albumDetails.durationMs).toBeUndefined();
  });

  it('maps Web API search response groups', () => {
    const items = [
      ...search.tracks.items.map((r) => ({ ...r, type: 'track' })),
      ...search.artists.items.map((r) => ({ ...r, type: 'artist' })),
      ...search.albums.items.map((r) => ({ ...r, type: 'album' })),
      ...search.playlists.items.map((r) => ({ ...r, type: 'playlist' }))
    ];
    const set = normalizeSearchSet({ items });
    expect(set.items).toHaveLength(4);
    expect(set.items.map((i) => i.type)).toEqual(['track', 'artist', 'album', 'playlist']);
    const albumItem = set.items[2];
    expect(albumItem.title).toBe('Search Album');
    expect(albumItem.subtitle).toContain('2025');
    const playlistItem = set.items[3];
    expect(playlistItem.subtitle).toContain('Owner');
    const trackItem = set.items[0];
    expect(trackItem.durationMs).toBe(123000);
  });

  it('maps color-lyrics v2 line payload', () => {
    const lyrics = parseColorLyrics(colorLyrics);
    expect(lyrics.type).toBe('line');
    expect(lyrics.provider).toBe('spotify');
    expect(lyrics.lines).toHaveLength(3);
    expect(lyrics.lines[0]).toMatchObject({ startMs: 1000, endMs: 4000, text: 'First line' });
    expect(lyrics.lines[2].text).toBe('Third line');
  });

  it('enables word fill only when syllable timing exists', () => {
    const lyrics = parseColorLyrics(colorLyricsSyllable);
    expect(lyrics.type).toBe('word');
    expect(lyrics.lines[0].words?.map((w) => w.text)).toEqual(['Hello', ' world']);
    expect(lyrics.lines[0].words?.[0].startMs).toBe(1000);
    expect(lyrics.lines[1].words).toBeUndefined();
  });

  it('recognizes instrumental and missing payload types', () => {
    expect(parseColorLyrics({ lyrics: { syncType: 'INSTRUMENTAL', lines: [] } }).type).toBe('instrumental');
    expect(parseColorLyrics({ lyrics: { syncType: 'LINE_SYNCED', lines: [] } }).type).toBe('none');
    expect(parseColorLyrics({ lyrics: { syncType: 'UNSYNCED', lines: [{ words: 'no timing' }] } }).type).toBe('none');
    expect(parseColorLyrics(null).type).toBe('none');
  });
});
