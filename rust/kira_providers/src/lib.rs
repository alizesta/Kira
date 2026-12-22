//! Provider drivers: translate the neutral `ModelRequest` into one provider's wire format and
//! stream chunks back. No routing, retry or cooldown here — that is `kira_chat::gateway`.
pub mod anthropic;
pub mod common;
pub mod computer_use;
pub mod connection_test;
pub mod credential;
pub mod gemini;
pub mod model_catalog;
pub mod ollama;
pub mod usage;
pub mod openai;
