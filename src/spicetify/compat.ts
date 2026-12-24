// Compatibility helpers for the live Spicetify host.
// Spicetify exposes its globals through several generations of wrappers:
// - Spicetify.Player (classic wrapper) and Spicetify.Platform.PlayerAPI (current registry API)
// - Spicetify.Queue (defined after Spicetify's async webpack resolver finishes) and raw Player.origin queue state
// - Spicetify.CosmosAsync (defined asynchronously once Spotify's Player.origin/Cosmos registry is ready)
// Boot and adapters must tolerate those surfaces arriving late, being absent, or moving.

export interface ResolvedMethod {
  path: string;
  fn: (...args: any[]) => any;
}

export type PlayerAction =
  | 'play'
  | 'pause'
  | 'togglePlay'
  | 'next'
  | 'back'
  | 'seek'
  | 'setVolume'
  | 'toggleMute'
  | 'setShuffle'
  | 'setRepeat'
  | 'playUri'
  | 'getProgress'
  | 'getDuration';

export type QueueAction = 'add' | 'remove' | 'reorder' | 'clear';

export function getSpicetify(): any {
  try {
    return typeof window !== 'undefined' ? (window as any).Spicetify : undefined;
  } catch {
    return undefined;
  }
}

function safeRead(read: () => any): any {
  try {
    return read();
  } catch {
    return undefined;
  }
}

function isMethod(owner: any, key: string): boolean {
  try {
    return Boolean(owner && typeof owner[key] === 'function');
  } catch {
    return false;
  }
}

function candidate(
  owner: any,
  ownerPath: string,
  keys: string[]
): ResolvedMethod | null {
  if (!owner) return null;
  for (const key of keys) {
    if (isMethod(owner, key)) {
      try {
        return { path: `${ownerPath}.${key}`, fn: owner[key].bind(owner) };
      } catch {
        // Proxy getter/invalid method. Try the next candidate.
      }
    }
  }
  return null;
}

const PLAYER_ACTION_TABLE: Record<PlayerAction, Array<{ owner: string; path: string; keys: string[] }>> = {
  play: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['play'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['resume'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['resume', 'play'] },
    { owner: 'playback', path: 'Spicetify.Platform.PlaybackAPI', keys: ['resume', 'play'] }
  ],
  pause: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['pause'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['pause'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['pause'] },
    { owner: 'playback', path: 'Spicetify.Platform.PlaybackAPI', keys: ['pause'] }
  ],
  togglePlay: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['togglePlay'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['togglePlay'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['togglePlay'] }
  ],
  next: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['next'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['skipToNext', 'next'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['skipToNext', 'next'] }
  ],
  back: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['back'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['skipToPrevious', 'back'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['skipToPrevious', 'back'] }
  ],
  seek: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['seek'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['seekTo', 'seek'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['seekTo', 'seek'] }
  ],
  setVolume: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['setVolume'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['setVolume'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['setVolume'] },
    { owner: 'playback', path: 'Spicetify.Platform.PlaybackAPI', keys: ['setVolume'] }
  ],
  toggleMute: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['toggleMute'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['toggleMute'] },
    { owner: 'playback', path: 'Spicetify.Platform.PlaybackAPI', keys: ['toggleMute'] }
  ],
  setShuffle: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['setShuffle'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['setShuffle'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['setShuffle'] }
  ],
  setRepeat: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['setRepeat'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['setRepeat'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['setRepeat'] }
  ],
  playUri: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['playUri'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['playUri'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['play'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['play'] }
  ],
  getProgress: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['getProgress'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['getProgress'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['getProgress'] }
  ],
  getDuration: [
    { owner: 'player', path: 'Spicetify.Player', keys: ['getDuration'] },
    { owner: 'origin', path: 'Spicetify.Player.origin', keys: ['getDuration'] },
    { owner: 'playerApi', path: 'Spicetify.Platform.PlayerAPI', keys: ['getDuration'] }
  ]
};

