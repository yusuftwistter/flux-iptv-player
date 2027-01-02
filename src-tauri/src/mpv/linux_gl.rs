//! Wayland and fallback Linux video output.
//! libmpv cannot embed with an X11 window id on native Wayland, so frames are
//! drawn with the OpenGL render API into a GTK GLArea behind the transparent webview.

use super::MpvController;
use gtk::glib;
use gtk::glib::translate::FromGlibPtrNone;
use gtk::prelude::*;
use libloading::{Library, Symbol};
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use tauri::WebviewWindow;

const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 6;
const MPV_RENDER_PARAM_WL_DISPLAY: c_int = 9;
const GL_DRAW_FRAMEBUFFER_BINDING: u32 = 0x8CA6;

type FnRenderCreate =
    unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int;
type FnRenderFree = unsafe extern "C" fn(*mut c_void);
type FnRenderRender = unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int;
type FnRenderUpdate = unsafe extern "C" fn(*mut c_void) -> u64;
type FnRenderReportSwap = unsafe extern "C" fn(*mut c_void);
type FnRenderSetUpdate =
    unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void);
type FnGetProc = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type FnGlGetIntegerv = unsafe extern "C" fn(u32, *mut c_int);

#[repr(C)]
struct MpvRenderParam {
    type_: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvOpenglInitParams {
    get_proc_address: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct MpvOpenglFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

struct RenderApi {
    _mpv: Library,
    _egl: Option<Library>,
    _gl: Option<Library>,
    _gles: Option<Library>,
    create: FnRenderCreate,
    free: FnRenderFree,
    render: FnRenderRender,
    update: FnRenderUpdate,
    report_swap: FnRenderReportSwap,
    set_update: FnRenderSetUpdate,
    egl_get_proc: Option<FnGetProc>,
    glx_get_proc: Option<FnGetProc>,
}

struct GlSession {
    render_ctx: usize,
    area: usize,
}

static RENDER_API: OnceLock<Result<RenderApi, String>> = OnceLock::new();
static GL_GET_INTEGERV: OnceLock<Option<FnGlGetIntegerv>> = OnceLock::new();
static SESSION: Mutex<Option<GlSession>> = Mutex::new(None);
static AREA_PTR: AtomicUsize = AtomicUsize::new(0);
static OVERLAY_PTR: AtomicUsize = AtomicUsize::new(0);
static RENDER_QUEUED: AtomicBool = AtomicBool::new(false);

pub fn start(
    window: &WebviewWindow,
    mpv: &MpvController,
    hwdec: &str,
    deinterlace: bool,
    volume: f64,
    auto_reconnect: bool,
    cache_mb: u32,
    disk_cache: bool,
) -> Result<(), String> {
    // Prefer zero-copy native Wayland wl_subsurface + wl_egl_window on Wayland sessions
    // (eliminates GTK3 GtkGLArea's glReadPixels GPU->CPU stall on every frame/mouse move).
    if super::linux_wayland::is_active() {
        return Ok(());
    }
    match super::linux_wayland::start(
        window,
        mpv,
        hwdec,
        deinterlace,
        volume,
        auto_reconnect,
        cache_mb,
        disk_cache,
    ) {
        Ok(()) => return Ok(()),
        Err(err) => eprintln!("[FluxIPTV] Wayland subsurface yedek moda geçiliyor: {err}"),
    }

    if SESSION
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|_| ()))
        .is_some()
    {
        return Ok(());
    }

    // Load render symbols and initialize libmpv BEFORE modifying the GTK widget tree.
    // Otherwise a missing or incompatible libmpv leaves WebKitGTK reparented over a dead GLArea.
    if let Err(err) = render_api() {
        eprintln!("[FluxIPTV] Wayland libmpv render API yüklenemedi: {err}");
        return Err(err);
    }

    let hwdec = hwdec.to_string();
    if let Err(err) = mpv.init_render(
        &hwdec,
        deinterlace,
        volume,
        auto_reconnect,
        cache_mb,
        disk_cache,
    ) {
        eprintln!("[FluxIPTV] Wayland libmpv başlatılamadı: {err}");
        return Err(err);
    }

