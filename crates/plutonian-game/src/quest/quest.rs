use super::{FactCatalog, QuestAction, QuestCatalog, QuestJournal, QuestTransition};
use crate::{
    GameState,
    combat::{ActorDefeated, CombatSystems, ConfirmedHit, Dead, Health},
    content::composition::register_modular,
    content::{NpcId, Npcs, Placements},
    crafting::Crafted,
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    guard::OUTPOST_GROUP,
    hostility::Hostility,
    inventory::PowerLearned,
    powers::PowerCast,
    save::RunSave,
    world::SessionEntity,
};
use bevy::prelude::*;

pub struct QuestPlugin;

/// Whether newly started quests join the tracked list automatically.
/// Loading reads it before a fresh journal is created; toggling it in
/// play reaches the live journal through the settings UI.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct AutoTrackNewQuests(pub bool);

#[cfg(any(test, feature = "test-support"))]
pub const MYCELIUM_GOAL: u32 = 5;

/// System set that drains pending [`QuestTransition`] entries from
/// [`QuestJournal`] into Bevy messages during `GameState::Playing`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct QuestTransitionSystems;

#[derive(Component)]
pub struct Beacon;
#[derive(Component)]
struct BeaconLens;
/// System set for recording [`QuestActionOnPlayerHit`] on confirmed player hits.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PlayerHitQuestActionSystems;

/// Records the configured [`QuestAction`] when the player lands a confirmed hit on this actor.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct QuestActionOnPlayerHit(pub QuestAction);

use super::HitQuestAction;

/// Map a closed catalog hit-action identity to its runtime quest action.
pub(crate) const fn hit_quest_action(action: HitQuestAction) -> QuestAction {
    match action {
        HitQuestAction::AttackedNemi => QuestAction::AttackedNemi,
    }
}

#[derive(Event)]
pub struct SpawnBeaconLens(pub Vec3);
impl Plugin for QuestPlugin {
    fn build(&self, app: &mut App) {
        register_modular::<FactCatalog>(app);
        register_modular::<QuestCatalog>(app)
            .init_resource::<QuestJournal>()
            .add_message::<ConfirmedHit>()
            .add_message::<QuestTransition>()
            .add_observer(spawn_lens)
            .add_observer(credit_crafted_output)
            .add_observer(record_power_learned)
            .add_observer(record_power_cast)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                (
                    sync_dead_npcs,
                    sync_defeat_history,
                    clear_restore_transitions,
                    effects,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    (
                        react_to_npc_deaths,
                        react_to_player_hits.in_set(PlayerHitQuestActionSystems),
                        record_defeats,
                    )
                        .in_set(CombatSystems::React)
                        .run_if(in_state(GameState::Playing)),
                    // The shared alarm is the trigger, so this runs after
                    // the React phase that raises it and before bed
                    // checkpoints capture the journal: a save taken later
                    // the same night cannot carry a drill the alarm has
                    // already ended. NPC deaths settle inside React first,
                    // so a drill Orren's own death ended keeps the death reason.
                    react_to_guard_hostility
                        .after(CombatSystems::React)
                        .before(crate::save::BedSaveSet)
                        .run_if(in_state(GameState::Playing)),
                    effects
                        .run_if(in_state(GameState::Playing))
                        .after(crate::interaction::InteractionSystems),
                    emit_quest_transitions
                        .in_set(QuestTransitionSystems)
                        .after(crate::interaction::InteractionSystems)
                        .after(CombatSystems::React)
                        .after(react_to_guard_hostility)
                        .after(crate::experience::ExperienceUpdates)
                        .after(crate::save::BedSaveSet)
                        .run_if(in_state(GameState::Playing)),
                ),
            );
    }
}

fn clear_restore_transitions(mut journal: ResMut<QuestJournal>) {
    if !journal.pending_transitions().is_empty() {
        journal
            .bypass_change_detection()
            .clear_pending_transitions();
    }
}

fn emit_quest_transitions(
    mut journal: ResMut<QuestJournal>,
    mut writer: MessageWriter<QuestTransition>,
) {
    if journal.pending_transitions().is_empty() {
        return;
    }
    for transition in journal.bypass_change_detection().take_transitions() {
        writer.write(transition);
    }
}

fn credit_crafted_output(event: On<Crafted>, mut journal: ResMut<QuestJournal>) {
    journal.record_craft(event.item, event.quantity);
}

fn record_power_learned(event: On<PowerLearned>, mut journal: ResMut<QuestJournal>) {
    journal.record_learned_power(event.power);
}

fn record_power_cast(event: On<PowerCast>, mut journal: ResMut<QuestJournal>) {
    journal.record_cast_power(event.power);
}

/// Credit each confirmed defeat of a placed encounter to every authored
/// defeat requirement naming its placement. Restored corpses never emit
/// `ActorDefeated`, so area reconstruction and reloads cannot re-credit.
pub(crate) fn record_defeats(
    mut defeats: MessageReader<ActorDefeated>,
    encounters: Query<&crate::save::EncounterId>,
    mut journal: ResMut<QuestJournal>,
) {
    for ActorDefeated(entity) in defeats.read() {
        if let Ok(crate::save::EncounterId::Added(id)) = encounters.get(*entity)
            && journal.can_earn_defeat_credit(*id)
        {
            journal.record_defeat(*id);
        }
    }
}

