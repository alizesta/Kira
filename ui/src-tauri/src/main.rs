#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use kira_app::diagnostics::HealthStatus;
use kira_host::bootstrap::{iso_now, Host, HostConfig};
use std::collections::{HashMap, VecDeque};
use std::io::{self, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

mod data_dir;
use kira_ipc::envelope::{error_response, IpcError};
use serde_json::{json, Value};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, PhysicalPosition, Position, State, WindowEvent};

const EVENT_CHANNEL: &str = "kira-ipc-event";
// Safety-net only: the forwarder is woken by publish/stop; this bounds a missed wakeup.
const EVENT_IDLE_WAIT: Duration = Duration::from_secs(1);
const EVENT_STOP_GRACE: Duration = Duration::from_millis(250);
const HOST_DISPATCH_WORKERS: usize = 4;
const HOST_DISPATCH_QUEUE_CAPACITY: usize = 16;
const HOST_DISPATCH_RESPONSE_TIMEOUT: Duration = Duration::from_secs(90);
const HOST_DISPATCH_STOP_GRACE: Duration = Duration::from_millis(500);
const HOST_DISPATCH_REQUEST_CACHE_LIMIT: usize = 256;

struct DispatchContext {
    cancelled: AtomicBool,
    finished: AtomicBool,
    deadline: Instant,
}

impl DispatchContext {
    fn new(deadline: Instant) -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            deadline,
        }
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn should_stop(&self) -> bool {
        self.is_cancelled() || Instant::now() >= self.deadline
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    fn mark_finished(&self) {
        self.finished.store(true, Ordering::Release);
    }

    fn is_finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }
}

struct HostDispatchJob {
    key: String,
    queued_at: Instant,
    raw_json: String,
    metadata: DispatchMetadata,
    response: SyncSender<String>,
    context: Arc<DispatchContext>,
}

#[derive(Clone, Debug, Default)]
struct DispatchMetadata {
    request_id: String,
    command: Option<String>,
}

impl DispatchMetadata {
    fn from_raw(raw_json: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(raw_json) else {
            return Self::default();
        };
        Self::from_value(&value)
    }

    fn from_value(value: &Value) -> Self {
        let request_id = value
            .get("request_id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty() && id.chars().count() <= 256)
            .map(str::to_owned)
            .unwrap_or_default();
        let command = value
            .get("command")
            .and_then(Value::as_str)
            .map(str::to_owned);
        Self {
            request_id,
            command,
        }
    }
}

struct DispatchEntry {
    context: Arc<DispatchContext>,
    response: Option<String>,
}

struct DispatchRegistry {
    entries: HashMap<String, DispatchEntry>,
    order: VecDeque<String>,
}

impl DispatchRegistry {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn insert(&mut self, key: String, context: Arc<DispatchContext>) {
        if self.entries.contains_key(&key) {
            return;
        }
        while self.entries.len() >= HOST_DISPATCH_REQUEST_CACHE_LIMIT {
            let oldest_completed = self
                .order
                .iter()
                .find(|candidate| {
                    self.entries
                        .get(*candidate)
                        .is_some_and(|entry| entry.response.is_some())
                })
                .cloned();
            let Some(oldest_completed) = oldest_completed else {
                break;
            };
            self.order
                .retain(|candidate| candidate != &oldest_completed);
            self.entries.remove(&oldest_completed);
        }
        self.order.push_back(key.clone());
        self.entries.insert(
            key,
            DispatchEntry {
                context,
                response: None,
            },
        );
    }

    fn remove_pending(&mut self, key: &str, context: &Arc<DispatchContext>) {
        let matches_pending = self
            .entries
            .get(key)
            .is_some_and(|entry| Arc::ptr_eq(&entry.context, context) && entry.response.is_none());
        if matches_pending {
            self.entries.remove(key);
            self.order.retain(|candidate| candidate != key);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DispatchSubmitError {
    QueueFull,
    Stopping,
}

struct HostDispatchPool {
    sender: Mutex<Option<SyncSender<HostDispatchJob>>>,
    workers: Mutex<Vec<JoinHandle<()>>>,
    workers_done: Mutex<Receiver<()>>,
    closing: Arc<AtomicBool>,
    response_timeout: Duration,
    registry: Arc<Mutex<DispatchRegistry>>,
    anonymous_sequence: std::sync::atomic::AtomicU64,
}

type DispatchHandler =
    Arc<dyn Fn(String, DispatchMetadata, Arc<DispatchContext>) -> String + Send + Sync + 'static>;

impl HostDispatchPool {
    fn start(host: Arc<Host>) -> io::Result<Self> {
        Self::with_handler(
            Arc::new(
                move |raw_json: String,
                      metadata: DispatchMetadata,
                      context: Arc<DispatchContext>| {
                    if context.should_stop() {
                        return dispatch_error(
                            &metadata,
                            "request_cancelled",
                            "The Host request was cancelled before execution.",
                            true,
                        );
                    }
                    host.handle(&raw_json)
                },
            ),
            HOST_DISPATCH_WORKERS,
            HOST_DISPATCH_QUEUE_CAPACITY,
        )
    }

    fn with_handler(
        handler: DispatchHandler,
        worker_count: usize,
        queue_capacity: usize,
    ) -> io::Result<Self> {
        Self::with_handler_and_timeout(
            handler,
            worker_count,
            queue_capacity,
            HOST_DISPATCH_RESPONSE_TIMEOUT,
        )
    }

    fn with_handler_and_timeout(
        handler: DispatchHandler,
        worker_count: usize,
        queue_capacity: usize,
        response_timeout: Duration,
    ) -> io::Result<Self> {
        if worker_count == 0 || queue_capacity == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Host dispatch pool requires non-zero workers and queue capacity",
            ));
        }

        let (sender, receiver) = sync_channel::<HostDispatchJob>(queue_capacity);
        let receiver = Arc::new(Mutex::new(receiver));
        let closing = Arc::new(AtomicBool::new(false));
        let registry = Arc::new(Mutex::new(DispatchRegistry::new()));
        let (done_sender, done_receiver) = std::sync::mpsc::channel();
        let mut workers = Vec::with_capacity(worker_count);

        for index in 0..worker_count {
            let worker_receiver = Arc::clone(&receiver);
            let worker_handler = Arc::clone(&handler);
            let worker_closing = Arc::clone(&closing);
            let worker_registry = Arc::clone(&registry);
            let worker_done = done_sender.clone();
            match thread::Builder::new()
                .name(format!("kira-host-dispatch-{index}"))
                .spawn(move || {
                    loop {
                        let next = {
                            let guard = worker_receiver
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            guard.recv()
                        };
                        let Ok(job) = next else {
                            break;
                        };
                        // UI-stall evidence: a request that waited for a free worker means every
                        // worker was busy with slow commands (pool saturation), not that this one was slow.
                        kira_host::dispatch_watch::record_slow_queue_wait(
                            job.metadata.command.as_deref(),
                            job.queued_at.elapsed(),
                        );

                        let response = if worker_closing.load(Ordering::Acquire) {
                            dispatch_error(
                                &job.metadata,
                                "host_stopping",
                                "The application is shutting down.",
                                false,
                            )
                        } else if job.context.should_stop() {
                            dispatch_error(
                                &job.metadata,
                                "request_cancelled",
                                "The Host request was cancelled before it started.",
                                true,
                            )
                        } else {
                            match catch_unwind(AssertUnwindSafe(|| {
                                worker_handler(
                                    job.raw_json.clone(),
                                    job.metadata.clone(),
                                    Arc::clone(&job.context),
                                )
                            })) {
                                Ok(response) => response,
                                Err(_) => dispatch_error(
                                    &job.metadata,
                                    "request_worker_failed",
                                    "The request worker failed unexpectedly.",
                                    true,
                                ),
                            }
                        };
                        job.context.mark_finished();
                        {
                            let mut registry = worker_registry
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            if let Some(entry) = registry.entries.get_mut(&job.key) {
                                entry.response = Some(response.clone());
                            }
                        }
                        let _ = job.response.send(response);
                        let _ = worker_done.send(());
                    }
                }) {
                Ok(worker) => workers.push(worker),
                Err(error) => {
                    drop(sender);
                    for worker in workers {
                        let _ = worker.join();
                    }
                    return Err(error);
                }
            }
        }

        drop(done_sender);
        Ok(Self {
            sender: Mutex::new(Some(sender)),
            workers: Mutex::new(workers),
            workers_done: Mutex::new(done_receiver),
            closing,
            response_timeout,
            registry,
            anonymous_sequence: std::sync::atomic::AtomicU64::new(0),
        })
    }

