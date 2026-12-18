//! `news.list` / `news.refresh` over `kira_news` (KRP-024). Posts are written by the character's
//! own model through the same gateway and route policy as chat; feeds are fetched through the
//! SSRF guard. Raw feed text is never published.
use crate::chat::Planner;
use kira_chat::context::Message;
use kira_chat::gateway::{ModelGateway, ModelRequest, Outcome};
use kira_chat::retry::ReplayPolicy;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use kira_news::fetch::Guard;
use kira_news::service::{NewsService, PostGenerator};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

fn fail(code: &'static str, m: &str) -> IpcError {
    IpcError::new(code, m, false)
}

/// Runs a prompt on the route the planner picks for the character (policy applies).
struct GatewayGenerator {
    gateway: Arc<ModelGateway>,
    planner: Arc<Planner>,
}

impl PostGenerator for GatewayGenerator {
    fn generate(
        &self,
        character: &str,
        system: &str,
        user: &str,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let plan = (self.planner)(character);
        if plan.is_empty() {
            return Err("no model route is available".into());
        }
        let request = ModelRequest {
                minimal_thinking: false,
            system_prompt: system.to_owned(),
            messages: vec![Message {
                role: "user".into(),
                content: user.to_owned(),
                images: vec![],
            }],
            replay_policy: ReplayPolicy::ReadOnly,
            timeout: Duration::from_secs(120),
        };
        match self.gateway.run(&plan, &request, cancel, &mut |_| {}).0 {
            Outcome::Completed { text, .. } => Ok(text),
            Outcome::Cancelled { .. } => Err("cancelled".into()),
            Outcome::Failed { .. } => Err("the character model did not answer".into()),
        }
    }
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn open_service(
    data_dir: &Path,
    gateway: Arc<ModelGateway>,
    planner: Arc<Planner>,
    guard: Guard,
) -> Result<Arc<NewsService>, String> {
    NewsService::open(
        data_dir,
        guard,
        Arc::new(GatewayGenerator { gateway, planner }),
        Arc::new(now),
    )
}

pub fn register(d: &mut Dispatcher, svc: Arc<NewsService>) -> Result<(), String> {
    let list = Arc::clone(&svc);
    d.register(
        "news.list",
        Box::new(move |r| {
            let c = r
                .payload
                .get("character_id")
                .and_then(Value::as_str)
                .ok_or_else(|| fail("invalid_payload", "character_id required"))?;
            if !kira_news::store::CHARACTERS.contains(&c) {
                return Err(fail("unknown_character", "unknown news character"));
            }
            let limit = (r.payload.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize).clamp(1, 50);
            let offset = (r.payload.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize)
                .min(kira_news::store::MAX_ITEMS_PER_CHARACTER as usize);
            let mut posts = list
                .list_posts_page(c, limit.saturating_add(1), offset)
                .map_err(|e| fail("news_unavailable", &e))?;
            let has_more = posts.len() > limit;
            posts.truncate(limit);
            let posts: Vec<Value> = posts
                .into_iter()
                .map(|p| {
                    json!({"category": p.category, "title": p.title, "summary": p.summary,
                           "source": p.source, "url": p.url, "image_url": p.image_url,
                           "published_at": p.published_at, "first_seen_at": p.first_seen_at,
                           "expires_at": p.expires_at, "region": p.region,
                           "story_key": p.story_key, "confidence": p.confidence,
                           "importance": p.importance, "sentiment": p.sentiment,
                           "update_state": p.update_state,
                           "corroboration_count": p.corroboration_count,
                           "updated_at": p.updated_at,
                           "sources": p.sources.into_iter().map(|source| json!({
                               "url": source.url, "source_label": source.source_label,
                               "publisher_key": source.publisher_key, "published_at": source.published_at
                           })).collect::<Vec<_>>()})
                })
                .collect();
            let next_offset = offset.saturating_add(posts.len());
            let (last_refresh_at, last_refresh_posts, last_refresh_error) = list
                .store()
                .status(c)
                .map_err(|error| fail("news_unavailable", &error))?;
            let refresh_errors = list.last_report(c).map(|report| report.errors).unwrap_or_default();
            let source_health = list.store().source_health(c)
                .map_err(|error| fail("news_unavailable", &error))?;
            let character_health = list.store().character_health(c, now(), 6.0 * 3600.0)
                .map_err(|error| fail("news_unavailable", &error))?;
            let source_health: Vec<Value> = source_health.into_iter().map(|source| json!({
                "source_key": source.source_key,
                "source_label": source.source_label,
                "status": source.status,
                "last_attempt_at": source.last_attempt_at,
                "last_success_at": source.last_success_at,
                "item_count": source.item_count,
                "duration_ms": source.duration_ms,
                "error_code": source.error_code
            })).collect();
            Ok(json!({
                "posts": posts,
                "offset": offset,
                "next_offset": next_offset,
                "has_more": has_more,
                "refreshing": list.is_refreshing(c),
                "last_refresh_at": last_refresh_at,
                "last_refresh_posts": last_refresh_posts,
                "last_refresh_error": last_refresh_error,
                "refresh_errors": refresh_errors,
                "source_health": source_health,
                "character_health": {
                    "status": character_health.status,
                    "source_count": character_health.source_count,
                    "healthy_sources": character_health.healthy_sources,
                    "empty_sources": character_health.empty_sources,
                    "failed_sources": character_health.failed_sources,
                    "stale_sources": character_health.stale_sources,
                    "last_attempt_at": character_health.last_attempt_at,
                    "oldest_last_success_at": character_health.oldest_last_success_at
                }
            }))
        }),
    )?;
    d.register(
        "news.refresh",
        Box::new(move |r| {
            let c = r
                .payload
                .get("character_id")
                .and_then(Value::as_str)
                .ok_or_else(|| fail("invalid_payload", "character_id required"))?;
            if !kira_news::store::CHARACTERS.contains(&c) {
                return Err(fail("unknown_character", "unknown news character"));
            }
            if r.payload.get("cancel").and_then(Value::as_bool).unwrap_or(false) {
                let cancelled = svc.cancel_refresh(c);
                Ok(json!({"cancelled": cancelled, "refreshing": svc.is_refreshing(c)}))
            } else {
                Ok(json!({"started": svc.refresh_async(c), "refreshing": svc.is_refreshing(c)}))
            }
        }),
    )
}
