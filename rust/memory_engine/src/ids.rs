//! Validated identifiers for the memory domain.
use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct CharacterId(String);

impl CharacterId {
    pub fn new(value: impl Into<String>) -> Result<Self, crate::MemoryError> {
        let value = value.into();
        let valid = matches!(value.as_str(), "kira" | "ren" | "mika");
        if !valid {
            return Err(crate::MemoryError::InvalidCharacterId(value));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for CharacterId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FactId(String);

impl FactId {
    /// Generate an opaque ID independent of fact text, so edits never change identity.
    pub fn generate(character_id: &CharacterId) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos());
        let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
        Self(format!(
            "f_{}_{nanos:032x}_{:08x}_{sequence:016x}",
            character_id.as_str(),
            std::process::id()
        ))
    }

    pub fn parse(
        character_id: &CharacterId,
        value: impl Into<String>,
    ) -> Result<Self, crate::MemoryError> {
        let value = value.into();
        let prefix = format!("f_{}_", character_id.as_str());
        if value.len() > 96
            || !value.starts_with(&prefix)
            || !value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
            })
        {
            return Err(crate::MemoryError::InvalidFactId);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
