//! Embedded protocol packet ID tables.
//!
//! The JSON files under `data/protocol/packets/` were exported from
//! the pinned `minecraft-data` package or from raw protocol.json
//! files (see
//! `node/talon-proto-lab/scripts/export-protocol-tables.js`), for
//! the handshaking, status, login, configuration, and play states.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;
use talon_core::protocol::ProtocolVersion;

type PacketIdMap = HashMap<i32, String>;
type DirectionMap = HashMap<String, PacketIdMap>;
type StateMap = HashMap<String, DirectionMap>;

pub struct ProtocolTableEntry {
    pub protocol: u32,
    pub version: &'static str,
    pub data: &'static str,
}

pub const PROTOCOL_TABLE_ENTRIES: &[ProtocolTableEntry] = &[
    ProtocolTableEntry {
        protocol: 107,
        version: "1.9",
        data: include_str!("../../../data/protocol/packets/107.json"),
    },
    ProtocolTableEntry {
        protocol: 108,
        version: "1.9.1",
        data: include_str!("../../../data/protocol/packets/108.json"),
    },
    ProtocolTableEntry {
        protocol: 109,
        version: "1.9.2",
        data: include_str!("../../../data/protocol/packets/109.json"),
    },
    ProtocolTableEntry {
        protocol: 110,
        version: "1.9.4",
        data: include_str!("../../../data/protocol/packets/110.json"),
    },
    ProtocolTableEntry {
        protocol: 210,
        version: "1.10.2",
        data: include_str!("../../../data/protocol/packets/210.json"),
    },
    ProtocolTableEntry {
        protocol: 315,
        version: "1.11",
        data: include_str!("../../../data/protocol/packets/315.json"),
    },
    ProtocolTableEntry {
        protocol: 316,
        version: "1.11.2",
        data: include_str!("../../../data/protocol/packets/316.json"),
    },
    ProtocolTableEntry {
        protocol: 335,
        version: "1.12",
        data: include_str!("../../../data/protocol/packets/335.json"),
    },
    ProtocolTableEntry {
        protocol: 338,
        version: "1.12.1",
        data: include_str!("../../../data/protocol/packets/338.json"),
    },
    ProtocolTableEntry {
        protocol: 340,
        version: "1.12.2",
        data: include_str!("../../../data/protocol/packets/340.json"),
    },
    ProtocolTableEntry {
        protocol: 393,
        version: "1.13",
        data: include_str!("../../../data/protocol/packets/393.json"),
    },
    ProtocolTableEntry {
        protocol: 401,
        version: "1.13.1",
        data: include_str!("../../../data/protocol/packets/401.json"),
    },
    ProtocolTableEntry {
        protocol: 404,
        version: "1.13.2",
        data: include_str!("../../../data/protocol/packets/404.json"),
    },
    ProtocolTableEntry {
        protocol: 477,
        version: "1.14",
        data: include_str!("../../../data/protocol/packets/477.json"),
    },
    ProtocolTableEntry {
        protocol: 480,
        version: "1.14.1",
        data: include_str!("../../../data/protocol/packets/480.json"),
    },
    ProtocolTableEntry {
        protocol: 485,
        version: "1.14.2",
        data: include_str!("../../../data/protocol/packets/485.json"),
    },
    ProtocolTableEntry {
        protocol: 490,
        version: "1.14.3",
        data: include_str!("../../../data/protocol/packets/490.json"),
    },
    ProtocolTableEntry {
        protocol: 498,
        version: "1.14.4",
        data: include_str!("../../../data/protocol/packets/498.json"),
    },
    ProtocolTableEntry {
        protocol: 573,
        version: "1.15",
        data: include_str!("../../../data/protocol/packets/573.json"),
    },
    ProtocolTableEntry {
        protocol: 575,
        version: "1.15.1",
        data: include_str!("../../../data/protocol/packets/575.json"),
    },
    ProtocolTableEntry {
        protocol: 578,
        version: "1.15.2",
        data: include_str!("../../../data/protocol/packets/578.json"),
    },
    ProtocolTableEntry {
        protocol: 735,
        version: "1.16",
        data: include_str!("../../../data/protocol/packets/735.json"),
    },
    ProtocolTableEntry {
        protocol: 736,
        version: "1.16.1",
        data: include_str!("../../../data/protocol/packets/736.json"),
    },
    ProtocolTableEntry {
        protocol: 751,
        version: "1.16.2",
        data: include_str!("../../../data/protocol/packets/751.json"),
    },
    ProtocolTableEntry {
        protocol: 753,
        version: "1.16.3",
        data: include_str!("../../../data/protocol/packets/753.json"),
    },
    ProtocolTableEntry {
        protocol: 754,
        version: "1.16.5",
        data: include_str!("../../../data/protocol/packets/754.json"),
    },
    ProtocolTableEntry {
        protocol: 755,
        version: "1.17",
        data: include_str!("../../../data/protocol/packets/755.json"),
    },
    ProtocolTableEntry {
        protocol: 756,
        version: "1.17.1",
        data: include_str!("../../../data/protocol/packets/756.json"),
    },
    ProtocolTableEntry {
        protocol: 757,
        version: "1.18.1",
        data: include_str!("../../../data/protocol/packets/757.json"),
    },
    ProtocolTableEntry {
        protocol: 758,
        version: "1.18.2",
        data: include_str!("../../../data/protocol/packets/758.json"),
    },
    ProtocolTableEntry {
        protocol: 759,
        version: "1.19",
        data: include_str!("../../../data/protocol/packets/759.json"),
    },
    ProtocolTableEntry {
        protocol: 760,
        version: "1.19.2",
        data: include_str!("../../../data/protocol/packets/760.json"),
    },
    ProtocolTableEntry {
        protocol: 761,
        version: "1.19.3",
        data: include_str!("../../../data/protocol/packets/761.json"),
    },
    ProtocolTableEntry {
        protocol: 762,
        version: "1.19.4",
        data: include_str!("../../../data/protocol/packets/762.json"),
    },
    ProtocolTableEntry {
        protocol: 763,
        version: "1.20.1",
        data: include_str!("../../../data/protocol/packets/763.json"),
    },
    ProtocolTableEntry {
        protocol: 764,
        version: "1.20.2",
        data: include_str!("../../../data/protocol/packets/764.json"),
    },
    ProtocolTableEntry {
        protocol: 765,
        version: "1.20.4",
        data: include_str!("../../../data/protocol/packets/765.json"),
    },
    ProtocolTableEntry {
        protocol: 766,
        version: "1.20.6",
        data: include_str!("../../../data/protocol/packets/766.json"),
    },
    ProtocolTableEntry {
        protocol: 767,
        version: "1.21.1",
        data: include_str!("../../../data/protocol/packets/767.json"),
    },
    ProtocolTableEntry {
        protocol: 768,
        version: "1.21.3",
        data: include_str!("../../../data/protocol/packets/768.json"),
    },
    ProtocolTableEntry {
        protocol: 769,
        version: "1.21.4",
        data: include_str!("../../../data/protocol/packets/769.json"),
    },
    ProtocolTableEntry {
        protocol: 770,
        version: "1.21.5",
        data: include_str!("../../../data/protocol/packets/770.json"),
    },
    ProtocolTableEntry {
        protocol: 771,
        version: "1.21.6",
        data: include_str!("../../../data/protocol/packets/771.json"),
    },
    ProtocolTableEntry {
        protocol: 772,
        version: "1.21.8",
        data: include_str!("../../../data/protocol/packets/772.json"),
    },
    ProtocolTableEntry {
        protocol: 773,
        version: "1.21.10",
        data: include_str!("../../../data/protocol/packets/773.json"),
    },
    ProtocolTableEntry {
        protocol: 774,
        version: "1.21.11",
        data: include_str!("../../../data/protocol/packets/774.json"),
    },
    ProtocolTableEntry {
        protocol: 775,
        version: "26.1.2",
        data: include_str!("../../../data/protocol/packets/775.json"),
    },
    ProtocolTableEntry {
        protocol: 776,
        version: "26.2",
        data: include_str!("../../../data/protocol/packets/776.json"),
    },
    ProtocolTableEntry {
        protocol: 777,
        version: "26.3",
        data: include_str!("../../../data/protocol/packets/777.json"),
    },
    ProtocolTableEntry {
        protocol: 778,
        version: "26.4",
        data: include_str!("../../../data/protocol/packets/778.json"),
    },
    ProtocolTableEntry {
        protocol: 779,
        version: "26.4.1",
        data: include_str!("../../../data/protocol/packets/779.json"),
    },
];

