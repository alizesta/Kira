use jni::objects::{JClass, JFloatArray, JString};
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;
use kira_core::CharacterId;
use kira_emotional_engine::{
    load_native_checkpoint, save_native_checkpoint, CharacterProfile, CharacterRegistry,
    CharacterState, EmotionEvent, EventApplyOutcome,
};
use kira_memory_engine::{
    retrieve::DEFAULT_TERM_DF_CAP, FactDraft, MemoryStore,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

const ABI_VERSION: jint = 1;
const MAX_REQUEST_BYTES: usize = 128 * 1024;
const MAX_EVENT_BYTES: usize = 64 * 1024;
const MAX_RETRIEVAL_QUERY_CHARS: usize = 500;
const MAX_RETRIEVAL_ITEMS: usize = 6;
const MAX_NOTE_CHARS: usize = 200;
const MAX_TTS_CHARS: usize = 20_000;
const MAX_TTS_BYTES: usize = MAX_TTS_CHARS * 4;

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);
static SESSIONS: OnceLock<Mutex<HashMap<u64, Arc<NativeSession>>>> = OnceLock::new();
static RUNTIMES: OnceLock<Mutex<HashMap<String, Weak<Mutex<NativeCharacterRuntime>>>>> =
    OnceLock::new();

struct NativeCharacterRuntime {
    memory: MemoryStore,
    characters: CharacterRegistry,
    emotion_directory: PathBuf,
}

struct NativeSession {
    character_id: CharacterId,
    runtime: Arc<Mutex<NativeCharacterRuntime>>,
    cancelled: AtomicBool,
    operation_lock: Mutex<()>,
}

fn sessions() -> &'static Mutex<HashMap<u64, Arc<NativeSession>>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn runtimes() -> &'static Mutex<HashMap<String, Weak<Mutex<NativeCharacterRuntime>>>> {
    RUNTIMES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn response(
    request_id: Option<&str>,
    ok: bool,
    code: &str,
    message: Option<&str>,
    payload: Value,
) -> String {
    json!({
        "contract_version": ABI_VERSION,
        "request_id": request_id,
        "ok": ok,
        "code": code,
        "message": message,
        "payload": payload
    })
    .to_string()
}

fn success(request_id: Option<&str>, payload: Value) -> String {
    response(request_id, true, "ok", None, payload)
}

fn failure(request_id: Option<&str>, code: &str, message: &str) -> String {
    response(request_id, false, code, Some(message), Value::Null)
}

fn read_java_string<'local>(
    env: &mut JNIEnv<'local>,
    value: &JString<'local>,
    max_utf16_units: usize,
    max_utf8_bytes: usize,
) -> Result<String, ()> {
    if env.exception_check().map_err(|_| ())? {
        return Err(());
    }
    // SAFETY: env and value are valid JNI references for this native frame;
    // the pending-exception check above satisfies the JNI precondition.
    let length = unsafe {
        let raw_env = env.get_raw();
        let interface = *raw_env;
        let get_string_length = (*interface).GetStringLength.ok_or(())?;
        get_string_length(raw_env, value.as_raw())
    };
    if length < 0 || length as usize > max_utf16_units {
        return Err(());
    }
    let text: String = env.get_string(value).map_err(|_| ())?.into();
    if !text_within_bounds(&text, max_utf16_units, max_utf8_bytes) {
        return Err(());
    }
    Ok(text)
}

fn text_within_bounds(text: &str, max_utf16_units: usize, max_utf8_bytes: usize) -> bool {
    text.encode_utf16().count() <= max_utf16_units && text.len() <= max_utf8_bytes
}

fn write_java_string<'local>(env: &mut JNIEnv<'local>, value: String) -> jstring {
    match env.new_string(value) {
        Ok(value) => value.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
        })
}

fn now_unix_seconds() -> Result<(f64, i64), &'static str> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "clock")?;
    let seconds = i64::try_from(duration.as_secs()).map_err(|_| "clock")?;
    Ok((duration.as_secs_f64(), seconds))
}

