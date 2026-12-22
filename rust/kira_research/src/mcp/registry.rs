//! Tool catalog policy for MCP servers (pure): which listed tools become visible to Kira, under
//! which name, and at which danger level. MCP tools stay untrusted: the level only ever makes a
//! tool *more* restricted, and the capability broker (KRP-019) still decides every call.
use crate::mcp::config::{safe_name, Level, ServerConfig};
use serde_json::Value;
use std::collections::BTreeMap;

pub const MAX_DESCRIPTION_CHARS: usize = 500;
const MAX_TOOL_NAME: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct McpTool {
    pub server: String,
    pub name: String,
    /// `mcp__<server>__<tool>`: the only name Kira's tool list ever shows.
    pub qualified: String,
    pub description: String,
    pub input_schema: Value,
    pub level: Level,
}

fn valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_TOOL_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn listed(patterns: &[String], name: &str) -> bool {
    patterns.iter().any(|p| p == name)
}

/// Applies the server's allow/deny lists and limits to a `tools/list` result.
/// Deny wins over allow; an empty allow list means "everything not denied"; invalid or repeated
/// names are dropped; at most `max_tools` survive.
pub fn build_catalog(server: &ServerConfig, listed_tools: &[Value]) -> Vec<McpTool> {
    let server_name = safe_name(&server.name);
    let mut out: Vec<McpTool> = Vec::new();
    for item in listed_tools {
        if out.len() >= server.max_tools {
            break;
        }
        let Some(name) = item.get("name").and_then(Value::as_str) else {
            continue;
        };
        if !valid_tool_name(name)
            || listed(&server.deny, name)
            || (!server.allow.is_empty() && !listed(&server.allow, name))
            || out.iter().any(|t| t.name == name)
        {
            continue;
        }
        let description: String = item
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(MAX_DESCRIPTION_CHARS)
            .collect();
        let schema = match item.get("inputSchema") {
            Some(s) if s.is_object() => s.clone(),
            _ => serde_json::json!({"type": "object", "properties": {}}),
        };
        out.push(McpTool {
            server: server_name.clone(),
            name: name.to_owned(),
            qualified: format!("mcp__{server_name}__{name}"),
            description,
            input_schema: schema,
            level: server
                .levels
                .get(name)
                .copied()
                .unwrap_or(server.default_level),
        });
    }
    out
}

/// Qualified name -> tool, over all servers. A repeated qualified name keeps the first.
pub fn index(catalogs: &[Vec<McpTool>]) -> BTreeMap<String, McpTool> {
    let mut map = BTreeMap::new();
    for tool in catalogs.iter().flatten() {
        map.entry(tool.qualified.clone())
            .or_insert_with(|| tool.clone());
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::config::Transport;
    use serde_json::json;

    fn server(allow: &[&str], deny: &[&str], max: usize) -> ServerConfig {
        let mut levels = BTreeMap::new();
        levels.insert("read_file".to_owned(), Level::Read);
        ServerConfig {
            name: "My Server".into(),
            transport: Transport::Http {
                url: "https://m.example/mcp".into(),
                headers_env: BTreeMap::new(),
            },
            allow: allow.iter().map(|s| (*s).to_owned()).collect(),
            deny: deny.iter().map(|s| (*s).to_owned()).collect(),
            levels,
            default_level: Level::Sensitive,
            timeout_secs: 30,
            max_tools: max,
            keywords: vec![],
        }
    }

    fn tools(names: &[&str]) -> Vec<Value> {
        names
            .iter()
            .map(|n| json!({"name": n, "description": "d", "inputSchema": {"type":"object"}}))
            .collect()
    }

    #[test]
    fn names_are_qualified_and_levels_default_to_sensitive() {
        let cat = build_catalog(&server(&[], &[], 10), &tools(&["read_file", "delete_all"]));
        assert_eq!(cat[0].qualified, "mcp__my-server__read_file");
        assert_eq!(cat[0].level, Level::Read);
        assert_eq!(cat[1].level, Level::Sensitive);
    }

    #[test]
    fn deny_beats_allow_and_allow_restricts() {
        let cat = build_catalog(&server(&["a", "b"], &["b"], 10), &tools(&["a", "b", "c"]));
        assert_eq!(
            cat.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["a"]
        );
    }

    #[test]
    fn bad_repeated_and_excess_tools_are_dropped() {
        let mut raw = tools(&["ok", "ok", "bad name", "x/y", "third"]);
        raw.push(json!({"description": "no name"}));
        raw.push(json!({"name": "z".repeat(65)}));
        let cat = build_catalog(&server(&[], &[], 2), &raw);
        assert_eq!(
            cat.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["ok", "third"]
        );
    }

    #[test]
    fn description_is_bounded_and_missing_schema_is_replaced() {
        let raw = vec![json!({"name": "t", "description": "é".repeat(900), "inputSchema": 5})];
        let cat = build_catalog(&server(&[], &[], 10), &raw);
        assert_eq!(cat[0].description.chars().count(), MAX_DESCRIPTION_CHARS);
        assert_eq!(cat[0].input_schema["type"], "object");
    }

    #[test]
    fn index_keeps_the_first_of_a_repeated_qualified_name() {
        let a = build_catalog(&server(&[], &[], 10), &tools(&["t"]));
        let mut b = a.clone();
        b[0].description = "other".into();
        let idx = index(&[a, b]);
        assert_eq!(idx.len(), 1);
        assert_eq!(idx["mcp__my-server__t"].description, "d");
    }
}
