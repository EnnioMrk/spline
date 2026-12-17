import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { useAdapters, useLibraryState, usePlayerState, usePrefersReducedMotion } from '../app/context';
import { useEntityActions } from '../app/actions';
import { useApp } from '../stores/app';
import { Icons } from '../ui/icons';
import {
  Avatar, Button, Cover, DropdownMenu, EmptyState, IconButton, Input, ListPanel, ScrollArea, Skeleton, Tooltip
} from '../ui/primitives';
import { TrackRow, TrackListSkeleton, useAsync, LikesArt } from './shared';
import { PageCoverBackdrop } from '../effects/PageCoverBackdrop';
import { pickBackdropCover } from '../model/normalize';
import { useBannerColors } from '../effects/colorExtract';
import { formatDuration } from '../model/normalize';
import type { AlbumDetails, PlaylistDetails, Track } from '../model/types';
import { EASING, MOTIONS } from '../ui/motion';

const SORT_OPTIONS = [
  { id: 'default', label: 'Default order', icon: 'list' },
  { id: 'added', label: 'Recently added', icon: 'clock' },
  { id: 'title', label: 'Title A-Z', icon: 'type' },
  { id: 'duration', label: 'Duration', icon: 'clock' },
  { id: 'popularity', label: 'Popularity', icon: 'sparkles' }
];

interface RowEntry {
  track: Track;
  originalIndex: number;
}

