import { describe, expect, it } from 'vitest';
import record from './fixtures/lrclib.json';
import {
  parseLrclibRecord,
  parseSyncedLrc,
  pickLrclibRecord,
  type LrclibRecord
} from '../src/spicetify/lrclib';
import type { Track } from '../src/model/types';

const track: Track = {
  id: '4R8tLKNJHM5Kk5x8V9mCq1',
  uri: 'spotify:track:4R8tLKNJHM5Kk5x8V9mCq1',
  name: 'Blinding Lights',
  artists: [{ id: 'a1', uri: 'spotify:artist:a1', name: 'The Weeknd' }],
  album: { id: 'al1', uri: 'spotify:album:al1', name: 'After Hours', cover: '' },
  cover: '',
  durationMs: 200040,
  explicit: false,
  isLocal: false,
  isPlayable: true
};

describe('LRCLIB lyrics parser', () => {
  it('prefers word timing from lyricsfile', () => {
    const lyrics = parseLrclibRecord(record as LrclibRecord);
    expect(lyrics.type).toBe('word');
    expect(lyrics.provider).toBe('lrclib');
    expect(lyrics.lines).toHaveLength(2);
    expect(lyrics.lines[0]).toMatchObject({ startMs: 29470, endMs: 32330, text: 'I been tryna call' });
    expect(lyrics.lines[0].words?.map((w) => w.text)).toEqual(['I', 'been', 'tryna', 'call']);
    expect(lyrics.lines[0].words?.[1]).toMatchObject({ startMs: 29843, endMs: 30020 });
    expect(lyrics.lines[0].words?.[3].endMs).toBe(32330);
    expect(lyrics.lines[1].words?.map((w) => w.text)).toEqual(["I'm", 'going', 'through', 'withdrawals']);
  });

  it('parses line-synced LRC when no lyricsfile exists', () => {
    const lyrics = parseLrclibRecord({ ...record, lyricsfile: null, hasWordSync: false } as LrclibRecord);
    expect(lyrics.type).toBe('line');
    expect(lyrics.lines.map((l) => l.text)).toEqual(['I been tryna call', "I'm going through withdrawals"]);
    expect(lyrics.lines[0]).toMatchObject({ startMs: 29470, endMs: 41130 });
    expect(lyrics.lines[1].endMs).toBe(47130);
  });

  it('handles repeated timestamps, metadata tags, and blank lines', () => {
    const lines = parseSyncedLrc('[ar:Artist]\n[00:01.00][00:05.50] Chorus\n[00:09.25]\n[00:12.125] End');
    expect(lines.map((l) => [l.startMs, l.text])).toEqual([
      [1000, 'Chorus'],
      [5500, 'Chorus'],
      [12125, 'End']
    ]);
    expect(lines[0].endMs).toBe(5500);
  });

  it('falls back to plain lines and instrumental state', () => {
    const plain = parseLrclibRecord({ plainLyrics: 'Line one\n\nLine two' } as LrclibRecord);
    expect(plain.type).toBe('plain');
    expect(plain.lines.map((l) => l.text)).toEqual(['Line one', 'Line two']);
    expect(parseLrclibRecord({ instrumental: true } as LrclibRecord).type).toBe('instrumental');
    expect(parseLrclibRecord({} as LrclibRecord).type).toBe('none');
  });

  it('selects the closest matching search record with usable lyrics', () => {
    const records = [
      { trackName: 'Blinding Lights', artistName: 'The Weeknd', duration: 263, hasWordSync: false, syncedLyrics: '[00:01.00] slow' },
      { trackName: 'Blinding Lights', artistName: 'Cover Band', duration: 200, hasWordSync: true, lyricsfile: 'lines:\n- text: x' },
      { ...record, id: 990, duration: 199 } as LrclibRecord,
      { trackName: 'Blinding Lights', artistName: 'The Weeknd', duration: 200, plainLyrics: 'plain only' }
    ];
    const chosen = pickLrclibRecord(records, track);
    expect(chosen?.id).toBe(990);
    expect(pickLrclibRecord([], track)).toBeNull();
  });
});
