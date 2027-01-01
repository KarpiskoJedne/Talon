use thiserror::Error;

pub type ProtocolResult<T> = Result<T, ProtocolError>;

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("unexpected end of packet")]
    UnexpectedEof,
    #[error("packet {0} is too large")]
    PacketTooLarge(usize),
    #[error("VarInt is longer than five bytes")]
    VarIntTooBig,
    #[error("negative or oversized length: {0}")]
    InvalidLength(i64),
    #[error("string is too long: {length} bytes exceeds {maximum}")]
    StringTooLong { length: usize, maximum: usize },
    #[error("invalid UTF-8 string: {0}")]
    InvalidUtf8(String),
    #[error("invalid boolean byte: {0}")]
    InvalidBoolean(u8),
    #[error("invalid packet id: {0}")]
    InvalidPacketId(i32),
    #[error("malformed handshake: {0}")]
    InvalidHandshake(String),
    #[error("invalid next protocol state: {0}")]
    InvalidNextState(i32),
    #[error("invalid player name: {0}")]
    InvalidPlayerName(String),
    #[error("invalid uuid string: {0}")]
    InvalidUuidString(String),
    #[error("invalid login success format for protocol {0}")]
    InvalidLoginSuccessFormat(u32),
    #[error("unsupported protocol: {0}")]
    UnsupportedProtocol(u32),
    #[error("compression error: {0}")]
    Compression(String),
    #[error("declared uncompressed length {declared} does not match {actual}")]
    CompressionLengthMismatch { declared: usize, actual: usize },
    #[error("compression was used but no threshold is active")]
    UnexpectedCompression,
    #[error("invalid JSON: {0}")]
    Json(String),
    #[error("trailing bytes after packet: {0}")]
    TrailingBytes(usize),
    #[error("invalid NBT: {0}")]
    InvalidNbt(String),
    #[error("invalid configuration packet: {0}")]
    InvalidConfiguration(String),
    #[error("invalid chunk data: {0}")]
    InvalidChunk(String),
}
