//! The single place where IPC commands meet Rust use cases. A Tauri `#[tauri::command]` only
//! forwards the raw JSON string to `Dispatcher::dispatch`; no policy lives in the shim.
pub mod capture;
pub mod bootstrap;
pub mod brain_reflection;
pub mod chat;
pub mod chat_tools;
pub mod device;
pub mod diagnostics;
pub mod emotion;
pub mod game_audio;
pub mod history;
pub mod identity;
pub mod kode;
pub mod memory;
pub mod memory_observer;
pub mod mcp;
pub mod mcp_runtime;
pub mod mic_test;
pub mod model_install;
pub mod news;
pub mod project;
pub mod providers;
pub mod settings;
pub mod supervisor;
pub mod skills;
pub mod sqlite_store;
pub mod voice;
