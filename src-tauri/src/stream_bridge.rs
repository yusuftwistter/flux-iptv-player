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
const MAX_RAM_SEGMENTS: usize = 16;
const PLAYLIST_WINDOW_SEGMENTS: usize = 8;
// Keep up to 16 MiB so the IPTV server's full initial prebuffer burst (often 10–15 MiB / ~8s on
// RAW 1080p/4K channels) is preserved instead of truncated down to <1s before libmpv connects.
const MAX_RECENT_RAW_BYTES: usize = 16 * 1024 * 1024;
const PREBUFFER_TARGET_BYTES: usize = 8 * 1024 * 1024;
const PREBUFFER_HARD_MAX_BYTES: usize = 12 * 1024 * 1024;
const PREBUFFER_MIN_STEADY_BYTES: usize = 512 * 1024;
const PREBUFFER_TARGET_AGE: Duration = Duration::from_secs(5);
const TARGET_SEG_MEDIA_SEC: f64 = 2.0;
const MAX_SEG_MEDIA_SEC: f64 = 5.0;
const MIN_SEG_BYTES: usize = 64 * 1024;
const MAX_SEG_BYTES: usize = 10 * 1024 * 1024;
const PREVIEW_IDLE_TIMEOUT: Duration = Duration::from_secs(9);
const RELEASED_GRACE_PERIOD: Duration = Duration::from_millis(900);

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
    received_at: Instant,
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

    let is_native_hls = is_hls_url(url);
    let preview_uses_hls = cfg!(not(target_os = "linux")) || is_native_hls;

    // Check if we can reuse the already-open upstream connection (e.g. Preview -> Fullscreen on same channel!)
    if let Some(existing) = bridge.active.read().await.clone() {
        let has_err = existing.upstream_error.read().await.is_some();
        if existing.upstream_url == url && existing.user_agent == ua && !has_err {
            if consumer == "preview" && preview_uses_hls {
                if !existing.preview_active.load(Ordering::SeqCst) {
                    // Returning from fullscreen after an arbitrary duration: purge old stale
                    // preview segments so hls.js never jumps minutes back in time.
                    existing.segments.write().await.clear();
                }
                existing.touch_hls();
            } else {
                // Direct raw TS subscriber (fullscreen libmpv or Linux native GStreamer preview):
                // cancel any pending idle-release timer so handoff stays on the same socket.
                *existing.preview_released_at.lock().await = None;
                *existing.live_released_at.lock().await = None;
                *existing.last_hls_activity.lock().await = Instant::now();
            }
            let local_url = build_local_url(bridge.port, existing.id, existing.is_native_hls, consumer);
            return Ok(BridgePrepareResult {
                session_id: existing.id,
                local_url,
                stream_kind: if existing.is_native_hls || (consumer == "preview" && preview_uses_hls) {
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

    let http = build_http_client(&ua)?;
    let session_id = bridge.next_id.fetch_add(1, Ordering::SeqCst);
    let (raw_tx, _) = broadcast::channel::<RawChunk>(4096);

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
        preview_active: AtomicBool::new(consumer == "preview" && preview_uses_hls),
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
        stream_kind: if is_native_hls || (consumer == "preview" && preview_uses_hls) {
            "hls".to_string()
        } else {
            "ts".to_string()
        },
        reused: false,
    })
}

fn build_local_url(port: u16, session_id: u64, is_native_hls: bool, consumer: &str) -> String {
    if is_native_hls {
        return format!("http://127.0.0.1:{port}/preview/{session_id}.m3u8");
    }
    // On Linux WebKitGTK, native GStreamer decodes continuous raw MPEG-TS (`/stream/<id>.ts`)
    // directly with hardware VA-API + MP2/AC-3/AAC audio and zero HLS segment boundaries or MSE
    // audio drops. On Windows WebView2 (Chromium), preview uses RAM HLS (`/preview/<id>.m3u8`).
    #[cfg(target_os = "linux")]
    {
        let _ = consumer;
        format!("http://127.0.0.1:{port}/stream/{session_id}.ts")
    }
    #[cfg(not(target_os = "linux"))]
    {
        if consumer == "preview" {
            format!("http://127.0.0.1:{port}/preview/{session_id}.m3u8")
        } else {
            format!("http://127.0.0.1:{port}/stream/{session_id}.ts")
        }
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
    let mut segmenter_was_active = session.preview_active.load(Ordering::Relaxed);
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
                        received_at: Instant::now(),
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

                    if session.preview_active.load(Ordering::Relaxed) {
                        let produced = if !segmenter_was_active {
                            // Returning from fullscreen: seed fresh live-edge segments straight
                            // from the recent raw ring buffer (which already includes `chunk`)
                            // so preview resumes instantly at the live edge with zero rewind!
                            segmenter.reset_stream_state();
                            segmenter_was_active = true;
                            let seed_chunks = {
                                let ring = session.recent_raw.read().await;
                                select_prebuffer_chunks(&ring, Instant::now()).0
                            };
                            let mut seeded = Vec::new();
                            for buf in seed_chunks {
                                seeded.extend(segmenter.push(&buf));
                            }
                            seeded
                        } else {
                            segmenter.push(chunk.as_ref())
                        };
                        if !produced.is_empty() {
                            let mut segs = session.segments.write().await;
                            for seg in produced {
                                segs.push_back(seg);
                                while segs.len() > MAX_RAM_SEGMENTS {
                                    segs.pop_front();
                                }
                            }
                            drop(segs);
                            session.seg_notify.notify_waiters();
                        }
                    } else if segmenter_was_active {
                        segmenter.reset_stream_state();
                        session.segments.write().await.clear();
                        segmenter_was_active = false;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoCodec {
    Unknown,
    H264,
    Hevc,
}

/// Syncs raw incoming bytes to 188-byte MPEG-TS packets, tracks strictly monotonic 90 kHz video
/// PES DTS/PTS timestamps (immune to H.264/HEVC B-frame PTS reorder dips), caches PAT/PMT, and
/// emits keyframe-aligned HLS segments with exact `#EXTINF` durations.
struct TsSegmenter {
    pending: Vec<u8>,
    current: Vec<u8>,
    seg_started_at: Instant,
    seg_start_ts: Option<u64>,
    seg_max_delta: u64,
    next_seq: u64,
    last_pat: Option<[u8; TS_PACKET_SIZE]>,
    pmt_pid: Option<u16>,
    last_pmt: Option<[u8; TS_PACKET_SIZE]>,
    video_codec: VideoCodec,
    current_has_pat: bool,
    seen_first_keyframe: bool,
}

impl TsSegmenter {
    fn new() -> Self {
        Self {
            pending: Vec::with_capacity(TS_PACKET_SIZE * 64),
            current: Vec::with_capacity(1024 * 1024),
            seg_started_at: Instant::now(),
            seg_start_ts: None,
            seg_max_delta: 0,
            next_seq: 1,
            last_pat: None,
            pmt_pid: None,
            last_pmt: None,
            video_codec: VideoCodec::Unknown,
            current_has_pat: false,
            seen_first_keyframe: false,
        }
    }

    /// Clear partial packet buffers when preview resumes after being suspended, keeping `next_seq`
    /// monotonic so HLS players never see media-sequence go backwards.
    fn reset_stream_state(&mut self) {
        self.pending.clear();
        self.current.clear();
        self.seg_started_at = Instant::now();
        self.seg_start_ts = None;
        self.seg_max_delta = 0;
        self.current_has_pat = false;
        self.seen_first_keyframe = false;
    }

    fn push(&mut self, bytes: &[u8]) -> Vec<TsSegment> {
        self.pending.extend_from_slice(bytes);
        let mut produced = Vec::new();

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

            if is_pat {
                self.last_pat = Some(pkt);
                if let Some(extracted_pmt) = extract_pmt_pid_from_pat(&pkt) {
                    self.pmt_pid = Some(extracted_pmt);
                }
            } else if is_pmt {
                self.last_pmt = Some(pkt);
                if let Some(codec) = extract_video_codec_from_pmt(&pkt) {
                    self.video_codec = codec;
                }
            }

            let (video_ts, is_video_keyframe) = inspect_video_pes_packet(&pkt, self.video_codec);
            if is_video_keyframe {
                self.seen_first_keyframe = true;
            }
            // Drop leading orphan P/B-frames before the very first keyframe (max 2s guard)
            // so segment #1 starts cleanly on an IDR frame with zero grey macroblocks.
            if !self.seen_first_keyframe
                && self.current.is_empty()
                && self.seg_started_at.elapsed() < Duration::from_secs(2)
            {
                continue;
            }

            // Advance monotonic forward media duration from 90 kHz DTS (or PTS if DTS absent).
            // B-frame reorder dips (`pts_diff_90khz == None`) are safely ignored instead of
            // wrapping to 95,443s or falling back to inaccurate wall-clock durations.
            if let (Some(start), Some(cur)) = (self.seg_start_ts, video_ts) {
                if let Some(delta) = pts_diff_90khz(start, cur) {
                    if delta > self.seg_max_delta {
                        self.seg_max_delta = delta;
                    }
                }
            }
            let media_sec = if self.seg_start_ts.is_some() {
                (self.seg_max_delta as f64) / 90_000.0
            } else {
                self.seg_started_at.elapsed().as_secs_f64()
            };

            let should_cut = self.current.len() >= MIN_SEG_BYTES
                && ((is_video_keyframe && media_sec >= TARGET_SEG_MEDIA_SEC)
                    || (is_pat && media_sec >= MAX_SEG_MEDIA_SEC)
                    || self.current.len() >= MAX_SEG_BYTES);

            if should_cut {
                produced.push(self.finalize_segment(media_sec));
                // Next segment begins right at this keyframe/PAT packet's monotonic timestamp.
                self.seg_start_ts = video_ts;
                self.seg_max_delta = 0;
            } else if self.seg_start_ts.is_none() {
                if let Some(ts) = video_ts {
                    self.seg_start_ts = Some(ts);
                    self.seg_max_delta = 0;
                }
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
            if is_pat {
                self.current_has_pat = true;
            }

            self.current.extend_from_slice(&pkt);
        }

        produced
    }

    fn finalize_segment(&mut self, duration_sec: f64) -> TsSegment {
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
        self.seg_start_ts = None;
        self.seg_max_delta = 0;
        let seq = self.next_seq;
        self.next_seq += 1;
        let clamped_dur = if duration_sec.is_finite() && duration_sec > 0.2 {
            duration_sec.clamp(0.5, 8.0)
        } else {
            TARGET_SEG_MEDIA_SEC
        };
        TsSegment {
            seq,
            duration_sec: clamped_dur,
            data: Arc::from(data),
        }
    }
}

fn parse_mpeg_ts_33(bytes: &[u8]) -> u64 {
    let b0 = bytes[0] as u64;
    let b1 = bytes[1] as u64;
    let b2 = bytes[2] as u64;
    let b3 = bytes[3] as u64;
    let b4 = bytes[4] as u64;
    ((b0 & 0x0E) << 29) | (b1 << 22) | ((b2 & 0xFE) << 14) | (b3 << 7) | (b4 >> 1)
}

/// Computes forward 33-bit 90 kHz timestamp delta (`end - start`), tolerating normal wraparound
/// while rejecting backwards B-frame reorder dips or wild stream discontinuities.
fn pts_diff_90khz(start: u64, end: u64) -> Option<u64> {
    const MOD_33: u64 = 1u64 << 33;
    const MAX_VALID_DELTA: u64 = 90_000 * 15; // 15 seconds max per segment
    let diff = end.wrapping_sub(start) & (MOD_33 - 1);
    if diff <= MAX_VALID_DELTA {
        Some(diff)
    } else {
        None
    }
}

/// Inspects an MPEG-TS packet for a Video PES header (`stream_id` `0xE0..=0xEF`), returning
/// `(optional_monotonic_ts_90khz, is_keyframe)`. Prefers DTS over PTS when both are present so
/// H.264/HEVC B-frame reordering never causes backwards timestamp dips, and matches codec-specific
/// NAL start codes so H.264 P-frames (`0x41`) are NEVER misclassified as HEVC VPS (`32`).
fn inspect_video_pes_packet(
    pkt: &[u8; TS_PACKET_SIZE],
    codec: VideoCodec,
) -> (Option<u64>, bool) {
    let pusi = (pkt[1] & 0x40) != 0;
    if !pusi {
        return (None, false);
    }
    let afc = (pkt[3] >> 4) & 0x03;
    let mut off = 4usize;
    let mut has_rai = false;
    if afc == 2 || afc == 3 {
        let af_len = pkt[4] as usize;
        if af_len >= 1 && (pkt[5] & 0x40) != 0 {
            has_rai = true;
        }
        off = 5 + af_len;
    }
    if afc == 2 || afc == 0 || off + 9 > TS_PACKET_SIZE {
        return (None, false);
    }
    if pkt[off] != 0x00 || pkt[off + 1] != 0x00 || pkt[off + 2] != 0x01 {
        return (None, false);
    }
    let stream_id = pkt[off + 3];
    if !(0xE0..=0xEF).contains(&stream_id) {
        return (None, false);
    }

    let pts_dts_flags = pkt[off + 7] & 0xC0;
    let ts = if pts_dts_flags == 0xC0 && off + 19 <= TS_PACKET_SIZE {
        Some(parse_mpeg_ts_33(&pkt[off + 14..off + 19]))
    } else if (pts_dts_flags & 0x80) != 0 && off + 14 <= TS_PACKET_SIZE {
        Some(parse_mpeg_ts_33(&pkt[off + 9..off + 14]))
    } else {
        None
    };

    if has_rai {
        return (ts, true);
    }

    // Only scan codec-specific NAL units when PMT has identified the exact video codec.
    if codec == VideoCodec::Unknown {
        return (ts, false);
    }
    let pes_hdr_len = pkt[off + 8] as usize;
    let es_start = off + 9 + pes_hdr_len;
    let mut is_key = false;
    if es_start + 4 < TS_PACKET_SIZE {
        let es = &pkt[es_start..];
        for w in es.windows(4) {
            if w[0] == 0x00 && w[1] == 0x00 && w[2] == 0x01 && (w[3] & 0x80) == 0 {
                match codec {
                    VideoCodec::H264 => {
                        let h264_nal = w[3] & 0x1F;
                        if matches!(h264_nal, 5 | 7) {
                            is_key = true;
                            break;
                        }
                    }
                    VideoCodec::Hevc => {
                        let hevc_nal = (w[3] >> 1) & 0x3F;
                        if matches!(hevc_nal, 19 | 20 | 21 | 32) {
                            is_key = true;
                            break;
                        }
                    }
                    VideoCodec::Unknown => {}
                }
            }
        }
    }
    (ts, is_key)
}

fn extract_video_codec_from_pmt(pkt: &[u8; TS_PACKET_SIZE]) -> Option<VideoCodec> {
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
    if table_start + 12 >= TS_PACKET_SIZE || pkt[table_start] != 0x02 {
        return None;
    }
    let section_len =
        (((pkt[table_start + 1] & 0x0F) as usize) << 8) | (pkt[table_start + 2] as usize);
    let prog_info_len =
        (((pkt[table_start + 10] & 0x0F) as usize) << 8) | (pkt[table_start + 11] as usize);
    let mut i = table_start + 12 + prog_info_len;
    let end = (table_start + 3 + section_len)
        .saturating_sub(4)
        .min(TS_PACKET_SIZE);
    while i + 5 <= end {
        let stream_type = pkt[i];
        let es_info_len = (((pkt[i + 3] & 0x0F) as usize) << 8) | (pkt[i + 4] as usize);
        match stream_type {
            0x1B => return Some(VideoCodec::H264),
            0x24 => return Some(VideoCodec::Hevc),
            _ => {}
        }
        i += 5 + es_info_len;
    }
    None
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
    // Snapshot a contiguous PAT-aligned 5s / up to 8MiB prebuffer right up to the live edge
    // so libmpv immediately gets a jitter-proof cushion (absorbing 0.7–1s IPTV server bursts
    // without ever starving or flashing "Ara bellek doluyor").
    let (prebuffer_chunks, last_sent_seq): (Vec<Arc<[u8]>>, u64) = {
        let ring = session.recent_raw.read().await;
        select_prebuffer_chunks(&ring, Instant::now())
    };

    socket
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nAccept-Ranges: none\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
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

    // Wait for at least 2 complete keyframe-aligned segments (fast <0.3s when the server sends
    // an initial burst, with a 2.5s soft fallback to 1 segment for low-burst channels) so HLS
    // players never starve immediately after playing segment #1.
    let soft_deadline = Instant::now() + Duration::from_millis(2500);
    let hard_deadline = Instant::now() + Duration::from_secs(7);
    loop {
        let count = session.segments.read().await.len();
        let now = Instant::now();
        if count >= 2 || (count >= 1 && now >= soft_deadline) {
            break;
        }
        if session.upstream_error.read().await.is_some() {
            return send_status(&mut socket, 502, "Upstream Error").await;
        }
        if now >= hard_deadline {
            return send_status(&mut socket, 504, "Stream Timeout").await;
        }
        let next_wake = if count >= 1 { soft_deadline } else { hard_deadline };
        let remaining = next_wake.saturating_duration_since(now);
        let _ = tokio::time::timeout(remaining, session.seg_notify.notified()).await;
    }

    let snapshot: Vec<TsSegment> = {
        let segs = session.segments.read().await;
        let skip = segs.len().saturating_sub(PLAYLIST_WINDOW_SEGMENTS);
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
        .max(4);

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

fn select_prebuffer_chunks(ring: &VecDeque<RawChunk>, now: Instant) -> (Vec<Arc<[u8]>>, u64) {
    if ring.is_empty() {
        return (Vec::new(), 0);
    }
    let mut bytes = 0usize;
    let mut best_pat_idx: Option<usize> = None;
    let mut fallback_idx = ring.len().saturating_sub(1);
    for idx in (0..ring.len()).rev() {
        let chunk = &ring[idx];
        bytes += chunk.data.len();
        let age = now.saturating_duration_since(chunk.received_at);
        if chunk.has_pat {
            best_pat_idx = Some(idx);
        }
        fallback_idx = idx;
        let enough_steady = age >= PREBUFFER_TARGET_AGE && bytes >= PREBUFFER_MIN_STEADY_BYTES;
        let enough_burst = bytes >= PREBUFFER_TARGET_BYTES;
        if (enough_steady || enough_burst) && chunk.has_pat {
            break;
        }
        if bytes >= PREBUFFER_HARD_MAX_BYTES {
            break;
        }
    }
    let chosen = best_pat_idx.unwrap_or(fallback_idx);
    let last_seq = ring.back().map(|c| c.seq).unwrap_or(0);
    let list = ring
        .iter()
        .skip(chosen)
        .map(|c| Arc::clone(&c.data))
        .collect();
    (list, last_seq)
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
    fn segmenter_cuts_at_video_keyframes_with_exact_pts_duration() {
        fn make_video_pkt(pts_90khz: u64, rai: bool) -> [u8; TS_PACKET_SIZE] {
            let mut pkt = [0xFFu8; TS_PACKET_SIZE];
            pkt[0] = 0x47;
            pkt[1] = 0x41; // PUSI=1, PID=0x0100
            pkt[2] = 0x00;
            pkt[3] = 0x30; // adaptation + payload
            pkt[4] = 1; // adaptation length = 1
            pkt[5] = if rai { 0x40 } else { 0x00 }; // RAI flag
            let off = 6;
            pkt[off] = 0x00;
            pkt[off + 1] = 0x00;
            pkt[off + 2] = 0x01;
            pkt[off + 3] = 0xE0; // video stream_id
            pkt[off + 7] = 0x80; // PTS present
            pkt[off + 8] = 5;
            pkt[off + 9] = (0x21 | (((pts_90khz >> 29) & 0x0E) as u8)) as u8;
            pkt[off + 10] = ((pts_90khz >> 22) & 0xFF) as u8;
            pkt[off + 11] = (0x01 | (((pts_90khz >> 14) & 0xFE) as u8)) as u8;
            pkt[off + 12] = ((pts_90khz >> 7) & 0xFF) as u8;
            pkt[off + 13] = (0x01 | (((pts_90khz << 1) & 0xFE) as u8)) as u8;
            pkt
        }

        let mut seg = TsSegmenter::new();
        let mut raw = Vec::new();
        // Feed 5 seconds of 1-second GOPs (~80KB/s) in one instant burst!
        for sec in 0..=5u64 {
            raw.extend_from_slice(&make_video_pkt(sec * 90_000, true));
            for _ in 0..420 {
                let mut pad = [0x00u8; TS_PACKET_SIZE];
                pad[0] = 0x47;
                pad[1] = 0x01;
                pad[2] = 0x00;
                pad[3] = 0x10;
                raw.extend_from_slice(&pad);
            }
        }
        let produced = seg.push(&raw);
        // Must produce 2 clean 2.0-second segments (not 0.5s wall-clock fake durations!)
        assert_eq!(produced.len(), 2);
        assert!((produced[0].duration_sec - 2.0).abs() < 0.05);
        assert!((produced[1].duration_sec - 2.0).abs() < 0.05);

        // Regression test: B-frame backwards PTS dip right after a keyframe must NOT cut a stub segment.
        let mut bseg = TsSegmenter::new();
        let mut braw = Vec::new();
        braw.extend_from_slice(&make_video_pkt(90_000, true)); // IDR PTS = 1.00s
        for _ in 0..420 {
            let mut pad = [0x00u8; TS_PACKET_SIZE];
            pad[0] = 0x47;
            pad[1] = 0x01;
            pad[2] = 0x00;
            pad[3] = 0x10;
            braw.extend_from_slice(&pad);
        }
        // B-frame arrives with PTS = 0.96s (< 1.00s) and RAI=true
        braw.extend_from_slice(&make_video_pkt(86_400, true));
        assert!(bseg.push(&braw).is_empty(), "B-frame PTS dip must not emit a broken stub segment");

        // Regression test: H.264 non-IDR P-frame (0x41 -> shifted == 32 HEVC VPS!) MUST NOT be
        // misclassified as a keyframe.
        let mut p_pkt = make_video_pkt(270_000, false);
        p_pkt[20] = 0x00;
        p_pkt[21] = 0x00;
        p_pkt[22] = 0x01;
        p_pkt[23] = 0x41; // H.264 non-IDR slice (NAL type 1, nal_ref_idc 2)
        let (_, is_key_h264) = inspect_video_pes_packet(&p_pkt, VideoCodec::H264);
        let (_, is_key_unknown) = inspect_video_pes_packet(&p_pkt, VideoCodec::Unknown);
        assert!(!is_key_h264, "H.264 P-frame 0x41 must never trigger keyframe cut");
        assert!(!is_key_unknown, "Unknown codec must not trigger NAL keyframe cut");
    }

    #[test]
    fn prebuffer_preserves_full_burst_and_caps_steady_age() {
        let now = Instant::now();
        // Case 1: Initial fast burst (10 MiB arriving within 200ms) -> delivers >= 8 MiB PAT-aligned.
        let mut burst = VecDeque::new();
        let chunk_data: Arc<[u8]> = Arc::from(vec![0u8; 512 * 1024]);
        for seq in 1..=20u64 {
            burst.push_back(RawChunk {
                seq,
                data: Arc::clone(&chunk_data),
                has_pat: seq % 2 == 0,
                received_at: now - Duration::from_millis(100),
            });
        }
        let (selected, last_seq) = select_prebuffer_chunks(&burst, now);
        assert_eq!(last_seq, 20);
        let total_bytes: usize = selected.iter().map(|c| c.len()).sum();
        assert!(total_bytes >= PREBUFFER_TARGET_BYTES);

        // Case 2: Steady 720p stream (300 KB/s for 12s) -> caps around 5s instead of 12s.
        let mut steady = VecDeque::new();
        let small: Arc<[u8]> = Arc::from(vec![0u8; 300 * 1024]);
        for sec in 0..12u64 {
            steady.push_back(RawChunk {
                seq: sec + 1,
                data: Arc::clone(&small),
                has_pat: true,
                received_at: now - Duration::from_secs(12 - sec),
            });
        }
        let (steady_sel, steady_last) = select_prebuffer_chunks(&steady, now);
        assert_eq!(steady_last, 12);
        assert!(steady_sel.len() >= 5 && steady_sel.len() <= 7);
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
