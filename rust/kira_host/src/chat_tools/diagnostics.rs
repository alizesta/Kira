//! Runtime diagnostics tools: Kira's read-only view of her logs, health and telemetry.
use super::*;

pub(super) const DIAGNOSTICS_BACKEND: &str = "runtime_diagnostics";
pub(super) const MAX_STARTUP_ERROR_BYTES: u64 = 16 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ObservationSource {
    CapabilityInventory,
    ConsoleLogs,
    Telemetry,
    CrashEvidence,
    Health,
    StartupError,
    WindowsEventLogs,
    ProviderLogs,
}

impl ObservationSource {
    pub(super) fn tool_call(self) -> ToolCall {
        let (id, name, arguments) = match self {
            Self::CapabilityInventory => (
                "self_observation_capabilities",
                "kira_runtime_capabilities",
                json!({}),
            ),
            Self::ConsoleLogs => (
                "self_observation_console_logs",
                "kira_console_logs",
                json!({"limit": 100}),
            ),
            Self::Telemetry => (
                "self_observation_telemetry_logs",
                "kira_telemetry_logs",
                json!({"limit": 50}),
            ),
            Self::CrashEvidence => (
                "self_observation_crash_evidence",
                "kira_crash_evidence",
                json!({"limit": 30}),
            ),
            Self::Health => (
                "self_observation_health",
                "kira_diagnostics_health",
                json!({}),
            ),
            Self::StartupError => (
                "self_observation_startup_error",
                "kira_startup_error",
                json!({}),
            ),
            Self::WindowsEventLogs => (
                "self_observation_windows_events",
                "kira_windows_event_logs",
                json!({"limit": 30}),
            ),
            Self::ProviderLogs => (
                "self_observation_provider_logs",
                "kira_provider_logs",
                json!({"limit": 16}),
            ),
        };
        ToolCall {
            id: id.to_owned(),
            name: name.to_owned(),
            arguments,
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::CapabilityInventory => "capability_inventory",
            Self::ConsoleLogs => "console_logs",
            Self::Telemetry => "telemetry",
            Self::CrashEvidence => "crash_evidence",
            Self::Health => "health",
            Self::StartupError => "startup_error",
            Self::WindowsEventLogs => "windows_event_logs",
            Self::ProviderLogs => "provider_logs",
        }
    }

    pub(super) fn coverage(self) -> Vec<&'static str> {
        match self {
            Self::CapabilityInventory => vec!["running Kira process", "registered local diagnostic capabilities"],
            Self::ConsoleLogs => vec!["bounded in-memory Kira command-failure console", "not provider/server logs"],
            Self::Telemetry => vec!["bounded Kira telemetry JSONL source", "not operating-system event logs"],
            Self::CrashEvidence => vec!["metadata-only Kira crash and worker-exit evidence", "not full crash dumps"],
            Self::Health => vec!["registered live Rust health probes and metrics", "unknown probes remain unknown"],
            Self::StartupError => vec!["fixed owner-protected %LOCALAPPDATA%/ProjectKira/diagnostics/startup-error.log (or the OS temp directory when LOCALAPPDATA is unset)", "last 16 KiB only; no arbitrary file access"],
            Self::WindowsEventLogs => vec!["Windows Event Viewer Application and System channels", "bounded recent events only; no arbitrary channels"],
            Self::ProviderLogs => vec!["local Ollama logs under %LOCALAPPDATA%/Ollama", "bounded redacted records; not hosted Google/Gemini infrastructure"],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum EvidenceStatus {
    Available,
    Partial,
    Unavailable,
    PermissionDenied,
    Cancelled,
    TimedOut,
    Failed,
}

impl EvidenceStatus {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::Partial => "partial",
            Self::Unavailable => "unavailable",
            Self::PermissionDenied => "permission_denied",
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed_out",
            Self::Failed => "failed",
        }
    }

    pub(super) fn is_error(self) -> bool {
        matches!(
            self,
            Self::PermissionDenied | Self::Cancelled | Self::TimedOut | Self::Failed
        )
    }
}

pub(super) struct EvidenceEnvelope {
    pub(super) source: &'static str,
    pub(super) observed_at_unix_ms: u64,
    pub(super) status: EvidenceStatus,
    pub(super) payload: Option<Value>,
    pub(super) error: Option<String>,
    pub(super) coverage: Vec<&'static str>,
}

