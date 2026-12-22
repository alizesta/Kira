//! Reader for `kira_mcp.json` (port of `kira/mcp/config.py`). The file is written ONLY by the user:
//! no tool may register a server or an agent. Secrets are never stored in it; header and token
//! values are the NAMES of environment variables that the transport reads at call time.
//!
//! A broken file never panics and never half-applies: it yields an empty config plus an error text.
//! Stricter than the Python original: a file over 256 KiB is refused, environment variable names
//! must be plain identifiers, and an address may not embed `user:password@`.
use serde_json::{Map, Value};
use std::collections::btree_map::Entry;
use std::collections::BTreeMap;
use url::Url;

pub const FILE_NAME: &str = "kira_mcp.json";
pub const MAX_SERVERS: usize = 12;
pub const MAX_AGENTS: usize = 8;
const MAX_FILE_BYTES: usize = 256 * 1024;
const MAX_ARGS: usize = 40;
const MAX_KEYWORDS: usize = 12;
const MAX_KEYWORD_CHARS: usize = 40;
const MAX_NAME_CHARS: usize = 32;

/// How dangerous a tool is. Unknown or missing means `Sensitive` (the safest choice).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Level {
    Read = 1,
    Action = 2,
    Sensitive = 3,
}

impl Level {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_lowercase().as_str() {
            "read" => Some(Self::Read),
            "action" => Some(Self::Action),
            "sensitive" => Some(Self::Sensitive),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Transport {
    Stdio {
        command: String,
        args: Vec<String>,
        /// Extra variables written in the file; nothing else of Kira's environment is passed on.
        env: BTreeMap<String, String>,
        cwd: Option<String>,
    },
    Http {
        url: String,
        /// header name -> NAME of the environment variable that holds its value.
        headers_env: BTreeMap<String, String>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerConfig {
    pub name: String,
    pub transport: Transport,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    pub levels: BTreeMap<String, Level>,
    pub default_level: Level,
    pub timeout_secs: u64,
    pub max_tools: usize,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AgentConfig {
    pub name: String,
    pub url: String,
    pub token_env: String,
    pub timeout_secs: u64,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct McpConfig {
    pub servers: BTreeMap<String, ServerConfig>,
    pub agents: BTreeMap<String, AgentConfig>,
    /// Empty when the file is fine (or absent). Joined with `; ` when several problems exist.
    pub error: String,
}

/// Lowercase `[a-z0-9_-]` identifier, at most 32 characters; anything else becomes `-`.
pub fn safe_name(raw: &str) -> String {
    let lowered = raw.trim().to_lowercase();
    let mut out = String::new();
    let mut in_run = false;
    for c in lowered.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
            out.push(c);
            in_run = false;
        } else if !in_run {
            out.push('-');
            in_run = true;
        }
    }
    out.trim_matches('-').chars().take(MAX_NAME_CHARS).collect()
}

/// True for a plain environment variable name (`[A-Za-z_][A-Za-z0-9_]*`, at most 128 characters).
pub fn is_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    name.len() <= 128 && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn clean_text(raw: &Map<String, Value>, key: &str) -> String {
    raw.get(key)
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}

fn clamped(value: Option<&Value>, lo: i64, hi: i64, default: i64) -> i64 {
    let parsed = match value {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    parsed.map_or(default, |v| v.clamp(lo, hi))
}

fn words(value: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(text_of)
        .map(|w| w.trim().chars().take(MAX_KEYWORD_CHARS).collect::<String>())
        .filter(|w| !w.is_empty())
        .take(MAX_KEYWORDS)
        .collect()
}

fn string_list(value: Option<&Value>, limit: usize) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(text_of).take(limit).collect(),
        _ => Vec::new(),
    }
}

fn string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    match value {
        Some(Value::Object(map)) => map
            .iter()
            .filter_map(|(k, v)| text_of(v).map(|v| (k.clone(), v)))
            .collect(),
        _ => BTreeMap::new(),
    }
}

/// `http(s)` address with a host and without embedded credentials.
fn http_address(raw: &str) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let ok = matches!(url.scheme(), "http" | "https")
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none();
    ok.then_some(url)
}

fn env_names_only(
    map: BTreeMap<String, String>,
    what: &str,
    notes: &mut Vec<String>,
) -> BTreeMap<String, String> {
    map.into_iter()
        .filter(|(k, v)| {
            let ok = !k.trim().is_empty() && (what != "headers_env" || is_env_name(v));
            if !ok {
                notes.push(format!(
                    "{what}: ignored entry '{}'",
                    k.chars().take(40).collect::<String>()
                ));
            }
            ok
        })
        .collect()
}

fn server(name: &str, raw: &Value, notes: &mut Vec<String>) -> Option<ServerConfig> {
    let raw = raw.as_object()?;
    if raw.get("enabled") == Some(&Value::Bool(false)) {
        return None;
    }
    let command = clean_text(raw, "command");
    let url = clean_text(raw, "url");
    if command.is_empty() == url.is_empty() {
        return None; // exactly one transport
    }
    let transport = if url.is_empty() {
        let env: BTreeMap<String, String> = string_map(raw.get("env"))
            .into_iter()
            .filter(|(k, _)| is_env_name(k))
            .collect();
        let cwd = clean_text(raw, "cwd");
        Transport::Stdio {
            command,
            args: string_list(raw.get("args"), MAX_ARGS),
            env,
            cwd: (!cwd.is_empty()).then_some(cwd),
        }
    } else {
        let parsed = http_address(&url)?;
        Transport::Http {
            url: parsed.to_string(),
            headers_env: env_names_only(string_map(raw.get("headers_env")), "headers_env", notes),
        }
    };
    let levels = match raw.get("levels") {
        Some(Value::Object(map)) => map
            .iter()
            .filter_map(|(tool, v)| Some((tool.clone(), Level::parse(v.as_str()?)?)))
            .collect(),
        _ => BTreeMap::new(),
    };
    let default_level = raw
        .get("default_level")
        .and_then(Value::as_str)
        .and_then(Level::parse)
        .unwrap_or(Level::Sensitive);
    Some(ServerConfig {
        name: name.to_owned(),
        transport,
        allow: string_list(raw.get("allow"), usize::MAX),
        deny: string_list(raw.get("deny"), usize::MAX),
        levels,
        default_level,
        timeout_secs: clamped(raw.get("timeout"), 3, 120, 30) as u64,
        max_tools: clamped(raw.get("max_tools"), 1, 40, 20) as usize,
        keywords: words(raw.get("keywords")),
    })
}

fn agent(name: &str, raw: &Value) -> Option<AgentConfig> {
    let raw = raw.as_object()?;
    if raw.get("enabled") == Some(&Value::Bool(false)) {
        return None;
    }
    let address = clean_text(raw, "url");
    let parsed = http_address(address.trim_end_matches('/'))?;
    let token_env = clean_text(raw, "token_env");
    if !token_env.is_empty() && !is_env_name(&token_env) {
        return None;
    }
    Some(AgentConfig {
        name: name.to_owned(),
        url: parsed.as_str().trim_end_matches('/').to_owned(),
        token_env,
        timeout_secs: clamped(raw.get("timeout"), 3, 60, 15) as u64,
        keywords: words(raw.get("keywords")),
    })
}

fn push_error(error: &mut String, message: String) {
    if !error.is_empty() {
        error.push_str("; ");
    }
    error.push_str(&message);
}

fn insert_unique<T>(
    map: &mut BTreeMap<String, T>,
    key: String,
    cfg: T,
    what: &str,
    error: &mut String,
) {
    match map.entry(key) {
        Entry::Occupied(e) => push_error(
            error,
            format!("duplicate {what} name after normalization: {}", e.key()),
        ),
        Entry::Vacant(e) => {
            e.insert(cfg);
        }
    }
}

/// Parses the text of `kira_mcp.json`. When there are more entries than the limits allow, the
/// first ones in key order are used.
pub fn parse(text: &str) -> McpConfig {
    let mut out = McpConfig::default();
    if text.len() > MAX_FILE_BYTES {
        out.error = format!(
            "{FILE_NAME}: file is larger than {} KiB",
            MAX_FILE_BYTES / 1024
        );
        return out;
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let data: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => {
            out.error = format!("{FILE_NAME}: not valid JSON");
            return out;
        }
    };
    let Some(root) = data.as_object() else {
        out.error = format!("{FILE_NAME}: top level must be an object");
        return out;
    };
    let mut notes = Vec::new();
    if let Some(Value::Object(servers)) = root.get("servers") {
        for (raw_name, raw) in servers.iter().take(MAX_SERVERS) {
            let key = safe_name(raw_name);
            if key.is_empty() {
                continue;
            }
            let Some(cfg) = server(&key, raw, &mut notes) else {
                continue;
            };
            insert_unique(&mut out.servers, key, cfg, "server", &mut out.error);
        }
    }
    if let Some(Value::Object(agents)) = root.get("agents") {
        for (raw_name, raw) in agents.iter().take(MAX_AGENTS) {
            let key = safe_name(raw_name);
            if key.is_empty() {
                continue;
            }
            let Some(cfg) = agent(&key, raw) else {
                continue;
            };
            insert_unique(&mut out.agents, key, cfg, "agent", &mut out.error);
        }
    }
    for note in notes {
        push_error(&mut out.error, note);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
      "servers": {
        "Notes": {"command": "npx", "args": ["-y", "some-mcp-server"], "env": {"NAME": "value"},
                  "levels": {"search": "read", "delete": "ACTION", "bad": "root"},
                  "timeout": 500, "max_tools": 0, "keywords": ["notes", "  ", "x"]},
        "remote": {"url": "https://example.com/mcp", "headers_env": {"Authorization": "MCP_TOKEN"}}
      },
      "agents": {"helper": {"url": "http://127.0.0.1:8765/", "token_env": "HELPER_TOKEN", "timeout": 1}}
    }"#;

    #[test]
    fn a_normal_file_is_read_with_clamped_limits() {
        let cfg = parse(SAMPLE);
        assert_eq!(cfg.error, "");
        let notes = &cfg.servers["notes"];
        assert_eq!(notes.timeout_secs, 120);
        assert_eq!(notes.max_tools, 1);
        assert_eq!(notes.default_level, Level::Sensitive);
        assert_eq!(notes.levels.len(), 2);
        assert_eq!(notes.levels["delete"], Level::Action);
        assert_eq!(notes.keywords, vec!["notes".to_string(), "x".to_string()]);
        match &notes.transport {
            Transport::Stdio {
                command,
                args,
                env,
                cwd,
            } => {
                assert_eq!(command, "npx");
                assert_eq!(args, &["-y", "some-mcp-server"]);
                assert_eq!(env["NAME"], "value");
                assert_eq!(*cwd, None);
            }
            Transport::Http { .. } => panic!("expected stdio"),
        }
        match &cfg.servers["remote"].transport {
            Transport::Http { url, headers_env } => {
                assert_eq!(url, "https://example.com/mcp");
                assert_eq!(headers_env["Authorization"], "MCP_TOKEN");
            }
            Transport::Stdio { .. } => panic!("expected http"),
        }
        let helper = &cfg.agents["helper"];
        assert_eq!(helper.url, "http://127.0.0.1:8765");
        assert_eq!(helper.timeout_secs, 3);
    }

    #[test]
    fn exactly_one_transport_and_enabled_switch() {
        let cfg = parse(
            r#"{"servers": {
              "both": {"command": "a", "url": "https://x.example/"},
              "none": {},
              "off": {"command": "a", "enabled": false},
              "on": {"command": "a", "enabled": "no"},
              "ftp": {"url": "ftp://x.example/"},
              "creds": {"url": "https://u:p@x.example/"},
              "user": {"url": "https://u@x.example/"},
              "nohost": {"url": "https://"}
            }}"#,
        );
        let names: Vec<&str> = cfg.servers.keys().map(String::as_str).collect();
        assert_eq!(names, vec!["on"]);
    }

    #[test]
    fn names_are_normalized_and_collisions_reported() {
        assert_eq!(safe_name("  My Server!! v2 "), "my-server-v2");
        assert_eq!(safe_name("!!!"), "");
        assert_eq!(safe_name(&"a".repeat(80)).len(), 32);
        let cfg = parse(r#"{"servers": {"A B": {"command": "x"}, "a-b": {"command": "y"}}}"#);
        assert_eq!(cfg.servers.len(), 1);
        assert!(cfg.error.contains("duplicate server name"));
    }

    #[test]
    fn limits_on_the_number_of_entries() {
        let servers: Vec<String> = (0..20)
            .map(|i| format!(r#""s{i:02}": {{"command": "x"}}"#))
            .collect();
        let cfg = parse(&format!(r#"{{"servers": {{{}}}}}"#, servers.join(",")));
        assert_eq!(cfg.servers.len(), MAX_SERVERS);
    }

    #[test]
    fn broken_files_never_panic_and_yield_an_empty_config() {
        for text in ["", "{", "[]", "null", "\"x\"", "{\"servers\": 5}"] {
            let cfg = parse(text);
            assert!(cfg.servers.is_empty() && cfg.agents.is_empty(), "{text}");
        }
        assert!(parse("[]").error.contains("top level"));
        assert!(parse("{").error.contains("not valid JSON"));
        assert!(parse(&" ".repeat(MAX_FILE_BYTES + 1))
            .error
            .contains("larger"));
        // A BOM written by Windows editors is accepted.
        assert_eq!(
            parse("\u{feff}{\"servers\": {\"a\": {\"command\": \"x\"}}}")
                .servers
                .len(),
            1
        );
    }

    #[test]
    fn secret_references_must_be_plain_environment_names() {
        let cfg = parse(
            r#"{"servers": {"r": {"url": "https://x.example/mcp",
                 "headers_env": {"Authorization": "MCP_TOKEN", "X-Leak": "sk-live-abc 123"}}},
               "agents": {"bad": {"url": "https://x.example", "token_env": "has space"}}}"#,
        );
        match &cfg.servers["r"].transport {
            Transport::Http { headers_env, .. } => {
                assert_eq!(headers_env.len(), 1);
                assert!(headers_env.contains_key("Authorization"));
            }
            Transport::Stdio { .. } => panic!("expected http"),
        }
        assert!(cfg.error.contains("headers_env: ignored entry 'X-Leak'"));
        assert!(!cfg.error.contains("sk-live"));
        assert!(cfg.agents.is_empty());
    }

    #[test]
    fn env_names() {
        for ok in ["PATH", "_x", "A1_b"] {
            assert!(is_env_name(ok), "{ok}");
        }
        for bad in ["", "1A", "A B", "A=B", "A-B", "é"] {
            assert!(!is_env_name(bad), "{bad}");
        }
        let cfg =
            parse(r#"{"servers": {"s": {"command": "x", "env": {"GOOD": "1", "bad name": "2"}}}}"#);
        match &cfg.servers["s"].transport {
            Transport::Stdio { env, .. } => {
                assert_eq!(env.keys().collect::<Vec<_>>(), vec!["GOOD"])
            }
            Transport::Http { .. } => panic!("expected stdio"),
        }
    }
}
