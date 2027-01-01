//! In-app GitHub release updates for Windows and Linux.
//! The app only notifies; install runs after the user presses the update button.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const GITHUB_OWNER: &str = "yusuftwistter";
const GITHUB_REPO: &str = "flux-iptv-player";
const USER_AGENT: &str = "FluxIPTV-Player-Updater";
const APPLY_FLAG: &str = "--flux-apply-update";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub current_version: String,
    pub latest_version: Option<String>,
    pub update_available: bool,
    pub release_name: Option<String>,
    pub release_notes: Option<String>,
    pub asset_name: Option<String>,
    pub source_ready: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProgress {
    downloaded: u64,
    total: Option<u64>,
    percent: Option<u8>,
    stage: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    name: Option<String>,
    body: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GhAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InstallKind {
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    WindowsSetup,
    LinuxAppImage,
    LinuxPortable,
    LinuxDeb,
    LinuxPacman,
}

pub fn current_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

fn github_headers() -> reqwest::header::HeaderMap {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::USER_AGENT,
        reqwest::header::HeaderValue::from_static(USER_AGENT),
    );
    headers.insert(
        reqwest::header::ACCEPT,
        reqwest::header::HeaderValue::from_static("application/vnd.github+json"),
    );
    headers.insert(
        "X-GitHub-Api-Version",
        reqwest::header::HeaderValue::from_static("2022-11-28"),
    );
    headers
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(45))
        .redirect(reqwest::redirect::Policy::limited(8))
        .build()
        .map_err(|e| format!("Güncelleme istemcisi kurulamadı: {e}"))
}

fn normalize_version(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string()
}

fn parse_version(raw: &str) -> Vec<u64> {
    normalize_version(raw)
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let left = parse_version(latest);
    let right = parse_version(current);
    let len = left.len().max(right.len()).max(1);
    for i in 0..len {
        let a = *left.get(i).unwrap_or(&0);
        let b = *right.get(i).unwrap_or(&0);
        if a != b {
            return a > b;
        }
    }
    false
}

fn detect_install_kind() -> InstallKind {
    #[cfg(target_os = "windows")]
    {
        InstallKind::WindowsSetup
    }
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("APPIMAGE").is_some() {
            return InstallKind::LinuxAppImage;
        }
        if let Ok(exe) = std::env::current_exe() {
            let path = exe.to_string_lossy();
            if path.starts_with("/usr/") || path.starts_with("/opt/") {
                if Path::new("/etc/arch-release").exists() {
                    return InstallKind::LinuxPacman;
                }
                return InstallKind::LinuxDeb;
            }
            if is_writable_target(&exe) {
                return InstallKind::LinuxPortable;
            }
            if Path::new("/etc/arch-release").exists() {
                return InstallKind::LinuxPacman;
            }
            return InstallKind::LinuxDeb;
        }
        InstallKind::LinuxPortable
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        InstallKind::LinuxPortable
    }
}

fn is_writable_target(path: &Path) -> bool {
    if let Some(parent) = path.parent() {
        let probe = parent.join(".flux-update-write-test");
        match fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&probe)
        {
            Ok(_) => {
                let _ = fs::remove_file(probe);
                true
            }
            Err(_) => false,
        }
    } else {
        false
    }
}

