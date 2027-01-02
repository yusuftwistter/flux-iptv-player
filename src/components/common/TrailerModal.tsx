import React, { useEffect, useRef, useState } from 'react';
import { ExternalLink, Film, X } from 'lucide-react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { api, isTauriRuntime } from '@/services/api';
import { playerEngine } from '@/player/engine';
import { useAppStore } from '@/store/useAppStore';
import { extractYouTubeId } from '@/utils/format';

interface TrailerModalProps {
  title: string;
  trailerRaw: string;
  onClose: () => void;
}

const TRAILER_VOLUME_KEY = 'fluxiptv_trailer_volume';
const TRAILER_MUTED_KEY = 'fluxiptv_trailer_muted';

function readSavedTrailerAudio(fallbackVol: number): { volume: number; muted: boolean } {
  try {
    const rawVol = localStorage.getItem(TRAILER_VOLUME_KEY);
    const parsedVol = rawVol === null ? fallbackVol : Number(rawVol);
    const volume = Number.isFinite(parsedVol) ? Math.min(100, Math.max(0, Math.round(parsedVol))) : 70;
    const muted = localStorage.getItem(TRAILER_MUTED_KEY) === 'true';
    return { volume, muted };
  } catch {
    return { volume: Math.min(100, Math.max(0, Math.round(fallbackVol))), muted: false };
  }
}

function saveTrailerAudio(volume?: number, muted?: boolean) {
  try {
    if (typeof volume === 'number' && Number.isFinite(volume)) {
      localStorage.setItem(
        TRAILER_VOLUME_KEY,
        String(Math.min(100, Math.max(0, Math.round(volume)))),
      );
    }
    if (typeof muted === 'boolean') {
      localStorage.setItem(TRAILER_MUTED_KEY, String(muted));
    }
  } catch {
    // ignore storage errors
  }
}

const directEmbedUrl = (videoId: string) =>
  `https://www.youtube-nocookie.com/embed/${videoId}?autoplay=1&rel=0&enablejsapi=1`;

