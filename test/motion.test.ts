import { describe, it, expect } from 'vitest';
import { DURATION, EASING, MOTIONS, SPRINGS, motionDuration } from '../src/ui/motion';

describe('motion tokens match docs/MOTION.md', () => {
  it('defines the shared easings', () => {
    expect(EASING.calm).toEqual([0.22, 1, 0.36, 1]);
    expect(EASING.swift).toEqual([0.16, 1, 0.3, 1]);
    expect(EASING.snap).toEqual([0.32, 0.72, 0, 1]);
    expect(EASING.material).toEqual([0.4, 0, 0.2, 1]);
    expect(EASING.dragMove).toEqual([0.2, 0, 0, 1]);
  });

  it('defines the shared springs', () => {
    expect(SPRINGS.popupMorph).toMatchObject({ stiffness: 520, damping: 41, mass: 0.8 });
    expect(SPRINGS.thumb).toMatchObject({ stiffness: 400, damping: 30, mass: 0.8 });
    expect(SPRINGS.toast).toMatchObject({ stiffness: 480, damping: 38, mass: 0.8 });
    expect(SPRINGS.pointerFloat).toMatchObject({ stiffness: 520, damping: 40, mass: 0.5 });
    expect(SPRINGS.pillTabs).toMatchObject({ stiffness: 450, damping: 32, mass: 1 });
    expect(SPRINGS.settingsNav).toMatchObject({ stiffness: 520, damping: 40, mass: 1 });
    expect(SPRINGS.segmented).toMatchObject({ stiffness: 500, damping: 38, mass: 1 });
    expect(SPRINGS.searchFilter).toMatchObject({ stiffness: 450, damping: 35, mass: 1 });
    expect(SPRINGS.softSelect).toMatchObject({ stiffness: 400, damping: 30, mass: 0.8 });
  });

  it('keeps popupMorph near critically damped', () => {
    const s = SPRINGS.popupMorph;
    const critical = 2 * Math.sqrt(s.stiffness * s.mass);
    expect(Math.abs(s.damping - critical)).toBeLessThan(1);
  });

  it('defines named transitions with documented durations', () => {
    expect(DURATION.shellFade).toBe(200);
    expect(DURATION.pageEnter).toBe(200);
    expect(DURATION.drawer).toBe(280);
    expect(DURATION.fullscreen).toBe(280);
    expect(DURATION.dialog).toBe(200);
    expect(DURATION.dropdown).toBe(100);
    expect(DURATION.tooltip).toBe(140);
    expect(DURATION.tooltipDelay).toBe(200);
    expect(DURATION.toastExit).toBe(180);
    expect(DURATION.coverSwap).toBe(250);
    expect(DURATION.textSwap).toBe(200);
    expect(DURATION.timelineStep).toBe(600);
    expect(DURATION.heartPop).toBe(320);
    expect(DURATION.searchSlide).toBe(180);
    expect(DURATION.searchDim).toBe(220);
    expect(DURATION.queueRemoveFade).toBe(180);
    expect(DURATION.queueShift).toBe(260);
    expect(DURATION.queueRemoveDelay).toBe(90);
    expect(DURATION.lyricsLine).toBe(320);
    expect(DURATION.lyricsEdge).toBe(450);
    expect(DURATION.lyricsFreeScrollReturn).toBe(6000);
    expect(DURATION.notchMove).toBe(280);
    expect(DURATION.settingsTab).toBe(160);
    expect(DURATION.discoveryHighlight).toBe(250);
    expect(motionDuration('pageEnter')).toBe(200);
  });

  it('keeps every named motion well-formed', () => {
    for (const [name, value] of Object.entries(MOTIONS)) {
      const v = value as any;
      expect(v, name).toBeTruthy();
      if ('spring' in v) {
        expect(v.spring, name).toMatchObject({ type: 'spring', stiffness: expect.any(Number), damping: expect.any(Number), mass: expect.any(Number) });
      } else {
        expect(typeof v.duration, name).toBe('number');
        expect(v.duration, name).toBeGreaterThan(0);
      }
    }
  });

  it('important motion values match the motion table', () => {
    expect(MOTIONS.pageEnter).toEqual({ duration: 200, ease: EASING.calm });
    expect(MOTIONS.drawer).toEqual({ duration: 280, ease: EASING.calm });
    expect(MOTIONS.fullscreenIn).toEqual({ duration: 280, ease: EASING.calm });
    expect(MOTIONS.dialogPanel).toEqual({ duration: 200, ease: EASING.calm });
    expect(MOTIONS.toastExit).toEqual({ duration: 180, ease: 'easeIn' });
    expect(MOTIONS.lyricsFreeScroll).toEqual({ duration: 6000 });
  });
});
