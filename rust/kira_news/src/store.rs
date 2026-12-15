//! The per-character news store. The SQLite file and schema are shared with the previous
//! implementation (`news_feed/news.sqlite3`), so existing data keeps working unchanged.
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use crate::identity::{compatible_categories, publisher_key, same_story};
use std::path::{Path, PathBuf};

pub const RETENTION_SECONDS: f64 = 7.0 * 24.0 * 3600.0;
pub const MAX_ITEMS_PER_CHARACTER: i64 = 180;
pub const CHARACTERS: [&str; 3] = ["kira", "ren", "mika"];
const PROTECTED: &str =
    "'gaming_rumor', 'gaming_community', 'gaming_report', 'gaming_social', 'iran_health'";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryState {
    pub status: String,
    pub revision_no: i64,
    pub updated_at: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PostRevision {
    pub revision_no: i64,
    pub revision_type: String,
    pub previous_title: String,
    pub previous_summary: String,
    pub current_title: String,
    pub current_summary: String,
    pub previous_url: String,
    pub current_url: String,
    pub evidence_snapshot: String,
    pub created_at: f64,
}

fn revision_numeric_tokens(value: &str) -> std::collections::BTreeSet<String> {
    let mut tokens = std::collections::BTreeSet::new();
    let mut current = String::new();
    for ch in value.chars() {
        let digit = match ch {
            '۰'..='۹' => Some((ch as u32 - '۰' as u32) as u8 + b'0'),
            '٠'..='٩' => Some((ch as u32 - '٠' as u32) as u8 + b'0'),
            '0'..='9' => Some(ch as u8),
            _ => None,
        };
        if let Some(digit) = digit {
            current.push(digit as char);
        } else if !current.is_empty() {
            tokens.insert(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() { tokens.insert(current); }
    tokens
}

fn classify_post_revision(previous_title: &str, previous_summary: &str, next_title: &str, next_summary: &str) -> Option<&'static str> {
    let old_title = clean(previous_title, 240);
    let new_title = clean(next_title, 240);
    let old_body = clean(previous_summary, 900);
    let new_body = clean(next_summary, 900);
    if old_title == new_title && old_body == new_body { return None; }
    let combined = format!("{} {}", next_title, next_summary).to_lowercase();
    if ["پس گرفته", "پس‌گرفته", "پس‌گرفته‌شده", "عقب‌نشینی از خبر", "retracted", "withdrawn"]
        .iter().any(|marker| combined.contains(marker)) {
        return Some("retraction");
    }
    if ["اصلاحیه", "تصحیح", "corrected", "correction"]
        .iter().any(|marker| combined.contains(marker)) {
        return Some("correction");
    }
    if ["گزارش‌های متناقض", "روایت‌های متناقض", "اطلاعات متناقض", "تکذیب", "رد کرد",
        "رد می‌کند", "رد شده", "متناقض", "تناقض", "روایت متفاوت",
        "conflicting reports", "disputed", "denied", "contradict"]
        .iter().any(|marker| combined.contains(marker)) {
        return Some("conflicting_report");
    }
    let old_words = old_body.split_whitespace().collect::<std::collections::BTreeSet<_>>();
    let new_words = new_body.split_whitespace().collect::<std::collections::BTreeSet<_>>();
    let changed = old_words.symmetric_difference(&new_words).count();
    let title_changed = old_title != new_title;
    let numeric_changed = revision_numeric_tokens(&old_body) != revision_numeric_tokens(&new_body);
    if numeric_changed || changed >= 4 || (title_changed && changed >= 2) || (old_body.is_empty() != new_body.is_empty()) {
        Some("material_update")
    } else {
        None
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceEvidence {
    pub url: String,
    pub source_label: String,
    pub publisher_key: String,
    pub published_at: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RankBreakdown {
    pub topic_fit: u8,
    pub freshness: u8,
    pub source_reliability: u8,
    pub corroboration: u8,
    pub materiality: u8,
    pub update_status: u8,
    pub total: u8,
    pub band: String,
}

#[derive(Clone, Debug, Default)]
pub struct NewItem {
    pub title: String,
    pub summary: String,
    pub url: String,
    pub image_url: String,
    pub published_at: String,
    pub category: String,
    pub source_label: String,
    pub is_post: bool,
    pub processed: bool,
    pub supporting_sources: Vec<SourceEvidence>,
    pub ranking: Option<RankBreakdown>,
    pub confidence: String,
    pub importance: String,
    pub sentiment: String,
    pub update_state: String,
    pub corroboration_count: usize,
    /// True when this story was already reviewed but not published and new evidence arrived.
    pub is_update: bool,
}

#[derive(Clone, Debug)]
pub struct Post {
    pub category: String,
    pub title: String,
    pub summary: String,
    pub source: String,
    pub url: String,
    pub image_url: String,
    pub published_at: String,
    pub first_seen_at: f64,
    pub expires_at: f64,
    pub region: String,
    pub story_key: String,
    pub confidence: String,
    pub importance: String,
    pub sentiment: String,
    pub update_state: String,
    pub corroboration_count: usize,
    pub updated_at: f64,
    pub sources: Vec<SourceEvidence>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceHealth {
    pub source_key: String,
    pub source_label: String,
    pub status: String,
    pub last_attempt_at: f64,
    pub last_success_at: f64,
    pub item_count: usize,
    pub duration_ms: u64,
    pub error_code: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacterHealth {
    pub status: String,
    pub source_count: usize,
    pub healthy_sources: usize,
    pub empty_sources: usize,
    pub failed_sources: usize,
    pub stale_sources: usize,
    pub last_attempt_at: f64,
    pub oldest_last_success_at: f64,
}

pub struct NewsStore {
    path: PathBuf,
}

fn clean(v: &str, limit: usize) -> String {
    v.replace('\0', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// (canonical url, lowercase host); empty when the URL is not a plain http(s) URL.
pub fn canonical_url(raw: &str) -> (String, String) {
    let raw = raw.trim();
    let head: String = raw.chars().take(8).collect::<String>().to_lowercase();
    let (scheme, rest) = if head.starts_with("https://") {
        ("https", &raw[8..])
    } else if head.starts_with("http://") {
        ("http", &raw[7..])
    } else {
        return (String::new(), String::new());
    };
    let rest = rest.split('#').next().unwrap_or("");
    let (authority, tail) = match rest.find(['/', '?']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.contains('@') || authority.is_empty() {
        return (String::new(), String::new());
    }
    let authority = authority.to_lowercase();
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => (h.to_owned(), p.to_owned()),
        _ => (authority.clone(), String::new()),
    };
    if host.is_empty() {
        return (String::new(), String::new());
    }
    let is_default_port = (scheme == "http" && port == "80")
        || (scheme == "https" && port == "443");
    let netloc = if port.is_empty() || is_default_port {
        host.clone()
    } else {
        format!("{host}:{port}")
    };
    let (path, query) = match tail.split_once('?') {
        Some((p, q)) => (p, q),
        None => (tail, ""),
    };
    let path = path.trim_end_matches('/');
    let path = if path.is_empty() { "/" } else { path };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|kv| !kv.is_empty())
        .filter(|kv| {
            let k = kv.split('=').next().unwrap_or("").to_lowercase();
            !k.starts_with("utm_")
                && !matches!(
                    k.as_str(),
                    "fbclid" | "gclid" | "mc_cid" | "mc_eid" | "ref" | "source"
                )
        })
        .collect();
    let q = if kept.is_empty() {
        String::new()
    } else {
        format!("?{}", kept.join("&"))
    };
    (format!("{scheme}://{netloc}{path}{q}"), host)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn offset_seconds(tz: &str) -> Option<i64> {
    let tz = tz.trim();
    match tz {
        "" | "Z" | "z" | "GMT" | "UT" | "UTC" => Some(0),
        _ => {
            let (sign, digits) = match tz.as_bytes().first()? {
                b'+' => (1, &tz[1..]),
                b'-' => (-1, &tz[1..]),
                _ => return None,
            };
            let digits: String = digits.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.len() != 4 && digits.len() != 2 {
                return None;
            }
            let h: i64 = digits[..2].parse().ok()?;
            let m: i64 = if digits.len() == 4 {
                digits[2..].parse().ok()?
            } else {
                0
            };
            Some(sign * (h * 3600 + m * 60))
        }
    }
}

/// Seconds since the Unix epoch for ISO-8601 or RFC-2822 timestamps; None when unreadable.
pub fn published_epoch(value: &str) -> Option<f64> {
    let v = clean(value, 100);
    if v.is_empty() {
        return None;
    }
    // ISO 8601: YYYY-MM-DD[T ]HH:MM[:SS[.fff]][Z|±HH[:MM]]
    let b = v.as_bytes();
    if b.len() >= 10 && b[4] == b'-' && b[7] == b'-' {
        let y: i64 = v[0..4].parse().ok()?;
        let mo: i64 = v[5..7].parse().ok()?;
        let d: i64 = v[8..10].parse().ok()?;
        let (mut hh, mut mi, mut ss, mut tz) = (0i64, 0i64, 0i64, "");
        if v.len() > 10 {
            let t = &v[11..];
            hh = t.get(0..2)?.parse().ok()?;
            mi = t.get(3..5)?.parse().ok()?;
            let mut rest = &t[5..];
            if let Some(r) = rest.strip_prefix(':') {
                ss = r.get(0..2)?.parse().ok()?;
                rest = &r[2..];
            }
            if let Some(r) = rest.strip_prefix('.') {
                rest = r.trim_start_matches(|c: char| c.is_ascii_digit());
            }
            tz = rest;
        }
        let off = offset_seconds(tz)?;
        return Some((days_from_civil(y, mo, d) * 86_400 + hh * 3600 + mi * 60 + ss - off) as f64);
    }
    // RFC 2822: [Www, ]DD Mon YYYY HH:MM[:SS] TZ
    let s = v.split_once(',').map(|(_, r)| r.trim()).unwrap_or(&v);
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() < 4 {
        return None;
    }
    let d: i64 = parts[0].parse().ok()?;
    let mo = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| parts[1].to_lowercase().starts_with(m))? as i64
        + 1;
    let y: i64 = parts[2].parse().ok()?;
    let mut t = parts[3].split(':');
    let hh: i64 = t.next()?.parse().ok()?;
    let mi: i64 = t.next()?.parse().ok()?;
    let ss: i64 = t.next().map_or(Some(0), |x| x.parse().ok())?;
    let off = offset_seconds(parts.get(4).copied().unwrap_or(""))?;
    Some((days_from_civil(y, mo, d) * 86_400 + hh * 3600 + mi * 60 + ss - off) as f64)
}

fn story_key_from_url(url: &str) -> String {
    // Keep the full canonical URL as the fallback identity: unlike a short hash,
    // this cannot silently merge unrelated stories through a hash collision.
    format!("url:{url}")
}

fn resolve_story_key(
    tx: &Transaction<'_>, character: &str, category: &str, title: &str, url: &str, published_at: &str, now: f64,
) -> Result<String, String> {
    let mut statement = tx.prepare(
        "SELECT id,story_key,category,title,url,published_at FROM news_items
         WHERE character_id=?1 AND expires_at > ?2 ORDER BY first_seen_at DESC LIMIT 180"
    ).map_err(|e| e.to_string())?;
    let rows = statement.query_map(params![character, now], |row| Ok((
        row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?,
        row.get::<_, String>(3)?, row.get::<_, String>(4)?, row.get::<_, String>(5)?
    ))).map_err(|e| e.to_string())?;
    let candidates = rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    drop(statement);
    for (id, existing_key, existing_category, existing_title, existing_url, existing_date) in candidates {
        if compatible_categories(&existing_category, category) && same_story(&existing_title, &existing_url, &existing_date, title, url, published_at) {
            let key = if existing_key.is_empty() { story_key_from_url(&canonical_url(&existing_url).0) } else { existing_key };
            tx.execute("UPDATE news_items SET story_key=?1 WHERE id=?2 AND story_key=''", params![key, id])
                .map_err(|e| e.to_string())?;
            return Ok(key);
        }
    }
    Ok(story_key_from_url(url))
}

impl NewsStore {
    pub fn open(data_dir: &Path) -> Result<Self, String> {
        let root = data_dir.join("news_feed");
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let s = Self {
            path: root.join("news.sqlite3"),
        };
        s.backup_before_revision_migration()?;
        s.backup_before_metadata_migration()?;
        s.ensure_schema()?;
        s.backfill_story_identity()?;
        Ok(s)
    }

    /// Preserve the pre-migration database before introducing the revision ledger.
    /// The migration itself is additive and transactional; this snapshot is a recovery point.
    fn backup_before_revision_migration(&self) -> Result<(), String> {
        if !self.path.is_file() { return Ok(()); }
        let db = self.db()?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| e.to_string())?;
        let (busy, log_frames, checkpointed): (i64, i64, i64) = db
            .query_row("PRAGMA wal_checkpoint(FULL)", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(|e| format!("news migration WAL checkpoint failed: {e}"))?;
        if busy != 0 || (log_frames >= 0 && checkpointed < log_frames) {
            return Err("news migration backup refused: WAL checkpoint was incomplete".into());
        }
        drop(db);
        if version >= 4 { return Ok(()); }
        let mut backup = self.path.with_extension("sqlite3.pre-opt056.bak");
        if backup.exists() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?.as_millis();
            backup = self.path.with_extension(format!("sqlite3.pre-opt056-{stamp}.bak"));
        }
        std::fs::copy(&self.path, backup).map_err(|e| format!("news migration backup failed: {e}"))?;
        Ok(())
    }

    /// Preserve the v4 story/revision database before adding structured AIWU metadata.
    fn backup_before_metadata_migration(&self) -> Result<(), String> {
        if !self.path.is_file() { return Ok(()); }
        let db = self.db()?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| e.to_string())?;
        let (busy, log_frames, checkpointed): (i64, i64, i64) = db
            .query_row("PRAGMA wal_checkpoint(FULL)", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .map_err(|e| format!("news metadata WAL checkpoint failed: {e}"))?;
        if busy != 0 || (log_frames >= 0 && checkpointed < log_frames) {
            return Err("news metadata backup refused: WAL checkpoint was incomplete".into());
        }
        drop(db);
        if version >= 5 { return Ok(()); }
        let mut backup = self.path.with_extension("sqlite3.pre-opt058.bak");
        if backup.exists() {
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                .map_err(|e| e.to_string())?.as_millis();
            backup = self.path.with_extension(format!("sqlite3.pre-opt058-{stamp}.bak"));
        }
        std::fs::copy(&self.path, backup).map_err(|e| format!("news metadata migration backup failed: {e}"))?;
        Ok(())
    }

    fn db(&self) -> Result<Connection, String> {
        let c = Connection::open(&self.path).map_err(|e| e.to_string())?;
        c.busy_timeout(std::time::Duration::from_secs(20))
            .map_err(|e| e.to_string())?;
        Ok(c)
    }

    fn ensure_schema(&self) -> Result<(), String> {
        let mut db = self.db()?;
        db.pragma_update(None, "journal_mode", "WAL").map_err(|e| e.to_string())?;
        db.pragma_update(None, "synchronous", "NORMAL").map_err(|e| e.to_string())?;
        let current_version: i64 = db.pragma_query_value(None,"user_version",|row|row.get(0))
            .map_err(|e| e.to_string())?;
        if current_version > 5 { return Err(format!("news database schema version {current_version} is newer than supported version 5")); }
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS news_items (
                id INTEGER PRIMARY KEY, character_id TEXT NOT NULL, category TEXT NOT NULL,
                title TEXT NOT NULL, summary TEXT NOT NULL, source TEXT NOT NULL, url TEXT NOT NULL,
                image_url TEXT NOT NULL DEFAULT '', url_key TEXT NOT NULL,
                published_at TEXT NOT NULL DEFAULT '', first_seen_at REAL NOT NULL,
                expires_at REAL NOT NULL, region TEXT NOT NULL DEFAULT '',
                is_post INTEGER NOT NULL DEFAULT 0, processed INTEGER NOT NULL DEFAULT 0,
                story_key TEXT NOT NULL DEFAULT '');
             CREATE UNIQUE INDEX IF NOT EXISTS ux_news_character_url ON news_items(character_id, url_key);
             CREATE TABLE IF NOT EXISTS news_feed_runs (
                character_id TEXT PRIMARY KEY, refreshed_at REAL NOT NULL,
                item_count INTEGER NOT NULL DEFAULT 0, last_error TEXT NOT NULL DEFAULT '');
             CREATE TABLE IF NOT EXISTS news_story_evidence (
                character_id TEXT NOT NULL, story_key TEXT NOT NULL, canonical_url TEXT NOT NULL,
                source_label TEXT NOT NULL, publisher_key TEXT NOT NULL, published_at TEXT NOT NULL DEFAULT '',
                first_seen_at REAL NOT NULL, PRIMARY KEY(character_id, canonical_url));
             CREATE INDEX IF NOT EXISTS ix_news_story_evidence ON news_story_evidence(character_id, story_key);
             CREATE TABLE IF NOT EXISTS news_story_state (
                character_id TEXT NOT NULL, story_key TEXT NOT NULL,
                status TEXT NOT NULL DEFAULT 'published', revision_no INTEGER NOT NULL DEFAULT 1,
                updated_at REAL NOT NULL, PRIMARY KEY(character_id,story_key));
             CREATE TABLE IF NOT EXISTS news_post_revisions (
                id INTEGER PRIMARY KEY, character_id TEXT NOT NULL, story_key TEXT NOT NULL,
                revision_no INTEGER NOT NULL, revision_type TEXT NOT NULL,
                previous_title TEXT NOT NULL DEFAULT '', previous_summary TEXT NOT NULL DEFAULT '',
                current_title TEXT NOT NULL, current_summary TEXT NOT NULL,
                previous_url TEXT NOT NULL DEFAULT '', current_url TEXT NOT NULL,
                evidence_snapshot TEXT NOT NULL DEFAULT '[]', created_at REAL NOT NULL,
                UNIQUE(character_id,story_key,revision_no));
             CREATE INDEX IF NOT EXISTS ix_news_post_revisions_story
                ON news_post_revisions(character_id,story_key,revision_no);
             CREATE TABLE IF NOT EXISTS news_source_health (
                character_id TEXT NOT NULL, source_key TEXT NOT NULL,
                source_label TEXT NOT NULL, status TEXT NOT NULL,
                last_attempt_at REAL NOT NULL, last_success_at REAL NOT NULL DEFAULT 0,
                item_count INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0,
                error_code TEXT NOT NULL DEFAULT '',
                PRIMARY KEY(character_id, source_key));",
        )
        .map_err(|e| e.to_string())?;
        let has_story_key = {
            let mut statement = tx.prepare("PRAGMA table_info(news_items)").map_err(|e| e.to_string())?;
            let columns = statement.query_map([], |row| row.get::<_, String>(1)).map_err(|e| e.to_string())?;
            columns.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?.iter().any(|name| name == "story_key")
        };
        if !has_story_key {
            tx.execute("ALTER TABLE news_items ADD COLUMN story_key TEXT NOT NULL DEFAULT ''", [])
                .map_err(|e| e.to_string())?;
        }
        for (column, declaration) in [
            ("confidence", "TEXT NOT NULL DEFAULT ''"),
            ("importance", "TEXT NOT NULL DEFAULT ''"),
            ("sentiment", "TEXT NOT NULL DEFAULT ''"),
            ("update_state", "TEXT NOT NULL DEFAULT 'new'"),
            ("corroboration_count", "INTEGER NOT NULL DEFAULT 0"),
            ("updated_at", "REAL NOT NULL DEFAULT 0"),
        ] {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('news_items') WHERE name=?1)",
                params![column], |row| row.get(0)
            ).map_err(|e| e.to_string())?;
            if !exists {
                tx.execute_batch(&format!("ALTER TABLE news_items ADD COLUMN {column} {declaration}"))
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.pragma_update(None, "user_version", 5).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    /// Add story identities and provenance for rows written by pre-identity versions.
    /// The migration is additive and never deletes or rewrites editorial content.
    fn backfill_story_identity(&self) -> Result<(), String> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
        let rows = {
            let mut statement = tx.prepare(
                "SELECT id,character_id,category,title,url,published_at,source,story_key
                 FROM news_items ORDER BY character_id,first_seen_at,id"
            ).map_err(|e| e.to_string())?;
            let mapped = statement.query_map([], |row| Ok((
                row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?,
                row.get::<_, String>(3)?, row.get::<_, String>(4)?, row.get::<_, String>(5)?,
                row.get::<_, String>(6)?, row.get::<_, String>(7)?
            ))).map_err(|e| e.to_string())?;
            mapped.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
        };
        let mut known: Vec<(String,String,String,String,String,String)> = Vec::new();
        for (id, character, category, title, url, published, source, stored_key) in rows {
            let (canonical, _) = canonical_url(&url);
            if canonical.is_empty() { continue; }
            let mut matched_key = None;
            if stored_key.is_empty() {
                for existing in &known {
                    if existing.0.as_str() == character.as_str()
                        && compatible_categories(existing.1.as_str(), category.as_str())
                        && same_story(
                            existing.2.as_str(), existing.3.as_str(), existing.4.as_str(),
                            title.as_str(), canonical.as_str(), published.as_str()
                        )
                    {
                        matched_key = Some(existing.5.clone());
                        break;
                    }
                }
            }
            let key = if !stored_key.is_empty() {
                stored_key
            } else {
                matched_key.unwrap_or_else(|| story_key_from_url(&canonical))
            };
            tx.execute("UPDATE news_items SET story_key=?1 WHERE id=?2 AND story_key=''", params![key, id])
                .map_err(|e| e.to_string())?;
            let publisher = publisher_key(&source, &canonical);
            tx.execute(
                "INSERT INTO news_story_evidence(character_id,story_key,canonical_url,source_label,publisher_key,published_at,first_seen_at)
                 SELECT character_id,?1,url_key,source,?2,published_at,first_seen_at FROM news_items WHERE id=?3
                 ON CONFLICT(character_id,canonical_url) DO NOTHING",
                params![key, publisher, id],
            ).map_err(|e| e.to_string())?;
            known.push((character, category, title, canonical, published, key));
        }
        // Seed an auditable baseline for posts created before the revision ledger existed.
        tx.execute(
            "INSERT OR IGNORE INTO news_story_state(character_id,story_key,status,revision_no,updated_at)
             SELECT character_id,story_key,'published',1,0
             FROM news_items WHERE is_post=1 AND story_key!=''",
            [],
        ).map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT OR IGNORE INTO news_post_revisions(
                character_id,story_key,revision_no,revision_type,current_title,current_summary,current_url,evidence_snapshot,created_at)
             SELECT n.character_id,n.story_key,1,'initial',n.title,n.summary,n.url,
                COALESCE((SELECT json_group_array(json_object(
                    'url',e.canonical_url,'source_label',e.source_label,
                    'publisher_key',e.publisher_key,'published_at',e.published_at))
                    FROM news_story_evidence e WHERE e.character_id=n.character_id AND e.story_key=n.story_key),'[]'),
                n.first_seen_at
             FROM news_items n WHERE n.is_post=1 AND n.story_key!=''",
            [],
        ).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn purge_expired(&self, now: f64) -> Result<usize, String> {
        let db = self.db()?;
        let removed = db.execute("DELETE FROM news_items WHERE expires_at <= ?1", params![now])
            .map_err(|e| e.to_string())?;
        db.execute(
            "DELETE FROM news_story_evidence WHERE NOT EXISTS (
                SELECT 1 FROM news_items n WHERE n.character_id=news_story_evidence.character_id
                  AND n.story_key=news_story_evidence.story_key)",
            [],
        ).map_err(|e| e.to_string())?;
        db.execute(
            "DELETE FROM news_post_revisions WHERE NOT EXISTS (
                SELECT 1 FROM news_items n WHERE n.character_id=news_post_revisions.character_id
                  AND n.story_key=news_post_revisions.story_key)",
            [],
        ).map_err(|e| e.to_string())?;
        db.execute(
            "DELETE FROM news_story_state WHERE NOT EXISTS (
                SELECT 1 FROM news_items n WHERE n.character_id=news_story_state.character_id
                  AND n.story_key=news_story_state.story_key)",
            [],
        ).map_err(|e| e.to_string())?;
        Ok(removed)
    }

    pub fn upsert_items(
        &self,
        character: &str,
        items: &[NewItem],
        region: &str,
        now: f64,
    ) -> Result<usize, String> {
        if !CHARACTERS.contains(&character) {
            return Ok(0);
        }
        let mut rows = Vec::new();
        for it in items {
            let title = clean(&it.title, 240);
            let (url, host) = canonical_url(&it.url);
            if title.is_empty() || url.is_empty() {
                continue;
            }
            let mut published_at = clean(&it.published_at, 80);
            let mut epoch = published_epoch(&published_at);
            if epoch.is_some_and(|e| e < now - RETENTION_SECONDS) {
                continue;
            }
            if epoch.is_some_and(|e| e > now + 86_400.0) {
                published_at.clear();
                epoch = None;
            }
            let category = Some(clean(&it.category, 48))
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| "general".into());
            let mut expires = now + RETENTION_SECONDS;
            if let Some(e) = epoch {
                expires = expires.min(e + RETENTION_SECONDS);
            }
            let image =
                if it.image_url.starts_with("http://") || it.image_url.starts_with("https://") {
                    clean(&it.image_url, 1500)
                } else {
                    String::new()
                };
            let source = Some(clean(&it.source_label, 100))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| clean(&host, 100));
            rows.push((
                category,
                title,
                clean(&it.summary, 900),
                source,
                url,
                image,
                published_at,
                expires,
                it.is_post as i64,
                (it.is_post || it.processed) as i64,
                it.supporting_sources.clone(),
                clean(&it.confidence, 24),
                clean(&it.importance, 16),
                clean(&it.sentiment, 16),
                clean(&it.update_state, 16),
                it.corroboration_count.min(1000) as i64,
            ));
        }
        self.purge_expired(now)?;
        if rows.is_empty() {
            return Ok(0);
        }
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
        let sql = format!(
            "INSERT INTO news_items(character_id, category, title, summary, source, url, image_url, url_key,
                published_at, first_seen_at, expires_at, region, is_post, processed, story_key,
                confidence, importance, sentiment, update_state, corroboration_count, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?6,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?9)
             ON CONFLICT(character_id, url_key) DO UPDATE SET
                category=CASE
                    WHEN news_items.is_post=1 AND excluded.is_post=0 THEN news_items.category
                    WHEN excluded.category IN ({p}) THEN excluded.category
                    WHEN news_items.category IN ({p}) THEN news_items.category
                    ELSE excluded.category END,
                title=CASE WHEN news_items.is_post=1 AND excluded.is_post=0 THEN news_items.title ELSE excluded.title END,
                summary=CASE WHEN news_items.is_post=1 AND excluded.is_post=0 THEN news_items.summary ELSE excluded.summary END,
                source=CASE
                    WHEN news_items.is_post=1 AND excluded.is_post=0 THEN news_items.source
                    WHEN excluded.category IN ({p}) THEN excluded.source
                    WHEN news_items.category IN ({p}) THEN news_items.source
                    ELSE excluded.source END,
                url=excluded.url,
                story_key=excluded.story_key,
                image_url=CASE WHEN excluded.image_url != '' THEN excluded.image_url ELSE news_items.image_url END,
                published_at=CASE WHEN excluded.published_at != '' THEN excluded.published_at ELSE news_items.published_at END,
                expires_at=MIN(news_items.expires_at, excluded.expires_at),
                region=excluded.region,
                is_post=MAX(news_items.is_post, excluded.is_post),
                confidence=CASE WHEN excluded.confidence!='' THEN excluded.confidence ELSE news_items.confidence END,
                importance=CASE WHEN excluded.importance!='' THEN excluded.importance ELSE news_items.importance END,
                sentiment=CASE WHEN excluded.sentiment!='' THEN excluded.sentiment ELSE news_items.sentiment END,
                update_state=CASE WHEN excluded.update_state!='new' THEN excluded.update_state ELSE news_items.update_state END,
                corroboration_count=MAX(news_items.corroboration_count,excluded.corroboration_count),
                updated_at=CASE WHEN excluded.is_post=1 THEN excluded.updated_at ELSE news_items.updated_at END,
                processed=CASE
                    WHEN news_items.is_post=0 AND excluded.is_post=0
                         AND (news_items.title != excluded.title OR news_items.summary != excluded.summary) THEN 0
                    ELSE MAX(news_items.processed, excluded.processed) END",
            p = PROTECTED
        );
        let n = rows.len();
        for r in &rows {
            let story_key = resolve_story_key(&tx, character, &r.0, &r.1, &r.4, &r.6, now)?;
            let existing_post: Option<(i64,String,String,String)> = if r.8 == 1 {
                tx.query_row(
                    "SELECT id,title,summary,url FROM news_items
                     WHERE character_id=?1 AND story_key=?2 AND is_post=1
                     ORDER BY first_seen_at,id LIMIT 1",
                    params![character, story_key],
                    |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
                ).optional().map_err(|e| e.to_string())?
            } else { None };

            if let Some((post_id, previous_title, previous_summary, previous_url)) = existing_post {
                let latest: Option<(String,String)> = tx.query_row(
                    "SELECT current_title,current_summary FROM news_post_revisions
                     WHERE character_id=?1 AND story_key=?2 ORDER BY revision_no DESC LIMIT 1",
                    params![character,story_key], |row| Ok((row.get(0)?,row.get(1)?))
                ).optional().map_err(|e| e.to_string())?;
                let is_duplicate_revision = latest.as_ref()
                    .is_some_and(|(title,summary)| title == &r.1 && summary == &r.2);
                let revision_type = if is_duplicate_revision { None } else {
                    classify_post_revision(&previous_title, &previous_summary, &r.1, &r.2)
                };
                if let Some(revision_type) = revision_type {
                    let revision_no: i64 = tx.query_row(
                        "SELECT COALESCE(MAX(revision_no),0)+1 FROM news_post_revisions
                         WHERE character_id=?1 AND story_key=?2",
                        params![character, story_key], |row| row.get(0)
                    ).map_err(|e| e.to_string())?;
                    let evidence_json = serde_json::json!(r.10.iter().map(|source| serde_json::json!({
                        "url": canonical_url(&source.url).0,
                        "source_label": clean(&source.source_label,100),
                        "publisher_key": clean(&source.publisher_key,160),
                        "published_at": clean(&source.published_at,80)
                    })).collect::<Vec<_>>()).to_string();
                    tx.execute(
                        "INSERT INTO news_post_revisions(
                            character_id,story_key,revision_no,revision_type,
                            previous_title,previous_summary,current_title,current_summary,
                            previous_url,current_url,evidence_snapshot,created_at)
                         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                        params![character,story_key,revision_no,revision_type,
                            previous_title,previous_summary,r.1,r.2,previous_url,r.4,evidence_json,now],
                    ).map_err(|e| e.to_string())?;
                    let status = match revision_type {
                        "retraction" => "retracted",
                        "correction" => "corrected",
                        "conflicting_report" => "conflicting",
                        _ => "published",
                    };
                    let display_state = match revision_type {
                        "retraction" => "retracted",
                        "correction" => "corrected",
                        "conflicting_report" => "conflicting",
                        _ => "updated",
                    };
                    tx.execute(
                        "INSERT INTO news_story_state(character_id,story_key,status,revision_no,updated_at)
                         VALUES (?1,?2,?3,?4,?5)
                         ON CONFLICT(character_id,story_key) DO UPDATE SET
                            status=excluded.status,revision_no=excluded.revision_no,updated_at=excluded.updated_at",
                        params![character,story_key,status,revision_no,now],
                    ).map_err(|e| e.to_string())?;
                    if revision_type == "conflicting_report" {
                        tx.execute(
                            "UPDATE news_items SET summary=CASE
                                WHEN instr(summary,'گزارش‌های متناقض')>0 THEN summary
                                ELSE summary || char(10) || char(10) || '⚠️ گزارش‌های متناقض درباره این خبر منتشر شده است.' END
                             WHERE id=?1",
                            params![post_id],
                        ).map_err(|e| e.to_string())?;
                    } else {
                        let visible_summary = match revision_type {
                            "retraction" => format!("⚠️ این خبر پس گرفته شده است.\n\n{}", r.2),
                            "correction" => format!("اصلاحیه: {}", r.2),
                            _ => r.2.clone(),
                        };
                        tx.execute(
                            "UPDATE news_items SET category=?1,title=?2,summary=?3,source=?4,url=?5,
                                image_url=CASE WHEN ?6!='' THEN ?6 ELSE image_url END,
                                published_at=CASE WHEN ?7!='' THEN ?7 ELSE published_at END,
                                expires_at=MAX(expires_at,?8),region=?9,
                                confidence=CASE WHEN ?10!='' THEN ?10 ELSE confidence END,
                                importance=CASE WHEN ?11!='' THEN ?11 ELSE importance END,
                                sentiment=CASE WHEN ?12!='' THEN ?12 ELSE sentiment END,
                                update_state=?13,corroboration_count=MAX(corroboration_count,?14),updated_at=?15
                             WHERE id=?16",
                            params![r.0,r.1,visible_summary,r.3,r.4,r.5,r.6,r.7,clean(region,220),
                                r.11,r.12,r.13,display_state,r.15,now,post_id],
                        ).map_err(|e| e.to_string())?;
                    }
                }
            } else {
                tx.execute(
                    &sql,
                    params![
                        character,r.0,r.1,r.2,r.3,r.4,r.5,r.6,now,r.7,
                        clean(region,220),r.8,r.9,story_key,r.11,r.12,r.13,r.14,r.15
                    ],
                ).map_err(|e| e.to_string())?;
                if r.8 == 1 {
                    tx.execute(
                        "INSERT OR IGNORE INTO news_story_state(character_id,story_key,status,revision_no,updated_at)
                         VALUES (?1,?2,'published',1,0)",
                        params![character,story_key],
                    ).map_err(|e| e.to_string())?;
                    tx.execute(
                        "INSERT OR IGNORE INTO news_post_revisions(
                            character_id,story_key,revision_no,revision_type,current_title,current_summary,current_url,evidence_snapshot,created_at)
                         VALUES (?1,?2,1,'initial',?3,?4,?5,'[]',?6)",
                        params![character,story_key,r.1,r.2,r.4,now],
                    ).map_err(|e| e.to_string())?;
                }
            }
            let evidence = if r.10.is_empty() {
                vec![SourceEvidence {
                    url: r.4.clone(), source_label: r.3.clone(),
                    publisher_key: publisher_key(&r.3, &r.4), published_at: r.6.clone(),
                }]
            } else { r.10.clone() };
            for source in evidence {
                let (canonical, _) = canonical_url(&source.url);
                if canonical.is_empty() { continue; }
                let key = if source.publisher_key.is_empty() {
                    publisher_key(&source.source_label, &canonical)
                } else { source.publisher_key.clone() };
                tx.execute(
                    "INSERT INTO news_story_evidence(character_id,story_key,canonical_url,source_label,publisher_key,published_at,first_seen_at)
                     VALUES (?1,?2,?3,?4,?5,?6,?7)
                     ON CONFLICT(character_id,canonical_url) DO UPDATE SET
                        story_key=excluded.story_key, source_label=excluded.source_label,
                        publisher_key=excluded.publisher_key,
                        published_at=CASE WHEN excluded.published_at!='' THEN excluded.published_at ELSE news_story_evidence.published_at END",
                    params![character, story_key, canonical, clean(&source.source_label,100),
                        clean(&key,160), clean(&source.published_at,80), now],
                ).map_err(|e| e.to_string())?;
            }
            if r.8 == 0 {
                let has_published_post: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM news_items WHERE character_id=?1 AND story_key=?2 AND is_post=1)",
                    params![character,story_key], |row| row.get(0)
                ).map_err(|e| e.to_string())?;
                if has_published_post {
                    let publisher = publisher_key(&r.3,&r.4);
                    let prior_same_publisher: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM news_story_evidence
                         WHERE character_id=?1 AND story_key=?2 AND publisher_key=?3
                           AND (canonical_url!=?4 OR first_seen_at < ?5))",
                        params![character,story_key,publisher,r.4,now], |row| row.get(0)
                    ).map_err(|e| e.to_string())?;
                    tx.execute(
                        "UPDATE news_items SET update_state=?1
                         WHERE character_id=?2 AND url_key=?3 AND is_post=0",
                        params![if prior_same_publisher { "duplicate" } else { "updated" },
                            character,r.4],
                    ).map_err(|e| e.to_string())?;
                }
            }
            if r.8 == 1 {
                tx.execute(
                    "UPDATE news_post_revisions SET evidence_snapshot=COALESCE((
                        SELECT json_group_array(json_object(
                            'url',canonical_url,'source_label',source_label,
                            'publisher_key',publisher_key,'published_at',published_at))
                        FROM news_story_evidence WHERE character_id=?1 AND story_key=?2),'[]')
                     WHERE character_id=?1 AND story_key=?2
                       AND revision_no=(SELECT MAX(revision_no) FROM news_post_revisions
                                        WHERE character_id=?1 AND story_key=?2)",
                    params![character,story_key],
                ).map_err(|e| e.to_string())?;
            }
        }
        tx.execute(
            "DELETE FROM news_items WHERE character_id = ?1 AND id NOT IN (
                SELECT id FROM news_items WHERE character_id = ?1 ORDER BY first_seen_at DESC, id DESC LIMIT ?2)",
            params![character, MAX_ITEMS_PER_CHARACTER],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM news_story_evidence WHERE NOT EXISTS (
                SELECT 1 FROM news_items n WHERE n.character_id=news_story_evidence.character_id
                  AND n.story_key=news_story_evidence.story_key)",
            [],
        ).map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM news_post_revisions WHERE NOT EXISTS (
                SELECT 1 FROM news_items n WHERE n.character_id=news_post_revisions.character_id
                  AND n.story_key=news_post_revisions.story_key)",
            [],
        ).map_err(|e| e.to_string())?;
        tx.execute(
            "DELETE FROM news_story_state WHERE NOT EXISTS (
                SELECT 1 FROM news_items n WHERE n.character_id=news_story_state.character_id
                  AND n.story_key=news_story_state.story_key)",
            [],
        ).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    /// Current lifecycle state for a published story. The key is scoped to its character.
    pub fn story_state(&self, character: &str, story_key: &str) -> Result<Option<StoryState>, String> {
        if !CHARACTERS.contains(&character) { return Err("unknown news character".into()); }
        let db = self.db()?;
        db.query_row(
            "SELECT status,revision_no,updated_at FROM news_story_state
             WHERE character_id=?1 AND story_key=?2",
            params![character,story_key],
            |row| Ok(StoryState { status: row.get(0)?, revision_no: row.get(1)?, updated_at: row.get(2)? }),
        ).optional().map_err(|e| e.to_string())
    }

    /// Auditable snapshots, oldest first; provenance is retained as a JSON evidence snapshot.
    pub fn post_revisions(&self, character: &str, story_key: &str) -> Result<Vec<PostRevision>, String> {
        if !CHARACTERS.contains(&character) { return Err("unknown news character".into()); }
        let db = self.db()?;
        let mut statement = db.prepare(
            "SELECT revision_no,revision_type,previous_title,previous_summary,current_title,current_summary,
                    previous_url,current_url,evidence_snapshot,created_at
             FROM news_post_revisions WHERE character_id=?1 AND story_key=?2 ORDER BY revision_no"
        ).map_err(|e| e.to_string())?;
        let rows = statement.query_map(params![character,story_key], |row| Ok(PostRevision {
            revision_no: row.get(0)?, revision_type: row.get(1)?,
            previous_title: row.get(2)?, previous_summary: row.get(3)?,
            current_title: row.get(4)?, current_summary: row.get(5)?,
            previous_url: row.get(6)?, current_url: row.get(7)?,
            evidence_snapshot: row.get(8)?, created_at: row.get(9)?,
        })).map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>,_>>().map_err(|e| e.to_string())
    }

    /// Model-authored posts only, newest first (by publication time when known).
    pub fn list_posts(&self, character: &str, limit: usize, now: f64) -> Result<Vec<Post>, String> {
        self.list_posts_page(character, limit, 0, now)
    }

    /// Retained news is capped at MAX_ITEMS_PER_CHARACTER, so sort the complete bounded
    /// set before slicing. This keeps pages globally ordered by publication time.
    pub fn list_posts_page(
        &self,
        character: &str,
        limit: usize,
        offset: usize,
        now: f64,
    ) -> Result<Vec<Post>, String> {
        if !CHARACTERS.contains(&character) {
            return Err("unknown news character".into());
        }
        if !self.path.is_file() {
            return Err("news database file is missing".into());
        }
        let db = self.db()?;
        let mut st = db
            .prepare(
                "SELECT n.category,n.title,n.summary,n.source,n.url,n.image_url,n.published_at,
                        n.first_seen_at,n.expires_at,n.region,n.story_key,n.confidence,n.importance,n.sentiment,
                        CASE
                          WHEN s.status='corrected' THEN 'corrected'
                          WHEN s.status='retracted' THEN 'retracted'
                          WHEN s.status='conflicting' THEN 'conflicting'
                          WHEN COALESCE(s.revision_no,1)>1 THEN 'updated'
                          WHEN EXISTS (SELECT 1 FROM news_items observation
                            WHERE observation.character_id=n.character_id
                              AND observation.story_key=n.story_key AND observation.is_post=0
                              AND observation.update_state='updated') THEN 'updated'
                          WHEN EXISTS (SELECT 1 FROM news_items observation
                            WHERE observation.character_id=n.character_id
                              AND observation.story_key=n.story_key AND observation.is_post=0
                              AND observation.update_state='duplicate') THEN 'duplicate'
                          ELSE 'new' END,
                        MAX(n.corroboration_count,
                            (SELECT COUNT(DISTINCT e.publisher_key) FROM news_story_evidence e
                             WHERE e.character_id=n.character_id AND e.story_key=n.story_key)),
                        CASE WHEN COALESCE(s.revision_no,1)>1 THEN s.updated_at ELSE 0.0 END,
                        COALESCE((SELECT json_group_array(json_object(
                            'url',e.canonical_url,'source_label',e.source_label,'publisher_key',e.publisher_key,
                            'published_at',e.published_at))
                          FROM news_story_evidence e
                          WHERE e.character_id=n.character_id AND e.story_key=n.story_key),'[]')
                 FROM news_items n
                 LEFT JOIN news_story_state s ON s.character_id=n.character_id AND s.story_key=n.story_key
                 WHERE n.character_id=?1 AND n.is_post=1 AND n.expires_at > ?2
                 ORDER BY n.first_seen_at DESC,n.id DESC LIMIT ?3",
            )
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map(params![character, now, MAX_ITEMS_PER_CHARACTER], |r| {
                let sources_json: String = r.get(17)?;
                let sources: Vec<SourceEvidence> = serde_json::from_str::<Vec<serde_json::Value>>(&sources_json)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|source| {
                        Some(SourceEvidence {
                            url: source.get("url")?.as_str()?.to_owned(),
                            source_label: source.get("source_label").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                            publisher_key: source.get("publisher_key").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                            published_at: source.get("published_at").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                        })
                    })
                    .collect();
                Ok(Post {
                    category: r.get(0)?,
                    title: r.get(1)?,
                    summary: r.get(2)?,
                    source: r.get(3)?,
                    url: r.get(4)?,
                    image_url: r.get(5)?,
                    published_at: r.get(6)?,
                    first_seen_at: r.get(7)?,
                    expires_at: r.get(8)?,
                    region: r.get(9)?,
                    story_key: r.get(10)?,
                    confidence: r.get(11)?,
                    importance: r.get(12)?,
                    sentiment: r.get(13)?,
                    update_state: r.get(14)?,
                    corroboration_count: r.get::<_, i64>(15)?.max(0) as usize,
                    updated_at: r.get(16)?,
                    sources,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut posts = rows
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        posts.sort_by(|a, b| {
            let ka = published_epoch(&a.published_at).unwrap_or(a.first_seen_at);
            let kb = published_epoch(&b.published_at).unwrap_or(b.first_seen_at);
            kb.total_cmp(&ka)
        });
        let start = offset.min(posts.len());
        let end = start.saturating_add(limit.clamp(1, 51)).min(posts.len());
        Ok(posts.into_iter().skip(start).take(end - start).collect())
    }

    /// Raw (not yet turned into posts) items, newest first.
    pub fn unprocessed(&self, character: &str, limit: usize) -> Result<Vec<NewItem>, String> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs_f64()).unwrap_or(0.0);
        self.unprocessed_at(character, limit, now)
    }

    /// Deterministic clock-injected form used by ranking tests and integration fixtures.
    pub fn unprocessed_at(&self, character: &str, limit: usize, now: f64) -> Result<Vec<NewItem>, String> {
        if !CHARACTERS.contains(&character) {
            return Ok(vec![]);
        }
        let db = self.db()?;
        let mut st = db
            .prepare(
                "SELECT n.category, n.title, n.summary, n.source, n.url, n.image_url, n.published_at, n.story_key
                 FROM news_items n
                 WHERE n.character_id=?1 AND n.is_post=0 AND n.processed=0
                   AND (
                     NOT EXISTS (
                       SELECT 1 FROM news_items p WHERE p.character_id=n.character_id
                         AND p.story_key=n.story_key AND p.story_key!='' AND p.is_post=1)
                     OR (
                       EXISTS (SELECT 1 FROM news_items reviewed
                         WHERE reviewed.character_id=n.character_id AND reviewed.story_key=n.story_key
                           AND reviewed.processed=1)
                       AND EXISTS (
                         SELECT 1 FROM news_story_evidence fresh
                         WHERE fresh.character_id=n.character_id AND fresh.story_key=n.story_key
                           AND fresh.story_key!='' AND fresh.publisher_key!=''
                           AND fresh.first_seen_at > COALESCE(
                             (SELECT NULLIF(state.updated_at,0) FROM news_story_state state
                              WHERE state.character_id=n.character_id AND state.story_key=n.story_key),
                             (SELECT MAX(prior_item.first_seen_at) FROM news_items prior_item
                              WHERE prior_item.character_id=n.character_id AND prior_item.story_key=n.story_key
                                AND prior_item.processed=1),0)
                           AND NOT EXISTS (
                             SELECT 1 FROM news_story_evidence prior
                             WHERE prior.character_id=fresh.character_id AND prior.story_key=fresh.story_key
                               AND prior.publisher_key=fresh.publisher_key
                               AND prior.first_seen_at <= COALESCE(
                                 (SELECT NULLIF(state.updated_at,0) FROM news_story_state state
                                  WHERE state.character_id=n.character_id AND state.story_key=n.story_key),
                                 (SELECT MAX(prior_item.first_seen_at) FROM news_items prior_item
                                  WHERE prior_item.character_id=n.character_id AND prior_item.story_key=n.story_key
                                    AND prior_item.processed=1),0)
                           )
                       )
                     )
                   )
                   AND n.id=(SELECT MIN(i.id) FROM news_items i
                     WHERE i.character_id=n.character_id AND i.is_post=0 AND i.processed=0
                       AND (CASE WHEN i.story_key='' THEN i.url_key ELSE i.story_key END)
                         =(CASE WHEN n.story_key='' THEN n.url_key ELSE n.story_key END))
                 ORDER BY n.first_seen_at DESC, n.id DESC LIMIT ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map(params![character, MAX_ITEMS_PER_CHARACTER], |r| {
                Ok(NewItem {
                    category: r.get(0)?,
                    title: r.get(1)?,
                    summary: r.get(2)?,
                    source_label: r.get(3)?,
                    url: r.get(4)?,
                    image_url: r.get(5)?,
                    published_at: r.get(6)?,
                    ..Default::default()
                })
            })
            .map_err(|e| e.to_string())?;
        let mut items = rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
        for item in &mut items {
            let (canonical, _) = canonical_url(&item.url);
            let story_key: String = db.query_row(
                "SELECT story_key FROM news_items WHERE character_id=?1 AND url_key=?2 LIMIT 1",
                params![character, canonical], |row| row.get(0)
            ).unwrap_or_default();
            if story_key.is_empty() { continue; }
            let reviewed = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM news_items WHERE character_id=?1 AND story_key=?2
                    AND processed=1)",
                params![character, story_key], |row| row.get::<_, bool>(0)
            ).unwrap_or(false);
            let mut statement = db.prepare(
                "SELECT canonical_url,source_label,publisher_key,published_at
                 FROM news_story_evidence WHERE character_id=?1 AND story_key=?2 ORDER BY publisher_key,canonical_url"
            ).map_err(|e| e.to_string())?;
            let sources = statement.query_map(params![character, story_key], |row| Ok(SourceEvidence {
                url: row.get(0)?, source_label: row.get(1)?, publisher_key: row.get(2)?, published_at: row.get(3)?
            })).map_err(|e| e.to_string())?;
            item.supporting_sources = sources.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
            if reviewed {
                let update_baseline: f64 = db.query_row(
                    "SELECT COALESCE(
                        (SELECT NULLIF(updated_at,0) FROM news_story_state WHERE character_id=?1 AND story_key=?2),
                        (SELECT MAX(first_seen_at) FROM news_items WHERE character_id=?1 AND story_key=?2 AND processed=1),
                        0)",
                    params![character,story_key], |row| row.get(0)
                ).map_err(|e| e.to_string())?;
                let fresh_source: Option<(String,String,String)> = db.query_row(
                    "SELECT fresh.canonical_url,fresh.source_label,fresh.published_at
                     FROM news_story_evidence fresh
                     WHERE fresh.character_id=?1 AND fresh.story_key=?2
                       AND fresh.first_seen_at > ?3 AND fresh.publisher_key!=''
                       AND NOT EXISTS (
                         SELECT 1 FROM news_story_evidence prior
                         WHERE prior.character_id=fresh.character_id
                           AND prior.story_key=fresh.story_key
                           AND prior.publisher_key=fresh.publisher_key
                           AND prior.first_seen_at <= ?3
                       )
                     ORDER BY fresh.first_seen_at DESC,fresh.canonical_url LIMIT 1",
                    params![character,story_key,update_baseline],
                    |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))
                ).optional().map_err(|e| e.to_string())?;
                if let Some((url,label,published_at)) = fresh_source {
                    item.is_update = true;
                    item.url = url;
                    item.source_label = label;
                    if !published_at.is_empty() { item.published_at = published_at; }
                }
            }
        }
        let mut ranked = crate::ranking::rank_candidates(character, items, now);
        ranked.truncate(limit.clamp(1, 50));
        Ok(ranked)
    }

    pub fn mark_processed(&self, character: &str, urls: &[String]) -> Result<usize, String> {
        let db = self.db()?;
        let mut n = 0;
        for u in urls {
            let (key, _) = canonical_url(u);
            if key.is_empty() {
                continue;
            }
            let story_key: String = db.query_row(
                "SELECT story_key FROM news_items WHERE character_id=?1 AND url_key=?2 LIMIT 1",
                params![character, key], |row| row.get(0)
            ).unwrap_or_default();
            if story_key.is_empty() {
                n += db.execute(
                    "UPDATE news_items SET processed=1,
                        update_state=CASE WHEN update_state='updated' THEN 'duplicate' ELSE update_state END
                     WHERE character_id=?1 AND url_key=?2",
                    params![character, key],
                ).map_err(|e| e.to_string())?;
            } else {
                n += db.execute(
                    "UPDATE news_items SET processed=1,
                        update_state=CASE WHEN update_state='updated'
                          AND COALESCE((SELECT revision_no FROM news_story_state
                            WHERE character_id=?1 AND story_key=?2),1)<=1
                          THEN 'duplicate' ELSE update_state END
                     WHERE character_id=?1 AND story_key=?2",
                    params![character, story_key],
                ).map_err(|e| e.to_string())?;
            }
        }
        Ok(n)
    }

    /// Persist one bounded outcome per configured source. A failed attempt never erases
    /// the last known successful timestamp.
    pub fn record_source_health(&self, character: &str, outcomes: &[SourceHealth]) -> Result<(), String> {
        if !CHARACTERS.contains(&character) { return Err("unknown news character".into()); }
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(|e| e.to_string())?;
        for outcome in outcomes {
            let key = clean(&outcome.source_key, 120);
            let label = clean(&outcome.source_label, 100);
            if key.is_empty() || label.is_empty() { continue; }
            let status = match outcome.status.as_str() {
                "success" | "empty" | "parse_error" | "fetch_error" | "cancelled" => outcome.status.as_str(),
                _ => "fetch_error",
            };
            let error = clean(&outcome.error_code, 80);
            tx.execute(
                "INSERT INTO news_source_health(character_id,source_key,source_label,status,last_attempt_at,last_success_at,item_count,duration_ms,error_code)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
                 ON CONFLICT(character_id,source_key) DO UPDATE SET
                    source_label=excluded.source_label, status=excluded.status,
                    last_attempt_at=excluded.last_attempt_at,
                    last_success_at=CASE WHEN excluded.status IN ('success','empty')
                        THEN excluded.last_success_at ELSE news_source_health.last_success_at END,
                    item_count=excluded.item_count, duration_ms=excluded.duration_ms,
                    error_code=excluded.error_code",
                params![character, key, label, status, outcome.last_attempt_at,
                    if matches!(status, "success" | "empty") { outcome.last_attempt_at } else { 0.0 },
                    outcome.item_count.min(i64::MAX as usize) as i64,
                    outcome.duration_ms.min(i64::MAX as u64) as i64, error],
            ).map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn source_health(&self, character: &str) -> Result<Vec<SourceHealth>, String> {
        if !CHARACTERS.contains(&character) { return Err("unknown news character".into()); }
        let db = self.db()?;
        let mut statement = db.prepare(
            "SELECT source_key,source_label,status,last_attempt_at,last_success_at,item_count,duration_ms,error_code
             FROM news_source_health WHERE character_id=?1 ORDER BY source_key"
        ).map_err(|e| e.to_string())?;
        let rows = statement.query_map(params![character], |row| Ok(SourceHealth {
            source_key: row.get(0)?, source_label: row.get(1)?, status: row.get(2)?,
            last_attempt_at: row.get(3)?, last_success_at: row.get(4)?,
            item_count: row.get::<_, i64>(5)?.max(0) as usize,
            duration_ms: row.get::<_, i64>(6)?.max(0) as u64, error_code: row.get(7)?,
        })).map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    /// Aggregates source state without treating an empty but successful feed as a failure.
    pub fn character_health(&self, character: &str, now: f64, stale_after_secs: f64) -> Result<CharacterHealth, String> {
        let sources = self.source_health(character)?;
        let mut health = CharacterHealth { source_count: sources.len(), ..CharacterHealth::default() };
        if sources.is_empty() { health.status = "unknown".into(); return Ok(health); }
        health.last_attempt_at = sources.iter().map(|s| s.last_attempt_at).fold(0.0, f64::max);
        health.oldest_last_success_at = sources.iter().filter(|s| s.last_success_at > 0.0)
            .map(|s| s.last_success_at).fold(f64::INFINITY, f64::min);
        if !health.oldest_last_success_at.is_finite() { health.oldest_last_success_at = 0.0; }
        for source in &sources {
            match source.status.as_str() {
                "success" => health.healthy_sources += 1,
                "empty" => health.empty_sources += 1,
                _ => health.failed_sources += 1,
            }
            if source.last_success_at <= 0.0 || now - source.last_success_at > stale_after_secs {
                health.stale_sources += 1;
            }
        }
        let status = if health.failed_sources > 0 {
            "degraded"
        } else if health.stale_sources > 0 {
            "stale"
        } else if health.healthy_sources == 0 && health.empty_sources == health.source_count {
            "empty"
        } else {
            "healthy"
        };
        health.status = status.into();
        Ok(health)
    }

    pub fn record_refresh(
        &self,
        character: &str,
        item_count: usize,
        error: &str,
        now: f64,
    ) -> Result<(), String> {
        if !CHARACTERS.contains(&character) {
            return Ok(());
        }
        self.db()?
            .execute(
                "INSERT INTO news_feed_runs(character_id, refreshed_at, item_count, last_error) VALUES (?1,?2,?3,?4)
                 ON CONFLICT(character_id) DO UPDATE SET refreshed_at=excluded.refreshed_at,
                 item_count=excluded.item_count, last_error=excluded.last_error",
                params![character, now, item_count as i64, clean(error, 600)],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// (refreshed_at, item_count, last_error); zeros when never refreshed.
    pub fn status(&self, character: &str) -> Result<(f64, i64, String), String> {
        let db = self.db()?;
        let row = db.query_row(
            "SELECT refreshed_at, item_count, last_error FROM news_feed_runs WHERE character_id=?1",
            params![character],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        );
        match row {
            Ok(v) => Ok(v),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok((0.0, 0, String::new())),
            Err(e) => Err(e.to_string()),
        }
    }
}


#[cfg(test)]
mod pagination_tests {
    use super::{NewItem, NewsStore};

    #[test]
    fn missing_news_database_is_reported_instead_of_returning_an_empty_feed() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open news store");
        std::fs::remove_file(directory.path().join("news_feed").join("news.sqlite3"))
            .expect("remove news database");
        assert!(store.list_posts_page("kira", 20, 0, 1_800_000_000.0).is_err());
        assert!(store.list_posts_page("unknown", 20, 0, 1_800_000_000.0).is_err());
    }

    #[test]
    fn news_pages_follow_global_published_order_without_overlap() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open news store");
        let now = 1_800_000_000.0;
        let item = |title: &str, day: &str| NewItem {
            title: title.into(),
            summary: format!("summary for {title}"),
            url: format!("https://news.example/{title}"),
            image_url: String::new(),
            published_at: format!("2027-01-{day}T00:00:00Z"),
            category: "general".into(),
            source_label: "test".into(),
            is_post: true,
            processed: true,
            ..Default::default()
        };
        store.upsert_items(
            "kira",
            &[
                item("older", "13"),
                item("newest", "15"),
                item("middle", "14"),
            ],
            "",
            now,
        ).unwrap();

        let first = store.list_posts_page("kira", 2, 0, now).unwrap();
        assert_eq!(first.iter().map(|post| post.title.as_str()).collect::<Vec<_>>(), vec!["newest", "middle"]);
        let second = store.list_posts_page("kira", 2, 2, now).unwrap();
        assert_eq!(second.iter().map(|post| post.title.as_str()).collect::<Vec<_>>(), vec!["older"]);
        assert!(store.list_posts_page("ren", 2, 0, now).unwrap().is_empty());
    }
}


#[cfg(test)]
mod source_health_tests {
    use super::{NewsStore, SourceHealth};

    fn outcome(status: &str, attempted: f64, items: usize, error: &str) -> SourceHealth {
        SourceHealth {
            source_key: "markets::primary".into(),
            source_label: "Primary Markets".into(),
            status: status.into(),
            last_attempt_at: attempted,
            last_success_at: attempted,
            item_count: items,
            duration_ms: 42,
            error_code: error.into(),
        }
    }

    #[test]
    fn source_health_is_character_scoped_and_failure_preserves_last_success() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open news store");
        store.record_source_health("kira", &[outcome("success", 100.0, 3, "")]).unwrap();
        store.record_source_health("kira", &[outcome("fetch_error", 200.0, 0, "http_503")]).unwrap();

        drop(store);
        let store = NewsStore::open(directory.path()).expect("reopen news store");
        let kira = store.source_health("kira").unwrap();
        assert_eq!(kira.len(), 1);
        assert_eq!(kira[0].status, "fetch_error");
        assert_eq!(kira[0].last_attempt_at, 200.0);
        assert_eq!(kira[0].last_success_at, 100.0);
        assert_eq!(kira[0].error_code, "http_503");
        assert!(store.source_health("ren").unwrap().is_empty());
        assert_eq!(store.character_health("ren", 300.0, 60.0).unwrap().status, "unknown");
    }

    #[test]
    fn cancellation_status_is_preserved_without_erasing_last_success() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open news store");
        store.record_source_health("kira", &[outcome("success", 100.0, 2, "")]).unwrap();
        store.record_source_health("kira", &[outcome("cancelled", 200.0, 0, "cancelled")]).unwrap();
        let source = store.source_health("kira").unwrap().remove(0);
        assert_eq!(source.status, "cancelled");
        assert_eq!(source.last_attempt_at, 200.0);
        assert_eq!(source.last_success_at, 100.0);
        assert_eq!(source.error_code, "cancelled");
    }

    #[test]
    fn successful_empty_feed_is_not_reported_as_failure_and_can_be_stale() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open news store");
        store.record_source_health("mika", &[outcome("empty", 100.0, 0, "")]).unwrap();

        let fresh = store.character_health("mika", 120.0, 60.0).unwrap();
        assert_eq!(fresh.status, "empty");
        assert_eq!(fresh.empty_sources, 1);
        assert_eq!(fresh.failed_sources, 0);
        let stale = store.character_health("mika", 500.0, 60.0).unwrap();
        assert_eq!(stale.status, "stale");
        assert_eq!(stale.stale_sources, 1);
    }
}


