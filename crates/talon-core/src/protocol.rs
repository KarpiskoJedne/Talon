use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// First Minecraft Java Edition protocol supported by Talon (1.9).
pub const MIN_SUPPORTED_PROTOCOL: u32 = 107;

/// Numeric Minecraft Java Edition protocol version.
///
/// Talon never guesses a protocol number. Values are validated against data
/// packs and version catalogs before a connection is accepted into a versioned
/// pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ProtocolVersion(u32);

impl ProtocolVersion {
    pub const fn new(value: u32) -> Result<Self, InvalidProtocolVersion> {
        if value == 0 {
            Err(InvalidProtocolVersion(value))
        } else {
            Ok(Self(value))
        }
    }

    /// Creates a protocol number without validating it against supported eras.
    /// Kept for callers that have already validated the value.
    pub const fn from_u32_unchecked(value: u32) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u32 {
        self.0
    }

    pub const fn is_supported(self) -> bool {
        self.0 >= MIN_SUPPORTED_PROTOCOL
    }
}

impl fmt::Display for ProtocolVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl FromStr for ProtocolVersion {
    type Err = InvalidProtocolVersion;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let parsed = value
            .parse::<u32>()
            .map_err(|_| InvalidProtocolVersion(0))?;
        Self::new(parsed)
    }
}

impl TryFrom<u32> for ProtocolVersion {
    type Error = InvalidProtocolVersion;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid Minecraft protocol version: {0}")]
pub struct InvalidProtocolVersion(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolRange {
    pub min: u32,
    pub max: u32,
}

impl ProtocolRange {
    pub const fn new(min: u32, max: u32) -> Self {
        Self { min, max }
    }

    pub const fn all_supported() -> Self {
        Self {
            min: MIN_SUPPORTED_PROTOCOL,
            max: u32::MAX,
        }
    }

    pub const fn exact(protocol: u32) -> Self {
        Self {
            min: protocol,
            max: protocol,
        }
    }

    pub const fn contains(self, protocol: ProtocolVersion) -> bool {
        protocol.get() >= self.min && protocol.get() <= self.max
    }
}

impl Default for ProtocolRange {
    fn default() -> Self {
        Self::all_supported()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_validation_rejects_zero() {
        assert!(ProtocolVersion::new(0).is_err());
        assert_eq!(ProtocolVersion::new(107).expect("valid").get(), 107);
    }

    #[test]
    fn protocol_parses_and_formats() {
        let protocol: ProtocolVersion = "765".parse().expect("valid protocol");
        assert_eq!(protocol.to_string(), "765");
        assert!(protocol.is_supported());
        assert!("abc".parse::<ProtocolVersion>().is_err());
    }

    #[test]
    fn range_checks_inclusive_bounds() {
        let range = ProtocolRange::new(107, 765);
        assert!(range.contains(ProtocolVersion::new(107).expect("valid")));
        assert!(range.contains(ProtocolVersion::new(765).expect("valid")));
        assert!(!range.contains(ProtocolVersion::new(766).expect("valid")));
    }
}
