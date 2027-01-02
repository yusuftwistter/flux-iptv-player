use crate::models::{
    Category, Channel, EpgProgram, Episode, Profile, Season, SeriesDetail, SeriesItem, VodDetail,
    VodItem, XtreamAccountInfo,
};
use base64::Engine;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT};
use reqwest::Client;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::time::Duration;
use url::form_urlencoded;
use uuid::Uuid;

pub struct XtreamClient {
    http: Client,
    fast_http: Client,
    pub server: String,
    username: String,
    password: String,
    stream_format: String,
}

fn json_str(v: &Value, key: &str) -> Option<String> {
    match v.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn json_i64(v: &Value, key: &str) -> i64 {
    match v.get(key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        Some(Value::Bool(b)) => {
            if *b {
                1
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn decode_maybe_base64(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(trimmed) {
        if let Ok(s) = String::from_utf8(bytes) {
            if !s.chars().any(|c| c == '\0') {
                return s;
            }
        }
    }
    trimmed.to_string()
}

pub fn describe_http_status(code: u16) -> String {
    match code {
        400 => "Geçersiz istek (HTTP 400). Sunucu adresini ve bilgileri kontrol edin.".to_string(),
        401 => "Yetkilendirme başarısız (HTTP 401). Kullanıcı adı veya şifre hatalı.".to_string(),
        403 => "Sunucu erişimi reddetti (HTTP 403). Farklı bir User-Agent deneyin veya hesabınızı kontrol edin.".to_string(),
        404 => "IPTV API adresi bulunamadı (HTTP 404). Sunucu URL ve port numarasını kontrol edin.".to_string(),
        408 => "Sunucu yanıt verme süresini aştı (HTTP 408).".to_string(),
        429 => "Çok fazla istek gönderildi (HTTP 429). Lütfen birkaç saniye bekleyip tekrar deneyin.".to_string(),
        500 => "IPTV sunucusunda iç hata oluştu (HTTP 500).".to_string(),
        502 => "IPTV sunucusu geçici olarak ulaşılamıyor (HTTP 502).".to_string(),
        503 => "IPTV sunucusu şu an yoğun veya bakımda (HTTP 503).".to_string(),
        504 => "IPTV sunucusu zaman aşımına uğradı (HTTP 504).".to_string(),
        _ => format!("Sunucu beklenmeyen bir hata döndürdü (HTTP {code})."),
    }
}

pub fn describe_reqwest_error(e: &reqwest::Error) -> String {
    let mut raw_parts: Vec<String> = vec![e.to_string()];
    let mut cur: Option<&dyn Error> = e.source();
    while let Some(src) = cur {
        raw_parts.push(src.to_string());
        cur = src.source();
    }
    let joined_lower = raw_parts.join(" ").to_lowercase();

    if e.is_timeout() || joined_lower.contains("timed out") || joined_lower.contains("timeout") {
        return "Sunucu zaman aşımına uğradı. İnternet bağlantınızı veya sunucu adresini kontrol edin.".to_string();
    }
    if joined_lower.contains("dns")
        || joined_lower.contains("lookup")
        || joined_lower.contains("no such host")
        || joined_lower.contains("failed to resolve")
        || joined_lower.contains("bilinen böyle bir ana bilgisayar yok")
        || joined_lower.contains("11001")
    {
        return "Sunucu alan adı (DNS) çözümlenemedi. Adresi doğru yazdığınızdan emin olun; alan adı ISP tarafından engellenmiş olabilir (DNS/VPN kontrolü yapın).".to_string();
    }
    if joined_lower.contains("refused")
        || joined_lower.contains("reddetti")
        || joined_lower.contains("10061")
    {
        return "Sunucu bağlantıyı reddetti. Port numarasını (ör. 80, 8000, 8080) ve http/https bilgisini kontrol edin.".to_string();
    }
    if joined_lower.contains("reset")
        || joined_lower.contains("closed")
        || joined_lower.contains("eof")
        || joined_lower.contains("sıfırlandı")
        || joined_lower.contains("10054")
    {
        return "Sunucu bağlantıyı aniden kapattı. Farklı bir User-Agent seçin veya VPN / internet kısıtlamasını kontrol edin.".to_string();
    }
    if joined_lower.contains("certificate")
        || joined_lower.contains("tls")
        || joined_lower.contains("ssl")
        || joined_lower.contains("handshake")
    {
        return "Güvenli bağlantı (SSL/TLS) kurulamadı. Sunucu adresini http:// olarak deneyin.".to_string();
    }
    if joined_lower.contains("redirect") {
        return "Sunucu çok fazla yönlendirme yaptı. Güncel sunucu adresini kontrol edin.".to_string();
    }
    if joined_lower.contains("unreachable")
        || joined_lower.contains("network")
        || joined_lower.contains("10051")
        || joined_lower.contains("10065")
    {
        return "Ağa veya IPTV sunucusuna ulaşılamıyor. İnternet bağlantınızı ve güvenlik duvarını kontrol edin.".to_string();
    }
    if e.is_builder() || joined_lower.contains("invalid url") || joined_lower.contains("relative url") {
        return "Sunucu adresi (URL) geçersiz biçimde. Örnek: http://sunucu.com:8080".to_string();
    }

    "Sunucuya bağlanılamadı. Sunucu adresi, port numarası veya internet/DNS engeli kontrol edilmelidir.".to_string()
}

pub fn normalize_server_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    }
}

impl XtreamClient {
    pub fn from_profile(profile: &Profile) -> Result<Self, String> {
        let raw_server = profile
            .server_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Xtream sunucu URL eksik")?;
        let server = normalize_server_url(raw_server);

        let username = profile
            .username
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Xtream kullanıcı adı eksik")?
            .trim()
            .to_string();
        let password = profile
            .password
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or("Xtream şifre eksik")?
            .trim()
            .to_string();

        let ua = crate::stream_bridge::resolve_effective_user_agent(Some(&profile.user_agent));

        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("*/*"));

        let http = Client::builder()
            .user_agent(&ua)
            .default_headers(headers.clone())
            .http1_only()
            .redirect(reqwest::redirect::Policy::limited(10))
            .timeout(Duration::from_secs(120))
            .connect_timeout(Duration::from_secs(20))
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|_| "HTTP istemcisi başlatılamadı. Sunucu adresi veya User-Agent ayarını kontrol edin.".to_string())?;

        // Fast probe client (5s connect timeout) used during smart port/protocol fallback
        let fast_http = Client::builder()
            .user_agent(&ua)
            .default_headers(headers)
            .http1_only()
            .redirect(reqwest::redirect::Policy::limited(10))
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(5))
            .danger_accept_invalid_certs(true)
            .build()
            .map_err(|_| "HTTP istemcisi başlatılamadı.".to_string())?;

        Ok(Self {
            http,
            fast_http,
            server,
            username,
            password,
            stream_format: if profile.stream_format == "m3u8" {
                "m3u8".to_string()
            } else {
                "ts".to_string()
            },
        })
    }

    fn candidate_servers(&self) -> Vec<String> {
        let mut candidates = vec![self.server.clone()];
        if let Ok(parsed) = url::Url::parse(&self.server) {
            if let Some(host) = parsed.host_str() {
                let fallbacks = [
                    format!("http://{host}"),
                    format!("http://{host}:8080"),
                    format!("https://{host}"),
                    format!("http://{host}:8000"),
                    format!("http://{host}:2082"),
                    format!("http://{host}:8880"),
                ];
                for fb in fallbacks {
                    if !candidates.contains(&fb) {
                        candidates.push(fb);
                    }
                }
            }
        }
        candidates
    }

    fn api_url_for(&self, base: &str, action: Option<&str>) -> String {
        let mut qs = form_urlencoded::Serializer::new(String::new());
        qs.append_pair("username", &self.username);
        qs.append_pair("password", &self.password);
        if let Some(act) = action {
            qs.append_pair("action", act);
        }
        format!("{base}/player_api.php?{}", qs.finish())
    }

    fn api_url(&self, action: Option<&str>) -> String {
        self.api_url_for(&self.server, action)
    }

    pub fn xmltv_url(&self) -> String {
        let mut qs = form_urlencoded::Serializer::new(String::new());
        qs.append_pair("username", &self.username);
        qs.append_pair("password", &self.password);
        format!("{}/xmltv.php?{}", self.server, qs.finish())
    }

    async fn get_json(&self, url: &str) -> Result<Value, String> {
        let mut last_err = String::new();
        for attempt in 0..2 {
            match self.http.get(url).send().await {
                Ok(resp) => {
                    let status = resp.status();
                    if !status.is_success() {
                        return Err(describe_http_status(status.as_u16()));
                    }
                    let text = resp
                        .text()
                        .await
                        .map_err(|e| format!("Sunucu yanıtı okunamadı: {}", describe_reqwest_error(&e)))?;
                    let clean = text.trim_start_matches('\u{feff}').trim();
                    if clean.is_empty() || clean == "null" || clean == "false" {
                        return Ok(Value::Array(vec![]));
                    }
                    return serde_json::from_str::<Value>(clean).map_err(|_| {
                        "Sunucu geçerli bir IPTV (JSON) yanıtı döndürmedi. Sunucu adresini, portunu ve hesap bilgilerinizi kontrol edin.".to_string()
                    });
                }
                Err(e) => {
                    last_err = describe_reqwest_error(&e);
                    if attempt == 0 {
                        tokio::time::sleep(Duration::from_millis(700)).await;
                    }
                }
            }
        }
        Err(format!("Bağlantı hatası: {last_err}"))
    }

    async fn probe_auth_on(&self, base: &str) -> Result<XtreamAccountInfo, String> {
        let url = self.api_url_for(base, None);
        let resp = self
            .fast_http
            .get(&url)
            .send()
            .await
            .map_err(|e| describe_reqwest_error(&e))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(describe_http_status(status.as_u16()));
        }
        let text = resp
            .text()
            .await
            .map_err(|e| format!("Sunucu yanıtı okunamadı: {}", describe_reqwest_error(&e)))?;
        let clean = text.trim_start_matches('\u{feff}').trim();
        let val = serde_json::from_str::<Value>(clean).map_err(|_| {
            "Sunucu geçerli bir IPTV (JSON) yanıtı döndürmedi.".to_string()
        })?;
        let user_info = val
            .get("user_info")
            .ok_or("Geçersiz Xtream yanıtı (user_info alanı yok).")?;
        let auth = json_i64(user_info, "auth");
        if auth == 0 {
            return Err("Xtream kimlik doğrulama başarısız (kullanıcı adı veya şifre hatalı).".into());
        }
        let server_info = val.get("server_info");
        let server_utc_offset_sec = server_info.and_then(|s| {
            let ts_now = json_i64(s, "timestamp_now");
            let time_now = json_str(s, "time_now")?;
            if ts_now <= 0 {
                return None;
            }
            let naive =
                chrono::NaiveDateTime::parse_from_str(time_now.trim(), "%Y-%m-%d %H:%M:%S").ok()?;
            let diff = naive.and_utc().timestamp() - ts_now;
            let rounded = ((diff + if diff >= 0 { 450 } else { -450 }) / 900) * 900;
            (-12 * 3600..=14 * 3600).contains(&rounded).then_some(rounded)
        });
        Ok(XtreamAccountInfo {
            status: json_str(user_info, "status").unwrap_or_else(|| "Active".into()),
            exp_date: json_str(user_info, "exp_date"),
            is_trial: json_str(user_info, "is_trial"),
            active_cons: json_str(user_info, "active_cons"),
            max_connections: json_str(user_info, "max_connections"),
            server_timezone: server_info.and_then(|s| json_str(s, "timezone")),
            server_utc_offset_sec,
        })
    }

    /// Authenticates against the configured server URL. If the configured port times out
    /// (for example `:8000` behind Cloudflare), automatically probes standard IPTV ports
    /// (`80`, `8080`, `https`, `8000`, `2082`, `8880`) and switches to the working base URL.
    pub async fn authenticate(&mut self) -> Result<XtreamAccountInfo, String> {
        let candidates = self.candidate_servers();
        let mut first_error: Option<String> = None;

        for candidate in candidates {
            match self.probe_auth_on(&candidate).await {
                Ok(info) => {
                    self.server = candidate;
                    return Ok(info);
                }
                Err(err) => {
                    // If server explicitly replied that username/password is wrong, stop immediately
                    if err.contains("kullanıcı adı veya şifre hatalı") {
                        return Err(err);
                    }
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }

        Err(format!(
            "Bağlantı hatası: {}",
            first_error.unwrap_or_else(|| "Sunucuya ulaşılamadı.".to_string())
        ))
    }

    pub async fn fetch_categories(
        &self,
        profile_id: &str,
        action: &str,
        kind: &str,
    ) -> Result<Vec<Category>, String> {
        let val = self.get_json(&self.api_url(Some(action))).await?;
        let arr = match val.as_array() {
            Some(a) => a,
            None => return Ok(vec![]),
        };
        let mut out = Vec::with_capacity(arr.len());
        for (idx, item) in arr.iter().enumerate() {
            let cid = json_str(item, "category_id").unwrap_or_else(|| idx.to_string());
            let name = json_str(item, "category_name").unwrap_or_else(|| "Diğer".into());
            out.push(Category {
                id: Uuid::new_v4().to_string(),
                profile_id: profile_id.to_string(),
                category_id: cid,
                name,
                kind: kind.to_string(),
                sort_order: idx as i64,
                item_count: 0,
            });
        }
        Ok(out)
    }

    pub async fn fetch_live_streams(&self, profile_id: &str) -> Result<Vec<Channel>, String> {
        let val = self
            .get_json(&self.api_url(Some("get_live_streams")))
            .await?;
        let arr = match val.as_array() {
            Some(a) => a,
            None => return Ok(vec![]),
        };
        let mut out = Vec::with_capacity(arr.len());
        for (idx, item) in arr.iter().enumerate() {
            let stream_id = match json_str(item, "stream_id") {
                Some(s) => s,
                None => continue,
            };
            let name = json_str(item, "name").unwrap_or_else(|| format!("Kanal {}", idx + 1));
            let cat_id = json_str(item, "category_id").unwrap_or_else(|| "0".into());
            let logo = json_str(item, "stream_icon");
            let epg_id = json_str(item, "epg_channel_id");
            let tv_archive_duration = json_i64(item, "tv_archive_duration");
            let tv_archive = json_i64(item, "tv_archive") >= 1 || tv_archive_duration > 0;
            let num = json_i64(item, "num");
            let stream_url = format!(
                "{}/live/{}/{}/{}.{}",
                self.server, self.username, self.password, stream_id, self.stream_format
            );

            out.push(Channel {
                id: Uuid::new_v4().to_string(),
                profile_id: profile_id.to_string(),
                stream_id,
                name,
                category_id: cat_id,
                logo,
                stream_url,
                epg_channel_id: epg_id,
                tv_archive,
                tv_archive_duration,
                catchup_type: if tv_archive {
                    Some("xtream".to_string())
                } else {
                    None
                },
                catchup_source: None,
                catchup_days: if tv_archive {
                    tv_archive_duration.max(1)
                } else {
                    0
                },
                is_favorite: false,
                num: if num > 0 { num } else { (idx + 1) as i64 },
                current_program: None,
                next_program: None,
            });
        }
        Ok(out)
    }

    pub async fn fetch_vod_streams(&self, profile_id: &str) -> Result<Vec<VodItem>, String> {
        let val = self
            .get_json(&self.api_url(Some("get_vod_streams")))
            .await?;
        let arr = match val.as_array() {
            Some(a) => a,
            None => return Ok(vec![]),
        };
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let stream_id = match json_str(item, "stream_id") {
                Some(s) => s,
                None => continue,
            };
            let ext = json_str(item, "container_extension").unwrap_or_else(|| "mp4".into());
            let stream_url = format!(
                "{}/movie/{}/{}/{}.{}",
                self.server, self.username, self.password, stream_id, ext
            );
            out.push(VodItem {
                id: Uuid::new_v4().to_string(),
                profile_id: profile_id.to_string(),
                stream_id,
                name: json_str(item, "name").unwrap_or_else(|| "İsimsiz Film".into()),
                category_id: json_str(item, "category_id").unwrap_or_else(|| "0".into()),
                poster: json_str(item, "stream_icon"),
                stream_url,
                container_ext: Some(ext),
                rating: json_str(item, "rating"),
                year: json_str(item, "year"),
                plot: json_str(item, "plot"),
                cast: json_str(item, "cast"),
                director: json_str(item, "director"),
                genre: json_str(item, "genre"),
                duration: json_str(item, "duration"),
                added_at: json_str(item, "added"),
                is_favorite: false,
                is_watched: false,
                progress_sec: None,
                duration_sec: None,
            });
        }
        Ok(out)
    }

    pub async fn fetch_series(&self, profile_id: &str) -> Result<Vec<SeriesItem>, String> {
        let val = self.get_json(&self.api_url(Some("get_series"))).await?;
        let arr = match val.as_array() {
            Some(a) => a,
            None => return Ok(vec![]),
        };
        let mut out = Vec::with_capacity(arr.len());
        for item in arr {
            let series_id = match json_str(item, "series_id") {
                Some(s) => s,
                None => continue,
            };
            out.push(SeriesItem {
                id: Uuid::new_v4().to_string(),
                profile_id: profile_id.to_string(),
                series_id,
                name: json_str(item, "name").unwrap_or_else(|| "İsimsiz Dizi".into()),
                category_id: json_str(item, "category_id").unwrap_or_else(|| "0".into()),
                poster: json_str(item, "cover"),
                rating: json_str(item, "rating"),
                year: json_str(item, "releaseDate").or_else(|| json_str(item, "year")),
                plot: json_str(item, "plot"),
                cast: json_str(item, "cast"),
                director: json_str(item, "director"),
                genre: json_str(item, "genre"),
                last_modified: json_str(item, "last_modified"),
                is_favorite: false,
                progress_sec: None,
                duration_sec: None,
                continue_label: None,
            });
        }
        Ok(out)
    }

    pub async fn fetch_vod_detail(&self, vod: VodItem) -> Result<VodDetail, String> {
        let url = format!(
            "{}&vod_id={}",
            self.api_url(Some("get_vod_info")),
            vod.stream_id
        );
        let val = self.get_json(&url).await?;
        let mut updated = vod;
        let mut backdrop = None;
        let mut youtube_trailer = None;

        if let Some(info) = val.get("info") {
            if let Some(plot) = json_str(info, "plot").or_else(|| json_str(info, "description")) {
                updated.plot = Some(plot);
            }
            if let Some(cast) = json_str(info, "cast").or_else(|| json_str(info, "actors")) {
                updated.cast = Some(cast);
            }
            if let Some(dir) = json_str(info, "director") {
                updated.director = Some(dir);
            }
            if let Some(genre) = json_str(info, "genre") {
                updated.genre = Some(genre);
            }
            if let Some(dur) = json_str(info, "duration") {
                updated.duration = Some(dur);
            }
            if let Some(rating) = json_str(info, "rating") {
                updated.rating = Some(rating);
            }
            if let Some(year) = json_str(info, "releasedate")
                .or_else(|| json_str(info, "release_date"))
                .or_else(|| json_str(info, "year"))
            {
                updated.year = Some(year.chars().take(4).collect());
            }
            if let Some(img) = json_str(info, "movie_image").or_else(|| json_str(info, "cover_big"))
            {
                if updated.poster.is_none() {
                    updated.poster = Some(img);
                }
            }
            if let Some(bds) = info.get("backdrop_path").and_then(|b| b.as_array()) {
                backdrop = bds.first().and_then(|v| v.as_str()).map(String::from);
            }
            youtube_trailer = json_str(info, "youtube_trailer")
                .or_else(|| json_str(info, "trailer"));
        }

        Ok(VodDetail {
            vod: updated,
            backdrop,
            youtube_trailer,
        })
    }

    pub async fn fetch_series_detail(
        &self,
        series: SeriesItem,
        progress_map: &HashMap<String, (f64, f64)>,
        watched_set: &HashSet<String>,
    ) -> Result<SeriesDetail, String> {
        let url = format!(
            "{}&series_id={}",
            self.api_url(Some("get_series_info")),
            series.series_id
        );
        let val = self.get_json(&url).await?;

        let mut updated_series = series;
        let mut backdrop = None;
        let mut youtube_trailer = None;
        if let Some(info) = val.get("info") {
            if let Some(plot) = json_str(info, "plot") {
                updated_series.plot = Some(plot);
            }
            if let Some(cast) = json_str(info, "cast") {
                updated_series.cast = Some(cast);
            }
            if let Some(dir) = json_str(info, "director") {
                updated_series.director = Some(dir);
            }
            if let Some(genre) = json_str(info, "genre") {
                updated_series.genre = Some(genre);
            }
            if let Some(rating) = json_str(info, "rating") {
                updated_series.rating = Some(rating);
            }
            if let Some(bds) = info.get("backdrop_path").and_then(|b| b.as_array()) {
                backdrop = bds.first().and_then(|v| v.as_str()).map(String::from);
            }
            youtube_trailer = json_str(info, "youtube_trailer")
                .or_else(|| json_str(info, "trailer"));
        }

        let mut seasons: Vec<Season> = Vec::new();
        if let Some(episodes_obj) = val.get("episodes").and_then(|e| e.as_object()) {
            let mut keys: Vec<(&String, i64)> = episodes_obj
                .keys()
                .map(|k| (k, k.parse::<i64>().unwrap_or(0)))
                .collect();
            keys.sort_by_key(|(_, n)| *n);

            for (season_key, season_num) in keys {
                let Some(ep_arr) = episodes_obj.get(season_key).and_then(|v| v.as_array()) else {
                    continue;
                };
                let mut raw_counts: HashMap<i64, usize> = HashMap::new();
                for ep in ep_arr {
                    let n = json_i64(ep, "episode_num");
                    *raw_counts.entry(n).or_insert(0) += 1;
                }

                let mut episodes = Vec::new();
                for (idx, ep) in ep_arr.iter().enumerate() {
                    let ep_id = match json_str(ep, "id") {
                        Some(id) => id,
                        None => continue,
                    };
                    let raw_ep_num = json_i64(ep, "episode_num");
                    let ext = json_str(ep, "container_extension").unwrap_or_else(|| "mp4".into());
                    let stream_url = format!(
                        "{}/series/{}/{}/{}.{}",
                        self.server, self.username, self.password, ep_id, ext
                    );
                    let info = ep.get("info");
                    let raw_title = json_str(ep, "title");
                    let is_dup = raw_counts.get(&raw_ep_num).copied().unwrap_or(0) > 1;
                    let ep_num = resolve_episode_number(
                        season_num,
                        raw_ep_num,
                        is_dup,
                        raw_title.as_deref().unwrap_or(""),
                        (idx + 1) as i64,
                    );
                    let title = raw_title.unwrap_or_else(|| format!("Bölüm {ep_num}"));
                    let plot = info.and_then(|i| json_str(i, "plot"));
                    let duration = info.and_then(|i| json_str(i, "duration"));
                    let duration_secs = info
                        .map(|i| json_i64(i, "duration_secs"))
                        .filter(|&d| d > 0);
                    let thumbnail = info
                        .and_then(|i| json_str(i, "movie_image"))
                        .or_else(|| backdrop.clone())
                        .or_else(|| updated_series.poster.clone());
                    let (prog, total) = progress_map
                        .get(&ep_id)
                        .map(|(p, d)| (Some(*p), Some(*d)))
                        .unwrap_or((None, None));

                    episodes.push(Episode {
                        id: ep_id.clone(),
                        episode_num: ep_num,
                        season_num,
                        title,
                        plot,
                        duration,
                        duration_secs,
                        thumbnail,
                        container_ext: ext,
                        stream_url,
                        is_watched: watched_set.contains(&ep_id),
                        progress_sec: prog,
                        total_duration_sec: total,
                    });
                }
                episodes.sort_by(|a, b| {
                    a.episode_num
                        .cmp(&b.episode_num)
                        .then_with(|| a.id.parse::<i64>().unwrap_or(0).cmp(&b.id.parse::<i64>().unwrap_or(0)))
                });
                seasons.push(Season {
                    season_number: season_num,
                    name: format!("Sezon {season_num}"),
                    episodes,
                });
            }
        }

        Ok(SeriesDetail {
            series: updated_series,
            backdrop,
            youtube_trailer,
            seasons,
        })
    }

    pub async fn fetch_channel_epg(
        &self,
        profile_id: &str,
        stream_id: &str,
        offset_minutes: i64,
    ) -> Result<Vec<EpgProgram>, String> {
        let url = format!(
            "{}&stream_id={}",
            self.api_url(Some("get_simple_data_table")),
            stream_id
        );
        let val = self.get_json(&url).await?;
        let listings = match val.get("epg_listings").and_then(|v| v.as_array()) {
            Some(arr) => arr,
            None => return Ok(vec![]),
        };

        let offset_secs = offset_minutes * 60;
        let mut out = Vec::with_capacity(listings.len());

        for item in listings {
            let start_ts = json_i64(item, "start_timestamp") + offset_secs;
            let end_ts = json_i64(item, "stop_timestamp") + offset_secs;
            if start_ts <= 0 || end_ts <= start_ts {
                continue;
            }
            let title_raw = json_str(item, "title").unwrap_or_default();
            let desc_raw = json_str(item, "description").unwrap_or_default();
            let title = decode_maybe_base64(&title_raw);
            let desc = decode_maybe_base64(&desc_raw);
            let has_archive = json_i64(item, "has_archive") == 1;
            let channel_epg_id = json_str(item, "epg_id").unwrap_or_default();

            out.push(EpgProgram {
                id: Uuid::new_v4().to_string(),
                profile_id: profile_id.to_string(),
                channel_epg_id,
                stream_id: Some(stream_id.to_string()),
                title: if title.is_empty() {
                    "Program".to_string()
                } else {
                    title
                },
                description: if desc.is_empty() { None } else { Some(desc) },
                start_ts,
                end_ts,
                has_archive,
                lang: json_str(item, "lang"),
            });
        }

        Ok(out)
    }
}