#[cfg(test)]
mod mixed_source_health_tests {
    use super::{NewsStore, SourceHealth};

    #[test]
    fn mixed_source_outcomes_aggregate_to_degraded_without_cross_character_leakage() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open news store");
        let source = |key: &str, status: &str, timestamp: f64| SourceHealth {
            source_key: key.into(),
            source_label: key.into(),
            status: status.into(),
            last_attempt_at: timestamp,
            last_success_at: timestamp,
            item_count: if status == "success" { 2 } else { 0 },
            duration_ms: 10,
            error_code: if status == "fetch_error" { "http_503".into() } else { String::new() },
        };
        store.record_source_health("ren", &[
            source("economy::primary", "success", 1_000.0),
            source("economy::secondary", "fetch_error", 1_000.0),
            source("economy::empty", "empty", 1_000.0),
        ]).unwrap();
        let health = store.character_health("ren", 1_010.0, 3_600.0).unwrap();
        assert_eq!(health.status, "degraded");
        assert_eq!(health.source_count, 3);
        assert_eq!(health.healthy_sources, 1);
        assert_eq!(health.failed_sources, 1);
        assert_eq!(health.empty_sources, 1);
        // A failed source with no prior successful observation is also stale.
        assert_eq!(health.stale_sources, 1);
        assert!(store.source_health("kira").unwrap().is_empty());
    }
}