    #[cfg(test)]
    fn submit(&self, raw_json: String) -> Result<Receiver<String>, DispatchSubmitError> {
        let metadata = DispatchMetadata::from_raw(&raw_json);
        self.submit_with_metadata(raw_json, metadata)
    }

    fn submit_with_metadata(
        &self,
        raw_json: String,
        metadata: DispatchMetadata,
    ) -> Result<Receiver<String>, DispatchSubmitError> {
        if self.closing.load(Ordering::Acquire) {
            return Err(DispatchSubmitError::Stopping);
        }
        let (response_sender, response_receiver) = sync_channel(1);
        let has_request_handle = !metadata.request_id.is_empty();
        let key = if has_request_handle {
            metadata.request_id.clone()
        } else {
            format!(
                "anon-{}",
                self.anonymous_sequence.fetch_add(1, Ordering::Relaxed)
            )
        };
        let context = Arc::new(DispatchContext::new(Instant::now() + self.response_timeout));
        {
            // One lock for the check and the insert, so two retries cannot both run.
            let mut registry = self
                .registry
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(existing) = registry.entries.get(&key) {
                let response = match &existing.response {
                    Some(response) => response.clone(),
                    None => dispatch_in_progress_response(&metadata, &key),
                };
                let _ = response_sender.send(response);
                return Ok(response_receiver);
            }
            registry.insert(key.clone(), Arc::clone(&context));
        }

        let sender_guard = self
            .sender
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(sender) = sender_guard.as_ref() else {
            drop(sender_guard);
            let mut registry = self
                .registry
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            registry.remove_pending(&key, &context);
            return Err(DispatchSubmitError::Stopping);
        };
        let send_result = sender.try_send(HostDispatchJob {
            key: key.clone(),
            queued_at: Instant::now(),
            raw_json,
            metadata,
            response: response_sender,
            context: Arc::clone(&context),
        });
        drop(sender_guard);
        if let Err(error) = send_result {
            let mut registry = self
                .registry
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            registry.remove_pending(&key, &context);
            return Err(match error {
                TrySendError::Full(_) => DispatchSubmitError::QueueFull,
                TrySendError::Disconnected(_) => DispatchSubmitError::Stopping,
            });
        }
        Ok(response_receiver)
    }

    fn cancel(&self, handle: &str) -> bool {
        if handle.is_empty() {
            return false;
        }
        let registry = self
            .registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match registry.entries.get(handle) {
            Some(entry) if entry.response.is_none() => {
                entry.context.cancel();
                true
            }
            _ => false,
        }
    }

    fn is_running(&self, handle: &str) -> bool {
        if handle.is_empty() {
            return false;
        }
        let registry = self
            .registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        registry
            .entries
            .get(handle)
            .is_some_and(|entry| entry.response.is_none() && !entry.context.is_finished())
    }

    fn shutdown(&self) {
        self.closing.store(true, Ordering::Release);
        {
            self.sender
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
        }
        let registry = self
            .registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in registry.entries.values() {
            if entry.response.is_none() {
                entry.context.cancel();
            }
        }
    }

    fn wait_for_shutdown(&self, grace: Duration) -> bool {
        let deadline = Instant::now() + grace;
        let worker_count = self
            .workers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len();
        let done = self
            .workers_done
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for _ in 0..worker_count {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if done.recv_timeout(remaining).is_err() {
                return false;
            }
        }
        drop(done);
        let mut workers = self
            .workers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut joined = true;
        for worker in workers.drain(..) {
            joined &= worker.join().is_ok();
        }
        joined
    }

