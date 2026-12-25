//! Probe the perimeter in isolation so existing terrain cannot hide a gap.
use avian3d::prelude::*;
use bevy::prelude::*;

pub(crate) fn assert_blocked(
    spatial: &SpatialQuery,
    capsule: &Collider,
    filter: &SpatialQueryFilter,
    at: Vec3,
    outward: Dir3,
) {
    let origin = at - *outward * 2.0;
    assert!(
        spatial
            .cast_shape(
                capsule,
                origin,
                Quat::IDENTITY,
                outward,
                &ShapeCastConfig::from_max_distance(6.0),
                filter,
            )
            .is_some(),
        "missing perimeter collision at {at} heading {outward:?}",
    );
}
