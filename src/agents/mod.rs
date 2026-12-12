//! Public universal-agent seams. `agent.rs` remains the product-facing domain
//! module; these submodules provide stable ownership boundaries for adapters,
//! capability reporting and supervision without duplicating implementations.

pub mod acp;
pub mod capabilities;
pub mod codex;
pub mod manifests;
pub mod registry;
pub mod supervisor;

pub use crate::agent::{
    AgentDescriptor, AgentInstance, AgentProvider, AgentRegistry, SessionIdentity,
};
