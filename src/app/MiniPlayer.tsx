import { useCallback, useEffect, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import {
  Sidebar,
  SkipForward,
  SkipBack,
  CornersOut,
  SpeakerSlash,
  SpeakerLow,
  SpeakerHigh,
  Repeat,
  RepeatOnce,
  Shuffle,
  Heart
} from '@phosphor-icons/react';
import { useAdapters, useLibraryState, usePlayerState, useRuntime } from './context';
import { useEntityActions } from './actions';
import { useApp } from '../stores/app';
import { ScrollableText, ExplicitBadge, DropdownMenu } from '../ui/primitives';
import { formatDuration } from '../model/normalize';
import { PlayerMorphIcon, ICON_PLAY, ICON_PAUSE } from '../ui/playerMorphIcons';

const COVER_FADE = { duration: 0.25, ease: [0.22, 1, 0.36, 1] as const };
const TEXT_SWAP = { duration: 0.2, ease: [0.22, 1, 0.36, 1] as const };
const WHEEL_VOLUME_DELTA = 0.04;
const KEY_VOLUME_DELTA = 0.05;
const FALLBACK_UNMUTE_VOLUME = 0.7;

const ICON_BUTTON_CLASS =
  'sp-icon-btn sp-mp-icon-btn';

function CoverLayers({ url }: { url: string }) {
  const [layers, setLayers] = useState<string[]>(() => (url ? [url] : []));
  const [loaded, setLoaded] = useState<Set<string>>(() => new Set());
  useEffect(() => {
    if (!url) {
      setLayers([]);
      setLoaded(new Set());
      return;
    }
    setLayers((cur) => (cur.includes(url) ? cur : [...cur, url]));
  }, [url]);
  useEffect(() => {
    if (!url) return;
    const img = new Image();
    const mark = () => setLoaded((cur) => { if (cur.has(url)) return cur; const n = new Set(cur); n.add(url); return n; });
    img.onload = mark;
    img.onerror = mark;
    img.src = url;
    if (img.complete) mark();
    return () => { img.onload = null; img.onerror = null; };
  }, [url]);
  useEffect(() => {
    if (layers.length <= 1) return;
    const newest = layers[layers.length - 1];
    if (!loaded.has(newest)) return;
    const t = window.setTimeout(() => {
      setLayers([newest]);
      setLoaded(new Set([newest]));
    }, 260);
    return () => window.clearTimeout(t);
  }, [layers, loaded]);
  if (!layers.length) return <div className="sp-mp-cover-placeholder" />;
  return (
    <>
      {layers.map((layer) => {
        const ready = loaded.has(layer);
        return (
          <motion.div
            key={layer}
            className="sp-mp-cover-layer"
            initial={{ opacity: ready && layers.length === 1 ? 1 : 0 }}
            animate={{ opacity: ready ? 1 : 0 }}
            transition={COVER_FADE}
          >
            <img src={layer} alt="" draggable={false} className="sp-mp-cover-img" />
          </motion.div>
        );
      })}
    </>
  );
}

export function Timeline({
  durationMs,
  positionMs,
  disabled,
  onSeek,
  onScrub,
  className = '',
  isLight = false,
  showTime = true,
  size = 'xs',
  fill = 'accent'
}: {
  durationMs: number;
  positionMs?: number;
  disabled?: boolean;
  onSeek?: (ms: number) => void;
  onScrub?: (ms: number | null) => void;
  className?: string;
  isLight?: boolean;
  showTime?: boolean;
  size?: 'xs' | 'md';
  fill?: 'accent' | 'text';
}) {
  const { adapters, clock } = useRuntime();
  const [hovered, setHovered] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [scrub, setScrub] = useState<number | null>(null);
  const [tickMs, setTickMs] = useState(0);
  const seekRailRef = useRef<HTMLDivElement | null>(null);
  const totalMs = Math.max(0, durationMs);
  useEffect(() => {
    let raf = 0;
    let last = -1;
    const loop = () => {
      const p = positionMs != null ? positionMs : clock.getProgress();
      const sec = Math.floor(p / 1000);
      if (sec !== last) { last = sec; setTickMs(p); }
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [clock, positionMs]);
  const fallbackPos = clock.getProgress();
  const cursorPosition = dragging && scrub !== null
    ? scrub
    : Math.min(Math.max(0, positionMs != null ? positionMs : (tickMs || fallbackPos)), totalMs || Infinity);
  const shownPosition = dragging ? cursorPosition : Math.floor(cursorPosition / 1000) * 1000;
  const progress = totalMs > 0 ? Math.min(1, Math.max(0, shownPosition / totalMs)) : 0;
  const progressPercent = progress * 100;

  const posFromX = useCallback((clientX: number) => {
    const bounds = seekRailRef.current?.getBoundingClientRect();
    if (!bounds || bounds.width === 0) return cursorPosition;
    const ratio = Math.max(0, Math.min(1, (clientX - bounds.left) / bounds.width));
    return ratio * totalMs;
  }, [cursorPosition, totalMs]);

  const seek = useCallback((ms: number) => {
    if (disabled) return;
    clock.seek(ms);
    if (onSeek) onSeek(ms);
    else adapters.player.seek(ms);
  }, [adapters, clock, disabled, onSeek]);

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (disabled) return;
    e.stopPropagation();
    e.preventDefault();
    setDragging(true);
    (e.target as HTMLElement).setPointerCapture?.(e.pointerId);
    const target = posFromX(e.clientX);
    setScrub(target);
    onScrub?.(target);
    const move = (ev: PointerEvent) => { const pos = posFromX(ev.clientX); setScrub(pos); onScrub?.(pos); };
    const up = (ev: PointerEvent) => {
      const finalPos = posFromX(ev.clientX);
      setDragging(false);
      setScrub(null);
      onScrub?.(null);
      try { (e.target as HTMLElement).releasePointerCapture?.(ev.pointerId); } catch {}
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
      seek(finalPos);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (totalMs <= 0 || disabled) return;
    const step = 5000;
    if (e.key === 'ArrowRight') { e.preventDefault(); seek(Math.min(totalMs, cursorPosition + step)); }
    else if (e.key === 'ArrowLeft') { e.preventDefault(); seek(Math.max(0, cursorPosition - step)); }
    else if (e.key === 'Home') { e.preventDefault(); seek(0); }
    else if (e.key === 'End') { e.preventDefault(); seek(totalMs); }
  };

  const active = hovered || dragging;
  const isMd = size === 'md';
  const trackBg = isMd ? 'rgba(255, 255, 255, 0.16)' : (isLight ? 'rgba(0, 0, 0, 0.1)' : 'rgba(255, 255, 255, 0.18)');
  const trackActiveBg = isMd ? 'rgba(255, 255, 255, 0.30)' : (isLight ? 'rgba(0, 0, 0, 0.18)' : 'rgba(255, 255, 255, 0.34)');
  return (
    <div
      className={`sp-timeline ${isMd ? 'is-md' : ''} ${className}`}
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
    >
      {showTime && <span className="sp-time sp-time-left">{formatDuration(cursorPosition)}</span>}
      <div
        className="sp-timeline-hit"
        role="slider"
        tabIndex={disabled ? -1 : 0}
        aria-label="Seek"
        aria-valuemin={0}
        aria-valuemax={totalMs}
        aria-valuenow={cursorPosition}
        onKeyDown={onKeyDown}
        onPointerDown={onPointerDown}
      >
        <motion.div
          ref={seekRailRef}
          className="sp-timeline-rail"
          initial={false}
          animate={{ scaleY: active ? (isMd ? 1.35 : 1.5) : 1, backgroundColor: active ? trackActiveBg : trackBg }}
          transition={{ type: 'spring', stiffness: 400, damping: 30, mass: 0.8 }}
        >
          <div
            className={`sp-timeline-fill ${fill === 'text' ? 'is-text' : isLight ? 'is-light' : ''}`}
            style={{
              transform: `translateX(${progressPercent - 100}%)`,
              transition: dragging ? 'none' : 'transform 600ms cubic-bezier(0.22, 1, 0.36, 1)'
            }}
          />
        </motion.div>
      </div>
      {showTime && <span className="sp-time sp-time-right">{formatDuration(totalMs)}</span>}
    </div>
  );
}

export function VolumeControl({ isLight = false }: { isLight?: boolean }) {
  const { adapters } = useRuntime();
  const player = usePlayerState();
  const [scratchLevel, setScratchLevel] = useState<number | null>(null);
  const [hovered, setHovered] = useState(false);
  const volumeRailRef = useRef<HTMLDivElement | null>(null);
  const restoreRef = useRef(player.volume > 0 ? player.volume : FALLBACK_UNMUTE_VOLUME);
  const effective = scratchLevel ?? (player.muted ? 0 : player.volume);
  const percent = Math.round(effective * 100);
  const active = hovered || scratchLevel !== null;

  useEffect(() => {
    if (!player.muted && player.volume > 0) restoreRef.current = player.volume;
  }, [player.volume, player.muted]);

  const commitLevel = useCallback((next: number) => {
    const clamped = Math.max(0, Math.min(1, next));
    if (clamped > 0) restoreRef.current = clamped;
    if (player.muted && clamped > 0) adapters.player.toggleMute();
    adapters.player.setVolume(clamped);
    return clamped;
  }, [adapters, player.muted]);

  const levelAt = (clientX: number) => {
    const bounds = volumeRailRef.current?.getBoundingClientRect();
    if (!bounds || bounds.width === 0) return effective;
    return Math.max(0, Math.min(1, (clientX - bounds.left) / bounds.width));
  };

  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    setScratchLevel(commitLevel(levelAt(e.clientX)));
  };
  const onPointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (scratchLevel === null) return;
    setScratchLevel(commitLevel(levelAt(e.clientX)));
  };
  const onPointerUp = () => { if (scratchLevel !== null) setScratchLevel(null); };
  const onWheel = (e: React.WheelEvent) => {
    e.stopPropagation();
    e.preventDefault();
    commitLevel(effective + (e.deltaY < 0 ? WHEEL_VOLUME_DELTA : -WHEEL_VOLUME_DELTA));
  };
  const onKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const next = e.key === 'ArrowRight' || e.key === 'ArrowUp' ? effective + KEY_VOLUME_DELTA
      : e.key === 'ArrowLeft' || e.key === 'ArrowDown' ? effective - KEY_VOLUME_DELTA
      : e.key === 'Home' ? 0 : e.key === 'End' ? 1 : null;
    if (next === null) return;
    e.preventDefault();
    commitLevel(next);
  };
  const toggleMute = (e: React.MouseEvent) => {
    e.stopPropagation();
    if (effective > 0) {
      restoreRef.current = effective;
      commitLevel(0);
    } else {
      commitLevel(restoreRef.current || FALLBACK_UNMUTE_VOLUME);
    }
  };

  return (
    <div className="sp-volume" onWheel={onWheel} onMouseEnter={() => setHovered(true)} onMouseLeave={() => setHovered(false)}>
      <button
        type="button"
        aria-label="Volume"
        title={`Volume: ${percent}%`}
        className={`${ICON_BUTTON_CLASS} sp-mp-volume-btn`}
        onPointerDown={(e) => e.stopPropagation()}
        onClick={toggleMute}
      >
        {effective === 0 ? <SpeakerSlash size={18} weight="regular" />
          : effective < 0.33 ? <SpeakerLow size={18} weight="regular" />
          : <SpeakerHigh size={18} weight="regular" />}
      </button>
      <div
        role="slider"
        tabIndex={0}
        aria-label="Volume"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={percent}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onKeyDown={onKeyDown}
        className="sp-volume-hit"
      >
        <motion.div
          ref={volumeRailRef}
          className="sp-volume-rail"
          initial={false}
          animate={{
            scaleY: active ? 1.5 : 1,
            backgroundColor: active
              ? isLight ? 'rgba(0, 0, 0, 0.18)' : 'rgba(255, 255, 255, 0.34)'
              : isLight ? 'rgba(0, 0, 0, 0.1)' : 'rgba(255, 255, 255, 0.18)'
          }}
          transition={{ type: 'spring', stiffness: 400, damping: 30, mass: 0.8 }}
        >
          <div
            className={`sp-volume-fill ${isLight ? 'is-light' : ''}`}
            style={{ transform: `translateX(${percent - 100}%)` }}
          />
        </motion.div>
      </div>
    </div>
  );
}

