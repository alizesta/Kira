//! Read-only Host view of the user-owned MCP configuration.
//!
//! This deliberately does not expose commands, arguments, paths, environment values,
//! header values, or bearer-token environment variable names. Launching the stdio servers
//! and listing their tools lives in `mcp_runtime`; ready tools are exposed to Chat through the
//! existing Capability Broker and the shared `coding.approve` owner-approval path.

use kira_app::mcp_config::{McpConfig, LEVEL_ACTION, LEVEL_READ};
use crate::mcp_config_store;
use kira_ipc::dispatch::{Dispatcher, Handler};
use serde_json::{json, Value};
use std::path::Path;

fn risk_name(level: u8) -> &'static str {
    match level {
        LEVEL_READ => "read",
        LEVEL_ACTION => "action",
        _ => "sensitive",
    }
}

fn snapshot(config: McpConfig) -> Value {
    let servers: Vec<Value> = config
        .servers
        .values()
        .map(|server| {
            json!({
                "name": server.name,
                "transport": if server.command.is_empty() { "http" } else { "stdio" },
                "default_level": risk_name(server.default_level),
                "timeout_secs": server.timeout_secs,
                "max_tools": server.max_tools,
                "allow_count": server.allow.len(),
                "deny_count": server.deny.len(),
            })
        })
        .collect();
    let agents: Vec<Value> = config
        .agents
        .values()
        .map(|agent| {
            json!({
                "name": agent.name,
                "timeout_secs": agent.timeout_secs,
                "keyword_count": agent.keywords.len(),
            })
        })
        .collect();
    json!({
        "available": false,
        "runtime_state": "not_connected",
        "configuration_valid": config.error.is_empty(),
        "configured_server_count": servers.len(),
        "configured_agent_count": agents.len(),
        "servers": servers,
        "agents": agents,
    })
}

pub fn list_configured(data_dir: &Path) -> Value {
    snapshot(mcp_config_store::load(data_dir))
}

pub fn register(dispatcher: &mut Dispatcher, data_dir: std::path::PathBuf) -> Result<std::sync::Arc<crate::mcp_runtime::McpRuntime>, String> {
    let handler = |dir: std::path::PathBuf| -> Handler { Box::new(move |_| Ok(list_configured(&dir))) };
    // The device handlers still ship the legacy "not connected" answer; this module owns `mcp.list`,
    // so it takes over that handler when it exists and registers its own otherwise.
    if dispatcher.replace("mcp.list", handler(data_dir.clone())).is_err() {
        dispatcher.register("mcp.list", handler(data_dir.clone()))?;
    }
    crate::mcp_runtime::install(dispatcher, &data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn list_reports_safe_metadata_without_exposing_secrets_or_launch_details() {
        let directory = tempfile::tempdir().expect("temporary data directory");
        fs::write(
            directory.path().join(mcp_config_store::FILE_NAME),
            r#"{
                "servers": {
                    "notes": {
                        "command": "private-server-binary",
                        "args": ["--token", "do-not-return"],
                        "env": {"PRIVATE_API_KEY": "PRIVATE_API_KEY_SOURCE"},
                        "headers_env": {"Authorization": "PRIVATE_BEARER_ENV"},
                        "enabled": true,
                        "allow": ["search"],
                        "deny": [],
                        "default_level": "read",
                        "timeout": 17,
                        "max_tools": 9
                    }
                },
                "agents": {
                    "helper": {
                        "url": "https://agent.example",
                        "token_env": "PRIVATE_AGENT_TOKEN",
                        "enabled": true
                    }
                }
            }"#,
        )
        .expect("write MCP configuration");

        let result = list_configured(directory.path());
        let rendered = result.to_string();
        assert_eq!(result["available"], false);
        assert_eq!(result["runtime_state"], "not_connected");
        assert_eq!(result["configuration_valid"], true);
        assert_eq!(result["configured_server_count"], 1);
        assert_eq!(result["servers"][0]["name"], "notes");
        assert_eq!(result["servers"][0]["transport"], "stdio");
        assert_eq!(result["servers"][0]["default_level"], "read");
        assert_eq!(result["servers"][0]["timeout_secs"], 17);
        assert_eq!(result["configured_agent_count"], 1);
        for secret in [
            "private-server-binary",
            "do-not-return",
            "PRIVATE_API_KEY",
            "PRIVATE_API_KEY_SOURCE",
            "secret-value",
            "PRIVATE_BEARER_ENV",
            "PRIVATE_AGENT_TOKEN",
            "agent.example",
        ] {
            assert!(!rendered.contains(secret), "response leaked {secret}");
        }
    }

    #[test]
    fn list_fails_closed_for_invalid_configuration_and_handles_missing_file() {
        let directory = tempfile::tempdir().expect("temporary data directory");
        let missing = list_configured(directory.path());
        assert_eq!(missing["configuration_valid"], true);
        assert_eq!(missing["configured_server_count"], 0);

        fs::write(directory.path().join(mcp_config_store::FILE_NAME), "{invalid")
            .expect("write invalid configuration");
        let invalid = list_configured(directory.path());
        assert_eq!(invalid["configuration_valid"], false);
        assert_eq!(invalid["configured_server_count"], 0);
        assert_eq!(invalid["available"], false);
    }
}
