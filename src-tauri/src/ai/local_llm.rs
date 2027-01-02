//! Lightweight local query interpreter.
//! The Turkish model is Qwen2.5-1.5B-Instruct when the PC has spare memory.
//! Qwen2.5-0.5B stays as the low-memory fallback. Both run on CPU with two
//! threads, only while a question is being answered, and unload shortly afterwards.

use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const IDLE_UNLOAD: Duration = Duration::from_secs(90);
const LIGHT_MIN_AVAILABLE_MB: u64 = 1100;
const TURKISH_MIN_AVAILABLE_MB: u64 = 2600;

#[derive(Clone, Copy)]
struct ModelSpec {
    file: &'static str,
    url: &'static str,
    sha256: &'static str,
    size: u64,
    turkish: bool,
}

const LIGHT_MODEL: ModelSpec = ModelSpec {
    file: "qwen2.5-0.5b-instruct-q4_k_m.gguf",
    url: "https://huggingface.co/Qwen/Qwen2.5-0.5B-Instruct-GGUF/resolve/main/qwen2.5-0.5b-instruct-q4_k_m.gguf",
    sha256: "74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db",
    size: 491_400_032,
    turkish: false,
};

const TURKISH_MODEL: ModelSpec = ModelSpec {
    file: "qwen2.5-1.5b-instruct-q4_k_m.gguf",
    url: "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf",
    sha256: "6a1a2eb6d15622bf3c96857206351ba97e1af16c30d7a74ee38970e434e9407e",
    size: 1_117_320_736,
    turkish: true,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLlmStatus {
    pub ready: bool,
    pub runtime_found: bool,
    pub model_present: bool,
    pub downloading: bool,
    pub loaded: bool,
    pub progress: f64,
    pub message: String,
    pub model_label: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LlmQueryIntent {
    #[serde(default)]
    pub terms: Vec<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default, rename = "minYear", deserialize_with = "deserialize_opt_i32")]
    pub min_year: Option<i32>,
    #[serde(default, rename = "minRating", deserialize_with = "deserialize_opt_f64")]
    pub min_rating: Option<f64>,
    #[serde(default)]
    pub play: bool,
    #[serde(default)]
    pub sports: bool,
    #[serde(default)]
    pub tab: Option<String>,
}

struct RuntimeState {
    data_dir: PathBuf,
    search_dirs: Vec<PathBuf>,
    child: Option<Child>,
    loaded_model: Option<PathBuf>,
    port: u16,
    last_used: Instant,
}

static STATE: OnceLock<Mutex<RuntimeState>> = OnceLock::new();
static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static START_LOCK: Mutex<()> = Mutex::new(());
static WARMING_UP: AtomicBool = AtomicBool::new(false);
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
static DOWNLOAD_BYTES: AtomicU64 = AtomicU64::new(0);
static DOWNLOAD_SIZE: AtomicU64 = AtomicU64::new(LIGHT_MODEL.size);
static DOWNLOAD_ERROR: Mutex<Option<String>> = Mutex::new(None);
static REAPER_STARTED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
static JOB: OnceLock<WindowsKillJob> = OnceLock::new();

pub fn init(data_dir: PathBuf, search_dirs: Vec<PathBuf>) {
    let _ = STATE.set(Mutex::new(RuntimeState {
        data_dir,
        search_dirs,
        child: None,
        loaded_model: None,
        port: 0,
        last_used: Instant::now(),
    }));
    start_reaper();
}