fn pick_asset_name(names: &[String], kind: InstallKind) -> Option<String> {
    let lower: Vec<(String, String)> = names
        .iter()
        .map(|name| (name.clone(), name.to_ascii_lowercase()))
        .collect();

    match kind {
        InstallKind::WindowsSetup => lower
            .iter()
            .find(|(_, name)| name.ends_with("-setup.exe") || name.ends_with("_setup.exe"))
            .or_else(|| {
                lower.iter().find(|(_, name)| {
                    name.ends_with(".exe") && !name.contains("uninstall")
                })
            })
            .or_else(|| lower.iter().find(|(_, name)| name.ends_with(".msi")))
            .map(|(original, _)| original.clone()),
        InstallKind::LinuxAppImage => lower
            .iter()
            .find(|(_, name)| name.ends_with(".appimage"))
            .map(|(original, _)| original.clone()),
        InstallKind::LinuxPortable => lower
            .iter()
            .find(|(_, name)| {
                name.contains("linux")
                    && !name.ends_with(".appimage")
                    && !name.ends_with(".deb")
                    && !name.ends_with(".rpm")
                    && !name.contains(".pkg.")
            })
            .or_else(|| lower.iter().find(|(_, name)| name.ends_with(".appimage")))
            .map(|(original, _)| original.clone()),
        InstallKind::LinuxDeb => lower
            .iter()
            .find(|(_, name)| name.ends_with(".deb"))
            .or_else(|| lower.iter().find(|(_, name)| name.ends_with(".appimage")))
            .map(|(original, _)| original.clone()),
        InstallKind::LinuxPacman => lower
            .iter()
            .find(|(_, name)| name.ends_with(".pkg.tar.zst") || name.ends_with(".pkg.tar.xz"))
            .or_else(|| lower.iter().find(|(_, name)| name.ends_with(".appimage")))
            .map(|(original, _)| original.clone()),
    }
}

fn install_kind_for_asset(asset_name: &str, preferred: InstallKind) -> InstallKind {
    let lower = asset_name.to_ascii_lowercase();
    if lower.ends_with(".deb") {
        InstallKind::LinuxDeb
    } else if lower.ends_with(".pkg.tar.zst") || lower.ends_with(".pkg.tar.xz") {
        InstallKind::LinuxPacman
    } else if lower.ends_with(".appimage") {
        if preferred == InstallKind::LinuxAppImage {
            InstallKind::LinuxAppImage
        } else {
            InstallKind::LinuxPortable
        }
    } else {
        preferred
    }
}

async fn fetch_latest_release(client: &reqwest::Client) -> Result<GhRelease, String> {
    let latest_url =
        format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest");
    let response = client
        .get(&latest_url)
        .headers(github_headers())
        .send()
        .await
        .map_err(|e| format!("GitHub güncelleme denetimi başarısız: {e}"))?;

    if response.status().is_success() {
        return response
            .json::<GhRelease>()
            .await
            .map_err(|e| format!("GitHub sürüm yanıtı okunamadı: {e}"));
    }

    if response.status().as_u16() == 404 {
        let list_url =
            format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases");
        let list = client
            .get(&list_url)
            .headers(github_headers())
            .send()
            .await
            .map_err(|e| format!("GitHub sürüm listesi alınamadı: {e}"))?;
        if list.status().is_success() {
            let releases: Vec<GhRelease> = list
                .json()
                .await
                .map_err(|e| format!("GitHub sürüm listesi okunamadı: {e}"))?;
            if let Some(release) = releases
                .into_iter()
                .find(|item| !item.draft && !item.prerelease)
            {
                return Ok(release);
            }
            return Err("GitHub üzerinde yayınlanmış bir sürüm henüz yok.".into());
        }
        if list.status().as_u16() == 404 || list.status().as_u16() == 401 {
            return Err("GitHub deposu henüz herkese açık değil veya yayınlanmış sürüm yok.".into());
        }
        return Err(format!(
            "GitHub sürüm listesi alınamadı (HTTP {}).",
            list.status()
        ));
    }

    Err(format!(
        "GitHub güncelleme denetimi başarısız (HTTP {}).",
        response.status()
    ))
}

fn emit_progress(app: &AppHandle, downloaded: u64, total: Option<u64>, stage: &str) {
    let percent = total.filter(|value| *value > 0).map(|value| {
        ((downloaded.saturating_mul(100)) / value).min(100) as u8
    });
    let _ = app.emit(
        "update-progress",
        UpdateProgress {
            downloaded,
            total,
            percent,
            stage: stage.to_string(),
        },
    );
}

