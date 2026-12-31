//! The actions and events that quests, dialogue and saves name.

use crate::{NpcId, Npcs};
use serde::Deserialize;

#[derive(
    Clone,
    Copy,
    Debug,
    Deserialize,
    serde::Serialize,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    bitcode::Encode,
    bitcode::Decode,
    schemars::JsonSchema,
)]
pub enum QuestAction {
    // Save files use these discriminants. Append new actions and verify their packing.
    RecoveredCore,
    AttackedNemi,
    InstalledCore,
    InspectedSealedHatch,
    EnteredRelay,
    OpenedArchiveGate,
    ReadSurveyLog,
    ReturnedThroughRelayHatch,
    CaravanArrived,
    EnteredWormNest,
    SightedBroodmother,
    DefeatedBroodmother,
    RestedAtBed,
    AuditorAtInn,
    RanToBeacon,
    SprintedToDummy,
    DodgedBesideDummy,
    ReachedTrainingGround,
    JumpedNarrowFissure,
    SprintJumpedWideFissure,
    LitRoadWaystones,
}

/// A confirmed gameplay action with an authored subject.
/// Checkpoints use the same event kinds with stable string keys as subjects.
#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Deserialize,
    serde::Serialize,
    bitcode::Encode,
    bitcode::Decode,
    schemars::JsonSchema,
)]
pub enum QuestEvent<Npc = NpcId> {
    Greeted(Npc),
}

impl QuestEvent {
    pub fn validate(self, npcs: &Npcs) -> Result<(), String> {
        match self {
            Self::Greeted(npc) if !npcs.contains(npc) => {
                Err(format!("Greeted names unknown NPC {npc}"))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quest_actions_use_the_current_save_encoding() {
        use QuestAction::*;
        let current = vec![
            RecoveredCore,
            AttackedNemi,
            InstalledCore,
            InspectedSealedHatch,
            EnteredRelay,
            OpenedArchiveGate,
            ReadSurveyLog,
            ReturnedThroughRelayHatch,
            CaravanArrived,
            EnteredWormNest,
            SightedBroodmother,
            DefeatedBroodmother,
            RestedAtBed,
            AuditorAtInn,
            RanToBeacon,
            SprintedToDummy,
            DodgedBesideDummy,
            ReachedTrainingGround,
            JumpedNarrowFissure,
            SprintJumpedWideFissure,
            LitRoadWaystones,
        ];
        // With more than 16 variants, bitcode stores one byte per action.
        let encoded = [
            21, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
        ];
        assert_eq!(bitcode::encode(&current), encoded);
        assert_eq!(
            bitcode::decode::<Vec<QuestAction>>(&encoded).expect("current actions decode"),
            current
        );
    }
}
