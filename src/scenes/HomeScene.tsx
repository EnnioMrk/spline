import { useEffect, useMemo, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { useAdapters, usePlayerState, usePrefersReducedMotion } from '../app/context';
import { useEntityActions } from '../app/actions';
import { useApp } from '../stores/app';
import { Icons } from '../ui/icons';
import { Button, IconButton, Skeleton, ScrollableRow, EmptyState, SectionHeading, Cover, Tooltip, OverlayScrollbar, ScrollableText } from '../ui/primitives';
import { EASING, MOTIONS } from '../ui/motion';
import { useAsync, MediaCard, GenrePlaceholderArt } from './shared';
import { DailyMixCover } from '../effects/DailyMixCover';
import { Play, Pause, SlidersHorizontal } from '@phosphor-icons/react';
import PrismRibbons from '../effects/PrismRibbons';
import { PageCoverBackdrop } from '../effects/PageCoverBackdrop';
import { formatCount, pickBackdropCover } from '../model/normalize';
import type { SearchItem } from '../model/types';
import { BLEND_BACKDROP_URL } from '../assets';

function BlendBackdrop() {
  const mask = 'linear-gradient(to bottom, rgba(0,0,0,0.95) 0%, rgba(0,0,0,0.76) 48%, rgba(0,0,0,0.35) 80%, transparent 100%)';
  return (
    <div aria-hidden="true" className="sp-blend-backdrop" style={{ maskImage: mask, WebkitMaskImage: mask }}>
      <div className="sp-blend-backdrop-blur">
        <div
          className="sp-blend-backdrop-shape"
          style={{ maskImage: `url("${BLEND_BACKDROP_URL}")`, WebkitMaskImage: `url("${BLEND_BACKDROP_URL}")`, maskSize: 'cover', WebkitMaskSize: 'cover', maskPosition: 'top center', WebkitMaskPosition: 'top center', maskRepeat: 'no-repeat', WebkitMaskRepeat: 'no-repeat' }}
        />
      </div>
    </div>
  );
}

export function HomeScene({ active }: { active: boolean }) {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const player = usePlayerState();
  const reduced = usePrefersReducedMotion();
  const navigate = useApp((s) => s.navigate);
  const routeKey = useApp((s) => s.routeKey);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const openDialog = useApp((s) => s.openDialog);
  const { status, data, retry } = useAsync(() => adapters.home.getHome(), [adapters], active);
  const [skeletonVisible, setSkeletonVisible] = useState(true);
  const [skeletonLeaving, setSkeletonLeaving] = useState(false);
  const [startingBlend, setStartingBlend] = useState(false);
  const [blendStarted, setWaveStarted] = useState(false);
  const [hintHidden, setHintHidden] = useState(() => Boolean(adapters.platform.getStorage<boolean>('spline_blend_hint_hidden', false)));
  const [hintClicked, setHintClicked] = useState(() => Boolean(adapters.platform.getStorage<boolean>('spline_blend_hint_clicked', false)));
  const [mixLoaded, setMixLoaded] = useState<Record<string, boolean>>({});
  useEffect(() => {
    if (active) scrollRef.current?.scrollTo({ top: 0 });
  }, [routeKey, active]);

  useEffect(() => {
    if (status === 'done' && data) {
      const t = window.setTimeout(() => {
        setSkeletonLeaving(true);
        const t2 = window.setTimeout(() => setSkeletonVisible(false), MOTIONS.skeletonExit.duration);
        return () => window.clearTimeout(t2);
      }, MOTIONS.skeletonHold.duration);
      return () => window.clearTimeout(t);
    }
    if (status === 'error') setSkeletonVisible(false);
  }, [status, data]);

  const sourceChoices = data?.sourceChoices ?? [];
  const selectedSource = useMemo(() => {
    const stored = adapters.platform.getStorage<string>('spline:blendSource:v1', '');
    return sourceChoices.find((s) => s.id === stored)?.id || sourceChoices[0]?.id || '';
  }, [adapters, sourceChoices]);

  const heroTitle1 = 'My';
  const heroTitle2 = 'Blend';
  const heroSubtitle = data?.blendSubtitle || 'A radio blend built from a Spotify source.';

  const onHeroAction = async () => {
    if (startingBlend) return;
    if (blendStarted) {
      adapters.player.togglePlay();
      return;
    }
    if (!selectedSource) {
      openDialog({ type: 'blend-settings' });
      return;
    }
    setStartingBlend(true);
    try {
      const res = await adapters.home.startBlend(selectedSource);
      if (res.started) {
        setWaveStarted(true);
        actions.toast('Blend started', 'Playing from a Spotify source', 'success');
      } else {
        actions.toast('Could not start blend', res.message || 'Try another source', 'error');
      }
    } catch (e: any) {
      actions.toast('Could not start blend', e?.message || 'Try again', 'error');
    } finally {
      setStartingBlend(false);
    }
  };

  const hideHint = (e: React.MouseEvent) => {
    e.stopPropagation();
    setHintHidden(true);
    adapters.platform.setStorage('spline_blend_hint_hidden', true);
  };
  const openBlendSettings = () => {
    if (!hintClicked) {
      adapters.platform.setStorage('spline_blend_hint_clicked', true);
      setHintClicked(true);
    }
    openDialog({ type: 'blend-settings' });
  };

  useEffect(() => {
    if (blendStarted && !player.track && !player.loading) setWaveStarted(false);
  }, [blendStarted, player.track, player.loading]);

  const playerActive = Boolean(player.track) && !player.paused;
  const cover = pickBackdropCover(data?.mixes[0]?.cover, player.track?.cover);

  const openItemMenu = (item: SearchItem, x: number, y: number) => {
    actions.openSearchItemMenu(item, { x, y });
  };

  if (status === 'error') {
    return (
      <div className="sp-page sp-home-page">
        <div className="sp-centered-state">
          <div className="sp-state-icon"><Icons.cloudOff size={30} /></div>
          <h2>Home could not load</h2>
          <p>Spotify did not return your home feed. Check your connection and try again.</p>
          <Button variant="primary" onClick={retry} icon={<Icons.retry size={16} />}>Try again</Button>
        </div>
      </div>
    );
  }

  const isEmpty = status === 'done' && data && data.mixes.length === 0 && data.shelves.length === 0;
  if (isEmpty) {
    return (
      <div className="sp-page sp-home-page">
        <div className="sp-centered-state">
          <div className="sp-state-icon"><Icons.music size={30} /></div>
          <h2>Nothing to show yet</h2>
          <p>Play some music or save albums and artists. Your feed will fill as Spotify learns your taste.</p>
          <Button variant="secondary" onClick={retry} icon={<Icons.retry size={16} />}>Refresh</Button>
        </div>
      </div>
    );
  }

  return (
    <div className="sp-page sp-home-page">
      <PageCoverBackdrop cover={cover} visible={Boolean(cover)} variant="page" intensity={0.55} />
      <BlendBackdrop />
      <AnimatePresence>
        {skeletonVisible && (
          <motion.div
            className="sp-home-skeleton"
            initial={{ opacity: 1 }}
            animate={{ opacity: skeletonLeaving ? 0 : 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: skeletonLeaving ? MOTIONS.skeletonExit.duration / 1000 : 0, ease: EASING.easeOut }}
          >
            <div className="sp-home-skeleton-hero">
              <div className="sp-home-skeleton-titles">
                <Skeleton width={220} height={44} radius={10} />
                <Skeleton width={320} height={68} radius={10} style={{ marginTop: 14 }} />
                <Skeleton width={240} height={16} style={{ marginTop: 20 }} />
                <Skeleton width={170} height={52} radius={999} style={{ marginTop: 22 }} />
              </div>
              <div className="sp-home-skeleton-glyph"><Skeleton width={300} height={300} radius={999} /></div>
            </div>
            <Skeleton width={160} height={24} style={{ marginBottom: 16 }} />
            <div className="sp-home-skeleton-row">
              {Array.from({ length: 5 }).map((_, i) => (
                <div key={i} className="sp-home-skeleton-card">
                  <Skeleton width="100%" height={170} radius={8} />
                  <Skeleton width="70%" height={14} style={{ marginTop: 10 }} />
                  <Skeleton width="45%" height={12} style={{ marginTop: 7 }} />
                </div>
              ))}
            </div>
            <Skeleton width={190} height={24} style={{ marginTop: 32, marginBottom: 16 }} />
            <div className="sp-home-skeleton-row">
              {Array.from({ length: 5 }).map((_, i) => (
                <div key={i} className="sp-home-skeleton-card">
                  <Skeleton width="100%" height={170} radius={8} />
                  <Skeleton width="65%" height={14} style={{ marginTop: 10 }} />
                  <Skeleton width="40%" height={12} style={{ marginTop: 7 }} />
                </div>
              ))}
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      <div ref={scrollRef} className="sp-home-scroll">
      {status === 'done' && data ? (
        <div className="sp-home-inner"><div className="sp-home-content">
          <section className="sp-home-hero" aria-label={`${heroTitle1} ${heroTitle2}`}>
            <div className="sp-home-hero-copy">
              <motion.h1
                className="sp-hero-title"
                initial={reduced ? false : { opacity: 0, y: 10 }}
                animate={{ y: 0, opacity: 1 }}
                transition={{ duration: MOTIONS.pageEnter.duration / 1000, ease: EASING.calm }}
              >
                <span className="sp-hero-line1">{heroTitle1}</span>
                <span className="sp-hero-line2">{heroTitle2}</span>
              </motion.h1>
              <div className="sp-hero-actions">
                <button
                  type="button"
                  className="sp-hero-play"
                  onClick={onHeroAction}
                  aria-busy={startingBlend}
                  disabled={false}
                  aria-label={blendStarted && !player.paused ? 'Pause blend' : 'Play blend'}
                >
                  <AnimatePresence mode="popLayout" initial={false}>
                    <motion.span
                      key={startingBlend || (blendStarted && !player.paused) ? 'pause' : 'play'}
                      className="sp-hero-play-swap"
                      initial={reduced ? false : { opacity: 0, y: 12, filter: 'blur(3px)' }}
                      animate={{ opacity: startingBlend ? 0.3 : 1, y: 0, filter: startingBlend ? 'blur(3px)' : 'blur(0px)' }}
                      exit={reduced ? { opacity: 0 } : { opacity: 0, y: -12, filter: 'blur(3px)' }}
                      transition={{ duration: 0.32, ease: EASING.calm }}
                    >
                      {startingBlend || (blendStarted && !player.paused) ? <Pause size={16} weight="fill" /> : <Play size={16} weight="fill" />}
                      <span>{startingBlend || (blendStarted && !player.paused) ? 'Pause' : 'Play'}</span>
                    </motion.span>
                  </AnimatePresence>
                  <AnimatePresence initial={false}>
                    {startingBlend && (
                      <motion.span
                        key="loader"
                        aria-hidden="true"
                        className="sp-hero-spinner-overlay"
                        initial={{ scale: 0.6, opacity: 0 }}
                        animate={{ scale: 1, opacity: 1 }}
                        exit={{ scale: 0.6, opacity: 0 }}
                        transition={{ duration: 0.2, ease: EASING.calm }}
                      >
                        <span className="sp-hero-spinner-ring" />
                      </motion.span>
                    )}
                  </AnimatePresence>
                </button>
                <button
                  type="button"
                  className="sp-hero-settings"
                  onClick={openBlendSettings}
                  aria-label="Configure your blend"
                >
                  <SlidersHorizontal size={16} weight="regular" />
                </button>
              </div>
            </div>
            <div className="sp-home-hero-visual">
              <button
                type="button"
                aria-label="Configure your blend"
                onClick={openBlendSettings}
                className="sp-blend-ribbons-wrap"
              >
                <PrismRibbons playing={blendStarted && !player.paused} />
              </button>
              <div className="sp-hint-anchor">
                <AnimatePresence>
                  {!hintHidden && (
                    <motion.div
                      role="tooltip"
                      layout
                      className="sp-hint-bubble"
                      initial={reduced ? { opacity: 0 } : { opacity: 0, y: -4 }}
                      animate={{ y: 0, opacity: 1 }}
                      exit={reduced ? { opacity: 0 } : { opacity: 0, y: -4 }}
                      transition={{ duration: 0.2, ease: EASING.calm }}
                    >
                      <svg aria-hidden="true" width="12" height="6" viewBox="0 0 12 6" className="sp-hint-arrow">
                        <path d="M0 6L5.1 0.9C5.6 0.4 6.4 0.4 6.9 0.9L12 6Z" className="sp-hint-arrow-fill" />
                        <path d="M0.7 6L5.2 1.5C5.65 1.05 6.35 1.05 6.8 1.5L11.3 6" fill="none" strokeWidth="1" className="sp-hint-arrow-stroke" />
                      </svg>
                      <button type="button" onClick={openBlendSettings} className="sp-hint-main">
                        <span className="sp-hint-badge">New!</span>
                        <span>Click to configure blend</span>
                      </button>
                      <AnimatePresence initial={false}>
                        {hintClicked && (
                          <motion.span
                            initial={{ width: 0, opacity: 0 }}
                            animate={{ opacity: 1, width: 'auto' }}
                            exit={{ width: 0, opacity: 0 }}
                            transition={{ duration: 0.22, ease: EASING.calm }}
                            className="sp-hint-hide-wrap"
                          >
                            <span aria-hidden="true" className="sp-hint-divider" />
                            <button type="button" onClick={hideHint} className="sp-hint-hide">Hide</button>
                          </motion.span>
                        )}
                      </AnimatePresence>
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            </div>
          </section>

          {data.mixes.length > 0 ? (
            <motion.section
              className="sp-home-section"
              initial={reduced ? false : { opacity: 0, y: 6 }}
              animate={{ y: 0, opacity: 1 }}
              transition={{ duration: MOTIONS.sectionEntry.duration / 1000, ease: EASING.calm }}
            >
              <SectionHeading title="Your Mixes" className="is-mixes" />
              <ScrollableRow ariaLabel="Your Mixes">
                {data.mixes.map((mix, i) => {
                  const number = mix.name.match(/\d+/)?.[0] || String(i + 1);
                  const subtitle = mix.description || 'Made for you';
                  const menuItems = [
                    { id: 'play', label: 'Play', icon: 'play', onSelect: () => adapters.player.playUri(mix.uri) },
                    {
                      id: 'queue',
                      label: 'Add to queue',
                      icon: 'plus',
                      onSelect: async () => {
                        try {
                          const details = await adapters.playlists.getPlaylist(mix.id);
                          details.trackList.forEach((t) => adapters.queue.add(t, 'end'));
                          actions.toast('Added to queue', `${mix.name} (${details.trackList.length} tracks)`, 'success');
                        } catch {
                          actions.toast('Could not add to queue', undefined, 'error');
                        }
                      }
                    }
                  ];
                  return (
                    <div
                      key={mix.id}
                      className="sp-card sp-card-mix"
                      role="button"
                      tabIndex={0}
                      onClick={() => navigate({ name: 'playlist', id: mix.id })}
                      onKeyDown={(e) => { if (e.key === 'Enter') navigate({ name: 'playlist', id: mix.id }); }}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        useApp.getState().openContextMenu({ x: e.clientX, y: e.clientY, items: menuItems });
                      }}
                    >
                      <div className="sp-card-art">
                        <DailyMixCover
                          coverUrl={mix.cover}
                          mixNumber={number}
                          imageLoaded={Boolean(mixLoaded[mix.id])}
                          onLoad={() => setMixLoaded((m) => ({ ...m, [mix.id]: true }))}
                        />
                      </div>
                      <div className="sp-card-text">
                        <span className="sp-card-title"><ScrollableText text={mix.name} /></span>
                        <ScrollableText text={subtitle} className="sp-card-sub" />
                      </div>
                    </div>
                  );
                })}
              </ScrollableRow>
            </motion.section>
          ) : null}

          {data.shelves.map((shelf, si) => (
            <motion.section
              key={shelf.id}
              className="sp-home-section"
              initial={reduced ? false : { opacity: 0, y: 6 }}
              animate={{ y: 0, opacity: 1 }}
              transition={{ duration: MOTIONS.sectionEntry.duration / 1000, ease: EASING.calm, delay: 0.05 * si }}
            >
              <SectionHeading title={shelf.title} />
              <ScrollableRow ariaLabel={shelf.title}>
                {shelf.items.map((item) => (
                  <MediaCard
                    key={`${item.type}-${item.id}`}
                    item={item}
                    type={item.type === 'track' ? 'track' : item.type === 'album' ? 'album' : item.type === 'artist' ? 'artist' : 'playlist'}
                    title={item.title}
                    subtitle={item.subtitle}
                    cover={item.cover}
                    round={item.round || item.type === 'artist'}
                    art={item.type !== 'artist' && !item.cover ? <GenrePlaceholderArt seed={item.title} /> : undefined}
                    onOpen={() => actions.openItem(item)}
                    onPlay={item.type === 'track' && item.track ? () => actions.playTrack(item.track!, item.track!.album?.uri) : undefined}
                    onMenu={(x, y) => openItemMenu(item, x, y)}
                  />
                ))}
              </ScrollableRow>
            </motion.section>
          ))}
        </div></div>
      ) : null}
      </div>
      <OverlayScrollbar targetRef={scrollRef} />
    </div>
  );
}
