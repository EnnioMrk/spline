import type { QueueAdapter } from '../model/adapter';
import type { QueueItem, QueueState, Track } from '../model/types';
import { normalizeTrack } from '../model/normalize';
import {
  findQueueReorder,
  getPlayerState,
  getSpicetify,
  queueActionCandidates,
  resolveQueueSnapshot
} from './compat';

function queueTrack(entry: any, fallbackIndex: number): QueueItem {
  const raw = entry?.contextTrack ? entry.contextTrack : entry?.track ? entry.track : entry;
  const md = raw?.metadata || {};
  let track: Track;
  if (md.title || md.name) {
    track = normalizeTrack({
      uri: raw.uri || md.uri || '',
      name: md.title || md.name,
      artists: [{ name: md.artist_name || md.artistName || 'Unknown Artist', uri: md.artist_uri || '' }],
      album: { name: md.album_name || md.albumName || '', images: [{ url: md.image_xlarge_url || md.image_url || '' }] },
      cover: { url: md.image_xlarge_url || md.image_url || '' },
      duration: Number(md.duration || md.duration_ms || 0),
      explicit: md.is_explicit === 'true' || md.is_explicit === true
    });
  } else {
    track = normalizeTrack(raw);
  }
  return { queueId: String(entry?.queueId || `${track.uri}#${fallbackIndex}`), track };
}

function rawParts(entry: any): { uri: string; uid: string; ct: any } {
  const ct = entry?.contextTrack ?? entry?.track ?? entry ?? {};
  const md = ct?.metadata || entry?.metadata || {};
  const uri = String(ct?.uri || entry?.uri || md.uri || '');
  const uid = String(entry?.uid ?? ct?.uid ?? '');
  return { uri, uid, ct };
}

function rawEntryKey(entry: any): string {
  const { uri, uid, ct } = rawParts(entry);
  if (!uri && !uid) return '';
  if (uid) return `uid:${uid}`;
  const album = ct?.album?.uri || ct?.metadata?.album_uri || '';
  return `uri:${uri}|${album}`;
}

