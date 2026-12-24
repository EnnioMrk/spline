import type { PlayerAdapter } from '../model/adapter';
import type { PlaybackState, RepeatMode, Track } from '../model/types';
import { normalizeTrack } from '../model/normalize';
import {
  callPlayerAction,
  getDurationMs as readHostDurationMs,
  getHeartState,
  getMuteState,
  getPlayerState,
  getProgressMs as readHostProgressMs,
  getSpicetify,
  getVolumeValue,
  playUri as hostPlayUri
} from './compat';

function mapRepeat(value: any): RepeatMode {
  if (value === 0 || value === 'off' || value === 'NONE') return 'off';
  if (value === 1 || value === 'context' || value === 'ALL' || value === 'queue') return 'context';
  if (value === 2 || value === 'track' || value === 'ONE') return 'track';
  return 'off';
}

function rawTrack(entry: any): Track | null {
  if (!entry) return null;
  return normalizeTrack({
    ...entry,
    cover: [entry.cover, entry.album?.cover, entry.album?.images, entry.album?.coverArt, entry.images, entry.coverArt],
    artists: entry.artists ?? (entry.artist ? [{ name: entry.artist }] : undefined),
    duration: entry.durationMs ?? entry.duration?.milliseconds ?? entry.duration
  });
}

function safeFlagRead(sp: any, method: 'getShuffle' | 'getRepeat' | 'getVolume'): any {
  const p = sp?.Player;
  const pApi = sp?.Platform?.PlayerAPI;
  for (const owner of [p, pApi]) {
    if (owner && typeof owner[method] === 'function') {
      try {
        return owner[method]();
      } catch {
        // Try the next surface.
      }
    }
  }
  return undefined;
}

