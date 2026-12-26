use aone_host::mcp_config_store::load;
use aone_app::mcp_config::*;
use serde_json::json;

fn parse_v(v: serde_json::Value) -> McpConfig {
    parse(&v.to_string())
}

#[test]
fn a_full_example_parses_into_typed_config() {
    let c = parse_v(json!({
        "servers": {
            "Notes": {"command": " npx ", "args": ["-y", "srv", 3], "env": {"NAME": "MCP_SERVER_NAME", "N": "MCP_SERVER_N"},
                      "cwd": "C:/x", "allow": ["a"], "deny": ["b"], "levels": {"search": "READ", "w": "Action", "bad": "root"},
                      "default_level": "action", "timeout": "45", "max_tools": 99, "keywords": ["notes", "  ", "x".repeat(50)]},
            "remote": {"url": "https://example.com/mcp", "headers_env": {"Authorization": "TOKEN_VAR"}}
        },
        "agents": {"helper": {"url": "http://127.0.0.1:8765/", "token_env": "T", "timeout": 5, "keywords": ["h"]}}
    }));
    assert_eq!(c.error, "");
    let n = &c.servers["notes"];
    assert_eq!((n.command.as_str(), n.url.as_str()), ("npx", ""));
    assert_eq!(n.args, vec!["-y", "srv", "3"]);
    assert_eq!(n.env["NAME"], "MCP_SERVER_NAME");
    assert_eq!(n.env["N"], "MCP_SERVER_N");
    assert_eq!(n.levels.len(), 2);
    assert_eq!((n.levels["search"], n.levels["w"]), (LEVEL_READ, LEVEL_ACTION));
    assert_eq!(n.default_level, LEVEL_ACTION);
    assert_eq!((n.timeout_secs, n.max_tools), (45, 40));
    assert_eq!(n.keywords, vec!["notes".to_owned(), "x".repeat(40)]);
    let r = &c.servers["remote"];
    assert_eq!(r.headers_env["Authorization"], "TOKEN_VAR");
    assert_eq!((r.timeout_secs, r.max_tools, r.default_level), (30, 20, LEVEL_SENSITIVE));
    let a = &c.agents["helper"];
    assert_eq!((a.url.as_str(), a.token_env.as_str(), a.timeout_secs), ("http://127.0.0.1:8765", "T", 5));
}


#[test]
fn server_env_accepts_variable_names_but_rejects_literal_values() {
    let valid = parse_v(json!({"servers": {
        "valid": {"command": "server", "env": {"API_KEY": "KIRA_MCP_API_KEY"}}
    }}));
    assert_eq!(valid.servers["valid"].env["API_KEY"], "KIRA_MCP_API_KEY");

    let invalid = parse_v(json!({"servers": {
        "literal": {"command": "server", "env": {"API_KEY": "sk-live-secret-value"}}
    }}));
    assert!(invalid.servers.is_empty(), "literal secret values must not enter the runtime config");
    assert!(invalid.error.contains("invalid environment mapping"), "{}", invalid.error);
}

#[test]
fn header_and_agent_secret_fields_reject_literal_values() {
    let invalid_header = parse_v(json!({"servers": {
        "remote": {
            "url": "https://example.com/mcp",
            "headers_env": {"Authorization": "Bearer sk-live-secret"}
        }
    }}));
    assert!(invalid_header.servers.is_empty());
    assert!(invalid_header.error.contains("invalid environment mapping"));

    let invalid_token = parse_v(json!({"agents": {
        "helper": {"url": "https://example.com", "token_env": "sk-live-secret"}
    }}));
    assert!(invalid_token.agents.is_empty());
    assert!(invalid_token.error.contains("invalid token_env"));
}

#[test]
fn exactly_one_transport_a_real_scheme_and_enabled_are_required() {
    let c = parse_v(json!({"servers": {
        "both": {"command": "a", "url": "https://x"},
        "none": {},
        "ftp": {"url": "ftp://x"},
        "file": {"url": "file:///etc/passwd"},
        "off": {"command": "a", "enabled": false},
        "upper": {"url": "HTTPS://x.example"},
        "notobj": 5,
        "ok": {"command": "a", "enabled": true}
    }}));
    let names: Vec<_> = c.servers.keys().cloned().collect();
    assert_eq!(names, vec!["ok", "upper"]);
    let c = parse_v(json!({"agents": {"a": {"url": "ssh://x"}, "b": {"url": ""}, "c": {"url": "http://h", "enabled": false}}}));
    assert!(c.agents.is_empty());
}

#[test]
fn unknown_levels_are_sensitive_and_numbers_are_clamped_or_defaulted() {
    let c = parse_v(json!({"servers": {
        "a": {"command": "x", "default_level": "root", "timeout": 1, "max_tools": 0},
        "b": {"command": "x", "timeout": 9999, "max_tools": "7"},
        "c": {"command": "x", "timeout": "soon", "max_tools": 3.9},
        "d": {"command": "x", "timeout": true},
    }}));
    assert_eq!(c.servers["a"].default_level, LEVEL_SENSITIVE);
    assert_eq!((c.servers["a"].timeout_secs, c.servers["a"].max_tools), (3, 1));
    assert_eq!((c.servers["b"].timeout_secs, c.servers["b"].max_tools), (120, 7));
    assert_eq!((c.servers["c"].timeout_secs, c.servers["c"].max_tools), (30, 3));
    assert_eq!(c.servers["d"].timeout_secs, 3); // True is 1, clamped up to the minimum
}