impl EvidenceEnvelope {
    pub(super) fn from_result(source: ObservationSource, result: ToolResult) -> Self {
        let payload = serde_json::from_str::<Value>(&result.text)
            .unwrap_or_else(|_| Value::String(result.text.clone()));
        let unavailable = payload.get("available").and_then(Value::as_bool) == Some(false);
        let components = payload
            .pointer("/snapshot/components")
            .and_then(Value::as_array);
        let has_cancelled_probe = components.is_some_and(|items| {
            items.iter().any(|item| {
                item.get("reason_code").and_then(Value::as_str) == Some("PROBE_CANCELLED")
            })
        });
        let has_timed_out_probe = components.is_some_and(|items| {
            items.iter().any(|item| {
                item.get("reason_code").and_then(Value::as_str) == Some("PROBE_TIMEOUT")
            })
        });
        let health_partial = payload
            .get("snapshot")
            .and_then(|snapshot| snapshot.get("complete"))
            .and_then(Value::as_bool)
            == Some(false);
        let mixed_source_availability = ["channels", "providers"].iter().any(|key| {
            payload
                .get(*key)
                .and_then(Value::as_array)
                .is_some_and(|items| {
                    let has_available = items
                        .iter()
                        .any(|item| item.get("available").and_then(Value::as_bool) == Some(true));
                    let has_unavailable = items
                        .iter()
                        .any(|item| item.get("available").and_then(Value::as_bool) == Some(false));
                    has_available && has_unavailable
                })
        });
        let bounded_output = payload.get("truncated").and_then(Value::as_bool) == Some(true)
            || ["channels", "providers"].iter().any(|key| {
                payload
                    .get(*key)
                    .and_then(Value::as_array)
                    .is_some_and(|items| {
                        items.iter().any(|item| {
                            item.get("truncated").and_then(Value::as_bool) == Some(true)
                        })
                    })
            });
        let partial = health_partial || mixed_source_availability || bounded_output;
        let lower = result.text.to_ascii_lowercase();
        let status = if result.is_error {
            if lower.contains("cancel") {
                EvidenceStatus::Cancelled
            } else if lower.contains("deadline") || lower.contains("timeout") {
                EvidenceStatus::TimedOut
            } else if lower.contains("permission")
                || lower.contains("denied")
                || lower.contains("intentrequired")
                || lower.contains("scopemissing")
            {
                EvidenceStatus::PermissionDenied
            } else if lower.contains("unavailable")
                || lower.contains("not ready")
                || lower.contains("no backend available")
            {
                EvidenceStatus::Unavailable
            } else {
                EvidenceStatus::Failed
            }
        } else if unavailable {
            EvidenceStatus::Unavailable
        } else if has_cancelled_probe {
            EvidenceStatus::Cancelled
        } else if has_timed_out_probe {
            EvidenceStatus::TimedOut
        } else if partial {
            EvidenceStatus::Partial
        } else {
            EvidenceStatus::Available
        };
        let error = result.is_error.then_some(result.text);
        Self {
            source: source.name(),
            observed_at_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .min(u128::from(u64::MAX)) as u64,
            status,
            payload: (!result.is_error).then_some(payload),
            error,
            coverage: source.coverage(),
        }
    }

    pub(super) fn to_value(&self) -> Value {
        let mut value = json!({
            "schema_version": 1,
            "source": self.source,
            "observed_at_unix_ms": self.observed_at_unix_ms,
            "status": self.status.as_str(),
            "coverage": self.coverage,
        });
        if let Some(payload) = &self.payload {
            value["payload"] = payload.clone();
        }
        if let Some(error) = &self.error {
            value["error"] = Value::String(error.clone());
        }
        value
    }
}

/// Adds the same typed evidence contract and per-turn deduplication to every diagnostics call.
/// The inner port is still the existing Authorizer + ExecutionBroker implementation.
pub(super) struct RuntimeDiagnosticsToolPort {
    pub(super) inner: CapabilityToolPort,
    pub(super) sources: HashMap<String, ObservationSource>,
    pub(super) observation_cache: ObservationCache,
}

impl ToolPort for RuntimeDiagnosticsToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        self.inner.specs()
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        let Some(source) = self.sources.get(&call.name).copied() else {
            return err("unknown diagnostic source");
        };
        // Cancellation must dominate cached evidence: a prior successful read cannot
        // turn a cancelled observation into an apparent success on a later tool call.
        if cancel.load(Ordering::Acquire) || self.inner.cancel.load(Ordering::Acquire) {
            return cancelled_observation_result(source);
        }
        let cache_key = observation_cache_key(call);
        if let Ok(cache) = self.observation_cache.lock() {
            // Re-check at the cache hit boundary as cancellation may race the first check.
            if cancel.load(Ordering::Acquire) || self.inner.cancel.load(Ordering::Acquire) {
                return cancelled_observation_result(source);
            }
            if let Some(cached) = cache.get(&cache_key) {
                return ToolResult {
                    text: cached.text.clone(),
                    is_error: cached.is_error,
                };
            }
        }

        let raw_result = self.inner.execute(call, cancel);
        cache_observation_result(
            &self.observation_cache,
            &self.inner.cancel,
            source,
            cache_key,
            raw_result,
            cancel,
            || {},
        )
    }
}

