//! Dimensions that authored geometry is built and checked against.

/// Collision radius shared by every Plutonian, whatever their appearance,
/// and by the `Humanoid` navigation mesh.
pub const PLUTONIAN_COLLIDER_RADIUS_M: f32 = 0.32;
/// Length in metres of the player capsule's cylindrical section,
/// excluding the two hemispherical caps.
pub const PLAYER_COLLIDER_LENGTH: f32 = 1.15;
/// Height in metres of the player capsule's centre above the ground it stands on.
pub const PLAYER_GROUND_OFFSET: f32 = 0.905;
