//! One background owner for audio endpoint enumeration and hot-plug snapshots.
//!
//! Enumeration runs on a dedicated worker; UI/IPC reads only the cached immutable
//! snapshot and never calls CPAL from the WebView/main-thread request path.
use crate::crash_evidence::CrashEvidenceHandle;
use crate::Service;
use aone_voice_runtime::{enumerate_devices, DeviceDescriptor};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{sync_channel, Receiver};
#[cfg(windows)]
use std::sync::{mpsc::SyncSender, OnceLock};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const DEFAULT_POLL_INTERVAL: Duration = Duration::from_millis(500);
const STOP_TIMEOUT: Duration = Duration::from_millis(500);

pub trait DeviceEnumerator: Send + Sync + 'static {
    fn enumerate(&self) -> Result<Vec<DeviceDescriptor>, ()>;
}

struct CpalDeviceEnumerator;

#[cfg(windows)]
enum CpalEnumerationRequest {
    Enumerate(SyncSender<Result<Vec<DeviceDescriptor>, ()>>),
}

#[cfg(windows)]
static CPAL_ENUMERATION_REQUESTS: OnceLock<Result<SyncSender<CpalEnumerationRequest>, ()>> =
    OnceLock::new();

#[cfg(windows)]
fn enumerate_cpal_devices() -> Result<Vec<DeviceDescriptor>, ()> {
    // CPAL 0.16 caches its WASAPI IMMDeviceEnumerator in a process-wide OnceLock,
    // but initializes its COM apartment on the thread that first calls CPAL. If that
    // short-lived service worker exits, the cached COM interface becomes invalid and
    // a later Host restart can fault while reading its vtable. Keep the owning thread
    // alive for the process lifetime and serialize inventory enumeration through it.
    let sender = CPAL_ENUMERATION_REQUESTS
        .get_or_init(|| {
            let (request_tx, request_rx) = sync_channel::<CpalEnumerationRequest>(1);
            thread::Builder::new()
                .name("aone-wasapi-enumerator-owner".to_owned())
                .spawn(move || {
                    while let Ok(request) = request_rx.recv() {
                        match request {
                            CpalEnumerationRequest::Enumerate(reply) => {
                                let result = match catch_unwind(AssertUnwindSafe(enumerate_devices))
                                {
                                    Ok(result) => result.map_err(|_| ()),
                                    Err(_) => Err(()),
                                };
                                let _ = reply.send(result);
                            }
                        }
                    }
                })
                .map_err(|_| ())?;
            Ok(request_tx)
        })
        .as_ref()
        .map_err(|_| ())?;

    let (reply_tx, reply_rx) = sync_channel(1);
    sender
        .send(CpalEnumerationRequest::Enumerate(reply_tx))
        .map_err(|_| ())?;
    reply_rx.recv().map_err(|_| ())?
}
#[cfg(not(windows))]
fn enumerate_cpal_devices() -> Result<Vec<DeviceDescriptor>, ()> {
    enumerate_devices().map_err(|_| ())
}

impl DeviceEnumerator for CpalDeviceEnumerator {
    fn enumerate(&self) -> Result<Vec<DeviceDescriptor>, ()> {
        enumerate_cpal_devices()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceInventorySnapshot {
    pub available: bool,
    pub stale: bool,
    pub generation: u64,
    pub devices: Vec<DeviceDescriptor>,
    pub last_error: Option<&'static str>,
}

#[derive(Default)]
struct SharedInventory {
    snapshot: Mutex<DeviceInventorySnapshot>,
    changed: Condvar,
}

#[derive(Default)]
struct StopState {
    requested: bool,
}

pub struct DeviceInventoryHandle {
    shared: Arc<SharedInventory>,
}

impl Clone for DeviceInventoryHandle {
    fn clone(&self) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
        }
    }
}

impl DeviceInventoryHandle {
    pub fn snapshot(&self) -> DeviceInventorySnapshot {
        match self.shared.snapshot.lock() {
            Ok(snapshot) => snapshot.clone(),
            Err(poisoned) => {
                let mut snapshot = poisoned.into_inner().clone();
                snapshot.available = false;
                snapshot.stale = true;
                snapshot.last_error = Some("device_inventory_lock_poisoned");
                snapshot
            }
        }
    }

    pub fn wait_for_generation(
        &self,
        after: u64,
        timeout: Duration,
    ) -> Option<DeviceInventorySnapshot> {
        let snapshot = match self.shared.snapshot.lock() {
            Ok(snapshot) => snapshot,
            Err(poisoned) => poisoned.into_inner(),
        };
        let (snapshot, _) =
            match self
                .shared
                .changed
                .wait_timeout_while(snapshot, timeout, |current| current.generation <= after)
            {
                Ok(result) => result,
                Err(poisoned) => poisoned.into_inner(),
            };
        (snapshot.generation > after).then(|| snapshot.clone())
    }
}