    /// Wait until every worker has left its handler. Runtime teardown must not
    /// begin while a dispatch handler can still call into the Host.
    fn drain_workers(&self) -> bool {
        let worker_count = self
            .workers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len();
        let done = self
            .workers_done
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for _ in 0..worker_count {
            if done.recv().is_err() {
                return false;
            }
        }
        drop(done);
        let mut workers = self
            .workers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut joined = true;
        for worker in workers.drain(..) {
            joined &= worker.join().is_ok();
        }
        joined
    }
}

impl Drop for HostDispatchPool {
    fn drop(&mut self) {
        self.shutdown();
        let _ = self.wait_for_shutdown(HOST_DISPATCH_STOP_GRACE);
    }
}

fn dispatch_error(
    metadata: &DispatchMetadata,
    code: &'static str,
    message: &'static str,
    recoverable: bool,
) -> String {
    let error = IpcError::new(code, message, recoverable);
    error_response(&metadata.request_id, &error).to_string()
}

fn dispatch_error_with_state(
    metadata: &DispatchMetadata,
    code: &'static str,
    message: &'static str,
    recoverable: bool,
    handle: &str,
    still_running: bool,
) -> String {
    let error = IpcError::new(code, message, recoverable);
    let mut response = error_response(&metadata.request_id, &error);
    if let Some(error) = response.get_mut("error").and_then(Value::as_object_mut) {
        error.insert("still_running".to_owned(), Value::Bool(still_running));
        error.insert(
            "request_handle".to_owned(),
            Value::String(handle.to_owned()),
        );
    }
    response.to_string()
}

fn dispatch_timeout_response(
    metadata: &DispatchMetadata,
    handle: &str,
    still_running: bool,
) -> String {
    dispatch_error_with_state(
        metadata,
        "request_timeout",
        "The Host request exceeded its response deadline.",
        true,
        handle,
        still_running,
    )
}

fn dispatch_in_progress_response(metadata: &DispatchMetadata, handle: &str) -> String {
    dispatch_error_with_state(
        metadata,
        "request_in_progress",
        "The Host request is already running; wait for it to finish before retrying.",
        true,
        handle,
        true,
    )
}

/// Submit one request and wait for its response within the pool deadline. On timeout
/// the shared cancellation token is signalled and the reply carries the request handle
/// so a retry with the same `request_id` is deduplicated instead of rerunning side effects.
#[cfg(test)]
fn dispatch_wait(pool: &HostDispatchPool, raw_json: String) -> String {
    let metadata = DispatchMetadata::from_raw(&raw_json);
    dispatch_wait_with_metadata(pool, raw_json, metadata)
}

fn dispatch_wait_with_metadata(
    pool: &HostDispatchPool,
    raw_json: String,
    metadata: DispatchMetadata,
) -> String {
    let handle = metadata.request_id.clone();
    let receiver = match pool.submit_with_metadata(raw_json, metadata.clone()) {
        Ok(receiver) => receiver,
        Err(DispatchSubmitError::QueueFull) => {
            return dispatch_error(
                &metadata,
                "queue_full",
                "The Host request queue is full; retry shortly.",
                true,
            );
        }
        Err(DispatchSubmitError::Stopping) => {
            return dispatch_error(
                &metadata,
                "host_stopping",
                "The application is shutting down.",
                false,
            );
        }
    };
    match receiver.recv_timeout(pool.response_timeout) {
        Ok(response) => response,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            pool.cancel(&handle);
            let still_running = pool.is_running(&handle);
            dispatch_timeout_response(&metadata, &handle, still_running)
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => dispatch_error(
            &metadata,
            "request_worker_unavailable",
            "The Host request worker is unavailable.",
            true,
        ),
    }
}

async fn dispatch_host(pool: Arc<HostDispatchPool>, raw_json: String) -> String {
    let metadata = DispatchMetadata::from_raw(&raw_json);
    dispatch_host_with_metadata(pool, raw_json, metadata).await
}

async fn dispatch_host_with_metadata(
    pool: Arc<HostDispatchPool>,
    raw_json: String,
    metadata: DispatchMetadata,
) -> String {
    let fallback = metadata.clone();
    match tauri::async_runtime::spawn_blocking(move || {
        dispatch_wait_with_metadata(&pool, raw_json, metadata)
    })
    .await
    {
        Ok(response) => response,
        Err(_) => dispatch_error(
            &fallback,
            "request_worker_unavailable",
            "The Host request worker is unavailable.",
            true,
        ),
    }
}

fn companion_command_allowed(
    command: &str,
    payload: &Value,
    envelope_character: Option<&str>,
    active_character: Option<&str>,
) -> bool {
    let Some(object) = payload.as_object() else {
        return false;
    };
    match command {
        "settings.get" => {
            envelope_character.is_none()
                && object.len() == 1
                && object
                    .get("keys")
                    .and_then(Value::as_array)
                    .is_some_and(|keys| {
                        keys.len() == 1 && keys[0].as_str() == Some("active_character_id")
                    })
        }
        "character.list" | "voice.status" => envelope_character.is_none() && object.is_empty(),
        "emotion.current" => {
            let Some(character) = object.get("character_id").and_then(Value::as_str) else {
                return false;
            };
            object.len() == 1
                && envelope_character == Some(character)
                && active_character == Some(character)
        }
        _ => false,
    }
}

async fn companion_active_character(pool: Arc<HostDispatchPool>) -> Option<String> {
    let request = json!({
        "protocol_version": 1,
        "request_id": internal_request_id("companion-policy-active-character"),
        "command": "settings.get",
        "payload": {"keys": ["active_character_id"]}
    });
    let metadata = DispatchMetadata::from_value(&request);
    let response: Value = serde_json::from_str(
        &dispatch_host_with_metadata(pool, request.to_string(), metadata).await,
    )
    .ok()?;
    if response.get("ok").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    response
        .pointer("/payload/values/active_character_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Requests made by the shell itself need a fresh id each time: a repeated `request_id`
/// is answered from the dedupe cache, which would return an outdated setting.
fn internal_request_id(purpose: &str) -> String {
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("{purpose}-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed))
}

fn window_denied(metadata: &DispatchMetadata) -> String {
    let error = IpcError::new(
        "window_forbidden",
        "This command is not available from the companion window.",
        false,
    );
    error_response(&metadata.request_id, &error).to_string()
}

/// Tauri requires an async command that borrows its inputs (`State<'_, _>`) to return a `Result`.
/// Every Host outcome, including errors, is already a v1 response envelope, so this is always `Ok`.
#[tauri::command]
async fn kira_host_dispatch(
    pool: State<'_, Arc<HostDispatchPool>>,
    window: tauri::WebviewWindow,
    raw_json: String,
) -> Result<String, String> {
    let pool = Arc::clone(pool.inner());
    let label = window.label().to_owned();
    Ok(route_host_dispatch(pool, &label, raw_json).await)
}

async fn route_host_dispatch(pool: Arc<HostDispatchPool>, label: &str, raw_json: String) -> String {
    if raw_json.len() > 16 * 1024 * 1024 {
        let metadata = DispatchMetadata::from_raw(&raw_json);
        return dispatch_error(
            &metadata,
            "request_too_large",
            "The Host request exceeds the 16 MiB input limit.",
            false,
        );
    }
    match label {
        "main" => dispatch_host(pool, raw_json).await,
        "companion" => {
            let request = match serde_json::from_str::<Value>(&raw_json) {
                Ok(value) => value,
                Err(_) => return window_denied(&DispatchMetadata::default()),
            };
            let metadata = DispatchMetadata::from_value(&request);
            let command = request.get("command").and_then(Value::as_str).unwrap_or("");
            let payload = request.get("payload").cloned().unwrap_or(Value::Null);
            let envelope_character = request.get("character_id").and_then(Value::as_str);
            let active_character = if command == "emotion.current" {
                companion_active_character(Arc::clone(&pool)).await
            } else {
                None
            };
            if companion_command_allowed(
                command,
                &payload,
                envelope_character,
                active_character.as_deref(),
            ) {
                dispatch_host_with_metadata(pool, raw_json, metadata).await
            } else {
                window_denied(&metadata)
            }
        }
        _ => {
            let metadata = DispatchMetadata::from_raw(&raw_json);
            window_denied(&metadata)
        }
    }
}

#[tauri::command]
fn kira_companion_toggle(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> Result<bool, String> {
    if window.label() != "main" {
        return Err("Only the main window may toggle the companion.".to_owned());
    }
    let companion = app
        .get_webview_window("companion")
        .ok_or_else(|| "The companion window is unavailable.".to_owned())?;
    if companion.is_visible().unwrap_or(false) {
        companion
            .hide()
            .map_err(|_| "The companion could not be hidden.".to_owned())?;
        Ok(false)
    } else {
        let _ = companion.unminimize();
        companion
            .show()
            .map_err(|_| "The companion could not be shown.".to_owned())?;
        companion
            .set_focus()
            .map_err(|_| "The companion could not receive focus.".to_owned())?;
        Ok(true)
    }
}

#[tauri::command]
fn kira_companion_hide(window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "companion" {
        return Err("Only the companion window may hide itself.".to_owned());
    }
    window
        .hide()
        .map_err(|_| "The companion could not be hidden.".to_owned())
}

#[tauri::command]
fn kira_main_focus(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "companion" {
        return Err("Only the companion window may focus the main window.".to_owned());
    }
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| "The main window is unavailable.".to_owned())?;
    let _ = main.unminimize();
    main.show()
        .map_err(|_| "The main window could not be shown.".to_owned())?;
    main.set_focus()
        .map_err(|_| "The main window could not receive focus.".to_owned())
}

fn clamped_companion_position(
    position: PhysicalPosition<i32>,
    window_size: tauri::PhysicalSize<u32>,
    monitor_origin: PhysicalPosition<i32>,
    monitor_size: tauri::PhysicalSize<u32>,
) -> PhysicalPosition<i32> {
    let min_x = monitor_origin.x;
    let min_y = monitor_origin.y;
    let max_x = monitor_origin
        .x
        .saturating_add(monitor_size.width as i32)
        .saturating_sub(window_size.width as i32)
        .max(min_x);
    let max_y = monitor_origin
        .y
        .saturating_add(monitor_size.height as i32)
        .saturating_sub(window_size.height as i32)
        .max(min_y);
    PhysicalPosition::new(
        position.x.clamp(min_x, max_x),
        position.y.clamp(min_y, max_y),
    )
}

fn keep_companion_visible(window: &tauri::Window, position: PhysicalPosition<i32>) {
    let Ok(Some(monitor)) = window.current_monitor() else {
        return;
    };
    let Ok(size) = window.outer_size() else {
        return;
    };
    let clamped = clamped_companion_position(position, size, *monitor.position(), *monitor.size());
    if clamped != position {
        let _ = window.set_position(Position::Physical(clamped));
    }
}

fn write_redacted_panic_notice(output: &mut impl Write) -> io::Result<()> {
    writeln!(
        output,
        "AOne desktop host: panic captured; details redacted"
    )
}

fn write_startup_failure_notice(output: &mut impl Write) -> io::Result<()> {
    writeln!(
        output,
        "AOne desktop host failed to start; details redacted"
    )
}

fn write_startup_failure_diagnostics(
    path: &std::path::Path,
    error: &(dyn std::error::Error + 'static),
) -> io::Result<()> {
    let mut output = data_dir::open_diagnostics_file(path)?;
    writeln!(output, "startup failure at {}", iso_now())?;
    writeln!(output, "error: {error}")?;
    // io::Error::new(kind, cause) delegates source() to the wrapped error's own source,
    // so surface the wrapped payload itself as the first cause when it has none.
    let wrapped = error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::get_ref)
        .map(|inner| inner as &(dyn std::error::Error + 'static));
    let mut source = error.source().or(wrapped);
    while let Some(cause) = source {
        writeln!(output, "caused by: {cause}")?;
        source = cause.source();
    }
    output.flush()
}

fn startup_diagnostics_path() -> std::path::PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("ProjectKira")
        .join("diagnostics")
        .join("startup-error.log")
}

const UPDATER_SHUTDOWN_MARKER_CONTENT: &[u8] = b"KIRA_UPDATE_SHUTDOWN_V1";

fn updater_shutdown_marker_matches(content: &[u8]) -> bool {
    content == UPDATER_SHUTDOWN_MARKER_CONTENT
}

fn updater_shutdown_requested() -> bool {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let marker = base.join("ProjectKira").join("updater-shutdown.request");
    std::fs::read(marker).is_ok_and(|content| updater_shutdown_marker_matches(&content))
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn close_to_tray_enabled(response: &str) -> bool {
    serde_json::from_str::<Value>(response)
        .ok()
        .filter(|envelope| envelope.get("ok").and_then(Value::as_bool) == Some(true))
        .and_then(|envelope| {
            envelope
                .pointer("/payload/values/close_to_tray")
                .and_then(Value::as_bool)
        })
        .unwrap_or(false)
}

fn start_event_forwarder(
    app: tauri::AppHandle,
    host: Arc<Host>,
) -> io::Result<(Arc<AtomicBool>, JoinHandle<()>, Receiver<bool>)> {
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop);
    let crash_evidence = host.crash_evidence_handle();
    let (done_tx, done_rx) = sync_channel(1);

    let worker = thread::Builder::new()
        .name("kira-tauri-event-drain".to_owned())
        .spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                while !worker_stop.load(Ordering::Acquire) {
                    // Blocks on the hub's condvar: woken on publish, no fixed polling interval.
                    for envelope in host.drain_events_wait(&iso_now(), EVENT_IDLE_WAIT) {
                        // The frontend receives the original versioned IPC envelope unchanged.
                        let _ = app.emit(EVENT_CHANNEL, envelope);
                    }
                }
            }));
            let worker_succeeded = outcome.is_ok();
            let exit_code = Some(if worker_succeeded { 0 } else { 1 });
            let _ = crash_evidence.try_record_worker_exit("tauri_event_drainer", exit_code);
            let _ = done_tx.send(worker_succeeded);
        })?;

