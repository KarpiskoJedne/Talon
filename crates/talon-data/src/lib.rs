//! Versioned `.talon` data packs and registry access.
//!
//! Format v1 (`TALN`) is the original compact fixture format and remains
//! readable. Format v2 (`TAL2`) adds release metadata and module descriptors.
//! Format v3 (`TAL3`) adds a registry codec section for versioned network
//! registries. The Ruby pipeline encoder in `ruby/talon-pipeline` must stay
//! byte-for-byte compatible with the parsers in this crate.

#![forbid(unsafe_code)]

pub mod v1;
pub mod v2;
pub mod v3;

use std::collections::{BTreeMap, HashMap};
use std::io::{self, Cursor, Read};
use std::path::Path;

use talon_core::module::{ModuleDescriptor, ModuleId, ModuleKind, ModuleStatus};
use talon_core::protocol::{ProtocolRange, ProtocolVersion};

pub const MAGIC_V1: &[u8; 4] = b"TALN";
pub const MAGIC_V2: &[u8; 4] = b"TAL2";
pub const MAGIC_V3: &[u8; 4] = b"TAL3";

#[derive(Debug, Clone)]
pub struct EntityData {
    pub id: i32,
    pub health: f32,
    pub attack_damage: f32,
    pub movement_speed: f32,
}

/// One entry of a versioned network registry, in registry ID order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryEntry {
    pub name: String,
    /// Anonymous network NBT compound (root tag byte plus payload).
    pub nbt: Vec<u8>,
}

/// A network registry stored in registry order. The position of an entry in
/// [`Registry::entries`] is its protocol registry ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registry {
    pub name: String,
    pub entries: Vec<RegistryEntry>,
}

impl Registry {
    pub fn entry(&self, name: &str) -> Option<&RegistryEntry> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    pub fn id_of(&self, name: &str) -> Option<i32> {
        self.entries
            .iter()
            .position(|entry| entry.name == name)
            .and_then(|index| i32::try_from(index).ok())
    }
}

#[derive(Debug, Clone)]
pub struct TalonAssetStore {
    pub format_version: u16,
    pub protocol: u32,
    pub release_version: String,
    pub data_version: u32,
    pub blocks: HashMap<String, u32>,
    pub entities: HashMap<String, EntityData>,
    pub mechanics: HashMap<String, String>,
    pub modules: BTreeMap<ModuleId, ModuleDescriptor>,
    /// Versioned network registries, empty for formats without a registry
    /// codec section.
    pub registries: Vec<Registry>,
}

impl TalonAssetStore {
    /// Loads a compiled `.talon` pack from disk.
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let bytes = std::fs::read(path)?;
        Self::from_bytes(&bytes)
    }

    /// Parses format v1 (`TALN`), v2 (`TAL2`), or v3 (`TAL3`) from memory.
    pub fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < 4 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated .talon header",
            ));
        }

        match &bytes[..4] {
            magic if magic == MAGIC_V1 => {
                let mut store = v1::parse(bytes)?;
                store.modules = synthesize_modules(&store);
                Ok(store)
            }
            magic if magic == MAGIC_V2 => v2::parse(bytes),
            magic if magic == MAGIC_V3 => v3::parse(bytes),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid .talon magic bytes",
            )),
        }
    }

    pub fn protocol_version(&self) -> ProtocolVersion {
        ProtocolVersion::from_u32_unchecked(self.protocol)
    }

    pub fn modules(&self) -> impl Iterator<Item = &ModuleDescriptor> {
        self.modules.values()
    }

    pub fn module(&self, id: &ModuleId) -> Option<&ModuleDescriptor> {
        self.modules.get(id)
    }

    pub fn registry(&self, name: &str) -> Option<&Registry> {
        self.registries
            .iter()
            .find(|registry| registry.name == name)
    }
}

