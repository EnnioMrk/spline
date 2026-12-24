import { createSpicetifyAdapters, getProbeReport, refreshProbeReport } from './spicetify';
import { NATIVE_SELECTORS, probeSpicetifyHost, probeNativeDom, waitForSpicetifyHost } from './host/selectors';
import { nativeShell } from './host/nativeShell';
import { cleanupHost, mountHost, waitForOverlayPaint, type MountedHost } from './host/mount';
import { recoverFromFailure } from './host/recovery';
import { installRecoveryKeys } from './host/keys';
import { hostStorage, DISABLED_KEY, LAST_ROUTE_KEY } from './host/storage';
import { useApp } from './stores/app';
import type { Route } from './model/types';

const VERSION = '0.1.0';
let mounted: MountedHost | null = null;
let adaptersRef: any = null;
let authPoll: number | null = null;
let stopRouteSync: (() => void) | null = null;
let started = false;
let booting = false;
let failSafeCount = 0;
let recoveryGuard: number | null = null;

function hasVisibleLogin() {
  for (const selector of NATIVE_SELECTORS.loginPage.split(',')) {
    const el = document.querySelector(selector.trim());
    if (!el) continue;
    const style = window.getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') continue;
    if (el.getClientRects().length > 0) return true;
  }
  return false;
}

function restoreRoute() {
  try {
    const stored = hostStorage.get<Route | null>(LAST_ROUTE_KEY, null);
    if (stored && typeof stored === 'object' && typeof (stored as any).name === 'string') {
      const valid = ['home', 'library', 'liked', 'playlist', 'album', 'artist', 'local'].includes((stored as any).name);
      if (valid) {
        useApp.setState({ route: stored, history: [stored], historyIndex: 0, routeKey: Date.now() });
      }
    }
  } catch {}
}

function syncRoute() {
  let last = '';
  stopRouteSync = useApp.subscribe(() => {
    const route = useApp.getState().route;
    const serialized = JSON.stringify(route);
    if (serialized !== last) {
      last = serialized;
      hostStorage.set(LAST_ROUTE_KEY, route);
    }
  });
}

function failSafe(reason: string, notice?: string) {
  failSafeCount += 1;
  recoverFromFailure(teardown);
  if (failSafeCount >= 2) {
    try { hostStorage.set(DISABLED_KEY, true); } catch {}
  }
  try {
    nativeShell.showRestoredNotice(notice || 'Spline stopped. Spotify native UI restored. Press Ctrl+Alt+Shift+R to toggle.');
  } catch {}
  let hostProbe: any = null;
  let report: any = null;
  try { hostProbe = probeSpicetifyHost(); } catch (e: any) { hostProbe = { ok: false, missing: [`probe-error:${e?.message || 'unknown'}`], optionalMissing: [] }; }
  try { report = refreshProbeReport(); } catch { try { report = getProbeReport(); } catch {} }
  const payload = {
    version: VERSION,
    failed: true,
    reason,
    missing: hostProbe?.missing || [],
    optionalMissing: hostProbe?.optionalMissing || [],
    hostProbe,
    probes: report?.probes || {},
    info: report?.info,
    timestamp: Date.now()
  };
  try { (window as any).__spline = payload; } catch {}
  try { console.error('[Spline] Boot failed:', reason, payload); } catch {}
}

function teardown() {
  if (authPoll != null) { window.clearInterval(authPoll); authPoll = null; }
  if (stopRouteSync) { stopRouteSync(); stopRouteSync = null; }
  const host = mounted;
  mounted = null;
  try { host?.unmount(); } catch {}
  try { cleanupHost(); } catch {}
  adaptersRef = null;
}

function stopSpline(reason: string, notice?: string) {
  recoverFromFailure(teardown);
  if (notice) {
    try { nativeShell.showRestoredNotice(notice); } catch {}
  }
  try { (window as any).__spline = { version: VERSION, stopped: true, reason }; } catch {}
  started = false;
}

function startRecoveryGuard() {
  if (recoveryGuard != null) return;
  recoveryGuard = window.setInterval(() => {
    try {
      if (!started) return;
      if (document.documentElement.getAttribute('data-spline-state') !== 'active') return;
      const host = document.getElementById('spline-root');
      if (!host || !host.isConnected) {
        stopSpline('host-missing', 'Spline overlay was lost. Spotify native UI restored.');
      }
    } catch {}
  }, 1000);
}

