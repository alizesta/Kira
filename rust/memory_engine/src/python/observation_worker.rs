use super::*;
use std::collections::VecDeque;
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};

const OBSERVATION_QUEUE_CAPACITY: usize = 5_000;
const MAX_BACKFILL_BATCH: usize = 500;
const MAX_DIAGNOSTICS: usize = 64;

#[derive(Clone)]
pub(super) struct ObservationRow {
    message_id: String,
    role: String,
    content: String,
    timestamp: i64,
    flags: ObservationFlags,
}

pub(super) enum ObservationJob {
    Observe(ObservationRow),
    Backfill {
        rows_json: String,
        now: i64,
        reply: SyncSender<Result<String, String>>,
    },
    Flush(SyncSender<Vec<String>>),
    Stop(SyncSender<Vec<String>>),
}

pub(super) struct ObservationWorker {
    sender: SyncSender<ObservationJob>,
    join: Option<JoinHandle<()>>,
}

impl ObservationWorker {
    pub(super) fn start(store: Arc<MemoryStore>, character: CharacterId) -> Result<Self, String> {
        let (sender, receiver) = mpsc::sync_channel::<ObservationJob>(OBSERVATION_QUEUE_CAPACITY);
        let join = thread::Builder::new()
            .name(format!("kira-memory-observe-{}", character.as_str()))
            .spawn(move || {
                let mut diagnostics = VecDeque::<String>::new();
                while let Ok(job) = receiver.recv() {
                    match job {
                        ObservationJob::Observe(row) => {
                            if let Err(error) = ingest::observe_message(
                                &store,
                                &character,
                                &row.message_id,
                                &row.role,
                                &row.content,
                                row.timestamp,
                                &row.flags,
                            ) {
                                push_diagnostic(&mut diagnostics, error.to_string());
                            }
                        }
                        ObservationJob::Backfill {
                            rows_json,
                            now,
                            reply,
                        } => {
                            let result = process_backfill(&store, &character, &rows_json, now);
                            let _ = reply.send(result);
                        }
                        ObservationJob::Flush(reply) => {
                            let _ = reply.send(drain_diagnostics(&mut diagnostics));
                        }
                        ObservationJob::Stop(reply) => {
                            let _ = reply.send(drain_diagnostics(&mut diagnostics));
                            break;
                        }
                    }
                }
            })
            .map_err(|error| format!("could not start native observation worker: {error}"))?;
        Ok(Self {
            sender,
            join: Some(join),
        })
    }

    pub(super) fn enqueue(
        &self,
        message_id: String,
        role: String,
        content: String,
        timestamp: i64,
        flags: ObservationFlags,
    ) -> Result<(), String> {
        self.sender
            .try_send(ObservationJob::Observe(ObservationRow {
                message_id,
                role,
                content,
                timestamp,
                flags,
            }))
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => "native observation queue is full".to_owned(),
                mpsc::TrySendError::Disconnected(_) => {
                    "native observation worker has stopped".to_owned()
                }
            })
    }

    pub(super) fn sender(&self) -> SyncSender<ObservationJob> {
        self.sender.clone()
    }

    pub(super) fn shutdown(mut self) -> Result<Vec<String>, String> {
        let (reply, receiver) = mpsc::sync_channel(1);
        self.sender
            .send(ObservationJob::Stop(reply))
            .map_err(|_| "native observation worker has stopped before shutdown".to_owned())?;
        let diagnostics = receiver
            .recv()
            .map_err(|_| "native observation worker did not acknowledge shutdown".to_owned())?;
        if let Some(join) = self.join.take() {
            join.join()
                .map_err(|_| "native observation worker panicked".to_owned())?;
        }
        Ok(diagnostics)
    }
}

pub(super) fn flush(sender: SyncSender<ObservationJob>) -> Result<Vec<String>, String> {
    let (reply, receiver) = mpsc::sync_channel(1);
    sender
        .send(ObservationJob::Flush(reply))
        .map_err(|_| "native observation worker has stopped".to_owned())?;
    receiver
        .recv()
        .map_err(|_| "native observation worker did not acknowledge flush".to_owned())
}

pub(super) fn backfill(
    sender: SyncSender<ObservationJob>,
    rows_json: String,
    now: i64,
) -> Result<String, String> {
    let (reply, receiver) = mpsc::sync_channel(1);
    sender
        .send(ObservationJob::Backfill {
            rows_json,
            now,
            reply,
        })
        .map_err(|_| "native observation worker has stopped".to_owned())?;
    receiver
        .recv()
        .map_err(|_| "native backfill worker did not return a result".to_owned())?
}

pub(super) fn process_backfill(
    store: &MemoryStore,
    character: &CharacterId,
    rows_json: &str,
    now: i64,
) -> Result<String, String> {
    let value: Value = serde_json::from_str(rows_json).map_err(|error| error.to_string())?;
    let rows = value
        .as_array()
        .ok_or_else(|| "backfill rows must be an array".to_owned())?;
    if rows.len() > MAX_BACKFILL_BATCH {
        return Err("backfill batch exceeds 500 rows".to_owned());
    }
    let watermark = store
        .get_meta(character, "history_watermark")
        .map_err(|error| error.to_string())?
        .unwrap_or_else(|| "0".to_owned())
        .parse::<i64>()
        .map_err(|_| "history watermark is not numeric".to_owned())?;
    let mut processed = 0usize;
    let mut latest = watermark;
    let mut parsed = Vec::with_capacity(rows.len());
    for row in rows {
        let object = row
            .as_object()
            .ok_or_else(|| "backfill row must be an object".to_owned())?;
        let id_value = object
            .get("id")
            .ok_or_else(|| "backfill row has no id".to_owned())?;
        let id = id_value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| id_value.to_string());
        let numeric_id = id
            .parse::<i64>()
            .map_err(|_| "chat message IDs must be numeric".to_owned())?;
        if numeric_id < 0 {
            return Err("chat message IDs must be non-negative".to_owned());
        }
        parsed.push((
            numeric_id,
            id,
            object
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            object
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            object
                .get("local_date")
                .and_then(Value::as_str)
                .unwrap_or("1970-01-01")
                .to_owned(),
            object
                .get("local_hour")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(23) as u8,
            object
                .get("assistant_style_ok")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            object
                .get("timestamp")
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))
                })
                .unwrap_or(now)
                .max(0),
        ));
    }
    for (numeric_id, id, role, content, local_date, local_hour, style_ok, message_time) in parsed {
        if numeric_id <= watermark {
            continue;
        }
        let flags = ObservationFlags {
            local_date,
            local_hour,
            assistant_style_ok: style_ok,
        };
        ingest::observe_message(store, character, &id, &role, &content, message_time, &flags)
            .map_err(|error| error.to_string())?;
        processed += 1;
        latest = latest.max(numeric_id);
    }
    if latest > watermark {
        store
            .set_meta(character, "history_watermark", &latest.to_string())
            .map_err(|error| error.to_string())?;
    }
    Ok(json!({"processed":processed,"watermark":latest}).to_string())
}

fn push_diagnostic(diagnostics: &mut VecDeque<String>, message: String) {
    if diagnostics.len() >= MAX_DIAGNOSTICS {
        diagnostics.pop_front();
    }
    diagnostics.push_back(message);
}

fn drain_diagnostics(diagnostics: &mut VecDeque<String>) -> Vec<String> {
    diagnostics.drain(..).collect()
}
