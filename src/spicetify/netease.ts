import type { LyricLine, Lyrics, Track } from '../model/types';
import { externalGet } from './fetch';
import { parseSyncedLrc } from './lrclib';
import { artistMatches, buildTimedWords, isCreditLine, textCoverage } from './lyricsMatch';

const PROVIDER = 'netease';
const API_BASE = 'https://music.163.com/api';
const REQUEST_HEADERS = {
  Referer: 'https://music.163.com/',
  'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36'
};

export interface NeteaseSong {
  id?: number;
  name?: string;
  artists?: { name?: string }[] | string;
  album?: { name?: string };
  duration?: number;
}

function artistNames(song: NeteaseSong): string {
  if (Array.isArray(song.artists)) return song.artists.map((artist) => artist?.name || '').filter(Boolean).join(', ');
  return typeof song.artists === 'string' ? song.artists : '';
}

export function pickNeteaseSong(songs: NeteaseSong[], track: Track): NeteaseSong | null {
  if (!Array.isArray(songs) || songs.length === 0) return null;
  const artists = track.artists.map((artist) => artist.name).filter(Boolean);
  let best: { song: NeteaseSong; score: number } | null = null;
  for (const song of songs) {
    if (!song?.id || !song.name) continue;
    const titleScore = textCoverage(track.name, song.name);
    if (titleScore < 0.5 || !artistMatches(artists, artistNames(song))) continue;
    const duration = Number(song.duration) || 0;
    const delta = track.durationMs > 0 && duration > 0 ? Math.abs(track.durationMs - duration) / 1000 : 0;
    if (delta > 12) continue;
    const albumBonus = track.album?.name && song.album?.name
      && textCoverage(track.album.name, song.album.name) >= 0.8 ? 0.5 : 0;
    const score = titleScore * 4 + 3 + albumBonus - Math.min(delta, 12) * 0.25;
    if (!best || score > best.score) best = { song, score };
  }
  return best?.song ?? null;
}

export function parseNeteaseYrc(raw: string): LyricLine[] {
  const lines: LyricLine[] = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const lineMatch = /^\s*\[(\d+),(\d+)\](.*)$/.exec(rawLine);
    if (!lineMatch) continue;
    const lineStart = Number(lineMatch[1]);
    const lineDuration = Number(lineMatch[2]);
    const rest = lineMatch[3] || '';
    const tags = [...rest.matchAll(/\((\d+),(\d+)(?:,\d+)?\)/g)];
    const segments = tags.length > 0
      ? tags.map((tag, index) => {
          const textStart = (tag.index ?? 0) + tag[0].length;
          const textEnd = index + 1 < tags.length ? (tags[index + 1].index ?? rest.length) : rest.length;
          return {
            text: rest.slice(textStart, textEnd),
            startMs: Number(tag[1]),
            endMs: Number(tag[1]) + Number(tag[2])
          };
        })
      : [{ text: rest, startMs: lineStart, endMs: lineStart + lineDuration }];
    const text = segments.map((segment) => segment.text).join('').replace(/\s+/g, ' ').trim();
    if (!text || isCreditLine(text)) continue;
    const lineEnd = Math.max(lineStart + lineDuration, ...segments.map((segment) => segment.endMs));
    const words = buildTimedWords(segments, text)?.map((word, index, all) => ({
      ...word,
      endMs: all[index + 1]?.startMs ?? lineEnd
    }));
    lines.push({
      startMs: lineStart,
      endMs: Math.max(lineStart + 1, lineEnd),
      text,
      words
    });
  }
  return lines;
}

export function parseNeteasePayload(payload: any): Lyrics {
  const yrc = typeof payload?.yrc?.lyric === 'string' ? payload.yrc.lyric : '';
  if (yrc.trim()) {
    const lines = parseNeteaseYrc(yrc);
    if (lines.length > 0) {
      const hasWords = lines.some((line) => Boolean(line.words?.length));
      return { type: hasWords ? 'word' : 'line', lines, provider: PROVIDER };
    }
  }
  const lrc = typeof payload?.lrc?.lyric === 'string' ? payload.lrc.lyric : '';
  if (lrc.trim()) {
    const lines = parseSyncedLrc(lrc).filter((line) => !isCreditLine(line.text));
    if (lines.length > 0) return { type: 'line', lines, provider: PROVIDER };
  }
  return { type: 'none', lines: [], provider: PROVIDER };
}

export async function fetchNeteaseLyrics(track: Track): Promise<Lyrics> {
  try {
    const artist = track.artists[0]?.name || '';
    if (!track.name.trim() || !artist.trim()) return { type: 'none', lines: [], provider: PROVIDER };
    const searchUrl = new URL(`${API_BASE}/search/get`);
    searchUrl.searchParams.set('s', `${track.name} ${artist}`);
    searchUrl.searchParams.set('type', '1');
    searchUrl.searchParams.set('limit', '10');
    const search = await externalGet<any>(searchUrl.toString(), REQUEST_HEADERS);
    const song = pickNeteaseSong(search?.result?.songs || [], track);
    if (!song?.id) return { type: 'none', lines: [], provider: PROVIDER };
    const lyricUrl = new URL(`${API_BASE}/song/lyric`);
    lyricUrl.searchParams.set('id', String(song.id));
    lyricUrl.searchParams.set('lv', '-1');
    lyricUrl.searchParams.set('kv', '-1');
    lyricUrl.searchParams.set('tv', '-1');
    lyricUrl.searchParams.set('yv', '-1');
    lyricUrl.searchParams.set('ytv', '-1');
    lyricUrl.searchParams.set('yrv', '-1');
    const payload = await externalGet<any>(lyricUrl.toString(), REQUEST_HEADERS);
    return parseNeteasePayload(payload);
  } catch {
    return {
      type: 'error',
      lines: [],
      provider: PROVIDER,
      message: 'NetEase did not return lyrics for this track.'
    };
  }
}
