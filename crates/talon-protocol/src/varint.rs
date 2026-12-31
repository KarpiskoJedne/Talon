use crate::error::{ProtocolError, ProtocolResult};

/// Maximum encoded size of a Minecraft VarInt.
pub const MAX_VARINT_BYTES: usize = 5;

/// Appends a signed 32-bit value encoded using Minecraft's VarInt scheme.
pub fn write_varint(output: &mut Vec<u8>, value: i32) {
    let mut value = value as u32;
    loop {
        if value & !0x7F == 0 {
            output.push(value as u8);
            return;
        }
        output.push(((value & 0x7F) | 0x80) as u8);
        value >>= 7;
    }
}

/// Returns the number of bytes a VarInt will occupy.
pub fn varint_len(value: i32) -> usize {
    let mut value = value as u32;
    let mut len = 1;
    while value & !0x7F != 0 {
        value >>= 7;
        len += 1;
    }
    len
}

/// Reads a VarInt from the beginning of `input`.
pub fn read_varint(input: &[u8]) -> ProtocolResult<(i32, usize)> {
    let mut result: u32 = 0;
    let mut shift = 0;
    let mut position = 0;

    while position < input.len() {
        if position >= MAX_VARINT_BYTES {
            return Err(ProtocolError::VarIntTooBig);
        }
        let byte = input[position];
        position += 1;
        result |= u32::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok((result as i32, position));
        }
        shift += 7;
    }

    Err(ProtocolError::UnexpectedEof)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_known_examples() {
        let cases = [
            (0, vec![0x00]),
            (1, vec![0x01]),
            (127, vec![0x7F]),
            (128, vec![0x80, 0x01]),
            (255, vec![0xFF, 0x01]),
            (25565, vec![0xDD, 0xC7, 0x01]),
            (-1, vec![0xFF, 0xFF, 0xFF, 0xFF, 0x0F]),
            (i32::MIN, vec![0x80, 0x80, 0x80, 0x80, 0x08]),
        ];

        for (value, expected) in cases {
            let mut output = Vec::new();
            write_varint(&mut output, value);
            assert_eq!(output, expected, "encoding {value}");
            assert_eq!(varint_len(value), expected.len());
            let (decoded, used) = read_varint(&output).expect("decode");
            assert_eq!(decoded, value);
            assert_eq!(used, expected.len());
        }
    }

    #[test]
    fn rejects_overlong_varint() {
        let bytes = [0x80, 0x80, 0x80, 0x80, 0x80, 0x01];
        assert!(matches!(
            read_varint(&bytes),
            Err(ProtocolError::VarIntTooBig)
        ));
    }

    #[test]
    fn rejects_truncated_varint() {
        assert!(matches!(
            read_varint(&[0x80]),
            Err(ProtocolError::UnexpectedEof)
        ));
    }

    #[test]
    fn reads_prefix_and_ignores_trailing_bytes() {
        let bytes = [0xAC, 0x02, 0xFF];
        let (value, used) = read_varint(&bytes).expect("decode");
        assert_eq!(value, 300);
        assert_eq!(used, 2);
    }
}
