use super::{
    DODGE_ANIMATION_BLEND, Dodge, LOCOMOTION_ANIMATION_BLEND, MovementInput, Pace, RUN_SPEED,
    WALK_SPEED,
};
use crate::{
    combat_feedback::DeathAnimation,
    content::Items,
    equipment::{
        Equipment, HOLSTER_ROOT_BONE, LEFT_SWORD_GRIP, MUSKET_GRIP, RIGHT_SWORD_GRIP, SPINE_BONE,
        WeaponKind,
    },
    player::Player,
    powers::CastCycle,
    ranged::{AIM_SPEED_MPS, Aiming, RangedCycle},
    weapon::{Hand, WeaponAttack, WeaponStance},
};
use az::CheckedAs;
use bevy::{animation::AnimationTargetId, prelude::*, world_serialization::WorldInstanceReady};
use std::time::Duration;

mod ranged_pose;
use ranged_pose::{RangedCarry, RangedPose};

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
pub(super) struct AnimatedActor {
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

/// Groups clips that agree on arm ownership, so playback may blend within a
/// group but never across groups. The staff sweep stands alone, like the
/// spear thrust, which falls between the base, spear, and sword groups.
fn locomotion_set(clip: usize) -> usize {
    if clip == STAFF_SWEEP_CLIP {
        STAFF_SWEEP_CLIP
    } else if clip >= STAFF_LOCOMOTION_START {
        STAFF_LOCOMOTION_START
    } else {
        clip / SPEAR_LOCOMOTION_START
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Gait {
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
    pub(super) fn for_player(player: &Player, face_travel: bool) -> Self {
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

    pub(super) fn playback_speed(self, pace: Pace, aiming: bool, blocking: bool) -> f32 {
        match self {
            Self::Idle | Self::Jump => 1.0,
            _ if blocking => crate::blocking::BLOCK_SPEED_MPS / WALK_SPEED,
            _ if aiming => AIM_SPEED_MPS / WALK_SPEED,
            Self::Run => pace.speed() / RUN_SPEED,
            _ => pace.speed() / WALK_SPEED,
        }
    }
}

const SPEAR_LOCOMOTION_START: usize = 11;
const SWORD_LOCOMOTION_START: usize = SPEAR_LOCOMOTION_START * 2;
pub(crate) const SPEAR_THRUST_CLIP: usize = SPEAR_LOCOMOTION_START * 3;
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
pub(crate) const STAFF_SWEEP_CLIP: usize = STAFF_LOCOMOTION_START + SPEAR_LOCOMOTION_START;
pub(crate) const POWER_CAST_DURATION_S: f32 = 1.0;
pub const CLIPS: [&str; STAFF_SWEEP_CLIP + 1] = [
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
];

/// Directional walks are contiguous within each of the four locomotion sets.
pub(crate) fn directional_walk_clips() -> impl Iterator<Item = &'static str> {
    [
        0,
        SPEAR_LOCOMOTION_START,
        SWORD_LOCOMOTION_START,
        STAFF_LOCOMOTION_START,
    ]
    .into_iter()
    .flat_map(|start| &CLIPS[start + usize::from(Gait::WalkBack)..start + SPEAR_LOCOMOTION_START])
    .copied()
}

pub(crate) const SPEAR_LOCOMOTION: std::ops::Range<usize> =
    SPEAR_LOCOMOTION_START..SWORD_LOCOMOTION_START;
/// Upper arm and forearm, in main-hand then off-hand order.
pub(crate) const WEAPON_ARM_BONES: [[&str; 2]; 2] = [["arm-1", "forearm-1"], ["arm1", "forearm1"]];

#[derive(Resource)]
pub struct AnimationLibrary {
    pub graph: Handle<AnimationGraph>,
    pub nodes: [AnimationNodeIndex; CLIPS.len()],
    masks: WeaponAnimations,
}

pub(crate) struct WeaponAnimations {
    sword_guards: [AnimationNodeIndex; 2],
    ranged: ranged_pose::RangedAnimations,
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
    Ok(WeaponAnimations {
        sword_guards,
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

pub(super) fn animate(
    items: Res<Items>,
    library: Res<AnimationLibrary>,
    actors: Query<
        (
            &Equipment,
            &WeaponStance,
            &WeaponAttack,
            Option<(&Player, &Dodge)>,
            Option<&NpcGait>,
            Option<&RangedCycle>,
            Has<Aiming>,
            Option<&crate::blocking::BlockStance>,
            Option<&CastCycle>,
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
        let Ok((equipment, stance, attack, player, npc_gait, cycle, aiming, block, cast_cycle)) =
            actors.get(actor.owner)
        else {
            continue;
        };
        let weapons = if *stance == WeaponStance::Drawn {
            Hand::each(|hand| equipment.weapon(hand.slot(), &items))
        } else {
            [None; 2]
        };
        let [main, off] = weapons;
        let carry = main.or(off);
        let has_shield = *stance == WeaponStance::Drawn && equipment.has_shield(&items);
        let blocking = block.is_some_and(|b| b.is_raising_or_blocking());
        let (gait, speed, dodging) = if let Some((player, dodge)) = player {
            let gait = Gait::for_player(player, carry.is_none() && !has_shield);
            (
                gait,
                gait.playback_speed(player.pace, aiming, blocking),
                dodge.active(),
            )
        } else {
            let (gait, speed) = npc_gait.copied().unwrap_or_default().playback();
            (gait, speed, false)
        };
        let sword_times = Hand::each(|hand| {
            attack
                .current(hand)
                .filter(|swing| swing.weapon == WeaponKind::Shortsword)
                .map(|swing| swing.elapsed)
        });
        let ranged_poses = Hand::each(|hand| {
            RangedPose::for_hand(
                &library,
                hand,
                weapons[usize::from(hand)],
                cycle,
                aiming,
                block.copied(),
                cast_cycle.copied(),
            )
        });
        if sword_times.iter().any(Option::is_some) {
            if actor.current.take().is_some() {
                clear_playback(&mut animation, &mut transitions, &mut actor);
            }
            animate_sword_swings(&library, &mut animation, sword_times, ranged_poses);
            RangedPose::apply(ranged_poses, &mut animation, &mut actor.ranged_nodes);
            continue;
        }

        let thrust = attack
            .current(Hand::Main)
            .filter(|swing| matches!(swing.weapon, WeaponKind::Spear | WeaponKind::Staff));
        let pose = if let Some(swing) = thrust {
            BasePose::Clip(if swing.weapon == WeaponKind::Staff {
                STAFF_SWEEP_CLIP
            } else {
                SPEAR_THRUST_CLIP
            })
        } else if let Some(ranged) = RangedCarry::from_weapons(weapons) {
            BasePose::Ranged(ranged, gait)
        } else {
            let start = match carry {
                Some(WeaponKind::Spear) => SPEAR_LOCOMOTION_START,
                Some(WeaponKind::Staff) => STAFF_LOCOMOTION_START,
                Some(WeaponKind::Shortsword) => SWORD_LOCOMOTION_START,
                _ => 0,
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
            thrust.map(|swing| swing.elapsed),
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

fn animate_sword_swings(
    library: &AnimationLibrary,
    animation: &mut AnimationPlayer,
    sword_times: [Option<f32>; 2],
    ranged_poses: [Option<RangedPose>; 2],
) {
    for (side, (elapsed, ranged)) in sword_times.into_iter().zip(ranged_poses).enumerate() {
        let slash = library.nodes[SWORD_SLASH_CLIPS[side]];
        let guard = library.masks.sword_guards[side];
        if let Some(elapsed) = elapsed {
            animation
                .stop(guard)
                .play(slash)
                .pause()
                .set_seek_time(elapsed);
        } else {
            animation.stop(slash);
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

pub(super) fn freeze(mut players: Query<&mut AnimationPlayer>, mut input: ResMut<MovementInput>) {
    *input = MovementInput::default();
    for mut player in &mut players {
        player.pause_all();
    }
}
pub(super) fn resume(mut players: Query<&mut AnimationPlayer>) {
    for mut player in &mut players {
        player.resume_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staff_clips_follow_the_spear_layout_and_form_their_own_sets() {
        assert_eq!(CLIPS[STAFF_LOCOMOTION_START], "StaffIdle");
        assert_eq!(CLIPS[STAFF_SWEEP_CLIP], "StaffSweep");
        for offset in 0..SPEAR_LOCOMOTION_START {
            let suffix = CLIPS[SPEAR_LOCOMOTION_START + offset].trim_start_matches("Spear");
            assert_eq!(
                CLIPS[STAFF_LOCOMOTION_START + offset].trim_start_matches("Staff"),
                suffix
            );
        }
        let walk = BasePose::Clip(STAFF_LOCOMOTION_START + usize::from(Gait::Walk));
        let run = BasePose::Clip(STAFF_LOCOMOTION_START + usize::from(Gait::Run));
        assert!(walk.same_locomotion_set(run));
        assert!(!walk.same_locomotion_set(BasePose::Clip(STAFF_SWEEP_CLIP)));
        assert!(!walk.same_locomotion_set(BasePose::Clip(SPEAR_LOCOMOTION_START)));
        assert!(!walk.same_locomotion_set(BasePose::Clip(SPEAR_THRUST_CLIP)));
    }
}