export function createPlayerAdapter(): PlayerAdapter {
  const listeners = new Set<(s: PlaybackState) => void>();
  let snapshot: PlaybackState = {
    track: null, paused: true, loading: false, buffering: false,
    progressMs: 0, durationMs: 0, volume: 1, muted: false,
    shuffle: false, repeat: 'off', context: null
  };
  let lastSerialized = '';

  const build = (): PlaybackState => {
    const sp = getSpicetify();
    const data = getPlayerState(sp) || {};
    const stateProgress = readHostProgressMs(sp);
    const stateDuration = readHostDurationMs(sp);
    const progress = stateProgress ?? 0;
    const duration = stateDuration ?? 0;
    const item = data.item || null;
    const track = item ? normalizeTrack({
      ...item,
      cover: [item.cover, item.album?.cover, item.album?.images, item.album?.coverArt, item.images, item.coverArt],
      duration: item.duration?.milliseconds ?? item.durationMs ?? item.duration ?? duration
    }) : null;
    if (track && !track.durationMs && duration) track.durationMs = duration;
    const contextRaw = data.context || null;
    const context = contextRaw ? {
      uri: String(contextRaw.uri || contextRaw.metadata?.uri || ''),
      name: String(contextRaw.metadata?.name || contextRaw.metadata?.title || contextRaw.uri || ''),
      type: String(contextRaw.type || String(contextRaw.uri || '').split(':')[1] || '')
    } : null;
    const volumeCandidate = typeof data.volume === 'number'
      ? data.volume
      : getVolumeValue(sp) ?? safeFlagRead(sp, 'getVolume');
    const volume = typeof volumeCandidate === 'number'
      ? Math.max(0, Math.min(1, volumeCandidate))
      : 1;
    const mutedState = getMuteState(sp);
    const repeatRaw = data.repeat ?? safeFlagRead(sp, 'getRepeat');
    const shuffleRaw = data.shuffle ?? safeFlagRead(sp, 'getShuffle');
    const isMuted = mutedState === true || volume <= 0.0001 || Boolean(data.muted);
    return {
      track,
      paused: data.isPaused === false || data.paused === false ? false : Boolean(data.isPaused ?? data.paused ?? true),
      loading: Boolean(data.isLoading ?? data.loading ?? false),
      buffering: Boolean(data.isBuffering ?? false),
      progressMs: progress,
      durationMs: duration || track?.durationMs || 0,
      volume: isMuted ? 0 : volume,
      muted: isMuted,
      shuffle: Boolean(shuffleRaw ?? false),
      repeat: mapRepeat(repeatRaw),
      context
    };
  };

  const refresh = (force = false) => {
    const next = build();
    // progress changes often; notify only on discrete state changes or after seek events.
    const serial = JSON.stringify({ ...next, progressMs: force ? next.progressMs : 0 });
    if (!force && serial === lastSerialized) return;
    lastSerialized = serial;
    snapshot = next;
    listeners.forEach((fn) => { try { fn(snapshot); } catch {} });
  };

  let lastAudibleVolume = snapshot.volume > 0 ? snapshot.volume : 0.7;

  const sp = getSpicetify();
  const p = sp?.Player;
  const eventNames = ['songchange', 'onplaypause', 'onprogress', 'onvolumechange'];
  const eventHandlers: Record<string, () => void> = {};
  for (const name of eventNames) {
    eventHandlers[name] = () => refresh(true);
    try { p?.addEventListener?.(name, eventHandlers[name]); } catch {}
  }
  let poll: number | null = null;
  const startPoll = () => { if (poll == null) poll = window.setInterval(() => refresh(false), 1000); };
  const stopPoll = () => { if (poll != null) { window.clearInterval(poll); poll = null; } };
  refresh(true);

  const adapter: PlayerAdapter = {
    getState: () => snapshot,
    subscribe(listener) {
      listeners.add(listener);
      startPoll();
      return () => {
        listeners.delete(listener);
        if (!listeners.size) stopPoll();
      };
    },
    play() { callPlayerAction(getSpicetify(), 'play'); refresh(true); },
    pause() { callPlayerAction(getSpicetify(), 'pause'); refresh(true); },
    togglePlay() { callPlayerAction(getSpicetify(), 'togglePlay'); refresh(true); },
    next() { callPlayerAction(getSpicetify(), 'next'); refresh(true); },
    back() { callPlayerAction(getSpicetify(), 'back'); refresh(true); },
    seek(ms) { callPlayerAction(getSpicetify(), 'seek', ms); refresh(true); },
    setVolume(v) {
      const next = Math.max(0, Math.min(1, v));
      if (next > 0.0001) lastAudibleVolume = next;
      callPlayerAction(getSpicetify(), 'setVolume', next);
      refresh(true);
    },
    toggleMute() {
      const current = getSpicetify();
      const volume = getVolumeValue(current) ?? snapshot.volume;
      const muted = getMuteState(current);
      if (muted === true || volume <= 0.0001) {
        callPlayerAction(current, 'setVolume', lastAudibleVolume || 0.7);
      } else {
        if (volume > 0.0001) lastAudibleVolume = volume;
        callPlayerAction(current, 'setVolume', 0);
      }
      refresh(true);
    },
    setShuffle(on) { callPlayerAction(getSpicetify(), 'setShuffle', on); refresh(true); },
    setRepeat(mode) {
      const value = mode === 'off' ? 0 : mode === 'context' ? 1 : 2;
      callPlayerAction(getSpicetify(), 'setRepeat', value);
      refresh(true);
    },
    setLiked(_uri, _liked) {
      // LibraryAdapter.saveTrack/removeTrack owns persistence. This keeps heart state in sync after refresh.
      refresh(true);
    },
    playUri(uri, context) {
      const sp = getSpicetify();
      const before = String(getPlayerState(sp)?.item?.uri || '');
      hostPlayUri(sp, uri, context);
      refresh(true);
      // A host build can resolve playUri without starting playback when the
      // context shape is not accepted. Verify track starts and retry without
      // context so the clicked track still plays.
      if (context && /^spotify:track:/.test(uri) && typeof setTimeout === 'function') {
        const timer = setTimeout(() => {
          try {
            const nowSp = getSpicetify();
            const now = String(getPlayerState(nowSp)?.item?.uri || '');
            if (now === uri || now !== before) return;
            const p = nowSp?.Player;
            if (typeof p?.playUri === 'function') p.playUri(uri);
            else hostPlayUri(nowSp, uri);
            refresh(true);
          } catch {}
        }, 1200);
        try { (timer as any)?.unref?.(); } catch {}
      }
    },
    getProgressMs() {
      const value = readHostProgressMs(getSpicetify());
      return value ?? snapshot.progressMs;
    },
    getDurationMs() {
      const value = readHostDurationMs(getSpicetify());
      return value ?? snapshot.durationMs;
    },
    getLiked(uri) {
      const heart = getHeartState(getSpicetify());
      if (heart !== null && snapshot.track && snapshot.track.uri === uri) return Boolean(heart);
      return Boolean(snapshot.track?.isLiked && snapshot.track.uri === uri);
    }
  };
  void rawTrack;
  return adapter;
}