export function createQueueAdapter(): QueueAdapter {
  const listeners = new Set<(s: QueueState) => void>();
  let snapshot: QueueState = {
    current: null, previous: [], next: [],
    contextName: '', contextUri: '', loading: true,
    canReorder: Boolean(findQueueReorder(getSpicetify())),
    canUndoRemove: false
  };
  let lastSerialized = '';
  let rawEntryByQueueId = new Map<string, any>();
  let pendingRemovals: Array<{ key: string; until: number }> = [];

  const notify = () => {
    snapshot = { ...snapshot };
    listeners.forEach((fn) => { try { fn(snapshot); } catch {} });
  };

  const build = (): QueueState => {
    const sp = getSpicetify();
    const rawSnapshot = resolveQueueSnapshot(sp);
    const pdata = getPlayerState(sp) || {};
    const now = Date.now();
    pendingRemovals = pendingRemovals.filter((p) => p.until > now);
    const isPending = (entry: any) => {
      const key = rawEntryKey(entry);
      return Boolean(key) && pendingRemovals.some((p) => p.key === key);
    };

    const item = rawSnapshot.current || pdata.item;
    let current: QueueItem | null = null;
    if (item) {
      const track = normalizeTrack({
        ...item,
        cover: [item.cover, item.album?.cover, item.album?.images, item.album?.coverArt, item.images, item.coverArt],
        duration: item.duration?.milliseconds ?? item.durationMs ?? item.duration
      });
      current = { queueId: `current:${track.uri}`, track };
    }
    const prevRaw = rawSnapshot.previous.filter((entry: any) => !isPending(entry));
    const nextRaw = rawSnapshot.next.filter((entry: any) => !isPending(entry));
    const nextRawByQueueId = new Map<string, any>();
    const previous = prevRaw.map((e: any, i: number) => {
      const q = queueTrack(e, i);
      nextRawByQueueId.set(q.queueId, e);
      return q;
    });
    const next = nextRaw.map((e: any, i: number) => {
      const q = queueTrack(e, i);
      nextRawByQueueId.set(q.queueId, e);
      return q;
    });
    rawEntryByQueueId = nextRawByQueueId;
    const ctx = rawSnapshot.context || pdata.context;
    return {
      current,
      previous,
      next,
      contextName: String(ctx?.metadata?.name || ctx?.metadata?.title || ''),
      contextUri: String(ctx?.uri || ''),
      loading: false,
      canReorder: Boolean(findQueueReorder(sp)),
      canUndoRemove: false
    };
  };

  const refresh = () => {
    const next = build();
    const serial = JSON.stringify({ ...next, loading: false });
    if (serial === lastSerialized) return;
    lastSerialized = serial;
    snapshot = next;
    notify();
  };

  const sp0 = getSpicetify();
  const events = ['songchange', 'onplaypause'];
  for (const ev of events) {
    try { sp0?.Player?.addEventListener?.(ev, refresh); } catch {}
  }
  let poll: number | null = null;
  const startPoll = () => { if (poll == null) poll = window.setInterval(refresh, 1000); };
  const stopPoll = () => { if (poll != null) { window.clearInterval(poll); poll = null; } };
  refresh();

  const invokeQueue = (
    action: 'add' | 'remove' | 'clear',
    argumentSets: any[][]
  ): void => {
    const sp = getSpicetify();
    const candidates = queueActionCandidates(sp, action);
    if (!candidates.length) {
      throw new Error(`Queue ${action} is not available in this Spotify build`);
    }
    let lastError: any = null;
    for (const entry of candidates) {
      for (const args of argumentSets) {
        try {
          const result = entry.fn(...args);
          const after = () => {
            try { refresh(); } catch {}
          };
          if (result && typeof result.then === 'function') {
            result.then(after, () => {});
          }
          return;
        } catch (error) {
          lastError = error;
        }
      }
    }
    throw lastError || new Error(`Queue ${action} is not available in this Spotify build`);
  };

  const adapter: QueueAdapter = {
    getState: () => snapshot,
    subscribe(listener) {
      listeners.add(listener);
      startPoll();
      return () => {
        listeners.delete(listener);
        if (!listeners.size) stopPoll();
      };
    },
    add(track, position) {
      void position;
      const payload = [{ uri: track.uri }];
      invokeQueue('add', [[payload]]);
      try { refresh(); } catch {}
    },
    remove(queueId) {
      const hasRemove = queueActionCandidates(getSpicetify(), 'remove').length > 0;
      if (!hasRemove) throw new Error('Queue remove is not available in this Spotify build');
      const item = snapshot.next.find((i) => i.queueId === queueId) || snapshot.previous.find((i) => i.queueId === queueId);
      if (!item) throw new Error('Queue item is no longer in the queue');
      const raw = rawEntryByQueueId.get(queueId);
      const parts = rawParts(raw || item.track);
      const uri = parts.uri || item.track.uri;
      if (!uri) throw new Error('Queue item has no Spotify URI');
      const payloadEntry: any = { uri };
      if (parts.uid) payloadEntry.uid = parts.uid;
      const payload = [payloadEntry];
      invokeQueue('remove', [[payload]]);
      // Remove the row and update the count immediately. Keep the entry hidden
      // until the host queue state catches up (or the hide expires).
      const key = rawEntryKey(raw || payloadEntry);
      if (key) pendingRemovals.push({ key, until: Date.now() + 4000 });
      snapshot = {
        ...snapshot,
        next: snapshot.next.filter((i) => i.queueId !== queueId),
        previous: snapshot.previous.filter((i) => i.queueId !== queueId)
      };
      notify();
    },
    reorder(from, to) {
      const fn = findQueueReorder(getSpicetify())?.fn;
      if (!fn) return false;
      try {
        const result = fn(from, to);
        refresh();
        return result !== false;
      } catch {
        return false;
      }
    }
  };
  return adapter;
}
