//! Desktop coverage for the shipped outpost, its bed menus, checkpoint
//! saving at the tent and the crossing inn, and the rendered death screen.
use super::{SmokeCommands, capture, input::ui_pointer_location};
use crate::{
    camera::Orbit,
    combat::{Dead, Hit},
    combat_feedback::DeathAnimation,
    content::ContentId,
    dialogue::Dialogue,
    interaction::{InteractionTarget, Nearby},
    player::Player,
    quest::{INN_INFESTATION, QuestAction, QuestJournal},
    save::{CROSSING_INN_BED, RespawnClock, RunSave, STARTING_TENT_BED, checkpoint_origin},
    trading::Scrip,
    ui::death_screen::ContinueAfterDeath,
    world::{SmokeRun, WorldLayout},
};
use bevy::{
    app::AppExit,
    picking::pointer::{PointerAction, PointerButton, PointerId, PointerInput},
    prelude::*,
    render::view::screenshot::Screenshot,
    window::PrimaryWindow,
};
use std::time::Duration;

const CONTINUE_RESPONSE_DEADLINE: Duration = Duration::from_millis(500);
pub(super) const TENT_APPROACH: Vec3 = Vec3::new(9.45, 0.08, -3.55);
/// Scrip staged before the inn save, then diverged live after it, so the
/// inn death recovery can prove it restored the saved snapshot.
const STAGED_SCRIP: u64 = 77;
const DIVERGED_SCRIP: u64 = 999;

#[derive(Resource, Debug, Default, Clone)]
pub(super) enum WorldCheck {
    #[default]
    StartingTent,
    TentPhoto(Entity),
    TentTeleport,
    TentApproach,
    TentMenu {
        day_before: u32,
    },
    TentSleeping {
        day_before: u32,
    },
    WalkOutside,
    OutpostPhoto(Entity),
    InnExterior,
    InnPhoto(Entity),
    InnTeleport,
    InnApproach,
    InnPlainMenu {
        day_before: u32,
    },
    InnPlainSleeping {
        day_before: u32,
    },
    InnSaveTeleport,
    InnSaveApproach,
    InnSaveMenu {
        day_before: u32,
    },
    InnSavingSleep {
        day_before: u32,
    },
    ContinueAfterDeath {
        defeated: Entity,
        origin: Vec3,
        bed: ContentId,
        day: u32,
        scrip: Option<u64>,
    },
}

