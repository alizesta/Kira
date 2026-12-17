//! OPT-064: Offline latency benchmark harness.
//!
//! Uses fake ASR/model/transport/desktop with configurable delays.
//! Produces JSONL records (local timings and IDs only — no transcripts, frames, or element names).
//! Canary test proves no transcript, frame or element text reaches the file.

use kira_chat::fastpath::{LatencyClocks, LatencyRecord, VoiceDiagnosticsSnapshot, latency_record_to_jsonl};
use kira_voice_runtime::DiagnosticRing;
use serde_json::Value;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const DEFAULT_RUNS: usize = 100;

#[derive(Debug, Clone)]
struct BenchConfig {
    runs: usize,
    vad_delay_ms: u64,
    asr_delay_ms: u64,
    transport_delay_ms: u64,
    inference_delay_ms: u64,
    dispatch_delay_ms: u64,
    app_response_delay_ms: u64,
    output_file: PathBuf,
}

impl Default for BenchConfig {
    fn default() -> Self {
        Self {
            runs: DEFAULT_RUNS,
            vad_delay_ms: 50,
            asr_delay_ms: 100,
            transport_delay_ms: 20,
            inference_delay_ms: 150,
            dispatch_delay_ms: 5,
            app_response_delay_ms: 30,
            output_file: PathBuf::from("latency_benchmark.jsonl"),
        }
    }
}

struct FakeVoiceRuntime {
    vad_ring: DiagnosticRing,
    asr_ring: DiagnosticRing,
    first_audio_ring: DiagnosticRing,
    barge_in_ring: DiagnosticRing,
    config: BenchConfig,
}

impl FakeVoiceRuntime {
    fn new(config: &BenchConfig) -> Self {
        Self {
            vad_ring: DiagnosticRing::default(),
            asr_ring: DiagnosticRing::default(),
            first_audio_ring: DiagnosticRing::default(),
            barge_in_ring: DiagnosticRing::default(),
            config: config.clone(),
        }
    }

    fn simulate_vad(&self) {
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(self.config.vad_delay_ms));
        self.vad_ring.record_ns(start.elapsed().as_nanos() as u64);
    }

    fn simulate_asr(&self) {
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(self.config.asr_delay_ms));
        self.asr_ring.record_ns(start.elapsed().as_nanos() as u64);
    }

    fn simulate_first_audio(&self) {
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(self.config.transport_delay_ms));
        self.first_audio_ring.record_ns(start.elapsed().as_nanos() as u64);
    }

    fn simulate_barge_in(&self) {
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(10));
        self.barge_in_ring.record_ns(start.elapsed().as_nanos() as u64);
    }


    fn snapshot(&self) -> VoiceDiagnosticsSnapshot {
        let vad = self.vad_ring.quantiles();
        let asr = self.asr_ring.quantiles();
        let first_audio = self.first_audio_ring.quantiles();
        let barge_in = self.barge_in_ring.quantiles();
        VoiceDiagnosticsSnapshot {
            vad_callback_p50_ns: vad.p50_ns,
            vad_callback_p99_ns: vad.p99_ns,
            asr_processing_p50_ns: asr.p50_ns,
            asr_processing_p99_ns: asr.p99_ns,
            first_audio_latency_p50_ns: first_audio.p50_ns,
            first_audio_latency_p99_ns: first_audio.p99_ns,
            barge_in_latency_p50_ns: barge_in.p50_ns,
            barge_in_latency_p99_ns: barge_in.p99_ns,
        }
    }
}

fn run_benchmark(config: BenchConfig) -> Result<(), String> {
    let file = File::create(&config.output_file)
        .map_err(|e| format!("Cannot create output file: {e}"))?;
    let mut writer = BufWriter::new(file);

    // Use a fixed reference time for all runs
    let ref_time = Instant::now();

    for run in 0..config.runs {
        let speech_end_ms = 0; // Reference point
        let mut clocks = LatencyClocks::new(speech_end_ms);
        let trace_id = format!("bench-{run:04}");

        let voice = FakeVoiceRuntime::new(&config);

        // Simulate VAD
        voice.simulate_vad();
        let now = ref_time.elapsed().as_millis() as u64;
        clocks.mark_turn_endpoint(now);

        // Simulate ASR
        voice.simulate_asr();
        let now = ref_time.elapsed().as_millis() as u64;
        clocks.mark_first_feedback(now);

        // Record first_audio and barge_in for diagnostics
        voice.simulate_first_audio();
        voice.simulate_barge_in();

        // Simulate action dispatch (3 actions typical)
        let action_names = ["scroll", "open_app", "desktop_snapshot"];
        for name in action_names {
            let action_start = ref_time.elapsed().as_millis() as u64;
            let idx = clocks.start_action(name);

            // Transport
            std::thread::sleep(Duration::from_millis(config.transport_delay_ms));
            let now = ref_time.elapsed().as_millis() as u64;
            clocks.mark_action_transport(idx, now, action_start);

            // Inference
            std::thread::sleep(Duration::from_millis(config.inference_delay_ms));
            let now = ref_time.elapsed().as_millis() as u64;
            clocks.mark_action_inference(idx, now, action_start);

            // Dispatch
            std::thread::sleep(Duration::from_millis(config.dispatch_delay_ms));
            let now = ref_time.elapsed().as_millis() as u64;
            clocks.mark_action_dispatch(idx, now, action_start);

            // App response
            std::thread::sleep(Duration::from_millis(config.app_response_delay_ms));
            let now = ref_time.elapsed().as_millis() as u64;
            clocks.mark_action_app_response(idx, now, action_start);

            if clocks.first_action_ack_ms.is_none() {
                clocks.mark_first_action_ack(now);
            }
        }

        // Done
        let now = ref_time.elapsed().as_millis() as u64;
        clocks.mark_done(now);

        // Build record
        let record = LatencyRecord {
            timestamp_ms: speech_end_ms,
            trace_id,
            clocks,
            voice_diagnostics: Some(voice.snapshot()),
        };

        // Write JSONL line
        let line = latency_record_to_jsonl(&record);
        writer.write_all(line.as_bytes())
            .map_err(|e| format!("Write failed: {e}"))?;
    }

    writer.flush().map_err(|e| format!("Flush failed: {e}"))?;
    Ok(())
}

