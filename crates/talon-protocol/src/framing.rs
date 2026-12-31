use std::io::{Read, Write};

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

use crate::error::{ProtocolError, ProtocolResult};
use crate::varint::{read_varint, write_varint};

/// Default maximum uncompressed packet length (2 MiB).
pub const DEFAULT_MAX_PACKET_SIZE: usize = 2 * 1024 * 1024;
const FRAME_OVERHEAD_ALLOWANCE: usize = 1024;

/// A decoded Minecraft packet: packet ID plus payload bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub id: i32,
    pub payload: Vec<u8>,
}

/// Encodes and decodes length-prefixed Minecraft packets, optionally using the
/// compressed format negotiated after login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameCodec {
    compression_threshold: Option<u32>,
    max_packet_size: usize,
}

impl Default for FrameCodec {
    fn default() -> Self {
        Self::uncompressed()
    }
}

impl FrameCodec {
    pub const fn uncompressed() -> Self {
        Self {
            compression_threshold: None,
            max_packet_size: DEFAULT_MAX_PACKET_SIZE,
        }
    }

    pub const fn new(compression_threshold: Option<u32>, max_packet_size: usize) -> Self {
        Self {
            compression_threshold,
            max_packet_size,
        }
    }

    pub const fn compression_threshold(&self) -> Option<u32> {
        self.compression_threshold
    }

    pub const fn max_packet_size(&self) -> usize {
        self.max_packet_size
    }

    pub const fn with_compression(mut self, threshold: u32) -> Self {
        self.compression_threshold = Some(threshold);
        self
    }

    pub const fn without_compression(mut self) -> Self {
        self.compression_threshold = None;
        self
    }

    /// Returns the complete wire frame, including the outer length prefix.
    pub fn encode(&self, packet_id: i32, payload: &[u8]) -> ProtocolResult<Vec<u8>> {
        let body = self.encode_body(packet_id, payload)?;
        let mut frame = Vec::with_capacity(body.len() + 5);
        write_varint(&mut frame, body.len() as i32);
        frame.extend_from_slice(&body);
        Ok(frame)
    }

    /// Returns the frame body after the outer length prefix.
    pub fn encode_body(&self, packet_id: i32, payload: &[u8]) -> ProtocolResult<Vec<u8>> {
        let mut uncompressed = Vec::with_capacity(5 + payload.len());
        write_varint(&mut uncompressed, packet_id);
        uncompressed.extend_from_slice(payload);

        if uncompressed.len() > self.max_packet_size {
            return Err(ProtocolError::PacketTooLarge(uncompressed.len()));
        }

        let threshold = self.compression_threshold.map(|value| value as usize);
        let mut body = Vec::new();
        match threshold {
            None => body.extend_from_slice(&uncompressed),
            Some(threshold) if uncompressed.len() >= threshold => {
                let compressed = compress_zlib(&uncompressed)?;
                write_varint(&mut body, uncompressed.len() as i32);
                body.extend_from_slice(&compressed);
            }
            Some(_) => {
                write_varint(&mut body, 0);
                body.extend_from_slice(&uncompressed);
            }
        }

        let frame_limit = self
            .max_packet_size
            .saturating_add(FRAME_OVERHEAD_ALLOWANCE);
        if body.len() > frame_limit {
            return Err(ProtocolError::PacketTooLarge(body.len()));
        }
        Ok(body)
    }

    /// Decodes a frame body that has already had its outer length removed.
    pub fn decode_body(&self, body: &[u8]) -> ProtocolResult<Packet> {
        let frame_limit = self
            .max_packet_size
            .saturating_add(FRAME_OVERHEAD_ALLOWANCE);
        if body.len() > frame_limit {
            return Err(ProtocolError::PacketTooLarge(body.len()));
        }

        let mut data = Vec::new();
        match self.compression_threshold {
            None => data.extend_from_slice(body),
            Some(_) => {
                let (declared, used) = read_varint(body)?;
                if declared < 0 {
                    return Err(ProtocolError::InvalidLength(i64::from(declared)));
                }
                let declared = declared as usize;
                if declared == 0 {
                    data.extend_from_slice(&body[used..]);
                } else {
                    if declared > self.max_packet_size {
                        return Err(ProtocolError::PacketTooLarge(declared));
                    }
                    let decompressed = decompress_zlib_exact(&body[used..], declared)?;
                    data = decompressed;
                }
            }
        }

        if data.len() > self.max_packet_size {
            return Err(ProtocolError::PacketTooLarge(data.len()));
        }
        let (id, used) = read_varint(&data)?;
        let payload = data[used..].to_vec();
        Ok(Packet { id, payload })
    }