pub fn status() -> LocalLlmStatus {
    let runtime_found = find_server().is_some();
    let model_present = any_model_ready();
    let downloading = DOWNLOADING.load(Ordering::Relaxed);
    let downloaded = DOWNLOAD_BYTES.load(Ordering::Relaxed);
    let download_size = DOWNLOAD_SIZE.load(Ordering::Relaxed).max(1);
    let progress = if downloading {
        (downloaded as f64 / download_size as f64).clamp(0.0, 0.99)
    } else if model_present {
        1.0
    } else {
        0.0
    };
    let loaded = STATE
        .get()
        .and_then(|state| state.lock().ok())
        .map(|state| state.child.is_some())
        .unwrap_or(false);
    let error = DOWNLOAD_ERROR.lock().ok().and_then(|slot| slot.clone());

    let message = if let Some(error) = error.filter(|_| !model_present && !downloading) {
        error
    } else if !runtime_found {
        "Hafif model çalıştırıcısı bulunamadı. Şimdilik hızlı katalog araması kullanılıyor.".to_string()
    } else if downloading {
        format!(
            "{} indiriliyor (%{:.0}). Bu sırada hazır olan model veya hızlı arama çalışır.",
            download_label(),
            progress * 100.0
        )
    } else if !model_present {
        "Yerel model ilk soruda bir kez indirilir. Bellek yeterse Türkçe model (yaklaşık 1.1 GB), yetmezse hafif model (yaklaşık 470 MB) kullanılır. Boştayken bellek kullanmaz.".to_string()
    } else if loaded {
        format!("{} hazır ve bellekte sıcak tutuluyor (90 sn sonra bellek bırakılır).", active_model_label())
    } else if WARMING_UP.load(Ordering::Relaxed) {
        format!("{} hızlı yanıt için hazırlanıyor...", active_model_label())
    } else {
        format!(
            "{} hazır ({} iş parçacığı). Boştayken bellek kullanmaz.",
            active_model_label(),
            inference_threads()
        )
    };

    LocalLlmStatus {
        ready: runtime_found && model_present,
        runtime_found,
        model_present,
        downloading,
        loaded,
        progress,
        message,
        model_label: active_model_label(),
    }
}

pub fn active_model_label() -> String {
    if active_spec().turkish {
        "Yerel Türkçe Model".to_string()
    } else {
        "Yerel Hafif Model".to_string()
    }
}

pub fn using_turkish_model() -> bool {
    model_ready(TURKISH_MODEL) && turkish_memory_ok()
}

pub fn query_budget_ms() -> u64 {
    if using_turkish_model() {
        12_000
    } else {
        5_000
    }
}

pub fn start_prepare() {
    if let Some(target) = download_target() {
        if DOWNLOADING.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Ok(mut slot) = DOWNLOAD_ERROR.lock() {
            *slot = None;
        }
        DOWNLOAD_BYTES.store(0, Ordering::Relaxed);
        DOWNLOAD_SIZE.store(target.size, Ordering::Relaxed);
        tauri::async_runtime::spawn(async move {
            let result = download_model(target).await;
            if let Err(error) = result {
                if let Ok(mut slot) = DOWNLOAD_ERROR.lock() {
                    *slot = Some(error);
                }
            }
            DOWNLOADING.store(false, Ordering::SeqCst);
        });
        return;
    }

    // Model is already on disk: pre-warm llama-server in the background while the user types
    // so the very first Ctrl+K question answers in <1s instead of waiting for cold model load.
    warmup();
}

pub fn warmup() {
    if !any_model_ready() || find_server().is_none() {
        return;
    }
    if available_memory_mb().is_some_and(|mb| mb < active_spec().min_available_mb()) {
        return;
    }
    if WARMING_UP.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let _ = ensure_server();
        WARMING_UP.store(false, Ordering::SeqCst);
    });
}

pub async fn interpret_query(query: &str) -> Option<LlmQueryIntent> {
    let raw = complete_json(SYSTEM_PROMPT, query, 96).await?;
    parse_intent_json(&raw)
}

fn local_http_client() -> &'static reqwest::Client {
    HTTP_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

