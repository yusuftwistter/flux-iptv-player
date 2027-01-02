pub mod ai;
pub mod catchup;
pub mod commands;
pub mod db;
pub mod models;
pub mod mpv;
pub mod parsers;
pub mod single_instance;
pub mod stream_bridge;
pub mod system_audio;
pub mod updater;
pub mod xtream;
pub mod youtube_embed;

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

#[cfg(target_os = "linux")]
fn resolve_linux_app_id() -> String {
    let mut search_dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Some(data_home) = dirs::data_local_dir() {
        search_dirs.push(data_home.join("applications"));
    }
    search_dirs.push(std::path::PathBuf::from("/usr/local/share/applications"));
    search_dirs.push(std::path::PathBuf::from("/usr/share/applications"));

    if search_dirs
        .iter()
        .any(|dir| dir.join("flux-iptv-player.desktop").exists())
    {
        return "flux-iptv-player".to_string();
    }
    if search_dirs.iter().any(|dir| {
        dir.join("Flux IPTV Player.desktop").exists() || dir.join("fluxiptv.desktop").exists()
    }) {
        return "fluxiptv".to_string();
    }
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        if let Some(stem) = std::path::Path::new(&appimage)
            .file_stem()
            .and_then(|s| s.to_str())
        {
            if stem.eq_ignore_ascii_case("flux-iptv-player") {
                return "flux-iptv-player".to_string();
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(stem) = exe.file_stem().and_then(|s| s.to_str()) {
            if !stem.is_empty() {
                return stem.to_string();
            }
        }
    }
    "flux-iptv-player".to_string()
}

#[cfg(target_os = "linux")]
fn configure_linux_gpu_env() {
    // Proprietary NVIDIA drivers on Wayland can show blank/stuttering WebKitGTK DMA-BUF surfaces.
    // Enable the safe fallback automatically only on NVIDIA + Wayland without touching Intel/AMD.
    let on_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE")
            .map(|v| v.eq_ignore_ascii_case("wayland"))
            .unwrap_or(false);
    if !on_wayland {
        return;
    }
    let has_nvidia_driver = std::path::Path::new("/proc/driver/nvidia/version").exists();
    if has_nvidia_driver && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg(target_os = "linux")]
fn configure_linux_app_id() {
    let app_id = resolve_linux_app_id();
    gtk::glib::set_prgname(Some(&app_id));
    if let Ok(c_id) = std::ffi::CString::new(app_id) {
        unsafe extern "C" {
            fn gdk_set_program_class(program_class: *const std::ffi::c_char);
        }
        // Safe to call before gtk_init: sets gdk_progclass so Wayland xdg_toplevel app_id
        // matches the installed .desktop file instead of defaulting to capitalized argv[0].
        unsafe {
            gdk_set_program_class(c_id.as_ptr());
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let Some(instance_guard) = single_instance::acquire() else {
        return;
    };
    let instance_slot = Arc::new(std::sync::Mutex::new(Some(instance_guard)));
    let setup_instance_slot = Arc::clone(&instance_slot);

    #[cfg(target_os = "windows")]
    setup_windows_libmpv();
    #[cfg(target_os = "linux")]
    {
        configure_linux_gpu_env();
        configure_linux_app_id();
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            if let Ok(mut guard) = setup_instance_slot.lock() {
                if let Some(inst) = guard.as_mut() {
                    inst.attach_focus_listener(app.handle().clone());
                }
            }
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
            let mut llm_dirs = Vec::new();
            if let Ok(resource_dir) = app.path().resource_dir() {
                llm_dirs.push(resource_dir.join("lib").join("llama"));
                llm_dirs.push(resource_dir.join("llama"));
                llm_dirs.push(resource_dir);
            }
            ai::local_llm::init(data_dir.clone(), llm_dirs);
            if let Some(icon) = app.default_window_icon().cloned() {
                for window in app.webview_windows().values() {
                    let _ = window.set_icon(icon.clone());
                }
            }
            #[cfg(target_os = "linux")]
            {
                let icon_name = resolve_linux_app_id();
                for window in app.webview_windows().values() {
                    if let Ok(gtk_win) = window.gtk_window() {
                        use gtk::prelude::GtkWindowExt;
                        gtk_win.set_icon_name(Some(&icon_name));
                    }
                }
            }
            if let Some(window) = app.get_webview_window("main") {
                const MIN_WIDTH: f64 = 1280.0;
                const MIN_HEIGHT: f64 = 760.0;
                let _ = window.set_min_size(Some(tauri::LogicalSize::new(MIN_WIDTH, MIN_HEIGHT)));
                if let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) {
                    let width = size.width as f64 / scale;
                    let height = size.height as f64 / scale;
                    if width < MIN_WIDTH || height < MIN_HEIGHT {
                        let _ = window.set_size(tauri::LogicalSize::new(
                            width.max(MIN_WIDTH),
                            height.max(MIN_HEIGHT),
                        ));
                    }
                }
            }
            #[cfg(target_os = "linux")]
            youtube_embed::start_linux_embed_server();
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
            commands::stream_bridge_prepare,
            commands::stream_bridge_release_preview,
            commands::stream_bridge_stop,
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
            commands::local_llm_status,
            commands::local_llm_prepare,
            commands::ai_assistant_query,
            commands::ai_enrich_media,
            commands::ai_daily_highlights,
            commands::ai_clear_cache,
            updater::check_for_update,
            updater::install_update,
            system_audio::app_audio_muted,
            system_audio::set_app_audio_muted,
            youtube_embed::trailer_embed_src,
        ])
        .build(tauri::generate_context!())
        .expect("FluxIPTV başlatılamadı");

    app.run(move |_app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            ai::local_llm::shutdown();
            if let Ok(mut guard) = instance_slot.lock() {
                *guard = None;
            }
        }
    });
}
