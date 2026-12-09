//! Recursive redaction applied before serialization/fan-out: credential-like keys and raw
//! local paths never leave the Core.
use serde_json::Value;

const SECRET_SUFFIXES: [&str; 11] = [
    "apikey",
    "authorization",
    "accesstoken",
    "refreshtoken",
    "password",
    "passwd",
    "secret",
    "credential",
    "credentials",
    "privatekey",
    "token",
];
pub const REDACTED: &str = "[REDACTED]";
pub const LOCAL_PATH: &str = "[LOCAL_PATH]";

fn norm_key(k: &str) -> String {
    k.chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

pub fn is_secret_key(k: &str) -> bool {
    let n = norm_key(k);
    // `*_present` / `*_set` style flags describe presence, not the value.
    if n.ends_with("present") || n.ends_with("masked") || n.ends_with("configured") {
        return false;
    }
    SECRET_SUFFIXES.iter().any(|s| n.ends_with(s))
}

pub fn looks_like_local_path(s: &str) -> bool {
    let b = s.as_bytes();
    let win_drive = b.len() > 2
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    let unc = s.starts_with("\\\\");
    let unix = s.starts_with("/home/")
        || s.starts_with("/Users/")
        || s.starts_with("/root/")
        || s.starts_with("/var/")
        || s.starts_with("/tmp/")
        || s.starts_with("/etc/");
    (win_drive || unc || unix) && !s.contains('\n') && s.len() < 1024
}

pub fn redact(v: &mut Value) {
    match v {
        Value::Object(m) => {
            for (k, val) in m.iter_mut() {
                if is_secret_key(k) && !val.is_null() && !val.is_boolean() {
                    *val = Value::String(REDACTED.into());
                } else {
                    redact(val);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(redact),
        Value::String(s) if looks_like_local_path(s) => *s = LOCAL_PATH.into(),
        _ => {}
    }
}
