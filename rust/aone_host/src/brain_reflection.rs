//! Model-backed Brain review (KRP-027): the provider-execution adapter for the budgeted reflection
//! contract that lives in `aone_app::brain` / `BrainHandle`.
//!
//! Rules kept here:
//! * the review runs on the SAME `ModelGateway` and the SAME planner-admitted routes as the chat turn, so
//!   network policy, failover and provider state are never bypassed and no provider is added;
//! * the durable per-character budget is reserved through `BrainHandle` before any provider call;
//! * at most ONE review runs at a time in the whole host (no second scheduler, no queue);
//! * text that looks like it carries a credential is never sent to a model;
//! * the model's answer is parsed by the strict Brain parser and stored only through the Brain
//!   sanitizer, cooldown and optimistic commit; a failure of any step silently skips the review.
use aone_app::brain::{
    build_model_reflection_body, parse_model_reflection_response, BrainDecision, UserNameReader,
    MODEL_REFLECTION_PROMPT,
};
use aone_app::brain_runtime::BrainHandle;
use aone_app::crash_evidence::CrashEvidenceHandle;
use aone_app::character_profiles::{
    CharacterProfileHandle, CharacterProfileRepository, ProfileDataCleaner,
};
use aone_app::cancel::CancelToken;
use aone_app::memory_emotion::EmotionHandle;
use aone_chat::context::Message;
use aone_chat::gateway::{ModelGateway, ModelRequest, Outcome};
use aone_chat::route::Route;
use aone_core::CharacterId;
use aone_ipc::dispatch::Dispatcher;
use aone_ipc::envelope::{CommandRequest, IpcError};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

const REFLECTION_TIMEOUT: Duration = Duration::from_secs(30);

fn command_character(r: &CommandRequest) -> Result<CharacterId, IpcError> {
    let raw = r
        .payload
        .get("character_id")
        .and_then(Value::as_str)
        .ok_or_else(|| IpcError::new("invalid_argument", "Missing character scope", true))?;
    if r.character_id.as_deref().is_some_and(|scope| scope != raw) {
        return Err(IpcError::new(
            "invalid_argument",
            "Character scope does not match the request",
            true,
        ));
    }
    CharacterId::new(raw.to_owned())
        .map_err(|_| IpcError::new("invalid_argument", "Invalid character scope", true))
}

fn require_registered_character<R, C>(
    profiles: &CharacterProfileHandle<R, C>,
    character: &CharacterId,
) -> Result<(), IpcError>
where
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    let exists = profiles
        .with(|store| Ok(store.get(character.as_str()).is_some()))
        .map_err(|_| {
            IpcError::new("feature_unavailable", "Character registry is not ready", true)
        })?;
    if exists {
        Ok(())
    } else {
        Err(IpcError::new("invalid_argument", "Unknown character", true))
    }
}

fn map_brain_error(error: aone_app::brain_runtime::BrainRuntimeError) -> IpcError {
    match error {
        aone_app::brain_runtime::BrainRuntimeError::NotReady =>
            IpcError::new("feature_unavailable", "Brain is not ready", true),
        aone_app::brain_runtime::BrainRuntimeError::Repository(_) =>
            IpcError::new("internal_error", "Brain state could not be accessed", true),
    }
}

/// Expose only character-scoped status and reset through the canonical IPC dispatcher.
pub fn register<R, C>(
    d: &mut Dispatcher,
    handle: BrainHandle,
    profiles: CharacterProfileHandle<R, C>,
) -> Result<(), String>
where
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    let status_handle = handle.clone();
    let status_profiles = profiles.clone();
    d.register("brain.status", Box::new(move |r| {
        let character = command_character(r)?;
        require_registered_character(&status_profiles, &character)?;
        let status = status_handle
            .status(character, unix_now(), &[])
            .map_err(map_brain_error)?;
        serde_json::to_value(status).map_err(|_| {
            IpcError::new(
                "internal_error",
                "Brain status could not be serialized",
                true,
            )
        })
    }))?;

    d.register("brain.reset", Box::new(move |r| {
        let character = command_character(r)?;
        require_registered_character(&profiles, &character)?;
        handle.reset(character, unix_now()).map_err(map_brain_error)?;
        Ok(json!({"reset": true}))
    }))
}

/// Everything one review needs. Built by the chat pipeline after a completed, saved reply.
pub struct ReflectionTurn {
    pub character: CharacterId,
    pub decision: BrainDecision,
    pub plan: Vec<Route>,
    pub user_text: String,
    pub reply: String,
}

