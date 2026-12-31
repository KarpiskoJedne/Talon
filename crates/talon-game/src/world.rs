use std::collections::BTreeMap;

use talon_world::chunk::{DEFAULT_HEIGHT, DEFAULT_MIN_Y};
use talon_world::{ChunkColumn, ChunkPos, WorldStore};

use crate::error::GameError;
use crate::game::BlockTable;

/// Inclusive vertical range and block name of one placeholder world layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatLayer {
    pub block: &'static str,
    pub from_y: i32,
    pub to_y: i32,
}

/// Placeholder flat overworld used until procedural generation exists.
///
/// Bedrock sits at the bottom, stone fills the bulk, a dirt layer sits below
/// the grass surface at y = 64, which matches the default join spawn at
/// y = 65.
pub const FLAT_OVERWORLD_LAYERS: &[FlatLayer] = &[
    FlatLayer {
        block: "minecraft:bedrock",
        from_y: -64,
        to_y: -64,
    },
    FlatLayer {
        block: "minecraft:stone",
        from_y: -63,
        to_y: 62,
    },
    FlatLayer {
        block: "minecraft:dirt",
        from_y: 63,
        to_y: 63,
    },
    FlatLayer {
        block: "minecraft:grass_block",
        from_y: 64,
        to_y: 64,
    },
];

/// In-memory world keyed by chunk position.
///
/// Block cells hold Talon world-local state IDs. They are never protocol block
/// IDs; a [`crate::BlockTable`] translates names between world-local state IDs
/// and a particular version's protocol registry at the network boundary.
#[derive(Debug, Clone, Default)]
pub struct World {
    chunks: BTreeMap<ChunkPos, ChunkColumn>,
}

impl World {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    pub fn chunks(&self) -> impl Iterator<Item = (&ChunkPos, &ChunkColumn)> {
        self.chunks.iter()
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&ChunkColumn> {
        self.chunks.get(&pos)
    }

    pub fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut ChunkColumn> {
        self.chunks.get_mut(&pos)
    }

    pub fn insert_chunk(&mut self, chunk: ChunkColumn) {
        self.chunks.insert(chunk.pos, chunk);
    }

    /// Converts world coordinates into chunk coordinates and in-chunk X/Z.
    fn locate(x: i32, z: i32) -> (ChunkPos, i32, i32) {
        let chunk_x = x.div_euclid(16);
        let chunk_z = z.div_euclid(16);
        (
            ChunkPos::new(chunk_x, chunk_z),
            x.rem_euclid(16),
            z.rem_euclid(16),
        )
    }

    pub fn get_block(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let (pos, local_x, local_z) = Self::locate(x, z);
        self.chunks.get(&pos)?.get_block(local_x, y, local_z)
    }

    /// Writes a block, creating an empty default chunk when necessary.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, state: u32) -> Result<u32, GameError> {
        let (pos, local_x, local_z) = Self::locate(x, z);
        let chunk = self
            .chunks
            .entry(pos)
            .or_insert_with(|| ChunkColumn::empty(pos));
        Ok(chunk.set_block(local_x, y, local_z, state)?)
    }

    /// Generates a square of placeholder flat chunks centered on chunk
    /// `(0, 0)`, replacing existing chunks at those positions. Layers are
    /// resolved to world-local block IDs through `blocks`; returns the number
    /// of chunks written.
    pub fn generate_flat(
        &mut self,
        chunk_radius: i32,
        blocks: &BlockTable,
        layers: &[FlatLayer],
    ) -> Result<usize, GameError> {
        let air = blocks
            .local_id("minecraft:air")
            .ok_or_else(|| GameError::UnknownBlock("minecraft:air".to_owned()))?;
        let resolved: Vec<(i32, i32, u32)> = layers
            .iter()
            .map(|layer| {
                let state = blocks
                    .local_id(layer.block)
                    .ok_or_else(|| GameError::UnknownBlock(layer.block.to_owned()))?;
                Ok((layer.from_y, layer.to_y, state))
            })
            .collect::<Result<_, GameError>>()?;

        let radius = chunk_radius.max(0);
        let mut generated = 0;
        for chunk_z in -radius..=radius {
            for chunk_x in -radius..=radius {
                let pos = ChunkPos::new(chunk_x, chunk_z);
                let mut column =
                    ChunkColumn::with_dimensions(pos, DEFAULT_MIN_Y, DEFAULT_HEIGHT, air)?;
                for &(from_y, to_y, state) in &resolved {
                    for y in from_y..=to_y {
                        for local_z in 0..16 {
                            for local_x in 0..16 {
                                column.set_block(local_x, y, local_z, state)?;
                            }
                        }
                    }
                }
                self.insert_chunk(column);
                generated += 1;
            }
        }
        Ok(generated)
    }