#[cfg(test)]
mod story_evidence_store_tests {
    use super::{NewItem, NewsStore, SourceEvidence};

    fn observed_story(title: &str, url: &str, publisher: &str, date: &str) -> NewItem {
        NewItem {
            title: title.into(),
            summary: format!("Evidence summary for {title}"),
            url: url.into(),
            source_label: publisher.into(),
            published_at: date.into(),
            supporting_sources: vec![SourceEvidence {
                url: url.into(), source_label: publisher.into(),
                publisher_key: format!("publisher:{}", publisher.to_lowercase()),
                published_at: date.into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn story_evidence_survives_restart_and_remains_character_scoped() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open store");
        let now = 1_800_000_000.0;
        store.upsert_items("kira", &[observed_story(
            "OpenAI launches a major new model today", "https://a.example/story",
            "Publisher A", "2027-01-15T10:00:00Z"
        )], "", now).unwrap();
        store.upsert_items("kira", &[observed_story(
            "OpenAI launches major new model today!", "https://b.example/story",
            "Publisher B", "2027-01-15T11:00:00Z"
        )], "", now + 60.0).unwrap();

        let pending = store.unprocessed("kira", 8).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].supporting_sources.len(), 2);
        assert_eq!(store.unprocessed("ren", 8).unwrap().len(), 0);
        drop(store);

        let reopened = NewsStore::open(directory.path()).expect("reopen store");
        let pending = reopened.unprocessed("kira", 8).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].supporting_sources.len(), 2);
        assert!(pending[0].supporting_sources.iter().any(|source| source.source_label == "Publisher A"));
        assert!(pending[0].supporting_sources.iter().any(|source| source.source_label == "Publisher B"));
    }

    #[test]
    fn material_updates_revise_the_existing_card_and_keep_auditable_history() {
        let directory = tempfile::tempdir().unwrap();
        let store = NewsStore::open(directory.path()).unwrap();
        let now = 1_800_000_000.0;
        let evidence = |url: &str, label: &str| vec![SourceEvidence {
            url: url.into(), source_label: label.into(),
            publisher_key: format!("publisher:{}", label.to_lowercase()),
            published_at: "2027-01-15T10:00:00Z".into(),
        }];
        let first = NewItem {
            title: "بانک مرکزی نرخ بهره را ثابت نگه داشت".into(),
            summary: "بانک مرکزی امروز نرخ بهره را بدون تغییر حفظ کرد و تصمیم رسمی منتشر شد.".into(),
            url: "https://a.example/rates".into(), source_label: "Publisher A".into(),
            category: "economy_markets".into(), is_post: true, processed: true,
            supporting_sources: evidence("https://a.example/rates","Publisher A"),
            ..Default::default()
        };
        store.upsert_items("ren",&[first],"",now).unwrap();
        let original = store.list_posts("ren",10,now).unwrap();
        assert_eq!(original.len(),1);
        let story_key = format!("url:{}", original[0].url);
        let update = NewItem {
            title: "بانک مرکزی نرخ بهره را ثابت نگه داشت".into(),
            summary: "اصلاحیه: بانک مرکزی پس از جلسه اضطراری نرخ بهره را افزایش داد و تصمیم جدید رسماً اعلام شد.".into(),
            url: "https://b.example/rates".into(), source_label: "Publisher B".into(),
            category: "economy_markets".into(), is_post: true, processed: true,
            supporting_sources: evidence("https://b.example/rates","Publisher B"),
            ..Default::default()
        };
        store.upsert_items("ren",&[update],"",now+60.0).unwrap();
        let revised = store.list_posts("ren",10,now+60.0).unwrap();
        assert_eq!(revised.len(),1,"same story must update the existing AIWU card");
        assert!(revised[0].summary.starts_with("اصلاحیه:"));
        assert_eq!(revised[0].update_state,"corrected");
        assert_eq!(revised[0].update_state,"corrected");
        assert!(revised[0].updated_at > 0.0);
        assert_eq!(revised[0].sources.len(),2,"revision response includes retained source history");
        let revisions = store.post_revisions("ren",&story_key).unwrap();
        assert_eq!(revisions.len(),2);
        assert_eq!(revisions[1].revision_type,"correction");
        assert!(revisions[1].previous_summary.contains("بدون تغییر"));
        assert_eq!(store.story_state("ren",&story_key).unwrap().unwrap().status,"corrected");
        assert!(store.post_revisions("kira",&story_key).unwrap().is_empty());
    }


    #[test]
    fn evidence_backed_material_update_revises_the_same_story_and_is_idempotent() {
        let directory = tempfile::tempdir().unwrap();
        let store = NewsStore::open(directory.path()).unwrap();
        let now = 1_800_000_000.0;
        let first = NewItem {
            title: "بانک مرکزی تصمیم تازه‌ای درباره نرخ بهره اعلام کرد".into(),
            summary: "بانک مرکزی امروز نرخ بهره را ثابت نگه داشت و تصمیم رسمی خود را منتشر کرد.".into(),
            url: "https://a.example/rates".into(), source_label: "Publisher A".into(),
            category: "economy_markets".into(), is_post: true, processed: true,
            ..Default::default()
        };
        store.upsert_items("ren",&[first],"",now).unwrap();
        let published = store.list_posts("ren",10,now).unwrap().remove(0);
        let key = format!("url:{}",published.url);
        let update = NewItem {
            title: "بانک مرکزی تصمیم تازه‌ای درباره نرخ بهره اعلام کرد".into(),
            summary: "بانک مرکزی پس از نشست فوق‌العاده نرخ بهره را افزایش داد و جزئیات اجرای تصمیم را منتشر کرد.".into(),
            url: "https://b.example/rates".into(), source_label: "Publisher B".into(),
            category: "economy_markets".into(), is_post: true, processed: true,
            ..Default::default()
        };
        store.upsert_items("ren",&[update.clone()],"",now+60.0).unwrap();
        store.upsert_items("ren",&[update],"",now+120.0).unwrap();
        let posts = store.list_posts("ren",10,now+120.0).unwrap();
        assert_eq!(posts.len(),1);
        assert!(posts[0].summary.contains("نرخ بهره را افزایش داد"));
        assert_eq!(posts[0].update_state,"updated");
        let revisions = store.post_revisions("ren",&key).unwrap();
        assert_eq!(revisions.len(),2,"replaying the same observation must not create another revision");
        assert_eq!(revisions[1].revision_type,"material_update");
        assert!(revisions[1].evidence_snapshot.contains("Publisher B"),
            "each revision must retain the evidence supporting that revision");
        assert_eq!(store.story_state("ren",&key).unwrap().unwrap().revision_no,2);
        drop(store);
        let reopened = NewsStore::open(directory.path()).unwrap();
        assert_eq!(reopened.post_revisions("ren",&key).unwrap().len(),2);
        assert_eq!(reopened.story_state("ren",&key).unwrap().unwrap().status,"published");
    }

    #[test]
    fn conflicting_reports_are_recorded_without_overwriting_the_current_post() {
        let directory = tempfile::tempdir().unwrap();
        let store = NewsStore::open(directory.path()).unwrap();
        let now = 1_800_000_000.0;
        let first = NewItem {
            title: "نتیجه رسمی اعلام شد".into(),
            summary: "نتیجه رسمی مسابقه با پیروزی تیم الف اعلام شد و جدول نهایی منتشر شد.".into(),
            url: "https://a.example/result".into(), source_label: "Publisher A".into(),
            category: "gaming_news".into(), is_post: true, processed: true,
            ..Default::default()
        };
        store.upsert_items("kira",&[first],"",now).unwrap();
        let post = store.list_posts("kira",10,now).unwrap().remove(0);
        let story_key = format!("url:{}",post.url);
        let conflicting = NewItem {
            title: "نتیجه رسمی اعلام شد".into(),
            summary: "گزارش‌های متناقض: یک منبع دیگر نتیجه متفاوتی برای مسابقه اعلام کرده است.".into(),
            url: "https://b.example/result".into(), source_label: "Publisher B".into(),
            category: "gaming_news".into(), is_post: true, processed: true,
            ..Default::default()
        };
        store.upsert_items("kira",&[conflicting],"",now+30.0).unwrap();
        let after = store.list_posts("kira",10,now+30.0).unwrap();
        assert_eq!(after.len(),1);
        assert!(after[0].summary.contains("پیروزی تیم الف"),"conflicting evidence must not silently replace the published claim");
        assert_eq!(store.story_state("kira",&story_key).unwrap().unwrap().status,"conflicting");
        assert_eq!(after[0].update_state,"conflicting");
        assert_eq!(after[0].update_state,"conflicting");
        assert!(after[0].updated_at > 0.0);
        assert_eq!(store.post_revisions("kira",&story_key).unwrap()[1].revision_type,"conflicting_report");
    }

    #[test]
    fn retraction_is_visible_and_history_is_not_deleted() {
        let directory = tempfile::tempdir().unwrap();
        let store = NewsStore::open(directory.path()).unwrap();
        let now = 1_800_000_000.0;
        let first = NewItem {
            title: "هشدار رسمی منتشر شد".into(),
            summary: "سازمان هواشناسی هشدار رسمی برای منطقه اعلام کرد و زمان آن مشخص شد.".into(),
            url: "https://a.example/weather".into(), source_label: "Agency".into(),
            category: "weather".into(), is_post: true, processed: true,
            ..Default::default()
        };
        store.upsert_items("mika",&[first],"",now).unwrap();
        let post = store.list_posts("mika",10,now).unwrap().remove(0);
        let key = format!("url:{}",post.url);
        let retraction = NewItem {
            title: "هشدار قبلی پس گرفته شد".into(),
            summary: "این هشدار پس گرفته شده و مرجع رسمی اعلام کرده است که خطر پیش‌بینی‌شده وجود ندارد.".into(),
            url: post.url.clone(), source_label: "Agency".into(),
            category: "weather".into(), is_post: true, processed: true,
            ..Default::default()
        };
        store.upsert_items("mika",&[retraction],"",now+20.0).unwrap();
        let after = store.list_posts("mika",10,now+20.0).unwrap();
        assert_eq!(after.len(),1);
        assert!(after[0].summary.contains("پس گرفته شده است"));
        assert_eq!(after[0].update_state,"retracted");
        assert_eq!(store.story_state("mika",&key).unwrap().unwrap().status,"retracted");
        assert_eq!(after[0].update_state,"retracted");
        assert!(after[0].updated_at > 0.0);
        assert_eq!(store.post_revisions("mika",&key).unwrap().len(),2);
    }

    #[test]
    fn persisted_post_does_not_reopen_when_raw_ack_was_interrupted() {
        let directory = tempfile::tempdir().unwrap();
        let store = NewsStore::open(directory.path()).unwrap();
        let now = 1_800_000_000.0;
        let mut raw = observed_story(
            "Weather agency issues a major storm warning today",
            "https://a.example/weather","Weather Agency","2027-01-15T10:00:00Z"
        );
        raw.category = "weather".into();
        store.upsert_items("mika",&[raw],"",now).unwrap();
        let pending = store.unprocessed("mika",8).unwrap();
        assert_eq!(pending.len(),1);
        // Simulate a crash after the published card is persisted but before mark_processed.
        store.upsert_items("mika",&[NewItem {
            title: pending[0].title.clone(),
            summary: "Character-authored storm warning".into(),
            url: "https://card.example/weather".into(),
            source_label: "Weather Agency".into(),
            category: "weather".into(),
            is_post: true, processed: true,
            supporting_sources: pending[0].supporting_sources.clone(),
            ..Default::default()
        }],"",now+10.0).unwrap();
        assert!(store.unprocessed("mika",8).unwrap().is_empty(),
            "the original evidence predates the published revision and must not trigger a duplicate generation");
    }

    #[test]
    fn published_story_only_reopens_for_new_independent_evidence() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open store");
        let now = 1_800_000_000.0;
        store.upsert_items("mika", &[observed_story(
            "Weather agency issues a major storm warning today", "https://a.example/weather",
            "Weather Agency", "2027-01-15T10:00:00Z"
        )], "", now).unwrap();
        let pending = store.unprocessed("mika", 8).unwrap();
        store.upsert_items("mika", &[NewItem {
            title: "Weather agency issues a major storm warning today".into(),
            summary: "Character-authored summary".into(),
            url: pending[0].url.clone(),
            source_label: pending[0].source_label.clone(),
            is_post: true, processed: true,
            supporting_sources: pending[0].supporting_sources.clone(),
            ..Default::default()
        }], "", now + 10.0).unwrap();
        store.upsert_items("mika", &[observed_story(
            "Weather agency issues major storm warning today!",
            "https://mirror.example/weather", "Weather Agency", "2027-01-15T10:30:00Z"
        )], "", now + 20.0).unwrap();
        assert!(store.unprocessed("mika", 8).unwrap().is_empty(),
            "a same-publisher mirror must not reopen an already-published story");
        assert_eq!(store.list_posts("mika",10,now+20.0).unwrap()[0].update_state,"duplicate");

        store.upsert_items("mika", &[observed_story(
            "Weather agency issues major storm warning today!",
            "https://b.example/weather", "Another Publisher", "2027-01-15T11:00:00Z"
        )], "", now + 30.0).unwrap();
        let update = store.unprocessed("mika", 8).unwrap();
        assert_eq!(update.len(),1);
        assert!(update[0].is_update,"new independent evidence should reopen the published story for editorial review");
        assert_eq!(update[0].url,"https://b.example/weather",
            "the candidate should be anchored to the newly independent source, not an older mirror");
        assert_eq!(update[0].source_label,"Another Publisher");
        assert_eq!(update[0].supporting_sources.len(),3);
        assert_eq!(store.list_posts("mika",10,now+30.0).unwrap()[0].update_state,"updated");
        store.mark_processed("mika",&[update[0].url.clone()]).unwrap();
        assert_eq!(store.list_posts("mika",10,now+30.0).unwrap()[0].update_state,"duplicate",
            "an update with no material editorial change is downgraded to a duplicate observation");
    }
}


