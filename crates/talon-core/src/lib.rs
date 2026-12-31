//! Shared primitives for the Talon Minecraft engine.
//!
//! This crate deliberately has no knowledge of networking, storage, or game
//! simulation. It defines the identifiers, module contracts, protocol-number
//! boundaries, and configuration types shared by the other Talon packages.

#![forbid(unsafe_code)]

pub mod control;
pub mod module;
pub mod protocol;