export function CollectionScene({ kind, id }: { kind: 'liked' | 'playlist' | 'album'; id: string }) {
  const adapters = useAdapters();
  useLibraryState();
  const actions = useEntityActions();
  const player = usePlayerState();
  const navigate = useApp((s) => s.navigate);
  const openDialog = useApp((s) => s.openDialog);
  const reduced = usePrefersReducedMotion();

  const loader = (): Promise<PlaylistDetails | AlbumDetails> => {
    if (kind === 'liked') return adapters.playlists.getLiked();
    if (kind === 'playlist') return adapters.playlists.getPlaylist(id);
    return adapters.catalog.getAlbum(id);
  };
  const { status, data, error, retry } = useAsync(loader, [kind, id, adapters]);

  const [details, setDetails] = useState<PlaylistDetails | AlbumDetails | null>(null);
  useEffect(() => {
    if (data) setDetails(data);
  }, [data]);
  const onLikedPageChange = (track: Track, liked: boolean) => {
    if (kind !== 'liked') return;
    setDetails((d: any) => {
      if (!d) return d;
      if (!liked) {
        const trackList = (d.trackList || []).filter((t: Track) => t.uri !== track.uri);
        return { ...d, trackList, trackCount: Math.max(0, trackList.length) };
      }
      if ((d.trackList || []).some((t: Track) => t.uri === track.uri)) return d;
      const trackList = [{ ...track, isLiked: true }, ...(d.trackList || [])];
      return { ...d, trackList, trackCount: trackList.length };
    });
  };
  useEffect(() => {
    const onUpdate = (e: Event) => {
      const detail = (e as CustomEvent).detail;
      if (detail?.id === id) {
        setDetails((d: any) => (d ? { ...d, name: detail.name ?? d.name, description: detail.description ?? d.description } : d));
      }
    };
    window.addEventListener('spline:playlist-updated', onUpdate);
    return () => window.removeEventListener('spline:playlist-updated', onUpdate);
  }, [id]);

  const [query, setQuery] = useState('');
  const [searchOpen, setSearchOpen] = useState(false);
  const [sort, setSort] = useState('default');
  const [sortAnchor, setSortAnchor] = useState<{ x: number; y: number } | null>(null);
  const [moreAnchor, setMoreAnchor] = useState<{ x: number; y: number } | null>(null);
  const [stickyShow, setStickyShow] = useState(false);
  const [editing, setEditing] = useState(false);
  const [editName, setEditName] = useState('');
  const [editDesc, setEditDesc] = useState('');
  const [editError, setEditError] = useState('');
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    if (editing) {
      const t = window.setTimeout(() => {
        const el = document.getElementById('sp-edit-name') as HTMLInputElement | null;
        el?.focus();
        el?.select();
      }, 20);
      return () => window.clearTimeout(t);
    }
  }, [editing]);
  const scrollWrapRef = useRef<HTMLDivElement | null>(null);

  const isAlbum = kind === 'album';
  const isLiked = kind === 'liked';
  const playlistDetails = !isAlbum ? (details as PlaylistDetails | null) : null;
  const albumDetails = isAlbum ? (details as AlbumDetails | null) : null;

  const tracks: RowEntry[] = useMemo(() => {
    if (!details) return [];
    if (isAlbum && albumDetails?.discs?.length) {
      const out: RowEntry[] = [];
      let idx = 0;
      for (const d of albumDetails.discs) {
        for (const t of d.tracks) out.push({ track: t, originalIndex: idx++ });
      }
      return out;
    }
    return (details.trackList || []).map((t, i) => ({ track: t, originalIndex: i }));
  }, [details, isAlbum, albumDetails]);

  const filtered = useMemo(() => {
    let rows = tracks;
    const q = query.trim().toLowerCase();
    if (q) {
      rows = rows.filter(({ track }) =>
        track.name.toLowerCase().includes(q) ||
        track.artists.some((a) => a.name.toLowerCase().includes(q)) ||
        track.album?.name?.toLowerCase().includes(q)
      );
    }
    if (sort === 'title') rows = [...rows].sort((a, b) => a.track.name.localeCompare(b.track.name));
    else if (sort === 'duration') rows = [...rows].sort((a, b) => a.track.durationMs - b.track.durationMs);
    else if (sort === 'added') rows = [...rows].sort((a, b) => (b.track.addedAt || 0) - (a.track.addedAt || 0));
    else if (sort === 'popularity') rows = [...rows].sort((a, b) => (b.track.popularity ?? -1) - (a.track.popularity ?? -1));
    return rows;
  }, [tracks, query, sort]);

  const totalMs = useMemo(() => tracks.reduce((sum, r) => sum + (r.track?.durationMs || 0), 0), [tracks]);
  const hasPopularity = useMemo(() => tracks.some((r) => typeof r.track?.popularity === 'number'), [tracks]);
  const sortItems = SORT_OPTIONS.filter((o) => o.id !== 'popularity' || hasPopularity);
  const title = details?.name || '';
  const cover = !isAlbum && isLiked ? '' : details?.cover || '';
  const backdropCover = pickBackdropCover(cover);
  const bannerColors = useBannerColors(cover || undefined);
  const editable = Boolean(!isAlbum && playlistDetails?.editable);
  const contextUri = details?.uri || (isLiked ? 'spotify:collection:tracks' : '');
  const owner = !isAlbum ? playlistDetails?.owner : null;
  const album = albumDetails;

  const onScroll = (el: HTMLDivElement) => {
    const show = el.scrollTop > 170;
    setStickyShow((prev) => (prev === show ? prev : show));
  };

  const startEdit = () => {
    if (!details) return;
    setEditName(details.name);
    setEditDesc((details as PlaylistDetails).description || '');
    setEditError('');
    setEditing(true);
  };
  const cancelEdit = () => { setEditing(false); setEditError(''); };
  const saveEdit = async () => {
    if (!playlistDetails) return;
    const name = editName.trim();
    if (!name) { setEditError('Playlist name cannot be empty.'); return; }
    setSaving(true);
    try {
      await adapters.playlists.updateDetails(playlistDetails.id, { name, description: editDesc.trim() });
      setDetails({ ...playlistDetails, name, description: editDesc.trim() });
      setEditing(false);
      actions.toast('Playlist updated', name, 'success');
    } catch (e: any) {
      setEditError(e?.message || 'Could not save playlist details.');
    } finally {
      setSaving(false);
    }
  };

  const onRemoveTrack = (entry: RowEntry) => {
    if (!playlistDetails || !playlistDetails.editable) return;
    const track = entry.track;
    openDialog({
      type: 'confirm',
      payload: {
        title: `Remove "${track.name}"?`,
        description: `Remove this track from ${playlistDetails.name}.`,
        confirmLabel: 'Remove',
        danger: true,
        onConfirm: async () => {
          try {
            await adapters.playlists.removeTracks(playlistDetails.id, [entry.originalIndex]);
            setDetails((d: any) => d ? { ...d, trackList: d.trackList.filter((_: any, i: number) => i !== entry.originalIndex), trackCount: Math.max(0, d.trackList.length - 1) } : d);
            actions.toast('Removed from playlist', track.name, 'success');
          } catch {
            actions.toast('Could not remove track', undefined, 'error');
          }
        }
      }
    });
  };

  const playAll = (shuffle = false) => {
    if (!filtered.length) return;
    if (shuffle) {
      adapters.player.setShuffle(true);
      adapters.player.playUri(filtered[Math.floor(Math.random() * filtered.length)].track.uri, contextUri);
    } else {
      adapters.player.playUri(filtered[0].track.uri, contextUri);
    }
  };

  const addAllToQueue = () => {
    for (const row of filtered) adapters.queue.add(row.track, 'end');
    actions.toast('Added to queue', `${filtered.length} tracks`, 'success');
  };

  const moreItems = useMemo(() => {
    const items: any[] = [];
    if (!isAlbum && playlistDetails) {
      items.push(...actions.playlistMenu(playlistDetails));
    } else if (isAlbum && albumDetails) {
      items.push(...actions.albumMenu(albumDetails));
    }
    if (contextUri) {
      items.push({
        id: 'open-spotify',
        label: 'Open in Spotify',
        icon: 'external',
        separatorBefore: true,
        onSelect: () => actions.openExternal(contextUri)
      });
    }
    return items;
  }, [isAlbum, playlistDetails, albumDetails, contextUri, actions]);

  if (status === 'loading' && !details) {
    return (
      <div className="sp-page sp-collection-page">
        <div className="sp-collection-hero sp-collection-hero-skel">
          <Skeleton width={220} height={220} radius={10} />
          <div className="sp-collection-hero-meta">
            <Skeleton width={90} height={14} />
            <Skeleton width="60%" height={58} radius={10} style={{ marginTop: 16 }} />
            <Skeleton width="40%" height={16} style={{ marginTop: 18 }} />
            <Skeleton width={160} height={44} radius={999} style={{ marginTop: 24 }} />
          </div>
        </div>
        <div className="sp-collection-list-wrap"><TrackListSkeleton rows={10} showAlbum={isAlbum} /></div>
      </div>
    );
  }

  if (status === 'error' && !details) {
    const notFound = /not found|404|missing/i.test(error || '');
    return (
      <div className="sp-page sp-collection-page">
        <div className="sp-centered-state">
          <div className="sp-state-icon"><Icons.alert size={30} /></div>
          <h2>{notFound ? (isAlbum ? 'Album not found' : 'Playlist not found') : isLiked ? 'Could not load Liked Songs' : 'Could not load this page'}</h2>
          <p>{notFound ? 'It may be private, removed, or not available in your region.' : error || 'Check your connection and try again.'}</p>
          {!notFound && <Button variant="primary" onClick={retry} icon={<Icons.retry size={16} />}>Try again</Button>}
        </div>
      </div>
    );
  }

  if (!details) return null;

  const primaryLabel = !isAlbum && playlistDetails ? (playlistDetails.isExternal && !playlistDetails.isOwned ? 'Playlist' : 'Playlist') : album ? (album.albumType === 'single' ? 'Single' : album.albumType === 'ep' ? 'EP' : 'Album') : 'Playlist';
  const totalDurationText = totalMs ? `${Math.floor(totalMs / 60000)} min` : '';
  const stickyVisible = stickyShow && !editing;

  const renderDiscHeader = (title: string) => <div className="sp-disc-header">{title}</div>;

  let listContent: any;
  if (filtered.length === 0) {
    if (tracks.length === 0) {
      listContent = (
        <EmptyState
          icon={isLiked ? 'heart' : 'music'}
          title={isLiked ? 'Songs you like will appear here' : isAlbum ? 'This album has no tracks' : 'This playlist is empty'}
          description={isLiked ? 'Save songs by tapping the heart icon.' : isAlbum ? 'Spotify did not return tracks for this release.' : 'Find songs you love and add them to this playlist.'}
          action={!isLiked && !isAlbum ? <Button variant="primary" size="sm" onClick={() => useApp.getState().setSearchOpen(true)}>Find songs</Button> : undefined}
        />
      );
    } else {
      listContent = (
        <EmptyState
          icon="searchX"
          title={`No tracks match "${query.trim()}"`}
          description="Try a different word or clear the search."
          action={<Button variant="secondary" size="sm" onClick={() => setQuery('')}>Clear search</Button>}
        />
      );
    }
  } else if (isAlbum && album?.discs && album.discs.length > 1 && sort === 'default' && !query) {
    const blocks: any[] = [];
    let offset = 0;
    for (const disc of album.discs) {
      const discRows = filtered.slice(offset, offset + disc.tracks.length);
      offset += disc.tracks.length;
      blocks.push(renderDiscHeader(disc.title));
      blocks.push(discRows.map((row) => (
        <TrackRow
          key={`${disc.title}-${row.originalIndex}-${row.track.uri}`}
          track={row.track}
          index={row.originalIndex}
          contextUri={contextUri}
          showAlbum={false}
          showCover={false}
          likedOverride={isLiked ? true : undefined}
          onLikeChange={isLiked ? (liked) => onLikedPageChange(row.track, liked) : undefined}
        />
      )));
    }
    listContent = blocks;
  } else {
    listContent = filtered.map((row) => (
      <TrackRow
        key={`${row.originalIndex}-${row.track.uri}`}
        track={row.track}
        index={sort === 'default' && !query ? row.originalIndex : filtered.indexOf(row)}
        contextUri={contextUri}
        showAlbum={isAlbum}
        showCover={!isAlbum}
        playlistId={!isAlbum && playlistDetails?.editable ? playlistDetails.id : undefined}
        onRemove={!isAlbum && playlistDetails?.editable ? () => onRemoveTrack(row) : undefined}
        likedOverride={isLiked ? true : undefined}
        onLikeChange={isLiked ? (liked) => onLikedPageChange(row.track, liked) : undefined}
      />
    ));
  }

  return (
    <div className="sp-page sp-collection-page" ref={scrollWrapRef}>
      <PageCoverBackdrop cover={backdropCover} visible={Boolean(backdropCover)} variant="page" intensity={0.38} />
      <AnimatePresence>
        {stickyVisible ? (
          <motion.div
            className="sp-sticky-header"
            initial={{ opacity: 0, y: -6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -6 }}
            transition={{ duration: MOTIONS.pageEnter.duration / 1000, ease: EASING.calm }}
          >
            <div className="sp-sticky-inner">
              <div className="sp-sticky-art">
                {isLiked ? <LikesArt /> : <Cover src={cover} size={40} radius={6} />}
              </div>
              <div className="sp-sticky-title">{title}</div>
              <button type="button" className="sp-play-btn" aria-label={`Play ${title}`} onClick={() => playAll()}>
                <Icons.play size={16} fill="currentColor" strokeWidth={0} />
              </button>
            </div>
          </motion.div>
        ) : null}
      </AnimatePresence>

      <ScrollArea className="sp-collection-scroll" onScroll={onScroll} scrollKey={`${kind}-${id}`}>
        <div className="sp-collection-inner">
          <section className="sp-collection-hero">
            <div className="sp-banner-bg" aria-hidden="true">
              {bannerColors ? (
                <>
                  <div className="sp-banner-layer is-light" style={{ background: `linear-gradient(to bottom, rgba(255, 255, 255, 0) 0%, rgba(255, 255, 255, 0.3) 100%), ${bannerColors.light}` }} />
                  <div className="sp-banner-layer is-dark" style={{ background: `linear-gradient(to bottom, rgba(0, 0, 0, 0) 0%, rgba(0, 0, 0, 0.4) 100%), ${bannerColors.dark}` }} />
                </>
              ) : null}
            </div>
            <div className="sp-cover-banner-inner">
              <div className="sp-cover-banner-row">
                <div className="sp-collection-cover">
                  {editable ? (
                    <button type="button" className="sp-cover-edit-overlay" aria-label="Edit playlist details" onClick={editing ? () => document.getElementById('sp-edit-name')?.focus() : startEdit}>
                      <Icons.edit size={20} />
                    </button>
                  ) : null}
                  {isLiked ? <LikesArt /> : cover ? (
                    <img className="sp-collection-cover-img" src={cover} alt={title} draggable={false} />
                  ) : <div className="sp-collection-cover-empty" />}
                </div>
                <div className="sp-cover-banner-text">
                  {editing && editable ? (
                    <div className="sp-inline-edit">
                      <Input
                        id="sp-edit-name"
                        className="sp-edit-name"
                        value={editName}
                        onChange={(e) => { setEditName(e.target.value); if (editError) setEditError(''); }}
                        error={editError}
                        placeholder="Playlist name"
                        aria-label="Playlist name"
                        maxLength={120}
                      />
                      <textarea
                        className="sp-input sp-edit-desc"
                        value={editDesc}
                        onChange={(e) => setEditDesc(e.target.value)}
                        placeholder="Add an optional description"
                        aria-label="Playlist description"
                        rows={2}
                        maxLength={400}
                      />
                      <div className="sp-inline-edit-actions">
                        <Button variant="primary" size="sm" loading={saving} onClick={saveEdit}>Save</Button>
                        <Button variant="secondary" size="sm" onClick={cancelEdit} disabled={saving}>Cancel</Button>
                      </div>
                    </div>
                  ) : (
                    <>
                      <div className="sp-cover-banner-title-wrap">
                        <h1 className={`sp-collection-title ${editable ? 'is-editable' : ''}`} onDoubleClick={editable ? startEdit : undefined}>{title}</h1>
                      </div>
                      {!isAlbum && owner ? (
                        <div className="sp-cover-banner-sub"><p className="sp-cover-banner-subtitle">{owner.name}</p></div>
                      ) : isAlbum && album ? (
                        <div className="sp-cover-banner-sub">
                          <p className="sp-cover-banner-subtitle">
                            {album.artists.map((a, i) => (
                              <span key={a.uri || a.name}>
                                <button type="button" className="sp-banner-artist-link" onClick={() => a.id && actions.goArtist(a.id)}>{a.name}</button>
                                {i < album.artists.length - 1 ? <span>, </span> : null}
                              </span>
                            ))}
                          </p>
                        </div>
                      ) : (!isAlbum && playlistDetails?.description) ? (
                        <div className="sp-cover-banner-sub"><p className="sp-cover-banner-subtitle sp-banner-desc">{playlistDetails.description}</p></div>
                      ) : null}
                      <div className="sp-cover-banner-meta">
                        {isAlbum && album?.year ? (<><span>{album.year}</span><span className="sp-meta-dot">·</span></>) : null}
                        <span>{details.trackCount ?? tracks.length} {(details.trackCount ?? tracks.length) === 1 ? 'track' : 'tracks'}</span>
                        {totalMs ? (<><span className="sp-meta-dot">·</span><span>{Math.floor(totalMs / 60000)} min {Math.floor((totalMs % 60000) / 1000)} sec</span></>) : null}
                        {!isLiked && !isAlbum && playlistDetails?.isOwned && playlistDetails.isPublic === false ? (<><span className="sp-meta-dot">·</span><span className="sp-private-tag"><Icons.link size={12} /> Private</span></>) : null}
                      </div>
                    </>
                  )}
                </div>
              </div>
              <div className="sp-cover-banner-actions">
                <div className="sp-cover-banner-actions-left">
                  <button type="button" className="sp-hero-btn" onClick={() => playAll()} disabled={!filtered.length} aria-label={`Play ${title}`}>
                    <Icons.play size={16} fill="currentColor" strokeWidth={0} />
                    <span>Play all</span>
                  </button>
                  <button type="button" className="sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn" title="Shuffle" aria-label="Shuffle" onClick={() => playAll(true)} disabled={!filtered.length}>
                    <Icons.shuffle size={18} />
                  </button>
                </div>
                <div className="sp-cover-banner-actions-right">
                  <div className="sp-collection-search-field" role="search">
                    <Icons.search size={16} />
                    <input
                      type="text"
                      className="sp-collection-search-input"
                      placeholder={isAlbum ? 'Search in album' : 'Search in playlist'}
                      aria-label={isAlbum ? 'Search in album' : 'Search in playlist'}
                      value={query}
                      spellCheck={false}
                      onChange={(e) => setQuery(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); if (query) setQuery(''); else (e.currentTarget as HTMLInputElement).blur(); }
                      }}
                    />
                    {query.trim() ? <span className="sp-collection-search-count">{filtered.length}/{tracks.length}</span> : null}
                    {query.trim() ? (
                      <button type="button" className="sp-collection-search-clear" aria-label="Clear search" onClick={() => setQuery('')}>
                        <Icons.close size={15} />
                      </button>
                    ) : null}
                  </div>
                  <button type="button" className="sp-hero-btn sp-hero-glass-btn sp-add-queue-btn" onClick={addAllToQueue} disabled={!filtered.length}>
                    <Icons.plus size={16} />
                    <span>Add to queue</span>
                  </button>
                  <button
                    type="button"
                    className="sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn"
                    title="Sort"
                    aria-label="Sort"
                    onClick={(e) => {
                      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                      setSortAnchor({ x: r.right - 190, y: r.bottom + 4 });
                    }}
                  >
                    <Icons.sort size={18} />
                  </button>
                  {!isLiked && !editable && !isAlbum && playlistDetails ? (
                    <button
                      type="button"
                      className="sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn"
                      title={playlistDetails.isLiked ? 'Remove from library' : 'Save to library'}
                      aria-label={playlistDetails.isLiked ? 'Remove from library' : 'Save to library'}
                      onClick={() => {
                        const wasLiked = Boolean(playlistDetails.isLiked);
                        const run = async () => {
                          if (wasLiked) await adapters.playlists.unsave(playlistDetails.id);
                          else await adapters.playlists.save(playlistDetails.id);
                          setDetails((d: any) => (d ? { ...d, isLiked: !wasLiked } : d));
                          actions.toast(wasLiked ? 'Removed from library' : 'Saved to library', playlistDetails.name, 'success');
                        };
                        run().catch(() => actions.toast('Could not update library', undefined, 'error'));
                      }}
                    >
                      <Icons.bookmark size={18} fill={playlistDetails.isLiked ? 'currentColor' : 'none'} />
                    </button>
                  ) : null}
                  {isAlbum && album ? (
                    <button
                      type="button"
                      className="sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn"
                      title={adapters.library.isSaved(album.uri) ? 'Remove from library' : 'Save to library'}
                      aria-label={adapters.library.isSaved(album.uri) ? 'Remove from library' : 'Save to library'}
                      onClick={() => {
                        const liked = adapters.library.isSaved(album.uri);
                        if (!liked) {
                          adapters.library.saveAlbum(album).then(() => actions.toast('Saved to library', album.name, 'success')).catch(() => actions.toast('Could not update library', undefined, 'error'));
                        } else {
                          openDialog({
                            type: 'confirm',
                            payload: {
                              title: `Remove "${album.name}" from library?`,
                              description: 'You can save it again from Spotify at any time.',
                              confirmLabel: 'Remove',
                              danger: true,
                              onConfirm: async () => {
                                await adapters.library.removeAlbum(album);
                                actions.toast('Removed from library', album.name, 'success');
                              }
                            }
                          });
                        }
                      }}
                    >
                      <Icons.bookmark size={18} fill={adapters.library.isSaved(album.uri) ? 'currentColor' : 'none'} />
                    </button>
                  ) : null}
                  <button
                    type="button"
                    className="sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn"
                    title="More"
                    aria-label="More options"
                    onClick={(e) => {
                      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                      setMoreAnchor({ x: r.right - 210, y: r.bottom + 4 });
                    }}
                  >
                    <Icons.more1 size={20} />
                  </button>
                </div>
              </div>
            </div>
          </section>

          <ListPanel className="sp-collection-list">
            <div className="sp-track-list" role="table" aria-label={`${title} tracks`}>
              {listContent}
            </div>
          </ListPanel>
        </div>
      </ScrollArea>

      <DropdownMenu
        open={Boolean(sortAnchor)}
        anchor={sortAnchor}
        onClose={() => setSortAnchor(null)}
        minWidth={190}
        items={sortItems.map((o) => ({
          id: o.id,
          label: o.label,
          icon: o.icon,
          onSelect: () => setSort(o.id)
        }))}
      />
      <DropdownMenu
        open={Boolean(moreAnchor)}
        anchor={moreAnchor}
        onClose={() => setMoreAnchor(null)}
        minWidth={210}
        items={moreItems}
      />
    </div>
  );
}
