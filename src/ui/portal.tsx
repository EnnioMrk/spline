import { createPortal } from 'react-dom';
import type { ReactNode } from 'react';

let portalTarget: HTMLElement | null = null;
export function setPortalTarget(el: HTMLElement | null) {
  portalTarget = el;
}
export function getPortalTarget(): HTMLElement {
  return portalTarget || document.body;
}
export function Portal({ children }: { children: ReactNode }) {
  return createPortal(children, getPortalTarget());
}
