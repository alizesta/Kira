//! Host composition for the single Local Voice TTS scheduler.
//!
//! Piper is the default native process backend. Gemini Cloud uses Google's
//! Cloud Text-to-Speech REST API and Application Default Credentials. Kitten
//! deliberately remains unavailable until a native Rust inference backend exists.
use kira_app::settings::SettingsAuthorizer;
use kira_app::voice::{VoiceProcessExitObserver, VoiceTtsEngineFactoryWithExitObserver};
use crate::settings_runtime::SettingsHandle;
use kira_voice_runtime::{
    AudioError, AudioSpec, PiperProcessBackend, RoutedWavTtsEngine, TtsCancellationToken,
    TtsEngine, TtsProfileSnapshot, TtsRequest, WavSynthesisBackend,
};
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroize;

const MAX_CLOUD_TEXT_BYTES: usize = 4_000;
const MAX_CLOUD_RESPONSE_BYTES: u64 = 32 * 1024 * 1024;
const TOKEN_COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
const TOKEN_CACHE_TTL: Duration = Duration::from_secs(45 * 60);
const CLOUD_REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
const DEFAULT_CLOUD_MODEL: &str = "gemini-2.5-flash-tts";
const DEFAULT_CLOUD_VOICE: &str = "Zephyr";

const GEMINI_TTS_MODELS: &[&str] = &[
    "gemini-3.1-flash-tts-preview",
    "gemini-2.5-flash-tts",
    "gemini-2.5-pro-tts",
    "gemini-2.5-flash-lite-preview-tts",
];

const GEMINI_TTS_VOICES: &[&str] = &[
    "Achernar", "Achird", "Algenib", "Algieba", "Alnilam", "Aoede", "Autonoe",
    "Callirrhoe", "Charon", "Despina", "Enceladus", "Erinome", "Fenrir", "Gacrux",
    "Iapetus", "Kore", "Laomedeia", "Leda", "Orus", "Pulcherrima", "Puck",
    "Rasalgethi", "Sadachbia", "Sadaltager", "Schedar", "Sulafat", "Umbriel",
    "Vindemiatrix", "Zephyr", "Zubenelgenubi",
];

struct SecretValue(String);

