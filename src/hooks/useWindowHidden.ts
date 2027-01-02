import { useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { isTauriRuntime } from '@/services/api';

type Listener = (hidden: boolean) => void;

let currentHidden = false;
let inFlight = false;
let started = false;
let pollTimer: number | null = null;
let unlistenResize: (() => void) | undefined;
const listeners = new Set<Listener>();

async function readWindowHidden(): Promise<boolean> {
  if (typeof document !== 'undefined' && document.hidden) return true;
  if (!isTauriRuntime()) return false;
  try {
    const win = getCurrentWindow();
    const [minimized, visible] = await Promise.all([win.isMinimized(), win.isVisible()]);
    return minimized || !visible;
  } catch {
    return typeof document !== 'undefined' ? document.hidden : false;
  }
}

function notify(next: boolean) {
  if (next === currentHidden) return;
  currentHidden = next;
  listeners.forEach((fn) => fn(next));
}

function syncHidden() {
  if (inFlight) return;
  inFlight = true;
  void readWindowHidden()
    .then(notify)
    .finally(() => {
      inFlight = false;
    });
}

function onVisibilityOrFocus() {
  if (typeof document !== 'undefined' && document.hidden) {
    notify(true);
    return;
  }
  syncHidden();
}

function ensureStarted() {
  if (started || typeof window === 'undefined') return;
  started = true;
  syncHidden();
  document.addEventListener('visibilitychange', onVisibilityOrFocus);
  window.addEventListener('focus', onVisibilityOrFocus);
  window.addEventListener('blur', syncHidden);

  if (isTauriRuntime()) {
    void getCurrentWindow()
      .onResized(() => syncHidden())
      .then((fn) => {
        if (!started) fn();
        else unlistenResize = fn;
      })
      .catch(() => {});
  }

  // Wayland minimize does not always emit a resize or visibility event; one shared slow fallback timer.
  pollTimer = window.setInterval(syncHidden, 1200);
}

function stopIfUnused() {
  if (!started || listeners.size > 0) return;
  started = false;
  document.removeEventListener('visibilitychange', onVisibilityOrFocus);
  window.removeEventListener('focus', onVisibilityOrFocus);
  window.removeEventListener('blur', syncHidden);
  unlistenResize?.();
  unlistenResize = undefined;
  if (pollTimer !== null) {
    window.clearInterval(pollTimer);
    pollTimer = null;
  }
}

/** True while the app window is minimized or hidden, shared across all mounted consumers. */
export function useWindowHidden(): boolean {
  const [hidden, setHidden] = useState(currentHidden);

  useEffect(() => {
    listeners.add(setHidden);
    ensureStarted();
    setHidden(currentHidden);
    return () => {
      listeners.delete(setHidden);
      stopIfUnused();
    };
  }, []);

  return hidden;
}
