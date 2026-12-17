#!/usr/bin/env python3
"""SELF-05. From repo root: python3 scripts/apply_self05.py
Then: (cd ui && npm run contracts:generate); cd rust && cargo test -p kira-host --test memory introspection
Delete this script in the same commit."""
import json
from pathlib import Path


def insert(path, anchor, new):
    p = Path(path)
    s = p.read_text(encoding="utf-8")
    assert s.count(anchor) == 1, (path, anchor)
    p.write_text(s.replace(anchor, new + anchor), encoding="utf-8", newline="\n")


HANDLERS = '''    let hh = h.clone();
    d.register(
        "introspection.self_model",
        Box::new(move |r| {
            let v = hh.view(&who(r)?).map_err(fail)?;
            Ok(json!({
                "character_id": v.character_id.as_str(),
                "verified_capabilities": v.verified_capabilities,
                "inferred_capabilities": v.inferred_capabilities,
                "unknown_capabilities": v.unknown_capabilities,
                "limits": v.limits,
                "active_reflection": v.active_reflection,
            }))
        }),
    )?;
    // Explicit user action only; model output must never be routed here.
    let hh = h.clone();
    d.register(
        "introspection.user_confirmed_capability",
        Box::new(move |r| {
            let out = hh
                .record_user_confirmed_capability(
                    &who(r)?,
                    text(r, "capability"),
                    &r.request_id,
                    r.payload.get("confidence").and_then(Value::as_f64).unwrap_or(1.0),
                    r.payload.get("limit").and_then(Value::as_str),
                    r.payload.get("correction").and_then(Value::as_bool).unwrap_or(false),
                )
                .map_err(fail)?;
            serde_json::from_str(&out).map_err(|_| {
                IpcError::new("internal_error", "invalid introspection result", false)
            })
        }),
    )?;
'''


def entry(name, props, required):
    body = json.dumps({"type": "object", "properties": props, "required": required,
                       "additionalProperties": False}, indent=2).replace("\n", "\n    ")
    return f'"{name}": {body},\n    '


CID = {"type": "string", "minLength": 1, "maxLength": 128}
SCHEMA = entry("introspection.self_model", {"character_id": CID}, ["character_id"]) + entry(
    "introspection.user_confirmed_capability",
    {"character_id": CID, "capability": CID,
     "confidence": {"type": "number", "minimum": 0, "maximum": 1},
     "limit": {"type": "string", "maxLength": 500},
     "correction": {"type": "boolean"}},
    ["character_id", "capability"])

TEST = '''
#[test]
fn introspection_confirm_capability_is_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let w = call(
        &host,
        "introspection.user_confirmed_capability",
        json!({"character_id":"kira","capability":"singing"}),
    );
    assert_eq!(w["ok"], true, "{w}");
    let k = call(&host, "introspection.self_model", json!({"character_id":"kira"}));
    assert!(k["payload"]["verified_capabilities"].to_string().contains("singing"), "{k}");
    let r = call(&host, "introspection.self_model", json!({"character_id":"ren"}));
    assert!(!r["payload"]["verified_capabilities"].to_string().contains("singing"), "{r}");
    host.close();
    rt.shutdown();
}
'''

insert("rust/kira_host/src/emotion.rs", '    d.register(\n        "emotion.activate_character",', HANDLERS)
insert("kira/ui_bridge/ui-bridge-v1.schema.json", '"emotion.current": {', SCHEMA)
test = Path("rust/kira_host/tests/memory.rs")
test.write_text(test.read_text(encoding="utf-8") + TEST, encoding="utf-8", newline="\n")
print("SELF-05 applied")