/// Canary test: verify no transcript, frame, or element text reaches the output.
/// Reads the JSONL and asserts forbidden fields are absent.
fn canary_check(output_file: &PathBuf) -> Result<(), String> {
    let content = std::fs::read_to_string(output_file)
        .map_err(|e| format!("Cannot read output for canary: {e}"))?;

    for (line_num, line) in content.lines().enumerate() {
        let value: Value = serde_json::from_str(line)
            .map_err(|e| format!("Line {line_num}: invalid JSON: {e}"))?;

        // Forbidden fields that would leak secrets/content
        let forbidden = [
            "text", "transcript", "frame", "element", "image", "pixels",
            "secret", "token", "api_key", "password", "credential",
        ];

        for forbidden_field in &forbidden {
            if contains_field(&value, forbidden_field) {
                return Err(format!(
                    "CANARY FAIL line {}: forbidden field '{}' found in output",
                    line_num + 1, forbidden_field
                ));
            }
        }
    }
    Ok(())
}

fn contains_field(value: &Value, field: &str) -> bool {
    match value {
        Value::Object(map) => {
            if map.contains_key(field) {
                return true;
            }
            map.values().any(|v| contains_field(v, field))
        }
        Value::Array(arr) => arr.iter().any(|v| contains_field(v, field)),
        _ => false,
    }
}

fn parse_args() -> BenchConfig {
    let mut config = BenchConfig::default();
    let args: Vec<String> = std::env::args().skip(1).collect();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--runs" => {
                i += 1;
                if i < args.len() {
                    config.runs = args[i].parse().unwrap_or(DEFAULT_RUNS);
                }
            }
            "--vad-delay" => {
                i += 1;
                if i < args.len() {
                    config.vad_delay_ms = args[i].parse().unwrap_or(50);
                }
            }
            "--asr-delay" => {
                i += 1;
                if i < args.len() {
                    config.asr_delay_ms = args[i].parse().unwrap_or(100);
                }
            }
            "--transport-delay" => {
                i += 1;
                if i < args.len() {
                    config.transport_delay_ms = args[i].parse().unwrap_or(20);
                }
            }
            "--inference-delay" => {
                i += 1;
                if i < args.len() {
                    config.inference_delay_ms = args[i].parse().unwrap_or(150);
                }
            }
            "--dispatch-delay" => {
                i += 1;
                if i < args.len() {
                    config.dispatch_delay_ms = args[i].parse().unwrap_or(5);
                }
            }
            "--app-delay" => {
                i += 1;
                if i < args.len() {
                    config.app_response_delay_ms = args[i].parse().unwrap_or(30);
                }
            }
            "--output" => {
                i += 1;
                if i < args.len() {
                    config.output_file = PathBuf::from(&args[i]);
                }
            }
            "--help" => {
                print_help();
                std::process::exit(0);
            }
            _ => {}
        }
        i += 1;
    }
    config
}

fn print_help() {
    println!(
        "OPT-064 Offline Latency Benchmark Harness\n\
        \n\
        Usage: latency_benchmark [OPTIONS]\n\
        \n\
        Options:\n\
        --runs N              Number of benchmark runs (default: {})\n\
        --vad-delay MS        VAD processing delay in ms (default: 50)\n\
        --asr-delay MS        ASR processing delay in ms (default: 100)\n\
        --transport-delay MS  Transport delay in ms (default: 20)\n\
        --inference-delay MS  Model inference delay in ms (default: 150)\n\
        --dispatch-delay MS   Dispatch delay in ms (default: 5)\n\
        --app-delay MS        App response delay in ms (default: 30)\n\
        --output FILE         Output JSONL file (default: latency_benchmark.jsonl)\n\
        --help                Show this help\n\
        \n\
        Output: JSONL with per-request latency clocks (timings and IDs only).\n\
        No transcripts, frames, or element names are recorded.",
        DEFAULT_RUNS
    );
}

fn main() {
    let config = parse_args();

    println!("OPT-064 Latency Benchmark: {} runs", config.runs);
    println!("  VAD: {}ms, ASR: {}ms, Transport: {}ms, Inference: {}ms, Dispatch: {}ms, App: {}ms",
        config.vad_delay_ms, config.asr_delay_ms, config.transport_delay_ms,
        config.inference_delay_ms, config.dispatch_delay_ms, config.app_response_delay_ms);
    println!("  Output: {}", config.output_file.display());

    if let Err(e) = run_benchmark(config.clone()) {
        eprintln!("Benchmark failed: {e}");
        std::process::exit(1);
    }

    // Run canary check
    if let Err(e) = canary_check(&config.output_file) {
        eprintln!("{}", e);
        std::process::exit(1);
    }

    println!("Benchmark complete. Canary check passed (no transcripts/frames/elements/secrets in output).");
}