import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { CaretDown, Heart, MusicNote, Repeat, RepeatOnce, Shuffle, SkipBack, SkipForward, Warning } from '@phosphor-icons/react';
import { useAdapters, useLibraryState, usePlayerState, usePrefersReducedMotion, useQueueState, useRuntime } from '../app/context';
import { useEntityActions } from '../app/actions';
import { useApp } from '../stores/app';
import { Icons } from '../ui/icons';
import { Button, DropdownMenu, Notch, ScrollableText } from '../ui/primitives';
import { CoverVeil } from '../effects/CoverVeil';
import { LyricsCanvas } from '../effects/LyricsCanvas';
import { Timeline } from '../app/MiniPlayer';
import { WindowControlsNotch } from '../app/WindowControls';
import { EASING, MOTIONS } from '../ui/motion';
import { formatDuration } from '../model/normalize';
import { PlayerMorphIcon, ICON_PLAY, ICON_PAUSE, ICON_VOLUME_MUTE, ICON_VOLUME_LOW, ICON_VOLUME_HIGH } from '../ui/playerMorphIcons';
import type { Lyrics, LyricsProviderOption } from '../model/types';

const COLUMN_BASE_WIDTH = 340;
const COLUMN_RESERVED_VERTICAL = 80 + 260;
const COLUMN_MAX_FACTOR = 1.6;

function fullscreenColumnScale(viewportWidth: number, viewportHeight: number): number {
  const widthLimit = (viewportWidth * 0.32) / COLUMN_BASE_WIDTH;
  const heightLimit = (viewportHeight - COLUMN_RESERVED_VERTICAL) / COLUMN_BASE_WIDTH;
  const fitted = Math.min(widthLimit, heightLimit, COLUMN_MAX_FACTOR);
  return fitted < 1 ? 1 : fitted;
}

function useFullscreenColumnScale() {
  const [scale, setScale] = useState(() => fullscreenColumnScale(window.innerWidth, window.innerHeight));
  useEffect(() => {
    const update = () => setScale(fullscreenColumnScale(window.innerWidth, window.innerHeight));
    window.addEventListener('resize', update);
    return () => window.removeEventListener('resize', update);
  }, []);
  return scale;
}