#[cfg(test)]
mod legacy_story_migration_tests {
    use super::NewsStore;
    use rusqlite::Connection;

    #[test]
    fn old_news_schema_is_migrated_and_existing_story_copies_are_grouped() {
        let directory = tempfile::tempdir().expect("temporary data directory");
        let root = directory.path().join("news_feed");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("news.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE news_items (
                id INTEGER PRIMARY KEY, character_id TEXT NOT NULL, category TEXT NOT NULL,
                title TEXT NOT NULL, summary TEXT NOT NULL, source TEXT NOT NULL, url TEXT NOT NULL,
                image_url TEXT NOT NULL DEFAULT '', url_key TEXT NOT NULL,
                published_at TEXT NOT NULL DEFAULT '', first_seen_at REAL NOT NULL,
                expires_at REAL NOT NULL, region TEXT NOT NULL DEFAULT '',
                is_post INTEGER NOT NULL DEFAULT 0, processed INTEGER NOT NULL DEFAULT 0);
             CREATE UNIQUE INDEX ux_news_character_url ON news_items(character_id,url_key);"
        ).unwrap();
        let title_a = "OpenAI launches a major new model today";
        let title_b = "OpenAI launches major new model today!";
        db.execute(
            "INSERT INTO news_items(character_id,category,title,summary,source,url,url_key,published_at,first_seen_at,expires_at)
             VALUES ('kira','gaming_news',?1,'A','Publisher A','https://a.example/story','https://a.example/story','2026-12-15T10:00:00Z',100,9999999999)",
            [title_a],
        ).unwrap();
        db.execute(
            "INSERT INTO news_items(character_id,category,title,summary,source,url,url_key,published_at,first_seen_at,expires_at)
             VALUES ('kira','gaming_news',?1,'B','Publisher B','https://b.example/story','https://b.example/story','2026-12-15T11:00:00Z',101,9999999999)",
            [title_b],
        ).unwrap();
        drop(db);

