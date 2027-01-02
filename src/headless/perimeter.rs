use crate::{headless::playing_game, player::Player, world::perimeter::assert_blocked};
use avian3d::prelude::*;
use az::CheckedAs;
use bevy::{ecs::system::RunSystemOnce, prelude::*};

// Follow the inward faces through the main shelf up to the northeast mountain breach.
const NORTH_EAST_RIM: &[(f32, f32)] = &[
    (-37.3, 27.0),
    (-46.0, 27.0),
    (-46.5, 8.0),
    (-45.5, -18.0),
    (-47.0, -48.0),
    (-55.0, -53.0),
    (-62.0, -60.0),
    (-63.0, -70.0),
    // Out through the worm canyon, around the nest cove and back.
    (-74.0, -76.0),
    (-78.5, -89.5),
    (-87.0, -89.0),
    (-92.0, -79.0),
    (-97.0, -73.0),
    (-106.0, -69.5),
    (-121.0, -69.0),
    (-128.0, -76.0),
    (-129.0, -86.0),
    (-123.0, -95.0),
    (-113.0, -101.0),
    (-100.0, -100.0),
    (-88.0, -97.0),
    (-72.0, -96.5),
    (-67.5, -80.0),
    (-57.0, -79.0),
    (-47.0, -85.0),
    (-46.0, -94.0),
    (-47.0, -108.0),
    (-46.0, -125.0),
    (-40.0, -130.7),
    (-13.0, -130.8),
    (13.0, -130.8),
    (22.0, -130.75),
];
// Continue east of the Ice Vault northeast spur breach up to the Beacon Trail breach.
const NORTH_EAST_CORNER_RIM: &[(f32, f32)] = &[
    (34.0, -130.72),
    (40.0, -130.7),
    (46.0, -125.0),
    (47.0, -104.0),
    (47.0, -84.0),
];
// Continue south of the northeast mountain breach into South Basin.
const SOUTH_EAST_RIM: &[(f32, f32)] = &[
    (47.0, -60.0),
    (47.0, -44.0),
    (46.0, -22.0),
    (47.0, 9.0),
    (46.0, 27.0),
    (19.3, 27.0),
    (20.2, 30.0),
    (26.3, 41.0),
    (30.2, 51.0),
    (30.2, 62.0),
    (29.2, 74.0),
    (27.2, 83.85),
    (18.8, 83.85),
];
const WEST_RIM: &[(f32, f32)] = &[
    (9.2, 83.85),
    (-15.3, 83.85),
    (-23.2, 74.0),
    (-26.2, 62.0),
    (-28.2, 51.0),
    (-25.2, 41.0),
    (-20.2, 30.0),
    (-19.3, 27.0),
    (-22.7, 27.0),
];

#[test]
fn the_surface_perimeter_seals_the_shelf_and_leaves_the_cave_mouth_open() {
    playing_game()
        .world_mut()
        .run_system_once(check_geometry)
        .expect("the shipped perimeter must be ready for collision probes");
}

fn check_geometry(
    spatial: SpatialQuery,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    colliders: Query<Entity, With<Collider>>,
    player: Query<&Collider, With<Player>>,
) {
    let capsule = player.single().expect("the player has a capsule");
    let filter = SpatialQueryFilter::from_excluded_entities(colliders.iter().filter(|entity| {
        !std::iter::once(*entity)
            .chain(parents.iter_ancestors(*entity))
            .any(|ancestor| {
                names
                    .get(ancestor)
                    .is_ok_and(|name| name.as_str().starts_with("Perimeter solid "))
            })
    }));

    for path in [
        NORTH_EAST_RIM,
        NORTH_EAST_CORNER_RIM,
        SOUTH_EAST_RIM,
        WEST_RIM,
    ] {
        for segment in path.windows(2) {
            let start = Vec2::from(segment[0]);
            let end = Vec2::from(segment[1]);
            let edge = end - start;
            let outward = Dir3::new(Vec3::new(edge.y, 0.0, -edge.x))
                .expect("perimeter segments have positive length");
            let steps = edge
                .length()
                .ceil()
                .checked_as::<u32>()
                .expect("perimeter edges are finite and tens of metres long");
            for step in 0..=steps {
                // CheckedAs checks range, not precision; edge step counts are below 2^24.
                let point = start.lerp(
                    end,
                    step.checked_as::<f32>()
                        .expect("perimeter step is bounded by the short edge length")
                        / steps
                            .checked_as::<f32>()
                            .expect("perimeter step count is the short edge length"),
                );
                for y in [-1.5, 2.0, 4.5] {
                    assert_blocked(
                        &spatial,
                        capsule,
                        &filter,
                        Vec3::new(point.x, y, point.y),
                        outward,
                    );
                }
                // High above a bend the crest shifts outward along both faces.
                // Sample the straight stretches where a perpendicular cast crosses the crest.
                if point.distance(start).min(point.distance(end)) > 4.0 {
                    assert_blocked(
                        &spatial,
                        capsule,
                        &filter,
                        Vec3::new(point.x, 16.5, point.y),
                        outward,
                    );
                }
            }
        }
    }

    for x in -75..=-45 {
        for y in [-1.35, 1.3, 4.5] {
            assert_blocked(
                &spatial,
                capsule,
                &filter,
                // CheckedAs checks range, not precision; -75..=-45 is exactly representable.
                Vec3::new(
                    x.checked_as::<f32>()
                        .expect("perimeter sample x is between -75 and -45")
                        * 0.5,
                    y,
                    27.0,
                ),
                Dir3::Z,
            );
        }
    }
    for at in [Vec3::new(-30.0, 8.5, 27.0), Vec3::new(14.0, 4.5, 83.85)] {
        assert_blocked(&spatial, capsule, &filter, at, Dir3::Z);
    }
    assert!(
        spatial
            .cast_shape(
                capsule,
                Vec3::new(14.0, -0.75, 82.0),
                Quat::IDENTITY,
                Dir3::Z,
                &ShapeCastConfig::from_max_distance(3.0),
                &filter,
            )
            .is_none(),
        "the perimeter must leave the cave throat open",
    );
    assert!(
        spatial
            .cast_shape(
                capsule,
                Vec3::new(45.5, 1.2, -72.0),
                Quat::IDENTITY,
                Dir3::X,
                &ShapeCastConfig::from_max_distance(3.5),
                &filter,
            )
            .is_none(),
        "the perimeter must leave the northeast mountain pass breach open",
    );
    assert!(
        spatial
            .cast_shape(
                capsule,
                Vec3::new(28.0, 2.0, -129.0),
                Quat::IDENTITY,
                Dir3::NEG_Z,
                &ShapeCastConfig::from_max_distance(3.5),
                &filter,
            )
            .is_none(),
        "the perimeter must leave the Ice Vault northeast spur breach open",
    );
}
