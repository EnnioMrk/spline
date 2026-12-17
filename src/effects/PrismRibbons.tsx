import { memo, useEffect, useRef } from 'react';

export interface PrismRibbonsProps {
  playing?: boolean;
  className?: string;
}

const RIBBON_COUNT = 6;
const RIBBON_SEGMENTS = 96;
const LIVE_DELAY_MS = 1000 / 60;
const CALM_DELAY_MS = 1000 / 24;
const TIMING_SLACK_MS = 1.5;

function readPalette(canvas: HTMLCanvasElement) {
  const appRoot = canvas.closest('.sp-app');
  const light = Boolean(appRoot?.classList.contains('sp-theme-light'));
  const style = getComputedStyle(canvas);
  const accent = style.getPropertyValue('--sp-accent-text').trim() || style.getPropertyValue('--sp-accent').trim();
  return { light, accent: accent || (light ? '#2443d4' : '#9dbbff') };
}

function ribbonGeometry(index: number, phase: number, pulse: number) {
  const direction = index % 2 === 0 ? 1 : -1;
  const twist = (index - (RIBBON_COUNT - 1) / 2) * 0.2 * 0.7 + 0.18 * Math.sin(phase * 0.35 + index * 0.9);
  const spin = phase * (0.28 + pulse * 0.32) * direction + index * 0.55;
  const amplitude = 0.86 + (index % 3) * 0.06;
  const ripple = 0.14 + pulse * 0.06;
  const head = (((phase * (0.12 + pulse * 0.08) * direction + index * 0.17) % 1) + 1) % 1;
  return {
    twist,
    spin,
    amplitude,
    ripple,
    cos: Math.cos(twist),
    sin: Math.sin(twist),
    head,
    direction
  };
}

function projectPoint(
  angle: number,
  phase: number,
  index: number,
  geo: ReturnType<typeof ribbonGeometry>,
  cx: number,
  cy: number,
  rx: number,
  ry: number,
  scale: number
) {
  const breathe =
    1 +
    geo.ripple * Math.sin(3 * angle + phase * 0.8 + index * 0.7) +
    0.05 * Math.sin(5 * angle - phase * 0.55 + index);
  const x = Math.cos(angle) * geo.amplitude * breathe;
  const y = Math.sin(angle) * 0.58 * breathe + Math.sin(angle * 2 + phase * 0.45 + index * 0.8) * 0.18;
  const rotatedX = x * geo.cos - y * geo.sin;
  const rotatedY = x * geo.sin + y * geo.cos;
  return {
    x: cx + rotatedX * rx * scale,
    y: cy + rotatedY * ry * scale * 1.28
  };
}

function buildOrbitPath(
  cx: number,
  cy: number,
  rx: number,
  ry: number,
  index: number,
  phase: number,
  pulse: number,
  scale: number
) {
  const geo = ribbonGeometry(index, phase, pulse);
  const path = new Path2D();
  for (let step = 0; step <= RIBBON_SEGMENTS; step++) {
    const point = projectPoint((step / RIBBON_SEGMENTS) * Math.PI * 2 + geo.spin, phase, index, geo, cx, cy, rx, ry, scale);
    if (step === 0) path.moveTo(point.x, point.y);
    else path.lineTo(point.x, point.y);
  }
  path.closePath();
  return path;
}

function buildHeadPath(
  cx: number,
  cy: number,
  rx: number,
  ry: number,
  index: number,
  phase: number,
  pulse: number,
  scale: number
) {
  const geo = ribbonGeometry(index, phase, pulse);
  const startIndex = Math.floor(geo.head * RIBBON_SEGMENTS);
  const span = 8 + Math.round(pulse * 6);
  const path = new Path2D();
  for (let step = 0; step <= span; step++) {
    const segment = (startIndex + step) % RIBBON_SEGMENTS;
    const point = projectPoint((segment / RIBBON_SEGMENTS) * Math.PI * 2 + geo.spin, phase, index, geo, cx, cy, rx, ry, scale);
    if (step === 0) path.moveTo(point.x, point.y);
    else path.lineTo(point.x, point.y);
  }
  return path;
}

