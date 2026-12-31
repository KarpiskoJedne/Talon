//! World storage primitives for Talon.
//!
//! This crate currently provides paletted chunk sections and the first
//! version of the Talon Native chunk storage format. Region grouping,
//! lighting, world generation, and simulation systems build on these types.

#![forbid(unsafe_code)]

pub mod chunk;
pub mod storage;

pub use chunk::{ChunkColumn, ChunkError, ChunkPos, PalettedSection, SECTION_VOLUME};
pub use storage::WorldStore;
