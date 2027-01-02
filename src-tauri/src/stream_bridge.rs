//! Single-connection local live stream bridge (`127.0.0.1`).
//!
//! Ensures the IPTV server only ever sees ONE live connection at a time and always receives
//! the configured app User-Agent (`Flux IPTV Player/<version>`):
//! - For MPEG-TS (`.ts`) streams, one upstream TCP connection feeds BOTH:
//!   - `/preview/<session>.m3u8` + `/seg/<session>/<seq>.ts` (188-byte PAT-aligned RAM HLS segments
//!     for the Live TV preview `<video>` element on Linux GStreamer & Windows hls.js), AND
//!   - `/stream/<session>.ts` (raw MPEG-TS byte stream for fullscreen `libmpv`).
//!   Expanding from preview to fullscreen on the same channel reuses the exact same open
//!   upstream TCP connection — zero second connection and instant start.
//! - For native HLS (`.m3u8`) streams, playlists and segments are proxied through this local
//!   server with the configured app User-Agent and a single shared HTTP client.

use reqwest::header::{HeaderMap, HeaderValue, ACCEPT};
use reqwest::Client;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, Mutex, Notify, RwLock};
use url::Url;

pub const DEFAULT_FLUX_USER_AGENT: &str =
    concat!("Flux IPTV Player/", env!("CARGO_PKG_VERSION"));

const TS_PACKET_SIZE: usize = 188;
const MAX_RAM_SEGMENTS: usize = 6;
const MAX_RECENT_RAW_BYTES: usize = 3 * 1024 * 1024;
const PREBUFFER_TARGET_BYTES: usize = 1200 * 1024;
const MIN_SEG_DURATION_MS: u128 = 1100;
const MAX_SEG_DURATION_MS: u128 = 2400;
const MIN_SEG_BYTES: usize = 64 * 1024;
const PREVIEW_IDLE_TIMEOUT: Duration = Duration::from_secs(9);
const RELEASED_GRACE_PERIOD: Duration = Duration::from_millis(650);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgePrepareResult {
    pub session_id: u64,
    pub local_url: String,
    pub stream_kind: String,
    pub reused: bool,
}

#[derive(Clone)]
struct TsSegment {
    seq: u64,
    duration_sec: f64,
    data: Arc<[u8]>,
}

#[derive(Clone)]
struct RawChunk {
    seq: u64,
    data: Arc<[u8]>,
    has_pat: bool,
}

struct LiveSession {
    id: u64,
    upstream_url: String,
    user_agent: String,
    is_native_hls: bool,
    http: Client,
    raw_tx: broadcast::Sender<RawChunk>,
    recent_raw: RwLock<VecDeque<RawChunk>>,
    segments: RwLock<VecDeque<TsSegment>>,
    seg_notify: Notify,
    cancel_notify: Notify,
    cancelled: AtomicBool,
    upstream_error: RwLock<Option<String>>,
    raw_subscribers: AtomicUsize,
    preview_active: AtomicBool,
    last_hls_activity: Mutex<Instant>,
    preview_released_at: Mutex<Option<Instant>>,
    live_released_at: Mutex<Option<Instant>>,
    abort_handle: Mutex<Option<tokio::task::AbortHandle>>,
}

impl LiveSession {
    fn touch_hls(&self) {
        self.preview_active.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.last_hls_activity.try_lock() {
            *guard = Instant::now();
        }
        if let Ok(mut guard) = self.preview_released_at.try_lock() {
            *guard = None;
        }
    }

    fn abort_upstream(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.abort_handle.try_lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        self.cancel_notify.notify_waiters();
        self.seg_notify.notify_waiters();
    }
}

struct StreamBridge {
    port: u16,
    active: RwLock<Option<Arc<LiveSession>>>,
    switch_lock: Mutex<()>,
    next_id: AtomicU64,
}

static BRIDGE: OnceLock<Arc<StreamBridge>> = OnceLock::new();

pub fn resolve_effective_user_agent(ua: Option<&str>) -> String {
    match ua.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) if v.eq_ignore_ascii_case("auto") || v.starts_with("Flux IPTV Player/") => {
            DEFAULT_FLUX_USER_AGENT.to_string()
        }
        Some(v) => v.to_string(),
        None => DEFAULT_FLUX_USER_AGENT.to_string(),
    }
}

fn normalize_ua(ua: Option<&str>) -> String {
    resolve_effective_user_agent(ua)
}

fn is_hls_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let without_query = lower.split('?').next().unwrap_or(&lower);
    without_query.ends_with(".m3u8") || without_query.ends_with(".m3u")
}

