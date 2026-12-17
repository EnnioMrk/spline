import type { UserAdapter } from '../model/adapter';
import type { User } from '../model/types';
import { normalizeArtist, normalizeTrack, normalizeUser } from '../model/normalize';
import { cosmosGet, spicetify } from './fetch';
import { extractList, isRecord, mapSafe, toErrorMessage, unwrapEntity } from './raw';

function hasIdentity(raw: any): boolean {
  if (!isRecord(raw)) return false;
  return Boolean(raw.id || raw.username || raw.uri || raw.displayName || raw.display_name || raw.name || raw.profile?.name);
}

function userInput(raw: any, initialProduct?: string): any {
  return {
    ...raw,
    id: raw?.id ?? raw?.username ?? raw?.uri,
    name: raw?.displayName ?? raw?.display_name ?? raw?.name ?? raw?.profile?.name ?? raw?.username ?? raw?.id,
    avatar: raw?.avatar ?? raw?.images ?? raw?.imageUrl ?? raw?.profile?.image ?? raw?.profile?.avatar,
    followers: raw?.followers?.total ?? raw?.followers,
    product: raw?.product ?? initialProduct,
    bio: raw?.bio ?? raw?.profile?.biography ?? raw?.profile?.bio?.text
  };
}

async function platformProfile(sp: any): Promise<any> {
  const api = sp?.Platform?.UserAPI;
  if (!api) return null;
  for (const method of ['getUser', 'getProfile', 'getCurrentUser']) {
    if (typeof api[method] !== 'function') continue;
    for (const args of [[], [{}]]) {
      try {
        const response = await api[method](...args);
        const raw = unwrapEntity(Array.isArray(response) ? response.find((entry) => isRecord(entry)) : response);
        if (hasIdentity(raw)) return raw;
      } catch {
        // Try the next Platform method or argument shape.
      }
    }
  }
  return null;
}

export function createUserAdapter(): UserAdapter {
  return {
    async getProfile(): Promise<User> {
      const sp = spicetify();
      const initialProduct = sp?.Platform?.initialProductState?.product;

      let baseRaw: any = null;
      let lastError: any = null;
      const fromPlatform = await platformProfile(sp).catch((error) => { lastError = error; return null; });
      if (fromPlatform) {
        baseRaw = fromPlatform;
      } else {
        try {
          const me = await cosmosGet<any>('https://api.spotify.com/v1/me');
          const candidate = unwrapEntity(me);
          if (hasIdentity(candidate)) baseRaw = candidate;
        } catch (error) {
          lastError = error;
        }
      }

      if (!baseRaw) {
        if (lastError) throw lastError instanceof Error ? lastError : new Error(toErrorMessage(lastError, 'Spotify did not return your profile.'));
        throw new Error('Not signed in.');
      }

      const base = normalizeUser(userInput(baseRaw, initialProduct));
      if (!base.id && base.uri) base.id = base.uri.split(':').pop() || '';

      const [artistsSettled, tracksSettled] = await Promise.allSettled([
        cosmosGet<any>('https://api.spotify.com/v1/me/top/artists?limit=4&time_range=long_term'),
        cosmosGet<any>('https://api.spotify.com/v1/me/top/tracks?limit=4&time_range=long_term')
      ]);
      const topArtists = artistsSettled.status === 'fulfilled'
        ? mapSafe(extractList(artistsSettled.value, ['items', 'results', 'data']), (entry: any) => {
          const raw = unwrapEntity(entry);
          return isRecord(raw) ? normalizeArtist(raw) : null;
        })
        : Array.isArray(baseRaw?.topArtists)
          ? mapSafe(baseRaw.topArtists, (entry: any) => normalizeArtist(unwrapEntity(entry) ?? entry))
          : undefined;
      const topTracks = tracksSettled.status === 'fulfilled'
        ? mapSafe(extractList(tracksSettled.value, ['items', 'results', 'data']), (entry: any) => {
          const raw = unwrapEntity(entry);
          return isRecord(raw) ? normalizeTrack(raw) : null;
        })
        : Array.isArray(baseRaw?.topTracks)
          ? mapSafe(baseRaw.topTracks, (entry: any) => normalizeTrack(unwrapEntity(entry) ?? entry))
          : undefined;
      return { ...base, topArtists, topTracks };
    }
  };
}