fn default_profile(character_id: &CharacterId) -> CharacterProfile {
    let display_name = match character_id.as_str() {
        "kira" => "Kira",
        "ren" => "Ren",
        "mika" => "Mika",
        _ => "Assistant",
    };
    CharacterProfile {
        id: character_id.clone(),
        display_name: display_name.to_owned(),
        identity_version: 1,
        baseline_traits: BTreeMap::new(),
    }
}

fn open_runtime(
    character_id: &CharacterId,
    data_directory: &str,
) -> Result<Arc<Mutex<NativeCharacterRuntime>>, &'static str> {
    if data_directory.trim().is_empty() || data_directory.len() > 4096 {
        return Err("invalid_path");
    }
    let input_path = Path::new(data_directory);
    if !input_path.is_absolute() {
        return Err("invalid_path");
    }
    fs::create_dir_all(input_path).map_err(|_| "storage")?;
    let canonical_directory = fs::canonicalize(input_path).map_err(|_| "storage")?;
    let runtime_key = format!("{}::{}", canonical_directory.to_string_lossy(), character_id.as_str());
    let mut cache = runtimes().lock().map_err(|_| "internal")?;
    cache.retain(|_, runtime| runtime.strong_count() > 0);
    if let Some(existing) = cache.get(&runtime_key).and_then(Weak::upgrade) {
        return Ok(existing);
    }

    let memory = MemoryStore::open(&canonical_directory, character_id).map_err(|_| "storage")?;
    let emotion_directory = canonical_directory.join("emotion_engine");
    let mut characters = CharacterRegistry::default();
    let (now, _) = now_unix_seconds()?;
    match load_native_checkpoint(&emotion_directory, character_id).map_err(|_| "storage")? {
        Some((_captured_at, checkpoint)) => {
            characters
                .restore_aggregate_json(character_id, &checkpoint, now)
                .map_err(|_| "storage")?;
        }
        None => {
            let state = CharacterState::new(default_profile(character_id)).map_err(|_| "internal")?;
            characters.insert(state).map_err(|_| "internal")?;
        }
    }

    let runtime = Arc::new(Mutex::new(NativeCharacterRuntime {
        memory,
        characters,
        emotion_directory,
    }));
    cache.insert(runtime_key, Arc::downgrade(&runtime));
    Ok(runtime)
}

fn get_session(handle: jlong) -> Result<Arc<NativeSession>, &'static str> {
    if handle <= 0 {
        return Err("not_found");
    }
    let guard = sessions().lock().map_err(|_| "internal")?;
    guard
        .get(&(handle as u64))
        .cloned()
        .ok_or("not_found")
}

fn create_session(character_id: String, data_directory: String) -> String {
    let character_id = match CharacterId::new(character_id) {
        Ok(value) if matches!(value.as_str(), "kira" | "ren" | "mika") => value,
        _ => return failure(None, "invalid_argument", "Invalid character identifier."),
    };
    let runtime = match open_runtime(&character_id, &data_directory) {
        Ok(value) => value,
        Err("invalid_path") => {
            return failure(None, "invalid_argument", "A valid app-private absolute data path is required.")
        }
        Err("storage") => {
            return failure(None, "internal", "Native character storage could not be opened safely.")
        }
        Err(_) => return failure(None, "internal", "Native character runtime is unavailable."),
    };
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    if handle == 0 || handle > i64::MAX as u64 {
        return failure(None, "internal", "Native session handle space is exhausted.");
    }
    let session = Arc::new(NativeSession {
        character_id: character_id.clone(),
        runtime,
        cancelled: AtomicBool::new(false),
        operation_lock: Mutex::new(()),
    });
    let mut guard = match sessions().lock() {
        Ok(value) => value,
        Err(_) => return failure(None, "internal", "Native session registry is unavailable."),
    };
    guard.insert(handle, session);
    success(
        None,
        json!({
            "handle": handle,
            "character_id": character_id.as_str()
        }),
    )
}

fn request_payload<'a>(object: &'a serde_json::Map<String, Value>) -> Result<&'a Value, &'static str> {
    match object.get("payload") {
        Some(value) if value.is_object() => Ok(value),
        Some(_) => Err("invalid_argument"),
        None => Err("invalid_argument"),
    }
}

