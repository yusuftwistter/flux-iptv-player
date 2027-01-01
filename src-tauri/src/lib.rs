pub mod ai;
pub mod catchup;
pub mod commands;
pub mod db;
pub mod models;
pub mod mpv;
pub mod parsers;
pub mod xtream;

use commands::AppState;
use db::Database;
use mpv::MpvController;
use std::sync::Arc;
use tauri::Manager;

#[cfg(target_os = "windows")]
extern "system" {
    fn SetDllDirectoryW(lp_path_name: *const u16) -> i32;
}

#[cfg(target_os = "windows")]
static EMBEDDED_LIBMPV_GZ: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libmpv-2.dll.gz"));

#[cfg(target_os = "windows")]
pub fn runtime_lib_dir() -> std::path::PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| std::env::temp_dir())
        .join("FluxIPTV")
        .join("runtime")
        .join("lib")
}

#[cfg(target_os = "windows")]
fn extract_gz_if_needed(gz_bytes: &[u8], dest: &std::path::Path) -> bool {
    if dest.exists() && std::fs::metadata(dest).map(|m| m.len() > 1024).unwrap_or(false) {
        return true;
    }
    if gz_bytes.len() < 32 {
        return false;
    }
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut decoder = flate2::read::GzDecoder::new(gz_bytes);
    let mut raw = Vec::new();
    if std::io::Read::read_to_end(&mut decoder, &mut raw).is_err() || raw.len() < 1024 {
        return false;
    }
    let tmp = dest.with_extension("dll.tmp");
    if std::fs::write(&tmp, &raw).is_ok() {
        let _ = std::fs::rename(&tmp, dest);
        return dest.exists();
    }
    false
}

#[cfg(target_os = "windows")]
fn setup_windows_libmpv() {
    use std::os::windows::ffi::OsStrExt;

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    let mut active_lib_dir: Option<std::path::PathBuf> = None;

    if let Some(ref ed) = exe_dir {
        let local_lib = ed.join("lib");
        if local_lib.join("libmpv-2.dll").exists() {
            active_lib_dir = Some(local_lib);
        } else if ed.join("libmpv-2.dll").exists() {
            active_lib_dir = Some(ed.clone());
        }
    }

    if active_lib_dir.is_none() {
        let rt_dir = runtime_lib_dir();
        if extract_gz_if_needed(EMBEDDED_LIBMPV_GZ, &rt_dir.join("libmpv-2.dll")) {
            active_lib_dir = Some(rt_dir);
        }
    }

    if let Some(lib_dir) = active_lib_dir {
        let wide: Vec<u16> = lib_dir
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            SetDllDirectoryW(wide.as_ptr());
        }

        let current_path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![lib_dir];
        if let Some(ed) = exe_dir {
            paths.push(ed);
        }
        paths.extend(std::env::split_paths(&current_path));
        if let Ok(joined) = std::env::join_paths(paths) {
            std::env::set_var("PATH", joined);
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    setup_windows_libmpv();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| {
                    dirs::data_local_dir()
                        .unwrap_or_else(|| std::path::PathBuf::from("."))
                        .join("FluxIPTV")
                });
            let db_path = data_dir.join("fluxiptv.sqlite");
            let database =
                Database::open(db_path).expect("FluxIPTV SQLite veritabanı başlatılamadı");
            app.manage(AppState {
                db: Arc::new(database),
                mpv: Arc::new(MpvController::new()),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_profiles,
            commands::create_profile,
            commands::update_profile,
            commands::delete_profile,
            commands::update_profile_offset,
            commands::sync_profile,
            commands::sync_epg,
            commands::get_profile_stats,
            commands::list_categories,
            commands::list_channels,
            commands::get_channel_epg,
            commands::resolve_catchup,
            commands::list_vod_items,
            commands::get_vod_detail,
            commands::list_series_items,
            commands::get_series_detail,
            commands::check_libmpv_files,
            commands::mpv_init,
            commands::mpv_load,
            commands::mpv_command,
            commands::mpv_set_property,
            commands::mpv_stop,
            commands::mpv_get_state,
            commands::mpv_start_recording,
            commands::mpv_stop_recording,
            commands::toggle_favorite,
            commands::toggle_watched,
            commands::set_category_hidden,
            commands::list_hidden_categories,
            commands::get_epg_grid,
            commands::export_backup,
            commands::import_backup,
            commands::save_watch_progress,
            commands::list_continue_watching,
            commands::remove_watch_progress,
            commands::get_settings,
            commands::save_settings,
            commands::create_demo_profile,
            commands::ai_test_connection,
            commands::ai_assistant_query,
            commands::ai_enrich_media,
            commands::ai_daily_highlights,
            commands::ai_clear_cache,
        ])
        .run(tauri::generate_context!())
        .expect("FluxIPTV başlatılamadı");
}