    let area_installed = run_on_main(window, {
        let window = window.clone();
        move || install_area(&window)
    });
    match area_installed {
        Ok(Ok(())) => {}
        Ok(Err(err)) | Err(err) => {
            eprintln!("[FluxIPTV] Wayland GLArea kurulamadı: {err}");
            let _ = run_on_main(window, {
                let window = window.clone();
                move || uninstall_area(&window)
            });
            mpv.shutdown();
            return Err(err);
        }
    }

    let ctx = match mpv.raw_context() {
        Ok(ptr) => ptr as usize,
        Err(err) => {
            let _ = run_on_main(window, {
                let window = window.clone();
                move || uninstall_area(&window)
            });
            mpv.shutdown();
            return Err(err);
        }
    };

    let created = run_on_main(window, move || create_render_context(ctx));
    match created {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) | Err(err) => {
            free_render_context();
            let _ = run_on_main(window, {
                let window = window.clone();
                move || uninstall_area(&window)
            });
            eprintln!("[FluxIPTV] Wayland render bağlamı kurulamadı: {err}");
            mpv.shutdown();
            Err(err)
        }
    }
}

fn run_on_main<T: Send + 'static>(
    window: &WebviewWindow,
    task: impl FnOnce() -> T + Send + 'static,
) -> Result<T, String> {
    if glib::MainContext::default().is_owner() {
        return Ok(task());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    window
        .run_on_main_thread(move || {
            let _ = tx.send(task());
        })
        .map_err(|e| format!("Wayland çizimi ana iş parçacığına alınamadı: {e}"))?;
    rx.recv()
        .map_err(|_| "Wayland çizimi ana iş parçacığında tamamlanamadı.".to_string())
}

fn install_area(window: &WebviewWindow) -> Result<(), String> {
    if AREA_PTR.load(Ordering::SeqCst) != 0 {
        return Ok(());
    }
    let vbox = window
        .default_vbox()
        .map_err(|e| format!("Pencere yerleşimi alınamadı: {e}"))?;
    let children = vbox.children();
    if children.is_empty() {
        return Err("Web görünümü bulunamadı.".into());
    }

    let area = gtk::GLArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    // Keep previous rendered frame cached in VRAM so mouse hover/slider drags don't re-render mpv.
    area.set_auto_render(false);
    area.set_has_alpha(false);
    area.set_has_depth_buffer(false);
    area.connect_resize(|area, _, _| {
        area.queue_render();
    });
    area.connect_render(|area, _| {
        RENDER_QUEUED.store(false, Ordering::SeqCst);
        draw_frame(area);
        glib::Propagation::Stop
    });
    area.connect_unrealize(|_| {
        AREA_PTR.store(0, Ordering::SeqCst);
        RENDER_QUEUED.store(false, Ordering::SeqCst);
        free_render_context();
    });

    let overlay = gtk::Overlay::new();
    overlay.add(&area);
    for child in children {
        vbox.remove(&child);
        overlay.add_overlay(&child);
        overlay.set_overlay_pass_through(&child, false);
    }
    vbox.pack_start(&overlay, true, true, 0);
    overlay.show_all();
    area.realize();
    if let Some(err) = area.error() {
        OVERLAY_PTR.store(overlay.as_ptr() as usize, Ordering::SeqCst);
        AREA_PTR.store(area.as_ptr() as usize, Ordering::SeqCst);
        uninstall_area(window);
        return Err(format!("OpenGL yüzeyi açılamadı: {err}"));
    }
    OVERLAY_PTR.store(overlay.as_ptr() as usize, Ordering::SeqCst);
    AREA_PTR.store(area.as_ptr() as usize, Ordering::SeqCst);
    Ok(())
}

fn uninstall_area(window: &WebviewWindow) {
    let area_ptr = AREA_PTR.swap(0, Ordering::SeqCst);
    let overlay_ptr = OVERLAY_PTR.swap(0, Ordering::SeqCst);
    RENDER_QUEUED.store(false, Ordering::SeqCst);
    if overlay_ptr == 0 {
        return;
    }
    let Ok(vbox) = window.default_vbox() else {
        return;
    };
    let overlay = unsafe { gtk::Overlay::from_glib_none(overlay_ptr as *mut gtk::ffi::GtkOverlay) };
    let overlay_children = overlay.children();
    let mut restored = Vec::new();
    for child in overlay_children {
        if child.as_ptr() as usize == area_ptr {
            continue;
        }
        overlay.remove(&child);
        restored.push(child);
    }
    vbox.remove(&overlay);
    for child in restored {
        vbox.pack_start(&child, true, true, 0);
    }
    vbox.show_all();
}

fn create_render_context(mpv_ctx: usize) -> Result<(), String> {
    let api = render_api()?;
    let area_ptr = AREA_PTR.load(Ordering::SeqCst);
    if area_ptr == 0 {
        return Err("OpenGL yüzeyi hazır değil.".into());
    }
    let area = unsafe { gtk::GLArea::from_glib_none(area_ptr as *mut gtk::ffi::GtkGLArea) };
    area.make_current();
    if let Some(err) = area.error() {
        return Err(format!("OpenGL bağlamı alınamadı: {err}"));
    }

    let mut init = MpvOpenglInitParams {
        get_proc_address,
        get_proc_address_ctx: ptr::null_mut(),
    };
    let api_type = CString::new("opengl").unwrap();
    let mut wl_display = wayland_display_ptr();
    let mut params = vec![
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_API_TYPE,
            data: api_type.as_ptr() as *mut c_void,
        },
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
            data: &mut init as *mut _ as *mut c_void,
        },
    ];
    if let Some(display) = wl_display.as_mut() {
        params.push(MpvRenderParam {
            type_: MPV_RENDER_PARAM_WL_DISPLAY,
            data: *display,
        });
    }
    params.push(MpvRenderParam {
        type_: 0,
        data: ptr::null_mut(),
    });

    let mut render_ctx: *mut c_void = ptr::null_mut();
    let rc = unsafe { (api.create)(&mut render_ctx, mpv_ctx as *mut c_void, params.as_mut_ptr()) };
    if rc < 0 || render_ctx.is_null() {
        return Err(format!("Wayland video motoru başlatılamadı (kod {rc})."));
    }

    unsafe {
        (api.set_update)(render_ctx, Some(on_mpv_update), ptr::null_mut());
    }
    if let Ok(mut session) = SESSION.lock() {
        *session = Some(GlSession {
            render_ctx: render_ctx as usize,
            area: area_ptr,
        });
    }
    area.queue_render();
    Ok(())
}

