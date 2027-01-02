//! Zero-copy native Wayland video output via wl_subsurface + wl_egl_window.
//!
//! GTK3 on Wayland composites widgets through a CPU Cairo wl_shm surface, so GtkGLArea
//! forces a full-window glReadPixels() GPU->CPU stall on every single frame and mouse move.
//! Instead, we attach a desynchronized wl_subsurface below the transparent WebKitGTK window
//! and render libmpv OpenGL frames directly into a wl_egl_window on a dedicated thread so
//! KWin/GNOME composites video and HUD 100% on the GPU with zero main-thread blocking.

use super::MpvController;
use gtk::glib;
use gtk::prelude::*;
use libloading::{Library, Symbol};
use std::ffi::{c_char, c_int, c_uint, c_void, CString};
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use tauri::WebviewWindow;
use wayland_backend::client::ObjectId;
use wayland_backend::sys::client::Backend;
use wayland_client::protocol::{wl_compositor, wl_registry, wl_subcompositor, wl_subsurface, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_egl::WlEglSurface;

const MPV_RENDER_PARAM_API_TYPE: c_int = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: c_int = 3;
const MPV_RENDER_PARAM_FLIP_Y: c_int = 4;
const MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 6;
const MPV_RENDER_PARAM_WL_DISPLAY: c_int = 9;
const MPV_RENDER_UPDATE_FRAME: u64 = 1;

// Standard EGL constants
const EGL_NONE: c_int = 0x3038;
const EGL_RED_SIZE: c_int = 0x3024;
const EGL_GREEN_SIZE: c_int = 0x3023;
const EGL_BLUE_SIZE: c_int = 0x3022;
const EGL_ALPHA_SIZE: c_int = 0x3021;
const EGL_SURFACE_TYPE: c_int = 0x3033;
const EGL_WINDOW_BIT: c_int = 0x0004;
const EGL_RENDERABLE_TYPE: c_int = 0x3040;
const EGL_OPENGL_BIT: c_int = 0x0008;
const EGL_OPENGL_ES2_BIT: c_int = 0x0004;
const EGL_OPENGL_API: c_uint = 0x30A2;
const EGL_OPENGL_ES_API: c_uint = 0x30A0;
const EGL_CONTEXT_CLIENT_VERSION: c_int = 0x3098;
const EGL_PLATFORM_WAYLAND_KHR: c_uint = 0x31D8;

type FnRenderCreate =
    unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *mut MpvRenderParam) -> c_int;
type FnRenderFree = unsafe extern "C" fn(*mut c_void);
type FnRenderRender = unsafe extern "C" fn(*mut c_void, *mut MpvRenderParam) -> c_int;
type FnRenderUpdate = unsafe extern "C" fn(*mut c_void) -> u64;
type FnRenderReportSwap = unsafe extern "C" fn(*mut c_void);
type FnRenderSetUpdate =
    unsafe extern "C" fn(*mut c_void, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void);

type FnEglGetProcAddress = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type FnEglGetDisplay = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnEglGetPlatformDisplay =
    unsafe extern "C" fn(c_uint, *mut c_void, *const isize) -> *mut c_void;
type FnEglInitialize = unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> c_uint;
type FnEglBindApi = unsafe extern "C" fn(c_uint) -> c_uint;
type FnEglChooseConfig =
    unsafe extern "C" fn(*mut c_void, *const c_int, *mut *mut c_void, c_int, *mut c_int) -> c_uint;
type FnEglCreateContext =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const c_int) -> *mut c_void;
type FnEglDestroyContext = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_uint;
type FnEglCreateWindowSurface =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *const c_int) -> *mut c_void;
type FnEglDestroySurface = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_uint;
type FnEglMakeCurrent =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, *mut c_void) -> c_uint;
type FnEglSwapBuffers = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_uint;
type FnEglSwapInterval = unsafe extern "C" fn(*mut c_void, c_int) -> c_uint;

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