pub async fn complete_json(system: &str, user: &str, max_tokens: u32) -> Option<String> {
    if !status().ready {
        return None;
    }
    if available_memory_mb().is_some_and(|mb| mb < active_spec().min_available_mb()) {
        return None;
    }

    let port = tokio::task::spawn_blocking(ensure_server).await.ok()?.ok()?;
    let client = local_http_client();
    let body = serde_json::json!({
        "temperature": 0.1,
        "max_tokens": max_tokens,
        "cache_prompt": true,
        "response_format": { "type": "json_object" },
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user }
        ]
    });
    let response = client
        .post(format!("http://127.0.0.1:{port}/v1/chat/completions"))
        .json(&body)
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let payload: serde_json::Value = response.json().await.ok()?;
    let raw = payload["choices"][0]["message"]["content"].as_str()?.to_string();
    touch();
    Some(raw)
}

fn parse_intent_json(raw: &str) -> Option<LlmQueryIntent> {
    let json = extract_json(raw)?;
    let mut intent: LlmQueryIntent = serde_json::from_str(&json).ok()?;
    intent.terms = intent
        .terms
        .into_iter()
        .map(|term| term.trim().to_string())
        .filter(|term| useful_term(term))
        .take(4)
        .collect();
    intent.kind = intent.kind.and_then(|kind| {
        let kind = kind.trim().to_ascii_lowercase();
        matches!(kind.as_str(), "live" | "vod" | "series" | "any").then_some(kind)
    });
    intent.tab = intent.tab.and_then(|tab| {
        let tab = tab.trim().to_ascii_lowercase();
        matches!(tab.as_str(), "multiview" | "epg" | "settings" | "profiles").then_some(tab)
    });
    if let Some(year) = intent.min_year {
        if !(1980..=2030).contains(&year) {
            intent.min_year = None;
        }
    }
    if let Some(rating) = intent.min_rating {
        if !(4.0..=10.0).contains(&rating) {
            intent.min_rating = None;
        }
    }
    if intent.terms.is_empty() && intent.kind.is_none() && !intent.sports && intent.tab.is_none() {
        return None;
    }
    Some(intent)
}

fn useful_term(term: &str) -> bool {
    let lower = term.to_lowercase();
    let banned = [
        "arama", "terms", "kind", "any", "null", "film", "dizi", "kanal", "içerik", "icerik",
        "high rating", "yüksek puan", "yuksek puan",
    ];
    term.chars().count() >= 3
        && term.chars().count() <= 32
        && !banned.iter().any(|bad| lower == *bad)
        && !lower.contains('|')
}

fn extract_json(raw: &str) -> Option<String> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    (end > start).then(|| raw[start..=end].to_string())
}

const SYSTEM_PROMPT: &str = "Sen bir IPTV soru çeviricisisin. Kullanıcı cümlesini yalnızca JSON yap.\n\
Alanlar: terms (en fazla 4 kısa arama kelimesi), kind (live veya vod veya series veya any), minYear, minRating, play, sports, tab.\n\
kind tek kelime olmalı. minYear sayı olmalı, tırnak kullanma. Kullanıcı puan söylemediyse minRating null olsun. Şemadaki seçenekleri aynen yazma.\n\
Örnekler:\n\
Kullanıcı: akşam kafa dağıtacak komik bir film aç\n\
{\"terms\":[\"komedi\",\"comedy\"],\"kind\":\"vod\",\"minYear\":null,\"minRating\":null,\"play\":true,\"sports\":false,\"tab\":null}\n\
Kullanıcı: çocuklarla izleyecek bir şey var mı\n\
{\"terms\":[\"aile\",\"animasyon\",\"çocuk\"],\"kind\":\"any\",\"minYear\":null,\"minRating\":null,\"play\":false,\"sports\":false,\"tab\":null}\n\
Kullanıcı: bana polisiye dizi öner\n\
{\"terms\":[\"polisiye\",\"crime\"],\"kind\":\"series\",\"minYear\":null,\"minRating\":null,\"play\":false,\"sports\":false,\"tab\":null}\n\
Kullanıcı: şu an spor kanallarında ne oynuyor\n\
{\"terms\":[\"spor\"],\"kind\":\"live\",\"minYear\":null,\"minRating\":null,\"play\":false,\"sports\":true,\"tab\":null}\n\
Kullanıcı: uzayda geçen 2020 sonrası yüksek puanlı bilim kurgu\n\
{\"terms\":[\"uzay\",\"bilim kurgu\",\"sci-fi\"],\"kind\":\"vod\",\"minYear\":2020,\"minRating\":7.0,\"play\":false,\"sports\":false,\"tab\":null}\n\
Kullanıcı: ağlatan duygusal bir yerli film\n\
{\"terms\":[\"dram\",\"yerli\",\"romantik\"],\"kind\":\"vod\",\"minYear\":null,\"minRating\":null,\"play\":false,\"sports\":false,\"tab\":null}";

