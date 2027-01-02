//! Cross-platform single-instance enforcement for Linux and Windows.
//!
//! Ensures only one Flux IPTV Player window can run at a time:
//! - Linux: Unix domain socket in `$XDG_RUNTIME_DIR` (with stale-socket recovery after crashes).
//! - Windows: Win32 named mutex (`CreateMutexW`) + authenticated loopback focus wake.
//! When a second launch occurs, it wakes and focuses the existing main window and exits cleanly.

use tauri::{AppHandle, Manager};

pub fn focus_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(unix)]
mod imp {
    use super::focus_main_window;
    use std::io::{Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;
    use tauri::AppHandle;

    const FOCUS_CMD: &[u8] = b"FOCUS\n";

    pub struct SingleInstanceGuard {
        listener: Option<UnixListener>,
        sock_path: PathBuf,
        shutdown: Arc<AtomicBool>,
    }

    fn default_socket_path() -> PathBuf {
        if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
            let dir = PathBuf::from(runtime_dir);
            if dir.is_dir() {
                return dir.join("com.fluxiptv.player.instance.sock");
            }
        }
        let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
        let safe_user: String = user
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        std::env::temp_dir().join(format!("com.fluxiptv.player.{safe_user}.sock"))
    }

    fn try_signal_existing(sock_path: &Path) -> bool {
        if let Ok(mut stream) = UnixStream::connect(sock_path) {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
            let _ = stream.write_all(FOCUS_CMD);
            let _ = stream.flush();
            return true;
        }
        false
    }

    pub fn acquire() -> Option<SingleInstanceGuard> {
        acquire_at(default_socket_path())
    }

    pub fn acquire_at(sock_path: PathBuf) -> Option<SingleInstanceGuard> {
        if try_signal_existing(&sock_path) {
            return None;
        }

        // Remove stale socket file left behind after an unclean crash.
        let _ = std::fs::remove_file(&sock_path);

        match UnixListener::bind(&sock_path) {
            Ok(listener) => Some(SingleInstanceGuard {
                listener: Some(listener),
                sock_path,
                shutdown: Arc::new(AtomicBool::new(false)),
            }),
            Err(_) => {
                // Handle simultaneous double-click race: another instance just bound it.
                if try_signal_existing(&sock_path) {
                    return None;
                }
                // Fallback: don't block startup if runtime dir is unexpectedly read-only.
                Some(SingleInstanceGuard {
                    listener: None,
                    sock_path,
                    shutdown: Arc::new(AtomicBool::new(false)),
                })
            }
        }
    }

    impl SingleInstanceGuard {
        pub fn attach_focus_listener(&mut self, app: AppHandle) {
            self.attach_callback(move || {
                focus_main_window(&app);
            });
        }

        pub fn attach_callback<F>(&mut self, on_focus: F)
        where
            F: Fn() + Send + 'static,
        {
            let Some(listener) = self.listener.take() else {
                return;
            };
            let _ = listener.set_nonblocking(true);
            let shutdown = Arc::clone(&self.shutdown);
            std::thread::Builder::new()
                .name("flux-single-instance".into())
                .spawn(move || {
                    while !shutdown.load(Ordering::Relaxed) {
                        match listener.accept() {
                            Ok((mut stream, _)) => {
                                let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                                let mut buf = [0u8; 32];
                                if let Ok(n) = stream.read(&mut buf) {
                                    if std::str::from_utf8(&buf[..n])
                                        .map(|s| s.trim() == "FOCUS")
                                        .unwrap_or(false)
                                    {
                                        on_focus();
                                    }
                                }
                            }
                            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                                std::thread::sleep(Duration::from_millis(120));
                            }
                            Err(_) => break,
                        }
                    }
                })
                .ok();
        }
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            self.shutdown.store(true, Ordering::SeqCst);
            let _ = std::fs::remove_file(&self.sock_path);
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::focus_main_window;
    use std::ffi::c_void;
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;
    use tauri::AppHandle;

