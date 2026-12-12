//! `chat.submit_message`: the Rust turn pipeline over ports. Scope check → ownership → request
//! registry → per-session FIFO → context → provider gateway → exactly-one terminal event.
use crate::brain_reflection::{ModelReflector, ReflectionTurn};
use kira_app::brain::{BrainSettings, PromptRouteInfo, PromptRouteKind, UserNameReader};
use kira_app::brain_runtime::BrainHandle;
use kira_app::cancel::{CancelToken, Outcome, RequestRegistry};
use kira_app::crash_evidence::CrashEvidenceHandle;
use kira_app::events::EventHub;
use kira_app::session::{SessionContext, SessionHandle};
use kira_chat::context::{build, AttachedFile, ContextRequest, Message, PromptPort, TurnExtra};
use kira_chat::gateway::{ModelGateway, ModelRequest, Outcome as Run};
use kira_chat::queue::{ChatQueues, ChatRequest, Frame, ResponseTracker, Status, Submission};
use kira_chat::route::Route;
use kira_core::kernel::{ConversationId, RequestId, SessionId};
use kira_core::CharacterId;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError, Scope};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct HostEvent {
    pub event_type: &'static str,
    pub scope: Scope,
    pub payload: Value,
}

/// Durable history port; the real adapter is the SQLite chat repository.
pub trait ChatStore: Send + Sync {
    fn append(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
    ) -> Result<u64, String>;
    /// Append tagged with the turn it belongs to (default: untagged).
    fn append_turn(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
        _turn: &str,
    ) -> Result<u64, String> {
        self.append(character, conversation, role, text)
    }
    fn recent(
        &self,
        character: &str,
        conversation: &str,
        limit: usize,
    ) -> Result<Vec<Message>, String>;
}


#[derive(Clone)]
pub struct BrainChatConfig {
    pub handle: BrainHandle,
    pub settings_for_character: Arc<dyn Fn(&str) -> BrainSettings + Send + Sync>,
    pub memory: Arc<dyn UserNameReader>,
}

pub type Planner = dyn Fn(&str) -> Vec<Route> + Send + Sync;
pub type SharedPrompt = dyn PromptPort + Send + Sync;

struct Job {
    scope: SessionContext,
    conversation: String,
    text: String,
    files: Vec<AttachedFile>,
    images: Vec<String>,
    token: CancelToken,
    request_id: RequestId,
}

/// (turn id, character, session, raw attachments)
type TurnAttachments = (String, String, String, Vec<Value>);

struct ChatWorkerExitGuard(Option<CrashEvidenceHandle>);

impl Drop for ChatWorkerExitGuard {
    fn drop(&mut self) {
        if let Some(evidence) = &self.0 {
            let _ = evidence.try_record_worker_exit("chat_request_worker", None);
        }
    }
}

pub struct ChatService {
    sessions: SessionHandle,
    registry: Arc<RequestRegistry>,
    hub: Arc<EventHub<HostEvent>>,
    store: Arc<dyn ChatStore>,
    prompt: Arc<SharedPrompt>,
    gateway: Arc<ModelGateway>,
    planner: Arc<Planner>,
    brain: Mutex<Option<BrainChatConfig>>,
    /// Budgeted, one-at-a-time model review of completed replies (KRP-027).
    reflector: ModelReflector,
    crash_evidence: Mutex<Option<CrashEvidenceHandle>>,
    queues: Mutex<ChatQueues>,
    tracker: Mutex<ResponseTracker>,
    jobs: Mutex<HashMap<String, Job>>,
    /// (turn id, character, session, raw attachments); in memory only, newest last.
    turn_attachments: Mutex<VecDeque<TurnAttachments>>,
    /// Optional durable copy of `turn_attachments` (bounded, atomically replaced).
    attachments_file: Mutex<Option<std::path::PathBuf>>,
    counter: AtomicU64,
    timeout: Duration,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}


fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0)
}

fn bad(msg: &str) -> IpcError {
    IpcError::new("invalid_argument", msg, true)
}

