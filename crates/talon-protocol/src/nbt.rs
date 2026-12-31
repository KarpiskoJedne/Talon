//! Anonymous network NBT helpers for 1.20.2+ configuration packets.
//!
//! Network NBT in this era starts with the root tag type byte followed by the
//! payload, with no root name. Only the tag types needed to assemble registry
//! codecs and plain text components are written here.

use talon_data::Registry;

use crate::error::{ProtocolError, ProtocolResult};

const TAG_END: u8 = 0x00;
const TAG_INT: u8 = 0x03;
const TAG_STRING: u8 = 0x08;
const TAG_LIST: u8 = 0x09;
const TAG_COMPOUND: u8 = 0x0a;

fn write_tag_name(output: &mut Vec<u8>, tag: u8, name: &str) -> ProtocolResult<()> {
    let bytes = name.as_bytes();
    let length = u16::try_from(bytes.len()).map_err(|_| {
        ProtocolError::InvalidNbt(format!("tag name is too long: {} bytes", bytes.len()))
    })?;
    output.push(tag);
    output.extend_from_slice(&length.to_be_bytes());
    output.extend_from_slice(bytes);
    Ok(())
}

fn write_string_payload(output: &mut Vec<u8>, value: &str) -> ProtocolResult<()> {
    let bytes = value.as_bytes();
    let length = u16::try_from(bytes.len()).map_err(|_| {
        ProtocolError::InvalidNbt(format!("string is too long: {} bytes", bytes.len()))
    })?;
    output.extend_from_slice(&length.to_be_bytes());
    output.extend_from_slice(bytes);
    Ok(())
}

/// Encodes the 1.20.2+ configuration `registry_data` codec as an anonymous
/// root compound: `{ <registry>: { type: <registry>, value: [ {name, id,
/// element}, ... ] } }`. Entry IDs are their zero-based list index and the
/// stored per-entry NBT is embedded unchanged as each `element` compound.
pub fn encode_registry_codec(registries: &[Registry]) -> ProtocolResult<Vec<u8>> {
    let mut output = vec![TAG_COMPOUND];
    for registry in registries {
        if registry.name.is_empty() {
            return Err(ProtocolError::InvalidNbt(
                "registry name cannot be empty".to_owned(),
            ));
        }
        if registry.entries.iter().any(|entry| entry.name.is_empty()) {
            return Err(ProtocolError::InvalidNbt(format!(
                "registry {} contains an entry with an empty name",
                registry.name
            )));
        }
        let entry_count = i32::try_from(registry.entries.len()).map_err(|_| {
            ProtocolError::InvalidNbt(format!("registry {} has too many entries", registry.name))
        })?;

        write_tag_name(&mut output, TAG_COMPOUND, &registry.name)?;
        write_tag_name(&mut output, TAG_STRING, "type")?;
        write_string_payload(&mut output, &registry.name)?;
        write_tag_name(&mut output, TAG_LIST, "value")?;
        output.push(TAG_COMPOUND);
        output.extend_from_slice(&entry_count.to_be_bytes());

        for (index, entry) in registry.entries.iter().enumerate() {
            let id = i32::try_from(index).map_err(|_| {
                ProtocolError::InvalidNbt(format!(
                    "registry {} has too many entries",
                    registry.name
                ))
            })?;
            if entry.nbt.first() != Some(&TAG_COMPOUND) {
                return Err(ProtocolError::InvalidNbt(format!(
                    "registry {} entry {} must start with a compound tag (0x0a)",
                    registry.name, entry.name
                )));
            }

            // List elements of type compound are written as compound payloads
            // without a tag type or name.
            write_tag_name(&mut output, TAG_STRING, "name")?;
            write_string_payload(&mut output, &entry.name)?;
            write_tag_name(&mut output, TAG_INT, "id")?;
            output.extend_from_slice(&id.to_be_bytes());
            write_tag_name(&mut output, TAG_COMPOUND, "element")?;
            // The stored anonymous compound is the root tag byte followed by
            // the compound payload (including its end tag).
            output.extend_from_slice(&entry.nbt[1..]);
            // Close the entry compound payload in the `value` list.
            output.push(TAG_END);
        }

        // End of the registry compound (closes `value` list already complete).
        output.push(TAG_END);
    }
    // End of the root compound.
    output.push(TAG_END);
    Ok(output)
}