fn build_http_client(ua: &str) -> Result<Client, String> {
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
    Client::builder()
        .user_agent(ua)
        .default_headers(headers)
        .http1_only()
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(Duration::from_secs(15))
        .danger_accept_invalid_certs(true)
        .build()
        .map_err(|e| format!("Akış istemcisi başlatılamadı: {e}"))
}

async fn ensure_bridge() -> Result<Arc<StreamBridge>, String> {
    if let Some(b) = BRIDGE.get() {
        return Ok(Arc::clone(b));
    }

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Yerel akış köprüsü dinlenemedi: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Yerel akış portu alınamadı: {e}"))?
        .port();

    let bridge = Arc::new(StreamBridge {
        port,
        active: RwLock::new(None),
        switch_lock: Mutex::new(()),
        next_id: AtomicU64::new(1),
    });

    if BRIDGE.set(Arc::clone(&bridge)).is_err() {
        // Another caller raced us; use the winner and drop our listener.
        return Ok(Arc::clone(BRIDGE.get().unwrap()));
    }

    // Accept loop
    let accept_bridge = Arc::clone(&bridge);
    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let b = Arc::clone(&accept_bridge);
                    tokio::spawn(async move {
                        let _ = handle_client(b, stream).await;
                    });
                }
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    });

    // Idle watchdog: automatically closes upstream TCP connection when neither preview nor libmpv uses it.
    let watch_bridge = Arc::clone(&bridge);
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        loop {
            tick.tick().await;
            let maybe_session = watch_bridge.active.read().await.clone();
            let Some(session) = maybe_session else {
                continue;
            };
            if session.raw_subscribers.load(Ordering::SeqCst) > 0 {
                continue;
            }
            let now = Instant::now();
            let preview_active = session.preview_active.load(Ordering::SeqCst);
            let hls_idle = {
                let last = *session.last_hls_activity.lock().await;
                now.saturating_duration_since(last) > PREVIEW_IDLE_TIMEOUT
            };
            let released_expired = {
                let p_rel = *session.preview_released_at.lock().await;
                let l_rel = *session.live_released_at.lock().await;
                match (p_rel, l_rel) {
                    (Some(t), _) if !preview_active => {
                        now.saturating_duration_since(t) >= RELEASED_GRACE_PERIOD
                    }
                    (_, Some(t)) if !preview_active => {
                        now.saturating_duration_since(t) >= RELEASED_GRACE_PERIOD
                    }
                    _ => false,
                }
            };

            if released_expired || hls_idle {
                let mut active = watch_bridge.active.write().await;
                if active.as_ref().map(|s| s.id) == Some(session.id)
                    && session.raw_subscribers.load(Ordering::SeqCst) == 0
                {
                    session.abort_upstream();
                    *active = None;
                }
            }
        }
    });

    Ok(bridge)
}

