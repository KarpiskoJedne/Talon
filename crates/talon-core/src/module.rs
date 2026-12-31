use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::{ProtocolRange, ProtocolVersion};

const MODULE_PREFIXES: &[&str] = &[
    "block",
    "mob",
    "mechanic",
    "item",
    "block_entity",
    "worldgen",
    "command",
    "gamerule",
];

/// Category of a toggleable Talon module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleKind {
    Block,
    Mob,
    Mechanic,
    Item,
    BlockEntity,
    Worldgen,
    Command,
    Gamerule,
}

impl ModuleKind {
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Mob => "mob",
            Self::Mechanic => "mechanic",
            Self::Item => "item",
            Self::BlockEntity => "block_entity",
            Self::Worldgen => "worldgen",
            Self::Command => "command",
            Self::Gamerule => "gamerule",
        }
    }
}

impl fmt::Display for ModuleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.prefix())
    }
}

impl FromStr for ModuleKind {
    type Err = ModuleIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "block" => Ok(Self::Block),
            "mob" => Ok(Self::Mob),
            "mechanic" => Ok(Self::Mechanic),
            "item" => Ok(Self::Item),
            "block_entity" => Ok(Self::BlockEntity),
            "worldgen" => Ok(Self::Worldgen),
            "command" => Ok(Self::Command),
            "gamerule" => Ok(Self::Gamerule),
            _ => Err(ModuleIdError::InvalidKind(value.to_owned())),
        }
    }
}

/// Validated identifier such as `mob:zombie`, `block:stone`, or
/// `mechanic:gravity`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct ModuleId(String);

impl ModuleId {
    pub fn parse(value: impl AsRef<str>) -> Result<Self, ModuleIdError> {
        let value = value.as_ref();
        let (prefix, name) = value
            .split_once(':')
            .ok_or_else(|| ModuleIdError::MissingSeparator(value.to_owned()))?;

        if !MODULE_PREFIXES.contains(&prefix) {
            return Err(ModuleIdError::InvalidKind(prefix.to_owned()));
        }
        if name.is_empty() {
            return Err(ModuleIdError::EmptyName(value.to_owned()));
        }
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'/'))
        {
            return Err(ModuleIdError::InvalidName(value.to_owned()));
        }

        Ok(Self(value.to_owned()))
    }

    pub fn kind(&self) -> ModuleKind {
        let prefix = self
            .0
            .split_once(':')
            .map(|(prefix, _)| prefix)
            .unwrap_or_default();
        prefix.parse().expect("validated module ID kind")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ModuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for ModuleId {
    type Err = ModuleIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl<'de> Deserialize<'de> for ModuleId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModuleIdError {
    #[error("module ID must contain a kind separator: {0}")]
    MissingSeparator(String),
    #[error("unknown module kind: {0}")]
    InvalidKind(String),
    #[error("module ID has an empty name: {0}")]
    EmptyName(String),
    #[error("module ID contains unsupported characters: {0}")]
    InvalidName(String),
}

/// Implementation coverage state attached to generated module descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModuleStatus {
    /// Descriptor generated from registry data, behavior not yet connected.
    #[default]
    Generated,
    /// Native behavior is implemented and covered by tests.
    Implemented,
    /// Some behavior exists, but parts are missing or version-limited.
    Partial,
    /// Explicitly unsupported or excluded.
    Unsupported,
}

/// Data-driven contract for one toggleable block, mob, mechanic, or supporting
/// feature. Blocks and mobs are composed from reusable native behavior
/// components rather than requiring one Rust type per registry entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleDescriptor {
    pub id: ModuleId,
    pub kind: ModuleKind,
    pub display_name: String,
    #[serde(default)]
    pub supported_protocols: ProtocolRange,
    #[serde(default = "default_true")]
    pub default_enabled: bool,
    #[serde(default)]
    pub live_toggle: bool,
    #[serde(default)]
    pub dependencies: Vec<ModuleId>,
    #[serde(default)]
    pub conflicts: Vec<ModuleId>,
    #[serde(default)]
    pub behavior: ModuleStatus,
    #[serde(default)]
    pub native_component: Option<String>,
    #[serde(default)]
    pub config_schema: Value,
}