pub struct ModelReflector {
    gateway: Arc<ModelGateway>,
    busy: Arc<AtomicBool>,
    active_cancel: Arc<Mutex<Option<CancelToken>>>,
    crash_evidence: Arc<Mutex<Option<CrashEvidenceHandle>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    worker_done: Mutex<Option<Receiver<()>>>,
    emotion: Mutex<Option<EmotionHandle>>,
    closed: AtomicBool,
}

struct ReflectionWorkerExitGuard {
    evidence: Option<CrashEvidenceHandle>,
    exit_code: Option<i32>,
}

impl Drop for ReflectionWorkerExitGuard {
    fn drop(&mut self) {
        if let Some(exit_code) = aone_app::crash_evidence::abnormal_worker_exit(std::thread::panicking(), self.exit_code) {
            if let Some(evidence) = &self.evidence {
                let _ = evidence.try_record_worker_exit("brain_model_reflection", Some(exit_code));
            }
        }
    }
}

struct BusyGuard {
    busy: Arc<AtomicBool>,
    active_cancel: Arc<Mutex<Option<CancelToken>>>,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        let mut active = self.active_cancel.lock().unwrap_or_else(|error| error.into_inner());
        active.take();
        self.busy.store(false, Ordering::Release);
    }
}

fn unix_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0)
}

fn credential_like_token(word: &str) -> bool {
    let long_mixed = word.len() >= 32
        && word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_alphabetic());
    let vendor = (word.starts_with("sk-") && word.len() >= 20)
        || (word.starts_with("AIza") && word.len() >= 30)
        || (word.starts_with("ghp_") && word.len() >= 30)
        || (word.starts_with("xox") && word.len() >= 20);
    long_mixed || vendor
}

/// Conservative, fail-closed check: true when the text may carry a credential and must not leave the host.
pub fn looks_secret_bearing(text: &str) -> bool {
    const MARKERS: [&str; 10] = [
        "api_key",
        "apikey",
        "api-key",
        "password",
        "passwd",
        "secret",
        "bearer ",
        "authorization:",
        "private key",
        "-----begin",
    ];
    let lower = text.to_ascii_lowercase();
    if MARKERS.iter().any(|marker| lower.contains(marker)) {
        return true;
    }
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .any(credential_like_token)
}

impl ModelReflector {
    pub fn new(gateway: Arc<ModelGateway>) -> Self {
        Self {
            gateway,
            busy: Arc::new(AtomicBool::new(false)),
            active_cancel: Arc::new(Mutex::new(None)),
            crash_evidence: Arc::new(Mutex::new(None)),
            worker: Mutex::new(None),
            worker_done: Mutex::new(None),
            emotion: Mutex::new(None),
            closed: AtomicBool::new(false),
        }
    }

    /// Accepted reviews are also offered to the Self-Model through this handle (SELF-02/15).
    pub fn attach_emotion(&self, handle: EmotionHandle) {
        *self.emotion.lock().unwrap_or_else(|error| error.into_inner()) = Some(handle);
    }

    /// Refuse new reviews, cancel the active one and wait for it within a fixed budget. The Host
    /// calls this before the Runtime stops Emotion and Brain (SELF-12). Idempotent.
    pub fn shutdown(&self) {
        const STOP_TIMEOUT: Duration = Duration::from_millis(500);
        self.closed.store(true, Ordering::SeqCst);
        let active = self
            .active_cancel
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        if let Some(active) = active {
            active.cancel();
        }
        let worker = self.worker.lock().unwrap_or_else(|error| error.into_inner()).take();
        let done = self.worker_done.lock().unwrap_or_else(|error| error.into_inner()).take();
        if let Some(worker) = worker {
            if done.is_some_and(|done| done.recv_timeout(STOP_TIMEOUT).is_ok()) {
                let _ = worker.join();
            }
            // Otherwise detach: provider adapters are cooperative and the worker's token is
            // cancelled, so it can no longer commit Emotion state.
        }
    }

    pub fn attach_crash_evidence(&self, evidence: CrashEvidenceHandle) {
        *self.crash_evidence.lock().unwrap_or_else(|error| error.into_inner()) = Some(evidence);
    }