function playerOwners(sp: any): Record<string, any> {
  return {
    player: safeRead(() => sp?.Player),
    origin: safeRead(() => sp?.Player?.origin),
    playerApi: safeRead(() => sp?.Platform?.PlayerAPI),
    playback: safeRead(() => sp?.Platform?.PlaybackAPI)
  };
}

export function playerActionCandidates(sp: any, action: PlayerAction): ResolvedMethod[] {
  const owners = playerOwners(sp);
  const out: ResolvedMethod[] = [];
  for (const row of PLAYER_ACTION_TABLE[action] || []) {
    const found = candidate(owners[row.owner], row.path, row.keys);
    if (found) out.push(found);
  }
  return out;
}

export function findPlayerAction(sp: any, action: PlayerAction): ResolvedMethod | null {
  return playerActionCandidates(sp, action)[0] || null;
}

export function hasPlayerAction(sp: any, action: PlayerAction): boolean {
  if (findPlayerAction(sp, action)) return true;
  if (action === 'getProgress') return getProgressMs(sp) !== null;
  if (action === 'getDuration') return getDurationMs(sp) !== null;
  if (action === 'togglePlay') {
    return Boolean(findPlayerAction(sp, 'play') || findPlayerAction(sp, 'pause'));
  }
  if (action === 'toggleMute') {
    return Boolean(
      getMuteState(sp) !== null &&
      (findPlayerAction(sp, 'toggleMute') || findMuteSetter(sp) || findPlayerAction(sp, 'setVolume'))
    );
  }
  return false;
}

export function getPlayerState(sp: any): any {
  const p = safeRead(() => sp?.Player);
  const origin = safeRead(() => p?.origin);
  const playerApi = safeRead(() => sp?.Platform?.PlayerAPI);
  const readers: Array<() => any> = [
    () => p?.data,
    () => origin?._state,
    () => (typeof playerApi?.getState === 'function' ? playerApi.getState() : undefined),
    () => playerApi?._state
  ];
  for (const read of readers) {
    const value = safeRead(read);
    if (!value || typeof value !== 'object' || typeof value.then === 'function') continue;
    if (
      'item' in value ||
      'isPaused' in value ||
      'paused' in value ||
      'positionAsOfTimestamp' in value ||
      'context' in value ||
      'duration' in value
    ) {
      return value;
    }
  }
  return {};
}

function toNumber(value: any): number | null {
  if (value == null || value === '') return null;
  const n = Number(value);
  return Number.isFinite(n) ? n : null;
}

export function progressFromState(state: any): number | null {
  if (!state || typeof state !== 'object') return null;
  const position = toNumber(
    state.positionAsOfTimestamp ?? state.position_as_of_timestamp ?? state.progressMs ?? state.progress
  );
  if (position == null) return null;
  const paused = state.isPaused === true || state.paused === true;
  if (!paused && state.timestamp != null) {
    const timestamp = toNumber(state.timestamp);
    if (timestamp != null) {
      return position + Math.max(0, Date.now() - timestamp);
    }
  }
  return position;
}

export function getProgressMs(sp: any): number | null {
  const direct = findPlayerAction(sp, 'getProgress');
  if (direct) {
    try {
      const value = toNumber(direct.fn());
      if (value != null) return value;
    } catch {
      // Fall through to state-based progress.
    }
  }
  return progressFromState(getPlayerState(sp));
}

export function getDurationMs(sp: any): number | null {
  const direct = findPlayerAction(sp, 'getDuration');
  if (direct) {
    try {
      const value = toNumber(direct.fn());
      if (value != null) return value;
    } catch {
      // Fall through to state-based duration.
    }
  }
  const state = getPlayerState(sp);
  return (
    toNumber(state?.duration) ??
    toNumber(state?.durationMs) ??
    toNumber(state?.item?.duration?.milliseconds) ??
    toNumber(state?.item?.duration)
  );
}

export function getVolumeValue(sp: any): number | null {
  const p = safeRead(() => sp?.Player);
  const playback = safeRead(() => sp?.Platform?.PlaybackAPI);
  const playerApi = safeRead(() => sp?.Platform?.PlayerAPI);
  const candidates = [
    () => (typeof p?.getVolume === 'function' ? p.getVolume() : undefined),
    () => (typeof playback?.getVolume === 'function' ? playback.getVolume() : undefined),
    () => playback?._volume,
    () => playerApi?._volume,
    () => getPlayerState(sp)?.volume
  ];
  for (const read of candidates) {
    const value = toNumber(safeRead(read));
    if (value != null) return Math.max(0, Math.min(1, value));
  }
  return null;
}