pub(super) fn drive(
    mut phase: ResMut<WorldCheck>,
    player: Single<(Entity, &Player, &mut Transform, &mut Scrip), Without<Dead>>,
    nearby: Res<Nearby>,
    dialogue: Res<Dialogue>,
    next: Res<NextState<crate::GameState>>,
    clock: Res<RespawnClock>,
    run_save: Res<RunSave>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    captures: Query<(), With<Screenshot>>,
    mut commands: SmokeCommands,
    mut hits: MessageWriter<Hit>,
    run: Res<SmokeRun>,
    mut journal: ResMut<QuestJournal>,
    mut exit: MessageWriter<AppExit>,
) {
    let (entity, controller, mut transform, mut scrip) = player.into_inner();
    let position = transform.translation;
    // Re-pressing a held key does not register just_pressed again, so
    // clear held keys and let each arm press what it needs this frame.
    keys.reset_all();
    match phase.clone() {
        WorldCheck::StartingTent if controller.grounded => {
            assert!(position.distance(WorldLayout::Campaign.initial_spawn()) < 0.04);
            assert!((orbit.yaw - std::f32::consts::FRAC_PI_2).abs() < 0.01);
            *phase = WorldCheck::TentPhoto(capture(&mut commands, "starting-tent"));
        }
        WorldCheck::TentPhoto(photo) if !captures.contains(photo) => {
            *phase = WorldCheck::TentTeleport;
        }
        WorldCheck::TentTeleport => {
            transform.translation = TENT_APPROACH;
            *phase = WorldCheck::TentApproach;
        }
        WorldCheck::TentApproach if controller.grounded && at_bed(&nearby) => {
            keys.press(KeyCode::KeyE);
            *phase = WorldCheck::TentMenu {
                day_before: clock.day(),
            };
        }
        WorldCheck::TentSleeping { day_before } => {
            assert_checkpoint_bed(&run_save, STARTING_TENT_BED);
            assert_eq!(
                clock.day(),
                day_before + 1,
                "tent sleep must advance the day"
            );
            *phase = WorldCheck::WalkOutside;
        }
        WorldCheck::WalkOutside if position.x < 5.55 && controller.grounded => {
            keys.release(KeyCode::KeyW);
            orbit.yaw = -std::f32::consts::FRAC_PI_2;
            *phase = WorldCheck::OutpostPhoto(capture(&mut commands, "outpost"));
        }
        WorldCheck::WalkOutside => keys.press(KeyCode::KeyW),
        WorldCheck::OutpostPhoto(photo) if !captures.contains(photo) => {
            defeat(&mut hits, entity);
            *phase = WorldCheck::ContinueAfterDeath {
                defeated: entity,
                origin: WorldLayout::Campaign.initial_spawn(),
                bed: STARTING_TENT_BED,
                day: clock.day(),
                scrip: None,
            };
        }
        WorldCheck::InnExterior if controller.grounded => {
            *phase = WorldCheck::InnPhoto(capture(&mut commands, "crossing-inn"));
        }
        WorldCheck::InnPhoto(photo) if !captures.contains(photo) => {
            *phase = WorldCheck::InnTeleport;
        }
        WorldCheck::InnTeleport => {
            transform.translation = inn_approach();
            scrip.0 = STAGED_SCRIP;
            // The inn bed refuses sleep until the stores hand-in
            // completes; stage that completion so the smoke covers
            // both inn choices. The hunt itself is covered headlessly.
            if !journal.is_complete(INN_INFESTATION) {
                for action in [
                    QuestAction::AcceptedInnInfestation,
                    QuestAction::DefeatedInnStoreroomRoach,
                    QuestAction::ClearedInnCellarRoaches,
                    QuestAction::ReportedInnInfestation,
                ] {
                    journal.record(action);
                }
            }
            *phase = WorldCheck::InnApproach;
        }
        WorldCheck::InnApproach if controller.grounded && at_bed(&nearby) => {
            keys.press(KeyCode::KeyE);
            *phase = WorldCheck::InnPlainMenu {
                day_before: clock.day(),
            };
        }
        WorldCheck::InnPlainSleeping { day_before } => {
            assert_eq!(
                clock.day(),
                day_before + 1,
                "plain inn sleep must advance the day"
            );
            assert_checkpoint_bed(&run_save, STARTING_TENT_BED);
            *phase = WorldCheck::InnSaveTeleport;
        }
        WorldCheck::InnSaveTeleport => {
            transform.translation = inn_approach();
            *phase = WorldCheck::InnSaveApproach;
        }
        WorldCheck::InnSaveApproach if controller.grounded && at_bed(&nearby) => {
            keys.press(KeyCode::KeyE);
            *phase = WorldCheck::InnSaveMenu {
                day_before: clock.day(),
            };
        }
        WorldCheck::InnSavingSleep { day_before } => {
            *phase = verify_inn_save_and_defeat(
                &run_save, &clock, day_before, &mut scrip, &mut hits, entity,
            );
        }
        WorldCheck::ContinueAfterDeath {
            defeated,
            origin,
            bed,
            day,
            scrip: expected_scrip,
        } if entity != defeated && controller.grounded => {
            assert!(
                position.xz().distance(origin.xz()) < 0.1,
                "death must recover at the {bed} arrival {origin:?}, got {position:?}"
            );
            assert_eq!(
                clock.day(),
                day,
                "death must restore the {bed} checkpoint day"
            );
            assert_checkpoint_bed(&run_save, bed);
            if let Some(expected) = expected_scrip {
                assert_eq!(scrip.0, expected, "death must restore the saved scrip");
            }
            if bed == STARTING_TENT_BED {
                transform.translation = Vec3::new(-109.0, -0.24, 487.0);
                orbit.yaw = std::f32::consts::PI;
                orbit.pitch = 0.08;
                *phase = WorldCheck::InnExterior;
            } else {
                info!(
                    "WORLD SMOKE PASS: tent and inn bed menus saved checkpoints and death continued through the death screen in {:.2}s",
                    run.0.elapsed().as_secs_f64()
                );
                exit.write(AppExit::Success);
            }
        }
        // Still Playing in a menu phase means the interact press did not
        // open the menu that frame: a wandering speaker may have been
        // the target instead. Close any dialogue and retry from the bed.
        // Never press while a transition is pending: the state still
        // reads Playing in PreUpdate on the transition frame, and a
        // Menu Action press there would leak into the sleep menu's
        // first frame and activate its preselected choice.
        WorldCheck::TentMenu { .. }
        | WorldCheck::InnPlainMenu { .. }
        | WorldCheck::InnSaveMenu { .. }
            if dialogue.is_open() && matches!(*next, NextState::Unchanged) =>
        {
            keys.press(KeyCode::Escape);
        }
        WorldCheck::TentMenu { .. }
        | WorldCheck::InnPlainMenu { .. }
        | WorldCheck::InnSaveMenu { .. }
            if at_bed(&nearby) && matches!(*next, NextState::Unchanged) =>
        {
            keys.press(KeyCode::KeyE);
        }
        _ => {}
    }
}