struct WaylandApis {
    _mpv: Library,
    _egl: Library,
    _gl: Option<Library>,
    _gles: Option<Library>,
    render_create: FnRenderCreate,
    render_free: FnRenderFree,
    render_render: FnRenderRender,
    render_update: FnRenderUpdate,
    render_report_swap: FnRenderReportSwap,
    render_set_update: FnRenderSetUpdate,
    egl_get_proc: FnEglGetProcAddress,
    egl_get_display: FnEglGetDisplay,
    egl_get_platform_display: Option<FnEglGetPlatformDisplay>,
    egl_initialize: FnEglInitialize,
    egl_bind_api: FnEglBindApi,
    egl_choose_config: FnEglChooseConfig,
    egl_create_context: FnEglCreateContext,
    egl_destroy_context: FnEglDestroyContext,
    egl_create_window_surface: FnEglCreateWindowSurface,
    egl_destroy_surface: FnEglDestroySurface,
    egl_make_current: FnEglMakeCurrent,
    egl_swap_buffers: FnEglSwapBuffers,
    egl_swap_interval: FnEglSwapInterval,
}

struct SharedState {
    width_px: i32,
    height_px: i32,
    dirty: bool,
    force_redraw: bool,
    shutdown: bool,
}

struct WakeSignal {
    state: Mutex<SharedState>,
    cv: Condvar,
}

impl WakeSignal {
    fn new(w: i32, h: i32) -> Self {
        Self {
            state: Mutex::new(SharedState {
                width_px: w.max(1),
                height_px: h.max(1),
                dirty: true,
                force_redraw: true,
                shutdown: false,
            }),
            cv: Condvar::new(),
        }
    }

    fn wake_frame(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.dirty = true;
            self.cv.notify_one();
        }
    }

    fn notify_resize(&self, w: i32, h: i32) {
        if let Ok(mut st) = self.state.lock() {
            st.width_px = w.max(1);
            st.height_px = h.max(1);
            st.dirty = true;
            st.force_redraw = true;
            self.cv.notify_one();
        }
    }

    fn request_shutdown(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.shutdown = true;
            self.cv.notify_all();
        }
    }
}

struct SendEglSurface(WlEglSurface);

// WlEglSurface is only accessed from the dedicated render thread once created
// (resize and drop happen exclusively on that thread, after eglDestroySurface).
unsafe impl Send for SendEglSurface {}

struct WaylandSubsurfaceHandles {
    conn: Connection,
    video_surface: wl_surface::WlSurface,
    subsurface: wl_subsurface::WlSubsurface,
    last_geom: (i32, i32, i32, i32, i32),
}

struct SubsurfaceSession {
    wake: Arc<WakeSignal>,
    render_thread: Option<std::thread::JoinHandle<()>>,
}

static APIS: OnceLock<Result<WaylandApis, String>> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static SESSION: Mutex<Option<SubsurfaceSession>> = Mutex::new(None);
static WAKE_PTR: Mutex<Option<Arc<WakeSignal>>> = Mutex::new(None);

#[derive(Default)]
struct RegistryState {
    compositor: Option<wl_compositor::WlCompositor>,
    subcompositor: Option<wl_subcompositor::WlSubcompositor>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for RegistryState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" => {
                    state.compositor =
                        Some(registry.bind::<wl_compositor::WlCompositor, _, _>(
                            name,
                            version.min(4),
                            qh,
                            (),
                        ));
                }
                "wl_subcompositor" => {
                    state.subcompositor = Some(
                        registry.bind::<wl_subcompositor::WlSubcompositor, _, _>(
                            name,
                            version.min(1),
                            qh,
                            (),
                        ),
                    );
                }
                _ => {}
            }
        }
    }
}

