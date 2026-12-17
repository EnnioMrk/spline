import type { PlatformAdapter } from '../model/adapter';
import { DISABLED_KEY, hostStorage } from '../host/storage';
import { getProbeReport } from './probes';

export function createPlatformAdapter(): PlatformAdapter {
  return {
    getInfo() {
      return getProbeReport().info;
    },
    openExternal(url: string) {
      if (!/^https:\/\/(open\.spotify\.com|accounts\.spotify\.com|www\.spotify\.com|spicetify\.app)\//.test(url)) return;
      const sp: any = (window as any).Spicetify;
      try {
        if (typeof sp?.Platform?.openExternal === 'function') { sp.Platform.openExternal(url); return; }
        if (typeof sp?.openURL === 'function') { sp.openURL(url); return; }
      } catch {}
      try { window.open(url, '_blank', 'noopener,noreferrer'); } catch {}
    },
    async copyText(text: string) {
      try {
        await navigator.clipboard.writeText(text);
        return;
      } catch {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        try { document.execCommand('copy'); } finally { document.body.removeChild(ta); }
      }
    },
    getStorage<T>(key: string, fallback: T): T {
      try {
        const sp: any = (window as any).Spicetify;
        if (sp?.LocalStorage?.get) {
          const val = sp.LocalStorage.get('spline:' + key);
          if (val != null && val !== '') {
            if (typeof val === 'string') {
              try { return JSON.parse(val) as T; } catch { return val as unknown as T; }
            }
            return val as T;
          }
        }
      } catch {}
      return hostStorage.get<T>(key, fallback);
    },
    setStorage<T>(key: string, value: T): void {
      try {
        const sp: any = (window as any).Spicetify;
        if (sp?.LocalStorage?.set) {
          sp.LocalStorage.set('spline:' + key, value);
        }
      } catch {}
      hostStorage.set(key, value);
    }
  };
}

export function isSplineDisabled(): boolean {
  try {
    return Boolean(hostStorage.get<boolean>(DISABLED_KEY, false));
  } catch {
    return false;
  }
}
export function setSplineDisabled(disabled: boolean) {
  hostStorage.set(DISABLED_KEY, disabled);
}
