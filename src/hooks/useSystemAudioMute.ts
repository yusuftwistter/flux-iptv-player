import { useCallback, useEffect, useRef, useState } from 'react';
import { api, isTauriRuntime } from '@/services/api';

function isLinuxDesktop(): boolean {
  if (typeof navigator === 'undefined') return false;
  return /linux/i.test(navigator.userAgent || navigator.platform || '');
}

/**
 * Tracks the Linux desktop mute badge for this app (e.g. taskbar speaker button).
 * Polls only while audio playback is active and never spawns overlapping requests.
 */
export function useSystemAudioMute(enabled = true): {
  systemMuted: boolean | null;
  noteLocalMuteChange: () => void;
} {
  const [systemMuted, setSystemMuted] = useState<boolean | null>(null);
  const ignoreUntilRef = useRef(0);

  useEffect(() => {
    if (!enabled || !isTauriRuntime() || !isLinuxDesktop()) {
      setSystemMuted(null);
      return;
    }
    let cancelled = false;
    let inFlight = false;

    const read = () => {
      if (cancelled || inFlight || document.hidden) return;
      if (Date.now() < ignoreUntilRef.current) return;
      inFlight = true;
      void api
        .appAudioMuted()
        .then((muted) => {
          if (cancelled || muted === null) return;
          if (Date.now() < ignoreUntilRef.current) return;
          setSystemMuted((prev) => (prev === muted ? prev : muted));
        })
        .catch(() => {})
        .finally(() => {
          inFlight = false;
        });
    };

    read();
    const timer = window.setInterval(read, 4000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [enabled]);

  const noteLocalMuteChange = useCallback(() => {
    ignoreUntilRef.current = Date.now() + 1400;
  }, []);

  return { systemMuted, noteLocalMuteChange };
}

export function syncSystemAudioMute(muted: boolean): void {
  if (!isTauriRuntime() || !isLinuxDesktop()) return;
  void api.setAppAudioMuted(muted).catch(() => {});
}