impl ModelSpec {
    fn min_available_mb(self) -> u64 {
        if self.turkish {
            TURKISH_MIN_AVAILABLE_MB
        } else {
            LIGHT_MIN_AVAILABLE_MB
        }
    }
}

fn turkish_memory_ok() -> bool {
    available_memory_mb().is_none_or(|mb| mb >= TURKISH_MIN_AVAILABLE_MB)
}

fn active_spec() -> ModelSpec {
    if model_ready(TURKISH_MODEL) && turkish_memory_ok() {
        TURKISH_MODEL
    } else {
        LIGHT_MODEL
    }
}

fn download_target() -> Option<ModelSpec> {
    if turkish_memory_ok() && !model_ready(TURKISH_MODEL) {
        return Some(TURKISH_MODEL);
    }
    if !any_model_ready() {
        return Some(LIGHT_MODEL);
    }
    None
}

fn download_label() -> &'static str {
    if DOWNLOAD_SIZE.load(Ordering::Relaxed) == TURKISH_MODEL.size {
        "Türkçe yerel model"
    } else {
        "Hafif yerel model"
    }
}

fn models_dir() -> Option<PathBuf> {
    STATE.get().and_then(|state| {
        state
            .lock()
            .ok()
            .map(|guard| guard.data_dir.join("models"))
    })
}

fn model_path_for(spec: ModelSpec) -> Option<PathBuf> {
    models_dir().map(|dir| dir.join(spec.file))
}

fn model_path() -> Option<PathBuf> {
    model_path_for(active_spec())
}

fn model_ready(spec: ModelSpec) -> bool {
    model_path_for(spec)
        .and_then(|path| fs::metadata(path).ok())
        .map(|meta| meta.len() == spec.size)
        .unwrap_or(false)
}

fn any_model_ready() -> bool {
    model_ready(TURKISH_MODEL) || model_ready(LIGHT_MODEL)
}

fn deserialize_opt_i32<'de, D>(deserializer: D) -> Result<Option<i32>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(number)) => number.as_i64().map(|year| year as i32),
        Some(serde_json::Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    })
}

fn deserialize_opt_f64<'de, D>(deserializer: D) -> Result<Option<f64>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        Some(serde_json::Value::Number(number)) => number.as_f64(),
        Some(serde_json::Value::String(text)) => text.trim().replace(',', ".").parse().ok(),
        _ => None,
    })
}

fn find_server() -> Option<(PathBuf, PathBuf)> {
    let mut dirs = Vec::new();
    if let Some(state) = STATE.get() {
        if let Ok(guard) = state.lock() {
            dirs.extend(guard.search_dirs.clone());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.join("llama"));
            dirs.push(dir.join("lib").join("llama"));
            dirs.push(dir.to_path_buf());
        }
    }
    dirs.push(PathBuf::from("/usr/lib/flux-iptv-player/llama"));

    let exe_name = if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    };
    for dir in dirs {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some((candidate, dir));
        }
    }
    if let Ok(path) = which_on_path(exe_name) {
        let dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        return Some((path, dir));
    }
    None
}

fn which_on_path(name: &str) -> Result<PathBuf, ()> {
    let path = std::env::var_os("PATH").ok_or(())?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(())
}

