use std::collections::{BTreeMap, HashMap};
use std::io::{self, Cursor};

use talon_core::module::{ModuleDescriptor, ModuleId, ModuleKind, ModuleStatus};
use talon_core::protocol::{ProtocolRange, ProtocolVersion};

use crate::{
    read_f32, read_i32, read_string, read_u16, read_u32, read_u8, EntityData, TalonAssetStore,
    MAGIC_V2,
};

const MAX_STRING_LEN: usize = 1 << 20;
const MAX_SCHEMA_LEN: usize = 4 << 20;
const MAX_ENTRIES: usize = 1_000_000;

pub fn parse(bytes: &[u8]) -> io::Result<TalonAssetStore> {
    let mut file = Cursor::new(bytes);
    let mut magic = [0u8; 4];
    std::io::Read::read_exact(&mut file, &mut magic)?;
    if &magic != MAGIC_V2 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid v2 .talon magic bytes",
        ));
    }

    let format_version = read_u16(&mut file)?;
    if format_version != 2 {
        return Err(invalid(format!(
            "unsupported v2 format version {format_version}"
        )));
    }

    let store = parse_body(&mut file, format_version)?;
    ensure_exhausted(&file, bytes.len(), "v2")?;
    Ok(store)
}

/// Parses the shared v2/v3 sections (header fields through module descriptors).
/// The caller must check for trailing bytes after format-specific sections.
pub(crate) fn parse_body(
    file: &mut Cursor<&[u8]>,
    format_version: u16,
) -> io::Result<TalonAssetStore> {
    let protocol_value = read_u32(file)?;
    let protocol = ProtocolVersion::new(protocol_value)
        .map_err(|err| invalid(format!("invalid protocol number: {err}")))?;
    let release_version = read_string(file, MAX_STRING_LEN)?;
    let data_version = read_u32(file)?;

    let block_count = checked_count(read_u32(file)?)?;
    let mut blocks = HashMap::with_capacity(block_count);
    for _ in 0..block_count {
        let name = read_string(file, MAX_STRING_LEN)?;
        let id = read_u32(file)?;
        if blocks.insert(name.clone(), id).is_some() {
            return Err(invalid(format!("duplicate block entry {name}")));
        }
    }

    let entity_count = checked_count(read_u32(file)?)?;
    let mut entities = HashMap::with_capacity(entity_count);
    for _ in 0..entity_count {
        let name = read_string(file, MAX_STRING_LEN)?;
        let entity = EntityData {
            id: read_i32(file)?,
            health: read_f32(file)?,
            attack_damage: read_f32(file)?,
            movement_speed: read_f32(file)?,
        };
        if entities.insert(name.clone(), entity).is_some() {
            return Err(invalid(format!("duplicate entity entry {name}")));
        }
    }

    let mechanics_count = checked_count(read_u32(file)?)?;
    let mut mechanics = HashMap::with_capacity(mechanics_count);
    for _ in 0..mechanics_count {
        let key = read_string(file, MAX_STRING_LEN)?;
        let value = read_string(file, MAX_STRING_LEN)?;
        if mechanics.insert(key.clone(), value).is_some() {
            return Err(invalid(format!("duplicate mechanic entry {key}")));
        }
    }

    let module_count = checked_count(read_u32(file)?)?;
    let mut modules = BTreeMap::new();
    for _ in 0..module_count {
        let descriptor = read_module(file, protocol)?;
        let id = descriptor.id.clone();
        if modules.insert(id.clone(), descriptor).is_some() {
            return Err(invalid(format!("duplicate module descriptor {id}")));
        }
    }

    Ok(TalonAssetStore {
        format_version,
        protocol: protocol.get(),
        release_version,
        data_version,
        blocks,
        entities,
        mechanics,
        modules,
        registries: Vec::new(),
    })
}

pub(crate) fn ensure_exhausted(
    file: &Cursor<&[u8]>,
    total_len: usize,
    label: &str,
) -> io::Result<()> {
    if file.position() != total_len as u64 {
        return Err(invalid(format!(
            "trailing bytes after {label} pack: {}",
            total_len as u64 - file.position()
        )));
    }
    Ok(())
}

