use std::collections::{BTreeMap, HashMap};

use serde_json::Value;
use talon_core::module::{
    ModuleDescriptor, ModuleId, ModuleManager, ModuleRequest, ModuleState, ModuleTransition,
};
use talon_core::protocol::ProtocolVersion;
use talon_data::TalonAssetStore;

use crate::entity::{Entity, Vec3};
use crate::error::GameError;
use crate::player::Player;
use crate::world::World;

/// Maps stable world-local block state IDs to registry names and back.
///
/// World cells never store protocol block IDs. The same local state ID maps to
/// whatever protocol ID a particular loaded version's pack declares, keeping
/// saved worlds portable across protocol upgrades and compatible aliases.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlockTable {
    names: Vec<String>,
    by_name: HashMap<String, u32>,
}

impl BlockTable {
    pub fn from_store(store: &TalonAssetStore) -> Self {
        let mut names: Vec<String> = store.blocks.keys().cloned().collect();
        names.sort();
        // Stable convention: air gets local state ID 0 when the pack has it.
        if let Some(position) = names.iter().position(|name| name == "minecraft:air") {
            names.swap(0, position);
        }
        let by_name = names
            .iter()
            .enumerate()
            .map(|(local, name)| (name.clone(), local as u32))
            .collect();
        Self { names, by_name }
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn local_id(&self, name: &str) -> Option<u32> {
        self.by_name.get(name).copied()
    }

    pub fn name(&self, local_id: u32) -> Option<&str> {
        self.names.get(local_id as usize).map(String::as_str)
    }

    /// Resolves the protocol block ID for a world-local state in `store`.
    pub fn protocol_id(&self, store: &TalonAssetStore, local_id: u32) -> Option<u32> {
        let name = self.name(local_id)?;
        store.blocks.get(name).copied()
    }
}

/// Headless game runtime state: module toggles, world chunks, and entities.
#[derive(Debug)]
pub struct Game {
    protocol: ProtocolVersion,
    release_version: String,
    blocks: BlockTable,
    modules: ModuleManager,
    world: World,
    players: BTreeMap<u64, Player>,
    entities: BTreeMap<u64, Entity>,
    mob_health: HashMap<ModuleId, f32>,
    mob_speed: HashMap<ModuleId, f32>,
    next_entity_id: u64,
    tick: u64,
}

impl Game {
    pub fn new(store: &TalonAssetStore, protocol: ProtocolVersion) -> Result<Self, GameError> {
        if store.protocol != protocol.get() {
            return Err(GameError::ProtocolMismatch {
                pack: ProtocolVersion::from_u32_unchecked(store.protocol),
                requested: protocol,
            });
        }

        let blocks = BlockTable::from_store(store);
        let modules = ModuleManager::new(store.modules.values().cloned(), protocol)?;

        let mut mob_health = HashMap::new();
        let mut mob_speed = HashMap::new();
        for (name, data) in &store.entities {
            let short = name.rsplit_once(':').map(|(_, name)| name).unwrap_or(name);
            if let Ok(id) = ModuleId::parse(format!("mob:{short}")) {
                if modules.descriptor(&id).is_some() {
                    mob_health.insert(id.clone(), data.health);
                    mob_speed.insert(id, data.movement_speed);
                }
            }
        }

        Ok(Self {
            protocol,
            release_version: store.release_version.clone(),
            blocks,
            modules,
            world: World::new(),
            players: BTreeMap::new(),
            entities: BTreeMap::new(),
            mob_health,
            mob_speed,
            next_entity_id: 1,
            tick: 0,
        })
    }

    pub fn protocol(&self) -> ProtocolVersion {
        self.protocol
    }

    pub fn release_version(&self) -> &str {
        &self.release_version
    }

    pub fn blocks(&self) -> &BlockTable {
        &self.blocks
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Generates the placeholder flat overworld around chunk `(0, 0)`.
    pub fn generate_flat_world(&mut self, chunk_radius: i32) -> Result<usize, GameError> {
        self.world.generate_flat(
            chunk_radius,
            &self.blocks,
            crate::world::FLAT_OVERWORLD_LAYERS,
        )
    }

    pub fn module_state(&self) -> &ModuleState {
        self.modules.state()
    }

    pub fn descriptor(&self, id: &ModuleId) -> Option<&ModuleDescriptor> {
        self.modules.descriptor(id)
    }

    pub fn is_module_enabled(&self, id: &ModuleId) -> bool {
        self.modules.is_enabled(id)
    }

    pub fn apply_modules(
        &mut self,
        requests: &[ModuleRequest],
        live: bool,
    ) -> Result<ModuleTransition, GameError> {
        Ok(self.modules.apply(requests, self.protocol, live)?)
    }

    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values()
    }

