import { useEffect, useRef, useState } from 'react';
import { usePrefersReducedMotion } from '../app/context';
import type { Lyrics, LyricLine } from '../model/types';

export interface LyricsCanvasProps {
  lyrics: Lyrics;
  getProgress: () => number;
  offsetMs: number;
  onSeek: (ms: number) => void;
  onReport?: (lineIndex?: number) => void;
  onActiveLineChange?: (index: number) => void;
}

const FONT_FAMILY = '"Montserrat", system-ui, sans-serif';
const FONT_SIZE = 32;
const FONT_WEIGHT = 600;
const LINE_HEIGHT = 44.8;
const PADDING_Y = 20;
const PADDING_X = 8;
const SIDE_INSET = 24;
const TOP_INSET = 32;
const INACTIVE_ALPHA = 0.3;
const FREE_SCROLL_TIMEOUT = 6000;
const TARGET_RATIO = 0.37;
const EXIT_FADE_MS = 500;
const LINE_END_PAD_MS = 50;
const WIPE = {
  lead: 0.1,
  span: 1.6,
  from: -0.2,
  to: 1.4,
  band: 0.1,
  glowSpan: 1.2,
  glowMin: 1200,
  glowRadius: 12.8,
  longWordMs: 1500
} as const;

interface Token {
  text: string;
  x: number;
  width: number;
  startMs: number;
  endMs: number;
  hasTiming: boolean;
  space: boolean;
}
interface Row {
  tokens: Token[];
  width: number;
}
interface LayoutLine {
  index: number;
  top: number;
  height: number;
  rows: Row[];
  line: LyricLine;
  startMs: number;
  endMs: number;
  nextStartMs: number;
}

function mainFont() { return `${FONT_WEIGHT} ${FONT_SIZE}px ${FONT_FAMILY}`; }
const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
const easeOut = (t: number) => 1 - Math.pow(1 - clamp01(t), 3);
const white = (a: number) => `rgba(255, 255, 255, ${clamp01(a).toFixed(3)})`;

function lineTokens(line: LyricLine, index: number, lines: LyricLine[]): Omit<Token, 'x' | 'width' | 'space'>[] {
  const nextStartMs = index + 1 < lines.length ? lines[index + 1].startMs : Number.POSITIVE_INFINITY;
  const lineEnd = line.endMs || nextStartMs;
  const rawWords = (line.text || '').trim().split(/\s+/).filter(Boolean);
  if (line.words && line.words.length === rawWords.length && line.words.length > 0) {
    return line.words.map((w, i) => ({
      text: rawWords[i],
      startMs: w.startMs,
      endMs: w.endMs,
      hasTiming: true
    }));
  }
  return [{ text: line.text || '', startMs: line.startMs, endMs: Math.max(line.startMs, line.endMs || lineEnd), hasTiming: true }];
}

