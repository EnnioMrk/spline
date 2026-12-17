import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { AnimatePresence, motion, useMotionValue, useSpring } from 'framer-motion';
import { Icons } from '../ui/icons';
import { DURATION, EASING, MOTIONS, SPRINGS } from '../ui/motion';
import { Portal } from '../ui/portal';
import type { MenuItem, Toast } from '../model/types';
import { useApp } from '../stores/app';

function eventInside(e: Event, node: Node | null): boolean {
  if (!node) return false;
  const path = typeof (e as any).composedPath === 'function' ? ((e as any).composedPath() as EventTarget[]) : [];
  if (path.includes(node)) return true;
  return node.contains(e.target as Node);
}

export function useOnClickOutside(ref: React.RefObject<HTMLElement | null>, active: boolean, onClose: () => void) {
  useEffect(() => {
    if (!active) return;
    const onDown = (e: MouseEvent) => {
      if (eventInside(e, ref.current)) return;
      onClose();
    };
    window.addEventListener('mousedown', onDown);
    return () => window.removeEventListener('mousedown', onDown);
  }, [ref, active, onClose]);
}

export interface MenuPanelProps {
  items: MenuItem[];
  x: number;
  y: number;
  onClose: () => void;
  minWidth?: number;
  maxWidth?: number;
  submenu?: boolean;
}

export function MenuPanel({ items, x, y, onClose, minWidth = 160, maxWidth = 300, submenu }: MenuPanelProps) {
  const ref = useRef<HTMLDivElement | null>(null);
  const [openSub, setOpenSub] = useState<string | null>(null);
  const [pos, setPos] = useState({ left: x, top: y, flipY: false });
  useLayoutEffect(() => {
    const el = ref.current;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const w = el?.offsetWidth || minWidth;
    const h = el?.offsetHeight || items.length * 32 + 12;
    let left = x;
    let top = y;
    let flipY = false;
    if (left + w > vw - 8) left = Math.max(8, vw - w - 8);
    if (left < 8) left = 8;
    if (top + h > vh - 8) {
      const above = y - h;
      if (above > 8) { top = above; flipY = true; } else { top = Math.max(8, vh - h - 8); flipY = true; }
    }
    setPos({ left, top, flipY });
  }, [x, y, items.length, minWidth]);
  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (eventInside(e, ref.current)) return;
      onClose();
    };
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') { e.stopPropagation(); onClose(); }
    };
    const onScroll = () => onClose();
    window.addEventListener('mousedown', onDown);
    window.addEventListener('keydown', handleKeyDown, true);
    window.addEventListener('resize', onScroll);
    window.addEventListener('scroll', onScroll, true);
    return () => {
      window.removeEventListener('mousedown', onDown);
      window.removeEventListener('keydown', handleKeyDown, true);
      window.removeEventListener('resize', onScroll);
      window.removeEventListener('scroll', onScroll, true);
    };
  }, [onClose]);

  return (
    <motion.div
      ref={ref}
      className={`sp-menu sp-menu-surface ${submenu ? 'sp-submenu' : ''}`}
      role="menu"
      style={{ position: 'fixed', left: pos.left, top: pos.top, minWidth, maxWidth, zIndex: submenu ? 2147483602 : 2147483601 }}
      initial={{ opacity: 0, scale: 0.96, y: pos.flipY ? 2 : -2 }}
      animate={{ opacity: 1, scale: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.96, y: pos.flipY ? 2 : -2 }}
      transition={{ duration: MOTIONS.dropdown.duration / 1000, ease: EASING.easeOut }}
    >
      {items.map((item, index) => (
        <div key={item.id || `${item.label}-${index}`} className="sp-menu-item-wrap">
          {item.separatorBefore && index > 0 && <div className="sp-menu-sep" />}
          <button
            type="button"
            role="menuitem"
            className={`sp-menu-row ${item.danger ? 'is-danger' : ''} ${item.disabled ? 'is-disabled' : ''}`}
            disabled={item.disabled}
            title={item.disabled ? item.disabledReason : undefined}
            onMouseEnter={(e) => {
              if (item.submenu) {
                const r = e.currentTarget.getBoundingClientRect();
                setOpenSub(item.id);
                (e.currentTarget as HTMLElement).dataset.subX = String(r.right + 4);
                (e.currentTarget as HTMLElement).dataset.subY = String(r.top);
              } else setOpenSub(null);
            }}
            onClick={() => {
              if (item.disabled || item.submenu) return;
              onClose();
              item.onSelect?.();
            }}
          >
            {item.icon ? <span className="sp-menu-icon">{renderMenuIcon(item.icon)}</span> : <span className="sp-menu-icon" />}
            <span className="sp-menu-label">{item.label}</span>
            {item.submenu ? <Icons.forward size={14} /> : null}
          </button>
          {item.submenu && openSub === item.id ? (
            <MenuPanel
              items={item.submenu}
              x={Number((ref.current?.querySelector(`[data-menu-id="${item.id}"]`) as HTMLElement)?.dataset?.x || x + 200)}
              y={y}
              onClose={() => { setOpenSub(null); onClose(); }}
              submenu
            />
          ) : null}
        </div>
      ))}
    </motion.div>
  );
}

