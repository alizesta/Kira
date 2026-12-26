//! Explicit retry and failover decisions. Ambiguous requests are never replayed on the same
//! target; partial output and cancellation end the turn.

/// Side-effect class of a provider operation. Same-target replay is allowed only when the
/// caller explicitly classifies the operation as read-only or idempotent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplayPolicy {
    Never,
    Idempotent,
    ReadOnly,
}

impl ReplayPolicy {
    fn allows_same_target_retry(self) -> bool {
        matches!(self, Self::Idempotent | Self::ReadOnly)
    }
}

/// Which quota window a 429 reported. `Unknown` keeps the old fixed backoff.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum QuotaWindow {
    #[default]
    Unknown,
    /// Requests/tokens per minute: temporary, honour `retry_after` when given.
    Minute,
    /// Requests per day: blocked until the provider's next daily reset.
    Day,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderError {
    pub kind: String,
    pub message: String,
    pub retryable: bool,
    /// Provider-supplied wait (Google `RetryInfo.retryDelay`), only ever set on quota errors.
    pub retry_after: Option<std::time::Duration>,
    pub quota_window: QuotaWindow,
}

impl ProviderError {
    pub fn new(kind: &str, message: &str, retryable: bool) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
            retryable,
            retry_after: None,
            quota_window: QuotaWindow::Unknown,
        }
    }

    /// Attach the quota window and provider wait parsed from a 429 body.
    pub fn with_quota_hint(mut self, window: QuotaWindow, retry_after: Option<std::time::Duration>) -> Self {
        self.quota_window = window;
        self.retry_after = retry_after;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetryDecision {
    pub continue_with_alternative: bool,
    pub retry_same_target: bool,
    pub retryable: bool,
    pub reason: String,
}

/// Backward-compatible boolean adapter. New callers should use an explicit ReplayPolicy.
pub fn decide(
    error: &ProviderError,
    request_repeatable: bool,
    partial_output: bool,
    cancelled: bool,
) -> RetryDecision {
    decide_with_policy(
        error,
        if request_repeatable { ReplayPolicy::Idempotent } else { ReplayPolicy::Never },
        partial_output,
        cancelled,
    )
}

/// Select retry/failover behavior from the operation's side-effect class.
pub fn decide_with_policy(
    error: &ProviderError,
    replay_policy: ReplayPolicy,
    partial_output: bool,
    cancelled: bool,
) -> RetryDecision {
    let mk = |alt, same, reason: String| RetryDecision {
        continue_with_alternative: alt,
        retry_same_target: same,
        retryable: error.retryable,
        reason,
    };
    if cancelled {
        return mk(false, false, "cancelled".into());
    }
    if partial_output {
        return mk(false, false, "partial_output_not_replayable".into());
    }
    let same = error.retryable && replay_policy.allows_same_target_retry();
    let reason = if same {
        match replay_policy {
            ReplayPolicy::ReadOnly => "retry_same_target_read_only".to_string(),
            ReplayPolicy::Idempotent => "retry_same_target_idempotent".to_string(),
            ReplayPolicy::Never => "retry_same_target".to_string(),
        }
    } else if error.retryable {
        "alternate_target_only".to_string()
    } else {
        format!("permanent_{}_alternate_target_only", error.kind)
    };
    mk(true, same, reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_policy_is_explicit_about_side_effect_safety() {
        let transient = ProviderError::new("timeout", "timed out", true);
        assert!(decide_with_policy(&transient, ReplayPolicy::ReadOnly, false, false).retry_same_target);
        assert!(decide_with_policy(&transient, ReplayPolicy::Idempotent, false, false).retry_same_target);
        assert!(!decide_with_policy(&transient, ReplayPolicy::Never, false, false).retry_same_target);
        assert!(!decide_with_policy(&transient, ReplayPolicy::ReadOnly, true, false).continue_with_alternative);
        assert!(!decide_with_policy(&transient, ReplayPolicy::ReadOnly, false, true).continue_with_alternative);
    }

    #[test]
    fn permanent_errors_can_fail_over_but_are_never_replayed_on_same_target() {
        let permanent = ProviderError::new("unsupported", "unsupported", false);
        let decision = decide_with_policy(&permanent, ReplayPolicy::ReadOnly, false, false);
        assert!(decision.continue_with_alternative);
        assert!(!decision.retry_same_target);
    }
}
