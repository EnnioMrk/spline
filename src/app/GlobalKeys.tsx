import { useEffect } from 'react';
import { useAdapters, useRuntime } from './context';
import { useEntityActions } from './actions';
import { useApp } from '../stores/app';

export function normalizeCombo(e: KeyboardEvent | React.KeyboardEvent): string {
  const mod = e.ctrlKey || e.metaKey ? 'Mod+' : '';
  const alt = e.altKey ? 'Alt+' : '';
  const shift = e.shiftKey && e.key.length === 1 ? 'Shift+' : '';
  let key = e.key;
  if (key === ' ' || e.code === 'Space') key = 'Space';
  if (key.length === 1) key = key.toUpperCase();
  if (key === 'Esc') key = 'Escape';
  return `${mod}${alt}${shift}${key}`;
}

export function comboMatches(e: KeyboardEvent, combo: string): boolean {
  if (!combo) return false;
  const parts = combo.split('+');
  const key = parts[parts.length - 1];
  const needMod = parts.includes('Mod');
  const needAlt = parts.includes('Alt');
  const needShift = parts.includes('Shift');
  const hasMod = e.ctrlKey || e.metaKey;
  if (needMod !== hasMod) return false;
  if (needAlt !== e.altKey) return false;
  if (key === 'Space') {
    if (needShift !== e.shiftKey) return false;
    return e.key === ' ' || e.code === 'Space';
  }
  if (/^[A-Z]$/.test(key)) {
    if (needShift !== e.shiftKey && !needMod) {
      // For Mod+K style combos shift should match exactly.
    }
    if (needShift !== e.shiftKey) return false;
    return e.key.toUpperCase() === key || e.code === `Key${key}`;
  }
  if (needShift !== e.shiftKey) return false;
  return e.key === key || e.code === key;
}

const EDITABLE_SELECTOR = 'input, textarea, select, [contenteditable="true"], [contenteditable=""], [contenteditable="plaintext-only"], [role="textbox"]';

function isEditableElement(node: any): boolean {
  if (!node || typeof node.closest !== 'function') return false;
  try {
    return Boolean(node.closest(EDITABLE_SELECTOR));
  } catch {
    return false;
  }
}

export function isEditableTarget(eventOrTarget: Event | EventTarget | null): boolean {
  if (!eventOrTarget) return false;
  const event = eventOrTarget as Event & { target?: any };
  if (typeof (event as any).composedPath === 'function') {
    try {
      for (const node of (event as any).composedPath() as any[]) {
        if (isEditableElement(node)) return true;
      }
    } catch {
      // Fall through to target and activeElement checks.
    }
  }
  if (isEditableElement(event.target ?? eventOrTarget)) return true;
  try {
    let active: any = typeof document !== 'undefined' ? document.activeElement : null;
    for (let depth = 0; active && depth < 12; depth++) {
      if (isEditableElement(active)) return true;
      const root = active.shadowRoot;
      if (!root) break;
      active = root.activeElement;
    }
  } catch {}
  return false;
}

export function GlobalKeys() {
  const adapters = useAdapters();
  const actions = useEntityActions();
  const runtime = useRuntime();

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const store = useApp.getState();
      if ((window as any).__spRecordingShortcut) return;
      const editable = isEditableTarget(e);
      const shortcuts = store.settings.shortcuts;

      if (comboMatches(e, shortcuts.back) || e.key === 'Escape') {
        if (store.contextMenu) return;
        if (comboMatches(e, shortcuts.back) && editable && e.key !== 'Escape') return;
        if (store.dialog) { e.preventDefault(); e.stopPropagation(); store.closeDialog(); return; }
        if (store.searchOpen) { e.preventDefault(); e.stopPropagation(); store.setSearchOpen(false); return; }
        if (store.fullscreenOpen) { e.preventDefault(); e.stopPropagation(); store.setFullscreenOpen(false); return; }
        if (store.queueOpen) { e.preventDefault(); e.stopPropagation(); store.setQueueOpen(false); return; }
        if (editable) return;
        if (store.canBack()) { e.preventDefault(); store.back(); }
        return;
      }

      // Modal dialogs own the keyboard. Do not open hidden overlays behind them.
      if (store.dialog) return;

      // Text inputs own every key, including Meta/Cmd combinations on macOS.
      // The event target retargets to the shadow host outside the shadow root,
      // so editable detection must use composedPath().
      if (editable) return;

      if (e.repeat && (comboMatches(e, shortcuts.playPause) || comboMatches(e, shortcuts.next) || comboMatches(e, shortcuts.previous))) return;

      const state = adapters.player.getState();
      const handle = (combo: string, fn: () => void) => {
        if (comboMatches(e, combo)) {
          e.preventDefault();
          e.stopPropagation();
          fn();
          return true;
        }
        return false;
      };

      if (comboMatches(e, shortcuts.search)) {
        e.preventDefault(); e.stopPropagation();
        if (!store.searchOpen) {
          const el = document.getElementById('sp-sidebar-search');
          if (el) {
            const r = el.getBoundingClientRect();
            (window as any).__spSearchOrigin = { x: r.left, y: r.top, width: r.width, height: r.height };
          }
          store.setSearchOpen(true);
        }
        return;
      }
      if (handle(shortcuts.queue, () => store.setQueueOpen(!store.queueOpen))) return;
      if (handle(shortcuts.fullscreen, () => {
        if (adapters.player.getState().track) store.setFullscreenOpen(!store.fullscreenOpen);
      })) return;
      if (handle(shortcuts.playPause, () => { if (adapters.player.getState().track) adapters.player.togglePlay(); })) return;
      if (handle(shortcuts.next, () => adapters.player.next())) return;
      if (handle(shortcuts.previous, () => adapters.player.back())) return;
      if (handle(shortcuts.seekForward, () => {
        const cur = runtime.clock.getProgress();
        adapters.player.seek(Math.min(state.durationMs || cur, cur + 5000));
      })) return;
      if (handle(shortcuts.seekBack, () => {
        const cur = runtime.clock.getProgress();
        adapters.player.seek(Math.max(0, cur - 5000));
      })) return;
      if (handle(shortcuts.like, () => {
        const t = adapters.player.getState().track;
        if (t) actions.toggleLike(t);
      })) return;
      if (handle(shortcuts.mute, () => adapters.player.toggleMute())) return;
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [adapters, actions, runtime]);

  return null;
}
