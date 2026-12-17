import type { PlatformInfo } from '../model/types';
import { NATIVE_SELECTORS, probeNativeDom } from '../host/selectors';
import {
  findPlayerAction,
  findQueueAction,
  findQueueReorder,
  getDurationMs,
  getHeartState,
  getProgressMs,
  hasCosmos,
  hasPlayerAction,
  resolveQueueSnapshot
} from './compat';

export interface ProbeReport {
  info: PlatformInfo;
  probes: Record<string, boolean>;
  queueReorderPath: string | null;
  timestamp: number;
}

function fnExists(obj: any, name: string): boolean {
  try {
    return Boolean(obj && typeof obj[name] === 'function');
  } catch {
    return false;
  }
}

export function runProbes(): ProbeReport {
  const sp: any = typeof window !== 'undefined' ? (window as any).Spicetify : undefined;
  const p = sp?.Player;
  const platform = sp?.Platform;
  const native = probeNativeDom();
  const reorder = findQueueReorder(sp);
  const queueSnapshot = resolveQueueSnapshot(sp);
  const progressReadable = Boolean(findPlayerAction(sp, 'getProgress')) || getProgressMs(sp) !== null;
  const durationReadable = Boolean(findPlayerAction(sp, 'getDuration')) || getDurationMs(sp) !== null;
  const probes: Record<string, boolean> = {
    hostSpicetify: Boolean(sp),
    hostPlayer: Boolean(p) || Boolean(platform?.PlayerAPI),
    hostPlatform: Boolean(platform),
    hostCosmos: hasCosmos(sp),
    hostQueue: Boolean(sp?.Queue),
    hostQueueState: Boolean(queueSnapshot.source),
    hostQueueFallback: !sp?.Queue && Boolean(queueSnapshot.source),
    hostLocalStorage: Boolean(sp?.LocalStorage),
    playerPlay: hasPlayerAction(sp, 'play'),
    playerPause: hasPlayerAction(sp, 'pause'),
    playerToggle: hasPlayerAction(sp, 'togglePlay'),
    playerNext: hasPlayerAction(sp, 'next'),
    playerBack: hasPlayerAction(sp, 'back'),
    playerSeek: hasPlayerAction(sp, 'seek'),
    playerVolume: hasPlayerAction(sp, 'setVolume'),
    playerMute: hasPlayerAction(sp, 'toggleMute'),
    playerShuffle: hasPlayerAction(sp, 'setShuffle'),
    playerRepeat: hasPlayerAction(sp, 'setRepeat'),
    playerPlayUri: Boolean(findPlayerAction(sp, 'playUri')) || hasPlayerAction(sp, 'playUri'),
    playerProgress: progressReadable,
    playerDuration: durationReadable,
    playerHeart: getHeartState(sp) !== null,
    platformLibraryAdd: fnExists(platform?.LibraryAPI, 'add'),
    platformLibraryRemove: fnExists(platform?.LibraryAPI, 'remove'),
    platformPlaylistAPI: Boolean(platform?.PlaylistAPI),
    platformRootlistAPI: Boolean(platform?.RootlistAPI),
    platformUserAPI: Boolean(platform?.UserAPI),
    platformLocalFiles: Boolean(platform?.LocalFilesAPI),
    queueAdd: Boolean(findQueueAction(sp, 'add')),
    queueRemove: Boolean(findQueueAction(sp, 'remove')),
    queueReorder: Boolean(reorder),
    queueClear: Boolean(findQueueAction(sp, 'clear')),
    queueUndoRemove: false,
    lyricsEndpoint: hasCosmos(sp),
    nativeRoot: native.rootExists,
    nativeRootFallback: Boolean(native.rootExists && native.rootSelector && native.rootSelector !== NATIVE_SELECTORS.appRoot),
    nativeChrome: Boolean(native.found.topContainer || native.found.mainView || native.found.navBar),
    nativeLogin: Boolean(native.found.loginPage)
  };
  const spotifyVersion = String(
    (sp as any)?.Config?.spotifyVersion ||
    (typeof navigator !== 'undefined' ? navigator.userAgent.match(/Spotify\/([0-9.]+)/)?.[1] : undefined) ||
    'unknown'
  );
  const spicetifyVersion = String((sp as any)?.Config?.version || (sp as any)?.version || 'unknown');
  const info: PlatformInfo = {
    name: 'Spicetify',
    spotifyVersion,
    spicetifyVersion,
    native: true,
    capabilities: {
      userSearch: false,
      audioOutput: false,
      autoplay: false,
      queueReorder: Boolean(reorder),
      queueUndoExact: false,
      lyricsReport: false,
      localFiles: Boolean(platform?.LocalFilesAPI),
      nativeSelectors: probes.nativeRoot && probes.nativeChrome
    }
  };
  return { info, probes, queueReorderPath: reorder?.path || null, timestamp: Date.now() };
}

let currentReport: ProbeReport | null = null;
export function getProbeReport(): ProbeReport {
  if (!currentReport) currentReport = runProbes();
  return currentReport;
}
export function refreshProbeReport(): ProbeReport {
  currentReport = runProbes();
  return currentReport;
}
export function getQueueReorder(): ((...args: any[]) => any) | null {
  const sp: any = typeof window !== 'undefined' ? (window as any).Spicetify : undefined;
  return findQueueReorder(sp)?.fn || null;
}
export function selectorExists(key: keyof typeof NATIVE_SELECTORS): boolean {
  try {
    return typeof document !== 'undefined' && Boolean(document.querySelector(NATIVE_SELECTORS[key]));
  } catch {
    return false;
  }
}
