//! Player petting state, approach alignment, and cancellation rules for parked caravan Velliks.

use super::{
    Dodge, PET_VELLIK, Player,
    movement::{
        PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET, PLUTONIAN_COLLIDER_RADIUS_M, WALK_SPEED,
    },
};
use crate::{
    blocking::BlockStance,
    combat::Dead,
    consumables::DrinkCycle,
    crossing::{Caravan, TameVellik, VELLIK_COLLIDER_SIZE},
    dialogue::Dialogue,
    interaction::{INTERACT_HEIGHT, unobstructed},
    player_menu::PlayerMenu,
    powers::CastCycle,
    ranged::{Aiming, RangedCycle},
    terrain::{ground_heading, walkable_height},
    weapon::{WeaponAttack, WeaponStance},
    world::{Area, AreaInstance, AreaMember},
};
use avian3d::prelude::*;
use bevy::prelude::*;

/// Horizontal snap tolerance (m) between the walking player and the authored stance.
pub(crate) const PET_ALIGN_TOLERANCE_M: f32 = 0.06;
/// Upper bound (s) for walking from the interaction approach to the authored stance.
pub(crate) const PET_APPROACH_TIMEOUT_S: f32 = 2.0;
/// Walk speed (m/s) while aligning into the petting stance.
pub(crate) const PET_APPROACH_SPEED_MPS: f32 = WALK_SPEED;
/// Extra front margin (m) before turning inward around the parked Vellik collider corner.
const PET_CORNER_CLEARANCE_M: f32 = 0.15;
/// Maximum allowed vertical ground step (m) between the player and the authored stance.
const MAX_STANCE_STEP_M: f32 = 0.5;
/// Slight shrink (m) so a stance clearance probe does not graze adjacent flush surfaces.
const STANCE_CLEARANCE_SHRINK_M: f32 = 0.01;
/// Vertical inset (m) so the stance clearance capsule stays clear of gently sloped ground.
const STANCE_CLEARANCE_LIFT_M: f32 = 0.08;
const STANCE_GROUND_PROBE_UP_M: f32 = 1.0;
const STANCE_GROUND_PROBE_RANGE_M: f32 = 2.5;

/// Player-owned petting action timeline.
///
/// Both `player::animation::animate` and `crossing::caravan::animate` read
/// [`Self::Active`] directly so the player stroke and the selected Vellik's
/// crown lean stay synchronized on one clock with no delayed reaction.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Petting {
    #[default]
    Idle,
    Approaching {
        target: Entity,
        stance: Vec3,
        approach_corner: Option<Vec3>,
        facing: Quat,
        restore_stance: WeaponStance,
        elapsed: f32,
    },
    Active {
        target: Entity,
        stance: Vec3,
        facing: Quat,
        restore_stance: WeaponStance,
        elapsed: f32,
    },
}

impl Petting {
    pub(crate) fn is_active(&self) -> bool {
        !matches!(self, Self::Idle)
    }

    pub(crate) fn active_elapsed(&self) -> Option<f32> {
        match *self {
            Self::Active { elapsed, .. } => Some(elapsed),
            Self::Idle | Self::Approaching { .. } => None,
        }
    }

    pub(crate) fn active_target_elapsed(&self) -> Option<(Entity, f32)> {
        match *self {
            Self::Active {
                target, elapsed, ..
            } => Some((target, elapsed)),
            Self::Idle | Self::Approaching { .. } => None,
        }
    }

    /// Start petting at `stance`, entering [`Self::Active`] immediately when
    /// already aligned or walking there first via [`Self::Approaching`].
    pub(crate) fn begin(
        target: Entity,
        stance: Vec3,
        approach_corner: Option<Vec3>,
        facing: Quat,
        restore_stance: WeaponStance,
        player_pos: Vec3,
    ) -> Self {
        if player_pos.xz().distance(stance.xz()) <= PET_ALIGN_TOLERANCE_M {
            Self::Active {
                target,
                stance,
                facing,
                restore_stance,
                elapsed: 0.0,
            }
        } else {
            Self::Approaching {
                target,
                stance,
                approach_corner,
                facing,
                restore_stance,
                elapsed: 0.0,
            }
        }
    }

