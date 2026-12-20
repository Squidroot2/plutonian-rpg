use super::super::{
    Dodge, MovementInput, MovementTuning, Pace,
    movement::{DODGE_ANIMATION_BLEND, LOCOMOTION_ANIMATION_BLEND, RUN_SPEED, WALK_SPEED},
};
use crate::{
    combat_feedback::DeathAnimation,
    content::Items,
    equipment::{
        Equipment, HOLSTER_ROOT_BONE, LEFT_SWORD_GRIP, MUSKET_GRIP, RIGHT_SWORD_GRIP, SPINE_BONE,
        WeaponKind,
    },
    player::{Petting, Player},
    powers::CastCycle,
    ranged::{Aiming, RangedCycle, effective_aim_speed_mps},
    skills::{SkillContext, SkillModifiers},
    weapon::{Hand, WeaponAttack, WeaponStance, hands_empty},
};
use az::CheckedAs;
use bevy::{animation::AnimationTargetId, prelude::*, world_serialization::WorldInstanceReady};
use std::time::Duration;

use super::ranged_pose::{self, RangedCarry, RangedPose};

#[derive(Component)]
pub(crate) enum ActorVisual {
    Player,
    Npc,
}

/// The locomotion pose requested by NPC movement or scripted travel.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum NpcGait {
    #[default]
    Idle,
    Walk(f32),
    Run(f32),
}

impl NpcGait {
    fn playback(self) -> (Gait, f32) {
        match self {
            Self::Idle => (Gait::Idle, 1.0),
            Self::Walk(speed) => (Gait::Walk, speed / WALK_SPEED),
            Self::Run(speed) => (Gait::Run, speed / RUN_SPEED),
        }
    }
}

