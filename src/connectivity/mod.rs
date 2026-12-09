//! Host-local connectivity lifecycle. Providers expose typed, shell-free
//! operations; the manager owns persistence, locking and lifecycle state.

pub mod config;
pub mod diagnostics;
pub mod manager;
pub mod providers;
pub mod supervisor;

pub use config::{
    ConnectionConfig, ManagedResource, ProcessOwnership, VerificationState, PROVIDERS,
};
pub use manager::{CommandPlan, ConnectionManager, ProviderStatus};
