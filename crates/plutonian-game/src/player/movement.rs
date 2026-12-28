use super::{Petting, Player, PlayerRead, petting};
use crate::{
    attributes::{AttributeId, AttributeRanks, CarryLimits, MovementCosts},
    audio_mix::{AudioCategory, EffectsVolume, categorized},
    camera::Orbit,
    content::Items,
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    equipment::{Equipment, EquipmentSlot},
    inventory::Inventory,
    loading::GameAssets,
    player_menu::PlayerMenu,
    pool::Pool,
    skills::{SkillContext, SkillModifiers},
    travel::TravelCandidate,
    weapon::{WeaponAttack, WeaponStance},
    world::AreaInstance,
};
use avian3d::prelude::*;
use az::CheckedAs;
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
    /// `movement_factor` is the confirmed-perk movement multiplier
    /// evaluated for this tick: unconditional movement perks scale
    /// every gait, while a conditional aiming drawback scales only
    /// the aim speed it conditions on and no travel outside aim.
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
        tuning: &MovementTuning,
        sprint_drain_per_second: f64,
        input: &MovementInput,
        can_move: bool,
        agile: bool,
        aiming: bool,
        movement_factor: f32,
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
        let non_sprint_speed = if blocking {
            crate::blocking::BLOCK_SPEED_MPS * movement_factor
        } else if aiming {
            crate::ranged::AIM_SPEED_MPS * movement_factor
        } else {
            tuning.speed(self.pace) * movement_factor
        };
        if !pre_launch_grounded {
            return self.airborne_velocity(direction, yaw, delta, non_sprint_speed, can_move);
        }
        let free_sprint = sprint_drain_per_second == 0.0;
        if agile
            && input.sprint
            && !slowed
            && can_sprint_direction
            && (free_sprint || !self.sprint_exhausted)
        {
            if free_sprint || !stamina.is_empty() {
                self.pace = Pace::Sprint;
                if !free_sprint {
                    stamina.drain_sprint_at(sprint_drain_per_second, delta);
                }
                self.sprint_exhausted = false;
            } else {
                self.sprint_exhausted = true;
            }
        }
        let speed = if blocking || aiming {
            non_sprint_speed
        } else {
            tuning.speed(self.pace) * movement_factor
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
        non_sprint_speed: f32,
        can_move: bool,
    ) -> (Vec3, f32) {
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

/// Collision radius shared by every Plutonian, whatever their appearance,
/// and by the `Humanoid` navigation mesh.
pub const PLUTONIAN_COLLIDER_RADIUS_M: f32 = 0.32;
pub(crate) const PLAYER_COLLIDER_LENGTH: f32 = 1.15;
pub const PLAYER_GROUND_OFFSET: f32 = 0.905;
pub(super) const PLAYER_HIT_PROTECTION_SECONDS: f32 = 0.75;
pub const DODGE_KEY: KeyCode = KeyCode::ControlLeft;
const DODGE_LAUNCH_SPEED: f32 = 1.7;
const DODGE_GRAVITY: f32 = 10.0;
const DODGE_SPEED: f32 = 8.2;
const DODGE_DURATION: f32 = 0.16;
const DODGE_COOLDOWN: f32 = 0.45;
pub const WALK_SPEED: f32 = 2.5;
const WALK_FOOTSTEP_SECONDS: f32 = 0.5;
const RUN_FOOTSTEP_SECONDS: f32 = 0.4;
const SPRINT_FOOTSTEP_SECONDS: f32 = 0.32;
const FOOTSTEP_VOLUME: f32 = 0.2;
const JUMP_SPEED: f32 = 4.7;
const GRAVITY: f32 = 6.8;
const MAX_FALL_SPEED: f32 = 22.0;
const GROUND_PROBE_RADIUS: f32 = 0.30;
const GROUND_PROBE_DISTANCE: f32 = 0.12;
const DODGE_GROUND_PROBE_DISTANCE: f32 = 0.025;
const GROUND_NORMAL_MIN_Y: f32 = 0.7;
const GROUNDING_MAX_UPWARD_SPEED: f32 = 0.1;
const GROUND_STICK_SPEED: f32 = 0.6;
pub const WALK_STAMINA_RECOVERY_FACTOR: f32 = 0.5;
const WORLD_MIN_Y: f32 = -15.0;
pub(super) const DODGE_ANIMATION_BLEND: Duration = Duration::from_millis(50);
pub(super) const LOCOMOTION_ANIMATION_BLEND: Duration = Duration::from_millis(160);
pub(crate) const RUN_SPEED: f32 = 5.2;
pub(crate) const SPRINT_SPEED: f32 = 8.4;
pub(crate) const SPRINT_STAMINA_PER_SECOND: f32 = 14.0;
pub(super) const AIR_CONTROL_ACCEL_MPS2: f32 = 5.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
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

const TUNING_SPEED_STEP_MPS: f64 = 0.5;
const TUNING_MIN_SPEED_MPS: f64 = 0.5;
const TUNING_MAX_SPEED_MPS: f64 = 20.0;
const TUNING_DRAIN_STEP_PER_SECOND: f64 = 1.0;
const TUNING_MAX_DRAIN_PER_SECOND: f64 = 100.0;
const TUNING_REFILL_STEP_SECONDS: f64 = 0.5;
const TUNING_MIN_REFILL_SECONDS: f64 = 1.0;
const TUNING_MAX_REFILL_SECONDS: f64 = 30.0;

/// Named movement trials from the simulator comparison, plus live edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TuningTrial {
    Shipped,
    SpeedsOnly,
    FlatDrain,
    Efficiency,
    Custom,
}