fn draw_frame(area: &gtk::GLArea) {
    let Some(api) = RENDER_API.get().and_then(|item| item.as_ref().ok()) else {
        return;
    };
    let render_ctx = SESSION
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|session| session.render_ctx))
        .unwrap_or(0);
    if render_ctx == 0 {
        return;
    }

    area.make_current();
    area.attach_buffers();

    let mut fbo_id = 0;
    if let Some(get_integerv) = gl_get_integerv() {
        unsafe { get_integerv(GL_DRAW_FRAMEBUFFER_BINDING, &mut fbo_id) };
    }

    let scale = area.scale_factor().max(1);
    let mut fbo = MpvOpenglFbo {
        fbo: fbo_id,
        w: area.allocated_width().max(1) * scale,
        h: area.allocated_height().max(1) * scale,
        internal_format: 0,
    };
    let mut flip_y: c_int = 1;
    // CRITICAL: Never sleep/block GTK's main UI thread waiting for frame vsync (causes 24fps UI lag).
    let mut block_for_target_time: c_int = 0;
    let mut params = [
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_OPENGL_FBO,
            data: &mut fbo as *mut _ as *mut c_void,
        },
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_FLIP_Y,
            data: &mut flip_y as *mut _ as *mut c_void,
        },
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
            data: &mut block_for_target_time as *mut _ as *mut c_void,
        },
        MpvRenderParam {
            type_: 0,
            data: ptr::null_mut(),
        },
    ];
    unsafe {
        (api.update)(render_ctx as *mut c_void);
        (api.render)(render_ctx as *mut c_void, params.as_mut_ptr());
        (api.report_swap)(render_ctx as *mut c_void);
    }
}

