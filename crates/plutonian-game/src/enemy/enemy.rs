use super::{
    BiteApproach, PursuitCrowd, ReturnPath, SearchStep, TargetPassing, clear_crowd,
    clear_crowd_on_reset, follow_return_paths, pursue_destination, ranged, snapshot_crowd,
    step_search, target_ground,
};
#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use crate::workload::{Counter, count};
use crate::{
    GameState,
    combat::{
        ActorDefeated, CombatSystems, Dead, Health, Hit, HitReaction, LootedCorpseFade,
        RemoveColliderOnDeath,
    },
    combat_feedback::DeathAnimation,
    content::{ActorCapability, ActorKind, EnemyArchetype, EnemyDefinition, Statuses},
    dialogue::Dialogue,
    interaction::CorpseLoot,
    inventory::{ItemKind, Pickup},
    loading::{EnemyVisuals, PendingScene, scene_ready},
    navigation::{PathQueue, PathSlot, cancel_slot_on_remove},
    player::Player,
    save::EncounterId,
    simulation_level::ActorRelevance,
    statuses::{ActorStatuses, StatusProfile},
    terrain::{MAX_GROUND_STEP, ground_heading, walkable_height},
    world::{AreaId, SessionEntity},
};
use avian3d::prelude::*;
use az::{CheckedAs, SaturatingAs};
use bevy::{prelude::*, world_serialization::WorldInstanceReady};
use std::time::Duration;

pub(crate) const SIGHT_RANGE: f32 = 7.0;
pub const LEASH: f32 = 10.0;
/// How long a pursuing ground enemy searches toward the player's last seen
/// position before giving up and returning home.
pub const SEARCH_SECONDS: f32 = 4.0;
const GLOW_INTENSITY: f32 = 280.0;
const HIT_GLOW_INTENSITY: f32 = 3500.0;
pub(crate) const HIT_REACTION_SECONDS: f32 = 0.16;
pub const SIGHT_ORIGIN_HEIGHT: f32 = 0.15;
const DEFAULT_ATTACK_ORIGIN: Vec3 = Vec3::new(0.0, 0.15, 0.34);
pub(crate) const HOME_ARRIVAL_RADIUS: f32 = 0.2;
const TURN_SPEED: f32 = 10.0;
const GROUND_PROBE_RANGE: f32 = 1.1;
pub(crate) const ENCOUNTER_GROUND_PROBE_HEIGHT: f32 = 2.0;
pub(crate) const ENCOUNTER_GROUND_PROBE_RANGE: f32 = 15.0;
// Ignore destination offsets under 0.01 units to avoid tiny corrective movements.
pub(crate) const DESTINATION_EPSILON_SQUARED: f32 = 0.0001;
// Count movement over 0.001 units so only meaningful displacement starts locomotion.
pub(crate) const ANIMATION_MOVEMENT_EPSILON_SQUARED: f32 = 0.000_001;
const LOCOMOTION_BLEND: Duration = Duration::from_millis(100);

/// The registry used by both runtime loading and the headless asset checker.
pub const ENEMY_MODELS: &[EnemyModel] = &[
    crate::worm::MODEL,
    crate::centiworm::MODEL,
    crate::broodmother::MODEL,
    crate::roach::MODEL,
    crate::charger_roach::MODEL,
    crate::spitter_roach::MODEL,
    crate::hushcap::MODEL,
    crate::gullet_moth::MODEL,
    crate::sawjaw::MODEL,
];

#[derive(Clone, Copy)]
pub struct EnemyClip {
    pub name: &'static str,
    /// Duration of the authored export, independent of runtime playback speed.
    pub duration_s: f32,
}

impl EnemyClip {
    pub const fn new(name: &'static str, duration_s: f32) -> Self {
        Self { name, duration_s }
    }
}

pub struct EnemyModel {
    pub path: &'static str,
    /// Idle, attack, and death, in that order.
    pub clips: [EnemyClip; 3],
    pub locomotion: Option<EnemyClip>,
    /// Additional named clips beyond idle/attack/death/locomotion (e.g. `SawjawRelease`).
    pub extra_clips: &'static [EnemyClip],
    pub visual_offset: Vec3,
}

pub struct EnemyVisual {
    pub(crate) scene: Handle<WorldAsset>,
    pub(crate) animations: EnemyAnimations,
    pub(crate) offset: Vec3,
}