impl TuningTrial {
    pub(crate) const PRESETS: [Self; 4] = [
        Self::Shipped,
        Self::SpeedsOnly,
        Self::FlatDrain,
        Self::Efficiency,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shipped => "Shipped",
            Self::SpeedsOnly => "Speeds only",
            Self::FlatDrain => "Flat drain",
            Self::Efficiency => "Sprint efficiency",
            Self::Custom => "Custom",
        }
    }

    pub fn candidate(self) -> Option<TravelCandidate> {
        match self {
            Self::Shipped => Some(TravelCandidate::shipped()),
            Self::SpeedsOnly => Some(TravelCandidate::reference_speed_only()),
            Self::FlatDrain => Some(TravelCandidate::reference_flat_drain()),
            Self::Efficiency => Some(TravelCandidate::reference_endurance_efficiency()),
            Self::Custom => None,
        }
    }

    fn recognised(candidate: &TravelCandidate) -> Self {
        Self::PRESETS
            .into_iter()
            .find(|trial| trial.candidate() == Some(*candidate))
            .unwrap_or(Self::Custom)
    }
}

/// One live-adjustable field of a movement trial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TuningField {
    WalkSpeed,
    RunSpeed,
    SprintSpeed,
    SprintDrain,
    WalkingRecovery,
    StandingRecovery,
}

#[derive(Clone, Copy, Debug)]
pub enum TuningEdit {
    Increase,
    Decrease,
    Set(f64),
}

/// Temporary player-only movement overrides chosen in the developer console.
///
/// Shipped is the default and applies nothing: the ordinary attribute
/// derivations, including meal bonuses, own the live player. Any other
/// trial replaces only the player's stamina pool and recovery rates from
/// the candidate formula; speeds and sprint drain are read from the
/// candidate by movement every tick. The start-gait choice is the
/// player's own run toggle, set by the console like the Caps Lock toggle.
/// Nothing here is saved.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct MovementTuning {
    trial: TuningTrial,
    candidate: TravelCandidate,
}

impl Default for MovementTuning {
    fn default() -> Self {
        Self {
            trial: TuningTrial::Shipped,
            candidate: TravelCandidate::shipped(),
        }
    }
}

