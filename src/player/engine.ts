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
/** Xtream live and timeshift URLs are MPEG-TS. The web engine plays the HLS form, same as preview. */
export function webStreamUrl(url: string): string {
  if (/^http:\/\/127\.0\.0\.1:\d+\/stream\/\d+\.ts$/i.test(url)) {
    return url.replace('/stream/', '/preview/').replace(/\.ts$/i, '.m3u8');
  }
  if (/\/(live|timeshift)\/.+\.ts(\?.*)?$/i.test(url)) {
    return url.replace(/\.ts(\?.*)?$/i, '.m3u8$1');
  }
  return url;
}

class FluxPlayerEngine {
  private engineType: 'libmpv' | 'hls-web' = isTauriRuntime() ? 'libmpv' : 'hls-web';
  private mpvInitialized = false;
  private mpvInitAttempted = false;
  private mpvPollTimer: ReturnType<typeof setTimeout> | null = null;
  private mpvPollCancel: (() => void) | null = null;
  private volume = 85;
  private muted = false;
  private audioSeeded = false;
  private lastTimePos = 0;
  private lastDuration = 0;
  private lastLocalVolumeAt = 0;
  private lastLocalMuteAt = 0;
  private lastLocalPauseAt = 0;
  private lastLocalSeekAt = 0;
  private lastLocalTrackAt = 0;
  private lastTracks: MediaTrack[] = [];
  private pendingVolume: number | null = null;
  private volumeFlushing = false;
  private loadSeq = 0;
  private loadWatchdog: ReturnType<typeof setTimeout> | null = null;
  private loadTimedOut = false;
  private lastMpvLoadReq: {
    url: string;
    userAgent: string | null;
    startSec: number | null;
    deinterlace: boolean;
  } | null = null;
  private initialRetryCount = 0;
  private initialRetryPending = false;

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

    if (!this.audioSeeded) {
      this.volume = settings.volume ?? this.volume;
      this.audioSeeded = true;
    }

