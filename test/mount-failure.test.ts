import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const unmount = vi.fn();
const render = vi.fn(() => { throw new TypeError('jsxDEV is not a function'); });

vi.mock('react-dom/client', () => ({
  createRoot: () => ({ render, unmount })
}));

const g = globalThis as any;
let previousDocument: any;
let hosts: any[] = [];
let docEl: any;

function makeElement() {
  const attrs = new Map<string, string>();
  return {
    id: '',
    className: '',
    style: { cssText: '' },
    isConnected: false,
    shadowRoot: null as any,
    attrs,
    setAttribute(name: string, value: string) { attrs.set(name, String(value)); },
    removeAttribute(name: string) { attrs.delete(name); },
    getAttribute(name: string) { return attrs.has(name) ? attrs.get(name)! : null; },
    hasAttribute(name: string) { return attrs.has(name); },
    appendChild() {},
    attachShadow() {
      const shadow = { appendChild() {} };
      this.shadowRoot = shadow;
      return shadow;
    },
    remove() {
      this.isConnected = false;
      hosts = hosts.filter((h) => h !== this);
      const parent = (this as any).parentNode;
      if (parent) parent.children = parent.children.filter((h: any) => h !== this);
    }
  };
}

beforeEach(() => {
  previousDocument = g.document;
  hosts = [];
  docEl = {
    attrs: new Map<string, string>(),
    children: [] as any[],
    setAttribute(name: string, value: string) { this.attrs.set(name, String(value)); },
    removeAttribute(name: string) { this.attrs.delete(name); },
    getAttribute(name: string) { return this.attrs.has(name) ? this.attrs.get(name)! : null; },
    appendChild(el: any) {
      el.parentNode = this;
      el.isConnected = true;
      this.children.push(el);
      hosts.push(el);
    }
  };
  g.document = {
    documentElement: docEl,
    body: makeElement(),
    createElement: () => makeElement(),
    getElementById(id: string) { return hosts.find((h) => h.id === id) || null; },
    querySelector() { return null; },
    querySelectorAll(selector: string) {
      if (selector === '#spline-root') return hosts.slice();
      return [];
    }
  };
});

afterEach(() => {
  if (previousDocument === undefined) delete g.document;
  else g.document = previousDocument;
  unmount.mockClear();
  render.mockClear();
});

describe('mount failure cleanup', () => {
  it('removes the host and unmounts the React root when rendering throws', async () => {
    const { mountHost, cleanupHost } = await import('../src/host/mount');
    expect(() => mountHost({} as any, () => {})).toThrow(/jsxDEV is not a function/);
    expect(hosts).toEqual([]);
    expect(docEl.children).toEqual([]);
    expect(unmount).toHaveBeenCalledTimes(1);
    expect(() => cleanupHost()).not.toThrow();
  });

  it('leaves no renderable host behind and recovery releases the native state', async () => {
    const { mountHost } = await import('../src/host/mount');
    const { recoverFromFailure } = await import('../src/host/recovery');
    docEl.setAttribute('data-spline-state', 'active');
    let caught: unknown = null;
    recoverFromFailure(() => {
      try {
        mountHost({} as any, () => {});
      } catch (error) {
        caught = error;
      }
    });
    expect(caught).toBeTruthy();
    expect(hosts).toEqual([]);
    expect(docEl.getAttribute('data-spline-state')).toBe('released');
  });
});
