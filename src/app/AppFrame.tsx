import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { setPortalTarget } from '../ui/portal';
import { AnimatePresence, motion } from 'framer-motion';
import { useApp } from '../stores/app';
import { useAdapters, useLibraryState, usePlayerState, useRuntime, useThemeClass } from './context';
import { useEntityActions } from './actions';
import { Icons, BrandMark } from '../ui/icons';
import { IconButton, Avatar, Tooltip, ScrollArea, ContextMenuHost, ToastDeck } from '../ui/primitives';
import { EASING, MOTIONS } from '../ui/motion';
import { MiniPlayer } from './MiniPlayer';
import { QueueDrawer } from './QueueDrawer';
import { SearchOverlay } from './SearchOverlay';
import { FullscreenPlayer } from '../scenes/FullscreenPlayer';
import { HomeScene } from '../scenes/HomeScene';
import { LibraryScene } from '../scenes/LibraryScene';
import { CollectionScene } from '../scenes/CollectionScene';
import { ArtistScene } from '../scenes/ArtistScene';
import { LocalFilesScene } from '../scenes/LocalFilesScene';
import { DialogHost } from '../overlays/DialogHost';
import { GlobalKeys } from './GlobalKeys';
import { WindowControls } from './WindowControls';
import type { LibraryData, Playlist } from '../model/types';
import { LIKES_COVER, LOCAL_FILES_COVER } from '../assets';