#[derive(Clone, Default)]
pub(super) struct ObservationPlan {
    pub(super) sources: Vec<ObservationSource>,
}

impl ObservationPlan {
    pub(super) fn resolve(text: &str) -> Option<Self> {
        // Most turns take this cheap path: only copy/lower ASCII and scan for a small hint set.
        // Persian and English diagnostic intents then use the full normalized phrase resolver.
        let lowered = text.to_ascii_lowercase();
        const HINTS: &[&str] = &[
            "kira",
            "aone",
            "your",
            "self",
            "log",
            "error",
            "crash",
            "panic",
            "health",
            "status",
            "latency",
            "slow",
            "delay",
            "hang",
            "freeze",
            "startup",
            "telemetry",
            "metric",
            "event",
            "ollama",
            "provider",
            "gemini",
            "google",
            "ttft",
            "previous answer",
            "response time",
            "harness",
            "introspection",
            "سلف آوارنس",
            "هارنس",
            "کیرا",
            "ای\u{200c}وان",
            "ای وان",
            "خود",
            "لاگ",
            "خطا",
            "کرش",
            "پانیک",
            "سلامت",
            "وضعیت",
            "کندی",
            "تأخیر",
            "تاخیر",
            "هنگ",
            "فریز",
            "استارتاپ",
            "راه‌اندازی",
            "متریک",
            "آمار عملکرد",
            "رویداد",
            "پروایدر",
            "اولاما",
            "جمنای",
            "گوگل",
            "چقدر طول کشید",
            "پاسخ قبلی",
            "زمان پاسخ",
        ];
        if !HINTS.iter().any(|hint| lowered.contains(hint)) {
            return None;
        }

        let normalize_intent = |value: &str| {
            normalize_text(value)
                .chars()
                .map(|character| {
                    if character.is_alphanumeric() {
                        character
                    } else {
                        ' '
                    }
                })
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let normalized = normalize_intent(&lowered);
        let padded = format!(" {normalized} ");
        let contains = |terms: &[&str]| {
            terms.iter().any(|term| {
                let phrase = normalize_intent(term);
                !phrase.is_empty() && padded.contains(&format!(" {phrase} "))
            })
        };

        let self_reference = contains(&[
            "kira",
            "kira's",
            "aone",
            "aone's",
            "your own",
            "yourself",
            "your tools",
            "your logs",
            "your errors",
            "your error logs",
            "your runtime",
            "your service",
            "your capabilities",
            "your permissions",
            "کیرای",
            "کیرات",
            "کیرا",
            "ای\u{200c}وان",
            "ای وان",
            "ای\u{200c}وانِ",
            "ای\u{200c}وانت",
            "خودت",
            "لاگت",
            "خطاهات",
        ]);
        let self_awareness_question = contains(&[
            "self awareness",
            "self-awareness",
            "introspection",
            "سلف آوارنس",
            "خودآگاهی",
            "خودشناسی",
        ]);
        let remote_provider_question = self_reference
            && contains(&[
                "gemini",
                "google provider",
                "remote provider",
                "hosted provider",
                "سرور جمنای",
                "سرور گوگل",
            ]);
        let capability_question = self_awareness_question
            || remote_provider_question
            || (self_reference
                && contains(&[
                    "capability",
                    "capabilities",
                    "tool",
                    "tools",
                    "access",
                    "permission",
                    "harness",
                    "توانایی",
                    "قابلیت",
                    "ابزار",
                    "دسترسی",
                    "مجوز",
                    "هارنس",
                ]));

        let log_question = self_reference
            && contains(&[
                "log",
                "logs",
                "log file",
                "console logs",
                "error",
                "errors",
                "لاگ",
                "لاگت",
                "فایل لاگ",
                "خطا",
                "خطاهات",
            ]);
        let explicit_console = contains(&[
            "console log",
            "console logs",
            "error log",
            "errors tab",
            "error tab",
            "لاگ کنسول",
            "لاگ خطا",
            "لاگ خطاها",
            "تب خطا",
            "تب خطاها",
        ]);
        let explicit_telemetry = contains(&[
            "telemetry",
            "metrics",
            "metric",
            "متریک",
            "متریک‌ها",
            "آمار عملکرد",
        ]);
        let response_timing_question = contains(&[
            "how long did your previous answer",
            "previous answer actually take",
            "how long was your last answer",
            "how long did your last reply take",
            "چقدر طول کشید",
            "مدت پاسخ قبلی",
            "پاسخ قبلی چقدر طول کشید",
        ]) || (self_reference
            && contains(&["response time", "request latency", "ttft", "زمان پاسخ"]));
        let observation_request = self_reference
            || contains(&[
                "show",
                "read",
                "inspect",
                "check",
                "look at",
                "list",
                "fetch",
                "open",
                "بررسی کن",
                "بخوان",
                "ببین",
                "نمایش بده",
                "نشون بده",
            ]);
        let windows_event_question = observation_request
            && contains(&[
                "event viewer",
                "windows event",
                "event log",
                "application event",
                "system event",
                "رویداد ویندوز",
                "رویدادهای ویندوز",
                "ایونت ویوئر",
            ]);
        let local_provider_question = observation_request
            && contains(&[
                "ollama",
                "local provider logs",
                "provider logs",
                "provider log",
                "لاگ اولاما",
                "لاگ‌های اولاما",
                "لاگ پروایدر",
            ]);
        let crash_question = observation_request
            && contains(&[
                "crash",
                "crashes",
                "panic",
                "worker exit",
                "worker panic",
                "crash evidence",
                "کرش",
                "پانیک",
                "خروج ورکر",
                "خروج پردازش",
                "سقوط",
            ]);
        let health_question = observation_request
            && contains(&[
                "health",
                "health status",
                "status",
                "latency",
                "slow",
                "delay",
                "hang",
                "freeze",
                "سلامت",
                "وضعیت",
                "کندی",
                "تاخیر",
                "تأخیر",
                "فریز",
                "هنگ",
            ]);
        let startup_error_question = contains(&["startup-error.log", "startup error log"])
            || (self_reference
                && contains(&[
                    "startup error",
                    "startup failure",
                    "startup log",
                    "خطای راه اندازی",
                    "خطای راه‌اندازی",
                    "خطای استارتاپ",
                    "خطای شروع",
                ]));

        let mut sources = Vec::new();
        let mut add_source = |source| {
            if !sources.contains(&source) {
                sources.push(source);
            }
        };
        if capability_question {
            add_source(ObservationSource::CapabilityInventory);
        }
        // Broad logs are used only when the user did not name a narrower source.
        if (log_question || (observation_request && (explicit_console || explicit_telemetry)))
            && !startup_error_question
            && !crash_question
            && !windows_event_question
            && !local_provider_question
            && !remote_provider_question
        {
            if explicit_console {
                add_source(ObservationSource::ConsoleLogs);
            }
            if explicit_telemetry {
                add_source(ObservationSource::Telemetry);
            }
            if !explicit_console && !explicit_telemetry {
                add_source(ObservationSource::ConsoleLogs);
                add_source(ObservationSource::Telemetry);
                add_source(ObservationSource::StartupError);
            }
        }
        if startup_error_question {
            add_source(ObservationSource::StartupError);
        }
        if crash_question {
            add_source(ObservationSource::CrashEvidence);
        }
        if health_question {
            add_source(ObservationSource::Health);
        }
        if windows_event_question {
            add_source(ObservationSource::WindowsEventLogs);
        }
        if local_provider_question {
            add_source(ObservationSource::ProviderLogs);
        }
        if response_timing_question || (self_reference && explicit_telemetry) {
            add_source(ObservationSource::Telemetry);
        }
        drop(add_source);

        (!sources.is_empty()).then_some(Self { sources })
    }
}

#[derive(Default)]
pub(super) struct DiagnosticsReaders {
    pub(super) crash: Option<Arc<JsonlCrashEvidenceFileSink>>,
    pub(super) telemetry: Option<Arc<JsonlTelemetryFileSink>>,
    pub(super) startup_error: Option<Arc<Mutex<File>>>,
}

/// Shared, read-only handles for the two bounded diagnostic files opened by the Tauri host.
/// No path is exposed to the model; access stays behind the capability broker.
#[derive(Default)]
pub struct DiagnosticsFileAccess {
    pub(super) readers: std::sync::RwLock<DiagnosticsReaders>,
}

impl DiagnosticsFileAccess {
    pub fn attach(
        &self,
        crash: Arc<JsonlCrashEvidenceFileSink>,
        telemetry: Arc<JsonlTelemetryFileSink>,
        startup_error: Option<File>,
    ) -> Result<(), String> {
        let mut readers = self
            .readers
            .write()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?;
        readers.crash = Some(crash);
        readers.telemetry = Some(telemetry);
        readers.startup_error = startup_error.map(|file| Arc::new(Mutex::new(file)));
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn startup_error_recent(&self) -> Result<Option<(String, bool)>, String> {
        self.startup_error_recent_cancellable(None)
    }

    pub(super) fn startup_error_recent_cancellable(
        &self,
        cancel: Option<&AtomicBool>,
    ) -> Result<Option<(String, bool)>, String> {
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            return Err("cancelled".to_owned());
        }
        let reader = self
            .readers
            .read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?
            .startup_error
            .clone();
        let Some(reader) = reader else {
            return Ok(None);
        };
        let mut file = reader
            .lock()
            .map_err(|_| "startup diagnostics file is busy".to_owned())?;
        let length = file
            .metadata()
            .map_err(|_| "startup diagnostics file is unavailable".to_owned())?
            .len();
        let start = length.saturating_sub(MAX_STARTUP_ERROR_BYTES);
        file.seek(SeekFrom::Start(start))
            .map_err(|_| "startup diagnostics file is unavailable".to_owned())?;
        let mut bytes = Vec::with_capacity(length.saturating_sub(start) as usize);
        let mut remaining = length.saturating_sub(start).min(MAX_STARTUP_ERROR_BYTES);
        let mut buffer = [0u8; 4096];
        while remaining > 0 {
            if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
                return Err("cancelled".to_owned());
            }
            let want = (remaining as usize).min(buffer.len());
            let read = (&mut *file)
                .read(&mut buffer[..want])
                .map_err(|_| "startup diagnostics file could not be read".to_owned())?;
            if read == 0 {
                break;
            }
            bytes.extend_from_slice(&buffer[..read]);
            remaining -= read as u64;
        }
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            return Err("cancelled".to_owned());
        }
        file.seek(SeekFrom::End(0))
            .map_err(|_| "startup diagnostics file could not be repositioned".to_owned())?;
        let decoded = String::from_utf8_lossy(&bytes);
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
        let redacted_truncated = sanitized.len() > MAX_STARTUP_ERROR_BYTES as usize;
        let mut end = sanitized.len().min(MAX_STARTUP_ERROR_BYTES as usize);
        while !sanitized.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        Ok(Some((
            sanitized[..end].to_owned(),
            start > 0 || redacted_truncated,
        )))
    }

    pub(super) fn crash_recent(&self, limit: usize) -> Result<Option<Vec<CrashEvidence>>, String> {
        let reader = self
            .readers
            .read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?
            .crash
            .clone();
        reader.map(|sink| sink.recent(limit)).transpose()
    }

    pub(super) fn telemetry_recent(&self, limit: usize) -> Result<Option<Vec<Value>>, String> {
        let reader = self
            .readers
            .read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?
            .telemetry
            .clone();
        reader.map(|sink| sink.recent(limit)).transpose()
    }

    pub(super) fn availability(&self) -> Result<(bool, bool, bool), String> {
        let readers = self
            .readers
            .read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?;
        Ok((
            readers.crash.is_some(),
            readers.telemetry.is_some(),
            readers.startup_error.is_some(),
        ))
    }
}

