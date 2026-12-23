//! Semantic emotion labels and keyword weights used by Kira's non-visual reply inference.
//! Avatar reactions, animation timing, gestures and presentation state intentionally do not live here.

use serde_json::Value;

/// Canonical semantic labels consumed by the reply-tag parser and keyword classifier.
pub fn canonical_emotions() -> Value {
    match serde_json::from_str::<Value>(include_str!("emotion_catalogue.json")) {
        Ok(Value::Array(items)) => Value::Array(items),
        _ => Value::Array(Vec::new()),
    }
}

/// Classifier thresholds sourced from the deterministic emotional-engine policy.
pub fn canonical_keyword_intensity() -> Value {
    serde_json::json!({
        "base": crate::policy::CLASSIFIER_KEYWORD_BASE_SCORE,
        "per_hit": crate::policy::CLASSIFIER_KEYWORD_PER_HIT_SCORE,
        "max": crate::policy::CLASSIFIER_KEYWORD_MAX_SCORE,
        "min_hits": crate::policy::CLASSIFIER_MIN_KEYWORD_HITS
    })
}

#[cfg(test)]
mod tests {
    use super::{canonical_emotions, canonical_keyword_intensity};
    use crate::{classifier::classify_reply_emotion, emotion_parser::parse_reply_tags};
    use serde_json::Value;

    #[test]
    fn semantic_catalogue_has_no_avatar_presentation_payload() {
        let catalogue = canonical_emotions();
        let entries = catalogue.as_array().expect("emotion catalogue array");
        assert!(entries.len() >= 30);
        assert!(entries
            .iter()
            .any(|entry| entry.get("id").and_then(Value::as_str) == Some("happy")));
        for entry in entries {
            for visual_key in [
                "reaction",
                "animation",
                "transition",
                "gesture",
                "face",
                "duration",
            ] {
                assert!(
                    entry.get(visual_key).is_none(),
                    "unexpected visual field: {visual_key}"
                );
            }
        }
    }

    #[test]
    fn reply_parser_and_classifier_keep_semantic_emotion_inference() {
        let catalogue = canonical_emotions();
        let config = canonical_keyword_intensity();

        let parsed = parse_reply_tags("hello there [happy]", &catalogue).expect("tag parse");
        let parsed: Value = serde_json::from_str(&parsed).expect("parsed reply JSON");
        assert_eq!(parsed["source"], "tag");
        assert_eq!(parsed["emotions"], serde_json::json!(["happy"]));

        let classified = classify_reply_emotion("great awesome", &catalogue, &config);
        assert_eq!(classified.map(|(id, _)| id), Some("happy".to_owned()));

        let persian = classify_reply_emotion("خیلی خوشحال شدم", &catalogue, &config);
        assert_eq!(persian.map(|(id, _)| id), Some("happy".to_owned()));
    }

    #[test]
    fn classifier_configuration_is_complete() {
        let config = canonical_keyword_intensity();
        for key in ["base", "per_hit", "max", "min_hits"] {
            assert!(
                config.get(key).is_some(),
                "missing classifier setting: {key}"
            );
        }
    }
}
