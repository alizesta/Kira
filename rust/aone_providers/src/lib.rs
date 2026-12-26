//! Provider drivers: translate the neutral `ModelRequest` into one provider's wire format and
//! stream chunks back. No routing, retry or cooldown here — that is `aone_chat::gateway`.
pub mod anthropic;
pub mod common;
pub mod computer_use;
pub mod connection_test;
pub mod credential;
pub mod gemini;
pub mod model_catalog;
pub mod usage;
pub mod openai;
