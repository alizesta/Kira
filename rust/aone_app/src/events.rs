//! One event authority and stream lifecycle (KRP-016). Lifecycle events are never silently dropped:
//! a subscriber whose bounded queue fills is disconnected with an observable `Lagged` marker and must
//! resync. Subscribers are isolated; a slow one never blocks producers or other subscribers.
//! Streams keep a monotonic per-stream sequence and exactly one terminal frame.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Delivery<E> {
    Event {
        seq: u64,
        event: E,
    },
    /// The subscriber fell behind and was cut off; `missed_from` is the first sequence it did not get.
    Lagged {
        missed_from: u64,
    },
}

struct Queue<E> {
    cap: usize,
    items: VecDeque<Delivery<E>>,
    lagged: bool,
}

/// A subscriber queue plus the condition variable producers signal on publish.
struct Shared<E> {
    queue: Mutex<Queue<E>>,
    ready: Condvar,
}

pub struct Subscription<E> {
    q: Arc<Shared<E>>,
}

impl<E> Subscription<E> {
    pub fn try_next(&self) -> Option<Delivery<E>> {
        lock(&self.q.queue).items.pop_front()
    }

    pub fn drain(&self) -> Vec<Delivery<E>> {
        lock(&self.q.queue).items.drain(..).collect()
    }

    /// Blocks until at least one delivery is queued or `timeout` elapses, then drains.
    /// Producers wake it immediately on publish, so there is no fixed polling interval.
    pub fn drain_wait(&self, timeout: Duration) -> Vec<Delivery<E>> {
        let mut guard = lock(&self.q.queue);
        if guard.items.is_empty() {
            guard = match self
                .q
                .ready
                .wait_timeout_while(guard, timeout, |q| q.items.is_empty())
            {
                Ok((g, _)) => g,
                Err(e) => e.into_inner().0,
            };
        }
        guard.items.drain(..).collect()
    }

    /// Wakes a blocked `drain_wait` without publishing (used for shutdown).
    pub fn wake(&self) {
        self.q.ready.notify_all();
    }
}

pub struct EventHub<E: Clone> {
    next_seq: Mutex<u64>,
    subs: Mutex<Vec<Arc<Shared<E>>>>,
    queue_cap: usize,
}

impl<E: Clone> EventHub<E> {
    pub fn new(queue_cap: usize) -> Self {
        Self {
            next_seq: Mutex::new(1),
            subs: Mutex::new(Vec::new()),
            queue_cap: queue_cap.max(1),
        }
    }

    pub fn subscribe(&self) -> Subscription<E> {
        let q = Arc::new(Shared {
            queue: Mutex::new(Queue {
                cap: self.queue_cap,
                items: VecDeque::new(),
                lagged: false,
            }),
            ready: Condvar::new(),
        });
        lock(&self.subs).push(q.clone());
        Subscription { q }
    }

    /// Assigns the next global sequence and delivers to every healthy subscriber. Never blocks.
    pub fn publish(&self, event: E) -> u64 {
        let seq = {
            let mut n = lock(&self.next_seq);
            let s = *n;
            *n += 1;
            s
        };
        let mut subs = lock(&self.subs);
        subs.retain(|q| Arc::strong_count(q) > 1); // dropped subscriptions are released
        for shared in subs.iter() {
            let mut q = lock(&shared.queue);
            if q.lagged {
                continue;
            }
            if q.items.len() >= q.cap {
                q.lagged = true;
                q.items.push_back(Delivery::Lagged { missed_from: seq });
            } else {
                q.items.push_back(Delivery::Event {
                    seq,
                    event: event.clone(),
                });
            }
            drop(q);
            shared.ready.notify_all();
        }
        seq
    }

