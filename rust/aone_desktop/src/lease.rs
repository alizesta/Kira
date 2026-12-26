//! One owner of the mouse and keyboard at a time. Chat, Live voice and the computer-use loop
//! all drive the same pointer, so every mutating action goes through this lease.
use std::sync::{Arc, Mutex, PoisonError};

/// Desktop tools that only look. Everything else is treated as moving the pointer or typing.
const READ_ONLY_TOOLS: &[&str] = &[
    "desktop_screen",
    "desktop_scan",
    "desktop_snapshot",
    "desktop_windows",
    "desktop_processes",
];

pub fn needs_input_lease(tool: &str) -> bool {
    !READ_ONLY_TOOLS.contains(&tool)
}

/// Shared handle; clones refer to the same lease.
#[derive(Clone, Default)]
pub struct InputLease(Arc<Mutex<Option<&'static str>>>);

/// Releases the lease when dropped, including on panic.
pub struct InputGuard(InputLease);

impl InputLease {
    /// Never waits: a queued action would run against a screen that has since changed.
    /// `Err` names the current holder.
    pub fn try_acquire(&self, holder: &'static str) -> Result<InputGuard, &'static str> {
        let mut current = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match *current {
            Some(busy) => Err(busy),
            None => {
                *current = Some(holder);
                Ok(InputGuard(self.clone()))
            }
        }
    }
}

impl Drop for InputGuard {
    fn drop(&mut self) {
        *(self.0).0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_holder_is_refused_until_the_first_releases() {
        let lease = InputLease::default();
        let guard = lease.try_acquire("desktop_task").ok().unwrap();
        assert_eq!(
            lease.clone().try_acquire("desktop tool").err(),
            Some("desktop_task")
        );
        drop(guard);
        assert!(lease.try_acquire("desktop tool").is_ok());
    }

    #[test]
    fn looking_never_needs_the_lease() {
        assert!(!needs_input_lease("desktop_screen"));
        assert!(needs_input_lease("desktop_mouse_click"));
    }
}
