//! Anonymous network NBT helpers for 1.20.2+ configuration packets.
//!
//! Network NBT in this era starts with the root tag type byte followed by the
//! payload, with no root name. Only the tag types needed to assemble registry
//! codecs and plain text components are written here.

use talon_data::{Registry, RegistryEntry};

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

// ---------------------------------------------------------------------------
// Decoding
// ---------------------------------------------------------------------------

/// A parsed network NBT value (the subset used by registry codecs and
/// plain text components).
#[derive(Debug, Clone, PartialEq)]
enum NbtValue {
    String(String),
    Int(i32),
    Byte(u8),
    Short(i16),
    Long(i64),
    Float(f32),
    Double(f64),
    Compound(Vec<(String, NbtValue)>),
    List(Vec<NbtValue>),
}

struct NbtParser<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> NbtParser<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.data.get(self.pos).copied();
        if byte.is_some() {
            self.pos += 1;
        }
        byte
    }

    fn read_u8(&mut self) -> ProtocolResult<u8> {
        if self.pos + 1 > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let value = self.data[self.pos];
        self.pos += 1;
        Ok(value)
    }

    fn read_i16(&mut self) -> ProtocolResult<i16> {
        if self.pos + 2 > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let value = i16::from_be_bytes(
            self.data[self.pos..self.pos + 2]
                .try_into()
                .expect("2 bytes"),
        );
        self.pos += 2;
        Ok(value)
    }

    fn read_i32(&mut self) -> ProtocolResult<i32> {
        if self.pos + 4 > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let value = i32::from_be_bytes(
            self.data[self.pos..self.pos + 4]
                .try_into()
                .expect("4 bytes"),
        );
        self.pos += 4;
        Ok(value)
    }

    fn read_i64(&mut self) -> ProtocolResult<i64> {
        if self.pos + 8 > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let value = i64::from_be_bytes(
            self.data[self.pos..self.pos + 8]
                .try_into()
                .expect("8 bytes"),
        );
        self.pos += 8;
        Ok(value)
    }

    fn read_f32(&mut self) -> ProtocolResult<f32> {
        if self.pos + 4 > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let value = f32::from_be_bytes(
            self.data[self.pos..self.pos + 4]
                .try_into()
                .expect("4 bytes"),
        );
        self.pos += 4;
        Ok(value)
    }

    fn read_f64(&mut self) -> ProtocolResult<f64> {
        if self.pos + 8 > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let value = f64::from_be_bytes(
            self.data[self.pos..self.pos + 8]
                .try_into()
                .expect("8 bytes"),
        );
        self.pos += 8;
        Ok(value)
    }

    fn read_u16(&mut self) -> ProtocolResult<u16> {
        if self.pos + 2 > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let value = u16::from_be_bytes([self.data[self.pos], self.data[self.pos + 1]]);
        self.pos += 2;
        Ok(value)
    }

    fn read_string(&mut self) -> ProtocolResult<String> {
        let length = self.read_u16()? as usize;
        if self.pos + length > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let value = String::from_utf8(self.data[self.pos..self.pos + length].to_vec())
            .map_err(|_| ProtocolError::InvalidUtf8("invalid UTF-8 in NBT string".to_owned()))?;
        self.pos += length;
        Ok(value)
    }

    fn read_tag_name(&mut self) -> ProtocolResult<(u8, String)> {
        let tag = self.bump().ok_or(ProtocolError::UnexpectedEof)?;
        let length = self.read_u16()? as usize;
        if self.pos + length > self.data.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let name = String::from_utf8(self.data[self.pos..self.pos + length].to_vec())
            .map_err(|_| ProtocolError::InvalidUtf8("invalid UTF-8 in NBT name".to_owned()))?;
        self.pos += length;
        Ok((tag, name))
    }

    fn parse_value(&mut self) -> ProtocolResult<NbtValue> {
        let tag = self.bump().ok_or(ProtocolError::UnexpectedEof)?;
        self.parse_typed(tag)
    }

    fn parse_typed(&mut self, tag: u8) -> ProtocolResult<NbtValue> {
        match tag {
            0x01 => Ok(NbtValue::Byte(self.read_u8()?)),
            0x02 => Ok(NbtValue::Short(self.read_i16()?)),
            0x03 => Ok(NbtValue::Int(self.read_i32()?)),
            0x04 => Ok(NbtValue::Long(self.read_i64()?)),
            0x05 => Ok(NbtValue::Float(self.read_f32()?)),
            0x06 => Ok(NbtValue::Double(self.read_f64()?)),
            0x08 => Ok(NbtValue::String(self.read_string()?)),
            0x09 => {
                // Lists in this anonymous NBT dialect are framed by a
                // compound tag byte before the element count.
                let list_tag = self.bump().ok_or(ProtocolError::UnexpectedEof)?;
                if list_tag != TAG_COMPOUND {
                    return Err(ProtocolError::InvalidNbt(format!(
                        "list must be framed by 0x0a, got 0x{list_tag:02x}"
                    )));
                }
                let count = self.read_i32()?;
                let count = usize::try_from(count)
                    .map_err(|_| ProtocolError::InvalidNbt("negative list count".to_owned()))?;
                let mut items = Vec::new();
                for _ in 0..count {
                    // List elements of compound type are anonymous compound
                    // bodies (entries terminated by the end tag).
                    items.push(NbtValue::Compound(self.parse_compound_body()?));
                }
                Ok(NbtValue::List(items))
            }
            0x0a => Ok(NbtValue::Compound(self.parse_compound_body()?)),
            other => Err(ProtocolError::InvalidNbt(format!(
                "unsupported NBT tag: {other:#x}"
            ))),
        }
    }

    fn parse_compound_body(&mut self) -> ProtocolResult<Vec<(String, NbtValue)>> {
        let mut entries = Vec::new();
        loop {
            if self.peek() == Some(0x00) {
                self.bump();
                break;
            }
            let (tag, name) = self.read_tag_name()?;
            let value = self.parse_typed(tag)?;
            entries.push((name, value));
        }
        Ok(entries)
    }
}