#[derive(Component)]
pub(crate) struct AnimatedActor {
    owner: Entity,
    current: Option<BasePose>,
    ranged_nodes: [Option<AnimationNodeIndex>; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BasePose {
    Clip(usize),
    Ranged(RangedCarry, Gait),
}

impl BasePose {
    fn same_locomotion_set(self, other: Self) -> bool {
        match (self, other) {
            (Self::Clip(a), Self::Clip(b)) => locomotion_set(a) == locomotion_set(b),
            (Self::Ranged(a, _), Self::Ranged(b, _)) => a == b,
            _ => false,
        }
    }
}

/// The attack clips a profile plays.
#[derive(Clone, Copy)]
pub(crate) enum AttackClips {
    /// Ranged profiles never swing.
    None,
    /// One clip drives the main-hand swing.
    Shared(usize),
    /// One clip per hand, main then off.
    PerHand([usize; 2]),
}

/// Where one weapon profile's clips sit in [`CLIPS`], and which grip carries
/// its worn model. A new profile is an entry here plus its clips.
pub(crate) struct ProfileClips {
    pub(crate) profile: WeaponKind,
    /// First clip of the profile's [`LOCOMOTION_LEN`]-clip carry block, when
    /// it has one; ranged carries are layered by `ranged_pose` instead.
    locomotion: Option<usize>,
    attack: AttackClips,
    /// The profile whose authored grip socket mounts the worn model.
    pub(crate) grip: WeaponKind,
}

impl ProfileClips {
    pub(crate) fn locomotion_start(&self) -> Option<usize> {
        self.locomotion
    }

    pub(crate) fn locomotion(&self) -> Option<std::ops::Range<usize>> {
        self.locomotion.map(|start| start..start + LOCOMOTION_LEN)
    }

    pub(crate) fn attack(&self) -> AttackClips {
        self.attack
    }

    pub(crate) fn attack_clips(&self) -> &[usize] {
        match &self.attack {
            AttackClips::None => &[],
            AttackClips::Shared(clip) => std::slice::from_ref(clip),
            AttackClips::PerHand(clips) => clips,
        }
    }
}

pub(crate) const PROFILE_CLIPS: [ProfileClips; 5] = [
    ProfileClips {
        profile: WeaponKind::Spear,
        locomotion: Some(SPEAR_LOCOMOTION_START),
        attack: AttackClips::Shared(SPEAR_THRUST_CLIP),
        grip: WeaponKind::Spear,
    },
    ProfileClips {
        profile: WeaponKind::Staff,
        locomotion: Some(STAFF_LOCOMOTION_START),
        attack: AttackClips::Shared(STAFF_SWEEP_CLIP),
        grip: WeaponKind::Spear,
    },
    ProfileClips {
        profile: WeaponKind::Shortsword,
        locomotion: Some(SWORD_LOCOMOTION_START),
        attack: AttackClips::PerHand(SWORD_SLASH_CLIPS),
        grip: WeaponKind::Shortsword,
    },
    ProfileClips {
        profile: WeaponKind::Musket,
        locomotion: None,
        attack: AttackClips::None,
        grip: WeaponKind::Musket,
    },
    ProfileClips {
        profile: WeaponKind::Pistol,
        locomotion: None,
        attack: AttackClips::None,
        grip: WeaponKind::Pistol,
    },
];

pub(crate) fn profile_clips(profile: WeaponKind) -> &'static ProfileClips {
    PROFILE_CLIPS
        .iter()
        .find(|clips| clips.profile == profile)
        .expect("every weapon profile declares its clip layout")
}

/// The grip profile whose socket mounts this weapon's worn model.
pub(crate) fn grip_profile(profile: WeaponKind) -> WeaponKind {
    profile_clips(profile).grip
}

/// Groups clips that agree on arm ownership, so playback may blend within a
/// group but never across groups. Derived from [`PROFILE_CLIPS`]: each
/// carry block is a group, the unarmed block is group zero, and every other
/// clip, including each attack clip, stands alone.
fn locomotion_set(clip: usize) -> usize {
    if clip < LOCOMOTION_LEN {
        return 0;
    }
    if (FIST_LOCOMOTION_START..FIST_LOCOMOTION_START + LOCOMOTION_LEN).contains(&clip) {
        return FIST_LOCOMOTION_START;
    }
    PROFILE_CLIPS
        .iter()
        .filter_map(ProfileClips::locomotion)
        .find(|block| block.contains(&clip))
        .map_or(clip, |block| block.start)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gait {
    Idle,
    Walk,
    Run,
    Jump,
    WalkBack,
    StrafeLeft,
    StrafeRight,
    WalkForwardLeft,
    WalkForwardRight,
    WalkBackLeft,
    WalkBackRight,
}

impl From<Gait> for usize {
    fn from(gait: Gait) -> Self {
        match gait {
            Gait::Idle => 0,
            Gait::Walk => 1,
            Gait::Run => 2,
            Gait::Jump => 3,
            Gait::WalkBack => 4,
            Gait::StrafeLeft => 5,
            Gait::StrafeRight => 6,
            Gait::WalkForwardLeft => 7,
            Gait::WalkForwardRight => 8,
            Gait::WalkBackLeft => 9,
            Gait::WalkBackRight => 10,
        }
    }
}

impl Gait {
    pub(crate) fn for_player(player: &Player, face_travel: bool) -> Self {
        if !player.grounded {
            return Self::Jump;
        }
        if face_travel {
            return if player.movement_direction == Vec2::ZERO {
                Self::Idle
            } else if player.pace == Pace::Walk {
                Self::Walk
            } else {
                Self::Run
            };
        }
        // The normalized keyboard axes are each zero, ±1, or ±1/√2.
        match (
            player
                .movement_direction
                .x
                .round()
                .checked_as::<i8>()
                .expect("normalized movement x rounds to -1, 0, or 1"),
            player
                .movement_direction
                .y
                .round()
                .checked_as::<i8>()
                .expect("normalized movement y rounds to -1, 0, or 1"),
        ) {
            (0, 1) if player.pace != Pace::Walk => Self::Run,
            (0, 1) => Self::Walk,
            (0, -1) => Self::WalkBack,
            (-1, 0) => Self::StrafeLeft,
            (1, 0) => Self::StrafeRight,
            (-1, 1) => Self::WalkForwardLeft,
            (1, 1) => Self::WalkForwardRight,
            (-1, -1) => Self::WalkBackLeft,
            (1, -1) => Self::WalkBackRight,
            _ => Self::Idle,
        }
    }

    pub(crate) fn playback_speed(
        self,
        pace: Pace,
        aiming: bool,
        blocking: bool,
        aim_speed_mps: f32,
    ) -> f32 {
        self.playback_speed_at(pace.speed(), aiming, blocking, aim_speed_mps)
    }

    /// Playback for a gait moving at `pace_speed`, so a developer tuning
    /// trial keeps its gait cadence matched to its ground speed. Blocking
    /// keeps its shipped dedicated speed, while aiming uses the caller's
    /// effective aim speed so gait cadence matches slowed aim movement.
    pub(crate) fn playback_speed_at(
        self,
        pace_speed: f32,
        aiming: bool,
        blocking: bool,
        aim_speed_mps: f32,
    ) -> f32 {
        match self {
            Self::Idle | Self::Jump => 1.0,
            _ if blocking => crate::blocking::BLOCK_SPEED_MPS / WALK_SPEED,
            _ if aiming => aim_speed_mps / WALK_SPEED,
            Self::Run => pace_speed / RUN_SPEED,
            _ => pace_speed / WALK_SPEED,
        }
    }
}

/// Clips in one locomotion block, in `Gait` order.
pub(super) const LOCOMOTION_LEN: usize = 11;
const SPEAR_LOCOMOTION_START: usize = LOCOMOTION_LEN;
pub(super) const SWORD_LOCOMOTION_START: usize = LOCOMOTION_LEN * 2;
const SPEAR_THRUST_CLIP: usize = LOCOMOTION_LEN * 3;
const SWORD_MAIN_SLASH_CLIP: usize = SPEAR_THRUST_CLIP + 1;
const SWORD_OFF_SLASH_CLIP: usize = SWORD_MAIN_SLASH_CLIP + 1;
pub(crate) const SWORD_SLASH_CLIPS: [usize; 2] = [SWORD_MAIN_SLASH_CLIP, SWORD_OFF_SLASH_CLIP];
pub(crate) const ACTOR_DEATH_CLIP: usize = SWORD_OFF_SLASH_CLIP + 1;
pub(crate) const MUSKET_IDLE_CLIP: usize = ACTOR_DEATH_CLIP + 1;
pub(crate) const MUSKET_AIM_CLIP: usize = MUSKET_IDLE_CLIP + 1;
pub(crate) const MUSKET_FIRE_CLIP: usize = MUSKET_AIM_CLIP + 1;
pub(crate) const MUSKET_RELOAD_CLIP: usize = MUSKET_FIRE_CLIP + 1;
pub(crate) const PISTOL_IDLE_CLIP: usize = MUSKET_RELOAD_CLIP + 1;
pub(crate) const PISTOL_MAIN_AIM_CLIP: usize = PISTOL_IDLE_CLIP + 1;
pub(crate) const PISTOL_OFF_AIM_CLIP: usize = PISTOL_MAIN_AIM_CLIP + 1;
pub(crate) const PISTOL_MAIN_FIRE_CLIP: usize = PISTOL_OFF_AIM_CLIP + 1;
pub(crate) const PISTOL_OFF_FIRE_CLIP: usize = PISTOL_MAIN_FIRE_CLIP + 1;
pub(crate) const PISTOL_MAIN_RELOAD_CLIP: usize = PISTOL_OFF_FIRE_CLIP + 1;
pub(crate) const PISTOL_OFF_RELOAD_CLIP: usize = PISTOL_MAIN_RELOAD_CLIP + 1;
pub(crate) const SHIELD_RAISE_CLIP: usize = PISTOL_OFF_RELOAD_CLIP + 1;
pub(crate) const SHIELD_LOWER_CLIP: usize = SHIELD_RAISE_CLIP + 1;
pub(crate) const SHIELD_BLOCK_IDLE_CLIP: usize = SHIELD_LOWER_CLIP + 1;
pub(crate) const POWER_CAST_CLIP: usize = SHIELD_BLOCK_IDLE_CLIP + 1;
const STAFF_LOCOMOTION_START: usize = POWER_CAST_CLIP + 1;
const STAFF_SWEEP_CLIP: usize = STAFF_LOCOMOTION_START + LOCOMOTION_LEN;
const FIST_LOCOMOTION_START: usize = STAFF_SWEEP_CLIP + 1;
const FIST_MAIN_PUNCH_CLIP: usize = FIST_LOCOMOTION_START + LOCOMOTION_LEN;
const FIST_OFF_PUNCH_CLIP: usize = FIST_MAIN_PUNCH_CLIP + 1;
pub(crate) const FIST_PUNCH_CLIPS: [usize; 2] = [FIST_MAIN_PUNCH_CLIP, FIST_OFF_PUNCH_CLIP];
pub(crate) const PET_VELLIK_CLIP: usize = FIST_OFF_PUNCH_CLIP + 1;
pub(crate) const POWER_CAST_DURATION_S: f32 = 1.0;

/// Shared timing and Vellik-relative staging contract for the `PetVellik` action.
/// Both `src/asset_check` and runtime petting playback/reaction (#771) read this
/// data so validation and gameplay stay in lockstep.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PetVellikContract {
    /// Player ground stance position relative to the Vellik root (Bevy meters, Y up, Vellik +Z forward).
    pub(crate) stance_offset_m: Vec3,
    /// Unit horizontal facing direction of the player relative to the Vellik (Bevy coordinates).
    pub(crate) facing_in_vellik: Vec3,
    /// Hand contact point on the front of the Vellik's head relative to the Vellik root (Bevy meters).
    pub(crate) contact_point_m: Vec3,
    /// Start of the gentle stroke across the Vellik's head, in seconds from clip start (24 fps).
    pub(crate) stroke_start_s: f32,
    /// End of the gentle stroke before withdrawal, in seconds from clip start (24 fps).
    pub(crate) stroke_end_s: f32,
    /// Full clip duration / recovery end back to relaxed idle, in seconds (24 fps).
    pub(crate) recovery_end_s: f32,
}

pub(crate) const PET_VELLIK: PetVellikContract = PetVellikContract {
    stance_offset_m: Vec3::new(0.0, 0.0, 2.25),
    facing_in_vellik: Vec3::NEG_Z,
    contact_point_m: Vec3::new(0.0, 1.24, 1.52),
    stroke_start_s: 0.625,
    stroke_end_s: 1.625,
    recovery_end_s: 2.25,
};

pub const CLIPS: [&str; PET_VELLIK_CLIP + 1] = [
    "Idle",
    "Walk",
    "Run",
    "Jump",
    "WalkBack",
    "StrafeLeft",
    "StrafeRight",
    "WalkForwardLeft",
    "WalkForwardRight",
    "WalkBackLeft",
    "WalkBackRight",
    "SpearIdle",
    "SpearWalk",
    "SpearRun",
    "SpearJump",
    "SpearWalkBack",
    "SpearStrafeLeft",
    "SpearStrafeRight",
    "SpearWalkForwardLeft",
    "SpearWalkForwardRight",
    "SpearWalkBackLeft",
    "SpearWalkBackRight",
    "SwordIdle",
    "SwordWalk",
    "SwordRun",
    "SwordJump",
    "SwordWalkBack",
    "SwordStrafeLeft",
    "SwordStrafeRight",
    "SwordWalkForwardLeft",
    "SwordWalkForwardRight",
    "SwordWalkBackLeft",
    "SwordWalkBackRight",
    "SpearThrust",
    "SwordMainSlash",
    "SwordOffSlash",
    "PlutonianDeath",
    "MusketIdle",
    "MusketAim",
    "MusketFire",
    "MusketReload",
    "PistolIdle",
    "PistolMainAim",
    "PistolOffAim",
    "PistolMainFire",
    "PistolOffFire",
    "PistolMainReload",
    "PistolOffReload",
    "ShieldRaise",
    "ShieldLower",
    "ShieldBlockIdle",
    "PowerCast",
    "StaffIdle",
    "StaffWalk",
    "StaffRun",
    "StaffJump",
    "StaffWalkBack",
    "StaffStrafeLeft",
    "StaffStrafeRight",
    "StaffWalkForwardLeft",
    "StaffWalkForwardRight",
    "StaffWalkBackLeft",
    "StaffWalkBackRight",
    "StaffSweep",
    "FistIdle",
    "FistWalk",
    "FistRun",
    "FistJump",
    "FistWalkBack",
    "FistStrafeLeft",
    "FistStrafeRight",
    "FistWalkForwardLeft",
    "FistWalkForwardRight",
    "FistWalkBackLeft",
    "FistWalkBackRight",
    "FistMainPunch",
    "FistOffPunch",
    "PetVellik",
];

/// Directional walks are contiguous within the unarmed set and each
/// profile's locomotion set.
pub(crate) fn directional_walk_clips() -> impl Iterator<Item = &'static str> {
    std::iter::once(0)
        .chain(
            PROFILE_CLIPS
                .iter()
                .filter_map(ProfileClips::locomotion_start),
        )
        .chain(std::iter::once(FIST_LOCOMOTION_START))
        .flat_map(|start| &CLIPS[start + usize::from(Gait::WalkBack)..start + LOCOMOTION_LEN])
        .copied()
}