/// Builds a complete set of generated module descriptors for legacy v1 packs.
fn synthesize_modules(store: &TalonAssetStore) -> BTreeMap<ModuleId, ModuleDescriptor> {
    let mut modules = BTreeMap::new();
    let range = ProtocolRange::all_supported();

    for name in store.blocks.keys() {
        if let Some(id) = module_id_from_name("block", name) {
            let mut descriptor = ModuleDescriptor::new(id.clone(), ModuleKind::Block, name.clone());
            descriptor.supported_protocols = range;
            descriptor.behavior = ModuleStatus::Generated;
            modules.insert(id, descriptor);
        }
    }

    for name in store.entities.keys() {
        if let Some(id) = module_id_from_name("mob", name) {
            let mut descriptor = ModuleDescriptor::new(id.clone(), ModuleKind::Mob, name.clone());
            descriptor.supported_protocols = range;
            descriptor.behavior = ModuleStatus::Generated;
            descriptor.native_component = Some("mob:generic".to_owned());
            modules.insert(id, descriptor);
        }
    }

    for key in store.mechanics.keys() {
        if let Some(id) = module_id_from_name("mechanic", key) {
            let mut descriptor =
                ModuleDescriptor::new(id.clone(), ModuleKind::Mechanic, key.clone());
            descriptor.supported_protocols = range;
            descriptor.behavior = ModuleStatus::Generated;
            modules.insert(id, descriptor);
        }
    }

    modules
}

fn module_id_from_name(prefix: &str, raw: &str) -> Option<ModuleId> {
    let path = raw.rsplit_once(':').map(|(_, name)| name).unwrap_or(raw);
    if path.is_empty() {
        return None;
    }
    ModuleId::parse(format!("{prefix}:{path}")).ok()
}

pub(crate) fn read_u8(file: &mut Cursor<&[u8]>) -> io::Result<u8> {
    let mut buf = [0u8; 1];
    file.read_exact(&mut buf)?;
    Ok(buf[0])
}

pub(crate) fn read_u16(file: &mut Cursor<&[u8]>) -> io::Result<u16> {
    let mut buf = [0u8; 2];
    file.read_exact(&mut buf)?;
    Ok(u16::from_be_bytes(buf))
}

pub(crate) fn read_u32(file: &mut Cursor<&[u8]>) -> io::Result<u32> {
    let mut buf = [0u8; 4];
    file.read_exact(&mut buf)?;
    Ok(u32::from_be_bytes(buf))
}

pub(crate) fn read_i32(file: &mut Cursor<&[u8]>) -> io::Result<i32> {
    let mut buf = [0u8; 4];
    file.read_exact(&mut buf)?;
    Ok(i32::from_be_bytes(buf))
}

pub(crate) fn read_f32(file: &mut Cursor<&[u8]>) -> io::Result<f32> {
    let mut buf = [0u8; 4];
    file.read_exact(&mut buf)?;
    Ok(f32::from_be_bytes(buf))
}

pub(crate) fn read_string(file: &mut Cursor<&[u8]>, max_len: usize) -> io::Result<String> {
    let len = read_u16(file)? as usize;
    if len > max_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("string length {len} exceeds limit {max_len}"),
        ));
    }
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf)?;
    String::from_utf8(buf)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, format!("invalid UTF-8: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use talon_core::module::ModuleKind;

    const V1_FIXTURE: &[u8] = include_bytes!("../assets/legacy_v1.talon");

    #[test]
    fn loads_v1_pack_and_synthesizes_modules() {
        let store = TalonAssetStore::from_bytes(V1_FIXTURE).expect("v1 pack loads");
        assert_eq!(store.format_version, 1);
        assert_eq!(store.protocol, 765);
        assert_eq!(store.blocks.get("minecraft:stone"), Some(&1));
        assert_eq!(
            store.entities.get("minecraft:zombie").map(|e| e.id),
            Some(70)
        );
        assert!(store
            .modules
            .contains_key(&ModuleId::parse("block:stone").expect("id")));
        let zombie = store
            .module(&ModuleId::parse("mob:zombie").expect("id"))
            .expect("zombie module");
        assert_eq!(zombie.kind, ModuleKind::Mob);
        assert_eq!(zombie.behavior, ModuleStatus::Generated);
    }
}
