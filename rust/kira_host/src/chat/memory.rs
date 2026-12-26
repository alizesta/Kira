use super::*;

const MEMORY_PROMPT_BUDGET: usize = 4_000;
const SHORTCUT_NOTE_PREFIX: &str = "desktop-shortcut:v1:";

fn parse_shortcut_note(value: &str) -> Option<(&str, &str)> {
    let (phrase, keys) = value
        .strip_prefix(SHORTCUT_NOTE_PREFIX)?
        .split_once(" => ")?;
    Some((phrase.trim(), keys.trim()))
}

/// The chord of a turn that was exactly one successful key press. Closing apps and deleting are
/// never learned.
fn learnable_shortcut(exchanges: &[ToolExchange]) -> Option<&str> {
    let [only] = exchanges else {
        return None;
    };
    if only.is_error || only.call.name != "desktop_key_combo" {
        return None;
    }
    let keys = only.call.arguments.get("keys")?.as_str()?.trim();
    let lower = keys.to_ascii_lowercase().replace(' ', "");
    (!keys.is_empty() && keys.len() <= 40 && lower != "alt+f4" && !lower.ends_with("delete"))
        .then_some(keys)
}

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

    /// Bounded long-term memory block for this turn (OPT-085). Pending observations are
    /// drained with the worker's bounded flush timeout before reading shared character memory.
    /// Sync or context failures are reported through telemetry and never fail the Chat request.
    pub(super) fn memory_block(
        &self,
        character: &str,
        user_text: &str,
        request_id: &str,
    ) -> String {
        let Some(memory) = lock(&self.memory).clone() else {
            return String::new();
        };
        let Ok(cid) = CharacterId::new(character) else {
            return String::new();
        };

        // Chat observations are committed asynchronously. Drain them before reading the
        // character-scoped store so a new conversation cannot outrun a fact learned in another.
        let sync_started = std::time::Instant::now();
        match memory.flush_observations() {
            Ok(diagnostics) if !diagnostics.is_empty() => {
                telemetry::record(RuntimeEvent {
                    component: "memory".to_owned(),
                    operation: "chat_memory_sync".to_owned(),
                    status: "degraded".to_owned(),
                    duration_ms: Some(sync_started.elapsed().as_secs_f64() * 1_000.0),
                    trace_id: Some(request_id.to_owned()),
                    details: vec![("diagnostic_count".to_owned(), diagnostics.len().to_string())],
                });
            }
            Ok(_) => {}
            Err(_) => {
                // Keep using the last durable snapshot, but never hide that queued observations
                // could not be synchronized for this turn.
                telemetry::record(RuntimeEvent {
                    component: "memory".to_owned(),
                    operation: "chat_memory_sync".to_owned(),
                    status: "unavailable".to_owned(),
                    duration_ms: Some(sync_started.elapsed().as_secs_f64() * 1_000.0),
                    trace_id: Some(request_id.to_owned()),
                    details: vec![("stage".to_owned(), "flush".to_owned())],
                });
            }
        }

        match memory.build_context(&cid, &[], false, Some(user_text), MEMORY_PROMPT_BUDGET) {
            Ok(block) => block,
            Err(_) => {
                telemetry::record(RuntimeEvent {
                    component: "memory".to_owned(),
                    operation: "chat_memory_context".to_owned(),
                    status: "failed".to_owned(),
                    duration_ms: None,
                    trace_id: Some(request_id.to_owned()),
                    details: vec![("stage".to_owned(), "build_context".to_owned())],
                });
                String::new()
            }
        }
    }

    /// Fold messages that left the chat window into Memory, one chunk per turn. Call after the
    /// reply is delivered; it never fails the turn.
    pub(super) fn summarize_old_messages(&self, character: &str) {
        use kira_memory_engine::lifecycle::{
            HistoryMessage, DEFAULT_WINDOW, SUMMARY_CHUNK, SUMMARY_KEEP,
        };
        let Some(memory) = lock(&self.memory).clone() else {
            return;
        };
        let Ok(cid) = CharacterId::new(character) else {
            return;
        };
        let Ok(cursor) = memory.summary_cursor(&cid) else {
            return;
        };
        let keep = DEFAULT_WINDOW + SUMMARY_KEEP;
        let Ok(rows) = self
            .store
            .summary_chunk(character, cursor, keep, SUMMARY_CHUNK)
        else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        let chunk: Vec<_> = rows
            .into_iter()
            .map(|(id, role, content)| HistoryMessage {
                id: id.to_string(),
                role,
                content,
                state_labels: Vec::new(),
            })
            .collect();
        if let Err(error) = memory.add_summary_chunk(&cid, &chunk) {
            memory.report_observation_failure(&cid, "summary", &error);
        }
    }

    /// The chord the owner agreed to run for exactly this phrase; conflicts resolve to nothing.
    pub(super) fn lookup_learned_shortcut(
        &self,
        character: &CharacterId,
        phrase: &str,
    ) -> Option<String> {
        if !valid_desktop_app_alias(phrase) {
            return None;
        }
        let memory = lock(&self.memory).clone()?;
        let expected = normalize_desktop_app_alias(phrase);
        let mut found: Option<String> = None;
        for fact in memory.retrieve(character, phrase, 16).ok()? {
            if fact.predicate != "note" || fact.status != "active" {
                continue;
            }
            let Some((stored, keys)) = parse_shortcut_note(&fact.value) else {
                continue;
            };
            if normalize_desktop_app_alias(stored) != expected {
                continue;
            }
            if found.as_deref().is_some_and(|existing| existing != keys) {
                return None;
            }
            found = Some(keys.to_owned());
        }
        found
    }

    /// After a model turn that was one key press, ask the owner before remembering it.
    pub(super) fn offer_to_learn_shortcut(
        &self,
        character: &CharacterId,
        phrase: &str,
        exchanges: &[ToolExchange],
        ask: &dyn Fn(&str) -> bool,
    ) {
        let Some(keys) = learnable_shortcut(exchanges) else {
            return;
        };
        if !valid_desktop_app_alias(phrase)
            || self.lookup_learned_shortcut(character, phrase).is_some()
        {
            return;
        }
        let note = format!("{SHORTCUT_NOTE_PREFIX}{} => {keys}", phrase.trim());
        let Some(memory) = lock(&self.memory).clone() else {
            return;
        };
        if ask(&format!(
            "یاد بگیرم که از این به بعد «{}» یعنی {keys}، بدون پرسیدن از Gemini؟",
            phrase.trim()
        )) {
            let _ = memory.add_note(character, &note, None);
        }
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
                if normalize_desktop_app_alias(&existing) == normalize_desktop_app_alias(&canonical)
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

#[cfg(test)]
mod shortcut_tests {
    use super::*;

    fn exchange(name: &str, keys: &str, is_error: bool) -> ToolExchange {
        ToolExchange {
            call: ToolCall {
                id: "1".into(),
                name: name.into(),
                arguments: json!({"keys": keys}),
            },
            result: String::new(),
            is_error,
        }
    }

    #[test]
    fn only_one_successful_harmless_key_press_is_learnable() {
        let ok = exchange("desktop_key_combo", "ctrl+w", false);
        assert_eq!(
            learnable_shortcut(std::slice::from_ref(&ok)),
            Some("ctrl+w")
        );
        assert_eq!(learnable_shortcut(&[ok.clone(), ok]), None);
        for bad in [
            exchange("desktop_key_combo", "ctrl+w", true),
            exchange("desktop_key_combo", "Alt + F4", false),
            exchange("desktop_key_combo", "shift+delete", false),
            exchange("desktop_type_text", "x", false),
        ] {
            assert_eq!(learnable_shortcut(&[bad]), None);
        }
        assert_eq!(
            parse_shortcut_note("desktop-shortcut:v1:ببندش => ctrl+w"),
            Some(("ببندش", "ctrl+w"))
        );
        assert_eq!(parse_shortcut_note("desktop-app-alias:v1:a => b"), None);
    }
}
