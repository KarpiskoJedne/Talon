use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::chunk::{ChunkColumn, ChunkPos, PalettedSection, SECTION_VOLUME};

const MANIFEST_NAME: &str = "manifest.talon";
const CHUNKS_DIR: &str = "chunks";
const MANIFEST_MAGIC: &[u8; 4] = b"TWLD";
const MANIFEST_FORMAT: u16 = 1;
const CHUNK_MAGIC: &[u8; 4] = b"TCHK";
const CHUNK_FORMAT: u16 = 1;
const MAX_NAME_BYTES: usize = 1024;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Directory-backed Talon Native world storage.
///
/// Each chunk is written atomically as a versioned, checksummed record. The
/// manifest is created once and validated on open. Unknown future versions and
/// corrupt records fail safely instead of being overwritten.
#[derive(Debug, Clone)]
pub struct WorldStore {
    root: PathBuf,
    name: String,
}

impl WorldStore {
    /// Opens or creates a world using the default name `world`.
    pub fn open(root: impl AsRef<Path>) -> io::Result<Self> {
        Self::open_named(root, "world")
    }

    /// Opens an existing world, or creates it with `name` when no manifest
    /// exists. Existing manifests keep their original name.
    pub fn open_named(root: impl AsRef<Path>, name: &str) -> io::Result<Self> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(root.join(CHUNKS_DIR))?;
        let manifest_path = root.join(MANIFEST_NAME);

        let stored_name = if manifest_path.exists() {
            let bytes = fs::read(&manifest_path)?;
            parse_manifest(&bytes)?
        } else {
            validate_name(name)?;
            let bytes = encode_manifest(name);
            atomic_write(&manifest_path, &bytes)?;
            name.to_owned()
        };

        Ok(Self {
            root,
            name: stored_name,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn chunk_path(&self, pos: ChunkPos) -> PathBuf {
        self.root
            .join(CHUNKS_DIR)
            .join(format!("c_{}_{}.talon", pos.x, pos.z))
    }

    pub fn save_chunk(&self, chunk: &ChunkColumn) -> io::Result<()> {
        let bytes = encode_chunk(chunk)?;
        atomic_write(&self.chunk_path(chunk.pos), &bytes)
    }

    pub fn load_chunk(&self, pos: ChunkPos) -> io::Result<Option<ChunkColumn>> {
        let path = self.chunk_path(pos);
        match fs::read(&path) {
            Ok(bytes) => decode_chunk(pos, &bytes).map(Some),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub fn delete_chunk(&self, pos: ChunkPos) -> io::Result<bool> {
        match fs::remove_file(self.chunk_path(pos)) {
            Ok(()) => Ok(true),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(err),
        }
    }

    pub fn list_chunks(&self) -> io::Result<Vec<ChunkPos>> {
        let mut positions = Vec::new();
        for entry in fs::read_dir(self.root.join(CHUNKS_DIR))? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if let Some(pos) = parse_chunk_filename(name) {
                positions.push(pos);
            }
        }
        positions.sort();
        Ok(positions)
    }
}

fn validate_name(name: &str) -> io::Result<()> {
    if name.is_empty() || name.len() > MAX_NAME_BYTES {
        return Err(invalid(format!(
            "world name length must be 1..={MAX_NAME_BYTES} bytes"
        )));
    }
    Ok(())
}

fn encode_manifest(name: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8 + name.len());
    bytes.extend_from_slice(MANIFEST_MAGIC);
    bytes.extend_from_slice(&MANIFEST_FORMAT.to_be_bytes());
    bytes.extend_from_slice(&(name.len() as u16).to_be_bytes());
    bytes.extend_from_slice(name.as_bytes());
    bytes
}

fn parse_manifest(bytes: &[u8]) -> io::Result<String> {
    if bytes.len() < 8 || &bytes[..4] != MANIFEST_MAGIC {
        return Err(invalid("invalid Talon world manifest magic"));
    }
    let format = u16::from_be_bytes([bytes[4], bytes[5]]);
    if format != MANIFEST_FORMAT {
        return Err(invalid(format!(
            "unsupported Talon world manifest format {format}"
        )));
    }
    let name_len = u16::from_be_bytes([bytes[6], bytes[7]]) as usize;
    if name_len == 0 || name_len > MAX_NAME_BYTES || bytes.len() != 8 + name_len {
        return Err(invalid("invalid world name in manifest"));
    }
    String::from_utf8(bytes[8..].to_vec())
        .map_err(|err| invalid(format!("world name is not UTF-8: {err}")))
}

fn encode_chunk(chunk: &ChunkColumn) -> io::Result<Vec<u8>> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&chunk.min_y.to_be_bytes());
    payload.extend_from_slice(&chunk.height.to_be_bytes());
    payload.extend_from_slice(&(chunk.section_count() as u16).to_be_bytes());

