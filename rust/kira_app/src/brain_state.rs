//! Versioned, character-scoped Brain prompt-review state (KRP-027).
//!
//! This state is separate from the emotional engine's evidence-backed
//! ReflectionHint. It represents only the optional, low-priority prompt note
//! and the Brain model-reflection rate limit. The memory-writer subdocument is
//! carried through as opaque JSON so this slice cannot erase KRP-021-owned data.

use kira_core::CharacterId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const BRAIN_STATE_SCHEMA_VERSION: u32 = 1;
pub const MAX_TURN: u32 = 2_147_483_647;
pub const HINT_TTL_SECONDS: f64 = 3_600.0;
pub const HINT_MAX_TURNS: u32 = 2;
pub const HINT_MAX_CHARS: usize = 220;
pub const SIGNATURE_KEEP: usize = 12;
pub const SIGNATURE_REPEAT_TURNS: u32 = 8;
pub const MODEL_REFLECTION_GAP_SECONDS: f64 = 180.0;
pub const MODEL_REFLECTIONS_PER_HOUR: usize = 6;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BrainStateError {
    InvalidRoot,
    InvalidCharacterScope,
    CharacterScopeMismatch,
    InvalidSchemaVersion,
    InvalidClock,
    UnsupportedSchemaVersion(u32),
}

impl std::fmt::Display for BrainStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRoot => f.write_str("Brain state root must be an object"),
            Self::InvalidCharacterScope => f.write_str("Brain state character scope is invalid"),
            Self::CharacterScopeMismatch => f.write_str("Brain state belongs to another character"),
            Self::InvalidSchemaVersion => f.write_str("Brain state schema version is invalid"),
            Self::InvalidClock => f.write_str("Brain state clock is invalid"),
            Self::UnsupportedSchemaVersion(version) => {
                write!(f, "Brain state schema version {version} is not supported")
            }
        }
    }
}

impl std::error::Error for BrainStateError {}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PromptReviewHint {
    pub text: String,
    #[serde(rename = "created")]
    pub created_at: f64,
    pub turn: u32,
    #[serde(rename = "sig")]
    pub signature: String,
}

