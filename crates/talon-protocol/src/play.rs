//! Play-state packets for Minecraft 1.20.4 (protocol 765).
//!
//! Only the packets needed for the Talon join sequence and basic movement
//! handling are implemented here. Packet IDs come from the 1.20.4 protocol
//! table; unsupported states must be rejected explicitly instead of guessed.

use crate::codec::{PacketReader, PacketWriter};
use crate::configuration::ClientSettings;
use crate::error::{ProtocolError, ProtocolResult};
use crate::nbt::encode_plain_text;

// Clientbound (server -> client).
pub const SPAWN_ENTITY_PACKET_ID: i32 = 0x01;
pub const BLOCK_CHANGE_PACKET_ID: i32 = 0x09;
pub const DIFFICULTY_PACKET_ID: i32 = 0x0b;
pub const CHUNK_BATCH_FINISHED_PACKET_ID: i32 = 0x0c;
pub const CHUNK_BATCH_START_PACKET_ID: i32 = 0x0d;
pub const KICK_DISCONNECT_PACKET_ID: i32 = 0x1b;
pub const ENTITY_STATUS_PACKET_ID: i32 = 0x1d;
pub const UNLOAD_CHUNK_PACKET_ID: i32 = 0x1f;
pub const GAME_STATE_CHANGE_PACKET_ID: i32 = 0x20;
pub const KEEP_ALIVE_PACKET_ID: i32 = 0x24;
pub const MAP_CHUNK_PACKET_ID: i32 = 0x25;
pub const UPDATE_LIGHT_PACKET_ID: i32 = 0x28;
pub const LOGIN_PACKET_ID: i32 = 0x29;
pub const ABILITIES_PACKET_ID: i32 = 0x36;
pub const PLAYER_INFO_PACKET_ID: i32 = 0x3c;
pub const POSITION_PACKET_ID: i32 = 0x3e;
pub const SERVER_DATA_PACKET_ID: i32 = 0x49;
pub const HELD_ITEM_SLOT_PACKET_ID: i32 = 0x51;
pub const UPDATE_VIEW_POSITION_PACKET_ID: i32 = 0x52;
pub const UPDATE_VIEW_DISTANCE_PACKET_ID: i32 = 0x53;
pub const SPAWN_POSITION_PACKET_ID: i32 = 0x54;
pub const EXPERIENCE_PACKET_ID: i32 = 0x5a;
pub const UPDATE_HEALTH_PACKET_ID: i32 = 0x5b;
pub const SIMULATION_DISTANCE_PACKET_ID: i32 = 0x60;
pub const UPDATE_TIME_PACKET_ID: i32 = 0x62;
pub const START_CONFIGURATION_PACKET_ID: i32 = 0x67;
pub const SYSTEM_CHAT_PACKET_ID: i32 = 0x69;
pub const ENTITY_TELEPORT_PACKET_ID: i32 = 0x6d;

// Serverbound (client -> server).
pub const TELEPORT_CONFIRM_PACKET_ID: i32 = 0x00;
pub const CHAT_COMMAND_PACKET_ID: i32 = 0x04;
pub const CHAT_MESSAGE_PACKET_ID: i32 = 0x05;
pub const CHUNK_BATCH_RECEIVED_PACKET_ID: i32 = 0x07;
pub const CLIENT_COMMAND_PACKET_ID: i32 = 0x08;
pub const PLAY_CLIENT_SETTINGS_PACKET_ID: i32 = 0x09;
pub const CONFIGURATION_ACKNOWLEDGED_PACKET_ID: i32 = 0x0b;
pub const PLAY_KEEP_ALIVE_PACKET_ID: i32 = 0x15;
pub const POSITION_LOOK_PACKET_ID: i32 = 0x18;
pub const PLAYER_POSITION_PACKET_ID: i32 = 0x17;
pub const LOOK_PACKET_ID: i32 = 0x19;
pub const FLYING_PACKET_ID: i32 = 0x1a;
pub const PLAY_PONG_PACKET_ID: i32 = 0x24;
pub const PLAY_HELD_ITEM_SLOT_PACKET_ID: i32 = 0x2c;

