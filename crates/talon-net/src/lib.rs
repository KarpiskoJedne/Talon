//! TCP session handling for Talon.
//!
//! The crate implements bounded Minecraft framing, the handshake, status and
//! login states, and offline-mode login success for every protocol from 1.9
//! onward. World configuration/play state handling lives in later engine
//! layers and is intentionally not faked here.

#![forbid(unsafe_code)]

pub mod config;
pub mod error;
pub mod server;
pub mod session;

pub use config::ServerConfig;
pub use error::{NetError, NetResult};
pub use server::serve;
