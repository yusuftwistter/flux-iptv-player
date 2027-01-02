import { create } from 'zustand';
import { getCurrentWindow } from '@tauri-apps/api/window';
import pkg from '../../package.json';
import { api, isTauriRuntime } from '@/services/api';
import { playerEngine, type PlayerSnapshot } from '@/player/engine';
import type {
  ActiveMedia,
  AiAction,
  AiDailyHighlights,
  AiRecommendation,
  AppSettings,
  Category,
  Channel,
  CreateProfileInput,
  EpgProgram,
  Episode,
  HiddenCategoryEntry,
  Profile,
  ProfileStats,
  ProfileSyncResult,
  SeriesDetail,
  SeriesItem,
  SortOrder,
  UpdateProfileInput,
  VodDetail,
  VodItem,
  WatchProgress,
} from '@/types/iptv';

export type NavTab =
  | 'home'
  | 'live'
  | 'epg'
  | 'multiview'
  | 'vod'
  | 'series'
  | 'profiles'
  | 'settings';

export const DEFAULT_FLUX_USER_AGENT = `Flux IPTV Player/${pkg.version}`;

const DEFAULT_SETTINGS: AppSettings = {
  hwdec: 'auto-safe',
  deinterlace: false,
  timeshiftCacheMb: 128,
  timeshiftDiskCache: false,
  catchupPreBufferMin: 1,
  catchupPostBufferMin: 5,
  defaultUserAgent: DEFAULT_FLUX_USER_AGENT,
  autoReconnect: true,
  volume: 85,
  recordingDir: null,
  parentalPin: null,
  lockedCategories: [],
  theme: 'aurora',
  ambientGlow: true,
  aiProvider: 'local',
  aiApiKey: null,
  aiModel: 'gemini-2.5-flash',
  aiBaseUrl: null,
};

const DEFAULT_ENGINE: 'libmpv' | 'hls-web' = isTauriRuntime() ? 'libmpv' : 'hls-web';

const DEFAULT_PLAYER: PlayerSnapshot = {
  engine: DEFAULT_ENGINE,
  paused: false,
  buffering: false,
  timePos: 0,
  duration: 0,
  volume: 85,
  muted: false,
  speed: 1,
  deinterlace: true,
  aspectRatio: 'auto',
  tracks: [],
  stats: {
    engine: DEFAULT_ENGINE,
    width: 0,
    height: 0,
    fps: 0,
    videoCodec: '',
    audioCodec: '',
    videoBitrateKbps: 0,
    cacheDurationSec: 0,
    cacheUsedMb: 0,
    hwdecCurrent: 'Otomatik',
  },
  error: null,
};

interface AppStore {
  // Navigation & Global UI
  activeTab: NavTab;
  setActiveTab: (tab: NavTab) => void;
  isAiPaletteOpen: boolean;
  setAiPaletteOpen: (open: boolean) => void;
  aiHighlights: AiDailyHighlights | null;
  loadingAiHighlights: boolean;
  loadAiHighlights: (forceRefresh?: boolean) => Promise<void>;
  clearAiHighlights: () => void;
  playAiRecommendation: (rec: AiRecommendation) => Promise<void>;
  executeAiAction: (action: AiAction, recs?: AiRecommendation[]) => Promise<void>;
  toast: { message: string; type: 'info' | 'success' | 'error' } | null;
  showToast: (message: string, type?: 'info' | 'success' | 'error') => void;
  clearToast: () => void;

  // Profiles
  profiles: Profile[];
  activeProfileId: string | null;
  profileStats: ProfileStats;
  syncingProfileId: string | null;
  syncingEpg: boolean;
  lastSyncResult: ProfileSyncResult | null;

  // Settings
  settings: AppSettings;

  // Live TV & EPG
  liveCategories: Category[];
  selectedLiveCategory: string;
  liveSearch: string;
  liveOnlyFavorites: boolean;
  liveOnlyCatchup: boolean;
  channels: Channel[];
  selectedChannelForEpg: Channel | null;
  channelEpg: EpgProgram[];
  loadingEpg: boolean;

  // VOD
  vodCategories: Category[];
  selectedVodCategory: string;
  vodSearch: string;
  vodOnlyFavorites: boolean;
  vodSort: SortOrder;
  vodHasMore: boolean;
  vodItems: VodItem[];
  selectedVod: VodItem | null;
  selectedVodDetail: VodDetail | null;
  loadingVodDetail: boolean;

  // Series
  seriesCategories: Category[];
  selectedSeriesCategory: string;
  seriesSearch: string;
  seriesOnlyFavorites: boolean;
  seriesSort: SortOrder;
  seriesHasMore: boolean;
  seriesItems: SeriesItem[];
  selectedSeriesDetail: SeriesDetail | null;
  loadingSeriesDetail: boolean;

  // Category visibility & Parental PIN
  hiddenCategories: HiddenCategoryEntry[];
  pinUnlocked: boolean;

  // Multi-View persistent state
  multiViewLayout: 2 | 4;
  multiViewSlots: (Channel | null)[];
  multiViewAudioSlot: number;

  // Continue Watching
  continueWatching: WatchProgress[];

  // Player & DVR
  activeMedia: ActiveMedia | null;
  previousChannel: Channel | null;
  player: PlayerSnapshot;
  isPlayerOpen: boolean;
  isFullscreen: boolean;
  isMiniPlayer: boolean;
  isRecording: boolean;
  recordingStartedAt: number | null;
  showEpgDrawerInPlayer: boolean;

  // Actions
  bootstrap: () => Promise<void>;
  setActiveProfile: (profileId: string) => Promise<void>;
  createProfile: (input: CreateProfileInput, autoSync?: boolean) => Promise<Profile>;
  updateProfile: (input: UpdateProfileInput, autoSync?: boolean) => Promise<Profile>;
  createDemoProfile: () => Promise<void>;
  deleteProfile: (profileId: string) => Promise<void>;
  syncProfile: (profileId: string) => Promise<void>;
  syncEpg: (profileId: string, customUrl?: string) => Promise<void>;
  updateProfileOffset: (profileId: string, offsetMinutes: number) => Promise<void>;

  loadLiveChannels: () => Promise<void>;
  setSelectedLiveCategory: (catId: string) => void;
  setLiveSearch: (q: string) => void;
  setLiveOnlyFavorites: (v: boolean) => void;
  setLiveOnlyCatchup: (v: boolean) => void;
  selectChannelForEpg: (channel: Channel | null, forceRefresh?: boolean) => Promise<void>;

  loadVodItems: (append?: boolean) => Promise<void>;
  setSelectedVodCategory: (catId: string) => void;
  setVodSearch: (q: string) => void;
  setVodOnlyFavorites: (v: boolean) => void;
  setVodSort: (sort: SortOrder) => void;
  setSelectedVod: (vod: VodItem | null) => void;
  openVodDetail: (vod: VodItem) => Promise<void>;
  closeVodDetail: () => void;

  loadSeriesItems: (append?: boolean) => Promise<void>;
  setSelectedSeriesCategory: (catId: string) => void;
  setSeriesSearch: (q: string) => void;
  setSeriesOnlyFavorites: (v: boolean) => void;
  setSeriesSort: (sort: SortOrder) => void;
  openSeriesDetail: (series: SeriesItem) => Promise<void>;
  closeSeriesDetail: () => void;

  toggleCategoryHidden: (kind: 'live' | 'vod' | 'series', categoryId: string) => Promise<void>;
  unlockParentalPin: (pin: string) => boolean;
  lockParentalPin: () => void;
  toggleWatched: (itemType: 'vod' | 'episode', itemId: string) => Promise<void>;

