use crate::{
    GameState,
    broodmother::{self, Broodmother},
    combat::{ActorDefeated, CombatSystems, ConfirmedHit, Dead},
    content::LocationId,
    dialogue::{DialogueRegistry, NoticeId},
    dungeon::DungeonTarget,
    experience::{DiscoveredLocations, ExperienceUpdates},
    interaction::{CorpseLoot, unobstructed},
    loading::{GameAssets, LoadStatus, spawn_static_scenes},
    player::{PLAYER_GROUND_OFFSET, Player},
    quest::{QuestAction, QuestJournal},
    save::EncounterId,
    world::{Area, SessionEntity, SpawnWorld, WorldLayout},
};
use avian3d::prelude::{ColliderConstructorHierarchyReady, SpatialQuery};
use bevy::{gltf::Gltf, prelude::*};

/// World-space origin of the underground Worm Nest interior (`Area::WormNest`).
/// Separated horizontally and vertically from the surface shelf, Old Relay, Listening Flats,
/// and South Basin while remaining comfortably inside `Outpost` recovery bounds.
pub(crate) const ORIGIN: Vec3 = Vec3::new(-98.0, -12.0, -68.0);
pub(crate) const LOCATION_ID: LocationId = LocationId::new("worm_nest");
pub(crate) const PLAYER_EYE_HEIGHT_M: f32 = 1.55;

const INTERIOR_LANDING_PROBE_HEIGHT: f32 = 2.6;
const SURFACE_RETURN_PROBE_HEIGHT: f32 = 3.0;
const PLAYER_EYE_OFFSET_Y: f32 = PLAYER_EYE_HEIGHT_M - PLAYER_GROUND_OFFSET;
const BROODMOTHER_SIGHT_RANGE_M: f32 = 26.0;

// Match the Worm Nest notice IDs in data/dialogue/catalog.dialogue.ron.
pub(crate) const BURROW_OBSTRUCTED: NoticeId = NoticeId("worm_nest.burrow_obstructed");
pub(crate) const WORM_NEST_NOTICES: &[NoticeId] = &[BURROW_OBSTRUCTED];

/// Solid collider name of the surface descent burrow in `outpost.glb` / `collision.glb`.
#[cfg(test)]
pub(crate) const DESCENT_BURROW_NAME: &str = "Worm nest solid descent burrow";
/// Surface ice-burrow center in the northwest Worm Nest cove (Bevy world X/Z).
pub(crate) const SURFACE_ENTRANCE: Vec3 = Vec3::new(-59.5, 0.0, -65.5);
/// Stable surface approach and return-ledge position directly east of the descent burrow.
pub(crate) const SURFACE_RETURN_LEDGE: Vec3 = Vec3::new(-57.2, 0.0, -65.5);

/// Interior player landing position in the entry vestibule (local to `ORIGIN`).
pub(crate) const INTERIOR_LANDING_LOCAL: Vec3 = Vec3::new(0.0, 0.0, -3.5);
/// Interior return-prompt anchor beside the vestibule ice chimney (local to `ORIGIN`).
pub(crate) const INTERIOR_EXIT_LOCAL: Vec3 = Vec3::new(0.0, 0.0, 1.0);
/// Midpoint of the narrow burrow gallery (local to `ORIGIN`).
#[cfg(any(test, feature = "smoke"))]
pub(crate) const GALLERY_CENTER_LOCAL: Vec3 = Vec3::new(0.0, 0.0, -18.0);
/// Dark west ambush alcove off the burrow gallery for Centiworms (local to `ORIGIN`).
#[cfg(test)]
pub(crate) const WEST_ALCOVE_LOCAL: Vec3 = Vec3::new(-4.5, 0.0, -16.0);
/// East side pocket off the burrow gallery (local to `ORIGIN`).
#[cfg(test)]
pub(crate) const EAST_SIDE_POCKET_LOCAL: Vec3 = Vec3::new(6.0, 0.0, -20.0);
/// Center of the vaulted cavern for Gullet Moths (local to `ORIGIN`).
#[cfg(any(test, feature = "smoke"))]
pub(crate) const VAULTED_CAVERN_CENTER_LOCAL: Vec3 = Vec3::new(0.0, 0.0, -34.0);
/// Minimum corner of the obstacle-free Gullet Moth flight envelope (local to `ORIGIN`).
pub(crate) const VAULTED_CAVERN_CLEAR_MIN_LOCAL: Vec3 = Vec3::new(-6.5, 0.0, -40.5);
/// Maximum corner of the obstacle-free Gullet Moth flight envelope (local to `ORIGIN`).
pub(crate) const VAULTED_CAVERN_CLEAR_MAX_LOCAL: Vec3 = Vec3::new(6.5, 7.2, -27.5);
/// Midpoint of the occluded approach bend's west leg (local to `ORIGIN`).
#[cfg(test)]
pub(crate) const APPROACH_BEND_MID_LOCAL: Vec3 = Vec3::new(-11.5, 0.0, -34.0);
/// Corner of the occluded approach bend turning north toward the reveal (local to `ORIGIN`).
#[cfg(test)]
pub(crate) const APPROACH_CORNER_LOCAL: Vec3 = Vec3::new(-16.0, 0.0, -34.0);
/// Point inside the reveal throat where the Broodmother first becomes unobstructed (local to `ORIGIN`).
#[cfg(any(test, feature = "smoke", feature = "headless"))]
pub(crate) const REVEAL_POINT_LOCAL: Vec3 = Vec3::new(-16.0, 0.0, -39.0);
/// Authored Broodmother chamber anchor (local to `ORIGIN`).
#[cfg(any(test, feature = "smoke"))]
pub(crate) const BROODMOTHER_ANCHOR_LOCAL: Vec3 = Vec3::new(-16.0, 0.0, -58.5);
/// Elevated target point on the Broodmother for quest sightline checks (local to `ORIGIN`).
#[cfg(test)]
pub(crate) const BROODMOTHER_SIGHT_TARGET_LOCAL: Vec3 = Vec3::new(-16.0, 2.6, -58.5);

