//! Best-effort, bounded telemetry transport for native Kira components.
//!
//! Producers only perform a non-blocking queue send. A dedicated worker invokes
//! the installed sink, keeping Python/GIL work and log persistence off decision paths.
use crate::boundary::IntoEnvelope;
use serde::Serialize;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const QUEUE_CAPACITY: usize = 1024;

#[derive(Clone, Debug)]
#[derive(Serialize)]
pub struct RuntimeEvent {
    pub component: String,
    pub operation: String,
    pub status: String,
    pub duration_ms: Option<f64>,
    pub trace_id: Option<String>,
    pub details: Vec<(String, String)>,
}

static SENDER: OnceLock<SyncSender<RuntimeEvent>> = OnceLock::new();
static INSTALL_LOCK: Mutex<()> = Mutex::new(());
static DROPPED_EVENTS: AtomicU64 = AtomicU64::new(0);
static PENDING_EVENTS: AtomicU64 = AtomicU64::new(0);
static SINK_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Maximum size of a persistent structured telemetry JSONL file.
pub const MAX_TELEMETRY_FILE_BYTES: u64 = 16 * 1024 * 1024;

struct TelemetryFileState {
    file: File,
    bytes_written: u64,
    failed: bool,
}

/// Durable bounded JSONL persistence for already-redacted RuntimeEvent records.
///
/// The caller must open the file for read/append in the ACL-restricted application data
/// directory and transfer exclusive ownership of its handle to this sink. Existing non-empty
/// JSONL files must end at a complete newline boundary.
pub struct JsonlTelemetryFileSink {
    state: Mutex<TelemetryFileState>,
    max_bytes: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TelemetryFileSinkError {
    InvalidLimit,
    FileUnavailable,
    ExistingFileTooLarge,
    IncompleteLastRecord,
    MalformedRecord,
    InstallFailed,
}

impl std::fmt::Display for TelemetryFileSinkError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidLimit => "telemetry file size limit is invalid",
            Self::FileUnavailable => "telemetry file is unavailable",
            Self::ExistingFileTooLarge => "existing telemetry file exceeds its size limit",
            Self::IncompleteLastRecord => "existing telemetry file ends with an incomplete JSONL record",
            Self::MalformedRecord => "existing telemetry file contains a malformed JSONL record",
            Self::InstallFailed => "telemetry file sink could not be installed",
        })
    }
}

impl std::error::Error for TelemetryFileSinkError {}

impl IntoEnvelope for TelemetryFileSinkError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidLimit => "diagnostics.telemetry.invalid_limit",
            Self::FileUnavailable => "diagnostics.telemetry.file_unavailable",
            Self::ExistingFileTooLarge => "diagnostics.telemetry.file_too_large",
            Self::IncompleteLastRecord => "diagnostics.telemetry.incomplete_last_record",
            Self::MalformedRecord => "diagnostics.telemetry.malformed_record",
            Self::InstallFailed => "diagnostics.telemetry.install_failed",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidLimit => "The telemetry file limit is invalid.",
            Self::FileUnavailable => "The telemetry file is unavailable.",
            Self::ExistingFileTooLarge => "The existing telemetry file exceeds its allowed size.",
            Self::IncompleteLastRecord => "The telemetry file ends with an incomplete record.",
            Self::MalformedRecord => "The telemetry file contains a malformed record.",
            Self::InstallFailed => "The telemetry file sink could not be installed.",
        }
    }
}

fn is_runtime_event_record(value: &serde_json::Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let valid_text = |field: &str, max_bytes: usize| {
        object.get(field).and_then(serde_json::Value::as_str)
            .is_some_and(|value| value.len() <= max_bytes)
    };
    let valid_optional_text = |field: &str, max_bytes: usize| {
        object.get(field).is_some_and(|value| {
            value.is_null()
                || value.as_str().is_some_and(|text| text.len() <= max_bytes)
        })
    };
    let valid_duration = object.get("duration_ms")
        .is_some_and(|value| {
            value.is_null()
                || value.as_f64().is_some_and(|duration| duration.is_finite() && duration >= 0.0)
        });
    let valid_details = object.get("details")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|details| {
            details.len() <= 32 && details.iter().all(|entry| {
                entry.as_array().is_some_and(|pair| {
                    pair.len() == 2
                        && pair[0].as_str().is_some_and(|key| key.len() <= 128)
                        && pair[1].as_str().is_some_and(|value| value.len() <= 1024)
                })
            })
        });

    valid_text("component", 128)
        && valid_text("operation", 128)
        && valid_text("status", 32)
        && valid_duration
        && valid_optional_text("trace_id", 256)
        && valid_details
}

