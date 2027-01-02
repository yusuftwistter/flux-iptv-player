#[cfg(target_os = "linux")]
use std::process::Command;

#[cfg(target_os = "linux")]
fn flux_sink_inputs() -> Vec<(u32, bool)> {
    let output = match Command::new("pactl").args(["list", "sink-inputs"]).output() {
        Ok(output) if output.status.success() => output,
        _ => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut inputs = Vec::new();
    let mut index: Option<u32> = None;
    let mut muted = false;
    let mut ours = false;

    let flush = |index: &mut Option<u32>, muted: &mut bool, ours: &mut bool, inputs: &mut Vec<(u32, bool)>| {
        if let Some(id) = index.take() {
            if *ours {
                inputs.push((id, *muted));
            }
        }
        *muted = false;
        *ours = false;
    };

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Sink Input #") {
            flush(&mut index, &mut muted, &mut ours, &mut inputs);
            index = rest.trim().parse::<u32>().ok();
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("Mute:") {
            muted = rest.trim().eq_ignore_ascii_case("yes");
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("flux-iptv-player")
            || lower.contains("fluxiptv")
            || lower.contains("com.fluxiptv.player")
        {
            ours = true;
        }
    }
    flush(&mut index, &mut muted, &mut ours, &mut inputs);
    inputs
}

/// `None` when this app has no active audio stream to read.
#[tauri::command]
pub async fn app_audio_muted() -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        tokio::task::spawn_blocking(|| {
            let inputs = flux_sink_inputs();
            if inputs.is_empty() {
                return None;
            }
            // The taskbar speaker badge mutes every stream that belongs to the app.
            Some(inputs.iter().all(|(_, muted)| *muted))
        })
        .await
        .ok()
        .flatten()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[tauri::command]
pub async fn set_app_audio_muted(muted: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        tokio::task::spawn_blocking(move || {
            let flag = if muted { "1" } else { "0" };
            for (index, _) in flux_sink_inputs() {
                let status = Command::new("pactl")
                    .args(["set-sink-input-mute", &index.to_string(), flag])
                    .status()
                    .map_err(|err| err.to_string())?;
                if !status.success() {
                    return Err("Uygulama sesi güncellenemedi.".into());
                }
            }
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = muted;
        Ok(())
    }
}