fn emotion_apply_event(
    session: &NativeSession,
    request_id: &str,
    payload: &Value,
) -> String {
    let event_value = match payload.get("event") {
        Some(value) if value.is_object() => value.clone(),
        _ => return failure(Some(request_id), "invalid_argument", "A typed emotion event is required."),
    };
    let event_json = match serde_json::to_vec(&event_value) {
        Ok(value) if value.len() <= MAX_EVENT_BYTES => value,
        _ => return failure(Some(request_id), "invalid_argument", "Emotion event exceeds the input limit."),
    };
    let event: EmotionEvent = match serde_json::from_slice(&event_json) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "invalid_argument", "Emotion event schema is invalid."),
    };
    let (wall_clock, _) = match now_unix_seconds() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "System clock is unavailable."),
    };
    if event.occurred_at > wall_clock + 300.0 {
        return failure(Some(request_id), "invalid_argument", "Emotion event timestamp is too far in the future.");
    }
    if event.character_id != session.character_id.as_str() {
        return failure(Some(request_id), "invalid_argument", "Emotion event character scope does not match the session.");
    }
    let mut runtime = match session.runtime.lock() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Native character runtime lock is unavailable."),
    };
    let mut next_characters = runtime.characters.clone();
    let state = match next_characters.get_mut(&session.character_id) {
        Some(value) => value,
        None => return failure(Some(request_id), "internal", "Native character state is unavailable."),
    };
    let applied = match state.apply_event(&session.character_id, event) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "invalid_argument", "Emotion event was rejected by the Rust domain engine."),
    };
    let (now, _) = match now_unix_seconds() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "System clock is unavailable."),
    };
    let snapshot_json = match next_characters.aggregate_snapshot_json(&session.character_id, now) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Emotion snapshot could not be produced."),
    };
    let snapshot: Value = match serde_json::from_str(&snapshot_json) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Emotion snapshot serialization failed."),
    };
    let captured_at = match snapshot.get("captured_at").and_then(Value::as_f64) {
        Some(value) if value.is_finite() && value >= 0.0 => value,
        _ => return failure(Some(request_id), "internal", "Emotion snapshot timestamp is invalid."),
    };
    if save_native_checkpoint(
        &runtime.emotion_directory,
        &session.character_id,
        captured_at,
        &snapshot_json,
    )
    .is_err()
    {
        return failure(Some(request_id), "internal", "Emotion checkpoint could not be committed.");
    }
    runtime.characters = next_characters;
    let outcome_name = match applied {
        EventApplyOutcome::Applied => "applied",
        EventApplyOutcome::Duplicate => "duplicate",
    };
    success(
        Some(request_id),
        json!({ "outcome": outcome_name, "snapshot": snapshot }),
    )
}

fn emotion_snapshot(session: &NativeSession, request_id: &str) -> String {
    let runtime = match session.runtime.lock() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Native character runtime lock is unavailable."),
    };
    let mut current = runtime.characters.clone();
    let (now, _) = match now_unix_seconds() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "System clock is unavailable."),
    };
    let snapshot_json = match current.aggregate_snapshot_json(&session.character_id, now) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Emotion snapshot could not be produced."),
    };
    let snapshot: Value = match serde_json::from_str(&snapshot_json) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Emotion snapshot serialization failed."),
    };
    success(Some(request_id), json!({ "snapshot": snapshot }))
}

