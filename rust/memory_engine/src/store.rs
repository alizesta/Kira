//! Character-scoped SQLite store with focused operation, schema, and recovery modules.
use crate::{CharacterId, FactId, MemoryError};
use kira_core::validate_unix_timestamp;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const SCHEMA_VERSION: i64 = 3;
const BACKUP_RETENTION: usize = 3;
const READ_CONNECTION_POOL_CAPACITY: usize = 4;

mod connection;
mod content;
mod evidence;
mod facts;
mod lifecycle;
mod schema;
#[cfg(test)]
mod tests;
mod types;
mod vectors;

use schema::*;
pub(crate) use schema::{insert_fact, query_fact_by_origin, validate_supersedes};
pub use types::{
    EvidenceRecord, FactDraft, FactRecord, HabitRecord, MemoryCounts, MemoryStore, SummaryRecord,
    VoiceSampleRecord,
};
