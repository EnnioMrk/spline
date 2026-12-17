import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { findNativeRoot, probeNativeDom, probeSpicetifyHost, waitForSpicetifyHost } from '../src/host/selectors';
import { nativeShell } from '../src/host/nativeShell';
import { CrashGuard } from '../src/host/crashGuard';
import { resolveQueueSnapshot, findQueueAction, callQueueAction } from '../src/spicetify/compat';
import { createPlayerAdapter } from '../src/spicetify/player';
import { createQueueAdapter } from '../src/spicetify/queue';

function sourceFile(relative: string): string {
  return readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');
}

function makeElementMock() {
  const attrs = new Map<string, string>();
  return {
    attrs,
    setAttribute(name: string, value: string) { attrs.set(name, String(value)); },
    removeAttribute(name: string) { attrs.delete(name); },
    getAttribute(name: string) { return attrs.has(name) ? attrs.get(name)! : null; },
    hasAttribute(name: string) { return attrs.has(name); }
  };
}

const g = globalThis as any;
let previousWindow: any;
let previousDocument: any;

function installDom(selectors: Record<string, boolean>) {
  g.document = {
    querySelector(selector: string) {
      return selectors[selector] ? {} : null;
    },
    querySelectorAll() {
      return [];
    }
  };
}

function installWindow(Spicetify: any) {
  g.window = {
    Spicetify,
    setTimeout: globalThis.setTimeout.bind(globalThis),
    clearTimeout: globalThis.clearTimeout.bind(globalThis),
    setInterval: globalThis.setInterval.bind(globalThis),
    clearInterval: globalThis.clearInterval.bind(globalThis),
    localStorage: {
      getItem: () => null,
      setItem: () => {},
      removeItem: () => {}
    }
  };
}

beforeEach(() => {
  previousWindow = g.window;
  previousDocument = g.document;
  installDom({});
  installWindow(undefined);
});

afterEach(() => {
  if (previousWindow === undefined) delete g.window;
  else g.window = previousWindow;
  if (previousDocument === undefined) delete g.document;
  else g.document = previousDocument;
});

describe('Spicetify host probe resilience', () => {
  it('reports Spicetify itself when the global is absent', () => {
    const probe = probeSpicetifyHost();
    expect(probe.ok).toBe(false);
    expect(probe.missing).toEqual(['Spicetify']);
  });

  it('does not require optional queue/progress/playUri APIs to boot', () => {
    const probe = probeSpicetifyHost({
      Player: {},
      CosmosAsync: { get: async () => ({}) }
    });
    expect(probe.ok).toBe(true);
    expect(probe.missing).toEqual([]);
    expect(probe.optionalMissing).toContain('Spicetify.Queue');
    expect(probe.optionalMissing).toContain('Player.getProgress');
    expect(probe.optionalMissing).toContain('Player.playUri');
  });

  it('reports only CosmosAsync as required when Player exists without it', () => {
    const probe = probeSpicetifyHost({
      Player: { play() {}, getProgress: () => 42, playUri() {} },
      Queue: { nextTracks: [], prevTracks: [] }
    });
    expect(probe.ok).toBe(false);
    expect(probe.missing).toEqual(['Spicetify.CosmosAsync']);
    expect(probe.missing).not.toContain('Spicetify.Queue');
    expect(probe.missing).not.toContain('Player.getProgress');
    expect(probe.missing).not.toContain('Player.playUri');
  });

  it('accepts Platform.PlayerAPI when the classic Player wrapper is missing', () => {
    const probe = probeSpicetifyHost({
      Platform: {
        PlayerAPI: {
          resume() {},
          pause() {},
          play() {},
          seekTo() {},
          setShuffle() {},
          setRepeat() {},
          addToQueue() {},
          removeFromQueue() {},
          getState: () => ({
            item: { uri: 'spotify:track:t1', name: 'Track', artists: [] },
            isPaused: true,
            duration: 200000,
            positionAsOfTimestamp: 1000
          })
        }
      },
      CosmosAsync: { get: async () => ({}) }
    });
    expect(probe.ok).toBe(true);
    expect(probe.playback.source).toBe('Spicetify.Platform.PlayerAPI');
    expect(probe.playback.actions.play).toBe('Spicetify.Platform.PlayerAPI.resume');
    expect(probe.playback.actions.seek).toBe('Spicetify.Platform.PlayerAPI.seekTo');
    expect(probe.playback.actions.playUri).toBe('Spicetify.Platform.PlayerAPI.play');
    expect(probe.playback.actions.getProgress).toBe('PlayerState.progress');
    expect(probe.queue.add).toBe('Spicetify.Platform.PlayerAPI.addToQueue');
    expect(probe.queue.remove).toBe('Spicetify.Platform.PlayerAPI.removeFromQueue');
  });

  it('waits for delayed Player and CosmosAsync instead of probing immediately', async () => {
    const sp: any = {};
    installWindow(sp);
    setTimeout(() => { sp.Player = {}; }, 10);
    setTimeout(() => { sp.CosmosAsync = { get: async () => ({}) }; }, 30);
    const result = await waitForSpicetifyHost(300, 5);
    expect(result.timedOut).toBe(false);
    expect(result.probe.ok).toBe(true);
    expect(result.elapsedMs).toBeGreaterThanOrEqual(20);
  });

  it('times out with a specific missing CosmosAsync diagnostic', async () => {
    installWindow({ Player: {}, Queue: {} });
    const result = await waitForSpicetifyHost(35, 5);
    expect(result.timedOut).toBe(true);
    expect(result.probe.ok).toBe(false);
    expect(result.probe.missing).toEqual(['Spicetify.CosmosAsync']);
    expect(result.probe.missing).not.toContain('Spicetify.Queue');
  });
});