        let store = NewsStore::open(directory.path()).expect("migrate old news schema");
        let pending = store.unprocessed("kira", 10).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].supporting_sources.len(), 2);
    }
}


#[cfg(test)]
mod ranked_pending_tests {
    use super::{NewItem, NewsStore};

    #[test]
    fn pending_candidates_are_ranked_before_the_character_model_receives_them() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open store");
        let now = 1_800_000_000.0;
        let item = |category: &str, title: &str, url: &str, publisher: &str| NewItem {
            category: category.into(), title: title.into(), summary: title.into(),
            url: url.into(), source_label: publisher.into(),
            published_at: "2027-01-15T07:00:00Z".into(),
            ..Default::default()
        };
        store.upsert_items("kira", &[
            item("gaming_rumor", "Rumor about game", "https://social.example/rumor", "X"),
            item("gaming_news", "Major game release update", "https://ign.example/release", "IGN"),
        ], "", now).unwrap();

        let pending = store.unprocessed_at("kira", 8, now).unwrap();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].category, "gaming_news");
        let rank = pending[0].ranking.as_ref().expect("rank breakdown");
        assert!(rank.total <= 100 && rank.topic_fit == 100);
        assert_eq!(rank.band, "high");
        assert!(pending[1].ranking.is_some());
    }
}


