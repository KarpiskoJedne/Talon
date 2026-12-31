use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use talon_core::protocol::{ProtocolVersion, MIN_SUPPORTED_PROTOCOL};
use talon_game::{Game, Player};
use talon_protocol::codec::PacketReader;
use crate::players::{PlayHub, PlayPacket};
use tokio::sync::mpsc;
enum PlayInput { Broadcast(PlayPacket), Read(NetResult<Packet>) }
use talon_protocol::configuration::{self, ClientSettings};
use talon_protocol::framing::{FrameCodec, Packet, DEFAULT_MAX_PACKET_SIZE};
use talon_protocol::handshake::{Handshake, NextState, HANDSHAKE_PACKET_ID};
use talon_protocol::login::{
    decode_login_acknowledged, encode_login_disconnect, encode_login_success,
    encode_set_compression, offline_uuid, LoginStart, LOGIN_ACKNOWLEDGED_PACKET_ID,
    LOGIN_DISCONNECT_PACKET_ID, LOGIN_START_PACKET_ID, LOGIN_SUCCESS_PACKET_ID,
    SET_COMPRESSION_PACKET_ID,
};
use talon_protocol::play::{
    self, PlayChatCommand, PlayChatMessage, PlayLogin, PlayerLook, PlayerMove,
};
use talon_protocol::status::{
    decode_ping_payload, encode_ping_payload, encode_status_response, StatusResponse,
    PING_PACKET_ID, PONG_PACKET_ID, STATUS_REQUEST_PACKET_ID, STATUS_RESPONSE_PACKET_ID,
};
use talon_protocol::{ProtocolError, ProtocolResult};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tracing::{debug, info, warn};

use crate::config::{ChunkSource, JoinData, ServerConfig};
use crate::error::{NetError, NetResult};

const PLAY_KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(10);
/// Upper bound applied to the view distance when building the initial chunk
/// batch around the spawn chunk.
const MAX_INITIAL_CHUNK_RADIUS: i32 = 32;

static NEXT_CONNECTION_ID: AtomicU64 = AtomicU64::new(1);

/// Handles one accepted TCP connection through handshake and either status or
/// login. When [`ServerConfig::join`] is configured, accepted logins continue
/// through configuration into play; otherwise the session ends after login
/// success.
pub async fn handle_connection(
    stream: TcpStream,
    config: Arc<ServerConfig>,
    connection_id: u64,
) -> NetResult<()> {
    stream.set_nodelay(true)?;
    let (reader, writer) = stream.into_split();
    let mut session = Session {
        reader,
        writer,
        config,
        codec: FrameCodec::new(None, DEFAULT_MAX_PACKET_SIZE),
        connection_id,
    };
    session.run().await
}

struct Session<R, W> {
    reader: R,
    writer: W,
    config: Arc<ServerConfig>,
    codec: FrameCodec,
    connection_id: u64,
}

impl<R, W> Session<R, W>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    async fn run(&mut self) -> NetResult<()> {
        let codec = FrameCodec::new(None, self.config.max_packet_size);
        self.codec = codec;

        let first = self.read_packet("handshake").await?;
        if first.id != HANDSHAKE_PACKET_ID {
            return Err(NetError::UnexpectedPacketId {
                state: "handshake",
                actual: first.id,
                expected: HANDSHAKE_PACKET_ID,
            });
        }
        let handshake = Handshake::decode_payload(&first.payload)?;
        info!(
            connection_id = self.connection_id,
            protocol = handshake.protocol.get(),
            next_state = ?handshake.next_state,
            address = %handshake.server_address,
            "Handshake accepted"
        );

