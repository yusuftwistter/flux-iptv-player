import React, { useEffect, useRef, useState } from 'react';
import Hls from 'hls.js';
import {
  Loader2,
  Maximize2,
  Pause,
  Play,
  Power,
  Tv2,
  Volume2,
  VolumeX,
} from 'lucide-react';
import type { Channel } from '@/types/iptv';
import { api, isTauriRuntime } from '@/services/api';
import { syncSystemAudioMute, useSystemAudioMute } from '@/hooks/useSystemAudioMute';

function toHlsUrl(url: string): string {
  if (/\/live\/.+\.ts(\?.*)?$/i.test(url)) {
    return url.replace(/\.ts(\?.*)?$/i, '.m3u8$1');
  }
  return url;
}

interface Props {
  channel: Channel;
  userAgent?: string;
  suspended: boolean;
  onExpandFull: (channel: Channel) => void;
}

const PREVIEW_ENABLED_KEY = 'fluxiptv_live_preview_enabled';
const PREVIEW_MUTED_KEY = 'fluxiptv_live_preview_muted';
const PREVIEW_VOLUME_KEY = 'fluxiptv_live_preview_volume';

function readPreviewVolume(): number {
  try {
    const raw = localStorage.getItem(PREVIEW_VOLUME_KEY);
    const value = raw == null ? 0.8 : Number(raw);
    if (!Number.isFinite(value)) return 0.8;
    return Math.min(1, Math.max(0, value));
  } catch {
    return 0.8;
  }
}

