import type { LyricWord } from '../model/types';

export interface TimedTextSegment {
  text: string;
  startMs: number;
}

export function buildTimedWords(segments: TimedTextSegment[], lineText: string): LyricWord[] | undefined {
  const rawWords = lineText.split(/\s+/).filter(Boolean);
  const words: LyricWord[] = [];
  let current: { text: string; startMs: number } | null = null;
  const push = () => {
    if (current && current.text.length > 0) {
      words.push({ startMs: current.startMs, endMs: current.startMs + 1, text: current.text });
    }
    current = null;
  };
  for (const segment of segments) {
    const text = segment.text;
    let i = 0;
    while (i < text.length) {
      if (/\s/.test(text[i])) {
        push();
        while (i < text.length && /\s/.test(text[i])) i++;
        continue;
      }
      let j = i;
      while (j < text.length && !/\s/.test(text[j])) j++;
      const piece = text.slice(i, j);
      if (current) current.text += piece;
      else current = { text: piece, startMs: segment.startMs };
      i = j;
      if (i < text.length && /\s/.test(text[i])) push();
    }
  }
  push();
  if (words.length !== rawWords.length) return undefined;
  return words.map((word, index) => ({ ...word, text: rawWords[index] }));
}

export function normalizeLyricsText(value: string): string {
  return String(value || '')
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/\([^)]*\)|\[[^\]]*\]/g, ' ')
    .replace(/\b(feat|ft|featuring|with)\b\.?.*$/g, ' ')
    .replace(/[^a-z0-9]+/g, ' ')
    .trim();
}

export function lyricsTokens(value: string): string[] {
  const norm = normalizeLyricsText(value);
  return norm ? norm.split(/\s+/) : [];
}

/** How much of the expected text appears in the candidate text, from 0 to 1. */
export function textCoverage(expected: string, candidate: string): number {
  const wanted = lyricsTokens(expected);
  const found = new Set(lyricsTokens(candidate));
  if (wanted.length === 0 || found.size === 0) return 0;
  let common = 0;
  for (const token of wanted) if (found.has(token)) common++;
  return common / wanted.length;
}

export function durationDeltaSeconds(expectedMs: number, candidateMs: number): number {
  if (!(expectedMs > 0) || !(candidateMs > 0)) return 0;
  return Math.abs(expectedMs - candidateMs) / 1000;
}

export function artistMatches(expectedArtists: string[], candidateArtist: string): boolean {
  if (expectedArtists.length === 0) return true;
  const candidate = lyricsTokens(candidateArtist);
  if (candidate.length === 0) return false;
  const set = new Set(candidate);
  const joined = normalizeLyricsText(candidateArtist);
  return expectedArtists.some((artist) => {
    const norm = normalizeLyricsText(artist);
    if (!norm) return false;
    if (joined.includes(norm)) return true;
    const wanted = lyricsTokens(artist);
    return wanted.length > 0 && wanted.every((token) => set.has(token));
  });
}

export function isCreditLine(text: string): boolean {
  const trimmed = String(text || '').trim();
  if (!trimmed) return true;
  return /^(作词|作曲|编曲|制作人?|监制|混音|母带|录音|吉他|贝斯|鼓|弦乐|和声|出品|发行|词|曲|演唱)\s*[:：]/i.test(trimmed)
    || /^(lyrics by|written by|composed by|produced by|arranged by|mixed by|mastered by|producer|composer|arranger)\s*[:：]/i.test(trimmed)
    || /^(作词|作曲|编曲|制作|监制)\s*[:：]?/.test(trimmed) && trimmed.length < 80 && /[:：]/.test(trimmed);
}