wayland_client::delegate_noop!(RegistryState: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(RegistryState: ignore wl_subcompositor::WlSubcompositor);
wayland_client::delegate_noop!(RegistryState: ignore wl_surface::WlSurface);
wayland_client::delegate_noop!(RegistryState: ignore wl_subsurface::WlSubsurface);
wayland_client::delegate_noop!(RegistryState: ignore wayland_client::protocol::wl_region::WlRegion);

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

pub fn shutdown() {
    ACTIVE.store(false, Ordering::SeqCst);
    if let Ok(mut guard) = WAKE_PTR.lock() {
        *guard = None;
    }
    let session = SESSION.lock().ok().and_then(|mut guard| guard.take());
    if let Some(mut session) = session {
        session.wake.request_shutdown();
        if let Some(handle) = session.render_thread.take() {
            let _ = handle.join();
        }
    }
}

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
    if is_active() {
        return Ok(());
    }

    // Verify libraries before creating any Wayland objects or initializing libmpv.
    let _apis = apis()?;

    let (wl_display_addr, egl_surface, init_w, init_h, wake) =
        run_on_main(window, {
            let win = window.clone();
            move || setup_subsurface_on_main(&win)
        })??;

    if let Err(err) = mpv.init_render(
        hwdec,
        deinterlace,
        volume,
        auto_reconnect,
        cache_mb,
        disk_cache,
    ) {
        wake.request_shutdown();
        drop(egl_surface);
        return Err(err);
    }

    let mpv_ctx_addr = match mpv.raw_context() {
        Ok(ctx) => ctx as usize,
        Err(err) => {
            wake.request_shutdown();
            drop(egl_surface);
            mpv.shutdown();
            return Err(err);
        }
    };

    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let thread_wake = Arc::clone(&wake);
    if let Ok(mut guard) = WAKE_PTR.lock() {
        *guard = Some(Arc::clone(&wake));
    }

    let render_thread = std::thread::Builder::new()
        .name("flux-wayland-mpv".into())
        .spawn(move || {
            run_render_thread(
                wl_display_addr,
                egl_surface,
                mpv_ctx_addr,
                init_w,
                init_h,
                thread_wake,
                ready_tx,
            );
        })
        .map_err(|e| format!("Wayland video iş parçacığı başlatılamadı: {e}"))?;

    match ready_rx.recv() {
        Ok(Ok(())) => {
            if let Ok(mut guard) = SESSION.lock() {
                *guard = Some(SubsurfaceSession {
                    wake,
                    render_thread: Some(render_thread),
                });
            }
            ACTIVE.store(true, Ordering::SeqCst);
            Ok(())
        }
        Ok(Err(err)) => {
            wake.request_shutdown();
            let _ = render_thread.join();
            shutdown();
            mpv.shutdown();
            Err(err)
        }
        Err(_) => {
            wake.request_shutdown();
            let _ = render_thread.join();
            shutdown();
            mpv.shutdown();
            Err("Wayland video iş parçacığı beklenmedik şekilde sonlandı.".into())
        }
    }
}

