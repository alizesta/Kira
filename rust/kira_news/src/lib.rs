//! Character-scoped news collection, source-bound editorial generation and persistence.
//!
//! The crate separates untrusted feed acquisition/parsing from model-authored publication.
//! Network access is guarded and bounded; generated posts are accepted only when they refer
//! to source records supplied to the generator. Durable items remain character-scoped.
//!
//! Module responsibilities:
//! - `collect`: bounded per-character feed collection.
//! - `feed`: bounded RSS/Atom parsing; performs no network access.
//! - `fetch`: guarded HTTP(S) retrieval and redirect/address validation.
//! - `posts`: prompt construction and strict source-bound post parsing.
//! - `service`: refresh orchestration and model-generation boundary.
//! - `sources`: curated per-character source catalogue.
//! - `store`: SQLite persistence and retention policy.
//!
//! These module paths are currently public workspace APIs. Their domain invariants are described
//! at the module roots; this crate does not promise external semver stability (version 0.1.0).
pub mod collect;
pub mod feed;
pub mod fetch;
pub mod identity;
pub mod posts;
pub mod ranking;
pub mod service;
pub mod sources;
pub mod store;
