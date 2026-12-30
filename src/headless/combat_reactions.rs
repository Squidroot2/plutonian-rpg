//! Same-frame combat reaction ordering against engagement, XP, dialogue UI, and bed checkpoints.

use super::{playing_game, step_until};
use crate::{
    GameState,
    combat::{CombatState, CombatSystems, Dead, Health, Hit},
    content::{Items, NpcId, Placements, Powers, Recipes, Skills},
    dialogue::{Choice, Dialogue},
    experience::Experience,
    guard::{GuardPost, OUTPOST_GROUP},
    headless_harness::{load_session, place_player, tent_bed},
    hostility::Hostility,
    nemi::Nemi,
    player::{CharacterProgress, PlayerWorldExt},
    quest::{
        FIND_YOUR_FOOTING, QuestAction, QuestJournal, QuestOutcome, QuestStatus,
        restore_test_journal,
    },
    save::{RunSave, SaveAtBed, SaveNotice, SaveSlot},
    ui::dialogue_ui::ButtonChoice,
};
use bevy::prelude::*;
use std::{fs, path::PathBuf};

const REACTION_NOTICE: &str = "React phase probe notice";
/// Outside the outpost's 12 m defense radius on open surface ground, so an alarm
/// raised by the reaction does not put `CombatState` into `Engaged` and block a bed save.
const OUTSIDE_OUTPOST_GROUND: Vec3 = Vec3::new(0.0, 0.9, 19.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReactionCase {
    EngagementXpAndDialogue,
    EligibleBedCheckpoint,
}

#[derive(Resource)]
struct ReactionProbe {
    victim: Entity,
    case: ReactionCase,
}

#[derive(Resource, Default)]
struct ReactionObserved {
    saw_dead: bool,
}

/// Registered with `.in_set(CombatSystems::React)` and no other schedule constraints.
fn probe_reaction(
    probe: Res<ReactionProbe>,
    dead: Query<(), With<Dead>>,
    mut journal: ResMut<QuestJournal>,
    mut hostility: ResMut<Hostility>,
    mut dialogue: ResMut<Dialogue>,
    mut observed: ResMut<ReactionObserved>,
) {
    observed.saw_dead = dead.contains(probe.victim);
    match probe.case {
        ReactionCase::EngagementXpAndDialogue => {
            journal
                .record_declared_fact(
                    &crate::quest::test_facts(),
                    crate::quest::FactId::new("reported_find_your_footing"),
                )
                .expect("shipped fact");
            hostility.raise(OUTPOST_GROUP);
            dialogue.show_notice_text(REACTION_NOTICE);
        }
        ReactionCase::EligibleBedCheckpoint => {
            journal
                .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
                .expect("shipped fact");
        }
    }
}

#[test]
pub(super) fn react_phase_test_reaction_precedes_frame_consumers() {
    for case in [
        ReactionCase::EngagementXpAndDialogue,
        ReactionCase::EligibleBedCheckpoint,
    ] {
        run_reaction_case(case);
    }
}

fn run_reaction_case(case: ReactionCase) {
    let mut app = playing_game();
    let start = match case {
        ReactionCase::EngagementXpAndDialogue => Vec3::new(0.0, 0.9, 4.0),
        ReactionCase::EligibleBedCheckpoint => OUTSIDE_OUTPOST_GROUND,
    };
    place_player(&mut app, start);
    app.world_mut().resource_mut::<Dialogue>().clear();
    if case == ReactionCase::EngagementXpAndDialogue {
        stage_drill_before_report(&mut app);
    }
    app.update();
    app.update();

    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing,
        "{case:?}: probe frame starts in Playing"
    );
    assert_eq!(
        *app.world().resource::<CombatState>(),
        CombatState::Clear,
        "{case:?}: combat starts clear"
    );
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(OUTPOST_GROUP),
        "{case:?}: outpost starts friendly"
    );
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .pending_completion_xp(),
        0,
        "{case:?}: baseline completion XP settles before the probe frame"
    );

    let mut expected_xp = *app.world().actor_data::<Experience>();
    if case == ReactionCase::EngagementXpAndDialogue {
        assert!(!app.world().resource::<Dialogue>().is_open());
        assert_eq!(
            count_dialogue_buttons(&mut app),
            0,
            "{case:?}: no dialogue buttons rendered before the probe"
        );
        let reward = app
            .world()
            .resource::<QuestJournal>()
            .completion_reward(FIND_YOUR_FOOTING)
            .expect("footing drill carries a completion reward");
        assert!(reward > 0);
        let mut expected_progress = *app.world().actor_data::<CharacterProgress>();
        expected_xp.gain(reward, &mut expected_progress);
    } else {
        assert!(
            !app.world()
                .resource::<QuestJournal>()
                .has_fact(crate::quest::TALKED_TO_NEMI),
            "{case:?}: baseline journal must not already carry the probe fact"
        );
    }

    let victim = app.world_mut().spawn(Health::new(10.0)).id();
    let player = app.world().player_entity();
    app.insert_resource(ReactionProbe { victim, case })
        .init_resource::<ReactionObserved>()
        .add_systems(Update, probe_reaction.in_set(CombatSystems::React));
    app.world_mut().write_message(Hit {
        source: player,
        target: victim,
        damage: 50,
        contact: None,
    });
    if case == ReactionCase::EligibleBedCheckpoint {
        let bed = tent_bed(app.world_mut());
        app.world_mut().write_message(SaveAtBed::new(bed));
    }
    app.update();

    assert!(
        app.world().resource::<ReactionObserved>().saw_dead,
        "{case:?}: React system must observe the resolved Dead marker on the hit frame"
    );
    assert!(app.world().get::<Dead>(victim).is_some());
    match case {
        ReactionCase::EngagementXpAndDialogue => {
            assert_eq!(
                *app.world().resource::<CombatState>(),
                CombatState::Engaged,
                "engagement must observe the alarm set by the React system on the same frame"
            );
            let journal = app.world().resource::<QuestJournal>();
            assert!(journal.is_complete(FIND_YOUR_FOOTING));
            assert_eq!(
                journal.pending_completion_xp(),
                0,
                "XP award must drain the React system's completion XP on the same frame"
            );
            assert_eq!(
                *app.world().actor_data::<Experience>(),
                expected_xp,
                "XP award must pay the React system's quest reward on the same frame"
            );
            assert_eq!(
                app.world().resource::<Dialogue>().text(),
                Some(REACTION_NOTICE)
            );
            assert!(
                dialogue_has_choice(&mut app, Choice::Continue),
                "dialogue rendering must render the React system's notice on the same frame"
            );
        }
        ReactionCase::EligibleBedCheckpoint => {
            assert_eq!(
                *app.world().resource::<CombatState>(),
                CombatState::Clear,
                "checkpoint capture on this frame must be eligible"
            );
            assert_eq!(
                app.world().resource::<SaveNotice>().text,
                Some("Game saved.")
            );
            let world = app.world();
            let checkpoint = world
                .resource::<RunSave>()
                .checkpoint()
                .expect("eligible bed save writes a checkpoint on the reaction frame");
            assert!(
                checkpoint.journal().has_fact(crate::quest::TALKED_TO_NEMI),
                "the saved journal must capture the React system's journal write, not stale state"
            );
        }
    }
}