/// Upper arm and forearm, in main-hand then off-hand order.
pub(crate) const WEAPON_ARM_BONES: [[&str; 2]; 2] = [["arm-1", "forearm-1"], ["arm1", "forearm1"]];

#[derive(Resource)]
pub struct AnimationLibrary {
    pub graph: Handle<AnimationGraph>,
    pub nodes: [AnimationNodeIndex; CLIPS.len()],
    pub(super) masks: WeaponAnimations,
}

pub(crate) struct WeaponAnimations {
    sword_guards: [AnimationNodeIndex; 2],
    fist_guards: [AnimationNodeIndex; 2],
    pub(super) ranged: ranged_pose::RangedAnimations,
}

impl AnimationLibrary {
    pub(crate) fn new(
        graph: Handle<AnimationGraph>,
        nodes: [AnimationNodeIndex; CLIPS.len()],
        masks: WeaponAnimations,
    ) -> Self {
        Self {
            graph,
            nodes,
            masks,
        }
    }

    #[cfg(test)]
    pub(crate) fn pistol_aimed_fire_node(&self, hand: Hand) -> AnimationNodeIndex {
        self.masks.ranged.pistol_aimed_fire_node(hand)
    }

    #[cfg(test)]
    pub(crate) fn pistol_gait_node(&self, hand: Hand, gait: Gait) -> AnimationNodeIndex {
        self.masks.ranged.pistol_gait_node(hand, gait)
    }

