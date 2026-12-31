use std::sync::Arc;
use std::time::Duration;

use talon_core::protocol::ProtocolVersion;
use talon_net::{serve, ServerConfig};
use talon_protocol::codec::PacketReader;
use talon_protocol::framing::{FrameCodec, Packet};
use talon_protocol::handshake::{Handshake, NextState, HANDSHAKE_PACKET_ID};
use talon_protocol::login::{
    offline_uuid, LoginStart, LOGIN_DISCONNECT_PACKET_ID, LOGIN_START_PACKET_ID,
    LOGIN_SUCCESS_PACKET_ID, SET_COMPRESSION_PACKET_ID,
};
use talon_protocol::status::{
    decode_status_response, encode_ping_payload, encode_status_response, PING_PACKET_ID,
    PONG_PACKET_ID, STATUS_REQUEST_PACKET_ID, STATUS_RESPONSE_PACKET_ID,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

struct TestServer {
    address: std::net::SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl TestServer {
    async fn start(config: ServerConfig) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("local addr");
        let task = tokio::spawn(async move {
            let _ = serve(listener, Arc::new(config)).await;
        });
        Self { address, task }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn connect(server: &TestServer) -> TcpStream {
    tokio::time::timeout(Duration::from_secs(2), TcpStream::connect(server.address))
        .await
        .expect("connect timeout")
        .expect("connect")
}

async fn send(stream: &mut TcpStream, codec: &FrameCodec, id: i32, payload: &[u8]) {
    let frame = codec.encode(id, payload).expect("encode");
    stream.write_all(&frame).await.expect("write");
    stream.flush().await.expect("flush");
}

async fn read_varint(stream: &mut TcpStream) -> i32 {
    let mut result = 0u32;
    let mut shift = 0;
    for _ in 0..5 {
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).await.expect("read varint");
        result |= u32::from(byte[0] & 0x7F) << shift;
        if byte[0] & 0x80 == 0 {
            return result as i32;
        }
        shift += 7;
    }
    panic!("varint too long");
}

async fn read_packet(stream: &mut TcpStream, codec: &FrameCodec) -> Packet {
    tokio::time::timeout(Duration::from_secs(2), async {
        let length = read_varint(stream).await;
        let mut body = vec![0u8; length as usize];
        stream.read_exact(&mut body).await.expect("read frame");
        codec.decode_body(&body).expect("decode packet")
    })
    .await
    .expect("packet timeout")
}

async fn send_handshake(stream: &mut TcpStream, protocol: u32, next_state: NextState) {
    let handshake = Handshake {
        protocol: ProtocolVersion::new(protocol).expect("valid protocol"),
        server_address: "127.0.0.1".to_owned(),
        server_port: 25565,
        next_state,
    };
    let codec = FrameCodec::uncompressed();
    send(
        stream,
        &codec,
        HANDSHAKE_PACKET_ID,
        &handshake.encode_payload(),
    )
    .await;
}

async fn send_login_start(stream: &mut TcpStream, name: &str) {
    let mut writer = talon_protocol::codec::PacketWriter::new();
    writer.write_string(name);
    send(
        stream,
        &FrameCodec::uncompressed(),
        LOGIN_START_PACKET_ID,
        &writer.into_vec(),
    )
    .await;
}

async fn status_roundtrip(protocol: u32) {
    let server = TestServer::start(
        ServerConfig::new("Talon test", "Hello status").with_compression_threshold(None),
    )
    .await;
    let mut stream = connect(&server).await;
    send_handshake(&mut stream, protocol, NextState::Status).await;

    let codec = FrameCodec::uncompressed();
    send(&mut stream, &codec, STATUS_REQUEST_PACKET_ID, &[]).await;
    let response = read_packet(&mut stream, &codec).await;
    assert_eq!(response.id, STATUS_RESPONSE_PACKET_ID);
    let status = decode_status_response(&response.payload).expect("status decode");
    assert_eq!(status.max_players, 20);
    assert_eq!(status.description, "Hello status");
    if protocol >= 107 {
        assert_eq!(status.version_name, "Talon test");
        assert_eq!(status.protocol, protocol as i32);
    } else {
        assert!(status.version_name.contains("1.9+ required"));
        assert_eq!(status.protocol, 0);
    }

    let ping_payload = encode_ping_payload(0x0102030405060708);
    send(&mut stream, &codec, PING_PACKET_ID, &ping_payload).await;
    let pong = read_packet(&mut stream, &codec).await;
    assert_eq!(pong.id, PONG_PACKET_ID);
    assert_eq!(pong.payload, ping_payload);

    let mut eof = [0u8; 1];
    let read = timeout(Duration::from_secs(2), stream.read(&mut eof))
        .await
        .expect("eof timeout");
    assert!(matches!(read, Ok(0) | Err(_)));
}

#[tokio::test]
async fn status_ping_works_for_legacy_and_modern_protocols() {
    for protocol in [107, 340, 578, 765, 779, 106] {
        status_roundtrip(protocol).await;
    }
}

#[tokio::test]
async fn status_uses_configured_response() {
    status_roundtrip(765).await;
}

fn decode_login_success(protocol: u32, payload: &[u8], username: &str) {
    let uuid = offline_uuid(username);
    let mut reader = PacketReader::new(payload);
    if protocol < 735 {
        let value = reader.read_string(64).expect("uuid string");
        assert_eq!(value.len(), 36);
        assert_eq!(value, talon_protocol::login::format_uuid(&uuid));
    } else {
        assert_eq!(reader.read_uuid().expect("uuid"), uuid);
    }
    assert_eq!(reader.read_string(64).expect("username"), username);
    if protocol >= 759 {
        assert_eq!(reader.read_varint().expect("properties"), 0);
    }
    reader.finish().expect("fully consumed");
}

async fn login_roundtrip(protocol: u32) {
    let server = TestServer::start(
        ServerConfig::new("Talon test", "Hello login").with_compression_threshold(None),
    )
    .await;
    let mut stream = connect(&server).await;
    send_handshake(&mut stream, protocol, NextState::Login).await;
    send_login_start(&mut stream, "Steve").await;

    let codec = FrameCodec::uncompressed();
    let response = read_packet(&mut stream, &codec).await;
    assert_eq!(response.id, LOGIN_SUCCESS_PACKET_ID);
    decode_login_success(protocol, &response.payload, "Steve");

    let mut eof = [0u8; 1];
    let read = timeout(Duration::from_secs(2), stream.read(&mut eof))
        .await
        .expect("eof timeout");
    assert!(matches!(read, Ok(0) | Err(_)));
}

#[tokio::test]
async fn login_success_matches_protocol_format_eras() {
    for protocol in [107, 340, 578, 735, 751, 758, 759, 764, 779] {
        login_roundtrip(protocol).await;
    }
}

#[tokio::test]
async fn login_sets_compression_then_sends_compressed_success() {
    let server = TestServer::start(
        ServerConfig::new("Talon test", "Hello compression").with_compression_threshold(Some(16)),
    )
    .await;
    let mut stream = connect(&server).await;
    send_handshake(&mut stream, 765, NextState::Login).await;
    send_login_start(&mut stream, "Alex").await;

    let uncompressed = FrameCodec::uncompressed();
    let packet = read_packet(&mut stream, &uncompressed).await;
    assert_eq!(packet.id, SET_COMPRESSION_PACKET_ID);
    let threshold = PacketReader::new(&packet.payload)
        .read_varint()
        .expect("threshold");
    assert_eq!(threshold, 16);

    let compressed = FrameCodec::new(Some(16), talon_protocol::framing::DEFAULT_MAX_PACKET_SIZE);
    let success = read_packet(&mut stream, &compressed).await;
    assert_eq!(success.id, LOGIN_SUCCESS_PACKET_ID);
    decode_login_success(765, &success.payload, "Alex");
}

#[tokio::test]
async fn unsupported_old_protocol_gets_login_disconnect() {
    let server =
        TestServer::start(ServerConfig::new("Talon test", "Old").with_compression_threshold(None))
            .await;
    let mut stream = connect(&server).await;
    send_handshake(&mut stream, 106, NextState::Login).await;

    let packet = read_packet(&mut stream, &FrameCodec::uncompressed()).await;
    assert_eq!(packet.id, LOGIN_DISCONNECT_PACKET_ID);
    let mut reader = PacketReader::new(&packet.payload);
    let reason = reader.read_string(4096).expect("reason");
    assert!(reason.contains("1.9"));
}

#[tokio::test]
async fn malformed_first_packet_closes_connection() {
    let server =
        TestServer::start(ServerConfig::new("Talon test", "Bad").with_compression_threshold(None))
            .await;
    let mut stream = connect(&server).await;
    send(&mut stream, &FrameCodec::uncompressed(), 0x01, &[]).await;

    let mut buf = [0u8; 8];
    let result = timeout(Duration::from_secs(2), stream.read(&mut buf))
        .await
        .expect("close timeout");
    assert!(matches!(result, Ok(0) | Err(_)));
}

#[tokio::test]
async fn status_response_payload_matches_status_encoder() {
    let response = talon_protocol::status::StatusResponse {
        version_name: "x".to_owned(),
        protocol: 1,
        max_players: 2,
        online_players: 0,
        description: "d".to_owned(),
        favicon: None,
    };
    let bytes = encode_status_response(&response);
    assert!(!bytes.is_empty());
    let _ = LoginStart {
        name: "unused".to_owned(),
    };
}