/// Parses one anonymous NBT value from the payload; the whole payload must
/// be consumed.
fn parse_anonymous_nbt(payload: &[u8]) -> ProtocolResult<NbtValue> {
    let mut parser = NbtParser::new(payload);
    let value = parser.parse_value()?;
    if parser.pos != payload.len() {
        return Err(ProtocolError::TrailingBytes(payload.len() - parser.pos));
    }
    Ok(value)
}

fn nbt_value_tag(value: &NbtValue) -> u8 {
    match value {
        NbtValue::String(_) => TAG_STRING,
        NbtValue::Int(_) => TAG_INT,
        NbtValue::Byte(_) => 0x01,
        NbtValue::Short(_) => 0x02,
        NbtValue::Long(_) => 0x04,
        NbtValue::Float(_) => 0x05,
        NbtValue::Double(_) => 0x06,
        NbtValue::Compound(_) => TAG_COMPOUND,
        NbtValue::List(_) => TAG_LIST,
    }
}

fn write_value_payload(output: &mut Vec<u8>, value: &NbtValue) -> ProtocolResult<()> {
    match value {
        NbtValue::String(text) => {
            let bytes = text.as_bytes();
            let length = u16::try_from(bytes.len())
                .map_err(|_| ProtocolError::InvalidNbt("string too long".to_owned()))?;
            output.extend_from_slice(&length.to_be_bytes());
            output.extend_from_slice(bytes);
        }
        NbtValue::Int(id) => {
            output.extend_from_slice(&id.to_be_bytes());
        }
        NbtValue::Byte(byte) => {
            output.push(*byte);
        }
        NbtValue::Short(short) => {
            output.extend_from_slice(&short.to_be_bytes());
        }
        NbtValue::Long(id) => {
            output.extend_from_slice(&id.to_be_bytes());
        }
        NbtValue::Float(float) => {
            output.extend_from_slice(&float.to_be_bytes());
        }
        NbtValue::Double(double) => {
            output.extend_from_slice(&double.to_be_bytes());
        }
        NbtValue::List(items) => {
            // Lists are framed by a compound tag byte before the count.
            output.push(TAG_COMPOUND);
            let count = i32::try_from(items.len())
                .map_err(|_| ProtocolError::InvalidNbt("too many list items".to_owned()))?;
            output.extend_from_slice(&count.to_be_bytes());
            for item in items {
                write_full_value(output, item)?;
            }
        }
        NbtValue::Compound(entries) => {
            for (name, value) in entries {
                output.push(nbt_value_tag(value));
                let name_bytes = name.as_bytes();
                let length = u16::try_from(name_bytes.len())
                    .map_err(|_| ProtocolError::InvalidNbt("name too long".to_owned()))?;
                output.extend_from_slice(&length.to_be_bytes());
                output.extend_from_slice(name_bytes);
                write_value_payload(output, value)?;
            }
            output.push(TAG_END);
        }
    }
    Ok(())
}

