//! Chat tools over the one capability Authorizer + ExecutionBroker (KRP-018). Chat does not get a
//! second tool system: it exposes the registered Kode capabilities to the model as native tools,
//! and every call goes through the same `CapabilityActions` the Harness engine uses, including
//! owner approval for elevated actions.
use kira_app::crash_evidence::CrashEvidence;
use kira_app::diagnostics::DiagnosticsHandle;
use kira_capability::authorize::{normalize_text, Args, AuthContext, Authorizer};
use kira_capability::broker::{Adapter, AdapterError, ExecutionBroker};
use kira_capability::catalogue::{ArgSpec, ArgType, Capability, Catalogue, Permission};
use crate::crash_evidence_file::JsonlCrashEvidenceFileSink;
use crate::device::ConsoleLog;
use kira_core::telemetry::JsonlTelemetryFileSink;
use kira_chat::gateway::{ToolCall, ToolSpec};
use kira_chat::tools::{ToolPort, ToolResult};
use kira_harness_core::engine::{ActionOutcome, ActionPort, Call};
use kira_kode::agent::CapabilityActions;
use kira_kode::capabilities::{register as register_capabilities, KodeAdapter, BACKEND};
use kira_kode::workspace::Workspace;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub struct ToolContext {
    pub character: String,
    pub session: String,
    pub run_id: String,
    pub user_text: String,
    pub cancel: Arc<AtomicBool>,
}

/// Asks the owner to approve one elevated action; returns the answer (false on silence/cancel).
pub type Approver = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub trait ToolFactory: Send + Sync {
    /// `None` = no tools for this turn (the turn then runs as plain chat).
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>>;

    /// Optional policy guidance appended to the model context for an explicitly relevant turn.
    fn system_guidance(&self, _ctx: &ToolContext) -> Option<String> {
        None
    }

    /// Execute deterministic, read-only observations required by the current user request.
    /// Implementations must use their normal capability authorization and broker path.
    fn preflight_observation(&self, _ctx: &ToolContext) -> Option<String> {
        None
    }
}

/// Kode capabilities bound to one workspace folder. Only the owner character (kira) gets tools,
/// matching who can answer `coding.approve`.
pub struct WorkspaceTools {
    workspace: PathBuf,
}

impl WorkspaceTools {
    pub fn new(workspace: PathBuf) -> Self {
        Self { workspace }
    }
}

pub(crate) fn wire_name(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect()
}

pub(crate) fn spec_for(cap: &Capability) -> ToolSpec {
    let mut props = Map::new();
    let mut required = Vec::new();
    for a in &cap.args {
        let ty = match a.ty {
            ArgType::Str => "string",
            ArgType::Int => "integer",
            ArgType::Num => "number",
            ArgType::Bool => "boolean",
        };
        let mut p = json!({"type": ty});
        if !a.allowed.is_empty() {
            p["enum"] = json!(a.allowed);
        }
        props.insert(a.name.clone(), p);
        if a.required {
            required.push(a.name.clone());
        }
    }
    ToolSpec {
        name: wire_name(&cap.id),
        description: format!("Workspace tool {} (elevated actions need owner approval)", cap.id),
        schema: json!({"type": "object", "properties": props, "required": required}),
    }
}

impl ToolFactory for WorkspaceTools {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        if ctx.character != "kira" {
            return None;
        }
        let workspace = Workspace::open(&self.workspace).ok()?;
        let mut cat = Catalogue::new();
        register_capabilities(&mut cat).ok()?;
        let mut specs = Vec::new();
        let mut names = HashMap::new();
        for cap in cat.list() {
            specs.push(spec_for(cap));
            names.insert(wire_name(&cap.id), cap.id.clone());
        }
        specs.sort_by(|a, b| a.name.cmp(&b.name));
        let mut broker = ExecutionBroker::new(Arc::new(kira_core::kernel::SystemMonotonic::new()));
        broker.register(BACKEND, Arc::new(KodeAdapter::new(workspace)));
        Some(Box::new(CapabilityToolPort {
            authorizer: Authorizer::new(cat, 1),
            broker,
            context: AuthContext {
                character_id: ctx.character,
                session_id: ctx.session,
                run_id: ctx.run_id,
                workspace: Some(self.workspace.to_string_lossy().into_owned()),
                user_text: ctx.user_text,
            },
            cancel: ctx.cancel,
            approve,
            specs,
            names,
        }))
    }
}

