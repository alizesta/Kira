//! Allowlisted dispatcher. Handlers are the Rust use cases; registering a name that is not in
//! the canonical schema is refused, so the registry cannot drift from the contract.
use crate::envelope::{error_response, ok_response, parse_request, CommandRequest, IpcError};
use crate::redact::redact;
use crate::schema::Registry;
use serde_json::Value;
use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};

pub type Handler = Box<dyn Fn(&CommandRequest) -> Result<Value, IpcError> + Send + Sync>;

pub struct Dispatcher {
    registry: Registry,
    handlers: HashMap<String, Handler>,
    closed: AtomicBool,
}

impl Dispatcher {
    pub fn new(registry: Registry) -> Self {
        Self {
            registry,
            handlers: HashMap::new(),
            closed: AtomicBool::new(false),
        }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn register(&mut self, command: &str, handler: Handler) -> Result<(), String> {
        if !self.registry.has_command(command) {
            return Err(format!("{command} is not in the v1 contract"));
        }
        if self.handlers.insert(command.into(), handler).is_some() {
            return Err(format!("{command} registered twice"));
        }
        Ok(())
    }

    /// Replace the handler of an already-registered command and hand back the previous one, so a later
    /// layer can wrap it instead of re-implementing it. A command without a handler is refused.
    pub fn replace(&mut self, command: &str, handler: Handler) -> Result<Handler, String> {
        match self.handlers.get_mut(command) {
            Some(slot) => Ok(std::mem::replace(slot, handler)),
            None => Err(format!("{command} has no handler to replace")),
        }
    }

    /// Commands in the contract that still have no Rust handler (migration progress).
    pub fn unimplemented(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .registry
            .command_names()
            .filter(|c| !self.handlers.contains_key(*c))
            .cloned()
            .collect();
        v.sort();
        v
    }

    /// After shutdown no command runs and no event may be emitted.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn dispatch(&self, raw: &str) -> String {
        self.dispatch_value(raw).to_string()
    }

    pub fn dispatch_value(&self, raw: &str) -> Value {
        self.dispatch_value_with_command(raw).0
    }

    /// Dispatch once and return the validated command metadata from the same envelope parse.
    /// Callers use this for payload-free telemetry instead of parsing the raw request again.
    pub fn dispatch_value_with_command(&self, raw: &str) -> (Value, Option<String>) {
        let req = match parse_request(raw, &self.registry) {
            Ok(r) => r,
            Err((id, e)) => return (error_response(&id, &e), None),
        };
        let command = req.command.clone();
        if self.is_closed() {
            return (
                error_response(
                    &req.request_id,
                    &IpcError::new("bridge_closed", "The application is shutting down", false),
                ),
                Some(command),
            );
        }
        if let Err(why) = self.registry.validate_payload(&req.command, &req.payload) {
            // the schema path is safe; the offending value is never echoed
            return (
                error_response(
                    &req.request_id,
                    &IpcError::new("invalid_argument", &why, true),
                ),
                Some(command),
            );
        }
        let Some(handler) = self.handlers.get(&req.command) else {
            return (
                error_response(
                    &req.request_id,
                    &IpcError::new(
                        "feature_unavailable",
                        "This feature is not available yet",
                        false,
                    ),
                ),
                Some(command),
            );
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| handler(&req)));
        let mut resp = match outcome {
            Ok(Ok(payload)) => ok_response(&req.request_id, payload),
            Ok(Err(e)) => error_response(&req.request_id, &e),
            Err(_) => error_response(
                &req.request_id,
                &IpcError::new("internal_error", "Internal error", true),
            ),
        };
        redact(&mut resp);
        (resp, Some(command))
    }
}