/// Extract `(optional_season, episode_number)` from common IPTV episode titles like:
/// - `Gönül Dağı (Son bölüm) - S05E12 - 12. Bölüm`
/// - `Breaking Bad - S02 E08`
/// - `Dizi - 5x12`
/// - `Kurtlar Vadisi - 45. Bölüm` / `Bölüm 45` / `Episode 7` / `Ep. 7`
fn extract_episode_num_from_title(title: &str) -> Option<(Option<i64>, i64)> {
    let bytes = title.as_bytes();
    let len = bytes.len();

    // Pattern 1: S<season>[optional space/sep]E<episode> (e.g. S05E12, S5 E13)
    for i in 0..len {
        if !matches!(bytes[i], b's' | b'S') {
            continue;
        }
        if i > 0 && bytes[i - 1].is_ascii_alphanumeric() {
            continue;
        }
        let mut j = i + 1;
        let s_start = j;
        while j < len && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == s_start || j - s_start > 3 {
            continue;
        }
        let season_val = title[s_start..j].parse::<i64>().ok()?;
        while j < len && matches!(bytes[j], b' ' | b'-' | b'_' | b'.') {
            j += 1;
        }
        if j >= len || !matches!(bytes[j], b'e' | b'E') {
            continue;
        }
        j += 1;
        let e_start = j;
        while j < len && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j == e_start || j - e_start > 4 {
            continue;
        }
        if j < len && bytes[j].is_ascii_alphanumeric() {
            continue;
        }
        if let Ok(ep_val) = title[e_start..j].parse::<i64>() {
            if ep_val > 0 {
                return Some((Some(season_val), ep_val));
            }
        }
    }

    // Pattern 2: <season>x<episode> (e.g. 5x12)
    for i in 0..len {
        if !matches!(bytes[i], b'x' | b'X') || i == 0 || i + 1 >= len {
            continue;
        }
        if !bytes[i - 1].is_ascii_digit() || !bytes[i + 1].is_ascii_digit() {
            continue;
        }
        let mut s_start = i - 1;
        while s_start > 0 && bytes[s_start - 1].is_ascii_digit() {
            s_start -= 1;
        }
        if s_start > 0 && bytes[s_start - 1].is_ascii_alphanumeric() {
            continue;
        }
        let mut e_end = i + 1;
        while e_end < len && bytes[e_end].is_ascii_digit() {
            e_end += 1;
        }
        if e_end < len && bytes[e_end].is_ascii_alphanumeric() {
            continue;
        }
        if i - s_start <= 3 && e_end - (i + 1) <= 4 {
            if let (Ok(sv), Ok(ev)) = (
                title[s_start..i].parse::<i64>(),
                title[i + 1..e_end].parse::<i64>(),
            ) {
                if sv > 0 && sv <= 99 && ev > 0 {
                    return Some((Some(sv), ev));
                }
            }
        }
    }

    // Pattern 3: `<N>. Bölüm` / `Bölüm <N>` / `Episode <N>` / `Ep <N>`
    let lower = title.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    for win in tokens.windows(2) {
        let (a, b) = (win[0], win[1]);
        if matches!(b, "bölüm" | "bolum") {
            if let Ok(n) = a.parse::<i64>() {
                if (1..=9999).contains(&n) {
                    return Some((None, n));
                }
            }
        }
        if matches!(a, "bölüm" | "bolum" | "episode" | "ep") {
            if let Ok(n) = b.parse::<i64>() {
                if (1..=9999).contains(&n) {
                    return Some((None, n));
                }
            }
        }
    }

    None
}

