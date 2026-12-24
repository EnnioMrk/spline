import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type HTMLAttributes, type ReactNode } from 'react';
import { Icons } from '../icons';
import { UNKNOWN_COVER } from '../../model/normalize';

export function Badge({ children, tone = 'neutral', title }: { children: ReactNode; tone?: 'neutral' | 'accent' | 'error' | 'success' | 'warning' | 'info'; title?: string }) {
  return <span className={`sp-badge sp-badge-${tone}`} title={title}>{children}</span>;
}

export function ExplicitBadge({ size = 'sm', className = '' }: { size?: 'sm' | 'md'; className?: string }) {
  const glyph = size === 'md' ? 9 : 8;
  return (
    <span aria-label="Explicit" className={`sp-explicit ${size === 'md' ? 'is-md' : ''} ${className}`}>
      <Icons.explicit size={glyph} aria-hidden="true" />
    </span>
  );
}

export function Cover({
  src,
  alt = '',
  size = 40,
  radius = 8,
  round,
  className = '',
  loading,
  fallback = UNKNOWN_COVER
}: {
  src?: string;
  alt?: string;
  size?: number | string;
  radius?: number;
  round?: boolean;
  className?: string;
  loading?: boolean;
  fallback?: string;
}) {
  const [failed, setFailed] = useState(false);
  const style: CSSProperties = {
    width: typeof size === 'number' ? `${size}px` : size,
    height: typeof size === 'number' ? `${size}px` : size,
    borderRadius: round ? '50%' : `${radius}px`
  };
  if (loading) return <div className={`sp-cover sp-cover-skeleton ${className}`} style={style} />;
  return (
    <div className={`sp-cover ${className}`} style={style}>
      <img
        src={!failed && src ? src : fallback}
        alt={alt}
        draggable={false}
        onError={() => setFailed(true)}
      />
    </div>
  );
}

export function Avatar({ src, name, size = 40, className = '', onClick, title }: { src?: string; name?: string; size?: number; className?: string; onClick?: () => void; title?: string }) {
  const Tag: any = onClick ? 'button' : 'div';
  return (
    <Tag
      className={`sp-avatar ${onClick ? 'sp-avatar-btn' : ''} ${className}`}
      style={{ width: size, height: size }}
      onClick={onClick}
      title={title || name}
      aria-label={onClick ? (title || name || 'Profile') : undefined}
    >
      {src ? <img src={src} alt={name || ''} draggable={false} onError={(e) => ((e.target as HTMLImageElement).style.display = 'none')} /> : null}
      {!src && name ? <span>{name.slice(0, 1).toUpperCase()}</span> : null}
    </Tag>
  );
}

export function Skeleton({ width, height = 14, radius = 6, className = '', style }: { width?: number | string; height?: number | string; radius?: number; className?: string; style?: CSSProperties }) {
  return <div className={`sp-skeleton ${className}`} style={{ width: width ?? '100%', height, borderRadius: radius, ...style }} />;
}

export function Spinner({ size = 18, label }: { size?: number; label?: string }) {
  return <Icons.loader size={size} className="sp-spin" aria-label={label || 'Loading'} />;
}