#[derive(Component, Clone)]
pub struct EnemyAnimations {
    pub(crate) graph: Handle<AnimationGraph>,
    pub(crate) nodes: [AnimationNodeIndex; 3],
    pub(crate) locomotion: Option<AnimationNodeIndex>,
    pub(crate) extra: Vec<(&'static str, AnimationNodeIndex)>,
}

impl EnemyAnimations {
    pub fn clip_node(&self, pose: EnemyPose) -> AnimationNodeIndex {
        match pose {
            EnemyPose::Idle => self.nodes[0],
            EnemyPose::Moving => self.locomotion.unwrap_or(self.nodes[0]),
            EnemyPose::Attacking => self.nodes[1],
            EnemyPose::Extra(name) => self
                .extra
                .iter()
                .find_map(|&(clip_name, node)| (clip_name == name).then_some(node))
                .unwrap_or(self.nodes[0]),
        }
    }
}

#[derive(Component)]
pub struct Enemy;

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bite {
    #[serde(rename = "range_m")]
    pub(crate) range: f32,
    #[serde(rename = "windup_seconds")]
    pub windup: f32,
    #[serde(rename = "recovery_seconds")]
    pub recovery: f32,
    pub damage: u16,
}

impl Bite {
    pub(crate) fn is_valid(self) -> bool {
        self.damage != 0
            && [self.range, self.windup, self.recovery]
                .into_iter()
                .all(crate::content::positive)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChamberBounds {
    pub(crate) min_xz: Vec2,
    pub(crate) max_xz: Vec2,
}

impl ChamberBounds {
    pub fn contains(self, point: Vec2) -> bool {
        point.x >= self.min_xz.x
            && point.x <= self.max_xz.x
            && point.y >= self.min_xz.y
            && point.y <= self.max_xz.y
    }
}

#[derive(Clone, Copy)]
pub struct MeleeProfile {
    pub sight_range: f32,
    pub(crate) leash_radius: f32,
    pub(crate) attack_origin: Vec3,
    pub(crate) chamber: Option<ChamberBounds>,
    pub(crate) turn_speed: f32,
}

impl Default for MeleeProfile {
    fn default() -> Self {
        Self {
            sight_range: SIGHT_RANGE,
            leash_radius: LEASH,
            attack_origin: DEFAULT_ATTACK_ORIGIN,
            chamber: None,
            turn_speed: TURN_SPEED,
        }
    }
}

#[derive(Component)]
#[require(ActorRelevance)]
pub struct MeleePursuit {
    pub phase: MeleePhase,
    home: Transform,
    bite: Bite,
    sight_range: f32,
    leash_radius: f32,
    attack_origin: Vec3,
    chamber: Option<ChamberBounds>,
    last_seen: Option<Vec3>,
}

impl MeleePursuit {
    #[cfg(test)]
    pub(crate) fn new(home: Transform, bite: Bite) -> Self {
        Self::with_profile(home, bite, MeleeProfile::default())
    }

    fn with_profile(home: Transform, bite: Bite, profile: MeleeProfile) -> Self {
        Self {
            phase: MeleePhase::Waiting,
            home,
            bite,
            sight_range: profile.sight_range,
            leash_radius: profile.leash_radius,
            attack_origin: profile.attack_origin,
            chamber: profile.chamber,
            last_seen: None,
        }
    }

    pub(crate) fn windup_progress(&self) -> f32 {
        match self.phase {
            MeleePhase::Windup(remaining) if self.bite.windup > 0.0 => {
                (1.0 - remaining / self.bite.windup).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    pub(crate) const fn sight_range(&self) -> f32 {
        self.sight_range
    }

    pub(crate) fn is_displaced(&self, position: Vec3) -> bool {
        position.xz().distance(self.home.translation.xz()) >= HOME_ARRIVAL_RADIUS
    }

    pub(crate) fn in_chamber(&self, point: Vec2) -> bool {
        self.chamber.is_some_and(|bounds| bounds.contains(point))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MeleePhase {
    Waiting,
    Pursuing,
    Searching { last_seen: Vec3, remaining: f32 },
    Returning,
    Windup(f32),
    Recovery(f32),
}

pub(crate) enum AttackStep {
    Windup(f32),
    Impact { recovery: f32 },
    Recovery(f32),
    Finished,
}

/// Advance an active windup timer by one fixed tick, carrying any fractional
/// remainder into recovery so clip playback and impact stay aligned.
pub(crate) fn step_windup(remaining: f32, delta: f32, recovery: f32) -> AttackStep {
    if remaining <= delta {
        AttackStep::Impact {
            recovery: (recovery + remaining - delta).max(0.0),
        }
    } else {
        AttackStep::Windup(remaining - delta)
    }
}

/// Advance an active recovery timer by one fixed tick.
pub(crate) fn step_recovery(remaining: f32, delta: f32) -> AttackStep {
    if remaining <= delta {
        AttackStep::Finished
    } else {
        AttackStep::Recovery(remaining - delta)
    }
}

impl MeleePhase {
    /// Report the bite on the single tick that crosses the impact time.
    fn tick_attack(&mut self, delta: f32, recovery: f32) -> bool {
        match *self {
            Self::Windup(remaining) => match step_windup(remaining, delta, recovery) {
                AttackStep::Impact { recovery } => {
                    *self = Self::Recovery(recovery);
                    true
                }
                AttackStep::Windup(next) => {
                    *self = Self::Windup(next);
                    false
                }
                _ => false,
            },
            Self::Recovery(remaining) => match step_recovery(remaining, delta) {
                AttackStep::Finished => {
                    *self = Self::Pursuing;
                    false
                }
                AttackStep::Recovery(next) => {
                    *self = Self::Recovery(next);
                    false
                }
                _ => false,
            },
            _ => false,
        }
    }
}

#[derive(Component)]
pub struct GroundMovement {
    pub speed: f32,
    pub(super) ground_offset: f32,
    turn_speed: f32,
    pub(crate) destination: Option<Vec3>,
    /// Home, set by a planner on each tick its actor is walking back to it.
    /// [`follow_return_paths`](super::follow_return_paths) turns it into a destination.
    pub(crate) homeward: Option<Vec3>,
    /// Set by a planner on any tick it stepped [`ReturnPath`](super::ReturnPath)
    /// directly (searching or blocked guard chase), so `follow_return_paths`
    /// keeps the held path instead of clearing it.
    pub(crate) path_active: bool,
    pub(crate) face_target: Option<Vec3>,
    pub(crate) moving: bool,
}

impl GroundMovement {
    pub(crate) const fn new(speed: f32, ground_offset: f32) -> Self {
        Self {
            speed,
            ground_offset,
            turn_speed: TURN_SPEED,
            destination: None,
            homeward: None,
            path_active: false,
            face_target: None,
            moving: false,
        }
    }

    fn probe_range(&self) -> f32 {
        GROUND_PROBE_RANGE.max(self.ground_offset + 2.0 * MAX_GROUND_STEP)
    }

    fn step_height(
        &self,
        spatial: &SpatialQuery,
        support: &SpatialQueryFilter,
        point: Vec3,
    ) -> Option<f32> {
        walkable_height(
            spatial,
            support,
            point + Vec3::Y * MAX_GROUND_STEP,
            self.probe_range(),
            self.ground_offset,
        )
        .filter(|y| (y - point.y).abs() <= MAX_GROUND_STEP)
    }

    /// Check support along the detour, since the far side of a gap can be walkable.
    pub(crate) fn can_pass(
        &self,
        spatial: &SpatialQuery,
        terrain: &SpatialQueryFilter,
        position: Vec3,
        waypoint: Vec3,
    ) -> bool {
        let delta = (waypoint - position).with_y(0.0);
        clear_path(spatial, terrain, position, position + delta)
            && self.has_ground_support(spatial, terrain, position, waypoint)
    }

    /// Walk the horizontal segment in `MAX_GROUND_STEP` increments, confirming continuous floor support.
    pub(crate) fn has_ground_support(
        &self,
        spatial: &SpatialQuery,
        terrain: &SpatialQueryFilter,
        position: Vec3,
        waypoint: Vec3,
    ) -> bool {
        let delta = (waypoint - position).with_y(0.0);
        let mut remaining = delta.length();
        let direction = delta.normalize_or_zero();
        let mut point = position;
        while remaining > 0.0 {
            let step = remaining.min(MAX_GROUND_STEP);
            point += direction * step;
            let Some(y) = self.step_height(spatial, terrain, point) else {
                return false;
            };
            point.y = y;
            remaining -= step;
        }
        true
    }

    const fn with_turn_speed(mut self, turn_speed: f32) -> Self {
        self.turn_speed = turn_speed;
        self
    }
}

/// Minimum ground speed a slowed actor keeps creeping at, in metres per second.
pub(crate) const MIN_GROUND_SPEED_MPS: f32 = 0.5;

/// Effective ground speed for a baseline already carrying permanent
/// modifiers, scaled by the evaluated temporary-status adjustment. The
/// movement minimum floors large reductions without lifting a baseline
/// restriction (including zero) or a naturally slower gait; speeds
/// never go negative.
pub(crate) fn effective_ground_speed(baseline_mps: f32, factor: f64, flat_delta_mps: f64) -> f32 {
    let scaled = (baseline_mps
        * factor
            .checked_as::<f32>()
            .expect("catalog-bounded movement factors fit in f32")
        + flat_delta_mps
            .checked_as::<f32>()
            .expect("catalog-bounded movement adjustments fit in f32"))
    .max(0.0);
    if baseline_mps <= MIN_GROUND_SPEED_MPS {
        scaled
    } else {
        scaled.max(MIN_GROUND_SPEED_MPS)
    }
}

#[derive(Component)]
struct HitGlow;

#[derive(Component)]
pub(crate) struct EnemyPlayback {
    owner: Entity,
    pose: EnemyPose,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnemyPose {
    #[default]
    Idle,
    Moving,
    Attacking,
    /// A one-shot named clip from [`EnemyModel::extra_clips`], such as `SawjawRelease`.
    Extra(&'static str),
}

/// Eased vertical drop for an airborne or ceiling-roosting enemy killed above walkable ground.
#[derive(Component)]
pub struct CorpseDrop {
    pub(crate) start_y: f32,
    pub(crate) target_y: f32,
    pub(crate) elapsed: f32,
    pub(crate) duration: f32,
}

impl CorpseDrop {
    pub fn snapshot(&self) -> SavedCorpseDrop {
        SavedCorpseDrop {
            start_y: self.start_y,
            target_y: self.target_y,
            elapsed: self.elapsed,
            duration: self.duration,
        }
    }
}

/// A corpse fall captured while its Area was absent, so restoration
/// resumes the interrupted fall instead of restarting it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedCorpseDrop {
    pub(crate) start_y: f32,
    pub(crate) target_y: f32,
    pub(crate) elapsed: f32,
    pub(crate) duration: f32,
}

impl SavedCorpseDrop {
    pub(crate) fn to_drop(self) -> CorpseDrop {
        CorpseDrop {
            start_y: self.start_y,
            target_y: self.target_y,
            elapsed: self.elapsed,
            duration: self.duration,
        }
    }
}

pub(crate) fn advance_corpse_drop(
    time: Res<Time>,
    mut drops: Query<(Entity, &mut Transform, &mut CorpseDrop)>,
    mut commands: Commands,
) {
    let delta = time.delta_secs();
    for (entity, mut transform, mut drop) in &mut drops {
        drop.elapsed = (drop.elapsed + delta).min(drop.duration);
        let progress = if drop.duration <= 0.0 {
            1.0
        } else {
            (drop.elapsed / drop.duration).clamp(0.0, 1.0)
        };
        let eased = progress * progress;
        transform.translation.y = drop.start_y + (drop.target_y - drop.start_y) * eased;
        if progress >= 1.0 {
            commands.entity(entity).remove::<CorpseDrop>();
        }
    }
}

pub struct EnemyPlugin;
impl Plugin for EnemyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LootSeed>()
            .add_plugins((
                ranged::RangedPlugin,
                crate::gullet_moth::GulletMothPlugin,
                crate::sawjaw::SawjawPlugin,
                crate::charger_roach::ChargerPlugin,
                crate::spitter_roach::SpitterPlugin,
            ))
            .init_resource::<PursuitCrowd>()
            .add_observer(clear_crowd_on_reset)
            .add_observer(cancel_slot_on_remove::<ReturnPath>(PathSlot::Return))
            .add_systems(OnEnter(GameState::Transferring), clear_crowd)
            .add_systems(
                FixedUpdate,
                snapshot_crowd
                    .after(crate::player::movement)
                    .run_if(in_state(GameState::Playing))
                    .run_if(no_dialogue),
            )
            .add_systems(crate::world::GroundArea, ground_encounters)
            .add_systems(
                Update,
                ground_new_encounters.run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                FixedUpdate,
                (plan_actions, follow_return_paths, move_ground_enemies)
                    .chain()
                    .after(snapshot_crowd)
                    .run_if(in_state(GameState::Playing))
                    .run_if(no_dialogue),
            )
            .add_systems(
                Update,
                (
                    (pose_melee_enemies, animate).chain(),
                    light_hits,
                    advance_corpse_drop,
                )
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                roll_corpse_loot
                    .in_set(CombatSystems::React)
                    .before(crate::save::BedSaveSet)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

pub(crate) fn no_dialogue(dialogue: Res<Dialogue>) -> bool {
    !dialogue.is_open()
}

pub struct GroundMelee {
    pub body: EnemyBody,
    pub movement: GroundMovement,
    pub bite: Bite,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum LootReward {
    Item(ItemKind),
    Scrip,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LootEntry {
    pub reward: LootReward,
    pub min: u32,
    pub max: u32,
    pub(crate) chance: f32,
}

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct LootTable(pub Vec<LootEntry>);

#[derive(Resource)]
struct LootSeed(u64);

impl Default for LootSeed {
    fn default() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| u64::try_from(elapsed.as_nanos()).ok())
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self(seed.max(1))
    }
}

impl LootSeed {
    /// One SplitMix64 step, reduced to a unit float in `[0.0, 1.0)` from 24 random bits.
    fn next_unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let mixed = z ^ (z >> 31);
        let bits = u32::try_from((mixed >> 11) & 0xFF_FFFF).expect("masked to 24 bits");
        // CheckedAs checks range, not precision; 24 bits fit the float range.
        bits.checked_as::<f32>().expect("24 bits fit in f32") / 16_777_216.0
    }
}

fn roll_quantity(min: u32, max: u32, sample: f32) -> u32 {
    if min >= max {
        return min;
    }
    let span = u64::from(max - min) + 1;
    let span_f64 = span.checked_as::<f64>().expect("u32 span fits in f64");
    let index = (f64::from(sample.clamp(0.0, 1.0)) * span_f64)
        .floor()
        .saturating_as::<u64>()
        .min(span - 1);
    min + index.checked_as::<u32>().expect("offset fits in u32")
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RolledLoot {
    pub(crate) stacks: Vec<Pickup>,
    pub(crate) scrip: u64,
}

/// Roll each loot entry independently using two unit samples `(chance, quantity)` per entry.
pub(crate) fn roll_loot_table(
    entries: &[LootEntry],
    mut next_sample: impl FnMut() -> f32,
) -> RolledLoot {
    let mut rolled = RolledLoot::default();
    for entry in entries {
        let chance_roll = next_sample();
        let quantity_roll = next_sample();
        if entry.chance >= 1.0 || chance_roll < entry.chance {
            let quantity = roll_quantity(entry.min, entry.max, quantity_roll);
            match entry.reward {
                LootReward::Item(item) => rolled.stacks.push(Pickup { item, quantity }),
                LootReward::Scrip => {
                    rolled.scrip = rolled
                        .scrip
                        .checked_add(u64::from(quantity))
                        .expect("enemy loot table scrip total must fit in u64");
                }
            }
        }
    }
    rolled
}

fn roll_corpse_loot(
    mut defeats: MessageReader<ActorDefeated>,
    mut seed: ResMut<LootSeed>,
    mut actors: Query<(&LootTable, &mut CorpseLoot)>,
    mut commands: Commands,
) {
    for &ActorDefeated(entity) in defeats.read() {
        if let Ok((table, mut loot)) = actors.get_mut(entity) {
            let rolled = roll_loot_table(&table.0, || seed.next_unit());
            loot.stacks = rolled.stacks;
            loot.scrip = rolled.scrip;
            if loot.is_empty() {
                commands.entity(entity).insert(LootedCorpseFade(0.0));
            }
        }
    }
}

pub struct EnemyBody {
    pub name: String,
    pub level: crate::level::Level,
    pub health: u16,
    pub experience: u16,
    pub loot: Vec<LootEntry>,
}

#[derive(Component)]
pub struct RenewedEncounter;

/// How an encounter behaves at renewal, death, and reward time.
///
/// Disposable actors are populations: their bodies return with their area,
/// their corpses clear at sleep, and their kills award repeatable,
/// level-scaled XP. Consequential actors are individuals: their bodies,
/// corpses, and contribution credit persist in a checkpoint, and their
/// one-time reward is gated on player damage.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EncounterClass {
    #[default]
    Disposable,
    Consequential,
}

impl EncounterClass {
    pub(crate) const fn is_disposable(self) -> bool {
        matches!(self, Self::Disposable)
    }

    pub(crate) const fn is_consequential(self) -> bool {
        matches!(self, Self::Consequential)
    }

    pub(crate) const fn from_consequential(consequential: bool) -> Self {
        if consequential {
            Self::Consequential
        } else {
            Self::Disposable
        }
    }
}

/// Spawn one authored species at `home`, owned by `area`.
pub fn spawn_variant(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: AreaId,
    id: EncounterId,
    class: EncounterClass,
    sawjaw_chamber: Option<&crate::content::SawjawChamber>,
) -> Entity {
    let entity = match definition.archetype() {
        EnemyArchetype::Worm => {
            crate::worm::spawn(commands, visuals, definition, home, area, class)
        }
        EnemyArchetype::Centiworm => {
            crate::centiworm::spawn(commands, visuals, definition, home, area, class)
        }
        EnemyArchetype::GulletMoth => {
            crate::gullet_moth::spawn(commands, visuals, definition, home, area, class)
        }
        EnemyArchetype::Sawjaw => {
            let chamber =
                sawjaw_chamber.expect("validated Sawjaw placement must supply its chamber");
            crate::sawjaw::spawn_with_bounds(
                commands,
                visuals,
                definition,
                home,
                area,
                class,
                chamber.floor_y(),
                chamber.bounds(),
            )
        }
        EnemyArchetype::Broodmother => {
            crate::broodmother::spawn(commands, visuals, definition, home, area, class)
        }
        EnemyArchetype::Roach => {
            crate::roach::spawn(commands, visuals, definition, home, area, class)
        }
        EnemyArchetype::ChargerRoach => {
            crate::charger_roach::spawn(commands, visuals, definition, home, area, class)
        }
        EnemyArchetype::SpitterRoach => {
            crate::spitter_roach::spawn(commands, visuals, definition, home, area, class)
        }
        EnemyArchetype::Hushcap => {
            crate::hushcap::spawn(commands, visuals, definition, home, area, class)
        }
        EnemyArchetype::Guard => unreachable!("guards spawn through their scripted posts"),
        EnemyArchetype::ClanCaster | EnemyArchetype::ClanHunter => {
            unreachable!("clan fighters spawn through their camp placements")
        }
    };
    commands.entity(entity).insert((id, class));
    if definition.archetype() == EnemyArchetype::Broodmother
        && id == EncounterId::Added(crate::broodmother::ENCOUNTER_ID)
    {
        commands
            .entity(entity)
            .insert(crate::quest::QuestActionOnPlayerHit(
                crate::quest::QuestAction::SightedBroodmother,
            ));
    }
    entity
}

#[cfg(feature = "test-support")]
pub fn spawn_test_variant(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: AreaId,
    id: EncounterId,
    class: EncounterClass,
) -> Entity {
    spawn_variant(commands, visuals, definition, home, area, id, class, None)
}

pub(crate) fn spawn_ground_melee(
    commands: &mut Commands,
    marker: impl Component,
    visual: &EnemyVisual,
    home: Transform,
    area: AreaId,
    class: EncounterClass,
    config: GroundMelee,
    body: Collider,
) -> Entity {
    spawn_ground_melee_with_profile(
        commands,
        marker,
        visual,
        home,
        area,
        class,
        config,
        body,
        MeleeProfile::default(),
    )
}

pub(crate) fn spawn_ground_melee_with_profile(
    commands: &mut Commands,
    marker: impl Component,
    visual: &EnemyVisual,
    home: Transform,
    area: AreaId,
    class: EncounterClass,
    config: GroundMelee,
    body: Collider,
    profile: MeleeProfile,
) -> Entity {
    spawn_enemy(
        commands,
        marker,
        visual,
        home,
        area,
        class,
        config.body,
        (
            MeleePursuit::with_profile(home, config.bite, profile),
            config.movement.with_turn_speed(profile.turn_speed),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            body,
        ),
    )
}

pub(crate) fn spawn_enemy(
    commands: &mut Commands,
    marker: impl Component,
    visual: &EnemyVisual,
    transform: Transform,
    area: AreaId,
    class: EncounterClass,
    config: EnemyBody,
    capabilities: impl Bundle,
) -> Entity {
    let reward = match class {
        EncounterClass::Disposable => {
            crate::experience::ExperienceReward::disposable(config.experience, config.level)
        }
        EncounterClass::Consequential => {
            crate::experience::ExperienceReward::new(config.experience)
        }
    };
    let entity = commands
        .spawn((
            Enemy,
            marker,
            class,
            Name::new(config.name),
            EnemyPose::default(),
            visual.animations.clone(),
            Health::new(f64::from(config.health)),
            HitReaction::new(HIT_REACTION_SECONDS),
            CorpseLoot::empty(area),
            LootTable(config.loot),
            RemoveColliderOnDeath,
            Visibility::default(),
            transform,
            capabilities,
        ))
        .insert((
            SessionEntity,
            reward,
            StatusProfile::new(ActorKind::Enemy, [ActorCapability::Movement]),
            ActorStatuses::default(),
        ))
        .with_children(|root| {
            root.spawn((
                PendingScene,
                WorldAssetRoot(visual.scene.clone()),
                Transform::from_translation(visual.offset),
            ))
            .observe(scene_ready)
            .observe(bind_animation);
            spawn_hit_glow(root);
        })
        .id();
    crate::world::own_in_area(commands, entity, area);
    entity
}

pub(crate) fn spawn_hit_glow(root: &mut ChildSpawnerCommands) {
    root.spawn((
        HitGlow,
        PointLight {
            color: Color::srgb(1.0, 0.38, 0.14),
            intensity: GLOW_INTENSITY,
            range: 2.2,
            ..default()
        },
        Transform::from_xyz(0.0, 0.35, 0.68),
    ));
}

fn ground_encounters(
    scope: Res<crate::world::GroundingArea>,
    colliders: Query<(Entity, Option<&crate::world::AreaMember>), With<Collider>>,
    spatial: SpatialQuery,
    actors: Query<
        Entity,
        Or<(
            With<Player>,
            With<Enemy>,
            With<crate::nemi::Nemi>,
            With<crate::npc_flight::FleeState>,
        )>,
    >,
    mut enemies: Query<(
        &crate::world::AreaMember,
        &GroundMovement,
        &mut Transform,
        Option<&mut MeleePursuit>,
        Option<&mut crate::charger_roach::ChargerPursuit>,
        Option<&mut crate::spitter_roach::SpitterPursuit>,
    )>,
) {
    let filter = SpatialQueryFilter::from_excluded_entities(
        actors
            .iter()
            .chain(scope.exclude_other_colliders(colliders.iter())),
    );
    for (owner, movement, mut transform, pursuit, charger, spitter) in &mut enemies {
        if !scope.owns(owner) {
            continue;
        }
        ground_encounter(
            &spatial,
            &filter,
            movement,
            &mut transform,
            pursuit,
            charger,
            spitter,
        );
    }
}

pub(crate) fn ground_new_encounters(
    spatial: SpatialQuery,
    actors: Query<
        Entity,
        Or<(
            With<Player>,
            With<Enemy>,
            With<crate::nemi::Nemi>,
            With<crate::npc_flight::FleeState>,
        )>,
    >,
    mut enemies: Query<
        (
            &GroundMovement,
            &mut Transform,
            Option<&mut MeleePursuit>,
            Option<&mut crate::charger_roach::ChargerPursuit>,
            Option<&mut crate::spitter_roach::SpitterPursuit>,
        ),
        With<RenewedEncounter>,
    >,
    entities: Query<Entity, With<RenewedEncounter>>,
    mut commands: Commands,
) {
    let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
    for (movement, mut transform, pursuit, charger, spitter) in &mut enemies {
        ground_encounter(
            &spatial,
            &filter,
            movement,
            &mut transform,
            pursuit,
            charger,
            spitter,
        );
    }
    for entity in &entities {
        commands.entity(entity).remove::<RenewedEncounter>();
    }
}

fn ground_encounter(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    movement: &GroundMovement,
    transform: &mut Transform,
    pursuit: Option<Mut<MeleePursuit>>,
    charger: Option<Mut<crate::charger_roach::ChargerPursuit>>,
    spitter: Option<Mut<crate::spitter_roach::SpitterPursuit>>,
) {
    let origin = transform.translation + Vec3::Y * ENCOUNTER_GROUND_PROBE_HEIGHT;
    if let Some(y) = walkable_height(
        spatial,
        filter,
        origin,
        ENCOUNTER_GROUND_PROBE_RANGE,
        movement.ground_offset,
    ) {
        transform.translation.y = y;
        if let Some(mut pursuit) = pursuit {
            pursuit.home.translation = transform.translation;
        }
        if let Some(mut charger) = charger {
            charger.set_home(transform.translation);
        }
        if let Some(mut spitter) = spitter {
            spitter.set_home(transform.translation);
        }
    }
}

fn search_or_return_melee(
    entity: Entity,
    position: Vec3,
    has_sight: bool,
    near_home: bool,
    delta: f32,
    queue: &mut PathQueue,
    layout: Option<crate::world::WorldLayout>,
    crowd: &PursuitCrowd,
    spatial: &SpatialQuery,
    pursuit: &mut MeleePursuit,
    motion: &mut GroundMovement,
    mut path: Option<&mut ReturnPath>,
) {
    let search_state = match pursuit.phase {
        MeleePhase::Searching {
            last_seen,
            remaining,
        } if !has_sight && pursuit.chamber.is_none() => Some((last_seen, remaining)),
        MeleePhase::Pursuing if !has_sight && pursuit.chamber.is_none() => pursuit
            .last_seen
            .map(|last_seen| (last_seen, SEARCH_SECONDS)),
        _ => None,
    };
    if let Some((last_seen, remaining)) = search_state
        && let SearchStep::Continue {
            remaining,
            destination,
        } = step_search(
            entity,
            position,
            pursuit.home.translation,
            pursuit.leash_radius,
            last_seen,
            remaining,
            delta,
            queue,
            layout,
            crowd,
            spatial,
            motion,
            path.as_deref_mut(),
        )
    {
        pursuit.phase = MeleePhase::Searching {
            last_seen,
            remaining,
        };
        motion.destination = Some(destination);
        motion.path_active = true;
        return;
    }
    if matches!(pursuit.phase, MeleePhase::Searching { .. })
        && let Some(path) = path
    {
        path.clear();
    }
    pursuit.last_seen = None;
    if !near_home {
        pursuit.phase = MeleePhase::Returning;
        motion.homeward = Some(pursuit.home.translation);
    } else {
        pursuit.phase = MeleePhase::Waiting;
        if pursuit.chamber.is_some() {
            motion.face_target = Some(pursuit.home.translation + pursuit.home.rotation * Vec3::Z);
        }
    }
}

pub(crate) fn plan_actions(
    crowd: Res<PursuitCrowd>,
    time: Res<Time<Fixed>>,
    spatial: SpatialQuery,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<crate::world::WorldLayout>>,
    player: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    mut enemies: Query<
        (
            Entity,
            &mut MeleePursuit,
            &mut Transform,
            &mut GroundMovement,
            Option<&mut ReturnPath>,
            Option<&mut ActorRelevance>,
        ),
        (Without<Player>, Without<Dead>),
    >,
    mut hits: MessageWriter<Hit>,
) {
    let Ok((player_entity, player_transform)) = player.single() else {
        return;
    };
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    let target = player_transform.translation;
    let shared_target_ground = target_ground(&crowd, &spatial, target);
    for (entity, mut pursuit, mut transform, mut motion, mut path, mut relevance) in &mut enemies {
        motion.destination = None;
        motion.face_target = None;
        let position = transform.translation;
        let near_home = position.xz().distance(pursuit.home.translation.xz()) < HOME_ARRIVAL_RADIUS;
        if pursuit.phase == MeleePhase::Waiting
            && near_home
            && relevance.as_deref().is_some_and(|state| !state.is_active())
        {
            if pursuit.chamber.is_some() {
                motion.face_target =
                    Some(pursuit.home.translation + pursuit.home.rotation * Vec3::Z);
            }
            continue;
        }
        count(Counter::EnemyDecisions);
        if let Some(state) = relevance.as_deref_mut() {
            state.mark_decision_ran();
        }
        let to_target = target - position;
        let bite = pursuit.bite;
        let in_chamber = pursuit
            .chamber
            .is_none_or(|bounds| bounds.contains(target.xz()));
        if in_chamber
            && matches!(
                pursuit.phase,
                MeleePhase::Windup(_) | MeleePhase::Recovery(_)
            )
        {
            // The contact filter excludes only attacker and player, unlike
            // the crowd sight filter (#1170): other bodies must block the
            // bite. Building it here keeps the per-tick allocation off
            // every enemy that is not completing an attack this tick.
            if pursuit.phase.tick_attack(delta, bite.recovery)
                && bite_contact(
                    &spatial,
                    &SpatialQueryFilter::from_excluded_entities([entity, player_entity]),
                    &transform,
                    target,
                    bite.range,
                    pursuit.attack_origin,
                )
            {
                hits.write(Hit {
                    source: entity,
                    target: player_entity,
                    damage: bite.damage,
                    contact: None,
                });
            }
            continue;
        }
        let enemy_within_leash = if pursuit.chamber.is_some() {
            in_chamber
        } else {
            position.xz().distance(pursuit.home.translation.xz()) < pursuit.leash_radius
        };
        let target_within_leash = if pursuit.chamber.is_some() {
            in_chamber
        } else {
            target.xz().distance(pursuit.home.translation.xz()) < pursuit.leash_radius
        };
        // The sight ray feeds reacquisition (both leashes) and the search
        // fallback in `search_or_return_melee`, whose activation mirrors
        // `search_needs_sight` exactly. Outside the leashes with no search
        // pending on the result the ray cannot change either outcome, so
        // skip it (#1170); range still gates the ray first.
        let search_needs_sight = pursuit.chamber.is_none()
            && match pursuit.phase {
                MeleePhase::Searching { .. } => true,
                MeleePhase::Pursuing => pursuit.last_seen.is_some(),
                _ => false,
            };
        let has_sight = to_target.length_squared() < pursuit.sight_range * pursuit.sight_range
            && ((enemy_within_leash && target_within_leash) || search_needs_sight)
            && clear_path(
                &spatial,
                &crowd.sight,
                position + Vec3::Y * SIGHT_ORIGIN_HEIGHT,
                target,
            );
        let sees_player = enemy_within_leash && target_within_leash && has_sight;

        if sees_player && (pursuit.phase != MeleePhase::Returning || near_home) {
            pursuit.phase = MeleePhase::Pursuing;
            pursuit.last_seen = Some(shared_target_ground);
            let BiteApproach::Advance { waypoint } =
                crowd.bite_approach(entity, position, target, bite, pursuit.chamber, |point| {
                    motion.can_pass(&spatial, &crowd.sight, position, point)
                })
            else {
                transform.rotation = ground_heading(to_target);
                pursuit.phase = MeleePhase::Windup(bite.windup);
                continue;
            };
            if pursuit.chamber.is_some() {
                let destination = waypoint.unwrap_or(target);
                let post_target = pursuit.home.translation
                    + (destination - pursuit.home.translation)
                        .with_y(0.0)
                        .clamp_length_max(pursuit.leash_radius);
                if position.xz().distance(post_target.xz()) > HOME_ARRIVAL_RADIUS {
                    motion.destination = Some(post_target);
                } else {
                    motion.face_target = Some(target);
                }
            } else {
                motion.destination = Some(pursue_destination(
                    entity,
                    position,
                    target,
                    shared_target_ground,
                    delta,
                    &mut queue,
                    layout,
                    &crowd,
                    &spatial,
                    &mut motion,
                    path.as_deref_mut(),
                    TargetPassing::Reuse(waypoint),
                ));
            }
            continue;
        }
        search_or_return_melee(
            entity,
            position,
            has_sight,
            near_home,
            delta,
            &mut queue,
            layout,
            &crowd,
            &spatial,
            &mut pursuit,
            &mut motion,
            path.as_deref_mut(),
        );
    }
}

/// Slide an enemy's collider along `velocity` for `delta` seconds.
///
/// Mirrors `MoveAndSlide::move_and_slide`, except `Dir3::new` normalizes the
/// sweep-hit normal instead of asserting it is unit-length: Parry's compound-vs-
/// compound shape cast can return a slightly non-unit normal when compound
/// enemy colliders graze each other, which triggers Avian 0.8's debug `Dir3::new_unchecked`
/// assertion.
pub(crate) fn slide_enemy(
    mover: &MoveAndSlide,
    collider: &Collider,
    start: Vec3,
    rotation: Quat,
    mut velocity: Vec3,
    delta: f32,
    filter: &SpatialQueryFilter,
) -> Vec3 {
    const MIN_SWEEP_DISTANCE_M: f32 = 1e-4;
    let config = MoveAndSlideConfig::default();
    let depenetration = (&config).into();
    let skin_width = config.skin_width;
    count(Counter::MovementProbes);
    let mut position = start + mover.depenetrate(collider, start, rotation, &depenetration, filter);
    let mut time_left = delta;
    for _ in 0..config.move_and_slide_iterations {
        let sweep = time_left * velocity;
        let Ok((vel_dir, distance)) = Dir3::new_and_length(sweep) else {
            break;
        };
        if distance < MIN_SWEEP_DISTANCE_M {
            break;
        }
        count(Counter::MovementProbes);
        let Some(hit) = mover.cast_move(collider, position, rotation, sweep, skin_width, filter)
        else {
            position += sweep;
            break;
        };
        time_left -= time_left * (hit.distance / distance);
        position += vel_dir * hit.distance;
        let mut planes = Vec::new();
        if let Ok(normal) = Dir3::new(hit.normal1) {
            planes.push(normal);
        }
        count(Counter::MovementProbes);
        mover.intersections(
            collider,
            position,
            rotation,
            skin_width * 2.0,
            filter,
            |_, _, normal| {
                if let Some(existing) = planes.iter_mut().find(|existing| {
                    normal.dot(***existing) >= config.plane_similarity_dot_threshold
                }) {
                    if normal.dot(velocity) < existing.dot(velocity) {
                        *existing = normal;
                    }
                    return true;
                }
                if planes.len() >= config.max_planes {
                    return false;
                }
                planes.push(normal);
                true
            },
        );
        velocity = MoveAndSlide::project_velocity(velocity, &planes);
    }
    count(Counter::MovementProbes);
    position + mover.depenetrate(collider, position, rotation, &depenetration, filter)
}

pub(crate) fn move_ground_enemies(
    time: Res<Time<Fixed>>,
    catalog: Option<Res<Statuses>>,
    spatial: SpatialQuery,
    mover: MoveAndSlide,
    actors: Query<
        Entity,
        Or<(
            With<Player>,
            With<Enemy>,
            With<crate::npc_flight::FleeState>,
            With<GroundMovement>,
        )>,
    >,
    mut enemies: Query<
        (
            Entity,
            &mut Transform,
            &Collider,
            &mut GroundMovement,
            Option<&ActorStatuses>,
        ),
        Without<Dead>,
    >,
) {
    let delta = time.delta_secs();
    let support = SpatialQueryFilter::from_excluded_entities(actors.iter());
    for (entity, mut transform, collider, mut motion, statuses) in &mut enemies {
        motion.moving = false;
        let position = transform.translation;
        let Some(destination) = motion.destination else {
            if let Some(target) = motion.face_target {
                let toward = (target - position).with_y(0.0);
                if toward.length_squared() >= DESTINATION_EPSILON_SQUARED {
                    transform.rotation = transform
                        .rotation
                        .slerp(ground_heading(toward), (motion.turn_speed * delta).min(1.0));
                }
            }
            continue;
        };
        let toward = (destination - position).with_y(0.0);
        if toward.length_squared() < DESTINATION_EPSILON_SQUARED {
            continue;
        }
        transform.rotation = transform
            .rotation
            .slerp(ground_heading(toward), (motion.turn_speed * delta).min(1.0));
        let (factor, flat_delta) = match (catalog.as_deref(), statuses) {
            (Some(catalog), Some(statuses)) => statuses.movement_adjustment(catalog),
            _ => (1.0, 0.0),
        };
        let speed = effective_ground_speed(motion.speed, factor, flat_delta);
        let advance = toward.clamp_length_max(speed * delta);
        let proposed = position + advance;
        // An actor can settle on a sub-step sliver of face too steep for the
        // center probe, where every micro-step fails while support resumes
        // within one ground step — the stride `has_ground_support` samples.
        // Cross that sliver in one slide instead of freezing with a
        // destination set (#1231).
        let advance = if motion.step_height(&spatial, &support, proposed).is_some() {
            advance
        } else {
            let Some(direction) = toward.try_normalize() else {
                continue;
            };
            // Never stride past the destination: an unsupported destination
            // must freeze the actor, not oscillate around it.
            let far = position + direction * toward.length().min(MAX_GROUND_STEP);
            if !motion.has_ground_support(&spatial, &support, position, far) {
                continue;
            }
            far - position
        };
        let velocity = advance / delta;
        let filter = SpatialQueryFilter::from_excluded_entities([entity]);
        let slid = slide_enemy(
            &mover,
            collider,
            position,
            transform.rotation,
            velocity,
            delta,
            &filter,
        );
        // Depenetration can lift the origin above its floor (a trailing body
        // part straddling a crest); extend the grounding probe by that lift
        // so its reach stays anchored to the pre-move height (#1231).
        let lift_m = (slid.y - position.y).max(0.0);
        if let Some(y) = walkable_height(
            &spatial,
            &support,
            slid + Vec3::Y * MAX_GROUND_STEP,
            motion.probe_range() + lift_m,
            motion.ground_offset,
        ) {
            transform.translation = slid.with_y(y);
            motion.moving =
                slid.xz().distance_squared(position.xz()) > ANIMATION_MOVEMENT_EPSILON_SQUARED;
        }
    }
}

pub fn clear_path(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    from: Vec3,
    to: Vec3,
) -> bool {
    count(Counter::LineProbes);
    let delta = to - from;
    Dir3::new(delta).is_ok_and(|direction| {
        spatial
            .cast_ray(from, direction, delta.length(), true, filter)
            .is_none()
    })
}

pub(crate) fn bite_contact(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    transform: &Transform,
    target: Vec3,
    range: f32,
    attack_origin: Vec3,
) -> bool {
    let delta = target - transform.translation;
    let forward = transform.rotation * Vec3::Z;
    delta.length_squared() <= range * range
        && delta.xz().normalize_or_zero().dot(forward.xz()) >= 0.819 // 35 degrees.
        && clear_path(
            spatial,
            filter,
            transform.translation + forward * attack_origin.z + Vec3::Y * attack_origin.y,
            target,
        )
}

fn bind_animation(
    event: On<WorldInstanceReady>,
    libraries: Query<&EnemyAnimations>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    mut animations: Query<&mut AnimationPlayer>,
    mut commands: Commands,
) {
    let Ok(parent) = parents.get(event.entity) else {
        return;
    };
    let Ok(library) = libraries.get(parent.parent()) else {
        return;
    };
    let mut players = Vec::new();
    for child in children.iter_descendants(event.entity) {
        if let Ok(mut animation) = animations.get_mut(child) {
            players.push(child);
            let mut transitions = AnimationTransitions::new();
            transitions
                .play(&mut animation, library.nodes[0], Duration::ZERO)
                .repeat();
            commands.entity(child).insert((
                AnimationGraphHandle(library.graph.clone()),
                transitions,
                EnemyPlayback {
                    owner: parent.parent(),
                    pose: EnemyPose::Idle,
                },
            ));
        }
    }
    commands.entity(parent.parent()).insert(DeathAnimation {
        players,
        clip: library.nodes[2],
    });
}

fn pose_melee_enemies(
    mut enemies: Query<(&MeleePursuit, &GroundMovement, &mut EnemyPose), Without<Dead>>,
) {
    for (pursuit, motion, mut pose) in &mut enemies {
        pose.set_if_neq(match pursuit.phase {
            MeleePhase::Windup(_) | MeleePhase::Recovery(_) => EnemyPose::Attacking,
            _ if motion.moving => EnemyPose::Moving,
            _ => EnemyPose::Idle,
        });
    }
}

pub(crate) fn animate(
    dialogue: Res<Dialogue>,
    enemies: Query<(&EnemyAnimations, &EnemyPose, Has<Dead>)>,
    mut playing: Query<(
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut EnemyPlayback,
    )>,
) {
    for (mut animation, mut transitions, mut playback) in &mut playing {
        if dialogue.is_open() {
            animation.pause_all();
            continue;
        }
        animation.resume_all();
        let Ok((library, &pose, dead)) = enemies.get(playback.owner) else {
            continue;
        };
        if dead || pose == playback.pose {
            continue;
        }
        let clip = library.clip_node(pose);
        let looping = matches!(pose, EnemyPose::Idle | EnemyPose::Moving);
        let fade = if looping {
            LOCOMOTION_BLEND
        } else {
            Duration::ZERO
        };
        let active = transitions.play(&mut animation, clip, fade);
        active.replay();
        if looping {
            active.repeat();
        }
        playback.pose = pose;
    }
}

fn light_hits(
    enemies: Query<(&HitReaction, &Children, Has<Dead>), Or<(Changed<HitReaction>, Added<Dead>)>>,
    mut lights: Query<(&mut PointLight, &mut Visibility), With<HitGlow>>,
) {
    for (reaction, children, dead) in &enemies {
        for child in children.iter() {
            if let Ok((mut light, mut visibility)) = lights.get_mut(child) {
                light.intensity = if dead {
                    0.0
                } else {
                    GLOW_INTENSITY + HIT_GLOW_INTENSITY * reaction.strength()
                };
                let next_visibility = if dead {
                    Visibility::Hidden
                } else {
                    Visibility::Inherited
                };
                if *visibility != next_visibility {
                    *visibility = next_visibility;
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::content::{
        ActorCapability, ActorKind, ContentId, StatusQuantity, test_enemies, test_items,
        test_statuses,
    };

    use crate::{
        combat::{CombatPlugin, ConfirmedHit, Defense},
        equipment::Equipment,
        inventory::{Inventory, ItemKind},
        navigation::NavigationMeshes,
        player::request_game_over,
        player::{
            MovementInput, PLAYER_COLLIDER_LENGTH, PLAYER_GROUND_OFFSET,
            PLUTONIAN_COLLIDER_RADIUS_M,
        },
        quest::{FactId, QuestAction, QuestJournal, test_journal},
        roach::{self, Roach},
        statuses::StatusesPlugin,
        test_app::{base_app, finish_app, spawn_static_floor},
        weapon::{Hand, WeaponAttack},
        world::WorldLayout,
        worm::{GROUND_OFFSET, Worm},
    };
    use bevy::ecs::system::RunSystemOnce;

    fn melee(archetype: EnemyArchetype, offset: f32) -> GroundMelee {
        test_enemies()
            .get(archetype.id())
            .expect("shipped melee test definition")
            .melee(offset)
    }

    pub(crate) fn test_app_builder() -> App {
        let mut app = base_app(Duration::from_millis(20));
        app.init_resource::<WorldLayout>()
            .init_resource::<Dialogue>()
            .init_resource::<MovementInput>()
            // No meshes unless a test builds them, so returns head straight home.
            .init_resource::<NavigationMeshes>()
            .add_plugins((
                CombatPlugin,
                EnemyPlugin,
                crate::navigation::PathQueuePlugin,
            ))
            .add_systems(
                Update,
                request_game_over
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
        app
    }

    pub(crate) fn test_app() -> App {
        let mut app = test_app_builder();
        finish_app(&mut app, 0);
        app
    }

    #[test]
    fn windup_produces_exactly_one_impact() {
        let bite = melee(EnemyArchetype::Worm, GROUND_OFFSET).bite;
        let mut attack = MeleePhase::Windup(bite.windup);
        assert!(!attack.tick_attack(0.4, bite.recovery));
        assert!(attack.tick_attack(0.2, bite.recovery));
        assert!(!attack.tick_attack(0.3, bite.recovery));
        assert!(!attack.tick_attack(0.6, bite.recovery));
        assert_eq!(attack, MeleePhase::Pursuing);
        assert!(!attack.tick_attack(0.6, bite.recovery));
    }

    #[test]
    fn bite_requires_reach_facing_and_an_unobstructed_path() {
        let mut app = test_app();
        let facing = Transform::default();
        let check = |app: &mut App| {
            app.world_mut()
                .run_system_once(move |spatial: SpatialQuery| {
                    let filter = SpatialQueryFilter::default();
                    [
                        Vec3::Z * 1.4,
                        Vec3::Z * 1.6,
                        Vec3::NEG_Z,
                        Vec3::X,
                        Vec3::new(0.0, 1.8, 0.6),
                    ]
                    .map(|target| {
                        bite_contact(
                            &spatial,
                            &filter,
                            &facing,
                            target,
                            melee(EnemyArchetype::Worm, GROUND_OFFSET).bite.range,
                            DEFAULT_ATTACK_ORIGIN,
                        )
                    })
                })
                .expect("bite tests require an initialized Avian spatial query")
        };
        assert_eq!(check(&mut app), [true, false, false, false, false]);
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(1.0, 2.0, 0.12),
            Transform::from_xyz(0.0, 0.0, 0.8),
        ));
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(check(&mut app), [false; 5]);
    }

    #[test]
    fn scaled_attack_origin_clears_body_front_and_still_respects_walls() {
        let mut app = test_app();
        let facing = Transform::from_xyz(0.0, 1.45, 0.0);
        // A cover block at z = 1.0 sits behind the Broodmother's forward jaw origin (z = 2.10),
        // while a block at z = 2.9 sits between her jaw origin and a target at z = 4.0.
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(1.0, 2.0, 0.2),
            Transform::from_xyz(0.0, 1.45, 1.0),
        ));
        for _ in 0..3 {
            app.update();
        }
        let check = |app: &mut App| {
            app.world_mut()
                .run_system_once(move |spatial: SpatialQuery| {
                    bite_contact(
                        &spatial,
                        &SpatialQueryFilter::default(),
                        &facing,
                        Vec3::new(0.0, 0.9, 4.0),
                        4.8,
                        crate::broodmother::ATTACK_ORIGIN,
                    )
                })
                .expect("scaled bite check must run")
        };
        assert!(check(&mut app));
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(1.0, 2.0, 0.2),
            Transform::from_xyz(0.0, 1.45, 2.9),
        ));
        for _ in 0..3 {
            app.update();
        }
        assert!(!check(&mut app));
    }

    #[test]
    fn chamber_bound_pursuit_cancels_active_strike_when_player_exits_chamber() {
        let mut app = test_app();
        let chamber = ChamberBounds {
            min_xz: Vec2::new(-5.0, -5.0),
            max_xz: Vec2::new(5.0, 5.0),
        };
        let home = Transform::from_xyz(0.0, 1.0, 0.0);
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_xyz(0.0, 0.9, 3.0)))
            .id();
        let queen = app
            .world_mut()
            .spawn((
                MeleePursuit::with_profile(
                    home,
                    Bite {
                        range: 4.0,
                        windup: 1.0,
                        recovery: 1.0,
                        damage: 30,
                    },
                    MeleeProfile {
                        sight_range: 12.0,
                        leash_radius: 2.0,
                        attack_origin: crate::broodmother::ATTACK_ORIGIN,
                        chamber: Some(chamber),
                        turn_speed: 3.0,
                    },
                ),
                GroundMovement::new(2.0, 1.0),
                home,
            ))
            .id();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..2 {
            app.update();
        }
        assert!(matches!(
            app.world().get::<MeleePursuit>(queen).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        ));

        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::new(0.0, 0.9, 8.0);
        for _ in 0..2 {
            app.update();
        }
        assert_eq!(
            app.world().get::<MeleePursuit>(queen).map(|p| p.phase),
            Some(MeleePhase::Waiting)
        );
    }

    #[test]
    fn simultaneous_roach_and_worm_bites_apply_only_one_hit() {
        let mut app = test_app();
        let world = app.world_mut();
        let player = world
            .spawn((Player::default(), Transform::from_xyz(0.0, 0.9, 1.2)))
            .id();
        let bite = |config: GroundMelee, position| {
            (
                MeleePursuit {
                    phase: MeleePhase::Windup(0.001),
                    ..MeleePursuit::new(Transform::from_translation(position), config.bite)
                },
                config.movement,
                Transform::from_translation(position),
            )
        };
        let worm = world
            .spawn((
                Worm,
                bite(
                    melee(EnemyArchetype::Worm, GROUND_OFFSET),
                    Vec3::new(-0.1, GROUND_OFFSET, 0.0),
                ),
            ))
            .id();
        let roach = world
            .spawn((
                Roach,
                bite(
                    melee(EnemyArchetype::Roach, roach::GROUND_OFFSET),
                    Vec3::new(0.1, 0.32, 0.0),
                ),
            ))
            .id();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let mut events = world
            .resource::<Messages<ConfirmedHit>>()
            .get_cursor_current();
        let mut attacks = world.resource::<Messages<Hit>>().get_cursor_current();
        let mut bites = Vec::new();
        let mut pulses = 0;
        for _ in 0..5 {
            app.update();
            bites.extend(
                attacks
                    .read(app.world().resource::<Messages<Hit>>())
                    .filter(|hit| hit.target == player)
                    .map(|hit| (hit.source, hit.damage)),
            );
            pulses += events
                .read(app.world().resource::<Messages<ConfirmedHit>>())
                .filter(|&&feedback| feedback.target == player)
                .count();
        }
        let health = app
            .world()
            .get::<Health>(player)
            .expect("the player must survive the bites");
        let accepted_damage = bites.first().expect("a bite must reach combat").1;
        assert_eq!(
            health.current(),
            health.maximum() - f64::from(accepted_damage)
        );
        bites.sort_unstable_by_key(|&(_, damage)| damage);
        assert_eq!(bites, [(roach, 12), (worm, 20)]);
        assert_eq!(pulses, 1, "protection must suppress the second pulse");
    }

    #[test]
    fn pause_and_dialogue_freeze_windup_and_a_lethal_bite_requests_game_over() {
        let mut app = test_app();
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_xyz(0.0, 0.9, 1.3)))
            .id();
        let worm = app
            .world_mut()
            .spawn((
                MeleePursuit {
                    phase: MeleePhase::Windup(0.1),
                    ..MeleePursuit::new(
                        Transform::IDENTITY,
                        melee(EnemyArchetype::Worm, GROUND_OFFSET).bite,
                    )
                },
                melee(EnemyArchetype::Worm, GROUND_OFFSET).movement,
                Transform::from_xyz(0.0, GROUND_OFFSET, 0.0),
            ))
            .id();
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::FieldArmor, 1, crate::content::test_items()));
        assert!(bag.add(ItemKind::BeaconCore, 1, crate::content::test_items()));
        app.world_mut()
            .actor_data_mut::<Equipment>()
            .equip(&mut bag, ItemKind::FieldArmor, 10, 5, test_items())
            .expect("the armor fixture must be equipable");
        let mut journal = test_journal();
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        app.world_mut().set_player_data(bag);
        app.insert_resource(journal);
        app.world_mut().entity_mut(player).insert((
            Health::new(100.0),
            Defense(2),
            crate::combat::HitProtection::new(0.0),
        ));
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Talking to Nemi");
        app.world_mut().write_message(Hit {
            source: worm,
            target: player,
            damage: 100,
            contact: None,
        });
        app.update();
        assert_eq!(
            app.world()
                .get::<Health>(player)
                .expect("test player must have health")
                .current(),
            2.0
        );

        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Talking to Nemi");
        for state in [GameState::Paused, GameState::Playing] {
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(state);
            for _ in 0..10 {
                app.update();
            }
            assert_eq!(
                app.world()
                    .get::<MeleePursuit>(worm)
                    .expect("worm must survive while waiting")
                    .phase,
                MeleePhase::Windup(0.1)
            );
        }
        app.world_mut().resource_mut::<Dialogue>().clear();
        let mut events = app
            .world()
            .resource::<Messages<ConfirmedHit>>()
            .get_cursor_current();
        let mut pulses = 0;
        for _ in 0..10 {
            app.update();
            pulses += events
                .read(app.world().resource::<Messages<ConfirmedHit>>())
                .filter(|&&feedback| feedback.target == player)
                .count();
        }
        assert_eq!(
            pulses, 1,
            "a lethal bite must produce one pulse before game over"
        );

        let world = app.world();
        assert_eq!(
            world
                .get::<Health>(player)
                .expect("the fixture does not install the world loader")
                .current(),
            0.0
        );
        assert_eq!(
            *world.resource::<State<GameState>>().get(),
            GameState::GameOver
        );
        assert!(
            world
                .resource::<QuestJournal>()
                .expects_fact(FactId::new("returned_beacon_core"))
        );
        assert_eq!(
            world.actor_data::<Inventory>().count(ItemKind::BeaconCore),
            1
        );
        assert_eq!(
            world
                .actor_data::<Equipment>()
                .total_defense(test_items(), false),
            2
        );
    }

    #[test]
    fn loot_table_rolls_entries_independently_within_quantity_ranges() {
        let table = [
            LootEntry {
                reward: LootReward::Item(ItemKind::WormMeat),
                min: 1,
                max: 3,
                chance: 0.5,
            },
            LootEntry {
                reward: LootReward::Item(ItemKind::RoachMeat),
                min: 2,
                max: 5,
                chance: 0.25,
            },
        ];
        let roll_with = |samples: [f32; 4]| {
            let mut iter = samples.into_iter();
            roll_loot_table(&table, || iter.next().expect("enough samples"))
        };

        assert_eq!(roll_with([0.8, 0.0, 0.8, 0.0]), RolledLoot::default());
        assert_eq!(
            roll_with([0.2, 0.0, 0.8, 0.0]),
            RolledLoot {
                stacks: vec![Pickup {
                    item: ItemKind::WormMeat,
                    quantity: 1,
                }],
                scrip: 0,
            }
        );
        assert_eq!(
            roll_with([0.8, 0.0, 0.1, 0.999]),
            RolledLoot {
                stacks: vec![Pickup {
                    item: ItemKind::RoachMeat,
                    quantity: 5,
                }],
                scrip: 0,
            }
        );
        assert_eq!(
            roll_with([0.2, 0.5, 0.1, 0.0]),
            RolledLoot {
                stacks: vec![
                    Pickup {
                        item: ItemKind::WormMeat,
                        quantity: 2,
                    },
                    Pickup {
                        item: ItemKind::RoachMeat,
                        quantity: 2,
                    },
                ],
                scrip: 0,
            }
        );

        let guaranteed = [LootEntry {
            reward: LootReward::Item(ItemKind::Mycelium),
            min: 2,
            max: 4,
            chance: 1.0,
        }];
        for sample in [0.0, 0.4, 0.999_999, 1.0] {
            let mut iter = [sample, sample].into_iter();
            let rolled = roll_loot_table(&guaranteed, || iter.next().expect("two samples"));
            assert_eq!(rolled.stacks.len(), 1);
            assert_eq!(rolled.scrip, 0);
            assert!((2..=4).contains(&rolled.stacks[0].quantity));
        }
    }

    #[test]
    fn loot_table_combines_scrip_rolls_and_supports_mixed_rewards() {
        let mixed = [
            LootEntry {
                reward: LootReward::Scrip,
                min: 4,
                max: 8,
                chance: 0.5,
            },
            LootEntry {
                reward: LootReward::Item(ItemKind::Mycelium),
                min: 1,
                max: 2,
                chance: 0.5,
            },
            LootEntry {
                reward: LootReward::Scrip,
                min: 10,
                max: 12,
                chance: 1.0,
            },
        ];
        let roll_with = |samples: [f32; 6]| {
            let mut iter = samples.into_iter();
            let rolled = roll_loot_table(&mixed, || iter.next().expect("six samples"));
            assert!(iter.next().is_none(), "two samples must be drawn per entry");
            rolled
        };

        // First scrip misses, item misses, guaranteed scrip hits max.
        assert_eq!(
            roll_with([0.9, 0.5, 0.9, 0.5, 0.999, 0.999]),
            RolledLoot {
                stacks: Vec::new(),
                scrip: 12,
            }
        );
        // Both scrip entries hit and combine; item also drops.
        assert_eq!(
            roll_with([0.1, 0.0, 0.2, 0.999, 0.0, 0.5]),
            RolledLoot {
                stacks: vec![Pickup {
                    item: ItemKind::Mycelium,
                    quantity: 2,
                }],
                scrip: 4 + 11,
            }
        );
    }

    #[test]
    fn scrip_only_death_leaves_lootable_corpse_without_crediting_player() {
        const REWARD_SCRIP: u64 = 12;
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let attacker = app
            .world_mut()
            .spawn((Health::new(100.0), crate::trading::Scrip(5)))
            .id();
        let visuals = EnemyVisuals::test_stub(&roach::MODEL);
        let enemy = spawn_enemy(
            &mut app.world_mut().commands(),
            HitGlow,
            visuals.get(&roach::MODEL),
            Transform::IDENTITY,
            AreaId::NivalisBasin,
            EncounterClass::Disposable,
            EnemyBody {
                name: "Scrip creature".into(),
                level: crate::level::Level::new(1).expect("valid level"),
                health: 10,
                experience: 10,
                loot: vec![LootEntry {
                    reward: LootReward::Scrip,
                    min: u32::try_from(REWARD_SCRIP).expect("fits in u32"),
                    max: u32::try_from(REWARD_SCRIP).expect("fits in u32"),
                    chance: 1.0,
                }],
            },
            (),
        );
        app.update();
        app.world_mut().write_message(Hit {
            source: attacker,
            target: enemy,
            damage: u16::MAX,
            contact: None,
        });
        app.update();

        let world = app.world();
        assert!(world.get::<Dead>(enemy).is_some());
        let loot = world.get::<CorpseLoot>(enemy).expect("corpse loot");
        assert!(loot.stacks.is_empty());
        assert_eq!(loot.scrip, REWARD_SCRIP);
        assert!(!loot.is_empty());
        assert!(
            world.get::<LootedCorpseFade>(enemy).is_none(),
            "scrip-only corpse must stay lootable and not start fading"
        );
        assert_eq!(
            world
                .get::<crate::trading::Scrip>(attacker)
                .expect("attacker scrip")
                .get(),
            5,
            "death must not credit scrip automatically"
        );
    }

    #[test]
    fn clan_loot_tables_can_yield_scrip_and_supplies_together() {
        let enemies = test_enemies();
        for archetype in [EnemyArchetype::ClanCaster, EnemyArchetype::ClanHunter] {
            let table = enemies
                .get(archetype.id())
                .expect("shipped clan archetype")
                .loot_table();
            assert!(
                table
                    .iter()
                    .any(|entry| matches!(entry.reward, LootReward::Scrip)),
                "{archetype:?} must include a scrip entry"
            );
            assert!(
                table
                    .iter()
                    .any(|entry| matches!(entry.reward, LootReward::Item(_))),
                "{archetype:?} must include supply entries"
            );
            let rolled = roll_loot_table(table, || 0.0);
            assert!(rolled.scrip > 0, "{archetype:?} must roll positive scrip");
            assert!(
                !rolled.stacks.is_empty(),
                "{archetype:?} must roll supplies alongside scrip"
            );
        }
    }

    #[test]
    fn shipped_catalog_conversion_and_enemy_deaths_match_expected_drops() {
        let enemies = test_enemies();
        for (archetype, expected_item) in [
            (EnemyArchetype::Worm, ItemKind::WormMeat),
            (
                EnemyArchetype::Centiworm,
                ItemKind::parse("centiworm_chitin").expect("centiworm_chitin"),
            ),
            (EnemyArchetype::Roach, ItemKind::RoachMeat),
            (EnemyArchetype::Hushcap, ItemKind::Mycelium),
        ] {
            let body = enemies
                .get(archetype.id())
                .expect("shipped creature")
                .body();
            assert_eq!(
                body.loot,
                vec![LootEntry {
                    reward: LootReward::Item(expected_item),
                    min: 1,
                    max: 1,
                    chance: 1.0,
                }]
            );

            let mut app = test_app();
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            let attacker = app.world_mut().spawn(Health::new(100.0)).id();
            let visuals = EnemyVisuals::test_stub(&roach::MODEL);
            let enemy = spawn_enemy(
                &mut app.world_mut().commands(),
                HitGlow,
                visuals.get(&roach::MODEL),
                Transform::IDENTITY,
                AreaId::NivalisBasin,
                EncounterClass::Disposable,
                body,
                (),
            );
            app.update();
            app.world_mut().write_message(Hit {
                source: attacker,
                target: enemy,
                damage: u16::MAX,
                contact: None,
            });
            app.update();

            let world = app.world();
            assert!(world.get::<Dead>(enemy).is_some());
            assert_eq!(
                world.get::<CorpseLoot>(enemy).expect("corpse loot").stacks,
                vec![Pickup {
                    item: expected_item,
                    quantity: 1,
                }]
            );
            assert!(world.get::<LootedCorpseFade>(enemy).is_none());
        }
        assert!(
            enemies
                .get(EnemyArchetype::Guard.id())
                .expect("shipped guard")
                .loot_table()
                .is_empty()
        );
    }

    #[test]
    fn zero_stack_death_produces_no_lootable_corpse_and_starts_fade() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let attacker = app.world_mut().spawn(Health::new(100.0)).id();
        let visuals = EnemyVisuals::test_stub(&roach::MODEL);
        let enemy = spawn_enemy(
            &mut app.world_mut().commands(),
            HitGlow,
            visuals.get(&roach::MODEL),
            Transform::IDENTITY,
            AreaId::NivalisBasin,
            EncounterClass::Disposable,
            EnemyBody {
                name: "Empty creature".into(),
                level: crate::level::Level::new(1).expect("valid level"),
                health: 10,
                experience: 10,
                loot: Vec::new(),
            },
            (),
        );
        app.update();
        app.world_mut().write_message(Hit {
            source: attacker,
            target: enemy,
            damage: u16::MAX,
            contact: None,
        });
        app.update();

        let world = app.world();
        assert!(world.get::<Dead>(enemy).is_some());
        assert!(
            world
                .get::<CorpseLoot>(enemy)
                .expect("corpse loot")
                .is_empty()
        );
        assert!(world.get::<LootedCorpseFade>(enemy).is_some());
    }