unsafe extern "C" fn on_mpv_update(_ctx: *mut c_void) {
    let area_ptr = AREA_PTR.load(Ordering::SeqCst);
    if area_ptr == 0 {
        return;
    }
    if RENDER_QUEUED.swap(true, Ordering::SeqCst) {
        return;
    }
    glib::MainContext::default().invoke(move || {
        RENDER_QUEUED.store(false, Ordering::SeqCst);
        let current_ptr = AREA_PTR.load(Ordering::SeqCst);
        if current_ptr == 0 || current_ptr != area_ptr {
            return;
        }
        let area = gtk::GLArea::from_glib_none(current_ptr as *mut gtk::ffi::GtkGLArea);
        area.queue_render();
    });
}

unsafe extern "C" fn get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    resolve_gl_proc(name)
}

fn resolve_gl_proc(name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return ptr::null_mut();
    }
    if let Some(api) = RENDER_API.get().and_then(|item| item.as_ref().ok()) {
        if let Some(egl_get_proc) = api.egl_get_proc {
            let symbol = unsafe { egl_get_proc(name) };
            if !symbol.is_null() {
                return symbol;
            }
        }
        if let Some(glx_get_proc) = api.glx_get_proc {
            let symbol = unsafe { glx_get_proc(name) };
            if !symbol.is_null() {
                return symbol;
            }
        }
        if let Ok(sym_name) = unsafe { std::ffi::CStr::from_ptr(name) }.to_str() {
            let bytes = format!("{sym_name}\0");
            if let Some(ref gl) = api._gl {
                if let Ok(sym) = unsafe { gl.get::<*mut c_void>(bytes.as_bytes()) } {
                    let p = *sym;
                    if !p.is_null() {
                        return p;
                    }
                }
            }
            if let Some(ref gles) = api._gles {
                if let Ok(sym) = unsafe { gles.get::<*mut c_void>(bytes.as_bytes()) } {
                    let p = *sym;
                    if !p.is_null() {
                        return p;
                    }
                }
            }
        }
    }
    // Core OpenGL entry points can live in the process global symbol table.
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    unsafe { dlsym(ptr::null_mut(), name) }
}

fn gl_get_integerv() -> Option<FnGlGetIntegerv> {
    *GL_GET_INTEGERV.get_or_init(|| {
        let symbol = resolve_gl_proc(c"glGetIntegerv".as_ptr());
        if symbol.is_null() {
            None
        } else {
            Some(unsafe { std::mem::transmute(symbol) })
        }
    })
}

fn render_api() -> Result<&'static RenderApi, String> {
    RENDER_API
        .get_or_init(load_render_api)
        .as_ref()
        .map_err(|err| err.clone())
}

