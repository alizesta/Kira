//! Central structured secret redaction shared by the capability broker, diagnostics,
//! journal and other external-output boundaries (BUG-068).
//!
//! The redactor is deliberately conservative: a value attached to a sensitive key is
//! removed in full (quoted, escaped, multiline or structured), and known credential
//! shapes (Bearer/Basic tokens, JWTs, PEM blocks, provider keys, URLs with userinfo)
//! are masked wherever they appear. Ordinary English/Persian prose is preserved.
use serde_json::Value;

pub const REDACTED: &str = "[REDACTED]";

const SENSITIVE_MARKERS: [&str; 23] = [
    "api_key",
    "apikey",
    "token",
    "secret",
    "password",
    "passwd",
    "passphrase",
    "authorization",
    "credential",
    "cookie",
    "private_key",
    "privatekey",
    "auth_key",
    "authkey",
    "signing_key",
    "signingkey",
    "encryption_key",
    "encryptionkey",
    "master_key",
    "masterkey",
    "access_key",
    "accesskey",
    "jwt",
];

const TOKEN_PREFIXES: [&str; 18] = [
    "sk-",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxr-",
    "xoxs-",
    "hf_",
    "akia",
    "asia",
    "npm_",
    "pypi-",
    "tvly-",
];

/// Normalize a key name (camelCase, kebab-case, spaces) into snake_case lowercase.
fn normalize_key(key: &str) -> String {
    let characters: Vec<char> = key.trim().chars().collect();
    let mut camel = String::with_capacity(key.len() + 8);
    for (index, character) in characters.iter().copied().enumerate() {
        if character.is_ascii_uppercase() && index > 0 {
            let previous = characters[index - 1];
            let next = characters.get(index + 1).copied();
            if previous.is_ascii_lowercase()
                || previous.is_ascii_digit()
                || (previous.is_ascii_uppercase()
                    && next.is_some_and(|value| value.is_ascii_lowercase()))
            {
                camel.push('_');
            }
        }
        camel.push(character.to_ascii_lowercase());
    }
    camel
        .chars()
        .map(|character| if character == '-' || character == ' ' { '_' } else { character })
        .collect()
}

pub fn is_sensitive_key(key: &str) -> bool {
    if key.trim().is_empty() {
        return false;
    }
    let normalized = normalize_key(key);
    SENSITIVE_MARKERS.iter().any(|marker| normalized.contains(marker))
        || normalized == "key"
        || normalized.ends_with("_key")
}

/// Parse a whole-JSON document candidate; returns `None` for ordinary text.
fn parse_json_document(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return None;
    }
    serde_json::from_str::<Value>(trimmed).ok()
}

/// Recursively redact a structured JSON value in place.
pub fn redact_json(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if is_sensitive_key(key) && !item.is_null() && !item.is_boolean() {
                    *item = Value::String(REDACTED.to_owned());
                } else {
                    redact_json(item);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_json(item);
            }
        }
        Value::String(text) => {
            *text = redact_plain(text);
        }
        _ => {}
    }
}

/// Redact secrets from arbitrary text or a JSON document.
pub fn redact_text(text: &str) -> String {
    if let Some(mut value) = parse_json_document(text) {
        redact_json(&mut value);
        if let Ok(encoded) = serde_json::to_string(&value) {
            return encoded;
        }
    }
    redact_plain(text)
}

fn starts_with_ci(text: &str, index: usize, needle: &str) -> bool {
    let bytes = text.as_bytes();
    let needle = needle.as_bytes();
    if index + needle.len() > bytes.len() {
        return false;
    }
    bytes[index..index + needle.len()]
        .iter()
        .zip(needle)
        .all(|(left, right)| left.eq_ignore_ascii_case(right))
}

fn is_word_boundary(bytes: &[u8], index: usize) -> bool {
    index == 0
        || !(bytes[index - 1].is_ascii_alphanumeric() || matches!(bytes[index - 1], b'_' | b'-'))
}

fn is_token_boundary(bytes: &[u8], index: usize) -> bool {
    index == 0
        || !(bytes[index - 1].is_ascii_alphanumeric()
            || matches!(bytes[index - 1], b'_' | b'-' | b'.'))
}

