use serde::{Deserialize, Serialize};

pub const SECTION_VOLUME: usize = 4096;
pub const DEFAULT_MIN_Y: i32 = -64;
pub const DEFAULT_HEIGHT: u32 = 384;
const MAX_HEIGHT: u32 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChunkError {
    #[error("chunk height {height} must be a non-zero multiple of 16 and at most {maximum}")]
    InvalidHeight { height: u32, maximum: u32 },
    #[error("block coordinates ({x}, {y}, {z}) are outside this chunk")]
    OutOfBounds { x: i32, y: i32, z: i32 },
    #[error("palette must contain at least one entry")]
    EmptyPalette,
    #[error("paletted section must contain exactly {SECTION_VOLUME} indices, got {0}")]
    InvalidSectionLength(usize),
    #[error("palette index {index} is out of range for palette of length {palette_len}")]
    InvalidPaletteIndex { index: u16, palette_len: usize },
}

/// A 16×16×16 block-state section with an indexed palette.
///
/// Indices are stored as `u16` because a section has only 4096 cells; even a
/// fully unique section fits. Keeping one palette per section shrinks empty
/// and terrain sections while leaving block lookup O(1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PalettedSection {
    palette: Vec<u32>,
    indices: Vec<u16>,
}

impl Default for PalettedSection {
    fn default() -> Self {
        Self::new(0)
    }
}

impl PalettedSection {
    pub fn new(air_state: u32) -> Self {
        Self {
            palette: vec![air_state],
            indices: vec![0; SECTION_VOLUME],
        }
    }

    pub fn from_parts(palette: Vec<u32>, indices: Vec<u16>) -> Result<Self, ChunkError> {
        if palette.is_empty() {
            return Err(ChunkError::EmptyPalette);
        }
        if indices.len() != SECTION_VOLUME {
            return Err(ChunkError::InvalidSectionLength(indices.len()));
        }
        let palette_len = palette.len();
        if let Some(&index) = indices
            .iter()
            .find(|&&index| usize::from(index) >= palette_len)
        {
            return Err(ChunkError::InvalidPaletteIndex { index, palette_len });
        }
        Ok(Self { palette, indices })
    }

    pub fn palette(&self) -> &[u32] {
        &self.palette
    }

    pub fn indices(&self) -> &[u16] {
        &self.indices
    }

    const fn index(x: u8, y: u8, z: u8) -> usize {
        (y as usize) * 256 + (z as usize) * 16 + (x as usize)
    }

    /// Reads a local section coordinate; each axis must be 0..15.
    pub fn get_local(&self, x: u8, y: u8, z: u8) -> u32 {
        debug_assert!(x < 16 && y < 16 && z < 16);
        let palette_index = self.indices[Self::index(x, y, z)] as usize;
        self.palette[palette_index]
    }

    /// Writes a local section coordinate and returns the previous state.
    pub fn set_local(&mut self, x: u8, y: u8, z: u8, state: u32) -> u32 {
        debug_assert!(x < 16 && y < 16 && z < 16);
        let cell = Self::index(x, y, z);
        let old_index = self.indices[cell] as usize;
        let old_state = self.palette[old_index];
        if old_state == state {
            return old_state;
        }

        let new_index = match self.palette.iter().position(|&entry| entry == state) {
            Some(index) => index as u16,
            None => {
                let index = self.palette.len();
                debug_assert!(index < usize::from(u16::MAX));
                self.palette.push(state);
                index as u16
            }
        };
        self.indices[cell] = new_index;
        old_state
    }

    pub fn palette_len(&self) -> usize {
        self.palette.len()
    }

    pub fn is_uniform(&self) -> bool {
        self.palette.len() == 1
    }
}

/// A vertical column of 16×16 block-state sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkColumn {
    pub pos: ChunkPos,
    pub min_y: i32,
    pub height: u32,
    sections: Vec<PalettedSection>,
}

impl ChunkColumn {
    pub fn empty(pos: ChunkPos) -> Self {
        Self::with_dimensions(pos, DEFAULT_MIN_Y, DEFAULT_HEIGHT, 0)
            .expect("default chunk dimensions are valid")
    }

    pub fn with_dimensions(
        pos: ChunkPos,
        min_y: i32,
        height: u32,
        air_state: u32,
    ) -> Result<Self, ChunkError> {
        if height == 0 || !height.is_multiple_of(16) || height > MAX_HEIGHT {
            return Err(ChunkError::InvalidHeight {
                height,
                maximum: MAX_HEIGHT,
            });
        }
        let section_count = (height / 16) as usize;
        Ok(Self {
            pos,
            min_y,
            height,
            sections: vec![PalettedSection::new(air_state); section_count],
        })
    }

