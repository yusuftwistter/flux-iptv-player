#[cfg(target_os = "linux")]
pub mod linux_gl;
#[cfg(target_os = "linux")]
pub mod linux_wayland;

use libloading::{Library, Symbol};
use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_double, c_int, c_void, CStr, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

// Minimal official libmpv C API (`mpv/client.h`)
type FnMpvCreate = unsafe extern "C" fn() -> *mut c_void;
type FnMpvInitialize = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnMpvTerminateDestroy = unsafe extern "C" fn(*mut c_void);
type FnMpvSetOptionString =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnMpvSetPropertyString =
    unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int;
type FnMpvSetPropertyAsync =
    unsafe extern "C" fn(*mut c_void, u64, *const c_char, c_int, *mut c_void) -> c_int;
type FnMpvGetPropertyString = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type FnMpvCommand = unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int;
type FnMpvCommandAsync = unsafe extern "C" fn(*mut c_void, u64, *const *const c_char) -> c_int;
type FnMpvObserveProperty =
    unsafe extern "C" fn(*mut c_void, u64, *const c_char, c_int) -> c_int;
type FnMpvFree = unsafe extern "C" fn(*mut c_void);
type FnMpvWaitEvent = unsafe extern "C" fn(*mut c_void, c_double) -> *const MpvEventRaw;
type FnMpvRequestLogMessages = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type FnMpvErrorString = unsafe extern "C" fn(c_int) -> *const c_char;

const MPV_FORMAT_NONE: c_int = 0;
const MPV_FORMAT_STRING: c_int = 1;
const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_INT64: c_int = 4;
const MPV_FORMAT_DOUBLE: c_int = 5;

