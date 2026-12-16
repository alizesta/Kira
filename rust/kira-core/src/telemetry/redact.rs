//! Redaction of runtime telemetry text (secrets, private paths, URLs with credentials).
//! Moved verbatim out of `telemetry.rs` (BUG-042); behavior is unchanged.

pub(super) fn sensitive_key(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase().replace('-', "_").replace(' ', "_");
    let characters: Vec<char> = key.chars().collect();
    let mut camel_normalized = String::with_capacity(key.len() + 8);
    for (index, character) in characters.iter().copied().enumerate() {
        if character.is_ascii_uppercase() && index > 0 {
            let previous = characters[index - 1];
            let next = characters.get(index + 1).copied();
            if previous.is_ascii_lowercase()
                || previous.is_ascii_digit()
                || (previous.is_ascii_uppercase()
                    && next.is_some_and(|value| value.is_ascii_lowercase()))
            {
                camel_normalized.push('_');
            }
        }
        camel_normalized.push(character.to_ascii_lowercase());
    }
    let camel_normalized = camel_normalized.replace('-', "_").replace(' ', "_");
    ["api_key", "apikey", "token", "secret", "password", "passwd", "passphrase", "authorization", "credential", "cookie", "private_key", "privatekey", "auth_key", "authkey", "signing_key", "signingkey", "encryption_key", "encryptionkey", "master_key", "masterkey"]
        .iter()
        .any(|needle| normalized.contains(needle))
        || normalized == "key"
        || normalized.ends_with("_key")
        || camel_normalized == "key"
        || camel_normalized.ends_with("_key")
        || normalized.contains("path")
        || normalized.contains("directory")
        || normalized.contains("workspace")
}

pub(super) fn is_private_path_token(value: &str) -> bool {
    // Error messages commonly wrap paths in punctuation, e.g.
    // "failed to open (/home/user/config.json)". Strip only surrounding
    // delimiters before checking the path root; never normalize the path.
    let candidate = value.trim_matches(|character: char| {
        matches!(
            character,
            '(' | '[' | '{' | '<' | ')' | ']' | '}' | '>' | '"' | '\'' | ',' | ';'
        )
    });
    // Handle key=value diagnostics without exposing the value. This is useful
    // for fields such as file=/etc/kira/config.json whose key is not sensitive.
    let candidate = candidate
        .split_once('=')
        .map(|(_, path)| path)
        .unwrap_or(candidate)
        .trim_matches(|character: char| {
            matches!(character, '(' | '[' | '{' | '<' | ')' | ']' | '}' | '>' | '"' | '\'' | ',' | ';')
        });
    let bytes = candidate.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/'))
        || candidate.contains('\\')
        || candidate.starts_with("\\\\")
        || candidate.starts_with('/')
        || candidate.starts_with("~/")
        || candidate.starts_with("./")
        || candidate.starts_with("../")
}

pub(super) fn skip_pem_block(words: &mut std::iter::Peekable<std::str::SplitWhitespace<'_>>) {
    // Consume the remainder of the BEGIN marker, then every line through the
    // END marker. If the closing marker is missing, fail closed to end-of-field.
    let mut header_complete = false;
    while let Some(part) = words.next() {
        if part.trim_matches(|character: char| matches!(character, '"' | '\'' | ')' | ']' | '}' | ',' ))
            .ends_with("-----")
        {
            header_complete = true;
            break;
        }
    }
    if !header_complete {
        return;
    }

    let mut end_started = false;
    while let Some(part) = words.next() {
        let marker = part.to_ascii_lowercase();
        if marker.starts_with("-----end") {
            end_started = true;
        } else if end_started
            && part.trim_matches(|character: char| matches!(character, '"' | '\'' | ')' | ']' | '}' | ','))
                .ends_with("-----")
        {
            return;
        }
    }
}

pub(super) fn has_closing_quote(value: &str, quote: char) -> bool {
    let mut escaped = false;
    for character in value.chars() {
        if escaped {
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else if character == quote {
            return true;
        }
    }
    false
}

pub(super) fn skip_sensitive_value(
    words: &mut std::iter::Peekable<std::str::SplitWhitespace<'_>>,
    inline_value: &str,
) {
    let value = if inline_value.trim().is_empty() {
        words.next()
    } else {
        Some(inline_value.trim())
    };
    let Some(value) = value else { return };

    if let Some(quote @ ('"' | '\'')) = value.chars().next() {
        let remainder = value.get(quote.len_utf8()..).unwrap_or_default();
        if !has_closing_quote(remainder, quote) {
            while let Some(part) = words.next() {
                if has_closing_quote(part, quote) {
                    break;
                }
            }
        }
    } else if value.eq_ignore_ascii_case("bearer")
        || value.eq_ignore_ascii_case("basic")
    {
        let _ = words.next();
    }
}

pub(super) fn has_url_userinfo(value: &str) -> bool {
    let candidate = value.trim_matches(|character: char| {
        matches!(character, '"' | '\'' | '(' | '[' | '{' | '<' | ')' | ']' | '}' | '>' | ',')
    });
    let Some((_, authority_and_path)) = candidate.split_once("://") else {
        return false;
    };
    let authority = authority_and_path
        .split(|character| matches!(character, '/' | '?' | '#'))
        .next()
        .unwrap_or_default();
    authority.contains('@')
}

pub(super) fn is_compact_jwt(value: &str) -> bool {
    let candidate = value.trim_matches(|character: char| {
        !character.is_ascii_alphanumeric() && character != '_' && character != '-'
    });
    let mut parts = candidate.split('.');
    let (Some(header), Some(payload), Some(signature)) =
        (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    parts.next().is_none()
        && header.starts_with("eyJ")
        && header.len() >= 8
        && payload.len() >= 8
        && signature.len() >= 8
        && [header, payload, signature].iter().all(|part| {
            part.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
            })
        })
}

