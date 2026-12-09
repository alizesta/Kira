//! The one capability catalogue and authorization pipeline (KRP-019). Ports `kira/tools/registry.py`
//! (declaration, argument validation) and `kira/tools/sysaccess.py` (permission levels, explicit-intent
//! gate, taint, one-shot grants, bounded journal). Pure policy: it never runs a tool. Execution goes to
//! the one broker through typed backend adapters after this pipeline returns `Outcome::Allowed`.
//!
//! Order (deterministic, fail closed): resolve capability → execution guard → validate arguments →
//! confirmation reason (permission + taint) → grant check bound to exact tool+arguments → explicit-intent
//! gate. Identity is explicit: every call names its session; there is no ambient "active" session.

use crate::{confirmation_reason, Grants};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

pub const MAX_ARGS: usize = 64;
pub const MAX_ARGS_SIZE: usize = 2_000_000;
pub const MAX_VALUE_NODES: usize = 10_000;
pub const MAX_VALUE_DEPTH: usize = 32;
pub const JOURNAL_SIZE: usize = 300;
pub const DEFAULT_MAX_OUTPUT: usize = 6000;
pub const READ_P: u8 = 1;
pub const CONTROL_P: u8 = 2;
pub const FILE_P: u8 = 3;
pub const ELEVATED_P: u8 = 4;
pub const PROTECTED_P: u8 = 5;

/// Parameter names whose values are never written to the journal.
const PRIVATE_PARAMS: [&str; 8] = [
    "text", "content", "body", "password", "secret", "token", "key", "quote",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamType {
    Text,
    Integer,
    Number,
    Boolean,
    Array,
    Object,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub ty: ParamType,
    pub required: bool,
    pub default: Option<Value>,
    pub choices: Vec<Value>,
}

impl Param {
    pub fn new(name: &str, ty: ParamType) -> Self {
        Self {
            name: name.into(),
            ty,
            required: false,
            default: None,
            choices: vec![],
        }
    }
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
    pub fn default(mut self, v: Value) -> Self {
        self.default = Some(v);
        self
    }
    pub fn choices(mut self, v: Vec<Value>) -> Self {
        self.choices = v;
        self
    }
}

/// The user's CURRENT message must satisfy this gate; a model can never trigger the operation by itself.
#[derive(Clone, Default)]
pub enum IntentGate {
    #[default]
    None,
    /// Receives the normalised user text (see `norm_text`).
    Custom(Arc<dyn Fn(&str) -> bool + Send + Sync>),
}

#[derive(Clone)]
pub struct Capability {
    pub name: String,
    /// 1 READ, 2 CONTROL, 3 FILE, 4 ELEVATED, 5 PROTECTED. Anything else is refused at registration.
    pub permission: u8,
    pub domain: String,
    /// The backend adapter that really does the work (recorded in the journal).
    pub backend: String,
    pub categories: Vec<String>,
    pub params: Vec<Param>,
    pub intent: IntentGate,
    /// Its RESULT is content written by somebody else (web page, document, MCP/agent output).
    pub external: bool,
    pub verifies_result: bool,
    pub always_visible: bool,
    pub max_output: usize,
}

impl Capability {
    pub fn new(name: &str, permission: u8, domain: &str, backend: &str) -> Self {
        Self {
            name: name.into(),
            permission,
            domain: domain.into(),
            backend: backend.into(),
            categories: vec![],
            params: vec![],
            intent: IntentGate::None,
            external: false,
            verifies_result: false,
            always_visible: false,
            max_output: DEFAULT_MAX_OUTPUT,
        }
    }
    /// Stable non-display ID, never derived from description or category.
    pub fn capability_id(&self) -> String {
        format!("kira.{}", self.name)
    }
    /// Reading is the only side-effect-free class; anything that acts is unsafe to repeat.
    pub fn idempotent(&self) -> bool {
        self.permission == READ_P
    }
    pub fn always_confirm(&self) -> bool {
        self.permission >= ELEVATED_P
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum CatalogueError {
    Duplicate(String),
    InvalidName,
    InvalidPermission(u8),
}

impl std::fmt::Display for CatalogueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Duplicate(n) => write!(f, "capability already registered: {n}"),
            Self::InvalidName => f.write_str("capability name is invalid"),
            Self::InvalidPermission(p) => write!(f, "unknown permission level: {p}"),
        }
    }
}

