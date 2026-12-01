//! Character-scoped SQLite store with focused operation, schema, and recovery modules.
use crate::{CharacterId, FactId, MemoryError};
use kira_core::validate_unix_timestamp;
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

pub const SCHEMA_VERSION: i64 = 2;
const BACKUP_RETENTION: usize = 3;
const READ_CONNECTION_POOL_CAPACITY: usize = 4;

mod types;
mod connection;
mod facts;
mod vectors;
mod evidence;
mod content;
mod lifecycle;
mod schema;
#[cfg(test)]
mod tests;

pub use types::{
    EvidenceRecord, FactDraft, FactRecord, HabitRecord, MemoryCounts, MemoryStore,
    SummaryRecord, VoiceSampleRecord,
};
use schema::*;
pub(crate) use schema::{insert_fact, query_fact_by_origin, validate_supersedes};
