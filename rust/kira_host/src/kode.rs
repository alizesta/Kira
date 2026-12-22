//! Kode task runner for the Host (KRP-025): one Harness `Engine` run per task, the model reached through
//! the same gateway + route policy as chat, tools executed only through the capability Authorizer and the
//! one ExecutionBroker. The caller supplies the owner's approval decision; nothing elevated runs without it.
use crate::chat::Planner;
use kira_capability::authorize::{AuthContext, Authorizer};
use kira_capability::broker::ExecutionBroker;
use kira_capability::catalogue::Catalogue;
use kira_chat::context::Message as ChatMessage;
use kira_chat::gateway::{ModelGateway, ModelRequest, Outcome};
use kira_harness_core::engine::{Engine, Limits, Message, Ports, RunRequest};
use kira_harness_core::store::RunStore;
use kira_harness_core::Status;
use kira_kode::agent::{CapabilityActions, TextModel};
use kira_kode::capabilities::{register as register_capabilities, KodeAdapter, BACKEND};
use kira_kode::process::{ProcessExitKind, ProcessExitObserver};
use kira_app::crash_evidence::CrashEvidenceHandle;
use kira_kode::workspace::Workspace;
use crate::chat::HostEvent;
use kira_app::session::{SessionContext, SessionHandle};
use kira_core::kernel::{ConversationId, SessionId};
use kira_core::CharacterId;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{IpcError, Scope};
use kira_app::events::EventHub;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long Kode waits for the owner before treating silence as "no".
static RUN_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
const APPROVAL_WAIT: Duration = Duration::from_secs(600);
/// Upper bound `Host::close` waits for cancelled Kode workers and their process trees.
pub const KODE_SHUTDOWN_GRACE: Duration = Duration::from_secs(3);

/// Outcome of a service shutdown: how many live runs were cancelled and how many were still
/// active when the grace deadline expired.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KodeShutdownReport {
    pub cancelled: usize,
    pub remaining: usize,
}

struct Control {
    session: String,
    cancel: Arc<AtomicBool>,
    approve: Sender<bool>,
}

const SYSTEM: &str = "You are Kode, Kira's integrated software engineer. Kira has already resolved this task's workspace; do not ask the owner to register or select it in the Projects page. When the owner asks to inspect Kira itself, this workspace is Kira's active source checkout. \
To act, reply with ONE block: <kira_tool>{\"tool\":\"NAME\",\"args\":{...}}</kira_tool>. \
Tools: kode.list{}, kode.search{query}, kode.git{what: status|diff|diff_full|log, path?}, kode.read{path}, kode.write{path,content}, kode.replace{path,old,new}, kode.run{command} \
(python -m unittest|pytest|compileall|py_compile ..., cargo check|test|clippy|fmt). \
For inspection, list/search first, then read each relevant file individually before drawing conclusions. Read before you change. After a tool result, continue or give your final answer in plain text.";