    if (isTauriRuntime() && !this.mpvInitAttempted) {
      this.mpvInitAttempted = true;
      try {
        await api.mpvInit({
          hwdec: settings.hwdec || 'auto-safe',
          deinterlace: settings.deinterlace,
          volume: this.volume,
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

  private stopMpvPolling(): void {
    if (this.mpvPollCancel) {
      this.mpvPollCancel();
      this.mpvPollCancel = null;
    }
    if (this.mpvPollTimer) {
      clearTimeout(this.mpvPollTimer);
      this.mpvPollTimer = null;
    }
  }

  private startMpvPolling(): void {
    this.stopMpvPolling();
    let busy = false;
    let cancelled = false;
    const pollOnce = async () => {
      if (cancelled || busy || this.engineType !== 'libmpv' || !this.mpvInitialized) return;
      busy = true;
      let stillStarting = false;
      try {
        // Backend serves an event-driven mpv_observe_property memory cache (zero mpv lock contention).
        const st = await api.mpvGetState(true);
        if (!st.initialized) return;

        if (st.width > 0 && st.tracks.length > 0) {
          this.detailsLoadedForCurrentStream = true;
        }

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

        const buffering =
          st.buffering || (!st.idleActive && st.width === 0 && !st.lastError);
        const started = st.width > 0;
        stillStarting = !started && !st.lastError && !this.loadTimedOut;

        // If the CDN dropped the very first TCP SYN (fast 4s connect timeout), silently
        // retry up to 2 times before surfacing an error so playback starts seamlessly.
        if (this.initialRetryPending) {
          stillStarting = true;
          return;
        }
        if (
          !started &&
          st.lastError &&
          this.lastMpvLoadReq &&
          this.initialRetryCount < 2 &&
          !this.loadTimedOut
        ) {
          this.initialRetryPending = true;
          this.initialRetryCount += 1;
          const retrySeq = this.loadSeq;
          const req = this.lastMpvLoadReq;
          this.emit({ buffering: true, error: null });
          setTimeout(() => {
            if (retrySeq !== this.loadSeq || this.engineType !== 'libmpv') {
              this.initialRetryPending = false;
              return;
            }
            void api
              .mpvLoad(req)
              .catch(() => {})
              .finally(() => {
                this.initialRetryPending = false;
              });
          }, 350);
          stillStarting = true;
          return;
        }

        if (started || st.lastError) {
          this.clearLoadWatchdog();
          if (started) {
            this.loadTimedOut = false;
            this.initialRetryCount = 0;
          }
        }

        const now = Date.now();
        const keepLocalSeek = now - this.lastLocalSeekAt < 1000;
        const keepLocalVolume = now - this.lastLocalVolumeAt < 900 || this.volumeFlushing;
        const keepLocalMute = now - this.lastLocalMuteAt < 900;
        const keepLocalPause = now - this.lastLocalPauseAt < 900;
        const keepLocalTracks = now - this.lastLocalTrackAt < 1500;

        if (!keepLocalSeek) {
          this.lastTimePos = st.timePos;
        }
        this.lastDuration = st.duration;

        const patch: Partial<PlayerSnapshot> = {
          ...(keepLocalPause ? {} : { paused: st.paused }),
          buffering: this.loadTimedOut ? false : buffering || !started,
          ...(keepLocalSeek ? {} : { timePos: st.timePos }),
          duration: st.duration,
          ...(keepLocalVolume ? {} : { volume: st.volume }),
          ...(keepLocalMute ? {} : { muted: st.muted }),
          speed: st.speed || 1,
          error: st.lastError ?? (this.loadTimedOut && !started ? 'Yayın yüklenemedi. Kanalı yeniden deneyin.' : null),
          stats: nextStats,
        };

        if (!keepLocalTracks) {
          const mapped: MediaTrack[] = (st.tracks ?? []).map((t) => ({
            id: t.id,
            type: t.type,
            title: t.title ?? undefined,
            lang: t.lang ?? undefined,
            codec: t.codec ?? undefined,
            selected: t.selected,
          }));
          if (!tracksEqual(this.lastTracks, mapped)) {
            this.lastTracks = mapped;
            patch.tracks = mapped;
          }
        }

        this.emit(patch);
      } catch {
        // Ignore transient poll error
      } finally {
        busy = false;
        if (!cancelled && this.engineType === 'libmpv' && this.mpvInitialized) {
          // Poll rapidly (100ms) while waiting for the first video frame so the loading veil lifts instantly.
          this.mpvPollTimer = setTimeout(() => void pollOnce(), stillStarting ? 100 : 400);
        }
      }
    };
    this.mpvPollCancel = () => {
      cancelled = true;
    };
    this.mpvPollTimer = setTimeout(() => void pollOnce(), 90);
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
      const mapped: MediaTrack[] = (st.tracks ?? []).map((t) => ({
        id: t.id,
        type: t.type,
        title: t.title ?? undefined,
        lang: t.lang ?? undefined,
        codec: t.codec ?? undefined,
        selected: t.selected,
      }));
      this.lastTracks = mapped;
      this.emit({
        stats: nextStats,
        tracks: mapped,
      });
    } catch {
      // Ignore
    }
  }

  public async load(opts: LoadOptions): Promise<void> {
    const seq = ++this.loadSeq;
    this.detailsLoadedForCurrentStream = false;
    this.initialRetryCount = 0;
    this.initialRetryPending = false;
    this.lastMpvLoadReq = null;
    this.lastTracks = [];
    this.lastLocalTrackAt = 0;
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
      timePos: 0,
      duration: 0,
      paused: false,
      tracks: [],
      stats: this.lastStats,
    });
    this.loadTimedOut = false;
    this.armLoadWatchdog(seq);

    const engine = await this.ensureInitialized(opts.settings);
    if (seq !== this.loadSeq) return;

    if (engine === 'libmpv') {
      this.startMpvPolling();
      const candidates = [opts.url, webStreamUrl(opts.url)].filter(
        (url, index, all) => all.indexOf(url) === index,
      );
      let loaded = false;
      for (const url of candidates) {
        try {
          const req = {
            url,
            userAgent: opts.userAgent ?? null,
            startSec: opts.startSec ?? null,
            deinterlace: opts.settings.deinterlace,
          };
          await api.mpvLoad(req);
          this.lastMpvLoadReq = req;
          loaded = true;
          break;
        } catch {
          // Try the HLS form when the raw MPEG-TS URL cannot be opened.
        }
      }
      await this.applyRememberedAudio();
      if (seq !== this.loadSeq) return;
      if (!loaded) {
        this.clearLoadWatchdog();
        this.emit({
          buffering: false,
          error: 'Yayın açılamadı. Sunucu bağlantısını veya kanalın aktif olduğunu kontrol edin.',
        });
      }
      return;
    }

    const ready = await this.waitForVideoElement();
    if (seq !== this.loadSeq) return;
    if (!ready) {
      this.clearLoadWatchdog();
      this.emit({ buffering: false, error: 'Video elementi hazır değil.' });
      return;
    }

    const webUrl = webStreamUrl(opts.url);
    this.loadWebFallback(webUrl === opts.url ? opts : { ...opts, url: webUrl }, seq);
  }

  private waitForVideoElement(): Promise<boolean> {
    if (this.videoEl) return Promise.resolve(true);
    return new Promise((resolve) => {
      const started = Date.now();
      const tick = () => {
        if (this.videoEl) {
          resolve(true);
          return;
        }
        if (Date.now() - started > 4000) {
          resolve(false);
          return;
        }
        requestAnimationFrame(tick);
      };
      tick();
    });
  }

  private armLoadWatchdog(seq: number): void {
    this.clearLoadWatchdog();
    this.loadWatchdog = setTimeout(() => {
      if (seq !== this.loadSeq) return;
      this.loadTimedOut = true;
      this.emit({
        buffering: false,
        error: 'Yayın yüklenemedi. Kanalı yeniden deneyin.',
      });
    }, 22000);
  }

  private clearLoadWatchdog(): void {
    if (this.loadWatchdog) {
      clearTimeout(this.loadWatchdog);
      this.loadWatchdog = null;
    }
  }

  private async applyRememberedAudio(): Promise<void> {
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('volume', String(this.volume)).catch(() => {});
      await api.mpvSetProperty('mute', this.muted ? 'yes' : 'no').catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.volume = Math.min(1, Math.max(0, this.volume / 100));
      this.videoEl.muted = this.muted;
    }
    this.emit({ volume: this.volume, muted: this.muted });
  }