    /// Cancel an active or approaching pet and restore the player's prior weapon stance.
    pub(crate) fn cancel(&mut self, weapon_stance: &mut WeaponStance) {
        let restore = match *self {
            Self::Idle => return,
            Self::Approaching { restore_stance, .. } | Self::Active { restore_stance, .. } => {
                restore_stance
            }
        };
        *self = Self::Idle;
        if *weapon_stance != restore {
            *weapon_stance = restore;
        }
    }
}

/// Whether the caravan is fully parked on the active, ready Surface.
pub(crate) fn caravan_parked_and_ready(
    caravans: &Query<(&Caravan, Option<&AreaMember>)>,
    instances: &Query<&AreaInstance>,
) -> bool {
    caravans.single().is_ok_and(|(caravan, owner)| {
        caravan.is_parked()
            && owner.map_or_else(
                // Isolated systems can run without a world instance.
                || instances.is_empty(),
                |owner| {
                    instances
                        .get(owner.0)
                        .is_ok_and(|instance| instance.area == Area::Surface && instance.ready())
                },
            )
    })
}

/// Horizontal orientation derived from a Vellik's world transform.
fn vellik_yaw(vellik_world: &GlobalTransform) -> Quat {
    let (_, rotation, _) = vellik_world.to_scale_rotation_translation();
    let forward = (rotation * Vec3::Z).with_y(0.0);
    ground_heading(forward)
}

/// Whether `player_pos` stands in the reachable front approach of the Vellik's head.
pub(crate) fn pet_approach_allowed(vellik_world: &GlobalTransform, player_pos: Vec3) -> bool {
    let yaw = vellik_yaw(vellik_world);
    let local = yaw.inverse() * (player_pos - vellik_world.translation());
    local.z > VELLIK_COLLIDER_SIZE.z * 0.5 && local.y < VELLIK_COLLIDER_SIZE.y
}

/// Compute the authored stance pose and optional corner waypoint that keeps
/// flank approaches clear of the parked Vellik's solid collider.
pub(crate) fn pet_stance_and_corner(
    vellik_world: &GlobalTransform,
    player_pos: Vec3,
) -> (Vec3, Quat, Option<Vec3>) {
    let yaw = vellik_yaw(vellik_world);
    let origin = vellik_world.translation();
    let stance_local = PET_VELLIK.stance_offset_m;
    let stance = origin + yaw * stance_local;
    let facing = ground_heading(yaw * PET_VELLIK.facing_in_vellik);
    let local_player = yaw.inverse() * (player_pos - origin);
    let half_x = VELLIK_COLLIDER_SIZE.x * 0.5 + PLUTONIAN_COLLIDER_RADIUS_M;
    let corner = (local_player.z < stance_local.z - PET_CORNER_CLEARANCE_M
        && local_player.x.abs() > half_x)
        .then(|| origin + yaw * Vec3::new(local_player.x, 0.0, stance_local.z));
    (stance, facing, corner)
}

