use super::{Player, PlayerRead};
use crate::{
    attributes::{AttributeRanks, CarryLimits, MovementCosts},
    camera::Orbit,
    content::Items,
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    equipment::{Equipment, EquipmentSlot},
    inventory::Inventory,
    loading::GameAssets,
    pool::Pool,
    ui::menu_ui::PlayerMenu,
    weapon::{WeaponAttack, WeaponStance},
    world::WorldLayout,
};
use avian3d::prelude::*;
use bevy::prelude::*;
use std::time::Duration;

impl Player {
    fn launch(&mut self, speed: f32) {
        self.velocity.y = speed;
        self.jumping = true;
        self.grounded = false;
    }

    /// Update locomotion state and return the intended horizontal velocity and gravity.
    /// Aiming and blocking each hold their own dedicated speed: sprinting is
    /// unavailable and the run toggle never engages while either stance is active.
    /// Casting and drinking likewise hold the player to a walk.
    /// Sprint is a ground-only gait: choosing it requires the pre-launch grounded
    /// state, so holding Shift in the air never selects sprint, never changes
    /// horizontal velocity by itself, and never spends stamina.
    /// Air travel is ballistic: it carries the velocity left at takeoff and only
    /// steers it with a bounded acceleration, capped by the greater of the
    /// takeoff speed and the current non-sprint ground speed.
    fn travel_velocity(
        &mut self,
        dodge: &Dodge,
        stamina: &mut Stamina,
        input: &MovementInput,
        can_move: bool,
        agile: bool,
        aiming: bool,
        blocking: bool,
        cycling: bool,
        drawn_and_armed: bool,
        yaw: f32,
        delta: f32,
        pre_launch_grounded: bool,
    ) -> (Vec3, f32) {
        if let Some(hop) = &dodge.hop {
            self.pace = Pace::Walk;
            self.movement_direction = Vec2::ZERO;
            return (hop.heading * DODGE_SPEED, DODGE_GRAVITY);
        }

        let direction = if can_move {
            input.direction
        } else {
            Vec2::ZERO
        };
        let slowed = aiming || blocking || cycling;
        let can_sprint_direction = if drawn_and_armed {
            direction.y > 0.0 && direction.x == 0.0
        } else {
            direction != Vec2::ZERO
        };
        self.movement_direction = direction;
        self.pace = if agile && self.run_enabled && direction != Vec2::ZERO && !slowed {
            Pace::Run
        } else {
            Pace::Walk
        };
        if !pre_launch_grounded {
            return self.airborne_velocity(direction, yaw, delta, blocking, aiming, can_move);
        }
        if agile && input.sprint && !slowed && can_sprint_direction && !self.sprint_exhausted {
            if !stamina.is_empty() {
                self.pace = Pace::Sprint;
                stamina.drain_sprint(delta);
            }
            self.sprint_exhausted = stamina.is_empty();
        }
        let speed = if blocking {
            crate::blocking::BLOCK_SPEED_MPS
        } else if aiming {
            crate::ranged::AIM_SPEED_MPS
        } else {
            self.pace.speed()
        };
        (camera_heading(direction, yaw) * speed, GRAVITY)
    }

    /// Steer the carried takeoff velocity without ever selecting sprint.
    /// No input keeps the carried velocity; directional input accelerates it
    /// toward the current non-sprint gait speed, never beyond the greater of
    /// the takeoff speed and that gait speed.
    fn airborne_velocity(
        &mut self,
        direction: Vec2,
        yaw: f32,
        delta: f32,
        blocking: bool,
        aiming: bool,
        can_move: bool,
    ) -> (Vec3, f32) {
        let non_sprint_speed = if blocking {
            crate::blocking::BLOCK_SPEED_MPS
        } else if aiming {
            crate::ranged::AIM_SPEED_MPS
        } else {
            self.pace.speed()
        };
        let current = Vec3::new(self.velocity.x, 0.0, self.velocity.z);
        if !can_move || direction == Vec2::ZERO {
            return (current, GRAVITY);
        }
        let cap = current.length().max(non_sprint_speed);
        let stepped = current + camera_heading(direction, yaw) * AIR_CONTROL_ACCEL_MPS2 * delta;
        if stepped.length() > cap {
            (stepped.normalize_or_zero() * cap, GRAVITY)
        } else {
            (stepped, GRAVITY)
        }
    }
}

