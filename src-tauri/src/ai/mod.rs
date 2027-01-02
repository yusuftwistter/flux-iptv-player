pub mod local_llm;

use crate::db::{normalize_turkish, Database};
use crate::models::{
    AiAction, AiAssistantResponse, AiDailyHighlights, AiMediaInsight, AiRecommendation,
    AiTestResult, AppSettings, Channel, EpgProgram, SeriesItem, VodItem, WatchProgress,
};
use chrono::{Datelike, Utc};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::time::Duration;

fn build_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("FluxIPTVPlayer/1.0")
        .build()
        .map_err(|_| "AI HTTP istemcisi başlatılamadı.".to_string())
}

pub fn provider_display_name(settings: &AppSettings) -> String {
    match settings.ai_provider.as_str() {
        "gemini" => format!("Google Gemini ({})", settings.ai_model),
        "openai" => format!("OpenAI ({})", settings.ai_model),
        "openrouter" => format!("OpenRouter ({})", settings.ai_model),
        "ollama" => format!("Ollama Yerel ({})", settings.ai_model),
        _ => {
            if local_llm::status().ready {
                local_llm::active_model_label()
            } else {
                "Yerel Akıllı Motor".to_string()
            }
        }
    }
}

fn has_remote_config(settings: &AppSettings) -> bool {
    match settings.ai_provider.as_str() {
        "ollama" => !settings.ai_model.trim().is_empty(),
        "gemini" | "openai" | "openrouter" => settings
            .ai_api_key
            .as_deref()
            .map(|k| !k.trim().is_empty())
            .unwrap_or(false),
        _ => false,
    }
}

fn extract_json_object(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let stripped = if trimmed.starts_with("```") {
        let mut lines = trimmed.lines();
        let _first = lines.next();
        let collected: Vec<&str> = lines.collect();
        let joined = collected.join("\n");
        joined.trim_end_matches("```").trim().to_string()
    } else {
        trimmed.to_string()
    };

    let start = stripped.find('{')?;
    let end = stripped.rfind('}')?;
    if end >= start {
        Some(stripped[start..=end].to_string())
    } else {
        None
    }
}

async fn call_llm_json(
    settings: &AppSettings,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<Value, String> {
    let client = build_client()?;
    let model = settings.ai_model.trim();
    let api_key = settings.ai_api_key.as_deref().unwrap_or("").trim();

    let raw_text = match settings.ai_provider.as_str() {
        "gemini" => {
            if api_key.is_empty() {
                return Err("Gemini API anahtarı girilmemiş.".to_string());
            }
            let model_name = if model.is_empty() {
                "gemini-2.5-flash"
            } else {
                model
            };
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
                model_name, api_key
            );
            let body = json!({
                "systemInstruction": {
                    "parts": [{ "text": system_prompt }]
                },
                "contents": [{
                    "role": "user",
                    "parts": [{ "text": user_prompt }]
                }],
                "generationConfig": {
                    "temperature": 0.4,
                    "responseMimeType": "application/json"
                }
            });
            let resp = client
                .post(&url)
                .json(&body)
                .send()
                .await
                .map_err(|_| "Gemini sunucusuna bağlanılamadı. İnternet bağlantınızı kontrol edin.".to_string())?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                let err_msg = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["error"]["message"].as_str().map(|s| s.to_string()))
                    .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
                return Err(format!("Gemini hatası: {}", err_msg));
            }
            let val: Value = serde_json::from_str(&text)
                .map_err(|_| "Gemini yanıtı çözümlenemedi.".to_string())?;
            val["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string()
        }
        "openai" | "openrouter" => {
            if api_key.is_empty() {
                return Err("API anahtarı girilmemiş.".to_string());
            }
            let default_base = if settings.ai_provider == "openrouter" {
                "https://openrouter.ai/api/v1"
            } else {
                "https://api.openai.com/v1"
            };
            let base = settings
                .ai_base_url
                .as_deref()
                .map(|s| s.trim().trim_end_matches('/'))
                .filter(|s| !s.is_empty())
                .unwrap_or(default_base);
            let url = format!("{}/chat/completions", base);
            let model_name = if model.is_empty() {
                if settings.ai_provider == "openrouter" {
                    "google/gemini-2.0-flash-001"
                } else {
                    "gpt-4o-mini"
                }
            } else {
                model
            };
            let body = json!({
                "model": model_name,
                "temperature": 0.4,
                "response_format": { "type": "json_object" },
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_prompt }
                ]
            });
            let mut req = client
                .post(&url)
                .header("Authorization", format!("Bearer {}", api_key))
                .json(&body);
            if settings.ai_provider == "openrouter" {
                req = req
                    .header("HTTP-Referer", "https://fluxiptv.local")
                    .header("X-Title", "Flux IPTV Player");
            }
            let resp = req
                .send()
                .await
                .map_err(|_| "AI sunucusuna bağlanılamadı.".to_string())?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                let err_msg = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["error"]["message"].as_str().map(|s| s.to_string()))
                    .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
                return Err(format!("AI sunucu hatası: {}", err_msg));
            }
            let val: Value = serde_json::from_str(&text)
                .map_err(|_| "AI yanıtı çözümlenemedi.".to_string())?;
            val["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or("")
                .to_string()
        }
        "ollama" => {
            let base = settings
                .ai_base_url
                .as_deref()
                .map(|s| s.trim().trim_end_matches('/'))
                .filter(|s| !s.is_empty())
                .unwrap_or("http://127.0.0.1:11434");
            let url = format!("{}/api/chat", base);
            let model_name = if model.is_empty() { "llama3.2" } else { model };
            let body = json!({
                "model": model_name,
                "stream": false,
                "format": "json",
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_prompt }
                ]
            });
            let resp = client
                .post(&url)
                .json(&body)
                .send()
                .await
                .map_err(|_| {
                    format!(
                        "Ollama ({}) erişilemedi. Ollama servisinin çalıştığından emin olun.",
                        base
                    )
                })?;
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                return Err(format!("Ollama hatası (HTTP {}): {}", status.as_u16(), text));
            }
            let val: Value = serde_json::from_str(&text)
                .map_err(|_| "Ollama yanıtı çözümlenemedi.".to_string())?;
            val["message"]["content"]
                .as_str()
                .unwrap_or("")
                .to_string()
        }
        _ => return Err("Uzak AI sağlayıcısı seçili değil.".to_string()),
    };

    let json_str = extract_json_object(&raw_text)
        .ok_or_else(|| "AI modeli geçerli JSON yanıtı döndürmedi.".to_string())?;
    serde_json::from_str::<Value>(&json_str)
        .map_err(|_| "AI JSON çıktısı ayrıştırılamadı.".to_string())
}

pub async fn test_connection(
    provider: &str,
    api_key: Option<&str>,
    model: &str,
    base_url: Option<&str>,
) -> AiTestResult {
    if provider == "local" {
        local_llm::start_prepare();
        let status = local_llm::status();
        return AiTestResult {
            ok: true,
            message: status.message,
            models: vec![],
        };
    }

    if provider == "ollama" {
        let base = base_url
            .map(|s| s.trim().trim_end_matches('/'))
            .filter(|s| !s.is_empty())
            .unwrap_or("http://127.0.0.1:11434");
        let client = match build_client() {
            Ok(c) => c,
            Err(e) => {
                return AiTestResult {
                    ok: false,
                    message: e,
                    models: vec![],
                }
            }
        };
        let url = format!("{}/api/tags", base);
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let text = resp.text().await.unwrap_or_default();
                let models: Vec<String> = serde_json::from_str::<Value>(&text)
                    .ok()
                    .and_then(|v| v["models"].as_array().cloned())
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|m| m["name"].as_str().map(|s| s.to_string()))
                    .collect();
                let msg = if models.is_empty() {
                    "Ollama çalışıyor ancak yüklü model bulunamadı (ör: ollama pull llama3.2).".to_string()
                } else {
                    format!("Ollama bağlantısı başarılı ({} yerel model bulundu).", models.len())
                };
                return AiTestResult {
                    ok: !models.is_empty(),
                    message: msg,
                    models,
                };
            }
            _ => {
                return AiTestResult {
                    ok: false,
                    message: format!(
                        "Ollama ({}) adresine ulaşılamadı. Uygulamanın açık olduğundan emin olun.",
                        base
                    ),
                    models: vec![],
                }
            }
        }
    }

    let mut test_settings = AppSettings::default();
    test_settings.ai_provider = provider.to_string();
    test_settings.ai_api_key = api_key.map(|s| s.to_string());
    test_settings.ai_model = model.to_string();
    test_settings.ai_base_url = base_url.map(|s| s.to_string());

    match call_llm_json(
        &test_settings,
        "Sadece {\"status\":\"ok\"} JSON objesi döndür.",
        "Bağlantı testi.",
    )
    .await
    {
        Ok(_) => AiTestResult {
            ok: true,
            message: format!("{} bağlantısı doğrulandı!", provider_display_name(&test_settings)),
            models: vec![],
        },
        Err(e) => AiTestResult {
            ok: false,
            message: e,
            models: vec![],
        },
    }
}

// ─── Smart Query Parsing & Grounding ────────────────────────────────────────

#[derive(Clone)]
struct ParsedQueryIntent {
    tokens: Vec<String>,
    min_year: Option<i32>,
    min_rating: Option<f64>,
    wants_live: bool,
    wants_sports: bool,
    wants_vod: bool,
    wants_series: bool,
    wants_play_now: bool,
    volume_target: Option<f64>,
    tab_target: Option<String>,
}

fn explicit_play_request(norm: &str) -> bool {
    if norm.contains("oner") {
        return false;
    }
    norm.split(|ch: char| !ch.is_alphanumeric())
        .any(|word| matches!(word, "ac" | "oynat" | "baslat" | "izlet"))
}

fn conversational_query(query: &str) -> bool {
    let norm = normalize_turkish(query);
    let words = norm.split_whitespace().count();
    words >= 5
        || [
            "canim",
            "sikkin",
            "sikildim",
            "modum",
            "kafa dagit",
            "ne izle",
            "istiyorum",
            "oner",
        ]
        .iter()
        .any(|hint| norm.contains(hint))
}

fn parse_turkish_intent(query: &str) -> ParsedQueryIntent {
    let norm = normalize_turkish(query);
    let stop: HashSet<&str> = [
        "bir", "bu", "su", "o", "ve", "veya", "ile", "icin", "gibi", "olan", "olanlar", "bana",
        "benim", "bize", "en", "cok", "iyi", "guzel", "harika", "surukleyici", "populer",
        "oner", "onerir", "oneriler", "oneri", "bul", "goster", "listele", "sec", "getir",
        "izlesem", "izle", "izlemelik", "izlemek", "istiyorum", "ne", "var", "varmi", "mi",
        "mu", "ac", "oynat", "baslat", "yap", "sonrasi", "ustu", "uzeri", "puanli", "puan",
        "yuksek", "yeni", "son", "suan", "simdi", "bugun", "aksam", "gece", "hangi",
        "kanallarda", "kanalda", "kanal", "kanallari", "film", "filmler", "filmi", "dizi",
        "diziler", "dizisi", "dizilerden", "canli", "tv", "yayin", "seyi", "sey", "katalogumdan",
        "katalogdan", "karma", "one", "cikan", "tane", "adet", "lutfen", "hepsi", "tum",
    ]
    .into_iter()
    .collect();

    let mut min_year: Option<i32> = None;
    let mut min_rating: Option<f64> = None;
    let mut volume_target: Option<f64> = None;

    let raw_words: Vec<&str> = norm
        .split(|c: char| !c.is_alphanumeric() && c != '.' && c != ',')
        .filter(|s| !s.is_empty())
        .collect();

    let has_volume_word = norm.contains("ses") || norm.contains("sesi") || norm.contains("volume");

    for w in &raw_words {
        let clean = w.replace(',', ".");
        if let Ok(n) = clean.parse::<i32>() {
            if (1980..=2030).contains(&n) {
                min_year = Some(n);
            } else if has_volume_word && (0..=100).contains(&n) {
                volume_target = Some(n as f64);
            } else if (5..=10).contains(&n) && (norm.contains("puan") || norm.contains('+') || norm.contains("ustu")) {
                min_rating = Some(n as f64);
            }
        } else if let Ok(f) = clean.parse::<f64>() {
            if (4.0..=10.0).contains(&f) {
                min_rating = Some(f);
            }
        }
    }

    if min_rating.is_none() && (norm.contains("yuksek puan") || norm.contains("en iyi")) {
        min_rating = Some(7.0);
    }
    if min_year.is_none()
        && (norm.contains("yeni cikan") || norm.contains("son cikan") || norm.contains("guncel"))
    {
        min_year = Some((Utc::now().year() - 1).max(2024));
    }
    if volume_target.is_none() && has_volume_word {
        if norm.contains("sessiz") || norm.contains("kapat") {
            volume_target = Some(0.0);
        } else if norm.contains("kis") || norm.contains("azalt") {
            volume_target = Some(30.0);
        } else if norm.contains("fulle") || norm.contains("son ses") || norm.contains("maksimum") {
            volume_target = Some(100.0);
        }
    }

    let wants_sports = norm.contains("mac")
        || norm.contains("spor")
        || norm.contains("futbol")
        || norm.contains("basketbol")
        || norm.contains("derbi")
        || norm.contains("bein")
        || norm.contains("s sport")
        || norm.contains("tivibu")
        || norm.contains("exxen");
    let wants_live = wants_sports
        || norm.contains("canli")
        || norm.contains("tv")
        || norm.contains("kanal")
        || norm.contains("haber")
        || norm.contains("yayin");
    let wants_vod = norm.contains("film") || norm.contains("sinema") || norm.contains("vod");
    let wants_series = norm.contains("dizi") || norm.contains("sezon") || norm.contains("bolum");
    let wants_play_now = explicit_play_request(&norm);
    let wants_multiview = norm.contains("coklu ekran") || norm.contains("multi") || norm.contains("iki kanal");

    let tab_target = if wants_multiview {
        Some("multiview".to_string())
    } else if norm.contains("tv rehberi") || norm.contains("epg") || norm.contains("yayin akisi") {
        Some("epg".to_string())
    } else if norm.contains("ayarlar") {
        Some("settings".to_string())
    } else if norm.contains("profil") {
        Some("profiles".to_string())
    } else {
        None
    };

    let mut tokens: Vec<String> = raw_words
        .into_iter()
        .filter(|w| w.len() >= 2 && !stop.contains(*w) && w.parse::<f64>().is_err())
        .map(|w| w.to_string())
        .collect();

    // Natural paraphrases the keyword parser would otherwise miss.
    if (norm.contains("komik") || norm.contains("eglenceli") || norm.contains("kafa dagit"))
        && !tokens.iter().any(|token| token == "komedi")
    {
        tokens.push("komedi".to_string());
    }
    if (norm.contains("aglatan") || norm.contains("duygusal") || norm.contains("huzunlu"))
        && !tokens.iter().any(|token| token == "dram")
    {
        tokens.push("dram".to_string());
    }
    if (norm.contains("heyecanli") || norm.contains("tempolu"))
        && !tokens.iter().any(|token| token == "aksiyon")
    {
        tokens.push("aksiyon".to_string());
        tokens.push("gerilim".to_string());
    }
    if (norm.contains("korkunc") || norm.contains("urkutucu"))
        && !tokens.iter().any(|token| token == "korku")
    {
        tokens.push("korku".to_string());
    }
    if (norm.contains("cocuk") || norm.contains("ailece"))
        && !tokens.iter().any(|token| token == "aile")
    {
        tokens.push("aile".to_string());
        tokens.push("animasyon".to_string());
    }

    ParsedQueryIntent {
        tokens,
        min_year,
        min_rating,
        wants_live,
        wants_sports,
        wants_vod,
        wants_series,
        wants_play_now,
        volume_target,
        tab_target,
    }
}

