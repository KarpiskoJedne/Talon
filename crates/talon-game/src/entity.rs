use talon_core::module::ModuleId;

/// Three-dimensional position or velocity in blocks / blocks per tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub const fn zero() -> Self {
        Self::new(0.0, 0.0, 0.0)
    }

    pub fn horizontal_distance(self, other: Self) -> f64 {
        let dx = self.x - other.x;
        let dz = self.z - other.z;
        (dx * dx + dz * dz).sqrt()
    }
}

/// A minimal simulated entity. Mob-specific behavior is resolved by the
/// module ID rather than by a Rust enum per registry entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    pub id: u64,
    pub kind: String,
    pub module: ModuleId,
    pub position: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub health: f32,
    pub max_health: f32,
    pub ai_enabled: bool,
}

impl Entity {
    pub fn new(
        id: u64,
        kind: impl Into<String>,
        module: ModuleId,
        position: Vec3,
        health: f32,
    ) -> Self {
        Self {
            id,
            kind: kind.into(),
            module,
            position,
            velocity: Vec3::zero(),
            on_ground: position.y <= 0.0,
            health,
            max_health: health,
            ai_enabled: true,
        }
    }
}
