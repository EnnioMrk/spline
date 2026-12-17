import { cleanupHost } from './mount';
import { nativeShell } from './nativeShell';

export function restoreNativeUi() {
  try { cleanupHost(); } catch {}
  try { nativeShell.release(); } catch {}
  try { cleanupHost(); } catch {}
}

export function recoverFromFailure(teardown: () => void) {
  try {
    teardown();
  } catch {
    // A broken teardown must not block native UI restoration.
  } finally {
    restoreNativeUi();
  }
}