#[cfg(test)]
mod reviewed_story_update_tests {
    use super::{NewItem, NewsStore};

    #[test]
    fn same_publisher_mirror_does_not_get_new_update_priority() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open store");
        let now = 1_800_000_000.0;
        let first = NewItem {
            category: "economy_markets".into(),
            title: "Central bank announces a major interest rate decision".into(),
            url: "https://reuters.example/rates".into(),
            source_label: "Reuters".into(),
            published_at: "2027-01-15T07:00:00Z".into(),
            ..Default::default()
        };
        store.upsert_items("ren", &[first], "", now).unwrap();
        let initial = store.unprocessed_at("ren", 8, now).unwrap();
        store.mark_processed("ren", &[initial[0].url.clone()]).unwrap();

        let mirror = NewItem {
            category: "economy_markets".into(),
            title: "Central bank announces major interest rate decision".into(),
            url: "https://www.reuters.example/rates-mirror".into(),
            source_label: "Reuters".into(),
            published_at: "2027-01-15T08:00:00Z".into(),
            ..Default::default()
        };
        store.upsert_items("ren", &[mirror], "", now + 60.0).unwrap();
        let pending = store.unprocessed_at("ren", 8, now + 60.0).unwrap();
        assert_eq!(pending.len(), 1);
        assert!(!pending[0].is_update);
        assert_eq!(pending[0].ranking.as_ref().unwrap().update_status, 50);
    }

    #[test]
    fn newly_observed_evidence_for_a_previously_reviewed_story_gets_update_priority() {
        let directory = tempfile::tempdir().expect("temporary news database");
        let store = NewsStore::open(directory.path()).expect("open store");
        let now = 1_800_000_000.0;
        let first = NewItem {
            category: "economy_markets".into(),
            title: "Central bank announces a major interest rate decision".into(),
            summary: "First publisher report".into(),
            url: "https://reuters.example/rates".into(),
            source_label: "Reuters".into(),
            published_at: "2027-01-15T07:00:00Z".into(),
            ..Default::default()
        };
        store.upsert_items("ren", &[first], "", now).unwrap();
        let initial = store.unprocessed_at("ren", 8, now).unwrap();
        assert_eq!(initial.len(), 1);
        assert!(!initial[0].is_update);
        store.mark_processed("ren", &[initial[0].url.clone()]).unwrap();

        let followup = NewItem {
            category: "economy_markets".into(),
            title: "Central bank announces major interest rate decision".into(),
            summary: "A second publisher has reported the decision".into(),
            url: "https://bloomberg.example/rates".into(),
            source_label: "Bloomberg".into(),
            published_at: "2027-01-15T08:00:00Z".into(),
            ..Default::default()
        };
        store.upsert_items("ren", &[followup], "", now + 60.0).unwrap();
        let updated = store.unprocessed_at("ren", 8, now + 60.0).unwrap();
        assert_eq!(updated.len(), 1);
        assert!(updated[0].is_update);
        assert_eq!(updated[0].ranking.as_ref().unwrap().update_status, 80);
        assert_eq!(updated[0].supporting_sources.len(), 2);
    }
}

