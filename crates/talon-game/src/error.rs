use talon_core::module::ModuleError;
use talon_core::protocol::ProtocolVersion;
use talon_world::ChunkError;

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error("pack protocol {pack} does not match requested protocol {requested}")]
    ProtocolMismatch {
        pack: ProtocolVersion,
        requested: ProtocolVersion,
    },
    #[error("module error: {0}")]
    Module(#[from] ModuleError),
    #[error("unknown entity {0}")]
    UnknownEntity(u64),
    #[error("module {0} is not enabled or not available")]
    ModuleDisabled(String),
    #[error("mob module {0} is not present in this data pack")]
    UnknownMob(String),
    #[error("player {0} is already online")]
    PlayerAlreadyOnline(String),
    #[error("player {0} is not online")]
    UnknownPlayer(u64),
    #[error("block {0} is not present in this data pack")]
    UnknownBlock(String),
    #[error("chunk error: {0}")]
    Chunk(#[from] ChunkError),
    #[error("world I/O error: {0}")]
    Io(#[from] std::io::Error),
}
