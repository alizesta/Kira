use serde::{Deserialize, Serialize};
use sherpa_onnx::{
    OfflineNemoEncDecCtcModelConfig, OfflineRecognizer, OfflineRecognizerConfig,
};
use std::{
    error::Error,
    fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    time::Instant,
};

const SAMPLE_RATE: u32 = 16_000;
const MAX_AUDIO_SECONDS: usize = 30;
const MAX_SAMPLES: usize = SAMPLE_RATE as usize * MAX_AUDIO_SECONDS;

type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Request {
    Transcribe {
        job_id: u64,
        turn_epoch: u64,
        sample_rate: u32,
        samples: Vec<f32>,
    },
    Shutdown,
}

#[derive(Debug, Serialize)]
struct Response {
    kind: &'static str,
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    job_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    turn_epoch: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    inference_ms: Option<f64>,
}

impl Response {
    fn ready(load_ms: f64) -> Self {
        Self {
            kind: "ready",
            ok: true,
            job_id: None,
            turn_epoch: None,
            text: None,
            error_code: None,
            error: None,
            inference_ms: Some(load_ms),
        }
    }

    fn failure(job_id: Option<u64>, turn_epoch: Option<u64>, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind: "result",
            ok: false,
            job_id,
            turn_epoch,
            text: None,
            error_code: Some(code),
            error: Some(message.into()),
            inference_ms: None,
        }
    }

    fn success(job_id: u64, turn_epoch: u64, text: String, elapsed_ms: f64) -> Self {
        Self {
            kind: "result",
            ok: true,
            job_id: Some(job_id),
            turn_epoch: Some(turn_epoch),
            text: Some(text),
            error_code: None,
            error: None,
            inference_ms: Some(elapsed_ms),
        }
    }
}

struct Paths {
    model: PathBuf,
    tokens: PathBuf,
    threads: i32,
}

fn parse_arguments() -> AppResult<Paths> {
    let mut args = std::env::args_os().skip(1);
    let mut model = None;
    let mut tokens = None;
    let mut threads = 4i32;

    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--model" => model = args.next().map(PathBuf::from),
            "--tokens" => tokens = args.next().map(PathBuf::from),
            "--threads" => {
                let value = args.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Missing value for --threads")
                })?;
                let parsed = value.to_string_lossy().parse::<i32>().map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--threads must be an integer")
                })?;
                if !(1..=8).contains(&parsed) {
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, "--threads must be between 1 and 8").into());
                }
                threads = parsed;
            }
            unknown => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Unknown worker argument: {unknown}"),
                ).into());
            }
        }
    }

    Ok(Paths {
        model: model.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing --model path"))?,
        tokens: tokens.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Missing --tokens path"))?,
        threads,
    })
}

fn validate_paths(paths: &Paths) -> AppResult<()> {
    for (label, path) in [("model", &paths.model), ("tokens", &paths.tokens)] {
        let metadata = fs::metadata(path).map_err(|error| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("Shenava {label} file is unavailable at {}: {error}", path.display()),
            )
        })?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Shenava {label} path is not a non-empty file: {}", path.display()),
            ).into());
        }
    }
    Ok(())
}

fn create_recognizer(paths: &Paths) -> AppResult<OfflineRecognizer> {
    validate_paths(paths)?;
    let mut config = OfflineRecognizerConfig::default();
    config.feat_config.sample_rate = SAMPLE_RATE as i32;
    config.feat_config.feature_dim = 80;
    config.model_config.nemo_ctc = OfflineNemoEncDecCtcModelConfig {
        model: Some(paths.model.to_string_lossy().into_owned()),
    };
    config.model_config.tokens = Some(paths.tokens.to_string_lossy().into_owned());
    config.model_config.provider = Some("cpu".to_owned());
    config.model_config.num_threads = paths.threads;
    config.model_config.debug = false;

    OfflineRecognizer::create(&config).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "Sherpa-ONNX could not create the Shenava Nemo CTC recognizer").into()
    })
}