    const ERROR_ALREADY_EXISTS: u32 = 183;
    const ASFW_ANY: u32 = 0xFFFF_FFFF;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *mut c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> *mut c_void;
        fn GetLastError() -> u32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(dw_process_id: u32) -> i32;
    }

    pub struct SingleInstanceGuard {
        mutex_handle: *mut c_void,
        listener: Option<TcpListener>,
        token: String,
        port_file: PathBuf,
        shutdown: Arc<AtomicBool>,
    }

    unsafe impl Send for SingleInstanceGuard {}
    unsafe impl Sync for SingleInstanceGuard {}

    fn port_file_path() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("FluxIPTV")
            .join("instance.lock")
    }

    fn signal_existing(port_file: &PathBuf) {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
        let Ok(raw) = std::fs::read_to_string(port_file) else {
            return;
        };
        let Some((port_str, token)) = raw.trim().split_once(':') else {
            return;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            return;
        };
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
            let _ = write!(stream, "FOCUS {token}\n");
            let _ = stream.flush();
        }
    }

    pub fn acquire() -> Option<SingleInstanceGuard> {
        let port_file = port_file_path();
        let wide_name: Vec<u16> = "Local\\com.fluxiptv.player.single_instance\0"
            .encode_utf16()
            .collect();
        let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 1, wide_name.as_ptr()) };
        if !handle.is_null() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            signal_existing(&port_file);
            unsafe {
                let _ = CloseHandle(handle);
            }
            return None;
        }

        let token = uuid::Uuid::new_v4().simple().to_string();
        let listener = TcpListener::bind("127.0.0.1:0").ok();
        if let Some(ref l) = listener {
            if let Ok(addr) = l.local_addr() {
                if let Some(parent) = port_file.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&port_file, format!("{}:{token}", addr.port()));
            }
        }

        Some(SingleInstanceGuard {
            mutex_handle: handle,
            listener,
            token,
            port_file,
            shutdown: Arc::new(AtomicBool::new(false)),
        })
    }

    impl SingleInstanceGuard {
        pub fn attach_focus_listener(&mut self, app: AppHandle) {
            let Some(listener) = self.listener.take() else {
                return;
            };
            let _ = listener.set_nonblocking(true);
            let expected = format!("FOCUS {}", self.token);
            let shutdown = Arc::clone(&self.shutdown);
            std::thread::Builder::new()
                .name("flux-single-instance".into())
                .spawn(move || {
                    while !shutdown.load(Ordering::Relaxed) {
                        match listener.accept() {
                            Ok((mut stream, _)) => {
                                let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                                let mut buf = [0u8; 96];
                                if let Ok(n) = stream.read(&mut buf) {
                                    if std::str::from_utf8(&buf[..n])
                                        .map(|s| s.trim() == expected)
                                        .unwrap_or(false)
                                    {
                                        focus_main_window(&app);
                                    }
                                }
                            }
                            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                                std::thread::sleep(Duration::from_millis(120));
                            }
                            Err(_) => break,
                        }
                    }
                })
                .ok();
        }
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            self.shutdown.store(true, Ordering::SeqCst);
            let _ = std::fs::remove_file(&self.port_file);
            if !self.mutex_handle.is_null() {
                unsafe {
                    let _ = CloseHandle(self.mutex_handle);
                }
                self.mutex_handle = std::ptr::null_mut();
            }
        }
    }
}

pub use imp::{acquire, SingleInstanceGuard};

#[cfg(all(test, unix))]
mod tests {
    use super::imp::acquire_at;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    #[test]
    fn second_instance_exits_and_wakes_primary_window() {
        let sock = std::env::temp_dir().join(format!(
            "fluxiptv-single-instance-test-{}.sock",
            uuid::Uuid::new_v4().simple()
        ));
        let mut first = acquire_at(sock.clone()).expect("first instance must acquire lock");
        let focused = Arc::new(AtomicUsize::new(0));
        let focused_clone = Arc::clone(&focused);
        first.attach_callback(move || {
            focused_clone.fetch_add(1, Ordering::SeqCst);
        });

        // Second launch must be rejected and wake the first instance.
        assert!(acquire_at(sock.clone()).is_none());

        for _ in 0..20 {
            if focused.load(Ordering::SeqCst) > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        assert_eq!(focused.load(Ordering::SeqCst), 1);

        // After primary exits, a fresh launch acquires cleanly again.
        drop(first);
        let third = acquire_at(sock);
        assert!(third.is_some());
    }
}
