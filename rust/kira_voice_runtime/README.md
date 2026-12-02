# Kira Native Voice Runtime

This independent Rust workspace member owns the staged native audio runtime. It is
not coupled to the emotional or memory engines. The device backend, worker-side DSP,
VAD, turn timing and speech-text contracts are implemented here; native ASR/TTS and
provider transports remain in their assigned later tracker tasks.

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


## Worker-side PCM, DSP and framing (Task 3)

- PCM normalization maps non-finite samples to silence and clamps finite samples to
  [-1, 1]. Signed I16↔F32 conversion, interleaved channel averaging and mono
  duplication write into caller-owned buffers without per-call allocation.
- Linear resampling follows the existing Python implementation in
  kira/local_voice.py::_resample_mono_float32: rounded output length and sample
  positions i * source_rate / target_rate, with endpoint hold. This preserves current
  behavior for Local 16 kHz ASR and Gemini 16/24 kHz paths. Rubato is not added until
  owner measurements justify changing the algorithm; no throughput claim is made.
- LinearResampler implements the runtime Resampler contract for F32/I16 input/output.
  Chunked processing uses a cumulative sample clock with ties-to-even frame rounding,
  so common non-integer ratios (for example 44.1 kHz to 16 kHz) do not accumulate
  per-block rounding drift. A sample-history window is retained across contiguous
  frames and reset on a sequence gap or turn-epoch change. process_frame preserves
  sequence, capture timestamp and turn epoch while mapping first_sample_index to
  the output sample-rate domain.
- Linear interpolation is selected to preserve the existing Python resampling
  convention; it is not an anti-aliasing/polyphase filter. No quality or throughput
  benchmark is claimed. Rubato or another band-limited implementation remains a
  measured follow-up if owner tests show the linear path is insufficient.
- PcmFramer assembles fixed-size mono F32 blocks from arbitrary input chunks using
  storage allocated once at construction. Its callback executes synchronously on the
  caller's worker thread, never the device callback.

## VAD, endpointing and noise processing (Task 3)

VadSegmenter mirrors kira/vad.py defaults: 16 kHz, 512-sample blocks, 12-block
startup calibration, 3-block onset, 12-block pre-roll, 6-block tail, 300 ms minimum
voiced duration, 25-second maximum segment, 100–4000 Hz band energy, adaptive noise
floor and separate start/stay thresholds with hysteresis. It emits start/barge,
completed-segment and rejected-noise events without allocating per frame. The
VadEngine adapter validates mono F32 frame contracts and rejects joining utterances
across a capture sample-index gap or turn-epoch change; room calibration is retained.

Barge-in uses the current CPAL output-level tap supplied by the worker through
set_playback_reference(). It learns the mic/output ratio for 14 blocks, then requires
persistent input above the adaptive echo estimate for 12 blocks. The runtime exposes
a SpeechBargeIn result; it does not stop capture, mute the microphone or perform AEC.

SpectralNoiseReducer ports the segment-wise 512/256 STFT spectral subtraction path
with quiet-frame median calibration, frequency/time mask smoothing and conservative
gain floor. It is opt-in and disabled by default; processing is performed on complete
segments on a worker, not in an audio callback.

TurnHoldBuffer uses kira_voice_text::grace_for and merge_text to preserve the Python
sentence-pause and connector-aware merge policy, including its 40-second hard cap.
It exposes due/flush operations; it does not call Python or own ASR.

**Owner verification pending:** Rust build, tests, Clippy, Python golden-vector parity,
fixture-based segment-boundary comparison, resampler P50/P95/P99, and normal-volume
Kira playback/barge-in checks on Windows. The agent did not run local tests, CI,
GitHub Actions or hardware probes. The Task 2 CPAL lockfile resolution also remains
owner-managed.


## Native Shenava ASR runtime

`SherpaAsrEngine` implements the shared `AsrEngine` contract and owns a
bounded command queue plus a dedicated process-supervision worker. It accepts
mono F32 frames at 16 kHz, rejects non-finite data and utterances longer than
25 seconds, and submits completed utterances to the isolated
`kira_voice_asr_host` process. The host is started lazily and must be built
separately; model and token files are resolved by the application and passed
explicitly through `SherpaAsrConfig` (or the `KIRA_ASR_RUST_HOST`,
`KIRA_ASR_MODEL`, and `KIRA_ASR_TOKENS` environment variables). No download
or second model cache is created by the runtime.

The ASR worker preserves `KIRA_ASR_THREADS` in the range 1–8 (default 4),
uses a 30-second default inference deadline bounded to 5–120 seconds, and
kills/restarts the isolated host on cancellation, timeout, or protocol failure.
It emits typed `TranscriptFinal` and `AsrError` events. Shenava is offline
CTC; partial transcript events are intentionally unsupported. The optional
`kira-voice-asr-bridge` PyO3 module exposes these events to Python as typed
dictionaries. Device callbacks never perform IPC or inference.