    #[test]
    fn hit_glow_is_lit_while_alive_and_hidden_once_dead() {
        let mut world = World::new();
        let mut reaction = HitReaction::new(1.0);
        reaction.remaining = 1.0;
        let enemy = world.spawn(reaction).id();
        let glow = world
            .spawn((
                ChildOf(enemy),
                HitGlow,
                PointLight {
                    intensity: 0.0,
                    ..default()
                },
                Visibility::Hidden,
                Transform::default(),
            ))
            .id();

        world
            .run_system_once(light_hits)
            .expect("light a fresh reaction");
        assert_eq!(
            world.get::<Visibility>(glow),
            Some(&Visibility::Inherited),
            "a reacting enemy's hit glow must be visible"
        );
        assert!(
            world.get::<PointLight>(glow).expect("hit glow").intensity > 0.0,
            "a reacting enemy's hit glow must be lit"
        );

        world.entity_mut(enemy).insert(Dead);
        world
            .run_system_once(light_hits)
            .expect("hide the glow on death");
        assert_eq!(
            world.get::<Visibility>(glow),
            Some(&Visibility::Hidden),
            "a dead enemy's hit glow must be hidden"
        );
        assert_eq!(
            world.get::<PointLight>(glow).expect("hit glow").intensity,
            0.0,
            "a dead enemy's hit glow must be dark"
        );
    }