fn setup_subsurface_on_main(
    window: &WebviewWindow,
) -> Result<(usize, SendEglSurface, i32, i32, Arc<WakeSignal>), String> {
    let display = gtk::gdk::Display::default().ok_or("GDK ekranı bulunamadı.")?;
    if !display.backend().is_wayland() {
        return Err("Wayland oturumu değil.".into());
    }

    let gtk_window = window
        .gtk_window()
        .map_err(|e| format!("GTK penceresi alınamadı: {e}"))?;
    let gdk_window = gtk_window
        .window()
        .ok_or("GTK pencere yüzeyi henüz hazır değil.")?;
    let vbox = window
        .default_vbox()
        .map_err(|e| format!("Pencere yerleşimi alınamadı: {e}"))?;

    let (wl_display_ptr, parent_wl_surface_ptr) = get_gtk_wayland_handles(&gdk_window)?;

    let backend = unsafe { Backend::from_foreign_display(wl_display_ptr.cast()) };
    let conn = Connection::from_backend(backend);
    let mut event_queue = conn.new_event_queue::<RegistryState>();
    let qh = event_queue.handle();
    let wl_display = conn.display();
    let _registry = wl_display.get_registry(&qh, ());

    let mut reg_state = RegistryState::default();
    event_queue
        .roundtrip(&mut reg_state)
        .map_err(|e| format!("Wayland kayıt defteri okunamadı: {e}"))?;

    let compositor = reg_state
        .compositor
        .ok_or("Wayland wl_compositor bulunamadı.")?;
    let subcompositor = reg_state
        .subcompositor
        .ok_or("Wayland wl_subcompositor bulunamadı.")?;

    let parent_id = unsafe {
        ObjectId::from_ptr(
            wl_surface::WlSurface::interface(),
            parent_wl_surface_ptr.cast(),
        )
    }
    .map_err(|e| format!("Üst Wayland yüzeyi bağlanamadı: {e}"))?;
    let parent_surface = wl_surface::WlSurface::from_id(&conn, parent_id)
        .map_err(|e| format!("Üst Wayland yüzeyi çözülemedi: {e}"))?;

    let video_surface = compositor.create_surface(&qh, ());
    let empty_region = compositor.create_region(&qh, ());
    video_surface.set_input_region(Some(&empty_region));
    empty_region.destroy();

    let subsurface = subcompositor.get_subsurface(&video_surface, &parent_surface, &qh, ());
    subsurface.place_below(&parent_surface);
    subsurface.set_desync();

    let (x, y, w, h, scale) = compute_content_geometry(&gtk_window, &vbox);
    let px_w = (w * scale).max(1);
    let px_h = (h * scale).max(1);

    subsurface.set_position(x, y);
    video_surface.set_buffer_scale(scale);
    let egl_window = WlEglSurface::new(video_surface.id(), px_w, px_h)
        .map_err(|e| format!("Wayland EGL penceresi oluşturulamadı: {e}"))?;
    video_surface.commit();
    parent_surface.commit();
    let _ = conn.flush();

    let wake = Arc::new(WakeSignal::new(px_w, px_h));

    // Keep Wayland handles alive on the GTK main thread and sync geometry on every resize/scale change.
    let handles = std::rc::Rc::new(std::cell::RefCell::new(Some(WaylandSubsurfaceHandles {
        conn,
        video_surface,
        subsurface,
        last_geom: (x, y, w, h, scale),
    })));

    let sync_geom = {
        let handles = std::rc::Rc::clone(&handles);
        let wake = Arc::clone(&wake);
        let gtk_win_ref = gtk_window.clone();
        let vbox_ref = vbox.clone();
        move || {
            let mut borrow = handles.borrow_mut();
            let Some(h_ref) = borrow.as_mut() else {
                return;
            };
            let geom = compute_content_geometry(&gtk_win_ref, &vbox_ref);
            if geom == h_ref.last_geom {
                return;
            }
            h_ref.last_geom = geom;
            let (nx, ny, nw, nh, nscale) = geom;
            let n_px_w = (nw * nscale).max(1);
            let n_px_h = (nh * nscale).max(1);
            h_ref.subsurface.set_position(nx, ny);
            h_ref.video_surface.set_buffer_scale(nscale);
            let _ = h_ref.conn.flush();
            wake.notify_resize(n_px_w, n_px_h);
        }
    };

    vbox.connect_size_allocate({
        let sync_geom = sync_geom.clone();
        move |_, _| sync_geom()
    });
    gtk_window.connect_configure_event({
        let sync_geom = sync_geom.clone();
        move |_, _| {
            sync_geom();
            false
        }
    });
    gtk_window.connect_unrealize({
        let handles = std::rc::Rc::clone(&handles);
        move |_| {
            shutdown();
            *handles.borrow_mut() = None;
        }
    });

    Ok((wl_display_ptr as usize, SendEglSurface(egl_window), px_w, px_h, wake))
}

fn compute_content_geometry(gtk_window: &gtk::ApplicationWindow, vbox: &gtk::Box) -> (i32, i32, i32, i32, i32) {
    let alloc = vbox.allocation();
    let (x, y) = vbox.translate_coordinates(gtk_window, 0, 0).unwrap_or((0, 0));
    let scale = gtk_window.scale_factor().max(1);
    (x, y, alloc.width().max(1), alloc.height().max(1), scale)
}

