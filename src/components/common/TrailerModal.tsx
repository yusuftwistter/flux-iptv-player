import React, { useEffect, useState } from 'react';
import { ExternalLink, Film, X } from 'lucide-react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { api, isTauriRuntime } from '@/services/api';
import { playerEngine } from '@/player/engine';
import { extractYouTubeId } from '@/utils/format';

interface TrailerModalProps {
  title: string;
  trailerRaw: string;
  onClose: () => void;
}

const directEmbedUrl = (videoId: string) =>
  `https://www.youtube-nocookie.com/embed/${videoId}?autoplay=1&rel=0`;

export const TrailerModal: React.FC<TrailerModalProps> = ({ title, trailerRaw, onClose }) => {
  const videoId = extractYouTubeId(trailerRaw);
  const [embedSrc, setEmbedSrc] = useState<string | null>(null);
  const [stopped, setStopped] = useState(false);

  const watchUrl = videoId
    ? `https://www.youtube.com/watch?v=${videoId}`
    : trailerRaw.startsWith('http')
      ? trailerRaw
      : `https://www.youtube.com/results?search_query=${encodeURIComponent(`${title} fragman`)}`;

  useEffect(() => {
    if (!videoId || stopped) return;
    if (!isTauriRuntime()) {
      setEmbedSrc(directEmbedUrl(videoId));
      return;
    }
    let cancelled = false;
    void api
      .trailerEmbedSrc(videoId)
      .then((src) => {
        if (!cancelled) setEmbedSrc(src);
      })
      .catch(() => {
        if (!cancelled) setEmbedSrc(directEmbedUrl(videoId));
      });
    return () => {
      cancelled = true;
    };
  }, [videoId, stopped]);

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
      className="fixed inset-0 z-[70] flex items-center justify-center bg-black/85 p-6 backdrop-blur-md"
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
