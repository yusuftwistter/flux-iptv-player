use crate::models::{AppSettings, CatchupResolved, Channel, Profile};
use chrono::{DateTime, Datelike, Timelike, Utc};
use url::Url;

/// Resolve a playback URL for server-side Catch-up / TV Archive replay and seeking.
/// Supports:
/// - Xtream Codes native `/timeshift/{user}/{pass}/{duration_min}/{YYYY-MM-DD:HH-mm}/{stream_id}.{ext}`
/// - M3U `default` template substitution (`catchup-source`)
/// - M3U `append` template appended to live stream URL
/// - M3U `shift` (`?utc=...&lutc=...`)
/// - M3U `flussonic` / `flussonic-hls` / `flussonic-ts` / `fs`
/// - M3U `xc` (Xtream Codes style rewrite from live M3U URL)
pub fn resolve_catchup_url(
    profile: &Profile,
    channel: &Channel,
    settings: &AppSettings,
    program_start_ts: i64,
    program_end_ts: i64,
    seek_offset_sec: i64,
    exact_start: bool,
) -> Result<CatchupResolved, String> {
    let now = Utc::now().timestamp();
    let pre_buf = settings.catchup_pre_buffer_min.max(0) * 60;
    let post_buf = settings.catchup_post_buffer_min.max(0) * 60;

    // Program playback may start a little early. A clock seek must stay on the requested second.
    let raw_start = if exact_start || seek_offset_sec > 0 {
        program_start_ts + seek_offset_sec
    } else {
        program_start_ts - pre_buf
    };
    let effective_start = raw_start.min(now - 5);
    let raw_end = (program_end_ts + post_buf).min(now);
    let effective_end = raw_end.max(effective_start + 60);
    let duration_sec = (effective_end - effective_start).max(60);

    // 1. Xtream Codes native profile with tv_archive
    if profile.source_type == "xtream" && channel.tv_archive {
        let server = profile
            .server_url
            .as_deref()
            .ok_or("Xtream sunucu adresi eksik")?
            .trim_end_matches('/');
        let user = profile.username.as_deref().ok_or("Kullanıcı adı eksik")?;
        let pass = profile.password.as_deref().ok_or("Şifre eksik")?;
        let ext = if profile.stream_format == "m3u8" {
            "m3u8"
        } else {
            "ts"
        };

        let url = build_xtream_timeshift_url(
            server,
            user,
            pass,
            &channel.stream_id,
            ext,
            effective_start,
            duration_sec,
            profile.epg_offset_minutes,
        );

        return Ok(CatchupResolved {
            url,
            protocol: "xtream".to_string(),
            start_ts: effective_start,
            end_ts: effective_end,
            duration_sec,
            supports_seek: true,
        });
    }

    // 2. M3U Catch-up modes
    let mode = channel
        .catchup_type
        .as_deref()
        .unwrap_or("shift")
        .to_lowercase();

    let resolved_url = match mode.as_str() {
        "default" => {
            let tmpl = channel
                .catchup_source
                .as_deref()
                .filter(|s| !s.is_empty())
                .ok_or("Kanalda catchup-source şablonu bulunamadı")?;
            substitute_template(tmpl, effective_start, effective_end, now)
        }
        "append" => {
            let tmpl = channel
                .catchup_source
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("?utc={utc}&lutc={lutc}");
            let suffix = substitute_template(tmpl, effective_start, effective_end, now);
            join_url_suffix(&channel.stream_url, &suffix)
        }
        "flussonic" | "flussonic-hls" | "flussonic-ts" | "fs" => {
            build_flussonic_url(&channel.stream_url, effective_start, duration_sec, &mode)
        }
        "xc" => build_xc_from_live_url(
            &channel.stream_url,
            effective_start,
            duration_sec,
            profile.epg_offset_minutes,
        )?,
        "shift" | _ => {
            let suffix = format!("?utc={effective_start}&lutc={now}");
            join_url_suffix(&channel.stream_url, &suffix)
        }
    };

    Ok(CatchupResolved {
        url: resolved_url,
        protocol: mode,
        start_ts: effective_start,
        end_ts: effective_end,
        duration_sec,
        supports_seek: true,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn build_xtream_timeshift_url(
    server: &str,
    username: &str,
    password: &str,
    stream_id: &str,
    ext: &str,
    start_ts: i64,
    duration_sec: i64,
    offset_minutes: i64,
) -> String {
    let duration_min = ((duration_sec + 59) / 60).max(1);
    let adjusted_ts = start_ts + (offset_minutes * 60);
    let dt = DateTime::<Utc>::from_timestamp(adjusted_ts, 0)
        .unwrap_or_else(Utc::now);
    let formatted = format!(
        "{:04}-{:02}-{:02}:{:02}-{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute()
    );
    format!(
        "{server}/timeshift/{username}/{password}/{duration_min}/{formatted}/{stream_id}.{ext}"
    )
}

pub fn substitute_template(template: &str, start_ts: i64, end_ts: i64, now_ts: i64) -> String {
    let duration = (end_ts - start_ts).max(60);
    let duration_min = ((duration + 59) / 60).max(1);
    let offset = (now_ts - start_ts).max(0);
    let dt = DateTime::<Utc>::from_timestamp(start_ts, 0).unwrap_or_else(Utc::now);

    let y = format!("{:04}", dt.year());
    let m = format!("{:02}", dt.month());
    let d = format!("{:02}", dt.day());
    let h = format!("{:02}", dt.hour());
    let min = format!("{:02}", dt.minute());
    let s = format!("{:02}", dt.second());

    let replacements = [
        ("${start}", start_ts.to_string()),
        ("{start}", start_ts.to_string()),
        ("{utc}", start_ts.to_string()),
        ("${utc}", start_ts.to_string()),
        ("${end}", end_ts.to_string()),
        ("{end}", end_ts.to_string()),
        ("{utcend}", end_ts.to_string()),
        ("${timestamp}", now_ts.to_string()),
        ("{timestamp}", now_ts.to_string()),
        ("{lutc}", now_ts.to_string()),
        ("{now}", now_ts.to_string()),
        ("${duration}", duration.to_string()),
        ("{duration}", duration.to_string()),
        ("{duration:60}", duration_min.to_string()),
        ("${offset}", offset.to_string()),
        ("{offset}", offset.to_string()),
        ("${Y}", y.clone()),
        ("{Y}", y),
        ("${m}", m.clone()),
        ("{m}", m),
        ("${d}", d.clone()),
        ("{d}", d),
        ("${H}", h.clone()),
        ("{H}", h),
        ("${M}", min.clone()),
        ("{M}", min),
        ("${S}", s.clone()),
        ("{S}", s),
    ];

    let mut out = template.to_string();
    for (pat, val) in replacements {
        out = out.replace(pat, &val);
    }
    out
}

fn join_url_suffix(base: &str, suffix: &str) -> String {
    if suffix.starts_with('?') && base.contains('?') {
        format!("{base}&{}", &suffix[1..])
    } else if suffix.starts_with('&') && !base.contains('?') {
        format!("{base}?{}", &suffix[1..])
    } else {
        format!("{base}{suffix}")
    }
}

pub fn build_flussonic_url(live_url: &str, start_ts: i64, duration_sec: i64, mode: &str) -> String {
    if let Ok(mut parsed) = Url::parse(live_url) {
        let path = parsed.path().to_string();
        let new_path = if mode == "flussonic-ts" || path.ends_with("/mpegts") {
            if let Some(prefix) = path.strip_suffix("/mpegts") {
                format!("{prefix}/timeshift_abs-{start_ts}.ts")
            } else {
                format!("{}/timeshift_abs-{start_ts}.ts", path.trim_end_matches('/'))
            }
        } else if let Some(prefix) = path.strip_suffix("/index.m3u8") {
            format!("{prefix}/archive-{start_ts}-{duration_sec}.m3u8")
        } else if let Some(prefix) = path.strip_suffix("/mono.m3u8") {
            format!("{prefix}/archive-{start_ts}-{duration_sec}.m3u8")
        } else if let Some(prefix) = path.strip_suffix("/video.m3u8") {
            format!("{prefix}/archive-{start_ts}-{duration_sec}.m3u8")
        } else {
            format!(
                "{}/archive-{start_ts}-{duration_sec}.m3u8",
                path.trim_end_matches('/')
            )
        };
        parsed.set_path(&new_path);
        parsed.to_string()
    } else {
        format!("{live_url}?utc={start_ts}&lutc={}", start_ts + duration_sec)
    }
}

pub fn build_xc_from_live_url(
    live_url: &str,
    start_ts: i64,
    duration_sec: i64,
    offset_minutes: i64,
) -> Result<String, String> {
    let parsed = Url::parse(live_url).map_err(|_| "Geçersiz canlı yayın adresi (URL).".to_string())?;
    let origin = format!(
        "{}://{}{}",
        parsed.scheme(),
        parsed.host_str().unwrap_or_default(),
        parsed
            .port()
            .map(|p| format!(":{p}"))
            .unwrap_or_default()
    );
    let segments: Vec<&str> = parsed
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();

    // Matches /live/{user}/{pass}/{stream_id}.{ext} or /{user}/{pass}/{stream_id}.{ext}
    let (user, pass, file) = if segments.len() >= 4 && segments[0] == "live" {
        (segments[1], segments[2], segments[3])
    } else if segments.len() >= 3 {
        (segments[0], segments[1], segments[2])
    } else {
        return Err("XC catch-up URL formatı çözümlenemedi".to_string());
    };

    let (stream_id, ext) = file
        .rsplit_once('.')
        .unwrap_or((file, "ts"));

    Ok(build_xtream_timeshift_url(
        &origin,
        user,
        pass,
        stream_id,
        ext,
        start_ts,
        duration_sec,
        offset_minutes,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_profile(source_type: &str) -> Profile {
        Profile {
            id: "p1".into(),
            name: "Test".into(),
            source_type: source_type.into(),
            server_url: Some("http://tv.example.com:8080".into()),
            username: Some("demo".into()),
            password: Some("secret".into()),
            m3u_url: None,
            epg_url: None,
            user_agent: "FluxIPTV/1.0".into(),
            epg_offset_minutes: 0,
            stream_format: "ts".into(),
            account_info: None,
            last_synced_at: None,
            created_at: 0,
        }
    }

    fn mock_channel(catchup_type: Option<&str>, catchup_source: Option<&str>, url: &str) -> Channel {
        Channel {
            id: "c1".into(),
            profile_id: "p1".into(),
            stream_id: "4421".into(),
            name: "TRT 1".into(),
            category_id: "cat1".into(),
            logo: None,
            stream_url: url.into(),
            epg_channel_id: Some("trt1.tr".into()),
            tv_archive: true,
            tv_archive_duration: 7,
            catchup_type: catchup_type.map(String::from),
            catchup_source: catchup_source.map(String::from),
            catchup_days: 7,
            is_favorite: false,
            num: 1,
            current_program: None,
            next_program: None,
        }
    }

    #[test]
    fn builds_xtream_timeshift_url_correctly() {
        let url = build_xtream_timeshift_url(
            "http://tv.example.com:8080",
            "alice",
            "pass123",
            "9981",
            "ts",
            1735732800, // 2025-01-01 12:00:00 UTC
            3600,
            0,
        );
        assert_eq!(
            url,
            "http://tv.example.com:8080/timeshift/alice/pass123/60/2025-01-01:12-00/9981.ts"
        );
    }

    #[test]
    fn builds_flussonic_archive_url() {
        let hls = build_flussonic_url(
            "https://cdn.example.com/trt1/index.m3u8?token=abc",
            1735732800,
            3600,
            "flussonic",
        );
        assert_eq!(
            hls,
            "https://cdn.example.com/trt1/archive-1735732800-3600.m3u8?token=abc"
        );

        let ts = build_flussonic_url(
            "https://cdn.example.com/trt1/mpegts",
            1735732800,
            3600,
            "flussonic-ts",
        );
        assert_eq!(
            ts,
            "https://cdn.example.com/trt1/timeshift_abs-1735732800.ts"
        );
    }

    #[test]
    fn builds_xc_catchup_from_m3u_url() {
        let url = build_xc_from_live_url(
            "http://iptv.host:8080/live/user1/pass1/5512.ts",
            1735732800,
            1800,
            0,
        )
        .unwrap();
        assert_eq!(
            url,
            "http://iptv.host:8080/timeshift/user1/pass1/30/2025-01-01:12-00/5512.ts"
        );
    }

    #[test]
    fn resolves_append_and_default_templates() {
        let mut settings = AppSettings::default();
        settings.catchup_pre_buffer_min = 0;
        settings.catchup_post_buffer_min = 0;

        let profile = mock_profile("m3u_url");
        let ch = mock_channel(
            Some("append"),
            Some("?utc=${start}&duration=${duration}"),
            "https://live.example.com/ch1.m3u8?token=xyz",
        );

        let res = resolve_catchup_url(&profile, &ch, &settings, 1735732800, 1735736400, 0, false).unwrap();
        assert_eq!(
            res.url,
            "https://live.example.com/ch1.m3u8?token=xyz&utc=1735732800&duration=3600"
        );
    }

    #[test]
    fn exact_clock_seek_skips_pre_buffer() {
        let mut settings = AppSettings::default();
        settings.catchup_pre_buffer_min = 1;
        let profile = mock_profile("xtream");
        let ch = mock_channel(None, None, "http://tv.example.com:8080/live/demo/secret/4421.ts");
        let start = 1735732800;
        let end = 1735736400;

        let buffered = resolve_catchup_url(&profile, &ch, &settings, start, end, 0, false).unwrap();
        let exact = resolve_catchup_url(&profile, &ch, &settings, start, end, 0, true).unwrap();

        assert_eq!(buffered.start_ts, start - 60);
        assert_eq!(exact.start_ts, start);
    }
}