        match handshake.next_state {
            NextState::Status => self.run_status(&handshake).await,
            NextState::Login => self.run_login(&handshake).await,
        }
    }

    async fn run_status(&mut self, handshake: &Handshake) -> NetResult<()> {
        let request = self.read_packet("status").await?;
        if request.id != STATUS_REQUEST_PACKET_ID || !request.payload.is_empty() {
            return Err(NetError::UnexpectedPacketId {
                state: "status",
                actual: request.id,
                expected: STATUS_REQUEST_PACKET_ID,
            });
        }

        let supported = handshake.protocol.get() >= MIN_SUPPORTED_PROTOCOL;
        let (version_name, protocol) = if let Some(join) = &self.config.join {
            (self.config.version_name.clone(), join.protocol as i32)
        } else if supported {
            (
                self.config.version_name.clone(),
                handshake.protocol.get() as i32,
            )
        } else {
            (
                format!("{} (Minecraft 1.9+ required)", self.config.version_name),
                0,
            )
        };
        let response = StatusResponse {
            version_name,
            protocol,
            max_players: self.config.max_players as i32,
            online_players: 0,
            description: self.config.motd.clone(),
            favicon: None,
        };
        let payload = encode_status_response(&response);
        self.write_packet("status", STATUS_RESPONSE_PACKET_ID, &payload)
            .await?;

        // The client normally follows with a ping and then disconnects. A
        // client that closes immediately after reading the response is valid.
        match self.read_packet("status").await {
            Ok(ping) if ping.id == PING_PACKET_ID => {
                let value = decode_ping_payload(&ping.payload)?;
                let payload = encode_ping_payload(value);
                self.write_packet("status", PONG_PACKET_ID, &payload)
                    .await?;
            }
            Ok(packet) => {
                return Err(NetError::UnexpectedPacketId {
                    state: "status",
                    actual: packet.id,
                    expected: PING_PACKET_ID,
                })
            }
            Err(NetError::Io(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => {}
            Err(NetError::Timeout) => {}
            Err(err) => return Err(err),
        }
        Ok(())
    }

    async fn run_login(&mut self, handshake: &Handshake) -> NetResult<()> {
        let protocol = handshake.protocol;
        if protocol.get() < MIN_SUPPORTED_PROTOCOL {
            let _ = self
                .send_login_disconnect("Talon requires Minecraft 1.9 or newer.")
                .await;
            return Err(NetError::UnsupportedProtocol(protocol.get()));
        }

        let start = self.read_packet("login").await?;
        if start.id != LOGIN_START_PACKET_ID {
            return Err(NetError::UnexpectedPacketId {
                state: "login",
                actual: start.id,
                expected: LOGIN_START_PACKET_ID,
            });
        }
        let login = LoginStart::decode_payload(&start.payload)?;
        info!(
            connection_id = self.connection_id,
            protocol = protocol.get(),
            username = %login.name,
            "Login start received"
        );

        let join = self.config.join.clone();
        if let Some(join) = &join {
            if protocol.get() != join.protocol {
                let message = format!(
                    "Talon serves protocol {}; this client uses protocol {}.",
                    join.protocol,
                    protocol.get()
                );
                let _ = self.send_login_disconnect(&message).await;
                return Err(NetError::UnsupportedProtocol(protocol.get()));
            }
        }

        if self.config.online_mode {
            let _ = self
                .send_login_disconnect("Online-mode authentication is not available in this build.")
                .await;
            return Err(NetError::OnlineModeUnavailable);
        }

        if let Some(threshold) = self.config.compression_threshold {
            let payload = encode_set_compression(threshold as i32);
            self.write_packet("login", SET_COMPRESSION_PACKET_ID, &payload)
                .await?;
            self.codec = FrameCodec::new(Some(threshold), self.config.max_packet_size);
            debug!(
                connection_id = self.connection_id,
                threshold, "Compression enabled"
            );
        }

        let uuid = offline_uuid(&login.name);
        let payload = encode_login_success(protocol, &uuid, &login.name);
        self.write_packet("login", LOGIN_SUCCESS_PACKET_ID, &payload)
            .await?;

        match join {
            None => {
                info!(
                    connection_id = self.connection_id,
                    protocol = protocol.get(),
                    username = %login.name,
                    "Offline login accepted; configuration/play join is not configured"
                );
                Ok(())
            }
            Some(join) => {
                info!(
                    connection_id = self.connection_id,
                    protocol = protocol.get(),
                    username = %login.name,
                    "Offline login accepted; entering configuration"
                );
                self.run_configuration(&join).await?;
                self.run_play(&login.name, &join).await
            }
        }
    }

    async fn run_configuration(&mut self, join: &JoinData) -> NetResult<()> {
        let ack = self.read_packet("login").await?;
        if ack.id != LOGIN_ACKNOWLEDGED_PACKET_ID {
            return Err(NetError::UnexpectedPacketId {
                state: "login",
                actual: ack.id,
                expected: LOGIN_ACKNOWLEDGED_PACKET_ID,
            });
        }
        decode_login_acknowledged(&ack.payload)?;

        let features = configuration::encode_feature_flags(&[configuration::VANILLA_FEATURE_FLAG]);
        self.write_packet(
            "configuration",
            configuration::FEATURE_FLAGS_PACKET_ID,
            &features,
        )
        .await?;
        self.write_packet(
            "configuration",
            configuration::REGISTRY_DATA_PACKET_ID,
            &join.registry_codec,
        )
        .await?;
        let tags = configuration::encode_empty_tags();
        self.write_packet("configuration", configuration::TAGS_PACKET_ID, &tags)
            .await?;
        let finish = configuration::encode_finish_configuration();
        self.write_packet(
            "configuration",
            configuration::FINISH_CONFIGURATION_PACKET_ID,
            &finish,
        )
        .await?;

        loop {
            let packet = self.read_packet("configuration").await?;
            match packet.id {
                configuration::CLIENT_SETTINGS_PACKET_ID => {
                    let settings = ClientSettings::decode_payload(&packet.payload)?;
                    debug!(
                        connection_id = self.connection_id,
                        locale = %settings.locale,
                        view_distance = settings.view_distance,
                        "Client configuration settings received"
                    );
                }
                configuration::SERVERBOUND_FINISH_CONFIGURATION_PACKET_ID => {
                    PacketReader::new(&packet.payload).finish()?;
                    break;
                }
                configuration::SERVERBOUND_KEEP_ALIVE_PACKET_ID => {
                    let id = configuration::decode_keep_alive(&packet.payload)?;
                    debug!(
                        connection_id = self.connection_id,
                        keep_alive_id = id,
                        "Configuration keep-alive response"
                    );
                }
                configuration::PONG_PACKET_ID => {
                    let id = configuration::decode_pong(&packet.payload)?;
                    debug!(
                        connection_id = self.connection_id,
                        ping_id = id,
                        "Configuration pong received"
                    );
                }
                configuration::PLUGIN_MESSAGE_PACKET_ID
                | configuration::RESOURCE_PACK_RECEIVE_PACKET_ID => {
                    debug!(
                        connection_id = self.connection_id,
                        packet_id = packet.id,
                        "Ignoring optional configuration packet"
                    );
                }
                other => {
                    return Err(NetError::UnexpectedPacketId {
                        state: "configuration",
                        actual: other,
                        expected: configuration::SERVERBOUND_FINISH_CONFIGURATION_PACKET_ID,
                    })
                }
            }
        }
        Ok(())
    }

    async fn run_play(&mut self, username: &str, join: &JoinData) -> NetResult<()> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (entity_id, player_snapshot) = if let Some(game) = &join.game {
            let mut game = game.lock().unwrap();
            let entity_id = game.add_player([0; 16], username.to_owned(), talon_game::entity::Vec3::new(join.spawn_x, join.spawn_y, join.spawn_z)).map_err(|e| NetError::Protocol(talon_protocol::ProtocolError::InvalidChunk(e.to_string())))?;
            let player = game.player(entity_id).unwrap().clone();
            (entity_id, join.players.register(player, tx))
        } else {
            (join.entity_id as u64, vec![])
        };

        let max_players = i32::try_from(self.config.max_players).unwrap_or(i32::MAX);
        let login = PlayLogin {
            entity_id: entity_id as i32,
            is_hardcore: false,
            world_names: join.world_names.clone(),
            max_players,
            view_distance: join.view_distance,
            simulation_distance: join.simulation_distance,
            reduced_debug_info: false,
            enable_respawn_screen: true,
            do_limited_crafting: false,
            world_type: join.world_type.clone(),
            world_name: join.world_name.clone(),
            hashed_seed: join.hashed_seed,
            game_mode: join.game_mode,
            previous_game_mode: -1,
            is_debug: false,
            is_flat: false,
            death: None,
            portal_cooldown: 0,
        };
        self.write_packet("play", play::LOGIN_PACKET_ID, &login.encode_payload())
            .await?;

        let (spawn_x, spawn_y, spawn_z) = join.spawn_block;
        let spawn = play::encode_spawn_position(spawn_x, spawn_y, spawn_z, 0.0);
        self.write_packet("play", play::SPAWN_POSITION_PACKET_ID, &spawn)
            .await?;
        self.write_packet(
            "play",
            play::DIFFICULTY_PACKET_ID,
            &play::encode_difficulty(2, false),
        )
        .await?;
        self.write_packet(
            "play",
            play::ABILITIES_PACKET_ID,
            &play::encode_abilities(0, 0.05, 0.1),
        )
        .await?;
        self.write_packet(
            "play",
            play::HELD_ITEM_SLOT_PACKET_ID,
            &play::encode_held_item_slot(0),
        )
        .await?;
        self.write_packet(
            "play",
            play::UPDATE_HEALTH_PACKET_ID,
            &play::encode_update_health(20.0, 20, 5.0),
        )
        .await?;
        self.write_packet(
            "play",
            play::EXPERIENCE_PACKET_ID,
            &play::encode_experience(0.0, 0, 0),
        )
        .await?;
        self.write_packet(
            "play",
            play::UPDATE_TIME_PACKET_ID,
            &play::encode_update_time(0, 6000),
        )
        .await?;
        let server_data = play::encode_server_data(&self.config.motd, false)?;
        self.write_packet("play", play::SERVER_DATA_PACKET_ID, &server_data)
            .await?;
        let chunk_x = spawn_x.div_euclid(16);
        let chunk_z = spawn_z.div_euclid(16);
        self.write_packet(
            "play",
            play::UPDATE_VIEW_POSITION_PACKET_ID,
            &play::encode_update_view_position(chunk_x, chunk_z),
        )
        .await?;
        self.write_packet(
            "play",
            play::UPDATE_VIEW_DISTANCE_PACKET_ID,
            &play::encode_update_view_distance(join.view_distance),
        )
        .await?;
        self.write_packet(
            "play",
            play::SIMULATION_DISTANCE_PACKET_ID,
            &play::encode_simulation_distance(join.simulation_distance),
        )
        .await?;
        let teleport_id = 1;
        let position = play::encode_player_position(
            join.spawn_x,
            join.spawn_y,
            join.spawn_z,
            0.0,
            0.0,
            0,
            teleport_id,
        );
        self.write_packet("play", play::POSITION_PACKET_ID, &position)
            .await?;

        if let Some(chunks) = &join.chunks {
            let sent = self
                .send_initial_chunks(chunks.as_ref(), chunk_x, chunk_z, join.view_distance)
                .await?;
            if sent > 0 {
                info!(
                    connection_id = self.connection_id,
                    username,
                    chunks = sent,
                    "Sent initial chunk batch"
                );
            }
        }

        let welcome = format!("Welcome to Talon, {username}!");
        let welcome_payload = play::encode_system_chat(&welcome, false)?;
        self.write_packet("play", play::SYSTEM_CHAT_PACKET_ID, &welcome_payload)
            .await?;

        info!(
            connection_id = self.connection_id,
            protocol = join.protocol,
            username,
            "Player joined play state"
        );

        let mut keep_alive_id = 1i64;
        let mut next_keep_alive = Instant::now() + PLAY_KEEP_ALIVE_INTERVAL;
        let mut last_received = Instant::now();
        loop {
            let now = Instant::now();
            if now >= next_keep_alive {
                let payload = play::encode_keep_alive(keep_alive_id);
                self.write_packet("play", play::KEEP_ALIVE_PACKET_ID, &payload)
                    .await?;
                debug!(
                    connection_id = self.connection_id,
                    keep_alive_id, "Sent play keep-alive"
                );
                keep_alive_id = keep_alive_id.wrapping_add(1);
                next_keep_alive = now + PLAY_KEEP_ALIVE_INTERVAL;
                last_received = Instant::now();
            }

            let wait = next_keep_alive
                .saturating_duration_since(Instant::now())
                .min(self.config.read_timeout);

            tokio::select! {
                maybe_packet = rx.recv() => {
                    if let Some(packet) = maybe_packet {
                        self.write_packet("play", packet.id, &packet.payload).await?;
                    }
                }
                result = timeout(wait, self.read_packet_inner("play")) => result,
            };

            match event {
                PlayInput::Broadcast(packet) => self.write_packet("play", packet.id, &packet.payload).await?,
                PlayInput::Read(result) => match result {
                    Err(_) => {
                        if last_received.elapsed() >= self.config.read_timeout {
                            return Err(NetError::Timeout);
                        }
                    }
                    Ok(Ok(packet)) => {
                        last_received = Instant::now();
                        match packet.id {
                                play::PLAYER_POSITION_PACKET_ID => {
                                    let movement = PlayerMove::decode_payload(&packet.payload, false)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        x = movement.x,
                                        y = movement.y,
                                        z = movement.z,
                                        on_ground = movement.on_ground,
                                        "Player position"
                                    );
                                }
                                play::POSITION_LOOK_PACKET_ID => {
                                    let movement = PlayerMove::decode_payload(&packet.payload, true)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        x = movement.x,
                                        y = movement.y,
                                        z = movement.z,
                                        yaw = movement.yaw.unwrap_or(0.0),
                                        pitch = movement.pitch.unwrap_or(0.0),
                                        "Player position and look"
                                    );
                                }
                                play::LOOK_PACKET_ID => {
                                    let look = PlayerLook::decode_payload(&packet.payload)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        yaw = look.yaw,
                                        pitch = look.pitch,
                                        "Player look"
                                    );
                                }
                                play::FLYING_PACKET_ID => {
                                    let on_ground = play::decode_flying(&packet.payload)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        on_ground, "Player flying"
                                    );
                                }
                                play::TELEPORT_CONFIRM_PACKET_ID => {
                                    let confirmed = play::decode_teleport_confirm(&packet.payload)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        teleport_id = confirmed,
                                        "Player confirmed teleport"
                                    );
                                }
                                play::PLAY_KEEP_ALIVE_PACKET_ID => {
                                    let id = play::decode_keep_alive(&packet.payload)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        keep_alive_id = id,
                                        "Player keep-alive response"
                                    );
                                }
                                play::PLAY_PONG_PACKET_ID => {
                                    let id = play::decode_pong(&packet.payload)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        ping_id = id,
                                        "Player pong"
                                    );
                                }
                                play::PLAY_CLIENT_SETTINGS_PACKET_ID => {
                                    let settings = play::decode_play_settings(&packet.payload)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        locale = %settings.locale,
                                        view_distance = settings.view_distance,
                                        "Player settings updated"
                                    );
                                }
                                play::CHAT_MESSAGE_PACKET_ID => {
                                    let chat = PlayChatMessage::decode_payload(&packet.payload)?;
                                    info!(
                                        connection_id = self.connection_id,
                                        username,
                                        message = %chat.message,
                                        "Chat message"
                                    );
                                }
                                play::CHAT_COMMAND_PACKET_ID => {
                                    let command = PlayChatCommand::decode_payload(&packet.payload)?;
                                    info!(
                                        connection_id = self.connection_id,
                                        username,
                                        command = %command.command,
                                        "Chat command"
                                    );
                                }
                                play::CHUNK_BATCH_RECEIVED_PACKET_ID => {
                                    let rate = play::decode_chunk_batch_received(&packet.payload)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        chunks_per_tick = rate,
                                        "Chunk batch received"
                                    );
                                }
                                play::PLAY_HELD_ITEM_SLOT_PACKET_ID => {
                                    let slot = play::decode_play_held_item_slot(&packet.payload)?;
                                    debug!(connection_id = self.connection_id, slot, "Held item slot");
                                }
                                play::CONFIGURATION_ACKNOWLEDGED_PACKET_ID => {
                                    play::decode_configuration_acknowledged(&packet.payload)?;
                                    debug!(
                                        connection_id = self.connection_id,
                                        "Player acknowledged configuration"
                                    );
                                }
                                other => {
                                    debug!(
                                        connection_id = self.connection_id,
                                        packet_id = other,
                                        "Ignoring unhandled play packet"
                                    );
                                }
                            }
                        }
                    }
                }
                Ok(Err(NetError::Io(error)))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::UnexpectedEof
                            | std::io::ErrorKind::ConnectionReset
                            | std::io::ErrorKind::BrokenPipe
                    ) =>
                {
                    debug!(
                        connection_id = self.connection_id,
                        username, "Player disconnected from play"
                    );
                    break;
                }
                Ok(Err(error)) => return Err(error),
            }
        }
        Ok(())
    }

    /// Sends the square chunk batch around the spawn chunk from `chunks`.
    /// Missing chunks are skipped; a source error becomes an explicit invalid
    /// chunk protocol error and ends the session.
    async fn send_initial_chunks(
        &mut self,
        chunks: &dyn ChunkSource,
        center_x: i32,
        center_z: i32,
        view_distance: i32,
    ) -> NetResult<usize> {
        let radius = view_distance.clamp(0, MAX_INITIAL_CHUNK_RADIUS);
        let mut sent = 0i32;
        let mut started = false;
        for chunk_z in (center_z - radius)..=(center_z + radius) {
            for chunk_x in (center_x - radius)..=(center_x + radius) {
                let payload = chunks
                    .map_chunk_payload(chunk_x, chunk_z)
                    .map_err(|message| NetError::Protocol(ProtocolError::InvalidChunk(message)))?;
                let Some(payload) = payload else {
                    continue;
                };
                if !started {
                    self.write_packet(
                        "play",
                        play::CHUNK_BATCH_START_PACKET_ID,
                        &play::encode_chunk_batch_start(),
                    )
                    .await?;
                    started = true;
                }
                self.write_packet("play", play::MAP_CHUNK_PACKET_ID, &payload)
                    .await?;
                sent += 1;
            }
        }
        if started {
            let finished = play::encode_chunk_batch_finished(sent);
            self.write_packet("play", play::CHUNK_BATCH_FINISHED_PACKET_ID, &finished)
                .await?;
        }
        Ok(sent as usize)
    }

    async fn send_login_disconnect(&mut self, message: &str) -> NetResult<()> {
        let json = serde_json::json!({ "text": message }).to_string();
        let payload = encode_login_disconnect(&json);
        self.write_packet("login", LOGIN_DISCONNECT_PACKET_ID, &payload)
            .await
    }

    async fn read_packet(&mut self, state: &'static str) -> NetResult<Packet> {
        match timeout(self.config.read_timeout, self.read_packet_inner(state)).await {
            Ok(result) => result,
            Err(_) => Err(NetError::Timeout),
        }
    }

    async fn read_packet_inner(&mut self, _state: &'static str) -> NetResult<Packet> {
        let length = read_varint_async(&mut self.reader).await?;
        if length <= 0 {
            return Err(NetError::Protocol(ProtocolError::InvalidLength(i64::from(
                length,
            ))));
        }
        let frame_limit = self.config.max_packet_size.saturating_add(1024);
        if length as usize > frame_limit {
            return Err(NetError::Protocol(ProtocolError::PacketTooLarge(
                length as usize,
            )));
        }
        let mut body = vec![0u8; length as usize];
        self.reader.read_exact(&mut body).await?;
        let packet = self.codec.decode_body(&body)?;
        Ok(packet)
    }

    async fn write_packet(
        &mut self,
        _state: &'static str,
        packet_id: i32,
        payload: &[u8],
    ) -> NetResult<()> {
        let frame = self.codec.encode(packet_id, payload)?;
        self.writer.write_all(&frame).await?;
        self.writer.flush().await?;
        Ok(())
    }
}

