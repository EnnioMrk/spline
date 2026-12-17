// Shared helpers for Spotify hosts through Spicetify.CosmosAsync.
import { getSpicetify } from './compat';

export function spicetify(): any {
  return getSpicetify();
}

export interface SpotifyErrorInfo {
  status?: number;
  message?: string;
  retryAfter?: number;
}

function positiveStatus(...values: any[]): number | undefined {
  for (const value of values) {
    const n = Number(value);
    if (Number.isFinite(n) && n >= 400) return n;
  }
  return undefined;
}

function headerValue(headers: any, name: string): any {
  if (!headers) return undefined;
  if (typeof headers.get === 'function') {
    try {
      const value = headers.get(name);
      if (value != null) return value;
    } catch {}
  }
  const lower = name.toLowerCase();
  if (typeof headers === 'object') {
    for (const key of Object.keys(headers)) {
      if (key.toLowerCase() === lower) return headers[key];
    }
  }
  return undefined;
}

function retryAfterValue(...values: any[]): number | undefined {
  for (const value of values) {
    if (value == null || value === '') continue;
    const headers = value?.headers ?? value?.response?.headers ?? value?.body?.headers;
    const raw = value?.retryAfter ?? value?.retry_after ?? headerValue(headers, 'retry-after');
    if (raw == null || raw === '') continue;
    if (typeof raw === 'number' && Number.isFinite(raw) && raw >= 0) return raw;
    const text = String(raw).trim();
    if (/^\d+(?:\.\d+)?$/.test(text)) return Number(text);
    const date = Date.parse(text);
    if (Number.isFinite(date)) return Math.max(0, (date - Date.now()) / 1000);
  }
  return undefined;
}

// Spicetify.CosmosAsync and some Platform calls resolve with an error object
// instead of rejecting. Detect that shape so callers never treat it as data.
export function spotifyErrorInfo(value: any): SpotifyErrorInfo | null {
  if (!value || typeof value !== 'object') return null;
  const retryAfter = retryAfterValue(value, value.body);
  const rawError = value.error;
  if (rawError != null && rawError !== '' && rawError !== false) {
    if (typeof rawError === 'string') {
      const status = positiveStatus(value.code, value.status, value.statusCode);
      const message = String(value.message ?? value.error_description ?? rawError ?? '').trim();
      return { status, message: message || rawError, retryAfter };
    }
    if (typeof rawError === 'object') {
      const status = positiveStatus(rawError.status, rawError.code, rawError.statusCode, value.code, value.status);
      const message = String(rawError.message ?? rawError.error ?? value.message ?? 'Spotify request failed').trim();
      return { status, message: message || 'Spotify request failed', retryAfter };
    }
  }
  const status = positiveStatus(value.status, value.statusCode, value.code);
  if (status && (value.message || value.stack || value.error_description)) {
    return { status, message: String(value.message ?? value.error_description ?? 'Spotify request failed'), retryAfter };
  }
  return null;
}

function unwrapCosmosEnvelope(value: any): any {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return value;
  if (typeof value.status !== 'number') return value;
  const isEnvelope = 'body' in value || 'headers' in value || typeof value.uri === 'string';
  if (!isEnvelope) return value;
  if (value.status >= 400) {
    const info = spotifyErrorInfo(value) || spotifyErrorInfo(value.body);
    throw spotifyError({
      status: value.status,
      message: info?.message || (typeof value.body?.error === 'string' ? value.body.error : 'Spotify request failed'),
      retryAfter: info?.retryAfter
    });
  }
  return value.body;
}

export function spotifyError(info: SpotifyErrorInfo, fallback = 'Spotify request failed'): Error {
  const head = info.status ? `Spotify request failed (HTTP ${info.status})` : 'Spotify request failed';
  const detail = info.message && info.message !== fallback ? `: ${info.message}` : '';
  const err = new Error(`${head}${detail || (fallback !== 'Spotify request failed' ? `: ${fallback}` : '')}`);
  (err as any).status = info.status;
  if (info.retryAfter != null) (err as any).retryAfter = info.retryAfter;
  return err;
}

