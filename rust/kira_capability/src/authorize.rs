//! The one authorization pipeline:
//! resolve → validate args → scope → intent → taint/approval (one-shot grant) → Authorized.
use crate::catalogue::{ArgType, Capability, Catalogue};
use kira_harness_core::{confirmation_reason, Grants};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

pub type Args = Map<String, Value>;

#[derive(Clone, Debug)]
pub struct AuthContext {
    pub character_id: String,
    pub session_id: String,
    pub run_id: String,
    pub workspace: Option<String>,
    /// The user's current message, never model text.
    pub user_text: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Deny {
    UnknownCapability,
    BadArgs(String),
    ScopeMissing,
    IntentRequired,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Decision {
    Allow(Authorized),
    RequireApproval {
        reason: &'static str,
        digest: String,
    },
    Deny(Deny),
}

/// Proof of authorization. Only this module can build one, so the broker cannot be handed an
/// un-authorized call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Authorized {
    pub(crate) capability: Arc<Capability>,
    pub(crate) args: Args,
    pub(crate) digest: String,
    pub(crate) session_id: String,
    pub(crate) confirmed: bool,
}

impl Authorized {
    pub fn digest(&self) -> &str {
        &self.digest
    }
    pub fn capability_id(&self) -> &str {
        &self.capability.id
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn normalize_text(text: &str) -> String {
    let mapped: String = text
        .chars()
        .map(|c| match c {
            'ي' => 'ی',
            'ك' => 'ک',
            '\u{200c}' => ' ',
            c => c,
        })
        .collect::<String>()
        .to_lowercase();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn validate_args(cap: &Capability, args: &Args) -> Result<(), Deny> {
    let bad = |m: String| Err(Deny::BadArgs(m));
    for key in args.keys() {
        if !cap.args.iter().any(|a| &a.name == key) {
            return bad(format!("unknown argument {key}"));
        }
    }
    for spec in &cap.args {
        let Some(v) = args.get(&spec.name) else {
            if spec.required {
                return bad(format!("missing argument {}", spec.name));
            }
            continue;
        };
        let ok = match spec.ty {
            ArgType::Str => v
                .as_str()
                .is_some_and(|s| s.chars().count() <= spec.max_len),
            ArgType::Int => v.is_i64() || v.is_u64(),
            ArgType::Num => v.is_number(),
            ArgType::Bool => v.is_boolean(),
        };
        if !ok {
            return bad(format!("invalid type for {}", spec.name));
        }
        if !spec.allowed.is_empty()
            && !v
                .as_str()
                .is_some_and(|s| spec.allowed.iter().any(|a| a == s))
        {
            return bad(format!("value not allowed for {}", spec.name));
        }
    }
    Ok(())
}

/// Grants bind the exact capability, version, policy version, run and arguments.
pub fn digest(cap: &Capability, policy_version: u32, run_id: &str, args: &Args) -> String {
    let canonical = serde_json::to_string(&Value::Object(args.clone())).unwrap_or_default();
    let mut h = Sha256::new();
    for part in [
        cap.id.as_str(),
        &cap.version.to_string(),
        &policy_version.to_string(),
        run_id,
        &canonical,
    ] {
        h.update(part.as_bytes());
        h.update([0]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Default)]
struct SessionState {
    tainted: bool,
    grants: Grants,
}

pub struct Authorizer {
    catalogue: Catalogue,
    policy_version: u32,
    sessions: Mutex<HashMap<String, SessionState>>,
    sources: Mutex<HashMap<String, HashSet<String>>>,
    shared: Mutex<HashMap<String, Arc<Capability>>>,
    blocked_roots: Vec<String>,
}

impl Authorizer {
    pub fn new(catalogue: Catalogue, policy_version: u32) -> Self {
        let shared = catalogue
            .list()
            .map(|c| (c.id.clone(), Arc::new(c.clone())))
            .collect();
        Self {
            catalogue,
            policy_version,
            sessions: Mutex::new(HashMap::new()),
            sources: Mutex::new(HashMap::new()),
            shared: Mutex::new(shared),
            blocked_roots: Vec::new(),
        }
    }

    /// System/program/data roots that no path argument may reach.
    pub fn with_blocked_roots(mut self, roots: Vec<String>) -> Self {
        self.blocked_roots = roots;
        self
    }

    pub fn catalogue(&self) -> &Catalogue {
        &self.catalogue
    }

    pub fn is_tainted(&self, session: &str) -> bool {
        lock(&self.sessions).get(session).is_some_and(|s| s.tainted)
    }

    pub fn sources(&self, session: &str) -> Vec<String> {
        let mut v: Vec<String> = lock(&self.sources)
            .get(session)
            .map(|s| s.iter().cloned().collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    pub fn authorize(&self, ctx: &AuthContext, id: &str, args: &Args) -> Decision {
        let Some(cap) = self.catalogue.get(id) else {
            return Decision::Deny(Deny::UnknownCapability);
        };
        let Some(shared) = lock(&self.shared).get(id).cloned() else {
            return Decision::Deny(Deny::UnknownCapability);
        };
        if let Err(d) = validate_args(cap, args) {
            return Decision::Deny(d);
        }
        for spec in cap.args.iter().filter(|a| a.path) {
            if let Some(raw) = args.get(&spec.name).and_then(Value::as_str) {
                if let Err(why) = crate::paths::check(ctx.workspace.as_deref(), raw, &self.blocked_roots) {
                    return Decision::Deny(Deny::BadArgs(format!("{}: {why}", spec.name)));
                }
            }
        }
        let has_ws = ctx.workspace.as_deref().is_some_and(|w| !w.is_empty());
        if ctx.character_id.is_empty()
            || ctx.session_id.is_empty()
            || ctx.run_id.is_empty()
            || (cap.needs_workspace && !has_ws)
        {
            return Decision::Deny(Deny::ScopeMissing);
        }
        if !cap.intent_keywords.is_empty() {
            let text = normalize_text(&ctx.user_text);
            if !cap
                .intent_keywords
                .iter()
                .any(|k| text.contains(&normalize_text(k)))
            {
                return Decision::Deny(Deny::IntentRequired);
            }
        }
        let dig = digest(cap, self.policy_version, &ctx.run_id, args);
        let mut sessions = lock(&self.sessions);
        let st = sessions.entry(ctx.session_id.clone()).or_default();
        let reason = confirmation_reason(cap.permission as u8, st.tainted);
        let mut confirmed = false;
        if !reason.is_empty() {
            if !st.grants.consume(&dig, Instant::now()) {
                return Decision::RequireApproval {
                    reason,
                    digest: dig,
                };
            }
            confirmed = true;
        }
        Decision::Allow(Authorized {
            capability: shared,
            args: args.clone(),
            digest: dig,
            session_id: ctx.session_id.clone(),
            confirmed,
        })
    }

    /// Record the user's approval of exactly this digest (one-shot, expiring).
    pub fn grant(&self, session: &str, digest: &str) {
        lock(&self.sessions)
            .entry(session.to_string())
            .or_default()
            .grants
            .grant(digest, Instant::now());
    }

    pub fn revoke_grants(&self, session: &str) {
        if let Some(s) = lock(&self.sessions).get_mut(session) {
            s.grants.clear();
        }
    }

    /// Called with every finished call; external content taints the session until `end_turn`.
    pub fn record_result(&self, auth: &Authorized, ok_or_error: bool) {
        if auth.capability.external && ok_or_error {
            lock(&self.sessions)
                .entry(auth.session_id.clone())
                .or_default()
                .tainted = true;
            lock(&self.sources)
                .entry(auth.session_id.clone())
                .or_default()
                .insert(auth.capability.id.clone());
        }
    }

    pub fn end_turn(&self, session: &str) {
        if let Some(s) = lock(&self.sessions).get_mut(session) {
            s.tainted = false;
            s.grants.clear();
        }
        lock(&self.sources).remove(session);
    }
}
