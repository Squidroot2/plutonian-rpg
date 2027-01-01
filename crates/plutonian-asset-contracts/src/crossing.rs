//! Models, node names and dimensions of the Crossing and the road to it.

use glam::Vec3;
use plutonian_content::ContentId;

pub const FLATS_MODEL: &str = "models/listening_flats.glb";
pub const FLATS_COLLISION_MODEL: &str = "models/listening_flats_collision.glb";
pub const GATE_MODEL: &str = "models/nivalis_gate.glb";
pub const VELLIK_MODEL: &str = "models/vellik.glb";
pub const WAGON_MODEL: &str = "models/crossing_wagon.glb";

pub const GATE_ENTITY_NAME: &str = "Perimeter solid Gate leaf";
pub const GATE_SIZE: Vec3 = Vec3::new(10.05, 8.7, 1.1);

/// Every waystone that starts dead. Saves and the Listening Flats model both
/// use these IDs; `ROAD_WAYSTONES` in `scripts/blender/crossing.py` places them.
pub const REPAIRABLE_WAYSTONES: [ContentId; 4] = [
    ContentId::new("waystone_first_basin"),
    ContentId::new("waystone_past_cave"),
    ContentId::new("waystone_west_bend"),
    ContentId::new("waystone_inn_bend"),
];
/// Model nodes for a dead waystone's parts are named by prefix, then ID.
pub const DEAD_GLASS_PREFIX: &str = "Dead waystone glass ";
pub const SPENT_CELL_PREFIX: &str = "Spent cell ";

/// The two alternating leg groups use opposite gait phases.
pub const VELLIK_LEGS: [[&str; 3]; 2] = [
    ["Vellik Leg L0", "Vellik Leg R1", "Vellik Leg L2"],
    ["Vellik Leg R0", "Vellik Leg L1", "Vellik Leg R2"],
];
/// Parked Vellik static collider extents (width, height, length) in Vellik-local Bevy meters.
pub const VELLIK_COLLIDER_SIZE: Vec3 = Vec3::new(1.95, 2.2, 3.1);
pub const WAGON_WHEEL_PREFIX: &str = "Wagon Wheel ";
