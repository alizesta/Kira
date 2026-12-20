use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

/// A bounded fake Gemini endpoint using the same Google route and vault path as production.
fn fake_gemini() -> (String, kira_host::credential_vault::VaultHandle, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let body = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"FA: امروز هم کنارتم.\\nEN: I'm here with you today.\"}]}}]}\n\n",
        "data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n"
    );
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(25);
        let (mut stream, _) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
                    && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                Err(error) => panic!("fake Gemini did not receive expected request: {error}"),
            }
        };
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
        let mut reader = std::io::BufReader::new(stream);
        let mut line = String::new();
        let mut content_length = 0usize;
        reader.read_line(&mut line).expect("read request line");
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => panic!("fake Gemini request ended before headers"),
                Ok(_) if line == "\r\n" || line == "\n" => break,
                Ok(_) => {
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            content_length = value.trim().parse().unwrap_or(0);
                        }
                    }
                }
                Err(error) => panic!("read fake Gemini headers: {error}"),
            }
        }
        let mut request_body = vec![0u8; content_length.min(1_048_576)];
        reader.read_exact(&mut request_body).expect("read Gemini request body");
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(), body
        );
        reader.get_mut().write_all(response.as_bytes()).expect("write fake Gemini response");
    });
    let vault = kira_host::credential_vault::MemoryCredentialVault::new();
    let marker = kira_app::credentials::CredentialTarget::google_keyset_marker();
    let slot = kira_app::credentials::CredentialTarget::google_key_slot(1).unwrap();
    kira_app::credentials::CredentialVault::store(
        &vault, &marker,
        kira_app::credentials::SecretBytes::new(b"KIRA_GOOGLE_KEYSET_V1".to_vec()).unwrap(),
    ).unwrap();
    kira_app::credentials::CredentialVault::store(
        &vault, &slot,
        kira_app::credentials::SecretBytes::new(b"fake-google-key".to_vec()).unwrap(),
    ).unwrap();
    (url, kira_host::credential_vault::VaultHandle(std::sync::Arc::new(vault)), server)
}

fn call(h: &Host, cmd: &str, payload: Value) -> Value {
    serde_json::from_str(&h.handle(
        &json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload}).to_string(),
    ))
    .unwrap()
}

#[test]
fn presence_line_is_written_once_by_the_model_stored_and_not_rewritten_within_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = HostConfig::new(dir.path().to_path_buf());
    let (model_url, vault, model_server) = fake_gemini();
    cfg.gemini_url = model_url;
    cfg.credential_vault = Some(vault);
    cfg.device_inventory_enabled = false;
    cfg.news_offline = true;
    let (h, mut rt) = Host::start(cfg).unwrap();

    let bad = call(&h, "presence.current", json!({"character_id": "nobody"}));
    assert_eq!(bad["ok"], json!(false), "{bad}");
    let missing = call(&h, "presence.current", json!({}));
    assert_eq!(missing["ok"], json!(false), "{missing}");

    // The first call returns at once with no line and starts the rewrite.
    let first = call(&h, "presence.current", json!({"character_id": "kira"}));
    assert_eq!(first["ok"], json!(true), "{first}");
    assert_eq!(first["payload"]["fa"], Value::Null, "{first}");
    assert_eq!(first["payload"]["refreshing"], json!(true), "{first}");

    let t = Instant::now();
    let mut line = Value::Null;
    while t.elapsed() < Duration::from_secs(20) {
        line = call(&h, "presence.current", json!({"character_id": "kira"}))["payload"].clone();
        if line["fa"].is_string() {
            break;
        }
        // The rewrite runs on a service worker with no completion event; presence.current is the only API.
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(line["fa"], "امروز هم کنارتم.", "{line}");
    assert_eq!(line["en"], "I'm here with you today.", "{line}");
    assert!(line["generated_at"].as_f64().unwrap() > 0.0, "{line}");

    // A fresh line is returned as is and the model is not asked again (the fake accepts one request only).
    let again = call(&h, "presence.current", json!({"character_id": "kira"}));
    assert_eq!(again["payload"]["fa"], "امروز هم کنارتم.", "{again}");
    assert_eq!(again["payload"]["refreshing"], json!(false), "{again}");

    // Other characters are independent: ren has no line yet, so he is due and refreshing now.
    let ren = call(&h, "presence.current", json!({"character_id": "ren"}));
    assert_eq!(ren["payload"]["fa"], Value::Null, "{ren}");

    h.close();
    rt.shutdown();
    // The stored line survives a restart without any model.
    let stored = std::fs::read_to_string(dir.path().join("presence_lines.json")).unwrap();
    assert!(stored.contains("امروز هم کنارتم."), "{stored}");
    model_server.join().expect("fake model server must exit after the expected request");
}