/// Packs a block position into the vanilla 64-bit `position` encoding:
/// x (26 bits, signed), z (26 bits, signed), y (12 bits, signed).
pub fn pack_block_position(x: i32, y: i16, z: i32) -> i64 {
    (((x as i64) & 0x3FF_FFFF) << 38) | (((z as i64) & 0x3FF_FFFF) << 12) | ((y as i64) & 0xFFF)
}

/// Unpacks a vanilla block `position` value.
pub fn unpack_block_position(value: i64) -> (i32, i16, i32) {
    let x = (value >> 38) as i32;
    let z = ((value << 26) >> 38) as i32;
    let y = ((value << 52) >> 52) as i16;
    (x, y, z)
}

/// Serverbound player position or position+look packet.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerMove {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub on_ground: bool,
}

impl PlayerMove {
    pub fn decode_payload(payload: &[u8], with_rotation: bool) -> ProtocolResult<Self> {
        let mut reader = PacketReader::new(payload);
        let x = reader.read_f64()?;
        let y = reader.read_f64()?;
        let z = reader.read_f64()?;
        let (yaw, pitch) = if with_rotation {
            (Some(reader.read_f32()?), Some(reader.read_f32()?))
        } else {
            (None, None)
        };
        let on_ground = reader.read_bool()?;
        reader.finish()?;
        Ok(Self {
            x,
            y,
            z,
            yaw,
            pitch,
            on_ground,
        })
    }

    pub fn encode_payload(&self, with_rotation: bool) -> Vec<u8> {
        let mut writer = PacketWriter::new();
        writer.write_f64(self.x);
        writer.write_f64(self.y);
        writer.write_f64(self.z);
        if with_rotation {
            writer.write_f32(self.yaw.unwrap_or(0.0));
            writer.write_f32(self.pitch.unwrap_or(0.0));
        }
        writer.write_bool(self.on_ground);
        writer.into_vec()
    }
}

/// Serverbound look-only update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerLook {
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

impl PlayerLook {
    pub fn decode_payload(payload: &[u8]) -> ProtocolResult<Self> {
        let mut reader = PacketReader::new(payload);
        let yaw = reader.read_f32()?;
        let pitch = reader.read_f32()?;
        let on_ground = reader.read_bool()?;
        reader.finish()?;
        Ok(Self {
            yaw,
            pitch,
            on_ground,
        })
    }

    pub fn encode_payload(&self) -> Vec<u8> {
        let mut writer = PacketWriter::new();
        writer.write_f32(self.yaw);
        writer.write_f32(self.pitch);
        writer.write_bool(self.on_ground);
        writer.into_vec()
    }
}

/// Serverbound chat message. Signature data is accepted but not verified; the
/// caller is responsible for enforcing server chat policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayChatMessage {
    pub message: String,
    pub timestamp: i64,
    pub salt: i64,
    pub has_signature: bool,
    pub message_count: i32,
    pub acknowledged: [u8; 3],
}

impl PlayChatMessage {
    pub fn decode_payload(payload: &[u8]) -> ProtocolResult<Self> {
        let mut reader = PacketReader::new(payload);
        let message = reader.read_string(256 * 4)?;
        let timestamp = reader.read_i64()?;
        let salt = reader.read_i64()?;
        let signature = reader.read_u8()?;
        let has_signature = match signature {
            0 => false,
            1 => {
                let _ = reader.read_bytes(256)?;
                true
            }
            value => return Err(ProtocolError::InvalidBoolean(value)),
        };
        let message_count = reader.read_varint()?;
        if message_count < 0 {
            return Err(ProtocolError::InvalidLength(i64::from(message_count)));
        }
        let acknowledged_bytes = reader.read_exact(3)?;
        let mut acknowledged = [0u8; 3];
        acknowledged.copy_from_slice(acknowledged_bytes);
        reader.finish()?;
        Ok(Self {
            message,
            timestamp,
            salt,
            has_signature,
            message_count,
            acknowledged,
        })
    }
}