pub(crate) fn wire_name(id: &str) -> String {
    id.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
                character
            } else {
                '_'
            }
        })
        .collect()
}

pub(super) fn is_kira_character(character: &str) -> bool {
    character == "kira"
}

/// Read-only runtime introspection tools. They use the same Authorizer + ExecutionBroker as
/// desktop actions; there is no direct model-to-filesystem path.
pub struct RuntimeDiagnosticsTools {
    pub(super) console: Arc<ConsoleLog>,
    pub(super) diagnostics: DiagnosticsHandle,
    pub(super) files: Arc<DiagnosticsFileAccess>,
    /// Read-only Self-Model view for `kira.runtime.capabilities` (SELF-10).
    pub(super) emotion: Option<kira_app::memory_emotion::EmotionHandle>,
}

impl RuntimeDiagnosticsTools {
    pub fn new(
        console: Arc<ConsoleLog>,
        diagnostics: DiagnosticsHandle,
        files: Arc<DiagnosticsFileAccess>,
    ) -> Self {
        Self {
            console,
            diagnostics,
            files,
            emotion: None,
        }
    }

    /// Let the capability inventory report the character's evidence-backed Self-Model. This
    /// is a read path only: observations never write evidence (SELF-13 and the explicit user
    /// confirmation command are the only writers).
    pub fn with_emotion(mut self, handle: kira_app::memory_emotion::EmotionHandle) -> Self {
        self.emotion = Some(handle);
        self
    }

