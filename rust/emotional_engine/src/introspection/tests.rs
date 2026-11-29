use super::*;

use super::*;

    #[test]
    fn reflection_requires_evidence_and_expires() {
        let hint = ReflectionHint {
            text: "Check tool result before claiming success".into(),
            evidence_ids: vec!["event-1".into()],
            created_at: 10,
            expires_at: 100,
        };
        assert!(hint.validate(50));
        assert!(!hint.validate(101));
        let unsupported = ReflectionHint {
            evidence_ids: vec![],
            ..hint
        };
        assert!(!unsupported.validate(50));
    }

    #[test]
    fn self_model_rejects_future_evidence_and_future_reflection_creation() {
        let capability = CapabilityEstimate {
            capability: "tool_verification".into(),
            confidence: 0.9,
            evidence_count: 2,
            evidence_status: EvidenceStatus::Verified,
            evidence_ids: vec!["event-1".into()],
            last_verified_at: 101,
        };
        let future_hint = ReflectionHint {
            text: "Check the latest tool result".into(),
            evidence_ids: vec!["event-2".into()],
            created_at: 101,
            expires_at: 200,
        };
        assert!(!capability.validate_at_time(100.0));
        assert!(!future_hint.validate(100));

        let model = SelfModel {
            character_id: Some(CharacterId::new("kira").unwrap()),
            capabilities: vec![capability],
            active_hint: None,
            uncertainty_count: 0,
            verified_corrections: 0,
            ..SelfModel::default()
        };
        assert!(!model.validate(100));
    }

    #[test]
    fn self_model_deserialization_rejects_unknown_fields() {
        let payload = r#"{
            "character_id": "kira",
            "evidence": [],
            "capabilities": [],
            "limits": [],
            "active_hint": null,
            "uncertainty_count": 0,
            "verified_corrections": 0,
            "unexpected": true
        }"#;
        assert!(serde_json::from_str::<SelfModel>(payload).is_err());
    }

    #[test]
    fn fractional_time_rejects_expired_reflection_and_future_evidence() {
        let capability = CapabilityEstimate {
            capability: "tool_verification".into(),
            confidence: 0.9,
            evidence_count: 1,
            evidence_status: EvidenceStatus::Verified,
            evidence_ids: vec!["event-4".into()],
            last_verified_at: 101,
        };
        let expired_hint = ReflectionHint {
            text: "This hint expires at the integer boundary".into(),
            evidence_ids: vec!["event-4".into()],
            created_at: 90,
            expires_at: 100,
        };
        assert!(!capability.validate_at_time(100.5));
        assert!(!expired_hint.validate_at_time(100.5));
    }

    #[test]
    fn legacy_unreferenced_capability_is_downgraded_to_unknown() {
        let payload = r#"{
            "capability": "tool_verification",
            "confidence": 0.9,
            "evidence_count": 2,
            "evidence_status": "verified",
            "last_verified_at": 101
        }"#;
        let estimate: CapabilityEstimate = serde_json::from_str(payload).unwrap();
        assert_eq!(estimate.evidence_status, EvidenceStatus::Unknown);
        assert_eq!(estimate.confidence, 0.0);
        assert_eq!(estimate.evidence_count, 0);
        assert_eq!(estimate.last_verified_at, 0);
    }
