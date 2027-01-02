import React, { useEffect, useRef, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import Hls from 'hls.js';
import {
  Grid2x2,
  Columns2,
  Maximize2,
  Plus,
  Search,
  Trash2,
  Tv2,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import { useWindowHidden } from '@/hooks/useWindowHidden';
import { api } from '@/services/api';
import { useAppStore } from '@/store/useAppStore';
import type { Channel } from '@/types/iptv';

function toHlsUrl(url: string): string {
  // Convert Xtream live .ts URLs to .m3u8 so multi-view HTML5 tiles play natively simultaneously
  if (/\/live\/.+\.ts(\?.*)?$/i.test(url)) {
    return url.replace(/\.ts(\?.*)?$/i, '.m3u8$1');
  }
  return url;
}

const MultiViewTile: React.FC<{
  slotIndex: number;
  channel: Channel | null;
  isAudioActive: boolean;
  suspended: boolean;
  onSelectAudio: () => void;
  onPickChannel: () => void;
  onRemove: () => void;
  onExpandFull: (ch: Channel) => void;
}> = ({
  slotIndex,
  channel,
  isAudioActive,
  suspended,
  onSelectAudio,
  onPickChannel,
  onRemove,
  onExpandFull,
}) => {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const video = videoRef.current;
    if (!video || !channel || suspended) {
      video?.pause();
      return;
    }
    setError(null);

    const hlsUrl = toHlsUrl(channel.streamUrl);
    let hls: Hls | null = null;
    let networkRetries = 0;
    let mediaRetries = 0;
    let disposed = false;

    const onError = () => {
      if (!disposed) {
        setError('Bu akış Çoklu Ekran (HLS) modunda açılamadı; Tam Ekran (libmpv) ile izleyebilirsiniz.');
      }
    };
    video.addEventListener('error', onError);

    if (Hls.isSupported()) {
      hls = new Hls({ enableWorker: true, maxBufferLength: 14, maxMaxBufferLength: 24 });
      hls.loadSource(hlsUrl);
      hls.attachMedia(video);
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        if (!disposed) video.play().catch(() => {});
      });
      hls.on(Hls.Events.ERROR, (_e, data) => {
        if (!data.fatal || disposed) return;
        if (data.type === Hls.ErrorTypes.NETWORK_ERROR && networkRetries < 3) {
          networkRetries += 1;
          hls?.startLoad();
        } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR && mediaRetries < 2) {
          mediaRetries += 1;
          hls?.recoverMediaError();
        } else {
          hls?.destroy();
          hls = null;
          setError('Bu akış Çoklu Ekran (HLS) modunda açılamadı; Tam Ekran (libmpv) ile izleyebilirsiniz.');
        }
      });
    } else if (
      video.canPlayType('application/vnd.apple.mpegurl') ||
      video.canPlayType('application/x-mpegURL')
    ) {
      video.src = hlsUrl;
      video.play().catch(() => {});
    } else {
      setError('Çoklu Ekran için HLS desteği bulunamadı; Tam Ekran (libmpv) ile izleyebilirsiniz.');
    }

    return () => {
      disposed = true;
      video.removeEventListener('error', onError);
      if (hls) hls.destroy();
      video.pause();
      video.removeAttribute('src');
      video.load();
    };
  }, [channel, suspended]);

  useEffect(() => {
    if (videoRef.current) {
      videoRef.current.muted = !isAudioActive;
    }
  }, [isAudioActive]);

  if (!channel) {
    return (
      <button
        onClick={onPickChannel}
        className="flex h-full w-full flex-col items-center justify-center rounded-2xl border-2 border-dashed border-slate-800 bg-slate-900/40 text-slate-400 transition hover:border-sky-500/60 hover:bg-slate-900/80 hover:text-sky-300"
      >
        <Plus className="mb-2 h-8 w-8" />
        <span className="text-xs font-semibold">Ekran {slotIndex + 1} — Kanal Seç</span>
      </button>
    );
  }

  return (
    <div
      onClick={onSelectAudio}
      className={`group relative flex h-full w-full cursor-pointer flex-col overflow-hidden rounded-2xl border-2 bg-black transition ${
        isAudioActive
          ? 'border-sky-400 shadow-lg shadow-sky-500/20'
          : 'border-slate-800 hover:border-slate-600'
      }`}
    >
      <video ref={videoRef} className="h-full w-full object-contain" playsInline muted={!isAudioActive} />

      {error && (
        <div className="absolute inset-0 flex flex-col items-center justify-center bg-slate-950/90 p-4 text-center">
          <p className="max-w-xs text-xs text-rose-300">{error}</p>
          <button
            onClick={(e) => {
              e.stopPropagation();
              onExpandFull(channel);
            }}
            className="mt-3 rounded-xl bg-sky-500 px-3.5 py-1.5 text-xs font-bold text-slate-950 hover:bg-sky-400"
          >
            Tam Ekran (libmpv) Aç
          </button>
        </div>
      )}

      {/* Top Overlay Bar */}
      <div className="absolute inset-x-0 top-0 flex items-center justify-between bg-gradient-to-b from-black/85 to-transparent px-3 py-2">
        <div className="flex min-w-0 items-center gap-2">
          <span
            className={`flex h-6 w-6 shrink-0 items-center justify-center rounded-lg ${
              isAudioActive ? 'bg-sky-500 text-slate-950' : 'bg-slate-800/80 text-slate-400'
            }`}
            title={isAudioActive ? 'Ses Aktif' : 'Sesi Açmak İçin Tıklayın'}
          >
            {isAudioActive ? <Volume2 className="h-3.5 w-3.5" /> : <VolumeX className="h-3.5 w-3.5" />}
          </span>
          <span className="truncate text-xs font-bold text-white drop-shadow">{channel.name}</span>
        </div>

        <div className="flex items-center gap-1 opacity-0 transition group-hover:opacity-100">
          <button
            onClick={(e) => {
              e.stopPropagation();
              onPickChannel();
            }}
            className="rounded-lg bg-slate-900/90 px-2 py-1 text-[10px] font-semibold text-slate-200 hover:bg-slate-800"
          >
            Değiştir
          </button>
          <button
            onClick={(e) => {
              e.stopPropagation();
              onExpandFull(channel);
            }}
            className="rounded-lg bg-sky-500/20 p-1.5 text-sky-300 hover:bg-sky-500 hover:text-slate-950"
            title="Tam Ekran (libmpv GPU) Oynatıcıda Aç"
          >
            <Maximize2 className="h-3.5 w-3.5" />
          </button>
          <button
            onClick={(e) => {
              e.stopPropagation();
              onRemove();
            }}
            className="rounded-lg bg-rose-500/20 p-1.5 text-rose-300 hover:bg-rose-500 hover:text-white"
            title="Kapat"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
};

