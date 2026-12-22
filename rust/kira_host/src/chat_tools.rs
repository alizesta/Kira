//! Native Chat tools. Kira receives the full Kode agent; its inner capability actions use the
//! same Authorizer + ExecutionBroker and owner-approval path as other Host actions.
use kira_app::crash_evidence::CrashEvidence;
use kira_app::diagnostics::DiagnosticsHandle;
use kira_capability::authorize::{normalize_text, Args, AuthContext, Authorizer};
use kira_capability::broker::{Adapter, AdapterError, ExecutionBroker};
use kira_capability::catalogue::{ArgSpec, ArgType, Capability, Catalogue, Permission};
use crate::crash_evidence_file::JsonlCrashEvidenceFileSink;
use crate::device::ConsoleLog;
use crate::kode::{discover_kira_source_root, discover_workspace_root, is_project_workspace, KodeOutcome, KodeService, KodeTask};
use crate::project::ProjectStore;
use crate::telemetry_file::JsonlTelemetryFileSink;
use kira_chat::gateway::{ToolCall, ToolSpec};
use kira_chat::tools::{ToolPort, ToolResult};
use kira_harness_core::engine::{ActionOutcome, ActionPort, Call};
use kira_kode::agent::CapabilityActions;
use kira_kode::capabilities::{register as register_capabilities, KodeAdapter, BACKEND};
use kira_kode::workspace::Workspace;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub struct CachedObservationResult {
    pub text: String,
    pub is_error: bool,
}

pub type ObservationCache = Arc<Mutex<HashMap<String, CachedObservationResult>>>;

#[derive(Clone)]
pub struct ToolContext {
    pub character: String,
    pub session: String,
    pub run_id: String,
    pub user_text: String,
    pub cancel: Arc<AtomicBool>,
    /// Per-turn cache shared by diagnostics tool calls and the legacy explicit preflight adapter.
    pub observation_cache: ObservationCache,
    observation_plan: Arc<OnceLock<Option<ObservationPlan>>>,
}

impl ToolContext {
    pub fn new(
        character: String,
        session: String,
        run_id: String,
        user_text: String,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            character,
            session,
            run_id,
            user_text,
            cancel,
            observation_cache: Arc::new(Mutex::new(HashMap::new())),
            observation_plan: Arc::new(OnceLock::new()),
        }
    }

    /// Resolve once for the lifetime of this chat turn. Cloned contexts share the same cell.
    fn resolved_observation_plan(&self) -> Option<ObservationPlan> {
        self.observation_plan
            .get_or_init(|| ObservationPlan::resolve(&self.user_text))
            .clone()
    }
}

fn observation_cache_key(call: &ToolCall) -> String {
    format!("{}:{}", call.name, call.arguments)
}

fn cancelled_observation_result(source: ObservationSource) -> ToolResult {
    let envelope = EvidenceEnvelope::from_result(source, err("cancelled"));
    ToolResult {
        text: serde_json::to_string(&envelope.to_value()).unwrap_or_else(|_| {
            "{\"schema_version\":1,\"status\":\"cancelled\",\"error\":\"cancelled\"}".to_owned()
        }),
        is_error: true,
    }
}

/// Convert a completed adapter read into cacheable evidence only if its turn is still live.
/// The callback is a zero-cost production no-op and a deterministic cancellation seam in tests.
fn cache_observation_result(
    cache: &ObservationCache,
    inner_cancel: &AtomicBool,
    source: ObservationSource,
    cache_key: String,
    raw_result: ToolResult,
    cancel: &AtomicBool,
    before_cache_insert: impl FnOnce(),
) -> ToolResult {
    if cancel.load(Ordering::Acquire) || inner_cancel.load(Ordering::Acquire) {
        return cancelled_observation_result(source);
    }
    let envelope = EvidenceEnvelope::from_result(source, raw_result);
    let result = ToolResult {
        text: serde_json::to_string(&envelope.to_value()).unwrap_or_else(|_| {
            "{\"schema_version\":1,\"status\":\"failed\",\"error\":\"evidence serialization failed\"}".to_owned()
        }),
        is_error: envelope.status.is_error(),
    };
    before_cache_insert();
    if let Ok(mut cache) = cache.lock() {
        // Cancellation may race while the adapter result is converted or while the cache lock is acquired.
        if cancel.load(Ordering::Acquire) || inner_cancel.load(Ordering::Acquire) {
            return cancelled_observation_result(source);
        }
        cache.insert(
            cache_key,
            CachedObservationResult {
                text: result.text.clone(),
                is_error: result.is_error,
            },
        );
    }
    result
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

fn is_kira_character(character: &str) -> bool {
    character == "kira"
}


fn looks_like_absolute_workspace_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    Path::new(value).is_absolute()
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/'))
        || value.starts_with("\\\\")
}