describe('native root fallback selectors', () => {
  it('uses #main when present', () => {
    installDom({ '#main': true, '.Root__top-container': true });
    const probe = probeNativeDom();
    expect(probe.rootExists).toBe(true);
    expect(probe.rootSelector).toBe('#main');
    expect(findNativeRoot()).toBeTruthy();
  });

  it('accepts a known app root when #main is renamed or absent', () => {
    installDom({ '.Root__top-container': true, '.Root__main-view': true });
    const probe = probeNativeDom();
    expect(probe.found.appRoot).toBe(false);
    expect(probe.rootExists).toBe(true);
    expect(probe.rootSelector).toBe('.Root__top-container');
    expect(probe.safe).toBe(true);
  });

  it('still reports missing root when none of the known roots exist', () => {
    installDom({});
    const probe = probeNativeDom();
    expect(probe.rootExists).toBe(false);
    expect(probe.rootSelector).toBeNull();
    expect(probe.safe).toBe(false);
  });
});

describe('player adapter fallbacks', () => {
  it('controls playback and reads state through Platform.PlayerAPI when Player methods are absent', () => {
    const calls: any[] = [];
    let state: any = {
      item: {
        uri: 'spotify:track:t1',
        name: 'Neon',
        artists: [{ name: 'Nova' }],
        duration: { milliseconds: 200000 }
      },
      isPaused: true,
      positionAsOfTimestamp: 1000,
      timestamp: Date.now(),
      duration: 200000,
      context: { uri: 'spotify:playlist:p1', metadata: { name: 'Mix' } },
      shuffle: false,
      repeat: 0
    };
    installWindow({
      Platform: {
        PlayerAPI: {
          getState: () => state,
          resume: () => { calls.push(['resume']); state = { ...state, isPaused: false }; },
          pause: () => { calls.push(['pause']); state = { ...state, isPaused: true }; },
          seekTo: (ms: number) => calls.push(['seekTo', ms]),
          setShuffle: (on: boolean) => calls.push(['setShuffle', on]),
          setRepeat: (mode: number) => calls.push(['setRepeat', mode]),
          play: (uri: any, context: any) => { calls.push(['play', uri, context]); return Promise.resolve(); }
        },
        PlaybackAPI: {
          setVolume: (v: number) => calls.push(['setVolume', v])
        }
      }
    });
    const adapter = createPlayerAdapter();
    const initial = adapter.getState();
    expect(initial.track?.name).toBe('Neon');
    expect(initial.paused).toBe(true);
    expect(initial.durationMs).toBe(200000);
    expect(initial.progressMs).toBe(1000);
    expect(initial.context?.uri).toBe('spotify:playlist:p1');

    adapter.play();
    expect(calls).toContainEqual(['resume']);
    expect(adapter.getState().paused).toBe(false);
    adapter.togglePlay();
    expect(calls.filter((c) => c[0] === 'pause')).toHaveLength(1);
    expect(adapter.getState().paused).toBe(true);
    adapter.togglePlay();
    expect(calls.filter((c) => c[0] === 'resume')).toHaveLength(2);

    adapter.seek(5000);
    adapter.setShuffle(true);
    adapter.setRepeat('track');
    adapter.setVolume(0.3);
    adapter.playUri('spotify:track:x', 'spotify:playlist:y');

    expect(calls).toContainEqual(['seekTo', 5000]);
    expect(calls).toContainEqual(['setShuffle', true]);
    expect(calls).toContainEqual(['setRepeat', 2]);
    expect(calls).toContainEqual(['setVolume', 0.3]);
    const playCall = calls.find((c) => c[0] === 'play');
    expect(playCall?.[1]).toEqual({ uri: 'spotify:track:x' });
    expect(playCall?.[2]?.uri).toBe('spotify:playlist:y');
    expect(adapter.getProgressMs()).toBeGreaterThanOrEqual(1000);
    expect(adapter.getDurationMs()).toBe(200000);
  });
});

