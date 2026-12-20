use kira_ipc::dispatch::*;
use kira_ipc::envelope::*;
use kira_ipc::redact::*;
use kira_ipc::schema::*;
use serde_json::{json, Map, Value};

fn reg() -> Registry {
    Registry::load().unwrap()
}

/// Smallest payload that satisfies a command schema.
fn minimal(schema: &Value) -> Value {
    let ty = schema
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("object");
    if let Some(c) = schema.get("const") {
        return c.clone();
    }
    if let Some(e) = schema.get("enum").and_then(Value::as_array) {
        return e[0].clone();
    }
    match ty {
        "object" => {
            let props = schema.get("properties").and_then(Value::as_object);
            let mut m = Map::new();
            for r in schema
                .get("required")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if let Some(p) = props.and_then(|p| p.get(r)) {
                    m.insert(r.into(), minimal(p));
                }
            }
            Value::Object(m)
        }
        "string" => Value::String(
            "x".repeat(
                schema
                    .get("minLength")
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .max(1) as usize,
            ),
        ),
        "integer" => json!(schema.get("minimum").and_then(Value::as_i64).unwrap_or(0)),
        "number" => json!(schema.get("minimum").and_then(Value::as_f64).unwrap_or(0.0)),
        "boolean" => json!(false),
        "array" => {
            let n = schema.get("minItems").and_then(Value::as_u64).unwrap_or(0) as usize;
            let item = schema.get("items").map(minimal).unwrap_or(Value::Null);
            Value::Array(vec![item; n])
        }
        _ => Value::Null,
    }
}

#[test]
fn wav_upload_uses_the_extended_but_bounded_envelope_limit() {
    let registry = reg();
    // 10 MiB of WAV data expands to 13,981,016 base64 characters.
    let audio_b64 = "A".repeat(13_981_016);
    let wav = json!({
        "protocol_version": 1,
        "request_id": "wav-upload",
        "command": "voice.transcribe_file",
        "payload": {"filename": "sample.wav", "audio_b64": audio_b64}
    })
    .to_string();
    assert!(wav.len() > MAX_STANDARD_REQUEST_BYTES);
    assert!(wav.len() <= MAX_REQUEST_BYTES);
    assert!(parse_request(&wav, &registry).is_ok());

    let ordinary = json!({
        "protocol_version": 1,
        "request_id": "ordinary",
        "command": "session.list",
        "payload": {"padding": "x".repeat(MAX_STANDARD_REQUEST_BYTES)}
    }).to_string();
    assert!(ordinary.len() > MAX_STANDARD_REQUEST_BYTES);
    assert!(parse_request(&ordinary, &registry).is_err());
}

#[test]
fn contract_is_loaded_from_the_one_schema() {
    let r = reg();
    assert_eq!(r.command_names().count(), 121);
    assert_eq!(r.event_count(), 37);
    assert!(r.has_command("chat.cancel_request") && !r.has_command("shell.run"));
    assert!(r.has_event("request_completed") && !r.has_event("nope"));
}

#[test]
fn every_command_accepts_its_minimal_payload_and_rejects_unknown_fields() {
    let r = reg();
    for name in r.command_names() {
        let schema = r.command_schema(name).unwrap();
        let payload = minimal(schema);
        let obj = payload.as_object().unwrap();
        assert_eq!(r.validate_payload(name, obj), Ok(()), "{name}");
        let mut extra = obj.clone();
        extra.insert("__rogue".into(), json!(1));
        assert!(
            r.validate_payload(name, &extra).is_err(),
            "{name} accepted unknown property"
        );
    }
}

fn req(extra: Value) -> String {
    let mut base = json!({"protocol_version": 1, "request_id": "r1", "command": "chat.list_conversations", "payload": {"character_id": "kira"}});
    if let (Some(b), Some(e)) = (base.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            if v.is_null() {
                b.remove(k);
            } else {
                b.insert(k.clone(), v.clone());
            }
        }
    }
    base.to_string()
}

fn code(v: &Value) -> &str {
    v["error"]["code"].as_str().unwrap_or("")
}