pub struct KodeTask {
    pub run_id: String,
    pub character: String,
    pub session: String,
    pub workspace: PathBuf,
    pub task: String,
    pub cancel: Arc<AtomicBool>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum KodeOutcome {
    Completed(String),
    Declined,
    Cancelled,
    Failed(String),
}

pub struct KodeService {
    gateway: Arc<ModelGateway>,
    planner: Arc<Planner>,
    store: RunStore,
    runs: Mutex<HashMap<String, Control>>,
    /// Notified whenever a worker leaves `runs`, waking shutdown drain waiters.
    runs_done: Condvar,
    shutting_down: AtomicBool,
    last_shutdown: Mutex<Option<KodeShutdownReport>>,
    crash_evidence: Option<CrashEvidenceHandle>,
    chat_approvals: Mutex<Option<Arc<crate::chat::ApprovalBoard>>>,
    projects_file: PathBuf,
}

/// Contain a panic inside a Kode run so the worker still emits one terminal event and the
/// run is removed from the registry instead of being stranded.
fn contain_run_panic(run: impl FnOnce() -> KodeOutcome) -> KodeOutcome {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
        .unwrap_or_else(|_| KodeOutcome::Failed("worker_panicked".to_owned()))
}

/// If the worker thread could not be created nothing else will ever clear the run's control
/// entry, so drop it here instead of leaving a phantom active run.
fn unregister_on_spawn_failure<T>(
    runs: &Mutex<HashMap<String, Control>>,
    run_id: &str,
    spawned: std::io::Result<T>,
) -> Result<T, IpcError> {
    spawned.map_err(|_| {
        runs.lock().unwrap_or_else(|p| p.into_inner()).remove(run_id);
        IpcError::new("internal_error", "Kode run could not start", true)
    })
}

struct KodeRunWorkerExitGuard(Option<CrashEvidenceHandle>);

impl Drop for KodeRunWorkerExitGuard {
    fn drop(&mut self) {
        if let Some(exit_code) = kira_app::crash_evidence::abnormal_worker_exit(std::thread::panicking(), None) {
            if let Some(evidence) = &self.0 {
                let _ = evidence.try_record_worker_exit("kode_run_worker", Some(exit_code));
            }
        }
    }
}

impl KodeService {
    pub fn open(
        data_dir: &Path,
        gateway: Arc<ModelGateway>,
        planner: Arc<Planner>,
    ) -> Result<Self, String> {
        let store = RunStore::open(&data_dir.join("kode_runs.sqlite3")).map_err(|e| format!("{e:?}"))?;
        Ok(Self {
            gateway,
            planner,
            store,
            runs: Mutex::new(HashMap::new()),
            runs_done: Condvar::new(),
            shutting_down: AtomicBool::new(false),
            last_shutdown: Mutex::new(None),
            projects_file: data_dir.join("projects.json"),
            crash_evidence: None,
            chat_approvals: Mutex::new(None),
        })
    }

    pub fn with_crash_evidence(mut self, evidence: CrashEvidenceHandle) -> Self {
        self.crash_evidence = Some(evidence);
        self
    }

    fn process_exit_observer(&self) -> ProcessExitObserver {
        match self.crash_evidence.clone() {
            Some(evidence) => Arc::new(move |kind, name, exit_code| match kind {
                ProcessExitKind::NativeWorker => {
                    let _ = evidence.try_record_worker_exit(name, exit_code);
                }
                ProcessExitKind::ChildProcess => {
                    let _ = evidence.try_record_process_exit(name, exit_code);
                }
            }),
            None => Arc::new(|_, _, _| {}),
        }
    }

    /// Runs one task to a terminal state. `approve(summary)` is asked for every elevated action.
    /// Direct/legacy Kode entry points still require a registered project.
    pub fn run(&self, t: &KodeTask, approve: &mut dyn FnMut(&str) -> bool) -> KodeOutcome {
        self.run_with_workspace_policy(t, false, approve)
    }

    /// Chat-integrated Kode may use an explicitly named or automatically discovered project
    /// without forcing the owner through the Projects page first. Unregistered paths must still
    /// look like a real project root; registered paths retain their existing compatibility.
    pub fn run_chat_workspace(
        &self,
        t: &KodeTask,
        approve: &mut dyn FnMut(&str) -> bool,
    ) -> KodeOutcome {
        self.run_with_workspace_policy(t, true, approve)
    }

