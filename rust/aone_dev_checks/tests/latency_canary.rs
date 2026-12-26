//! OPT-064: no transcript, frame or element text may reach the latency JSONL file.
#[path = "../examples/latency_bench.rs"]
mod bench;

use std::time::Duration;

#[test]
fn transcript_frame_and_element_canaries_never_reach_the_latency_file() {
    let out = std::env::temp_dir().join(format!("aone-latency-canary-{}.jsonl", std::process::id()));
    let _ = std::fs::remove_file(&out);
    let delays = bench::Delays {
        asr: Duration::from_millis(1),
        inference: Duration::from_millis(1),
        transport: Duration::from_millis(1),
        dispatch: Duration::from_millis(1),
        app: Duration::from_millis(1),
    };
    let content = bench::Content {
        transcript: "canary-transcript-\u{6a9}\u{644}\u{6cc}\u{62f}".to_owned(),
        frame: b"canary-frame".to_vec(),
        element: "canary-element".to_owned(),
    };
    bench::run(&out, 5, &delays, &content).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    let _ = std::fs::remove_file(&out);
    assert!(!text.contains("canary"));
    assert!(!text.contains("\u{6a9}\u{644}\u{6cc}\u{62f}"));
    let records: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(records.len(), 5);
    for record in records {
        for pair in record["details"].as_array().unwrap() {
            let (key, value) = (pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
            match key {
                "origin" => assert_eq!(value, "end_of_speech"),
                _ => assert!(value.parse::<f64>().is_ok(), "non-numeric detail {key}"),
            }
        }
    }
}
