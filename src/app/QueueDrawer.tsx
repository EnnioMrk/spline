import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { useAdapters, usePrefersReducedMotion, useQueueState, useRuntime } from './context';
import { useEntityActions } from './actions';
import { useApp } from '../stores/app';
import { Icons } from '../ui/icons';
import { Cover, IconButton, EmptyState, Skeleton, Tooltip, OverlayScrollbar } from '../ui/primitives';
import { EASING, MOTIONS } from '../ui/motion';
import { formatDuration } from '../model/normalize';
import type { QueueItem } from '../model/types';
import { Portal } from '../ui/portal';

const ROW_H = 68;
const ROW_GAP = 6;

export function QueueDrawer() {
  const adapters = useAdapters();
  const queue = useQueueState();
  const actions = useEntityActions();
  const open = useApp((s) => s.queueOpen);
  const setOpen = useApp((s) => s.setQueueOpen);
  const reduced = usePrefersReducedMotion();
  const items = queue.next;
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const rowRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const [removing, setRemoving] = useState<{ queueId: string; index: number; collapsing: boolean } | null>(null);
  const [restoring, setRestoring] = useState<Set<string>>(new Set());
  const prevNextIds = useRef<Set<string>>(new Set());
  useEffect(() => {
    const ids = new Set(items.map((i) => i.queueId));
    const added: string[] = [];
    if (prevNextIds.current.size) {
      ids.forEach((id) => { if (!prevNextIds.current.has(id)) added.push(id); });
    }
    prevNextIds.current = ids;
    if (added.length) {
      setRestoring((cur) => new Set([...cur, ...added]));
      const t = window.setTimeout(() => {
        setRestoring((cur) => {
          const next = new Set(cur);
          added.forEach((id) => next.delete(id));
          return next;
        });
      }, 420);
      return () => window.clearTimeout(t);
    }
  }, [items]);
  const [drag, setDrag] = useState<{
    from: number;
    to: number;
    item: QueueItem;
    pointerY: number;
    grabOffset: number;
    cardLeft: number;
    cardTop: number;
    cardWidth: number;
    listTop: number;
    listLeft: number;
  } | null>(null);
  const dragRef = useRef(drag);
  dragRef.current = drag;

  const scrollToCurrent = useCallback(() => {
    const el = scrollRef.current;
    const current = queue.current;
    if (!el || !current) return;
    const row = rowRefs.current.get(`current-${current.queueId}`);
    if (!row) return;
    const rowRect = row.getBoundingClientRect();
    const listRect = el.getBoundingClientRect();
    const relativeTop = rowRect.top - listRect.top + el.scrollTop;
    const top = relativeTop - (el.clientHeight - ROW_H) / 2;
    el.scrollTo({ top: Math.max(0, top), behavior: reduced ? 'auto' : 'smooth' });
  }, [queue.current, reduced]);

  useEffect(() => {
    if (!open) return;
    const t = window.setTimeout(scrollToCurrent, 60);
    return () => window.clearTimeout(t);
  }, [open, queue.current?.queueId, scrollToCurrent]);

  const onRemove = (queueId: string, index: number) => {
    if (removing) return;
    const item = index === -1 ? queue.current?.track : queue.next[index]?.track;
    if (!item) return;
    setRemoving({ queueId, index, collapsing: false });
    const t1 = window.setTimeout(() => {
      setRemoving((r) => (r && r.queueId === queueId ? { ...r, collapsing: true } : r));
    }, MOTIONS.queueRemoveShift.delay);
    const t2 = window.setTimeout(() => {
      if (index === -1) {
        // Removing the current track skips forward.
        adapters.player.next();
      } else {
        actions.removeQueueItem(queueId, item, index);
      }
      setRemoving(null);
    }, MOTIONS.queueRemoveShift.delay + MOTIONS.queueRemoveShift.duration);
    return () => { window.clearTimeout(t1); window.clearTimeout(t2); };
  };

  const startDrag = (e: React.PointerEvent, index: number, item: QueueItem) => {
    if (!queue.canReorder || removing) return;
    e.preventDefault();
    e.stopPropagation();
    const scroller = scrollRef.current;
    const rowEl = rowRefs.current.get(item.queueId);
    if (!scroller || !rowEl) return;
    const cardRect = rowEl.getBoundingClientRect();
    const listRect = scroller.getBoundingClientRect();
    const state = {
      from: index,
      to: index,
      item,
      pointerY: e.clientY,
      grabOffset: e.clientY - cardRect.top,
      cardLeft: cardRect.left,
      cardTop: cardRect.top,
      cardWidth: cardRect.width,
      listTop: listRect.top,
      listLeft: listRect.left
    };
    setDrag(state);
    let raf = 0;
    let lastY = e.clientY;
    let scrollSpeed = 0;

    const computeTo = () => {
      const d = dragRef.current;
      if (!d) return;
      const scrollerEl = scrollRef.current;
      if (!scrollerEl) return;
      const rect = scrollerEl.getBoundingClientRect();
      const indicatorY = lastY - rect.top + scrollerEl.scrollTop;
      const rowRect = rowEl.getBoundingClientRect();
      const baseTop = rowRect.top - rect.top + scrollerEl.scrollTop;
      const delta = Math.round((indicatorY - (baseTop + ROW_H / 2)) / (ROW_H + ROW_GAP));
      const to = Math.max(0, Math.min(items.length - 1, index + delta));
      if (to !== d.to) setDrag({ ...d, to });
    };
    const autoScroll = () => {
      const scrollerEl = scrollRef.current;
      if (!scrollerEl) return;
      const rect = scrollerEl.getBoundingClientRect();
      const edge = 48;
      let speed = 0;
      if (lastY < rect.top + edge) speed = -Math.min(18, ((rect.top + edge - lastY) / edge) * 18);
      else if (lastY > rect.bottom - edge) speed = Math.min(18, ((lastY - (rect.bottom - edge)) / edge) * 18);
      scrollSpeed = speed;
      if (speed !== 0) {
        scrollerEl.scrollTop += speed;
        computeTo();
      }
      raf = requestAnimationFrame(autoScroll);
    };
    raf = requestAnimationFrame(autoScroll);

    const onMove = (ev: PointerEvent) => {
      lastY = ev.clientY;
      setDrag((d) => (d ? { ...d, pointerY: ev.clientY } : d));
      computeTo();
    };
    const finish = (commit: boolean) => {
      cancelAnimationFrame(raf);
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('keydown', onKey, true);
      const d = dragRef.current;
      setDrag(null);
      if (!commit || !d || d.to === d.from) return;
      const ok = adapters.queue.reorder(d.from, d.to);
      if (!ok) actions.toast('Could not reorder queue', undefined, 'error');
    };
    const onUp = () => finish(true);
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') {
        ev.preventDefault();
        ev.stopPropagation();
        finish(false);
      }
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('keydown', onKey, true);
  };

  const renderRow = (item: QueueItem, index: number, isCurrent: boolean, keyPrefix: string) => {
    const key = `${keyPrefix}-${item.queueId}`;
    const isRemoving = removing?.queueId === item.queueId;
    const isCollapsing = isRemoving && removing?.collapsing;
    const from = drag?.from ?? -1;
    const to = drag?.to ?? -1;
    const draggingThis = drag && !isCurrent && from === index;
    let shift = 0;
    if (drag && !isCurrent) {
      if (from < to && index > from && index <= to) shift = -(ROW_H + ROW_GAP);
      if (from > to && index >= to && index < from) shift = ROW_H + ROW_GAP;
    }
    return (
      <motion.div
        key={key}
        ref={(el: HTMLDivElement | null) => {
          if (el) rowRefs.current.set(isCurrent ? `current-${item.queueId}` : item.queueId, el);
          else rowRefs.current.delete(isCurrent ? `current-${item.queueId}` : item.queueId);
        }}
        className={`sp-queue-row-wrap ${isRemoving ? 'is-removing' : ''} ${isCollapsing ? 'is-collapsing' : ''} ${restoring.has(item.queueId) ? 'is-restoring' : ''}`}
        style={{
          height: isCollapsing ? 0 : ROW_H,
          marginBottom: isCollapsing ? 0 : ROW_GAP,
          opacity: draggingThis ? 0.35 : 1,
          transition: reduced ? 'none' : `height ${MOTIONS.queueRemoveShift.duration}ms ${EASING.calm} ${MOTIONS.queueRemoveShift.delay}ms, margin-bottom ${MOTIONS.queueRemoveShift.duration}ms ${EASING.calm} ${MOTIONS.queueRemoveShift.delay}ms`
        }}
        initial={false}
        animate={shift ? { y: shift } : { y: 0 }}
        transition={{ duration: MOTIONS.queueDrag.duration / 1000, ease: EASING.dragMove }}
      >
        <div className={`sp-queue-row-inner ${isCurrent ? 'is-current' : ''}`}>
          <button
            type="button"
            className="sp-queue-row sp-queue-row-button"
            onClick={() => adapters.player.playUri(item.track.uri, queue.contextUri || undefined)}
            onContextMenu={(e) => {
              e.preventDefault();
              actions.openTrackMenu(item.track, undefined, { x: e.clientX, y: e.clientY });
            }}
          >
            <Cover src={item.track.cover} size={48} radius={8} />
            <div className="sp-queue-meta">
              <div className="sp-queue-title">{item.track.name}</div>
              <div className="sp-queue-artist">
                {item.track.explicit && <span className="sp-explicit">E</span>}
                {item.track.artists.map((a) => a.name).join(', ')}
              </div>
            </div>
            <span className="sp-queue-duration">{formatDuration(item.track.durationMs)}</span>
          </button>
          {queue.canReorder ? (
            <button
              type="button"
              className="sp-queue-grip"
              aria-label={`Reorder ${item.track.name}`}
              onPointerDown={(e) => startDrag(e, index, item)}
            >
              <Icons.grip size={16} />
            </button>
          ) : null}
          <button
            type="button"
            className="sp-queue-remove"
            aria-label={`Remove ${item.track.name} from queue`}
            onClick={() => onRemove(item.queueId, isCurrent ? -1 : index)}
          >
            <Icons.close size={16} />
          </button>
        </div>
      </motion.div>
    );
  };

  const dragItem = drag ? drag.item : null;
  const dragCardTop = drag ? drag.listTop + (drag.pointerY - drag.listTop) - drag.grabOffset : 0;

  return (
    <aside className={`sp-queue-drawer ${open ? 'is-open' : ''}`} aria-label="Queue" aria-hidden={!open}>
      <div className="sp-queue-header">
        <div className="sp-queue-header-text">
          <h2 className="sp-queue-title-main">Queue</h2>
          <span className="sp-queue-context">{(queue.previous.length + (queue.current ? 1 : 0) + queue.next.length)} tracks</span>
        </div>
        <div className="sp-queue-header-actions">
          <button
            type="button"
            className={`sp-queue-action-btn ${adapters.player.getState().shuffle ? 'is-active' : ''}`}
            aria-label="Shuffle"
            aria-pressed={adapters.player.getState().shuffle}
            title="Shuffle"
            onClick={() => adapters.player.setShuffle(!adapters.player.getState().shuffle)}
          >
            <Icons.shuffle size={18} />
          </button>
          <button
            type="button"
            className={`sp-queue-action-btn ${adapters.player.getState().repeat !== 'off' ? 'is-active' : ''}`}
            aria-label="Repeat"
            title="Repeat"
            onClick={() => {
              const cur = adapters.player.getState().repeat;
              adapters.player.setRepeat(cur === 'off' ? 'context' : cur === 'context' ? 'track' : 'off');
            }}
          >
            {adapters.player.getState().repeat === 'track' ? <Icons.repeatOne size={18} /> : <Icons.repeat size={18} />}
          </button>
          <button
            type="button"
            className="sp-queue-action-btn"
            aria-label="Clear queue"
            title="Clear queue"
            disabled={items.length === 0}
            onClick={() => {
              for (const it of [...items]) adapters.queue.remove(it.queueId);
              actions.toast('Queue cleared', undefined, 'success');
            }}
          >
            <Icons.trash size={18} />
          </button>
        </div>
      </div>
      <div ref={scrollRef} className="sp-queue-scroll">
        {queue.loading ? (
          <div className="sp-queue-skeleton">
            {Array.from({ length: 6 }).map((_, i) => (
              <div key={i} className="sp-queue-skel-row">
                <Skeleton width={48} height={48} radius={8} />
                <div style={{ flex: 1 }}>
                  <Skeleton width="60%" height={14} />
                  <Skeleton width="35%" height={12} style={{ marginTop: 8 }} />
                </div>
              </div>
            ))}
          </div>
        ) : !queue.current && items.length === 0 ? (
          <EmptyState icon="queue" title="Queue is empty" description="Play something or add tracks to the queue." />
        ) : (
          <>
            {queue.current ? (
              <>
                <div className="sp-queue-section-label">Now playing</div>
                {renderRow(queue.current, -1, true, 'current')}
              </>
            ) : null}
            {items.length > 0 ? (
              <>
                <div className="sp-queue-section-label">Next up</div>
                {items.map((item, index) => renderRow(item, index, false, 'next'))}
              </>
            ) : queue.current ? (
              <div className="sp-queue-end">End of queue</div>
            ) : null}
          </>
        )}
      </div>
      <OverlayScrollbar targetRef={scrollRef} />
      {open && dragItem ? (
        <Portal>
          <div
            className="sp-queue-floating"
            style={{ position: 'fixed', left: drag!.cardLeft, top: dragCardTop, width: drag!.cardWidth, zIndex: 2147483500, pointerEvents: 'none' }}
          >
            <div className="sp-queue-row sp-floating-card">
              <Cover src={dragItem.track.cover} size={48} radius={8} />
              <div className="sp-queue-meta">
                <div className="sp-queue-title">{dragItem.track.name}</div>
                <div className="sp-queue-artist">{dragItem.track.artists.map((a) => a.name).join(', ')}</div>
              </div>
              <span className="sp-queue-duration">{formatDuration(dragItem.track.durationMs)}</span>
            </div>
          </div>
        </Portal>
      ) : null}
    </aside>
  );
}