    Ok((stop, worker, done_rx))
}

fn stop_event_forwarder(
    stop: &AtomicBool,
    host: &Host,
    worker: JoinHandle<()>,
    done: &Receiver<bool>,
) -> bool {
    stop.store(true, Ordering::Release);
    host.wake_events();
    match done.recv_timeout(EVENT_STOP_GRACE) {
        Ok(worker_succeeded) => {
            let joined = worker.join().is_ok();
            worker_succeeded && joined
        }
        Err(_) => {
            // A blocked event sink must not keep Runtime shutdown waiting indefinitely.
            drop(worker);
            false
        }
    }
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    // Install a payload-free fallback before constructing the Host. The Runtime-owned
    // Crash Evidence hook replaces it only after its bounded queue has started.
    std::panic::set_hook(Box::new(|_| {
        let stderr = io::stderr();
        let mut output = stderr.lock();
        let _ = write_redacted_panic_notice(&mut output);
    }));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            kira_host_dispatch,
            kira_companion_toggle,
            kira_companion_hide,
            kira_main_focus
        ])
        .on_window_event(|window, event| {
            if window.label() == "companion" {
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                    WindowEvent::Moved(position) => keep_companion_visible(window, *position),
                    _ => {}
                }
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                // The updater sends WM_CLOSE only after writing an owner-local marker.
                // This explicit path must exit the process even when close-to-tray is enabled.
                if updater_shutdown_requested() {
                    api.prevent_close();
                    let app_handle = window.app_handle().clone();
                    if let Some(companion) = app_handle.get_webview_window("companion") {
                        let _ = companion.destroy();
                    }
                    app_handle.exit(0);
                    return;
                }
                if let Some(pool) = window.app_handle().try_state::<Arc<HostDispatchPool>>() {
                    // Never synchronously dispatch Host work from the native window callback.
                    // Prevent close briefly, then apply the owner policy from the async runtime.
                    api.prevent_close();
                    let pool = Arc::clone(pool.inner());
                    let app_handle = window.app_handle().clone();
                    let closing_window = window.clone();
                    let request = serde_json::json!({
                        "protocol_version": 1,
                        "request_id": internal_request_id("native-close-policy"),
                        "command": "settings.get",
                        "payload": { "keys": ["close_to_tray"] }
                    })
                    .to_string();
                    tauri::async_runtime::spawn(async move {
                        let response = dispatch_host(pool, request).await;
                        if close_to_tray_enabled(&response) {
                            let _ = closing_window.hide();
                        } else {
                            if let Some(companion) = app_handle.get_webview_window("companion") {
                                // The companion must not keep the process alive after the main window exits.
                                let _ = companion.destroy();
                            }
                            app_handle.exit(0);
                        }
                    });
                } else if let Some(companion) = window.app_handle().get_webview_window("companion")
                {
                    let _ = companion.destroy();
                }
            }
        })
        .setup(|app| {
            let icon =
                tauri::image::Image::from_bytes(include_bytes!("../../../assets/kira_icon.png"))?;
            let show_item = MenuItem::with_id(app, "show", "Show AOne", true, None::<&str>)?;
            let hide_item = MenuItem::with_id(app, "hide", "Hide AOne", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit AOne", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &hide_item, &quit_item])?;

            let tray = TrayIconBuilder::new()
                .icon(icon)
                .tooltip("AOne")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_main_window(app),
                    "hide" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    ) {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;
            let _ = app.manage(tray);
            Ok(())
        })
        .build(tauri::generate_context!())?;

    // BUG-064: let the Host resolve the bundled ASR sidecar from the Tauri resource
    // directory in installed builds, without requiring a repository checkout.
    if let Ok(resource_dir) = app.path().resource_dir() {
        std::env::set_var("KIRA_RESOURCE_DIR", resource_dir);
    }
    let data_dir = data_dir::resolve_data_dir(app.path().app_data_dir()?)?;
    let diagnostics_dir = data_dir.join("diagnostics");
    let crash_file =
        data_dir::open_diagnostics_file(&diagnostics_dir.join("crash-evidence.jsonl"))?;
    let telemetry_file = data_dir::open_diagnostics_file(&diagnostics_dir.join("telemetry.jsonl"))?;
    // This fixed, owner-protected file records failures from earlier desktop launches.
    // It is optional so an unavailable historical log never prevents the app from starting.
    let startup_error_file = data_dir::open_diagnostics_file(&startup_diagnostics_path()).ok();
    let (host, mut runtime) = Host::start_with_file_sinks(
        HostConfig::new(data_dir),
        crash_file,
        telemetry_file,
        startup_error_file,
        16 * 1024 * 1024,
    )
    .map_err(io::Error::other)?;
    let host = Arc::new(host);

    if host.install_crash_evidence_panic_hook().is_err() {
        host.close();
        runtime.shutdown();
        return Err(io::Error::other("Crash Evidence panic hook could not be installed").into());
    }

    // Host request work runs on a bounded pool; the non-thread-safe Application Runtime
    // remains owned by this main-thread stack frame for its full lifetime.
    let dispatch_pool = match HostDispatchPool::start(Arc::clone(&host)) {
        Ok(pool) => Arc::new(pool),
        Err(error) => {
            host.close();
            runtime.shutdown();
            return Err(error.into());
        }
    };
    if !app.manage(Arc::clone(&host)) {
        dispatch_pool.shutdown();
        let _ = dispatch_pool.wait_for_shutdown(HOST_DISPATCH_STOP_GRACE);
        host.close();
        runtime.shutdown();
        return Err(io::Error::other("Tauri Host state could not be registered").into());
    }
    if !app.manage(Arc::clone(&dispatch_pool)) {
        dispatch_pool.shutdown();
        let _ = dispatch_pool.wait_for_shutdown(HOST_DISPATCH_STOP_GRACE);
        host.close();
        runtime.shutdown();
        return Err(io::Error::other("Tauri Host dispatch pool could not be registered").into());
    }

    let (stop, event_worker, event_done) =
        match start_event_forwarder(app.handle().clone(), Arc::clone(&host)) {
            Ok(worker) => worker,
            Err(error) => {
                host.close();
                runtime.shutdown();
                return Err(error.into());
            }
        };

    let startup_health = host.startup_health_handle();
    let startup_health_for_events = startup_health.clone();
    let diagnostics = host.diagnostics_handle();
    let mut startup_ack_attempted = false;
    let exit_code = app.run_return(move |app_handle, event| {
        if matches!(event, tauri::RunEvent::Ready) && !startup_ack_attempted {
            startup_ack_attempted = true;
            let healthy = diagnostics
                .check_health(Some("tauri-startup"))
                .is_ok_and(|run| {
                    run.snapshot.complete && run.snapshot.overall == HealthStatus::Healthy
                });
            if !healthy || startup_health_for_events.mark_healthy().is_err() {
                app_handle.exit(1);
            }
        }
    });

    // Close admission, signal every active dispatch request, and wait for handlers to
    // finish before any Runtime service is torn down beneath them.
    dispatch_pool.shutdown();
    let dispatch_workers_stopped = dispatch_pool.drain_workers();
    let event_worker_stopped = stop_event_forwarder(&stop, &host, event_worker, &event_done);
    host.close();
    runtime.shutdown();
    if !dispatch_workers_stopped
        || !event_worker_stopped
        || startup_health.mark_clean_shutdown().is_err()
    {
        if exit_code == 0 {
            return Ok(1);
        }
    }

    Ok(exit_code)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => match u8::try_from(code) {
            Ok(code) => ExitCode::from(code),
            Err(_) => ExitCode::FAILURE,
        },
        Err(error) => {
            // Keep terminal output payload-free, but persist the error chain in the
            // owner-protected local diagnostics directory for startup troubleshooting.
            let _ = write_startup_failure_diagnostics(&startup_diagnostics_path(), error.as_ref());
            let stderr = io::stderr();
            let mut output = stderr.lock();
            let _ = write_startup_failure_notice(&mut output);
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{write_redacted_panic_notice, write_startup_failure_notice};
    use std::io::{self, Write};

    struct FailingWriter;

    impl Write for FailingWriter {
        fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed"))
        }
    }

    #[test]
    fn redacted_panic_fallback_emits_only_a_fixed_payload_free_notice() {
        let mut output = Vec::new();
        write_redacted_panic_notice(&mut output).expect("write fixed notice");
        let notice = String::from_utf8(output).expect("UTF-8 notice");
        assert_eq!(
            notice,
            "AOne desktop host: panic captured; details redacted\n"
        );
        assert!(!notice.contains("secret panic payload"));
    }

    #[test]
    fn startup_failure_notice_never_includes_error_details() {
        let mut output = Vec::new();
        write_startup_failure_notice(&mut output).expect("write fixed notice");
        assert_eq!(
            String::from_utf8(output).expect("UTF-8 notice"),
            "AOne desktop host failed to start; details redacted\n"
        );
    }

    #[test]
    fn startup_failure_details_are_written_to_the_local_diagnostics_file() {
        let directory = tempfile::tempdir().expect("temporary diagnostics directory");
        let path = directory
            .path()
            .join("diagnostics")
            .join("startup-error.log");
        let cause = io::Error::new(io::ErrorKind::NotFound, "inner startup cause");
        let error = io::Error::new(io::ErrorKind::Other, cause);

        super::write_startup_failure_diagnostics(&path, &error).expect("write startup diagnostics");

        let contents = std::fs::read_to_string(path).expect("read startup diagnostics");
        assert!(contents.contains("startup failure at "));
        assert!(contents.contains("error:"));
        assert!(contents.contains("caused by: inner startup cause"));
    }

    #[test]
    fn redacted_panic_fallback_returns_io_errors_without_panicking() {
        assert!(write_redacted_panic_notice(&mut FailingWriter).is_err());
        assert!(write_startup_failure_notice(&mut FailingWriter).is_err());
    }

    #[test]
    fn companion_window_does_not_snap_to_edges_and_stays_within_monitor_bounds() {
        let monitor_origin = tauri::PhysicalPosition::new(-1920, 0);
        let monitor_size = tauri::PhysicalSize::new(1920, 1080);
        let window_size = tauri::PhysicalSize::new(300, 420);

        let near_left_top = super::clamped_companion_position(
            tauri::PhysicalPosition::new(-1918, 3),
            window_size,
            monitor_origin,
            monitor_size,
        );
        assert_eq!(near_left_top, tauri::PhysicalPosition::new(-1918, 3));

        let near_right_bottom = super::clamped_companion_position(
            tauri::PhysicalPosition::new(-305, 650),
            window_size,
            monitor_origin,
            monitor_size,
        );
        assert_eq!(near_right_bottom, tauri::PhysicalPosition::new(-305, 650));

        let offscreen = super::clamped_companion_position(
            tauri::PhysicalPosition::new(-5000, -4000),
            window_size,
            monitor_origin,
            monitor_size,
        );
        assert_eq!(offscreen, tauri::PhysicalPosition::new(-1920, 0));

        let overflow = super::clamped_companion_position(
            tauri::PhysicalPosition::new(-200, 900),
            window_size,
            monitor_origin,
            monitor_size,
        );
        assert_eq!(overflow, tauri::PhysicalPosition::new(-300, 660));
    }
}