#[test]
fn envelope_is_strict() {
    let mut d = Dispatcher::new(reg());
    d.register(
        "chat.list_conversations",
        Box::new(|_| Ok(json!({"items": []}))),
    )
    .unwrap();
    let ok = d.dispatch_value(&req(json!({})));
    assert_eq!(
        (ok["ok"].clone(), ok["request_id"].clone()),
        (json!(true), json!("r1"))
    );
    for bad in [
        json!({"protocol_version": 2}),
        json!({"protocol_version": true}),
        json!({"protocol_version": "1"}),
        json!({"protocol_version": 1.0}),
        json!({"protocol_version": null}),
        json!({"extra": 1}),
        json!({"command": "nope.cmd"}),
        json!({"command": 5}),
        json!({"payload": []}),
        json!({"payload": null}),
        json!({"request_id": ""}),
    ] {
        let r = d.dispatch_value(&req(bad.clone()));
        assert_eq!(
            (r["ok"].clone(), code(&r)),
            (json!(false), "invalid_request"),
            "{bad}"
        );
    }
    let r = d.dispatch_value("not json");
    assert_eq!(
        (code(&r), r["request_id"].clone()),
        ("invalid_request", json!(""))
    );
    let long = req(json!({"request_id": "x".repeat(257)}));
    assert_eq!(code(&d.dispatch_value(&long)), "invalid_request");
}

#[test]
fn dispatch_metadata_reuses_the_validated_command_without_changing_responses() {
    let mut d = Dispatcher::new(reg());
    d.register(
        "chat.list_conversations",
        Box::new(|_| Ok(json!({"items": []}))),
    )
    .unwrap();

    let valid = req(json!({}));
    let expected = d.dispatch_value(&valid);
    let (actual, command) = d.dispatch_value_with_command(&valid);
    assert_eq!(actual, expected);
    assert_eq!(command.as_deref(), Some("chat.list_conversations"));

    let invalid_payload = req(json!({"payload": {}}));
    let (response, command) = d.dispatch_value_with_command(&invalid_payload);
    assert_eq!(code(&response), "invalid_argument");
    assert_eq!(command.as_deref(), Some("chat.list_conversations"));

    let unknown = req(json!({"command": "missing.command"}));
    let (response, command) = d.dispatch_value_with_command(&unknown);
    assert_eq!(code(&response), "invalid_request");
    assert_eq!(command, None);

    let (response, command) = d.dispatch_value_with_command("not json");
    assert_eq!(code(&response), "invalid_request");
    assert_eq!(command, None);
}

#[test]
fn dispatch_metadata_is_preserved_for_panics_and_closed_dispatchers() {
    let mut d = Dispatcher::new(reg());
    d.register(
        "session.list",
        Box::new(|_| -> Result<Value, IpcError> { panic!("private test panic") }),
    )
    .unwrap();

    let raw = req(json!({"command": "session.list", "payload": {}}));
    let (response, command) = d.dispatch_value_with_command(&raw);
    assert_eq!(code(&response), "internal_error");
    assert_eq!(command.as_deref(), Some("session.list"));

    d.close();
    let (response, command) = d.dispatch_value_with_command(&raw);
    assert_eq!(code(&response), "bridge_closed");
    assert_eq!(command.as_deref(), Some("session.list"));
}

#[test]
fn scope_disagreement_is_rejected() {
    let mut d = Dispatcher::new(reg());
    d.register("chat.list_conversations", Box::new(|_| Ok(json!({}))))
        .unwrap();
    assert_eq!(
        code(&d.dispatch_value(&req(json!({"character_id": "ren"})))),
        "invalid_request"
    );
    assert_eq!(
        d.dispatch_value(&req(json!({"character_id": "kira"})))["ok"],
        json!(true)
    );
}

