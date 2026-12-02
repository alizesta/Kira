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

## Native device backend (Task 2)

The optional CPAL 0.16 backend uses the Windows default WASAPI host. It enumerates endpoints with a host-API/name/index identity, accepts host-aware microphone settings via `EndpointId::host_aware` and legacy name-only output settings via `EndpointId::legacy`, and falls back to the Windows default when an explicit endpoint is unavailable. A process-wide owner guard prevents a second runtime from opening competing streams. Capture and playback streams are opened together by one `AudioDeviceRuntime`; route/provider code must reuse this owner rather than opening another stream.

Capture callbacks copy F32/I16/U16 device samples into a preallocated F32 buffer pool and bounded SPSC queue, stamping each `AudioFrame` with the shared turn epoch and monotonic sample-clock metadata. Playback callbacks consume preallocated interleaved F32 buffers, convert to the device's F32/I16/U16 format, emit silence on underrun, flush stale buffers on turn-epoch changes, and publish an RMS output-level tap aligned to the predicted audible frame index using CPAL's output timestamp and latency frames. An epoch change drains stale playback buffers and outputs a full silent callback quantum before new-turn audio can play. No Python, file/network I/O, logging, mutex or callback-time buffer allocation is used.

The first-callback watchdog waits up to two seconds and retries the Windows default once. CPAL stream failures set atomic status flags; `drain_device_events()` converts them to typed events on a worker. `DeviceMonitor::poll_changed()` performs debounced (500 ms) endpoint/default-device polling on a worker. On device loss, the owner must stop/drop this runtime and call `AudioDeviceRuntime::open` again on that worker; recovery is never attempted in the callback.

The capture worker must recycle each consumed buffer with `CaptureReceiver::recycle`. The playback worker must periodically call `PlaybackSender::reclaim_into`; the bounded outstanding-buffer limit prevents callback-return storage from overflowing. `output_latency_frames()` is the alignment offset for the level tap, not a measured end-to-end latency.

**Owner verification pending:** Windows MSVC build, allocation-guard test, simultaneous full-duplex test, endpoint selection/fallback, callback watchdog, disconnect/reconnect, default-device switch, invalidation recovery, and long-running capture/playback. The agent did not run builds, tests, CI or hardware probes. `rust/Cargo.lock` still needs regeneration by the owner after dependency resolution.