fn verify_inn_save_and_defeat(
    run_save: &RunSave,
    clock: &RespawnClock,
    day_before: u32,
    scrip: &mut Scrip,
    hits: &mut MessageWriter<Hit>,
    entity: Entity,
) -> WorldCheck {
    assert_checkpoint_bed(run_save, CROSSING_INN_BED);
    assert_eq!(clock.day(), day_before + 1, "inn save must advance the day");
    assert_eq!(
        run_save
            .checkpoint()
            .expect("inn checkpoint")
            .player_scrip(),
        Scrip(STAGED_SCRIP),
        "the inn checkpoint must carry the staged scrip"
    );
    scrip.0 = DIVERGED_SCRIP;
    defeat(hits, entity);
    WorldCheck::ContinueAfterDeath {
        defeated: entity,
        origin: inn_approach(),
        bed: CROSSING_INN_BED,
        day: day_before + 1,
        scrip: Some(STAGED_SCRIP),
    }
}

fn inn_approach() -> Vec3 {
    checkpoint_origin(CROSSING_INN_BED)
        .expect("inn checkpoint")
        .arrival
}

pub(super) fn at_bed(nearby: &Nearby) -> bool {
    matches!(nearby.0, Some((_, InteractionTarget::Bed)))
}

pub(super) fn defeat(hits: &mut MessageWriter<Hit>, entity: Entity) {
    hits.write(Hit {
        source: entity,
        target: entity,
        damage: u16::MAX,
        contact: None,
    });
}

pub(super) fn assert_checkpoint_bed(run_save: &RunSave, bed: ContentId) {
    assert_eq!(
        run_save
            .checkpoint()
            .expect("a bed save must record a checkpoint")
            .checkpoint_bed,
        bed,
        "the rollback target must be the {bed} checkpoint"
    );
}

/// Drive the bed menu while the game is in `SleepMenu`: assert the real
/// menu offers Sleep and Save, and confirm the intended choice
/// (stepping to plain Sleep at the inn before confirming).
pub(super) fn check_bed_menu(
    mut phase: ResMut<WorldCheck>,
    texts: Query<&Text>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
) {
    keys.reset_all();
    match phase.clone() {
        WorldCheck::TentMenu { day_before } => {
            assert_bed_menu_offers_save(&texts);
            keys.press(KeyCode::Enter);
            *phase = WorldCheck::TentSleeping { day_before };
        }
        WorldCheck::InnPlainMenu { day_before } => {
            assert_bed_menu_offers_save(&texts);
            // The menu preselects Sleep and Save; navigate applies the
            // direction step before activation within one frame, so
            // stepping up and confirming together selects plain Sleep.
            keys.press(KeyCode::ArrowUp);
            keys.press(KeyCode::Enter);
            *phase = WorldCheck::InnPlainSleeping { day_before };
        }
        WorldCheck::InnSaveMenu { day_before } => {
            assert_bed_menu_offers_save(&texts);
            keys.press(KeyCode::Enter);
            *phase = WorldCheck::InnSavingSleep { day_before };
        }
        // The choice is confirmed; the transition to Sleeping lands a
        // frame later, and this system runs until it does.
        WorldCheck::TentSleeping { .. }
        | WorldCheck::InnPlainSleeping { .. }
        | WorldCheck::InnSavingSleep { .. } => {}
        other => panic!("world smoke entered the sleep menu from {other:?}"),
    }
}

