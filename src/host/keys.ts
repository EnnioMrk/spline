export function installRecoveryKeys(toggleRecovery: () => void, isEnabled: () => boolean): () => void {
  let lastKey = '';
  const onKey = (e: KeyboardEvent) => {
    const combo = [e.ctrlKey || e.metaKey ? 'mod' : '', e.altKey ? 'alt' : '', e.shiftKey ? 'shift' : '', e.key.toLowerCase()].filter(Boolean).join('+');
    if (combo === 'mod+alt+shift+r') {
      if (e.repeat) return;
      e.preventDefault();
      e.stopPropagation();
      toggleRecovery();
      return;
    }
    lastKey = combo;
  };
  const onClick = (e: MouseEvent) => {
    const target = e.target as HTMLElement | null;
    if (!target) return;
    const x = e.clientX;
    const y = e.clientY;
    if (x > 24 || y > 24) return;
    const now = performance.now();
    const store = (window as any).__spCornerClicks || { count: 0, last: 0 };
    if (now - store.last > 800) store.count = 0;
    store.count += 1;
    store.last = now;
    (window as any).__spCornerClicks = store;
    if (store.count >= 3 && isEnabled()) {
      store.count = 0;
      e.preventDefault();
      e.stopPropagation();
      toggleRecovery();
    }
  };
  window.addEventListener('keydown', onKey, true);
  window.addEventListener('pointerdown', onClick, true);
  return () => {
    window.removeEventListener('keydown', onKey, true);
    window.removeEventListener('pointerdown', onClick, true);
    void lastKey;
  };
}
