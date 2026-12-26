//! The radial burst behind outward-pulse Powers: whom it strikes and how it reads.
//!
//! The shared casting cycle pays for the cast and triggers [`PulseReleased`].
//! Damage, visuals, and audio each observe that one event.

use avian3d::prelude::{Collider, ColliderOf, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

use crate::{
    combat::{Contact, Dead, Hit, PowerHit, TrainingTarget},
    content::ContentId,
    enemy::Enemy,
    guard::{GuardPost, OutpostSecurity},
    player::{PLAYER_GROUND_OFFSET, Player},
    powers::{PowerCaster, PowerVisuals},
    world::{Area, AreaTerrain, SessionEntity},
};

/// Seconds a burst takes to sweep out to its full reach and sink away.
const BURST_DURATION_S: f32 = 0.55;
/// Fraction of the full reach the burst starts from, clear of the caster's body.
const BURST_START_REACH: f32 = 0.18;
/// Fraction of the burst spent rising to full height before it sinks.
const BURST_RISE_FRACTION: f32 = 0.35;
/// Peak light the burst throws on dim ground around the caster.
const BURST_LIGHT_LUMENS: f32 = 220_000.0;
/// How far past the burst's reach its light carries, as a multiple of that reach.
const BURST_LIGHT_RANGE_FACTOR: f32 = 2.5;
const BURST_LIGHT_COLOR: Color = Color::srgb(0.62, 0.86, 1.0);
/// Stop the cover test short of the struck surface, so ground touching a
/// target's feet never counts as cover.
const COVER_MARGIN_M: f32 = 0.05;

/// A paid outward-pulse cast bursting around its caster.
#[derive(Event, Clone, Copy, Debug)]
pub struct PulseReleased {
    pub(crate) caster: Entity,
    pub(crate) power: ContentId,
    pub(crate) area: Area,
    /// The caster's body centre.
    pub(crate) origin: Vec3,
    /// Damage after the caster's Power strength, before the target's defense.
    pub(crate) damage: u16,
    pub(crate) radius_m: f32,
}

/// An expanding burst, resting on the caster's body centre.
#[derive(Component)]
pub struct PulseBurst {
    elapsed_s: f32,
    radius_m: f32,
}

/// The unit-radius burst scene, scaled to the reach of its parent [`PulseBurst`].
#[derive(Component)]
struct PulseBurstModel;

pub(crate) fn register(app: &mut App) {
    app.add_observer(strike_targets)
        .add_observer(spawn_burst)
        .add_systems(
            Update,
            advance_bursts.run_if(in_state(crate::GameState::Playing)),
        );
}

/// Hit everything the burst reaches that the caster means to harm.
///
/// Nobody aims a pulse, so the player's spares bystanders:
/// civilians always, and outpost guards until they turn hostile.
/// A [`PowerCaster`]'s harms only the player, as its projectiles do.
/// Terrain between the caster and a target is cover.
fn strike_targets(
    pulse: On<PulseReleased>,
    spatial: SpatialQuery,
    security: Option<Res<OutpostSecurity>>,
    players: Query<(), (With<Player>, Without<Dead>)>,
    foes: Query<
        Has<GuardPost>,
        (
            Or<(With<Enemy>, With<PowerCaster>, With<TrainingTarget>)>,
            Without<Dead>,
        ),
    >,
    bodies: Query<(&Collider, &Transform)>,
    terrain: Query<(), With<AreaTerrain>>,
    owners: Query<&ColliderOf>,
    mut hits: MessageWriter<PowerHit>,
) {
    let from_player = players.contains(pulse.caster);
    let guards_hostile = security.is_some_and(|security| security.hostile);
    let is_foe = |target: Entity| {
        if from_player {
            foes.get(target).is_ok_and(|guard| !guard || guards_hostile)
        } else {
            players.contains(target)
        }
    };
    let covered = |point: Vec3| {
        let delta = point - pulse.origin;
        Dir3::new(delta).is_ok_and(|direction| {
            spatial
                .cast_ray_predicate(
                    pulse.origin,
                    direction,
                    (delta.length() - COVER_MARGIN_M).max(0.0),
                    true,
                    &SpatialQueryFilter::default(),
                    &|entity| terrain.contains(owners.get(entity).map_or(entity, |of| of.body)),
                )
                .is_some()
        })
    };
    let reached = spatial.shape_intersections(
        &Collider::sphere(pulse.radius_m),
        pulse.origin,
        Quat::IDENTITY,
        &SpatialQueryFilter::from_excluded_entities([pulse.caster]),
    );
    for target in reached {
        if !is_foe(target) {
            continue;
        }
        let Ok((collider, pose)) = bodies.get(target) else {
            continue;
        };
        let (position, _) =
            collider.project_point(pose.translation, pose.rotation, pulse.origin, true);
        if covered(position) {
            continue;
        }
        hits.write(PowerHit {
            hit: Hit {
                source: pulse.caster,
                target,
                damage: pulse.damage,
                contact: Some(Contact {
                    position,
                    normal: (pulse.origin - position).try_normalize().unwrap_or(Vec3::Y),
                }),
            },
            power: pulse.power,
        });
    }
}

fn spawn_burst(
    pulse: On<PulseReleased>,
    visuals: Option<Res<PowerVisuals>>,
    mut commands: Commands,
) {
    let mut burst = commands.spawn((
        SessionEntity,
        Name::new("Outward pulse"),
        PulseBurst {
            elapsed_s: 0.0,
            radius_m: pulse.radius_m,
        },
        PointLight {
            color: BURST_LIGHT_COLOR,
            intensity: BURST_LIGHT_LUMENS,
            range: pulse.radius_m * BURST_LIGHT_RANGE_FACTOR,
            ..default()
        },
        Transform::from_translation(pulse.origin),
        Visibility::default(),
    ));
    if let Some(scene) = visuals.as_ref().and_then(|scenes| scenes.get(pulse.power)) {
        burst.with_child((
            PulseBurstModel,
            WorldAssetRoot(scene.clone()),
            Transform::from_translation(Vec3::NEG_Y * PLAYER_GROUND_OFFSET)
                .with_scale(burst_scale(0.0, pulse.radius_m)),
        ));
    }
    let burst = burst.id();
    crate::world::own_in_area(&mut commands, burst, pulse.area);
}

fn advance_bursts(
    time: Res<Time>,
    mut bursts: Query<(Entity, &mut PulseBurst, &mut PointLight, Option<&Children>)>,
    mut models: Query<&mut Transform, With<PulseBurstModel>>,
    mut commands: Commands,
) {
    for (entity, mut burst, mut light, children) in &mut bursts {
        burst.elapsed_s += time.delta_secs();
        let progress = burst.elapsed_s / BURST_DURATION_S;
        if progress >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        light.intensity = BURST_LIGHT_LUMENS * (1.0 - progress);
        for &child in children.into_iter().flatten() {
            if let Ok(mut model) = models.get_mut(child) {
                model.scale = burst_scale(progress, burst.radius_m);
            }
        }
    }
}

/// Scale of the unit-radius burst scene at `progress` through its life:
/// it sweeps outward fast then eases onto exactly `radius_m`,
/// rising early and sinking back into the ground by the end.
fn burst_scale(progress: f32, radius_m: f32) -> Vec3 {
    let progress = progress.clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - progress).powi(3);
    let reach = radius_m * BURST_START_REACH.lerp(1.0, eased);
    let height = if progress < BURST_RISE_FRACTION {
        progress / BURST_RISE_FRACTION
    } else {
        1.0 - ((progress - BURST_RISE_FRACTION) / (1.0 - BURST_RISE_FRACTION)).powi(2)
    };
    Vec3::new(reach, radius_m * height, reach)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_sweeps_outward_to_its_true_reach_and_sinks_away() {
        const RADIUS_M: f32 = 3.0;
        let mut reach = 0.0;
        for progress in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let scale = burst_scale(progress, RADIUS_M);
            assert_eq!(scale.x, scale.z, "the burst stays round");
            assert!(scale.x > reach, "the burst only ever expands");
            reach = scale.x;
        }
        assert_eq!(reach, RADIUS_M, "the ring ends where the damage did");
        assert_eq!(burst_scale(1.0, RADIUS_M).y, 0.0);
        assert!(burst_scale(BURST_RISE_FRACTION, RADIUS_M).y > 0.0);
    }
}
