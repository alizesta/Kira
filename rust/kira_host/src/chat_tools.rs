//! Native Chat tools. Read-only introspection and approved desktop actions share the
//! same Authorizer + ExecutionBroker path.
use crate::crash_evidence_file::JsonlCrashEvidenceFileSink;
use crate::device::ConsoleLog;
use crate::telemetry_file::JsonlTelemetryFileSink;
use kira_app::crash_evidence::CrashEvidence;
use kira_app::diagnostics::DiagnosticsHandle;
use kira_capability::authorize::{normalize_text, Args, AuthContext, Authorizer, Decision};
use kira_capability::broker::{Adapter, AdapterError, ExecutionBroker, Status};
use kira_capability::catalogue::{ArgSpec, ArgType, Capability, Catalogue, Permission};
use kira_chat::gateway::{ToolCall, ToolSpec};
use kira_chat::tools::{ToolPort, ToolResult};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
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
    pub conversation_id: String,
    pub run_id: String,
    pub user_text: String,
    pub cancel: Arc<AtomicBool>,
    /// Per-turn cache shared by diagnostics tool calls and the legacy explicit preflight adapter.
    pub observation_cache: ObservationCache,
    observation_plan: Arc<OnceLock<Option<ObservationPlan>>>,
}

impl ToolContext {
    /// Backward-compatible constructor for callers without conversation-scoped visual context.
    pub fn new(
        character: String,
        session: String,
        run_id: String,
        user_text: String,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self::new_for_conversation(character, session, String::new(), run_id, user_text, cancel)
    }

    pub fn new_for_conversation(
        character: String,
        session: String,
        conversation_id: String,
        run_id: String,
        user_text: String,
        cancel: Arc<AtomicBool>,
    ) -> Self {
        Self {
            character,
            session,
            conversation_id,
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
        description: format!(
            "Workspace tool {} (elevated actions need owner approval)",
            cap.id
        ),
        schema: json!({"type": "object", "properties": props, "required": required}),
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
    ToolResult {
        text: text.into(),
        is_error: true,
    }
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
        let args: Args = match serde_json::from_value(call.arguments.clone()) {
            Ok(args) => args,
            Err(_) => return err("arguments must be a JSON object"),
        };
        let mut decision = self.authorizer.authorize(&self.context, id, &args);
        if let Decision::RequireApproval { digest, .. } = &decision {
            // The owner must see which app they are approving; typed text is never echoed here.
            let target = call.arguments["app"].as_str().map(|app| {
                format!(
                    ": {}",
                    app.chars()
                        .filter(|c| !c.is_control())
                        .take(80)
                        .collect::<String>()
                )
            });
            let prompt = format!("{id} requires approval{}", target.unwrap_or_default());
            if cancel.load(Ordering::Acquire) || !(self.approve)(&prompt) {
                return err("the owner did not approve this action");
            }
            self.authorizer.grant(&self.context.session_id, digest);
            decision = self.authorizer.authorize(&self.context, id, &args);
        }
        match decision {
            Decision::Allow(auth) => {
                let result = self.broker.execute(&auth, &self.cancel);
                self.authorizer
                    .record_result(&auth, result.status == Status::Ok);
                if result.status == Status::Ok {
                    ToolResult {
                        text: result.text,
                        is_error: false,
                    }
                } else {
                    err(&format!("{:?}: {}", result.status, result.text))
                }
            }
            Decision::RequireApproval { .. } => err("approval did not resolve"),
            Decision::Deny(reason) => err(&format!("action denied: {reason:?}")),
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
            Some(Box::new(CompositeToolPort {
                ports,
                owners,
                specs,
            }))
        }
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        let guidance: Vec<String> = self
            .factories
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
        let observations: Vec<String> = self
            .factories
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
        match self
            .owners
            .get(&call.name)
            .and_then(|index| self.ports.get(*index))
        {
            Some(port) => port.execute(call, cancel),
            None => err("unknown tool"),
        }
    }
}

mod diagnostics;
#[allow(unused_imports)]
pub use diagnostics::*;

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
        let context = cancelled_context("AOne logs");
        let batch: Value = serde_json::from_str(
            &factory
                .preflight_observation(&context)
                .expect("planned sources produce a batch"),
        )
        .expect("structured evidence batch");
        let observations = batch["observations"].as_array().expect("observation array");

        assert_eq!(observations.len(), 3);
        for observation in observations {
            assert_eq!(observation["status"], "cancelled");
            assert!(
                observation.get("payload").is_none(),
                "cancelled sources must not carry data"
            );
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
        assert!(
            envelope.payload.is_none(),
            "failed reads must not carry a payload"
        );
        assert!(envelope.to_value().get("error").is_some());
    }
}
