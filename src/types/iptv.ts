export interface XtreamAccountInfo {
  status: string;
  expDate?: string | null;
  isTrial?: string | null;
  activeCons?: string | null;
  maxConnections?: string | null;
  serverTimezone?: string | null;
}

export interface Profile {
  id: string;
  name: string;
  sourceType: 'xtream' | 'm3u_url' | 'm3u_file' | string;
  serverUrl?: string | null;
  username?: string | null;
  password?: string | null;
  m3uUrl?: string | null;
  epgUrl?: string | null;
  userAgent: string;
  epgOffsetMinutes: number;
  streamFormat: 'ts' | 'm3u8' | string;
  accountInfo?: XtreamAccountInfo | null;
  lastSyncedAt?: number | null;
  createdAt: number;
}

export interface CreateProfileInput {
  name: string;
  sourceType: 'xtream' | 'm3u_url' | 'm3u_file';
  serverUrl?: string;
  username?: string;
  password?: string;
  m3uUrl?: string;
  epgUrl?: string;
  userAgent?: string;
  epgOffsetMinutes?: number;
  streamFormat?: 'ts' | 'm3u8';
}

export interface UpdateProfileInput extends CreateProfileInput {
  id: string;
}

export interface Category {
  id: string;
  profileId: string;
  categoryId: string;
  name: string;
  kind: 'live' | 'vod' | 'series' | string;
  sortOrder: number;
  itemCount: number;
}

export interface EpgProgram {
  id: string;
  profileId: string;
  channelEpgId: string;
  streamId?: string | null;
  title: string;
  description?: string | null;
  startTs: number;
  endTs: number;
  hasArchive: boolean;
  lang?: string | null;
}

export interface Channel {
  id: string;
  profileId: string;
  streamId: string;
  name: string;
  categoryId: string;
  logo?: string | null;
  streamUrl: string;
  epgChannelId?: string | null;
  tvArchive: boolean;
  tvArchiveDuration: number;
  catchupType?: string | null;
  catchupSource?: string | null;
  catchupDays: number;
  isFavorite: boolean;
  num: number;
  currentProgram?: EpgProgram | null;
  nextProgram?: EpgProgram | null;
}

export interface VodItem {
  id: string;
  profileId: string;
  streamId: string;
  name: string;
  categoryId: string;
  poster?: string | null;
  streamUrl: string;
  containerExt?: string | null;
  rating?: string | null;
  year?: string | null;
  plot?: string | null;
  cast?: string | null;
  director?: string | null;
  genre?: string | null;
  duration?: string | null;
  addedAt?: string | null;
  isFavorite: boolean;
  isWatched: boolean;
  progressSec?: number | null;
  durationSec?: number | null;
}

export interface SeriesItem {
  id: string;
  profileId: string;
  seriesId: string;
  name: string;
  categoryId: string;
  poster?: string | null;
  rating?: string | null;
  year?: string | null;
  plot?: string | null;
  cast?: string | null;
  director?: string | null;
  genre?: string | null;
  lastModified?: string | null;
  isFavorite: boolean;
  progressSec?: number | null;
  durationSec?: number | null;
  continueLabel?: string | null;
}

export interface Episode {
  id: string;
  episodeNum: number;
  seasonNum: number;
  title: string;
  plot?: string | null;
  duration?: string | null;
  durationSecs?: number | null;
  thumbnail?: string | null;
  containerExt: string;
  streamUrl: string;
  isWatched: boolean;
  progressSec?: number | null;
  totalDurationSec?: number | null;
}

export interface Season {
  seasonNumber: number;
  name: string;
  episodes: Episode[];
}

export interface VodDetail {
  vod: VodItem;
  backdrop?: string | null;
  youtubeTrailer?: string | null;
}

export interface SeriesDetail {
  series: SeriesItem;
  backdrop?: string | null;
  youtubeTrailer?: string | null;
  seasons: Season[];
}

export interface LibmpvStatus {
  wrapperFound: boolean;
  libmpvFound: boolean;
  exeDir: string;
}

export interface ProfileStats {
  liveCount: number;
  timeshiftCount: number;
  vodCount: number;
  seriesCount: number;
}

export interface EpgGridRow {
  channel: Channel;
  programs: EpgProgram[];
}

export interface HiddenCategoryEntry {
  kind: string;
  categoryId: string;
}

export type SortOrder = 'recent' | 'rating_desc' | 'year_desc' | 'name_asc' | 'name_desc';

export interface WatchProgress {
  id: string;
  profileId: string;
  itemType: 'live' | 'vod' | 'episode' | string;
  itemId: string;
  seriesId?: string | null;
  title: string;
  subtitle?: string | null;
  poster?: string | null;
  streamUrl: string;
  positionSec: number;
  durationSec: number;
  updatedAt: number;
}

