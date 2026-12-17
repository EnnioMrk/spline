import type { PlaybackState } from '../model/types';

export class PlaybackClock {
  private anchorProgress = 0;
  private anchorTime = 0;
  private playing = false;
  private duration = 0;
  private trackUri: string | null = null;

  setState(state: PlaybackState, progressMs: number) {
    if (this.trackUri !== (state.track?.uri || null)) {
      this.trackUri = state.track?.uri || null;
      this.anchorProgress = progressMs;
      this.anchorTime = performance.now();
    } else if (!this.playing && !state.paused) {
      this.anchorProgress = progressMs;
      this.anchorTime = performance.now();
    } else {
      const estimated = this.getProgress();
      if (Math.abs(estimated - progressMs) > 250 || state.paused) {
        this.anchorProgress = progressMs;
        this.anchorTime = performance.now();
      }
    }
    this.playing = !state.paused;
    this.duration = state.durationMs;
  }

  seek(ms: number) {
    this.anchorProgress = ms;
    this.anchorTime = performance.now();
  }

  getProgress(): number {
    if (!this.playing) return this.anchorProgress;
    const p = this.anchorProgress + (performance.now() - this.anchorTime);
    return this.duration > 0 ? Math.min(this.duration, Math.max(0, p)) : Math.max(0, p);
  }
}
