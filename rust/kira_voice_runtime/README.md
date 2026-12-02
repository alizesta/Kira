# Kira Voice Runtime Foundation

This crate is the dependency-free foundation for the staged voice migration. It is
an independent Rust workspace member and does not depend on the emotional or memory
engines. Device backends, DSP implementations, ASR/TTS engines and network transports
are intentionally introduced by later tracker tasks.

## Audio and timing contracts

- AudioSpec carries a non-zero sample rate, non-zero channel count and explicit F32
  or I16 sample representation.
- AudioBuffer owns fixed-capacity typed PCM storage. Construct buffers before starting
  device callbacks; updating valid sample length and clearing/recycling do not allocate.
- AudioFrame validates sample-format agreement and interleaved channel alignment.
- FrameMetadata carries a monotonically increasing sequence, sample index, runtime-
  relative monotonic timestamp and turn epoch. Sample indices are authoritative for
  ordering and duration; wall-clock time is not used.

## Queue and pool ownership

SpscQueue creates one producer and one consumer endpoint. Each endpoint is moved to
one thread only. The queue is bounded, lock-free after construction and returns the
unaccepted item on overflow; it never blocks or silently overwrites unread data.
The caller owns overflow policy. Drop-oldest behavior must be implemented by a
non-real-time worker, never by moving the consumer cursor from the producer callback.
The consumer reports closed only after the producer endpoint is dropped and all
published items are drained. Dropping the consumer makes future producer pushes
return the original item. Once both endpoints are dropped, unread queued items are
destroyed exactly once when the final shared queue allocation is released.
The consumer reports closed only after the producer endpoint is dropped and all
published items are drained. Dropping the consumer makes future producer pushes
return the original item. Once both endpoints are dropped, unread queued items are
destroyed exactly once when the final shared queue allocation is released.

create_buffer_pool allocates a fixed set of same-format PCM buffers before streaming.
The device callback owns BufferPoolAcquire; one downstream worker owns
BufferPoolReturn. A missing buffer is explicit pool exhaustion and should be counted
as a dropped quantum. A failed recycle indicates broken ownership or a duplicate
return and must be surfaced rather than hidden.

Queue counters expose pushes, pops, full attempts, approximate bounded depth and
capacity. Metrics are observational and must not be used as synchronization.

## Control plane and extension contracts

RuntimeCommand and RuntimeEvent contain control-plane data only; no PCM frame or
per-frame callback crosses into Python. Turn epochs identify cancellable work.
Capture/playback, resampling, VAD, ASR, TTS and provider transport traits define the
backend seams without selecting device or inference dependencies prematurely.

No third-party Cargo dependency was added in this task. The SPSC primitive uses a
small audited unsafe core; its ownership and memory-ordering invariants are documented
next to the unsafe implementations. Tests are included as source but are not run by
the agent under the repository owner's testing rule.