impl MovementTuning {
    pub fn from_candidate(candidate: TravelCandidate) -> Self {
        let mut candidate = candidate;
        // Shipped gait speeds originate as f32 constants widened to f64,
        // while console edits parse displayed decimal text as f64
        // (5.2 parses to a different f64 than 5.2f32 widened). Gameplay
        // consumes speeds as f32, so canonicalise through f32: typed
        // values that play identically to a preset recognise as it.
        for speed in [
            &mut candidate.walk_speed_mps,
            &mut candidate.run_speed_mps,
            &mut candidate.sprint_speed_mps,
        ] {
            *speed = f64::from(
                (*speed)
                    .checked_as::<f32>()
                    .expect("validated tuning speeds fit in f32"),
            );
        }
        Self {
            trial: TuningTrial::recognised(&candidate),
            candidate,
        }
    }

    pub(crate) fn trial(&self) -> TuningTrial {
        self.trial
    }

    pub fn label(&self) -> &'static str {
        self.trial().label()
    }

    pub fn candidate(&self) -> TravelCandidate {
        self.candidate
    }

    pub fn is_active(&self) -> bool {
        self.trial != TuningTrial::Shipped
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// A positive step raises the recovery rate by shortening refill time.
    /// Numeric edits specify absolute values in the candidate's native units.
    pub fn edit(&mut self, field: TuningField, input: TuningEdit) -> Result<(), String> {
        let mut candidate = self.candidate;
        let speed = (
            TUNING_SPEED_STEP_MPS,
            TUNING_MIN_SPEED_MPS,
            TUNING_MAX_SPEED_MPS,
        );
        let refill = (
            -TUNING_REFILL_STEP_SECONDS,
            TUNING_MIN_REFILL_SECONDS,
            TUNING_MAX_REFILL_SECONDS,
        );
        let (value, (step, min, max)) = match field {
            TuningField::WalkSpeed => (&mut candidate.walk_speed_mps, speed),
            TuningField::RunSpeed => (&mut candidate.run_speed_mps, speed),
            TuningField::SprintSpeed => (&mut candidate.sprint_speed_mps, speed),
            TuningField::SprintDrain => (
                &mut candidate.sprint_drain_per_second,
                (
                    TUNING_DRAIN_STEP_PER_SECOND,
                    0.,
                    TUNING_MAX_DRAIN_PER_SECOND,
                ),
            ),
            TuningField::WalkingRecovery => (&mut candidate.walk_refill_seconds, refill),
            TuningField::StandingRecovery => (&mut candidate.standing_refill_seconds, refill),
        };
        let updated = match input {
            TuningEdit::Increase => (*value + step).clamp(min, max),
            TuningEdit::Decrease => (*value - step).clamp(min, max),
            TuningEdit::Set(value) => value,
        };
        if !(min..=max).contains(&updated) {
            return Err(format!("Expected a value from {min} to {max}"));
        }
        if updated == *value && !matches!(input, TuningEdit::Set(_)) {
            return Err("Tuning limit reached".into());
        }
        *value = updated;
        candidate.validate()?;
        *self = Self::from_candidate(candidate);
        Ok(())
    }

    pub(crate) fn speed(&self, pace: Pace) -> f32 {
        let speed = match pace {
            Pace::Walk => self.candidate.walk_speed_mps,
            Pace::Run => self.candidate.run_speed_mps,
            Pace::Sprint => self.candidate.sprint_speed_mps,
        };
        speed
            .checked_as::<f32>()
            .expect("validated tuning speeds fit in f32")
    }

    pub fn sprint_drain_at(&self, endurance_rank: u8) -> f64 {
        self.candidate.sprint_drain_at(endurance_rank)
    }

    /// Pool, standing recovery and walking recovery for one rank.
    pub(crate) fn stamina_tuning_at(&self, endurance_rank: u8) -> (f64, f64, f64) {
        (
            self.candidate.stamina_pool(endurance_rank),
            self.candidate.standing_recovery_at(endurance_rank),
            self.candidate.walking_recovery_at(endurance_rank),
        )
    }

    /// Whether the trial tuning for these ranks differs from the
    /// stamina's current tuning, checked through a shared reference so
    /// per-tick callers can skip the mutable write entirely.
    pub(crate) fn needs_stamina_sync(&self, ranks: &AttributeRanks, stamina: &Stamina) -> bool {
        self.is_active()
            && self.stamina_tuning_at(ranks.rank(AttributeId::Endurance)) != stamina.tuning_full()
    }

    /// Replace the player's stamina tuning with this trial's, preserving
    /// the current balance up to the new maximum. Shipped applies nothing.
    pub fn apply_stamina(&self, ranks: &AttributeRanks, stamina: &mut Stamina) {
        if !self.is_active() {
            return;
        }
        let (maximum, standing, walking) =
            self.stamina_tuning_at(ranks.rank(AttributeId::Endurance));
        if stamina.tuning_full() != (maximum, standing, walking) {
            stamina.set_tuning_with_walking(maximum, standing, walking);
        }
    }
}