/// Serverbound chat command without argument signatures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayChatCommand {
    pub command: String,
    pub timestamp: i64,
    pub salt: i64,
    pub message_count: i32,
    pub acknowledged: [u8; 3],
}

impl PlayChatCommand {
    pub fn decode_payload(payload: &[u8]) -> ProtocolResult<Self> {
        let mut reader = PacketReader::new(payload);
        let command = reader.read_string(256 * 4)?;
        let timestamp = reader.read_i64()?;
        let salt = reader.read_i64()?;
        let signature_count = reader.read_varint()?;
        if signature_count < 0 {
            return Err(ProtocolError::InvalidLength(i64::from(signature_count)));
        }
        if signature_count != 0 {
            return Err(ProtocolError::InvalidConfiguration(
                "signed chat command arguments are not supported".to_owned(),
            ));
        }
        let message_count = reader.read_varint()?;
        if message_count < 0 {
            return Err(ProtocolError::InvalidLength(i64::from(message_count)));
        }
        let acknowledged_bytes = reader.read_exact(3)?;
        let mut acknowledged = [0u8; 3];
        acknowledged.copy_from_slice(acknowledged_bytes);
        reader.finish()?;
        Ok(Self {
            command,
            timestamp,
            salt,
            message_count,
            acknowledged,
        })
    }
}

/// Encodes the play `login` (join game) packet payload.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayLogin {
    pub entity_id: i32,
    pub is_hardcore: bool,
    pub world_names: Vec<String>,
    pub max_players: i32,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub reduced_debug_info: bool,
    pub enable_respawn_screen: bool,
    pub do_limited_crafting: bool,
    pub world_type: String,
    pub world_name: String,
    pub hashed_seed: i64,
    pub game_mode: u8,
    pub previous_game_mode: i8,
    pub is_debug: bool,
    pub is_flat: bool,
    /// Optional death dimension name and location.
    pub death: Option<(String, (i32, i16, i32))>,
    pub portal_cooldown: i32,
}

impl PlayLogin {
    pub fn encode_payload(&self) -> Vec<u8> {
        let mut writer = PacketWriter::new();
        writer.write_i32(self.entity_id);
        writer.write_bool(self.is_hardcore);
        writer.write_varint(self.world_names.len() as i32);
        for world in &self.world_names {
            writer.write_string(world);
        }
        writer.write_varint(self.max_players);
        writer.write_varint(self.view_distance);
        writer.write_varint(self.simulation_distance);
        writer.write_bool(self.reduced_debug_info);
        writer.write_bool(self.enable_respawn_screen);
        writer.write_bool(self.do_limited_crafting);
        writer.write_string(&self.world_type);
        writer.write_string(&self.world_name);
        writer.write_i64(self.hashed_seed);
        writer.write_u8(self.game_mode);
        writer.write_i8(self.previous_game_mode);
        writer.write_bool(self.is_debug);
        writer.write_bool(self.is_flat);
        match &self.death {
            Some((dimension, (x, y, z))) => {
                writer.write_bool(true);
                writer.write_string(dimension);
                writer.write_i64(pack_block_position(*x, *y, *z));
            }
            None => writer.write_bool(false),
        }
        writer.write_varint(self.portal_cooldown);
        writer.into_vec()
    }
}

/// Encodes the clientbound `position` (synchronize player position) payload.
pub fn encode_player_position(
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
    flags: i8,
    teleport_id: i32,
) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_f64(x);
    writer.write_f64(y);
    writer.write_f64(z);
    writer.write_f32(yaw);
    writer.write_f32(pitch);
    writer.write_i8(flags);
    writer.write_varint(teleport_id);
    writer.into_vec()
}

