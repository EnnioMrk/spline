import type { LyricsAdapter } from '../model/adapter';
import type { LyricLine, Lyrics, LyricsProviderOption, Track } from '../model/types';
import { cosmosGet } from './fetch';
import { idFromUri } from '../model/normalize';
import { fetchLrclibLyrics } from './lrclib';
import { fetchAppleMusicLyrics } from './appleMusic';
import { fetchLyricsOvh } from './lyricsOvh';
import { fetchNeteaseLyrics } from './netease';

export function parseColorLyrics(raw: any): Lyrics {
  const payload = raw?.lyrics ?? raw?.colorLyrics ?? raw;
  if (!payload) return { type: 'none', lines: [], provider: 'spotify' };
  const sync = String(payload.syncType || payload.type || '').toUpperCase();
  if (sync.includes('INSTRUMENTAL')) return { type: 'instrumental', lines: [], provider: 'spotify' };
  if (sync.includes('UNSYNCED')) {
    const linesRaw = payload.lines ?? [];
    if (!linesRaw.length) return { type: 'none', lines: [], provider: 'spotify' };
    return { type: 'none', lines: [], provider: 'spotify' };
  }
  const rawLines = Array.isArray(payload.lines) ? payload.lines : [];
  if (!rawLines.length) return { type: 'none', lines: [], provider: 'spotify' };
  const starts = rawLines.map((l: any) => {
    const v = Number(l.startTimeMs ?? l.startMs ?? l.start ?? 0);
    return Number.isFinite(v) ? v : 0;
  });
  const hasWords = rawLines.some((l: any) => Array.isArray(l.words) && l.words.length > 0 || Array.isArray(l.syllables) && l.syllables.length > 0);
  const lines: LyricLine[] = rawLines.map((l: any, i: number) => {
    const startMs = starts[i];
    const nextStart = i + 1 < starts.length ? starts[i + 1] : startMs + 6000;
    const endMs = Number(l.endTimeMs) > startMs ? Number(l.endTimeMs) : Math.max(startMs + 1, nextStart);
    let words: LyricLine['words'];
    if (Array.isArray(l.words) && l.words.length) {
      words = l.words.map((w: any) => ({
        startMs: Number(w.startTimeMs ?? w.startMs ?? w.start ?? startMs),
        endMs: Number(w.endTimeMs ?? w.endMs ?? w.end ?? endMs),
        text: String(w.text ?? w.word ?? w.words ?? '')
      }));
    } else if (Array.isArray(l.syllables) && l.syllables.length) {
      const full = String(l.words ?? l.text ?? '');
      let charOffset = 0;
      words = l.syllables.map((s: any, si: number) => {
        const numChars = Math.max(0, Number(s.numChars ?? 1));
        const text = full.slice(charOffset, charOffset + numChars);
        charOffset += numChars;
        const start = Number(s.startTimeMs ?? startMs);
        const next = l.syllables[si + 1]?.startTimeMs;
        return { startMs: start, endMs: Number(next ?? endMs), text };
      }).filter((w: any) => w.text.length > 0);
    }
    return {
      startMs,
      endMs,
      text: String(l.words ?? l.text ?? ''),
      words: words && words.length ? words : undefined
    };
  });
  return { type: hasWords ? 'word' : 'line', lines, provider: 'spotify' };
}

async function getSpotifyLyrics(track: Track): Promise<Lyrics> {
  if (!track || track.isLocal) return { type: 'none', lines: [], provider: 'spotify' };
  const id = idFromUri(track.uri);
  if (!id) return { type: 'none', lines: [], provider: 'spotify' };
  const url = `https://spclient.wg.spotify.com/color-lyrics/v2/track/${encodeURIComponent(id)}?format=json&vocalRemoval=false&market=from_token`;
  try {
    const raw = await cosmosGet<any>(url);
    return parseColorLyrics(raw);
  } catch (e: any) {
    const status = e?.status ?? e?.statusCode;
    if (status === 404) return { type: 'none', lines: [], provider: 'spotify' };
    return { type: 'error', lines: [], provider: 'spotify', message: 'Spotify did not return lyrics for this track.' };
  }
}

interface LyricsSource {
  id: string;
  label: string;
  load: (track: Track) => Promise<Lyrics>;
}