fn quoted_end(text: &str, quote_index: usize, quote: u8) -> usize {
    let bytes = text.as_bytes();
    let mut index = quote_index + 1;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if escaped {
            escaped = false;
        } else if byte == b'\\' {
            escaped = true;
        } else if byte == quote {
            return index + 1;
        }
        index += 1;
    }
    text.len()
}

fn unquoted_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut index = start;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte.is_ascii_whitespace()
            || matches!(byte, b',' | b';' | b')' | b']' | b'}' | b'\"' | b'\'' | b'<' | b'>')
        {
            break;
        }
        index += 1;
    }
    index
}

fn balanced_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let open = bytes[start];
    let close = if open == b'{' { b'}' } else { b']' };
    let mut depth = 0usize;
    let mut index = start;
    let mut in_string: Option<u8> = None;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(quote) = in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == quote {
                in_string = None;
            }
        } else if byte == b'"' || byte == b'\'' {
            in_string = Some(byte);
        } else if byte == open {
            depth += 1;
        } else if byte == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(index + 1);
            }
        }
        index += 1;
    }
    // Unbalanced secret-bearing value: fail closed to the end of the text.
    Some(text.len())
}

fn pem_block_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let line_end = text[start..]
        .find('\n')
        .map(|offset| start + offset)
        .unwrap_or(text.len());
    let header = text[start..line_end].trim_end_matches('\r');
    if !header.to_ascii_uppercase().starts_with("-----BEGIN ") || !header.trim_end().ends_with("-----") {
        return None;
    }
    // Find the matching END marker; if absent, fail closed to end of text.
    let mut cursor = line_end;
    while cursor < bytes.len() {
        let line_start = if bytes[cursor] == b'\n' { cursor + 1 } else { cursor };
        if line_start >= bytes.len() {
            break;
        }
        let next_end = text[line_start..]
            .find('\n')
            .map(|offset| line_start + offset)
            .unwrap_or(text.len());
        let trimmed = text[line_start..next_end].trim();
        if starts_with_ci(trimmed, 0, "-----end") {
            let upper = trimmed.to_ascii_uppercase();
            let end_offset = upper
                .rfind("-----")
                .map(|position| position + 5)
                .unwrap_or(trimmed.len());
            return Some(line_start + end_offset);
        }
        if next_end >= bytes.len() {
            break;
        }
        cursor = next_end;
    }
    Some(text.len())
}

fn auth_scheme_prefix_len(text: &str, start: usize) -> Option<usize> {
    for scheme in ["bearer", "basic"] {
        if starts_with_ci(text, start, scheme) {
            let after = start + scheme.len();
            let bytes = text.as_bytes();
            if after < bytes.len()
                && matches!(bytes[after], b' ' | b'\t')
                && is_word_boundary(bytes, start)
            {
                return Some(after);
            }
        }
    }
    None
}

struct ValueRedaction {
    value_start: usize,
    value_end: usize,
    replacement: String,
}

fn redact_value_at(text: &str, value_start: usize) -> Option<(usize, String)> {
    let bytes = text.as_bytes();
    let first = bytes[value_start];

    if first == b'"' || first == b'\'' {
        let end = quoted_end(text, value_start, first);
        let quote = first as char;
        return Some((end, format!("{quote}{REDACTED}{quote}")));
    }

    if starts_with_ci(text, value_start, "-----begin") {
        if let Some(end) = pem_block_end(text, value_start) {
            return Some((end, REDACTED.to_owned()));
        }
    }

    if let Some(scheme_end) = auth_scheme_prefix_len(text, value_start) {
        let mut cursor = scheme_end;
        while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
            cursor += 1;
        }
        if cursor < bytes.len() && !matches!(bytes[cursor], b'\r' | b'\n') {
            let token_end = if bytes[cursor] == b'"' || bytes[cursor] == b'\'' {
                quoted_end(text, cursor, bytes[cursor])
            } else {
                unquoted_end(text, cursor)
            };
            if token_end > cursor {
                let scheme = &text[value_start..scheme_end];
                return Some((token_end, format!("{scheme} {REDACTED}")));
            }
        }
    }

    // YAML-style block scalar: `key: |` followed by indented lines.
    if matches!(first, b'|' | b'>') {
        let mut cursor = value_start + 1;
        while cursor < bytes.len()
            && matches!(bytes[cursor], b'+' | b'-' | b'0'..=b'9' | b' ' | b'\t')
        {
            cursor += 1;
        }
        if cursor >= bytes.len() || matches!(bytes[cursor], b'\r' | b'\n') {
            while cursor < bytes.len() && bytes[cursor] != b'\n' {
                cursor += 1;
            }
            if cursor < bytes.len() {
                cursor += 1;
            }
            loop {
                let line_start = cursor;
                let mut line_end = cursor;
                while line_end < bytes.len() && bytes[line_end] != b'\n' {
                    line_end += 1;
                }
                let line = text[line_start..line_end].trim_end_matches('\r');
                if line.trim().is_empty() || line.starts_with(' ') || line.starts_with('\t') {
                    cursor = if line_end < bytes.len() { line_end + 1 } else { line_end };
                    if line_end >= bytes.len() {
                        break;
                    }
                    continue;
                }
                break;
            }
            return Some((cursor, REDACTED.to_owned()));
        }
    }

    if matches!(first, b'{' | b'[') {
        if let Some(end) = balanced_end(text, value_start) {
            return Some((end, REDACTED.to_owned()));
        }
    }

    let end = unquoted_end(text, value_start);
    if end == value_start {
        return None;
    }
    Some((end, REDACTED.to_owned()))
}

