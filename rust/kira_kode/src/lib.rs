//! Kode execution core (KRP-025): a mission workspace copy with bounded, sensitive-safe file
//! use cases, evidence/finish gates, a typed command grammar and one bounded process runner.
//! Authorization and approvals stay in `kira_capability`; this crate holds no second policy.
pub mod agent;
pub mod capabilities;
pub mod command;
pub mod gates;
pub mod process;
pub mod workspace;