#[cfg(test)]
mod canonical_url_tests {
    use super::canonical_url;

    #[test]
    fn strips_only_the_default_port_for_the_matching_scheme() {
        assert_eq!(canonical_url("http://example.com:80/story").0, "http://example.com/story");
        assert_eq!(canonical_url("https://example.com:443/story").0, "https://example.com/story");
        assert_eq!(canonical_url("http://example.com:443/story").0, "http://example.com:443/story");
        assert_eq!(canonical_url("https://example.com:80/story").0, "https://example.com:80/story");
    }
}


#[cfg(test)]
mod revision_migration_tests {
    use super::NewsStore;
    use rusqlite::Connection;

    #[test]
    fn revision_schema_is_versioned_and_keeps_a_pre_migration_backup() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("news_feed");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("news.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "CREATE TABLE news_items (
                id INTEGER PRIMARY KEY, character_id TEXT NOT NULL, category TEXT NOT NULL,
                title TEXT NOT NULL, summary TEXT NOT NULL, source TEXT NOT NULL, url TEXT NOT NULL,
                image_url TEXT NOT NULL DEFAULT '', url_key TEXT NOT NULL,
                published_at TEXT NOT NULL DEFAULT '', first_seen_at REAL NOT NULL,
                expires_at REAL NOT NULL, region TEXT NOT NULL DEFAULT '',
                is_post INTEGER NOT NULL DEFAULT 0, processed INTEGER NOT NULL DEFAULT 0);
             CREATE UNIQUE INDEX ux_news_character_url ON news_items(character_id,url_key);
             INSERT INTO news_items(character_id,category,title,summary,source,url,url_key,
                published_at,first_seen_at,expires_at,region,is_post,processed)
             VALUES ('kira','gaming_news','Legacy title','Legacy summary','Legacy Publisher',
                'https://legacy.example/story','https://legacy.example/story','',100,9999999999,'',1,1);"
        ).unwrap();
        drop(db);

