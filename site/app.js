/* Spline landing page: plotted curve, control points, frame, copy buttons. */
(() => {
  'use strict';

  const plot = document.getElementById('plot');
  const frame = document.getElementById('frame');
  if (!plot || !frame) return;

  const svg = document.getElementById('plot-svg');
  const basePath = document.getElementById('curve-base');
  const livePath = document.getElementById('curve-live');
  const hitPath = document.getElementById('curve-hit');
  const handleLine = document.getElementById('handle-line');
  const handleA = document.getElementById('handle-a');
  const handleB = document.getElementById('handle-b');
  const leaderLine = document.getElementById('leader-line');
  const leaderPin = document.getElementById('leader-pin');
  const frameState = document.getElementById('frame-state');
  const frameCoord = document.getElementById('frame-coord');
  const frameFig = document.getElementById('frame-fig');
  const liveRegion = document.getElementById('live-region');
  const shots = Array.from(frame.querySelectorAll('.shot'));
  const buttons = Array.from(document.querySelectorAll('.cp'));
  const nodeStart = document.querySelector('.node--spotify');
  const nodeEnd = document.querySelector('.node--spline');

  if (!svg || !basePath || !livePath || !hitPath || buttons.length !== 3) return;

  const STATES = [
    { label: '01 — Home dark' },
    { label: '02 — Fullscreen' },
    { label: '03 — Lyrics' }
  ];

  // Control points lie on one centripetal Catmull-Rom spline: S, P1, P2, P3, E.
  // base: [x, y] as fractions of the plot box. frames: frame top-left in fractions.
  const GEO = {
    wide: {
      base: [[0.064, 0.365], [0.236, 0.438], [0.396, 0.325], [0.5, 0.38], [0.945, 0.245]],
      lift: 0.03,
      drop: 0.008,
      frames: [[0.535, 0.302], [0.545, 0.32], [0.555, 0.29]]
    },
    narrow: {
      base: [[0.12, 0.19], [0.35, 0.265], [0.52, 0.155], [0.73, 0.245], [0.88, 0.13]],
      lift: 0.034,
      drop: 0.01,
      frames: [[0.3, 0.33], [0.3, 0.336], [0.3, 0.326]]
    }
  };

  const reduceMq = window.matchMedia('(prefers-reduced-motion: reduce)');
  const wideMq = window.matchMedia('(min-width: 1100px)');
  let reduce = reduceMq.matches;
  let mode = 'wide';
  let W = 0;
  let H = 0;
  let frameW = 0;
  let frameH = 0;
  let active = 1;

  // Damped spring state: y offsets (fractions of plot height) for P1..P3, frame position in px.
  const off = [0, 0, 0];
  const offV = [0, 0, 0];
  let fx = 0;
  let fy = 0;
  let fxv = 0;
  let fyv = 0;
  let targetFx = 0;
  let targetFy = 0;

  const geo = () => GEO[mode];

  function measure() {
    const r = plot.getBoundingClientRect();
    W = Math.max(1, r.width);
    H = Math.max(1, r.height);
    frameW = frame.offsetWidth;
    frameH = frame.offsetHeight;
    mode = wideMq.matches ? 'wide' : 'narrow';
  }

  function basePoints() {
    return geo().base.map((p) => ({ x: p[0] * W, y: p[1] * H }));
  }

  function currentPoints() {
    const g = geo();
    return g.base.map((p, i) => {
      const isControl = i > 0 && i < 4;
      return { x: p[0] * W, y: (p[1] + (isControl ? off[i - 1] : 0)) * H };
    });
  }

  function computeFrameTarget() {
    const f = geo().frames[active];
    if (mode === 'wide') {
      targetFx = f[0] * W;
      targetFy = f[1] * H;
    } else {
      targetFx = (W - frameW) / 2;
      targetFy = f[1] * H;
    }
    // Keep the frame inside the plot on odd sizes.
    targetFx = Math.max(8, Math.min(targetFx, W - frameW - 8));
    targetFy = Math.max(8, Math.min(targetFy, H - frameH - 8));
  }

  function snap() {
    const g = geo();
    for (let i = 0; i < 3; i++) {
      off[i] = i === active ? -g.lift : g.drop;
      offV[i] = 0;
    }
    computeFrameTarget();
    fx = targetFx;
    fy = targetFy;
    fxv = 0;
    fyv = 0;
  }

  const fmt = (n) => (Math.round(n * 100) / 100).toFixed(2);
  const dist = (a, b) => Math.hypot(b.x - a.x, b.y - a.y);

  // Centripetal Catmull-Rom spline through pts, converted to cubic Beziers.
  function buildCurve(pts) {
    const n = pts.length;
    const ext = [
      { x: 2 * pts[0].x - pts[1].x, y: 2 * pts[0].y - pts[1].y },
      ...pts,
      { x: 2 * pts[n - 1].x - pts[n - 2].x, y: 2 * pts[n - 1].y - pts[n - 2].y }
    ];

    const alpha = 0.5;
    let d = `M${fmt(pts[0].x)} ${fmt(pts[0].y)}`;
    const knotLens = [0];
    let total = 0;
    let prev = pts[0];

    for (let i = 0; i < n - 1; i++) {
      const p0 = ext[i];
      const p1 = ext[i + 1];
      const p2 = ext[i + 2];
      const p3 = ext[i + 3];
      const d1 = Math.max(1e-4, Math.pow(dist(p0, p1), alpha));
      const d2 = Math.max(1e-4, Math.pow(dist(p1, p2), alpha));
      const d3 = Math.max(1e-4, Math.pow(dist(p2, p3), alpha));

      const a1 = d1 * d1;
      const a2 = d2 * d2;
      const a3 = d3 * d3;
      const b1 = 2 * a1 + 3 * d1 * d2 + a2;
      const b2 = 2 * a3 + 3 * d3 * d2 + a2;

      const c1x = (a1 * p2.x - a2 * p0.x + b1 * p1.x) / (3 * d1 * (d1 + d2));
      const c1y = (a1 * p2.y - a2 * p0.y + b1 * p1.y) / (3 * d1 * (d1 + d2));
      const c2x = (a3 * p1.x - a2 * p3.x + b2 * p2.x) / (3 * d3 * (d3 + d2));
      const c2y = (a3 * p1.y - a2 * p3.y + b2 * p2.y) / (3 * d3 * (d3 + d2));

      d += ` C${fmt(c1x)} ${fmt(c1y)} ${fmt(c2x)} ${fmt(c2y)} ${fmt(p2.x)} ${fmt(p2.y)}`;

      for (let k = 1; k <= 20; k++) {
        const t = k / 20;
        const mt = 1 - t;
        const x = mt * mt * mt * p1.x + 3 * mt * mt * t * c1x + 3 * mt * t * t * c2x + t * t * t * p2.x;
        const y = mt * mt * mt * p1.y + 3 * mt * mt * t * c1y + 3 * mt * t * t * c2y + t * t * t * p2.y;
        total += Math.hypot(x - prev.x, y - prev.y);
        prev = { x, y };
      }
      knotLens.push(total);
    }
    return { d, total, knotLens };
  }

  function render() {
    if (W < 2 || !frameW) return;
    const g = geo();
    const pts = currentPoints();
    const curve = buildCurve(pts);

    basePath.setAttribute('d', curve.d);
    livePath.setAttribute('d', curve.d);
    hitPath.setAttribute('d', curve.d);

    const activeLen = curve.knotLens[active + 1];
    livePath.style.strokeDasharray = `${fmt(activeLen)} ${fmt(curve.total + 24)}`;

    for (let i = 0; i < 3; i++) {
      buttons[i].style.setProperty('--x', `${fmt(pts[i + 1].x)}px`);
      buttons[i].style.setProperty('--y', `${fmt(pts[i + 1].y)}px`);
    }

    if (nodeStart) {
      nodeStart.style.setProperty('--x', `${fmt(pts[0].x)}px`);
      nodeStart.style.setProperty('--y', `${fmt(pts[0].y)}px`);
    }
    if (nodeEnd) {
      nodeEnd.style.setProperty('--x', `${fmt(pts[4].x)}px`);
      nodeEnd.style.setProperty('--y', `${fmt(pts[4].y)}px`);
    }

    // Tangent handle on the active control point.
    const p = pts[active + 1];
    const prev = pts[active];
    const next = pts[active + 2];
    let tx = next.x - prev.x;
    let ty = next.y - prev.y;
    const tl = Math.hypot(tx, ty) || 1;
    tx /= tl;
    ty /= tl;
    const hl = Math.min(58, Math.max(34, W * 0.04));
    const ax = p.x - tx * hl;
    const ay = p.y - ty * hl;
    const bx = p.x + tx * hl;
    const by = p.y + ty * hl;
    handleLine.setAttribute('x1', fmt(ax));
    handleLine.setAttribute('y1', fmt(ay));
    handleLine.setAttribute('x2', fmt(bx));
    handleLine.setAttribute('y2', fmt(by));
    handleA.setAttribute('x', fmt(ax - 3));
    handleA.setAttribute('y', fmt(ay - 3));
    handleB.setAttribute('x', fmt(bx - 3));
    handleB.setAttribute('y', fmt(by - 3));

    // Frame and leader pin at its cut top-left corner.
    frame.style.transform = `translate3d(${fmt(fx)}px, ${fmt(fy)}px, 0)`;
    const pinX = fx + 4.5;
    const pinY = fy + 4.5;
    leaderLine.setAttribute('x1', fmt(p.x));
    leaderLine.setAttribute('y1', fmt(p.y));
    leaderLine.setAttribute('x2', fmt(pinX));
    leaderLine.setAttribute('y2', fmt(pinY));
    leaderPin.setAttribute('cx', fmt(pinX));
    leaderPin.setAttribute('cy', fmt(pinY));

    frameCoord.textContent = `x ${(p.x / W).toFixed(3)} · y ${(p.y / H).toFixed(3)}`;
  }

  let rafId = 0;
  let lastT = 0;
  const K = 130;
  const C = 23;

  function stopLoop() {
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
  }

  function tick(now) {
    rafId = 0;
    if (reduce) {
      snap();
      render();
      return;
    }
    const dt = Math.min(0.032, Math.max(0.001, (now - lastT) / 1000));
    lastT = now;
    const g = geo();
    let moving = false;

    for (let i = 0; i < 3; i++) {
      const target = i === active ? -g.lift : g.drop;
      const a = -K * (off[i] - target) - C * offV[i];
      offV[i] += a * dt;
      off[i] += offV[i] * dt;
      if (Math.abs(off[i] - target) > 0.00008 || Math.abs(offV[i]) > 0.0005) moving = true;
    }

    computeFrameTarget();
    fxv += (-K * (fx - targetFx) - C * fxv) * dt;
    fx += fxv * dt;
    fyv += (-K * (fy - targetFy) - C * fyv) * dt;
    fy += fyv * dt;
    if (Math.abs(fx - targetFx) > 0.06 || Math.abs(fy - targetFy) > 0.06 || Math.abs(fxv) > 0.3 || Math.abs(fyv) > 0.3) moving = true;

    render();

    if (moving) {
      rafId = requestAnimationFrame(tick);
    } else {
      snap();
      render();
    }
  }

  function kick() {
    if (reduce) {
      stopLoop();
      snap();
      render();
      return;
    }
    if (!rafId) {
      lastT = performance.now();
      rafId = requestAnimationFrame(tick);
    }
  }

  function select(next) {
    next = ((next % 3) + 3) % 3;
    if (next === active) return;
    active = next;

    buttons.forEach((b, i) => b.setAttribute('aria-pressed', i === active ? 'true' : 'false'));
    frameState.textContent = STATES[active].label;
    frameFig.textContent = String(active + 1).padStart(2, '0');
    // Crossfade: the old shot fades out over the new one, then leaves the layer stack.
    shots.forEach((s, i) => {
      if (i === active) {
        s.classList.add('is-active');
        s.classList.remove('is-leaving');
      } else if (s.classList.contains('is-active')) {
        s.classList.remove('is-active');
        if (!reduce) s.classList.add('is-leaving');
      } else {
        s.classList.remove('is-leaving');
      }
    });
    window.clearTimeout(leaveTimer);
    const leaving = shots.filter((s) => s.classList.contains('is-leaving'));
    if (leaving.length) leaveTimer = window.setTimeout(() => leaving.forEach((s) => s.classList.remove('is-leaving')), 440);
    if (liveRegion) liveRegion.textContent = `Showing control point ${STATES[active].label}. Screens from the Spline fixture harness.`;

    kick();
  }

  // ----- Pointer: click, tap, or drag across the three control points -----
  let drag = null;
  let suppressClick = false;
  let leaveTimer = 0;

  function nearestPoint(clientX, clientY) {
    const r = plot.getBoundingClientRect();
    const px = clientX - r.left;
    const py = clientY - r.top;
    const pts = currentPoints();
    let index = 0;
    let best = Infinity;
    for (let i = 0; i < 3; i++) {
      const d = Math.hypot(px - pts[i + 1].x, py - pts[i + 1].y);
      if (d < best) {
        best = d;
        index = i;
      }
    }
    return { index, dist: best };
  }

  buttons.forEach((btn, i) => {
    btn.addEventListener('click', () => {
      if (suppressClick) {
        suppressClick = false;
        return;
      }
      select(i);
    });

    btn.addEventListener('keydown', (e) => {
      let next = null;
      if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (i + 1) % 3;
      else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = (i + 2) % 3;
      else if (e.key === 'Home') next = 0;
      else if (e.key === 'End') next = 2;
      if (next === null) return;
      e.preventDefault();
      select(next);
      buttons[next].focus();
    });

    btn.addEventListener('pointerdown', (e) => {
      if (e.button !== undefined && e.button !== 0) return;
      select(i);
      drag = { target: btn, startX: e.clientX, startY: e.clientY, moved: false, id: e.pointerId };
      try {
        btn.setPointerCapture(e.pointerId);
      } catch (_) {}
    });

    btn.addEventListener('pointermove', (e) => {
      if (!drag || drag.target !== btn) return;
      if (Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) <= 8) return;
      drag.moved = true;
      const n = nearestPoint(e.clientX, e.clientY);
      if (n.index !== active) select(n.index);
    });

    const end = (e) => {
      if (!drag || drag.target !== btn) return;
      if (drag.moved) {
        suppressClick = true;
        window.setTimeout(() => {
          suppressClick = false;
        }, 80);
      }
      try {
        btn.releasePointerCapture(e.pointerId);
      } catch (_) {}
      drag = null;
    };
    btn.addEventListener('pointerup', end);
    btn.addEventListener('pointercancel', end);
  });

  hitPath.addEventListener('pointerdown', (e) => {
    if (e.button !== undefined && e.button !== 0) return;
    const n = nearestPoint(e.clientX, e.clientY);
    drag = { target: hitPath, startX: e.clientX, startY: e.clientY, moved: false, id: e.pointerId };
    try {
      hitPath.setPointerCapture(e.pointerId);
    } catch (_) {}
    if (n.index !== active && n.dist < 110) select(n.index);
    e.preventDefault();
  });

  hitPath.addEventListener('pointermove', (e) => {
    if (!drag || drag.target !== hitPath) return;
    if (Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) > 6) drag.moved = true;
    const n = nearestPoint(e.clientX, e.clientY);
    if (n.index !== active && n.dist < 140) select(n.index);
  });

  const endHit = (e) => {
    if (!drag || drag.target !== hitPath) return;
    try {
      hitPath.releasePointerCapture(e.pointerId);
    } catch (_) {}
    drag = null;
  };
  hitPath.addEventListener('pointerup', endHit);
  hitPath.addEventListener('pointercancel', endHit);

  // ----- Media and size changes -----
  reduceMq.addEventListener('change', (e) => {
    reduce = e.matches;
    if (reduce) {
      stopLoop();
      snap();
      render();
    }
  });
  wideMq.addEventListener('change', () => {
    stopLoop();
    measure();
    snap();
    render();
  });
  window.addEventListener('resize', () => {
    stopLoop();
    measure();
    snap();
    render();
  });
  if (typeof ResizeObserver !== 'undefined') {
    new ResizeObserver(() => {
      stopLoop();
      measure();
      snap();
      render();
    }).observe(plot);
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

  // ----- Init -----
  // The CSS left/top values are the no-JS fallback; the script positions the frame with transforms.
  frame.style.left = '0px';
  frame.style.top = '0px';
  reduce = reduceMq.matches;
  measure();
  snap();
  render();

  // Re-measure after fonts and images settle layout.
  window.addEventListener('load', () => {
    measure();
    snap();
    render();
  });
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(() => {
      measure();
      snap();
      render();
    });
  }
})();
