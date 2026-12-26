//! Chat worker loop and per-turn run.
#[allow(unused_imports)]
use super::*;

const MAX_SCREENSHOT_CHAT_ATTACHMENT_B64_CHARS: usize = kira_chat::tools::MAX_IMAGE_B64_CHARS;

fn screenshot_attachment_payload(
    call: &ToolCall,
    result: &ToolResult,
    image_payload: Option<&str>,
    run_id: &str,
) -> Option<Value> {
    if result.is_error || run_id.trim().is_empty()
        || call.name != crate::screenshot_tool::SCREENSHOT_TOOL_NAME
        // Looking is not sending: the picture reaches the chat only when the owner asked for it.
        || call.arguments.get("send").and_then(Value::as_bool) != Some(true)
    {
        return None;
    }
    let (_, image) = kira_chat::tools::split_image(image_payload?);
    let (mime, b64) = image?;
    if mime != "image/png" || b64.is_empty() || b64.len() > MAX_SCREENSHOT_CHAT_ATTACHMENT_B64_CHARS
    {
        return None;
    }
    Some(json!({
        "run_id": run_id,
        "name": "screen-capture.png",
        "mime": "image/png",
        "b64": b64
    }))
}

impl ChatService {
    pub(super) fn worker(self: Arc<Self>, first: Job) {
        let mut current = Some(first);
        while let Some(job) = current.take() {
            let rid = job.request_id.as_str().to_string();
            let session = job.scope.session.as_str().to_string();
            self.registry.expire(&self.clock);
            let _ = self.registry.mark_running(&job.request_id);
            self.run_guarded(&job);
            current = lock(&self.queues)
                .finish(&session, &rid)
                .and_then(|n| lock(&self.jobs).remove(&n.request_id));
        }
    }

    /// A provider/tool panic must become the request's single failed terminal outcome.
    /// The worker loop then continues and can dispatch the next queued request.
    pub(super) fn run_guarded(&self, job: &Job) {
        if catch_unwind(AssertUnwindSafe(|| self.run(job))).is_err() {
            self.fail_after_panic(job);
        }
    }

    pub(super) fn fail_after_panic(&self, job: &Job) {
        let rid = job.request_id.as_str().to_string();
        let session = job.scope.session.as_str();
        let mut tracker = lock(&self.tracker);
        // If the panic occurred before run() registered its stream, establish a terminalizable
        // record. If it already finished, begin/finish are idempotent and emit nothing twice.
        let _ = tracker.begin(&rid, session);
        let frame = tracker.finish(&rid, session, Status::Failed, "");
        drop(tracker);
        let final_payload = if let Some(Frame::Final {
            content, truncated, ..
        }) = frame
        {
            Some(json!({
                "request_id": rid,
                "code": "worker_panic",
                "message": "The request worker failed unexpectedly.",
                "content": content,
                "truncated": truncated
            }))
        } else {
            None
        };
        let _ = self.registry.begin_finalizing(&job.request_id);
        let _ = self.registry.finish(&job.request_id, Outcome::Failed);
        let _ = self.registry.reap_finished_over(1024);
        let _ = self.sessions.untrack_request(&job.scope, &job.request_id);
        if let Some(payload) = final_payload {
            // Publish the terminal event only after registry/session cleanup is complete.
            let _ = catch_unwind(AssertUnwindSafe(|| {
                self.emit("request_failed", job, payload);
            }));
        }
    }