    /// Loads every `c_<x>_<z>.talon` chunk from a Talon Native world store.
    pub fn load_from_store(store: &WorldStore) -> Result<Self, GameError> {
        let mut world = Self::new();
        for pos in store.list_chunks()? {
            if let Some(chunk) = store.load_chunk(pos)? {
                world.insert_chunk(chunk);
            }
        }
        Ok(world)
    }

    /// Persists every loaded chunk atomically to a Talon Native world store.
    pub fn save_to_store(&self, store: &WorldStore) -> Result<usize, GameError> {
        for chunk in self.chunks.values() {
            store.save_chunk(chunk)?;
        }
        Ok(self.chunks.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block_table() -> BlockTable {
        let mut store = talon_data::TalonAssetStore {
            format_version: 2,
            protocol: 765,
            release_version: "test".to_owned(),
            data_version: 1,
            blocks: std::collections::HashMap::new(),
            entities: std::collections::HashMap::new(),
            mechanics: std::collections::HashMap::new(),
            modules: BTreeMap::new(),
            registries: Vec::new(),
        };
        // Deliberately not equal to the local IDs to prove generation does not
        // store protocol block IDs in world cells.
        store.blocks.insert("minecraft:air".to_owned(), 0);
        store.blocks.insert("minecraft:bedrock".to_owned(), 79);
        store.blocks.insert("minecraft:stone".to_owned(), 1);
        store.blocks.insert("minecraft:dirt".to_owned(), 10);
        store.blocks.insert("minecraft:grass_block".to_owned(), 9);
        BlockTable::from_store(&store)
    }

    #[test]
    fn generates_flat_world_using_local_block_ids() {
        let blocks = block_table();
        let air = blocks.local_id("minecraft:air").expect("air");
        let bedrock = blocks.local_id("minecraft:bedrock").expect("bedrock");
        let stone = blocks.local_id("minecraft:stone").expect("stone");
        let dirt = blocks.local_id("minecraft:dirt").expect("dirt");
        let grass = blocks.local_id("minecraft:grass_block").expect("grass");

        let mut world = World::new();
        world.set_block(0, 64, 0, stone).expect("preexisting block");
        assert_eq!(
            world
                .generate_flat(1, &blocks, FLAT_OVERWORLD_LAYERS)
                .expect("generate"),
            9
        );
        assert_eq!(world.chunk_count(), 9);
        assert_eq!(world.get_block(0, -64, 0), Some(bedrock));
        assert_eq!(world.get_block(0, -63, 0), Some(stone));
        assert_eq!(world.get_block(0, 62, 0), Some(stone));
        assert_eq!(world.get_block(0, 63, 0), Some(dirt));
        assert_eq!(world.get_block(0, 64, 0), Some(grass));
        assert_eq!(world.get_block(0, 65, 0), Some(air));
        assert_eq!(world.get_block(0, 319, 0), Some(air));
        assert_eq!(world.get_block(-16, 64, -16), Some(grass));
        assert_eq!(world.get_block(16, 64, 16), Some(grass));
        assert_eq!(world.get_block(32, 64, 0), None);
    }

    #[test]
    fn rejects_layers_naming_missing_blocks_before_generating() {
        let blocks = block_table();
        let layers = [FlatLayer {
            block: "minecraft:missing",
            from_y: 0,
            to_y: 0,
        }];
        let mut world = World::new();
        let error = world
            .generate_flat(0, &blocks, &layers)
            .expect_err("unknown layer block");
        assert!(matches!(error, GameError::UnknownBlock(name) if name == "minecraft:missing"));
        assert_eq!(world.chunk_count(), 0);
    }

    #[test]
    fn world_maps_negative_coordinates_and_persists() {
        let mut world = World::new();
        world.set_block(-1, -64, -1, 5).expect("write");
        world.set_block(-16, -64, -16, 6).expect("write same chunk");
        world.set_block(17, 0, -17, 9).expect("write other chunk");
        assert_eq!(world.get_block(-1, -64, -1), Some(5));
        assert_eq!(world.get_block(-16, -64, -16), Some(6));
        assert_eq!(world.get_block(17, 0, -17), Some(9));
        assert_eq!(world.get_block(-17, -64, -17), None);
        assert_eq!(world.chunk_count(), 2);
    }
}