export function ScrollableText({ text, children, className = '', style, isParentHovered = false }: { text?: string; children?: string | ReactNode; className?: string; style?: CSSProperties; isParentHovered?: boolean }) {
  const value = text ?? (typeof children === 'string' ? children : children ?? '');
  const viewportRef = useRef<HTMLSpanElement | null>(null);
  const trackRef = useRef<HTMLSpanElement | null>(null);
  const [travel, setTravel] = useState(0);
  const [pointerInside, setPointerInside] = useState(false);
  const [reachedEnd, setReachedEnd] = useState(false);

  const recalc = () => {
    const viewport = viewportRef.current;
    const track = trackRef.current;
    if (!viewport || !track) return;
    const overflow = track.scrollWidth - viewport.clientWidth;
    setTravel(overflow > 0 ? overflow : 0);
  };

  useEffect(() => { recalc(); }, [value]);
  useEffect(() => {
    const onResize = () => recalc();
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  const active = isParentHovered || pointerInside;
  useEffect(() => { if (!active) setReachedEnd(false); }, [active]);

  const edgeFade: CSSProperties = travel <= 0 ? {} : {
    maskImage: 'linear-gradient(to right, transparent 0px, black var(--fade-l), black calc(100% - var(--fade-r)), transparent 100%)',
    WebkitMaskImage: 'linear-gradient(to right, transparent 0px, black var(--fade-l), black calc(100% - var(--fade-r)), transparent 100%)',
    ['--fade-l' as any]: active ? '14px' : '0px',
    ['--fade-r' as any]: active && reachedEnd ? '0px' : '14px'
  };
  const mergedStyle: CSSProperties = { ...style, ...edgeFade };
  const slide = active && travel > 0;

  return (
    <span
      ref={viewportRef}
      className={`sp-scroll-text ${className}`}
      style={mergedStyle}
      onMouseEnter={() => { recalc(); setPointerInside(true); }}
      onMouseLeave={() => setPointerInside(false)}
    >
      <span
        ref={trackRef}
        className="sp-scroll-text-inner"
        onTransitionEnd={(event) => {
          if (event.target !== event.currentTarget || event.propertyName !== 'transform') return;
          setReachedEnd(active && travel > 0);
        }}
        style={{
          transform: slide ? `translateX(-${travel + 4}px)` : 'translateX(0)',
          transition: slide ? `transform ${Math.max(1000, travel * 18)}ms linear` : 'transform 300ms ease'
        }}
      >
        {value}
      </span>
    </span>
  );
}

export function ScrollableRow({ children, className = '', ariaLabel }: { children: ReactNode; className?: string; ariaLabel?: string }) {
  const ref = useRef<HTMLDivElement | null>(null);
  const drag = useRef({ active: false, startX: 0, startLeft: 0, lastX: 0, lastT: 0, vel: 0, moved: false, raf: 0 });
  const stopMomentum = () => { if (drag.current.raf) cancelAnimationFrame(drag.current.raf); drag.current.raf = 0; };
  const onPointerDown = (e: React.PointerEvent) => {
    if (e.pointerType !== 'mouse' || e.button !== 0) return;
    const el = ref.current;
    if (!el) return;
    stopMomentum();
    drag.current = { active: true, startX: e.clientX, startLeft: el.scrollLeft, lastX: e.clientX, lastT: performance.now(), vel: 0, moved: false, raf: 0 };
  };
  const onPointerMove = (e: React.PointerEvent) => {
    const el = ref.current;
    const d = drag.current;
    if (!el || !d.active) return;
    const dx = e.clientX - d.startX;
    if (Math.abs(dx) > 5) d.moved = true;
    if (!d.moved) return;
    const now = performance.now();
    const dt = Math.max(1, now - d.lastT);
    d.vel = (e.clientX - d.lastX) / dt;
    d.lastX = e.clientX;
    d.lastT = now;
    el.scrollLeft = d.startLeft - dx;
    if (el.setPointerCapture) { try { el.setPointerCapture(e.pointerId); } catch {} }
  };
  const finishDrag = (e: React.PointerEvent) => {
    const el = ref.current;
    const d = drag.current;
    if (!el || !d.active) return;
    d.active = false;
    const releaseMoved = d.moved;
    const velocity = d.vel;
    const step = () => {
      const cur = drag.current;
      if (Math.abs(cur.vel) < 0.02) { cur.raf = 0; return; }
      const el2 = ref.current;
      if (!el2) return;
      el2.scrollLeft -= cur.vel * 16;
      cur.vel *= 0.94;
      if (cur.moved) cur.moved = false;
      cur.raf = requestAnimationFrame(step);
    };
    if (Math.abs(velocity) > 0.15) drag.current.raf = requestAnimationFrame(step);
    if (releaseMoved) {
      const suppress = (ev: MouseEvent) => { ev.preventDefault(); ev.stopPropagation(); };
      el.addEventListener('click', suppress, { capture: true, once: true });
      window.setTimeout(() => el.removeEventListener('click', suppress, true), 60);
      drag.current.moved = false;
    }
    void e;
  };
  return (
    <div
      ref={ref}
      className={`sp-hrow ${className}`}
      role="region"
      aria-label={ariaLabel}
      tabIndex={0}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={finishDrag}
      onPointerCancel={finishDrag}
      onPointerLeave={(e) => { if (drag.current.active) finishDrag(e); }}
    >
      <div className="sp-hrow-track">{children}</div>
    </div>
  );
}

const NOTCH_GEOMETRY = {
  radius: 9,
  height: 30,
  flare: 14,
  contentBottomInset: 4,
  maskPadding: 4,
  control: 0.55228475
} as const;

function curveTo(x: number, y: number, cp1x: number, cp1y: number, cp2x: number, cp2y: number) {
  return `C${cp1x} ${cp1y} ${cp2x} ${cp2y} ${x} ${y}`;
}

function buildNotchGeometry(align: 'start' | 'center' | 'end', contentWidth: number) {
  const { radius: r, height: h, flare, control } = NOTCH_GEOMETRY;
  const rk = r * control;
  const fk = flare * control;

  if (align === 'center') {
    const width = contentWidth + r * 2;
    const path = [
      'M0 0',
      `H${width}`,
      curveTo(width - r, r, width, rk, width - r + rk, r),
      `V${h - flare}`,
      curveTo(width - r - flare, h, width - r, h - flare - fk, width - r - flare + fk, h),
      `H${r + flare}`,
      curveTo(r, h - flare, r + flare - fk, h, r, h - flare - fk),
      `V${r}`,
      curveTo(0, 0, r - rk, r, 0, rk),
      'Z'
    ].join('');
    return { width, height: h, offset: r, path };
  }

  const width = contentWidth + r;
  if (align === 'end') {
    const path = [
      'M0 0',
      `H${width}`,
      `V${h + r}`,
      curveTo(width - r, h, width, h + r - rk, width - r + rk, h),
      `H${r + flare}`,
      curveTo(r, h - flare, r + flare - fk, h, r, h - flare - fk),
      `V${r}`,
      curveTo(0, 0, r - rk, r, 0, rk),
      'Z'
    ].join('');
    return { width, height: h + r, offset: r, path };
  }

  const path = [
    `M${width} 0`,
    'H0',
    `V${h + r}`,
    curveTo(r, h, rk, h + r, r - rk, h),
    `H${width - r - flare}`,
    curveTo(width - r, h - flare, width - r - flare + fk, h, width - r, h - flare - fk),
    `V${r}`,
    curveTo(width, 0, width, rk, width - rk, 0),
    'Z'
  ].join('');
  return { width, height: h + r, offset: 0, path };
}

export function Notch({ align, tone = 'canvas', blur = true, children, className = '', contentClassName = '' }: {
  align: 'start' | 'center' | 'end';
  tone?: 'canvas' | 'glass';
  blur?: boolean;
  children: ReactNode;
  className?: string;
  contentClassName?: string;
}) {
  const contentRef = useRef<HTMLDivElement | null>(null);
  const [contentWidth, setContentWidth] = useState(0);

  useLayoutEffect(() => {
    const element = contentRef.current;
    if (!element) return;
    let mounted = true;
    const syncWidth = () => {
      if (!mounted) return;
      const measured = element.getBoundingClientRect().width || element.offsetWidth || 0;
      setContentWidth(Math.ceil(measured * 0.5) * 2);
    };
    syncWidth();
    const resizeObserver = new ResizeObserver(() => syncWidth());
    resizeObserver.observe(element);
    return () => {
      mounted = false;
      resizeObserver.disconnect();
    };
  }, []);

  const shape = buildNotchGeometry(align, contentWidth);
  const { maskPadding, height, contentBottomInset } = NOTCH_GEOMETRY;
  const maskWidth = shape.width + maskPadding * 2;
  const maskHeight = shape.height + maskPadding * 2;
  const edgeFills = [`<rect width="${maskWidth}" height="${maskPadding}"/>`];
  if (align === 'end') edgeFills.push(`<rect x="${maskPadding + shape.width}" width="${maskPadding}" height="${maskHeight}"/>`);
  if (align === 'start') edgeFills.push(`<rect width="${maskPadding}" height="${maskHeight}"/>`);
  const maskSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="${maskWidth}" height="${maskHeight}">${edgeFills.join('')}<path transform="translate(${maskPadding} ${maskPadding})" d="${shape.path}"/></svg>`;
  const maskedUrl = `url("data:image/svg+xml,${encodeURIComponent(maskSvg)}")`;
  const maskProps: CSSProperties = {
    width: shape.width,
    height: shape.height,
    maskImage: maskedUrl,
    WebkitMaskImage: maskedUrl,
    maskSize: `${maskWidth}px ${maskHeight}px`,
    WebkitMaskSize: `${maskWidth}px ${maskHeight}px`,
    maskPosition: `-${maskPadding}px -${maskPadding}px`,
    WebkitMaskPosition: `-${maskPadding}px -${maskPadding}px`,
    maskRepeat: 'no-repeat',
    WebkitMaskRepeat: 'no-repeat'
  };

  return (
    <div className={`sp-notch ${className}`} style={{ position: 'relative', width: shape.width, height }}>
      {tone === 'glass' && blur ? <div aria-hidden="true" className="sp-notch-blur" style={maskProps} /> : null}
      <div aria-hidden="true" className={`sp-notch-bg ${tone === 'canvas' ? 'is-canvas' : 'is-glass'}`} style={maskProps} />
      <div
        ref={contentRef}
        className={`sp-notch-content sp-notch-${align} ${contentClassName}`}
        style={{ height: height - contentBottomInset, left: shape.offset }}
      >
        {children}
      </div>
    </div>
  );
}

export function Panel({ children, className = '', ...rest }: HTMLAttributes<HTMLDivElement>) {
  return <div className={`sp-panel ${className}`} {...rest}>{children}</div>;
}

export function ListPanel({ children, className = '', ...rest }: HTMLAttributes<HTMLDivElement>) {
  return <div className={`sp-list-panel ${className}`} {...rest}>{children}</div>;
}

export function SectionHeading({ title, action, className = '' }: { title: string; action?: ReactNode; className?: string }) {
  const spaceIdx = title.indexOf(' ');
  const leadWord = spaceIdx > 0 ? title.slice(0, spaceIdx) : title;
  const accentWord = spaceIdx > 0 ? title.slice(spaceIdx + 1) : '';
  return (
    <div className={`sp-section-heading ${className}`}>
      <div className="sp-section-heading-row">
        <h2>
          <span>{leadWord}</span>
          {accentWord ? <>{' '}<span className="accent-word">{accentWord}</span></> : null}
        </h2>
        {action}
      </div>
    </div>
  );
}

export function EmptyState({ icon = 'searchX', title, description, action, className = '' }: { icon?: keyof typeof Icons; title: string; description?: string; action?: ReactNode; className?: string }) {
  const Icon = Icons[icon];
  return (
    <div className={`sp-empty ${className}`}>
      <div className="sp-empty-icon"><Icon size={28} /></div>
      <div className="sp-empty-title">{title}</div>
      {description && <div className="sp-empty-desc">{description}</div>}
      {action}
    </div>
  );
}

export function KeyHint({ children }: { children: ReactNode }) {
  return <kbd className="sp-kbd">{children}</kbd>;
}

export function Divider({ className = '' }: { className?: string }) {
  return <div className={`sp-divider ${className}`} />;
}

export function CountPill({ children }: { children: ReactNode }) {
  return <span className="sp-count-pill">{children}</span>;
}
