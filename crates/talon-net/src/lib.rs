//! TCP session handling for Talon.
//!
//! The crate implements bounded Minecraft framing, the handshake, status and
//! login states, and offline-mode login success for every protocol from 1.9
//! onward. Sessions configured with [`JoinData`] continue through the 1.20.4
//! configuration state into a minimal play join; other protocols are rejected
//! explicitly until their versioned packet layer exists.

#![forbid(unsafe_code)]

pub mod config;
pub mod error;
pub mod server;
pub mod session;

pub use config::{JoinData, ServerConfig};
pub use error::{NetError, NetResult};
pub use server::serve;