    #[cfg(test)]
    pub(super) fn guidance_requested(text: &str) -> bool {
        ObservationPlan::resolve(text).is_some()
    }
}

pub(super) fn register_diagnostics_capabilities(catalogue: &mut Catalogue) -> Result<(), String> {
    let read_capability = |id: &str, args: Vec<ArgSpec>, max_output: usize| {
        let mut capability = Capability::new(id, Permission::Read, DIAGNOSTICS_BACKEND);
        capability.domain = "diagnostics".to_owned();
        // The catalogue is the allowlist. RuntimeDiagnosticsTools exposes only tools selected
        // by the cached per-turn ObservationPlan; execution still uses the same broker.
        capability.args = args;
        capability.timeout = std::time::Duration::from_secs(8);
        capability.max_output = max_output;
        capability
    };
    let optional_int = |name: &str| ArgSpec::new(name, ArgType::Int, false);
    let mut query = ArgSpec::new("query", ArgType::Str, false);
    query.max_len = 256;
    let mut level = ArgSpec::new("level", ArgType::Str, false);
    level.allowed = [
        "all", "debug", "info", "warning", "error", "critical", "fatal",
    ]
    .iter()
    .map(|value| (*value).to_owned())
    .collect();

    catalogue
        .register(read_capability(
            "kira.runtime.capabilities",
            Vec::new(),
            8_000,
        ))
        .map_err(|error| format!("could not register runtime capabilities: {error:?}"))?;
    catalogue
        .register(read_capability(
            "kira.console.logs",
            vec![optional_int("limit"), query, level],
            18_000,
        ))
        .map_err(|error| format!("could not register console logs: {error:?}"))?;
    catalogue
        .register(read_capability(
            "kira.diagnostics.health",
            Vec::new(),
            18_000,
        ))
        .map_err(|error| format!("could not register health diagnostics: {error:?}"))?;
    catalogue
        .register(read_capability(
            "kira.telemetry.logs",
            vec![optional_int("limit")],
            22_000,
        ))
        .map_err(|error| format!("could not register telemetry logs: {error:?}"))?;
    catalogue
        .register(read_capability(
            "kira.crash.evidence",
            vec![optional_int("limit")],
            12_000,
        ))
        .map_err(|error| format!("could not register crash evidence: {error:?}"))?;
    catalogue
        .register(read_capability("kira.startup.error", Vec::new(), 40_000))
        .map_err(|error| format!("could not register startup error diagnostics: {error:?}"))?;
    catalogue
        .register(read_capability(
            "kira.windows.event.logs",
            vec![optional_int("limit")],
            48_000,
        ))
        .map_err(|error| {
            format!("could not register Windows Event Viewer diagnostics: {error:?}")
        })?;
    catalogue
        .register(read_capability(
            "kira.provider.logs",
            vec![optional_int("limit")],
            48_000,
        ))
        .map_err(|error| format!("could not register local provider logs: {error:?}"))?;
    Ok(())
}

