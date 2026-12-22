//! SQLite persistence adapter for the application-owned ResearchRepository port.
use kira_app::research::{
    ResearchError, ResearchRepository, ResearchScope, ResearchSession, ResearchStatus,
    SESSION_SCHEMA_VERSION,
};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

fn mutex_lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub const RESEARCH_DATABASE_SCHEMA_VERSION: i64 = 1;
pub const MAX_PERSISTED_RESEARCH_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_ACTIVE_RESEARCH_SESSIONS: usize = 16;
pub const MAX_STORED_RESEARCH_SESSIONS: i64 = 256;
const MAX_CACHED_RESEARCH_SESSIONS: usize = 32;

struct SqliteResearchState {
    connection: Connection,
    /// Retains process-local monotonic instants between SQLite transactions. This cache is bounded;
    /// evicted/reopened Running sessions are recovered as Paused before they can continue.
    sessions: HashMap<ResearchScope, ResearchSession>,
}

/// Durable, character/session-scoped Research repository. One SQLite transaction commits the
/// session document together with every domain transition, including pause-on-budget errors.
pub struct SqliteResearchRepository {
    state: Mutex<SqliteResearchState>,
}

impl SqliteResearchRepository {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ResearchError> {
        let path = path.as_ref();
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)
            .map_err(|_| ResearchError::Repository("database directory"))?;

        let existed = match fs::symlink_metadata(path) {
            Ok(metadata) => {
                #[cfg(windows)]
                let is_reparse_point = {
                    use std::os::windows::fs::MetadataExt;
                    metadata.file_attributes() & 0x400 != 0
                };
                #[cfg(not(windows))]
                let is_reparse_point = false;

                if metadata.file_type().is_symlink() || is_reparse_point || !metadata.is_file() {
                    return Err(ResearchError::Repository("database path is not a regular file"));
                }
                true
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err(ResearchError::Repository("database path")),
        };

        let mut connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NOFOLLOW
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|_| ResearchError::Repository("database open"))?;
        connection
            .busy_timeout(Duration::from_secs(5))
            .map_err(|_| ResearchError::Repository("database busy timeout"))?;
        connection
            .execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = FULL;")
            .map_err(|_| ResearchError::Repository("database configuration"))?;