    const STEP_MS: u64 = 20;

    fn slow_app(catalog: Statuses) -> App {
        let mut app = test_app_builder();
        app.add_plugins(StatusesPlugin)
            .insert_resource(Time::<Fixed>::from_duration(Duration::from_millis(STEP_MS)))
            .insert_resource(catalog);
        finish_app(&mut app, 0);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        spawn_static_floor(&mut app);
        app
    }

    fn step_ticks(seconds: f64) -> u64 {
        let millis = Duration::from_secs_f64(seconds).as_millis();
        u64::try_from(millis / u128::from(STEP_MS)).expect("test step count fits in u64")
    }

    fn step_seconds(app: &mut App, seconds: f64) {
        for _ in 0..step_ticks(seconds) {
            app.update();
        }
    }

    fn step_until(app: &mut App, bound_s: f64, mut done: impl FnMut(&App) -> bool) -> bool {
        for _ in 0..step_ticks(bound_s) {
            if done(app) {
                return true;
            }
            app.update();
        }
        done(app)
    }

    fn equipped(item: ItemKind) -> Equipment {
        let mut equipment = Equipment::default();
        let mut bag = Inventory::default();
        assert!(bag.add(item, 1, test_items()), "fixture weapon must fit");
        equipment
            .equip(&mut bag, item, 10, 5, test_items())
            .expect("fixture weapon must equip");
        equipment
    }

