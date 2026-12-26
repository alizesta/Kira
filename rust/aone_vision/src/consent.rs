//! Consent is per session and per purpose, off by default. One purpose never implies another:
//! a snapshot is not continuous Eye capture, and neither is cloud/live streaming.
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Purpose {
    Snapshot,
    ContinuousDesktop,
    LiveStream,
    CloudUpload,
}

#[derive(Default)]
pub struct Consent {
    granted: HashMap<String, HashSet<Purpose>>,
}

impl Consent {
    pub fn grant(&mut self, session: &str, p: Purpose) {
        self.granted.entry(session.into()).or_default().insert(p);
    }

    pub fn revoke(&mut self, session: &str, p: Purpose) {
        if let Some(s) = self.granted.get_mut(session) {
            s.remove(&p);
        }
    }

    pub fn revoke_all(&mut self, session: &str) {
        self.granted.remove(session);
    }

    pub fn has(&self, session: &str, p: Purpose) -> bool {
        self.granted.get(session).is_some_and(|s| s.contains(&p))
    }
}