        let version: i64 = connection
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|_| ResearchError::Repository("database schema"))?;
        if !(0..=RESEARCH_DATABASE_SCHEMA_VERSION).contains(&version) {
            return Err(ResearchError::Repository("unsupported research database schema"));
        }
        if existed && version == 0 {
            let tables: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
                    [],
                    |row| row.get(0),
                )
                .map_err(|_| ResearchError::Repository("database schema"))?;
            if tables != 0 {
                return Err(ResearchError::Repository("unversioned database requires migration"));
            }
        }
        if version == 0 {
            let transaction = connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|_| ResearchError::Repository("database migration"))?;
            transaction
                .execute_batch(
                    "CREATE TABLE research_sessions (
                        character_id TEXT NOT NULL,
                        session_id TEXT NOT NULL,
                        schema_version INTEGER NOT NULL,
                        updated_at INTEGER NOT NULL,
                        payload TEXT NOT NULL
                            CHECK(length(CAST(payload AS BLOB)) <= 4194304),
                        PRIMARY KEY(character_id, session_id)
                    ) WITHOUT ROWID;
                    CREATE INDEX research_sessions_updated
                        ON research_sessions(updated_at);",
                )
                .map_err(|_| ResearchError::Repository("database migration"))?;
            transaction
                .pragma_update(None, "user_version", RESEARCH_DATABASE_SCHEMA_VERSION)
                .map_err(|_| ResearchError::Repository("database migration"))?;
            transaction
                .commit()
                .map_err(|_| ResearchError::Repository("database migration"))?;
        }

        // Refuse a nominally correct version whose owned table is missing or malformed.
        connection
            .prepare(
                "SELECT character_id, session_id, schema_version, updated_at, payload
                 FROM research_sessions LIMIT 0",
            )
            .map_err(|_| ResearchError::Repository("research table schema"))?;

        Ok(Self {
            state: Mutex::new(SqliteResearchState {
                connection,
                sessions: HashMap::new(),
            }),
        })
    }

    fn state(&self) -> MutexGuard<'_, SqliteResearchState> {
        mutex_lock(&self.state)
    }

    fn read_session(
        connection: &Connection,
        scope: &ResearchScope,
    ) -> Result<Option<ResearchSession>, ResearchError> {
        let row: Option<(i64, String)> = connection
            .query_row(
                "SELECT schema_version, payload FROM research_sessions
                 WHERE character_id = ?1 AND session_id = ?2",
                params![scope.character.as_str(), scope.session.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|_| ResearchError::Repository("database read"))?;
        let Some((schema_version, payload)) = row else {
            return Ok(None);
        };
        if schema_version != i64::from(SESSION_SCHEMA_VERSION)
            || payload.len() > MAX_PERSISTED_RESEARCH_BYTES
        {
            return Err(ResearchError::Repository("unsupported research session record"));
        }
        let session: ResearchSession = serde_json::from_str(&payload)
            .map_err(|_| ResearchError::Repository("corrupt research session record"))?;
        if !session.is_valid_persisted_state() {
            return Err(ResearchError::Repository("invalid research session record"));
        }
        Ok(Some(session))
    }

    fn cache_eviction(
        sessions: &HashMap<ResearchScope, ResearchSession>,
        scope: &ResearchScope,
        session: &ResearchSession,
    ) -> Result<Option<ResearchScope>, ResearchError> {
        let is_process_active =
            session.status == ResearchStatus::Running && session.has_process_clock();
        let was_cached = sessions.contains_key(scope);
        if is_process_active {
            let active = sessions
                .iter()
                .filter(|(key, entry)| {
                    *key != scope
                        && entry.status == ResearchStatus::Running
                        && entry.has_process_clock()
                })
                .count();
            if active >= MAX_ACTIVE_RESEARCH_SESSIONS {
                return Err(ResearchError::LimitExceeded("active research sessions"));
            }
        }
        if !was_cached && sessions.len() >= MAX_CACHED_RESEARCH_SESSIONS {
            let evict = sessions
                .iter()
                .find(|(_, entry)| {
                    entry.status != ResearchStatus::Running || !entry.has_process_clock()
                })
                .map(|(key, _)| (*key).clone());
            if evict.is_none() {
                return Err(ResearchError::LimitExceeded("cached research sessions"));
            }
            return Ok(evict);
        }
        Ok(None)
    }

    fn cache_session(
        sessions: &mut HashMap<ResearchScope, ResearchSession>,
        scope: ResearchScope,
        session: ResearchSession,
    ) -> Result<(), ResearchError> {
        let evict = Self::cache_eviction(sessions, &scope, &session)?;
        if let Some(key) = evict {
            sessions.remove(&key);
        }
        sessions.insert(scope, session);
        Ok(())
    }
}

impl ResearchRepository for SqliteResearchRepository {
    fn load(&self, scope: &ResearchScope) -> Result<Option<ResearchSession>, ResearchError> {
        let mut state = self.state();
        if let Some(session) = state.sessions.get(scope) {
            return Ok(Some(session.clone()));
        }
        let Some(session) = Self::read_session(&state.connection, scope)? else {
            return Ok(None);
        };
        Self::cache_session(&mut state.sessions, scope.clone(), session.clone())?;
        Ok(Some(session))
    }

