use crate::ai;
use crate::catchup::resolve_catchup_url;
use crate::db::Database;
use crate::models::{
    AiAssistantResponse, AiDailyHighlights, AiMediaInsight, AiTestResult, AppSettings, BackupData,
    CatchupRequest, CatchupResolved, Category, Channel, CreateProfileInput, EpgGridRow,
    EpgProgram, HiddenCategoryEntry, LibmpvStatus, Profile, ProfileStats, ProfileSyncResult,
    SaveWatchProgressInput, SeriesDetail, SeriesItem, UpdateProfileInput, VodDetail, VodItem,
    WatchProgress,
};
use crate::mpv::{MpvController, MpvStateSnapshot};
use crate::parsers::m3u::parse_m3u;
use crate::parsers::xmltv::parse_xmltv_bytes;
use crate::xtream::{describe_http_status, describe_reqwest_error, XtreamClient};
use chrono::Utc;
use reqwest::Client;
use std::sync::Arc;
use std::time::Duration;
use tauri::{State, WebviewWindow};
use uuid::Uuid;

pub struct AppState {
    pub db: Arc<Database>,
    pub mpv: Arc<MpvController>,
}

// ─── Profiles ───────────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_profiles(state: State<'_, AppState>) -> Result<Vec<Profile>, String> {
    state.db.list_profiles()
}

#[tauri::command]
pub fn create_profile(
    state: State<'_, AppState>,
    input: CreateProfileInput,
) -> Result<Profile, String> {
    state.db.create_profile(input)
}

#[tauri::command]
pub fn update_profile(
    state: State<'_, AppState>,
    input: UpdateProfileInput,
) -> Result<Profile, String> {
    state.db.update_profile(input)
}

#[tauri::command]
pub fn delete_profile(state: State<'_, AppState>, profile_id: String) -> Result<(), String> {
    state.db.delete_profile(&profile_id)
}

#[tauri::command]
pub fn update_profile_offset(
    state: State<'_, AppState>,
    profile_id: String,
    offset_minutes: i64,
) -> Result<(), String> {
    state.db.update_profile_offset(&profile_id, offset_minutes)
}

// ─── Profile Sync (Xtream Codes & M3U/M3U8) ─────────────────────────────────

#[tauri::command]
pub async fn sync_profile(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ProfileSyncResult, String> {
    let profile = state.db.get_profile(&profile_id)?;

    match profile.source_type.as_str() {
        "xtream" => sync_xtream_profile(&state.db, &profile).await,
        "m3u_url" => sync_m3u_url_profile(&state.db, &profile).await,
        "m3u_file" => sync_m3u_file_profile(&state.db, &profile).await,
        other => Err(format!("Desteklenmeyen kaynak türü: {other}")),
    }
}

async fn sync_xtream_profile(
    db: &Database,
    profile: &Profile,
) -> Result<ProfileSyncResult, String> {
    let mut client = XtreamClient::from_profile(profile)?;
    let account_info = client.authenticate().await?;

    // If smart fallback discovered a working port/scheme (e.g. Cloudflare 80/8080 instead of 8000),
    // persist it so Catch-up and EPG also use the working endpoint.
    if profile.server_url.as_deref() != Some(client.server.as_str()) {
        let _ = db.update_profile_server_url(&profile.id, &client.server);
    }

    // Fetch sequentially to avoid triggering IPTV panel rate-limit / connection resets
    let live_cats = client
        .fetch_categories(&profile.id, "get_live_categories", "live")
        .await
        .unwrap_or_default();
    let channels = client.fetch_live_streams(&profile.id).await?;

    let vod_cats = client
        .fetch_categories(&profile.id, "get_vod_categories", "vod")
        .await
        .unwrap_or_default();
    let vods = client
        .fetch_vod_streams(&profile.id)
        .await
        .unwrap_or_default();

    let series_cats = client
        .fetch_categories(&profile.id, "get_series_categories", "series")
        .await
        .unwrap_or_default();
    let series = client
        .fetch_series(&profile.id)
        .await
        .unwrap_or_default();

    let mut all_categories = Vec::new();
    all_categories.extend(live_cats);
    all_categories.extend(vod_cats);
    all_categories.extend(series_cats);

    let catchup_channel_count = channels.iter().filter(|c| c.tv_archive).count();
    let live_count = channels.len();
    let vod_count = vods.len();
    let series_count = series.len();

    db.replace_profile_content(&profile.id, &all_categories, &channels, &vods, &series)?;

    let xmltv_url = profile
        .epg_url
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| client.xmltv_url());

    db.update_profile_sync_meta(&profile.id, Some(&account_info), Some(&xmltv_url))?;

    Ok(ProfileSyncResult {
        profile_id: profile.id.clone(),
        live_count,
        catchup_channel_count,
        vod_count,
        series_count,
        epg_program_count: 0,
        detected_epg_url: Some(xmltv_url),
    })
}

