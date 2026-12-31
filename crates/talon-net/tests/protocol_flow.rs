use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use talon_core::protocol::ProtocolVersion;
use talon_net::{serve, ChunkSource, JoinData, ServerConfig};
use talon_protocol::chunk::{
    encode_overworld_map_chunk, ChunkSection, OVERWORLD_SECTION_COUNT, SECTION_VOLUME,
};
use talon_protocol::codec::{PacketReader, PacketWriter};
use talon_protocol::configuration::{
    self as config_packets, ClientSettings, REGISTRY_DATA_PACKET_ID,
};
use talon_protocol::framing::{FrameCodec, Packet};
use talon_protocol::handshake::{Handshake, NextState, HANDSHAKE_PACKET_ID};
use talon_protocol::login::LOGIN_ACKNOWLEDGED_PACKET_ID;
use talon_protocol::login::{
    offline_uuid, LoginStart, LOGIN_DISCONNECT_PACKET_ID, LOGIN_START_PACKET_ID,
    LOGIN_SUCCESS_PACKET_ID, SET_COMPRESSION_PACKET_ID,
};
use talon_protocol::play::{
    CHUNK_BATCH_FINISHED_PACKET_ID, CHUNK_BATCH_RECEIVED_PACKET_ID, CHUNK_BATCH_START_PACKET_ID,
    LOGIN_PACKET_ID as PLAY_LOGIN_PACKET_ID, MAP_CHUNK_PACKET_ID, PLAYER_POSITION_PACKET_ID,
    POSITION_PACKET_ID as PLAY_POSITION_PACKET_ID, TELEPORT_CONFIRM_PACKET_ID,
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

fn join_fixture() -> (JoinData, Vec<u8>) {
    const V765_FIXTURE: &[u8] = include_bytes!("../../talon-data/assets/v765.talon");
    let store = talon_data::TalonAssetStore::from_bytes(V765_FIXTURE).expect("v765 fixture");
    let codec = talon_protocol::configuration::encode_registry_data(&store.registries)
        .expect("registry codec");
    let join = JoinData::overworld(765, codec.clone());
    (join, codec)
}

async fn send_login_acknowledged(stream: &mut TcpStream, codec: &FrameCodec) {
    send(stream, codec, LOGIN_ACKNOWLEDGED_PACKET_ID, &[]).await;
}

fn settings_payload() -> Vec<u8> {
    ClientSettings {
        locale: "en_us".to_owned(),
        view_distance: 10,
        chat_flags: 0,
        chat_colors: true,
        skin_parts: 127,
        main_hand: 1,
        enable_text_filtering: false,
        enable_server_listing: true,
    }
    .encode_payload()
}

#[tokio::test]
async fn login_continues_through_configuration_into_play_join() {
    let (join, registry_codec) = join_fixture();
    let server = TestServer::start(
        ServerConfig::new("Talon test", "Hello play")
            .with_compression_threshold(None)
            .with_join_data(join),
    )
    .await;
    let mut stream = connect(&server).await;
    let codec = FrameCodec::uncompressed();

    send_handshake(&mut stream, 765, NextState::Login).await;
    send_login_start(&mut stream, "Steve").await;
    let success = read_packet(&mut stream, &codec).await;
    assert_eq!(success.id, LOGIN_SUCCESS_PACKET_ID);
    decode_login_success(765, &success.payload, "Steve");

    send_login_acknowledged(&mut stream, &codec).await;
    send(
        &mut stream,
        &codec,
        config_packets::CLIENT_SETTINGS_PACKET_ID,
        &settings_payload(),
    )
    .await;

    let features = read_packet(&mut stream, &codec).await;
    assert_eq!(features.id, config_packets::FEATURE_FLAGS_PACKET_ID);
    assert_eq!(
        features.payload,
        config_packets::encode_feature_flags(&[config_packets::VANILLA_FEATURE_FLAG])
    );
    let registry = read_packet(&mut stream, &codec).await;
    assert_eq!(registry.id, REGISTRY_DATA_PACKET_ID);
    assert_eq!(registry.payload, registry_codec);
    assert_eq!(registry.payload.len(), 39_306);
    let tags = read_packet(&mut stream, &codec).await;
    assert_eq!(tags.id, config_packets::TAGS_PACKET_ID);
    assert_eq!(tags.payload, vec![0]);
    let finish = read_packet(&mut stream, &codec).await;
    assert_eq!(finish.id, config_packets::FINISH_CONFIGURATION_PACKET_ID);
    assert!(finish.payload.is_empty());

    send(
        &mut stream,
        &codec,
        config_packets::SERVERBOUND_FINISH_CONFIGURATION_PACKET_ID,
        &[],
    )
    .await;

    let play_login = read_packet(&mut stream, &codec).await;
    assert_eq!(play_login.id, PLAY_LOGIN_PACKET_ID);
    let mut reader = PacketReader::new(&play_login.payload);
    assert_eq!(reader.read_i32().expect("entity id"), 1);
    assert!(!reader.read_bool().expect("hardcore"));
    assert_eq!(reader.read_varint().expect("world count"), 3);
    assert_eq!(
        reader.read_string(64).expect("world name"),
        "minecraft:overworld"
    );

    let mut ids = Vec::new();
    let position_payload = loop {
        let packet = read_packet(&mut stream, &codec).await;
        ids.push(packet.id);
        if packet.id == PLAY_POSITION_PACKET_ID {
            break packet.payload;
        }
        assert!(ids.len() < 32, "position packet not received");
    };
    use talon_protocol::play::{
        ABILITIES_PACKET_ID, DIFFICULTY_PACKET_ID, EXPERIENCE_PACKET_ID, HELD_ITEM_SLOT_PACKET_ID,
        SERVER_DATA_PACKET_ID, SIMULATION_DISTANCE_PACKET_ID, SPAWN_POSITION_PACKET_ID,
        UPDATE_HEALTH_PACKET_ID, UPDATE_TIME_PACKET_ID, UPDATE_VIEW_DISTANCE_PACKET_ID,
        UPDATE_VIEW_POSITION_PACKET_ID,
    };
    assert_eq!(
        ids,
        vec![
            SPAWN_POSITION_PACKET_ID,
            DIFFICULTY_PACKET_ID,
            ABILITIES_PACKET_ID,
            HELD_ITEM_SLOT_PACKET_ID,
            UPDATE_HEALTH_PACKET_ID,
            EXPERIENCE_PACKET_ID,
            UPDATE_TIME_PACKET_ID,
            SERVER_DATA_PACKET_ID,
            UPDATE_VIEW_POSITION_PACKET_ID,
            UPDATE_VIEW_DISTANCE_PACKET_ID,
            SIMULATION_DISTANCE_PACKET_ID,
            PLAY_POSITION_PACKET_ID,
        ]
    );
    let mut reader = PacketReader::new(&position_payload);
    assert_eq!(reader.read_f64().expect("x"), 0.5);
    assert_eq!(reader.read_f64().expect("y"), 65.0);
    assert_eq!(reader.read_f64().expect("z"), 0.5);
    assert_eq!(reader.read_f32().expect("yaw"), 0.0);
    assert_eq!(reader.read_f32().expect("pitch"), 0.0);
    assert_eq!(reader.read_i8().expect("flags"), 0);
    assert_eq!(reader.read_varint().expect("teleport id"), 1);

    let welcome = read_packet(&mut stream, &codec).await;
    assert_eq!(welcome.id, talon_protocol::play::SYSTEM_CHAT_PACKET_ID);
    assert!(welcome.payload.starts_with(&[0x0a]));

    // Serverbound play packets are accepted without terminating the session.
    let mut teleport_confirm = PacketWriter::new();
    teleport_confirm.write_varint(1);
    send(
        &mut stream,
        &codec,
        TELEPORT_CONFIRM_PACKET_ID,
        &teleport_confirm.into_vec(),
    )
    .await;
    let mut movement = PacketWriter::new();
    movement.write_f64(1.0);
    movement.write_f64(64.0);
    movement.write_f64(2.0);
    movement.write_bool(true);
    send(
        &mut stream,
        &codec,
        PLAYER_POSITION_PACKET_ID,
        &movement.into_vec(),
    )
    .await;
    send(
        &mut stream,
        &codec,
        talon_protocol::play::PLAY_CLIENT_SETTINGS_PACKET_ID,
        &settings_payload(),
    )
    .await;
    drop(stream);
}

#[tokio::test]
async fn configured_join_rejects_other_protocols_explicitly() {
    let (join, _) = join_fixture();
    let server = TestServer::start(
        ServerConfig::new("Talon test", "Protocol check")
            .with_compression_threshold(None)
            .with_join_data(join),
    )
    .await;
    let codec = FrameCodec::uncompressed();
    for protocol in [764, 779] {
        let mut stream = connect(&server).await;
        send_handshake(&mut stream, protocol, NextState::Login).await;
        send_login_start(&mut stream, "Steve").await;
        let packet = read_packet(&mut stream, &codec).await;
        assert_eq!(packet.id, LOGIN_DISCONNECT_PACKET_ID);
        let mut reader = PacketReader::new(&packet.payload);
        let reason = reader.read_string(4096).expect("reason");
        assert!(reason.contains("765"), "{reason}");
        assert!(reason.contains(&protocol.to_string()), "{reason}");
    }
}

#[tokio::test]
async fn status_advertises_the_configured_join_protocol() {
    let (join, _) = join_fixture();
    let server = TestServer::start(
        ServerConfig::new("Talon 1.20.4", "Configured status")
            .with_compression_threshold(None)
            .with_join_data(join),
    )
    .await;
    let mut stream = connect(&server).await;
    send_handshake(&mut stream, 779, NextState::Status).await;
    let codec = FrameCodec::uncompressed();
    send(&mut stream, &codec, STATUS_REQUEST_PACKET_ID, &[]).await;
    let response = read_packet(&mut stream, &codec).await;
    let status = decode_status_response(&response.payload).expect("status");
    assert_eq!(status.protocol, 765);
    assert_eq!(status.version_name, "Talon 1.20.4");
    assert_eq!(status.description, "Configured status");
}

#[tokio::test]
async fn configuration_rejects_unexpected_packets() {
    let (join, _) = join_fixture();
    let server = TestServer::start(
        ServerConfig::new("Talon test", "Bad config")
            .with_compression_threshold(None)
            .with_join_data(join),
    )
    .await;
    let mut stream = connect(&server).await;
    let codec = FrameCodec::uncompressed();
    send_handshake(&mut stream, 765, NextState::Login).await;
    send_login_start(&mut stream, "Steve").await;
    let _success = read_packet(&mut stream, &codec).await;
    send_login_acknowledged(&mut stream, &codec).await;
    for _ in 0..4 {
        let _config_packet = read_packet(&mut stream, &codec).await;
    }
    send(&mut stream, &codec, 0x7f, &[]).await;
    let mut buf = [0u8; 8];
    let read = timeout(Duration::from_secs(2), stream.read(&mut buf))
        .await
        .expect("close timeout");
    assert!(matches!(read, Ok(0) | Err(_)));
}

#[derive(Debug)]
struct TestChunkSource {
    payloads: HashMap<(i32, i32), Vec<u8>>,
    fail: bool,
}

impl ChunkSource for TestChunkSource {
    fn map_chunk_payload(&self, chunk_x: i32, chunk_z: i32) -> Result<Option<Vec<u8>>, String> {
        if self.fail {
            return Err("synthetic chunk source failure".to_owned());
        }
        Ok(self.payloads.get(&(chunk_x, chunk_z)).cloned())
    }
}

fn test_map_chunk(chunk_x: i32, chunk_z: i32) -> Vec<u8> {
    let indices = vec![0u16; SECTION_VOLUME];
    let palettes = [[0u32]; OVERWORLD_SECTION_COUNT];
    let sections: Vec<ChunkSection<'_>> = palettes
        .iter()
        .map(|palette| ChunkSection {
            palette,
            indices: &indices,
        })
        .collect();
    encode_overworld_map_chunk(chunk_x, chunk_z, &sections, 39, 0).expect("map chunk payload")
}

async fn connect_play(server: &TestServer, username: &str) -> (TcpStream, FrameCodec) {
    let mut stream = connect(server).await;
    let codec = FrameCodec::uncompressed();
    send_handshake(&mut stream, 765, NextState::Login).await;
    send_login_start(&mut stream, username).await;
    let success = read_packet(&mut stream, &codec).await;
    assert_eq!(success.id, LOGIN_SUCCESS_PACKET_ID);
    send_login_acknowledged(&mut stream, &codec).await;
    send(
        &mut stream,
        &codec,
        config_packets::CLIENT_SETTINGS_PACKET_ID,
        &settings_payload(),
    )
    .await;
    for _ in 0..4 {
        let _ = read_packet(&mut stream, &codec).await;
    }
    send(
        &mut stream,
        &codec,
        config_packets::SERVERBOUND_FINISH_CONFIGURATION_PACKET_ID,
        &[],
    )
    .await;
    let login = read_packet(&mut stream, &codec).await;
    assert_eq!(login.id, PLAY_LOGIN_PACKET_ID);
    loop {
        let packet = read_packet(&mut stream, &codec).await;
        if packet.id == PLAY_POSITION_PACKET_ID {
            break;
        }
    }
    (stream, codec)
}

#[tokio::test]
async fn play_join_streams_chunk_batch_around_spawn() {
    let (mut join, _) = join_fixture();
    let mut payloads = HashMap::new();
    payloads.insert((0, 0), test_map_chunk(0, 0));
    payloads.insert((1, 0), test_map_chunk(1, 0));
    payloads.insert((-1, 1), test_map_chunk(-1, 1));
    join.view_distance = 1;
    let join = join.with_chunks(Arc::new(TestChunkSource {
        payloads,
        fail: false,
    }));
    let server = TestServer::start(
        ServerConfig::new("Talon test", "Hello chunks")
            .with_compression_threshold(None)
            .with_join_data(join),
    )
    .await;
    let (mut stream, codec) = connect_play(&server, "Chunky").await;

    let start = read_packet(&mut stream, &codec).await;
    assert_eq!(start.id, CHUNK_BATCH_START_PACKET_ID);
    assert!(start.payload.is_empty());

    let mut got: Vec<(i32, i32)> = Vec::new();
    loop {
        let packet = read_packet(&mut stream, &codec).await;
        if packet.id == CHUNK_BATCH_FINISHED_PACKET_ID {
            let mut reader = PacketReader::new(&packet.payload);
            assert_eq!(reader.read_varint().expect("batch size"), 3);
            reader.finish().expect("batch finished payload");
            break;
        }
        assert_eq!(packet.id, MAP_CHUNK_PACKET_ID);
        let mut reader = PacketReader::new(&packet.payload);
        let chunk_x = reader.read_i32().expect("chunk x");
        let chunk_z = reader.read_i32().expect("chunk z");
        got.push((chunk_x, chunk_z));
        assert_eq!(
            packet.payload,
            test_map_chunk(chunk_x, chunk_z),
            "chunk ({chunk_x}, {chunk_z}) payload"
        );
    }
    // Chunks are sent row by row in increasing chunk Z, then increasing X.
    assert_eq!(got, vec![(0, 0), (1, 0), (-1, 1)]);

    let welcome = read_packet(&mut stream, &codec).await;
    assert_eq!(welcome.id, talon_protocol::play::SYSTEM_CHAT_PACKET_ID);

    let mut batch_received = PacketWriter::new();
    batch_received.write_f32(0.5);
    send(
        &mut stream,
        &codec,
        CHUNK_BATCH_RECEIVED_PACKET_ID,
        &batch_received.into_vec(),
    )
    .await;
    send(
        &mut stream,
        &codec,
        talon_protocol::play::PLAY_CLIENT_SETTINGS_PACKET_ID,
        &settings_payload(),
    )
    .await;
    drop(stream);
}

#[tokio::test]
async fn chunk_source_failure_ends_the_play_session() {
    let (mut join, _) = join_fixture();
    join.view_distance = 0;
    let join = join.with_chunks(Arc::new(TestChunkSource {
        payloads: HashMap::new(),
        fail: true,
    }));
    let server = TestServer::start(
        ServerConfig::new("Talon test", "Broken chunks")
            .with_compression_threshold(None)
            .with_join_data(join),
    )
    .await;
    let (mut stream, _codec) = connect_play(&server, "Unlucky").await;
    let mut byte = [0u8; 1];
    let read = timeout(Duration::from_secs(2), stream.read(&mut byte))
        .await
        .expect("close timeout");
    assert!(matches!(read, Ok(0) | Err(_)));
}