export function getMuteState(sp: any): boolean | null {
  const p = safeRead(() => sp?.Player);
  const state = getPlayerState(sp);
  if (typeof p?.getMute === 'function') {
    const value = safeRead(() => p.getMute());
    if (typeof value === 'boolean') return value;
  }
  if (typeof state?.muted === 'boolean') return state.muted;
  const volume = getVolumeValue(sp);
  if (volume != null) return volume === 0;
  return null;
}

function findMuteSetter(sp: any): ResolvedMethod | null {
  const owners = playerOwners(sp);
  return (
    candidate(owners.player, 'Spicetify.Player', ['setMute']) ||
    candidate(owners.playerApi, 'Spicetify.Platform.PlayerAPI', ['setMute']) ||
    candidate(owners.playback, 'Spicetify.Platform.PlaybackAPI', ['setMute'])
  );
}

export function playerIsPlaying(sp: any): boolean | null {
  const p = safeRead(() => sp?.Player);
  if (typeof p?.isPlaying === 'function') {
    const value = safeRead(() => p.isPlaying());
    if (typeof value === 'boolean') return value;
  }
  const state = getPlayerState(sp);
  if (typeof state?.isPaused === 'boolean') return !state.isPaused;
  if (typeof state?.paused === 'boolean') return !state.paused;
  return null;
}

function invokeCandidates(candidates: ResolvedMethod[], args: any[]): boolean {
  for (const entry of candidates) {
    try {
      const result = entry.fn(...args);
      if (result && typeof result.catch === 'function') {
        result.catch(() => {});
      }
      return true;
    } catch {
      // Method exists but threw. Try the next compatible surface.
    }
  }
  return false;
}

export function callPlayerAction(sp: any, action: PlayerAction, ...args: any[]): boolean {
  if (action === 'togglePlay') {
    const direct = playerActionCandidates(sp, 'togglePlay');
    if (invokeCandidates(direct, [])) return true;
    const playing = playerIsPlaying(sp);
    return playing ? callPlayerAction(sp, 'pause') : callPlayerAction(sp, 'play');
  }
  if (action === 'toggleMute') {
    // Some Spotify builds expose toggleMute but ignore it. Mute means volume 0,
    // and setVolume works in those builds.
    const setVolume = findPlayerAction(sp, 'setVolume');
    const currentVolume = getVolumeValue(sp);
    const muted = getMuteState(sp);
    if (setVolume && currentVolume !== null) {
      const isMuted = muted === true || currentVolume <= 0.0001;
      try {
        setVolume.fn(isMuted ? 0.7 : 0);
        return true;
      } catch {
        // Try the next surface below.
      }
    }
    const direct = playerActionCandidates(sp, 'toggleMute');
    if (invokeCandidates(direct, [])) return true;
    const setter = findMuteSetter(sp);
    if (setter) {
      try {
        setter.fn(!(muted ?? false));
        return true;
      } catch {
        return false;
      }
    }
    return false;
  }
  return invokeCandidates(playerActionCandidates(sp, action), args);
}

export function canPlayUri(sp: any): boolean {
  return playerActionCandidates(sp, 'playUri').length > 0;
}

function playerContextObject(context?: string): any {
  if (!context) return {};
  if (typeof context === 'object') return context;
  const uri = String(context);
  if (!uri) return {};
  return {
    uri,
    url: `context://${uri}`,
    metadata: { 'player.arch': 'Spline', context_uri: uri }
  };
}