#[derive(Component)]
pub struct Stamina {
    pool: Pool,
    recovery_per_second: f64,
    walking_recovery_per_second: f64,
}

impl Default for Stamina {
    fn default() -> Self {
        let effects = AttributeRanks::default().effects();
        Self::new(effects.stamina, effects.stamina_per_second)
    }
}

impl Stamina {
    pub fn new(maximum: f64, recovery_per_second: f64) -> Self {
        Self {
            pool: Pool::new(maximum),
            walking_recovery_per_second: recovery_per_second
                * f64::from(WALK_STAMINA_RECOVERY_FACTOR),
            recovery_per_second,
        }
    }

    pub fn tuning(&self) -> (f64, f64) {
        (self.pool.maximum(), self.recovery_per_second)
    }

    pub fn tuning_full(&self) -> (f64, f64, f64) {
        (
            self.pool.maximum(),
            self.recovery_per_second,
            self.walking_recovery_per_second,
        )
    }

    pub fn set_tuning(&mut self, maximum: f64, recovery_per_second: f64) {
        self.pool.set_maximum(maximum);
        self.recovery_per_second = recovery_per_second;
        self.walking_recovery_per_second =
            recovery_per_second * f64::from(WALK_STAMINA_RECOVERY_FACTOR);
    }

    pub fn set_tuning_with_walking(
        &mut self,
        maximum: f64,
        recovery_per_second: f64,
        walking_recovery_per_second: f64,
    ) {
        self.pool.set_maximum(maximum);
        self.recovery_per_second = recovery_per_second;
        self.walking_recovery_per_second = walking_recovery_per_second;
    }

    pub fn standing_recovery_per_second(&self) -> f64 {
        self.recovery_per_second
    }

    pub fn walking_recovery_per_second(&self) -> f64 {
        self.walking_recovery_per_second
    }

    pub fn current(&self) -> f64 {
        self.pool.current()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_current(&mut self, value: f64) {
        self.pool.set_current(value);
    }

    pub fn maximum(&self) -> f64 {
        self.pool.maximum()
    }

    pub fn fraction(&self) -> f64 {
        self.pool.fraction()
    }

    pub fn can_spend(&self, cost: f32) -> bool {
        self.pool.current() >= f64::from(cost)
    }

    pub fn try_spend(&mut self, cost: f32) -> bool {
        if self.can_spend(cost) {
            self.pool.spend(f64::from(cost));
            true
        } else {
            false
        }
    }

    pub(crate) fn recover(&mut self, amount: f64) {
        self.pool.recover(amount);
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

    pub fn is_empty(&self) -> bool {
        self.pool.is_empty()
    }

    pub(crate) fn drain_sprint_at(&mut self, per_second: f64, delta: f32) {
        self.pool.spend(per_second * f64::from(delta));
    }

    pub fn recover_standing(&mut self, delta: f32) {
        self.pool
            .recover(f64::from(delta) * self.recovery_per_second);
    }

    pub(crate) fn recover_walking(&mut self, delta: f32) {
        self.pool
            .recover(f64::from(delta) * self.walking_recovery_per_second);
    }
}

#[derive(Component, Default)]
pub struct Dodge {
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

    pub fn active(&self) -> bool {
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
    effects: Option<Res<EffectsVolume>>,
    tuning: Option<Res<MovementTuning>>,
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
                let effects_level = effects.as_deref().map_or(1.0, |volume| volume.0);
                commands.spawn((
                    AudioPlayer::new(assets.footstep_sound.clone()),
                    categorized(
                        AudioCategory::Effects,
                        PlaybackSettings::DESPAWN
                            .with_volume(bevy::audio::Volume::Linear(FOOTSTEP_VOLUME)),
                        effects_level,
                    ),
                ));
            }
            let shipped_speed = player.pace.speed();
            let tuned_speed = tuning
                .as_deref()
                .map_or(shipped_speed, |tuning| tuning.speed(player.pace));
            elapsed.0 = if tuned_speed > 0.0 {
                player.pace.footstep_interval() * shipped_speed / tuned_speed
            } else {
                player.pace.footstep_interval()
            };
        }
    }
}

