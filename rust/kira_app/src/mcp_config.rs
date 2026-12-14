//! MCP configuration schema and parser (KRP-024). The Host owns file access; this module owns the
//! validated, transport-neutral configuration model. Secret values are never stored here: server
//! env entries, header values and agent tokens contain environment-variable names only. The Host
//! resolves those names at process/request time.
//!
//! A missing file is normal (feature unused). A broken file never panics; it yields an empty, fail-closed
//! configuration plus an `error` string. Deliberate tightenings over the Python reader: a structurally
//! broken file enables nothing (Python kept the entries parsed before the error), the file is bounded to
//! 1 MiB, and `Debug` output never prints `env` values.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fmt;

pub const FILE_NAME: &str = "kira_mcp.json";
pub const MAX_SERVERS: usize = 12;
pub const MAX_AGENTS: usize = 8;
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Tool risk levels: `read` < `action` < `sensitive`. Unknown or missing means SENSITIVE.
pub const LEVEL_READ: u8 = 1;
pub const LEVEL_ACTION: u8 = 2;
pub const LEVEL_SENSITIVE: u8 = 3;

fn level(name: &str) -> Option<u8> {
    match name {
        "read" => Some(LEVEL_READ),
        "action" => Some(LEVEL_ACTION),
        "sensitive" => Some(LEVEL_SENSITIVE),
        _ => None,
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ServerConfig {
    pub name: String,
    /// Exactly one of `command` (stdio) and `url` (http) is non-empty.
    pub command: String,
    pub url: String,
    pub args: Vec<String>,
    /// Child environment key -> NAME of the host environment variable holding the value.
    pub env: BTreeMap<String, String>,
    pub cwd: String,
    /// header name -> NAME of the environment variable holding the value.
    pub headers_env: BTreeMap<String, String>,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    pub levels: BTreeMap<String, u8>,
    pub default_level: u8,
    pub timeout_secs: u32,
    pub max_tools: u32,
    pub keywords: Vec<String>,
}

impl fmt::Debug for ServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerConfig")
            .field("name", &self.name)
            .field("command", &self.command)
            .field("url", &self.url)
            .field("env_keys", &self.env.keys().collect::<Vec<_>>())
            .field("headers_env", &self.headers_env)
            .field("default_level", &self.default_level)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentConfig {
    pub name: String,
    pub url: String,
    /// NAME of the environment variable holding the bearer token.
    pub token_env: String,
    pub timeout_secs: u32,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct McpConfig {
    pub servers: BTreeMap<String, ServerConfig>,
    pub agents: BTreeMap<String, AgentConfig>,
    pub error: String,
}

/// Lower-case, runs of anything outside `[a-z0-9_-]` become one `-`, trimmed, at most 32 characters.
pub fn safe_name(name: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
            if pending_dash {
                out.push('-');
                pending_dash = false;
            }
            out.push(c);
        } else {
            pending_dash = true;
        }
    }
    if pending_dash {
        out.push('-');
    }
    out.trim_matches('-').chars().take(32).collect()
}

/// Python `str(v)` for a JSON value: strings as-is, everything else its JSON text.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Python `str(raw.get(k) or "")`: missing, null, false, 0 and "" are all empty.
fn text_or_empty(raw: &Map<String, Value>, key: &str) -> String {
    match raw.get(key) {
        None | Some(Value::Null) | Some(Value::Bool(false)) => String::new(),
        Some(Value::String(s)) => s.trim().to_owned(),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => String::new(),
        Some(other) => text(other).trim().to_owned(),
    }
}

fn clamped_int(v: Option<&Value>, lo: i64, hi: i64, default: u32) -> u32 {
    let n = match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::Bool(b)) => Some(i64::from(*b)),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    n.map_or(default, |n| n.clamp(lo, hi) as u32)
}

fn words(v: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(a)) = v else {
        return vec![];
    };
    a.iter()
        .map(|w| text(w).trim().chars().take(40).collect::<String>())
        .filter(|w| !w.trim().is_empty())
        .take(12)
        .collect()
}

fn strings(v: Option<&Value>, limit: usize) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().map(text).take(limit).collect(),
        _ => vec![],
    }
}

fn string_map(v: Option<&Value>) -> BTreeMap<String, String> {
    match v {
        Some(Value::Object(m)) => m.iter().map(|(k, v)| (k.clone(), text(v))).collect(),
        _ => BTreeMap::new(),
    }
}

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c == '_' || c.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// The config stores environment-variable names, never the values passed to a child process.
fn environment_references(v: Option<&Value>) -> Option<BTreeMap<String, String>> {
    match v {
        None | Some(Value::Null) => Some(BTreeMap::new()),
        Some(Value::Object(values)) => {
            let mut out = BTreeMap::new();
            for (key, value) in values {
                let source = value.as_str()?.trim();
                if !valid_env_name(key) || !valid_env_name(source) {
                    return None;
                }
                out.insert(key.clone(), source.to_owned());
            }
            Some(out)
        }
        _ => None,
    }
}

fn named_environment_map(v: Option<&Value>) -> Option<BTreeMap<String, String>> {
    match v {
        None | Some(Value::Null) => Some(BTreeMap::new()),
        Some(Value::Object(values)) => {
            let mut out = BTreeMap::new();
            for (key, value) in values {
                let source = value.as_str()?.trim();
                if !valid_env_name(source) {
                    return None;
                }
                out.insert(key.clone(), source.to_owned());
            }
            Some(out)
        }
        _ => None,
    }
}

