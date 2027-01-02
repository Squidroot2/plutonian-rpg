//! Shared player positioning and camera anchors for the shot suites.

use crate::{
    camera::Orbit,
    campaign_sites,
    content::Areas,
    player::{Dodge, PLAYER_GROUND_OFFSET, Player},
    terrain::walkable_height,
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

/// Resolves one Basin-local authored point into world space.
pub(super) fn basin_world_point(areas: &Areas, local: Vec3) -> Vec3 {
    crate::content::world_point(areas, AreaId::NivalisBasin, local)
}

/// The starting tent bed's interaction point, for framing shots of it.
pub(super) fn tent_bed_anchor(areas: &plutonian_game::content::Areas) -> Vec3 {
    let bed = areas
        .bed(plutonian_game::save::STARTING_TENT_BED)
        .expect("the tent bed is required");
    Vec3::from_array(bed.anchor)
}
pub(super) const COURTYARD_SPOT: Vec3 = Vec3::new(3.8, 4.0, -4.5);
pub(super) const COURTYARD_LOOK_TARGET: Vec3 = Vec3::new(0.0, 2.5, 5.0);
pub(super) const NEMI_APPROACH_SPOT: Vec3 = Vec3::new(4.3, 4.0, -2.2);
/// Height of the surface aim point above the Basin burrow mouth anchor.
const WORM_NEST_SURFACE_AIM_HEIGHT_M: f32 = 0.6;
/// Worm Nest surface entrance framing, shared by the worm-nest suite's
/// surface capture and the quest-HUD suite's discovery-refresh staging
/// on the same ledge.
pub(super) fn worm_nest_surface_target(areas: &Areas) -> Vec3 {
    campaign_sites::worm_nest_entrance(areas) + Vec3::Y * WORM_NEST_SURFACE_AIM_HEIGHT_M
}
pub(super) const WORM_NEST_SURFACE_PITCH: f32 = 0.28;
pub(super) const WORM_NEST_SURFACE_DISTANCE: f32 = 4.6;

pub(super) fn place_player(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    player: &mut Player,
    dodge: &mut Dodge,
    transform: &mut Transform,
    orbit: &mut Orbit,
    area: AreaId,
    probe: Vec3,
    look_target: Vec3,
    pitch: f32,
    distance: f32,
) {
    let ground = walkable_height(spatial, filter, probe, 12.0, 0.0)
        .unwrap_or_else(|| panic!("missing walkable ground below {probe}"));
    let pos = Vec3::new(probe.x, ground + PLAYER_GROUND_OFFSET, probe.z);
    player.respawn(dodge, transform, pos);
    player.area = area;
    let delta = look_target - pos;
    let yaw = (-delta.x).atan2(-delta.z);
    transform.rotation = Quat::from_rotation_y(yaw);
    orbit.yaw = yaw;
    orbit.pitch = pitch;
    orbit.distance = distance;
}