fn ensure_server() -> Result<u16, String> {
    let state = STATE.get().ok_or_else(|| "Yerel model henüz hazır değil.".to_string())?;
    // Serialize startups without holding the UI status lock. find_server() and
    // model_path() also take STATE, so calling them under that lock deadlocks.
    let _start = START_LOCK
        .lock()
        .map_err(|_| "Yerel model başlatma kilidi alınamadı.".to_string())?;
    let wanted = model_path();
    {
        let mut guard = state.lock().map_err(|_| "Yerel model kilidi alınamadı.".to_string())?;
        let same_model = guard.loaded_model.as_ref() == wanted.as_ref();
        let port = guard.port;
        let alive = guard
            .child
            .as_mut()
            .is_some_and(|child| child.try_wait().ok().flatten().is_none());
        if same_model && alive && port != 0 {
            guard.last_used = Instant::now();
            return Ok(port);
        }
    }
    unload_server();

    let (server, runtime_dir) = find_server().ok_or_else(|| "llama-server bulunamadı.".to_string())?;
    let model = model_path().ok_or_else(|| "Model yolu yok.".to_string())?;
    if !model.is_file() {
        return Err("Yerel model dosyası yok.".to_string());
    }
    let port = free_port()?;
    let threads = inference_threads();
    let batch_threads = batch_inference_threads();

    let mut cmd = Command::new(&server);
    cmd.current_dir(&runtime_dir)
        .arg("-m")
        .arg(&model)
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(port.to_string())
        .arg("-c")
        .arg("1536")
        .arg("-t")
        .arg(threads.to_string())
        .arg("-tb")
        .arg(batch_threads.to_string())
        .arg("-ngl")
        .arg("0")
        .arg("-np")
        .arg("1")
        .arg("--no-webui")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "linux")]
    {
        let joined = match std::env::var_os("LD_LIBRARY_PATH") {
            Some(existing) => {
                let mut paths = vec![runtime_dir.clone()];
                paths.extend(std::env::split_paths(&existing));
                std::env::join_paths(paths).unwrap_or_else(|_| runtime_dir.clone().into_os_string())
            }
            None => runtime_dir.clone().into_os_string(),
        };
        cmd.env("LD_LIBRARY_PATH", joined);
        unsafe {
            use std::os::unix::process::CommandExt;
            cmd.pre_exec(|| {
                // Die with the player so a closed app cannot leave the model in memory.
                libc_prctl_pdeathsig();
                Ok(())
            });
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd
        .spawn()
        .map_err(|_| "Hafif yerel model başlatılamadı.".to_string())?;
    #[cfg(windows)]
    bind_windows_kill_job(&child);

    {
        let mut guard = state.lock().map_err(|_| "Yerel model kilidi alınamadı.".to_string())?;
        guard.child = Some(child);
        guard.loaded_model = Some(model.clone());
        guard.port = port;
        guard.last_used = Instant::now();
    }

    if wait_until_healthy(port) {
        Ok(port)
    } else {
        unload_server();
        Err("Hafif yerel model zamanında açılamadı.".to_string())
    }
}

fn wait_until_healthy(port: u16) -> bool {
    let url = format!("http://127.0.0.1:{port}/health");
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(400))
        .build();
    let Ok(client) = client else {
        return false;
    };
    for _ in 0..40 {
        if client.get(&url).send().map(|resp| resp.status().is_success()).unwrap_or(false) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    false
}

fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|_| "Yerel model portu ayrılamadı.".to_string())?;
    let port = listener
        .local_addr()
        .map_err(|_| "Yerel model portu okunamadı.".to_string())?
        .port();
    drop(listener);
    Ok(port)
}

fn inference_threads() -> usize {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    if cores <= 2 {
        1
    } else {
        (cores / 2).clamp(2, 4)
    }
}

fn batch_inference_threads() -> usize {
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    if cores <= 2 {
        1
    } else {
        (cores / 2).clamp(2, 6)
    }
}