pub(super) struct RuntimeDiagnosticsAdapter {
    pub(super) console: Arc<ConsoleLog>,
    pub(super) diagnostics: DiagnosticsHandle,
    pub(super) files: Arc<DiagnosticsFileAccess>,
    pub(super) emotion: Option<kira_app::memory_emotion::EmotionHandle>,
    pub(super) character: String,
}

pub(super) fn ensure_not_cancelled(cancel: &AtomicBool) -> Result<(), AdapterError> {
    if cancel.load(Ordering::Acquire) {
        Err(AdapterError::Failed("cancelled".to_owned()))
    } else {
        Ok(())
    }
}

pub(super) fn arg_limit(args: &Args, default: usize, maximum: usize) -> usize {
    args.get("limit")
        .and_then(Value::as_u64)
        .map(|value| value as usize)
        .unwrap_or(default)
        .clamp(1, maximum)
}

impl Adapter for RuntimeDiagnosticsAdapter {
    fn execute(
        &self,
        capability: &str,
        args: &Args,
        cancel: &AtomicBool,
    ) -> Result<String, AdapterError> {
        ensure_not_cancelled(cancel)?;
        let payload = match capability {
            "kira.runtime.capabilities" => {
                let (crash_available, telemetry_available, startup_error_available) =
                    self.files.availability().map_err(AdapterError::Failed)?;
                // Evidence states stay distinct: verified, inferred and unknown are never merged,
                // and a missing Self-Model is reported as unavailable, not as "no capabilities".
                let self_model = match (&self.emotion, kira_core::CharacterId::new(&self.character))
                {
                    (Some(handle), Ok(id)) => match handle.view(&id) {
                        Ok(view) => json!({
                            "available": true,
                            "verified_capabilities": view.verified_capabilities,
                            "inferred_capabilities": view.inferred_capabilities,
                            "unknown_capabilities": view.unknown_capabilities,
                            "limits": view.limits,
                        }),
                        Err(_) => json!({"available": false}),
                    },
                    _ => json!({"available": false}),
                };
                json!({
                    "self_model": self_model,
                    "scope": "This running Kira process, selected Windows OS event channels, and allowlisted local provider logs.",
                    "available": [
                        {"tool": "kira_console_logs", "source": "bounded in-memory command-failure console", "available": true},
                        {"tool": "kira_diagnostics_health", "source": "live Rust health probes and metrics", "available": true},
                        {"tool": "kira_telemetry_logs", "source": "diagnostics/telemetry.jsonl", "available": telemetry_available},
                        {"tool": "kira_crash_evidence", "source": "diagnostics/crash-evidence.jsonl", "available": crash_available},
                        {"tool": "kira_startup_error", "source": "diagnostics/startup-error.log", "available": startup_error_available},
                        {"tool": "kira_windows_event_logs", "source": "Windows Event Viewer Application and System channels", "available": cfg!(windows)},
                        {"tool": "kira_provider_logs", "source": "allowlisted local Ollama logs under %LOCALAPPDATA%\\Ollama", "available": crate::external_diagnostics::local_provider_logs_available()}
                    ],
                    "not_available": [
                        "remote provider/model-server internals (for example Google/Gemini hosted infrastructure)",
                        "arbitrary files or unlisted Event Viewer channels"
                    ]
                })
            }
            "kira.console.logs" => {
                ensure_not_cancelled(cancel)?;
                let limit = arg_limit(args, 100, 200);
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                let level = args.get("level").and_then(Value::as_str).unwrap_or("all");
                let entries = self.console.snapshot(limit, query, level);
                ensure_not_cancelled(cancel)?;
                json!({"source": "in_process_console", "entries": entries})
            }
            "kira.diagnostics.health" => {
                let run = self
                    .diagnostics
                    .check_health_cancellable(None, cancel)
                    .map_err(|_| {
                        AdapterError::Failed("live health diagnostics are unavailable".to_owned())
                    })?;
                json!({
                    "snapshot": run.snapshot,
                    "metrics": run.metrics,
                    "events": run.events
                })
            }
            "kira.telemetry.logs" => {
                ensure_not_cancelled(cancel)?;
                let limit = arg_limit(args, 50, 100);
                let entries = self
                    .files
                    .telemetry_recent(limit)
                    .map_err(AdapterError::Failed)?;
                ensure_not_cancelled(cancel)?;
                json!({
                    "source": "diagnostics/telemetry.jsonl",
                    "available": entries.is_some(),
                    "entries": entries.unwrap_or_default(),
                    "dropped_events": kira_app::telemetry_runtime::dropped_events(),
                    "sink_failures": kira_app::telemetry_runtime::sink_failures()
                })
            }
            "kira.crash.evidence" => {
                ensure_not_cancelled(cancel)?;
                let limit = arg_limit(args, 30, 50);
                let entries = self
                    .files
                    .crash_recent(limit)
                    .map_err(AdapterError::Failed)?;
                ensure_not_cancelled(cancel)?;
                json!({
                    "source": "diagnostics/crash-evidence.jsonl",
                    "available": entries.is_some(),
                    "entries": entries.unwrap_or_default()
                })
            }
            "kira.startup.error" => {
                let entry = self
                    .files
                    .startup_error_recent_cancellable(Some(cancel))
                    .map_err(AdapterError::Failed)?;
                ensure_not_cancelled(cancel)?;
                let content_opt = entry.as_ref().map(|(content, _)| content.clone());
                let truncated = entry.as_ref().is_some_and(|(_, t)| *t);
                json!({
                    "source": "diagnostics/startup-error.log",
                    "available": entry.is_some(),
                    "content": content_opt,
                    "truncated": truncated
                })
            }
            "kira.windows.event.logs" => {
                let limit = arg_limit(args, 30, 50);
                crate::external_diagnostics::windows_event_logs(limit, cancel)
                    .map_err(AdapterError::Failed)?
            }
            "kira.provider.logs" => {
                let limit = arg_limit(args, 16, 48);
                crate::external_diagnostics::local_provider_logs(limit, cancel)
                    .map_err(AdapterError::Failed)?
            }
            _ => return Err(AdapterError::Unavailable),
        };
        ensure_not_cancelled(cancel)?;
        serde_json::to_string(&payload)
            .map_err(|_| AdapterError::Failed("diagnostic output could not be encoded".to_owned()))
    }
}