    for section in chunk.sections() {
        let palette = section.palette();
        if palette.is_empty() || palette.len() > usize::from(u16::MAX) {
            return Err(invalid("chunk section palette is invalid"));
        }
        payload.extend_from_slice(&(palette.len() as u16).to_be_bytes());
        for state in palette {
            payload.extend_from_slice(&state.to_be_bytes());
        }
        for &index in section.indices() {
            payload.extend_from_slice(&index.to_be_bytes());
        }
    }

    let checksum = crc32(&payload);
    let mut record = Vec::with_capacity(10 + payload.len());
    record.extend_from_slice(CHUNK_MAGIC);
    record.extend_from_slice(&CHUNK_FORMAT.to_be_bytes());
    record.extend_from_slice(&checksum.to_be_bytes());
    record.extend_from_slice(&payload);
    Ok(record)
}

fn decode_chunk(pos: ChunkPos, bytes: &[u8]) -> io::Result<ChunkColumn> {
    if bytes.len() < 10 || &bytes[..4] != CHUNK_MAGIC {
        return Err(invalid("invalid Talon chunk record magic"));
    }
    let format = u16::from_be_bytes([bytes[4], bytes[5]]);
    if format != CHUNK_FORMAT {
        return Err(invalid(format!(
            "unsupported Talon chunk record format {format}"
        )));
    }
    let expected_checksum = u32::from_be_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]);
    let payload = &bytes[10..];
    if crc32(payload) != expected_checksum {
        return Err(invalid("Talon chunk record checksum mismatch"));
    }

    let mut cursor = RecordReader::new(payload);
    let min_y = cursor.read_i32()?;
    let height = cursor.read_u32()?;
    let section_count = usize::from(cursor.read_u16()?);
    if height == 0 || !height.is_multiple_of(16) || section_count != (height / 16) as usize {
        return Err(invalid("invalid Talon chunk dimensions"));
    }

    let mut sections = Vec::with_capacity(section_count);
    for _ in 0..section_count {
        let palette_len = usize::from(cursor.read_u16()?);
        if palette_len == 0 {
            return Err(invalid("chunk section palette is empty"));
        }
        let mut palette = Vec::with_capacity(palette_len);
        for _ in 0..palette_len {
            palette.push(cursor.read_u32()?);
        }
        let mut indices = Vec::with_capacity(SECTION_VOLUME);
        for _ in 0..SECTION_VOLUME {
            indices.push(cursor.read_u16()?);
        }
        sections.push(
            PalettedSection::from_parts(palette, indices)
                .map_err(|err| invalid(format!("invalid chunk section: {err}")))?,
        );
    }
    cursor.finish()?;

    ChunkColumn::from_sections(pos, min_y, height, sections)
        .map_err(|err| invalid(format!("invalid chunk column: {err}")))
}

