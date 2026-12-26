//! Offline latency simulator (OPT-064): fake ASR, model, transport and desktop on a virtual clock,
//! so the numbers are reproducible and need no devices, network or sleeps. Shared by
//! `examples/latency_bench.rs` and `tests/latency_harness.rs`.
#![allow(dead_code)]
use aone_chat::latency::{ActionClock, RequestClocks};
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

/// Configurable fake delays in milliseconds. `jitter_pct` spreads each delay by +/- that percent.
#[derive(Clone, Debug)]
pub struct Delays {
    pub endpoint_ms: f64,
    pub feedback_ms: f64,
    pub transport_ms: f64,
    pub inference_ms: f64,
    pub dispatch_ms: f64,
    pub app_ms: f64,
    pub jitter_pct: f64,
}

impl Default for Delays {
    fn default() -> Self {
        Self {
            endpoint_ms: 320.0,
            feedback_ms: 40.0,
            transport_ms: 45.0,
            inference_ms: 600.0,
            dispatch_ms: 3.0,
            app_ms: 25.0,
            jitter_pct: 20.0,
        }
    }
}

/// What the fake components "see". None of it may reach the output.
pub struct FakeInput {
    pub transcript: String,
    pub frame: Vec<u8>,
    pub element_names: Vec<String>,
}

impl FakeInput {
    pub fn placeholder() -> Self {
        Self {
            transcript: "placeholder transcript".to_owned(),
            frame: vec![0; 64],
            element_names: vec!["placeholder element".to_owned()],
        }
    }
}

/// xorshift64: tiny, deterministic, no dependency.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn jittered(base: f64, pct: f64, rng: &mut Rng) -> f64 {
    (base * (1.0 + pct / 100.0 * (rng.unit() * 2.0 - 1.0))).max(0.0)
}

pub fn simulate_request(
    id: &str,
    input: &FakeInput,
    actions: usize,
    delays: &Delays,
    rng: &mut Rng,
) -> RequestClocks {
    // The fakes read their input the way the real components would; only durations are kept.
    std::hint::black_box((input.transcript.len(), input.frame.len(), input.element_names.len()));
    let mut clocks = RequestClocks::new(id);
    let mut t = jittered(delays.endpoint_ms, delays.jitter_pct, rng);
    clocks.turn_endpoint_ms = Some(t);
    t += jittered(delays.feedback_ms, delays.jitter_pct, rng);
    clocks.first_feedback_ms = Some(t);
    for index in 0..actions {
        let action = ActionClock {
            transport_ms: jittered(delays.transport_ms, delays.jitter_pct, rng),
            inference_ms: jittered(delays.inference_ms, delays.jitter_pct, rng),
            dispatch_ms: jittered(delays.dispatch_ms, delays.jitter_pct, rng),
            app_response_ms: jittered(delays.app_ms, delays.jitter_pct, rng),
        };
        t += action.transport_ms + action.inference_ms + action.dispatch_ms + action.app_response_ms;
        if index == 0 {
            clocks.first_action_ack_ms = Some(t);
        }
        clocks.actions.push(action);
    }
    clocks.done_ms = Some(t);
    clocks
}

pub fn run_batch(
    requests: usize,
    actions: usize,
    seed: u64,
    delays: &Delays,
    input: &FakeInput,
) -> Vec<RequestClocks> {
    let mut rng = Rng::new(seed);
    (0..requests)
        .map(|n| simulate_request(&format!("sim-{n:05}"), input, actions, delays, &mut rng))
        .collect()
}

pub fn write_jsonl(path: &Path, requests: &[RequestClocks]) -> io::Result<()> {
    let mut file = File::create(path)?;
    for request in requests {
        writeln!(file, "{}", request.to_json_line())?;
    }
    file.sync_all()
}