impl ToolFactory for RuntimeDiagnosticsTools {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        // Self-observation belongs to Kira. Ordinary turns and the other characters do not
        // receive diagnostic tools, extra system guidance, or a runtime read.
        if !is_kira_character(&ctx.character) {
            return None;
        }
        let plan = ctx.resolved_observation_plan()?;

        let mut catalogue = Catalogue::new();
        register_diagnostics_capabilities(&mut catalogue).ok()?;

        let mut specs = Vec::new();
        let mut names = HashMap::new();
        let mut sources = HashMap::new();
        for capability in catalogue.list() {
            let description = match capability.id.as_str() {
                "kira.runtime.capabilities" => "Inspect Kira's evidence-backed runtime capabilities and which local sources are available.",
                "kira.console.logs" => "Read a bounded, filtered tail of Kira's in-memory command-failure console. Read-only.",
                "kira.diagnostics.health" => "Run/read Kira's live component health probes and diagnostic metrics. Read-only.",
                "kira.telemetry.logs" => "Read Kira's bounded sanitized runtime telemetry JSONL. Use for measured request/response timing, completed chat turns, tool timings and runtime events; correlate events by trace_id. Read-only.",
                "kira.crash.evidence" => "Read a bounded tail of Kira's metadata-only crash and worker-exit evidence JSONL file. Read-only.",
                "kira.startup.error" => "Read at most 16 KiB from Tauri's fixed, owner-protected startup-error.log. Read-only.",
                "kira.windows.event.logs" => "Read recent Windows Event Viewer Application and System events through fixed, read-only channels. No arbitrary channel or command input. Read-only.",
                "kira.provider.logs" => "Read bounded, redacted local Ollama server/app/upgrade logs from the fixed %LOCALAPPDATA%\\Ollama directory. Never reads arbitrary paths or remote provider servers. Read-only.",
                _ => "Read-only Kira runtime diagnostic capability.",
            };
            let mut spec = spec_for(capability);
            spec.description = description.to_owned();
            let Some(source) = plan
                .sources
                .iter()
                .copied()
                .find(|source| source.tool_call().name == spec.name)
            else {
                continue;
            };
            names.insert(spec.name.clone(), capability.id.clone());
            sources.insert(spec.name.clone(), source);
            specs.push(spec);
        }
        if specs.is_empty() {
            return None;
        }
        specs.sort_by(|left, right| left.name.cmp(&right.name));

