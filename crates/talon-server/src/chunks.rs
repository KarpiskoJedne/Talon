//! Encodes the server's in-memory world chunks as 1.20.4 `map_chunk`
//! payloads for the network layer.
//!
//! The encoder is the boundary where Talon world-local block state IDs are
//! translated to protocol block-state IDs through the loaded data pack. It is
//! intentionally version-specific: only overworld columns with the 1.20.4
//! dimensions can be encoded until other version boundaries exist.

use std::collections::HashMap;

use talon_data::TalonAssetStore;
use talon_game::Game;
use talon_net::ChunkSource;
use talon_protocol::chunk::{
    encode_overworld_map_chunk, ChunkSection, OVERWORLD_MIN_Y, OVERWORLD_SECTION_COUNT,
};

/// Biome assigned to every generated placeholder chunk.
const OVERWORLD_BIOME: &str = "minecraft:plains";

/// Pre-encoded chunk payloads keyed by chunk coordinates.
///
/// Talon currently generates a static placeholder flat world at startup and
/// has no block updates in play yet, so encoding the chunks once keeps the
/// synchronous [`ChunkSource`] contract free of game-state locking. When live
/// world edits arrive, replace this with a source that reads the shared game
/// state.
#[derive(Debug, Default)]
pub(crate) struct EncodedChunks {
    payloads: HashMap<(i32, i32), Vec<u8>>,
}

impl ChunkSource for EncodedChunks {
    fn map_chunk_payload(&self, chunk_x: i32, chunk_z: i32) -> Result<Option<Vec<u8>>, String> {
        Ok(self.payloads.get(&(chunk_x, chunk_z)).cloned())
    }
}

/// Encodes every chunk in `game`'s world for the 1.20.4 play protocol.
///
/// Fails explicitly when the pack lacks the block states or biome registry
/// needed for the protocol encoding, or when a chunk does not have overworld
/// dimensions.
pub(crate) fn encode_world_chunks(
    game: &Game,
    store: &TalonAssetStore,
) -> Result<EncodedChunks, String> {
    let blocks = game.blocks();
    let air_local = blocks
        .local_id("minecraft:air")
        .ok_or_else(|| "data pack has no minecraft:air block".to_owned())?;
    let air_state = blocks
        .protocol_id(store, air_local)
        .ok_or_else(|| "data pack has no protocol block ID for minecraft:air".to_owned())?;

    let biome_registry = store
        .registry("minecraft:worldgen/biome")
        .ok_or_else(|| "data pack has no minecraft:worldgen/biome registry".to_owned())?;
    let biome_id = biome_registry
        .id_of(OVERWORLD_BIOME)
        .ok_or_else(|| format!("biome registry has no {OVERWORLD_BIOME} entry"))?;
    let biome_id = u32::try_from(biome_id)
        .map_err(|_| format!("biome registry ID {biome_id} for {OVERWORLD_BIOME} is negative"))?;

    let mut payloads = HashMap::with_capacity(game.world().chunk_count());
    for (pos, column) in game.world().chunks() {
        if column.min_y != OVERWORLD_MIN_Y || column.sections().len() != OVERWORLD_SECTION_COUNT {
            return Err(format!(
                "chunk ({}, {}) has min Y {} and {} sections; 1.20.4 overworld requires min Y {OVERWORLD_MIN_Y} and {OVERWORLD_SECTION_COUNT} sections",
                pos.x,
                pos.z,
                column.min_y,
                column.sections().len()
            ));
        }

        let mut palettes: Vec<Vec<u32>> = Vec::with_capacity(column.sections().len());
        for section in column.sections() {
            let palette: Vec<u32> = section
                .palette()
                .iter()
                .map(|&local| {
                    blocks.protocol_id(store, local).ok_or_else(|| {
                        format!(
                            "chunk ({}, {}) references block state {local} with no protocol block ID",
                            pos.x, pos.z
                        )
                    })
                })
                .collect::<Result<_, _>>()?;
            palettes.push(palette);
        }

        let sections: Vec<ChunkSection<'_>> = palettes
            .iter()
            .zip(column.sections())
            .map(|(palette, section)| ChunkSection {
                palette,
                indices: section.indices(),
            })
            .collect();
        let payload = encode_overworld_map_chunk(pos.x, pos.z, &sections, biome_id, air_state)
            .map_err(|error| format!("failed to encode chunk ({}, {}): {error}", pos.x, pos.z))?;
        payloads.insert((pos.x, pos.z), payload);
    }
    Ok(EncodedChunks { payloads })
}

#[cfg(test)]
mod tests {
    use super::*;
    use talon_core::protocol::ProtocolVersion;

    const V765_FIXTURE: &[u8] = include_bytes!("../../talon-data/assets/v765.talon");

    fn fixture() -> (TalonAssetStore, ProtocolVersion) {
        let store = TalonAssetStore::from_bytes(V765_FIXTURE).expect("v765 fixture");
        let protocol = ProtocolVersion::new(765).expect("protocol");
        (store, protocol)
    }

    #[test]
    fn encodes_every_generated_chunk_with_its_coordinates() {
        let (store, protocol) = fixture();
        let mut game = Game::new(&store, protocol).expect("game");
        assert_eq!(game.generate_flat_world(1).expect("flat world"), 9);
        let chunks = encode_world_chunks(&game, &store).expect("encode chunks");
        assert_eq!(chunks.payloads.len(), 9);
        for chunk_z in -1..=1 {
            for chunk_x in -1..=1 {
                let payload = chunks
                    .map_chunk_payload(chunk_x, chunk_z)
                    .expect("source result")
                    .expect("chunk exists");
                let x = i32::from_be_bytes(payload[0..4].try_into().unwrap());
                let z = i32::from_be_bytes(payload[4..8].try_into().unwrap());
                assert_eq!((x, z), (chunk_x, chunk_z));
                // Heightmaps plus paletted sections make a flat chunk far
                // larger than the 8-byte header.
                assert!(payload.len() > 1_000);
            }
        }
        assert!(chunks
            .map_chunk_payload(99, 0)
            .expect("source result")
            .is_none());
    }

    #[test]
    fn rejects_packs_without_protocol_block_ids_or_biome_registry() {
        let (mut store, protocol) = fixture();
        let mut game = Game::new(&store, protocol).expect("game");
        game.generate_flat_world(0).expect("flat world");

        let mut missing_block = store.clone();
        missing_block.blocks.remove("minecraft:stone");
        let error = encode_world_chunks(&game, &missing_block).expect_err("missing stone");
        assert!(
            error.contains("minecraft:stone") || error.contains("no protocol block ID"),
            "{error}"
        );

        let mut missing_biome = store.clone();
        missing_biome
            .registries
            .retain(|registry| registry.name != "minecraft:worldgen/biome");
        let error = encode_world_chunks(&game, &missing_biome).expect_err("missing biome registry");
        assert!(error.contains("minecraft:worldgen/biome"), "{error}");

        store.blocks.remove("minecraft:air");
        let error = encode_world_chunks(&game, &store).expect_err("missing air");
        assert!(error.contains("minecraft:air"), "{error}");
    }
}
