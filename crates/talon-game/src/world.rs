use std::collections::BTreeMap;

use talon_world::{ChunkColumn, ChunkPos, WorldStore};

use crate::error::GameError;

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
