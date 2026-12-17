// Tolerant helpers for untyped Spotify Platform and Cosmos payloads.
// Responses vary between builds: arrays, paginated objects, nested trees,
// undefined values, and per-item failures must not stop the caller.

export function isRecord(value: any): value is Record<string, any> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

export function extractList(
  value: any,
  keys: string[] = ['items', 'itemsV2', 'results', 'entries', 'list', 'contents', 'data'],
  depth = 0
): any[] {
  if (value == null || depth > 8) return [];
  if (Array.isArray(value)) return value;
  if (!isRecord(value)) return [];
  for (const key of keys) {
    if (!(key in value) || value[key] == null) continue;
    if (Array.isArray(value[key])) return value[key];
    const nested = extractList(value[key], keys, depth + 1);
    if (nested.length || Array.isArray(value[key])) return nested;
  }
  return [];
}

export function collectLibraryItems(value: any, depth = 0): any[] {
  if (value == null || depth > 10) return [];
  if (Array.isArray(value)) {
    const out: any[] = [];
    for (const entry of value) out.push(...collectLibraryItems(entry, depth + 1));
    return out;
  }
  if (!isRecord(value)) return [];
  const hasIdentity = Boolean(value.uri || value.id || value.name || value.title);
  const isFolder = value.type === 'folder' || String(value.uri || '').includes(':folder:');
  if (Array.isArray(value.items) && (!hasIdentity || isFolder)) {
    return collectLibraryItems(value.items, depth + 1);
  }
  if (!hasIdentity) {
    for (const key of ['items', 'contents', 'data', 'results']) {
      if (value[key] != null) {
        const nested = collectLibraryItems(value[key], depth + 1);
        if (nested.length || Array.isArray(value[key])) return nested;
      }
    }
  }
  return [value];
}

export function unwrapEntity(value: any): any {
  let current = value;
  for (let i = 0; i < 8; i++) {
    if (!isRecord(current)) break;
    if (current.uri || current.id || current.name || current.title || current.username || current.displayName || current.display_name) {
      break;
    }
    const keys = ['item', 'data', 'entity', 'content', 'track', 'node', 'value', 'user', 'profile'];
    let next: any = null;
    for (const key of keys) {
      const candidate = current[key];
      if (isRecord(candidate) || Array.isArray(candidate)) {
        next = candidate;
        break;
      }
    }
    if (!next) break;
    if (Array.isArray(next)) {
      current = next.find((entry) => isRecord(entry)) ?? null;
    } else {
      current = next;
    }
  }
  return current;
}

export function mapSafe<T, R>(items: any[], fn: (item: T, index: number) => R | null | undefined): R[] {
  const out: R[] = [];
  for (let i = 0; i < items.length; i++) {
    try {
      const result = fn(items[i] as T, i);
      if (result != null) out.push(result);
    } catch {
      // One malformed item must not drop the rest of the list.
    }
  }
  return out;
}

export function firstError(results: Array<{ status: 'fulfilled' | 'rejected'; reason?: any; value?: any }>): any {
  const failed = results.find((result) => result.status === 'rejected');
  return failed && failed.status === 'rejected' ? failed.reason : null;
}

export function toErrorMessage(error: any, fallback: string): string {
  if (error instanceof Error && error.message) return error.message;
  if (error && typeof error.message === 'string' && error.message) return error.message;
  return fallback;
}