pub(crate) struct CapabilityToolPort {
    pub(crate) authorizer: Authorizer,
    pub(crate) broker: ExecutionBroker,
    pub(crate) context: AuthContext,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) approve: Approver,
    pub(crate) specs: Vec<ToolSpec>,
    pub(crate) names: HashMap<String, String>,
}

fn err(text: &str) -> ToolResult {
    ToolResult { text: text.into(), is_error: true }
}

impl ToolPort for CapabilityToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        self.specs.clone()
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        let Some(id) = self.names.get(&call.name) else {
            return err("unknown tool");
        };
        if !call.arguments.is_object() {
            return err("arguments must be a JSON object");
        }
        let engine_call = Call { tool: id.clone(), args: call.arguments.to_string() };
        let mut actions = CapabilityActions {
            authorizer: &self.authorizer,
            broker: &self.broker,
            context: self.context.clone(),
            cancel: Arc::clone(&self.cancel),
        };
        let mut outcome = actions.execute(&engine_call, false);
        if let ActionOutcome::NeedsConfirm { summary } = &outcome {
            if cancel.load(Ordering::SeqCst) || !(self.approve)(summary) {
                return err("the owner did not approve this action");
            }
            outcome = actions.execute(&engine_call, true);
        }
        match outcome {
            ActionOutcome::Done { ok: true, text, .. } => ToolResult { text, is_error: false },
            ActionOutcome::Done { status, text, .. } => err(&format!("{status}: {text}")),
            ActionOutcome::NeedsConfirm { .. } => err("approval did not resolve"),
            ActionOutcome::Unknown(_) => err("the outcome of this action is unknown"),
        }
    }
}

/// Combines independent tool providers into one native-tool surface without creating a second
/// execution or authorization path. Names are unique; the first provider owns a duplicate.
pub struct CompositeToolFactory {
    factories: Vec<Arc<dyn ToolFactory>>,
}

impl CompositeToolFactory {
    pub fn new(factories: Vec<Arc<dyn ToolFactory>>) -> Self {
        Self { factories }
    }
}

struct CompositeToolPort {
    ports: Vec<Box<dyn ToolPort>>,
    owners: HashMap<String, usize>,
    specs: Vec<ToolSpec>,
}

impl ToolFactory for CompositeToolFactory {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        let mut ports = Vec::new();
        let mut owners = HashMap::new();
        let mut specs = Vec::new();
        for factory in &self.factories {
            let Some(port) = factory.open(ctx.clone(), Arc::clone(&approve)) else {
                continue;
            };
            let index = ports.len();
            for spec in port.specs() {
                if owners.contains_key(&spec.name) {
                    continue;
                }
                owners.insert(spec.name.clone(), index);
                specs.push(spec);
            }
            ports.push(port);
        }
        if ports.is_empty() {
            None
        } else {
            specs.sort_by(|a, b| a.name.cmp(&b.name));
            Some(Box::new(CompositeToolPort { ports, owners, specs }))
        }
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        let guidance: Vec<String> = self.factories
            .iter()
            .filter_map(|factory| factory.system_guidance(ctx))
            .collect();
        if guidance.is_empty() {
            None
        } else {
            Some(guidance.join("\n\n"))
        }
    }

    fn preflight_observation(&self, ctx: &ToolContext) -> Option<String> {
        let observations: Vec<String> = self.factories
            .iter()
            .filter_map(|factory| factory.preflight_observation(ctx))
            .collect();
        if observations.is_empty() {
            None
        } else {
            Some(observations.join("\n\n"))
        }
    }
}

