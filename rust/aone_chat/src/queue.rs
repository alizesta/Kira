//! Per-session FIFO admission and exactly-once response lifecycle.
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChatRequest {
    pub request_id: String,
    pub session_id: String,
    pub character_id: String,
    pub conversation_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Submission {
    Dispatched,
    Queued,
    Full,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QueueError {
    EmptyId,
    Duplicate,
    CharacterMismatch,
}

#[derive(Default)]
struct Lane {
    character: String,
    pending: VecDeque<ChatRequest>,
    active: Option<String>,
}

/// One lane per session: a busy character never blocks another, and a session is bound to
/// exactly one character for its lifetime.
pub struct ChatQueues {
    lanes: HashMap<String, Lane>,
    known: HashSet<String>,
    order: VecDeque<String>,
    max_pending: usize,
    history: usize,
}

impl ChatQueues {
    pub fn new(max_pending: usize) -> Self {
        Self {
            lanes: HashMap::new(),
            known: HashSet::new(),
            order: VecDeque::new(),
            max_pending,
            history: 512,
        }
    }

    pub fn pending(&self, session: &str) -> usize {
        self.lanes.get(session).map_or(0, |l| l.pending.len())
    }

    pub fn submit(&mut self, req: ChatRequest) -> Result<Submission, QueueError> {
        if req.request_id.trim().is_empty() || req.session_id.trim().is_empty() {
            return Err(QueueError::EmptyId);
        }
        if self.known.contains(&req.request_id) {
            return Err(QueueError::Duplicate);
        }
        let lane = self
            .lanes
            .entry(req.session_id.clone())
            .or_insert_with(|| Lane {
                character: req.character_id.clone(),
                ..Lane::default()
            });
        if lane.character != req.character_id {
            return Err(QueueError::CharacterMismatch);
        }
        let result = if lane.active.is_some() || !lane.pending.is_empty() {
            if lane.pending.len() >= self.max_pending {
                return Ok(Submission::Full);
            }
            lane.pending.push_back(req.clone());
            Submission::Queued
        } else {
            lane.active = Some(req.request_id.clone());
            Submission::Dispatched
        };
        self.remember(req.request_id);
        Ok(result)
    }

    fn remember(&mut self, id: String) {
        self.known.insert(id.clone());
        self.order.push_back(id);
        while self.order.len() > self.history {
            if let Some(old) = self.order.pop_front() {
                self.known.remove(&old);
            }
        }
    }

    /// Mark the active request done and hand back the next queued one (now active).
    pub fn finish(&mut self, session: &str, request_id: &str) -> Option<ChatRequest> {
        let lane = self.lanes.get_mut(session)?;
        if lane.active.as_deref() != Some(request_id) {
            return None;
        }
        lane.active = None;
        let next = lane.pending.pop_front()?;
        lane.active = Some(next.request_id.clone());
        Some(next)
    }

    pub fn clear(&mut self, session: &str) {
        if let Some(l) = self.lanes.get_mut(session) {
            l.pending.clear();
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Frame {
    /// Only the newly accepted UTF-8 fragment is carried; `received` is cumulative buffered bytes.
    /// Per-event and per-response caps keep a single provider chunk from creating a huge IPC event.
    Chunk {
        chunk: String,
        received: usize,
        truncated: bool,
    },
    Final {
        content: String,
        status: Status,
        truncated: bool,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Completed,
    Failed,
    Cancelled,
}

/// Hard cap on the streamed text retained or delivered for one response.
pub const MAX_STREAMED_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
/// A single event never carries more than 64 KiB of UTF-8 text.
pub const MAX_STREAM_CHUNK_BYTES: usize = 64 * 1024;

fn utf8_prefix(value: &str, byte_limit: usize) -> &str {
    let mut end = value.len().min(byte_limit);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

struct Live {
    session: String,
    buffer: String,
    truncated: bool,
}

/// Aggregates streamed chunks; a terminal removes the request so late chunks and duplicate
/// terminals are ignored.
const MAX_TERMINAL_HISTORY: usize = 1024;

pub struct ResponseTracker {
    live: HashMap<String, Live>,
    done: HashSet<String>,
    done_order: VecDeque<String>,
}

impl Default for ResponseTracker {
    fn default() -> Self {
        Self {
            live: HashMap::new(),
            done: HashSet::new(),
            done_order: VecDeque::new(),
        }
    }
}

impl ResponseTracker {
    pub fn begin(&mut self, request_id: &str, session: &str) -> bool {
        if request_id.is_empty()
            || session.is_empty()
            || self.live.contains_key(request_id)
            || self.done.contains(request_id)
        {
            return false;
        }
        self.live.insert(
            request_id.into(),
            Live {
                session: session.into(),
                buffer: String::new(),
                truncated: false,
            },
        );
        true
    }

    pub fn chunk(&mut self, request_id: &str, session: &str, chunk: &str) -> Option<Frame> {
        let l = self
            .live
            .get_mut(request_id)
            .filter(|l| l.session == session)?;
        let event_chunk = utf8_prefix(chunk, MAX_STREAM_CHUNK_BYTES);
        let remaining = MAX_STREAMED_RESPONSE_BYTES.saturating_sub(l.buffer.len());
        let accepted = utf8_prefix(event_chunk, remaining);
        let truncated = accepted.len() < chunk.len();
        l.buffer.push_str(accepted);
        l.truncated |= truncated;
        Some(Frame::Chunk {
            chunk: accepted.to_owned(),
            received: l.buffer.len(),
            truncated: l.truncated,
        })
    }

    /// `text` is the provider's final text; streamed chunks are kept when it is empty.
    pub fn finish(
        &mut self,
        request_id: &str,
        session: &str,
        status: Status,
        text: &str,
    ) -> Option<Frame> {
        if self
            .live
            .get(request_id)
            .is_none_or(|l| l.session != session)
        {
            return None;
        }
        let l = self.live.remove(request_id)?;
        let terminal_id = request_id.to_owned();
        if self.done.insert(terminal_id.clone()) {
            self.done_order.push_back(terminal_id);
            while self.done_order.len() > MAX_TERMINAL_HISTORY {
                if let Some(expired) = self.done_order.pop_front() {
                    self.done.remove(&expired);
                }
            }
        }
        let (content, truncated) = if text.is_empty() {
            (l.buffer, l.truncated)
        } else {
            let content = utf8_prefix(text, MAX_STREAMED_RESPONSE_BYTES);
            (content.to_owned(), content.len() < text.len())
        };
        Some(Frame::Final {
            content,
            status,
            truncated,
        })
    }
}


#[cfg(test)]
mod response_tracker_tests {
    use super::{
        Frame, ResponseTracker, Status, MAX_STREAM_CHUNK_BYTES, MAX_STREAMED_RESPONSE_BYTES,
    };

    #[test]
    fn response_tracker_emits_one_terminal_and_ignores_late_chunks() {
        let mut tracker = ResponseTracker::default();
        assert!(tracker.begin("req-1", "session-1"));
        assert!(matches!(tracker.chunk("req-1", "session-1", "hel"), Some(Frame::Chunk { .. })));
        assert_eq!(
            tracker.finish("req-1", "session-1", Status::Completed, "hello"),
            Some(Frame::Final {
                content: "hello".into(),
                status: Status::Completed,
                truncated: false
            })
        );
        assert_eq!(tracker.finish("req-1", "session-1", Status::Cancelled, ""), None);
        assert_eq!(tracker.chunk("req-1", "session-1", "late"), None);
        assert!(!tracker.begin("req-1", "session-1"));
    }

    #[test]
    fn terminal_deduplication_history_is_bounded() {
        let mut tracker = ResponseTracker::default();
        for index in 0..1025 {
            let id = format!("req-{index}");
            assert!(tracker.begin(&id, "session-1"));
            assert!(tracker.finish(&id, "session-1", Status::Completed, "").is_some());
        }
        // The oldest terminal ID has aged out of the bounded deduplication window.
        // Production request IDs are monotonic and are not reused.
        assert!(tracker.begin("req-0", "session-1"));
    }

    #[test]
    fn streamed_buffer_is_capped_but_chunks_keep_flowing() {
        let mut tracker = ResponseTracker::default();
        assert!(tracker.begin("req-1", "session-1"));
        // Each event is capped per chunk; the response buffer is capped separately.
        let big = "x".repeat(super::MAX_STREAMED_RESPONSE_BYTES);
        assert_eq!(
            tracker.chunk("req-1", "session-1", &big),
            Some(Frame::Chunk {
                chunk: big[..MAX_STREAM_CHUNK_BYTES].to_owned(),
                received: MAX_STREAM_CHUNK_BYTES,
                truncated: true,
            })
        );
        let piece = "x".repeat(MAX_STREAM_CHUNK_BYTES);
        let mut received = MAX_STREAM_CHUNK_BYTES;
        while received < super::MAX_STREAMED_RESPONSE_BYTES {
            let Some(Frame::Chunk { received: r, .. }) =
                tracker.chunk("req-1", "session-1", &piece)
            else {
                panic!("chunk frame");
            };
            received = r;
        }
        assert_eq!(received, super::MAX_STREAMED_RESPONSE_BYTES);
        // Over the cap: still forwarded as a frame, not buffered.
        assert_eq!(
            tracker.chunk("req-1", "session-1", "y"),
            Some(Frame::Chunk {
                chunk: String::new(),
                received: super::MAX_STREAMED_RESPONSE_BYTES,
                truncated: true,
            })
        );
        assert_eq!(
            tracker.finish("req-1", "session-1", Status::Completed, "final"),
            Some(Frame::Final {
                content: "final".into(),
                status: Status::Completed,
                truncated: false,
            })
        );
    }

    #[test]
    fn response_and_event_payloads_are_bounded_at_utf8_boundaries() {
        let mut tracker = ResponseTracker::default();
        assert!(tracker.begin("req-bounded", "session-1"));
        let oversized = format!("{}🧠", "a".repeat(MAX_STREAM_CHUNK_BYTES));
        let frame = tracker.chunk("req-bounded", "session-1", &oversized).unwrap();
        let Frame::Chunk { chunk, received, truncated } = frame else {
            panic!("expected a chunk frame");
        };
        assert!(chunk.len() <= MAX_STREAM_CHUNK_BYTES);
        assert!(chunk.is_char_boundary(chunk.len()));
        assert_eq!(received, chunk.len());
        assert!(truncated);

        let final_text = "z".repeat(MAX_STREAMED_RESPONSE_BYTES + 17);
        let Frame::Final { content, truncated, .. } = tracker
            .finish("req-bounded", "session-1", Status::Completed, &final_text)
            .unwrap()
        else {
            panic!("expected a final frame");
        };
        assert_eq!(content.len(), MAX_STREAMED_RESPONSE_BYTES);
        assert!(truncated);
    }

    #[test]
    fn chunks_and_terminals_are_session_scoped() {
        let mut tracker = ResponseTracker::default();
        assert!(tracker.begin("req-1", "session-a"));
        assert_eq!(tracker.chunk("req-1", "session-b", "wrong"), None);
        assert_eq!(tracker.finish("req-1", "session-b", Status::Failed, ""), None);
        assert!(tracker.chunk("req-1", "session-a", "right").is_some());
    }
}