        let mut broker = ExecutionBroker::new(Arc::new(kira_core::kernel::SystemMonotonic::new()));
        if !broker.register(
            DIAGNOSTICS_BACKEND,
            Arc::new(RuntimeDiagnosticsAdapter {
                console: Arc::clone(&self.console),
                diagnostics: self.diagnostics.clone(),
                files: Arc::clone(&self.files),
                emotion: self.emotion.clone(),
                character: ctx.character.clone(),
            }),
        ) {
            return None;
        }

        let observation_cache = Arc::clone(&ctx.observation_cache);
        let inner = CapabilityToolPort {
            authorizer: Authorizer::new(catalogue, 2),
            broker,
            context: AuthContext {
                character_id: ctx.character,
                session_id: ctx.session,
                run_id: ctx.run_id,
                workspace: None,
                user_text: ctx.user_text,
            },
            cancel: Arc::clone(&ctx.cancel),
            approve,
            specs,
            names,
        };
        Some(Box::new(RuntimeDiagnosticsToolPort {
            inner,
            sources,
            observation_cache,
        }))
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        if !is_kira_character(&ctx.character) {
            return None;
        }
        let plan = ctx.resolved_observation_plan()?;
        let source_names = plan
            .sources
            .iter()
            .map(|source| source.name())
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "Settings has an Errors tab; kira_console_logs returns the same list, and entries starting with 'screen:' were shown to the owner on screen. Quote what it says; never guess.\n\nKIRA SELF-OBSERVATION (read-only, scoped to this turn). The only diagnostic sources exposed for this request are: {source_names}. Call only an exposed source that is needed. Each result is a schema_version 1 evidence envelope with source, observed_at_unix_ms, status, coverage, and payload or error. Interpret an empty collection with status available as a checked empty result; unavailable means the source could not be read; not-exposed means it was not checked. Preserve any payload in partial results and state its coverage/limitations. Report cancelled, timed_out, permission_denied, and failed explicitly. For telemetry, distinguish request_latency.done_ms (whole request), first_feedback_ms (first user-visible feedback), and turn_timing.duration_ms (model phase); do not invent missing clocks. Do not claim unexposed data, arbitrary files, or hosted Gemini/Google internals were inspected. This operational self-model is not evidence of consciousness or subjective experience."
        ))
    }

    fn preflight_observation(&self, ctx: &ToolContext) -> Option<String> {
        // Compatibility adapter only: the live Chat path uses the same evidence-wrapped port
        // directly through the model tool loop and does not run a separate preflight pass.
        let plan = ctx.resolved_observation_plan()?;
        let port = self.open(ctx.clone(), Arc::new(|_| false))?;
        let mut observations = Vec::with_capacity(plan.sources.len());
        for source in &plan.sources {
            let call = source.tool_call();
            let result = port.execute(&call, &ctx.cancel);
            let envelope = serde_json::from_str::<Value>(&result.text).unwrap_or_else(|_| {
                json!({
                    "schema_version": 1,
                    "source": source.name(),
                    "observed_at_unix_ms": 0,
                    "status": "failed",
                    "coverage": source.coverage(),
                    "error": "diagnostic tool returned an invalid evidence envelope"
                })
            });
            observations.push(envelope);
        }
        let plan_names: Vec<&str> = plan.sources.iter().map(|source| source.name()).collect();
        let batch = json!({
            "schema_version": 1,
            "plan": plan_names,
            "observations": observations
        });
        serde_json::to_string(&batch).ok()
    }
}

#[cfg(test)]
mod runtime_diagnostics_tool_tests;