fn run_render_thread(
    wl_display_addr: usize,
    egl_window: SendEglSurface,
    mpv_ctx_addr: usize,
    init_w: i32,
    init_h: i32,
    wake: Arc<WakeSignal>,
    ready_tx: std::sync::mpsc::Sender<Result<(), String>>,
) {
    let apis = match apis() {
        Ok(a) => a,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };

    let wl_display = wl_display_addr as *mut c_void;
    let egl_dpy = if let Some(get_platform) = apis.egl_get_platform_display {
        let dpy = unsafe { get_platform(EGL_PLATFORM_WAYLAND_KHR, wl_display, ptr::null()) };
        if dpy.is_null() {
            unsafe { (apis.egl_get_display)(wl_display) }
        } else {
            dpy
        }
    } else {
        unsafe { (apis.egl_get_display)(wl_display) }
    };
    if egl_dpy.is_null() {
        let _ = ready_tx.send(Err("Wayland EGL ekranı açılamadı.".into()));
        return;
    }

    let mut major = 0;
    let mut minor = 0;
    if unsafe { (apis.egl_initialize)(egl_dpy, &mut major, &mut minor) } == 0 {
        let _ = ready_tx.send(Err("Wayland EGL başlatılamadı.".into()));
        return;
    }

    // Prefer desktop OpenGL, fall back cleanly to OpenGL ES 2/3.
    let (egl_cfg, egl_ctx) = match create_egl_context(apis, egl_dpy, false)
        .or_else(|_| create_egl_context(apis, egl_dpy, true))
    {
        Ok(pair) => pair,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };

    let egl_surf = unsafe {
        (apis.egl_create_window_surface)(
            egl_dpy,
            egl_cfg,
            egl_window.0.ptr() as *mut c_void,
            ptr::null(),
        )
    };
    if egl_surf.is_null() {
        unsafe { (apis.egl_destroy_context)(egl_dpy, egl_ctx) };
        let _ = ready_tx.send(Err("Wayland EGL pencere yüzeyi oluşturulamadı.".into()));
        return;
    }

    if unsafe { (apis.egl_make_current)(egl_dpy, egl_surf, egl_surf, egl_ctx) } == 0 {
        unsafe {
            (apis.egl_destroy_surface)(egl_dpy, egl_surf);
            (apis.egl_destroy_context)(egl_dpy, egl_ctx);
        }
        let _ = ready_tx.send(Err("Wayland EGL bağlamı etkinleştirilemedi.".into()));
        return;
    }

    // Non-blocking swap: mpv paces frames and Wayland guarantees tear-free composition.
    unsafe { (apis.egl_swap_interval)(egl_dpy, 0) };

    let mut init = MpvOpenglInitParams {
        get_proc_address,
        get_proc_address_ctx: ptr::null_mut(),
    };
    let api_type = CString::new("opengl").unwrap();
    let mut params = [
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_API_TYPE,
            data: api_type.as_ptr() as *mut c_void,
        },
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
            data: &mut init as *mut _ as *mut c_void,
        },
        MpvRenderParam {
            type_: MPV_RENDER_PARAM_WL_DISPLAY,
            data: wl_display,
        },
        MpvRenderParam {
            type_: 0,
            data: ptr::null_mut(),
        },
    ];

    let mut render_ctx: *mut c_void = ptr::null_mut();
    let rc = unsafe {
        (apis.render_create)(
            &mut render_ctx,
            mpv_ctx_addr as *mut c_void,
            params.as_mut_ptr(),
        )
    };
    if rc < 0 || render_ctx.is_null() {
        unsafe {
            (apis.egl_make_current)(egl_dpy, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            (apis.egl_destroy_surface)(egl_dpy, egl_surf);
            (apis.egl_destroy_context)(egl_dpy, egl_ctx);
        }
        let _ = ready_tx.send(Err(format!(
            "Wayland subsurface mpv render bağlamı açılamadı (kod {rc})."
        )));
        return;
    }

    unsafe {
        (apis.render_set_update)(render_ctx, Some(on_mpv_update), ptr::null_mut());
    }

    // Initial black frame so subsurface has a valid buffer immediately.
    let mut cur_w = init_w;
    let mut cur_h = init_h;
    render_single_frame(apis, render_ctx, egl_dpy, egl_surf, cur_w, cur_h);
    let _ = ready_tx.send(Ok(()));

    loop {
        let (w, h, force_redraw) = {
            let mut st = match wake.state.lock() {
                Ok(guard) => guard,
                Err(_) => break,
            };
            while !st.dirty && !st.shutdown {
                st = match wake.cv.wait(st) {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
            }
            if st.shutdown {
                break;
            }
            st.dirty = false;
            let force = st.force_redraw;
            st.force_redraw = false;
            (st.width_px, st.height_px, force)
        };

        if w != cur_w || h != cur_h {
            egl_window.0.resize(w, h, 0, 0);
            cur_w = w;
            cur_h = h;
        }

        let flags = unsafe { (apis.render_update)(render_ctx) };
        if (flags & MPV_RENDER_UPDATE_FRAME) != 0 || force_redraw {
            render_single_frame(apis, render_ctx, egl_dpy, egl_surf, cur_w, cur_h);
        }
    }

    unsafe {
        (apis.render_set_update)(render_ctx, None, ptr::null_mut());
        (apis.render_free)(render_ctx);
        (apis.egl_make_current)(egl_dpy, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        (apis.egl_destroy_surface)(egl_dpy, egl_surf);
        (apis.egl_destroy_context)(egl_dpy, egl_ctx);
    }
    drop(egl_window);
}

fn render_single_frame(
    apis: &WaylandApis,
    render_ctx: *mut c_void,
    egl_dpy: *mut c_void,
    egl_surf: *mut c_void,
    w: i32,
    h: i32,
) {
    let mut fbo = MpvOpenglFbo {
        fbo: 0,
        w: w.max(1),
        h: h.max(1),
        internal_format: 0,
    };
    let mut flip_y: c_int = 1;
    let mut block: c_int = 0;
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
            data: &mut block as *mut _ as *mut c_void,
        },
        MpvRenderParam {
            type_: 0,
            data: ptr::null_mut(),
        },
    ];
    unsafe {
        (apis.render_render)(render_ctx, params.as_mut_ptr());
        (apis.egl_swap_buffers)(egl_dpy, egl_surf);
        (apis.render_report_swap)(render_ctx);
    }
}

