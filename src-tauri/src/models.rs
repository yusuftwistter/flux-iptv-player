use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// "xtream" | "m3u_url" | "m3u_file"
    pub source_type: String,
    pub server_url: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub m3u_url: Option<String>,
    pub epg_url: Option<String>,
    pub user_agent: String,
    pub epg_offset_minutes: i64,
    /// "ts" | "m3u8"
    pub stream_format: String,
    pub account_info: Option<XtreamAccountInfo>,
    pub last_synced_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateProfileInput {
    pub name: String,
    pub source_type: String,
    pub server_url: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub m3u_url: Option<String>,
    pub epg_url: Option<String>,
    pub user_agent: Option<String>,
    pub epg_offset_minutes: Option<i64>,
    pub stream_format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProfileInput {
    pub id: String,
    pub name: String,
    pub source_type: String,
    pub server_url: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub m3u_url: Option<String>,
    pub epg_url: Option<String>,
    pub user_agent: Option<String>,
    pub epg_offset_minutes: Option<i64>,
    pub stream_format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XtreamAccountInfo {
    pub status: String,
    pub exp_date: Option<String>,
    pub is_trial: Option<String>,
    pub active_cons: Option<String>,
    pub max_connections: Option<String>,
    pub server_timezone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub profile_id: String,
    pub category_id: String,
    pub name: String,
    /// "live" | "vod" | "series"
    pub kind: String,
    pub sort_order: i64,
    pub item_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub profile_id: String,
    pub stream_id: String,
    pub name: String,
    pub category_id: String,
    pub logo: Option<String>,
    pub stream_url: String,
    pub epg_channel_id: Option<String>,
    pub tv_archive: bool,
    pub tv_archive_duration: i64,
    pub catchup_type: Option<String>,
    pub catchup_source: Option<String>,
    pub catchup_days: i64,
    pub is_favorite: bool,
    pub num: i64,
    pub current_program: Option<EpgProgram>,
    pub next_program: Option<EpgProgram>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpgProgram {
    pub id: String,
    pub profile_id: String,
    pub channel_epg_id: String,
    pub stream_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub start_ts: i64,
    pub end_ts: i64,
    pub has_archive: bool,
    pub lang: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VodItem {
    pub id: String,
    pub profile_id: String,
    pub stream_id: String,
    pub name: String,
    pub category_id: String,
    pub poster: Option<String>,
    pub stream_url: String,
    pub container_ext: Option<String>,
    pub rating: Option<String>,
    pub year: Option<String>,
    pub plot: Option<String>,
    pub cast: Option<String>,
    pub director: Option<String>,
    pub genre: Option<String>,
    pub duration: Option<String>,
    pub added_at: Option<String>,
    pub is_favorite: bool,
    pub is_watched: bool,
    pub progress_sec: Option<f64>,
    pub duration_sec: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesItem {
    pub id: String,
    pub profile_id: String,
    pub series_id: String,
    pub name: String,
    pub category_id: String,
    pub poster: Option<String>,
    pub rating: Option<String>,
    pub year: Option<String>,
    pub plot: Option<String>,
    pub cast: Option<String>,
    pub director: Option<String>,
    pub genre: Option<String>,
    pub last_modified: Option<String>,
    pub is_favorite: bool,
    #[serde(default)]
    pub progress_sec: Option<f64>,
    #[serde(default)]
    pub duration_sec: Option<f64>,
    #[serde(default)]
    pub continue_label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub id: String,
    pub episode_num: i64,
    pub season_num: i64,
    pub title: String,
    pub plot: Option<String>,
    pub duration: Option<String>,
    pub duration_secs: Option<i64>,
    pub thumbnail: Option<String>,
    pub container_ext: String,
    pub stream_url: String,
    pub is_watched: bool,
    pub progress_sec: Option<f64>,
    pub total_duration_sec: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Season {
    pub season_number: i64,
    pub name: String,
    pub episodes: Vec<Episode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VodDetail {
    pub vod: VodItem,
    pub backdrop: Option<String>,
    pub youtube_trailer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeriesDetail {
    pub series: SeriesItem,
    pub backdrop: Option<String>,
    pub youtube_trailer: Option<String>,
    pub seasons: Vec<Season>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibmpvStatus {
    pub wrapper_found: bool,
    pub libmpv_found: bool,
    pub exe_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStats {
    pub live_count: i64,
    pub timeshift_count: i64,
    pub vod_count: i64,
    pub series_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EpgGridRow {
    pub channel: Channel,
    pub programs: Vec<EpgProgram>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenCategoryEntry {
    pub kind: String,
    pub category_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupData {
    pub version: u32,
    pub exported_at: i64,
    pub profiles: Vec<Profile>,
    pub settings: AppSettings,
    pub watch_progress: Vec<WatchProgress>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchProgress {
    pub id: String,
    pub profile_id: String,
    /// "live" | "vod" | "episode"
    pub item_type: String,
    pub item_id: String,
    pub series_id: Option<String>,
    pub title: String,
    pub subtitle: Option<String>,
    pub poster: Option<String>,
    pub stream_url: String,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveWatchProgressInput {
    pub profile_id: String,
    pub item_type: String,
    pub item_id: String,
    pub series_id: Option<String>,
    pub title: String,
    pub subtitle: Option<String>,
    pub poster: Option<String>,
    pub stream_url: String,
    pub position_sec: f64,
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatchupRequest {
    pub profile_id: String,
    pub channel_id: String,
    /// Program start UTC timestamp (seconds)
    pub start_ts: i64,
    /// Program end UTC timestamp (seconds)
    pub end_ts: i64,
    /// Optional seek offset within the program (seconds)
    pub seek_offset_sec: Option<i64>,
    /// Clock seeks must start at the requested second, without the program pre-roll.
    #[serde(default)]
    pub exact_start: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatchupResolved {
    pub url: String,
    pub protocol: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub duration_sec: i64,
    pub supports_seek: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSyncResult {
    pub profile_id: String,
    pub live_count: usize,
    pub catchup_channel_count: usize,
    pub vod_count: usize,
    pub series_count: usize,
    pub epg_program_count: usize,
    pub detected_epg_url: Option<String>,
}

fn default_theme() -> String {
    "aurora".to_string()
}

fn default_true() -> bool {
    true
}

fn default_ai_provider() -> String {
    "local".to_string()
}

fn default_ai_model() -> String {
    "gemini-2.5-flash".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    /// "auto-safe" | "d3d11va" | "vaapi" | "nvdec" | "no"
    pub hwdec: String,
    pub deinterlace: bool,
    pub timeshift_cache_mb: u32,
    pub timeshift_disk_cache: bool,
    pub catchup_pre_buffer_min: i64,
    pub catchup_post_buffer_min: i64,
    pub default_user_agent: String,
    pub auto_reconnect: bool,
    pub volume: f64,
    #[serde(default)]
    pub recording_dir: Option<String>,
    #[serde(default)]
    pub parental_pin: Option<String>,
    #[serde(default)]
    pub locked_categories: Vec<String>,
    /// "aurora" | "midnight" | "oled" | "cinema"
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_true")]
    pub ambient_glow: bool,
    /// "local" | "gemini" | "openai" | "openrouter" | "ollama"
    #[serde(default = "default_ai_provider")]
    pub ai_provider: String,
    #[serde(default)]
    pub ai_api_key: Option<String>,
    #[serde(default = "default_ai_model")]
    pub ai_model: String,
    #[serde(default)]
    pub ai_base_url: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            hwdec: "auto-safe".to_string(),
            deinterlace: false,
            timeshift_cache_mb: 128,
            timeshift_disk_cache: false,
            catchup_pre_buffer_min: 1,
            catchup_post_buffer_min: 5,
            default_user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36".to_string(),
            auto_reconnect: true,
            volume: 85.0,
            recording_dir: None,
            parental_pin: None,
            locked_categories: Vec::new(),
            theme: default_theme(),
            ambient_glow: true,
            ai_provider: default_ai_provider(),
            ai_api_key: None,
            ai_model: default_ai_model(),
            ai_base_url: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTestResult {
    pub ok: bool,
    pub message: String,
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRecommendation {
    /// "live" | "vod" | "series"
    pub kind: String,
    pub id: String,
    pub name: String,
    pub poster: Option<String>,
    pub subtitle: Option<String>,
    pub reason: String,
    pub badge: Option<String>,
    pub rating: Option<String>,
    pub year: Option<String>,
    pub stream_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAction {
    /// "play_live" | "play_vod" | "open_series" | "switch_tab" | "set_volume" | "open_multiview"
    pub action_type: String,
    pub target_id: Option<String>,
    pub target_name: Option<String>,
    pub value: Option<String>,
    pub number: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAssistantResponse {
    pub reply: String,
    pub engine_label: String,
    pub used_remote_ai: bool,
    pub recommendations: Vec<AiRecommendation>,
    pub action: Option<AiAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMediaInsight {
    pub summary: String,
    pub mood_tags: Vec<String>,
    pub audience: String,
    pub highlight: String,
    #[serde(default)]
    pub watch_moment: String,
    #[serde(default)]
    pub similar_items: Vec<AiRecommendation>,
    pub engine_label: String,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDailyHighlights {
    pub headline: String,
    pub engine_label: String,
    pub generated_at: i64,
    pub items: Vec<AiRecommendation>,
}
