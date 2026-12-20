//! OPT-064 offline latency benchmark: fake ASR, model, transport and desktop with fixed delays,
//! measured by the production `RequestClocks` and written by the production Host JSONL sink.
//!
//! cargo run -p kira-dev-checks --example latency_bench -- [out.jsonl] [requests]
//!     [asr_ms] [inference_ms] [transport_ms] [dispatch_ms] [app_ms]
use kira_chat::fastpath::{ActionClock, LatencyRecorder, RequestClocks};
use kira_host::telemetry_runtime as telemetry;
use std::path::Path;
use std::time::{Duration, Instant};

pub struct Delays {
    pub asr: Duration,
    pub inference: Duration,
    pub transport: Duration,
    pub dispatch: Duration,
    pub app: Duration,
}

/// Every fake returns content, as the real component would; none of it may reach the file.
pub struct Content {
    pub transcript: String,
    pub frame: Vec<u8>,
    pub element: String,
}

fn fake<T>(delay: Duration, value: T) -> (T, Duration) {
    let t = Instant::now();
    std::thread::sleep(delay);
    (value, t.elapsed())
}

fn one_request(d: &Delays, c: &Content) -> (Vec<(String, String)>, Duration) {
    let mut clocks = RequestClocks::from_end_of_speech(Instant::now());
    let origin = Instant::now();
    let (transcript, _) = fake(d.asr, c.transcript.clone());
    clocks.turn_endpoint(Instant::now());
    let (element, inference) = fake(d.inference, c.element.clone());
    let (frame, transport) = fake(d.transport, c.frame.clone());
    let (target, dispatch) = fake(d.dispatch, element);
    let (reply, app) = fake(d.app, format!("{transcript} {target} {}", frame.len()));
    clocks.action(
        Instant::now(),
        ActionClock {
            transport: Some(transport),
            inference: Some(inference),
            dispatch: Some(dispatch),
            app_response: Some(app),
        },
    );
    assert!(!reply.is_empty());
    clocks.feedback(Instant::now());
    let now = Instant::now();
    (clocks.details(now), now.duration_since(origin))
}

pub fn run(out: &Path, requests: usize, d: &Delays, c: &Content) -> Result<(), String> {
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .append(true)
        .open(out)
        .map_err(|e| format!("{}: {e}", out.display()))?;
    kira_host::telemetry_file::install_jsonl_file_sink(file, 16 * 1024 * 1024)
        .map_err(|e| e.to_string())?;
    let mut done = LatencyRecorder::default();
    for i in 0..requests {
        let (details, total) = one_request(d, c);
        done.record(total);
        telemetry::record(kira_core::telemetry::RuntimeEvent {
            component: "latency_bench".to_owned(),
            operation: "request_latency".to_owned(),
            status: "measured".to_owned(),
            duration_ms: None,
            trace_id: Some(format!("bench-{i}")),
            details,
        });
    }
    let start = Instant::now();
    loop {
        let text = std::fs::read_to_string(out).map_err(|e| e.to_string())?;
        if text.matches("request_latency").count() >= requests {
            break;
        }
        if start.elapsed() > Duration::from_secs(15) {
            return Err("telemetry sink did not write every record".to_owned());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if let Some(s) = done.summary() {
        println!("done n={} p50={:?} p95={:?} p99={:?}", s.count, s.p50, s.p95, s.p99);
    }
    Ok(())
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let num = |i: usize, default: u64| -> Result<u64, String> {
        match args.get(i) {
            Some(v) => v.parse().map_err(|_| format!("not a number: {v}")),
            None => Ok(default),
        }
    };
    let ms = |i, default| num(i, default).map(Duration::from_millis);
    let out = args.first().map(String::as_str).unwrap_or("latency_bench.jsonl");
    let delays = Delays {
        asr: ms(2, 30)?,
        inference: ms(3, 60)?,
        transport: ms(4, 20)?,
        dispatch: ms(5, 5)?,
        app: ms(6, 15)?,
    };
    let content = Content {
        transcript: "open notepad".to_owned(),
        frame: vec![0; 1024],
        element: "File menu".to_owned(),
    };
    run(Path::new(out), num(1, 50)? as usize, &delays, &content)?;
    println!("wrote {out}");
    Ok(())
}