    fn attacker(app: &mut App, item: Option<ItemKind>) -> Entity {
        let equipment = item.map_or_else(Equipment::default, equipped);
        // The swing stands in for the strike that produced the test hits:
        // routing reads facts from the attacker's in-progress swing.
        let mut swings = WeaponAttack::default();
        match item {
            Some(_) => {
                swings.begin(Hand::Main, &equipment, test_items(), None, false);
            }
            None => {
                swings.begin_fist(Hand::Main, &equipment);
            }
        }
        app.world_mut()
            .spawn((
                Health::new(100.0),
                StatusProfile::new(
                    ActorKind::Player,
                    [
                        ActorCapability::Movement,
                        ActorCapability::Casting,
                        ActorCapability::MeleeAttack,
                        ActorCapability::RangedAttack,
                    ],
                ),
                ActorStatuses::default(),
                equipment,
                swings,
            ))
            .id()
    }

    fn walker(
        app: &mut App,
        kind: ActorKind,
        capabilities: &[ActorCapability],
        enemy: bool,
        lane_z: f32,
        speed: f32,
    ) -> Entity {
        let mut movement = GroundMovement::new(speed, PLAYER_GROUND_OFFSET);
        movement.destination = Some(Vec3::new(8.0, PLAYER_GROUND_OFFSET, lane_z));
        let mut actor = app.world_mut().spawn((
            Health::new(1_000.0),
            StatusProfile::new(kind, capabilities.iter().copied()),
            ActorStatuses::default(),
            Transform::from_xyz(-8.0, PLAYER_GROUND_OFFSET, lane_z),
            Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
            RigidBody::Kinematic,
            CustomPositionIntegration,
            movement,
        ));
        if enemy {
            actor.insert(Enemy);
        } else {
            actor.insert(crate::npc_flight::FleeState::civilian());
        }
        actor.id()
    }