    #[cfg(test)]
    pub(crate) fn both_arm_pistol_gait_node(&self, gait: Gait) -> AnimationNodeIndex {
        self.masks.ranged.both_arm_pistol_gait_node(gait)
    }
}

const ARM_MASKS: [u64; 2] = [1 << 0, 1 << 1];
const BODY_GROUP: u32 = 2;
const MUSKET_GRIP_GROUP: u32 = 3;

/// Disjoint ownership of a weapon pose and the locomotion it is layered over.
#[derive(Clone, Copy)]
pub(crate) enum WeaponPoseMask {
    Musket,
    Arm(Hand),
    BothArms,
}

impl WeaponPoseMask {
    pub(crate) fn base(self) -> u64 {
        match self {
            Self::Musket => ARM_MASKS[0] | ARM_MASKS[1] | (1 << MUSKET_GRIP_GROUP),
            Self::Arm(hand) => ARM_MASKS[usize::from(hand)],
            Self::BothArms => ARM_MASKS[0] | ARM_MASKS[1],
        }
    }

    pub(crate) fn overlay(self) -> u64 {
        match self {
            Self::Musket => 1 << BODY_GROUP,
            Self::Arm(hand) => {
                (1 << BODY_GROUP) | (1 << MUSKET_GRIP_GROUP) | ARM_MASKS[1 - usize::from(hand)]
            }
            Self::BothArms => (1 << BODY_GROUP) | (1 << MUSKET_GRIP_GROUP),
        }
    }
}

pub(crate) const WEAPON_MASK_REFERENCE: &str = CLIPS[SWORD_LOCOMOTION_START];

#[cfg(feature = "smoke")]
pub(crate) fn preview_overlay_mask(clip: &str) -> Option<WeaponPoseMask> {
    // The shield art contract uses the off-hand mask; stance playback is integrated separately.
    if matches!(
        clip,
        "ShieldRaise" | "ShieldLower" | "ShieldBlockIdle" | "ShieldBlockedHit"
    ) {
        return Some(WeaponPoseMask::Arm(Hand::Off));
    }
    if clip == "PowerCast" {
        return Some(WeaponPoseMask::BothArms);
    }
    if clip == "FistMainPunch" {
        return Some(WeaponPoseMask::Arm(Hand::Main));
    }
    if clip == "FistOffPunch" {
        return Some(WeaponPoseMask::Arm(Hand::Off));
    }
    ranged_pose::overlay_mask(clip)
}

