//! Bounded, read-only access to host diagnostics outside Kira's own log files.
//! Windows Event Viewer is queried through fixed wevtutil channels/arguments. Local provider
//! logs are limited to Ollama's documented per-user log directory; no arbitrary path is accepted.
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
const MAX_EVENT_OUTPUT_BYTES: usize = 48 * 1024;
const MAX_PROVIDER_OUTPUT_BYTES: u64 = 48 * 1024;
const MAX_SINGLE_PROVIDER_LOG_BYTES: u64 = 16 * 1024;

fn redact_and_bound(input: &[u8], limit: usize) -> (String, bool) {
    let decoded = String::from_utf8_lossy(input);
    let redacted = kira_capability::broker::redact(&decoded);
    let sanitized: String = redacted
        .chars()
        .map(|character| {
            if character.is_control() && !matches!(character, '\n' | '\r' | '\t') {
                ' '
            } else {
                character
            }
        })
        .collect();
    let truncated = sanitized.len() > limit;
    let mut end = sanitized.len().min(limit);
    while !sanitized.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    (sanitized[..end].to_owned(), truncated)
}

fn ensure_not_cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        Err("cancelled".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
pub fn windows_event_logs(limit: usize, cancel: &AtomicBool) -> Result<Value, String> {
    use std::process::Command;

    let limit = limit.clamp(1, 50);
    let mut channels = Vec::new();
    let mut available = false;
    let mut truncated = false;

    // Fixed allowlist: no user-supplied channel or command arguments.
    for channel in ["Application", "System"] {
        ensure_not_cancelled(cancel)?;
        let count = (limit / 2).max(1).min(25).to_string();
        let output = Command::new("wevtutil.exe")
            .env_clear()
            .args(["qe", channel, "/rd:true", "/f:Text", &format!("/c:{count}")])
            .output()
            .map_err(|_| "Windows Event Viewer query could not be started".to_owned())?;
        ensure_not_cancelled(cancel)?;

        if !output.status.success() {
            let (error, _) = redact_and_bound(&output.stderr, 2 * 1024);
            channels.push(json!({
                "channel": channel,
                "available": false,
                "error": if error.is_empty() { "Event Viewer denied or failed the read".to_owned() } else { error }
            }));
            continue;
        }

        available = true;
        let (content, was_truncated) = redact_and_bound(&output.stdout, MAX_EVENT_OUTPUT_BYTES / 2);
        truncated |= was_truncated;
        channels.push(json!({
            "channel": channel,
            "available": true,
            "content": content,
            "truncated": was_truncated
        }));
    }

    Ok(json!({
        "source": "windows_event_viewer",
        "available": available,
        "channels": channels,
        "truncated": truncated,
        "read_only": true
    }))
}

#[cfg(not(windows))]
pub fn windows_event_logs(_limit: usize, _cancel: &AtomicBool) -> Result<Value, String> {
    Ok(json!({
        "source": "windows_event_viewer",
        "available": false,
        "reason": "Windows Event Viewer is available only on Windows."
    }))
}

/// True only when at least one documented Ollama log exists in the fixed per-user directory.
pub fn local_provider_logs_available() -> bool {
    ollama_log_paths().iter().any(|(_, path)| path.is_file())
}

fn ollama_log_paths() -> Vec<(String, PathBuf)> {
    let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return Vec::new();
    };
    let root = local_app_data.join("Ollama");
    let mut paths = vec![
        ("server.log".to_owned(), root.join("server.log")),
        ("app.log".to_owned(), root.join("app.log")),
        ("upgrade.log".to_owned(), root.join("upgrade.log")),
    ];
    for index in 1..=5 {
        let name = format!("server-{index}.log");
        paths.push((name.clone(), root.join(name)));
    }
    paths
}

fn read_log_tail(path: &PathBuf, limit: u64) -> Result<(String, bool), String> {
    let mut file = File::open(path).map_err(|_| "log file is not readable".to_owned())?;
    let length = file.metadata().map_err(|_| "log metadata is unavailable".to_owned())?.len();
    let start = length.saturating_sub(limit);
    file.seek(SeekFrom::Start(start)).map_err(|_| "log file is not seekable".to_owned())?;
    let mut bytes = Vec::with_capacity(length.saturating_sub(start) as usize);
    (&mut file)
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|_| "log file could not be read".to_owned())?;
    let (content, redacted_truncated) = redact_and_bound(&bytes, limit as usize);
    Ok((content, start > 0 || redacted_truncated))
}