#[cfg(test)]
mod updater_shutdown_tests {
    use super::updater_shutdown_marker_matches;

    #[test]
    fn updater_shutdown_requires_the_exact_owner_marker() {
        assert!(updater_shutdown_marker_matches(b"KIRA_UPDATE_SHUTDOWN_V1"));
        assert!(!updater_shutdown_marker_matches(b""));
        assert!(!updater_shutdown_marker_matches(
            b"KIRA_UPDATE_SHUTDOWN_V1\n"
        ));
        assert!(!updater_shutdown_marker_matches(b"another-process"));
    }
}

#[cfg(test)]
mod host_dispatch_pool_tests {
    use super::{
        dispatch_wait, DispatchContext, DispatchSubmitError, HostDispatchPool,
        HOST_DISPATCH_STOP_GRACE,
    };
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc, Barrier, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn dispatch_metadata_extracts_deduplication_and_queue_fields_from_one_envelope_parse() {
        let raw = r#"{"request_id":"slow-1","command":"chat.submit_message","payload":{"text":"private"}}"#;
        let metadata = super::DispatchMetadata::from_raw(raw);
        assert_eq!(metadata.request_id, "slow-1");
        assert_eq!(metadata.command.as_deref(), Some("chat.submit_message"));
        assert!(!metadata
            .command
            .as_deref()
            .unwrap_or("")
            .contains("private"));

        let malformed = super::DispatchMetadata::from_raw("not json");
        assert!(malformed.request_id.is_empty());
        assert!(malformed.command.is_none());
    }

