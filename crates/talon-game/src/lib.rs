//! Game runtime primitives for Talon.
//!
//! This crate wires data-pack registries and [`talon_core::module::ModuleManager`]
//! state into a deterministic, headless simulation core. It deliberately keeps
//! gameplay coverage honest: only mechanics with a native implementation are
//! executed here, while generated modules remain toggleable metadata.

#![forbid(unsafe_code)]

pub mod entity;
pub mod error;
pub mod game;
pub mod player;
pub mod world;

pub use entity::{Entity, Vec3};
pub use error::GameError;
pub use game::{BlockTable, Game};
pub use world::{FlatLayer, World, FLAT_OVERWORLD_LAYERS};