export function playUri(sp: any, uri: string, context?: string): any {
  const p = safeRead(() => sp?.Player);
  const origin = safeRead(() => p?.origin);
  const playerApi = safeRead(() => sp?.Platform?.PlayerAPI);
  const contextObject = playerContextObject(context);
  const hasContext = Boolean(context);
  const attempts: Array<{ path: string; run: () => any }> = [];

  // Spicetify.Player.playUri(uri, context, options) forwards context straight
  // to Spotify's internal player. That internal context must be an object,
  // not a URI string. Passing a string makes the call a silent no-op.
  if (isMethod(p, 'playUri')) {
    attempts.push({
      path: 'Spicetify.Player.playUri',
      run: () => (hasContext ? p.playUri(uri, contextObject, {}) : p.playUri(uri))
    });
  }
  if (isMethod(origin, 'play')) {
    attempts.push({
      path: 'Spicetify.Player.origin.play',
      run: () => origin.play({ uri }, hasContext ? contextObject : {}, {})
    });
  }
  if (isMethod(playerApi, 'playUri')) {
    attempts.push({
      path: 'Spicetify.Platform.PlayerAPI.playUri',
      run: () => (hasContext ? playerApi.playUri(uri, contextObject, {}) : playerApi.playUri(uri))
    });
  }
  if (isMethod(playerApi, 'play')) {
    attempts.push({
      path: 'Spicetify.Platform.PlayerAPI.play',
      run: () => playerApi.play({ uri }, hasContext ? contextObject : {}, {})
    });
  }
  // Last resort: a contextless call always plays in current Spicetify builds.
  if (hasContext && isMethod(p, 'playUri')) {
    attempts.push({
      path: 'Spicetify.Player.playUri(no-context)',
      run: () => p.playUri(uri)
    });
  }
  if (hasContext && isMethod(origin, 'play')) {
    attempts.push({
      path: 'Spicetify.Player.origin.play(no-context)',
      run: () => origin.play({ uri }, {}, {})
    });
  }

  if (!attempts.length) throw new Error('Spicetify.Player.playUri is not available');
  let lastError: any = null;
  const next = (index: number): any => {
    if (index >= attempts.length) throw lastError || new Error('Spicetify.Player.playUri failed');
    try {
      const result = attempts[index].run();
      if (result && typeof result.then === 'function') {
        return result.catch((error: any) => {
          lastError = error;
          return next(index + 1);
        });
      }
      return result;
    } catch (error) {
      lastError = error;
      return next(index + 1);
    }
  };
  return next(0);
}

export function getHeartState(sp: any): boolean | null {
  const p = safeRead(() => sp?.Player);
  if (typeof p?.getHeart === 'function') {
    const value = safeRead(() => p.getHeart());
    if (typeof value === 'boolean') return value;
  }
  const state = getPlayerState(sp);
  const item = state?.item;
  const metadata = item?.metadata || {};
  if (metadata['collection.in_collection'] != null) {
    return metadata['collection.in_collection'] === 'true' || metadata['collection.in_collection'] === true;
  }
  if (typeof item?.isLiked === 'boolean') return item.isLiked;
  return null;
}

export interface RawQueueSnapshot {
  source: string | null;
  current: any | null;
  previous: any[];
  next: any[];
  context: any | null;
}

