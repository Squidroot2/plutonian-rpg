//! Campaign staging sites resolved from the active Area catalog in world space.
//!
//! Lookups here are pure catalog resolutions with no spatial queries: drivers
//! that need the walkable floor under a landing probe cast down in their own
//! world context.

use crate::{
    content::{Areas, world_point},
    world::AreaId,
};
use bevy::prelude::Vec3;

/// Starting tent cot approach in Nivalis Basin local metres.
const TENT_APPROACH_LOCAL: Vec3 = Vec3::new(9.45, 0.08, -3.55);

fn basin_mouth(areas: &Areas, portal: &str) -> Vec3 {
    areas
        .transition_ends_in(AreaId::NivalisBasin)
        .find(|(end, _)| end.portal.as_str() == portal)
        .map(|(_, anchor)| Vec3::from_array(anchor))
        .unwrap_or_else(|| panic!("Nivalis Basin must resolve a {portal:?} mouth"))
}

fn return_probe(areas: &Areas, source_area: AreaId, exit_portal: &str) -> Vec3 {
    areas
        .transition_from(source_area, exit_portal)
        .map(|route| Vec3::from_array(route.landing_world))
        .unwrap_or_else(|| {
            panic!("{source_area:?} exit {exit_portal:?} must resolve a return route")
        })
}

/// World-space mouth anchor of the Old Relay `hatch` in Nivalis Basin.
pub(crate) fn relay_hatch_mouth(areas: &Areas) -> Vec3 {
    basin_mouth(areas, "hatch")
}

/// World-space mouth anchor of `worm_nest_entrance` in Nivalis Basin.
pub(crate) fn worm_nest_entrance(areas: &Areas) -> Vec3 {
    basin_mouth(areas, "worm_nest_entrance")
}

/// Downward probe origin on Nivalis Basin for returning from `worm_nest_exit`.
/// Its `landing_world` sits above the walkable surface return ledge.
pub(crate) fn worm_nest_return_probe(areas: &Areas) -> Vec3 {
    return_probe(areas, AreaId::WormNest, "worm_nest_exit")
}

/// World-space mouth anchor of `inn_cellar_entrance` in Nivalis Basin.
#[cfg(any(test, feature = "smoke"))]
pub(crate) fn inn_cellar_hatch_anchor(areas: &Areas) -> Vec3 {
    basin_mouth(areas, "inn_cellar_entrance")
}

/// Downward probe origin on Nivalis Basin for returning from `inn_cellar_exit`.
pub(crate) fn inn_cellar_return_probe(areas: &Areas) -> Vec3 {
    return_probe(areas, AreaId::InnCellar, "inn_cellar_exit")
}

/// World-space staging point beside the starting tent's cot.
pub(crate) fn tent_approach(areas: &Areas) -> Vec3 {
    world_point(areas, AreaId::NivalisBasin, TENT_APPROACH_LOCAL)
}
