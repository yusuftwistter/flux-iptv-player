import React from 'react';
import { ExternalLink, Film, X } from 'lucide-react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { isTauriRuntime } from '@/services/api';
import { extractYouTubeId } from '@/utils/format';

interface TrailerModalProps {
  title: string;
  trailerRaw: string;
  onClose: () => void;
}

export const TrailerModal: React.FC<TrailerModalProps> = ({ title, trailerRaw, onClose }) => {
  const videoId = extractYouTubeId(trailerRaw);
  const watchUrl = videoId
    ? `https://www.youtube.com/watch?v=${videoId}`
    : trailerRaw.startsWith('http')
      ? trailerRaw
      : `https://www.youtube.com/results?search_query=${encodeURIComponent(`${title} fragman`)}`;

  const embedUrl = videoId
    ? `https://www.youtube-nocookie.com/embed/${videoId}?autoplay=1&rel=0`
    : null;

  const openExternal = async () => {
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

  return (
    <div
      className="fixed inset-0 z-[70] flex items-center justify-center bg-black/85 p-6 backdrop-blur-md"
      onClick={onClose}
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
              onClick={onClose}
              className="rounded-xl bg-slate-800/80 p-1.5 text-slate-400 hover:bg-slate-700 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        <div className="relative aspect-video w-full bg-black">
          {embedUrl ? (
            <iframe
              src={embedUrl}
              title={`${title} Fragman`}
              className="h-full w-full border-0"
              allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture; fullscreen"
              allowFullScreen
            />
          ) : (
            <div className="flex h-full flex-col items-center justify-center p-8 text-center">
              <p className="text-sm text-slate-300">
                Bu fragman uygulama içinde gömülü oynatılamıyor.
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
