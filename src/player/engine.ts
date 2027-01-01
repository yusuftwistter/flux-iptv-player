import Hls from 'hls.js';
import type { AppSettings, MediaTrack, PlayerTechStats } from '@/types/iptv';
import { api, isTauriRuntime } from '@/services/api';

export interface PlayerSnapshot {
  engine: 'libmpv' | 'hls-web';
  paused: boolean;
  buffering: boolean;
  timePos: number;
  duration: number;
  volume: number;
  muted: boolean;
  speed: number;
  deinterlace: boolean;
  aspectRatio: string;
  tracks: MediaTrack[];
  stats: PlayerTechStats;
  error: string | null;
}

type SnapshotListener = (partial: Partial<PlayerSnapshot>) => void;

export interface LoadOptions {
  url: string;
  userAgent?: string;
  startSec?: number;
  isLive?: boolean;
  settings: AppSettings;
}

/**
 * Unified Player Engine:
 * - Primary (Windows & Linux desktop): Direct Rust FFI to official `libmpv` C API
 *   (no third-party wrapper DLL, thread-safe Mutex-serialized calls, hardware decoding,
 *   full MPEG-TS / H.265 / AV1 / AC3 / MKV support).
 * - Automatic Fallback: `hls.js` + HTML5 `<video>` (pure browser mode or if system libmpv is absent).
 */
class FluxPlayerEngine {
  private engineType: 'libmpv' | 'hls-web' = 'hls-web';
  private mpvInitialized = false;
  private mpvPollTimer: ReturnType<typeof setInterval> | null = null;

  private videoEl: HTMLVideoElement | null = null;
  private hls: Hls | null = null;
  private webTimer: ReturnType<typeof setInterval> | null = null;

  private listener: SnapshotListener | null = null;
  private mpvInitFailureReason: string | null = null;
  private lastStats: PlayerTechStats = {
    engine: 'libmpv',
    width: 0,
    height: 0,
    fps: 0,
    videoCodec: '',
    audioCodec: '',
    videoBitrateKbps: 0,
    cacheDurationSec: 0,
    cacheUsedMb: 0,
    hwdecCurrent: 'Otomatik',
  };
  private detailsLoadedForCurrentStream = false;

  public subscribe(listener: SnapshotListener): () => void {
    this.listener = listener;
    return () => {
      if (this.listener === listener) {
        this.listener = null;
      }
    };
  }

  public attachVideoElement(el: HTMLVideoElement | null): void {
    this.videoEl = el;
  }

  public getEngineType(): 'libmpv' | 'hls-web' {
    return this.engineType;
  }

  private emit(partial: Partial<PlayerSnapshot>): void {
    this.listener?.(partial);
  }

  public async ensureInitialized(settings: AppSettings): Promise<'libmpv' | 'hls-web'> {
    if (this.mpvInitialized && this.engineType === 'libmpv') {
      return 'libmpv';
    }

    if (isTauriRuntime()) {
      try {
        await api.mpvInit({
          hwdec: settings.hwdec || 'auto-safe',
          deinterlace: settings.deinterlace,
          volume: settings.volume ?? 85,
          autoReconnect: settings.autoReconnect,
          cacheMb: settings.timeshiftCacheMb,
          diskCache: settings.timeshiftDiskCache,
        });

        this.mpvInitialized = true;
        this.mpvInitFailureReason = null;
        this.engineType = 'libmpv';
        this.startMpvPolling();
        this.emit({ engine: 'libmpv', error: null });
        return 'libmpv';
      } catch (err) {
        console.warn('[FluxIPTV] Direct libmpv init failed, falling back to Web engine:', err);
        this.mpvInitFailureReason = String(err);
        this.engineType = 'hls-web';
        this.emit({ engine: 'hls-web' });
        return 'hls-web';
      }
    }

    this.engineType = 'hls-web';
    this.emit({ engine: 'hls-web' });
    return 'hls-web';
  }

