use super::*;
use pyo3::exceptions::PyTimeoutError;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Mutex, OnceLock,
    },
    thread,
    time::Duration,
};

const MAX_PENDING_MEMORY_READS: usize = 8;
const MEMORY_READ_WORKERS: usize = 4;
static ACTIVE_MEMORY_READS: AtomicUsize = AtomicUsize::new(0);
type ReadJob = Box<dyn FnOnce() + Send + 'static>;

struct ReadPool {
    sender: mpsc::SyncSender<ReadJob>,
}
static READ_POOL: OnceLock<Result<ReadPool, String>> = OnceLock::new();

struct ActiveMemoryRead;

impl Drop for ActiveMemoryRead {
    fn drop(&mut self) {
        ACTIVE_MEMORY_READS.fetch_sub(1, Ordering::AcqRel);
    }
}

fn read_pool() -> Result<&'static ReadPool, PyErr> {
    match READ_POOL.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<ReadJob>(MAX_PENDING_MEMORY_READS);
        let receiver = Arc::new(Mutex::new(receiver));
        let mut started = 0usize;
        for index in 0..MEMORY_READ_WORKERS {
            let receiver = Arc::clone(&receiver);
            let result = thread::Builder::new()
                .name(format!("kira-memory-reader-{index}"))
                .spawn(move || loop {
                    let job = match receiver.lock() {
                        Ok(queue) => queue.recv(),
                        Err(_) => return,
                    };
                    match job {
                        Ok(job) => job(),
                        Err(_) => return,
                    }
                });
            if result.is_ok() {
                started += 1;
            }
        }
        if started == 0 {
            Err("could not start any native memory read workers".to_owned())
        } else {
            Ok(ReadPool { sender })
        }
    }) {
        Ok(pool) => Ok(pool),
        Err(message) => Err(MemoryEngineError::new_err(message.clone())),
    }
}

pub(super) fn bounded_read<T, F>(
    store: Arc<MemoryStore>,
    timeout_ms: u64,
    operation: F,
) -> Result<T, PyErr>
where
    T: Send + 'static,
    F: FnOnce(Arc<MemoryStore>) -> Result<T, MemoryError> + Send + 'static,
{
    let pool = read_pool()?;
    let active = ACTIVE_MEMORY_READS.fetch_add(1, Ordering::AcqRel);
    if active >= MAX_PENDING_MEMORY_READS {
        ACTIVE_MEMORY_READS.fetch_sub(1, Ordering::AcqRel);
        return Err(MemoryEngineError::new_err(
            "too many pending native memory reads",
        ));
    }
    let (sender, receiver) = mpsc::sync_channel(1);
    let job: ReadJob = Box::new(move || {
        let _active_guard = ActiveMemoryRead;
        let result = operation(store);
        let _ = sender.send(result);
    });
    if let Err(error) = pool.sender.try_send(job) {
        ACTIVE_MEMORY_READS.fetch_sub(1, Ordering::AcqRel);
        let message = match error {
            mpsc::TrySendError::Full(_) => "native memory read queue is full".to_owned(),
            mpsc::TrySendError::Disconnected(_) => {
                "native memory read workers are unavailable".to_owned()
            }
        };
        return Err(MemoryEngineError::new_err(message));
    }
    match receiver.recv_timeout(Duration::from_millis(timeout_ms.max(1))) {
        Ok(result) => result.map_err(map_error),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(PyTimeoutError::new_err(format!(
            "memory read exceeded its {} ms budget",
            timeout_ms.max(1)
        ))),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(MemoryEngineError::new_err(
            "memory read worker terminated without a result",
        )),
    }
}
