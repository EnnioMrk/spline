import { create } from 'zustand';
import type {
  ContextMenuState,
  DialogState,
  LibraryData,
  Route,
  Toast
} from '../model/types';

export interface Settings {
  themeMode: 'system' | 'dark' | 'light';
  accent: 'cobalt' | 'red' | 'sky' | 'amber' | 'violet';
  accentHue: number;
  language: string;
  sidebarShow: boolean;
  sidebarPinnedOnly: boolean;
  popupMorph: boolean;
  coverGlow: boolean;
  reduceMotion: boolean;
  searchMode: 'morph' | 'slide';
  searchModeExplicit?: boolean;
  settingsVersion?: number;
  doubleClickAction: 'play' | 'queue' | 'like';
  defaultContext: 'album' | 'playlist';
  pauseOnDeviceChange: boolean;
  autoplay: boolean;
  shortcuts: Record<string, string>;
  pinned: string[];
  hidden: string[];
}

export const DEFAULT_SETTINGS: Settings = {
  themeMode: 'dark',
  accent: 'cobalt',
  accentHue: 0,
  language: 'en',
  sidebarShow: true,
  sidebarPinnedOnly: false,
  popupMorph: true,
  coverGlow: true,
  reduceMotion: false,
  searchMode: 'slide',
  searchModeExplicit: false,
  settingsVersion: 2,
  doubleClickAction: 'play',
  defaultContext: 'album',
  pauseOnDeviceChange: false,
  autoplay: true,
  shortcuts: {
    search: 'Mod+K',
    queue: 'Mod+Q',
    fullscreen: 'F',
    playPause: 'Space',
    next: 'Mod+ArrowRight',
    previous: 'Mod+ArrowLeft',
    seekForward: 'ArrowRight',
    seekBack: 'ArrowLeft',
    like: 'Mod+L',
    mute: 'M',
    back: 'Escape'
  },
  pinned: [],
  hidden: []
};

export const SETTINGS_VERSION = 2;

const ACCENT_IDS: Settings['accent'][] = ['cobalt', 'red', 'sky', 'amber', 'violet'];

function migrateAccent(value: unknown): Settings['accent'] {
  return ACCENT_IDS.includes(value as Settings['accent']) ? (value as Settings['accent']) : DEFAULT_SETTINGS.accent;
}

export function migrateSettings(stored: Partial<Settings> | null | undefined): Settings {
  if (!stored || typeof stored !== 'object') return { ...DEFAULT_SETTINGS };
  const version = typeof stored.settingsVersion === 'number' ? stored.settingsVersion : 1;
  const explicit = stored.searchModeExplicit === true || version >= SETTINGS_VERSION;
  const validSearchMode = stored.searchMode === 'morph' || stored.searchMode === 'slide' ? stored.searchMode : undefined;
  const searchMode = explicit && validSearchMode ? validSearchMode : DEFAULT_SETTINGS.searchMode;
  return {
    ...DEFAULT_SETTINGS,
    ...stored,
    accent: migrateAccent(stored.accent),
    searchMode,
    searchModeExplicit: explicit,
    settingsVersion: SETTINGS_VERSION
  };
}

export interface AppStore {
  route: Route;
  history: Route[];
  historyIndex: number;
  queueOpen: boolean;
  searchOpen: boolean;
  fullscreenOpen: boolean;
  dialog: DialogState | null;
  dialogStack: DialogState[];
  toasts: Toast[];
  contextMenu: ContextMenuState | null;
  library: LibraryData | null;
  settings: Settings;
  routeKey: number;
  shellVisible: boolean;
  navigate(route: Route, opts?: { replace?: boolean }): void;
  back(): void;
  forward(): void;
  canBack(): boolean;
  canForward(): boolean;
  setQueueOpen(open: boolean): void;
  setSearchOpen(open: boolean): void;
  setFullscreenOpen(open: boolean): void;
  openDialog(dialog: DialogState): void;
  closeDialog(): void;
  closeAllDialogs(): void;
  pushToast(toast: Omit<Toast, 'id'> & { id?: string }): string;
  dismissToast(id: string): void;
  openContextMenu(menu: ContextMenuState | null): void;
  setLibrary(library: LibraryData): void;
  updateSettings(patch: Partial<Settings>): void;
  resetSettings(): void;
  togglePinned(id: string): void;
  hideSidebarItem(id: string): void;
  restoreSidebarItem(id: string): void;
}