    fn strike(app: &mut App, source: Entity, target: Entity, damage: u16) {
        app.world_mut().write_message(Hit {
            source,
            target,
            damage,
            contact: None,
        });
        app.update();
    }

    fn x_of(app: &App, entity: Entity) -> f32 {
        app.world()
            .get::<Transform>(entity)
            .expect("walker has a transform")
            .translation
            .x
    }

    fn travel_both(app: &mut App, seconds: f64, first: Entity, second: Entity) -> (f32, f32) {
        let first_start = x_of(app, first);
        let second_start = x_of(app, second);
        step_seconds(app, seconds);
        (
            x_of(app, first) - first_start,
            x_of(app, second) - second_start,
        )
    }

    fn statuses_of(app: &App, entity: Entity) -> &ActorStatuses {
        app.world()
            .get::<ActorStatuses>(entity)
            .expect("walker carries statuses")
    }

    fn assert_travel_ratio(phase: &str, slowed: f32, ordinary: f32, expected_factor: f64) {
        assert!(ordinary > 0.0, "{phase}: ordinary walker must move");
        let ratio = f64::from(slowed / ordinary);
        assert!(
            (ratio - expected_factor).abs() < 0.08,
            "{phase}: travel ratio {ratio:.2} must track factor {expected_factor:.2}"
        );
    }

