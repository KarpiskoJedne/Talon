use std::io;

use talon_protocol::ProtocolError;

pub type NetResult<T> = Result<T, NetError>;

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("client read timed out")]
    Timeout,
    #[error("unexpected packet id {actual:#x} in {state} state (expected {expected:#x})")]
    UnexpectedPacketId {
        state: &'static str,
        actual: i32,
        expected: i32,
    },
    #[error("login is not supported for protocol {0}")]
    UnsupportedProtocol(u32),
    #[error("online-mode authentication is not available in this build")]
    OnlineModeUnavailable,
}
