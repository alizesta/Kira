//! Chat application core (KRP-018): provider-neutral context assembly, deterministic route
//! policy, one provider gateway with retry/failover/cooldowns, and a per-session FIFO queue.
//! No UI, no provider SDK, no persistence: those are ports/adapters.

pub mod context;
pub mod fastpath;
pub mod gateway;
pub mod latency;
pub mod queue;
pub mod failover;
pub mod quota;
pub mod retry;
pub mod route;
pub mod strategy;
pub mod state;
pub mod tools;