#[test]
fn names_normalise_and_collisions_are_reported_not_merged() {
    assert_eq!(safe_name("  My Server!! v2 "), "my-server-v2");
    assert_eq!(safe_name("---"), "");
    assert_eq!(safe_name(&"a".repeat(40)).len(), 32);
    assert_eq!(safe_name("a_b-c"), "a_b-c");
    let c = parse_v(json!({"servers": {"A B": {"command": "x"}, "a-b": {"command": "y"}, "!!": {"command": "z"}}}));
    assert_eq!(c.servers.len(), 1);
    assert!(c.error.contains("duplicate server name after normalization: a-b"), "{}", c.error);
}

#[test]
fn entry_counts_are_capped() {
    let servers: serde_json::Map<String, serde_json::Value> =
        (0..20).map(|i| (format!("s{i:02}"), json!({"command": "x"}))).collect();
    let agents: serde_json::Map<String, serde_json::Value> =
        (0..20).map(|i| (format!("a{i:02}"), json!({"url": "http://h"}))).collect();
    let c = parse_v(json!({"servers": servers, "agents": agents}));
    assert_eq!((c.servers.len(), c.agents.len()), (MAX_SERVERS, MAX_AGENTS));
    let many_args: Vec<String> = (0..100).map(|i| i.to_string()).collect();
    let c = parse_v(json!({"servers": {"s": {"command": "x", "args": many_args}}}));
    assert_eq!(c.servers["s"].args.len(), 40);
}

#[test]
fn a_broken_file_never_panics_and_enables_nothing() {
    for bad in ["", "{not json", "[1,2]", "\"x\"", "null"] {
        let c = parse(bad);
        assert!(c.servers.is_empty() && c.agents.is_empty() && !c.error.is_empty(), "{bad:?}");
    }
    // a structurally wrong section drops everything, including earlier valid entries
    let c = parse_v(json!({"servers": {"ok": {"command": "x"}}, "agents": ["not", "an", "object"]}));
    assert!(c.servers.is_empty() && c.error.contains("agents must be an object"), "{}", c.error);
    // falsy sections are fine, like Python's `or {}`
    let c = parse_v(json!({"servers": null, "agents": []}));
    assert_eq!(c, McpConfig::default());
    assert_eq!(parse("{}"), McpConfig::default());
}

#[test]
fn a_utf8_bom_is_accepted() {
    let c = parse("\u{feff}{\"servers\": {\"a\": {\"command\": \"x\"}}}");
    assert_eq!(c.servers.len(), 1);
}

#[test]
fn load_handles_missing_oversized_and_non_utf8_files() {
    let dir = std::env::temp_dir().join(format!("aone-mcp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(load(&dir), McpConfig::default()); // missing file is normal
    let p = dir.join(FILE_NAME);
    std::fs::write(&p, json!({"servers": {"a": {"command": "x"}}}).to_string()).unwrap();
    assert_eq!(load(&dir).servers.len(), 1);
    std::fs::write(&p, vec![b'a'; MAX_FILE_BYTES as usize + 1]).unwrap();
    assert!(load(&dir).error.contains("larger than 1 MiB"));
    std::fs::write(&p, [0xff, 0xfe, 0x00]).unwrap();
    assert!(load(&dir).error.contains("UTF-8"));
    std::fs::remove_file(&p).unwrap();
    std::fs::create_dir(&p).unwrap(); // a directory with that name is not a regular config file
    assert!(load(&dir).error.contains("not a regular file"));
    std::fs::remove_dir(&p).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn load_rejects_symlinked_configuration_files() {
    let dir = std::env::temp_dir().join(format!("aone-mcp-symlink-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let external = dir.join("outside.json");
    let link = dir.join(FILE_NAME);
    std::fs::write(&external, r#"{"servers":{"unexpected":{"command":"run"}}}"#).unwrap();
    std::os::unix::fs::symlink(&external, &link).unwrap();

    let config = load(&dir);
    assert!(config.servers.is_empty());
    assert!(config.error.contains("symbolic link"));

    std::fs::remove_file(&link).unwrap();
    std::fs::remove_file(&external).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}

#[test]
fn debug_output_never_prints_env_values() {
    let c = parse_v(json!({"servers": {"s": {"command": "x", "env": {"API_KEY": "SECRET_SOURCE_VAR"}, "headers_env": {"Authorization": "TOKEN_VAR"}}}}));
    let shown = format!("{:?}", c.servers["s"]);
    assert!(!shown.contains("SECRET_SOURCE_VAR"), "{shown}");
    assert!(shown.contains("API_KEY") && shown.contains("TOKEN_VAR"));
}