        let store = NewsStore::open(directory.path()).unwrap();
        let legacy = store.list_posts("kira",10,1_000.0).unwrap();
        assert_eq!(legacy.len(),1);
        assert_eq!(legacy[0].title,"Legacy title");
        assert_eq!(legacy[0].summary,"Legacy summary");
        let baseline = store.post_revisions("kira",&legacy[0].story_key).unwrap();
        assert_eq!(baseline.len(),1);
        assert_eq!(baseline[0].revision_type,"initial");
        let db = Connection::open(&path).unwrap();
        let version: i64 = db.pragma_query_value(None,"user_version",|row|row.get(0)).unwrap();
        assert_eq!(version,5);
        assert!(path.with_extension("sqlite3.pre-opt056.bak").is_file());
        let revisions: i64 = db.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='news_post_revisions'",
            [], |row| row.get(0)
        ).unwrap();
        assert_eq!(revisions,1);
        drop(store);
    }

    #[test]
    fn failed_revision_schema_migration_rolls_back_and_keeps_the_backup() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("news_feed");
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("news.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE news_items (id INTEGER PRIMARY KEY);").unwrap();
        drop(db);

        assert!(NewsStore::open(directory.path()).is_err());
        assert!(path.with_extension("sqlite3.pre-opt056.bak").is_file());
        let db = Connection::open(&path).unwrap();
        let state_table: i64 = db.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='news_story_state'",
            [], |row| row.get(0)
        ).unwrap();
        assert_eq!(state_table,0,"DDL created before the failure must roll back atomically");
        let version: i64 = db.pragma_query_value(None,"user_version",|row|row.get(0)).unwrap();
        assert_eq!(version,0);
    }
}


#[cfg(test)]
mod revision_classification_tests {
    use super::classify_post_revision;

    #[test]
    fn changed_numeric_claim_is_always_a_material_revision() {
        assert_eq!(
            classify_post_revision("نرخ بهره اعلام شد","نرخ بهره به ۴ درصد رسید",
                "نرخ بهره اعلام شد","نرخ بهره به ۵ درصد رسید"),
            Some("material_update")
        );
    }

    #[test]
    fn correction_retraction_and_conflict_markers_take_precedence() {
        assert_eq!(classify_post_revision("خبر","متن اولیه","خبر","اصلاحیه: متن اصلاح‌شده"),Some("correction"));
        assert_eq!(classify_post_revision("خبر","متن اولیه","خبر","این خبر پس گرفته شده است"),Some("retraction"));
        assert_eq!(classify_post_revision("خبر","متن اولیه","خبر","گزارش‌های متناقض درباره موضوع"),Some("conflicting_report"));
    }
}
