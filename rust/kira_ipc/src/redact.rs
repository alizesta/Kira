//! Recursive redaction applied before serialization/fan-out: credential-like keys and raw
//! local paths never leave the Core.
use serde_json::Value;

const SECRET_SUFFIXES: [&str; 15] = [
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
    "cookie",
    "signature",
    "jwt",
    "bearer",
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
    if SECRET_SUFFIXES.iter().any(|suffix| n.ends_with(suffix)) {
        return true;
    }

    // Presence/status suffixes are safe only when the serialized value is a boolean.
    // Treat malformed non-boolean values as secret-bearing if their base key is sensitive.
    ["present", "masked", "configured", "set"].iter().any(|flag| {
        n.strip_suffix(flag).is_some_and(|base| {
            SECRET_SUFFIXES.iter().any(|suffix| base.ends_with(suffix))
        })
    })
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
            "nested": [{
                "refresh_token": "canary-refresh",
                "password": "canary-password",
                "session_cookie": "canary-cookie",
                "request_signature": "canary-signature",
                "access_jwt": "canary-jwt",
                "bearer": "canary-bearer"
            }],
            "token_present": true,
            "credential_configured": true,
            "ordinary": "visible"
        });
        redact(&mut value);
        assert_eq!(value["api_key"], REDACTED);
        assert_eq!(value["Authorization"], REDACTED);
        assert_eq!(value["nested"][0]["refresh_token"], REDACTED);
        assert_eq!(value["nested"][0]["password"], REDACTED);
        assert_eq!(value["nested"][0]["session_cookie"], REDACTED);
        assert_eq!(value["nested"][0]["request_signature"], REDACTED);
        assert_eq!(value["nested"][0]["access_jwt"], REDACTED);
        assert_eq!(value["nested"][0]["bearer"], REDACTED);
        assert_eq!(value["token_present"], true);
        assert_eq!(value["credential_configured"], true);
        assert_eq!(value["ordinary"], "visible");
    }

    #[test]
    fn malformed_presence_flags_cannot_bypass_secret_redaction() {
        let mut value = json!({
            "api_key_present": "canary-api-key-value",
            "credential_configured": {"raw": "canary-credential-value"},
            "token_masked": ["canary-token-value"],
            "api_key_set": 12345,
            "token_present": true,
            "credential_configured_flag": true,
            "ordinary": "visible"
        });

        redact(&mut value);

        assert_eq!(value["api_key_present"], REDACTED);
        assert_eq!(value["credential_configured"], REDACTED);
        assert_eq!(value["token_masked"], REDACTED);
        assert_eq!(value["api_key_set"], REDACTED);
        assert_eq!(value["token_present"], true);
        assert_eq!(value["credential_configured_flag"], true);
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
        assert!(is_secret_key("api_key_present"));
        assert!(is_secret_key("token_masked"));
        assert!(is_secret_key("credential_configured"));
        assert!(is_secret_key("api_key_set"));
        assert!(is_secret_key("OPENAI​_API​_KEY"));
        assert!(!is_secret_key("theme_configured"));
        assert!(looks_like_local_path("C:\\Users\\someone\\file.txt"));
        assert!(!looks_like_local_path("https://example.com/path"));
    }
}
