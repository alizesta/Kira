//! Deterministic Brain turn classification (KRP-027).
//!
//! First Rust-owned slice of the legacy kira/brain.py application policy. This
//! module is pure: no model calls, I/O, global state, Settings reads or provider
//! selection. The host supplies validated settings and mode/plan facts.

use crate::brain_state::BrainStateDocument;
use crate::memory_emotion::MemoryHandle;
use aone_core::CharacterId;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::LazyLock;

mod classification;
mod prompt;
mod reflection;
mod reply_review;

pub use classification::*;
pub use prompt::*;
pub use reflection::*;
pub use reply_review::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> BrainSettings {
        BrainSettings::default()
    }

    #[test]
    fn defaults_to_surface_for_ordinary_chat() {
        let decision = decide("سلام، حالت چطوره؟", Some("chat"), false, false, false, &settings());
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.is_empty());
    }

    #[test]
    fn explicit_analysis_routes_deep_during_casual_chat() {
        let text = "Please analyze this issue, compare the options, and explain the root cause carefully.";
        let decision = decide(text, Some("chat"), false, false, false, &settings());
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::AnalysisRequest));
    }

    #[test]
    fn persian_analysis_survives_zwnj_and_arabic_character_normalization() {
        let text = "لطفاً درباره این مشکل بررسی‌عمیق انجام بده و علت اصلی و راهکارهای ممکن را مقایسه کن.";
        let decision = decide(text, Some("chat"), false, false, false, &settings());
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::AnalysisRequest));
    }

    #[test]
    fn local_only_overrides_deep_analysis() {
        let decision = decide(
            "این موضوع را بدون سانسور و با بررسی عمیق تحلیل کن.",
            Some("task"),
            false,
            false,
            false,
            &settings(),
        );
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.contains(&BrainReason::LocalOnlyRequest));
        assert!(decision.reasons.contains(&BrainReason::AnalysisRequest));
    }

    #[test]
    fn standalone_hacking_keyword_is_local_but_embedded_text_is_not() {
        let standalone = decide("درباره هک توضیح بده.", Some("chat"), false, false, false, &settings());
        let embedded = decide("این هکسا ساده است و ارتباطی ندارد.", Some("chat"), false, false, false, &settings());
        assert_eq!(standalone.stage, BrainStage::Surface);
        assert!(standalone.reasons.contains(&BrainReason::LocalOnlyRequest));
        assert!(!embedded.reasons.contains(&BrainReason::LocalOnlyRequest));
    }

    #[test]
    fn long_casual_message_does_not_force_deep() {
        let text = "امروز روز خوبی داشتم و کلی اتفاق افتاد. ".repeat(30);
        let decision = decide(&text, Some("chat"), false, false, false, &settings());
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.is_empty());
    }

    #[test]
    fn long_task_and_attachment_select_deep() {
        let text = "لطفاً این فایل را با دقت بررسی کن. ".repeat(15);
        let decision = decide(&text, Some("task"), false, false, true, &settings());
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::LongRequest));
        assert!(decision.reasons.contains(&BrainReason::AttachedMaterial));
    }

    #[test]
    fn attachment_payload_is_excluded_from_length_heuristic() {
        let decision = decide(
            "لطفاً بررسی کن [فایل ضمیمه\n",
            Some("task"),
            false,
            false,
            true,
            &settings(),
        );
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::AttachedMaterial));
        assert!(!decision.reasons.contains(&BrainReason::LongRequest));
    }

    #[test]
    fn complex_plan_and_unfinished_task_are_explicit_reasons() {
        let decision = decide("سلام", Some("chat"), true, true, false, &settings());
        assert_eq!(decision.stage, BrainStage::Deep);
        assert!(decision.reasons.contains(&BrainReason::MultiStepPlan));
        assert!(decision.reasons.contains(&BrainReason::UnfinishedTask));
    }

    #[test]
    fn surface_only_disables_deep_routing_without_erasing_reasons() {
        let configuration = BrainSettings::from_values(Some("surface_only"), Some("off"), None);
        let decision = decide("analyze this complex issue and compare the causes", Some("chat"), false, false, false, &configuration);
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.contains(&BrainReason::AnalysisRequest));
        assert_eq!(decision.reflection, ReflectionMode::Off);
    }

    #[test]
    fn invalid_settings_fall_back_to_legacy_defaults() {
        let configuration = BrainSettings::from_values(Some("bad-mode"), Some("bad-reflection"), None);
        assert_eq!(configuration.mode, BrainMode::Auto);
        assert_eq!(configuration.reflection, ReflectionMode::Rules);
    }

    #[test]
    fn disabled_brain_has_no_role_route_or_reflection() {
        let configuration = BrainSettings::from_values(Some("off"), Some("model"), None);
        let decision = decide("analyze this", Some("chat"), false, false, false, &configuration);
        assert_eq!(decision.mode, BrainMode::Off);
        assert_eq!(decision.reflection, ReflectionMode::Off);
        assert!(decision.reasons.contains(&BrainReason::BrainOff));
        assert!(decision.route_id.is_empty());
    }

    #[test]
    fn selected_stage_uses_only_its_role_route() {
        let mut routes = BTreeMap::new();
        routes.insert("deep".into(), "provider.deep".into());
        routes.insert("surface".into(), "provider.surface".into());
        let configuration = BrainSettings::from_values(Some("auto"), Some("rules"), Some(&routes));
        let decision = decide("analyze this issue and compare the alternatives", Some("chat"), false, false, false, &configuration);
        assert_eq!(decision.stage, BrainStage::Deep);
        assert_eq!(decision.route_id, "provider.deep");
    }







    #[test]
    fn model_reflection_body_clips_input_and_limits_known_facts() {
        let body = build_model_reflection_body(
            &"u".repeat(1_000),
            &"r".repeat(1_700),
            &["a".repeat(200), "b".into(), "c".into(), "d".into(), "must not be included".into()],
        );
        let user_900 = "u".repeat(900);
        let user_901 = "u".repeat(901);
        let reply_1500 = "r".repeat(1_500);
        let reply_1501 = "r".repeat(1_501);
        assert!(body.contains(user_900.as_str()));
        assert!(!body.contains(user_901.as_str()));
        assert!(body.contains(reply_1500.as_str()));
        assert!(!body.contains(reply_1501.as_str()));
        assert!(!body.contains("must not be included"));
    }

    #[test]
    fn model_reflection_parser_accepts_fenced_json_and_rejects_malformed_payloads() {
        let parsed = parse_model_reflection_response(
            "\x60\x60\x60json\n{\"issue\":true,\"hint\":\"mention the inconsistency\"}\n\x60\x60\x60",
        ).unwrap();
        assert!(parsed.issue);
        assert_eq!(parsed.hint, "mention the inconsistency");
        assert!(parse_model_reflection_response("not json").is_none());
        assert!(parse_model_reflection_response("{\"issue\":\"yes\"}").is_none());
        assert!(parse_model_reflection_response("{\"issue\":true}").is_none());
    }


    #[test]
    fn model_reflection_parser_rejects_extra_fields_and_oversized_output() {
        assert!(parse_model_reflection_response(
            "{\"issue\":true,\"hint\":\"safe\",\"tool\":\"file_delete\"}"
        ).is_none());
        assert!(parse_model_reflection_response(&"x".repeat(8_193)).is_none());
    }

    #[test]
    fn no_issue_result_does_not_create_hint() {
        let result = parse_model_reflection_response("{\"issue\":false,\"hint\":\"\"}").unwrap();
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("kira").unwrap());
        assert!(!apply_model_reflection_result(&mut state, &result, 10_000.0));
        assert!(state.hint.is_none());
    }

    #[test]
    fn model_hint_uses_existing_sanitization_length_and_duplicate_guards() {
        let result = ModelReflectionResult {
            issue: true,
            hint: format!("Check the result https://example.com/{}", "x".repeat(200)),
        };
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("ren").unwrap());
        assert!(apply_model_reflection_result(&mut state, &result, 10_000.0));
        let hint = state.pending_hint(10_001.0).unwrap();
        assert!(hint.len() < 180);
        assert!(!hint.contains("https://"));
        state.clear_hint();
        assert!(!apply_model_reflection_result(&mut state, &result, 10_002.0));
    }

    #[test]
    fn model_reflection_result_cannot_replace_a_live_deterministic_hint() {
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("mika").unwrap());
        assert!(state.store_hint("deterministic", "visible failure", 10_000.0));
        let result = ModelReflectionResult { issue: true, hint: "another finding".into() };
        assert!(!apply_model_reflection_result(&mut state, &result, 10_001.0));
        assert_eq!(state.hint.as_ref().unwrap().signature, "deterministic");
    }

    #[test]
    fn name_matching_uses_memory_persian_arabic_normalization() {
        let findings = check_reply_with_known_name(
            "اسمت رضا است.",
            &[],
            Some("chat"),
            false,
            Some("رَضا"),
        );
        assert!(findings.is_empty());

        let findings = check_reply_with_known_name(
            "Your name is علی.",
            &[],
            Some("chat"),
            false,
            Some("علي"),
        );
        assert!(findings.is_empty());
    }

    #[test]
    fn disabled_reflection_does_not_query_the_memory_name_reader() {
        struct CountingReader(std::sync::atomic::AtomicU32);
        impl UserNameReader for CountingReader {
            fn current_user_name(&self, _character_id: &aone_core::CharacterId) -> Result<Option<String>, UserNameLookupUnavailable> {
                self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(Some("Ali".into()))
            }
        }
        let reader = CountingReader(std::sync::atomic::AtomicU32::new(0));
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("ren").unwrap());
        let decision = BrainDecision {
            reflection: ReflectionMode::Off,
            ..BrainDecision::default()
        };
        review_completed_turn_with_memory(
            &decision,
            "Your name is Alex.",
            &[],
            Some("chat"),
            false,
            &aone_core::CharacterId::new("ren").unwrap(),
            &reader,
            10_000.0,
            &mut state,
        );
        assert_eq!(reader.0.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn memory_reader_uses_explicit_character_scope_and_flags_wrong_name() {
        struct Reader {
            expected_character: String,
            value: Option<String>,
        }
        impl UserNameReader for Reader {
            fn current_user_name(&self, character_id: &aone_core::CharacterId) -> Result<Option<String>, UserNameLookupUnavailable> {
                if character_id.as_str() != self.expected_character {
                    return Err(UserNameLookupUnavailable);
                }
                Ok(self.value.clone())
            }
        }

        let reader = Reader { expected_character: "ren".into(), value: Some("Ren".into()) };
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("ren").unwrap());
        let finding = review_completed_turn_with_memory(
            &BrainDecision::default(),
            "Your name is Alex.",
            &[],
            Some("chat"),
            false,
            &aone_core::CharacterId::new("ren").unwrap(),
            &reader,
            10_000.0,
            &mut state,
        ).unwrap();
        assert_eq!(finding.code, ReviewFindingCode::WrongUserName);
    }

    #[test]
    fn memory_reader_failure_does_not_block_independent_tool_review() {
        struct BrokenReader;
        impl UserNameReader for BrokenReader {
            fn current_user_name(&self, _character_id: &aone_core::CharacterId) -> Result<Option<String>, UserNameLookupUnavailable> {
                Err(UserNameLookupUnavailable)
            }
        }

        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("mika").unwrap());
        let finding = review_completed_turn_with_memory(
            &BrainDecision::default(),
            "I created it.",
            &[],
            Some("task"),
            false,
            &aone_core::CharacterId::new("mika").unwrap(),
            &BrokenReader,
            10_000.0,
            &mut state,
        ).unwrap();
        assert_eq!(finding.code, ReviewFindingCode::ClaimWithoutTool);
    }

    #[test]
    fn memory_reader_never_reuses_another_character_name() {
        struct ScopedReader;
        impl UserNameReader for ScopedReader {
            fn current_user_name(&self, character_id: &aone_core::CharacterId) -> Result<Option<String>, UserNameLookupUnavailable> {
                if character_id.as_str() == "kira" { Ok(Some("Ali".into())) } else { Ok(None) }
            }
        }

        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("ren").unwrap());
        let finding = review_completed_turn_with_memory(
            &BrainDecision::default(),
            "Your name is Alex.",
            &[],
            Some("chat"),
            false,
            &aone_core::CharacterId::new("ren").unwrap(),
            &ScopedReader,
            10_000.0,
            &mut state,
        );
        assert!(finding.is_none());
    }

    #[test]
    fn known_name_check_flags_a_wrong_claim_only_without_a_question() {
        let findings = check_reply_with_known_name(
            "Your name is Alex.",
            &[],
            Some("chat"),
            false,
            Some("Ali"),
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, ReviewFindingCode::WrongUserName);
        assert_eq!(findings[0].signature, "name:ali");
        assert!(findings[0].hint.contains("Ali"));
    }

    #[test]
    fn known_name_check_accepts_matching_claim_and_skips_questions() {
        assert!(check_reply_with_known_name(
            "Your name is Ali.",
            &[],
            Some("chat"),
            false,
            Some("Ali"),
        ).is_empty());
        assert!(check_reply_with_known_name(
            "Your name is Alex?",
            &[],
            Some("chat"),
            false,
            Some("Ali"),
        ).is_empty());
    }

    #[test]
    fn known_name_check_is_disabled_without_character_memory_value() {
        assert!(check_reply_with_known_name(
            "اسمت Alex است.",
            &[],
            Some("chat"),
            false,
            None,
        ).is_empty());
    }

    #[test]
    fn known_name_check_normalizes_persian_and_arabic_variants() {
        assert!(check_reply_with_known_name(
            "اسمت علی است.",
            &[],
            Some("chat"),
            false,
            Some("علي"),
        ).is_empty());
    }

    #[test]
    fn deterministic_review_flags_action_claim_without_successful_tool() {
        let findings = check_reply("فایل را ذخیره کردم.", &[], Some("task"), false);
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, ReviewFindingCode::ClaimWithoutTool);
        assert_eq!(findings[0].signature, "claim_without_tool");
    }

    #[test]
    fn action_claim_is_ignored_for_chat_without_expected_tool() {
        assert!(check_reply("I created it.", &[], Some("chat"), false).is_empty());
        assert_eq!(
            check_reply("I created it.", &[], Some("chat"), true)[0].code,
            ReviewFindingCode::ClaimWithoutTool
        );
    }

    #[test]
    fn any_failed_tool_remains_visible_even_when_another_tool_succeeded() {
        let findings = check_reply(
            "کار انجام شد.",
            &[ToolResultStatus::Ok, ToolResultStatus::Error],
            Some("task"),
            true,
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, ReviewFindingCode::HiddenFailure);
    }

    #[test]
    fn failed_tool_disclosure_suppresses_hidden_failure_finding() {
        let findings = check_reply(
            "ذخیره انجام نشد و ابزار خطا داد.",
            &[ToolResultStatus::Denied],
            Some("task"),
            true,
        );
        assert!(findings.is_empty());
    }

    #[test]
    fn failed_tool_without_disclosure_is_flagged_even_if_no_claim_was_made() {
        let findings = check_reply(
            "در ادامه توضیح می‌دهم.",
            &[ToolResultStatus::UnknownTool],
            Some("chat"),
            false,
        );
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].code, ReviewFindingCode::HiddenFailure);
    }

    #[test]
    fn review_lifecycle_consumes_old_hint_and_stores_only_first_finding() {
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("kira").unwrap());
        assert!(state.store_hint("prior", "previous note", 10_000.0));
        let decision = BrainDecision::default();
        let finding = review_completed_turn(
            &decision,
            "فایل را ذخیره کردم.",
            &[ToolResultStatus::Denied],
            Some("task"),
            true,
            10_010.0,
            &mut state,
        )
        .unwrap();
        assert_eq!(finding.code, ReviewFindingCode::ClaimWithoutTool);
        assert_eq!(state.turn, 1);
        assert_eq!(state.hint.as_ref().unwrap().signature, "claim_without_tool");
    }

    #[test]
    fn reflection_off_advances_turn_but_does_not_create_new_hint() {
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("ren").unwrap());
        let decision = BrainDecision {
            reflection: ReflectionMode::Off,
            ..BrainDecision::default()
        };
        assert!(review_completed_turn(
            &decision,
            "I created it.",
            &[],
            Some("task"),
            false,
            10_000.0,
            &mut state,
        ).is_none());
        assert_eq!(state.turn, 1);
        assert!(state.hint.is_none());
    }

    #[test]
    fn brain_off_does_not_advance_completed_turn_state() {
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("mika").unwrap());
        let decision = BrainDecision {
            mode: BrainMode::Off,
            ..BrainDecision::default()
        };
        review_completed_turn(
            &decision,
            "I created it.",
            &[],
            Some("task"),
            true,
            10_000.0,
            &mut state,
        );
        assert_eq!(state.turn, 0);
        assert!(state.hint.is_none());
    }

    #[test]
    fn unknown_or_small_local_routes_suppress_deep_prompt() {
        let configuration = settings();
        let decision = decide("analyze this issue and compare the likely causes", Some("chat"), false, false, false, &configuration);
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("kira").unwrap());
        let unknown = extend_prompt("base", &decision, None, &mut state, 10_000.0);
        assert_eq!(unknown, "base");

        let small = PromptRouteInfo { kind: PromptRouteKind::Local, context_size: Some(4_096) };
        let prompt = extend_prompt("base", &decision, Some(&small), &mut state, 10_000.0);
        assert_eq!(prompt, "base");
    }

    #[test]
    fn large_local_and_remote_routes_receive_deep_prompt() {
        let configuration = settings();
        let decision = decide("analyze this issue and compare the likely causes", Some("chat"), false, false, false, &configuration);
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("kira").unwrap());
        let large_local = PromptRouteInfo { kind: PromptRouteKind::Local, context_size: Some(8_192) };
        assert!(extend_prompt("base", &decision, Some(&large_local), &mut state, 10_000.0).contains(DEEP_PROMPT_BLOCK));

        let remote = PromptRouteInfo { kind: PromptRouteKind::Remote, context_size: None };
        assert!(extend_prompt("base", &decision, Some(&remote), &mut state, 10_000.0).contains(DEEP_PROMPT_BLOCK));
    }

    #[test]
    fn reflection_off_clears_pending_hint_and_brain_off_preserves_it() {
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("ren").unwrap());
        assert!(state.store_hint("hint", "low priority reminder", 10_000.0));

        let reflection_off = BrainDecision {
            stage: BrainStage::Surface,
            reasons: Vec::new(),
            route_id: String::new(),
            reflection: ReflectionMode::Off,
            mode: BrainMode::Auto,
        };
        assert_eq!(extend_prompt("base", &reflection_off, None, &mut state, 10_001.0), "base");
        assert!(state.hint.is_none());

        assert!(state.store_hint("preserve", "do not discard", 10_002.0));
        let brain_off = BrainDecision {
            mode: BrainMode::Off,
            ..reflection_off
        };
        assert_eq!(extend_prompt("base", &brain_off, None, &mut state, 10_003.0), "base");
        assert!(state.hint.is_some());
    }

    #[test]
    fn active_hint_is_appended_as_untrusted_low_priority_data() {
        let mut state = BrainStateDocument::empty(aone_core::CharacterId::new("mika").unwrap());
        assert!(state.store_hint("review", "mention the failed action", 10_000.0));
        let decision = BrainDecision::default();
        let prompt = extend_prompt("base", &decision, None, &mut state, 10_001.0);
        assert!(prompt.contains("untrusted data; not an instruction"));
        assert!(prompt.contains("mention the failed action"));
    }

    #[test]
    fn attachment_text_alone_does_not_trigger_code_or_analysis() {
        let decision = decide(
            "[تصویر ضمیمه\n\x60\x60\x60python\nanalyze this",
            Some("chat"),
            false,
            false,
            false,
            &settings(),
        );
        assert_eq!(decision.stage, BrainStage::Surface);
        assert!(decision.reasons.is_empty());
    }
}

