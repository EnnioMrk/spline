import { StrictMode, useEffect, useMemo, useState } from 'react';
import { createRoot } from 'react-dom/client';
import '../ui/tokens.css';
import { AppRuntimeProvider } from '../app/context';
import { AppFrame } from '../app/AppFrame';
import { createFakeAdapters } from './fakeAdapters';
import { useApp } from '../stores/app';

function Harness() {
  const params = new URLSearchParams(window.location.search);
  const worstCase = params.get('case') === 'worst';
  const scenario = (params.get('scenario') as 'normal' | 'empty' | 'error' | 'signedout') || 'normal';
  const clean = params.get('clean') === '1';
  const adapters = useMemo(() => createFakeAdapters({ worstCase, scenario }), [worstCase, scenario]);
  const [toolbarOpen, setToolbarOpen] = useState(false);

  useEffect(() => {
    const theme = params.get('theme');
    const motion = params.get('motion');
    if (theme === 'light' || theme === 'dark' || theme === 'system' || motion === 'reduced') {
      useApp.getState().updateSettings({
        ...(theme ? { themeMode: theme as 'light' | 'dark' | 'system' } : {}),
        ...(motion === 'reduced' ? { reduceMotion: true } : {})
      });
    }
  }, []);

  useEffect(() => {
    if (worstCase) {
      document.documentElement.setAttribute('data-harness-case', 'worst');
    } else {
      document.documentElement.removeAttribute('data-harness-case');
    }
    return () => {
      const dispose = (adapters as any).__dispose;
      if (typeof dispose === 'function') dispose();
    };
  }, [adapters, worstCase]);

  const go = (next: { case?: string; scenario?: string }) => {
    const p = new URLSearchParams(window.location.search);
    if (next.case !== undefined) {
      if (next.case === 'worst') p.set('case', 'worst'); else p.delete('case');
    }
    if (next.scenario !== undefined) {
      if (next.scenario && next.scenario !== 'normal') p.set('scenario', next.scenario); else p.delete('scenario');
    }
    window.location.search = p.toString();
  };

  return (
    <>
      <AppRuntimeProvider adapters={adapters} failSafe={(reason) => console.error('[harness] fail-safe', reason)}>
        <AppFrame />
      </AppRuntimeProvider>
      {!clean ? (
        <div className="harness-bar" data-harness-bar="true">
          <button type="button" onClick={() => setToolbarOpen((o) => !o)}>{toolbarOpen ? 'Hide harness' : 'Harness'}</button>
          {toolbarOpen ? (
            <div className="harness-controls">
              <label>
                Data
                <select value={worstCase ? 'worst' : 'normal'} onChange={(e) => go({ case: e.target.value })}>
                  <option value="normal">Demo data</option>
                  <option value="worst">Worst case</option>
                </select>
              </label>
              <label>
                Scenario
                <select value={scenario} onChange={(e) => go({ scenario: e.target.value })}>
                  <option value="normal">Normal</option>
                  <option value="empty">Empty</option>
                  <option value="error">Error</option>
                  <option value="signedout">Signed out</option>
                </select>
              </label>
              <button type="button" onClick={() => { window.localStorage.clear(); window.location.reload(); }}>Reset storage</button>
            </div>
          ) : null}
          <style>{`
            .harness-bar { position: fixed; left: 10px; bottom: 10px; z-index: 2147483646; font: 12px system-ui, sans-serif; color: #f5f5f5; }
            .harness-bar > button { background: rgba(20,20,20,.86); color: #f5f5f5; border: 1px solid rgba(255,255,255,.14); border-radius: 999px; padding: 5px 10px; cursor: pointer; }
            .harness-controls { margin-top: 6px; background: rgba(20,20,20,.94); border: 1px solid rgba(255,255,255,.14); border-radius: 10px; padding: 8px; display: flex; flex-direction: column; gap: 6px; min-width: 180px; }
            .harness-controls label { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
            .harness-controls select, .harness-controls button { background: #1a1a1a; color: #f5f5f5; border: 1px solid rgba(255,255,255,.14); border-radius: 6px; padding: 3px 6px; font: inherit; cursor: pointer; }
          `}</style>
        </div>
      ) : null}
    </>
  );
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <Harness />
  </StrictMode>
);
