use crate::{AudioError, AudioResult};
use serde_json::Value;
use std::collections::BTreeMap;

pub const VOICE_SETTINGS_SCHEMA_VERSION: u32 = 1;
const MAX_SETTINGS_BYTES: usize = 64 * 1024;
const MAX_SETTINGS_KEYS: usize = 64;

const VOICE_SETTING_KEYS: &[&str] = &[
    "voice_rate", "voice_volume", "output_device", "mic_device", "mic_gain",
    "mic_sensitivity", "stt_language", "stream_speech", "voice_engine",
    "tts_engine", "default_tts_backend", "gemini_voice", "kitten_model",
    "gemini_live_provider", "gemini_live_model", "voice_local_fallback",
    "local_voice_asr_backend", "local_voice_asr_model", "realtime_asr_enabled",
    "barge_in", "wake_timeout", "speak_replies", "local_voice_asr",
    "local_voice_tts", "local_voice_tts_model", "gemini_live_proactive_audio",
    "gemini_tts_model", "voice_native_components",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceRoute {
    Local,
    GeminiLive,
}

impl VoiceRoute {
    pub fn parse(value: &str) -> AudioResult<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "local" => Ok(Self::Local),
            "gemini_live" => Ok(Self::GeminiLive),
            _ => Err(AudioError::InvalidConfiguration("unsupported voice route")),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::GeminiLive => "gemini_live",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteCapabilities {
    pub local_ready: bool,
    pub gemini_live_ready: bool,
    pub allow_local_fallback: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecision {
    pub requested: VoiceRoute,
    pub active: VoiceRoute,
    pub fallback_reason: Option<&'static str>,
}

pub fn resolve_voice_route(
    requested: VoiceRoute,
    capabilities: RouteCapabilities,
) -> AudioResult<RouteDecision> {
    let ready = match requested {
        VoiceRoute::Local => capabilities.local_ready,
        VoiceRoute::GeminiLive => capabilities.gemini_live_ready,
    };
    if ready {
        return Ok(RouteDecision { requested, active: requested, fallback_reason: None });
    }
    if requested == VoiceRoute::GeminiLive
        && capabilities.allow_local_fallback
        && capabilities.local_ready
    {
        return Ok(RouteDecision {
            requested,
            active: VoiceRoute::Local,
            fallback_reason: Some("gemini_live_unavailable"),
        });
    }
    Err(AudioError::InvalidConfiguration(match requested {
        VoiceRoute::Local => "local voice route is unavailable",
        VoiceRoute::GeminiLive => "Gemini Live is unavailable and local fallback is disabled",
    }))
}

/// A validated, versioned subset of the existing settings dictionary.
/// Character profiles and unrelated application settings are intentionally excluded.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceSettingsSnapshot {
    pub schema_version: u32,
    pub values: BTreeMap<String, Value>,
}

impl VoiceSettingsSnapshot {
    pub fn from_legacy_json(payload: &str) -> AudioResult<Self> {
        if payload.len() > MAX_SETTINGS_BYTES {
            return Err(AudioError::InvalidConfiguration("voice settings snapshot exceeds size limit"));
        }
        let root: Value = serde_json::from_str(payload)
            .map_err(|_| AudioError::InvalidConfiguration("voice settings snapshot is not valid JSON"))?;
        let object = root.as_object()
            .ok_or(AudioError::InvalidConfiguration("voice settings snapshot must be an object"))?;
        let version = object.get("schema_version").and_then(Value::as_u64)
            .ok_or(AudioError::InvalidConfiguration("voice settings schema_version is required"))?;
        if version != u64::from(VOICE_SETTINGS_SCHEMA_VERSION) {
            return Err(AudioError::InvalidConfiguration("unsupported voice settings schema version"));
        }
        let values = object.get("values").and_then(Value::as_object)
            .ok_or(AudioError::InvalidConfiguration("voice settings values must be an object"))?;
        if values.len() > MAX_SETTINGS_KEYS {
            return Err(AudioError::InvalidConfiguration("voice settings snapshot has too many keys"));
        }
        let mut filtered = BTreeMap::new();
        for (key, value) in values {
            if VOICE_SETTING_KEYS.contains(&key.as_str()) {
                filtered.insert(key.clone(), value.clone());
            }
        }
        Ok(Self { schema_version: VOICE_SETTINGS_SCHEMA_VERSION, values: filtered })
    }

    pub fn to_json(&self) -> AudioResult<String> {
        let payload = serde_json::json!({
            "schema_version": self.schema_version,
            "values": &self.values,
        });
        let encoded = serde_json::to_string(&payload)
            .map_err(|_| AudioError::InvalidConfiguration("could not encode voice settings snapshot"))?;
        if encoded.len() > MAX_SETTINGS_BYTES {
            return Err(AudioError::InvalidConfiguration("voice settings snapshot exceeds size limit"));
        }
        Ok(encoded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_route_falls_back_only_when_explicitly_enabled() {
        let caps = RouteCapabilities { local_ready: true, gemini_live_ready: false, allow_local_fallback: true };
        let decision = resolve_voice_route(VoiceRoute::GeminiLive, caps).expect("fallback");
        assert_eq!(decision.active, VoiceRoute::Local);
        assert_eq!(decision.fallback_reason, Some("gemini_live_unavailable"));
        let disabled = RouteCapabilities { allow_local_fallback: false, ..caps };
        assert!(resolve_voice_route(VoiceRoute::GeminiLive, disabled).is_err());
    }

    #[test]
    fn route_is_not_fallback_when_requested_engine_is_ready() {
        let caps = RouteCapabilities { local_ready: true, gemini_live_ready: true, allow_local_fallback: true };
        let decision = resolve_voice_route(VoiceRoute::GeminiLive, caps).expect("live");
        assert_eq!(decision.active, VoiceRoute::GeminiLive);
        assert_eq!(decision.fallback_reason, None);
    }

    #[test]
    fn versioned_snapshot_filters_non_voice_and_character_data() {
        let snapshot = VoiceSettingsSnapshot::from_legacy_json(
            r#"{"schema_version":1,"values":{"voice_rate":125,"active_character_id":"ren","character_tts_profiles":{"ren":{}}}}"#
        ).expect("snapshot");
        assert_eq!(snapshot.values.len(), 1);
        assert_eq!(snapshot.values.get("voice_rate"), Some(&Value::from(125)));
        let round_trip = VoiceSettingsSnapshot::from_legacy_json(&snapshot.to_json().expect("encode"))
            .expect("decode");
        assert_eq!(snapshot, round_trip);
    }

    #[test]
    fn rejects_unknown_version_and_oversized_payload() {
        assert!(VoiceSettingsSnapshot::from_legacy_json(r#"{"schema_version":2,"values":{}}"#).is_err());
        assert!(VoiceSettingsSnapshot::from_legacy_json(&" ".repeat(MAX_SETTINGS_BYTES + 1)).is_err());
    }
}