export function MiniPlayer() {
  const adapters = useAdapters();
  useLibraryState();
  const player = usePlayerState();
  const actions = useEntityActions();
  const route = useApp((s) => s.route);
  const queueOpen = useApp((s) => s.queueOpen);
  const setQueueOpen = useApp((s) => s.setQueueOpen);
  const setFullscreenOpen = useApp((s) => s.setFullscreenOpen);
  const settings = useApp((s) => s.settings);
  const theme = useApp((s) => s.settings.themeMode);
  const isLight = theme === 'light';
  const track = player.track;
  const [menuPos, setMenuPos] = useState<{ x: number; y: number } | null>(null);
  if (!track) return null;
  const liked = adapters.library.isSaved(track.uri);
  const isLocal = track.isLocal;
  const isPlaying = !player.paused;
  const isLoading = player.loading;
  const durationMs = player.durationMs > 0 ? player.durationMs : track.durationMs;
  const glassy = settings.coverGlow && (route.name === 'home' || route.name === 'playlist' || route.name === 'liked' || route.name === 'album' || route.name === 'artist');
  const artist = track.artists?.[0];

  const openMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    setMenuPos({ x: e.clientX, y: e.clientY });
  };

  const repeatIcon = player.repeat === 'track'
    ? <RepeatOnce size={18} weight="regular" />
    : <Repeat size={18} weight="regular" />;
  const repeatLabel = player.repeat === 'off' ? 'Repeat off' : player.repeat === 'context' ? 'Repeat all' : 'Repeat one';

  return (
    <section className={`sp-mini-player ${glassy ? 'is-glassy' : ''}`} aria-label="Player">
      <div className="sp-mini-player-grid">
        <div className="sp-player-track" onContextMenu={openMenu}>
          {menuPos && (
            <div className="sp-player-menu-anchor">
              <MenuAt
                track={track}
                actions={actions}
                pos={menuPos}
                onClose={() => setMenuPos(null)}
              />
            </div>
          )}
          <div
            role="button"
            tabIndex={0}
            aria-label="Open player"
            className="sp-player-cover-btn"
            onClick={() => setFullscreenOpen(true)}
            onPointerDown={(e) => e.stopPropagation()}
            onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); setFullscreenOpen(true); } }}
          >
            <CoverLayers url={track.cover || ''} />
          </div>
          <div className="sp-player-text-wrap">
            <AnimatePresence initial={false}>
              <motion.div
                key={track.uri || track.id}
                className="sp-player-text-layer"
                initial={{ y: 4, opacity: 0 }}
                animate={{ y: 0, opacity: 1 }}
                exit={{ y: -4, opacity: 0 }}
                transition={TEXT_SWAP}
              >
                <p className="sp-player-title">
                  <span
                    role="button"
                    tabIndex={0}
                    aria-label="Open player"
                    className="sp-player-title-btn"
                    onClick={() => setFullscreenOpen(true)}
                    onPointerDown={(e) => e.stopPropagation()}
                    onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); setFullscreenOpen(true); } }}
                  >
                    <ScrollableText text={track.name} />
                  </span>
                </p>
                <p className="sp-player-byline">
                  {track.explicit && <ExplicitBadge size="md" />}
                  {!isLocal && artist?.avatar ? <img className="sp-player-artist-avatar" src={artist.avatar} alt="" draggable={false} /> : null}
                  {track.artists.map((a, i) => (
                    <span key={(a.uri || a.name) + i} className="sp-player-artist-wrap">
                      {isLocal ? <span>{a.name}</span> : (
                        <button
                          type="button"
                          className="sp-link sp-player-artist-link"
                          disabled={!a.id}
                          onClick={(e) => { e.stopPropagation(); if (a.id) actions.goArtist(a.id); }}
                        >{a.name}</button>
                      )}
                      {i < track.artists.length - 1 ? <span>, </span> : null}
                    </span>
                  ))}
                </p>
              </motion.div>
            </AnimatePresence>
          </div>
          {!isLocal && (
            <button
              type="button"
              aria-label={liked ? 'Unlike' : 'Like'}
              className={`${ICON_BUTTON_CLASS} sp-mp-like ${liked ? 'is-liked' : ''}`}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => actions.setLiked(track, !liked)}
            >
              <Heart size={20} weight={liked ? 'fill' : 'regular'} />
            </button>
          )}
        </div>

        <div className="sp-player-center">
          <div className="sp-player-transport" onPointerDown={(e) => e.stopPropagation()}>
            <button
              type="button"
              aria-label="Shuffle"
              title={player.shuffle ? 'Shuffle on' : 'Shuffle off'}
              className={`${ICON_BUTTON_CLASS} sp-mp-toggle ${player.shuffle ? 'is-active' : ''}`}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => adapters.player.setShuffle(!player.shuffle)}
            >
              <Shuffle size={17} weight="regular" />
              {player.shuffle && <span className="sp-active-dot" />}
            </button>
            <button
              type="button"
              aria-label="Previous track"
              className={`${ICON_BUTTON_CLASS} sp-mp-skip`}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => adapters.player.back()}
            >
              <SkipBack size={20} weight="fill" />
            </button>
            <button
              type="button"
              aria-label={isPlaying ? 'Pause' : 'Play'}
              className="sp-play-btn"
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => adapters.player.togglePlay()}
            >
              <span className="sp-mp-morph-wrap">
                <span className={`sp-mp-morph-inner ${isLoading ? 'is-loading' : ''} ${isPlaying ? '' : 'is-paused'}`}>
                  <PlayerMorphIcon icon={isPlaying ? ICON_PAUSE : ICON_PLAY} size={16} />
                </span>
                {isLoading && <span className="sp-mp-spinner" aria-label="Loading playback" />}
              </span>
            </button>
            <button
              type="button"
              aria-label="Next track"
              className={`${ICON_BUTTON_CLASS} sp-mp-skip`}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => adapters.player.next()}
            >
              <SkipForward size={20} weight="fill" />
            </button>
            <button
              type="button"
              aria-label={repeatLabel}
              title={repeatLabel}
              className={`${ICON_BUTTON_CLASS} sp-mp-toggle ${player.repeat !== 'off' ? 'is-active' : ''}`}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => adapters.player.setRepeat(player.repeat === 'off' ? 'context' : player.repeat === 'context' ? 'track' : 'off')}
            >
              {repeatIcon}
              {player.repeat !== 'off' && <span className="sp-active-dot" />}
            </button>
          </div>
          <div className="sp-player-timeline-wrap" onPointerDown={(e) => e.stopPropagation()}>
            <Timeline
              durationMs={durationMs}
              positionMs={player.progressMs}
              disabled={isLoading}
              isLight={isLight}
              onSeek={(ms) => { adapters.player.seek(ms); }}
            />
          </div>
        </div>

        <div className="sp-player-tools">
          <div className="sp-player-tools-inner" onPointerDown={(e) => e.stopPropagation()}>
            <button
              type="button"
              aria-label="Queue"
              title="Queue"
              className={ICON_BUTTON_CLASS}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => setQueueOpen(!queueOpen)}
            >
              <Sidebar size={18} weight="regular" />
            </button>
            <VolumeControl isLight={isLight} />
            <button
              type="button"
              aria-label="Open player"
              title="Open player"
              className={ICON_BUTTON_CLASS}
              onPointerDown={(e) => e.stopPropagation()}
              onClick={() => setFullscreenOpen(true)}
            >
              <CornersOut size={18} weight="regular" />
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}

function MenuAt({ track, actions, pos, onClose }: { track: any; actions: any; pos: { x: number; y: number }; onClose: () => void }) {
  const items = actions.trackMenu(track, {});
  return (
    <MiniTrackMenu items={items} pos={pos} onClose={onClose} />
  );
}

function MiniTrackMenu({ items, pos, onClose }: { items: any[]; pos: { x: number; y: number }; onClose: () => void }) {
  return <DropdownMenu open anchor={pos} items={items} onClose={onClose} />;
}