impl ToolPort for CompositeToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        self.specs.clone()
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        match self.owners.get(&call.name).and_then(|index| self.ports.get(*index)) {
            Some(port) => port.execute(call, cancel),
            None => err("unknown tool"),
        }
    }
}


const DIAGNOSTICS_BACKEND: &str = "runtime_diagnostics";
const DIAGNOSTIC_INTENT: &[&str] = &[
    "log", "logs", "diagnostic", "diagnostics", "crash", "panic", "worker",
    "worker exit", "error", "errors", "health", "debug", "freeze", "hang",
    "slow", "delay", "latency", "status", "لاگ", "خطا", "کرش", "پانیک",
    "ورکر", "خروج پردازش", "سلامت", "وضعیت", "سرویس", "فریز", "هنگ", "کندی",
    "تاخیر", "تأخیر", "تشخیص", "عیب", "گیر", "قفل",
];
const CAPABILITY_INTENT: &[&str] = &[
    "capability", "capabilities", "tool", "tools", "access", "permission",
    "self awareness", "self-awareness", "harness", "introspection", "introspect",
    "سلف آوارنس", "هارنس", "توانایی", "قابلیت", "ابزار", "دسترسی",
    "مجوز", "خودآگاهی", "خودشناسی",
];

#[derive(Default)]
struct DiagnosticsReaders {
    crash: Option<Arc<JsonlCrashEvidenceFileSink>>,
    telemetry: Option<Arc<JsonlTelemetryFileSink>>,
}

/// Shared, read-only handles for the two bounded diagnostic files opened by the Tauri host.
/// No path is exposed to the model; access stays behind the capability broker.
#[derive(Default)]
pub struct DiagnosticsFileAccess {
    readers: std::sync::RwLock<DiagnosticsReaders>,
}

impl DiagnosticsFileAccess {
    pub fn attach(
        &self,
        crash: Arc<JsonlCrashEvidenceFileSink>,
        telemetry: Arc<JsonlTelemetryFileSink>,
    ) -> Result<(), String> {
        let mut readers = self.readers.write()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?;
        readers.crash = Some(crash);
        readers.telemetry = Some(telemetry);
        Ok(())
    }

    fn crash_recent(&self, limit: usize) -> Result<Option<Vec<CrashEvidence>>, String> {
        let reader = self.readers.read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?
            .crash
            .clone();
        reader.map(|sink| sink.recent(limit)).transpose()
    }

    fn telemetry_recent(&self, limit: usize) -> Result<Option<Vec<Value>>, String> {
        let reader = self.readers.read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?
            .telemetry
            .clone();
        reader.map(|sink| sink.recent(limit)).transpose()
    }

    fn availability(&self) -> Result<(bool, bool), String> {
        let readers = self.readers.read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?;
        Ok((readers.crash.is_some(), readers.telemetry.is_some()))
    }
}

/// Read-only runtime introspection tools. They are registered for every character and use the
/// same Authorizer + ExecutionBroker as Kode; there is no direct model-to-filesystem path.
pub struct RuntimeDiagnosticsTools {
    console: Arc<ConsoleLog>,
    diagnostics: DiagnosticsHandle,
    files: Arc<DiagnosticsFileAccess>,
}

impl RuntimeDiagnosticsTools {
    pub fn new(
        console: Arc<ConsoleLog>,
        diagnostics: DiagnosticsHandle,
        files: Arc<DiagnosticsFileAccess>,
    ) -> Self {
        Self { console, diagnostics, files }
    }

    fn guidance_requested(text: &str) -> bool {
        let normalized = normalize_text(text);
        DIAGNOSTIC_INTENT.iter().chain(CAPABILITY_INTENT.iter())
            .any(|keyword| normalized.contains(&normalize_text(keyword)))
    }
}