export const ChannelPreviewPlayer: React.FC<Props> = ({
  channel,
  userAgent,
  suspended,
  onExpandFull,
}) => {
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const [enabled, setEnabled] = useState<boolean>(() => {
    try {
      return localStorage.getItem(PREVIEW_ENABLED_KEY) !== 'false';
    } catch {
      return true;
    }
  });
  const [muted, setMuted] = useState<boolean>(() => {
    try {
      return localStorage.getItem(PREVIEW_MUTED_KEY) === 'true';
    } catch {
      return false;
    }
  });
  const [paused, setPaused] = useState(false);
  const [loading, setLoading] = useState(false);
  const [hasVideo, setHasVideo] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [volume, setVolume] = useState(readPreviewVolume);
  const volumeRef = useRef(volume);
  const mutedRef = useRef(muted);
  const lastAudibleVolumeRef = useRef(volume > 0 ? volume : 0.8);
  const { systemMuted, noteLocalMuteChange } = useSystemAudioMute(enabled && !suspended);
  const systemMuteBaselineRef = useRef<boolean | null>(null);
  volumeRef.current = volume;
  mutedRef.current = muted;

  const toggleEnabled = () => {
    setEnabled((prev) => {
      const next = !prev;
      try {
        localStorage.setItem(PREVIEW_ENABLED_KEY, String(next));
      } catch {
        // ignore
      }
      return next;
    });
  };

  const persistMuted = (next: boolean) => {
    try {
      localStorage.setItem(PREVIEW_MUTED_KEY, String(next));
    } catch {
      // ignore
    }
  };

  const persistVolume = (next: number) => {
    try {
      localStorage.setItem(PREVIEW_VOLUME_KEY, String(next));
    } catch {
      // ignore
    }
  };

  const toggleMuted = () => {
    const silent = mutedRef.current || volumeRef.current === 0;
    if (silent) {
      const restored =
        volumeRef.current > 0 ? volumeRef.current : lastAudibleVolumeRef.current || 0.8;
      setVolume(restored);
      persistVolume(restored);
      setMuted(false);
      persistMuted(false);
      noteLocalMuteChange();
      syncSystemAudioMute(false);
      return;
    }
    if (volumeRef.current > 0) {
      lastAudibleVolumeRef.current = volumeRef.current;
    }
    setMuted(true);
    persistMuted(true);
    noteLocalMuteChange();
    syncSystemAudioMute(true);
  };

  useEffect(() => {
    if (suspended || !enabled) {
      systemMuteBaselineRef.current = null;
      return;
    }
    if (!mutedRef.current) syncSystemAudioMute(false);
  }, [suspended, enabled]);

  useEffect(() => {
    if (suspended || !enabled || systemMuted === null) return;
    if (systemMuteBaselineRef.current === null) {
      systemMuteBaselineRef.current = systemMuted;
      return;
    }
    if (systemMuteBaselineRef.current === systemMuted) return;
    systemMuteBaselineRef.current = systemMuted;
    if (systemMuted) {
      if (volumeRef.current > 0) lastAudibleVolumeRef.current = volumeRef.current;
      setMuted(true);
      persistMuted(true);
      return;
    }
    const restored =
      volumeRef.current > 0 ? volumeRef.current : lastAudibleVolumeRef.current || 0.8;
    setVolume(restored);
    persistVolume(restored);
    setMuted(false);
    persistMuted(false);
  }, [systemMuted, suspended, enabled]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;

    if (!enabled || suspended) {
      video.pause();
      video.removeAttribute('src');
      video.load();
      setLoading(false);
      setHasVideo(false);
      setError(null);
      return;
    }

    setError(null);
    setLoading(true);
    setHasVideo(false);
    setPaused(false);

    let hls: Hls | null = null;
    let bridgeSessionId: number | null = null;
    let networkRetries = 0;
    let mediaRetries = 0;
    let started = false;
    let disposed = false;
    let loadTimer: number | null = null;
    let waitingTimer: number | null = null;
    let fallbackToHlsJs: (() => void) | null = null;

    const armTimeout = () => {
      if (loadTimer !== null) window.clearTimeout(loadTimer);
      loadTimer = window.setTimeout(() => {
        if (started || disposed) return;
        setLoading(false);
        setHasVideo(false);
        setError('Yayın yüklenemedi. Kanalı yeniden deneyin.');
        if (hls) {
          hls.destroy();
          hls = null;
        }
        video.pause();
      }, 14000);
    };

    const onPlaying = () => {
      if (disposed) return;
      started = true;
      if (loadTimer !== null) window.clearTimeout(loadTimer);
      if (waitingTimer !== null) {
        window.clearTimeout(waitingTimer);
        waitingTimer = null;
      }
      setLoading(false);
      setHasVideo(true);
      setPaused(false);
      setError(null);
    };
    const onCanPlay = () => {
      if (disposed || video.paused) return;
      started = true;
      if (loadTimer !== null) window.clearTimeout(loadTimer);
      if (waitingTimer !== null) {
        window.clearTimeout(waitingTimer);
        waitingTimer = null;
      }
      setLoading(false);
      setHasVideo(true);
      setError(null);
    };
    const onWaiting = () => {
      if (disposed) return;
      if (!started) {
        setLoading(true);
        return;
      }
      if (waitingTimer !== null) window.clearTimeout(waitingTimer);
      waitingTimer = window.setTimeout(() => {
        if (!disposed) setLoading(true);
      }, 450);
    };
    const onPause = () => {
      if (!disposed) setPaused(true);
    };
    const onError = () => {
      if (disposed) return;
      if (!started && fallbackToHlsJs) {
        const runFallback = fallbackToHlsJs;
        fallbackToHlsJs = null;
        runFallback();
        return;
      }
      if (loadTimer !== null) window.clearTimeout(loadTimer);
      setLoading(false);
      setHasVideo(false);
      setError('Bu yayın formatı önizlemede açılamadı; Tam Ekran (libmpv GPU) ile izleyebilirsiniz.');
    };

    video.addEventListener('playing', onPlaying);
    video.addEventListener('canplay', onCanPlay);
    video.addEventListener('waiting', onWaiting);
    video.addEventListener('pause', onPause);
    video.addEventListener('error', onError);

    const startPlayback = (hlsUrl: string) => {
      if (disposed) return;
      armTimeout();

      const safeVideoPlay = () => {
        video.volume = volumeRef.current;
        video.muted = mutedRef.current;
        video.play().catch((err: unknown) => {
          if (disposed) return;
          const name = err instanceof Error ? err.name : '';
          // Only mute if the webview explicitly blocked unmuted autoplay; never mute on AbortError.
          if (name === 'NotAllowedError') {
            video.muted = true;
            setMuted(true);
            video.play().catch(() => {});
          }
        });
      };

      const startHlsJs = () => {
        if (disposed) return;
        fallbackToHlsJs = null;
        hls = new Hls({
          enableWorker: true,
          lowLatencyMode: false,
          maxBufferLength: 16,
          maxMaxBufferLength: 30,
          liveSyncDurationCount: 3,
          liveMaxLatencyDurationCount: 6,
          maxBufferHole: 0.8,
          nudgeOffset: 0.2,
          nudgeMaxRetry: 10,
        });
        hls.loadSource(hlsUrl);
        hls.attachMedia(video);
        hls.on(Hls.Events.MANIFEST_PARSED, () => {
          if (disposed) return;
          safeVideoPlay();
        });
        hls.on(Hls.Events.ERROR, (_event, data) => {
          if (!data.fatal || disposed) return;
          if (data.type === Hls.ErrorTypes.NETWORK_ERROR && networkRetries < 2) {
            networkRetries += 1;
            hls?.startLoad();
          } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR && mediaRetries < 2) {
            mediaRetries += 1;
            hls?.recoverMediaError();
          } else {
            if (loadTimer !== null) window.clearTimeout(loadTimer);
            hls?.destroy();
            hls = null;
            setLoading(false);
            setError('Bu yayın formatı önizlemede açılamadı; Tam Ekran (libmpv GPU) ile izleyebilirsiniz.');
          }
        });
      };

      const isDirectTs = /\/stream\/\d+\.ts(\?|$)/i.test(hlsUrl);
      const isLinuxWebKit =
        isTauriRuntime() &&
        typeof navigator !== 'undefined' &&
        /linux/i.test(navigator.userAgent || navigator.platform || '');

      // On Linux WebKitGTK, canPlayType() returns "" even though GStreamer natively decodes
      // continuous MPEG-TS (`/stream/<id>.ts`) and native HLS with full MP2/AC-3/E-AC-3/AAC
      // audio + VA-API GPU acceleration (bypassing hls.js MSE limitations completely).
      const supportsNativeHls =
        isLinuxWebKit ||
        Boolean(
          video.canPlayType('application/vnd.apple.mpegurl') ||
            video.canPlayType('application/x-mpegURL'),
        );

      if (isDirectTs) {
        video.src = hlsUrl;
        safeVideoPlay();
      } else if (supportsNativeHls) {
        if (Hls.isSupported()) {
          fallbackToHlsJs = () => {
            video.removeAttribute('src');
            video.load();
            startHlsJs();
          };
        }
        video.src = hlsUrl;
        safeVideoPlay();
      } else if (Hls.isSupported()) {
        startHlsJs();
      } else {
        if (loadTimer !== null) window.clearTimeout(loadTimer);
        setLoading(false);
        setError('Önizleme için HLS desteği bulunamadı; Tam Ekran (libmpv GPU) kullanın.');
      }
    };

    // Debounce startup by 260ms so double-clicking a channel opens fullscreen directly
    // without firing an unnecessary preview request first.
    const startDelay = window.setTimeout(() => {
      if (disposed) return;
      if (isTauriRuntime()) {
        void api
          .streamBridgePrepare({
            url: channel.streamUrl,
            userAgent: userAgent ?? null,
            consumer: 'preview',
          })
          .then((res) => {
            if (disposed) {
              void api.streamBridgeReleasePreview(res.sessionId).catch(() => {});
              return;
            }
            bridgeSessionId = res.sessionId;
            const cacheBust = `${res.localUrl}${res.localUrl.includes('?') ? '&' : '?'}t=${Date.now()}`;
            startPlayback(cacheBust);
          })
          .catch(() => {
            if (disposed) return;
            setLoading(false);
            setError('Önizleme akışı başlatılamadı; Tam Ekran (libmpv GPU) ile izleyebilirsiniz.');
          });
      } else {
        startPlayback(toHlsUrl(channel.streamUrl));
      }
    }, 260);

    return () => {
      disposed = true;
      window.clearTimeout(startDelay);
      if (loadTimer !== null) window.clearTimeout(loadTimer);
      if (waitingTimer !== null) window.clearTimeout(waitingTimer);
      video.removeEventListener('playing', onPlaying);
      video.removeEventListener('canplay', onCanPlay);
      video.removeEventListener('waiting', onWaiting);
      video.removeEventListener('pause', onPause);
      video.removeEventListener('error', onError);
      if (hls) {
        hls.destroy();
      }
      video.pause();
      video.removeAttribute('src');
      video.load();
      if (bridgeSessionId !== null && isTauriRuntime()) {
        void api.streamBridgeReleasePreview(bridgeSessionId).catch(() => {});
      }
    };
  }, [channel.id, channel.streamUrl, userAgent, enabled, suspended]);

  useEffect(() => {
    const video = videoRef.current;
    if (!video) return;
    video.muted = muted;
    video.volume = volume;
  }, [muted, volume]);

  const togglePlayPause = () => {
    const video = videoRef.current;
    if (!video || !enabled) return;
    if (video.paused) {
      video.play().catch(() => {});
    } else {
      video.pause();
    }
  };

  return (
    <div className="group relative aspect-video w-full overflow-hidden rounded-xl border border-slate-800 bg-[#04060b] shadow-lg">
      <video
        ref={videoRef}
        onDoubleClick={() => onExpandFull(channel)}
        className={`h-full w-full cursor-pointer object-contain transition-opacity duration-200 ${
          enabled && hasVideo && !error ? 'opacity-100' : 'opacity-0'
        }`}
        playsInline
      />

      {/* Disabled State */}
      {!enabled && (
        <div className="absolute inset-0 flex flex-col items-center justify-center bg-slate-950/90 p-4 text-center">
          {channel.logo ? (
            <img
              src={channel.logo}
              alt={channel.name}
              className="mb-2 h-10 w-10 rounded-lg object-contain opacity-80"
            />
          ) : (
            <Tv2 className="mb-2 h-8 w-8 text-slate-600" />
          )}
          <p className="text-xs font-medium text-slate-400">Canlı Önizleme Kapalı</p>
          <button
            onClick={toggleEnabled}
            className="mt-2.5 flex items-center gap-1.5 rounded-lg bg-sky-500/20 px-3 py-1.5 text-[11px] font-semibold text-sky-300 ring-1 ring-sky-500/40 hover:bg-sky-500/30"
          >
            <Play className="h-3 w-3 fill-current" />
            Önizlemeyi Aç
          </button>
        </div>
      )}

      {/* Loading State */}
      {enabled && loading && !error && (
        <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center bg-[#04060b]/85">
          <Loader2 className="h-6 w-6 animate-spin text-sky-400" />
          <span className="mt-2 text-[11px] font-medium text-slate-300">
            Önizleme yükleniyor...
          </span>
        </div>
      )}

      {/* Error State */}
      {enabled && error && (
        <div className="absolute inset-0 flex flex-col items-center justify-center bg-slate-950/95 p-4 text-center">
          <p className="max-w-xs text-[11px] leading-relaxed text-slate-300">{error}</p>
          <button
            onClick={() => onExpandFull(channel)}
            className="mt-2.5 flex items-center gap-1.5 rounded-lg bg-sky-500 px-3.5 py-1.5 text-[11px] font-bold text-slate-950 hover:bg-sky-400"
          >
            <Maximize2 className="h-3 w-3" />
            Tam Ekran (libmpv) Aç
          </button>
        </div>
      )}

      {/* Top Overlay Badge + Preview Power Toggle */}
      <div className="pointer-events-none absolute inset-x-0 top-0 flex items-center justify-between bg-gradient-to-b from-black/80 via-black/35 to-transparent px-2.5 py-2">
        <div className="flex items-center gap-1.5">
          {enabled && !error && (
            <span className="inline-flex items-center gap-1 rounded-md bg-rose-950/85 px-1.5 py-0.5 text-[10px] font-bold text-rose-300 ring-1 ring-rose-500/40">
              <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-rose-400" />
              ÖNİZLEME
            </span>
          )}
        </div>
        <button
          onClick={toggleEnabled}
          className="pointer-events-auto rounded-lg bg-black/75 p-1.5 text-slate-300 transition hover:bg-black/95 hover:text-white"
          title={enabled ? 'Önizlemeyi Kapat' : 'Önizlemeyi Aç'}
        >
          <Power className={`h-3.5 w-3.5 ${enabled ? 'text-emerald-400' : 'text-slate-500'}`} />
        </button>
      </div>

      {/* Bottom Mini Controls Bar */}
      {enabled && !error && (
        <div className="absolute inset-x-0 bottom-0 flex items-center justify-between gap-2 bg-gradient-to-t from-black/90 via-black/55 to-transparent px-2.5 py-2 opacity-90 transition group-hover:opacity-100">
          <div className="flex items-center gap-1.5">
            <button
              onClick={togglePlayPause}
              className="rounded-lg bg-black/60 p-1.5 text-white transition hover:bg-sky-500 hover:text-slate-950"
              title={paused ? 'Oynat' : 'Duraklat'}
            >
              {paused ? (
                <Play className="h-3.5 w-3.5 fill-current" />
              ) : (
                <Pause className="h-3.5 w-3.5 fill-current" />
              )}
            </button>

            <button
              type="button"
              onClick={(event) => {
                event.stopPropagation();
                toggleMuted();
              }}
              className="rounded-lg bg-black/60 p-1.5 text-white transition hover:bg-white/20"
              title={muted || volume === 0 ? 'Sesi Aç' : 'Sessize Al'}
            >
              {muted || volume === 0 ? (
                <VolumeX className="h-3.5 w-3.5 text-rose-300" />
              ) : (
                <Volume2 className="h-3.5 w-3.5 text-sky-300" />
              )}
            </button>

            <input
              type="range"
              min={0}
              max={1}
              step={0.05}
              value={muted ? 0 : volume}
              style={{ ['--dvr-fill' as string]: `${Math.round((muted ? 0 : volume) * 100)}%` }}
              onChange={(e) => {
                const v = Number(e.target.value);
                if (v > 0) lastAudibleVolumeRef.current = v;
                setVolume(v);
                persistVolume(v);
                if (v > 0 && mutedRef.current) {
                  setMuted(false);
                  persistMuted(false);
                  noteLocalMuteChange();
                  syncSystemAudioMute(false);
                } else if (v === 0) {
                  noteLocalMuteChange();
                  syncSystemAudioMute(true);
                }
              }}
              className="dvr-slider volume-slider w-16"
              title="Önizleme Sesi"
            />
          </div>

          <button
            onClick={() => onExpandFull(channel)}
            className="flex items-center gap-1 rounded-lg bg-sky-500/90 px-2.5 py-1 text-[11px] font-bold text-slate-950 shadow transition hover:bg-sky-400"
            title="Tam Ekran (libmpv GPU) Oynatıcıda Aç (Çift Tık)"
          >
            <Maximize2 className="h-3 w-3" />
            Büyüt
          </button>
        </div>
      )}
    </div>
  );
};