struct DeviceInventoryExitGuard {
    evidence: Option<CrashEvidenceHandle>,
    exit_code: Option<i32>,
}

impl Drop for DeviceInventoryExitGuard {
    fn drop(&mut self) {
        if let Some(exit_code) =
            crate::crash_evidence::abnormal_worker_exit(std::thread::panicking(), self.exit_code)
        {
            if let Some(evidence) = &self.evidence {
                let _ =
                    evidence.record_worker_exit_bounded("audio_device_inventory", Some(exit_code));
            }
        }
    }
}

pub struct DeviceInventoryService {
    shared: Arc<SharedInventory>,
    enumerator: Arc<dyn DeviceEnumerator>,
    stop: Arc<(Mutex<StopState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
    worker_done: Option<Receiver<()>>,
    poll_interval: Duration,
    crash_evidence: Option<CrashEvidenceHandle>,
}

impl DeviceInventoryService {
    pub fn new() -> Self {
        Self::with_enumerator(Arc::new(CpalDeviceEnumerator), DEFAULT_POLL_INTERVAL)
    }

    pub fn with_enumerator(enumerator: Arc<dyn DeviceEnumerator>, poll_interval: Duration) -> Self {
        Self {
            shared: Arc::new(SharedInventory::default()),
            enumerator,
            stop: Arc::new((Mutex::new(StopState::default()), Condvar::new())),
            worker: None,
            worker_done: None,
            poll_interval: poll_interval.max(Duration::from_millis(50)),
            crash_evidence: None,
        }
    }

    pub fn with_crash_evidence(mut self, evidence: CrashEvidenceHandle) -> Self {
        self.crash_evidence = Some(evidence);
        self
    }

    pub fn handle(&self) -> DeviceInventoryHandle {
        DeviceInventoryHandle {
            shared: Arc::clone(&self.shared),
        }
    }

    fn stop_worker(&mut self) {
        let (lock, wake) = &*self.stop;
        match lock.lock() {
            Ok(mut state) => {
                state.requested = true;
                wake.notify_all();
            }
            Err(poisoned) => {
                let mut state = poisoned.into_inner();
                state.requested = true;
                wake.notify_all();
            }
        }
        if let Some(worker) = self.worker.take() {
            let finished = self
                .worker_done
                .take()
                .is_some_and(|done| done.recv_timeout(STOP_TIMEOUT).is_ok());
            if finished {
                let _ = worker.join();
            } else {
                // CPAL enumeration is an OS call and cannot be forcibly interrupted.
                // Detach only after the bounded stop deadline; the worker observes the
                // stop flag immediately after the call returns and exits without repolling.
                drop(worker);
                let mut snapshot = match self.shared.snapshot.lock() {
                    Ok(snapshot) => snapshot,
                    Err(poisoned) => poisoned.into_inner(),
                };
                if snapshot.available
                    || snapshot.last_error != Some("device_inventory_shutdown_timeout")
                {
                    snapshot.generation = snapshot.generation.saturating_add(1);
                }
                snapshot.available = false;
                snapshot.stale = !snapshot.devices.is_empty();
                snapshot.last_error = Some("device_inventory_shutdown_timeout");
                self.shared.changed.notify_all();
            }
        }
    }
}

impl Default for DeviceInventoryService {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for DeviceInventoryService {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

impl Service for DeviceInventoryService {
    fn name(&self) -> &'static str {
        "audio_device_inventory"
    }

