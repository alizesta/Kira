//! One capability catalogue, one authorization authority, one execution broker (KRP-019).
//! Deny by default; the broker only runs what the authorizer proved (`Authorized` token).
pub mod authorize;
pub mod broker;
pub mod catalogue;
pub mod paths;