fn memory_retrieve(
    session: &NativeSession,
    request_id: &str,
    payload: &Value,
) -> String {
    let query = match payload.get("query").and_then(Value::as_str) {
        Some(value)
            if !value.trim().is_empty()
                && value.chars().count() <= MAX_RETRIEVAL_QUERY_CHARS => value,
        _ => return failure(Some(request_id), "invalid_argument", "Memory query is empty or too long."),
    };
    let limit = match payload.get("limit").and_then(Value::as_u64) {
        Some(value) if (1..=MAX_RETRIEVAL_ITEMS as u64).contains(&value) => value as usize,
        None => MAX_RETRIEVAL_ITEMS,
        _ => return failure(Some(request_id), "invalid_argument", "Memory result limit is outside the supported range."),
    };
    let (_, now) = match now_unix_seconds() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "System clock is unavailable."),
    };
    let runtime = match session.runtime.lock() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Native character runtime lock is unavailable."),
    };
    let facts = match runtime.memory.retrieve(
        &session.character_id,
        query,
        limit,
        now,
        DEFAULT_TERM_DF_CAP,
    ) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Rust memory retrieval failed."),
    };
    let facts: Vec<Value> = facts
        .into_iter()
        .map(|fact| {
            json!({
                "id": fact.id,
                "subject": fact.subject,
                "predicate": fact.predicate,
                "value": fact.value,
                "text": fact.text,
                "category": fact.category,
                "status": fact.status,
                "created_at": fact.created_at,
                "updated_at": fact.updated_at,
                "pinned": fact.pinned,
                "earlier_value": fact.earlier_value,
                "score": fact.score
            })
        })
        .collect();
    success(Some(request_id), json!({ "facts": facts }))
}

fn memory_add_note(
    session: &NativeSession,
    request_id: &str,
    payload: &Value,
) -> String {
    let text = match payload.get("text").and_then(Value::as_str) {
        Some(value) => value.split_whitespace().collect::<Vec<_>>().join(" "),
        None => return failure(Some(request_id), "invalid_argument", "A user-authored note is required."),
    };
    if text.chars().count() < 3 || text.chars().count() > MAX_NOTE_CHARS {
        return failure(Some(request_id), "invalid_argument", "Note text must contain 3 to 200 characters.");
    }
    let (_, now) = match now_unix_seconds() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "System clock is unavailable."),
    };
    let runtime = match session.runtime.lock() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Native character runtime lock is unavailable."),
    };
    let draft = FactDraft {
        subject: "user".to_owned(),
        predicate: "note".to_owned(),
        value: text.clone(),
        text: format!("User-authored note: {text}"),
        category: "permanent".to_owned(),
        status: "active".to_owned(),
        tier: "active".to_owned(),
        source_kind: "manual".to_owned(),
        valid_from: now,
        valid_to: None,
        supersedes: Vec::new(),
        origin_key: Some(format!("android-note:{request_id}")),
    };
    let fact = match runtime.memory.create_fact(&session.character_id, &draft, now) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "invalid_argument", "Rust memory rejected the note."),
    };
    success(
        Some(request_id),
        json!({
            "id": fact.id.to_string(),
            "character_id": fact.character_id,
            "text": fact.text,
            "created_at": fact.created_at,
            "updated_at": fact.updated_at,
            "status": fact.status
        }),
    )
}

