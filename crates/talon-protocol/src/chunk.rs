//! Minecraft 1.20.4 (protocol 765) overworld chunk encoding.
//!
//! This module encodes the `map_chunk` payload used by the play state:
//! heightmaps, the per-section block-state and biome paletted containers, and
//! the chunk light arrays. Only the overworld dimension registered by the
//! bundled 1.20.4 registry pack (minimum Y -64, height 384, 24 sections) is
//! represented here; other dimension heights must be added with their own
//! explicit version boundaries.

use crate::codec::PacketWriter;
use crate::error::{ProtocolError, ProtocolResult};

/// Minimum block Y of the 1.20.4 overworld.
pub const OVERWORLD_MIN_Y: i32 = -64;
/// Height in blocks of the 1.20.4 overworld.
pub const OVERWORLD_HEIGHT: u32 = 384;
/// Number of 16×16×16 sections in an overworld chunk column.
pub const OVERWORLD_SECTION_COUNT: usize = 24;
/// Number of block-state cells in one chunk section.
pub const SECTION_VOLUME: usize = 4096;
/// Number of cells in one section's biome paletted container.
pub const BIOME_SECTION_VOLUME: usize = 64;
/// Number of light sections for an overworld column: one below the world, the
/// 24 world sections, and one above the world.
pub const LIGHT_SECTION_COUNT: usize = OVERWORLD_SECTION_COUNT + 2;
/// Size in bytes of one packed light array (4096 half-byte values).
pub const LIGHT_ARRAY_BYTES: usize = 2048;

const TAG_COMPOUND: u8 = 0x0a;
const TAG_END: u8 = 0x00;
const TAG_LONG_ARRAY: u8 = 0x0c;

const BLOCK_MIN_BITS: u8 = 4;
const BLOCK_MAX_BITS: u8 = 8;
/// Width of the 1.20.4 vanilla block-state registry, used when a section
/// palette exceeds the 8-bit indirect limit.
const BLOCK_DIRECT_BITS: u8 = 15;

/// One 16×16×16 chunk section in protocol block-state IDs.
///
/// `indices` holds 4096 palette indices ordered by increasing X, then Z, then
/// Y (X changes fastest), matching both the world chunk layout and the wire
/// format. Palette entries are protocol block-state IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkSection<'a> {
    pub palette: &'a [u32],
    pub indices: &'a [u16],
}

