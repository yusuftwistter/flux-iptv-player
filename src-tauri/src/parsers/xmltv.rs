use crate::models::EpgProgram;
use chrono::{DateTime, FixedOffset, NaiveDateTime, TimeZone, Utc};
use flate2::read::GzDecoder;
use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::{BufReader, Read};
use uuid::Uuid;

/// Parse XMLTV timestamp formats like:
/// - `20260501143000 +0300`
/// - `20260501143000 +0000`
/// - `20260501143000`
/// - `202605011430 +0300`
pub fn parse_xmltv_timestamp(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.len() < 12 {
        return None;
    }

    let mut parts = trimmed.split_whitespace();
    let dt_str = parts.next()?;
    let tz_str = parts.next();

    let padded = if dt_str.len() == 12 {
        format!("{dt_str}00")
    } else if dt_str.len() >= 14 {
        dt_str[..14].to_string()
    } else {
        return None;
    };

    let naive = NaiveDateTime::parse_from_str(&padded, "%Y%m%d%H%M%S").ok()?;

    if let Some(tz) = tz_str {
        if tz == "Z" || tz == "UTC" {
            return Some(Utc.from_utc_datetime(&naive).timestamp());
        }
        if tz.len() == 5 && (tz.starts_with('+') || tz.starts_with('-')) {
            let sign = if tz.starts_with('-') { -1 } else { 1 };
            let hours: i32 = tz[1..3].parse().ok()?;
            let mins: i32 = tz[3..5].parse().ok()?;
            let offset_secs = sign * (hours * 3600 + mins * 60);
            let offset = FixedOffset::east_opt(offset_secs)?;
            let dt: DateTime<FixedOffset> = offset.from_local_datetime(&naive).single()?;
            return Some(dt.timestamp());
        }
    }

    Some(Utc.from_utc_datetime(&naive).timestamp())
}

pub fn parse_xmltv_bytes(
    profile_id: &str,
    bytes: &[u8],
    offset_minutes: i64,
) -> Result<Vec<EpgProgram>, String> {
    // Detect gzip magic bytes (0x1f 0x8b) automatically
    let decoded: Vec<u8> = if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        let mut decoder = GzDecoder::new(bytes);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|_| "Sıkıştırılmış EPG (.xml.gz) dosyası açılamadı.".to_string())?;
        out
    } else {
        bytes.to_vec()
    };

    let mut reader = Reader::from_reader(BufReader::new(decoded.as_slice()));
    reader.config_mut().trim_text(true);

    let now = Utc::now().timestamp();
    // Keep 8 days in the past (for catch-up) and 4 days into the future
    let min_keep_ts = now - 8 * 86400;
    let max_keep_ts = now + 4 * 86400;
    let offset_secs = offset_minutes * 60;

    let mut buf = Vec::with_capacity(4096);
    let mut programs = Vec::new();

    let mut current: Option<EpgProgram> = None;
    let mut in_title = false;
    let mut in_desc = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = e.name();
                match tag.as_ref() {
                    b"programme" => {
                        let mut channel_id = String::new();
                        let mut start_ts: Option<i64> = None;
                        let mut end_ts: Option<i64> = None;

                        for attr in e.attributes().flatten() {
                            match attr.key.as_ref() {
                                b"channel" => {
                                    channel_id =
                                        String::from_utf8_lossy(attr.value.as_ref()).to_string();
                                }
                                b"start" => {
                                    let val = String::from_utf8_lossy(attr.value.as_ref());
                                    start_ts = parse_xmltv_timestamp(&val);
                                }
                                b"stop" => {
                                    let val = String::from_utf8_lossy(attr.value.as_ref());
                                    end_ts = parse_xmltv_timestamp(&val);
                                }
                                _ => {}
                            }
                        }

                        if let (Some(st), Some(et)) = (start_ts, end_ts) {
                            let st_adj = st + offset_secs;
                            let et_adj = et + offset_secs;
                            if !channel_id.is_empty()
                                && et_adj >= min_keep_ts
                                && st_adj <= max_keep_ts
                            {
                                current = Some(EpgProgram {
                                    id: Uuid::new_v4().to_string(),
                                    profile_id: profile_id.to_string(),
                                    channel_epg_id: channel_id,
                                    stream_id: None,
                                    title: String::new(),
                                    description: None,
                                    start_ts: st_adj,
                                    end_ts: et_adj,
                                    has_archive: st_adj < now,
                                    lang: None,
                                });
                            }
                        }
                    }
                    b"title" if current.is_some() => {
                        in_title = true;
                        if let Some(ref mut p) = current {
                            for attr in e.attributes().flatten() {
                                if attr.key.as_ref() == b"lang" {
                                    p.lang = Some(
                                        String::from_utf8_lossy(attr.value.as_ref()).to_string(),
                                    );
                                }
                            }
                        }
                    }
                    b"desc" if current.is_some() => {
                        in_desc = true;
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(e)) => {
                if let Some(ref mut p) = current {
                    if in_title && p.title.is_empty() {
                        if let Ok(t) = e.unescape() {
                            p.title = t.into_owned();
                        }
                    } else if in_desc && p.description.is_none() {
                        if let Ok(d) = e.unescape() {
                            let owned = d.into_owned();
                            if !owned.is_empty() {
                                p.description = Some(owned);
                            }
                        }
                    }
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"title" => in_title = false,
                b"desc" => in_desc = false,
                b"programme" => {
                    if let Some(p) = current.take() {
                        if !p.title.is_empty() {
                            programs.push(p);
                        }
                    }
                    in_title = false;
                    in_desc = false;
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => {
                return Err("EPG (XMLTV) dosyası okunamadı veya geçersiz biçimde.".to_string())
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(programs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_xmltv_timestamps_with_timezones() {
        let ts1 = parse_xmltv_timestamp("20260501120000 +0300").unwrap();
        let ts2 = parse_xmltv_timestamp("20260501090000 +0000").unwrap();
        assert_eq!(ts1, ts2);
    }
}
