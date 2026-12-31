use crate::error::{ProtocolError, ProtocolResult};
use crate::varint::{read_varint, write_varint};

const DEFAULT_MAX_STRING_BYTES: usize = 32_767 * 4;

/// Bounds-checked reader for a packet payload.
#[derive(Debug, Clone)]
pub struct PacketReader<'a> {
    input: &'a [u8],
    position: usize,
}

impl<'a> PacketReader<'a> {
    pub fn new(input: &'a [u8]) -> Self {
        Self { input, position: 0 }
    }

    pub fn position(&self) -> usize {
        self.position
    }

    pub fn remaining(&self) -> usize {
        self.input.len().saturating_sub(self.position)
    }

    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub fn read_exact(&mut self, length: usize) -> ProtocolResult<&'a [u8]> {
        let end = self
            .position
            .checked_add(length)
            .ok_or(ProtocolError::UnexpectedEof)?;
        if end > self.input.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let slice = &self.input[self.position..end];
        self.position = end;
        Ok(slice)
    }

    pub fn read_u8(&mut self) -> ProtocolResult<u8> {
        Ok(self.read_exact(1)?[0])
    }

    pub fn read_bool(&mut self) -> ProtocolResult<bool> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(ProtocolError::InvalidBoolean(value)),
        }
    }

    pub fn read_i8(&mut self) -> ProtocolResult<i8> {
        Ok(self.read_u8()? as i8)
    }

    pub fn read_u16(&mut self) -> ProtocolResult<u16> {
        let bytes = self.read_exact(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    pub fn read_i32(&mut self) -> ProtocolResult<i32> {
        let bytes = self.read_exact(4)?;
        Ok(i32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn read_i64(&mut self) -> ProtocolResult<i64> {
        let bytes = self.read_exact(8)?;
        let mut array = [0u8; 8];
        array.copy_from_slice(bytes);
        Ok(i64::from_be_bytes(array))
    }

    pub fn read_f32(&mut self) -> ProtocolResult<f32> {
        let bytes = self.read_exact(4)?;
        Ok(f32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    pub fn read_f64(&mut self) -> ProtocolResult<f64> {
        let bytes = self.read_exact(8)?;
        let mut array = [0u8; 8];
        array.copy_from_slice(bytes);
        Ok(f64::from_be_bytes(array))
    }

    pub fn read_varint(&mut self) -> ProtocolResult<i32> {
        let (value, used) = read_varint(&self.input[self.position..])?;
        self.position += used;
        Ok(value)
    }

    pub fn read_uuid(&mut self) -> ProtocolResult<[u8; 16]> {
        let bytes = self.read_exact(16)?;
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(bytes);
        Ok(uuid)
    }

    pub fn read_string(&mut self, max_bytes: usize) -> ProtocolResult<String> {
        let length = self.read_varint()?;
        if length < 0 {
            return Err(ProtocolError::InvalidLength(i64::from(length)));
        }
        let length = length as usize;
        if length > max_bytes {
            return Err(ProtocolError::StringTooLong {
                length,
                maximum: max_bytes,
            });
        }
        let bytes = self.read_exact(length)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|err| ProtocolError::InvalidUtf8(err.to_string()))
    }

    pub fn read_default_string(&mut self) -> ProtocolResult<String> {
        self.read_string(DEFAULT_MAX_STRING_BYTES)
    }

    pub fn read_bytes(&mut self, length: usize) -> ProtocolResult<Vec<u8>> {
        Ok(self.read_exact(length)?.to_vec())
    }

    pub fn read_remaining(&mut self) -> &'a [u8] {
        let remaining = &self.input[self.position..];
        self.position = self.input.len();
        remaining
    }

    pub fn finish(self) -> ProtocolResult<()> {
        if self.position == self.input.len() {
            Ok(())
        } else {
            Err(ProtocolError::TrailingBytes(
                self.input.len() - self.position,
            ))
        }
    }
}

/// Append-only writer for packet payloads.
#[derive(Debug, Default, Clone)]
pub struct PacketWriter {
    buffer: Vec<u8>,
}

impl PacketWriter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buffer: Vec::with_capacity(capacity),
        }
    }

    pub fn write_u8(&mut self, value: u8) {
        self.buffer.push(value);
    }

    pub fn write_bool(&mut self, value: bool) {
        self.buffer.push(u8::from(value));
    }

    pub fn write_i8(&mut self, value: i8) {
        self.write_u8(value as u8);
    }

    pub fn write_u16(&mut self, value: u16) {
        self.buffer.extend_from_slice(&value.to_be_bytes());
    }

    pub fn write_i16(&mut self, value: i16) {
        self.buffer.extend_from_slice(&value.to_be_bytes());
    }

    pub fn write_i32(&mut self, value: i32) {
        self.buffer.extend_from_slice(&value.to_be_bytes());
    }

    pub fn write_i64(&mut self, value: i64) {
        self.buffer.extend_from_slice(&value.to_be_bytes());
    }

    pub fn write_f32(&mut self, value: f32) {
        self.buffer.extend_from_slice(&value.to_be_bytes());
    }

    pub fn write_f64(&mut self, value: f64) {
        self.buffer.extend_from_slice(&value.to_be_bytes());
    }

    pub fn write_varint(&mut self, value: i32) {
        write_varint(&mut self.buffer, value);
    }

    pub fn write_uuid(&mut self, uuid: &[u8; 16]) {
        self.buffer.extend_from_slice(uuid);
    }

    pub fn write_string(&mut self, value: &str) {
        self.write_varint(value.len() as i32);
        self.buffer.extend_from_slice(value.as_bytes());
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.buffer
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_primitives() {
        let uuid = [7u8; 16];
        let mut writer = PacketWriter::new();
        writer.write_u8(42);
        writer.write_bool(true);
        writer.write_u16(25565);
        writer.write_i64(-123456789);
        writer.write_varint(300);
        writer.write_string("Talon");
        writer.write_uuid(&uuid);
        writer.write_bytes(&[1, 2, 3]);

        let bytes = writer.into_vec();
        let mut reader = PacketReader::new(&bytes);
        assert_eq!(reader.read_u8().expect("u8"), 42);
        assert!(reader.read_bool().expect("bool"));
        assert_eq!(reader.read_u16().expect("u16"), 25565);
        assert_eq!(reader.read_i64().expect("i64"), -123456789);
        assert_eq!(reader.read_varint().expect("varint"), 300);
        assert_eq!(reader.read_string(16).expect("string"), "Talon");
        assert_eq!(reader.read_uuid().expect("uuid"), uuid);
        assert_eq!(reader.read_bytes(3).expect("bytes"), vec![1, 2, 3]);
        reader.finish().expect("fully consumed");
    }

    #[test]
    fn rejects_oversized_and_truncated_strings() {
        let mut reader = PacketReader::new(&[0x05, b'a', b'b']);
        assert!(matches!(
            reader.read_string(16),
            Err(ProtocolError::UnexpectedEof)
        ));

        let mut reader = PacketReader::new(&[0x05, b'a', b'b', b'c', b'd', b'e']);
        assert!(matches!(
            reader.read_string(3),
            Err(ProtocolError::StringTooLong { .. })
        ));
    }

    #[test]
    fn reports_trailing_bytes() {
        let reader = PacketReader::new(&[1, 2]);
        assert!(matches!(
            reader.finish(),
            Err(ProtocolError::TrailingBytes(2))
        ));
    }
}
