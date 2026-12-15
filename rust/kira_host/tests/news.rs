use kira_host::bootstrap::{Host, HostConfig};
use kira_news::store::{NewItem, NewsStore};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

/// An Ollama look-alike whose whole reply is `content`.
fn fake_model(content: &str) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let line = json!({"message": {"content": content}, "done": true}).to_string();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let mut c = c;
            c.set_read_timeout(Some(Duration::from_millis(200))).ok();
            let mut b = [0u8; 16384];
            let _ = c.read(&mut b);
            let _ = c.write_all(
                format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{line}\n").as_bytes(),
            );
        }
    });
    url
}

fn call(h: &Host, cmd: &str, payload: Value) -> Value {
    serde_json::from_str(&h.handle(
        &json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload}).to_string(),
    ))
    .unwrap()
}

#[test]
fn refresh_turns_stored_evidence_into_a_character_post_and_list_returns_it() {
    let dir = tempfile::tempdir().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let raw = NewItem {
        title: "Raw".into(),
        url: "https://a.example/1".into(),
        category: "gaming_news".into(),
        source_label: "IGN".into(),
        ..Default::default()
    };
    NewsStore::open(dir.path())
        .unwrap()
        .upsert_items("kira", &[raw], "", now)
        .unwrap();
    let mut cfg = HostConfig::new(dir.path().to_path_buf());
    cfg.ollama_url = fake_model(
        r#"{"posts":[{"source_ids":[0],"title":"خبر تازه کیرا","body":"این خبر جزئیات تازه‌ای را درباره موضوع بازی گزارش می‌کند","confidence":"reported","sentiment":"neutral"}]}"#,
    );
    cfg.news_offline = true;
    let (h, mut rt) = Host::start(cfg).unwrap();
    assert_eq!(
        call(&h, "news.list", json!({"character_id": "kira"}))["payload"]["posts"],
        json!([])
    );
    let bad = call(&h, "news.refresh", json!({"character_id": "nobody"}));
    assert_eq!(bad["ok"], json!(false), "{bad}");
    let started = call(&h, "news.refresh", json!({"character_id": "kira"}));
    assert_eq!(started["payload"]["started"], json!(true), "{started}");
    let t = Instant::now();
    let mut posts = json!([]);
    while t.elapsed() < Duration::from_secs(20) {
        posts = call(&h, "news.list", json!({"character_id": "kira"}))["payload"]["posts"].clone();
        if posts.as_array().is_some_and(|p| !p.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(posts[0]["title"], "خبر تازه کیرا", "{posts}");
    assert_eq!(posts[0]["url"], "https://a.example/1");
    assert_eq!(posts[0]["confidence"], "reported");
    assert_eq!(posts[0]["sentiment"], "neutral");
    assert_eq!(posts[0]["update_state"], "new");
    assert_eq!(posts[0]["corroboration_count"], 1);
    assert_eq!(posts[0]["sources"][0]["url"], "https://a.example/1");
    assert_eq!(posts[0]["updated_at"], 0.0, "initial publication has no update timestamp");
    let page = call(&h, "news.list", json!({"character_id": "kira"}));
    kira_ipc::schema::Registry::load().unwrap()
        .validate_response("news.list", page["payload"].as_object().unwrap())
        .expect("Host news.list payload must match the canonical response contract");
    h.close();
    rt.shutdown();
}
