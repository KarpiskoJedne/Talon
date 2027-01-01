use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::players::PlayHub;
use talon_game::Game;
use talon_protocol::framing::DEFAULT_MAX_PACKET_SIZE;

/// Source of protocol-encoded `map_chunk` payloads for play chunk streaming.
///
/// Implementations live outside the network crate so the session layer stays
/// independent of world storage and game state. The session sends the chunks
/// returned for the square around the player's spawn chunk in a chunk batch.
pub trait ChunkSource: Send + Sync + std::fmt::Debug {
    /// Returns the complete `map_chunk` payload for the chunk at the given
    /// chunk coordinates, or `None` when no chunk exists there. An error
    /// aborts the connection with an explicit protocol error.
    fn map_chunk_payload(&self, chunk_x: i32, chunk_z: i32) -> Result<Option<Vec<u8>>, String>;
}

/// Play join data for one versioned protocol pipeline. The session layer only
/// serves clients whose handshake protocol equals [`JoinData::protocol`]; all
/// other login attempts are disconnected explicitly.
#[derive(Debug, Clone)]
pub struct JoinData {
    /// Protocol version this join data is valid for (1.20.4 is 765).
    pub protocol: u32,
    /// Pre-encoded anonymous NBT registry codec for `registry_data`.
    pub registry_codec: Vec<u8>,
    /// Player entity ID used in the play `login` packet.
    pub entity_id: i32,
    /// World names advertised in the play `login` packet.
    pub world_names: Vec<String>,
    /// Dimension type identifier of the player's current world.
    pub world_type: String,
    /// Level name of the player's current world.
    pub world_name: String,
    /// World seed hash advertised to the client.
    pub hashed_seed: i64,
    /// Game mode byte: 0 survival, 1 creative, 2 adventure, 3 spectator.
    pub game_mode: u8,
    /// View distance in chunks.
    pub view_distance: i32,
    /// Simulation distance in chunks.
    pub simulation_distance: i32,
    /// Player spawn coordinates.
    pub spawn_x: f64,
    pub spawn_y: f64,
    pub spawn_z: f64,
    /// Block position used for `spawn_position`.
    pub spawn_block: (i32, i16, i32),
    /// Optional chunk source for the initial chunk batch sent after the play
    /// join sequence.
    pub chunks: Option<Arc<dyn ChunkSource>>,
    /// Shared gameplay state.
    pub game: Option<Arc<Mutex<Game>>>,
    /// Player registry for play sessions.
    pub players: Arc<PlayHub>,
}

impl JoinData {
    /// Creates default overworld join data for a protocol with its registry
    /// codec already assembled.
    pub fn overworld(protocol: u32, registry_codec: Vec<u8>) -> Self {
        Self {
            protocol,
            registry_codec,
            entity_id: 1,
            world_names: vec![
                "minecraft:overworld".to_owned(),
                "minecraft:the_nether".to_owned(),
                "minecraft:the_end".to_owned(),
            ],
            world_type: "minecraft:overworld".to_owned(),
            world_name: "minecraft:overworld".to_owned(),
            hashed_seed: 0,
            game_mode: 0,
            view_distance: 8,
            simulation_distance: 8,
            spawn_x: 0.5,
            spawn_y: 65.0,
            spawn_z: 0.5,
            spawn_block: (0, 64, 0),
            chunks: None,
            game: None,
            players: Arc::new(PlayHub::new()),
        }
    }

    /// Attaches a chunk source used to stream the spawn area after the play
    /// join sequence.
    pub fn with_chunks(mut self, chunks: Arc<dyn ChunkSource>) -> Self {
        self.chunks = Some(chunks);
        self
    }

    pub fn with_game(mut self, game: Arc<Mutex<Game>>) -> Self {
        self.game = Some(game);
        self
    }
}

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
    /// When present, accepted logins continue through configuration into play
    /// using these registry and spawn settings.
    pub join: Option<Arc<JoinData>>,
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
            join: None,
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

    pub fn with_join_data(mut self, join: JoinData) -> Self {
        self.join = Some(Arc::new(join));
        self
    }
}
