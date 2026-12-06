//! Sample shipped walking routes for footing and player capsule clearance.

use crate::{player::PLAYER_GROUND_OFFSET, terrain::walkable_height};
use avian3d::prelude::*;
use az::CheckedAs;
use bevy::prelude::*;

pub(crate) fn check_route(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    capsule: &Collider,
    route: &[(f32, f32)],
    expected_floor: f32,
    floor_tolerance: f32,
) {
    for &[start, end] in route.array_windows() {
        for point in segment_samples(Vec2::from(start), Vec2::from(end), 0.45) {
            let origin = Vec3::new(point.x, expected_floor + 2.5, point.y);
            let feet = walkable_height(spatial, filter, origin, 4.0, 0.0)
                .unwrap_or_else(|| panic!("missing floor below {origin}"));
            assert!(
                (feet - expected_floor).abs() < floor_tolerance,
                "unexpected floor height {feet} below {origin}"
            );
            let center = origin.with_y(feet + PLAYER_GROUND_OFFSET + 0.10);
            assert!(
                spatial
                    .shape_intersections(capsule, center, Quat::IDENTITY, filter)
                    .is_empty(),
                "walking route is blocked at {center}"
            );
        }
    }
}

/// Sample both endpoints of a nonempty segment with no gap wider than `spacing`.
pub(crate) fn segment_samples(start: Vec2, end: Vec2, spacing: f32) -> impl Iterator<Item = Vec2> {
    let steps = (start.distance(end) / spacing)
        .ceil()
        .checked_as::<u32>()
        .expect("short segment has a representable step count")
        .max(1);
    // Segment lengths are tens of metres; the step count and index are exactly representable.
    let count = steps.checked_as::<f32>().expect("small step count");
    (0..=steps).map(move |i| {
        start.lerp(
            end,
            i.checked_as::<f32>().expect("small step index") / count,
        )
    })
}
