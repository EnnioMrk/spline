import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from 'react';

function useOverlayScrollbar(targetRef: RefObject<HTMLElement | null>, hideBar = false) {
  const [thumb, setThumb] = useState({ top: 0, height: 0, visible: false });
  const [hover, setHover] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [flash, setFlash] = useState(false);
  const raf = useRef<number | null>(null);
  const flashTimer = useRef<number | null>(null);

  const compute = useCallback(() => {
    const el = targetRef.current;
    if (!el) return;
    const { scrollTop, scrollHeight, clientHeight } = el;
    const scrollable = scrollHeight > clientHeight + 2 && !hideBar;
    if (!scrollable) {
      setThumb((t) => (t.visible ? { ...t, visible: false } : t));
      return;
    }
    const h = Math.max(24, (clientHeight / scrollHeight) * clientHeight);
    const maxTravel = Math.max(1, clientHeight - h - 4);
    const maxScroll = Math.max(1, scrollHeight - clientHeight);
    const y = 2 + (scrollTop / maxScroll) * maxTravel;
    setThumb({ top: y, height: h, visible: true });
  }, [targetRef, hideBar]);

  useEffect(() => {
    const el = targetRef.current;
    if (!el) return;
    compute();
    const ro = new ResizeObserver(compute);
    ro.observe(el);
    const mo = new MutationObserver(compute);
    mo.observe(el, { childList: true, subtree: true, characterData: true });
    const onScroll = () => {
      if (raf.current) cancelAnimationFrame(raf.current);
      raf.current = requestAnimationFrame(() => {
        compute();
        setFlash(true);
        if (flashTimer.current) window.clearTimeout(flashTimer.current);
        flashTimer.current = window.setTimeout(() => setFlash(false), 900);
      });
    };
    el.addEventListener('scroll', onScroll, { passive: true });
    return () => {
      ro.disconnect();
      mo.disconnect();
      el.removeEventListener('scroll', onScroll);
      if (raf.current) cancelAnimationFrame(raf.current);
      if (flashTimer.current) window.clearTimeout(flashTimer.current);
    };
  }, [targetRef, compute]);

  const onThumbDown = (e: React.PointerEvent) => {
    e.stopPropagation();
    e.preventDefault();
    const el = targetRef.current;
    if (!el) return;
    const startY = e.clientY;
    const startTop = el.scrollTop;
    const ratio = el.scrollHeight / el.clientHeight;
    setDragging(true);
    const move = (ev: PointerEvent) => {
      el.scrollTop = startTop + (ev.clientY - startY) * ratio;
    };
    const up = () => {
      setDragging(false);
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  };

  return {
    thumb,
    active: hover || dragging || flash,
    dragging,
    onThumbDown,
    hoverProps: {
      onPointerEnter: () => setHover(true),
      onPointerLeave: () => setHover(false)
    }
  };
}

export function OverlayScrollbar({ targetRef, hideBar, className = '' }: { targetRef: RefObject<HTMLElement | null>; hideBar?: boolean; className?: string }) {
  const { thumb, active, dragging, onThumbDown, hoverProps } = useOverlayScrollbar(targetRef, hideBar);
  if (!thumb.visible) return null;
  return (
    <div
      className={`sp-overlay-scrollbar ${active ? 'is-active' : ''} ${dragging ? 'is-dragging' : ''} ${className}`}
      onPointerDown={onThumbDown}
      {...hoverProps}
      aria-hidden="true"
    >
      <div className="sp-overlay-thumb" style={{ transform: `translateY(${thumb.top}px)`, height: `${thumb.height}px` }} />
    </div>
  );
}

export function ScrollArea({
  children, className = '', style, hideBar = false, onScroll, scrollKey, innerRef
}: {
  children: ReactNode;
  className?: string;
  style?: CSSProperties;
  hideBar?: boolean;
  onScroll?: (el: HTMLDivElement) => void;
  scrollKey?: string | number;
  innerRef?: RefObject<HTMLDivElement | null>;
}) {
  const localRef = useRef<HTMLDivElement | null>(null);
  const ref = innerRef || localRef;
  const { thumb, active, dragging, onThumbDown, hoverProps } = useOverlayScrollbar(ref, hideBar);
  const raf = useRef<number | null>(null);
  const compute = useCallback(() => {}, []);
  useEffect(() => {
    if (scrollKey !== undefined && ref.current) {
      ref.current.scrollTop = 0;
    }
  }, [scrollKey, ref]);
  const onScrollInternal = () => {
    if (raf.current) cancelAnimationFrame(raf.current);
    raf.current = requestAnimationFrame(() => {
      if (ref.current) onScroll?.(ref.current);
    });
  };
  useEffect(() => () => { if (raf.current) cancelAnimationFrame(raf.current); }, []);
  void compute;
  return (
    <div className={`sp-scroll-wrap ${className}`} style={style}>
      <div ref={ref as any} className="sp-scroll-area" style={{ height: '100%', overflow: 'auto' }} onScroll={onScrollInternal}>
        {children}
      </div>
      {thumb.visible ? (
        <div
          className={`sp-overlay-scrollbar ${active ? 'is-active' : ''} ${dragging ? 'is-dragging' : ''}`}
          onPointerDown={onThumbDown}
          {...hoverProps}
          aria-hidden="true"
        >
          <div className="sp-overlay-thumb" style={{ transform: `translateY(${thumb.top}px)`, height: `${thumb.height}px` }} />
        </div>
      ) : null}
    </div>
  );
}