let storageWriter: ((s: Settings) => void) | null = null;
let dialogSeq = 0;
export function bindSettingsPersistence(writer: (s: Settings) => void) {
  storageWriter = writer;
}

function sameRoute(a: Route, b: Route): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

export const useApp = create<AppStore>((set, get) => ({
  route: { name: 'home' },
  history: [{ name: 'home' }],
  historyIndex: 0,
  queueOpen: false,
  searchOpen: false,
  fullscreenOpen: false,
  dialog: null,
  dialogStack: [],
  toasts: [],
  contextMenu: null,
  library: null,
  settings: DEFAULT_SETTINGS,
  routeKey: 0,
  shellVisible: true,
  navigate(route, opts) {
    const s = get();
    if (sameRoute(s.route, route)) {
      set({ routeKey: s.routeKey + 1, searchOpen: false });
      return;
    }
    const history = opts?.replace ? s.history.slice(0, s.historyIndex).concat(route) : s.history.slice(0, s.historyIndex + 1).concat(route);
    const historyIndex = opts?.replace ? s.historyIndex : s.historyIndex + 1;
    set({ route, history, historyIndex, routeKey: s.routeKey + 1, searchOpen: false, queueOpen: false, fullscreenOpen: false });
  },
  back() {
    const s = get();
    if (s.historyIndex <= 0) return;
    const idx = s.historyIndex - 1;
    set({ historyIndex: idx, route: s.history[idx], routeKey: s.routeKey + 1, searchOpen: false, queueOpen: false, fullscreenOpen: false });
  },
  forward() {
    const s = get();
    if (s.historyIndex >= s.history.length - 1) return;
    const idx = s.historyIndex + 1;
    set({ historyIndex: idx, route: s.history[idx], routeKey: s.routeKey + 1, searchOpen: false, queueOpen: false, fullscreenOpen: false });
  },
  canBack: () => get().historyIndex > 0,
  canForward: () => get().historyIndex < get().history.length - 1,
  setQueueOpen(open) {
    set({ queueOpen: open });
  },
  setSearchOpen(open) {
    set({ searchOpen: open });
  },
  setFullscreenOpen(open) {
    set({ fullscreenOpen: open });
  },
  openDialog(dialog) {
    const uid = ++dialogSeq;
    const entry = { ...dialog, uid };
    const stack = [...get().dialogStack, entry];
    set({ dialogStack: stack, dialog: stack[stack.length - 1], contextMenu: null, searchOpen: false });
  },
  closeDialog() {
    const stack = get().dialogStack.slice(0, -1);
    set({ dialogStack: stack, dialog: stack[stack.length - 1] || null });
  },
  closeAllDialogs() {
    set({ dialogStack: [], dialog: null });
  },
  pushToast(toast) {
    const id = toast.id || `toast-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    set((s) => ({ toasts: [...s.toasts, { ...toast, id }].slice(-5) }));
    return id;
  },
  dismissToast(id) {
    set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
  },
  openContextMenu(menu) {
    set({ contextMenu: menu });
  },
  setLibrary(library) {
    set({ library });
  },
  updateSettings(patch) {
    const explicitSearchChoice = patch.searchMode != null && patch.searchMode !== get().settings.searchMode;
    const next = {
      ...get().settings,
      ...patch,
      ...(explicitSearchChoice ? { searchModeExplicit: true } : {}),
      settingsVersion: SETTINGS_VERSION
    };
    set({ settings: next });
    storageWriter?.(next);
  },
  resetSettings() {
    const next = { ...DEFAULT_SETTINGS, searchModeExplicit: false, settingsVersion: SETTINGS_VERSION };
    set({ settings: next });
    storageWriter?.(next);
  },
  togglePinned(id) {
    const s = get().settings;
    const pinned = s.pinned.includes(id) ? s.pinned.filter((p) => p !== id) : [...s.pinned, id];
    get().updateSettings({ pinned });
  },
  hideSidebarItem(id) {
    const s = get().settings;
    if (s.hidden.includes(id)) return;
    get().updateSettings({ hidden: [...s.hidden, id] });
  },
  restoreSidebarItem(id) {
    const s = get().settings;
    get().updateSettings({ hidden: s.hidden.filter((h) => h !== id) });
  }
}));

export const useSettings = () => useApp((s) => s.settings);