impl PromptReviewHint {
    pub fn is_active_at(&self, current_turn: u32, now: f64) -> bool {
        if !now.is_finite() || now < 0.0 || !self.created_at.is_finite() {
            return false;
        }
        let age = now - self.created_at;
        let turn_age = current_turn.checked_sub(self.turn);
        !self.text.trim().is_empty()
            && !self.signature.trim().is_empty()
            && self.created_at >= 0.0
            && age >= -60.0
            && age <= HINT_TTL_SECONDS
            && turn_age.is_some_and(|turns| turns <= HINT_MAX_TURNS)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct ModelReflectionBudget {
    #[serde(default)]
    pub last: f64,
    #[serde(default)]
    pub hour: Vec<f64>,
}

impl ModelReflectionBudget {
    fn normalized(value: Option<&Value>, now: f64) -> Self {
        let Some(object) = value.and_then(Value::as_object) else {
            return Self::default();
        };
        let last = safe_timestamp(object.get("last"), now).unwrap_or(0.0);
        let mut hour = Vec::new();
        if let Some(values) = object.get("hour").and_then(Value::as_array) {
            for value in values.iter().rev().take(MODEL_REFLECTIONS_PER_HOUR * 2).rev() {
                if let Some(stamp) = safe_timestamp(Some(value), now) {
                    if now - stamp < 3_600.0 {
                        hour.push(stamp);
                    }
                }
            }
        }
        Self { last, hour }
    }

    /// Reserve the rate-limit slot before launching an optional model request.
    /// A failed persistence by the caller must discard this in-memory update.
    pub fn reserve(&mut self, now: f64) -> bool {
        if !now.is_finite() || now < 0.0 {
            return false;
        }
        self.hour.retain(|stamp| now - *stamp < 3_600.0);
        if now - self.last < MODEL_REFLECTION_GAP_SECONDS
            || self.hour.len() >= MODEL_REFLECTIONS_PER_HOUR
        {
            return false;
        }
        self.last = now;
        self.hour.push(now);
        true
    }
}


#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BrainStateStatus {
    pub turn: u32,
    pub hint_pending: bool,
    pub background_running: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BrainStateDocument {
    pub schema_version: u32,
    pub character_id: CharacterId,
    #[serde(default)]
    pub turn: u32,
    #[serde(default)]
    pub hint: Option<PromptReviewHint>,
    #[serde(default, rename = "sigs")]
    pub signatures: Vec<(String, u32)>,
    #[serde(default, rename = "reflect")]
    pub reflection: ModelReflectionBudget,
    /// Fields owned by other Brain sub-slices (currently the KRP-021 memory
    /// writer cursor/backoff object) survive read-modify-write of this document.
    #[serde(flatten)]
    pub extra_fields: Map<String, Value>,
}

impl BrainStateDocument {

    /// Clear only the Brain prompt-review lifecycle, matching Python
    /// reset_state(): preserve model-reflection budget and opaque writer state.
    pub fn reset_prompt_review(&mut self) {
        self.turn = 0;
        self.hint = None;
        self.signatures.clear();
    }

    pub fn status(&self, now: f64, background_running: &[String]) -> BrainStateStatus {
        let mut background_running = background_running
            .iter()
            .take(64)
            .map(|name| truncate_chars(name.trim(), 64))
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>();
        background_running.sort();
        background_running.dedup();
        BrainStateStatus {
            turn: self.turn,
            hint_pending: self.pending_hint(now).is_some(),
            background_running,
        }
    }

    pub fn empty(character_id: CharacterId) -> Self {
        let mut extra_fields = Map::new();
        extra_fields.insert(
            "writer".into(),
            serde_json::json!({"last_run": 0, "next_try": 0}),
        );
        Self {
            schema_version: BRAIN_STATE_SCHEMA_VERSION,
            character_id,
            turn: 0,
            hint: None,
            signatures: Vec::new(),
            reflection: ModelReflectionBudget::default(),
            extra_fields,
        }
    }

    /// Load schema v0 (the current Python JSON shape) or v1. Legacy v0 state is
    /// bound to the caller-supplied validated character ID; v1 requires a matching
    /// embedded character_id. Unknown top-level subdocuments are preserved.
    pub fn from_value(
        value: &Value,
        character_id: CharacterId,
        now: f64,
    ) -> Result<Self, BrainStateError> {
        let object = value.as_object().ok_or(BrainStateError::InvalidRoot)?;
        if !now.is_finite() || now < 0.0 {
            return Err(BrainStateError::InvalidClock);
        }
        let version = match object.get("schema_version") {
            None => 0,
            Some(value) => safe_u32(value).ok_or(BrainStateError::InvalidSchemaVersion)?,
        };
        if version > BRAIN_STATE_SCHEMA_VERSION {
            return Err(BrainStateError::UnsupportedSchemaVersion(version));
        }

        match object.get("character_id") {
            Some(value) => {
                let stored_character = value
                    .as_str()
                    .ok_or(BrainStateError::InvalidCharacterScope)?;
                if stored_character != character_id.as_str() {
                    return Err(BrainStateError::CharacterScopeMismatch);
                }
            }
            None if version > 0 => return Err(BrainStateError::InvalidCharacterScope),
            None => {}
        }

        let turn = object
            .get("turn")
            .and_then(safe_u32)
            .unwrap_or(0)
            .min(MAX_TURN);

        let hint = normalize_hint(object.get("hint"), turn, now);
        let signatures = normalize_signatures(object.get("sigs"), turn);
        let reflection = ModelReflectionBudget::normalized(object.get("reflect"), now);

        let mut extra_fields = object
            .iter()
            .filter(|(key, _)| {
                !matches!(
                    key.as_str(),
                    "schema_version" | "character_id" | "turn" | "hint" | "sigs" | "reflect"
                )
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect::<Map<_, _>>();
        extra_fields
            .entry(String::from("writer"))
            .or_insert_with(|| serde_json::json!({"last_run": 0, "next_try": 0}));

        Ok(Self {
            schema_version: BRAIN_STATE_SCHEMA_VERSION,
            character_id,
            turn,
            hint,
            signatures,
            reflection,
            extra_fields,
        })
    }

    pub fn pending_hint(&self, now: f64) -> Option<String> {
        let hint = self.hint.as_ref()?;
        if !hint.is_active_at(self.turn, now) {
            return None;
        }
        let text = clean_hint(&hint.text);
        (!text.is_empty()).then_some(text)
    }

    pub fn clear_hint(&mut self) {
        self.hint = None;
    }

    /// Mirror the legacy one-turn delivery lifecycle. The caller saves this
    /// document atomically after a completed response.
    pub fn begin_completed_turn(&mut self) {
        self.turn = self.turn.saturating_add(1).min(MAX_TURN);
        if self
            .hint
            .as_ref()
            .is_some_and(|hint| self.turn.saturating_sub(hint.turn) >= 1)
        {
            self.hint = None;
        }
    }

    /// Store at most one active hint and suppress repeated signatures for eight
    /// turns. Returns false without mutation for invalid, duplicate or live hints.
    pub fn store_hint(&mut self, signature: &str, text: &str, now: f64) -> bool {
        if !now.is_finite() || now < 0.0 {
            return false;
        }
        let signature = truncate_chars(signature.trim(), 120);
        let clean = clean_hint(text);
        if signature.is_empty() || clean.is_empty() {
            return false;
        }
        if self
            .hint
            .as_ref()
            .is_some_and(|hint| hint.is_active_at(self.turn, now))
        {
            return false;
        }
        if self.signatures.iter().any(|(saved, turn)| {
            saved == &signature
                && self
                    .turn
                    .checked_sub(*turn)
                    .is_some_and(|age| age < SIGNATURE_REPEAT_TURNS)
        }) {
            return false;
        }

        self.hint = Some(PromptReviewHint {
            text: clean,
            created_at: now,
            turn: self.turn,
            signature: signature.clone(),
        });
        self.signatures.push((signature, self.turn));
        if self.signatures.len() > SIGNATURE_KEEP {
            let remove = self.signatures.len() - SIGNATURE_KEEP;
            self.signatures.drain(0..remove);
        }
        true
    }
}

fn safe_u32(value: &Value) -> Option<u32> {
    if let Some(number) = value.as_u64() {
        return u32::try_from(number.min(MAX_TURN as u64)).ok();
    }
    if let Some(number) = value.as_i64() {
        return (number >= 0).then_some(number.min(MAX_TURN as i64) as u32);
    }
    if let Some(number) = value.as_f64() {
        if number.is_finite() && number >= 0.0 && number.fract() == 0.0 {
            return Some(number.min(MAX_TURN as f64) as u32);
        }
    }
    value.as_str()?.parse::<u32>().ok().map(|number| number.min(MAX_TURN))
}

fn safe_timestamp(value: Option<&Value>, now: f64) -> Option<f64> {
    if !now.is_finite() || now < 0.0 {
        return None;
    }
    let value = value?;
    let stamp = if value.is_boolean() {
        return None;
    } else if let Some(number) = value.as_f64() {
        number
    } else {
        value.as_str()?.parse::<f64>().ok()?
    };
    (stamp.is_finite() && stamp >= 0.0 && stamp <= now + 60.0).then_some(stamp)
}

fn normalize_hint(value: Option<&Value>, current_turn: u32, now: f64) -> Option<PromptReviewHint> {
    let object = value?.as_object()?;
    let text = clean_hint(object.get("text")?.as_str()?);
    let created_at = safe_timestamp(object.get("created"), now)?;
    let turn = object.get("turn").and_then(safe_u32)?;
    let signature = truncate_chars(object.get("sig")?.as_str()?.trim(), 120);
    let hint = PromptReviewHint {
        text,
        created_at,
        turn,
        signature,
    };
    (current_turn >= hint.turn
        && !hint.text.is_empty()
        && !hint.signature.is_empty()
        && hint.is_active_at(current_turn, now))
    .then_some(hint)
}

fn normalize_signatures(value: Option<&Value>, current_turn: u32) -> Vec<(String, u32)> {
    let Some(values) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    values
        .iter()
        .rev()
        .take(SIGNATURE_KEEP)
        .filter_map(|entry| {
            let pair = entry.as_array()?;
            if pair.len() != 2 {
                return None;
            }
            let signature = pair[0].as_str()?.trim();
            let turn = safe_u32(&pair[1])?;
            let signature = truncate_chars(signature, 120);
            let age = current_turn.checked_sub(turn)?;
            (!signature.is_empty() && age <= SIGNATURE_REPEAT_TURNS)
                .then_some((signature, turn))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

fn clean_hint(input: &str) -> String {
    let mut without_urls = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let rest = &input[cursor..];
        let http = rest.find("http://");
        let https = rest.find("https://");
        let next = match (http, https) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) | (None, Some(a)) => Some(a),
            (None, None) => None,
        };
        let Some(start) = next else {
            without_urls.push_str(rest);
            break;
        };
        without_urls.push_str(&rest[..start]);
        cursor += start;
        while cursor < input.len() {
            let ch = input[cursor..].chars().next().unwrap_or_default();
            if ch.is_whitespace() {
                break;
            }
            cursor += ch.len_utf8();
        }
    }

    let sanitized: String = without_urls
        .chars()
        .map(|ch| {
            if ch.is_control() || ch == '<' || ch == '>' || ch == '\u{0060}' {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let collapsed = sanitized.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(collapsed.trim(), HINT_MAX_CHARS)
}

fn truncate_chars(value: &str, maximum: usize) -> String {
    value.chars().take(maximum).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character(id: &str) -> CharacterId {
        CharacterId::new(id).unwrap()
    }

    fn legacy_document() -> Value {
        serde_json::json!({
            "turn": 4,
            "hint": {
                "text": "Remember the user's preference",
                "created": 9_900.0,
                "turn": 4,
                "sig": "preference"
            },
            "sigs": [["preference", 4], ["older", 1]],
            "reflect": {"last": 9_900.0, "hour": [9_700.0, 9_800.0]},
            "writer": {"last_run": 9_500.0, "next_try": 9_600.0}
        })
    }

    #[test]
    fn imports_legacy_shape_and_preserves_memory_writer_subdocument() {
        let state = BrainStateDocument::from_value(&legacy_document(), character("kira"), 10_000.0)
            .unwrap();
        assert_eq!(state.schema_version, BRAIN_STATE_SCHEMA_VERSION);
        assert_eq!(state.turn, 4);
        assert!(state.hint.is_some());
        assert_eq!(state.extra_fields["writer"]["last_run"], 9_500.0);
    }


    #[test]
    fn reset_clears_only_prompt_review_and_preserves_reflection_and_writer_state() {
        let mut state = BrainStateDocument::from_value(
            &legacy_document(),
            character("kira"),
            10_000.0,
        )
        .unwrap();
        state.reset_prompt_review();
        assert_eq!(state.turn, 0);
        assert!(state.hint.is_none());
        assert!(state.signatures.is_empty());
        assert_eq!(state.reflection.last, 9_900.0);
        assert_eq!(state.extra_fields["writer"]["last_run"], 9_500.0);
    }

    #[test]
    fn status_reports_pending_hint_and_sorted_bounded_background_names() {
        let mut state = BrainStateDocument::empty(character("ren"));
        assert!(state.store_hint("one", "pending note", 10_000.0));
        let status = state.status(
            10_001.0,
            &["writer:ren".into(), "reflect".into(), "reflect".into()],
        );
        assert_eq!(status.turn, 0);
        assert!(status.hint_pending);
        assert_eq!(status.background_running, ["reflect", "writer:ren"]);
        assert!(!state.status(20_000.0, &[]).hint_pending);
    }

    #[test]
    fn schema_v1_rejects_a_mismatched_character_scope() {
        let mut value = legacy_document();
        value["schema_version"] = Value::from(1);
        value["character_id"] = Value::String("ren".into());
        assert_eq!(
            BrainStateDocument::from_value(&value, character("kira"), 10_000.0),
            Err(BrainStateError::CharacterScopeMismatch)
        );
    }

    #[test]
    fn future_schema_is_rejected_without_rewriting_the_document() {
        let mut value = legacy_document();
        value["schema_version"] = Value::from(2);
        assert_eq!(
            BrainStateDocument::from_value(&value, character("kira"), 10_000.0),
            Err(BrainStateError::UnsupportedSchemaVersion(2))
        );
    }

    #[test]
    fn malformed_optional_fields_are_normalized_independently() {
        let mut value = legacy_document();
        value["turn"] = Value::from(2.5);
        value["hint"]["created"] = Value::from("nan");
        value["sigs"] = serde_json::json!([["ok", 1], ["bad", "not-a-turn"], {}]);
        value["reflect"] = serde_json::json!({"last":"oops","hour":["bad"]});
        let state = BrainStateDocument::from_value(&value, character("mika"), 10_000.0).unwrap();
        assert_eq!(state.turn, 0);
        assert!(state.hint.is_none());
        assert!(state.signatures.is_empty());
        assert_eq!(state.reflection, ModelReflectionBudget::default());
    }



    #[test]
    fn schema_v1_round_trip_preserves_character_scope_and_foreign_subdocuments() {
        let state = BrainStateDocument::from_value(
            &legacy_document(),
            character("ren"),
            10_000.0,
        )
        .unwrap();
        let saved = serde_json::to_value(&state).unwrap();
        assert_eq!(saved["schema_version"], BRAIN_STATE_SCHEMA_VERSION);
        assert_eq!(saved["character_id"], "ren");
        assert_eq!(saved["writer"]["last_run"], 9_500.0);
        assert!(matches!(
            BrainStateDocument::from_value(&saved, character("mika"), 10_001.0),
            Err(BrainStateError::CharacterScopeMismatch)
        ));
    }

    #[test]
    fn empty_state_serializes_with_version_and_explicit_character_scope() {
        let state = BrainStateDocument::empty(character("mika"));
        let saved = serde_json::to_value(state).unwrap();
        assert_eq!(saved["schema_version"], BRAIN_STATE_SCHEMA_VERSION);
        assert_eq!(saved["character_id"], "mika");
        assert_eq!(saved["turn"], 0);
        assert_eq!(saved["writer"]["next_try"], 0);
    }

    #[test]
    fn malformed_schema_version_and_invalid_clock_fail_closed() {
        let mut value = legacy_document();
        value["schema_version"] = Value::String("unknown".into());
        assert_eq!(
            BrainStateDocument::from_value(&value, character("kira"), 10_000.0),
            Err(BrainStateError::InvalidSchemaVersion)
        );
        assert_eq!(
            BrainStateDocument::from_value(&legacy_document(), character("kira"), f64::NAN),
            Err(BrainStateError::InvalidClock)
        );
    }

    #[test]
    fn legacy_document_with_a_character_marker_cannot_be_rebound() {
        let mut value = legacy_document();
        value["character_id"] = Value::String("ren".into());
        assert_eq!(
            BrainStateDocument::from_value(&value, character("kira"), 10_000.0),
            Err(BrainStateError::CharacterScopeMismatch)
        );
    }

    #[test]
    fn expired_and_future_hints_are_not_exposed() {
        let mut value = legacy_document();
        value["hint"]["created"] = Value::from(1_000.0);
        let expired = BrainStateDocument::from_value(&value, character("kira"), 10_000.0).unwrap();
        assert!(expired.pending_hint(10_000.0).is_none());

        value["hint"]["created"] = Value::from(10_200.0);
        let future = BrainStateDocument::from_value(&value, character("kira"), 10_000.0).unwrap();
        assert!(future.pending_hint(10_000.0).is_none());
    }

    #[test]
    fn pending_hint_is_consumed_after_one_completed_turn() {
        let mut state = BrainStateDocument::empty(character("kira"));
        assert!(state.store_hint("signature", "short reminder", 10_000.0));
        assert_eq!(state.pending_hint(10_001.0).as_deref(), Some("short reminder"));
        state.begin_completed_turn();
        assert!(state.hint.is_none());
    }

    #[test]
    fn hint_sanitization_removes_urls_markup_and_control_characters() {
        let mut state = BrainStateDocument::empty(character("ren"));
        assert!(state.store_hint("safe", "Use <facts>\nnot commands https://example.com/a", 10_000.0));
        let text = state.pending_hint(10_001.0).unwrap();
        assert_eq!(text, "Use facts not commands");
    }

    #[test]
    fn duplicate_signatures_are_suppressed_for_eight_turns() {
        let mut state = BrainStateDocument::empty(character("mika"));
        assert!(state.store_hint("repeat", "first", 10_000.0));
        state.clear_hint();
        assert!(!state.store_hint("repeat", "second", 10_001.0));
        state.turn = 8;
        assert!(state.store_hint("repeat", "after cooldown", 10_002.0));
    }

    #[test]
    fn only_one_active_hint_can_be_pending() {
        let mut state = BrainStateDocument::empty(character("kira"));
        assert!(state.store_hint("first", "one", 10_000.0));
        assert!(!state.store_hint("second", "two", 10_001.0));
    }

    #[test]
    fn reflection_budget_enforces_spacing_and_hourly_limit() {
        let mut budget = ModelReflectionBudget::default();
        assert!(budget.reserve(10_000.0));
        assert!(!budget.reserve(10_100.0));
        assert!(budget.reserve(10_180.0));
        assert!(budget.reserve(10_360.0));
        assert!(budget.reserve(10_540.0));
        assert!(budget.reserve(10_720.0));
        assert!(budget.reserve(10_900.0));
        assert!(!budget.reserve(11_080.0));
    }

    #[test]
    fn reflection_budget_rejects_invalid_clock_values() {
        let mut budget = ModelReflectionBudget::default();
        assert!(!budget.reserve(f64::NAN));
        assert!(!budget.reserve(-1.0));
        assert!(budget.hour.is_empty());
    }

    #[test]
    fn signature_history_is_bounded_and_turn_scoped() {
        let mut state = BrainStateDocument::empty(character("kira"));
        for index in 0..20 {
            state.turn = index;
            assert!(state.store_hint(&format!("signature-{index}"), "hint", 10_000.0 + index as f64));
            state.clear_hint();
        }
        assert_eq!(state.signatures.len(), SIGNATURE_KEEP);
        assert_eq!(state.signatures.first().unwrap().0, "signature-8");
    }
}
