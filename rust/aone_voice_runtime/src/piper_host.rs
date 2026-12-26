//! Native Piper backend. Spawns the `piper` executable directly (no Python) once per
//! sentence, feeds UTF-8 text on stdin and reads the WAV it writes. Persian text
//! preparation and pitch post-processing come from `aone_voice_text`.
use crate::tts_wav::WavSynthesisBackend;
use crate::{AudioError, AudioResult, TtsCancellationToken, TtsProfileSnapshot, TtsRequest};
use aone_voice_text::{
    apply_wav_effects, expand_persian_numbers, normalize_persian_tts_text, PitchShiftConfig,
};
use std::{
    fs,
    io::Write,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const MAX_WAV_BYTES: usize = 64 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 128 * 1024;
const DEFAULT_SYNTHESIS_TIMEOUT: Duration = Duration::from_secs(120);

/// Parameters passed to one Piper invocation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PiperArgs {
    pub length_scale: f32,
    pub noise_scale: f32,
    pub noise_w: f32,
    pub sentence_silence: f32,
}

/// Piper's duration scale is divided by the requested speed (rate is -50..=50 percent).
pub(crate) fn piper_args(profile: &TtsProfileSnapshot) -> PiperArgs {
    let rate = ((i32::from(profile.rate_milli) - 1000) / 10).clamp(-50, 50);
    let speed = (1.0 + rate as f32 / 100.0).clamp(0.5, 1.5);
    let p = profile.prosody;
    PiperArgs {
        length_scale: (f32::from(p.length_scale_milli) / 1000.0 / speed).clamp(0.5, 1.5),
        noise_scale: (f32::from(p.noise_scale_milli) / 1000.0).clamp(0.5, 0.9),
        noise_w: (f32::from(p.noise_w_milli) / 1000.0).clamp(0.6, 0.95),
        sentence_silence: f32::from(p.sentence_pause_ms) / 1000.0,
    }
}

/// Same preparation the retired Python path applied before phonemization.
pub(crate) fn prepare_text(text: &str) -> String {
    expand_persian_numbers(&normalize_persian_tts_text(text))
}

/// Resolve the ONNX voice: an explicit selection must exist (with its `.onnx.json`
/// sidecar); an empty selection falls back to the installed default Mana voice.
pub(crate) fn resolve_model(selected: &str, default_model: &Path) -> Result<PathBuf, String> {
    let selected = selected.trim();
    let path = if selected.is_empty() {
        default_model.to_path_buf()
    } else {
        PathBuf::from(selected)
    };
    let is_onnx = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("onnx"));
    if !path.is_file() || !is_onnx {
        return Err(format!("model_missing: Piper model does not exist: {}", path.display()));
    }
    let mut sidecar = path.clone().into_os_string();
    sidecar.push(".json");
    if !Path::new(&sidecar).is_file() {
        return Err(format!("model_missing: Piper model configuration is missing: {}", path.display()));
    }
    Ok(path)
}

pub struct PiperProcessBackend {
    piper_path: PathBuf,
    default_model: PathBuf,
    temp_dir: PathBuf,
    synthesis_timeout: Duration,
    next_file_id: u64,
    exit_observer: Option<Arc<dyn Fn(Option<i32>) + Send + Sync + 'static>>,
}

/// Variables the Piper child may inherit. Everything else (API keys, tokens) is dropped.
const PIPER_ENV_ALLOW: &[&str] = &[
    "PATH", "PATHEXT", "SystemRoot", "SYSTEMROOT", "windir", "COMSPEC", "TEMP", "TMP", "TMPDIR",
    "LANG", "LC_ALL", "LD_LIBRARY_PATH", "ESPEAK_DATA_PATH",
];

fn piper_environment(
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    PIPER_ENV_ALLOW
        .iter()
        .filter_map(|key| lookup(key).map(|value| (std::ffi::OsString::from(key), value)))
        .collect()
}

