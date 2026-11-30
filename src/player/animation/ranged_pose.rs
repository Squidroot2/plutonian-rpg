use super::*;
use crate::ranged::RangedPhase;
#[cfg(feature = "smoke")]
use strum::VariantArray;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RangedCarry {
    Musket,
    Pistol(Hand),
    DualPistols,
    PistolAndSword(Hand),
}

impl RangedCarry {
    pub(super) fn from_weapons(weapons: [Option<WeaponKind>; 2]) -> Option<Self> {
        use WeaponKind::{Musket, Pistol, Shortsword};
        match weapons {
            [Some(Musket), _] => Some(Self::Musket),
            [Some(Pistol), Some(Pistol)] => Some(Self::DualPistols),
            [Some(Pistol), Some(Shortsword)] => Some(Self::PistolAndSword(Hand::Main)),
            [Some(Shortsword), Some(Pistol)] => Some(Self::PistolAndSword(Hand::Off)),
            [Some(Pistol), _] => Some(Self::Pistol(Hand::Main)),
            [_, Some(Pistol)] => Some(Self::Pistol(Hand::Off)),
            _ => None,
        }
    }
}

type GaitNodes = [AnimationNodeIndex; SPEAR_LOCOMOTION_START];

pub(super) struct RangedAnimations {
    musket_gaits: GaitNodes,
    pistol_gaits: [GaitNodes; 2],
    dual_pistol_gaits: GaitNodes,
    pistol_sword_gaits: [GaitNodes; 2],
    pistol_idle: [AnimationNodeIndex; 2],
}

const PISTOL_ACTIONS: [[usize; 3]; 2] = [
    [
        PISTOL_MAIN_AIM_CLIP,
        PISTOL_MAIN_FIRE_CLIP,
        PISTOL_MAIN_RELOAD_CLIP,
    ],
    [
        PISTOL_OFF_AIM_CLIP,
        PISTOL_OFF_FIRE_CLIP,
        PISTOL_OFF_RELOAD_CLIP,
    ],
];

#[cfg(feature = "smoke")]
pub(super) fn overlay_mask(clip: &str) -> Option<WeaponPoseMask> {
    if CLIPS[MUSKET_IDLE_CLIP..=MUSKET_RELOAD_CLIP].contains(&clip) {
        return Some(WeaponPoseMask::Musket);
    }
    Hand::VARIANTS
        .iter()
        .copied()
        .find(|&hand| {
            PISTOL_ACTIONS[usize::from(hand)]
                .iter()
                .any(|&i| CLIPS[i] == clip)
        })
        .map(WeaponPoseMask::Arm)
}

impl RangedAnimations {
    pub(super) fn add(
        graph: &mut AnimationGraph,
        nodes: &[AnimationNodeIndex; CLIPS.len()],
        handles: &[Handle<AnimationClip>; CLIPS.len()],
    ) -> Self {
        // Blender exports sampled transforms even on unkeyed bones. Give each
        // pose exclusive control of its targets so the sampled rest legs
        // cannot dilute the gait (and the gait cannot disturb the grips).
        let musket = WeaponPoseMask::Musket;
        let arms = Hand::each(WeaponPoseMask::Arm);
        for &node in &nodes[MUSKET_IDLE_CLIP..=MUSKET_RELOAD_CLIP] {
            graph
                .get_mut(node)
                .expect("musket pose node")
                .add_mask(musket.overlay());
        }
        let pistol_idle = [0, 1].map(|side| {
            let mask = arms[side].overlay();
            for clip in PISTOL_ACTIONS[side] {
                graph
                    .get_mut(nodes[clip])
                    .expect("pistol pose node")
                    .add_mask(mask);
            }
            graph.add_clip_with_mask(handles[PISTOL_IDLE_CLIP].clone(), mask, 1.0, graph.root)
        });
        for clip in [SHIELD_RAISE_CLIP, SHIELD_LOWER_CLIP, SHIELD_BLOCK_IDLE_CLIP] {
            graph
                .get_mut(nodes[clip])
                .expect("shield pose node")
                .add_mask(arms[usize::from(Hand::Off)].overlay());
        }
        graph
            .get_mut(nodes[POWER_CAST_CLIP])
            .expect("power cast node")
            .add_mask(WeaponPoseMask::BothArms.overlay());
        let mut gait_nodes = |start: usize, mask| {
            std::array::from_fn(|gait| {
                graph.add_clip_with_mask(handles[start + gait].clone(), mask, 1.0, graph.root)
            })
        };
        Self {
            musket_gaits: gait_nodes(0, musket.base()),
            pistol_gaits: arms.map(|arm| gait_nodes(0, arm.base())),
            dual_pistol_gaits: gait_nodes(0, ARM_MASKS[0] | ARM_MASKS[1]),
            pistol_sword_gaits: arms.map(|arm| gait_nodes(SWORD_LOCOMOTION_START, arm.base())),
            pistol_idle,
        }
    }