fn stage_drill_before_report(app: &mut App) {
    let mut journal = app.world_mut().resource_mut::<QuestJournal>();
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("accepted_find_your_footing"),
        )
        .expect("shipped fact");
    for action in [
        QuestAction::RanToBeacon,
        QuestAction::SprintedToDummy,
        QuestAction::DodgedBesideDummy,
        QuestAction::ReachedTrainingGround,
        QuestAction::JumpedNarrowFissure,
        QuestAction::SprintJumpedWideFissure,
    ] {
        journal.record(action);
    }
    assert!(journal.expects_fact(crate::quest::FactId::new("reported_find_your_footing")));
}

fn count_dialogue_buttons(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query::<&ButtonChoice>().iter(world).count()
}

fn dialogue_has_choice(app: &mut App, expected: Choice) -> bool {
    let world = app.world_mut();
    world
        .query::<&ButtonChoice>()
        .iter(world)
        .any(|button| button.choice == expected)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BedHitCase {
    KeeperAlarm,
    GuardDeathAndAlarm,
}

#[test]
pub(super) fn hit_on_bed_request_frame_saves_current_alarm_and_journal() {
    let hostile_reason = run_bed_hit_case(BedHitCase::KeeperAlarm, None);
    run_bed_hit_case(BedHitCase::GuardDeathAndAlarm, Some(&hostile_reason));
}

/// Drives one hit and a bed save request on the same frame, verifies capture,
/// then reloads from disk and verifies the restored session, returning the live failure reason.
fn run_bed_hit_case(case: BedHitCase, hostile_reason: Option<&str>) -> String {
    let mut app = playing_game();
    stage_active_footing(&mut app);
    let (target, damage) = match case {
        BedHitCase::KeeperAlarm => (nemi_entity(app.world_mut()), 1),
        BedHitCase::GuardDeathAndAlarm => (east_guard(app.world_mut()), u16::MAX),
    };
    let player = app.world().player_entity();
    let bed = tent_bed(app.world_mut());
    app.world_mut().write_message(Hit {
        source: player,
        target,
        damage,
        contact: None,
    });
    app.world_mut().write_message(SaveAtBed::new(bed));
    app.update();

    let live_reason = assert_bed_capture(&app, case, target, hostile_reason);
    assert_restored_session(&mut app, case, &live_reason);
    live_reason
}

fn stage_active_footing(app: &mut App) {
    {
        let mut journal = app.world_mut().resource_mut::<QuestJournal>();
        journal
            .record_declared_fact(
                &crate::quest::test_facts(),
                crate::quest::FactId::new("accepted_find_your_footing"),
            )
            .expect("shipped fact");
        journal.record(QuestAction::RanToBeacon);
    }
    place_player(app, OUTSIDE_OUTPOST_GROUND);
    app.update();
    step_until(app, 20, |world| {
        world.resource::<QuestJournal>().pending_completion_xp() == 0
    });
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
    assert_eq!(*app.world().resource::<CombatState>(), CombatState::Clear);
    assert!(
        !app.world()
            .resource::<Hostility>()
            .is_hostile(OUTPOST_GROUP)
    );
    let journal = app.world().resource::<QuestJournal>();
    assert!(!journal.guard_hostile());
    assert!(!journal.has_occurred(QuestAction::AttackedNemi));
    assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Active));
}

