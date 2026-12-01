//! Narrow PyO3 boundary for the Rust-owned long-term memory engine.
use crate::{
    ingest::{self, ModelSource, ObservationFlags},
    lifecycle::{self, HistoryMessage},
    prompt::{self, OlderMessage},
    store::{FactDraft, HabitRecord, SummaryRecord, VoiceSampleRecord},
    CharacterId, FactId, MemoryError, MemoryStore,
};
use kira_core::MessageAffect;
use pyo3::{create_exception, exceptions::{PyException, PyTimeoutError, PyValueError}, prelude::*};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::{atomic::{AtomicUsize, Ordering}, mpsc, Arc, Mutex, OnceLock},
    thread,
    time::Duration,
};

create_exception!(kira_memory_engine, MemoryEngineError, PyException);

fn map_error(error: MemoryError) -> PyErr {
    if matches!(
        &error,
        MemoryError::InvalidCharacterId(_) | MemoryError::InvalidFactId | MemoryError::InvalidInput(_)
    ) {
        PyValueError::new_err(error.to_string())
    } else {
        MemoryEngineError::new_err(error.to_string())
    }
}

fn stable_voice_id(value: &str) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in value.as_bytes() { hash ^= u64::from(*byte); hash = hash.wrapping_mul(0x100000001b3); }
    format!("legacy-voice-{hash:016x}")
}


fn parse_json(value: &str, label: &str) -> PyResult<Value> {
    serde_json::from_str(value).map_err(|error| PyValueError::new_err(format!("{label}: {error}")))
}

/// Reads use a bounded, process-wide worker pool so native SQLite work never holds
/// the GIL and a Python call does not create a fresh operating-system thread.
const MAX_PENDING_MEMORY_READS: usize = 8;
const MEMORY_READ_WORKERS: usize = 4;
static ACTIVE_MEMORY_READS: AtomicUsize = AtomicUsize::new(0);
type ReadJob = Box<dyn FnOnce() + Send + 'static>;

struct ReadPool {
    sender: mpsc::SyncSender<ReadJob>,
}
static READ_POOL: OnceLock<Result<ReadPool, String>> = OnceLock::new();

struct ActiveMemoryRead;

impl Drop for ActiveMemoryRead {
    fn drop(&mut self) {
        ACTIVE_MEMORY_READS.fetch_sub(1, Ordering::AcqRel);
    }
}

fn read_pool() -> Result<&'static ReadPool, PyErr> {
    match READ_POOL.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<ReadJob>(MAX_PENDING_MEMORY_READS);
        let receiver = Arc::new(Mutex::new(receiver));
        let mut started = 0usize;
        for index in 0..MEMORY_READ_WORKERS {
            let receiver = Arc::clone(&receiver);
            let result = thread::Builder::new()
                .name(format!("kira-memory-reader-{index}"))
                .spawn(move || loop {
                    let job = match receiver.lock() {
                        Ok(queue) => queue.recv(),
                        Err(_) => return,
                    };
                    match job {
                        Ok(job) => job(),
                        Err(_) => return,
                    }
                });
            if result.is_ok() {
                started += 1;
            }
        }
        if started == 0 {
            Err("could not start any native memory read workers".to_owned())
        } else {
            Ok(ReadPool { sender })
        }
    }) {
        Ok(pool) => Ok(pool),
        Err(message) => Err(MemoryEngineError::new_err(message.clone())),
    }
}