/// Probe origin above the Worm Nest vestibule landing floor.
pub(crate) fn interior_landing_probe() -> Vec3 {
    ORIGIN + INTERIOR_LANDING_LOCAL + Vec3::Y * INTERIOR_LANDING_PROBE_HEIGHT
}

/// Probe origin above the stable surface return ledge east of the descent burrow.
pub(crate) fn surface_return_probe() -> Vec3 {
    SURFACE_RETURN_LEDGE + Vec3::Y * SURFACE_RETURN_PROBE_HEIGHT
}

/// Spawn the surface descent target at the northwest cove burrow.
pub(crate) fn spawn_surface_entrance(commands: &mut Commands) {
    commands.spawn((
        SessionEntity,
        crate::world::AreaScope(Area::Surface),
        DungeonTarget::WormNestEntrance,
        Name::new("Worm Nest entrance"),
        Transform::from_translation(SURFACE_ENTRANCE),
    ));
}

/// Activates the Worm Nest quest whenever `worm_nest` is in `discovered` during Outpost sessions.
pub(crate) fn sync_discovery_quest(
    journal: &mut QuestJournal,
    discovered: &DiscoveredLocations,
    layout: WorldLayout,
) {
    if layout == WorldLayout::Campaign
        && discovered.0.contains(&LOCATION_ID)
        && !journal.has_occurred(QuestAction::DiscoveredWormNest)
    {
        journal.record(QuestAction::DiscoveredWormNest);
    }
}

pub(crate) struct WormNestPlugin;