pub(crate) const PLAYER_COLLIDER_RADIUS: f32 = 0.32;
pub(crate) const PLAYER_COLLIDER_LENGTH: f32 = 1.15;
pub(crate) const PLAYER_GROUND_OFFSET: f32 = 0.905;
pub(super) const PLAYER_HIT_PROTECTION_SECONDS: f32 = 0.75;
pub(crate) const DODGE_KEY: KeyCode = KeyCode::ControlLeft;
const DODGE_LAUNCH_SPEED: f32 = 1.7;
const DODGE_GRAVITY: f32 = 10.0;
const DODGE_SPEED: f32 = 6.0;
const DODGE_DURATION: f32 = 0.32;
const DODGE_COOLDOWN: f32 = 0.55;
pub(super) const WALK_SPEED: f32 = 2.5;
const WALK_FOOTSTEP_SECONDS: f32 = 0.5;
const RUN_FOOTSTEP_SECONDS: f32 = 0.4;
const SPRINT_FOOTSTEP_SECONDS: f32 = 0.32;
const FOOTSTEP_VOLUME: f32 = 0.2;
const JUMP_SPEED: f32 = 4.7;
const GRAVITY: f32 = 5.0;
const MAX_FALL_SPEED: f32 = 22.0;
const GROUND_PROBE_RADIUS: f32 = 0.30;
const GROUND_PROBE_DISTANCE: f32 = 0.12;
const DODGE_GROUND_PROBE_DISTANCE: f32 = 0.025;
const GROUND_NORMAL_MIN_Y: f32 = 0.7;
const GROUNDING_MAX_UPWARD_SPEED: f32 = 0.1;
const GROUND_STICK_SPEED: f32 = 0.6;
const WALK_STAMINA_RECOVERY_FACTOR: f32 = 0.5;
const WORLD_MIN_Y: f32 = -15.0;
const WORLD_MIN_Z: f32 = -140.0;
pub(super) const DODGE_ANIMATION_BLEND: Duration = Duration::from_millis(50);
pub(super) const LOCOMOTION_ANIMATION_BLEND: Duration = Duration::from_millis(160);
pub(super) const RUN_SPEED: f32 = 4.0;
pub(super) const SPRINT_SPEED: f32 = 8.0;
const SPRINT_STAMINA_PER_SECOND: f32 = 14.0;
pub(super) const AIR_CONTROL_ACCEL_MPS2: f32 = 5.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Pace {
    #[default]
    Walk,
    Run,
    Sprint,
}

impl Pace {
    pub(crate) fn footstep_interval(self) -> f32 {
        match self {
            Self::Walk => WALK_FOOTSTEP_SECONDS,
            Self::Run => RUN_FOOTSTEP_SECONDS,
            Self::Sprint => SPRINT_FOOTSTEP_SECONDS,
        }
    }

    pub(crate) fn speed(self) -> f32 {
        match self {
            Self::Walk => WALK_SPEED,
            Self::Run => RUN_SPEED,
            Self::Sprint => SPRINT_SPEED,
        }
    }
}

#[derive(Component)]
pub(crate) struct Stamina {
    pool: Pool,
    recovery_per_second: f64,
}

impl Default for Stamina {
    fn default() -> Self {
        let effects = AttributeRanks::default().effects();
        Self::new(effects.stamina, effects.stamina_per_second)
    }
}

impl Stamina {
    pub(crate) fn new(maximum: f64, recovery_per_second: f64) -> Self {
        Self {
            pool: Pool::new(maximum),
            recovery_per_second,
        }
    }

    pub(crate) fn tuning(&self) -> (f64, f64) {
        (self.pool.maximum(), self.recovery_per_second)
    }

    pub(crate) fn set_tuning(&mut self, maximum: f64, recovery_per_second: f64) {
        self.pool.set_maximum(maximum);
        self.recovery_per_second = recovery_per_second;
    }