/// Encodes the clientbound `spawn_position` payload.
pub fn encode_spawn_position(x: i32, y: i16, z: i32, angle: f32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_i64(pack_block_position(x, y, z));
    writer.write_f32(angle);
    writer.into_vec()
}

/// Encodes the clientbound `held_item_slot` payload.
pub fn encode_held_item_slot(slot: i8) -> Vec<u8> {
    vec![slot as u8]
}

/// Encodes the clientbound `update_health` payload.
pub fn encode_update_health(health: f32, food: i32, food_saturation: f32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_f32(health);
    writer.write_varint(food);
    writer.write_f32(food_saturation);
    writer.into_vec()
}

/// Encodes the clientbound `experience` payload.
pub fn encode_experience(bar: f32, level: i32, total: i32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_f32(bar);
    writer.write_varint(level);
    writer.write_varint(total);
    writer.into_vec()
}

/// Encodes the clientbound `game_state_change` payload.
pub fn encode_game_state_change(reason: u8, value: f32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_u8(reason);
    writer.write_f32(value);
    writer.into_vec()
}

/// Encodes the clientbound `difficulty` payload.
pub fn encode_difficulty(difficulty: u8, locked: bool) -> Vec<u8> {
    vec![difficulty, u8::from(locked)]
}

/// Encodes the clientbound `abilities` payload.
pub fn encode_abilities(flags: i8, flying_speed: f32, walking_speed: f32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_i8(flags);
    writer.write_f32(flying_speed);
    writer.write_f32(walking_speed);
    writer.into_vec()
}

/// Encodes the clientbound `update_time` payload.
pub fn encode_update_time(age: i64, time: i64) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_i64(age);
    writer.write_i64(time);
    writer.into_vec()
}

/// Encodes the clientbound `server_data` payload with a plain text MOTD.
pub fn encode_server_data(motd: &str, enforces_secure_chat: bool) -> ProtocolResult<Vec<u8>> {
    let mut payload = encode_plain_text(motd)?;
    payload.push(0x00); // No server icon.
    payload.push(u8::from(enforces_secure_chat));
    Ok(payload)
}

/// Encodes the clientbound `system_chat` payload with a plain text message.
pub fn encode_system_chat(message: &str, action_bar: bool) -> ProtocolResult<Vec<u8>> {
    let mut payload = encode_plain_text(message)?;
    payload.push(u8::from(action_bar));
    Ok(payload)
}

/// Encodes the play `kick_disconnect` payload.
pub fn encode_play_disconnect(reason: &str) -> ProtocolResult<Vec<u8>> {
    encode_plain_text(reason)
}

/// Encodes an empty `chunk_batch_start` payload.
pub fn encode_chunk_batch_start() -> Vec<u8> {
    Vec::new()
}

/// Encodes a `chunk_batch_finished` payload.
pub fn encode_chunk_batch_finished(batch_size: i32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_varint(batch_size);
    writer.into_vec()
}

/// Encodes an `update_view_position` payload.
pub fn encode_update_view_position(chunk_x: i32, chunk_z: i32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_varint(chunk_x);
    writer.write_varint(chunk_z);
    writer.into_vec()
}

/// Encodes an `update_view_distance` payload.
pub fn encode_update_view_distance(view_distance: i32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_varint(view_distance);
    writer.into_vec()
}

/// Encodes a `simulation_distance` payload.
pub fn encode_simulation_distance(distance: i32) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_varint(distance);
    writer.into_vec()
}

/// Encodes a play `keep_alive` payload.
pub fn encode_keep_alive(keep_alive_id: i64) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_i64(keep_alive_id);
    writer.into_vec()
}

