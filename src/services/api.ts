import { invoke } from '@tauri-apps/api/core';
import type {
  AiAssistantResponse,
  AiDailyHighlights,
  AiMediaInsight,
  AiTestResult,
  LocalLlmStatus,
  AppSettings,
  CatchupRequest,
  CatchupResolved,
  Category,
  Channel,
  CreateProfileInput,
  EpgGridRow,
  EpgProgram,
  HiddenCategoryEntry,
  LibmpvStatus,
  Profile,
  ProfileStats,
  ProfileSyncResult,
  SaveWatchProgressInput,
  SeriesDetail,
  SeriesItem,
  SortOrder,
  UpdateCheckResult,
  UpdateProfileInput,
  VodDetail,
  VodItem,
  WatchProgress,
} from '@/types/iptv';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
    throw new Error(`Tauri çalışma ortamı bulunamadı (${cmd})`);
  }
  return invoke<T>(cmd, args);
}

export const api = {
  // Profiles
  listProfiles: () => call<Profile[]>('list_profiles'),
  createProfile: (input: CreateProfileInput) =>
    call<Profile>('create_profile', { input }),
  updateProfile: (input: UpdateProfileInput) =>
    call<Profile>('update_profile', { input }),
  deleteProfile: (profileId: string) =>
    call<void>('delete_profile', { profileId }),
  updateProfileOffset: (profileId: string, offsetMinutes: number) =>
    call<void>('update_profile_offset', { profileId, offsetMinutes }),
  createDemoProfile: () => call<Profile>('create_demo_profile'),

  // Sync
  syncProfile: (profileId: string) =>
    call<ProfileSyncResult>('sync_profile', { profileId }),
  syncEpg: (profileId: string, customEpgUrl?: string) =>
    call<number>('sync_epg', { profileId, customEpgUrl }),

  // Categories & Live TV
  getProfileStats: (profileId: string) =>
    call<ProfileStats>('get_profile_stats', { profileId }),
  listCategories: (profileId: string, kind: 'live' | 'vod' | 'series') =>
    call<Category[]>('list_categories', { profileId, kind }),
  listChannels: (params: {
    profileId: string;
    categoryId?: string | null;
    search?: string | null;
    onlyFavorites?: boolean;
    onlyCatchup?: boolean;
  }) =>
    call<Channel[]>('list_channels', {
      profileId: params.profileId,
      categoryId: params.categoryId ?? null,
      search: params.search ?? null,
      onlyFavorites: params.onlyFavorites ?? false,
      onlyCatchup: params.onlyCatchup ?? false,
    }),

  // EPG & Catch-up
  getChannelEpg: (
    profileId: string,
    channelId: string,
    daysBack?: number,
    forceRefresh?: boolean,
  ) =>
    call<EpgProgram[]>('get_channel_epg', {
      profileId,
      channelId,
      daysBack: daysBack ?? null,
      forceRefresh: forceRefresh ?? false,
    }),
  resolveCatchup: (request: CatchupRequest) =>
    call<CatchupResolved>('resolve_catchup', { request }),

  // VOD & Series
  listVodItems: (params: {
    profileId: string;
    categoryId?: string | null;
    search?: string | null;
    onlyFavorites?: boolean;
    sortBy?: SortOrder;
    limit?: number;
    offset?: number;
  }) =>
    call<VodItem[]>('list_vod_items', {
      profileId: params.profileId,
      categoryId: params.categoryId ?? null,
      search: params.search ?? null,
      onlyFavorites: params.onlyFavorites ?? false,
      sortBy: params.sortBy ?? 'recent',
      limit: params.limit ?? 300,
      offset: params.offset ?? 0,
    }),
  getVodDetail: (profileId: string, streamId: string) =>
    call<VodDetail>('get_vod_detail', { profileId, streamId }),
  checkLibmpvFiles: () => call<LibmpvStatus>('check_libmpv_files'),
  mpvStartRecording: (channelName: string) =>
    call<string>('mpv_start_recording', { channelName }),
  mpvStopRecording: () => call<string | null>('mpv_stop_recording'),
  toggleWatched: (profileId: string, itemType: 'vod' | 'episode', itemId: string) =>
    call<boolean>('toggle_watched', { profileId, itemType, itemId }),
  setCategoryHidden: (
    profileId: string,
    kind: 'live' | 'vod' | 'series',
    categoryId: string,
    hidden: boolean,
  ) => call<void>('set_category_hidden', { profileId, kind, categoryId, hidden }),
  listHiddenCategories: (profileId: string) =>
    call<HiddenCategoryEntry[]>('list_hidden_categories', { profileId }),
  getEpgGrid: (params: {
    profileId: string;
    categoryId?: string | null;
    fromTs: number;
    toTs: number;
    limit?: number;
  }) =>
    call<EpgGridRow[]>('get_epg_grid', {
      profileId: params.profileId,
      categoryId: params.categoryId ?? null,
      fromTs: params.fromTs,
      toTs: params.toTs,
      limit: params.limit ?? 50,
    }),
  exportBackup: (filePath: string) => call<number>('export_backup', { filePath }),
  importBackup: (filePath: string) => call<number>('import_backup', { filePath }),

  // Direct native libmpv engine commands
  mpvInit: (params: {
    hwdec: string;
    deinterlace: boolean;
    volume: number;
    autoReconnect: boolean;
    cacheMb: number;
    diskCache: boolean;
  }) => call<void>('mpv_init', params),
  mpvLoad: (params: {
    url: string;
    userAgent?: string | null;
    startSec?: number | null;
    deinterlace: boolean;
  }) => call<void>('mpv_load', params),
  mpvCommand: (args: string[]) => call<void>('mpv_command', { args }),
  mpvSetProperty: (name: string, value: string) =>
    call<void>('mpv_set_property', { name, value }),
  mpvStop: () => call<void>('mpv_stop'),
  streamBridgePrepare: (params: {
    url: string;
    userAgent?: string | null;
    consumer: 'preview' | 'live';
  }) =>
    call<{
      sessionId: number;
      localUrl: string;
      streamKind: 'ts' | 'hls';
      reused: boolean;
    }>('stream_bridge_prepare', {
      url: params.url,
      userAgent: params.userAgent ?? null,
      consumer: params.consumer,
    }),
  streamBridgeReleasePreview: (sessionId?: number | null) =>
    call<void>('stream_bridge_release_preview', { sessionId: sessionId ?? null }),
  streamBridgeStop: () => call<void>('stream_bridge_stop'),
  appAudioMuted: () => call<boolean | null>('app_audio_muted'),
  setAppAudioMuted: (muted: boolean) => call<void>('set_app_audio_muted', { muted }),
  mpvGetState: (includeDetails = false) =>
    call<{
      initialized: boolean;
      paused: boolean;
      buffering: boolean;
      idleActive: boolean;
      timePos: number;
      duration: number;
      volume: number;
      muted: boolean;
      speed: number;
      width: number;
      height: number;
      fps: number;
      videoCodec: string;
      audioCodec: string;
      videoBitrateKbps: number;
      cacheDurationSec: number;
      hwdecCurrent: string;
      tracks: Array<{
        id: number;
        type: 'audio' | 'sub' | 'video';
        title?: string | null;
        lang?: string | null;
        codec?: string | null;
        selected: boolean;
      }>;
      lastError?: string | null;
    }>('mpv_get_state', { includeDetails }),
  listSeriesItems: (params: {
    profileId: string;
    categoryId?: string | null;
    search?: string | null;
    onlyFavorites?: boolean;
    sortBy?: SortOrder;
    limit?: number;
    offset?: number;
  }) =>
    call<SeriesItem[]>('list_series_items', {
      profileId: params.profileId,
      categoryId: params.categoryId ?? null,
      search: params.search ?? null,
      onlyFavorites: params.onlyFavorites ?? false,
      sortBy: params.sortBy ?? 'recent',
      limit: params.limit ?? 300,
      offset: params.offset ?? 0,
    }),
  getSeriesDetail: (profileId: string, seriesId: string) =>
    call<SeriesDetail>('get_series_detail', { profileId, seriesId }),

  // Favorites & Continue Watching
  toggleFavorite: (kind: 'live' | 'vod' | 'series', itemId: string) =>
    call<boolean>('toggle_favorite', { kind, itemId }),
  saveWatchProgress: (input: SaveWatchProgressInput) =>
    call<void>('save_watch_progress', { input }),
  listContinueWatching: (profileId: string, itemType?: string) =>
    call<WatchProgress[]>('list_continue_watching', {
      profileId,
      itemType: itemType ?? null,
    }),
  removeWatchProgress: (id: string) =>
    call<void>('remove_watch_progress', { id }),

  // Settings
  getSettings: () => call<AppSettings>('get_settings'),
  saveSettings: (settings: AppSettings) =>
    call<void>('save_settings', { settings }),

  // AI Assistant, Media Insights & Daily Highlights
  aiTestConnection: (params: {
    provider: string;
    apiKey?: string | null;
    model: string;
    baseUrl?: string | null;
  }) =>
    call<AiTestResult>('ai_test_connection', {
      provider: params.provider,
      apiKey: params.apiKey ?? null,
      model: params.model,
      baseUrl: params.baseUrl ?? null,
    }),
  localLlmStatus: () => call<LocalLlmStatus>('local_llm_status'),
  localLlmPrepare: () => call<LocalLlmStatus>('local_llm_prepare'),
  aiAssistantQuery: (profileId: string, query: string) =>
    call<AiAssistantResponse>('ai_assistant_query', { profileId, query }),
  aiEnrichMedia: (params: {
    profileId?: string | null;
    title: string;
    kind: 'vod' | 'series';
    year?: string | null;
    genre?: string | null;
    existingPlot?: string | null;
    rating?: string | null;
    director?: string | null;
    cast?: string | null;
    duration?: string | null;
  }) =>
    call<AiMediaInsight>('ai_enrich_media', {
      profileId: params.profileId ?? null,
      title: params.title,
      kind: params.kind,
      year: params.year ?? null,
      genre: params.genre ?? null,
      existingPlot: params.existingPlot ?? null,
      rating: params.rating ?? null,
      director: params.director ?? null,
      cast: params.cast ?? null,
      duration: params.duration ?? null,
    }),
  aiDailyHighlights: (profileId: string, forceRefresh = false) =>
    call<AiDailyHighlights>('ai_daily_highlights', { profileId, forceRefresh }),
  aiClearCache: () => call<void>('ai_clear_cache'),

  checkForUpdate: () => call<UpdateCheckResult>('check_for_update'),
  installUpdate: () => call<void>('install_update'),
  trailerEmbedSrc: (videoId: string) =>
    call<string>('trailer_embed_src', { videoId }),
};
