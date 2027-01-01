use crate::models::{Category, Channel, VodItem};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug)]
pub struct ParsedM3u {
    pub detected_epg_url: Option<String>,
    pub categories: Vec<Category>,
    pub channels: Vec<Channel>,
    pub vods: Vec<VodItem>,
}

/// Extract attribute value like `key="value"` or `key=value` from an #EXTINF or #EXTM3U header line.
fn extract_attr(line: &str, key: &str) -> Option<String> {
    let lower = line.to_lowercase();
    let needle_eq = format!("{key}=");
    let mut start_search = 0;

    while let Some(rel_idx) = lower[start_search..].find(&needle_eq) {
        let idx = start_search + rel_idx;
        // Make sure it's bounded on the left by whitespace, comma, or start of string
        if idx > 0 {
            let prev = lower.as_bytes()[idx - 1];
            if !prev.is_ascii_whitespace() && prev != b',' && prev != b':' {
                start_search = idx + needle_eq.len();
                continue;
            }
        }
        let val_start = idx + needle_eq.len();
        let rest = &line[val_start..];
        if let Some(stripped) = rest.strip_prefix('"') {
            if let Some(end_quote) = stripped.find('"') {
                return Some(stripped[..end_quote].trim().to_string());
            }
        } else {
            let end = rest
                .find(|c: char| c.is_whitespace() || c == ',')
                .unwrap_or(rest.len());
            let v = rest[..end].trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
        return None;
    }
    None
}

/// Extract display name after the last comma outside of quotes in an #EXTINF line.
fn extract_extinf_name(line: &str) -> String {
    let mut in_quotes = false;
    let mut last_comma = None;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => last_comma = Some(i),
            _ => {}
        }
    }
    if let Some(idx) = last_comma {
        line[idx + 1..].trim().to_string()
    } else {
        String::new()
    }
}

fn is_vod_entry(url: &str, group: &str) -> bool {
    let lower_url = url.to_lowercase();
    let lower_group = group.to_lowercase();
    let has_vod_ext = [".mp4", ".mkv", ".avi", ".mov", ".m4v", ".webm"]
        .iter()
        .any(|ext| lower_url.ends_with(ext) || lower_url.contains(&format!("{ext}?")));
    let has_vod_path = lower_url.contains("/movie/") || lower_url.contains("/vod/");
    let has_vod_group = lower_group.contains("vod")
        || lower_group.contains("movie")
        || lower_group.contains("film")
        || lower_group.contains("sinema");
    has_vod_ext || has_vod_path || (has_vod_group && !lower_url.ends_with(".ts"))
}