struct RecordReader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> RecordReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn read_exact(&mut self, len: usize) -> io::Result<&'a [u8]> {
        let end = self
            .position
            .checked_add(len)
            .ok_or_else(|| invalid("chunk record length overflow"))?;
        if end > self.bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "truncated Talon chunk record",
            ));
        }
        let slice = &self.bytes[self.position..end];
        self.position = end;
        Ok(slice)
    }

    fn read_u16(&mut self) -> io::Result<u16> {
        let bytes = self.read_exact(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn read_u32(&mut self) -> io::Result<u32> {
        let bytes = self.read_exact(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn read_i32(&mut self) -> io::Result<i32> {
        Ok(self.read_u32()? as i32)
    }

    fn finish(self) -> io::Result<()> {
        if self.position == self.bytes.len() {
            Ok(())
        } else {
            Err(invalid("trailing bytes in Talon chunk record"))
        }
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("cannot atomically write a path without a parent"))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| invalid("invalid target file name"))?;
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".{file_name}.tmp-{}-{counter}", std::process::id()));

    let result = (|| -> io::Result<()> {
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn parse_chunk_filename(name: &str) -> Option<ChunkPos> {
    let stem = name.strip_prefix("c_")?.strip_suffix(".talon")?;
    let (x, z) = stem.split_once('_')?;
    Some(ChunkPos::new(x.parse().ok()?, z.parse().ok()?))
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(1);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "talon-world-test-{}-{}",
                std::process::id(),
                TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_chunk() -> ChunkColumn {
        let mut chunk =
            ChunkColumn::with_dimensions(ChunkPos::new(-2, 7), -64, 64, 0).expect("chunk");
        chunk.set_block(1, -64, 2, 10).expect("set");
        chunk.set_block(15, -1, 15, 99).expect("set");
        chunk.set_block(15, -1, 15, 10).expect("set");
        chunk
    }

    #[test]
    fn manifest_is_created_and_reopened() {
        let dir = TempDir::new();
        let store = WorldStore::open(dir.0.join("world")).expect("open");
        assert_eq!(store.name(), "world");
        assert!(dir.0.join("world").join(MANIFEST_NAME).exists());
        drop(store);

        let reopened = WorldStore::open_named(dir.0.join("world"), "ignored").expect("reopen");
        assert_eq!(reopened.name(), "world");
        let prefix = fs::read(dir.0.join("world").join(MANIFEST_NAME)).expect("manifest");
        assert_eq!(&prefix[..4], MANIFEST_MAGIC);
    }

    #[test]
    fn chunk_roundtrips_with_palette_and_checksum() {
        let dir = TempDir::new();
        let store = WorldStore::open(dir.0.join("world")).expect("open");
        let chunk = sample_chunk();

        assert!(store.load_chunk(chunk.pos).expect("load missing").is_none());
        store.save_chunk(&chunk).expect("save");
        let loaded = store
            .load_chunk(chunk.pos)
            .expect("load")
            .expect("chunk exists");
        assert_eq!(loaded, chunk);
        assert_eq!(store.list_chunks().expect("list"), vec![chunk.pos]);
    }

    #[test]
    fn overwriting_chunk_is_atomic_and_removes_no_other_chunk() {
        let dir = TempDir::new();
        let store = WorldStore::open(dir.0.join("world")).expect("open");
        let mut chunk = sample_chunk();
        store.save_chunk(&chunk).expect("save");
        chunk.set_block(2, -5, 2, 77).expect("set");
        store.save_chunk(&chunk).expect("overwrite");
        assert_eq!(
            store.load_chunk(chunk.pos).expect("load").expect("exists"),
            chunk
        );
        let names: Vec<_> = fs::read_dir(dir.0.join("world").join(CHUNKS_DIR))
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(names.len(), 1, "no temporary files remain");
    }

    #[test]
    fn corrupted_chunk_record_is_rejected() {
        let dir = TempDir::new();
        let store = WorldStore::open(dir.0.join("world")).expect("open");
        let chunk = sample_chunk();
        store.save_chunk(&chunk).expect("save");
        let path = store.chunk_path(chunk.pos);
        let mut bytes = fs::read(&path).expect("read");
        let last = bytes.len() - 1;
        bytes[last] ^= 0xFF;
        fs::write(&path, bytes).expect("write corrupt");

        let error = store
            .load_chunk(chunk.pos)
            .expect_err("corruption rejected");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("checksum"));
    }

    #[test]
    fn unknown_future_chunk_format_is_rejected() {
        let dir = TempDir::new();
        let store = WorldStore::open(dir.0.join("world")).expect("open");
        let chunk = sample_chunk();
        store.save_chunk(&chunk).expect("save");
        let path = store.chunk_path(chunk.pos);
        let mut bytes = fs::read(&path).expect("read");
        bytes[4..6].copy_from_slice(&99u16.to_be_bytes());
        fs::write(&path, bytes).expect("write");
        let error = store
            .load_chunk(chunk.pos)
            .expect_err("new format rejected");
        assert!(error.to_string().contains("unsupported"));
    }

    #[test]
    fn delete_chunk_reports_whether_it_existed() {
        let dir = TempDir::new();
        let store = WorldStore::open(dir.0.join("world")).expect("open");
        let chunk = sample_chunk();
        assert!(!store.delete_chunk(chunk.pos).expect("delete missing"));
        store.save_chunk(&chunk).expect("save");
        assert!(store.delete_chunk(chunk.pos).expect("delete"));
        assert!(store.load_chunk(chunk.pos).expect("load").is_none());
    }

    #[test]
    fn crc32_matches_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