/// Prepare a single-connection local URL for either `"preview"` or `"live"` (`libmpv`).
/// If the exact same upstream URL is already streaming, reuses the existing upstream connection!
pub async fn prepare_stream(
    upstream_url: &str,
    user_agent: Option<&str>,
    consumer: &str,
) -> Result<BridgePrepareResult, String> {
    let url = upstream_url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Yalnızca HTTP/HTTPS canlı yayınları desteklenir.".to_string());
    }
    let ua = normalize_ua(user_agent);
    let bridge = ensure_bridge().await?;
    let _guard = bridge.switch_lock.lock().await;

    // Check if we can reuse the already-open upstream connection (e.g. Preview -> Fullscreen on same channel!)
    if let Some(existing) = bridge.active.read().await.clone() {
        let has_err = existing.upstream_error.read().await.is_some();
        if existing.upstream_url == url && existing.user_agent == ua && !has_err {
            if consumer == "preview" {
                existing.touch_hls();
            } else {
                // Live player is taking over; cancel any pending idle-release timer.
                *existing.preview_released_at.lock().await = None;
                *existing.live_released_at.lock().await = None;
                *existing.last_hls_activity.lock().await = Instant::now();
            }
            let local_url = build_local_url(bridge.port, existing.id, existing.is_native_hls, consumer);
            return Ok(BridgePrepareResult {
                session_id: existing.id,
                local_url,
                stream_kind: if existing.is_native_hls {
                    "hls".to_string()
                } else {
                    "ts".to_string()
                },
                reused: true,
            });
        }
    }

    // Switching channels: abort the previous upstream connection FIRST so the IPTV server sees 0 -> 1.
    let had_previous = {
        let mut active = bridge.active.write().await;
        if let Some(old) = active.take() {
            old.abort_upstream();
            true
        } else {
            false
        }
    };
    if had_previous {
        // Brief pause lets the OS flush TCP FIN to the IPTV server before opening the next socket.
        tokio::time::sleep(Duration::from_millis(75)).await;
    }

    let is_native_hls = is_hls_url(url);
    let http = build_http_client(&ua)?;
    let session_id = bridge.next_id.fetch_add(1, Ordering::SeqCst);
    let (raw_tx, _) = broadcast::channel::<RawChunk>(256);

    let session = Arc::new(LiveSession {
        id: session_id,
        upstream_url: url.to_string(),
        user_agent: ua,
        is_native_hls,
        http,
        raw_tx,
        recent_raw: RwLock::new(VecDeque::with_capacity(128)),
        segments: RwLock::new(VecDeque::with_capacity(MAX_RAM_SEGMENTS + 1)),
        seg_notify: Notify::new(),
        cancel_notify: Notify::new(),
        cancelled: AtomicBool::new(false),
        upstream_error: RwLock::new(None),
        raw_subscribers: AtomicUsize::new(0),
        preview_active: AtomicBool::new(consumer == "preview"),
        last_hls_activity: Mutex::new(Instant::now()),
        preview_released_at: Mutex::new(None),
        live_released_at: Mutex::new(None),
        abort_handle: Mutex::new(None),
    });

    if !is_native_hls {
        let task_session = Arc::clone(&session);
        let handle = tokio::spawn(async move {
            run_ts_upstream(task_session).await;
        });
        *session.abort_handle.lock().await = Some(handle.abort_handle());
    }

    *bridge.active.write().await = Some(Arc::clone(&session));

    let local_url = build_local_url(bridge.port, session_id, is_native_hls, consumer);
    Ok(BridgePrepareResult {
        session_id,
        local_url,
        stream_kind: if is_native_hls {
            "hls".to_string()
        } else {
            "ts".to_string()
        },
        reused: false,
    })
}

fn build_local_url(port: u16, session_id: u64, is_native_hls: bool, consumer: &str) -> String {
    if is_native_hls || consumer == "preview" {
        format!("http://127.0.0.1:{port}/preview/{session_id}.m3u8")
    } else {
        format!("http://127.0.0.1:{port}/stream/{session_id}.ts")
    }
}

/// Called when `ChannelPreviewPlayer` stops/unmounts.
/// Keeps a brief 650ms grace window in case the user just clicked "Tam Ekran İzle" on the same channel.
pub async fn release_preview(session_id: Option<u64>) {
    let Some(bridge) = BRIDGE.get() else {
        return;
    };
    let active = bridge.active.read().await.clone();
    let Some(session) = active else {
        return;
    };
    if let Some(id) = session_id {
        if session.id != id {
            return;
        }
    }
    session.preview_active.store(false, Ordering::SeqCst);
    *session.preview_released_at.lock().await = Some(Instant::now());
}

/// Immediately closes the active upstream connection (used when closing the player or starting VOD).
pub async fn stop_all() {
    let Some(bridge) = BRIDGE.get() else {
        return;
    };
    let _guard = bridge.switch_lock.lock().await;
    let mut active = bridge.active.write().await;
    if let Some(old) = active.take() {
        old.abort_upstream();
    }
}

