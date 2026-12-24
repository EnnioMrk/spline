import { useEffect, useState } from 'react';
import { Copy, Minus, Square, X } from '@phosphor-icons/react';
import type { WindowState } from '../model/adapter';
import { useAdapters } from './context';
import { windowControlLabel, windowControlShowsRestore } from './windowControlState';
import { Notch } from '../ui/primitives';

export function MinimizeGlyph() {
  return <Minus size={14} weight="bold" className="sp-window-control-icon" aria-hidden="true" />;
}

export function MaximizeGlyph({ isMaximized }: { isMaximized?: boolean }) {
  if (isMaximized) {
    return <Copy size={14} weight="bold" className="sp-window-control-icon" aria-hidden="true" />;
  }
  return <Square size={14} weight="bold" className="sp-window-control-icon" aria-hidden="true" />;
}

export function CloseGlyph() {
  return <X size={14} weight="bold" className="sp-window-control-icon" aria-hidden="true" />;
}

function readWindowState(win: { isMaximized(): boolean; isFullScreen(): boolean }): WindowState {
  return {
    isMaximized: win.isMaximized(),
    isFullScreen: win.isFullScreen()
  };
}

export function WindowControls({ bare = false }: { bare?: boolean }) {
  const adapters = useAdapters();
  const [state, setState] = useState<WindowState>(() => readWindowState(adapters.window));

  useEffect(() => {
    setState(readWindowState(adapters.window));
    return adapters.window.subscribe((next) => setState(next));
  }, [adapters]);

  useEffect(() => {
    adapters.window.setNativeButtonsVisible(false);
    return () => adapters.window.setNativeButtonsVisible(true);
  }, [adapters]);

  const buttons = (
    <>
      <button
        type="button"
        className="sp-window-control-btn"
        aria-label="Minimize"
        data-no-tooltip="true"
        onClick={() => adapters.window.minimize()}
      >
        <MinimizeGlyph />
      </button>
      <button
        type="button"
        className="sp-window-control-btn"
        aria-label={windowControlLabel(state)}
        data-no-tooltip="true"
        onClick={() => adapters.window.toggleMaximize()}
      >
        <MaximizeGlyph isMaximized={windowControlShowsRestore(state)} />
      </button>
      <button
        type="button"
        className="sp-window-control-btn sp-window-control-close"
        aria-label="Close"
        data-no-tooltip="true"
        onClick={() => adapters.window.close()}
      >
        <CloseGlyph />
      </button>
    </>
  );

  if (bare) return <>{buttons}</>;

  return (
    <div className="sp-window-controls-capsule" data-window-controls="true" data-no-tooltip="true">
      {buttons}
    </div>
  );
}

export function WindowControlsNotch() {
  return (
    <div className="sp-window-controls-notch" data-window-controls="true" data-no-tooltip="true">
      <Notch align="end" tone="glass" blur>
        <WindowControls bare />
      </Notch>
    </div>
  );
}
