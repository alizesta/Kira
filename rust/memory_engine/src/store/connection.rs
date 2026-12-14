use super::*;
use std::{mem::ManuallyDrop, ops::Deref};

pub(super) struct ReaderConnection<'a> {
    connection: ManuallyDrop<Connection>,
    pool: &'a Mutex<Vec<Connection>>,
}

impl Deref for ReaderConnection<'_> {
    type Target = Connection;
    fn deref(&self) -> &Self::Target {
        &self.connection
    }
}

impl Drop for ReaderConnection<'_> {
    fn drop(&mut self) {
        // SAFETY: the lease owns exactly one initialized connection; ManuallyDrop
        // prevents automatic destruction, and Drop takes that ownership once.
        let connection = unsafe { ManuallyDrop::take(&mut self.connection) };
        if let Ok(mut pool) = self.pool.lock() {
            if pool.len() < READ_CONNECTION_POOL_CAPACITY {
                pool.push(connection);
            }
        }
    }
}

impl MemoryStore {
    /// Open one character's database. A database carrying another character's
    /// identity is always rejected; it is never moved or silently repaired.
    pub fn open(
        data_dir: impl AsRef<Path>,
        character_id: &CharacterId,
    ) -> Result<Self, MemoryError> {
        if !matches!(character_id.as_str(), "kira" | "ren" | "mika") {
            return Err(MemoryError::InvalidCharacterId(
                character_id.as_str().to_owned(),
            ));
        }
        let directory = data_dir
            .as_ref()
            .join("memory_v3")
            .join(character_id.as_str());
        fs::create_dir_all(&directory)?;
        let database_path = directory.join("memory.sqlite3");

        let pending_forget = pending_forget_watermark(&directory)?;
        let existing_connection = if database_path.exists() {
            match open_writer(&database_path, character_id) {
                Ok(connection) => Some(connection),
                Err(error) if is_corruption(&error) => {
                    preserve_damaged_database(&database_path)?;
                    if pending_forget.is_none() {
                        restore_backup_file(&directory, &database_path, character_id)?;
                    }
                    None
                }
                Err(error) => return Err(error),
            }
        } else {
            if pending_forget.is_none() && !backup_candidates(&directory)?.is_empty() {
                // A pending Forget All marker takes precedence over every backup:
                // restoring one here could resurrect data the user asked to erase.
                restore_backup_file(&directory, &database_path, character_id)?;
            }
            None
        };

        let connection = match existing_connection {
            Some(connection) => connection,
            None => open_writer(&database_path, character_id)?,
        };
        let store = Self {
            character_id: character_id.clone(),
            directory,
            database_path,
            writer: Mutex::new(connection),
            readers: Mutex::new(Vec::new()),
            vector_index: Mutex::new(None),
        };
        if let Some(watermark) = pending_forget {
            // Complete interrupted deletion before returning a usable store.
            store.clear_all_memory(character_id, &watermark)?;
        }
        Ok(store)
    }

    pub fn database_path(&self, character_id: &CharacterId) -> Result<&Path, MemoryError> {
        self.ensure_scope(character_id)?;
        Ok(&self.database_path)
    }

    pub(super) fn ensure_scope(&self, character_id: &CharacterId) -> Result<(), MemoryError> {
        if character_id != &self.character_id {
            return Err(MemoryError::CharacterMismatch {
                expected: self.character_id.to_string(),
                actual: character_id.to_string(),
            });
        }
        Ok(())
    }

    pub(super) fn lock_writer(&self) -> Result<std::sync::MutexGuard<'_, Connection>, MemoryError> {
        self.writer.lock().map_err(|_| MemoryError::LockPoisoned)
    }

    pub(super) fn open_reader(
        &self,
        character_id: &CharacterId,
    ) -> Result<ReaderConnection<'_>, MemoryError> {
        self.ensure_scope(character_id)?;
        let pooled = self
            .readers
            .lock()
            .map_err(|_| MemoryError::LockPoisoned)?
            .pop();
        let connection = match pooled {
            Some(connection) => connection,
            None => open_read_only_file(&self.database_path)?,
        };
        verify_identity(&connection, character_id)?;
        Ok(ReaderConnection {
            connection: ManuallyDrop::new(connection),
            pool: &self.readers,
        })
    }
}