    pub(super) fn run(&self, job: &Job) {
        let rid = job.request_id.as_str().to_string();
        let (character, session) = (job.scope.character.as_str(), job.scope.session.as_str());
        let started = std::time::Instant::now();
        let first_token_ms = Cell::new(None::<u64>);
        let queue_wait_ms = started
            .saturating_duration_since(job.submitted_at)
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        lock(&self.tracker).begin(&rid, session);
        let finish =
            |status: Status, kind: &'static str, payload: Value, outcome: Outcome, text: &str| {
                let _ = self.registry.begin_finalizing(&job.request_id);
                let status_name = match status {
                    Status::Completed => "completed",
                    Status::Failed => "failed",
                    Status::Cancelled => "cancelled",
                };
                let mut details = vec![("queue_wait_ms".to_owned(), queue_wait_ms.to_string())];
                if let Some(first) = first_token_ms.get() {
                    details.push(("first_token_ms".to_owned(), first.to_string()));
                }
                // The real cause, so a failure can be explained from the log by its trace id.
                if let Some(code) = payload["code"].as_str() {
                    details.push(("error_code".to_owned(), code.to_owned()));
                }
                if let Some(detail) = payload["detail"].as_str() {
                    details.push((
                        "error_detail".to_owned(),
                        detail.chars().take(300).collect(),
                    ));
                }
                telemetry::record(RuntimeEvent {
                    component: "chat".to_owned(),
                    operation: "request".to_owned(),
                    status: status_name.to_owned(),
                    duration_ms: Some(job.submitted_at.elapsed().as_secs_f64() * 1_000.0),
                    trace_id: Some(rid.clone()),
                    details,
                });
                let frame = lock(&self.tracker).finish(&rid, session, status, text);
                let final_payload = if let Some(Frame::Final {
                    content, truncated, ..
                }) = frame
                {
                    let mut payload = payload;
                    payload["request_id"] = json!(rid);
                    payload["content"] = json!(content);
                    payload["truncated"] = json!(truncated);
                    Some(payload)
                } else {
                    None
                };
                // A terminal event is the public completion signal. Publish it only after the
                // registry and session ownership have reached their terminal state.
                let _ = self.registry.finish(&job.request_id, outcome);
                let _ = self.registry.reap_finished_over(1024);
                let _ = self.sessions.untrack_request(&job.scope, &job.request_id);
                if let Some(payload) = final_payload {
                    self.emit(kind, job, payload);
                }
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
        let mut user_text = job.text.clone();
        let saved = if let Some(turn) = &job.replaces {
            match self.store.replace_turn(
                character,
                &job.conversation,
                turn,
                &user_text,
                &rid,
                !job.files.is_empty() || !job.images.is_empty(),
            ) {
                Ok((replacement_text, id)) => {
                    user_text = replacement_text;
                    Ok(id)
                }
                Err(error) => Err(error),
            }
        } else {
            self.store
                .append_turn(character, &job.conversation, "user", &user_text, &rid)
        };
        match saved {
            Ok(id) => {
                self.commit_turn_attachments(job, &rid);
                self.record_user_emotion(&job.scope.character, &user_text, &format!("{rid}:user"));
                self.emit(
                    "message_saved",
                    job,
                    json!({"request_id": rid, "role": "user", "message_id": id}),
                );
            }
            Err(error) => {
                let code = if error == "unknown turn" || error == "unknown conversation" {
                    "unknown_turn"
                } else {
                    "storage_unavailable"
                };
                return finish(
                    Status::Failed,
                    "request_failed",
                    json!({"code": code}),
                    Outcome::Failed,
                    "",
                );
            }
        }
        let mut history =
            match self
                .store
                .recent(character, &job.conversation, COMPACTION_HISTORY_LIMIT)
            {
                Ok(history) => history,
                Err(_) => {
                    return finish(
                        Status::Failed,
                        "request_failed",
                        json!({"code": "history_unavailable", "retryable": true}),
                        Outcome::Failed,
                        "",
                    );
                }
            };
        if history.last().map(|m| m.role.as_str()) != Some("user") {
            history.push(Message::new("user", &user_text));
        }
        close_unanswered_requests(&mut history);
        if estimate_history_tokens(&history) >= AUTO_COMPACT_THRESHOLD_TOKENS {
            let mut compaction_history = history.clone();
            if compaction_history
                .last()
                .is_some_and(|message| message.role == "user")
            {
                compaction_history.pop();
            }
            match self.compact_messages(
                character,
                &job.conversation,
                compaction_history,
                &job.token.flag(),
            ) {
                Ok((message_id, input_tokens, output_tokens)) => {
                    self.publish_compaction_event(
                        "session_compacted",
                        character,
                        session,
                        &job.conversation,
                        json!({
                            "message_id": message_id,
                            "input_tokens": input_tokens,
                            "output_tokens": output_tokens,
                            "automatic": true
                        }),
                    );
                    if let Ok(mut compacted) =
                        self.store
                            .recent(character, &job.conversation, COMPACTION_HISTORY_LIMIT)
                    {
                        if compacted
                            .last()
                            .is_none_or(|message| message.role != "user")
                        {
                            compacted.push(Message::new("user", &user_text));
                        }
                        history = compacted;
                    }
                }
                Err(error) => {
                    telemetry::record(RuntimeEvent {
                        component: "chat".to_owned(),
                        operation: "session_compaction".to_owned(),
                        status: "failed".to_owned(),
                        duration_ms: None,
                        trace_id: Some(rid.clone()),
                        details: vec![("error".to_owned(), error)],
                    });
                }
            }
        }
        let brain_config = lock(&self.brain).clone();
        let brain_decision = brain_config.as_ref().and_then(|config| {
            let settings = (config.settings_for_character)(character);
            let has_attachment = !job.files.is_empty() || !job.images.is_empty();
            config
                .handle
                .decide(
                    &user_text,
                    Some("chat"),
                    false,
                    false,
                    has_attachment,
                    &settings,
                )
                .ok()
        });
        let mood = match self.current_emotion_context(&job.scope.character) {
            Ok(context) => context,
            Err(_) => {
                telemetry::record(RuntimeEvent {
                    component: "chat".to_owned(),
                    operation: "emotion_prompt_context".to_owned(),
                    status: "unavailable".to_owned(),
                    duration_ms: None,
                    trace_id: Some(rid.clone()),
                    details: Vec::new(),
                });
                String::new()
            }
        };
        let memory_started = std::time::Instant::now();
        let memory_block = self.memory_block(character, &user_text, &rid);
        let memory_ms = memory_started
            .elapsed()
            .as_millis()
            .min(u128::from(u64::MAX)) as u64;
        let ctx = build(
            &*self.prompt,
            &ContextRequest {
                messages: history,
                character_id: character.into(),
                memory: memory_block,
                mood,
                turn_extra: Some(TurnExtra {
                    text: user_text.clone(),
                    files: job.files.clone(),
                    images: job.images.clone(),
                    image_data: job.image_data.clone(),
                    ..Default::default()
                }),
                compact_history: true,
                max_context_chars: (MAX_CONTEXT_TOKENS as usize).saturating_mul(2),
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
        let flag = job.token.flag();
        let tool_context = ToolContext::new_for_conversation(
            character.into(),
            session.into(),
            job.conversation.clone(),
            rid.clone(),
            user_text.clone(),
            Arc::clone(&flag),
        );
        // A bare greeting carries no tool schemas or tool guidance, so it answers sooner.
        let small_talk = job.files.is_empty()
            && job.images.is_empty()
            && kira_chat::route::is_small_talk(&user_text);
        let tool_factory = lock(&self.tools).clone().filter(|_| !small_talk);
        let mut system_prompt = match (brain_config.as_ref(), brain_decision.as_ref()) {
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
                let now = self.turn_now();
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
        if let Some(guidance) = tool_factory
            .as_ref()
            .and_then(|factory| factory.system_guidance(&tool_context))
        {
            system_prompt.push_str("\n\n");
            system_prompt.push_str(&guidance);
        }
        self.emit("request_started", job, json!({"request_id": rid}));
        let minimal_thinking = is_bounded_question(&user_text);
        // Keep only the two user turns needed by the local app-retry parser before
        // ModelRequest takes ownership of the full context message vector.
        let fastpath_history = kira_chat::fastpath::recent_user_messages(&ctx.messages);
        let model = ModelRequest {
            system_prompt,
            messages: ctx.messages,
            replay_policy: ReplayPolicy::ReadOnly,
            timeout: self.timeout,
            minimal_thinking,
        };
        let emit_chunk = |chunk: &str| {
            if first_token_ms.get().is_none() {
                first_token_ms.set(Some(
                    job.submitted_at
                        .elapsed()
                        .as_millis()
                        .min(u128::from(u64::MAX)) as u64,
                ));
            }
            // Split provider callbacks before creating IPC events. ResponseTracker enforces the
            // cumulative cap as a second boundary and returns only the accepted UTF-8 fragment.
            let mut start = 0usize;
            while start < chunk.len() {
                let mut end = start
                    .saturating_add(MAX_STREAM_CHUNK_BYTES)
                    .min(chunk.len());
                while !chunk.is_char_boundary(end) {
                    end -= 1;
                }
                if end <= start {
                    break;
                }
                let frame = lock(&self.tracker).chunk(&rid, session, &chunk[start..end]);
                if let Some(Frame::Chunk {
                    chunk: accepted,
                    received,
                    truncated,
                }) = frame
                {
                    if !accepted.is_empty() {
                        self.emit(
                            "stream_chunk_received",
                            job,
                            json!({
                                "request_id": rid,
                                "chunk": accepted,
                                "received_bytes": received,
                                "truncated": truncated
                            }),
                        );
                    }
                    if truncated && received >= MAX_STREAMED_RESPONSE_BYTES {
                        break;
                    }
                } else {
                    break;
                }
                start = end;
            }
        };
        // The turn's own approver, never widened by standing access: used to ask before learning.
        let mut ask_owner: Option<Approver> = None;
        let tool_port = tool_factory.and_then(|factory| {
            let board = Arc::clone(&self.approvals);
            let (hub, scope, token, rid_a, sess) = (
                Arc::clone(&self.hub),
                Scope {
                    character_id: Some(character.into()),
                    session_id: Some(session.into()),
                },
                job.token.clone(),
                rid.clone(),
                session.to_owned(),
            );
            let approve: Approver = Arc::new(move |summary: &str| {
                let rx = board.open(&rid_a, &sess);
                hub.publish(HostEvent {
                    event_type: "chat.tool_approval",
                    scope: scope.clone(),
                    payload: json!({"run_id": rid_a, "kind": "approval", "text": summary}),
                });
                let start = std::time::Instant::now();
                let answer = loop {
                    if token.is_cancelled() || start.elapsed() >= APPROVAL_WAIT {
                        break false;
                    }
                    match rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(v) => break v,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(_) => break false,
                    }
                };
                board.close(&rid_a);
                answer
            });
            ask_owner = Some(Arc::clone(&approve));
            factory.open(tool_context.clone(), approve)
        });
        let clocks = std::cell::RefCell::new(match job.voice_turn {
            Some((ended, transcribed)) => {
                let mut clocks = kira_chat::fastpath::RequestClocks::from_end_of_speech(ended);
                clocks.turn_endpoint(transcribed);
                clocks
            }
            None => kira_chat::fastpath::RequestClocks::from_submit(job.submitted_at),
        });
        let mut emit_chunk = |chunk: &str| {
            if !chunk.is_empty() {
                clocks.borrow_mut().feedback(std::time::Instant::now());
            }
            emit_chunk(chunk)
        };
        struct Progress<'a> {
            svc: &'a ChatService,
            job: &'a Job,
            rid: &'a str,
            clocks: &'a std::cell::RefCell<kira_chat::fastpath::RequestClocks>,
        }
        impl ToolObserver for Progress<'_> {
            fn call_started(&mut self, call: &ToolCall) {
                self.clocks
                    .borrow_mut()
                    .action_started(std::time::Instant::now());
                self.svc.emit(
                    "chat.code_output",
                    self.job,
                    json!({"run_id": self.rid, "kind": "tool_call", "text": call.name}),
                );
            }
            fn call_finished(&mut self, call: &ToolCall, result: &ToolResult) {
                self.call_finished_with_attachment(call, result, None);
            }

            fn call_finished_with_attachment(
                &mut self,
                call: &ToolCall,
                result: &ToolResult,
                image_payload: Option<&str>,
            ) {
                self.clocks
                    .borrow_mut()
                    .action_finished(std::time::Instant::now());
                let kind = if result.is_error {
                    "tool_error"
                } else {
                    "tool_result"
                };
                self.svc.emit(
                    "chat.code_output",
                    self.job,
                    json!({"run_id": self.rid, "kind": kind, "text": call.name}),
                );
                if let Some(payload) =
                    screenshot_attachment_payload(call, result, image_payload, self.rid)
                {
                    self.svc
                        .emit("chat.screenshot_attachment", self.job, payload);
                }
            }
        }
        // Timing evidence for slow replies: where did the turn spend its time?
        let pre_model_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
        let model_started = std::time::Instant::now();
        let tools_offered = tool_port.as_ref().map_or(0, |port| port.specs().len());
        let (outcome, tool_exchanges, route_attempts) = match &tool_port {
            Some(port) => {
                let recent_scroll = lock(&self.last_fast_scroll).as_ref().and_then(
                    |(character_id, session_id, at, call)| {
                        (job.scope.character.as_str() == character_id.as_str()
                            && job.scope.session.as_str() == session_id.as_str()
                            && at.elapsed() <= Duration::from_secs(15)
                            && call.name == "desktop_scroll")
                            .then(|| call.clone())
                    },
                );
                let mut parsed_call =
                    kira_chat::fastpath::parse_fast_command_with_history_and_scroll(
                        &user_text,
                        &fastpath_history,
                        recent_scroll.as_ref(),
                    )
                    .filter(|call| port.specs().iter().any(|spec| spec.name == call.name));
                let mut requested_app_alias = parsed_call
                    .as_ref()
                    .filter(|call| call.name == "desktop_open_app")
                    .and_then(|call| call.arguments.get("app"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);

                // A previously learned full natural-language request may not be parseable by the
                // static Fast Path table. Resolve only an exact, character-scoped Memory alias.
                if parsed_call.is_none() && valid_desktop_app_alias(&user_text) {
                    if let Ok(Some(canonical)) =
                        self.lookup_desktop_app_alias(&job.scope.character, &user_text)
                    {
                        parsed_call = Some(ToolCall {
                            id: "memory_desktop_open_app".to_owned(),
                            name: "desktop_open_app".to_owned(),
                            arguments: json!({"app": canonical}),
                        });
                        requested_app_alias = Some(user_text.clone());
                    }
                }
                if parsed_call.is_none() {
                    parsed_call = self
                        .lookup_learned_shortcut(&job.scope.character, &user_text)
                        .map(|keys| ToolCall {
                            id: "memory_desktop_key_combo".to_owned(),
                            name: "desktop_key_combo".to_owned(),
                            arguments: json!({"keys": keys}),
                        });
                }
                let mut fast_call = parsed_call;
                let mut alias_needs_model = false;
                if let Some(alias) = requested_app_alias.as_deref() {
                    match self.lookup_desktop_app_alias(&job.scope.character, alias) {
                        Ok(Some(canonical)) => {
                            if let Some(call) = fast_call.as_mut() {
                                if let Some(arguments) = call.arguments.as_object_mut() {
                                    arguments.insert("app".to_owned(), Value::String(canonical));
                                }
                            }
                        }
                        Ok(None) | Err(()) if !alias.is_ascii() => {
                            // Do not submit an untranslated non-English label to the OS launcher.
                            // Gemini receives the original request and performs semantic mapping.
                            fast_call = None;
                            alias_needs_model = true;
                        }
                        _ => {}
                    }
                }
                if let Some(call) = fast_call {
                    clocks
                        .borrow_mut()
                        .action_started(std::time::Instant::now());
                    self.emit(
                        "chat.code_output",
                        job,
                        json!({"run_id": rid, "kind": "tool_call", "text": call.name}),
                    );
                    let action = kira_chat::fastpath::Action {
                        call: call.clone(),
                        post: None,
                    };
                    let dispatch =
                        kira_chat::fastpath::dispatch_actions(port.as_ref(), &[action], &flag);
                    let (is_error, output_text) = match dispatch {
                        kira_chat::fastpath::Dispatch::Ran(mut steps) => match steps.pop() {
                            Some(kira_chat::fastpath::Step::Done(out)) => (false, out),
                            Some(kira_chat::fastpath::Step::Failed(err)) => (true, err),
                            Some(kira_chat::fastpath::Step::PostConditionFailed(err)) => {
                                (true, err)
                            }
                            Some(kira_chat::fastpath::Step::Skipped) | None => {
                                (true, "Fast-path command was skipped.".to_owned())
                            }
                        },
                        kira_chat::fastpath::Dispatch::Rejected(err) => (true, err),
                    };
                    clocks
                        .borrow_mut()
                        .action_finished(std::time::Instant::now());
                    if call.name == "desktop_scroll" {
                        let mut last_scroll = lock(&self.last_fast_scroll);
                        if is_error {
                            *last_scroll = None;
                        } else {
                            *last_scroll = Some((
                                job.scope.character.to_string(),
                                job.scope.session.to_string(),
                                std::time::Instant::now(),
                                call.clone(),
                            ));
                        }
                    }
                    if call.name == "desktop_open_app"
                        && is_error
                        && is_desktop_app_resolution_miss(&output_text)
                    {
                        self.emit(
                            "chat.code_output",
                            job,
                            json!({
                                "run_id": rid,
                                "kind": "tool_error",
                                "text": "Local app-name lookup was unresolved; asking Gemini to interpret the original request."
                            }),
                        );
                        let mut fallback_model = model.clone();
                        fallback_model.system_prompt.push_str("\n\n");
                        fallback_model
                            .system_prompt
                            .push_str(APP_RESOLUTION_GUIDANCE);
                        let mut progress = Progress {
                            svc: self,
                            job,
                            rid: &rid,
                            clocks: &clocks,
                        };
                        let (outcome, exchanges) = run_tool_loop(
                            &self.gateway,
                            &plan,
                            &fallback_model,
                            port.as_ref(),
                            &LoopConfig::default(),
                            &flag,
                            &mut progress,
                            &mut emit_chunk,
                        );
                        let mut all_exchanges = Vec::with_capacity(exchanges.len() + 1);
                        all_exchanges.push(ToolExchange {
                            call,
                            result: output_text,
                            is_error: true,
                        });
                        all_exchanges.extend(exchanges.iter().cloned());
                        self.record_tool_evidence(&job.scope.character, &rid, &all_exchanges);
                        if let Some(alias) = requested_app_alias.as_deref() {
                            self.remember_desktop_app_alias(
                                &job.scope.character,
                                alias,
                                &exchanges,
                                &rid,
                            );
                        }
                        if valid_desktop_app_alias(&user_text)
                            && requested_app_alias.as_deref() != Some(user_text.as_str())
                        {
                            self.remember_desktop_app_alias(
                                &job.scope.character,
                                &user_text,
                                &exchanges,
                                &rid,
                            );
                        }
                        (
                            outcome,
                            all_exchanges.len(),
                            "fastpath_to_gemini".to_owned(),
                        )
                    } else {
                        let kind = if is_error {
                            "tool_error"
                        } else {
                            "tool_result"
                        };
                        self.emit(
                            "chat.code_output",
                            job,
                            json!({"run_id": rid, "kind": kind, "text": call.name}),
                        );
                        emit_chunk(&output_text);
                        (
                            kira_chat::gateway::Outcome::Completed {
                                route_id: "fastpath".to_owned(),
                                text: output_text,
                            },
                            1,
                            "fastpath".to_owned(),
                        )
                    }
                } else {
                    let mut model_for_tools = model.clone();
                    if alias_needs_model {
                        model_for_tools.system_prompt.push_str("\n\n");
                        model_for_tools
                            .system_prompt
                            .push_str(APP_RESOLUTION_GUIDANCE);
                    }
                    let mut progress = Progress {
                        svc: self,
                        job,
                        rid: &rid,
                        clocks: &clocks,
                    };
                    let (outcome, exchanges) = run_tool_loop(
                        &self.gateway,
                        &plan,
                        &model_for_tools,
                        port.as_ref(),
                        &LoopConfig::default(),
                        &flag,
                        &mut progress,
                        &mut emit_chunk,
                    );
                    let count = exchanges.len();
                    self.record_tool_evidence(&job.scope.character, &rid, &exchanges);
                    if let Some(alias) = requested_app_alias.as_deref() {
                        self.remember_desktop_app_alias(
                            &job.scope.character,
                            alias,
                            &exchanges,
                            &rid,
                        );
                    }
                    if valid_desktop_app_alias(&user_text)
                        && requested_app_alias.as_deref() != Some(user_text.as_str())
                    {
                        self.remember_desktop_app_alias(
                            &job.scope.character,
                            &user_text,
                            &exchanges,
                            &rid,
                        );
                    }
                    if let (Some(ask), kira_chat::gateway::Outcome::Completed { .. }) =
                        (ask_owner.as_ref(), &outcome)
                    {
                        self.offer_to_learn_shortcut(
                            &job.scope.character,
                            &user_text,
                            &exchanges,
                            ask.as_ref(),
                        );
                    }
                    (
                        outcome,
                        count,
                        if alias_needs_model {
                            "gemini_app_resolution".to_owned()
                        } else {
                            String::new()
                        },
                    )
                }
            }
            None => {
                let (outcome, attempts) = self.gateway.run(&plan, &model, &flag, &mut emit_chunk);
                let summary = attempts
                    .iter()
                    .map(|attempt| format!("{}:{}", attempt.route_id, attempt.result))
                    .collect::<Vec<_>>()
                    .join(",");
                (outcome, 0, summary.chars().take(200).collect())
            }
        };
        telemetry::record(RuntimeEvent {
            component: "chat".to_owned(),
            operation: "request_latency".to_owned(),
            status: "measured".to_owned(),
            duration_ms: None,
            trace_id: Some(rid.clone()),
            details: clocks.borrow().details(std::time::Instant::now()),
        });
        telemetry::record(RuntimeEvent {
            component: "chat".to_owned(),
            operation: "turn_timing".to_owned(),
            status: "measured".to_owned(),
            duration_ms: Some(model_started.elapsed().as_secs_f64() * 1_000.0),
            trace_id: Some(rid.clone()),
            details: vec![
                ("pre_model_ms".to_owned(), pre_model_ms.to_string()),
                ("memory_ms".to_owned(), memory_ms.to_string()),
                ("tools_offered".to_owned(), tools_offered.to_string()),
                ("tool_exchanges".to_owned(), tool_exchanges.to_string()),
                ("routes_planned".to_owned(), plan.len().to_string()),
                ("route_attempts".to_owned(), route_attempts),
            ],
        });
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
                    self.record_reply_emotion(&job.scope.character, &text, &format!("{rid}:reply"));
                    if let (Some(config), Some(decision)) =
                        (brain_config.as_ref(), brain_decision.as_ref())
                    {
                        // Review completed turns against the model decision. Tool-call
                        // outcomes are tracked separately by the native-tool exchange recorder.
                        let finding = config.handle.review_completed_turn(
                            job.scope.character.clone(),
                            decision,
                            &text,
                            &[],
                            Some("chat"),
                            false,
                            config.memory.as_ref(),
                            self.turn_now(),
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
                                    user_text: user_text.clone(),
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
                self.summarize_old_messages(character);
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
                    json!({"code": error.kind, "retryable": error.retryable, "detail": error.message}),
                    Outcome::Failed,
                    &partial,
                );
            }
        }
    }
}

