use super::{
    FactCatalog, PlayerHitQuestActionSystems, QuestCatalog, QuestJournal, QuestTransition,
    QuestTransitionSystems, reactions,
};
use crate::{
    GameState,
    combat::{CombatSystems, ConfirmedHit},
    content::composition::register_modular,
    world::SessionEntity,
};
use bevy::prelude::*;

pub struct QuestPlugin;

impl Plugin for QuestPlugin {
    fn build(&self, app: &mut App) {
        register_modular::<FactCatalog>(app);
        register_modular::<QuestCatalog>(app)
            .init_resource::<QuestJournal>()
            .add_message::<ConfirmedHit>()
            .add_message::<QuestTransition>()
            .add_observer(spawn_lens)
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
                    effects,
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
                    effects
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

/// Whether newly started quests join the tracked list automatically.
/// Loading reads it before a fresh journal is created; toggling it in
/// play reaches the live journal through the settings UI.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct AutoTrackNewQuests(pub bool);

#[cfg(any(test, feature = "test-support"))]
pub const MYCELIUM_GOAL: u32 = 5;

#[derive(Component)]
pub struct Beacon;
#[derive(Component)]
struct BeaconLens;
#[derive(Event)]
pub struct SpawnBeaconLens(pub Vec3);
fn spawn_lens(
    event: On<SpawnBeaconLens>,
    mut commands: Commands,
    quest: Res<QuestJournal>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        SessionEntity,
        BeaconLens,
        Beacon,
        Mesh3d(meshes.add(Sphere::new(0.65))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.04, 0.1, 0.13),
            emissive: beacon_emissive(quest.beacon_powered()),
            ..default()
        })),
        Transform::from_translation(event.0),
    ));
}

pub(crate) fn beacon_intensity(powered: bool) -> f32 {
    if powered { 450_000.0 } else { 0.0 }
}

fn beacon_emissive(powered: bool) -> LinearRgba {
    if powered {
        LinearRgba::rgb(3.0, 15.0, 20.0)
    } else {
        LinearRgba::BLACK
    }
}

fn effects(
    quest: Res<QuestJournal>,
    mut beacons: Query<&mut PointLight, With<Beacon>>,
    lens: Query<&MeshMaterial3d<StandardMaterial>, With<BeaconLens>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut seen_revision: Local<Option<u64>>,
) {
    if *seen_revision == Some(quest.revision()) {
        return;
    }
    let powered = quest.beacon_powered();
    for mut light in &mut beacons {
        light.intensity = beacon_intensity(powered);
    }
    for handle in &lens {
        if let Some(mut material) = materials.get_mut(&handle.0) {
            material.emissive = beacon_emissive(powered);
        }
    }
    *seen_revision = Some(quest.revision());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GameState;
    use crate::combat::ActorDefeated;
    use crate::quest::*;

    #[test]
    fn beacon_effects_track_the_journal_revision() {
        let mut app = App::new();
        app.add_message::<ActorDefeated>();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::asset::AssetPlugin::default(),
            QuestPlugin,
        ))
        .insert_state(GameState::Playing)
        .init_asset::<StandardMaterial>()
        .insert_resource(crate::content::test_npcs())
        .insert_resource(test_journal());
        let beacon = app
            .world_mut()
            .spawn((
                Beacon,
                PointLight {
                    intensity: 0.0,
                    ..default()
                },
            ))
            .id();
        app.update();

        // Drift introduced without a journal change is left alone.
        app.world_mut()
            .get_mut::<PointLight>(beacon)
            .expect("beacon light")
            .intensity = 999.0;
        app.update();
        assert_eq!(
            app.world()
                .get::<PointLight>(beacon)
                .expect("beacon light")
                .intensity,
            999.0,
            "an unchanged revision must not rerun the beacon effects"
        );

        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record_fact(TALKED_TO_NEMI);
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record(QuestAction::RecoveredCore);
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .bypass_change_detection()
            .record_fact(FactId::new("returned_beacon_core"));
        app.update();
        assert!(app.world().resource::<QuestJournal>().beacon_powered());
        assert_eq!(
            app.world()
                .get::<PointLight>(beacon)
                .expect("beacon light")
                .intensity,
            beacon_intensity(true),
            "a revision bump must rerun the beacon effects"
        );
    }
}