async fn sync_m3u_url_profile(
    db: &Database,
    profile: &Profile,
) -> Result<ProfileSyncResult, String> {
    let url = profile
        .m3u_url
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or("M3U URL eksik")?;

    if url.starts_with("https://demo.fluxiptv.local/") {
        let channels = db.list_channels(&profile.id, None, None, false, false)?;
        let vods = db.list_vod_items(&profile.id, None, None, false, None, None, None)?;
        let catchup_count = channels.iter().filter(|c| c.tv_archive).count();
        return Ok(ProfileSyncResult {
            profile_id: profile.id.clone(),
            live_count: channels.len(),
            catchup_channel_count: catchup_count,
            vod_count: vods.len(),
            series_count: 0,
            epg_program_count: 0,
            detected_epg_url: None,
        });
    }

    let ua = crate::stream_bridge::resolve_effective_user_agent(Some(&profile.user_agent));

    let http = Client::builder()
        .user_agent(&ua)
        .http1_only()
        .timeout(Duration::from_secs(90))
        .connect_timeout(Duration::from_secs(20))
        .danger_accept_invalid_certs(true)
        .build()
        .map_err(|_| "HTTP istemcisi başlatılamadı.".to_string())?;

    let resp = http
        .get(url)
        .send()
        .await
        .map_err(|e| format!("M3U indirilemedi: {}", describe_reqwest_error(&e)))?;
    if !resp.status().is_success() {
        return Err(format!(
            "M3U sunucu hatası: {}",
            describe_http_status(resp.status().as_u16())
        ));
    }
    let text = resp
        .text()
        .await
        .map_err(|_| "M3U listesi indirilirken veri akışı kesildi.".to_string())?;
    store_parsed_m3u(db, profile, &text)
}

async fn sync_m3u_file_profile(
    db: &Database,
    profile: &Profile,
) -> Result<ProfileSyncResult, String> {
    let path = profile
        .m3u_url
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or("Yerel M3U dosya yolu eksik")?;
    let text = tokio::fs::read_to_string(path)
        .await
        .map_err(|_| "Yerel M3U dosyası okunamadı. Dosyanın mevcut ve erişilebilir olduğunu kontrol edin.".to_string())?;
    store_parsed_m3u(db, profile, &text)
}

fn store_parsed_m3u(
    db: &Database,
    profile: &Profile,
    text: &str,
) -> Result<ProfileSyncResult, String> {
    let parsed = parse_m3u(&profile.id, text);
    let catchup_channel_count = parsed.channels.iter().filter(|c| c.tv_archive).count();
    let live_count = parsed.channels.len();
    let vod_count = parsed.vods.len();

    db.replace_profile_content(
        &profile.id,
        &parsed.categories,
        &parsed.channels,
        &parsed.vods,
        &[],
    )?;
    db.update_profile_sync_meta(&profile.id, None, parsed.detected_epg_url.as_deref())?;

    Ok(ProfileSyncResult {
        profile_id: profile.id.clone(),
        live_count,
        catchup_channel_count,
        vod_count,
        series_count: 0,
        epg_program_count: 0,
        detected_epg_url: parsed.detected_epg_url,
    })
}