function SidebarRail() {
  const route = useApp((s) => s.route);
  const navigate = useApp((s) => s.navigate);
  const setSearchOpen = useApp((s) => s.setSearchOpen);
  const searchOpen = useApp((s) => s.searchOpen);
  const openDialog = useApp((s) => s.openDialog);
  const dialog = useApp((s) => s.dialog);
  const settings = useApp((s) => s.settings);
  const togglePinned = useApp((s) => s.togglePinned);
  const hideSidebarItem = useApp((s) => s.hideSidebarItem);
  const openContextMenu = useApp((s) => s.openContextMenu);
  const library = useLibraryState();
  const adapters = useAdapters();
  const profile = useProfile();
  const listRef = useRef<HTMLDivElement | null>(null);
  const [fadeTop, setFadeTop] = useState(false);
  const [fadeBottom, setFadeBottom] = useState(false);
  const [newIds, setNewIds] = useState<Set<string>>(new Set());
  const prevIds = useRef<Set<string>>(new Set());
  const settingsOpen = dialog?.type === 'settings';

  useEffect(() => {
    if (!library) return;
    const ids = new Set<string>(library.playlists.map((p) => p.id));
    const added = new Set<string>();
    if (prevIds.current.size) ids.forEach((id) => { if (!prevIds.current.has(id)) added.add(id); });
    prevIds.current = ids;
    if (added.size) {
      setNewIds(added);
      const t = window.setTimeout(() => setNewIds(new Set()), 450);
      return () => window.clearTimeout(t);
    }
  }, [library]);

  type RailItem = { key: string; kind: 'liked' | 'local' | 'playlist'; id: string; name: string; cover: string; uri?: string; raw?: any; addedAt?: number };
  const items = useMemo(() => {
    if (!library) return [] as RailItem[];
    const playlists: RailItem[] = library.playlists.map((p) => ({
      key: `playlist:${p.id}`,
      kind: 'playlist' as const,
      id: p.id,
      name: p.name,
      cover: p.cover,
      uri: p.uri,
      raw: p,
      addedAt: (p as any).addedAt || (p as any).updatedAt || (p as any).createdAt ? Date.parse((p as any).addedAt || (p as any).updatedAt || (p as any).createdAt) || 0 : 0
    }));
    const byRecent = [...playlists].sort((a, b) => (b.addedAt || 0) - (a.addedAt || 0));
    let visible = byRecent.filter((it) => !settings.hidden.includes(it.id) && !settings.hidden.includes(it.key));
    visible.sort((a, b) => Number(settings.pinned.includes(b.id)) - Number(settings.pinned.includes(a.id)));
    if (settings.sidebarPinnedOnly) visible = visible.filter((it) => settings.pinned.includes(it.id));
    const list: RailItem[] = [
      { key: 'liked', kind: 'liked', id: 'liked', name: 'Liked Songs', cover: LIKES_COVER },
      ...(settings.hidden.includes('local') ? [] : [{ key: 'local', kind: 'local' as const, id: 'local', name: 'Local Files', cover: LOCAL_FILES_COVER }]),
      ...visible
    ];
    return list;
  }, [library, settings.hidden, settings.pinned, settings.sidebarPinnedOnly]);

  const updateFade = () => {
    const el = listRef.current;
    if (!el) return;
    setFadeTop(el.scrollTop > 0);
    setFadeBottom(el.scrollTop + el.clientHeight < el.scrollHeight - 1);
  };
  useEffect(() => {
    updateFade();
    const el = listRef.current;
    if (!el) return;
    const ro = new ResizeObserver(updateFade);
    ro.observe(el);
    if (el.firstElementChild) ro.observe(el.firstElementChild);
    return () => ro.disconnect();
  }, [items.length]);

  const openItemMenu = (it: RailItem, e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (it.kind === 'local') {
      openContextMenu({ x: e.clientX, y: e.clientY, items: [
        { id: 'hide', label: 'Hide', icon: 'hide', onSelect: () => hideSidebarItem('local') }
      ] });
      return;
    }
    if (it.kind !== 'playlist') return;
    const pinned = settings.pinned.includes(it.id);
    openContextMenu({ x: e.clientX, y: e.clientY, items: [
      { id: 'pin', label: pinned ? 'Unpin' : 'Pin', icon: 'pin', onSelect: () => togglePinned(it.id) }
    ] });
  };

  const isActive = (it: RailItem) => {
    if (it.kind === 'liked') return route.name === 'liked';
    if (it.kind === 'local') return route.name === 'local';
    return route.name === 'playlist' && route.id === it.id;
  };

  const openItem = (it: RailItem) => {
    if (it.kind === 'liked') navigate({ name: 'liked' });
    else if (it.kind === 'local') navigate({ name: 'local' });
    else navigate({ name: 'playlist', id: it.id });
  };

  return (
    <aside className="sp-rail" aria-label="Sidebar">
      <div className="sp-rail-inner">
        <nav className="sp-rail-nav-wrap" aria-label="Main">
          <button type="button" className="sp-rail-logo" aria-label="Spline" onClick={() => navigate({ name: 'home' })}>
            <BrandMark size={34} />
          </button>
          <Tooltip label="Home" side="right">
            <button type="button" className={`sp-rail-nav-item ${route.name === 'home' ? 'is-active' : ''}`} aria-label="Home" aria-current={route.name === 'home' ? 'page' : undefined} onClick={() => navigate({ name: 'home' })}>
              <Icons.home size={26} />
            </button>
          </Tooltip>
          <Tooltip label="Search" side="right">
            <button
              type="button"
              className={`sp-rail-nav-item ${searchOpen ? 'is-active' : ''}`}
              aria-label="Search"
              aria-pressed={searchOpen}
              id="sp-sidebar-search"
              onClick={(e) => {
                const r = e.currentTarget.getBoundingClientRect();
                (window as any).__spSearchOrigin = { x: r.left, y: r.top, width: r.width, height: r.height };
                setSearchOpen(!searchOpen);
              }}
            >
              <Icons.search size={26} />
            </button>
          </Tooltip>
          <Tooltip label="Library" side="right">
            <button type="button" className={`sp-rail-nav-item ${route.name === 'library' || route.name === 'liked' ? 'is-active' : ''}`} aria-label="Library" aria-current={route.name === 'library' ? 'page' : undefined} onClick={() => navigate({ name: 'library' })}>
              <Icons.library size={26} />
            </button>
          </Tooltip>
          <Tooltip label="Settings" side="right">
            <button type="button" className={`sp-rail-nav-item ${settingsOpen ? 'is-active' : ''}`} aria-label="Settings" aria-pressed={settingsOpen} onClick={() => openDialog({ type: 'settings' })}>
              <Icons.settings size={26} />
            </button>
          </Tooltip>
        </nav>
        <div className="sp-rail-divider" aria-hidden="true" />
        <div
          className={`sp-rail-library-scroll ${fadeTop ? 'fade-top' : ''} ${fadeBottom ? 'fade-bottom' : ''}`}
          ref={listRef}
          onScroll={updateFade}
          style={{ maskImage: `linear-gradient(to bottom, ${fadeTop ? 'transparent, black 16px' : 'black'}, ${fadeBottom ? 'black calc(100% - 16px), transparent' : 'black'})`, WebkitMaskImage: `linear-gradient(to bottom, ${fadeTop ? 'transparent, black 16px' : 'black'}, ${fadeBottom ? 'black calc(100% - 16px), transparent' : 'black'})`, display: settings.sidebarShow ? undefined : 'none' }}
        >
          <div className="sp-rail-library-items">
            {items.map((it) => {
              const pinned = it.kind === 'playlist' && settings.pinned.includes(it.id);
              const active = isActive(it);
              return (
                <Tooltip key={it.key} label={it.name} side="right">
                  <div className={`sp-rail-item-wrap ${newIds.has(it.id) ? 'sp-item-enter' : ''}`}>
                    <button
                      type="button"
                      className={`sp-rail-item ${active ? 'is-active' : ''} ${pinned ? 'is-pinned' : ''}`}
                      aria-label={it.name}
                      aria-current={active ? 'page' : undefined}
                      onClick={() => openItem(it)}
                      onContextMenu={(e) => openItemMenu(it, e)}
                    >
                      <span className="sp-rail-cover">
                        <img src={it.cover} alt="" draggable={false} />
                      </span>
                    </button>
                    {pinned && <span className="sp-rail-pin"><Icons.pin size={10} /></span>}
                  </div>
                </Tooltip>
              );
            })}
          </div>
        </div>
      </div>
      <div className="sp-rail-bottom">
        <button type="button" className="sp-rail-avatar" aria-label="Profile" onClick={() => openDialog({ type: 'profile' })}>
          {profile ? <Avatar src={profile.avatar} name={profile.name} size={40} /> : <div className="sp-avatar sp-skeleton" style={{ width: 40, height: 40 }} />}
        </button>
      </div>
    </aside>
  );
}

