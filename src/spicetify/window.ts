import type { Unsubscribe, WindowAdapter, WindowState } from '../model/adapter';
import { cosmosPost, spicetify } from './fetch';

const WINDOW_STATE_SERVICE = 'spotify.desktop.window_state_esperanto.proto.DesktopWindowState';
const WINDOW_STATE = {
  normal: 1,
  maximize: 2,
  minimize: 3,
  hidden: 4
} as const;

interface FullScreenCall {
  attempted: boolean;
  settled?: Promise<boolean>;
}

function windowRef(): any {
  return typeof window !== 'undefined' ? window : null;
}

function documentRef(): any {
  return typeof document !== 'undefined' ? document : null;
}

function detectMaximized(): boolean {
  const win = windowRef();
  if (!win) return false;
  const screen = win.screen;
  if (!screen) return false;
  const width = Number(win.outerWidth);
  const height = Number(win.outerHeight);
  const availWidth = Number(screen.availWidth);
  const availHeight = Number(screen.availHeight);
  if (![width, height, availWidth, availHeight].every(Number.isFinite)) return false;
  return width >= availWidth - 10 && height >= availHeight - 10;
}

function detectDomFullScreen(): boolean {
  const doc = documentRef();
  if (doc) {
    if (
      doc.fullscreenElement ||
      doc.webkitFullscreenElement ||
      doc.webkitCurrentFullScreenElement ||
      doc.mozFullScreenElement ||
      doc.msFullscreenElement
    ) {
      return true;
    }
  }
  const win = windowRef();
  try {
    if (win?.matchMedia?.('(display-mode: fullscreen)')?.matches) return true;
  } catch {}
  return false;
}

function isMacPlatform(sp: any): boolean {
  const platform = sp?.Platform;
  const data = platform?.PlatformData;
  const explicit = String(
    data?.app_platform ??
    data?.os_name ??
    data?.platform ??
    platform?.platform ??
    ''
  ).trim().toLowerCase();
  if (explicit) {
    if (explicit.includes('mac') || explicit.includes('darwin') || explicit.includes('osx') || explicit.includes('os x')) {
      return true;
    }
    if (explicit.includes('win') || explicit.includes('linux')) return false;
  }
  try {
    const nav: any = typeof navigator !== 'undefined' ? navigator : null;
    const text = [nav?.userAgentData?.platform, nav?.platform, nav?.userAgent]
      .filter(Boolean)
      .join(' ')
      .toLowerCase();
    return text.includes('mac') || text.includes('darwin');
  } catch {
    return false;
  }
}

function requestDomFullScreen(): FullScreenCall {
  const doc = documentRef();
  const element = doc?.documentElement || doc?.body;
  if (!element) return { attempted: false };
  const fn =
    element.requestFullscreen ||
    element.webkitRequestFullscreen ||
    element.webkitRequestFullScreen ||
    element.mozRequestFullScreen ||
    element.msRequestFullscreen;
  if (typeof fn !== 'function') return { attempted: false };
  try {
    const result = fn.call(element);
    if (result && typeof result.then === 'function') {
      return {
        attempted: true,
        settled: Promise.resolve(result).then(() => true, () => false)
      };
    }
    return { attempted: true };
  } catch {
    return { attempted: false };
  }
}

function exitDomFullScreen(): FullScreenCall {
  const doc = documentRef();
  if (!doc) return { attempted: false };
  const fn =
    doc.exitFullscreen ||
    doc.webkitExitFullscreen ||
    doc.webkitCancelFullScreen ||
    doc.mozCancelFullScreen ||
    doc.msExitFullscreen;
  if (typeof fn !== 'function') return { attempted: false };
  try {
    const result = fn.call(doc);
    if (result && typeof result.then === 'function') {
      return {
        attempted: true,
        settled: Promise.resolve(result).then(() => true, () => false)
      };
    }
    return { attempted: true };
  } catch {
    return { attempted: false };
  }
}

// Spotify's documented Platform NativeAPI exposes window buttons only. If a
// build exposes a native window fullscreen setter, prefer it before the DOM API.
function setPlatformFullScreen(sp: any, next: boolean): FullScreenCall {
  const native = sp?.Platform?.NativeAPI;
  const fn = native?.setFullScreen || native?.setFullscreen;
  if (typeof fn !== 'function') return { attempted: false };
  try {
    const result = fn.call(native, next);
    if (result && typeof result.then === 'function') {
      return {
        attempted: true,
        settled: Promise.resolve(result).then(() => true, () => false)
      };
    }
    return { attempted: true };
  } catch {
    return { attempted: false };
  }
}

function resolveTransport(sp: any): any {
  try {
    const transport = sp?.Platform?.ControlMessageAPI?._updateUiClient?.transport;
    if (transport) return transport;
  } catch {}
  try {
    const resolver = sp?.Platform?.Registry?.resolve;
    if (typeof resolver === 'function') {
      const transport = resolver('EsperantoTransport');
      if (transport) return transport;
    }
  } catch {}
  return null;
}

function callTransport(sp: any, method: 'SetWindowState' | 'CloseWindow', payload: Uint8Array): Promise<void> | null {
  const transport = resolveTransport(sp);
  const callSingle = transport?.callSingle;
  if (typeof callSingle !== 'function') return null;
  try {
    const result = callSingle.call(transport, {
      service: WINDOW_STATE_SERVICE,
      method,
      payload
    });
    return Promise.resolve(result).then(() => undefined);
  } catch (error) {
    return Promise.reject(error);
  }
}

