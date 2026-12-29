use avian3d::prelude::*;
use bevy::prelude::*;

use crate::{content::RecipeStation, world::SessionEntity};

// Both Nivalis pairs sit on the authored decks, clear of the beds, storage, and doorways.
// Ilo's camp bench sits on the Listening Flats floor outside his tent.
const CAMP_DECK_Y: f32 = -0.825;
const WORKSHOP_DECK_Y: f32 = -1.01548;
/// Ground center of the crafting station outside Ilo's tent.
pub const ILO_BENCH_SITE: Vec3 = Vec3::new(-107.6, -1.46, 163.2);
const FRAME_COLOR: Color = Color::srgb(0.22, 0.28, 0.33);
const ALLOY_COLOR: Color = Color::srgb(0.52, 0.57, 0.61);
const BENCH_SITES: [Vec3; 3] = [
    Vec3::new(11.65, CAMP_DECK_Y, -4.65),
    Vec3::new(-11.25, WORKSHOP_DECK_Y, 5.60),
    ILO_BENCH_SITE,
];
const POT_SITES: [Vec3; 2] = [
    Vec3::new(11.30, CAMP_DECK_Y, -1.30),
    Vec3::new(-11.55, WORKSHOP_DECK_Y, 9.95),
];

/// Spawn Nivalis Basin's benches and cooking pots.
pub(crate) fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let frame = materials.add(FRAME_COLOR);
    let alloy = materials.add(ALLOY_COLOR);
    spawn_benches(commands, meshes, materials, &BENCH_SITES);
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
    for ground in POT_SITES {
        let kind = RecipeStation::CookingPot;
        commands
            .spawn((
                SessionEntity,
                Name::new(kind.name()),
                kind,
                Transform::from_translation(ground + Vec3::Y * 0.35),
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
    let frame = materials.add(FRAME_COLOR);
    let alloy = materials.add(ALLOY_COLOR);
    let blue = materials.add(Color::srgb(0.19, 0.48, 0.58));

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
                Transform::from_translation(ground + Vec3::Y * 0.45),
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