function useProfile() {
  const adapters = useAdapters();
  const [profile, setProfile] = useState<any>(null);
  useEffect(() => {
    let alive = true;
    adapters.user.getProfile().then((p) => { if (alive) setProfile(p); }).catch(() => {});
    return () => { alive = false; };
  }, [adapters]);
  return profile;
}

function HeaderBar() {
  const back = useApp((s) => s.back);
  const forward = useApp((s) => s.forward);
  const history = useApp((s) => s.history);
  const historyIndex = useApp((s) => s.historyIndex);
  const fullscreenOpen = useApp((s) => s.fullscreenOpen);
  const canBack = historyIndex > 0;
  const canForward = historyIndex < history.length - 1;
  return (
    <header className={`sp-header ${fullscreenOpen ? 'is-hidden' : ''}`}>
      <div className="sp-history-island">
        <button type="button" className="sp-history-btn" aria-label="Back" disabled={!canBack} onClick={back}>
          <Icons.back size={18} />
        </button>
        <button type="button" className="sp-history-btn" aria-label="Forward" disabled={!canForward} onClick={forward}>
          <Icons.forward size={18} />
        </button>
      </div>
      <div className="sp-header-window-controls">
        <WindowControls />
      </div>
    </header>
  );
}

function RouteView() {
  const route = useApp((s) => s.route);
  const routeKey = useApp((s) => s.routeKey);
  const keptRef = useRef<Record<string, HTMLDivElement | null>>({});
  const prevActive = useRef<string>('home');
  const [keptMounted, setKeptMounted] = useState<{ home: boolean; library: boolean }>({
    home: true,
    library: route.name === 'library'
  });
  useEffect(() => {
    setKeptMounted((m) => ({
      home: m.home || route.name === 'home',
      library: m.library || route.name === 'library'
    }));
  }, [route.name]);

  const replayEntry = (el: HTMLDivElement | null) => {
    if (!el) return;
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches || useApp.getState().settings.reduceMotion;
    if (reduced) return;
    try {
      el.animate(
        [{ opacity: 0, transform: 'translateY(6px)' }, { opacity: 1, transform: 'translateY(0)' }],
        { duration: MOTIONS.pageEnter.duration, easing: 'cubic-bezier(0.22, 1, 0.36, 1)' }
      );
    } catch {}
  };

  useEffect(() => {
    const activeKey = route.name === 'home' ? 'home' : route.name === 'library' ? 'library' : '';
    if (activeKey) {
      const el = keptRef.current[activeKey];
      if (el) replayEntry(el);
    }
    prevActive.current = activeKey;
  }, [route.name, routeKey]);

  const isKept = route.name === 'home' || route.name === 'library';
  const keptStyle = (name: 'home' | 'library'): CSSProperties => ({
    position: 'absolute', inset: 0, display: route.name === name ? 'block' : 'none'
  });

  return (
    <div className="sp-route-root">
      {keptMounted.home ? (
        <div ref={(el) => { keptRef.current.home = el; }} style={keptStyle('home')} className="sp-route-kept">
          <HomeScene active={route.name === 'home'} />
        </div>
      ) : null}
      {keptMounted.library ? (
        <div ref={(el) => { keptRef.current.library = el; }} style={keptStyle('library')} className="sp-route-kept">
          <LibraryScene active={route.name === 'library'} initialTab={route.name === 'library' ? route.tab : undefined} />
        </div>
      ) : null}
      {!isKept ? (
        <motion.div
          key={`${route.name}-${'id' in route ? route.id : ''}-${routeKey}`}
          className="sp-route-page"
          initial={{ opacity: 0, y: 6 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: MOTIONS.pageEnter.duration / 1000, ease: EASING.calm }}
        >
          {route.name === 'liked' ? <CollectionScene key="liked" kind="liked" id="liked" /> : null}
          {route.name === 'playlist' ? <CollectionScene key={`pl-${route.id}`} kind="playlist" id={route.id} /> : null}
          {route.name === 'album' ? <CollectionScene key={`al-${route.id}`} kind="album" id={route.id} /> : null}
          {route.name === 'artist' ? <ArtistScene key={`ar-${route.id}`} id={route.id} /> : null}
          {route.name === 'local' ? <LocalFilesScene /> : null}
        </motion.div>
      ) : null}
    </div>
  );
}