async fn download_asset(
    app: &AppHandle,
    client: &reqwest::Client,
    asset: &GhAsset,
    dest: &Path,
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("İndirme klasörü oluşturulamadı: {e}"))?;
    }

    let mut response = client
        .get(&asset.browser_download_url)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .send()
        .await
        .map_err(|e| format!("Güncelleme indirilemedi: {e}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "Güncelleme dosyası indirilemedi (HTTP {}).",
            response.status()
        ));
    }

    let total = response.content_length().or(Some(asset.size).filter(|size| *size > 0));
    let mut file =
        fs::File::create(dest).map_err(|e| format!("Güncelleme dosyası yazılamadı: {e}"))?;
    let mut downloaded = 0_u64;
    emit_progress(app, 0, total, "İndiriliyor");

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Güncelleme indirilirken bağlantı koptu: {e}"))?
    {
        file.write_all(&chunk)
            .map_err(|e| format!("Güncelleme dosyası yazılamadı: {e}"))?;
        downloaded += chunk.len() as u64;
        emit_progress(app, downloaded, total, "İndiriliyor");
    }

    file.flush()
        .map_err(|e| format!("Güncelleme dosyası kapatılamadı: {e}"))?;

    let written = fs::metadata(dest)
        .map(|meta| meta.len())
        .unwrap_or(0);
    if written < 1024 {
        let _ = fs::remove_file(dest);
        return Err("İndirilen güncelleme dosyası geçersiz.".into());
    }
    Ok(())
}

fn update_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(|e| format!("Güncelleme klasörü bulunamadı: {e}"))?
        .join("updates");
    fs::create_dir_all(&dir).map_err(|e| format!("Güncelleme klasörü oluşturulamadı: {e}"))?;
    Ok(dir)
}

fn current_pid() -> u32 {
    std::process::id()
}

fn spawn_apply_helper(installer: &Path, relaunch: &Path, kind: &str) -> Result<(), String> {
    let helper_src = std::env::current_exe().map_err(|e| format!("Uygulama yolu alınamadı: {e}"))?;
    let helper_path = std::env::temp_dir().join(if cfg!(windows) {
        "flux-iptv-update-helper.exe"
    } else {
        "flux-iptv-update-helper"
    });
    fs::copy(&helper_src, &helper_path)
        .map_err(|e| format!("Güncelleme yardımcısı hazırlanamadı: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&helper_path, fs::Permissions::from_mode(0o755));
    }

    let mut command = Command::new(&helper_path);
    command
        .arg(APPLY_FLAG)
        .arg(format!("--pid={}", current_pid()))
        .arg(format!("--installer={}", installer.display()))
        .arg(format!("--relaunch={}", relaunch.display()))
        .arg(format!("--kind={kind}"));

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const DETACHED_PROCESS: u32 = 0x00000008;
        command.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }

    command
        .spawn()
        .map_err(|e| format!("Güncelleme yardımcısı başlatılamadı: {e}"))?;
    Ok(())
}

fn wait_for_pid_exit(pid: u32) {
    for _ in 0..120 {
        if !pid_is_running(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn pid_is_running(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        PathBuf::from(format!("/proc/{pid}")).exists()
    }
    #[cfg(target_os = "windows")]
    {
        let mut command = Command::new("tasklist");
        command.args(["/FI", &format!("PID eq {pid}"), "/NH"]);
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command
            .output()
            .ok()
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line.contains(&pid.to_string()))
            })
            .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = pid;
        false
    }
}

fn relaunch_app(path: &Path) {
    if path.exists() {
        let mut command = Command::new(path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            const DETACHED_PROCESS: u32 = 0x00000008;
            command.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
        }
        #[cfg(target_os = "linux")]
        {
            command.env("APPIMAGE_EXTRACT_AND_RUN", "1");
        }
        let _ = command.spawn();
    }
}

#[cfg(unix)]
fn make_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("Güncelleme dosyası çalıştırılabilir yapılamadı: {e}"))
}

fn replace_file(src: &Path, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Hedef klasör oluşturulamadı: {e}"))?;
    }
    let tmp = dest.with_extension("fluxnew");
    fs::copy(src, &tmp).map_err(|e| format!("Yeni sürüm kopyalanamadı: {e}"))?;
    #[cfg(unix)]
    make_executable(&tmp)?;
    fs::rename(&tmp, dest).map_err(|e| format!("Yeni sürüm yerleştirilemedi: {e}"))?;
    Ok(())
}