fn match_key_assignment(text: &str, start: usize) -> Option<ValueRedaction> {
    let bytes = text.as_bytes();
    let (key, key_end) = if bytes[start] == b'"' || bytes[start] == b'\'' {
        let quote = bytes[start];
        let key_start = start + 1;
        let mut cursor = key_start;
        while cursor < bytes.len() && cursor - key_start <= 64 {
            let byte = bytes[cursor];
            if byte == quote {
                break;
            }
            if byte == b'\\' || byte == b'\n' || byte == b'\r' {
                return None;
            }
            cursor += 1;
        }
        if cursor >= bytes.len() || bytes[cursor] != quote {
            return None;
        }
        (&text[key_start..cursor], cursor + 1)
    } else {
        if !is_word_boundary(bytes, start) {
            return None;
        }
        let key_start = start;
        let mut cursor = start;
        while cursor < bytes.len()
            && (bytes[cursor].is_ascii_alphanumeric() || matches!(bytes[cursor], b'_' | b'-'))
        {
            cursor += 1;
        }
        if cursor == key_start || cursor - key_start > 64 {
            return None;
        }
        (&text[key_start..cursor], cursor)
    };
    if !is_sensitive_key(key) {
        return None;
    }
    let mut cursor = key_end;
    while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
        cursor += 1;
    }
    if cursor >= bytes.len() || !matches!(bytes[cursor], b':' | b'=') {
        return None;
    }
    cursor += 1;
    while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
        cursor += 1;
    }
    if cursor >= bytes.len() || matches!(bytes[cursor], b'\r' | b'\n') {
        return None;
    }
    let value_start = cursor;
    let (value_end, replacement) = redact_value_at(text, value_start)?;
    Some(ValueRedaction {
        value_start,
        value_end,
        replacement,
    })
}

fn match_auth_scheme(text: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let scheme_end = auth_scheme_prefix_len(text, start)?;
    let mut cursor = scheme_end;
    while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
        cursor += 1;
    }
    if cursor >= bytes.len() || matches!(bytes[cursor], b'\r' | b'\n') {
        return None;
    }
    let token_start = cursor;
    let token_end = if bytes[cursor] == b'"' || bytes[cursor] == b'\'' {
        quoted_end(text, cursor, bytes[cursor])
    } else {
        let mut end = cursor;
        while end < bytes.len()
            && !bytes[end].is_ascii_whitespace()
            && !matches!(bytes[end], b',' | b';' | b')' | b']' | b'}' | b'<' | b'>')
        {
            end += 1;
        }
        end
    };
    (token_end > token_start).then_some((scheme_end, token_end))
}

fn match_url_with_userinfo(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if start >= bytes.len() || !bytes[start].is_ascii_alphabetic() {
        return None;
    }
    let mut cursor = start + 1;
    while cursor < bytes.len()
        && (bytes[cursor].is_ascii_alphanumeric() || matches!(bytes[cursor], b'+' | b'-' | b'.'))
    {
        cursor += 1;
    }
    if cursor >= bytes.len() || !text[cursor..].starts_with("://") {
        return None;
    }
    let authority_start = cursor + 3;
    let mut end = authority_start;
    while end < bytes.len()
        && !bytes[end].is_ascii_whitespace()
        && !matches!(bytes[end], b'"' | b'\'' | b'<' | b'>' | b')' | b']' | b'}')
    {
        end += 1;
    }
    let authority_end = text[authority_start..end]
        .find(['/', '?', '#'])
        .map(|offset| authority_start + offset)
        .unwrap_or(end);
    text[authority_start..authority_end]
        .contains('@')
        .then_some(end)
}

