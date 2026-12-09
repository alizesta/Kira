use kira_chat::context::Message;
use kira_chat::retry::ProviderError;
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};

/// Never includes response bodies or URLs (they can echo keys or prompts).
pub fn map_status(code: u16) -> ProviderError {
    match code {
        401 | 403 => ProviderError::new("auth", "provider rejected the credentials", false),
        404 => ProviderError::new(
            "model_not_found",
            "provider does not know this model",
            false,
        ),
        408 | 504 => ProviderError::new("timeout", "provider timed out", true),
        429 => ProviderError::new("quota", "provider quota or rate limit reached", true),
        400..=499 => ProviderError::new("bad_request", "provider refused the request", false),
        _ => ProviderError::new("server_error", "provider failed", true),
    }
}

pub fn map_error(e: ureq::Error) -> ProviderError {
    match e {
        ureq::Error::Status(code, _) => map_status(code),
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Io if t.to_string().to_lowercase().contains("timed out") => {
                ProviderError::new("timeout", "provider timed out", true)
            }
            _ => ProviderError::new("unavailable", "provider is not reachable", true),
        },
    }
}

/// Read line by line; stop quietly as soon as the turn is cancelled.
pub fn for_each_line(
    reader: impl BufRead,
    cancel: &AtomicBool,
    mut f: impl FnMut(&str) -> Result<bool, ProviderError>,
) -> Result<(), ProviderError> {
    for line in reader.lines() {
        if cancel.load(Ordering::SeqCst) {
            return Ok(());
        }
        let line = line.map_err(|_| {
            ProviderError::new("stream_broken", "provider stream was interrupted", true)
        })?;
        if line.trim().is_empty() {
            continue;
        }
        if f(&line)? {
            break;
        }
    }
    Ok(())
}

pub fn role_for(role: &str, assistant: &'static str) -> &'static str {
    match role {
        "assistant" => assistant,
        "system" => "system",
        _ => "user",
    }
}

pub fn non_empty(messages: &[Message]) -> impl Iterator<Item = &Message> {
    messages.iter().filter(|m| !m.content.trim().is_empty())
}