fn register_diagnostics_capabilities(catalogue: &mut Catalogue) -> Result<(), String> {
    let read_capability = |id: &str, args: Vec<ArgSpec>, intent: &[&str], max_output: usize| {
        let mut capability = Capability::new(id, Permission::Read, DIAGNOSTICS_BACKEND);
        capability.domain = "diagnostics".to_owned();
        capability.intent_keywords = intent.iter().map(|value| (*value).to_owned()).collect();
        capability.args = args;
        capability.timeout = std::time::Duration::from_secs(8);
        capability.max_output = max_output;
        capability
    };
    let optional_int = |name: &str| ArgSpec::new(name, ArgType::Int, false);
    let mut query = ArgSpec::new("query", ArgType::Str, false);
    query.max_len = 256;
    let mut level = ArgSpec::new("level", ArgType::Str, false);
    level.allowed = ["all", "debug", "info", "warning", "error", "critical", "fatal"]
        .iter().map(|value| (*value).to_owned()).collect();

    catalogue.register(read_capability(
        "kira.runtime.capabilities", Vec::new(), CAPABILITY_INTENT, 8_000
    )).map_err(|error| format!("could not register runtime capabilities: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.console.logs", vec![optional_int("limit"), query, level], DIAGNOSTIC_INTENT, 18_000
    )).map_err(|error| format!("could not register console logs: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.diagnostics.health", Vec::new(), DIAGNOSTIC_INTENT, 18_000
    )).map_err(|error| format!("could not register health diagnostics: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.telemetry.logs", vec![optional_int("limit")], DIAGNOSTIC_INTENT, 22_000
    )).map_err(|error| format!("could not register telemetry logs: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.crash.evidence", vec![optional_int("limit")], DIAGNOSTIC_INTENT, 12_000
    )).map_err(|error| format!("could not register crash evidence: {error:?}"))?;
    Ok(())
}

struct RuntimeDiagnosticsAdapter {
    console: Arc<ConsoleLog>,
    diagnostics: DiagnosticsHandle,
    files: Arc<DiagnosticsFileAccess>,
}

fn arg_limit(args: &Args, default: usize, maximum: usize) -> usize {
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
        _cancel: &AtomicBool,
    ) -> Result<String, AdapterError> {
        let payload = match capability {
            "kira.runtime.capabilities" => {
                let (crash_available, telemetry_available) = self.files.availability()
                    .map_err(AdapterError::Failed)?;
                json!({
                    "scope": "This running Kira desktop process and its own app-data diagnostics only.",
                    "available": [
                        {"tool": "kira_console_logs", "source": "bounded in-memory command-failure console", "available": true},
                        {"tool": "kira_diagnostics_health", "source": "live Rust health probes and metrics", "available": true},
                        {"tool": "kira_telemetry_logs", "source": "diagnostics/telemetry.jsonl", "available": telemetry_available},
                        {"tool": "kira_crash_evidence", "source": "diagnostics/crash-evidence.jsonl", "available": crash_available}
                    ],
                    "not_available": [
                        "Windows Event Viewer and operating-system event logs",
                        "provider or model-server internal logs",
                        "files outside Kira's own configured diagnostics sources"
                    ]
                })
            }
            "kira.console.logs" => {
                let limit = arg_limit(args, 100, 200);
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                let level = args.get("level").and_then(Value::as_str).unwrap_or("all");
                json!({"source": "in_process_console", "entries": self.console.snapshot(limit, query, level)})
            }
            "kira.diagnostics.health" => {
                let run = self.diagnostics.check_health(None)
                    .map_err(|_| AdapterError::Failed("live health diagnostics are unavailable".to_owned()))?;
                json!({
                    "snapshot": run.snapshot,
                    "metrics": run.metrics,
                    "events": run.events
                })
            }
            "kira.telemetry.logs" => {
                let limit = arg_limit(args, 50, 100);
                let entries = self.files.telemetry_recent(limit)
                    .map_err(AdapterError::Failed)?;
                json!({
                    "source": "diagnostics/telemetry.jsonl",
                    "available": entries.is_some(),
                    "entries": entries.unwrap_or_default(),
                    "dropped_events": kira_core::telemetry::dropped_events(),
                    "sink_failures": kira_core::telemetry::sink_failures()
                })
            }
            "kira.crash.evidence" => {
                let limit = arg_limit(args, 30, 50);
                let entries = self.files.crash_recent(limit)
                    .map_err(AdapterError::Failed)?;
                json!({
                    "source": "diagnostics/crash-evidence.jsonl",
                    "available": entries.is_some(),
                    "entries": entries.unwrap_or_default()
                })
            }
            _ => return Err(AdapterError::Unavailable),
        };
        serde_json::to_string(&payload)
            .map_err(|_| AdapterError::Failed("diagnostic output could not be encoded".to_owned()))
    }
}

