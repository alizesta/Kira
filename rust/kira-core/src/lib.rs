//! Shared, domain-neutral contracts used by Kira's Rust engines.

mod identity;
mod policy;
mod time;

pub use identity::{CharacterId, CoreError};
pub use policy::PolicyVersion;
pub use time::{validate_finite_timestamp, validate_unix_timestamp};
