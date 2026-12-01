//! Atomic message observation and deterministic fact ingestion.
use crate::{
    extract::{
        self, ExtractedFact, ExtractedMoment, LanguageRule, MAX_HABIT_DAYS, MAX_VOICE_SAMPLES,
    },
    store::{insert_fact, query_fact_by_origin, validate_supersedes},
    text, CharacterId, FactDraft, FactId, HabitRecord, MemoryError, MemoryStore,
};
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservationFlags {
    /// Local calendar date and hour are supplied by Python to preserve host timezone/DST.
    pub local_date: String,
    pub local_hour: u8,
    /// Result of style_probe.classify for the assistant reply; Rust does not classify style.
    pub assistant_style_ok: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObservationReport {
    pub facts_added: usize,
    pub moments_added: usize,
    pub language_rules_added: usize,
    pub voice_sample_added: bool,
    pub joke_added: bool,
    pub habit_updated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSource {
    pub source_id: String,
    pub speaker: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelIngestReport {
    pub accepted: usize,
    pub rejected: Vec<String>,
}

mod common;
mod model;
mod observation;
#[cfg(test)]
mod tests;
pub(super) use common::*;
pub use model::ingest_model_facts;
use model::valid_local_date;
pub use observation::{habit_lines, habit_lines_from_record, observe_message, reset_last_reply};