    #[cfg(test)]
    pub(crate) fn current(&self) -> f64 {
        self.pool.current()
    }

    #[cfg(test)]
    pub(crate) fn set_current(&mut self, value: f64) {
        self.pool.set_current(value);
    }

    pub(crate) fn fraction(&self) -> f64 {
        self.pool.fraction()
    }

    fn can_spend(&self, cost: f32) -> bool {
        self.pool.current() >= f64::from(cost)
    }

    pub(crate) fn try_spend(&mut self, cost: f32) -> bool {
        if self.can_spend(cost) {
            self.pool.spend(f64::from(cost));
            true
        } else {
            false
        }
    }

    /// Spend `cost` if enough stamina remains; otherwise empty the pool and return `false`.
    pub(crate) fn spend_or_empty(&mut self, cost: f64) -> bool {
        if self.pool.current() >= cost {
            self.pool.spend(cost);
            true
        } else {
            self.pool.spend(self.pool.current());
            false
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.pool.is_empty()
    }

    pub(super) fn drain_sprint(&mut self, delta: f32) {
        self.pool
            .spend(f64::from(SPRINT_STAMINA_PER_SECOND) * f64::from(delta));
    }

    pub(crate) fn recover(&mut self, delta: f32) {
        self.pool
            .recover(f64::from(delta) * self.recovery_per_second);
    }
}

#[derive(Component, Default)]
pub(crate) struct Dodge {
    hop: Option<DodgeHop>,
    cooldown: f32,
}

struct DodgeHop {
    heading: Vec3,
    remaining: f32,
}

impl Dodge {
    pub(crate) fn cancel_motion(&mut self) {
        self.hop = None;
    }

    pub(crate) fn active(&self) -> bool {
        self.hop.is_some()
    }

    pub(super) fn ready(&self) -> bool {
        self.cooldown <= 0.0 && !self.active()
    }

    fn start(&mut self, heading: Vec3) {
        self.hop = Some(DodgeHop {
            heading,
            remaining: DODGE_DURATION,
        });
        self.cooldown = DODGE_COOLDOWN;
    }

    #[cfg(test)]
    pub(crate) fn start_for_test(&mut self) {
        self.start(Vec3::Z);
    }