impl ToolFactory for RuntimeDiagnosticsTools {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        let mut catalogue = Catalogue::new();
        register_diagnostics_capabilities(&mut catalogue).ok()?;

        let mut specs = Vec::new();
        let mut names = HashMap::new();
        for capability in catalogue.list() {
            let description = match capability.id.as_str() {
                "kira.runtime.capabilities" => "Inspect Kira's actual runtime diagnostic capabilities and which local sources are available.",
                "kira.console.logs" => "Read a bounded, filtered tail of Kira's in-memory command-failure console. Read-only.",
                "kira.diagnostics.health" => "Run/read Kira's live component health probes and diagnostic metrics. Read-only.",
                "kira.telemetry.logs" => "Read a bounded tail of Kira's sanitized local telemetry JSONL file. Read-only.",
                "kira.crash.evidence" => "Read a bounded tail of Kira's metadata-only crash and worker-exit evidence JSONL file. Read-only.",
                _ => "Read-only Kira runtime diagnostic capability.",
            };
            let mut spec = spec_for(capability);
            spec.description = description.to_owned();
            names.insert(spec.name.clone(), capability.id.clone());
            specs.push(spec);
        }
        specs.sort_by(|left, right| left.name.cmp(&right.name));

        let mut broker = ExecutionBroker::new(Arc::new(kira_core::kernel::SystemMonotonic::new()));
        if !broker.register(
            DIAGNOSTICS_BACKEND,
            Arc::new(RuntimeDiagnosticsAdapter {
                console: Arc::clone(&self.console),
                diagnostics: self.diagnostics.clone(),
                files: Arc::clone(&self.files),
            }),
        ) {
            return None;
        }