  private loadWebFallback(opts: LoadOptions, seq: number): void {
    const video = this.videoEl;
    if (!video) {
      this.clearLoadWatchdog();
      this.emit({ buffering: false, error: 'Video elementi hazır değil.' });
      return;
    }

    this.cleanupWeb();
    video.volume = Math.min(1, Math.max(0, this.volume / 100));
    video.muted = this.muted;

    const isHls = opts.url.toLowerCase().includes('.m3u8') || opts.url.toLowerCase().includes('m3u8');
    let networkRetries = 0;
    let mediaRetries = 0;

    const webUnsupportedError = () =>
      this.mpvInitFailureReason
        ? `Tarayıcı motoru bu yayını oynatamadı. libmpv motoru başlatılamadı (${this.mpvInitFailureReason}).`
        : 'Tarayıcı motoru bu yayın formatını oynatamadı. MPEG-TS / H.265 / AC3 yayınlar için libmpv motoru gereklidir.';

    const safePlay = () => {
      video.play().catch((err: unknown) => {
        if (seq !== this.loadSeq) return;
        const name = err instanceof Error ? err.name : '';
        if (name === 'AbortError') return;
        if (name === 'NotSupportedError') {
          this.clearLoadWatchdog();
          this.cleanupWeb();
          this.emit({
            paused: true,
            buffering: false,
            error: webUnsupportedError(),
          });
        }
      });
    };

    if (isHls && Hls.isSupported()) {
      const hls = new Hls({
        enableWorker: true,
        lowLatencyMode: false,
        liveSyncDurationCount: 4,
        liveMaxLatencyDurationCount: 12,
        maxBufferLength: 30,
        maxMaxBufferLength: 60,
        maxBufferHole: 0.5,
        nudgeOffset: 0.2,
      });
      this.hls = hls;
      hls.loadSource(opts.url);
      hls.attachMedia(video);

      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        if (seq !== this.loadSeq) return;
        video.volume = Math.min(1, Math.max(0, this.volume / 100));
        video.muted = this.muted;
        if (!opts.isLive) {
          video.currentTime = Math.max(0, opts.startSec ?? 0);
        }
        safePlay();
        this.updateWebTracks();
      });

