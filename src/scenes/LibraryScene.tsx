import { useEffect, useMemo, useRef, useState } from 'react';
import { motion } from 'framer-motion';
import { useAdapters, useLibraryState, usePrefersReducedMotion } from '../app/context';
import { useEntityActions } from '../app/actions';
import { useApp } from '../stores/app';
import { Icons } from '../ui/icons';
import { Button, Cover, EmptyState, IconButton, Input, PillTabs, Skeleton, DropdownMenu, Tooltip, OverlayScrollbar } from '../ui/primitives';
import { MediaCard, LikesArt } from './shared';
import { LOCAL_FILES_COVER } from '../assets';
import type { Album, Artist, LibraryData, Playlist } from '../model/types';
import { EASING, MOTIONS } from '../ui/motion';

type LibKind = 'liked' | 'playlist' | 'album' | 'artist' | 'local';

interface LibEntry {
  key: string;
  kind: LibKind;
  id: string;
  name: string;
  subtitle: string;
  cover: string;
  raw: any;
  addedAt?: number;
}

const SORTS = [
  { id: 'name', label: 'Name' },
  { id: 'recent', label: 'Recently added' },
  { id: 'type', label: 'Type' }
];

export function LibraryScene({ active, initialTab }: { active: boolean; initialTab?: string }) {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const library = useLibraryState();
  const navigate = useApp((s) => s.navigate);
  const routeKey = useApp((s) => s.routeKey);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const searchOpen = useApp((s) => s.setSearchOpen);
  const openDialog = useApp((s) => s.openDialog);
  const settings = useApp((s) => s.settings);
  const reduced = usePrefersReducedMotion();
  const [tab, setTab] = useState(initialTab || 'all');
  const [query, setQuery] = useState('');
  const [sort, setSort] = useState('recent');
  const [view, setView] = useState<'grid' | 'list'>('grid');
  const [sortAnchor, setSortAnchor] = useState<{ x: number; y: number } | null>(null);
  const [loaded, setLoaded] = useState(false);

  useEffect(() => {
    if (initialTab) setTab(initialTab);
  }, [initialTab]);

  useEffect(() => {
    if (library) setLoaded(true);
  }, [library]);

  useEffect(() => {
    if (active) scrollRef.current?.scrollTo({ top: 0 });
  }, [routeKey, active]);

  const entriesForTab = (lib: LibraryData, activeTab: string): LibEntry[] => {
    const out: LibEntry[] = [];
    if (activeTab === 'all' || activeTab === 'playlists') {
      out.push({
        key: 'liked',
        kind: 'liked',
        id: 'liked',
        name: 'Liked Songs',
        subtitle: `${lib.liked.trackCount} songs`,
        cover: '',
        raw: lib.liked
      });
      if (lib.localFiles !== null) {
        out.push({
          key: 'local',
          kind: 'local',
          id: 'local',
          name: 'Local Files',
          subtitle: `${lib.localFiles.length} tracks`,
          cover: '',
          raw: null
        });
      }
      for (const p of lib.playlists) {
        out.push({
          key: `pl-${p.id}`,
          kind: 'playlist',
          id: p.id,
          name: p.name,
          subtitle: `Playlist • ${p.owner.name}${p.trackCount != null ? ` • ${p.trackCount} songs` : ''}`,
          cover: p.cover,
          raw: p
        });
      }
    }
    if (activeTab === 'all' || activeTab === 'albums') {
      for (const a of lib.albums) {
        out.push({
          key: `al-${a.id}`,
          kind: 'album',
          id: a.id,
          name: a.name,
          subtitle: `${a.albumType === 'album' ? 'Album' : a.albumType === 'single' ? 'Single' : a.albumType === 'ep' ? 'EP' : 'Release'} • ${a.artists.map((x) => x.name).join(', ')}`,
          cover: a.cover,
          raw: a
        });
      }
    }
    if (activeTab === 'all' || activeTab === 'artists') {
      for (const a of lib.artists) {
        out.push({
          key: `ar-${a.id}`,
          kind: 'artist',
          id: a.id,
          name: a.name,
          subtitle: 'Artist',
          cover: a.avatar,
          raw: a
        });
      }
    }
    let filtered = out;
    const q = query.trim().toLowerCase();
    if (q) filtered = filtered.filter((e) => e.name.toLowerCase().includes(q) || e.subtitle.toLowerCase().includes(q));
    const pinned = settings.pinned;
    filtered.sort((a, b) => {
      const pa = pinned.includes(a.id) ? 1 : 0;
      const pb = pinned.includes(b.id) ? 1 : 0;
      if (pa !== pb) return pb - pa;
      if (sort === 'name') return a.name.localeCompare(b.name);
      if (sort === 'type') return a.kind.localeCompare(b.kind) || a.name.localeCompare(b.name);
      return 0;
    });
    return filtered;
  };

  const entries = useMemo(() => (library ? entriesForTab(library, tab) : []), [library, tab, query, sort, settings.pinned]);

  const openEntry = (e: LibEntry) => {
    if (e.kind === 'liked') navigate({ name: 'liked' });
    else if (e.kind === 'playlist') navigate({ name: 'playlist', id: e.id });
    else if (e.kind === 'album') navigate({ name: 'album', id: e.id });
    else if (e.kind === 'artist') navigate({ name: 'artist', id: e.id });
    else if (e.kind === 'local') navigate({ name: 'local' });
  };

  const openEntryMenu = (e: LibEntry, x: number, y: number) => {
    if (e.kind === 'playlist') actions.openPlaylistMenu(e.raw as Playlist, { x, y });
    else if (e.kind === 'album') actions.openAlbumMenu(e.raw as Album, { x, y });
    else if (e.kind === 'artist') actions.openArtistMenu(e.raw as Artist, { x, y });
  };

  const playEntry = (e: LibEntry) => {
    if (e.kind === 'liked' || e.kind === 'playlist' || e.kind === 'album' || e.kind === 'artist') {
      adapters.player.playUri(e.raw.uri);
    }
  };

  if (!loaded && !library) {
    return (
      <div className="sp-page sp-library-page">
        <div ref={scrollRef} className="sp-library-scroll">
          <div className="sp-library-inner">
            <div className="sp-library-head">
              <h1 className="sp-sr-only">Library</h1>
              <Skeleton width={220} height={32} radius={9} />
              <Skeleton width={340} height={32} radius={9} />
            </div>
            <div className="sp-library-content">
              <div className="sp-library-grid">
                {Array.from({ length: 8 }).map((_, i) => (
                  <div key={i} className="sp-lib-skel-card">
                    <Skeleton width="100%" height={170} radius={8} />
                    <Skeleton width="70%" height={15} style={{ marginTop: 10 }} />
                    <Skeleton width="45%" height={12} style={{ marginTop: 7 }} />
                  </div>
                ))}
              </div>
            </div>
          </div>
        </div>
      </div>
    );
  }

  const lib = library!;
  const tabs = [
    { id: 'all', label: 'All' },
    { id: 'playlists', label: 'Playlists' },
    { id: 'albums', label: 'Albums' },
    { id: 'artists', label: 'Artists' }
  ];

  const emptyTitle = query.trim() ? `No results for "${query.trim()}"` : tab === 'albums' ? 'No saved albums' : tab === 'artists' ? 'No followed artists' : 'Your library is empty';
  const emptyDesc = query.trim() ? 'Try a different search.' : tab === 'albums' ? 'Save albums to find them here.' : tab === 'artists' ? 'Follow artists to find them here.' : 'Create a playlist or save music from Spotify.';

  const sortMenu = SORTS.map((s) => ({
    id: s.id,
    label: s.label,
    icon: s.id === 'name' ? 'type' : s.id === 'recent' ? 'clock' : 'layers',
    onSelect: () => setSort(s.id)
  }));

  const placeholder = tab === 'albums' ? 'Search albums' : tab === 'artists' ? 'Search artists' : tab === 'playlists' ? 'Search playlists' : 'Search library';

  return (
    <div className="sp-page sp-library-page">
      <div ref={scrollRef} className="sp-library-scroll">
        <div className="sp-library-inner">
          <h1 className="sp-sr-only">Library</h1>
          <div className="sp-library-head">
            <div className="sp-library-tabs" role="tablist" aria-label="Library">
              {tabs.map((t) => {
                const active = tab === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    className={`sp-hero-btn ${active ? '' : 'sp-hero-glass-btn'} sp-library-tab`}
                    onClick={() => { setTab(t.id); setQuery(''); }}
                  >
                    {t.label}
                  </button>
                );
              })}
            </div>
            <div className="sp-library-controls">
              <div className="sp-library-search-field" role="search">
                <Icons.search size={16} />
                <input
                  className="sp-library-search-input"
                  type="text"
                  placeholder={placeholder}
                  aria-label="Search in library"
                  value={query}
                  spellCheck={false}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => { if (e.key === 'Escape' && query) { e.preventDefault(); setQuery(''); } }}
                />
                {query.length > 0 ? (
                  <button type="button" className="sp-library-search-clear" aria-label="Clear search" onClick={() => setQuery('')}>
                    <Icons.close size={16} />
                  </button>
                ) : null}
              </div>
              <button
                type="button"
                className={`sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn sp-library-view-btn ${view === 'grid' ? '' : 'is-dim'}`}
                aria-label="Grid view"
                aria-pressed={view === 'grid'}
                data-no-tooltip="true"
                onClick={() => setView('grid')}
              >
                <Icons.grid size={16} />
              </button>
              <button
                type="button"
                className={`sp-hero-btn sp-hero-glass-btn sp-hero-icon-btn sp-library-view-btn ${view === 'list' ? '' : 'is-dim'}`}
                aria-label="List view"
                aria-pressed={view === 'list'}
                data-no-tooltip="true"
                onClick={() => setView('list')}
              >
                <Icons.list size={16} />
              </button>
              {(tab === 'all' || tab === 'playlists') && (
                <button type="button" className="sp-hero-btn sp-library-create-btn" onClick={() => openDialog({ type: 'create-playlist' })} title="Create playlist">
                  <Icons.plus size={16} />
                  <span>Create playlist</span>
                </button>
              )}
            </div>
          </div>

          <div className="sp-library-content">
            {entries.length === 0 ? (
              <EmptyState
                icon={query.trim() ? 'searchX' : 'library'}
                title={emptyTitle}
                description={emptyDesc}
                action={
                  query.trim() ? (
                    <Button variant="secondary" size="sm" onClick={() => setQuery('')}>Clear search</Button>
                  ) : tab === 'artists' ? (
                    <Button variant="primary" size="sm" onClick={() => searchOpen(true)}>Find artists</Button>
                  ) : tab === 'albums' ? (
                    <Button variant="primary" size="sm" onClick={() => searchOpen(true)}>Find albums</Button>
                  ) : (
                    <Button variant="primary" size="sm" icon={<Icons.plus size={15} />} onClick={() => openDialog({ type: 'create-playlist' })}>Create playlist</Button>
                  )
                }
              />
            ) : view === 'grid' ? (
              <div className="sp-library-grid">
                {entries.map((e, i) => (
                  <motion.div
                    key={e.key}
                    initial={reduced ? false : { opacity: 0, y: 4 }}
                    animate={{ opacity: 1, y: 0 }}
                    transition={{ duration: MOTIONS.sectionEntry.duration / 1000, ease: EASING.calm, delay: Math.min(0.15, i * 0.012) }}
                  >
                    <MediaCard
                      item={{ cover: e.cover }}
                      type={e.kind === 'liked' ? 'liked' : e.kind === 'local' ? 'local' : e.kind}
                      title={e.name}
                      subtitle={e.subtitle}
                      cover={e.cover}
                      round={e.kind === 'artist'}
                      art={e.kind === 'liked' ? <LikesArt /> : e.kind === 'local' ? <div className="sp-localfiles-art"><img src={LOCAL_FILES_COVER} alt="" draggable={false} /></div> : undefined}
                      onOpen={() => openEntry(e)}
                      onMenu={e.kind === 'playlist' || e.kind === 'album' || e.kind === 'artist' ? (x, y) => openEntryMenu(e, x, y) : undefined}
                    />
                    {settings.pinned.includes(e.id) && <span className="sp-lib-pin"><Icons.pin size={12} /> Pinned</span>}
                  </motion.div>
                ))}
              </div>
            ) : (
              <div className="sp-library-list">
                {entries.map((e) => (
                  <div
                    key={e.key}
                    className="sp-lib-row"
                    role="button"
                    tabIndex={0}
                    onClick={() => openEntry(e)}
                    onKeyDown={(ev) => { if (ev.key === 'Enter') openEntry(e); }}
                    onContextMenu={(ev) => { if (e.kind === 'playlist' || e.kind === 'album' || e.kind === 'artist') { ev.preventDefault(); openEntryMenu(e, ev.clientX, ev.clientY); } }}
                  >
                    {e.kind === 'liked' ? <div className="sp-lib-row-art"><LikesArt /></div> : e.kind === 'local' ? <div className="sp-lib-row-art"><img src={LOCAL_FILES_COVER} alt="" draggable={false} /></div> : <Cover src={e.cover} size={48} radius={8} round={e.kind === 'artist'} />}
                    <div className="sp-lib-row-text">
                      <div className="sp-lib-row-title">{e.name}</div>
                      <div className="sp-lib-row-sub">{e.subtitle}</div>
                    </div>
                    {e.kind === 'playlist' || e.kind === 'album' || e.kind === 'artist' ? (
                      <IconButton
                        label={`More options for ${e.name}`}
                        size="sm"
                        className="sp-lib-row-more"
                        onClick={(ev) => {
                          ev.stopPropagation();
                          const r = (ev.currentTarget as HTMLElement).getBoundingClientRect();
                          openEntryMenu(e, r.right - 4, r.bottom + 4);
                        }}
                      >
                        <Icons.more size={22} />
                      </IconButton>
                    ) : null}
                  </div>
                ))}
              </div>
            )}
          </div>

          <DropdownMenu
            open={Boolean(sortAnchor)}
            anchor={sortAnchor}
            items={sortMenu}
            onClose={() => setSortAnchor(null)}
            minWidth={180}
          />
        </div>
      </div>
      <OverlayScrollbar targetRef={scrollRef} />
    </div>
  );
}
