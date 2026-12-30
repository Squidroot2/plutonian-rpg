use super::common::*;
use crate::combat::CombatState;

fn preview(world: &mut World, bed: Entity, mode: RestMode) -> RestPreview {
    world
        .run_system_once(move |previews: RestPreviews| previews.preview(bed, mode))
        .expect("preview system runs")
}

/// Refusals and eligible nights come from one gameplay preview, so the menu
/// needs no gate of its own: bed rules, the inn's authored refusal, and
/// combat all match what the coordinator enforces at commit.
#[test]
fn preview_refuses_exactly_what_the_coordinator_refuses() {
    let dir = TestDirectory::new();
    let (mut world, tent, player, _) = bed_world(dir.path());
    let instance = world
        .spawn(AreaInstance::for_test(AreaId::NivalisBasin))
        .id();
    let ordinary = world.spawn((Bed, AreaMember(instance))).id();
    let unknown = world
        .spawn(CheckpointBed(crate::content::ContentId::new(
            "no_such_checkpoint_bed",
        )))
        .id();
    let wrong_area = world.spawn(CheckpointBed(TEST_WORM_NEST_BED)).id();
    let inn = world.spawn(CheckpointBed(CROSSING_INN_BED)).id();
    let not_a_bed = world.spawn_empty().id();
    let inn_area = world
        .resource::<crate::content::Areas>()
        .bed(CROSSING_INN_BED)
        .expect("inn bed is authored")
        .area;

    // (bed, mode, refused) before the inn hand-in.
    let at_tent = [
        (tent, RestMode::Sleep, false),
        (tent, RestMode::SleepAndSave, false),
        (ordinary, RestMode::Sleep, false),
        (ordinary, RestMode::SleepAndSave, true),
        (unknown, RestMode::Sleep, true),
        (unknown, RestMode::SleepAndSave, true),
        (wrong_area, RestMode::Sleep, true),
        (wrong_area, RestMode::SleepAndSave, true),
        (not_a_bed, RestMode::Sleep, true),
    ];
    for (bed, mode, refused) in at_tent {
        assert_eq!(
            preview(&mut world, bed, mode).is_refused(),
            refused,
            "{mode:?} at a staged bed"
        );
    }

    world.insert_resource(CombatState::Engaged);
    for mode in [RestMode::Sleep, RestMode::SleepAndSave] {
        assert!(preview(&mut world, tent, mode).is_refused(), "in combat");
    }
    world.insert_resource(CombatState::Clear);

    world.get_mut::<Player>(player).expect("player").area = inn_area;
    for mode in [RestMode::Sleep, RestMode::SleepAndSave] {
        assert!(
            preview(&mut world, inn, mode).is_refused(),
            "the inn bed refuses before the hand-in"
        );
    }
}

/// A preview reads the live player and journal but never writes them, and
/// reports the projected pools including a level the rest itself earns.
#[test]
fn preview_projects_spendable_points_without_changing_anything() {
    let dir = TestDirectory::new();
    let (mut world, bed, player, _) = bed_world(dir.path());

    // Nothing to spend and no rest quest waiting: a plain night.
    assert!(matches!(
        preview(&mut world, bed, RestMode::Sleep),
        RestPreview::NoSpendablePoints
    ));

    complete_last_light(&mut world);
    let staged = stage_banked_rest(&mut world, player);
    let (expected_experience, expected_progress) = projected_after_rest(&world, player);
    assert!(expected_progress.level > staged.1.level);

    for mode in [RestMode::Sleep, RestMode::SleepAndSave] {
        let RestPreview::Allocation(inputs) = preview(&mut world, bed, mode) else {
            panic!("a rest-earned level offers both pools in {mode:?}");
        };
        assert_eq!(inputs.progress, expected_progress);
        assert!(inputs.progress.unspent > 0 && inputs.progress.skill_unspent > 0);
        assert_eq!(
            Some(&inputs.ranks),
            world.get::<AttributeRanks>(player),
            "the draft starts from the live ranks"
        );
        inputs
            .draft(world.resource::<Skills>())
            .expect("previewed inputs form a valid draft");
    }

    assert_eq!(world.get::<Experience>(player), Some(&staged.0));
    assert_ne!(world.get::<Experience>(player), Some(&expected_experience));
    assert_eq!(world.get::<CharacterProgress>(player), Some(&staged.1));
    // The rest quest is still waiting: the preview recorded nothing live.
    assert_eq!(
        world
            .resource::<QuestJournal>()
            .status(REST_BEFORE_THE_RELAY),
        Some(QuestStatus::Active)
    );
    assert_eq!(world.resource_mut::<QuestJournal>().take_completion_xp(), 0);
    assert_eq!(world.resource::<RespawnClock>().day, 0);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
}