    /// Decodes one complete frame from a slice and returns the packet plus the
    /// number of bytes consumed.
    pub fn decode_frame(&self, frame: &[u8]) -> ProtocolResult<(Packet, usize)> {
        let (length, prefix) = read_varint(frame)?;
        if length < 0 {
            return Err(ProtocolError::InvalidLength(i64::from(length)));
        }
        let length = length as usize;
        let frame_limit = self
            .max_packet_size
            .saturating_add(FRAME_OVERHEAD_ALLOWANCE);
        if length > frame_limit {
            return Err(ProtocolError::PacketTooLarge(length));
        }
        let end = prefix
            .checked_add(length)
            .ok_or(ProtocolError::UnexpectedEof)?;
        if end > frame.len() {
            return Err(ProtocolError::UnexpectedEof);
        }
        let packet = self.decode_body(&frame[prefix..end])?;
        Ok((packet, end))
    }
}

fn compress_zlib(input: &[u8]) -> ProtocolResult<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(6));
    encoder
        .write_all(input)
        .map_err(|err| ProtocolError::Compression(err.to_string()))?;
    encoder
        .finish()
        .map_err(|err| ProtocolError::Compression(err.to_string()))
}

fn decompress_zlib_exact(input: &[u8], expected: usize) -> ProtocolResult<Vec<u8>> {
    let decoder = ZlibDecoder::new(input);
    let mut output = Vec::with_capacity(expected.min(4096));
    let mut limited = decoder.take((expected as u64).saturating_add(1));
    limited
        .read_to_end(&mut output)
        .map_err(|err| ProtocolError::Compression(err.to_string()))?;
    if output.len() != expected {
        return Err(ProtocolError::CompressionLengthMismatch {
            declared: expected,
            actual: output.len(),
        });
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_uncompressed() {
        let codec = FrameCodec::uncompressed();
        let frame = codec.encode(0x00, b"hello").expect("encode");
        let (packet, used) = codec.decode_frame(&frame).expect("decode");
        assert_eq!(used, frame.len());
        assert_eq!(packet.id, 0);
        assert_eq!(packet.payload, b"hello");
    }

    #[test]
    fn small_packets_stay_uncompressed_below_threshold() {
        let codec = FrameCodec::new(Some(256), DEFAULT_MAX_PACKET_SIZE);
        let body = codec.encode_body(0x01, b"small").expect("encode");
        assert_eq!(body[0], 0, "data length zero means uncompressed");
        let packet = codec.decode_body(&body).expect("decode");
        assert_eq!(packet.id, 1);
        assert_eq!(packet.payload, b"small");
    }

    #[test]
    fn large_packets_use_zlib_above_threshold() {
        let codec = FrameCodec::new(Some(16), DEFAULT_MAX_PACKET_SIZE);
        let payload = vec![b'a'; 1024];
        let body = codec.encode_body(0x02, &payload).expect("encode");
        let (declared, used) = read_varint(&body).expect("varint");
        assert_eq!(declared as usize, payload.len() + 1);
        assert!(body.len() < payload.len() + used);
        let packet = codec.decode_body(&body).expect("decode");
        assert_eq!(packet.id, 2);
        assert_eq!(packet.payload, payload);
    }

    #[test]
    fn rejects_declared_length_mismatch() {
        let codec = FrameCodec::new(Some(1), DEFAULT_MAX_PACKET_SIZE);
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&[0x00]).expect("compress");
        let compressed = encoder.finish().expect("finish");
        let mut body = Vec::new();
        write_varint(&mut body, 10);
        body.extend_from_slice(&compressed);
        assert!(matches!(
            codec.decode_body(&body),
            Err(ProtocolError::CompressionLengthMismatch { .. })
        ));
    }

    #[test]
    fn enforces_packet_limit() {
        let codec = FrameCodec::new(None, 32);
        let error = codec.encode(0, &[0u8; 64]).expect_err("packet too large");
        assert!(matches!(error, ProtocolError::PacketTooLarge(_)));
    }

    #[test]
    fn rejects_truncated_frame() {
        let codec = FrameCodec::uncompressed();
        let mut frame = codec.encode(0, b"payload").expect("encode");
        frame.pop();
        assert!(matches!(
            codec.decode_frame(&frame),
            Err(ProtocolError::UnexpectedEof)
        ));
    }
}