  private startMpvPolling(): void {
    if (this.mpvPollTimer) clearInterval(this.mpvPollTimer);
    let busy = false;
    let tick = 0;
    this.mpvPollTimer = setInterval(async () => {
      if (busy || this.engineType !== 'libmpv' || !this.mpvInitialized) return;
      busy = true;
      tick += 1;
      try {
        const wantDetails = !this.detailsLoadedForCurrentStream || tick % 6 === 0;
        const st = await api.mpvGetState(wantDetails);
        if (!st.initialized) return;

        if (st.width > 0 && wantDetails && st.tracks.length > 0) {
          this.detailsLoadedForCurrentStream = true;
        }

        const nextStats: PlayerTechStats = wantDetails
          ? {
              engine: 'libmpv',
              width: st.width,
              height: st.height,
              fps: st.fps,
              videoCodec: st.videoCodec,
              audioCodec: st.audioCodec,
              videoBitrateKbps: st.videoBitrateKbps,
              cacheDurationSec: st.cacheDurationSec,
              cacheUsedMb: 0,
              hwdecCurrent: st.hwdecCurrent,
            }
          : {
              ...this.lastStats,
              engine: 'libmpv',
              width: st.width,
              height: st.height,
            };
        this.lastStats = nextStats;

        const patch: Partial<PlayerSnapshot> = {
          paused: st.paused,
          buffering:
            st.buffering || (!st.idleActive && st.width === 0 && st.timePos === 0 && !st.lastError),
          timePos: st.timePos,
          duration: st.duration,
          volume: st.volume,
          muted: st.muted,
          speed: st.speed || 1,
          error: st.lastError ?? null,
          stats: nextStats,
        };

        if (wantDetails) {
          patch.tracks = (st.tracks ?? []).map((t) => ({
            id: t.id,
            type: t.type,
            title: t.title ?? undefined,
            lang: t.lang ?? undefined,
            codec: t.codec ?? undefined,
            selected: t.selected,
          }));
        }

        this.emit(patch);
      } catch {
        // Ignore transient poll error
      } finally {
        busy = false;
      }
    }, 750);
  }

  public async refreshDetails(): Promise<void> {
    if (this.engineType !== 'libmpv' || !this.mpvInitialized) return;
    try {
      const st = await api.mpvGetState(true);
      if (!st.initialized) return;
      const nextStats: PlayerTechStats = {
        engine: 'libmpv',
        width: st.width,
        height: st.height,
        fps: st.fps,
        videoCodec: st.videoCodec,
        audioCodec: st.audioCodec,
        videoBitrateKbps: st.videoBitrateKbps,
        cacheDurationSec: st.cacheDurationSec,
        cacheUsedMb: 0,
        hwdecCurrent: st.hwdecCurrent,
      };
      this.lastStats = nextStats;
      this.emit({
        stats: nextStats,
        tracks: (st.tracks ?? []).map((t) => ({
          id: t.id,
          type: t.type,
          title: t.title ?? undefined,
          lang: t.lang ?? undefined,
          codec: t.codec ?? undefined,
          selected: t.selected,
        })),
      });
    } catch {
      // Ignore
    }
  }

  public async load(opts: LoadOptions): Promise<void> {
    this.detailsLoadedForCurrentStream = false;
    this.lastStats = {
      ...this.lastStats,
      width: 0,
      height: 0,
      fps: 0,
      videoCodec: '',
      audioCodec: '',
      videoBitrateKbps: 0,
    };
    this.emit({
      buffering: true,
      error: null,
      timePos: opts.startSec ?? 0,
      duration: 0,
      paused: false,
      tracks: [],
      stats: this.lastStats,
    });

    const engine = await this.ensureInitialized(opts.settings);

    if (engine === 'libmpv') {
      try {
        await api.mpvLoad({
          url: opts.url,
          userAgent: opts.userAgent ?? null,
          startSec: opts.startSec ?? null,
          deinterlace: opts.settings.deinterlace,
        });
      } catch {
        this.emit({
          buffering: false,
          error: 'Yayın açılamadı. Sunucu bağlantısını veya kanalın aktif olduğunu kontrol edin.',
        });
      }
      return;
    }

    this.loadWebFallback(opts);
  }