function FullscreenVolume() {
  const { adapters } = useRuntime();
  const player = usePlayerState();
  const volume = player.muted ? 0 : player.volume;
  const [hovered, setHovered] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [scratchLevel, setScratchLevel] = useState<number | null>(null);
  const volumeRailRef = useRef<HTMLDivElement | null>(null);
  const lastNonZero = useRef(0.7);
  useEffect(() => { if (!player.muted && player.volume > 0) lastNonZero.current = player.volume; }, [player.volume, player.muted]);
  const currentLevel = dragging && scratchLevel !== null ? scratchLevel : volume;
  const shownPercent = Math.round(currentLevel * 100);
  const apply = (level: number) => {
    const clamped = Math.max(0, Math.min(1, level));
    if (clamped > 0) lastNonZero.current = clamped;
    if (player.muted && clamped > 0) adapters.player.toggleMute();
    adapters.player.setVolume(clamped);
  };
  const levelAt = (clientX: number) => {
    const bounds = volumeRailRef.current?.getBoundingClientRect();
    if (!bounds || bounds.width === 0) return currentLevel;
    return Math.max(0, Math.min(1, (clientX - bounds.left) / bounds.width));
  };
  const onPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    e.stopPropagation();
    e.preventDefault();
    setDragging(true);
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    const first = levelAt(e.clientX);
    setScratchLevel(first); apply(first);
    const move = (ev: PointerEvent) => { const lvl = levelAt(ev.clientX); setScratchLevel(lvl); apply(lvl); };
    const up = (ev: PointerEvent) => {
      setDragging(false); setScratchLevel(null);
      try { (e.target as HTMLElement).releasePointerCapture?.(ev.pointerId); } catch {}
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('pointercancel', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('pointercancel', up);
  };
  const onWheel = (e: React.WheelEvent) => {
    e.stopPropagation(); e.preventDefault();
    apply(currentLevel + (e.deltaY < 0 ? 0.04 : -0.04));
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowRight' || e.key === 'ArrowUp') { e.preventDefault(); apply(currentLevel + 0.05); }
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') { e.preventDefault(); apply(currentLevel - 0.05); }
    else if (e.key === 'Home') { e.preventDefault(); apply(0); }
    else if (e.key === 'End') { e.preventDefault(); apply(1); }
  };
  const toggleMute = () => {
    if (volume > 0) { lastNonZero.current = volume; apply(0); }
    else apply(lastNonZero.current || 0.7);
  };
  const isActive = hovered || dragging;
  const icon = shownPercent === 0 ? ICON_VOLUME_MUTE : shownPercent < 40 ? ICON_VOLUME_LOW : ICON_VOLUME_HIGH;
  return (
    <div className="sp-fs-volume-picker" onWheel={onWheel} onMouseEnter={() => setHovered(true)} onMouseLeave={() => setHovered(false)}>
      <button type="button" onClick={toggleMute} aria-label={volume === 0 ? 'Unmute' : 'Mute'} className="sp-fs-volume-icon">
        <span className="sp-fs-volume-icon-inner"><PlayerMorphIcon icon={icon} size={22} /></span>
      </button>
      <div
        role="slider"
        aria-label="Volume"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={shownPercent}
        tabIndex={0}
        onKeyDown={onKeyDown}
        onPointerDown={onPointerDown}
        className="sp-fs-volume-hit"
      >
        <motion.div
          ref={volumeRailRef}
          className="sp-fs-volume-rail"
          initial={false}
          animate={{ scaleY: isActive ? 1.35 : 1, backgroundColor: isActive ? 'rgba(255, 255, 255, 0.28)' : 'rgba(255, 255, 255, 0.18)' }}
          transition={{ type: 'spring', stiffness: 400, damping: 30, mass: 0.8 }}
        >
          <div className="sp-fs-volume-fill" style={{ width: `${shownPercent}%` }} />
        </motion.div>
      </div>
    </div>
  );
}

function useDisplayPosition(positionMs: number, durationMs: number) {
  const { clock } = useRuntime();
  const [pos, setPos] = useState(positionMs);
  useEffect(() => {
    let raf = 0;
    let lastSec = -1;
    const loop = () => {
      const p = clock.getProgress();
      const sec = Math.floor(p / 1000);
      if (sec !== lastSec) { lastSec = sec; setPos(positionMs > 0 ? positionMs : p); }
      raf = requestAnimationFrame(loop);
    };
    raf = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(raf);
  }, [clock, positionMs]);
  return { position: pos, duration: durationMs };
}

export function FullscreenPlayer() {
  const adapters = useAdapters();
  useLibraryState();
  const runtime = useRuntime();
  const player = usePlayerState();
  const queue = useQueueState();
  const actions = useEntityActions();
  const setFullscreenOpen = useApp((s) => s.setFullscreenOpen);
  const openDialog = useApp((s) => s.openDialog);
  const reduced = usePrefersReducedMotion();
  const track = player.track;
  const providers = useMemo(() => adapters.lyrics.getProviders(), [adapters]);
  const [provider, setProvider] = useState<string>('auto');
  const [availableProviders, setAvailableProviders] = useState<LyricsProviderOption[]>([]);
  const [offsetMs, setOffsetMs] = useState(0);
  const [lyrics, setLyrics] = useState<Lyrics | null>(null);
  const [lyricsStatus, setLyricsStatus] = useState<'loading' | 'done' | 'error'>('loading');
  const [providerAnchor, setProviderAnchor] = useState<{ x: number; y: number } | null>(null);
  const [likePop, setLikePop] = useState(0);
  const [scrubMs, setScrubMs] = useState<number | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const lyricReqRef = useRef(0);
  const scale = useFullscreenColumnScale();

  useEffect(() => {
    const el = rootRef.current;
    const app = el?.closest('.sp-app');
    if (!app) return;
    const t = window.setTimeout(() => app.classList.add('sp-fs-open'), MOTIONS.fullscreenShellHide.duration);
    return () => {
      window.clearTimeout(t);
      app.classList.remove('sp-fs-open');
      useApp.setState({ shellVisible: true });
    };
  }, []);

  useEffect(() => {
    const next = queue.next[0]?.track?.cover;
    if (!next) return;
    const img = new Image();
    img.src = next;
  }, [queue.next]);

  const loadLyrics = useCallback(() => {
    if (!track) { setLyrics(null); setLyricsStatus('done'); return; }
    const id = ++lyricReqRef.current;
    setLyrics(null);
    setLyricsStatus('loading');
    adapters.lyrics.getLyrics(track, provider === 'auto' ? undefined : provider).then((res) => {
      if (id !== lyricReqRef.current) return;
      setLyrics(res);
      if (res.availableProviders?.length) setAvailableProviders(res.availableProviders);
      setLyricsStatus(res.type === 'error' ? 'error' : 'done');
    }).catch(() => {
      if (id !== lyricReqRef.current) return;
      setLyrics({ type: 'error', lines: [], message: 'Lyrics could not load.' });
      setLyricsStatus('error');
    });
  }, [adapters, track?.uri, provider]);

  useEffect(() => {
    setProvider('auto');
    setAvailableProviders([]);
    setOffsetMs(0);
    setScrubMs(null);
  }, [track?.uri]);

  useEffect(() => {
    setOffsetMs(0);
    setScrubMs(null);
    loadLyrics();
  }, [track?.uri, provider, loadLyrics]);

  const liked = track ? adapters.library.isSaved(track.uri) : false;
  const hasLyricsStage = lyricsStatus === 'done' && Boolean(lyrics && (lyrics.type === 'line' || lyrics.type === 'word' || lyrics.type === 'plain') && lyrics.lines.length > 0);
  const providerOptions = availableProviders.length > 0 ? availableProviders : providers;
  const shownProvider = lyrics?.provider || (provider === 'auto' ? '' : provider);
  const shownProviderLabel = providerOptions.find((p) => p.id === shownProvider)?.label
    || providers.find((p) => p.id === shownProvider)?.label
    || 'Lyrics';
  const compact = !hasLyricsStage;

  const getProgress = useCallback(() => runtime.clock.getProgress(), [runtime]);
  const onSeek = useCallback((ms: number) => {
    runtime.clock.seek(ms);
    adapters.player.seek(ms);
  }, [runtime, adapters]);

  const providerItems = providerOptions.map((p) => ({
    id: p.id,
    label: p.label,
    icon: 'mic',
    onSelect: () => {
      setProvider(p.id);
    }
  }));

  const notchStatus = (() => {
    if (lyricsStatus === 'loading') return 'loading';
    if (lyricsStatus === 'error' || lyrics?.type === 'error') return 'error';
    if (lyrics?.type === 'none') return 'none';
    if (lyrics?.type === 'instrumental') return 'instrumental';
    return 'ready';
  })();

  const durationMs = player.durationMs || track?.durationMs || 0;
  const { position } = useDisplayPosition(player.progressMs, durationMs);
  const shownPos = scrubMs ?? position;
  const isPlaying = !player.paused;
  const isLoading = player.loading;
  const isLocal = Boolean(track?.isLocal);

  const scaled = scale > 1;
  const columnWidth = Math.round(COLUMN_BASE_WIDTH * scale);
  const columnStyle = scaled ? { width: columnWidth } : undefined;
  const horizontalColumnClass = scaled ? '' : 'is-fluid-horizontal';
  const verticalColumnClass = scaled ? '' : 'is-fluid-vertical';

  const statusNode = notchStatus === 'loading' ? (
    <span className="sp-fs-notch-spinner-wrap" role="status" aria-label="Loading"><span className="sp-fs-notch-spinner" /></span>
  ) : (
    <span className="sp-fs-notch-status-text">
      <span className="sp-fs-notch-status-icon"><MusicNote size={16} weight="fill" /></span>
      <span>{notchStatus === 'none' ? 'No lyrics' : notchStatus === 'instrumental' ? 'Instrumental' : notchStatus === 'error' ? 'Lyrics unavailable' : lyrics?.type === 'word' ? 'Word-timed lyrics' : lyrics?.type === 'plain' ? 'Plain lyrics' : 'Line-timed lyrics'}</span>
    </span>
  );

  return (
    <motion.div
      ref={rootRef}
      className={`sp-fullscreen sp-theme-dark`}
      role="dialog"
      aria-label="Fullscreen player"
      aria-modal="true"
      initial={{ y: '100%' }}
      animate={{ y: reduced ? 0 : '0%', opacity: 1 }}
      exit={{ y: reduced ? 0 : '100%', opacity: reduced ? 0 : 1 }}
      transition={{ duration: MOTIONS.fullscreenIn.duration / 1000, ease: EASING.calm }}
    >
      <div className="sp-cover-veil-stage">
        <CoverVeil cover={track?.cover} visible />
      </div>
      <div className="sp-fullscreen-base" aria-hidden="true" />
      <div className="sp-fs-frame-glass" aria-hidden="true">
        <span className="sp-fs-glass-top" />
        <span className="sp-fs-glass-left" />
        <span className="sp-fs-glass-right" />
        <span className="sp-fs-glass-bottom" />
        <span className="sp-fs-glass-corner bl" />
        <span className="sp-fs-glass-corner br" />
      </div>

      <div className="sp-fs-inner">
        <div className="sp-fs-left">
          <div className={`sp-fs-ui ${compact ? 'is-horizontal' : 'is-vertical'} ${compact ? horizontalColumnClass : verticalColumnClass}`} style={!compact ? columnStyle : undefined}>
            <div className="sp-fs-cover-col" style={compact && scaled ? { width: columnWidth } : undefined}>
              <AnimatePresence mode="popLayout" initial={false}>
                <motion.div
                  key={track?.uri || 'none'}
                  className="sp-fs-cover-layer"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.2, ease: 'easeInOut' }}
                >
                  <AnimatePresence mode="popLayout" initial={false}>
                    <motion.div
                      key={track?.cover || 'empty'}
                      className="sp-fs-cover-img-wrap"
                      initial={reduced ? { opacity: 0 } : { opacity: 0, filter: 'blur(8px)' }}
                      animate={{ opacity: 1, filter: 'blur(0px)' }}
                      exit={reduced ? { opacity: 0 } : { opacity: 0, filter: 'blur(8px)' }}
                      transition={{ duration: 0.2, ease: 'easeOut' }}
                    >
                      {track?.cover ? (
                        <img className="sp-fs-cover-img" src={track.cover} alt={track.name} draggable={false} />
                      ) : (
                        <div className="sp-fs-cover-empty"><MusicNote size={64} weight="fill" /></div>
                      )}
                    </motion.div>
                  </AnimatePresence>
                </motion.div>
              </AnimatePresence>
            </div>

            <div className="sp-fs-controls-col" style={compact ? (scaled ? { width: columnWidth } : undefined) : undefined}>
              <div className={compact ? '' : 'sp-fs-info-wrap'}>
                <div className="sp-fs-info">
                  <div className="sp-fs-info-text">
                    <AnimatePresence mode="popLayout" initial={false}>
                      <motion.div
                        key={track?.uri || 'none-info'}
                        initial={reduced ? { opacity: 0 } : { opacity: 0, y: 4 }}
                        animate={{ opacity: 1, y: 0 }}
                        exit={reduced ? { opacity: 0 } : { opacity: 0, y: -4 }}
                        transition={{ duration: 0.2, ease: EASING.calm }}
                      >
                        <ScrollableText text={track?.name || ''} className="sp-fs-title" />
                        <p className="sp-fs-artist-row">
                          {track?.explicit ? (
                            <span aria-label="Explicit" className="sp-fs-explicit">
                              <Warning size={10} weight="fill" aria-hidden="true" />
                            </span>
                          ) : null}
                          {!isLocal && track?.artists?.[0]?.avatar ? <img className="sp-fs-artist-avatar" src={track.artists[0].avatar} alt="" draggable={false} /> : null}
                          {track?.artists?.map((a, i) => (
                            <span key={(a.uri || a.name) + i} className="sp-fs-artist-wrap">
                              {isLocal ? <span>{a.name}</span> : (
                                <button type="button" className="sp-link sp-fs-artist-link" disabled={!a.id} onClick={() => { if (a.id) { setFullscreenOpen(false); actions.goArtist(a.id); } }}>{a.name}</button>
                              )}
                              {i < (track.artists.length) - 1 ? <span>, </span> : null}
                            </span>
                          ))}
                        </p>
                      </motion.div>
                    </AnimatePresence>
                  </div>
                  {track && !isLocal ? (
                    <button
                      type="button"
                      className="sp-fs-like"
                      aria-label={liked ? 'Unlike' : 'Like'}
                      onClick={() => { actions.setLiked(track, !liked); setLikePop((n) => n + 1); }}
                    >
                      <motion.span
                        key={likePop}
                        initial={false}
                        animate={liked && !reduced ? { scale: [0.6, 1.18, 1] } : { scale: 1 }}
                        transition={{ duration: MOTIONS.heartPop.duration / 1000, ease: EASING.easeOut }}
                        className="sp-fs-like-inner"
                      >
                        <Heart size={20} weight={liked ? 'fill' : 'regular'} />
                      </motion.span>
                    </button>
                  ) : null}
                </div>
              </div>

              {track ? (
                <>
                  <div className="sp-fs-timeline-section">
                    <Timeline
                      durationMs={durationMs}
                      positionMs={player.progressMs}
                      disabled={isLoading}
                      onSeek={(ms) => { onSeek(ms); }}
                      onScrub={(ms) => setScrubMs(ms)}
                      showTime={false}
                      size="md"
                      fill="text"
                    />
                    <div className="sp-fs-time-row">
                      <span>{formatDuration(shownPos)}</span>
                      <span>{formatDuration(durationMs)}</span>
                    </div>
                  </div>

                  <div className="sp-fs-transport">
                    <button
                      type="button"
                      aria-label={player.shuffle ? 'Shuffle on' : 'Shuffle off'}
                      className={`sp-fs-transport-btn ${player.shuffle ? 'is-on' : 'is-off'}`}
                      onClick={() => adapters.player.setShuffle(!player.shuffle)}
                    >
                      <Shuffle size={24} weight="regular" />
                    </button>
                    <button type="button" aria-label="Previous track" className="sp-fs-transport-btn" onClick={() => adapters.player.back()}>
                      <SkipBack size={22} weight="fill" />
                    </button>
                    <button
                      type="button"
                      aria-label={isPlaying ? 'Pause' : 'Play'}
                      className="sp-fs-transport-btn sp-fs-play-btn"
                      onClick={() => adapters.player.togglePlay()}
                    >
                      <span className="sp-fs-play-icon-wrap">
                        <span className={`sp-fs-play-icon-inner ${isLoading ? 'is-loading' : ''} ${isPlaying ? '' : 'is-paused'}`}>
                          <PlayerMorphIcon icon={isPlaying ? ICON_PAUSE : ICON_PLAY} size={30} />
                        </span>
                        {isLoading ? <span className="sp-fs-play-spinner" aria-label="Loading playback" /> : null}
                      </span>
                    </button>
                    <button type="button" aria-label="Next track" className="sp-fs-transport-btn" onClick={() => adapters.player.next()}>
                      <SkipForward size={22} weight="fill" />
                    </button>
                    <button
                      type="button"
                      aria-label="Repeat"
                      className={`sp-fs-transport-btn ${player.repeat !== 'off' ? 'is-on' : 'is-off'}`}
                      onClick={() => adapters.player.setRepeat(player.repeat === 'off' ? 'context' : player.repeat === 'context' ? 'track' : 'off')}
                    >
                      {player.repeat === 'track' ? <RepeatOnce size={24} weight="regular" /> : <Repeat size={24} weight="regular" />}
                    </button>
                  </div>

                  <div className="sp-fs-volume">
                    <FullscreenVolume />
                  </div>
                </>
              ) : null}
            </div>
          </div>
        </div>

        <div className={`sp-fs-right ${hasLyricsStage ? 'has-lyrics' : 'is-empty'}`}>
          <div className="sp-fs-lyrics-slot">
          {!hasLyricsStage && notchStatus !== 'ready' ? (
            <motion.div
              key={`state-${track?.uri || 'none'}-${notchStatus}`}
              className="sp-fs-lyrics-state"
              initial={reduced ? false : { opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.22, ease: EASING.calm }}
            >
              {lyricsStatus === 'loading' ? (
                <div className="sp-fs-lyrics-loading">
                  <span className="sp-lyrics-dots"><span /><span /><span /></span>
                  <div className="sp-fs-state-title">Finding lyrics…</div>
                </div>
              ) : lyricsStatus === 'error' ? (
                <>
                  <div className="sp-fs-state-title">Lyrics could not load</div>
                  <div className="sp-fs-state-desc">{lyrics?.message || 'Try again or check another track.'}</div>
                  <Button variant="secondary" size="sm" onClick={loadLyrics} icon={<Icons.retry size={15} />}>Retry</Button>
                </>
              ) : lyrics?.type === 'instrumental' ? (
                <>
                  <Icons.waveform size={28} />
                  <div className="sp-fs-state-title">Instrumental</div>
                  <div className="sp-fs-state-desc">This track has no lyrics.</div>
                </>
              ) : (
                <>
                  <Icons.mic size={28} />
                  <div className="sp-fs-state-title">No lyrics for this track</div>
                  <div className="sp-fs-state-desc">LRCLIB and Spotify did not return lyrics for this track.</div>
                </>
              )}
            </motion.div>
          ) : hasLyricsStage && lyrics ? (
            <motion.div
              key={`canvas-${track?.uri}`}
              className="sp-fs-lyrics-wrap"
              initial={reduced ? false : { opacity: 0 }}
              animate={{ opacity: 1 }}
              transition={{ duration: MOTIONS.lyricsSwap.duration / 1000, ease: EASING.easeInOut }}
            >
              <LyricsCanvas
                lyrics={lyrics}
                getProgress={getProgress}
                offsetMs={offsetMs}
                onSeek={onSeek}
                onReport={() => openDialog({ type: 'report-lyrics', payload: { track, provider: shownProvider, lyricsType: lyrics.type } })}
              />
            </motion.div>
          ) : null}
          </div>
        </div>
      </div>

      <div className="sp-fs-top-close">
        <Notch align="start" tone="glass" blur>
          <button type="button" className="sp-fs-close-btn" aria-label="Close fullscreen player" onClick={() => setFullscreenOpen(false)}>
            <CaretDown size={16} weight="bold" />
          </button>
        </Notch>
      </div>

      <div className="sp-fs-top-window">
        <WindowControlsNotch />
      </div>

      <div className="sp-fs-top-center">
        <AnimatePresence>
          <motion.div
            key="top-notch"
            initial={reduced ? { opacity: 0 } : { opacity: 0, y: -12 }}
            animate={{ opacity: 1, y: 0, transition: { duration: 0.4, ease: [0.32, 0.72, 0, 1] } }}
            exit={reduced ? { opacity: 0 } : { opacity: 0, y: -12, transition: { duration: 0.24, ease: [0.4, 0, 0.2, 1] } }}
          >
            <Notch align="center" tone="glass" blur className="sp-fs-notch-pointer">
              {providerOptions.length > 1 ? (
                <button
                  type="button"
                  className="sp-fs-notch-provider"
                  onClick={(e) => {
                    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                    setProviderAnchor({ x: r.left, y: r.bottom + 4 });
                  }}
                >
                  <Icons.mic size={14} />
                  <span>{shownProviderLabel}</span>
                </button>
              ) : (
                <span className="sp-fs-notch-provider is-static"><Icons.mic size={14} /><span>{shownProviderLabel}</span></span>
              )}
              <span className="sp-fs-notch-divider" aria-hidden="true" />
              <div className="sp-fs-offset-controls">
                <button type="button" className="sp-fs-notch-icon-btn" aria-label="Decrease lyrics offset" title="Earlier by 0.25s" onClick={() => setOffsetMs((o) => o - 250)}>
                  <Icons.minus size={14} />
                </button>
                <button type="button" className="sp-fs-offset-value" title="Reset offset" onClick={() => setOffsetMs(0)}>
                  {offsetMs === 0 ? '0.0s' : `${offsetMs > 0 ? '+' : ''}${(offsetMs / 1000).toFixed(1)}s`}
                </button>
                <button type="button" className="sp-fs-notch-icon-btn" aria-label="Increase lyrics offset" title="Later by 0.25s" onClick={() => setOffsetMs((o) => o + 250)}>
                  <Icons.plus size={14} />
                </button>
              </div>
              <span className="sp-fs-notch-divider" aria-hidden="true" />
              {statusNode}
            </Notch>
          </motion.div>
        </AnimatePresence>
      </div>

      <DropdownMenu
        open={Boolean(providerAnchor)}
        anchor={providerAnchor}
        items={providerItems}
        onClose={() => setProviderAnchor(null)}
        minWidth={180}
      />
    </motion.div>
  );
}
