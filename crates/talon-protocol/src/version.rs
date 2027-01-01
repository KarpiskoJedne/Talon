use talon_core::protocol::{ProtocolVersion, MIN_SUPPORTED_PROTOCOL};

/// Coarse protocol eras used to choose version adapters. Exact packet tables
/// still come from compiled data packs; these variants only gate the major
/// state-machine and format changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtocolEra {
    /// 1.9–1.12.2: pre-flattening numeric block/item IDs.
    Legacy,
    /// 1.13–1.15.2: flattened block states and registries.
    Flattened,
    /// 1.16–1.18.2: dimension codecs and expanded world height.
    Nether,
    /// 1.19–1.20.1: chat signing and registry updates.
    ChatSigning,
    /// 1.20.2–1.20.4: configuration state before play.
    Configuration,
    /// 1.20.5+: data components and newer formats.
    Components,
}

impl ProtocolEra {
    pub const fn for_protocol(protocol: ProtocolVersion) -> Self {
        let value = protocol.get();
        if value <= 340 {
            Self::Legacy
        } else if value <= 578 {
            Self::Flattened
        } else if value <= 758 {
            Self::Nether
        } else if value <= 763 {
            Self::ChatSigning
        } else if value <= 765 {
            Self::Configuration
        } else {
            Self::Components
        }
    }
}

/// Per-connection capability flags derived once from the protocol number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProtocolCapabilities {
    pub binary_login_uuid: bool,
    pub login_success_properties: bool,
    pub configuration_state: bool,
    pub data_components: bool,
}

impl ProtocolCapabilities {
    pub const fn for_protocol(protocol: ProtocolVersion) -> Self {
        let value = protocol.get();
        Self {
            binary_login_uuid: value >= 735,
            login_success_properties: value >= 759,
            configuration_state: value >= 764,
            data_components: value >= 766,
        }
    }
}

pub const fn is_supported(protocol: ProtocolVersion) -> bool {
    protocol.get() >= MIN_SUPPORTED_PROTOCOL
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protocol(value: u32) -> ProtocolVersion {
        ProtocolVersion::new(value).expect("valid")
    }

    #[test]
    fn classifies_eras() {
        assert_eq!(
            ProtocolEra::for_protocol(protocol(107)),
            ProtocolEra::Legacy
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(340)),
            ProtocolEra::Legacy
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(341)),
            ProtocolEra::Flattened
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(578)),
            ProtocolEra::Flattened
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(579)),
            ProtocolEra::Nether
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(757)),
            ProtocolEra::Nether
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(758)),
            ProtocolEra::Nether
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(759)),
            ProtocolEra::ChatSigning
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(763)),
            ProtocolEra::ChatSigning
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(764)),
            ProtocolEra::Configuration
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(765)),
            ProtocolEra::Configuration
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(766)),
            ProtocolEra::Components
        );
        assert_eq!(
            ProtocolEra::for_protocol(protocol(779)),
            ProtocolEra::Components
        );
    }

    #[test]
    fn classifies_curated_release_boundaries() {
        // Protocol numbers taken from data/protocol/historical_releases.json.
        let cases: &[(u32, ProtocolEra)] = &[
            (107, ProtocolEra::Legacy),
            (210, ProtocolEra::Legacy),
            (315, ProtocolEra::Legacy),
            (340, ProtocolEra::Legacy),
            (341, ProtocolEra::Flattened),
            (578, ProtocolEra::Flattened),
            (579, ProtocolEra::Nether),
            (758, ProtocolEra::Nether),
            (759, ProtocolEra::ChatSigning),
            (763, ProtocolEra::ChatSigning),
            (764, ProtocolEra::Configuration),
            (765, ProtocolEra::Configuration),
            (766, ProtocolEra::Components),
            (779, ProtocolEra::Components),
        ];
        for (value, expected) in cases {
            assert_eq!(
                ProtocolEra::for_protocol(protocol(*value)),
                *expected,
                "unexpected era for protocol {value}"
            );
        }
    }

    #[test]
    fn derives_capabilities() {
        let legacy = ProtocolCapabilities::for_protocol(protocol(340));
        assert!(!legacy.binary_login_uuid);
        assert!(!legacy.login_success_properties);
        assert!(!legacy.configuration_state);
        assert!(!legacy.data_components);

        let modern = ProtocolCapabilities::for_protocol(protocol(779));
        assert!(modern.binary_login_uuid);
        assert!(modern.login_success_properties);
        assert!(modern.configuration_state);
        assert!(modern.data_components);
    }

    #[test]
    fn minimum_supported_is_one_nine() {
        assert!(is_supported(protocol(107)));
        assert!(!is_supported(protocol(106)));
    }
}
