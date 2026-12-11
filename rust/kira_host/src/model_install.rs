//! Local ASR model installer: downloads the two known Hugging Face repos into the HF-cache layout
//! that `resolve_asr_model_with_cache` already reads. https only, host allowlist, cancellable.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const INT8_REPO: &str = "SajjadMajdi/shenava-koochik-fa-int8";
pub const FP32_REPO: &str = "Reza2kn/Shenava-Koochik-v1.0-sherpa-onnx";
const REVISION: &str = "main-kira";
const MAX_FILE_BYTES: u64 = 1_500_000_000;

pub fn files_for(repo: &str) -> Option<[&'static str; 2]> {
    match repo {
        INT8_REPO => Some(["model.int8.onnx", "tokens.txt"]),
        FP32_REPO => Some(["model.onnx", "tokens.txt"]),
        _ => None,
    }
}

pub fn host_allowed(host: &str) -> bool {
    host == "huggingface.co" || host.ends_with(".huggingface.co") || host == "hf.co" || host.ends_with(".hf.co")
}

fn allowed_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .map(|authority| !authority.contains('@') && host_allowed(authority.split(':').next().unwrap_or("")))
        .unwrap_or(false)
}

#[derive(Clone, Default)]
pub struct InstallState {
    pub running: Arc<AtomicBool>,
    pub cancel: Arc<AtomicBool>,
    pub last: Arc<Mutex<String>>, // "", "completed", "failed", "cancelled"
}

impl InstallState {
    pub fn status(&self) -> (bool, String) {
        (
            self.running.load(Ordering::SeqCst),
            self.last.lock().map(|g| g.clone()).unwrap_or_default(),
        )
    }
}

pub fn snapshot_dir(cache: &Path, repo: &str) -> PathBuf {
    cache.join(format!("models--{}", repo.replace('/', "--"))).join("snapshots").join(REVISION)
}

fn download(url: &str, dest: &Path, cancel: &AtomicBool) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .build();
    let mut current = url.to_owned();
    let mut response = None;
    for _ in 0..6 {
        if !allowed_url(&current) {
            return Err("blocked_host".into());
        }
        match agent.get(&current).call() {
            Ok(r) if (300..400).contains(&r.status()) => {
                let next = r.header("location").ok_or("bad_redirect")?;
                current = if next.starts_with("https://") {
                    next.to_owned()
                } else if let Some(rest) = next.strip_prefix('/') {
                    let origin = current.splitn(4, '/').take(3).collect::<Vec<_>>().join("/");
                    format!("{origin}/{rest}")
                } else {
                    return Err("bad_redirect".into());
                };
            }
            Ok(r) => {
                response = Some(r);
                break;
            }
            Err(ureq::Error::Status(code, r)) if (300..400).contains(&code) => {
                let next = r.header("location").ok_or("bad_redirect")?.to_owned();
                current = if next.starts_with("https://") { next } else { return Err("bad_redirect".into()) };
            }
            Err(_) => return Err("download_failed".into()),
        }
    }
    let response = response.ok_or("too_many_redirects")?;
    let part = dest.with_extension("part");
    let mut file = fs::File::create(&part).map_err(|_| "io_error".to_owned())?;
    let mut reader = response.into_reader();
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err("cancelled".into());
        }
        let n = reader.read(&mut buf).map_err(|_| "download_failed".to_owned())?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_FILE_BYTES {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err("too_large".into());
        }
        file.write_all(&buf[..n]).map_err(|_| "io_error".to_owned())?;
    }
    file.flush().map_err(|_| "io_error".to_owned())?;
    drop(file);
    if total == 0 {
        let _ = fs::remove_file(&part);
        return Err("empty".into());
    }
    fs::rename(&part, dest).map_err(|_| "io_error".to_owned())
}

/// Blocking install of one repo; returns a short outcome code.
pub fn install(repo: &str, cache: &Path, base_url: &str, cancel: &AtomicBool) -> Result<(), String> {
    let files = files_for(repo).ok_or("unknown_model")?;
    let dir = snapshot_dir(cache, repo);
    fs::create_dir_all(&dir).map_err(|_| "io_error".to_owned())?;
    for name in files {
        let dest = dir.join(name);
        if dest.is_file() {
            continue;
        }
        download(&format!("{base_url}/{repo}/resolve/main/{name}"), &dest, cancel)?;
    }
    Ok(())
}

pub fn start(state: &InstallState, repo: String, cache: PathBuf) -> bool {
    if state.running.swap(true, Ordering::SeqCst) {
        return false;
    }
    state.cancel.store(false, Ordering::SeqCst);
    if let Ok(mut last) = state.last.lock() {
        last.clear();
    }
    let st = state.clone();
    std::thread::Builder::new()
        .name("kira-model-install".into())
        .spawn(move || {
            let result = install(&repo, &cache, "https://huggingface.co", &st.cancel);
            let code = match result {
                Ok(()) => "completed".to_owned(),
                Err(e) if e == "cancelled" => "cancelled".to_owned(),
                Err(_) => "failed".to_owned(),
            };
            if let Ok(mut last) = st.last.lock() {
                *last = code;
            }
            st.running.store(false, Ordering::SeqCst);
        })
        .map(|_| true)
        .unwrap_or_else(|_| {
            state.running.store(false, Ordering::SeqCst);
            false
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_hf_hosts_pass() {
        assert!(allowed_url("https://huggingface.co/a/b"));
        assert!(allowed_url("https://cas-bridge.xethub.hf.co/x"));
        assert!(!allowed_url("http://huggingface.co/a"));
        assert!(!allowed_url("https://evilhuggingface.co/a"));
        assert!(!allowed_url("https://huggingface.co@evil.com/a"));
        assert!(!allowed_url("https://127.0.0.1/a"));
    }

    #[test]
    fn unknown_repo_is_refused_and_layout_matches_resolver() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(install("x/y", d.path(), "https://huggingface.co", &AtomicBool::new(false)), Err("unknown_model".into()));
        assert!(snapshot_dir(d.path(), INT8_REPO).ends_with("models--SajjadMajdi--shenava-koochik-fa-int8/snapshots/main-kira"));
    }

    #[test]
    fn cancel_before_start_downloads_nothing() {
        let d = tempfile::tempdir().unwrap();
        let r = install(INT8_REPO, d.path(), "http://127.0.0.1:9", &AtomicBool::new(true));
        assert!(r.is_err());
    }
}
