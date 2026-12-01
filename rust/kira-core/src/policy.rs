use serde::{Deserialize, Serialize};

/// Version marker shared by persisted domain policies.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PolicyVersion(u32);

impl PolicyVersion {
    pub const INITIAL: Self = Self(1);

    pub const fn new(version: u32) -> Option<Self> {
        if version == 0 {
            None
        } else {
            Some(Self(version))
        }
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}
