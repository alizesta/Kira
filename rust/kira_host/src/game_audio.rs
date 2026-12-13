//! Game-audio loopback level metering owned by Rust.
//!
//! On Windows, CPAL builds an input stream on the default *output* device through WASAPI loopback, which is
//! how what the game plays is observed. Only a peak level is kept: no samples are stored or forwarded, so
//! this cannot leak audio. The CPAL stream is owned by one dedicated thread (streams are not `Send` on every
//! host); `stop` clears a flag and joins within one poll tick. A stream error ends the meter with a typed state.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

const POLL: Duration = Duration::from_millis(25);
const START_TIMEOUT: Duration = Duration::from_secs(3);
static TIMED_OUT_WORKERS: OnceLock<Mutex<Vec<JoinHandle<()>>>> = OnceLock::new();
static START_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
const MAX_TIMED_OUT_WORKERS: usize = 1;

fn timed_out_workers() -> &'static Mutex<Vec<JoinHandle<()>>> {
    TIMED_OUT_WORKERS.get_or_init(|| Mutex::new(Vec::new()))
}

fn reap_finished_workers(workers: &mut Vec<JoinHandle<()>>) {
    let mut pending = Vec::with_capacity(workers.len());
    for worker in workers.drain(..) {
        if worker.is_finished() {
            let _ = worker.join();
        } else {
            pending.push(worker);
        }
    }
    *workers = pending;
}

/// Reap completed workers retained after a startup timeout; returns the still-running count.
pub fn reap_timed_out_workers() -> usize {
    let mut workers = timed_out_workers().lock().unwrap_or_else(|p| p.into_inner());
    reap_finished_workers(&mut workers);
    workers.len()
}

fn retain_timed_out_worker(worker: JoinHandle<()>) {
    let mut workers = timed_out_workers().lock().unwrap_or_else(|p| p.into_inner());
    reap_finished_workers(&mut workers);
    debug_assert!(workers.len() < MAX_TIMED_OUT_WORKERS);
    workers.push(worker);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameAudioError {
    NoOutputDevice,
    UnsupportedFormat,
    StreamFailed,
    Timeout,
}

impl GameAudioError {
    pub fn code(self) -> &'static str {
        match self {
            Self::NoOutputDevice => "audio.no_output_device",
            Self::UnsupportedFormat => "audio.unsupported_format",
            Self::StreamFailed => "audio.loopback_failed",
            Self::Timeout => "audio.loopback_timeout",
        }
    }
}

struct Shared {
    stop: AtomicBool,
    failed: AtomicBool,
    peak_bits: AtomicU32,
}

pub struct GameAudioLoopback {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

/// Peak absolute amplitude of a block, clamped to 0.0..=1.0 (NaN counts as silence).
pub fn peak_f32(block: &[f32]) -> f32 {
    block.iter().filter(|s| s.is_finite()).fold(0.0f32, |m, s| m.max(s.abs())).min(1.0)
}

fn publish(shared: &Shared, peak: f32) {
    // Keep the loudest block until the reader takes it, so short bursts are not missed between polls.
    let mut current = shared.peak_bits.load(Ordering::Relaxed);
    while peak > f32::from_bits(current) {
        match shared.peak_bits.compare_exchange_weak(current, peak.to_bits(), Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(seen) => current = seen,
        }
    }
}

impl GameAudioLoopback {
    pub fn start() -> Result<Self, GameAudioError> {
        let _start_guard = START_LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if reap_timed_out_workers() >= MAX_TIMED_OUT_WORKERS {
            return Err(GameAudioError::Timeout);
        }
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            peak_bits: AtomicU32::new(0),
        });
        let (ready_tx, ready_rx) = sync_channel::<Result<(), GameAudioError>>(1);
        let worker_shared = Arc::clone(&shared);
        let panic_shared = Arc::clone(&shared);
        let panic_ready = ready_tx.clone();
        let worker = thread::Builder::new()
            .name("kira-game-audio-loopback".to_owned())
            .spawn(move || {
                if catch_unwind(AssertUnwindSafe(|| run(worker_shared, ready_tx))).is_err() {
                    panic_shared.failed.store(true, Ordering::Release);
                    panic_shared.stop.store(true, Ordering::Release);
                    let _ = panic_ready.send(Err(GameAudioError::StreamFailed));
                }
            })
            .map_err(|_| GameAudioError::StreamFailed)?;
        let mut loopback = Self { shared, worker: Some(worker) };
        match ready_rx.recv_timeout(START_TIMEOUT) {
            Ok(Ok(())) => Ok(loopback),
            Ok(Err(error)) => {
                loopback.stop();
                Err(error)
            }
            Err(_) => {
                // The OS call is stalled; the thread exits as soon as it returns and sees the stop flag.
                loopback.shared.stop.store(true, Ordering::Release);
                if let Some(worker) = loopback.worker.take() {
                    retain_timed_out_worker(worker);
                }
                Err(GameAudioError::Timeout)
            }
        }
    }

    /// Loudest level since the last call (0.0..=1.0); resets the hold.
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.shared.peak_bits.swap(0, Ordering::Relaxed))
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Acquire)
    }

    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let _ = reap_timed_out_workers();
    }
}