/// Encodes the `chunkData` blob of a 1.20.4 overworld chunk column.
///
/// Each of the 24 sections is written bottom-to-top as a block count, a
/// block-state paletted container, and a single-valued biome paletted
/// container holding `biome_id`. Block states equal to `air_state` are
/// excluded from the non-air block count.
pub fn encode_overworld_chunk_data(
    sections: &[ChunkSection<'_>],
    biome_id: u32,
    air_state: u32,
) -> ProtocolResult<Vec<u8>> {
    if sections.len() != OVERWORLD_SECTION_COUNT {
        return Err(ProtocolError::InvalidChunk(format!(
            "overworld chunk data requires {OVERWORLD_SECTION_COUNT} sections, got {}",
            sections.len()
        )));
    }
    let biome_id = varint_value(biome_id, "biome ID")?;
    let mut writer = PacketWriter::new();
    for section in sections {
        validate_section(section)?;
        let non_air = section
            .indices
            .iter()
            .filter(|&&index| section.palette[usize::from(index)] != air_state)
            .count();
        let block_count = i16::try_from(non_air).expect("section volume fits in an i16");
        writer.write_i16(block_count);
        write_block_container(&mut writer, section)?;
        write_single_value_container(&mut writer, biome_id);
    }
    Ok(writer.into_vec())
}

/// Encodes the anonymous NBT heightmaps compound of an overworld column.
///
/// Each array holds 256 values indexed by `x + z * 16`; a value is the
/// highest occupied block's height relative to [`OVERWORLD_MIN_Y`] plus one
/// (0 for an empty column, 384 for a block at the world ceiling). Values use
/// 9 bits, the smallest width that represents `0..=384`.
///
/// The 1.20.4 client uses `MOTION_BLOCKING` for precipitation and
/// `WORLD_SURFACE` for beacon beams. Talon currently derives both from the
/// same non-air surface because block tags are not part of the data pack yet.
pub fn encode_overworld_heightmaps(
    world_surface: &[i32; 256],
    motion_blocking: &[i32; 256],
) -> ProtocolResult<Vec<u8>> {
    let bits = bits_for_count(OVERWORLD_HEIGHT as usize + 1);
    let motion = pack_heightmap(motion_blocking, bits)?;
    let surface = pack_heightmap(world_surface, bits)?;

    let mut output = vec![TAG_COMPOUND];
    write_long_array_tag(&mut output, "MOTION_BLOCKING", &motion)?;
    write_long_array_tag(&mut output, "WORLD_SURFACE", &surface)?;
    output.push(TAG_END);
    Ok(output)
}

/// Encodes a complete 1.20.4 overworld `map_chunk` packet payload.
///
/// Heightmaps and light are derived from the section contents:
///
/// - A column's surface height is the position of its highest non-air cell.
/// - Direct sky light is 15 above that surface and 0 at or below it; no
///   horizontal light propagation is performed yet.
/// - Block light is empty everywhere.
///
/// Sections are sent bottom-to-top and each includes a single-valued biome
/// container holding `biome_id`. `air_state` is the protocol block-state ID
/// treated as air (0 for vanilla 1.20.4).
pub fn encode_overworld_map_chunk(
    chunk_x: i32,
    chunk_z: i32,
    sections: &[ChunkSection<'_>],
    biome_id: u32,
    air_state: u32,
) -> ProtocolResult<Vec<u8>> {
    if sections.len() != OVERWORLD_SECTION_COUNT {
        return Err(ProtocolError::InvalidChunk(format!(
            "overworld chunk requires {OVERWORLD_SECTION_COUNT} sections, got {}",
            sections.len()
        )));
    }
    for section in sections {
        validate_section(section)?;
    }

    let heights = column_heights(sections, air_state);
    let heightmaps = encode_overworld_heightmaps(&heights, &heights)?;
    let chunk_data = encode_overworld_chunk_data(sections, biome_id, air_state)?;

    let (sky_light_mask, empty_sky_light_mask, sky_light) = build_overworld_light(&heights);
    let block_light_mask = [false; LIGHT_SECTION_COUNT];
    let empty_block_light_mask = [true; LIGHT_SECTION_COUNT];

    let mut writer = PacketWriter::new();
    writer.write_i32(chunk_x);
    writer.write_i32(chunk_z);
    writer.write_bytes(&heightmaps);
    let chunk_data_length = length_varint(chunk_data.len(), "chunk data")?;
    writer.write_varint(chunk_data_length);
    writer.write_bytes(&chunk_data);
    writer.write_varint(0); // No block entities yet.
    write_bitset(&mut writer, &sky_light_mask);
    write_bitset(&mut writer, &block_light_mask);
    write_bitset(&mut writer, &empty_sky_light_mask);
    write_bitset(&mut writer, &empty_block_light_mask);
    writer.write_varint(length_varint(sky_light.len(), "sky light array count")?);
    for array in &sky_light {
        writer.write_varint(LIGHT_ARRAY_BYTES as i32);
        writer.write_bytes(array);
    }
    writer.write_varint(0); // No block light arrays.
    Ok(writer.into_vec())
}

/// Packs unsigned values into big-endian long words, `bits_per_value` bits
/// each, starting from the least-significant bit of each word. Values never
/// span two longs; the remaining high bits of a long are zero padding.
fn pack_values(values: &[u32], bits_per_value: u8) -> Vec<i64> {
    debug_assert!((1..=32).contains(&bits_per_value));
    let bits = usize::from(bits_per_value);
    let values_per_long = 64 / bits;
    let mask = (1u64 << bits) - 1;
    let mut packed = vec![0i64; values.len().div_ceil(values_per_long)];
    for (index, &value) in values.iter().enumerate() {
        let word = index / values_per_long;
        let shift = (index % values_per_long) * bits;
        packed[word] |= ((u64::from(value) & mask) << shift) as i64;
    }
    packed
}

/// Smallest bit width that represents `count` distinct values (`0..count`).
fn bits_for_count(count: usize) -> u8 {
    debug_assert!(count >= 2);
    (usize::BITS - (count - 1).leading_zeros()) as u8
}

fn varint_value(value: u32, what: &str) -> ProtocolResult<i32> {
    i32::try_from(value).map_err(|_| {
        ProtocolError::InvalidChunk(format!("{what} {value} does not fit in a VarInt"))
    })
}

fn length_varint(length: usize, what: &str) -> ProtocolResult<i32> {
    i32::try_from(length)
        .map_err(|_| ProtocolError::InvalidChunk(format!("{what} is too large: {length} bytes")))
}

fn validate_section(section: &ChunkSection<'_>) -> ProtocolResult<()> {
    if section.palette.is_empty() {
        return Err(ProtocolError::InvalidChunk(
            "chunk section palette cannot be empty".to_owned(),
        ));
    }
    if section.indices.len() != SECTION_VOLUME {
        return Err(ProtocolError::InvalidChunk(format!(
            "chunk section must contain {SECTION_VOLUME} cells, got {}",
            section.indices.len()
        )));
    }
    if let Some(&index) = section
        .indices
        .iter()
        .find(|&&index| usize::from(index) >= section.palette.len())
    {
        return Err(ProtocolError::InvalidChunk(format!(
            "palette index {index} is out of range for a palette of length {}",
            section.palette.len()
        )));
    }
    for &state in section.palette {
        varint_value(state, "block state ID")?;
    }
    Ok(())
}

fn write_block_container(
    writer: &mut PacketWriter,
    section: &ChunkSection<'_>,
) -> ProtocolResult<()> {
    if section.palette.len() == 1 {
        let state = varint_value(section.palette[0], "block state ID")?;
        write_single_value_container(writer, state);
        return Ok(());
    }

    let needed_bits = bits_for_count(section.palette.len());
    if needed_bits <= BLOCK_MAX_BITS {
        let bits = needed_bits.max(BLOCK_MIN_BITS);
        writer.write_u8(bits);
        writer.write_varint(length_varint(section.palette.len(), "palette length")?);
        for &state in section.palette {
            writer.write_varint(varint_value(state, "block state ID")?);
        }
        let indices: Vec<u32> = section
            .indices
            .iter()
            .map(|&index| u32::from(index))
            .collect();
        let packed = pack_values(&indices, bits);
        writer.write_varint(length_varint(packed.len(), "block state data")?);
        for word in packed {
            writer.write_i64(word);
        }
    } else {
        writer.write_u8(BLOCK_DIRECT_BITS);
        let limit = 1u32 << BLOCK_DIRECT_BITS;
        let values: Vec<u32> = section
            .indices
            .iter()
            .map(|&index| section.palette[usize::from(index)])
            .collect();
        if let Some(&state) = values.iter().find(|&&state| state >= limit) {
            return Err(ProtocolError::InvalidChunk(format!(
                "block state ID {state} does not fit in the {BLOCK_DIRECT_BITS}-bit direct palette"
            )));
        }
        let packed = pack_values(&values, BLOCK_DIRECT_BITS);
        writer.write_varint(length_varint(packed.len(), "block state data")?);
        for word in packed {
            writer.write_i64(word);
        }
    }
    Ok(())
}

/// Writes a paletted container with a single value: zero bits per entry, the
/// value, and a zero-length data array.
fn write_single_value_container(writer: &mut PacketWriter, value: i32) {
    writer.write_u8(0);
    writer.write_varint(value);
    writer.write_varint(0);
}

/// Highest non-air cell per column, as `(y - OVERWORLD_MIN_Y) + 1`, indexed
/// by `x + z * 16`. Empty columns are 0.
fn column_heights(sections: &[ChunkSection<'_>], air_state: u32) -> [i32; 256] {
    let mut heights = [0i32; 256];
    for z in 0..16usize {
        for x in 0..16usize {
            'column: for (section_index, section) in sections.iter().enumerate().rev() {
                for local_y in (0..16usize).rev() {
                    let cell = local_y * 256 + z * 16 + x;
                    let palette_index = section.indices[cell];
                    if section.palette[usize::from(palette_index)] != air_state {
                        heights[z * 16 + x] = (section_index * 16 + local_y + 1) as i32;
                        break 'column;
                    }
                }
            }
        }
    }
    heights
}

fn pack_heightmap(heights: &[i32; 256], bits: u8) -> ProtocolResult<Vec<i64>> {
    let mut values = [0u32; 256];
    for (index, &height) in heights.iter().enumerate() {
        let value = u32::try_from(height)
            .ok()
            .filter(|&value| value <= OVERWORLD_HEIGHT);
        let Some(value) = value else {
            return Err(ProtocolError::InvalidChunk(format!(
                "heightmap value {height} is outside 0..={OVERWORLD_HEIGHT}"
            )));
        };
        values[index] = value;
    }
    Ok(pack_values(&values, bits))
}

fn write_long_array_tag(output: &mut Vec<u8>, name: &str, values: &[i64]) -> ProtocolResult<()> {
    let name_length = u16::try_from(name.len())
        .map_err(|_| ProtocolError::InvalidChunk(format!("heightmap name is too long: {name}")))?;
    let count = i32::try_from(values.len())
        .map_err(|_| ProtocolError::InvalidChunk(format!("heightmap {name} is too large")))?;
    output.push(TAG_LONG_ARRAY);
    output.extend_from_slice(&name_length.to_be_bytes());
    output.extend_from_slice(name.as_bytes());
    output.extend_from_slice(&count.to_be_bytes());
    for &value in values {
        output.extend_from_slice(&value.to_be_bytes());
    }
    Ok(())
}

/// Builds sky light masks and arrays for an overworld column.
///
/// Section slot 0 covers the section below the world, slots 1..=24 cover the
/// 24 world sections, and slot 25 covers the section above the world. A cell
/// receives sky light 15 when its Y is at or above the column's surface
/// height, otherwise 0. Fully lit sections send all-`0xFF` arrays, fully dark
/// sections are listed in the empty mask, and mixed sections send nibble
/// arrays with lit cells set to 15.
fn build_overworld_light(
    heights: &[i32; 256],
) -> (
    [bool; LIGHT_SECTION_COUNT],
    [bool; LIGHT_SECTION_COUNT],
    Vec<Vec<u8>>,
) {
    let mut sky_light_mask = [false; LIGHT_SECTION_COUNT];
    let mut empty_sky_light_mask = [false; LIGHT_SECTION_COUNT];
    let mut sky_light = Vec::new();

    // The section below the world has no sky light.
    empty_sky_light_mask[0] = true;

    let max_height = heights.iter().copied().max().unwrap_or(0);
    let min_height = heights.iter().copied().min().unwrap_or(0);

    for section_index in 0..OVERWORLD_SECTION_COUNT {
        let slot = section_index + 1;
        let start_y = (section_index * 16) as i32;
        if start_y >= max_height {
            sky_light_mask[slot] = true;
            sky_light.push(vec![0xFFu8; LIGHT_ARRAY_BYTES]);
        } else if start_y + 16 <= min_height {
            empty_sky_light_mask[slot] = true;
        } else {
            let mut array = vec![0u8; LIGHT_ARRAY_BYTES];
            for z in 0..16usize {
                for x in 0..16usize {
                    let height = heights[z * 16 + x];
                    for local_y in 0..16usize {
                        if start_y + local_y as i32 >= height {
                            let cell = local_y * 256 + z * 16 + x;
                            array[cell >> 1] |= 0x0F << ((cell & 1) * 4);
                        }
                    }
                }
            }
            sky_light_mask[slot] = true;
            sky_light.push(array);
        }
    }

    // The section above the world is open to the sky.
    let top = LIGHT_SECTION_COUNT - 1;
    sky_light_mask[top] = true;
    sky_light.push(vec![0xFFu8; LIGHT_ARRAY_BYTES]);

    (sky_light_mask, empty_sky_light_mask, sky_light)
}

/// Writes a little-endian bitset as `VarInt` long count followed by big-endian
/// long words, trimming trailing zero words like Java's `BitSet.toLongArray`.
fn write_bitset(writer: &mut PacketWriter, bits: &[bool]) {
    let mut words: Vec<u64> = Vec::new();
    for (word_index, chunk) in bits.chunks(64).enumerate() {
        let mut word = 0u64;
        for (bit_index, &set) in chunk.iter().enumerate() {
            if set {
                word |= 1u64 << bit_index;
            }
        }
        if word != 0 {
            words.resize(word_index + 1, 0);
            words[word_index] = word;
        }
    }
    writer.write_varint(words.len() as i32);
    for word in words {
        writer.write_i64(word as i64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::PacketReader;

    const AIR: u32 = 0;
    const STONE: u32 = 1;
    const BIOME_PLAINS: u32 = 39;

    fn empty_sections() -> Vec<ChunkSection<'static>> {
        // Leaked for test convenience: every section borrows the same all-air
        // cell buffer and palette.
        let indices: &'static [u16] = Box::leak(vec![0u16; SECTION_VOLUME].into_boxed_slice());
        let palette: &'static [u32] = Box::leak(vec![AIR].into_boxed_slice());
        let section = ChunkSection { palette, indices };
        vec![section; OVERWORLD_SECTION_COUNT]
    }

    fn flat_sections(top_state: u32, top_y: i32) -> Vec<(Vec<u32>, Vec<u16>)> {
        // One palette per section: air above the surface, top_state at top_y
        // and stone below it.
        let mut owned: Vec<(Vec<u32>, Vec<u16>)> = Vec::new();
        for section_index in 0..OVERWORLD_SECTION_COUNT {
            let mut indices = vec![0u16; SECTION_VOLUME];
            let mut palette = vec![AIR];
            for local_y in 0..16usize {
                let y = OVERWORLD_MIN_Y + (section_index * 16 + local_y) as i32;
                if y > top_y {
                    continue;
                }
                let state = if y == top_y { top_state } else { STONE };
                let palette_index = match palette.iter().position(|&entry| entry == state) {
                    Some(index) => index as u16,
                    None => {
                        palette.push(state);
                        (palette.len() - 1) as u16
                    }
                };
                for cell in &mut indices[local_y * 256..(local_y + 1) * 256] {
                    *cell = palette_index;
                }
            }
            owned.push((palette, indices));
        }
        owned
    }

    fn as_sections(owned: &[(Vec<u32>, Vec<u16>)]) -> Vec<ChunkSection<'_>> {
        owned
            .iter()
            .map(|(palette, indices)| ChunkSection { palette, indices })
            .collect()
    }

    fn read_varint(reader: &mut PacketReader<'_>) -> i32 {
        reader.read_varint().expect("varint")
    }

    fn unpack_values(words: &[i64], bits: u8, count: usize) -> Vec<u32> {
        let bits = usize::from(bits);
        let per_long = 64 / bits;
        let mask = (1u64 << bits) - 1;
        (0..count)
            .map(|index| {
                let word = words[index / per_long] as u64;
                ((word >> ((index % per_long) * bits)) & mask) as u32
            })
            .collect()
    }

    /// Parses an anonymous compound of long-array tags from the start of
    /// `nbt` and returns the entries together with the bytes consumed.
    fn parse_heightmaps(nbt: &[u8]) -> (Vec<(String, Vec<i64>)>, usize) {
        assert_eq!(nbt[0], TAG_COMPOUND);
        let mut cursor = 1usize;
        let mut maps = Vec::new();
        loop {
            let tag = nbt[cursor];
            cursor += 1;
            if tag == TAG_END {
                break;
            }
            assert_eq!(tag, TAG_LONG_ARRAY);
            let name_len = u16::from_be_bytes([nbt[cursor], nbt[cursor + 1]]) as usize;
            cursor += 2;
            let name = String::from_utf8(nbt[cursor..cursor + name_len].to_vec()).expect("name");
            cursor += name_len;
            let count = i32::from_be_bytes(nbt[cursor..cursor + 4].try_into().unwrap()) as usize;
            cursor += 4;
            let mut values = Vec::with_capacity(count);
            for _ in 0..count {
                let value = i64::from_be_bytes(nbt[cursor..cursor + 8].try_into().unwrap());
                cursor += 8;
                values.push(value);
            }
            maps.push((name, values));
        }
        (maps, cursor)
    }

    struct DecodedSection {
        block_count: i16,
        states: Vec<u32>,
        biome: u32,
    }

    fn decode_chunk_data(data: &[u8]) -> Vec<DecodedSection> {
        let mut reader = PacketReader::new(data);
        let mut sections = Vec::new();
        for _ in 0..OVERWORLD_SECTION_COUNT {
            let block_count = reader.read_u16().expect("block count") as i16;
            let bits = reader.read_u8().expect("bits");
            let states = if bits == 0 {
                let value = read_varint(&mut reader) as u32;
                assert_eq!(read_varint(&mut reader), 0, "single value data length");
                vec![value; SECTION_VOLUME]
            } else {
                let (palette, word_count) = if bits <= BLOCK_MAX_BITS {
                    let palette_len = read_varint(&mut reader) as usize;
                    let palette: Vec<u32> = (0..palette_len)
                        .map(|_| read_varint(&mut reader) as u32)
                        .collect();
                    (Some(palette), read_varint(&mut reader) as usize)
                } else {
                    (None, read_varint(&mut reader) as usize)
                };
                let words: Vec<i64> = (0..word_count)
                    .map(|_| reader.read_i64().expect("packed word"))
                    .collect();
                let raw = unpack_values(&words, bits, SECTION_VOLUME);
                match palette {
                    Some(palette) => raw
                        .into_iter()
                        .map(|index| palette[index as usize])
                        .collect(),
                    None => raw,
                }
            };
            let biome_bits = reader.read_u8().expect("biome bits");
            assert_eq!(biome_bits, 0);
            let biome = read_varint(&mut reader) as u32;
            assert_eq!(read_varint(&mut reader), 0, "biome data length");
            sections.push(DecodedSection {
                block_count,
                states,
                biome,
            });
        }
        reader.finish().expect("chunk data fully consumed");
        sections
    }

    fn read_bitset(reader: &mut PacketReader<'_>) -> u64 {
        let words = read_varint(reader);
        assert!(words <= 1);
        if words == 0 {
            0
        } else {
            reader.read_i64().expect("bitset word") as u64
        }
    }

    #[test]
    fn packs_values_little_endian_without_spanning_longs() {
        let values: Vec<u32> = (0..14).collect();
        let packed = pack_values(&values, 5);
        // 12 values of 5 bits fit into a long (60 bits); the 13th starts a
        // new long.
        assert_eq!(packed.len(), 2);
        assert_eq!(unpack_values(&packed, 5, 14), values);
        assert_eq!(packed[0] as u64, {
            let mut word = 0u64;
            for value in 0..12u64 {
                word |= value << (value * 5);
            }
            word
        });
        assert_eq!(packed[1] as u64, 12 | (13 << 5));
        assert_eq!(bits_for_count(2), 1);
        assert_eq!(bits_for_count(16), 4);
        assert_eq!(bits_for_count(17), 5);
        assert_eq!(bits_for_count(256), 8);
        assert_eq!(bits_for_count(257), 9);
        assert_eq!(bits_for_count(385), 9);
    }

    #[test]
    fn encodes_single_value_and_indirect_paletted_containers() {
        let mut indices = vec![0u16; SECTION_VOLUME];
        indices[0] = 1;
        indices[1] = 1;
        indices[SECTION_VOLUME - 1] = 1;
        let palette = [AIR, STONE];
        let section = ChunkSection {
            palette: &palette,
            indices: &indices,
        };
        let mut writer = PacketWriter::new();
        write_block_container(&mut writer, &section).expect("encode indirect");
        let bytes = writer.into_vec();
        let mut reader = PacketReader::new(&bytes);
        assert_eq!(reader.read_u8().expect("bits"), 4);
        assert_eq!(read_varint(&mut reader), 2);
        assert_eq!(read_varint(&mut reader), AIR as i32);
        assert_eq!(read_varint(&mut reader), STONE as i32);
        let words = read_varint(&mut reader) as usize;
        assert_eq!(words, SECTION_VOLUME / 16);
        let packed: Vec<i64> = (0..words).map(|_| reader.read_i64().unwrap()).collect();
        reader.finish().expect("fully consumed");
        let raw = unpack_values(&packed, 4, SECTION_VOLUME);
        assert_eq!(raw[0], 1);
        assert_eq!(raw[1], 1);
        assert_eq!(raw[2], 0);
        assert_eq!(raw[SECTION_VOLUME - 1], 1);
    }

    #[test]
    fn encodes_direct_palette_above_indirect_limit() {
        let palette: Vec<u32> = (0..257).collect();
        let indices: Vec<u16> = (0..SECTION_VOLUME)
            .map(|index| (index % palette.len()) as u16)
            .collect();
        let section = ChunkSection {
            palette: &palette,
            indices: &indices,
        };
        let mut writer = PacketWriter::new();
        write_block_container(&mut writer, &section).expect("encode direct");
        let bytes = writer.into_vec();
        let mut reader = PacketReader::new(&bytes);
        assert_eq!(reader.read_u8().expect("bits"), BLOCK_DIRECT_BITS);
        let words = read_varint(&mut reader) as usize;
        assert_eq!(words, SECTION_VOLUME.div_ceil(4));
        let packed: Vec<i64> = (0..words).map(|_| reader.read_i64().unwrap()).collect();
        reader.finish().expect("fully consumed");
        let raw = unpack_values(&packed, BLOCK_DIRECT_BITS, SECTION_VOLUME);
        let expected: Vec<u32> = (0..SECTION_VOLUME)
            .map(|index| (index % palette.len()) as u32)
            .collect();
        assert_eq!(raw, expected);
    }

    #[test]
    fn rejects_invalid_sections() {
        let palette = [AIR, STONE];
        let short = [0u16; 10];
        let section = ChunkSection {
            palette: &palette,
            indices: &short,
        };
        assert!(validate_section(&section).is_err());
        let bad_index = vec![2u16; SECTION_VOLUME];
        let section = ChunkSection {
            palette: &palette,
            indices: &bad_index,
        };
        assert!(validate_section(&section).is_err());
        let empty_palette: [u32; 0] = [];
        let zeros = vec![0u16; SECTION_VOLUME];
        let section = ChunkSection {
            palette: &empty_palette,
            indices: &zeros,
        };
        assert!(validate_section(&section).is_err());
    }

    #[test]
    fn encodes_heightmaps_nbt_with_nine_bit_values() {
        let mut heights = [0i32; 256];
        for (index, height) in heights.iter_mut().enumerate() {
            *height = (index % 386) as i32;
        }
        let nbt = encode_overworld_heightmaps(&heights, &heights).expect("heightmaps");
        let (maps, consumed) = parse_heightmaps(&nbt);
        assert_eq!(consumed, nbt.len());
        assert_eq!(maps.len(), 2);
        assert_eq!(maps[0].0, "MOTION_BLOCKING");
        assert_eq!(maps[1].0, "WORLD_SURFACE");
        for (_, words) in &maps {
            assert_eq!(words.len(), 256usize.div_ceil(7));
            let values = unpack_values(words, 9, 256);
            let expected: Vec<u32> = heights.iter().map(|&value| value as u32).collect();
            assert_eq!(values, expected);
            assert_eq!(values[0], 0);
            assert_eq!(values[128], 128);
        }
        assert!(encode_overworld_heightmaps(&[385; 256], &[0; 256]).is_err());
        assert!(encode_overworld_heightmaps(&[-1; 256], &[0; 256]).is_err());
    }

    #[test]
    fn encodes_flat_map_chunk_with_sky_light_and_surface_heightmaps() {
        let owned = flat_sections(9, 64);
        let sections = as_sections(&owned);
        let payload = encode_overworld_map_chunk(3, -2, &sections, BIOME_PLAINS, AIR)
            .expect("map chunk payload");

        let mut reader = PacketReader::new(&payload);
        assert_eq!(reader.read_i32().unwrap(), 3);
        assert_eq!(reader.read_i32().unwrap(), -2);

        // Heightmaps are the only field without a length prefix; walk the NBT
        // tags to find where the chunk data length begins.
        let remaining = reader.read_remaining();
        let (maps, consumed) = parse_heightmaps(remaining);
        let expected_heights = [129i32; 256];
        let expected_nbt =
            encode_overworld_heightmaps(&expected_heights, &expected_heights).unwrap();
        assert_eq!(consumed, expected_nbt.len());
        assert_eq!(&remaining[..consumed], expected_nbt.as_slice());
        let mut reader = PacketReader::new(&remaining[consumed..]);
        assert_eq!(maps.len(), 2);
        let surface = unpack_values(&maps[1].1, 9, 256);
        assert!(surface.iter().all(|&value| value == 129));

        let chunk_data_len = read_varint(&mut reader);
        let chunk_data = reader.read_bytes(chunk_data_len as usize).unwrap();
        let decoded = decode_chunk_data(&chunk_data);
        assert_eq!(decoded.len(), OVERWORLD_SECTION_COUNT);
        let total_non_air: i32 = decoded
            .iter()
            .map(|section| i32::from(section.block_count))
            .sum();
        // 129 solid layers per column.
        assert_eq!(total_non_air, 129 * 256);
        for (index, section) in decoded.iter().enumerate() {
            assert_eq!(section.biome, BIOME_PLAINS);
            let base_y = OVERWORLD_MIN_Y + (index * 16) as i32;
            let expected_count = if index < 8 {
                16 * 256
            } else if index == 8 {
                256
            } else {
                0
            };
            assert_eq!(
                i32::from(section.block_count),
                expected_count,
                "section {index}"
            );
            for local_y in 0..16 {
                let expected = if base_y + local_y as i32 > 64 {
                    AIR
                } else if base_y + local_y as i32 == 64 {
                    9
                } else {
                    STONE
                };
                assert_eq!(
                    section.states[local_y * 256],
                    expected,
                    "section {index} y {local_y}"
                );
            }
        }

        // No block entities.
        assert_eq!(read_varint(&mut reader), 0);

        // Light section slots: 0 empty, 1..=8 world sections 0..=7 dark,
        // slot 9 (world section 8) mixed, slots 10..=25 fully lit.
        let sky_mask = read_bitset(&mut reader);
        let block_mask = read_bitset(&mut reader);
        let empty_sky_mask = read_bitset(&mut reader);
        let empty_block_mask = read_bitset(&mut reader);
        let expected_sky_mask: u64 = ((1u64 << 17) - 1) << 9;
        let expected_empty_sky_mask: u64 = (1u64 << 9) - 1;
        assert_eq!(sky_mask, expected_sky_mask);
        assert_eq!(block_mask, 0);
        assert_eq!(empty_sky_mask, expected_empty_sky_mask);
        assert_eq!(empty_block_mask, (1u64 << LIGHT_SECTION_COUNT) - 1);

        let sky_count = read_varint(&mut reader);
        assert_eq!(sky_count, 17);
        let mut arrays = Vec::new();
        for _ in 0..sky_count {
            let length = read_varint(&mut reader) as usize;
            assert_eq!(length, LIGHT_ARRAY_BYTES);
            arrays.push(reader.read_bytes(length).unwrap().to_vec());
        }
        assert_eq!(read_varint(&mut reader), 0, "block light arrays");
        reader.finish().expect("map chunk fully consumed");

        // First array is the mixed surface section (world section 8, y=64..79):
        // local y=0 is grass (dark), local y=1..15 are lit.
        let surface_array = &arrays[0];
        assert!(surface_array[..128].iter().all(|&byte| byte == 0));
        assert!(surface_array[128..].iter().all(|&byte| byte == 0xFF));
        // Remaining arrays are fully lit.
        assert!(arrays[1..]
            .iter()
            .all(|array| array.iter().all(|&byte| byte == 0xFF)));
    }

    #[test]
    fn empty_column_sends_full_sky_light_and_empty_heightmaps() {
        let sections = empty_sections();
        let payload = encode_overworld_map_chunk(0, 0, &sections, BIOME_PLAINS, AIR)
            .expect("empty map chunk");
        let mut reader = PacketReader::new(&payload);
        assert_eq!(reader.read_i32().unwrap(), 0);
        assert_eq!(reader.read_i32().unwrap(), 0);
        let remaining = reader.read_remaining();
        let (maps, consumed) = parse_heightmaps(remaining);
        assert_eq!(maps.len(), 2);
        let expected_heights = [0i32; 256];
        let expected_nbt =
            encode_overworld_heightmaps(&expected_heights, &expected_heights).unwrap();
        assert_eq!(consumed, expected_nbt.len());
        assert_eq!(&remaining[..consumed], expected_nbt.as_slice());
        let mut reader = PacketReader::new(&remaining[consumed..]);
        let chunk_data_len = read_varint(&mut reader);
        let chunk_data = reader.read_bytes(chunk_data_len as usize).unwrap();
        let decoded = decode_chunk_data(&chunk_data);
        assert!(decoded.iter().all(|section| section.block_count == 0));
        assert!(decoded
            .iter()
            .all(|section| section.states.iter().all(|&state| state == AIR)));
        assert_eq!(read_varint(&mut reader), 0);
        // Slots 1..=25 all lit; slot 0 empty; block light empty everywhere.
        assert_eq!(read_bitset(&mut reader), ((1u64 << 25) - 1) << 1);
        assert_eq!(read_bitset(&mut reader), 0);
        assert_eq!(read_bitset(&mut reader), 1);
        assert_eq!(read_bitset(&mut reader), (1u64 << LIGHT_SECTION_COUNT) - 1);
        let sky_count = read_varint(&mut reader);
        assert_eq!(sky_count, 25);
        for _ in 0..sky_count {
            assert_eq!(read_varint(&mut reader) as usize, LIGHT_ARRAY_BYTES);
            let array = reader.read_bytes(LIGHT_ARRAY_BYTES).unwrap();
            assert!(array.iter().all(|&byte| byte == 0xFF));
        }
        assert_eq!(read_varint(&mut reader), 0);
        reader.finish().expect("fully consumed");
    }
}