/// Headless helper used after the UI process exits. Never opens a console.
pub fn apply_pending_update_from_args(args: &[String]) {
    let mut pid = 0_u32;
    let mut installer = PathBuf::new();
    let mut relaunch = PathBuf::new();
    let mut kind = String::new();

    for arg in args {
        if let Some(value) = arg.strip_prefix("--pid=") {
            pid = value.parse().unwrap_or(0);
        } else if let Some(value) = arg.strip_prefix("--installer=") {
            installer = PathBuf::from(value);
        } else if let Some(value) = arg.strip_prefix("--relaunch=") {
            relaunch = PathBuf::from(value);
        } else if let Some(value) = arg.strip_prefix("--kind=") {
            kind = value.to_string();
        }
    }

    if pid > 0 {
        wait_for_pid_exit(pid);
    }

    match kind.as_str() {
        "windows-setup" => {
            if installer.exists() {
                let lower = installer
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let mut command = if lower == "msi" {
                    let mut cmd = Command::new("msiexec");
                    cmd.args(["/i", &installer.to_string_lossy(), "/qn", "/norestart"]);
                    cmd
                } else {
                    let mut cmd = Command::new(&installer);
                    cmd.arg("/S");
                    cmd
                };
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    const CREATE_NO_WINDOW: u32 = 0x08000000;
                    command.creation_flags(CREATE_NO_WINDOW);
                }
                let _ = command.status();
            }
            relaunch_app(&relaunch);
        }
        "linux-deb" => {
            if installer.exists() {
                let _ = Command::new("pkexec")
                    .args(["dpkg", "-i", &installer.to_string_lossy()])
                    .status();
            }
            relaunch_app(&relaunch);
        }
        "linux-pacman" => {
            if installer.exists() {
                let _ = Command::new("pkexec")
                    .args(["pacman", "-U", "--noconfirm", &installer.to_string_lossy()])
                    .status();
            }
            relaunch_app(&relaunch);
        }
        _ => {
            if installer.exists() && !relaunch.as_os_str().is_empty() {
                let _ = replace_file(&installer, &relaunch);
            }
            relaunch_app(&relaunch);
        }
    }
}

pub fn wants_apply_update(args: &[String]) -> bool {
    args.iter().any(|arg| arg == APPLY_FLAG)
}

fn no_update(message: impl Into<String>, source_ready: bool) -> UpdateCheck {
    UpdateCheck {
        current_version: current_version(),
        latest_version: None,
        update_available: false,
        release_name: None,
        release_notes: None,
        asset_name: None,
        source_ready,
        message: message.into(),
    }
}