fn clean_path_candidate(value: &str) -> &str {
    value.trim().trim_matches(|ch: char| {
        matches!(ch, '"' | '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '،' | '؛' | '؟' | '!' | '.')
    })
}

fn canonical_project_path(value: &str) -> Option<PathBuf> {
    let candidate = clean_path_candidate(value);
    if candidate.is_empty() || !looks_like_absolute_workspace_path(candidate) {
        return None;
    }
    let canonical = std::fs::canonicalize(candidate).ok()?;
    (canonical.is_dir() && is_project_workspace(&canonical)).then_some(canonical)
}

/// Honor a path explicitly supplied in the user's request, including quoted paths with spaces.
/// Unquoted Windows/Unix paths are tried with progressively shorter token spans.
fn explicit_workspace_from_task(task: &str) -> Option<PathBuf> {
    let mut candidates = Vec::<String>::new();
    let quote = '"';
    let mut rest = task;
    while let Some(start) = rest.find(quote) {
        let after = &rest[start + quote.len_utf8()..];
        let Some(end) = after.find(quote) else { break };
        let value = clean_path_candidate(&after[..end]);
        if looks_like_absolute_workspace_path(value) {
            candidates.push(value.to_owned());
        }
        rest = &after[end + quote.len_utf8()..];
    }

    let words: Vec<&str> = task.split_whitespace().collect();
    for start in 0..words.len() {
        let first = clean_path_candidate(words[start]);
        if !looks_like_absolute_workspace_path(first) {
            continue;
        }
        let last = (start + 12).min(words.len().saturating_sub(1));
        for end in (start..=last).rev() {
            candidates.push(words[start..=end].join(" "));
        }
    }

    candidates.sort_by_key(|candidate| std::cmp::Reverse(candidate.len()));
    candidates.dedup();
    candidates.iter().find_map(|candidate| canonical_project_path(candidate))
}

fn is_self_inspection_request(task: &str) -> bool {
    let normalized = task.to_lowercase();
    normalized.contains("kira")
        || [
            "خودت",
            "خودتو",
            "خودش",
            "خودشو",
            "فایل های خود",
            "فایل‌های خود",
            "سورس خود",
        ]
        .iter()
        .any(|needle| normalized.contains(needle))
}

/// Match a registered project by its name in the request, without requiring that it be selected.
/// The longest unique name wins so a short generic name cannot steal a more specific match.
fn registered_workspace_named(projects: &ProjectStore, task: &str) -> Result<Option<PathBuf>, String> {
    let state = projects.list();
    let Some(entries) = state.get("projects").and_then(Value::as_array) else {
        return Ok(None);
    };
    let normalized = task.to_lowercase();
    let mut matches = Vec::<(usize, String, String)>::new();
    for entry in entries {
        let name = entry.get("name").and_then(Value::as_str).unwrap_or_default().trim();
        let path = entry.get("path").and_then(Value::as_str).unwrap_or_default().trim();
        if name.chars().count() >= 2 && !path.is_empty() && normalized.contains(&name.to_lowercase()) {
            matches.push((name.chars().count(), name.to_owned(), path.to_owned()));
        }
    }
    let Some(best_len) = matches.iter().map(|item| item.0).max() else {
        return Ok(None);
    };
    matches.retain(|item| item.0 == best_len);
    if matches.len() != 1 {
        return Err("The request matches more than one registered project; include its folder path.".to_owned());
    }
    let Some((_, name, path)) = matches.pop() else {
        return Ok(None);
    };
    let canonical = std::fs::canonicalize(&path)
        .map_err(|_| format!("The registered project folder '{name}' is unavailable."))?;
    if !canonical.is_dir() {
        return Err(format!("The registered project folder '{name}' is unavailable."));
    }
    Ok(Some(canonical))
}

fn unique_registered_workspace(projects: &ProjectStore) -> Result<Option<PathBuf>, String> {
    let state = projects.list();
    let Some(entries) = state.get("projects").and_then(Value::as_array) else {
        return Ok(None);
    };
    if entries.len() != 1 {
        return Ok(None);
    }
    let path = entries[0].get("path").and_then(Value::as_str).unwrap_or_default();
    let canonical = std::fs::canonicalize(path)
        .map_err(|_| "The only registered project folder is unavailable.".to_owned())?;
    if !canonical.is_dir() {
        return Err("The only registered project folder is unavailable.".to_owned());
    }
    Ok(Some(canonical))
}

/// The Chat agent resolves its workspace from explicit intent, project names, the existing
/// selection, or the active source checkout. Project registration is optional for this path.
fn resolve_kode_workspace(projects: &ProjectStore, task: &str) -> Result<PathBuf, String> {
    if let Some(path) = explicit_workspace_from_task(task) {
        return Ok(path);
    }
    if let Some(path) = registered_workspace_named(projects, task)? {
        return Ok(path);
    }
    if is_self_inspection_request(task) {
        return discover_kira_source_root().ok_or_else(|| {
            "Kira's source checkout could not be located from its Host build or application directory. Include its folder path in the request.".to_owned()
        });
    }
    match projects.selected_workspace() {
        Ok(path) => return Ok(path),
        Err(reason) if reason == "No project is selected" => {}
        Err(reason) => return Err(reason),
    }
    if let Some(path) = unique_registered_workspace(projects)? {
        return Ok(path);
    }
    discover_workspace_root().ok_or_else(|| {
        "No project workspace was found automatically. Include the project folder path in the request; the Projects page is not required.".to_owned()
    })
}

const KODE_AGENT_TOOL_NAME: &str = "kode_agent_run";
const MAX_KODE_TASK_BYTES: usize = 16 * 1024;
static CHAT_KODE_RUN_SEQ: AtomicU64 = AtomicU64::new(1);

/// Exposes the full Kode agent as a native tool of the Kira character's own chat turn.
/// Ren and Mika never receive this ToolPort; the Host IPC gate independently enforces the same rule.
pub struct KodeAgentTools {
    service: Arc<KodeService>,
    projects: Arc<ProjectStore>,
}

impl KodeAgentTools {
    pub fn new(service: Arc<KodeService>, projects: Arc<ProjectStore>) -> Self {
        Self { service, projects }
    }
}

struct KodeAgentToolPort {
    service: Arc<KodeService>,
    projects: Arc<ProjectStore>,
    context: ToolContext,
    approve: Approver,
}

impl ToolFactory for KodeAgentTools {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        if !is_kira_character(&ctx.character) {
            return None;
        }
        Some(Box::new(KodeAgentToolPort {
            service: Arc::clone(&self.service),
            projects: Arc::clone(&self.projects),
            context: ctx,
            approve,
        }))
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        is_kira_character(&ctx.character).then(|| {
            "For software engineering requests, use kode_agent_run to execute the task through Kode. Do not require the owner to open the Projects page or register/select a folder for ordinary Chat work: resolve an explicit folder path first, then a named registered project, an existing selection, or the active source checkout discovered from the process directory/executable. When asked to inspect Kira itself, use Kira's discovered source checkout. Inspect repositories by listing/searching and reading relevant files individually before conclusions. If no workspace can be discovered or a project name is ambiguous, report that exact workspace issue; never label it as a provider/network failure. All file/process actions still use the existing Authorizer and ExecutionBroker, and elevated actions still require owner approval. Do not claim code changes unless the tool reports completion.".to_owned()
        })
    }
}

