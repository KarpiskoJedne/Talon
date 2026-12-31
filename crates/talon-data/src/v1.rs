use std::collections::{BTreeMap, HashMap};
use std::io::{self, Cursor};

use talon_core::protocol::ProtocolVersion;

use crate::{read_f32, read_i32, read_string, read_u32, EntityData, TalonAssetStore, MAGIC_V1};

const MAX_STRING_LEN: usize = 1 << 20;
const MAX_ENTRIES: usize = 1_000_000;

pub fn parse(bytes: &[u8]) -> io::Result<TalonAssetStore> {
    let mut file = Cursor::new(bytes);
    let mut magic = [0u8; 4];
    std::io::Read::read_exact(&mut file, &mut magic)?;
    if &magic != MAGIC_V1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid v1 .talon magic bytes",
        ));
    }

    let protocol = ProtocolVersion::new(read_u32(&mut file)?)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.to_string()))?;

    let block_count = checked_count(read_u32(&mut file)?)?;
    let mut blocks = HashMap::with_capacity(block_count);
    for _ in 0..block_count {
        let name = read_string(&mut file, MAX_STRING_LEN)?;
        let id = read_u32(&mut file)?;
        blocks.insert(name, id);
    }

    let entity_count = checked_count(read_u32(&mut file)?)?;
    let mut entities = HashMap::with_capacity(entity_count);
    for _ in 0..entity_count {
        let name = read_string(&mut file, MAX_STRING_LEN)?;
        let id = read_i32(&mut file)?;
        let health = read_f32(&mut file)?;
        let attack_damage = read_f32(&mut file)?;
        let movement_speed = read_f32(&mut file)?;
        entities.insert(
            name,
            EntityData {
                id,
                health,
                attack_damage,
                movement_speed,
            },
        );
    }

    let mechanics_count = checked_count(read_u32(&mut file)?)?;
    let mut mechanics = HashMap::with_capacity(mechanics_count);
    for _ in 0..mechanics_count {
        let key = read_string(&mut file, MAX_STRING_LEN)?;
        let value = read_string(&mut file, MAX_STRING_LEN)?;
        mechanics.insert(key, value);
    }

    Ok(TalonAssetStore {
        format_version: 1,
        protocol: protocol.get(),
        release_version: String::new(),
        data_version: 0,
        blocks,
        entities,
        mechanics,
        modules: BTreeMap::new(),
        registries: Vec::new(),
    })
}

fn checked_count(value: u32) -> io::Result<usize> {
    let count = value as usize;
    if count > MAX_ENTRIES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("entry count {count} exceeds limit {MAX_ENTRIES}"),
        ));
    }
    Ok(count)
}