describe('queue adapter fallbacks', () => {
  it('reads queue state from Player.origin and uses Platform/PlayerAPI queue actions when Queue is absent', () => {
    const calls: any[] = [];
    installWindow({
      Player: {
        data: {
          item: { uri: 'spotify:track:cur', name: 'Now', artists: [] },
          context: { uri: 'spotify:playlist:ctx', metadata: { name: 'Ctx' } }
        },
        origin: {
          _queue: {
            _queue: {
              nextTracks: [
                { contextTrack: { uri: 'spotify:track:n1', metadata: { title: 'Next One', artist_name: 'A', duration: '180000' } } },
                { uri: 'spotify:track:n2', name: 'Next Two' }
              ],
              prevTracks: [{ uri: 'spotify:track:p1', name: 'Prev' }]
            },
            removeFromQueue: (arg: any) => calls.push(['removeFromQueue', arg])
          }
        }
      },
      Platform: {
        PlayerAPI: {
          addToQueue: (arg: any, hint?: any) => calls.push(['addToQueue', arg, hint])
        }
      }
    });
    const adapter = createQueueAdapter();
    const q0 = adapter.getState();
    expect(q0.loading).toBe(false);
    expect(q0.current?.track.name).toBe('Now');
    expect(q0.next).toHaveLength(2);
    expect(q0.next[0].track.name).toBe('Next One');
    expect(q0.next[1].track.name).toBe('Next Two');
    expect(q0.previous).toHaveLength(1);
    expect(q0.contextName).toBe('Ctx');

    adapter.add({ uri: 'spotify:track:added' } as any, 'next');
    const addCall = calls.find((c) => c[0] === 'addToQueue');
    expect(addCall?.[1]).toEqual([{ uri: 'spotify:track:added' }]);

    const nextId = q0.next[0].queueId;
    adapter.remove(nextId);
    const removeCall = calls.find((c) => c[0] === 'removeFromQueue');
    expect(removeCall).toBeTruthy();
    expect(removeCall[1]).toEqual([{ uri: 'spotify:track:n1' }]);
    expect(adapter.getState().next.some((i) => i.queueId === nextId)).toBe(false);
  });

  it('resolves Platform.QueueAPI state/actions including clearQueue', () => {
    const calls: any[] = [];
    const sp = {
      Platform: {
        QueueAPI: {
          getState: () => ({
            nextUp: [{ uri: 'spotify:track:a' }],
            queued: [{ uri: 'spotify:track:b' }],
            current: { uri: 'spotify:track:current' }
          }),
          addToQueue: (arg: any) => calls.push(['add', arg]),
          removeFromQueue: (arg: any) => calls.push(['remove', arg]),
          clearQueue: () => calls.push(['clear'])
        }
      }
    };
    const snapshot = resolveQueueSnapshot(sp);
    expect(snapshot.source).toBe('Platform.QueueAPI.state');
    expect(snapshot.current?.uri).toBe('spotify:track:current');
    expect(snapshot.next.map((x: any) => x.uri)).toEqual(['spotify:track:a', 'spotify:track:b']);
    expect(findQueueAction(sp, 'clear')?.path).toBe('Spicetify.Platform.QueueAPI.clearQueue');
    expect(callQueueAction(sp, 'clear', [[]])).toEqual({ ok: true, path: 'Spicetify.Platform.QueueAPI.clearQueue' });
    expect(calls).toContainEqual(['clear']);
  });

  it('throws a clear error when no queue add fallback exists', () => {
    installWindow({ Player: {}, Platform: {} });
    const adapter = createQueueAdapter();
    expect(() => adapter.add({ uri: 'spotify:track:x' } as any, 'end')).toThrow(/Queue add is not available/);
    expect(() => adapter.remove('missing')).toThrow(/Queue remove is not available/);
  });
});

