use crate::models::{
    AppSettings, BackupData, Category, Channel, CreateProfileInput, EpgGridRow, EpgProgram,
    HiddenCategoryEntry, Profile, ProfileStats, SaveWatchProgressInput, SeriesItem,
    UpdateProfileInput, VodItem, WatchProgress, XtreamAccountInfo,
};
use chrono::Utc;
use rusqlite::functions::FunctionFlags;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use uuid::Uuid;

pub fn normalize_turkish(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            'İ' | 'I' | 'ı' | 'i' => out.push('i'),
            'Ş' | 'ş' => out.push('s'),
            'Ğ' | 'ğ' => out.push('g'),
            'Ü' | 'ü' => out.push('u'),
            'Ö' | 'ö' => out.push('o'),
            'Ç' | 'ç' => out.push('c'),
            other => {
                for lc in other.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
    out
}

fn vod_dedup_clause(category_scoped: bool) -> String {
    let category = if category_scoped {
        " AND v2.category_id = v.category_id"
    } else {
        ""
    };
    format!(
        " AND v.id = (
            SELECT v2.id FROM vod_items v2
            WHERE v2.profile_id = v.profile_id
              AND v2.name_norm = v.name_norm
              AND IFNULL(v2.year, '') = IFNULL(v.year, '')
              {category}
            ORDER BY v2.is_favorite DESC,
                     CASE WHEN IFNULL(v2.poster, '') = '' THEN 1 ELSE 0 END,
                     CAST(COALESCE(v2.added_at, '0') AS INTEGER) DESC,
                     v2.id ASC
            LIMIT 1
        )"
    )
}

