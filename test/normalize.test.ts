import { describe, it, expect } from 'vitest';
import {
  formatCount, formatDuration, idFromUri, imageUrl, normalizeAlbum, normalizeAlbumDetails, normalizeArtist,
  normalizeArtistDetails, normalizeHome, normalizeLibrary, normalizeLyrics, normalizePlaybackState,
  normalizePlaylist, normalizePlaylistDetails, normalizeQueue, normalizeSearchItem, normalizeSearchSet,
  normalizeTrack, normalizeUser, str, num
} from '../src/model/normalize';

describe('normalize helpers', () => {
  it('extracts ids and durations', () => {
    expect(idFromUri('spotify:track:abc')).toBe('abc');
    expect(idFromUri('')).toBe('');
    expect(formatDuration(0)).toBe('0:00');
    expect(formatDuration(65000)).toBe('1:05');
    expect(formatDuration(3725000)).toBe('1:02:05');
    expect(formatCount(999)).toBe('999');
    expect(formatCount(987654321)).toMatch(/M/);
    expect(str(undefined, '', 5, 'x')).toBe('5');
    expect(num('12.5', 3)).toBe(12.5);
  });

  it('picks the closest image size and falls back to the last one', () => {
    const src = [{ url: 'small', width: 64 }, { url: 'big', width: 640 }];
    expect(imageUrl(src, 300)).toBe('big');
    expect(imageUrl(src, 1000)).toBe('big');
    expect(imageUrl({ url: 'direct' })).toBe('direct');
    expect(imageUrl(null)).toBe('');
  });

  it('normalizes a track with safe fallbacks', () => {
    const t = normalizeTrack({
      uri: 'spotify:track:t1',
      name: 'Neon Weather',
      artists: [{ uri: 'spotify:artist:a1', name: 'Nova Hart' }],
      album: { id: 'al1', uri: 'spotify:album:al1', name: 'Glass Hours', images: [{ url: 'img', width: 640 }] },
      duration: { milliseconds: 201000 },
      explicit: true,
      contentRating: { label: 'EXPLICIT' }
    });
    expect(t.id).toBe('t1');
    expect(t.artists[0].name).toBe('Nova Hart');
    expect(t.album.name).toBe('Glass Hours');
    expect(t.cover).toBe('img');
    expect(t.durationMs).toBe(201000);
    expect(t.explicit).toBe(true);
    expect(t.isLocal).toBe(false);

    const empty = normalizeTrack({});
    expect(empty.name).toBe('Untitled');
    expect(empty.artists[0].name).toBe('Unknown Artist');
    expect(empty.cover).toContain('data:image/svg+xml');
    expect(empty.durationMs).toBe(0);

    const local = normalizeTrack({ uri: 'spotify:local:A:B:C:123', name: 'Local', isLocal: true, duration: 123 });
    expect(local.isLocal).toBe(true);
    expect(local.album.name).toBe('Local files');
    expect(local.durationMs).toBe(123000);
  });

  it('normalizes artists, albums, playlists, users', () => {
    const artist = normalizeArtist({ uri: 'spotify:artist:a1', name: 'A', images: [{ url: 'av', width: 300 }], followers: 10, genres: ['Pop'] });
    expect(artist.id).toBe('a1');
    expect(artist.avatar).toBe('av');
    expect(artist.followers).toBe(10);
    expect(artist.genres).toEqual(['Pop']);

    const album = normalizeAlbum({ uri: 'spotify:album:al1', name: 'Single', album_type: 'single', release_date: '2025-01-02', total_tracks: 2, images: [{ url: 'cov' }], artists: [{ name: 'A' }] });
    expect(album.albumType).toBe('single');
    expect(album.year).toBe(2025);
    expect(album.trackCount).toBe(2);

    const playlist = normalizePlaylist({ uri: 'spotify:playlist:p1', name: 'P', description: 'D', owner: { id: 'me', username: 'me', displayName: 'Me' }, images: [{ url: 'pc' }], tracks: { total: 4 }, isOwned: true });
    expect(playlist.id).toBe('p1');
    expect(playlist.owner.name).toBe('Me');
    expect(playlist.trackCount).toBe(4);
    expect(playlist.isOwned).toBe(true);

    const user = normalizeUser({ id: 'u1', display_name: 'Alex', images: [{ url: 'ua' }], followers: 5, product: 'premium' });
    expect(user.name).toBe('Alex');
    expect(user.avatar).toBe('ua');
    expect(user.followers).toBe(5);
  });

  it('normalizes collections, lyrics, home, library, playback, queue', () => {
    const details = normalizePlaylistDetails({ playlist: { id: 'p1', name: 'P', owner: { name: 'Me' } }, tracks: [{ uri: 'spotify:track:t1', name: 'T1', artists: [{ name: 'A' }] }], editable: true });
    expect(details.trackList).toHaveLength(1);
    expect(details.trackCount).toBe(1);
    expect(details.editable).toBe(true);

    const album = normalizeAlbumDetails({ album: { id: 'al', name: 'Al', album_type: 'album', artists: [{ name: 'A' }] }, tracks: [{ uri: 'spotify:track:t1', name: 'T1' }] });
    expect(album.trackCount).toBe(1);

    const artist = normalizeArtistDetails({ artist: { id: 'a', name: 'A' }, popularTracks: [{ uri: 'spotify:track:t1', name: 'T1' }], albums: [{ id: 'al', name: 'Al' }], singles: [{ id: 's', name: 'S', album_type: 'single' }] });
    expect(artist.popularTracks).toHaveLength(1);
    expect(artist.albums).toHaveLength(1);
    expect(artist.singles[0].albumType).toBe('single');

    const lyrics = normalizeLyrics({ lines: [{ startMs: 100, endMs: 900, text: 'Hi' }] });
    expect(lyrics.type).toBe('line');
    expect(lyrics.lines[0].text).toBe('Hi');
    expect(normalizeLyrics({ type: 'instrumental' }).type).toBe('instrumental');
    expect(normalizeLyrics({ type: 'none' }).type).toBe('none');
    expect(normalizeLyrics(null).type).toBe('none');
    const wordLyrics = normalizeLyrics({ lines: [{ startMs: 0, endMs: 1000, text: 'a b', words: [{ startMs: 0, endMs: 400, text: 'a' }, { startMs: 500, endMs: 900, text: 'b' }] }] });
    expect(wordLyrics.type).toBe('word');
    expect(wordLyrics.lines[0].words).toHaveLength(2);

    const home = normalizeHome({ mixes: [{ id: 'm1', name: 'Daily Mix 1' }], shelves: [{ title: 'Shelf', items: [{ uri: 'spotify:track:t', name: 'T', type: 'track' }] }, { title: 'Empty', items: [] }], sourceChoices: [{ id: 'r', label: 'Radio' }] });
    expect(home.mixes).toHaveLength(1);
    expect(home.shelves).toHaveLength(1);
    expect(home.sourceChoices[0].id).toBe('r');

    const lib = normalizeLibrary({ liked: { name: 'Liked Songs', trackCount: 3 }, playlists: [{ id: 'p', name: 'P' }], albums: [{ id: 'a', name: 'A' }], artists: [{ id: 'ar', name: 'Ar' }], localFiles: null });
    expect(lib.liked.trackCount).toBe(3);
    expect(lib.playlists).toHaveLength(1);
    expect(lib.localFiles).toBeNull();

    const playback = normalizePlaybackState({ item: { uri: 'spotify:track:t', name: 'T' }, paused: false, durationMs: 200000, progressMs: 1000, volume: 2, shuffle: true, repeat: 'track' });
    expect(playback.paused).toBe(false);
    expect(playback.volume).toBe(1);
    expect(playback.repeat).toBe('track');

    const queue = normalizeQueue({ current: { uri: 'spotify:track:c', name: 'C' }, next: [{ uri: 'spotify:track:n', name: 'N' }], previous: [], contextName: 'X', contextUri: 'spotify:playlist:x', canReorder: true });
    expect(queue.current?.track.uri).toBe('spotify:track:c');
    expect(queue.next).toHaveLength(1);
    expect(queue.canReorder).toBe(true);
  });

  it('normalizes search items and sets with fallbacks', () => {
    const artist = normalizeSearchItem({ uri: 'spotify:artist:a1', name: 'A', images: [{ url: 'av' }] }, 'artist');
    expect(artist?.type).toBe('artist');
    expect(artist?.round).toBe(true);
    const track = normalizeSearchItem({ uri: 'spotify:track:t1', name: 'T', duration_ms: 1000 }, 'track');
    expect(track?.type).toBe('track');
    expect(track?.track?.uri).toBe('spotify:track:t1');
    expect(track?.durationMs).toBe(1000);
    const set = normalizeSearchSet({ items: [{ uri: 'spotify:album:al', name: 'Al' }], partialWarning: 'warn' });
    expect(set.items).toHaveLength(1);
    expect(set.partialWarning).toBe('warn');
  });
});