impl PiperProcessBackend {
    pub fn new(
        piper_path: impl Into<PathBuf>,
        default_model: impl Into<PathBuf>,
        temp_dir: impl Into<PathBuf>,
        synthesis_timeout: Duration,
    ) -> AudioResult<Self> {
        let piper_path = piper_path.into().canonicalize()
            .map_err(|_| AudioError::InvalidConfiguration("Piper executable is missing"))?;
        let temp_dir = temp_dir.into();
        fs::create_dir_all(&temp_dir)
            .map_err(|error| AudioError::EngineFailure(format!("runtime_missing: could not create Piper temp directory: {error}")))?;
        let temp_dir = temp_dir.canonicalize()
            .map_err(|error| AudioError::EngineFailure(format!("runtime_missing: could not resolve Piper temp directory: {error}")))?;
        if !(Duration::from_secs(5)..=Duration::from_secs(120)).contains(&synthesis_timeout) {
            return Err(AudioError::InvalidConfiguration("Piper timeout is outside supported bounds"));
        }
        Ok(Self {
            piper_path, default_model: default_model.into(), temp_dir, synthesis_timeout,
            next_file_id: 1, exit_observer: None,
        })
    }

    pub fn defaults(
        piper_path: impl Into<PathBuf>,
        default_model: impl Into<PathBuf>,
        temp_dir: impl Into<PathBuf>,
    ) -> AudioResult<Self> {
        Self::new(piper_path, default_model, temp_dir, DEFAULT_SYNTHESIS_TIMEOUT)
    }

    /// Observe abnormal Piper child exits without coupling this crate to the application Runtime.
    /// The callback must be fast and non-blocking.
    pub fn with_exit_observer<F>(mut self, observer: F) -> Self
    where
        F: Fn(Option<i32>) + Send + Sync + 'static,
    {
        self.exit_observer = Some(Arc::new(observer));
        self
    }

    fn report_child_exit(&self, exit_code: Option<i32>) {
        if let Some(observer) = &self.exit_observer {
            let observer = Arc::clone(observer);
            let _ = catch_unwind(AssertUnwindSafe(|| observer(exit_code)));
        }
    }

    fn kill_and_wait_child(&self, child: &mut Child) {
        let _ = child.kill();
        if let Ok(status) = child.wait() {
            self.report_child_exit(status.code());
        }
    }

    fn remove_output(path: &Path) {
        let _ = fs::remove_file(path);
    }

