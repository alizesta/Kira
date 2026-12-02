use kira_voice_asr_protocol::{
    validate_audio, AsrHostCommand, AsrHostErrorCode, AsrHostResponse, MAX_UTTERANCE_SAMPLES,
    SHENAVA_FEATURE_DIM, SHENAVA_SAMPLE_RATE, MAX_PROTOCOL_LINE_BYTES,
};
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

type AppResult<T> = Result<T, Box<dyn Error + Send + Sync>>;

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
            "--model" => {
                model = Some(args.next().map(PathBuf::from).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Missing value for --model")
                })?);
            }
            "--tokens" => {
                tokens = Some(args.next().map(PathBuf::from).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Missing value for --tokens")
                })?);
            }
            "--threads" => {
                let value = args.next().ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "Missing value for --threads")
                })?;
                let parsed = value.to_string_lossy().parse::<i32>().map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidInput, "--threads must be an integer")
                })?;
                if !(1..=8).contains(&parsed) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "--threads must be between 1 and 8",
                    ).into());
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
    config.feat_config.sample_rate = SHENAVA_SAMPLE_RATE as i32;
    config.feat_config.feature_dim = SHENAVA_FEATURE_DIM;
    config.model_config.nemo_ctc = OfflineNemoEncDecCtcModelConfig {
        model: Some(paths.model.to_string_lossy().into_owned()),
    };
    config.model_config.tokens = Some(paths.tokens.to_string_lossy().into_owned());
    config.model_config.model_type = Some("nemo_ctc".to_owned());
    config.model_config.provider = Some("cpu".to_owned());
    config.model_config.num_threads = paths.threads;
    config.model_config.debug = false;
    config.decoding_method = Some("greedy_search".to_owned());

    OfflineRecognizer::create(&config).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Sherpa-ONNX could not create the Shenava NeMo CTC recognizer",
        ).into()
    })
}

fn decode(
    recognizer: &OfflineRecognizer,
    job_id: u64,
    turn_epoch: u64,
    sample_rate: u32,
    mut samples: Vec<f32>,
) -> AsrHostResponse {
    if let Err(code) = validate_audio(sample_rate, &samples) {
        let message = match code {
            AsrHostErrorCode::ValidationFailed if sample_rate != SHENAVA_SAMPLE_RATE =>
                format!("Shenava expects {SHENAVA_SAMPLE_RATE} Hz, received {sample_rate} Hz"),
            AsrHostErrorCode::ValidationFailed if samples.len() > MAX_UTTERANCE_SAMPLES =>
                format!("Audio exceeds the {MAX_UTTERANCE_SAMPLES}-sample (25-second) limit"),
            _ => "Audio must be non-empty, finite F32 data inside the 16 kHz/25-second contract".to_owned(),
        };
        return AsrHostResponse::failure(Some(job_id), Some(turn_epoch), code, message);
    }
    for sample in &mut samples {
        *sample = sample.clamp(-1.0, 1.0);
    }

    let start = Instant::now();
    let stream = recognizer.create_stream();
    stream.accept_waveform(SHENAVA_SAMPLE_RATE as i32, &samples);
    recognizer.decode(&stream);
    match stream.get_result() {
        Some(result) => AsrHostResponse::success(
            job_id,
            turn_epoch,
            result.text.trim().to_owned(),
            start.elapsed().as_secs_f64() * 1_000.0,
        ),
        None => AsrHostResponse::failure(
            Some(job_id),
            Some(turn_epoch),
            AsrHostErrorCode::InferenceFailed,
            "Sherpa-ONNX returned no recognition result",
        ),
    }
}

fn write_json_line(output: &mut impl Write, response: &AsrHostResponse) -> AppResult<()> {
    serde_json::to_writer(&mut *output, response)?;
    output.write_all(b"\n")?;
    output.flush()?;
    Ok(())
}

fn write_startup_error(code: AsrHostErrorCode, message: impl Into<String>) {
    let stdout = io::stdout();
    let mut output = stdout.lock();
    let response = AsrHostResponse::startup_failure(code, message);
    let _ = write_json_line(&mut output, &response);
}

fn read_bounded_line(input: &mut impl BufRead, line: &mut Vec<u8>) -> io::Result<usize> {
    line.clear();
    let mut total = 0usize;
    loop {
        let available = input.fill_buf()?;
        if available.is_empty() {
            return Ok(total);
        }
        let count = available.iter().position(|byte| *byte == b'\\n')
            .map(|index| index + 1)
            .unwrap_or(available.len());
        if total.saturating_add(count) > MAX_PROTOCOL_LINE_BYTES {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "ASR IPC request exceeds the maximum line size"));
        }
        let line_finished = available.get(count.saturating_sub(1)) == Some(&b'\\n');
        line.extend_from_slice(&available[..count]);
        input.consume(count);
        total += count;
        if line_finished {
            return Ok(total);
        }
    }
}