fn parse_rating(r: Option<&str>) -> f64 {
    r.and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok())
        .unwrap_or(0.0)
}

fn parse_year(y: Option<&str>, name: &str) -> i32 {
    if let Some(ys) = y {
        if let Some(found) = ys
            .split(|c: char| !c.is_ascii_digit())
            .find(|p| p.len() == 4)
            .and_then(|p| p.parse::<i32>().ok())
        {
            return found;
        }
    }
    name.split(|c: char| !c.is_ascii_digit())
        .find(|p| p.len() == 4 && (p.starts_with("19") || p.starts_with("20")))
        .and_then(|p| p.parse::<i32>().ok())
        .unwrap_or(0)
}

fn expand_semantic_terms(tokens: &[String], wants_sports: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |s: &str| {
        let n = normalize_turkish(s);
        if !n.is_empty() && seen.insert(n.clone()) {
            out.push(n);
        }
    };

    let synonyms: &[(&str, &[&str])] = &[
        ("aksiyon", &["action"]),
        ("action", &["aksiyon"]),
        ("komedi", &["comedy"]),
        ("comedy", &["komedi"]),
        ("gerilim", &["thriller", "suspense", "gizem"]),
        ("thriller", &["gerilim"]),
        ("gizem", &["mystery", "gerilim", "thriller"]),
        ("korku", &["horror"]),
        ("horror", &["korku"]),
        ("bilim", &["sci-fi", "science fiction", "bilim kurgu"]),
        ("bilimkurgu", &["sci-fi", "science fiction", "bilim kurgu"]),
        ("scifi", &["bilim kurgu", "sci-fi"]),
        ("uzay", &["sci-fi", "science fiction", "bilim kurgu", "space"]),
        ("fantastik", &["fantasy"]),
        ("macera", &["adventure"]),
        ("animasyon", &["animation", "anime"]),
        ("anime", &["animasyon", "animation"]),
        ("cizgi", &["animasyon", "animation", "cocuk"]),
        ("belgesel", &["documentary"]),
        ("romantik", &["romance", "ask"]),
        ("ask", &["romantik", "romance"]),
        ("savas", &["war"]),
        ("tarih", &["history", "historical", "savas", "belgesel"]),
        ("tarihi", &["history", "historical", "savas", "tarih"]),
        ("biyografi", &["biography", "dram", "drama"]),
        ("muzik", &["music", "musical"]),
        ("muzikal", &["musical", "music"]),
        ("western", &["kovboy"]),
        ("kovboy", &["western"]),
        ("zombi", &["zombie", "korku", "horror"]),
        ("vampir", &["vampire", "korku", "fantastik"]),
        ("yerli", &["turk", "turkiye"]),
        ("kore", &["korea", "korean", "asya"]),
        ("4k", &["uhd", "2160p"]),
        ("uhd", &["4k", "2160p"]),
        ("suc", &["crime", "polisiye", "mystery"]),
        ("polisiye", &["crime", "suc", "detective"]),
        ("aile", &["family"]),
        ("cocuk", &["kids", "family", "animasyon"]),
        ("dram", &["drama"]),
        ("kahraman", &["superman", "batman", "spider", "avengers", "marvel", "iron man", "thor", "joker", "deadpool"]),
        ("superkahraman", &["superman", "batman", "spider", "avengers", "marvel", "dc"]),
        ("haber", &["news", "ntv", "cnn", "sozcu", "haberturk", "trt haber"]),
        ("mac", &["spor", "sport", "bein", "s sport", "tivibu", "exxen", "trt spor"]),
        ("futbol", &["spor", "sport", "bein", "s sport", "tivibu", "exxen"]),
        ("basketbol", &["nba", "s sport", "bein", "spor"]),
    ];

    for t in tokens {
        push(t);
        for (key, alts) in synonyms {
            // Prefix matching turned a movie title such as "kahramanlar" into
            // Avengers and Marvel results. Synonyms apply only to the whole word.
            if t == key {
                for a in *alts {
                    push(a);
                }
            }
        }
    }

    if wants_sports {
        for s in ["bein", "s sport", "spor", "sport", "tivibu", "exxen", "trt spor", "a spor", "mac"] {
            push(s);
        }
    }

    out
}