    /// Try to start one background model review for a completed turn that produced no deterministic
    /// finding. Returns true only when a review thread was started.
    pub fn spawn(
        &self,
        handle: &BrainHandle,
        memory: Arc<dyn UserNameReader>,
        turn: ReflectionTurn,
        request_cancel: CancelToken,
    ) -> bool {
        if self.closed.load(Ordering::SeqCst)
            || turn.plan.is_empty()
            || looks_secret_bearing(&turn.user_text)
            || looks_secret_bearing(&turn.reply)
        {
            return false;
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return false;
        }
        let worker_cancel = request_cancel.child();
        let worker_flag = worker_cancel.flag();
        *self.active_cancel.lock().unwrap_or_else(|error| error.into_inner()) =
            Some(worker_cancel.clone());
        // shutdown() sets `closed` before it reads `active_cancel`; re-check after publishing ours.
        if self.closed.load(Ordering::SeqCst) {
            worker_cancel.cancel();
        }
        let emotion = self.emotion.lock().unwrap_or_else(|error| error.into_inner()).clone();
        // One wall-time authority: the Emotion clock when attached (SELF-09).
        let clock_source = emotion.clone();
        let now = move || clock_source.as_ref().map_or_else(unix_now, EmotionHandle::now_seconds);
        let worker_now = now.clone();
        let guard = BusyGuard {
            busy: Arc::clone(&self.busy),
            active_cancel: Arc::clone(&self.active_cancel),
        };
        // Start the worker behind a one-shot gate first. This avoids consuming a
        // durable reflection-budget slot when the OS refuses to create the thread.
        let (start_tx, start_rx) = std::sync::mpsc::sync_channel::<bool>(1);
        let worker_handle = handle.clone();
        let gateway = Arc::clone(&self.gateway);
        let worker_cancel_for_thread = worker_cancel.clone();
        let worker_flag_for_thread = worker_flag.clone();
        let crash_evidence = self.crash_evidence.lock().unwrap_or_else(|error| error.into_inner()).clone();
        let (reserve_character, reserve_decision, reserve_reply) =
            (turn.character.clone(), turn.decision.clone(), turn.reply.clone());
        // Reap the previous completed worker before reusing the single reflection slot.
        let mut worker_slot = self.worker.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(previous) = worker_slot.take() {
            if previous.is_finished() {
                let _ = previous.join();
                self.worker_done.lock().unwrap_or_else(|error| error.into_inner()).take();
            } else {
                *worker_slot = Some(previous);
                self.busy.store(false, Ordering::Release);
                return false;
            }
        }

        let (done_tx, done_rx) = sync_channel(1);
        let spawned = std::thread::Builder::new()
            .name("aone-brain-reflection".into())
            .spawn(move || {
                let mut exit_guard = ReflectionWorkerExitGuard { evidence: crash_evidence, exit_code: None };
                let _guard = guard;
                let outcome = catch_unwind(AssertUnwindSafe(|| {
                    if !matches!(start_rx.recv(), Ok(true))
                        || worker_cancel_for_thread.is_cancelled()
                    {
                        return;
                    }
                    let facts: Vec<String> = memory
                        .current_user_name(&turn.character)
                        .ok()
                        .flatten()
                        .filter(|name| !name.trim().is_empty())
                        .map(|name| vec![format!("the user's name is {name}")])
                        .unwrap_or_default();
                    let body = build_model_reflection_body(&turn.user_text, &turn.reply, &facts);
                    let request = ModelRequest {
                            minimal_thinking: false,
                        system_prompt: MODEL_REFLECTION_PROMPT.to_owned(),
                        messages: vec![Message::new("user", &body)],
                        replay_policy: aone_chat::retry::ReplayPolicy::ReadOnly,
                        timeout: REFLECTION_TIMEOUT,
                    };
                    let (outcome, _) = gateway.run(
                        &turn.plan,
                        &request,
                        &worker_flag_for_thread,
                        &mut |_| {},
                    );
                    if let Outcome::Completed { text, .. } = outcome {
                        if let Some(result) = parse_model_reflection_response(&text) {
                            if worker_cancel_for_thread.is_cancelled() {
                                return;
                            }
                            let stored = worker_handle.store_model_reflection_result(
                                turn.character.clone(),
                                &turn.decision,
                                &result,
                                worker_now(),
                            );
                            // The Brain accepted it; merge the same hint into the Self-Model.
                            // Model output is checked like outgoing text before it is persisted.
                            if matches!(stored, Ok(true)) && !looks_secret_bearing(&result.hint) {
                                if let Some(emotion) = &emotion {
                                    let _ = emotion.publish_reflection_hint(
                                        &turn.character,
                                        &result.hint,
                                        &worker_cancel_for_thread,
                                    );
                                }
                            }
                        }
                    }
                }));
                exit_guard.exit_code = Some(if outcome.is_ok() { 0 } else { 1 });
                let _ = done_tx.send(());
            });
        let worker = match spawned {
            Ok(worker) => worker,
            Err(_) => return false,
        };
        *worker_slot = Some(worker);
        *self.worker_done.lock().unwrap_or_else(|error| error.into_inner()) = Some(done_rx);
        drop(worker_slot);

        // No provider call can start until the durable per-character budget commits.
        let reserved = !worker_cancel.is_cancelled()
            && matches!(
                handle.reserve_model_reflection(
                    reserve_character,
                    &reserve_decision,
                    &reserve_reply,
                    false,
                    now(),
                ),
                Ok(true)
            );
        let should_start = reserved && !worker_cancel.is_cancelled();
        let _ = start_tx.send(should_start);
        should_start
    }
}


