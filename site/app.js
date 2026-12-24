/* Spline landing page: copy buttons and OS tabs. */
(() => {
  'use strict';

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

  // ----- Direct downloads (same-origin files; macOS default for unknown OS) -----
  const DOWNLOADS = {
    macos: {
      href: 'download/spline-macos-universal.tar.gz',
      label: 'Download for macOS',
      name: 'macOS universal',
    },
    windows: {
      href: 'download/spline-windows-x64.zip',
      label: 'Download for Windows',
      name: 'Windows x64',
    },
    linux: {
      href: 'download/spline-linux-x64.tar.gz',
      label: 'Download for Linux',
      name: 'Linux x64',
    },
  };

  const detectDownloadOS = () => {
    const platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || '';
    const ua = navigator.userAgent || '';
    if (/android/i.test(ua)) return 'macos';
    if (/win/i.test(platform) || /windows/i.test(ua)) return 'windows';
    if (/linux/i.test(platform) || /linux/i.test(ua)) return 'linux';
    if (/mac|iphone|ipad|ipod/i.test(platform) || /mac os x|macintosh/i.test(ua)) return 'macos';
    return 'macos';
  };

  const os = detectDownloadOS();
  const target = DOWNLOADS[os];
  document.querySelectorAll('[data-download-main]').forEach((link) => {
    link.setAttribute('href', target.href);
    link.setAttribute('download', '');
    link.setAttribute('aria-label', `Download Spline for ${target.name}`);
    const label = link.querySelector('.js-dl-label');
    if (label) label.textContent = target.label;
    if (link.getAttribute('data-download-main') === 'rail') {
      link.setAttribute('title', `Download Spline for ${target.name}`);
    }
  });

  // ----- Honest file sizes from same-site direct files (HEAD only) -----
  const formatBytes = (bytes) => {
    if (!Number.isFinite(bytes) || bytes <= 0) return '';
    const units = ['B', 'KB', 'MB', 'GB'];
    let value = bytes;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit += 1;
    }
    const amount = value.toFixed(unit <= 1 ? 0 : 1);
    return `${amount} ${units[unit]} (${bytes.toLocaleString('en-US')} bytes)`;
  };

  document.querySelectorAll('[data-file-size]').forEach(async (el) => {
    const path = el.getAttribute('data-file-size');
    if (!path) return;
    try {
      const res = await fetch(path, { method: 'HEAD', cache: 'no-store' });
      if (!res.ok) {
        el.textContent = 'not attached yet';
        return;
      }
      const size = formatBytes(Number(res.headers.get('content-length')));
      // Static HTML carries the verified release sizes; keep them when a
      // Worker/proxy omits Content-Length on HEAD (Cloudflare Workers does).
      if (size) el.textContent = `${size} · direct download`;
    } catch (_) {
      el.textContent = 'direct download';
    }
  });

})();