export function AppFrame() {
  const portalRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    setPortalTarget(portalRef.current);
    return () => { setPortalTarget(null); };
  }, []);
  const theme = useThemeClass();
  const settings = useApp((s) => s.settings);
  const queueOpen = useApp((s) => s.queueOpen);
  const fullscreenOpen = useApp((s) => s.fullscreenOpen);
  const player = usePlayerState();
  const { adapters } = useRuntime();
  const accentMap: Record<string, string> = {
    cobalt: theme === 'dark' ? '#9dbbff' : '#3157ff',
    red: '#f26b6b',
    sky: '#9fd8ff',
    amber: '#ffd58a',
    violet: '#c9b8ff'
  };
  const baseAccent = accentMap[settings.accent] || accentMap.cobalt;
  const accent = rotateHue(baseAccent, settings.accentHue);
  const accentRgb = hexToRgb(accent);
  const accentText = settings.accent === 'cobalt'
    ? (theme === 'dark' ? accent : rotateHue('#2443d4', settings.accentHue))
    : accent;

  useEffect(() => {
    const onContext = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (!target) return;
      const editable = target.closest('input, textarea, [contenteditable="true"]');
      if (editable) return;
      const inLp = target.closest('.sp-app');
      if (!inLp) return;
      // Entity-specific handlers stop propagation. Otherwise suppress the native menu.
      if (target.closest('.sp-lyrics-stage')) return;
      e.preventDefault();
    };
    window.addEventListener('contextmenu', onContext, true);
    return () => window.removeEventListener('contextmenu', onContext, true);
  }, []);

  return (
    <div
      className={`sp-app sp-theme-${theme}`}
      data-reduced-motion={settings.reduceMotion ? 'true' : undefined}
      style={{
        '--sp-accent': accent,
        '--sp-accent-text': accentText,
        '--sp-accent-rgb': accentRgb,
        '--sp-hue': `${settings.accentHue}deg`
      } as CSSProperties}
    >
      <GlobalKeys />
      <div className={`sp-shell ${settings.reduceMotion ? 'sp-reduced' : ''}`}>
        <SidebarRail />
        <div className="sp-main-column">
          <HeaderBar />
          <main className="sp-main-stage">
            <div className={`sp-page-panel ${queueOpen ? 'has-queue' : ''}`}>
              <RouteView />
              <QueueDrawer />
            </div>
            <MiniPlayer />
          </main>
        </div>
      </div>
      <AnimatePresence>
        {fullscreenOpen ? <FullscreenPlayer key="fs" /> : null}
      </AnimatePresence>
      <SearchOverlay />
      <div ref={portalRef} className="sp-portal-host" />
      <DialogHost />
      <ContextMenuHost />
      <ToastDeck />
      <div className="sp-native-recovery" aria-hidden="true" />
      <span className="sp-sr-only" data-platform={adapters.platform.getInfo().name} />
    </div>
  );
}

function rotateHue(hex: string, deg: number): string {
  if (!deg) return hex;
  const h = hex.replace('#', '');
  const n = parseInt(h.length === 3 ? h.split('').map((c) => c + c).join('') : h, 16);
  let r = ((n >> 16) & 255) / 255;
  let g = ((n >> 8) & 255) / 255;
  let b = (n & 255) / 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b);
  let hue = 0; let sat = 0; const light = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    sat = light > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) hue = (g - b) / d + (g < b ? 6 : 0);
    else if (max === g) hue = (b - r) / d + 2;
    else hue = (r - g) / d + 4;
    hue /= 6;
  }
  hue = (((hue * 360 + deg) % 360) + 360) % 360 / 360;
  const q = light < 0.5 ? light * (1 + sat) : light + sat - light * sat;
  const p = 2 * light - q;
  const hue2rgb = (t: number) => {
    if (t < 0) t += 1; if (t > 1) t -= 1;
    if (t < 1 / 6) return p + (q - p) * 6 * t;
    if (t < 1 / 2) return q;
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
    return p;
  };
  r = hue2rgb(hue + 1 / 3); g = hue2rgb(hue); b = hue2rgb(hue - 1 / 3);
  const to = (v: number) => Math.round(v * 255).toString(16).padStart(2, '0');
  return `#${to(r)}${to(g)}${to(b)}`;
}

function hexToRgb(hex: string): string {
  const h = hex.replace('#', '');
  const n = parseInt(h.length === 3 ? h.split('').map((c) => c + c).join('') : h, 16);
  return `${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}`;
}