pub(super) fn quoted_path_remainder(value: &str) -> Option<(char, &str)> {
    let candidate = value
        .split_once('=')
        .map(|(_, remainder)| remainder)
        .unwrap_or(value);
    let quote = candidate.chars().next()?;
    if !matches!(quote, '"' | '\'') {
        return None;
    }
    let remainder = candidate.get(quote.len_utf8()..)?;
    is_private_path_token(remainder).then_some((quote, remainder))
}

pub(super) fn safe_text(value: &str, limit: usize) -> String {
    // Bound the input before tokenization so sanitizing hostile fields cannot
    // allocate an unbounded temporary buffer.
    let bounded: String = value.chars().take(limit.saturating_mul(2)).collect();
    let mut output = String::new();
    let mut words = bounded.split_whitespace().peekable();
    while let Some(word) = words.next() {
        if output.len() >= limit { break; }
        if !output.is_empty() { output.push(' '); }
        let lower = word.to_ascii_lowercase();
        let marker = lower.trim_start_matches(|character: char| {
            !character.is_ascii_alphanumeric() && character != '-'
        });
        if marker.starts_with("-----begin") {
            output.push_str("[PEM_REDACTED]");
            skip_pem_block(&mut words);
            continue;
        }
        if lower == "bearer" {
            output.push_str("Bearer [REDACTED]");
            let _ = words.next();
            continue;
        }
        let split_at = word.find('=').or_else(|| word.find(':'));
        if let Some(index) = split_at {
            let key = word[..index].trim_matches(|character: char| {
                !character.is_ascii_alphanumeric() && character != '_'
            });
            if sensitive_key(key) {
                output.push_str(key);
                output.push_str("=[REDACTED]");
                skip_sensitive_value(&mut words, &word[index + 1..]);
                continue;
            }
        } else {
            let key = word.trim_matches(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_');
            if sensitive_key(key)
                && words.peek().is_some_and(|next| *next == "=" || *next == ":")
            {
                output.push_str(key);
                output.push_str("=[REDACTED]");
                let _ = words.next();
                skip_sensitive_value(&mut words, "");
                continue;
            }
        }
        let token_prefix = [
            "sk-", "ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_",
            "xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-", "aiza", "tvly-",
            "hf_", "akia", "npm_", "pypi-",
        ];
        let contains_provider_token = lower
            .split(|character: char| {
                !character.is_ascii_alphanumeric() && character != '_' && character != '-'
            })
            .any(|candidate| {
                candidate.len() >= 16
                    && token_prefix.iter().any(|prefix| candidate.starts_with(prefix))
            });
        // Google OAuth access tokens contain a dot, so the generic token
        // splitter above would otherwise inspect only the short "ya29" prefix.
        let trimmed = word.trim_matches(|character: char| {
            !character.is_ascii_alphanumeric() && character != '_' && character != '-'
        });
        let google_oauth_token = trimmed.starts_with("ya29.")
            && trimmed.len() >= 24
            && trimmed.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.')
            });
        if contains_provider_token || google_oauth_token || is_compact_jwt(word) || has_url_userinfo(word) {
            output.push_str("[REDACTED]");
        } else if is_private_path_token(word) {
            output.push_str("[PATH_REDACTED]");
            if let Some((quote, remainder)) = quoted_path_remainder(word) {
                if !has_closing_quote(remainder, quote) {
                    while let Some(part) = words.next() {
                        if has_closing_quote(part, quote) {
                            break;
                        }
                    }
                }
            }
        } else {
            output.push_str(word);
        }
    }
    // The transport budget is a byte budget. Character-count truncation
    // lets multibyte text (notably Persian) exceed the serialized payload cap.
    if output.len() > limit {
        let mut boundary = limit;
        while !output.is_char_boundary(boundary) {
            boundary -= 1;
        }
        output.truncate(boundary);
    }
    output
}