const SOURCES: LyricsSource[] = [
  { id: 'apple-music', label: 'Apple Music', load: (track) => fetchAppleMusicLyrics(track) },
  { id: 'lrclib', label: 'LRCLIB', load: (track) => fetchLrclibLyrics(track) },
  { id: 'netease', label: 'NetEase', load: (track) => fetchNeteaseLyrics(track) },
  { id: 'spotify', label: 'Spotify', load: (track) => getSpotifyLyrics(track) },
  { id: 'lyrics-ovh', label: 'Lyrics.ovh', load: (track) => fetchLyricsOvh(track) }
];

const SOURCE_ORDER = new Map(SOURCES.map((source, index) => [source.id, index]));

interface CachedLyrics {
  results: Record<string, Lyrics>;
  best: Lyrics;
  availableProviders: LyricsProviderOption[];
}

const lyricsCache = new Map<string, CachedLyrics>();
const MAX_CACHE = 60;

function hasText(result: Lyrics | null | undefined): boolean {
  return Boolean(result && (result.type === 'line' || result.type === 'word' || result.type === 'plain') && result.lines.length > 0);
}

function syncRank(result: Lyrics): number {
  if (result.type === 'word') return 3;
  if (result.type === 'line') return 2;
  if (result.type === 'plain') return 1;
  return 0;
}

function compareResults(a: { id: string; result: Lyrics }, b: { id: string; result: Lyrics }): number {
  const rank = syncRank(b.result) - syncRank(a.result);
  if (rank !== 0) return rank;
  return (SOURCE_ORDER.get(a.id) ?? 99) - (SOURCE_ORDER.get(b.id) ?? 99);
}

async function fetchAllLyrics(track: Track): Promise<CachedLyrics> {
  const loaded = await Promise.all(SOURCES.map(async (source) => {
    try {
      const result = await source.load(track);
      return { id: source.id, label: source.label, result: { ...result, provider: source.id } };
    } catch {
      return {
        id: source.id,
        label: source.label,
        result: {
          type: 'error' as const,
          lines: [],
          provider: source.id,
          message: `${source.label} did not return lyrics for this track.`
        }
      };
    }
  }));

  const results: Record<string, Lyrics> = {};
  const usable: { id: string; label: string; result: Lyrics }[] = [];
  for (const entry of loaded) {
    results[entry.id] = entry.result;
    if (hasText(entry.result)) usable.push(entry);
  }
  usable.sort(compareResults);

  const availableProviders: LyricsProviderOption[] = usable.map((entry) => ({
    id: entry.id,
    label: entry.label
  }));

  if (usable.length > 0) {
    return {
      results,
      availableProviders,
      best: { ...usable[0].result, availableProviders }
    };
  }

  const instrumental = loaded.find((entry) => entry.result.type === 'instrumental');
  if (instrumental) {
    return {
      results,
      availableProviders: [],
      best: { type: 'instrumental', lines: [], provider: instrumental.id, availableProviders: [] }
    };
  }
  const none = loaded.find((entry) => entry.result.type === 'none');
  if (none) {
    return {
      results,
      availableProviders: [],
      best: { type: 'none', lines: [], provider: none.id, availableProviders: [] }
    };
  }
  const error = loaded.find((entry) => entry.result.type === 'error') || loaded[0];
  return {
    results,
    availableProviders: [],
    best: { ...error.result, availableProviders: [] }
  };
}

function cacheLyrics(track: Track, entry: CachedLyrics): CachedLyrics {
  const key = track.uri || track.id;
  lyricsCache.delete(key);
  lyricsCache.set(key, entry);
  while (lyricsCache.size > MAX_CACHE) {
    const oldest = lyricsCache.keys().next().value;
    if (oldest === undefined) break;
    lyricsCache.delete(oldest);
  }
  return entry;
}

export function createLyricsAdapter(): LyricsAdapter {
  return {
    async getLyrics(track, provider) {
      if (!track) return { type: 'none', lines: [], provider: provider || 'apple-music' };
      if (track.isLocal) return { type: 'none', lines: [], provider: provider || 'apple-music' };
      const key = track.uri || track.id;
      let entry = lyricsCache.get(key);
      if (!entry) {
        entry = cacheLyrics(track, await fetchAllLyrics(track));
      }
      const requested = provider && provider !== 'auto' ? provider : '';
      const selected = requested ? entry.results[requested] : null;
      const result = selected && hasText(selected) ? selected : entry.best;
      return {
        ...result,
        availableProviders: entry.availableProviders.length > 0
          ? entry.availableProviders
          : result.availableProviders
      };
    },
    getProviders() {
      return SOURCES.map((source) => ({ id: source.id, label: source.label }));
    }
    // These providers have no report endpoint. The report dialog copies debug details instead.
  };
}