impl std::error::Error for CatalogueError {}

/// One catalogue. Unknown names, unknown permission levels and malformed IDs are never executable.
#[derive(Default)]
pub struct Catalogue {
    tools: HashMap<String, Capability>,
}

impl Catalogue {
    pub fn register(&mut self, cap: Capability) -> Result<(), CatalogueError> {
        let name = cap.name.trim();
        if name.is_empty() || name != cap.name || name.len() > 128 || name.contains('.') {
            return Err(CatalogueError::InvalidName);
        }
        if !(READ_P..=PROTECTED_P).contains(&cap.permission) {
            return Err(CatalogueError::InvalidPermission(cap.permission));
        }
        if self.tools.contains_key(name) {
            return Err(CatalogueError::Duplicate(name.to_owned()));
        }
        self.tools.insert(name.to_owned(), cap);
        Ok(())
    }
    /// Remove every capability matching the predicate (refreshing an MCP server's tools). Returns the count.
    pub fn unregister_where(&mut self, pred: impl Fn(&Capability) -> bool) -> usize {
        let before = self.tools.len();
        self.tools.retain(|_, c| !pred(c));
        before - self.tools.len()
    }
    pub fn get(&self, name: &str) -> Option<&Capability> {
        self.tools.get(name.trim())
    }
    pub fn by_capability_id(&self, id: &str) -> Option<&Capability> {
        let (prefix, name) = id.split_once('.')?;
        (prefix == "kira" && !name.is_empty())
            .then(|| self.get(name))
            .flatten()
    }
    pub fn names(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.tools.keys().map(String::as_str).collect();
        v.sort_unstable();
        v
    }
    pub fn len(&self) -> usize {
        self.tools.len()
    }
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
    /// What a model may see for the selected request topics. An empty selection exposes only the
    /// always-visible meta capabilities, never the whole catalogue.
    pub fn visible_for(&self, categories: &[&str]) -> Vec<&Capability> {
        let mut v: Vec<&Capability> = self
            .tools
            .values()
            .filter(|c| {
                c.always_visible
                    || c.categories
                        .iter()
                        .any(|x| categories.iter().any(|w| w == x))
            })
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }
}

// ---------------------------------------------------------------- argument validation

#[derive(Debug, PartialEq, Eq)]
pub struct ArgError(pub String);

impl std::fmt::Display for ArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ArgError {}

fn bad<T>(m: impl Into<String>) -> Result<T, ArgError> {
    Err(ArgError(m.into()))
}

/// Reject values that cannot safely cross a JSON tool boundary (size and depth bounded).
fn validate_json(value: &Value) -> Result<(), ArgError> {
    let mut stack = vec![(value, 0usize)];
    let mut visited = 0usize;
    while let Some((v, depth)) = stack.pop() {
        visited += 1;
        if visited > MAX_VALUE_NODES {
            return bad("argument structure is too large");
        }
        if depth > MAX_VALUE_DEPTH {
            return bad("argument structure is too deep");
        }
        match v {
            Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(o) => stack.extend(o.values().map(|x| (x, depth + 1))),
            _ => {}
        }
    }
    Ok(())
}