    pub fn entity(&self, id: u64) -> Option<&Entity> {
        self.entities.get(&id)
    }

    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// Spawns a mob when both its registry entry and its mob module exist and
    /// the module is currently enabled.
    pub fn spawn_mob(&mut self, short_name: &str, position: Vec3) -> Result<u64, GameError> {
        let module = ModuleId::parse(format!("mob:{short_name}"))
            .map_err(|_| GameError::UnknownMob(short_name.to_owned()))?;
        if self.modules.descriptor(&module).is_none() || !self.mob_health.contains_key(&module) {
            return Err(GameError::UnknownMob(short_name.to_owned()));
        }
        if !self.modules.is_enabled(&module) {
            return Err(GameError::ModuleDisabled(module.to_string()));
        }

        let id = self.next_entity_id;
        self.next_entity_id += 1;
        let health = self.mob_health.get(&module).copied().unwrap_or(20.0);
        let entity = Entity::new(
            id,
            format!("minecraft:{short_name}"),
            module,
            position,
            health,
        );
        self.entities.insert(id, entity);
        Ok(id)
    }

    pub fn add_player(
        &mut self,
        uuid: [u8; 16],
        username: String,
        position: Vec3,
    ) -> Result<u64, GameError> {
        if self.players.values().any(|p| p.username == username) {
            return Err(GameError::PlayerAlreadyOnline(username));
        }

        let id = self.next_entity_id;
        self.next_entity_id += 1;

        let player = Player {
            id,
            uuid,
            username,
            position,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: true,
        };
        self.players.insert(id, player);
        Ok(id)
    }

    pub fn remove_player(&mut self, id: u64) -> Option<Player> {
        self.players.remove(&id)
    }

    pub fn player(&self, id: u64) -> Option<&Player> {
        self.players.get(&id)
    }

    pub fn players(&self) -> impl Iterator<Item = &Player> {
        self.players.values()
    }

    pub fn update_player(
        &mut self,
        id: u64,
        position: Vec3,
        yaw: Option<f32>,
        pitch: Option<f32>,
        on_ground: bool,
    ) -> Result<(), GameError> {
        let player = self
            .players
            .get_mut(&id)
            .ok_or(GameError::UnknownPlayer(id))?;
        player.position = position;
        if let Some(yaw) = yaw {
            player.yaw = yaw;
        }
        if let Some(pitch) = pitch {
            player.pitch = pitch;
        }
        player.on_ground = on_ground;
        Ok(())
    }

    /// Runs one deterministic simulation tick.
    ///
    /// The current native behavior is intentionally small and only runs for
    /// enabled modules:
    /// - `mechanic:gravity` applies downward velocity to airborne entities,
    ///   using the configured `multiplier` (default `0.08`).
    /// - enabled `mob:<name>` mobs with AI move forward along +X at
    ///   `movement_speed / 20` blocks per tick.
    pub fn tick(&mut self) {
        self.tick += 1;

        let gravity_enabled = self
            .modules
            .state()
            .is_enabled(&module_id("mechanic:gravity"));
        let gravity = if gravity_enabled {
            self.gravity_multiplier()
        } else {
            0.0
        };

        let mut speeds: HashMap<ModuleId, f32> = self.mob_speed.clone();
        for entity in self.entities.values_mut() {
            if gravity_enabled && !entity.on_ground {
                entity.velocity.y -= gravity;
                entity.position.y += entity.velocity.y;
                if entity.position.y <= 0.0 {
                    entity.position.y = 0.0;
                    entity.velocity.y = 0.0;
                    entity.on_ground = true;
                }
            }

            if entity.ai_enabled && entity.on_ground && self.modules.is_enabled(&entity.module) {
                let speed = speeds
                    .remove(&entity.module)
                    .or_else(|| speeds.get(&entity.module).copied())
                    .unwrap_or(0.0);
                entity.position.x += f64::from(speed) / 20.0;
            }
        }
    }

