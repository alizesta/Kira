//! Chat committed-message → Memory observation (KRP-021). The decorator forwards every
//! `ChatStore` call to the one SQLite store and, only after a message is durably committed,
//! enqueues it on the bounded Memory worker. Overflow or an unknown character never fails Chat:
//! failures become bounded Memory diagnostics, and the durable Chat transcript remains the source
//! for an explicit history-backfill request.
use crate::chat::ChatStore;
use kira_app::memory_emotion::MemoryHandle;
use kira_chat::context::Message;
use kira_emotional_engine::CharacterId;
use kira_memory_engine::ingest::ObservationFlags;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct ObservingStore {
    inner: Arc<dyn ChatStore>,
    memory: MemoryHandle,
}

impl ObservingStore {
    pub fn new(inner: Arc<dyn ChatStore>, memory: MemoryHandle) -> Self {
        Self { inner, memory }
    }

    fn observe(&self, character: &str, id: u64, role: &str, text: &str) {
        let Ok(cid) = CharacterId::new(character) else {
            return;
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        // Best effort by design: non-critical Memory failure must never roll back Chat. The
        // durable transcript remains authoritative; report bounded diagnostics for later repair.
        if let Err(error) = self
            .memory
            .enqueue_observation(&cid, &id.to_string(), role, text, now, &flags(now))
        {
            self.memory.report_observation_failure(&cid, &id.to_string(), &error);
        }
    }
}

/// UTC calendar date/hour for `unix` seconds (civil-from-days).
pub fn flags(unix: i64) -> ObservationFlags {
    let days = unix.div_euclid(86_400);
    let hour = (unix.rem_euclid(86_400) / 3_600) as u8;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    ObservationFlags {
        local_date: format!("{year:04}-{month:02}-{day:02}"),
        local_hour: hour,
        assistant_style_ok: true,
    }
}

impl ChatStore for ObservingStore {
    fn append(&self, character: &str, conversation: &str, role: &str, text: &str) -> Result<u64, String> {
        let id = self.inner.append(character, conversation, role, text)?;
        self.observe(character, id, role, text);
        Ok(id)
    }

    fn append_turn(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
        turn: &str,
    ) -> Result<u64, String> {
        let id = self.inner.append_turn(character, conversation, role, text, turn)?;
        self.observe(character, id, role, text);
        Ok(id)
    }

    fn recent(&self, character: &str, conversation: &str, limit: usize) -> Result<Vec<Message>, String> {
        self.inner.recent(character, conversation, limit)
    }

    fn rewind_turn(&self, character: &str, conversation: &str, turn: &str) -> Result<Option<String>, String> {
        self.inner.rewind_turn(character, conversation, turn)
    }
}

#[cfg(test)]
mod tests {
    use super::flags;

    #[test]
    fn civil_date_and_hour_are_exact() {
        let f = flags(1_800_000_000); // 2027-01-15 08:00:00 UTC
        assert_eq!((f.local_date.as_str(), f.local_hour), ("2027-01-15", 8));
        assert_eq!(flags(0).local_date, "1970-01-01");
        assert_eq!(flags(951_782_400).local_date, "2000-02-29");
    }
}