impl Drop for ModelReflector {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use aone_app::brain::{BrainStage, ReflectionMode, UserNameLookupUnavailable};
    use aone_app::brain_runtime::BrainRuntimeService;
    use aone_app::memory_emotion::MemoryEmotionServices;
    use aone_chat::gateway::{GatewayConfig, ModelProvider};
    use aone_chat::retry::ProviderError;
    use aone_chat::state::ProviderRuntimeState;
    use std::sync::atomic::AtomicBool;

    struct NoName;
    impl UserNameReader for NoName {
        fn current_user_name(
            &self,
            _: &CharacterId,
        ) -> Result<Option<String>, UserNameLookupUnavailable> {
            Ok(None)
        }
    }

    /// Answers with a review, or (when `block`) waits until it is cancelled and then answers anyway.
    struct Reviewer {
        block: bool,
        started: Arc<AtomicBool>,
    }
    impl ModelProvider for Reviewer {
        fn stream(
            &self,
            _: &Route,
            _: &ModelRequest,
            cancel: &AtomicBool,
            emit: &mut dyn FnMut(&str),
        ) -> Result<String, ProviderError> {
            self.started.store(true, Ordering::SeqCst);
            while self.block && !cancel.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            let text = r#"{"issue":true,"hint":"Confirm the calendar date before answering."}"#;
            emit(text);
            Ok(text.to_owned())
        }
    }

    struct Rig {
        dir: tempfile::TempDir,
        runtime: aone_app::Runtime,
        brain: BrainHandle,
        emotion: EmotionHandle,
        reflector: ModelReflector,
        started: Arc<AtomicBool>,
        kira: CharacterId,
    }