function renderMenuIcon(name: string): ReactNode {
  const Icon = (Icons as any)[name];
  if (!Icon) return null;
  return <Icon size={16} />;
}

export function ContextMenuHost() {
  const menu = useApp((s) => s.contextMenu);
  const openContextMenu = useApp((s) => s.openContextMenu);
  return (
    <Portal>
      <AnimatePresence>
        {menu && menu.items.length > 0 ? (
          <MenuPanel key={`${menu.x}-${menu.y}`} items={menu.items} x={menu.x} y={menu.y} onClose={() => openContextMenu(null)} />
        ) : null}
      </AnimatePresence>
    </Portal>
  );
}

export function DropdownMenu({
  open, anchor, items, onClose, minWidth = 160
}: {
  open: boolean; anchor: { x: number; y: number } | null; items: MenuItem[]; onClose: () => void; minWidth?: number;
}) {
  return (
    <Portal>
      <AnimatePresence>
        {open && anchor && (
          <MenuPanel key={`${anchor.x}-${anchor.y}`} items={items} x={anchor.x} y={anchor.y} onClose={onClose} minWidth={Math.max(160, minWidth)} />
        )}
      </AnimatePresence>
    </Portal>
  );
}

export function Dialog({
  open, onClose, children, className = '', width, height, glass = true, blurBackdrop = true, label, labelledBy, closeOnBackdrop = true
}: {
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  className?: string;
  width?: number;
  height?: number;
  glass?: boolean;
  blurBackdrop?: boolean;
  label: string;
  labelledBy?: string;
  closeOnBackdrop?: boolean;
}) {
  const panelRef = useRef<HTMLDivElement | null>(null);
  const downRef = useRef<{ x: number; y: number } | null>(null);
  const previousFocus = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (!open) return;
    previousFocus.current = document.activeElement as HTMLElement;
    const timer = window.setTimeout(() => {
      const el = panelRef.current;
      if (!el) return;
      const focusable = el.querySelector<HTMLElement>('[data-autofocus], input, textarea, button, [tabindex]:not([tabindex="-1"])');
      (focusable || el).focus();
    }, 20);
    return () => {
      window.clearTimeout(timer);
      previousFocus.current?.focus?.();
    };
  }, [open]);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key !== 'Tab') return;
    const el = panelRef.current;
    if (!el) return;
    const nodes = Array.from(el.querySelectorAll<HTMLElement>('button:not([disabled]), input:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])')).filter((n) => n.offsetParent !== null || n === document.activeElement);
    if (!nodes.length) { e.preventDefault(); return; }
    const first = nodes[0];
    const last = nodes[nodes.length - 1];
    if (e.shiftKey && (document.activeElement === first || document.activeElement === el)) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  };

  return (
    <Portal>
      <AnimatePresence>
        {open && (
          <motion.div
            className="sp-dialog-layer"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: MOTIONS.dialogBackdrop.duration / 1000 }}
          >
            <div
              className={`sp-dialog-backdrop ${blurBackdrop ? 'has-blur' : ''}`}
              onPointerDown={(e) => { downRef.current = { x: e.clientX, y: e.clientY }; }}
              onPointerUp={(e) => {
                if (!closeOnBackdrop) return;
                if (e.target !== e.currentTarget) return;
                const d = downRef.current;
                if (!d) return;
                const dist = Math.hypot(e.clientX - d.x, e.clientY - d.y);
                if (dist < 6) onClose();
              }}
            />
            <motion.div
              ref={panelRef}
              role="dialog"
              aria-modal="true"
              aria-label={label}
              aria-labelledby={labelledBy}
              tabIndex={-1}
              className={`sp-dialog ${glass ? 'sp-glass' : ''} ${className}`}
              style={{ width, maxHeight: '85vh', maxWidth: '90vw' }}
              initial={{ y: 10, scale: 0.97, opacity: 0 }}
              animate={{ y: 0, scale: 1, opacity: 1 }}
              exit={{ y: 10, scale: 0.97, opacity: 0 }}
              transition={{ duration: MOTIONS.dialogPanel.duration / 1000, ease: EASING.calm }}
              onKeyDown={onKeyDown}
            >
              {children}
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </Portal>
  );
}