impl Drop for GameAudioLoopback {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(shared: Arc<Shared>, ready: std::sync::mpsc::SyncSender<Result<(), GameAudioError>>) {
    let host = cpal::default_host();
    let Some(device) = host.default_output_device() else {
        let _ = ready.send(Err(GameAudioError::NoOutputDevice));
        return;
    };
    let Ok(config) = device.default_output_config() else {
        let _ = ready.send(Err(GameAudioError::NoOutputDevice));
        return;
    };
    let format = config.sample_format();
    let config = config.config();
    let (data_shared, error_shared) = (Arc::clone(&shared), Arc::clone(&shared));
    let on_error = move |_| error_shared.failed.store(true, Ordering::Release);
    let stream = match format {
        SampleFormat::F32 => device.build_input_stream(
            &config,
            move |data: &[f32], _| publish(&data_shared, peak_f32(data)),
            on_error,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            &config,
            move |data: &[i16], _| {
                let peak = data.iter().fold(0i32, |m, s| m.max(i32::from(*s).abs()));
                publish(&data_shared, (peak as f32 / 32768.0).min(1.0));
            },
            on_error,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            &config,
            move |data: &[u16], _| {
                let peak = data.iter().fold(0i32, |m, s| m.max((i32::from(*s) - 32768).abs()));
                publish(&data_shared, (peak as f32 / 32768.0).min(1.0));
            },
            on_error,
            None,
        ),
        _ => {
            let _ = ready.send(Err(GameAudioError::UnsupportedFormat));
            return;
        }
    };
    let stream = match stream {
        Ok(stream) => stream,
        Err(_) => {
            let _ = ready.send(Err(GameAudioError::StreamFailed));
            return;
        }
    };
    if stream.play().is_err() {
        let _ = ready.send(Err(GameAudioError::StreamFailed));
        return;
    }
    let _ = ready.send(Ok(()));
    while !shared.stop.load(Ordering::Acquire) && !shared.failed.load(Ordering::Acquire) {
        thread::sleep(POLL);
    }
    drop(stream);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_ignores_non_finite_and_clamps() {
        assert_eq!(peak_f32(&[]), 0.0);
        assert_eq!(peak_f32(&[0.1, -0.4, f32::NAN, f32::INFINITY]), 0.4);
        assert_eq!(peak_f32(&[3.0]), 1.0);
    }

    #[test]
    fn hold_keeps_loudest_block_until_taken() {
        let shared = Shared { stop: AtomicBool::new(false), failed: AtomicBool::new(false), peak_bits: AtomicU32::new(0) };
        publish(&shared, 0.2);
        publish(&shared, 0.7);
        publish(&shared, 0.3);
        assert_eq!(f32::from_bits(shared.peak_bits.swap(0, Ordering::Relaxed)), 0.7);
        assert_eq!(f32::from_bits(shared.peak_bits.load(Ordering::Relaxed)), 0.0);
    }

    #[test]
    fn timed_out_worker_reaper_retains_then_joins_completed_workers() {
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let worker = thread::spawn(move || {
            let _ = release_rx.recv();
        });
        let mut retained = vec![worker];
        reap_finished_workers(&mut retained);
        assert_eq!(retained.len(), 1, "running worker must remain owned");
        release_tx.send(()).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while !retained.is_empty() && std::time::Instant::now() < deadline {
            reap_finished_workers(&mut retained);
            thread::yield_now();
        }
        assert!(retained.is_empty(), "completed worker must be joined and reaped");
    }

    #[test]
    fn start_returns_typed_error_or_stops_cleanly() {
        match GameAudioLoopback::start() {
            Ok(mut loopback) => {
                let began = std::time::Instant::now();
                loopback.stop();
                assert!(began.elapsed() < Duration::from_secs(1));
            }
            Err(error) => assert!(error.code().starts_with("audio.")),
        }
    }
}