    fn run_with_workspace_policy(
        &self,
        t: &KodeTask,
        allow_discovered_workspace: bool,
        approve: &mut dyn FnMut(&str) -> bool,
    ) -> KodeOutcome {
        if require_kira_character(&t.character).is_err() {
            return KodeOutcome::Failed("Kode is restricted to the Kira character".to_owned());
        }
        if self.shutting_down.load(Ordering::Acquire) {
            return KodeOutcome::Cancelled;
        }
        let workspace_path = match std::fs::canonicalize(&t.workspace) {
            Ok(path) if path.is_dir() => path,
            _ => return KodeOutcome::Failed("workspace is not usable".into()),
        };
        let registered = is_registered_project(&self.projects_file, &workspace_path);
        if !registered && !(allow_discovered_workspace && is_project_workspace(&workspace_path)) {
            return KodeOutcome::Failed(
                "workspace is neither a registered project nor a recognized project root".into(),
            );
        }
        let workspace = match Workspace::open(&workspace_path) {
            Ok(w) => w,
            Err(_) => return KodeOutcome::Failed("workspace is not usable".into()),
        };
        let mut cat = Catalogue::new();
        if register_capabilities(&mut cat).is_err()
        {
            return KodeOutcome::Failed("capabilities could not be registered".into());
        }
        let mut broker = ExecutionBroker::new(Arc::new(kira_core::kernel::SystemMonotonic::new()));
        if !broker.register(
            BACKEND,
            Arc::new(KodeAdapter::new_with_exit_observer(
                workspace,
                self.process_exit_observer(),
            )),
        ) {
            return KodeOutcome::Failed("capability backends could not be registered".into());
        }
        let authorizer = Authorizer::new(cat, 1);
        let gateway = Arc::clone(&self.gateway);
        let planner = Arc::clone(&self.planner);
        let character = t.character.clone();
        let cancel = Arc::clone(&t.cancel);
        let mut model = TextModel::new(move |messages: &[Message]| {
            let plan = planner(&character);
            if plan.is_empty() {
                return Err("no model route is available".to_owned());
            }
            let mut system = SYSTEM.to_owned();
            let mut chat = Vec::new();
            for m in messages {
                if m.role == "system" {
                    system.push_str("\n\n");
                    system.push_str(&m.content);
                } else {
                    chat.push(ChatMessage {
                        role: if m.role == "assistant" { "assistant" } else { "user" }.into(),
                        content: m.content.clone(),
                        images: vec![],
                    });
                }
            }
            let request = ModelRequest {
                    minimal_thinking: false,
                system_prompt: system,
                messages: chat,
                replay_policy: kira_chat::retry::ReplayPolicy::ReadOnly,
                timeout: Duration::from_secs(120),
            };
            match gateway.run(&plan, &request, &cancel, &mut |_| {}).0 {
                Outcome::Completed { text, .. } => Ok(text),
                _ => Err("the model did not answer".to_owned()),
            }
        });
        let actions = CapabilityActions {
            authorizer: &authorizer,
            broker: &broker,
            context: AuthContext {
                character_id: t.character.clone(),
                session_id: t.session.clone(),
                run_id: t.run_id.clone(),
                workspace: Some(t.workspace.to_string_lossy().into_owned()),
                user_text: t.task.clone(),
            },
            cancel: Arc::clone(&t.cancel),
        };
        // Approvals for process execution are bound to the workspace state the owner was shown.
        let fp_workspace = match Workspace::open(&t.workspace) {
            Ok(w) => w,
            Err(_) => return KodeOutcome::Failed("workspace is not usable".into()),
        };
        let mut actions = kira_kode::agent::FingerprintBound::new(actions, fp_workspace);
        let base = Instant::now();
        let mut n = 0u32;
        let mut engine = Engine {
            store: &self.store,
            policy_version: "kode1".into(),
            now_unix: Box::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0)
            }),
            mono: Box::new(move || base + base.elapsed()),
            nonce: Box::new(move || {
                n += 1;
                format!("{}-{n}", std::process::id())
            }),
        };
        let allowed = if is_read_only_inspection_task(&t.task) {
            vec!["kode.read", "kode.list", "kode.search", "kode.git"]
        } else {
            vec![
                "kode.read",
                "kode.list",
                "kode.search",
                "kode.git",
                "kode.write",
                "kode.replace",
                "kode.run",
            ]
        };
        let req = RunRequest {
            run_id: t.run_id.clone(),
            character: t.character.clone(),
            text: t.task.clone(),
            policy_version: "kode1".into(),
            session: t.session.clone(),
            conversation: String::new(),
            profile: "kode".into(),
            allowed: Some(allowed.into_iter().map(str::to_owned).collect()),
            triage: false,
            escalate_on: vec![],
        };
        let limits = Limits { max_turns: 12, max_active: Duration::from_secs(600) };
        let cancel_flag = &*t.cancel;
        let mut st = match engine.submit(
            &req,
            limits,
            &mut Ports { model: &mut model, actions: &mut actions, cancel: cancel_flag },
        ) {
            Ok(s) => s,
            Err(e) => return KodeOutcome::Failed(format!("{e:?}")),
        };
        loop {
            match st.status {
                Status::Paused => {
                    let summary = st.pending.as_ref().map(|p| p.summary.clone()).unwrap_or_default();
                    let yes = !cancel_flag.load(Ordering::Acquire) && approve(&summary);
                    if let Err(e) = engine.resume(
                        &mut st,
                        yes,
                        false,
                        &mut Ports { model: &mut model, actions: &mut actions, cancel: cancel_flag },
                    ) {
                        return KodeOutcome::Failed(format!("{e:?}"));
                    }
                    if !yes && st.status == Status::Paused {
                        return KodeOutcome::Declined;
                    }
                }
                Status::Completed => return KodeOutcome::Completed(st.output),
                Status::Cancelled => return KodeOutcome::Cancelled,
                other => return KodeOutcome::Failed(format!("{other:?}: {}", st.error)),
            }
        }
    }

    /// Run Kode from a Kira chat turn, but only inside a currently registered project.
    /// Re-resolving the path here closes the gap between project selection and execution.
    pub fn run_registered_project(
        &self,
        task: &KodeTask,
        approve: &mut dyn FnMut(&str) -> bool,
    ) -> KodeOutcome {
        if require_kira_character(&task.character).is_err() {
            return KodeOutcome::Failed("Kode is restricted to the Kira character".to_owned());
        }
        self.run(task, approve)
    }
}

