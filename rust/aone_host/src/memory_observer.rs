//! Chat committed-message → Memory observation (KRP-021). The decorator forwards every
//! `ChatStore` call to the one SQLite store and, only after a message is durably committed,
//! enqueues it on the bounded Memory worker. Overflow or an unknown character never fails Chat:
//! failures become bounded Memory diagnostics, and the durable Chat transcript remains the source
//! for an explicit history-backfill request.
use crate::chat::ChatStore;
use aone_app::memory_emotion::MemoryHandle;
use aone_chat::context::Message;
use aone_app::memory_emotion::MemoryEmotionError;
use aone_emotional_engine::CharacterId;
use kira_memory_engine::ingest::ObservationFlags;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct ObservingStore {
    inner: Arc<dyn ChatStore>,
    memory: MemoryHandle,
    /// Serializes durable Chat mutations with their Memory observation/invalidation
    /// (BUG-018/SCAN-04). Without this, an append could commit, be preempted before
    /// enqueueing its observation, and then resume after a concurrent rewind's flush gate
    /// and re-create memory for a deleted message.
    mutation_gate: Mutex<()>,
}

impl ObservingStore {
    pub fn new(inner: Arc<dyn ChatStore>, memory: MemoryHandle) -> Self {
        Self {
            inner,
            memory,
            mutation_gate: Mutex::new(()),
        }
    }

    /// Poisoning this ordering gate must not cascade into Chat or Memory: the guarded state is
    /// the inner store and the worker queue, both of which keep their own consistency.
    fn lock_mutations(&self) -> MutexGuard<'_, ()> {
        self.mutation_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// After a rewind deleted `ids`, drop what Memory learned only from them. Best effort like
    /// every Memory call: a failure becomes a bounded diagnostic and never fails Chat.
    fn invalidate(&self, character: &str, ids: &[u64]) {
        let Some(first) = ids.first() else {
            return;
        };
        let Ok(cid) = CharacterId::new(character) else {
            return;
        };
        let message_ids: Vec<String> = ids.iter().map(u64::to_string).collect();
        if let Err(error) = self.memory.invalidate_messages(&cid, &message_ids) {
            self.memory
                .report_observation_failure(&cid, &format!("rewind-from-{first}"), &error);
        }
    }

    fn observe(&self, character: &str, id: u64, role: &str, text: &str) {
        let Ok(cid) = CharacterId::new(character) else {
            return;
        };
        let now = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(duration) => match i64::try_from(duration.as_secs()) {
                Ok(timestamp) => timestamp,
                Err(_) => {
                    let error = MemoryEmotionError::Persistence(
                        "the host clock is outside the supported timestamp range".to_owned(),
                    );
                    self.memory
                        .report_observation_failure(&cid, &id.to_string(), &error);
                    return;
                }
            },
            Err(_) => {
                let error = MemoryEmotionError::Persistence(
                    "the host clock returned a pre-epoch timestamp".to_owned(),
                );
                self.memory
                    .report_observation_failure(&cid, &id.to_string(), &error);
                return;
            }
        };
        // Best effort by design: non-critical Memory failure must never roll back Chat. The
        // durable transcript remains authoritative; report bounded diagnostics for later repair.
        let observation_flags = match flags(now) {
            Ok(flags) => flags,
            Err(message) => {
                let error = MemoryEmotionError::Persistence(message);
                self.memory
                    .report_observation_failure(&cid, &id.to_string(), &error);
                return;
            }
        };
        if let Err(error) = self.memory.enqueue_observation(
            &cid,
            &id.to_string(),
            role,
            text,
            now,
            &observation_flags,
        ) {
            self.memory
                .report_observation_failure(&cid, &id.to_string(), &error);
        }
    }
}

/// Host-local calendar date/hour for a Unix timestamp, including the offset/DST rules
/// that were in effect at that instant. Failure is explicit; UTC is never mislabeled as local.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LocalCalendar {
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
}

#[cfg(unix)]
fn local_calendar(unix: i64) -> Result<LocalCalendar, String> {
    let timestamp: libc::time_t = unix
        .try_into()
        .map_err(|_| "timestamp is outside the host local-time range".to_owned())?;
    let mut output = std::mem::MaybeUninit::<libc::tm>::uninit();
    let converted = unsafe { libc::localtime_r(&timestamp, output.as_mut_ptr()) };
    if converted.is_null() {
        return Err("the host could not convert the timestamp to local time".to_owned());
    }
    let local = unsafe { output.assume_init() };
    Ok(LocalCalendar {
        year: local.tm_year + 1900,
        month: u32::try_from(local.tm_mon + 1)
            .map_err(|_| "the host returned an invalid local month".to_owned())?,
        day: u32::try_from(local.tm_mday)
            .map_err(|_| "the host returned an invalid local day".to_owned())?,
        hour: u32::try_from(local.tm_hour)
            .map_err(|_| "the host returned an invalid local hour".to_owned())?,
    })
}