impl SecretValue {
    fn new(value: String) -> Self {
        Self(value)
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

struct CachedToken {
    value: String,
    expires_at: Instant,
}

impl Drop for CachedToken {
    fn drop(&mut self) {
        self.value.zeroize();
    }
}

struct GoogleCloudGeminiTtsBackend {
    agent: ureq::Agent,
    project_id: Option<String>,
    location: String,
    default_model: String,
    default_voice: String,
    cached_token: Option<CachedToken>,
}

fn configured_project_id() -> Option<String> {
    [
        "GOOGLE_CLOUD_PROJECT",
        "GCLOUD_PROJECT",
        "KIRA_GOOGLE_CLOUD_PROJECT",
    ]
    .into_iter()
    .find_map(|name| std::env::var(name).ok())
    .map(|value| value.trim().to_owned())
    .filter(|value| valid_project_id(value))
}

fn google_adc_configured() -> bool {
    if let Some(path) = std::env::var_os("GOOGLE_APPLICATION_CREDENTIALS") {
        if Path::new(&path).is_file() {
            return true;
        }
    }
    if let Some(dir) = std::env::var_os("CLOUDSDK_CONFIG") {
        if Path::new(&dir).join("application_default_credentials.json").is_file() {
            return true;
        }
    }
    #[cfg(windows)]
    let fallback = std::env::var_os("APPDATA")
        .map(|base| PathBuf::from(base).join("gcloud"));
    #[cfg(not(windows))]
    let fallback = std::env::var_os("HOME")
        .map(|base| PathBuf::from(base).join(".config").join("gcloud"));
    fallback
        .map(|dir| dir.join("application_default_credentials.json").is_file())
        .unwrap_or(false)
}

impl GoogleCloudGeminiTtsBackend {
    fn new(default_model: String, default_voice: String) -> Self {
        let project_id = configured_project_id();
        let location = std::env::var("KIRA_GOOGLE_CLOUD_TTS_LOCATION")
            .unwrap_or_else(|_| "eu".to_owned())
            .trim().to_ascii_lowercase();
        let location = if matches!(location.as_str(), "global" | "eu" | "us") {
            location
        } else {
            "eu".to_owned()
        };
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_write(Duration::from_secs(5))
            .timeout_read(CLOUD_REQUEST_TIMEOUT)
            .build();
        Self {
            agent,
            project_id,
            location,
            default_model,
            default_voice,
            cached_token: None,
        }
    }

    fn access_token(&mut self) -> Result<SecretValue, AudioError> {
        if let Some(cached) = self.cached_token.as_ref() {
            if cached.expires_at > Instant::now() {
                return Ok(SecretValue::new(cached.value.clone()));
            }
        }
        let value = obtain_access_token()?;
        self.cached_token = Some(CachedToken {
            value: value.clone(),
            expires_at: Instant::now() + TOKEN_CACHE_TTL,
        });
        Ok(SecretValue::new(value))
    }

    fn endpoint(&self) -> String {
        if self.location == "global" {
            "https://texttospeech.googleapis.com/v1/text:synthesize".to_owned()
        } else {
            format!(
                "https://{}-texttospeech.googleapis.com/v1/text:synthesize",
                self.location
            )
        }
    }
}

impl WavSynthesisBackend for GoogleCloudGeminiTtsBackend {
    fn synthesize_wav(
        &mut self,
        request: &TtsRequest,
        _sentence_index: u32,
        profile: &TtsProfileSnapshot,
        cancellation: &TtsCancellationToken,
    ) -> Result<Vec<u8>, AudioError> {
        if cancellation.is_cancelled() {
            return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
        }
        if request.text.trim().is_empty() || request.text.len() > MAX_CLOUD_TEXT_BYTES {
            return Err(AudioError::InvalidBuffer(
                "Gemini Cloud TTS text must contain 1–4000 UTF-8 bytes",
            ));
        }
        let project_id = self.project_id.clone().ok_or(AudioError::InvalidConfiguration(
            "Gemini Cloud TTS requires GOOGLE_CLOUD_PROJECT and Google Cloud Text-to-Speech billing",
        ))?;
        let model = resolve_model(profile.model_id.as_deref(), &self.default_model)?;
        let voice = resolve_voice(profile.voice_id.as_deref(), &self.default_voice);
        let language = if contains_persian_or_arabic(&request.text) { "fa-IR" } else { "en-US" };
        let body = json!({
            "input": { "text": request.text },
            "voice": {
                "languageCode": language,
                "name": voice,
                "modelName": model
            },
            "audioConfig": {
                "audioEncoding": "LINEAR16",
                "sampleRateHertz": 24000
            }
        });
        let body = serde_json::to_string(&body)
            .map_err(|_| AudioError::InvalidConfiguration("Gemini Cloud TTS request could not be encoded"))?;
        let token = self.access_token()?;
        let endpoint = self.endpoint();
        let response = self.agent.post(&endpoint)
            .set("Authorization", &format!("Bearer {}", token.as_str()))
            .set("x-goog-user-project", &project_id)
            .set("Content-Type", "application/json")
            .send_string(&body);
        let response = match response {
            Ok(response) => response,
            Err(ureq::Error::Status(code, _)) => {
                return Err(AudioError::EngineFailure(format!(
                    "Gemini Cloud TTS returned HTTP {code}; check Cloud Text-to-Speech API access and billing"
                )));
            }
            Err(_) => {
                return Err(AudioError::EngineFailure(
                    "Gemini Cloud TTS request failed; check network and Google Cloud credentials".to_owned(),
                ));
            }
        };
        drop(token);
        if cancellation.is_cancelled() {
            return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
        }
        let mut response_bytes = Vec::new();
        response.into_reader()
            .take(MAX_CLOUD_RESPONSE_BYTES + 1)
            .read_to_end(&mut response_bytes)
            .map_err(|_| AudioError::EngineFailure("Gemini Cloud TTS response could not be read".to_owned()))?;
        if response_bytes.len() as u64 > MAX_CLOUD_RESPONSE_BYTES {
            return Err(AudioError::InvalidBuffer("Gemini Cloud TTS response exceeds the size limit"));
        }
        let value: Value = serde_json::from_slice(&response_bytes)
            .map_err(|_| AudioError::EngineFailure("Gemini Cloud TTS returned invalid JSON".to_owned()))?;
        let encoded = value.get("audioContent").and_then(Value::as_str)
            .ok_or_else(|| AudioError::EngineFailure("Gemini Cloud TTS response has no audioContent".to_owned()))?;
        let audio = base64::engine::general_purpose::STANDARD.decode(encoded)
            .map_err(|_| AudioError::EngineFailure("Gemini Cloud TTS returned invalid audio encoding".to_owned()))?;
        if cancellation.is_cancelled() {
            return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
        }
        linear16_as_wav(audio)
    }
}

fn valid_project_id(value: &str) -> bool {
    (6..=64).contains(&value.len())
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn resolve_model<'a>(selected: Option<&'a str>, fallback: &'a str) -> Result<&'a str, AudioError> {
    let model = selected.map(str::trim).filter(|value| !value.is_empty()).unwrap_or(fallback);
    let model = match model {
        // Migrate Kira's previous preview-era default to the current GA Cloud TTS model.
        "gemini-2.5-flash-preview-tts" => "gemini-2.5-flash-tts",
        other => other,
    };
    if GEMINI_TTS_MODELS.contains(&model) {
        Ok(model)
    } else {
        Err(AudioError::InvalidConfiguration("The configured Gemini TTS model is not supported by the Cloud Text-to-Speech API"))
    }
}

fn resolve_voice<'a>(selected: Option<&'a str>, fallback: &'a str) -> &'a str {
    selected.filter(|voice| GEMINI_TTS_VOICES.contains(voice)).unwrap_or_else(|| {
        if GEMINI_TTS_VOICES.contains(&fallback) { fallback } else { DEFAULT_CLOUD_VOICE }
    })
}

fn contains_persian_or_arabic(text: &str) -> bool {
    text.chars().any(|character| {
        matches!(character as u32,
            0x0600..=0x06ff | 0x0750..=0x077f | 0x08a0..=0x08ff
            | 0xfb50..=0xfdff | 0xfe70..=0xfeff
        )
    })
}

fn linear16_as_wav(audio: Vec<u8>) -> Result<Vec<u8>, AudioError> {
    if audio.starts_with(b"RIFF") {
        if audio.len() < 44 || &audio[8..12] != b"WAVE" {
            return Err(AudioError::InvalidBuffer("Gemini Cloud TTS returned an invalid WAV header"));
        }
        return Ok(audio);
    }
    if audio.is_empty() || audio.len() % 2 != 0 || audio.len() as u64 > MAX_CLOUD_RESPONSE_BYTES {
        return Err(AudioError::InvalidBuffer("Gemini Cloud TTS returned invalid LINEAR16 PCM"));
    }
    let data_len = u32::try_from(audio.len())
        .map_err(|_| AudioError::InvalidBuffer("Gemini Cloud TTS audio is too large for WAV"))?;
    let riff_len = data_len.checked_add(36)
        .ok_or(AudioError::InvalidBuffer("Gemini Cloud TTS WAV size overflow"))?;
    let mut wav = Vec::with_capacity(audio.len() + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_len.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&24_000u32.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&audio);
    Ok(wav)
}

/// Non-secret variables the gcloud child needs to locate its own credential store.
/// No provider key or access token is ever forwarded; gcloud reads ADC from disk.
/// `GOOGLE_APPLICATION_CREDENTIALS` is a file path (already checked by
/// `google_adc_configured`), not a credential value, and is the documented override for
/// locating the ADC file.
const GCLOUD_ENV_ALLOWLIST: &[&str] = &[
    "PATH", "HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "SystemRoot", "SYSTEMROOT",
    "ComSpec", "TEMP", "TMP", "CLOUDSDK_CONFIG", "CLOUDSDK_PYTHON",
    "GOOGLE_APPLICATION_CREDENTIALS",
];

fn gcloud_child_environment(
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<(&'static str, std::ffi::OsString)> {
    GCLOUD_ENV_ALLOWLIST.iter().filter_map(|name| lookup(name).map(|v| (*name, v))).collect()
}

fn obtain_access_token() -> Result<String, AudioError> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("cmd.exe");
        command.args(["/d", "/s", "/c", "gcloud auth application-default print-access-token"]);
        command.creation_flags(0x0800_0000);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = Command::new("gcloud");
        command.args(["auth", "application-default", "print-access-token"]);
        command
    };
    command.env_clear();
    for (name, value) in gcloud_child_environment(|name| std::env::var_os(name)) {
        command.env(name, value);
    }
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn()
        .map_err(|_| AudioError::InvalidConfiguration(
            "Google Cloud ADC is unavailable; run gcloud auth application-default login",
        ))?;
    let deadline = Instant::now() + TOKEN_COMMAND_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let output = child.wait_with_output()
                    .map_err(|_| AudioError::EngineFailure("Google Cloud token command could not be read".to_owned()))?;
                if !status.success() {
                    return Err(AudioError::InvalidConfiguration(
                        "Google Cloud ADC is not configured; run gcloud auth application-default login",
                    ));
                }
                let token = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                if token.is_empty() || token.len() > 8192 {
                    return Err(AudioError::InvalidConfiguration("Google Cloud ADC returned an invalid access token"));
                }
                return Ok(token);
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AudioError::EngineFailure("Google Cloud ADC token command timed out".to_owned()));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AudioError::EngineFailure("Google Cloud ADC token command failed".to_owned()));
            }
        }
    }
}