    fn advance(&mut self, delta: f32) {
        if let Some(hop) = &mut self.hop {
            hop.remaining -= delta;
            if hop.remaining <= 0.0 {
                self.hop = None;
            }
        }
    }
}

#[derive(Component, Default, PartialEq)]
pub(super) struct FootstepCadence(f32);

pub(super) fn footsteps(
    time: Res<Time>,
    assets: Option<Res<GameAssets>>,
    mut players: Query<(&Player, &mut FootstepCadence)>,
    mut commands: Commands,
) {
    for (player, mut elapsed) in &mut players {
        if !player.grounded || player.movement_direction == Vec2::ZERO {
            elapsed.set_if_neq(FootstepCadence(0.0));
            continue;
        }
        elapsed.0 -= time.delta_secs();
        if elapsed.0 <= 0.0 {
            if let Some(assets) = assets.as_deref() {
                commands.spawn((
                    AudioPlayer::new(assets.footstep_sound.clone()),
                    PlaybackSettings::DESPAWN
                        .with_volume(bevy::audio::Volume::Linear(FOOTSTEP_VOLUME)),
                ));
            }
            elapsed.0 = player.pace.footstep_interval();
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct MovementInput {
    pub(super) direction: Vec2,
    pub(super) sprint: bool,
    jump: bool,
    dodge: Option<Vec2>,
}

fn keyboard_axis(negative: bool, positive: bool) -> f32 {
    match (negative, positive) {
        (true, false) => -1.0,
        (false, true) => 1.0,
        _ => 0.0,
    }
}

impl MovementInput {
    // Frame-based attacks can run before the next fixed step consumes the request.
    pub(crate) fn dodge_pending(
        &self,
        grounded: bool,
        dodge: &Dodge,
        stamina: &Stamina,
        cost: f32,
    ) -> bool {
        self.dodge.is_some() && grounded && dodge.ready() && stamina.can_spend(cost)
    }
}

pub(crate) fn input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    bindings: Res<Keybinds>,
    dialogue: Res<Dialogue>,
    mut input: ResMut<MovementInput>,
    mut players: Query<&mut Player>,
    log: Option<Res<PlayerMenu>>,
) {
    input.direction = Vec2::ZERO;
    input.sprint = bindings.pressed_any(Control::Sprint, &keys, &mouse);
    let blocked = dialogue.is_open()
        || log.is_some_and(|log| log.is_open())
        || keys.just_pressed(KeyCode::Escape);
    let toggle_run = !blocked && bindings.just_pressed_any(Control::ToggleRun, &keys, &mouse);
    for mut player in &mut players {
        if toggle_run {
            player.run_enabled = !player.run_enabled;
        }
        if !input.sprint && player.sprint_exhausted {
            player.sprint_exhausted = false;
        }
    }
    if blocked {
        input.jump = false;
        input.dodge = None;
        return;
    }
    input.direction = Vec2::new(
        keyboard_axis(
            bindings.pressed_any(Control::Left, &keys, &mouse),
            bindings.pressed_any(Control::Right, &keys, &mouse),
        ),
        keyboard_axis(
            bindings.pressed_any(Control::Backward, &keys, &mouse),
            bindings.pressed_any(Control::Forward, &keys, &mouse),
        ),
    )
    .normalize_or_zero();
    input.jump |= bindings.just_pressed_any(Control::Jump, &keys, &mouse);
    if bindings.just_pressed_any(Control::Dodge, &keys, &mouse) {
        input.dodge = Some(input.direction);
    }
}

fn camera_heading(direction: Vec2, yaw: f32) -> Vec3 {
    let (sin, cos) = yaw.sin_cos();
    let forward = Vec3::new(-sin, 0.0, -cos);
    let right = Vec3::new(cos, 0.0, -sin);
    forward * direction.y + right * direction.x
}

fn is_drawn_and_armed(stance: WeaponStance, equipment: &Equipment) -> bool {
    stance == WeaponStance::Drawn
        && EquipmentSlot::HANDS
            .into_iter()
            .any(|hand| equipment.get(hand).is_some())
}

pub(crate) fn face_camera(
    orbit: Res<Orbit>,
    items: Option<Res<Items>>,
    mut players: Query<(&mut Transform, &WeaponStance, &Player, &Equipment)>,
) {
    // Drawn weapons lock the model to the camera, so combat always faces the camera.
    // Holstered weapons free the camera: the model keeps its facing while idle and
    // turns toward its camera-relative travel direction while moving.
    // Being unarmed frees the camera the same way: with no weapon drawn there is
    // no combat facing to preserve.
    let drawn_facing = Quat::from_rotation_y(orbit.yaw + std::f32::consts::PI);
    for (mut transform, stance, player, equipment) in &mut players {
        let facing = if items.is_some() && is_drawn_and_armed(*stance, equipment) {
            Some(drawn_facing)
        } else {
            let heading = camera_heading(player.movement_direction, orbit.yaw);
            if heading.length_squared() > 0.0 {
                Some(Quat::from_rotation_y(heading.x.atan2(heading.z)))
            } else {
                None
            }
        };
        if let Some(facing) = facing
            && transform.rotation != facing
        {
            transform.rotation = facing;
        }
    }
}

fn try_dodge_or_jump(
    player: &mut Player,
    dodge: &mut Dodge,
    stamina: &mut Stamina,
    costs: &MovementCosts,
    dodge_request: Option<Vec2>,
    jump_requested: bool,
    aiming: bool,
    blocking: bool,
    staggered: bool,
    yaw: f32,
) {
    // Dodging is unavailable while aiming, blocking, or staggered, and
    // jumping is unavailable while blocking.
    if let Some(direction) = dodge_request.filter(|_| {
        !aiming && !blocking && !staggered && dodge.ready() && stamina.try_spend(costs.dodge)
    }) {
        let heading = if direction == Vec2::ZERO {
            camera_heading(Vec2::NEG_Y, yaw)
        } else {
            camera_heading(direction, yaw)
        };
        dodge.start(heading);
        player.launch(DODGE_LAUNCH_SPEED);
    } else if !blocking && jump_requested && stamina.try_spend(costs.jump) {
        player.launch(JUMP_SPEED);
    }
}

pub(crate) fn movement(
    items: Res<Items>,
    time: Res<Time>,
    orbit: Res<Orbit>,
    dialogue: Res<Dialogue>,
    layout: Res<WorldLayout>,
    mut transfer: Option<ResMut<crate::world::transfer::Transfer>>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    mut input: ResMut<MovementInput>,
    spatial: SpatialQuery,
    mover: MoveAndSlide,
    mut players: Query<(
        Entity,
        &mut Transform,
        &Collider,
        &mut Player,
        &mut Dodge,
        &mut Stamina,
        &WeaponAttack,
        &WeaponStance,
        &MovementCosts,
        &CarryLimits,
        Has<crate::ranged::Aiming>,
        Option<&crate::blocking::BlockStance>,
        Option<&crate::powers::CastCycle>,
        Option<&crate::consumables::DrinkCycle>,
    )>,
) {
    if transfer.as_ref().is_some_and(|transfer| transfer.busy()) {
        return;
    }
    let dodge_request = input.dodge.take();
    let jump_requested = std::mem::take(&mut input.jump);
    let delta = time.delta_secs();
    let weight_hg = inventory.carried_weight_hg(&equipment, &items);
    for (
        entity,
        mut transform,
        collider,
        mut player,
        mut dodge,
        mut stamina,
        attack,
        stance,
        costs,
        limits,
        aiming,
        block,
        cast_cycle,
        drink_cycle,
    ) in &mut players
    {
        let blocking = block.is_some_and(|b| b.is_raising_or_blocking());
        let staggered = block.is_some_and(|b| b.is_staggered());
        let casting = cast_cycle.is_some_and(crate::powers::CastCycle::is_casting);
        let drinking = drink_cycle.is_some_and(crate::consumables::DrinkCycle::is_drinking);
        let can_act = !dialogue.is_open() && !attack.active();
        let agile = limits.within_capacity(weight_hg);
        let can_move = limits.allows_movement(weight_hg) && can_act;
        dodge.cooldown = (dodge.cooldown - delta).max(0.0);
        let filter = SpatialQueryFilter::from_excluded_entities([entity]);
        // Let the hop descend almost to the surface before ending its motion.
        let ground_distance = if dodge.active() {
            DODGE_GROUND_PROBE_DISTANCE
        } else {
            GROUND_PROBE_DISTANCE
        };
        let ground = spatial.cast_shape(
            &Collider::capsule(GROUND_PROBE_RADIUS, PLAYER_COLLIDER_LENGTH),
            transform.translation,
            Quat::IDENTITY,
            Dir3::NEG_Y,
            &ShapeCastConfig::from_max_distance(ground_distance),
            &filter,
        );
        player.grounded = (!player.jumping || player.velocity.y <= GROUNDING_MAX_UPWARD_SPEED)
            && ground.is_some_and(|h| h.normal1.y > GROUND_NORMAL_MIN_Y);
        let pre_launch_grounded = player.grounded;
        if player.grounded
            && player.area != crate::world::Area::Surface
            && in_recovery_bounds(*layout, transform.translation)
        {
            player.interior_ground = Some(*transform);
        }
        if player.grounded || !can_move || !agile {
            dodge.hop = None;
        }
        if player.grounded {
            player.jumping = false;
            player.velocity.y = -GROUND_STICK_SPEED;
        }
        if can_move && agile && player.grounded {
            try_dodge_or_jump(
                &mut player,
                &mut dodge,
                &mut stamina,
                costs,
                dodge_request,
                jump_requested,
                aiming,
                blocking,
                staggered,
                orbit.yaw,
            );
        }
        let drawn_and_armed = is_drawn_and_armed(*stance, &equipment);
        let (horizontal, gravity) = player.travel_velocity(
            &dodge,
            &mut stamina,
            &input,
            can_move,
            agile,
            aiming,
            blocking,
            casting || drinking,
            drawn_and_armed,
            orbit.yaw,
            delta,
            pre_launch_grounded,
        );
        player.velocity.x = horizontal.x;
        player.velocity.z = horizontal.z;
        player.velocity.y = (player.velocity.y - gravity * delta).max(-MAX_FALL_SPEED);
        let velocity = player.velocity;
        let output = mover.move_and_slide(
            collider,
            transform.translation,
            Quat::IDENTITY,
            velocity,
            time.delta(),
            &MoveAndSlideConfig::default(),
            &filter,
            |hit| {
                // Suppress upward motion introduced by pushing against steep surfaces.
                if hit.normal.y < GROUND_NORMAL_MIN_Y && hit.velocity.y > velocity.y.max(0.0) {
                    hit.velocity.y = velocity.y.max(0.0);
                }
                MoveAndSlideHitResponse::Accept
            },
        );
        transform.translation = output.position;
        // Follow the slope this tick without carrying its upward motion as jump velocity.
        player.velocity.y = output.projected_velocity.y.min(velocity.y.max(0.0));
        dodge.advance(delta);
        if !in_recovery_bounds(*layout, transform.translation) {
            if player.area == crate::world::Area::Surface {
                player.respawn(&mut dodge, &mut transform, layout.start());
            } else if let Some(transfer) = &mut transfer {
                transfer.request_fall(*layout);
            }
        } else if can_act && !blocking && player.grounded && player.pace == Pace::Walk {
            let recovery_time = if player.movement_direction == Vec2::ZERO {
                delta
            } else {
                delta * WALK_STAMINA_RECOVERY_FACTOR
            };
            stamina.recover(recovery_time);
        }
    }
}

pub(crate) fn in_recovery_bounds(layout: WorldLayout, translation: Vec3) -> bool {
    translation.y >= WORLD_MIN_Y
        && layout.recovery_x().contains(&translation.x)
        && translation.z <= layout.recovery_max_z()
        && translation.z >= WORLD_MIN_Z
}

#[cfg(test)]
mod tests {
    use super::{Dodge, MovementInput, Pace, Stamina, is_drawn_and_armed, keyboard_axis};
    use crate::{
        content::{ItemKind, test_items},
        equipment::Equipment,
        inventory::Inventory,
        player::Player,
        weapon::WeaponStance,
    };
    use bevy::prelude::Vec2;

    fn sprint_pace(
        direction: Vec2,
        drawn_and_armed: bool,
        aiming: bool,
        blocking: bool,
        casting: bool,
    ) -> (Pace, f64) {
        let mut player = Player::default();
        let dodge = Dodge::default();
        let mut stamina = Stamina::default();
        let start_stamina = stamina.current();
        let input = MovementInput {
            direction,
            sprint: true,
            ..Default::default()
        };
        player.travel_velocity(
            &dodge,
            &mut stamina,
            &input,
            true,
            true,
            aiming,
            blocking,
            casting,
            drawn_and_armed,
            0.0,
            0.25,
            true,
        );
        (player.pace, start_stamina - stamina.current())
    }

    fn air_pace(
        direction: Vec2,
        drawn_and_armed: bool,
        aiming: bool,
        blocking: bool,
        casting: bool,
    ) -> (Pace, f64, bevy::prelude::Vec3) {
        let mut player = Player {
            velocity: bevy::prelude::Vec3::new(0.0, 0.0, -super::WALK_SPEED),
            ..Default::default()
        };
        let dodge = Dodge::default();
        let mut stamina = Stamina::default();
        let start_stamina = stamina.current();
        let input = MovementInput {
            direction,
            sprint: true,
            ..Default::default()
        };
        let (velocity, _) = player.travel_velocity(
            &dodge,
            &mut stamina,
            &input,
            true,
            true,
            aiming,
            blocking,
            casting,
            drawn_and_armed,
            0.0,
            0.02,
            false,
        );
        (player.pace, start_stamina - stamina.current(), velocity)
    }

    #[test]
    fn keyboard_axis_preserves_opposite_and_single_key_semantics() {
        assert_eq!(keyboard_axis(false, false), 0.0);
        assert_eq!(keyboard_axis(true, false), -1.0);
        assert_eq!(keyboard_axis(false, true), 1.0);
        assert_eq!(keyboard_axis(true, true), 0.0);
    }

    #[test]
    fn is_drawn_and_armed_requires_drawn_stance_and_hand_weapon() {
        let items = test_items();
        let unarmed = Equipment::default();
        assert!(!is_drawn_and_armed(WeaponStance::Holstered, &unarmed));
        assert!(!is_drawn_and_armed(WeaponStance::Drawn, &unarmed));

        let mut armed = Equipment::default();
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::FieldSpear, 1, crate::content::test_items()));
        assert_eq!(
            armed.equip(&mut bag, ItemKind::FieldSpear, 10, 5, items),
            Ok(true)
        );
        assert!(!is_drawn_and_armed(WeaponStance::Holstered, &armed));
        assert!(is_drawn_and_armed(WeaponStance::Drawn, &armed));
    }

    #[test]
    fn sprint_engages_in_any_direction_when_not_drawn_and_armed() {
        let directions = [
            Vec2::Y,
            Vec2::NEG_Y,
            Vec2::X,
            Vec2::NEG_X,
            Vec2::new(1.0, 1.0).normalize(),
            Vec2::new(-1.0, 1.0).normalize(),
            Vec2::new(1.0, -1.0).normalize(),
            Vec2::new(-1.0, -1.0).normalize(),
        ];
        for direction in directions {
            let (pace, drained) = sprint_pace(direction, false, false, false, false);
            assert_eq!(pace, Pace::Sprint, "expected sprint for {direction:?}");
            assert!(drained > 0.0, "expected stamina drain for {direction:?}");
        }

        let (pace, drained) = sprint_pace(Vec2::ZERO, false, false, false, false);
        assert_eq!(pace, Pace::Walk);
        assert_eq!(drained, 0.0);
    }

    #[test]
    fn sprint_requires_pure_forward_when_drawn_and_armed() {
        let (pace, drained) = sprint_pace(Vec2::Y, true, false, false, false);
        assert_eq!(pace, Pace::Sprint);
        assert!(drained > 0.0);

        let non_forward = [
            Vec2::NEG_Y,
            Vec2::X,
            Vec2::NEG_X,
            Vec2::new(1.0, 1.0).normalize(),
            Vec2::new(-1.0, -1.0).normalize(),
        ];
        for direction in non_forward {
            let (pace, drained) = sprint_pace(direction, true, false, false, false);
            assert_eq!(pace, Pace::Walk, "expected walk for {direction:?}");
            assert_eq!(drained, 0.0, "expected no stamina drain for {direction:?}");
        }
    }

    #[test]
    fn aiming_blocking_and_casting_prevent_sprinting_in_every_stance() {
        for drawn_and_armed in [false, true] {
            for (aiming, blocking, casting) in [
                (true, false, false),
                (false, true, false),
                (false, false, true),
            ] {
                let (pace, drained) =
                    sprint_pace(Vec2::Y, drawn_and_armed, aiming, blocking, casting);
                assert_ne!(pace, Pace::Sprint);
                assert_eq!(drained, 0.0);
            }
        }
    }

    #[test]
    fn airborne_shift_never_selects_sprint_spends_nothing_and_steers_smoothly() {
        for drawn_and_armed in [false, true] {
            for (aiming, blocking, casting) in [
                (false, false, false),
                (true, false, false),
                (false, true, false),
                (false, false, true),
            ] {
                let (pace, drained, velocity) =
                    air_pace(Vec2::Y, drawn_and_armed, aiming, blocking, casting);
                assert_ne!(pace, Pace::Sprint);
                assert_eq!(drained, 0.0);
                assert!(
                    velocity.z <= -super::WALK_SPEED + 0.001,
                    "air steering must not snap past the carried speed, got {velocity:?}"
                );
                assert!(
                    (velocity.z + super::WALK_SPEED).abs()
                        <= super::AIR_CONTROL_ACCEL_MPS2 * 0.02 + 0.001,
                    "a single air tick must not gain more than the air acceleration, got {velocity:?}"
                );
            }
        }
        let (pace, drained, _) = air_pace(Vec2::ZERO, false, false, false, false);
        assert_eq!(pace, Pace::Walk);
        assert_eq!(drained, 0.0);
    }
}