impl ToolPort for KodeAgentToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: KODE_AGENT_TOOL_NAME.to_owned(),
            description: "Run Kode, Kira's coding agent, on a task in the project resolved from the request, current selection or active source checkout. Project registration is not required for recognized workspaces; file and command actions use the normal authorization and owner-approval flow.".to_owned(),
            schema: json!({
                "type": "object",
                "properties": {
                    "task": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_KODE_TASK_BYTES,
                        "description": "The coding task to execute in the resolved project workspace. You may include an explicit folder path; a project does not need to be registered or selected first."
                    }
                },
                "required": ["task"],
                "additionalProperties": false
            }),
        }]
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        if call.name != KODE_AGENT_TOOL_NAME {
            return err("unknown tool");
        }
        if cancel.load(Ordering::Acquire) || self.context.cancel.load(Ordering::Acquire) {
            return err("cancelled");
        }
        if !is_kira_character(&self.context.character) {
            return err("Kode is restricted to the Kira character");
        }
        let Some(task) = call.arguments.get("task").and_then(Value::as_str) else {
            return err("task must be a string");
        };
        let task = task.trim();
        if task.is_empty() {
            return err("task must not be empty");
        }
        if task.len() > MAX_KODE_TASK_BYTES {
            return err("task is too large");
        }
        let workspace = match resolve_kode_workspace(&self.projects, task) {
            Ok(path) => path,
            Err(reason) => return err(&reason),
        };
        let sequence = CHAT_KODE_RUN_SEQ.fetch_add(1, Ordering::Relaxed);
        let run_id = format!("{}_kode_{sequence}", wire_name(&self.context.run_id));
        let request = KodeTask {
            run_id,
            character: "kira".to_owned(),
            session: self.context.session.clone(),
            workspace,
            task: task.to_owned(),
            cancel: Arc::clone(&self.context.cancel),
        };
        match self.service.run_chat_workspace(&request, &mut |summary| (self.approve)(summary)) {
            KodeOutcome::Completed(output) => ToolResult { text: output, is_error: false },
            KodeOutcome::Declined => err("The owner declined a Kode action."),
            KodeOutcome::Cancelled => err("The Kode task was cancelled."),
            KodeOutcome::Failed(reason) => err(&format!("Kode failed: {reason}")),
        }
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
        if !is_kira_character(&ctx.character) {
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
            cancel: Arc::clone(&ctx.cancel),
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
        if cancel.load(Ordering::Acquire) || self.cancel.load(Ordering::Acquire) {
            return err("cancelled");
        }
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
const MAX_STARTUP_ERROR_BYTES: u64 = 16 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ObservationSource {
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
    fn tool_call(self) -> ToolCall {
        let (id, name, arguments) = match self {
            Self::CapabilityInventory => ("self_observation_capabilities", "kira_runtime_capabilities", json!({})),
            Self::ConsoleLogs => ("self_observation_console_logs", "kira_console_logs", json!({"limit": 100})),
            Self::Telemetry => ("self_observation_telemetry_logs", "kira_telemetry_logs", json!({"limit": 50})),
            Self::CrashEvidence => ("self_observation_crash_evidence", "kira_crash_evidence", json!({"limit": 30})),
            Self::Health => ("self_observation_health", "kira_diagnostics_health", json!({})),
            Self::StartupError => ("self_observation_startup_error", "kira_startup_error", json!({})),
            Self::WindowsEventLogs => ("self_observation_windows_events", "kira_windows_event_logs", json!({"limit": 30})),
            Self::ProviderLogs => ("self_observation_provider_logs", "kira_provider_logs", json!({"limit": 16})),
        };
        ToolCall { id: id.to_owned(), name: name.to_owned(), arguments }
    }

    fn name(self) -> &'static str {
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

    fn coverage(self) -> Vec<&'static str> {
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
enum EvidenceStatus {
    Available,
    Partial,
    Unavailable,
    PermissionDenied,
    Cancelled,
    TimedOut,
    Failed,
}

impl EvidenceStatus {
    fn as_str(self) -> &'static str {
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

    fn is_error(self) -> bool {
        matches!(self, Self::PermissionDenied | Self::Cancelled | Self::TimedOut | Self::Failed)
    }
}

struct EvidenceEnvelope {
    source: &'static str,
    observed_at_unix_ms: u64,
    status: EvidenceStatus,
    payload: Option<Value>,
    error: Option<String>,
    coverage: Vec<&'static str>,
}

impl EvidenceEnvelope {
    fn from_result(source: ObservationSource, result: ToolResult) -> Self {
        let payload = serde_json::from_str::<Value>(&result.text)
            .unwrap_or_else(|_| Value::String(result.text.clone()));
        let unavailable = payload.get("available").and_then(Value::as_bool) == Some(false);
        let components = payload.pointer("/snapshot/components").and_then(Value::as_array);
        let has_cancelled_probe = components.is_some_and(|items| items.iter().any(|item| {
            item.get("reason_code").and_then(Value::as_str) == Some("PROBE_CANCELLED")
        }));
        let has_timed_out_probe = components.is_some_and(|items| items.iter().any(|item| {
            item.get("reason_code").and_then(Value::as_str) == Some("PROBE_TIMEOUT")
        }));
        let health_partial = payload.get("snapshot")
            .and_then(|snapshot| snapshot.get("complete"))
            .and_then(Value::as_bool) == Some(false);
        let mixed_source_availability = ["channels", "providers"].iter().any(|key| {
            payload.get(*key).and_then(Value::as_array).is_some_and(|items| {
                let has_available = items.iter().any(|item| {
                    item.get("available").and_then(Value::as_bool) == Some(true)
                });
                let has_unavailable = items.iter().any(|item| {
                    item.get("available").and_then(Value::as_bool) == Some(false)
                });
                has_available && has_unavailable
            })
        });
        let bounded_output = payload.get("truncated").and_then(Value::as_bool) == Some(true)
            || ["channels", "providers"].iter().any(|key| {
                payload.get(*key).and_then(Value::as_array).is_some_and(|items| {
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
            observed_at_unix_ms: SystemTime::now().duration_since(UNIX_EPOCH)
                .unwrap_or_default().as_millis().min(u128::from(u64::MAX)) as u64,
            status,
            payload: (!result.is_error).then_some(payload),
            error,
            coverage: source.coverage(),
        }
    }

    fn to_value(&self) -> Value {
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
struct RuntimeDiagnosticsToolPort {
    inner: CapabilityToolPort,
    sources: HashMap<String, ObservationSource>,
    observation_cache: ObservationCache,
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
struct ObservationPlan {
    sources: Vec<ObservationSource>,
}

impl ObservationPlan {
    fn resolve(text: &str) -> Option<Self> {
        // Most turns take this cheap path: only copy/lower ASCII and scan for a small hint set.
        // Persian and English diagnostic intents then use the full normalized phrase resolver.
        let lowered = text.to_ascii_lowercase();
        const HINTS: &[&str] = &[
            "kira", "your", "self", "log", "error", "crash", "panic", "health", "status",
            "latency", "slow", "delay", "hang", "freeze", "startup", "telemetry", "metric",
            "event", "ollama", "provider", "gemini", "google", "ttft", "previous answer",
            "response time", "harness", "introspection", "سلف آوارنس", "هارنس",
            "کیرا", "خود", "لاگ", "خطا", "کرش", "پانیک", "سلامت",
            "وضعیت", "کندی", "تأخیر", "تاخیر", "هنگ", "فریز", "استارتاپ", "راه‌اندازی",
            "متریک", "آمار عملکرد", "رویداد", "پروایدر", "اولاما", "جمنای", "گوگل",
            "چقدر طول کشید", "پاسخ قبلی", "زمان پاسخ",
        ];
        if !HINTS.iter().any(|hint| lowered.contains(hint)) {
            return None;
        }

        let normalize_intent = |value: &str| {
            normalize_text(value)
                .chars()
                .map(|character| if character.is_alphanumeric() { character } else { ' ' })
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
            "kira", "kira's", "your own", "yourself", "your tools", "your logs",
            "your errors", "your error logs", "your runtime", "your service",
            "your capabilities", "your permissions",
            "کیرای", "کیرات", "کیرا", "خودت", "لاگت", "خطاهات",
        ]);
        let self_awareness_question = contains(&[
            "self awareness", "self-awareness", "introspection",
            "سلف آوارنس", "خودآگاهی", "خودشناسی",
        ]);
        let remote_provider_question = self_reference && contains(&[
            "gemini", "google provider", "remote provider", "hosted provider",
            "سرور جمنای", "سرور گوگل",
        ]);
        let capability_question = self_awareness_question
            || remote_provider_question
            || (self_reference && contains(&[
                "capability", "capabilities", "tool", "tools", "access", "permission",
                "harness", "توانایی", "قابلیت", "ابزار", "دسترسی", "مجوز", "هارنس",
            ]));

        let log_question = self_reference && contains(&[
            "log", "logs", "log file", "console logs", "error", "errors",
            "لاگ", "لاگت", "فایل لاگ", "خطا", "خطاهات",
        ]);
        let explicit_console = contains(&[
            "console log", "console logs", "error log", "errors tab", "error tab",
            "لاگ کنسول", "لاگ خطا", "لاگ خطاها", "تب خطا", "تب خطاها",
        ]);
        let explicit_telemetry = contains(&[
            "telemetry", "metrics", "metric", "متریک", "متریک‌ها", "آمار عملکرد",
        ]);
        let response_timing_question = contains(&[
            "how long did your previous answer", "previous answer actually take",
            "how long was your last answer", "how long did your last reply take",
            "چقدر طول کشید", "مدت پاسخ قبلی", "پاسخ قبلی چقدر طول کشید",
        ]) || (self_reference && contains(&[
            "response time", "request latency", "ttft", "زمان پاسخ",
        ]));
        let observation_request = self_reference || contains(&[
            "show", "read", "inspect", "check", "look at", "list", "fetch", "open",
            "بررسی کن", "بخوان", "ببین", "نمایش بده", "نشون بده",
        ]);
        let windows_event_question = observation_request && contains(&[
            "event viewer", "windows event", "event log", "application event",
            "system event", "رویداد ویندوز", "رویدادهای ویندوز", "ایونت ویوئر",
        ]);
        let local_provider_question = observation_request && contains(&[
            "ollama", "local provider logs", "provider logs", "provider log",
            "لاگ اولاما", "لاگ‌های اولاما", "لاگ پروایدر",
        ]);
        let crash_question = observation_request && contains(&[
            "crash", "crashes", "panic", "worker exit", "worker panic", "crash evidence",
            "کرش", "پانیک", "خروج ورکر", "خروج پردازش", "سقوط",
        ]);
        let health_question = observation_request && contains(&[
            "health", "health status", "status", "latency", "slow", "delay", "hang", "freeze",
            "سلامت", "وضعیت", "کندی", "تاخیر", "تأخیر", "فریز", "هنگ",
        ]);
        let startup_error_question = contains(&["startup-error.log", "startup error log"])
            || (self_reference && contains(&[
                "startup error", "startup failure", "startup log",
                "خطای راه اندازی", "خطای راه‌اندازی", "خطای استارتاپ", "خطای شروع",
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
struct DiagnosticsReaders {
    crash: Option<Arc<JsonlCrashEvidenceFileSink>>,
    telemetry: Option<Arc<JsonlTelemetryFileSink>>,
    startup_error: Option<Arc<Mutex<File>>>,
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
        startup_error: Option<File>,
    ) -> Result<(), String> {
        let mut readers = self.readers.write()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?;
        readers.crash = Some(crash);
        readers.telemetry = Some(telemetry);
        readers.startup_error = startup_error.map(|file| Arc::new(Mutex::new(file)));
        Ok(())
    }

    #[cfg(test)]
    fn startup_error_recent(&self) -> Result<Option<(String, bool)>, String> {
        self.startup_error_recent_cancellable(None)
    }

    fn startup_error_recent_cancellable(
        &self,
        cancel: Option<&AtomicBool>,
    ) -> Result<Option<(String, bool)>, String> {
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            return Err("cancelled".to_owned());
        }
        let reader = self.readers.read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?
            .startup_error
            .clone();
        let Some(reader) = reader else {
            return Ok(None);
        };
        let mut file = reader.lock()
            .map_err(|_| "startup diagnostics file is busy".to_owned())?;
        let length = file.metadata()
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
            let read = (&mut *file).read(&mut buffer[..want])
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
        let sanitized: String = redacted.chars()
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

    fn availability(&self) -> Result<(bool, bool, bool), String> {
        let readers = self.readers.read()
            .map_err(|_| "diagnostics file access is unavailable".to_owned())?;
        Ok((
            readers.crash.is_some(),
            readers.telemetry.is_some(),
            readers.startup_error.is_some(),
        ))
    }
}

/// Read-only runtime introspection tools. They are registered for every character and use the
/// same Authorizer + ExecutionBroker as Kode; there is no direct model-to-filesystem path.
pub struct RuntimeDiagnosticsTools {
    console: Arc<ConsoleLog>,
    diagnostics: DiagnosticsHandle,
    files: Arc<DiagnosticsFileAccess>,
    /// Read-only Self-Model view for `kira.runtime.capabilities` (SELF-10).
    emotion: Option<kira_app::memory_emotion::EmotionHandle>,
}

impl RuntimeDiagnosticsTools {
    pub fn new(
        console: Arc<ConsoleLog>,
        diagnostics: DiagnosticsHandle,
        files: Arc<DiagnosticsFileAccess>,
    ) -> Self {
        Self { console, diagnostics, files, emotion: None }
    }

    /// Let the capability inventory report the character's evidence-backed Self-Model. This
    /// is a read path only: observations never write evidence (SELF-13 and the explicit user
    /// confirmation command are the only writers).
    pub fn with_emotion(mut self, handle: kira_app::memory_emotion::EmotionHandle) -> Self {
        self.emotion = Some(handle);
        self
    }

    #[cfg(test)]
    fn guidance_requested(text: &str) -> bool {
        ObservationPlan::resolve(text).is_some()
    }
}

fn register_diagnostics_capabilities(catalogue: &mut Catalogue) -> Result<(), String> {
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
    level.allowed = ["all", "debug", "info", "warning", "error", "critical", "fatal"]
        .iter().map(|value| (*value).to_owned()).collect();

    catalogue.register(read_capability(
        "kira.runtime.capabilities", Vec::new(), 8_000
    )).map_err(|error| format!("could not register runtime capabilities: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.console.logs", vec![optional_int("limit"), query, level], 18_000
    )).map_err(|error| format!("could not register console logs: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.diagnostics.health", Vec::new(), 18_000
    )).map_err(|error| format!("could not register health diagnostics: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.telemetry.logs", vec![optional_int("limit")], 22_000
    )).map_err(|error| format!("could not register telemetry logs: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.crash.evidence", vec![optional_int("limit")], 12_000
    )).map_err(|error| format!("could not register crash evidence: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.startup.error", Vec::new(), 40_000
    )).map_err(|error| format!("could not register startup error diagnostics: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.windows.event.logs", vec![optional_int("limit")], 48_000
    )).map_err(|error| format!("could not register Windows Event Viewer diagnostics: {error:?}"))?;
    catalogue.register(read_capability(
        "kira.provider.logs", vec![optional_int("limit")], 48_000
    )).map_err(|error| format!("could not register local provider logs: {error:?}"))?;
    Ok(())
}

struct RuntimeDiagnosticsAdapter {
    console: Arc<ConsoleLog>,
    diagnostics: DiagnosticsHandle,
    files: Arc<DiagnosticsFileAccess>,
    emotion: Option<kira_app::memory_emotion::EmotionHandle>,
    character: String,
}

fn ensure_not_cancelled(cancel: &AtomicBool) -> Result<(), AdapterError> {
    if cancel.load(Ordering::Acquire) {
        Err(AdapterError::Failed("cancelled".to_owned()))
    } else {
        Ok(())
    }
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
        cancel: &AtomicBool,
    ) -> Result<String, AdapterError> {
        ensure_not_cancelled(cancel)?;
        let payload = match capability {
            "kira.runtime.capabilities" => {
                let (crash_available, telemetry_available, startup_error_available) = self.files.availability()
                    .map_err(AdapterError::Failed)?;
                // Evidence states stay distinct: verified, inferred and unknown are never merged,
                // and a missing Self-Model is reported as unavailable, not as "no capabilities".
                let self_model = match (&self.emotion, kira_core::CharacterId::new(&self.character)) {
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
                let run = self.diagnostics.check_health_cancellable(None, cancel)
                    .map_err(|_| AdapterError::Failed("live health diagnostics are unavailable".to_owned()))?;
                json!({
                    "snapshot": run.snapshot,
                    "metrics": run.metrics,
                    "events": run.events
                })
            }
            "kira.telemetry.logs" => {
                ensure_not_cancelled(cancel)?;
                let limit = arg_limit(args, 50, 100);
                let entries = self.files.telemetry_recent(limit)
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
                let entries = self.files.crash_recent(limit)
                    .map_err(AdapterError::Failed)?;
                ensure_not_cancelled(cancel)?;
                json!({
                    "source": "diagnostics/crash-evidence.jsonl",
                    "available": entries.is_some(),
                    "entries": entries.unwrap_or_default()
                })
            }
            "kira.startup.error" => {
                let entry = self.files.startup_error_recent_cancellable(Some(cancel))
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
    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        is_kira_character(&ctx.character).then(|| "Settings has an Errors tab; kira_console_logs returns the same list, and entries starting with 'screen:' were shown to the owner on screen. When asked about an error, read it and quote what it says; never guess.".to_owned())
    }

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
            let Some(source) = plan.sources.iter().copied()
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
        let source_names = plan.sources.iter()
            .map(|source| source.name())
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!(
            "KIRA SELF-OBSERVATION (read-only, scoped to this turn). The only diagnostic sources exposed for this request are: {source_names}. Call only an exposed source that is needed. Each result is a schema_version 1 evidence envelope with source, observed_at_unix_ms, status, coverage, and payload or error. Interpret an empty collection with status available as a checked empty result; unavailable means the source could not be read; not-exposed means it was not checked. Preserve any payload in partial results and state its coverage/limitations. Report cancelled, timed_out, permission_denied, and failed explicitly. For telemetry, distinguish request_latency.done_ms (whole request), first_feedback_ms (first user-visible feedback), and turn_timing.duration_ms (model phase); do not invent missing clocks. Do not claim unexposed data, arbitrary files, or hosted Gemini/Google internals were inspected. This operational self-model is not evidence of consciousness or subjective experience."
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
        assert_eq!(
            ObservationPlan::resolve("سلف آوارنس و هارنس برای چی بود؟")
                .map(|plan| plan.sources),
            Some(vec![ObservationSource::CapabilityInventory])
        );
        assert!(!RuntimeDiagnosticsTools::guidance_requested(
            "سلام چه خبر"
        ));
    }

    fn tool_context(user_text: &str) -> ToolContext {
        ToolContext::new(
            "kira".to_owned(),
            "session-diagnostics-test".to_owned(),
            "run-diagnostics-test".to_owned(),
            user_text.to_owned(),
            Arc::new(AtomicBool::new(false)),
        )
    }

    #[test]
    fn observation_plan_routes_only_relevant_sources_and_ignores_generic_words() {
        let plan = ObservationPlan::resolve("از فایل های لاگت میتونی ببینی")
            .expect("Persian possessive log request");
        assert_eq!(
            plan.sources,
            vec![
                ObservationSource::ConsoleLogs,
                ObservationSource::Telemetry,
                ObservationSource::StartupError,
            ]
        );

        let plan = ObservationPlan::resolve("Please show me Kira's crash logs")
            .expect("Kira crash log request");
        assert_eq!(plan.sources, vec![ObservationSource::CrashEvidence]);

        let plan = ObservationPlan::resolve("سلف آوارنس و هارنس برای چی بود؟")
            .expect("architecture question");
        assert_eq!(plan.sources, vec![ObservationSource::CapabilityInventory]);

        assert!(ObservationPlan::resolve("سلام چه خبر").is_none());
        assert!(ObservationPlan::resolve("what is the weather status").is_none());
        assert!(ObservationPlan::resolve("please explain a compiler error").is_none());
        assert!(ObservationPlan::resolve("your error is wrong").is_none());
        assert!(ObservationPlan::resolve("what are your error logs?").is_some());
        assert_eq!(
            ObservationPlan::resolve("Kira health status").map(|plan| plan.sources),
            Some(vec![ObservationSource::Health])
        );
        assert_eq!(
            ObservationPlan::resolve("Read Kira startup-error.log").map(|plan| plan.sources),
            Some(vec![ObservationSource::StartupError])
        );
        assert_eq!(
            ObservationPlan::resolve("Kira logs?").map(|plan| plan.sources),
            Some(vec![
                ObservationSource::ConsoleLogs,
                ObservationSource::Telemetry,
                ObservationSource::StartupError,
            ])
        );
        assert_eq!(
            ObservationPlan::resolve("میشه لاگ های کیرا رو ببینی؟").map(|plan| plan.sources),
            Some(vec![
                ObservationSource::ConsoleLogs,
                ObservationSource::Telemetry,
                ObservationSource::StartupError,
            ])
        );
        assert_eq!(
            ObservationPlan::resolve("Kira logs").map(|plan| plan.sources),
            Some(vec![
                ObservationSource::ConsoleLogs,
                ObservationSource::Telemetry,
                ObservationSource::StartupError,
            ])
        );
    }

    #[test]
    fn evidence_envelope_marks_unavailable_and_partial_sources_explicitly() {
        let unavailable = EvidenceEnvelope::from_result(
            ObservationSource::Telemetry,
            ToolResult {
                text: r#"{"available":false,"entries":[]}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(unavailable.status, EvidenceStatus::Unavailable);
        assert_eq!(unavailable.to_value()["source"], "telemetry");
        assert!(unavailable.to_value().get("observed_at_unix_ms").is_some());
        assert!(unavailable.to_value().get("coverage").is_some());

        let mixed_windows = EvidenceEnvelope::from_result(
            ObservationSource::WindowsEventLogs,
            ToolResult {
                text: r#"{"available":true,"channels":[{"available":true},{"available":false}]}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(mixed_windows.status, EvidenceStatus::Partial);
        assert!(mixed_windows.to_value().get("payload").is_some());

        let mixed_provider = EvidenceEnvelope::from_result(
            ObservationSource::ProviderLogs,
            ToolResult {
                text: r#"{"available":true,"providers":[{"available":true},{"available":false}]}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(mixed_provider.status, EvidenceStatus::Partial);

        let truncated = EvidenceEnvelope::from_result(
            ObservationSource::Telemetry,
            ToolResult {
                text: r#"{"available":true,"entries":[],"truncated":true}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(truncated.status, EvidenceStatus::Partial);

        let partial = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: r#"{"snapshot":{"complete":false}}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(partial.status, EvidenceStatus::Partial);

        let cancelled = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: r#"{"snapshot":{"complete":false,"components":[{"reason_code":"PROBE_CANCELLED"}]}}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(cancelled.status, EvidenceStatus::Cancelled);

        let timed_out = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: r#"{"snapshot":{"complete":false,"components":[{"reason_code":"PROBE_TIMEOUT"}]}}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(timed_out.status, EvidenceStatus::TimedOut);

        let denied = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: "IntentRequired: diagnostic intent missing".to_owned(),
                is_error: true,
            },
        );
        assert_eq!(denied.status, EvidenceStatus::PermissionDenied);

        let unavailable_error = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: "no backend available".to_owned(),
                is_error: true,
            },
        );
        assert_eq!(unavailable_error.status, EvidenceStatus::Unavailable);
    }

    #[test]
    fn startup_error_reader_returns_only_the_bounded_tail_and_marks_truncation() {
        let mut file = tempfile::tempfile().expect("temporary startup diagnostics file");
        use std::io::Write;
        let contents = vec![b'x'; (MAX_STARTUP_ERROR_BYTES as usize) + 512];
        file.write_all(&contents).expect("write bounded startup diagnostics");
        file.seek(SeekFrom::Start(0)).expect("rewind startup diagnostics");

        let files = DiagnosticsFileAccess::default();
        files.readers.write().expect("diagnostics readers lock").startup_error =
            Some(Arc::new(Mutex::new(file)));
        let (tail, truncated) = files.startup_error_recent()
            .expect("read startup diagnostics")
            .expect("startup file is attached");

        assert!(truncated);
        assert_eq!(tail.len(), MAX_STARTUP_ERROR_BYTES as usize);
        assert!(tail.bytes().all(|byte| byte == b'x'));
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
        let context = tool_context("از فایل های لاگت میتونی ببینی");
        let observations = factory.preflight_observation(&context)
            .expect("diagnostic request must produce a preflight observation");
        let batch: Value = serde_json::from_str(&observations).expect("structured evidence batch");
        let sources = batch["observations"].as_array().expect("observation array");

        assert_eq!(sources.len(), 3);
        assert_eq!(sources[0]["source"], "console_logs");
        assert_eq!(sources[0]["status"], "available");
        assert!(sources[0]["payload"].to_string().contains("internal_error"));
        assert_eq!(sources[1]["source"], "telemetry");
        assert_eq!(sources[1]["status"], "unavailable");
        assert_eq!(sources[1]["payload"]["available"], false);
        assert_eq!(sources[2]["source"], "startup_error");
        assert_eq!(sources[2]["status"], "unavailable");
        assert_eq!(sources[2]["payload"]["available"], false);

        // A subsequent model tool call with identical arguments reuses the preflight evidence.
        let port = factory.open(context.clone(), Arc::new(|_| false))
            .expect("open cached diagnostic tool port");
        let cached = port.execute(
            &ToolCall {
                id: "same-console-read".to_owned(),
                name: "kira_console_logs".to_owned(),
                arguments: json!({"limit": 100}),
            },
            &context.cancel,
        );
        let cached_envelope: Value = serde_json::from_str(&cached.text)
            .expect("cached result remains an evidence envelope");
        assert!(!cached.is_error);
        assert_eq!(cached_envelope["source"], "console_logs");

        // A cancelled turn must never replay the earlier successful cached observation.
        context.cancel.store(true, Ordering::Release);
        let cancelled = port.execute(
            &ToolCall {
                id: "cancelled-console-read".to_owned(),
                name: "kira_console_logs".to_owned(),
                arguments: json!({"limit": 100}),
            },
            &context.cancel,
        );
        let cancelled_envelope: Value = serde_json::from_str(&cancelled.text)
            .expect("cancelled result remains an evidence envelope");
        assert!(cancelled.is_error);
        assert_eq!(cancelled_envelope["status"], "cancelled");
        assert!(cancelled_envelope.get("payload").is_none());

        runtime.shutdown();
    }

    #[test]
    fn cancellation_after_diagnostic_execution_does_not_cache_success() {
        let cache: ObservationCache = Arc::new(Mutex::new(HashMap::new()));
        let inner_cancel = AtomicBool::new(false);
        let turn_cancel = AtomicBool::new(true);
        let raw_result = ToolResult {
            text: json!({"entries": ["late success"]}).to_string(),
            is_error: false,
        };

        let result = cache_observation_result(
            &cache,
            &inner_cancel,
            ObservationSource::ConsoleLogs,
            "kira_console_logs:{}:late".to_owned(),
            raw_result,
            &turn_cancel,
            || {},
        );
        let envelope: Value = serde_json::from_str(&result.text).expect("cancelled evidence envelope");
        assert!(result.is_error);
        assert_eq!(envelope["status"], "cancelled");
        assert!(envelope.get("payload").is_none());
        assert!(cache.lock().expect("observation cache").is_empty());
    }

    #[test]
    fn cancellation_at_cache_insert_boundary_does_not_cache_success() {
        let cache: ObservationCache = Arc::new(Mutex::new(HashMap::new()));
        let inner_cancel = AtomicBool::new(false);
        let turn_cancel = AtomicBool::new(false);
        let raw_result = ToolResult {
            text: json!({"entries": ["late success"]}).to_string(),
            is_error: false,
        };

        let result = cache_observation_result(
            &cache,
            &inner_cancel,
            ObservationSource::ConsoleLogs,
            "kira_console_logs:{}:insert-race".to_owned(),
            raw_result,
            &turn_cancel,
            || { turn_cancel.store(true, Ordering::Release); },
        );
        let envelope: Value = serde_json::from_str(&result.text).expect("cancelled evidence envelope");
        assert!(result.is_error);
        assert_eq!(envelope["status"], "cancelled");
        assert!(envelope.get("payload").is_none());
        assert!(cache.lock().expect("observation cache").is_empty());
    }

    #[test]
    fn preflight_reads_only_the_fixed_bounded_startup_error_source() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let mut file = tempfile::tempfile().expect("startup diagnostics file");
        use std::io::Write;
        file.write_all(b"startup failure at 2026-12-15T08:57:51Z\nerror: host failed\napi_key: super-secret-value\n")
            .expect("write startup fixture");
        file.seek(SeekFrom::Start(0)).expect("rewind startup fixture");

        let files = Arc::new(DiagnosticsFileAccess::default());
        files.readers.write().expect("diagnostics readers lock").startup_error =
            Some(Arc::new(Mutex::new(file)));
        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            diagnostics,
            files.clone(),
        );

        let context = tool_context("Read Kira startup-error.log");
        let observations = factory.preflight_observation(&context)
            .expect("startup log request must produce an observation");
        let batch: Value = serde_json::from_str(&observations).expect("structured evidence batch");
        let sources = batch["observations"].as_array().expect("observation array");

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["source"], "startup_error");
        assert_eq!(sources[0]["status"], "available");
        // Payload is a JSON string (serialized ToolResult.text), extract content from it
        let content = match &sources[0]["payload"] {
            Value::String(s) => s.to_owned(),
            Value::Object(_) => sources[0]["payload"]["content"].as_str().expect("content in object payload").to_owned(),
            other => panic!("unexpected payload type: {:?}", other),
        };
        assert!(content.contains("host failed"));
        assert!(!content.contains("super-secret-value"));
        assert!(content.contains("[REDACTED]"));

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
        let batch: Value = serde_json::from_str(&observations).expect("structured evidence batch");
        let sources = batch["observations"].as_array().expect("observation array");

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["source"], "crash_evidence");
        assert_eq!(sources[0]["status"], "unavailable");
        assert_eq!(sources[0]["payload"]["available"], false);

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
        let batch: Value = serde_json::from_str(&observations).expect("structured evidence batch");
        let sources = batch["observations"].as_array().expect("observation array");

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["source"], "capability_inventory");
        assert_eq!(sources[0]["status"], "available");
        assert!(sources[0]["payload"].to_string().contains("Windows Event Viewer"));

        runtime.shutdown();
    }

    #[test]
    fn capability_inventory_reports_the_self_model_only_when_attached_and_never_writes() {
        use kira_app::memory_emotion::MemoryEmotionServices;
        use kira_emotional_engine::CharacterProfile as EmotionProfile;
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");
        let question = "سلف آوارنس و هارنس برای چی بود؟";
        let files = || Arc::new(DiagnosticsFileAccess::default());

        // Without an Emotion handle the Self-Model is reported unavailable, not empty.
        let bare = RuntimeDiagnosticsTools::new(Arc::new(ConsoleLog::default()), diagnostics.clone(), files());
        let bare_out: Value = serde_json::from_str(
            &bare.preflight_observation(&tool_context(question)).expect("preflight"),
        )
        .expect("json");
        assert_eq!(bare_out["observations"][0]["payload"]["self_model"]["available"], false);

        let directory = std::env::temp_dir().join(format!("kira-self10-{}", std::process::id()));
        let kira = kira_core::CharacterId::new("kira").unwrap();
        let emotion_directory = directory.join("emotion");
        let checkpoint_store = Arc::new(
            crate::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
                emotion_directory.clone(),
            ),
        );
        let services = MemoryEmotionServices::new(
            checkpoint_store,
            emotion_directory,
            directory.join("memory"),
            vec![EmotionProfile {
                id: kira.clone(),
                display_name: "Kira".to_owned(),
                identity_version: 1,
                baseline_traits: kira_emotional_engine::learning::DEFAULT_BASELINE
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), *value))
                    .collect(),
            }],
            Arc::new(kira_core::kernel::ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, emotion, _memory) = services.register_into(kira_app::RuntimeBuilder::new());
        let mut emotion_runtime = builder.build().unwrap();
        emotion_runtime.start().unwrap();

        let wired = RuntimeDiagnosticsTools::new(Arc::new(ConsoleLog::default()), diagnostics, files())
            .with_emotion(emotion.clone());
        let read = || -> Value {
            serde_json::from_str(
                &wired.preflight_observation(&tool_context(question)).expect("preflight"),
            )
            .expect("json")
        };
        let before = read();
        let model = &before["observations"][0]["payload"]["self_model"];
        assert_eq!(model["available"], true, "{before}");
        assert!(!model.to_string().contains("\"probe_tool\""));

        emotion
            .observe_tool_evidence(
                &kira,
                r#"[{"status":"ok","tool":"probe_tool","capability":"probe_tool","confidence":0.9}]"#,
                None,
            )
            .unwrap();
        let after = read();
        assert!(
            after["observations"][0]["payload"]["self_model"].to_string().contains("\"probe_tool\""),
            "recorded evidence must show in the inventory: {after}"
        );
        // Reading the inventory twice changed nothing: it is read-only.
        assert_eq!(after["observations"][0]["payload"]["self_model"], read()["observations"][0]["payload"]["self_model"]);

        emotion_runtime.shutdown();
        runtime.shutdown();
        let _ = std::fs::remove_dir_all(directory);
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
            tool_context("Please inspect the Kira logs and health"),
            Arc::new(|_| false),
        ).expect("open selected diagnostics tool port");

        let exposed: Vec<String> = port.specs().into_iter().map(|spec| spec.name).collect();
        assert!(exposed.contains(&"kira_console_logs".to_owned()));
        assert!(exposed.contains(&"kira_diagnostics_health".to_owned()));
        assert!(exposed.contains(&"kira_telemetry_logs".to_owned()));
        assert!(exposed.contains(&"kira_startup_error".to_owned()));
        assert!(!exposed.contains(&"kira_crash_evidence".to_owned()));
        assert!(!exposed.contains(&"kira_windows_event_logs".to_owned()));
        assert!(!exposed.contains(&"kira_provider_logs".to_owned()));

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
    fn regular_chat_does_not_open_or_inject_self_observation() {
        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            kira_app::diagnostics::DiagnosticsRuntimeService::new().handle(),
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let context = tool_context("سلام، چه خبر؟");

        assert!(factory.system_guidance(&context).is_none());
        assert!(factory.open(context, Arc::new(|_| false)).is_none());
    }

    #[test]
    fn observation_guidance_overhead_reports_p50_p95_p99() {
        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            kira_app::diagnostics::DiagnosticsRuntimeService::new().handle(),
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let measure = |text: &str| {
            let mut samples = Vec::with_capacity(1_000);
            for _ in 0..1_000 {
                let context = tool_context(text);
                let started = std::time::Instant::now();
                let guidance = factory.system_guidance(&context);
                std::hint::black_box(guidance);
                samples.push(started.elapsed().as_nanos());
            }
            samples.sort_unstable();
            let percentile = |p: usize| samples[((samples.len() - 1) * p).div_ceil(100)];
            (percentile(50), percentile(95), percentile(99))
        };
        let measure_intent = |text: &str| {
            let mut samples = Vec::with_capacity(1_000);
            for _ in 0..1_000 {
                let started = std::time::Instant::now();
                std::hint::black_box(ObservationPlan::resolve(text));
                samples.push(started.elapsed().as_nanos());
            }
            samples.sort_unstable();
            let percentile = |p: usize| samples[((samples.len() - 1) * p).div_ceil(100)];
            (percentile(50), percentile(95), percentile(99))
        };

        let ordinary_text = "سلام، چه خبر؟";
        let diagnostic_text = "Please inspect Kira's crash logs";
        let ordinary = measure(ordinary_text);
        let diagnostic = measure(diagnostic_text);
        let ordinary_intent = measure_intent(ordinary_text);
        let diagnostic_intent = measure_intent(diagnostic_text);
        assert!(ObservationPlan::resolve(ordinary_text).is_none());
        assert!(ObservationPlan::resolve(diagnostic_text).is_some());
        eprintln!(
            "BUG-044 observation overhead (ns): guidance ordinary p50/p95/p99={ordinary:?}; diagnostic={diagnostic:?}; intent ordinary={ordinary_intent:?}; diagnostic={diagnostic_intent:?}"
        );
        for samples in [ordinary, diagnostic, ordinary_intent, diagnostic_intent] {
            assert!(samples.0 <= samples.1 && samples.1 <= samples.2);
        }
    }

    #[test]
    fn observation_intent_selects_only_relevant_sources() {
        let source_names = |text: &str| {
            ObservationPlan::resolve(text)
                .map(|plan| plan.sources.into_iter().map(ObservationSource::name).collect::<Vec<_>>())
                .unwrap_or_default()
        };

        assert_eq!(source_names("Please show me Kira's crash logs"), vec!["crash_evidence"]);
        assert_eq!(source_names("How long did your previous answer actually take?"), vec!["telemetry"]);
        assert_eq!(source_names("Kira Windows Event Viewer logs"), vec!["windows_event_logs"]);
        assert_eq!(source_names("Show Windows Event Viewer logs"), vec!["windows_event_logs"]);
        assert_eq!(source_names("Kira Ollama logs"), vec!["provider_logs"]);
        assert_eq!(source_names("Check Ollama logs"), vec!["provider_logs"]);
        assert!(source_names("What is Windows Event Viewer?").is_empty());
        assert_eq!(source_names("Kira Gemini server logs"), vec!["capability_inventory"]);
        assert_eq!(source_names("خودآگاهی کیرا را بررسی کن"), vec!["capability_inventory"]);
        assert!(source_names("مفهوم لاگ در نرم‌افزار چیست؟").is_empty());
        assert!(source_names("سلام، چه خبر؟").is_empty());

        let context = tool_context("Please show me Kira's crash logs");
        let clone = context.clone();
        assert!(Arc::ptr_eq(&context.observation_plan, &clone.observation_plan));
        assert_eq!(
            context.resolved_observation_plan().map(|plan| plan.sources),
            clone.resolved_observation_plan().map(|plan| plan.sources),
        );
    }

    #[test]
    fn runtime_evidence_tools_are_scoped_wrapped_and_deduplicated() {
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
        let context = tool_context("How long did your previous answer actually take?");
        let guidance = factory.system_guidance(&context).expect("runtime reasoning policy");
        assert!(guidance.contains("done_ms"));
        assert!(guidance.contains("schema_version 1"));
        assert!(guidance.contains("telemetry"));

        let port = factory.open(context, Arc::new(|_| false))
            .expect("the explicit timing intent should expose telemetry");
        let exposed: Vec<String> = port.specs().into_iter().map(|spec| spec.name).collect();
        assert_eq!(exposed, vec!["kira_telemetry_logs"]);

        let call = ToolCall {
            id: "model-selected-telemetry".to_owned(),
            name: "kira_telemetry_logs".to_owned(),
            arguments: json!({"limit": 4}),
        };
        let result = port.execute(&call, &AtomicBool::new(false));
        assert!(!result.is_error, "an unavailable source is a valid evidence result: {}", result.text);
        let envelope: Value = serde_json::from_str(&result.text).expect("evidence envelope JSON");
        assert_eq!(envelope["schema_version"], 1);
        assert_eq!(envelope["source"], "telemetry");
        assert_eq!(envelope["status"], "unavailable");
        assert!(envelope["observed_at_unix_ms"].as_u64().unwrap_or_default() > 0);
        assert!(envelope["coverage"].as_array().is_some_and(|coverage| !coverage.is_empty()));
        assert_eq!(envelope["payload"]["available"], false);

        let repeated = port.execute(&call, &AtomicBool::new(false));
        assert_eq!(repeated.text, result.text, "same-turn repeated reads must reuse their evidence");

        runtime.shutdown();
    }

    #[test]
    fn intent_resolution_latency_reports_p50_p95_p99() {
        for (label, text) in [
            ("ordinary", "سلام، چه خبر؟"),
            ("diagnostic", "Please inspect Kira logs and health"),
        ] {
            let mut samples = Vec::with_capacity(128);
            for _ in 0..128 {
                let started = std::time::Instant::now();
                let resolved = ObservationPlan::resolve(text);
                std::hint::black_box(&resolved);
                samples.push(started.elapsed().as_nanos());
            }
            samples.sort_unstable();
            let percentile = |value: usize| samples[(samples.len() - 1) * value / 100];
            println!(
                "self_observation.intent_resolve.{label}: p50={}ns p95={}ns p99={}ns",
                percentile(50),
                percentile(95),
                percentile(99),
            );
        }
    }
}

#[cfg(test)]
mod observation_cancellation_tests {
    use super::*;

    fn cancelled_context(user_text: &str) -> ToolContext {
        ToolContext::new(
            "kira".to_owned(),
            "session-cancel-test".to_owned(),
            "run-cancel-test".to_owned(),
            user_text.to_owned(),
            Arc::new(AtomicBool::new(true)),
        )
    }

    #[test]
    fn cancelled_turn_marks_every_planned_source_cancelled_without_reading() {
        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            kira_app::diagnostics::DiagnosticsRuntimeService::new().handle(),
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let context = cancelled_context("Kira logs");
        let batch: Value = serde_json::from_str(
            &factory.preflight_observation(&context).expect("planned sources produce a batch"),
        )
        .expect("structured evidence batch");
        let observations = batch["observations"].as_array().expect("observation array");

        assert_eq!(observations.len(), 3);
        for observation in observations {
            assert_eq!(observation["status"], "cancelled");
            assert!(observation.get("payload").is_none(), "cancelled sources must not carry data");
        }
    }

    #[test]
    fn cancelled_startup_error_read_stops_before_touching_the_file() {
        let files = DiagnosticsFileAccess::default();
        let cancel = AtomicBool::new(true);
        let result = files.startup_error_recent_cancellable(Some(&cancel));
        assert_eq!(result.unwrap_err(), "cancelled");
    }

    #[test]
    fn deadline_and_timeout_text_map_to_timed_out_evidence() {
        let envelope = EvidenceEnvelope::from_result(
            ObservationSource::ConsoleLogs,
            ToolResult {
                text: "deadline exceeded while reading console".to_owned(),
                is_error: true,
            },
        );
        assert_eq!(envelope.status, EvidenceStatus::TimedOut);
        assert!(envelope.payload.is_none(), "failed reads must not carry a payload");
        assert!(envelope.to_value().get("error").is_some());
    }
}

#[cfg(test)]
mod kode_agent_scope_tests {
    use super::{explicit_workspace_from_task, is_kira_character, registered_workspace_named, resolve_kode_workspace};
    use crate::project::ProjectStore;

    #[test]
    fn only_kira_receives_the_kode_agent_tool_surface() {
        assert!(is_kira_character("kira"));
        assert!(!is_kira_character("ren"));
        assert!(!is_kira_character("mika"));
        assert!(!is_kira_character("unknown"));
    }

    #[test]
    fn explicit_absolute_project_path_is_resolved_without_registration() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("Project With Spaces");
        std::fs::create_dir_all(project.join(".git")).unwrap();
        let task = format!("در این پروژه کار کن: \"{}\"", project.display());
        assert_eq!(explicit_workspace_from_task(&task), Some(std::fs::canonicalize(project).unwrap()));
    }

    #[test]
    fn project_name_resolves_even_when_that_project_is_not_selected() {
        let data = tempfile::tempdir().unwrap();
        let alpha = data.path().join("alpha");
        let beta = data.path().join("beta");
        std::fs::create_dir_all(&alpha).unwrap();
        std::fs::create_dir_all(&beta).unwrap();
        let projects = ProjectStore::open(data.path()).unwrap();
        let first = projects.add(alpha.to_str().unwrap(), Some("Alpha workspace")).unwrap();
        projects.add(beta.to_str().unwrap(), Some("Beta workspace")).unwrap();
        let first_id = first["project"]["id"].as_str().unwrap();
        projects.remove(first_id).unwrap();

        let resolved = registered_workspace_named(&projects, "روی Beta workspace کار کن")
            .unwrap()
            .expect("named registered project should resolve");
        assert_eq!(resolved, std::fs::canonicalize(beta).unwrap());
        assert!(resolve_kode_workspace(&projects, "روی Beta workspace کار کن").is_ok());
    }
}