async fn read_varint_async<R: AsyncRead + Unpin>(reader: &mut R) -> NetResult<i32> {
    let mut result: u32 = 0;
    let mut shift = 0u32;

    for _ in 0..5 {
        let byte = reader.read_u8().await?;
        result |= u32::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok(result as i32);
        }
        shift += 7;
    }
    Err(NetError::Protocol(ProtocolError::VarIntTooBig))
}

pub(crate) fn next_connection_id() -> u64 {
    NEXT_CONNECTION_ID.fetch_add(1, Ordering::Relaxed)
}

/// Logs a connection error at debug level for expected client disconnects and
/// warning level for protocol/runtime errors.
pub(crate) fn log_connection_error(connection_id: u64, error: &NetError) {
    match error {
        NetError::Io(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
            debug!(connection_id, "Client closed connection");
        }
        NetError::Timeout => {
            debug!(connection_id, "Client read timed out");
        }
        _ => warn!(connection_id, error = %error, "Connection ended with error"),
    }
}

/// Helper used by tests and higher layers to decode a packet payload as a
/// login start without duplicating framing logic.
pub fn parse_login_start(payload: &[u8]) -> ProtocolResult<LoginStart> {
    LoginStart::decode_payload(payload)
}

/// Encodes a login success payload for use by integration tests.
pub fn login_success_payload(protocol: ProtocolVersion, username: &str) -> ProtocolResult<Vec<u8>> {
    let uuid = offline_uuid(username);
    Ok(encode_login_success(protocol, &uuid, username))
}