    pub fn section_count(&self) -> usize {
        self.sections.len()
    }

    pub fn sections(&self) -> &[PalettedSection] {
        &self.sections
    }

    pub fn max_y(&self) -> i32 {
        self.min_y + self.height as i32
    }

    /// Reads a block using chunk-local X/Z coordinates (0..15) and an absolute
    /// Y coordinate.
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        if !(0..16).contains(&x) || !(0..16).contains(&z) {
            return None;
        }
        if y < self.min_y || y >= self.max_y() {
            return None;
        }
        let relative_y = (y - self.min_y) as u32;
        let section_index = (relative_y / 16) as usize;
        let local_y = (relative_y % 16) as u8;
        Some(self.sections[section_index].get_local(x as u8, local_y, z as u8))
    }

    /// Writes a block using chunk-local X/Z coordinates (0..15) and an
    /// absolute Y coordinate. Returns the previous state.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, state: u32) -> Result<u32, ChunkError> {
        if !(0..16).contains(&x) || !(0..16).contains(&z) || y < self.min_y || y >= self.max_y() {
            return Err(ChunkError::OutOfBounds { x, y, z });
        }
        let relative_y = (y - self.min_y) as u32;
        let section_index = (relative_y / 16) as usize;
        let local_y = (relative_y % 16) as u8;
        Ok(self.sections[section_index].set_local(x as u8, local_y, z as u8, state))
    }

    pub fn fill(&mut self, state: u32) {
        for section in &mut self.sections {
            let first = section.get_local(0, 0, 0);
            for y in 0..16 {
                for z in 0..16 {
                    for x in 0..16 {
                        section.set_local(x, y, z, if state == 0 { first } else { state });
                    }
                }
            }
        }
    }

    pub(crate) fn from_sections(
        pos: ChunkPos,
        min_y: i32,
        height: u32,
        sections: Vec<PalettedSection>,
    ) -> Result<Self, ChunkError> {
        if height == 0 || !height.is_multiple_of(16) || height > MAX_HEIGHT {
            return Err(ChunkError::InvalidHeight {
                height,
                maximum: MAX_HEIGHT,
            });
        }
        if sections.len() != (height / 16) as usize {
            return Err(ChunkError::InvalidSectionLength(sections.len()));
        }
        Ok(Self {
            pos,
            min_y,
            height,
            sections,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paletted_section_reads_writes_and_expands_palette() {
        let mut section = PalettedSection::new(0);
        assert_eq!(section.palette_len(), 1);
        assert_eq!(section.get_local(3, 4, 5), 0);
        assert_eq!(section.set_local(3, 4, 5, 17), 0);
        assert_eq!(section.get_local(3, 4, 5), 17);
        assert_eq!(section.palette_len(), 2);
        assert_eq!(section.set_local(3, 4, 5, 17), 17);
        assert_eq!(section.palette_len(), 2);
        assert_eq!(section.set_local(3, 4, 5, 0), 17);
        assert_eq!(section.get_local(3, 4, 5), 0);
    }

    #[test]
    fn chunk_column_addresses_absolute_y() {
        let mut chunk =
            ChunkColumn::with_dimensions(ChunkPos::new(2, -3), -64, 384, 0).expect("chunk");
        assert_eq!(chunk.section_count(), 24);
        assert_eq!(chunk.get_block(15, -64, 15), Some(0));
        assert_eq!(chunk.set_block(15, -10, 0, 42).expect("set"), 0);
        assert_eq!(chunk.get_block(15, -10, 0), Some(42));
        assert_eq!(chunk.get_block(0, 319, 0), Some(0));
        assert_eq!(chunk.get_block(16, 0, 0), None);
        assert_eq!(chunk.get_block(0, 320, 0), None);
        assert!(chunk.set_block(16, 0, 0, 1).is_err());
        assert!(chunk.set_block(0, -65, 0, 1).is_err());
    }

    #[test]
    fn rejects_invalid_dimensions_and_sections() {
        assert!(ChunkColumn::with_dimensions(ChunkPos::new(0, 0), 0, 15, 0).is_err());
        assert!(ChunkColumn::with_dimensions(ChunkPos::new(0, 0), 0, 4097, 0).is_err());
        assert!(PalettedSection::from_parts(vec![], vec![0; SECTION_VOLUME]).is_err());
        assert!(PalettedSection::from_parts(vec![0], vec![0; 10]).is_err());
        assert!(PalettedSection::from_parts(vec![0], vec![1; SECTION_VOLUME]).is_err());
    }
}