pub(crate) fn add_weapon_mask_groups(
    graph: &mut AnimationGraph,
    idle_clip: &AnimationClip,
) -> Result<(), String> {
    let arms = std::array::from_fn::<_, 2, _>(|index| {
        let [arm, forearm] = WEAPON_ARM_BONES[index];
        let grip = [RIGHT_SWORD_GRIP, LEFT_SWORD_GRIP][index];
        let bones = [arm, forearm, grip];
        [1, 2, 3].map(|end| {
            ["PlutonianRig", HOLSTER_ROOT_BONE, SPINE_BONE]
                .into_iter()
                .chain(bones[..end].iter().copied())
                .collect::<AnimationTargetId>()
        })
    });
    for (side, targets) in arms.iter().enumerate() {
        for &target in targets {
            if idle_clip.curves_for_target(target).is_none() {
                return Err("SwordIdle is missing an arm or wrist animation target".into());
            }
            graph.add_target_to_mask_group(
                target,
                u32::try_from(side).expect("there are only two animation mask sides"),
            );
        }
    }
    let musket_grip = ["PlutonianRig", HOLSTER_ROOT_BONE, SPINE_BONE, MUSKET_GRIP]
        .into_iter()
        .collect::<AnimationTargetId>();
    if idle_clip.curves_for_target(musket_grip).is_none() {
        return Err("SwordIdle is missing the musket grip animation target".into());
    }
    graph.add_target_to_mask_group(musket_grip, MUSKET_GRIP_GROUP);
    for &target in idle_clip.curves().keys() {
        if target != musket_grip && !arms.iter().flatten().any(|&arm| arm == target) {
            graph.add_target_to_mask_group(target, BODY_GROUP);
        }
    }
    Ok(())
}

pub(crate) fn add_weapon_animation_masks(
    graph: &mut AnimationGraph,
    nodes: &[AnimationNodeIndex; CLIPS.len()],
    handles: &[Handle<AnimationClip>; CLIPS.len()],
    clips: &Assets<AnimationClip>,
) -> Result<WeaponAnimations, String> {
    let idle = &handles[SWORD_LOCOMOTION_START];
    let idle_clip = clips
        .get(idle)
        .ok_or_else(|| format!("{WEAPON_MASK_REFERENCE} animation is unavailable"))?;
    add_weapon_mask_groups(graph, idle_clip)?;
    let sword_guards = [0, 1].map(|side| {
        let other_arm = ARM_MASKS[1 - side];
        // Both slashes can contribute to the torso, but each controls only its own arm.
        graph
            .get_mut(nodes[SWORD_SLASH_CLIPS[side]])
            .expect("sword slash nodes are registered with the player clips")
            .add_mask(other_arm);
        let non_arm = (1 << BODY_GROUP) | (1 << MUSKET_GRIP_GROUP);
        graph.add_clip_with_mask(idle.clone(), other_arm | non_arm, 1.0, graph.root)
    });
    let fist_guards = [0, 1].map(|side| {
        let other_arm = ARM_MASKS[1 - side];
        // Each punch drives only its own arm; the guard layer holds the
        // other arm and the torso in the drawn-fist guard.
        graph
            .get_mut(nodes[FIST_PUNCH_CLIPS[side]])
            .expect("fist punch nodes are registered with the player clips")
            .add_mask(other_arm);
        let non_arm = (1 << BODY_GROUP) | (1 << MUSKET_GRIP_GROUP);
        graph.add_clip_with_mask(
            handles[FIST_LOCOMOTION_START].clone(),
            other_arm | non_arm,
            1.0,
            graph.root,
        )
    });
    Ok(WeaponAnimations {
        sword_guards,
        fist_guards,
        ranged: ranged_pose::RangedAnimations::add(graph, nodes, handles),
    })
}
pub(crate) fn bind_actor_animation(
    event: On<WorldInstanceReady>,
    library: Res<AnimationLibrary>,
    visuals: Query<(&ActorVisual, &ChildOf)>,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
    mut commands: Commands,
) {
    let Ok((_, parent)) = visuals.get(event.entity) else {
        return;
    };
    let mut death_players = Vec::new();
    for child in children.iter_descendants(event.entity) {
        if let Ok(mut player) = players.get_mut(child) {
            let mut transitions = AnimationTransitions::new();
            transitions
                .play(
                    &mut player,
                    library.nodes[usize::from(Gait::Idle)],
                    Duration::ZERO,
                )
                .repeat();
            commands
                .entity(child)
                .insert((AnimationGraphHandle(library.graph.clone()), transitions));
            commands.entity(child).insert(AnimatedActor {
                owner: parent.parent(),
                current: Some(BasePose::Clip(usize::from(Gait::Idle))),
                ranged_nodes: [None; 2],
            });
            death_players.push(child);
        }
    }
    if !death_players.is_empty() {
        commands.entity(parent.parent()).insert(DeathAnimation {
            players: death_players,
            clip: library.nodes[ACTOR_DEATH_CLIP],
        });
    }
}

/// Effective aim speed for gait cadence, matching the aim speed
/// movement uses this tick, including any aiming movement drawback.
fn gait_aim_speed(
    modifiers: Option<&SkillModifiers>,
    player: &Player,
    aiming: bool,
    main_hand: Option<WeaponKind>,
) -> f32 {
    effective_aim_speed_mps(
        modifiers,
        &SkillContext {
            stationary: player.movement_direction == Vec2::ZERO,
            aiming,
            weapon_kind: main_hand,
        },
    )
}

