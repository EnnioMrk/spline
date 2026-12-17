import { useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { useAdapters, usePrefersReducedMotion } from './context';
import { useEntityActions } from './actions';
import { useApp } from '../stores/app';
import { Icons } from '../ui/icons';
import { Cover, Skeleton, ExplicitBadge, Tooltip, OverlayScrollbar } from '../ui/primitives';
import { EASING, MOTIONS, SPRINGS } from '../ui/motion';
import { formatDuration } from '../model/normalize';
import type { SearchItem } from '../model/types';

const FILTERS = [
  { id: 'all', label: 'All' },
  { id: 'songs', label: 'Songs' },
  { id: 'artists', label: 'Artists' },
  { id: 'albums', label: 'Albums' },
  { id: 'playlists', label: 'Playlists' },
  { id: 'users', label: 'Users' }
];

const FILTER_ICONS: Record<string, keyof typeof Icons> = { all: 'grid', songs: 'music', artists: 'user', albums: 'disc', playlists: 'playlist', users: 'users' };
const ROW_H = 64;
const ROW_GAP = 6;

export function SearchOverlay() {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const open = useApp((s) => s.searchOpen);
  const setOpen = useApp((s) => s.setSearchOpen);
  const settings = useApp((s) => s.settings);
  const reduced = usePrefersReducedMotion();
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState('all');
  const [items, setItems] = useState<SearchItem[]>([]);
  const [partial, setPartial] = useState<string | undefined>();
  const [status, setStatus] = useState<'idle' | 'loading' | 'done' | 'error'>('idle');
  const [history, setHistory] = useState(() => adapters.search.getHistory());
  const [hidden, setHidden] = useState(false);
  const closedAtRef = useRef(0);
  const queryRef = useRef('');
  queryRef.current = query;
  const statusRef = useRef(status);
  statusRef.current = status;
  const inputRef = useRef<HTMLInputElement | null>(null);
  const panelRef = useRef<HTMLDivElement | null>(null);
  const resultsScrollRef = useRef<HTMLDivElement | null>(null);
  const abortRef = useRef<AbortController | null>(null);
  const reqRef = useRef(0);
  const [origin, setOrigin] = useState({ x: 0, y: 0, width: 0, height: 0 });
  const [target, setTarget] = useState({ x: 64, y: 60, width: 660, height: 54 });
  const [scrollState, setScrollState] = useState({ top: 0, height: 420, client: 420 });
  useEffect(() => {
    if (resultsScrollRef.current) resultsScrollRef.current.scrollTop = 0;
    setScrollState((sc) => ({ ...sc, top: 0 }));
  }, [query, filter, status]);

  const capabilities = adapters.platform.getInfo().capabilities;
  const filters = FILTERS.filter((f) => f.id !== 'users' || capabilities.userSearch !== false);

  const updateTarget = useCallback(() => {
    const vw = window.innerWidth;
    const left = 58;
    const right = 6;
    const w = Math.max(240, Math.min(660, vw - 72));
    const x = left + (vw - left - right - w) / 2;
    setTarget({ x, y: 6 + 54, width: w, height: 54 });
  }, []);

  useEffect(() => {
    updateTarget();
    window.addEventListener('resize', updateTarget);
    return () => window.removeEventListener('resize', updateTarget);
  }, [updateTarget]);

  const originRect = () => {
    const stored = (window as any).__spSearchOrigin;
    const el = document.getElementById('sp-sidebar-search');
    if (stored) return stored as { x: number; y: number; width: number; height: number };
    if (el) {
      const r = el.getBoundingClientRect();
      return { x: r.left, y: r.top, width: r.width, height: r.height };
    }
    return { x: 12, y: 78, width: 44, height: 36 };
  };

  useEffect(() => {
    if (!open) return;
    setOrigin(originRect());
    updateTarget();
    const elapsed = Date.now() - closedAtRef.current;
    if (closedAtRef.current && elapsed > 60000) {
      setQuery('');
      setItems([]);
      setStatus('idle');
    }
    setHistory(adapters.search.getHistory());
    const t = window.setTimeout(() => {
      inputRef.current?.focus();
      inputRef.current?.select();
    }, 40);
    return () => window.clearTimeout(t);
  }, [open, adapters, updateTarget]);

  useEffect(() => {
    if (open) return;
    if (closedAtRef.current === 0) closedAtRef.current = Date.now();
  }, [open]);

  useEffect(() => {
    if (open) {
      return;
    }
    // Closing stores time for the 60-second retention rule.
    if (status !== 'idle') {
      const id = window.setTimeout(() => {}, 0);
      window.clearTimeout(id);
    }
  }, [open, status]);

  const close = useCallback(() => {
    const q = queryRef.current.trim();
    const st = statusRef.current;
    if (q && (st === 'done' || st === 'error')) {
      adapters.search.addHistory(q);
      setHistory(adapters.search.getHistory());
    }
    closedAtRef.current = Date.now();
    abortRef.current?.abort();
    setOpen(false);
  }, [adapters, setOpen]);

  const runSearch = useCallback(async (q: string, f: string) => {
    const trimmed = q.trim();
    if (!trimmed) {
      setItems([]); setStatus('idle'); setPartial(undefined);
      return;
    }
    abortRef.current?.abort();
    const ctrl = new AbortController();
    abortRef.current = ctrl;
    const id = ++reqRef.current;
    setStatus('loading');
    setPartial(undefined);
    try {
      const res = await adapters.search.search(trimmed, f, ctrl.signal);
      if (id !== reqRef.current || ctrl.signal.aborted) return;
      setItems(res.items);
      setPartial(res.partialWarning);
      setStatus('done');
    } catch (e: any) {
      if (id !== reqRef.current || ctrl.signal.aborted) return;
      setStatus('error');
    }
  }, [adapters]);

  useEffect(() => {
    if (!open) return;
    const q = query;
    if (!q.trim()) {
      abortRef.current?.abort();
      setItems([]);
      setStatus('idle');
      setPartial(undefined);
      return;
    }
    const t = window.setTimeout(() => { runSearch(q, filter); }, 320);
    return () => window.clearTimeout(t);
  }, [query, filter, open, runSearch]);

  // Periodically clear the retained query after 60 seconds while closed.
  useEffect(() => {
    if (open) return;
    const id = window.setInterval(() => {
      if (closedAtRef.current && Date.now() - closedAtRef.current > 60000 && queryRef.current) {
        setQuery('');
        setItems([]);
        setStatus('idle');
      }
    }, 5000);
    return () => window.clearInterval(id);
  }, [open]);

  // Outside click closes except the sidebar, a menu, or the panel itself.
  // The overlay is inside a shadow root, so window events retarget to the host
  // element. Resolve the real target through composedPath().
  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      const path = typeof e.composedPath === 'function' ? e.composedPath() : [];
      const panel = panelRef.current;
      if (panel && (path.includes(panel) || panel.contains(e.target as Node))) return;
      const origin = (path[0] ?? e.target) as HTMLElement | null;
      if (origin?.closest?.('.sp-rail')) return;
      if (origin?.closest?.('.sp-menu')) return;
      close();
    };
    window.addEventListener('pointerdown', onDown, true);
    return () => window.removeEventListener('pointerdown', onDown, true);
  }, [open, close]);

  const onPick = (item: SearchItem) => {
    adapters.search.addHistory(query, item);
    setHistory(adapters.search.getHistory());
    actions.openItem(item);
    close();
  };

  const listScroll = (el: HTMLDivElement) => {
    setScrollState((s) => (s.top === el.scrollTop && s.client === el.clientHeight ? s : { top: el.scrollTop, client: el.clientHeight, height: s.height }));
  };

  const listHeight = Math.max(1, items.length * (ROW_H + ROW_GAP) - ROW_GAP);
  useEffect(() => {
    setScrollState((s) => ({ ...s, height: listHeight }));
  }, [listHeight]);

  const startIdx = Math.max(0, Math.floor(scrollState.top / (ROW_H + ROW_GAP)) - 2);
  const visibleCount = Math.ceil(scrollState.client / (ROW_H + ROW_GAP)) + 4;
  const visible = items.slice(startIdx, startIdx + visibleCount);
  const canScrollTop = scrollState.top > 4;
  const canScrollBottom = scrollState.top + scrollState.client < listHeight - 4;

  const morph = settings.popupMorph && settings.searchMode === 'morph' && !reduced;
  const slide = !morph && !reduced;
  const dimMotion = reduced ? { duration: 0 } : { duration: MOTIONS.searchDim.duration / 1000, ease: EASING.swift };
  const barInitial = morph
    ? { left: origin.x, top: origin.y, width: origin.width, height: origin.height, borderRadius: 9, opacity: 1 }
    : slide
      ? { left: target.x, top: target.y - 12, width: target.width, height: target.height, borderRadius: 8, opacity: 0, scale: 0.99 }
      : { left: target.x, top: target.y, width: target.width, height: target.height, borderRadius: 8, opacity: 0 };
  const barAnimate = { left: target.x, top: target.y, width: target.width, height: target.height, borderRadius: 8, opacity: 1, scale: 1 };
  const barExit = morph
    ? { left: origin.x, top: origin.y, width: origin.width, height: origin.height, borderRadius: 9, opacity: 0, transition: { ...SPRINGS.popupMorph, opacity: { duration: 0.1, delay: 0.12 } } }
    : slide
      ? { opacity: 0, transition: { duration: 0.08 } }
      : { opacity: 0, transition: { duration: 0.08 } };

  const showIsland = status !== 'idle' || Boolean(query.trim());
  const historyEmpty = !history.recentQueries.length && !history.recentItems.length;

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          key="search-overlay"
          className="sp-search-layer"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0 }}
        >
          <motion.div
            className="sp-search-dim"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={dimMotion}
            aria-hidden="true"
          />
          <motion.div
            ref={panelRef}
            className="sp-search-panel"
            initial={barInitial}
            animate={barAnimate}
            exit={barExit}
            transition={reduced ? { duration: 0.001 } : morph ? { ...SPRINGS.popupMorph } : { duration: MOTIONS.searchSlide.duration / 1000, ease: EASING.swift }}
            style={{ position: 'fixed' }}
          >
            <motion.div
              className="sp-search-bar"
              initial={reduced || slide ? { opacity: 0 } : { opacity: 0, filter: 'blur(6px)' }}
              animate={{ opacity: 1, filter: 'blur(0px)' }}
              exit={{ opacity: 0, filter: reduced ? 'none' : 'blur(6px)', transition: { duration: MOTIONS.searchContentOut.duration / 1000, ease: EASING.easeIn } }}
              transition={reduced ? { duration: 0.01 } : { duration: MOTIONS.searchContentIn.duration / 1000, ease: EASING.easeOut, delay: open ? MOTIONS.searchContentIn.delay / 1000 : 0 }}
            >
              <span className="sp-search-icon-box">
                <AnimatePresence mode="wait" initial={false}>
                  {status === 'loading' ? (
                    <motion.span key="spin" initial={{ opacity: 0, scale: 0.8 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.8 }} transition={{ duration: MOTIONS.searchIcon.duration / 1000 }}>
                      <Icons.loader size={17} className="sp-spin sp-search-spinner" />
                    </motion.span>
                  ) : (
                    <motion.span key="search" initial={{ opacity: 0, scale: 0.8 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.8 }} transition={{ duration: MOTIONS.searchIcon.duration / 1000 }}>
                      <Icons.search size={19} />
                    </motion.span>
                  )}
                </AnimatePresence>
              </span>
              <input
                ref={inputRef}
                className="sp-search-input"
                value={query}
                placeholder="What do you want to listen to?"
                aria-label="Search"
                spellCheck={false}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Escape') { e.preventDefault(); close(); }
                  if (e.key === 'Enter' && items.length && status === 'done') {
                    e.preventDefault();
                    onPick(items[0]);
                  }
                }}
              />
              <AnimatePresence>
                {query ? (
                  <motion.button
                    type="button"
                    className="sp-search-clear"
                    aria-label="Clear query"
                    initial={{ scale: 0.85, opacity: 0 }}
                    animate={{ scale: 1, opacity: 1 }}
                    exit={{ scale: 0.85, opacity: 0 }}
                    transition={{ duration: MOTIONS.searchClear.duration / 1000 }}
                    onClick={() => { setQuery(''); inputRef.current?.focus(); }}
                  >
                    <Icons.close size={16} />
                  </motion.button>
                ) : null}
              </AnimatePresence>
            </motion.div>

            <AnimatePresence>
              {showIsland && (
                <motion.div
                  className="sp-search-island"
                  initial={{ opacity: 0, height: 8 }}
                  animate={{ opacity: 1, height: 'auto' }}
                  exit={{ opacity: 0, height: 8, transition: { duration: 0.08 } }}
                  transition={reduced ? { duration: 0.001 } : morph ? { ...SPRINGS.popupMorph } : { duration: MOTIONS.searchSlide.duration / 1000, ease: EASING.swift }}
                >
                  <motion.div
                    className="sp-search-island-inner"
                    initial={reduced ? { opacity: 0 } : { opacity: 0, filter: 'blur(6px)' }}
                    animate={{ opacity: 1, filter: 'blur(0px)' }}
                    exit={{ opacity: 0, filter: reduced ? 'none' : 'blur(6px)', transition: { duration: MOTIONS.searchContentOut.duration / 1000, ease: EASING.easeIn } }}
                    transition={reduced ? { duration: 0.01 } : { duration: MOTIONS.searchContentIn.duration / 1000, ease: EASING.easeOut, delay: MOTIONS.searchContentIn.delay / 1000 }}
                  >
                    <div className="sp-search-filters" role="tablist" aria-label="Search filters">
                      {filters.map((f) => {
                        const active = filter === f.id;
                        return (
                          <button
                            key={f.id}
                            type="button"
                            role="tab"
                            aria-selected={active}
                            className={`sp-search-filter ${active ? 'is-active' : ''}`}
                            onClick={() => setFilter(f.id)}
                          >
                            {active && <motion.span layoutId="search-filter-pill" className="sp-search-filter-pill" transition={SPRINGS.searchFilter} />}
                            <motion.span
                              key={active ? 'on' : 'off'}
                              className="sp-search-filter-label"
                              initial={active ? { y: 4, opacity: 0, filter: reduced ? 'none' : 'blur(2px)' } : false}
                              animate={{ y: 0, opacity: 1, filter: 'blur(0px)' }}
                              transition={{ duration: MOTIONS.filterLabel.duration / 1000 }}
                            >
                              {(() => { const Ic = Icons[FILTER_ICONS[f.id] || 'search']; return <Ic size={15} />; })()}
                              <span>{f.label}</span>
                            </motion.span>
                          </button>
                        );
                      })}
                    </div>

                    {partial ? (
                      <div className="sp-search-partial">
                        <Icons.info size={14} />
                        <span>{partial}</span>
                      </div>
                    ) : null}

                    <div className={`sp-search-results-wrap ${canScrollTop ? 'can-scroll-top' : ''} ${canScrollBottom ? 'can-scroll-bottom' : ''}`}>
                      {status === 'loading' ? (
                        <div className="sp-search-skeleton">
                          {Array.from({ length: 5 }).map((_, i) => (
                            <div key={i} className="sp-search-skel-row">
                              <Skeleton width={56} height={56} radius={8} />
                              <div style={{ flex: 1 }}>
                                <Skeleton width="45%" height={14} />
                                <Skeleton width="30%" height={12} style={{ marginTop: 9 }} />
                              </div>
                            </div>
                          ))}
                        </div>
                      ) : status === 'error' ? (
                        <div className="sp-search-state">
                          <Icons.alert size={22} />
                          <div className="sp-search-state-title">Search is not available right now</div>
                          <button type="button" className="sp-btn sp-btn-secondary sp-btn-sm" onClick={() => runSearch(query, filter)}>
                            <Icons.retry size={14} /> Try again
                          </button>
                        </div>
                      ) : status === 'done' && items.length === 0 ? (
                        <div className="sp-search-state">
                          <Icons.searchX size={22} />
                          <div className="sp-search-state-title">No results for "{query.trim()}"</div>
                          <div className="sp-search-state-desc">Check the spelling or try a different search.</div>
                        </div>
                      ) : status === 'done' ? (
                        <div className="sp-search-results" data-scroll="true">
                          <div ref={resultsScrollRef} className="sp-search-results-scroll" onScroll={(e) => listScroll(e.currentTarget)}>
                            <div className="sp-search-results-total" style={{ height: listHeight }}>
                              {visible.map((item, vi) => {
                                const index = startIdx + vi;
                                return (
                                  <SearchRow
                                    key={`${item.type}-${item.id}`}
                                    item={item}
                                    style={{ transform: `translateY(${index * (ROW_H + ROW_GAP)}px)` }}
                                    onPick={() => onPick(item)}
                                    onMenu={(x, y) => actions.openSearchItemMenu(item, { x, y })}
                                  />
                                );
                              })}
                            </div>
                          </div>
                          <div className="sp-search-masks" aria-hidden="true" />
                          <OverlayScrollbar targetRef={resultsScrollRef} />
                        </div>
                      ) : null}
                    </div>
                  </motion.div>
                </motion.div>
              )}
            </AnimatePresence>

            {!query.trim() && (
              <motion.div
                className="sp-search-island sp-search-history"
                initial={{ opacity: 0, height: 8 }}
                animate={{ opacity: 1, height: 'auto' }}
                exit={{ opacity: 0, height: 8, transition: { duration: 0.08 } }}
                transition={reduced ? { duration: 0.001 } : morph ? { ...SPRINGS.popupMorph } : { duration: MOTIONS.searchSlide.duration / 1000, ease: EASING.swift }}
              >
                <motion.div
                  className="sp-search-island-inner"
                  initial={reduced ? { opacity: 0 } : { opacity: 0, filter: 'blur(6px)' }}
                  animate={{ opacity: 1, filter: 'blur(0px)' }}
                  exit={{ opacity: 0, filter: reduced ? 'none' : 'blur(6px)', transition: { duration: MOTIONS.searchContentOut.duration / 1000 } }}
                  transition={reduced ? { duration: 0.01 } : { duration: MOTIONS.searchContentIn.duration / 1000, ease: EASING.easeOut, delay: MOTIONS.searchContentIn.delay / 1000 }}
                >
                  {historyEmpty ? (
                    <div className="sp-search-state sp-search-history-hint">
                      <div className="sp-search-state-desc">Type to search Spotify for songs, artists, albums, and playlists.</div>
                    </div>
                  ) : (
                    <>
                      {history.recentQueries.length > 0 && (
                        <div className="sp-history-group">
                          <div className="sp-history-head">
                            <span>Recent searches</span>
                            <button type="button" className="sp-link" onClick={() => { adapters.search.clearHistory(); setHistory(adapters.search.getHistory()); }}>Clear</button>
                          </div>
                          <div className="sp-history-chips">
                            {history.recentQueries.map((q) => (
                              <button key={q} type="button" className="sp-history-chip" onClick={() => { setQuery(q); }}>
                                <Icons.history size={14} /> {q}
                              </button>
                            ))}
                          </div>
                        </div>
                      )}
                      {history.recentItems.length > 0 && (
                        <div className="sp-history-group">
                          <div className="sp-history-head"><span>Recent items</span></div>
                          <div className="sp-search-results-simple">
                            {history.recentItems.map((item) => (
                              <SearchRow
                                key={`hist-${item.type}-${item.id}`}
                                item={item}
                                onClick={() => { setQuery(item.title); }}
                                onPick={() => { onPick(item); }}
                                onMenu={(x, y) => actions.openSearchItemMenu(item, { x, y })}
                              />
                            ))}
                          </div>
                        </div>
                      )}
                    </>
                  )}
                </motion.div>
              </motion.div>
            )}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