const fn default_true() -> bool {
    true
}

impl ModuleDescriptor {
    pub fn new(id: ModuleId, kind: ModuleKind, display_name: impl Into<String>) -> Self {
        Self {
            id,
            kind,
            display_name: display_name.into(),
            supported_protocols: ProtocolRange::default(),
            default_enabled: true,
            live_toggle: false,
            dependencies: Vec::new(),
            conflicts: Vec::new(),
            behavior: ModuleStatus::Generated,
            native_component: None,
            config_schema: Value::Null,
        }
    }

    pub fn is_available(&self, protocol: ProtocolVersion) -> bool {
        self.supported_protocols.contains(protocol)
    }
}

/// One requested change to a module's state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleRequest {
    pub id: ModuleId,
    pub enabled: bool,
    #[serde(default)]
    pub config: Option<Value>,
}

impl ModuleRequest {
    pub fn enable(id: ModuleId) -> Self {
        Self {
            id,
            enabled: true,
            config: None,
        }
    }

    pub fn disable(id: ModuleId) -> Self {
        Self {
            id,
            enabled: false,
            config: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ModuleOverride {
    enabled: bool,
    config: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleState {
    pub protocol: ProtocolVersion,
    pub enabled: BTreeSet<ModuleId>,
    pub disabled: BTreeSet<ModuleId>,
    pub auto_enabled: BTreeSet<ModuleId>,
    pub configs: BTreeMap<ModuleId, Value>,
}

impl ModuleState {
    pub fn is_enabled(&self, id: &ModuleId) -> bool {
        self.enabled.contains(id)
    }

    pub fn enabled_count(&self) -> usize {
        self.enabled.len()
    }
}

/// Result of an atomic module state transition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModuleTransition {
    pub before: ModuleState,
    pub after: ModuleState,
    pub changed: Vec<ModuleId>,
}

impl ModuleTransition {
    pub fn changed_ids(&self) -> &[ModuleId] {
        &self.changed
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModuleError {
    #[error("unknown module: {0}")]
    UnknownModule(ModuleId),
    #[error("duplicate module descriptor: {0}")]
    DuplicateModule(ModuleId),
    #[error("module {module} is not available on protocol {protocol}")]
    VersionUnsupported {
        module: ModuleId,
        protocol: ProtocolVersion,
    },
    #[error("module {module} requires {dependency}, which is not enabled")]
    MissingDependency {
        module: ModuleId,
        dependency: ModuleId,
    },
    #[error("module {module} conflicts with {conflict}")]
    Conflict {
        module: ModuleId,
        conflict: ModuleId,
    },
    #[error("module {module} cannot be toggled live; a restart is required")]
    LiveToggleUnsafe { module: ModuleId },
    #[error("module {module} has a dependency cycle through {dependency}")]
    DependencyCycle {
        module: ModuleId,
        dependency: ModuleId,
    },
    #[error("module {module} has invalid configuration: {message}")]
    InvalidConfig { module: ModuleId, message: String },
}

/// Owns module descriptors, requested overrides, and the resolved enabled set.
///
/// Disabled modules are absent from [`ModuleState::enabled`], allowing game
/// systems to skip whole schedules instead of checking module flags inside
/// their hot loops.
#[derive(Debug, Clone)]
pub struct ModuleManager {
    descriptors: HashMap<ModuleId, ModuleDescriptor>,
    overrides: HashMap<ModuleId, ModuleOverride>,
    state: ModuleState,
}

impl ModuleManager {
    /// Builds a manager at startup and resolves defaults for `protocol`.
    pub fn new(
        descriptors: impl IntoIterator<Item = ModuleDescriptor>,
        protocol: ProtocolVersion,
    ) -> Result<Self, ModuleError> {
        let mut map = HashMap::new();
        for descriptor in descriptors {
            let id = descriptor.id.clone();
            if map.insert(id.clone(), descriptor).is_some() {
                return Err(ModuleError::DuplicateModule(id));
            }
        }

        let mut manager = Self {
            descriptors: map,
            overrides: HashMap::new(),
            state: ModuleState {
                protocol,
                enabled: BTreeSet::new(),
                disabled: BTreeSet::new(),
                auto_enabled: BTreeSet::new(),
                configs: BTreeMap::new(),
            },
        };
        manager.state = manager.resolve(protocol, &HashMap::new())?;
        Ok(manager)
    }

    pub fn descriptors(&self) -> impl Iterator<Item = &ModuleDescriptor> {
        self.descriptors.values()
    }

    pub fn descriptor(&self, id: &ModuleId) -> Option<&ModuleDescriptor> {
        self.descriptors.get(id)
    }

    pub fn state(&self) -> &ModuleState {
        &self.state
    }

    pub fn is_enabled(&self, id: &ModuleId) -> bool {
        self.state.enabled.contains(id)
    }

    /// Applies a batch of requests atomically. On error, the previous state is
    /// left untouched. `live` enforces each changed module's `live_toggle`
    /// contract.
    pub fn apply(
        &mut self,
        requests: &[ModuleRequest],
        protocol: ProtocolVersion,
        live: bool,
    ) -> Result<ModuleTransition, ModuleError> {
        let before = self.state.clone();
        let mut candidate = self.overrides.clone();

        for request in requests {
            let descriptor = self
                .descriptors
                .get(&request.id)
                .ok_or_else(|| ModuleError::UnknownModule(request.id.clone()))?;

            let changed = candidate
                .get(&request.id)
                .map(|current| current.enabled != request.enabled)
                .unwrap_or(descriptor.default_enabled != request.enabled)
                || (request.config.is_some()
                    && candidate
                        .get(&request.id)
                        .and_then(|current| current.config.as_ref())
                        != request.config.as_ref());

            if changed && live && !descriptor.live_toggle {
                return Err(ModuleError::LiveToggleUnsafe {
                    module: request.id.clone(),
                });
            }

            if let Some(config) = &request.config {
                validate_config(descriptor, config)?;
            }

            let current = candidate
                .entry(request.id.clone())
                .or_insert(ModuleOverride {
                    enabled: descriptor.default_enabled,
                    config: None,
                });
            current.enabled = request.enabled;
            if request.config.is_some() {
                current.config = request.config.clone();
            }
        }

        let after = self.resolve(protocol, &candidate)?;
        let changed = changed_ids(&before, &after);
        self.overrides = candidate;
        self.state = after.clone();

        Ok(ModuleTransition {
            before,
            after,
            changed,
        })
    }

    fn resolve(
        &self,
        protocol: ProtocolVersion,
        overrides: &HashMap<ModuleId, ModuleOverride>,
    ) -> Result<ModuleState, ModuleError> {
        let mut enabled: BTreeSet<ModuleId> = BTreeSet::new();
        let mut explicit_disabled: BTreeSet<ModuleId> = BTreeSet::new();

        for (id, descriptor) in &self.descriptors {
            if descriptor.is_available(protocol) && descriptor.default_enabled {
                enabled.insert(id.clone());
            }
        }

        for (id, module_override) in overrides {
            if module_override.enabled {
                let descriptor = &self.descriptors[id];
                if !descriptor.is_available(protocol) {
                    return Err(ModuleError::VersionUnsupported {
                        module: id.clone(),
                        protocol,
                    });
                }
                enabled.insert(id.clone());
            } else {
                enabled.remove(id);
                explicit_disabled.insert(id.clone());
            }
        }

        // Expand dependencies to a fixed point. A dependency that the user
        // explicitly disabled is an error, not silently re-enabled.
        let mut auto_enabled = BTreeSet::new();
        let mut queue: VecDeque<ModuleId> = enabled.iter().cloned().collect();
        let mut seen: HashSet<ModuleId> = HashSet::new();

        while let Some(module) = queue.pop_front() {
            if !seen.insert(module.clone()) {
                continue;
            }
            let descriptor = self
                .descriptors
                .get(&module)
                .ok_or_else(|| ModuleError::UnknownModule(module.clone()))?;

            if !descriptor.is_available(protocol) {
                return Err(ModuleError::VersionUnsupported {
                    module: module.clone(),
                    protocol,
                });
            }

            for dependency in &descriptor.dependencies {
                if dependency == &module {
                    return Err(ModuleError::DependencyCycle {
                        module: module.clone(),
                        dependency: dependency.clone(),
                    });
                }
                if explicit_disabled.contains(dependency) {
                    return Err(ModuleError::MissingDependency {
                        module: module.clone(),
                        dependency: dependency.clone(),
                    });
                }
                let dependency_descriptor = self
                    .descriptors
                    .get(dependency)
                    .ok_or_else(|| ModuleError::UnknownModule(dependency.clone()))?;
                if !dependency_descriptor.is_available(protocol) {
                    return Err(ModuleError::VersionUnsupported {
                        module: dependency.clone(),
                        protocol,
                    });
                }
                if enabled.insert(dependency.clone()) {
                    if !overrides
                        .get(dependency)
                        .map(|entry| entry.enabled)
                        .unwrap_or(dependency_descriptor.default_enabled)
                    {
                        auto_enabled.insert(dependency.clone());
                    }
                    queue.push_back(dependency.clone());
                }
            }
        }

        // Conflicts are checked after dependency expansion so transitive
        // conflicts cannot slip through.
        for module in &enabled {
            let descriptor = &self.descriptors[module];
            for conflict in &descriptor.conflicts {
                if enabled.contains(conflict) {
                    let (first, second) = if module <= conflict {
                        (module.clone(), conflict.clone())
                    } else {
                        (conflict.clone(), module.clone())
                    };
                    return Err(ModuleError::Conflict {
                        module: first,
                        conflict: second,
                    });
                }
            }
        }

        let disabled = self
            .descriptors
            .keys()
            .filter(|id| !enabled.contains(*id))
            .cloned()
            .collect();

        let mut configs = BTreeMap::new();
        for (id, module_override) in overrides {
            if let Some(config) = &module_override.config {
                configs.insert(id.clone(), config.clone());
            }
        }

        Ok(ModuleState {
            protocol,
            enabled,
            disabled,
            auto_enabled,
            configs,
        })
    }
}

/// Validates a module configuration against the lightweight JSON Schema subset
/// used by generated packs (`type: object`, optional property types, and
/// `required`).
fn validate_config(descriptor: &ModuleDescriptor, config: &Value) -> Result<(), ModuleError> {
    let schema = &descriptor.config_schema;
    let Some(object) = config.as_object() else {
        return Err(ModuleError::InvalidConfig {
            module: descriptor.id.clone(),
            message: "configuration must be a JSON object".to_owned(),
        });
    };
    if schema.is_null() {
        return Ok(());
    }
    let schema_type = schema.get("type").and_then(Value::as_str);
    if schema_type.is_some_and(|value| value != "object") {
        return Err(ModuleError::InvalidConfig {
            module: descriptor.id.clone(),
            message: format!("schema has unsupported root type {schema_type:?}"),
        });
    }
    if let Some(required) = schema.get("required").and_then(Value::as_array) {
        for key in required.iter().filter_map(Value::as_str) {
            if !object.contains_key(key) {
                return Err(ModuleError::InvalidConfig {
                    module: descriptor.id.clone(),
                    message: format!("missing required property {key:?}"),
                });
            }
        }
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        for (key, value) in object {
            let Some(property_schema) = properties.get(key) else {
                continue;
            };
            let Some(expected) = property_schema.get("type").and_then(Value::as_str) else {
                continue;
            };
            let matches = match expected {
                "number" => value.is_number(),
                "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
                "string" => value.is_string(),
                "boolean" => value.is_boolean(),
                "object" => value.is_object(),
                "array" => value.is_array(),
                _ => true,
            };
            if !matches {
                return Err(ModuleError::InvalidConfig {
                    module: descriptor.id.clone(),
                    message: format!("property {key:?} must be of type {expected}"),
                });
            }
        }
    }
    Ok(())
}

fn changed_ids(before: &ModuleState, after: &ModuleState) -> Vec<ModuleId> {
    let mut ids: BTreeSet<ModuleId> = BTreeSet::new();
    for id in before.enabled.symmetric_difference(&after.enabled) {
        ids.insert(id.clone());
    }
    for (id, config) in &after.configs {
        if before.configs.get(id) != Some(config) {
            ids.insert(id.clone());
        }
    }
    ids.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn protocol(value: u32) -> ProtocolVersion {
        ProtocolVersion::new(value).expect("valid protocol")
    }

    fn id(value: &str) -> ModuleId {
        ModuleId::parse(value).expect("valid module id")
    }

    fn descriptor(value: &str, kind: ModuleKind) -> ModuleDescriptor {
        ModuleDescriptor::new(id(value), kind, value)
    }

    fn manager() -> ModuleManager {
        let mut gravity = descriptor("mechanic:gravity", ModuleKind::Mechanic);
        gravity.live_toggle = true;

        let mut redstone = descriptor("mechanic:redstone", ModuleKind::Mechanic);
        redstone.live_toggle = true;
        redstone.dependencies = vec![id("mechanic:gravity")];

        let mut zombie = descriptor("mob:zombie", ModuleKind::Mob);
        zombie.dependencies = vec![id("mechanic:gravity")];

        let mut flat = descriptor("mechanic:flat_world", ModuleKind::Mechanic);
        flat.default_enabled = false;
        flat.conflicts = vec![id("mechanic:gravity")];

        let mut old_only = descriptor("mechanic:old_only", ModuleKind::Mechanic);
        old_only.supported_protocols = ProtocolRange::new(107, 340);
        old_only.default_enabled = false;

        ModuleManager::new(
            vec![gravity, redstone, zombie, flat, old_only],
            protocol(765),
        )
        .expect("manager")
    }

    #[test]
    fn validates_module_ids() {
        assert_eq!(id("mob:zombie").kind(), ModuleKind::Mob);
        assert!(ModuleId::parse("zombie").is_err());
        assert!(ModuleId::parse("unknown:thing").is_err());
        assert!(ModuleId::parse("mob:").is_err());
        assert!(ModuleId::parse("mob:zombie!").is_err());
    }

    #[test]
    fn defaults_resolve_dependencies_and_filter_protocols() {
        let manager = manager();
        let state = manager.state();
        assert!(state.is_enabled(&id("mechanic:gravity")));
        assert!(state.is_enabled(&id("mechanic:redstone")));
        assert!(state.is_enabled(&id("mob:zombie")));
        assert!(!state.is_enabled(&id("mechanic:flat_world")));
        assert!(!state.is_enabled(&id("mechanic:old_only")));
    }

    #[test]
    fn disabling_dependency_with_enabled_dependents_fails_atomically() {
        let mut manager = manager();
        let before = manager.state().clone();
        let error = manager
            .apply(
                &[ModuleRequest::disable(id("mechanic:gravity"))],
                protocol(765),
                false,
            )
            .expect_err("enabled dependents must block the disable");
        assert!(matches!(error, ModuleError::MissingDependency { .. }));
        assert_eq!(manager.state(), &before);
    }

    #[test]
    fn disabling_dependents_then_dependency_in_one_batch_succeeds() {
        let mut manager = manager();
        let transition = manager
            .apply(
                &[
                    ModuleRequest::disable(id("mechanic:redstone")),
                    ModuleRequest::disable(id("mob:zombie")),
                    ModuleRequest::disable(id("mechanic:gravity")),
                ],
                protocol(765),
                false,
            )
            .expect("batch disable");
        assert!(!transition.after.is_enabled(&id("mechanic:gravity")));
        assert!(!transition.after.is_enabled(&id("mechanic:old_only")));
        assert!(transition.changed.contains(&id("mechanic:gravity")));
    }

    #[test]
    fn enabling_conflicting_module_is_rejected() {
        let mut manager = manager();
        let error = manager
            .apply(
                &[ModuleRequest::enable(id("mechanic:flat_world"))],
                protocol(765),
                false,
            )
            .expect_err("conflict");
        assert!(matches!(error, ModuleError::Conflict { .. }));
    }

    #[test]
    fn version_limited_module_cannot_be_enabled() {
        let mut manager = manager();
        let error = manager
            .apply(
                &[ModuleRequest::enable(id("mechanic:old_only"))],
                protocol(765),
                false,
            )
            .expect_err("unsupported protocol");
        assert!(matches!(error, ModuleError::VersionUnsupported { .. }));

        manager
            .apply(
                &[ModuleRequest::enable(id("mechanic:old_only"))],
                protocol(200),
                false,
            )
            .expect("supported protocol");
        assert!(manager.is_enabled(&id("mechanic:old_only")));
    }

    #[test]
    fn live_toggle_contract_is_enforced() {
        let mut manager = manager();
        let error = manager
            .apply(
                &[ModuleRequest::disable(id("mob:zombie"))],
                protocol(765),
                true,
            )
            .expect_err("zombie is not live-toggleable");
        assert_eq!(
            error,
            ModuleError::LiveToggleUnsafe {
                module: id("mob:zombie")
            }
        );

        let transition = manager
            .apply(
                &[ModuleRequest {
                    id: id("mechanic:gravity"),
                    enabled: true,
                    config: Some(json!({ "multiplier": 0.08 })),
                }],
                protocol(765),
                true,
            )
            .expect("gravity is live-toggleable");
        assert_eq!(
            transition.after.configs.get(&id("mechanic:gravity")),
            Some(&json!({ "multiplier": 0.08 }))
        );
    }

    #[test]
    fn validates_module_configuration_against_object_schema() {
        let mut gravity = descriptor("mechanic:gravity", ModuleKind::Mechanic);
        gravity.live_toggle = true;
        gravity.config_schema = json!({
            "type": "object",
            "required": ["multiplier"],
            "properties": { "multiplier": { "type": "number" } }
        });
        let mut manager = ModuleManager::new(vec![gravity], protocol(765)).expect("manager");

        let error = manager
            .apply(
                &[ModuleRequest {
                    id: id("mechanic:gravity"),
                    enabled: true,
                    config: Some(json!("nope")),
                }],
                protocol(765),
                true,
            )
            .expect_err("non-object config rejected");
        assert!(matches!(error, ModuleError::InvalidConfig { .. }));

        let error = manager
            .apply(
                &[ModuleRequest {
                    id: id("mechanic:gravity"),
                    enabled: true,
                    config: Some(json!({})),
                }],
                protocol(765),
                true,
            )
            .expect_err("missing required property rejected");
        assert!(matches!(error, ModuleError::InvalidConfig { .. }));

        let error = manager
            .apply(
                &[ModuleRequest {
                    id: id("mechanic:gravity"),
                    enabled: true,
                    config: Some(json!({ "multiplier": "fast" })),
                }],
                protocol(765),
                true,
            )
            .expect_err("wrong property type rejected");
        assert!(matches!(error, ModuleError::InvalidConfig { .. }));
        assert!(manager.state().configs.is_empty(), "failed apply is atomic");

        manager
            .apply(
                &[ModuleRequest {
                    id: id("mechanic:gravity"),
                    enabled: true,
                    config: Some(json!({ "multiplier": 0.04 })),
                }],
                protocol(765),
                true,
            )
            .expect("valid config");
    }

    #[test]
    fn disabling_dependency_auto_enabled_for_another_module_is_rejected() {
        let default_off_dep = {
            let mut dep = descriptor("mechanic:base", ModuleKind::Mechanic);
            dep.default_enabled = false;
            let mut child = descriptor("mechanic:child", ModuleKind::Mechanic);
            child.dependencies = vec![id("mechanic:base")];
            let manager = ModuleManager::new(vec![dep, child], protocol(765)).expect("manager");
            assert!(manager.is_enabled(&id("mechanic:base")));
            assert!(manager.state().auto_enabled.contains(&id("mechanic:base")));
            manager
        };

        let mut manager = default_off_dep;
        let error = manager
            .apply(
                &[ModuleRequest::disable(id("mechanic:base"))],
                protocol(765),
                false,
            )
            .expect_err("child still needs base");
        assert!(matches!(error, ModuleError::MissingDependency { .. }));
    }
}