/// Reports which TTS engines can actually synthesize in this Host configuration.
/// The UI uses this to disable engines without a configured backend instead of
/// accepting a setting that can only fail at speak time.
pub fn availability(data_dir: &Path) -> Value {
    let piper_reason = if crate::device::piper_executable(data_dir).is_err() {
        Some("piper_executable_missing")
    } else if crate::device::default_piper_model(data_dir).is_err() {
        Some("piper_model_missing")
    } else {
        None
    };
    let cloud_reason = if configured_project_id().is_none() {
        Some("cloud_project_missing")
    } else if !google_adc_configured() {
        Some("cloud_adc_missing")
    } else {
        None
    };
    json!({
        "piper": { "available": piper_reason.is_none(), "reason": piper_reason },
        "kitten": { "available": false, "reason": "native_backend_unavailable" },
        "cloud_wav": { "available": cloud_reason.is_none(), "reason": cloud_reason },
    })
}

pub fn factory<A>(
    data_dir: PathBuf,
    settings: SettingsHandle<A>,
) -> Arc<VoiceTtsEngineFactoryWithExitObserver>
where
    A: SettingsAuthorizer + 'static,
{
    Arc::new(move |output_spec: AudioSpec, exit_observer: VoiceProcessExitObserver| {
        let piper = match (
            crate::device::piper_executable(&data_dir),
            crate::device::default_piper_model(&data_dir),
        ) {
            (Ok(piper_path), Ok(default_model)) => {
                let temp_dir = std::env::temp_dir().join("kira_local_voice_native");
                let piper_observer = Arc::clone(&exit_observer);
                Some(Box::new(
                    PiperProcessBackend::defaults(piper_path, default_model, temp_dir)?
                        .with_exit_observer(move |exit_code| piper_observer(exit_code)),
                ) as Box<dyn WavSynthesisBackend>)
            }
            _ => None,
        };
        let cloud_available = configured_project_id().is_some() && google_adc_configured();
        if piper.is_none() && !cloud_available {
            return Err(AudioError::InvalidConfiguration(
                "no TTS synthesis backend is configured",
            ));
        }

        let default_model = settings.get("gemini_tts_model", None)
            .ok().and_then(|value| value.as_str().map(str::trim).map(str::to_owned))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_CLOUD_MODEL.to_owned());
        let default_model = if default_model == "gemini-2.5-flash-preview-tts" {
            DEFAULT_CLOUD_MODEL.to_owned()
        } else {
            default_model
        };
        let default_voice = settings.get("gemini_voice", None)
            .ok().and_then(|value| value.as_str().map(str::trim).map(str::to_owned))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_CLOUD_VOICE.to_owned());
        let cloud = cloud_available.then(|| {
            Box::new(GoogleCloudGeminiTtsBackend::new(default_model, default_voice))
                as Box<dyn WavSynthesisBackend>
        });
        let router = RoutedWavTtsEngine::new(output_spec, piper, None, cloud)?;
        Ok(Box::new(router) as Box<dyn TtsEngine>)
    })
}