fn coerce(p: &Param, v: &Value) -> Result<Value, ArgError> {
    if v.is_null() {
        return bad("value is empty");
    }
    match p.ty {
        ParamType::Text => match v {
            Value::Array(_) | Value::Object(_) => bad("must be text"),
            Value::String(s) => Ok(Value::String(s.trim().to_owned())),
            other => Ok(Value::String(other.to_string().trim().to_owned())),
        },
        ParamType::Array => {
            if !v.is_array() {
                return bad("must be a list");
            }
            validate_json(v)?;
            Ok(v.clone())
        }
        ParamType::Object => {
            if !v.is_object() {
                return bad("must be an object");
            }
            validate_json(v)?;
            Ok(v.clone())
        }
        ParamType::Integer => {
            if v.is_boolean() {
                return bad("must be an integer");
            }
            if let Some(i) = v.as_i64() {
                return Ok(Value::from(i));
            }
            let raw = match v {
                Value::String(s) => s.trim().to_owned(),
                Value::Number(n) => n.to_string(),
                _ => return bad("must be an integer"),
            };
            if raw.len() > 64 {
                return bad("numeric input is too long");
            }
            if let Ok(i) = raw.parse::<i64>() {
                return Ok(Value::from(i));
            }
            match raw.parse::<f64>() {
                Ok(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e18 => {
                    Ok(Value::from(f as i64))
                }
                Ok(f) if f.is_finite() && f.fract() == 0.0 => bad("integer is outside the 64-bit range"),
                _ => bad("must be an integer"),
            }
        }
        ParamType::Number => {
            let raw = match v {
                Value::String(s) => s.trim().to_owned(),
                Value::Number(n) => n.to_string(),
                _ => return bad("must be a number"),
            };
            if raw.len() > 128 {
                return bad("numeric input is too long");
            }
            match raw.parse::<f64>() {
                Ok(f) if f.is_finite() => match serde_json::Number::from_f64(f) {
                    Some(n) => Ok(Value::Number(n)),
                    None => bad("must be a finite number"),
                },
                _ => bad("must be a finite number"),
            }
        }
        ParamType::Boolean => {
            if let Value::Bool(b) = v {
                return Ok(Value::Bool(*b));
            }
            let low = match v {
                Value::String(s) => s.trim().to_lowercase(),
                Value::Number(n) => n.to_string(),
                _ => return bad("must be true or false"),
            };
            match low.as_str() {
                "1" | "true" | "yes" | "y" | "on" | "بله" | "آره" => Ok(Value::Bool(true)),
                "0" | "false" | "no" | "n" | "off" | "نه" | "خیر" => Ok(Value::Bool(false)),
                _ => bad("must be true or false"),
            }
        }
    }
}

/// Normalise and validate model-supplied arguments against the declaration. Unknown parameters are
/// refused (not ignored), required ones must be present, enums are enforced, defaults are applied.
pub fn clean_args(cap: &Capability, args: &Value) -> Result<Map<String, Value>, ArgError> {
    let empty = Map::new();
    let map = match args {
        Value::Null => &empty,
        Value::Object(m) => m,
        _ => return bad("tool arguments must be a JSON object"),
    };
    let weight: usize = map
        .values()
        .map(|v| match v {
            Value::String(s) => s.len(),
            Value::Array(a) => a.len(),
            Value::Object(o) => o.len(),
            _ => 0,
        })
        .sum();
    if map.len() > MAX_ARGS || weight > MAX_ARGS_SIZE {
        return bad("tool arguments exceed the allowed size; not run");
    }
    let unknown: Vec<&str> = map
        .keys()
        .filter(|k| !cap.params.iter().any(|p| &p.name == *k))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        let shown: Vec<&str> = unknown.iter().take(5).copied().collect();
        let more = if unknown.len() > 5 { ", ..." } else { "" };
        return bad(format!(
            "unknown parameter for {}: {}{more}; only declared parameters are accepted",
            cap.name,
            shown.join(", ")
        ));
    }
    let mut out = Map::new();
    for (key, value) in map {
        let Some(p) = cap.params.iter().find(|p| &p.name == key) else {
            continue;
        };
        if value.is_null()
            || (p.ty != ParamType::Text
                && value.as_str().is_some_and(|s| s.trim().is_empty()))
        {
            continue;
        }
        let cleaned = coerce(p, value).map_err(|e| ArgError(format!("argument '{key}' is invalid: {e}")))?;
        if !p.choices.is_empty() && !p.choices.contains(&cleaned) {
            return bad(format!("argument '{key}' must be one of the allowed values"));
        }
        out.insert(key.clone(), cleaned);
    }
    let missing: Vec<&str> = cap
        .params
        .iter()
        .filter(|p| p.required && out.get(&p.name).is_none_or(|v| v.as_str() == Some("")))
        .map(|p| p.name.as_str())
        .collect();
    if !missing.is_empty() {
        return bad(format!("missing required arguments: {}", missing.join(", ")));
    }
    for p in &cap.params {
        if !out.contains_key(&p.name) {
            if let Some(d) = &p.default {
                out.insert(p.name.clone(), d.clone());
            }
        }
    }
    Ok(out)
}