    fn slow_fixture() -> (Statuses, f64, f64, f64) {
        let catalog = test_statuses().clone();
        let definition = catalog
            .get(ContentId::new("timed_movement_slow"))
            .expect("shipped slow definition");
        let group = catalog
            .group(definition.group)
            .expect("slow references its group");
        let amount = f64::from(definition.strength.amount);
        let cap = f64::from(group.max_magnitude);
        assert!(
            amount * 2.0 > cap,
            "fixture needs two grants to exceed the group cap"
        );
        let single = 1.0 - amount / 100.0;
        let capped = 1.0 - cap / 100.0;
        let duration = f64::from(
            definition
                .duration_s
                .expect("timed slow carries a duration"),
        );
        (catalog, single, capped, duration)
    }

    #[test]
    fn a_power_hit_grants_only_its_own_status_even_mid_swing() {
        for (power, expected) in [
            ("rime_bolt", Some("rime_bolt_slow")),
            ("crystal_bolt", None),
        ] {
            let (catalog, ..) = slow_fixture();
            let mut app = slow_app(catalog);
            app.insert_resource(crate::content::test_powers().clone());
            let source = attacker(&mut app, Some(ItemKind::FieldSpear));
            let victim = walker(
                &mut app,
                ActorKind::Enemy,
                &[ActorCapability::Movement],
                true,
                0.0,
                1.0,
            );
            app.world_mut().write_message(crate::combat::PowerHit {
                hit: Hit {
                    source,
                    target: victim,
                    damage: 5,
                    contact: None,
                },
                power: ContentId::new(power),
            });
            app.update();
            let health = app.world().get::<Health>(victim).expect("victim health");
            assert!(health.current() < health.maximum(), "{power} landed");
            let granted: Vec<ContentId> = statuses_of(&app, victim)
                .instances()
                .iter()
                .map(|status| status.key.effect_id)
                .collect();
            let expected: Vec<ContentId> = expected.into_iter().map(ContentId::new).collect();
            assert_eq!(granted, expected, "{power}");
        }
    }

    #[test]
    fn effective_ground_speed_floors_slows_without_lifting_restrictions() {
        let min = MIN_GROUND_SPEED_MPS;
        let flat_min = f64::from(min);
        let cases = [
            (0.0, 0.5, 0.0, 0.0),
            (4.0 * min, 1.0, 0.0, 4.0 * min),
            (4.0 * min, 0.05, 0.0, min),
            (4.0 * min, 0.5, 0.0, 2.0 * min),
            (0.6 * min, 0.5, 0.0, 0.3 * min),
            (6.0 * min, 2.0, 0.0, 12.0 * min),
            (4.0 * min, 1.0, -3.0 * flat_min, min),
            (4.0 * min, 1.0, -flat_min, 3.0 * min),
            (0.6 * min, 1.0, -flat_min, 0.0),
        ];
        for (baseline, factor, flat, expected) in cases {
            let got = effective_ground_speed(baseline, factor, flat);
            assert!(
                (got - expected).abs() < 1e-6,
                "baseline {baseline} factor {factor} flat {flat}: expected {expected}, got {got}"
            );
        }
    }

    #[test]
    fn two_attackers_slow_an_npc_to_the_cap_then_recover_at_each_deadline() {
        let (catalog, single, capped, duration) = slow_fixture();
        let mut app = slow_app(catalog.clone());
        let caps = [ActorCapability::Movement];
        let npc = walker(&mut app, ActorKind::Npc, &caps, false, 0.0, 1.0);
        let control = walker(&mut app, ActorKind::Npc, &caps, false, 3.0, 1.0);
        let first = attacker(&mut app, Some(ItemKind::FieldSpear));
        let second = attacker(&mut app, Some(ItemKind::FieldSpear));
        let third = attacker(&mut app, Some(ItemKind::FieldSpear));

        strike(&mut app, first, npc, 1);
        assert_eq!(statuses_of(&app, npc).instances().len(), 1);
        assert!((statuses_of(&app, npc).movement_adjustment(&catalog).0 - single).abs() < 1e-9);
        let (slowed, ordinary) = travel_both(&mut app, 1.0, npc, control);
        assert_travel_ratio("single slow", slowed, ordinary, single);

        // The same source again while cooling down neither stacks nor refreshes.
        strike(&mut app, first, npc, 1);
        assert_eq!(statuses_of(&app, npc).instances().len(), 1);
        let remaining = statuses_of(&app, npc).instances()[0]
            .remaining_s
            .expect("timed slow deadline");
        assert!(
            remaining < duration - 0.5,
            "repeat during cooldown must not refresh: {remaining}"
        );

        step_seconds(&mut app, 1.0);
        strike(&mut app, second, npc, 1);
        assert_eq!(statuses_of(&app, npc).instances().len(), 2);
        let evaluation =
            statuses_of(&app, npc).evaluate_quantity(&catalog, StatusQuantity::MovementSpeed);
        assert!(
            (evaluation.factor - capped).abs() < 1e-9,
            "group cap must bind two grants: {:?}",
            evaluation.factor
        );

        // A third source at capacity gains no entry and starts no cooldown.
        strike(&mut app, third, npc, 1);
        assert_eq!(statuses_of(&app, npc).instances().len(), 2);
        assert!(
            statuses_of(&app, npc)
                .cooldowns()
                .keys()
                .all(|key| key.source_actor != third),
            "capacity rejection must start no cooldown"
        );

        let (slowed, ordinary) = travel_both(&mut app, 1.0, npc, control);
        assert_travel_ratio("capped", slowed, ordinary, capped);

        assert!(
            step_until(&mut app, duration + 2.0, |app| {
                statuses_of(app, npc).instances().len() == 1
            }),
            "first slow must expire at its deadline"
        );
        let (slowed, ordinary) = travel_both(&mut app, 1.0, npc, control);
        assert_travel_ratio("partial recovery", slowed, ordinary, single);

        assert!(
            step_until(&mut app, duration + 2.0, |app| {
                statuses_of(app, npc).instances().is_empty()
            }),
            "second slow must expire at its later deadline"
        );
        let (slowed, ordinary) = travel_both(&mut app, 1.0, npc, control);
        assert_travel_ratio("full recovery", slowed, ordinary, 1.0);
    }

    #[test]
    fn rejected_ineligible_and_ranged_hits_produce_no_slow() {
        let cases: Vec<(
            &str,
            Option<ItemKind>,
            u16,
            Vec<ActorCapability>,
            bool,
            usize,
        )> = vec![
            (
                "zero damage",
                Some(ItemKind::FieldSpear),
                0,
                vec![ActorCapability::Movement],
                false,
                0,
            ),
            (
                "ranged musket",
                Some(ItemKind::MethaneMusket),
                1,
                vec![ActorCapability::Movement],
                false,
                1,
            ),
            (
                "unarmed",
                None,
                1,
                vec![ActorCapability::Movement],
                false,
                1,
            ),
            (
                "no movement capability",
                Some(ItemKind::FieldSpear),
                1,
                vec![],
                false,
                1,
            ),
            (
                "defeated victim",
                Some(ItemKind::FieldSpear),
                1,
                vec![ActorCapability::Movement],
                true,
                0,
            ),
        ];
        for (name, item, damage, capabilities, lethal_first, expected_confirmed) in cases {
            let (catalog, ..) = slow_fixture();
            let mut app = slow_app(catalog);
            let victim = walker(&mut app, ActorKind::Npc, &capabilities, false, 0.0, 1.0);
            let control = walker(
                &mut app,
                ActorKind::Npc,
                &[ActorCapability::Movement],
                false,
                3.0,
                1.0,
            );
            if lethal_first {
                let bare = attacker(&mut app, None);
                strike(&mut app, bare, victim, 2_000);
                assert!(
                    app.world().get::<Dead>(victim).is_some(),
                    "{name}: setup must defeat the victim"
                );
            }
            let source = attacker(&mut app, item);
            let mut cursor = app
                .world()
                .resource::<Messages<ConfirmedHit>>()
                .get_cursor_current();
            strike(&mut app, source, victim, damage);
            let confirmed = cursor
                .read(app.world().resource::<Messages<ConfirmedHit>>())
                .count();
            assert_eq!(confirmed, expected_confirmed, "{name}: confirmed hits");
            assert!(
                statuses_of(&app, victim).instances().is_empty(),
                "{name}: no slow must be admitted"
            );
            let (victim_delta, control_delta) = travel_both(&mut app, 1.0, victim, control);
            if lethal_first {
                assert!(
                    victim_delta.abs() < 1e-6,
                    "{name}: defeated victim must stay put"
                );
            } else {
                assert_travel_ratio(name, victim_delta, control_delta, 1.0);
            }
        }
    }