fn invoke(handle: jlong, request_json: String) -> String {
    if request_json.len() > MAX_REQUEST_BYTES {
        return failure(None, "invalid_argument", "Native request exceeds the input limit.");
    }
    let request: Value = match serde_json::from_str(&request_json) {
        Ok(value) => value,
        Err(_) => return failure(None, "invalid_argument", "Malformed native request JSON."),
    };
    let object = match request.as_object() {
        Some(value) if (3..=4).contains(&value.len()) => value,
        _ => return failure(None, "invalid_argument", "Native request fields are invalid."),
    };
    if object.keys().any(|key| {
        !matches!(key.as_str(), "contract_version" | "request_id" | "operation" | "payload")
    }) || !object.contains_key("contract_version")
        || !object.contains_key("request_id")
        || !object.contains_key("operation")
    {
        return failure(None, "invalid_argument", "Native request fields are incomplete or unknown.");
    }
    let version = match object.get("contract_version").and_then(Value::as_u64) {
        Some(value) => value,
        None => return failure(None, "invalid_argument", "Missing native contract version."),
    };
    let request_id = match object.get("request_id").and_then(Value::as_str) {
        Some(value) if valid_request_id(value) => value,
        _ => return failure(None, "invalid_argument", "Invalid native request identifier."),
    };
    if version != ABI_VERSION as u64 {
        return failure(Some(request_id), "abi_mismatch", "Unsupported native contract version.");
    }
    let operation = match object.get("operation").and_then(Value::as_str) {
        Some(value) => value,
        None => return failure(Some(request_id), "invalid_argument", "Missing native operation."),
    };
    let session = match get_session(handle) {
        Ok(value) => value,
        Err("not_found") => return failure(Some(request_id), "not_found", "Native session was not found."),
        Err(_) => return failure(Some(request_id), "internal", "Native session registry is unavailable."),
    };
    if session.cancelled.load(Ordering::Acquire) {
        return failure(Some(request_id), "cancelled", "Native session has been cancelled.");
    }
    let _operation = match session.operation_lock.lock() {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "internal", "Native session lock is unavailable."),
    };
    if session.cancelled.load(Ordering::Acquire) {
        return failure(Some(request_id), "cancelled", "Native session has been cancelled.");
    }
    if operation == "health_check" {
        return success(
            Some(request_id),
            json!({
                "character_id": session.character_id.as_str(),
                "state": "ready",
                "memory": "ready",
                "emotion": "ready"
            }),
        );
    }
    let payload = match request_payload(object) {
        Ok(value) => value,
        Err(_) => return failure(Some(request_id), "invalid_argument", "Operation payload must be a JSON object."),
    };
    match operation {
        "emotion_snapshot" => emotion_snapshot(&session, request_id),
        "emotion_apply_event" => emotion_apply_event(&session, request_id, payload),
        "memory_retrieve" => memory_retrieve(&session, request_id, payload),
        "memory_add_note" => memory_add_note(&session, request_id, payload),
        "voice_resolve_prosody" => voice_resolve_prosody(request_id, payload.clone()),
        _ => failure(Some(request_id), "invalid_argument", "Unsupported native operation."),
    }
}

fn voice_resolve_prosody(request_id: &str, payload: Value) -> String {
    let object = match payload.as_object() {
        Some(value) => value,
        None => return failure(Some(request_id), "invalid_argument", "Voice prosody payload must be an object."),
    };
    if object.keys().any(|key| !matches!(key.as_str(), "emotions" | "intensity")) {
        return failure(Some(request_id), "invalid_argument", "Voice prosody payload contains unknown fields.");
    }
    let emotions = match object.get("emotions").and_then(Value::as_array) {
        Some(value) if value.len() <= 2 => value,
        _ => return failure(Some(request_id), "invalid_argument", "At most two emotion labels are supported."),
    };
    let mut emotion_names = Vec::with_capacity(emotions.len());
    for emotion in emotions {
        match emotion.as_str() {
            Some(value) if !value.trim().is_empty() && value.chars().count() <= 32 => {
                emotion_names.push(value.to_owned());
            }
            _ => return failure(Some(request_id), "invalid_argument", "Invalid voice emotion label."),
        }
    }
    let intensity = match object.get("intensity") {
        None | Some(Value::Null) => None,
        Some(value) => match value.as_f64() {
            Some(number) if number.is_finite() && (number as f32).is_finite() => Some(number as f32),
            _ => return failure(Some(request_id), "invalid_argument", "Invalid voice intensity."),
        },
    };
    let emotion_refs: Vec<&str> = emotion_names.iter().map(String::as_str).collect();
    let profile = kira_voice_text::resolve_prosody(&emotion_refs, intensity);
    success(
        Some(request_id),
        json!({
            "length_scale": profile.length_scale,
            "noise_scale": profile.noise_scale,
            "noise_w": profile.noise_w,
            "gain_db": profile.gain_db,
            "pitch_semitones": profile.pitch_semitones,
            "pause_comma_ms": profile.pause_comma_ms,
            "pause_sentence_ms": profile.pause_sentence_ms,
            "emotion_ids": profile.emotion_ids,
            "intensity": profile.intensity
        }),
    )
}

fn normalize_tts_text(text: String) -> String {
    let cleaned = kira_voice_text::clean_for_speech(&text);
    kira_voice_text::normalize_persian_tts_text(&cleaned)
}

