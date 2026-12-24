import type { WindowState } from '../model/adapter';

export function windowControlLabel(state: WindowState): string {
  if (state.isFullScreen) return 'Exit fullscreen';
  if (state.isMaximized) return 'Restore';
  return 'Maximize';
}

export function windowControlShowsRestore(state: WindowState): boolean {
  return state.isMaximized || state.isFullScreen;
}
