const PREFIX = 'spline:';

export const hostStorage = {
  get<T>(key: string, fallback: T): T {
    try {
      const raw = window.localStorage.getItem(PREFIX + key);
      if (raw == null) return fallback;
      return JSON.parse(raw) as T;
    } catch {
      return fallback;
    }
  },
  set<T>(key: string, value: T): void {
    try {
      window.localStorage.setItem(PREFIX + key, JSON.stringify(value));
    } catch {
      // LocalStorage can be full or blocked. Ignore and keep running.
    }
  },
  remove(key: string): void {
    try {
      window.localStorage.removeItem(PREFIX + key);
    } catch {
      // ignore
    }
  }
};

export const DISABLED_KEY = 'disabled:v1';
export const LAST_ROUTE_KEY = 'lastRoute:v1';