#[tauri::command]
pub async fn check_for_update() -> Result<UpdateCheck, String> {
    let client = http_client()?;
    let release = match fetch_latest_release(&client).await {
        Ok(release) => release,
        Err(message) => return Ok(no_update(message, false)),
    };

    let latest = normalize_version(&release.tag_name);
    let current = current_version();
    let kind = detect_install_kind();
    let names: Vec<String> = release.assets.iter().map(|asset| asset.name.clone()).collect();
    let asset_name = pick_asset_name(&names, kind);
    let newer = is_newer_version(&latest, &current);

    if !newer {
        return Ok(UpdateCheck {
            current_version: current,
            latest_version: Some(latest),
            update_available: false,
            release_name: release.name,
            release_notes: release.body,
            asset_name,
            source_ready: true,
            message: "Uygulama güncel.".into(),
        });
    }

    if asset_name.is_none() {
        return Ok(UpdateCheck {
            current_version: current,
            latest_version: Some(latest.clone()),
            update_available: false,
            release_name: release.name,
            release_notes: release.body,
            asset_name: None,
            source_ready: true,
            message: format!("Yeni sürüm {latest} var, ancak bu platform için kurulum dosyası henüz yüklenmemiş."),
        });
    }

    Ok(UpdateCheck {
        current_version: current,
        latest_version: Some(latest.clone()),
        update_available: true,
        release_name: release.name,
        release_notes: release.body,
        asset_name,
        source_ready: true,
        message: format!("Yeni sürüm hazır: {latest}"),
    })
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let client = http_client()?;
    let release = fetch_latest_release(&client).await?;
    let latest = normalize_version(&release.tag_name);
    if !is_newer_version(&latest, &current_version()) {
        return Err("Kurulacak yeni bir sürüm yok.".into());
    }

    let preferred = detect_install_kind();
    let names: Vec<String> = release.assets.iter().map(|asset| asset.name.clone()).collect();
    let asset_name = pick_asset_name(&names, preferred)
        .ok_or_else(|| "Bu platform için GitHub kurulum dosyası bulunamadı.".to_string())?;
    let asset = release
        .assets
        .iter()
        .find(|item| item.name == asset_name)
        .cloned()
        .ok_or_else(|| "Seçilen güncelleme dosyası bulunamadı.".to_string())?;

    let kind = install_kind_for_asset(&asset.name, preferred);
    let dest = update_dir(&app)?.join(&asset.name);
    emit_progress(&app, 0, Some(asset.size), "İndiriliyor");
    download_asset(&app, &client, &asset, &dest).await?;
    emit_progress(&app, asset.size.max(1), Some(asset.size.max(1)), "Kurulum hazırlanıyor");

    let relaunch = match kind {
        InstallKind::LinuxAppImage => std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok())
            .ok_or_else(|| "AppImage yolu alınamadı.".to_string())?,
        _ => std::env::current_exe().map_err(|e| format!("Uygulama yolu alınamadı: {e}"))?,
    };

    let kind_arg = match kind {
        InstallKind::WindowsSetup => "windows-setup",
        InstallKind::LinuxDeb => "linux-deb",
        InstallKind::LinuxPacman => "linux-pacman",
        InstallKind::LinuxAppImage | InstallKind::LinuxPortable => "linux-replace",
    };

    spawn_apply_helper(&dest, &relaunch, kind_arg)?;
    emit_progress(&app, asset.size.max(1), Some(asset.size.max(1)), "Yeniden başlatılıyor");
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions_are_detected() {
        assert!(is_newer_version("1.0.1", "1.0.0"));
        assert!(is_newer_version("v1.2.0", "1.1.9"));
        assert!(!is_newer_version("1.0.0", "1.0.0"));
        assert!(!is_newer_version("1.0.0", "1.0.1"));
    }

    #[test]
    fn windows_prefers_nsis_setup() {
        let names = vec![
            "Flux IPTV Player_1.0.1_x64_en-US.msi".into(),
            "Flux IPTV Player_1.0.1_x64-setup.exe".into(),
        ];
        assert_eq!(
            pick_asset_name(&names, InstallKind::WindowsSetup).as_deref(),
            Some("Flux IPTV Player_1.0.1_x64-setup.exe")
        );
    }

    #[test]
    fn linux_portable_prefers_appimage() {
        let names = vec![
            "Flux IPTV Player_1.0.1_amd64.deb".into(),
            "Flux IPTV Player_1.0.1_amd64.AppImage".into(),
        ];
        assert_eq!(
            pick_asset_name(&names, InstallKind::LinuxPortable).as_deref(),
            Some("Flux IPTV Player_1.0.1_amd64.AppImage")
        );
        let with_binary = vec![
            "Flux IPTV Player_1.0.1_amd64.AppImage".into(),
            "flux-iptv-player-linux-x86_64".into(),
        ];
        assert_eq!(
            pick_asset_name(&with_binary, InstallKind::LinuxPortable).as_deref(),
            Some("flux-iptv-player-linux-x86_64")
        );
        assert_eq!(
            pick_asset_name(&names, InstallKind::LinuxDeb).as_deref(),
            Some("Flux IPTV Player_1.0.1_amd64.deb")
        );
    }

    #[test]
    fn arch_prefers_pacman_package() {
        let names = vec![
            "Flux IPTV Player_1.0.1_amd64.AppImage".into(),
            "flux-iptv-player-1.0.1-1-x86_64.pkg.tar.zst".into(),
        ];
        assert_eq!(
            pick_asset_name(&names, InstallKind::LinuxPacman).as_deref(),
            Some("flux-iptv-player-1.0.1-1-x86_64.pkg.tar.zst")
        );
    }
}