fn bounded_read<T, F>(
    store: Arc<MemoryStore>,
    timeout_ms: u64,
    operation: F,
) -> Result<T, PyErr>
where
    T: Send + 'static,
    F: FnOnce(Arc<MemoryStore>) -> Result<T, MemoryError> + Send + 'static,
{
    let pool = read_pool()?;
    let active = ACTIVE_MEMORY_READS.fetch_add(1, Ordering::AcqRel);
    if active >= MAX_PENDING_MEMORY_READS {
        ACTIVE_MEMORY_READS.fetch_sub(1, Ordering::AcqRel);
        return Err(MemoryEngineError::new_err("too many pending native memory reads"));
    }
    let (sender, receiver) = mpsc::sync_channel(1);
    let job: ReadJob = Box::new(move || {
        let _active_guard = ActiveMemoryRead;
        let result = operation(store);
        let _ = sender.send(result);
    });
    if let Err(error) = pool.sender.try_send(job) {
        ACTIVE_MEMORY_READS.fetch_sub(1, Ordering::AcqRel);
        let message = match error {
            mpsc::TrySendError::Full(_) => "native memory read queue is full".to_owned(),
            mpsc::TrySendError::Disconnected(_) => "native memory read workers are unavailable".to_owned(),
        };
        return Err(MemoryEngineError::new_err(message));
    }
    match receiver.recv_timeout(Duration::from_millis(timeout_ms.max(1))) {
        Ok(result) => result.map_err(map_error),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(PyTimeoutError::new_err(
            format!("memory read exceeded its {} ms budget", timeout_ms.max(1)),
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(MemoryEngineError::new_err(
            "memory read worker terminated without a result",
        )),
    }
}

#[pyfunction]
fn normalize_text(value: &str) -> String {
    crate::text::normalize(value)
}

#[pyfunction]
fn query_from_context(context_json: &str) -> PyResult<String> {
    let value = parse_json(context_json, "query context")?;
    let rows = value.as_array().ok_or_else(|| PyValueError::new_err("query context must be an array"))?;
    let users: Vec<String> = rows.iter().filter_map(|row| {
        let object = row.as_object()?;
        if object.get("role").and_then(Value::as_str) != Some("user") { return None; }
        object.get("content").and_then(Value::as_str).map(str::to_owned)
    }).collect();
    let current = users.last().map(String::as_str).unwrap_or_default();
    let previous = if users.len() > 1 { users[users.len() - 2].as_str() } else { "" };
    Ok(prompt::query_from_context(previous, current))
}

#[pyclass(name = "MemoryEngine")]
pub struct PyMemoryEngine {
    store: Arc<MemoryStore>,
    character_id: CharacterId,
    timeout_ms: u64,
}

#[pymethods]
impl PyMemoryEngine {
    #[new]
    #[pyo3(signature = (data_dir, character_id, timeout_ms=150))]
    fn new(data_dir: &str, character_id: &str, timeout_ms: u64) -> PyResult<Self> {
        let character_id = CharacterId::new(character_id.to_owned()).map_err(map_error)?;
        let store = MemoryStore::open(Path::new(data_dir), &character_id).map_err(map_error)?;
        Ok(Self { store: Arc::new(store), character_id, timeout_ms: timeout_ms.clamp(10, 5_000) })
    }

    #[getter]
    fn character_id(&self) -> String { self.character_id.as_str().to_owned() }

    fn database_path(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        py.detach(move || store.database_path(&character).map(|path| path.to_string_lossy().into_owned()))
            .map_err(map_error)
    }

    fn observe_message(
        &self, py: Python<'_>, message_id: &str, role: &str, content: &str,
        now: i64, local_date: &str, local_hour: u8, assistant_style_ok: bool,
    ) -> PyResult<Option<String>> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let message_id = message_id.to_owned();
        let role = role.to_owned();
        let content = content.to_owned();
        let flags = ObservationFlags {
            local_date: local_date.to_owned(), local_hour, assistant_style_ok,
        };
        py.detach(move || {
            ingest::observe_message(&store, &character, &message_id, &role, &content, now, &flags)
                .and_then(|report| report.map(|value| serde_json::to_string(&json!({
                    "facts_added": value.facts_added,
                    "moments_added": value.moments_added,
                    "language_rules_added": value.language_rules_added,
                    "voice_sample_added": value.voice_sample_added,
                    "joke_added": value.joke_added,
                    "habit_updated": value.habit_updated
                }))).transpose().map_err(MemoryError::from))
        }).map_err(map_error)
    }

    fn normalize_text(&self, value: &str) -> String {
        crate::text::normalize(value)
    }

    fn current_value(&self, py: Python<'_>, predicate: &str, subject: &str, now: i64) -> PyResult<Option<String>> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let predicate = predicate.to_owned();
        let subject = subject.to_owned();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            store.current_value(&character, &subject, &predicate, now)
        }))
    }

    fn query_from_context(&self, context_json: &str) -> PyResult<String> {
        query_from_context(context_json)
    }

    #[pyo3(signature = (older_json, voice_samples, now, query, budget, query_vector_json=None, model_tag=None, index_version=1, top_k=6))]
    fn build_block(
        &self, py: Python<'_>, older_json: &str, voice_samples: bool,
        now: i64, query: Option<String>, budget: usize,
        query_vector_json: Option<String>, model_tag: Option<String>, index_version: u32, top_k: usize,
    ) -> PyResult<String> {
        let query_vector = match query_vector_json {
            Some(raw) => Some(serde_json::from_str::<Vec<f32>>(&raw)
                .map_err(|error| PyValueError::new_err(error.to_string()))?),
            None => None,
        };
        let value = parse_json(older_json, "older messages")?;
        let rows = value.as_array().ok_or_else(|| PyValueError::new_err("older messages must be a JSON array"))?;
        let mut older = Vec::with_capacity(rows.len().min(500));
        for row in rows.iter().take(500) {
            let object = row.as_object().ok_or_else(|| PyValueError::new_err("older message must be an object"))?;
            older.push(OlderMessage {
                role: object.get("role").and_then(Value::as_str).unwrap_or_default().to_owned(),
                content: object.get("content").and_then(Value::as_str).unwrap_or_default().to_owned(),
            });
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            prompt::build_block_hybrid(
                &store, &character, &older, voice_samples, now, query.as_deref(),
                query_vector.as_deref(), model_tag.as_deref(), index_version, top_k, budget,
            )
        })).map_err(|error| error)
    }

    fn list_items(&self, py: Python<'_>, include_archived: bool, limit: usize, now: i64) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            let items = lifecycle::list_items(&store, &character, include_archived, limit.clamp(1, 10_000), now)?;
            serde_json::to_string(&Value::Array(items.into_iter().map(|item| json!({
                "id": item.id, "group": item.group, "kind": item.kind,
                "text": item.text, "ts": item.ts, "archived": item.archived
            })).collect())).map_err(MemoryError::from)
        })).map_err(|error| error)
    }

    fn initiative_candidates_json(&self, py: Python<'_>, now: i64) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            let candidates = lifecycle::initiative_candidates(&store, &character, now)?;
            serde_json::to_string(&candidates).map_err(MemoryError::from)
        })).map_err(|error| error)
    }

    fn update_item(&self, py: Python<'_>, item_id: &str, text: &str, now: i64) -> PyResult<bool> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let id = item_id.to_owned();
        let text = text.to_owned();
        py.detach(move || lifecycle::update_item(&store, &character, &id, &text, now)).map_err(map_error)
    }

    fn delete_item(&self, py: Python<'_>, item_id: &str) -> PyResult<bool> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let id = item_id.to_owned();
        py.detach(move || lifecycle::delete_item(&store, &character, &id)).map_err(map_error)
    }

    fn add_note(&self, py: Python<'_>, text: &str, now: i64) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let text = text.to_owned();
        py.detach(move || lifecycle::add_note(&store, &character, &text, None, now)
            .map(|fact| fact.id.to_string())).map_err(map_error)
    }

    fn forget_conversation(&self, py: Python<'_>) -> PyResult<usize> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        py.detach(move || lifecycle::forget_conversation(&store, &character)).map_err(map_error)
    }

    fn forget_all(&self, py: Python<'_>, history_watermark: &str) -> PyResult<()> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let watermark = history_watermark.to_owned();
        py.detach(move || lifecycle::forget_all(&store, &character, &watermark)).map_err(map_error)
    }

    fn needs_summary(&self, py: Python<'_>, total: usize, window: usize) -> PyResult<bool> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| lifecycle::needs_summary(&store, &character, total, window)))
    }

    fn maintain(&self, py: Python<'_>, rows_json: &str, window: usize, now: i64) -> PyResult<bool> {
        let value = parse_json(rows_json, "history rows")?;
        let rows = value.as_array().ok_or_else(|| PyValueError::new_err("history rows must be an array"))?;
        let mut messages = Vec::with_capacity(rows.len().min(10_000));
        for row in rows.iter().take(10_000) {
            let object = row.as_object().ok_or_else(|| PyValueError::new_err("history row must be an object"))?;
            let message_id = object.get("id").map(|v| if let Some(s)=v.as_str(){s.to_owned()}else{v.to_string()}).unwrap_or_default();
            let state_labels = if let Some(raw_affect) = object.get("affect") {
                let affect: MessageAffect = serde_json::from_value(raw_affect.clone())
                    .map_err(|error| PyValueError::new_err(format!("invalid message affect: {error}")))?;
                affect.validate().map_err(|error| PyValueError::new_err(error.to_string()))?;
                if affect.character_id != self.character_id || affect.message_id != message_id {
                    return Err(PyValueError::new_err("message affect character or message ID mismatch"));
                }
                affect.state_labels
            } else {
                object.get("state_labels").and_then(Value::as_array)
                    .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default()
            };
            messages.push(HistoryMessage {
                id: message_id,
                role: object.get("role").and_then(Value::as_str).unwrap_or_default().to_owned(),
                content: object.get("content").and_then(Value::as_str).unwrap_or_default().to_owned(),
                state_labels,
            });
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        py.detach(move || lifecycle::maintain(&store, &character, &messages, window, now)).map_err(map_error)
    }

    fn ingest_model_facts(
        &self, py: Python<'_>, batch_id: &str, raw_json: &str, sources_json: &str, now: i64,
    ) -> PyResult<Option<String>> {
        let sources_value = parse_json(sources_json, "model fact sources")?;
        let rows = sources_value.as_array().ok_or_else(|| PyValueError::new_err("model fact sources must be an array"))?;
        let mut sources = Vec::with_capacity(rows.len().min(2_000));
        for row in rows.iter().take(2_000) {
            let object = row.as_object().ok_or_else(|| PyValueError::new_err("model fact source must be an object"))?;
            sources.push(ModelSource {
                source_id: object.get("source_id").map(|v| if let Some(s)=v.as_str(){s.to_owned()}else{v.to_string()}).unwrap_or_default(),
                speaker: object.get("speaker").and_then(Value::as_str).unwrap_or_default().to_owned(),
                text: object.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
            });
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let batch_id = batch_id.to_owned();
        let raw_json = raw_json.to_owned();
        py.detach(move || ingest::ingest_model_facts(&store, &character, &batch_id, &raw_json, &sources, now)
            .map(|report| report.map(|item| json!({"accepted":item.accepted,"rejected":item.rejected}).to_string()))).map_err(map_error)
    }

    fn retrieve(&self, py: Python<'_>, query: &str, query_vector_json: Option<String>, model_tag: Option<String>, index_version: u32, limit: usize, now: i64) -> PyResult<String> {
        let vector = match query_vector_json {
            Some(raw) => Some(serde_json::from_str::<Vec<f32>>(&raw).map_err(|error| PyValueError::new_err(error.to_string()))?),
            None => None,
        };
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let query = query.to_owned();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            let results = store.retrieve_hybrid(&character, &query, vector.as_deref(), model_tag.as_deref(), index_version, limit, now, 2_000, 20_000)?;
            let values = results.into_iter().map(|item| json!({
                "id": item.id, "text": item.text, "score": item.score,
                "pinned": item.pinned, "earlier_value": item.earlier_value
            })).collect();
            serde_json::to_string(&Value::Array(values)).map_err(MemoryError::from)
        }))
    }

    fn pending_vector_batch(&self, py: Python<'_>, limit: usize) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            let batch = store.pending_vector_batch(&character, limit)?;
            serde_json::to_string(&batch.iter().map(|item| json!({"fact_id":item.fact_id,"text":item.text})).collect::<Vec<_>>())
                .map_err(MemoryError::from)
        }))
    }

    fn save_vector(&self, py: Python<'_>, fact_id: &str, model_tag: &str, index_version: u32, vector_json: &str, now: i64) -> PyResult<()> {
        let vector: Vec<f32> = serde_json::from_str(vector_json).map_err(|error| PyValueError::new_err(error.to_string()))?;
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let fact_id = FactId::parse(&character, fact_id.to_owned()).map_err(map_error)?;
        let model_tag = model_tag.to_owned();
        py.detach(move || store.save_vector(&character, &fact_id, &model_tag, index_version, &vector, now)).map_err(map_error)
    }

    fn backfill_history_batch(&self, py: Python<'_>, rows_json: &str, now: i64) -> PyResult<String> {
        let value = parse_json(rows_json, "backfill rows")?;
        let rows = value.as_array().ok_or_else(|| PyValueError::new_err("backfill rows must be an array"))?;
        if rows.len() > 500 { return Err(PyValueError::new_err("backfill batch exceeds 500 rows")); }
        let mut parsed = Vec::with_capacity(rows.len());
        for row in rows {
            let object = row.as_object().ok_or_else(|| PyValueError::new_err("backfill row must be an object"))?;
            let id_value = object.get("id").ok_or_else(|| PyValueError::new_err("backfill row has no id"))?;
            let id = if let Some(value) = id_value.as_str() { value.to_owned() } else { id_value.to_string() };
            let numeric_id = id.parse::<i64>().map_err(|_| PyValueError::new_err("chat message IDs must be numeric"))?;
            if numeric_id < 0 { return Err(PyValueError::new_err("chat message IDs must be non-negative")); }
            parsed.push((
                numeric_id, id,
                object.get("role").and_then(Value::as_str).unwrap_or_default().to_owned(),
                object.get("content").and_then(Value::as_str).unwrap_or_default().to_owned(),
                object.get("local_date").and_then(Value::as_str).unwrap_or("1970-01-01").to_owned(),
                object.get("local_hour").and_then(Value::as_u64).unwrap_or(0).min(23) as u8,
                object.get("assistant_style_ok").and_then(Value::as_bool).unwrap_or(false),
                object.get("timestamp").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(now).max(0),
            ));
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        py.detach(move || {
            let watermark = store.get_meta(&character, "history_watermark")?.unwrap_or_else(|| "0".to_owned()).parse::<i64>()
                .map_err(|_| MemoryError::CorruptDatabase("history watermark is not numeric".to_owned()))?;
            let mut processed = 0usize;
            let mut latest = watermark;
            for (numeric_id, id, role, content, local_date, local_hour, style_ok, message_time) in parsed {
                if numeric_id <= watermark { continue; }
                let flags = ObservationFlags { local_date, local_hour, assistant_style_ok: style_ok };
                ingest::observe_message(&store, &character, &id, &role, &content, message_time, &flags)?;
                processed += 1;
                latest = latest.max(numeric_id);
            }
            if latest > watermark { store.set_meta(&character, "history_watermark", &latest.to_string())?; }
            Ok(json!({"processed":processed,"watermark":latest}).to_string())
        }).map_err(map_error)
    }

    fn get_cursor(&self, py: Python<'_>, key: &str) -> PyResult<Option<String>> {
        if !matches!(key, "history_watermark" | "writer_cursor" | "summarized" | "legacy_migration_v1") {
            return Err(PyValueError::new_err("unsupported memory cursor"));
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let key = key.to_owned();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| store.get_meta(&character, &key)))
    }

    fn set_cursor(&self, py: Python<'_>, key: &str, value: &str) -> PyResult<()> {
        if !matches!(key, "writer_cursor" | "summarized" | "legacy_migration_v1") {
            return Err(PyValueError::new_err("unsupported memory cursor"));
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let key = key.to_owned();
        let value = value.to_owned();
        py.detach(move || store.set_meta(&character, &key, &value)).map_err(map_error)
    }

    fn stats_json(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            let stats = lifecycle::stats(&store, &character)?;
            serde_json::to_string(&json!({
                "active_facts":stats.active_facts,"archived_facts":stats.archived_facts,
                "superseded_facts":stats.superseded_facts,"uncertain_facts":stats.uncertain_facts,
                "summaries":stats.summaries,"voice_samples":stats.voice_samples,
                "habits_messages":stats.habits_messages,"archived_this_sweep":stats.archived_this_sweep,
                "quarantine_items":stats.quarantine_items,"history_watermark":stats.history_watermark,
                "retention_policy":stats.retention_policy
            })).map_err(MemoryError::from)
        }))
    }

    fn health_json(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        py.detach(move || bounded_read(store, timeout, move |store| {
            store.integrity_check(&character)?;
            Ok(json!({"ok":true,"character_id":character.as_str(),"schema_version":crate::SCHEMA_VERSION}).to_string())
        }))
    }

    /// Flush the WAL and create a verified rotating backup during graceful shutdown.
    fn checkpoint_and_backup(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        py.detach(move || {
            store.checkpoint_and_backup(&character)
                .map(|path| path.to_string_lossy().into_owned())
        }).map_err(map_error)
    }

    fn import_legacy_bundle_json(&self, py: Python<'_>, bundle_json: &str, now: i64) -> PyResult<String> {
        let bundle = parse_json(bundle_json, "legacy memory bundle")?;
        let object = bundle.as_object().ok_or_else(|| PyValueError::new_err("legacy bundle must be an object"))?;
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let facts = object.get("facts").and_then(Value::as_array).cloned().unwrap_or_default();
        let summaries = object.get("summaries").and_then(Value::as_array).cloned().unwrap_or_default();
        let voices = object.get("voice").and_then(Value::as_array).cloned().unwrap_or_default();
        let quarantine = object.get("quarantine").and_then(Value::as_array).cloned().unwrap_or_default();
        let habits = object.get("habits").cloned();
        let metadata = object.get("metadata").and_then(Value::as_object).cloned().unwrap_or_default();
        py.detach(move || {
            let mut fact_ids = std::collections::HashMap::<String, FactId>::new();
            let mut fact_count = 0usize;
            let mut evidence_count = 0usize;
            let mut rejected = 0usize;

            for item in facts.iter().take(10_000) {
                let Some(row) = item.as_object() else { rejected += 1; continue; };
                let legacy_id = row.get("legacy_id").and_then(Value::as_str).unwrap_or_default().trim();
                let subject = row.get("subject").and_then(Value::as_str).unwrap_or("user").to_owned();
                let predicate = row.get("predicate").and_then(Value::as_str).unwrap_or("note").to_owned();
                let value = row.get("value").and_then(Value::as_str).unwrap_or_default().to_owned();
                let text = row.get("text").and_then(Value::as_str).unwrap_or(&value).to_owned();
                if legacy_id.is_empty() || value.trim().is_empty() || text.trim().is_empty() { rejected += 1; continue; }
                let timestamp = |key: &str, fallback: i64| -> i64 {
                    row.get(key).and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(fallback).max(0)
                };
                let category = match row.get("category").and_then(Value::as_str) {
                    Some("permanent" | "temporary" | "event" | "unverified") => row.get("category").and_then(Value::as_str).unwrap_or("unverified"),
                    _ => "unverified",
                };
                let status = match row.get("status").and_then(Value::as_str) {
                    Some("active" | "superseded" | "uncertain" | "retracted") => row.get("status").and_then(Value::as_str).unwrap_or("active"),
                    _ => "active",
                };
                let tier = if row.get("tier").and_then(Value::as_str) == Some("archive") { "archive" } else { "active" };
                let created_at = timestamp("created_at", timestamp("valid_from", now));
                let valid_to = row.get("valid_to").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64)));
                let draft = FactDraft {
                    subject, predicate, value, text, category: category.to_owned(),
                    status: status.to_owned(), tier: tier.to_owned(), source_kind: "legacy".to_owned(),
                    valid_from: timestamp("valid_from", created_at), valid_to,
                    supersedes: Vec::new(), legacy: true, origin_key: Some(legacy_id.to_owned()),
                };
                let record = store.create_fact(&character, &draft, timestamp("updated_at", created_at))?;
                fact_ids.insert(legacy_id.to_owned(), record.id.clone());
                if let Some(aliases) = row.get("legacy_aliases").and_then(Value::as_array) {
                    for alias in aliases.iter().filter_map(Value::as_str) {
                        if !alias.trim().is_empty() { fact_ids.insert(alias.to_owned(), record.id.clone()); }
                    }
                }
                fact_count += 1;

                if let Some(evidence) = row.get("evidence").and_then(Value::as_array) {
                    for proof in evidence.iter().take(100) {
                        let Some(proof) = proof.as_object() else { rejected += 1; continue; };
                        let quote = proof.get("quote").and_then(Value::as_str).unwrap_or_default();
                        let speaker = proof.get("speaker").and_then(Value::as_str).unwrap_or("user");
                        let source_text = proof.get("source_text").and_then(Value::as_str);
                        if quote.trim().is_empty() || !matches!(speaker, "user" | "assistant" | "system" | "tool")
                            || source_text.is_some_and(|source| !crate::text::quote_in(quote, source)) {
                            rejected += 1; continue;
                        }
                        let message_id = proof.get("message_id").filter(|value| !value.is_null())
                            .map(|value| if let Some(text)=value.as_str(){text.to_owned()}else{value.to_string()});
                        let evidence_at = proof.get("created_at")
                            .and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64)))
                            .unwrap_or(created_at).max(0);
                        if store.add_evidence(&character, &record.id, message_id.as_deref(), speaker, quote, evidence_at)? {
                            evidence_count += 1;
                        }
                    }
                }
            }

            // Resolve legacy supersedes IDs only after every fact has a stable native ID.
            for item in facts.iter().take(10_000) {
                let Some(row) = item.as_object() else { continue; };
                let legacy_id = row.get("legacy_id").and_then(Value::as_str).unwrap_or_default();
                let Some(fact_id) = fact_ids.get(legacy_id).cloned() else { continue; };
                let supersedes_value = row.get("supersedes");
                let supersedes_rows: Vec<String> = match supersedes_value {
                    Some(Value::Array(values)) => values.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                    Some(Value::String(raw)) => serde_json::from_str::<Vec<String>>(raw).unwrap_or_default(),
                    _ => Vec::new(),
                };
                let mut supersedes = Vec::<FactId>::new();
                for old_id in &supersedes_rows {
                    if let Some(native_id) = fact_ids.get(old_id) {
                        if native_id != &fact_id && !supersedes.contains(native_id) {
                            supersedes.push(native_id.clone());
                        }
                    }
                }
                if supersedes.is_empty() { continue; }
                let timestamp = |key: &str, fallback: i64| -> i64 {
                    row.get(key).and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(fallback).max(0)
                };
                let created_at = timestamp("created_at", timestamp("valid_from", now));
                let valid_to = row.get("valid_to").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64)));
                let draft = FactDraft {
                    subject: row.get("subject").and_then(Value::as_str).unwrap_or("user").to_owned(),
                    predicate: row.get("predicate").and_then(Value::as_str).unwrap_or("note").to_owned(),
                    value: row.get("value").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    text: row.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                    category: match row.get("category").and_then(Value::as_str) {
                        Some("permanent" | "temporary" | "event" | "unverified") => row.get("category").and_then(Value::as_str).unwrap_or("unverified").to_owned(),
                        _ => "unverified".to_owned(),
                    },
                    status: match row.get("status").and_then(Value::as_str) {
                        Some("active" | "superseded" | "uncertain" | "retracted") => row.get("status").and_then(Value::as_str).unwrap_or("active").to_owned(),
                        _ => "active".to_owned(),
                    },
                    tier: (if row.get("tier").and_then(Value::as_str) == Some("archive") {"archive"} else {"active"}).to_owned(),
                    source_kind: "legacy".to_owned(), valid_from: timestamp("valid_from", created_at), valid_to,
                    supersedes, legacy: true, origin_key: Some(legacy_id.to_owned()),
                };
                store.update_fact(&character, &fact_id, &draft, timestamp("updated_at", created_at))?;
            }

            let mut summary_count = 0usize;
            for item in summaries.iter().take(10_000) {
                let Some(row) = item.as_object() else { rejected += 1; continue; };
                let id = row.get("id").and_then(Value::as_str).unwrap_or_default();
                let text = row.get("text").and_then(Value::as_str).unwrap_or_default();
                if id.trim().is_empty() || text.trim().is_empty() { rejected += 1; continue; }
                let source_ids = row.get("source_ids").map(|v| if v.is_string(){v.as_str().unwrap_or("[]").to_owned()}else{v.to_string()}).unwrap_or_else(|| "[]".to_owned());
                let count = row.get("count").and_then(Value::as_i64).unwrap_or(0).max(0);
                let ts = row.get("ts").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(now).max(0);
                store.put_summary(&character, &SummaryRecord { id:id.to_owned(), text:text.to_owned(), ts, count, source_ids })?;
                summary_count += 1;
            }

            let mut voice_count = 0usize;
            for item in voices.iter().take(1_000) {
                let (id, text, ts) = if let Some(row) = item.as_object() {
                    (row.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
                     row.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
                     row.get("ts").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(now).max(0))
                } else if let Some(text) = item.as_str() {
                    (stable_voice_id(text), text.to_owned(), now)
                } else { rejected += 1; continue; };
                if id.trim().is_empty() || text.trim().is_empty() { rejected += 1; continue; }
                store.put_voice_sample(&character, &VoiceSampleRecord { id, text, ts })?;
                voice_count += 1;
            }

            if let Some(value) = habits {
                if let Some(row) = value.as_object() {
                    let hours: Vec<u64> = row.get("hours").and_then(Value::as_array)
                        .map(|items| items.iter().map(|v| v.as_u64().unwrap_or(0)).collect()).unwrap_or_else(|| vec![0;24]);
                    if hours.len() == 24 {
                        let days: Vec<String> = row.get("days").and_then(Value::as_array)
                            .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
                        let first_seen = row.get("first_seen").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).filter(|n| *n >= 0);
                        store.set_habits(&character, &HabitRecord {
                            hour_counts: hours, messages: row.get("messages").and_then(Value::as_u64).unwrap_or(0),
                            chars: row.get("chars").and_then(Value::as_u64).unwrap_or(0), first_seen,
                            first_seen_date: row.get("first_seen_date").and_then(Value::as_str).map(str::to_owned),
                            days,
                        })?;
                    }
                }
            }
            let mut quarantine_count = 0usize;
            for item in quarantine.iter().take(10_000) {
                let Some(row) = item.as_object() else { rejected += 1; continue; };
                let reason = row.get("reason").and_then(Value::as_str).unwrap_or("legacy quarantine");
                let payload = row.get("payload").and_then(Value::as_str).unwrap_or("{}");
                let created_at = row.get("created_at").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(now).max(0);
                store.quarantine(&character, reason, payload, created_at)?;
                quarantine_count += 1;
            }
            for (key, value) in metadata {
                if matches!(key.as_str(), "writer_cursor" | "history_watermark" | "summarized") {
                    let value = if let Some(text) = value.as_str() { text.to_owned() } else { value.to_string() };
                    store.set_meta(&character, &key, &value)?;
                }
            }
            Ok(json!({"facts":fact_count,"evidence":evidence_count,"summaries":summary_count,"voice":voice_count,"quarantine":quarantine_count,"rejected":rejected}).to_string())
        }).map_err(map_error)
    }

    fn verification_json(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms.max(5_000);
        py.detach(move || bounded_read(store, timeout, move |store| {
            let fact_records = store.list_facts(&character, true, 10_000)?;
            let fact_origins: Vec<String> = fact_records.iter()
                .filter(|fact| fact.legacy)
                .filter_map(|fact| fact.origin_key.clone())
                .collect();
            let facts = fact_records.len();
            let evidence = store.evidence_count(&character)?;
            let summary_records = store.list_summaries(&character, 10_000)?;
            let summary_ids: Vec<String> = summary_records.iter().map(|item| item.id.clone()).collect();
            let summaries = summary_records.len();
            let voice_records = store.list_voice_samples(&character, 10_000)?;
            let voice_ids: Vec<String> = voice_records.iter().map(|item| item.id.clone()).collect();
            let voice = voice_records.len();
            let habits = store.get_habits(&character)?.is_some();
            let quarantine = lifecycle::stats(&store, &character)?.quarantine_items;
            Ok(json!({
                "facts":facts,"fact_origins":fact_origins,"evidence":evidence,
                "summaries":summaries,"summary_ids":summary_ids,
                "voice":voice,"voice_ids":voice_ids,"quarantine":quarantine,"habits":habits
            }).to_string())
        }))
    }



    fn rebuild_index(&self, py: Python<'_>) -> PyResult<usize> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        py.detach(move || store.rebuild_index(&character)).map_err(map_error)
    }
}

#[pymodule]
fn kira_memory_engine(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyMemoryEngine>()?;
    module.add_function(wrap_pyfunction!(query_from_context, module)?)?;
    module.add_function(wrap_pyfunction!(normalize_text, module)?)?;
    module.add("MemoryEngineError", module.py().get_type::<MemoryEngineError>())?;
    Ok(())
}
