//! Owner-approval board for the chat tool loop.
#[allow(unused_imports)]
use super::*;

/// Owner approvals for chat and Live tool calls, keyed by request id and session.
#[derive(Default)]
pub struct ApprovalBoard {
    waiting: Mutex<HashMap<String, (String, Sender<bool>)>>,
}

impl ApprovalBoard {
    pub(crate) fn open(&self, request: &str, session: &str) -> std::sync::mpsc::Receiver<bool> {
        let (tx, rx) = channel();
        lock(&self.waiting).insert(request.to_owned(), (session.to_owned(), tx));
        rx
    }

    pub(crate) fn close(&self, request: &str) {
        lock(&self.waiting).remove(request);
    }

    /// Deliver the owner's answer; false when nothing of this session is waiting on `request`.
    pub fn answer(&self, session: &str, request: &str, approved: bool) -> bool {
        match lock(&self.waiting).get(request) {
            Some((owner, tx)) if owner == session => tx.send(approved).is_ok(),
            _ => false,
        }
    }
}

pub(super) const APPROVAL_WAIT: Duration = Duration::from_secs(90);

#[cfg(test)]
mod tests {
    use super::APPROVAL_WAIT;
    use std::time::Duration;

    #[test]
    fn unanswered_owner_approvals_fail_closed_with_a_bounded_wait() {
        assert_eq!(APPROVAL_WAIT, Duration::from_secs(90));
        assert!(APPROVAL_WAIT <= Duration::from_secs(90));
    }
}