fn is_jwt(candidate: &str) -> bool {
    let mut parts = candidate.split('.');
    let (Some(header), Some(payload), Some(signature)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    parts.next().is_none()
        && header.starts_with("eyJ")
        && header.len() >= 8
        && payload.len() >= 8
        && signature.len() >= 8
        && [header, payload, signature].iter().all(|part| {
            part.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

fn is_provider_token(candidate: &str) -> bool {
    let lower = candidate.to_ascii_lowercase();
    if lower.starts_with("ya29.") {
        return candidate.len() >= 24
            && lower
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    }
    if lower.starts_with("aiza") && candidate.len() >= 16 {
        return true;
    }
    for prefix in TOKEN_PREFIXES {
        if lower.starts_with(prefix) {
            let minimum = if prefix == "sk-" { 12 } else { 16 };
            if candidate.len() >= minimum {
                return true;
            }
        }
    }
    false
}

fn match_standalone_token(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut run_end = start;
    while run_end < bytes.len()
        && (bytes[run_end].is_ascii_alphanumeric() || matches!(bytes[run_end], b'_' | b'-' | b'.'))
    {
        run_end += 1;
    }
    if run_end == start {
        return None;
    }
    let mut end = run_end;
    while end > start && matches!(bytes[end - 1], b'.' | b',' | b';' | b':' | b'!' | b'?') {
        end -= 1;
    }
    if end == start {
        return None;
    }
    let candidate = &text[start..end];
    (is_jwt(candidate) || is_provider_token(candidate)).then_some(end)
}

fn redact_plain(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut index = 0;
    while index < text.len() {
        if starts_with_ci(text, index, "-----begin")
            && is_word_boundary(bytes, index)
            && bytes.get(index + 10).is_some_and(|byte| *byte == b' ')
        {
            if let Some(end) = pem_block_end(text, index) {
                output.push_str(REDACTED);
                index = end;
                continue;
            }
        }
        if let Some(redaction) = match_key_assignment(text, index) {
            output.push_str(&text[index..redaction.value_start]);
            output.push_str(&redaction.replacement);
            index = redaction.value_end;
            continue;
        }
        if is_word_boundary(bytes, index) {
            if let Some((scheme_end, token_end)) = match_auth_scheme(text, index) {
                output.push_str(&text[index..scheme_end]);
                output.push(' ');
                output.push_str(REDACTED);
                index = token_end;
                continue;
            }
            if let Some(end) = match_url_with_userinfo(text, index) {
                output.push_str(REDACTED);
                index = end;
                continue;
            }
            if is_token_boundary(bytes, index) {
                if let Some(end) = match_standalone_token(text, index) {
                    output.push_str(REDACTED);
                    index = end;
                    continue;
                }
            }
        }
        let character = text[index..].chars().next().unwrap_or(' ');
        output.push(character);
        index += character.len_utf8();
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_no_secret(input: &str, secrets: &[&str]) {
        let output = redact_text(input);
        for secret in secrets {
            assert!(
                !output.contains(secret),
                "secret {secret:?} leaked in redacted output: {output}"
            );
        }
        assert!(output.contains(REDACTED), "expected a redaction marker in: {output}");
    }

    #[test]
    fn sensitive_key_detection_handles_separators_and_casing() {
        for key in [
            "api_key",
            "api-key",
            "OPENAI_API_KEY",
            "refreshToken",
            "authorization",
            "Authorization",
            "client_secret",
            "password",
            "passwd",
            "Cookie",
            "private_key",
            "session_jwt",
            "accessKey",
            "key",
        ] {
            assert!(is_sensitive_key(key), "{key} should be sensitive");
        }
        for key in ["path", "theme", "workspace", "model", "message", "monkey"] {
            assert!(!is_sensitive_key(key), "{key} should not be sensitive");
        }
    }

    #[test]
    fn json_quoted_multiword_and_escaped_values_are_fully_removed() {
        let input = r#"{"api_key": "my secret phrase", "nested": {"password": "p\"ass word"}, "safe": "visible"}"#;
        assert_no_secret(input, &["my secret phrase", "secret phrase", "p\\\"ass", "ass word"]);
        let output = redact_text(input);
        assert!(output.contains("\"safe\":\"visible\""), "{output}");
        assert!(output.contains("\"api_key\":\"[REDACTED]\""), "{output}");
    }

    #[test]
    fn embedded_json_multiline_and_escaped_quotes_are_fully_removed() {
        let input = "tool output: {\"api_key\": \"line one \\\"quoted\\\"\nline two\", \"ok\": true}";
        assert_no_secret(input, &["line one", "quoted", "line two"]);
        assert!(redact_text(input).contains("\"ok\": true"));
    }

    #[test]
    fn unquoted_and_quoted_text_assignments_follow_expected_shapes() {
        assert_eq!(
            redact_text("token: abc def"),
            "token: [REDACTED] def"
        );
        assert_eq!(
            redact_text("password=\"p\" x"),
            "password=\"[REDACTED]\" x"
        );
        assert_eq!(redact_text("tokens are fine"), "tokens are fine");
        assert_eq!(redact_text("سلام token=1"), "سلام token=[REDACTED]");
        assert_eq!(
            redact_text("Authorization: Bearer supersecret"),
            "Authorization: Bearer [REDACTED]"
        );
        assert_eq!(
            redact_text("prefix Bearer abc.def-ghi suffix"),
            "prefix Bearer [REDACTED] suffix"
        );
    }

    #[test]
    fn known_token_shapes_are_redacted_without_touching_normal_text() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c";
        let pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAsecretkeymaterial\nmorebase64lines==\n-----END RSA PRIVATE KEY-----";
        let input = format!(
            "OpenAI sk-abcdefghijklmnopqrstuvwxyz GitHub ghp_abcdefghijklmnopqrstuvwxyz Google AIzaSyA1234567890abcdefghijklmnopqrstuv JWT {jwt} URL https://user:pass@example.com/x PEM {pem} پایان"
        );
        assert_no_secret(
            &input,
            &[
                "sk-abcdefghijklmnopqrstuvwxyz",
                "ghp_abcdefghijklmnopqrstuvwxyz",
                "AIzaSyA1234567890abcdefghijklmnopqrstuv",
                "eyJhbGciOiJIUzI1NiJ9",
                "user:pass",
                "MIIEowIBAAKCAQEAsecretkeymaterial",
            ],
        );
        let output = redact_text(&input);
        assert!(output.contains("OpenAI"));
        assert!(output.contains("پایان"));
        assert!(output.contains("https://") == false, "whole credential URL should be masked: {output}");
    }

    #[test]
    fn pem_and_bearer_in_arbitrary_text_are_redacted() {
        let input = "before -----BEGIN PRIVATE KEY-----\nabc\ndef\n-----END PRIVATE KEY----- after Bearer token-value-123.";
        let output = redact_text(input);
        assert!(!output.contains("abc"));
        assert!(!output.contains("token-value-123"));
        assert!(output.contains("before"));
        assert!(output.contains("after"));
    }

    #[test]
    fn persian_and_english_prose_is_preserved() {
        let input = "سلام، این یک پیام معمولی دربارهٔ وضعیت سیستم است. The status is fine and tokens are fine.";
        assert_eq!(redact_text(input), input);
    }

    #[test]
    fn structured_json_nested_objects_and_strings_are_redacted() {
        let mut value = serde_json::json!({
            "credentials": {"raw": "secret"},
            "message": "api_key=topsecret rest",
            "flag": true,
            "token_present": true,
            "token": "abc def"
        });
        redact_json(&mut value);
        assert_eq!(value["credentials"], REDACTED);
        assert_eq!(value["message"], "api_key=[REDACTED] rest");
        assert_eq!(value["flag"], true);
        assert_eq!(value["token_present"], true);
        assert_eq!(value["token"], REDACTED);
    }

    #[test]
    fn multiline_yaml_block_secret_is_removed() {
        let input = "password: |\n  first line\n  second line\nuser: visible\n";
        let output = redact_text(input);
        assert!(!output.contains("first line"));
        assert!(!output.contains("second line"));
        assert!(output.contains("user: visible"));
    }
}
