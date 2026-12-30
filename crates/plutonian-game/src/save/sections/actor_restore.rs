//! What a rebuilt actor receives from its in-memory record.
//!
//! The record's source decides which values are meaningful: a checkpoint
//! seed knows only a pose and death, while a capture knows the exact live
//! state. Startup and Area restoration both decide through these functions.

use crate::{
    content::{NpcId, WorldRules},
    npc_flight::{FleeState, SavedFleeState},
    save::{LiveRestoreMode, SavedActor},
};
use bevy::prelude::*;
use std::time::Duration;

/// One actor's record, tagged by where its values came from.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::save) enum ActorRecord {
    /// Seeded from a checkpoint. Living actors rebuild at full pools.
    Checkpoint(SavedActor),
    /// Captured live when the actor's Area went absent. A capture replaces
    /// the whole record, so nothing of an earlier seed survives it.
    Captured(CapturedActor),
}

/// Exact live state of one actor at the moment its Area went absent.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::save) struct CapturedActor {
    pub(in crate::save) pose: SavedActor,
    /// Captured with the rest of the actor transform so restoration
    /// rebuilds it exactly. Appearance scale is not part of it: that lives
    /// on the visual child, derived from the catalog profile at spawn.
    pub(in crate::save) scale: [f32; 3],
    pub(in crate::save) health: f64,
    pub(in crate::save) maximum: f64,
    /// Remaining delay before natural recovery resumes, so a failed
    /// transfer does not shorten or extend it.
    pub(in crate::save) recovery_wait: Option<Duration>,
}

impl ActorRecord {
    /// The pose and death a checkpoint stores for this actor.
    pub(in crate::save) const fn saved(&self) -> &SavedActor {
        match self {
            Self::Checkpoint(pose) => pose,
            Self::Captured(captured) => &captured.pose,
        }
    }

    pub(in crate::save) const fn dead(&self) -> bool {
        self.saved().dead
    }

    /// One sleep turnover. A checkpoint seed already rebuilds at full
    /// pools, so only captured wounds need healing.
    pub(in crate::save) const fn heal(&mut self) {
        if let Self::Captured(captured) = self
            && !captured.pose.dead
        {
            captured.health = captured.maximum;
        }
    }
}

/// Where a rebuilt actor goes when it does not keep its fresh spawn pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::save) struct RestorePose {
    pub(in crate::save) position: Vec3,
    pub(in crate::save) rotation: Quat,
    /// Absent for a checkpoint pose, which keeps the spawned scale.
    pub(in crate::save) scale: Option<Vec3>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::save) enum RestoreHealth {
    Dead,
    Full,
    Wounded(f64),
}

/// The outcome applied to one freshly spawned actor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::save) struct ActorRestore {
    /// `None` keeps the fresh spawn pose, already grounded at its post.
    pub(in crate::save) pose: Option<RestorePose>,
    pub(in crate::save) health: RestoreHealth,
    pub(in crate::save) recovery_wait: Option<Duration>,
    /// Whether the record's corpse contents replace the spawned loot. A
    /// living checkpoint encounter keeps what it spawned with, since
    /// checkpoints store contents only for corpses.
    pub(in crate::save) replace_loot: bool,
}

/// Restore decision for an encounter.
///
/// `holds_post` marks a living actor whose checkpoint pose is not used:
/// guards stay at their posts, and Sawjaws resume roosting because a saved
/// hold may belong to a chamber that has since moved.
pub(in crate::save) fn encounter_restore(
    record: &ActorRecord,
    holds_post: bool,
    regenerates: bool,
    mode: LiveRestoreMode,
) -> ActorRestore {
    let keep_fresh_pose = !record.dead()
        && match record {
            ActorRecord::Checkpoint(_) => holds_post,
            // Re-entry keeps the authored post the fresh spawn was
            // grounded at; recovery takes the departure pose.
            ActorRecord::Captured(_) => mode == LiveRestoreMode::Reentry,
        };
    let living_seed = matches!(record, ActorRecord::Checkpoint(pose) if !pose.dead);
    ActorRestore {
        replace_loot: !living_seed,
        ..restore(record, keep_fresh_pose, regenerates, mode)
    }
}