export function LyricsCanvas({ lyrics, getProgress, offsetMs, onSeek, onReport, onActiveLineChange }: LyricsCanvasProps) {
  const timed = lyrics.type === 'line' || lyrics.type === 'word';
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const reduced = usePrefersReducedMotion();
  const [freeScrolling, setFreeScrolling] = useState(false);
  const [atTop, setAtTop] = useState(true);
  const [atBottom, setAtBottom] = useState(true);
  const stateRef = useRef({
    scrollY: 0,
    targetScrollY: 0,
    manualScrollY: 0,
    freeScrollUntil: 0,
    activeIndex: -1,
    layouts: [] as LayoutLine[],
    dragging: false
  });

  useEffect(() => {
    const canvas = canvasRef.current;
    const wrap = wrapRef.current;
    if (!canvas || !wrap) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    let raf = 0;
    let stopped = false;
    const dpr = Math.min(2, window.devicePixelRatio || 1);
    let width = 0;
    let height = 0;
    let ascent = 23;
    let descent = 9;
    let baselineInRow = 28;

    const measureAndLayout = () => {
      const rect = wrap.getBoundingClientRect();
      width = Math.max(100, rect.width);
      height = Math.max(100, rect.height);
      if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
        canvas.width = Math.round(width * dpr);
        canvas.height = Math.round(height * dpr);
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.font = mainFont();
      const probe = ctx.measureText('Mg');
      ascent = probe.actualBoundingBoxAscent || 23;
      descent = probe.actualBoundingBoxDescent || 9;
      baselineInRow = Math.floor((LINE_HEIGHT - ascent - descent) / 2) + ascent;
      const left = SIDE_INSET + PADDING_X;
      const maxW = Math.max(40, width - left * 2);
      const layouts: LayoutLine[] = [];
      let top = TOP_INSET;
      const spaceWidth = ctx.measureText(' ').width;
      for (let i = 0; i < lyrics.lines.length; i++) {
        const line = lyrics.lines[i];
        const source = lineTokens(line, i, lyrics.lines);
        const rows: Row[] = [];
        let rowTokens: Token[] = [];
        let x = 0;
        const splitToFit = (text: string): string[] => {
          if (ctx.measureText(text).width <= maxW) return [text];
          const pieces: string[] = [];
          let current = '';
          for (const ch of Array.from(text)) {
            const next = current + ch;
            if (current && ctx.measureText(next).width > maxW) {
              pieces.push(current);
              current = ch;
            } else {
              current = next;
            }
          }
          if (current) pieces.push(current);
          return pieces;
        };
        for (const token of source) {
          const pieces = splitToFit(token.text);
          for (let p = 0; p < pieces.length; p++) {
            const piece = pieces[p];
            const w = ctx.measureText(piece).width;
            if (x > 0 && x + w > maxW) {
              rows.push({ tokens: rowTokens, width: x });
              rowTokens = [];
              x = 0;
            }
            rowTokens.push({ ...token, text: piece, x, width: w, space: false });
            x += w;
            if (p === pieces.length - 1) {
              // space after each word for x advancement; keep a space token for accurate text runs
              const nx = x + spaceWidth;
              if (nx <= maxW) {
                rowTokens.push({ text: ' ', x, width: spaceWidth, startMs: token.startMs, endMs: token.endMs, hasTiming: false, space: true });
                x = nx;
              }
            }
          }
        }
        if (rowTokens.length) rows.push({ tokens: rowTokens, width: x });
        if (rows.length === 0) rows.push({ tokens: [], width: 0 });
        const h = PADDING_Y * 2 + rows.length * LINE_HEIGHT;
        layouts.push({
          index: i,
          top,
          height: h,
          rows,
          line,
          startMs: line.startMs,
          endMs: line.endMs,
          nextStartMs: i + 1 < lyrics.lines.length ? lyrics.lines[i + 1].startMs : Number.POSITIVE_INFINITY
        });
        top += h;
      }
      stateRef.current.layouts = layouts;
    };

    measureAndLayout();
    const ro = new ResizeObserver(() => measureAndLayout());
    ro.observe(wrap);

    const findActive = (progress: number) => {
      const lines = lyrics.lines;
      if (!timed || !lines.length) return -1;
      const t = progress + offsetMs;
      let idx = -1;
      for (let i = 0; i < lines.length; i++) {
        if (t >= lines[i].startMs) idx = i;
        else break;
      }
      return idx;
    };

    const maxScrollFor = (layouts: LayoutLine[]) => {
      const last = layouts[layouts.length - 1];
      if (!last) return 0;
      const content = last.top + last.height;
      const tail = 1 - TARGET_RATIO;
      const bottom = Math.max(
        last.top + last.height / 2 + height * tail - content,
        height - content,
        height * tail - last.height / 2,
        0
      );
      return Math.max(0, content + Math.ceil(bottom) - height);
    };

    const draw = (now: number) => {
      if (stopped) return;
      const s = stateRef.current;
      const progress = getProgress();
      const t = progress + offsetMs;
      const active = findActive(progress);
      if (active !== s.activeIndex) {
        s.activeIndex = active;
        onActiveLineChange?.(active);
        if (!s.dragging) s.freeScrollUntil = 0;
      }
      const layouts = s.layouts;
      const maxScroll = maxScrollFor(layouts);
      const activeLayout = layouts[active];
      if (s.freeScrollUntil && now < s.freeScrollUntil) {
        // user is free scrolling
      } else {
        if (s.freeScrollUntil) { s.freeScrollUntil = 0; setFreeScrolling(false); }
        if (activeLayout) {
          s.targetScrollY = activeLayout.top + activeLayout.height / 2 - height * TARGET_RATIO;
        } else {
          s.targetScrollY = 0;
        }
      }
      s.targetScrollY = Math.max(0, Math.min(maxScroll, s.targetScrollY));
      const lerp = reduced ? 1 : 0.11;
      s.scrollY += (s.targetScrollY - s.scrollY) * lerp;

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, width, height);
      ctx.textBaseline = 'alphabetic';
      ctx.textAlign = 'left';
      ctx.font = mainFont();
      const left = SIDE_INSET + PADDING_X;

      for (const layout of layouts) {
        const screenTop = layout.top - s.scrollY;
        if (screenTop < -layout.height * 1.2 || screenTop > height + layout.height * 1.2) continue;
        const lineEnd = Math.max(layout.nextStartMs, layout.endMs + LINE_END_PAD_MS);
        const exitOpacity = t < lineEnd ? 1 : 1 - easeOut(clamp01((t - lineEnd) / EXIT_FADE_MS));
        layout.rows.forEach((row, rowIndex) => {
          const y = screenTop + PADDING_Y + rowIndex * LINE_HEIGHT + baselineInRow;
          // base (inactive) text
          ctx.fillStyle = white(timed ? INACTIVE_ALPHA : 1);
          ctx.shadowBlur = 0;
          for (const token of row.tokens) {
            if (token.space) continue;
            ctx.fillText(token.text, left + token.x, y);
          }
          if (!timed || exitOpacity <= 0) return;
          for (const token of row.tokens) {
            if (token.space) continue;
            if (t < token.startMs) continue;
            const px = left + token.x;
            const duration = Math.max(0, token.endMs - token.startMs);
            if (t >= lineEnd) {
              ctx.fillStyle = white(exitOpacity);
              ctx.fillText(token.text, px, y);
              continue;
            }
            const elapsed = t - token.startMs;
            if (duration <= 0) {
              const a = easeOut(clamp01(elapsed / 330));
              if (a > 0) {
                ctx.fillStyle = white(a);
                ctx.fillText(token.text, px, y);
              }
              continue;
            }
            const swipeMs = duration * WIPE.span;
            const swipeTime = Math.min(elapsed + duration * WIPE.lead, swipeMs);
            const solid = WIPE.from + ((WIPE.to - WIPE.from) * swipeTime) / swipeMs;
            const clear = solid + WIPE.band;
            const glow = duration > WIPE.longWordMs ? Math.max(0, 1 - elapsed / Math.max(duration * WIPE.glowSpan, WIPE.glowMin)) * WIPE.glowRadius : 0;
            if (solid >= 1) {
              ctx.save();
              ctx.fillStyle = white(1);
              if (glow > 0.01) { ctx.shadowColor = white(1); ctx.shadowBlur = glow; }
              ctx.fillText(token.text, px, y);
              ctx.restore();
              continue;
            }
            const w = Math.max(1, token.width);
            const gradient = ctx.createLinearGradient(px, y, px + w, y);
            const alphaAt = (offset: number) => clamp01((clear - offset) / Math.max(1e-6, clear - solid));
            if (solid <= 0) {
              gradient.addColorStop(0, white(alphaAt(0)));
            } else {
              gradient.addColorStop(0, white(1));
              if (solid < 1) gradient.addColorStop(solid, white(alphaAt(solid)));
            }
            if (clear > 0 && clear < 1) gradient.addColorStop(clear, white(0));
            if (clear < 1) gradient.addColorStop(Math.min(1, Math.max(clear, 0.0001)), white(0));
            gradient.addColorStop(1, white(alphaAt(1)));
            ctx.save();
            ctx.fillStyle = gradient;
            if (glow > 0.01) { ctx.shadowColor = white(1); ctx.shadowBlur = glow; }
            ctx.fillText(token.text, px, y);
            ctx.restore();
          }
        });
      }
      const top = s.scrollY <= 4;
      const bottom = s.scrollY >= maxScroll - 4;
      if (top !== atTop) setAtTop(top);
      if (bottom !== atBottom) setAtBottom(bottom);
      raf = requestAnimationFrame(draw);
    };
    raf = requestAnimationFrame(draw);
    return () => {
      stopped = true;
      cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, [lyrics, timed, offsetMs, reduced, getProgress, onActiveLineChange]);

  useEffect(() => {
    const wrap = wrapRef.current;
    if (!wrap) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const s = stateRef.current;
      const layout = s.layouts[s.layouts.length - 1];
      const content = layout ? layout.top + layout.height : 0;
      const maxScroll = Math.max(0, content - wrap.clientHeight * 0.4);
      if (!s.freeScrollUntil) s.manualScrollY = s.scrollY;
      s.manualScrollY = Math.max(0, Math.min(maxScroll, s.manualScrollY + e.deltaY));
      s.targetScrollY = s.manualScrollY;
      s.scrollY = s.manualScrollY;
      if (!s.freeScrollUntil) {
        s.freeScrollUntil = performance.now() + FREE_SCROLL_TIMEOUT;
        setFreeScrolling(true);
      } else {
        s.freeScrollUntil = performance.now() + FREE_SCROLL_TIMEOUT;
      }
    };
    wrap.addEventListener('wheel', onWheel, { passive: false });
    return () => wrap.removeEventListener('wheel', onWheel);
  }, []);

  useEffect(() => {
    if (!freeScrolling) return;
    const id = window.setInterval(() => {
      if (performance.now() >= stateRef.current.freeScrollUntil) {
        stateRef.current.freeScrollUntil = 0;
        setFreeScrolling(false);
      }
    }, 250);
    return () => window.clearInterval(id);
  }, [freeScrolling]);

  const hitLine = (clientY: number): LayoutLine | null => {
    const wrap = wrapRef.current;
    if (!wrap) return null;
    const rect = wrap.getBoundingClientRect();
    const y = clientY - rect.top;
    const s = stateRef.current;
    const docY = y + s.scrollY;
    for (const layout of s.layouts) {
      if (docY >= layout.top && docY <= layout.top + layout.height) return layout;
    }
    return null;
  };

  return (
    <div
      ref={wrapRef}
      className={`sp-lyrics-stage ${freeScrolling ? 'is-free' : ''}`}
      onClick={(e) => {
        if (!timed) return;
        const hit = hitLine(e.clientY);
        if (hit) onSeek(hit.startMs);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        const hit = hitLine(e.clientY);
        onReport?.(hit?.index);
      }}
    >
      <canvas ref={canvasRef} className="sp-lyrics-canvas" />
      <div className={`sp-lyrics-fog sp-lyrics-fog-top ${atTop ? 'is-faded' : ''}`} aria-hidden="true" />
      <div className={`sp-lyrics-fog sp-lyrics-fog-bottom ${atBottom ? 'is-faded' : ''}`} aria-hidden="true" />
      {freeScrolling && <div className="sp-lyrics-free-chip">Free scroll · returns to current line</div>}
    </div>
  );
}