/// Validate walkable ground, capsule clearance at the authored stance, and
/// an unobstructed path from `player_pos` before starting a pet.
pub(crate) fn resolve_pet_stance(
    spatial: &SpatialQuery,
    player_entity: Entity,
    vellik_entity: Entity,
    vellik_world: &GlobalTransform,
    player_pos: Vec3,
) -> Option<(Vec3, Quat, Option<Vec3>)> {
    if !pet_approach_allowed(vellik_world, player_pos) {
        return None;
    }
    let (raw_stance, facing, corner) = pet_stance_and_corner(vellik_world, player_pos);
    let path_filter = SpatialQueryFilter::from_excluded_entities([player_entity, vellik_entity]);
    let probe_origin = Vec3::new(
        raw_stance.x,
        player_pos.y + STANCE_GROUND_PROBE_UP_M,
        raw_stance.z,
    );
    let ground_y = walkable_height(
        spatial,
        &path_filter,
        probe_origin,
        STANCE_GROUND_PROBE_RANGE_M,
        0.0,
    )?;
    let stance = Vec3::new(raw_stance.x, ground_y + PLAYER_GROUND_OFFSET, raw_stance.z);
    if (stance.y - player_pos.y).abs() > MAX_STANCE_STEP_M {
        return None;
    }
    let clearance = Collider::capsule(
        PLUTONIAN_COLLIDER_RADIUS_M - STANCE_CLEARANCE_SHRINK_M,
        (PLAYER_COLLIDER_LENGTH - STANCE_CLEARANCE_LIFT_M * 2.0).max(0.1),
    );
    let stance_filter = SpatialQueryFilter::from_excluded_entities([player_entity]);
    if !spatial
        .shape_intersections(
            &clearance,
            stance + Vec3::Y * STANCE_CLEARANCE_LIFT_M,
            Quat::IDENTITY,
            &stance_filter,
        )
        .is_empty()
    {
        return None;
    }
    let waist_y = player_pos.y + INTERACT_HEIGHT;
    let origin = player_pos.with_y(waist_y);
    let stance_waist = stance.with_y(waist_y);
    let path_clear = match corner {
        Some(corner) => {
            let corner_waist = corner.with_y(waist_y);
            let leg1 = corner_waist - origin;
            let leg2 = stance_waist - corner_waist;
            (leg1.length() <= PET_ALIGN_TOLERANCE_M
                || unobstructed(
                    spatial,
                    origin,
                    leg1,
                    leg1.length(),
                    player_entity,
                    vellik_entity,
                ))
                && (leg2.length() <= PET_ALIGN_TOLERANCE_M
                    || unobstructed(
                        spatial,
                        corner_waist,
                        leg2,
                        leg2.length(),
                        player_entity,
                        vellik_entity,
                    ))
        }
        None => {
            let delta = stance_waist - origin;
            delta.length() <= PET_ALIGN_TOLERANCE_M
                || unobstructed(
                    spatial,
                    origin,
                    delta,
                    delta.length(),
                    player_entity,
                    vellik_entity,
                )
        }
    };
    path_clear.then_some((stance, facing, corner))
}

/// Cancel petting on invalid state or user movement, or return the locked/approach
/// horizontal velocity when petting owns player locomotion this tick.
///
/// Takes `Option<Mut<'_, Petting>>` and `Mut<'_, WeaponStance>` directly and reads
/// `Petting::is_active` through a shared reference first so idle ticks never trigger
/// `DerefMut` or bump change ticks (preserving `sync_worn`'s early-out).
pub(super) fn drive_movement(
    petting: Option<Mut<'_, Petting>>,
    transform: &mut Transform,
    player: &mut Player,
    weapon_stance: &mut Mut<'_, WeaponStance>,
    can_pet: bool,
    user_moves: bool,
    delta: f32,
) -> Option<Vec3> {
    if !petting.as_deref().is_some_and(Petting::is_active) {
        return None;
    }
    let mut pet = petting?;
    if !can_pet || user_moves {
        pet.cancel(weapon_stance);
        return None;
    }
    match *pet {
        Petting::Approaching { .. } => {
            step_approach(&mut pet, transform, player, weapon_stance, delta)
        }
        Petting::Active { stance, facing, .. } => {
            transform.translation.x = stance.x;
            transform.translation.z = stance.z;
            transform.rotation = facing;
            player.movement_direction = Vec2::ZERO;
            player.pace = super::Pace::Walk;
            Some(Vec3::ZERO)
        }
        Petting::Idle => None,
    }
}

