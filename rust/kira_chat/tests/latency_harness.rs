//! OPT-064 acceptance: reproducible offline numbers, and nothing but timings and ids in the file.
mod support {
    pub mod sim;
}
use kira_chat::latency::summarize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;
use support::sim::{run_batch, write_jsonl, Delays, FakeInput};

fn temp_file(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("kira-latency-{tag}-{}.jsonl", std::process::id()))
}

fn keys(value: &Value) -> BTreeSet<String> {
    value.as_object().unwrap().keys().cloned().collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn every_line_has_exactly_the_documented_numeric_fields() {
    let path = temp_file("schema");
    let batch = run_batch(40, 3, 11, &Delays::default(), &FakeInput::placeholder());
    write_jsonl(&path, &batch).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).ok();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 40);
    for line in lines {
        let value: Value = serde_json::from_str(line).unwrap();
        assert_eq!(
            keys(&value),
            set(&[
                "schema_version", "request_id", "turn_endpoint_ms", "first_feedback_ms",
                "first_action_ack_ms", "done_ms", "actions"
            ])
        );
        assert!(value["request_id"].as_str().unwrap().starts_with("sim-"));
        for name in ["turn_endpoint_ms", "first_feedback_ms", "first_action_ack_ms", "done_ms"] {
            assert!(value[name].is_number(), "{name}");
        }
        for action in value["actions"].as_array().unwrap() {
            assert_eq!(
                keys(action),
                set(&["index", "transport_ms", "inference_ms", "dispatch_ms", "app_response_ms"])
            );
            assert!(action.as_object().unwrap().values().all(Value::is_number));
        }
    }
}

#[test]
fn canary_transcript_frame_and_element_text_never_reach_the_file() {
    let input = FakeInput {
        transcript: "CANARY-TRANSCRIPT open my bank statement".to_owned(),
        frame: b"CANARY-FRAME-BYTES".to_vec(),
        element_names: vec!["CANARY-ELEMENT Password".to_owned(), "CANARY-ELEMENT Send".to_owned()],
    };
    let path = temp_file("canary");
    write_jsonl(&path, &run_batch(25, 2, 3, &Delays::default(), &input)).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).ok();
    for marker in ["CANARY", "transcript", "bank", "Password", "FRAME", "ELEMENT"] {
        assert!(!text.contains(marker), "{marker} leaked into the latency file");
    }
}

#[test]
fn the_same_seed_gives_the_same_file_and_another_seed_differs() {
    let render = |seed| {
        let path = temp_file(&format!("seed{seed}"));
        write_jsonl(&path, &run_batch(30, 3, seed, &Delays::default(), &FakeInput::placeholder())).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).ok();
        text
    };
    assert_eq!(render(5), render(5));
    assert_ne!(render(5), render(6));
}

#[test]
fn without_jitter_the_percentiles_equal_the_configured_delays() {
    let delays = Delays {
        endpoint_ms: 300.0,
        feedback_ms: 40.0,
        transport_ms: 50.0,
        inference_ms: 500.0,
        dispatch_ms: 2.0,
        app_ms: 28.0,
        jitter_pct: 0.0,
    };
    let batch = run_batch(100, 2, 1, &delays, &FakeInput::placeholder());
    let done = summarize(&batch, |c| c.done_ms).unwrap();
    // 300 + 40 + 2 actions * (50 + 500 + 2 + 28) = 1500
    assert_eq!(done.p50.as_millis(), 1_500);
    assert_eq!(done.p50, done.p99);
    let ack = summarize(&batch, |c| c.first_action_ack_ms).unwrap();
    assert_eq!(ack.p95.as_millis(), 300 + 40 + 580);
    let none = run_batch(10, 0, 1, &delays, &FakeInput::placeholder());
    assert!(summarize(&none, |c| c.first_action_ack_ms).is_none());
}