#[cfg(test)]
mod tests {
    use super::{availability, linear16_as_wav, resolve_model, resolve_voice, GEMINI_TTS_MODELS};

    #[test]
    fn availability_marks_kitten_unavailable_and_missing_piper_files() {
        let dir = tempfile::tempdir().unwrap();
        let report = availability(dir.path());
        assert_eq!(report["kitten"]["available"], false);
        assert_eq!(report["kitten"]["reason"], "native_backend_unavailable");
        assert_eq!(report["piper"]["available"], false);
        assert!(report["piper"]["reason"].is_string());
        assert!(report["cloud_wav"]["available"].is_boolean());
        assert!(report["cloud_wav"]["reason"].is_null() || report["cloud_wav"]["reason"].is_string());
    }

    #[test]
    fn legacy_preview_model_resolves_to_supported_ga_cloud_tts() {
        assert_eq!(
            resolve_model(Some("gemini-2.5-flash-preview-tts"), "gemini-2.5-flash-tts").unwrap(),
            "gemini-2.5-flash-tts"
        );
        assert!(GEMINI_TTS_MODELS.contains(&"gemini-2.5-flash-tts"));
    }

    #[test]
    fn unknown_model_is_not_silently_substituted() {
        assert!(resolve_model(Some("not-a-tts-model"), "gemini-2.5-flash-tts").is_err());
    }