#[repr(C)]
struct MpvEventRaw {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventPropertyRaw {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvEventEndFileRaw {
    reason: c_int,
    error: c_int,
}

const MPV_EVENT_NONE: c_int = 0;
const MPV_EVENT_SHUTDOWN: c_int = 1;
const MPV_EVENT_END_FILE: c_int = 7;
const MPV_EVENT_FILE_LOADED: c_int = 8;
const MPV_EVENT_PLAYBACK_RESTART: c_int = 21;
const MPV_EVENT_PROPERTY_CHANGE: c_int = 22;
const MPV_END_FILE_REASON_ERROR: c_int = 4;

const PROP_PAUSE: u64 = 1;
const PROP_PAUSED_FOR_CACHE: u64 = 2;
const PROP_IDLE_ACTIVE: u64 = 3;
const PROP_TIME_POS: u64 = 4;
const PROP_DURATION: u64 = 5;
const PROP_VOLUME: u64 = 6;
const PROP_MUTE: u64 = 7;
const PROP_SPEED: u64 = 8;
const PROP_VIDEO_W: u64 = 9;
const PROP_VIDEO_H: u64 = 10;
const PROP_FPS: u64 = 11;
const PROP_VIDEO_CODEC: u64 = 12;
const PROP_AUDIO_CODEC: u64 = 13;
const PROP_VIDEO_BITRATE: u64 = 14;
const PROP_CACHE_DURATION: u64 = 15;
const PROP_HWDEC_CURRENT: u64 = 16;
const PROP_TRACK_LIST: u64 = 17;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MpvTrackInfo {
    pub id: i64,
    #[serde(rename = "type")]
    pub track_type: String,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    #[serde(default)]
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MpvStateSnapshot {
    pub initialized: bool,
    pub paused: bool,
    pub buffering: bool,
    pub idle_active: bool,
    pub time_pos: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub video_codec: String,
    pub audio_codec: String,
    pub video_bitrate_kbps: i64,
    pub cache_duration_sec: i64,
    pub hwdec_current: String,
    pub tracks: Vec<MpvTrackInfo>,
    pub last_error: Option<String>,
}

struct MpvRawApi {
    _lib: Library,
    create: FnMpvCreate,
    initialize: FnMpvInitialize,
    terminate_destroy: FnMpvTerminateDestroy,
    set_option_string: FnMpvSetOptionString,
    set_property_string: FnMpvSetPropertyString,
    set_property_async: Option<FnMpvSetPropertyAsync>,
    get_property_string: FnMpvGetPropertyString,
    command: FnMpvCommand,
    command_async: Option<FnMpvCommandAsync>,
    observe_property: Option<FnMpvObserveProperty>,
    free: FnMpvFree,
    wait_event: FnMpvWaitEvent,
    request_log_messages: FnMpvRequestLogMessages,
    error_string: FnMpvErrorString,
}

impl MpvRawApi {
    fn load(candidates: &[PathBuf]) -> Result<Self, String> {
        let mut last_err = String::new();
        let mut loaded: Option<Library> = None;

        for path in candidates {
            if !path.as_os_str().is_empty() && (path.exists() || path.components().count() == 1) {
                match unsafe { Library::new(path) } {
                    Ok(lib) => {
                        loaded = Some(lib);
                        break;
                    }
                    Err(e) => last_err = e.to_string(),
                }
            }
        }

        let lib = loaded.ok_or_else(|| {
            format!("libmpv kütüphanesi yüklenemedi ({last_err}).")
        })?;

        unsafe {
            let create: Symbol<FnMpvCreate> = lib
                .get(b"mpv_create\0")
                .map_err(|_| "mpv_create bulunamadı".to_string())?;
            let initialize: Symbol<FnMpvInitialize> = lib
                .get(b"mpv_initialize\0")
                .map_err(|_| "mpv_initialize bulunamadı".to_string())?;
            let terminate_destroy: Symbol<FnMpvTerminateDestroy> = lib
                .get(b"mpv_terminate_destroy\0")
                .map_err(|_| "mpv_terminate_destroy bulunamadı".to_string())?;
            let set_option_string: Symbol<FnMpvSetOptionString> = lib
                .get(b"mpv_set_option_string\0")
                .map_err(|_| "mpv_set_option_string bulunamadı".to_string())?;
            let set_property_string: Symbol<FnMpvSetPropertyString> = lib
                .get(b"mpv_set_property_string\0")
                .map_err(|_| "mpv_set_property_string bulunamadı".to_string())?;
            let set_property_async = lib
                .get::<FnMpvSetPropertyAsync>(b"mpv_set_property_async\0")
                .ok()
                .map(|s| *s);
            let get_property_string: Symbol<FnMpvGetPropertyString> = lib
                .get(b"mpv_get_property_string\0")
                .map_err(|_| "mpv_get_property_string bulunamadı".to_string())?;
            let command: Symbol<FnMpvCommand> = lib
                .get(b"mpv_command\0")
                .map_err(|_| "mpv_command bulunamadı".to_string())?;
            let command_async = lib
                .get::<FnMpvCommandAsync>(b"mpv_command_async\0")
                .ok()
                .map(|s| *s);
            let observe_property = lib
                .get::<FnMpvObserveProperty>(b"mpv_observe_property\0")
                .ok()
                .map(|s| *s);
            let free: Symbol<FnMpvFree> = lib
                .get(b"mpv_free\0")
                .map_err(|_| "mpv_free bulunamadı".to_string())?;
            let wait_event: Symbol<FnMpvWaitEvent> = lib
                .get(b"mpv_wait_event\0")
                .map_err(|_| "mpv_wait_event bulunamadı".to_string())?;
            let request_log_messages: Symbol<FnMpvRequestLogMessages> = lib
                .get(b"mpv_request_log_messages\0")
                .map_err(|_| "mpv_request_log_messages bulunamadı".to_string())?;
            let error_string: Symbol<FnMpvErrorString> = lib
                .get(b"mpv_error_string\0")
                .map_err(|_| "mpv_error_string bulunamadı".to_string())?;

            Ok(Self {
                create: *create,
                initialize: *initialize,
                terminate_destroy: *terminate_destroy,
                set_option_string: *set_option_string,
                set_property_string: *set_property_string,
                set_property_async,
                get_property_string: *get_property_string,
                command: *command,
                command_async,
                observe_property,
                free: *free,
                wait_event: *wait_event,
                request_log_messages: *request_log_messages,
                error_string: *error_string,
                _lib: lib,
            })
        }
    }
}

struct MpvHandle {
    api: Arc<MpvRawApi>,
    ctx: *mut c_void,
    last_error: Arc<Mutex<Option<String>>>,
    cached_state: Arc<RwLock<MpvStateSnapshot>>,
    awaiting_restart: Arc<AtomicBool>,
    observed: bool,
}

// libmpv explicitly documents that mpv_handle APIs are thread-safe.
unsafe impl Send for MpvHandle {}
unsafe impl Sync for MpvHandle {}

impl MpvHandle {
    fn set_option(&self, name: &str, val: &str) -> c_int {
        let Ok(c_name) = CString::new(name) else {
            return -1;
        };
        let Ok(c_val) = CString::new(val) else {
            return -1;
        };
        unsafe { (self.api.set_option_string)(self.ctx, c_name.as_ptr(), c_val.as_ptr()) }
    }

    fn set_property(&self, name: &str, val: &str) -> Result<(), String> {
        let c_name = CString::new(name).map_err(|_| "Geçersiz özellik adı")?;
        let c_val = CString::new(val).map_err(|_| "Geçersiz özellik değeri")?;
        // Non-blocking async property set avoids stalling the UI/IPC thread on mpv's decode loop.
        let rc = if let Some(set_async) = self.api.set_property_async {
            let mut val_ptr = c_val.as_ptr();
            unsafe {
                set_async(
                    self.ctx,
                    0,
                    c_name.as_ptr(),
                    MPV_FORMAT_STRING,
                    &mut val_ptr as *mut *const c_char as *mut c_void,
                )
            }
        } else {
            unsafe { (self.api.set_property_string)(self.ctx, c_name.as_ptr(), c_val.as_ptr()) }
        };
        if rc < 0 {
            Err(format!("mpv özellik ayarlanamadı ({name}: {rc})"))
        } else {
            Ok(())
        }
    }

    fn get_property(&self, name: &str) -> Option<String> {
        let c_name = CString::new(name).ok()?;
        let ptr = unsafe { (self.api.get_property_string)(self.ctx, c_name.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { (self.api.free)(ptr as *mut c_void) };
        Some(s)
    }

    fn command(&self, args: &[&str]) -> Result<(), String> {
        let mut cstrings = Vec::with_capacity(args.len());
        for a in args {
            cstrings.push(CString::new(*a).map_err(|_| "Geçersiz komut parametresi")?);
        }
        let mut ptrs: Vec<*const c_char> = cstrings.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(ptr::null());
        // Use non-blocking mpv_command_async so seek/loadfile/stop return instantaneously.
        let rc = if let Some(cmd_async) = self.api.command_async {
            unsafe { cmd_async(self.ctx, 0, ptrs.as_ptr()) }
        } else {
            unsafe { (self.api.command)(self.ctx, ptrs.as_ptr()) }
        };
        if rc < 0 {
            Err(format!("mpv komutu başarısız oldu (kod {rc})"))
        } else {
            Ok(())
        }
    }

    fn read_tracks(&self) -> Vec<MpvTrackInfo> {
        let count: i64 = self
            .get_property("track-list/count")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let mut tracks = Vec::new();
        for i in 0..count.min(32) {
            let ttype = self
                .get_property(&format!("track-list/{i}/type"))
                .unwrap_or_default();
            if ttype != "audio" && ttype != "sub" && ttype != "video" {
                continue;
            }
            let id = self
                .get_property(&format!("track-list/{i}/id"))
                .and_then(|s| s.parse().ok())
                .unwrap_or(i + 1);
            let title = self
                .get_property(&format!("track-list/{i}/title"))
                .filter(|s| !s.is_empty());
            let lang = self
                .get_property(&format!("track-list/{i}/lang"))
                .filter(|s| !s.is_empty());
            let codec = self
                .get_property(&format!("track-list/{i}/codec"))
                .filter(|s| !s.is_empty());
            let selected = self
                .get_property(&format!("track-list/{i}/selected"))
                .map(|s| s == "yes")
                .unwrap_or(false);

            tracks.push(MpvTrackInfo {
                id,
                track_type: ttype,
                title,
                lang,
                codec,
                selected,
            });
        }
        tracks
    }
}

impl Drop for MpvHandle {
    fn drop(&mut self) {
        if !self.ctx.is_null() {
            unsafe { (self.api.terminate_destroy)(self.ctx) };
            self.ctx = ptr::null_mut();
        }
    }
}

pub struct MpvController {
    // RwLock allows concurrent libmpv calls (volume/seek/poll) without serializing on a single Mutex.
    inner: RwLock<Option<MpvHandle>>,
    recording_path: Mutex<Option<String>>,
}

#[cfg(not(target_os = "windows"))]
fn resolve_linux_hwdec(requested: &str, render_api: bool) -> String {
    if !render_api {
        return requested.to_string();
    }
    // On Linux `vo=libmpv` OpenGL (Wayland subsurface / GtkGLArea), zero-copy VA-API DMA-BUF
    // import can produce tiled/red scanline corruption on Intel Arc (Xe2 Battlemage Tile4/CCS)
    // and some NVIDIA/AMD drivers on 1080p/720p NV12 streams. Copy-back (`auto-copy` /
    // `vaapi-copy` / `nvdec-copy`) still decodes 100% on the GPU while detiling cleanly.
    match requested.trim() {
        "" | "auto" | "auto-safe" => "auto-copy".to_string(),
        "vaapi" => "vaapi-copy".to_string(),
        "nvdec" => "nvdec-copy".to_string(),
        other => other.to_string(),
    }
}

fn ensure_mpv_numeric_locale() {
    // glibc LC_NUMERIC is 1; the MSVC CRT uses 4. Only the numeric locale changes.
    #[cfg(unix)]
    const LC_NUMERIC: c_int = 1;
    #[cfg(windows)]
    const LC_NUMERIC: c_int = 4;
    #[cfg(not(any(unix, windows)))]
    const LC_NUMERIC: c_int = 1;

    unsafe extern "C" {
        fn setlocale(category: c_int, locale: *const c_char) -> *const c_char;
    }

    if let Ok(locale) = CString::new("C") {
        unsafe {
            setlocale(LC_NUMERIC, locale.as_ptr());
        }
    }
}

#[cfg(all(target_os = "linux", feature = "bundle-libmpv"))]
fn anchor_bundled_libmpv() -> u64 {
    unsafe extern "C" {
        fn mpv_client_api_version() -> u64;
    }
    // Keeps DT_NEEDED for libmpv alive under --as-needed so linuxdeploy bundles it into AppImage.
    unsafe { mpv_client_api_version() }
}

impl MpvController {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(None),
            recording_path: Mutex::new(None),
        }
    }

    pub fn candidate_library_paths() -> Vec<PathBuf> {
        #[cfg(all(target_os = "linux", feature = "bundle-libmpv"))]
        let _ = anchor_bundled_libmpv();

        let mut paths = Vec::new();
        #[cfg(target_os = "windows")]
        {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    paths.push(dir.join("lib").join("libmpv-2.dll"));
                    paths.push(dir.join("libmpv-2.dll"));
                }
            }
            paths.push(crate::runtime_lib_dir().join("libmpv-2.dll"));
            paths.push(PathBuf::from("libmpv-2.dll"));
        }
        #[cfg(target_os = "linux")]
        {
            // Inside an AppImage, prefer bundled libmpv that matches the AppImage's own ABI/libs
            // before probing host libraries (which can fail against older bundled libs like libnghttp2).
            if let Some(appdir) = std::env::var_os("APPDIR") {
                let app_lib = PathBuf::from(appdir).join("usr").join("lib");
                paths.push(app_lib.join("libmpv.so.2"));
                paths.push(app_lib.join("libmpv.so.1"));
                paths.push(app_lib.join("libmpv.so"));
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    paths.push(dir.join("lib").join("libmpv.so.2"));
                    paths.push(dir.join("lib").join("libmpv.so.1"));
                    paths.push(dir.join("lib").join("libmpv.so"));
                    if let Some(parent) = dir.parent() {
                        paths.push(parent.join("lib").join("libmpv.so.2"));
                        paths.push(parent.join("lib").join("libmpv.so.1"));
                        paths.push(parent.join("lib").join("libmpv.so"));
                    }
                }
            }
            paths.push(PathBuf::from("libmpv.so.2"));
            paths.push(PathBuf::from("libmpv.so.1"));
            paths.push(PathBuf::from("libmpv.so"));
        }
        #[cfg(target_os = "macos")]
        {
            paths.push(PathBuf::from("libmpv.2.dylib"));
            paths.push(PathBuf::from("libmpv.dylib"));
        }
        paths
    }