/// Restore decision for a named NPC. The caller restores flight state
/// exactly when the outcome carries a pose.
///
/// A calm living patroller restarts at their authored post, since route
/// progress is transient, on both a checkpoint load and a re-entry. A
/// checkpoint also keeps an undisturbed innkeeper at the counter even if the
/// inn moves. Corpses and mid-flight civilians keep their recorded poses.
pub(in crate::save) fn npc_restore(
    record: &ActorRecord,
    id: NpcId,
    flee: &SavedFleeState,
    rules: Option<&WorldRules>,
    regenerates: bool,
    mode: LiveRestoreMode,
) -> ActorRestore {
    let patrols = flee.is_calm() && rules.is_some_and(|rules| rules.assigns_route_to(id));
    let keep_fresh_pose = !record.dead()
        && match record {
            ActorRecord::Checkpoint(_) => {
                patrols || (id == NpcId::Innkeeper && *flee == FleeState::civilian().snapshot())
            }
            ActorRecord::Captured(_) => mode == LiveRestoreMode::Reentry && patrols,
        };
    restore(record, keep_fresh_pose, regenerates, mode)
}

fn restore(
    record: &ActorRecord,
    keep_fresh_pose: bool,
    regenerates: bool,
    mode: LiveRestoreMode,
) -> ActorRestore {
    let saved = record.saved();
    let captured = match record {
        ActorRecord::Checkpoint(_) => None,
        ActorRecord::Captured(captured) => Some(captured),
    };
    let pose = (!keep_fresh_pose).then(|| RestorePose {
        position: Vec3::from_array(saved.position),
        rotation: Quat::from_array(saved.rotation),
        scale: captured.map(|captured| Vec3::from_array(captured.scale)),
    });
    let health = match captured {
        _ if saved.dead => RestoreHealth::Dead,
        Some(captured) if mode == LiveRestoreMode::Recovery || !regenerates => {
            RestoreHealth::Wounded(captured.health)
        }
        _ => RestoreHealth::Full,
    };
    let recovery_wait = captured
        .filter(|_| !saved.dead && mode == LiveRestoreMode::Recovery)
        .and_then(|captured| captured.recovery_wait);
    ActorRestore {
        pose,
        health,
        recovery_wait,
        replace_loot: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::composition;

    fn fleeing() -> SavedFleeState {
        let mut state = FleeState::civilian();
        state.flee();
        state.snapshot()
    }

    #[test]
    fn checkpoint_npcs_keep_the_fresh_post_only_when_calm_and_undisturbed() {
        let shipped: WorldRules = composition::shipped();
        // The policy follows the assignment, not the person.
        let innkeeper_patrol: WorldRules = ron::from_str(
            r#"[
                (id: "innkeeper_rounds", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: "innkeeper", route: "ilo_waystone_rounds")),
                (id: "auditor_door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen),
            ]"#,
        )
        .expect("fixture world rules parse");
        let calm = FleeState::civilian().snapshot();
        // (NPC, flight state, dead, rules, keeps the fresh post)
        let cases = [
            (NpcId::Ilo, calm.clone(), false, Some(&shipped), true),
            (NpcId::Ilo, calm.clone(), true, Some(&shipped), false),
            (NpcId::Ilo, fleeing(), false, Some(&shipped), false),
            (NpcId::Ilo, calm.clone(), false, None, false),
            (NpcId::Sella, calm.clone(), false, Some(&shipped), false),
            (
                NpcId::Innkeeper,
                calm.clone(),
                false,
                Some(&innkeeper_patrol),
                true,
            ),
            (NpcId::Innkeeper, calm, false, Some(&shipped), true),
            (NpcId::Innkeeper, fleeing(), false, Some(&shipped), false),
        ];
        for (id, flee, dead, rules, keeps_post) in cases {
            let record = ActorRecord::Checkpoint(SavedActor {
                position: [7.0, 8.0, 9.0],
                rotation: Quat::IDENTITY.to_array(),
                dead,
            });
            let restore = npc_restore(&record, id, &flee, rules, false, LiveRestoreMode::Reentry);
            assert_eq!(restore.pose.is_none(), keeps_post, "{id} dead={dead}");
        }
    }
}
