use super::{
    FactCatalog, PlayerHitQuestActionSystems, QuestCatalog, QuestJournal, QuestTransition,
    QuestTransitionSystems, reactions,
};
use crate::{
    GameState,
    combat::{CombatSystems, ConfirmedHit},
    content::composition::register_modular,
};
use bevy::prelude::*;

pub struct QuestPlugin;

/// Brings a restored journal up to date with the world on entering play.
/// Readers of the restored result order after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct QuestRestoreSystems;

impl Plugin for QuestPlugin {
    fn build(&self, app: &mut App) {
        register_modular::<FactCatalog>(app);
        register_modular::<QuestCatalog>(app)
            .init_resource::<QuestJournal>()
            .add_message::<ConfirmedHit>()
            .add_message::<QuestTransition>()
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
                )
                    .chain()
                    .in_set(QuestRestoreSystems),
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

/// Whether newly started quests join the tracked list automatically.
/// Loading reads it before a fresh journal is created; toggling it in
/// play reaches the live journal through the settings UI.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct AutoTrackNewQuests(pub bool);

#[cfg(any(test, feature = "test-support"))]
pub const MYCELIUM_GOAL: u32 = 5;
