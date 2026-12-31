use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value;
use talon_core::module::ModuleId;
use talon_game::Game;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::OwnedWriteHalf;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{broadcast, Mutex};
use tracing::{debug, warn};

use crate::protocol::{encode_line, ClientMessage, ControlEvent, ServerMessage, PROTOCOL_VERSION};

pub type SharedGame = Arc<Mutex<Game>>;
pub type EventSender = broadcast::Sender<ControlEvent>;

/// Accepts sidecar connections indefinitely. Each connection runs in its own
/// task; disconnecting one sidecar leaves the shared game state untouched.
pub async fn serve(
    listener: UnixListener,
    game: SharedGame,
    events: EventSender,
    server_version: impl Into<String>,
) {
    let server_version: Arc<str> = Arc::from(server_version.into().into_boxed_str());
    loop {
        match listener.accept().await {
            Ok((stream, _address)) => {
                let game = Arc::clone(&game);
                let receiver = events.subscribe();
                let version = Arc::clone(&server_version);
                tokio::spawn(async move {
                    handle_connection(stream, game, receiver, version).await;
                });
            }
            Err(error) => {
                warn!(%error, "control socket accept failed");
                break;
            }
        }
    }
}

async fn handle_connection(
    stream: UnixStream,
    game: SharedGame,
    mut events: broadcast::Receiver<ControlEvent>,
    server_version: Arc<str>,
) {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut subscription: HashSet<String> = HashSet::new();
    let mut line = String::new();

    loop {
        line.clear();
        tokio::select! {
            result = reader.read_line(&mut line) => {
                match result {
                    Ok(0) => break,
                    Ok(_) => {
                        let trimmed = line.trim_end_matches(['\r', '\n']);
                        if trimmed.is_empty() {
                            continue;
                        }
                        if !handle_line(trimmed, &game, &server_version, &mut subscription, &mut write_half).await {
                            break;
                        }
                    }
                    Err(error) => {
                        debug!(%error, "control connection read failed");
                        break;
                    }
                }
            }
            event = events.recv() => {
                match event {
                    Ok(event) if subscription.contains(&event.name) => {
                        let message = ServerMessage::Event {
                            protocol: PROTOCOL_VERSION,
                            name: event.name,
                            data: event.data,
                        };
                        if write_message(&mut write_half, &message).await.is_err() {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        let message = ServerMessage::error(format!(
                            "event stream lagged by {skipped} messages"
                        ));
                        if write_message(&mut write_half, &message).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

/// Returns `false` when the connection should be closed after this line.
async fn handle_line(
    line: &str,
    game: &SharedGame,
    server_version: &str,
    subscription: &mut HashSet<String>,
    write_half: &mut OwnedWriteHalf,
) -> bool {
    let value: Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            let message = ServerMessage::error(format!("malformed JSON: {error}"));
            return write_message(write_half, &message).await.is_ok();
        }
    };

    match value.get("protocol").and_then(Value::as_u64) {
        Some(version) if version == u64::from(PROTOCOL_VERSION) => {}
        Some(version) => {
            let message =
                ServerMessage::error(format!("unsupported control protocol version {version}"));
            let _ = write_message(write_half, &message).await;
            return false;
        }
        None => {
            let message = ServerMessage::error("missing control protocol version");
            let _ = write_message(write_half, &message).await;
            return false;
        }
    }

    let request: ClientMessage = match serde_json::from_value(value) {
        Ok(request) => request,
        Err(error) => {
            let message = ServerMessage::error(format!("invalid control message: {error}"));
            return write_message(write_half, &message).await.is_ok();
        }
    };

    let response = match request {
        ClientMessage::Hello { client, .. } => {
            debug!(%client, "control hello");
            let game = game.lock().await;
            hello_ack(&game, server_version)
        }
        ClientMessage::Apply {
            request_id,
            live,
            modules,
            ..
        } => {
            let mut game = game.lock().await;
            match game.apply_modules(&modules, live) {
                Ok(transition) => ServerMessage::ApplyResult {
                    protocol: PROTOCOL_VERSION,
                    request_id,
                    ok: true,
                    changed: strings_from_ids(&transition.changed),
                    enabled: strings_from_ids(
                        &transition.after.enabled.iter().cloned().collect::<Vec<_>>(),
                    ),
                    error: None,
                },
                Err(error) => ServerMessage::ApplyResult {
                    protocol: PROTOCOL_VERSION,
                    request_id,
                    ok: false,
                    changed: Vec::new(),
                    enabled: strings_from_ids(
                        &game
                            .module_state()
                            .enabled
                            .iter()
                            .cloned()
                            .collect::<Vec<_>>(),
                    ),
                    error: Some(error.to_string()),
                },
            }
        }
        ClientMessage::Subscribe { events, .. } => {
            *subscription = events.into_iter().collect();
            ServerMessage::SubscribeAck {
                protocol: PROTOCOL_VERSION,
                events: subscription.iter().cloned().collect(),
            }
        }
    };

    write_message(write_half, &response).await.is_ok()
}

fn hello_ack(game: &Game, server_version: &str) -> ServerMessage {
    let state = game.module_state();
    ServerMessage::hello_ack(
        server_version,
        strings_from_ids(&state.enabled.iter().cloned().collect::<Vec<_>>()),
        strings_from_ids(&state.auto_enabled.iter().cloned().collect::<Vec<_>>()),
    )
}

fn strings_from_ids(ids: &[ModuleId]) -> Vec<String> {
    ids.iter().map(ToString::to_string).collect()
}

async fn write_message(
    write_half: &mut OwnedWriteHalf,
    message: &ServerMessage,
) -> std::io::Result<()> {
    let line = encode_line(message).map_err(|error| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("failed to encode control message: {error}"),
        )
    })?;
    write_half.write_all(line.as_bytes()).await?;
    write_half.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashMap};
    use std::time::Duration;

    use serde_json::json;
    use talon_core::module::{ModuleDescriptor, ModuleKind};
    use talon_core::protocol::ProtocolVersion;
    use talon_data::TalonAssetStore;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::UnixStream;
    use tokio::time::{sleep, timeout};

    fn test_game() -> Game {
        let mut store = TalonAssetStore {
            format_version: 2,
            protocol: 765,
            release_version: "test".to_owned(),
            data_version: 1,
            blocks: HashMap::new(),
            entities: HashMap::new(),
            mechanics: HashMap::new(),
            modules: BTreeMap::new(),
            registries: Vec::new(),
        };
        let mut gravity = ModuleDescriptor::new(
            "mechanic:gravity".parse().expect("id"),
            ModuleKind::Mechanic,
            "Gravity",
        );
        gravity.live_toggle = true;
        gravity.config_schema = json!({
            "type": "object",
            "properties": { "multiplier": { "type": "number", "default": 0.08 } }
        });
        let mut zombie =
            ModuleDescriptor::new("mob:zombie".parse().expect("id"), ModuleKind::Mob, "Zombie");
        zombie.live_toggle = false;
        store.modules.insert(gravity.id.clone(), gravity);
        store.modules.insert(zombie.id.clone(), zombie);
        Game::new(&store, ProtocolVersion::new(765).expect("protocol")).expect("game")
    }

    struct Harness {
        path: std::path::PathBuf,
        game: SharedGame,
        events: EventSender,
        _task: tokio::task::JoinHandle<()>,
        _dir: std::path::PathBuf,
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::remove_dir_all(&self._dir);
        }
    }

    async fn start() -> Harness {
        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "talon-control-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("control.sock");
        let listener = UnixListener::bind(&path).expect("bind");
        let game = Arc::new(Mutex::new(test_game()));
        let (events, _) = broadcast::channel(16);
        let task = tokio::spawn(serve(listener, Arc::clone(&game), events.clone(), "0.1.0"));
        Harness {
            path,
            game,
            events,
            _task: task,
            _dir: dir,
        }
    }

    struct Client {
        reader: BufReader<tokio::net::unix::OwnedReadHalf>,
        writer: tokio::net::unix::OwnedWriteHalf,
    }

    impl Client {
        async fn connect(path: &std::path::Path) -> Self {
            let stream = UnixStream::connect(path).await.expect("connect");
            let (read, write) = stream.into_split();
            Self {
                reader: BufReader::new(read),
                writer: write,
            }
        }

        async fn send(&mut self, value: Value) {
            let mut line = serde_json::to_string(&value).expect("json");
            line.push('\n');
            self.writer.write_all(line.as_bytes()).await.expect("write");
            self.writer.flush().await.expect("flush");
        }

        async fn recv(&mut self) -> Value {
            let mut line = String::new();
            let read = timeout(Duration::from_secs(2), self.reader.read_line(&mut line))
                .await
                .expect("response timeout")
                .expect("read");
            assert!(read > 0, "connection closed while waiting for response");
            serde_json::from_str(&line).expect("json response")
        }
    }

    #[tokio::test]
    async fn hello_and_atomic_apply() {
        let harness = start().await;
        let mut client = Client::connect(&harness.path).await;

        client
            .send(json!({"protocol": 1, "type": "hello", "client": "test"}))
            .await;
        let hello = client.recv().await;
        assert_eq!(hello["type"], "hello_ack");
        assert_eq!(hello["server_version"], "0.1.0");
        assert!(hello["enabled"]
            .as_array()
            .expect("enabled")
            .contains(&json!("mechanic:gravity")));

        client
            .send(json!({
                "protocol": 1,
                "type": "apply",
                "request_id": "req-1",
                "live": true,
                "modules": [{"id": "mob:zombie", "enabled": false}]
            }))
            .await;
        let failed = client.recv().await;
        assert_eq!(failed["type"], "apply_result");
        assert_eq!(failed["request_id"], "req-1");
        assert_eq!(failed["ok"], false);
        assert_eq!(failed["changed"], json!([]));
        assert!(failed["error"].as_str().expect("error").contains("live"));

        client
            .send(json!({
                "protocol": 1,
                "type": "apply",
                "request_id": "req-2",
                "modules": [{"id": "mob:zombie", "enabled": false}]
            }))
            .await;
        let applied = client.recv().await;
        assert_eq!(applied["ok"], true);
        assert_eq!(applied["changed"], json!(["mob:zombie"]));
        assert!(!applied["enabled"]
            .as_array()
            .expect("enabled")
            .contains(&json!("mob:zombie")));

        client
            .send(json!({
                "protocol": 1,
                "type": "apply",
                "request_id": "req-3",
                "live": true,
                "modules": [{
                    "id": "mechanic:gravity",
                    "enabled": true,
                    "config": {"multiplier": 0.04}
                }]
            }))
            .await;
        let config = client.recv().await;
        assert_eq!(config["ok"], true);
        assert_eq!(config["changed"], json!(["mechanic:gravity"]));
    }

    #[tokio::test]
    async fn disconnect_keeps_last_accepted_state() {
        let harness = start().await;
        let mut first = Client::connect(&harness.path).await;
        first
            .send(json!({
                "protocol": 1,
                "type": "apply",
                "request_id": "disable",
                "modules": [{"id": "mob:zombie", "enabled": false}]
            }))
            .await;
        assert_eq!(first.recv().await["ok"], true);
        drop(first);
        sleep(Duration::from_millis(20)).await;

        let mut second = Client::connect(&harness.path).await;
        second
            .send(json!({"protocol": 1, "type": "hello", "client": "second"}))
            .await;
        let hello = second.recv().await;
        assert!(!hello["enabled"]
            .as_array()
            .expect("enabled")
            .contains(&json!("mob:zombie")));
        assert!(!harness
            .game
            .lock()
            .await
            .is_module_enabled(&"mob:zombie".parse().expect("id")));
    }

    #[tokio::test]
    async fn protocol_and_json_errors_are_reported() {
        let harness = start().await;
        let mut client = Client::connect(&harness.path).await;
        client.send(json!({"protocol": 2, "type": "hello"})).await;
        let error = client.recv().await;
        assert_eq!(error["type"], "error");
        assert!(error["error"].as_str().expect("error").contains("version"));

        let mut client = Client::connect(&harness.path).await;
        client
            .writer
            .write_all(b"{not json}\n")
            .await
            .expect("write");
        client.writer.flush().await.expect("flush");
        let error = client.recv().await;
        assert_eq!(error["type"], "error");
        assert!(error["error"].as_str().expect("error").contains("JSON"));

        client.send(json!({"protocol": 1, "type": "nope"})).await;
        let error = client.recv().await;
        assert_eq!(error["type"], "error");
    }

    #[tokio::test]
    async fn subscribe_pushes_filtered_events() {
        let harness = start().await;
        let mut client = Client::connect(&harness.path).await;
        client
            .send(json!({"protocol": 1, "type": "subscribe", "events": ["player_join"]}))
            .await;
        let ack = client.recv().await;
        assert_eq!(ack["type"], "subscribe_ack");
        assert_eq!(ack["events"], json!(["player_join"]));

        let _ = harness.events.send(ControlEvent {
            name: "player_join".to_owned(),
            data: json!({"player": "Steve"}),
        });
        let _ = harness.events.send(ControlEvent {
            name: "ignored".to_owned(),
            data: json!(null),
        });
        let event = client.recv().await;
        assert_eq!(event["type"], "event");
        assert_eq!(event["name"], "player_join");
        assert_eq!(event["data"]["player"], "Steve");
    }
}