/// Sync full XMLTV EPG feed (supports both `.xml` and `.xml.gz`).
#[tauri::command]
pub async fn sync_epg(
    state: State<'_, AppState>,
    profile_id: String,
    custom_epg_url: Option<String>,
) -> Result<usize, String> {
    let profile = state.db.get_profile(&profile_id)?;
    let epg_url = custom_epg_url
        .filter(|s| !s.trim().is_empty())
        .or_else(|| profile.epg_url.clone().filter(|s| !s.trim().is_empty()))
        .or_else(|| {
            if profile.source_type == "xtream" {
                XtreamClient::from_profile(&profile)
                    .ok()
                    .map(|c| c.xmltv_url())
            } else {
                None
            }
        })
        .ok_or("EPG (XMLTV) URL bulunamadı")?;

    let ua = crate::stream_bridge::resolve_effective_user_agent(Some(&profile.user_agent));

    let http = Client::builder()
        .user_agent(&ua)
        .http1_only()
        .timeout(Duration::from_secs(120))
        .connect_timeout(Duration::from_secs(20))
        .danger_accept_invalid_certs(true)
        .build()
        .map_err(|_| "HTTP istemcisi başlatılamadı.".to_string())?;

    let resp = http
        .get(&epg_url)
        .send()
        .await
        .map_err(|e| format!("EPG indirilemedi: {}", describe_reqwest_error(&e)))?;
    if !resp.status().is_success() {
        return Err(format!(
            "EPG sunucu hatası: {}",
            describe_http_status(resp.status().as_u16())
        ));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|_| "EPG verisi indirilirken bağlantı kesildi.".to_string())?;

    let pid = profile.id.clone();
    let offset = profile.epg_offset_minutes;
    let programs = tokio::task::spawn_blocking(move || parse_xmltv_bytes(&pid, &bytes, offset))
        .await
        .map_err(|_| "EPG işleme görevi beklenmedik şekilde sonlandı.".to_string())??;

    state.db.replace_epg_for_profile(&profile.id, &programs)
}

// ─── Categories, Channels, EPG & Catch-up ───────────────────────────────────