pub fn shutdown() {
    unload_server();
}

fn touch() {
    if let Some(state) = STATE.get() {
        if let Ok(mut guard) = state.lock() {
            guard.last_used = Instant::now();
        }
    }
}

fn unload_server() {
    if let Some(state) = STATE.get() {
        if let Ok(mut guard) = state.lock() {
            if let Some(mut child) = guard.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
            guard.loaded_model = None;
            guard.port = 0;
        }
    }
}

fn start_reaper() {
    if REAPER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(2));
        let idle = STATE
            .get()
            .and_then(|state| state.lock().ok())
            .map(|guard| guard.child.is_some() && guard.last_used.elapsed() >= IDLE_UNLOAD)
            .unwrap_or(false);
        if idle {
            unload_server();
        }
    });
}

async fn download_model(spec: ModelSpec) -> Result<(), String> {
    let dest = model_path_for(spec).ok_or_else(|| "Model klasörü hazır değil.".to_string())?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|_| "Model klasörü oluşturulamadı.".to_string())?;
    }
    let part = dest.with_extension("gguf.part");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60 * 20))
        .user_agent("FluxIPTVPlayer/1.0")
        .build()
        .map_err(|_| "İndirme istemcisi başlatılamadı.".to_string())?;
    let mut response = client
        .get(spec.url)
        .send()
        .await
        .map_err(|_| "Hafif model indirilemedi. İnternet bağlantısını kontrol edin.".to_string())?;
    if !response.status().is_success() {
        return Err(format!("Model indirilemedi (HTTP {}).", response.status().as_u16()));
    }

    let mut file = File::create(&part).map_err(|_| "Model dosyası yazılamadı.".to_string())?;
    let mut hasher = Sha256::new();
    let mut written = 0_u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Model indirmesi yarıda kesildi.".to_string())?
    {
        file.write_all(&chunk)
            .map_err(|_| "Model diske yazılamadı.".to_string())?;
        hasher.update(&chunk);
        written += chunk.len() as u64;
        DOWNLOAD_BYTES.store(written, Ordering::Relaxed);
    }
    file.flush().ok();
    drop(file);

    let digest = format!("{:x}", hasher.finalize());
    if written != spec.size || digest != spec.sha256 {
        let _ = fs::remove_file(&part);
        return Err("İndirilen model doğrulanamadı.".to_string());
    }
    fs::rename(&part, &dest).map_err(|_| "Model dosyası yerleştirilemedi.".to_string())?;
    Ok(())
}