    #[test]
    fn pool_passes_request_metadata_to_the_worker_with_the_raw_envelope() {
        let (metadata_tx, metadata_rx) = mpsc::channel();
        let handler: Arc<
            dyn Fn(String, super::DispatchMetadata, Arc<super::DispatchContext>) -> String
                + Send
                + Sync,
        > = Arc::new(move |request: String, metadata, _context| {
            metadata_tx
                .send((metadata.request_id, metadata.command))
                .unwrap();
            format!("handled:{request}")
        });
        let pool = HostDispatchPool::with_handler(handler, 1, 1).unwrap();
        let raw = r#"{"request_id":"metadata-1","command":"voice.status","payload":{}}"#;
        assert_eq!(
            pool.submit(raw.to_owned())
                .unwrap()
                .recv_timeout(Duration::from_secs(1))
                .unwrap(),
            format!("handled:{raw}")
        );
        let (request_id, command) = metadata_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(request_id, "metadata-1");
        assert_eq!(command.as_deref(), Some("voice.status"));
        pool.shutdown();
        assert!(pool.wait_for_shutdown(HOST_DISPATCH_STOP_GRACE));
    }

    #[test]
    fn bounded_pool_rejects_requests_when_workers_and_queue_are_full() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let handler: Arc<
            dyn Fn(String, super::DispatchMetadata, Arc<super::DispatchContext>) -> String
                + Send
                + Sync,
        > = {
            let release_rx = Arc::clone(&release_rx);
            Arc::new(
                move |request: String,
                      _metadata: super::DispatchMetadata,
                      _context: Arc<super::DispatchContext>| {
                    entered_tx.send(request.clone()).unwrap();
                    release_rx.lock().unwrap().recv().unwrap();
                    format!("handled:{request}")
                },
            )
        };
        let pool = HostDispatchPool::with_handler(handler, 1, 1).unwrap();