/**
 * Animated prism-ribbon hero effect. Six harmonic ribbon loops orbit in a
 * shallow perspective plane with moving highlights. The canvas pauses when the
 * window is hidden, unfocused, or scrolled away, and draws a still frame for
 * reduced motion.
 */
function PrismRibbons({ playing = false, className = '' }: PrismRibbonsProps) {
  const ribbonCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const hoveredRef = useRef(false);
  const activeRef = useRef(playing);
  const repaintRef = useRef<() => void>(() => {});
  activeRef.current = playing;

  useEffect(() => {
    repaintRef.current();
  }, [playing]);

  useEffect(() => {
    const canvas = ribbonCanvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;

    let palette = readPalette(canvas);
    const motionQuery = typeof window !== 'undefined' ? window.matchMedia?.('(prefers-reduced-motion: reduce)') : null;
    let still = Boolean(motionQuery?.matches);

    let pixelRatio = Math.min(window.devicePixelRatio || 1, 2);
    let cssWidth = 0;
    let cssHeight = 0;
    let frameHandle: number | null = null;
    let lastPaint = performance.now();
    let clock = 0.7;
    let pulse = activeRef.current ? 1 : 0;
    let hover = 0;
    let onScreen = true;
    let windowFocused = typeof document !== 'undefined' ? document.hasFocus() : true;

    const measure = () => {
      const nextW = Math.max(1, Math.round(canvas.clientWidth));
      const nextH = Math.max(1, Math.round(canvas.clientHeight));
      const nextRatio = Math.min(window.devicePixelRatio || 1, 2);
      if (nextW === cssWidth && nextH === cssHeight && nextRatio === pixelRatio) return;
      cssWidth = nextW;
      cssHeight = nextH;
      pixelRatio = nextRatio;
      canvas.width = Math.round(cssWidth * pixelRatio);
      canvas.height = Math.round(cssHeight * pixelRatio);
    };
    measure();

    const canRun = () => !still && onScreen && windowFocused && !document.hidden;
    const delayForState = () => (activeRef.current || hoveredRef.current || pulse > 0.05 ? LIVE_DELAY_MS : CALM_DELAY_MS);

    const paint = (now: number) => {
      measure();
      if (cssWidth <= 1 || cssHeight <= 1) return;
      if (still) {
        pulse = activeRef.current ? 1 : 0;
        hover = 0;
        clock = 0.7;
      } else {
        const delta = Math.min(Math.max((now - lastPaint) / 1000, 0), 0.05);
        lastPaint = now;
        pulse += ((activeRef.current ? 1 : 0) - pulse) * Math.min(1, delta * 5);
        hover += ((hoveredRef.current ? 1 : 0) - hover) * Math.min(1, delta * 8);
        clock += delta * (0.55 + pulse * 0.95 + hover * 0.35);
      }

      ctx.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
      ctx.clearRect(0, 0, cssWidth, cssHeight);
      ctx.lineCap = 'round';
      ctx.lineJoin = 'round';
      ctx.globalCompositeOperation = palette.light ? 'source-over' : 'lighter';

      const cx = cssWidth * 0.5;
      const cy = cssHeight * 0.5;
      const rx = cssWidth * 0.42;
      const ry = cssHeight * 0.42;
      const scale = 1 + hover * 0.05 + pulse * 0.04;

      for (let index = 0; index < RIBBON_COUNT; index++) {
        const depth = 1 - Math.abs(index - (RIBBON_COUNT - 1) / 2) / ((RIBBON_COUNT + 1) / 2);
        const orbit = buildOrbitPath(cx, cy, rx, ry, index, clock, pulse, scale);
        ctx.strokeStyle = palette.accent;
        ctx.globalAlpha = (palette.light ? 0.06 : 0.09) * (0.7 + depth * 0.6) * (0.75 + pulse * 0.25);
        ctx.lineWidth = 12 + depth * 7;
        ctx.stroke(orbit);
        ctx.globalAlpha = (palette.light ? 0.14 : 0.19) * (0.65 + depth * 0.55) * (0.8 + pulse * 0.2);
        ctx.lineWidth = 4.5 + depth * 2.6;
        ctx.stroke(orbit);
        ctx.globalAlpha = (palette.light ? 0.46 : 0.58) * (0.55 + depth * 0.45) * (0.82 + pulse * 0.18);
        ctx.lineWidth = 1.3 + depth * 1.05;
        ctx.stroke(orbit);

        if (index % 2 === 0) {
          const head = buildHeadPath(cx, cy, rx, ry, index, clock, pulse, scale);
          ctx.globalAlpha = (palette.light ? 0.62 : 0.86) * (0.72 + pulse * 0.28);
          ctx.lineWidth = 2.2 + depth * 1.3;
          ctx.stroke(head);
          ctx.globalAlpha = (palette.light ? 0.2 : 0.32) * (0.75 + pulse * 0.25);
          ctx.lineWidth = 8 + depth * 3;
          ctx.stroke(head);
        }
      }

      ctx.globalAlpha = 1;
      ctx.globalCompositeOperation = 'source-over';
    };

    const stopLoop = () => {
      if (frameHandle !== null) cancelAnimationFrame(frameHandle);
      frameHandle = null;
    };

    const tick = (now: number) => {
      frameHandle = null;
      if (!canRun()) return;
      frameHandle = requestAnimationFrame(tick);
      if (now - lastPaint < delayForState() - TIMING_SLACK_MS) return;
      paint(now);
    };

    const startLoop = () => {
      if (frameHandle !== null || !canRun()) return;
      lastPaint = performance.now();
      frameHandle = requestAnimationFrame(tick);
    };

    const syncLoop = () => {
      if (canRun()) startLoop();
      else stopLoop();
    };

    const resizeObserver = new ResizeObserver(() => {
      measure();
      if (still) paint(performance.now());
      else startLoop();
    });
    resizeObserver.observe(canvas);

    const visibilityObserver = new IntersectionObserver(([entry]) => {
      onScreen = entry?.isIntersecting ?? true;
      syncLoop();
    });
    visibilityObserver.observe(canvas);

    const handleFocus = () => { windowFocused = true; syncLoop(); };
    const handleBlur = () => { windowFocused = false; syncLoop(); };
    const handleVisibility = () => syncLoop();
    window.addEventListener('focus', handleFocus);
    window.addEventListener('blur', handleBlur);
    document.addEventListener('visibilitychange', handleVisibility);

    const themeRoot = canvas.closest('.sp-app');
    const paletteWatcher = new MutationObserver(() => {
      palette = readPalette(canvas);
      paint(performance.now());
    });
    if (themeRoot) paletteWatcher.observe(themeRoot, { attributes: true, attributeFilter: ['class', 'style'] });

    const handleMotionChange = () => {
      still = Boolean(motionQuery?.matches);
      syncLoop();
      if (still) paint(performance.now());
    };
    motionQuery?.addEventListener?.('change', handleMotionChange);

    if (still) paint(performance.now());
    else startLoop();

    repaintRef.current = () => {
      if (still) paint(performance.now());
      else startLoop();
    };

    return () => {
      resizeObserver.disconnect();
      visibilityObserver.disconnect();
      window.removeEventListener('focus', handleFocus);
      window.removeEventListener('blur', handleBlur);
      document.removeEventListener('visibilitychange', handleVisibility);
      paletteWatcher.disconnect();
      motionQuery?.removeEventListener?.('change', handleMotionChange);
      repaintRef.current = () => {};
      stopLoop();
    };
  }, []);

  return (
    <canvas
      ref={ribbonCanvasRef}
      onPointerEnter={() => { hoveredRef.current = true; }}
      onPointerLeave={() => { hoveredRef.current = false; }}
      className={`sp-prism-ribbons select-none ${className}`.trim()}
      aria-hidden="true"
    />
  );
}

export default memo(PrismRibbons);
