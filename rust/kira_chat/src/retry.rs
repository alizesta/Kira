//! Explicit retry and failover decisions. Ambiguous requests are never replayed on the same
//! target; partial output and cancellation end the turn.

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderError {
    pub kind: String,
    pub message: String,
    pub retryable: bool,
}

impl ProviderError {
    pub fn new(kind: &str, message: &str, retryable: bool) -> Self {
        Self {
            kind: kind.into(),
            message: message.into(),
            retryable,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetryDecision {
    pub continue_with_alternative: bool,
    pub retry_same_target: bool,
    pub retryable: bool,
    pub reason: String,
}

pub fn decide(
    error: &ProviderError,
    request_repeatable: bool,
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
    let same = error.retryable && request_repeatable;
    let reason = if same {
        "retry_same_target".to_string()
    } else if error.retryable {
        "alternate_target_only".to_string()
    } else {
        format!("permanent_{}_alternate_target_only", error.kind)
    };
    mk(true, same, reason)
}
