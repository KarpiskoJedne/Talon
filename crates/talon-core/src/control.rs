//! Compatibility constants shared between packages and sidecars.

/// Format version emitted and consumed by `.talon` data packs.
pub const TALON_DATA_FORMAT_VERSION: u16 = 2;

/// Version of the newline-delimited JSON control protocol used by the Ruby
/// sidecar and the Rust control server.
pub const CONTROL_PROTOCOL_VERSION: u32 = 1;
