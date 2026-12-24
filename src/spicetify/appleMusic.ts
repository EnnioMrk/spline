import type { LyricLine, Lyrics, Track } from '../model/types';
import { parseSyncedLrc } from './lrclib';
import { artistMatches, buildTimedWords, durationDeltaSeconds, isCreditLine, textCoverage } from './lyricsMatch';

const PROVIDER = 'apple-music';
const ITUNES_SEARCH = 'https://itunes.apple.com/search';
const LYRICAL_BASE = 'https://lyrics.paxsenix.org';
const TIMEOUT_MS = 10000;

export interface ItunesSong {
  trackId?: number;
  trackName?: string;
  artistName?: string;
  collectionName?: string;
  trackTimeMillis?: number;
}

export interface AppleMusicPayload {
  elrc?: string;
  lrc?: string;
  plain?: string;
  content?: unknown[];
}

function fractionMs(frac: string | undefined): number {
  if (!frac) return 0;
  if (frac.length === 1) return Number(frac) * 100;
  if (frac.length === 2) return Number(frac) * 10;
  return Number(frac.slice(0, 3));
}

function appleTimeMs(min: string, sec: string, frac?: string): number {
  return Number(min) * 60000 + Number(sec) * 1000 + fractionMs(frac);
}

function plainLines(raw: string): LyricLine[] {
  return raw
    .split(/\r?\n/)
    .map((text) => text.trim())
    .filter((text) => text.length > 0 && !isCreditLine(text))
    .map((text) => ({ startMs: 0, endMs: 0, text }));
}

export function parseAppleEnhancedLrc(raw: string): LyricLine[] {
  const lines: LyricLine[] = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const lineMatch = /^\s*\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]\s*(.*)$/.exec(rawLine);
    if (!lineMatch) continue;
    const startMs = appleTimeMs(lineMatch[1], lineMatch[2], lineMatch[3]);
    const rest = lineMatch[4] || '';
    const tags = [...rest.matchAll(/<(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?>/g)];
    if (tags.length === 0) {
      const text = rest.replace(/<[^>]*>/g, '').trim();
      if (text && !isCreditLine(text)) lines.push({ startMs, endMs: 0, text });
      continue;
    }
    const segments = tags.map((tag, index) => {
      const textStart = (tag.index ?? 0) + tag[0].length;
      const textEnd = index + 1 < tags.length ? (tags[index + 1].index ?? rest.length) : rest.length;
      return {
        text: rest.slice(textStart, textEnd),
        startMs: appleTimeMs(tag[1], tag[2], tag[3])
      };
    });
    const text = segments.map((segment) => segment.text).join('').replace(/\s+/g, ' ').trim();
    if (!text || isCreditLine(text)) continue;
    lines.push({
      startMs,
      endMs: 0,
      text,
      words: buildTimedWords(segments, text)
    });
  }
  return lines.map((line, index) => {
    const next = lines[index + 1]?.startMs;
    const endMs = next && next > line.startMs ? next : line.startMs + 6000;
    const words = line.words?.map((word, wordIndex, all) => ({
      ...word,
      endMs: all[wordIndex + 1]?.startMs ?? endMs
    }));
    return { ...line, endMs: Math.max(line.startMs + 1, endMs), words };
  });
}

export function parseAppleMusicPayload(payload: AppleMusicPayload): Lyrics {
  if (typeof payload?.elrc === 'string' && payload.elrc.trim()) {
    const lines = parseAppleEnhancedLrc(payload.elrc);
    if (lines.length > 0) {
      const hasWords = lines.some((line) => Boolean(line.words?.length));
      return { type: hasWords ? 'word' : 'line', lines, provider: PROVIDER };
    }
  }
  if (typeof payload?.lrc === 'string' && payload.lrc.trim()) {
    const lines = parseSyncedLrc(payload.lrc).filter((line) => !isCreditLine(line.text));
    if (lines.length > 0) return { type: 'line', lines, provider: PROVIDER };
  }
  if (typeof payload?.plain === 'string' && payload.plain.trim()) {
    const lines = plainLines(payload.plain);
    if (lines.length > 0) return { type: 'plain', lines, provider: PROVIDER };
  }
  return { type: 'none', lines: [], provider: PROVIDER };
}

export function pickItunesSong(songs: ItunesSong[], track: Track): ItunesSong | null {
  if (!Array.isArray(songs) || songs.length === 0) return null;
  const artists = track.artists.map((artist) => artist.name).filter(Boolean);
  let best: { song: ItunesSong; score: number } | null = null;
  for (const song of songs) {
    if (!song?.trackId) continue;
    const title = String(song.trackName || '');
    const artist = String(song.artistName || '');
    const titleScore = textCoverage(track.name, title);
    if (titleScore < 0.5 || !artistMatches(artists, artist)) continue;
    const delta = durationDeltaSeconds(track.durationMs || 0, Number(song.trackTimeMillis) || 0);
    if (delta > 12) continue;
    const albumBonus = track.album?.name && song.collectionName
      && textCoverage(track.album.name, song.collectionName) >= 0.8 ? 0.5 : 0;
    const score = titleScore * 4 + 3 + albumBonus - Math.min(delta, 12) * 0.25;
    if (!best || score > best.score) best = { song, score };
  }
  return best?.song ?? null;
}

async function fetchJson(url: string, signal: AbortSignal): Promise<{ ok: boolean; status: number; data: any }> {
  const res = await fetch(url, { headers: { Accept: 'application/json' }, signal });
  if (!res.ok) return { ok: false, status: res.status, data: null };
  return { ok: true, status: res.status, data: await res.json() };
}

export async function fetchAppleMusicLyrics(track: Track, signal?: AbortSignal): Promise<Lyrics> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), TIMEOUT_MS);
  const combined = signal ? AbortSignal.any([signal, controller.signal]) : controller.signal;
  try {
    const artist = track.artists[0]?.name || '';
    if (!track.name.trim() || !artist.trim()) return { type: 'none', lines: [], provider: PROVIDER };
    const search = new URL(ITUNES_SEARCH);
    search.searchParams.set('term', `${track.name} ${artist}`);
    search.searchParams.set('entity', 'song');
    search.searchParams.set('limit', '10');
    search.searchParams.set('country', 'US');
    const results = await fetchJson(search.toString(), combined);
    if (!results.ok || !Array.isArray(results.data?.results)) {
      return { type: 'none', lines: [], provider: PROVIDER };
    }
    const song = pickItunesSong(results.data.results as ItunesSong[], track);
    if (!song?.trackId) return { type: 'none', lines: [], provider: PROVIDER };

    const lyricUrl = `${LYRICAL_BASE}/apple-music/lyrics?id=${encodeURIComponent(String(song.trackId))}`;
    const lyricRes = await fetchJson(lyricUrl, combined);
    if (!lyricRes.ok || !lyricRes.data) return { type: 'none', lines: [], provider: PROVIDER };
    return parseAppleMusicPayload(lyricRes.data as AppleMusicPayload);
  } catch (error: any) {
    if (signal?.aborted) return { type: 'none', lines: [], provider: PROVIDER };
    return {
      type: 'error',
      lines: [],
      provider: PROVIDER,
      message: 'Apple Music did not return lyrics for this track.'
    };
  } finally {
    clearTimeout(timer);
  }
}