        let first = pool.submit("first".to_owned()).unwrap();
        assert_eq!(
            entered_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            "first"
        );
        let second = pool.submit("second".to_owned()).unwrap();
        assert!(matches!(
            pool.submit("third".to_owned()),
            Err(DispatchSubmitError::QueueFull)
        ));

        release_tx.send(()).unwrap();
        assert_eq!(
            first.recv_timeout(Duration::from_secs(1)).unwrap(),
            "handled:first"
        );
        assert_eq!(
            entered_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            "second"
        );
        release_tx.send(()).unwrap();
        assert_eq!(
            second.recv_timeout(Duration::from_secs(1)).unwrap(),
            "handled:second"
        );

        pool.shutdown();
        assert!(pool.wait_for_shutdown(HOST_DISPATCH_STOP_GRACE));
    }

    #[test]
    fn bounded_pool_executes_independent_requests_on_distinct_workers() {
        let barrier = Arc::new(Barrier::new(3));
        let handler: Arc<
            dyn Fn(String, super::DispatchMetadata, Arc<super::DispatchContext>) -> String
                + Send
                + Sync,
        > = {
            let barrier = Arc::clone(&barrier);
            Arc::new(
                move |request: String,
                      _metadata: super::DispatchMetadata,
                      _context: Arc<super::DispatchContext>| {
                    barrier.wait();
                    format!("handled:{request}")
                },
            )
        };
        let pool = HostDispatchPool::with_handler(handler, 2, 2).unwrap();
        let first = pool.submit("one".to_owned()).unwrap();
        let second = pool.submit("two".to_owned()).unwrap();

        // Both workers must reach the barrier; a single worker would time out here.
        thread::spawn(move || {
            barrier.wait();
        })
        .join()
        .expect("release test barrier");

        let mut replies = vec![
            first.recv_timeout(Duration::from_secs(1)).unwrap(),
            second.recv_timeout(Duration::from_secs(1)).unwrap(),
        ];
        replies.sort();
        assert_eq!(replies, vec!["handled:one", "handled:two"]);
        pool.shutdown();
        assert!(pool.wait_for_shutdown(HOST_DISPATCH_STOP_GRACE));
    }

    #[test]
    fn shutdown_rejects_new_work_and_drains_queued_jobs_without_running_them() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let handler: Arc<
            dyn Fn(String, super::DispatchMetadata, Arc<super::DispatchContext>) -> String
                + Send
                + Sync,
        > = {
            let release_rx = Arc::clone(&release_rx);
            Arc::new(
                move |request: String,
                      _metadata: super::DispatchMetadata,
                      _context: Arc<super::DispatchContext>| {
                    entered_tx.send(request.clone()).unwrap();
                    release_rx.lock().unwrap().recv().unwrap();
                    format!("handled:{request}")
                },
            )
        };
        let pool = HostDispatchPool::with_handler(handler, 1, 2).unwrap();
        let active = pool.submit("active".to_owned()).unwrap();
        assert_eq!(
            entered_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            "active"
        );
        let queued = pool.submit("queued".to_owned()).unwrap();

        pool.shutdown();
        assert!(matches!(
            pool.submit("after-shutdown".to_owned()),
            Err(DispatchSubmitError::Stopping)
        ));
        release_tx.send(()).unwrap();
        assert_eq!(
            active.recv_timeout(Duration::from_secs(1)).unwrap(),
            "handled:active"
        );
        let queued_reply = queued.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(queued_reply.contains("host_stopping"));
        assert!(pool.wait_for_shutdown(HOST_DISPATCH_STOP_GRACE));
    }

    #[test]
    fn timeout_returns_request_handle_and_deduplicates_retries_without_rerunning_side_effects() {
        let calls = Arc::new(AtomicUsize::new(0));
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let handler: Arc<
            dyn Fn(String, super::DispatchMetadata, Arc<DispatchContext>) -> String + Send + Sync,
        > = {
            let calls = Arc::clone(&calls);
            Arc::new(
                move |request: String,
                      _metadata: super::DispatchMetadata,
                      _context: Arc<DispatchContext>| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    entered_tx.send(()).unwrap();
                    release_rx.lock().unwrap().recv().unwrap();
                    format!("handled:{request}")
                },
            )
        };
        let pool = Arc::new(
            HostDispatchPool::with_handler_and_timeout(handler, 1, 2, Duration::from_millis(80))
                .unwrap(),
        );
        let raw =
            r#"{"request_id":"slow-1","command":"chat.submit_message","payload":{}}"#.to_owned();

        let pool_for_wait = Arc::clone(&pool);
        let raw_for_wait = raw.clone();
        let first = thread::spawn(move || dispatch_wait(&pool_for_wait, raw_for_wait));
        entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();

        let duplicate = dispatch_wait(&pool, raw.clone());
        let duplicate: serde_json::Value = serde_json::from_str(&duplicate).unwrap();
        assert_eq!(duplicate["error"]["code"], "request_in_progress");
        assert_eq!(duplicate["error"]["still_running"], true);
        assert_eq!(duplicate["error"]["request_handle"], "slow-1");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let timed_out = first.join().unwrap();
        let timed_out: serde_json::Value = serde_json::from_str(&timed_out).unwrap();
        assert_eq!(timed_out["error"]["code"], "request_timeout");
        assert_eq!(timed_out["error"]["request_handle"], "slow-1");
        assert_eq!(timed_out["error"]["still_running"], true);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        release_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while pool.is_running("slow-1") && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!pool.is_running("slow-1"));
        let retry = dispatch_wait(&pool, raw);
        assert!(retry.starts_with("handled:"), "{retry}");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        pool.shutdown();
        assert!(pool.drain_workers());
    }

    #[test]
    fn timeout_signals_the_handler_cancellation_token() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (cancelled_tx, cancelled_rx) = mpsc::channel();
        let handler: Arc<
            dyn Fn(String, super::DispatchMetadata, Arc<DispatchContext>) -> String + Send + Sync,
        > = Arc::new(
            move |_request: String,
                  _metadata: super::DispatchMetadata,
                  context: Arc<DispatchContext>| {
                entered_tx.send(()).unwrap();
                while !context.is_cancelled() {
                    thread::sleep(Duration::from_millis(2));
                }
                cancelled_tx.send(()).unwrap();
                "cancelled".to_owned()
            },
        );
        let pool =
            HostDispatchPool::with_handler_and_timeout(handler, 1, 1, Duration::from_millis(60))
                .unwrap();
        let response = dispatch_wait(
            &pool,
            r#"{"request_id":"cooperative","command":"x","payload":{}}"#.to_owned(),
        );
        let response: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["error"]["code"], "request_timeout");
        entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        cancelled_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        pool.shutdown();
        assert!(pool.drain_workers());
    }

    #[test]
    fn shutdown_cancels_active_handlers_and_drain_waits_until_non_cooperative_work_finishes() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let handler: Arc<
            dyn Fn(String, super::DispatchMetadata, Arc<DispatchContext>) -> String + Send + Sync,
        > = Arc::new(
            move |_request: String,
                  _metadata: super::DispatchMetadata,
                  context: Arc<DispatchContext>| {
                entered_tx.send(()).unwrap();
                while !context.is_cancelled() {
                    thread::sleep(Duration::from_millis(2));
                }
                "cancelled-observed".to_owned()
            },
        );
        let pool = HostDispatchPool::with_handler(handler, 1, 1).unwrap();
        let active = pool
            .submit(r#"{"request_id":"cooperative","command":"x","payload":{}}"#.to_owned())
            .unwrap();
        entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        pool.shutdown();
        assert_eq!(
            active.recv_timeout(Duration::from_secs(1)).unwrap(),
            "cancelled-observed"
        );
        assert!(pool.drain_workers());

        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let handler: Arc<
            dyn Fn(String, super::DispatchMetadata, Arc<DispatchContext>) -> String + Send + Sync,
        > = Arc::new(
            move |_request: String,
                  _metadata: super::DispatchMetadata,
                  _context: Arc<DispatchContext>| {
                entered_tx.send(()).unwrap();
                release_rx.lock().unwrap().recv().unwrap();
                "finished".to_owned()
            },
        );
        let pool = Arc::new(HostDispatchPool::with_handler(handler, 1, 1).unwrap());
        let active = pool
            .submit(r#"{"request_id":"non-cooperative","command":"x","payload":{}}"#.to_owned())
            .unwrap();
        entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();
        pool.shutdown();
        let drained = Arc::new(AtomicBool::new(false));
        let waiter = {
            let pool = Arc::clone(&pool);
            let drained = Arc::clone(&drained);
            thread::spawn(move || {
                assert!(pool.drain_workers());
                drained.store(true, Ordering::Release);
            })
        };
        thread::sleep(Duration::from_millis(80));
        assert!(!drained.load(Ordering::Acquire));
        release_tx.send(()).unwrap();
        assert_eq!(
            active.recv_timeout(Duration::from_secs(1)).unwrap(),
            "finished"
        );
        waiter.join().unwrap();
        assert!(drained.load(Ordering::Acquire));
    }
}