    #[test]
    fn ground_enemy_slows_independently_of_a_neighbouring_npc() {
        let (catalog, single, .., duration) = slow_fixture();
        let mut app = slow_app(catalog.clone());
        let caps = [ActorCapability::Movement];
        let enemy = walker(&mut app, ActorKind::Enemy, &caps, true, 0.0, 1.0);
        let npc = walker(&mut app, ActorKind::Npc, &caps, false, 3.0, 1.0);
        let first = attacker(&mut app, Some(ItemKind::FieldSpear));
        let second = attacker(&mut app, Some(ItemKind::FieldSpear));

        strike(&mut app, first, enemy, 1);
        assert_eq!(statuses_of(&app, enemy).instances().len(), 1);
        assert!(statuses_of(&app, npc).instances().is_empty());
        let (enemy_delta, npc_delta) = travel_both(&mut app, 1.0, enemy, npc);
        assert_travel_ratio("enemy slowed", enemy_delta, npc_delta, single);

        assert!(
            step_until(&mut app, duration + 2.0, |app| {
                statuses_of(app, enemy).instances().is_empty()
            }),
            "enemy slow must expire on its own clock"
        );
        strike(&mut app, second, npc, 1);
        assert_eq!(statuses_of(&app, npc).instances().len(), 1);
        assert!(statuses_of(&app, enemy).instances().is_empty());
        let (enemy_delta, npc_delta) = travel_both(&mut app, 1.0, enemy, npc);
        assert_travel_ratio("npc slowed", npc_delta, enemy_delta, single);
    }

    #[test]
    fn pistol_hit_with_a_melee_weapon_in_hand_produces_no_slow() {
        // Regression: hit facts must come from the swing that struck, never
        // from whatever melee weapon happens to be equipped.
        let (catalog, ..) = slow_fixture();
        let mut app = slow_app(catalog.clone());
        let caps = [ActorCapability::Movement];
        let victim = walker(&mut app, ActorKind::Npc, &caps, false, 0.0, 1.0);
        let mut equipment = Equipment::default();
        let mut bag = Inventory::default();
        assert!(
            bag.add(ItemKind::Shortsword, 1, test_items())
                && bag.add(ItemKind::ScatterPistol, 1, test_items())
        );
        equipment
            .equip(&mut bag, ItemKind::Shortsword, 10, 5, test_items())
            .expect("main-hand melee must equip");
        equipment
            .equip(&mut bag, ItemKind::ScatterPistol, 10, 5, test_items())
            .expect("off-hand pistol must equip");
        let shooter = app
            .world_mut()
            .spawn((
                Health::new(100.0),
                StatusProfile::new(ActorKind::Player, caps),
                ActorStatuses::default(),
                equipment,
                WeaponAttack::default(),
            ))
            .id();
        strike(&mut app, shooter, victim, 1);
        assert!(
            statuses_of(&app, victim).instances().is_empty(),
            "a pistol hit must not borrow the equipped melee weapon's facts"
        );
        assert!((statuses_of(&app, victim).movement_adjustment(&catalog).0 - 1.0).abs() < 1e-9);
    }

    #[test]
    #[ignore = "measurement harness for #1170 comparing melee sight work; run with --features workload-counters -- --ignored --nocapture"]
    fn measure_melee_sight_work() {
        use crate::workload::{Counter, record, take};
        use std::time::Instant;
        use strum::VariantArray as _;

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((Player::default(), Transform::from_xyz(0.0, 0.9, 0.0)));
        let bite = melee(EnemyArchetype::Worm, GROUND_OFFSET).bite;
        let mut z = 0.0_f32;
        for _ in 0..5 {
            let mut x = 3.0_f32;
            for _ in 0..10 {
                let position = Vec3::new(x, 0.9, z);
                world.spawn((
                    MeleePursuit::new(Transform::from_translation(position + Vec3::X * 20.0), bite),
                    GroundMovement::new(2.0, 1.0),
                    Transform::from_translation(position),
                ));
                x += 0.3;
            }
            z += 0.3;
        }
        world.flush();
        record(true);
        for _ in 0..10 {
            app.world_mut()
                .run_system_once(plan_actions)
                .expect("melee planning runs");
        }
        record(false);
        let counts = take();
        let get = |counter: Counter| {
            counts[Counter::VARIANTS
                .iter()
                .position(|known| *known == counter)
                .expect("counter exists")]
        };
        eprintln!(
            "melee line probes/plan={} ground probes/plan={}",
            get(Counter::LineProbes) / 10,
            get(Counter::GroundProbes) / 10
        );
        let start = Instant::now();
        for _ in 0..200 {
            app.world_mut()
                .run_system_once(plan_actions)
                .expect("melee planning runs");
        }
        eprintln!("melee plan per call={:?}", start.elapsed() / 200);
    }

    #[cfg(feature = "workload-counters")]
    #[test]
    fn sight_ray_runs_only_when_leash_or_search_can_use_it() {
        use crate::workload::{Counter, record, take};
        use strum::VariantArray as _;

        struct SightRow {
            phase: MeleePhase,
            player_x: f32,
            sight_range: f32,
            leash_radius: f32,
            bite_range: f32,
            expected_probes: u64,
            expected_phase: MeleePhase,
        }

        let rows = [
            // Player beyond the leash and no search pending: the ray
            // could not change reacquisition or the search fallback.
            SightRow {
                phase: MeleePhase::Returning,
                player_x: 8.0,
                sight_range: 20.0,
                leash_radius: 5.0,
                bite_range: 1.5,
                expected_probes: 0,
                expected_phase: MeleePhase::Waiting,
            },
            // Searching while beyond the leash: the fallback gates on
            // sight, so the ray still runs and clear sight ends the search.
            SightRow {
                phase: MeleePhase::Searching {
                    last_seen: Vec3::new(8.0, 0.9, 0.0),
                    remaining: 2.0,
                },
                player_x: 8.0,
                sight_range: 20.0,
                leash_radius: 5.0,
                bite_range: 1.5,
                expected_probes: 1,
                expected_phase: MeleePhase::Waiting,
            },
            // Both leashes satisfied inside bite range: sight reacquires
            // and the approach enters windup with exactly that one ray.
            SightRow {
                phase: MeleePhase::Waiting,
                player_x: 3.0,
                sight_range: 20.0,
                leash_radius: 10.0,
                bite_range: 4.0,
                expected_probes: 1,
                expected_phase: MeleePhase::Windup(1.0),
            },
            // Outside sight range the ray never ran, as before.
            SightRow {
                phase: MeleePhase::Waiting,
                player_x: 25.0,
                sight_range: 20.0,
                leash_radius: 30.0,
                bite_range: 1.5,
                expected_probes: 0,
                expected_phase: MeleePhase::Waiting,
            },
        ];

        for row in rows {
            let mut app = test_app();
            let world = app.world_mut();
            world.spawn((
                Player::default(),
                Transform::from_xyz(row.player_x, 0.9, 0.0),
            ));
            let enemy = world
                .spawn((
                    MeleePursuit::with_profile(
                        Transform::from_xyz(0.0, 0.9, 0.0),
                        Bite {
                            range: row.bite_range,
                            windup: 1.0,
                            recovery: 1.0,
                            damage: 10,
                        },
                        MeleeProfile {
                            sight_range: row.sight_range,
                            leash_radius: row.leash_radius,
                            attack_origin: DEFAULT_ATTACK_ORIGIN,
                            chamber: None,
                            turn_speed: 3.0,
                        },
                    ),
                    GroundMovement::new(2.0, 1.0),
                    Transform::from_xyz(0.0, 0.9, 0.0),
                ))
                .id();
            world
                .get_mut::<MeleePursuit>(enemy)
                .expect("enemy pursuit")
                .phase = row.phase;
            world.flush();
            record(true);
            world
                .run_system_once(plan_actions)
                .expect("melee planning runs");
            record(false);
            let counts = take();
            let probes = counts[Counter::VARIANTS
                .iter()
                .position(|known| *known == Counter::LineProbes)
                .expect("counter exists")];
            assert_eq!(
                probes, row.expected_probes,
                "sight probes for phase {:?} at player x={}",
                row.phase, row.player_x
            );
            assert_eq!(
                world
                    .get::<MeleePursuit>(enemy)
                    .expect("enemy pursuit")
                    .phase,
                row.expected_phase,
                "phase after planning for {:?}",
                row.phase
            );
        }
    }

    #[test]
    fn melee_sight_loss_reacquisition_and_blocked_windup() {
        let mut app = test_app();
        let world = app.world_mut();
        let player = world
            .spawn((Player::default(), Transform::from_xyz(0.0, 0.9, 3.0)))
            .id();
        let enemy = world
            .spawn((
                MeleePursuit::with_profile(
                    Transform::from_xyz(0.0, 0.9, 0.0),
                    Bite {
                        range: 1.5,
                        windup: 0.5,
                        recovery: 0.5,
                        damage: 10,
                    },
                    MeleeProfile {
                        sight_range: 12.0,
                        leash_radius: 10.0,
                        attack_origin: DEFAULT_ATTACK_ORIGIN,
                        chamber: None,
                        turn_speed: 3.0,
                    },
                ),
                GroundMovement::new(2.0, 1.0),
                Transform::from_xyz(0.0, 0.9, 0.0),
            ))
            .id();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let phase_of = |app: &App| {
            app.world()
                .get::<MeleePursuit>(enemy)
                .expect("enemy pursuit")
                .phase
        };

        assert!(
            step_until(&mut app, 2.0, |app| phase_of(app) == MeleePhase::Pursuing),
            "a clear sight line pursues the player"
        );

        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(3.0, 3.0, 0.2),
                Transform::from_xyz(0.0, 0.9, 1.5),
            ))
            .id();
        step_seconds(&mut app, 1.0);
        assert_eq!(
            phase_of(&app),
            MeleePhase::Waiting,
            "blocking sight drops pursuit while the wall stands"
        );
        assert!(
            app.world()
                .get::<MeleePursuit>(enemy)
                .expect("enemy pursuit")
                .last_seen
                .is_none(),
            "lost sight clears the last seen position (no ReturnPath here, so search gives up)"
        );

        app.world_mut().despawn(wall);
        assert!(
            step_until(&mut app, 2.0, |app| phase_of(app) == MeleePhase::Pursuing),
            "clearing the sight line reacquires the player"
        );

        // A wall between jaw and player blocks the completing windup:
        // no hit is written, and the strike goes to recovery.
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player position")
            .translation = Vec3::new(0.0, 0.9, 1.2);
        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(1.0, 2.0, 0.2),
                Transform::from_xyz(0.0, 0.9, 0.7),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let mut attacks = app.world().resource::<Messages<Hit>>().get_cursor_current();
        app.world_mut()
            .get_mut::<MeleePursuit>(enemy)
            .expect("enemy pursuit")
            .phase = MeleePhase::Windup(0.001);
        let mut blocked_hits = 0;
        for _ in 0..10 {
            app.update();
            blocked_hits += attacks
                .read(app.world().resource::<Messages<Hit>>())
                .filter(|hit| hit.source == enemy && hit.target == player)
                .count();
        }
        assert_eq!(blocked_hits, 0, "a blocked windup writes no hit");
        assert!(
            matches!(phase_of(&app), MeleePhase::Recovery(_)),
            "the blocked strike still completes into recovery"
        );

        app.world_mut().despawn(wall);
        for _ in 0..3 {
            app.update();
        }
        let mut attacks = app.world().resource::<Messages<Hit>>().get_cursor_current();
        app.world_mut()
            .get_mut::<MeleePursuit>(enemy)
            .expect("enemy pursuit")
            .phase = MeleePhase::Windup(0.001);
        let mut landed = false;
        for _ in 0..10 {
            app.update();
            landed |= attacks
                .read(app.world().resource::<Messages<Hit>>())
                .any(|hit| hit.source == enemy && hit.target == player);
        }
        assert!(
            landed,
            "the same completing windup hits once the wall is gone"
        );
    }
}