impl Plugin for WormNestPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DialogueRegistry>()
            .world_mut()
            .resource_mut::<DialogueRegistry>()
            .require_notices(WORM_NEST_NOTICES);
        app.add_observer(spawn_interior).add_systems(
            Update,
            (
                record_broodmother_hit,
                sight_broodmother,
                record_broodmother_defeat,
            )
                .chain()
                .after(CombatSystems::Resolve)
                .before(ExperienceUpdates)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

fn record_broodmother_hit(
    mut hits: MessageReader<ConfirmedHit>,
    players: Query<(Entity, &Player)>,
    broodmothers: Query<(&EncounterId, &CorpseLoot), With<Broodmother>>,
    mut journal: ResMut<QuestJournal>,
) {
    let Ok((player_entity, player)) = players.single() else {
        hits.clear();
        return;
    };
    if player.area != Area::WormNest {
        hits.clear();
        return;
    }
    for hit in hits.read() {
        if hit.source == player_entity
            && let Ok((&id, loot)) = broodmothers.get(hit.target)
            && id == EncounterId::Added(broodmother::ENCOUNTER_ID)
            && loot.area == Area::WormNest
        {
            journal.record(QuestAction::SightedBroodmother);
        }
    }
}

fn sight_broodmother(
    players: Query<(Entity, &Transform, &Player), Without<Dead>>,
    broodmothers: Query<
        (Entity, &Transform, &EncounterId, &CorpseLoot),
        (With<Broodmother>, Without<Dead>),
    >,
    spatial: SpatialQuery,
    mut journal: ResMut<QuestJournal>,
) {
    if journal.has_occurred(QuestAction::SightedBroodmother) {
        return;
    }
    let Ok((player_entity, player_transform, player)) = players.single() else {
        return;
    };
    if player.area != Area::WormNest {
        return;
    }
    let origin = player_transform.translation + Vec3::Y * PLAYER_EYE_OFFSET_Y;
    for (brood_entity, brood_transform, &id, loot) in &broodmothers {
        if id != EncounterId::Added(broodmother::ENCOUNTER_ID) || loot.area != Area::WormNest {
            continue;
        }
        let target = broodmother::sight_target(brood_transform);
        let delta = target - origin;
        let distance = delta.length();
        if distance <= BROODMOTHER_SIGHT_RANGE_M
            && (distance <= 0.001
                || unobstructed(
                    &spatial,
                    origin,
                    delta,
                    distance,
                    player_entity,
                    brood_entity,
                ))
        {
            journal.record(QuestAction::SightedBroodmother);
            break;
        }
    }
}

fn record_broodmother_defeat(
    mut defeats: MessageReader<ActorDefeated>,
    broodmothers: Query<&EncounterId, With<Broodmother>>,
    mut journal: ResMut<QuestJournal>,
) {
    for &ActorDefeated(entity) in defeats.read() {
        if let Ok(&id) = broodmothers.get(entity)
            && id == EncounterId::Added(broodmother::ENCOUNTER_ID)
        {
            journal.record(QuestAction::DefeatedBroodmother);
        }
    }
}

fn spawn_interior(
    _: On<SpawnWorld>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    mut commands: Commands,
) {
    let Some(scenes) = &assets.worm_nest_interior else {
        return;
    };
    let collision = spawn_static_scenes(
        &mut commands,
        &models,
        scenes,
        ("Worm Nest interior visuals", "Worm Nest interior collision"),
        ORIGIN,
        Area::WormNest,
    );
    commands.entity(collision).observe(
        |_: On<ColliderConstructorHierarchyReady>, mut status: ResMut<LoadStatus>| {
            status.worm_nest_interior_collision_ready = true;
        },
    );
    commands.spawn((
        SessionEntity,
        crate::world::AreaScope(Area::WormNest),
        DungeonTarget::WormNestExit,
        Name::new("Worm Nest return shaft"),
        Transform::from_translation(ORIGIN + INTERIOR_EXIT_LOCAL),
    ));
    spawn_surface_entrance(&mut commands);
    spawn_interior_lights(&mut commands);
}

fn spawn_interior_lights(commands: &mut Commands) {
    let shaft = Color::srgb(0.36, 0.64, 0.94);
    let cold_ice = Color::srgb(0.30, 0.54, 0.84);
    let deep_blue = Color::srgb(0.26, 0.48, 0.78);
    let brood_amber = Color::srgb(1.0, 0.50, 0.18);
    for (offset, color, intensity, range) in [
        // Entry vestibule return shaft spill and landing fill.
        (Vec3::new(0.0, 3.8, 1.0), shaft, 65_000.0, 12.0),
        (Vec3::new(0.0, 3.6, -6.5), cold_ice, 52_000.0, 12.0),
        // Burrow gallery and east side pocket (west alcove stays dimmer for ambush).
        (Vec3::new(0.0, 3.4, -18.0), deep_blue, 48_000.0, 13.0),
        (Vec3::new(6.0, 3.2, -20.0), cold_ice, 40_000.0, 11.0),
        // Vaulted Gullet Moth cavern and west portal cue.
        (Vec3::new(0.0, 6.2, -34.0), cold_ice, 120_000.0, 22.0),
        (Vec3::new(-5.5, 4.2, -34.0), deep_blue, 60_000.0, 14.0),
        // Approach corner turn cue and reveal throat.
        (Vec3::new(-16.0, 3.8, -35.5), cold_ice, 56_000.0, 13.0),
        // Broodmother chamber cool fill + concentrated warm rear focal light.
        (Vec3::new(-16.0, 6.5, -51.5), cold_ice, 140_000.0, 24.0),
        (Vec3::new(-16.0, 3.2, -60.5), brood_amber, 95_000.0, 18.0),
    ] {
        commands.spawn((
            SessionEntity,
            crate::world::AreaScope(Area::WormNest),
            PointLight {
                color,
                intensity,
                range,
                radius: 0.45,
                ..default()
            },
            Transform::from_translation(ORIGIN + offset),
        ));
    }
}