export const MultiViewPage: React.FC = () => {
  const {
    activeProfileId,
    channels,
    playLiveChannel,
    multiViewLayout,
    multiViewSlots,
    multiViewAudioSlot,
    setMultiViewLayout,
    setMultiViewSlot,
    setMultiViewAudioSlot,
    clearMultiViewSlots,
  } = useAppStore(
    useShallow((s) => ({
      activeProfileId: s.activeProfileId,
      channels: s.channels,
      playLiveChannel: s.playLiveChannel,
      multiViewLayout: s.multiViewLayout,
      multiViewSlots: s.multiViewSlots,
      multiViewAudioSlot: s.multiViewAudioSlot,
      setMultiViewLayout: s.setMultiViewLayout,
      setMultiViewSlot: s.setMultiViewSlot,
      setMultiViewAudioSlot: s.setMultiViewAudioSlot,
      clearMultiViewSlots: s.clearMultiViewSlots,
    })),
  );
  const windowHidden = useWindowHidden();

  const [pickingSlot, setPickingSlot] = useState<number | null>(null);
  const [search, setSearch] = useState('');
  const [pickerChannels, setPickerChannels] = useState<Channel[]>([]);
  const [loadingPicker, setLoadingPicker] = useState(false);

  // Search across ALL categories in the active profile using Turkish-aware SQLite search
  useEffect(() => {
    if (pickingSlot === null || !activeProfileId) return;
    let cancelled = false;
    setLoadingPicker(true);
    const timer = setTimeout(async () => {
      try {
        const list = await api.listChannels({
          profileId: activeProfileId,
          categoryId: null,
          search: search.trim() || null,
          onlyFavorites: false,
          onlyCatchup: false,
        });
        if (!cancelled) {
          setPickerChannels(list.slice(0, 200));
        }
      } catch {
        if (!cancelled) setPickerChannels(channels.slice(0, 150));
      } finally {
        if (!cancelled) setLoadingPicker(false);
      }
    }, 150);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [pickingSlot, search, activeProfileId, channels]);

  const assignSlot = (ch: Channel) => {
    if (pickingSlot === null) return;
    setMultiViewSlot(pickingSlot, ch);
    setPickingSlot(null);
    setSearch('');
  };

  const hasAnyChannel = multiViewSlots.some((s) => s !== null);

  return (
    <div className="flex h-full flex-col overflow-hidden bg-[#060911]">
      {/* Toolbar */}
      <div className="flex items-center justify-between border-b border-slate-800/80 bg-[#0b101b] px-5 py-3.5">
        <div>
          <h2 className="text-sm font-bold text-white">Çoklu Ekran (Multi-View)</h2>
          <p className="text-[11px] text-slate-400">
            Aynı anda 2 veya 4 kanalı izleyin; seçili kanallar sekme geçişlerinde ve tam ekrandan
            dönüşte korunur.
          </p>
        </div>

        <div className="flex items-center gap-2">
          {hasAnyChannel && (
            <button
              onClick={clearMultiViewSlots}
              className="flex items-center gap-1.5 rounded-xl bg-rose-500/15 px-3 py-2 text-xs font-semibold text-rose-300 ring-1 ring-rose-500/30 transition hover:bg-rose-500/25"
            >
              <Trash2 className="h-3.5 w-3.5" />
              Tümünü Temizle
            </button>
          )}
          <button
            onClick={() => setMultiViewLayout(2)}
            className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold transition ${
              multiViewLayout === 2
                ? 'bg-sky-500 text-slate-950'
                : 'bg-slate-900 text-slate-300 ring-1 ring-slate-800 hover:bg-slate-800'
            }`}
          >
            <Columns2 className="h-3.5 w-3.5" />2 Ekran
          </button>
          <button
            onClick={() => setMultiViewLayout(4)}
            className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold transition ${
              multiViewLayout === 4
                ? 'bg-sky-500 text-slate-950'
                : 'bg-slate-900 text-slate-300 ring-1 ring-slate-800 hover:bg-slate-800'
            }`}
          >
            <Grid2x2 className="h-3.5 w-3.5" />4 Ekran
          </button>
        </div>
      </div>

      {/* Grid Area */}
      <div
        className={`grid flex-1 gap-3 p-4 ${
          multiViewLayout === 2 ? 'grid-cols-2 grid-rows-1' : 'grid-cols-2 grid-rows-2'
        }`}
      >
        {Array.from({ length: multiViewLayout }, (_, idx) => (
          <MultiViewTile
            key={idx}
            slotIndex={idx}
            channel={multiViewSlots[idx]}
            isAudioActive={multiViewAudioSlot === idx}
            suspended={windowHidden}
            onSelectAudio={() => setMultiViewAudioSlot(idx)}
            onPickChannel={() => setPickingSlot(idx)}
            onRemove={() => setMultiViewSlot(idx, null)}
            onExpandFull={(ch) => void playLiveChannel(ch)}
          />
        ))}
      </div>

      {/* Channel Picker Modal */}
      {pickingSlot !== null && (
        <div
          className="fixed inset-0 z-40 flex items-center justify-center bg-black/75 p-6 backdrop-blur-md"
          onClick={() => setPickingSlot(null)}
        >
          <div
            className="flex max-h-[80vh] w-full max-w-lg flex-col overflow-hidden rounded-3xl border border-slate-700/80 bg-[#0d121f] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-slate-800 px-5 py-4">
              <h3 className="text-sm font-bold text-white">
                Ekran {pickingSlot + 1} için Kanal Seç
              </h3>
              <button
                onClick={() => setPickingSlot(null)}
                className="rounded-lg p-1 text-slate-400 hover:bg-slate-800 hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="border-b border-slate-800 p-3">
              <div className="relative">
                <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-500" />
                <input
                  type="text"
                  autoFocus
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder="Tüm kanallarda ara (Türkçe karakter uyumlu)..."
                  className="w-full rounded-xl border border-slate-700 bg-slate-950 py-2 pl-9 pr-3 text-xs text-white outline-none focus:border-sky-500"
                />
              </div>
            </div>
            <div className="flex-1 space-y-1 overflow-y-auto p-3">
              {loadingPicker ? (
                <div className="py-10 text-center text-xs text-slate-400">Kanallar aranıyor...</div>
              ) : pickerChannels.length === 0 ? (
                <div className="py-10 text-center text-xs text-slate-500">Kanal bulunamadı.</div>
              ) : (
                pickerChannels.map((ch) => (
                  <button
                    key={ch.id}
                    onClick={() => assignSlot(ch)}
                    className="flex w-full items-center gap-3 rounded-xl px-3 py-2 text-left transition hover:bg-slate-800/80"
                  >
                    <div className="flex h-8 w-8 shrink-0 items-center justify-center overflow-hidden rounded bg-slate-950">
                      {ch.logo ? (
                        <img src={ch.logo} alt={ch.name} className="h-full w-full object-contain" />
                      ) : (
                        <Tv2 className="h-4 w-4 text-slate-600" />
                      )}
                    </div>
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-xs font-semibold text-white">{ch.name}</p>
                      <p className="truncate text-[10px] text-slate-400">
                        {ch.currentProgram?.title || 'Canlı Yayın'}
                      </p>
                    </div>
                  </button>
                ))
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