fn normalize_tts_response(text: String) -> String {
    if text.chars().count() > MAX_TTS_CHARS {
        return failure(None, "invalid_argument", "Speech text exceeds the input limit.");
    }
    success(None, json!({ "text": normalize_tts_text(text) }))
}

fn cancel_session(handle: jlong) -> String {
    let session = match get_session(handle) {
        Ok(value) => value,
        Err("not_found") => return failure(None, "not_found", "Native session was not found."),
        Err(_) => return failure(None, "internal", "Native session registry is unavailable."),
    };
    session.cancelled.store(true, Ordering::Release);
    success(None, json!({ "cancelled": true }))
}

fn destroy_session(handle: jlong) -> String {
    if handle <= 0 {
        return failure(None, "not_found", "Native session was not found.");
    }
    let removed = {
        let mut guard = match sessions().lock() {
            Ok(value) => value,
            Err(_) => return failure(None, "internal", "Native session registry is unavailable."),
        };
        guard.remove(&(handle as u64))
    };
    match removed {
        Some(session) => {
            session.cancelled.store(true, Ordering::Release);
            success(None, json!({ "destroyed": true }))
        }
        None => failure(None, "not_found", "Native session was not found."),
    }
}

fn safe_jni_response<'local, F>(env: &mut JNIEnv<'local>, operation: F) -> jstring
where
    F: FnOnce(&mut JNIEnv<'local>) -> String,
{
    let result = match catch_unwind(AssertUnwindSafe(|| operation(env))) {
        Ok(value) => value,
        Err(_) => failure(None, "internal", "Native Rust bridge panicked."),
    };
    write_java_string(env, result)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeAbiVersion(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
) -> jint {
    ABI_VERSION
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeCreateSession<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    character_id: JString<'local>,
    data_directory: JString<'local>,
) -> jstring {
    safe_jni_response(&mut env, |env| {
        let character_id = match read_java_string(env, &character_id, 80, 80) {
            Ok(value) => value,
            Err(_) => return failure(None, "invalid_argument", "Character identifier is not valid UTF-8."),
        };
        let data_directory = match read_java_string(env, &data_directory, 4096, 4096) {
            Ok(value) => value,
            Err(_) => return failure(None, "invalid_argument", "Native data directory is not valid UTF-8."),
        };
        create_session(character_id, data_directory)
    })
}

#[no_mangle]
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeInvoke<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    handle: jlong,
    request_json: JString<'local>,
) -> jstring {
    safe_jni_response(&mut env, |env| match read_java_string(env, &request_json, MAX_REQUEST_BYTES, MAX_REQUEST_BYTES) {
        Ok(value) => invoke(handle, value),
        Err(_) => failure(None, "invalid_argument", "Native request is not valid UTF-8."),
    })
}

#[no_mangle]
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeNormalizeTtsText<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    text: JString<'local>,
) -> jstring {
    safe_jni_response(&mut env, |env| match read_java_string(env, &text, MAX_TTS_CHARS, MAX_TTS_BYTES) {
        Ok(value) => normalize_tts_response(value),
        Err(_) => failure(None, "invalid_argument", "Speech text is not valid UTF-8."),
    })
}

#[no_mangle]
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeValidateAudio(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    handle: jlong,
    sample_rate: jint,
    samples: JFloatArray<'_>,
) -> jstring {
    safe_jni_response(&mut env, |env| {
        let length = match env.get_array_length(&samples) {
            Ok(value) => value,
            Err(_) => return failure(None, "invalid_argument", "Audio sample array is unavailable."),
        };
        if length <= 0 || length as usize > crate::MAX_UTTERANCE_SAMPLES {
            return failure(None, "invalid_argument", "Audio sample count is outside the supported bound.");
        }
        let mut values = vec![0.0_f32; length as usize];
        if env.get_float_array_region(&samples, 0, &mut values).is_err() {
            return failure(None, "invalid_argument", "Audio samples could not be read safely.");
        }
        let session = match get_session(handle) {
            Ok(value) => value,
            Err("not_found") => return failure(None, "not_found", "Native session was not found."),
            Err(_) => return failure(None, "internal", "Native session registry is unavailable."),
        };
        if session.cancelled.load(Ordering::Acquire) {
            return failure(None, "cancelled", "Native session has been cancelled.");
        }
        let _operation = match session.operation_lock.lock() {
            Ok(value) => value,
            Err(_) => return failure(None, "internal", "Native session lock is unavailable."),
        };
        if session.cancelled.load(Ordering::Acquire) {
            return failure(None, "cancelled", "Native session has been cancelled.");
        }
        if crate::validate_audio(sample_rate.max(0) as u32, &values).is_err() {
            return failure(None, "invalid_argument", "Audio does not satisfy the Shenava PCM contract.");
        }
        success(
            None,
            json!({
                "sample_rate": crate::SHENAVA_SAMPLE_RATE,
                "sample_count": values.len(),
                "duration_ms": (values.len() as u64 * 1000) / crate::SHENAVA_SAMPLE_RATE as u64
            }),
        )
    })
}

