//! Configuration-state packets for Minecraft 1.20.2–1.20.4 (protocols
//! 764–765). Packet IDs below are the 1.20.4 (765) table.

use talon_data::Registry;

use crate::codec::{PacketReader, PacketWriter};
use crate::error::{ProtocolError, ProtocolResult};
use crate::nbt::{
    decode_plain_text, decode_registry_codec, encode_plain_text, encode_registry_codec,
};

// Clientbound (server -> client).
pub const CUSTOM_PAYLOAD_PACKET_ID: i32 = 0x00;
pub const DISCONNECT_PACKET_ID: i32 = 0x01;
pub const FINISH_CONFIGURATION_PACKET_ID: i32 = 0x02;
pub const KEEP_ALIVE_PACKET_ID: i32 = 0x03;
pub const PING_PACKET_ID: i32 = 0x04;
pub const REGISTRY_DATA_PACKET_ID: i32 = 0x05;
pub const REMOVE_RESOURCE_PACK_PACKET_ID: i32 = 0x06;
pub const ADD_RESOURCE_PACK_PACKET_ID: i32 = 0x07;
pub const FEATURE_FLAGS_PACKET_ID: i32 = 0x08;
pub const TAGS_PACKET_ID: i32 = 0x09;

// Serverbound (client -> server).
pub const CLIENT_SETTINGS_PACKET_ID: i32 = 0x00;
pub const PLUGIN_MESSAGE_PACKET_ID: i32 = 0x01;
pub const SERVERBOUND_FINISH_CONFIGURATION_PACKET_ID: i32 = 0x02;
pub const SERVERBOUND_KEEP_ALIVE_PACKET_ID: i32 = 0x03;
pub const PONG_PACKET_ID: i32 = 0x04;
pub const RESOURCE_PACK_RECEIVE_PACKET_ID: i32 = 0x05;

/// Vanilla feature flag enabled for 1.20.4 configuration.
pub const VANILLA_FEATURE_FLAG: &str = "minecraft:vanilla";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSettings {
    pub locale: String,
    pub view_distance: i8,
    pub chat_flags: i32,
    pub chat_colors: bool,
    pub skin_parts: u8,
    pub main_hand: i32,
    pub enable_text_filtering: bool,
    pub enable_server_listing: bool,
}

impl ClientSettings {
    /// Decodes the client information payload. The layout is shared by the
    /// configuration and play states in 1.20.4.
    pub fn decode_payload(payload: &[u8]) -> ProtocolResult<Self> {
        let mut reader = PacketReader::new(payload);
        let locale = reader.read_string(16 * 4)?;
        let view_distance = reader.read_i8()?;
        let chat_flags = reader.read_varint()?;
        let chat_colors = reader.read_bool()?;
        let skin_parts = reader.read_u8()?;
        let main_hand = reader.read_varint()?;
        let enable_text_filtering = reader.read_bool()?;
        let enable_server_listing = reader.read_bool()?;
        reader.finish()?;
        Ok(Self {
            locale,
            view_distance,
            chat_flags,
            chat_colors,
            skin_parts,
            main_hand,
            enable_text_filtering,
            enable_server_listing,
        })
    }

    pub fn encode_payload(&self) -> Vec<u8> {
        let mut writer = PacketWriter::new();
        writer.write_string(&self.locale);
        writer.write_i8(self.view_distance);
        writer.write_varint(self.chat_flags);
        writer.write_bool(self.chat_colors);
        writer.write_u8(self.skin_parts);
        writer.write_varint(self.main_hand);
        writer.write_bool(self.enable_text_filtering);
        writer.write_bool(self.enable_server_listing);
        writer.into_vec()
    }
}

/// Encodes the `registry_data` payload for a pack's registry codec.
pub fn encode_registry_data(registries: &[Registry]) -> ProtocolResult<Vec<u8>> {
    encode_registry_codec(registries)
}

/// Decodes the `registry_data` payload (an anonymous NBT registry codec)
/// back into registries.
pub fn decode_registry_data(payload: &[u8]) -> ProtocolResult<Vec<Registry>> {
    decode_registry_codec(payload)
}

/// Encodes the empty `finish_configuration` packet payload.
pub fn encode_finish_configuration() -> Vec<u8> {
    Vec::new()
}

/// Encodes the `feature_flags` clientbound payload.
pub fn encode_feature_flags(features: &[&str]) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_varint(features.len() as i32);
    for feature in features {
        writer.write_string(feature);
    }
    writer.into_vec()
}

/// Encodes an empty configuration `tags` packet (no tag registries).
pub fn encode_empty_tags() -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_varint(0);
    writer.into_vec()
}

/// Encodes a configuration `keep_alive` payload.
pub fn encode_keep_alive(keep_alive_id: i64) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_i64(keep_alive_id);
    writer.into_vec()
}

/// Encodes a configuration `disconnect` payload. The reason is an anonymous
/// NBT chat component in this state.
pub fn encode_disconnect(reason: &str) -> ProtocolResult<Vec<u8>> {
    encode_plain_text(reason)
}

/// Decodes a configuration `disconnect` payload (an anonymous NBT chat
/// component such as `{"text": "..."}`).
pub fn decode_disconnect(payload: &[u8]) -> ProtocolResult<String> {
    decode_plain_text(payload)
}

