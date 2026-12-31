use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use talon_core::protocol::{ProtocolVersion, MIN_SUPPORTED_PROTOCOL};
use talon_protocol::framing::{FrameCodec, Packet, DEFAULT_MAX_PACKET_SIZE};
use talon_protocol::handshake::{Handshake, NextState, HANDSHAKE_PACKET_ID};
use talon_protocol::login::{
    encode_login_disconnect, encode_login_success, encode_set_compression, offline_uuid,
    LoginStart, LOGIN_DISCONNECT_PACKET_ID, LOGIN_START_PACKET_ID, LOGIN_SUCCESS_PACKET_ID,
    SET_COMPRESSION_PACKET_ID,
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

use crate::config::ServerConfig;
use crate::error::{NetError, NetResult};

static NEXT_CONNECTION_ID: AtomicU64 = AtomicU64::new(1);

/// Handles one accepted TCP connection through handshake and either status or
/// login. The connection is closed cleanly after login success until the
/// configuration/play layer is available.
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
        let response = StatusResponse {
            version_name: if supported {
                self.config.version_name.clone()
            } else {
                format!("{} (Minecraft 1.9+ required)", self.config.version_name)
            },
            protocol: if supported {
                handshake.protocol.get() as i32
            } else {
                0
            },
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

        info!(
            connection_id = self.connection_id,
            protocol = protocol.get(),
            username = %login.name,
            "Offline login accepted; configuration/play join is not implemented yet"
        );
        Ok(())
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