async fn run_ts_upstream(session: Arc<LiveSession>) {
    let mut segmenter = TsSegmenter::new();
    let mut reconnect_attempts = 0u32;
    let mut chunk_seq = 0u64;
    let mut recent_bytes = 0usize;

    loop {
        let resp = match session.http.get(&session.upstream_url).send().await {
            Ok(r) if r.status().is_success() => {
                reconnect_attempts = 0;
                *session.upstream_error.write().await = None;
                r
            }
            Ok(r) => {
                let code = r.status().as_u16();
                let msg = format!("Sunucu HTTP {code} döndürdü.");
                *session.upstream_error.write().await = Some(msg);
                session.seg_notify.notify_waiters();
                if reconnect_attempts >= 2
                    || (session.raw_subscribers.load(Ordering::SeqCst) == 0
                        && !session.preview_active.load(Ordering::SeqCst))
                {
                    break;
                }
                reconnect_attempts += 1;
                tokio::time::sleep(Duration::from_millis(800)).await;
                continue;
            }
            Err(err) => {
                *session.upstream_error.write().await = Some(format!("Bağlantı hatası: {err}"));
                session.seg_notify.notify_waiters();
                if reconnect_attempts >= 2
                    || (session.raw_subscribers.load(Ordering::SeqCst) == 0
                        && !session.preview_active.load(Ordering::SeqCst))
                {
                    break;
                }
                reconnect_attempts += 1;
                tokio::time::sleep(Duration::from_millis(800)).await;
                continue;
            }
        };

        let mut resp = resp;
        loop {
            match tokio::time::timeout(Duration::from_secs(20), resp.chunk()).await {
                Ok(Ok(Some(chunk))) => {
                    if chunk.is_empty() {
                        continue;
                    }
                    let shared: Arc<[u8]> = Arc::from(chunk.as_ref());
                    chunk_seq += 1;
                    let raw_chunk = RawChunk {
                        seq: chunk_seq,
                        data: Arc::clone(&shared),
                        has_pat: chunk_contains_pat(chunk.as_ref()),
                    };
                    {
                        let mut ring = session.recent_raw.write().await;
                        recent_bytes += raw_chunk.data.len();
                        ring.push_back(raw_chunk.clone());
                        while recent_bytes > MAX_RECENT_RAW_BYTES && ring.len() > 2 {
                            if let Some(old) = ring.pop_front() {
                                recent_bytes = recent_bytes.saturating_sub(old.data.len());
                            }
                        }
                    }
                    let _ = session.raw_tx.send(raw_chunk);

                    if let Some(seg) = segmenter.push(chunk.as_ref()) {
                        let mut segs = session.segments.write().await;
                        segs.push_back(seg);
                        while segs.len() > MAX_RAM_SEGMENTS {
                            segs.pop_front();
                        }
                        drop(segs);
                        session.seg_notify.notify_waiters();
                    }
                }
                Ok(Ok(None)) => break, // EOF
                Ok(Err(_)) | Err(_) => break,
            }
        }

        // Only auto-reconnect if someone is still actively watching.
        if session.raw_subscribers.load(Ordering::SeqCst) == 0
            && !session.preview_active.load(Ordering::SeqCst)
        {
            break;
        }
        reconnect_attempts += 1;
        if reconnect_attempts > 4 {
            *session.upstream_error.write().await = Some("Yayın bağlantısı koptu.".to_string());
            session.seg_notify.notify_waiters();
            break;
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
}

/// Syncs raw incoming bytes to 188-byte MPEG-TS packets, caches PAT/PMT, and emits
/// clean self-contained HLS segments aligned to PAT packets.
struct TsSegmenter {
    pending: Vec<u8>,
    current: Vec<u8>,
    seg_started_at: Instant,
    next_seq: u64,
    last_pat: Option<[u8; TS_PACKET_SIZE]>,
    pmt_pid: Option<u16>,
    last_pmt: Option<[u8; TS_PACKET_SIZE]>,
    current_has_pat: bool,
}

impl TsSegmenter {
    fn new() -> Self {
        Self {
            pending: Vec::with_capacity(TS_PACKET_SIZE * 64),
            current: Vec::with_capacity(512 * 1024),
            seg_started_at: Instant::now(),
            next_seq: 1,
            last_pat: None,
            pmt_pid: None,
            last_pmt: None,
            current_has_pat: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) -> Option<TsSegment> {
        self.pending.extend_from_slice(bytes);
        let mut produced: Option<TsSegment> = None;

        while self.pending.len() >= TS_PACKET_SIZE * 2 {
            // Ensure sync byte 0x47 alignment
            if self.pending[0] != 0x47 || self.pending[TS_PACKET_SIZE] != 0x47 {
                if let Some(pos) = self.pending[1..].iter().position(|&b| b == 0x47) {
                    self.pending.drain(..pos + 1);
                    continue;
                } else {
                    self.pending.clear();
                    break;
                }
            }

            let mut pkt = [0u8; TS_PACKET_SIZE];
            pkt.copy_from_slice(&self.pending[..TS_PACKET_SIZE]);
            self.pending.drain(..TS_PACKET_SIZE);

            let pid = (((pkt[1] & 0x1F) as u16) << 8) | (pkt[2] as u16);
            let pusi = (pkt[1] & 0x40) != 0;
            let is_pat = pid == 0x0000 && pusi;
            let is_pmt = self.pmt_pid.map(|p| p == pid && pusi).unwrap_or(false);

            let elapsed_ms = self.seg_started_at.elapsed().as_millis();
            let should_cut = (self.current.len() >= MIN_SEG_BYTES
                && ((elapsed_ms >= MIN_SEG_DURATION_MS && is_pat)
                    || elapsed_ms >= MAX_SEG_DURATION_MS))
                || (self.current.len() >= 1024 * 1024 && elapsed_ms >= 400 && is_pat)
                || self.current.len() >= 2 * 1024 * 1024;

            if should_cut {
                produced = Some(self.finalize_segment(elapsed_ms));
            }

            if is_pat {
                self.last_pat = Some(pkt);
                if let Some(extracted_pmt) = extract_pmt_pid_from_pat(&pkt) {
                    self.pmt_pid = Some(extracted_pmt);
                }
                self.current_has_pat = true;
            } else if is_pmt {
                self.last_pmt = Some(pkt);
            }

            if self.current.is_empty() && !is_pat {
                if let Some(pat) = self.last_pat {
                    self.current.extend_from_slice(&pat);
                    self.current_has_pat = true;
                }
                if let Some(pmt) = self.last_pmt {
                    self.current.extend_from_slice(&pmt);
                }
            }

            self.current.extend_from_slice(&pkt);
        }

        produced
    }

    fn finalize_segment(&mut self, elapsed_ms: u128) -> TsSegment {
        let mut data = Vec::with_capacity(self.current.len() + TS_PACKET_SIZE * 2);
        if !self.current_has_pat {
            if let Some(pat) = self.last_pat {
                data.extend_from_slice(&pat);
            }
            if let Some(pmt) = self.last_pmt {
                data.extend_from_slice(&pmt);
            }
        }
        data.append(&mut self.current);
        self.current_has_pat = false;
        self.seg_started_at = Instant::now();
        let seq = self.next_seq;
        self.next_seq += 1;
        let duration_sec = ((elapsed_ms as f64) / 1000.0).clamp(0.5, 4.0);
        TsSegment {
            seq,
            duration_sec,
            data: Arc::from(data),
        }
    }
}

fn chunk_contains_pat(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    let mut i = 0;
    while i + 3 < bytes.len() {
        if bytes[i] == 0x47
            && (bytes[i + 1] & 0x5F) == 0x40
            && bytes[i + 2] == 0x00
            && (i + TS_PACKET_SIZE >= bytes.len() || bytes[i + TS_PACKET_SIZE] == 0x47)
        {
            return true;
        }
        i += 1;
    }
    false
}

fn extract_pmt_pid_from_pat(pkt: &[u8; TS_PACKET_SIZE]) -> Option<u16> {
    let afc = (pkt[3] >> 4) & 0x03;
    let mut offset = 4usize;
    if afc == 2 || afc == 0 {
        return None;
    }
    if afc == 3 {
        let af_len = pkt.get(4).copied()? as usize;
        offset = 5 + af_len;
    }
    let pointer = *pkt.get(offset)? as usize;
    let table_start = offset + 1 + pointer;
    if table_start + 12 >= TS_PACKET_SIZE {
        return None;
    }
    if pkt[table_start] != 0x00 {
        return None;
    }
    let section_len =
        (((pkt[table_start + 1] & 0x0F) as usize) << 8) | (pkt[table_start + 2] as usize);
    let entries_start = table_start + 8;
    let entries_end = (table_start + 3 + section_len)
        .saturating_sub(4)
        .min(TS_PACKET_SIZE);
    let mut i = entries_start;
    while i + 4 <= entries_end {
        let program_num = ((pkt[i] as u16) << 8) | (pkt[i + 1] as u16);
        let pid = (((pkt[i + 2] & 0x1F) as u16) << 8) | (pkt[i + 3] as u16);
        if program_num != 0 && pid != 0 {
            return Some(pid);
        }
        i += 4;
    }
    None
}

struct RawSubscriberGuard {
    session: Arc<LiveSession>,
}

impl Drop for RawSubscriberGuard {
    fn drop(&mut self) {
        let prev = self.session.raw_subscribers.fetch_sub(1, Ordering::SeqCst);
        if prev <= 1 {
            if let Ok(mut guard) = self.session.live_released_at.try_lock() {
                *guard = Some(Instant::now());
            }
        }
    }
}

async fn handle_client(bridge: Arc<StreamBridge>, mut socket: TcpStream) -> std::io::Result<()> {
    let _ = socket.set_nodelay(true);
    let mut buf = [0u8; 4096];
    let n = match tokio::time::timeout(Duration::from_secs(5), socket.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => n,
        _ => return Ok(()),
    };
    let req_text = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_text.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");

    if method == "OPTIONS" {
        socket
            .write_all(
                b"HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nAccess-Control-Allow-Headers: *\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await?;
        return Ok(());
    }

    if method != "GET" && method != "HEAD" {
        return send_status(&mut socket, 405, "Method Not Allowed").await;
    }

    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };

    // Route 1: /stream/<session_id>.ts (raw MPEG-TS stream for libmpv)
    if let Some(rest) = path.strip_prefix("/stream/") {
        let Some(id_str) = rest.strip_suffix(".ts") else {
            return send_status(&mut socket, 404, "Not Found").await;
        };
        let Ok(session_id) = id_str.parse::<u64>() else {
            return send_status(&mut socket, 400, "Bad Request").await;
        };
        return serve_raw_ts(bridge, socket, session_id, method == "HEAD").await;
    }

    // Route 2: /preview/<session_id>.m3u8 (HLS playlist for preview or native HLS)
    if let Some(rest) = path.strip_prefix("/preview/") {
        let Some(id_str) = rest.strip_suffix(".m3u8") else {
            return send_status(&mut socket, 404, "Not Found").await;
        };
        let Ok(session_id) = id_str.parse::<u64>() else {
            return send_status(&mut socket, 400, "Bad Request").await;
        };
        return serve_hls_playlist(bridge, socket, session_id).await;
    }

    // Route 3: /seg/<session_id>/<seq>.ts (RAM HLS segment)
    if let Some(rest) = path.strip_prefix("/seg/") {
        let Some((id_str, seg_part)) = rest.split_once('/') else {
            return send_status(&mut socket, 404, "Not Found").await;
        };
        let Some(seq_str) = seg_part.strip_suffix(".ts") else {
            return send_status(&mut socket, 404, "Not Found").await;
        };
        if let (Ok(session_id), Ok(seq)) = (id_str.parse::<u64>(), seq_str.parse::<u64>()) {
            return serve_ram_segment(bridge, socket, session_id, seq).await;
        }
        return send_status(&mut socket, 400, "Bad Request").await;
    }

    // Route 4: /hls-proxy/<session_id>?u=<percent-encoded-url> (native HLS sub-playlist / segment)
    if let Some(id_str) = path.strip_prefix("/hls-proxy/") {
        if let Ok(session_id) = id_str.parse::<u64>() {
            let upstream = query
                .and_then(|q| extract_query_param(q, "u"))
                .unwrap_or_default();
            return serve_hls_proxy(bridge, socket, session_id, &upstream).await;
        }
        return send_status(&mut socket, 400, "Bad Request").await;
    }

    send_status(&mut socket, 404, "Not Found").await
}

async fn serve_raw_ts(
    bridge: Arc<StreamBridge>,
    mut socket: TcpStream,
    session_id: u64,
    head_only: bool,
) -> std::io::Result<()> {
    let session = match bridge.active.read().await.clone() {
        Some(s) if s.id == session_id && !s.is_native_hls => s,
        _ => return send_status(&mut socket, 404, "Session Not Found").await,
    };

    session.raw_subscribers.fetch_add(1, Ordering::SeqCst);
    *session.live_released_at.lock().await = None;
    let _sub_guard = RawSubscriberGuard {
        session: Arc::clone(&session),
    };

    let mut rx = session.raw_tx.subscribe();
    // Snapshot a contiguous PAT-aligned prebuffer right up to the live edge (zero gap!)
    // so libmpv probes & displays the first frame within ~200ms on Preview -> Fullscreen handoff.
    let (prebuffer_chunks, last_sent_seq): (Vec<Arc<[u8]>>, u64) = {
        let ring = session.recent_raw.read().await;
        if ring.is_empty() {
            (Vec::new(), 0)
        } else {
            let mut bytes = 0usize;
            let mut start_idx = ring.len();
            let mut best_pat_idx: Option<usize> = None;
            for idx in (0..ring.len()).rev() {
                bytes += ring[idx].data.len();
                if ring[idx].has_pat {
                    best_pat_idx = Some(idx);
                    if bytes >= PREBUFFER_TARGET_BYTES {
                        start_idx = idx;
                        break;
                    }
                }
                start_idx = idx;
                if bytes >= PREBUFFER_TARGET_BYTES * 2 {
                    break;
                }
            }
            let chosen = best_pat_idx.unwrap_or(start_idx);
            let last_seq = ring.back().map(|c| c.seq).unwrap_or(0);
            let list = ring
                .iter()
                .skip(chosen)
                .map(|c| Arc::clone(&c.data))
                .collect();
            (list, last_seq)
        }
    };

    socket
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        )
        .await?;
    if head_only {
        return Ok(());
    }

    // Flush the contiguous prebuffer over loopback immediately (takes ~1-2ms).
    for buf in prebuffer_chunks {
        if socket.write_all(&buf).await.is_err() {
            return Ok(());
        }
    }

    loop {
        if session.cancelled.load(Ordering::SeqCst) {
            break;
        }
        tokio::select! {
            _ = session.cancel_notify.notified() => break,
            recv = tokio::time::timeout(Duration::from_secs(25), rx.recv()) => {
                match recv {
                    Ok(Ok(chunk)) => {
                        if chunk.seq <= last_sent_seq {
                            continue;
                        }
                        if socket.write_all(&chunk.data).await.is_err() {
                            break;
                        }
                    }
                    Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
                    Ok(Err(broadcast::error::RecvError::Closed)) => break,
                    Err(_) => {
                        let still_active = bridge
                            .active
                            .read()
                            .await
                            .as_ref()
                            .map(|s| s.id == session_id)
                            .unwrap_or(false);
                        if !still_active {
                            break;
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

async fn serve_hls_playlist(
    bridge: Arc<StreamBridge>,
    mut socket: TcpStream,
    session_id: u64,
) -> std::io::Result<()> {
    let session = match bridge.active.read().await.clone() {
        Some(s) if s.id == session_id => s,
        _ => return send_status(&mut socket, 404, "Session Not Found").await,
    };
    session.touch_hls();

    if session.is_native_hls {
        let upstream = session.upstream_url.clone();
        return serve_hls_proxy(bridge, socket, session_id, &upstream).await;
    }

    // Wait up to 6s for the first complete 188-byte-aligned segment
    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        let count = session.segments.read().await.len();
        if count >= 1 {
            break;
        }
        if session.upstream_error.read().await.is_some() {
            return send_status(&mut socket, 502, "Upstream Error").await;
        }
        let now = Instant::now();
        if now >= deadline {
            return send_status(&mut socket, 504, "Stream Timeout").await;
        }
        let remaining = deadline.saturating_duration_since(now);
        let _ = tokio::time::timeout(remaining, session.seg_notify.notified()).await;
    }

    let snapshot: Vec<TsSegment> = {
        let segs = session.segments.read().await;
        let skip = segs.len().saturating_sub(4);
        segs.iter().skip(skip).cloned().collect()
    };
    if snapshot.is_empty() {
        return send_status(&mut socket, 503, "No Segments").await;
    }

    let first_seq = snapshot[0].seq;
    let max_dur = snapshot
        .iter()
        .map(|s| s.duration_sec.ceil() as u64)
        .max()
        .unwrap_or(3)
        .max(2);

    let mut body = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:{max_dur}\n#EXT-X-MEDIA-SEQUENCE:{first_seq}\n"
    );
    for seg in &snapshot {
        body.push_str(&format!(
            "#EXTINF:{:.3},\n/seg/{}/{}.ts\n",
            seg.duration_sec, session_id, seg.seq
        ));
    }

    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(header.as_bytes()).await?;
    socket.write_all(body.as_bytes()).await?;
    Ok(())
}

async fn serve_ram_segment(
    bridge: Arc<StreamBridge>,
    mut socket: TcpStream,
    session_id: u64,
    seq: u64,
) -> std::io::Result<()> {
    let session = match bridge.active.read().await.clone() {
        Some(s) if s.id == session_id => s,
        _ => return send_status(&mut socket, 404, "Session Not Found").await,
    };
    session.touch_hls();

    let seg_data = {
        let segs = session.segments.read().await;
        segs.iter()
            .find(|s| s.seq == seq)
            .map(|s| Arc::clone(&s.data))
    };

    let Some(data) = seg_data else {
        return send_status(&mut socket, 404, "Segment Expired").await;
    };

    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        data.len()
    );
    socket.write_all(header.as_bytes()).await?;
    socket.write_all(&data).await?;
    Ok(())
}

async fn serve_hls_proxy(
    bridge: Arc<StreamBridge>,
    mut socket: TcpStream,
    session_id: u64,
    upstream_url: &str,
) -> std::io::Result<()> {
    if !(upstream_url.starts_with("http://") || upstream_url.starts_with("https://")) {
        return send_status(&mut socket, 400, "Invalid URL").await;
    }
    let session = match bridge.active.read().await.clone() {
        Some(s) if s.id == session_id => s,
        _ => return send_status(&mut socket, 404, "Session Not Found").await,
    };
    session.touch_hls();

    let resp = match tokio::time::timeout(
        Duration::from_secs(15),
        session.http.get(upstream_url).send(),
    )
    .await
    {
        Ok(Ok(r)) if r.status().is_success() => r,
        _ => return send_status(&mut socket, 502, "Upstream Error").await,
    };

    let final_url = resp.url().clone();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let looks_like_playlist = content_type.to_ascii_lowercase().contains("mpegurl")
        || is_hls_url(final_url.as_str());

    if looks_like_playlist {
        let Ok(text) = resp.text().await else {
            return send_status(&mut socket, 502, "Read Error").await;
        };
        let rewritten = rewrite_hls_playlist(&text, &final_url, session_id);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
            rewritten.len()
        );
        socket.write_all(header.as_bytes()).await?;
        socket.write_all(rewritten.as_bytes()).await?;
        return Ok(());
    }

    let ct = if content_type.is_empty() {
        "video/mp2t"
    } else {
        content_type.as_str()
    };
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
    );
    socket.write_all(header.as_bytes()).await?;
    let mut resp = resp;
    while let Ok(Some(chunk)) = resp.chunk().await {
        if socket.write_all(&chunk).await.is_err() {
            break;
        }
    }
    Ok(())
}

fn rewrite_hls_playlist(text: &str, base_url: &Url, session_id: u64) -> String {
    let mut out = String::with_capacity(text.len() + 256);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') {
            if let Some(rewritten) = rewrite_tag_uri_attr(trimmed, base_url, session_id) {
                out.push_str(&rewritten);
            } else {
                out.push_str(trimmed);
            }
            out.push('\n');
        } else if let Ok(abs) = base_url.join(trimmed) {
            out.push_str(&format!(
                "/hls-proxy/{session_id}?u={}\n",
                percent_encode(abs.as_str())
            ));
        } else {
            out.push_str(trimmed);
            out.push('\n');
        }
    }
    out
}

fn rewrite_tag_uri_attr(line: &str, base_url: &Url, session_id: u64) -> Option<String> {
    let marker = "URI=\"";
    let start = line.find(marker)?;
    let val_start = start + marker.len();
    let end_rel = line[val_start..].find('"')?;
    let raw_uri = &line[val_start..val_start + end_rel];
    let abs = base_url.join(raw_uri).ok()?;
    let proxied = format!("/hls-proxy/{session_id}?u={}", percent_encode(abs.as_str()));
    let mut out = String::with_capacity(line.len() + proxied.len());
    out.push_str(&line[..val_start]);
    out.push_str(&proxied);
    out.push_str(&line[val_start + end_rel..]);
    Some(out)
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3 / 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(percent_decode(v));
            }
        }
    }
    None
}

