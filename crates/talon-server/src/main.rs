#![forbid(unsafe_code)]

mod chunks;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use talon_control::EventSender;
use talon_data::TalonAssetStore;
use talon_game::Game;
use talon_net::{serve as serve_tcp, JoinData, ServerConfig};
use talon_protocol::configuration::encode_registry_data;
use tokio::net::{TcpListener, UnixListener};
use tokio::sync::{broadcast, Mutex};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

const EMBEDDED_PACK: &[u8] = include_bytes!("../../talon-data/assets/v765.talon");
const PLAY_PROTOCOL: u32 = 765;
const DEFAULT_BIND_ADDR: &str = "0.0.0.0:25565";
/// View distance and radius of the placeholder flat world generated around
/// spawn at startup.
const VIEW_DISTANCE: i32 = 8;

#[tokio::main]
async fn main() {
    init_tracing();

    if let Err(error) = run().await {
        error!(error = %error, "Talon server exited with an error");
        std::process::exit(1);
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("talon=info,talon_net=info,talon_control=info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

/// Human-readable pack version name used in startup error messages.
fn pack_version_name(store: &TalonAssetStore) -> String {
    if store.release_version.is_empty() {
        format!("Talon {}", env!("CARGO_PKG_VERSION"))
    } else {
        store.release_version.clone()
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let store = load_asset_store()?;
    let protocol = store.protocol_version();
    if !protocol.is_supported() {
        return Err(format!(
            "loaded pack {} (protocol {}) is older than the minimum supported protocol (1.9 / 107)",
            pack_version_name(&store),
            protocol.get()
        )
        .into());
    }
    if protocol.get() != PLAY_PROTOCOL {
        return Err(format!(
            "loaded pack {} (protocol {}) is not supported by the play pipeline yet (requires 1.20.4 / protocol {PLAY_PROTOCOL})",
            pack_version_name(&store),
            protocol.get()
        )
        .into());
    }
    if store.registries.is_empty() {
        return Err(format!(
            "loaded pack format {} has no registry codec; play join requires a v3 .talon pack",
            store.format_version
        )
        .into());
    }
    let registry_codec = encode_registry_data(&store.registries)
        .map_err(|error| format!("failed to assemble registry codec: {error}"))?;

    info!(
        format_version = store.format_version,
        protocol = protocol.get(),
        release = %store.release_version,
        blocks = store.blocks.len(),
        entities = store.entities.len(),
        mechanics = store.mechanics.len(),
        modules = store.modules.len(),
        registries = store.registries.len(),
        registry_codec_bytes = registry_codec.len(),
        "Loaded Talon data pack"
    );

    let mut game = Game::new(&store, protocol)?;
    let generated_chunks = game.generate_flat_world(VIEW_DISTANCE)?;
    let encoded_chunks = chunks::encode_world_chunks(&game, &store)?;
    info!(
        chunks = generated_chunks,
        "Generated placeholder flat overworld"
    );
    let enabled_modules = game.module_state().enabled.len();
    let total_modules = store.modules.len();
    info!(
        enabled_modules,
        total_modules, "Resolved module defaults for pack protocol"
    );

    let bind_addr: SocketAddr = std::env::var("TALON_BIND_ADDR")
        .unwrap_or_else(|_| DEFAULT_BIND_ADDR.to_owned())
        .parse()
        .map_err(|error| format!("invalid TALON_BIND_ADDR: {error}"))?;

    let version_name = if store.release_version.is_empty() {
        format!("Talon {}", env!("CARGO_PKG_VERSION"))
    } else {
        format!(
            "Talon {} ({})",
            env!("CARGO_PKG_VERSION"),
            store.release_version
        )
    };
    let mut join = JoinData::overworld(protocol.get(), registry_codec);
    join.view_distance = VIEW_DISTANCE;
    join.simulation_distance = VIEW_DISTANCE;
    let config = ServerConfig::new(
        version_name,
        format!("Talon Minecraft Engine - protocol {}", protocol.get()),
    )
    .with_join_data(join.with_chunks(Arc::new(encoded_chunks)));

    let listener = TcpListener::bind(bind_addr).await?;
    info!(address = %bind_addr, "Talon TCP listener ready");

    let game = Arc::new(Mutex::new(game));
    let (events, _) = broadcast::channel::<talon_control::ControlEvent>(256);
    let control_cleanup = start_control_server(&game, events, env!("CARGO_PKG_VERSION"))?;

    let shutdown = tokio::signal::ctrl_c();
    tokio::pin!(shutdown);

    let result = tokio::select! {
        result = serve_tcp(listener, Arc::new(config)) => result.map_err(Into::into),
        _ = &mut shutdown => {
            info!("Shutdown signal received");
            Ok(())
        }
    };

    if let Some(path) = control_cleanup {
        let _ = std::fs::remove_file(path);
    }
    result
}

fn load_asset_store() -> Result<TalonAssetStore, Box<dyn std::error::Error>> {
    match std::env::var_os("TALON_ASSET_PATH") {
        Some(path) => {
            let path = PathBuf::from(path);
            let store = TalonAssetStore::load_from_file(&path)
                .map_err(|error| format!("failed to load {}: {error}", path.display()))?;
            info!(path = %path.display(), "Loaded asset pack from TALON_ASSET_PATH");
            Ok(store)
        }
        None => TalonAssetStore::from_bytes(EMBEDDED_PACK)
            .map_err(|error| format!("failed to parse embedded v765 pack: {error}").into()),
    }
}

fn start_control_server(
    game: &Arc<Mutex<Game>>,
    events: EventSender,
    server_version: &'static str,
) -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    let Some(path) = std::env::var_os("TALON_CONTROL_SOCKET").map(PathBuf::from) else {
        info!("Control socket disabled (set TALON_CONTROL_SOCKET to enable)");
        return Ok(None);
    };

    if path.exists() {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) => {
                return Err(format!(
                    "refusing to replace existing control socket path {}: {error}",
                    path.display()
                )
                .into())
            }
        }
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let listener = UnixListener::bind(&path)
        .map_err(|error| format!("failed to bind control socket {}: {error}", path.display()))?;
    let game = Arc::clone(game);
    tokio::spawn(async move {
        talon_control::serve(listener, game, events, server_version).await;
        warn!("Control socket listener stopped");
    });
    info!(path = %path.display(), "Control socket ready");
    Ok(Some(path))
}