pub fn decode_teleport_confirm(payload: &[u8]) -> ProtocolResult<i32> {
    let mut reader = PacketReader::new(payload);
    let teleport_id = reader.read_varint()?;
    reader.finish()?;
    Ok(teleport_id)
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

pub fn decode_client_command(payload: &[u8]) -> ProtocolResult<i32> {
    let mut reader = PacketReader::new(payload);
    let action = reader.read_varint()?;
    reader.finish()?;
    Ok(action)
}

pub fn decode_flying(payload: &[u8]) -> ProtocolResult<bool> {
    let mut reader = PacketReader::new(payload);
    let on_ground = reader.read_bool()?;
    reader.finish()?;
    Ok(on_ground)
}

pub fn decode_chunk_batch_received(payload: &[u8]) -> ProtocolResult<f32> {
    let mut reader = PacketReader::new(payload);
    let chunks_per_tick = reader.read_f32()?;
    reader.finish()?;
    Ok(chunks_per_tick)
}

pub fn decode_configuration_acknowledged(payload: &[u8]) -> ProtocolResult<()> {
    PacketReader::new(payload).finish()
}

pub fn decode_play_held_item_slot(payload: &[u8]) -> ProtocolResult<i16> {
    let mut reader = PacketReader::new(payload);
    let slot = reader.read_u16()? as i16;
    reader.finish()?;
    Ok(slot)
}

/// Decodes the shared `settings` payload in play state.
pub fn decode_play_settings(payload: &[u8]) -> ProtocolResult<ClientSettings> {
    ClientSettings::decode_payload(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFERENCE_LOGIN: &str = "29000000010003136d696e6563726166743a6f766572776f726c64146d696e6563726166743a7468655f6e6574686572116d696e6563726166743a7468655f656e64140808000100136d696e6563726166743a6f766572776f726c64136d696e6563726166743a6f766572776f726c64000000000000000000ff00000000";

    fn from_hex(hex: &str) -> Vec<u8> {
        let bytes = hex.as_bytes();
        assert_eq!(bytes.len() % 2, 0);
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| {
                std::str::from_utf8(pair)
                    .map(|text| u8::from_str_radix(text, 16).expect("hex"))
                    .expect("utf8")
            })
            .collect()
    }

    #[test]
    fn block_position_pack_matches_vanilla_layout() {
        assert_eq!(pack_block_position(1, 64, 2), 0x0000_0040_0000_2040);
        assert_eq!(
            unpack_block_position(pack_block_position(-30_000_000, -64, 29_999_999)),
            (-30_000_000, -64, 29_999_999)
        );
    }

    #[test]
    fn spawn_position_and_player_position_match_1_20_4_wire_bytes() {
        assert_eq!(
            from_hex("000000400000204000000000"),
            encode_spawn_position(1, 64, 2, 0.0)
        );
        assert_eq!(
            from_hex("3fe000000000000040504000000000003fe000000000000000000000000000000001"),
            encode_player_position(0.5, 65.0, 0.5, 0.0, 0.0, 0, 1)
        );
    }

    #[test]
    fn play_login_matches_reference_minecraft_protocol_bytes() {
        let login = PlayLogin {
            entity_id: 1,
            is_hardcore: false,
            world_names: vec![
                "minecraft:overworld".to_owned(),
                "minecraft:the_nether".to_owned(),
                "minecraft:the_end".to_owned(),
            ],
            max_players: 20,
            view_distance: 8,
            simulation_distance: 8,
            reduced_debug_info: false,
            enable_respawn_screen: true,
            do_limited_crafting: false,
            world_type: "minecraft:overworld".to_owned(),
            world_name: "minecraft:overworld".to_owned(),
            hashed_seed: 0,
            game_mode: 0,
            previous_game_mode: -1,
            is_debug: false,
            is_flat: false,
            death: None,
            portal_cooldown: 0,
        };
        let mut packet = vec![LOGIN_PACKET_ID as u8];
        packet.extend(login.encode_payload());
        assert_eq!(packet, from_hex(REFERENCE_LOGIN));
    }

    #[test]
    fn play_login_with_death_location_roundtrips_through_reader() {
        let login = PlayLogin {
            entity_id: 7,
            is_hardcore: true,
            world_names: vec!["minecraft:overworld".to_owned()],
            max_players: 100,
            view_distance: 10,
            simulation_distance: 10,
            reduced_debug_info: false,
            enable_respawn_screen: true,
            do_limited_crafting: false,
            world_type: "minecraft:overworld".to_owned(),
            world_name: "minecraft:overworld".to_owned(),
            hashed_seed: 42,
            game_mode: 1,
            previous_game_mode: 0,
            is_debug: false,
            is_flat: false,
            death: Some(("minecraft:overworld".to_owned(), (10, 64, -20))),
            portal_cooldown: 3,
        };
        let payload = login.encode_payload();
        let mut reader = PacketReader::new(&payload);
        assert_eq!(reader.read_i32().expect("entity"), 7);
        assert!(reader.read_bool().expect("hardcore"));
        assert_eq!(reader.read_varint().expect("world count"), 1);
        assert_eq!(
            reader.read_string(64).expect("world"),
            "minecraft:overworld"
        );
        for expected in [100, 10, 10] {
            assert_eq!(reader.read_varint().expect("distance"), expected);
        }
        assert!(!reader.read_bool().expect("reduced debug"));
        assert!(reader.read_bool().expect("respawn screen"));
        assert!(!reader.read_bool().expect("limited crafting"));
        assert_eq!(
            reader.read_string(64).expect("world type"),
            "minecraft:overworld"
        );
        assert_eq!(
            reader.read_string(64).expect("world name"),
            "minecraft:overworld"
        );
        assert_eq!(reader.read_i64().expect("seed"), 42);
        assert_eq!(reader.read_u8().expect("game mode"), 1);
        assert_eq!(reader.read_i8().expect("previous game mode"), 0);
        assert!(!reader.read_bool().expect("debug"));
        assert!(!reader.read_bool().expect("flat"));
        assert!(reader.read_bool().expect("death present"));
        assert_eq!(
            reader.read_string(64).expect("death dim"),
            "minecraft:overworld"
        );
        let packed = reader.read_i64().expect("death pos");
        assert_eq!(unpack_block_position(packed), (10, 64, -20));
        assert_eq!(reader.read_varint().expect("portal cooldown"), 3);
        reader.finish().expect("no trailing bytes");
    }

    #[test]
    fn simple_clientbound_packets_match_vanilla_layout() {
        assert_eq!(
            encode_server_data("Talon", false).expect("encode"),
            from_hex("0a08000474657874000554616c6f6e000000")
        );
        assert_eq!(encode_abilities(0x0f, 0.05, 0.1), {
            let mut bytes = vec![0x0f];
            bytes.extend_from_slice(&0.05f32.to_be_bytes());
            bytes.extend_from_slice(&0.1f32.to_be_bytes());
            bytes
        });
        assert_eq!(encode_update_time(100, 1000), {
            let mut bytes = 100i64.to_be_bytes().to_vec();
            bytes.extend_from_slice(&1000i64.to_be_bytes());
            bytes
        });
        assert_eq!(encode_difficulty(2, true), vec![2, 1]);
        assert_eq!(encode_held_item_slot(4), vec![4]);
        assert_eq!(encode_chunk_batch_finished(4), vec![4]);
        assert!(encode_chunk_batch_start().is_empty());
        assert_eq!(
            encode_update_view_position(-1, 2),
            vec![0xff, 0xff, 0xff, 0xff, 0x0f, 0x02]
        );
        assert_eq!(encode_update_view_distance(10), vec![10]);
        assert_eq!(encode_simulation_distance(8), vec![8]);
        assert_eq!(encode_keep_alive(1), 1i64.to_be_bytes().to_vec());
    }

    #[test]
    fn decodes_serverbound_movement_and_state_packets() {
        let move_payload = {
            let mut writer = PacketWriter::new();
            writer.write_f64(1.5);
            writer.write_f64(64.0);
            writer.write_f64(-3.25);
            writer.write_f32(90.0);
            writer.write_f32(0.0);
            writer.write_bool(true);
            writer.into_vec()
        };
        let decoded = PlayerMove::decode_payload(&move_payload, true).expect("move");
        assert_eq!(decoded.x, 1.5);
        assert_eq!(decoded.y, 64.0);
        assert_eq!(decoded.z, -3.25);
        assert_eq!(decoded.yaw, Some(90.0));
        assert_eq!(decoded.pitch, Some(0.0));
        assert!(decoded.on_ground);
        assert_eq!(decoded.encode_payload(true), move_payload);

        let position_only = PlayerMove::decode_payload(&move_payload[..24], false);
        assert!(
            position_only.is_err(),
            "position-only has onGround at byte 24"
        );

        let look = PlayerLook {
            yaw: -45.0,
            pitch: 15.0,
            on_ground: false,
        };
        assert_eq!(
            PlayerLook::decode_payload(&look.encode_payload()).expect("look"),
            look
        );
        assert!(decode_flying(&[1]).expect("flying"));
        assert!(matches!(
            decode_flying(&[2]),
            Err(ProtocolError::InvalidBoolean(2))
        ));
        assert_eq!(decode_teleport_confirm(&[0x2a]).expect("teleport"), 42);
        assert_eq!(decode_client_command(&[0x00]).expect("command"), 0);
        assert!(decode_configuration_acknowledged(&[]).is_ok());
        assert!(decode_configuration_acknowledged(&[0]).is_err());
        assert_eq!(decode_play_held_item_slot(&[0, 5]).expect("slot"), 5);
        assert_eq!(
            decode_chunk_batch_received(&0.5f32.to_be_bytes()).expect("batch"),
            0.5
        );
    }

    #[test]
    fn decodes_chat_message_and_command() {
        let mut payload = PacketWriter::new();
        payload.write_string("hello");
        payload.write_i64(1_700_000_000_000);
        payload.write_i64(-5);
        payload.write_bool(false);
        payload.write_varint(1);
        payload.write_u8(0xaa);
        payload.write_u8(0xbb);
        payload.write_u8(0xcc);
        let payload = payload.into_vec();
        let message = PlayChatMessage::decode_payload(&payload).expect("chat");
        assert_eq!(message.message, "hello");
        assert_eq!(message.timestamp, 1_700_000_000_000);
        assert_eq!(message.salt, -5);
        assert!(!message.has_signature);
        assert_eq!(message.message_count, 1);
        assert_eq!(message.acknowledged, [0xaa, 0xbb, 0xcc]);

        let mut command = PacketWriter::new();
        command.write_string("help");
        command.write_i64(10);
        command.write_i64(20);
        command.write_varint(0);
        command.write_varint(2);
        command.write_u8(0);
        command.write_u8(0);
        command.write_u8(0);
        let command = PlayChatCommand::decode_payload(&command.into_vec()).expect("command");
        assert_eq!(command.command, "help");
        assert_eq!(command.timestamp, 10);
        assert_eq!(command.salt, 20);
        assert_eq!(command.message_count, 2);
        assert_eq!(command.acknowledged, [0, 0, 0]);

        let mut signed = PacketWriter::new();
        signed.write_string("msg");
        signed.write_i64(0);
        signed.write_i64(0);
        signed.write_bool(true);
        signed.write_u8(0);
        let error = PlayChatMessage::decode_payload(&signed.into_vec()).expect_err("truncated sig");
        assert!(matches!(error, ProtocolError::UnexpectedEof));
    }

    #[test]
    fn system_chat_and_disconnect_encode_as_anonymous_nbt_components() {
        assert_eq!(
            encode_system_chat("Hi", true).expect("chat"),
            from_hex("0a08000474657874000248690001")
        );
        assert_eq!(
            encode_play_disconnect("Bye").expect("disconnect"),
            from_hex("0a08000474657874000342796500")
        );
    }
}
