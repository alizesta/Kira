//! Provider drivers: translate the neutral `ModelRequest` into one provider's wire format and
//! stream chunks back. No routing, retry or cooldown here — that is `kira_chat::gateway`.
pub mod common;
pub mod gemini;
pub mod ollama;
