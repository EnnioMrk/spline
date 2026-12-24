import type { LyricLine, LyricWord, Lyrics, Track } from '../model/types';
import { artistMatches, durationDeltaSeconds, textCoverage } from './lyricsMatch';

const LRCLIB_API = 'https://lrclib.net/api';
const LRCLIB_CLIENT = 'Spline (https://spline.ennio.vip)';
const LRCLIB_TIMEOUT_MS = 8000;

export interface LrclibRecord {
  id?: number;
  name?: string;
  trackName?: string;
  artistName?: string;
  albumName?: string;
  duration?: number;
  instrumental?: boolean;
  hasWordSync?: boolean;
  plainLyrics?: string | null;
  syncedLyrics?: string | null;
  lyricsfile?: string | null;
}

interface ParsedLyricsFile {
  lines: LyricLine[];
  hasWords: boolean;
}

const LRC_TIME = /\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]/g;
const ENHANCED_TIME = /<\d{1,3}:\d{1,2}(?:[.:]\d{1,3})?>/g;

function fractionMs(frac: string | undefined): number {
  if (!frac) return 0;
  if (frac.length === 1) return Number(frac) * 100;
  if (frac.length === 2) return Number(frac) * 10;
  return Number(frac.slice(0, 3));
}

function timestampMs(min: string, sec: string, frac?: string): number {
  return Number(min) * 60000 + Number(sec) * 1000 + fractionMs(frac);
}

function finalizeLines(input: LyricLine[]): LyricLine[] {
  const lines = input
    .filter((line) => line.text.trim().length > 0)
    .sort((a, b) => a.startMs - b.startMs);
  return lines.map((line, index) => {
    const next = lines[index + 1]?.startMs;
    const minEnd = line.startMs + 1;
    const given = Number.isFinite(line.endMs) && line.endMs > minEnd ? line.endMs : 0;
    const endMs = given || (next && next > line.startMs ? next : line.startMs + 6000);
    return {
      ...line,
      endMs: Math.max(minEnd, endMs),
      words: line.words?.length ? line.words : undefined
    };
  });
}

export function parseSyncedLrc(raw: string): LyricLine[] {
  const lines: LyricLine[] = [];
  for (const rawLine of raw.split(/\r?\n/)) {
    const times: number[] = [];
    let lastTagEnd = 0;
    LRC_TIME.lastIndex = 0;
    let match: RegExpExecArray | null;
    while ((match = LRC_TIME.exec(rawLine))) {
      times.push(timestampMs(match[1], match[2], match[3]));
      lastTagEnd = match.index + match[0].length;
    }
    if (times.length === 0) continue;
    const text = rawLine.slice(lastTagEnd).replace(ENHANCED_TIME, '').trim();
    if (!text) continue;
    for (const startMs of times) {
      lines.push({ startMs, endMs: 0, text });
    }
  }
  return finalizeLines(lines);
}

function yamlScalar(value: string): string {
  const trimmed = value.trim();
  if (trimmed.length >= 2 && trimmed.startsWith("'") && trimmed.endsWith("'")) {
    return trimmed.slice(1, -1).replace(/''/g, "'");
  }
  if (trimmed.length >= 2 && trimmed.startsWith('"') && trimmed.endsWith('"')) {
    try {
      const parsed = JSON.parse(trimmed);
      if (typeof parsed === 'string') return parsed;
    } catch {}
    return trimmed.slice(1, -1);
  }
  return trimmed;
}

