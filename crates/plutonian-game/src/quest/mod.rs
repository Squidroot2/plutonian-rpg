pub use plutonian_content::{
    AUDITOR_MEETING, CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
    DefeatRequirement, DefeatWindow, FIND_YOUR_FOOTING, FactCatalog, FactId, INN_DEBRIEF,
    INN_INFESTATION, INN_INFESTATION_CELLAR_OBJECTIVE, INN_INFESTATION_STOREROOM_OBJECTIVE,
    LAST_LIGHT, OLD_RELAY, Objective, QuestAction, QuestCatalog, QuestDefinition, QuestEvent,
    QuestId, QuestPredicate, RELIGHT_BEACON, REST_BEFORE_THE_RELAY,
    REST_BEFORE_THE_RELAY_OBJECTIVE, SPOKE_TO_AUDITOR, TALKED_TO_NEMI, WORM_NEST,
};
#[cfg(any(test, feature = "test-support"))]
pub use plutonian_content::{
    GREET_THE_CARAVAN, LEARN_TO_COOK, SECOND_LIGHT, TOVANS_CRAFTING, TOVANS_MYCELIUM,
    WAYSTONE_REPAIR,
};

mod journal;
pub(crate) mod predicate;
mod quest;
mod reactions;
#[cfg(any(test, feature = "test-support"))]
mod test_support;

use crate::{
    GameState,
    combat::{CombatSystems, ConfirmedHit},
    content::composition::register_modular,
};
use bevy::prelude::*;

pub use journal::{
    MAX_TRACKED_QUESTS, QuestJournal, QuestOutcome, QuestProgress, QuestStatus, QuestTransition,
    QuestTransitionKind, SavedJournal,
};
pub use plutonian_content::HitQuestAction;
#[cfg(any(test, feature = "test-support"))]
pub use quest::MYCELIUM_GOAL;
pub(crate) use quest::beacon_intensity;
pub use quest::{AutoTrackNewQuests, Beacon, SpawnBeaconLens};
pub(crate) use reactions::{PlayerHitQuestActionSystems, hit_quest_action};
pub use reactions::{QuestActionOnPlayerHit, QuestTransitionSystems};
#[cfg(test)]
pub(crate) use reactions::{react_to_player_hits, record_defeats};
#[cfg(any(test, feature = "test-support"))]
pub use test_support::{
    record_test_craft, restore_test_journal, restore_test_journal_from, test_facts, test_journal,
    test_relay_journal,
};

#[expect(
    clippy::definition_in_module_root,
    reason = "quest registration and ordering stay visible beside the module's exports (#1389)"
)]
pub struct QuestPlugin;

#[expect(
    clippy::definition_in_module_root,
    reason = "quest registration and ordering stay visible beside the module's exports (#1389)"
)]
impl Plugin for QuestPlugin {
    fn build(&self, app: &mut App) {
        register_modular::<FactCatalog>(app);
        register_modular::<QuestCatalog>(app)
            .init_resource::<QuestJournal>()
            .add_message::<ConfirmedHit>()
            .add_message::<QuestTransition>()
            .add_observer(quest::spawn_lens)
            .add_observer(reactions::credit_crafted_output)
            .add_observer(reactions::record_power_learned)
            .add_observer(reactions::record_power_cast)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                (
                    reactions::sync_dead_npcs,
                    reactions::sync_defeat_history,
                    reactions::clear_restore_transitions,
                    quest::effects,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    (
                        reactions::react_to_npc_deaths,
                        reactions::react_to_player_hits.in_set(PlayerHitQuestActionSystems),
                        reactions::record_defeats,
                    )
                        .in_set(CombatSystems::React)
                        .run_if(in_state(GameState::Playing)),
                    // The shared alarm is the trigger, so this runs after
                    // the React phase that raises it and before bed
                    // checkpoints capture the journal: a save taken later
                    // the same night cannot carry a drill the alarm has
                    // already ended. NPC deaths settle inside React first,
                    // so a drill Orren's own death ended keeps the death reason.
                    reactions::react_to_guard_hostility
                        .after(CombatSystems::React)
                        .before(crate::save::BedSaveSet)
                        .run_if(in_state(GameState::Playing)),
                    quest::effects
                        .run_if(in_state(GameState::Playing))
                        .after(crate::interaction::InteractionSystems),
                    reactions::emit_quest_transitions
                        .in_set(QuestTransitionSystems)
                        .after(crate::interaction::InteractionSystems)
                        .after(CombatSystems::React)
                        .after(reactions::react_to_guard_hostility)
                        .after(crate::experience::ExperienceUpdates)
                        .after(crate::save::BedSaveSet)
                        .run_if(in_state(GameState::Playing)),
                ),
            );
    }
}
