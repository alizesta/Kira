use kira_host::bootstrap::{Host, HostConfig};
use kira_host::credential_vault::{MemoryCredentialVault, VaultHandle};
use kira_app::credentials::{CredentialTarget, CredentialVault, SecretBytes};
use kira_news::store::{NewItem, NewsStore};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A local Gemini GenerateContent SSE endpoint used by Host integration tests.
fn fake_gemini(content: &str, request_count: usize) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let candidate = json!({
        "candidates": [{
            "content": {"parts": [{"text": content}]},
            "finishReason": "STOP"
        }]
    }).to_string();
    let body = format!("data: {candidate}\n\n");
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.as_bytes().len(),
        body
    );
    let server = std::thread::spawn(move || {
        for _ in 0..request_count {
            let deadline = Instant::now() + Duration::from_secs(25);
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(connection) => break connection,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("fake Gemini server did not receive expected request: {error}"),
                }
            };
            stream.set_read_timeout(Some(Duration::from_millis(500))).ok();
            let mut request = [0u8; 65536];
            let _ = stream.read(&mut request);
            stream.write_all(response.as_bytes()).expect("write fake Gemini SSE response");
        }
    });
    (url, server)
}

fn configure_fake_gemini(cfg: &mut HostConfig, url: String) {
    let vault = Arc::new(MemoryCredentialVault::new());
    let marker = CredentialTarget::google_keyset_marker();
    let marker_secret = SecretBytes::new(b"KIRA_GOOGLE_KEYSET_V1".to_vec())
        .expect("bounded Google keyset marker");
    vault.store(&marker, marker_secret).expect("store keyset marker");
    let slot = CredentialTarget::google_key_slot(1).expect("valid Google key slot");
    let key = SecretBytes::new(b"fixture-google-key".to_vec())
        .expect("bounded fixture Google key");
    vault.store(&slot, key).expect("store fixture Google key");
    cfg.gemini_url = url;
    // This integration exercises the production Google route, so explicitly permit cloud routing
    // instead of inheriting the Host's fail-closed local_only default.
    cfg.network_policy = Some("cloud_permitted".to_owned());
    cfg.credential_vault = Some(VaultHandle(vault));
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
    let (model_url, model_server) = fake_gemini(
        r#"{"posts":[{"source_ids":[0],"title":"خبر تازه کیرا","body":"این خبر جزئیات تازه‌ای را درباره موضوع بازی گزارش می‌کند","confidence":"reported","sentiment":"neutral"}]}"#,
        1,
    );
    configure_fake_gemini(&mut cfg, model_url);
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
        // news.refresh runs on a service worker with no completion event; list is the only API.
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
    model_server.join().expect("fake model server must exit after expected requests");
}


#[test]
fn ipc_refresh_and_list_keep_concurrent_character_feeds_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    let fixtures = [
        ("kira", "gaming_news", "https://kira.example/story"),
        ("ren", "economy_markets", "https://ren.example/story"),
        ("mika", "nutrition", "https://mika.example/story"),
    ];
    let store = NewsStore::open(dir.path()).unwrap();
    for (character, category, url) in fixtures {
        store.upsert_items(character, &[NewItem {
            title: format!("Raw evidence for {character}"),
            url: url.into(),
            category: category.into(),
            source_label: format!("{character} fixture"),
            ..Default::default()
        }], "", now).unwrap();
    }

    let mut cfg = HostConfig::new(dir.path().to_path_buf());
    let (model_url, model_server) = fake_gemini(
        r#"{"posts":[{"source_ids":[0],"title":"گزارش تازه درباره موضوع","body":"این گزارش جزئیات تازه‌ای را درباره موضوع مورد بررسی ارائه می‌کند","confidence":"reported","sentiment":"neutral"}]}"#,
        3,
    );
    configure_fake_gemini(&mut cfg, model_url);
    cfg.news_offline = true;
    let (host, mut runtime) = Host::start(cfg).unwrap();

    for (character, _, _) in fixtures {
        let started = call(&host, "news.refresh", json!({"character_id": character}));
        assert_eq!(started["ok"], true, "{character}: {started}");
        assert_eq!(started["payload"]["started"], true, "{character}: {started}");
    }

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut pages = serde_json::Map::new();
    while Instant::now() < deadline {
        pages.clear();
        for (character, _, _) in fixtures {
            let response = call(&host, "news.list", json!({"character_id": character}));
            assert_eq!(response["ok"], true, "{character}: {response}");
            pages.insert(character.to_owned(), response["payload"].clone());
        }
        if fixtures.iter().all(|(character, _, _)| {
            pages.get(*character).and_then(|page| page["posts"].as_array())
                .is_some_and(|posts| !posts.is_empty())
        }) {
            break;
        }
        // Bounded status poll: news refresh workers publish no Host event.
        std::thread::sleep(Duration::from_millis(50));
    }

    let registry = kira_ipc::schema::Registry::load().unwrap();
    for (character, _, own_url) in fixtures {
        let page = pages.get(character).expect("character response exists");
        registry.validate_response("news.list", page.as_object().unwrap())
            .expect("every character response follows the canonical schema");
        let posts = page["posts"].as_array().expect("posts array");
        assert_eq!(posts.len(), 1, "{character}: {page}");
        assert_eq!(posts[0]["url"], own_url);
        for (other, _, other_url) in fixtures {
            if other != character {
                assert_ne!(posts[0]["url"], other_url, "cross-character source leak");
            }
        }
    }

    host.close();
    runtime.shutdown();
    model_server.join().expect("fake model server must exit after expected requests");
}


#[test]
fn news_list_has_more_uses_an_actual_lookahead_post() {
    let dir = tempfile::tempdir().unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    let store = NewsStore::open(dir.path()).unwrap();
    let posts: Vec<NewItem> = (0..51).map(|index| NewItem {
        title: format!("خبر آزمایشی شماره {index}"),
        summary: "این یک متن آزمایشی برای بررسی صفحه‌بندی خبرها است.".into(),
        url: format!("https://pagination.example/{index}"),
        category: "gaming_news".into(),
        source_label: "Pagination fixture".into(),
        is_post: true,
        processed: true,
        ..Default::default()
    }).collect();
    store.upsert_items("kira", &posts, "", now).unwrap();

    let mut cfg = HostConfig::new(dir.path().to_path_buf());
    cfg.news_offline = true;
    let (host, mut runtime) = Host::start(cfg).unwrap();

    let first = call(&host, "news.list", json!({"character_id":"kira","limit":50,"offset":0}));
    assert_eq!(first["payload"]["posts"].as_array().unwrap().len(), 50);
    assert_eq!(first["payload"]["has_more"], true);

    let second = call(&host, "news.list", json!({"character_id":"kira","limit":50,"offset":50}));
    assert_eq!(second["payload"]["posts"].as_array().unwrap().len(), 1);
    assert_eq!(second["payload"]["has_more"], false);

    let db = rusqlite::Connection::open(dir.path().join("news_feed/news.sqlite3")).unwrap();
    db.execute(
        "DELETE FROM news_items WHERE character_id='kira' AND url_key='https://pagination.example/50'",
        []
    ).unwrap();
    let exact = call(&host, "news.list", json!({"character_id":"kira","limit":50,"offset":0}));
    assert_eq!(exact["payload"]["posts"].as_array().unwrap().len(), 50);
    assert_eq!(exact["payload"]["has_more"], false);

    host.close();
    runtime.shutdown();
}