#[cfg(windows)]
fn local_calendar(unix: i64) -> Result<LocalCalendar, String> {
    use windows_sys::Win32::{
        Foundation::SYSTEMTIME,
        System::Time::SystemTimeToTzSpecificLocalTimeEx,
    };

    let days = unix.div_euclid(86_400);
    let seconds = unix.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let utc = SYSTEMTIME {
        wYear: u16::try_from(year)
            .map_err(|_| "timestamp year is outside the Windows SYSTEMTIME range".to_owned())?,
        wMonth: u16::try_from(month)
            .map_err(|_| "timestamp month is outside the Windows SYSTEMTIME range".to_owned())?,
        wDayOfWeek: u16::try_from((days + 4).rem_euclid(7))
            .map_err(|_| "timestamp weekday is outside the Windows SYSTEMTIME range".to_owned())?,
        wDay: u16::try_from(day)
            .map_err(|_| "timestamp day is outside the Windows SYSTEMTIME range".to_owned())?,
        wHour: (seconds / 3_600) as u16,
        wMinute: ((seconds % 3_600) / 60) as u16,
        wSecond: (seconds % 60) as u16,
        wMilliseconds: 0,
    };
    let mut local = SYSTEMTIME::default();
    let succeeded = unsafe {
        // A null timezone pointer selects the host's active dynamic timezone, including DST.
        SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut local)
    };
    if succeeded == 0 {
        return Err("Windows could not convert the timestamp using the host timezone".to_owned());
    }
    Ok(LocalCalendar {
        year: i32::from(local.wYear),
        month: u32::from(local.wMonth),
        day: u32::from(local.wDay),
        hour: u32::from(local.wHour),
    })
}

#[cfg(not(any(unix, windows)))]
fn local_calendar(_unix: i64) -> Result<LocalCalendar, String> {
    Err("host-local time conversion is not supported on this platform".to_owned())
}

#[cfg(windows)]
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

pub fn flags(unix: i64) -> Result<ObservationFlags, String> {
    if unix < 0 {
        return Err("negative timestamps are not supported for Memory observations".to_owned());
    }
    let local = local_calendar(unix)?;
    if !(1..=12).contains(&local.month)
        || !(1..=31).contains(&local.day)
        || local.hour > 23
    {
        return Err("the host returned an invalid local calendar value".to_owned());
    }
    Ok(ObservationFlags {
        local_date: format!("{:04}-{:02}-{:02}", local.year, local.month, local.day),
        local_hour: local.hour as u8,
        assistant_style_ok: true,
    })
}

impl ChatStore for ObservingStore {
    fn append(&self, character: &str, conversation: &str, role: &str, text: &str) -> Result<u64, String> {
        let _gate = self.lock_mutations();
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
        let _gate = self.lock_mutations();
        let id = self.inner.append_turn(character, conversation, role, text, turn)?;
        self.observe(character, id, role, text);
        Ok(id)
    }

    fn recent(&self, character: &str, conversation: &str, limit: usize) -> Result<Vec<Message>, String> {
        self.inner.recent(character, conversation, limit)
    }

    fn summary_chunk(
        &self,
        character: &str,
        after_id: u64,
        keep: usize,
        chunk: usize,
    ) -> Result<Vec<(u64, String, String)>, String> {
        self.inner.summary_chunk(character, after_id, keep, chunk)
    }

    fn rewind_turn(&self, character: &str, conversation: &str, turn: &str) -> Result<Option<String>, String> {
        let _gate = self.lock_mutations();
        let (result, doomed) = self
            .inner
            .rewind_turn_with_deleted_ids(character, conversation, turn)?;
        self.invalidate(character, &doomed);
        Ok(result)
    }

    fn rewind_message_ids(&self, character: &str, conversation: &str, turn: &str) -> Result<Vec<u64>, String> {
        self.inner.rewind_message_ids(character, conversation, turn)
    }

