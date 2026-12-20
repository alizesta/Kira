//! The Run execution loop: transitions, guarded steps, action execution and finalization.
//! Part of the single Run Authority in `engine`; it owns no state of its own.

#[allow(unused_imports)]
use super::*;

impl<'a> Engine<'a> {
    pub(super) fn scope_of(&self, st: &RunState) -> Scope {
        Scope {
            session: st.session.clone(),
            conversation: st.conversation.clone(),
            profile: st.profile.clone(),
            policy_version: self.policy_version.clone(),
            turns_left: st.budget.turns_left(),
            remaining_ms: st.budget.remaining((self.mono)()).as_millis() as u64,
        }
    }

    pub(super) fn apply_fx(
        &mut self,
        st: &mut RunState,
        target: Status,
        fx: &Effects,
    ) -> Result<(), EngineError> {
        let name = crate::NAMES
            .iter()
            .find(|(s, _)| *s == target)
            .map(|(_, n)| *n)
            .unwrap_or("failed");
        let rec = self
            .store
            .transact(&st.run_id, name, st.sequence, (self.now_unix)(), fx)?;
        st.status = target;
        st.sequence = rec.sequence;
        st.record_transition(rec.sequence, target);
        Ok(())
    }

    pub(super) fn to(&mut self, st: &mut RunState, target: Status) -> Result<(), EngineError> {
        let name = crate::NAMES
            .iter()
            .find(|(s, _)| *s == target)
            .map(|(_, n)| *n)
            .unwrap_or("failed");
        let rec = self
            .store
            .apply(&st.run_id, name, st.sequence, (self.now_unix)())?;
        st.status = target;
        st.sequence = rec.sequence;
        st.record_transition(rec.sequence, target);
        Ok(())
    }

    /// A Run always ends in a known state: failures become FAILED, never a dangling live status.
    pub(super) fn guard<F>(&mut self, st: &mut RunState, ports: &mut Ports, step: F) -> Result<(), EngineError>
    where
        F: FnOnce(&mut Self, &mut RunState, &mut Ports) -> Result<(), EngineError>,
    {
        if self.stop_if_cancelled(st, ports.cancel)? {
            return Ok(());
        }
        if let Err(err) = step(self, st, ports) {
            if !st.status.is_terminal() {
                st.error = err.to_string();
                self.to(st, Status::Failed)?;
            }
        }
        if st.status == Status::Paused {
            self.stop_if_cancelled(st, ports.cancel)?;
        }
        Ok(())
    }

    pub(super) fn stop_if_cancelled(&mut self, st: &mut RunState, cancel: &AtomicBool) -> Result<bool, EngineError> {
        if cancel.load(Ordering::SeqCst) && !st.status.is_terminal() {
            st.pending = None;
            self.to(st, Status::Cancelled)?;
        } else if !st.status.is_terminal()
            && st.status != Status::Paused
            && st.budget.expired((self.mono)())
        {
            st.pending = None;
            st.error = "time budget exhausted".into();
            self.to(st, Status::SafeStop)?;
        }
        Ok(cancel.load(Ordering::SeqCst) || st.status.is_terminal())
    }

