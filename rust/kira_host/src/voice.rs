//! `voice.settings_snapshot` / `voice.update_settings` over the Settings owner. Only the listed
//! voice keys are reachable; anything else is refused before any write happens.
use kira_app::settings::{SettingsAuthorizer};
use crate::settings_runtime::{SettingsHandle};
use kira_core::boundary::IntoEnvelope;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub const VOICE_KEYS: [&str; 27] = [
    "voice_engine",
    "gemini_live_provider",
    "gemini_live_model",
    "gemini_tts_model",
    "gemini_live_proactive_audio",
    "gemini_voice",
    "voice_local_fallback",
    "voice_native_components",
    "voice_rate",
    "voice_volume",
    "mic_device",
    "output_device",
    "mic_gain",
    "mic_sensitivity",
    "wake_timeout",
    "barge_in",
    "speak_replies",
    "stream_speech",
    "local_voice_asr",
    "local_voice_asr_backend",
    "realtime_asr_enabled",
    "tts_engine",
    "default_tts_backend",
    "local_voice_tts",
    "local_voice_asr_model",
    "local_voice_tts_model",
    "stt_language",
];

fn failed() -> IpcError {
    IpcError::new("internal_error", "voice settings are unavailable", true)
}

fn availability_key(engine: &str) -> Option<&'static str> {
    match engine.trim().to_ascii_lowercase().as_str() {
        "piper" => Some("piper"),
        "kitten" => Some("kitten"),
        "cloud" | "cloudwav" | "gemini" | "gemini_cloud" | "gemini_tts" | "google_cloud"
        | "cloud_wav" => Some("cloud_wav"),
        _ => None,
    }
}

fn unavailable_engine(values: &Map<String, Value>, data_dir: &std::path::Path) -> Option<String> {
    let report = crate::voice_tts::availability(data_dir);
    for key in ["default_tts_backend", "tts_engine"] {
        let Some(engine) = values.get(key).and_then(Value::as_str) else {
            continue;
        };
        let Some(availability_key) = availability_key(engine) else {
            continue;
        };
        let available = report
            .get(availability_key)
            .and_then(|entry| entry.get("available"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !available {
            let reason = report
                .get(availability_key)
                .and_then(|entry| entry.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("unavailable");
            return Some(format!(
                "TTS engine '{engine}' is unavailable: {reason}"
            ));
        }
    }
    None
}

pub fn register<A>(
    d: &mut Dispatcher,
    h: SettingsHandle<A>,
    data_dir: std::path::PathBuf,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
{
    let hh = h.clone();
    let snapshot = move || -> Result<Value, IpcError> {
        let keys: Vec<String> = VOICE_KEYS.iter().map(|k| (*k).to_owned()).collect();
        hh.get_many(&keys, None)
            .map(|m| json!(m))
            .map_err(|_| failed())
    };
    let snap = snapshot.clone();
    d.register(
        "voice.settings_snapshot",
        Box::new(move |_| Ok(json!({"values": snap()?}))),
    )?;
    d.register(
        "voice.update_settings",
        Box::new(move |r| {
            let values: Map<String, Value> = r
                .payload
                .get("values")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if values.is_empty() || values.keys().any(|k| !VOICE_KEYS.contains(&k.as_str())) {
                return Err(IpcError::new(
                    "invalid_payload",
                    "unsupported voice setting",
                    false,
                ));
            }
            if let Some(message) = unavailable_engine(&values, &data_dir) {
                return Err(IpcError::new("invalid_payload", &message, false));
            }
            let batch: BTreeMap<String, Value> = values.into_iter().collect();
            let written = h.set_many(&batch, None)
                .map_err(|error| {
                    IpcError::new(
                        "invalid_payload",
                        error.safe_message(),
                        false,
                    )
                })?
                .into_iter()
                .map(|result| result.key)
                .collect::<Vec<_>>();
            Ok(json!({"written": written, "values": snapshot()?}))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::VOICE_KEYS;
    use std::collections::HashSet;

    #[test]
    fn voice_settings_allowlist_covers_the_desktop_voice_controls_without_duplicates() {
        let keys = [
            "voice_engine", "gemini_live_provider", "gemini_live_model", "gemini_tts_model",
            "gemini_live_proactive_audio", "gemini_voice", "voice_local_fallback",
            "voice_native_components", "voice_rate", "voice_volume", "mic_device",
            "output_device", "mic_gain", "mic_sensitivity", "wake_timeout", "barge_in",
            "speak_replies", "stream_speech", "local_voice_asr", "local_voice_asr_backend",
            "realtime_asr_enabled", "tts_engine", "default_tts_backend", "local_voice_tts",
            "local_voice_asr_model", "local_voice_tts_model", "stt_language",
        ];
        let unique = VOICE_KEYS.iter().copied().collect::<HashSet<_>>();
        assert_eq!(unique.len(), VOICE_KEYS.len());
        for key in keys {
            assert!(VOICE_KEYS.contains(&key), "missing Voice setting key: {key}");
        }
    }
}