fn write_full_value(output: &mut Vec<u8>, value: &NbtValue) -> ProtocolResult<()> {
    output.push(nbt_value_tag(value));
    write_value_payload(output, value)
}

/// Serializes a compound value back into its full anonymous NBT bytes
/// (root tag byte, entries, end tag).
fn compound_anonymous_bytes(value: &NbtValue) -> ProtocolResult<Vec<u8>> {
    let entries = match value {
        NbtValue::Compound(entries) => entries,
        _ => {
            return Err(ProtocolError::InvalidNbt(
                "expected a compound value".to_owned(),
            ))
        }
    };
    let mut bytes = Vec::new();
    bytes.push(TAG_COMPOUND);
    for (name, value) in entries {
        bytes.push(nbt_value_tag(value));
        let name_bytes = name.as_bytes();
        let length = u16::try_from(name_bytes.len())
            .map_err(|_| ProtocolError::InvalidNbt("name too long".to_owned()))?;
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.extend_from_slice(name_bytes);
        write_value_payload(&mut bytes, value)?;
    }
    bytes.push(TAG_END);
    Ok(bytes)
}

/// Decodes a registry codec payload produced by [`encode_registry_codec`]
/// into the original `Vec<Registry>`.
pub fn decode_registry_codec(payload: &[u8]) -> ProtocolResult<Vec<Registry>> {
    let root = parse_anonymous_nbt(payload)?;
    let root_entries = match root {
        NbtValue::Compound(entries) => entries,
        _ => {
            return Err(ProtocolError::InvalidNbt(
                "registry codec root must be a compound".to_owned(),
            ))
        }
    };
    let mut registries = Vec::new();
    for (registry_name, value) in root_entries {
        // `value` is owned: the registry compound.
        let registry_entries = match value {
            NbtValue::Compound(entries) => entries,
            _ => {
                return Err(ProtocolError::InvalidNbt(format!(
                    "registry {registry_name} must be a compound"
                )))
            }
        };
        let mut registry_type: Option<NbtValue> = None;
        let mut registry_value: Option<NbtValue> = None;
        for (name, value) in registry_entries {
            match name.as_str() {
                "type" => registry_type = Some(value),
                "value" => registry_value = Some(value),
                _ => {
                    return Err(ProtocolError::InvalidNbt(format!(
                        "unexpected field {name} in registry {registry_name}"
                    )))
                }
            }
        }
        match registry_type {
            Some(NbtValue::String(text)) if text == registry_name => {}
            _ => {
                return Err(ProtocolError::InvalidNbt(format!(
                    "registry {registry_name} type must match its name"
                )))
            }
        }
        let items = match registry_value {
            Some(NbtValue::List(items)) => items,
            _ => {
                return Err(ProtocolError::InvalidNbt(format!(
                    "registry {registry_name} value must be a list"
                )))
            }
        };
        let mut registry = Registry {
            name: registry_name.clone(),
            entries: Vec::new(),
        };
        for (index, item) in items.into_iter().enumerate() {
            let entry_entries = match item {
                NbtValue::Compound(entries) => entries,
                _ => {
                    return Err(ProtocolError::InvalidNbt(format!(
                        "registry {registry_name} entry {index} must be a compound"
                    )))
                }
            };
            let mut entry_name: Option<String> = None;
            let mut entry_id: Option<i32> = None;
            let mut element: Option<NbtValue> = None;
            for (name, value) in entry_entries {
                match name.as_str() {
                    "name" => match value {
                        NbtValue::String(text) => entry_name = Some(text),
                        _ => {
                            return Err(ProtocolError::InvalidNbt(format!(
                                "registry {registry_name} entry {index} name must be a string"
                            )))
                        }
                    },
                    "id" => match value {
                        NbtValue::Int(id) => entry_id = Some(id),
                        _ => {
                            return Err(ProtocolError::InvalidNbt(format!(
                                "registry {registry_name} entry {index} id must be an int"
                            )))
                        }
                    },
                    "element" => element = Some(value),
                    _ => {
                        return Err(ProtocolError::InvalidNbt(format!(
                            "unexpected field {name} in registry {registry_name} entry {index}"
                        )))
                    }
                }
            }
            if entry_id != Some(index as i32) {
                return Err(ProtocolError::InvalidNbt(format!(
                    "registry {registry_name} entry {index} id must equal its index"
                )));
            }
            let entry_name = entry_name.ok_or_else(|| {
                ProtocolError::InvalidNbt(format!(
                    "registry {registry_name} entry {index} missing name"
                ))
            })?;
            let element_value = element.ok_or_else(|| {
                ProtocolError::InvalidNbt(format!(
                    "registry {registry_name} entry {index} missing element"
                ))
            })?;
            let element_bytes = compound_anonymous_bytes(&element_value)?;
            registry.entries.push(RegistryEntry {
                name: entry_name,
                nbt: element_bytes,
            });
        }
        registries.push(registry);
    }
    Ok(registries)
}

