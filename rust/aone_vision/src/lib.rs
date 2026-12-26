//! Vision policy core (KRP-023). No raw frame is ever persisted here; frames are bounded,
//! in-memory payloads and capture is opt-in, per session and per purpose.
pub mod consent;
pub mod gate;
pub mod orchestrator;
pub mod privacy;
pub mod service;
