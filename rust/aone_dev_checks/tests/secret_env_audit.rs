//! SEC-022 audit: production code must not read secret-like environment variables, and every
//! child process must start from a cleared or allowlisted environment, so a provider key can
//! never reach a child process or an implicit fallback. Test modules are excluded.
use regex::Regex;
use std::path::{Path, PathBuf};

/// Environment names that look secret-like but hold no secret (a file path).
/// `GOOGLE_APPLICATION_CREDENTIALS` and `KIRA_ASR_TOKENS` contain paths to credential/token
/// files, not the credential value itself; the files are read by their owning libraries.
const ENV_NAME_ALLOWLIST: &[&str] = &["KIRA_ASR_TOKENS", "GOOGLE_APPLICATION_CREDENTIALS"];

fn production_part(text: &str) -> &str {
    text.split("#[cfg(test)]").next().unwrap_or(text)
}

fn secret_env_reads(text: &str) -> Vec<String> {
    let reads = Regex::new(r#"env::var(?:_os)?\(\s*"([A-Za-z0-9_]+)""#).unwrap();
    let secretish = Regex::new(r"(?i)KEY|TOKEN|SECRET|PASSWORD|CREDENTIAL").unwrap();
    reads
        .captures_iter(production_part(text))
        .map(|capture| capture[1].to_owned())
        .filter(|name| secretish.is_match(name) && !ENV_NAME_ALLOWLIST.contains(&name.as_str()))
        .collect()
}

fn spawns_without_env_guard(text: &str) -> bool {
    let production = production_part(text);
    production.contains("Command::new(")
        && !production.contains("env_clear()")
        && !production.contains("allowed_environment(")
}

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if !matches!(name.as_str(), "target" | "tests" | "aone_dev_checks") {
                rust_sources(&path, out);
            }
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

#[test]
fn detectors_flag_known_bad_patterns() {
    assert_eq!(secret_env_reads(r#"let k = std::env::var("GEMINI_API_KEY");"#), ["GEMINI_API_KEY"]);
    assert_eq!(secret_env_reads(r#"env::var_os("MY_TOKEN")"#), ["MY_TOKEN"]);
    assert!(secret_env_reads(r#"env::var_os("KIRA_ASR_TOKENS")"#).is_empty());
    assert!(secret_env_reads("#[cfg(test)]\nmod t { fn f() { env::var(\"X_API_KEY\"); } }").is_empty());
    assert!(spawns_without_env_guard("let c = Command::new(path).spawn();"));
    assert!(!spawns_without_env_guard("Command::new(p).env_clear().spawn();"));
    assert!(!spawns_without_env_guard("cmd.envs(allowed_environment(|k| e(k))); Command::new(p);"));
}

#[test]
fn production_code_has_no_secret_environment_reads_and_no_unguarded_child_processes() {
    let rust_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    rust_sources(&rust_dir, &mut files);
    assert!(files.len() > 50, "audit must actually scan the workspace");
    let mut violations = Vec::new();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        for name in secret_env_reads(&text) {
            violations.push(format!("{}: reads secret-like environment variable {name}", file.display()));
        }
        if spawns_without_env_guard(&text) {
            violations.push(format!("{}: spawns a process without env_clear() or an allowlist", file.display()));
        }
    }
    assert!(violations.is_empty(), "{violations:#?}");
}