pub(crate) fn animate(
    items: Res<Items>,
    library: Res<AnimationLibrary>,
    tuning: Option<Res<MovementTuning>>,
    actors: Query<
        (
            &Equipment,
            &WeaponStance,
            &WeaponAttack,
            Option<(&Player, &Dodge)>,
            Option<&NpcGait>,
            Option<&RangedCycle>,
            Has<Aiming>,
            Option<&SkillModifiers>,
            Option<&crate::blocking::BlockStance>,
            Option<&CastCycle>,
            Option<&Petting>,
        ),
        Without<crate::combat::Dead>,
    >,
    mut animations: Query<(
        &mut AnimationPlayer,
        &mut AnimationTransitions,
        &mut AnimatedActor,
    )>,
) {
    for (mut animation, mut transitions, mut actor) in &mut animations {
        let Ok((
            equipment,
            stance,
            attack,
            player,
            npc_gait,
            cycle,
            aiming,
            modifiers,
            block,
            cast_cycle,
            petting,
        )) = actors.get(actor.owner)
        else {
            continue;
        };
        if let Some(elapsed) = petting.and_then(Petting::active_elapsed) {
            play_base(
                &library,
                &mut animation,
                &mut transitions,
                &mut actor,
                BasePose::Clip(PET_VELLIK_CLIP),
                1.0,
                false,
                Some(elapsed),
            );
            continue;
        }
        let weapons = if *stance == WeaponStance::Drawn {
            Hand::each(|hand| equipment.weapon(hand.slot(), &items))
        } else {
            [None; 2]
        };
        let [main, off] = weapons;
        let carry = main.or(off);
        let has_shield = *stance == WeaponStance::Drawn && equipment.has_shield(&items);
        // Drawn fists are the player's empty-loadout carry: they take the
        // combat-facing directional gait like a drawn weapon, never NPCs.
        let fists_drawn =
            player.is_some() && *stance == WeaponStance::Drawn && hands_empty(equipment);
        let blocking = block.is_some_and(|b| b.is_raising_or_blocking());
        let (gait, speed, dodging) = if let Some((player, dodge)) = player {
            let gait = Gait::for_player(player, carry.is_none() && !has_shield && !fists_drawn);
            let aim_speed_mps = gait_aim_speed(modifiers, player, aiming, main);
            let speed = tuning.as_deref().map_or_else(
                || gait.playback_speed(player.pace, aiming, blocking, aim_speed_mps),
                |tuning| {
                    gait.playback_speed_at(
                        tuning.speed(player.pace),
                        aiming,
                        blocking,
                        aim_speed_mps,
                    )
                },
            );
            (gait, speed, dodge.active())
        } else {
            let (gait, speed) = npc_gait.copied().unwrap_or_default().playback();
            (gait, speed, false)
        };
        // Per-hand swings seek their clip from the elapsed time that drives
        // impact: sword slashes over the sword guard, punches over the
        // drawn-fist guard, each hand independent of the other. A loadout
        // is either wholly empty (fists) or occupied (weapons), so one
        // guard set serves both hands; the other set's strike clip is
        // stopped so a stale swing can never keep posing an arm.
        let punching = Hand::each(|hand| attack.current(hand).is_some_and(|swing| swing.is_fist()))
            .contains(&true);
        let per_hand_swings = Hand::each(|hand| {
            let side = usize::from(hand);
            let (clip, other_clip, guard) = if punching {
                (
                    FIST_PUNCH_CLIPS[side],
                    SWORD_SLASH_CLIPS[side],
                    library.masks.fist_guards[side],
                )
            } else {
                (
                    SWORD_SLASH_CLIPS[side],
                    FIST_PUNCH_CLIPS[side],
                    library.masks.sword_guards[side],
                )
            };
            let elapsed = attack.current(hand).and_then(|swing| {
                if punching {
                    swing.is_fist().then_some(swing.elapsed)
                } else {
                    swing.weapon().and_then(|weapon| {
                        matches!(profile_clips(weapon).attack(), AttackClips::PerHand(_))
                            .then_some(swing.elapsed)
                    })
                }
            });
            (clip, other_clip, guard, elapsed)
        });
        let aiming_ranged = aiming && weapons[usize::from(Hand::Off)].is_none() && !has_shield;
        let ranged_poses = Hand::each(|hand| {
            RangedPose::for_hand(
                &library,
                hand,
                weapons[usize::from(hand)],
                cycle,
                aiming_ranged,
                block.copied(),
                cast_cycle.copied(),
            )
        });
        if per_hand_swings
            .iter()
            .any(|(_, _, _, elapsed)| elapsed.is_some())
        {
            if actor.current.take().is_some() {
                clear_playback(&mut animation, &mut transitions, &mut actor);
            }
            animate_per_hand_swings(&library, &mut animation, per_hand_swings, ranged_poses);
            RangedPose::apply(ranged_poses, &mut animation, &mut actor.ranged_nodes);
            continue;
        }

        let thrust = attack.current(Hand::Main).and_then(|swing| {
            swing
                .weapon()
                .and_then(|weapon| match profile_clips(weapon).attack() {
                    AttackClips::Shared(clip) => Some((clip, swing.elapsed)),
                    AttackClips::None | AttackClips::PerHand(_) => None,
                })
        });
        let pose = if let Some((clip, _)) = thrust {
            BasePose::Clip(clip)
        } else if let Some(ranged) = RangedCarry::from_weapons(weapons, aiming_ranged) {
            BasePose::Ranged(ranged, gait)
        } else {
            let start = if fists_drawn {
                FIST_LOCOMOTION_START
            } else {
                carry
                    .and_then(|weapon| profile_clips(weapon).locomotion_start())
                    .unwrap_or(0)
            };
            BasePose::Clip(start + usize::from(gait))
        };
        play_base(
            &library,
            &mut animation,
            &mut transitions,
            &mut actor,
            pose,
            speed,
            dodging,
            thrust.map(|(_, elapsed)| elapsed),
        );
        RangedPose::apply(ranged_poses, &mut animation, &mut actor.ranged_nodes);
    }
}