    fn transact(
        &self,
        scope: &ResearchScope,
        update: &mut dyn FnMut(&mut Option<ResearchSession>) -> Result<(), ResearchError>,
    ) -> Result<(), ResearchError> {
        let mut state = self.state();
        let SqliteResearchState {
            connection,
            sessions,
        } = &mut *state;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| ResearchError::Repository("database transaction"))?;
        let cached = sessions.get(scope).cloned();
        let current = match cached {
            Some(session) => Some(session),
            None => Self::read_session(&transaction, scope)?,
        };
        let was_missing = current.is_none();
        let mut slot = current;
        // The repository deliberately commits state transitions even when the domain operation
        // returns an error; budget exhaustion/cancellation must durably save the Paused state.
        let domain_result = update(&mut slot);
        if was_missing && slot.is_some() {
            let stored: i64 = transaction
                .query_row("SELECT COUNT(*) FROM research_sessions", [], |row| row.get(0))
                .map_err(|_| ResearchError::Repository("database count"))?;
            if stored >= MAX_STORED_RESEARCH_SESSIONS {
                return Err(ResearchError::LimitExceeded("stored research sessions"));
            }
        }
        if let Some(session) = slot.as_ref() {
            // Check capacity before the transaction commits; a persisted Running session must
            // never be returned as active when its process-local clock cannot be retained.
            Self::cache_eviction(sessions, scope, session)?;
        }
        match slot.as_ref() {
            Some(session) => {
                if !session.is_valid_persisted_state() {
                    return Err(ResearchError::Repository("invalid research session state"));
                }
                let payload = serde_json::to_string(session)
                    .map_err(|_| ResearchError::Repository("research serialization"))?;
                if payload.len() > MAX_PERSISTED_RESEARCH_BYTES {
                    return Err(ResearchError::LimitExceeded("persisted research size"));
                }
                transaction
                    .execute(
                        "INSERT INTO research_sessions
                            (character_id, session_id, schema_version, updated_at, payload)
                         VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT(character_id, session_id) DO UPDATE SET
                            schema_version=excluded.schema_version,
                            updated_at=excluded.updated_at,
                            payload=excluded.payload",
                        params![
                            scope.character.as_str(),
                            scope.session.as_str(),
                            i64::from(SESSION_SCHEMA_VERSION),
                            session.updated_at,
                            payload
                        ],
                    )
                    .map_err(|_| ResearchError::Repository("database write"))?;
            }
            None => {
                transaction
                    .execute(
                        "DELETE FROM research_sessions
                         WHERE character_id = ?1 AND session_id = ?2",
                        params![scope.character.as_str(), scope.session.as_str()],
                    )
                    .map_err(|_| ResearchError::Repository("database delete"))?;
            }
        }
        transaction
            .commit()
            .map_err(|_| ResearchError::Repository("database commit"))?;

        match slot {
            Some(session) => Self::cache_session(sessions, scope.clone(), session)?,
            None => {
                sessions.remove(scope);
            }
        }
        domain_result
    }

    fn clear(&self, scope: &ResearchScope) -> Result<(), ResearchError> {
        let mut state = self.state();
        let SqliteResearchState {
            connection,
            sessions,
        } = &mut *state;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| ResearchError::Repository("database transaction"))?;
        transaction
            .execute(
                "DELETE FROM research_sessions WHERE character_id = ?1 AND session_id = ?2",
                params![scope.character.as_str(), scope.session.as_str()],
            )
            .map_err(|_| ResearchError::Repository("database delete"))?;
        transaction
            .commit()
            .map_err(|_| ResearchError::Repository("database commit"))?;
        sessions.remove(scope);
        Ok(())
    }

    fn prune_expired(&self, older_than: i64) -> Result<usize, ResearchError> {
        let mut state = self.state();
        let SqliteResearchState {
            connection,
            sessions,
        } = &mut *state;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| ResearchError::Repository("database transaction"))?;
        let removed = transaction
            .execute(
                "DELETE FROM research_sessions WHERE updated_at < ?1",
                params![older_than],
            )
            .map_err(|_| ResearchError::Repository("database prune"))?;
        transaction
            .commit()
            .map_err(|_| ResearchError::Repository("database commit"))?;
        sessions.retain(|_, session| session.updated_at >= older_than);
        Ok(removed)
    }
}