fn is_http(url: &str) -> bool {
    let low = url.to_ascii_lowercase();
    low.starts_with("http://") || low.starts_with("https://")
}

fn disabled(raw: &Map<String, Value>) -> bool {
    matches!(raw.get("enabled"), Some(Value::Bool(false)))
}

fn server(name: &str, raw: &Value) -> Option<ServerConfig> {
    let raw = raw.as_object()?;
    if disabled(raw) {
        return None;
    }
    let (command, url) = (text_or_empty(raw, "command"), text_or_empty(raw, "url"));
    if command.is_empty() == url.is_empty() {
        return None; // exactly one transport
    }
    if !url.is_empty() && !is_http(&url) {
        return None;
    }
    let env = environment_references(raw.get("env"))?;
    let levels = match raw.get("levels") {
        Some(Value::Object(m)) => m
            .iter()
            .filter_map(|(k, v)| level(&text(v).to_lowercase()).map(|l| (k.clone(), l)))
            .collect(),
        _ => BTreeMap::new(),
    };
    let default_level = raw
        .get("default_level")
        .map(|v| text(v).to_lowercase())
        .and_then(|s| level(&s))
        .unwrap_or(LEVEL_SENSITIVE);
    Some(ServerConfig {
        name: name.to_owned(),
        command,
        url,
        args: strings(raw.get("args"), 40),
        env,
        cwd: text_or_empty(raw, "cwd"),
        headers_env: named_environment_map(raw.get("headers_env"))?,
        allow: strings(raw.get("allow"), usize::MAX),
        deny: strings(raw.get("deny"), usize::MAX),
        levels,
        default_level,
        timeout_secs: clamped_int(raw.get("timeout"), 3, 120, 30),
        max_tools: clamped_int(raw.get("max_tools"), 1, 40, 20),
        keywords: words(raw.get("keywords")),
    })
}

fn agent(name: &str, raw: &Value) -> Option<AgentConfig> {
    let raw = raw.as_object()?;
    if disabled(raw) {
        return None;
    }
    let url = text_or_empty(raw, "url").trim_end_matches('/').to_owned();
    if !is_http(&url) {
        return None;
    }
    let token_env = text_or_empty(raw, "token_env");
    if !token_env.is_empty() && !valid_env_name(&token_env) {
        return None;
    }
    Some(AgentConfig {
        name: name.to_owned(),
        url,
        token_env,
        timeout_secs: clamped_int(raw.get("timeout"), 3, 60, 15),
        keywords: words(raw.get("keywords")),
    })
}

fn push_error(out: &mut McpConfig, msg: String) {
    if !out.error.is_empty() {
        out.error.push_str("; ");
    }
    out.error.push_str(&msg);
}

fn fail_closed(error: String) -> McpConfig {
    McpConfig {
        error: format!("{FILE_NAME}: {error}"),
        ..Default::default()
    }
}

/// Is a section falsy (missing/null/empty) as Python's `data.get(k) or {}` would treat it?
fn section<'a>(data: &'a Map<String, Value>, key: &str) -> Result<Option<&'a Map<String, Value>>, String> {
    match data.get(key) {
        None | Some(Value::Null) | Some(Value::Bool(false)) => Ok(None),
        Some(Value::Object(m)) => Ok(Some(m)),
        Some(Value::Array(a)) if a.is_empty() => Ok(None),
        Some(Value::String(s)) if s.is_empty() => Ok(None),
        Some(_) => Err(format!("{key} must be an object")),
    }
}

/// Parse the JSON text of `kira_mcp.json`. Never panics.
pub fn parse(text: &str) -> McpConfig {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let data = match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(m)) => m,
        Ok(_) => return fail_closed("top level must be an object".into()),
        Err(_) => return fail_closed("invalid JSON".into()),
    };
    let (servers, agents) = match (section(&data, "servers"), section(&data, "agents")) {
        (Ok(s), Ok(a)) => (s, a),
        (Err(e), _) | (_, Err(e)) => return fail_closed(e),
    };
    let mut out = McpConfig::default();
    for (name, raw) in servers.into_iter().flatten().take(MAX_SERVERS) {
        let key = safe_name(name);
        if key.is_empty() {
            continue;
        }
        if raw.as_object().is_some_and(|object| {
            environment_references(object.get("env")).is_none()
                || named_environment_map(object.get("headers_env")).is_none()
        }) {
            push_error(
                &mut out,
                format!("server {key} has invalid environment mapping; values must be environment variable names"),
            );
            continue;
        }
        let Some(cfg) = server(&key, raw) else {
            continue;
        };
        if out.servers.contains_key(&key) {
            push_error(&mut out, format!("duplicate server name after normalization: {key}"));
            continue;
        }
        out.servers.insert(key, cfg);
    }
    for (name, raw) in agents.into_iter().flatten().take(MAX_AGENTS) {
        let key = safe_name(name);
        if key.is_empty() {
            continue;
        }
        if raw.as_object().is_some_and(|object| {
            let token = text_or_empty(object, "token_env");
            !token.is_empty() && !valid_env_name(&token)
        }) {
            push_error(
                &mut out,
                format!("agent {key} has invalid token_env; expected an environment variable name"),
            );
            continue;
        }
        let Some(cfg) = agent(&key, raw) else {
            continue;
        };
        if out.agents.contains_key(&key) {
            push_error(&mut out, format!("duplicate agent name after normalization: {key}"));
            continue;
        }
        out.agents.insert(key, cfg);
    }
    out
}