/** Parses the line and word timing in an LRCLIB `lyricsfile` yaml text. */
export function parseLyricsfile(raw: string): ParsedLyricsFile {
  interface DraftWord {
    text: string;
    startMs?: number;
  }
  interface DraftLine {
    text: string;
    startMs?: number;
    endMs?: number;
    words: DraftWord[];
  }
  const drafts: DraftLine[] = [];
  let line: DraftLine | null = null;
  let word: DraftWord | null = null;
  let inWords = false;

  const flushWord = () => {
    word = null;
  };

  for (const rawLine of raw.split(/\r?\n/)) {
    const lineMatch = /^- text:\s*(.*)$/.exec(rawLine);
    if (lineMatch) {
      flushWord();
      line = { text: yamlScalar(lineMatch[1]), words: [] };
      drafts.push(line);
      inWords = false;
      continue;
    }
    if (!line) continue;
    if (/^  words:\s*$/.test(rawLine)) {
      inWords = true;
      continue;
    }
    const wordText = /^  - text:\s*(.*)$/.exec(rawLine);
    if (inWords && wordText) {
      flushWord();
      word = { text: yamlScalar(wordText[1]) };
      line.words.push(word);
      continue;
    }
    const start = /^( {2}| {4})start_ms:\s*(-?[\d.]+)\s*$/.exec(rawLine);
    if (start) {
      const value = Math.round(Number(start[2]));
      if (start[1].length === 2 || !word) {
        if (start[1].length === 2) line.startMs = value;
      }
      if (start[1].length === 4 && word) word.startMs = value;
      continue;
    }
    const end = /^  end_ms:\s*(-?[\d.]+)\s*$/.exec(rawLine);
    if (end) {
      line.endMs = Math.round(Number(end[1]));
    }
  }

  let hasWords = false;
  const lines: LyricLine[] = [];
  for (const draft of drafts) {
    const text = draft.text.trim();
    if (!text) continue;
    const startMs = Math.max(0, draft.startMs ?? 0);
    const endMs = draft.endMs ?? 0;
    const rawWords = text.split(/\s+/).filter(Boolean);
    let words: LyricWord[] | undefined;
    if (draft.words.length > 0) {
      const trimmed = draft.words
        .map((item) => ({ text: item.text.replace(/[ \t]+/g, ''), startMs: item.startMs }))
        .filter((item) => item.text.length > 0);
      if (trimmed.length === rawWords.length) {
        words = trimmed.map((item, index) => {
          const nextStart = trimmed[index + 1]?.startMs;
          const wordStart = Math.max(0, item.startMs ?? startMs);
          const wordEnd = Math.max(
            wordStart + 1,
            nextStart && nextStart > wordStart ? nextStart : endMs > wordStart ? endMs : wordStart + 400
          );
          return { startMs: wordStart, endMs: wordEnd, text: rawWords[index] };
        });
        hasWords = true;
      }
    }
    lines.push({ startMs, endMs, text, words });
  }
  return { lines: finalizeLines(lines), hasWords };
}

function plainLines(raw: string): LyricLine[] {
  return raw
    .split(/\r?\n/)
    .map((text) => text.trim())
    .filter(Boolean)
    .map((text) => ({ startMs: 0, endMs: 0, text }));
}

export function parseLrclibRecord(record: LrclibRecord): Lyrics {
  const provider = 'lrclib';
  if (record.instrumental) {
    return { type: 'instrumental', lines: [], provider };
  }
  if (typeof record.lyricsfile === 'string' && record.lyricsfile.trim()) {
    const parsed = parseLyricsfile(record.lyricsfile);
    if (parsed.hasWords && parsed.lines.length > 0) {
      return { type: 'word', lines: parsed.lines, provider };
    }
  }
  if (typeof record.syncedLyrics === 'string' && record.syncedLyrics.trim()) {
    const lines = parseSyncedLrc(record.syncedLyrics);
    if (lines.length > 0) return { type: 'line', lines, provider };
  }
  if (typeof record.plainLyrics === 'string' && record.plainLyrics.trim()) {
    const lines = plainLines(record.plainLyrics);
    if (lines.length > 0) return { type: 'plain', lines, provider };
  }
  return { type: 'none', lines: [], provider };
}

