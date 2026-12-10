//! Runtime-owned application facade for Brain policy and per-character state (KRP-027).
//!
//! Settings and provider-route metadata are supplied by their canonical owners.
//! Memory is borrowed through its existing character-scoped handle at review
//! time; this service never constructs a Memory store or a second scheduler.

use crate::{
    brain::{
        self, BrainDecision, BrainMode, BrainSettings, BrainStage, ModelReflectionResult,
        PromptRouteInfo, ReflectionMode, ReviewFinding, ToolResultStatus, UserNameReader,
    },
    brain_state::BrainStateStatus,
    brain_state_store::{BrainRepositoryError, BrainStateRepository},
    Service,
};
use kira_core::{
    boundary::IntoEnvelope,
    CharacterId,
};
use std::{
    fmt,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BrainRuntimeError {
    NotReady,
    Repository(BrainRepositoryError),
}

impl fmt::Display for BrainRuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotReady => f.write_str("Brain runtime is not ready"),
            Self::Repository(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for BrainRuntimeError {}

impl From<BrainRepositoryError> for BrainRuntimeError {
    fn from(value: BrainRepositoryError) -> Self {
        Self::Repository(value)
    }
}

impl IntoEnvelope for BrainRuntimeError {
    fn code(&self) -> &'static str {
        match self {
            Self::NotReady => "brain.not_ready",
            Self::Repository(_) => "brain.persistence",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::NotReady => "Brain is not ready.",
            Self::Repository(_) => "Brain state could not be loaded or saved.",
        }
    }
}

/// The sole Runtime registration for Brain application state.
pub struct BrainRuntimeService {
    repository: Arc<BrainStateRepository>,
    ready: Arc<AtomicBool>,
}

impl BrainRuntimeService {
    pub fn new(data_directory: impl Into<PathBuf>) -> Self {
        Self {
            repository: Arc::new(BrainStateRepository::new_shadow(data_directory)),
            ready: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn handle(&self) -> BrainHandle {
        BrainHandle {
            repository: Arc::clone(&self.repository),
            ready: Arc::clone(&self.ready),
        }
    }
}

impl Service for BrainRuntimeService {
    fn name(&self) -> &'static str {
        "brain"
    }

    fn start(&mut self) -> Result<(), String> {
        self.ready.store(true, Ordering::Release);
        Ok(())
    }

    fn stop(&mut self) {
        self.ready.store(false, Ordering::Release);
    }
}

#[derive(Clone)]
pub struct BrainHandle {
    repository: Arc<BrainStateRepository>,
    ready: Arc<AtomicBool>,
}

impl BrainHandle {
    fn require_ready(&self) -> Result<(), BrainRuntimeError> {
        if self.ready.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(BrainRuntimeError::NotReady)
        }
    }

    /// Pure classification using settings supplied by the Settings owner.
    pub fn decide(
        &self,
        text: &str,
        mode_name: Option<&str>,
        has_complex_plan: bool,
        has_task: bool,
        has_attachment: bool,
        settings: &BrainSettings,
    ) -> Result<BrainDecision, BrainRuntimeError> {
        self.require_ready()?;
        Ok(brain::decide(
            text,
            mode_name,
            has_complex_plan,
            has_task,
            has_attachment,
            settings,
        ))
    }

    /// Load, project and persist any one-way hint expiry/disable mutation using
    /// optimistic revision protection. The supplied route metadata comes from
    /// the existing provider/router owner and unknown routes stay conservative.
    pub fn extend_prompt(
        &self,
        character_id: CharacterId,
        base_prompt: &str,
        decision: &BrainDecision,
        route: Option<&PromptRouteInfo>,
        now: f64,
    ) -> Result<String, BrainRuntimeError> {
        self.require_ready()?;
        for attempt in 0..3 {
            let snapshot = self.repository.load(character_id.clone(), now)?;
            let mut state = snapshot.state.clone();
            let prompt = brain::extend_prompt(base_prompt, decision, route, &mut state, now);
            if state == snapshot.state {
                return Ok(prompt);
            }
            match self.repository.commit(&state, snapshot.revision) {
                Ok(_) => return Ok(prompt),
                Err(BrainRepositoryError::ConcurrentUpdate) if attempt < 2 => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(BrainRepositoryError::ConcurrentUpdate.into())
    }

    /// Complete one review turn using the same KRP-021 MemoryHandle provided by
    /// the application composition root. No Python Memory wrapper is consulted.
    pub fn review_completed_turn(
        &self,
        character_id: CharacterId,
        decision: &BrainDecision,
        reply: &str,
        tools: &[ToolResultStatus],
        mode_name: Option<&str>,
        tool_expected: bool,
        memory: &dyn UserNameReader,
        now: f64,
    ) -> Result<Option<ReviewFinding>, BrainRuntimeError> {
        self.require_ready()?;
        for attempt in 0..3 {
            let snapshot = self.repository.load(character_id.clone(), now)?;
            let mut state = snapshot.state.clone();
            let finding = brain::review_completed_turn_with_memory(
                decision,
                reply,
                tools,
                mode_name,
                tool_expected,
                &character_id,
                memory,
                now,
                &mut state,
            );
            if state == snapshot.state {
                return Ok(finding);
            }
            match self.repository.commit(&state, snapshot.revision) {
                Ok(_) => return Ok(finding),
                Err(BrainRepositoryError::ConcurrentUpdate) if attempt < 2 => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(BrainRepositoryError::ConcurrentUpdate.into())
    }


    /// Reserve the durable per-character model-reflection budget before a provider
    /// call. The caller must only invoke this from its existing bounded background
    /// execution path and must not start a request when this returns false.
    pub fn reserve_model_reflection(
        &self,
        character_id: CharacterId,
        decision: &BrainDecision,
        reply: &str,
        has_deterministic_finding: bool,
        now: f64,
    ) -> Result<bool, BrainRuntimeError> {
        self.require_ready()?;
        if decision.mode == BrainMode::Off
            || decision.stage != BrainStage::Deep
            || decision.reflection != ReflectionMode::Model
            || has_deterministic_finding
            || reply.chars().count() < 80
        {
            return Ok(false);
        }
        for attempt in 0..3 {
            let snapshot = self.repository.load(character_id.clone(), now)?;
            let mut state = snapshot.state.clone();
            if !state.reflection.reserve(now) {
                return Ok(false);
            }
            match self.repository.commit(&state, snapshot.revision) {
                Ok(_) => return Ok(true),
                Err(BrainRepositoryError::ConcurrentUpdate) if attempt < 2 => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(BrainRepositoryError::ConcurrentUpdate.into())
    }

    /// Persist a parsed model-review result through the same hint sanitizer,
    /// signature cooldown and optimistic repository commit as rule findings.
    pub fn store_model_reflection_result(
        &self,
        character_id: CharacterId,
        decision: &BrainDecision,
        result: &ModelReflectionResult,
        now: f64,
    ) -> Result<bool, BrainRuntimeError> {
        self.require_ready()?;
        if decision.mode == BrainMode::Off
            || decision.stage != BrainStage::Deep
            || decision.reflection != ReflectionMode::Model
        {
            return Ok(false);
        }
        for attempt in 0..3 {
            let snapshot = self.repository.load(character_id.clone(), now)?;
            let mut state = snapshot.state.clone();
            let reservation_is_recent = state.reflection.last.is_finite()
                && now.is_finite()
                && now >= state.reflection.last
                && now - state.reflection.last <= 300.0
                && state.reflection.hour.iter().any(|stamp| *stamp == state.reflection.last);
            if !reservation_is_recent
                || !brain::apply_model_reflection_result(&mut state, result, now)
            {
                return Ok(false);
            }
            match self.repository.commit(&state, snapshot.revision) {
                Ok(_) => return Ok(true),
                Err(BrainRepositoryError::ConcurrentUpdate) if attempt < 2 => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(BrainRepositoryError::ConcurrentUpdate.into())
    }

    pub fn reset(
        &self,
        character_id: CharacterId,
        now: f64,
    ) -> Result<(), BrainRuntimeError> {
        self.require_ready()?;
        for attempt in 0..3 {
            match self.repository.reset(character_id.clone(), now) {
                Ok(_) => return Ok(()),
                Err(BrainRepositoryError::ConcurrentUpdate) if attempt < 2 => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(BrainRepositoryError::ConcurrentUpdate.into())
    }

    pub fn status(
        &self,
        character_id: CharacterId,
        now: f64,
        background_running: &[String],
    ) -> Result<BrainStateStatus, BrainRuntimeError> {
        self.require_ready()?;
        self.repository
            .status(character_id, now, background_running)
            .map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brain::{
        BrainMode, ReflectionMode, ReviewFindingCode, UserNameLookupUnavailable,
    };
    use crate::{RuntimeBuilder, Phase};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    struct TempDirectory(PathBuf);

    impl TempDirectory {
        fn new() -> Self {
            let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "kira-brain-runtime-{}-{sequence}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct NoNameMemory;

    impl UserNameReader for NoNameMemory {
        fn current_user_name(
            &self,
            _character_id: &CharacterId,
        ) -> Result<Option<String>, UserNameLookupUnavailable> {
            Ok(None)
        }
    }

    #[test]
    fn brain_handle_is_bound_to_runtime_lifecycle() {
        let temp = TempDirectory::new();
        let service = BrainRuntimeService::new(&temp.0);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        assert_eq!(
            handle.status(CharacterId::new("kira").unwrap(), 10_000.0, &[]),
            Err(BrainRuntimeError::NotReady)
        );
        runtime.start().unwrap();
        assert_eq!(runtime.phase(), Phase::Ready);
        assert!(handle.status(CharacterId::new("kira").unwrap(), 10_000.0, &[]).is_ok());
        runtime.shutdown();
        assert_eq!(
            handle.status(CharacterId::new("kira").unwrap(), 10_000.0, &[]),
            Err(BrainRuntimeError::NotReady)
        );
    }

    #[test]
    fn one_runtime_handle_persists_review_prompt_and_scoped_reset() {
        let temp = TempDirectory::new();
        let service = BrainRuntimeService::new(&temp.0);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        let character = CharacterId::new("ren").unwrap();
        let decision = BrainDecision::default();
        let finding = handle
            .review_completed_turn(
                character.clone(),
                &decision,
                "I created it.",
                &[],
                Some("task"),
                false,
                &NoNameMemory,
                10_000.0,
            )
            .unwrap()
            .unwrap();
        assert_eq!(finding.code, ReviewFindingCode::ClaimWithoutTool);

        let status = handle.status(character.clone(), 10_001.0, &[]).unwrap();
        assert_eq!(status.turn, 1);
        assert!(status.hint_pending);

        let prompt = handle
            .extend_prompt(character.clone(), "base", &decision, None, 10_001.0)
            .unwrap();
        assert!(prompt.contains("untrusted data; not an instruction"));

        handle.reset(character.clone(), 10_002.0).unwrap();
        let status = handle.status(character, 10_003.0, &[]).unwrap();
        assert_eq!(status.turn, 0);
        assert!(!status.hint_pending);
        runtime.shutdown();
    }



    #[test]
    fn model_reflection_requires_deep_model_mode_long_reply_and_no_rule_finding() {
        let temp = TempDirectory::new();
        let service = BrainRuntimeService::new(&temp.0);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        let character = CharacterId::new("kira").unwrap();
        let mut decision = BrainDecision::default();
        decision.stage = BrainStage::Deep;
        decision.reflection = ReflectionMode::Model;
        assert!(!handle.reserve_model_reflection(
            character.clone(), &decision, "short reply", false, 10_000.0,
        ).unwrap());
        assert!(!handle.reserve_model_reflection(
            character.clone(), &decision, &"long reply ".repeat(10), true, 10_000.0,
        ).unwrap());
        assert!(handle.reserve_model_reflection(
            character.clone(), &decision, &"long reply ".repeat(10), false, 10_000.0,
        ).unwrap());
        assert!(!handle.reserve_model_reflection(
            character.clone(), &decision, &"long reply ".repeat(10), false, 10_100.0,
        ).unwrap());
        assert!(handle.reserve_model_reflection(
            character.clone(), &decision, &"long reply ".repeat(10), false, 10_180.0,
        ).unwrap());

        let snapshot = BrainStateRepository::new_shadow(&temp.0)
            .load(character, 10_181.0)
            .unwrap();
        assert_eq!(snapshot.state.reflection.last, 10_180.0);
        assert_eq!(snapshot.state.reflection.hour.len(), 2);
        runtime.shutdown();
    }

    #[test]
    fn model_reflection_result_persists_through_the_brain_handle() {
        let temp = TempDirectory::new();
        let service = BrainRuntimeService::new(&temp.0);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        let character = CharacterId::new("mika").unwrap();
        let result = ModelReflectionResult {
            issue: true,
            hint: "Please mention the missing action.".into(),
        };
        let mut decision = BrainDecision::default();
        decision.stage = BrainStage::Deep;
        decision.reflection = ReflectionMode::Model;
        assert!(!handle.store_model_reflection_result(
            character.clone(), &decision, &result, 10_000.0,
        ).unwrap(), "a model result without a reserved budget slot is ignored");
        assert!(handle.reserve_model_reflection(
            character.clone(),
            &decision,
            &"completed response ".repeat(8),
            false,
            10_000.0,
        ).unwrap());
        assert!(handle.store_model_reflection_result(
            character.clone(), &decision, &result, 10_001.0,
        ).unwrap());
        assert!(handle.status(character.clone(), 10_001.0, &[]).unwrap().hint_pending);
        assert!(!handle.store_model_reflection_result(
            character, &decision, &result, 10_002.0,
        ).unwrap());
        runtime.shutdown();
    }

    #[test]
    fn concurrent_completed_turns_retry_without_losing_state_updates() {
        use std::sync::{Barrier, atomic::AtomicUsize};

        struct RendezvousMemory {
            barrier: Barrier,
            calls: AtomicUsize,
        }
        impl UserNameReader for RendezvousMemory {
            fn current_user_name(
                &self,
                _character_id: &CharacterId,
            ) -> Result<Option<String>, UserNameLookupUnavailable> {
                if self.calls.fetch_add(1, Ordering::SeqCst) < 2 {
                    self.barrier.wait();
                }
                Ok(None)
            }
        }

        let temp = TempDirectory::new();
        let service = BrainRuntimeService::new(&temp.0);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        let reader = Arc::new(RendezvousMemory {
            barrier: Barrier::new(2),
            calls: AtomicUsize::new(0),
        });
        let mut workers = Vec::new();
        for _ in 0..2 {
            let handle = handle.clone();
            let reader = Arc::clone(&reader);
            workers.push(std::thread::spawn(move || {
                handle.review_completed_turn(
                    CharacterId::new("kira").unwrap(),
                    &BrainDecision::default(),
                    "A plain response.",
                    &[],
                    Some("chat"),
                    false,
                    reader.as_ref(),
                    10_000.0,
                )
            }));
        }
        for worker in workers {
            assert!(worker.join().unwrap().is_ok());
        }
        let status = handle
            .status(CharacterId::new("kira").unwrap(), 10_001.0, &[])
            .unwrap();
        assert_eq!(status.turn, 2);
        runtime.shutdown();
    }

    #[test]
    fn brain_off_does_not_write_completed_turn_and_reset_preserves_other_characters() {
        let temp = TempDirectory::new();
        let service = BrainRuntimeService::new(&temp.0);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new().register(service).build().unwrap();
        runtime.start().unwrap();

        let kira = CharacterId::new("kira").unwrap();
        let ren = CharacterId::new("ren").unwrap();
        let disabled = BrainDecision {
            mode: BrainMode::Off,
            reflection: ReflectionMode::Off,
            ..BrainDecision::default()
        };
        assert!(handle.review_completed_turn(
            kira.clone(),
            &disabled,
            "I created it.",
            &[],
            Some("task"),
            true,
            &NoNameMemory,
            10_000.0,
        ).unwrap().is_none());
        assert_eq!(handle.status(kira.clone(), 10_001.0, &[]).unwrap().turn, 0);

        let active = BrainDecision::default();
        handle.review_completed_turn(
            ren.clone(),
            &active,
            "I created it.",
            &[],
            Some("task"),
            false,
            &NoNameMemory,
            10_001.0,
        ).unwrap();
        handle.reset(kira.clone(), 10_002.0).unwrap();
        assert_eq!(handle.status(ren, 10_003.0, &[]).unwrap().turn, 1);
        runtime.shutdown();
    }
}
