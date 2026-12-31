use serde::{Deserialize, Serialize};
use serde_json::Value;
use talon_core::module::ModuleRequest;

pub const PROTOCOL_VERSION: u32 = 1;

/// Messages accepted from the sidecar. Unknown fields are ignored by serde.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello {
        protocol: u32,
        #[serde(default)]
        client: String,
    },
    Apply {
        protocol: u32,
        request_id: String,
        #[serde(default)]
        live: bool,
        modules: Vec<ModuleRequest>,
    },
    Subscribe {
        protocol: u32,
        events: Vec<String>,
    },
}

/// Messages sent by the runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    HelloAck {
        protocol: u32,
        server_version: String,
        enabled: Vec<String>,
        auto_enabled: Vec<String>,
    },
    ApplyResult {
        protocol: u32,
        request_id: String,
        ok: bool,
        changed: Vec<String>,
        enabled: Vec<String>,
        error: Option<String>,
    },
    SubscribeAck {
        protocol: u32,
        events: Vec<String>,
    },
    Event {
        protocol: u32,
        name: String,
        data: Value,
    },
    Error {
        protocol: u32,
        error: String,
    },
}

impl ServerMessage {
    pub fn hello_ack(
        server_version: impl Into<String>,
        enabled: Vec<String>,
        auto_enabled: Vec<String>,
    ) -> Self {
        Self::HelloAck {
            protocol: PROTOCOL_VERSION,
            server_version: server_version.into(),
            enabled,
            auto_enabled,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self::Error {
            protocol: PROTOCOL_VERSION,
            error: message.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelloAck {
    pub protocol: u32,
    pub server_version: String,
    pub enabled: Vec<String>,
    pub auto_enabled: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplyResult {
    pub protocol: u32,
    pub request_id: String,
    pub ok: bool,
    pub changed: Vec<String>,
    pub enabled: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeAck {
    pub protocol: u32,
    pub events: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ControlEvent {
    pub name: String,
    #[serde(default)]
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorMessage {
    pub protocol: u32,
    pub error: String,
}

/// Serializes a server message as one newline-terminated JSON line.
pub fn encode_line(message: &ServerMessage) -> Result<String, serde_json::Error> {
    let mut line = serde_json::to_string(message)?;
    line.push('\n');
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use talon_core::module::ModuleId;

    #[test]
    fn parses_apply_and_subscribe_messages() {
        let apply: ClientMessage = serde_json::from_str(
            r#"{"protocol":1,"type":"apply","request_id":"req-1","live":true,"modules":[{"id":"mob:zombie","enabled":false}],"ignored":true}"#,
        )
        .expect("parse apply");
        assert_eq!(
            apply,
            ClientMessage::Apply {
                protocol: 1,
                request_id: "req-1".to_owned(),
                live: true,
                modules: vec![ModuleRequest::disable(
                    ModuleId::parse("mob:zombie").expect("id")
                )],
            }
        );

        let subscribe: ClientMessage =
            serde_json::from_str(r#"{"protocol":1,"type":"subscribe","events":["player_join"]}"#)
                .expect("parse subscribe");
        assert_eq!(
            subscribe,
            ClientMessage::Subscribe {
                protocol: 1,
                events: vec!["player_join".to_owned()],
            }
        );
    }

    #[test]
    fn serializes_tagged_messages_with_protocol() {
        let message = ServerMessage::error("bad version");
        let value = serde_json::to_value(&message).expect("serialize");
        assert_eq!(value["type"], "error");
        assert_eq!(value["protocol"], 1);
        assert_eq!(value["error"], "bad version");

        let line = encode_line(&message).expect("line");
        assert!(line.ends_with('\n'));
        assert_eq!(line.matches('\n').count(), 1);
    }

    #[test]
    fn hello_ack_includes_state() {
        let message =
            ServerMessage::hello_ack("0.1.0", vec!["mechanic:gravity".to_owned()], vec![]);
        let value = serde_json::to_value(&message).expect("serialize");
        assert_eq!(value["type"], "hello_ack");
        assert_eq!(value["server_version"], "0.1.0");
        assert_eq!(value["enabled"][0], "mechanic:gravity");
    }
}
