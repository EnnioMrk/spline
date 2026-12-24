import { useEffect, useRef, useState } from 'react';
import { CoverVeilEngine } from './veilEngine';

export const VEIL_RESIZE_SETTLE_MS = 300;
export const VEIL_RENDER_SCALE = 0.5;

function prefersStill() {
  return typeof window !== 'undefined' && Boolean(window.matchMedia?.('(prefers-reduced-motion: reduce)').matches);
}

function displayDimensions(rect: DOMRect): [number, number] {
  const ratio = Math.min(window.devicePixelRatio || 1, 2);
  const multiplier = VEIL_RENDER_SCALE * ratio;
  return [
    Math.max(1, Math.round(rect.width * multiplier)),
    Math.max(1, Math.round(rect.height * multiplier))
  ];
}

export function CoverVeil({ cover, visible, className = '' }: { cover?: string; visible: boolean; className?: string }) {
  const stageRef = useRef<HTMLDivElement | null>(null);
  const veilCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const veilEngineRef = useRef<CoverVeilEngine | null>(null);
  const [painted, setPainted] = useState(false);
  const [fallback, setFallback] = useState(false);

  useEffect(() => {
    if (!visible) return;
    const canvas = veilCanvasRef.current;
    if (!canvas) return;
    let engine: CoverVeilEngine | null = null;
    try {
      engine = new CoverVeilEngine(canvas, {
        swirl: 1.0,
        smoothPasses: 4,
        fadeMs: 1000,
        clockSpeed: 1.0,
        chroma: 1.3,
        zoom: 1.18,
        grain: 0.008
      });
      veilEngineRef.current = engine;
    } catch {
      setFallback(true);
      return;
    }
    return () => {
      engine?.dispose();
      veilEngineRef.current = null;
    };
  }, [visible]);

  useEffect(() => {
    if (!visible) return;
    const stage = stageRef.current;
    const canvas = veilCanvasRef.current;
    const engine = veilEngineRef.current;
    if (!stage || !canvas || !engine) return;

    let resizeTimer: ReturnType<typeof setTimeout> | null = null;
    let onScreen = true;
    const motionQuery = window.matchMedia?.('(prefers-reduced-motion: reduce)');

    const fitCanvas = () => {
      const rect = stage.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const [nextW, nextH] = displayDimensions(rect);
      if (canvas.width === nextW && canvas.height === nextH) return;
      canvas.width = nextW;
      canvas.height = nextH;
      engine.resize();
    };
    const queueFit = () => {
      if (resizeTimer) clearTimeout(resizeTimer);
      resizeTimer = setTimeout(() => {
        resizeTimer = null;
        fitCanvas();
      }, VEIL_RESIZE_SETTLE_MS);
    };
    const applyPlayback = () => {
      const running = !prefersStill() && onScreen && !document.hidden;
      if (running) engine.start();
      else {
        engine.stop();
        engine.renderImmediate();
      }
    };

    const resizeObserver = new ResizeObserver(queueFit);
    resizeObserver.observe(stage);
    const viewObserver = new IntersectionObserver(([entry]) => {
      onScreen = entry?.isIntersecting ?? true;
      applyPlayback();
    });
    viewObserver.observe(stage);
    const onVisibilityChange = () => applyPlayback();
    const onMotionChange = () => applyPlayback();
    document.addEventListener('visibilitychange', onVisibilityChange);
    motionQuery?.addEventListener?.('change', onMotionChange);
    window.addEventListener('resize', queueFit, { passive: true });
    fitCanvas();
    applyPlayback();

    return () => {
      if (resizeTimer) clearTimeout(resizeTimer);
      resizeObserver.disconnect();
      viewObserver.disconnect();
      document.removeEventListener('visibilitychange', onVisibilityChange);
      motionQuery?.removeEventListener?.('change', onMotionChange);
      window.removeEventListener('resize', queueFit);
      engine.stop();
    };
  }, [visible]);

  useEffect(() => {
    if (!visible || !cover) {
      setPainted(false);
      return;
    }
    const engine = veilEngineRef.current;
    if (!engine) return;
    let cancelled = false;
    setPainted(false);
    engine.loadImage(cover).then(() => {
      if (cancelled) return;
      setPainted(true);
      if (prefersStill() || document.hidden) engine.renderImmediate();
    }).catch(() => {
      if (!cancelled) setFallback(true);
    });
    return () => { cancelled = true; };
  }, [cover, visible]);

  const showFallback = Boolean(cover) && (fallback || !painted);
  return (
    <div className={`sp-cover-veil ${className}`} aria-hidden="true">
      {showFallback ? (
        <div className="sp-cover-veil-fallback" style={{ backgroundImage: `url("${cover}")` }} />
      ) : null}
      {!fallback ? (
        <div ref={stageRef} className="sp-cover-veil-container">
          <canvas ref={veilCanvasRef} className={`sp-cover-veil-canvas ${painted ? 'is-ready' : ''}`} />
        </div>
      ) : null}
    </div>
  );
}

export default CoverVeil;