    pub fn is_library_available() -> bool {
        #[cfg(target_os = "windows")]
        {
            Self::candidate_library_paths()
                .iter()
                .any(|p| p.components().count() > 1 && p.exists())
        }
        #[cfg(not(target_os = "windows"))]
        {
            MpvRawApi::load(&Self::candidate_library_paths()).is_ok()
        }
    }

    pub fn init(
        &self,
        wid: Option<i64>,
        hwdec: &str,
        deinterlace: bool,
        volume: f64,
        auto_reconnect: bool,
        cache_mb: u32,
        disk_cache: bool,
    ) -> Result<(), String> {
        self.init_with_output(
            wid,
            hwdec,
            deinterlace,
            volume,
            auto_reconnect,
            cache_mb,
            disk_cache,
            false,
        )
    }

    #[cfg(target_os = "linux")]
    pub fn init_render(
        &self,
        hwdec: &str,
        deinterlace: bool,
        volume: f64,
        auto_reconnect: bool,
        cache_mb: u32,
        disk_cache: bool,
    ) -> Result<(), String> {
        self.init_with_output(
            None,
            hwdec,
            deinterlace,
            volume,
            auto_reconnect,
            cache_mb,
            disk_cache,
            true,
        )
    }

    #[cfg(target_os = "linux")]
    pub fn raw_context(&self) -> Result<*mut c_void, String> {
        let guard = self
            .inner
            .read()
            .map_err(|_| "Oynatıcı kilidi alınamadı.".to_string())?;
        guard
            .as_ref()
            .map(|handle| handle.ctx)
            .ok_or_else(|| "Oynatıcı henüz başlatılmadı.".to_string())
    }

