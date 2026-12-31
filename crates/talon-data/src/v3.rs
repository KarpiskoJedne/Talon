use std::collections::HashSet;
use std::io::{self, Cursor};

use crate::v2::{checked_count, ensure_exhausted, invalid, parse_body};
use crate::{read_string, read_u32, Registry, RegistryEntry, TalonAssetStore, MAGIC_V3};

const MAX_STRING_LEN: usize = 1 << 20;
const MAX_NBT_LEN: usize = 16 << 20;

pub fn parse(bytes: &[u8]) -> io::Result<TalonAssetStore> {
    let mut file = Cursor::new(bytes);
    let mut magic = [0u8; 4];
    std::io::Read::read_exact(&mut file, &mut magic)?;
    if &magic != MAGIC_V3 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid v3 .talon magic bytes",
        ));
    }

    let format_version = crate::read_u16(&mut file)?;
    if format_version != 3 {
        return Err(invalid(format!(
            "unsupported v3 format version {format_version}"
        )));
    }

    let mut store = parse_body(&mut file, format_version)?;
    store.registries = read_registries(&mut file)?;
    ensure_exhausted(&file, bytes.len(), "v3")?;
    Ok(store)
}

fn read_registries(file: &mut Cursor<&[u8]>) -> io::Result<Vec<Registry>> {
    let registry_count = checked_count(read_u32(file)?)?;
    let mut registries = Vec::with_capacity(registry_count);
    let mut registry_names = HashSet::with_capacity(registry_count);
    for _ in 0..registry_count {
        let name = read_string(file, MAX_STRING_LEN)?;
        if name.is_empty() {
            return Err(invalid("registry name cannot be empty"));
        }
        if !registry_names.insert(name.clone()) {
            return Err(invalid(format!("duplicate registry entry {name}")));
        }

        let entry_count = checked_count(read_u32(file)?)?;
        let mut entries = Vec::with_capacity(entry_count);
        let mut entry_names = HashSet::with_capacity(entry_count);
        for _ in 0..entry_count {
            let entry_name = read_string(file, MAX_STRING_LEN)?;
            if entry_name.is_empty() {
                return Err(invalid(format!(
                    "registry {name} contains an entry with an empty name"
                )));
            }
            if !entry_names.insert(entry_name.clone()) {
                return Err(invalid(format!(
                    "registry {name} contains duplicate entry {entry_name}"
                )));
            }

            let nbt_len = read_u32(file)? as usize;
            if nbt_len == 0 {
                return Err(invalid(format!(
                    "registry {name} entry {entry_name} has an empty NBT payload"
                )));
            }
            if nbt_len > MAX_NBT_LEN {
                return Err(invalid(format!(
                    "registry {name} entry {entry_name} NBT length {nbt_len} exceeds limit {MAX_NBT_LEN}"
                )));
            }
            let mut nbt = vec![0u8; nbt_len];
            std::io::Read::read_exact(file, &mut nbt)?;
            if nbt[0] != 0x0a {
                return Err(invalid(format!(
                    "registry {name} entry {entry_name} NBT must be a compound (tag 0x0a), got 0x{:02x}",
                    nbt[0]
                )));
            }
            entries.push(RegistryEntry {
                name: entry_name,
                nbt,
            });
        }
        registries.push(Registry { name, entries });
    }
    Ok(registries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use talon_core::module::ModuleKind;

    const V3_FIXTURE: &[u8] = include_bytes!("../assets/v765.talon");

    #[test]
    fn loads_v765_fixture_with_registry_codec() {
        let store = TalonAssetStore::from_bytes(V3_FIXTURE).expect("v3 pack loads");
        assert_eq!(store.format_version, 3);
        assert_eq!(store.protocol, 765);
        assert_eq!(store.release_version, "1.20.4");
        assert_eq!(store.data_version, 3700);
        assert_eq!(store.blocks.get("minecraft:stone"), Some(&1));
        assert_eq!(store.blocks.get("minecraft:grass_block"), Some(&9));
        assert_eq!(store.blocks.get("minecraft:oak_leaves"), Some(&264));
        assert_eq!(
            store.entities.get("minecraft:zombie").map(|e| e.id),
            Some(120)
        );
        assert_eq!(store.registries.len(), 6);

        let dimension_types = store
            .registry("minecraft:dimension_type")
            .expect("dimension type registry");
        assert_eq!(dimension_types.entries.len(), 4);
        assert_eq!(dimension_types.id_of("minecraft:overworld"), Some(0));
        let overworld = dimension_types
            .entry("minecraft:overworld")
            .expect("overworld entry");
        assert_eq!(overworld.nbt.first(), Some(&0x0a));

        let biomes = store
            .registry("minecraft:worldgen/biome")
            .expect("biome registry");
        assert_eq!(biomes.entries.len(), 64);
        assert!(biomes.entry("minecraft:plains").is_some());

        let gravity = store
            .module(&"mechanic:gravity".parse().expect("module id"))
            .expect("gravity module");
        assert_eq!(gravity.kind, ModuleKind::Mechanic);
    }

    #[test]
    fn rejects_v2_pack_passed_to_v3_parser() {
        let error = parse(include_bytes!("../assets/v779.talon")).expect_err("magic rejected");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("invalid v3 .talon magic"));
    }

    #[test]
    fn rejects_registry_entry_with_non_compound_nbt() {
        let mut bytes = V3_FIXTURE.to_vec();
        // The registry section begins after the modules; locate the first
        // registry's first entry NBT tag byte by walking the v3 layout.
        let offset = first_registry_nbt_offset(&bytes);
        assert_eq!(bytes[offset], 0x0a);
        bytes[offset] = 0x08;
        let error = parse(&bytes).expect_err("non-compound NBT rejected");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("compound"));
    }

    #[test]
    fn rejects_truncated_v3_pack() {
        let error = TalonAssetStore::from_bytes(&V3_FIXTURE[..V3_FIXTURE.len() - 8])
            .expect_err("truncated pack rejected");
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    fn first_registry_nbt_offset(bytes: &[u8]) -> usize {
        // Format v3 stores the registry section after the module descriptors.
        // Re-parse the shared prefix from a cursor to find the boundary.
        let mut file = Cursor::new(bytes);
        std::io::Read::read_exact(&mut file, &mut [0u8; 4]).expect("magic");
        crate::read_u16(&mut file).expect("version");
        parse_body(&mut file, 3).expect("body");
        let mut pos = file.position() as usize;
        let _registry_count = read_u32_at(bytes, &mut pos);
        let _registry_name = read_string_at(bytes, &mut pos);
        let _entry_count = read_u32_at(bytes, &mut pos);
        let _entry_name = read_string_at(bytes, &mut pos);
        let _nbt_len = read_u32_at(bytes, &mut pos);
        pos
    }

    fn read_u32_at(bytes: &[u8], pos: &mut usize) -> u32 {
        let value = u32::from_be_bytes(bytes[*pos..*pos + 4].try_into().expect("u32"));
        *pos += 4;
        value
    }

    fn read_string_at(bytes: &[u8], pos: &mut usize) -> String {
        let len = u16::from_be_bytes(bytes[*pos..*pos + 2].try_into().expect("u16")) as usize;
        *pos += 2;
        let value = std::str::from_utf8(&bytes[*pos..*pos + len])
            .expect("utf8")
            .to_owned();
        *pos += len;
        value
    }
}