/// At session start, reconcile `Always`-window defeat requirements with
/// the persistent encounter facts: the corpses restored into the resident
/// Area, the records kept for absent Areas, and the checkpoint's own
/// encounter records.
fn sync_defeat_history(
    encounters: Query<(&crate::save::EncounterId, Has<Dead>)>,
    records: Res<crate::save::LiveAreaRecords>,
    run: Option<Res<RunSave>>,
    mut journal: ResMut<QuestJournal>,
) {
    let mut defeated = records.defeated_encounters();
    for (id, dead) in &encounters {
        if dead && let crate::save::EncounterId::Added(content) = id {
            defeated.insert(*content);
        }
    }
    if let Some(checkpoint) = run.as_deref().and_then(RunSave::checkpoint) {
        defeated.extend(checkpoint.dead_added_encounters());
    }
    journal.sync_defeat_history(&defeated);
}

pub(crate) fn react_to_player_hits(
    mut hits: MessageReader<ConfirmedHit>,
    players: Query<(), With<crate::player::Player>>,
    targets: Query<&QuestActionOnPlayerHit>,
    mut journal: ResMut<QuestJournal>,
) {
    for hit in hits.read() {
        if !players.contains(hit.source) {
            continue;
        }
        if let Ok(&QuestActionOnPlayerHit(action)) = targets.get(hit.target) {
            journal.record(action);
        }
    }
}

fn sync_dead_npcs(
    mut journal: ResMut<QuestJournal>,
    npcs: Query<(&NpcId, &Health, Has<Dead>)>,
    placements: Option<Res<Placements>>,
    run: Option<Res<RunSave>>,
) {
    let world_dead: Vec<NpcId> = npcs
        .iter()
        .filter(|(_, health, dead)| *dead || health.is_empty())
        .map(|(&id, _, _)| id)
        .collect();
    let checkpoint = run.as_deref().and_then(RunSave::checkpoint);
    // Guards save as encounters, not checkpoint NPC records, so their
    // deaths are recovered through the authored posts. `all_dead_npcs`
    // is the checkpoint's one saved-death list, shared with load-time
    // seeding, whatever order actor restoration runs in beside this sync.
    // Without placements only the NPC records can be read.
    let saved_dead: Vec<NpcId> = match (checkpoint, placements.as_deref()) {
        (Some(snapshot), Some(placements)) => snapshot.all_dead_npcs(placements),
        (Some(snapshot), None) => snapshot.dead_npcs().collect(),
        _ => Vec::new(),
    };
    journal.sync_dead_npcs(world_dead.into_iter().chain(saved_dead));
    if let Some(checkpoint) = checkpoint {
        journal.sync_guard_hostility(checkpoint.guards_hostile());
    }
}

/// Mirror the shared guard alarm into the journal after the React phase
/// settles, failing Orren's active drill before bed checkpoints
/// capture the journal. NPC deaths are recorded inside React first,
/// so a drill Orren's own death ended keeps the death reason over the
/// alarm's. The journal's own flag is the comparison, so a journal
/// restored from a checkpoint re-syncs on its first frame
/// even though this system has already seen the alarm state.
fn react_to_guard_hostility(hostility: Option<Res<Hostility>>, mut journal: ResMut<QuestJournal>) {
    // Apps without the hostility plugin carry no alarm to mirror.
    if let Some(hostility) = hostility.as_deref()
        && journal.guard_hostile() != hostility.is_hostile(OUTPOST_GROUP)
    {
        journal.sync_guard_hostility(hostility.is_hostile(OUTPOST_GROUP));
    }
}