pub fn parse_m3u(profile_id: &str, content: &str) -> ParsedM3u {
    let mut detected_epg_url: Option<String> = None;
    let mut channels: Vec<Channel> = Vec::new();
    let mut vods: Vec<VodItem> = Vec::new();

    let mut live_cats: HashMap<String, String> = HashMap::new();
    let mut vod_cats: HashMap<String, String> = HashMap::new();
    let mut live_cat_order: Vec<String> = Vec::new();
    let mut vod_cat_order: Vec<String> = Vec::new();
    let mut seen_urls: HashSet<String> = HashSet::new();

    let mut pending_extinf: Option<String> = None;
    let mut pending_group_override: Option<String> = None;
    let mut channel_num: i64 = 0;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if line.starts_with("#EXTM3U") {
            detected_epg_url = extract_attr(line, "url-tvg")
                .or_else(|| extract_attr(line, "x-tvg-url"))
                .or_else(|| extract_attr(line, "tvg-url"));
            continue;
        }

        if line.starts_with("#EXTINF:") {
            pending_extinf = Some(line.to_string());
            continue;
        }

        if let Some(grp) = line.strip_prefix("#EXTGRP:") {
            pending_group_override = Some(grp.trim().to_string());
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        // Stream URL line
        let stream_url = line.to_string();
        if seen_urls.contains(&stream_url) {
            pending_extinf = None;
            pending_group_override = None;
            continue;
        }
        seen_urls.insert(stream_url.clone());

        let extinf = pending_extinf.take().unwrap_or_default();
        let group_override = pending_group_override.take();

        let tvg_id = extract_attr(&extinf, "tvg-id").filter(|s| !s.is_empty());
        let tvg_name = extract_attr(&extinf, "tvg-name").filter(|s| !s.is_empty());
        let tvg_logo = extract_attr(&extinf, "tvg-logo").filter(|s| !s.is_empty());
        let group_title = extract_attr(&extinf, "group-title")
            .or(group_override)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Genel".to_string());

        let display_name = {
            let extracted = extract_extinf_name(&extinf);
            if !extracted.is_empty() {
                extracted
            } else {
                tvg_name.unwrap_or_else(|| format!("Kanal {}", channel_num + 1))
            }
        };

        // Catch-up / Archive tags (all standard IPTV conventions)
        let catchup_type = extract_attr(&extinf, "catchup")
            .or_else(|| extract_attr(&extinf, "catchup-type"))
            .map(|s| s.to_lowercase());
        let catchup_source = extract_attr(&extinf, "catchup-source");
        let catchup_days: i64 = extract_attr(&extinf, "catchup-days")
            .or_else(|| extract_attr(&extinf, "tvg-rec"))
            .or_else(|| extract_attr(&extinf, "timeshift"))
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);

        let has_catchup = catchup_days > 0
            || catchup_type.is_some()
            || catchup_source.is_some();

        let effective_catchup_type = if has_catchup {
            catchup_type.or_else(|| {
                if catchup_source.is_some() {
                    Some("default".to_string())
                } else {
                    Some("shift".to_string())
                }
            })
        } else {
            None
        };

        let effective_days = if has_catchup && catchup_days <= 0 {
            7
        } else {
            catchup_days
        };

        if is_vod_entry(&stream_url, &group_title) && !has_catchup {
            let cat_id = vod_cats
                .entry(group_title.clone())
                .or_insert_with(|| {
                    vod_cat_order.push(group_title.clone());
                    format!("vod_cat_{}", vod_cat_order.len())
                })
                .clone();

            let ext = stream_url
                .split('?')
                .next()
                .and_then(|p| p.rsplit('.').next())
                .filter(|e| e.len() <= 5)
                .map(|e| e.to_lowercase());

            let sid = format!("m3u_vod_{}", vods.len() + 1);
            vods.push(VodItem {
                id: Uuid::new_v4().to_string(),
                profile_id: profile_id.to_string(),
                stream_id: sid,
                name: display_name,
                category_id: cat_id,
                poster: tvg_logo,
                stream_url,
                container_ext: ext,
                rating: None,
                year: None,
                plot: None,
                cast: None,
                director: None,
                genre: Some(group_title),
                duration: None,
                added_at: None,
                is_favorite: false,
                is_watched: false,
                progress_sec: None,
                duration_sec: None,
            });
        } else {
            channel_num += 1;
            let cat_id = live_cats
                .entry(group_title.clone())
                .or_insert_with(|| {
                    live_cat_order.push(group_title.clone());
                    format!("live_cat_{}", live_cat_order.len())
                })
                .clone();

            let ch_num = extract_attr(&extinf, "tvg-chno")
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(channel_num);

            channels.push(Channel {
                id: Uuid::new_v4().to_string(),
                profile_id: profile_id.to_string(),
                stream_id: format!("m3u_ch_{channel_num}"),
                name: display_name,
                category_id: cat_id,
                logo: tvg_logo,
                stream_url,
                epg_channel_id: tvg_id,
                tv_archive: has_catchup,
                tv_archive_duration: effective_days,
                catchup_type: effective_catchup_type,
                catchup_source,
                catchup_days: effective_days,
                is_favorite: false,
                num: ch_num,
                current_program: None,
                next_program: None,
            });
        }
    }

    let mut categories = Vec::new();
    for (idx, name) in live_cat_order.iter().enumerate() {
        let cat_id = live_cats.get(name).cloned().unwrap_or_default();
        categories.push(Category {
            id: Uuid::new_v4().to_string(),
            profile_id: profile_id.to_string(),
            category_id: cat_id,
            name: name.clone(),
            kind: "live".to_string(),
            sort_order: idx as i64,
            item_count: 0,
        });
    }
    for (idx, name) in vod_cat_order.iter().enumerate() {
        let cat_id = vod_cats.get(name).cloned().unwrap_or_default();
        categories.push(Category {
            id: Uuid::new_v4().to_string(),
            profile_id: profile_id.to_string(),
            category_id: cat_id,
            name: name.clone(),
            kind: "vod".to_string(),
            sort_order: idx as i64,
            item_count: 0,
        });
    }

    ParsedM3u {
        detected_epg_url,
        categories,
        channels,
        vods,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_m3u_with_catchup_and_vod() {
        let sample = r#"#EXTM3U url-tvg="https://epg.example.com/guide.xml.gz"
#EXTINF:-1 tvg-id="trt1.tr" tvg-logo="https://img.example.com/trt1.png" group-title="Ulusal" catchup="flussonic" catchup-days="7",TRT 1 HD
https://stream.example.com/trt1/index.m3u8
#EXTINF:-1 tvg-id="ntv.tr" group-title="Haber" catchup="append" catchup-source="?utc=${start}&lutc=${timestamp}" tvg-rec="3",NTV HD
https://stream.example.com/ntv/live.ts
#EXTINF:-1 tvg-logo="https://img.example.com/m.jpg" group-title="Filmler 2026",Inception (2010)
https://cdn.example.com/movie/12345.mp4
"#;

        let parsed = parse_m3u("prof-1", sample);
        assert_eq!(
            parsed.detected_epg_url.as_deref(),
            Some("https://epg.example.com/guide.xml.gz")
        );
        assert_eq!(parsed.channels.len(), 2);
        assert_eq!(parsed.vods.len(), 1);

        let trt = &parsed.channels[0];
        assert_eq!(trt.name, "TRT 1 HD");
        assert!(trt.tv_archive);
        assert_eq!(trt.catchup_type.as_deref(), Some("flussonic"));
        assert_eq!(trt.catchup_days, 7);

        let ntv = &parsed.channels[1];
        assert!(ntv.tv_archive);
        assert_eq!(ntv.catchup_type.as_deref(), Some("append"));
        assert_eq!(ntv.catchup_days, 3);
        assert_eq!(
            ntv.catchup_source.as_deref(),
            Some("?utc=${start}&lutc=${timestamp}")
        );
    }
}
