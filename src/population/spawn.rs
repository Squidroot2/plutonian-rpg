//! Puts a workload's field and actors into the world
//! through the same functions the game spawns its own with.

use super::{
    driver::PopulationConfig,
    placement::{Kind, LANE_WALL_HALF_M, Placement},
    workload::Scenario,
};
use crate::{
    content::{Areas, ContentId, Enemies, EnemyArchetype, Items, NpcId, Npcs, Shops},
    crossing::spawn_stationed_speaker,
    enemy::{EncounterClass, spawn_variant},
    loading::{EnemyVisuals, GameAssets},
    npc_route::{NpcRoute, RouteStop},
    save::EncounterId,
    world::{AreaId, AreaTerrain, SessionEntity, SpawnAreaContent, own_in_area},
};
use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, gltf::Gltf, prelude::*};
use plutonian_game::roach;

/// Clear ground past the outermost actor.
const FIELD_MARGIN_M: f32 = 10.0;
/// Never smaller than the arena floor the field covers.
const FIELD_MIN_HALF_M: f32 = 14.0;
/// Just under the arena floor, so the two do not flicker where they overlap.
const FIELD_TOP_M: f32 = -0.001;
const LANE_WALL_HEIGHT_M: f32 = 2.0;
const WALKER_PAUSE_S: f32 = 0.5;

/// One actor the workload added, and what it has been seen to do.
#[derive(Component)]
pub(super) struct PopulationActor {
    pub(super) kind: Kind,
    stops: Vec<Vec2>,
    pub(super) last: Vec3,
    /// Horizontal distance covered during the measurement window.
    pub(super) travel_m: f32,
    /// Whether an enemy ever took notice of the player.
    pub(super) engaged: bool,
}

/// The floor the population stands on, built with the Area
/// so that it gets colliders and navigation like any terrain.
pub(super) fn spawn_field(
    event: On<SpawnAreaContent>,
    config: Res<PopulationConfig>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut commands: Commands,
) {
    if event.area != AreaId::NivalisBasin || matches!(config.workload.scenario, Scenario::Normal) {
        return;
    }
    let half_m = config
        .placements
        .iter()
        .flat_map(|placement| placement.stops.iter().chain([&placement.at]))
        .map(|point| point.abs().max_element() + FIELD_MARGIN_M)
        .fold(FIELD_MIN_HALF_M, f32::max)
        .ceil();
    let ground = materials.add(Color::srgb(0.16, 0.23, 0.32));
    let mut block = |name: &'static str, size: Vec3, at: Vec3| {
        commands.spawn((
            SessionEntity,
            Name::new(name),
            AreaTerrain,
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(ground.clone()),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(at),
        ));
    };
    block(
        "Population field",
        Vec3::new(2.0 * half_m, 1.0, 2.0 * half_m),
        Vec3::Y * (FIELD_TOP_M - 0.5),
    );
    if matches!(config.workload.scenario, Scenario::Lanes { .. }) {
        for placement in &config.placements {
            let [start, end] = placement.stops[..] else {
                continue;
            };
            let middle = start.midpoint(end);
            block(
                "Population lane wall",
                Vec3::new(
                    2.0 * LANE_WALL_HALF_M.x,
                    LANE_WALL_HEIGHT_M,
                    2.0 * LANE_WALL_HALF_M.y,
                ),
                Vec3::new(middle.x, 0.5 * LANE_WALL_HEIGHT_M, middle.y),
            );
        }
    }
}

#[derive(SystemParam)]
pub(super) struct Catalogs<'w> {
    areas: Res<'w, Areas>,
    enemies: Res<'w, Enemies>,
    npcs: Res<'w, Npcs>,
    items: Res<'w, Items>,
    shops: Res<'w, Shops>,
    visuals: Res<'w, EnemyVisuals>,
    assets: Res<'w, GameAssets>,
    models: Res<'w, Assets<Gltf>>,
}

pub(super) fn spawn_actors(placements: &[Placement], catalogs: &Catalogs, commands: &mut Commands) {
    let character = catalogs
        .models
        .get(&catalogs.assets.character)
        .expect("the validated character rig must remain loaded")
        .scenes[0]
        .clone();
    let roach = catalogs
        .enemies
        .get(EnemyArchetype::Roach.id())
        .expect("the roach definition is validated");
    let mut civilians = NpcId::CARAVAN.into_iter().cycle();
    for placement in placements {
        let height = match placement.kind {
            Kind::Idle | Kind::Walker => 0.0,
            Kind::Pursuer | Kind::Waiting => roach::GROUND_OFFSET,
        };
        let at = Vec3::new(placement.at.x, height, placement.at.y);
        let entity = match placement.kind {
            Kind::Idle | Kind::Walker => {
                let entity = spawn_stationed_speaker(
                    commands,
                    &catalogs.npcs,
                    &catalogs.items,
                    &catalogs.shops,
                    &character,
                    civilians.next().expect("the cycle never ends"),
                    at,
                    Quat::from_rotation_y(placement.yaw) * Vec3::Z,
                    &crate::quest::QuestJournal::default(),
                );
                own_in_area(commands, entity, AreaId::NivalisBasin);
                entity
            }
            Kind::Pursuer | Kind::Waiting => spawn_variant(
                commands,
                &catalogs.visuals,
                roach,
                Transform::from_translation(at).with_rotation(Quat::from_rotation_y(placement.yaw)),
                AreaId::NivalisBasin,
                EncounterId::Added(ContentId::new("population")),
                EncounterClass::Disposable,
                None,
                &catalogs.areas,
            ),
        };
        commands.entity(entity).insert(PopulationActor {
            kind: placement.kind,
            stops: placement.stops.clone(),
            last: at,
            travel_m: 0.0,
            engaged: false,
        });
    }
}

/// Set the walkers off, all on the same tick.
pub(super) fn release_walkers(actors: &Query<(Entity, &PopulationActor)>, commands: &mut Commands) {
    for (entity, actor) in actors {
        if actor.kind != Kind::Walker {
            continue;
        }
        let stops = actor
            .stops
            .iter()
            .map(|&stop| RouteStop::new(stop, Vec3::Z, WALKER_PAUSE_S))
            .collect();
        commands
            .entity(entity)
            .insert(NpcRoute::starting_at(AreaId::NivalisBasin, stops, 1));
    }
}