export interface SaveWatchProgressInput {
  profileId: string;
  itemType: 'live' | 'vod' | 'episode';
  itemId: string;
  seriesId?: string | null;
  title: string;
  subtitle?: string | null;
  poster?: string | null;
  streamUrl: string;
  positionSec: number;
  durationSec: number;
}

export interface CatchupRequest {
  profileId: string;
  channelId: string;
  startTs: number;
  endTs: number;
  seekOffsetSec?: number;
  exactStart?: boolean;
}

export interface CatchupResolved {
  url: string;
  protocol: string;
  startTs: number;
  endTs: number;
  durationSec: number;
  supportsSeek: boolean;
}

export interface ProfileSyncResult {
  profileId: string;
  liveCount: number;
  catchupChannelCount: number;
  vodCount: number;
  seriesCount: number;
  epgProgramCount: number;
  detectedEpgUrl?: string | null;
}

export type AppTheme = 'aurora' | 'midnight' | 'oled' | 'cinema';
export type AiProvider = 'local' | 'gemini' | 'openai' | 'openrouter' | 'ollama';

export interface AppSettings {
  hwdec: 'auto-safe' | 'd3d11va' | 'vaapi' | 'nvdec' | 'no' | string;
  deinterlace: boolean;
  timeshiftCacheMb: number;
  timeshiftDiskCache: boolean;
  catchupPreBufferMin: number;
  catchupPostBufferMin: number;
  defaultUserAgent: string;
  autoReconnect: boolean;
  volume: number;
  recordingDir?: string | null;
  parentalPin?: string | null;
  lockedCategories?: string[];
  theme?: AppTheme | string;
  ambientGlow?: boolean;
  aiProvider?: AiProvider | string;
  aiApiKey?: string | null;
  aiModel?: string;
  aiBaseUrl?: string | null;
}

export interface AiTestResult {
  ok: boolean;
  message: string;
  models: string[];
}

export interface LocalLlmStatus {
  ready: boolean;
  runtimeFound: boolean;
  modelPresent: boolean;
  downloading: boolean;
  loaded: boolean;
  progress: number;
  message: string;
  modelLabel?: string;
}

export interface AiRecommendation {
  kind: 'live' | 'vod' | 'series' | string;
  id: string;
  name: string;
  poster?: string | null;
  subtitle?: string | null;
  reason: string;
  badge?: string | null;
  rating?: string | null;
  year?: string | null;
  streamUrl?: string | null;
}

export interface AiAction {
  actionType:
    | 'play_live'
    | 'play_vod'
    | 'open_series'
    | 'switch_tab'
    | 'set_volume'
    | 'open_multiview'
    | string;
  targetId?: string | null;
  targetName?: string | null;
  value?: string | null;
  number?: number | null;
}

export interface AiAssistantResponse {
  reply: string;
  engineLabel: string;
  usedRemoteAi: boolean;
  recommendations: AiRecommendation[];
  action?: AiAction | null;
}

export interface AiMediaInsight {
  summary: string;
  moodTags: string[];
  audience: string;
  highlight: string;
  watchMoment?: string;
  similarItems?: AiRecommendation[];
  engineLabel: string;
  cached: boolean;
}

export interface AiDailyHighlights {
  headline: string;
  engineLabel: string;
  generatedAt: number;
  items: AiRecommendation[];
}

export interface MediaTrack {
  id: number;
  type: 'audio' | 'sub' | 'video';
  title?: string;
  lang?: string;
  codec?: string;
  selected: boolean;
}

export interface PlayerTechStats {
  engine: 'libmpv' | 'hls-web';
  width: number;
  height: number;
  fps: number;
  videoCodec: string;
  audioCodec: string;
  videoBitrateKbps: number;
  cacheDurationSec: number;
  cacheUsedMb: number;
  hwdecCurrent: string;
}

export type PlaybackMode = 'live' | 'timeshift' | 'catchup' | 'vod' | 'episode';

export interface ActiveMedia {
  mode: PlaybackMode;
  title: string;
  subtitle?: string;
  streamUrl: string;
  poster?: string | null;
  profileId: string;
  channel?: Channel;
  vod?: VodItem;
  episode?: Episode;
  series?: SeriesItem;
  /** Next episode in the same series if applicable */
  nextEpisode?: Episode | null;
  /** Catch-up program metadata */
  catchupProgram?: EpgProgram | null;
  catchupResolved?: CatchupResolved | null;
  /** Resume position for VOD / Episode */
  resumeSec?: number;
  /** Stable watch-progress key so a resume does not create a second row. */
  progressItemId?: string;
  progressSeriesId?: string | null;
  /** User-Agent header to send with playback */
  userAgent?: string;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion?: string | null;
  updateAvailable: boolean;
  releaseName?: string | null;
  releaseNotes?: string | null;
  assetName?: string | null;
  sourceReady: boolean;
  message: string;
}

export interface UpdateProgress {
  downloaded: number;
  total?: number | null;
  percent?: number | null;
  stage: string;
}