/// Compute the steering velocity for [`Petting::Approaching`] and transition
/// into [`Petting::Active`] once aligned at the authored stance.
pub(super) fn step_approach(
    petting: &mut Petting,
    transform: &mut Transform,
    player: &mut Player,
    weapon_stance: &mut WeaponStance,
    delta: f32,
) -> Option<Vec3> {
    let Petting::Approaching {
        target,
        stance,
        approach_corner,
        facing,
        restore_stance,
        elapsed,
    } = *petting
    else {
        return None;
    };
    let to_stance = (stance - transform.translation).with_y(0.0);
    let stance_dist = to_stance.length();
    if stance_dist <= PET_ALIGN_TOLERANCE_M {
        transform.translation.x = stance.x;
        transform.translation.z = stance.z;
        transform.rotation = facing;
        player.movement_direction = Vec2::ZERO;
        player.pace = super::Pace::Walk;
        *petting = Petting::Active {
            target,
            stance,
            facing,
            restore_stance,
            elapsed: 0.0,
        };
        return Some(Vec3::ZERO);
    }
    let next_elapsed = elapsed + delta;
    if next_elapsed >= PET_APPROACH_TIMEOUT_S {
        petting.cancel(weapon_stance);
        return None;
    }
    let mut next_corner = approach_corner;
    let waypoint = match approach_corner {
        Some(corner)
            if transform.translation.xz().distance(corner.xz()) > PET_ALIGN_TOLERANCE_M =>
        {
            corner
        }
        Some(_) => {
            next_corner = None;
            stance
        }
        None => stance,
    };
    let to_waypoint = (waypoint - transform.translation).with_y(0.0);
    let dist = to_waypoint.length();
    let dir = to_waypoint.normalize_or_zero();
    let speed = PET_APPROACH_SPEED_MPS.min(dist / delta.max(f32::EPSILON));
    player.pace = super::Pace::Walk;
    player.movement_direction = Vec2::Y;
    if dir.length_squared() > 0.0 {
        transform.rotation = ground_heading(dir);
    }
    *petting = Petting::Approaching {
        target,
        stance,
        approach_corner: next_corner,
        facing,
        restore_stance,
        elapsed: next_elapsed,
    };
    Some(dir * speed)
}

/// Advance active petting playback and cancel safely on invalid state or target loss.
pub(crate) fn advance_petting(
    time: Res<Time>,
    dialogue: Res<Dialogue>,
    menu: Option<Res<PlayerMenu>>,
    tame: Query<(), With<TameVellik>>,
    caravans: Query<(&Caravan, Option<&AreaMember>)>,
    instances: Query<&AreaInstance>,
    mut players: Query<
        (
            &Player,
            &Dodge,
            &WeaponAttack,
            Option<&BlockStance>,
            Option<&CastCycle>,
            Option<&DrinkCycle>,
            Has<Aiming>,
            Option<&RangedCycle>,
            Has<Dead>,
            &mut Transform,
            &mut WeaponStance,
            &mut Petting,
        ),
        With<Player>,
    >,
) {
    let menu_open = menu.is_some_and(|menu| menu.is_open());
    let parked = caravan_parked_and_ready(&caravans, &instances);
    for (
        player,
        dodge,
        attack,
        block,
        cast,
        drink,
        aiming,
        ranged,
        dead,
        mut transform,
        mut weapon_stance,
        mut petting,
    ) in &mut players
    {
        if !petting.is_active() {
            continue;
        }
        let target_valid = match *petting {
            Petting::Approaching { target, .. } | Petting::Active { target, .. } => {
                parked && player.area == Area::Surface && tame.contains(target)
            }
            Petting::Idle => false,
        };
        let interrupted = dead
            || dialogue.is_open()
            || menu_open
            || !player.grounded
            || !target_valid
            || dodge.active()
            || attack.active()
            || block.is_some_and(|block| block.prevents_action())
            || cast.is_some_and(CastCycle::is_casting)
            || drink.is_some_and(DrinkCycle::is_drinking)
            || aiming
            || ranged.is_some_and(|ranged| ranged.active());
        if interrupted {
            petting.cancel(&mut weapon_stance);
            continue;
        }
        if let Petting::Active {
            target,
            stance,
            facing,
            restore_stance,
            elapsed,
        } = *petting
        {
            let next = elapsed + time.delta_secs();
            if next >= PET_VELLIK.recovery_end_s {
                petting.cancel(&mut weapon_stance);
            } else {
                if transform.rotation != facing {
                    transform.rotation = facing;
                }
                *petting = Petting::Active {
                    target,
                    stance,
                    facing,
                    restore_stance,
                    elapsed: next,
                };
            }
        }
    }
}

/// Clear any in-progress pet and restore the player's prior weapon stance when leaving play.
pub(crate) fn clear_petting(mut players: Query<(&mut Petting, &mut WeaponStance), With<Player>>) {
    for (mut petting, mut stance) in &mut players {
        petting.cancel(&mut stance);
    }
}