impl ChatService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sessions: SessionHandle,
        registry: Arc<RequestRegistry>,
        hub: Arc<EventHub<HostEvent>>,
        store: Arc<dyn ChatStore>,
        prompt: Arc<SharedPrompt>,
        gateway: Arc<ModelGateway>,
        planner: Arc<Planner>,
        max_pending: usize,
    ) -> Arc<Self> {
        let reflector = ModelReflector::new(Arc::clone(&gateway));
        Arc::new(Self {
            sessions,
            registry,
            hub,
            store,
            prompt,
            gateway,
            planner,
            brain: Mutex::new(None),
            reflector,
            crash_evidence: Mutex::new(None),
            queues: Mutex::new(ChatQueues::new(max_pending)),
            tracker: Mutex::new(ResponseTracker::default()),
            jobs: Mutex::new(HashMap::new()),
            turn_attachments: Mutex::new(VecDeque::new()),
            attachments_file: Mutex::new(None),
            counter: AtomicU64::new(0),
            timeout: Duration::from_secs(120),
        })
    }

    pub fn attach_crash_evidence(&self, evidence: CrashEvidenceHandle) {
        self.reflector.attach_crash_evidence(evidence.clone());
        *lock(&self.crash_evidence) = Some(evidence);
    }

    /// Install the Runtime-owned Brain facade before the host begins dispatching requests.
    pub fn attach_brain(&self, config: BrainChatConfig) -> Result<(), &'static str> {
        let mut current = lock(&self.brain);
        if current.is_some() {
            return Err("Brain is already attached to this ChatService");
        }
        *current = Some(config);
        Ok(())
    }

    fn emit(&self, kind: &'static str, job: &Job, payload: Value) {
        let scope = Scope {
            character_id: Some(job.scope.character.as_str().into()),
            session_id: Some(job.scope.session.as_str().into()),
        };
        self.hub.publish(HostEvent {
            event_type: kind,
            scope,
            payload,
        });
    }

    pub fn submit(self: &Arc<Self>, r: &CommandRequest) -> Result<Value, IpcError> {
        let get = |k: &str| r.payload.get(k).and_then(Value::as_str);
        let character = CharacterId::new(get("character_id").unwrap_or_default().to_string())
            .map_err(|_| bad("Invalid character"))?;
        let session = SessionId::new(get("session_id").unwrap_or_default().to_string())
            .map_err(|_| bad("Invalid session"))?;
        let scope = SessionContext {
            character,
            session,
            conversation: None,
        };
        let live = self
            .sessions
            .authorize(&scope)
            .map_err(|_| bad("Unknown session or character"))?;
        let conversation = match get("conversation_id") {
            Some(c) => {
                let cid =
                    ConversationId::new(c.to_string()).map_err(|_| bad("Invalid conversation"))?;
                self.sessions
                    .with(|m| m.owns_conversation(&scope, &cid))
                    .map_err(|_| bad("Unknown conversation"))?;
                c.to_string()
            }
            None => live
                .conversation
                .as_ref()
                .map(|c| c.as_str().to_string())
                .ok_or_else(|| bad("conversation_id is required"))?,
        };
        let text = get("text").unwrap_or_default().to_string();
        let (mut files, mut images) = (Vec::new(), Vec::new());
        for a in r
            .payload
            .get("attachments")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = a
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("attachment")
                .to_string();
            match a.get("kind").and_then(Value::as_str) {
                Some("image") => images.push(name),
                _ => files.push(AttachedFile {
                    name,
                    text: a
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    truncated: false,
                }),
            }
        }
        if text.trim().is_empty() && files.is_empty() && images.is_empty() {
            return Err(bad("Empty message"));
        }
        let rid_text = format!("req-{}", self.counter.fetch_add(1, Ordering::SeqCst) + 1);
        let request_id = RequestId::new(rid_text.clone())
            .map_err(|_| IpcError::new("internal_error", "Internal error", true))?;
        let token = self
            .registry
            .begin(request_id.clone(), None)
            .map_err(|_| IpcError::new("rate_limited", "Too many active requests", true))?;
        if self
            .sessions
            .track_request(&scope, request_id.clone())
            .is_err()
        {
            let _ = self.registry.finish(&request_id, Outcome::Failed);
            return Err(bad("Unknown session or character"));
        }
        let raw: Vec<Value> = r
            .payload
            .get("attachments")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !raw.is_empty() {
            let mut keep = lock(&self.turn_attachments);
            keep.push_back((
                rid_text.clone(),
                scope.character.as_str().into(),
                scope.session.as_str().into(),
                raw,
            ));
            while keep.len() > MAX_KEPT_TURNS {
                keep.pop_front();
            }
            self.persist_attachments(&mut keep);
        }
        let job = Job {
            scope: scope.clone(),
            conversation: conversation.clone(),
            text,
            files,
            images,
            token,
            request_id: request_id.clone(),
        };
        let chat_req = ChatRequest {
            request_id: rid_text.clone(),
            session_id: scope.session.as_str().into(),
            character_id: scope.character.as_str().into(),
            conversation_id: Some(conversation),
        };
        let verdict = lock(&self.queues).submit(chat_req);
        match verdict {
            Ok(Submission::Dispatched) => {
                self.emit(
                    "request_submitted",
                    &job,
                    json!({"request_id": rid_text, "queued": false}),
                );
                let me = Arc::clone(self);
                let worker_evidence = lock(&self.crash_evidence).clone();
                std::thread::spawn(move || {
                    let _exit_guard = ChatWorkerExitGuard(worker_evidence);
                    me.worker(job);
                });
                Ok(json!({"request_id": rid_text, "status": "dispatched"}))
            }
            Ok(Submission::Queued) => {
                self.emit(
                    "request_submitted",
                    &job,
                    json!({"request_id": rid_text, "queued": true}),
                );
                lock(&self.jobs).insert(rid_text.clone(), job);
                Ok(json!({"request_id": rid_text, "status": "queued"}))
            }
            Ok(Submission::Full) | Err(_) => {
                let _ = self.registry.finish(&request_id, Outcome::Failed);
                Err(IpcError::new(
                    "rate_limited",
                    "This session has too many pending messages",
                    true,
                ))
            }
        }
    }

    fn worker(self: Arc<Self>, first: Job) {
        let mut current = Some(first);
        while let Some(job) = current.take() {
            let rid = job.request_id.as_str().to_string();
            let session = job.scope.session.as_str().to_string();
            self.run(&job);
            current = lock(&self.queues)
                .finish(&session, &rid)
                .and_then(|n| lock(&self.jobs).remove(&n.request_id));
        }
    }

    fn run(&self, job: &Job) {
        let rid = job.request_id.as_str().to_string();
        let (character, session) = (job.scope.character.as_str(), job.scope.session.as_str());
        lock(&self.tracker).begin(&rid, session);
        let finish =
            |status: Status, kind: &'static str, payload: Value, outcome: Outcome, text: &str| {
                let frame = lock(&self.tracker).finish(&rid, session, status, text);
                if let Some(Frame::Final { content, .. }) = frame {
                    let mut p = payload;
                    p["request_id"] = json!(rid);
                    p["content"] = json!(content);
                    self.emit(kind, job, p);
                }
                let _ = self.registry.finish(&job.request_id, outcome);
            };
        if job.token.is_cancelled() {
            return finish(
                Status::Cancelled,
                "request_cancelled",
                json!({}),
                Outcome::Cancelled,
                "",
            );
        }
        let saved = self
            .store
            .append_turn(character, &job.conversation, "user", &job.text, &rid);
        match saved {
            Ok(id) => self.emit(
                "message_saved",
                job,
                json!({"request_id": rid, "role": "user", "message_id": id}),
            ),
            Err(_) => {
                return finish(
                    Status::Failed,
                    "request_failed",
                    json!({"code": "storage_unavailable"}),
                    Outcome::Failed,
                    "",
                )
            }
        }
        let mut history = self
            .store
            .recent(character, &job.conversation, 50)
            .unwrap_or_default();
        if history.last().map(|m| m.role.as_str()) != Some("user") {
            history.push(Message::new("user", &job.text));
        }
        let brain_config = lock(&self.brain).clone();
        let brain_decision = brain_config.as_ref().and_then(|config| {
            let settings = (config.settings_for_character)(character);
            let has_attachment = !job.files.is_empty() || !job.images.is_empty();
            config
                .handle
                .decide(&job.text, Some("chat"), false, false, has_attachment, &settings)
                .ok()
        });
        let ctx = build(
            &*self.prompt,
            &ContextRequest {
                messages: history,
                character_id: character.into(),
                turn_extra: Some(TurnExtra {
                    files: job.files.clone(),
                    images: job.images.clone(),
                    ..Default::default()
                }),
                compact_history: true,
                max_context_chars: 60_000,
                ..Default::default()
            },
        );
        let mut plan = (self.planner)(character);
        if let Some(route_id) = brain_decision
            .as_ref()
            .map(|decision| decision.route_id.as_str())
            .filter(|route_id| !route_id.is_empty())
        {
            // A Brain role preference may only reorder routes already admitted by
            // the canonical planner; it cannot add or authorize a provider.
            if let Some(index) = plan.iter().position(|route| route.id == route_id) {
                plan.swap(0, index);
            }
        }
        let system_prompt = match (brain_config.as_ref(), brain_decision.as_ref()) {
            (Some(config), Some(decision)) => {
                let route = plan.first().map(|route| PromptRouteInfo {
                    kind: match route.kind {
                        kira_chat::route::Kind::Local => PromptRouteKind::Local,
                        kira_chat::route::Kind::Cloud => PromptRouteKind::Remote,
                    },
                    // The current route contract does not expose model context capacity.
                    // Local capacity therefore remains unknown and Deep prompt injection
                    // is suppressed conservatively by the Brain policy.
                    context_size: None,
                });
                let now = unix_now();
                config
                    .handle
                    .extend_prompt(
                        job.scope.character.clone(),
                        &ctx.system_prompt,
                        decision,
                        route.as_ref(),
                        now,
                    )
                    .unwrap_or_else(|_| ctx.system_prompt.clone())
            }
            _ => ctx.system_prompt.clone(),
        };
        self.emit("request_started", job, json!({"request_id": rid}));
        let model = ModelRequest {
            system_prompt,
            messages: ctx.messages,
            repeatable: false,
            timeout: self.timeout,
        };
        let mut emit_chunk = |chunk: &str| {
            if let Some(Frame::Chunk { content, .. }) =
                lock(&self.tracker).chunk(&rid, session, chunk)
            {
                self.emit(
                    "stream_chunk_received",
                    job,
                    json!({"request_id": rid, "chunk": chunk, "content": content}),
                );
            }
        };
        let (outcome, _) = self
            .gateway
            .run(&plan, &model, &job.token.flag(), &mut emit_chunk);
        match outcome {
            Run::Completed { text, route_id } => {
                let reply_saved = if let Ok(id) =
                    self.store
                        .append_turn(character, &job.conversation, "assistant", &text, &rid)
                {
                    self.emit(
                        "message_saved",
                        job,
                        json!({"request_id": rid, "role": "assistant", "message_id": id}),
                    );
                    true
                } else {
                    false
                };
                if reply_saved {
                    if let (Some(config), Some(decision)) =
                        (brain_config.as_ref(), brain_decision.as_ref())
                    {
                        // The current Rust Chat path has no tool-call outcomes yet. The
                        // review still checks character identity; tool failures are added
                        // when the KRP-018 native-tool turn contract is wired.
                        let finding = config.handle.review_completed_turn(
                            job.scope.character.clone(),
                            decision,
                            &text,
                            &[],
                            Some("chat"),
                            false,
                            config.memory.as_ref(),
                            unix_now(),
                        );
                        // Optional model review: only when the rules found nothing, the Brain
                        // policy asks for it, and the durable per-character budget allows it.
                        // It runs in the background and never delays or changes this reply.
                        if matches!(finding, Ok(None)) {
                            let _ = self.reflector.spawn(
                                &config.handle,
                                Arc::clone(&config.memory),
                                ReflectionTurn {
                                    character: job.scope.character.clone(),
                                    decision: decision.clone(),
                                    plan: plan.clone(),
                                    user_text: job.text.clone(),
                                    reply: text.clone(),
                                },
                                job.token.clone(),
                            );
                        }
                    }
                }
                finish(
                    Status::Completed,
                    "request_completed",
                    json!({"route_id": route_id}),
                    Outcome::Completed,
                    &text,
                );
            }
            Run::Cancelled { partial } => {
                if !partial.is_empty() {
                    let _ = self.store.append_turn(
                        character,
                        &job.conversation,
                        "assistant",
                        &partial,
                        &rid,
                    );
                }
                finish(
                    Status::Cancelled,
                    "request_cancelled",
                    json!({}),
                    Outcome::Cancelled,
                    &partial,
                );
            }
            Run::Failed { error, partial } => {
                finish(
                    Status::Failed,
                    "request_failed",
                    json!({"code": error.kind, "retryable": error.retryable}),
                    Outcome::Failed,
                    &partial,
                );
            }
        }
    }
}

