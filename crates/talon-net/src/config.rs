use std::time::Duration;

use talon_protocol::framing::DEFAULT_MAX_PACKET_SIZE;

/// Runtime network settings. Gameplay and authentication layers may extend
/// this through the server configuration in `talon-server`.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Version name shown in the server list and login logs.
    pub version_name: String,
    /// Server list description text.
    pub motd: String,
    /// Maximum advertised player count.
    pub max_players: u32,
    /// Compression threshold sent after login start. `None` disables it.
    pub compression_threshold: Option<u32>,
    /// Maximum uncompressed packet size.
    pub max_packet_size: usize,
    /// Time allowed for each read from a client.
    pub read_timeout: Duration,
    /// Maximum simultaneous connections accepted by the listener.
    pub max_connections: usize,
    /// Online-mode authentication is reserved for the authentication layer.
    /// Until that layer exists, enabling this option rejects logins cleanly.
    pub online_mode: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            version_name: format!("Talon {}", env!("CARGO_PKG_VERSION")),
            motd: "A Talon Minecraft Engine server".to_owned(),
            max_players: 20,
            compression_threshold: Some(256),
            max_packet_size: DEFAULT_MAX_PACKET_SIZE,
            read_timeout: Duration::from_secs(15),
            max_connections: 1024,
            online_mode: false,
        }
    }
}

impl ServerConfig {
    pub fn new(version_name: impl Into<String>, motd: impl Into<String>) -> Self {
        Self {
            version_name: version_name.into(),
            motd: motd.into(),
            ..Self::default()
        }
    }

    pub fn with_compression_threshold(mut self, threshold: Option<u32>) -> Self {
        self.compression_threshold = threshold;
        self
    }

    pub fn with_read_timeout(mut self, timeout: Duration) -> Self {
        self.read_timeout = timeout;
        self
    }
}