    /// Must delegate: the trait default is rewind + append (two commits) and would bypass the
    /// inner store's single-transaction override, so a failed insert could lose the history.
    fn replace_turn(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
        new_text: &str,
        new_turn_id: &str,
        allow_empty: bool,
    ) -> Result<(String, u64), String> {
        let _gate = self.lock_mutations();
        let (text, id, doomed) = self.inner.replace_turn_with_deleted_ids(
            character,
            conversation,
            turn,
            new_text,
            new_turn_id,
            allow_empty,
        )?;
        // Memory learned from the deleted messages must not outlive them (BUG-018).
        self.invalidate(character, &doomed);
        self.observe(character, id, "user", &text);
        Ok((text, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aone_app::{memory_emotion::MemoryEmotionServices, RuntimeBuilder};
    use aone_core::{kernel::SystemClock, CharacterId};
    use aone_emotional_engine::CharacterProfile;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    struct DurableChatStore;

    impl ChatStore for DurableChatStore {
        fn append(&self, _character: &str, _conversation: &str, _role: &str, _text: &str) -> Result<u64, String> {
            Ok(77)
        }

        fn recent(&self, _character: &str, _conversation: &str, _limit: usize) -> Result<Vec<Message>, String> {
            Ok(Vec::new())
        }

        fn replace_turn(
            &self,
            _character: &str,
            _conversation: &str,
            _turn: &str,
            new_text: &str,
            _new_turn_id: &str,
            _allow_empty: bool,
        ) -> Result<(String, u64), String> {
            Ok((format!("atomic:{new_text}"), 88))
        }
    }

    fn test_memory() -> (tempfile::TempDir, aone_app::memory_emotion::MemoryHandle) {
        let directory = tempfile::tempdir().unwrap();
        let profile = CharacterProfile {
            id: CharacterId::new("kira").unwrap(),
            display_name: "AOne".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let emotion_directory = directory.path().join("emotion");
        let checkpoint_store = Arc::new(
            crate::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
                emotion_directory.clone(),
            ),
        );
        let services = MemoryEmotionServices::new(
            checkpoint_store,
            emotion_directory,
            directory.path().join("memory"),
            vec![profile],
            Arc::new(SystemClock),
        )
        .unwrap();
        let (builder, _emotion, memory) = services.register_into(RuntimeBuilder::new());
        drop(builder); // Leave Memory unavailable unless the test needs a worker.
        (directory, memory)
    }

    #[test]
    fn memory_not_ready_does_not_fail_a_durable_chat_append() {
        let (_directory, memory) = test_memory();

        let observing = ObservingStore::new(Arc::new(DurableChatStore), memory.clone());
        assert_eq!(observing.append("kira", "conversation", "user", "hello").unwrap(), 77);
        assert!(memory
            .last_error()
            .unwrap()
            .is_some_and(|error| error.contains("not ready")));
        // BUG-018: invalidation must not proceed when the observation worker cannot be flushed.
        assert!(memory
            .invalidate_messages(&CharacterId::new("kira").unwrap(), &["77".to_owned()])
            .is_err());
        // BUG-017: replace_turn must reach the inner store's atomic override.
        assert_eq!(
            observing
                .replace_turn("kira", "conversation", "t1", "edited", "t2", false)
                .unwrap(),
            ("atomic:edited".to_owned(), 88)
        );
    }

    #[test]
    fn local_date_and_hour_use_the_host_timezone_for_historical_timestamps() {
        for timestamp in [
            0,
            951_782_400, // 2000-02-29 00:00 UTC
            1_800_000_000, // 2027-01-15 08:00 UTC
            1_822_590_000, // 2027 summer; exercises dynamic DST lookup
        ] {
            let value = flags(timestamp).expect("host-local conversion");
            assert_eq!(value.local_date.len(), 10);
            assert!(value.local_date.as_bytes()[4] == b'-');
            assert!(value.local_date.as_bytes()[7] == b'-');
            assert!(value.local_hour <= 23);
        }
    }

    #[test]
    fn local_time_conversion_rejects_negative_timestamps() {
        assert!(flags(-1).is_err());
    }

    struct GatedStore {
        append_entered: std::sync::mpsc::Sender<()>,
        release_append: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
        rewind_entered: std::sync::mpsc::Sender<()>,
    }

    impl ChatStore for GatedStore {
        fn append(&self, _character: &str, _conversation: &str, _role: &str, _text: &str) -> Result<u64, String> {
            let _ = self.append_entered.send(());
            let _ = self
                .release_append
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .recv();
            Ok(1)
        }

        fn recent(&self, _character: &str, _conversation: &str, _limit: usize) -> Result<Vec<Message>, String> {
            Ok(Vec::new())
        }

        fn rewind_turn_with_deleted_ids(
            &self,
            _character: &str,
            _conversation: &str,
            _turn: &str,
        ) -> Result<(Option<String>, Vec<u64>), String> {
            let _ = self.rewind_entered.send(());
            Ok((Some("original".to_owned()), vec![1]))
        }
    }

    #[test]
    fn rewind_waits_for_an_in_flight_append_and_observation() {
        use std::sync::mpsc::{channel, RecvTimeoutError};
        use std::time::Duration;

        let (_directory, memory) = test_memory();
        let (append_tx, append_rx) = channel();
        let (release_tx, release_rx) = channel();
        let (rewind_tx, rewind_rx) = channel();
        let observing = Arc::new(ObservingStore::new(
            Arc::new(GatedStore {
                append_entered: append_tx,
                release_append: Mutex::new(release_rx),
                rewind_entered: rewind_tx,
            }),
            memory,
        ));
        let appender = Arc::clone(&observing);
        let append_thread = std::thread::spawn(move || {
            appender.append("kira", "conversation", "user", "hello")
        });
        append_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("append entered the inner store");
        let rewriter = Arc::clone(&observing);
        let rewind_thread = std::thread::spawn(move || {
            rewriter.rewind_turn("kira", "conversation", "turn-1")
        });
        assert_eq!(
            rewind_rx.recv_timeout(Duration::from_millis(100)),
            Err(RecvTimeoutError::Timeout),
            "rewind must not overtake an append whose observation has not been enqueued yet"
        );
        let _ = release_tx.send(());
        assert_eq!(append_thread.join().unwrap(), Ok(1));
        rewind_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("rewind proceeds after append+observe completes");
        assert_eq!(rewind_thread.join().unwrap(), Ok(Some("original".to_owned())));
    }
}