impl JsonlTelemetryFileSink {
    pub fn new(file: File, max_bytes: u64) -> Result<Self, TelemetryFileSinkError> {
        if max_bytes == 0 || max_bytes > MAX_TELEMETRY_FILE_BYTES {
            return Err(TelemetryFileSinkError::InvalidLimit);
        }
        let bytes_written = file.metadata()
            .map_err(|_| TelemetryFileSinkError::FileUnavailable)?
            .len();
        if bytes_written > max_bytes {
            return Err(TelemetryFileSinkError::ExistingFileTooLarge);
        }
        let mut file = file;
        if bytes_written > 0 {
            file.seek(SeekFrom::Start(0))
                .map_err(|_| TelemetryFileSinkError::FileUnavailable)?;
            let mut contents = Vec::new();
            (&mut file)
                .take(max_bytes.saturating_add(1))
                .read_to_end(&mut contents)
                .map_err(|_| TelemetryFileSinkError::FileUnavailable)?;
            if contents.len() as u64 > max_bytes {
                return Err(TelemetryFileSinkError::ExistingFileTooLarge);
            }
            if contents.len() as u64 != bytes_written {
                return Err(TelemetryFileSinkError::FileUnavailable);
            }
            if contents.last() != Some(&b'\n') {
                return Err(TelemetryFileSinkError::IncompleteLastRecord);
            }
            for line in contents[..contents.len() - 1].split(|byte| *byte == b'\n') {
                let valid_record = serde_json::from_slice::<serde_json::Value>(line)
                    .ok()
                    .is_some_and(|value| is_runtime_event_record(&value));
                if !valid_record {
                    return Err(TelemetryFileSinkError::MalformedRecord);
                }
            }
        }
        file.seek(SeekFrom::End(0))
            .map_err(|_| TelemetryFileSinkError::FileUnavailable)?;
        Ok(Self {
            state: Mutex::new(TelemetryFileState {
                file,
                bytes_written,
                failed: false,
            }),
            max_bytes,
        })
    }

    /// Read a bounded, chronological tail of the already-redacted telemetry JSONL file.
    /// The same lock serializes this read with appends so the shared file cursor is safe.
    pub fn recent(&self, limit: usize) -> Result<Vec<serde_json::Value>, String> {
        let limit = limit.clamp(1, 100);
        let mut state = self.state.lock().map_err(|_| "telemetry log is busy".to_owned())?;
        let end = state.file.seek(SeekFrom::End(0))
            .map_err(|_| "telemetry log is unavailable".to_owned())?;
        let bytes_to_read = end.min(256 * 1024);
        let start = end.saturating_sub(bytes_to_read);
        state.file.seek(SeekFrom::Start(start))
            .map_err(|_| "telemetry log is unavailable".to_owned())?;
        let mut bytes = Vec::with_capacity(bytes_to_read as usize);
        (&mut state.file).take(bytes_to_read).read_to_end(&mut bytes)
            .map_err(|_| "telemetry log is unavailable".to_owned())?;
        state.file.seek(SeekFrom::End(0))
            .map_err(|_| "telemetry log is unavailable".to_owned())?;

        if start > 0 {
            let Some(first_record) = bytes.iter().position(|byte| *byte == b'\\n') else {
                return Ok(Vec::new());
            };
            bytes.drain(..=first_record);
        }

        let mut records = Vec::new();
        for line in bytes.split(|byte| *byte == b'\\n').filter(|line| !line.is_empty()) {
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(line) else {
                continue;
            };
            if is_runtime_event_record(&value) {
                records.push(value);
            }
        }
        let skip = records.len().saturating_sub(limit);
        Ok(records.into_iter().skip(skip).collect())
    }

    fn record(&self, event: RuntimeEvent) -> Result<(), ()> {
        let event = sanitize_event(event);
        let mut line = serde_json::to_vec(&event).map_err(|_| ())?;
        line.push(b'\n');
        let record_bytes = u64::try_from(line.len()).map_err(|_| ())?;
        let mut state = self.state.lock().map_err(|_| ())?;
        if state.failed {
            return Err(());
        }
        let current_size = match state.file.seek(SeekFrom::End(0)) {
            Ok(size) => size,
            Err(_) => {
                state.failed = true;
                return Err(());
            }
        };
        if current_size != state.bytes_written {
            state.failed = true;
            return Err(());
        }
        let Some(next_size) = state.bytes_written.checked_add(record_bytes) else {
            state.failed = true;
            return Err(());
        };
        if next_size > self.max_bytes {
            state.failed = true;
            return Err(());
        }
        if state.file.write_all(&line).is_err() {
            state.failed = true;
            return Err(());
        }
        if state.file.sync_data().is_err() {
            state.failed = true;
            return Err(());
        }
        state.bytes_written = next_size;
        Ok(())
    }
}