fn assert_bed_capture(
    app: &App,
    case: BedHitCase,
    target: Entity,
    hostile_reason: Option<&str>,
) -> String {
    assert_eq!(
        *app.world().resource::<CombatState>(),
        CombatState::Clear,
        "{case:?}: checkpoint capture stays eligible after the hit"
    );
    assert_eq!(
        app.world().resource::<SaveNotice>().text,
        Some("Game saved.")
    );
    assert!(
        app.world()
            .resource::<Hostility>()
            .is_hostile(OUTPOST_GROUP),
        "{case:?}: the hit raised the shared guard alarm"
    );
    let world = app.world();
    let live_journal = world.resource::<QuestJournal>();
    assert!(live_journal.guard_hostile());
    assert_eq!(
        live_journal.status(FIND_YOUR_FOOTING),
        Some(QuestStatus::Failed)
    );
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed request on the hit frame writes a checkpoint");
    let saved_journal = restore_test_journal(checkpoint.journal());
    assert_eq!(
        saved_journal.status(FIND_YOUR_FOOTING),
        Some(QuestStatus::Failed),
        "{case:?}: saved checkpoint must not carry the pre-reaction active drill"
    );
    let live_reason = drill_failure_reason(live_journal).expect("live drill failure reason");
    assert_eq!(
        drill_failure_reason(&saved_journal),
        Some(live_reason),
        "{case:?}: saved checkpoint failure matches the settled live journal"
    );
    assert!(persisted_guards_hostile(app));

    match case {
        BedHitCase::KeeperAlarm => {
            assert!(
                world.get::<Dead>(target).is_none(),
                "keeper survives the nonlethal alarm hit"
            );
            assert!(
                live_journal.has_occurred(QuestAction::AttackedNemi)
                    && checkpoint.journal().has_occurred(QuestAction::AttackedNemi)
                    && saved_journal.has_occurred(QuestAction::AttackedNemi),
                "AttackedNemi must be recorded in live and saved journals on the hit frame"
            );
        }
        BedHitCase::GuardDeathAndAlarm => {
            assert!(
                world.get::<Dead>(target).is_some(),
                "Orren died on the hit frame"
            );
            assert!(
                live_journal.is_npc_dead(NpcId::Orren),
                "live journal records Orren's death on the hit frame"
            );
            let hostile = hostile_reason.expect("alarm-only failure reason");
            assert_ne!(
                live_reason, hostile,
                "death precedence must select a failure reason other than the alarm's"
            );
        }
    }
    live_reason.to_owned()
}

