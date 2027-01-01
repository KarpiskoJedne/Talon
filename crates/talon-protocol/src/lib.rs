//! Minecraft Java Edition protocol primitives and version boundaries.
//!
//! The crate owns framing, primitive data types, handshake/status/login
//! packets shared by every supported protocol, and capability lookup for
//! version adapters. It never guesses a protocol number and rejects malformed
//! input before it reaches game code.

#![forbid(unsafe_code)]

pub mod chunk;
pub mod codec;
pub mod configuration;
pub mod error;
pub mod framing;
pub mod handshake;
pub mod login;
pub mod nbt;
pub mod play;
pub mod protocol_tables;
pub mod status;
pub mod varint;
pub mod version;

pub use error::{ProtocolError, ProtocolResult};