#[tauri::command]
pub async fn get_profile_stats(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<ProfileStats, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || db.get_profile_stats(&profile_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_categories(
    state: State<'_, AppState>,
    profile_id: String,
    kind: String,
) -> Result<Vec<Category>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || db.list_categories(&profile_id, &kind))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_channels(
    state: State<'_, AppState>,
    profile_id: String,
    category_id: Option<String>,
    search: Option<String>,
    only_favorites: bool,
    only_catchup: bool,
) -> Result<Vec<Channel>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        db.list_channels(
            &profile_id,
            category_id.as_deref(),
            search.as_deref(),
            only_favorites,
            only_catchup,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_channel_epg(
    state: State<'_, AppState>,
    profile_id: String,
    channel_id: String,
    days_back: Option<i64>,
    force_refresh: Option<bool>,
) -> Result<Vec<EpgProgram>, String> {
    let profile = state.db.get_profile(&profile_id)?;
    let channel = state.db.get_channel(&channel_id)?;
    let now = Utc::now().timestamp();
    let back = days_back.unwrap_or_else(|| channel.catchup_days.max(3));
    let from_ts = now - back * 86400;
    let to_ts = now + 2 * 86400;

    let refresh = force_refresh.unwrap_or(false);
    if !refresh {
        let cached = state.db.get_channel_epg(
            &profile_id,
            &channel.stream_id,
            channel.epg_channel_id.as_deref(),
            from_ts,
            to_ts,
        )?;
        if !cached.is_empty() {
            return Ok(cached);
        }
    }

    // For Xtream Codes profiles, fetch exact per-channel EPG + archive flags live
    if profile.source_type == "xtream" {
        if let Ok(client) = XtreamClient::from_profile(&profile) {
            if let Ok(programs) = client
                .fetch_channel_epg(&profile_id, &channel.stream_id, profile.epg_offset_minutes)
                .await
            {
                if !programs.is_empty() {
                    let _ = state
                        .db
                        .replace_epg_for_stream(&profile_id, &channel.stream_id, &programs);
                    let filtered: Vec<EpgProgram> = programs
                        .into_iter()
                        .filter(|p| p.end_ts >= from_ts && p.start_ts <= to_ts)
                        .collect();
                    return Ok(filtered);
                }
            }
        }
    }

    state.db.get_channel_epg(
        &profile_id,
        &channel.stream_id,
        channel.epg_channel_id.as_deref(),
        from_ts,
        to_ts,
    )
}

#[tauri::command]
pub fn resolve_catchup(
    state: State<'_, AppState>,
    request: CatchupRequest,
) -> Result<CatchupResolved, String> {
    let profile = state.db.get_profile(&request.profile_id)?;
    let channel = state.db.get_channel(&request.channel_id)?;
    let settings = state.db.get_settings()?;

    if !channel.tv_archive && channel.catchup_type.is_none() && channel.catchup_days <= 0 {
        return Err("Bu kanal sunucu taraflı tekrar oynatma (Catch-up) desteklemiyor. Canlı yayında yerel Timeshift ile geri sarabilirsiniz.".into());
    }

    resolve_catchup_url(
        &profile,
        &channel,
        &settings,
        request.start_ts,
        request.end_ts,
        request.seek_offset_sec.unwrap_or(0),
        request.exact_start,
    )
}

// ─── VOD, Series, Favorites & Continue Watching ─────────────────────────────

#[tauri::command]
pub async fn list_vod_items(
    state: State<'_, AppState>,
    profile_id: String,
    category_id: Option<String>,
    search: Option<String>,
    only_favorites: bool,
    sort_by: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<Vec<VodItem>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        db.list_vod_items(
            &profile_id,
            category_id.as_deref(),
            search.as_deref(),
            only_favorites,
            sort_by.as_deref(),
            limit,
            offset,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn list_series_items(
    state: State<'_, AppState>,
    profile_id: String,
    category_id: Option<String>,
    search: Option<String>,
    only_favorites: bool,
    sort_by: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<Vec<SeriesItem>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        db.list_series_items(
            &profile_id,
            category_id.as_deref(),
            search.as_deref(),
            only_favorites,
            sort_by.as_deref(),
            limit,
            offset,
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn get_vod_detail(
    state: State<'_, AppState>,
    profile_id: String,
    stream_id: String,
) -> Result<VodDetail, String> {
    let profile = state.db.get_profile(&profile_id)?;
    let vod = state.db.get_vod_item(&profile_id, &stream_id)?;

    if profile.source_type == "xtream" {
        let client = XtreamClient::from_profile(&profile)?;
        match client.fetch_vod_detail(vod.clone()).await {
            Ok(detail) => Ok(detail),
            Err(_) => Ok(VodDetail {
                vod,
                backdrop: None,
                youtube_trailer: None,
            }),
        }
    } else {
        Ok(VodDetail {
            vod,
            backdrop: None,
            youtube_trailer: None,
        })
    }
}

#[tauri::command]
pub async fn get_series_detail(
    state: State<'_, AppState>,
    profile_id: String,
    series_id: String,
) -> Result<SeriesDetail, String> {
    let profile = state.db.get_profile(&profile_id)?;
    let series = state.db.get_series_item(&profile_id, &series_id)?;
    let progress_map = state.db.get_episode_progress_map(&profile_id, &series_id)?;
    let watched_set = state.db.get_watched_item_set(&profile_id, "episode")?;

    if profile.source_type == "xtream" {
        let client = XtreamClient::from_profile(&profile)?;
        client
            .fetch_series_detail(series, &progress_map, &watched_set)
            .await
    } else {
        Ok(SeriesDetail {
            series,
            backdrop: None,
            youtube_trailer: None,
            seasons: vec![],
        })
    }
}

#[tauri::command]
pub fn check_libmpv_files() -> LibmpvStatus {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::path::PathBuf::from("."));

    let ok = MpvController::is_library_available();
    LibmpvStatus {
        wrapper_found: ok,
        libmpv_found: ok,
        exe_dir: exe_dir.to_string_lossy().into_owned(),
    }
}

#[tauri::command]
pub async fn mpv_init(
    window: WebviewWindow,
    state: State<'_, AppState>,
    hwdec: String,
    deinterlace: bool,
    volume: f64,
    auto_reconnect: bool,
    cache_mb: u32,
    disk_cache: bool,
) -> Result<(), String> {
    let mpv = Arc::clone(&state.mpv);

    #[cfg(target_os = "linux")]
    {
        return tokio::task::spawn_blocking(move || {
            if let Some(wid) = crate::mpv::linux_gl::is_x11_wid(&window) {
                match mpv.init(
                    Some(wid),
                    &hwdec,
                    deinterlace,
                    volume,
                    auto_reconnect,
                    cache_mb,
                    disk_cache,
                ) {
                    Ok(()) => return Ok(()),
                    Err(err) => eprintln!("[FluxIPTV] X11 libmpv başlatılamadı: {err}"),
                }
                crate::mpv::linux_gl::free_render_context();
                mpv.shutdown();
            }
            crate::mpv::linux_gl::start(
                &window,
                &mpv,
                &hwdec,
                deinterlace,
                volume,
                auto_reconnect,
                cache_mb,
                disk_cache,
            )
        })
        .await
        .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "windows")]
    let wid = window.hwnd().ok().map(|h| h.0 as i64);
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let wid: Option<i64> = {
        let _ = &window;
        None
    };

    #[cfg(not(target_os = "linux"))]
    {
        tokio::task::spawn_blocking(move || {
            mpv.init(
                wid,
                &hwdec,
                deinterlace,
                volume,
                auto_reconnect,
                cache_mb,
                disk_cache,
            )
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

#[tauri::command]
pub async fn mpv_load(
    state: State<'_, AppState>,
    url: String,
    user_agent: Option<String>,
    start_sec: Option<f64>,
    deinterlace: bool,
) -> Result<(), String> {
    let mpv = Arc::clone(&state.mpv);
    let effective_ua = crate::stream_bridge::resolve_effective_user_agent(user_agent.as_deref());
    tokio::task::spawn_blocking(move || {
        mpv.load(&url, Some(&effective_ua), start_sec, deinterlace)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mpv_command(state: State<'_, AppState>, args: Vec<String>) -> Result<(), String> {
    let mpv = Arc::clone(&state.mpv);
    tokio::task::spawn_blocking(move || mpv.command(&args))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mpv_set_property(
    state: State<'_, AppState>,
    name: String,
    value: String,
) -> Result<(), String> {
    let mpv = Arc::clone(&state.mpv);
    tokio::task::spawn_blocking(move || mpv.set_property(&name, &value))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mpv_stop(state: State<'_, AppState>) -> Result<(), String> {
    let mpv = Arc::clone(&state.mpv);
    tokio::task::spawn_blocking(move || mpv.stop())
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn stream_bridge_prepare(
    url: String,
    user_agent: Option<String>,
    consumer: String,
) -> Result<crate::stream_bridge::BridgePrepareResult, String> {
    crate::stream_bridge::prepare_stream(&url, user_agent.as_deref(), &consumer).await
}

#[tauri::command]
pub async fn stream_bridge_release_preview(session_id: Option<u64>) -> Result<(), String> {
    crate::stream_bridge::release_preview(session_id).await;
    Ok(())
}

#[tauri::command]
pub async fn stream_bridge_stop() -> Result<(), String> {
    crate::stream_bridge::stop_all().await;
    Ok(())
}

#[tauri::command]
pub async fn mpv_get_state(
    state: State<'_, AppState>,
    include_details: Option<bool>,
) -> Result<MpvStateSnapshot, String> {
    let mpv = Arc::clone(&state.mpv);
    let details = include_details.unwrap_or(false);
    tokio::task::spawn_blocking(move || mpv.get_state(details))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn mpv_start_recording(
    state: State<'_, AppState>,
    channel_name: String,
) -> Result<String, String> {
    let settings = state.db.get_settings().unwrap_or_default();
    state
        .mpv
        .start_recording(&channel_name, settings.recording_dir.as_deref())
}

#[tauri::command]
pub fn mpv_stop_recording(state: State<'_, AppState>) -> Result<Option<String>, String> {
    state.mpv.stop_recording()
}

#[tauri::command]
pub fn toggle_watched(
    state: State<'_, AppState>,
    profile_id: String,
    item_type: String,
    item_id: String,
) -> Result<bool, String> {
    state.db.toggle_watched(&profile_id, &item_type, &item_id)
}

#[tauri::command]
pub fn set_category_hidden(
    state: State<'_, AppState>,
    profile_id: String,
    kind: String,
    category_id: String,
    hidden: bool,
) -> Result<(), String> {
    state
        .db
        .set_category_hidden(&profile_id, &kind, &category_id, hidden)
}

#[tauri::command]
pub fn list_hidden_categories(
    state: State<'_, AppState>,
    profile_id: String,
) -> Result<Vec<HiddenCategoryEntry>, String> {
    state.db.list_hidden_categories(&profile_id)
}

#[tauri::command]
pub async fn get_epg_grid(
    state: State<'_, AppState>,
    profile_id: String,
    category_id: Option<String>,
    from_ts: i64,
    to_ts: i64,
    limit: Option<i64>,
) -> Result<Vec<EpgGridRow>, String> {
    let db = Arc::clone(&state.db);
    tokio::task::spawn_blocking(move || {
        db.get_epg_grid(
            &profile_id,
            category_id.as_deref(),
            from_ts,
            to_ts,
            limit.unwrap_or(60),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn export_backup(state: State<'_, AppState>, file_path: String) -> Result<usize, String> {
    let data = state.db.build_backup()?;
    let count = data.profiles.len();
    let json = serde_json::to_string_pretty(&data)
        .map_err(|_| "Yedek verisi oluşturulamadı.".to_string())?;
    std::fs::write(&file_path, json).map_err(|_| "Yedek dosyası yazılamadı.".to_string())?;
    Ok(count)
}

#[tauri::command]
pub fn import_backup(state: State<'_, AppState>, file_path: String) -> Result<usize, String> {
    let content = std::fs::read_to_string(&file_path)
        .map_err(|_| "Yedek dosyası okunamadı.".to_string())?;
    let data: BackupData = serde_json::from_str(&content)
        .map_err(|_| "Geçersiz Flux IPTV Player yedek dosyası.".to_string())?;
    state.db.restore_backup(&data)
}

#[tauri::command]
pub fn toggle_favorite(
    state: State<'_, AppState>,
    kind: String,
    item_id: String,
) -> Result<bool, String> {
    state.db.toggle_favorite(&kind, &item_id)
}

#[tauri::command]
pub fn save_watch_progress(
    state: State<'_, AppState>,
    input: SaveWatchProgressInput,
) -> Result<(), String> {
    state.db.save_watch_progress(input)
}

#[tauri::command]
pub fn list_continue_watching(
    state: State<'_, AppState>,
    profile_id: String,
    item_type: Option<String>,
) -> Result<Vec<WatchProgress>, String> {
    state
        .db
        .list_continue_watching(&profile_id, item_type.as_deref())
}

#[tauri::command]
pub fn remove_watch_progress(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.remove_watch_progress(&id)
}

// ─── Settings ───────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.db.get_settings()
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<(), String> {
    state.db.save_settings(&settings)
}

// ─── Built-in Demo Profile (Legal Public Test Streams + Catch-up EPG) ───────

#[tauri::command]
pub fn create_demo_profile(state: State<'_, AppState>) -> Result<Profile, String> {
    let profile = state.db.create_profile(CreateProfileInput {
        name: "Demo Test Kanalları (Catch-up & VOD)".into(),
        source_type: "m3u_url".into(),
        server_url: None,
        username: None,
        password: None,
        m3u_url: Some("https://demo.fluxiptv.local/playlist.m3u8".into()),
        epg_url: None,
        user_agent: None,
        epg_offset_minutes: Some(0),
        stream_format: Some("m3u8".into()),
    })?;

    let categories = vec![
        Category {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            category_id: "demo_live_1".into(),
            name: "Geri Sarılabilir Kanallar".into(),
            kind: "live".into(),
            sort_order: 0,
            item_count: 0,
        },
        Category {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            category_id: "demo_live_2".into(),
            name: "Canlı Test Yayınları".into(),
            kind: "live".into(),
            sort_order: 1,
            item_count: 0,
        },
        Category {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            category_id: "demo_vod_1".into(),
            name: "Açık Kaynak Filmler (4K / HD)".into(),
            kind: "vod".into(),
            sort_order: 0,
            item_count: 0,
        },
    ];

    let channels = vec![
        Channel {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            stream_id: "demo_ch_1".into(),
            name: "Flux News 24 HD (Catch-up 7 Gün)".into(),
            category_id: "demo_live_1".into(),
            logo: None,
            stream_url: "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8".into(),
            epg_channel_id: Some("flux.news".into()),
            tv_archive: true,
            tv_archive_duration: 7,
            catchup_type: Some("default".into()),
            catchup_source: Some("https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8".into()),
            catchup_days: 7,
            is_favorite: true,
            num: 1,
            current_program: None,
            next_program: None,
        },
        Channel {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            stream_id: "demo_ch_2".into(),
            name: "Flux Cinema HD (Catch-up 3 Gün)".into(),
            category_id: "demo_live_1".into(),
            logo: None,
            stream_url: "https://devstreaming-cdn.apple.com/videos/streaming/examples/img_bipbop_adv_example_fmp4/master.m3u8".into(),
            epg_channel_id: Some("flux.cinema".into()),
            tv_archive: true,
            tv_archive_duration: 3,
            catchup_type: Some("default".into()),
            catchup_source: Some("https://devstreaming-cdn.apple.com/videos/streaming/examples/img_bipbop_adv_example_fmp4/master.m3u8".into()),
            catchup_days: 3,
            is_favorite: false,
            num: 2,
            current_program: None,
            next_program: None,
        },
        Channel {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            stream_id: "demo_ch_3".into(),
            name: "Flux Live Sport (Sadece Yerel Timeshift)".into(),
            category_id: "demo_live_2".into(),
            logo: None,
            stream_url: "https://test-streams.mux.dev/dai-discontinuity-deltatre/manifest.m3u8".into(),
            epg_channel_id: Some("flux.sport".into()),
            tv_archive: false,
            tv_archive_duration: 0,
            catchup_type: None,
            catchup_source: None,
            catchup_days: 0,
            is_favorite: false,
            num: 3,
            current_program: None,
            next_program: None,
        },
    ];

    let vods = vec![
        VodItem {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            stream_id: "demo_vod_1".into(),
            name: "Big Buck Bunny (1080p)".into(),
            category_id: "demo_vod_1".into(),
            poster: Some("https://peach.blender.org/wp-content/uploads/bbb-splash.png".into()),
            stream_url: "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8".into(),
            container_ext: Some("m3u8".into()),
            rating: Some("8.4".into()),
            year: Some("2008".into()),
            plot: Some("Blender Foundation tarafından üretilen açık kaynak kısa animasyon filmi. Kaldığı yerden devam etme ve ileri/geri sarma testi için idealdir.".into()),
            cast: Some("Blender Studio".into()),
            director: Some("Sacha Goedegebure".into()),
            genre: Some("Animasyon, Komedi".into()),
            duration: Some("00:09:56".into()),
            added_at: Some("1735689600".into()),
            is_favorite: true,
            is_watched: false,
            progress_sec: None,
            duration_sec: None,
        },
        VodItem {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            stream_id: "demo_vod_2".into(),
            name: "Tears of Steel (HD)".into(),
            category_id: "demo_vod_1".into(),
            poster: Some("https://mango.blender.org/wp-content/uploads/2013/05/01_thom_celia_bridge.jpg".into()),
            stream_url: "https://demo.unified-streaming.com/k8s/features/stable/video/tears-of-steel/tears-of-steel.ism/.m3u8".into(),
            container_ext: Some("m3u8".into()),
            rating: Some("7.9".into()),
            year: Some("2012".into()),
            plot: Some("Amsterdam'da geçen bilim kurgu kısa filmi. Çoklu kalite ve zaman çizelgesi testi için uygundur.".into()),
            cast: Some("Derek de Lint, Sergio Hasselbaink".into()),
            director: Some("Ian Hubert".into()),
            genre: Some("Bilim Kurgu, Aksiyon".into()),
            duration: Some("00:12:14".into()),
            added_at: Some("1735603200".into()),
            is_favorite: false,
            is_watched: false,
            progress_sec: None,
            duration_sec: None,
        },
    ];

    state
        .db
        .replace_profile_content(&profile.id, &categories, &channels, &vods, &[])?;

    // Seed realistic EPG programs (past 6 hours + current + next 4 hours) so user can test Catch-up immediately!
    let now = Utc::now().timestamp();
    let hour_start = (now / 3600) * 3600;
    let mut epg_list = Vec::new();
    let titles_news = [
        ("Gece Bülteni", "Günün öne çıkan dünya ve teknoloji gelişmeleri."),
        ("Sabah Gündemi", "Ekonomi, piyasa açılışı ve canlı bağlantılar."),
        ("Teknoloji Raporu", "Yapay zeka ve yeni nesil yayın teknolojileri."),
        ("Gün Ortası Haberleri", "Sıcak gelişmeler ve uzman yorumları."),
        ("Stüdyo Analiz", "Derinlemesine dosya haberler ve röportajlar."),
        ("Akşam Haberleri (Canlı)", "Günün tüm gelişmeleri canlı yayında."),
        ("Gece Tartışması", "Uzman konuklarla güncel değerlendirmeler."),
        ("Dünya Turu", "Uluslararası basından seçmeler."),
    ];
    let titles_cinema = [
        ("Klasik Sinema Kuşağı", "Unutulmaz yapımlardan özel gösterim."),
        ("Yönetmen Özel: Bilim Kurgu", "Görsel efektlerin evrimi belgeseli."),
        ("Günün Filmi: Big Buck Bunny", "HD restorasyonlu özel yayın."),
        ("Sinema Sohbetleri", "Haftanın vizyon filmleri ve eleştiriler."),
        ("Gece Kuşağı: Tears of Steel", "Bilim kurgu maratonu."),
        ("Belgesel: Uzay Çağı", "Modern astronomi ve teleskoplar."),
    ];

    for (idx, (t, d)) in titles_news.iter().enumerate() {
        let st = hour_start - (5 - idx as i64) * 3600;
        let et = st + 3600;
        epg_list.push(EpgProgram {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            channel_epg_id: "flux.news".into(),
            stream_id: Some("demo_ch_1".into()),
            title: (*t).into(),
            description: Some((*d).into()),
            start_ts: st,
            end_ts: et,
            has_archive: st < now,
            lang: Some("tr".into()),
        });
    }
    for (idx, (t, d)) in titles_cinema.iter().enumerate() {
        let st = hour_start - (3 - idx as i64) * 3600;
        let et = st + 3600;
        epg_list.push(EpgProgram {
            id: Uuid::new_v4().to_string(),
            profile_id: profile.id.clone(),
            channel_epg_id: "flux.cinema".into(),
            stream_id: Some("demo_ch_2".into()),
            title: (*t).into(),
            description: Some((*d).into()),
            start_ts: st,
            end_ts: et,
            has_archive: st < now,
            lang: Some("tr".into()),
        });
    }
    state
        .db
        .replace_epg_for_profile(&profile.id, &epg_list)?;
    state.db.update_profile_sync_meta(&profile.id, None, None)?;

    state.db.get_profile(&profile.id)
}

// ─── AI Assistant, Insights & Daily Highlights ──────────────────────────────

#[tauri::command]
pub async fn ai_test_connection(
    provider: String,
    api_key: Option<String>,
    model: String,
    base_url: Option<String>,
) -> Result<AiTestResult, String> {
    Ok(ai::test_connection(&provider, api_key.as_deref(), &model, base_url.as_deref()).await)
}

#[tauri::command]
pub fn local_llm_status() -> ai::local_llm::LocalLlmStatus {
    ai::local_llm::status()
}

#[tauri::command]
pub fn local_llm_prepare() -> ai::local_llm::LocalLlmStatus {
    ai::local_llm::start_prepare();
    ai::local_llm::status()
}

#[tauri::command]
pub async fn ai_assistant_query(
    state: State<'_, AppState>,
    profile_id: String,
    query: String,
) -> Result<AiAssistantResponse, String> {
    ai::run_assistant_query(&state.db, &profile_id, &query).await
}

#[tauri::command]
pub async fn ai_enrich_media(
    state: State<'_, AppState>,
    profile_id: Option<String>,
    title: String,
    kind: String,
    year: Option<String>,
    genre: Option<String>,
    existing_plot: Option<String>,
    rating: Option<String>,
    director: Option<String>,
    cast: Option<String>,
    duration: Option<String>,
) -> Result<AiMediaInsight, String> {
    ai::enrich_media_insight(
        Arc::clone(&state.db),
        profile_id.as_deref(),
        &title,
        &kind,
        year.as_deref(),
        genre.as_deref(),
        existing_plot.as_deref(),
        rating.as_deref(),
        director.as_deref(),
        cast.as_deref(),
        duration.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn ai_daily_highlights(
    state: State<'_, AppState>,
    profile_id: String,
    force_refresh: Option<bool>,
) -> Result<AiDailyHighlights, String> {
    ai::get_daily_highlights(&state.db, &profile_id, force_refresh.unwrap_or(false)).await
}

#[tauri::command]
pub fn ai_clear_cache(state: State<'_, AppState>) -> Result<(), String> {
    state.db.clear_ai_cache()
}
