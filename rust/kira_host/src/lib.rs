//! The single place where IPC commands meet Rust use cases. A Tauri `#[tauri::command]` only
//! forwards the raw JSON string to `Dispatcher::dispatch`; no policy lives in the shim.
//!
//! `bootstrap` is the supported production composition entry point used by the Tauri desktop
//! shell and the headless `kira-hostd` binary. The remaining public modules are currently exposed
//! as workspace integration seams (including integration-test fixtures); they are not a promise
//! that every adapter type is a stable external API. New production consumers should prefer
//! `bootstrap::Host` and its typed command/event surface instead of depending on an adapter module.
pub use kira_app::telemetry_runtime;
pub mod telemetry_file;
pub mod capability_guidance;
pub mod capture;
pub mod character_profile_store;
pub mod bootstrap;
pub mod crash_evidence_file;
pub mod brain_reflection;
pub mod chat;
pub mod chat_tools;
pub mod computer_agent;
pub mod screenshot_tool;
pub mod desktop;
pub mod device;
pub mod dispatch_watch;
pub mod external_diagnostics;
pub mod diagnostics;
pub mod emotion;
pub mod emotion_sqlite_store;
pub mod game_audio;
pub mod history;
pub mod identity;
pub mod kode;
pub mod memory;
pub mod memory_observer;
pub mod mcp;
pub mod mcp_runtime;
pub mod mcp_stdio;
mod mcp_http;
pub mod mcp_config_store;
pub mod startup_health;
pub mod mic_test;
pub mod model_install;
pub mod news;
pub mod project;
pub mod presence;
pub mod research_store;
pub mod model_commands;
pub mod provider_test;
pub mod providers;
pub mod settings;
pub mod credential_vault;
pub mod settings_runtime;
pub mod skills;
pub mod sqlite_store;
pub mod voice;
pub mod voice_live;
pub mod live_tool_port;
pub mod voice_tts;
pub mod vision_live;
pub mod vision_runtime;
