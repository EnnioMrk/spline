// Every native selector and runtime probe lives in this module.
import {
  findPlayerAction,
  findQueueAction,
  getDurationMs,
  getProgressMs,
  hasCosmos,
  hasPlayerAction,
  playerActionCandidates,
  resolveQueueSnapshot,
  type PlayerAction
} from '../spicetify/compat';

export const NATIVE_SELECTORS = {
  appRoot: '#main',
  topContainer: '.Root__top-container',
  topBar: '.Root__top-bar',
  navBar: '.Root__nav-bar',
  mainView: '.Root__main-view',
  nowPlayingBar: '.Root__now-playing-bar',
  rightSidebar: '.Root__right-sidebar',
  queue: '.Root__queue',
  globalNav: '[data-testid="global-nav-bar"]',
  loginPage: '[data-testid="login-button"], .login-button, #login-link',
  nativeDialogs: '[role="dialog"], [data-testid="modal-container"], .GenericModal',
  nativeTooltips: '[data-tippy-root], .tippy-box',
  nativeSnackbar: '[data-testid="snackbar"], .notistack-SnackbarContainer',
  nativeContextMenu: '[role="menu"]'
};

// Spotify has kept #main for a long time, but the wrapper around the app
// subtree has changed before. Accept known root equivalents and keep native
// chrome reachable through the same selector list.
export const APP_ROOT_SELECTORS = [
  '#main',
  '[data-testid="main"]',
  '#app',
  '[data-testid="root"]',
  '.Root__top-container',
  '.Root__main-view'
];

export interface NativeProbe {
  found: Record<string, boolean>;
  rootExists: boolean;
  rootSelector: string | null;
  hideStrategy: 'visibility' | 'display';
  safe: boolean;
}

export function findNativeRootWithSelector(): { el: Element | null; selector: string | null } {
  if (typeof document === 'undefined') return { el: null, selector: null };
  for (const selector of APP_ROOT_SELECTORS) {
    try {
      const el = document.querySelector(selector);
      if (el) return { el, selector };
    } catch {
      // Invalid selector in an unusual embedded engine. Keep trying the rest.
    }
  }
  return { el: null, selector: null };
}

export function findNativeRoot(): Element | null {
  return findNativeRootWithSelector().el;
}

export function probeNativeDom(): NativeProbe {
  const found: Record<string, boolean> = {};
  for (const [key, selector] of Object.entries(NATIVE_SELECTORS)) {
    try {
      found[key] = typeof document !== 'undefined' && Boolean(document.querySelector(selector));
    } catch {
      found[key] = false;
    }
  }
  const { el: root, selector: rootSelector } = findNativeRootWithSelector();
  const hasAnyChrome = found.topContainer || found.navBar || found.mainView || found.nowPlayingBar || found.topBar;
  return {
    found,
    rootExists: Boolean(root),
    rootSelector,
    hideStrategy: 'visibility',
    safe: Boolean(root) && hasAnyChrome
  };
}

export interface HostProbe {
  ok: boolean;
  missing: string[];
  optionalMissing: string[];
  playback: {
    surface: boolean;
    source: string | null;
    actions: Record<string, string | null>;
  };
  cosmos: {
    available: boolean;
  };
  queue: {
    stateSource: string | null;
    add: string | null;
    remove: string | null;
    reorder: string | null;
    clear: string | null;
  };
}

const PROBED_ACTIONS: PlayerAction[] = [
  'play',
  'pause',
  'togglePlay',
  'next',
  'back',
  'seek',
  'setVolume',
  'toggleMute',
  'setShuffle',
  'setRepeat',
  'playUri',
  'getProgress',
  'getDuration'
];

function resolveActionPath(sp: any, action: PlayerAction): string | null {
  const found = findPlayerAction(sp, action);
  if (found) return found.path;
  if (action === 'getProgress' && getProgressMs(sp) !== null) return 'PlayerState.progress';
  if (action === 'getDuration' && getDurationMs(sp) !== null) return 'PlayerState.duration';
  if (action === 'togglePlay') {
    if (playerActionCandidates(sp, 'play')[0] || playerActionCandidates(sp, 'pause')[0]) {
      return 'Player.play/pause';
    }
  }
  if (action === 'toggleMute' && hasPlayerAction(sp, 'toggleMute')) return 'Player.mute';
  return hasPlayerAction(sp, action) ? 'fallback' : null;
}

