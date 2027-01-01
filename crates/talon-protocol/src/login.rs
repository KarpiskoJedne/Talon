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

/// Decoded login success payload. The UUID is normalized to raw bytes
/// regardless of the protocol that encoded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginSuccess {
    pub uuid: [u8; 16],
    pub username: String,
    pub property_count: i32,
}

/// Parses a login success payload. Protocols before 735 encode the
/// UUID as a string; from 735 it is raw uuid bytes; protocols from
/// 759 also carry a property count varint.
pub fn decode_login_success(
    protocol: ProtocolVersion,
    payload: &[u8],
) -> ProtocolResult<LoginSuccess> {
    let mut reader = PacketReader::new(payload);
    let (uuid, username) = if protocol.get() < 735 {
        let uuid_string = reader.read_string(36)?;
        let username = reader.read_string(MAX_PLAYER_NAME_CHARS * 4)?;
        (uuid_string_to_bytes(&uuid_string)?, username)
    } else {
        let uuid = reader.read_uuid()?;
        let username = reader.read_string(MAX_PLAYER_NAME_CHARS * 4)?;
        (uuid, username)
    };
    let property_count = if protocol.get() >= 759 {
        reader.read_varint()?
    } else {
        0
    };
    reader.finish()?;
    Ok(LoginSuccess {
        uuid,
        username,
        property_count,
    })
}

fn uuid_string_to_bytes(value: &str) -> ProtocolResult<[u8; 16]> {
    let cleaned: String = value
        .chars()
        .filter(|character| *character != '-')
        .collect();
    if cleaned.len() != 32
        || !cleaned
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Err(ProtocolError::InvalidUuidString(value.to_string()));
    }
    let mut bytes = [0u8; 16];
    for (index, character) in cleaned.chars().enumerate() {
        let digit = character.to_digit(16).expect("hex digit checked above");
        if index % 2 == 0 {
            bytes[index / 2] = (digit << 4) as u8;
        } else {
            bytes[index / 2] |= digit as u8;
        }
    }
    Ok(bytes)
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
    fn decode_login_success_handles_uuid_string_and_binary() {
        let uuid = offline_uuid("Steve");
        for (protocol_value, expected_properties) in [(578, 0), (751, 0), (759, 0)] {
            let payload = encode_login_success(protocol(protocol_value), &uuid, "Steve");
            let success = decode_login_success(protocol(protocol_value), &payload)
                .expect("decode login success");
            assert_eq!(success.uuid, uuid);
            assert_eq!(success.username, "Steve");
            assert_eq!(success.property_count, expected_properties);
        }
    }

    #[test]
    fn decode_login_success_rejects_invalid_uuid_string() {
        let mut writer = PacketWriter::new();
        writer.write_string("not-a-uuid");
        writer.write_string("Steve");
        let payload = writer.as_slice().to_vec();
        assert!(decode_login_success(protocol(578), &payload).is_err());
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
