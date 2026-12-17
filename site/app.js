/* Spline landing page: screen tabs, frame crossfade, copy buttons, OS tabs. */
(() => {
  'use strict';

  // ----- Screens: three tabs switch the framed screenshot -----
  const frame = document.getElementById('frame');
  const tabsRoot = document.querySelector('.screens');

  if (frame && tabsRoot) {
    const tabs = Array.from(tabsRoot.querySelectorAll('.screen-tab'));
    const shots = Array.from(frame.querySelectorAll('.shot'));
    const frameState = document.getElementById('frame-state');
    const frameFig = document.getElementById('frame-fig');
    const frameScreen = document.getElementById('frame-screen');
    const liveRegion = document.getElementById('live-region');

    const STATES = [
      { label: '01 — Home dark', name: 'Home dark' },
      { label: '02 — Fullscreen', name: 'Fullscreen' },
      { label: '03 — Lyrics', name: 'Lyrics' }
    ];

    const reduceMq = window.matchMedia('(prefers-reduced-motion: reduce)');
    let reduce = reduceMq.matches;
    let active = 1;
    let leaveTimer = 0;

    function select(next, moveFocus) {
      next = ((next % 3) + 3) % 3;
      if (next === active) return;
      active = next;

      tabs.forEach((tab, i) => {
        const on = i === active;
        tab.setAttribute('aria-selected', on ? 'true' : 'false');
        tab.tabIndex = on ? 0 : -1;
        if (on && moveFocus) tab.focus();
      });
      if (frameScreen) frameScreen.setAttribute('aria-labelledby', `tab-${active}`);
      frameState.textContent = STATES[active].label;
      frameFig.textContent = String(active + 1).padStart(2, '0');

      shots.forEach((shot, i) => {
        if (i === active) {
          shot.classList.add('is-active');
          shot.classList.remove('is-leaving');
        } else if (shot.classList.contains('is-active')) {
          shot.classList.remove('is-active');
          if (!reduce) shot.classList.add('is-leaving');
        } else {
          shot.classList.remove('is-leaving');
        }
      });
      window.clearTimeout(leaveTimer);
      const leaving = shots.filter((shot) => shot.classList.contains('is-leaving'));
      if (leaving.length) {
        leaveTimer = window.setTimeout(
          () => leaving.forEach((shot) => shot.classList.remove('is-leaving')),
          440
        );
      }
      if (liveRegion) {
        liveRegion.textContent = `Showing screen ${STATES[active].label}. Screens from the Spline fixture harness.`;
      }
    }

    tabs.forEach((tab, i) => {
      tab.addEventListener('click', () => select(i, false));
      tab.addEventListener('keydown', (e) => {
        let next = null;
        if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (i + 1) % 3;
        else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (i + 2) % 3;
        else if (e.key === 'Home') next = 0;
        else if (e.key === 'End') next = 2;
        if (next === null) return;
        e.preventDefault();
        select(next, true);
      });
    });

    reduceMq.addEventListener('change', (e) => {
      reduce = e.matches;
    });
  }

  // ----- Copy buttons (SHA-256 and install commands) -----
  async function copyText(text) {
    try {
      if (navigator.clipboard && window.isSecureContext) {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch (_) {}
    try {
      const ta = document.createElement('textarea');
      ta.value = text;
      ta.setAttribute('readonly', '');
      ta.style.position = 'fixed';
      ta.style.top = '-1000px';
      ta.style.opacity = '0';
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand('copy');
      ta.remove();
      return ok;
    } catch (_) {
      return false;
    }
  }

  document.querySelectorAll('.copy').forEach((btn) => {
    const label = btn.querySelector('.copy__text');
    let timer = 0;
    btn.addEventListener('click', async () => {
      const ok = await copyText(btn.getAttribute('data-copy') || '');
      btn.classList.toggle('is-done', ok);
      if (label) label.textContent = ok ? 'Copied' : 'Copy failed';
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        btn.classList.remove('is-done');
        if (label) label.textContent = 'Copy';
      }, 1900);
    });
  });

  // ----- OS tabs (one-command install) -----
  const osTabsRoot = document.querySelector('[data-os-tabs]');
  if (osTabsRoot) {
    const osTabs = Array.from(osTabsRoot.querySelectorAll('[role="tab"]'));
    const osPanels = Array.from(osTabsRoot.querySelectorAll('[role="tabpanel"]'));

    const detectOS = () => {
      const uaData = navigator.userAgentData;
      const platform = (uaData && uaData.platform) || navigator.platform || '';
      const ua = navigator.userAgent || '';
      return /win/i.test(platform) || /windows/i.test(ua) ? 'windows' : 'posix';
    };

    const selectOS = (value, moveFocus) => {
      osTabs.forEach((tab) => {
        const on = tab.getAttribute('data-os-tab') === value;
        tab.setAttribute('aria-selected', on ? 'true' : 'false');
        tab.tabIndex = on ? 0 : -1;
        if (on && moveFocus) tab.focus();
      });
      osPanels.forEach((panel) => {
        const on = panel.getAttribute('data-os-panel') === value;
        panel.hidden = !on;
      });
    };

    osTabs.forEach((tab, i) => {
      tab.addEventListener('click', () => {
        selectOS(tab.getAttribute('data-os-tab'), false);
      });
      tab.addEventListener('keydown', (e) => {
        let next = null;
        if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (i + 1) % osTabs.length;
        else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (i + osTabs.length - 1) % osTabs.length;
        else if (e.key === 'Home') next = 0;
        else if (e.key === 'End') next = osTabs.length - 1;
        if (next === null) return;
        e.preventDefault();
        selectOS(osTabs[next].getAttribute('data-os-tab'), true);
      });
    });

    selectOS(detectOS(), false);
  }

})();