    pub(super) fn gait(&self, carry: RangedCarry, gait: Gait) -> AnimationNodeIndex {
        let gaits = match carry {
            RangedCarry::Musket => &self.musket_gaits,
            RangedCarry::Pistol(hand) => &self.pistol_gaits[usize::from(hand)],
            RangedCarry::DualPistols => &self.dual_pistol_gaits,
            RangedCarry::PistolAndSword(hand) => &self.pistol_sword_gaits[usize::from(hand)],
        };
        gaits[usize::from(gait)]
    }
}

#[derive(Clone, Copy)]
pub(super) struct RangedPose {
    node: AnimationNodeIndex,
    elapsed: Option<f32>,
}

impl RangedPose {
    pub(super) fn for_hand(
        library: &AnimationLibrary,
        hand: Hand,
        weapon: Option<WeaponKind>,
        cycle: Option<&RangedCycle>,
        aiming: bool,
        block: Option<crate::blocking::BlockStance>,
        cast: Option<CastCycle>,
    ) -> Option<Self> {
        if let Some((elapsed, duration)) = cast.and_then(|cycle| cycle.progress()) {
            return (hand == Hand::Main).then(|| {
                let progress = if duration > 0.0 {
                    (elapsed / duration).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                Self {
                    node: library.nodes[POWER_CAST_CLIP],
                    elapsed: Some(progress * POWER_CAST_DURATION_S),
                }
            });
        }
        if hand == Hand::Off
            && weapon.is_none()
            && let Some(stance) = block
        {
            return match stance {
                crate::blocking::BlockStance::NotRaised
                | crate::blocking::BlockStance::Staggered { .. } => None,
                crate::blocking::BlockStance::Raising { elapsed } => Some(Self {
                    node: library.nodes[SHIELD_RAISE_CLIP],
                    elapsed: Some(elapsed),
                }),
                crate::blocking::BlockStance::Blocking => Some(Self {
                    node: library.nodes[SHIELD_BLOCK_IDLE_CLIP],
                    elapsed: None,
                }),
                crate::blocking::BlockStance::Lowering { elapsed } => Some(Self {
                    node: library.nodes[SHIELD_LOWER_CLIP],
                    elapsed: Some(elapsed),
                }),
            };
        }
        let side = usize::from(hand);
        let (idle, aim, fire, reload) = match weapon {
            Some(WeaponKind::Musket) => (
                library.nodes[MUSKET_IDLE_CLIP],
                MUSKET_AIM_CLIP,
                MUSKET_FIRE_CLIP,
                MUSKET_RELOAD_CLIP,
            ),
            Some(WeaponKind::Pistol) => {
                let [aim, fire, reload] = PISTOL_ACTIONS[side];
                (library.masks.ranged.pistol_idle[side], aim, fire, reload)
            }
            _ => return None,
        };
        let (node, elapsed) = match cycle.map(|cycle| cycle.phase(hand)) {
            Some(RangedPhase::Firing { elapsed }) => (library.nodes[fire], Some(elapsed)),
            Some(RangedPhase::Reloading { elapsed, .. }) => (library.nodes[reload], Some(elapsed)),
            _ if aiming && hand == Hand::Main => (library.nodes[aim], None),
            _ => (idle, None),
        };
        Some(Self { node, elapsed })
    }

    pub(super) fn apply(
        poses: [Option<Self>; 2],
        animation: &mut AnimationPlayer,
        active: &mut [Option<AnimationNodeIndex>; 2],
    ) {
        for (pose, previous) in poses.into_iter().zip(active) {
            let node = pose.map(|pose| pose.node);
            if *previous != node {
                if let Some(previous) = *previous {
                    animation.stop(previous);
                }
                if let Some(pose) = pose {
                    let animation = animation.start(pose.node);
                    if pose.elapsed.is_none() {
                        animation.repeat();
                    }
                }
                *previous = node;
            }
            if let Some(Self {
                node,
                elapsed: Some(elapsed),
            }) = pose
            {
                // Combat owns the one-shot clock, independently of the gait.
                animation.play(node).pause().set_seek_time(elapsed);
            }
        }
    }
}
