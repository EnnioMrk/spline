import { createContext, useContext, useEffect, useMemo, useRef, useSyncExternalStore, type ReactNode } from 'react';
import type { SplineAdapters, Unsubscribe } from '../model/adapter';
import type { LibraryData, PlaybackState, QueueState } from '../model/types';
import { useApp, bindSettingsPersistence, migrateSettings, type Settings } from '../stores/app';
import { PlaybackClock } from './clock';

export interface AppRuntime {
  adapters: SplineAdapters;
  clock: PlaybackClock;
  failSafe?: (reason: string) => void;
}

const RuntimeContext = createContext<AppRuntime | null>(null);

const STORAGE_KEY = 'spline:settings:v1';

export function AppRuntimeProvider({ adapters, children, failSafe }: { adapters: SplineAdapters; children: ReactNode; failSafe?: (reason: string) => void }) {
  const clockRef = useRef<PlaybackClock>(new PlaybackClock());
  const runtime = useMemo<AppRuntime>(() => ({ adapters, clock: clockRef.current, failSafe }), [adapters, failSafe]);

  useEffect(() => {
    bindSettingsPersistence((settings) => {
      try {
        adapters.platform.setStorage(STORAGE_KEY, settings);
      } catch {
        // storage quota or unavailable
      }
    });
    try {
      const stored = adapters.platform.getStorage<Partial<Settings> | null>(STORAGE_KEY, null);
      if (stored && typeof stored === 'object') {
        useApp.getState().updateSettings(migrateSettings(stored));
      }
    } catch {
      // ignore bad storage
    }
  }, [adapters]);

  return <RuntimeContext.Provider value={runtime}>{children}</RuntimeContext.Provider>;
}

export function useRuntime(): AppRuntime {
  const ctx = useContext(RuntimeContext);
  if (!ctx) throw new Error('AppRuntimeProvider is missing');
  return ctx;
}

export function useAdapters(): SplineAdapters {
  return useRuntime().adapters;
}

function useAdapterStore<T>(subscribe: (cb: (state: T) => void) => Unsubscribe, getSnapshot: () => T, eventSub?: (cb: () => void) => Unsubscribe, onEvent?: () => void): T {
  const subscribeFn = (cb: () => void) => {
    const unsubs: Unsubscribe[] = [];
    unsubs.push(subscribe(() => cb()));
    if (eventSub && onEvent) unsubs.push(eventSub(() => { onEvent(); cb(); }));
    return () => unsubs.forEach((u) => u());
  };
  return useSyncExternalStore(subscribeFn, getSnapshot, getSnapshot);
}

export function usePlayerState(): PlaybackState {
  const { adapters, clock } = useRuntime();
  const state = useSyncExternalStore(
    (cb) => adapters.player.subscribe(() => cb()),
    () => adapters.player.getState(),
    () => adapters.player.getState()
  );
  useEffect(() => {
    clock.setState(state, adapters.player.getProgressMs());
  }, [state, adapters, clock]);
  useEffect(() => {
    const id = window.setInterval(() => {
      const s = adapters.player.getState();
      clock.setState(s, adapters.player.getProgressMs());
    }, 1000);
    return () => window.clearInterval(id);
  }, [adapters, clock]);
  return state;
}

export function useQueueState(): QueueState {
  const { adapters } = useRuntime();
  return useSyncExternalStore(
    (cb) => adapters.queue.subscribe(() => cb()),
    () => adapters.queue.getState(),
    () => adapters.queue.getState()
  );
}

export function useLibraryState(): LibraryData | null {
  const { adapters } = useRuntime();
  return useSyncExternalStore(
    (cb) => adapters.library.subscribe(() => cb()),
    () => adapters.library.getState(),
    () => adapters.library.getState()
  );
}

export function usePrefersReducedMotion(): boolean {
  const setting = useApp((s) => s.settings.reduceMotion);
  const media = typeof window !== 'undefined' && window.matchMedia ? window.matchMedia('(prefers-reduced-motion: reduce)').matches : false;
  return setting || media;
}

export function useThemeClass(): 'dark' | 'light' {
  const mode = useApp((s) => s.settings.themeMode);
  const [system, setSystem] = useStateMedia();
  if (mode === 'system') return system;
  return mode;
}

function useStateMedia(): ['dark' | 'light', (v: 'dark' | 'light') => void] {
  const ref = useRef<'dark' | 'light'>('dark');
  if (typeof window !== 'undefined' && window.matchMedia) {
    ref.current = window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
  }
  return [ref.current, () => {}];
}