export const TrailerModal: React.FC<TrailerModalProps> = ({ title, trailerRaw, onClose }) => {
  const videoId = extractYouTubeId(trailerRaw);
  const appVolume = useAppStore((s) => s.settings.volume);
  const [embedSrc, setEmbedSrc] = useState<string | null>(null);
  const [stopped, setStopped] = useState(false);
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const savedAudioRef = useRef(readSavedTrailerAudio(appVolume));

  const watchUrl = videoId
    ? `https://www.youtube.com/watch?v=${videoId}`
    : trailerRaw.startsWith('http')
      ? trailerRaw
      : `https://www.youtube.com/results?search_query=${encodeURIComponent(`${title} fragman`)}`;

  useEffect(() => {
    if (!videoId || stopped) return;
    const { volume, muted } = savedAudioRef.current;
    const appendVol = (src: string) => {
      if (src.startsWith('http://127.0.0.1:')) {
        const sep = src.includes('?') ? '&' : '?';
        return `${src}${sep}vol=${volume}&muted=${muted ? 1 : 0}`;
      }
      if (!src.includes('enablejsapi=')) {
        const sep = src.includes('?') ? '&' : '?';
        return `${src}${sep}enablejsapi=1`;
      }
      return src;
    };

    if (!isTauriRuntime()) {
      setEmbedSrc(directEmbedUrl(videoId));
      return;
    }
    let cancelled = false;
    void api
      .trailerEmbedSrc(videoId)
      .then((src) => {
        if (!cancelled) setEmbedSrc(appendVol(src));
      })
      .catch(() => {
        if (!cancelled) setEmbedSrc(directEmbedUrl(videoId));
      });
    return () => {
      cancelled = true;
    };
  }, [videoId, stopped]);

  // Persist trailer volume/mute across openings on both Linux (loopback bridge) and Windows (direct embed)
  useEffect(() => {
    if (!embedSrc || stopped) return;
    const isDirectYoutube = embedSrc.includes('youtube');
    let ready = false;
    let applied = false;
    let ignoreUntil = 0;

    const sendDirect = (payload: Record<string, unknown>) => {
      const win = iframeRef.current?.contentWindow;
      if (win) win.postMessage(JSON.stringify(payload), '*');
    };

    const applyDirectSaved = () => {
      if (applied) return;
      applied = true;
      ignoreUntil = Date.now() + 600;
      const { volume, muted } = savedAudioRef.current;
      sendDirect({ event: 'command', func: 'setVolume', args: [volume], id: 1, channel: 'widget' });
      if (muted) {
        sendDirect({ event: 'command', func: 'mute', args: [], id: 1, channel: 'widget' });
      } else if (volume > 0) {
        sendDirect({ event: 'command', func: 'unMute', args: [], id: 1, channel: 'widget' });
      }
    };

    let pollTimer: number | null = null;
    if (isDirectYoutube) {
      pollTimer = window.setInterval(() => {
        if (ready) {
          if (pollTimer !== null) window.clearInterval(pollTimer);
          return;
        }
        sendDirect({ event: 'listening', id: 1, channel: 'widget' });
      }, 250);
      window.setTimeout(() => {
        if (pollTimer !== null) window.clearInterval(pollTimer);
      }, 10000);
    }

    const onMessage = (event: MessageEvent) => {
      const raw = event.data;
      if (!raw) return;

      // Linux loopback bridge forwards parsed volume/mute changes
      if (typeof raw === 'object' && raw !== null && (raw as { type?: string }).type === 'flux-yt-volume') {
        const msg = raw as { volume?: number; muted?: boolean };
        saveTrailerAudio(msg.volume, msg.muted);
        if (typeof msg.volume === 'number') savedAudioRef.current.volume = msg.volume;
        if (typeof msg.muted === 'boolean') savedAudioRef.current.muted = msg.muted;
        return;
      }

      // Direct YouTube embed (Windows / browser)
      if (!isDirectYoutube) return;
      let parsed: Record<string, unknown> | null = null;
      if (typeof raw === 'string') {
        try {
          parsed = JSON.parse(raw) as Record<string, unknown>;
        } catch {
          return;
        }
      } else if (typeof raw === 'object') {
        parsed = raw as Record<string, unknown>;
      }
      if (!parsed) return;

      if (parsed.event === 'onReady' || parsed.event === 'initialDelivery') {
        ready = true;
        applyDirectSaved();
        return;
      }
      if (parsed.event === 'infoDelivery' && parsed.info && typeof parsed.info === 'object') {
        ready = true;
        if (!applied) {
          applyDirectSaved();
          return;
        }
        if (Date.now() < ignoreUntil) return;
        const info = parsed.info as { volume?: unknown; muted?: unknown };
        const vol = typeof info.volume === 'number' ? info.volume : undefined;
        const mut = typeof info.muted === 'boolean' ? info.muted : undefined;
        if (vol !== undefined || mut !== undefined) {
          saveTrailerAudio(vol, mut);
          if (vol !== undefined) savedAudioRef.current.volume = vol;
          if (mut !== undefined) savedAudioRef.current.muted = mut;
        }
      }
    };

    window.addEventListener('message', onMessage);
    return () => {
      window.removeEventListener('message', onMessage);
      if (pollTimer !== null) window.clearInterval(pollTimer);
    };
  }, [embedSrc, stopped]);

  const stopEmbeddedPlayback = async () => {
    setStopped(true);
    setEmbedSrc(null);
    await playerEngine.setPaused(true).catch(() => {});
  };

  const openExternal = async () => {
    await stopEmbeddedPlayback();
    try {
      if (isTauriRuntime()) {
        await openUrl(watchUrl);
      } else {
        window.open(watchUrl, '_blank', 'noopener,noreferrer');
      }
    } catch {
      window.open(watchUrl, '_blank', 'noopener,noreferrer');
    }
  };

  const handleClose = () => {
    void stopEmbeddedPlayback();
    onClose();
  };

  return (
    <div
      className="fixed inset-0 z-[70] flex items-center justify-center bg-black/85 p-6"
      onClick={handleClose}
    >
      <div
        className="w-full max-w-4xl overflow-hidden rounded-3xl border border-slate-700/80 bg-[#0b101b] shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <Film className="h-4 w-4 text-rose-400" />
            <h3 className="text-sm font-bold text-white">{title} — Fragman</h3>
          </div>
          <div className="flex items-center gap-2">
            <button
              onClick={() => void openExternal()}
              className="flex items-center gap-1.5 rounded-xl bg-slate-800 px-3 py-1.5 text-xs font-semibold text-slate-200 transition hover:bg-slate-700"
            >
              <ExternalLink className="h-3.5 w-3.5" />
              YouTube&apos;da Aç
            </button>
            <button
              onClick={handleClose}
              className="rounded-xl bg-slate-800/80 p-1.5 text-slate-400 hover:bg-slate-700 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        <div className="relative aspect-video w-full bg-black">
          {videoId && !embedSrc && !stopped ? (
            <div className="flex h-full items-center justify-center text-xs text-slate-400">
              Fragman yükleniyor…
            </div>
          ) : embedSrc && !stopped ? (
            <iframe
              ref={iframeRef}
              src={embedSrc}
              title={`${title} Fragman`}
              className="h-full w-full border-0"
              allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; fullscreen"
              allowFullScreen
              referrerPolicy="strict-origin-when-cross-origin"
            />
          ) : (
            <div className="flex h-full flex-col items-center justify-center p-8 text-center">
              <p className="text-sm text-slate-300">
                {stopped
                  ? 'Fragman durduruldu.'
                  : 'Bu fragman uygulama içinde gömülü oynatılamıyor.'}
              </p>
              <button
                onClick={() => void openExternal()}
                className="mt-4 flex items-center gap-2 rounded-xl bg-rose-600 px-5 py-2.5 text-xs font-bold text-white hover:bg-rose-500"
              >
                <ExternalLink className="h-4 w-4" />
                Fragmanı Tarayıcıda İzle
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