async fn send_status(socket: &mut TcpStream, code: u16, reason: &str) -> std::io::Result<()> {
    let msg = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Length: 0\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
    );
    socket.write_all(msg.as_bytes()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_relative_and_absolute_hls_entries() {
        let base = Url::parse("http://iptv.example.com:8080/live/u/p/123.m3u8").unwrap();
        let src = "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:4.0,\nseg001.ts?token=abc\n";
        let out = rewrite_hls_playlist(src, &base, 7);
        assert!(out.contains("/hls-proxy/7?u="));
        let expected_seg = percent_encode("http://iptv.example.com:8080/live/u/p/seg001.ts?token=abc");
        let expected_key = percent_encode("http://iptv.example.com:8080/live/u/p/key.bin");
        assert!(out.contains(&expected_seg));
        assert!(out.contains(&expected_key));
    }

    #[test]
    fn percent_encode_decode_roundtrip() {
        let url = "http://host:8080/live/user/pass/99.ts?a=1&b=hello%20world";
        assert_eq!(percent_decode(&percent_encode(url)), url);
    }

    #[test]
    fn extracts_pmt_pid_from_valid_pat_packet() {
        let mut pkt = [0xFFu8; TS_PACKET_SIZE];
        pkt[0] = 0x47;
        pkt[1] = 0x40; // PUSI=1, PID=0
        pkt[2] = 0x00;
        pkt[3] = 0x10; // payload only
        pkt[4] = 0x00; // pointer field
        pkt[5] = 0x00; // table_id = PAT
        pkt[6] = 0xB0;
        pkt[7] = 0x0D; // section_length = 13 (5 header + 4 entry + 4 CRC)
        pkt[13] = 0x00;
        pkt[14] = 0x01; // program_number = 1
        pkt[15] = 0xE1; // reserved + high bits of PMT PID (0x0100 = 256)
        pkt[16] = 0x00;
        assert_eq!(extract_pmt_pid_from_pat(&pkt), Some(0x0100));
    }
}