  private loadWebFallback(opts: LoadOptions): void {
    const video = this.videoEl;
    if (!video) {
      this.emit({ buffering: false, error: 'Video elementi hazır değil.' });
      return;
    }

    this.cleanupWeb();
    video.volume = Math.min(1, Math.max(0, (opts.settings.volume ?? 85) / 100));

    const isHls = opts.url.toLowerCase().includes('.m3u8') || opts.url.toLowerCase().includes('m3u8');

    if (isHls && Hls.isSupported()) {
      const hls = new Hls({
        enableWorker: true,
        lowLatencyMode: false,
        maxBufferLength: 60,
        maxMaxBufferLength: 180,
      });
      this.hls = hls;
      hls.loadSource(opts.url);
      hls.attachMedia(video);

      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        if (opts.startSec && opts.startSec > 2) {
          video.currentTime = opts.startSec;
        }
        video.play().catch(() => {});
        this.updateWebTracks();
      });

      hls.on(Hls.Events.AUDIO_TRACKS_UPDATED, () => this.updateWebTracks());
      hls.on(Hls.Events.SUBTITLE_TRACKS_UPDATED, () => this.updateWebTracks());

      hls.on(Hls.Events.ERROR, (_ev, data) => {
        if (data.fatal) {
          if (data.type === Hls.ErrorTypes.NETWORK_ERROR && opts.settings.autoReconnect) {
            hls.startLoad();
          } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
            hls.recoverMediaError();
          } else {
            this.emit({
              buffering: false,
              error: translateHlsError(data.details),
            });
          }
        }
      });
    } else {
      video.src = opts.url;
      if (opts.startSec && opts.startSec > 2) {
        video.addEventListener(
          'loadedmetadata',
          () => {
            video.currentTime = opts.startSec!;
          },
          { once: true },
        );
      }
      video.play().catch(() => {});
    }

    video.onplaying = () => this.emit({ paused: false, buffering: false, error: null });
    video.onpause = () => this.emit({ paused: true });
    video.onwaiting = () => this.emit({ buffering: true });
    video.onerror = () => {
      this.emit({
        buffering: false,
        error:
          this.mpvInitFailureReason ??
          'Tarayıcı motoru bu yayın formatını oynatamadı. MPEG-TS / H.265 / AC3 yayınlar için libmpv motoru gereklidir.',
      });
    };

    this.webTimer = setInterval(() => {
      if (!this.videoEl) return;
      const v = this.videoEl;
      const pos = Number.isFinite(v.currentTime) ? v.currentTime : 0;
      const dur = Number.isFinite(v.duration) && v.duration !== Infinity ? v.duration : 0;
      const level = this.hls?.levels?.[this.hls.currentLevel];

      this.emit({
        timePos: pos,
        duration: dur,
        paused: v.paused,
        volume: Math.round(v.volume * 100),
        muted: v.muted,
        speed: v.playbackRate,
        stats: {
          engine: 'hls-web',
          width: v.videoWidth || level?.width || 0,
          height: v.videoHeight || level?.height || 0,
          fps: level?.frameRate || 0,
          videoCodec: level?.videoCodec || 'HTML5/HLS',
          audioCodec: level?.audioCodec || 'AAC',
          videoBitrateKbps: level?.bitrate ? Math.round(level.bitrate / 1000) : 0,
          cacheDurationSec: 0,
          cacheUsedMb: 0,
          hwdecCurrent: 'Tarayıcı GPU',
        },
      });
    }, 400);
  }

  private updateWebTracks(): void {
    if (!this.hls) return;
    const tracks: MediaTrack[] = [];
    this.hls.audioTracks.forEach((t, idx) => {
      tracks.push({
        id: idx + 1,
        type: 'audio',
        title: t.name,
        lang: t.lang,
        selected: idx === this.hls?.audioTrack,
      });
    });
    this.hls.subtitleTracks.forEach((t, idx) => {
      tracks.push({
        id: idx + 1,
        type: 'sub',
        title: t.name,
        lang: t.lang,
        selected: idx === this.hls?.subtitleTrack,
      });
    });
    this.emit({ tracks });
  }

  public async setPaused(paused: boolean): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('pause', paused ? 'yes' : 'no').catch(() => {});
    } else if (this.videoEl) {
      if (paused) this.videoEl.pause();
      else await this.videoEl.play().catch(() => {});
    }
    this.emit({ paused });
  }

  public async seekRelative(deltaSec: number): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvCommand(['seek', String(deltaSec), 'relative', 'exact']).catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.currentTime = Math.max(0, this.videoEl.currentTime + deltaSec);
    }
  }

  public async seekAbsolute(targetSec: number): Promise<void> {
    const safe = Math.max(0, targetSec);
    if (this.engineType === 'libmpv') {
      await api.mpvCommand(['seek', String(safe), 'absolute', 'exact']).catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.currentTime = safe;
    }
  }

  public async setVolume(vol: number): Promise<void> {
    const clamped = Math.min(130, Math.max(0, Math.round(vol)));
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('volume', String(clamped)).catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.volume = Math.min(1, clamped / 100);
    }
    this.emit({ volume: clamped });
  }

  public async setMuted(muted: boolean): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('mute', muted ? 'yes' : 'no').catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.muted = muted;
    }
    this.emit({ muted });
  }

  public async setSpeed(speed: number): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('speed', String(speed)).catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.playbackRate = speed;
    }
    this.emit({ speed });
  }

  public async setDeinterlace(enabled: boolean): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('deinterlace', enabled ? 'yes' : 'no').catch(() => {});
    }
    this.emit({ deinterlace: enabled });
  }

  public async setAspectRatio(ratio: string): Promise<void> {
    if (this.engineType === 'libmpv') {
      const val = ratio === 'auto' ? '-1' : ratio;
      await api.mpvSetProperty('video-aspect-override', val).catch(() => {});
    }
    this.emit({ aspectRatio: ratio });
  }

  public async selectAudioTrack(trackId: number): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('aid', String(trackId)).catch(() => {});
    } else if (this.hls) {
      this.hls.audioTrack = trackId - 1;
      this.updateWebTracks();
    }
  }

  public async selectSubtitleTrack(trackId: number | 'no'): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('sid', String(trackId)).catch(() => {});
    } else if (this.hls) {
      this.hls.subtitleTrack = trackId === 'no' ? -1 : trackId - 1;
      this.updateWebTracks();
    }
  }

  public async addExternalSubtitle(pathOrUrl: string): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvCommand(['sub-add', pathOrUrl, 'select']).catch(() => {});
    }
  }

  public async stop(): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvStop().catch(() => {});
    }
    this.cleanupWeb();
    this.emit({
      paused: true,
      buffering: false,
      timePos: 0,
      duration: 0,
      error: null,
    });
  }

  private cleanupWeb(): void {
    if (this.webTimer) {
      clearInterval(this.webTimer);
      this.webTimer = null;
    }
    if (this.hls) {
      this.hls.destroy();
      this.hls = null;
    }
    if (this.videoEl) {
      this.videoEl.pause();
      this.videoEl.removeAttribute('src');
      this.videoEl.load();
    }
  }
}

function translateHlsError(details: string): string {
  switch (details) {
    case 'manifestLoadError':
    case 'manifestLoadTimeOut':
      return 'Yayın akışı yüklenemedi. Kanal çevrimdışı olabilir veya sunucu bağlantısı kesildi.';
    case 'manifestParsingError':
      return 'Yayın akış listesi geçersiz veya desteklenmeyen biçimde.';
    case 'fragLoadError':
    case 'fragLoadTimeOut':
      return 'Yayın parçası indirilemedi. İnternet bağlantınızı kontrol edin.';
    case 'levelLoadError':
    case 'levelLoadTimeOut':
      return 'Yayın kalite katmanı yüklenemedi.';
    case 'bufferStalledError':
      return 'Yayın tamponu tükendi, yeniden bağlanılıyor...';
    case 'mediaError':
    case 'bufferAddCodecError':
      return 'Bu yayın kodeği tarayıcı motorunda desteklenmiyor.';
    default:
      return 'Yayın oynatılırken akış hatası oluştu.';
  }
}

export const playerEngine = new FluxPlayerEngine();
