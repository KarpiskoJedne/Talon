use serde::{Deserialize, Serialize};

use crate::codec::{PacketReader, PacketWriter};
use crate::error::{ProtocolError, ProtocolResult};

pub const STATUS_REQUEST_PACKET_ID: i32 = 0x00;
pub const STATUS_RESPONSE_PACKET_ID: i32 = 0x00;
pub const PING_PACKET_ID: i32 = 0x01;
pub const PONG_PACKET_ID: i32 = 0x01;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusResponse {
    pub version_name: String,
    pub protocol: i32,
    pub max_players: i32,
    pub online_players: i32,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favicon: Option<String>,
}

impl StatusResponse {
    /// Produces the standard Server List Ping JSON document.
    pub fn to_json(&self) -> String {
        let sample: Vec<serde_json::Value> = Vec::new();
        let value = serde_json::json!({
            "version": {
                "name": self.version_name,
                "protocol": self.protocol,
            },
            "players": {
                "max": self.max_players,
                "online": self.online_players,
                "sample": sample,
            },
            "description": {
                "text": self.description,
            },
            "favicon": self.favicon,
        });
        value.to_string()
    }

    pub fn from_json(input: &str) -> ProtocolResult<Self> {
        let value: serde_json::Value =
            serde_json::from_str(input).map_err(|err| ProtocolError::Json(err.to_string()))?;

        let version_name = value
            .pointer("/version/name")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ProtocolError::Json("missing version.name".to_owned()))?
            .to_owned();
        let protocol = value
            .pointer("/version/protocol")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| ProtocolError::Json("missing version.protocol".to_owned()))?
            as i32;
        let max_players = value
            .pointer("/players/max")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        let online_players = value
            .pointer("/players/online")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        let description = value
            .pointer("/description/text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        let favicon = value
            .get("favicon")
            .and_then(|v| v.as_str())
            .map(str::to_owned);

        Ok(Self {
            version_name,
            protocol,
            max_players,
            online_players,
            description,
            favicon,
        })
    }
}

/// Encodes a status response payload (without packet ID).
pub fn encode_status_response(response: &StatusResponse) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_string(&response.to_json());
    writer.into_vec()
}

/// Decodes a status response payload (without packet ID).
pub fn decode_status_response(payload: &[u8]) -> ProtocolResult<StatusResponse> {
    let mut reader = PacketReader::new(payload);
    let json = reader.read_default_string()?;
    reader.finish()?;
    StatusResponse::from_json(&json)
}

/// Encodes ping/pong payload (without packet ID).
pub fn encode_ping_payload(payload: i64) -> Vec<u8> {
    let mut writer = PacketWriter::new();
    writer.write_i64(payload);
    writer.into_vec()
}

/// Decodes ping/pong payload (without packet ID).
pub fn decode_ping_payload(payload: &[u8]) -> ProtocolResult<i64> {
    let mut reader = PacketReader::new(payload);
    let value = reader.read_i64()?;
    reader.finish()?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_json_roundtrip() {
        let response = StatusResponse {
            version_name: "Talon 0.1.0".to_owned(),
            protocol: 765,
            max_players: 20,
            online_players: 0,
            description: "A Talon server".to_owned(),
            favicon: None,
        };
        let json = response.to_json();
        assert!(json.contains("\"protocol\":765"));
        assert!(json.contains("\"max\":20"));
        assert_eq!(StatusResponse::from_json(&json).expect("parse"), response);
    }

    #[test]
    fn encodes_and_decodes_status_payload() {
        let response = StatusResponse {
            version_name: "Talon 26.4.1".to_owned(),
            protocol: 779,
            max_players: 100,
            online_players: 3,
            description: "Hello".to_owned(),
            favicon: Some("data:image/png;base64,AAAA".to_owned()),
        };
        let payload = encode_status_response(&response);
        assert_eq!(decode_status_response(&payload).expect("decode"), response);
    }

    #[test]
    fn ping_roundtrip() {
        let payload = encode_ping_payload(123456789);
        assert_eq!(decode_ping_payload(&payload).expect("decode"), 123456789);
        assert!(decode_ping_payload(&[0, 1, 2]).is_err());
    }
}