fn create_egl_context(
    apis: &WaylandApis,
    egl_dpy: *mut c_void,
    use_gles: bool,
) -> Result<(*mut c_void, *mut c_void), String> {
    let api_enum = if use_gles {
        EGL_OPENGL_ES_API
    } else {
        EGL_OPENGL_API
    };
    if unsafe { (apis.egl_bind_api)(api_enum) } == 0 {
        return Err("EGL API bağlanamadı.".into());
    }
    let renderable = if use_gles {
        EGL_OPENGL_ES2_BIT
    } else {
        EGL_OPENGL_BIT
    };
    let cfg_attrs = [
        EGL_SURFACE_TYPE,
        EGL_WINDOW_BIT,
        EGL_RENDERABLE_TYPE,
        renderable,
        EGL_RED_SIZE,
        8,
        EGL_GREEN_SIZE,
        8,
        EGL_BLUE_SIZE,
        8,
        EGL_ALPHA_SIZE,
        0,
        EGL_NONE,
    ];
    let mut cfg: *mut c_void = ptr::null_mut();
    let mut num_cfg: c_int = 0;
    if unsafe { (apis.egl_choose_config)(egl_dpy, cfg_attrs.as_ptr(), &mut cfg, 1, &mut num_cfg) }
        == 0
        || num_cfg < 1
        || cfg.is_null()
    {
        return Err("Uygun EGL yapılandırması bulunamadı.".into());
    }

    let ctx_attrs_gles = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
    let ctx_attrs_gl = [EGL_NONE];
    let ctx = unsafe {
        (apis.egl_create_context)(
            egl_dpy,
            cfg,
            ptr::null_mut(),
            if use_gles {
                ctx_attrs_gles.as_ptr()
            } else {
                ctx_attrs_gl.as_ptr()
            },
        )
    };
    if ctx.is_null() {
        return Err("EGL bağlamı oluşturulamadı.".into());
    }
    Ok((cfg, ctx))
}