    #[cfg(target_os = "linux")]
    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.inner.write() {
            *guard = None;
        }
    }

    fn init_with_output(
        &self,
        wid: Option<i64>,
        hwdec: &str,
        deinterlace: bool,
        volume: f64,
        auto_reconnect: bool,
        cache_mb: u32,
        disk_cache: bool,
        render_api: bool,
    ) -> Result<(), String> {
        let mut guard = self
            .inner
            .write()
            .map_err(|_| "Oynatıcı kilidi alınamadı.".to_string())?;
        if guard.is_some() {
            return Ok(());
        }

        let api = Arc::new(MpvRawApi::load(&Self::candidate_library_paths())?);
        // libmpv refuses mpv_create() unless LC_NUMERIC is C. Desktop locales such as tr_TR use a comma.
        ensure_mpv_numeric_locale();

        // Try GPU output first (d3d11 on Windows), fall back cleanly to default GPU/SW
        #[cfg(target_os = "windows")]
        let vo_attempts: Vec<(&str, Option<&str>, &str)> = vec![
            ("gpu", Some("d3d11"), hwdec),
            ("gpu", None, "auto-safe"),
            ("direct3d", None, "no"),
        ];
        #[cfg(not(target_os = "windows"))]
        let effective_hwdec = resolve_linux_hwdec(hwdec, render_api);
        #[cfg(not(target_os = "windows"))]
        let vo_attempts: Vec<(&str, Option<&str>, &str)> = if render_api {
            vec![("libmpv", None, effective_hwdec.as_str()), ("libmpv", None, "no")]
        } else {
            vec![
                ("gpu", None, effective_hwdec.as_str()),
                ("gpu", None, "no"),
                ("x11", None, "no"),
            ]
        };
        #[cfg(target_os = "windows")]
        let _ = render_api;

        let mut created: Option<MpvHandle> = None;

        for (vo, gpu_api, dec) in vo_attempts {
            let ctx = unsafe { (api.create)() };
            if ctx.is_null() {
                eprintln!("[FluxIPTV] mpv_create başarısız vo={vo} hwdec={dec}");
                continue;
            }
            let last_error = Arc::new(Mutex::new(None));
            let awaiting_restart = Arc::new(AtomicBool::new(false));
            let cached_state = Arc::new(RwLock::new(MpvStateSnapshot {
                initialized: true,
                volume: volume.clamp(0.0, 130.0),
                speed: 1.0,
                hwdec_current: "Yazılım (CPU)".to_string(),
                ..MpvStateSnapshot::default()
            }));
            let handle = MpvHandle {
                api: Arc::clone(&api),
                ctx,
                last_error: Arc::clone(&last_error),
                cached_state: Arc::clone(&cached_state),
                awaiting_restart: Arc::clone(&awaiting_restart),
                observed: api.observe_property.is_some(),
            };

            if let Some(w) = wid {
                handle.set_option("wid", &w.to_string());
            }
            // Performance-first video pipeline (works on both mpv 0.34 AppImage and mpv 0.38+ native)
            handle.set_option("profile", "fast");
            handle.set_option("scale", "bilinear");
            handle.set_option("cscale", "bilinear");
            handle.set_option("dscale", "bilinear");
            handle.set_option("dither-depth", "no");
            handle.set_option("correct-downscaling", "no");
            handle.set_option("linear-downscaling", "no");
            handle.set_option("sigmoid-upscaling", "no");
            handle.set_option("hdr-compute-peak", "no");
            handle.set_option("vo", vo);
            if let Some(ga) = gpu_api {
                handle.set_option("gpu-api", ga);
            }
            handle.set_option("hwdec", dec);
            handle.set_option("hwdec-codecs", "all");
            handle.set_option("vd-lavc-threads", "0");
            handle.set_option("framedrop", "vo");
            handle.set_option(
                "force-window",
                if render_api { "no" } else { "immediate" },
            );
            handle.set_option("background", "#000000");
            handle.set_option("background-color", "#000000");
            handle.set_option("keep-open", "always");
            handle.set_option("idle", "yes");
            handle.set_option("osc", "no");
            handle.set_option("osd-level", "0");
            handle.set_option("ytdl", "no");
            handle.set_option("load-scripts", "no");
            handle.set_option("input-default-bindings", "no");
            handle.set_option("input-vo-keyboard", "no");
            handle.set_option("video-sync", "audio");
            handle.set_option("deinterlace", if deinterlace { "yes" } else { "no" });

            // Rock-solid IPTV audio pipeline (fixes silent RAW/AC3/EAC3/DVB MPEG-TS channels)
            #[cfg(target_os = "windows")]
            handle.set_option("ao", "wasapi,openal,sdl");
            handle.set_option("aid", "auto");
            handle.set_option("alang", "tur,tr,eng,en");
            handle.set_option("audio-channels", "stereo");
            handle.set_option("ad-lavc-downmix", "yes");
            handle.set_option("audio-normalize-downmix", "yes");
            #[cfg(target_os = "windows")]
            handle.set_option("audio-stream-silence", "yes");
            handle.set_option("audio-fallback-to-null", "no");
            // 150ms audio buffer prevents PipeWire/WASAPI underrun crackling while keeping volume/seek crisp.
            handle.set_option("audio-buffer", "0.15");
            handle.set_option("hr-seek", "no");
            handle.set_option("hr-seek-framedrop", "yes");
            // Keep subtitle rendering on GPU, lifted above the bottom HUD bar when visible,
            // and avoid filesystem probing or HTTP re-seeks on track switch.
            handle.set_option("sub-auto", "no");
            handle.set_option("blend-subtitles", "no");
            handle.set_option("sub-fix-timing", "no");
            handle.set_option("sub-use-margins", "yes");
            handle.set_option("sub-ass-force-margins", "yes");
            handle.set_option("sub-margin-y", "36");
            handle.set_option("sub-pos", "80");
            handle.set_option("demuxer-donate-buffer", "yes");
            handle.set_option("demuxer-seekable-cache", "yes");
            handle.set_option("demuxer-cache-unlink-files", "immediate");
            handle.set_option("volume", &format!("{}", volume.clamp(0.0, 130.0) as i32));

            // Fast MPEG-TS audio/video stream probing (quick first-frame without losing RAW audio PIDs)
            handle.set_option("demuxer-lavf-analyzeduration", "1.2");
            handle.set_option("demuxer-lavf-probesize", "2500000");
            handle.set_option("cache", "yes");
            handle.set_option("cache-secs", "12");
            handle.set_option("cache-on-disk", if disk_cache { "yes" } else { "no" });
            let fwd_bytes = format!("{}MiB", cache_mb.clamp(64, 512));
            let back_bytes = format!("{}MiB", (cache_mb / 2).clamp(32, 256));
            handle.set_option("demuxer-max-bytes", &fwd_bytes);
            handle.set_option("demuxer-max-back-bytes", &back_bytes);
            // Default to continuous unbroken streaming (max-request-size=0) for live/timeshift streams;
            // `load()` enables 2MiB bounded HTTP/1.1 Keep-Alive ranges strictly for seekable VOD files.
            handle.set_option("curl-connect-timeout", "3");
            handle.set_option("curl-max-retries", "8");
            handle.set_option("curl-http-version", "1.1");
            handle.set_option("curl-buffer-size", "2MiB");
            handle.set_option("curl-max-request-size", "0");
            handle.set_option("network-timeout", "8");
            handle.set_option("tls-verify", "no");
            if auto_reconnect {
                handle.set_option(
                    "stream-lavf-o",
                    "reconnect=1,reconnect_streamed=1,reconnect_delay_max=5",
                );
            }

            let rc = unsafe { (api.initialize)(handle.ctx) };
            if rc < 0 {
                let reason = unsafe {
                    let ptr = (api.error_string)(rc);
                    if ptr.is_null() {
                        format!("kod {rc}")
                    } else {
                        CStr::from_ptr(ptr).to_string_lossy().into_owned()
                    }
                };
                eprintln!("[FluxIPTV] mpv_initialize başarısız vo={vo} hwdec={dec}: {reason}");
            }
            if rc >= 0 {
                let c_warn = CString::new("error").unwrap();
                unsafe { (api.request_log_messages)(handle.ctx, c_warn.as_ptr()) };

                // Observe all player properties asynchronously so `get_state()` is a zero-contention
                // in-memory read instead of blocking mpv's core thread with 11-60 sync queries.
                if let Some(observe) = api.observe_property {
                    let observed_props: &[(u64, &str, c_int)] = &[
                        (PROP_PAUSE, "pause", MPV_FORMAT_FLAG),
                        (PROP_PAUSED_FOR_CACHE, "paused-for-cache", MPV_FORMAT_FLAG),
                        (PROP_IDLE_ACTIVE, "idle-active", MPV_FORMAT_FLAG),
                        (PROP_TIME_POS, "time-pos", MPV_FORMAT_DOUBLE),
                        (PROP_DURATION, "duration", MPV_FORMAT_DOUBLE),
                        (PROP_VOLUME, "volume", MPV_FORMAT_DOUBLE),
                        (PROP_MUTE, "mute", MPV_FORMAT_FLAG),
                        (PROP_SPEED, "speed", MPV_FORMAT_DOUBLE),
                        (PROP_VIDEO_W, "video-params/w", MPV_FORMAT_INT64),
                        (PROP_VIDEO_H, "video-params/h", MPV_FORMAT_INT64),
                        (PROP_FPS, "estimated-vf-fps", MPV_FORMAT_DOUBLE),
                        (PROP_VIDEO_CODEC, "video-codec", MPV_FORMAT_STRING),
                        (PROP_AUDIO_CODEC, "audio-codec-name", MPV_FORMAT_STRING),
                        (PROP_VIDEO_BITRATE, "video-bitrate", MPV_FORMAT_DOUBLE),
                        (PROP_CACHE_DURATION, "demuxer-cache-duration", MPV_FORMAT_DOUBLE),
                        (PROP_HWDEC_CURRENT, "hwdec-current", MPV_FORMAT_STRING),
                        (PROP_TRACK_LIST, "track-list", MPV_FORMAT_STRING),
                    ];
                    for &(id, name, fmt) in observed_props {
                        if let Ok(c_name) = CString::new(name) {
                            unsafe { observe(handle.ctx, id, c_name.as_ptr(), fmt) };
                        }
                    }
                }

                // Drain mpv event queue and update cached state on a lightweight background thread
                let ev_api = Arc::clone(&api);
                let ev_ctx = handle.ctx as usize;
                let ev_err = Arc::clone(&last_error);
                let ev_state = Arc::clone(&cached_state);
                let ev_awaiting = Arc::clone(&awaiting_restart);
                std::thread::spawn(move || loop {
                    let ev_ptr = unsafe { (ev_api.wait_event)(ev_ctx as *mut c_void, 0.5) };
                    if ev_ptr.is_null() {
                        break;
                    }
                    let ev = unsafe { &*ev_ptr };
                    if ev.event_id == MPV_EVENT_SHUTDOWN {
                        break;
                    }
                    if ev.event_id == MPV_EVENT_PROPERTY_CHANGE && !ev.data.is_null() {
                        let prop = unsafe { &*(ev.data as *const MpvEventPropertyRaw) };
                        apply_observed_property(&ev_state, ev.reply_userdata, prop, &ev_awaiting);
                        continue;
                    }
                    if ev.event_id == MPV_EVENT_FILE_LOADED {
                        if let Some(set_async) = ev_api.set_property_async {
                            let c_pause = CString::new("pause").unwrap();
                            let c_no = CString::new("no").unwrap();
                            let mut val_ptr = c_no.as_ptr();
                            unsafe {
                                set_async(
                                    ev_ctx as *mut c_void,
                                    0,
                                    c_pause.as_ptr(),
                                    MPV_FORMAT_STRING,
                                    &mut val_ptr as *mut *const c_char as *mut c_void,
                                );
                            }
                        }
                        if let Ok(mut st) = ev_state.write() {
                            st.paused = false;
                            st.idle_active = false;
                        }
                        continue;
                    }
                    if ev.event_id == MPV_EVENT_PLAYBACK_RESTART {
                        ev_awaiting.store(false, Ordering::SeqCst);
                        if let Ok(mut st) = ev_state.write() {
                            st.buffering = false;
                            st.idle_active = false;
                        }
                        continue;
                    }
                    if ev.event_id == MPV_EVENT_END_FILE {
                        let is_err = if !ev.data.is_null() {
                            let ef = unsafe { &*(ev.data as *const MpvEventEndFileRaw) };
                            ef.reason == MPV_END_FILE_REASON_ERROR && ef.error < 0
                        } else {
                            ev.error < 0
                        };
                        if is_err {
                            ev_awaiting.store(false, Ordering::SeqCst);
                            let msg =
                                "Yayın açılamadı veya sunucu bağlantısı kesildi. Kanal çevrimdışı olabilir."
                                    .to_string();
                            if let Ok(mut err_lock) = ev_err.lock() {
                                *err_lock = Some(msg.clone());
                            }
                            if let Ok(mut st) = ev_state.write() {
                                st.last_error = Some(msg);
                                st.buffering = false;
                            }
                        }
                    }
                    if ev.event_id == MPV_EVENT_NONE {
                        continue;
                    }
                });

                created = Some(handle);
                break;
            }
            // `handle` drops here and calls mpv_terminate_destroy cleanly
        }

        let handle = created.ok_or_else(|| {
            "libmpv video motoru başlatılamadı (ekran kartı sürücüsü veya pencere yüzeyi uyumsuz)."
                .to_string()
        })?;
        *guard = Some(handle);
        Ok(())
    }

    pub fn load(
        &self,
        url: &str,
        user_agent: Option<&str>,
        start_sec: Option<f64>,
        deinterlace: bool,
    ) -> Result<(), String> {
        let guard = self
            .inner
            .read()
            .map_err(|_| "Oynatıcı kilidi alınamadı.".to_string())?;
        let handle = guard
            .as_ref()
            .ok_or_else(|| "Oynatıcı henüz başlatılmadı.".to_string())?;

        handle.awaiting_restart.store(true, Ordering::SeqCst);
        if let Ok(mut e) = handle.last_error.lock() {
            *e = None;
        }
        if let Ok(mut st) = handle.cached_state.write() {
            st.last_error = None;
            st.idle_active = false;
            st.paused = false;
            st.buffering = true;
            st.width = 0;
            st.height = 0;
            st.fps = 0.0;
            st.time_pos = 0.0;
            st.duration = 0.0;
            st.video_codec.clear();
            st.audio_codec.clear();
            st.video_bitrate_kbps = 0;
            st.cache_duration_sec = 0;
            st.tracks.clear();
        }
        if let Some(ua) = user_agent {
            if !ua.trim().is_empty() {
                let _ = handle.set_property("user-agent", ua.trim());
            }
        }
        if is_seekable_vod_url(url) {
            // Bounded 2MiB HTTP/1.1 ranges reuse the Keep-Alive socket across MKV Cues & resume seeks,
            // avoiding CDN firewall rate-limits on rapid TCP reconnects.
            let _ = handle.set_property("curl-max-request-size", "2MiB");
            let _ = handle.set_property("curl-buffer-size", "512KiB");
            let _ = handle.set_property("curl-connect-timeout", "1.5");
        } else {
            // Continuous unbroken pipe for Live TV, Timeshift, HLS, and local stream bridge
            // (chunked ranges must never be used on live streams or they re-fetch from buffer start!).
            let _ = handle.set_property("curl-max-request-size", "0");
            let _ = handle.set_property("curl-buffer-size", "2MiB");
            let _ = handle.set_property("curl-connect-timeout", "4");
        }
        let _ = handle.set_property("deinterlace", if deinterlace { "yes" } else { "no" });
        let _ = handle.set_property("aid", "auto");
        let _ = handle.set_property("pause", "no");
        if let Some(sec) = start_sec.filter(|&s| s.is_finite() && s > 0.5) {
            // Native 1-shot mpv start seeks directly via container Cues without opening
            // an extra HTTP range connection after playback starts.
            let _ = handle.set_property("start", &format!("+{:.1}", sec));
        } else {
            let _ = handle.set_property("start", "none");
        }
        handle.command(&["loadfile", url, "replace"])
    }

    pub fn command(&self, args: &[String]) -> Result<(), String> {
        let guard = self
            .inner
            .read()
            .map_err(|_| "Oynatıcı kilidi alınamadı.".to_string())?;
        let handle = guard
            .as_ref()
            .ok_or_else(|| "Oynatıcı henüz başlatılmadı.".to_string())?;
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        handle.command(&refs)
    }

    pub fn set_property(&self, name: &str, value: &str) -> Result<(), String> {
        let guard = self
            .inner
            .read()
            .map_err(|_| "Oynatıcı kilidi alınamadı.".to_string())?;
        let handle = guard
            .as_ref()
            .ok_or_else(|| "Oynatıcı henüz başlatılmadı.".to_string())?;
        handle.set_property(name, value)
    }

    pub fn start_recording(&self, channel_name: &str, custom_dir: Option<&str>) -> Result<String, String> {
        let guard = self
            .inner
            .read()
            .map_err(|_| "Oynatıcı kilidi alınamadı.".to_string())?;
        let handle = guard
            .as_ref()
            .ok_or_else(|| "Kayıt başlatmak için aktif bir yayın olmalıdır.".to_string())?;

        let base_dir = custom_dir
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::video_dir()
                    .or_else(dirs::home_dir)
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("FluxIPTV Kayıtlar")
            });
        std::fs::create_dir_all(&base_dir)
            .map_err(|_| "Kayıt klasörü oluşturulamadı.".to_string())?;

        let safe_name: String = channel_name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .take(40)
            .collect();
        let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let file_path = base_dir.join(format!("{safe_name}_{ts}.ts"));
        let path_str = file_path.to_string_lossy().into_owned();

        handle
            .set_property("stream-record", &path_str)
            .map_err(|_| "Yayın kaydı başlatılamadı.".to_string())?;

        if let Ok(mut rp) = self.recording_path.lock() {
            *rp = Some(path_str.clone());
        }
        Ok(path_str)
    }

    pub fn stop_recording(&self) -> Result<Option<String>, String> {
        let guard = self
            .inner
            .read()
            .map_err(|_| "Oynatıcı kilidi alınamadı.".to_string())?;
        if let Some(handle) = guard.as_ref() {
            handle.awaiting_restart.store(false, Ordering::SeqCst);
            let _ = handle.set_property("stream-record", "");
        }
        let saved = self.recording_path.lock().ok().and_then(|mut rp| rp.take());
        Ok(saved)
    }

    pub fn stop(&self) -> Result<(), String> {
        let guard = self
            .inner
            .read()
            .map_err(|_| "Oynatıcı kilidi alınamadı.".to_string())?;
        if let Some(handle) = guard.as_ref() {
            handle.awaiting_restart.store(false, Ordering::SeqCst);
            let _ = handle.set_property("stream-record", "");
            let _ = handle.set_property("start", "none");
            let _ = handle.command(&["stop"]);
            if let Ok(mut e) = handle.last_error.lock() {
                *e = None;
            }
            if let Ok(mut st) = handle.cached_state.write() {
                st.last_error = None;
                st.idle_active = true;
                st.paused = false;
                st.buffering = false;
                st.width = 0;
                st.height = 0;
                st.time_pos = 0.0;
                st.duration = 0.0;
                st.tracks.clear();
            }
        }
        if let Ok(mut rp) = self.recording_path.lock() {
            *rp = None;
        }
        Ok(())
    }

    pub fn get_state(&self, include_details: bool) -> MpvStateSnapshot {
        let Ok(guard) = self.inner.read() else {
            return MpvStateSnapshot::default();
        };
        let Some(handle) = guard.as_ref() else {
            return MpvStateSnapshot::default();
        };

        // Fast zero-contention path: return the event-updated in-memory snapshot directly.
        if handle.observed {
            if let Ok(st) = handle.cached_state.read() {
                return st.clone();
            }
        }

        let parse_f64 = |k: &str| {
            handle
                .get_property(k)
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(0.0)
        };
        let parse_i64 = |k: &str| {
            handle
                .get_property(k)
                .and_then(|s| s.parse::<f64>().ok())
                .map(|v| v as i64)
                .unwrap_or(0)
        };
        let parse_bool = |k: &str| {
            handle
                .get_property(k)
                .map(|s| s == "yes")
                .unwrap_or(false)
        };

        let last_error = handle.last_error.lock().ok().and_then(|e| e.clone());
        let width = parse_i64("video-params/w");
        let height = parse_i64("video-params/h");

        if !include_details {
            return MpvStateSnapshot {
                initialized: true,
                paused: parse_bool("pause"),
                buffering: parse_bool("paused-for-cache"),
                idle_active: parse_bool("idle-active"),
                time_pos: parse_f64("time-pos"),
                duration: parse_f64("duration"),
                volume: parse_f64("volume"),
                muted: parse_bool("mute"),
                speed: {
                    let sp = parse_f64("speed");
                    if sp > 0.0 { sp } else { 1.0 }
                },
                width,
                height,
                fps: 0.0,
                video_codec: String::new(),
                audio_codec: String::new(),
                video_bitrate_kbps: 0,
                cache_duration_sec: 0,
                hwdec_current: String::new(),
                tracks: Vec::new(),
                last_error,
            };
        }

        MpvStateSnapshot {
            initialized: true,
            paused: parse_bool("pause"),
            buffering: parse_bool("paused-for-cache"),
            idle_active: parse_bool("idle-active"),
            time_pos: parse_f64("time-pos"),
            duration: parse_f64("duration"),
            volume: parse_f64("volume"),
            muted: parse_bool("mute"),
            speed: {
                let sp = parse_f64("speed");
                if sp > 0.0 {
                    sp
                } else {
                    1.0
                }
            },
            width,
            height,
            fps: (parse_f64("estimated-vf-fps") * 10.0).round() / 10.0,
            video_codec: handle.get_property("video-codec").unwrap_or_default(),
            audio_codec: handle.get_property("audio-codec-name").unwrap_or_default(),
            video_bitrate_kbps: (parse_f64("video-bitrate") / 1000.0).round() as i64,
            cache_duration_sec: parse_i64("demuxer-cache-duration"),
            hwdec_current: handle
                .get_property("hwdec-current")
                .filter(|s| !s.is_empty() && s != "no")
                .unwrap_or_else(|| "Yazılım (CPU)".to_string()),
            tracks: handle.read_tracks(),
            last_error,
        }
    }
}

