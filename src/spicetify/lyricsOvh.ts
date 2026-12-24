import type { Lyrics, Track } from '../model/types';
import { isCreditLine } from './lyricsMatch';

const PROVIDER = 'lyrics-ovh';
const TIMEOUT_MS = 8000;

export function parseLyricsOvh(payload: any): Lyrics {
  const raw: string = typeof payload?.lyrics === 'string' ? payload.lyrics : '';
  const lines = raw
    .split(/\r?\n/)
    .map((text) => text.trim())
    .filter((text) => text.length > 0 && !isCreditLine(text))
    .map((text) => ({ startMs: 0, endMs: 0, text }));
  if (lines.length === 0) return { type: 'none', lines: [], provider: PROVIDER };
  return { type: 'plain', lines, provider: PROVIDER };
}

export async function fetchLyricsOvh(track: Track, signal?: AbortSignal): Promise<Lyrics> {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), TIMEOUT_MS);
  const combined = signal ? AbortSignal.any([signal, controller.signal]) : controller.signal;
  try {
    const artist = track.artists[0]?.name || '';
    if (!track.name.trim() || !artist.trim()) return { type: 'none', lines: [], provider: PROVIDER };
    const url = `https://api.lyrics.ovh/v1/${encodeURIComponent(artist)}/${encodeURIComponent(track.name)}`;
    const res = await fetch(url, { headers: { Accept: 'application/json' }, signal: combined });
    if (!res.ok) return { type: 'none', lines: [], provider: PROVIDER };
    return parseLyricsOvh(await res.json());
  } catch (error: any) {
    if (signal?.aborted) return { type: 'none', lines: [], provider: PROVIDER };
    return {
      type: 'error',
      lines: [],
      provider: PROVIDER,
      message: 'Lyrics.ovh did not return lyrics for this track.'
    };
  } finally {
    clearTimeout(timer);
  }
}