fn clear_playback(
    animation: &mut AnimationPlayer,
    transitions: &mut AnimationTransitions,
    actor: &mut AnimatedActor,
) {
    animation.stop_all();
    *transitions = AnimationTransitions::new();
    actor.ranged_nodes = [None; 2];
}

fn animate_per_hand_swings(
    library: &AnimationLibrary,
    animation: &mut AnimationPlayer,
    swings: [(usize, usize, AnimationNodeIndex, Option<f32>); 2],
    ranged_poses: [Option<RangedPose>; 2],
) {
    for ((clip, other_clip, guard, elapsed), ranged) in swings.into_iter().zip(ranged_poses) {
        let strike = library.nodes[clip];
        let other_strike = library.nodes[other_clip];
        if let Some(elapsed) = elapsed {
            animation
                .stop(guard)
                .stop(other_strike)
                .play(strike)
                .pause()
                .set_seek_time(elapsed);
        } else {
            animation.stop(strike).stop(other_strike);
            if ranged.is_none() {
                animation.play(guard).pause().set_seek_time(0.0);
            } else {
                animation.stop(guard);
            }
        }
    }
}

fn play_base(
    library: &AnimationLibrary,
    animation: &mut AnimationPlayer,
    transitions: &mut AnimationTransitions,
    actor: &mut AnimatedActor,
    pose: BasePose,
    speed: f32,
    dodging: bool,
    thrust: Option<f32>,
) {
    let node = match pose {
        BasePose::Ranged(carry, gait) => library.masks.ranged.gait(carry, gait),
        BasePose::Clip(clip) => library.nodes[clip],
    };
    if actor.current != Some(pose) {
        let blend = if actor
            .current
            .is_none_or(|current| !current.same_locomotion_set(pose))
        {
            // Never blend sets that disagree about ownership of the arms.
            clear_playback(animation, transitions, actor);
            Duration::ZERO
        } else if dodging {
            DODGE_ANIMATION_BLEND
        } else {
            LOCOMOTION_ANIMATION_BLEND
        };
        let active = transitions.play(animation, node, blend);
        if thrust.is_none() {
            active.repeat();
        }
        actor.current = Some(pose);
    }
    if let Some(active) = animation.animation_mut(node) {
        if let Some(elapsed) = thrust {
            active.pause().set_seek_time(elapsed);
        } else if active.speed() != speed {
            active.set_speed(speed);
        }
    }
}