fn series_dedup_clause(outer: &str, category_scoped: bool) -> String {
    let category = if category_scoped {
        format!(" AND s2.category_id = {outer}.category_id")
    } else {
        String::new()
    };
    format!(
        " AND {outer}.id = (
            SELECT s2.id FROM series_items s2
            WHERE s2.profile_id = {outer}.profile_id
              AND s2.name_norm = {outer}.name_norm
              AND IFNULL(s2.year, '') = IFNULL({outer}.year, '')
              {category}
            ORDER BY s2.is_favorite DESC,
                     CASE WHEN IFNULL(s2.poster, '') = '' THEN 1 ELSE 0 END,
                     CAST(COALESCE(s2.last_modified, '0') AS INTEGER) DESC,
                     s2.id ASC
            LIMIT 1
        )"
    )
}

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(db_path: PathBuf) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|_| "Veritabanı klasörü oluşturulamadı.".to_string())?;
        }
        let conn = Connection::open(db_path)
            .map_err(|_| "Yerel veritabanı açılamadı.".to_string())?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA cache_size = -32000;
            PRAGMA temp_store = MEMORY;
            PRAGMA mmap_size = 134217728;
            ",
        )
        .map_err(|_| "Veritabanı yapılandırma hatası.".to_string())?;

        conn.create_scalar_function(
            "tr_norm",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                let s: String = ctx.get(0)?;
                Ok(normalize_turkish(&s))
            },
        )
        .map_err(|_| "Türkçe arama fonksiyonu kaydedilemedi.".to_string())?;

        // Single-pass multi-term Turkish matcher: avoids invoking tr_norm() 5x * 12 terms
        // per row (which allocated ~1M Strings across 17k VODs while holding the DB lock).
        conn.create_scalar_function(
            "tr_match_any",
            3,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                let already_norm: String = ctx.get(0)?;
                let extra_raw: String = ctx.get(1)?;
                let needles: String = ctx.get(2)?;
                if needles.is_empty() {
                    return Ok(0i64);
                }
                if !already_norm.is_empty()
                    && needles
                        .split('\x1f')
                        .any(|n| !n.is_empty() && already_norm.contains(n))
                {
                    return Ok(1i64);
                }
                if extra_raw.is_empty() {
                    return Ok(0i64);
                }
                let norm_extra = normalize_turkish(&extra_raw);
                let matched = needles
                    .split('\x1f')
                    .any(|n| !n.is_empty() && norm_extra.contains(n));
                Ok(if matched { 1i64 } else { 0i64 })
            },
        )
        .map_err(|_| "Türkçe çoklu arama fonksiyonu kaydedilemedi.".to_string())?;

        let db = Self {
            conn: Mutex::new(conn),
        };
        db.init_schema()?;
        Ok(db)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS profiles (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                source_type TEXT NOT NULL,
                server_url TEXT,
                username TEXT,
                password TEXT,
                m3u_url TEXT,
                epg_url TEXT,
                user_agent TEXT NOT NULL DEFAULT 'FluxIPTV/1.0',
                epg_offset_minutes INTEGER NOT NULL DEFAULT 0,
                stream_format TEXT NOT NULL DEFAULT 'ts',
                account_info_json TEXT,
                last_synced_at INTEGER,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS categories (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                category_id TEXT NOT NULL,
                name TEXT NOT NULL,
                kind TEXT NOT NULL,
                sort_order INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_categories_profile_kind
                ON categories(profile_id, kind);

            CREATE TABLE IF NOT EXISTS channels (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                stream_id TEXT NOT NULL,
                name TEXT NOT NULL,
                category_id TEXT NOT NULL,
                logo TEXT,
                stream_url TEXT NOT NULL,
                epg_channel_id TEXT,
                tv_archive INTEGER NOT NULL DEFAULT 0,
                tv_archive_duration INTEGER NOT NULL DEFAULT 0,
                catchup_type TEXT,
                catchup_source TEXT,
                catchup_days INTEGER NOT NULL DEFAULT 0,
                is_favorite INTEGER NOT NULL DEFAULT 0,
                num INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_channels_profile_cat
                ON channels(profile_id, category_id);
            CREATE INDEX IF NOT EXISTS idx_channels_profile_num
                ON channels(profile_id, num, name);
            CREATE INDEX IF NOT EXISTS idx_channels_profile_archive
                ON channels(profile_id, tv_archive);
            CREATE INDEX IF NOT EXISTS idx_channels_epg_id
                ON channels(profile_id, epg_channel_id);

            CREATE TABLE IF NOT EXISTS vod_items (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                stream_id TEXT NOT NULL,
                name TEXT NOT NULL,
                category_id TEXT NOT NULL,
                poster TEXT,
                stream_url TEXT NOT NULL,
                container_ext TEXT,
                rating TEXT,
                year TEXT,
                plot TEXT,
                cast_members TEXT,
                director TEXT,
                genre TEXT,
                duration TEXT,
                added_at TEXT,
                is_favorite INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_vod_profile_cat
                ON vod_items(profile_id, category_id);

            CREATE TABLE IF NOT EXISTS series_items (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                series_id TEXT NOT NULL,
                name TEXT NOT NULL,
                category_id TEXT NOT NULL,
                poster TEXT,
                rating TEXT,
                year TEXT,
                plot TEXT,
                cast_members TEXT,
                director TEXT,
                genre TEXT,
                last_modified TEXT,
                is_favorite INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_series_profile_cat
                ON series_items(profile_id, category_id);

            CREATE TABLE IF NOT EXISTS epg_programs (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                channel_epg_id TEXT NOT NULL,
                stream_id TEXT,
                title TEXT NOT NULL,
                description TEXT,
                start_ts INTEGER NOT NULL,
                end_ts INTEGER NOT NULL,
                has_archive INTEGER NOT NULL DEFAULT 0,
                lang TEXT,
                FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_epg_channel_time
                ON epg_programs(profile_id, channel_epg_id, start_ts, end_ts);
            CREATE INDEX IF NOT EXISTS idx_epg_stream_time
                ON epg_programs(profile_id, stream_id, start_ts, end_ts);
            CREATE INDEX IF NOT EXISTS idx_epg_profile_time
                ON epg_programs(profile_id, start_ts, end_ts);

            CREATE TABLE IF NOT EXISTS watch_progress (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                item_type TEXT NOT NULL,
                item_id TEXT NOT NULL,
                series_id TEXT,
                title TEXT NOT NULL,
                subtitle TEXT,
                poster TEXT,
                stream_url TEXT NOT NULL,
                position_sec REAL NOT NULL DEFAULT 0,
                duration_sec REAL NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL,
                UNIQUE(profile_id, item_type, item_id),
                FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_watch_progress_updated
                ON watch_progress(profile_id, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_watch_progress_lookup
                ON watch_progress(profile_id, item_type, item_id);

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS watched_items (
                id TEXT PRIMARY KEY,
                profile_id TEXT NOT NULL,
                item_type TEXT NOT NULL,
                item_id TEXT NOT NULL,
                watched_at INTEGER NOT NULL,
                UNIQUE(profile_id, item_type, item_id),
                FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_watched_lookup
                ON watched_items(profile_id, item_type, item_id);

            CREATE TABLE IF NOT EXISTS hidden_categories (
                profile_id TEXT NOT NULL,
                kind TEXT NOT NULL,
                category_id TEXT NOT NULL,
                PRIMARY KEY (profile_id, kind, category_id),
                FOREIGN KEY (profile_id) REFERENCES profiles(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS ai_cache (
                cache_key TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            ",
        )
        .map_err(|_| "Veritabanı tabloları oluşturulamadı.".to_string())?;
        Self::ensure_search_columns(&conn)?;
        Self::migrate_default_user_agent(&conn)?;
        self.collapse_duplicate_progress(&conn)?;
        Ok(())
    }

    fn migrate_default_user_agent(conn: &rusqlite::Connection) -> Result<(), String> {
        let flux_ua = crate::stream_bridge::DEFAULT_FLUX_USER_AGENT;

        // Always keep Flux's own User-Agent synced with the running app version across upgrades.
        let _ = conn.execute(
            "UPDATE profiles SET user_agent = ?1 WHERE user_agent LIKE 'Flux IPTV Player/%' OR user_agent LIKE 'FluxIPTV/1.0%' OR trim(user_agent) = ''",
            params![flux_ua],
        );

        let already: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = '_migrated_flux_ua_v1'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        const LEGACY_CHROME_UA: &str =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

        if already.is_none() {
            let _ = conn.execute(
                "UPDATE profiles SET user_agent = ?1 WHERE user_agent = ?2",
                params![flux_ua, LEGACY_CHROME_UA],
            );
        }

        if let Ok(Some(raw)) = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()
        {
            if let Ok(mut settings) = serde_json::from_str::<AppSettings>(&raw) {
                let is_flux_ua = settings.default_user_agent.starts_with("Flux IPTV Player/")
                    || settings.default_user_agent.starts_with("FluxIPTV/1.0")
                    || settings.default_user_agent.trim().is_empty();
                let is_legacy_first_run =
                    already.is_none() && settings.default_user_agent == LEGACY_CHROME_UA;
                if (is_flux_ua || is_legacy_first_run) && settings.default_user_agent != flux_ua {
                    settings.default_user_agent = flux_ua.to_string();
                    if let Ok(updated) = serde_json::to_string(&settings) {
                        let _ = conn.execute(
                            "UPDATE settings SET value = ?1 WHERE key = 'app_settings'",
                            params![updated],
                        );
                    }
                }
            }
        }

        if already.is_none() {
            let _ = conn.execute(
                "INSERT INTO settings (key, value) VALUES ('_migrated_flux_ua_v1', '1')
                 ON CONFLICT(key) DO UPDATE SET value = '1'",
                [],
            );
        }
        Ok(())
    }

    fn ensure_search_columns(conn: &rusqlite::Connection) -> Result<(), String> {
        for table in ["channels", "vod_items", "series_items"] {
            let mut stmt = conn
                .prepare(&format!("PRAGMA table_info({table})"))
                .map_err(|e| e.to_string())?;
            let has_norm = stmt
                .query_map([], |row| row.get::<_, String>(1))
                .map_err(|e| e.to_string())?
                .filter_map(Result::ok)
                .any(|name| name == "name_norm");
            if !has_norm {
                conn.execute(
                    &format!("ALTER TABLE {table} ADD COLUMN name_norm TEXT"),
                    [],
                )
                .map_err(|e| e.to_string())?;
            }
            conn.execute(
                &format!(
                    "UPDATE {table} SET name_norm = tr_norm(name) WHERE name_norm IS NULL OR name_norm = ''"
                ),
                [],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                &format!(
                    "CREATE INDEX IF NOT EXISTS idx_{table}_profile_name_norm ON {table}(profile_id, name_norm)"
                ),
                [],
            )
            .map_err(|e| e.to_string())?;
        }
        conn.execute_batch(
            "
            CREATE INDEX IF NOT EXISTS idx_vod_profile_norm_year
                ON vod_items(profile_id, name_norm, year);
            CREATE INDEX IF NOT EXISTS idx_vod_profile_cat_norm_year
                ON vod_items(profile_id, category_id, name_norm, year);
            CREATE INDEX IF NOT EXISTS idx_series_profile_norm_year
                ON series_items(profile_id, name_norm, year);
            CREATE INDEX IF NOT EXISTS idx_series_profile_cat_norm_year
                ON series_items(profile_id, category_id, name_norm, year);
            ",
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ─── Profiles ───────────────────────────────────────────────────────────

    pub fn list_profiles(&self) -> Result<Vec<Profile>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, source_type, server_url, username, password, m3u_url,
                        epg_url, user_agent, epg_offset_minutes, stream_format,
                        account_info_json, last_synced_at, created_at
                 FROM profiles ORDER BY created_at DESC",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map([], |row| {
                let acct_json: Option<String> = row.get(11)?;
                let account_info = acct_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<XtreamAccountInfo>(s).ok());
                Ok(Profile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    source_type: row.get(2)?,
                    server_url: row.get(3)?,
                    username: row.get(4)?,
                    password: row.get(5)?,
                    m3u_url: row.get(6)?,
                    epg_url: row.get(7)?,
                    user_agent: row.get(8)?,
                    epg_offset_minutes: row.get(9)?,
                    stream_format: row.get(10)?,
                    account_info,
                    last_synced_at: row.get(12)?,
                    created_at: row.get(13)?,
                })
            })
            .map_err(|e| e.to_string())?;

        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn get_profile(&self, profile_id: &str) -> Result<Profile, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, name, source_type, server_url, username, password, m3u_url,
                    epg_url, user_agent, epg_offset_minutes, stream_format,
                    account_info_json, last_synced_at, created_at
             FROM profiles WHERE id = ?1",
            params![profile_id],
            |row| {
                let acct_json: Option<String> = row.get(11)?;
                let account_info = acct_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<XtreamAccountInfo>(s).ok());
                Ok(Profile {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    source_type: row.get(2)?,
                    server_url: row.get(3)?,
                    username: row.get(4)?,
                    password: row.get(5)?,
                    m3u_url: row.get(6)?,
                    epg_url: row.get(7)?,
                    user_agent: row.get(8)?,
                    epg_offset_minutes: row.get(9)?,
                    stream_format: row.get(10)?,
                    account_info,
                    last_synced_at: row.get(12)?,
                    created_at: row.get(13)?,
                })
            },
        )
        .map_err(|_| "Seçili profil bulunamadı.".to_string())
    }

    pub fn create_profile(&self, input: CreateProfileInput) -> Result<Profile, String> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let user_agent = input
            .user_agent
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| crate::stream_bridge::DEFAULT_FLUX_USER_AGENT.to_string());
        let stream_format = input
            .stream_format
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "ts".to_string());
        let epg_offset_minutes = input.epg_offset_minutes.unwrap_or(0);

        let clean_server = input
            .server_url
            .map(|u| u.trim().trim_end_matches('/').to_string());

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO profiles (
                id, name, source_type, server_url, username, password, m3u_url,
                epg_url, user_agent, epg_offset_minutes, stream_format, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id,
                input.name.trim(),
                input.source_type,
                clean_server,
                input.username.map(|s| s.trim().to_string()),
                input.password.map(|s| s.trim().to_string()),
                input.m3u_url.map(|s| s.trim().to_string()),
                input.epg_url.map(|s| s.trim().to_string()),
                user_agent,
                epg_offset_minutes,
                stream_format,
                now
            ],
        )
        .map_err(|_| "Profil kaydedilemedi.".to_string())?;
        drop(conn);
        self.get_profile(&id)
    }

    pub fn update_profile_sync_meta(
        &self,
        profile_id: &str,
        account_info: Option<&XtreamAccountInfo>,
        detected_epg_url: Option<&str>,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().timestamp();
        let acct_json = account_info
            .map(|a| serde_json::to_string(a).unwrap_or_default());

        conn.execute(
            "UPDATE profiles
             SET last_synced_at = ?1,
                 account_info_json = COALESCE(?2, account_info_json),
                 epg_url = CASE WHEN (epg_url IS NULL OR epg_url = '') THEN COALESCE(?3, epg_url) ELSE epg_url END
             WHERE id = ?4",
            params![now, acct_json, detected_epg_url, profile_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn update_profile(&self, input: UpdateProfileInput) -> Result<Profile, String> {
        let user_agent = input
            .user_agent
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| crate::stream_bridge::DEFAULT_FLUX_USER_AGENT.to_string());
        let stream_format = input
            .stream_format
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "ts".to_string());
        let epg_offset_minutes = input.epg_offset_minutes.unwrap_or(0);
        let clean_server = input
            .server_url
            .map(|u| u.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty());

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE profiles SET
                name = ?1,
                source_type = ?2,
                server_url = ?3,
                username = ?4,
                password = ?5,
                m3u_url = ?6,
                epg_url = ?7,
                user_agent = ?8,
                epg_offset_minutes = ?9,
                stream_format = ?10
             WHERE id = ?11",
            params![
                input.name.trim(),
                input.source_type,
                clean_server,
                input.username.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                input.password.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                input.m3u_url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                input.epg_url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                user_agent,
                epg_offset_minutes,
                stream_format,
                input.id
            ],
        )
        .map_err(|_| "Profil bilgileri güncellenemedi.".to_string())?;
        drop(conn);
        self.get_profile(&input.id)
    }

    pub fn update_profile_server_url(
        &self,
        profile_id: &str,
        server_url: &str,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE profiles SET server_url = ?1 WHERE id = ?2",
            params![server_url, profile_id],
        )
        .map_err(|_| "Sunucu adresi güncellenemedi.".to_string())?;
        Ok(())
    }

    pub fn update_profile_offset(&self, profile_id: &str, offset_minutes: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE profiles SET epg_offset_minutes = ?1 WHERE id = ?2",
            params![offset_minutes, profile_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_profile(&self, profile_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM profiles WHERE id = ?1", params![profile_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ─── Bulk Content Replace (Preserving Favorites!) ────────────────────────

    pub fn replace_profile_content(
        &self,
        profile_id: &str,
        categories: &[Category],
        channels: &[Channel],
        vods: &[VodItem],
        series: &[SeriesItem],
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        // Preserve favorites before refresh
        let fav_channels: std::collections::HashSet<String> = {
            let mut stmt = tx
                .prepare("SELECT stream_id FROM channels WHERE profile_id = ?1 AND is_favorite = 1")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![profile_id], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.filter_map(Result::ok).collect()
        };
        let fav_vods: std::collections::HashSet<String> = {
            let mut stmt = tx
                .prepare("SELECT stream_id FROM vod_items WHERE profile_id = ?1 AND is_favorite = 1")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![profile_id], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.filter_map(Result::ok).collect()
        };
        let fav_series: std::collections::HashSet<String> = {
            let mut stmt = tx
                .prepare("SELECT series_id FROM series_items WHERE profile_id = ?1 AND is_favorite = 1")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![profile_id], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            rows.filter_map(Result::ok).collect()
        };

        tx.execute("DELETE FROM categories WHERE profile_id = ?1", params![profile_id])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM channels WHERE profile_id = ?1", params![profile_id])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM vod_items WHERE profile_id = ?1", params![profile_id])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM series_items WHERE profile_id = ?1", params![profile_id])
            .map_err(|e| e.to_string())?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO categories (id, profile_id, category_id, name, kind, sort_order)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(|e| e.to_string())?;
            for c in categories {
                stmt.execute(params![
                    c.id,
                    profile_id,
                    c.category_id,
                    c.name,
                    c.kind,
                    c.sort_order
                ])
                .map_err(|e| e.to_string())?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO channels (
                        id, profile_id, stream_id, name, category_id, logo, stream_url,
                        epg_channel_id, tv_archive, tv_archive_duration, catchup_type,
                        catchup_source, catchup_days, is_favorite, num, name_norm
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                )
                .map_err(|e| e.to_string())?;
            for ch in channels {
                let is_fav = if ch.is_favorite || fav_channels.contains(&ch.stream_id) {
                    1
                } else {
                    0
                };
                stmt.execute(params![
                    ch.id,
                    profile_id,
                    ch.stream_id,
                    ch.name,
                    ch.category_id,
                    ch.logo,
                    ch.stream_url,
                    ch.epg_channel_id,
                    if ch.tv_archive { 1 } else { 0 },
                    ch.tv_archive_duration,
                    ch.catchup_type,
                    ch.catchup_source,
                    ch.catchup_days,
                    is_fav,
                    ch.num,
                    normalize_turkish(&ch.name)
                ])
                .map_err(|e| e.to_string())?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO vod_items (
                        id, profile_id, stream_id, name, category_id, poster, stream_url,
                        container_ext, rating, year, plot, cast_members, director, genre,
                        duration, added_at, is_favorite, name_norm
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                )
                .map_err(|e| e.to_string())?;
            for v in vods {
                let is_fav = if v.is_favorite || fav_vods.contains(&v.stream_id) {
                    1
                } else {
                    0
                };
                stmt.execute(params![
                    v.id,
                    profile_id,
                    v.stream_id,
                    v.name,
                    v.category_id,
                    v.poster,
                    v.stream_url,
                    v.container_ext,
                    v.rating,
                    v.year,
                    v.plot,
                    v.cast,
                    v.director,
                    v.genre,
                    v.duration,
                    v.added_at,
                    is_fav,
                    normalize_turkish(&v.name)
                ])
                .map_err(|e| e.to_string())?;
            }
        }

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO series_items (
                        id, profile_id, series_id, name, category_id, poster, rating,
                        year, plot, cast_members, director, genre, last_modified, is_favorite, name_norm
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                )
                .map_err(|e| e.to_string())?;
            for s in series {
                let is_fav = if s.is_favorite || fav_series.contains(&s.series_id) {
                    1
                } else {
                    0
                };
                stmt.execute(params![
                    s.id,
                    profile_id,
                    s.series_id,
                    s.name,
                    s.category_id,
                    s.poster,
                    s.rating,
                    s.year,
                    s.plot,
                    s.cast,
                    s.director,
                    s.genre,
                    s.last_modified,
                    is_fav,
                    normalize_turkish(&s.name)
                ])
                .map_err(|e| e.to_string())?;
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    // ─── Categories & Channels ──────────────────────────────────────────────

    pub fn get_profile_stats(&self, profile_id: &str) -> Result<ProfileStats, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let live_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM channels WHERE profile_id = ?1",
                params![profile_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let timeshift_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM channels WHERE profile_id = ?1 AND (tv_archive = 1 OR catchup_days > 0 OR catchup_type IS NOT NULL)",
                params![profile_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let vod_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM vod_items WHERE profile_id = ?1",
                params![profile_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let series_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM series_items WHERE profile_id = ?1",
                params![profile_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        Ok(ProfileStats {
            live_count,
            timeshift_count,
            vod_count,
            series_count,
        })
    }

    pub fn list_categories(&self, profile_id: &str, kind: &str) -> Result<Vec<Category>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut counts: HashMap<String, i64> = HashMap::new();
        let count_table = match kind {
            "live" => Some("channels"),
            "vod" => Some("vod_items"),
            "series" => Some("series_items"),
            _ => None,
        };
        if let Some(table) = count_table {
            let mut cstmt = conn
                .prepare(&format!(
                    "SELECT category_id, COUNT(*) FROM {table} WHERE profile_id = ?1 GROUP BY category_id"
                ))
                .map_err(|e| e.to_string())?;
            let crows = cstmt
                .query_map(params![profile_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                })
                .map_err(|e| e.to_string())?;
            for pair in crows.flatten() {
                counts.insert(pair.0, pair.1);
            }
        }
        let mut stmt = conn
            .prepare(
                "SELECT id, profile_id, category_id, name, kind, sort_order
                 FROM categories
                 WHERE profile_id = ?1 AND kind = ?2
                 ORDER BY sort_order ASC, name ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![profile_id, kind], |row| {
                let category_id: String = row.get(2)?;
                let item_count = *counts.get(&category_id).unwrap_or(&0);
                Ok(Category {
                    id: row.get(0)?,
                    profile_id: row.get(1)?,
                    category_id,
                    name: row.get(3)?,
                    kind: row.get(4)?,
                    sort_order: row.get(5)?,
                    item_count,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn list_channels(
        &self,
        profile_id: &str,
        category_id: Option<&str>,
        search: Option<&str>,
        only_favorites: bool,
        only_catchup: bool,
    ) -> Result<Vec<Channel>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut sql = String::from(
            "SELECT id, profile_id, stream_id, name, category_id, logo, stream_url,
                    epg_channel_id, tv_archive, tv_archive_duration, catchup_type,
                    catchup_source, catchup_days, is_favorite, num
             FROM channels WHERE profile_id = ?1",
        );

        let mut bind_values: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(profile_id.to_string())];
        if let Some(cat) = category_id {
            if !cat.is_empty() && cat != "ALL" {
                bind_values.push(Box::new(cat.to_string()));
                sql.push_str(&format!(" AND category_id = ?{}", bind_values.len()));
            }
        }
        if let Some(q) = search {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                bind_values.push(Box::new(format!("%{}%", normalize_turkish(trimmed))));
                sql.push_str(&format!(" AND name_norm LIKE ?{}", bind_values.len()));
            }
        }
        if only_favorites {
            sql.push_str(" AND is_favorite = 1");
        }
        if only_catchup {
            sql.push_str(" AND (tv_archive = 1 OR catchup_days > 0 OR catchup_type IS NOT NULL)");
        }
        sql.push_str(" ORDER BY num ASC, name ASC");

        let refs: Vec<&dyn rusqlite::ToSql> = bind_values.iter().map(|b| b.as_ref()).collect();
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let mut channels: Vec<Channel> = stmt
            .query_map(refs.as_slice(), |row| {
                Ok(Channel {
                    id: row.get(0)?,
                    profile_id: row.get(1)?,
                    stream_id: row.get(2)?,
                    name: row.get(3)?,
                    category_id: row.get(4)?,
                    logo: row.get(5)?,
                    stream_url: row.get(6)?,
                    epg_channel_id: row.get(7)?,
                    tv_archive: row.get::<_, i64>(8)? != 0,
                    tv_archive_duration: row.get(9)?,
                    catchup_type: row.get(10)?,
                    catchup_source: row.get(11)?,
                    catchup_days: row.get(12)?,
                    is_favorite: row.get::<_, i64>(13)? != 0,
                    num: row.get(14)?,
                    current_program: None,
                    next_program: None,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        // Hydrate current EPG program efficiently for active timestamp
        let now = Utc::now().timestamp();
        let mut cur_map: HashMap<String, EpgProgram> = HashMap::new();

        {
            let mut epg_stmt = conn
                .prepare(
                    "SELECT id, profile_id, channel_epg_id, stream_id, title, description,
                            start_ts, end_ts, has_archive, lang
                     FROM epg_programs
                     WHERE profile_id = ?1 AND start_ts <= ?2 AND end_ts > ?2",
                )
                .map_err(|e| e.to_string())?;
            let rows = epg_stmt
                .query_map(params![profile_id, now], |r| {
                    Ok(EpgProgram {
                        id: r.get(0)?,
                        profile_id: r.get(1)?,
                        channel_epg_id: r.get(2)?,
                        stream_id: r.get(3)?,
                        title: r.get(4)?,
                        description: r.get(5)?,
                        start_ts: r.get(6)?,
                        end_ts: r.get(7)?,
                        has_archive: r.get::<_, i64>(8)? != 0,
                        lang: r.get(9)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            for prog in rows.flatten() {
                if let Some(sid) = &prog.stream_id {
                    cur_map.insert(format!("sid:{sid}"), prog.clone());
                }
                if !prog.channel_epg_id.is_empty() {
                    cur_map.insert(format!("epg:{}", prog.channel_epg_id.to_lowercase()), prog);
                }
            }
        }

        if !cur_map.is_empty() {
            for ch in &mut channels {
                let sid_key = format!("sid:{}", ch.stream_id);
                ch.current_program = cur_map.get(&sid_key).cloned().or_else(|| {
                    ch.epg_channel_id
                        .as_ref()
                        .and_then(|e| cur_map.get(&format!("epg:{}", e.to_lowercase())).cloned())
                });
            }
        }

        Ok(channels)
    }

    pub fn get_channel(&self, channel_id: &str) -> Result<Channel, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id, profile_id, stream_id, name, category_id, logo, stream_url,
                    epg_channel_id, tv_archive, tv_archive_duration, catchup_type,
                    catchup_source, catchup_days, is_favorite, num
             FROM channels WHERE id = ?1",
            params![channel_id],
            |row| {
                Ok(Channel {
                    id: row.get(0)?,
                    profile_id: row.get(1)?,
                    stream_id: row.get(2)?,
                    name: row.get(3)?,
                    category_id: row.get(4)?,
                    logo: row.get(5)?,
                    stream_url: row.get(6)?,
                    epg_channel_id: row.get(7)?,
                    tv_archive: row.get::<_, i64>(8)? != 0,
                    tv_archive_duration: row.get(9)?,
                    catchup_type: row.get(10)?,
                    catchup_source: row.get(11)?,
                    catchup_days: row.get(12)?,
                    is_favorite: row.get::<_, i64>(13)? != 0,
                    num: row.get(14)?,
                    current_program: None,
                    next_program: None,
                })
            },
        )
        .map_err(|_| "Kanal bilgisi bulunamadı.".to_string())
    }

    pub fn toggle_favorite(
        &self,
        kind: &str,
        item_id: &str,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let table = match kind {
            "live" => "channels",
            "vod" => "vod_items",
            "series" => "series_items",
            _ => return Err("Geçersiz favori türü.".to_string()),
        };
        let query = format!("SELECT is_favorite FROM {table} WHERE id = ?1");
        let current: i64 = conn
            .query_row(&query, params![item_id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        let next = if current == 0 { 1 } else { 0 };
        let upd = format!("UPDATE {table} SET is_favorite = ?1 WHERE id = ?2");
        conn.execute(&upd, params![next, item_id])
            .map_err(|e| e.to_string())?;
        Ok(next == 1)
    }

    // ─── EPG Programs ───────────────────────────────────────────────────────

    pub fn replace_epg_for_profile(
        &self,
        profile_id: &str,
        programs: &[EpgProgram],
    ) -> Result<usize, String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM epg_programs WHERE profile_id = ?1 AND stream_id IS NULL",
            params![profile_id],
        )
        .map_err(|e| e.to_string())?;

        let mut count = 0;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO epg_programs (
                        id, profile_id, channel_epg_id, stream_id, title, description,
                        start_ts, end_ts, has_archive, lang
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .map_err(|e| e.to_string())?;
            for p in programs {
                stmt.execute(params![
                    p.id,
                    profile_id,
                    p.channel_epg_id,
                    p.stream_id,
                    p.title,
                    p.description,
                    p.start_ts,
                    p.end_ts,
                    if p.has_archive { 1 } else { 0 },
                    p.lang
                ])
                .map_err(|e| e.to_string())?;
                count += 1;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(count)
    }

    pub fn replace_epg_for_stream(
        &self,
        profile_id: &str,
        stream_id: &str,
        programs: &[EpgProgram],
    ) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM epg_programs WHERE profile_id = ?1 AND stream_id = ?2",
            params![profile_id, stream_id],
        )
        .map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO epg_programs (
                        id, profile_id, channel_epg_id, stream_id, title, description,
                        start_ts, end_ts, has_archive, lang
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                )
                .map_err(|e| e.to_string())?;
            for p in programs {
                stmt.execute(params![
                    p.id,
                    profile_id,
                    p.channel_epg_id,
                    Some(stream_id),
                    p.title,
                    p.description,
                    p.start_ts,
                    p.end_ts,
                    if p.has_archive { 1 } else { 0 },
                    p.lang
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_channel_epg(
        &self,
        profile_id: &str,
        stream_id: &str,
        epg_channel_id: Option<&str>,
        from_ts: i64,
        to_ts: i64,
    ) -> Result<Vec<EpgProgram>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;

        // First try stream-specific EPG (e.g. Xtream get_simple_data_table with exact has_archive flags)
        let mut stmt = conn
            .prepare(
                "SELECT id, profile_id, channel_epg_id, stream_id, title, description,
                        start_ts, end_ts, has_archive, lang
                 FROM epg_programs
                 WHERE profile_id = ?1 AND stream_id = ?2 AND end_ts >= ?3 AND start_ts <= ?4
                 ORDER BY start_ts ASC",
            )
            .map_err(|e| e.to_string())?;

        let stream_rows: Vec<EpgProgram> = stmt
            .query_map(params![profile_id, stream_id, from_ts, to_ts], |r| {
                Ok(EpgProgram {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    channel_epg_id: r.get(2)?,
                    stream_id: r.get(3)?,
                    title: r.get(4)?,
                    description: r.get(5)?,
                    start_ts: r.get(6)?,
                    end_ts: r.get(7)?,
                    has_archive: r.get::<_, i64>(8)? != 0,
                    lang: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        if !stream_rows.is_empty() {
            return Ok(stream_rows);
        }

        // Fall back to XMLTV channel_epg_id
        if let Some(epg_id) = epg_channel_id {
            if !epg_id.is_empty() {
                let mut stmt2 = conn
                    .prepare(
                        "SELECT id, profile_id, channel_epg_id, stream_id, title, description,
                                start_ts, end_ts, has_archive, lang
                         FROM epg_programs
                         WHERE profile_id = ?1 AND LOWER(channel_epg_id) = LOWER(?2)
                           AND end_ts >= ?3 AND start_ts <= ?4
                         ORDER BY start_ts ASC",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt2
                    .query_map(params![profile_id, epg_id, from_ts, to_ts], |r| {
                        Ok(EpgProgram {
                            id: r.get(0)?,
                            profile_id: r.get(1)?,
                            channel_epg_id: r.get(2)?,
                            stream_id: r.get(3)?,
                            title: r.get(4)?,
                            description: r.get(5)?,
                            start_ts: r.get(6)?,
                            end_ts: r.get(7)?,
                            has_archive: r.get::<_, i64>(8)? != 0,
                            lang: r.get(9)?,
                        })
                    })
                    .map_err(|e| e.to_string())?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?;
                return Ok(rows);
            }
        }

        Ok(vec![])
    }

    // ─── VOD & Series ───────────────────────────────────────────────────────

    pub fn list_vod_items(
        &self,
        profile_id: &str,
        category_id: Option<&str>,
        search: Option<&str>,
        only_favorites: bool,
        sort_by: Option<&str>,
        limit: Option<i64>,
        offset: Option<i64>,
    ) -> Result<Vec<VodItem>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut sql = String::from(
            "SELECT v.id, v.profile_id, v.stream_id, v.name, v.category_id, v.poster,
                    v.stream_url, v.container_ext, v.rating, v.year, v.plot, v.cast_members,
                    v.director, v.genre, v.duration, v.added_at, v.is_favorite,
                    CASE WHEN wi.id IS NOT NULL THEN 1 ELSE 0 END AS is_watched,
                    w.position_sec, w.duration_sec
             FROM vod_items v
             LEFT JOIN watch_progress w
               ON w.profile_id = v.profile_id AND w.item_type = 'vod' AND w.item_id = v.stream_id
             LEFT JOIN watched_items wi
               ON wi.profile_id = v.profile_id AND wi.item_type = 'vod' AND wi.item_id = v.stream_id
             WHERE v.profile_id = ?1",
        );
        let mut bind_values: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(profile_id.to_string())];
        if let Some(cat) = category_id {
            if !cat.is_empty() && cat != "ALL" {
                bind_values.push(Box::new(cat.to_string()));
                sql.push_str(&format!(" AND v.category_id = ?{}", bind_values.len()));
            }
        }
        if let Some(q) = search {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                bind_values.push(Box::new(format!("%{}%", normalize_turkish(trimmed))));
                sql.push_str(&format!(" AND v.name_norm LIKE ?{}", bind_values.len()));
            }
        }
        if only_favorites {
            sql.push_str(" AND v.is_favorite = 1");
        }
        let category_scoped = category_id
            .map(|cat| !cat.is_empty() && cat != "ALL")
            .unwrap_or(false);
        sql.push_str(&vod_dedup_clause(category_scoped));
        let order_clause = match sort_by.unwrap_or("recent") {
            "name_asc" => " ORDER BY v.name_norm ASC",
            "name_desc" => " ORDER BY v.name_norm DESC",
            "rating_desc" => " ORDER BY CAST(COALESCE(v.rating, '0') AS REAL) DESC, v.name ASC",
            "year_desc" => " ORDER BY CAST(COALESCE(v.year, '0') AS INTEGER) DESC, v.name ASC",
            _ => " ORDER BY CAST(COALESCE(v.added_at, '0') AS INTEGER) DESC, v.name ASC",
        };
        sql.push_str(order_clause);

        let lim = limit.unwrap_or(400).clamp(20, 5000);
        let off = offset.unwrap_or(0).max(0);
        bind_values.push(Box::new(lim));
        let lim_idx = bind_values.len();
        bind_values.push(Box::new(off));
        let off_idx = bind_values.len();
        sql.push_str(&format!(" LIMIT ?{lim_idx} OFFSET ?{off_idx}"));

        let refs: Vec<&dyn rusqlite::ToSql> = bind_values.iter().map(|b| b.as_ref()).collect();
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(refs.as_slice(), |r| {
                Ok(VodItem {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    stream_id: r.get(2)?,
                    name: r.get(3)?,
                    category_id: r.get(4)?,
                    poster: r.get(5)?,
                    stream_url: r.get(6)?,
                    container_ext: r.get(7)?,
                    rating: r.get(8)?,
                    year: r.get(9)?,
                    plot: r.get(10)?,
                    cast: r.get(11)?,
                    director: r.get(12)?,
                    genre: r.get(13)?,
                    duration: r.get(14)?,
                    added_at: r.get(15)?,
                    is_favorite: r.get::<_, i64>(16)? != 0,
                    is_watched: r.get::<_, i64>(17)? != 0,
                    progress_sec: r.get(18)?,
                    duration_sec: r.get(19)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn list_series_items(
        &self,
        profile_id: &str,
        category_id: Option<&str>,
        search: Option<&str>,
        only_favorites: bool,
        sort_by: Option<&str>,
        limit: Option<i64>,
        offset: Option<i64>,
    ) -> Result<Vec<SeriesItem>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut sql = String::from(
            "SELECT id, profile_id, series_id, name, category_id, poster, rating,
                    year, plot, cast_members, director, genre, last_modified, is_favorite
             FROM series_items WHERE profile_id = ?1",
        );
        let mut bind_values: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(profile_id.to_string())];
        if let Some(cat) = category_id {
            if !cat.is_empty() && cat != "ALL" {
                bind_values.push(Box::new(cat.to_string()));
                sql.push_str(&format!(" AND category_id = ?{}", bind_values.len()));
            }
        }
        if let Some(q) = search {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                bind_values.push(Box::new(format!("%{}%", normalize_turkish(trimmed))));
                sql.push_str(&format!(" AND name_norm LIKE ?{}", bind_values.len()));
            }
        }
        if only_favorites {
            sql.push_str(" AND is_favorite = 1");
        }
        let category_scoped = category_id
            .map(|cat| !cat.is_empty() && cat != "ALL")
            .unwrap_or(false);
        sql.push_str(&series_dedup_clause("series_items", category_scoped));
        let order_clause = match sort_by.unwrap_or("recent") {
            "name_asc" => " ORDER BY name_norm ASC",
            "name_desc" => " ORDER BY name_norm DESC",
            "rating_desc" => " ORDER BY CAST(COALESCE(rating, '0') AS REAL) DESC, name ASC",
            "year_desc" => " ORDER BY CAST(SUBSTR(COALESCE(year, '0'), 1, 4) AS INTEGER) DESC, name ASC",
            _ => " ORDER BY CAST(COALESCE(last_modified, '0') AS INTEGER) DESC, name ASC",
        };
        sql.push_str(order_clause);

        let lim = limit.unwrap_or(400).clamp(20, 5000);
        let off = offset.unwrap_or(0).max(0);
        bind_values.push(Box::new(lim));
        let lim_idx = bind_values.len();
        bind_values.push(Box::new(off));
        let off_idx = bind_values.len();
        sql.push_str(&format!(" LIMIT ?{lim_idx} OFFSET ?{off_idx}"));

        let refs: Vec<&dyn rusqlite::ToSql> = bind_values.iter().map(|b| b.as_ref()).collect();
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(refs.as_slice(), |r| {
                Ok(SeriesItem {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    series_id: r.get(2)?,
                    name: r.get(3)?,
                    category_id: r.get(4)?,
                    poster: r.get(5)?,
                    rating: r.get(6)?,
                    year: r.get(7)?,
                    plot: r.get(8)?,
                    cast: r.get(9)?,
                    director: r.get(10)?,
                    genre: r.get(11)?,
                    last_modified: r.get(12)?,
                    is_favorite: r.get::<_, i64>(13)? != 0,
                    progress_sec: None,
                    duration_sec: None,
                    continue_label: None,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut items = rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        drop(stmt);
        let progress = self.series_progress_map(&conn, profile_id)?;
        for item in &mut items {
            if let Some((position, duration, label)) = progress.get(&item.series_id) {
                item.progress_sec = Some(*position);
                item.duration_sec = Some(*duration);
                item.continue_label = label.clone();
            }
        }
        Ok(items)
    }

    pub fn get_vod_item(&self, profile_id: &str, stream_id: &str) -> Result<VodItem, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT v.id, v.profile_id, v.stream_id, v.name, v.category_id, v.poster,
                    v.stream_url, v.container_ext, v.rating, v.year, v.plot, v.cast_members,
                    v.director, v.genre, v.duration, v.added_at, v.is_favorite,
                    CASE WHEN wi.id IS NOT NULL THEN 1 ELSE 0 END AS is_watched,
                    w.position_sec, w.duration_sec
             FROM vod_items v
             LEFT JOIN watch_progress w
               ON w.profile_id = v.profile_id AND w.item_type = 'vod' AND w.item_id = v.stream_id
             LEFT JOIN watched_items wi
               ON wi.profile_id = v.profile_id AND wi.item_type = 'vod' AND wi.item_id = v.stream_id
             WHERE v.profile_id = ?1 AND v.stream_id = ?2",
            params![profile_id, stream_id],
            |r| {
                Ok(VodItem {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    stream_id: r.get(2)?,
                    name: r.get(3)?,
                    category_id: r.get(4)?,
                    poster: r.get(5)?,
                    stream_url: r.get(6)?,
                    container_ext: r.get(7)?,
                    rating: r.get(8)?,
                    year: r.get(9)?,
                    plot: r.get(10)?,
                    cast: r.get(11)?,
                    director: r.get(12)?,
                    genre: r.get(13)?,
                    duration: r.get(14)?,
                    added_at: r.get(15)?,
                    is_favorite: r.get::<_, i64>(16)? != 0,
                    is_watched: r.get::<_, i64>(17)? != 0,
                    progress_sec: r.get(18)?,
                    duration_sec: r.get(19)?,
                })
            },
        )
        .map_err(|_| "Film bilgisi bulunamadı.".to_string())
    }

    pub fn get_series_item(&self, profile_id: &str, series_id: &str) -> Result<SeriesItem, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut item = conn.query_row(
            "SELECT id, profile_id, series_id, name, category_id, poster, rating,
                    year, plot, cast_members, director, genre, last_modified, is_favorite
             FROM series_items WHERE profile_id = ?1 AND series_id = ?2",
            params![profile_id, series_id],
            |r| {
                Ok(SeriesItem {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    series_id: r.get(2)?,
                    name: r.get(3)?,
                    category_id: r.get(4)?,
                    poster: r.get(5)?,
                    rating: r.get(6)?,
                    year: r.get(7)?,
                    plot: r.get(8)?,
                    cast: r.get(9)?,
                    director: r.get(10)?,
                    genre: r.get(11)?,
                    last_modified: r.get(12)?,
                    is_favorite: r.get::<_, i64>(13)? != 0,
                    progress_sec: None,
                    duration_sec: None,
                    continue_label: None,
                })
            },
        )
        .map_err(|_| "Dizi bilgisi bulunamadı.".to_string())?;
        if let Some((position, duration, label)) = self
            .series_progress_map(&conn, profile_id)?
            .get(series_id)
        {
            item.progress_sec = Some(*position);
            item.duration_sec = Some(*duration);
            item.continue_label = label.clone();
        }
        Ok(item)
    }

    // ─── Watch Progress (Continue Watching & Recent Channels) ────────────────

    fn looks_like_url(value: &str) -> bool {
        value.starts_with("http://") || value.starts_with("https://")
    }

    fn episode_id_from_stream_url(stream_url: &str) -> Option<String> {
        let path = stream_url.split('?').next().unwrap_or(stream_url);
        let file = path.rsplit('/').next().unwrap_or("");
        let stem = file.rsplit_once('.').map(|(name, _)| name).unwrap_or(file);
        if !stem.is_empty() && stem.chars().all(|ch| ch.is_ascii_digit()) {
            Some(stem.to_string())
        } else {
            None
        }
    }

    fn canonical_progress_key(
        &self,
        conn: &rusqlite::Connection,
        input: &SaveWatchProgressInput,
    ) -> Result<(String, Option<String>), String> {
        let mut item_id = input.item_id.clone();
        let mut series_id = input.series_id.clone();
        if input.item_type == "episode" || input.item_type == "vod" {
            let existing: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT item_id, series_id FROM watch_progress
                     WHERE profile_id = ?1 AND item_type = ?2 AND stream_url = ?3
                     ORDER BY CASE WHEN item_id LIKE 'http%' THEN 1 ELSE 0 END, updated_at DESC
                     LIMIT 1",
                    params![input.profile_id, input.item_type, input.stream_url],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some((existing_id, existing_series)) = existing {
                if Self::looks_like_url(&item_id) && !Self::looks_like_url(&existing_id) {
                    item_id = existing_id;
                }
                if series_id.is_none() {
                    series_id = existing_series;
                }
            }
            if input.item_type == "episode" && Self::looks_like_url(&item_id) {
                if let Some(recovered) = Self::episode_id_from_stream_url(&input.stream_url) {
                    item_id = recovered;
                }
            }
            if input.item_type == "episode" && series_id.is_none() {
                if let Some(poster) = input.poster.as_deref().filter(|value| !value.is_empty()) {
                    series_id = conn
                        .query_row(
                            "SELECT series_id FROM series_items
                             WHERE profile_id = ?1 AND poster = ?2 LIMIT 1",
                            params![input.profile_id, poster],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        Ok((item_id, series_id))
    }

    fn collapse_duplicate_progress(&self, conn: &rusqlite::Connection) -> Result<(), String> {
        let mut stmt = conn
            .prepare(
                "SELECT id, profile_id, item_type, item_id, series_id, stream_url, position_sec,
                        duration_sec, updated_at, title, subtitle, poster
                 FROM watch_progress
                 WHERE item_type IN ('vod', 'episode') AND stream_url <> ''
                 ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, f64>(6)?,
                    r.get::<_, f64>(7)?,
                    r.get::<_, i64>(8)?,
                    r.get::<_, String>(9)?,
                    r.get::<_, Option<String>>(10)?,
                    r.get::<_, Option<String>>(11)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut groups: HashMap<String, Vec<(String, String, String, Option<String>, f64, f64, i64, String, Option<String>, Option<String>)>> =
            HashMap::new();
        for row in rows.flatten() {
            let key = format!("{}|{}|{}", row.1, row.2, row.5);
            groups.entry(key).or_default().push((
                row.0, row.3, row.2, row.4, row.6, row.7, row.8, row.9, row.10, row.11,
            ));
        }
        drop(stmt);

        for group in groups.values() {
            let newest = &group[0];
            let keeper = group
                .iter()
                .find(|row| !Self::looks_like_url(&row.1))
                .unwrap_or(newest);
            let series_id = group.iter().find_map(|row| row.3.clone());
            for row in group {
                if row.0 != keeper.0 {
                    conn.execute("DELETE FROM watch_progress WHERE id = ?1", params![row.0])
                        .map_err(|e| e.to_string())?;
                }
            }
            let (profile_id, item_type, stream_url): (String, String, String) = conn
                .query_row(
                    "SELECT profile_id, item_type, stream_url FROM watch_progress WHERE id = ?1",
                    params![keeper.0],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .map_err(|e| e.to_string())?;
            let item_id = if Self::looks_like_url(&keeper.1) {
                Self::episode_id_from_stream_url(&stream_url).unwrap_or_else(|| keeper.1.clone())
            } else {
                keeper.1.clone()
            };
            let existing_id: Option<String> = conn
                .query_row(
                    "SELECT id FROM watch_progress
                     WHERE profile_id = ?1 AND item_type = ?2 AND item_id = ?3 AND id <> ?4
                     LIMIT 1",
                    params![profile_id, item_type, item_id, keeper.0],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let mut keeper_id = keeper.0.clone();
            if let Some(other_id) = existing_id {
                conn.execute("DELETE FROM watch_progress WHERE id = ?1", params![keeper.0])
                    .map_err(|e| e.to_string())?;
                keeper_id = other_id;
            }
            conn.execute(
                "UPDATE watch_progress
                 SET item_id = ?2,
                     series_id = COALESCE(?3, series_id),
                     position_sec = ?4,
                     duration_sec = ?5,
                     updated_at = ?6,
                     title = ?7,
                     subtitle = ?8,
                     poster = COALESCE(?9, poster)
                 WHERE id = ?1",
                params![
                    keeper_id,
                    item_id,
                    series_id,
                    newest.4,
                    newest.5,
                    newest.6,
                    newest.7,
                    newest.8,
                    newest.9
                ],
            )
            .map_err(|e| e.to_string())?;
        }
        let mut pending = conn
            .prepare(
                "SELECT id, profile_id, title, poster
                 FROM watch_progress
                 WHERE item_type = 'episode' AND (series_id IS NULL OR series_id = '')",
            )
            .map_err(|e| e.to_string())?;
        let pending_rows = pending
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let pending_rows = pending_rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(pending);
        for (id, profile_id, title, poster) in pending_rows {
            let matched: Option<String> = conn
                .query_row(
                    "SELECT series_id FROM series_items
                     WHERE profile_id = ?1
                       AND (
                         (?2 IS NOT NULL AND ?2 <> '' AND poster = ?2)
                         OR name = ?3
                         OR ?3 LIKE name || ' — %'
                       )
                     ORDER BY CASE WHEN poster = ?2 THEN 0 ELSE 1 END
                     LIMIT 1",
                    params![profile_id, poster, title],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(series_id) = matched {
                conn.execute(
                    "UPDATE watch_progress SET series_id = ?2 WHERE id = ?1",
                    params![id, series_id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    fn series_progress_map(
        &self,
        conn: &rusqlite::Connection,
        profile_id: &str,
    ) -> Result<HashMap<String, (f64, f64, Option<String>)>, String> {
        let mut stmt = conn
            .prepare(
                "SELECT series_id, position_sec, duration_sec, subtitle
                 FROM watch_progress
                 WHERE profile_id = ?1 AND item_type = 'episode' AND series_id IS NOT NULL
                 ORDER BY updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![profile_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, f64>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut map = HashMap::new();
        for row in rows.flatten() {
            map.entry(row.0).or_insert((row.1, row.2, row.3));
        }
        Ok(map)
    }

    pub fn save_watch_progress(&self, input: SaveWatchProgressInput) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().timestamp();
        let (item_id, series_id) = self.canonical_progress_key(&conn, &input)?;

        // Auto-mark as watched (>= 93% completed) and remove from Continue Watching
        if input.item_type != "live"
            && input.duration_sec > 60.0
            && (input.position_sec / input.duration_sec) >= 0.93
        {
            let wid = Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO watched_items (id, profile_id, item_type, item_id, watched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(profile_id, item_type, item_id) DO UPDATE SET watched_at = excluded.watched_at",
                params![wid, input.profile_id, input.item_type, item_id, now],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "DELETE FROM watch_progress
                 WHERE profile_id = ?1 AND item_type = ?2 AND (item_id = ?3 OR stream_url = ?4)",
                params![input.profile_id, input.item_type, item_id, input.stream_url],
            )
            .map_err(|e| e.to_string())?;
            return Ok(());
        }

        let id = Uuid::new_v4().to_string();
        conn.execute(
            "INSERT INTO watch_progress (
                id, profile_id, item_type, item_id, series_id, title, subtitle,
                poster, stream_url, position_sec, duration_sec, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            ON CONFLICT(profile_id, item_type, item_id) DO UPDATE SET
                series_id = COALESCE(excluded.series_id, watch_progress.series_id),
                title = excluded.title,
                subtitle = excluded.subtitle,
                poster = excluded.poster,
                stream_url = excluded.stream_url,
                position_sec = excluded.position_sec,
                duration_sec = excluded.duration_sec,
                updated_at = excluded.updated_at",
            params![
                id,
                input.profile_id,
                input.item_type,
                item_id,
                series_id,
                input.title,
                input.subtitle,
                input.poster,
                input.stream_url,
                input.position_sec,
                input.duration_sec,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        if input.item_type == "vod" || input.item_type == "episode" {
            conn.execute(
                "DELETE FROM watch_progress
                 WHERE profile_id = ?1 AND item_type = ?2 AND stream_url = ?3 AND item_id <> ?4",
                params![input.profile_id, input.item_type, input.stream_url, item_id],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn toggle_watched(
        &self,
        profile_id: &str,
        item_type: &str,
        item_id: &str,
    ) -> Result<bool, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let exists: Option<String> = conn
            .query_row(
                "SELECT id FROM watched_items WHERE profile_id = ?1 AND item_type = ?2 AND item_id = ?3",
                params![profile_id, item_type, item_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if exists.is_some() {
            conn.execute(
                "DELETE FROM watched_items WHERE profile_id = ?1 AND item_type = ?2 AND item_id = ?3",
                params![profile_id, item_type, item_id],
            )
            .map_err(|e| e.to_string())?;
            Ok(false)
        } else {
            let wid = Uuid::new_v4().to_string();
            let now = Utc::now().timestamp();
            conn.execute(
                "INSERT INTO watched_items (id, profile_id, item_type, item_id, watched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![wid, profile_id, item_type, item_id, now],
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "DELETE FROM watch_progress WHERE profile_id = ?1 AND item_type = ?2 AND item_id = ?3",
                params![profile_id, item_type, item_id],
            )
            .map_err(|e| e.to_string())?;
            Ok(true)
        }
    }

    pub fn get_watched_item_set(
        &self,
        profile_id: &str,
        item_type: &str,
    ) -> Result<HashSet<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT item_id FROM watched_items WHERE profile_id = ?1 AND item_type = ?2")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![profile_id, item_type], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    // ─── Hidden Categories & EPG Grid & Backup ──────────────────────────────

    pub fn set_category_hidden(
        &self,
        profile_id: &str,
        kind: &str,
        category_id: &str,
        hidden: bool,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if hidden {
            conn.execute(
                "INSERT OR IGNORE INTO hidden_categories (profile_id, kind, category_id) VALUES (?1, ?2, ?3)",
                params![profile_id, kind, category_id],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "DELETE FROM hidden_categories WHERE profile_id = ?1 AND kind = ?2 AND category_id = ?3",
                params![profile_id, kind, category_id],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn list_hidden_categories(
        &self,
        profile_id: &str,
    ) -> Result<Vec<HiddenCategoryEntry>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT kind, category_id FROM hidden_categories WHERE profile_id = ?1")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![profile_id], |r| {
                Ok(HiddenCategoryEntry {
                    kind: r.get(0)?,
                    category_id: r.get(1)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn get_epg_grid(
        &self,
        profile_id: &str,
        category_id: Option<&str>,
        from_ts: i64,
        to_ts: i64,
        limit: i64,
    ) -> Result<Vec<EpgGridRow>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let lim = limit.clamp(10, 120);
        let mut ch_sql = String::from(
            "SELECT id, profile_id, stream_id, name, category_id, logo, stream_url,
                    epg_channel_id, tv_archive, tv_archive_duration, catchup_type,
                    catchup_source, catchup_days, is_favorite, num
             FROM channels WHERE profile_id = ?1",
        );
        let mut ch_binds: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(profile_id.to_string())];
        if let Some(cat) = category_id {
            if !cat.is_empty() && cat != "ALL" {
                ch_binds.push(Box::new(cat.to_string()));
                ch_sql.push_str(&format!(" AND category_id = ?{}", ch_binds.len()));
            }
        }
        ch_binds.push(Box::new(lim));
        ch_sql.push_str(&format!(" ORDER BY num ASC, name ASC LIMIT ?{}", ch_binds.len()));
        let ch_refs: Vec<&dyn rusqlite::ToSql> = ch_binds.iter().map(|b| b.as_ref()).collect();
        let mut ch_stmt = conn.prepare(&ch_sql).map_err(|e| e.to_string())?;
        let selected: Vec<Channel> = ch_stmt
            .query_map(ch_refs.as_slice(), |row| {
                Ok(Channel {
                    id: row.get(0)?,
                    profile_id: row.get(1)?,
                    stream_id: row.get(2)?,
                    name: row.get(3)?,
                    category_id: row.get(4)?,
                    logo: row.get(5)?,
                    stream_url: row.get(6)?,
                    epg_channel_id: row.get(7)?,
                    tv_archive: row.get::<_, i64>(8)? != 0,
                    tv_archive_duration: row.get(9)?,
                    catchup_type: row.get(10)?,
                    catchup_source: row.get(11)?,
                    catchup_days: row.get(12)?,
                    is_favorite: row.get::<_, i64>(13)? != 0,
                    num: row.get(14)?,
                    current_program: None,
                    next_program: None,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        drop(ch_stmt);

        if selected.is_empty() {
            return Ok(Vec::new());
        }

        let mut stmt = conn
            .prepare(
                "SELECT id, profile_id, channel_epg_id, stream_id, title, description,
                        start_ts, end_ts, has_archive, lang
                 FROM epg_programs
                 WHERE profile_id = ?1 AND end_ts >= ?2 AND start_ts <= ?3
                 ORDER BY start_ts ASC",
            )
            .map_err(|e| e.to_string())?;
        let all_progs: Vec<EpgProgram> = stmt
            .query_map(params![profile_id, from_ts, to_ts], |r| {
                Ok(EpgProgram {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    channel_epg_id: r.get(2)?,
                    stream_id: r.get(3)?,
                    title: r.get(4)?,
                    description: r.get(5)?,
                    start_ts: r.get(6)?,
                    end_ts: r.get(7)?,
                    has_archive: r.get::<_, i64>(8)? != 0,
                    lang: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?
            .flatten()
            .collect();

        let mut by_sid: HashMap<String, Vec<EpgProgram>> = HashMap::new();
        let mut by_epg: HashMap<String, Vec<EpgProgram>> = HashMap::new();
        for p in all_progs {
            if let Some(ref sid) = p.stream_id {
                by_sid.entry(sid.clone()).or_default().push(p.clone());
            }
            if !p.channel_epg_id.is_empty() {
                by_epg
                    .entry(p.channel_epg_id.to_lowercase())
                    .or_default()
                    .push(p);
            }
        }

        let mut rows = Vec::with_capacity(selected.len());
        for ch in selected {
            let mut programs = by_sid
                .get(&ch.stream_id)
                .cloned()
                .or_else(|| {
                    ch.epg_channel_id
                        .as_ref()
                        .and_then(|e| by_epg.get(&e.to_lowercase()).cloned())
                })
                .unwrap_or_default();
            programs.sort_by(|a, b| {
                a.start_ts
                    .cmp(&b.start_ts)
                    .then(a.end_ts.cmp(&b.end_ts))
                    .then(a.title.cmp(&b.title))
            });
            programs.dedup_by(|a, b| {
                a.start_ts == b.start_ts && a.end_ts == b.end_ts && a.title == b.title
            });
            rows.push(EpgGridRow {
                channel: ch,
                programs,
            });
        }
        Ok(rows)
    }

    pub fn build_backup(&self) -> Result<BackupData, String> {
        let profiles = self.list_profiles()?;
        let settings = self.get_settings()?;
        let mut all_progress = Vec::new();
        for p in &profiles {
            if let Ok(list) = self.list_continue_watching(&p.id, None) {
                all_progress.extend(list);
            }
        }
        Ok(BackupData {
            version: 1,
            exported_at: Utc::now().timestamp(),
            profiles,
            settings,
            watch_progress: all_progress,
        })
    }

    pub fn restore_backup(&self, data: &BackupData) -> Result<usize, String> {
        self.save_settings(&data.settings)?;
        let existing = self.list_profiles()?;
        let existing_ids: HashSet<String> = existing.into_iter().map(|p| p.id).collect();
        let mut imported = 0;

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        for p in &data.profiles {
            if existing_ids.contains(&p.id) {
                continue;
            }
            let acct_json = p
                .account_info
                .as_ref()
                .map(|a| serde_json::to_string(a).unwrap_or_default());
            conn.execute(
                "INSERT OR IGNORE INTO profiles (
                    id, name, source_type, server_url, username, password, m3u_url,
                    epg_url, user_agent, epg_offset_minutes, stream_format,
                    account_info_json, last_synced_at, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    p.id,
                    p.name,
                    p.source_type,
                    p.server_url,
                    p.username,
                    p.password,
                    p.m3u_url,
                    p.epg_url,
                    p.user_agent,
                    p.epg_offset_minutes,
                    p.stream_format,
                    acct_json,
                    p.last_synced_at,
                    p.created_at
                ],
            )
            .map_err(|_| "Yedek profilleri içe aktarılamadı.".to_string())?;
            imported += 1;
        }
        Ok(imported)
    }

    pub fn list_continue_watching(
        &self,
        profile_id: &str,
        item_type: Option<&str>,
    ) -> Result<Vec<WatchProgress>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        self.collapse_duplicate_progress(&conn)?;
        let (sql, has_type) = if item_type.is_some() {
            (
                "SELECT id, profile_id, item_type, item_id, series_id, title, subtitle,
                        poster, stream_url, position_sec, duration_sec, updated_at
                 FROM watch_progress
                 WHERE profile_id = ?1 AND item_type = ?2
                 ORDER BY updated_at DESC LIMIT 30",
                true,
            )
        } else {
            (
                "SELECT id, profile_id, item_type, item_id, series_id, title, subtitle,
                        poster, stream_url, position_sec, duration_sec, updated_at
                 FROM watch_progress
                 WHERE profile_id = ?1
                 ORDER BY updated_at DESC LIMIT 40",
                false,
            )
        };
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mapper = |r: &rusqlite::Row| {
            Ok(WatchProgress {
                id: r.get(0)?,
                profile_id: r.get(1)?,
                item_type: r.get(2)?,
                item_id: r.get(3)?,
                series_id: r.get(4)?,
                title: r.get(5)?,
                subtitle: r.get(6)?,
                poster: r.get(7)?,
                stream_url: r.get(8)?,
                position_sec: r.get(9)?,
                duration_sec: r.get(10)?,
                updated_at: r.get(11)?,
            })
        };
        let rows = if has_type {
            stmt.query_map(params![profile_id, item_type.unwrap()], mapper)
        } else {
            stmt.query_map(params![profile_id], mapper)
        }
        .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn get_episode_progress_map(
        &self,
        profile_id: &str,
        series_id: &str,
    ) -> Result<HashMap<String, (f64, f64)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        self.collapse_duplicate_progress(&conn)?;
        let mut stmt = conn
            .prepare(
                "SELECT item_id, position_sec, duration_sec
                 FROM watch_progress
                 WHERE profile_id = ?1 AND item_type = 'episode' AND series_id = ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![profile_id, series_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))
            })
            .map_err(|e| e.to_string())?;
        let mut map = HashMap::new();
        for row in rows.flatten() {
            map.insert(row.0, (row.1, row.2));
        }
        Ok(map)
    }

    pub fn remove_watch_progress(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let row: Option<(String, String, String)> = conn
            .query_row(
                "SELECT profile_id, item_type, stream_url FROM watch_progress WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((profile_id, item_type, stream_url)) = row {
            if (item_type == "vod" || item_type == "episode") && !stream_url.is_empty() {
                conn.execute(
                    "DELETE FROM watch_progress
                     WHERE profile_id = ?1 AND item_type = ?2 AND (id = ?3 OR stream_url = ?4)",
                    params![profile_id, item_type, id, stream_url],
                )
                .map_err(|e| e.to_string())?;
                return Ok(());
            }
        }
        conn.execute("DELETE FROM watch_progress WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ─── Settings ───────────────────────────────────────────────────────────

    pub fn get_settings(&self) -> Result<AppSettings, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let val: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'app_settings'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(val
            .as_deref()
            .and_then(|s| serde_json::from_str::<AppSettings>(s).ok())
            .unwrap_or_default())
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let json = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('app_settings', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![json],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ─── AI Cache & Smart Catalog Lookups ───────────────────────────────────

    pub fn get_ai_cache(&self, key: &str, max_age_secs: i64) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().timestamp();
        let row: Option<(String, i64)> = conn
            .query_row(
                "SELECT payload_json, updated_at FROM ai_cache WHERE cache_key = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((payload, updated_at)) = row {
            if max_age_secs <= 0 || now - updated_at <= max_age_secs {
                return Ok(Some(payload));
            }
        }
        Ok(None)
    }

    pub fn set_ai_cache(&self, key: &str, payload_json: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().timestamp();
        conn.execute(
            "INSERT INTO ai_cache (cache_key, payload_json, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET payload_json = excluded.payload_json, updated_at = excluded.updated_at",
            params![key, payload_json, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_ai_cache(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM ai_cache", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_live_candidates_for_ai(
        &self,
        profile_id: &str,
        search_terms: &[String],
        limit: i64,
    ) -> Result<Vec<(Channel, Option<EpgProgram>, Option<String>)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now().timestamp();

        // Load currently airing EPG programs in one fast query
        let mut epg_stmt = conn
            .prepare(
                "SELECT id, profile_id, channel_epg_id, stream_id, title, description,
                        start_ts, end_ts, has_archive, lang
                 FROM epg_programs
                 WHERE profile_id = ?1 AND start_ts <= ?2 AND end_ts > ?2",
            )
            .map_err(|e| e.to_string())?;

        let mut by_epg: HashMap<String, EpgProgram> = HashMap::new();
        let mut by_stream: HashMap<String, EpgProgram> = HashMap::new();
        let epg_rows = epg_stmt
            .query_map(params![profile_id, now], |r| {
                Ok(EpgProgram {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    channel_epg_id: r.get(2)?,
                    stream_id: r.get(3)?,
                    title: r.get(4)?,
                    description: r.get(5)?,
                    start_ts: r.get(6)?,
                    end_ts: r.get(7)?,
                    has_archive: r.get::<_, i64>(8)? != 0,
                    lang: r.get(9)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for prog in epg_rows.flatten() {
            if let Some(ref sid) = prog.stream_id {
                by_stream.entry(sid.clone()).or_insert_with(|| prog.clone());
            }
            if !prog.channel_epg_id.is_empty() {
                by_epg
                    .entry(prog.channel_epg_id.to_lowercase())
                    .or_insert(prog);
            }
        }

        // Load category names map for live channels
        let mut cat_map: HashMap<String, String> = HashMap::new();
        if let Ok(mut cstmt) = conn.prepare(
            "SELECT category_id, name FROM categories WHERE profile_id = ?1 AND kind = 'live'",
        ) {
            if let Ok(crows) = cstmt.query_map(params![profile_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for row in crows.flatten() {
                    cat_map.insert(row.0, row.1);
                }
            }
        }

        let mut stmt = conn
            .prepare(
                "SELECT id, profile_id, stream_id, name, category_id, logo, stream_url,
                        epg_channel_id, tv_archive, tv_archive_duration, catchup_type,
                        catchup_source, catchup_days, is_favorite, num
                 FROM channels
                 WHERE profile_id = ?1
                 ORDER BY is_favorite DESC, tv_archive DESC, num ASC",
            )
            .map_err(|e| e.to_string())?;

        let all_channels: Vec<Channel> = stmt
            .query_map(params![profile_id], |r| {
                Ok(Channel {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    stream_id: r.get(2)?,
                    name: r.get(3)?,
                    category_id: r.get(4)?,
                    logo: r.get(5)?,
                    stream_url: r.get(6)?,
                    epg_channel_id: r.get(7)?,
                    tv_archive: r.get::<_, i64>(8)? != 0,
                    tv_archive_duration: r.get(9)?,
                    catchup_type: r.get(10)?,
                    catchup_source: r.get(11)?,
                    catchup_days: r.get(12)?,
                    is_favorite: r.get::<_, i64>(13)? != 0,
                    num: r.get(14)?,
                    current_program: None,
                    next_program: None,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let terms_norm: Vec<String> = search_terms
            .iter()
            .map(|t| normalize_turkish(t))
            .filter(|t| !t.is_empty())
            .collect();

        let mut matched: Vec<(Channel, Option<EpgProgram>, Option<String>)> = Vec::new();
        for ch in all_channels {
            let cur = by_stream.get(&ch.stream_id).cloned().or_else(|| {
                ch.epg_channel_id
                    .as_deref()
                    .and_then(|eid| by_epg.get(&eid.to_lowercase()).cloned())
            });
            let cat_name = cat_map.get(&ch.category_id).cloned();

            if terms_norm.is_empty() {
                matched.push((ch, cur, cat_name));
                if matched.len() as i64 >= limit {
                    break;
                }
            } else {
                let mut hay = normalize_turkish(&ch.name);
                if let Some(ref cn) = cat_name {
                    hay.push(' ');
                    hay.push_str(&normalize_turkish(cn));
                }
                if let Some(ref p) = cur {
                    hay.push(' ');
                    hay.push_str(&normalize_turkish(&p.title));
                    if let Some(ref d) = p.description {
                        hay.push(' ');
                        hay.push_str(&normalize_turkish(d));
                    }
                }
                if terms_norm.iter().any(|t| hay.contains(t.as_str())) {
                    matched.push((ch, cur, cat_name));
                    if matched.len() as i64 >= limit {
                        break;
                    }
                }
            }
        }
        Ok(matched)
    }

    pub fn list_vod_candidates_for_ai(
        &self,
        profile_id: &str,
        search_terms: &[String],
        limit: i64,
    ) -> Result<Vec<(VodItem, Option<String>)>, String> {
        self.list_vod_candidates_for_ai_inner(profile_id, search_terms, limit, true)
    }

    pub fn list_vod_similar_candidates_for_ai(
        &self,
        profile_id: &str,
        search_terms: &[String],
        limit: i64,
    ) -> Result<Vec<(VodItem, Option<String>)>, String> {
        self.list_vod_candidates_for_ai_inner(profile_id, search_terms, limit, false)
    }

    fn list_vod_candidates_for_ai_inner(
        &self,
        profile_id: &str,
        search_terms: &[String],
        limit: i64,
        include_plot: bool,
    ) -> Result<Vec<(VodItem, Option<String>)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let terms_norm: Vec<String> = search_terms
            .iter()
            .map(|t| normalize_turkish(t))
            .filter(|t| !t.is_empty())
            .take(12)
            .collect();

        // NOTE: Do NOT apply correlated vod_dedup_clause() here — AI callers already
        // deduplicate in Rust via clean_dedup_name(), and dropping the correlated subquery
        // plus using single-pass tr_match_any() makes 17k-row catalog scans ~50x faster.
        let mut sql = String::from(
            "SELECT v.id, v.profile_id, v.stream_id, v.name, v.category_id, v.poster, v.stream_url,
                    v.container_ext, v.rating, v.year, v.plot, v.cast_members, v.director, v.genre,
                    v.duration, v.added_at, v.is_favorite, c.name
             FROM vod_items v
             LEFT JOIN categories c
               ON c.profile_id = v.profile_id AND c.kind = 'vod' AND c.category_id = v.category_id
             WHERE v.profile_id = ?1",
        );

        let mut bind_values: Vec<rusqlite::types::Value> =
            vec![rusqlite::types::Value::Text(profile_id.to_string())];

        if !terms_norm.is_empty() {
            let needles_joined = terms_norm.join("\x1f");
            let first_like = format!("%{}%", terms_norm[0]);
            bind_values.push(rusqlite::types::Value::Text(needles_joined));
            bind_values.push(rusqlite::types::Value::Text(first_like));
            if include_plot {
                sql.push_str(
                    " AND tr_match_any(COALESCE(v.name_norm, ''), \
                      COALESCE(v.genre, '') || ' ' || COALESCE(v.cast_members, '') || ' ' || \
                      COALESCE(v.director, '') || ' ' || COALESCE(c.name, '') || ' ' || \
                      COALESCE(v.plot, ''), ?2) = 1",
                );
            } else {
                sql.push_str(
                    " AND tr_match_any(COALESCE(v.name_norm, ''), \
                      COALESCE(v.genre, '') || ' ' || COALESCE(v.cast_members, '') || ' ' || \
                      COALESCE(v.director, '') || ' ' || COALESCE(c.name, ''), ?2) = 1",
                );
            }
            // Prioritize direct title matches first across the entire catalog!
            sql.push_str(
                " ORDER BY CASE WHEN v.name_norm LIKE ?3 THEN 0 ELSE 1 END,
                           CASE WHEN CAST(COALESCE(NULLIF(v.rating, ''), '0') AS REAL) BETWEEN 1.0 AND 9.7
                                THEN CAST(v.rating AS REAL) ELSE 0.0 END DESC,
                           CAST(COALESCE(NULLIF(v.year, ''), '0') AS INTEGER) DESC
                  LIMIT ?4",
            );
        } else {
            // Open-ended discovery: prefer realistic IMDb ratings (avoid bogus 10.0 spam) & newer titles
            sql.push_str(
                " ORDER BY CASE WHEN CAST(COALESCE(NULLIF(v.rating, ''), '0') AS REAL) BETWEEN 6.5 AND 9.6
                                THEN 0 ELSE 1 END,
                           CAST(COALESCE(NULLIF(v.year, ''), '0') AS INTEGER) DESC,
                           CAST(COALESCE(NULLIF(v.rating, ''), '0') AS REAL) DESC,
                           v.added_at DESC
                  LIMIT ?2",
            );
        }
        bind_values.push(rusqlite::types::Value::Integer(limit));

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_values.iter()), |r| {
                let item = VodItem {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    stream_id: r.get(2)?,
                    name: r.get(3)?,
                    category_id: r.get(4)?,
                    poster: r.get(5)?,
                    stream_url: r.get(6)?,
                    container_ext: r.get(7)?,
                    rating: r.get(8)?,
                    year: r.get(9)?,
                    plot: r.get(10)?,
                    cast: r.get(11)?,
                    director: r.get(12)?,
                    genre: r.get(13)?,
                    duration: r.get(14)?,
                    added_at: r.get(15)?,
                    is_favorite: r.get::<_, i64>(16)? != 0,
                    is_watched: false,
                    progress_sec: None,
                    duration_sec: None,
                };
                let cat_name: Option<String> = r.get(17)?;
                Ok((item, cat_name))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn list_series_candidates_for_ai(
        &self,
        profile_id: &str,
        search_terms: &[String],
        limit: i64,
    ) -> Result<Vec<(SeriesItem, Option<String>)>, String> {
        self.list_series_candidates_for_ai_inner(profile_id, search_terms, limit, true)
    }

    pub fn list_series_similar_candidates_for_ai(
        &self,
        profile_id: &str,
        search_terms: &[String],
        limit: i64,
    ) -> Result<Vec<(SeriesItem, Option<String>)>, String> {
        self.list_series_candidates_for_ai_inner(profile_id, search_terms, limit, false)
    }

    fn list_series_candidates_for_ai_inner(
        &self,
        profile_id: &str,
        search_terms: &[String],
        limit: i64,
        include_plot: bool,
    ) -> Result<Vec<(SeriesItem, Option<String>)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let terms_norm: Vec<String> = search_terms
            .iter()
            .map(|t| normalize_turkish(t))
            .filter(|t| !t.is_empty())
            .take(12)
            .collect();

        let mut sql = String::from(
            "SELECT s.id, s.profile_id, s.series_id, s.name, s.category_id, s.poster,
                    s.rating, s.year, s.plot, s.cast_members, s.director, s.genre, s.last_modified,
                    s.is_favorite, c.name
             FROM series_items s
             LEFT JOIN categories c
               ON c.profile_id = s.profile_id AND c.kind = 'series' AND c.category_id = s.category_id
             WHERE s.profile_id = ?1",
        );

        let mut bind_values: Vec<rusqlite::types::Value> =
            vec![rusqlite::types::Value::Text(profile_id.to_string())];

        if !terms_norm.is_empty() {
            let needles_joined = terms_norm.join("\x1f");
            let first_like = format!("%{}%", terms_norm[0]);
            bind_values.push(rusqlite::types::Value::Text(needles_joined));
            bind_values.push(rusqlite::types::Value::Text(first_like));
            if include_plot {
                sql.push_str(
                    " AND tr_match_any(COALESCE(s.name_norm, ''), \
                      COALESCE(s.genre, '') || ' ' || COALESCE(s.cast_members, '') || ' ' || \
                      COALESCE(s.director, '') || ' ' || COALESCE(c.name, '') || ' ' || \
                      COALESCE(s.plot, ''), ?2) = 1",
                );
            } else {
                sql.push_str(
                    " AND tr_match_any(COALESCE(s.name_norm, ''), \
                      COALESCE(s.genre, '') || ' ' || COALESCE(s.cast_members, '') || ' ' || \
                      COALESCE(s.director, '') || ' ' || COALESCE(c.name, ''), ?2) = 1",
                );
            }
            sql.push_str(
                " ORDER BY CASE WHEN s.name_norm LIKE ?3 THEN 0 ELSE 1 END,
                           CASE WHEN CAST(COALESCE(NULLIF(s.rating, ''), '0') AS REAL) BETWEEN 1.0 AND 9.7
                                THEN CAST(s.rating AS REAL) ELSE 0.0 END DESC,
                           CAST(COALESCE(NULLIF(s.year, ''), '0') AS INTEGER) DESC
                  LIMIT ?4",
            );
        } else {
            sql.push_str(
                " ORDER BY CASE WHEN CAST(COALESCE(NULLIF(s.rating, ''), '0') AS REAL) BETWEEN 6.5 AND 9.6
                                THEN 0 ELSE 1 END,
                           CAST(COALESCE(NULLIF(s.year, ''), '0') AS INTEGER) DESC,
                           CAST(COALESCE(NULLIF(s.rating, ''), '0') AS REAL) DESC,
                           s.last_modified DESC
                  LIMIT ?2",
            );
        }
        bind_values.push(rusqlite::types::Value::Integer(limit));

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_values.iter()), |r| {
                let item = SeriesItem {
                    id: r.get(0)?,
                    profile_id: r.get(1)?,
                    series_id: r.get(2)?,
                    name: r.get(3)?,
                    category_id: r.get(4)?,
                    poster: r.get(5)?,
                    rating: r.get(6)?,
                    year: r.get(7)?,
                    plot: r.get(8)?,
                    cast: r.get(9)?,
                    director: r.get(10)?,
                    genre: r.get(11)?,
                    last_modified: r.get(12)?,
                    is_favorite: r.get::<_, i64>(13)? != 0,
                    progress_sec: None,
                    duration_sec: None,
                    continue_label: None,
                };
                let cat_name: Option<String> = r.get(14)?;
                Ok((item, cat_name))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_turkish_characters_for_search() {
        assert_eq!(normalize_turkish("İSTANBUL"), "istanbul");
        assert_eq!(normalize_turkish("IŞIK ŞÖLENİ ĞÜÇ"), "isik soleni guc");
        assert_eq!(normalize_turkish("Sözcü TV"), "sozcu tv");
    }
}