    pub(super) fn run_loop(&mut self, st: &mut RunState, ports: &mut Ports) -> Result<(), EngineError> {
        while !self.stop_if_cancelled(st, ports.cancel)? {
            let first_turn = !st.messages.iter().any(|m| m.role == "assistant");
            let exhausted = st.budget.take_turn((self.mono)());
            if !exhausted.is_empty() {
                st.error = exhausted.into();
                return self.to(st, Status::SafeStop);
            }
            self.to(st, Status::ModelTurn)?;
            let reply = match ports.model.turn(&st.messages) {
                Ok(r) => r,
                Err(e) => {
                    if ports.cancel.load(Ordering::SeqCst) {
                        self.stop_if_cancelled(st, ports.cancel)?;
                        return Ok(());
                    }
                    st.error = e;
                    return self.to(st, Status::Failed);
                }
            };
            if self.stop_if_cancelled(st, ports.cancel)? {
                return Ok(());
            }
            let mut reply = reply;
            reply.calls.truncate(MAX_CALLS_PER_ROUND);
            let wanted = !reply.calls.is_empty() || !reply.errors.is_empty();
            let mut shown = reply.text.clone();
            if reply.native {
                for c in &reply.calls {
                    if !shown.is_empty() {
                        shown.push('\n');
                    }
                    match canonical_call(c) {
                        Ok(encoded) => shown.push_str(&encoded),
                        Err(_) => shown.push_str("(invalid tool request)"),
                    }
                }
            }
            if shown.is_empty() && wanted {
                shown = "(tool request)".to_owned();
            }
            st.messages.push(Message {
                role: "assistant".into(),
                content: shown,
            });
            if wanted && (st.triage || reply.calls.iter().any(|c| st.escalate_on.contains(&c.tool)))
            {
                st.escalate = true;
                st.output.clear();
                st.messages.pop();
                self.to(st, Status::Finalizing)?;
                return self.to(st, Status::Completed);
            }
            if !wanted {
                st.output = reply.text;
                self.to(st, Status::Finalizing)?;
                return self.to(st, Status::Completed);
            }
            self.to(st, Status::ActionPending)?;
            self.to(st, Status::PolicyCheck)?;
            let Some(call) = reply.calls.first().cloned() else {
                self.to(st, Status::ActionResult)?;
                self.feed(st, "?", "bad_args", &reply.errors.join("; "));
                continue;
            };
            if let Err(reason) = validate_call(&call) {
                self.to(st, Status::ActionResult)?;
                self.feed(st, &call.tool, "bad_args", reason);
                continue;
            }
            if st.budget.expired((self.mono)()) {
                st.error = "time budget exhausted".into();
                return self.to(st, Status::SafeStop);
            }
            self.execute(st, &call, false, ports)?;
            if self.stop_if_cancelled(st, ports.cancel)? {
                return Ok(());
            }
            if st.status != Status::ActionResult {
                return Ok(());
            }
            if first_turn && reply.calls.len() == 1 {
                if let Some((true, status, text)) = st.last.as_ref() {
                    if let Some(output) = ports.actions.direct_result_output(&call, status, text) {
                        st.output = output;
                        self.to(st, Status::Finalizing)?;
                        self.to(st, Status::Completed)?;
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn execute(
        &mut self,
        st: &mut RunState,
        call: &Call,
        confirmed: bool,
        ports: &mut Ports,
    ) -> Result<(), EngineError> {
        if st.allowed.as_ref().is_some_and(|a| !a.contains(&call.tool)) {
            self.to(st, Status::ActionResult)?;
            self.feed(
                st,
                &call.tool,
                "denied",
                "this capability is outside the scope of this run",
            );
            return Ok(());
        }
        let key = format!("{}\u{1}{}", call.tool, call.args);
        if !confirmed && !st.repeat.allows(&key) {
            self.to(st, Status::ActionResult)?;
            self.feed(
                st,
                &call.tool,
                "denied",
                "this action already failed repeatedly; choose another approach",
            );
            return Ok(());
        }
        st.step_no += 1;
        let step_id = format!("{:04}", st.step_no);
        let idem = confirmed.then(|| ticket(&st.run_id, call, "idem", 0, "", ""));
        if let Some(k) = &idem {
            if !self.store.claim_idempotent(k, &st.run_id)? {
                st.error = format!(
                    "{} already ran for this approval; it is not run again",
                    call.tool
                );
                return self.to(st, Status::RecoveryRequired);
            }
        }
        self.store
            .set_step(&st.run_id, &step_id, "running", (self.now_unix)())?;
        match ports.actions.execute(call, confirmed) {
            ActionOutcome::Unknown(why) => {
                st.error = format!("outcome of {} is unknown: {why}", call.tool);
                self.to(st, Status::RecoveryRequired)
            }
            ActionOutcome::NeedsConfirm { summary } => {
                self.store
                    .set_step(&st.run_id, &step_id, "needs_confirm", (self.now_unix)())?;
                let expires = (self.now_unix)() + APPROVAL_TTL_SECS;
                let nonce = (self.nonce)();
                if nonce.is_empty() || nonce.len() > 128 {
                    self.store.set_step(
                        &st.run_id,
                        &step_id,
                        "failed",
                        (self.now_unix)(),
                    )?;
                    return Err(EngineError::Admission("secure approval nonce unavailable"));
                }
                let t = ticket(
                    &st.run_id,
                    call,
                    &self.policy_version,
                    expires,
                    &nonce,
                    &ports.actions.capability(&call.tool),
                );
                self.to(st, Status::ApprovalRequired)?;
                st.budget.pause((self.mono)());
                let pending = Pending {
                    call: call.clone(),
                    summary,
                    expires,
                    nonce,
                    ticket: t,
                };
                let payload = self.pending_payload(st, &pending, ports.actions);
                let scope = self.scope_of(st);
                // the pause, its approval ticket, the step and the remaining budget commit together or not at all
                self.apply_fx(
                    st,
                    Status::Paused,
                    &Effects {
                        step: Some((&step_id, "needs_confirm")),
                        pending: Some(&payload),
                        scope: Some(&scope),
                        ..Default::default()
                    },
                )?;
                st.pending = Some(pending);
                Ok(())
            }
            ActionOutcome::Done { ok, status, text } => {
                // never report an unverified action as done
                let (ok, status, text) = if ok && ports.actions.verify(call, &text) == Some(false) {
                    (
                        false,
                        "error".to_owned(),
                        format!("the action ran but its result could not be verified.\n{text}"),
                    )
                } else {
                    (ok, status, text)
                };
                self.store
                    .set_step(&st.run_id, &step_id, &status, (self.now_unix)())?;
                if let Some(k) = &idem {
                    self.store.record_idempotent(k, &status)?;
                }
                if !ok {
                    st.repeat.record_failure(&key, true);
                }
                self.to(st, Status::ActionRunning)?;
                self.to(st, Status::ActionResult)?;
                st.last = Some((ok, status.clone(), text.clone()));
                self.feed(st, &call.tool, &status, &text);
                Ok(())
            }
        }
    }


    pub(super) fn finish(&mut self, st: &mut RunState, refusal: &str) -> Result<(), EngineError> {
        if !refusal.is_empty() {
            st.output = refusal.into();
        } else if let Some((_, status, text)) = &st.last {
            st.output = format!("{status}: {text}");
        }
        self.to(st, Status::Finalizing)?;
        self.to(st, Status::Completed)
    }

    pub(super) fn feed(&self, st: &mut RunState, tool: &str, status: &str, text: &str) {
        st.messages.push(Message {
            role: "user".into(),
            content: format!("[result {tool} {status}]\n{text}"),
        });
    }
}