      hls.on(Hls.Events.AUDIO_TRACKS_UPDATED, () => this.updateWebTracks());
      hls.on(Hls.Events.SUBTITLE_TRACKS_UPDATED, () => this.updateWebTracks());

      hls.on(Hls.Events.ERROR, (_ev, data) => {
        if (!data.fatal || seq !== this.loadSeq) return;
        if (data.type === Hls.ErrorTypes.NETWORK_ERROR && opts.settings.autoReconnect && networkRetries < 3) {
          networkRetries += 1;
          hls.startLoad();
        } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR && mediaRetries < 2) {
          mediaRetries += 1;
          hls.recoverMediaError();
        } else {
          this.clearLoadWatchdog();
          this.cleanupWeb();
          this.emit({
            paused: true,
            buffering: false,
            error:
              data.type === Hls.ErrorTypes.MEDIA_ERROR
                ? webUnsupportedError()
                : translateHlsError(data.details),
          });
        }
      });
    } else {
      video.src = opts.url;
      if (!opts.isLive) {
        const startAt = Math.max(0, opts.startSec ?? 0);
        video.addEventListener(
          'loadedmetadata',
          () => {
            if (seq !== this.loadSeq) return;
            video.currentTime = startAt;
          },
          { once: true },
        );
      }
      safePlay();
    }

    video.onplaying = () => {
      if (seq !== this.loadSeq) return;
      this.clearLoadWatchdog();
      this.loadTimedOut = false;
      this.emit({ paused: false, buffering: false, error: null });
    };
    video.oncanplay = () => {
      if (seq !== this.loadSeq || video.paused) return;
      this.clearLoadWatchdog();
      this.loadTimedOut = false;
      this.emit({ buffering: false, error: null });
    };
    video.onpause = () => {
      if (seq !== this.loadSeq) return;
      this.emit({ paused: true });
    };
    video.onwaiting = () => {
      if (seq !== this.loadSeq) return;
      this.emit({ buffering: true });
    };
    video.onerror = () => {
      if (seq !== this.loadSeq) return;
      this.clearLoadWatchdog();
      this.cleanupWeb();
      this.emit({
        paused: true,
        buffering: false,
        error: webUnsupportedError(),
      });
    };

    this.webTimer = setInterval(() => {
      if (!this.videoEl || seq !== this.loadSeq) return;
      const v = this.videoEl;
      const pos = Number.isFinite(v.currentTime) ? v.currentTime : 0;
      const dur = Number.isFinite(v.duration) && v.duration !== Infinity ? v.duration : 0;
      const level = this.hls?.levels?.[this.hls.currentLevel];
      const width = v.videoWidth || level?.width || 0;
      const height = v.videoHeight || level?.height || 0;
      const playingReady = !v.paused && v.readyState >= 3 && (pos > 0 || width > 0);
      if (playingReady) {
        this.clearLoadWatchdog();
        this.loadTimedOut = false;
      }

      this.emit({
        timePos: pos,
        duration: dur,
        paused: v.paused,
        ...(playingReady ? { buffering: false } : {}),
        volume: Math.round(v.volume * 100),
        muted: v.muted,
        speed: v.playbackRate,
        stats: {
          engine: 'hls-web',
          width,
          height,
          fps: level?.frameRate || 0,
          videoCodec: level?.videoCodec || 'HTML5/HLS',
          audioCodec: level?.audioCodec || 'AAC',
          videoBitrateKbps: level?.bitrate ? Math.round(level.bitrate / 1000) : 0,
          cacheDurationSec: v.buffered.length > 0 ? Math.max(0, v.buffered.end(v.buffered.length - 1) - v.currentTime) : 0,
          cacheUsedMb: 0,
          hwdecCurrent: 'Tarayıcı GPU',
        },
      });
    }, 500);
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
    this.lastLocalPauseAt = Date.now();
    this.emit({ paused });
    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('pause', paused ? 'yes' : 'no').catch(() => {});
    } else if (this.videoEl) {
      if (paused) this.videoEl.pause();
      else await this.videoEl.play().catch(() => {});
    }
  }

  public async seekRelative(deltaSec: number): Promise<void> {
    const base = this.engineType === 'libmpv' ? this.lastTimePos : (this.videoEl?.currentTime ?? this.lastTimePos);
    const optimistic = Math.max(
      0,
      this.lastDuration > 0 ? Math.min(this.lastDuration, base + deltaSec) : base + deltaSec,
    );
    this.lastTimePos = optimistic;
    this.lastLocalSeekAt = Date.now();
    this.emit({ timePos: optimistic });

    if (this.engineType === 'libmpv') {
      await api.mpvCommand(['seek', String(deltaSec), 'relative+keyframes']).catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.currentTime = optimistic;
    }
  }

  public async seekAbsolute(targetSec: number): Promise<void> {
    const safe = Math.max(0, targetSec);
    this.lastTimePos = safe;
    this.lastLocalSeekAt = Date.now();
    this.emit({ timePos: safe });

    if (this.engineType === 'libmpv') {
      await api.mpvCommand(['seek', String(safe), 'absolute+keyframes']).catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.currentTime = safe;
    }
  }

  private flushPendingVolume(): void {
    if (this.volumeFlushing) return;
    const next = this.pendingVolume;
    if (next === null) return;
    this.pendingVolume = null;
    this.volumeFlushing = true;
    void api
      .mpvSetProperty('volume', String(next))
      .catch(() => {})
      .finally(() => {
        this.volumeFlushing = false;
        if (this.pendingVolume !== null) {
          this.flushPendingVolume();
        }
      });
  }

  public async setVolume(vol: number): Promise<void> {
    const clamped = Math.min(130, Math.max(0, Math.round(vol)));
    this.volume = clamped;
    this.audioSeeded = true;
    this.lastLocalVolumeAt = Date.now();
    this.emit({ volume: clamped });

    if (this.engineType === 'libmpv') {
      this.pendingVolume = clamped;
      this.flushPendingVolume();
    } else if (this.videoEl) {
      this.videoEl.volume = Math.min(1, clamped / 100);
    }
  }

  public async setMuted(muted: boolean): Promise<void> {
    this.muted = muted;
    this.audioSeeded = true;
    this.lastLocalMuteAt = Date.now();
    this.emit({ muted });

    if (this.engineType === 'libmpv') {
      await api.mpvSetProperty('mute', muted ? 'yes' : 'no').catch(() => {});
    } else if (this.videoEl) {
      this.videoEl.muted = muted;
    }
    if (isTauriRuntime()) {
      void api.setAppAudioMuted(muted).catch(() => {});
    }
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
      this.lastLocalTrackAt = Date.now();
      this.lastTracks = this.lastTracks.map((t) =>
        t.type === 'audio' ? { ...t, selected: t.id === trackId } : t,
      );
      this.emit({ tracks: this.lastTracks });
      await api.mpvSetProperty('aid', String(trackId)).catch(() => {});
    } else if (this.hls) {
      this.hls.audioTrack = trackId - 1;
      this.updateWebTracks();
    }
  }

  public async selectSubtitleTrack(trackId: number | 'no'): Promise<void> {
    if (this.engineType === 'libmpv') {
      this.lastLocalTrackAt = Date.now();
      this.lastTracks = this.lastTracks.map((t) =>
        t.type === 'sub' ? { ...t, selected: trackId !== 'no' && t.id === trackId } : t,
      );
      this.emit({ tracks: this.lastTracks });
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
    this.loadSeq += 1;
    this.loadTimedOut = false;
    this.initialRetryCount = 0;
    this.initialRetryPending = false;
    this.lastMpvLoadReq = null;
    this.clearLoadWatchdog();
    this.stopMpvPolling();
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
      this.videoEl.onplaying = null;
      this.videoEl.oncanplay = null;
      this.videoEl.onpause = null;
      this.videoEl.onwaiting = null;
      this.videoEl.onerror = null;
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

function tracksEqual(a: MediaTrack[], b: MediaTrack[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (
      a[i].id !== b[i].id ||
      a[i].type !== b[i].type ||
      a[i].selected !== b[i].selected ||
      a[i].title !== b[i].title ||
      a[i].lang !== b[i].lang ||
      a[i].codec !== b[i].codec
    ) {
      return false;
    }
  }
  return true;
}

export const playerEngine = new FluxPlayerEngine();