fn clean_dedup_name(name: &str) -> String {
    let norm = normalize_turkish(name);
    norm.chars()
        .map(|ch| if ch.is_alphanumeric() { ch } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn text_has_term(hay_norm: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    if term.contains(' ') {
        return hay_norm.contains(term);
    }
    hay_norm
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .any(|word| word == term || (term.len() >= 4 && word.starts_with(term)))
}

fn title_covers_tokens(title: &str, tokens: &[String]) -> bool {
    let norm = normalize_turkish(title);
    !tokens.is_empty() && tokens.iter().all(|token| text_has_term(&norm, token))
}

fn score_structured_match(
    title: &str,
    category: Option<&str>,
    genre: Option<&str>,
    extra: &str,
    raw_tokens: &[String],
    expanded_terms: &[String],
    full_query_norm: &str,
) -> (i32, &'static str) {
    let t_norm = normalize_turkish(title);
    let c_norm = category.map(normalize_turkish).unwrap_or_default();
    let g_norm = genre.map(normalize_turkish).unwrap_or_default();
    let e_norm = normalize_turkish(extra);

    let mut score = 0;
    let mut best_reason = "Katalog eşleşmesi";

    if !full_query_norm.is_empty() && raw_tokens.len() <= 4 {
        if t_norm == full_query_norm {
            score += 220;
            best_reason = "Tam başlık eşleşmesi";
        } else if t_norm.contains(full_query_norm) {
            score += 140;
            best_reason = "Başlık eşleşmesi";
        }
    }

    for tok in raw_tokens {
        if text_has_term(&t_norm, tok) {
            score += 80;
            if best_reason == "Katalog eşleşmesi" {
                best_reason = "Başlık eşleşmesi";
            }
        } else if text_has_term(&g_norm, tok) || text_has_term(&c_norm, tok) {
            score += 40;
            if best_reason == "Katalog eşleşmesi" {
                best_reason = "Tür / kategori eşleşmesi";
            }
        } else if text_has_term(&e_norm, tok) {
            score += 22;
            if best_reason == "Katalog eşleşmesi" {
                best_reason = "Konu / oyuncu eşleşmesi";
            }
        }
    }

    // Synonym hits (slightly lower weight than direct user token)
    for syn in expanded_terms {
        if raw_tokens.contains(syn) {
            continue;
        }
        if text_has_term(&t_norm, syn) {
            score += 36;
            if best_reason == "Katalog eşleşmesi" {
                best_reason = "İlgili başlık eşleşmesi";
            }
        } else if text_has_term(&g_norm, syn) || text_has_term(&c_norm, syn) {
            score += 28;
            if best_reason == "Katalog eşleşmesi" {
                best_reason = "Tür eşleşmesi";
            }
        } else if text_has_term(&e_norm, syn) {
            score += 12;
        }
    }

    (score, best_reason)
}

#[derive(Deserialize)]
struct LlmAssistantPayload {
    reply: Option<String>,
    recommendations: Option<Vec<LlmRecRef>>,
    action: Option<AiAction>,
}

#[derive(Deserialize)]
struct LlmRecRef {
    kind: String,
    id: String,
    reason: Option<String>,
    badge: Option<String>,
}

pub async fn run_assistant_query(
    db: &Database,
    profile_id: &str,
    query: &str,
) -> Result<AiAssistantResponse, String> {
    let settings = db.get_settings()?;
    let rule_intent = parse_turkish_intent(query);
    let mut intent = rule_intent.clone();
    let mut used_light_llm = false;
    let shortcut = intent.volume_target.is_some() || intent.tab_target.is_some();
    let local_provider = settings.ai_provider == "local" || settings.ai_provider.trim().is_empty();
    // Short catalog lookups stay on the keyword engine. Conversational Turkish
    // questions go to the local model, which is the 1.5B Turkish model when memory allows.
    let rules_clear = !intent.tokens.is_empty()
        || intent.wants_sports
        || intent.wants_live
        || intent.wants_vod
        || intent.wants_series
        || intent.min_year.is_some()
        || intent.min_rating.is_some();
    let ask_model = !rules_clear || conversational_query(query);
    if !shortcut && local_provider && ask_model {
        if let Ok(Some(llm_intent)) = tokio::time::timeout(
            std::time::Duration::from_millis(local_llm::query_budget_ms()),
            local_llm::interpret_query(query),
        )
        .await
        {
            apply_llm_intent(&mut intent, llm_intent);
            used_light_llm = true;
        }
    }
    let full_query_norm = normalize_turkish(query.trim());

    // Direct volume / tab shortcut
    if let Some(vol) = intent.volume_target {
        return Ok(AiAssistantResponse {
            reply: format!("Ses seviyesi %{:.0} olarak ayarlandı.", vol),
            engine_label: provider_display_name(&settings),
            used_remote_ai: false,
            recommendations: vec![],
            action: Some(AiAction {
                action_type: "set_volume".to_string(),
                target_id: None,
                target_name: None,
                value: None,
                number: Some(vol),
            }),
        });
    }

    if let Some(tab) = intent.tab_target.clone() {
        let label = match tab.as_str() {
            "multiview" => "Çoklu Ekran (Multi-View) açılıyor.",
            "epg" => "TV Rehberi (EPG) açılıyor.",
            "settings" => "Ayarlar sayfası açılıyor.",
            "profiles" => "Profiller sayfası açılıyor.",
            _ => "İlgili sekme açılıyor.",
        };
        return Ok(AiAssistantResponse {
            reply: label.to_string(),
            engine_label: provider_display_name(&settings),
            used_remote_ai: false,
            recommendations: vec![],
            action: Some(AiAction {
                action_type: "switch_tab".to_string(),
                target_id: None,
                target_name: None,
                value: Some(tab),
                number: None,
            }),
        });
    }

    // Expand search terms (Turkish <-> English genres + sports keywords)
    let mut search_terms = expand_semantic_terms(&intent.tokens, intent.wants_sports);
    let mut has_specific_query = !intent.tokens.is_empty() || intent.wants_sports;

    // Search ACROSS THE ENTIRE SQLITE CATALOG (not just top 300!)
    let mut live_pool = db.list_live_candidates_for_ai(profile_id, &search_terms, 120)?;
    let mut vod_pool = db.list_vod_candidates_for_ai(profile_id, &search_terms, 150)?;
    let mut series_pool = db.list_series_candidates_for_ai(profile_id, &search_terms, 120)?;

    // Typo-tolerance fallback: if exact token search found 0 across all 3 tables, retry with 4-char prefixes
    if has_specific_query && live_pool.is_empty() && vod_pool.is_empty() && series_pool.is_empty() {
        let prefixes: Vec<String> = intent
            .tokens
            .iter()
            .filter(|t| t.chars().count() >= 5)
            .map(|t| t.chars().take(4).collect::<String>())
            .collect();
        if !prefixes.is_empty() {
            live_pool = db.list_live_candidates_for_ai(profile_id, &prefixes, 80)?;
            vod_pool = db.list_vod_candidates_for_ai(profile_id, &prefixes, 100)?;
            series_pool = db.list_series_candidates_for_ai(profile_id, &prefixes, 80)?;
        }
    }

    // A weak local rewrite must not erase a query the keyword engine can still answer.
    if used_light_llm && live_pool.is_empty() && vod_pool.is_empty() && series_pool.is_empty() {
        intent = rule_intent.clone();
        used_light_llm = false;
        search_terms = expand_semantic_terms(&intent.tokens, intent.wants_sports);
        has_specific_query = !intent.tokens.is_empty() || intent.wants_sports;
        live_pool = db.list_live_candidates_for_ai(profile_id, &search_terms, 120)?;
        vod_pool = db.list_vod_candidates_for_ai(profile_id, &search_terms, 150)?;
        series_pool = db.list_series_candidates_for_ai(profile_id, &search_terms, 120)?;
    }

    // If the keyword search found nothing, give the light model one short chance.
    if live_pool.is_empty()
        && vod_pool.is_empty()
        && series_pool.is_empty()
        && !used_light_llm
        && !shortcut
        && local_provider
    {
        if let Ok(Some(llm_intent)) = tokio::time::timeout(
            std::time::Duration::from_millis(local_llm::query_budget_ms()),
            local_llm::interpret_query(query),
        )
        .await
        {
            intent = rule_intent.clone();
            apply_llm_intent(&mut intent, llm_intent);
            used_light_llm = true;
            search_terms = expand_semantic_terms(&intent.tokens, intent.wants_sports);
            has_specific_query = !intent.tokens.is_empty() || intent.wants_sports;
            live_pool = db.list_live_candidates_for_ai(profile_id, &search_terms, 120)?;
            vod_pool = db.list_vod_candidates_for_ai(profile_id, &search_terms, 150)?;
            series_pool = db.list_series_candidates_for_ai(profile_id, &search_terms, 120)?;
            if live_pool.is_empty() && vod_pool.is_empty() && series_pool.is_empty() {
                intent = rule_intent;
                used_light_llm = false;
                search_terms = expand_semantic_terms(&intent.tokens, intent.wants_sports);
                has_specific_query = !intent.tokens.is_empty() || intent.wants_sports;
                live_pool = db.list_live_candidates_for_ai(profile_id, &search_terms, 120)?;
                vod_pool = db.list_vod_candidates_for_ai(profile_id, &search_terms, 150)?;
                series_pool = db.list_series_candidates_for_ai(profile_id, &search_terms, 120)?;
            }
        }
    }

    let history: Vec<WatchProgress> = db.list_continue_watching(profile_id, None).unwrap_or_default();
    let watched_titles: HashSet<String> = history
        .iter()
        .filter(|h| h.item_type != "live" && h.duration_sec > 60.0 && (h.position_sec / h.duration_sec) >= 0.85)
        .map(|h| clean_dedup_name(&clean_media_title(&h.title)))
        .collect();

    // Build lookup maps for zero-hallucination grounding
    let mut live_map: HashMap<String, (&Channel, &Option<EpgProgram>, &Option<String>)> = HashMap::new();
    for (ch, ep, cn) in &live_pool {
        live_map.insert(ch.id.clone(), (ch, ep, cn));
    }
    let mut vod_map: HashMap<String, (&VodItem, &Option<String>)> = HashMap::new();
    for (v, cn) in &vod_pool {
        vod_map.insert(v.id.clone(), (v, cn));
    }
    let mut series_map: HashMap<String, (&SeriesItem, &Option<String>)> = HashMap::new();
    for (s, cn) in &series_pool {
        series_map.insert(s.id.clone(), (s, cn));
    }

    // Score strictly separating text relevance from rating/year bonus!
    let sports_kw = ["spor", "sport", "bein", "tivibu", "exxen", "trt spor", "a spor", "mac", "futbol", "basket", "lig", "uefa", "nba", "f1"];
    let mut scored_live: Vec<(i32, i32, &'static str, &Channel, &Option<EpgProgram>, &Option<String>)> = live_pool
        .iter()
        .map(|(ch, ep, cn)| {
            let epg_extra = ep
                .as_ref()
                .map(|p| format!("{} {}", p.title, p.description.as_deref().unwrap_or("")))
                .unwrap_or_default();
            let (mut text_sc, mut reason) = score_structured_match(
                &ch.name,
                cn.as_deref(),
                None,
                &epg_extra,
                &intent.tokens,
                &search_terms,
                &full_query_norm,
            );
            let combined_norm = normalize_turkish(&format!(
                "{} {} {}",
                ch.name,
                cn.as_deref().unwrap_or(""),
                epg_extra
            ));
            if intent.wants_sports && sports_kw.iter().any(|k| combined_norm.contains(k)) {
                text_sc += 45;
                reason = "Canlı spor / maç yayını";
            }
            let mut quality_sc = 0;
            if ep.is_some() {
                quality_sc += 6;
            }
            if ch.tv_archive || ch.catchup_days > 0 {
                quality_sc += 4;
            }
            if ch.is_favorite {
                quality_sc += 4;
            }
            (text_sc, text_sc + quality_sc, reason, ch, ep, cn)
        })
        .filter(|(text_sc, _, _, _, _, _)| !has_specific_query || *text_sc > 0)
        .collect();
    scored_live.sort_by(|a, b| b.1.cmp(&a.1));

    let mut scored_vod: Vec<(i32, i32, &'static str, &VodItem, &Option<String>)> = vod_pool
        .iter()
        .filter(|(v, _)| {
            let y = parse_year(v.year.as_deref(), &v.name);
            let r = parse_rating(v.rating.as_deref());
            intent.min_year.map(|my| y >= my).unwrap_or(true)
                && intent.min_rating.map(|mr| r >= mr).unwrap_or(true)
        })
        .map(|(v, cn)| {
            let extra = format!(
                "{} {} {}",
                v.plot.as_deref().unwrap_or(""),
                v.cast.as_deref().unwrap_or(""),
                v.director.as_deref().unwrap_or("")
            );
            let (text_sc, reason) = score_structured_match(
                &v.name,
                cn.as_deref(),
                v.genre.as_deref(),
                &extra,
                &intent.tokens,
                &search_terms,
                &full_query_norm,
            );
            let r = parse_rating(v.rating.as_deref());
            let y = parse_year(v.year.as_deref(), &v.name);
            let realistic_rating_bonus = if (1.0..=9.7).contains(&r) {
                (r * 2.5) as i32
            } else {
                0
            };
            let year_bonus = if y >= 2024 { 5 } else if y >= 2020 { 2 } else { 0 };
            let watched_penalty = if !has_specific_query
                && watched_titles.contains(&clean_dedup_name(&clean_media_title(&v.name)))
            {
                -18
            } else {
                0
            };
            (
                text_sc,
                text_sc + realistic_rating_bonus + year_bonus + watched_penalty,
                reason,
                v,
                cn,
            )
        })
        .filter(|(text_sc, _, _, _, _)| !has_specific_query || *text_sc > 0)
        .collect();
    scored_vod.sort_by(|a, b| b.1.cmp(&a.1));

    let mut scored_series: Vec<(i32, i32, &'static str, &SeriesItem, &Option<String>)> = series_pool
        .iter()
        .filter(|(s, _)| {
            let y = parse_year(s.year.as_deref(), &s.name);
            let r = parse_rating(s.rating.as_deref());
            intent.min_year.map(|my| y >= my).unwrap_or(true)
                && intent.min_rating.map(|mr| r >= mr).unwrap_or(true)
        })
        .map(|(s, cn)| {
            let extra = format!(
                "{} {} {}",
                s.plot.as_deref().unwrap_or(""),
                s.cast.as_deref().unwrap_or(""),
                s.director.as_deref().unwrap_or("")
            );
            let (text_sc, reason) = score_structured_match(
                &s.name,
                cn.as_deref(),
                s.genre.as_deref(),
                &extra,
                &intent.tokens,
                &search_terms,
                &full_query_norm,
            );
            let r = parse_rating(s.rating.as_deref());
            let y = parse_year(s.year.as_deref(), &s.name);
            let realistic_rating_bonus = if (1.0..=9.7).contains(&r) {
                (r * 2.5) as i32
            } else {
                0
            };
            let year_bonus = if y >= 2024 { 5 } else if y >= 2020 { 2 } else { 0 };
            (text_sc, text_sc + realistic_rating_bonus + year_bonus, reason, s, cn)
        })
        .filter(|(text_sc, _, _, _, _)| !has_specific_query || *text_sc > 0)
        .collect();
    scored_series.sort_by(|a, b| b.1.cmp(&a.1));

    // A title search that already hit every word should not be padded with
    // titles that only share a common word such as "efsanesi".
    if intent.tokens.len() >= 2 {
        let complete_title = scored_live
            .iter()
            .any(|(_, _, _, ch, _, _)| title_covers_tokens(&ch.name, &intent.tokens))
            || scored_vod
                .iter()
                .any(|(_, _, _, vod, _)| title_covers_tokens(&vod.name, &intent.tokens))
            || scored_series
                .iter()
                .any(|(_, _, _, series, _)| title_covers_tokens(&series.name, &intent.tokens));
        if complete_title {
            scored_live.retain(|(_, _, _, ch, _, _)| title_covers_tokens(&ch.name, &intent.tokens));
            scored_vod.retain(|(_, _, _, vod, _)| title_covers_tokens(&vod.name, &intent.tokens));
            scored_series.retain(|(_, _, _, series, _)| title_covers_tokens(&series.name, &intent.tokens));
        }
    }

    // If remote AI is configured, send grounded top candidates to LLM
    if has_remote_config(&settings) {
        let live_ctx: Vec<Value> = scored_live
            .iter()
            .take(18)
            .map(|(_, _, _, ch, ep, cn)| {
                json!({
                    "id": ch.id,
                    "name": ch.name,
                    "category": cn.as_deref().unwrap_or(""),
                    "timeshift": ch.tv_archive || ch.catchup_days > 0,
                    "now": ep.as_ref().map(|p| p.title.as_str()).unwrap_or("")
                })
            })
            .collect();
        let vod_ctx: Vec<Value> = scored_vod
            .iter()
            .take(22)
            .map(|(_, _, _, v, cn)| {
                json!({
                    "id": v.id,
                    "name": v.name,
                    "category": cn.as_deref().unwrap_or(""),
                    "year": v.year.as_deref().unwrap_or(""),
                    "rating": v.rating.as_deref().unwrap_or(""),
                    "genre": v.genre.as_deref().unwrap_or("")
                })
            })
            .collect();
        let series_ctx: Vec<Value> = scored_series
            .iter()
            .take(16)
            .map(|(_, _, _, s, cn)| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "category": cn.as_deref().unwrap_or(""),
                    "year": s.year.as_deref().unwrap_or(""),
                    "rating": s.rating.as_deref().unwrap_or(""),
                    "genre": s.genre.as_deref().unwrap_or("")
                })
            })
            .collect();
        let hist_ctx: Vec<String> = history.iter().take(6).map(|h| h.title.clone()).collect();

        let system_prompt = "Sen Flux IPTV Player uygulamasının Türkçe yapay zeka asistanısın. \
Sadece sana verilen GERÇEK katalog öğelerini kullanarak yanıt ver; listede olmayan içerik UYDURMA. \
Yanıtı yalnızca şu JSON şemasıyla döndür: \
{\"reply\": \"Kısa, doğal Türkçe yanıt (1-2 cümle)\", \
\"recommendations\": [{\"kind\": \"live\"|\"vod\"|\"series\", \"id\": \"<katalogdaki gerçek id>\", \"reason\": \"Neden önerildiği (kısa Türkçe)\", \"badge\": \"Ör: Canlı Maç / IMDb 8.1 / Timeshift\"}], \
\"action\": null veya {\"actionType\": \"play_live\"|\"play_vod\"|\"open_series\"|\"switch_tab\"|\"open_multiview\", \"targetId\": \"...\", \"targetName\": \"...\", \"value\": \"home|live|epg|multiview|vod|series|settings\"}} \
En fazla 8 öneri ver ve aynı isimli içeriği tekrar etme. Kullanıcı açıkça 'aç' veya 'oynat' demedikçe action alanını null bırak.";

        let user_prompt = json!({
            "query": query,
            "recentHistory": hist_ctx,
            "liveChannels": live_ctx,
            "movies": vod_ctx,
            "series": series_ctx
        })
        .to_string();

        if let Ok(val) = call_llm_json(&settings, system_prompt, &user_prompt).await {
            if let Ok(parsed) = serde_json::from_value::<LlmAssistantPayload>(val) {
                let mut grounded = Vec::new();
                let mut dedup: HashSet<(String, String)> = HashSet::new();
                for r in parsed.recommendations.unwrap_or_default().into_iter().take(8) {
                    match r.kind.as_str() {
                        "live" => {
                            if let Some((ch, ep, cn)) = live_map.get(&r.id) {
                                if dedup.insert(("live".into(), clean_dedup_name(&ch.name))) {
                                    grounded.push(AiRecommendation {
                                        kind: "live".to_string(),
                                        id: ch.id.clone(),
                                        name: ch.name.clone(),
                                        poster: ch.logo.clone(),
                                        subtitle: ep
                                            .as_ref()
                                            .map(|p| format!("Şu an: {}", p.title))
                                            .or_else(|| (*cn).clone()),
                                        reason: r.reason.unwrap_or_else(|| "Canlı yayın önerisi".to_string()),
                                        badge: r.badge.or_else(|| {
                                            if ch.tv_archive || ch.catchup_days > 0 {
                                                Some("Timeshift".to_string())
                                            } else {
                                                Some("Canlı TV".to_string())
                                            }
                                        }),
                                        rating: None,
                                        year: None,
                                        stream_url: Some(ch.stream_url.clone()),
                                    });
                                }
                            }
                        }
                        "vod" => {
                            if let Some((v, cn)) = vod_map.get(&r.id) {
                                if dedup.insert(("vod".into(), clean_dedup_name(&v.name))) {
                                    grounded.push(AiRecommendation {
                                        kind: "vod".to_string(),
                                        id: v.id.clone(),
                                        name: v.name.clone(),
                                        poster: v.poster.clone(),
                                        subtitle: v.genre.clone().or_else(|| (*cn).clone()),
                                        reason: r.reason.unwrap_or_else(|| "Film önerisi".to_string()),
                                        badge: r.badge.or_else(|| Some("Film".to_string())),
                                        rating: v.rating.clone(),
                                        year: v.year.clone(),
                                        stream_url: Some(v.stream_url.clone()),
                                    });
                                }
                            }
                        }
                        "series" => {
                            if let Some((s, cn)) = series_map.get(&r.id) {
                                if dedup.insert(("series".into(), clean_dedup_name(&s.name))) {
                                    grounded.push(AiRecommendation {
                                        kind: "series".to_string(),
                                        id: s.id.clone(),
                                        name: s.name.clone(),
                                        poster: s.poster.clone(),
                                        subtitle: s.genre.clone().or_else(|| (*cn).clone()),
                                        reason: r.reason.unwrap_or_else(|| "Dizi önerisi".to_string()),
                                        badge: r.badge.or_else(|| Some("Dizi".to_string())),
                                        rating: s.rating.clone(),
                                        year: s.year.clone(),
                                        stream_url: None,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }

                return Ok(AiAssistantResponse {
                    reply: parsed
                        .reply
                        .unwrap_or_else(|| "İsteğinize göre en uygun içerikleri seçtim:".to_string()),
                    engine_label: provider_display_name(&settings),
                    used_remote_ai: true,
                    recommendations: grounded,
                    action: parsed.action,
                });
            }
        }
    }

    // ─── Local Smart Turkish Engine (Full-Catalog, Deduplicated, Strictly Grounded) ───
    let mut combined: Vec<(i32, AiRecommendation)> = Vec::new();
    let mut seen_keys: HashSet<(String, String)> = HashSet::new();

    let only_live = intent.wants_live && !intent.wants_vod && !intent.wants_series;
    let only_vod = intent.wants_vod && !intent.wants_live && !intent.wants_series;
    let only_series = intent.wants_series && !intent.wants_live && !intent.wants_vod;

    let include_live = !only_vod && !only_series;
    let include_vod = !only_live && !only_series;
    let include_series = !only_live && !only_vod;

    let max_per_kind = if only_live || only_vod || only_series {
        8
    } else if has_specific_query {
        6
    } else {
        3
    };

    if include_live {
        let mut added = 0;
        for (_, total_sc, reason, ch, ep, cn) in &scored_live {
            if added >= max_per_kind {
                break;
            }
            if !seen_keys.insert(("live".into(), clean_dedup_name(&ch.name))) {
                continue;
            }
            combined.push((
                *total_sc,
                AiRecommendation {
                    kind: "live".to_string(),
                    id: ch.id.clone(),
                    name: ch.name.clone(),
                    poster: ch.logo.clone(),
                    subtitle: ep
                        .as_ref()
                        .map(|p| format!("Şu an: {}", p.title))
                        .or_else(|| (*cn).clone()),
                    reason: if let Some(ref cat) = cn {
                        format!("{} • {}", reason, cat)
                    } else {
                        (*reason).to_string()
                    },
                    badge: Some(if ch.tv_archive || ch.catchup_days > 0 {
                        "Timeshift".to_string()
                    } else {
                        "Canlı TV".to_string()
                    }),
                    rating: None,
                    year: None,
                    stream_url: Some(ch.stream_url.clone()),
                },
            ));
            added += 1;
        }
    }

    if include_vod {
        let mut added = 0;
        for (_, total_sc, reason, v, cn) in &scored_vod {
            if added >= max_per_kind {
                break;
            }
            if !seen_keys.insert(("vod".into(), clean_dedup_name(&v.name))) {
                continue;
            }
            let detail_reason = match (cn.as_deref(), v.year.as_deref()) {
                (Some(cat), Some(yr)) if !cat.is_empty() && !yr.is_empty() => {
                    format!("{} • {} ({})", reason, cat, yr)
                }
                (Some(cat), _) if !cat.is_empty() => format!("{} • {}", reason, cat),
                (_, Some(yr)) if !yr.is_empty() => format!("{} • {}", reason, yr),
                _ => (*reason).to_string(),
            };
            combined.push((
                *total_sc,
                AiRecommendation {
                    kind: "vod".to_string(),
                    id: v.id.clone(),
                    name: v.name.clone(),
                    poster: v.poster.clone(),
                    subtitle: v.genre.clone().or_else(|| (*cn).clone()),
                    reason: detail_reason,
                    badge: Some("Film".to_string()),
                    rating: v.rating.clone(),
                    year: v.year.clone(),
                    stream_url: Some(v.stream_url.clone()),
                },
            ));
            added += 1;
        }
    }

    if include_series {
        let mut added = 0;
        for (_, total_sc, reason, s, cn) in &scored_series {
            if added >= max_per_kind {
                break;
            }
            if !seen_keys.insert(("series".into(), clean_dedup_name(&s.name))) {
                continue;
            }
            let detail_reason = match (cn.as_deref(), s.year.as_deref()) {
                (Some(cat), Some(yr)) if !cat.is_empty() && !yr.is_empty() => {
                    format!("{} • {} ({})", reason, cat, yr)
                }
                (Some(cat), _) if !cat.is_empty() => format!("{} • {}", reason, cat),
                (_, Some(yr)) if !yr.is_empty() => format!("{} • {}", reason, yr),
                _ => (*reason).to_string(),
            };
            combined.push((
                *total_sc,
                AiRecommendation {
                    kind: "series".to_string(),
                    id: s.id.clone(),
                    name: s.name.clone(),
                    poster: s.poster.clone(),
                    subtitle: s.genre.clone().or_else(|| (*cn).clone()),
                    reason: detail_reason,
                    badge: Some("Dizi".to_string()),
                    rating: s.rating.clone(),
                    year: s.year.clone(),
                    stream_url: None,
                },
            ));
            added += 1;
        }
    }

    // Sort unified results by highest relevance score across Live + VOD + Series
    combined.sort_by(|a, b| b.0.cmp(&a.0));
    let recs: Vec<AiRecommendation> = combined.into_iter().take(8).map(|(_, r)| r).collect();

    // Film and series searches stay in the result list. Jumping straight to the
    // first hit hid the other matches. Live TV may still start when the user
    // explicitly asked to open or play a channel.
    let mut action: Option<AiAction> = None;
    if intent.wants_play_now {
        if let Some(first) = recs.first().filter(|item| item.kind == "live") {
            action = Some(AiAction {
                action_type: "play_live".to_string(),
                target_id: Some(first.id.clone()),
                target_name: Some(first.name.clone()),
                value: None,
                number: None,
            });
        }
    }

    let reply = if recs.is_empty() {
        format!(
            "Kataloğunuzun tamamında '{}' ile eşleşen bir kanal, film veya dizi bulunamadı. Farklı bir kelime veya tür deneyebilirsiniz.",
            query.trim()
        )
    } else if action.is_some() {
        format!("'{}' başlatılıyor...", recs[0].name)
    } else if has_specific_query {
        if intent.wants_sports {
            format!(
                "Canlı spor yayınları taranarak en alakalı {} kanal bulundu.",
                recs.len()
            )
        } else {
            format!(
                "Kataloğunuzda '{}' için en uygun {} içerik seçildi.",
                query.trim(),
                recs.len()
            )
        }
    } else if !history.is_empty() {
        format!(
            "İzleme geçmişiniz ve puanlara göre kataloğunuzdan {} öne çıkan içerik seçildi.",
            recs.len()
        )
    } else {
        format!(
            "Kataloğunuzdan puan ve güncelliğe göre öne çıkan {} içerik seçildi.",
            recs.len()
        )
    };

    Ok(AiAssistantResponse {
        reply,
        engine_label: if used_light_llm {
            local_llm::active_model_label()
        } else {
            "Yerel Akıllı Motor".to_string()
        },
        used_remote_ai: false,
        recommendations: recs,
        action,
    })
}

fn apply_llm_intent(intent: &mut ParsedQueryIntent, llm: local_llm::LlmQueryIntent) {
    let mut tokens = Vec::new();
    for term in llm.terms {
        let norm = normalize_turkish(&term);
        if !norm.is_empty() && !tokens.contains(&norm) {
            tokens.push(norm);
        }
    }
    if !tokens.is_empty() {
        intent.tokens = tokens;
    }
    if llm.sports {
        intent.wants_sports = true;
        intent.wants_live = true;
    }
    match llm.kind.as_deref() {
        Some("live") => {
            intent.wants_live = true;
            intent.wants_vod = false;
            intent.wants_series = false;
        }
        Some("vod") => {
            intent.wants_vod = true;
            intent.wants_live = false;
            intent.wants_series = false;
        }
        Some("series") => {
            intent.wants_series = true;
            intent.wants_live = false;
            intent.wants_vod = false;
        }
        _ => {}
    }
    if intent.min_year.is_none() && llm.min_year.is_some() {
        intent.min_year = llm.min_year;
    }
    if intent.min_rating.is_none() && llm.min_rating.is_some() {
        intent.min_rating = llm.min_rating;
    }
    // The model often marks ordinary searches as play. Only the user's own
    // wording can start playback, and movies stay in the result list.
    if intent.tab_target.is_none() {
        intent.tab_target = llm.tab;
    }
}

// ─── Media AI Insight (Non-repetitive analysis + Wikipedia + Similar Catalog) ────

#[derive(Deserialize)]
struct LlmInsightPayload {
    summary: Option<String>,
    mood_tags: Option<Vec<String>>,
    #[serde(rename = "moodTags")]
    mood_tags_camel: Option<Vec<String>>,
    audience: Option<String>,
    highlight: Option<String>,
    watch_moment: Option<String>,
    #[serde(rename = "watchMoment")]
    watch_moment_camel: Option<String>,
}

fn clean_media_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    // Strip trailing parenthesized year or quality tags like "(2026)" or "[4K]"
    while let Some(idx) = s.rfind('(') {
        if s.ends_with(')') && idx > 2 {
            s = s[..idx].trim().to_string();
        } else {
            break;
        }
    }
    while let Some(idx) = s.rfind('[') {
        if s.ends_with(']') && idx > 2 {
            s = s[..idx].trim().to_string();
        } else {
            break;
        }
    }
    s
}

fn parse_runtime_minutes(duration: Option<&str>) -> Option<u32> {
    let d = duration?.trim();
    if d.is_empty() {
        return None;
    }
    if d.contains(':') {
        let parts: Vec<u32> = d.split(':').filter_map(|p| p.trim().parse::<u32>().ok()).collect();
        return match parts.as_slice() {
            [h, m, _] => Some(h * 60 + m),
            [h, m] => Some(h * 60 + m),
            _ => None,
        };
    }
    let digits: String = d.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok().filter(|&m| m > 0 && m < 600)
}

fn text_overlap_ratio(a: &str, b: &str) -> f64 {
    let na = normalize_turkish(a);
    let nb = normalize_turkish(b);
    let wa: HashSet<&str> = na.split_whitespace().filter(|w| w.len() >= 4).collect();
    let wb: HashSet<&str> = nb.split_whitespace().filter(|w| w.len() >= 4).collect();
    if wa.is_empty() || wb.is_empty() {
        return 0.0;
    }
    let inter = wa.intersection(&wb).count() as f64;
    inter / (wa.len().min(wb.len()) as f64)
}

fn find_similar_in_catalog(
    db: &Database,
    profile_id: &str,
    current_title: &str,
    kind: &str,
    genre: Option<&str>,
    director: Option<&str>,
    cast: Option<&str>,
) -> Vec<AiRecommendation> {
    let cur_clean = clean_dedup_name(&clean_media_title(current_title));
    let base_title = clean_media_title(current_title);
    let base_words: Vec<String> = normalize_turkish(&base_title)
        .split_whitespace()
        .filter(|w| w.len() >= 4 && w.parse::<u32>().is_err())
        .take(3)
        .map(|s| s.to_string())
        .collect();

    let lead_actors: Vec<String> = cast
        .unwrap_or("")
        .split(&[',', ';', '/'][..])
        .map(|s| s.trim())
        .filter(|s| s.len() >= 4)
        .take(3)
        .map(|s| s.to_string())
        .collect();

    let directors: Vec<String> = director
        .unwrap_or("")
        .split(&[',', ';', '/'][..])
        .map(|s| s.trim())
        .filter(|s| s.len() >= 4)
        .take(2)
        .map(|s| s.to_string())
        .collect();

    let genres: Vec<String> = genre
        .unwrap_or("")
        .split(&[',', '/', '|'][..])
        .map(|s| s.trim())
        .filter(|s| s.len() >= 3)
        .take(3)
        .map(|s| s.to_string())
        .collect();

    let mut search_terms: Vec<String> = Vec::new();
    for a in &lead_actors {
        search_terms.push(a.clone());
    }
    for d in &directors {
        search_terms.push(d.clone());
    }
    for w in &base_words {
        search_terms.push(w.clone());
    }
    for g in &genres {
        search_terms.push(g.clone());
    }

    if search_terms.is_empty() {
        return vec![];
    }

    let mut scored: Vec<(i32, AiRecommendation)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(cur_clean.clone());

    if kind == "series" {
        if let Ok(pool) = db.list_series_similar_candidates_for_ai(profile_id, &search_terms, 120) {
            for (item, cn) in pool {
                let key = clean_dedup_name(&clean_media_title(&item.name));
                if key == cur_clean || !seen.insert(key) {
                    continue;
                }
                let hay_cast = normalize_turkish(item.cast.as_deref().unwrap_or(""));
                let hay_dir = normalize_turkish(item.director.as_deref().unwrap_or(""));
                let hay_name = normalize_turkish(&item.name);
                let hay_genre = normalize_turkish(item.genre.as_deref().unwrap_or(""));

                let mut sc = 0;
                let mut reason = String::new();
                if let Some(a) = lead_actors.iter().find(|a| {
                    let an = normalize_turkish(a);
                    hay_cast.contains(&an) || hay_name.contains(&an)
                }) {
                    sc += 95;
                    reason = format!("Aynı oyuncu: {}", a);
                } else if let Some(d) = directors.iter().find(|d| hay_dir.contains(&normalize_turkish(d))) {
                    sc += 80;
                    reason = format!("Aynı yönetmen: {}", d);
                } else if base_words.len() >= 2 && base_words.iter().filter(|w| hay_name.contains(w.as_str())).count() >= 2 {
                    sc += 90;
                    reason = "Aynı seri / yapım ailesi".to_string();
                } else {
                    let matched_g: Vec<&String> = genres
                        .iter()
                        .filter(|g| hay_genre.contains(&normalize_turkish(g)))
                        .collect();
                    if !matched_g.is_empty() {
                        sc += (matched_g.len() as i32) * 28;
                        reason = format!(
                            "Benzer tür: {}",
                            matched_g.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                        );
                    }
                }
                if sc > 0 {
                    let r = parse_rating(item.rating.as_deref());
                    if (1.0..=9.7).contains(&r) {
                        sc += (r * 2.0) as i32;
                    }
                    scored.push((
                        sc,
                        AiRecommendation {
                            kind: "series".to_string(),
                            id: item.id,
                            name: item.name,
                            poster: item.poster,
                            subtitle: item.genre.or(cn),
                            reason,
                            badge: Some("Dizi".to_string()),
                            rating: item.rating.filter(|s| parse_rating(Some(s)) > 0.0),
                            year: item.year,
                            stream_url: None,
                        },
                    ));
                }
            }
        }
    } else if let Ok(pool) = db.list_vod_similar_candidates_for_ai(profile_id, &search_terms, 120) {
        for (item, cn) in pool {
            let key = clean_dedup_name(&clean_media_title(&item.name));
            if key == cur_clean || !seen.insert(key) {
                continue;
            }
            let hay_cast = normalize_turkish(item.cast.as_deref().unwrap_or(""));
            let hay_dir = normalize_turkish(item.director.as_deref().unwrap_or(""));
            let hay_name = normalize_turkish(&item.name);
            let hay_genre = normalize_turkish(item.genre.as_deref().unwrap_or(""));

            let mut sc = 0;
            let mut reason = String::new();
            if let Some(a) = lead_actors.iter().find(|a| {
                let an = normalize_turkish(a);
                hay_cast.contains(&an) || hay_name.contains(&an)
            }) {
                sc += 95;
                reason = format!("Aynı oyuncu: {}", a);
            } else if let Some(d) = directors.iter().find(|d| hay_dir.contains(&normalize_turkish(d))) {
                sc += 80;
                reason = format!("Aynı yönetmen: {}", d);
            } else if !base_words.is_empty()
                && base_words.iter().filter(|w| hay_name.contains(w.as_str())).count()
                    >= base_words.len().min(2)
            {
                sc += 90;
                reason = "Aynı seri / yapım ailesi".to_string();
            } else {
                let matched_g: Vec<&String> = genres
                    .iter()
                    .filter(|g| hay_genre.contains(&normalize_turkish(g)))
                    .collect();
                if !matched_g.is_empty() {
                    sc += (matched_g.len() as i32) * 28;
                    reason = format!(
                        "Benzer tür: {}",
                        matched_g.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                    );
                }
            }
            if sc > 0 {
                let r = parse_rating(item.rating.as_deref());
                if (1.0..=9.7).contains(&r) {
                    sc += (r * 2.0) as i32;
                }
                scored.push((
                    sc,
                    AiRecommendation {
                        kind: "vod".to_string(),
                        id: item.id,
                        name: item.name,
                        poster: item.poster,
                        subtitle: item.genre.or(cn),
                        reason,
                        badge: Some("Film".to_string()),
                        rating: item.rating.filter(|s| parse_rating(Some(s)) > 0.0),
                        year: item.year,
                        stream_url: Some(item.stream_url),
                    },
                ));
            }
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(4).map(|(_, r)| r).collect()
}

pub async fn enrich_media_insight(
    db: std::sync::Arc<Database>,
    profile_id: Option<&str>,
    title: &str,
    kind: &str,
    year: Option<&str>,
    genre: Option<&str>,
    existing_plot: Option<&str>,
    rating: Option<&str>,
    director: Option<&str>,
    cast: Option<&str>,
    duration: Option<&str>,
) -> Result<AiMediaInsight, String> {
    let settings = db.get_settings()?;
    let cache_key = format!(
        "insight_v4:{}:{}:{}:{}",
        settings.ai_provider,
        kind,
        normalize_turkish(title),
        year.unwrap_or("")
    );

    if let Ok(Some(cached_json)) = db.get_ai_cache(&cache_key, 60 * 60 * 24 * 14) {
        if let Ok(mut parsed) = serde_json::from_str::<AiMediaInsight>(&cached_json) {
            parsed.cached = true;
            if parsed.similar_items.is_empty() {
                if let Some(pid) = profile_id {
                    let db_bg = std::sync::Arc::clone(&db);
                    let pid_s = pid.to_string();
                    let title_s = title.to_string();
                    let kind_s = kind.to_string();
                    let genre_s = genre.map(str::to_string);
                    let dir_s = director.map(str::to_string);
                    let cast_s = cast.map(str::to_string);
                    parsed.similar_items = tokio::task::spawn_blocking(move || {
                        find_similar_in_catalog(
                            &db_bg,
                            &pid_s,
                            &title_s,
                            &kind_s,
                            genre_s.as_deref(),
                            dir_s.as_deref(),
                            cast_s.as_deref(),
                        )
                    })
                    .await
                    .unwrap_or_default();
                }
            }
            return Ok(parsed);
        }
    }

    let similar_items = if let Some(pid) = profile_id {
        let db_bg = std::sync::Arc::clone(&db);
        let pid_s = pid.to_string();
        let title_s = title.to_string();
        let kind_s = kind.to_string();
        let genre_s = genre.map(str::to_string);
        let dir_s = director.map(str::to_string);
        let cast_s = cast.map(str::to_string);
        tokio::task::spawn_blocking(move || {
            find_similar_in_catalog(
                &db_bg,
                &pid_s,
                &title_s,
                &kind_s,
                genre_s.as_deref(),
                dir_s.as_deref(),
                cast_s.as_deref(),
            )
        })
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };

    if has_remote_config(&settings) {
        let system_prompt = "Sen sinema ve dizi eleştirmeni bir Türkçe AI asistanısın. \
ÖNEMLİ KURAL: Sana verilen 'existingPlot' açıklamasını ASLA kopyalama, özetleyip aynısını tekrar etme! Kullanıcı o açıklamayı zaten ekranda görüyor. \
Bunun yerine yepyeni, spoiler'sız bir eleştirel bakış açısı sun: filmin/dizinin atmosferini, temposunu, yönetmen/oyuncu tarzını ve izleyiciye hissettireceği deneyimi anlat. \
Yanıtı SADECE şu JSON formatında ver: \
{\"summary\": \"Mevcut açıklamayı tekrar etmeyen, spoiler'sız 2-3 cümle eleştirel değerlendirme ve atmosfer yorumu\", \
\"moodTags\": [\"3 veya 4 özgün ruh hali/tempo etiketi\"], \
\"audience\": \"Kimler özellikle sevmeli? (1 net cümle)\", \
\"watchMoment\": \"Ne zaman ve nasıl bir ruh halinde izlenmeli? (1 net cümle)\", \
\"highlight\": \"Yapımın en güçlü ve ayırt edici yönü (1 net cümle)\"}";

        let user_prompt = json!({
            "title": title,
            "kind": if kind == "series" { "Dizi" } else { "Film" },
            "year": year.unwrap_or("Bilinmiyor"),
            "genre": genre.unwrap_or("Bilinmiyor"),
            "rating": rating.unwrap_or("Bilinmiyor"),
            "director": director.unwrap_or(""),
            "cast": cast.unwrap_or(""),
            "duration": duration.unwrap_or(""),
            "existingPlot": existing_plot.unwrap_or("")
        })
        .to_string();

        if let Ok(val) = call_llm_json(&settings, system_prompt, &user_prompt).await {
            if let Ok(p) = serde_json::from_value::<LlmInsightPayload>(val) {
                let tags = p
                    .mood_tags_camel
                    .or(p.mood_tags)
                    .unwrap_or_else(|| vec!["Sinematik".to_string(), "Önerilen".to_string()]);
                let insight = AiMediaInsight {
                    summary: p
                        .summary
                        .unwrap_or_else(|| "Atmosferi ve anlatım diliyle dikkat çeken bir yapım.".to_string()),
                    mood_tags: tags.into_iter().take(4).collect(),
                    audience: p
                        .audience
                        .unwrap_or_else(|| "Türün meraklıları için keyifli bir seçim.".to_string()),
                    highlight: p
                        .highlight
                        .unwrap_or_else(|| "Akıcı anlatımı ve atmosferiyle öne çıkıyor.".to_string()),
                    watch_moment: p
                        .watch_moment_camel
                        .or(p.watch_moment)
                        .unwrap_or_else(|| "Akşam saatlerinde keyifle izlenebilir.".to_string()),
                    similar_items: similar_items.clone(),
                    engine_label: provider_display_name(&settings),
                    cached: false,
                };
                if let Ok(s) = serde_json::to_string(&insight) {
                    let _ = db.set_ai_cache(&cache_key, &s);
                }
                return Ok(insight);
            }
        }
    }

    // Only ask the local Turkish 1.5B LLM if llama-server is ALREADY warm in memory —
    // never cold-boot a 1.1 GB CPU model just for a movie/series insight card (keeps UI instant
    // and avoids post-analysis CPU contention).
    let local_provider = settings.ai_provider == "local" || settings.ai_provider.trim().is_empty();
    let local_st = local_llm::status();
    if local_provider && local_llm::using_turkish_model() && local_st.ready && local_st.loaded {
        let local_system = "Sen kısa ve özgün Türkçe sinema yorumcususun. \
Verilen existingPlot metnini kopyalamadan yalnızca şu JSON şemasını döndür: \
{\"summary\":\"Atmosfer ve tempo hakkında spoiler'sız 2 cümle Türkçe yorum\",\
\"moodTags\":[\"3 kısa etiket\"],\
\"audience\":\"Kimler sever? (1 kısa cümle)\",\
\"watchMoment\":\"Ne zaman izlenir? (1 kısa cümle)\",\
\"highlight\":\"En güçlü yönü (1 kısa cümle)\"}";
        let local_user = json!({
            "title": clean_media_title(title),
            "kind": if kind == "series" { "Dizi" } else { "Film" },
            "year": year.unwrap_or(""),
            "genre": genre.unwrap_or(""),
            "rating": rating.unwrap_or(""),
            "director": director.unwrap_or(""),
            "duration": duration.unwrap_or(""),
            "existingPlot": existing_plot.unwrap_or("").chars().take(280).collect::<String>()
        })
        .to_string();

        if let Ok(Some(raw)) = tokio::time::timeout(
            Duration::from_millis(4500),
            local_llm::complete_json(local_system, &local_user, 160),
        )
        .await
        {
            if let Some(json_str) = extract_json_object(&raw) {
                if let Ok(p) = serde_json::from_str::<LlmInsightPayload>(&json_str) {
                    let summary = p.summary.unwrap_or_default().trim().to_string();
                    let plot_copied = existing_plot
                        .map(|ep| text_overlap_ratio(&summary, ep) > 0.65)
                        .unwrap_or(false);
                    if summary.chars().count() >= 35 && !plot_copied {
                        let tags: Vec<String> = p
                            .mood_tags_camel
                            .or(p.mood_tags)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|t| t.trim().to_string())
                            .filter(|t| t.chars().count() >= 2 && t.chars().count() <= 28)
                            .take(4)
                            .collect();
                        let insight = AiMediaInsight {
                            summary,
                            mood_tags: if tags.is_empty() {
                                vec!["Sinematik".to_string(), "Önerilen".to_string()]
                            } else {
                                tags
                            },
                            audience: p
                                .audience
                                .filter(|s| s.trim().len() >= 10)
                                .unwrap_or_else(|| "Türün meraklıları için keyifli bir seçim.".to_string()),
                            highlight: p
                                .highlight
                                .filter(|s| s.trim().len() >= 10)
                                .unwrap_or_else(|| "Atmosferi ve temposuyla öne çıkıyor.".to_string()),
                            watch_moment: p
                                .watch_moment_camel
                                .or(p.watch_moment)
                                .filter(|s| s.trim().len() >= 10)
                                .unwrap_or_else(|| "Akşam saatlerinde keyifle izlenebilir.".to_string()),
                            similar_items: similar_items.clone(),
                            engine_label: local_llm::active_model_label(),
                            cached: false,
                        };
                        if let Ok(s) = serde_json::to_string(&insight) {
                            let _ = db.set_ai_cache(&cache_key, &s);
                        }
                        return Ok(insight);
                    }
                }
            }
        }
    }

    // ─── Smart Local Analysis (NEVER repeats existing_plot!) ────────────────
    let combined_signals = normalize_turkish(&format!(
        "{} {} {} {}",
        title,
        genre.unwrap_or(""),
        existing_plot.unwrap_or(""),
        cast.unwrap_or("")
    ));
    let runtime_mins = parse_runtime_minutes(duration);
    let r_num = parse_rating(rating);
    let clean_name = clean_media_title(title);
    let lead_actor = cast
        .unwrap_or("")
        .split(&[',', ';', '/'][..])
        .map(|s| s.trim())
        .find(|s| !s.is_empty());
    let dir_name = director.map(|s| s.trim()).filter(|s| !s.is_empty());

    let is_standup = combined_signals.contains("stand-up")
        || combined_signals.contains("stand up")
        || combined_signals.contains("gazino")
        || combined_signals.contains("tek kisilik")
        || combined_signals.contains("gosteri")
        || combined_signals.contains("sahne");
    let is_music = combined_signals.contains("muzik")
        || combined_signals.contains("music")
        || combined_signals.contains("konser")
        || combined_signals.contains("opera");
    let is_comedy = combined_signals.contains("komedi") || combined_signals.contains("comedy") || combined_signals.contains("mizah");
    let is_action = combined_signals.contains("aksiyon") || combined_signals.contains("action") || combined_signals.contains("macera");
    let is_thriller = combined_signals.contains("gerilim")
        || combined_signals.contains("thriller")
        || combined_signals.contains("korku")
        || combined_signals.contains("horror")
        || combined_signals.contains("gizem");
    let is_scifi = combined_signals.contains("bilim") || combined_signals.contains("sci") || combined_signals.contains("fantas");
    let is_drama = combined_signals.contains("dram") || combined_signals.contains("drama") || combined_signals.contains("biyografi");
    let is_doc = combined_signals.contains("belgesel") || combined_signals.contains("documentary");
    let is_family = combined_signals.contains("aile") || combined_signals.contains("animasyon") || combined_signals.contains("family");

    let mut tags: Vec<String> = Vec::new();
    if is_standup {
        tags.push("Sahne & Stand-up".to_string());
    }
    if is_music {
        tags.push("Müzikal Atmosfer".to_string());
    }
    if is_comedy {
        tags.push("Kahkaha Dolu".to_string());
    }
    if is_action {
        tags.push("Yüksek Tempo".to_string());
    }
    if is_thriller {
        tags.push("Gerilim & Gizem".to_string());
    }
    if is_scifi {
        tags.push("Görsel Şölen".to_string());
    }
    if is_drama {
        tags.push("Duygusal Derinlik".to_string());
    }
    if is_doc {
        tags.push("Bilgilendirici".to_string());
    }
    if is_family {
        tags.push("Ailece İzlenir".to_string());
    }
    if let Some(m) = runtime_mins {
        if m >= 135 {
            tags.push(format!("Uzun Soluklu ({} dk)", m));
        } else if m <= 95 {
            tags.push(format!("Hızlı & Akıcı ({} dk)", m));
        }
    }
    if (7.2..=9.7).contains(&r_num) {
        tags.push(format!("Güçlü Puan ({:.1})", r_num));
    }
    if tags.is_empty() {
        tags.push(if kind == "series" {
            "Maratonluk Dizi".to_string()
        } else {
            "Sinema Seçkisi".to_string()
        });
    }

    // Keep the card local and immediate. The 0.5B model echoes prompts here,
    // and a Wikipedia extract just repeats the plot the user already sees.
    let wiki_ctx: Option<String> = None;

    let mut commentary_parts: Vec<String> = Vec::new();
    if let Some(ref w) = wiki_ctx {
        commentary_parts.push(w.clone());
    } else {
        // Build genuine analytical perspective (tempo, format, cast/director signature, catalog context)
        let format_desc = if is_standup && is_music {
            "canlı müzikle harmanlanan sahne ve stand-up formatında"
        } else if is_standup {
            "doğrudan seyirci etkileşimine dayalı sahne komedisi formatında"
        } else if is_thriller {
            "merak ve gerilimi yüksek tutan karanlık atmosferli"
        } else if is_action {
            "temposu yüksek, aksiyon odaklı"
        } else if is_scifi {
            "görsel dünya kurulumu güçlü"
        } else if is_comedy {
            "temposu hafif ve eğlence odaklı"
        } else if is_drama {
            "karakter gelişimi ve hikaye derinliği ön planda"
        } else if is_doc {
            "araştırma ve gerçek anlatıya dayalı"
        } else if kind == "series" {
            "bölümler arası akışı güçlü"
        } else {
            "kendi türünün dinamiklerini taşıyan"
        };

        let mut opener = format!("{} ", clean_name);
        if let Some(yr) = year.filter(|s| !s.is_empty() && *s != "0") {
            opener.push_str(&format!("({}) ", yr));
        }
        opener.push_str(&format!("{} bir {}.", format_desc, if kind == "series" { "dizi" } else { "yapım" }));
        commentary_parts.push(opener);
    }

    if let Some(m) = runtime_mins {
        let hrs = m / 60;
        let rem = m % 60;
        let dur_txt = if hrs > 0 {
            format!("{} saat {} dakika", hrs, rem)
        } else {
            format!("{} dakika", m)
        };
        if m >= 140 {
            commentary_parts.push(format!(
                "{} süren uzun yapısıyla tek seferde doyurucu bir akşam seyri sunar.",
                dur_txt
            ));
        } else if m <= 95 {
            commentary_parts.push(format!(
                "{} gibi kompakt süresi sayesinde yormadan tek oturuşta bitirilebilir.",
                dur_txt
            ));
        } else {
            commentary_parts.push(format!(
                "{} ideal akış süresiyle dengeli bir tempo yakalar.",
                dur_txt
            ));
        }
    }

    if !similar_items.is_empty() {
        commentary_parts.push(format!(
            "Kataloğunuzda bu yapımla ilişkili {} benzer içerik daha tespit edildi.",
            similar_items.len()
        ));
    }

    let audience = match (lead_actor, dir_name) {
        (Some(a), Some(d)) if is_standup => format!(
            "{} sahne mizahını, canlı müzikli şovları ve {} imzalı komedileri sevenler için birebir.",
            a, d
        ),
        (Some(a), Some(d)) => format!(
            "{} performanslarını ve {} yönetmenliğindeki yapımları beğenen izleyicilere hitap eder.",
            a, d
        ),
        (Some(a), None) => format!(
            "{} hayranları ve {} türünden keyif alanlar için güçlü bir tercih.",
            a,
            genre.filter(|s| !s.is_empty()).unwrap_or("bu")
        ),
        (None, Some(d)) => format!(
            "{} filmografisini takip edenler ve {} severler için önerilir.",
            d,
            genre.filter(|s| !s.is_empty()).unwrap_or("sinema")
        ),
        (None, None) => format!(
            "{} atmosferinde, tempoyu düşürmeyen yapımları sevenler için ideal.",
            genre.filter(|s| !s.is_empty()).unwrap_or("Sinematik")
        ),
    };

    let watch_moment = if is_standup || is_comedy || is_family {
        if runtime_mins.unwrap_or(0) >= 135 {
            "Hafta sonu akşamı, arkadaş/aile ortamında uzun ve keyifli bir mola için ideal."
        } else {
            "Günün yorgunluğunu atmak istediğiniz hafif ve eğlenceli bir akşam için uygun."
        }
    } else if is_thriller {
        "Işıklar kısıkken, dikkat dağılmadan geç saatlerde izlendiğinde etkisi artar."
    } else if is_action || is_scifi {
        "Büyük ekranda ve yüksek sesle sinematik etki aradığınız anlar için ideal."
    } else if is_doc {
        "Yeni bir şeyler öğrenmek istediğiniz sakin bir kahve eşliği için birebir."
    } else {
        "Dikkatinizi hikayeye verebileceğiniz sakin bir akşam seansı için önerilir."
    }
    .to_string();

    let highlight = if (7.2..=9.7).contains(&r_num) {
        format!(
            "{:.1} IMDb puanıyla türündeki ortalamanın üzerinde güçlü bir izleyici memnuniyeti.",
            r_num
        )
    } else if let (Some(a), Some(d)) = (lead_actor, dir_name) {
        format!(
            "{} ve {} iş birliğinin getirdiği tanıdık ritim ve yüksek sahne/ekran enerjisi.",
            a, d
        )
    } else if is_standup && is_music {
        "Stand-up mizahı ile canlı müzik performansını tek sahnede birleştiren nadir format.".to_string()
    } else if let Some(m) = runtime_mins {
        format!("{} dakikalık {} kurgusu.", m, genre.unwrap_or("sinematik"))
    } else {
        format!(
            "{} türünde öne çıkan atmosfer ve izleme akışı.",
            genre.filter(|s| !s.is_empty()).unwrap_or("Kendi")
        )
    };

    let engine_label = if wiki_ctx.is_some() {
        "Yerel Analiz + Vikipedi".to_string()
    } else {
        "Yerel Analiz + Katalog".to_string()
    };

    let insight = AiMediaInsight {
        summary: commentary_parts.join(" "),
        mood_tags: tags.into_iter().take(4).collect(),
        audience,
        highlight,
        watch_moment,
        similar_items,
        engine_label,
        cached: false,
    };

    if let Ok(s) = serde_json::to_string(&insight) {
        let _ = db.set_ai_cache(&cache_key, &s);
    }

    Ok(insight)
}

#[derive(Deserialize)]
struct LocalDailyPickPayload {
    headline: Option<String>,
    picks: Option<Vec<String>>,
}

fn short_label(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.chars().count() <= 42 {
        trimmed.to_string()
    } else {
        trimmed.chars().take(42).collect()
    }
}

async fn curate_daily_with_local_llm(
    best_live: &[(i32, &Channel, &Option<EpgProgram>, &Option<String>)],
    best_vod: &[(i32, &VodItem, &Option<String>)],
    best_series: &[(i32, &SeriesItem, &Option<String>)],
    history: &[WatchProgress],
    force_refresh: bool,
    now: i64,
) -> Option<AiDailyHighlights> {
    let rot = if force_refresh { (now as usize) % 5 } else { 0 };
    let mut alias_live: Vec<(String, &Channel, &Option<EpgProgram>, &Option<String>)> = Vec::new();
    let mut alias_vod: Vec<(String, &VodItem, &Option<String>)> = Vec::new();
    let mut alias_series: Vec<(String, &SeriesItem, &Option<String>)> = Vec::new();
    let mut lines = Vec::new();

    lines.push("Canlı:".to_string());
    if !best_live.is_empty() {
        for (idx, (_, ch, ep, cn)) in best_live.iter().cycle().skip(rot).take(best_live.len().min(4)).enumerate() {
            let alias = format!("L{}", idx + 1);
            lines.push(format!(
                "{} {} | {}",
                alias,
                short_label(&ch.name),
                short_label(ep.as_ref().map(|p| p.title.as_str()).unwrap_or(""))
            ));
            alias_live.push((alias, *ch, ep, cn));
        }
    }
    lines.push("Film:".to_string());
    if !best_vod.is_empty() {
        for (idx, (_, item, cn)) in best_vod.iter().cycle().skip(rot).take(best_vod.len().min(6)).enumerate() {
            let alias = format!("M{}", idx + 1);
            lines.push(format!(
                "{} {} | {} | {} | {}",
                alias,
                short_label(&item.name),
                item.year.as_deref().unwrap_or(""),
                item.rating.as_deref().unwrap_or(""),
                short_label(item.genre.as_deref().unwrap_or(""))
            ));
            alias_vod.push((alias, *item, *cn));
        }
    }
    lines.push("Dizi:".to_string());
    if !best_series.is_empty() {
        for (idx, (_, item, cn)) in best_series.iter().cycle().skip(rot).take(best_series.len().min(5)).enumerate() {
        let alias = format!("S{}", idx + 1);
        lines.push(format!(
            "{} {} | {} | {} | {}",
            alias,
            short_label(&item.name),
            item.year.as_deref().unwrap_or(""),
            item.rating.as_deref().unwrap_or(""),
            short_label(item.genre.as_deref().unwrap_or(""))
        ));
            alias_series.push((alias, *item, cn));
        }
    }
    if alias_live.is_empty() && alias_vod.is_empty() && alias_series.is_empty() {
        return None;
    }

    let watched = history
        .iter()
        .take(4)
        .map(|h| short_label(&h.title))
        .collect::<Vec<_>>()
        .join(", ");
    let system = "Bugünün IPTV seçkisini yap. Sadece JSON ver: {\"headline\":\"bugün için gerçek bir Türkçe cümle\",\"picks\":[\"L1\",\"M1\",\"M2\",\"S1\",\"S2\"]}. headline alanına örnek metni kopyalama. Listede olmayan kod yazma. Tam 1 canlı, 2 film ve 2 dizi seç.";
    let user = format!(
        "İzlenen: {}\n{}\n5 kod seç.",
        if watched.is_empty() { "yok" } else { &watched },
        lines.join("\n")
    );
    let raw = local_llm::complete_json(system, &user, 180).await?;
    let json = extract_json_object(&raw)?;
    let parsed: LocalDailyPickPayload = serde_json::from_str(&json).ok()?;

    let mut items = Vec::new();
    let mut seen = HashSet::new();
    for pick in parsed.picks.unwrap_or_default() {
        let key = pick.trim().to_ascii_uppercase();
        if let Some((_, ch, ep, cn)) = alias_live.iter().find(|(alias, _, _, _)| alias == &key) {
            if seen.insert(clean_dedup_name(&ch.name)) {
                items.push(AiRecommendation {
                    kind: "live".into(),
                    id: ch.id.clone(),
                    name: ch.name.clone(),
                    poster: ch.logo.clone(),
                    subtitle: ep.as_ref().map(|p| format!("Şu an: {}", p.title)).or_else(|| (*cn).clone()),
                    reason: ep
                        .as_ref()
                        .map(|p| format!("Şu an: {}", p.title))
                        .unwrap_or_else(|| "Bugünün canlı seçkisi".into()),
                    badge: Some("Canlı TV".into()),
                    rating: None,
                    year: None,
                    stream_url: Some(ch.stream_url.clone()),
                });
            }
        } else if let Some((_, item, cn)) = alias_vod.iter().find(|(alias, _, _)| alias == &key) {
            if seen.insert(clean_dedup_name(&item.name)) {
                items.push(AiRecommendation {
                    kind: "vod".into(),
                    id: item.id.clone(),
                    name: item.name.clone(),
                    poster: item.poster.clone(),
                    subtitle: item.genre.clone().or_else(|| (*cn).clone()),
                    reason: "Hafif modelin bugünkü film seçkisi".into(),
                    badge: Some("Film".into()),
                    rating: item.rating.clone().filter(|x| parse_rating(Some(x)) > 0.0),
                    year: item.year.clone(),
                    stream_url: Some(item.stream_url.clone()),
                });
            }
        } else if let Some((_, item, cn)) = alias_series.iter().find(|(alias, _, _)| alias == &key) {
            if seen.insert(clean_dedup_name(&item.name)) {
                items.push(AiRecommendation {
                    kind: "series".into(),
                    id: item.id.clone(),
                    name: item.name.clone(),
                    poster: item.poster.clone(),
                    subtitle: item.genre.clone().or_else(|| (*cn).clone()),
                    reason: "Hafif modelin bugünkü dizi seçkisi".into(),
                    badge: Some("Dizi".into()),
                    rating: item.rating.clone().filter(|x| parse_rating(Some(x)) > 0.0),
                    year: item.year.clone(),
                    stream_url: None,
                });
            }
        }
        if items.len() >= 5 {
            break;
        }
    }
    let live_count = items.iter().filter(|item| item.kind == "live").count();
    let vod_count = items.iter().filter(|item| item.kind == "vod").count();
    let series_count = items.iter().filter(|item| item.kind == "series").count();
    if live_count != 1 || vod_count < 2 || series_count < 2 {
        return None;
    }
    let headline = parsed
        .headline
        .map(|text| text.trim().to_string())
        .filter(|text| {
            let lower = text.to_lowercase();
            !text.is_empty()
                && !lower.contains("kısa türkçe")
                && !lower.contains("kisa turkce")
                && !text.contains('|')
                && !text.starts_with("L1")
        })
        .unwrap_or_else(|| "Türkçe model kataloğunuzdan bugünün seçkisini hazırladı.".into());
    Some(AiDailyHighlights {
        headline,
        engine_label: "Yerel Türkçe Model".into(),
        generated_at: now,
        items,
    })
}

// ─── AI Daily Highlights for HomePage (Dedicated Smart 5-Slot Curator) ──────

pub async fn get_daily_highlights(
    db: &Database,
    profile_id: &str,
    force_refresh: bool,
) -> Result<AiDailyHighlights, String> {
    let settings = db.get_settings()?;
    let cache_key = format!("daily_v5:{}:{}", profile_id, settings.ai_provider);

    if !force_refresh {
        if let Ok(Some(cached_json)) = db.get_ai_cache(&cache_key, 60 * 60 * 3) {
            if let Ok(parsed) = serde_json::from_str::<AiDailyHighlights>(&cached_json) {
                if !parsed.items.is_empty() {
                    return Ok(parsed);
                }
            }
        }
    }

    let now = Utc::now().timestamp();
    // Load rich real pools across all 3 content types (open discovery: empty search_terms)
    let live_pool = db.list_live_candidates_for_ai(profile_id, &[], 120)?;
    let vod_pool = db.list_vod_candidates_for_ai(profile_id, &[], 120)?;
    let series_pool = db.list_series_candidates_for_ai(profile_id, &[], 90)?;
    let history = db.list_continue_watching(profile_id, None).unwrap_or_default();

    // Extract preferred keywords from watch history to personalize recommendations
    let watched_titles: HashSet<String> = history
        .iter()
        .map(|h| clean_dedup_name(&h.title))
        .collect();
    let history_hints: Vec<String> = history
        .iter()
        .filter_map(|h| h.subtitle.as_deref())
        .flat_map(|s| s.split(&[',', '•', '/', '-'][..]))
        .map(|t| normalize_turkish(t.trim()))
        .filter(|t| t.len() >= 4 && t.parse::<u32>().is_err())
        .take(10)
        .collect();

    // Build lookup maps for remote AI grounding
    let mut live_map: HashMap<String, (&Channel, &Option<EpgProgram>, &Option<String>)> = HashMap::new();
    for (ch, ep, cn) in &live_pool {
        live_map.insert(ch.id.clone(), (ch, ep, cn));
    }
    let mut vod_map: HashMap<String, (&VodItem, &Option<String>)> = HashMap::new();
    for (v, cn) in &vod_pool {
        vod_map.insert(v.id.clone(), (v, cn));
    }
    let mut series_map: HashMap<String, (&SeriesItem, &Option<String>)> = HashMap::new();
    for (s, cn) in &series_pool {
        series_map.insert(s.id.clone(), (s, cn));
    }

    // Score live channels: prefer active EPG + favorites + timeshift + sports/cinema
    let mut best_live: Vec<(i32, &Channel, &Option<EpgProgram>, &Option<String>)> = live_pool
        .iter()
        .map(|(ch, ep, cn)| {
            let mut sc = 0;
            if let Some(p) = ep {
                sc += 35;
                if p.description.as_deref().map(|d| !d.is_empty()).unwrap_or(false) {
                    sc += 8;
                }
            }
            if ch.is_favorite {
                sc += 25;
            }
            if ch.tv_archive || ch.catchup_days > 0 {
                sc += 15;
            }
            let n = normalize_turkish(&ch.name);
            if n.contains("spor") || n.contains("bein") || n.contains("sinema") || n.contains("trt 1") || n.contains("show") || n.contains("atv") {
                sc += 12;
            }
            (sc, ch, ep, cn)
        })
        .collect();
    best_live.sort_by(|a, b| b.0.cmp(&a.0));

    // Score VOD movies: realistic IMDb (6.5..=9.6), recent year, poster present, history genre match, not already watched
    let mut best_vod: Vec<(i32, &VodItem, &Option<String>)> = vod_pool
        .iter()
        .filter(|(v, _)| !watched_titles.contains(&clean_dedup_name(&v.name)))
        .map(|(v, cn)| {
            let r = parse_rating(v.rating.as_deref());
            let y = parse_year(v.year.as_deref(), &v.name);
            let mut sc = 0;
            if (7.2..=9.5).contains(&r) {
                sc += 55 + ((r - 6.0) * 10.0) as i32;
            } else if (6.4..7.2).contains(&r) {
                sc += 35;
            } else if r >= 9.6 {
                // Penalize bogus 10.0 entries
                sc += 5;
            }
            if y >= 2025 {
                sc += 20;
            } else if y >= 2022 {
                sc += 14;
            } else if y >= 2018 {
                sc += 8;
            }
            if v.poster.as_deref().map(|p| !p.is_empty()).unwrap_or(false) {
                sc += 8;
            }
            if v.plot.as_deref().map(|p| p.len() > 30).unwrap_or(false) {
                sc += 8;
            }
            let g_norm = normalize_turkish(v.genre.as_deref().unwrap_or(""));
            if history_hints.iter().any(|h| !h.is_empty() && g_norm.contains(h.as_str())) {
                sc += 18;
            }
            (sc, v, cn)
        })
        .collect();
    best_vod.sort_by(|a, b| b.0.cmp(&a.0));

    // Score Series similarly
    let mut best_series: Vec<(i32, &SeriesItem, &Option<String>)> = series_pool
        .iter()
        .filter(|(s, _)| !watched_titles.contains(&clean_dedup_name(&s.name)))
        .map(|(s, cn)| {
            let r = parse_rating(s.rating.as_deref());
            let y = parse_year(s.year.as_deref(), &s.name);
            let mut sc = 0;
            if (7.4..=9.5).contains(&r) {
                sc += 55 + ((r - 6.0) * 10.0) as i32;
            } else if (6.5..7.4).contains(&r) {
                sc += 35;
            } else if r >= 9.6 {
                sc += 5;
            }
            if y >= 2024 {
                sc += 18;
            } else if y >= 2020 {
                sc += 10;
            }
            if s.poster.as_deref().map(|p| !p.is_empty()).unwrap_or(false) {
                sc += 8;
            }
            let g_norm = normalize_turkish(s.genre.as_deref().unwrap_or(""));
            if history_hints.iter().any(|h| !h.is_empty() && g_norm.contains(h.as_str())) {
                sc += 16;
            }
            (sc, s, cn)
        })
        .collect();
    best_series.sort_by(|a, b| b.0.cmp(&a.0));

    // The 1.5B Turkish model can pick from the alias list. The 0.5B fallback stays on the curator.
    if (settings.ai_provider == "local" || settings.ai_provider.trim().is_empty())
        && local_llm::using_turkish_model()
    {
        if let Ok(Some(highlights)) = tokio::time::timeout(
            std::time::Duration::from_millis(8000),
            curate_daily_with_local_llm(
                &best_live,
                &best_vod,
                &best_series,
                &history,
                force_refresh,
                now,
            ),
        )
        .await
        {
            if let Ok(s) = serde_json::to_string(&highlights) {
                let _ = db.set_ai_cache(&cache_key, &s);
            }
            return Ok(highlights);
        }
    }

    // If Remote AI (Gemini/Ollama/OpenAI/OpenRouter) is configured, let it curate the best 5!
    if has_remote_config(&settings) {
        let live_ctx: Vec<Value> = best_live
            .iter()
            .take(10)
            .map(|(_, ch, ep, cn)| {
                json!({
                    "id": ch.id,
                    "name": ch.name,
                    "category": cn.as_deref().unwrap_or(""),
                    "now": ep.as_ref().map(|p| p.title.as_str()).unwrap_or("")
                })
            })
            .collect();
        let vod_ctx: Vec<Value> = best_vod
            .iter()
            .take(15)
            .map(|(_, v, cn)| {
                json!({
                    "id": v.id,
                    "name": v.name,
                    "year": v.year.as_deref().unwrap_or(""),
                    "rating": v.rating.as_deref().unwrap_or(""),
                    "genre": v.genre.as_deref().unwrap_or(""),
                    "category": cn.as_deref().unwrap_or("")
                })
            })
            .collect();
        let series_ctx: Vec<Value> = best_series
            .iter()
            .take(12)
            .map(|(_, s, cn)| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "year": s.year.as_deref().unwrap_or(""),
                    "rating": s.rating.as_deref().unwrap_or(""),
                    "genre": s.genre.as_deref().unwrap_or(""),
                    "category": cn.as_deref().unwrap_or("")
                })
            })
            .collect();
        let hist_ctx: Vec<String> = history.iter().take(6).map(|h| h.title.clone()).collect();

        let sys = "Sen Flux IPTV Player'ın kişisel küratör yapay zekasısın. \
Verilen gerçek listeden kullanıcıya bugün için ÇEŞİTLİ ve GERÇEKTEN KALİTELİ 5 öneri seç (1 canlı kanal, 2 farklı türde film, 2 farklı türde dizi). \
Yanıtı SADECE JSON olarak ver: \
{\"reply\": \"Samimi, doğal 1 cümle Türkçe kürasyon başlığı\", \
\"recommendations\": [{\"kind\": \"live\"|\"vod\"|\"series\", \"id\": \"<gerçek id>\", \"reason\": \"Kısa, ikna edici Türkçe neden (4-8 kelime)\", \"badge\": \"Canlı TV / Film / Dizi / Öne Çıkan\"}]}";
        let usr = json!({
            "watchedHistory": hist_ctx,
            "liveChannels": live_ctx,
            "movies": vod_ctx,
            "series": series_ctx,
            "refreshSalt": now % 97
        })
        .to_string();

        if let Ok(val) = call_llm_json(&settings, sys, &usr).await {
            if let Ok(parsed) = serde_json::from_value::<LlmAssistantPayload>(val) {
                let mut items = Vec::new();
                let mut dedup: HashSet<(String, String)> = HashSet::new();
                for r in parsed.recommendations.unwrap_or_default().into_iter().take(5) {
                    match r.kind.as_str() {
                        "live" => {
                            if let Some((ch, ep, cn)) = live_map.get(&r.id) {
                                if dedup.insert(("live".into(), clean_dedup_name(&ch.name))) {
                                    items.push(AiRecommendation {
                                        kind: "live".into(),
                                        id: ch.id.clone(),
                                        name: ch.name.clone(),
                                        poster: ch.logo.clone(),
                                        subtitle: ep.as_ref().map(|p| format!("Şu an: {}", p.title)).or_else(|| (*cn).clone()),
                                        reason: r.reason.unwrap_or_else(|| "Şu an canlı yayında".into()),
                                        badge: r.badge.or_else(|| Some("Canlı TV".into())),
                                        rating: None,
                                        year: None,
                                        stream_url: Some(ch.stream_url.clone()),
                                    });
                                }
                            }
                        }
                        "vod" => {
                            if let Some((v, cn)) = vod_map.get(&r.id) {
                                if dedup.insert(("vod".into(), clean_dedup_name(&v.name))) {
                                    items.push(AiRecommendation {
                                        kind: "vod".into(),
                                        id: v.id.clone(),
                                        name: v.name.clone(),
                                        poster: v.poster.clone(),
                                        subtitle: v.genre.clone().or_else(|| (*cn).clone()),
                                        reason: r.reason.unwrap_or_else(|| "Yüksek puanlı film".into()),
                                        badge: r.badge.or_else(|| Some("Film".into())),
                                        rating: v.rating.clone().filter(|x| parse_rating(Some(x)) > 0.0),
                                        year: v.year.clone(),
                                        stream_url: Some(v.stream_url.clone()),
                                    });
                                }
                            }
                        }
                        "series" => {
                            if let Some((s, cn)) = series_map.get(&r.id) {
                                if dedup.insert(("series".into(), clean_dedup_name(&s.name))) {
                                    items.push(AiRecommendation {
                                        kind: "series".into(),
                                        id: s.id.clone(),
                                        name: s.name.clone(),
                                        poster: s.poster.clone(),
                                        subtitle: s.genre.clone().or_else(|| (*cn).clone()),
                                        reason: r.reason.unwrap_or_else(|| "Öne çıkan dizi".into()),
                                        badge: r.badge.or_else(|| Some("Dizi".into())),
                                        rating: s.rating.clone().filter(|x| parse_rating(Some(x)) > 0.0),
                                        year: s.year.clone(),
                                        stream_url: None,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if !items.is_empty() {
                    let highlights = AiDailyHighlights {
                        headline: parsed.reply.unwrap_or_else(|| {
                            "İzleme alışkanlıklarınız ve yüksek puanlı içeriklere göre bugünün özel seçkisi:".into()
                        }),
                        engine_label: provider_display_name(&settings),
                        generated_at: now,
                        items,
                    };
                    if let Ok(s) = serde_json::to_string(&highlights) {
                        let _ = db.set_ai_cache(&cache_key, &s);
                    }
                    return Ok(highlights);
                }
            }
        }
    }

    // ─── Local Smart 5-Slot Curator (Always Diverse, Rotates on Refresh!) ───
    // Rotate offset on force_refresh so clicking "Yenile" brings genuinely fresh picks
    let rot = if force_refresh { (now as usize) % 6 } else { 0 };
    let mut items: Vec<AiRecommendation> = Vec::new();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut used_genres: HashSet<String> = HashSet::new();

    // Slot 1: Best Live TV channel (with live EPG program if available)
    if !best_live.is_empty() {
        let start = rot % best_live.len().min(6).max(1);
        for (_, ch, ep, cn) in best_live.iter().cycle().skip(start).take(best_live.len()) {
            let key = clean_dedup_name(&ch.name);
            if seen_names.insert(key) {
                let reason = match ep {
                    Some(p) => format!("Şu an: {}", p.title),
                    None if ch.tv_archive || ch.catchup_days > 0 => "Geri sarılabilir canlı yayın".into(),
                    None if ch.is_favorite => "Favori canlı kanalınız".into(),
                    None => (*cn).clone().unwrap_or_else(|| "Öne çıkan canlı yayın".into()),
                };
                items.push(AiRecommendation {
                    kind: "live".into(),
                    id: ch.id.clone(),
                    name: ch.name.clone(),
                    poster: ch.logo.clone(),
                    subtitle: (*cn).clone(),
                    reason,
                    badge: Some(if ch.tv_archive || ch.catchup_days > 0 {
                        "Timeshift".into()
                    } else {
                        "Canlı TV".into()
                    }),
                    rating: None,
                    year: None,
                    stream_url: Some(ch.stream_url.clone()),
                });
                break;
            }
        }
    }

    // Slots 2 & 3: Top 2 Movies from distinct genres
    if !best_vod.is_empty() {
        let pool_len = best_vod.len().min(20);
        let start = (rot * 2) % pool_len.max(1);
        let mut added_vods = 0;
        for (_, v, cn) in best_vod.iter().take(pool_len).cycle().skip(start).take(pool_len) {
            if added_vods >= 2 {
                break;
            }
            let key = clean_dedup_name(&v.name);
            if !seen_names.insert(key) {
                continue;
            }
            let primary_genre = v
                .genre
                .as_deref()
                .and_then(|g| g.split(',').next())
                .map(|g| normalize_turkish(g.trim()))
                .unwrap_or_default();
            if added_vods > 0 && !primary_genre.is_empty() && used_genres.contains(&primary_genre) {
                continue;
            }
            if !primary_genre.is_empty() {
                used_genres.insert(primary_genre);
            }
            let r = parse_rating(v.rating.as_deref());
            let clean_rating = if (1.0..=9.7).contains(&r) {
                v.rating.clone()
            } else {
                None
            };
            let reason = match (v.genre.as_deref().filter(|s| !s.is_empty()), v.year.as_deref().filter(|s| !s.is_empty())) {
                (Some(g), Some(y)) => format!("{} • {}", g, y),
                (Some(g), None) => g.to_string(),
                (None, Some(y)) => format!("Öne çıkan film ({})", y),
                _ => (*cn).clone().unwrap_or_else(|| "Kataloğunuzdan seçildi".into()),
            };
            items.push(AiRecommendation {
                kind: "vod".into(),
                id: v.id.clone(),
                name: v.name.clone(),
                poster: v.poster.clone(),
                subtitle: (*cn).clone(),
                reason,
                badge: Some("Film".into()),
                rating: clean_rating,
                year: v.year.clone(),
                stream_url: Some(v.stream_url.clone()),
            });
            added_vods += 1;
        }
    }

    // Slots 4 & 5: Top 2 Series from distinct genres
    if !best_series.is_empty() {
        let pool_len = best_series.len().min(20);
        let start = (rot * 2) % pool_len.max(1);
        let mut added_ser = 0;
        for (_, s, cn) in best_series.iter().take(pool_len).cycle().skip(start).take(pool_len) {
            if added_ser >= 2 {
                break;
            }
            let key = clean_dedup_name(&s.name);
            if !seen_names.insert(key) {
                continue;
            }
            let primary_genre = s
                .genre
                .as_deref()
                .and_then(|g| g.split(',').next())
                .map(|g| normalize_turkish(g.trim()))
                .unwrap_or_default();
            if added_ser > 0 && !primary_genre.is_empty() && used_genres.contains(&primary_genre) {
                continue;
            }
            if !primary_genre.is_empty() {
                used_genres.insert(primary_genre);
            }
            let r = parse_rating(s.rating.as_deref());
            let clean_rating = if (1.0..=9.7).contains(&r) {
                s.rating.clone()
            } else {
                None
            };
            let reason = match (s.genre.as_deref().filter(|x| !x.is_empty()), s.year.as_deref().filter(|x| !x.is_empty())) {
                (Some(g), Some(y)) => format!("{} • {}", g, y),
                (Some(g), None) => g.to_string(),
                (None, Some(y)) => format!("Öne çıkan dizi ({})", y),
                _ => (*cn).clone().unwrap_or_else(|| "Popüler dizi seçimi".into()),
            };
            items.push(AiRecommendation {
                kind: "series".into(),
                id: s.id.clone(),
                name: s.name.clone(),
                poster: s.poster.clone(),
                subtitle: (*cn).clone(),
                reason,
                badge: Some("Dizi".into()),
                rating: clean_rating,
                year: s.year.clone(),
                stream_url: None,
            });
            added_ser += 1;
        }
    }

    let headline = if items.is_empty() {
        "Öneri üretmek için önce profilinizin kanallarını ve film/dizi listesini senkronize edin.".into()
    } else if !history_hints.is_empty() {
        format!(
            "İzleme geçmişiniz, aktif canlı yayınlar ve yüksek puanlı yapımlar arasından {} karma öneri seçildi.",
            items.len()
        )
    } else {
        format!(
            "Aktif canlı yayınlar ve kataloğunuzdaki en güçlü yapımlar arasından {} farklı öneri derlendi.",
            items.len()
        )
    };

    let highlights = AiDailyHighlights {
        headline,
        engine_label: "Yerel Akıllı Küratör".into(),
        generated_at: now,
        items,
    };

    if let Ok(s) = serde_json::to_string(&highlights) {
        let _ = db.set_ai_cache(&cache_key, &s);
    }

    Ok(highlights)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateProfileInput, VodItem};

    #[test]
    fn parses_turkish_movie_filter_intent() {
        let i = parse_turkish_intent("2024 sonrası 7.5+ puanlı gerilim filmi öner");
        assert_eq!(i.min_year, Some(2024));
        assert_eq!(i.min_rating, Some(7.5));
        assert!(i.wants_vod);
        assert!(i.tokens.contains(&"gerilim".to_string()));
        assert!(!i.wants_play_now);
    }

    #[test]
    fn bilim_kurgu_stays_one_genre() {
        let genres: Vec<&str> = "Aksiyon, Bilim-Kurgu"
            .split(&[',', '/', '|'][..])
            .map(str::trim)
            .filter(|part| part.len() >= 3)
            .collect();
        assert_eq!(genres, vec!["Aksiyon", "Bilim-Kurgu"]);
    }

    #[test]
    fn match_query_is_not_treated_as_open_command() {
        let sports = parse_turkish_intent("şu an hangi spor kanallarında canlı maç var?");
        assert!(!sports.wants_play_now);
        let open = parse_turkish_intent("trt 1 aç");
        assert!(open.wants_play_now);
        let movie = parse_turkish_intent("legend of the white dragon");
        assert!(!movie.wants_play_now);
    }

    #[test]
    fn open_ended_series_prompt_has_no_stray_tokens() {
        let i = parse_turkish_intent("Yüksek puanlı sürükleyici dizi öner");
        assert!(i.wants_series);
        assert_eq!(i.min_rating, Some(7.0));
        assert!(i.tokens.is_empty(), "Unexpected tokens: {:?}", i.tokens);
    }

    #[test]
    fn extracts_json_from_markdown_fence() {
        let raw = "```json\n{\"reply\":\"Merhaba\",\"recommendations\":[]}\n```";
        let extracted = extract_json_object(raw).unwrap();
        let val: Value = serde_json::from_str(&extracted).unwrap();
        assert_eq!(val["reply"], "Merhaba");
    }

    #[test]
    fn local_search_finds_exact_title_without_unrelated_high_rated_noise_and_dedups() {
        let tmp = std::env::temp_dir().join(format!("flux_ai_test_{}.sqlite", uuid::Uuid::new_v4()));
        let db = Database::open(tmp.clone()).unwrap();
        let prof = db
            .create_profile(CreateProfileInput {
                name: "Test".into(),
                source_type: "m3u_url".into(),
                server_url: None,
                username: None,
                password: None,
                m3u_url: Some("https://example.com/a.m3u".into()),
                epg_url: None,
                user_agent: None,
                epg_offset_minutes: Some(0),
                stream_format: Some("ts".into()),
            })
            .unwrap();

        let vods = vec![
            VodItem {
                id: "v1".into(),
                profile_id: prof.id.clone(),
                stream_id: "1".into(),
                name: "Fraggle Rock (2026)".into(),
                category_id: "c1".into(),
                poster: None,
                stream_url: "http://x/1.mp4".into(),
                container_ext: Some("mp4".into()),
                rating: Some("10".into()),
                year: Some("2026".into()),
                plot: Some("Musical kids show".into()),
                cast: None,
                director: None,
                genre: Some("Komedi, Aile".into()),
                duration: None,
                added_at: None,
                is_favorite: false,
                is_watched: false,
                progress_sec: None,
                duration_sec: None,
            },
            VodItem {
                id: "v2".into(),
                profile_id: prof.id.clone(),
                stream_id: "2".into(),
                name: "Superman (2025)".into(),
                category_id: "c1".into(),
                poster: None,
                stream_url: "http://x/2.mp4".into(),
                container_ext: Some("mp4".into()),
                rating: Some("7.8".into()),
                year: Some("2025".into()),
                plot: Some("Clark Kent saves Metropolis".into()),
                cast: None,
                director: None,
                genre: Some("Aksiyon, Bilim Kurgu".into()),
                duration: None,
                added_at: None,
                is_favorite: false,
                is_watched: false,
                progress_sec: None,
                duration_sec: None,
            },
            VodItem {
                id: "v3".into(),
                profile_id: prof.id.clone(),
                stream_id: "3".into(),
                name: "Superman (2025)".into(),
                category_id: "c2".into(),
                poster: None,
                stream_url: "http://x/3.mp4".into(),
                container_ext: Some("mp4".into()),
                rating: Some("7.8".into()),
                year: Some("2025".into()),
                plot: None,
                cast: None,
                director: None,
                genre: Some("Action".into()),
                duration: None,
                added_at: None,
                is_favorite: false,
                is_watched: false,
                progress_sec: None,
                duration_sec: None,
            },
        ];
        db.replace_profile_content(&prof.id, &[], &[], &vods, &[])
            .unwrap();

        let rt = tokio::runtime::Runtime::new().unwrap();
        let res = rt
            .block_on(run_assistant_query(&db, &prof.id, "superman"))
            .unwrap();
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(res.recommendations.len(), 1);
        assert_eq!(res.recommendations[0].name, "Superman (2025)");
        assert!(res.action.is_none(), "movie search should stay on the result list");
    }

    #[test]
    fn title_search_keeps_the_named_movie_and_drops_shared_word_noise() {
        let intent = parse_turkish_intent("akbaba kahramanlar efsanesi");
        assert_eq!(
            intent.tokens,
            vec![
                "akbaba".to_string(),
                "kahramanlar".to_string(),
                "efsanesi".to_string()
            ]
        );
        let expanded = expand_semantic_terms(&intent.tokens, false);
        assert!(
            !expanded.iter().any(|term| term == "avengers" || term == "marvel"),
            "title words must not expand into superhero synonyms: {expanded:?}"
        );

        let tmp = std::env::temp_dir().join(format!("flux_ai_title_{}.sqlite", uuid::Uuid::new_v4()));
        let db = Database::open(tmp.clone()).unwrap();
        let prof = db
            .create_profile(CreateProfileInput {
                name: "Test".into(),
                source_type: "m3u_url".into(),
                server_url: None,
                username: None,
                password: None,
                m3u_url: Some("https://example.com/a.m3u".into()),
                epg_url: None,
                user_agent: None,
                epg_offset_minutes: Some(0),
                stream_format: Some("ts".into()),
            })
            .unwrap();

        let vod = |id: &str, name: &str, plot: &str, rating: &str| VodItem {
            id: id.into(),
            profile_id: prof.id.clone(),
            stream_id: id.into(),
            name: name.into(),
            category_id: "c1".into(),
            poster: None,
            stream_url: format!("http://x/{id}.mp4"),
            container_ext: Some("mp4".into()),
            rating: Some(rating.into()),
            year: Some("2025".into()),
            plot: Some(plot.into()),
            cast: None,
            director: None,
            genre: Some("Dram".into()),
            duration: None,
            added_at: None,
            is_favorite: false,
            is_watched: false,
            progress_sec: None,
            duration_sec: None,
        };
        let vods = vec![
            vod(
                "v1",
                "Akbaba Kahramanlar Efsanesi (2025)",
                "Bir kasaba hikayesi",
                "7.1",
            ),
            vod(
                "v2",
                "Avengers: Endgame (2019)",
                "Dünyanın kahramanlar ekibi son savaşa girer",
                "8.2",
            ),
            vod(
                "v3",
                "Avengers Endgame (2019)",
                "Kahramanlar yeniden toplanır",
                "8.2",
            ),
        ];
        let series = vec![SeriesItem {
            id: "s1".into(),
            profile_id: prof.id.clone(),
            series_id: "9".into(),
            name: "Ronaldinho Efsanesi (2026)".into(),
            category_id: "c2".into(),
            poster: None,
            rating: Some("8.0".into()),
            year: Some("2026".into()),
            plot: Some("Bir futbol efsanesi".into()),
            cast: None,
            director: None,
            genre: Some("Belgesel".into()),
            last_modified: None,
            is_favorite: false,
            progress_sec: None,
            duration_sec: None,
            continue_label: None,
        }];
        db.replace_profile_content(&prof.id, &[], &[], &vods, &series)
            .unwrap();

        let rt = tokio::runtime::Runtime::new().unwrap();
        let res = rt
            .block_on(run_assistant_query(
                &db,
                &prof.id,
                "akbaba kahramanlar efsanesi",
            ))
            .unwrap();
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(res.recommendations.len(), 1, "{:?}", res.recommendations.iter().map(|r| &r.name).collect::<Vec<_>>());
        assert_eq!(res.recommendations[0].name, "Akbaba Kahramanlar Efsanesi (2025)");
        assert!(res.action.is_none());
    }

    #[test]
    fn parses_turkish_mood_and_volume_shortcuts() {
        let mood = parse_turkish_intent("ağlatan duygusal bir yerli film öner");
        assert!(mood.wants_vod);
        assert!(mood.tokens.contains(&"dram".to_string()));
        let expanded = expand_semantic_terms(&mood.tokens, false);
        assert!(expanded.contains(&"drama".to_string()));
        assert!(expanded.contains(&"turk".to_string()));

        let quiet = parse_turkish_intent("sesi kıs");
        assert_eq!(quiet.volume_target, Some(30.0));
        let mute = parse_turkish_intent("sesi sessize al");
        assert_eq!(mute.volume_target, Some(0.0));
    }
}