unsafe extern "C" fn on_mpv_update(_ctx: *mut c_void) {
    if let Ok(guard) = WAKE_PTR.lock() {
        if let Some(wake) = guard.as_ref() {
            wake.wake_frame();
        }
    }
}

unsafe extern "C" fn get_proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    if name.is_null() {
        return ptr::null_mut();
    }
    if let Some(Ok(apis)) = APIS.get() {
        let sym = (apis.egl_get_proc)(name);
        if !sym.is_null() {
            return sym;
        }
        if let Ok(s) = std::ffi::CStr::from_ptr(name).to_str() {
            let bytes = format!("{s}\0");
            if let Some(ref gl) = apis._gl {
                if let Ok(ptr_sym) = gl.get::<*mut c_void>(bytes.as_bytes()) {
                    if !(*ptr_sym).is_null() {
                        return *ptr_sym;
                    }
                }
            }
            if let Some(ref gles) = apis._gles {
                if let Ok(ptr_sym) = gles.get::<*mut c_void>(bytes.as_bytes()) {
                    if !(*ptr_sym).is_null() {
                        return *ptr_sym;
                    }
                }
            }
        }
    }
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    dlsym(ptr::null_mut(), name)
}

fn get_gtk_wayland_handles(
    gdk_window: &gtk::gdk::Window,
) -> Result<(*mut c_void, *mut c_void), String> {
    let lib = unsafe { Library::new("libgdk-3.so.0") }
        .map_err(|e| format!("libgdk-3.so.0 yüklenemedi: {e}"))?;
    unsafe {
        let get_display: Symbol<unsafe extern "C" fn() -> *mut c_void> = lib
            .get(b"gdk_display_get_default\0")
            .map_err(|_| "gdk_display_get_default bulunamadı".to_string())?;
        let get_wl_display: Symbol<unsafe extern "C" fn(*mut c_void) -> *mut c_void> = lib
            .get(b"gdk_wayland_display_get_wl_display\0")
            .map_err(|_| "gdk_wayland_display_get_wl_display bulunamadı".to_string())?;
        let get_wl_surface: Symbol<unsafe extern "C" fn(*mut c_void) -> *mut c_void> = lib
            .get(b"gdk_wayland_window_get_wl_surface\0")
            .map_err(|_| "gdk_wayland_window_get_wl_surface bulunamadı".to_string())?;

        let gdk_dpy = get_display();
        if gdk_dpy.is_null() {
            return Err("GDK ekranı alınamadı.".into());
        }
        let wl_dpy = get_wl_display(gdk_dpy);
        if wl_dpy.is_null() {
            return Err("Wayland wl_display alınamadı.".into());
        }
        use gtk::glib::translate::ToGlibPtr;
        let gdk_win_ptr: *mut gtk::gdk::ffi::GdkWindow = gdk_window.to_glib_none().0;
        let wl_surf = get_wl_surface(gdk_win_ptr.cast());
        if wl_surf.is_null() {
            return Err("Wayland wl_surface alınamadı.".into());
        }
        Ok((wl_dpy, wl_surf))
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
        .map_err(|e| format!("Wayland kurulumu ana iş parçacığına alınamadı: {e}"))?;
    rx.recv()
        .map_err(|_| "Wayland kurulumu ana iş parçacığında tamamlanamadı.".to_string())
}

fn apis() -> Result<&'static WaylandApis, String> {
    APIS.get_or_init(load_apis).as_ref().map_err(|e| e.clone())
}