fn require_kira_character(character: &str) -> Result<(), IpcError> {
    if character == "kira" {
        Ok(())
    } else {
        Err(IpcError::new(
            "unauthorized",
            "Kode is restricted to the Kira character",
            false,
        ))
    }
}

fn bad(m: &str) -> IpcError {
    IpcError::new("invalid_argument", m, true)
}

fn text<'a>(r: &'a kira_ipc::envelope::CommandRequest, k: &str) -> Result<&'a str, IpcError> {
    r.payload.get(k).and_then(Value::as_str).filter(|v| !v.is_empty()).ok_or_else(|| bad("Missing field"))
}

impl KodeService {
    /// Let `coding.approve` also answer approvals requested by chat tool turns.
    pub fn attach_chat_approvals(&self, board: Arc<crate::chat::ApprovalBoard>) {
        *self.chat_approvals.lock().unwrap_or_else(|p| p.into_inner()) = Some(board);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Control>> {
        self.runs.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Cancel every live Kode run of the session; returns how many were running.
    pub fn stop_session(&self, session: &str) -> usize {
        let runs = self.lock();
        let mut n = 0;
        for c in runs.values().filter(|c| c.session == session) {
            cancel_control(c);
            n += 1;
        }
        n
    }

    /// Number of Kode workers currently registered as active.
    pub fn active_runs(&self) -> usize {
        self.lock().len()
    }

    pub fn is_shutting_down(&self) -> bool {
        self.shutting_down.load(Ordering::Acquire)
    }

    /// Report from the last `shutdown()` call (or `None` when the service never shut down).
    pub fn last_shutdown_report(&self) -> Option<KodeShutdownReport> {
        *self.last_shutdown.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Refuse new runs and cancel every live control, waking pending approvals with `false`.
    /// Returns how many live runs were cancelled.
    pub fn begin_shutdown(&self) -> usize {
        let runs = self.lock();
        self.shutting_down.store(true, Ordering::SeqCst);
        let mut n = 0;
        for c in runs.values() {
            cancel_control(c);
            n += 1;
        }
        n
    }

    /// Wait until every cancelled run has left the registry, up to `grace`.
    /// Returns the number of runs still active when the deadline expired.
    pub fn wait_for_shutdown(&self, grace: Duration) -> usize {
        let deadline = Instant::now() + grace;
        let mut runs = self.lock();
        loop {
            if runs.is_empty() {
                return 0;
            }
            let now = Instant::now();
            if now >= deadline {
                return runs.len();
            }
            let (guard, _) = self
                .runs_done
                .wait_timeout(runs, deadline - now)
                .unwrap_or_else(|p| p.into_inner());
            runs = guard;
        }
    }

    /// Second half of a shutdown that already called `begin_shutdown`: wait up to `grace` for the
    /// cancelled workers and record the report. Remaining runs are reported, never silently ignored.
    pub fn complete_shutdown(&self, cancelled: usize, grace: Duration) -> KodeShutdownReport {
        let remaining = self.wait_for_shutdown(grace);
        let report = KodeShutdownReport { cancelled, remaining };
        *self.last_shutdown.lock().unwrap_or_else(|p| p.into_inner()) = Some(report);
        report
    }

    /// Explicit service shutdown: stop admission, cancel all runs, wake approvals, then drain
    /// workers up to `grace`. Remaining runs are reported, never silently ignored.
    pub fn shutdown(&self, grace: Duration) -> KodeShutdownReport {
        let cancelled = self.begin_shutdown();
        self.complete_shutdown(cancelled, grace)
    }

    fn remove_run(&self, run_id: &str) {
        let mut runs = self.lock();
        runs.remove(run_id);
        self.runs_done.notify_all();
    }
}

fn cancel_control(control: &Control) {
    control.cancel.store(true, Ordering::Release);
    // The approval receiver is an unbounded channel; a pending `recv_timeout` wakes with false.
    let _ = control.approve.send(false);
}

/// Clearly inspection-only requests receive a read-only capability set. A request that
/// also asks for a fix, edit, test or execution keeps the normal approval-gated write/run tools.
fn is_read_only_inspection_task(task: &str) -> bool {
    let text = task.to_lowercase();
    let inspect = [
        "read", "inspect", "review", "audit", "analy", "explain", "summarize", "list", "find",
        "بخوان", "بخون", "بخونه", "مطالعه", "بررسی", "برسی", "تحلیل", "توضیح", "خلاصه", "پیدا کن",
    ];
    let mutate = [
        "fix", "repair", "change", "modify", "edit", "write", "create", "delete", "remove",
        "implement", "refactor", "run", "execute", "test", "build", "complete",
        "درست کن", "فیکس", "اصلاح", "تغییر", "ویرایش", "بنویس", "بساز", "حذف", "پیاده",
        "اجرا", "تست", "تکمیل", "انجام بده",
    ];
    inspect.iter().any(|word| text.contains(word))
        && !mutate.iter().any(|word| text.contains(word))
}

/// A recognized project directory is a safe implicit workspace only after the owner asks Kode
/// to work on it. A VCS root wins over nested package manifests so multi-package repositories
/// resolve to the repository boundary rather than an arbitrary crate/package.
pub(crate) fn is_project_workspace(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    if path.join(".git").exists() {
        return true;
    }
    [
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
        "go.mod",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "composer.json",
        "Gemfile",
        "mix.exs",
        "deno.json",
        "deno.jsonc",
    ]
    .iter()
    .any(|marker| path.join(marker).is_file())
}

/// Resolve the nearest repository root, preferring `.git` over nested package manifests.
pub(crate) fn discover_workspace_from(start: &Path) -> Option<PathBuf> {
    let ancestors: Vec<PathBuf> = start.ancestors().take(24).map(Path::to_path_buf).collect();
    let root = ancestors
        .iter()
        .find(|candidate| candidate.join(".git").exists())
        .or_else(|| ancestors.iter().find(|candidate| is_project_workspace(candidate)))?;
    std::fs::canonicalize(root).ok().filter(|path| path.is_dir())
}

/// A Kira source checkout has the root tracker and the Host/Kode workspace manifests.
/// This avoids mistaking an unrelated current working directory for Kira itself.
fn is_kira_source_root(path: &Path) -> bool {
    path.join("PROJECT_TRACKER.md").is_file()
        && path.join("rust").join("Cargo.toml").is_file()
        && path.join("rust").join("kira_host").join("Cargo.toml").is_file()
        && path.join("rust").join("kira_kode").join("Cargo.toml").is_file()
}

pub(crate) fn discover_kira_source_root_from(start: &Path) -> Option<PathBuf> {
    let ancestors: Vec<PathBuf> = start.ancestors().take(24).map(Path::to_path_buf).collect();
    let root = ancestors.iter().find(|candidate| is_kira_source_root(candidate))?;
    std::fs::canonicalize(root).ok().filter(|path| path.is_dir())
}

/// Resolve Kira's own source tree from the embedded Host manifest location first, then the
/// process working directory and executable path. No user-maintained project selection is needed.
pub(crate) fn discover_kira_source_root() -> Option<PathBuf> {
    let mut starts = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR"))];
    if let Ok(current) = std::env::current_dir() {
        starts.push(current);
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            starts.push(parent.to_path_buf());
        }
    }
    starts.iter().find_map(|start| discover_kira_source_root_from(start))
}

/// Find the active source/project checkout from the process working directory or executable
/// location. This works both for `cargo run` (target/debug is below the checkout) and a shell
/// launched with the repository as its working directory; no persisted project selection is used.
pub(crate) fn discover_workspace_root() -> Option<PathBuf> {
    let mut starts = Vec::with_capacity(2);
    if let Ok(current) = std::env::current_dir() {
        starts.push(current);
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(parent) = executable.parent() {
            starts.push(parent.to_path_buf());
        }
    }
    starts.iter().find_map(|start| discover_workspace_from(start))
}

/// Kode only works inside folders the owner registered with `project.add` (stored canonicalised).
fn is_registered_project(projects_file: &Path, workspace: &Path) -> bool {
    let Ok(bytes) = std::fs::read(projects_file) else { return false };
    let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return false };
    let wanted = workspace.to_string_lossy();
    doc.get("projects")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|list| list.iter().any(|p| p.get("path").and_then(serde_json::Value::as_str) == Some(wanted.as_ref())))
}

