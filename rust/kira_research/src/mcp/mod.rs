//! MCP application policy (KRP-024 slice 4, pure part): the user-owned `kira_mcp.json` reader and the
//! JSON-RPC 2.0 message rules of `kira/mcp/{config,client}.py`.
//!
//! Nothing here starts a process or opens a socket. Transports (stdio child process, HTTP) are
//! adapters that feed lines / bodies into `protocol` and obey its decisions; authorization of what a
//! tool may do stays with the single capability broker (KRP-019).
pub mod config;
pub mod protocol;