/// Reads only the documented Ollama log files under %LOCALAPPDATA%\\Ollama.
/// It never accepts a path from the model or user.
pub fn local_provider_logs(limit: usize, cancel: &AtomicBool) -> Result<Value, String> {
    ensure_not_cancelled(cancel)?;
    let paths = ollama_log_paths();
    if paths.is_empty() {
        return Ok(json!({
            "source": "local_provider_logs",
            "available": false,
            "providers": [],
            "reason": "LOCALAPPDATA is not set; no allowlisted provider log directory can be resolved."
        }));
    }

    let mut remaining = MAX_PROVIDER_OUTPUT_BYTES;
    let mut logs = Vec::new();
    let mut available = false;
    let per_file = (limit.clamp(1, 100) as u64 * 1024).min(MAX_SINGLE_PROVIDER_LOG_BYTES);

    for (name, path) in paths {
        ensure_not_cancelled(cancel)?;
        if !path.is_file() {
            continue;
        }
        let budget = per_file.min(remaining);
        if budget == 0 {
            break;
        }
        match read_log_tail(&path, budget) {
            Ok((content, truncated)) => {
                available = true;
                remaining = remaining.saturating_sub(content.len() as u64);
                logs.push(json!({
                    "provider": "ollama",
                    "file": name,
                    "available": true,
                    "content": content,
                    "truncated": truncated
                }));
            }
            Err(error) => logs.push(json!({
                "provider": "ollama",
                "file": name,
                "available": false,
                "error": error
            })),
        }
    }

    ensure_not_cancelled(cancel)?;
    Ok(json!({
        "source": "local_provider_logs",
        "available": available,
        "providers": logs,
        "coverage": ["Ollama local Windows logs under %LOCALAPPDATA%\\Ollama"],
        "not_available": ["remote provider server internals (for example Google/Gemini or hosted API infrastructure)"]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn windows_event_viewer_returns_bounded_structured_channels_with_text_format() {
        let cancel = AtomicBool::new(false);
        let result = windows_event_logs(4, &cancel).expect("wevtutil should be available on Windows");
        assert_eq!(result["source"], "windows_event_viewer");
        assert_eq!(result["read_only"], true);
        let channels = result["channels"].as_array().expect("structured channels");
        assert_eq!(channels.len(), 2);
        for (index, expected) in ["Application", "System"].iter().enumerate() {
            let channel = &channels[index];
            assert_eq!(channel["channel"], *expected);
            if channel["available"] == true {
                let content = channel["content"].as_str().expect("available channel content");
                assert!(content.len() <= MAX_EVENT_OUTPUT_BYTES / 2);
                assert!(channel["truncated"].is_boolean());
            } else {
                let error = channel["error"].as_str().expect("explicit channel error");
                assert!(!error.is_empty());
                assert!(error.len() <= 2 * 1024);
            }
        }
        assert_eq!(
            result["available"],
            channels.iter().any(|channel| channel["available"] == true)
        );
        assert_eq!(
            result["available"],
            true,
            "at least one allowlisted Event Viewer channel must be readable"
        );

        let cancelled = AtomicBool::new(true);
        assert_eq!(
            windows_event_logs(10, &cancelled).unwrap_err(),
            "cancelled"
        );
    }

    #[test]
    fn log_redaction_and_utf8_bounding_are_applied() {
        let (text, truncated) = redact_and_bound("alpha\nβeta\n".as_bytes(), 7);
        assert!(truncated);
        assert!(text.is_char_boundary(text.len()));
        assert!(text.len() <= 7);
        assert!(!text.chars().any(|character| character.is_control() && character != '\n'));
    }

    #[test]
    fn provider_log_discovery_never_uses_an_arbitrary_path() {
        let paths = ollama_log_paths();
        assert!(paths.iter().all(|(name, path)| {
            path.file_name().and_then(|value| value.to_str()) == Some(name.as_str())
                && path.to_string_lossy().contains("Ollama")
        }));
    }

    #[test]
    fn provider_log_read_respects_cancellation() {
        let cancel = AtomicBool::new(true);
        assert_eq!(local_provider_logs(10, &cancel).unwrap_err(), "cancelled");
    }
}
