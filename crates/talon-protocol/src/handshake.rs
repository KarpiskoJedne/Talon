use talon_core::protocol::ProtocolVersion;

use crate::codec::{PacketReader, PacketWriter};
use crate::error::{ProtocolError, ProtocolResult};

pub const HANDSHAKE_PACKET_ID: i32 = 0x00;
const MAX_SERVER_ADDRESS_BYTES: usize = 255 * 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextState {
    Status,
    Login,
}

impl NextState {
    pub fn from_i32(value: i32) -> ProtocolResult<Self> {
        match value {
            1 => Ok(Self::Status),
            2 => Ok(Self::Login),
            other => Err(ProtocolError::InvalidNextState(other)),
        }
    }

    pub const fn as_i32(self) -> i32 {
        match self {
            Self::Status => 1,
            Self::Login => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handshake {
    pub protocol: ProtocolVersion,
    pub server_address: String,
    pub server_port: u16,
    pub next_state: NextState,
}

impl Handshake {
    /// Decodes the handshake payload after packet ID `0x00`.
    pub fn decode_payload(payload: &[u8]) -> ProtocolResult<Self> {
        let mut reader = PacketReader::new(payload);
        let protocol_value = reader.read_varint()?;
        if protocol_value <= 0 {
            return Err(ProtocolError::InvalidHandshake(format!(
                "invalid protocol number {protocol_value}"
            )));
        }
        let protocol = ProtocolVersion::new(protocol_value as u32)
            .map_err(|err| ProtocolError::InvalidHandshake(err.to_string()))?;
        let server_address = reader.read_string(MAX_SERVER_ADDRESS_BYTES)?;
        if server_address.is_empty() {
            return Err(ProtocolError::InvalidHandshake(
                "server address is empty".to_owned(),
            ));
        }
        let server_port = reader.read_u16()?;
        let next_state = NextState::from_i32(reader.read_varint()?)?;
        reader.finish()?;

        Ok(Self {
            protocol,
            server_address,
            server_port,
            next_state,
        })
    }

    /// Encodes the handshake payload without the packet ID.
    pub fn encode_payload(&self) -> Vec<u8> {
        let mut writer = PacketWriter::new();
        writer.write_varint(self.protocol.get() as i32);
        writer.write_string(&self.server_address);
        writer.write_u16(self.server_port);
        writer.write_varint(self.next_state.as_i32());
        writer.into_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_handshake() {
        let handshake = Handshake {
            protocol: ProtocolVersion::new(765).expect("valid"),
            server_address: "127.0.0.1".to_owned(),
            server_port: 25565,
            next_state: NextState::Login,
        };
        let payload = handshake.encode_payload();
        assert_eq!(
            Handshake::decode_payload(&payload).expect("decode"),
            handshake
        );
    }

    #[test]
    fn accepts_legacy_protocols_but_not_zero() {
        let mut writer = PacketWriter::new();
        writer.write_varint(107);
        writer.write_string("localhost");
        writer.write_u16(25565);
        writer.write_varint(1);
        let decoded = Handshake::decode_payload(writer.as_slice()).expect("decode");
        assert_eq!(decoded.protocol.get(), 107);
        assert_eq!(decoded.next_state, NextState::Status);

        let mut writer = PacketWriter::new();
        writer.write_varint(0);
        writer.write_string("localhost");
        writer.write_u16(25565);
        writer.write_varint(1);
        assert!(matches!(
            Handshake::decode_payload(writer.as_slice()),
            Err(ProtocolError::InvalidHandshake(_))
        ));
    }

    #[test]
    fn rejects_unknown_next_state_and_trailing_bytes() {
        let mut writer = PacketWriter::new();
        writer.write_varint(765);
        writer.write_string("localhost");
        writer.write_u16(25565);
        writer.write_varint(3);
        assert!(matches!(
            Handshake::decode_payload(writer.as_slice()),
            Err(ProtocolError::InvalidNextState(3))
        ));

        let mut writer = PacketWriter::new();
        writer.write_varint(765);
        writer.write_string("localhost");
        writer.write_u16(25565);
        writer.write_varint(1);
        writer.write_u8(0);
        assert!(matches!(
            Handshake::decode_payload(writer.as_slice()),
            Err(ProtocolError::TrailingBytes(1))
        ));
    }
}