#[cfg(test)]
mod screenshot_delivery_tests {
    use super::*;
    use kira_chat::tools::with_image;

    fn screenshot_call() -> ToolCall {
        ToolCall {
            id: "screenshot-call".to_owned(),
            name: crate::screenshot_tool::SCREENSHOT_TOOL_NAME.to_owned(),
            arguments: json!({"send": true}),
        }
    }

    #[test]
    fn successful_screenshot_is_forwarded_as_a_bounded_chat_image_attachment() {
        let result = ToolResult {
            text: "Screenshot attached.".to_owned(),
            is_error: false,
        };
        let image = with_image("", "image/png", "AQID");
        let payload =
            screenshot_attachment_payload(&screenshot_call(), &result, Some(&image), "run-1")
                .expect("successful screenshot should reach the visible chat");
        assert_eq!(payload["run_id"], "run-1");
        assert_eq!(payload["name"], "screen-capture.png");
        assert_eq!(payload["mime"], "image/png");
        assert_eq!(payload["b64"], "AQID");
    }

    #[test]
    fn screenshot_delivery_rejects_errors_other_tools_invalid_mime_and_oversized_images() {
        let screenshot = screenshot_call();
        let image = with_image("", "image/png", "AQID");
        let failed = ToolResult {
            text: "blocked".to_owned(),
            is_error: true,
        };
        assert!(
            screenshot_attachment_payload(&screenshot, &failed, Some(&image), "run-1").is_none()
        );

        let mut other = screenshot_call();
        other.name = "desktop_snapshot".to_owned();
        let successful = ToolResult {
            text: "snapshot".to_owned(),
            is_error: false,
        };
        assert!(
            screenshot_attachment_payload(&other, &successful, Some(&image), "run-1").is_none()
        );

        let wrong_mime = with_image("", "image/jpeg", "AQID");
        assert!(screenshot_attachment_payload(
            &screenshot,
            &successful,
            Some(&wrong_mime),
            "run-1"
        )
        .is_none());

        let oversized = "A".repeat(MAX_SCREENSHOT_CHAT_ATTACHMENT_B64_CHARS + 1);
        let oversized_image = with_image("", "image/png", &oversized);
        assert!(screenshot_attachment_payload(
            &screenshot,
            &successful,
            Some(&oversized_image),
            "run-1"
        )
        .is_none());
        assert!(
            screenshot_attachment_payload(&screenshot, &successful, Some(&image), "").is_none()
        );
        assert!(screenshot_attachment_payload(&screenshot, &successful, None, "run-1").is_none());
    }
}

/// A failed turn leaves its request in history without a reply, and the model then carries it
/// out again together with the next one. Tell it that such a request is over.
fn close_unanswered_requests(history: &mut Vec<Message>) {
    const NOTE: &str = "(No reply was given to the message above. Treat it as over: do not carry it out unless asked again, do not quote this note, and if asked why, say you do not know the cause.)";
    let mut index = 1;
    while index < history.len() {
        if history[index - 1].role == "user" && history[index].role == "user" {
            history.insert(index, Message::new("assistant", NOTE));
            index += 1;
        }
        index += 1;
    }
}

#[cfg(test)]
mod unanswered_tests {
    use super::*;

    #[test]
    fn a_request_without_a_reply_is_marked_closed() {
        let mut history = vec![
            Message::new("user", "open Madify"),
            Message::new("user", "open Make Drama"),
        ];
        close_unanswered_requests(&mut history);
        let roles: Vec<&str> = history
            .iter()
            .map(|message| message.role.as_str())
            .collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
    }
}