/// Decodes a plain text chat component (`{"text": "..."}`) from an
/// anonymous NBT payload.
pub fn decode_plain_text(payload: &[u8]) -> ProtocolResult<String> {
    let root = parse_anonymous_nbt(payload)?;
    let entries = match root {
        NbtValue::Compound(entries) => entries,
        _ => {
            return Err(ProtocolError::InvalidNbt(
                "plain text must be a compound".to_owned(),
            ))
        }
    };
    if entries.len() != 1 {
        return Err(ProtocolError::InvalidNbt(
            "plain text must have exactly one entry".to_owned(),
        ));
    }
    let (name, value) = &entries[0];
    if name != "text" {
        return Err(ProtocolError::InvalidNbt(format!(
            "plain text entry must be named text, got {name}"
        )));
    }
    match value {
        NbtValue::String(text) => Ok(text.clone()),
        _ => Err(ProtocolError::InvalidNbt(
            "plain text value must be a string".to_owned(),
        )),
    }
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

    #[test]
    fn decodes_registry_codec_roundtrip() {
        let element_nbt = encode_plain_text("bar").expect("text nbt");
        let registries = vec![Registry {
            name: "minecraft:test".to_owned(),
            entries: vec![RegistryEntry {
                name: "minecraft:entry".to_owned(),
                nbt: element_nbt.clone(),
            }],
        }];
        let codec = encode_registry_codec(&registries).expect("encode");
        let decoded = decode_registry_codec(&codec).expect("decode");
        assert_eq!(decoded, registries);
    }

    #[test]
    fn decodes_plain_text_component() {
        let bytes = encode_plain_text("Talon").expect("encode");
        assert_eq!(decode_plain_text(&bytes).expect("decode"), "Talon");
    }
}
