import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { motion } from 'framer-motion';
import { useAdapters, useLibraryState, usePlayerState, useRuntime } from '../app/context';
import { useEntityActions } from '../app/actions';
import { Icons } from '../ui/icons';
import { Cover, Cover as CoverComp, IconButton, ScrollableText, ExplicitBadge, Skeleton, Tooltip } from '../ui/primitives';
import { formatDuration } from '../model/normalize';
import { useApp } from '../stores/app';
import type { Album, Artist, Playlist, SearchItem, Track } from '../model/types';
import { LIKES_COVER, LOCAL_FILES_COVER } from '../assets';
import { EASING, MOTIONS } from '../ui/motion';

export function useAsync<T>(loader: () => Promise<T>, deps: any[], enabled = true) {
  const [state, setState] = useState<{ status: 'idle' | 'loading' | 'done' | 'error'; data: T | null; error?: string }>({ status: enabled ? 'loading' : 'idle', data: null });
  const [nonce, setNonce] = useState(0);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;
  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    setState((s) => ({ ...s, status: 'loading', error: undefined }));
    Promise.resolve().then(() => loaderRef.current()).then((data) => {
      if (alive) setState({ status: 'done', data });
    }).catch((e) => {
      if (alive) setState({ status: 'error', data: null, error: e?.message || 'Something went wrong' });
    });
    return () => { alive = false; };
  }, [...deps, nonce, enabled]);
  const retry = useCallback(() => setNonce((n) => n + 1), []);
  return { ...state, retry };
}

export function isCurrentTrack(playerTrack: Track | null, track: Track): boolean {
  return Boolean(playerTrack && (playerTrack.uri === track.uri));
}

export function TrackRow({
  track, index, contextUri, showAlbum = false, showCover = false, playlistId, onRemove, compact = false, onSelect, likedOverride, onLikeChange
}: {
  track: Track;
  index: number;
  contextUri?: string;
  showAlbum?: boolean;
  showCover?: boolean;
  playlistId?: string;
  onRemove?: () => void;
  compact?: boolean;
  onSelect?: () => void;
  likedOverride?: boolean;
  onLikeChange?: (liked: boolean) => void;
}) {
  const adapters = useAdapters();
  useLibraryState();
  const actions = useEntityActions();
  const player = usePlayerState();
  const current = isCurrentTrack(player.track, track);
  const liked = adapters.library.isSaved(track.uri) || Boolean(likedOverride);
  const clickTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => () => { if (clickTimer.current) clearTimeout(clickTimer.current); }, []);

  const runDoubleClick = () => {
    const mode = useApp.getState().settings.doubleClickAction;
    if (mode === 'queue') actions.addToQueue(track, 'end');
    else if (mode === 'like') actions.setLiked(track, !liked);
    else actions.playTrack(track, contextUri);
  };

  const handleClick = () => {
    if (onSelect) { onSelect(); return; }
    if (clickTimer.current) {
      clearTimeout(clickTimer.current);
      clickTimer.current = null;
      runDoubleClick();
      return;
    }
    clickTimer.current = setTimeout(() => {
      clickTimer.current = null;
      actions.playTrack(track, contextUri);
    }, 200);
  };

  const hideArtists = false;
  return (
    <div
      className={`sp-track-row ${current ? 'is-current' : ''} ${compact ? 'is-compact' : ''} ${showCover ? 'has-cover' : 'has-number'}`}
      role="button"
      tabIndex={0}
      onClick={handleClick}
      onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); actions.playTrack(track, contextUri); } }}
      onContextMenu={(e) => {
        e.preventDefault();
        actions.openTrackMenu(track, { playlistId, onRemove, liked, onLikeChange }, { x: e.clientX, y: e.clientY });
      }}
    >
      <div className="sp-track-left">
        {showCover ? (
          <div className="sp-row-cover">
            {track.cover ? <img src={track.cover} alt="" draggable={false} /> : <div className="sp-row-cover-empty" />}
          </div>
        ) : (
          <div className="sp-track-number">{index + 1}</div>
        )}
        <div className="sp-row-main">
          <h3 className="sp-row-title">{track.name}</h3>
          <p className="sp-row-sub">
            {track.explicit ? <ExplicitBadge size="md" className="sp-row-explicit-badge" /> : null}
            {track.artists.map((a, i) => (
              <span key={(a.uri || a.name) + i} className="sp-row-artist-wrap">
                {track.isLocal || !a.id ? <span>{a.name}</span> : (
                  <button
                    type="button"
                    className="sp-link"
                    onClick={(e) => { e.stopPropagation(); actions.goArtist(a.id); }}
                  >
                    {a.name}
                  </button>
                )}
                {i < track.artists.length - 1 ? <span>, </span> : null}
              </span>
            ))}
          </p>
        </div>
      </div>
      <div className="sp-track-right">
        <span className="sp-row-duration">{formatDuration(track.durationMs)}</span>
        <button
          type="button"
          className="sp-row-more"
          aria-label={`More options for ${track.name}`}
          onClick={(e) => {
            e.stopPropagation();
            const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
            actions.openTrackMenu(track, { playlistId, onRemove, liked, onLikeChange }, { x: r.right - 4, y: r.bottom + 4 });
          }}
        >
          <Icons.more size={20} />
        </button>
      </div>
    </div>
  );
}