    #[test]
    fn invalid_old_voice_id_uses_the_configured_gemini_voice() {
        assert_eq!(resolve_voice(Some("mana"), "Zephyr"), "Zephyr");
    }

    #[test]
    fn wraps_raw_pcm_in_a_valid_wav_header() {
        let wav = linear16_as_wav(vec![0x34, 0x12, 0x78, 0x56]).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[24..28], &24_000u32.to_le_bytes());
        assert_eq!(&wav[40..44], &4u32.to_le_bytes());
        assert_eq!(&wav[44..], &[0x34, 0x12, 0x78, 0x56]);
    }
}

#[cfg(test)]
mod gcloud_env_tests {
    use super::*;

    #[test]
    fn gcloud_child_environment_never_forwards_secrets() {
        let env = gcloud_child_environment(|name| {
            Some(std::ffi::OsString::from(format!("value-for-{name}")))
        });
        assert!(!env.is_empty());
        let secretish = ["KEY", "TOKEN", "SECRET", "PASSWORD", "CREDENTIAL"];
        assert!(env.iter().all(|(name, _)| {
            // Path-only ADC locator is explicitly allowed; it never carries a secret value.
            *name == "GOOGLE_APPLICATION_CREDENTIALS"
                || !secretish.iter().any(|s| name.to_ascii_uppercase().contains(s))
        }));
        let only_secrets = gcloud_child_environment(|name| {
            (name == "KIRA_GCP_ACCESS_TOKEN" || name == "GEMINI_API_KEY").then(|| "x".into())
        });
        assert!(only_secrets.is_empty());
    }
}
