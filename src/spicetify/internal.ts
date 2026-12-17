import { cosmosGet, spicetify } from './fetch';

export function graphQLRequest(sp: any): ((definition: any, variables?: any, context?: any) => Promise<any>) | null {
  const graphql = sp?.GraphQL;
  if (!graphql) return null;
  if (typeof graphql.Request === 'function') return graphql.Request.bind(graphql);
  if (typeof graphql.request === 'function') return graphql.request.bind(graphql);
  if (typeof graphql.Handler === 'function') return graphql.Handler(graphql.Context || {});
  return null;
}

export function definitionFromHash(sp: any, name: string, hash: string): any {
  const defs = sp?.GraphQL?.Definitions || {};
  if (defs[name]) return defs[name];
  const sibling = defs.getTrack ?? defs.getAlbum ?? Object.values(defs).find((value: any) => value && typeof value === 'object' && 'sha256Hash' in value);
  const Construct = sibling ? Object.getPrototypeOf(sibling)?.constructor : null;
  if (typeof Construct === 'function' && Construct !== Object) {
    try {
      return new Construct(name, 'query', hash, null);
    } catch {
      // Use the plain definition shape below.
    }
  }
  return { name, operation: 'query', sha256Hash: hash, value: null };
}

export function graphQLDefinition(sp: any, name: string, hash?: string): any {
  const defs = sp?.GraphQL?.Definitions || {};
  if (defs[name]) return defs[name];
  if (hash && /^[0-9a-f]{64}$/i.test(hash)) return definitionFromHash(sp, name, hash);
  return null;
}

export async function fetchSpotifyJson(url: string): Promise<any> {
  const sp: any = spicetify();
  const token = sp?.Platform?.AuthorizationAPI?.getState?.()?.token?.accessToken
    || sp?.Platform?.Session?.accessToken;
  if (typeof token === 'string' && token) {
    try {
      const headers: Record<string, string> = { Authorization: `Bearer ${token}` };
      const version = sp?.Platform?.version ?? sp?.Config?.version;
      if (version) headers['Spotify-App-Version'] = String(version);
      const platform = sp?.Platform?.PlatformData?.app_platform;
      if (platform) headers['App-Platform'] = String(platform);
      const res = await fetch(url, { headers });
      if (res.ok) return await res.json();
    } catch {
      // Fall through to CosmosAsync.
    }
  }
  return cosmosGet<any>(url);
}

const bundleHashes = new Map<string, { at: number; hashes: Record<string, string> }>();
const BUNDLE_TTL_MS = 10 * 60_000;

export async function discoverOperationHashes(bundles: string[], filter?: RegExp): Promise<Record<string, string>> {
  const hashes: Record<string, string> = {};
  for (const bundle of bundles) {
    const cached = bundleHashes.get(bundle);
    let map: Record<string, string>;
    if (cached && Date.now() - cached.at < BUNDLE_TTL_MS) {
      map = cached.hashes;
    } else {
      map = {};
      try {
        const res = await fetch(bundle, { cache: 'force-cache' });
        if (res.ok) {
          const text = await res.text();
          for (const match of text.matchAll(/Definitions\[["']([^"']+)["']\]\s*=\s*new\s+[\w$.]+\(\s*["']([^"']+)["']\s*,\s*["']query["']\s*,\s*["']([0-9a-f]{64})["']/g)) {
            if (match[1]) map[match[1]] = match[3];
          }
          for (const match of text.matchAll(/["']([A-Za-z0-9_]+)["']\s*,\s*["']query["']\s*,\s*["']([0-9a-f]{64})["']/g)) {
            if (!map[match[1]]) map[match[1]] = match[2];
          }
        }
      } catch {
        // Bundle discovery is best effort.
      }
      bundleHashes.set(bundle, { at: Date.now(), hashes: map });
    }
    for (const [name, hash] of Object.entries(map)) {
      if (!filter || filter.test(name)) hashes[name] = hash;
    }
  }
  return hashes;
}

export function sha256HashOf(definition: any): string {
  return typeof definition?.sha256Hash === 'string' ? definition.sha256Hash : '';
}