  setMultiViewLayout: (layout: 2 | 4) => void;
  setMultiViewSlot: (index: number, channel: Channel | null) => void;
  setMultiViewAudioSlot: (index: number) => void;
  clearMultiViewSlots: () => void;

  loadContinueWatching: () => Promise<void>;
  removeContinueWatching: (id: string) => Promise<void>;
  toggleFavorite: (kind: 'live' | 'vod' | 'series', itemId: string) => Promise<void>;

  // Player & DVR Actions
  playLiveChannel: (channel: Channel) => Promise<void>;
  playPreviousChannel: () => Promise<void>;
  zapChannel: (delta: number) => Promise<void>;
  retryActiveMedia: () => Promise<void>;
  startRecording: () => Promise<void>;
  stopRecording: () => Promise<void>;
  setIsMiniPlayer: (mini: boolean) => void;
  playCatchupProgram: (channel: Channel, program: EpgProgram, seekOffsetSec?: number) => Promise<void>;
  playTimeshiftAtClock: (channel: Channel, targetUnixTs: number) => Promise<void>;
  startOverCurrentProgram: () => Promise<void>;
  returnToLive: () => Promise<void>;
  playVod: (vod: VodItem, resumeSec?: number) => Promise<void>;
  playEpisode: (series: SeriesItem, episode: Episode, nextEpisode?: Episode | null, resumeSec?: number) => Promise<void>;
  playFromWatchProgress: (wp: WatchProgress) => Promise<void>;
  closePlayer: () => Promise<void>;
  setShowEpgDrawerInPlayer: (open: boolean) => void;
  setIsFullscreen: (fs: boolean) => void;
  persistCurrentProgress: () => Promise<void>;
  saveSettings: (next: AppSettings) => Promise<void>;
  setPlayerVolume: (volume: number) => Promise<void>;
  setPlayerMuted: (muted: boolean) => Promise<void>;
}

let progressTimer: ReturnType<typeof setInterval> | null = null;
let engineUnsub: (() => void) | null = null;
let volumeSaveTimer: ReturnType<typeof setTimeout> | null = null;
let liveSearchTimer: ReturnType<typeof setTimeout> | null = null;
let vodSearchTimer: ReturnType<typeof setTimeout> | null = null;
let seriesSearchTimer: ReturnType<typeof setTimeout> | null = null;
let liveReqSeq = 0;
let vodReqSeq = 0;
let seriesReqSeq = 0;

function minuteAlignedCatchup(protocol: string, startTs: number, offsetMinutes: number) {
  if (protocol !== 'xtream' && protocol !== 'xc') {
    return { streamStart: startTs, seekSec: 0 };
  }
  const adjusted = startTs + offsetMinutes * 60;
  const streamStart = adjusted - (adjusted % 60) - offsetMinutes * 60;
  return { streamStart, seekSec: Math.max(0, Math.round(startTs - streamStart)) };
}