const MAX_KEPT_TURNS: usize = 64;
const MAX_KEPT_BYTES: usize = 8 * 1024 * 1024;

impl ChatService {
    /// Keep turn attachments in `path` across restarts. Loads what is there; a damaged file is ignored.
    pub fn with_attachment_file(&self, path: std::path::PathBuf) {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(&text) {
                let mut keep = lock(&self.turn_attachments);
                for r in rows.iter().take(MAX_KEPT_TURNS) {
                    let f = |i: &str| r.get(i).and_then(Value::as_str).map(str::to_owned);
                    if let (Some(t), Some(c), Some(s), Some(Value::Array(a))) =
                        (f("turn_id"), f("character_id"), f("session_id"), r.get("attachments"))
                    {
                        let _ = s; // sessions do not survive a restart: reloaded turns match any session of the character
                        keep.push_back((t, c, String::new(), a.clone()));
                    }
                }
            }
        }
        *lock(&self.attachments_file) = Some(path);
    }

    fn persist_attachments(&self, keep: &mut VecDeque<TurnAttachments>) {
        let Some(path) = lock(&self.attachments_file).clone() else { return };
        let render = |k: &VecDeque<TurnAttachments>| {
            Value::Array(
                k.iter()
                    .map(|(t, c, s, a)| {
                        json!({"turn_id": t, "character_id": c, "session_id": s, "attachments": a})
                    })
                    .collect(),
            )
            .to_string()
        };
        let mut text = render(keep);
        while text.len() > MAX_KEPT_BYTES && keep.len() > 1 {
            keep.pop_front();
            text = render(keep);
        }
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Attachments of one turn of this session, or empty when none were kept.
    pub fn turn_attachments(&self, r: &CommandRequest) -> Result<Value, IpcError> {
        let get = |k: &str| r.payload.get(k).and_then(Value::as_str).unwrap_or_default();
        let (character, session, turn) = (get("character_id"), get("session_id"), get("turn_id"));
        let found = lock(&self.turn_attachments)
            .iter()
            .rev()
            .find(|(t, c, s, _)| t == turn && c == character && (s == session || s.is_empty()))
            .map(|(_, _, _, a)| a.clone())
            .unwrap_or_default();
        Ok(json!({"attachments": found}))
    }
}

pub fn register(d: &mut Dispatcher, svc: Arc<ChatService>) -> Result<(), String> {
    let s2 = Arc::clone(&svc);
    d.register(
        "chat.get_turn_attachments",
        Box::new(move |r| s2.turn_attachments(r)),
    )?;
    d.register("chat.submit_message", Box::new(move |r| svc.submit(r)))
}
