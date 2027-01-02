import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useShallow } from 'zustand/react/shallow';
import {
  Activity,
  ArrowLeft,
  CalendarClock,
  ChevronRight,
  Circle,
  Clock,
  FastForward,
  Gauge,
  History,
  ListVideo,
  Maximize,
  Minimize,
  Pause,
  PictureInPicture2,
  Play,
  Radio,
  RefreshCw,
  RotateCcw,
  RotateCw,
  Search,
  Settings2,
  SkipForward,
  Square,
  Subtitles,
  Tv2,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react';
import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
import { getCurrentWindow, LogicalSize } from '@tauri-apps/api/window';
import { useAppStore } from '@/store/useAppStore';
import { playerEngine } from '@/player/engine';
import { api, isTauriRuntime } from '@/services/api';
import { syncSystemAudioMute, useSystemAudioMute } from '@/hooks/useSystemAudioMute';
import {
  computeEpgProgress,
  formatClock,
  formatClockWithSeconds,
  formatDayLabel,
  formatDuration,
} from '@/utils/format';
import type { EpgProgram } from '@/types/iptv';

export const VideoPlayerOverlay: React.FC = () => {
  const {
    activeMedia,
    channels,
    player,
    isPlayerOpen,
    isFullscreen,
    setIsFullscreen,
    isMiniPlayer,
    setIsMiniPlayer,
    isRecording,
    recordingStartedAt,
    startRecording,
    stopRecording,
    showEpgDrawerInPlayer,
    setShowEpgDrawerInPlayer,
    channelEpg,
    closePlayer,
    setPlayerVolume,
    setPlayerMuted,
    playLiveChannel,
    playPreviousChannel,
    zapChannel,
    retryActiveMedia,
    playCatchupProgram,
    playTimeshiftAtClock,
    startOverCurrentProgram,
    returnToLive,
    playEpisode,
    showToast,
  } = useAppStore(
    useShallow((s) => ({
      activeMedia: s.activeMedia,
      channels: s.channels,
      player: s.player,
      isPlayerOpen: s.isPlayerOpen,
      isFullscreen: s.isFullscreen,
      setIsFullscreen: s.setIsFullscreen,
      isMiniPlayer: s.isMiniPlayer,
      setIsMiniPlayer: s.setIsMiniPlayer,
      isRecording: s.isRecording,
      recordingStartedAt: s.recordingStartedAt,
      startRecording: s.startRecording,
      stopRecording: s.stopRecording,
      showEpgDrawerInPlayer: s.showEpgDrawerInPlayer,
      setShowEpgDrawerInPlayer: s.setShowEpgDrawerInPlayer,
      channelEpg: s.channelEpg,
      closePlayer: s.closePlayer,
      setPlayerVolume: s.setPlayerVolume,
      setPlayerMuted: s.setPlayerMuted,
      playLiveChannel: s.playLiveChannel,
      playPreviousChannel: s.playPreviousChannel,
      zapChannel: s.zapChannel,
      retryActiveMedia: s.retryActiveMedia,
      playCatchupProgram: s.playCatchupProgram,
      playTimeshiftAtClock: s.playTimeshiftAtClock,
      startOverCurrentProgram: s.startOverCurrentProgram,
      returnToLive: s.returnToLive,
      playEpisode: s.playEpisode,
      showToast: s.showToast,
    })),
  );

  const { systemMuted, noteLocalMuteChange } = useSystemAudioMute(isPlayerOpen);
  const systemMuteBaselineRef = useRef<boolean | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const hudTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const numTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const prevWinSizeRef = useRef<{ w: number; h: number } | null>(null);

  const [hudVisible, setHudVisible] = useState(true);
  const hudVisibleRef = useRef(true);
  const lastHudBumpRef = useRef(0);
  const lastMousePosRef = useRef<{ x: number; y: number } | null>(null);
  const hoverTooltipRef = useRef<HTMLDivElement | null>(null);
  const hoverLineRef = useRef<HTMLDivElement | null>(null);
  const scrubAnchorNowRef = useRef<number | null>(null);
  const [showTracksMenu, setShowTracksMenu] = useState(false);
  const [showVideoMenu, setShowVideoMenu] = useState(false);
  const [showClockPicker, setShowClockPicker] = useState(false);
  const [showChannelDrawer, setShowChannelDrawer] = useState(false);
  const [drawerSearch, setDrawerSearch] = useState('');
  const [showStats, setShowStats] = useState(false);
  const [isScrubbing, setIsScrubbing] = useState(false);
  const [scrubValue, setScrubValue] = useState(0);
  const [nowTs, setNowTs] = useState(() => Math.floor(Date.now() / 1000));
  const [bufferingSince, setBufferingSince] = useState<number | null>(null);
  const [showMidBufferingCard, setShowMidBufferingCard] = useState(false);

  // Number-key direct channel jump OSD (e.g. typing "12")
  const [channelDigits, setChannelDigits] = useState('');

  // Auto-retry on live stream drop
  const [retryCount, setRetryCount] = useState(0);
  const [retryCountdown, setRetryCountdown] = useState<number | null>(null);

  // Netflix-style Next Episode countdown
  const [nextEpDismissed, setNextEpDismissed] = useState(false);
  const [nextEpCountdown, setNextEpCountdown] = useState<number | null>(null);

  // Clock picker state
  const [pickerDayOffset, setPickerDayOffset] = useState(0);
  const [pickerTime, setPickerTime] = useState(() => {
    const d = new Date(Date.now() - 15 * 60000);
    return `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  });

  const needsLiveClock =
    isPlayerOpen &&
    (activeMedia?.mode === 'live' ||
      activeMedia?.mode === 'catchup' ||
      isRecording ||
      (player.buffering && !player.error));

  useEffect(() => {
    if (!needsLiveClock) return;
    setNowTs(Math.floor(Date.now() / 1000));
    const t = setInterval(() => setNowTs(Math.floor(Date.now() / 1000)), 1000);
    return () => clearInterval(t);
  }, [needsLiveClock]);

  useEffect(() => {
    if (isPlayerOpen && player.buffering && !player.error) {
      setBufferingSince((prev) => prev ?? Date.now());
      return;
    }
    setBufferingSince(null);
  }, [isPlayerOpen, player.buffering, player.error, activeMedia?.streamUrl]);

  const playbackAlreadyStartedForDelay = player.stats.width > 0 && player.timePos > 1;
  useEffect(() => {
    if (!isPlayerOpen || !player.buffering || player.error) {
      setShowMidBufferingCard(false);
      return;
    }
    if (!playbackAlreadyStartedForDelay) {
      setShowMidBufferingCard(true);
      return;
    }
    const t = setTimeout(() => setShowMidBufferingCard(true), 450);
    return () => clearTimeout(t);
  }, [isPlayerOpen, player.buffering, player.error, playbackAlreadyStartedForDelay]);

  // Preview mute stays in the preview. Opening the player starts with its own sound.
  useEffect(() => {
    if (!isPlayerOpen) {
      systemMuteBaselineRef.current = null;
      return;
    }
    noteLocalMuteChange();
    void setPlayerMuted(false).then(() => syncSystemAudioMute(false));
  }, [isPlayerOpen, noteLocalMuteChange, setPlayerMuted]);

  // The taskbar speaker badge mutes the process stream. Mirror only later badge changes.
  useEffect(() => {
    if (!isPlayerOpen || systemMuted === null) return;
    if (systemMuteBaselineRef.current === null) {
      systemMuteBaselineRef.current = systemMuted;
      return;
    }
    if (systemMuteBaselineRef.current === systemMuted) return;
    systemMuteBaselineRef.current = systemMuted;
    void setPlayerMuted(systemMuted);
  }, [isPlayerOpen, systemMuted, setPlayerMuted]);

  const setVideoRef = useCallback((el: HTMLVideoElement | null) => {
    videoRef.current = el;
    playerEngine.attachVideoElement(el);
  }, []);

  // Reset per-media states on stream change
  useEffect(() => {
    setRetryCount(0);
    setRetryCountdown(null);
    setNextEpDismissed(false);
    setNextEpCountdown(null);
  }, [activeMedia?.streamUrl]);

  // Automatic 3-second retry on live stream drop (up to 3 attempts), skipping permanent codec/engine errors
  useEffect(() => {
    const permanentEngineError = Boolean(
      player.error &&
        /libmpv|desteklenmiyor|oynatamadı/i.test(player.error),
    );
    if (
      !isPlayerOpen ||
      !player.error ||
      permanentEngineError ||
      activeMedia?.mode !== 'live' ||
      retryCount >= 3
    ) {
      setRetryCountdown(null);
      return;
    }
    setRetryCountdown(3);
    const interval = setInterval(() => {
      setRetryCountdown((prev) => {
        if (prev === null) return null;
        if (prev <= 1) {
          clearInterval(interval);
          setRetryCount((c) => c + 1);
          void retryActiveMedia();
          return null;
        }
        return prev - 1;
      });
    }, 1000);
    return () => clearInterval(interval);
  }, [player.error, isPlayerOpen, activeMedia?.mode, retryCount]);

  // Netflix-style Next Episode 10s countdown when remaining <= 20s
  useEffect(() => {
    if (
      !isPlayerOpen ||
      activeMedia?.mode !== 'episode' ||
      !activeMedia.nextEpisode ||
      !activeMedia.series ||
      nextEpDismissed ||
      player.duration < 60 ||
      player.paused
    ) {
      setNextEpCountdown(null);
      return;
    }
    const remaining = player.duration - player.timePos;
    if (remaining <= 20 && remaining > 0) {
      const secs = Math.max(1, Math.min(10, Math.ceil(remaining)));
      setNextEpCountdown(secs);
      if (remaining <= 1.2) {
        void playEpisode(activeMedia.series, activeMedia.nextEpisode, null, 0);
      }
    } else {
      setNextEpCountdown(null);
    }
  }, [
    isPlayerOpen,
    activeMedia,
    player.timePos,
    player.duration,
    player.paused,
    nextEpDismissed,
  ]);

  const hasTimeshift = Boolean(
    activeMedia?.channel &&
      (activeMedia.channel.tvArchive ||
        activeMedia.channel.catchupDays > 0 ||
        activeMedia.channel.catchupType),
  );
  const isLiveMode = activeMedia?.mode === 'live';
  const isTimeshiftReplay = activeMedia?.mode === 'catchup';
  const isVodOrEpisode = activeMedia?.mode === 'vod' || activeMedia?.mode === 'episode';
  const bufferingTitle =
    activeMedia?.mode === 'vod'
      ? 'Film yükleniyor'
      : activeMedia?.mode === 'episode'
        ? 'Bölüm yükleniyor'
        : activeMedia?.mode === 'catchup'
          ? 'Kayıt yükleniyor'
          : 'Yayın yükleniyor';

  const currentLiveProgram = useMemo(() => {
    if (!activeMedia?.channel) return null;
    return (
      channelEpg.find((p) => p.startTs <= nowTs && p.endTs > nowTs) ??
      activeMedia.channel.currentProgram ??
      null
    );
  }, [activeMedia, channelEpg, nowTs]);

  const currentWatchClockTs = useMemo(() => {
    if (isTimeshiftReplay && activeMedia?.catchupResolved) {
      return activeMedia.catchupResolved.startTs + Math.floor(player.timePos);
    }
    return nowTs;
  }, [isTimeshiftReplay, activeMedia, player.timePos, nowTs]);

  const filteredDrawerChannels = useMemo(() => {
    if (!showChannelDrawer) return [];
    const q = drawerSearch.trim().toLowerCase();
    const list = q
      ? channels.filter((c) => c.name.toLowerCase().includes(q) || String(c.num).includes(q))
      : channels;
    return list.slice(0, 150);
  }, [showChannelDrawer, channels, drawerSearch]);

  const hudHoldRef = useRef(false);
  hudHoldRef.current =
    showTracksMenu ||
    showVideoMenu ||
    showClockPicker ||
    showEpgDrawerInPlayer ||
    showChannelDrawer ||
    isScrubbing ||
    player.paused;

  const bumpHud = (force = false) => {
    const now = Date.now();
    if (!hudVisibleRef.current) {
      hudVisibleRef.current = true;
      setHudVisible(true);
    } else if (!force && now - lastHudBumpRef.current < 250) {
      return;
    }
    lastHudBumpRef.current = now;
    if (hudTimerRef.current) clearTimeout(hudTimerRef.current);
    hudTimerRef.current = setTimeout(() => {
      if (!hudHoldRef.current) {
        hudVisibleRef.current = false;
        setHudVisible(false);
      }
    }, 3200);
  };

  useEffect(() => {
    if (!isPlayerOpen) return;
    bumpHud(true);
    return () => {
      if (hudTimerRef.current) clearTimeout(hudTimerRef.current);
    };
  }, [
    isPlayerOpen,
    player.paused,
    isScrubbing,
    showTracksMenu,
    showVideoMenu,
    showClockPicker,
    showEpgDrawerInPlayer,
    showChannelDrawer,
  ]);

  // Lift subtitles cleanly above the bottom player bar while HUD is visible,
  // and return them to the cinema bottom margin when HUD and mouse auto-hide.
  useEffect(() => {
    if (!isPlayerOpen || player.engine !== 'libmpv' || !isTauriRuntime()) return;
    const subPos = isMiniPlayer && hudVisible ? '70' : hudVisible ? '80' : '95';
    void api.mpvSetProperty('sub-pos', subPos).catch(() => {});
  }, [
    isPlayerOpen,
    hudVisible,
    isMiniPlayer,
    player.engine,
    player.stats.width > 0,
    activeMedia?.streamUrl,
  ]);

  useEffect(() => {
    const hideCursor = isPlayerOpen && !hudVisible;
    document.documentElement.classList.toggle('player-cursor-hidden', hideCursor);
    document.body.classList.toggle('player-cursor-hidden', hideCursor);
    if (isTauriRuntime()) {
      void getCurrentWindow().setCursorVisible(!hideCursor).catch(() => {});
    }
    const restoreOnBlur = () => {
      document.documentElement.classList.remove('player-cursor-hidden');
      document.body.classList.remove('player-cursor-hidden');
      if (isTauriRuntime()) {
        void getCurrentWindow().setCursorVisible(true).catch(() => {});
      }
    };
    window.addEventListener('blur', restoreOnBlur);
    return () => {
      window.removeEventListener('blur', restoreOnBlur);
      document.documentElement.classList.remove('player-cursor-hidden');
      document.body.classList.remove('player-cursor-hidden');
      if (isTauriRuntime()) {
        void getCurrentWindow().setCursorVisible(true).catch(() => {});
      }
    };
  }, [isPlayerOpen, hudVisible]);

  const jumpByClockDelta = async (deltaSec: number) => {
    if (!activeMedia?.channel || !hasTimeshift) return;
    await playTimeshiftAtClock(activeMedia.channel, currentWatchClockTs + deltaSec);
  };

  const restoreNormalWindow = async (win: ReturnType<typeof getCurrentWindow>) => {
    await win.setAlwaysOnTop(false);
    await win.setMinSize(new LogicalSize(1280, 760));
    const prev = prevWinSizeRef.current ?? { w: 1440, h: 860 };
    await win.setSize(new LogicalSize(Math.max(1280, prev.w), Math.max(760, prev.h)));
  };

  const toggleMiniPlayer = async () => {
    if (!isTauriRuntime()) return;
    try {
      const win = getCurrentWindow();
      if (!isMiniPlayer) {
        if (isFullscreen) {
          await win.setFullscreen(false);
          setIsFullscreen(false);
        }
        const [sz, scale] = await Promise.all([win.innerSize(), win.scaleFactor()]);
        prevWinSizeRef.current = { w: sz.width / scale, h: sz.height / scale };
        // Normal kullanımda pencere 1280x760 altına inemez; mini oynatıcı bundan küçük.
        await win.setMinSize(new LogicalSize(320, 180));
        await win.setAlwaysOnTop(true);
        await win.setSize(new LogicalSize(480, 270));
        setIsMiniPlayer(true);
        setShowChannelDrawer(false);
        setShowEpgDrawerInPlayer(false);
      } else {
        await restoreNormalWindow(win);
        setIsMiniPlayer(false);
      }
    } catch {
      showToast('Mini oynatıcı modu değiştirilemedi.', 'error');
    }
  };

  const handleClose = async () => {
    document.documentElement.classList.remove('player-cursor-hidden');
    document.body.classList.remove('player-cursor-hidden');
    if (isTauriRuntime()) {
      try {
        const win = getCurrentWindow();
        await win.setCursorVisible(true).catch(() => {});
        const currentlyFullscreen = isFullscreen || (await win.isFullscreen());
        if (currentlyFullscreen) {
          await win.setFullscreen(false);
        }
        setIsFullscreen(false);
        if (isMiniPlayer) {
          await restoreNormalWindow(win);
        }
      } catch {
        // Ignore
      }
    } else if (document.fullscreenElement) {
      await document.exitFullscreen().catch(() => {});
      setIsFullscreen(false);
    }
    await closePlayer();
  };

  // Keyboard shortcuts: Zapping, Number jump, Previous channel, DVR, PiP
  const keyDownHandlerRef = useRef<(e: KeyboardEvent) => void>(() => {});
  keyDownHandlerRef.current = (e: KeyboardEvent) => {
    if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
    bumpHud();

    // Number-key direct channel jump (0-9) when watching Live TV
    if (activeMedia?.channel && /^[0-9]$/.test(e.key)) {
      e.preventDefault();
      const nextDigits = (channelDigits + e.key).slice(0, 4);
      setChannelDigits(nextDigits);
      if (numTimerRef.current) clearTimeout(numTimerRef.current);
      numTimerRef.current = setTimeout(() => {
        const targetNum = Number(nextDigits);
        setChannelDigits('');
        const found = channels.find((c) => c.num === targetNum);
        if (found) {
          void playLiveChannel(found);
        } else {
          showToast(`Kanal #${targetNum} bulunamadı.`, 'info');
        }
      }, 1200);
      return;
    }

    switch (e.key) {
      case ' ':
      case 'k':
        e.preventDefault();
        void playerEngine.setPaused(!player.paused);
        break;
      case 'PageUp':
        if (activeMedia?.channel) {
          e.preventDefault();
          void zapChannel(1);
        }
        break;
      case 'PageDown':
        if (activeMedia?.channel) {
          e.preventDefault();
          void zapChannel(-1);
        }
        break;
      case 'Backspace':
        if (activeMedia?.channel) {
          e.preventDefault();
          void playPreviousChannel();
        }
        break;
      case 'c':
      case 'C':
        if (activeMedia?.channel) {
          setShowChannelDrawer((v) => !v);
          setShowEpgDrawerInPlayer(false);
        }
        break;
      case 'ArrowLeft':
        e.preventDefault();
        if (isVodOrEpisode) {
          void playerEngine.seekRelative(e.shiftKey ? -60 : -10);
        } else if (hasTimeshift) {
          void jumpByClockDelta(e.shiftKey ? -60 : -10);
        }
        break;
      case 'ArrowRight':
        e.preventDefault();
        if (isVodOrEpisode) {
          void playerEngine.seekRelative(e.shiftKey ? 60 : 10);
        } else if (hasTimeshift && isTimeshiftReplay) {
          void jumpByClockDelta(e.shiftKey ? 60 : 10);
        }
        break;
      case 'ArrowUp':
        e.preventDefault();
        void setPlayerVolume(player.volume + 5);
        break;
      case 'ArrowDown':
        e.preventDefault();
        void setPlayerVolume(player.volume - 5);
        break;
      case 'm':
      case 'M':
        noteLocalMuteChange();
        void setPlayerMuted(!player.muted);
        break;
      case 'f':
      case 'F':
        void toggleFullscreen();
        break;
      case 'l':
      case 'L':
        if (activeMedia?.channel && isTimeshiftReplay) void returnToLive();
        break;
      case 'e':
      case 'E':
        if (activeMedia?.channel && (hasTimeshift || channelEpg.length > 0)) {
          setShowEpgDrawerInPlayer(!showEpgDrawerInPlayer);
          setShowChannelDrawer(false);
        }
        break;
      case 'i':
      case 'I': {
        const next = !showStats;
        setShowStats(next);
        if (next) void playerEngine.refreshDetails();
        break;
      }
      case 'Escape':
        if (showTracksMenu) setShowTracksMenu(false);
        else if (showVideoMenu) setShowVideoMenu(false);
        else if (showClockPicker) setShowClockPicker(false);
        else if (showChannelDrawer) setShowChannelDrawer(false);
        else if (showEpgDrawerInPlayer) setShowEpgDrawerInPlayer(false);
        else if (isFullscreen) {
          void toggleFullscreen();
        } else if (isTauriRuntime()) {
          void getCurrentWindow()
            .isFullscreen()
            .then((fs) => {
              if (fs) return getCurrentWindow().setFullscreen(false).then(() => setIsFullscreen(false));
            })
            .catch(() => {});
        }
        break;
    }
  };

  useEffect(() => {
    if (!isPlayerOpen) return;
    const listener = (e: KeyboardEvent) => keyDownHandlerRef.current(e);
    window.addEventListener('keydown', listener);
    return () => window.removeEventListener('keydown', listener);
  }, [isPlayerOpen]);

  const toggleFullscreen = async () => {
    try {
      if (isTauriRuntime()) {
        const win = getCurrentWindow();
        const cur = await win.isFullscreen();
        await win.setFullscreen(!cur);
        setIsFullscreen(!cur);
      } else {
        if (!document.fullscreenElement) {
          await document.documentElement.requestFullscreen();
          setIsFullscreen(true);
        } else {
          await document.exitFullscreen();
          setIsFullscreen(false);
        }
      }
    } catch {
      // Ignore
    }
  };

  const handleLoadExternalSub = async () => {
    if (!isTauriRuntime()) {
      showToast('Harici altyazı yükleme masaüstü uygulamasında aktiftir.', 'info');
      return;
    }
    try {
      const selected = await openFileDialog({
        multiple: false,
        filters: [{ name: 'Altyazı Dosyaları', extensions: ['srt', 'vtt', 'ass', 'ssa', 'sub'] }],
      });
      if (typeof selected === 'string') {
        await playerEngine.addExternalSubtitle(selected);
        showToast('Harici altyazı eklendi.', 'success');
      }
    } catch {
      showToast('Altyazı dosyası eklenemedi.', 'error');
    }
  };

  const handleClockPickerSubmit = async () => {
    if (!activeMedia?.channel || !hasTimeshift) return;
    const [hh, mm] = pickerTime.split(':').map(Number);
    if (!Number.isFinite(hh) || !Number.isFinite(mm)) return;
    const d = new Date();
    d.setDate(d.getDate() + pickerDayOffset);
    d.setHours(hh, mm, 0, 0);
    const targetTs = Math.floor(d.getTime() / 1000);
    if (targetTs > nowTs) {
      showToast('Gelecek bir saate sarılamaz. Lütfen şimdiki saatten önceki bir zaman seçin.', 'error');
      return;
    }
    setShowClockPicker(false);
    await playTimeshiftAtClock(activeMedia.channel, targetTs);
  };

  const timeline = useMemo(() => {
    if (!activeMedia) return null;

    if (isVodOrEpisode) {
      const max = Math.max(player.duration, player.timePos, 1);
      const current = isScrubbing ? scrubValue : player.timePos;
      return {
        kind: 'media' as const,
        min: 0,
        max,
        current,
        leftText: formatDuration(current),
        centerText: '',
        rightText: player.duration > 0 ? formatDuration(player.duration) : '--:--',
      };
    }

    if (hasTimeshift) {
      const effectiveNow = isScrubbing && scrubAnchorNowRef.current !== null ? scrubAnchorNowRef.current : nowTs;
      if (isTimeshiftReplay && activeMedia.catchupProgram) {
        const min = activeMedia.catchupProgram.startTs;
        const max = Math.min(activeMedia.catchupProgram.endTs, effectiveNow);
        const current = isScrubbing
          ? scrubValue
          : Math.min(max, Math.max(min, currentWatchClockTs));
        return {
          kind: 'clock' as const,
          min,
          max: Math.max(max, min + 60),
          current,
          leftText: formatClock(min),
          centerText: isScrubbing
            ? `Seçilen Saat: ${formatClock(current)} • ${activeMedia.catchupProgram.title}`
            : `${formatClockWithSeconds(current)} • ${activeMedia.catchupProgram.title}`,
          rightText: formatClock(max),
        };
      }

      const defaultStart = effectiveNow - 3 * 3600;
      const min = isTimeshiftReplay
        ? Math.min(defaultStart, currentWatchClockTs - 1800)
        : defaultStart;
      const max = effectiveNow;
      const current = isScrubbing ? scrubValue : Math.min(max, Math.max(min, currentWatchClockTs));
      return {
        kind: 'clock' as const,
        min,
        max,
        current,
        leftText: `${formatDayLabel(min)} ${formatClock(min)}`,
        centerText: isScrubbing
          ? `Seçilen Saat: ${formatClock(current)}`
          : isTimeshiftReplay
            ? `İzlenen Saat: ${formatClockWithSeconds(current)}`
            : `Canlı Saat: ${formatClockWithSeconds(effectiveNow)}`,
        rightText: `${formatClock(effectiveNow)} CANLI`,
      };
    }

    return null;
  }, [
    activeMedia,
    isVodOrEpisode,
    hasTimeshift,
    isTimeshiftReplay,
    player.duration,
    player.timePos,
    isScrubbing,
    scrubValue,
    currentWatchClockTs,
    nowTs,
  ]);

  const handleTimelineCommit = async (val: number) => {
    scrubAnchorNowRef.current = null;
    setIsScrubbing(false);
    if (!timeline) return;
    if (timeline.kind === 'media') {
      await playerEngine.seekAbsolute(val);
    } else if (activeMedia?.channel && hasTimeshift) {
      await playTimeshiftAtClock(activeMedia.channel, Math.floor(val));
    }
  };

  const groupedEpg = useMemo(() => {
    if (!showEpgDrawerInPlayer) return [];
    const groups: { dayLabel: string; items: EpgProgram[] }[] = [];
    for (const p of channelEpg) {
      const label = formatDayLabel(p.startTs);
      const existing = groups.find((g) => g.dayLabel === label);
      if (existing) existing.items.push(p);
      else groups.push({ dayLabel: label, items: [p] });
    }
    return groups;
  }, [showEpgDrawerInPlayer, channelEpg]);

  const adjacentCatchup = useMemo(() => {
    if (!isTimeshiftReplay || !activeMedia?.catchupProgram || channelEpg.length === 0) {
      return { next: null };
    }
    const idx = channelEpg.findIndex((p) => p.id === activeMedia.catchupProgram?.id);
    if (idx === -1) return { next: null };
    const nextCandidate = idx < channelEpg.length - 1 ? channelEpg[idx + 1] : null;
    const next = nextCandidate && nextCandidate.startTs < nowTs ? nextCandidate : null;
    return { next };
  }, [isTimeshiftReplay, activeMedia, channelEpg, nowTs]);

  const audioTracks = player.tracks.filter((t) => t.type === 'audio');
  const subTracks = player.tracks.filter((t) => t.type === 'sub');

  if (!isPlayerOpen || !activeMedia) return null;

  const isWebEngine = player.engine === 'hls-web';
  const hasVideoFrame = player.stats.width > 0 && !player.error;
  const maxDays = Math.min(7, Math.max(1, activeMedia.channel?.catchupDays || 3));
  const recElapsed = isRecording && recordingStartedAt ? Math.max(0, nowTs - recordingStartedAt) : 0;
  const bufferedSec = Math.max(0, player.stats.cacheDurationSec);
  const bufferingElapsedSec = bufferingSince
    ? Math.max(0, Math.floor((Date.now() - bufferingSince) / 1000))
    : 0;
  const playbackAlreadyStarted = player.stats.width > 0 && player.timePos > 1;
  const bufferingDetail = playbackAlreadyStarted
    ? 'Oynatma durdu, yeni veri bekleniyor'
    : player.stats.width > 0
      ? 'Görüntü geldi, oynatma başlıyor'
      : bufferedSec >= 0.4 || player.stats.videoBitrateKbps > 0
        ? 'Veri geliyor'
        : 'Sunucuya bağlanılıyor';
  const bufferReadyPct = Math.max(8, Math.min(100, Math.round((bufferedSec / 4) * 100)));

  return (
    <div
      className={`fixed inset-0 z-50 flex flex-col justify-between overflow-hidden ${
        isWebEngine || !hasVideoFrame ? 'bg-[#05070c]' : 'mpv-transparent-stage'
      } ${!hudVisible ? 'cursor-none' : ''}`}
      onMouseMove={(e) => {
        const prev = lastMousePosRef.current;
        if (prev && Math.abs(e.clientX - prev.x) <= 2 && Math.abs(e.clientY - prev.y) <= 2) {
          return;
        }
        lastMousePosRef.current = { x: e.clientX, y: e.clientY };
        bumpHud(false);
      }}
      onClick={() => {
        if (showTracksMenu) setShowTracksMenu(false);
        if (showVideoMenu) setShowVideoMenu(false);
        if (showClockPicker) setShowClockPicker(false);
        if (showChannelDrawer) setShowChannelDrawer(false);
        if (showEpgDrawerInPlayer) setShowEpgDrawerInPlayer(false);
      }}
      onDoubleClick={() => void toggleFullscreen()}
    >
      <video
        ref={setVideoRef}
        className={`absolute inset-0 h-full w-full object-contain transition-opacity ${
          isWebEngine ? 'opacity-100' : 'opacity-0 pointer-events-none'
        }`}
        playsInline
      />

      {/* Direct Number-Key Channel Jump OSD */}
      {channelDigits && (
        <div className="pointer-events-none absolute right-8 top-24 z-40 rounded-2xl border border-sky-400/50 bg-slate-950/90 px-6 py-3 font-mono text-3xl font-bold tracking-widest text-sky-300 shadow-2xl">
          #{channelDigits}
        </div>
      )}

      {/* Netflix-Style Next Episode Countdown Card */}
      {nextEpCountdown !== null && activeMedia.nextEpisode && activeMedia.series && (
        <div
          className="glass-panel absolute bottom-28 right-6 z-40 w-80 rounded-2xl p-4 shadow-2xl"
          onClick={(e) => e.stopPropagation()}
        >
          <p className="text-[11px] font-bold uppercase tracking-wider text-indigo-300">
            Sonraki Bölüm {nextEpCountdown} sn içinde başlıyor
          </p>
          <p className="mt-1 truncate text-sm font-bold text-white">
            S{String(activeMedia.nextEpisode.seasonNum).padStart(2, '0')}E
            {String(activeMedia.nextEpisode.episodeNum).padStart(2, '0')} —{' '}
            {activeMedia.nextEpisode.title}
          </p>
          <div className="mt-3 flex gap-2">
            <button
              onClick={() =>
                void playEpisode(activeMedia.series!, activeMedia.nextEpisode!, null, 0)
              }
              className="flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-indigo-500 py-2 text-xs font-bold text-white hover:bg-indigo-400"
            >
              <Play className="h-3.5 w-3.5 fill-current" />
              Şimdi Oynat
            </button>
            <button
              onClick={() => setNextEpDismissed(true)}
              className="rounded-xl bg-slate-800 px-3 py-2 text-xs font-semibold text-slate-300 hover:bg-slate-700"
            >
              İptal
            </button>
          </div>
        </div>
      )}

      {/* Buffering / Error Center State with Retry & Auto-Reconnect */}
      {((player.buffering && showMidBufferingCard) || player.error) && (
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center">
          {player.error ? (
            <div
              className="pointer-events-auto max-w-lg rounded-2xl border border-rose-500/40 bg-slate-950/95 p-6 text-center shadow-2xl"
              onClick={(e) => e.stopPropagation()}
            >
              <p className="text-sm font-semibold text-rose-400">Oynatma Hatası</p>
              <p className="mt-2 text-xs leading-relaxed text-slate-300">{player.error}</p>
              {retryCountdown !== null && (
                <p className="mt-2 text-[11px] font-medium text-sky-300">
                  {retryCountdown} saniye içinde otomatik yeniden bağlanılıyor ({retryCount + 1}/3)...
                </p>
              )}
              <div className="mt-4 flex justify-center gap-2">
                <button
                  onClick={() => {
                    setRetryCount(0);
                    void retryActiveMedia();
                  }}
                  className="flex items-center gap-1.5 rounded-lg bg-sky-500 px-4 py-2 text-xs font-bold text-slate-950 hover:bg-sky-400"
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  Tekrar Dene
                </button>
                <button
                  onClick={() => void handleClose()}
                  className="rounded-lg bg-slate-800 px-4 py-2 text-xs font-medium text-white hover:bg-slate-700"
                >
                  Kapat
                </button>
              </div>
            </div>
          ) : (
            <div
              className={`flex flex-col gap-3 rounded-2xl bg-slate-950/95 text-left shadow-2xl ring-1 ring-sky-400/30 ${
                isMiniPlayer ? 'w-56 px-3 py-3' : 'w-72 px-4 py-4'
              }`}
            >
              <div className="flex items-center gap-3">
                <span className="h-5 w-5 shrink-0 animate-spin rounded-full border-2 border-sky-400 border-t-transparent" />
                <div className="min-w-0">
                  <p className="text-sm font-semibold text-sky-200">
                    {playbackAlreadyStarted ? 'Ara bellek doluyor' : bufferingTitle}
                  </p>
                  <p className="text-xs text-slate-300">{bufferingDetail}</p>
                </div>
              </div>
              <div className="h-1.5 overflow-hidden rounded-full bg-slate-800">
                {bufferedSec >= 0.4 ? (
                  <div
                    className="h-full rounded-full bg-sky-400 transition-[width] duration-300"
                    style={{ width: `${bufferReadyPct}%` }}
                  />
                ) : (
                  <div className="loading-bar-indeterminate h-full w-1/3 rounded-full bg-sky-400" />
                )}
              </div>
              <div className="flex items-center justify-between text-[11px] text-slate-400">
                <span>
                  {bufferedSec >= 0.4
                    ? `${bufferedSec < 10 ? bufferedSec.toFixed(1) : Math.round(bufferedSec)} sn yüklendi`
                    : 'Henüz veri yok'}
                </span>
                <span>{bufferingElapsedSec} sn</span>
              </div>
            </div>
          )}
        </div>
      )}

      {/* Technical Stream Info HUD */}
      {showStats && (
        <div
          className="glass-panel pointer-events-auto absolute left-6 top-20 z-30 w-72 rounded-xl p-4 text-xs shadow-2xl"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="mb-2 flex items-center justify-between border-b border-slate-700/60 pb-2">
            <span className="flex items-center gap-1.5 font-semibold text-sky-300">
              <Activity className="h-3.5 w-3.5" /> Yayın Teknik Bilgisi
            </span>
            <button onClick={() => setShowStats(false)} className="text-slate-400 hover:text-white">
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
          <dl className="space-y-1.5 text-slate-300">
            <div className="flex justify-between">
              <dt className="text-slate-400">Motor</dt>
              <dd className="font-mono text-sky-300">
                {player.stats.engine === 'libmpv' ? 'libmpv (Native GPU)' : 'HLS.js (Web)'}
              </dd>
            </div>
            <div className="flex justify-between">
              <dt className="text-slate-400">Çözünürlük</dt>
              <dd className="font-mono">
                {player.stats.width > 0 ? `${player.stats.width}×${player.stats.height}` : '—'}
              </dd>
            </div>
            <div className="flex justify-between">
              <dt className="text-slate-400">FPS</dt>
              <dd className="font-mono">{player.stats.fps || '—'}</dd>
            </div>
            <div className="flex justify-between">
              <dt className="text-slate-400">Video / Ses</dt>
              <dd className="font-mono uppercase">
                {player.stats.videoCodec || '—'} / {player.stats.audioCodec || '—'}
              </dd>
            </div>
            <div className="flex justify-between">
              <dt className="text-slate-400">Bitrate</dt>
              <dd className="font-mono">
                {player.stats.videoBitrateKbps > 0
                  ? `${(player.stats.videoBitrateKbps / 1000).toFixed(2)} Mbps`
                  : '—'}
              </dd>
            </div>
            <div className="flex justify-between">
              <dt className="text-slate-400">Donanım Dekoder</dt>
              <dd className="font-mono text-emerald-400">{player.stats.hwdecCurrent}</dd>
            </div>
          </dl>
        </div>
      )}

      {/* Left Slide-Over Quick Channel Zapping Drawer */}
      {showChannelDrawer && activeMedia.channel && (
        <div
          className="glass-panel absolute bottom-28 left-5 top-20 z-30 flex w-80 flex-col overflow-hidden rounded-2xl shadow-2xl"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="flex items-center justify-between border-b border-slate-700/60 px-4 py-3">
            <span className="flex items-center gap-2 text-xs font-bold text-white">
              <ListVideo className="h-4 w-4 text-sky-400" />
              Hızlı Kanal Geçişi ({channels.length})
            </span>
            <button
              onClick={() => setShowChannelDrawer(false)}
              className="rounded-lg p-1 text-slate-400 hover:bg-slate-800 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
          <div className="border-b border-slate-800 p-2.5">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
              <input
                type="text"
                value={drawerSearch}
                onChange={(e) => setDrawerSearch(e.target.value)}
                placeholder="Kanal adı veya numara..."
                className="w-full rounded-xl border border-slate-700 bg-slate-950 py-1.5 pl-8 pr-3 text-xs text-white outline-none focus:border-sky-500"
              />
            </div>
          </div>
          <div className="flex-1 space-y-1 overflow-y-auto p-2">
            {filteredDrawerChannels.map((ch) => {
              const active = ch.id === activeMedia.channel?.id;
              return (
                <button
                  key={ch.id}
                  onClick={() => void playLiveChannel(ch)}
                  className={`flex w-full items-center gap-2.5 rounded-xl px-2.5 py-2 text-left transition ${
                    active
                      ? 'bg-sky-500/20 text-sky-200 ring-1 ring-sky-500/40'
                      : 'text-slate-300 hover:bg-white/10'
                  }`}
                >
                  <span className="w-6 text-right font-mono text-[10px] text-slate-500">
                    {ch.num}
                  </span>
                  <div className="flex h-7 w-7 shrink-0 items-center justify-center overflow-hidden rounded bg-slate-950">
                    {ch.logo ? (
                      <img src={ch.logo} alt={ch.name} className="h-full w-full object-contain" />
                    ) : (
                      <Tv2 className="h-3.5 w-3.5 text-slate-600" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-xs font-semibold">{ch.name}</p>
                    {ch.currentProgram && (
                      <p className="truncate text-[10px] text-slate-400">
                        {ch.currentProgram.title}
                      </p>
                    )}
                  </div>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {/* Top HUD Bar */}
      <div
        className={`glass-hud-top relative z-20 flex items-center justify-between px-6 py-4 transition-opacity duration-200 ${
          hudVisible ? 'opacity-100' : 'invisible opacity-0 pointer-events-none'
        }`}
      >
        <div className="flex items-center gap-3">
          <button
            onClick={() => void handleClose()}
            className="flex h-10 w-10 items-center justify-center rounded-xl bg-slate-900/75 text-slate-200 ring-1 ring-white/10 transition hover:bg-slate-800 hover:text-white"
            title="Oynatıcıyı Kapat"
          >
            <ArrowLeft className="h-5 w-5" />
          </button>

          {activeMedia.channel && !isMiniPlayer && (
            <button
              onClick={() => {
                setShowChannelDrawer((v) => !v);
                setShowEpgDrawerInPlayer(false);
              }}
              className={`flex h-10 items-center gap-1.5 rounded-xl px-3 text-xs font-semibold ring-1 transition ${
                showChannelDrawer
                  ? 'bg-sky-500 text-slate-950 ring-sky-400'
                  : 'bg-slate-900/75 text-slate-200 ring-white/10 hover:bg-slate-800'
              }`}
              title="Hızlı Kanal Listesi (C) • PageUp/PageDown: Kanal Değiştir • Backspace: Önceki Kanal"
            >
              <ListVideo className="h-4 w-4" />
              Kanallar
            </button>
          )}

          <div>
            <div className="flex items-center gap-2.5">
              {isLiveMode && (
                <span className="inline-flex items-center gap-1.5 rounded-full bg-rose-500/20 px-2.5 py-0.5 text-[11px] font-bold tracking-wide text-rose-400 ring-1 ring-rose-500/40">
                  <span className="h-2 w-2 animate-pulse rounded-full bg-rose-500" />
                  CANLI • {formatClockWithSeconds(nowTs)}
                </span>
              )}
              {isTimeshiftReplay && (
                <span className="inline-flex items-center gap-1.5 rounded-full bg-emerald-500/20 px-2.5 py-0.5 text-[11px] font-bold tracking-wide text-emerald-300 ring-1 ring-emerald-500/40">
                  <History className="h-3 w-3" />
                  TIMESHIFT • {formatClockWithSeconds(currentWatchClockTs)}
                </span>
              )}
              {isVodOrEpisode && (
                <span className="inline-flex items-center gap-1.5 rounded-full bg-indigo-500/20 px-2.5 py-0.5 text-[11px] font-bold tracking-wide text-indigo-300 ring-1 ring-indigo-500/40">
                  {activeMedia.mode === 'vod' ? 'FİLM' : 'DİZİ'}
                </span>
              )}
              {isRecording && (
                <span className="inline-flex items-center gap-1.5 rounded-full bg-red-600/30 px-2.5 py-0.5 font-mono text-[11px] font-bold text-red-300 ring-1 ring-red-500/50">
                  <span className="h-2 w-2 animate-pulse rounded-full bg-red-500" />
                  REC {formatDuration(recElapsed)}
                </span>
              )}

              <h2 className="text-base font-semibold tracking-tight text-white drop-shadow">
                {activeMedia.title}
              </h2>
            </div>
            {!isMiniPlayer && (
              <p className="mt-0.5 text-xs text-slate-300/90">
                {isLiveMode
                  ? currentLiveProgram
                    ? `${currentLiveProgram.title} (${formatClock(currentLiveProgram.startTs)} – ${formatClock(currentLiveProgram.endTs)})`
                    : 'Canlı Yayın'
                  : activeMedia.subtitle || ''}
              </p>
            )}
          </div>
        </div>

        <div className="relative flex items-center gap-2">
          {/* Live DVR Record Button (when using native libmpv) */}
          {activeMedia.channel && player.engine === 'libmpv' && !isMiniPlayer && (
            <button
              onClick={() => void (isRecording ? stopRecording() : startRecording())}
              className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold ring-1 transition ${
                isRecording
                  ? 'bg-red-600 text-white ring-red-400 hover:bg-red-500'
                  : 'bg-slate-900/80 text-rose-300 ring-rose-500/30 hover:bg-rose-500/20'
              }`}
              title={isRecording ? 'Kaydı Durdur' : 'Yayını Bilgisayara Kaydet (.ts)'}
            >
              {isRecording ? (
                <>
                  <Square className="h-3 w-3 fill-current" />
                  Durdur
                </>
              ) : (
                <>
                  <Circle className="h-3 w-3 fill-current text-red-500" />
                  Kaydet
                </>
              )}
            </button>
          )}

          {activeMedia.channel && isTimeshiftReplay && (
            <button
              onClick={() => void returnToLive()}
              className="flex items-center gap-1.5 rounded-xl bg-rose-600 px-3.5 py-2 text-xs font-semibold text-white shadow-lg shadow-rose-900/40 transition hover:bg-rose-500"
            >
              <Radio className="h-3.5 w-3.5" />
              Canlıya Dön
            </button>
          )}

          {activeMedia.channel && hasTimeshift && !isMiniPlayer && (
            <div className="relative">
              <button
                onClick={() => {
                  setShowClockPicker((v) => !v);
                  setShowEpgDrawerInPlayer(false);
                }}
                className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-semibold ring-1 transition ${
                  showClockPicker
                    ? 'bg-emerald-500 text-slate-950 ring-emerald-400'
                    : 'bg-slate-900/80 text-emerald-300 ring-emerald-500/35 hover:bg-emerald-500/20'
                }`}
              >
                <Clock className="h-3.5 w-3.5" />
                Saat Seç
              </button>

              {showClockPicker && (
                <div
                  className="glass-panel absolute right-0 top-12 z-40 w-80 rounded-2xl p-4 text-xs shadow-2xl"
                  onClick={(e) => e.stopPropagation()}
                >
                  <div className="mb-3 flex items-center justify-between">
                    <span className="font-bold text-emerald-300">Saat Bazlı Geri Sar</span>
                    <button
                      onClick={() => setShowClockPicker(false)}
                      className="text-slate-400 hover:text-white"
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>

                  <div className="mb-3 grid grid-cols-5 gap-1.5">
                    {[
                      { label: '-5dk', sec: -300 },
                      { label: '-15dk', sec: -900 },
                      { label: '-30dk', sec: -1800 },
                      { label: '-1sa', sec: -3600 },
                      { label: '-2sa', sec: -7200 },
                    ].map((q) => (
                      <button
                        key={q.label}
                        onClick={() => {
                          setShowClockPicker(false);
                          void jumpByClockDelta(q.sec);
                        }}
                        className="rounded-lg bg-white/10 py-1.5 font-mono text-[11px] font-semibold text-slate-200 hover:bg-emerald-500/25 hover:text-emerald-200"
                      >
                        {q.label}
                      </button>
                    ))}
                  </div>

                  <div className="space-y-2.5 border-t border-slate-700/60 pt-3">
                    <div>
                      <label className="mb-1 block text-[11px] text-slate-400">Gün</label>
                      <select
                        value={pickerDayOffset}
                        onChange={(e) => setPickerDayOffset(Number(e.target.value))}
                        className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 text-xs text-white outline-none focus:border-emerald-500"
                      >
                        {Array.from({ length: maxDays }, (_, idx) => {
                          const offset = -idx;
                          const label =
                            idx === 0 ? 'Bugün' : idx === 1 ? 'Dün' : `${idx} Gün Önce`;
                          return (
                            <option key={offset} value={offset}>
                              {label}
                            </option>
                          );
                        })}
                      </select>
                    </div>
                    <div>
                      <label className="mb-1 block text-[11px] text-slate-400">Saat (SS:DD)</label>
                      <input
                        type="time"
                        value={pickerTime}
                        onChange={(e) => setPickerTime(e.target.value)}
                        className="w-full rounded-xl border border-slate-700 bg-slate-950 px-3 py-2 font-mono text-xs text-white outline-none focus:border-emerald-500"
                      />
                    </div>
                    <button
                      onClick={() => void handleClockPickerSubmit()}
                      className="w-full rounded-xl bg-emerald-500 py-2 text-xs font-bold text-slate-950 transition hover:bg-emerald-400"
                    >
                      Bu Saatten Oynat
                    </button>
                  </div>
                </div>
              )}
            </div>
          )}

          {activeMedia.channel && hasTimeshift && isLiveMode && currentLiveProgram && !isMiniPlayer && (
            <button
              onClick={() => void startOverCurrentProgram()}
              className="flex items-center gap-1.5 rounded-xl bg-slate-900/80 px-3 py-2 text-xs font-medium text-sky-300 ring-1 ring-sky-400/30 transition hover:bg-sky-500/20"
            >
              <RotateCcw className="h-3.5 w-3.5" />
              Baştan İzle
            </button>
          )}

          {activeMedia.channel && (hasTimeshift || channelEpg.length > 0) && !isMiniPlayer && (
            <button
              onClick={() => {
                setShowClockPicker(false);
                setShowChannelDrawer(false);
                setShowEpgDrawerInPlayer(!showEpgDrawerInPlayer);
              }}
              className={`flex items-center gap-1.5 rounded-xl px-3 py-2 text-xs font-medium ring-1 transition ${
                showEpgDrawerInPlayer
                  ? 'bg-sky-500 text-slate-950 ring-sky-400'
                  : 'bg-slate-900/80 text-slate-200 ring-white/10 hover:bg-slate-800'
              }`}
            >
              <CalendarClock className="h-3.5 w-3.5" />
              {hasTimeshift ? 'Geçmiş Yayınlar (EPG)' : 'Program Rehberi'}
            </button>
          )}

          {/* Mini Player / PiP Always-on-Top */}
          <button
            onClick={() => void toggleMiniPlayer()}
            className={`flex h-9 w-9 items-center justify-center rounded-xl ring-1 transition ${
              isMiniPlayer
                ? 'bg-sky-500 text-slate-950 ring-sky-400'
                : 'bg-slate-900/75 text-slate-300 ring-white/10 hover:bg-slate-800 hover:text-white'
            }`}
            title={isMiniPlayer ? 'Normal Pencereye Dön' : 'Mini Oynatıcı (Her Zaman Üstte)'}
          >
            <PictureInPicture2 className="h-4 w-4" />
          </button>

          {!isMiniPlayer && (
            <button
              onClick={() => {
                const next = !showStats;
                setShowStats(next);
                if (next) void playerEngine.refreshDetails();
              }}
              className={`flex h-9 w-9 items-center justify-center rounded-xl ring-1 transition ${
                showStats
                  ? 'bg-sky-500/25 text-sky-300 ring-sky-400/50'
                  : 'bg-slate-900/75 text-slate-300 ring-white/10 hover:bg-slate-800 hover:text-white'
              }`}
              title="Teknik Bilgiler (I)"
            >
              <Activity className="h-4 w-4" />
            </button>
          )}
        </div>
      </div>

      {/* Right Slide-Over EPG Drawer */}
      {showEpgDrawerInPlayer && activeMedia.channel && (
        <div
          className="glass-panel absolute bottom-28 right-5 top-20 z-30 flex w-96 flex-col overflow-hidden rounded-2xl shadow-2xl"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="flex items-center justify-between border-b border-slate-700/60 px-4 py-3">
            <div>
              <h3 className="text-sm font-semibold text-white">
                {activeMedia.channel.name} — EPG
              </h3>
              <p className="text-[11px] text-slate-400">
                {hasTimeshift
                  ? `Son ${activeMedia.channel.catchupDays || 7} günlük programları seçip tekrar oynatabilirsiniz`
                  : 'Yayın Akışı (Sadece Bilgilendirme)'}
              </p>
            </div>
            <button
              onClick={() => setShowEpgDrawerInPlayer(false)}
              className="rounded-lg p-1 text-slate-400 hover:bg-slate-800 hover:text-white"
            >
              <X className="h-4 w-4" />
            </button>
          </div>

          <div className="flex-1 space-y-4 overflow-y-auto p-3">
            {groupedEpg.length === 0 ? (
              <div className="py-10 text-center text-xs text-slate-400">
                Bu kanal için EPG programı bulunamadı.
              </div>
            ) : (
              groupedEpg.map((group) => (
                <div key={group.dayLabel}>
                  <div className="mb-1.5 px-1 text-[11px] font-semibold uppercase tracking-wider text-sky-400">
                    {group.dayLabel}
                  </div>
                  <div className="space-y-1.5">
                    {group.items.map((prog) => {
                      const isNow = prog.startTs <= nowTs && prog.endTs > nowTs;
                      const isPast = prog.endTs <= nowTs;
                      const canReplay = hasTimeshift && (isPast || isNow);
                      const isActiveProg = activeMedia.catchupProgram?.id === prog.id;

                      return (
                        <button
                          key={prog.id}
                          disabled={!canReplay}
                          onClick={() => {
                            if (canReplay && activeMedia.channel) {
                              void playCatchupProgram(activeMedia.channel, prog, 0);
                            }
                          }}
                          className={`w-full rounded-xl border p-2.5 text-left transition ${
                            isActiveProg
                              ? 'border-emerald-400/60 bg-emerald-500/15'
                              : isNow
                                ? 'border-sky-500/50 bg-sky-500/10'
                                : canReplay
                                  ? 'border-slate-700/50 bg-slate-900/60 hover:border-emerald-400/40 hover:bg-slate-800/80'
                                  : 'border-slate-800/60 bg-slate-900/30 opacity-60 cursor-default'
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span className="font-mono text-[11px] text-slate-400">
                              {formatClock(prog.startTs)} – {formatClock(prog.endTs)}
                            </span>
                            <div className="flex items-center gap-1.5">
                              {isNow && (
                                <span className="rounded bg-rose-500/20 px-1.5 py-0.5 text-[10px] font-bold text-rose-400">
                                  YAYINDA
                                </span>
                              )}
                              {canReplay && (
                                <span className="inline-flex items-center gap-1 rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-300">
                                  <RotateCcw className="h-2.5 w-2.5" />
                                  İzle
                                </span>
                              )}
                            </div>
                          </div>
                          <p className="mt-1 text-xs font-medium text-slate-100">{prog.title}</p>
                        </button>
                      );
                    })}
                  </div>
                </div>
              ))
            )}
          </div>
        </div>
      )}

      {/* Bottom Controls & Timeline HUD */}
      <div
        className={`glass-hud relative z-20 px-6 pb-5 pt-10 transition-opacity duration-200 ${
          hudVisible ? 'opacity-100' : 'invisible opacity-0 pointer-events-none'
        }`}
        onClick={(e) => e.stopPropagation()}
      >
        {timeline ? (
          <div className="mb-3">
            <div className="mb-1.5 flex items-center justify-between text-[11px] font-medium">
              <span className="font-mono text-slate-300">{timeline.leftText}</span>
              {timeline.centerText && !isMiniPlayer && (
                <span className="font-mono text-emerald-300">{timeline.centerText}</span>
              )}
              <span
                className={`font-mono ${
                  timeline.kind === 'clock' && isLiveMode
                    ? 'font-bold text-rose-400'
                    : 'text-slate-300'
                }`}
              >
                {timeline.rightText}
              </span>
            </div>

            {(() => {
              const computePointerTimeline = (el: HTMLDivElement, clientX: number) => {
                const rect = el.getBoundingClientRect();
                const ratio = Math.min(
                  1,
                  Math.max(0, (clientX - rect.left) / Math.max(1, rect.width)),
                );
                const raw = timeline.min + ratio * (timeline.max - timeline.min);
                const value =
                  timeline.kind === 'clock'
                    ? Math.min(
                        timeline.max,
                        Math.max(timeline.min, Math.round(raw / 60) * 60),
                      )
                    : Math.min(timeline.max, Math.max(timeline.min, Math.round(raw)));
                const snappedRatio =
                  (value - timeline.min) / Math.max(1, timeline.max - timeline.min);
                const label =
                  timeline.kind === 'clock' ? formatClock(value) : formatDuration(value);
                return { value, pct: `${Math.min(100, Math.max(0, snappedRatio * 100))}%`, label };
              };

              const updateHoverVisuals = (pct: string, label: string) => {
                if (hoverTooltipRef.current) {
                  hoverTooltipRef.current.style.left = pct;
                  hoverTooltipRef.current.style.opacity = '1';
                  hoverTooltipRef.current.textContent = label;
                }
                if (hoverLineRef.current) {
                  hoverLineRef.current.style.left = pct;
                  hoverLineRef.current.style.opacity = '1';
                }
              };

              const currentPct = Math.min(
                100,
                Math.max(
                  0,
                  ((timeline.current - timeline.min) /
                    Math.max(1, timeline.max - timeline.min)) *
                    100,
                ),
              );

              return (
                <div
                  role="slider"
                  aria-valuemin={timeline.min}
                  aria-valuemax={timeline.max}
                  aria-valuenow={Math.round(timeline.current)}
                  className="group relative flex h-6 cursor-pointer touch-none items-center select-none"
                  onPointerDown={(event) => {
                    event.preventDefault();
                    event.currentTarget.setPointerCapture(event.pointerId);
                    scrubAnchorNowRef.current = nowTs;
                    const hit = computePointerTimeline(event.currentTarget, event.clientX);
                    setIsScrubbing(true);
                    setScrubValue(hit.value);
                    updateHoverVisuals(hit.pct, hit.label);
                    bumpHud(false);
                  }}
                  onPointerMove={(event) => {
                    const hit = computePointerTimeline(event.currentTarget, event.clientX);
                    updateHoverVisuals(hit.pct, hit.label);
                    if (isScrubbing) {
                      setScrubValue(hit.value);
                    }
                    bumpHud(false);
                  }}
                  onPointerUp={(event) => {
                    if (!isScrubbing) return;
                    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
                      event.currentTarget.releasePointerCapture(event.pointerId);
                    }
                    const hit = computePointerTimeline(event.currentTarget, event.clientX);
                    void handleTimelineCommit(hit.value);
                  }}
                  onPointerCancel={() => {
                    scrubAnchorNowRef.current = null;
                    setIsScrubbing(false);
                  }}
                  onPointerLeave={() => {
                    if (!isScrubbing) {
                      if (hoverTooltipRef.current) hoverTooltipRef.current.style.opacity = '0';
                      if (hoverLineRef.current) hoverLineRef.current.style.opacity = '0';
                    }
                  }}
                >
                  <div
                    ref={hoverTooltipRef}
                    className="pointer-events-none absolute -top-8 z-10 -translate-x-1/2 rounded-md bg-slate-950/95 px-2 py-1 font-mono text-[11px] font-semibold text-emerald-300 opacity-0 ring-1 ring-emerald-400/40"
                    style={{ left: '0%' }}
                  />
                  <div
                    ref={hoverLineRef}
                    className="pointer-events-none absolute top-1/2 z-[1] h-3.5 w-0.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-white/80 opacity-0"
                    style={{ left: '0%' }}
                  />
                  <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/15">
                    <div
                      className={`h-full rounded-full ${
                        timeline.kind === 'clock'
                          ? 'bg-gradient-to-r from-emerald-500 to-sky-400'
                          : 'bg-gradient-to-r from-sky-500 to-indigo-400'
                      }`}
                      style={{ width: `${currentPct}%` }}
                    />
                  </div>
                  <div
                    className="pointer-events-none absolute top-1/2 z-[2] h-3.5 w-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white bg-sky-400 shadow-[0_0_12px_rgba(56,189,248,0.75)] transition-transform duration-100 group-hover:scale-125"
                    style={{ left: `${currentPct}%` }}
                  />
                </div>
              );
            })()}
          </div>
        ) : (
          currentLiveProgram && (
            <div className="mb-3">
              <div className="mb-1 flex items-center justify-between font-mono text-[11px] text-slate-300">
                <span>{formatClock(currentLiveProgram.startTs)}</span>
                <span className="font-sans text-slate-200">{currentLiveProgram.title}</span>
                <span>{formatClock(currentLiveProgram.endTs)}</span>
              </div>
              <div className="h-1 w-full overflow-hidden rounded-full bg-white/15">
                <div
                  className="h-full rounded-full bg-rose-500"
                  style={{
                    width: `${computeEpgProgress(
                      currentLiveProgram.startTs,
                      currentLiveProgram.endTs,
                      nowTs,
                    )}%`,
                  }}
                />
              </div>
            </div>
          )
        )}

        <div className="flex items-center justify-between gap-4">
          <div className="flex items-center gap-2">
            {hasTimeshift && !isMiniPlayer && (
              <>
                <button
                  onClick={() => void jumpByClockDelta(-900)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  15dk
                </button>
                <button
                  onClick={() => void jumpByClockDelta(-300)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  5dk
                </button>
                <button
                  onClick={() => void jumpByClockDelta(-60)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  1dk
                </button>
              </>
            )}

            {isVodOrEpisode && !isMiniPlayer && (
              <>
                <button
                  onClick={() => void playerEngine.seekRelative(-30)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  30s
                </button>
                <button
                  onClick={() => void playerEngine.seekRelative(-10)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                  10s
                </button>
              </>
            )}

            <button
              onClick={() => void playerEngine.setPaused(!player.paused)}
              className="flex h-11 w-11 items-center justify-center rounded-2xl bg-sky-500 text-slate-950 shadow-lg shadow-sky-500/30 transition hover:bg-sky-400"
              title="Durdur / Başlat (Space)"
            >
              {player.paused ? (
                <Play className="ml-0.5 h-5 w-5 fill-current" />
              ) : (
                <Pause className="h-5 w-5 fill-current" />
              )}
            </button>

            {hasTimeshift && isTimeshiftReplay && !isMiniPlayer && (
              <>
                <button
                  onClick={() => void jumpByClockDelta(60)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  1dk
                  <RotateCw className="h-3.5 w-3.5" />
                </button>
                <button
                  onClick={() => void jumpByClockDelta(300)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  5dk
                  <FastForward className="h-3.5 w-3.5" />
                </button>
              </>
            )}

            {isVodOrEpisode && !isMiniPlayer && (
              <>
                <button
                  onClick={() => void playerEngine.seekRelative(10)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  10s
                  <RotateCw className="h-3.5 w-3.5" />
                </button>
                <button
                  onClick={() => void playerEngine.seekRelative(30)}
                  className="flex h-9 items-center gap-1 rounded-xl bg-white/10 px-2.5 text-xs font-semibold text-slate-200 transition hover:bg-white/20"
                >
                  30s
                  <FastForward className="h-3.5 w-3.5" />
                </button>
              </>
            )}

            {isTimeshiftReplay && adjacentCatchup.next && activeMedia.channel && !isMiniPlayer && (
              <button
                onClick={() =>
                  void playCatchupProgram(activeMedia.channel!, adjacentCatchup.next!, 0)
                }
                className="ml-1 flex h-9 items-center gap-1.5 rounded-xl bg-emerald-500/20 px-3 text-xs font-semibold text-emerald-300 ring-1 ring-emerald-500/40 transition hover:bg-emerald-500/30"
              >
                <SkipForward className="h-3.5 w-3.5" />
                Sonraki Program
              </button>
            )}

            {activeMedia.mode === 'episode' && activeMedia.nextEpisode && activeMedia.series && !isMiniPlayer && (
              <button
                onClick={() =>
                  void playEpisode(activeMedia.series!, activeMedia.nextEpisode!, null, 0)
                }
                className="ml-1 flex h-9 items-center gap-1.5 rounded-xl bg-indigo-500/25 px-3 text-xs font-semibold text-indigo-200 ring-1 ring-indigo-400/40 transition hover:bg-indigo-500/35"
              >
                <SkipForward className="h-3.5 w-3.5" />
                Sonraki Bölüm
                <ChevronRight className="h-3.5 w-3.5" />
              </button>
            )}

            <div className="ml-2 flex items-center gap-2 rounded-xl bg-white/5 px-3 py-1.5">
              <button
                onClick={() => {
                  noteLocalMuteChange();
                  void setPlayerMuted(!player.muted);
                }}
                className="text-slate-200 hover:text-white"
              >
                {player.muted || player.volume === 0 ? (
                  <VolumeX className="h-4 w-4 text-rose-400" />
                ) : (
                  <Volume2 className="h-4 w-4" />
                )}
              </button>
              <input
                type="range"
                min={0}
                max={130}
                value={player.muted ? 0 : player.volume}
                style={{
                  ['--dvr-fill' as string]: `${Math.round(
                    ((player.muted ? 0 : player.volume) / 130) * 100,
                  )}%`,
                }}
                onChange={(e) => {
                  noteLocalMuteChange();
                  void setPlayerVolume(Number(e.target.value));
                }}
                className="dvr-slider volume-slider w-20"
              />
              {!isMiniPlayer && (
                <span className="w-8 font-mono text-[11px] text-slate-300">
                  {player.muted ? '0%' : `${Math.round(player.volume)}%`}
                </span>
              )}
            </div>
          </div>

          {!isMiniPlayer && (
            <div className="relative flex items-center gap-2">
              <div className="relative">
                <button
                  onClick={() => {
                    const next = !showTracksMenu;
                    setShowTracksMenu(next);
                    setShowVideoMenu(false);
                    if (next) void playerEngine.refreshDetails();
                  }}
                  className="flex h-9 items-center gap-1.5 rounded-xl bg-white/10 px-3 text-xs font-medium text-slate-200 transition hover:bg-white/20"
                >
                  <Subtitles className="h-4 w-4" />
                  Ses & Altyazı
                </button>
                {showTracksMenu && (
                  <div className="glass-panel absolute bottom-12 right-0 z-40 w-80 rounded-2xl p-3 text-xs shadow-2xl">
                    <div className="mb-2 font-semibold text-sky-300">Ses Kanalları</div>
                    <div className="mb-3 max-h-36 space-y-1 overflow-y-auto">
                      {audioTracks.length === 0 ? (
                        <p className="text-slate-400">Varsayılan ses akışı</p>
                      ) : (
                        audioTracks.map((t) => {
                          const label = t.title || t.lang || `Ses #${t.id}`;
                          return (
                            <button
                              key={t.id}
                              onClick={() => void playerEngine.selectAudioTrack(t.id)}
                              title={label}
                              className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left ${
                                t.selected
                                  ? 'bg-sky-500/25 font-semibold text-sky-200 ring-1 ring-sky-400/40'
                                  : 'text-slate-300 hover:bg-white/10'
                              }`}
                            >
                              <span className="min-w-0 truncate">{label}</span>
                              {t.codec && (
                                <span className="shrink-0 font-mono text-[10px] uppercase text-slate-400">
                                  {t.codec}
                                </span>
                              )}
                            </button>
                          );
                        })
                      )}
                    </div>

                    <div className="mb-2 flex items-center justify-between border-t border-slate-700/60 pt-2">
                      <span className="font-semibold text-sky-300">Altyazılar</span>
                      <button
                        onClick={() => void handleLoadExternalSub()}
                        className="text-[11px] font-medium text-emerald-300 hover:underline"
                      >
                        + Dosya Ekle
                      </button>
                    </div>
                    <div className="max-h-36 space-y-1 overflow-y-auto">
                      <button
                        onClick={() => void playerEngine.selectSubtitleTrack('no')}
                        className={`w-full rounded-lg px-2.5 py-1.5 text-left ${
                          !subTracks.some((t) => t.selected)
                            ? 'bg-sky-500/25 font-semibold text-sky-200 ring-1 ring-sky-400/40'
                            : 'text-slate-300 hover:bg-white/10'
                        }`}
                      >
                        Altyazı Kapalı
                      </button>
                      {subTracks.map((t) => {
                        const label = t.title || t.lang || `Altyazı #${t.id}`;
                        return (
                          <button
                            key={t.id}
                            onClick={() => void playerEngine.selectSubtitleTrack(t.id)}
                            title={label}
                            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left ${
                              t.selected
                                ? 'bg-sky-500/25 font-semibold text-sky-200 ring-1 ring-sky-400/40'
                                : 'text-slate-300 hover:bg-white/10'
                            }`}
                          >
                            <span className="min-w-0 truncate">{label}</span>
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>

              <div className="relative">
                <button
                  onClick={() => {
                    setShowVideoMenu((s) => !s);
                    setShowTracksMenu(false);
                  }}
                  className="flex h-9 items-center gap-1.5 rounded-xl bg-white/10 px-3 text-xs font-medium text-slate-200 transition hover:bg-white/20"
                >
                  <Settings2 className="h-4 w-4" />
                  Görüntü
                </button>
                {showVideoMenu && (
                  <div className="glass-panel absolute bottom-12 right-0 z-40 w-64 rounded-2xl p-3 text-xs shadow-2xl">
                    {(isVodOrEpisode || isTimeshiftReplay) && (
                      <>
                        <div className="mb-2 flex items-center gap-1.5 font-semibold text-sky-300">
                          <Gauge className="h-3.5 w-3.5" /> Oynatma Hızı
                        </div>
                        <div className="mb-3 grid grid-cols-5 gap-1">
                          {[0.5, 1, 1.25, 1.5, 2].map((sp) => (
                            <button
                              key={sp}
                              onClick={() => void playerEngine.setSpeed(sp)}
                              className={`rounded-lg py-1 font-mono ${
                                player.speed === sp
                                  ? 'bg-sky-500 font-bold text-slate-950'
                                  : 'bg-white/10 text-slate-300 hover:bg-white/20'
                              }`}
                            >
                              {sp}x
                            </button>
                          ))}
                        </div>
                      </>
                    )}

                    <div
                      className={`mb-2 font-semibold text-sky-300 ${
                        isVodOrEpisode || isTimeshiftReplay
                          ? 'border-t border-slate-700/60 pt-2'
                          : ''
                      }`}
                    >
                      En / Boy Oranı
                    </div>
                    <div className="mb-3 grid grid-cols-4 gap-1">
                      {['auto', '16:9', '4:3', '21:9'].map((r) => (
                        <button
                          key={r}
                          onClick={() => void playerEngine.setAspectRatio(r)}
                          className={`rounded-lg py-1 ${
                            player.aspectRatio === r
                              ? 'bg-sky-500 font-bold text-slate-950'
                              : 'bg-white/10 text-slate-300 hover:bg-white/20'
                          }`}
                        >
                          {r === 'auto' ? 'Oto' : r}
                        </button>
                      ))}
                    </div>

                    <label className="flex cursor-pointer items-center justify-between border-t border-slate-700/60 pt-2.5">
                      <span className="text-slate-200">Deinterlace (50i TV)</span>
                      <input
                        type="checkbox"
                        checked={player.deinterlace}
                        onChange={(e) => void playerEngine.setDeinterlace(e.target.checked)}
                        className="h-4 w-4 accent-sky-500"
                      />
                    </label>
                  </div>
                )}
              </div>

              <button
                onClick={() => void toggleFullscreen()}
                className="flex h-9 w-9 items-center justify-center rounded-xl bg-white/10 text-slate-200 transition hover:bg-white/20 hover:text-white"
                title="Tam Ekran (F)"
              >
                {isFullscreen ? <Minimize className="h-4 w-4" /> : <Maximize className="h-4 w-4" />}
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