fn is_seekable_vod_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("http://127.0.0.1:") || lower.starts_with("http://localhost:") {
        return false;
    }
    if lower.contains("/live/") || lower.contains("/timeshift/") {
        return false;
    }
    let path = lower.split('?').next().unwrap_or(&lower);
    [".mkv", ".mp4", ".m4v", ".mov", ".avi", ".webm"]
        .iter()
        .any(|ext| path.ends_with(ext))
}

fn parse_track_list_json(raw: &str) -> Vec<MpvTrackInfo> {
    let Ok(items) = serde_json::from_str::<Vec<MpvTrackInfo>>(raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter(|t| matches!(t.track_type.as_str(), "audio" | "sub" | "video"))
        .take(48)
        .map(|mut t| {
            t.title = t.title.filter(|s| !s.trim().is_empty());
            t.lang = t.lang.filter(|s| !s.trim().is_empty());
            t.codec = t.codec.filter(|s| !s.trim().is_empty());
            t
        })
        .collect()
}

fn apply_observed_property(
    state: &RwLock<MpvStateSnapshot>,
    prop_id: u64,
    prop: &MpvEventPropertyRaw,
    awaiting_restart: &AtomicBool,
) {
    let Ok(mut st) = state.write() else {
        return;
    };

    let read_flag = || -> Option<bool> {
        if prop.format == MPV_FORMAT_FLAG && !prop.data.is_null() {
            Some(unsafe { *(prop.data as *const c_int) } != 0)
        } else {
            None
        }
    };
    let read_i64 = || -> Option<i64> {
        if prop.format == MPV_FORMAT_INT64 && !prop.data.is_null() {
            Some(unsafe { *(prop.data as *const i64) })
        } else {
            None
        }
    };
    let read_f64 = || -> Option<f64> {
        if prop.format == MPV_FORMAT_DOUBLE && !prop.data.is_null() {
            let v = unsafe { *(prop.data as *const f64) };
            if v.is_finite() {
                Some(v)
            } else {
                None
            }
        } else {
            None
        }
    };
    let read_string = || -> Option<String> {
        if prop.format == MPV_FORMAT_STRING && !prop.data.is_null() {
            let ptr = unsafe { *(prop.data as *const *const c_char) };
            if ptr.is_null() {
                None
            } else {
                Some(unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned())
            }
        } else {
            None
        }
    };

    match prop_id {
        PROP_PAUSE => {
            if let Some(v) = read_flag() {
                st.paused = v;
            }
        }
        PROP_PAUSED_FOR_CACHE => {
            let pfc = read_flag().unwrap_or(false);
            st.buffering = pfc || awaiting_restart.load(Ordering::SeqCst);
        }
        PROP_IDLE_ACTIVE => {
            if let Some(v) = read_flag() {
                st.idle_active = v;
            }
        }
        PROP_TIME_POS => {
            if let Some(v) = read_f64() {
                st.time_pos = v;
            } else if prop.format == MPV_FORMAT_NONE {
                st.time_pos = 0.0;
            }
        }
        PROP_DURATION => {
            if let Some(v) = read_f64() {
                st.duration = v;
            } else if prop.format == MPV_FORMAT_NONE {
                st.duration = 0.0;
            }
        }
        PROP_VOLUME => {
            if let Some(v) = read_f64() {
                st.volume = v;
            }
        }
        PROP_MUTE => {
            if let Some(v) = read_flag() {
                st.muted = v;
            }
        }
        PROP_SPEED => {
            if let Some(v) = read_f64() {
                if v > 0.0 {
                    st.speed = v;
                }
            }
        }
        PROP_VIDEO_W => {
            st.width = read_i64().unwrap_or(0);
        }
        PROP_VIDEO_H => {
            st.height = read_i64().unwrap_or(0);
        }
        PROP_FPS => {
            st.fps = read_f64().map(|v| (v * 10.0).round() / 10.0).unwrap_or(0.0);
        }
        PROP_VIDEO_CODEC => {
            st.video_codec = read_string().unwrap_or_default();
        }
        PROP_AUDIO_CODEC => {
            st.audio_codec = read_string().unwrap_or_default();
        }
        PROP_VIDEO_BITRATE => {
            st.video_bitrate_kbps = read_f64()
                .map(|v| (v / 1000.0).round() as i64)
                .unwrap_or(0);
        }
        PROP_CACHE_DURATION => {
            st.cache_duration_sec = read_f64().map(|v| v as i64).unwrap_or(0);
        }
        PROP_HWDEC_CURRENT => {
            st.hwdec_current = read_string()
                .filter(|s| !s.is_empty() && s != "no")
                .unwrap_or_else(|| "Yazılım (CPU)".to_string());
        }
        PROP_TRACK_LIST => {
            st.tracks = read_string()
                .map(|raw| parse_track_list_json(&raw))
                .unwrap_or_default();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_seekable_vod_vs_live_streams_accurately() {
        assert!(is_seekable_vod_url("http://example.com/movie/u/p/12345.mkv"));
        assert!(is_seekable_vod_url("https://cdn.example.com/series/u/p/99.mp4?token=abc"));
        assert!(!is_seekable_vod_url("http://127.0.0.1:41234/stream/1.ts"));
        assert!(!is_seekable_vod_url("http://127.0.0.1:41234/preview/1.m3u8"));
        assert!(!is_seekable_vod_url("http://example.com/live/u/p/135439.ts"));
        assert!(!is_seekable_vod_url("http://example.com/timeshift/u/p/60/2027-01-01:12-00/135439.ts"));
        assert!(!is_seekable_vod_url("http://example.com/live/u/p/135439.m3u8"));
    }

    #[test]
    fn parses_mpv_track_list_json_cleanly() {
        let json = r#"[
            {"id":1,"type":"video","codec":"hevc","selected":true},
            {"id":1,"type":"audio","title":"Turkish - EAC3","lang":"tur","codec":"eac3","selected":true},
            {"id":2,"type":"audio","title":"English - EAC3","lang":"eng","codec":"eac3","selected":false},
            {"id":1,"type":"sub","title":"Turkish - SubRip","lang":"tur","codec":"subrip","selected":true}
        ]"#;
        let tracks = parse_track_list_json(json);
        assert_eq!(tracks.len(), 4);
        assert_eq!(tracks[1].track_type, "audio");
        assert_eq!(tracks[1].lang.as_deref(), Some("tur"));
        assert!(tracks[1].selected);
        assert_eq!(tracks[3].track_type, "sub");
        assert!(tracks[3].selected);
    }

    #[test]
    fn direct_libmpv_loads_and_initializes_without_crashing() {
        #[cfg(target_os = "windows")]
        let candidates = {
            let dll = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("lib")
                .join("libmpv-2.dll");
            if !dll.exists() {
                return;
            }
            vec![dll]
        };
        #[cfg(not(target_os = "windows"))]
        let candidates = MpvController::candidate_library_paths();

        let api = MpvRawApi::load(&candidates).expect("libmpv should load cleanly");
        let ctx = unsafe { (api.create)() };
        assert!(!ctx.is_null());
        let handle = MpvHandle {
            api: Arc::new(api),
            ctx,
            last_error: Arc::new(Mutex::new(None)),
            cached_state: Arc::new(RwLock::new(MpvStateSnapshot::default())),
            awaiting_restart: Arc::new(AtomicBool::new(false)),
            observed: true,
        };
        handle.set_option("vo", "null");
        handle.set_option("ao", "null");
        handle.set_option("ytdl", "no");
        handle.set_option("load-scripts", "no");
        let rc = unsafe { (handle.api.initialize)(handle.ctx) };
        assert!(rc >= 0, "mpv_initialize failed with {rc}");
        let ver = handle.get_property("mpv-version").unwrap_or_default();
        assert!(!ver.is_empty(), "expected non-empty mpv-version");
        if let Some(observe) = handle.api.observe_property {
            let c_vol = CString::new("volume").unwrap();
            assert!(unsafe { observe(handle.ctx, PROP_VOLUME, c_vol.as_ptr(), MPV_FORMAT_DOUBLE) } >= 0);
            let c_tl = CString::new("track-list").unwrap();
            assert!(unsafe { observe(handle.ctx, PROP_TRACK_LIST, c_tl.as_ptr(), MPV_FORMAT_STRING) } >= 0);
        }
        handle.set_property("volume", "65").expect("async volume=65 should succeed");
        handle.set_property("sub-pos", "84").expect("async sub-pos=84 should succeed");
        handle.set_property("sub-pos", "96").expect("async sub-pos=96 should succeed");
        handle.set_property("sub-ass-force-margins", "yes").expect("sub-ass-force-margins should succeed");
        handle.set_property("start", "+438").expect("start=+438 should succeed");
        handle.set_property("start", "none").expect("start=none should succeed");
        handle.command(&["stop"]).expect("async stop should succeed");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_candidates_prioritize_appdir_when_present() {
        let prev = std::env::var_os("APPDIR");
        std::env::set_var("APPDIR", "/tmp/flux-test-appdir");
        let candidates = MpvController::candidate_library_paths();
        match prev {
            Some(val) => std::env::set_var("APPDIR", val),
            None => std::env::remove_var("APPDIR"),
        }
        assert_eq!(
            candidates.first(),
            Some(&PathBuf::from("/tmp/flux-test-appdir/usr/lib/libmpv.so.2"))
        );
        assert!(candidates.contains(&PathBuf::from("/tmp/flux-test-appdir/usr/lib/libmpv.so.1")));
        assert!(candidates.contains(&PathBuf::from("libmpv.so.2")));
    }
}
