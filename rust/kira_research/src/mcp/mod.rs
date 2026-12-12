//! MCP application policy (KRP-024 slice 4, pure part): the user-owned `kira_mcp.json` reader and the
//! JSON-RPC 2.0 message rules of `kira/mcp/{config,client}.py`.
//!
//! `config`, `protocol`, `sse`, `registry` and `http` are pure (`http` talks to the `McpPost` port).
//! `stdio` is the only code here that starts a process (no shell, scrubbed environment); the real HTTP
//! adapter behind `McpPost` is `adapter_ureq::UreqPost` (feature `ureq-adapter`). `hub` owns the
//! connections of all configured servers.
//! Authorization of what a tool may do stays with the single capability broker (KRP-019); `capability`
//! (feature `capability`) only declares MCP tools to it and runs authorized calls.
#[cfg(feature = "capability")]
pub mod capability;
pub mod config;
pub mod http;
pub mod hub;
pub mod protocol;
pub mod registry;
pub mod sse;
pub mod stdio;
