//! Minimal shared policy primitives used by capability authorization and execution.
//! The former Harness run loop, durable run store, budgets and agent engine have been retired.

pub mod path_policy;

/// Permission levels used by the single capability authorization pipeline.
pub const CONTROL: u8 = 2;
pub const FILE: u8 = 3;
pub const ELEVATED: u8 = 4;
pub const PROTECTED: u8 = 5;

/// Empty when no confirmation is needed; unknown permission levels fail closed.
pub fn confirmation_reason(permission: u8, tainted: bool) -> &'static str {
    match permission {
        ELEVATED => "elevated",
        CONTROL | FILE if tainted => "tainted",
        1..=FILE => "",
        _ => "protected",
    }
}

pub const MAX_SAME_FAILURE: u32 = 2;

/// Prevents blind repeats after repeated failures in one execution scope.
#[derive(Default)]
pub struct RepeatGuard(std::collections::HashMap<String, u32>);

impl RepeatGuard {
    pub fn allows(&self, key: &str) -> bool {
        self.0.get(key).copied().unwrap_or(0) < MAX_SAME_FAILURE
    }

    pub fn record_failure(&mut self, key: &str, side_effect: bool) {
        let count = self.0.entry(key.to_owned()).or_insert(0);
        *count = if side_effect { MAX_SAME_FAILURE } else { count.saturating_add(1) };
    }
}

/// One-shot, expiring approvals bound to an exact authorized capability digest.
pub const GRANT_TTL: std::time::Duration = std::time::Duration::from_secs(300);

#[derive(Default)]
pub struct Grants(std::collections::HashMap<String, std::time::Instant>);

impl Grants {
    pub fn grant(&mut self, digest: &str, now: std::time::Instant) {
        self.0.retain(|_, expiry| *expiry > now);
        self.0.insert(digest.to_owned(), now + GRANT_TTL);
    }

    pub fn consume(&mut self, digest: &str, now: std::time::Instant) -> bool {
        self.0.remove(digest).is_some_and(|expiry| expiry > now)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_are_one_shot_and_expire() {
        let (mut grants, now) = (Grants::default(), std::time::Instant::now());
        grants.grant("digest", now);
        assert!(grants.consume("digest", now));
        assert!(!grants.consume("digest", now));
        grants.grant("digest", now);
        assert!(!grants.consume("digest", now + GRANT_TTL));
    }

    #[test]
    fn repeated_failures_are_bounded_and_side_effects_never_repeat() {
        let mut guard = RepeatGuard::default();
        guard.record_failure("read", false);
        assert!(guard.allows("read"));
        guard.record_failure("read", false);
        assert!(!guard.allows("read"));
        guard.record_failure("write", true);
        assert!(!guard.allows("write"));
        assert!(guard.allows("unrelated"));
    }

    #[test]
    fn approval_policy_fails_closed_for_unknown_permissions() {
        assert_eq!(confirmation_reason(1, true), "");
        assert_eq!(confirmation_reason(CONTROL, false), "");
        assert_eq!(confirmation_reason(FILE, true), "tainted");
        assert_eq!(confirmation_reason(ELEVATED, false), "elevated");
        assert_eq!(confirmation_reason(PROTECTED, false), "protected");
        assert_eq!(confirmation_reason(255, false), "protected");
    }
}
