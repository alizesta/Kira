//! Process-isolated Piper backend. Piper/eSpeak-NG stay in a Python host
//! until the licensing and native packaging gates from Task 0B are accepted.
use crate::{
    AudioError, AudioResult, TtsCancellationToken, TtsProfileSnapshot, TtsRequest,
};
use crate::tts_wav::WavSynthesisBackend;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, BufRead, Write},
    panic::{catch_unwind, AssertUnwindSafe},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{mpsc::{self, Receiver, RecvTimeoutError}, Arc},
    thread,
    time::{Duration, Instant},
};

const MAX_PROTOCOL_LINE_BYTES: usize = 16 * 1024 * 1024;
const MAX_WAV_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_STARTUP_TIMEOUT: Duration = Duration::from_secs(120);
const DEFAULT_SYNTHESIS_TIMEOUT: Duration = Duration::from_secs(120);

struct PiperHost {
    child: Child,
    stdin: ChildStdin,
    responses: Receiver<Result<String, String>>,
}

pub struct PiperProcessBackend {
    python_path: PathBuf,
    project_root: PathBuf,
    temp_dir: PathBuf,
    startup_timeout: Duration,
    synthesis_timeout: Duration,
    next_file_id: u64,
    host: Option<PiperHost>,
    exit_observer: Option<Arc<dyn Fn(Option<i32>) + Send + Sync + 'static>>,
}

impl PiperProcessBackend {
    pub fn new(
        python_path: impl Into<PathBuf>,
        project_root: impl Into<PathBuf>,
        temp_dir: impl Into<PathBuf>,
        startup_timeout: Duration,
        synthesis_timeout: Duration,
    ) -> AudioResult<Self> {
        let python_path = python_path.into().canonicalize()
            .map_err(|_| AudioError::InvalidConfiguration("Piper host Python executable is missing"))?;
        let project_root = project_root.into().canonicalize()
            .map_err(|_| AudioError::InvalidConfiguration("Piper host project root is missing"))?;
        let temp_dir = temp_dir.into();
        fs::create_dir_all(&temp_dir)
            .map_err(|error| AudioError::EngineFailure(format!("runtime_missing: could not create Piper temp directory: {error}")))?;
        let temp_dir = temp_dir.canonicalize()
            .map_err(|error| AudioError::EngineFailure(format!("runtime_missing: could not resolve Piper temp directory: {error}")))?;
        if !(Duration::from_secs(5)..=Duration::from_secs(300)).contains(&startup_timeout)
            || !(Duration::from_secs(5)..=Duration::from_secs(120)).contains(&synthesis_timeout)
        {
            return Err(AudioError::InvalidConfiguration("Piper host timeouts are outside supported bounds"));
        }
        Ok(Self {
            python_path, project_root, temp_dir, startup_timeout, synthesis_timeout,
            next_file_id: 1, host: None, exit_observer: None,
        })
    }

    pub fn defaults(
        python_path: impl Into<PathBuf>,
        project_root: impl Into<PathBuf>,
        temp_dir: impl Into<PathBuf>,
    ) -> AudioResult<Self> {
        Self::new(
            python_path, project_root, temp_dir,
            DEFAULT_STARTUP_TIMEOUT, DEFAULT_SYNTHESIS_TIMEOUT,
        )
    }

    /// Observe Piper child exits without coupling this crate to the application Runtime.
    /// The callback runs during child teardown and must be fast and non-blocking.
    pub fn with_exit_observer<F>(mut self, observer: F) -> Self
    where
        F: Fn(Option<i32>) + Send + Sync + 'static,
    {
        self.exit_observer = Some(Arc::new(observer));
        self
    }