/// `coding.start` / `coding.approve`: progress is published as `chat.code_output` events scoped to the session.
pub fn register(
    d: &mut Dispatcher,
    svc: Arc<KodeService>,
    sessions: SessionHandle,
    hub: Arc<EventHub<HostEvent>>,
) -> Result<(), String> {
    let authorize = move |r: &kira_ipc::envelope::CommandRequest| -> Result<(String, String), IpcError> {
        let character_text = text(r, "character_id")?;
        require_kira_character(character_text)?;
        let character = CharacterId::new(character_text.to_owned()).map_err(|_| bad("Invalid character"))?;
        let session = SessionId::new(text(r, "session_id")?.to_string()).map_err(|_| bad("Invalid session"))?;
        sessions
            .authorize(&SessionContext { character: character.clone(), session: session.clone(), conversation: None::<ConversationId> })
            .map_err(|_| bad("Unknown session or character"))?;
        Ok((character.as_str().to_owned(), session.as_str().to_owned()))
    };
    let (start_svc, start_auth, start_hub) = (svc.clone(), authorize.clone(), hub);
    d.register(
        "coding.start",
        Box::new(move |r| {
            let (character, session) = start_auth(r)?;
            let workspace = std::fs::canonicalize(text(r, "workspace")?)
                .ok()
                .filter(|w| w.is_dir())
                .ok_or_else(|| bad("Workspace folder does not exist"))?;
            if !is_registered_project(&start_svc.projects_file, &workspace)
                && !is_project_workspace(&workspace)
            {
                return Err(bad("Workspace folder is not a recognized project"));
            }
            let task = text(r, "task")?.to_owned();
            let run_id = format!("kode-{}-{}", now_ms(), RUN_SEQ.fetch_add(1, Ordering::Relaxed));
            let (tx, rx) = channel::<bool>();
            let cancel = Arc::new(AtomicBool::new(false));
            {
                let mut runs = start_svc.lock();
                // Shutdown sets the flag under the same lock, so either this run is inserted
                // before shutdown (and then cancelled by it) or it is refused here.
                if start_svc.is_shutting_down() {
                    return Err(IpcError::new(
                        "bridge_closed",
                        "The application is shutting down",
                        false,
                    ));
                }
                runs.insert(
                    run_id.clone(),
                    Control { session: session.clone(), cancel: cancel.clone(), approve: tx },
                );
            }
            let (svc, hub, rid, answer) = (start_svc.clone(), start_hub.clone(), run_id.clone(), run_id.clone());
            let rid2 = run_id.clone();
            let worker_evidence = svc.crash_evidence.clone();
            let scope = Scope { character_id: Some(character.clone().into()), session_id: Some(session.clone().into()) };
            let emit = move |kind: &str, text: String| {
                hub.publish(HostEvent {
                    event_type: "chat.code_output",
                    scope: scope.clone(),
                    payload: json!({"run_id": rid, "kind": kind, "text": text}),
                });
            };
            let spawn_svc = svc.clone();
            let spawn_result = std::thread::Builder::new()
                .name("kira-kode-run".into())
                .spawn(move || {
                    let _exit_guard = KodeRunWorkerExitGuard(worker_evidence);
                    let run_id = rid2;
                    let t = KodeTask { run_id: run_id.clone(), character, session, workspace, task, cancel };
                    emit("started", String::new());
                    let outcome = contain_run_panic(|| {
                        svc.run_chat_workspace(&t, &mut |summary| {
                            emit("approval", summary.to_owned());
                            rx.recv_timeout(APPROVAL_WAIT).unwrap_or(false)
                        })
                    });
                    match outcome {
                        KodeOutcome::Completed(text) => emit("done", text),
                        KodeOutcome::Declined => emit("declined", String::new()),
                        KodeOutcome::Cancelled => emit("cancelled", String::new()),
                        KodeOutcome::Failed(why) => emit("failed", why),
                    }
                    svc.remove_run(&run_id);
                })
                ;
            let spawned = unregister_on_spawn_failure(&spawn_svc.runs, &answer, spawn_result);
            if spawned.is_err() {
                spawn_svc.runs_done.notify_all();
            }
            spawned?;
            Ok(json!({"run_id": answer}))
        }),
    )
    .map_err(|e| format!("{e:?}"))?;
    let (appr_svc, appr_auth) = (svc, authorize);
    d.register(
        "coding.approve",
        Box::new(move |r| {
            let (_, session) = appr_auth(r)?;
            let run_id = text(r, "run_id")?;
            let approved = r.payload.get("approved").and_then(Value::as_bool).unwrap_or(false);
            let runs = appr_svc.lock();
            let Some(control) = runs.get(run_id).filter(|c| c.session == session) else {
                let board = appr_svc.chat_approvals.lock().unwrap_or_else(|p| p.into_inner()).clone();
                return match board {
                    Some(b) if b.answer(&session, run_id, approved) => Ok(json!({"result": true})),
                    _ => Err(bad("Unknown run")),
                };
            };
            let delivered = control.approve.send(approved).is_ok();
            Ok(json!({"result": delivered}))
        }),
    )
    .map_err(|e| format!("{e:?}"))?;
    Ok(())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod workspace_discovery_tests {
    use super::{discover_kira_source_root_from, discover_workspace_from, is_project_workspace};

    #[test]
    fn recognizes_kiras_own_source_root_from_the_host_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Kira");
        let host = root.join("rust").join("kira_host");
        std::fs::create_dir_all(&host).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        for file in [
            "PROJECT_TRACKER.md",
            "rust/Cargo.toml",
            "rust/kira_host/Cargo.toml",
            "rust/kira_kode/Cargo.toml",
        ] {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }

        assert_eq!(
            discover_kira_source_root_from(&host),
            Some(std::fs::canonicalize(&root).unwrap())
        );
    }

    #[test]
    fn unrelated_git_repositories_are_not_mistaken_for_kira_source() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(temp.path().join(".git")).unwrap();
        std::fs::write(temp.path().join("Cargo.toml"), "[package]\nname='other'\n").unwrap();
        assert_eq!(discover_kira_source_root_from(temp.path()), None);
    }

    #[test]
    fn inspection_requests_are_strictly_read_only_but_fix_requests_keep_write_tools() {
        use super::is_read_only_inspection_task;

        assert!(is_read_only_inspection_task("فایل‌های سورس Kira را تک‌تک بخوان و بررسی کن"));
        assert!(is_read_only_inspection_task("Read the source files and explain the architecture"));
        assert!(!is_read_only_inspection_task("فایل‌ها را بررسی کن و BUG-12 را اصلاح کن"));
        assert!(!is_read_only_inspection_task("Inspect the project and fix the failing test"));
    }

    #[test]
    fn discovers_the_git_root_from_a_nested_package_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        let nested = root.join("rust").join("kira_host");
        std::fs::create_dir_all(nested.join("src")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(nested.join("Cargo.toml"), "[package]\nname='host'\n").unwrap();

        assert_eq!(discover_workspace_from(&nested), Some(std::fs::canonicalize(&root).unwrap()));
    }

    #[test]
    fn recognizes_manifest_roots_when_the_checkout_has_no_git_metadata() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::write(temp.path().join("pyproject.toml"), "[project]\nname='sample'\n").unwrap();
        assert!(is_project_workspace(temp.path()));
        assert_eq!(discover_workspace_from(temp.path()), Some(std::fs::canonicalize(temp.path()).unwrap()));
    }

    #[test]
    fn refuses_arbitrary_directories_as_implicit_projects() {
        let temp = tempfile::tempdir().unwrap();
        assert!(!is_project_workspace(temp.path()));
        assert_eq!(discover_workspace_from(temp.path()), None);
    }
}

