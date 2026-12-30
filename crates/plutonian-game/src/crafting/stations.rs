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
    fn spawning_follows_catalog_origins_and_skips_empty_or_arena_builds() {
        let mut areas = test_areas();
        let shifted_area = AreaId::WormNest;
        let added_local = [1.5, 2.0, -4.5];
        let area_def = areas
            .areas
            .iter_mut()
            .find(|area| area.id == shifted_area)
            .expect("Worm Nest exists");
        area_def.origin = [20.0, -3.0, 40.0];
        area_def.backdrop = None;
        area_def.stations.push(AreaStationDefinition {
            kind: RecipeStation::CookingPot,
            ground_local: added_local,
        });

        let mut app = station_app(areas.clone(), WorldLayout::Campaign);
        trigger(&mut app, AreaId::OldRelay, false);
        assert_eq!(
            app.world_mut()
                .query::<&RecipeStation>()
                .iter(app.world())
                .count(),
            0,
            "an Area with an empty stations list spawns no stations"
        );

        let triggered = [AreaId::NivalisBasin, AreaId::TrapperRidge, shifted_area];
        for area in [AreaId::NivalisBasin, AreaId::TrapperRidge] {
            trigger(&mut app, area, true);
        }
        // Trigger the shifted Area without pickup seeding and with no backdrop.
        trigger(&mut app, shifted_area, false);

        let mut query = app
            .world_mut()
            .query::<(&RecipeStation, &Name, &Transform, &RigidBody, &Collider)>();
        let spawned: Vec<_> = query.iter(app.world()).collect();
        let expected_total: usize = triggered
            .iter()
            .map(|&area| areas.expect(area).stations.len())
            .sum();
        assert_eq!(spawned.len(), expected_total);

        for area in triggered {
            for site in &areas.expect(area).stations {
                let ground = Vec3::from_array(
                    areas
                        .local_to_world(area, site.ground_local)
                        .expect("catalog station resolves"),
                );
                let offset = match site.kind {
                    RecipeStation::CraftingStation => BENCH_CENTER_OFFSET_M,
                    RecipeStation::CookingPot => POT_CENTER_OFFSET_M,
                };
                let expected_pos = ground + Vec3::Y * offset;
                let (kind, name, transform, body, collider) = spawned
                    .iter()
                    .find(|(kind, _, transform, ..)| {
                        **kind == site.kind
                            && (transform.translation - expected_pos).abs().max_element() < 1e-4
                    })
                    .unwrap_or_else(|| {
                        panic!("missing {:?} for {area} at {expected_pos}", site.kind)
                    });
                assert_eq!(name.as_str(), kind.name());
                assert_eq!(**body, RigidBody::Static);
                assert_vec3_close(transform.translation, expected_pos, kind.name());
                match kind {
                    RecipeStation::CraftingStation => {
                        assert!(collider.shape().as_cuboid().is_some());
                    }
                    RecipeStation::CookingPot => {
                        assert!(collider.shape().as_cylinder().is_some());
                    }
                }
            }
        }

        let mut arena = station_app(areas, WorldLayout::SmokeArena);
        for area in triggered {
            trigger(&mut arena, area, true);
        }
        let mut arena_stations = arena.world_mut().query::<&RecipeStation>();
        assert_eq!(arena_stations.iter(arena.world()).count(), 0);
    }
}