/// Lower-case, Arabic→Persian letter forms, ZWNJ as space, collapsed whitespace.
pub fn norm_text(text: &str) -> String {
    let mapped: String = text
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'ي' => 'ی',
            'ك' => 'ک',
            '\u{200c}' => ' ',
            c => c,
        })
        .collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Digest that binds an approval to exactly this tool and these arguments.
pub fn digest(tool: &str, args: &Map<String, Value>) -> String {
    let mut h = Sha256::new();
    h.update(tool.as_bytes());
    h.update([0u8]);
    h.update(Value::Object(args.clone()).to_string().as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// A short, secret-free description of the arguments for the journal.
pub fn args_brief(args: &Map<String, Value>) -> String {
    let mut parts = Vec::new();
    for (k, v) in args {
        let shown = match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        if PRIVATE_PARAMS.contains(&k.as_str()) {
            parts.push(format!("{k}=<{} chars>", shown.chars().count()));
        } else {
            parts.push(format!("{k}={}", shown.chars().take(60).collect::<String>()));
        }
    }
    parts.join(", ").chars().take(160).collect()
}

// ---------------------------------------------------------------- policy decisions

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Deny,
    RequireApproval,
    Allow,
}

/// DENY beats REQUIRE_APPROVAL beats ALLOW; nothing decided stays closed.
pub fn combine(decisions: &[Decision]) -> Decision {
    for want in [Decision::Deny, Decision::RequireApproval, Decision::Allow] {
        if decisions.contains(&want) {
            return want;
        }
    }
    Decision::Deny
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    UnknownTool(String),
    BadArgs(String),
    NoSession,
    /// Nothing ran and nothing changed.
    Denied { code: &'static str, message: String },
    /// `reason`: "elevated" | "protected" | "tainted". Ask the owner; a grant bound to these exact
    /// arguments allows the retry.
    NeedsConfirm {
        reason: &'static str,
        args: Map<String, Value>,
        stale_grant: bool,
    },
    /// `gate`: why a confirmation was involved ("" = none).
    Allowed {
        args: Map<String, Value>,
        gate: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalEntry {
    pub tool: String,
    pub domain: String,
    pub permission: u8,
    pub status: String,
    pub backend: String,
    pub confirmed: bool,
    pub verified: bool,
    pub args: String,
    pub summary: String,
}

#[derive(Default)]
struct SessionState {
    user_text: String,
    tainted: bool,
    sources: BTreeSet<String>,
    grants: Grants,
}

#[derive(Default)]
struct Inner {
    sessions: HashMap<String, SessionState>,
    journal: VecDeque<JournalEntry>,
}

/// Per-session intent, taint and grants plus the bounded journal. Sessions are fully independent.
pub struct AccessManager {
    inner: Mutex<Inner>,
    /// In the real application a confirmed call needs a grant created from the owner's own confirmation.
    pub require_grants: bool,
}

impl AccessManager {
    pub fn new(require_grants: bool) -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            require_grants,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// New user turn: the CURRENT message, taint cleared, external sources forgotten. Grants stay.
    pub fn begin_turn(&self, session: &str, user_text: &str) -> bool {
        if session.is_empty() {
            return false;
        }
        let mut g = self.lock();
        let s = g.sessions.entry(session.to_owned()).or_default();
        s.user_text = user_text.to_owned();
        s.tainted = false;
        s.sources.clear();
        true
    }

    /// Only ever tightens: external content reached this turn by another route.
    pub fn mark_tainted(&self, session: &str) {
        if session.is_empty() {
            return;
        }
        self.lock().sessions.entry(session.to_owned()).or_default().tainted = true;
    }

    pub fn tainted(&self, session: &str) -> bool {
        self.lock().sessions.get(session).is_some_and(|s| s.tainted)
    }

    pub fn taint_sources(&self, session: &str) -> Vec<String> {
        self.lock()
            .sessions
            .get(session)
            .map(|s| s.sources.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// One-shot, expiring approval for exactly this tool and these arguments.
    pub fn grant(&self, session: &str, tool: &str, args: &Map<String, Value>, now: Instant) -> bool {
        if session.is_empty() {
            return false;
        }
        let d = digest(tool, args);
        self.lock()
            .sessions
            .entry(session.to_owned())
            .or_default()
            .grants
            .grant(&d, now);
        true
    }

    /// Revoke one session's grants, or every grant with `None` (Stop).
    pub fn revoke_grants(&self, session: Option<&str>) {
        let mut g = self.lock();
        match session {
            Some(id) => {
                if let Some(s) = g.sessions.get_mut(id) {
                    s.grants.clear();
                }
            }
            None => g.sessions.values_mut().for_each(|s| s.grants.clear()),
        }
    }

    /// Drop ephemeral intent and grants once the owning session is fully drained.
    pub fn release_session(&self, session: &str) -> bool {
        self.lock().sessions.remove(session).is_some()
    }

    /// The whole pipeline for one call. Never runs anything.
    pub fn authorize(
        &self,
        catalogue: &Catalogue,
        session: &str,
        tool: &str,
        args: &Value,
        confirmed: bool,
        now: Instant,
        guard: Option<&dyn Fn(&Capability) -> Option<String>>,
    ) -> Outcome {
        if session.is_empty() {
            return Outcome::NoSession;
        }
        let Some(cap) = catalogue.get(tool) else {
            return Outcome::UnknownTool(tool.to_owned());
        };
        if let Some(g) = guard {
            if let Some(reason) = g(cap) {
                return Outcome::Denied {
                    code: "execution_guard",
                    message: reason,
                };
            }
        }
        let clean = match clean_args(cap, args) {
            Ok(c) => c,
            Err(e) => return Outcome::BadArgs(e.0),
        };
        let mut g = self.lock();
        let st = g.sessions.entry(session.to_owned()).or_default();
        let why = confirmation_reason(cap.permission, st.tainted);
        if !why.is_empty() {
            let granted = confirmed
                && (st.grants.consume(&digest(&cap.name, &clean), now) || !self.require_grants);
            if !granted {
                return Outcome::NeedsConfirm {
                    reason: why,
                    args: clean,
                    stale_grant: confirmed,
                };
            }
            return Outcome::Allowed {
                args: clean,
                gate: why,
            };
        }
        if let IntentGate::Custom(f) = &cap.intent {
            if !f(&norm_text(&st.user_text)) {
                return Outcome::Denied {
                    code: "explicit_request_required",
                    message: format!(
                        "{} runs only in response to an explicit request in the current message; nothing changed",
                        cap.name
                    ),
                };
            }
        }
        Outcome::Allowed {
            args: clean,
            gate: "",
        }
    }

    /// Record what really happened. An external capability taints the session even on error (an error
    /// message may carry attacker-controlled instructions); denied/bad-args outcomes never taint.
    pub fn record(
        &self,
        session: &str,
        cap: &Capability,
        status: &str,
        args: &Map<String, Value>,
        confirmed: bool,
        gate: &str,
        summary: &str,
    ) {
        let ok = status == "ok";
        let mut g = self.lock();
        if cap.external && (ok || status == "error") && !session.is_empty() {
            let s = g.sessions.entry(session.to_owned()).or_default();
            s.sources.insert(cap.name.clone());
            s.tainted = true;
        }
        if g.journal.len() >= JOURNAL_SIZE {
            g.journal.pop_front();
        }
        g.journal.push_back(JournalEntry {
            tool: cap.name.clone(),
            domain: cap.domain.clone(),
            permission: cap.permission,
            status: status.to_owned(),
            backend: cap.backend.clone(),
            confirmed: confirmed && ok && (cap.always_confirm() || gate == "tainted"),
            verified: cap.verifies_result && ok,
            args: args_brief(args),
            summary: summary.chars().take(220).collect(),
        });
    }

    pub fn recent(&self, n: usize) -> Vec<JournalEntry> {
        let g = self.lock();
        let skip = g.journal.len().saturating_sub(n);
        g.journal.iter().skip(skip).cloned().collect()
    }
}