#[test]
fn payload_bounds_and_missing_handler_codes() {
    let mut d = Dispatcher::new(reg());
    let r = d.dispatch_value(&req(json!({})));
    assert_eq!(code(&r), "feature_unavailable");
    let r = d.dispatch_value(&req(json!({"payload": {}})));
    assert_eq!(code(&r), "invalid_argument");
    let r = d.dispatch_value(&req(
        json!({"payload": {"character_id": "kira", "statuses": ["bogus"]}}),
    ));
    assert_eq!(code(&r), "invalid_argument");
    assert!(
        !r.to_string().contains("bogus"),
        "offending value must not be echoed"
    );
    assert!(d
        .register("shell.run", Box::new(|_| Ok(json!({}))))
        .is_err());
    d.register("chat.list_conversations", Box::new(|_| Ok(json!({}))))
        .unwrap();
    assert!(d
        .register("chat.list_conversations", Box::new(|_| Ok(json!({}))))
        .is_err());
    assert!(d.unimplemented().len() == 120);
}

#[test]
fn handler_errors_panics_and_shutdown_are_typed_and_safe() {
    let mut d = Dispatcher::new(reg());
    d.register(
        "chat.list_conversations",
        Box::new(|_| Err(IpcError::new("invalid_argument", "bad", true))),
    )
    .unwrap();
    d.register(
        "session.list",
        Box::new(|_| -> Result<Value, IpcError> { panic!("secret path /home/x") }),
    )
    .unwrap();
    assert_eq!(code(&d.dispatch_value(&req(json!({})))), "invalid_argument");
    let p = req(json!({"command": "session.list", "payload": {}}));
    let r = d.dispatch_value(&p);
    assert_eq!(code(&r), "internal_error");
    assert!(!r.to_string().contains("/home/x"));
    d.close();
    assert_eq!(code(&d.dispatch_value(&req(json!({})))), "bridge_closed");
}

#[test]
fn responses_are_redacted_before_they_leave() {
    let mut d = Dispatcher::new(reg());
    d.register(
        "chat.list_conversations",
        Box::new(|_| Ok(json!({"api_key": "sk-123", "nested": {"Access-Token": "t", "path": "C:\\Users\\a\\x.txt", "key_present": true}, "list": ["/home/u/f", "fine"], "authorization": "Bearer z"}))),
    )
    .unwrap();
    let s = d.dispatch(&req(json!({})));
    assert!(
        !s.contains("sk-123")
            && !s.contains("Bearer z")
            && !s.contains("Users")
            && !s.contains("/home/u")
    );
    let v: Value = serde_json::from_str(&s).unwrap();
    assert_eq!(v["payload"]["nested"]["path"], json!(LOCAL_PATH));
    assert_eq!(v["payload"]["nested"]["key_present"], json!(true));
    assert_eq!(v["payload"]["list"][1], json!("fine"));
}

#[test]
fn secret_key_detection() {
    for k in [
        "api_key",
        "apiKey",
        "API-KEY",
        "access_token",
        "refreshToken",
        "password",
        "client_secret",
        "private_key",
        "Authorization",
        "credentials",
    ] {
        assert!(is_secret_key(k), "{k}");
    }
    for k in ["token_count", "key_present", "name", "keys"] {
        assert!(!is_secret_key(k), "{k}");
    }
}

#[test]
fn events_are_registered_and_scoped() {
    let r = reg();
    let sc = |c: Option<&str>, s: Option<&str>| Scope {
        character_id: c.map(String::from),
        session_id: s.map(String::from),
    };
    let e = event_envelope(
        &r,
        "e1",
        "request_completed",
        "2026-12-09T00:00:00Z",
        &sc(Some("kira"), Some("s1")),
        json!({}),
    )
    .unwrap();
    assert_eq!(
        (e["character_id"].clone(), e["session_id"].clone()),
        (json!("kira"), json!("s1"))
    );
    assert!(event_envelope(&r, "e2", "made_up", "t", &Scope::default(), json!({})).is_err());
    let ev = sc(Some("kira"), Some("s1"));
    assert!(scope_allows(&sc(Some("kira"), None), &ev));
    assert!(scope_allows(&Scope::default(), &ev));
    assert!(!scope_allows(&sc(Some("ren"), None), &ev));
    assert!(!scope_allows(&sc(None, Some("s2")), &ev));
    // an unscoped event never reaches a scoped subscriber
    assert!(!scope_allows(&sc(Some("kira"), None), &Scope::default()));
}