    fn rig(block: bool) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let profiles = ["kira", "ren", "mika"]
            .into_iter()
            .map(|name| aone_emotional_engine::CharacterProfile {
                id: aone_emotional_engine::CharacterId::new(name).unwrap(),
                display_name: name.to_owned(),
                identity_version: 1,
                baseline_traits: aone_emotional_engine::learning::DEFAULT_BASELINE
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), *value))
                    .collect(),
            })
            .collect();
        let emotion_directory = dir.path().join("emotion");
        let checkpoint_store = Arc::new(
            crate::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
                emotion_directory.clone(),
            ),
        );
        let services = MemoryEmotionServices::new(
            checkpoint_store,
            emotion_directory,
            dir.path().join("memory"),
            profiles,
            Arc::new(aone_core::kernel::SystemClock),
        )
        .unwrap();
        let brain_service = BrainRuntimeService::new(dir.path());
        let brain = brain_service.handle();
        let (builder, emotion, _) =
            services.register_into(aone_app::RuntimeBuilder::new().register(brain_service));
        let mut runtime = builder.build().unwrap();
        runtime.start().unwrap();
        let started = Arc::new(AtomicBool::new(false));
        let reflector = ModelReflector::new(Arc::new(ModelGateway::new(
            Arc::new(Reviewer { block, started: Arc::clone(&started) }),
            Arc::new(ProviderRuntimeState::new()),
            Arc::new(aone_core::kernel::SystemMonotonic::default()),
            GatewayConfig::default(),
        )));
        reflector.attach_emotion(emotion.clone());
        Rig {
            dir,
            runtime,
            brain,
            emotion,
            reflector,
            started,
            kira: CharacterId::new("kira".to_owned()).unwrap(),
        }
    }

    fn spawn_review(rig: &Rig, cancel: CancelToken) -> bool {
        let mut decision = BrainDecision::default();
        decision.stage = BrainStage::Deep;
        decision.reflection = ReflectionMode::Model;
        rig.reflector.spawn(
            &rig.brain,
            Arc::new(NoName),
            ReflectionTurn {
                character: rig.kira.clone(),
                decision,
                plan: vec![Route {
                        minimal_thinking: false,
                    id: "r".into(),
                    provider: "ollama".into(),
                    model: "m".into(),
                    kind: aone_chat::route::Kind::Local,
                    is_google: false,
                    supports_vision: false,
                    vision_enabled: false,
                }],
                user_text: "When is the meeting?".into(),
                reply: "The meeting is on your calendar. ".repeat(4),
            },
            cancel,
        )
    }

    fn wait_until(mut done: impl FnMut() -> bool) {
        let t = std::time::Instant::now();
        while !done() {
            assert!(t.elapsed() < Duration::from_secs(10), "timed out");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    const TOOL: &str =
        r#"[{"status":"ok","tool":"calendar","capability":"calendar","confidence":0.9}]"#;

    #[test]
    fn tool_evidence_then_review_publishes_one_hint_to_brain_and_self_model() {
        let mut rig = rig(false);
        let id = aone_emotional_engine::CharacterId::new("kira").unwrap();
        rig.emotion.observe_tool_evidence(&id, TOOL, None).unwrap();
        assert!(rig.emotion.view(&id).unwrap().inferred_capabilities.contains(&"calendar".to_owned()));
        assert!(spawn_review(&rig, CancelToken::new()));
        wait_until(|| rig.emotion.view(&id).unwrap().active_reflection.is_some());
        assert_eq!(
            rig.emotion.view(&id).unwrap().active_reflection.unwrap().text,
            "Confirm the calendar date before answering."
        );
        assert!(rig.brain.status(rig.kira.clone(), unix_now(), &[]).unwrap().hint_pending);
        rig.emotion
            .record_user_confirmed_capability(&id, "calendar", "user:1", 0.9, None, false)
            .unwrap();
        assert!(rig.emotion.view(&id).unwrap().verified_capabilities.contains(&"calendar".to_owned()));
        rig.reflector.shutdown();
        rig.runtime.shutdown();
        drop(rig.dir);
    }

    #[test]
    fn cancelling_the_chat_request_during_a_review_commits_nothing() {
        let mut rig = rig(true);
        let id = aone_emotional_engine::CharacterId::new("kira").unwrap();
        rig.emotion.observe_tool_evidence(&id, TOOL, None).unwrap();
        let request = CancelToken::new();
        assert!(spawn_review(&rig, request.clone()));
        wait_until(|| rig.started.load(Ordering::SeqCst));
        request.cancel();
        wait_until(|| !rig.reflector.busy.load(Ordering::Acquire));
        assert!(rig.emotion.view(&id).unwrap().active_reflection.is_none());
        assert!(!rig.brain.status(rig.kira.clone(), unix_now(), &[]).unwrap().hint_pending);
        rig.runtime.shutdown();
    }

    #[test]
    fn shutdown_during_an_active_review_is_bounded_and_precedes_emotion_stop() {
        let mut rig = rig(true);
        let id = aone_emotional_engine::CharacterId::new("kira").unwrap();
        rig.emotion.observe_tool_evidence(&id, TOOL, None).unwrap();
        assert!(spawn_review(&rig, CancelToken::new()));
        wait_until(|| rig.started.load(Ordering::SeqCst));
        let t = std::time::Instant::now();
        rig.reflector.shutdown();
        assert!(t.elapsed() < Duration::from_secs(2));
        assert!(!rig.reflector.busy.load(Ordering::Acquire), "worker finished before Emotion stops");
        assert!(rig.emotion.view(&id).unwrap().active_reflection.is_none());
        assert!(!spawn_review(&rig, CancelToken::new()), "no new review after shutdown");
        rig.runtime.shutdown();
    }

    #[test]
    fn ordinary_text_may_be_reviewed() {
        assert!(!looks_secret_bearing("Please explain how the cache works."));
        assert!(!looks_secret_bearing("سلام، امروز چطوری؟"));
    }

    #[test]
    fn credential_like_text_never_leaves_the_host() {
        assert!(looks_secret_bearing("my api_key is abc"));
        assert!(looks_secret_bearing("Authorization: Basic abc"));
        assert!(looks_secret_bearing(
            "use AIzaSyA1234567890abcdefghijklmnopqrstu now"
        ));
        assert!(looks_secret_bearing(&format!("token {}", "a1".repeat(20))));
        assert!(looks_secret_bearing("-----BEGIN PRIVATE KEY-----"));
    }
}
