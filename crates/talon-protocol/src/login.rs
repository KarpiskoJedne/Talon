use md5::{Digest, Md5};
use talon_core::protocol::ProtocolVersion;

use crate::codec::{PacketReader, PacketWriter};
use crate::error::{ProtocolError, ProtocolResult};

pub const LOGIN_START_PACKET_ID: i32 = 0x00;
pub const LOGIN_DISCONNECT_PACKET_ID: i32 = 0x00;
pub const LOGIN_SUCCESS_PACKET_ID: i32 = 0x02;
pub const SET_COMPRESSION_PACKET_ID: i32 = 0x03;
/// Sent by 1.20.2+ clients after login success, before configuration state.
pub const LOGIN_ACKNOWLEDGED_PACKET_ID: i32 = 0x03;

const MAX_PLAYER_NAME_CHARS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStart {
    pub name: String,
}

impl LoginStart {
    /// Parses the username from a Login Start payload. Later protocol fields
    /// (UUID, signature data) are intentionally ignored here.
    pub fn decode_payload(payload: &[u8]) -> ProtocolResult<Self> {
        let mut reader = PacketReader::new(payload);
        let name = reader.read_string(MAX_PLAYER_NAME_CHARS * 4)?;
        let length = name.chars().count();
        if length == 0 || length > MAX_PLAYER_NAME_CHARS {
            return Err(ProtocolError::InvalidPlayerName(format!(
                "name must contain 1..={MAX_PLAYER_NAME_CHARS} characters"
            )));
        }
        if !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            return Err(ProtocolError::InvalidPlayerName(format!(
                "name contains unsupported characters: {name}"
            )));
        }
        Ok(Self { name })
    }
}

/// Validates the 1.20.2+ login acknowledged packet, which has an empty
/// payload.
pub fn decode_login_acknowledged(payload: &[u8]) -> ProtocolResult<()> {
    PacketReader::new(payload).finish()
}

/// Encodes a login success payload. Packet ID is `0x02`.
pub fn encode_login_success(protocol: ProtocolVersion, uuid: &[u8; 16], username: &str) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    if protocol.get() < 735 {
        writer.write_string(&format_uuid(uuid));
        writer.write_string(username);
    } else {
        writer.write_uuid(uuid);
        writer.write_string(username);
        if protocol.get() >= 759 {
            // Property count (1.19+).
            writer.write_varint(0);
        }
    }
    writer.into_vec()
}

/// Encodes a set-compression payload. Packet ID is `0x03`.
pub fn encode_set_compression(threshold: i32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_varint(threshold);
    writer.into_vec()
}

/// Encodes a login disconnect payload. Packet ID is `0x00`.
pub fn encode_login_disconnect(reason_json: &str) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_string(reason_json);
    writer.into_vec()
}

/// Deterministic offline-mode UUID, matching the vanilla UUIDv3 derivation.
pub fn offline_uuid(username: &str) -> [u8; 16] {
    let mut hasher = Md5::new();
    hasher.update(format!("OfflinePlayer:{username}").as_bytes());
    let mut uuid = [0u8; 16];
    uuid.copy_from_slice(&hasher.finalize());
    uuid[6] = (uuid[6] & 0x0F) | 0x30;
    uuid[8] = (uuid[8] & 0x3F) | 0x80;
    uuid
}

pub fn format_uuid(uuid: &[u8; 16]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        uuid[0], uuid[1], uuid[2], uuid[3], uuid[4], uuid[5], uuid[6], uuid[7], uuid[8],
        uuid[9], uuid[10], uuid[11], uuid[12], uuid[13], uuid[14], uuid[15]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::PacketReader;

    fn protocol(value: u32) -> ProtocolVersion {
        ProtocolVersion::new(value).expect("valid protocol")
    }

    #[test]
    fn parses_valid_login_start_and_ignores_trailing_fields() {
        let mut writer = PacketWriter::new();
        writer.write_string("Steve");
        writer.write_bytes(&[1, 2, 3, 4]);
        let start = LoginStart::decode_payload(writer.as_slice()).expect("parse");
        assert_eq!(start.name, "Steve");
    }

    #[test]
    fn rejects_invalid_names() {
        for name in ["", "this_name_is_too_long", "bad-name", "żółw"] {
            let mut writer = PacketWriter::new();
            writer.write_string(name);
            assert!(
                LoginStart::decode_payload(writer.as_slice()).is_err(),
                "name should be rejected: {name}"
            );
        }
    }

    #[test]
    fn login_success_format_changes_at_protocol_boundaries() {
        let uuid = offline_uuid("Steve");
        let pre_116 = encode_login_success(protocol(578), &uuid, "Steve");
        let mut reader = PacketReader::new(&pre_116);
        assert_eq!(
            reader.read_string(64).expect("uuid string"),
            format_uuid(&uuid)
        );
        assert_eq!(reader.read_string(64).expect("username"), "Steve");
        reader.finish().expect("no trailing");

        let v1_16 = encode_login_success(protocol(751), &uuid, "Steve");
        let mut reader = PacketReader::new(&v1_16);
        assert_eq!(reader.read_uuid().expect("uuid bytes"), uuid);
        assert_eq!(reader.read_string(64).expect("username"), "Steve");
        reader.finish().expect("no properties before 1.19");

        let v1_19 = encode_login_success(protocol(759), &uuid, "Steve");
        let mut reader = PacketReader::new(&v1_19);
        assert_eq!(reader.read_uuid().expect("uuid bytes"), uuid);
        assert_eq!(reader.read_string(64).expect("username"), "Steve");
        assert_eq!(reader.read_varint().expect("properties"), 0);
        reader.finish().expect("no trailing");
    }

    #[test]
    fn offline_uuid_is_deterministic_uuid_v3() {
        let uuid = offline_uuid("Steve");
        assert_eq!(uuid, offline_uuid("Steve"));
        assert_eq!(uuid[6] >> 4, 3);
        assert_eq!(uuid[8] >> 6, 2);
        assert_ne!(uuid, offline_uuid("Alex"));
        assert_eq!(format_uuid(&uuid), "5627dd98-e6be-3c21-b8a8-e92344183641");
    }

    #[test]
    fn logout_and_compression_payloads() {
        let payload = encode_set_compression(256);
        assert_eq!(
            PacketReader::new(&payload).read_varint().expect("varint"),
            256
        );
        let reason = encode_login_disconnect("{\"text\":\"bye\"}");
        let mut reader = PacketReader::new(&reason);
        assert_eq!(
            reader.read_string(64).expect("reason"),
            "{\"text\":\"bye\"}"
        );
    }
}
