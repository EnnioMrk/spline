import { describe, expect, it } from 'vitest';
import { parseAppleEnhancedLrc, parseAppleMusicPayload, pickItunesSong } from '../src/spicetify/appleMusic';
import { parseNeteasePayload, parseNeteaseYrc, pickNeteaseSong } from '../src/spicetify/netease';
import { parseLyricsOvh } from '../src/spicetify/lyricsOvh';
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

describe('Apple Music lyrics source', () => {
  it('parses enhanced LRC syllable tags into word timings', () => {
    const elrc = `[by:Generated using Lyrically API]
[00:27.395]<00:27.395>I <00:27.549>been <00:27.740>tryna <00:28.077>call<00:28.960>
[00:30.189]<00:30.189>I've <00:30.396>been <00:30.642>on <00:30.799>my <00:30.984>own <00:31.245>for <00:31.498>long <00:31.839>e<00:31.996>nough<00:32.529>`;
    const lines = parseAppleEnhancedLrc(elrc);
    expect(lines).toHaveLength(2);
    expect(lines[0].text).toBe('I been tryna call');
    expect(lines[0].words?.map((w) => w.text)).toEqual(['I', 'been', 'tryna', 'call']);
    expect(lines[0].words?.[1]).toMatchObject({ startMs: 27549, endMs: 27740 });
    expect(lines[1].words?.map((w) => w.text)).toEqual(["I've", 'been', 'on', 'my', 'own', 'for', 'long', 'enough']);
    expect(lines[1].words?.[7].startMs).toBe(31839);
  });

  it('maps Apple payload and chooses the closest iTunes result', () => {
    const parsed = parseAppleMusicPayload({
      elrc: '[00:01.00]<00:01.00>Hello <00:01.50>world<00:02.00>',
      lrc: '[00:01.00]Hello world'
    });
    expect(parsed.type).toBe('word');
    expect(parsed.provider).toBe('apple-music');
    expect(parseAppleMusicPayload({ lrc: '[00:02.00]Line one\n[00:04.00]Line two' })).toMatchObject({
      type: 'line',
      provider: 'apple-music'
    });
    expect(parseAppleMusicPayload({ plain: 'Line one\nLine two' }).type).toBe('plain');
    expect(parseAppleMusicPayload({}).type).toBe('none');

    const songs = [
      { trackId: 1, trackName: 'Blinding Lights (Remix)', artistName: 'The Weeknd & ROSALÍA', trackTimeMillis: 216123 },
      { trackId: 2, trackName: 'Blinding Lights', artistName: 'The Weeknd', collectionName: 'After Hours', trackTimeMillis: 200046 },
      { trackId: 3, trackName: 'Blinding Lights', artistName: 'Other Artist', trackTimeMillis: 200000 }
    ];
    expect(pickItunesSong(songs, track)?.trackId).toBe(2);
  });
});

describe('NetEase lyrics source', () => {
  it('parses word-synced YRC lines', () => {
    const yrc = `[0,1000](0,1000,0) 制作人 : The Weeknd
[27360,1290](27360,240,0)I've (27600,90,0)been (27690,360,0)tryna (28050,600,0)call
[30150,2610](30150,240,0)I've (30390,210,0)been (30600,120,0)on (30720,240,0)my (30960,210,0)own (31170,240,0)for (31410,420,0)long (31830,930,0)enough`;
    const lines = parseNeteaseYrc(yrc);
    expect(lines).toHaveLength(2);
    expect(lines[0].text).toBe("I've been tryna call");
    expect(lines[0].words?.map((w) => w.text)).toEqual(["I've", 'been', 'tryna', 'call']);
    expect(lines[1].words?.map((w) => w.text)).toEqual(["I've", 'been', 'on', 'my', 'own', 'for', 'long', 'enough']);
  });

  it('parses NetEase payload and picks the closest song', () => {
    const parsed = parseNeteasePayload({ lrc: { lyric: '[00:01.00]Line one\n[00:02.00]Line two' } });
    expect(parsed.type).toBe('line');
    expect(parsed.provider).toBe('netease');
    expect(parseNeteasePayload({}).type).toBe('none');

    const songs = [
      { id: 1, name: 'Blinding Lights (Live)', artists: [{ name: 'The Weeknd' }], duration: 253000 },
      { id: 2, name: 'Blinding Lights', artists: [{ name: 'The Weeknd' }], album: { name: 'After Hours' }, duration: 200045 },
      { id: 3, name: 'Blinding Lights', artists: [{ name: 'Cover Band' }], duration: 200000 }
    ];
    expect(pickNeteaseSong(songs, track)?.id).toBe(2);
  });
});

describe('Lyrics.ovh source', () => {
  it('maps plain lyrics lines', () => {
    const parsed = parseLyricsOvh({ lyrics: 'Line one\r\n\r\nLine two\r\n' });
    expect(parsed.type).toBe('plain');
    expect(parsed.provider).toBe('lyrics-ovh');
    expect(parsed.lines.map((l) => l.text)).toEqual(['Line one', 'Line two']);
    expect(parseLyricsOvh({}).type).toBe('none');
  });
});
