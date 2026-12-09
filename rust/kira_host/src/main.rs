//! `kira-hostd`: the Rust host over stdio (one JSON request per line in, one JSON line out;
//! events are interleaved as their own lines). A Tauri shell calls the same `Host`.
use kira_host::bootstrap::{iso_now, Host, HostConfig};
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

fn main() {
    let dir = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("kira-data"));
    let mut cfg = HostConfig::new(dir);
    if let Ok(p) = std::env::var("KIRA_NETWORK_POLICY") {
        cfg.network_policy = p;
    }
    let (host, mut runtime) = match Host::start(cfg) {
        Ok((h, rt)) => (Arc::new(h), rt),
        Err(e) => {
            eprintln!("kira-hostd: cannot start: {e}");
            std::process::exit(2);
        }
    };
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let (h, o) = (host.clone(), out.clone());
    std::thread::spawn(move || loop {
        for line in h.drain_events(&iso_now()) {
            if let Ok(mut w) = o.lock() {
                let _ = writeln!(w, "{line}");
                let _ = w.flush();
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    });
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        let resp = host.handle(&line);
        if let Ok(mut w) = out.lock() {
            let _ = writeln!(w, "{resp}");
            let _ = w.flush();
        }
    }
    host.close();
    runtime.shutdown();
}
