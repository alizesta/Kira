//! `news.list` over the existing per-character news store (`news_feed/news.sqlite3`, KRP-024).
//! Read-only: only model-authored posts (`is_post = 1`) that have not expired are returned.
//! Producing new posts needs the search + generation pipeline, so `news.refresh` stays
//! adapter-bound (see `device.rs`).
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use std::path::PathBuf;

const CHARACTERS: [&str; 3] = ["kira", "ren", "mika"];

fn fail(code: &'static str, m: &str) -> IpcError {
    IpcError::new(code, m, false)
}

pub fn list_posts(
    path: &PathBuf,
    character: &str,
    limit: u64,
    now: f64,
) -> Result<Vec<Value>, String> {
    if !CHARACTERS.contains(&character) || !path.exists() {
        return Ok(vec![]);
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    let mut st = db
        .prepare(
            "SELECT category, title, summary, source, url, image_url, published_at, \
             first_seen_at, expires_at, region FROM news_items \
             WHERE character_id = ?1 AND is_post = 1 AND expires_at > ?2 \
             ORDER BY first_seen_at DESC, id DESC LIMIT ?3",
        )
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map(
            rusqlite::params![character, now, limit.clamp(1, 50) as i64],
            |r| {
                Ok(json!({
                    "category": r.get::<_, String>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "summary": r.get::<_, String>(2)?,
                    "source": r.get::<_, String>(3)?,
                    "url": r.get::<_, String>(4)?,
                    "image_url": r.get::<_, String>(5)?,
                    "published_at": r.get::<_, String>(6)?,
                    "first_seen_at": r.get::<_, f64>(7)?,
                    "expires_at": r.get::<_, f64>(8)?,
                    "region": r.get::<_, String>(9)?,
                }))
            },
        )
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

pub fn register(d: &mut Dispatcher, data_dir: PathBuf) -> Result<(), String> {
    let path = data_dir.join("news_feed").join("news.sqlite3");
    d.register(
        "news.list",
        Box::new(move |r| {
            let c = r
                .payload
                .get("character_id")
                .and_then(Value::as_str)
                .ok_or_else(|| fail("invalid_payload", "character_id required"))?;
            let limit = r.payload.get("limit").and_then(Value::as_u64).unwrap_or(20);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            let posts =
                list_posts(&path, c, limit, now).map_err(|e| fail("news_unavailable", &e))?;
            Ok(json!({"posts": posts}))
        }),
    )
}