pub(crate) fn freeze(mut players: Query<&mut AnimationPlayer>, mut input: ResMut<MovementInput>) {
    *input = MovementInput::default();
    for mut player in &mut players {
        player.pause_all();
    }
}
pub(crate) fn resume(mut players: Query<&mut AnimationPlayer>) {
    for mut player in &mut players {
        player.resume_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_blocks_share_the_locomotion_layout_and_form_their_own_sets() {
        let spear = profile_clips(WeaponKind::Spear);
        let staff = profile_clips(WeaponKind::Staff);
        let (spear_block, staff_block) = (
            spear.locomotion().expect("spears have a carry block"),
            staff.locomotion().expect("staves have a carry block"),
        );
        assert_eq!(CLIPS[staff_block.start], "StaffIdle");
        for (spear_clip, staff_clip) in spear_block.zip(staff_block.clone()) {
            assert_eq!(
                CLIPS[spear_clip].trim_start_matches("Spear"),
                CLIPS[staff_clip].trim_start_matches("Staff")
            );
        }
        let [sweep] = staff.attack_clips() else {
            panic!("a staff has one shared sweep clip");
        };
        assert_eq!(CLIPS[*sweep], "StaffSweep");
        assert_eq!(grip_profile(WeaponKind::Staff), WeaponKind::Spear);

        let walk = BasePose::Clip(staff_block.start + usize::from(Gait::Walk));
        let run = BasePose::Clip(staff_block.start + usize::from(Gait::Run));
        assert!(walk.same_locomotion_set(run));
        assert!(!walk.same_locomotion_set(BasePose::Clip(*sweep)));
        for other in PROFILE_CLIPS
            .iter()
            .filter(|clips| clips.profile != WeaponKind::Staff)
        {
            for clip in other.locomotion().into_iter().flatten() {
                assert!(!walk.same_locomotion_set(BasePose::Clip(clip)));
            }
            for &clip in other.attack_clips() {
                assert!(!walk.same_locomotion_set(BasePose::Clip(clip)));
            }
        }
    }

    #[test]
    fn declared_clips_keep_their_art_contract_names() {
        for clips in &PROFILE_CLIPS {
            let name = match clips.profile {
                WeaponKind::Shortsword => "Sword".to_owned(),
                profile => format!("{profile:?}"),
            };
            if let Some(block) = clips.locomotion() {
                assert!(CLIPS[block].iter().all(|clip| clip.starts_with(&name)));
            }
        }
        assert_eq!(CLIPS[SPEAR_THRUST_CLIP], "SpearThrust");
        assert_eq!(CLIPS[SWORD_MAIN_SLASH_CLIP], "SwordMainSlash");
        assert_eq!(locomotion_set(PET_VELLIK_CLIP), PET_VELLIK_CLIP);
    }

    #[test]
    fn ranged_carry_separates_aiming_pistol_from_one_arm_sets() {
        assert_eq!(
            RangedCarry::from_weapons([Some(WeaponKind::Pistol), None], false),
            Some(RangedCarry::Pistol(Hand::Main))
        );
        assert_eq!(
            RangedCarry::from_weapons([Some(WeaponKind::Pistol), None], true),
            Some(RangedCarry::PistolAim)
        );
        assert_eq!(
            RangedCarry::from_weapons([None, Some(WeaponKind::Pistol)], true),
            Some(RangedCarry::Pistol(Hand::Off))
        );
        assert_eq!(
            RangedCarry::from_weapons([Some(WeaponKind::Pistol), Some(WeaponKind::Pistol)], true),
            Some(RangedCarry::DualPistols)
        );
        assert_eq!(
            RangedCarry::from_weapons(
                [Some(WeaponKind::Pistol), Some(WeaponKind::Shortsword)],
                true,
            ),
            Some(RangedCarry::PistolAndSword(Hand::Main))
        );
        assert_eq!(
            RangedCarry::from_weapons(
                [Some(WeaponKind::Shortsword), Some(WeaponKind::Pistol)],
                true,
            ),
            Some(RangedCarry::PistolAndSword(Hand::Off))
        );

        let one_arm = BasePose::Ranged(RangedCarry::Pistol(Hand::Main), Gait::Walk);
        let two_arm_idle = BasePose::Ranged(RangedCarry::PistolAim, Gait::Idle);
        let two_arm_walk = BasePose::Ranged(RangedCarry::PistolAim, Gait::Walk);
        assert!(!one_arm.same_locomotion_set(two_arm_walk));
        assert!(two_arm_idle.same_locomotion_set(two_arm_walk));
    }

    #[test]
    fn gait_aim_speed_reads_derived_movement_modifiers_for_aiming() {
        use crate::{
            content::{ContentId, SkillModifierTarget, test_skills},
            skills::SkillRanks,
        };

        // The gait helper must feed the same facts movement evaluates,
        // so cadence follows the derived aim speed while aiming and
        // ordinary pace playback ignores it outside aim.
        let steady = SkillRanks::default().with_rank(ContentId::new("steady_aim"), 1);
        let footwork_steady = SkillRanks::default()
            .with_rank(ContentId::new("footwork"), 1)
            .with_rank(ContentId::new("steady_aim"), 1);
        let player = Player::default();
        for (label, ranks, aiming, main_hand) in [
            (
                "steady aimed",
                steady.clone(),
                true,
                Some(WeaponKind::Pistol),
            ),
            ("steady unaimed", steady, false, Some(WeaponKind::Pistol)),
            (
                "footwork and steady aimed",
                footwork_steady.clone(),
                true,
                Some(WeaponKind::Musket),
            ),
            ("footwork unaimed", footwork_steady, false, None),
        ] {
            let modifiers = SkillModifiers::derive(test_skills(), &ranks)
                .expect("movement perks derive from the catalog");
            let context = SkillContext {
                stationary: player.movement_direction == Vec2::ZERO,
                aiming,
                weapon_kind: main_hand,
            };
            let expected_factor = modifiers
                .multiplier(SkillModifierTarget::MovementSpeed, &context)
                .checked_as::<f32>()
                .expect("catalog movement multiplier fits in f32");
            let aim_speed = gait_aim_speed(Some(&modifiers), &player, aiming, main_hand);
            assert!(
                (aim_speed - crate::ranged::AIM_SPEED_MPS * expected_factor).abs() < 0.001,
                "{label}: gait aim speed must follow the derived factor"
            );
            let playback =
                Gait::StrafeRight.playback_speed_at(WALK_SPEED, aiming, false, aim_speed);
            let expected_playback = if aiming { aim_speed / WALK_SPEED } else { 1.0 };
            assert!(
                (playback - expected_playback).abs() < 0.001,
                "{label}: playback {playback} must be {expected_playback}"
            );
        }
    }

    #[cfg(feature = "smoke")]
    #[test]
    fn pistol_preview_masks_aim_as_both_arms_and_fire_or_reload_per_hand() {
        assert!(matches!(
            preview_overlay_mask("PistolMainAim"),
            Some(WeaponPoseMask::BothArms)
        ));
        assert!(matches!(
            preview_overlay_mask("PistolOffAim"),
            Some(WeaponPoseMask::BothArms)
        ));
        assert!(matches!(
            preview_overlay_mask("PistolMainFire"),
            Some(WeaponPoseMask::Arm(Hand::Main))
        ));
        assert!(matches!(
            preview_overlay_mask("PistolMainReload"),
            Some(WeaponPoseMask::Arm(Hand::Main))
        ));
        assert!(matches!(
            preview_overlay_mask("PistolOffFire"),
            Some(WeaponPoseMask::Arm(Hand::Off))
        ));
        assert!(matches!(
            preview_overlay_mask("PistolOffReload"),
            Some(WeaponPoseMask::Arm(Hand::Off))
        ));
        assert!(matches!(
            preview_overlay_mask("FistMainPunch"),
            Some(WeaponPoseMask::Arm(Hand::Main))
        ));
        assert!(matches!(
            preview_overlay_mask("FistOffPunch"),
            Some(WeaponPoseMask::Arm(Hand::Off))
        ));
    }
}
