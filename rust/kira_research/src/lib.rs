//! Kira Research domain (KRP-024), first slice: the shared safe-network policy that every later
//! slice (web search, deep research, news refresh, MCP over HTTP) must go through.
//!
//! * `url_policy`  — address normalization, port / name / address-class SSRF rules;
//! * `resolver`    — DNS and peer validation behind a `HostResolver` port;
//! * `fetch`       — the bounded manual-redirect fetch algorithm behind an `HttpTransport` port;
//! * `privacy`     — outbound query / address secret and private-data refusal;
//! * `provenance`  — only user-written or same-research addresses may be opened;
//! * `mcp`         — `kira_mcp.json` reader and JSON-RPC/MCP message rules and the stdio client adapter.
//!
//! No socket is opened here (the stdio MCP adapter spawns a child process, nothing else does). Real
//! network access is an adapter that implements the ports.
#[cfg(feature = "ureq-adapter")]
pub mod adapter_ureq;
pub mod dates;
pub mod error;
pub mod extract;
pub mod fetch;
pub mod mcp;
pub mod privacy;
pub mod provenance;
pub mod rank;
pub mod resolver;
pub mod search;
pub mod session;
pub mod url_policy;
#[cfg(feature = "capability")]
pub mod web_fetch;

pub use error::GuardError;
pub use fetch::{FetchLimits, Fetched, HttpTransport, SafeFetcher};
pub use privacy::{contains_secret, safe_query, safe_url, KnownSecrets};
pub use provenance::{canonical_url, UrlProvenance};
pub use resolver::{HostResolver, PeerEvidence, SystemResolver};
pub use url_policy::{clean_url, ip_blocked};
