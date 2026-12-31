use talon_core::module::ModuleId;
use crate::entity::Vec3;

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub id: u64,
    pub uuid: [u8; 16],
    pub username: String,
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}
