//! TCP session handling for Talon.
//!
//! The crate implements bounded Minecraft framing, the handshake, status and
//! login states, and offline-mode login success for every protocol from 1.9
//! onward. Sessions configured with [`JoinData`] continue through the 1.20.4
//! configuration state into a play join, including an optional initial chunk
//! batch from a [`ChunkSource`]; other protocols are rejected explicitly until
//! their versioned packet layer exists.

#![forbid(unsafe_code)]

pub mod config;
pub mod error;
pub mod players;
pub mod server;
pub mod session;

pub use config::{ChunkSource, JoinData, ServerConfig};
pub use error::{NetError, NetResult};
pub use server::serve;
