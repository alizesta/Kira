    use super::*;
    use kira_app::diagnostics::{DiagnosticsRuntimeService, ProbeResult};
    use std::time::Duration;

    #[test]
    fn self_diagnostics_guidance_matches_persian_log_requests() {
        assert!(RuntimeDiagnosticsTools::guidance_requested(
            "از فایل های لاگت میتونی ببینی"
        ));
        assert!(RuntimeDiagnosticsTools::guidance_requested(
            "Please show me AOne's crash logs"
        ));
        assert!(RuntimeDiagnosticsTools::guidance_requested(
            "سلف آوارنس و هارنس برای چی بود؟"
        ));
        assert_eq!(
            ObservationPlan::resolve("سلف آوارنس و هارنس برای چی بود؟")
                .map(|plan| plan.sources),
            Some(vec![ObservationSource::CapabilityInventory])
        );
        assert!(!RuntimeDiagnosticsTools::guidance_requested(
            "سلام چه خبر"
        ));
    }

    fn tool_context(user_text: &str) -> ToolContext {
        ToolContext::new(
            "kira".to_owned(),
            "session-diagnostics-test".to_owned(),
            "run-diagnostics-test".to_owned(),
            user_text.to_owned(),
            Arc::new(AtomicBool::new(false)),
        )
    }

    #[test]
    fn observation_plan_routes_only_relevant_sources_and_ignores_generic_words() {
        let plan = ObservationPlan::resolve("از فایل های لاگت میتونی ببینی")
            .expect("Persian possessive log request");
        assert_eq!(
            plan.sources,
            vec![
                ObservationSource::ConsoleLogs,
                ObservationSource::Telemetry,
                ObservationSource::StartupError,
            ]
        );

        let plan = ObservationPlan::resolve("Please show me AOne's crash logs")
            .expect("AOne crash log request");
        assert_eq!(plan.sources, vec![ObservationSource::CrashEvidence]);

        let plan = ObservationPlan::resolve("سلف آوارنس و هارنس برای چی بود؟")
            .expect("architecture question");
        assert_eq!(plan.sources, vec![ObservationSource::CapabilityInventory]);

        assert!(ObservationPlan::resolve("سلام چه خبر").is_none());
        assert!(ObservationPlan::resolve("what is the weather status").is_none());
        assert!(ObservationPlan::resolve("please explain a compiler error").is_none());
        assert!(ObservationPlan::resolve("your error is wrong").is_none());
        assert!(ObservationPlan::resolve("what are your error logs?").is_some());
        assert_eq!(
            ObservationPlan::resolve("AOne health status").map(|plan| plan.sources),
            Some(vec![ObservationSource::Health])
        );
        assert_eq!(
            ObservationPlan::resolve("Read AOne startup-error.log").map(|plan| plan.sources),
            Some(vec![ObservationSource::StartupError])
        );
        assert_eq!(
            ObservationPlan::resolve("AOne logs?").map(|plan| plan.sources),
            Some(vec![
                ObservationSource::ConsoleLogs,
                ObservationSource::Telemetry,
                ObservationSource::StartupError,
            ])
        );
        assert_eq!(
            ObservationPlan::resolve("میشه لاگ های ای‌وان رو ببینی؟").map(|plan| plan.sources),
            Some(vec![
                ObservationSource::ConsoleLogs,
                ObservationSource::Telemetry,
                ObservationSource::StartupError,
            ])
        );
        assert_eq!(
            ObservationPlan::resolve("AOne logs").map(|plan| plan.sources),
            Some(vec![
                ObservationSource::ConsoleLogs,
                ObservationSource::Telemetry,
                ObservationSource::StartupError,
            ])
        );
    }

    #[test]
    fn evidence_envelope_marks_unavailable_and_partial_sources_explicitly() {
        let unavailable = EvidenceEnvelope::from_result(
            ObservationSource::Telemetry,
            ToolResult {
                text: r#"{"available":false,"entries":[]}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(unavailable.status, EvidenceStatus::Unavailable);
        assert_eq!(unavailable.to_value()["source"], "telemetry");
        assert!(unavailable.to_value().get("observed_at_unix_ms").is_some());
        assert!(unavailable.to_value().get("coverage").is_some());

        let mixed_windows = EvidenceEnvelope::from_result(
            ObservationSource::WindowsEventLogs,
            ToolResult {
                text: r#"{"available":true,"channels":[{"available":true},{"available":false}]}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(mixed_windows.status, EvidenceStatus::Partial);
        assert!(mixed_windows.to_value().get("payload").is_some());

        let mixed_provider = EvidenceEnvelope::from_result(
            ObservationSource::ProviderLogs,
            ToolResult {
                text: r#"{"available":true,"providers":[{"available":true},{"available":false}]}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(mixed_provider.status, EvidenceStatus::Partial);

        let truncated = EvidenceEnvelope::from_result(
            ObservationSource::Telemetry,
            ToolResult {
                text: r#"{"available":true,"entries":[],"truncated":true}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(truncated.status, EvidenceStatus::Partial);

        let partial = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: r#"{"snapshot":{"complete":false}}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(partial.status, EvidenceStatus::Partial);

        let cancelled = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: r#"{"snapshot":{"complete":false,"components":[{"reason_code":"PROBE_CANCELLED"}]}}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(cancelled.status, EvidenceStatus::Cancelled);

        let timed_out = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: r#"{"snapshot":{"complete":false,"components":[{"reason_code":"PROBE_TIMEOUT"}]}}"#.to_owned(),
                is_error: false,
            },
        );
        assert_eq!(timed_out.status, EvidenceStatus::TimedOut);

        let denied = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: "IntentRequired: diagnostic intent missing".to_owned(),
                is_error: true,
            },
        );
        assert_eq!(denied.status, EvidenceStatus::PermissionDenied);

        let unavailable_error = EvidenceEnvelope::from_result(
            ObservationSource::Health,
            ToolResult {
                text: "no backend available".to_owned(),
                is_error: true,
            },
        );
        assert_eq!(unavailable_error.status, EvidenceStatus::Unavailable);
    }

    #[test]
    fn startup_error_reader_returns_only_the_bounded_tail_and_marks_truncation() {
        let mut file = tempfile::tempfile().expect("temporary startup diagnostics file");
        use std::io::Write;
        let contents = vec![b'x'; (MAX_STARTUP_ERROR_BYTES as usize) + 512];
        file.write_all(&contents).expect("write bounded startup diagnostics");
        file.seek(SeekFrom::Start(0)).expect("rewind startup diagnostics");

        let files = DiagnosticsFileAccess::default();
        files.readers.write().expect("diagnostics readers lock").startup_error =
            Some(Arc::new(Mutex::new(file)));
        let (tail, truncated) = files.startup_error_recent()
            .expect("read startup diagnostics")
            .expect("startup file is attached");

        assert!(truncated);
        assert_eq!(tail.len(), MAX_STARTUP_ERROR_BYTES as usize);
        assert!(tail.bytes().all(|byte| byte == b'x'));
    }

    #[test]
    fn preflight_reads_persian_log_request_through_the_capability_broker() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let console = Arc::new(ConsoleLog::default());
        console.record("error", "chat.dispatch failed: internal_error");
        let factory = RuntimeDiagnosticsTools::new(
            console,
            diagnostics,
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let context = tool_context("از فایل های لاگت میتونی ببینی");
        let observations = factory.preflight_observation(&context)
            .expect("diagnostic request must produce a preflight observation");
        let batch: Value = serde_json::from_str(&observations).expect("structured evidence batch");
        let sources = batch["observations"].as_array().expect("observation array");

        assert_eq!(sources.len(), 3);
        assert_eq!(sources[0]["source"], "console_logs");
        assert_eq!(sources[0]["status"], "available");
        assert!(sources[0]["payload"].to_string().contains("internal_error"));
        assert_eq!(sources[1]["source"], "telemetry");
        assert_eq!(sources[1]["status"], "unavailable");
        assert_eq!(sources[1]["payload"]["available"], false);
        assert_eq!(sources[2]["source"], "startup_error");
        assert_eq!(sources[2]["status"], "unavailable");
        assert_eq!(sources[2]["payload"]["available"], false);

        // A subsequent model tool call with identical arguments reuses the preflight evidence.
        let port = factory.open(context.clone(), Arc::new(|_| false))
            .expect("open cached diagnostic tool port");
        let cached = port.execute(
            &ToolCall {
                id: "same-console-read".to_owned(),
                name: "kira_console_logs".to_owned(),
                arguments: json!({"limit": 100}),
            },
            &context.cancel,
        );
        let cached_envelope: Value = serde_json::from_str(&cached.text)
            .expect("cached result remains an evidence envelope");
        assert!(!cached.is_error);
        assert_eq!(cached_envelope["source"], "console_logs");

        // A cancelled turn must never replay the earlier successful cached observation.
        context.cancel.store(true, Ordering::Release);
        let cancelled = port.execute(
            &ToolCall {
                id: "cancelled-console-read".to_owned(),
                name: "kira_console_logs".to_owned(),
                arguments: json!({"limit": 100}),
            },
            &context.cancel,
        );
        let cancelled_envelope: Value = serde_json::from_str(&cancelled.text)
            .expect("cancelled result remains an evidence envelope");
        assert!(cancelled.is_error);
        assert_eq!(cancelled_envelope["status"], "cancelled");
        assert!(cancelled_envelope.get("payload").is_none());

        runtime.shutdown();
    }

    #[test]
    fn cancellation_after_diagnostic_execution_does_not_cache_success() {
        let cache: ObservationCache = Arc::new(Mutex::new(HashMap::new()));
        let inner_cancel = AtomicBool::new(false);
        let turn_cancel = AtomicBool::new(true);
        let raw_result = ToolResult {
            text: json!({"entries": ["late success"]}).to_string(),
            is_error: false,
        };

        let result = cache_observation_result(
            &cache,
            &inner_cancel,
            ObservationSource::ConsoleLogs,
            "kira_console_logs:{}:late".to_owned(),
            raw_result,
            &turn_cancel,
            || {},
        );
        let envelope: Value = serde_json::from_str(&result.text).expect("cancelled evidence envelope");
        assert!(result.is_error);
        assert_eq!(envelope["status"], "cancelled");
        assert!(envelope.get("payload").is_none());
        assert!(cache.lock().expect("observation cache").is_empty());
    }

    #[test]
    fn cancellation_at_cache_insert_boundary_does_not_cache_success() {
        let cache: ObservationCache = Arc::new(Mutex::new(HashMap::new()));
        let inner_cancel = AtomicBool::new(false);
        let turn_cancel = AtomicBool::new(false);
        let raw_result = ToolResult {
            text: json!({"entries": ["late success"]}).to_string(),
            is_error: false,
        };

        let result = cache_observation_result(
            &cache,
            &inner_cancel,
            ObservationSource::ConsoleLogs,
            "kira_console_logs:{}:insert-race".to_owned(),
            raw_result,
            &turn_cancel,
            || { turn_cancel.store(true, Ordering::Release); },
        );
        let envelope: Value = serde_json::from_str(&result.text).expect("cancelled evidence envelope");
        assert!(result.is_error);
        assert_eq!(envelope["status"], "cancelled");
        assert!(envelope.get("payload").is_none());
        assert!(cache.lock().expect("observation cache").is_empty());
    }

    #[test]
    fn preflight_reads_only_the_fixed_bounded_startup_error_source() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let mut file = tempfile::tempfile().expect("startup diagnostics file");
        use std::io::Write;
        file.write_all(b"startup failure at 2026-12-15T08:57:51Z\nerror: host failed\napi_key: super-secret-value\n")
            .expect("write startup fixture");
        file.seek(SeekFrom::Start(0)).expect("rewind startup fixture");

        let files = Arc::new(DiagnosticsFileAccess::default());
        files.readers.write().expect("diagnostics readers lock").startup_error =
            Some(Arc::new(Mutex::new(file)));
        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            diagnostics,
            files.clone(),
        );

        let context = tool_context("Read AOne startup-error.log");
        let observations = factory.preflight_observation(&context)
            .expect("startup log request must produce an observation");
        let batch: Value = serde_json::from_str(&observations).expect("structured evidence batch");
        let sources = batch["observations"].as_array().expect("observation array");

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["source"], "startup_error");
        assert_eq!(sources[0]["status"], "available");
        // Payload is a JSON string (serialized ToolResult.text), extract content from it
        let content = match &sources[0]["payload"] {
            Value::String(s) => s.to_owned(),
            Value::Object(_) => sources[0]["payload"]["content"].as_str().expect("content in object payload").to_owned(),
            other => panic!("unexpected payload type: {:?}", other),
        };
        assert!(content.contains("host failed"));
        assert!(!content.contains("super-secret-value"));
        assert!(content.contains("[REDACTED]"));

        runtime.shutdown();
    }

    #[test]
    fn preflight_reads_crash_evidence_for_worker_panic_requests() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            diagnostics,
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let observations = factory.preflight_observation(
            &tool_context("Show AOne worker panic evidence")
        ).expect("worker panic request must produce a preflight observation");
        let batch: Value = serde_json::from_str(&observations).expect("structured evidence batch");
        let sources = batch["observations"].as_array().expect("observation array");

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["source"], "crash_evidence");
        assert_eq!(sources[0]["status"], "unavailable");
        assert_eq!(sources[0]["payload"]["available"], false);

        runtime.shutdown();
    }

    #[test]
    fn preflight_reports_capability_inventory_for_persian_harness_questions() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            diagnostics,
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let observations = factory.preflight_observation(
            &tool_context("سلف آوارنس و هارنس برای چی بود؟")
        ).expect("capability request must produce a preflight observation");
        let batch: Value = serde_json::from_str(&observations).expect("structured evidence batch");
        let sources = batch["observations"].as_array().expect("observation array");

        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["source"], "capability_inventory");
        assert_eq!(sources[0]["status"], "available");
        assert!(sources[0]["payload"].to_string().contains("Windows Event Viewer"));

        runtime.shutdown();
    }

    #[test]
    fn capability_inventory_reports_the_self_model_only_when_attached_and_never_writes() {
        use kira_app::memory_emotion::MemoryEmotionServices;
        use kira_emotional_engine::CharacterProfile as EmotionProfile;
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");
        let question = "سلف آوارنس و هارنس برای چی بود؟";
        let files = || Arc::new(DiagnosticsFileAccess::default());

        // Without an Emotion handle the Self-Model is reported unavailable, not empty.
        let bare = RuntimeDiagnosticsTools::new(Arc::new(ConsoleLog::default()), diagnostics.clone(), files());
        let bare_out: Value = serde_json::from_str(
            &bare.preflight_observation(&tool_context(question)).expect("preflight"),
        )
        .expect("json");
        assert_eq!(bare_out["observations"][0]["payload"]["self_model"]["available"], false);

        let directory = std::env::temp_dir().join(format!("kira-self10-{}", std::process::id()));
        let kira = kira_core::CharacterId::new("kira").unwrap();
        let emotion_directory = directory.join("emotion");
        let checkpoint_store = Arc::new(
            crate::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
                emotion_directory.clone(),
            ),
        );
        let services = MemoryEmotionServices::new(
            checkpoint_store,
            emotion_directory,
            directory.join("memory"),
            vec![EmotionProfile {
                id: kira.clone(),
                display_name: "AOne".to_owned(),
                identity_version: 1,
                baseline_traits: kira_emotional_engine::learning::DEFAULT_BASELINE
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), *value))
                    .collect(),
            }],
            Arc::new(kira_core::kernel::ManualClock::new(1_800_000_000)),
        )
        .unwrap();
        let (builder, emotion, _memory) = services.register_into(kira_app::RuntimeBuilder::new());
        let mut emotion_runtime = builder.build().unwrap();
        emotion_runtime.start().unwrap();

        let wired = RuntimeDiagnosticsTools::new(Arc::new(ConsoleLog::default()), diagnostics, files())
            .with_emotion(emotion.clone());
        let read = || -> Value {
            serde_json::from_str(
                &wired.preflight_observation(&tool_context(question)).expect("preflight"),
            )
            .expect("json")
        };
        let before = read();
        let model = &before["observations"][0]["payload"]["self_model"];
        assert_eq!(model["available"], true, "{before}");
        assert!(!model.to_string().contains("\"probe_tool\""));

        emotion
            .observe_tool_evidence(
                &kira,
                r#"[{"status":"ok","tool":"probe_tool","capability":"probe_tool","confidence":0.9}]"#,
                None,
            )
            .unwrap();
        let after = read();
        assert!(
            after["observations"][0]["payload"]["self_model"].to_string().contains("\"probe_tool\""),
            "recorded evidence must show in the inventory: {after}"
        );
        // Reading the inventory twice changed nothing: it is read-only.
        assert_eq!(after["observations"][0]["payload"]["self_model"], read()["observations"][0]["payload"]["self_model"]);

        emotion_runtime.shutdown();
        runtime.shutdown();
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn chat_can_read_console_and_health_through_the_capability_broker() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        diagnostics.register_probe(
            "chat_tools_test",
            Duration::from_secs(1),
            true,
            ProbeResult::healthy,
        ).expect("register test health probe");
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let console = Arc::new(ConsoleLog::default());
        console.record("error", "chat.dispatch failed: internal_error");
        let files = Arc::new(DiagnosticsFileAccess::default());
        let factory = RuntimeDiagnosticsTools::new(console, diagnostics, files);
        let port = factory.open(
            tool_context("Please inspect the AOne logs and health"),
            Arc::new(|_| false),
        ).expect("open selected diagnostics tool port");

        let exposed: Vec<String> = port.specs().into_iter().map(|spec| spec.name).collect();
        assert!(exposed.contains(&"kira_console_logs".to_owned()));
        assert!(exposed.contains(&"kira_diagnostics_health".to_owned()));
        assert!(exposed.contains(&"kira_telemetry_logs".to_owned()));
        assert!(exposed.contains(&"kira_startup_error".to_owned()));
        assert!(!exposed.contains(&"kira_crash_evidence".to_owned()));
        assert!(!exposed.contains(&"kira_windows_event_logs".to_owned()));
        assert!(!exposed.contains(&"kira_provider_logs".to_owned()));

        let console_result = port.execute(
            &ToolCall {
                id: "console-test".to_owned(),
                name: "kira_console_logs".to_owned(),
                arguments: json!({"limit": 20}),
            },
            &AtomicBool::new(false),
        );
        assert!(!console_result.is_error);
        assert!(console_result.text.contains("internal_error"));

        let health_result = port.execute(
            &ToolCall {
                id: "health-test".to_owned(),
                name: "kira_diagnostics_health".to_owned(),
                arguments: json!({}),
            },
            &AtomicBool::new(false),
        );
        assert!(!health_result.is_error);
        assert!(health_result.text.contains("HEALTHY"));

        runtime.shutdown();
    }

    #[test]
    fn regular_chat_does_not_open_or_inject_self_observation() {
        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            kira_app::diagnostics::DiagnosticsRuntimeService::new().handle(),
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let context = tool_context("سلام، چه خبر؟");

        assert!(factory.system_guidance(&context).is_none());
        assert!(factory.open(context, Arc::new(|_| false)).is_none());
    }

    #[test]
    fn observation_guidance_overhead_reports_p50_p95_p99() {
        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            kira_app::diagnostics::DiagnosticsRuntimeService::new().handle(),
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let measure = |text: &str| {
            let mut samples = Vec::with_capacity(1_000);
            for _ in 0..1_000 {
                let context = tool_context(text);
                let started = std::time::Instant::now();
                let guidance = factory.system_guidance(&context);
                std::hint::black_box(guidance);
                samples.push(started.elapsed().as_nanos());
            }
            samples.sort_unstable();
            let percentile = |p: usize| samples[((samples.len() - 1) * p).div_ceil(100)];
            (percentile(50), percentile(95), percentile(99))
        };
        let measure_intent = |text: &str| {
            let mut samples = Vec::with_capacity(1_000);
            for _ in 0..1_000 {
                let started = std::time::Instant::now();
                std::hint::black_box(ObservationPlan::resolve(text));
                samples.push(started.elapsed().as_nanos());
            }
            samples.sort_unstable();
            let percentile = |p: usize| samples[((samples.len() - 1) * p).div_ceil(100)];
            (percentile(50), percentile(95), percentile(99))
        };

        let ordinary_text = "سلام، چه خبر؟";
        let diagnostic_text = "Please inspect AOne's crash logs";
        let ordinary = measure(ordinary_text);
        let diagnostic = measure(diagnostic_text);
        let ordinary_intent = measure_intent(ordinary_text);
        let diagnostic_intent = measure_intent(diagnostic_text);
        assert!(ObservationPlan::resolve(ordinary_text).is_none());
        assert!(ObservationPlan::resolve(diagnostic_text).is_some());
        eprintln!(
            "BUG-044 observation overhead (ns): guidance ordinary p50/p95/p99={ordinary:?}; diagnostic={diagnostic:?}; intent ordinary={ordinary_intent:?}; diagnostic={diagnostic_intent:?}"
        );
        for samples in [ordinary, diagnostic, ordinary_intent, diagnostic_intent] {
            assert!(samples.0 <= samples.1 && samples.1 <= samples.2);
        }
    }

    #[test]
    fn observation_intent_selects_only_relevant_sources() {
        let source_names = |text: &str| {
            ObservationPlan::resolve(text)
                .map(|plan| plan.sources.into_iter().map(ObservationSource::name).collect::<Vec<_>>())
                .unwrap_or_default()
        };

        assert_eq!(source_names("Please show me AOne's crash logs"), vec!["crash_evidence"]);
        assert_eq!(source_names("How long did your previous answer actually take?"), vec!["telemetry"]);
        assert_eq!(source_names("AOne Windows Event Viewer logs"), vec!["windows_event_logs"]);
        assert_eq!(source_names("Show Windows Event Viewer logs"), vec!["windows_event_logs"]);
        assert_eq!(source_names("AOne Ollama logs"), vec!["provider_logs"]);
        assert_eq!(source_names("Check Ollama logs"), vec!["provider_logs"]);
        assert!(source_names("What is Windows Event Viewer?").is_empty());
        assert_eq!(source_names("AOne Gemini server logs"), vec!["capability_inventory"]);
        assert_eq!(source_names("خودآگاهی ای‌وان را بررسی کن"), vec!["capability_inventory"]);
        assert!(source_names("مفهوم لاگ در نرم‌افزار چیست؟").is_empty());
        assert!(source_names("سلام، چه خبر؟").is_empty());

        let context = tool_context("Please show me AOne's crash logs");
        let clone = context.clone();
        assert!(Arc::ptr_eq(&context.observation_plan, &clone.observation_plan));
        assert_eq!(
            context.resolved_observation_plan().map(|plan| plan.sources),
            clone.resolved_observation_plan().map(|plan| plan.sources),
        );
    }

    #[test]
    fn runtime_evidence_tools_are_scoped_wrapped_and_deduplicated() {
        let service = DiagnosticsRuntimeService::new();
        let diagnostics = service.handle();
        let mut runtime = kira_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("build diagnostics runtime");
        runtime.start().expect("start diagnostics runtime");

        let factory = RuntimeDiagnosticsTools::new(
            Arc::new(ConsoleLog::default()),
            diagnostics,
            Arc::new(DiagnosticsFileAccess::default()),
        );
        let context = tool_context("How long did your previous answer actually take?");
        let guidance = factory.system_guidance(&context).expect("runtime reasoning policy");
        assert!(guidance.contains("done_ms"));
        assert!(guidance.contains("schema_version 1"));
        assert!(guidance.contains("telemetry"));

        let port = factory.open(context, Arc::new(|_| false))
            .expect("the explicit timing intent should expose telemetry");
        let exposed: Vec<String> = port.specs().into_iter().map(|spec| spec.name).collect();
        assert_eq!(exposed, vec!["kira_telemetry_logs"]);

        let call = ToolCall {
            id: "model-selected-telemetry".to_owned(),
            name: "kira_telemetry_logs".to_owned(),
            arguments: json!({"limit": 4}),
        };
        let result = port.execute(&call, &AtomicBool::new(false));
        assert!(!result.is_error, "an unavailable source is a valid evidence result: {}", result.text);
        let envelope: Value = serde_json::from_str(&result.text).expect("evidence envelope JSON");
        assert_eq!(envelope["schema_version"], 1);
        assert_eq!(envelope["source"], "telemetry");
        assert_eq!(envelope["status"], "unavailable");
        assert!(envelope["observed_at_unix_ms"].as_u64().unwrap_or_default() > 0);
        assert!(envelope["coverage"].as_array().is_some_and(|coverage| !coverage.is_empty()));
        assert_eq!(envelope["payload"]["available"], false);

        let repeated = port.execute(&call, &AtomicBool::new(false));
        assert_eq!(repeated.text, result.text, "same-turn repeated reads must reuse their evidence");

        runtime.shutdown();
    }

    #[test]
    fn intent_resolution_latency_reports_p50_p95_p99() {
        for (label, text) in [
            ("ordinary", "سلام، چه خبر؟"),
            ("diagnostic", "Please inspect AOne logs and health"),
        ] {
            let mut samples = Vec::with_capacity(128);
            for _ in 0..128 {
                let started = std::time::Instant::now();
                let resolved = ObservationPlan::resolve(text);
                std::hint::black_box(&resolved);
                samples.push(started.elapsed().as_nanos());
            }
            samples.sort_unstable();
            let percentile = |value: usize| samples[(samples.len() - 1) * value / 100];
            println!(
                "self_observation.intent_resolve.{label}: p50={}ns p95={}ns p99={}ns",
                percentile(50),
                percentile(95),
                percentile(99),
            );
        }
    }