export function pickLrclibRecord(records: LrclibRecord[], track: Track): LrclibRecord | null {
  if (!Array.isArray(records) || records.length === 0) return null;
  const title = track.name;
  const artistNames = track.artists.map((artist) => artist.name).filter(Boolean);
  const durationMs = track.durationMs || 0;
  let best: { record: LrclibRecord; score: number } | null = null;
  for (const record of records) {
    const name = String(record.trackName || record.name || '');
    const recArtist = String(record.artistName || '');
    const titleScore = textCoverage(title, name);
    if (titleScore < 0.5 || !artistMatches(artistNames, recArtist)) continue;
    const recDuration = Number(record.duration) || 0;
    const delta = durationMs > 0 && recDuration > 0 ? durationDeltaSeconds(durationMs, recDuration * 1000) : 0;
    if (delta > 12) continue;
    const quality =
      record.instrumental ? 0 :
      typeof record.lyricsfile === 'string' && record.lyricsfile.trim() ? 3 :
      typeof record.syncedLyrics === 'string' && record.syncedLyrics.trim() ? 2 :
      typeof record.plainLyrics === 'string' && record.plainLyrics.trim() ? 1 : 0;
    if (quality === 0) continue;
    const score =
      titleScore * 4 +
      3 +
      quality * 3 -
      Math.min(delta, 12) * 0.35 +
      (record.hasWordSync && quality >= 2 ? 0.5 : 0);
    if (!best || score > best.score) best = { record, score };
  }
  return best?.record ?? null;
}

async function fetchJson(url: string, signal: AbortSignal): Promise<{ ok: boolean; status: number; data: any }> {
  const res = await fetch(url, {
    method: 'GET',
    headers: { Accept: 'application/json', 'Lrclib-Client': LRCLIB_CLIENT },
    signal
  });
  if (res.status === 404) return { ok: false, status: 404, data: null };
  if (!res.ok) return { ok: false, status: res.status, data: null };
  return { ok: true, status: res.status, data: await res.json() };
}

function getUrl(track: Track, artist: string): string {
  const params = new URLSearchParams();
  params.set('artist_name', artist);
  params.set('track_name', track.name);
  if (track.album?.name) params.set('album_name', track.album.name);
  if (track.durationMs > 0) params.set('duration', String(Math.round(track.durationMs / 1000)));
  return `${LRCLIB_API}/get?${params.toString()}`;
}

function searchUrl(track: Track, artist: string): string {
  const params = new URLSearchParams();
  params.set('track_name', track.name);
  if (artist) params.set('artist_name', artist);
  return `${LRCLIB_API}/search?${params.toString()}`;
}

export async function fetchLrclibLyrics(track: Track, signal?: AbortSignal): Promise<Lyrics> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), LRCLIB_TIMEOUT_MS);
  const combined = signal ? AbortSignal.any([signal, controller.signal]) : controller.signal;
  const provider = 'lrclib';
  try {
    const artist = track.artists[0]?.name || '';
    if (!track.name.trim() || !artist.trim()) {
      return { type: 'none', lines: [], provider };
    }
    const exact = await fetchJson(getUrl(track, artist), combined);
    if (exact.ok && exact.data && typeof exact.data === 'object' && !Array.isArray(exact.data)) {
      const parsed = parseLrclibRecord(exact.data as LrclibRecord);
      if (parsed.type !== 'none') return parsed;
    }
    const search = await fetchJson(searchUrl(track, artist), combined);
    if (search.ok && Array.isArray(search.data)) {
      const record = pickLrclibRecord(search.data as LrclibRecord[], track);
      if (record) {
        const parsed = parseLrclibRecord(record);
        if (parsed.type !== 'none') return parsed;
      }
    }
    return { type: 'none', lines: [], provider };
  } catch (error: any) {
    if (signal?.aborted) {
      return { type: 'none', lines: [], provider };
    }
    return {
      type: 'error',
      lines: [],
      provider,
      message: 'LRCLIB did not return lyrics for this track.'
    };
  } finally {
    clearTimeout(timer);
  }
}
