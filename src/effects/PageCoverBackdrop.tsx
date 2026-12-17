import { useEffect, useRef, useState } from 'react';
import { useApp } from '../stores/app';
import { isPlaceholderCover } from '../model/normalize';

export function PageCoverBackdrop({ cover, visible = true, variant = 'page', intensity = 0.38 }: { cover?: string; visible?: boolean; variant?: 'page' | 'fullscreen'; intensity?: number }) {
  const safeCover = cover && !isPlaceholderCover(cover) ? cover : '';
  const [layers, setLayers] = useState<{ id: number; url: string }[]>(safeCover ? [{ id: 1, url: safeCover }] : []);
  const nextId = useRef(2);
  const coverGlow = useApp((s) => s.settings.coverGlow);
  useEffect(() => {
    if (!safeCover) {
      setLayers([]);
      return;
    }
    setLayers((current) => {
      const last = current[current.length - 1];
      if (last && last.url === safeCover) return current;
      const next = [...current, { id: nextId.current++, url: safeCover }];
      return next.slice(-2);
    });
  }, [safeCover]);
  useEffect(() => {
    if (layers.length < 2) return;
    const t = window.setTimeout(() => setLayers((cur) => cur.slice(-1)), 400);
    return () => window.clearTimeout(t);
  }, [layers.length]);
  if (!coverGlow || !safeCover || !layers.length) return null;
  return (
    <div className={`sp-cover-backdrop sp-cover-backdrop-${variant} ${visible ? 'is-visible' : ''}`} aria-hidden="true" style={{ opacity: visible ? intensity : 0 }}>
      {layers.map((layer, i) => {
        const top = i === layers.length - 1;
        const style = { backgroundImage: `url("${layer.url}")` };
        return (
          <div key={layer.id} className={`sp-backdrop-layer ${top ? 'is-current' : 'is-old'}`} style={style}>
            <div className="sp-backdrop-smeared" style={style} />
            <div className="sp-backdrop-blur" style={style} />
            <div className="sp-backdrop-top" style={style} />
          </div>
        );
      })}
    </div>
  );
}