    fn ensure_host(&mut self, cancellation: &TtsCancellationToken, turn_epoch: u64) -> AudioResult<()> {
        let previous_exit = match self.host.as_mut() {
            Some(host) => match host.child.try_wait() {
                Ok(Some(status)) => Some(Ok(status.code())),
                Ok(None) => None,
                Err(_) => Some(Err(())),
            },
            None => None,
        };
        match previous_exit {
            Some(Ok(exit_code)) => {
                self.host.take();
                self.report_child_exit(exit_code);
            }
            Some(Err(())) => self.terminate_host(),
            None => {}
        }
        if self.host.is_some() {
            return Ok(());
        }

        let mut command = Command::new(&self.python_path);
        command
            .arg("-m")
            .arg("kira.piper_tts_host")
            .arg("--temp-dir")
            .arg(&self.temp_dir)
            .current_dir(&self.project_root)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn()
            .map_err(|error| AudioError::EngineFailure(format!("runtime_missing: could not start Piper host: {error}")))?;
        let Some(stdin) = child.stdin.take() else {
            self.kill_and_wait_child(&mut child);
            return Err(AudioError::EngineFailure("runtime_incompatible: Piper host stdin is unavailable".to_owned()));
        };
        let Some(stdout) = child.stdout.take() else {
            self.kill_and_wait_child(&mut child);
            return Err(AudioError::EngineFailure("runtime_incompatible: Piper host stdout is unavailable".to_owned()));
        };
        let (response_tx, response_rx) = mpsc::channel();
        if let Err(error) = thread::Builder::new()
            .name("Kira-Piper-IPC".to_owned())
            .spawn(move || {
                let mut reader = io::BufReader::new(stdout);
                loop {
                    match read_bounded_line(&mut reader) {
                        Ok(Some(line)) => {
                            if response_tx.send(Ok(line)).is_err() { break; }
                        }
                        Ok(None) => {
                            let _ = response_tx.send(Err("Piper host closed stdout".to_owned()));
                            break;
                        }
                        Err(error) => {
                            let _ = response_tx.send(Err(format!("protocol_error: {error}")));
                            break;
                        }
                    }
                }
            })
        {
            self.kill_and_wait_child(&mut child);
            return Err(AudioError::EngineFailure(format!("runtime_missing: could not start Piper IPC reader: {error}")));
        }
        let mut host = PiperHost { child, stdin, responses: response_rx };
        let startup_deadline = Instant::now() + self.startup_timeout;
        let ready_line = loop {
            if cancellation.is_cancelled() {
                self.kill_and_wait_child(&mut host.child);
                return Err(AudioError::Cancelled { turn_epoch });
            }
            match host.responses.recv_timeout(Duration::from_millis(10)) {
                Ok(Ok(line)) => break line,
                Ok(Err(error)) => {
                    self.kill_and_wait_child(&mut host.child);
                    return Err(AudioError::EngineFailure(format!("runtime_incompatible: {error}")));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.kill_and_wait_child(&mut host.child);
                    return Err(AudioError::EngineFailure("runtime_incompatible: Piper readiness channel disconnected".to_owned()));
                }
                Err(RecvTimeoutError::Timeout) if Instant::now() >= startup_deadline => {
                    self.kill_and_wait_child(&mut host.child);
                    return Err(AudioError::EngineFailure("initialization_failed: Piper readiness timed out".to_owned()));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        let ready: Value = match serde_json::from_str(&ready_line) {
            Ok(value) => value,
            Err(error) => {
                self.kill_and_wait_child(&mut host.child);
                return Err(AudioError::EngineFailure(format!("protocol_error: invalid Piper readiness response: {error}")));
            }
        };
        if ready.get("kind").and_then(Value::as_str) != Some("ready")
            || ready.get("ok").and_then(Value::as_bool) != Some(true)
        {
            let code = ready.get("error_code").and_then(Value::as_str).unwrap_or("initialization_failed");
            let message = ready.get("error").and_then(Value::as_str).unwrap_or("Piper host initialization failed");
            self.kill_and_wait_child(&mut host.child);
            return Err(AudioError::EngineFailure(format!("{code}: {message}")));
        }
        self.host = Some(host);
        Ok(())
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

    fn terminate_host(&mut self) {
        if let Some(mut host) = self.host.take() {
            self.kill_and_wait_child(&mut host.child);
        }
    }

    fn remove_output(path: &PathBuf) {
        let _ = fs::remove_file(path);
        let mut temporary = path.clone();
        temporary.set_extension("wav.tmp");
        let _ = fs::remove_file(temporary);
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
        self.ensure_host(cancellation, request.turn_epoch)?;
        let file_id = self.next_file_id;
        self.next_file_id = self.next_file_id.checked_add(1)
            .ok_or(AudioError::InvalidState("Piper temporary file sequence exhausted"))?;
        let output_path = self.temp_dir.join(format!(
            "tts-{}-{}-{}-{}-{}.wav",
            std::process::id(), request.turn_epoch, request.request_id, sentence_index, file_id,
        ));
        let rate = ((i32::from(profile.rate_milli) - 1000) / 10).clamp(-50, 50);
        let prosody = profile.prosody;
        let command = json!({
            "op": "synthesize",
            "request_id": request.request_id,
            "turn_epoch": request.turn_epoch,
            "sentence_index": sentence_index,
            "character_id": request.character_id,
            "voice_id": profile.voice_id.as_deref().unwrap_or(""),
            "text": request.text,
            "output_path": output_path.to_string_lossy(),
            "model_path": profile.model_id.as_deref().unwrap_or(""),
            "rate": rate,
            "prosody": {
                "pitch_semitones": f32::from(prosody.pitch_milli) / 1000.0,
                "length_scale": f32::from(prosody.length_scale_milli) / 1000.0,
                "noise_scale": f32::from(prosody.noise_scale_milli) / 1000.0,
                "noise_w": f32::from(prosody.noise_w_milli) / 1000.0,
                "pause_comma_ms": prosody.comma_pause_ms,
                "pause_sentence_ms": prosody.sentence_pause_ms,
            }
        });
        let serialized = serde_json::to_string(&command)
            .map_err(|error| AudioError::EngineFailure(format!("Piper request serialization failed: {error}")))?;
        if serialized.len() > MAX_PROTOCOL_LINE_BYTES {
            return Err(AudioError::InvalidBuffer("Piper request exceeds the protocol size limit"));
        }
        let write_result = match self.host.as_mut() {
            Some(host) => writeln!(host.stdin, "{serialized}").and_then(|_| host.stdin.flush()),
            None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "Piper host is unavailable")),
        };
        if let Err(error) = write_result {
            self.terminate_host();
            Self::remove_output(&output_path);
            return Err(AudioError::EngineFailure(format!("runtime_incompatible: could not send Piper request: {error}")));
        }

        let deadline = Instant::now() + self.synthesis_timeout;
        let response_line = loop {
            if cancellation.is_cancelled() {
                self.terminate_host();
                Self::remove_output(&output_path);
                return Err(AudioError::Cancelled { turn_epoch: request.turn_epoch });
            }
            let response = match self.host.as_ref() {
                Some(host) => host.responses.recv_timeout(Duration::from_millis(10)),
                None => {
                    Self::remove_output(&output_path);
                    return Err(AudioError::EngineFailure("runtime_incompatible: Piper host exited during synthesis".to_owned()));
                }
            };
            match response {
                Ok(Ok(line)) => break line,
                Ok(Err(error)) => {
                    self.terminate_host();
                    Self::remove_output(&output_path);
                    return Err(AudioError::EngineFailure(format!("runtime_incompatible: {error}")));
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.terminate_host();
                    Self::remove_output(&output_path);
                    return Err(AudioError::EngineFailure("runtime_incompatible: Piper response channel disconnected".to_owned()));
                }
                Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                    self.terminate_host();
                    Self::remove_output(&output_path);
                    return Err(AudioError::EngineFailure(format!(
                        "inference_timeout: Piper synthesis exceeded {} seconds",
                        self.synthesis_timeout.as_secs(),
                    )));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };

        let response: Value = match serde_json::from_str(&response_line) {
            Ok(value) => value,
            Err(error) => {
                self.terminate_host();
                Self::remove_output(&output_path);
                return Err(AudioError::EngineFailure(format!("protocol_error: invalid Piper response: {error}")));
            }
        };
        if response.get("kind").and_then(Value::as_str) != Some("result")
            || response.get("request_id").and_then(Value::as_u64) != Some(request.request_id)
            || response.get("turn_epoch").and_then(Value::as_u64) != Some(request.turn_epoch)
            || response.get("sentence_index").and_then(Value::as_u64) != Some(u64::from(sentence_index))
        {
            self.terminate_host();
            Self::remove_output(&output_path);
            return Err(AudioError::EngineFailure("protocol_error: Piper response identity mismatch".to_owned()));
        }
        if response.get("ok").and_then(Value::as_bool) != Some(true) {
            let code = response.get("error_code").and_then(Value::as_str).unwrap_or("inference_failed");
            let message = response.get("error").and_then(Value::as_str).unwrap_or("Piper synthesis failed");
            Self::remove_output(&output_path);
            return Err(AudioError::EngineFailure(format!("{code}: {message}")));
        }
        let Some(expected_size) = response.get("size").and_then(Value::as_u64)
            .and_then(|size| usize::try_from(size).ok()) else {
            Self::remove_output(&output_path);
            return Err(AudioError::InvalidBuffer("Piper response is missing a valid output size"));
        };
        if !(44..=MAX_WAV_BYTES).contains(&expected_size) {
            Self::remove_output(&output_path);
            return Err(AudioError::InvalidBuffer("Piper output size is outside the supported bounds"));
        }
        let payload = match fs::read(&output_path) {
            Ok(payload) => payload,
            Err(error) => {
                Self::remove_output(&output_path);
                return Err(AudioError::EngineFailure(format!("inference_failed: could not read Piper WAV output: {error}")));
            }
        };
        Self::remove_output(&output_path);
        let expected_digest = response.get("sha256").and_then(Value::as_str)
            .ok_or(AudioError::InvalidBuffer("Piper response is missing its WAV SHA-256 digest"))?;
        validate_wav_payload(&payload, expected_size, expected_digest)?;
        Ok(payload)
    }
}

impl Drop for PiperProcessBackend {
    fn drop(&mut self) {
        self.terminate_host();
    }
}

fn validate_wav_payload(payload: &[u8], expected_size: usize, expected_digest: &str) -> AudioResult<()> {
    let actual_digest = format!("{:x}", Sha256::digest(payload));
    if !(44..=MAX_WAV_BYTES).contains(&expected_size)
        || payload.len() != expected_size
        || !payload.starts_with(b"RIFF")
        || expected_digest.len() != 64
        || expected_digest != actual_digest
    {
        return Err(AudioError::InvalidBuffer(
            "Piper WAV output size, RIFF header or SHA-256 digest is invalid",
        ));
    }
    Ok(())
}

fn read_bounded_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut bytes = Vec::with_capacity(256);
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if bytes.is_empty() { return Ok(None); }
            break;
        }
        let count = available.iter().position(|byte| *byte == b'\n')
            .map(|index| index + 1)
            .unwrap_or(available.len());
        if bytes.len().saturating_add(count) > MAX_PROTOCOL_LINE_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "Piper response exceeds protocol line limit"));
        }
        let finished = available.get(count.saturating_sub(1)) == Some(&b'\n');
        bytes.extend_from_slice(&available[..count]);
        reader.consume(count);
        if finished { break; }
    }
    if bytes.last() == Some(&b'\n') { bytes.pop(); }
    if bytes.last() == Some(&b'\r') { bytes.pop(); }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn backend_with_observer<F>(observer: F) -> PiperProcessBackend
    where
        F: Fn(Option<i32>) + Send + Sync + 'static,
    {
        PiperProcessBackend {
            python_path: PathBuf::new(),
            project_root: PathBuf::new(),
            temp_dir: PathBuf::new(),
            startup_timeout: DEFAULT_STARTUP_TIMEOUT,
            synthesis_timeout: DEFAULT_SYNTHESIS_TIMEOUT,
            next_file_id: 1,
            host: None,
            exit_observer: Some(Arc::new(observer)),
        }
    }

    #[test]
    fn piper_child_exit_observer_receives_exit_code() {
        let observed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let captured = Arc::clone(&observed);
        let backend = backend_with_observer(move |exit_code| {
            captured.lock().expect("observer lock").push(exit_code);
        });

        backend.report_child_exit(Some(23));
        backend.report_child_exit(None);

        assert_eq!(observed.lock().expect("observed exits").as_slice(), &[Some(23), None]);
    }

    #[test]
    fn piper_child_exit_observer_panics_are_isolated() {
        let backend = backend_with_observer(|_| panic!("observer must not escape"));
        backend.report_child_exit(Some(1));
    }

    #[test]
    fn wav_response_requires_size_riff_and_matching_sha256() {
        let payload = [b"RIFF".as_slice(), &[0u8; 64]].concat();
        let digest = format!("{:x}", Sha256::digest(&payload));
        assert!(validate_wav_payload(&payload, payload.len(), &digest).is_ok());
        assert!(validate_wav_payload(&payload, payload.len() + 1, &digest).is_err());
        assert!(validate_wav_payload(&payload, payload.len(), &"0".repeat(64)).is_err());
        assert!(validate_wav_payload(b"NOT_RIFF", 44, &digest).is_err());
        assert!(validate_wav_payload(&payload, payload.len(), "short").is_err());
    }
}

