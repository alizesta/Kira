        self.emit("request_started", job, json!({"request_id": rid}));
        let minimal_thinking = is_bounded_question(&user_text);
        let model = ModelRequest {
            system_prompt,
            messages: ctx.messages,
            replay_policy: ReplayPolicy::ReadOnly,
            timeout: self.timeout,
            minimal_thinking,
        };