export const useAppStore = create<AppStore>((set, get) => ({
  activeTab: 'live',
  setActiveTab: (tab) => {
    const contentTabs: NavTab[] = ['live', 'epg', 'multiview', 'vod', 'series'];
    if (get().profiles.length === 0 && contentTabs.includes(tab)) {
      set({ activeTab: 'home' });
      return;
    }
    set({ activeTab: tab });
  },
  isAiPaletteOpen: false,
  setAiPaletteOpen: (open) => set({ isAiPaletteOpen: open }),
  aiHighlights: null,
  loadingAiHighlights: false,
  toast: null,
  showToast: (message, type = 'info') => {
    set({ toast: { message, type } });
    setTimeout(() => {
      if (get().toast?.message === message) {
        set({ toast: null });
      }
    }, 4500);
  },
  clearToast: () => set({ toast: null }),

  profiles: [],
  activeProfileId: null,
  profileStats: { liveCount: 0, timeshiftCount: 0, vodCount: 0, seriesCount: 0 },
  syncingProfileId: null,
  syncingEpg: false,
  lastSyncResult: null,
  settings: DEFAULT_SETTINGS,

  liveCategories: [],
  selectedLiveCategory: 'ALL',
  liveSearch: '',
  liveOnlyFavorites: false,
  liveOnlyCatchup: false,
  channels: [],
  selectedChannelForEpg: null,
  channelEpg: [],
  loadingEpg: false,

  vodCategories: [],
  selectedVodCategory: 'ALL',
  vodSearch: '',
  vodOnlyFavorites: false,
  vodSort: 'recent',
  vodHasMore: false,
  vodItems: [],
  selectedVod: null,
  selectedVodDetail: null,
  loadingVodDetail: false,

  seriesCategories: [],
  selectedSeriesCategory: 'ALL',
  seriesSearch: '',
  seriesOnlyFavorites: false,
  seriesSort: 'recent',
  seriesHasMore: false,
  seriesItems: [],
  selectedSeriesDetail: null,
  loadingSeriesDetail: false,

  hiddenCategories: [],
  pinUnlocked: false,

  multiViewLayout: 4,
  multiViewSlots: [null, null, null, null],
  multiViewAudioSlot: 0,

  continueWatching: [],

  activeMedia: null,
  previousChannel: null,
  player: DEFAULT_PLAYER,
  isPlayerOpen: false,
  isFullscreen: false,
  isMiniPlayer: false,
  isRecording: false,
  recordingStartedAt: null,
  showEpgDrawerInPlayer: false,

  bootstrap: async () => {
    if (!engineUnsub) {
      engineUnsub = playerEngine.subscribe((partial) => {
        set((state) => {
          const next = { ...state.player, ...partial };
          if (
            next.timePos === state.player.timePos &&
            next.duration === state.player.duration &&
            next.paused === state.player.paused &&
            next.buffering === state.player.buffering &&
            next.volume === state.player.volume &&
            next.muted === state.player.muted &&
            next.speed === state.player.speed &&
            next.deinterlace === state.player.deinterlace &&
            next.aspectRatio === state.player.aspectRatio &&
            next.tracks === state.player.tracks &&
            next.error === state.player.error &&
            next.stats.width === state.player.stats.width &&
            next.stats.height === state.player.stats.height &&
            next.stats.fps === state.player.stats.fps &&
            next.stats.videoCodec === state.player.stats.videoCodec &&
            next.stats.audioCodec === state.player.stats.audioCodec &&
            next.stats.hwdecCurrent === state.player.stats.hwdecCurrent &&
            next.stats.cacheDurationSec === state.player.stats.cacheDurationSec &&
            next.stats.videoBitrateKbps === state.player.stats.videoBitrateKbps &&
            next.engine === state.player.engine
          ) {
            return state;
          }
          return { player: next };
        });
      });
    }

    if (!isTauriRuntime()) {
      set({ activeTab: 'profiles' });
      return;
    }

    try {
      const [settings, profiles, mpvFiles] = await Promise.all([
        api.getSettings().catch(() => DEFAULT_SETTINGS),
        api.listProfiles().catch(() => []),
        api.checkLibmpvFiles().catch(() => null),
      ]);

      const detectedEngine: 'libmpv' | 'hls-web' =
        mpvFiles && !mpvFiles.libmpvFound ? 'hls-web' : 'libmpv';

      set({
        settings,
        profiles,
        player: {
          ...get().player,
          engine: detectedEngine,
          stats: {
            ...get().player.stats,
            engine: detectedEngine,
          },
          volume: settings.volume,
          deinterlace: settings.deinterlace,
        },
      });
      await playerEngine.setVolume(settings.volume);

      if (profiles.length > 0) {
        const savedId = localStorage.getItem('fluxiptv_active_profile');
        const chosen = profiles.find((p) => p.id === savedId) ?? profiles[0];
        await get().setActiveProfile(chosen.id);
      } else {
        set({ activeTab: 'profiles' });
      }
    } catch (err) {
      get().showToast(`Başlatma hatası: ${String(err)}`, 'error');
    }
  },

  setActiveProfile: async (profileId) => {
    localStorage.setItem('fluxiptv_active_profile', profileId);
    // Restore saved Multi-View slots for this profile
    let restoredLayout: 2 | 4 = 4;
    let restoredSlots: (Channel | null)[] = [null, null, null, null];
    try {
      const raw = localStorage.getItem(`fluxiptv_multiview_${profileId}`);
      if (raw) {
        const parsed = JSON.parse(raw) as { layout?: 2 | 4; slots?: (Channel | null)[] };
        if (parsed.layout === 2 || parsed.layout === 4) restoredLayout = parsed.layout;
        if (Array.isArray(parsed.slots) && parsed.slots.length === 4) {
          restoredSlots = parsed.slots;
        }
      }
    } catch {
      // Ignore malformed storage
    }
    set({
      activeProfileId: profileId,
      multiViewLayout: restoredLayout,
      multiViewSlots: restoredSlots,
      multiViewAudioSlot: 0,
      selectedLiveCategory: 'ALL',
      liveOnlyCatchup: false,
      liveOnlyFavorites: false,
      liveSearch: '',
      selectedVodCategory: 'ALL',
      selectedSeriesCategory: 'ALL',
      selectedChannelForEpg: null,
      channelEpg: [],
      selectedSeriesDetail: null,
    });

    try {
      const [stats, liveCats, vodCats, seriesCats, hiddenCats] = await Promise.all([
        api
          .getProfileStats(profileId)
          .catch(() => ({ liveCount: 0, timeshiftCount: 0, vodCount: 0, seriesCount: 0 })),
        api.listCategories(profileId, 'live'),
        api.listCategories(profileId, 'vod'),
        api.listCategories(profileId, 'series'),
        api.listHiddenCategories(profileId).catch(() => []),
      ]);
      set({
        profileStats: stats,
        liveCategories: liveCats,
        vodCategories: vodCats,
        seriesCategories: seriesCats,
        hiddenCategories: hiddenCats,
      });
      await Promise.all([
        get().loadLiveChannels(),
        get().loadVodItems(false),
        get().loadSeriesItems(false),
        get().loadContinueWatching(),
      ]);

      // Silent background EPG refresh if stale (> 6 hours)
      const epgKey = `fluxiptv_epg_synced_${profileId}`;
      const lastEpg = Number(localStorage.getItem(epgKey) || 0);
      if (Date.now() - lastEpg > 6 * 3600 * 1000 && stats.liveCount > 0) {
        localStorage.setItem(epgKey, String(Date.now()));
        void api
          .syncEpg(profileId)
          .then(() => get().loadLiveChannels())
          .catch(() => {});
      }
    } catch (err) {
      get().showToast(`Profil yüklenemedi: ${String(err)}`, 'error');
    }
  },

  createProfile: async (input, autoSync = true) => {
    const profile = await api.createProfile(input);
    const profiles = await api.listProfiles();
    set({ profiles });
    if (autoSync) {
      await get().syncProfile(profile.id);
    } else {
      await get().setActiveProfile(profile.id);
    }
    return profile;
  },

  updateProfile: async (input, autoSync = true) => {
    const profile = await api.updateProfile(input);
    const profiles = await api.listProfiles();
    set({ profiles });
    get().showToast('Profil bilgileri güncellendi.', 'success');
    if (autoSync) {
      await get().syncProfile(profile.id);
    } else if (get().activeProfileId === profile.id) {
      await get().setActiveProfile(profile.id);
    }
    return profile;
  },

  createDemoProfile: async () => {
    try {
      const profile = await api.createDemoProfile();
      const profiles = await api.listProfiles();
      set({ profiles, activeTab: 'live' });
      await get().setActiveProfile(profile.id);
      get().showToast(
        'Demo profili oluşturuldu! Catch-up kanalları, geçmiş EPG ve VOD filmler hazır.',
        'success',
      );
    } catch (err) {
      get().showToast(`Demo profili oluşturulamadı: ${String(err)}`, 'error');
    }
  },

  deleteProfile: async (profileId) => {
    await api.deleteProfile(profileId);
    const profiles = await api.listProfiles();
    set({ profiles });
    if (get().activeProfileId === profileId) {
      if (profiles.length > 0) {
        await get().setActiveProfile(profiles[0].id);
      } else {
        set({
          activeProfileId: null,
          channels: [],
          vodItems: [],
          seriesItems: [],
          continueWatching: [],
          activeTab: 'home',
        });
      }
    }
    get().showToast('Profil silindi.', 'info');
  },

  syncProfile: async (profileId) => {
    set({ syncingProfileId: profileId });
    try {
      const result = await api.syncProfile(profileId);
      const profiles = await api.listProfiles();
      set({ profiles, lastSyncResult: result, syncingProfileId: null });
      await get().setActiveProfile(profileId);
      get().showToast(
        `Senkronizasyon tamamlandı: ${result.liveCount} kanal (${result.catchupChannelCount} geri sarılabilir), ${result.vodCount} film, ${result.seriesCount} dizi.`,
        'success',
      );
    } catch (err) {
      set({ syncingProfileId: null });
      get().showToast(`Senkronizasyon hatası: ${String(err)}`, 'error');
    }
  },

  syncEpg: async (profileId, customUrl) => {
    set({ syncingEpg: true });
    try {
      const count = await api.syncEpg(profileId, customUrl);
      set({ syncingEpg: false });
      await get().loadLiveChannels();
      if (get().selectedChannelForEpg) {
        await get().selectChannelForEpg(get().selectedChannelForEpg, false);
      }
      get().showToast(`EPG güncellendi: ${count.toLocaleString('tr-TR')} program yüklendi.`, 'success');
    } catch (err) {
      set({ syncingEpg: false });
      get().showToast(`EPG hatası: ${String(err)}`, 'error');
    }
  },

  updateProfileOffset: async (profileId, offsetMinutes) => {
    await api.updateProfileOffset(profileId, offsetMinutes);
    const profiles = await api.listProfiles();
    set({ profiles });
    get().showToast(`EPG / Catch-up saat ofseti ${offsetMinutes} dk olarak güncellendi.`, 'success');
  },

  loadLiveChannels: async () => {
    const {
      activeProfileId,
      selectedLiveCategory,
      liveSearch,
      liveOnlyFavorites,
      liveOnlyCatchup,
    } = get();
    if (!activeProfileId) return;
    const seq = ++liveReqSeq;
    try {
      const channels = await api.listChannels({
        profileId: activeProfileId,
        categoryId: selectedLiveCategory === 'ALL' ? null : selectedLiveCategory,
        search: liveSearch || null,
        onlyFavorites: liveOnlyFavorites,
        onlyCatchup: liveOnlyCatchup,
      });
      if (seq === liveReqSeq) {
        set({ channels });
      }
    } catch (err) {
      console.error(err);
    }
  },

  setSelectedLiveCategory: (catId) => {
    if (liveSearchTimer) {
      clearTimeout(liveSearchTimer);
      liveSearchTimer = null;
    }
    set({ selectedLiveCategory: catId });
    void get().loadLiveChannels();
  },
  setLiveSearch: (q) => {
    set({ liveSearch: q });
    if (liveSearchTimer) clearTimeout(liveSearchTimer);
    liveSearchTimer = setTimeout(() => {
      liveSearchTimer = null;
      void get().loadLiveChannels();
    }, 180);
  },
  setLiveOnlyFavorites: (v) => {
    set({ liveOnlyFavorites: v });
    void get().loadLiveChannels();
  },
  setLiveOnlyCatchup: (v) => {
    set({ liveOnlyCatchup: v });
    void get().loadLiveChannels();
  },

  selectChannelForEpg: async (channel, forceRefresh = false) => {
    if (!channel) {
      set({ selectedChannelForEpg: null, channelEpg: [], loadingEpg: false });
      return;
    }
    set({ selectedChannelForEpg: channel, loadingEpg: true });
    try {
      const epg = await api.getChannelEpg(
        channel.profileId,
        channel.id,
        Math.max(3, channel.catchupDays || 3),
        forceRefresh,
      );
      set({ channelEpg: epg, loadingEpg: false });
    } catch {
      set({ channelEpg: [], loadingEpg: false });
    }
  },

  loadVodItems: async (append = false) => {
    const {
      activeProfileId,
      selectedVodCategory,
      vodSearch,
      vodOnlyFavorites,
      vodSort,
      vodItems,
    } = get();
    if (!activeProfileId) return;
    const seq = ++vodReqSeq;
    const pageSize = 180;
    const offset = append ? vodItems.length : 0;
    try {
      const batch = await api.listVodItems({
        profileId: activeProfileId,
        categoryId: selectedVodCategory === 'ALL' ? null : selectedVodCategory,
        search: vodSearch || null,
        onlyFavorites: vodOnlyFavorites,
        sortBy: vodSort,
        limit: pageSize,
        offset,
      });
      if (seq === vodReqSeq) {
        set({
          vodItems: append ? [...get().vodItems, ...batch] : batch,
          vodHasMore: batch.length === pageSize,
        });
      }
    } catch (err) {
      console.error(err);
    }
  },

  setSelectedVodCategory: (catId) => {
    if (vodSearchTimer) {
      clearTimeout(vodSearchTimer);
      vodSearchTimer = null;
    }
    set({ selectedVodCategory: catId });
    void get().loadVodItems(false);
  },
  setVodSearch: (q) => {
    set({ vodSearch: q });
    if (vodSearchTimer) clearTimeout(vodSearchTimer);
    vodSearchTimer = setTimeout(() => {
      vodSearchTimer = null;
      void get().loadVodItems(false);
    }, 200);
  },
  setVodOnlyFavorites: (v) => {
    set({ vodOnlyFavorites: v });
    void get().loadVodItems(false);
  },
  setVodSort: (sort) => {
    set({ vodSort: sort });
    void get().loadVodItems(false);
  },
  setSelectedVod: (vod) => set({ selectedVod: vod }),
  openVodDetail: async (vod) => {
    set({ selectedVod: vod, selectedVodDetail: null, loadingVodDetail: true });
    try {
      const detail = await api.getVodDetail(vod.profileId, vod.streamId);
      set({
        selectedVod: detail.vod,
        selectedVodDetail: detail,
        loadingVodDetail: false,
      });
    } catch {
      set({ loadingVodDetail: false });
    }
  },
  closeVodDetail: () =>
    set({ selectedVod: null, selectedVodDetail: null, loadingVodDetail: false }),

  loadSeriesItems: async (append = false) => {
    const {
      activeProfileId,
      selectedSeriesCategory,
      seriesSearch,
      seriesOnlyFavorites,
      seriesSort,
      seriesItems,
    } = get();
    if (!activeProfileId) return;
    const seq = ++seriesReqSeq;
    const pageSize = 180;
    const offset = append ? seriesItems.length : 0;
    try {
      const batch = await api.listSeriesItems({
        profileId: activeProfileId,
        categoryId: selectedSeriesCategory === 'ALL' ? null : selectedSeriesCategory,
        search: seriesSearch || null,
        onlyFavorites: seriesOnlyFavorites,
        sortBy: seriesSort,
        limit: pageSize,
        offset,
      });
      if (seq === seriesReqSeq) {
        set({
          seriesItems: append ? [...get().seriesItems, ...batch] : batch,
          seriesHasMore: batch.length === pageSize,
        });
      }
    } catch (err) {
      console.error(err);
    }
  },

  setSelectedSeriesCategory: (catId) => {
    if (seriesSearchTimer) {
      clearTimeout(seriesSearchTimer);
      seriesSearchTimer = null;
    }
    set({ selectedSeriesCategory: catId });
    void get().loadSeriesItems(false);
  },
  setSeriesSearch: (q) => {
    set({ seriesSearch: q });
    if (seriesSearchTimer) clearTimeout(seriesSearchTimer);
    seriesSearchTimer = setTimeout(() => {
      seriesSearchTimer = null;
      void get().loadSeriesItems(false);
    }, 200);
  },
  setSeriesOnlyFavorites: (v) => {
    set({ seriesOnlyFavorites: v });
    void get().loadSeriesItems(false);
  },
  setSeriesSort: (sort) => {
    set({ seriesSort: sort });
    void get().loadSeriesItems(false);
  },

  toggleCategoryHidden: async (kind, categoryId) => {
    const { activeProfileId, hiddenCategories } = get();
    if (!activeProfileId) return;
    const alreadyHidden = hiddenCategories.some(
      (h) => h.kind === kind && h.categoryId === categoryId,
    );
    await api.setCategoryHidden(activeProfileId, kind, categoryId, !alreadyHidden);
    const updated = await api.listHiddenCategories(activeProfileId);
    set({ hiddenCategories: updated });
    get().showToast(
      alreadyHidden ? 'Kategori tekrar görünür yapıldı.' : 'Kategori gizlendi.',
      'info',
    );
  },

  unlockParentalPin: (pin) => {
    const configured = get().settings.parentalPin;
    if (!configured || pin === configured) {
      set({ pinUnlocked: true });
      get().showToast('Ebeveyn kilidi açıldı.', 'success');
      return true;
    }
    get().showToast('PIN kodu hatalı.', 'error');
    return false;
  },

  lockParentalPin: () => {
    set({ pinUnlocked: false });
    get().showToast('Ebeveyn kilidi kilitlendi.', 'info');
  },

  setMultiViewLayout: (layout) => {
    const { activeProfileId, multiViewSlots } = get();
    set({ multiViewLayout: layout });
    if (activeProfileId) {
      localStorage.setItem(
        `fluxiptv_multiview_${activeProfileId}`,
        JSON.stringify({ layout, slots: multiViewSlots }),
      );
    }
  },

  setMultiViewSlot: (index, channel) => {
    const { activeProfileId, multiViewLayout, multiViewSlots } = get();
    const next = [...multiViewSlots];
    next[index] = channel;
    set({
      multiViewSlots: next,
      ...(channel ? { multiViewAudioSlot: index } : {}),
    });
    if (activeProfileId) {
      localStorage.setItem(
        `fluxiptv_multiview_${activeProfileId}`,
        JSON.stringify({ layout: multiViewLayout, slots: next }),
      );
    }
  },

  setMultiViewAudioSlot: (index) => set({ multiViewAudioSlot: index }),

  clearMultiViewSlots: () => {
    const { activeProfileId, multiViewLayout } = get();
    const empty: (Channel | null)[] = [null, null, null, null];
    set({ multiViewSlots: empty, multiViewAudioSlot: 0 });
    if (activeProfileId) {
      localStorage.setItem(
        `fluxiptv_multiview_${activeProfileId}`,
        JSON.stringify({ layout: multiViewLayout, slots: empty }),
      );
    }
    get().showToast('Çoklu ekran slotları temizlendi.', 'info');
  },

  toggleWatched: async (itemType, itemId) => {
    const { activeProfileId, selectedVod, selectedVodDetail, selectedSeriesDetail } = get();
    if (!activeProfileId) return;
    const watched = await api.toggleWatched(activeProfileId, itemType, itemId);
    if (itemType === 'vod') {
      set((s) => ({
        vodItems: s.vodItems.map((v) =>
          v.streamId === itemId
            ? { ...v, isWatched: watched, progressSec: watched ? null : v.progressSec }
            : v,
        ),
      }));
      if (selectedVod && selectedVod.streamId === itemId) {
        const nextVod = {
          ...selectedVod,
          isWatched: watched,
          progressSec: watched ? null : selectedVod.progressSec,
        };
        set({
          selectedVod: nextVod,
          selectedVodDetail: selectedVodDetail
            ? { ...selectedVodDetail, vod: nextVod }
            : null,
        });
      }
    } else if (selectedSeriesDetail) {
      set({
        selectedSeriesDetail: {
          ...selectedSeriesDetail,
          seasons: selectedSeriesDetail.seasons.map((se) => ({
            ...se,
            episodes: se.episodes.map((ep) =>
              ep.id === itemId
                ? { ...ep, isWatched: watched, progressSec: watched ? null : ep.progressSec }
                : ep,
            ),
          })),
        },
      });
    }
    await get().loadContinueWatching();
    get().showToast(watched ? 'İzlendi olarak işaretlendi.' : 'İzlendi işareti kaldırıldı.', 'info');
  },

  openSeriesDetail: async (series) => {
    set({ loadingSeriesDetail: true, selectedSeriesDetail: null });
    try {
      const detail = await api.getSeriesDetail(series.profileId, series.seriesId);
      set({ selectedSeriesDetail: detail, loadingSeriesDetail: false });
    } catch (err) {
      set({ loadingSeriesDetail: false });
      get().showToast(`Dizi detayları alınamadı: ${String(err)}`, 'error');
    }
  },

  closeSeriesDetail: () => set({ selectedSeriesDetail: null }),

  loadContinueWatching: async () => {
    const { activeProfileId } = get();
    if (!activeProfileId) return;
    try {
      const list = await api.listContinueWatching(activeProfileId);
      set({ continueWatching: list });
    } catch (err) {
      console.error(err);
    }
  },

  removeContinueWatching: async (id) => {
    const target = get().continueWatching.find((w) => w.id === id);
    await api.removeWatchProgress(id);
    await Promise.all([
      get().loadContinueWatching(),
      get().loadVodItems(),
      get().loadSeriesItems(false),
    ]);

    if (target) {
      const { selectedVod, selectedVodDetail, selectedSeriesDetail } = get();
      if (
        selectedVod &&
        (selectedVod.streamId === target.itemId || selectedVod.streamUrl === target.streamUrl)
      ) {
        const clearedVod = { ...selectedVod, progressSec: null, durationSec: null };
        set({
          selectedVod: clearedVod,
          selectedVodDetail: selectedVodDetail
            ? { ...selectedVodDetail, vod: clearedVod }
            : null,
        });
      }
      if (selectedSeriesDetail && target.itemType === 'episode') {
        const sameSeries =
          !target.seriesId || target.seriesId === selectedSeriesDetail.series.seriesId;
        if (sameSeries) {
          try {
            const detail = await api.getSeriesDetail(
              selectedSeriesDetail.series.profileId,
              selectedSeriesDetail.series.seriesId,
            );
            set({ selectedSeriesDetail: detail });
          } catch {
            set({
              selectedSeriesDetail: {
                ...selectedSeriesDetail,
                series: {
                  ...selectedSeriesDetail.series,
                  progressSec: null,
                  durationSec: null,
                  continueLabel: null,
                },
                seasons: selectedSeriesDetail.seasons.map((s) => ({
                  ...s,
                  episodes: s.episodes.map((ep) =>
                    ep.id === target.itemId || ep.streamUrl === target.streamUrl
                      ? { ...ep, progressSec: null, totalDurationSec: null }
                      : ep,
                  ),
                })),
              },
            });
          }
        }
      }
    }
    get().showToast('İzleme konumu sıfırlandı.', 'info');
  },

  toggleFavorite: async (kind, itemId) => {
    try {
      const nextFav = await api.toggleFavorite(kind, itemId);
      if (kind === 'live') {
        set((s) => ({
          channels: s.channels.map((c) =>
            c.id === itemId ? { ...c, isFavorite: nextFav } : c,
          ),
        }));
      } else if (kind === 'vod') {
        set((s) => ({
          vodItems: s.vodItems.map((v) =>
            v.id === itemId ? { ...v, isFavorite: nextFav } : v,
          ),
        }));
      } else {
        set((s) => ({
          seriesItems: s.seriesItems.map((sr) =>
            sr.id === itemId ? { ...sr, isFavorite: nextFav } : sr,
          ),
        }));
      }
    } catch (err) {
      get().showToast(`Favori güncellenemedi: ${String(err)}`, 'error');
    }
  },

  // ─── Playback & DVR Actions ──────────────────────────────────────────────

  playLiveChannel: async (channel) => {
    const { settings, profiles, activeMedia, isRecording } = get();
    if (isRecording) {
      await get().stopRecording();
    }
    const prevCh =
      activeMedia?.channel && activeMedia.channel.id !== channel.id
        ? activeMedia.channel
        : get().previousChannel;

    const profile = profiles.find((p) => p.id === channel.profileId);
    const media: ActiveMedia = {
      mode: 'live',
      title: channel.name,
      subtitle: channel.currentProgram?.title ?? 'Canlı Yayın',
      streamUrl: channel.streamUrl,
      poster: channel.logo,
      profileId: channel.profileId,
      channel,
      userAgent: profile?.userAgent || settings.defaultUserAgent,
    };

    set({ activeMedia: media, previousChannel: prevCh, isPlayerOpen: true });
    void get().selectChannelForEpg(channel, false);

    if (isTauriRuntime()) {
      void api
        .saveWatchProgress({
          profileId: channel.profileId,
          itemType: 'live',
          itemId: channel.streamId,
          title: channel.name,
          subtitle: channel.currentProgram?.title ?? 'Canlı TV',
          poster: channel.logo ?? null,
          streamUrl: channel.streamUrl,
          positionSec: 0,
          durationSec: 0,
        })
        .then(() => get().loadContinueWatching())
        .catch(() => {});
    }

    let playUrl = channel.streamUrl;
    if (isTauriRuntime()) {
      try {
        const bridged = await api.streamBridgePrepare({
          url: channel.streamUrl,
          userAgent: media.userAgent ?? null,
          consumer: 'live',
        });
        playUrl = bridged.localUrl;
      } catch {
        // Fallback to direct stream URL if local bridge is unavailable
      }
    }

    await playerEngine.load({
      url: playUrl,
      userAgent: media.userAgent,
      isLive: true,
      settings,
    });
    startProgressAutoSaver(get);
  },

  playPreviousChannel: async () => {
    const { previousChannel } = get();
    if (!previousChannel) return;
    await get().playLiveChannel(previousChannel);
  },

  zapChannel: async (delta) => {
    const { channels, activeMedia } = get();
    if (!activeMedia?.channel || channels.length < 2) return;
    const idx = channels.findIndex((c) => c.id === activeMedia.channel?.id);
    if (idx === -1) return;
    const nextIdx = (idx + delta + channels.length) % channels.length;
    await get().playLiveChannel(channels[nextIdx]);
  },

  retryActiveMedia: async () => {
    const { activeMedia, settings, player } = get();
    if (!activeMedia) return;
    const isLive = activeMedia.mode === 'live';
    let playUrl = activeMedia.streamUrl;
    if (isLive && isTauriRuntime()) {
      try {
        await api.streamBridgeStop();
        const bridged = await api.streamBridgePrepare({
          url: activeMedia.streamUrl,
          userAgent: activeMedia.userAgent ?? null,
          consumer: 'live',
        });
        playUrl = bridged.localUrl;
      } catch {
        // Fallback to direct URL
      }
    }
    await playerEngine.load({
      url: playUrl,
      userAgent: activeMedia.userAgent,
      startSec: !isLive && player.timePos > 5 ? player.timePos : activeMedia.resumeSec,
      isLive,
      settings,
    });
  },

  startRecording: async () => {
    const { activeMedia } = get();
    if (!activeMedia) return;
    try {
      const path = await api.mpvStartRecording(activeMedia.title);
      set({ isRecording: true, recordingStartedAt: Math.floor(Date.now() / 1000) });
      get().showToast(`Kayıt başlatıldı: ${path}`, 'success');
    } catch (err) {
      get().showToast(`Kayıt başlatılamadı: ${String(err)}`, 'error');
    }
  },

  stopRecording: async () => {
    try {
      const saved = await api.mpvStopRecording();
      set({ isRecording: false, recordingStartedAt: null });
      if (saved) {
        get().showToast(`Kayıt tamamlandı: ${saved}`, 'success');
      }
    } catch {
      set({ isRecording: false, recordingStartedAt: null });
    }
  },

  setIsMiniPlayer: (mini) => set({ isMiniPlayer: mini }),

  playCatchupProgram: async (channel, program, seekOffsetSec = 0) => {
    const { settings, profiles } = get();
    const profile = profiles.find((p) => p.id === channel.profileId);
    try {
      const resolved = await api.resolveCatchup({
        profileId: channel.profileId,
        channelId: channel.id,
        startTs: program.startTs,
        endTs: program.endTs,
        seekOffsetSec,
        exactStart: seekOffsetSec > 0,
      });

      const aligned = minuteAlignedCatchup(
        resolved.protocol,
        resolved.startTs,
        profile?.epgOffsetMinutes ?? 0,
      );

      const media: ActiveMedia = {
        mode: 'catchup',
        title: `${channel.name} — ${program.title}`,
        subtitle: `Tekrar Oynatma (${resolved.protocol.toUpperCase()})`,
        streamUrl: resolved.url,
        poster: channel.logo,
        profileId: channel.profileId,
        channel,
        catchupProgram: program,
        catchupResolved: { ...resolved, startTs: aligned.streamStart },
        userAgent: profile?.userAgent || settings.defaultUserAgent,
      };

      set({ activeMedia: media, isPlayerOpen: true });
      if (isTauriRuntime()) {
        await api.streamBridgeStop().catch(() => {});
      }
      const isTsStream = !/\.m3u8(\?|$)/i.test(resolved.url);
      await playerEngine.load({
        url: resolved.url,
        userAgent: media.userAgent,
        startSec: !isTsStream && aligned.seekSec > 1 ? aligned.seekSec : undefined,
        isLive: false,
        settings,
      });
      startProgressAutoSaver(get);
    } catch (err) {
      get().showToast(`Tekrar oynatma başlatılamadı: ${String(err)}`, 'error');
    }
  },

  playTimeshiftAtClock: async (channel, targetUnixTs) => {
    const hasArchive = Boolean(
      channel.tvArchive || channel.catchupDays > 0 || channel.catchupType,
    );
    if (!hasArchive) {
      get().showToast('Bu kanal Timeshift (geri sarma) desteklemiyor.', 'info');
      return;
    }

    const now = Math.floor(Date.now() / 1000);
    // If target clock is within 20s of live edge, jump straight to live
    if (targetUnixTs >= now - 20) {
      await get().playLiveChannel(channel);
      return;
    }

    const maxBackDays = Math.max(1, channel.catchupDays || 7);
    const earliestAllowed = now - maxBackDays * 86400;
    const rawClamped = Math.max(earliestAllowed, Math.min(now - 25, Math.floor(targetUnixTs)));

    const { channelEpg, settings, profiles, activeMedia, player } = get();
    const profile = profiles.find((p) => p.id === channel.profileId);
    const isXtreamMinuteBased =
      (profile?.sourceType === 'xtream' && channel.tvArchive) ||
      channel.catchupType?.toLowerCase() === 'xc';

    // Xtream `/timeshift/.../YYYY-MM-DD:HH-mm/` has 1-minute resolution: snap to the nearest
    // exact minute so the requested stream, server archive, and displayed clock stay 100% aligned.
    const clampedStart = isXtreamMinuteBased
      ? Math.max(
          earliestAllowed,
          Math.min(now - 60, Math.round(rawClamped / 60) * 60),
        )
      : rawClamped;

    const matchingProg =
      channelEpg.find((p) => p.startTs <= clampedStart && p.endTs > clampedStart) ?? null;
    const endTs = matchingProg
      ? Math.min(matchingProg.endTs, now)
      : Math.min(clampedStart + 7200, now);

    const currentWindow = activeMedia?.catchupResolved;
    const currentIsHls = Boolean(activeMedia?.streamUrl && /\.m3u8(\?|$)/i.test(activeMedia.streamUrl));
    if (
      activeMedia?.mode === 'catchup' &&
      activeMedia.channel?.id === channel.id &&
      currentWindow &&
      clampedStart >= currentWindow.startTs &&
      clampedStart < currentWindow.endTs - 2
    ) {
      const offset = clampedStart - currentWindow.startTs;
      const inLocalCache =
        offset >= Math.max(0, player.timePos - 45) &&
        offset <= player.timePos + Math.max(0, player.stats.cacheDurationSec - 2) &&
        Math.abs(offset - player.timePos) <= 60;
      // Only seek locally inside HLS streams or already-buffered RAM cache;
      // on Xtream `.ts` pipes, always request a fresh server-side timeshift at the clicked minute.
      if ((currentIsHls && player.duration > 5 && offset <= player.duration + 2) || inLocalCache) {
        await playerEngine.seekAbsolute(offset);
        return;
      }
    }

    try {
      const resolved = await api.resolveCatchup({
        profileId: channel.profileId,
        channelId: channel.id,
        startTs: clampedStart,
        endTs: Math.max(clampedStart + 120, endTs),
        seekOffsetSec: 0,
        exactStart: true,
      });

      const aligned = minuteAlignedCatchup(
        resolved.protocol,
        clampedStart,
        profile?.epgOffsetMinutes ?? 0,
      );
      const windowEnd = Math.max(clampedStart + 120, endTs);
      const isTsStream = !/\.m3u8(\?|$)/i.test(resolved.url);

      const media: ActiveMedia = {
        mode: 'catchup',
        title: matchingProg ? `${channel.name} — ${matchingProg.title}` : channel.name,
        subtitle: matchingProg
          ? `Timeshift • ${matchingProg.title}`
          : 'Saat Bazlı Timeshift Oynatma',
        streamUrl: resolved.url,
        poster: channel.logo,
        profileId: channel.profileId,
        channel,
        catchupProgram: matchingProg,
        catchupResolved: {
          ...resolved,
          startTs: aligned.streamStart,
          endTs: windowEnd,
        },
        userAgent: profile?.userAgent || settings.defaultUserAgent,
      };

      set({ activeMedia: media, isPlayerOpen: true });
      if (isTauriRuntime()) {
        await api.streamBridgeStop().catch(() => {});
      }
      await playerEngine.load({
        url: resolved.url,
        userAgent: media.userAgent,
        startSec: !isTsStream && aligned.seekSec > 1 ? aligned.seekSec : undefined,
        isLive: false,
        settings,
      });
      startProgressAutoSaver(get);
    } catch (err) {
      get().showToast(`Timeshift başlatılamadı: ${String(err)}`, 'error');
    }
  },

  startOverCurrentProgram: async () => {
    const { activeMedia, channelEpg } = get();
    const channel = activeMedia?.channel;
    if (!channel) return;

    const hasArchive = Boolean(
      channel.tvArchive || channel.catchupDays > 0 || channel.catchupType,
    );
    if (!hasArchive) {
      get().showToast('Bu kanal Timeshift desteklemiyor.', 'info');
      return;
    }

    const now = Math.floor(Date.now() / 1000);
    const current =
      channelEpg.find((p) => p.startTs <= now && p.endTs > now) ?? channel.currentProgram;

    if (!current) {
      get().showToast('Aktif program bilgisi (EPG) bulunamadı; saat seçerek geri sarabilirsiniz.', 'info');
      return;
    }

    await get().playCatchupProgram(channel, current, 0);
    get().showToast(`"${current.title}" başından başlatılıyor...`, 'success');
  },

  returnToLive: async () => {
    const { activeMedia } = get();
    if (!activeMedia?.channel) return;
    await get().playLiveChannel(activeMedia.channel);
    get().showToast('Canlı yayına dönüldü.', 'info');
  },

  playVod: async (vod, resumeSec) => {
    const { settings, profiles } = get();
    const profile = profiles.find((p) => p.id === vod.profileId);
    const startAt = resumeSec ?? (vod.progressSec && vod.progressSec > 10 ? vod.progressSec : 0);
    if (resumeSec === 0) {
      await clearSavedWatchProgress(get, 'vod', vod.streamId, vod.streamUrl);
    }

    const media: ActiveMedia = {
      mode: 'vod',
      title: vod.name,
      subtitle: [vod.year, vod.genre].filter(Boolean).join(' • ') || 'Film',
      streamUrl: vod.streamUrl,
      poster: vod.poster,
      profileId: vod.profileId,
      vod,
      resumeSec: startAt,
      progressItemId: vod.streamId,
      userAgent: profile?.userAgent || settings.defaultUserAgent,
    };

    set({
      activeMedia: media,
      isPlayerOpen: true,
      selectedVod: null,
      selectedVodDetail: null,
    });
    if (isTauriRuntime()) {
      await api.streamBridgeStop().catch(() => {});
    }
    await playerEngine.load({
      url: vod.streamUrl,
      userAgent: media.userAgent,
      startSec: startAt,
      isLive: false,
      settings,
    });
    startProgressAutoSaver(get);
  },

  playEpisode: async (series, episode, nextEpisode = null, resumeSec) => {
    const { settings, profiles } = get();
    const profile = profiles.find((p) => p.id === series.profileId);
    const startAt =
      resumeSec ?? (episode.progressSec && episode.progressSec > 10 ? episode.progressSec : 0);
    if (resumeSec === 0) {
      await clearSavedWatchProgress(get, 'episode', episode.id, episode.streamUrl);
      episode = { ...episode, progressSec: null, totalDurationSec: null };
    }

    const media: ActiveMedia = {
      mode: 'episode',
      title: `${series.name} — S${String(episode.seasonNum).padStart(2, '0')}E${String(
        episode.episodeNum,
      ).padStart(2, '0')}`,
      subtitle: episode.title,
      streamUrl: episode.streamUrl,
      poster: episode.thumbnail || series.poster,
      profileId: series.profileId,
      series,
      episode,
      nextEpisode,
      resumeSec: startAt,
      progressItemId: episode.id,
      progressSeriesId: series.seriesId,
      userAgent: profile?.userAgent || settings.defaultUserAgent,
    };

    set({ activeMedia: media, isPlayerOpen: true });
    if (isTauriRuntime()) {
      await api.streamBridgeStop().catch(() => {});
    }
    await playerEngine.load({
      url: episode.streamUrl,
      userAgent: media.userAgent,
      startSec: startAt,
      isLive: false,
      settings,
    });
    startProgressAutoSaver(get);
  },

  playFromWatchProgress: async (wp) => {
    const { settings, profiles, channels, vodItems } = get();
    if (wp.itemType === 'live') {
      const ch = channels.find((c) => c.streamId === wp.itemId);
      if (ch) {
        await get().playLiveChannel(ch);
        return;
      }
    }
    if (wp.itemType === 'vod') {
      const v = vodItems.find((item) => item.streamId === wp.itemId || item.streamUrl === wp.streamUrl);
      if (v) {
        await get().playVod(v, wp.positionSec);
        return;
      }
    }
    if (wp.itemType === 'episode' && wp.seriesId) {
      try {
        const detail = await api.getSeriesDetail(wp.profileId, wp.seriesId);
        const episodes = detail.seasons.flatMap((season) => season.episodes);
        const episode =
          episodes.find((item) => item.id === wp.itemId) ??
          episodes.find((item) => item.streamUrl === wp.streamUrl);
        if (episode) {
          const season = detail.seasons.find((item) =>
            item.episodes.some((ep) => ep.id === episode.id),
          );
          const nextEpisode =
            season?.episodes[season.episodes.findIndex((ep) => ep.id === episode.id) + 1] ?? null;
          await get().playEpisode(detail.series, episode, nextEpisode, wp.positionSec);
          return;
        }
      } catch {
        // Fall through and resume from the stored stream.
      }
    }
    const profile = profiles.find((p) => p.id === wp.profileId);
    const media: ActiveMedia = {
      mode: wp.itemType === 'live' ? 'live' : wp.itemType === 'episode' ? 'episode' : 'vod',
      title: wp.title,
      subtitle: wp.subtitle ?? undefined,
      streamUrl: wp.streamUrl,
      poster: wp.poster,
      profileId: wp.profileId,
      resumeSec: wp.positionSec,
      progressItemId: wp.itemId,
      progressSeriesId: wp.seriesId ?? null,
      userAgent: profile?.userAgent || settings.defaultUserAgent,
    };
    set({ activeMedia: media, isPlayerOpen: true });
    let playUrl = wp.streamUrl;
    if (isTauriRuntime()) {
      if (wp.itemType === 'live') {
        try {
          const bridged = await api.streamBridgePrepare({
            url: wp.streamUrl,
            userAgent: media.userAgent ?? null,
            consumer: 'live',
          });
          playUrl = bridged.localUrl;
        } catch {
          // Fallback
        }
      } else {
        await api.streamBridgeStop().catch(() => {});
      }
    }
    await playerEngine.load({
      url: playUrl,
      userAgent: media.userAgent,
      startSec: wp.positionSec > 10 ? wp.positionSec : 0,
      isLive: wp.itemType === 'live',
      settings,
    });
    startProgressAutoSaver(get);
  },

  persistCurrentProgress: async () => {
    const { activeMedia, player } = get();
    if (!activeMedia || !isTauriRuntime()) return;
    if (activeMedia.mode !== 'vod' && activeMedia.mode !== 'episode') return;
    if (player.timePos < 5) return;

    const itemId =
      activeMedia.progressItemId ??
      (activeMedia.mode === 'vod'
        ? activeMedia.vod?.streamId ?? activeMedia.streamUrl
        : activeMedia.episode?.id ?? activeMedia.streamUrl);

    try {
      await api.saveWatchProgress({
        profileId: activeMedia.profileId,
        itemType: activeMedia.mode === 'vod' ? 'vod' : 'episode',
        itemId,
        seriesId: activeMedia.series?.seriesId ?? activeMedia.progressSeriesId ?? null,
        title: activeMedia.title,
        subtitle: activeMedia.subtitle ?? null,
        poster: activeMedia.poster ?? null,
        streamUrl: activeMedia.streamUrl,
        positionSec: player.timePos,
        durationSec: player.duration,
      });
    } catch {
      // Non-fatal
    }
  },

  closePlayer: async () => {
    if (get().isRecording) {
      await get().stopRecording();
    }
    await get().persistCurrentProgress();
    if (progressTimer) {
      clearInterval(progressTimer);
      progressTimer = null;
    }
    const closingMedia = get().activeMedia;
    const activeTab = get().activeTab;
    await playerEngine.stop();
    if (isTauriRuntime()) {
      try {
        const win = getCurrentWindow();
        await win.setCursorVisible(true).catch(() => {});
        if (get().isFullscreen || (await win.isFullscreen().catch(() => false))) {
          await win.setFullscreen(false).catch(() => {});
        }
      } catch {
        // Ignore window restore errors
      }
      if (closingMedia?.mode !== 'live' || activeTab !== 'live') {
        await api.streamBridgeStop().catch(() => {});
      }
    }
    set({
      isPlayerOpen: false,
      activeMedia: null,
      showEpgDrawerInPlayer: false,
      isFullscreen: false,
      isMiniPlayer: false,
    });
    await Promise.all([
      get().loadContinueWatching(),
      get().loadVodItems(false),
      get().loadSeriesItems(false),
    ]);
    const detail = get().selectedSeriesDetail;
    if (detail) {
      try {
        const next = await api.getSeriesDetail(detail.series.profileId, detail.series.seriesId);
        set({ selectedSeriesDetail: next });
      } catch {
        // Keep the current detail if the refresh fails.
      }
    }
  },

  setShowEpgDrawerInPlayer: (open) => set({ showEpgDrawerInPlayer: open }),
  setIsFullscreen: (fs) => set({ isFullscreen: fs }),

  loadAiHighlights: async (forceRefresh = false) => {
    const { activeProfileId } = get();
    if (!activeProfileId || !isTauriRuntime()) return;
    set({ loadingAiHighlights: true });
    try {
      const data = await api.aiDailyHighlights(activeProfileId, forceRefresh);
      set({ aiHighlights: data, loadingAiHighlights: false });
    } catch (err) {
      set({ loadingAiHighlights: false });
      get().showToast(`AI önerileri alınamadı: ${String(err)}`, 'error');
    }
  },

  clearAiHighlights: () => set({ aiHighlights: null }),

  playAiRecommendation: async (rec) => {
    const { activeProfileId, channels, vodItems, seriesItems } = get();
    if (!activeProfileId) return;

    if (rec.kind === 'live') {
      let ch = channels.find((c) => c.id === rec.id);
      if (!ch && isTauriRuntime()) {
        const fetched = await api.listChannels({
          profileId: activeProfileId,
          search: rec.name,
        });
        ch = fetched.find((c) => c.id === rec.id) ?? fetched[0];
      }
      if (ch) {
        set({ isAiPaletteOpen: false });
        await get().playLiveChannel(ch);
        return;
      }
    } else if (rec.kind === 'vod') {
      let vod = vodItems.find((v) => v.id === rec.id);
      if (!vod && isTauriRuntime()) {
        const fetched = await api.listVodItems({
          profileId: activeProfileId,
          search: rec.name,
          limit: 30,
        });
        vod = fetched.find((v) => v.id === rec.id) ?? fetched[0];
      }
      if (vod) {
        set({ isAiPaletteOpen: false, activeTab: 'vod' });
        await get().openVodDetail(vod);
        return;
      }
    } else if (rec.kind === 'series') {
      let ser = seriesItems.find((s) => s.id === rec.id);
      if (!ser && isTauriRuntime()) {
        const fetched = await api.listSeriesItems({
          profileId: activeProfileId,
          search: rec.name,
          limit: 30,
        });
        ser = fetched.find((s) => s.id === rec.id) ?? fetched[0];
      }
      if (ser) {
        set({ isAiPaletteOpen: false, activeTab: 'series' });
        await get().openSeriesDetail(ser);
        return;
      }
    }

    get().showToast(`'${rec.name}' kataloğunuzda bulunamadı.`, 'error');
  },

  executeAiAction: async (action, recs = []) => {
    switch (action.actionType) {
      case 'set_volume': {
        if (typeof action.number === 'number') {
          const clamped = Math.max(0, Math.min(100, Math.round(action.number)));
          await playerEngine.setVolume(clamped);
          const nextSettings = { ...get().settings, volume: clamped };
          set({ settings: nextSettings });
          if (isTauriRuntime()) {
            void api.saveSettings(nextSettings);
          }
          get().showToast(`Ses seviyesi %${clamped} olarak ayarlandı.`, 'success');
        }
        break;
      }
      case 'switch_tab':
      case 'open_multiview': {
        const tab = (
          action.actionType === 'open_multiview'
            ? 'multiview'
            : action.value ?? 'home'
        ) as NavTab;
        set({ activeTab: tab, isAiPaletteOpen: false });
        break;
      }
      case 'play_live':
      case 'play_vod':
      case 'open_series': {
        const matched =
          recs.find((r) => action.targetId && r.id === action.targetId) ??
          recs.find(
            (r) =>
              action.targetName &&
              r.name.toLowerCase().includes(action.targetName.toLowerCase()),
          ) ??
          recs[0];
        if (matched) {
          await get().playAiRecommendation(matched);
        }
        break;
      }
    }
  },

  saveSettings: async (next) => {
    set({ settings: next });
    if (isTauriRuntime()) {
      await api.saveSettings(next);
    }
    await playerEngine.setDeinterlace(next.deinterlace);
    await playerEngine.setVolume(next.volume);
    get().showToast('Ayarlar kaydedildi.', 'success');
  },

  setPlayerVolume: async (volume) => {
    const clamped = Math.max(0, Math.min(130, Math.round(volume)));
    void playerEngine.setVolume(clamped);
    if (clamped > 0 && get().player.muted) {
      void playerEngine.setMuted(false);
    }
    if (volumeSaveTimer) clearTimeout(volumeSaveTimer);
    volumeSaveTimer = setTimeout(() => {
      volumeSaveTimer = null;
      const next = { ...get().settings, volume: clamped };
      set({ settings: next });
      if (isTauriRuntime()) {
        void api.saveSettings(next).catch(() => {});
      }
    }, 450);
  },

  setPlayerMuted: async (muted) => {
    await playerEngine.setMuted(muted);
  },
}));