fn load_render_api() -> Result<RenderApi, String> {
    let candidates = MpvController::candidate_library_paths();
    let mpv = open_first_paths(&candidates)
        .map_err(|err| format!("libmpv render arayüzü yüklenemedi: {err}"))?;

    let egl = open_first(&["libEGL.so.1", "libEGL.so"]).ok();
    let gl = open_first(&["libGL.so.1", "libGL.so"]).ok();
    let gles = open_first(&["libGLESv2.so.2", "libGLESv2.so"]).ok();

    let egl_get_proc = egl.as_ref().and_then(|lib| unsafe {
        lib.get::<FnGetProc>(b"eglGetProcAddress\0")
            .ok()
            .map(|sym| *sym)
    });
    let glx_get_proc = gl.as_ref().and_then(|lib| unsafe {
        lib.get::<FnGetProc>(b"glXGetProcAddressARB\0")
            .or_else(|_| lib.get::<FnGetProc>(b"glXGetProcAddress\0"))
            .ok()
            .map(|sym| *sym)
    });

    if egl_get_proc.is_none() && glx_get_proc.is_none() && gl.is_none() && gles.is_none() {
        return Err("OpenGL yükleyici (libEGL / libGL) açılamadı.".to_string());
    }

    unsafe {
        Ok(RenderApi {
            create: *mpv
                .get(b"mpv_render_context_create\0")
                .map_err(|_| "mpv_render_context_create bulunamadı".to_string())?,
            free: *mpv
                .get(b"mpv_render_context_free\0")
                .map_err(|_| "mpv_render_context_free bulunamadı".to_string())?,
            render: *mpv
                .get(b"mpv_render_context_render\0")
                .map_err(|_| "mpv_render_context_render bulunamadı".to_string())?,
            update: *mpv
                .get(b"mpv_render_context_update\0")
                .map_err(|_| "mpv_render_context_update bulunamadı".to_string())?,
            report_swap: *mpv
                .get(b"mpv_render_context_report_swap\0")
                .map_err(|_| "mpv_render_context_report_swap bulunamadı".to_string())?,
            set_update: *mpv
                .get(b"mpv_render_context_set_update_callback\0")
                .map_err(|_| "mpv_render_context_set_update_callback bulunamadı".to_string())?,
            egl_get_proc,
            glx_get_proc,
            _mpv: mpv,
            _egl: egl,
            _gl: gl,
            _gles: gles,
        })
    }
}

fn open_first_paths(paths: &[PathBuf]) -> Result<Library, String> {
    let mut last = String::new();
    for path in paths {
        if !path.as_os_str().is_empty() && (path.exists() || path.components().count() == 1) {
            match unsafe { Library::new(path) } {
                Ok(lib) => return Ok(lib),
                Err(err) => last = err.to_string(),
            }
        }
    }
    Err(last)
}

fn open_first(names: &[&str]) -> Result<Library, String> {
    let mut last = String::new();
    for name in names {
        match unsafe { Library::new(*name) } {
            Ok(lib) => return Ok(lib),
            Err(err) => last = err.to_string(),
        }
    }
    Err(last)
}

fn wayland_display_ptr() -> Option<*mut c_void> {
    let display = gtk::gdk::Display::default()?;
    if !gdk_is_wayland(&display) {
        return None;
    }
    let lib = unsafe { Library::new("libgdk-3.so.0") }.ok()?;
    unsafe {
        let get_display: Symbol<unsafe extern "C" fn() -> *mut c_void> =
            lib.get(b"gdk_display_get_default\0").ok()?;
        let get_wl: Symbol<unsafe extern "C" fn(*mut c_void) -> *mut c_void> =
            lib.get(b"gdk_wayland_display_get_wl_display\0").ok()?;
        let gdk_display = get_display();
        if gdk_display.is_null() {
            return None;
        }
        let wl = get_wl(gdk_display);
        if wl.is_null() {
            None
        } else {
            Some(wl)
        }
    }
}

fn gdk_is_wayland(display: &gtk::gdk::Display) -> bool {
    use gtk::gdk::prelude::DisplayExtManual;
    display.backend().is_wayland()
}

pub fn is_x11_wid(window: &WebviewWindow) -> Option<i64> {
    let win = window.clone();
    run_on_main(window, move || {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = win.window_handle() {
            match handle.as_raw() {
                RawWindowHandle::Xlib(h) if h.window != 0 => return Some(h.window as i64),
                RawWindowHandle::Xcb(h) if h.window.get() != 0 => {
                    return Some(h.window.get() as i64)
                }
                _ => {}
            }
        }
        let gtk_window = win.gtk_window().ok()?;
        let gdk_window = gtk_window.window()?;
        let x11_window = gdk_window.downcast::<gdkx11::X11Window>().ok()?;
        let xid = x11_window.xid();
        if xid == 0 {
            None
        } else {
            Some(xid as i64)
        }
    })
    .ok()
    .flatten()
}

pub fn free_render_context() {
    super::linux_wayland::shutdown();
    let session = SESSION.lock().ok().and_then(|mut guard| guard.take());
    if let (Some(session), Some(Ok(api))) = (session, RENDER_API.get()) {
        unsafe { (api.free)(session.render_ctx as *mut c_void) };
        let _ = session.area;
    }
}