export function assertNoSpotifyError<T>(value: T, fallback = 'Spotify request failed'): T {
  const info = spotifyErrorInfo(value);
  if (info) throw spotifyError(info, fallback);
  return value;
}

export async function cosmosGet<T = any>(url: string, options?: any): Promise<T> {
  const sp = spicetify();
  const cosmos = sp?.CosmosAsync;
  if (typeof cosmos?.get !== 'function') {
    throw new Error('Spicetify.CosmosAsync.get is not available');
  }
  const raw = await cosmos.get.call(cosmos, url, options);
  const result = unwrapCosmosEnvelope(raw);
  if (result == null) throw new Error('Spotify request returned no data');
  return assertNoSpotifyError(result, 'Spotify request failed');
}


/**
 * Fetch a JSON API outside Spotify. Spicetify.CosmosAsync can relay external
 * requests from the Spotify renderer, where CORS would block a plain fetch.
 */
export async function externalGet<T = any>(url: string, headers?: Record<string, string>): Promise<T> {
  const sp = spicetify();
  const cosmos = sp?.CosmosAsync;
  let lastError: any = null;
  if (typeof cosmos?.get === 'function') {
    const attempts = [
      () => cosmos.get.call(cosmos, url, null, headers),
      () => cosmos.get.call(cosmos, url, { headers })
    ];
    for (const attempt of attempts) {
      try {
        const raw = await attempt();
        const result = unwrapCosmosEnvelope(raw);
        if (result != null) return assertNoSpotifyError(result as T, 'Request failed');
      } catch (error) {
        lastError = error;
      }
    }
  }
  if (typeof fetch === 'function') {
    try {
      const res = await fetch(url, { headers: { Accept: 'application/json', ...(headers || {}) } });
      if (!res.ok) throw new Error(`Request failed (HTTP ${res.status})`);
      return (await res.json()) as T;
    } catch (error) {
      lastError = error;
    }
  }
  throw lastError || new Error('Request failed');
}

export async function cosmosPost<T = any>(url: string, body?: any): Promise<T> {
  const sp = spicetify();
  const cosmos = sp?.CosmosAsync;
  if (typeof cosmos?.post === 'function') {
    const result = unwrapCosmosEnvelope(await cosmos.post.call(cosmos, url, body));
    return assertNoSpotifyError(result, 'Spotify request failed');
  }
  if (typeof cosmos?.put === 'function') {
    const result = unwrapCosmosEnvelope(await cosmos.put.call(cosmos, url, body));
    return assertNoSpotifyError(result, 'Spotify request failed');
  }
  throw new Error('CosmosAsync.post is not available');
}

export async function cosmosPut<T = any>(url: string, body?: any): Promise<T> {
  const sp = spicetify();
  const cosmos = sp?.CosmosAsync;
  if (typeof cosmos?.put === 'function') {
    const result = unwrapCosmosEnvelope(await cosmos.put.call(cosmos, url, body));
    return assertNoSpotifyError(result, 'Spotify request failed');
  }
  throw new Error('CosmosAsync.put is not available');
}

export async function cosmosDel<T = any>(url: string, body?: any): Promise<T> {
  const sp = spicetify();
  const cosmos = sp?.CosmosAsync;
  if (typeof cosmos?.del === 'function') {
    const result = unwrapCosmosEnvelope(await cosmos.del.call(cosmos, url, body));
    return assertNoSpotifyError(result, 'Spotify request failed');
  }
  throw new Error('CosmosAsync.del is not available');
}

export function isSpotifyHost(url: string): boolean {
  try {
    const u = new URL(url);
    return /(^|\.)spotify\.com$/.test(u.hostname) || /(^|\.)spotifycdn\.com$/.test(u.hostname) || /(^|\.)scdn\.co$/.test(u.hostname);
  } catch {
    return false;
  }
}

const ALLOWED_API_HOSTS = ['api.spotify.com', 'spclient.wg.spotify.com', 'api-partner.spotify.com', 'pathfinder.spotify.com'];
export function safeSpotifyUrl(url: string): string {
  const u = new URL(url);
  if (!ALLOWED_API_HOSTS.includes(u.hostname) && !/(^|\.)spotify\.com$/.test(u.hostname)) {
    throw new Error('Refused non-Spotify host');
  }
  return url;
}
