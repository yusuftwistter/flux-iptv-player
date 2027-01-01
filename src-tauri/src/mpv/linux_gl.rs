//! Wayland and fallback Linux video output.
//! libmpv cannot embed with an X11 window id on native Wayland, so frames are
//! drawn with the OpenGL render API into a GTK GLArea behind the transparent webview.

use super::MpvController;
use gtk::glib;
use gtk::glib::translate::FromGlibPtrNone;
use gtk::prelude::*;
use libloading::{Library, Symbol};
use std::ffi::{c_char, c_int, c_void, CString};
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use tauri::WebviewWindow;

const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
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
type FnEglGetProc = unsafe extern "C" fn(*const c_char) -> *mut c_void;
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
    _egl: Library,
    create: FnRenderCreate,
    free: FnRenderFree,
    render: FnRenderRender,
    update: FnRenderUpdate,
    report_swap: FnRenderReportSwap,
    set_update: FnRenderSetUpdate,
    egl_get_proc: FnEglGetProc,
}

struct GlSession {
    render_ctx: usize,
    area: usize,
}

static RENDER_API: OnceLock<Result<RenderApi, String>> = OnceLock::new();
static SESSION: Mutex<Option<GlSession>> = Mutex::new(None);
static AREA_PTR: AtomicUsize = AtomicUsize::new(0);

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
    if SESSION.lock().ok().and_then(|guard| guard.as_ref().map(|_| ())).is_some() {
        return Ok(());
    }

    let hwdec = hwdec.to_string();
    if let Err(err) = run_on_main(window, {
        let window = window.clone();
        move || install_area(&window)
    })? {
        eprintln!("[FluxIPTV] Wayland GLArea kurulamadı: {err}");
        return Err(err);
    }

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

    let ctx = mpv.raw_context()? as usize;
    let created = run_on_main(window, move || create_render_context(ctx));
    match created {
        Ok(Ok(())) => Ok(()),
        Ok(Err(err)) | Err(err) => {
            free_render_context();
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
    area.set_auto_render(true);
    area.set_has_alpha(false);
    area.set_has_depth_buffer(false);
    area.connect_render(|area, _| {
        draw_frame(area);
        glib::Propagation::Stop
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
        return Err(format!("OpenGL yüzeyi açılamadı: {err}"));
    }
    AREA_PTR.store(area.as_ptr() as usize, Ordering::SeqCst);
    Ok(())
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
    if let Some(get_integerv) = gl_get_integerv(api) {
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
    glib::MainContext::default().invoke(move || {
        let area = gtk::GLArea::from_glib_none(area_ptr as *mut gtk::ffi::GtkGLArea);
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
        let symbol = unsafe { (api.egl_get_proc)(name) };
        if !symbol.is_null() {
            return symbol;
        }
    }
    // Core OpenGL entry points are often absent from eglGetProcAddress.
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    unsafe { dlsym(ptr::null_mut(), name) }
}

fn gl_get_integerv(api: &RenderApi) -> Option<FnGlGetIntegerv> {
    let _ = api;
    let symbol = resolve_gl_proc(c"glGetIntegerv".as_ptr());
    if symbol.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute(symbol) })
    }
}

fn render_api() -> Result<&'static RenderApi, String> {
    RENDER_API
        .get_or_init(load_render_api)
        .as_ref()
        .map_err(|err| err.clone())
}

fn load_render_api() -> Result<RenderApi, String> {
    let mpv = open_first(&["libmpv.so.2", "libmpv.so.1", "libmpv.so"])
        .map_err(|err| format!("libmpv render arayüzü yüklenemedi: {err}"))?;
    let egl = open_first(&["libEGL.so.1", "libEGL.so"])
        .map_err(|err| format!("OpenGL yükleyici açılamadı: {err}"))?;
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
            egl_get_proc: *egl
                .get(b"eglGetProcAddress\0")
                .map_err(|_| "eglGetProcAddress bulunamadı".to_string())?,
            _mpv: mpv,
            _egl: egl,
        })
    }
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

pub fn free_render_context() {
    let session = SESSION.lock().ok().and_then(|mut guard| guard.take());
    if let (Some(session), Some(Ok(api))) = (session, RENDER_API.get()) {
        unsafe { (api.free)(session.render_ctx as *mut c_void) };
        let _ = session.area;
    }
}