function SearchRow({
  item, style, onPick, onMenu, onClick
}: {
  item: SearchItem;
  style?: CSSProperties;
  onPick: () => void;
  onMenu: (x: number, y: number) => void;
  onClick?: () => void;
}) {
  return (
    <div
      className="sp-search-row"
      style={{ position: style ? 'absolute' : 'relative', top: 0, left: 0, right: 0, height: ROW_H, ...style }}
      role="button"
      tabIndex={0}
      onClick={() => (onClick ? onClick() : onPick())}
      onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); onClick ? onClick() : onPick(); } }}
      onContextMenu={(e) => {
        e.preventDefault();
        onMenu(e.clientX, e.clientY);
      }}
    >
      <div className="sp-search-row-left">
        <Cover src={item.cover} size={48} radius={8} round={item.round} />
        <div className="sp-search-row-meta">
          <div className="sp-search-row-title">
            {item.explicit ? <ExplicitBadge size="md" /> : null}
            <span>{item.title}</span>
          </div>
          <div className="sp-search-row-sub">{item.subtitle}</div>
        </div>
      </div>
      <div className="sp-search-row-right">
        {item.durationMs ? <span className="sp-search-row-duration">{formatDuration(item.durationMs)}</span> : null}
        <button
          type="button"
          className="sp-search-row-more"
          aria-label={`More options for ${item.title}`}
          onClick={(e) => {
            e.stopPropagation();
            const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
            onMenu(r.right - 4, r.bottom + 4);
          }}
        >
          <Icons.more size={20} />
        </button>
      </div>
    </div>
  );
}