pub fn decode_keep_alive(payload: &[u8]) -> ProtocolResult<i64> {
    let mut reader = PacketReader::new(payload);
    let id = reader.read_i64()?;
    reader.finish()?;
    Ok(id)
}

pub fn decode_pong(payload: &[u8]) -> ProtocolResult<i32> {
    let mut reader = PacketReader::new(payload);
    let id = reader.read_i32()?;
    reader.finish()?;
    Ok(id)
}

/// Decodes the `feature_flags` clientbound payload.
pub fn decode_feature_flags(payload: &[u8]) -> ProtocolResult<Vec<String>> {
    let mut reader = PacketReader::new(payload);
    let count = reader.read_varint()?;
    let mut features = Vec::new();
    for _ in 0..count {
        features.push(reader.read_string(256)?);
    }
    reader.finish()?;
    Ok(features)
}

/// Decodes the empty configuration `tags` packet (no tag registries).
pub fn decode_empty_tags(payload: &[u8]) -> ProtocolResult<()> {
    let mut reader = PacketReader::new(payload);
    let count = reader.read_varint()?;
    if count != 0 {
        return Err(ProtocolError::InvalidConfiguration(
            "tags must be empty".to_string(),
        ));
    }
    reader.finish()?;
    Ok(())
}

/// Decodes the `finish_configuration` packet payload (empty).
pub fn decode_finish_configuration(payload: &[u8]) -> ProtocolResult<()> {
    if !payload.is_empty() {
        return Err(ProtocolError::TrailingBytes(payload.len()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ProtocolError;

    #[test]
    fn registry_data_and_disconnect_roundtrip() {
        let registries = vec![talon_data::Registry {
            name: "minecraft:test".to_owned(),
            entries: vec![talon_data::RegistryEntry {
                name: "minecraft:entry".to_owned(),
                nbt: crate::nbt::encode_plain_text("bar").expect("nbt"),
            }],
        }];
        let payload = encode_registry_data(&registries).expect("encode");
        let decoded = decode_registry_data(&payload).expect("decode");
        assert_eq!(decoded, registries);
        let reason = "Talon";
        let payload = encode_disconnect(reason).expect("encode");
        assert_eq!(decode_disconnect(&payload).expect("decode"), reason);
    }

    #[test]
    fn feature_flags_and_empty_tags_match_1_20_4_wire_bytes() {
        assert_eq!(
            encode_feature_flags(&[VANILLA_FEATURE_FLAG]),
            vec![
                0x01, 0x11, b'm', b'i', b'n', b'e', b'c', b'r', b'a', b'f', b't', b':', b'v', b'a',
                b'n', b'i', b'l', b'l', b'a'
            ]
        );
        assert_eq!(encode_empty_tags(), vec![0x00]);
        assert!(encode_finish_configuration().is_empty());
    }

    #[test]
    fn client_settings_roundtrip_and_trailing_rejection() {
        let settings = ClientSettings {
            locale: "en_us".to_owned(),
            view_distance: 10,
            chat_flags: 0,
            chat_colors: true,
            skin_parts: 127,
            main_hand: 1,
            enable_text_filtering: false,
            enable_server_listing: true,
        };
        let payload = settings.encode_payload();
        assert_eq!(
            ClientSettings::decode_payload(&payload).expect("decode"),
            settings
        );
        assert!(matches!(
            ClientSettings::decode_payload(&[payload.as_slice(), &[0]].concat()),
            Err(ProtocolError::TrailingBytes(1))
        ));
    }

    #[test]
    fn keep_alive_and_pong_payloads_use_big_endian_integers() {
        assert_eq!(
            encode_keep_alive(0x0102_0304_0506_0708),
            vec![1, 2, 3, 4, 5, 6, 7, 8]
        );
        assert_eq!(
            decode_keep_alive(&[1, 2, 3, 4, 5, 6, 7, 8]).expect("keep alive"),
            0x0102_0304_0506_0708
        );
        let pong = 0x1122_3344i32.to_be_bytes();
        assert_eq!(decode_pong(&pong).expect("pong"), 0x1122_3344);
        assert!(decode_pong(&pong[..3]).is_err());
    }

    #[test]
    fn feature_flags_and_empty_tags_roundtrip_through_decode() {
        let encoded = encode_feature_flags(&[VANILLA_FEATURE_FLAG]);
        assert_eq!(
            decode_feature_flags(&encoded).expect("decode feature flags"),
            vec![VANILLA_FEATURE_FLAG.to_string()]
        );
        assert!(matches!(
            decode_feature_flags(&[encoded.as_slice(), &[0]].concat()),
            Err(ProtocolError::TrailingBytes(1))
        ));
        assert!(decode_empty_tags(&encode_empty_tags()).is_ok());
    }

    #[test]
    fn finish_configuration_decode_requires_empty_payload() {
        assert!(decode_finish_configuration(&encode_finish_configuration()).is_ok());
        assert!(matches!(
            decode_finish_configuration(&[0]),
            Err(ProtocolError::TrailingBytes(1))
        ));
    }

    #[test]
    fn disconnect_reason_is_anonymous_text_component_nbt() {
        let payload = encode_disconnect("Bye").expect("encode");
        assert_eq!(
            payload,
            vec![
                0x0a, 0x08, 0x00, 0x04, b't', b'e', b'x', b't', 0x00, 0x03, b'B', b'y', b'e', 0x00
            ]
        );
    }
}