#[derive(Debug, Deserialize)]
struct ProtocolTableFile {
    version: String,
    states: StateMap,
}

/// A parsed protocol packet table.
#[derive(Debug, Default)]
pub struct ProtocolTable {
    pub version: String,
    pub states: StateMap,
}

impl ProtocolTable {
    fn from_json(data: &str) -> Option<Self> {
        serde_json::from_str::<ProtocolTableFile>(data)
            .ok()
            .map(|file| Self {
                version: file.version,
                states: file.states,
            })
    }

    /// Looks up the packet name for a state/direction/id pair.
    pub fn lookup_packet_name(&self, state: &str, direction: &str, id: i32) -> Option<&str> {
        self.states
            .get(state)?
            .get(direction)?
            .get(&id)
            .map(|name| name.as_str())
    }
}

/// Looks up the packet name for a protocol version, state, direction,
/// and id.
pub fn lookup_packet_name_for_version(
    protocol: ProtocolVersion,
    state: &str,
    direction: &str,
    id: i32,
) -> Option<String> {
    lookup_packet_name(protocol.get(), state, direction, id)
}

/// Looks up the packet name for a protocol, state, direction, and id.
///
/// Returns `None` when the protocol has no table (for example the 26.x
/// releases that are not available offline) or when the id is unknown.
pub fn lookup_packet_name(protocol: u32, state: &str, direction: &str, id: i32) -> Option<String> {
    static TABLES: OnceLock<HashMap<u32, ProtocolTable>> = OnceLock::new();
    let tables = TABLES.get_or_init(|| {
        let tables: HashMap<u32, ProtocolTable> = PROTOCOL_TABLE_ENTRIES
            .iter()
            .filter_map(|entry| {
                ProtocolTable::from_json(entry.data).map(|table| (entry.protocol, table))
            })
            .collect();
        tables
    });
    tables
        .get(&protocol)
        .and_then(|table| table.lookup_packet_name(state, direction, id))
        .map(|name| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_up_packet_names_for_1_9() {
        assert_eq!(
            lookup_packet_name(107, "status", "toClient", 0),
            Some("server_info".to_string())
        );
        assert_eq!(
            lookup_packet_name(107, "status", "toClient", 1),
            Some("ping".to_string())
        );
        assert_eq!(
            lookup_packet_name(107, "login", "toClient", 2),
            Some("success".to_string())
        );
    }

    #[test]
    fn looks_up_configuration_packet_names_for_765() {
        assert_eq!(
            lookup_packet_name(765, "configuration", "toClient", 0),
            Some("custom_payload".to_string())
        );
        assert_eq!(
            lookup_packet_name(765, "configuration", "toServer", 0),
            Some("settings".to_string())
        );
    }

    #[test]
    fn looks_up_packet_names_for_a_protocol_version() {
        let protocol = ProtocolVersion::new(765).expect("valid");
        assert_eq!(
            lookup_packet_name_for_version(protocol, "configuration", "toClient", 0),
            Some("custom_payload".to_string())
        );
        assert_eq!(
            lookup_packet_name_for_version(protocol, "status", "toClient", 1),
            Some("ping".to_string())
        );
    }

    #[test]
    fn every_known_protocol_has_a_status_packet_at_id_zero() {
        for entry in PROTOCOL_TABLE_ENTRIES {
            assert!(
                lookup_packet_name(entry.protocol, "status", "toClient", 0).is_some(),
                "protocol {} is missing its status packet id 0 table",
                entry.protocol
            );
        }
    }

    #[test]
    fn unknown_protocol_returns_none() {
        assert_eq!(lookup_packet_name(9999, "status", "toClient", 0), None);
    }

    #[test]
    fn unknown_packet_id_returns_none() {
        assert_eq!(lookup_packet_name(107, "status", "toClient", 99), None);
    }

    #[test]
    fn every_entry_parses() {
        for entry in PROTOCOL_TABLE_ENTRIES {
            assert!(
                ProtocolTable::from_json(entry.data).is_some(),
                "failed to parse {}",
                entry.data
            );
        }
    }
}