    fn gravity_multiplier(&self) -> f64 {
        let id = module_id("mechanic:gravity");
        if let Some(value) = self
            .modules
            .state()
            .configs
            .get(&id)
            .and_then(|config| config.get("multiplier"))
            .and_then(Value::as_f64)
        {
            return value;
        }
        self.modules
            .descriptor(&id)
            .and_then(|descriptor| descriptor.config_schema.get("properties"))
            .and_then(|properties| properties.get("multiplier"))
            .and_then(|property| property.get("default"))
            .and_then(Value::as_f64)
            .unwrap_or(0.08)
    }
}

fn module_id(value: &str) -> ModuleId {
    ModuleId::parse(value).expect("built-in module ID is valid")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use talon_core::module::{ModuleKind, ModuleStatus};
    use talon_core::protocol::ProtocolRange;
    use talon_data::EntityData;

    fn store_with(protocol: u32, stone_id: u32) -> TalonAssetStore {
        let mut store = TalonAssetStore {
            format_version: 2,
            protocol,
            release_version: "test".to_owned(),
            data_version: 1,
            blocks: HashMap::new(),
            entities: HashMap::new(),
            mechanics: HashMap::new(),
            modules: BTreeMap::new(),
            registries: Vec::new(),
        };
        store.blocks.insert("minecraft:air".to_owned(), 0);
        store.blocks.insert("minecraft:stone".to_owned(), stone_id);
        store.entities.insert(
            "minecraft:zombie".to_owned(),
            EntityData {
                id: 54,
                health: 20.0,
                attack_damage: 3.0,
                movement_speed: 0.4,
            },
        );
        store
            .mechanics
            .insert("gravity".to_owned(), "0.08".to_owned());

        let mut gravity = ModuleDescriptor::new(
            module_id("mechanic:gravity"),
            ModuleKind::Mechanic,
            "Gravity",
        );
        gravity.live_toggle = true;
        gravity.behavior = ModuleStatus::Partial;
        gravity.config_schema = json!({
            "type": "object",
            "properties": { "multiplier": { "type": "number", "default": 0.08 } }
        });

        let mut zombie = ModuleDescriptor::new(module_id("mob:zombie"), ModuleKind::Mob, "Zombie");
        zombie.behavior = ModuleStatus::Generated;
        zombie.supported_protocols = ProtocolRange::all_supported();

        store.modules.insert(gravity.id.clone(), gravity);
        store.modules.insert(zombie.id.clone(), zombie);
        store
    }

    #[test]
    fn world_local_block_ids_stay_decoupled_from_protocol_ids() {
        let store_765 = store_with(765, 1);
        let store_779 = store_with(779, 900);
        let table_765 = BlockTable::from_store(&store_765);
        let table_779 = BlockTable::from_store(&store_779);

        assert_eq!(table_765.local_id("minecraft:air"), Some(0));
        assert_eq!(table_765.local_id("minecraft:stone"), Some(1));
        assert_eq!(table_779.local_id("minecraft:stone"), Some(1));
        assert_eq!(table_765.protocol_id(&store_765, 1), Some(1));
        assert_eq!(table_779.protocol_id(&store_779, 1), Some(900));
    }

    #[test]
    fn rejects_pack_protocol_mismatch() {
        let store = store_with(765, 1);
        let protocol = ProtocolVersion::new(779).expect("protocol");
        let error = Game::new(&store, protocol).expect_err("mismatch rejected");
        assert!(matches!(error, GameError::ProtocolMismatch { .. }));
    }

    #[test]
    fn gravity_uses_config_and_live_toggle_stops_it() {
        let store = store_with(765, 1);
        let protocol = ProtocolVersion::new(765).expect("protocol");
        let mut game = Game::new(&store, protocol).expect("game");
        let id = game
            .spawn_mob("zombie", Vec3::new(0.0, 10.0, 0.0))
            .expect("spawn");
        game.tick();
        assert!((game.entity(id).expect("entity").position.y - 9.92).abs() < 1e-9);
        game.tick();
        assert!((game.entity(id).expect("entity").position.y - 9.76).abs() < 1e-9);

        game.apply_modules(
            &[ModuleRequest {
                id: module_id("mechanic:gravity"),
                enabled: true,
                config: Some(json!({ "multiplier": 0.5 })),
            }],
            true,
        )
        .expect("config");
        game.tick();
        let entity = game.entity(id).expect("entity");
        assert!((entity.velocity.y - (-0.66)).abs() < 1e-9);
        assert!((entity.position.y - 9.10).abs() < 1e-9);
        let y_before = entity.position.y;

        game.apply_modules(
            &[ModuleRequest::disable(module_id("mechanic:gravity"))],
            true,
        )
        .expect("disable gravity");
        game.tick();
        assert_eq!(game.entity(id).expect("entity").position.y, y_before);
    }

    #[test]
    fn zombie_spawn_and_ai_require_enabled_module() {
        let store = store_with(765, 1);
        let protocol = ProtocolVersion::new(765).expect("protocol");
        let mut game = Game::new(&store, protocol).expect("game");
        let id = game
            .spawn_mob("zombie", Vec3::new(0.0, 0.0, 0.0))
            .expect("spawn");
        game.tick();
        assert!((game.entity(id).expect("entity").position.x - 0.02).abs() < 1e-6);

        let error = game
            .apply_modules(&[ModuleRequest::disable(module_id("mob:zombie"))], true)
            .expect_err("mob is not live-toggleable");
        assert!(matches!(
            error,
            GameError::Module(talon_core::module::ModuleError::LiveToggleUnsafe { .. })
        ));
        game.apply_modules(&[ModuleRequest::disable(module_id("mob:zombie"))], false)
            .expect("disable mob");
        assert!(matches!(
            game.spawn_mob("zombie", Vec3::zero()),
            Err(GameError::ModuleDisabled(_))
        ));
        let x = game.entity(id).expect("entity").position.x;
        game.tick();
        assert_eq!(game.entity(id).expect("entity").position.x, x);
    }

    #[test]
    fn world_blocks_roundtrip_through_talon_native_store() {
        let store = store_with(765, 1);
        let protocol = ProtocolVersion::new(765).expect("protocol");
        let mut game = Game::new(&store, protocol).expect("game");
        game.world_mut().set_block(3, -20, 4, 1).expect("set");
        let dir = std::env::temp_dir().join(format!("talon-game-world-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let world_store = talon_world::WorldStore::open(&dir).expect("open");
        assert_eq!(game.world().save_to_store(&world_store).expect("save"), 1);

        let loaded = World::load_from_store(&world_store).expect("load");
        assert_eq!(loaded.get_block(3, -20, 4), Some(1));
        drop(world_store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
