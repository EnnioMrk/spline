import { NATIVE_SELECTORS, findNativeRootWithSelector } from './selectors';

const ROOT_ATTR = 'data-spline-native';
const HTML_ATTR = 'data-spline-state';
const hiddenElements = new Set<Element>();

function setInert(el: Element | null, inert: boolean) {
  if (!el) return;
  try {
    if (inert) (el as HTMLElement).setAttribute('inert', '');
    else (el as HTMLElement).removeAttribute('inert');
  } catch {
    // Older engines have no inert. The CSS visibility rule still hides the node.
  }
}

function markHidden(el: Element | null) {
  if (!el) return;
  try {
    el.setAttribute(ROOT_ATTR, 'hidden');
    setInert(el, true);
    hiddenElements.add(el);
  } catch {}
}

function clearHidden(el: Element) {
  try { el.removeAttribute(ROOT_ATTR); } catch {}
  setInert(el, false);
}

export const nativeShell = {
  hide() {
    const { el: root } = findNativeRootWithSelector();
    markHidden(root);
    for (const sel of [NATIVE_SELECTORS.appRoot, NATIVE_SELECTORS.topContainer, NATIVE_SELECTORS.topBar, NATIVE_SELECTORS.navBar, NATIVE_SELECTORS.mainView, NATIVE_SELECTORS.nowPlayingBar, NATIVE_SELECTORS.rightSidebar]) {
      markHidden(document.querySelector(sel));
    }
    document.documentElement.setAttribute(HTML_ATTR, 'active');
    setInert(document.body, false);
  },
  release() {
    const marked = Array.from(hiddenElements);
    hiddenElements.clear();
    for (const el of marked) {
      try { clearHidden(el); } catch {}
    }
    try {
      document.querySelectorAll(`[${ROOT_ATTR}]`).forEach((el) => {
        try { clearHidden(el); } catch {}
      });
    } catch {}
    try { document.documentElement.removeAttribute('inert'); } catch {}
    try { document.body?.removeAttribute?.('inert'); } catch {}
    try { document.documentElement.setAttribute(HTML_ATTR, 'released'); } catch {}
  },
  isHidden(): boolean {
    return document.documentElement.getAttribute(HTML_ATTR) === 'active';
  },
  showRestoredNotice(message: string) {
    try {
      const id = 'spline-restore-notice';
      document.getElementById(id)?.remove();
      const box = document.createElement('div');
      box.id = id;
      box.setAttribute('role', 'status');
      box.textContent = message;
      box.style.cssText = 'position:fixed;bottom:16px;left:50%;transform:translateX(-50%);z-index:2147483600;background:rgba(20,20,20,.94);color:#f5f5f5;padding:10px 16px;border-radius:10px;font:13px system-ui,sans-serif;border:1px solid rgba(255,255,255,.12);box-shadow:0 10px 30px rgba(0,0,0,.35);';
      document.body.appendChild(box);
      window.setTimeout(() => box.remove(), 7000);
    } catch {
      // ignore notice failures
    }
  }
};
