//! Desktop-control vertical slice (OPT-052). OS access sits behind [`backend::DesktopBackend`];
//! authorization and approval stay with the Capability Authorizer/ExecutionBroker. This crate only
//! declares typed capabilities and an `Adapter`; it never grants itself approval.
pub mod backend;
pub mod capabilities;
pub mod controller;
pub mod dpi;
pub mod fake;
pub mod gamepad;
#[cfg(windows)]
pub mod gamepad_vigem;
pub mod lease;
pub mod ocr;
pub mod raw;
pub mod resolve;
#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub mod windows_raw;
