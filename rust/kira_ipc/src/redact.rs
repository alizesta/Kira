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


#[cfg(test)]
mod tests {
    use super::{redact, is_secret_key, looks_like_local_path, LOCAL_PATH, REDACTED};
    use serde_json::json;

    #[test]
    fn recursively_redacts_secret_keys_but_preserves_presence_flags() {
        let mut value = json!({
            "api_key": "canary-api-key",
            "Authorization": "Bearer canary-token",
            "nested": [{"refresh_token": "canary-refresh", "password": "canary-password"}],
            "token_present": true,
            "credential_configured": true,
            "ordinary": "visible"
        });
        redact(&mut value);
        assert_eq!(value["api_key"], REDACTED);
        assert_eq!(value["Authorization"], REDACTED);
        assert_eq!(value["nested"][0]["refresh_token"], REDACTED);
        assert_eq!(value["nested"][0]["password"], REDACTED);
        assert_eq!(value["token_present"], true);
        assert_eq!(value["credential_configured"], true);
        assert_eq!(value["ordinary"], "visible");
    }

    #[test]
    fn local_paths_are_redacted_inside_nested_event_values() {
        let mut value = json!({
            "path": "A:\\Users\\Kira\\private.db",
            "nested": ["/home/alize/private.txt"],
            "unc": "\\\\server\\share\\secret"
        });
        redact(&mut value);
        assert_eq!(value["path"], LOCAL_PATH);
        assert_eq!(value["nested"][0], LOCAL_PATH);
        assert_eq!(value["unc"], LOCAL_PATH);
    }

    #[test]
    fn secret_key_normalization_handles_casing_and_separators() {
        assert!(is_secret_key("api-key"));
        assert!(is_secret_key("OPENAI_API_KEY"));
        assert!(is_secret_key("refreshToken"));
        assert!(!is_secret_key("api_key_present"));
        assert!(!is_secret_key("token_masked"));
        assert!(looks_like_local_path("C:\\Users\\someone\\file.txt"));
        assert!(!looks_like_local_path("https://example.com/path"));
    }
}