fn load_apis() -> Result<WaylandApis, String> {
    let mpv = open_first_paths(&MpvController::candidate_library_paths())
        .map_err(|e| format!("libmpv render arayüzü yüklenemedi: {e}"))?;
    let egl = open_first(&["libEGL.so.1", "libEGL.so"])
        .map_err(|e| format!("libEGL yüklenemedi: {e}"))?;
    let gl = open_first(&["libGL.so.1", "libGL.so"]).ok();
    let gles = open_first(&["libGLESv2.so.2", "libGLESv2.so"]).ok();

    unsafe {
        let egl_get_proc: FnEglGetProcAddress = *egl
            .get(b"eglGetProcAddress\0")
            .map_err(|_| "eglGetProcAddress bulunamadı".to_string())?;
        let egl_get_platform_display = egl
            .get::<FnEglGetPlatformDisplay>(b"eglGetPlatformDisplay\0")
            .ok()
            .map(|s| *s)
            .or_else(|| {
                let p = egl_get_proc(c"eglGetPlatformDisplayEXT".as_ptr());
                if p.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(p))
                }
            });

        Ok(WaylandApis {
            render_create: *mpv
                .get(b"mpv_render_context_create\0")
                .map_err(|_| "mpv_render_context_create bulunamadı".to_string())?,
            render_free: *mpv
                .get(b"mpv_render_context_free\0")
                .map_err(|_| "mpv_render_context_free bulunamadı".to_string())?,
            render_render: *mpv
                .get(b"mpv_render_context_render\0")
                .map_err(|_| "mpv_render_context_render bulunamadı".to_string())?,
            render_update: *mpv
                .get(b"mpv_render_context_update\0")
                .map_err(|_| "mpv_render_context_update bulunamadı".to_string())?,
            render_report_swap: *mpv
                .get(b"mpv_render_context_report_swap\0")
                .map_err(|_| "mpv_render_context_report_swap bulunamadı".to_string())?,
            render_set_update: *mpv
                .get(b"mpv_render_context_set_update_callback\0")
                .map_err(|_| "mpv_render_context_set_update_callback bulunamadı".to_string())?,
            egl_get_proc,
            egl_get_display: *egl
                .get(b"eglGetDisplay\0")
                .map_err(|_| "eglGetDisplay bulunamadı".to_string())?,
            egl_get_platform_display,
            egl_initialize: *egl
                .get(b"eglInitialize\0")
                .map_err(|_| "eglInitialize bulunamadı".to_string())?,
            egl_bind_api: *egl
                .get(b"eglBindAPI\0")
                .map_err(|_| "eglBindAPI bulunamadı".to_string())?,
            egl_choose_config: *egl
                .get(b"eglChooseConfig\0")
                .map_err(|_| "eglChooseConfig bulunamadı".to_string())?,
            egl_create_context: *egl
                .get(b"eglCreateContext\0")
                .map_err(|_| "eglCreateContext bulunamadı".to_string())?,
            egl_destroy_context: *egl
                .get(b"eglDestroyContext\0")
                .map_err(|_| "eglDestroyContext bulunamadı".to_string())?,
            egl_create_window_surface: *egl
                .get(b"eglCreateWindowSurface\0")
                .map_err(|_| "eglCreateWindowSurface bulunamadı".to_string())?,
            egl_destroy_surface: *egl
                .get(b"eglDestroySurface\0")
                .map_err(|_| "eglDestroySurface bulunamadı".to_string())?,
            egl_make_current: *egl
                .get(b"eglMakeCurrent\0")
                .map_err(|_| "eglMakeCurrent bulunamadı".to_string())?,
            egl_swap_buffers: *egl
                .get(b"eglSwapBuffers\0")
                .map_err(|_| "eglSwapBuffers bulunamadı".to_string())?,
            egl_swap_interval: *egl
                .get(b"eglSwapInterval\0")
                .map_err(|_| "eglSwapInterval bulunamadı".to_string())?,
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