/// Loads the written `.save` from disk into a fresh `RunSave`, reloads the session,
/// and asserts the restored alarm, engagement, journal, and actor death state.
fn assert_restored_session(app: &mut App, case: BedHitCase, expected_reason: &str) {
    let save_path = checkpoint_save_path(app);
    let directory = save_path
        .parent()
        .expect("checkpoint file has a parent directory")
        .to_path_buf();
    let mut slot = SaveSlot::open(Some(directory));
    let index = slot
        .entries
        .iter()
        .position(|entry| entry.path == save_path)
        .expect("written checkpoint listed in save slot");
    let mut run = RunSave::default();
    {
        let world = app.world();
        assert!(
            slot.load_into(
                index,
                &mut run,
                crate::content::SaveCatalogs {
                    areas: &crate::content::test_areas(),
                    items: world.resource::<Items>(),
                    shops: world.resource::<crate::content::Shops>(),
                    npcs: world.resource::<crate::content::Npcs>(),
                    placements: world.resource::<Placements>(),
                    powers: world.resource::<Powers>(),
                    recipes: world.resource::<Recipes>(),
                    skills: world.resource::<Skills>(),
                    quests: crate::content::test_quests(),
                    facts: crate::content::test_facts(),
                },
            ),
            "written .save file loads from disk through SaveSlot"
        );
    }
    app.insert_resource(run);
    load_session(app);

    let target = match case {
        BedHitCase::KeeperAlarm => nemi_entity(app.world_mut()),
        BedHitCase::GuardDeathAndAlarm => east_guard(app.world_mut()),
    };
    let world = app.world();
    assert_eq!(
        *world.resource::<State<GameState>>().get(),
        GameState::Playing
    );
    assert!(
        world.resource::<Hostility>().is_hostile(OUTPOST_GROUP),
        "{case:?}: reloaded session restores hostile alarm, not reset_session's default"
    );
    assert_eq!(
        *world.resource::<CombatState>(),
        CombatState::Engaged,
        "{case:?}: restored alarm engages combat at the in-outpost checkpoint arrival"
    );
    let journal = world.resource::<QuestJournal>();
    assert!(journal.guard_hostile());
    assert_eq!(journal.status(FIND_YOUR_FOOTING), Some(QuestStatus::Failed));
    assert_eq!(
        drill_failure_reason(journal),
        Some(expected_reason),
        "{case:?}: reloaded journal failure reason matches pre-save settled journal"
    );

    match case {
        BedHitCase::KeeperAlarm => {
            assert!(world.get::<Dead>(target).is_none());
            assert!(journal.has_occurred(QuestAction::AttackedNemi));
            assert!(!journal.is_npc_dead(NpcId::Orren));
        }
        BedHitCase::GuardDeathAndAlarm => {
            assert!(world.get::<Dead>(target).is_some());
            assert!(journal.is_npc_dead(NpcId::Orren));
        }
    }
}

fn east_guard(world: &mut World) -> Entity {
    world
        .query::<(Entity, &GuardPost)>()
        .iter(world)
        .find_map(|(entity, post)| (*post == GuardPost::East).then_some(entity))
        .expect("Orren stands at the east guard post")
}

fn nemi_entity(world: &mut World) -> Entity {
    world
        .query_filtered::<Entity, With<Nemi>>()
        .single(world)
        .expect("campaign spawns one Nemi")
}

fn drill_failure_reason(journal: &QuestJournal) -> Option<&str> {
    journal
        .entries()
        .find(|(quest, _)| quest.id == FIND_YOUR_FOOTING)
        .and_then(|(_, progress)| match &progress.outcome {
            QuestOutcome::Failed(reason) => Some(reason.as_str()),
            _ => None,
        })
}

fn checkpoint_save_path(app: &App) -> PathBuf {
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("headless save directory");
    let saves: Vec<_> = fs::read_dir(directory)
        .expect("read headless save directory")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "save"))
        .collect();
    assert_eq!(
        saves.len(),
        1,
        "expected one fresh checkpoint file in the isolated save directory"
    );
    saves.into_iter().next().expect("one checkpoint path")
}

fn persisted_guards_hostile(app: &App) -> bool {
    let json =
        crate::save::read_document(&checkpoint_save_path(app)).expect("read persisted checkpoint");
    json["world"]["hostile_groups"]
        .as_object()
        .expect("hostile groups in checkpoint document")
        .contains_key(OUTPOST_GROUP.id.as_str())
}