fn react_to_npc_deaths(
    mut defeats: MessageReader<ActorDefeated>,
    npcs: Query<&NpcId>,
    catalog: Res<Npcs>,
    mut journal: ResMut<QuestJournal>,
    dialogue_catalog: Option<Res<DialogueCatalog>>,
    mut dialogue: Option<ResMut<Dialogue>>,
) {
    let mut doom = false;
    for &ActorDefeated(entity) in defeats.read() {
        if let Ok(&npc) = npcs.get(entity)
            && journal.record_npc_death(npc, catalog.name(npc))
        {
            doom = true;
        }
    }
    if doom && let (Some(catalog), Some(dialogue)) = (dialogue_catalog, dialogue.as_deref_mut()) {
        dialogue.show_notice(&catalog, NoticeId::QuestMainThreadBroken);
    }
}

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
    use crate::content::AreaId;
    use crate::content::ContentId;
    use crate::enemy::EncounterClass;
    use crate::experience::ExperienceReward;
    use crate::interaction::CorpseLoot;
    use crate::quest::test_support::{
        advance_footing, journal_accepting_footing, quest_with_dependency,
    };
    use crate::quest::*;
    use crate::save::{EncounterId, LiveAreaRecords, capture_area_records};
    use crate::world::WorldLayout;
    use bevy::ecs::system::RunSystemOnce;
    use plutonian_content::{Condition, test_support::defeat_fixture_quest};

    #[test]
    fn restoring_infers_only_always_credit_from_resident_and_absent_records() {
        let windows = [
            ("always", "Always"),
            ("from_start", "FromQuestStart"),
            ("current", "CurrentObjective"),
        ];
        let mut catalog = crate::content::composition::shipped::<QuestCatalog>();
        catalog.quests_mut().extend(windows.map(|(id, window)| {
            defeat_fixture_quest(
                id,
                "SessionStart",
                &format!(
                    r#"(id: "prep", title: "Hunt", directions: "Go.",
                        transitions: [(when: Defeated(placements: ["earned", "absent", "resident"],
                            window: {window}), to: Complete)])"#
                ),
            )
        }));
        catalog.validate().expect("fixture catalog validates");
        let mut journal =
            QuestJournal::new_with_auto_track(catalog.clone(), WorldLayout::Campaign, true);
        journal.record_defeat(ContentId::new("earned"));
        let restored =
            restore_test_journal_from(catalog, WorldLayout::Campaign, &journal.snapshot())
                .expect("partial credit restores");

        let mut world = World::new();
        world.insert_resource(crate::content::test_npcs());
        world.init_resource::<LiveAreaRecords>();
        let corpse = |name| {
            (
                EncounterId::Added(ContentId::new(name)),
                EncounterClass::Consequential,
                Transform::default(),
                Health::new(1.0),
                CorpseLoot {
                    stacks: Vec::new(),
                    scrip: 0,
                    area: AreaId::NivalisBasin,
                },
                ExperienceReward::new(1),
                Dead,
            )
        };
        let absent = world.spawn(corpse("absent")).id();
        capture_area_records(&mut world, AreaId::NivalisBasin);
        world.despawn(absent);
        world.spawn(corpse("resident"));
        world.insert_resource(restored);

        for _ in 0..2 {
            world
                .run_system_once(sync_defeat_history)
                .expect("reconcile defeat history");
            let journal = world.resource::<QuestJournal>();
            for ((id, window), credited) in windows.into_iter().zip([3, 1, 1]) {
                let id = QuestId::new(id);
                assert_eq!(journal.defeat_count(id, "prep"), credited, "{window}");
                assert_eq!(journal.is_complete(id), credited == 3, "{window}");
            }
        }
        let mut journal = world.resource_mut::<QuestJournal>();
        let reward = journal
            .completion_reward(QuestId::new("always"))
            .expect("fixture reward");
        assert_eq!(journal.take_completion_xp(), reward);
    }

    #[test]
    fn the_guard_alarm_reaction_fails_the_drill_and_a_restored_journal_resyncs() {
        let mut journal = journal_accepting_footing();
        assert_eq!(advance_footing(&mut journal, 1), 0);
        let friendly = journal.snapshot();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(GameState::Playing)
            .add_message::<ActorDefeated>()
            .insert_resource(Hostility::default())
            .insert_resource(journal)
            .add_systems(
                Update,
                react_to_guard_hostility.run_if(in_state(GameState::Playing)),
            );
        app.world_mut()
            .resource_mut::<Hostility>()
            .raise(OUTPOST_GROUP);
        app.update();
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
        assert!(!journal.is_tracked(FIND_YOUR_FOOTING));

        // Rollback replaces the journal with the friendly checkpoint's
        // own and clears the alarm: the restored drill is active again
        // and the reaction re-derives its state from the pair.
        let restored = restore_test_journal(&friendly);
        app.world_mut().insert_resource(Hostility::default());
        app.world_mut().insert_resource(restored);
        app.update();
        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
        assert!(journal.expects(QuestAction::SprintedToDummy));
        assert!(journal.is_tracked(FIND_YOUR_FOOTING));
    }

    #[test]
    fn shared_death_path_fails_quest_and_shows_doom_notice() {
        let mut catalog = crate::content::composition::shipped::<QuestCatalog>();
        catalog.quests_mut().push(quest_with_dependency(
            QuestId::new("tovan_critical"),
            vec![Condition::SessionStart],
            true,
        ));
        let journal = QuestJournal::new_with_auto_track(catalog, WorldLayout::Campaign, true);
        let dialogue_catalog = crate::dialogue::test_catalog();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(GameState::Playing)
            .add_message::<ActorDefeated>()
            .insert_resource(journal)
            .insert_resource(crate::content::test_npcs())
            .insert_resource(dialogue_catalog.clone())
            .init_resource::<Dialogue>()
            .add_systems(
                Update,
                react_to_npc_deaths.run_if(in_state(GameState::Playing)),
            );

        let tovan = app.world_mut().spawn(NpcId::Tovan).id();
        app.world_mut().write_message(ActorDefeated(tovan));
        app.update();

        let journal = app.world().resource::<QuestJournal>();
        assert_eq!(
            journal.status(QuestId::new("tovan_critical")),
            Some(QuestStatus::Failed)
        );
        let dialogue = app.world().resource::<Dialogue>();
        assert_eq!(
            dialogue.text(),
            Some(dialogue_catalog.notice_text(NoticeId::QuestMainThreadBroken))
        );
    }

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