export function resolveQueueSnapshot(sp: any): RawQueueSnapshot {
  const state = getPlayerState(sp);
  let current: any = state?.item ?? null;
  const context: any = state?.context ?? null;
  let previous: any[] | null = null;
  let next: any[] | null = null;
  let source: string | null = null;

  const consider = (label: string, read: () => any) => {
    if (next !== null) return;
    const q = safeRead(read);
    if (!q || typeof q !== 'object' || typeof q.then === 'function') return;
    if (Array.isArray(q.nextTracks) || Array.isArray(q.prevTracks)) {
      next = Array.isArray(q.nextTracks) ? q.nextTracks : [];
      previous = Array.isArray(q.prevTracks) ? q.prevTracks : [];
      source = label;
      if (!current && q.track) current = q.track;
      return;
    }
    if (Array.isArray(q.nextUp) || Array.isArray(q.queued)) {
      next = [
        ...(Array.isArray(q.nextUp) ? q.nextUp : []),
        ...(Array.isArray(q.queued) ? q.queued : [])
      ];
      previous = Array.isArray(q.prevTracks) ? q.prevTracks : [];
      source = label;
      if (!current && q.current) current = q.current;
    }
  };

  consider('Spicetify.Queue', () => sp?.Queue);
  consider('Player.origin._queue._state', () => sp?.Player?.origin?._queue?._state);
  consider('Player.origin._queue._queue', () => sp?.Player?.origin?._queue?._queue);
  consider('Platform.PlayerAPI._queue._queue', () => sp?.Platform?.PlayerAPI?._queue?._queue);
  consider('Platform.PlayerAPI._queue._state', () => sp?.Platform?.PlayerAPI?._queue?._state);
  consider('Platform.PlayerAPI._queue._queueState', () => sp?.Platform?.PlayerAPI?._queue?._queueState);
  consider('Platform.QueueAPI.state', () => {
    const api = sp?.Platform?.QueueAPI;
    if (!api) return null;
    if (typeof api.getState === 'function') return api.getState();
    if (typeof api.getQueue === 'function') return api.getQueue();
    return api;
  });

  if (next === null) {
    const stateNext = state?.nextItems;
    const statePrev = state?.previousItems ?? state?.prevItems;
    if (Array.isArray(stateNext) || Array.isArray(statePrev)) {
      next = Array.isArray(stateNext) ? stateNext : [];
      previous = Array.isArray(statePrev) ? statePrev : [];
      source = 'Player.state.nextItems';
    }
  }

  return {
    source,
    current: current ?? null,
    previous: Array.isArray(previous) ? previous : [],
    next: Array.isArray(next) ? next : [],
    context
  };
}

export function queueActionCandidates(sp: any, action: QueueAction): ResolvedMethod[] {
  const owners: Array<[string, () => any]> = [
    ['Spicetify.Player.origin._queue', () => sp?.Player?.origin?._queue],
    ['Spicetify', () => sp],
    ['Spicetify.Player.origin._queue._queue', () => sp?.Player?.origin?._queue?._queue],
    ['Spicetify.Player.origin.queue', () => sp?.Player?.origin?.queue],
    ['Spicetify.Platform.PlayerAPI', () => sp?.Platform?.PlayerAPI],
    ['Spicetify.Platform.QueueAPI', () => sp?.Platform?.QueueAPI],
    ['Spicetify.Platform.PlayerAPI._queue', () => sp?.Platform?.PlayerAPI?._queue],
    ['Spicetify.Platform.PlayerAPI._queue._queue', () => sp?.Platform?.PlayerAPI?._queue?._queue]
  ];
  // Use only documented queue methods. A generic "remove" method can have
  // another meaning and can change playback or playlist order.
  const keys: Record<QueueAction, string[]> = {
    add: ['addToQueue'],
    remove: ['removeFromQueue'],
    reorder: ['reorderQueue', 'move', 'reorder'],
    clear: ['clearQueue']
  };
  const out: ResolvedMethod[] = [];
  for (const [path, read] of owners) {
    const owner = safeRead(read);
    const found = candidate(owner, path, keys[action]);
    if (found) out.push(found);
  }
  return out;
}

export function findQueueAction(sp: any, action: QueueAction): ResolvedMethod | null {
  return queueActionCandidates(sp, action)[0] || null;
}

export function findQueueReorder(sp: any): ResolvedMethod | null {
  return findQueueAction(sp, 'reorder');
}

export function callQueueAction(
  sp: any,
  action: QueueAction,
  argumentSets: any[][]
): { ok: boolean; path: string | null } {
  const candidates = queueActionCandidates(sp, action);
  if (!candidates.length) return { ok: false, path: null };
  let lastError: any = null;
  for (const entry of candidates) {
    for (const args of argumentSets) {
      try {
        const result = entry.fn(...args);
        if (result && typeof result.catch === 'function') {
          result.catch(() => {});
        }
        return { ok: true, path: entry.path };
      } catch (error) {
        lastError = error;
      }
    }
  }
  if (lastError) throw lastError;
  return { ok: false, path: null };
}

export function hasCosmos(sp: any): boolean {
  return isMethod(safeRead(() => sp?.CosmosAsync), 'get');
}