        Some(Box::new(CapabilityToolPort {
            authorizer: Authorizer::new(catalogue, 2),
            broker,
            context: AuthContext {
                character_id: ctx.character,
                session_id: ctx.session,
                run_id: ctx.run_id,
                workspace: None,
                user_text: ctx.user_text,
            },
            cancel: ctx.cancel,
            approve,
            specs,
            names,
        }))
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        if !Self::guidance_requested(&ctx.user_text) {
            return None;
        }
        Some(
            "KIRA SELF-OBSERVATION RULE: When the user asks about Kira's own logs, errors, crashes, health, latency, or tool/access capabilities, inspect the relevant runtime tools before answering. For a capability/access question call kira_runtime_capabilities. For app log/error questions call kira_console_logs and kira_telemetry_logs; call kira_crash_evidence for crash or worker-exit questions; call kira_diagnostics_health for current component health. Use any verified read-only preflight observations already supplied in the context; do not repeat the same read unless fresh evidence is needed. Do not claim that Kira has no access until the relevant tools have been attempted. Base claims only on their returned records. These tools cover Kira's own local application diagnostics only; they do not read Windows Event Viewer, provider-server logs, or arbitrary machine files. If a source reports unavailable, name that exact limitation instead of making a blanket access claim."
                .to_owned(),
        )
    }

    fn preflight_observation(&self, ctx: &ToolContext) -> Option<String> {
        let normalized = normalize_text(&ctx.user_text);
        let contains_any = |keywords: &[&str]| {
            keywords.iter().any(|keyword| normalized.contains(&normalize_text(keyword)))
        };

        let mut calls: Vec<ToolCall> = Vec::new();

        // The exact request determines this small read-only set. Every call still
        // passes through the same Authorizer and ExecutionBroker as model-proposed calls.
        if contains_any(CAPABILITY_INTENT) {
            calls.push(ToolCall {
                id: "self_observation_capabilities".to_owned(),
                name: "kira_runtime_capabilities".to_owned(),
                arguments: json!({}),
            });
        }
        if contains_any(DIAGNOSTIC_INTENT) {
            calls.push(ToolCall {
                id: "self_observation_console_logs".to_owned(),
                name: "kira_console_logs".to_owned(),
                arguments: json!({"limit": 100}),
            });
            calls.push(ToolCall {
                id: "self_observation_telemetry_logs".to_owned(),
                name: "kira_telemetry_logs".to_owned(),
                arguments: json!({"limit": 50}),
            });
        }
        if contains_any(&["crash", "crashes", "panic", "worker exit", "کرش", "پانیک"]) {
            calls.push(ToolCall {
                id: "self_observation_crash_evidence".to_owned(),
                name: "kira_crash_evidence".to_owned(),
                arguments: json!({"limit": 30}),
            });
        }
        if contains_any(&["health", "status", "latency", "slow", "hang", "freeze", "سلامت", "وضعیت", "سرویس", "کندی", "تاخیر", "تأخیر", "فریز", "هنگ"]) {
            calls.push(ToolCall {
                id: "self_observation_health".to_owned(),
                name: "kira_diagnostics_health".to_owned(),
                arguments: json!({}),
            });
        }
        if calls.is_empty() {
            return None;
        }

        let port = self.open(ctx.clone(), Arc::new(|_| false))?;
        let mut observations = Vec::with_capacity(calls.len());
        for call in calls {
            if ctx.cancel.load(Ordering::SeqCst) {
                break;
            }
            let result = port.execute(&call, &ctx.cancel);
            observations.push(format!(
                "{} [{}]: {}",
                call.name,
                if result.is_error { "ERROR" } else { "OK" },
                result.text
            ));
        }

        if observations.is_empty() {
            None
        } else {
            Some(observations.join("\n\n"))
        }
    }
}


#[cfg(test)]
mod runtime_diagnostics_tool_tests {
    use super::*;
    use kira_app::diagnostics::{DiagnosticsRuntimeService, ProbeResult};
    use std::time::Duration;

    #[test]
    fn self_diagnostics_guidance_matches_persian_log_requests() {
        assert!(RuntimeDiagnosticsTools::guidance_requested(
            "از فایل های لاگت میتونی ببینی"
        ));
        assert!(RuntimeDiagnosticsTools::guidance_requested(
            "Please show me Kira's crash logs"
        ));
        assert!(RuntimeDiagnosticsTools::guidance_requested(
            "سلف آوارنس و هارنس برای چی بود؟"
        ));
        assert!(!RuntimeDiagnosticsTools::guidance_requested(
            "سلام چه خبر"
        ));
    }