export function Tooltip({ label, children, side = 'top', disabled, sideOffset = 12 }: { label: string; children: ReactNode; side?: 'top' | 'bottom' | 'left' | 'right'; disabled?: boolean; sideOffset?: number }) {
  const [show, setShow] = useState(false);
  const [anchor, setAnchor] = useState({ x: 0, y: 0, mode: 'pointer' as 'pointer' | 'focus', side, rect: null as DOMRect | null });
  const [flip, setFlip] = useState<{ x: 'left' | 'right'; y: 'above' | 'below' }>({ x: 'left', y: 'above' });
  const timer = useRef<number | null>(null);
  const tipRef = useRef<HTMLDivElement | null>(null);
  const pointerRef = useRef({ x: 0, y: 0 });
  const mx = useMotionValue(0);
  const my = useMotionValue(0);
  const sx = useSpring(mx, SPRINGS.pointerFloat);
  const sy = useSpring(my, SPRINGS.pointerFloat);
  const clear = () => { if (timer.current) window.clearTimeout(timer.current); };
  const placePointer = (px: number, py: number) => {
    const el = tipRef.current;
    const w = el?.offsetWidth ?? 0;
    const h = el?.offsetHeight ?? 30;
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    let sideX: 'left' | 'right' = 'left';
    let left = px + 14 - w;
    if (left < 8) { sideX = 'right'; left = px - 14; }
    let sideY: 'above' | 'below' = 'above';
    let top = py - 12 - h;
    if (top < 8) { sideY = 'below'; top = py + 24; }
    left = Math.round(Math.min(Math.max(left, 8), Math.max(8, vw - w - 8)));
    top = Math.round(Math.min(Math.max(top, 8), Math.max(8, vh - h - 8)));
    setFlip((prev) => (prev.x === sideX && prev.y === sideY ? prev : { x: sideX, y: sideY }));
    return { left, top };
  };
  const open = (x: number, y: number, mode: 'pointer' | 'focus', rect: DOMRect | null = null) => {
    if (disabled || !label) return;
    pointerRef.current = { x, y };
    if (mode === 'pointer') {
      const p = placePointer(x, y);
      mx.set(p.left); my.set(p.top);
    }
    clear();
    timer.current = window.setTimeout(() => {
      setAnchor({ x, y, mode, side, rect });
      setShow(true);
    }, DURATION.tooltipDelay);
  };
  const close = () => { clear(); setShow(false); };
  useEffect(() => () => clear(), []);
  useLayoutEffect(() => {
    if (!show || anchor.mode !== 'pointer') return;
    const p = placePointer(pointerRef.current.x, pointerRef.current.y);
    mx.set(p.left); my.set(p.top);
    sx.jump(p.left); sy.jump(p.top);
  }, [show, anchor.mode, label]);
  useEffect(() => {
    if (!show) return;
    const hide = () => close();
    window.addEventListener('scroll', hide, true);
    window.addEventListener('resize', hide);
    return () => { window.removeEventListener('scroll', hide, true); window.removeEventListener('resize', hide); };
  }, [show]);
  return (
    <>
      <span
        className="sp-tooltip-anchor"
        onPointerEnter={(e) => { if (e.pointerType === 'mouse') open(e.clientX, e.clientY, 'pointer', e.currentTarget.getBoundingClientRect()); }}
        onPointerMove={(e) => {
          pointerRef.current = { x: e.clientX, y: e.clientY };
          if (!show) return;
          if (anchor.mode === 'pointer') {
            const p = placePointer(e.clientX, e.clientY);
            mx.set(p.left); my.set(p.top);
          }
        }}
        onPointerLeave={close}
        onFocus={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          open(r.left + r.width / 2, side === 'bottom' ? r.bottom + 8 : side === 'right' ? r.top + r.height / 2 : side === 'left' ? r.top + r.height / 2 : r.top - 8, 'focus', r);
        }}
        onBlur={close}
      >
        {children}
      </span>
      <Portal>
        <AnimatePresence>
          {show && (
            <motion.div
              ref={tipRef}
              className="sp-tooltip"
              role="tooltip"
              data-mode={anchor.mode}
              data-side={anchor.side}
              data-side-x={anchor.mode === 'pointer' ? flip.x : undefined}
              data-side-y={anchor.mode === 'pointer' ? flip.y : undefined}
              style={anchor.mode === 'pointer'
                ? { position: 'fixed', left: sx, top: sy }
                : anchor.side === 'right' && anchor.rect
                  ? { position: 'fixed', left: anchor.rect.right + sideOffset, top: anchor.rect.top + anchor.rect.height / 2, translateY: '-50%' }
                  : anchor.side === 'left' && anchor.rect
                    ? { position: 'fixed', left: anchor.rect.left - sideOffset, top: anchor.rect.top + anchor.rect.height / 2, translateX: '-100%', translateY: '-50%' }
                    : { position: 'fixed', left: anchor.x, top: anchor.y, translateX: '-50%', translateY: anchor.side === 'bottom' ? '0%' : '-100%' }}
              initial={{ scale: 0.96, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ scale: 0.96, opacity: 0 }}
              transition={{ duration: MOTIONS.tooltip.duration / 1000, ease: EASING.calm }}
            >
              {label}
            </motion.div>
          )}
        </AnimatePresence>
      </Portal>
    </>
  );
}