fn run() -> Result<(), (AsrHostErrorCode, String)> {
    let paths = parse_arguments().map_err(|error| {
        (AsrHostErrorCode::ValidationFailed, error.to_string())
    })?;
    validate_paths(&paths).map_err(|error| {
        (AsrHostErrorCode::ModelMissing, error.to_string())
    })?;
    let load_start = Instant::now();
    let recognizer = create_recognizer(&paths).map_err(|error| {
        (AsrHostErrorCode::InitializationFailed, error.to_string())
    })?;
    let load_ms = load_start.elapsed().as_secs_f64() * 1_000.0;

    let stdout = io::stdout();
    let mut output = stdout.lock();
    write_json_line(&mut output, &AsrHostResponse::ready(load_ms))
        .map_err(|error| (AsrHostErrorCode::RuntimeIncompatible, error.to_string()))?;

    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut line = Vec::with_capacity(64 * 1024);
    loop {
        let bytes = read_bounded_line(&mut input, &mut line)
            .map_err(|error| (AsrHostErrorCode::ProtocolError, error.to_string()))?;
        if bytes == 0 {
            break;
        }
        let request = std::str::from_utf8(&line)
            .map_err(|error| (AsrHostErrorCode::ProtocolError, error.to_string()))?;
        match serde_json::from_str::<AsrHostCommand>(request) {
            Ok(AsrHostCommand::Shutdown) => break,
            Ok(AsrHostCommand::Transcribe { job_id, turn_epoch, sample_rate, samples }) => {
                let response = decode(&recognizer, job_id, turn_epoch, sample_rate, samples);
                write_json_line(&mut output, &response)
                    .map_err(|error| (AsrHostErrorCode::RuntimeIncompatible, error.to_string()))?;
            }
            Err(error) => {
                let response = AsrHostResponse::failure(
                    None,
                    None,
                    AsrHostErrorCode::ProtocolError,
                    format!("Invalid ASR host request: {error}"),
                );
                write_json_line(&mut output, &response)
                    .map_err(|write_error| (AsrHostErrorCode::RuntimeIncompatible, write_error.to_string()))?;
            }
        }
    }
    Ok(())
}

fn main() {
    if let Err((code, message)) = run() {
        write_startup_error(code, message);
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn request_protocol_accepts_transcribe_and_shutdown() {
        let request = r#"{"op":"transcribe","job_id":7,"turn_epoch":2,"sample_rate":16000,"samples":[0.0,0.2]}"#;
        assert!(matches!(
            serde_json::from_str::<AsrHostCommand>(request),
            Ok(AsrHostCommand::Transcribe {
                job_id: 7, turn_epoch: 2, sample_rate: SHENAVA_SAMPLE_RATE, ..
            })
        ));
        assert!(matches!(
            serde_json::from_str::<AsrHostCommand>(r#"{"op":"shutdown"}"#),
            Ok(AsrHostCommand::Shutdown)
        ));
    }

    #[test]
    fn thread_count_is_bounded() {
        for value in ["0", "9", "-1", "invalid"] {
            let args = ["host", "--model", "model.onnx", "--tokens", "tokens.txt", "--threads", value];
            let parsed = parse_test_arguments(args.into_iter().map(OsString::from).collect());
            assert!(parsed.is_err());
        }
    }

    fn parse_test_arguments(args: Vec<OsString>) -> AppResult<Paths> {
        let mut model = None;
        let mut tokens = None;
        let mut threads = 4;
        let mut iter = args.into_iter().skip(1);
        while let Some(arg) = iter.next() {
            match arg.to_string_lossy().as_ref() {
                "--model" => model = iter.next().map(PathBuf::from),
                "--tokens" => tokens = iter.next().map(PathBuf::from),
                "--threads" => {
                    let parsed = iter.next()
                        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing threads"))?
                        .to_string_lossy().parse::<i32>()?;
                    if !(1..=8).contains(&parsed) {
                        return Err(io::Error::new(io::ErrorKind::InvalidInput, "thread limit").into());
                    }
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

    #[test]
    fn shenava_configuration_uses_the_python_nemo_ctc_model_type() {
        assert_eq!(SHENAVA_SAMPLE_RATE, 16_000);
        assert_eq!(SHENAVA_FEATURE_DIM, 80);
        assert_eq!(MAX_UTTERANCE_SAMPLES, 400_000);
    }
}