    fn recover(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        if self.worker.is_some() {
            return Ok(());
        }
        let shared = Arc::clone(&self.shared);
        let enumerator = Arc::clone(&self.enumerator);
        let stop = Arc::clone(&self.stop);
        let interval = self.poll_interval;
        let crash_evidence = self.crash_evidence.clone();
        let (done_tx, done_rx) = sync_channel(1);
        let worker = thread::Builder::new()
            .name("aone-audio-device-inventory".to_owned())
            .spawn(move || {
                let mut exit_guard = DeviceInventoryExitGuard {
                    evidence: crash_evidence,
                    exit_code: None,
                };
                loop {
                    let enumeration = catch_unwind(AssertUnwindSafe(|| enumerator.enumerate()));
                    let panicked = enumeration.is_err();
                    let result = enumeration.unwrap_or(Err(()));
                    let stop_requested = match stop.0.lock() {
                        Ok(state) => state.requested,
                        Err(poisoned) => poisoned.into_inner().requested,
                    };
                    if stop_requested {
                        break;
                    }
                    let mut snapshot = match shared.snapshot.lock() {
                        Ok(snapshot) => snapshot,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    match result {
                        Ok(devices) => {
                            if !snapshot.available || snapshot.devices != devices {
                                snapshot.generation = snapshot.generation.saturating_add(1);
                            }
                            snapshot.devices = devices;
                            snapshot.available = true;
                            snapshot.stale = false;
                            snapshot.last_error = None;
                        }
                        Err(()) => {
                            let error_code = if panicked {
                                "device_enumerator_panicked"
                            } else {
                                "device_enumeration_failed"
                            };
                            if snapshot.available || snapshot.last_error != Some(error_code) {
                                snapshot.generation = snapshot.generation.saturating_add(1);
                            }
                            snapshot.available = false;
                            snapshot.stale = !snapshot.devices.is_empty();
                            snapshot.last_error = Some(error_code);
                        }
                    }
                    shared.changed.notify_all();
                    drop(snapshot);
                    if panicked {
                        exit_guard.exit_code = Some(1);
                        break;
                    }

                    let (lock, wake) = &*stop;
                    let state = match lock.lock() {
                        Ok(state) => state,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    let (state, _) =
                        match wake.wait_timeout_while(state, interval, |state| !state.requested) {
                            Ok(result) => result,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                    if state.requested {
                        break;
                    }
                }
                let _ = done_tx.send(());
            })
            .map_err(|_| "audio device inventory worker could not start".to_owned())?;
        self.worker = Some(worker);
        self.worker_done = Some(done_rx);
        Ok(())
    }

    fn stop(&mut self) {
        self.stop_worker();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aone_voice_runtime::EndpointId;
    use std::collections::VecDeque;

    struct FakeEnumerator {
        results: Mutex<VecDeque<Result<Vec<DeviceDescriptor>, ()>>>,
    }

    impl DeviceEnumerator for FakeEnumerator {
        fn enumerate(&self) -> Result<Vec<DeviceDescriptor>, ()> {
            let mut results = self.results.lock().map_err(|_| ())?;
            results.pop_front().unwrap_or_else(|| Err(()))
        }
    }

    struct PanicEnumerator;

    impl DeviceEnumerator for PanicEnumerator {
        fn enumerate(&self) -> Result<Vec<DeviceDescriptor>, ()> {
            panic!("simulated device enumerator panic");
        }
    }

    fn descriptor(name: &str) -> DeviceDescriptor {
        DeviceDescriptor {
            id: EndpointId::host_aware("WASAPI", name, Some(0)),
            is_default_input: true,
            is_default_output: false,
            supports_input: true,
            supports_output: false,
        }
    }

    fn wait_snapshot(handle: &DeviceInventoryHandle) -> DeviceInventorySnapshot {
        for _ in 0..100 {
            let snapshot = handle.snapshot();
            if snapshot.available || snapshot.last_error.is_some() {
                return snapshot;
            }
            thread::sleep(Duration::from_millis(5));
        }
        handle.snapshot()
    }

    #[cfg(windows)]
    #[test]
    fn cpal_wasapi_owner_survives_service_restart() {
        let mut first = DeviceInventoryService::new();
        let first_handle = first.handle();
        first.start().expect("first inventory service should start");
        let first_snapshot = first_handle
            .wait_for_generation(0, Duration::from_secs(5))
            .expect("first CPAL enumeration should publish a snapshot");
        assert!(
            first_snapshot.available,
            "first CPAL enumeration failed: {first_snapshot:?}"
        );
        first.stop();
        drop(first);

        let mut second = DeviceInventoryService::new();
        let second_handle = second.handle();
        second
            .start()
            .expect("second inventory service should start");
        let second_snapshot = second_handle
            .wait_for_generation(0, Duration::from_secs(5))
            .expect("second CPAL enumeration should publish a snapshot");
        assert!(
            second_snapshot.available,
            "second CPAL enumeration failed: {second_snapshot:?}"
        );
        second.stop();
    }

    #[test]
    fn enumerator_panic_is_contained_and_publishes_a_terminal_unavailable_snapshot() {
        let mut owner = DeviceInventoryService::with_enumerator(
            Arc::new(PanicEnumerator),
            Duration::from_secs(30),
        );
        let handle = owner.handle();
        assert!(owner.start().is_ok());
        let snapshot = wait_snapshot(&handle);
        assert!(!snapshot.available);
        assert_eq!(snapshot.last_error, Some("device_enumerator_panicked"));
        owner.stop();
        assert!(owner.worker.is_none());
    }

    #[test]
    fn inventory_enumerates_on_worker_and_publishes_a_cached_snapshot() {
        let service = Arc::new(FakeEnumerator {
            results: Mutex::new(VecDeque::from([Ok(vec![descriptor("Mic")])])),
        });
        let mut owner = DeviceInventoryService::with_enumerator(service, Duration::from_secs(1));
        let handle = owner.handle();
        assert!(owner.start().is_ok());
        let snapshot = wait_snapshot(&handle);
        assert!(snapshot.available);
        assert_eq!(snapshot.generation, 1);
        assert_eq!(snapshot.devices, vec![descriptor("Mic")]);
        owner.stop();
    }

    #[test]
    fn enumeration_failure_keeps_last_known_devices_but_marks_them_stale() {
        let enumerator = Arc::new(FakeEnumerator {
            results: Mutex::new(VecDeque::from([Ok(vec![descriptor("Mic")]), Err(())])),
        });
        let mut owner =
            DeviceInventoryService::with_enumerator(enumerator, Duration::from_millis(50));
        let handle = owner.handle();
        assert!(owner.start().is_ok());
        let first = wait_snapshot(&handle);
        assert!(first.available);
        let second = handle.wait_for_generation(first.generation, Duration::from_secs(1));
        assert!(second.is_some());
        let second = second.unwrap_or_default();
        assert!(!second.available);
        assert!(second.stale);
        assert_eq!(second.devices, vec![descriptor("Mic")]);
        assert_eq!(second.last_error, Some("device_enumeration_failed"));
        owner.stop();
    }

    #[test]
    fn inventory_recovers_after_device_enumeration_failure() {
        let enumerator = Arc::new(FakeEnumerator {
            results: Mutex::new(VecDeque::from([
                Ok(vec![descriptor("Mic")]),
                Err(()),
                Ok(vec![descriptor("USB Mic")]),
            ])),
        });
        let mut owner =
            DeviceInventoryService::with_enumerator(enumerator, Duration::from_millis(50));
        let handle = owner.handle();
        assert!(owner.start().is_ok());

        let first = wait_snapshot(&handle);
        assert!(first.available);
        let second = handle.wait_for_generation(first.generation, Duration::from_secs(1));
        assert!(second.is_some());
        let second = second.unwrap_or_default();
        assert!(!second.available);
        assert!(second.stale);

        let third = handle.wait_for_generation(second.generation, Duration::from_secs(1));
        assert!(third.is_some());
        let third = third.unwrap_or_default();
        assert!(third.available);
        assert!(!third.stale);
        assert_eq!(third.generation, first.generation + 2);
        assert_eq!(third.devices, vec![descriptor("USB Mic")]);
        owner.stop();
    }

    struct BlockingEnumerator {
        started: std::sync::mpsc::SyncSender<()>,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl DeviceEnumerator for BlockingEnumerator {
        fn enumerate(&self) -> Result<Vec<DeviceDescriptor>, ()> {
            let _ = self.started.send(());
            self.release
                .lock()
                .map_err(|_| ())?
                .recv()
                .map_err(|_| ())?;
            Ok(vec![descriptor("Late Mic")])
        }
    }

    #[test]
    fn shutdown_is_bounded_when_the_os_enumerator_stalls() {
        let (started_tx, started_rx) = std::sync::mpsc::sync_channel(1);
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
        let enumerator = Arc::new(BlockingEnumerator {
            started: started_tx,
            release: Mutex::new(release_rx),
        });
        let mut owner =
            DeviceInventoryService::with_enumerator(enumerator, Duration::from_secs(30));
        let handle = owner.handle();
        assert!(owner.start().is_ok());
        assert!(started_rx.recv_timeout(Duration::from_secs(1)).is_ok());

        let began = std::time::Instant::now();
        owner.stop();
        assert!(began.elapsed() < Duration::from_secs(2));
        assert_eq!(
            handle.snapshot().last_error,
            Some("device_inventory_shutdown_timeout")
        );

        let _ = release_tx.send(());
    }

    #[test]
    fn stop_wakes_and_joins_the_inventory_worker() {
        let enumerator = Arc::new(FakeEnumerator {
            results: Mutex::new(VecDeque::from([Ok(vec![descriptor("Mic")])])),
        });
        let mut owner =
            DeviceInventoryService::with_enumerator(enumerator, Duration::from_secs(30));
        assert!(owner.start().is_ok());
        owner.stop();
        assert!(owner.worker.is_none());
    }
}