fn read_module(
    file: &mut Cursor<&[u8]>,
    protocol: ProtocolVersion,
) -> io::Result<ModuleDescriptor> {
    let id = read_string(file, MAX_STRING_LEN)?
        .parse::<ModuleId>()
        .map_err(|err| invalid(err.to_string()))?;
    let kind = match read_u8(file)? {
        0 => ModuleKind::Block,
        1 => ModuleKind::Mob,
        2 => ModuleKind::Mechanic,
        3 => ModuleKind::Item,
        4 => ModuleKind::BlockEntity,
        5 => ModuleKind::Worldgen,
        6 => ModuleKind::Command,
        7 => ModuleKind::Gamerule,
        other => return Err(invalid(format!("unknown module kind discriminant {other}"))),
    };
    if id.kind() != kind {
        return Err(invalid(format!(
            "module {id} has kind {kind} but ID prefix says {}",
            id.kind()
        )));
    }

    let display_name = read_string(file, MAX_STRING_LEN)?;
    let min_protocol = read_u32(file)?;
    let max_protocol = read_u32(file)?;
    if min_protocol > max_protocol {
        return Err(invalid(format!(
            "module {id} has inverted protocol range {min_protocol}..={max_protocol}"
        )));
    }
    let default_enabled = read_bool(file, "default_enabled")?;
    let live_toggle = read_bool(file, "live_toggle")?;
    let behavior = match read_u8(file)? {
        0 => ModuleStatus::Generated,
        1 => ModuleStatus::Implemented,
        2 => ModuleStatus::Partial,
        3 => ModuleStatus::Unsupported,
        other => {
            return Err(invalid(format!(
                "unknown module behavior discriminant {other}"
            )))
        }
    };

    let dependency_count = checked_count(read_u16(file)? as u32)?;
    let mut dependencies = Vec::with_capacity(dependency_count);
    for _ in 0..dependency_count {
        let value = read_string(file, MAX_STRING_LEN)?;
        dependencies.push(
            value
                .parse::<ModuleId>()
                .map_err(|err| invalid(err.to_string()))?,
        );
    }

    let conflict_count = checked_count(read_u16(file)? as u32)?;
    let mut conflicts = Vec::with_capacity(conflict_count);
    for _ in 0..conflict_count {
        let value = read_string(file, MAX_STRING_LEN)?;
        conflicts.push(
            value
                .parse::<ModuleId>()
                .map_err(|err| invalid(err.to_string()))?,
        );
    }

    let native_component = match read_u8(file)? {
        0 => None,
        1 => Some(read_string(file, MAX_STRING_LEN)?),
        other => return Err(invalid(format!("invalid optional flag {other}"))),
    };

    let schema_json = read_string(file, MAX_SCHEMA_LEN)?;
    let config_schema = if schema_json.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&schema_json)
            .map_err(|err| invalid(format!("module {id} has invalid config schema: {err}")))?
    };

    let supported_protocols = ProtocolRange::new(min_protocol, max_protocol);
    if !supported_protocols.contains(protocol) {
        // A pack may describe modules that are unavailable on its own
        // canonical protocol, but the module describing the pack's protocol
        // must at least be well-formed. This is not an error; availability is
        // evaluated per client connection.
    }

    Ok(ModuleDescriptor {
        id,
        kind,
        display_name,
        supported_protocols,
        default_enabled,
        live_toggle,
        dependencies,
        conflicts,
        behavior,
        native_component,
        config_schema,
    })
}

fn read_bool(file: &mut Cursor<&[u8]>, field: &str) -> io::Result<bool> {
    match read_u8(file)? {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(invalid(format!("invalid boolean {other} for {field}"))),
    }
}

pub(crate) fn checked_count(value: u32) -> io::Result<usize> {
    let count = value as usize;
    if count > MAX_ENTRIES {
        return Err(invalid(format!(
            "entry count {count} exceeds limit {MAX_ENTRIES}"
        )));
    }
    Ok(count)
}

pub(crate) fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use talon_core::module::ModuleKind;

    const V2_FIXTURE: &[u8] = include_bytes!("../assets/v779.talon");

    #[test]
    fn loads_v779_fixture_with_modules() {
        let store = TalonAssetStore::from_bytes(V2_FIXTURE).expect("v2 pack loads");
        assert_eq!(store.format_version, 2);
        assert_eq!(store.protocol, 779);
        assert_eq!(store.release_version, "26.4.1");
        assert!(store.blocks.contains_key("minecraft:stone"));
        assert!(store.entities.contains_key("minecraft:zombie"));

        let zombie = store
            .module(&"mob:zombie".parse().expect("module id"))
            .expect("zombie module");
        assert_eq!(zombie.kind, ModuleKind::Mob);
        assert_eq!(zombie.behavior, ModuleStatus::Generated);
        assert!(!zombie.live_toggle);

        let gravity = store
            .module(&"mechanic:gravity".parse().expect("module id"))
            .expect("gravity module");
        assert!(gravity.live_toggle);
        assert!(gravity.default_enabled);
        assert_eq!(
            gravity.config_schema.get("type").and_then(|v| v.as_str()),
            Some("object")
        );
    }

    #[test]
    fn rejects_bad_format_version() {
        let mut bytes = V2_FIXTURE.to_vec();
        bytes[4..6].copy_from_slice(&99u16.to_be_bytes());
        let error = TalonAssetStore::from_bytes(&bytes).expect_err("bad version rejected");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_truncated_v2_pack() {
        let error = TalonAssetStore::from_bytes(&V2_FIXTURE[..V2_FIXTURE.len() / 2])
            .expect_err("truncated pack rejected");
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }
}