export function probeSpicetifyHost(spArg?: any): HostProbe {
  const sp = spArg !== undefined
    ? spArg
    : (typeof window !== 'undefined' ? (window as any).Spicetify : undefined);
  const emptyPlayback = {
    surface: false,
    source: null as string | null,
    actions: Object.fromEntries(PROBED_ACTIONS.map((a) => [a, null])) as Record<string, string | null>
  };
  const emptyQueue = { stateSource: null as string | null, add: null as string | null, remove: null as string | null, reorder: null as string | null, clear: null as string | null };

  if (!sp) {
    return {
      ok: false,
      missing: ['Spicetify'],
      optionalMissing: [],
      playback: emptyPlayback,
      cosmos: { available: false },
      queue: emptyQueue
    };
  }

  const missing: string[] = [];
  const optionalMissing: string[] = [];

  const player = sp.Player;
  const platformPlayer = sp.Platform?.PlayerAPI;
  const playbackApi = sp.Platform?.PlaybackAPI;
  const surfaceSource = player
    ? 'Spicetify.Player'
    : platformPlayer
      ? 'Spicetify.Platform.PlayerAPI'
      : playbackApi
        ? 'Spicetify.Platform.PlaybackAPI'
        : null;
  if (!surfaceSource) missing.push('Spicetify.Player|Spicetify.Platform.PlayerAPI');

  const cosmosAvailable = hasCosmos(sp);
  if (!cosmosAvailable) {
    if (!sp.CosmosAsync) missing.push('Spicetify.CosmosAsync');
    else missing.push('Spicetify.CosmosAsync.get');
  }

  const actions = emptyPlayback.actions;
  for (const action of PROBED_ACTIONS) {
    actions[action] = resolveActionPath(sp, action);
    if (!actions[action]) optionalMissing.push(`Player.${action}`);
  }

  const snapshot = resolveQueueSnapshot(sp);
  const queue = {
    stateSource: snapshot.source,
    add: findQueueAction(sp, 'add')?.path || null,
    remove: findQueueAction(sp, 'remove')?.path || null,
    reorder: findQueueAction(sp, 'reorder')?.path || null,
    clear: findQueueAction(sp, 'clear')?.path || null
  };
  if (!sp.Queue) optionalMissing.push('Spicetify.Queue');
  if (!queue.stateSource) optionalMissing.push('Queue.state');
  if (!queue.add) optionalMissing.push('Queue.add');
  if (!queue.remove) optionalMissing.push('Queue.remove');
  if (!queue.reorder) optionalMissing.push('Queue.reorder');

  return {
    ok: missing.length === 0,
    missing,
    optionalMissing,
    playback: {
      surface: Boolean(surfaceSource),
      source: surfaceSource,
      actions
    },
    cosmos: { available: cosmosAvailable },
    queue
  };
}

export interface SpicetifyWaitResult {
  sp: any;
  probe: HostProbe;
  timedOut: boolean;
  elapsedMs: number;
}

export function waitForSpicetifyHost(timeoutMs = 15000, pollMs = 100): Promise<SpicetifyWaitResult> {
  return new Promise((resolve) => {
    const now = () => (typeof performance !== 'undefined' ? performance.now() : Date.now());
    const start = now();
    const check = () => {
      const sp = typeof window !== 'undefined' ? (window as any).Spicetify : undefined;
      const probe = probeSpicetifyHost(sp);
      const elapsedMs = now() - start;
      if (probe.ok) {
        resolve({ sp, probe, timedOut: false, elapsedMs });
        return;
      }
      if (elapsedMs >= timeoutMs) {
        resolve({ sp: sp || null, probe, timedOut: true, elapsedMs });
        return;
      }
      const remaining = Math.max(1, timeoutMs - elapsedMs);
      setTimeout(check, Math.min(pollMs, remaining));
    };
    check();
  });
}