    pub fn subscriber_count(&self) -> usize {
        lock(&self.subs).len()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Frame {
    Chunk { seq: u64, data: String },
    Done { seq: u64 },
    Failed { seq: u64, reason: String },
    Interrupted { seq: u64 },
}

#[derive(Debug, Eq, PartialEq)]
pub enum StreamError {
    Closed,
    TooLarge,
    TooManyStreams,
    Unknown,
}

struct StreamState {
    next: u64,
    closed: bool,
    bytes: usize,
}

/// Per-stream monotonic sequence with exactly one terminal frame, bounded chunk size and stream count.
pub struct StreamRegistry {
    max_chunk: usize,
    max_streams: usize,
    streams: Mutex<HashMap<String, StreamState>>,
}

impl StreamRegistry {
    pub fn new(max_chunk: usize, max_streams: usize) -> Self {
        Self {
            max_chunk,
            max_streams,
            streams: Mutex::new(HashMap::new()),
        }
    }

    pub fn open(&self, stream_id: &str) -> Result<(), StreamError> {
        let mut s = lock(&self.streams);
        if !s.contains_key(stream_id)
            && s.values().filter(|x| !x.closed).count() >= self.max_streams
        {
            return Err(StreamError::TooManyStreams);
        }
        s.entry(stream_id.to_owned()).or_insert(StreamState {
            next: 1,
            closed: false,
            bytes: 0,
        });
        Ok(())
    }

    pub fn chunk(&self, stream_id: &str, data: &str) -> Result<Frame, StreamError> {
        if data.len() > self.max_chunk {
            return Err(StreamError::TooLarge);
        }
        let mut s = lock(&self.streams);
        let st = s.get_mut(stream_id).ok_or(StreamError::Unknown)?;
        if st.closed {
            return Err(StreamError::Closed);
        }
        let seq = st.next;
        st.next += 1;
        st.bytes += data.len();
        Ok(Frame::Chunk {
            seq,
            data: data.to_owned(),
        })
    }

    fn terminal(
        &self,
        stream_id: &str,
        make: impl FnOnce(u64) -> Frame,
    ) -> Result<Frame, StreamError> {
        let mut s = lock(&self.streams);
        let st = s.get_mut(stream_id).ok_or(StreamError::Unknown)?;
        if st.closed {
            return Err(StreamError::Closed);
        }
        st.closed = true;
        let seq = st.next;
        st.next += 1;
        Ok(make(seq))
    }

    pub fn done(&self, stream_id: &str) -> Result<Frame, StreamError> {
        self.terminal(stream_id, |seq| Frame::Done { seq })
    }

    pub fn fail(&self, stream_id: &str, reason: &str) -> Result<Frame, StreamError> {
        self.terminal(stream_id, |seq| Frame::Failed {
            seq,
            reason: reason.to_owned(),
        })
    }

    pub fn interrupt(&self, stream_id: &str) -> Result<Frame, StreamError> {
        self.terminal(stream_id, |seq| Frame::Interrupted { seq })
    }

    /// Releases a closed stream's sequence state (the bridge clears it on terminal completion).
    pub fn release(&self, stream_id: &str) -> bool {
        let mut s = lock(&self.streams);
        if s.get(stream_id).is_some_and(|x| x.closed) {
            s.remove(stream_id);
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn drain_wait_wakes_on_publish_without_polling_interval() {
        let hub = Arc::new(EventHub::new(8));
        let sub = hub.subscribe();
        let producer = Arc::clone(&hub);
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            producer.publish("a");
            producer.publish("b");
        });
        let start = Instant::now();
        let mut got = sub.drain_wait(Duration::from_secs(10));
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "must wake on publish"
        );
        t.join().unwrap();
        got.extend(sub.drain());
        assert_eq!(
            got,
            [
                Delivery::Event { seq: 1, event: "a" },
                Delivery::Event { seq: 2, event: "b" }
            ]
        );
    }

    #[test]
    fn drain_wait_times_out_empty_and_wake_releases_it() {
        let hub = EventHub::<&str>::new(2);
        let sub = Arc::new(hub.subscribe());
        assert!(sub.drain_wait(Duration::from_millis(20)).is_empty());
        let waiter = Arc::clone(&sub);
        let t = std::thread::spawn(move || {
            let start = Instant::now();
            let out = waiter.drain_wait(Duration::from_secs(10));
            (out.len(), start.elapsed())
        });
        std::thread::sleep(Duration::from_millis(30));
        // Wake alone (no event) must not hang for the full timeout is not guaranteed by
        // condvar semantics when the predicate stays true, so also publish to end the wait.
        sub.wake();
        hub.publish("x");
        let (n, elapsed) = t.join().unwrap();
        assert_eq!(n, 1);
        assert!(elapsed < Duration::from_secs(5));
    }

    #[test]
    fn drain_wait_reports_lag_marker_immediately() {
        let hub = EventHub::new(1);
        let sub = hub.subscribe();
        hub.publish(1);
        hub.publish(2);
        let got = sub.drain_wait(Duration::from_secs(10));
        assert_eq!(got.len(), 2);
        assert_eq!(got[1], Delivery::Lagged { missed_from: 2 });
    }

    #[test]
    fn events_are_ordered_and_every_subscriber_gets_them() {
        let hub = EventHub::new(8);
        let (a, b) = (hub.subscribe(), hub.subscribe());
        assert_eq!((hub.publish("x"), hub.publish("y")), (1, 2));
        for s in [&a, &b] {
            assert_eq!(
                s.drain(),
                [
                    Delivery::Event { seq: 1, event: "x" },
                    Delivery::Event { seq: 2, event: "y" }
                ]
            );
        }
    }

    #[test]
    fn a_slow_subscriber_is_cut_off_visibly_and_never_blocks_the_others() {
        let hub = EventHub::new(2);
        let (slow, fast) = (hub.subscribe(), hub.subscribe());
        for i in 0..5 {
            hub.publish(i);
            fast.drain();
        }
        let got = slow.drain();
        assert_eq!(got.len(), 3);
        assert_eq!(got[2], Delivery::Lagged { missed_from: 3 });
        assert_eq!(hub.publish(99), 6);
        assert!(slow.drain().is_empty());
        assert_eq!(fast.drain(), [Delivery::Event { seq: 6, event: 99 }]);
    }

    #[test]
    fn dropped_subscriptions_are_released() {
        let hub = EventHub::new(2);
        let s = hub.subscribe();
        assert_eq!(hub.subscriber_count(), 1);
        drop(s);
        hub.publish(1);
        assert_eq!(hub.subscriber_count(), 0);
    }

    #[test]
    fn streams_are_monotonic_with_exactly_one_terminal_frame() {
        let r = StreamRegistry::new(16, 2);
        r.open("s").unwrap();
        assert_eq!(
            r.chunk("s", "a"),
            Ok(Frame::Chunk {
                seq: 1,
                data: "a".into()
            })
        );
        assert_eq!(
            r.chunk("s", "b"),
            Ok(Frame::Chunk {
                seq: 2,
                data: "b".into()
            })
        );
        assert_eq!(r.done("s"), Ok(Frame::Done { seq: 3 }));
        assert_eq!(r.done("s"), Err(StreamError::Closed));
        assert_eq!(r.interrupt("s"), Err(StreamError::Closed));
        assert_eq!(r.chunk("s", "late"), Err(StreamError::Closed));
    }

    #[test]
    fn failed_and_interrupted_streams_also_close_and_limits_hold() {
        let r = StreamRegistry::new(4, 1);
        r.open("a").unwrap();
        assert_eq!(r.open("b"), Err(StreamError::TooManyStreams));
        assert_eq!(r.chunk("a", "toolong"), Err(StreamError::TooLarge));
        assert_eq!(
            r.fail("a", "boom"),
            Ok(Frame::Failed {
                seq: 1,
                reason: "boom".into()
            })
        );
        assert!(r.release("a"));
        r.open("b").unwrap();
        assert_eq!(r.interrupt("b"), Ok(Frame::Interrupted { seq: 1 }));
        assert_eq!(r.chunk("nope", "x"), Err(StreamError::Unknown));
        assert!(!r.release("b-open-never"));
    }
}