describe('native shell active-only hiding', () => {
  it('marks native nodes active and release clears hidden attributes, inert, and state', () => {
    const docEl = makeElementMock();
    const body = makeElementMock();
    const main = makeElementMock();
    const top = makeElementMock();
    const stray = makeElementMock();
    stray.setAttribute('data-spline-native', 'hidden');
    const nodes = [main, top, stray];
    g.document = {
      documentElement: docEl,
      body,
      querySelector(selector: string) {
        if (selector === '#main') return main;
        if (selector === '.Root__top-container') return top;
        return null;
      },
      querySelectorAll(selector: string) {
        if (selector === '[data-spline-native]') return nodes.filter((n) => n.hasAttribute('data-spline-native'));
        return [];
      }
    };

    nativeShell.hide();
    expect(docEl.getAttribute('data-spline-state')).toBe('active');
    expect(main.getAttribute('data-spline-native')).toBe('hidden');
    expect(main.hasAttribute('inert')).toBe(true);
    expect(top.hasAttribute('inert')).toBe(true);
    expect(body.hasAttribute('inert')).toBe(false);

    nativeShell.release();
    expect(docEl.getAttribute('data-spline-state')).toBe('released');
    expect(main.hasAttribute('data-spline-native')).toBe(false);
    expect(top.hasAttribute('data-spline-native')).toBe(false);
    expect(stray.hasAttribute('data-spline-native')).toBe(false);
    expect(main.hasAttribute('inert')).toBe(false);
    expect(top.hasAttribute('inert')).toBe(false);
  });

  it('theme CSS hides native chrome and the host unless data-spline-state is active', () => {
    const css = sourceFile('../theme/user.css');
    expect(css).toContain('html[data-spline-state="active"]');
    expect(css).toMatch(/html:not\(\[data-spline-state="active"\]\)\s+#spline-root\s*\{[^}]*display:\s*none\s*!important/);
    expect(css).toMatch(/html\[data-spline-state="active"\]\s+#spline-root\s*\{[^}]*background-color:/);
    const baseRule = css.match(/(^|\n)#spline-root\s*\{([^}]*)\}/);
    expect(baseRule?.[2]).toBeTruthy();
    expect(baseRule?.[2]).not.toMatch(/background/);
    expect(baseRule?.[2]).toMatch(/pointer-events:\s*none/);
    expect(css).not.toMatch(/spline-boot-failsafe|@keyframes/);
    expect(css).not.toMatch(/data-spline-native/);
    expect(css).not.toMatch(/(^|\n)\s*html\s*\{/);
    expect(css).not.toMatch(/(^|\n)\s*body\s*\{/);
    expect(css).not.toMatch(/overflow\s*:\s*hidden/);
    expect(css).not.toMatch(/background\s*:\s*#000/i);
  });

  it('boot order mounts and paints the overlay before hiding native chrome', () => {
    const main = sourceFile('../src/main.ts');
    const mountIndex = main.indexOf('mountHost(adapters');
    const waitIndex = main.indexOf('await waitForOverlayPaint');
    const hideIndex = main.indexOf('nativeShell.hide()');
    expect(mountIndex).toBeGreaterThan(-1);
    expect(waitIndex).toBeGreaterThan(mountIndex);
    expect(hideIndex).toBeGreaterThan(waitIndex);
    expect(main.slice(0, mountIndex)).not.toContain('nativeShell.hide()');
  });

  it('CrashGuard fails safe immediately and renders nothing instead of a recovery screen', () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      const calls: string[] = [];
      const guard = new CrashGuard({
        children: 'overlay',
        onFailSafe: (reason) => calls.push(reason)
      });
      const crashedState = CrashGuard.getDerivedStateFromError();
      guard.state = crashedState;
      expect(guard.render()).toBeNull();
      guard.componentDidCatch(new Error('boom'), { componentStack: ' stack' } as any);
      expect(calls).toEqual([`render-crash-${CrashGuard.crashes}`]);
      expect(errorSpy).toHaveBeenCalled();
    } finally {
      errorSpy.mockRestore();
    }
    const source = sourceFile('../src/host/crashGuard.tsx');
    expect(source).not.toContain('Recovering interface');
    expect(source).not.toMatch(/setTimeout|setState/);
  });

  it('releases native UI and removes a leftover host even when teardown is empty or fails', async () => {
    const { recoverFromFailure, restoreNativeUi } = await import('../src/host/recovery');
    const { cleanupHost } = await import('../src/host/mount');
    const docEl = makeElementMock();
    const body = makeElementMock();
    const removed: string[] = [];
    const host = { id: 'spline-root', remove() { removed.push('spline-root'); hosts = hosts.filter((h) => h !== host); } };
    let hosts: any[] = [host];
    g.document = {
      documentElement: docEl,
      body,
      getElementById(id: string) { return id === 'spline-root' ? hosts[0] || null : null; },
      querySelector(selector: string) { return null; },
      querySelectorAll(selector: string) {
        if (selector === '#spline-root') return hosts;
        if (selector === '[data-spline-native]') return [];
        return [];
      }
    };
    docEl.setAttribute('data-spline-state', 'active');
    cleanupHost();
    expect(removed).toEqual(['spline-root']);
    hosts = [{ id: 'spline-root', remove() { removed.push('leftover'); } }];
    docEl.setAttribute('data-spline-state', 'active');
    recoverFromFailure(() => { throw new Error('teardown failed'); });
    expect(docEl.getAttribute('data-spline-state')).toBe('released');
    expect(removed).toContain('leftover');
    hosts = [];
    docEl.setAttribute('data-spline-state', 'active');
    restoreNativeUi();
    expect(docEl.getAttribute('data-spline-state')).toBe('released');
  });

  it('source fail-safe tears down to a released native UI even when mounted is null', () => {
    const main = sourceFile('../src/main.ts');
    expect(main).toContain('recoverFromFailure(teardown)');
    expect(main).toContain('try { cleanupHost(); } catch {}');
    expect(main).toContain("stopSpline('host-missing'");
    expect(main).toContain('data-spline-state');
    expect(sourceFile('../src/host/mount.tsx')).toContain('cleanupHost();');
    expect(sourceFile('../src/host/mount.tsx')).toContain('} catch (error) {');
  });
});
