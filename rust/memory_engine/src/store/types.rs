use super::*;

pub struct FactDraft {
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub text: String,
    pub category: String,
    pub status: String,
    pub tier: String,
    pub source_kind: String,
    pub valid_from: i64,
    pub valid_to: Option<i64>,
    pub supersedes: Vec<FactId>,
    pub legacy: bool,
    pub origin_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FactRecord {
    pub id: FactId,
    pub character_id: String,
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub text: String,
    pub category: String,
    pub status: String,
    pub tier: String,
    pub source_kind: String,
    pub valid_from: i64,
    pub valid_to: Option<i64>,
    pub supersedes: Vec<String>,
    pub legacy: bool,
    pub origin_key: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SummaryRecord {
    pub id: String,
    pub text: String,
    pub ts: i64,
    pub count: i64,
    pub source_ids: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoiceSampleRecord {
    pub id: String,
    pub text: String,
    pub ts: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HabitRecord {
    pub hour_counts: Vec<u64>,
    pub messages: u64,
    pub chars: u64,
    pub first_seen: Option<i64>,
    pub first_seen_date: Option<String>,
    pub days: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceRecord {
    pub id: i64,
    pub fact_id: String,
    pub message_id: Option<String>,
    pub speaker: String,
    pub quote: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryCounts {
    pub active_facts: usize,
    pub archived_facts: usize,
    pub superseded_facts: usize,
    pub uncertain_facts: usize,
    pub summaries: usize,
    pub voice_samples: usize,
    pub habits_messages: u64,
    pub quarantine_items: usize,
}

pub struct MemoryStore {
    pub(super) character_id: CharacterId,
    pub(super) directory: PathBuf,
    pub(super) database_path: PathBuf,
    pub(super) writer: Mutex<Connection>,
    pub(super) readers: Mutex<Vec<Connection>>,
    pub(super) vector_index: Mutex<Option<crate::vectors::FlatVectorIndex>>,
}