fn resolve_episode_number(
    season_num: i64,
    raw_ep_num: i64,
    raw_is_duplicate: bool,
    title: &str,
    fallback_index: i64,
) -> i64 {
    if let Some((title_season, title_ep)) = extract_episode_num_from_title(title) {
        // Explicit SxxEyy matching this season is always authoritative (fixes providers
        // that leave `episode_num` stuck at a single number like 10 for every episode).
        if title_season == Some(season_num) {
            return title_ep;
        }
        if raw_ep_num <= 0 || raw_is_duplicate {
            return title_ep;
        }
        // Explicit "12. Bölüm" / "Episode 12" also wins when provider metadata disagrees.
        if title_season.is_none() {
            return title_ep;
        }
    }
    if raw_ep_num > 0 {
        raw_ep_num
    } else {
        fallback_index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixes_stuck_provider_episode_numbers_from_title() {
        assert_eq!(
            resolve_episode_number(5, 10, true, "Gönül Dağı (Son bölüm) - S05E12 - 12. Bölüm", 1),
            12
        );
        assert_eq!(
            resolve_episode_number(5, 10, true, "Gönül Dağı (Son bölüm) - S05E13 - 13. Bölüm", 2),
            13
        );
        assert_eq!(
            resolve_episode_number(5, 10, true, "Gönül Dağı (Son bölüm) - S05E15 - 15. Bölüm", 3),
            15
        );
        assert_eq!(
            resolve_episode_number(2, 0, true, "Kurtlar Vadisi - 45. Bölüm", 1),
            45
        );
        assert_eq!(
            resolve_episode_number(1, 3, false, "Pilot", 3),
            3
        );
    }
}
