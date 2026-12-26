use crate::{AudioBuffer, AudioError, AudioResult, SampleFormat};
use std::cell::UnsafeCell;
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
pub struct SpscQueue;
struct QueueInner<T> {
    slots: Box<[UnsafeCell<MaybeUninit<T>>]>, capacity: usize,
    head: AtomicUsize, tail: AtomicUsize, producer_closed: AtomicBool, consumer_closed: AtomicBool, pushes: AtomicU64, pops: AtomicU64, full: AtomicU64,
}
// SAFETY: `SpscProducer` and `SpscConsumer` are `!Sync` (via `PhantomData<Cell<()>>`) and
// every queue pair has exactly one producer endpoint and one consumer endpoint. The producer
// only writes the slot at `head % capacity` before publishing `head` with `Release`; the
// consumer only reads slots at `tail % capacity` after observing `head` with `Acquire`. The
// consumer returns the slot with `Release` before the producer can observe `tail` with
// `Acquire` and reuse it, so no slot is accessed concurrently. `T: Send` permits moving the
// initialized values between the two endpoints. Capacity is validated to fit in the index
// arithmetic (`>= 2` and `<= isize::MAX`) in `SpscQueue::new`.
unsafe impl<T: Send> Send for QueueInner<T> {}
unsafe impl<T: Send> Sync for QueueInner<T> {}
impl<T> Drop for QueueInner<T> {
    fn drop(&mut self) {
        let mut tail = *self.tail.get_mut();
        let head = *self.head.get_mut();
        while tail != head {
            let index = tail % self.capacity;
            // SAFETY: the unread published range contains initialized values.
            unsafe { self.slots[index].get_mut().assume_init_drop(); }
            tail = tail.wrapping_add(1);
        }
    }
}
pub struct SpscProducer<T> { inner: Arc<QueueInner<T>>, _not_sync: PhantomData<std::cell::Cell<()>> }
pub struct SpscConsumer<T> { inner: Arc<QueueInner<T>>, _not_sync: PhantomData<std::cell::Cell<()>> }
impl SpscQueue {
    pub fn new<T>(capacity: usize) -> AudioResult<(SpscProducer<T>, SpscConsumer<T>)> {
        if capacity < 2 || capacity > isize::MAX as usize { return Err(AudioError::InvalidConfiguration("SPSC capacity must be at least two")); }
        let slots = (0..capacity).map(|_| UnsafeCell::new(MaybeUninit::uninit())).collect::<Vec<_>>().into_boxed_slice();
        let inner = Arc::new(QueueInner { slots, capacity, head: AtomicUsize::new(0), tail: AtomicUsize::new(0), producer_closed: AtomicBool::new(false), consumer_closed: AtomicBool::new(false), pushes: AtomicU64::new(0), pops: AtomicU64::new(0), full: AtomicU64::new(0) });
        Ok((SpscProducer { inner: Arc::clone(&inner), _not_sync: PhantomData }, SpscConsumer { inner, _not_sync: PhantomData }))
    }
}
impl<T> SpscProducer<T> {
    pub fn try_push(&mut self, item: T) -> Result<(), T> {
        if self.inner.consumer_closed.load(Ordering::Acquire) { return Err(item); }
        let head = self.inner.head.load(Ordering::Relaxed);
        let tail = self.inner.tail.load(Ordering::Acquire);
        if head.wrapping_sub(tail) >= self.inner.capacity { self.inner.full.fetch_add(1, Ordering::Relaxed); return Err(item); }
        let index = head % self.inner.capacity;
        // SAFETY: only this producer writes the slot before publishing head.
        unsafe { (*self.inner.slots[index].get()).write(item); }
        self.inner.head.store(head.wrapping_add(1), Ordering::Release);
        self.inner.pushes.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
    pub fn metrics(&self) -> QueueMetrics { QueueMetrics::from_inner(&self.inner) }
    pub fn consumer_is_closed(&self) -> bool { self.inner.consumer_closed.load(Ordering::Acquire) }
}
impl<T> SpscConsumer<T> {
    pub fn try_pop(&mut self) -> Option<T> {
        let tail = self.inner.tail.load(Ordering::Relaxed);
        let head = self.inner.head.load(Ordering::Acquire);
        if tail == head { return None; }
        let index = tail % self.inner.capacity;
        // SAFETY: acquire observes the initialized slot; consumer uniquely reads it.
        let item = unsafe { (*self.inner.slots[index].get()).assume_init_read() };
        self.inner.tail.store(tail.wrapping_add(1), Ordering::Release);
        self.inner.pops.fetch_add(1, Ordering::Relaxed);
        Some(item)
    }
    pub fn metrics(&self) -> QueueMetrics { QueueMetrics::from_inner(&self.inner) }
    pub fn is_closed(&self) -> bool { self.inner.producer_closed.load(Ordering::Acquire) && self.inner.tail.load(Ordering::Acquire) == self.inner.head.load(Ordering::Acquire) }
}
impl<T> Drop for SpscProducer<T> { fn drop(&mut self) { self.inner.producer_closed.store(true, Ordering::Release); } }
impl<T> Drop for SpscConsumer<T> { fn drop(&mut self) { self.inner.consumer_closed.store(true, Ordering::Release); } }
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QueueMetrics { pub pushed: u64, pub popped: u64, pub full_attempts: u64, pub queued: usize, pub capacity: usize }
impl QueueMetrics {
    fn from_inner<T>(inner: &QueueInner<T>) -> Self {
        let head = inner.head.load(Ordering::Acquire);
        let tail = inner.tail.load(Ordering::Acquire);
        Self { pushed: inner.pushes.load(Ordering::Relaxed), popped: inner.pops.load(Ordering::Relaxed), full_attempts: inner.full.load(Ordering::Relaxed), queued: head.wrapping_sub(tail).min(inner.capacity), capacity: inner.capacity }
    }
}
pub struct BufferPoolAcquire { consumer: SpscConsumer<AudioBuffer> }
pub struct BufferPoolReturn { producer: SpscProducer<AudioBuffer> }
pub fn create_buffer_pool(format: SampleFormat, count: usize, samples_per_buffer: usize) -> AudioResult<(BufferPoolAcquire, BufferPoolReturn)> {
    if count == 0 || samples_per_buffer == 0 { return Err(AudioError::InvalidConfiguration("pool dimensions must be non-zero")); }
    let (mut producer, consumer) = SpscQueue::new(count)?;
    for _ in 0..count {
        if producer.try_push(AudioBuffer::new(format, samples_per_buffer)).is_err() { return Err(AudioError::InvalidConfiguration("pool initialization failed")); }
    }
    Ok((BufferPoolAcquire { consumer }, BufferPoolReturn { producer }))
}
impl BufferPoolAcquire {
    /// None means exhaustion; the callback must count and drop this quantum.
    pub fn acquire(&mut self) -> Option<AudioBuffer> { self.consumer.try_pop() }
}
impl BufferPoolReturn {
    /// A full return queue indicates duplicate/foreign ownership or a broken pipeline.
    pub fn recycle(&mut self, mut buffer: AudioBuffer) -> Result<(), AudioBuffer> { buffer.clear(); self.producer.try_push(buffer) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queue_is_bounded_and_preserves_order() {
        let (mut tx, mut rx) = SpscQueue::new(2).expect("capacity");
        assert!(tx.try_push(10_u8).is_ok());
        assert!(tx.try_push(20_u8).is_ok());
        assert_eq!(tx.try_push(30_u8), Err(30));
        assert_eq!(rx.try_pop(), Some(10));
        assert_eq!(rx.try_pop(), Some(20));
        assert_eq!(rx.try_pop(), None);
        let m = rx.metrics();
        assert_eq!((m.pushed, m.popped, m.full_attempts), (2, 2, 1));
    }
    #[test]
    fn pool_recycles_without_reallocation() {
        let (mut acquire, mut recycle) = create_buffer_pool(SampleFormat::F32, 2, 128).expect("pool");
        let mut buffer = acquire.acquire().expect("available");
        assert_eq!(buffer.capacity_samples(), 128);
        buffer.set_valid_samples(64).expect("valid samples");
        recycle.recycle(buffer).expect("recycled");
        assert_eq!(acquire.acquire().expect("returned").valid_samples(), 0);
    }
    #[test]
    fn producer_shutdown_is_visible_after_drain() {
        let (mut tx, mut rx) = SpscQueue::new(2).expect("capacity");
        tx.try_push(7_u8).expect("queue has room");
        drop(tx);
        assert!(!rx.is_closed());
        assert_eq!(rx.try_pop(), Some(7));
        assert!(rx.is_closed());
    }

    #[test]
    fn closed_consumer_rejects_future_pushes() {
        let (mut tx, rx) = SpscQueue::new(2).expect("capacity");
        drop(rx);
        assert_eq!(tx.try_push(9_u8), Err(9));
        assert!(tx.consumer_is_closed());
    }

}