pub(super) fn assert_bed_menu_offers_save(texts: &Query<&Text>) {
    for label in ["Sleep", "Sleep and Save", "Cancel"] {
        assert!(
            texts.iter().any(|text| text.0 == label),
            "the bed menu must offer {label}"
        );
    }
}

#[derive(Default)]
pub(super) enum DeathScreenCheck {
    #[default]
    WatchCollapse,
    WaitForBlack,
    WaitForCapture(Entity),
    PressContinue,
    ReleaseContinue,
    WaitForReload(Duration),
}

pub(super) fn check_death_screen(
    phase: Res<WorldCheck>,
    mut check: Local<DeathScreenCheck>,
    mut checked_defeated: Local<Option<Entity>>,
    player: Single<(Entity, &DeathAnimation), (With<Player>, With<Dead>)>,
    animations: Query<&AnimationPlayer>,
    button: Single<(&Visibility, &ComputedNode, &UiGlobalTransform), With<ContinueAfterDeath>>,
    captures: Query<(), With<Screenshot>>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut pointer: MessageWriter<PointerInput>,
    mut commands: SmokeCommands,
    time: Res<Time<Virtual>>,
) {
    let WorldCheck::ContinueAfterDeath { defeated, .. } = &*phase else {
        panic!("world smoke entered GameOver from {phase:?}");
    };
    let (entity, death) = *player;
    assert_eq!(entity, *defeated, "Continue must precede world reset");
    // The scenario dies more than once; restart the click sequence for
    // each new defeated player instead of resuming the last reload wait.
    if *checked_defeated != Some(*defeated) {
        *checked_defeated = Some(*defeated);
        *check = DeathScreenCheck::default();
    }
    let animation = animations
        .get(death.players[0])
        .expect("player animation must remain bound during GameOver")
        .animation(death.clip)
        .expect("the collapse must be the active death clip");
    let (visibility, layout, transform) = *button;
    let location = || ui_pointer_location(*window, layout, transform);
    match *check {
        DeathScreenCheck::WatchCollapse => {
            assert_eq!(*visibility, Visibility::Hidden);
            assert!(!animation.is_finished());
            if animation.seek_time() >= 0.5 {
                capture(&mut commands, "fresh-death-fade");
                *check = DeathScreenCheck::WaitForBlack;
            }
        }
        DeathScreenCheck::WaitForBlack if *visibility == Visibility::Inherited => {
            assert!(animation.is_finished());
            *check = DeathScreenCheck::WaitForCapture(capture(&mut commands, "fresh-game-over"));
        }
        DeathScreenCheck::WaitForCapture(screenshot) if !captures.contains(screenshot) => {
            pointer.write(PointerInput::new(
                PointerId::Mouse,
                location(),
                PointerAction::Move { delta: Vec2::ZERO },
            ));
            *check = DeathScreenCheck::PressContinue;
        }
        DeathScreenCheck::PressContinue => {
            pointer.write(PointerInput::new(
                PointerId::Mouse,
                location(),
                PointerAction::Press(PointerButton::Primary),
            ));
            *check = DeathScreenCheck::ReleaseContinue;
        }
        DeathScreenCheck::ReleaseContinue => {
            pointer.write(PointerInput::new(
                PointerId::Mouse,
                location(),
                PointerAction::Release(PointerButton::Primary),
            ));
            *check = DeathScreenCheck::WaitForReload(time.elapsed());
        }
        DeathScreenCheck::WaitForReload(released_at) => {
            assert!(
                time.elapsed() - released_at < CONTINUE_RESPONSE_DEADLINE,
                "the window-coordinate click on Continue did not leave Game Over"
            );
        }
        _ => {}
    }
}