#[cfg(test)]
mod panic_containment_tests {
    use super::*;

    #[test]
    fn coding_commands_are_exclusive_to_the_kira_character() {
        assert!(require_kira_character("kira").is_ok());
        assert!(require_kira_character("ren").is_err());
        assert!(require_kira_character("mika").is_err());
    }

    #[test]
    fn a_panicking_run_becomes_one_failed_outcome() {
        let outcome = contain_run_panic(|| panic!("injected kode worker panic"));
        assert_eq!(outcome, KodeOutcome::Failed("worker_panicked".to_owned()));
    }

    #[test]
    fn spawn_failure_removes_the_active_run_entry() {
        let runs = Mutex::new(HashMap::new());
        let control = || Control { session: "s".into(), cancel: Arc::new(AtomicBool::new(false)), approve: channel::<bool>().0 };
        runs.lock().unwrap().insert("r1".to_owned(), control());
        runs.lock().unwrap().insert("r2".to_owned(), control());
        let failed: std::io::Result<()> = Err(std::io::Error::other("no threads"));
        assert!(unregister_on_spawn_failure(&runs, "r1", failed).is_err());
        assert!(!runs.lock().unwrap().contains_key("r1"));
        assert!(runs.lock().unwrap().contains_key("r2"));
        assert!(unregister_on_spawn_failure(&runs, "r2", Ok(1)).is_ok());
        assert!(runs.lock().unwrap().contains_key("r2"));
    }

    #[test]
    fn a_normal_run_outcome_is_passed_through() {
        assert_eq!(
            contain_run_panic(|| KodeOutcome::Completed("ok".to_owned())),
            KodeOutcome::Completed("ok".to_owned())
        );
    }
}