#[cfg(test)]
mod companion_dispatch_policy_tests {
    use super::companion_command_allowed;
    use serde_json::json;

    #[test]
    fn companion_allows_only_read_only_surface_commands() {
        assert!(companion_command_allowed(
            "settings.get",
            &json!({"keys":["active_character_id"]}),
            None,
            None
        ));
        assert!(companion_command_allowed(
            "character.list",
            &json!({}),
            None,
            None
        ));
        assert!(companion_command_allowed(
            "voice.status",
            &json!({}),
            None,
            None
        ));
        assert!(!companion_command_allowed(
            "settings.get",
            &json!({"keys":["api_key"]}),
            None,
            None
        ));
        assert!(!companion_command_allowed(
            "chat.submit_message",
            &json!({}),
            None,
            None
        ));
        assert!(!companion_command_allowed(
            "providers.remove_provider",
            &json!({"provider_id":"custom-x"}),
            None,
            None
        ));
    }

    #[test]
    fn companion_emotion_reads_are_bound_to_the_host_active_character() {
        assert!(companion_command_allowed(
            "emotion.current",
            &json!({"character_id":"mika"}),
            Some("mika"),
            Some("mika")
        ));
        assert!(!companion_command_allowed(
            "emotion.current",
            &json!({"character_id":"ren"}),
            Some("ren"),
            Some("mika")
        ));
        assert!(!companion_command_allowed(
            "emotion.current",
            &json!({"character_id":"mika","include_private":true}),
            Some("mika"),
            Some("mika")
        ));
        assert!(!companion_command_allowed(
            "emotion.current",
            &json!({"character_id":"mika"}),
            Some("ren"),
            Some("mika")
        ));
    }
}
