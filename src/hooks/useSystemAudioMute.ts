import { useCallback, useEffect, useRef, useState } from 'react';
import { api, isTauriRuntime } from '@/services/api';

/** Tracks the desktop mute badge for this app, including the taskbar speaker button. */
export function useSystemAudioMute(): {
  systemMuted: boolean | null;
  noteLocalMuteChange: () => void;
} {
  const [systemMuted, setSystemMuted] = useState<boolean | null>(null);
  const ignoreUntilRef = useRef(0);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let cancelled = false;

    const read = () => {
      void api
        .appAudioMuted()
        .then((muted) => {
          if (cancelled || muted === null) return;
          if (Date.now() < ignoreUntilRef.current) return;
          setSystemMuted(muted);
        })
        .catch(() => {});
    };

    read();
    const timer = window.setInterval(read, 350);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, []);

  const noteLocalMuteChange = useCallback(() => {
    ignoreUntilRef.current = Date.now() + 900;
  }, []);

  return { systemMuted, noteLocalMuteChange };
}

export function syncSystemAudioMute(muted: boolean): void {
  if (!isTauriRuntime()) return;
  void api.setAppAudioMuted(muted).catch(() => {});
}
