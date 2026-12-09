//! Backward-compatible facade for the connectivity domain.
//!
//! New code should use [`crate::connectivity`]. Keeping this narrow facade
//! avoids breaking the existing CLI/API surface while ensuring there is only
//! one implementation of configuration and provider planning.

pub use crate::connectivity::config::{
    load, save, ConnectionConfig, ManagedResource, ProcessOwnership, VerificationState, PROVIDERS,
};
pub use crate::connectivity::manager::CommandPlan;