#[no_mangle]
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeCancelSession(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    handle: jlong,
) -> jstring {
    safe_jni_response(&mut env, |_env| cancel_session(handle))
}

#[no_mangle]
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeDestroySession(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    handle: jlong,
) -> jstring {
    safe_jni_response(&mut env, |_env| destroy_session(handle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response_value(raw: &str) -> Value {
        serde_json::from_str(raw).expect("response must be valid JSON")
    }

    fn test_directory() -> String {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("test clock is available")
            .as_nanos();
        std::env::temp_dir()
            .join(format!("kira-android-native-{nonce}"))
            .to_string_lossy()
            .to_string()
    }

    fn health_request(version: u64) -> String {
        json!({
            "contract_version": version,
            "request_id": "test-request-1",
            "operation": "health_check"
        })
        .to_string()
    }

    fn native_request(request_id: &str, operation: &str, payload: Value) -> String {
        json!({
            "contract_version": ABI_VERSION,
            "request_id": request_id,
            "operation": operation,
            "payload": payload
        })
        .to_string()
    }

    fn create_test_session(character_id: &str, directory: &str) -> i64 {
        let created = response_value(&create_session(character_id.to_owned(), directory.to_owned()));
        assert_eq!(created["code"], "ok");
        created["payload"]["handle"]
            .as_i64()
            .expect("handle must be signed JNI range")
    }

    #[test]
    fn session_lifecycle_is_character_scoped_and_cancellable() {
        let directory = test_directory();
        let handle = create_test_session("kira", &directory);
        let ready = response_value(&invoke(handle, health_request(ABI_VERSION as u64)));
        assert_eq!(ready["code"], "ok");
        assert_eq!(ready["payload"]["character_id"], "kira");
        assert_eq!(ready["payload"]["memory"], "ready");
        let cancelled = response_value(&cancel_session(handle));
        assert_eq!(cancelled["code"], "ok");
        let after_cancel = response_value(&invoke(handle, health_request(ABI_VERSION as u64)));
        assert_eq!(after_cancel["code"], "cancelled");
        assert_eq!(response_value(&destroy_session(handle))["code"], "ok");
        let after_destroy = response_value(&invoke(handle, health_request(ABI_VERSION as u64)));
        assert_eq!(after_destroy["code"], "not_found");
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn request_contract_and_character_ids_fail_closed() {
        let directory = test_directory();
        let handle = create_test_session("kira", &directory);
        let mismatch = response_value(&invoke(handle, health_request(ABI_VERSION as u64 + 1)));
        assert_eq!(mismatch["code"], "abi_mismatch");

        let invalid_character =
            response_value(&create_session("kira/other".to_owned(), test_directory()));
        assert_eq!(invalid_character["code"], "invalid_argument");
        let unknown_operation = response_value(&invoke(
            handle,
            native_request("test-request-2", "run_harness", json!({})),
        ));
        assert_eq!(unknown_operation["code"], "invalid_argument");
        let _ = destroy_session(handle);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn memory_note_is_idempotent_and_retrievable() {
        let directory = test_directory();
        let handle = create_test_session("kira", &directory);
        let payload = json!({ "text": "My preferred language is Persian." });
        let first = response_value(&invoke(
            handle,
            native_request("note-request-1", "memory_add_note", payload.clone()),
        ));
        let second = response_value(&invoke(
            handle,
            native_request("note-request-1", "memory_add_note", payload),
        ));
        assert_eq!(first["code"], "ok");
        assert_eq!(second["code"], "ok");
        assert_eq!(first["payload"]["id"], second["payload"]["id"]);
        let recalled = response_value(&invoke(
            handle,
            native_request(
                "recall-request-1",
                "memory_retrieve",
                json!({ "query": "preferred language Persian", "limit": 6 }),
            ),
        ));
        assert_eq!(recalled["code"], "ok");
        assert_eq!(recalled["payload"]["facts"].as_array().map(Vec::len).unwrap_or(0), 1);
        let _ = destroy_session(handle);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn emotion_events_are_character_scoped_and_persisted() {
        let directory = test_directory();
        let handle = create_test_session("kira", &directory);
        let event = json!({
            "event_id": "emotion-event-1",
            "character_id": "kira",
            "occurred_at": now_unix_seconds().expect("clock").0,
            "confidence": 0.9,
            "provenance": "classifier",
            "payload": { "kind": "user_message", "signals": ["thanks"] }
        });
        let applied = response_value(&invoke(
            handle,
            native_request("emotion-request-1", "emotion_apply_event", json!({ "event": event })),
        ));
        assert_eq!(applied["code"], "ok");
        assert_eq!(applied["payload"]["outcome"], "applied");
        let snapshot = response_value(&invoke(
            handle,
            native_request("emotion-request-2", "emotion_snapshot", json!({})),
        ));
        assert_eq!(snapshot["code"], "ok");
        assert_eq!(snapshot["payload"]["snapshot"]["character_id"], "kira");
        assert_eq!(snapshot["payload"]["snapshot"]["schema_version"], 5);
        let other_character = response_value(&invoke(
            handle,
            native_request(
                "emotion-request-3",
                "emotion_apply_event",
                json!({
                    "event": {
                        "event_id": "wrong-scope",
                        "character_id": "ren",
                        "occurred_at": now_unix_seconds().expect("clock").0,
                        "confidence": 1.0,
                        "provenance": "classifier",
                        "payload": { "kind": "user_message", "signals": [] }
                    }
                }),
            ),
        ));
        assert_eq!(other_character["code"], "invalid_argument");
        let _ = destroy_session(handle);
        let reopened = create_test_session("kira", &directory);
        let restored = response_value(&invoke(
            reopened,
            native_request("emotion-request-4", "emotion_snapshot", json!({})),
        ));
        assert_eq!(restored["code"], "ok");
        assert_eq!(restored["payload"]["snapshot"]["character_id"], "kira");
        let _ = destroy_session(reopened);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn utf8_byte_bounds_do_not_mistake_persian_text_bytes_for_character_count() {
        let persian = "آ".repeat(MAX_TTS_CHARS);
        assert!(text_within_bounds(&persian, MAX_TTS_CHARS, MAX_TTS_BYTES));

        let over_limit = "آ".repeat(MAX_TTS_CHARS + 1);
        assert!(!text_within_bounds(&over_limit, MAX_TTS_CHARS, MAX_TTS_BYTES));

        let emoji = "😀".repeat(MAX_TTS_CHARS);
        assert!(!text_within_bounds(&emoji, MAX_TTS_CHARS, MAX_TTS_BYTES));

        let too_many_bytes = "a".repeat(MAX_TTS_BYTES + 1);
        assert!(!text_within_bounds(&too_many_bytes, MAX_TTS_CHARS + 1, MAX_TTS_BYTES));
    }

    #[test]
    fn tts_normalization_has_bounded_versioned_response() {
        let raw = normalize_tts_response("سلام <script>alert(1)</script>".to_owned());
        let value = response_value(&raw);
        assert_eq!(value["code"], "ok");
        assert!(value["payload"]["text"].as_str().is_some());
        let oversized = normalize_tts_response("x".repeat(MAX_TTS_CHARS + 1));
        assert_eq!(response_value(&oversized)["code"], "invalid_argument");
    }
}
