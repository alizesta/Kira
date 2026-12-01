//! Prompt projection for the Rust-owned long-term memory store.
use crate::{CharacterId, MemoryError, MemoryStore};
use crate::store::FactRecord;

mod render;
mod digest;
#[cfg(test)]
mod tests;
pub(super) use render::*;
pub(super) use digest::*;


pub const DEFAULT_BLOCK_BUDGET: usize = 4_200;
pub const FACTS_SHOWN: usize = 14;
pub const MOMENTS_SHOWN: usize = 8;
pub const SUMMARIES_SHOWN: usize = 3;
pub const VOICE_SHOWN: usize = 5;
pub const DIGEST_LINES: usize = 8;

const KIRA_HEADER: &str = "Kira's own memory (real, stored on this computer; it stays the same whichever model is writing the reply). Use it naturally and sparingly; never recite it or mention that it is a list. It is everything she knows about him: anything not listed here she does not know, and she must not pretend to.";
const KIRA_RELEVANT_HEADER: &str = "Kira's own memory (real, stored on this computer; it stays the same whichever model is writing the reply). Use it naturally and sparingly; never recite it or mention that it is a list. The facts below are only the ones that fit this message; if he asks about something that is not listed, she does not remember it and must say so instead of guessing.";

#[derive(Clone, Debug, Default)]
pub struct OlderMessage {
    pub role: String,
    pub content: String,
}

include!("prompt/build.rs");
include!("prompt/query.rs");
include!("prompt/summary.rs");