    fn tool_context(user_text: &str) -> ToolContext {
        ToolContext {
            character: "kira".to_owned(),
            session: "session-diagnostics-test".to_owned(),
            run_id: "run-diagnostics-test".to_owned(),
            user_text: user_text.to_owned(),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[test]
    fn preflight_reads_persian_log_request_through_the_capability_broker() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let console = Arc::new(ConsoleLog::default());
        console.record("error", "chat.dispatch failed: internal_error");
        let factory = RuntimeDiagnosticsTools::new(
            console,
            diagnostics,
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let observations = factory.preflight_observation(
            &tool_context("از فایل های لاگت میتونی ببینی")
        ).expect("diagnostic request must produce a preflight observation");

        assert!(observations.contains("kira_console_logs [OK]"));
        assert!(observations.contains("internal_error"));
        assert!(observations.contains("kira_telemetry_logs [OK]"));
        assert!(observations.contains("\"available\":false"));

        runtime.shutdown();
    }

    #[test]
    fn preflight_reads_crash_evidence_for_worker_panic_requests() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            diagnostics,
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let observations = factory.preflight_observation(
            &tool_context("Show Kira worker panic evidence")
        ).expect("worker panic request must produce a preflight observation");

        assert!(observations.contains("kira_crash_evidence [OK]"));
        assert!(observations.contains("\"available\":false"));

        runtime.shutdown();
    }

    #[test]
    fn preflight_reports_capability_inventory_for_persian_harness_questions() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            diagnostics,
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let observations = factory.preflight_observation(
            &tool_context("سلف آوارنس و هارنس برای چی بود؟")
        ).expect("capability request must produce a preflight observation");

        assert!(observations.contains("kira_runtime_capabilities [OK]"));
        assert!(!observations.contains("kira_console_logs [OK]"));
        assert!(observations.contains("Windows Event Viewer"));

        runtime.shutdown();
    }

    #[test]
    fn chat_can_read_console_and_health_through_the_capability_broker() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        diagnostics.register_probe(
            "chat_tools_test",
            Duration::from_secs(1),
            true,
            ProbeResult::healthy,
        ).expect("register test health probe");
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let console = Arc::new(ConsoleLog::default());
        console.record("error", "chat.dispatch failed: internal_error");
        let files = Arc::new(DiagnosticsFileAccess::default());
        let factory = RuntimeDiagnosticsTools::new(console, diagnostics, files);
        let port = factory.open(
            tool_context("Please inspect the Kira logs and diagnostics"),
            Arc::new(|_| false),
        ).expect("open diagnostics tool port");

        let exposed: Vec<String> = port.specs().into_iter().map(|spec| spec.name).collect();
        assert!(exposed.contains(&"kira_console_logs".to_owned()));
        assert!(exposed.contains(&"kira_diagnostics_health".to_owned()));
        assert!(exposed.contains(&"kira_telemetry_logs".to_owned()));
        assert!(exposed.contains(&"kira_crash_evidence".to_owned()));

        let console_result = port.execute(
            &ToolCall {
                id: "console-test".to_owned(),
                name: "kira_console_logs".to_owned(),
                arguments: json!({"limit": 20}),
            },
            &AtomicBool::new(false),
        );
        assert!(!console_result.is_error);
        assert!(console_result.text.contains("internal_error"));

        let health_result = port.execute(
            &ToolCall {
                id: "health-test".to_owned(),
                name: "kira_diagnostics_health".to_owned(),
                arguments: json!({}),
            },
            &AtomicBool::new(false),
        );
        assert!(!health_result.is_error);
        assert!(health_result.text.contains("HEALTHY"));

        runtime.shutdown();
    }

    #[test]
    fn runtime_diagnostics_refuse_calls_without_current_turn_intent() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            diagnostics,
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let port = factory.open(tool_context("Hello there"), Arc::new(|_| false))
            .expect("open diagnostics tool port");
        let denied = port.execute(
            &ToolCall {
                id: "denied-test".to_owned(),
                name: "kira_console_logs".to_owned(),
                arguments: json!({}),
            },
            &AtomicBool::new(false),
        );
        assert!(denied.is_error);
        assert!(denied.text.contains("IntentRequired"));

        runtime.shutdown();
    }
}
