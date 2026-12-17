import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { useAdapters, useLibraryState } from '../app/context';
import { useEntityActions } from '../app/actions';
import { useApp } from '../stores/app';
import { Icons } from '../ui/icons';
import { Avatar, Button, Cover, IconButton, ListPanel, ScrollArea, ScrollableRow, SectionHeading, Skeleton, Tooltip, EmptyState } from '../ui/primitives';
import { MediaCard, TrackRow, useAsync } from './shared';
import { PageCoverBackdrop } from '../effects/PageCoverBackdrop';
import { formatCount, pickBackdropCover } from '../model/normalize';
import { EASING, MOTIONS } from '../ui/motion';

export function ArtistScene({ id }: { id: string }) {
  const adapters = useAdapters();
  useLibraryState();
  const actions = useEntityActions();
  const openDialog = useApp((s) => s.openDialog);
  const { status, data, error, retry } = useAsync(() => adapters.catalog.getArtist(id), [id, adapters]);
  const [showAll, setShowAll] = useState(false);
  const [bioExpanded, setBioExpanded] = useState(false);
  const [bannerFading, setBannerFading] = useState(false);
  const prevCoverRef = useRef<string | undefined>(undefined);

  useEffect(() => {
    const next = data?.cover;
    if (!next) return;
    if (prevCoverRef.current && prevCoverRef.current !== next) {
      setBannerFading(true);
      const t = window.setTimeout(() => setBannerFading(false), MOTIONS.artistBanner.duration);
      prevCoverRef.current = next;
      return () => window.clearTimeout(t);
    }
    prevCoverRef.current = next;
  }, [data?.cover]);

  if (status === 'loading') {
    return (
      <div className="sp-page sp-artist-page">
        <div className="sp-artist-banner-skel">
          <Skeleton width="100%" height={240} radius={0} />
          <div className="sp-artist-banner-skel-inner">
            <Skeleton width={148} height={148} radius={999} />
            <Skeleton width={260} height={50} radius={10} />
            <Skeleton width={180} height={16} />
          </div>
        </div>
        <div className="sp-artist-body">
          <Skeleton width={160} height={22} />
          <div style={{ marginTop: 16 }}>
            {Array.from({ length: 5 }).map((_, i) => (
              <div key={i} className="sp-artist-skel-row">
                <Skeleton width={20} height={14} />
                <Skeleton width={42} height={42} radius={6} />
                <div style={{ flex: 1 }}>
                  <Skeleton width={`${40 + i * 6}%`} height={14} />
                  <Skeleton width="22%" height={12} style={{ marginTop: 7 }} />
                </div>
              </div>
            ))}
          </div>
        </div>
      </div>
    );
  }

  if (status === 'error' || !data) {
    const notFound = /not found|404/i.test(error || '');
    return (
      <div className="sp-page sp-artist-page">
        <div className="sp-centered-state">
          <div className="sp-state-icon"><Icons.alert size={30} /></div>
          <h2>{notFound ? 'Artist not found' : 'Could not load artist'}</h2>
          <p>{notFound ? 'This artist is not available.' : error || 'Check your connection and try again.'}</p>
          {!notFound && <Button variant="primary" onClick={retry} icon={<Icons.retry size={16} />}>Try again</Button>}
        </div>
      </div>
    );
  }

  const artist = data;
  const following = adapters.library.isSaved(artist.uri);
  const popularAll = artist.popularTracks;
  const visiblePopular = showAll ? popularAll : popularAll.slice(0, 5);
  const listenerText = artist.monthlyListeners != null
    ? `${formatCount(artist.monthlyListeners)} monthly listeners`
    : artist.followers != null
      ? `${formatCount(artist.followers)} followers`
      : '';
  const bio = artist.bio || '';
  const bioPreview = bio.length > 240 ? bio.slice(0, 240).trimEnd() + '…' : bio;
  const contextUri = artist.uri;

  const playArtist = () => {
    if (popularAll.length) adapters.player.playUri(popularAll[0].uri, contextUri);
    else if (artist.albums[0]) adapters.player.playUri(artist.albums[0].uri);
  };

  return (
    <div className="sp-page sp-artist-page">
      <PageCoverBackdrop cover={pickBackdropCover(artist.cover, artist.avatar)} visible variant="page" intensity={0.38} />
      <ScrollArea className="sp-artist-scroll" scrollKey={`artist-${id}`}>
        <div className="sp-artist-scroll-inner">
          <section className="sp-artist-banner" style={{ '--sp-artist-art': `url("${artist.cover}")` } as CSSProperties}>
            <div className="sp-artist-banner-photo" aria-hidden="true" style={{ backgroundImage: artist.cover ? `url("${artist.cover}")` : undefined }} />
            <div className="sp-artist-banner-scrim" aria-hidden="true" />
            <div className="sp-artist-banner-content">
              <div className="sp-artist-banner-main">
                <div className="sp-artist-name-row">
                  <h1 className="sp-artist-name">{artist.name}</h1>
                </div>
                {listenerText || bio ? (
                  <div className="sp-artist-banner-sub">
                    {listenerText ? <p className="sp-artist-listeners">{listenerText}</p> : null}
                    {bio ? (
                      <p className="sp-artist-banner-bio">
                        {bioExpanded ? bio : bioPreview}{' '}
                        {bio.length > 240 ? (
                          <button type="button" className="sp-banner-artist-link" onClick={() => openDialog({ type: 'artist-about', payload: { artist } })}>Show all</button>
                        ) : null}
                      </p>
                    ) : null}
                  </div>
                ) : null}
                <div className="sp-artist-actions">
                  <button type="button" className="sp-hero-btn" onClick={playArtist}>
                    <Icons.play size={16} fill="currentColor" strokeWidth={0} />
                    <span>Play</span>
                  </button>
                  <button
                    type="button"
                    className="sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn"
                    title="Shuffle"
                    aria-label="Shuffle"
                    onClick={() => {
                      adapters.player.setShuffle(true);
                      if (popularAll.length) {
                        const pick = popularAll[Math.floor(Math.random() * popularAll.length)];
                        adapters.player.playUri(pick.uri, contextUri);
                      }
                    }}
                  >
                    <Icons.shuffle size={18} />
                  </button>
                  <button
                    type="button"
                    className="sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn"
                    title={following ? 'Remove from library' : 'Save to library'}
                    aria-label={following ? 'Remove from library' : 'Save to library'}
                    onClick={() => {
                      (following ? adapters.library.unfollowArtist(artist) : adapters.library.followArtist(artist))
                        .then(() => actions.toast(following ? 'Unfollowed artist' : 'Following artist', artist.name, 'success'))
                        .catch(() => actions.toast('Could not update library', undefined, 'error'));
                    }}
                  >
                    {following ? <Icons.folderCheck size={18} /> : <Icons.folder size={18} />}
                  </button>
                  <button type="button" className="sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn" title="Share" aria-label="Share" onClick={() => actions.openShare(artist.uri, artist.name, 'artist')}>
                    <Icons.share size={18} />
                  </button>
                </div>
              </div>
              </div>
          </section>

          <div className="sp-artist-body">
            {popularAll.length > 0 ? (
              <section className="sp-artist-section">
                <div className="sp-artist-section-head"><h2 className="sp-artist-section-title">Popular</h2>{popularAll.length > 5 ? (<button type="button" className="sp-link sp-show-all" onClick={() => setShowAll((s) => !s)}>{showAll ? 'Show less' : 'Show all'}</button>) : null}</div>
                <div className="sp-artist-popular-list">
                  {popularAll.slice(0, 5).map((track, index) => (
                    <TrackRow key={`${track.uri}-${index}`} track={track} index={index} contextUri={contextUri} showAlbum={false} showCover />
                  ))}
                  <AnimatePresence initial={false}>
                    {showAll ? popularAll.slice(5).map((track, i) => (
                      <motion.div
                        key={`${track.uri}-extra-${i}`}
                        initial={{ opacity: 0, scale: 0.98 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={{ opacity: 0, scale: 0.98 }}
                        transition={{ duration: MOTIONS.artistExpand.duration / 1000, ease: EASING.calm }}
                      >
                        <TrackRow track={track} index={i + 5} contextUri={contextUri} showAlbum={false} showCover />
                      </motion.div>
                    )) : null}
                  </AnimatePresence>
                </div>
              </section>
            ) : null}

            {artist.albums.length > 0 ? (
              <section className="sp-artist-section">
                <h2 className="sp-artist-section-title">Albums</h2>
                <ScrollableRow ariaLabel="Albums">
                  {artist.albums.map((album) => (
                    <MediaCard
                      key={album.id}
                      item={album}
                      type="album"
                      title={album.name}
                      subtitle={`${album.year || ''}${album.year ? ' • ' : ''}${album.albumType === 'album' ? 'Album' : album.albumType === 'ep' ? 'EP' : album.albumType}`}
                      cover={album.cover}
                      onOpen={() => actions.goAlbum(album.id)}
                      onPlay={() => adapters.player.playUri(album.uri)}
                      onMenu={(x, y) => actions.openAlbumMenu(album, { x, y })}
                    />
                  ))}
                </ScrollableRow>
              </section>
            ) : null}

            {artist.singles.length > 0 ? (
              <section className="sp-artist-section">
                <h2 className="sp-artist-section-title">Singles and EPs</h2>
                <ScrollableRow ariaLabel="Singles and EPs">
                  {artist.singles.map((album) => (
                    <MediaCard
                      key={album.id}
                      item={album}
                      type="album"
                      title={album.name}
                      subtitle={`${album.year || ''}${album.year ? ' • ' : ''}${album.albumType === 'single' ? 'Single' : 'EP'}`}
                      cover={album.cover}
                      onOpen={() => actions.goAlbum(album.id)}
                      onPlay={() => adapters.player.playUri(album.uri)}
                      onMenu={(x, y) => actions.openAlbumMenu(album, { x, y })}
                    />
                  ))}
                </ScrollableRow>
              </section>
            ) : null}

                        {popularAll.length === 0 && artist.albums.length === 0 && artist.singles.length === 0 ? (
              <EmptyState icon="music" title="No releases yet" description="This artist has no tracks or releases on Spotify." />
            ) : null}
          </div>
        </div>
      </ScrollArea>
    </div>
  );
}
