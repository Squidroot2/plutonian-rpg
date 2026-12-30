pub(crate) use crate::enemy::CorpseDrop;
use crate::{
    GameState,
    combat::{CombatSystems, Dead, Hit},
    content::{Areas, EnemyDefinition, enemy_melee},
    enemy::{
        self, ChamberBounds, ENCOUNTER_GROUND_PROBE_HEIGHT, ENCOUNTER_GROUND_PROBE_RANGE, Enemy,
        EnemyClip, EnemyModel, EnemyPose, RenewedEncounter,
    },
    loading::EnemyVisuals,
    player::Player,
    terrain::{ground_heading, walkable_height},
    world::AreaId,
    worm_nest::{VAULTED_CAVERN_CLEAR_MAX_LOCAL, VAULTED_CAVERN_CLEAR_MIN_LOCAL},
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// Gullet Moth model and runtime animation contract for #444:
/// - **Hover offset:** `1.15 m` above walkable floor so always-low hover and recovery stay within
///   melee reach for shortswords, staves, and polearms.
/// - **Torso collider:** horizontal torso capsule (`radius = 0.38 m`, `length = 0.45 m`) plus
///   symmetric inner wing-shoulder spheres (`(±0.42, -0.04, 0.0)`, `radius = 0.34 m`) inside the
///   hovering `~2.5 m` wingspan.
/// - **Attack phases (`MothAttack`, `1.5 s`):** wing-flare windup `0.0–0.60 s`, forward swoop-strike
///   contact peaking at `~0.75 s`, and steadier recovery hover `0.87–1.50 s`.
/// - **Death & grounding ownership:** runtime (#444) owns the ground-probed vertical drop from
///   hover height (`1.15 m`) down to the resting corpse origin (`0.36 m` above walkable floor).
///   `MothDeath` (`0.9 s`) plays the in-place collapse and upward wing-fold around the origin so
///   the body and wings settle cleanly on top of the floor without double-dropping or clipping,
///   while runtime death fades `Warm throat` toward `Mouth cavity` (matching `src/worm.rs`).
pub(crate) const MODEL: EnemyModel = EnemyModel {
    path: "models/gullet_moth.glb",
    clips: [
        EnemyClip::new("MothIdle", 1.6),
        EnemyClip::new("MothAttack", 1.5),
        EnemyClip::new("MothDeath", 0.9),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("MothFlight", 0.8)),
    extra_clips: &[],
};

pub const HOVER_OFFSET: f32 = 1.15;
pub const CORPSE_GROUND_OFFSET: f32 = 0.36;
const MIN_HOVER_OFFSET: f32 = 0.95;
const MAX_HOVER_OFFSET: f32 = 1.40;
const REAR_UP_OFFSET: f32 = 1.28;
const SWOOP_DIP_OFFSET: f32 = 1.01;
const RECOVERY_OFFSET: f32 = 1.08;
const CORPSE_DROP_DURATION_S: f32 = 0.45;
const TORSO_RADIUS_M: f32 = 0.38;
const TORSO_LENGTH_M: f32 = 0.45;
const SIGHT_ORIGIN_HEIGHT: f32 = 0.05;
const ATTACK_ORIGIN: Vec3 = Vec3::new(0.0, 0.05, 0.50);
const WINDUP_EMISSIVE_BOOST: f32 = 2.0;
const CHAMBER_SIGHT_RANGE_M: f32 = 16.0;
const TURN_SPEED: f32 = 7.0;
const PATROL_SPEED_FACTOR: f32 = 0.55;
const PATROL_WEAVE_RADIUS_M: f32 = 1.8;
const COMBAT_WEAVE_AMPLITUDE_M: f32 = 1.25;
const HOVER_BOB_AMPLITUDE_M: f32 = 0.08;
const RECOVERY_BOB_AMPLITUDE_M: f32 = 0.02;
const SWOOP_LUNGE_WINDOW_S: f32 = 0.15;
const SWOOP_LUNGE_SPEED_MPS: f32 = 4.6;
const SWOOP_MIN_DISTANCE_M: f32 = 1.15;
const ALTITUDE_RESPONSE: f32 = 6.0;
const FLOOR_PROBE_START_HEIGHT_M: f32 = 0.5;

const CHAMBER_MIN_LOCAL_XZ: Vec2 = Vec2::new(-8.0, -42.0);
const CHAMBER_MAX_LOCAL_XZ: Vec2 = Vec2::new(8.0, -26.0);

#[derive(Component)]
#[require(crate::worm::WarmThroat)]
pub struct GulletMoth;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FlightPhase {
    Patrol,
    Pursuing,
    Windup {
        remaining: f32,
        locked_heading: Quat,
    },
    Recovery(f32),
    Returning,
}

#[derive(Component)]
pub struct BoundedFlight {
    pub phase: FlightPhase,
    home: Transform,
    floor_y: f32,
    bite: enemy::Bite,
    speed: f32,
    sight_range: f32,
    chamber: ChamberBounds,
    flight_bounds: ChamberBounds,
    weave_time_s: f32,
    phase_offset: f32,
    destination: Option<Vec3>,
    target_y: f32,
    lunge_velocity: Option<Vec3>,
    moving: bool,
}

impl BoundedFlight {
    pub(crate) fn new(home: Transform, bite: enemy::Bite, speed: f32, areas: &Areas) -> Self {
        let floor_y = home.translation.y - HOVER_OFFSET;
        let phase_offset = home.translation.x * 0.7 + home.translation.z * 0.3;
        Self {
            phase: FlightPhase::Patrol,
            home,
            floor_y,
            bite,
            speed,
            sight_range: CHAMBER_SIGHT_RANGE_M,
            chamber: chamber_bounds(areas),
            flight_bounds: flight_bounds(areas),
            weave_time_s: 0.0,
            phase_offset,
            destination: None,
            target_y: floor_y + HOVER_OFFSET,
            lunge_velocity: None,
            moving: false,
        }
    }

    pub(crate) fn floor_y(&self) -> f32 {
        self.floor_y
    }

    /// A corpse fall from `start_y` to the ground at `floor_y`.
    ///
    /// Restoring a moth killed in the air reuses the fall that was
    /// interrupted when its Area went absent, so the body settles on the
    /// ground instead of staying captured mid-fall.
    pub(crate) fn corpse_drop(&self, floor_y: f32, start_y: f32) -> CorpseDrop {
        let target_y = floor_y + CORPSE_GROUND_OFFSET;
        let elapsed = if start_y <= target_y {
            CORPSE_DROP_DURATION_S
        } else {
            0.0
        };
        CorpseDrop {
            start_y,
            target_y,
            elapsed,
            duration: CORPSE_DROP_DURATION_S,
        }
    }

    pub(crate) fn windup_progress(&self) -> f32 {
        match self.phase {
            FlightPhase::Windup { remaining, .. } if self.bite.windup > 0.0 => {
                (1.0 - remaining / self.bite.windup).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }
}

pub(crate) struct GulletMothPlugin;

impl Plugin for GulletMothPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(crate::world::GroundArea, anchor_moths)
            .add_systems(OnEnter(GameState::GameOver), cancel_moths_on_player_death)
            .add_systems(
                Update,
                anchor_new_moths
                    .before(enemy::ground_new_encounters)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                (plan_moth_actions, move_moths)
                    .chain()
                    .after(enemy::snapshot_crowd)
                    .run_if(in_state(GameState::Playing))
                    .run_if(enemy::no_dialogue),
            )
            .add_systems(
                Update,
                (
                    pose_moths.before(enemy::animate),
                    start_moth_corpse_drop.before(enemy::advance_corpse_drop),
                )
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub(crate) fn chamber_bounds(areas: &Areas) -> ChamberBounds {
    ChamberBounds::from_local(
        areas,
        AreaId::WormNest,
        CHAMBER_MIN_LOCAL_XZ,
        CHAMBER_MAX_LOCAL_XZ,
    )
}

pub fn flight_bounds(areas: &Areas) -> ChamberBounds {
    ChamberBounds::from_local(
        areas,
        AreaId::WormNest,
        Vec2::new(
            VAULTED_CAVERN_CLEAR_MIN_LOCAL.x,
            VAULTED_CAVERN_CLEAR_MIN_LOCAL.z,
        ),
        Vec2::new(
            VAULTED_CAVERN_CLEAR_MAX_LOCAL.x,
            VAULTED_CAVERN_CLEAR_MAX_LOCAL.z,
        ),
    )
}

pub(crate) fn collider() -> Collider {
    Collider::compound(vec![
        (
            Vec3::ZERO,
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2),
            Collider::capsule(TORSO_RADIUS_M, TORSO_LENGTH_M),
        ),
        (
            Vec3::new(-0.42, -0.04, 0.0),
            Quat::IDENTITY,
            Collider::sphere(0.34),
        ),
        (
            Vec3::new(0.42, -0.04, 0.0),
            Quat::IDENTITY,
            Collider::sphere(0.34),
        ),
    ])
}

pub(crate) fn spawn(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: AreaId,
    class: enemy::EncounterClass,
    areas: &Areas,
) -> Entity {
    let config = enemy_melee(definition, HOVER_OFFSET);
    enemy::spawn_enemy(
        commands,
        GulletMoth,
        visuals.get(&MODEL),
        home,
        area,
        class,
        config.body,
        (
            BoundedFlight::new(home, config.bite, config.movement.speed, areas),
            crate::worm::WindupThroatFlare::new(WINDUP_EMISSIVE_BOOST),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            collider(),
        ),
    )
}

fn clamp_xz(point: Vec3, bounds: ChamberBounds) -> Vec3 {
    Vec3::new(
        point.x.clamp(bounds.min_xz.x, bounds.max_xz.x),
        point.y,
        point.z.clamp(bounds.min_xz.y, bounds.max_xz.y),
    )
}

fn hover_bob(time_s: f32, phase_offset: f32, amplitude: f32) -> f32 {
    (time_s * 2.4 + phase_offset).sin() * amplitude
}

fn patrol_target(
    home: Vec3,
    floor_y: f32,
    time_s: f32,
    phase_offset: f32,
    bounds: ChamberBounds,
) -> Vec3 {
    let angle = time_s * 1.15 + phase_offset;
    let offset_x = angle.sin() * PATROL_WEAVE_RADIUS_M;
    let offset_z = (angle * 1.7 + 0.6).cos() * (PATROL_WEAVE_RADIUS_M * 0.72);
    let y = floor_y + HOVER_OFFSET + hover_bob(time_s, phase_offset, HOVER_BOB_AMPLITUDE_M);
    clamp_xz(Vec3::new(home.x + offset_x, y, home.z + offset_z), bounds)
}

fn combat_weave_target(
    position: Vec3,
    target: Vec3,
    floor_y: f32,
    time_s: f32,
    phase_offset: f32,
    strike_range: f32,
    bounds: ChamberBounds,
) -> Vec3 {
    let delta_xz = (target - position).with_y(0.0);
    let distance = delta_xz.length();
    let forward = delta_xz.normalize_or_zero();
    let right = Vec3::new(-forward.z, 0.0, forward.x);
    let taper = ((distance - strike_range * 0.85) / 2.2).clamp(0.0, 1.0);
    let sway = (time_s * 3.1 + phase_offset).sin() * COMBAT_WEAVE_AMPLITUDE_M * taper;
    let y = floor_y + HOVER_OFFSET + hover_bob(time_s, phase_offset, HOVER_BOB_AMPLITUDE_M);
    clamp_xz(Vec3::new(target.x, y, target.z) + right * sway, bounds)
}

fn anchor_moths(
    scope: Res<crate::world::GroundingArea>,
    colliders: Query<(Entity, Option<&crate::world::AreaMember>), With<Collider>>,
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Player>, With<Enemy>, With<crate::nemi::Nemi>)>>,
    mut moths: Query<
        (
            &crate::world::AreaMember,
            &mut Transform,
            &mut BoundedFlight,
        ),
        With<GulletMoth>,
    >,
) {
    if moths.is_empty() {
        return;
    }
    let filter = SpatialQueryFilter::from_excluded_entities(
        actors
            .iter()
            .chain(scope.exclude_other_colliders(colliders.iter())),
    );
    for (owner, mut transform, mut flight) in &mut moths {
        if !scope.owns(owner) {
            continue;
        }
        anchor_moth(&spatial, &filter, &mut transform, &mut flight);
    }
}

fn anchor_new_moths(
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Player>, With<Enemy>, With<crate::nemi::Nemi>)>>,
    mut moths: Query<
        (&mut Transform, &mut BoundedFlight),
        (With<GulletMoth>, With<RenewedEncounter>),
    >,
) {
    if moths.is_empty() {
        return;
    }
    let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
    for (mut transform, mut flight) in &mut moths {
        anchor_moth(&spatial, &filter, &mut transform, &mut flight);
    }
}

fn anchor_moth(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    transform: &mut Transform,
    flight: &mut BoundedFlight,
) {
    let origin = transform.translation + Vec3::Y * ENCOUNTER_GROUND_PROBE_HEIGHT;
    if let Some(floor_y) =
        walkable_height(spatial, filter, origin, ENCOUNTER_GROUND_PROBE_RANGE, 0.0)
    {
        let hover_y = floor_y + HOVER_OFFSET;
        flight.floor_y = floor_y;
        flight.target_y = hover_y;
        transform.translation =
            clamp_xz(transform.translation.with_y(hover_y), flight.flight_bounds);
        flight.home.translation = transform.translation;
    }
}

fn plan_moth_actions(
    crowd: Res<enemy::PursuitCrowd>,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    player: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    mut moths: Query<
        (Entity, &mut BoundedFlight, &mut Transform),
        (With<GulletMoth>, Without<Player>, Without<Dead>),
    >,
    mut hits: MessageWriter<Hit>,
) {
    let delta = time.delta_secs();
    let player = player.single().ok();
    for (entity, mut flight, mut transform) in &mut moths {
        flight.weave_time_s += delta;
        flight.destination = None;
        flight.lunge_velocity = None;
        let position = transform.translation;
        let near_home =
            position.xz().distance(flight.home.translation.xz()) < enemy::HOME_ARRIVAL_RADIUS;

        let Some((player_entity, player_transform)) = player else {
            disengage_moth(&mut flight, near_home);
            continue;
        };
        let target = player_transform.translation;
        let in_chamber = flight.chamber.contains(target.xz());
        if !in_chamber {
            disengage_moth(&mut flight, near_home);
            continue;
        }

        let sight = SpatialQueryFilter::from_excluded_entities([entity, player_entity]);
        if step_active_attack(
            delta,
            entity,
            player_entity,
            target,
            &spatial,
            &sight,
            &mut flight,
            &mut transform,
            &mut hits,
        ) {
            continue;
        }

        let to_target = target - position;
        let sees_player = to_target.length_squared() < flight.sight_range * flight.sight_range
            && enemy::clear_path(
                &spatial,
                &crowd.sight,
                position + Vec3::Y * SIGHT_ORIGIN_HEIGHT,
                target,
            );
        if sees_player && (flight.phase != FlightPhase::Returning || near_home) {
            let enemy::BiteApproach::Advance { waypoint } = crowd.bite_approach(
                entity,
                position,
                target,
                flight.bite,
                Some(flight.chamber),
                |_| true,
            ) else {
                let locked_heading = ground_heading(to_target);
                transform.rotation = locked_heading;
                flight.phase = FlightPhase::Windup {
                    remaining: flight.bite.windup,
                    locked_heading,
                };
                flight.target_y = flight.floor_y + REAR_UP_OFFSET;
                continue;
            };
            flight.phase = FlightPhase::Pursuing;
            let dest = combat_weave_target(
                position,
                target,
                flight.floor_y,
                flight.weave_time_s,
                flight.phase_offset,
                flight.bite.range,
                flight.chamber,
            );
            flight.target_y = dest.y;
            flight.destination = Some(waypoint.unwrap_or(dest).with_y(dest.y));
        } else {
            disengage_moth(&mut flight, near_home);
        }
    }
}

fn disengage_moth(flight: &mut BoundedFlight, near_home: bool) {
    let was_returning = matches!(
        flight.phase,
        FlightPhase::Pursuing
            | FlightPhase::Windup { .. }
            | FlightPhase::Recovery(_)
            | FlightPhase::Returning
    );
    if was_returning && !near_home {
        flight.phase = FlightPhase::Returning;
        flight.target_y = flight.floor_y + HOVER_OFFSET;
        flight.destination = Some(flight.home.translation);
    } else {
        flight.phase = FlightPhase::Patrol;
        let dest = patrol_target(
            flight.home.translation,
            flight.floor_y,
            flight.weave_time_s,
            flight.phase_offset,
            flight.flight_bounds,
        );
        flight.target_y = dest.y;
        flight.destination = Some(dest);
    }
}

fn cancel_moths_on_player_death(
    mut moths: Query<
        (&Transform, &mut BoundedFlight, &mut EnemyPose),
        (With<GulletMoth>, Without<Dead>),
    >,
) {
    for (transform, mut flight, mut pose) in &mut moths {
        let near_home = transform
            .translation
            .xz()
            .distance(flight.home.translation.xz())
            < enemy::HOME_ARRIVAL_RADIUS;
        disengage_moth(&mut flight, near_home);
        pose.set_if_neq(EnemyPose::Idle);
    }
}

fn step_active_attack(
    delta: f32,
    entity: Entity,
    player_entity: Entity,
    target: Vec3,
    spatial: &SpatialQuery,
    sight: &SpatialQueryFilter,
    flight: &mut BoundedFlight,
    transform: &mut Transform,
    hits: &mut MessageWriter<Hit>,
) -> bool {
    match flight.phase {
        FlightPhase::Windup {
            remaining,
            locked_heading,
        } => {
            transform.rotation = locked_heading;
            match enemy::step_windup(remaining, delta, flight.bite.recovery) {
                enemy::AttackStep::Impact { recovery } => {
                    if enemy::bite_contact(
                        spatial,
                        sight,
                        transform,
                        target,
                        flight.bite.range,
                        ATTACK_ORIGIN,
                    ) {
                        hits.write(Hit {
                            source: entity,
                            target: player_entity,
                            damage: flight.bite.damage,
                            contact: None,
                        });
                    }
                    flight.phase = FlightPhase::Recovery(recovery);
                    flight.target_y = flight.floor_y + RECOVERY_OFFSET;
                }
                enemy::AttackStep::Windup(next) => {
                    if remaining <= SWOOP_LUNGE_WINDOW_S {
                        let horizontal = (target - transform.translation).with_y(0.0);
                        if horizontal.length_squared() > SWOOP_MIN_DISTANCE_M * SWOOP_MIN_DISTANCE_M
                        {
                            let forward =
                                (locked_heading * Vec3::Z).with_y(0.0).normalize_or_zero();
                            flight.lunge_velocity = Some(forward * SWOOP_LUNGE_SPEED_MPS);
                        }
                        flight.target_y = flight.floor_y + SWOOP_DIP_OFFSET;
                    } else {
                        flight.target_y = flight.floor_y + REAR_UP_OFFSET;
                    }
                    flight.phase = FlightPhase::Windup {
                        remaining: next,
                        locked_heading,
                    };
                }
                _ => {}
            }
            true
        }
        FlightPhase::Recovery(remaining) => {
            flight.target_y = flight.floor_y
                + RECOVERY_OFFSET
                + hover_bob(
                    flight.weave_time_s,
                    flight.phase_offset,
                    RECOVERY_BOB_AMPLITUDE_M,
                );
            flight.phase = match enemy::step_recovery(remaining, delta) {
                enemy::AttackStep::Finished => FlightPhase::Pursuing,
                enemy::AttackStep::Recovery(next) => FlightPhase::Recovery(next),
                _ => FlightPhase::Pursuing,
            };
            true
        }
        _ => false,
    }
}

fn move_moths(
    time: Res<Time<Fixed>>,
    mover: MoveAndSlide,
    mut moths: Query<
        (Entity, &mut Transform, &Collider, &mut BoundedFlight),
        (With<GulletMoth>, Without<Dead>),
    >,
) {
    let delta = time.delta_secs();
    for (entity, mut transform, collider, mut flight) in &mut moths {
        flight.moving = false;
        let position = transform.translation;
        let horizontal_velocity = if let Some(lunge) = flight.lunge_velocity {
            lunge.with_y(0.0)
        } else if let Some(destination) = flight.destination {
            let toward = (destination - position).with_y(0.0);
            if toward.length_squared() >= enemy::DESTINATION_EPSILON_SQUARED {
                transform.rotation = transform
                    .rotation
                    .slerp(ground_heading(toward), (TURN_SPEED * delta).min(1.0));
                let max_speed = if flight.phase == FlightPhase::Patrol {
                    flight.speed * PATROL_SPEED_FACTOR
                } else {
                    flight.speed
                };
                toward.clamp_length_max(max_speed * delta) / delta
            } else {
                Vec3::ZERO
            }
        } else {
            Vec3::ZERO
        };

        let moved_pos = if horizontal_velocity.length_squared() > 0.0 {
            let filter = SpatialQueryFilter::from_excluded_entities([entity]);
            let output = mover.move_and_slide(
                collider,
                position,
                transform.rotation,
                horizontal_velocity,
                time.delta(),
                &MoveAndSlideConfig::default(),
                &filter,
                |_| MoveAndSlideHitResponse::Accept,
            );
            flight.moving = output.position.xz().distance_squared(position.xz())
                > enemy::ANIMATION_MOVEMENT_EPSILON_SQUARED;
            let bounds = if flight.phase == FlightPhase::Patrol {
                flight.flight_bounds
            } else {
                flight.chamber
            };
            clamp_xz(output.position, bounds)
        } else {
            position
        };

        let next_y =
            position.y + (flight.target_y - position.y) * (ALTITUDE_RESPONSE * delta).min(1.0);
        let clamped_y = next_y.clamp(
            flight.floor_y + MIN_HOVER_OFFSET,
            flight.floor_y + MAX_HOVER_OFFSET,
        );
        transform.translation = moved_pos.with_y(clamped_y);
    }
}

fn pose_moths(
    mut moths: Query<(&BoundedFlight, &mut EnemyPose), (With<GulletMoth>, Without<Dead>)>,
) {
    for (flight, mut pose) in &mut moths {
        pose.set_if_neq(match flight.phase {
            FlightPhase::Windup { .. } | FlightPhase::Recovery(_) => EnemyPose::Attacking,
            _ if flight.moving => EnemyPose::Moving,
            _ => EnemyPose::Idle,
        });
    }
}

fn start_moth_corpse_drop(
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Player>, With<Enemy>, With<crate::nemi::Nemi>)>>,
    moths: Query<
        (Entity, &Transform, &BoundedFlight),
        (
            With<GulletMoth>,
            Added<Dead>,
            Without<crate::combat::RestoredCorpse>,
        ),
    >,
    mut commands: Commands,
) {
    let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
    for (entity, transform, flight) in &moths {
        let floor_y = walkable_height(
            &spatial,
            &filter,
            transform.translation + Vec3::Y * FLOOR_PROBE_START_HEIGHT_M,
            ENCOUNTER_GROUND_PROBE_RANGE,
            0.0,
        )
        .unwrap_or(flight.floor_y);
        let drop = flight.corpse_drop(floor_y, transform.translation.y);
        commands.entity(entity).insert(drop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patrol_and_combat_weave_stay_inside_flight_bounds_and_low_melee_altitude() {
        let areas = crate::content::test_areas();
        let bounds = flight_bounds(&areas);
        let origin = crate::content::world_point(&areas, AreaId::WormNest, Vec3::ZERO);
        let floor_y = origin.y;
        let home = origin + Vec3::new(-5.8, HOVER_OFFSET, -28.0);
        for step in 0..40 {
            let t = f32::from(u16::try_from(step).expect("step fits u16")) * 0.2;
            let patrol = patrol_target(home, floor_y, t, 0.5, bounds);
            assert!(
                bounds.contains(patrol.xz()),
                "patrol {patrol} escaped bounds"
            );
            assert!(
                (floor_y + MIN_HOVER_OFFSET..=floor_y + MAX_HOVER_OFFSET).contains(&patrol.y),
                "patrol y={} left low hover band",
                patrol.y
            );

            let target = origin + Vec3::new(6.2, 0.905, -40.2);
            let combat = combat_weave_target(home, target, floor_y, t, 0.5, 2.0, bounds);
            assert!(
                bounds.contains(combat.xz()),
                "combat {combat} escaped bounds"
            );
            assert!(
                (floor_y + MIN_HOVER_OFFSET..=floor_y + MAX_HOVER_OFFSET).contains(&combat.y),
                "combat y={} left low hover band",
                combat.y
            );
        }
    }

    #[test]
    fn corpse_drop_settles_smoothly_to_floor_height_and_detaches() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_systems(Update, enemy::advance_corpse_drop);
        let floor_y = -12.0;
        let moth = app
            .world_mut()
            .spawn((
                Transform::from_xyz(-98.0, floor_y + HOVER_OFFSET, -102.0),
                CorpseDrop {
                    start_y: floor_y + HOVER_OFFSET,
                    target_y: floor_y + CORPSE_GROUND_OFFSET,
                    elapsed: 0.0,
                    duration: CORPSE_DROP_DURATION_S,
                },
            ))
            .id();
        app.update();
        app.world_mut()
            .resource_mut::<Time<()>>()
            .advance_by(std::time::Duration::from_secs_f32(0.25));
        app.update();
        let mid_y = app
            .world()
            .get::<Transform>(moth)
            .expect("mid-drop transform")
            .translation
            .y;
        assert!(mid_y < floor_y + HOVER_OFFSET && mid_y > floor_y + CORPSE_GROUND_OFFSET);
        app.world_mut()
            .resource_mut::<Time<()>>()
            .advance_by(std::time::Duration::from_secs_f32(0.30));
        app.update();
        let final_y = app
            .world()
            .get::<Transform>(moth)
            .expect("settled transform")
            .translation
            .y;
        assert!((final_y - (floor_y + CORPSE_GROUND_OFFSET)).abs() < 0.001);
        assert!(app.world().get::<CorpseDrop>(moth).is_none());
    }

    #[test]
    fn shifted_worm_nest_bounds_translate_chamber_flight_and_restore_home() {
        let delta = Vec3::new(120.0, 35.0, -75.0);
        let authored = crate::content::test_areas();
        let mut shifted = authored.clone();
        crate::content::shift_area_origin(&mut shifted, AreaId::WormNest, delta);

        let shifted_origin = crate::content::world_point(&shifted, AreaId::WormNest, Vec3::ZERO);
        let translated_home = crate::content::world_point(
            &shifted,
            AreaId::WormNest,
            Vec3::new(-5.8, HOVER_OFFSET, -28.0),
        );
        let authored_home = translated_home - delta;

        let chamber = chamber_bounds(&shifted);
        let bounds = flight_bounds(&shifted);
        assert!(
            chamber.contains(translated_home.xz()),
            "shifted chamber must contain translated home {translated_home}"
        );
        assert!(
            !chamber.contains(authored_home.xz()),
            "shifted chamber must reject authored home {authored_home}"
        );
        let translated_center = crate::content::world_point(
            &shifted,
            AreaId::WormNest,
            crate::worm_nest::VAULTED_CAVERN_CENTER_LOCAL,
        );
        assert!(bounds.contains(translated_center.xz()));
        assert!(!bounds.contains((translated_center - delta).xz()));

        let definition = crate::content::test_enemies()
            .get(crate::content::EnemyArchetype::GulletMoth.id())
            .expect("shipped gullet moth definition");
        let config = enemy_melee(definition, HOVER_OFFSET);
        let flight = BoundedFlight::new(
            Transform::from_translation(translated_home),
            config.bite,
            config.movement.speed,
            &shifted,
        );
        assert_eq!(flight.chamber, chamber);
        assert_eq!(flight.flight_bounds, bounds);
        assert!(
            (flight.floor_y() - shifted_origin.y).abs() < 0.001,
            "restored floor_y {} must follow the shifted origin {}",
            flight.floor_y(),
            shifted_origin.y
        );

        for step in 0..40 {
            let t = f32::from(u16::try_from(step).expect("step fits u16")) * 0.2;
            let patrol = patrol_target(translated_home, shifted_origin.y, t, 0.5, bounds);
            assert!(bounds.contains(patrol.xz()), "patrol {patrol} escaped");
            let target = crate::content::world_point(
                &shifted,
                AreaId::WormNest,
                Vec3::new(6.2, 0.905, -40.2),
            );
            let combat = combat_weave_target(
                translated_home,
                target,
                shifted_origin.y,
                t,
                0.5,
                2.0,
                bounds,
            );
            assert!(bounds.contains(combat.xz()), "combat {combat} escaped");
        }
    }

    #[test]
    fn move_moths_clamps_into_shifted_flight_bounds() {
        let delta = Vec3::new(120.0, 35.0, -75.0);
        let authored = crate::content::test_areas();
        let authored_origin = crate::content::world_point(&authored, AreaId::WormNest, Vec3::ZERO);
        let authored_home = authored_origin + Vec3::new(-5.8, HOVER_OFFSET, -28.0);
        let mut shifted = authored.clone();
        crate::content::shift_area_origin(&mut shifted, AreaId::WormNest, delta);

        let definition = crate::content::test_enemies()
            .get(crate::content::EnemyArchetype::GulletMoth.id())
            .expect("shipped gullet moth definition");
        let config = enemy_melee(definition, HOVER_OFFSET);
        let mut flight = BoundedFlight::new(
            Transform::from_translation(authored_home),
            config.bite,
            config.movement.speed,
            &shifted,
        );
        flight.phase = FlightPhase::Patrol;
        flight.destination = Some(authored_home + Vec3::new(-20.0, 0.0, -20.0));

        let mut app = crate::enemy::tests::test_app_builder();
        app.add_systems(FixedUpdate, move_moths);
        crate::test_app::finish_app(&mut app, 0);
        let moth = app
            .world_mut()
            .spawn((
                GulletMoth,
                Transform::from_translation(authored_home),
                collider(),
                flight,
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let position = app
            .world()
            .get::<Transform>(moth)
            .expect("moth transform")
            .translation;
        assert!(
            flight_bounds(&shifted).contains(position.xz()),
            "moth at {position} must be clamped into the shifted flight bounds"
        );
        assert!(
            !flight_bounds(&authored).contains(position.xz()),
            "moth at {position} must not remain in the authored flight bounds"
        );
    }
}
