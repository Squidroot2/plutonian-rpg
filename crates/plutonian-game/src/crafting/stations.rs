use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{
    content::{Areas, RecipeStation},
    world::{SessionEntity, SpawnAreaContent, WorldLayout},
};

const FRAME_COLOR: Color = Color::srgb(0.22, 0.28, 0.33);
const ALLOY_COLOR: Color = Color::srgb(0.52, 0.57, 0.61);
const BENCH_BLUE_COLOR: Color = Color::srgb(0.19, 0.48, 0.58);
pub(crate) const BENCH_CENTER_OFFSET_M: f32 = 0.45;
pub(crate) const POT_CENTER_OFFSET_M: f32 = 0.35;

/// Spawn authored crafting stations and cooking pots for each Campaign Area.
pub(crate) fn spawn_area_stations(
    event: On<SpawnAreaContent>,
    areas: Res<Areas>,
    layout: Res<WorldLayout>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    let Some(area) = areas.get(event.area) else {
        return;
    };
    let mut benches = Vec::new();
    let mut pots = Vec::new();
    for site in &area.stations {
        let world = areas
            .local_to_world(event.area, site.ground_local)
            .expect("validated station world position");
        let ground = Vec3::from_array(world);
        match site.kind {
            RecipeStation::CraftingStation => benches.push(ground),
            RecipeStation::CookingPot => pots.push(ground),
        }
    }
    spawn_benches(&mut commands, &mut meshes, &mut materials, &benches);
    spawn_pots(&mut commands, &mut meshes, &mut materials, &pots);
}

/// Spawn a cooking pot on the floor at each of `sites`.
pub(crate) fn spawn_pots(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    sites: &[Vec3],
) {
    if sites.is_empty() {
        return;
    }
    let frame = materials.add(FRAME_COLOR);
    let alloy = materials.add(ALLOY_COLOR);
    let amber = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.34, 0.11),
        emissive: LinearRgba::rgb(0.45, 0.12, 0.02),
        ..default()
    });
    let burner = meshes.add(Cylinder::new(0.32, 0.34));
    let heating_ring = meshes.add(Torus::new(0.20, 0.30));
    let pot = meshes.add(Cylinder::new(0.26, 0.28));
    let lid = meshes.add(Cylinder::new(0.28, 0.045));
    let handle = meshes.add(Cuboid::new(0.14, 0.055, 0.06));
    for &ground in sites {
        let kind = RecipeStation::CookingPot;
        commands
            .spawn((
                SessionEntity,
                Name::new(kind.name()),
                kind,
                Transform::from_translation(ground + Vec3::Y * POT_CENTER_OFFSET_M),
                Visibility::default(),
                RigidBody::Static,
                Collider::cylinder(0.32, 0.70),
            ))
            .with_children(|parts| {
                part(parts, &burner, &frame, Vec3::NEG_Y * 0.18);
                part(parts, &heating_ring, &amber, Vec3::ZERO);
                part(parts, &pot, &alloy, Vec3::Y * 0.15);
                part(parts, &lid, &frame, Vec3::Y * 0.30);
                part(parts, &handle, &alloy, Vec3::Y * 0.35);
            });
    }
}

/// Spawn a crafting station on the floor at each of `sites`.
pub(crate) fn spawn_benches(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    sites: &[Vec3],
) {
    if sites.is_empty() {
        return;
    }
    let frame = materials.add(FRAME_COLOR);
    let alloy = materials.add(ALLOY_COLOR);
    let blue = materials.add(BENCH_BLUE_COLOR);

    let deck = meshes.add(Cuboid::new(1.20, 0.13, 0.68));
    let trestle = meshes.add(Cuboid::new(0.12, 0.76, 0.48));
    let tool_mat = meshes.add(Cuboid::new(0.55, 0.025, 0.37));
    let vise = meshes.add(Cuboid::new(0.26, 0.13, 0.32));
    for &ground in sites {
        let kind = RecipeStation::CraftingStation;
        commands
            .spawn((
                SessionEntity,
                Name::new(kind.name()),
                kind,
                Transform::from_translation(ground + Vec3::Y * BENCH_CENTER_OFFSET_M),
                Visibility::default(),
                RigidBody::Static,
                Collider::cuboid(1.20, 0.90, 0.68),
            ))
            .with_children(|parts| {
                for x in [-0.47, 0.47] {
                    part(parts, &trestle, &frame, Vec3::new(x, -0.07, 0.0));
                }
                part(parts, &deck, &alloy, Vec3::Y * 0.37);
                part(parts, &tool_mat, &blue, Vec3::new(-0.15, 0.44, 0.0));
                part(parts, &vise, &frame, Vec3::new(0.38, 0.50, 0.10));
            });
    }
}