function ToastCard({ toast, index, total, onDismiss }: { toast: Toast; index: number; total: number; onDismiss: (id: string) => void }) {
  const depth = total - 1 - index; // 0 = top
  const isTop = depth === 0;
  const timer = useRef<number | null>(null);
  const [leaving, setLeaving] = useState(false);
  const startTimer = () => {
    if (timer.current) window.clearTimeout(timer.current);
    const lifetime = toast.duration ?? (toast.actionLabel ? 8000 : 5000);
    timer.current = window.setTimeout(() => setLeaving(true), lifetime);
  };
  useEffect(() => { startTimer(); return () => { if (timer.current) window.clearTimeout(timer.current); }; }, [toast.id]);
  useEffect(() => {
    if (!leaving) return;
    const t = window.setTimeout(() => onDismiss(toast.id), MOTIONS.toastExit.duration);
    return () => window.clearTimeout(t);
  }, [leaving, onDismiss, toast.id]);
  return (
    <motion.div
      className={`sp-toast sp-toast-depth-${Math.min(depth, 2)} ${toast.tone ? `sp-toast-${toast.tone}` : ''}`}
      style={{ zIndex: 10 - depth }}
      initial={{ opacity: 0, y: -20, scale: 0.95 }}
      animate={leaving ? { opacity: 0, y: -48, scale: 0.92 } : { opacity: depth === 0 ? 1 : depth === 1 ? 0.95 : 0.75, y: depth * 8, scale: depth === 0 ? 1 : depth === 1 ? 0.96 : 0.92 }}
      exit={{ opacity: 0, y: -48, scale: 0.92 }}
      transition={leaving ? { duration: MOTIONS.toastExit.duration / 1000, ease: EASING.easeIn } : SPRINGS.toast}
      drag={isTop ? 'y' : false}
      dragConstraints={{ top: 0, bottom: 0 }}
      dragElastic={{ top: 0.85, bottom: 0.08 }}
      onDragEnd={(_e, info) => {
        if (info.offset.y < -12 || info.velocity.y < -120) setLeaving(true);
      }}
      onMouseEnter={() => { if (timer.current) window.clearTimeout(timer.current); }}
      onMouseLeave={() => { if (!leaving) startTimer(); }}
      layout
    >
      {toast.actionLabel ? <div className="sp-toast-stripe" /> : null}
      <div className="sp-toast-body">
        <div className="sp-toast-text">
          <div className="sp-toast-title">{toast.title}</div>
          {toast.description && <div className="sp-toast-desc">{toast.description}</div>}
        </div>
        {toast.actionLabel && (
          <button type="button" className="sp-toast-action" onClick={() => { toast.onAction?.(); setLeaving(true); }}>
            {toast.actionLabel}
          </button>
        )}
        <button type="button" className="sp-toast-close" aria-label="Dismiss" onClick={() => setLeaving(true)}>
          <Icons.close size={15} />
        </button>
      </div>
    </motion.div>
  );
}

export function ToastDeck() {
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismissToast);
  return (
    <Portal>
      <div className="sp-toast-deck" aria-live="polite">
        <AnimatePresence>
          {toasts.map((toast, index) => (
            <ToastCard key={toast.id} toast={toast} index={index} total={toasts.length} onDismiss={dismiss} />
          ))}
        </AnimatePresence>
      </div>
    </Portal>
  );
}