/// Installs a bounded durable JSONL telemetry sink. The file handle must have
/// been opened securely by the host; producers still only enqueue to memory.
pub fn install_jsonl_file_sink(
    file: File,
    max_bytes: u64,
) -> Result<(), TelemetryFileSinkError> {
    install_jsonl_file_sink_with_reader(file, max_bytes).map(|_| ())
}

/// Install the writer and return a shared, bounded read-only tail interface for
/// the Harness diagnostics capability. The returned handle never exposes the file path.
pub fn install_jsonl_file_sink_with_reader(
    file: File,
    max_bytes: u64,
) -> Result<Arc<JsonlTelemetryFileSink>, TelemetryFileSinkError> {
    let sink = Arc::new(JsonlTelemetryFileSink::new(file, max_bytes)?);
    let writer = Arc::clone(&sink);
    if install_sink(move |event| {
        if writer.record(event).is_err() {
            SINK_FAILURES.fetch_add(1, Ordering::Relaxed);
        }
    }) {
        Ok(sink)
    } else {
        Err(TelemetryFileSinkError::InstallFailed)
    }
}

pub fn sink_failures() -> u64 {
    SINK_FAILURES.load(Ordering::Relaxed)
}

fn sensitive_key(key: &str) -> bool {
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

fn is_private_path_token(value: &str) -> bool {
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

fn skip_pem_block(words: &mut std::iter::Peekable<std::str::SplitWhitespace<'_>>) {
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

fn has_closing_quote(value: &str, quote: char) -> bool {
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

fn skip_sensitive_value(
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

fn has_url_userinfo(value: &str) -> bool {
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

fn is_compact_jwt(value: &str) -> bool {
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

fn quoted_path_remainder(value: &str) -> Option<(char, &str)> {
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

fn safe_text(value: &str, limit: usize) -> String {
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

fn sanitize_event(mut event: RuntimeEvent) -> RuntimeEvent {
    event.component = safe_text(&event.component, 128);
    event.operation = safe_text(&event.operation, 128);
    event.status = safe_text(&event.status, 32);
    event.trace_id = event.trace_id.map(|value| safe_text(&value, 256));
    if event.duration_ms.is_some_and(|value| !value.is_finite() || value < 0.0) {
        event.duration_ms = None;
    }
    event.details.truncate(32);
    for (key, value) in &mut event.details {
        *key = safe_text(key, 128);
        *value = if sensitive_key(key) { "[REDACTED]".to_owned() } else { safe_text(value, 1024) };
    }
    event
}

fn dispatch_to_sink<F>(sink: &F, event: RuntimeEvent) -> bool
where
    F: Fn(RuntimeEvent),
{
    let succeeded = catch_unwind(AssertUnwindSafe(|| sink(event))).is_ok();
    if !succeeded {
        SINK_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
    succeeded
}

/// Install one asynchronous event sink for this native extension instance.
pub fn install_sink<F>(sink: F) -> bool
where
    F: Fn(RuntimeEvent) + Send + Sync + 'static,
{
    let Ok(_guard) = INSTALL_LOCK.lock() else {
        return false;
    };
    if SENDER.get().is_some() {
        return false;
    }
    let (sender, receiver) = sync_channel::<RuntimeEvent>(QUEUE_CAPACITY);
    let worker = std::thread::Builder::new()
        .name("KiraRustTelemetry".to_owned())
        .spawn(move || {
            while let Ok(event) = receiver.recv() {
                let _ = dispatch_to_sink(&sink, event);
                PENDING_EVENTS.fetch_sub(1, Ordering::Relaxed);
            }
        });
    if worker.is_err() {
        return false;
    }
    SENDER.set(sender).is_ok()
}

/// Enqueue a diagnostic event without waiting for the consumer or touching disk.
pub fn record(event: RuntimeEvent) {
    let Some(sender) = SENDER.get() else {
        return;
    };
    PENDING_EVENTS.fetch_add(1, Ordering::Relaxed);
    let dropped_before = DROPPED_EVENTS.swap(0, Ordering::Relaxed);
    let mut event = event;
    if dropped_before > 0 {
        if event.details.len() >= 32 {
            event.details.truncate(31);
        }
        event.details.push((
            "dropped_diagnostic_events_before_this_record".to_owned(),
            dropped_before.to_string(),
        ));
    }
    let event = sanitize_event(event);
    if let Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) = sender.try_send(event)
    {
        PENDING_EVENTS.fetch_sub(1, Ordering::Relaxed);
        DROPPED_EVENTS.fetch_add(dropped_before + 1, Ordering::Relaxed);
    }
}

/// Measure a native API operation while preserving its exact result.
pub fn measure_result<T, E, F>(
    component: &str,
    operation: &str,
    trace_id: Option<&str>,
    details: Vec<(String, String)>,
    action: F,
) -> Result<T, E>
where
    F: FnOnce() -> Result<T, E>,
{
    let started = std::time::Instant::now();
    let result = action();
    record(RuntimeEvent {
        component: component.to_owned(),
        operation: operation.to_owned(),
        status: if result.is_ok() { "success" } else { "error" }.to_owned(),
        duration_ms: Some(started.elapsed().as_secs_f64() * 1_000.0),
        trace_id: trace_id.map(str::to_owned),
        details,
    });
    result
}

/// Wait for queued events to reach the Python sink. Intended only for shutdown paths.
pub fn flush(timeout: Duration) -> bool {
    let started = Instant::now();
    loop {
        if PENDING_EVENTS.load(Ordering::Relaxed) == 0 {
            return true;
        }
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return false;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(1)));
    }
}

/// Number of native diagnostic events discarded because the bounded queue was unavailable.
pub fn dropped_events() -> u64 {
    DROPPED_EVENTS.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    static NEXT_TEST_FILE_ID: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn flush_accepts_maximum_duration_without_deadline_overflow() {
        assert!(flush(Duration::MAX));
    }

    #[test]
    fn measurement_preserves_success_and_error_results() {
        let success: Result<u32, &'static str> =
            measure_result("test", "success", None, Vec::new(), || Ok(7));
        let failure: Result<u32, &'static str> =
            measure_result("test", "failure", None, Vec::new(), || Err("unchanged"));
        assert_eq!(success, Ok(7));
        assert_eq!(failure, Err("unchanged"));
    }

    #[test]
    fn record_without_sink_is_a_noop() {
        assert!(flush(Duration::from_millis(1)));
        record(RuntimeEvent {
            component: "test".to_owned(),
            operation: "no_sink".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        });
    }
    #[test]
    fn telemetry_sink_panic_isolated_and_counted_before_next_event() {
        let calls = AtomicU64::new(0);
        let delivered = AtomicU64::new(0);
        let sink = |_: RuntimeEvent| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("simulated telemetry sink panic");
            }
            delivered.fetch_add(1, Ordering::SeqCst);
        };
        let make_event = || RuntimeEvent {
            component: "test".to_owned(),
            operation: "dispatch".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        };

        let before = sink_failures();
        assert!(!dispatch_to_sink(&sink, make_event()));
        assert!(dispatch_to_sink(&sink, make_event()));
        assert_eq!(delivered.load(Ordering::SeqCst), 1);
        assert_eq!(sink_failures(), before + 1);
    }

    #[test]
    fn telemetry_file_sink_errors_translate_to_safe_envelopes() {
        let cases = [
            (
                TelemetryFileSinkError::InvalidLimit,
                "diagnostics.telemetry.invalid_limit",
            ),
            (
                TelemetryFileSinkError::FileUnavailable,
                "diagnostics.telemetry.file_unavailable",
            ),
            (
                TelemetryFileSinkError::ExistingFileTooLarge,
                "diagnostics.telemetry.file_too_large",
            ),
            (
                TelemetryFileSinkError::IncompleteLastRecord,
                "diagnostics.telemetry.incomplete_last_record",
            ),
            (
                TelemetryFileSinkError::MalformedRecord,
                "diagnostics.telemetry.malformed_record",
            ),
            (
                TelemetryFileSinkError::InstallFailed,
                "diagnostics.telemetry.install_failed",
            ),
        ];

        for (error, expected_code) in cases {
            let envelope = error.to_envelope(None);
            assert_eq!(envelope.code, expected_code);
            assert!(!envelope.message.contains("A:"));
            assert!(!envelope.message.contains("/"));
        }
    }

    #[test]
    fn jsonl_telemetry_sink_rejects_malformed_existing_records() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-malformed-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"{not-json}\n").expect("write malformed JSONL");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open malformed JSONL");
        assert!(matches!(
            JsonlTelemetryFileSink::new(file, 1024),
            Err(TelemetryFileSinkError::MalformedRecord)
        ));
        fs::remove_file(&path).expect("remove malformed JSONL");

        fs::write(
            &path,
            b"{\"component\":[],\"operation\":\"request\",\"status\":\"ok\",\"duration_ms\":null,\"trace_id\":null,\"details\":[]}\n",
        ).expect("write wrong-shaped telemetry event");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open wrong-shaped telemetry event");
        assert!(matches!(
            JsonlTelemetryFileSink::new(file, 1024),
            Err(TelemetryFileSinkError::MalformedRecord)
        ));
        fs::remove_file(path).expect("remove wrong-shaped telemetry event");
        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-negative-duration-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(
            &path,
            b"{\"component\":\"provider\",\"operation\":\"request\",\"status\":\"error\",\"duration_ms\":-1,\"trace_id\":null,\"details\":[]}\n",
        ).expect("write negative-duration event");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open negative-duration event");
        assert!(matches!(
            JsonlTelemetryFileSink::new(file, 1024),
            Err(TelemetryFileSinkError::MalformedRecord)
        ));
        fs::remove_file(path).expect("remove negative-duration event");
    }

    #[test]
    fn jsonl_telemetry_sink_rejects_incomplete_trailing_record() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-incomplete-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::write(&path, b"{\"component\":\"partial").expect("write incomplete JSONL tail");
        let file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("open incomplete JSONL file");
        assert!(matches!(
            JsonlTelemetryFileSink::new(file, 1024),
            Err(TelemetryFileSinkError::IncompleteLastRecord)
        ));
        fs::remove_file(path).expect("remove incomplete JSONL file");
    }

    #[test]
    fn jsonl_telemetry_file_sink_persists_redacted_records_with_a_hard_limit() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create telemetry file");
        let event = RuntimeEvent {
            component: "provider".to_owned(),
            operation: "request".to_owned(),
            status: "error".to_owned(),
            duration_ms: Some(12.0),
            trace_id: None,
            details: vec![("api_key".to_owned(), "must-not-persist-this-secret".to_owned())],
        };
        let sanitized = sanitize_event(event.clone());
        let max_bytes = serde_json::to_vec(&sanitized).expect("serialize sanitized event").len() as u64 + 1;
        let sink = JsonlTelemetryFileSink::new(file, max_bytes).expect("bounded telemetry sink");

        assert!(sink.record(event.clone()).is_ok());
        assert!(sink.record(event).is_err());
        assert!(sink.record(RuntimeEvent {
            component: "later".to_owned(),
            operation: "later".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        }).is_err()); // capacity exhaustion latches the sink closed
        drop(sink);

        let contents = fs::read_to_string(&path).expect("read telemetry file");
        assert_eq!(contents.lines().count(), 1);
        assert!(!contents.contains("must-not-persist-this-secret"));
        assert!(contents.contains("[REDACTED]"));
        fs::remove_file(path).expect("remove telemetry file");
    }

    #[test]
    fn jsonl_telemetry_file_sink_rejects_invalid_limits_and_oversized_files() {
        use std::fs::{self, OpenOptions};

        let root = std::env::temp_dir();
        let id = NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let invalid_path = root.join(format!("kira-telemetry-invalid-{}-{id}.jsonl", std::process::id()));
        let invalid_file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&invalid_path)
            .expect("create invalid-limit file");
        assert!(matches!(
            JsonlTelemetryFileSink::new(invalid_file, 0),
            Err(TelemetryFileSinkError::InvalidLimit)
        ));
        let invalid_file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&invalid_path)
            .expect("reopen invalid-limit file");
        assert!(matches!(
            JsonlTelemetryFileSink::new(invalid_file, MAX_TELEMETRY_FILE_BYTES + 1),
            Err(TelemetryFileSinkError::InvalidLimit)
        ));
        fs::remove_file(&invalid_path).expect("remove invalid-limit file");

        let oversized_path = root.join(format!("kira-telemetry-oversized-{}-{id}.jsonl", std::process::id()));
        fs::write(&oversized_path, b"12345").expect("write oversized file");
        let oversized_file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&oversized_path)
            .expect("open oversized file");
        assert!(matches!(
            JsonlTelemetryFileSink::new(oversized_file, 4),
            Err(TelemetryFileSinkError::ExistingFileTooLarge)
        ));
        fs::remove_file(&oversized_path).expect("remove oversized file");
    }

    #[test]
    fn telemetry_jsonl_sink_reopens_valid_file_and_appends_next_record() {
        use std::fs::{self, OpenOptions};

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-reopen-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let event = |operation: &str| RuntimeEvent {
            component: "recovery".to_owned(),
            operation: operation.to_owned(),
            status: "ok".to_owned(),
            duration_ms: Some(1.0),
            trace_id: None,
            details: Vec::new(),
        };

        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create telemetry file");
        let sink = JsonlTelemetryFileSink::new(file, 4096).expect("initial sink");
        assert!(sink.record(event("first")).is_ok());
        drop(sink);

        let mut file = OpenOptions::new()
            .append(true)
            .read(true)
            .open(&path)
            .expect("reopen telemetry file");
        file.seek(SeekFrom::End(0)).expect("position telemetry handle at EOF");
        let reopened = JsonlTelemetryFileSink::new(file, 4096).expect("reopened sink");
        assert!(reopened.record(event("second")).is_ok());
        drop(reopened);

        let contents = fs::read_to_string(&path).expect("read JSONL");
        let records = contents.lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("valid JSONL record"))
            .collect::<Vec<_>>();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["operation"].as_str(), Some("first"));
        assert_eq!(records[1]["operation"].as_str(), Some("second"));
        fs::remove_file(path).expect("remove JSONL");
    }

    #[test]
    fn jsonl_telemetry_sink_fails_closed_when_file_changes_externally() {
        use std::fs::{self, OpenOptions};
        use std::io::Write;

        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-external-{}-{}.jsonl",
            std::process::id(),
            NEXT_TEST_FILE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .append(true)
            .read(true)
            .open(&path)
            .expect("create telemetry file");
        let sink = JsonlTelemetryFileSink::new(file, 1024).expect("file sink");

        let mut external = OpenOptions::new()
            .append(true)
            .open(&path)
            .expect("open external writer");
        external.write_all(b"external append\\n").expect("append externally");
        drop(external);
        let external_size = fs::metadata(&path).expect("metadata").len();

        let event = RuntimeEvent {
            component: "test".to_owned(),
            operation: "test".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        };
        assert!(sink.record(event.clone()).is_err());
        assert!(sink.record(event).is_err()); // the mismatch latches the sink closed
        drop(sink);
        assert_eq!(fs::metadata(&path).expect("metadata").len(), external_size);
        fs::remove_file(path).expect("remove telemetry file");
    }

    #[test]
    fn redacts_sensitive_detail_keys_and_bearer_tokens() {
        let event = sanitize_event(RuntimeEvent {
            component: "voice".to_owned(),
            operation: "provider_request".to_owned(),
            status: "error".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: vec![
                ("api_key".to_owned(), "sk-abcdefghijklmnopqrstuvwxyz".to_owned()),
                ("authorization".to_owned(), "Bearer abcdefghijklmnopqrstuvwxyz".to_owned()),
                ("message".to_owned(), "Authorization: Bearer token-value".to_owned()),
            ],
        });
        assert_eq!(event.details[0].1, "[REDACTED]");
        assert_eq!(event.details[1].1, "[REDACTED]");
        assert!(!event.details[2].1.contains("token-value"));
    }

    #[test]
    fn redacts_inline_provider_tokens_and_key_value_secrets() {
        let safe = safe_text(
            "api_key=abc123 api_key:split-secret access_token:xyz access_token = split-token Bearer supersecret Authorization: Bearer auth-secret sk-abcdefghijklmnopqrstuvwxyz ghp_abcdefghijklmnopqrstuvwxyz",
            1024,
        );
        assert!(!safe.contains("abc123"));
        assert!(!safe.contains("xyz"));
        assert!(!safe.contains("split-secret"));
        assert!(!safe.contains("split-token"));
        assert!(!safe.contains("auth-secret"));
        assert!(!safe.contains("supersecret"));
        assert!(!safe.contains("sk-abcdefghijklmnopqrstuvwxyz"));
        assert!(!safe.contains("ghp_abcdefghijklmnopqrstuvwxyz"));
    }

    #[test]
    fn redacts_private_paths_wrapped_in_error_punctuation() {
        let safe = safe_text(
            r#"failed to open (/home/alize/.config/kira/token.json), also [C:\Users\Alize\AppData\Local\secret]."#,
            1024,
        );
        assert!(!safe.contains("/home/alize"));
        assert!(!safe.contains("token.json"));
        assert!(!safe.contains(r#"C:\Users"#));
        assert!(!safe.contains("AppData"));
        assert!(safe.contains("[PATH_REDACTED]"));
    }

    #[test]
    fn redacts_complete_quoted_paths_with_spaces() {
        let unix = safe_text(
            r#"failed to open "/home/alize/My Documents/Kira/private/settings.json" denied"#,
            1024,
        );
        assert!(!unix.contains("/home"));
        assert!(!unix.contains("My"));
        assert!(!unix.contains("Documents"));
        assert!(!unix.contains("settings.json"));
        assert!(unix.contains("[PATH_REDACTED]"));
        assert!(unix.contains("denied"));

        let windows = safe_text(
            r#"failed to open file="C:\Users\Alize\Project Kira\private\config.json" denied"#,
            1024,
        );
        assert!(!windows.contains("Users"));
        assert!(!windows.contains("Project Kira"));
        assert!(!windows.contains("config.json"));
        assert!(windows.contains("[PATH_REDACTED]"));
        assert!(windows.contains("denied"));
    }

    #[test]
    fn redacts_quoted_and_punctuation_wrapped_provider_tokens() {
        let safe = safe_text(
            r#"provider returned "sk-abcdefghijklmnopqrstuvwxyz", ["ghp_abcdefghijklmnopqrstuvwxyz"]"#,
            1024,
        );
        assert!(!safe.contains("sk-abcdefghijklmnopqrstuvwxyz"));
        assert!(!safe.contains("ghp_abcdefghijklmnopqrstuvwxyz"));
        assert_eq!(safe.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn redacts_passphrases_cookies_and_signing_keys() {
        let safe = safe_text(
            "passphrase=ssh-passphrase cookie=session-cookie signingKey=private-signing-key encryption_key=local-encryption-key openrouter_key=router-secret provider_key=service-secret",
            1024,
        );
        for secret in ["ssh-passphrase", "session-cookie", "private-signing-key", "local-encryption-key", "router-secret", "service-secret"] {
            assert!(!safe.contains(secret));
        }
        assert!(safe.contains("passphrase=[REDACTED]"));
        assert!(safe.contains("cookie=[REDACTED]"));
        assert!(safe.contains("signingKey=[REDACTED]"));
        assert!(safe.contains("encryption_key=[REDACTED]"));
        assert!(safe.contains("openrouter_key=[REDACTED]"));
        assert!(safe.contains("provider_key=[REDACTED]"));
    }

    #[test]
    fn redacts_quoted_compact_jwt_tokens() {
        let token = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.signature1234567890";
        let safe = safe_text(&format!("provider returned \"{token}\","), 1024);
        assert!(!safe.contains(token));
        assert!(safe.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_complete_multiline_pem_key_blocks() {
        let safe = safe_text(
            "private key follows:\n-----BEGIN RSA PRIVATE KEY-----\nBASE64_PRIVATE_KEY_MATERIAL\nMORE_PRIVATE_KEY_MATERIAL\n-----END RSA PRIVATE KEY-----\nfinished",
            1024,
        );
        assert!(!safe.contains("BASE64_PRIVATE_KEY_MATERIAL"));
        assert!(!safe.contains("MORE_PRIVATE_KEY_MATERIAL"));
        assert!(safe.contains("[PEM_REDACTED]"));
        assert!(safe.contains("finished"));

        let incomplete = safe_text(
            "-----BEGIN PRIVATE KEY-----\nINCOMPLETE_PRIVATE_KEY_MATERIAL",
            1024,
        );
        assert!(!incomplete.contains("INCOMPLETE_PRIVATE_KEY_MATERIAL"));
        assert!(incomplete.contains("[PEM_REDACTED]"));
    }

    #[test]
    fn redacts_credentials_embedded_in_url_userinfo() {
        let safe = safe_text(
            "database https://alice:db-password@db.internal:5432/kira and postgres://service:sql-secret@localhost/kira",
            1024,
        );
        assert!(!safe.contains("alice"));
        assert!(!safe.contains("db-password"));
        assert!(!safe.contains("service"));
        assert!(!safe.contains("sql-secret"));
        assert_eq!(safe.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn redacts_camel_case_api_and_private_keys() {
        let safe = safe_text(
            r#"apiKey=provider-secret privateKey=signing-secret "clientApiKey":"json-secret" openrouterKey=router-secret APIKey=legacy-secret"#,
            1024,
        );
        for secret in ["provider-secret", "signing-secret", "json-secret", "router-secret", "legacy-secret"] {
            assert!(!safe.contains(secret));
        }
        assert!(safe.contains("apiKey=[REDACTED]"));
        assert!(safe.contains("privateKey=[REDACTED]"));
        assert!(safe.contains("clientApiKey=[REDACTED]"));
        assert!(safe.contains("openrouterKey=[REDACTED]"));
        assert!(safe.contains("APIKey=[REDACTED]"));
    }

    #[test]
    fn redacts_basic_authorization_credentials() {
        let safe = safe_text(
            "Authorization: Basic dXNlcjpwYXNz",
            1024,
        );
        assert!(!safe.contains("dXNlcjpwYXNz"));
        assert!(safe.contains("Authorization=[REDACTED]"));
    }

    #[test]
    fn redacts_complete_json_and_bearer_secret_values() {
        let safe = safe_text(
            r#"{"api_key":"do not leak", "password": "my secret phrase", authorization: Bearer auth-secret}"#,
            1024,
        );
        for secret in ["do", "not", "leak", "my", "secret", "phrase", "auth-secret"] {
            assert!(!safe.split_whitespace().any(|word| word.contains(secret)));
        }
        assert!(safe.contains("api_key=[REDACTED]"));
        assert!(safe.contains("password=[REDACTED]"));
        assert!(safe.contains("authorization=[REDACTED]"));
    }

    #[test]
    fn redacts_tavily_api_keys_in_unstructured_messages() {
        let key = "tvly-abcdefghijklmnopqrstuvwxyz";
        let safe = safe_text(
            &format!("search failed with credential {key}"),
            1024,
        );

        assert!(!safe.contains(key));
        assert!(safe.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_google_ai_studio_api_keys_in_unstructured_messages() {
        let key = "AIzaSyD3MOabcdefghijklmnopqrstuv";
        let safe = safe_text(
            &format!("Gemini failed key={key}; provider returned \"{key}\""),
            1024,
        );

        assert!(!safe.contains(key));
        assert_eq!(safe.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn redacts_provider_tokens_inside_arbitrary_key_value_fields() {
        let safe = safe_text(
            r#"client_header=sk-abcdefghijklmnopqrstuvwxyz "custom":"ghp_abcdefghijklmnopqrstuvwxyz""#,
            1024,
        );
        assert!(!safe.contains("sk-abcdefghijklmnopqrstuvwxyz"));
        assert!(!safe.contains("ghp_abcdefghijklmnopqrstuvwxyz"));
        assert_eq!(safe.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn redacts_additional_provider_and_cloud_access_tokens() {
        let tokens = [
            "ya29.abcdefghijklmnopqrstuvwxyz",
            "hf_abcdefghijklmnopqrstuvwxyz",
            "AKIAABCDEFGHIJKLMNOP",
            "npm_abcdefghijklmnopqrstuvwxyz",
            "pypi-abcdefghijklmnopqrstuvwxyz",
        ];
        let message = format!("cloud credentials: {}", tokens.join(" "));
        let safe = safe_text(&message, 1024);

        for token in tokens {
            assert!(!safe.contains(token), "token was not redacted: {token}");
        }
        assert_eq!(safe.matches("[REDACTED]").count(), 5);
    }

    #[test]
    fn redacts_absolute_and_relative_unix_paths_outside_known_roots() {
        let safe = safe_text(
            "failed to read /etc/kira/settings.toml; workspace ~/Kira/secrets/config.json file=../private/token.txt",
            1024,
        );
        assert!(!safe.contains("/etc/kira"));
        assert!(!safe.contains("~/Kira"));
        assert!(!safe.contains("../private"));
        assert_eq!(safe.matches("[PATH_REDACTED]").count(), 3);
    }

    #[test]
    fn telemetry_payload_is_bounded_before_entering_the_queue() {
        let event = sanitize_event(RuntimeEvent {
            component: "c".repeat(1024),
            operation: "op".repeat(1024),
            status: "status".repeat(128),
            duration_ms: None,
            trace_id: Some("trace".repeat(128)),
            details: (0..100).map(|index| (format!("field_{index}"), "v".repeat(5000))).collect(),
        });
        assert!(event.component.len() <= 128);
        assert!(event.operation.len() <= 128);
        assert!(event.status.len() <= 32);
        assert!(event.trace_id.as_ref().unwrap().len() <= 256);
        assert_eq!(event.details.len(), 32);
        assert!(event.details.iter().all(|(key, value)| key.len() <= 128 && value.len() <= 1024));
        let persian = safe_text(&"ش".repeat(300), 128);
        assert!(persian.len() <= 128);
        assert!(persian.is_char_boundary(persian.len()));
        let path_safe = safe_text(r#"A:\Project KIRA\private\token.json /home/kira/.config/secret"#, 1024);
        assert!(!path_safe.contains("private"));
        assert!(!path_safe.contains("secret"));
        let invalid_duration = sanitize_event(RuntimeEvent {
            component: "test".to_owned(),
            operation: "test".to_owned(),
            status: "ok".to_owned(),
            duration_ms: Some(f64::NAN),
            trace_id: None,
            details: Vec::new(),
        });
        assert!(invalid_duration.duration_ms.is_none());
    }

}


#[cfg(test)]
mod recent_log_reader_tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FILE: AtomicU64 = AtomicU64::new(1);

    fn event(operation: &str) -> RuntimeEvent {
        RuntimeEvent {
            component: "chat".to_owned(),
            operation: operation.to_owned(),
            status: "ok".to_owned(),
            duration_ms: Some(3.0),
            trace_id: Some("trace-test".to_owned()),
            details: vec![("result".to_owned(), "bounded".to_owned())],
        }
    }

    #[test]
    fn telemetry_reader_returns_the_requested_chronological_tail() {
        let path = std::env::temp_dir().join(format!(
            "kira-telemetry-reader-{}-{}.jsonl",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed),
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .append(true)
            .open(&path)
            .expect("create telemetry reader fixture");
        let sink = JsonlTelemetryFileSink::new(file, MAX_TELEMETRY_FILE_BYTES)
            .expect("create telemetry file sink");

        sink.record(event("first")).expect("write first event");
        sink.record(event("second")).expect("write second event");
        sink.record(event("third")).expect("write third event");

        let tail = sink.recent(2).expect("read telemetry tail");
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[0]["operation"], "second");
        assert_eq!(tail[1]["operation"], "third");

        drop(sink);
        std::fs::remove_file(path).expect("remove telemetry reader fixture");
    }
}
