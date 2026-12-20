//! Approval checkpoint: ticket binding, durable pending payload and restore of a paused Run.
//! Part of the single Run Authority in `engine`; it owns no state of its own.

#[allow(unused_imports)]
use super::*;


/// Check that the durable pending row is the exact approval held by this live Run.
/// A privacy marker is accepted only as the single-field, non-restorable marker emitted
/// for an in-memory approval whose checkpoint contains sensitive data.
pub(super) fn pending_payload_matches(payload: &str, expected: &Pending) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
        return false;
    };
    if value.as_object().is_some_and(|object| {
        object.len() == 1
            && object
                .get("checkpoint_unavailable")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
    }) {
        return true;
    }
    value.get("tool").and_then(serde_json::Value::as_str) == Some(expected.call.tool.as_str())
        && value.get("args").and_then(serde_json::Value::as_str) == Some(expected.call.args.as_str())
        && value.get("summary").and_then(serde_json::Value::as_str) == Some(expected.summary.as_str())
        && value.get("expires").and_then(serde_json::Value::as_i64) == Some(expected.expires)
        && value.get("nonce").and_then(serde_json::Value::as_str) == Some(expected.nonce.as_str())
        && value.get("ticket").and_then(serde_json::Value::as_str) == Some(expected.ticket.as_str())
}


pub fn ticket(
    run_id: &str,
    call: &Call,
    policy: &str,
    expires: i64,
    nonce: &str,
    capability: &str,
) -> String {
    let mut h = Sha256::new();
    for part in [
        run_id,
        &call.tool,
        &call.args,
        policy,
        &expires.to_string(),
        nonce,
        capability,
    ] {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part.as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}


impl<'a> Engine<'a> {
    pub(super) fn pending_payload(&self, st: &RunState, p: &Pending, actions: &dyn ActionPort) -> String {
        use serde_json::json;
        let remaining = st.budget.remaining((self.mono)());
        let base = json!({"tool": p.call.tool, "args": p.call.args, "summary": p.summary,
            "expires": p.expires, "nonce": p.nonce, "ticket": p.ticket});
        let mut full = base.clone();
        full["checkpoint"] = json!({"v": CHECKPOINT_VERSION, "character": st.character, "text": st.text,
            "messages": st.messages.iter().map(|m| json!([m.role, m.content])).collect::<Vec<_>>(),
            "turns_left": st.budget.turns_left(), "remaining_ms": remaining.as_millis() as u64,
            "step_no": st.step_no, "allowed": st.allowed, "triage": st.triage, "escalate_on": st.escalate_on});
        let text = full.to_string();
        if text.len() > CHECKPOINT_LIMIT || actions.redact(&text) != text {
            // Any checkpoint rejected for size/privacy is memory-only. Persist no args, ticket or nonce:
            // a UI save must not turn a non-restorable approval into a disk-resident secret.
            return serde_json::json!({"checkpoint_unavailable": true}).to_string();
        }
        text
    }

    /// Rebuild a paused Run from the durable pending record. Nothing executes: the owner must answer via
    /// `resume`, and the restored Run does not regain already-consumed turn or active-time budget.
    pub fn restore(
        &mut self,
        run_id: &str,
        limits: Limits,
    ) -> Result<Option<RunState>, EngineError> {
        let rec = self.store.get(run_id)?;
        let Some(scope) = self.store.scope(run_id)? else {
            return Ok(None);
        };
        if scope.policy_version != self.policy_version {
            return Ok(None);
        }
        if rec.status != "paused" {
            return Ok(None);
        }
        let Some((_, payload)) = self
            .store
            .pending_all()?
            .into_iter()
            .find(|(id, _)| id == run_id)
        else {
            return Ok(None);
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&payload) else {
            return Ok(None);
        };
        let (Some(cp), Some(tool), Some(args)) =
            (v.get("checkpoint"), v["tool"].as_str(), v["args"].as_str())
        else {
            return Ok(None);
        };
        if cp["v"].as_u64() != Some(CHECKPOINT_VERSION)
            || cp["character"].as_str() != Some(rec.character.as_str())
        {
            return Ok(None);
        }
        let messages: Vec<Message> = cp["messages"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|m| {
                        Some(Message {
                            role: m.get(0)?.as_str()?.to_owned(),
                            content: m.get(1)?.as_str()?.to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let remaining =
            Duration::from_millis(cp["remaining_ms"].as_u64().unwrap_or(0)).min(limits.max_active);
        let turns = scope.turns_left;
        let pending = Pending {
            call: Call {
                tool: tool.to_owned(),
                args: args.to_owned(),
            },
            summary: v["summary"].as_str().unwrap_or("").to_owned(),
            expires: v["expires"].as_i64().unwrap_or(0),
            nonce: v["nonce"].as_str().unwrap_or("").to_owned(),
            ticket: v["ticket"].as_str().unwrap_or("").to_owned(),
        };
        let mut budget = Budget::new(turns, remaining, (self.mono)());
        budget.pause((self.mono)());
        let strings = |k: &str| {
            cp[k]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        Ok(Some(RunState {
            run_id: run_id.to_owned(),
            status: Status::Paused,
            sequence: rec.sequence,
            messages,
            pending: Some(pending),
            output: String::new(),
            error: String::new(),
            events: VecDeque::new(),
            metrics: RunMetrics::default(),
            subscribers: Vec::new(),
            budget,
            repeat: RepeatGuard::default(),
            step_no: cp["step_no"].as_u64().unwrap_or(0) as u32,
            last: None,
            allowed: cp["allowed"].as_array().map(|_| strings("allowed")),
            triage: cp["triage"].as_bool().unwrap_or(false),
            escalate_on: strings("escalate_on"),
            escalate: false,
            restored: true,
            character: rec.character,
            text: cp["text"].as_str().unwrap_or("").to_owned(),
            session: scope.session,
            conversation: scope.conversation,
            profile: scope.profile,
        }))
    }
}

impl RunStore {
    /// The one deliberate change of a Run's identity scope: a profile handoff. Session, conversation and
    /// policy version stay immutable; the profile and the remaining budget move together or not at all.
    pub(crate) fn handoff_scope(&self, run_id: &str, s: &Scope, now: i64) -> Result<(), StoreError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE run_scope SET profile=?2, turns_left=?3, remaining_ms=?4, updated_at=?5 WHERE run_id=?1",
            rusqlite::params![run_id, s.profile, s.turns_left, s.remaining_ms as i64, now],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(run_id.to_owned()));
        }
        Ok(())
    }
}
