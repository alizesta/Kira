use jni::objects::{JClass, JString};
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;
use kira_core::CharacterId;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const ABI_VERSION: jint = 1;
const MAX_REQUEST_JSON_BYTES: usize = 8 * 1024;
const MAX_ACTIVE_SESSIONS: usize = 16;
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);
static SESSIONS: OnceLock<Mutex<HashMap<u64, Arc<NativeSession>>>> = OnceLock::new();

struct NativeSession {
    character_id: CharacterId,
    cancelled: AtomicBool,
    operation_lock: Mutex<()>,
}

fn sessions() -> &'static Mutex<HashMap<u64, Arc<NativeSession>>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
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
    max_chars: usize,
) -> Result<String, ()> {
    let length = env.get_string_length(value).map_err(|_| ())?;
    if length < 0 || length as usize > max_chars {
        return Err(());
    }
    let text: String = env.get_string(value).map_err(|_| ())?.into();
    if text.len() > max_chars {
        return Err(());
    }
    Ok(text)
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

fn create_session(character_id: String) -> String {
    let character_id = match CharacterId::new(character_id) {
        Ok(value) => value,
        Err(_) => return failure(None, "invalid_argument", "Invalid character identifier."),
    };
    let mut guard = match sessions().lock() {
        Ok(value) => value,
        Err(_) => return failure(None, "internal", "Native session registry is unavailable."),
    };
    if guard.len() >= MAX_ACTIVE_SESSIONS {
        return failure(None, "resource_exhausted", "Too many native sessions are active.");
    }
    let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
    if handle == 0 || handle > i64::MAX as u64 {
        return failure(None, "internal", "Native session handle space is exhausted.");
    }
    let session = Arc::new(NativeSession {
        character_id: character_id.clone(),
        cancelled: AtomicBool::new(false),
        operation_lock: Mutex::new(()),
    });
    guard.insert(handle, session);
    success(
        None,
        json!({
            "handle": handle,
            "character_id": character_id.as_str()
        }),
    )
}

fn invoke(handle: jlong, request_json: String) -> String {
    if request_json.len() > MAX_REQUEST_JSON_BYTES {
        return failure(None, "invalid_argument", "Native request exceeds the configured byte limit.");
    }
    let request: Value = match serde_json::from_str(&request_json) {
        Ok(value) => value,
        Err(_) => return failure(None, "invalid_argument", "Malformed native request JSON."),
    };
    let object = match request.as_object() {
        Some(value) if value.len() == 3 => value,
        _ => return failure(None, "invalid_argument", "Native request fields are invalid."),
    };
    if !object.contains_key("contract_version")
        || !object.contains_key("request_id")
        || !object.contains_key("operation")
    {
        return failure(None, "invalid_argument", "Native request fields are incomplete.");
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
    if operation != "health_check" {
        return failure(Some(request_id), "invalid_argument", "Unsupported native operation.");
    }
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
    if session.cancelled.load(Ordering::Acquire) {
        return failure(Some(request_id), "cancelled", "Native session has been cancelled.");
    }
    success(
        Some(request_id),
        json!({
            "character_id": session.character_id.as_str(),
            "state": "ready"
        }),
    )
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
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeCreateSession(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    character_id: JString<'_>,
) -> jstring {
    safe_jni_response(&mut env, |env| match read_java_string(env, &character_id, 80) {
        Ok(value) => create_session(value),
        Err(_) => failure(None, "invalid_argument", "Character identifier is not valid UTF-8."),
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ai_kira_mobile_platform_rust_RustEngineBridge_nativeInvoke(
    mut env: JNIEnv<'_>,
    _class: JClass<'_>,
    handle: jlong,
    request_json: JString<'_>,
) -> jstring {
    safe_jni_response(&mut env, |env| match read_java_string(env, &request_json, MAX_REQUEST_JSON_BYTES) {
        Ok(value) => invoke(handle, value),
        Err(_) => failure(None, "invalid_argument", "Native request is not valid UTF-8."),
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

    fn health_request(version: u64) -> String {
        json!({
            "contract_version": version,
            "request_id": "test-request-1",
            "operation": "health_check"
        })
        .to_string()
    }

    #[test]
    fn session_lifecycle_is_character_scoped_and_cancellable() {
        let created = response_value(&create_session("kira".to_owned()));
        assert_eq!(created["code"], "ok");
        assert_eq!(created["payload"]["character_id"], "kira");
        let handle = created["payload"]["handle"].as_i64().expect("handle must be signed JNI range");

        let ready = response_value(&invoke(handle, health_request(ABI_VERSION as u64)));
        assert_eq!(ready["code"], "ok");
        assert_eq!(ready["payload"]["character_id"], "kira");

        let cancelled = response_value(&cancel_session(handle));
        assert_eq!(cancelled["code"], "ok");
        let after_cancel = response_value(&invoke(handle, health_request(ABI_VERSION as u64)));
        assert_eq!(after_cancel["code"], "cancelled");

        let destroyed = response_value(&destroy_session(handle));
        assert_eq!(destroyed["code"], "ok");
        let after_destroy = response_value(&invoke(handle, health_request(ABI_VERSION as u64)));
        assert_eq!(after_destroy["code"], "not_found");
    }

    #[test]
    fn request_contract_and_character_ids_fail_closed() {
        let created = response_value(&create_session("kira".to_owned()));
        let handle = created["payload"]["handle"].as_i64().expect("handle must be signed JNI range");
        let mismatch = response_value(&invoke(handle, health_request(ABI_VERSION as u64 + 1)));
        assert_eq!(mismatch["code"], "abi_mismatch");

        let invalid_character = response_value(&create_session("kira/other".to_owned()));
        assert_eq!(invalid_character["code"], "invalid_argument");
        let unknown_operation = response_value(&invoke(
            handle,
            json!({
                "contract_version": ABI_VERSION,
                "request_id": "test-request-2",
                "operation": "run_harness"
            })
            .to_string(),
        ));
        assert_eq!(unknown_operation["code"], "invalid_argument");
        let _ = destroy_session(handle);
    }
}