fn decode(
    recognizer: &OfflineRecognizer,
    job_id: u64,
    turn_epoch: u64,
    sample_rate: u32,
    mut samples: Vec<f32>,
) -> Response {
    if sample_rate != SAMPLE_RATE {
        return Response::failure(Some(job_id), Some(turn_epoch), "invalid_sample_rate",
            format!("Shenava expects {SAMPLE_RATE} Hz, received {sample_rate} Hz"));
    }
    if samples.is_empty() || samples.len() > MAX_SAMPLES {
        return Response::failure(Some(job_id), Some(turn_epoch), "invalid_audio_length",
            format!("Audio length must be between 1 and {MAX_SAMPLES} samples"));
    }
    for sample in &mut samples {
        if !sample.is_finite() {
            return Response::failure(Some(job_id), Some(turn_epoch), "invalid_audio",
                "Audio contains a non-finite sample");
        }
        *sample = sample.clamp(-1.0, 1.0);
    }

    let start = Instant::now();
    let stream = recognizer.create_stream();
    stream.accept_waveform(SAMPLE_RATE as i32, &samples);
    recognizer.decode(&stream);
    match stream.get_result() {
        Some(result) => Response::success(job_id, turn_epoch, result.text.trim().to_owned(),
            start.elapsed().as_secs_f64() * 1_000.0),
        None => Response::failure(Some(job_id), Some(turn_epoch), "inference_failed",
            "Sherpa-ONNX returned no recognition result"),
    }
}

fn write_json_line(output: &mut impl Write, response: &Response) -> AppResult<()> {
    serde_json::to_writer(&mut *output, response)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}

fn run() -> AppResult<()> {
    let paths = parse_arguments()?;
    let load_start = Instant::now();
    let recognizer = create_recognizer(&paths)?;
    let load_ms = load_start.elapsed().as_secs_f64() * 1_000.0;

    let stdout = io::stdout();
    let mut output = stdout.lock();
    write_json_line(&mut output, &Response::ready(load_ms))?;

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        match serde_json::from_str::<Request>(&line) {
            Ok(Request::Shutdown) => break,
            Ok(Request::Transcribe { job_id, turn_epoch, sample_rate, samples }) => {
                let response = decode(&recognizer, job_id, turn_epoch, sample_rate, samples);
                write_json_line(&mut output, &response)?;
            }
            Err(error) => {
                let response = Response::failure(None, None, "invalid_request", error.to_string());
                write_json_line(&mut output, &response)?;
            }
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        let stdout = io::stdout();
        let mut output = stdout.lock();
        let _ = write_json_line(&mut output, &Response::failure(None, None, "worker_start_failed", error.to_string()));
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_protocol_accepts_transcribe_and_shutdown() {
        let request = r#"{"op":"transcribe","job_id":7,"turn_epoch":2,"sample_rate":16000,"samples":[0.0,0.2]}"#;
        assert!(matches!(serde_json::from_str::<Request>(request), Ok(Request::Transcribe { job_id: 7, turn_epoch: 2, sample_rate: 16_000, .. })));
        assert!(matches!(serde_json::from_str::<Request>(r#"{"op":"shutdown"}"#), Ok(Request::Shutdown)));
    }

    #[test]
    fn thread_count_is_bounded() {
        for value in ["0", "9", "-1", "invalid"] {
            let args = ["host", "--model", "model.onnx", "--tokens", "tokens.txt", "--threads", value];
            let parsed = parse_test_arguments(args.into_iter().map(OsString::from).collect());
            assert!(parsed.is_err());
        }
    }

    fn parse_test_arguments(args: Vec<std::ffi::OsString>) -> AppResult<Paths> {
        let mut model = None;
        let mut tokens = None;
        let mut threads = 4;
        let mut iter = args.into_iter().skip(1);
        while let Some(arg) = iter.next() {
            match arg.to_string_lossy().as_ref() {
                "--model" => model = iter.next().map(PathBuf::from),
                "--tokens" => tokens = iter.next().map(PathBuf::from),
                "--threads" => {
                    let parsed = iter.next().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing threads"))?
                        .to_string_lossy().parse::<i32>()?;
                    if !(1..=8).contains(&parsed) { return Err(io::Error::new(io::ErrorKind::InvalidInput, "thread limit").into()); }
                    threads = parsed;
                }
                _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "unknown argument").into()),
            }
        }
        Ok(Paths {
            model: model.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "model"))?,
            tokens: tokens.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "tokens"))?,
            threads,
        })
    }

    use std::ffi::OsString;
}
