use crate::{
    content::{ContentId, EnemyDefinition},
    dungeon::Area,
    enemy::{self, ChamberBounds, EnemyClip, EnemyModel, MeleeProfile},
    loading::EnemyVisuals,
    worm_nest::ORIGIN,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;

#[allow(
    dead_code,
    reason = "stable Broodmother identity for #401 quest completion; exercised by headless tests"
)]
pub(crate) const ENCOUNTER_ID: ContentId = ContentId::new("worm_nest_broodmother");

pub(crate) const MODEL: EnemyModel = EnemyModel {
    path: "models/broodmother.glb",
    clips: [
        EnemyClip::new("BroodmotherIdle", 2.4),
        EnemyClip::new("BroodmotherSlam", 3.3),
        EnemyClip::new("BroodmotherDeath", 1.5),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("BroodmotherShift", 1.2)),
};
pub(crate) const GROUND_OFFSET: f32 = 1.45;
const SIGHT_TARGET_OFFSET: Vec3 = Vec3::new(0.0, 1.15, 0.0);
pub(crate) const ATTACK_ORIGIN: Vec3 = Vec3::new(0.0, 0.40, 2.10);
const WINDUP_EMISSIVE_BOOST: f32 = 2.8;
const CHAMBER_POST_RADIUS_M: f32 = 5.0;
const CHAMBER_SIGHT_RANGE_M: f32 = 17.0;
const CHAMBER_TURN_SPEED: f32 = 2.8;

const CHAMBER_MIN_LOCAL_XZ: Vec2 = Vec2::new(-27.0, -65.0);
const CHAMBER_MAX_LOCAL_XZ: Vec2 = Vec2::new(-5.0, -45.0);

#[derive(Component)]
#[require(crate::worm::WarmThroat)]
pub(crate) struct Broodmother;

/// Stable world-space sight target point on the Broodmother for chamber sightline checks (#401).
#[allow(
    dead_code,
    reason = "stable Broodmother sight target for #401 quest exploration; exercised by headless tests"
)]
pub(crate) fn sight_target(transform: &Transform) -> Vec3 {
    transform.translation + SIGHT_TARGET_OFFSET
}

pub(crate) const fn chamber_bounds() -> ChamberBounds {
    ChamberBounds {
        min_xz: Vec2::new(
            ORIGIN.x + CHAMBER_MIN_LOCAL_XZ.x,
            ORIGIN.z + CHAMBER_MIN_LOCAL_XZ.y,
        ),
        max_xz: Vec2::new(
            ORIGIN.x + CHAMBER_MAX_LOCAL_XZ.x,
            ORIGIN.z + CHAMBER_MAX_LOCAL_XZ.y,
        ),
    }
}

pub(crate) fn spawn(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: Area,
    class: enemy::EncounterClass,
) -> Entity {
    let entity = enemy::spawn_ground_melee_with_profile(
        commands,
        Broodmother,
        visuals.get(&MODEL),
        home,
        area,
        class,
        definition.melee(GROUND_OFFSET),
        collider(),
        MeleeProfile {
            sight_range: CHAMBER_SIGHT_RANGE_M,
            leash_radius: CHAMBER_POST_RADIUS_M,
            attack_origin: ATTACK_ORIGIN,
            chamber: Some(chamber_bounds()),
            turn_speed: CHAMBER_TURN_SPEED,
        },
    );
    commands
        .entity(entity)
        .insert(crate::worm::WindupThroatFlare::new(WINDUP_EMISSIVE_BOOST));
    entity
}

pub(crate) fn collider() -> Collider {
    Collider::compound(vec![
        (
            Vec3::new(0.0, -0.35, 1.55),
            Quat::IDENTITY,
            Collider::sphere(1.05),
        ),
        (
            Vec3::new(0.0, -0.25, 0.25),
            Quat::IDENTITY,
            Collider::sphere(1.15),
        ),
        (
            Vec3::new(0.0, -0.45, -1.15),
            Quat::IDENTITY,
            Collider::sphere(0.95),
        ),
        (
            Vec3::new(0.0, -0.75, -2.35),
            Quat::IDENTITY,
            Collider::sphere(0.68),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chamber_bounds_cover_wall_hugging_player_positions_and_exclude_reveal_throat() {
        let bounds = chamber_bounds();
        for inside_local in [
            Vec2::new(-26.7, -55.0),
            Vec2::new(-5.3, -55.0),
            Vec2::new(-16.0, -64.7),
            Vec2::new(-22.0, -45.3),
            Vec2::new(-10.0, -45.3),
        ] {
            let world_xz = ORIGIN.xz() + inside_local;
            assert!(
                bounds.contains(world_xz),
                "wall-hugging chamber point {inside_local} ({world_xz}) must stay inside bounds"
            );
        }
        for throat_local in [Vec2::new(-16.0, -44.9), Vec2::new(-16.0, -39.0)] {
            let world_xz = ORIGIN.xz() + throat_local;
            assert!(
                !bounds.contains(world_xz),
                "reveal throat point {throat_local} ({world_xz}) must sit outside chamber bounds"
            );
        }
    }
}