/// Encodes a plain text chat component (`{"text": "..."}`) as anonymous NBT.
pub fn encode_plain_text(text: &str) -> ProtocolResult<Vec<u8>> {
    let mut output = vec![TAG_COMPOUND];
    write_tag_name(&mut output, TAG_STRING, "text")?;
    write_string_payload(&mut output, text)?;
    output.push(TAG_END);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use md5::Digest;
    use talon_data::{RegistryEntry, TalonAssetStore};

    const V765_FIXTURE: &[u8] = include_bytes!("../../talon-data/assets/v765.talon");

    #[test]
    fn encodes_plain_text_component_like_vanilla() {
        let bytes = encode_plain_text("Talon").expect("encode");
        assert_eq!(
            bytes,
            vec![
                0x0a, 0x08, 0x00, 0x04, b't', b'e', b'x', b't', 0x00, 0x05, b'T', b'a', b'l', b'o',
                b'n', 0x00
            ]
        );
    }

    #[test]
    fn encodes_single_registry_entry_matching_reference_layout() {
        let element_nbt = encode_plain_text("bar").expect("text nbt");
        let registries = vec![Registry {
            name: "minecraft:test".to_owned(),
            entries: vec![RegistryEntry {
                name: "minecraft:entry".to_owned(),
                nbt: element_nbt.clone(),
            }],
        }];
        let bytes = encode_registry_codec(&registries).expect("encode");
        let mut expected = vec![0x0a];
        // Root compound: "minecraft:test" -> { type, value }
        expected.extend_from_slice(&[0x0a, 0x00, 0x0e]);
        expected.extend_from_slice(b"minecraft:test");
        expected.extend_from_slice(&[0x08, 0x00, 0x04]);
        expected.extend_from_slice(b"type");
        expected.extend_from_slice(&[0x00, 0x0e]);
        expected.extend_from_slice(b"minecraft:test");
        expected.extend_from_slice(&[0x09, 0x00, 0x05]);
        expected.extend_from_slice(b"value");
        expected.extend_from_slice(&[0x0a, 0x00, 0x00, 0x00, 0x01]);
        // element 0: { name, id, element }
        expected.extend_from_slice(&[0x08, 0x00, 0x04]);
        expected.extend_from_slice(b"name");
        expected.extend_from_slice(&[0x00, 0x0f]);
        expected.extend_from_slice(b"minecraft:entry");
        expected.extend_from_slice(&[0x03, 0x00, 0x02]);
        expected.extend_from_slice(b"id");
        expected.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
        expected.extend_from_slice(&[0x0a, 0x00, 0x07]);
        expected.extend_from_slice(b"element");
        expected.extend_from_slice(&element_nbt[1..]);
        // Close entry compound, registry compound, and root compound.
        expected.push(0x00);
        expected.push(0x00);
        expected.push(0x00);
        assert_eq!(bytes, expected);
    }

    #[test]
    fn assembles_v765_fixture_codec_byte_for_byte_like_reference() {
        let store = TalonAssetStore::from_bytes(V765_FIXTURE).expect("fixture parses");
        let codec = encode_registry_codec(&store.registries).expect("encode");
        assert_eq!(codec.len(), 39_306);
        let digest = md5::Md5::digest(&codec);
        assert_eq!(
            format!("{digest:x}"),
            "2e618b58f4943e5ba4e53a5336337dd0",
            "assembled registry codec must match the 1.20.4 reference codec"
        );
    }

    #[test]
    fn rejects_non_compound_entry_nbt() {
        let registries = vec![Registry {
            name: "minecraft:test".to_owned(),
            entries: vec![RegistryEntry {
                name: "minecraft:entry".to_owned(),
                nbt: vec![0x08, 0x00, 0x00],
            }],
        }];
        let error = encode_registry_codec(&registries).expect_err("non-compound rejected");
        assert!(matches!(error, ProtocolError::InvalidNbt(_)));
    }
}
