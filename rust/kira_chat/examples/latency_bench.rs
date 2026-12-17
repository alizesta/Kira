//! Offline latency benchmark (OPT-064). One reproducible command, no devices or network:
//!
//!   cargo run -p kira-chat --example latency_bench -- --requests 200 --actions 3 --seed 7 \
//!       --out target/latency_bench.jsonl
//!
//! Optional delay flags (milliseconds): --endpoint --feedback --transport --inference --dispatch
//! --app --jitter (percent). Output: one JSONL line per request (docs/LATENCY_JSONL_SCHEMA.md)
//! and a p50/p95/p99 table on stdout. The same seed always gives the same file.
#[path = "../tests/support/sim.rs"]
mod sim;

use kira_chat::latency::{summarize, RequestClocks};
use sim::{run_batch, write_jsonl, Delays, FakeInput};
use std::path::PathBuf;

fn flag<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> Result<T, String> {
    match args.iter().position(|a| a == name) {
        None => Ok(default),
        Some(at) => args
            .get(at + 1)
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| format!("{name} needs a valid value")),
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let defaults = Delays::default();
    let delays = Delays {
        endpoint_ms: flag(&args, "--endpoint", defaults.endpoint_ms)?,
        feedback_ms: flag(&args, "--feedback", defaults.feedback_ms)?,
        transport_ms: flag(&args, "--transport", defaults.transport_ms)?,
        inference_ms: flag(&args, "--inference", defaults.inference_ms)?,
        dispatch_ms: flag(&args, "--dispatch", defaults.dispatch_ms)?,
        app_ms: flag(&args, "--app", defaults.app_ms)?,
        jitter_pct: flag(&args, "--jitter", defaults.jitter_pct)?,
    };
    let requests: usize = flag(&args, "--requests", 200)?;
    let actions: usize = flag(&args, "--actions", 3)?;
    let seed: u64 = flag(&args, "--seed", 7)?;
    let out: PathBuf = flag(&args, "--out", PathBuf::from("target/latency_bench.jsonl"))?;
    if requests == 0 || requests > 100_000 {
        return Err("--requests must be between 1 and 100000".into());
    }
    let batch = run_batch(requests, actions, seed, &delays, &FakeInput::placeholder());
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    write_jsonl(&out, &batch).map_err(|e| e.to_string())?;

    println!("requests={requests} actions={actions} seed={seed} -> {}", out.display());
    println!("{:<22}{:>10}{:>10}{:>10}", "clock (ms)", "p50", "p95", "p99");
    let rows: [(&str, fn(&RequestClocks) -> Option<f64>); 4] = [
        ("turn_endpoint", |c| c.turn_endpoint_ms),
        ("first_feedback", |c| c.first_feedback_ms),
        ("first_action_ack", |c| c.first_action_ack_ms),
        ("done", |c| c.done_ms),
    ];
    for (name, clock) in rows {
        if let Some(s) = summarize(&batch, clock) {
            let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
            println!("{name:<22}{:>10.1}{:>10.1}{:>10.1}", ms(s.p50), ms(s.p95), ms(s.p99));
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("latency_bench: {error}");
        std::process::exit(2);
    }
}