function setWindowState(sp: any, state: number): void {
  const call = callTransport(sp, 'SetWindowState', new Uint8Array([8, state]));
  if (call) call.catch(() => {});
}

function setNativeButtonsVisibility(sp: any, visible: boolean): void {
  try {
    const ui = sp?.Platform?.ControlMessageAPI?._updateUiClient;
    if (typeof ui?.setButtonsVisibility === 'function') {
      const result = ui.setButtonsVisibility({ showButtons: visible });
      if (result && typeof result.catch === 'function') result.catch(() => {});
      return;
    }
  } catch {}
  try {
    const native = sp?.Platform?.NativeAPI;
    if (typeof native?.setWindowButtonsVisibility === 'function') {
      const result = native.setWindowButtonsVisibility(visible);
      if (result && typeof result.catch === 'function') result.catch(() => {});
    }
  } catch {}
}

export function createWindowAdapter(): WindowAdapter {
  const listeners = new Set<(state: WindowState) => void>();
  let maximized = detectMaximized();
  let platformFullScreen = false;
  let fullScreen = detectDomFullScreen();

  const readFullScreen = () => platformFullScreen || detectDomFullScreen();

  const emit = (next: Partial<WindowState>) => {
    const nextMaximized = next.isMaximized ?? maximized;
    const nextFullScreen = next.isFullScreen ?? fullScreen;
    if (nextMaximized === maximized && nextFullScreen === fullScreen) return;
    maximized = nextMaximized;
    fullScreen = nextFullScreen;
    const state: WindowState = { isMaximized: maximized, isFullScreen: fullScreen };
    for (const listener of listeners) {
      try { listener(state); } catch {}
    }
  };

  const sync = () => {
    emit({ isMaximized: detectMaximized(), isFullScreen: readFullScreen() });
  };

  const win = windowRef();
  if (win && typeof win.addEventListener === 'function') {
    try { win.addEventListener('resize', sync); } catch {}
  }

  const doc = documentRef();
  if (doc && typeof doc.addEventListener === 'function') {
    const onFullScreenChange = () => {
      sync();
      if (isMacPlatform(spicetify())) setNativeButtonsVisibility(spicetify(), false);
    };
    for (const name of ['fullscreenchange', 'webkitfullscreenchange', 'mozfullscreenchange', 'MSFullscreenChange']) {
      try { doc.addEventListener(name, onFullScreenChange); } catch {}
    }
  }

  const adapter: WindowAdapter = {
    minimize() {
      const sp = spicetify();
      setWindowState(sp, WINDOW_STATE.minimize);
    },
    toggleMaximize() {
      const sp = spicetify();
      if (isMacPlatform(sp)) {
        const entering = !readFullScreen();
        if (entering) {
          const platformCall = setPlatformFullScreen(sp, true);
          if (platformCall.attempted) {
            platformFullScreen = true;
            emit({ isFullScreen: true });
            platformCall.settled?.then((ok) => {
              if (!ok) {
                platformFullScreen = false;
                sync();
              } else {
                setNativeButtonsVisibility(spicetify(), false);
                sync();
              }
            });
            return;
          }
          const domCall = requestDomFullScreen();
          if (domCall.attempted) {
            emit({ isFullScreen: true });
            domCall.settled?.then((ok) => {
              if (ok) setNativeButtonsVisibility(spicetify(), false);
              sync();
            });
            return;
          }
        } else {
          const platformCall = setPlatformFullScreen(sp, false);
          if (platformCall.attempted) {
            platformFullScreen = false;
            emit({ isFullScreen: false });
            platformCall.settled?.then((ok) => {
              if (!ok) platformFullScreen = true;
              sync();
            });
            return;
          }
          const domCall = exitDomFullScreen();
          if (domCall.attempted) {
            emit({ isFullScreen: false });
            domCall.settled?.then(() => sync());
            return;
          }
        }
      }
      const next = !detectMaximized();
      setWindowState(sp, next ? WINDOW_STATE.maximize : WINDOW_STATE.normal);
      emit({ isMaximized: next });
    },
    close() {
      const sp = spicetify();
      const finish = () => {
        try { windowRef()?.close?.(); } catch {}
      };
      const call = callTransport(sp, 'CloseWindow', new Uint8Array());
      if (call) {
        call.catch(() => {
          cosmosPost('sp://desktop/v1/shutdown', {}).catch(() => {}).then(finish, finish);
        });
        return;
      }
      cosmosPost('sp://desktop/v1/shutdown', {}).catch(() => {}).then(finish, finish);
    },
    isMaximized() {
      const current = detectMaximized();
      if (current !== maximized) maximized = current;
      return current;
    },
    isFullScreen() {
      const current = readFullScreen();
      if (current !== fullScreen) fullScreen = current;
      return current;
    },
    subscribe(listener) {
      listeners.add(listener);
      const unsubscribe: Unsubscribe = () => {
        listeners.delete(listener);
      };
      return unsubscribe;
    },
    setNativeButtonsVisible(visible: boolean) {
      setNativeButtonsVisibility(spicetify(), visible);
    }
  };

  try { adapter.setNativeButtonsVisible(false); } catch {}
  return adapter;
}