async function tryMount(reason: 'boot' | 'sign-in' = 'boot') {
  if (booting || mounted) return;
  booting = true;
  const t0 = performance.now();
  try {
    const waited = await waitForSpicetifyHost(15000);
    const sp = waited.sp;
    if (!sp) {
      failSafe('missing-spicetify', 'Spicetify is not available. Native Spotify UI restored.');
      return;
    }
    const hostProbe = probeSpicetifyHost();
    if (!hostProbe.ok) {
      const missing = hostProbe.missing.join(',');
      failSafe(
        `missing-api:${missing}`,
        `Spotify API is not ready (${missing}). Native Spotify UI restored.`
      );
      return;
    }
    if (hostProbe.optionalMissing.length) {
      try {
        console.warn('[Spline] Optional Spicetify APIs unavailable; using fallbacks:', hostProbe.optionalMissing, hostProbe);
      } catch {}
    }
    const domProbe = probeNativeDom();
    if (!domProbe.rootExists) {
      failSafe('missing-native-root', 'Spotify layout was not recognized. Native Spotify UI restored.');
      return;
    }

    const adapters = createSpicetifyAdapters();
    adaptersRef = adapters;

    // Signed-out state is detected from the visible native login screen.
    // Do not block mounting on a profile API request: some Spotify builds
    // reject or delay that request while the rest of the app is usable.
    if (hasVisibleLogin()) {
      stopSpline('signed-out');
      scheduleAuthPoll();
      return;
    }

    restoreRoute();
    const start = performance.now();
    let mountFailed = false;
    const mountedHost = mountHost(adapters, (why) => {
      mountFailed = true;
      failSafe(why);
    });
    mounted = mountedHost;
    if (mountFailed) {
      teardown();
      return;
    }
    syncRoute();
    const elapsed = Math.round(performance.now() - start);

    // Let React commit and paint the overlay before hiding native Spotify.
    // If the mount was torn down or crashed while waiting, leave native visible.
    await waitForOverlayPaint(250);
    if (mounted !== mountedHost || !mountedHost.host.isConnected) return;
    nativeShell.hide();

    try {
      (window as any).__spline = {
        version: VERSION,
        mounted: true,
        reason,
        bootMs: Math.round(performance.now() - t0),
        mountMs: elapsed,
        waitMs: Math.round(waited.elapsedMs),
        probes: getProbeReport().probes,
        info: getProbeReport().info,
        hostProbe,
        optionalMissing: hostProbe.optionalMissing,
        selectors: domProbe.found,
        rootSelector: domProbe.rootSelector
      };
    } catch {}
    // Poll session state through the visible native login screen.
    if (authPoll != null) window.clearInterval(authPoll);
    authPoll = window.setInterval(() => {
      if (!adaptersRef) return;
      if (hasVisibleLogin()) {
        stopSpline('signed-out');
        scheduleAuthPoll();
      }
    }, 3000);
  } catch (e: any) {
    failSafe(`boot-error:${e?.message || 'unknown'}`);
  } finally {
    booting = false;
  }
}

function scheduleAuthPoll() {
  if (authPoll != null) return;
  authPoll = window.setInterval(async () => {
    if (mounted) return;
    const sp = (window as any).Spicetify;
    if (!sp) return;
    try {
      if (hasVisibleLogin()) return;
      if (!probeNativeDom().rootExists) return;
      window.clearInterval(authPoll!);
      authPoll = null;
      useApp.setState({ dialog: null });
      await tryMount('sign-in');
    } catch {
      // still signed out, keep native login visible
    }
  }, 2500);
}

function toggleRecovery() {
  const disabled = hostStorage.get<boolean>(DISABLED_KEY, false);
  if (disabled) {
    hostStorage.set(DISABLED_KEY, false);
    started = false;
    void startSpline();
  } else {
    hostStorage.set(DISABLED_KEY, true);
    stopSpline('recovered', 'Spline disabled. Native Spotify UI restored. Press Ctrl+Alt+Shift+R to enable.');
  }
}

async function startSpline() {
  if (started) return;
  started = true;
  installRecoveryKeys(toggleRecovery, () => true);
  startRecoveryGuard();
  if (hostStorage.get<boolean>(DISABLED_KEY, false)) {
    recoverFromFailure(teardown);
    try { (window as any).__spline = { version: VERSION, disabled: true }; } catch {}
    return;
  }
  await tryMount('boot');
}

// Global guards for boot-time errors while Spline is mounting.
window.addEventListener('unhandledrejection', (event) => {
  if (mounted) return;
  if (booting) {
    void event;
  }
});

void startSpline();

export { VERSION };
