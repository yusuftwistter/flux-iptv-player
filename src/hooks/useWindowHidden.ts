import { useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { isTauriRuntime } from '@/services/api';

async function readWindowHidden(): Promise<boolean> {
  if (typeof document !== 'undefined' && document.hidden) return true;
  if (!isTauriRuntime()) return false;
  try {
    const win = getCurrentWindow();
    const [minimized, visible] = await Promise.all([win.isMinimized(), win.isVisible()]);
    return minimized || !visible;
  } catch {
    return document.hidden;
  }
}

/** True while the app window is minimized or hidden, including from the taskbar icon. */
export function useWindowHidden(): boolean {
  const [hidden, setHidden] = useState(false);

  useEffect(() => {
    let cancelled = false;

    const sync = () => {
      void readWindowHidden().then((next) => {
        if (!cancelled) setHidden(next);
      });
    };

    sync();
    document.addEventListener('visibilitychange', sync);
    window.addEventListener('focus', sync);

    let unlisten: (() => void) | undefined;
    if (isTauriRuntime()) {
      void getCurrentWindow()
        .onResized(() => sync())
        .then((fn) => {
          if (cancelled) fn();
          else unlisten = fn;
        })
        .catch(() => {});
    }

    // Wayland minimize does not always emit a resize or visibility event.
    const timer = window.setInterval(sync, 300);

    return () => {
      cancelled = true;
      document.removeEventListener('visibilitychange', sync);
      window.removeEventListener('focus', sync);
      unlisten?.();
      window.clearInterval(timer);
    };
  }, []);

  return hidden;
}