#[derive(Resource, Default)]
pub struct MovementInput {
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

pub fn input(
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

/// Combat facing and movement apply while a stance is drawn.
/// An occupied loadout draws its weapons and a wholly empty loadout
/// draws fists, so the stance alone decides for the player.
fn combat_drawn(stance: WeaponStance) -> bool {
    stance == WeaponStance::Drawn
}

pub(crate) fn face_camera(
    orbit: Res<Orbit>,
    items: Option<Res<Items>>,
    mut players: Query<(&mut Transform, &WeaponStance, &Player, Option<&Petting>)>,
) {
    // A drawn stance locks the model to the camera, so combat always faces
    // the camera: drawn weapons and drawn fists behave the same here.
    // A holstered stance frees the camera: the model keeps its facing while
    // idle and turns toward its camera-relative travel direction while moving.
    let drawn_facing = Quat::from_rotation_y(orbit.yaw + std::f32::consts::PI);
    for (mut transform, stance, player, petting) in &mut players {
        if petting.is_some_and(Petting::is_active) {
            continue;
        }
        let facing = if items.is_some() && combat_drawn(*stance) {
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
    transfer: Option<ResMut<crate::world::transfer::Transfer>>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    tuning: Option<Res<MovementTuning>>,
    mut input: ResMut<MovementInput>,
    instances: Query<&AreaInstance>,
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
        &mut WeaponStance,
        &MovementCosts,
        &CarryLimits,
        &AttributeRanks,
        (
            Has<crate::ranged::Aiming>,
            Option<&SkillModifiers>,
            Option<&crate::blocking::BlockStance>,
            Option<&crate::powers::CastCycle>,
            Option<&crate::consumables::DrinkCycle>,
            Option<&mut Petting>,
        ),
    )>,
) {
    if transfer.as_ref().is_some_and(|transfer| transfer.busy()) {
        return;
    }
    let dodge_request = input.dodge.take();
    let jump_requested = std::mem::take(&mut input.jump);
    let shipped_tuning = MovementTuning::default();
    let tuning = tuning.as_deref().unwrap_or(&shipped_tuning);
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
        mut stance,
        costs,
        limits,
        ranks,
        (aiming, modifiers, block, cast_cycle, drink_cycle, petting_state),
    ) in &mut players
    {
        if tuning.needs_stamina_sync(ranks, &stamina) {
            tuning.apply_stamina(ranks, &mut stamina);
        }
        let sprint_drain = tuning.sprint_drain_at(ranks.rank(AttributeId::Endurance));
        let blocking = block.is_some_and(|b| b.is_raising_or_blocking());
        let staggered = block.is_some_and(|b| b.is_staggered());
        let casting = cast_cycle.is_some_and(crate::powers::CastCycle::is_casting);
        let drinking = drink_cycle.is_some_and(crate::consumables::DrinkCycle::is_drinking);
        let can_act = !dialogue.is_open() && !attack.active();
        let agile = limits.within_capacity(weight_hg);
        let can_move = limits.allows_movement(weight_hg) && can_act;
        dodge.cooldown = (dodge.cooldown - delta).max(0.0);
        let filter = SpatialQueryFilter::from_excluded_entities([entity]);
        player.grounded = (!player.jumping || player.velocity.y <= GROUNDING_MAX_UPWARD_SPEED)
            && stands_on_ground(&spatial, entity, transform.translation, dodge.active());
        let pre_launch_grounded = player.grounded;
        if player.grounded || !can_move || !agile {
            dodge.hop = None;
        }
        if player.grounded {
            player.jumping = false;
            player.velocity.y = -GROUND_STICK_SPEED;
        }
        let can_pet = can_move && player.grounded;
        let user_moves = input.direction != Vec2::ZERO || jump_requested || dodge_request.is_some();
        let pet_velocity = petting::drive_movement(
            petting_state,
            &mut transform,
            &mut player,
            &mut stance,
            can_pet,
            user_moves,
            delta,
        );
        let (horizontal, gravity) = if let Some(pet_horizontal) = pet_velocity {
            (pet_horizontal, GRAVITY)
        } else {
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
            let drawn_and_armed = combat_drawn(*stance);
            let movement_factor =
                tick_movement_factor(modifiers, can_move, &input, aiming, &equipment, &items);
            player.travel_velocity(
                &dodge,
                &mut stamina,
                tuning,
                sprint_drain,
                &input,
                can_move,
                agile,
                aiming,
                movement_factor,
                blocking,
                casting || drinking,
                drawn_and_armed,
                orbit.yaw,
                delta,
                pre_launch_grounded,
            )
        };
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
        // Carry collision-projected horizontal velocity while airborne so wall
        // impact cancels momentum into the wall instead of keeping takeoff speed
        // pushing into corners or seams; grounded ticks recompute horizontal
        // velocity from input and keep stationary speed zero on slight slopes.
        if !player.grounded {
            player.velocity.x = output.projected_velocity.x;
            player.velocity.z = output.projected_velocity.z;
        }
        // Follow the slope this tick without carrying its upward motion as jump velocity.
        player.velocity.y = output.projected_velocity.y.min(velocity.y.max(0.0));
        dodge.advance(delta);
        if fallen_outside_area(&instances, player.area, transform.translation) {
            // Falling outside the map is always a bug; recovery returns
            // the player to where they last entered this Area, without a
            // transfer and keeping live progress.
            if let Some(entry) = player.area_entry_pose {
                warn!(
                    "Player fell outside Area {} at {:?}; returning to where they entered it at {:?}",
                    player.area.key(),
                    transform.translation,
                    entry.translation
                );
                player.respawn(&mut dodge, &mut transform, entry.translation);
                transform.rotation = entry.rotation;
                player.grounded = true;
            }
        } else if can_act && !blocking && player.grounded && player.pace == Pace::Walk {
            if player.movement_direction == Vec2::ZERO {
                stamina.recover_standing(delta);
            } else {
                stamina.recover_walking(delta);
            }
        }
    }
}

/// Whether the player's capsule stands on a surface that counts as
/// ground. A dodge hop probes almost to the surface before ending.
fn stands_on_ground(
    spatial: &SpatialQuery,
    entity: Entity,
    translation: Vec3,
    hopping: bool,
) -> bool {
    let ground_distance = if hopping {
        DODGE_GROUND_PROBE_DISTANCE
    } else {
        GROUND_PROBE_DISTANCE
    };
    let filter = SpatialQueryFilter::from_excluded_entities([entity]);
    spatial
        .cast_shape(
            &Collider::capsule(GROUND_PROBE_RADIUS, PLAYER_COLLIDER_LENGTH),
            translation,
            Quat::IDENTITY,
            Dir3::NEG_Y,
            &ShapeCastConfig::from_max_distance(ground_distance),
            &filter,
        )
        .is_some_and(|hit| hit.normal1.y > GROUND_NORMAL_MIN_Y)
}

/// Movement-speed factor for one movement tick, evaluating confirmed
/// movement modifiers against this tick's aim, motion, and held weapon
/// facts. Unconditional perks scale every gait this tick; an
/// aiming-conditional drawback is active only while aiming.
fn tick_movement_factor(
    modifiers: Option<&SkillModifiers>,
    can_move: bool,
    input: &MovementInput,
    aiming: bool,
    equipment: &Equipment,
    items: &Items,
) -> f32 {
    crate::ranged::movement_factor(
        modifiers,
        &SkillContext {
            stationary: !can_move || input.direction == Vec2::ZERO,
            aiming,
            weapon_kind: equipment.weapon(EquipmentSlot::MainHand, items),
        },
    )
}

/// Whether `position` has fallen outside `area`: beyond the resident
/// terrain colliders' bounds (plus margin), or below the world floor
/// when no resident Area has registered bounds yet.
fn fallen_outside_area(
    instances: &Query<&AreaInstance>,
    area: crate::content::AreaId,
    position: Vec3,
) -> bool {
    match instances
        .iter()
        .find(|instance| instance.area == area)
        .and_then(|instance| instance.bounds)
    {
        Some(bounds) => crate::world::fallen_outside(bounds, position),
        None => position.y < WORLD_MIN_Y,
    }
}

#[cfg(test)]
mod tests {
    use super::{Dodge, MovementInput, MovementTuning, Pace, Stamina, keyboard_axis};
    use crate::player::Player;
    use bevy::prelude::{Vec2, Vec3};

    fn horizontal_length(velocity: Vec3) -> f32 {
        Vec3::new(velocity.x, 0.0, velocity.z).length()
    }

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
            &MovementTuning::default(),
            f64::from(super::SPRINT_STAMINA_PER_SECOND),
            &input,
            true,
            true,
            aiming,
            1.0,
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
            &MovementTuning::default(),
            f64::from(super::SPRINT_STAMINA_PER_SECOND),
            &input,
            true,
            true,
            aiming,
            1.0,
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

    fn tuned_travel(
        tuning: &MovementTuning,
        endurance: u8,
        stamina_current: f64,
        exhausted: bool,
        run_enabled: bool,
        aiming: bool,
        blocking: bool,
    ) -> (Pace, f64, bool, bevy::prelude::Vec3) {
        let mut player = Player {
            run_enabled,
            sprint_exhausted: exhausted,
            ..Default::default()
        };
        let dodge = Dodge::default();
        let mut stamina = Stamina::default();
        let ranks = crate::attributes::AttributeRanks::default()
            .with_rank(crate::attributes::AttributeId::Endurance, endurance);
        tuning.apply_stamina(&ranks, &mut stamina);
        stamina.set_current(stamina_current);
        let input = MovementInput {
            direction: Vec2::Y,
            sprint: true,
            ..Default::default()
        };
        let (velocity, _) = player.travel_velocity(
            &dodge,
            &mut stamina,
            tuning,
            tuning.sprint_drain_at(endurance),
            &input,
            true,
            true,
            aiming,
            1.0,
            blocking,
            false,
            false,
            0.0,
            0.25,
            true,
        );
        (
            player.pace,
            stamina.current(),
            player.sprint_exhausted,
            velocity,
        )
    }

    #[test]
    fn free_sprint_at_maximum_endurance_runs_on_an_empty_bar() {
        use crate::attributes::MAX_RANK;
        use crate::travel::TravelCandidate;
        use az::CheckedAs;

        let tuning =
            MovementTuning::from_candidate(TravelCandidate::reference_endurance_efficiency());
        assert_eq!(tuning.sprint_drain_at(MAX_RANK), 0.0);
        let expected_speed = tuning
            .candidate()
            .sprint_speed_mps
            .checked_as::<f32>()
            .expect("trial sprint speed fits in f32");
        for exhausted in [false, true] {
            let (pace, current, exhausted_after, velocity) =
                tuned_travel(&tuning, MAX_RANK, 0.0, exhausted, false, false, false);
            assert_eq!(pace, Pace::Sprint);
            assert_eq!(current, 0.0);
            assert!(!exhausted_after);
            assert!(
                (horizontal_length(velocity) - expected_speed).abs() < 0.001,
                "free sprint must move at the trial sprint speed, got {velocity:?}"
            );
        }
    }

    #[test]
    fn leaving_free_sprint_on_an_empty_bar_exhausts_again() {
        use crate::attributes::MAX_RANK;

        let (pace, current, exhausted, _) = tuned_travel(
            &MovementTuning::default(),
            MAX_RANK,
            0.0,
            false,
            false,
            false,
            false,
        );
        assert_eq!(pace, Pace::Walk);
        assert_eq!(current, 0.0);
        assert!(exhausted);
    }

    #[test]
    fn tuned_speeds_and_drain_apply_without_changing_stance_speeds() {
        use crate::travel::TravelCandidate;
        use az::CheckedAs;

        let tuning = MovementTuning::from_candidate(TravelCandidate::reference_flat_drain());
        let candidate = tuning.candidate();
        let expected_speed = candidate
            .sprint_speed_mps
            .checked_as::<f32>()
            .expect("trial sprint speed fits in f32");
        let (pace, current, _, velocity) =
            tuned_travel(&tuning, 50, 260.0, false, true, false, false);
        assert_eq!(pace, Pace::Sprint);
        assert!(
            (horizontal_length(velocity) - expected_speed).abs() < 0.001,
            "sprint must use the trial speed, got {velocity:?}"
        );
        assert!(
            ((260.0 - current) - candidate.sprint_drain_at(50) * 0.25).abs() < 0.001,
            "one tick must drain at the trial rate, remaining {current}"
        );

        for (aiming, blocking, expected) in [
            (true, false, crate::ranged::AIM_SPEED_MPS),
            (false, true, crate::blocking::BLOCK_SPEED_MPS),
        ] {
            let (stance_pace, _, _, stance_velocity) =
                tuned_travel(&tuning, 50, 260.0, false, true, aiming, blocking);
            assert_eq!(stance_pace, Pace::Walk);
            assert!(
                (horizontal_length(stance_velocity) - expected).abs() < 0.001,
                "stance speeds stay shipped, got {stance_velocity:?}"
            );
        }
    }

    #[test]
    fn tuning_adjustments_are_bounded_and_recognise_presets() {
        use super::{TuningEdit, TuningField};
        use crate::travel::TravelCandidate;

        let mut tuning = MovementTuning::default();
        // Regression for the f64/f32 widening mismatch: shipped speeds are
        // f32 gait constants widened to f64, while console edits parse the
        // displayed decimal text as f64. Typing the displayed shipped
        // speeds must recognise the shipped trial again, not Custom.
        let shipped = TravelCandidate::shipped();
        for (field, displayed) in [
            (TuningField::WalkSpeed, shipped.walk_speed_mps),
            (TuningField::RunSpeed, shipped.run_speed_mps),
            (TuningField::SprintSpeed, shipped.sprint_speed_mps),
        ] {
            let typed: f64 = format!("{displayed:.2}")
                .parse()
                .expect("displayed shipped speed parses as typed");
            tuning
                .edit(field, TuningEdit::Set(typed))
                .expect("displayed shipped speed is in range");
            assert_eq!(
                tuning.trial(),
                super::TuningTrial::Shipped,
                "typing the displayed shipped {field:?} speed restores shipped"
            );
            assert!(!tuning.is_active());
        }
        assert!(
            tuning
                .edit(TuningField::SprintDrain, TuningEdit::Decrease)
                .is_ok()
        );
        for _ in 0..20 {
            let _ = tuning.edit(TuningField::SprintDrain, TuningEdit::Decrease);
        }
        assert_eq!(tuning.candidate().sprint_drain_per_second, 0.0);
        assert!(
            tuning
                .edit(TuningField::SprintDrain, TuningEdit::Decrease)
                .is_err()
        );
        assert!(
            tuning
                .edit(TuningField::WalkingRecovery, TuningEdit::Increase)
                .is_ok()
        );
        assert!(
            tuning.candidate().walk_refill_seconds < TravelCandidate::shipped().walk_refill_seconds
        );
        assert_eq!(tuning.trial(), super::TuningTrial::Custom);
    }
}