fn part(
    parent: &mut ChildSpawnerCommands,
    mesh: &Handle<Mesh>,
    material: &Handle<StandardMaterial>,
    offset: Vec3,
) {
    parent.spawn((
        Mesh3d(mesh.clone()),
        MeshMaterial3d(material.clone()),
        Transform::from_translation(offset),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{AreaId, AreaStationDefinition, test_areas};

    fn station_app(areas: Areas, layout: WorldLayout) -> App {
        let mut app = App::new();
        app.insert_resource(areas)
            .insert_resource(layout)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<StandardMaterial>>()
            .add_observer(spawn_area_stations);
        app
    }

    fn trigger(app: &mut App, area: AreaId, seed_pickups: bool) {
        app.world_mut()
            .trigger(SpawnAreaContent { area, seed_pickups });
        app.world_mut().flush();
    }

    fn assert_vec3_close(actual: Vec3, expected: Vec3, label: &str) {
        const EPS: f32 = 1e-4;
        assert!(
            (actual - expected).abs().max_element() < EPS,
            "{label}: expected {expected}, got {actual}"
        );
    }

    #[test]
    fn shipped_stations_spawn_at_original_sites_with_shared_handles() {
        let areas = test_areas();
        let mut app = station_app(areas, WorldLayout::Campaign);
        trigger(&mut app, AreaId::NivalisBasin, true);
        trigger(&mut app, AreaId::TrapperRidge, true);

        let expected = [
            (
                RecipeStation::CraftingStation,
                Vec3::new(11.65, -0.825 + BENCH_CENTER_OFFSET_M, -4.65),
            ),
            (
                RecipeStation::CraftingStation,
                Vec3::new(-11.25, -1.01548 + BENCH_CENTER_OFFSET_M, 5.60),
            ),
            (
                RecipeStation::CraftingStation,
                Vec3::new(-107.6, -1.46 + BENCH_CENTER_OFFSET_M, 163.2),
            ),
            (
                RecipeStation::CraftingStation,
                Vec3::new(54.6, 7.0 + BENCH_CENTER_OFFSET_M, 455.0),
            ),
            (
                RecipeStation::CookingPot,
                Vec3::new(11.30, -0.825 + POT_CENTER_OFFSET_M, -1.30),
            ),
            (
                RecipeStation::CookingPot,
                Vec3::new(-11.55, -1.01548 + POT_CENTER_OFFSET_M, 9.95),
            ),
        ];

        let mut query = app.world_mut().query::<(
            &RecipeStation,
            &Name,
            &Transform,
            &RigidBody,
            &Collider,
            &Children,
        )>();
        let spawned: Vec<_> = query.iter(app.world()).collect();
        let bench_count = spawned
            .iter()
            .filter(|(kind, ..)| **kind == RecipeStation::CraftingStation)
            .count();
        let pot_count = spawned
            .iter()
            .filter(|(kind, ..)| **kind == RecipeStation::CookingPot)
            .count();
        assert_eq!(bench_count, 4);
        assert_eq!(pot_count, 2);

        for (expected_kind, expected_pos) in expected {
            let (kind, name, transform, body, collider, children) = spawned
                .iter()
                .find(|(kind, _, transform, ..)| {
                    **kind == expected_kind
                        && (transform.translation - expected_pos).abs().max_element() < 1e-4
                })
                .unwrap_or_else(|| panic!("missing {expected_kind:?} at {expected_pos}"));
            assert_eq!(name.as_str(), kind.name());
            assert_eq!(**body, RigidBody::Static);
            assert_vec3_close(transform.translation, expected_pos, kind.name());
            assert_eq!(children.len(), 5);
            match kind {
                RecipeStation::CraftingStation => {
                    assert!(collider.shape().as_cuboid().is_some());
                }
                RecipeStation::CookingPot => {
                    assert!(collider.shape().as_cylinder().is_some());
                }
            }
        }

        // Nivalis allocates bench (4 meshes, 3 materials) + pot (5 meshes, 3 materials);
        // Trapper Ridge allocates bench (4 meshes, 3 materials) with no pot handles.
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 4 + 5 + 4);
        assert_eq!(
            app.world().resource::<Assets<StandardMaterial>>().len(),
            3 + 3 + 3
        );
    }

    #[test]
    fn spawning_handles_nonzero_origin_missing_backdrop_empty_list_and_smoke_arena() {
        let mut areas = test_areas();
        let area_def = areas
            .areas
            .iter_mut()
            .find(|area| area.id == AreaId::WormNest)
            .expect("Worm Nest exists");
        area_def.origin = [20.0, -3.0, 40.0];
        area_def.backdrop = None;
        area_def.stations.push(AreaStationDefinition {
            kind: RecipeStation::CookingPot,
            ground_local: [1.5, 2.0, -4.5],
        });

        let mut app = station_app(areas.clone(), WorldLayout::Campaign);
        trigger(&mut app, AreaId::OldRelay, false);
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);
        assert_eq!(app.world().resource::<Assets<StandardMaterial>>().len(), 0);

        trigger(&mut app, AreaId::WormNest, false);
        let mut stations = app.world_mut().query::<(&RecipeStation, &Transform)>();
        let (kind, transform) = stations.single(app.world()).expect("added pot spawns");
        assert_eq!(*kind, RecipeStation::CookingPot);
        assert_vec3_close(
            transform.translation,
            Vec3::new(21.5, -1.0 + POT_CENTER_OFFSET_M, 35.5),
            "shifted pot",
        );
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 5);
        assert_eq!(app.world().resource::<Assets<StandardMaterial>>().len(), 3);

        let mut arena = station_app(areas, WorldLayout::SmokeArena);
        trigger(&mut arena, AreaId::NivalisBasin, true);
        trigger(&mut arena, AreaId::WormNest, true);
        let mut arena_stations = arena.world_mut().query::<&RecipeStation>();
        assert_eq!(arena_stations.iter(arena.world()).count(), 0);
        assert_eq!(arena.world().resource::<Assets<Mesh>>().len(), 0);
        assert_eq!(
            arena.world().resource::<Assets<StandardMaterial>>().len(),
            0
        );
    }
}