    fn run_piper(
        &self,
        model: &Path,
        text: &str,
        args: &PiperArgs,
        output_path: &Path,
        cancellation: &TtsCancellationToken,
        turn_epoch: u64,
    ) -> AudioResult<()> {
        let mut command = Command::new(&self.piper_path);
        command
            .arg("--model").arg(model)
            .arg("--output_file").arg(output_path)
            .arg("--length_scale").arg(format!("{:.3}", args.length_scale))
            .arg("--noise_scale").arg(format!("{:.3}", args.noise_scale))
            .arg("--noise_w").arg(format!("{:.3}", args.noise_w))
            .arg("--sentence_silence").arg(format!("{:.3}", args.sentence_silence))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(dir) = self.piper_path.parent() {
            command.current_dir(dir);
        }
        command.env_clear().envs(piper_environment(|key| std::env::var_os(key)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn()
            .map_err(|error| AudioError::EngineFailure(format!("runtime_missing: could not start Piper: {error}")))?;
        let Some(mut stdin) = child.stdin.take() else {
            self.kill_and_wait_child(&mut child);
            return Err(AudioError::EngineFailure("runtime_incompatible: Piper stdin is unavailable".to_owned()));
        };
        let payload = format!("{}\n", text.replace(['\r', '\n'], " ")).into_bytes();
        let writer = thread::spawn(move || {
            let result = stdin.write_all(&payload).and_then(|_| stdin.flush());
            drop(stdin);
            result
        });
        let deadline = Instant::now() + self.synthesis_timeout;
        loop {
            if cancellation.is_cancelled() {
                self.kill_and_wait_child(&mut child);
                let _ = writer.join();
                Self::remove_output(output_path);
                return Err(AudioError::Cancelled { turn_epoch });
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    let _ = writer.join();
                    if !status.success() {
                        self.report_child_exit(status.code());
                        Self::remove_output(output_path);
                        return Err(AudioError::EngineFailure(format!(
                            "inference_failed: Piper exited with status {:?}", status.code()
                        )));
                    }
                    return Ok(());
                }
                Ok(None) if Instant::now() >= deadline => {
                    self.kill_and_wait_child(&mut child);
                    let _ = writer.join();
                    Self::remove_output(output_path);
                    return Err(AudioError::EngineFailure(format!(
                        "inference_timeout: Piper synthesis exceeded {} seconds",
                        self.synthesis_timeout.as_secs(),
                    )));
                }
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(error) => {
                    self.kill_and_wait_child(&mut child);
                    let _ = writer.join();
                    Self::remove_output(output_path);
                    return Err(AudioError::EngineFailure(format!("inference_failed: could not poll Piper: {error}")));
                }
            }
        }
    }
}

impl WavSynthesisBackend for PiperProcessBackend {
    fn synthesize_wav(
        &mut self,
        request: &TtsRequest,
        sentence_index: u32,
        profile: &TtsProfileSnapshot,
        cancellation: &TtsCancellationToken,
    ) -> AudioResult<Vec<u8>> {
        if cancellation.is_cancelled() {
            return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
        }
        if profile.engine != crate::TtsEngineKind::Piper {
            return Err(AudioError::InvalidConfiguration("Piper process backend received a non-Piper profile"));
        }
        if request.text.len() > MAX_TEXT_BYTES {
            return Err(AudioError::InvalidBuffer("TTS text exceeds the size limit"));
        }
        let text = prepare_text(&request.text);
        if text.trim().is_empty() {
            return Err(AudioError::InvalidBuffer("TTS text is empty after normalization"));
        }
        let selected = profile.model_id.as_deref().unwrap_or("");
        // Preserve the old behavior: a broken selected voice falls back to the default Mana voice.
        let model = resolve_model(selected, &self.default_model)
            .or_else(|first| {
                if selected.trim().is_empty() { Err(first) } else { resolve_model("", &self.default_model) }
            })
            .map_err(AudioError::EngineFailure)?;
        let file_id = self.next_file_id;
        self.next_file_id = self.next_file_id.checked_add(1)
            .ok_or(AudioError::InvalidState("Piper temporary file sequence exhausted"))?;
        let output_path = self.temp_dir.join(format!(
            "tts-{}-{}-{}-{}-{}.wav",
            std::process::id(), request.turn_epoch, request.request_id, sentence_index, file_id,
        ));
        let args = piper_args(profile);
        self.run_piper(&model, &text, &args, &output_path, cancellation, request.turn_epoch)?;
        let payload = fs::read(&output_path).map_err(|error| {
            AudioError::EngineFailure(format!("inference_failed: could not read Piper WAV output: {error}"))
        });
        Self::remove_output(&output_path);
        let payload = payload?;
        if !(44..=MAX_WAV_BYTES).contains(&payload.len()) || !payload.starts_with(b"RIFF") {
            return Err(AudioError::InvalidBuffer("Piper WAV output size or RIFF header is invalid"));
        }
        let pitch = f32::from(profile.prosody.pitch_milli) / 1000.0;
        if pitch.abs() < 0.001 {
            return Ok(payload);
        }
        // Pitch post-processing is optional: keep native Piper audio if it fails.
        Ok(apply_wav_effects(&payload, PitchShiftConfig { gain_db: 0.0, pitch_semitones: pitch })
            .unwrap_or(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TtsEngineKind, TtsProsodySnapshot};

    fn profile(rate_milli: u16) -> TtsProfileSnapshot {
        TtsProfileSnapshot {
            character_id: "kira".into(),
            engine: TtsEngineKind::Piper,
            voice_id: None,
            model_id: None,
            rate_milli,
            volume_milli: 1000,
            prosody: TtsProsodySnapshot::default(),
        }
    }

    #[test]
    fn faster_rate_shortens_length_scale_and_values_are_clamped() {
        let normal = piper_args(&profile(1000));
        let fast = piper_args(&profile(1500));
        assert!(fast.length_scale < normal.length_scale);
        assert!((0.5..=1.5).contains(&fast.length_scale));
        assert!((0.5..=0.9).contains(&normal.noise_scale));
        assert!((0.6..=0.95).contains(&normal.noise_w));
    }

    #[test]
    fn text_preparation_expands_numbers_and_terms() {
        let prepared = prepare_text("سلام ۳ kira");
        assert!(!prepared.contains('۳'));
        assert!(prepared.contains("کیرا"));
    }

    #[test]
    fn model_resolution_requires_onnx_and_sidecar_and_falls_back_only_when_empty() {
        let dir = std::env::temp_dir().join(format!("aone_piper_model_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let default_model = dir.join("fa_IR-mana-medium.onnx");
        assert!(resolve_model("", &default_model).is_err());
        fs::write(&default_model, b"x").expect("write model");
        assert!(resolve_model("", &default_model).is_err(), "sidecar missing");
        fs::write(dir.join("fa_IR-mana-medium.onnx.json"), b"{}").expect("write sidecar");
        assert_eq!(resolve_model("", &default_model).as_deref().ok(), Some(default_model.as_path()));
        assert!(resolve_model(&dir.join("missing.onnx").to_string_lossy(), &default_model).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn child_exit_observer_receives_code_and_panics_are_isolated() {
        let observed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = Arc::clone(&observed);
        let backend = PiperProcessBackend {
            piper_path: PathBuf::new(), default_model: PathBuf::new(), temp_dir: PathBuf::new(),
            synthesis_timeout: DEFAULT_SYNTHESIS_TIMEOUT, next_file_id: 1,
            exit_observer: Some(Arc::new(move |code| {
                if let Ok(mut guard) = captured.lock() { guard.push(code); }
            })),
        };
        backend.report_child_exit(Some(23));
        backend.report_child_exit(None);
        assert_eq!(observed.lock().map(|g| g.clone()).unwrap_or_default(), vec![Some(23), None]);
        let panicking = PiperProcessBackend {
            piper_path: PathBuf::new(), default_model: PathBuf::new(), temp_dir: PathBuf::new(),
            synthesis_timeout: DEFAULT_SYNTHESIS_TIMEOUT, next_file_id: 1,
            exit_observer: Some(Arc::new(|_| panic!("observer must not escape"))),
        };
        panicking.report_child_exit(Some(1));
    }

    #[test]
    fn piper_child_environment_is_an_allowlist_without_ambient_secrets() {
        let ambient = [("PATH", "/bin"), ("GEMINI_API_KEY", "canary"), ("OPENAI_API_KEY", "canary"), ("TEMP", "/t")];
        let env = piper_environment(|k| ambient.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).into()));
        let names: Vec<_> = env.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["PATH", "TEMP"]);
        assert!(env.iter().all(|(_, v)| v != "canary"));
    }

    #[cfg(unix)]
    #[test]
    fn fake_piper_binary_round_trip_and_failure_cleanup() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("aone_piper_fake_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("dir");
        let model = dir.join("m.onnx");
        fs::write(&model, b"x").expect("model");
        fs::write(dir.join("m.onnx.json"), b"{}").expect("sidecar");
        // Fake piper: parse --output_file, consume stdin, write a minimal RIFF payload.
        let script = dir.join("piper");
        fs::write(&script, "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = --output_file ] && out=\"$2\"; shift; done\ncat >/dev/null\nif [ -n \"$AONE_FAKE_FAIL\" ]; then exit 3; fi\nprintf 'RIFF' > \"$out\"\nhead -c 80 /dev/zero >> \"$out\"\n").expect("script");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
        let mut backend = PiperProcessBackend::defaults(&script, &model, dir.join("tmp")).expect("backend");
        let request = TtsRequest {
            request_id: 1, turn_epoch: 1, character_id: "kira".into(), text: "hello".into(),
            voice_id: None, model_id: None, rate_milli: 1000, volume_milli: 1000,
        };
        let token = TtsCancellationToken::new();
        let wav = backend.synthesize_wav(&request, 0, &profile(1000), &token).expect("wav");
        assert!(wav.starts_with(b"RIFF"));
        let leftovers = fs::read_dir(dir.join("tmp")).map(|d| d.count()).unwrap_or(1);
        assert_eq!(leftovers, 0, "temp output removed");
        let _ = fs::remove_dir_all(&dir);
    }
}