export function TrackListSkeleton({ rows = 8, showAlbum = true }: { rows?: number; showAlbum?: boolean }) {
  return (
    <div className="sp-track-list-skeleton">
      {Array.from({ length: rows }).map((_, i) => (
        <div key={i} className="sp-track-row sp-track-row-skel">
          <Skeleton width={18} height={14} />
          <Skeleton width={42} height={42} radius={6} />
          <div className="sp-row-main">
            <Skeleton width={`${35 + ((i * 13) % 30)}%`} height={14} />
            <Skeleton width="22%" height={12} style={{ marginTop: 7 }} />
          </div>
          {showAlbum ? <Skeleton width={110} height={12} /> : null}
          <Skeleton width={34} height={12} />
        </div>
      ))}
    </div>
  );
}

export function MediaCard({
  item, type, onOpen, onPlay, onMenu, subtitle, title, cover, round, art, menuButton
}: {
  item: any;
  type: 'playlist' | 'album' | 'artist' | 'mix' | 'liked' | 'track' | 'local';
  onOpen?: () => void;
  onPlay?: () => void;
  onMenu?: (x: number, y: number) => void;
  subtitle?: string;
  title?: string;
  cover?: string;
  round?: boolean;
  art?: ReactNode;
  menuButton?: boolean;
}) {
  const label = title ?? item?.name ?? item?.title ?? '';
  const sub = subtitle ?? '';
  return (
    <div
      className={`sp-card sp-card-${type}`}
      role="button"
      tabIndex={0}
      onClick={onOpen}
      onKeyDown={(e) => { if (e.key === 'Enter' && onOpen) onOpen(); }}
      onContextMenu={(e) => {
        if (!onMenu) return;
        e.preventDefault();
        onMenu(e.clientX, e.clientY);
      }}
    >
      <div className="sp-card-art">
        {art ? art : (
          <Cover src={cover ?? item?.cover} size="100%" radius={round ? 999 : 8} round={round} alt={label} />
        )}
        {onPlay ? (
          <button
            type="button"
            className="sp-card-play"
            aria-label={`Play ${label}`}
            onClick={(e) => { e.stopPropagation(); onPlay(); }}
          >
            <Icons.play size={20} fill="currentColor" strokeWidth={0} />
          </button>
        ) : null}
      </div>
      <div className="sp-card-text">
        <div className="sp-card-title"><ScrollableText>{label}</ScrollableText></div>
        {sub ? <div className="sp-card-sub"><ScrollableText>{sub}</ScrollableText></div> : null}
      </div>
      {onMenu ? (
        <button
          type="button"
          className="sp-card-menu"
          aria-label={`More options for ${label}`}
          onClick={(e) => {
            e.stopPropagation();
            const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
            onMenu(r.left, r.bottom + 4);
          }}
        >
          <Icons.more size={18} />
        </button>
      ) : null}
    </div>
  );
}

export function GenrePlaceholderArt({ seed }: { seed: string }) {
  const hue = Array.from(seed).reduce((a, c) => a + c.charCodeAt(0), 0) % 360;
  return (
    <div className="sp-genre-art" style={{ '--sp-art-hue': hue } as CSSProperties}>
      <svg viewBox="0 0 200 200" width="100%" height="100%" aria-hidden="true">
        <defs>
          <linearGradient id={`gg-${hue}-${seed.length}`} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor={`hsl(${hue} 45% 42%)`} />
            <stop offset="1" stopColor={`hsl(${(hue + 70) % 360} 40% 18%)`} />
          </linearGradient>
        </defs>
        <rect width="200" height="200" fill={`url(#gg-${hue}-${seed.length})`} />
        <circle cx="145" cy="55" r="60" fill="white" fillOpacity="0.08" />
        <circle cx="60" cy="150" r="75" fill="black" fillOpacity="0.18" />
        <path d="M20 140 C60 90 110 165 180 105" stroke="white" strokeOpacity="0.16" strokeWidth="10" fill="none" />
      </svg>
    </div>
  );
}

export function LikesArt() {
  return (
    <div className="sp-likes-art" aria-hidden="true">
      <img src={LIKES_COVER} alt="" draggable={false} />
    </div>
  );
}

export function LocalFilesArt({ size = 24 }: { size?: number }) {
  return (
    <div className="sp-localfiles-art" aria-hidden="true">
      <img src={LOCAL_FILES_COVER} alt="" draggable={false} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
    </div>
  );
}

export function BlendCardArt({ index }: { index: number }) {
  const dots = Array.from({ length: 36 }).map((_, i) => i);
  const hue = 140 + index * 16;
  return (
    <div className="sp-mix-art" style={{ '--sp-mix-hue': hue } as CSSProperties}>
      <svg viewBox="0 0 200 200" width="100%" height="100%" aria-hidden="true">
        <defs>
          <radialGradient id={`mixbg-${index}`} cx="0.5" cy="0.45" r="0.7">
            <stop offset="0" stopColor={`hsl(${hue} 38% 26%)`} />
            <stop offset="1" stopColor={`hsl(${hue} 30% 9%)`} />
          </radialGradient>
        </defs>
        <rect width="200" height="200" fill={`url(#mixbg-${index})`} />
        {dots.map((i) => {
          const gx = i % 6;
          const gy = Math.floor(i / 6);
          const cx = 58 + gx * 17;
          const cy = 44 + gy * 14;
          const d = Math.hypot(gx - 2.5, gy - 2.5);
          const op = Math.max(0.08, 0.75 - d * 0.12);
          return <rect key={i} x={cx} y={cy} width={5} height={5} fill="white" fillOpacity={op} />;
        })}
        <text x="16" y="176" fill="white" fontFamily="Space Grotesk, Inter, sans-serif" fontWeight="700" fontSize="36" letterSpacing="-1">MIX {index + 1}</text>
      </svg>
    </div>
  );
}

export function CodeBlockText({ text }: { text: string }) {
  return <pre className="sp-report-pre">{text}</pre>;
}
