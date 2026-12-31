//! The game's one evaluator for authored quest predicates.

use super::{QuestJournal, QuestPredicate, QuestStatus};

/// Evaluate an authored read-only predicate against live quest state
/// and remembered history.
pub(crate) fn holds(predicate: &QuestPredicate, journal: &QuestJournal) -> bool {
    match predicate {
        QuestPredicate::QuestActive(id) => journal.status(*id) == Some(QuestStatus::Active),
        QuestPredicate::QuestCompleted(id) => journal.is_complete(*id),
        QuestPredicate::QuestFailed(id) => journal.status(*id) == Some(QuestStatus::Failed),
        QuestPredicate::QuestUnstarted(id) => journal.status(*id).is_none(),
        QuestPredicate::Occurred(action) => journal.has_occurred(*action),
        QuestPredicate::Remembered(event) => journal.remembers(*event),
        QuestPredicate::HasFact(fact) => journal.has_fact(*fact),
        QuestPredicate::NpcDead(npc) => journal.is_npc_dead(*npc),
        QuestPredicate::LocationDiscovered(location) => journal.is_location_discovered(*location),
        QuestPredicate::Defeated { quest, objective } => {
            journal.defeat_satisfied(*quest, objective)
        }
        QuestPredicate::Not(inner) => !holds(inner, journal),
        QuestPredicate::Any(entries) => entries.iter().any(|entry| holds(entry, journal)),
        QuestPredicate::All(entries) => entries.iter().all(|entry| holds(entry, journal)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        content::{ContentId, NpcId},
        quest::{
            FIND_YOUR_FOOTING, FactId, INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE,
            QuestAction, QuestEvent, test_journal,
        },
    };

    #[test]
    fn every_leaf_and_group_reads_the_journal_without_changing_it() {
        // Complete Last Light, fail the drill, and leave one of each kind
        // of history, keeping XP and notices pending.
        let mut journal = test_journal();
        journal.record_fact(crate::quest::TALKED_TO_NEMI);
        journal.record(QuestAction::RecoveredCore);
        journal.record_fact(FactId::new("returned_beacon_core"));
        journal.record_fact(FactId::new("accepted_find_your_footing"));
        journal.sync_guard_hostility(true);
        journal.record_event(QuestEvent::Greeted(NpcId::Ilo));
        journal.record_npc_death(NpcId::Orla, "Orla");
        journal.sync_discovered_locations([ContentId::new("inn")]);
        let storeroom = journal
            .defeat_requirement(INN_INFESTATION, INN_INFESTATION_STOREROOM_OBJECTIVE)
            .expect("storeroom requirement")
            .placements;
        for placement in storeroom {
            journal.record_defeat(placement);
        }
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));

        let defeated = format!(
            r#"Defeated(quest: "{}", objective: "{INN_INFESTATION_STOREROOM_OBJECTIVE}")"#,
            INN_INFESTATION.key()
        );
        let cases = [
            (r#"QuestActive("old_relay")"#, true),
            (r#"QuestActive("last_light")"#, false),
            (r#"QuestCompleted("last_light")"#, true),
            (r#"QuestCompleted("old_relay")"#, false),
            (r#"QuestFailed("find_your_footing")"#, true),
            (r#"QuestFailed("last_light")"#, false),
            (r#"QuestUnstarted("worm_nest")"#, true),
            (r#"QuestUnstarted("old_relay")"#, false),
            ("Occurred(RecoveredCore)", true),
            ("Occurred(EnteredRelay)", false),
            (r#"Remembered(Greeted("ilo"))"#, true),
            (r#"Remembered(Greeted("orla"))"#, false),
            (r#"HasFact("returned_beacon_core")"#, true),
            (r#"HasFact("accepted_waystone_repair")"#, false),
            (r#"NpcDead("orla")"#, true),
            (r#"NpcDead("ilo")"#, false),
            (r#"LocationDiscovered("inn")"#, true),
            (r#"LocationDiscovered("overlook")"#, false),
            (defeated.as_str(), true),
            (
                r#"Defeated(quest: "contain_the_hushcaps", objective: "defeat_hushcaps")"#,
                false,
            ),
            (r#"Not(NpcDead("ilo"))"#, true),
            (r#"Any([NpcDead("ilo"), All([NpcDead("orla")])])"#, true),
            (r#"Any([NpcDead("ilo"), Not(NpcDead("orla"))])"#, false),
            (
                r#"All([NpcDead("orla"), Not(Any([NpcDead("ilo")]))])"#,
                true,
            ),
            (r#"All([NpcDead("orla"), NpcDead("ilo")])"#, false),
        ];

        let saved = bitcode::encode(&journal.snapshot());
        let revision = journal.revision();
        let pending = journal.pending_transitions().to_vec();
        let tracked = journal.tracked_quests().to_vec();
        let xp = journal.pending_completion_xp();
        assert!(!pending.is_empty() && xp > 0);
        for (authored, expected) in cases {
            let predicate: QuestPredicate = ron::from_str(authored).expect("predicate parses");
            for _ in 0..2 {
                assert_eq!(holds(&predicate, &journal), expected, "{authored}");
            }
        }
        assert_eq!(bitcode::encode(&journal.snapshot()), saved);
        assert_eq!(journal.revision(), revision);
        assert_eq!(journal.pending_transitions(), pending);
        assert_eq!(journal.tracked_quests(), tracked);
        assert_eq!(journal.pending_completion_xp(), xp);
    }
}
