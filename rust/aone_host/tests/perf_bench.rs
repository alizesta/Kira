//! Reproducible latency harness (OPT-036). Ignored by default so it never gates CI timing:
//!   cargo test -p aone-host --test perf_bench --release -- --ignored --nocapture
//! Prints p50/p95/p99 in milliseconds for cold/warm Host start and Chat store append/read.
//! Run it on the target machine to record baselines; no budget is enforced here.
use aone_host::bootstrap::{Host, HostConfig};
use aone_host::chat::ChatStore;
use aone_host::sqlite_store::SqliteChatStore;
use std::time::Instant;

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * q).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

fn report(name: &str, mut samples: Vec<f64>) -> (f64, f64, f64) {
    samples.sort_by(|a, b| a.total_cmp(b));
    let result = (quantile(&samples, 0.5), quantile(&samples, 0.95), quantile(&samples, 0.99));
    println!("{name}: n={} p50={:.3}ms p95={:.3}ms p99={:.3}ms", samples.len(), result.0, result.1, result.2);
    result
}

#[test]
fn quantile_picks_ordered_ranks() {
    let samples = [1.0, 2.0, 3.0, 4.0, 5.0];
    assert_eq!(quantile(&samples, 0.5), 3.0);
    assert_eq!(quantile(&samples, 0.99), 5.0);
    assert_eq!(quantile(&[], 0.5), 0.0);
}

#[test]
#[ignore = "benchmark harness; run explicitly on target hardware"]
fn host_start_and_chat_store_latency() {
    let mut starts = Vec::new();
    for _ in 0..5 {
        let dir = tempfile::tempdir().expect("temp dir");
        let begin = Instant::now();
        let (host, mut runtime) = Host::start(HostConfig::new(dir.path().to_path_buf())).expect("Host start");
        starts.push(begin.elapsed().as_secs_f64() * 1_000.0);
        host.close();
        runtime.shutdown();
    }
    let cold = starts.first().copied().unwrap_or(0.0);
    println!("host_start cold={cold:.3}ms");
    report("host_start (all runs)", starts);

    let dir = tempfile::tempdir().expect("temp dir");
    let store = SqliteChatStore::open(&dir.path().join("chat.db")).expect("open store");
    let conversation = store.create_conversation("kira", "bench", "bench", &serde_json::json!({})).expect("conversation");
    let mut appends = Vec::new();
    for i in 0..200 {
        let begin = Instant::now();
        store.append("kira", &conversation, "user", &format!("message {i}")).expect("append");
        appends.push(begin.elapsed().as_secs_f64() * 1_000.0);
    }
    let mut reads = Vec::new();
    for _ in 0..200 {
        let begin = Instant::now();
        store.recent("kira", &conversation, 50).expect("recent");
        reads.push(begin.elapsed().as_secs_f64() * 1_000.0);
    }
    report("chat_store.append", appends);
    report("chat_store.recent(50)", reads);
}
