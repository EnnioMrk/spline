import { createRoot, type Root } from 'react-dom/client';
import type { SplineAdapters } from '../model/adapter';
import { AppRuntimeProvider } from '../app/context';
import { AppFrame } from '../app/AppFrame';
import { CrashGuard } from './crashGuard';
import { setPortalTarget } from '../ui/portal';
import cssText from '../ui/tokens.css?inline';

const HOST_ID = 'spline-root';

export interface MountedHost {
  host: HTMLElement;
  root: Root;
  portal: HTMLElement;
  unmount: () => void;
}

// Wait for React to commit and paint the overlay before hiding native chrome.
// Two animation frames normally suffice; a short timeout keeps boot moving in
// engines that throttle or omit requestAnimationFrame (for example background tabs).
export function waitForOverlayPaint(timeoutMs = 250): Promise<void> {
  return new Promise((resolve) => {
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let fallbackTimer: ReturnType<typeof setTimeout> | null = null;
    const finish = () => {
      if (settled) return;
      settled = true;
      if (timer != null) {
        try { clearTimeout(timer); } catch {}
      }
      if (fallbackTimer != null) {
        try { clearTimeout(fallbackTimer); } catch {}
      }
      resolve();
    };
    try {
      timer = setTimeout(finish, timeoutMs);
      const raf = typeof window !== 'undefined' && typeof window.requestAnimationFrame === 'function'
        ? window.requestAnimationFrame.bind(window)
        : null;
      if (raf) {
        raf(() => {
          if (settled) return;
          raf(finish);
        });
      } else {
        fallbackTimer = setTimeout(finish, 0);
      }
    } catch {
      finish();
    }
  });
}

export function cleanupHost() {
  try { setPortalTarget(null); } catch {}
  if (typeof document === 'undefined') return;
  try {
    const hosts = typeof document.querySelectorAll === 'function' ? document.querySelectorAll(`#${HOST_ID}`) : [];
    for (const el of Array.from(hosts)) {
      try { el.remove(); } catch {}
    }
  } catch {}
  try { document.getElementById?.(HOST_ID)?.remove(); } catch {}
}

export function mountHost(adapters: SplineAdapters, onFailSafe: (reason: string) => void): MountedHost {
  cleanupHost();
  const host = document.createElement('div');
  host.id = HOST_ID;
  host.setAttribute('data-spline-host', 'true');
  host.style.cssText = 'position:fixed;inset:0;z-index:2147483000;pointer-events:auto;';
  const shadow = host.attachShadow({ mode: 'open' });

  const style = document.createElement('style');
  style.setAttribute('data-spline-style', 'true');
  style.textContent = cssText;
  shadow.appendChild(style);

  const mountPoint = document.createElement('div');
  mountPoint.className = 'sp-app-mount';
  mountPoint.style.cssText = 'position:absolute;inset:0;';
  shadow.appendChild(mountPoint);

  const portal = document.createElement('div');
  portal.id = 'sp-portal-root';
  portal.style.cssText = 'position:absolute;inset:0;pointer-events:none;';
  shadow.appendChild(portal);
  setPortalTarget(portal);

  let root: Root | null = null;
  try {
    document.documentElement.appendChild(host);
    root = createRoot(mountPoint);
    root.render(
      <CrashGuard onFailSafe={onFailSafe}>
        <AppRuntimeProvider adapters={adapters} failSafe={onFailSafe}>
          <AppFrame />
        </AppRuntimeProvider>
      </CrashGuard>
    );
  } catch (error) {
    try { root?.unmount(); } catch {}
    cleanupHost();
    throw error;
  }
  const mountedRoot = root;
  return {
    host,
    root: mountedRoot,
    portal,
    unmount() {
      try { mountedRoot.unmount(); } catch {}
      try { host.remove(); } catch {}
      cleanupHost();
    }
  };
}