async function clearSavedWatchProgress(
  get: () => AppStore,
  itemType: 'vod' | 'episode',
  itemId: string,
  streamUrl: string,
) {
  const matches = (row: { itemType: string; itemId: string; streamUrl: string }) =>
    row.itemType === itemType && (row.itemId === itemId || row.streamUrl === streamUrl);

  let target = get().continueWatching.find(matches);
  if (!target) {
    await get().loadContinueWatching();
    target = get().continueWatching.find(matches);
  }
  if (target) {
    await api.removeWatchProgress(target.id);
    await get().loadContinueWatching();
  }

  const detail = get().selectedSeriesDetail;
  if (itemType === 'episode' && detail) {
    useAppStore.setState({
      selectedSeriesDetail: {
        ...detail,
        series: {
          ...detail.series,
          progressSec: null,
          durationSec: null,
          continueLabel: null,
        },
        seasons: detail.seasons.map((season) => ({
          ...season,
          episodes: season.episodes.map((episode) =>
            episode.id === itemId || episode.streamUrl === streamUrl
              ? { ...episode, progressSec: null, totalDurationSec: null }
              : episode,
          ),
        })),
      },
    });
  }
}

function startProgressAutoSaver(get: () => AppStore) {
  if (progressTimer) clearInterval(progressTimer);
  progressTimer = setInterval(() => {
    void get().persistCurrentProgress();
  }, 6000);
}
