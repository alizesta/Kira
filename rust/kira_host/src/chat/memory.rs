use super::*;

const MEMORY_PROMPT_BUDGET: usize = 4_000;

impl ChatService {
    /// Attach the same Runtime-owned Memory handle already used by observation and Brain.
    pub fn attach_memory(
        &self,
        handle: kira_app::memory_emotion::MemoryHandle,
    ) -> Result<(), &'static str> {
        let mut current = lock(&self.memory);
        if current.is_some() {
            return Err("Memory is already attached to this ChatService");
        }
        *current = Some(handle);
        Ok(())
    }

    pub(super) fn reap_finished_workers(&self) {
        let mut workers = lock(&self.worker_handles);
        let mut index = 0;
        while index < workers.len() {
            if workers[index].is_finished() {
                let finished = workers.swap_remove(index);
                let _ = finished.join();
            } else {
                index += 1;
            }
        }
    }

    /// Stop admitting work, cancel live requests and join chat/compaction workers before Runtime teardown.
    pub fn shutdown_workers(&self) {
        let admission = lock(&self.admission_gate);
        self.shutdown_started.store(true, Ordering::Release);
        self.registry.cancel_all_live();
        self.compaction_cancel.store(true, Ordering::Release);
        drop(admission);

        let workers = std::mem::take(&mut *lock(&self.worker_handles));
        for worker in workers {
            if worker.thread().id() != std::thread::current().id() {
                let _ = worker.join();
            }
        }
    }

    /// Wall time for Brain work in a turn: the Emotion clock when attached (SELF-09).
    pub(super) fn turn_now(&self) -> f64 {
        lock(&self.emotion)
            .as_ref()
            .map_or_else(unix_now, kira_app::memory_emotion::EmotionHandle::now_seconds)
    }

    /// Bounded long-term memory block for this turn (OPT-085). Memory is best effort: any
    /// failure or missing handle yields an empty block and never fails or delays Chat.
    pub(super) fn memory_block(&self, character: &str, user_text: &str) -> String {
        let Some(memory) = lock(&self.memory).clone() else {
            return String::new();
        };
        let Ok(cid) = CharacterId::new(character) else {
            return String::new();
        };
        memory
            .build_context(&cid, &[], false, Some(user_text), MEMORY_PROMPT_BUDGET)
            .unwrap_or_default()
    }

    /// Resolve a previously learned user-language app label using this character's Memory only.
    pub(super) fn lookup_desktop_app_alias(
        &self,
        character: &CharacterId,
        alias: &str,
    ) -> Result<Option<String>, ()> {
        if !valid_desktop_app_alias(alias) {
            return Ok(None);
        }
        let memory = lock(&self.memory).clone().ok_or(())?;
        let facts = memory.retrieve(character, alias, 16).map_err(|_| ())?;
        let expected = normalize_desktop_app_alias(alias);
        let mut found: Option<String> = None;
        for fact in facts {
            if fact.predicate != "note" || fact.status != "active" {
                continue;
            }
            let Some((stored_alias, canonical)) = parse_desktop_app_alias_note(&fact.value) else {
                continue;
            };
            if normalize_desktop_app_alias(stored_alias) != expected {
                continue;
            }
            match &found {
                Some(existing)
                    if normalize_desktop_app_alias(existing)
                        != normalize_desktop_app_alias(canonical) =>
                {
                    // Conflicting learned names are not safe to resolve automatically.
                    return Err(());
                }
                Some(_) => {}
                None => found = Some(canonical.to_owned()),
            }
        }
        Ok(found)
    }

    /// Learn only from one successful model-issued app launch, never from a guess or failed action.
    pub(super) fn remember_desktop_app_alias(
        &self,
        character: &CharacterId,
        alias: &str,
        exchanges: &[ToolExchange],
        request_id: &str,
    ) {
        if !valid_desktop_app_alias(alias) {
            return;
        }
        let Some(raw_canonical) = successful_desktop_app_target(exchanges) else {
            return;
        };
        let Some(canonical) = canonical_desktop_app_name(raw_canonical) else {
            return;
        };
        if normalize_desktop_app_alias(alias) == normalize_desktop_app_alias(&canonical) {
            return;
        }
        let memory = match lock(&self.memory).clone() {
            Some(memory) => memory,
            None => return,
        };
        match self.lookup_desktop_app_alias(character, alias) {
            Ok(Some(existing)) => {
                if normalize_desktop_app_alias(&existing)
                    == normalize_desktop_app_alias(&canonical)
                {
                    return;
                }
                // Never create a second, conflicting interpretation for the same alias.
                telemetry::record(RuntimeEvent {
                    component: "chat".to_owned(),
                    operation: "desktop_app_alias_memory".to_owned(),
                    status: "conflict".to_owned(),
                    duration_ms: None,
                    trace_id: Some(request_id.to_owned()),
                    details: Vec::new(),
                });
                return;
            }
            Ok(None) => {}
            Err(()) => return,
        }
        let note = format!(
            "{DESKTOP_APP_ALIAS_NOTE_PREFIX}{} => {}",
            alias.trim(),
            canonical.trim()
        );
        if note.chars().count() > 200 {
            return;
        }
        let status = if memory.add_note(character, &note, None).is_ok() {
            "stored"
        } else {
            "rejected"
        };
        telemetry::record(RuntimeEvent {
            component: "chat".to_owned(),
            operation: "desktop_app_alias_memory".to_owned(),
            status: status.to_owned(),
            duration_ms: None,
            trace_id: Some(request_id.to_owned()),
            details: Vec::new(),
        });
    }

}
