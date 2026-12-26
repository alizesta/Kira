//! Transport-neutral IPC boundary (KRP-031). The canonical v1 JSON Schema is embedded, so the
//! command allowlist and payload bounds have exactly one source. A Tauri command is only a thin
//! shim that hands the raw JSON string to `Dispatcher::dispatch`.
pub mod dispatch;
pub mod envelope;
pub mod redact;
pub mod schema;