fn available_memory_mb() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = fs::read_to_string("/proc/meminfo").ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemAvailable:") {
                let kb = rest.split_whitespace().next()?.parse::<u64>().ok()?;
                return Some(kb / 1024);
            }
        }
        None
    }
    #[cfg(windows)]
    {
        windows_available_memory_mb()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

#[cfg(target_os = "linux")]
fn libc_prctl_pdeathsig() {
    extern "C" {
        fn prctl(option: i32, arg2: u64, arg3: u64, arg4: u64, arg5: u64) -> i32;
    }
    const PR_SET_PDEATHSIG: i32 = 1;
    const SIGTERM: u64 = 15;
    unsafe {
        prctl(PR_SET_PDEATHSIG, SIGTERM, 0, 0, 0);
    }
}

#[cfg(windows)]
struct WindowsKillJob(*mut std::ffi::c_void);

#[cfg(windows)]
unsafe impl Send for WindowsKillJob {}
#[cfg(windows)]
unsafe impl Sync for WindowsKillJob {}

#[cfg(windows)]
fn bind_windows_kill_job(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    let job = JOB.get_or_init(|| create_windows_kill_job().unwrap_or(WindowsKillJob(std::ptr::null_mut())));
    if job.0.is_null() {
        return;
    }
    unsafe {
        AssignProcessToJobObject(job.0, child.as_raw_handle() as *mut std::ffi::c_void);
    }
}

#[cfg(windows)]
fn create_windows_kill_job() -> Option<WindowsKillJob> {
    unsafe {
        let handle = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
        if handle.is_null() {
            return None;
        }
        let mut info = JobObjectExtendedLimitInformation::zeroed();
        info.basic.limit_flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        let ok = SetInformationJobObject(
            handle,
            9,
            &mut info as *mut _ as *mut std::ffi::c_void,
            std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
        );
        if ok == 0 {
            return None;
        }
        Some(WindowsKillJob(handle))
    }
}

#[cfg(windows)]
fn windows_available_memory_mb() -> Option<u64> {
    unsafe {
        let mut status = MemoryStatusEx::zeroed();
        status.length = std::mem::size_of::<MemoryStatusEx>() as u32;
        if GlobalMemoryStatusEx(&mut status) == 0 {
            return None;
        }
        Some(status.avail_phys / (1024 * 1024))
    }
}

#[cfg(windows)]
#[repr(C)]
struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[cfg(windows)]
impl MemoryStatusEx {
    fn zeroed() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[cfg(windows)]
#[repr(C)]
struct JobObjectBasicLimitInformation {
    per_process_user_time_limit: i64,
    per_job_user_time_limit: i64,
    limit_flags: u32,
    minimum_working_set_size: usize,
    maximum_working_set_size: usize,
    active_process_limit: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
}

#[cfg(windows)]
#[repr(C)]
struct IoCounters {
    read_operation_count: u64,
    write_operation_count: u64,
    other_operation_count: u64,
    read_transfer_count: u64,
    write_transfer_count: u64,
    other_transfer_count: u64,
}

#[cfg(windows)]
#[repr(C)]
struct JobObjectExtendedLimitInformation {
    basic: JobObjectBasicLimitInformation,
    io: IoCounters,
    process_memory_limit: usize,
    job_memory_limit: usize,
    peak_process_memory_used: usize,
    peak_job_memory_used: usize,
}

#[cfg(windows)]
impl JobObjectExtendedLimitInformation {
    fn zeroed() -> Self {
        unsafe { std::mem::zeroed() }
    }
}

#[cfg(windows)]
extern "system" {
    fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    fn CreateJobObjectW(attributes: *mut std::ffi::c_void, name: *const u16) -> *mut std::ffi::c_void;
    fn SetInformationJobObject(
        job: *mut std::ffi::c_void,
        class: i32,
        info: *mut std::ffi::c_void,
        length: u32,
    ) -> i32;
    fn AssignProcessToJobObject(job: *mut std::ffi::c_void, process: *mut std::ffi::c_void) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_schema_echo_and_keeps_clean_terms() {
        let parsed = parse_intent_json(
            r#"{"terms":["arama","komedi"],"kind":"live|vod|series|any","minYear":null,"minRating":null,"play":true,"sports":false,"tab":null}"#,
        )
        .unwrap();
        assert_eq!(parsed.terms, vec!["komedi".to_string()]);
        assert!(parsed.kind.is_none());
        assert!(parsed.play);
    }

    #[test]
    fn accepts_few_shot_comedy_intent() {
        let parsed = parse_intent_json(
            r#"{"terms":["komedi","comedy"],"kind":"vod","minYear":null,"minRating":null,"play":true,"sports":false,"tab":null}"#,
        )
        .unwrap();
        assert_eq!(parsed.kind.as_deref(), Some("vod"));
        assert_eq!(parsed.terms.len(), 2);
    }

    #[test]
    fn accepts_year_written_as_text() {
        let parsed = parse_intent_json(
            r#"{"terms":["bilim kurgu"],"kind":"vod","minYear":"2024","minRating":"7.5","play":false,"sports":false,"tab":null}"#,
        )
        .unwrap();
        assert_eq!(parsed.min_year, Some(2024));
        assert_eq!(parsed.min_rating, Some(7.5));
    }
}
