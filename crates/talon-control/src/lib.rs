//! Talon local control protocol v1.
//!
//! The Ruby control-plane sidecar connects to the Rust runtime over a
//! Unix-domain stream socket and exchanges newline-delimited JSON messages.
//! Requests are handled sequentially per connection; module state lives in the
//! game runtime, so a sidecar disconnect never rolls state back.

#![forbid(unsafe_code)]

pub mod protocol;
pub mod server;

pub use protocol::{
    ApplyResult, ClientMessage, ControlEvent, ErrorMessage, HelloAck, ServerMessage, SubscribeAck,
    PROTOCOL_VERSION,
};
pub use server::{serve, EventSender, SharedGame};
