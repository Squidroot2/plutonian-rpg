//! Desktop coverage for the shipped outpost and the rendered death screen.
use super::{SmokeCommands, capture, input::ui_pointer_location, inventory::walk};
use crate::{
    camera::Orbit,
    combat::{Dead, Hit},
    combat_feedback::DeathAnimation,
    content::ContentId,
    dialogue::Dialogue,
    dungeon::{HATCH, HATCH_INSPECT},
    interaction::{InteractionTarget, Nearby},
    player::Player,
    save::RunSave,
    skills::SkillRanks,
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

#[derive(Resource, Debug, Default, Clone)]
pub(super) enum WorldCheck {
    #[default]
    StartingTent,
    TentPhoto(Entity),
    WalkOutside,
    OutpostPhoto(Entity),
    WalkToHatch,
    MarkingsClue,
    MarkingsPhoto(Entity),
    DismissMarkings,
    ContinueAfterDeath {
        defeated: Entity,
        origin: Vec3,
    },
}

pub(super) fn drive(
    mut phase: ResMut<WorldCheck>,
    player: Single<(Entity, &Player, &Transform), Without<Dead>>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    dialogue: Res<Dialogue>,
    nearby: Res<Nearby>,
    mut ranks: Query<&mut SkillRanks, With<Player>>,
    captures: Query<(), With<Screenshot>>,
    mut commands: SmokeCommands,
    mut hits: MessageWriter<Hit>,
    run: Res<SmokeRun>,
    mut exit: MessageWriter<AppExit>,
    mut press_frames: Local<u32>,
) {
    let (entity, controller, transform) = player.into_inner();
    let position = transform.translation;
    keys.reset_all();
    *press_frames = press_frames.wrapping_add(1);
    match phase.clone() {
        WorldCheck::StartingTent if controller.grounded => {
            assert!(position.distance(WorldLayout::Campaign.initial_spawn()) < 0.04);
            assert!((orbit.yaw - std::f32::consts::FRAC_PI_2).abs() < 0.01);
            *phase = WorldCheck::TentPhoto(capture(&mut commands, "starting-tent"));
        }
        WorldCheck::TentPhoto(photo) if !captures.contains(photo) => {
            *phase = WorldCheck::WalkOutside;
        }
        WorldCheck::WalkOutside if position.x < 5.55 && controller.grounded => {
            keys.release(KeyCode::KeyW);
            orbit.yaw = -std::f32::consts::FRAC_PI_2;
            *phase = WorldCheck::OutpostPhoto(capture(&mut commands, "outpost"));
        }
        WorldCheck::WalkOutside => keys.press(KeyCode::KeyW),
        WorldCheck::OutpostPhoto(photo) if !captures.contains(photo) => {
            if let Ok(mut learned) = ranks.single_mut() {
                learned.set_rank(
                    HATCH_INSPECT.requires.id,
                    HATCH_INSPECT.requires.minimum_rank,
                );
            }
            *phase = WorldCheck::WalkToHatch;
        }
        WorldCheck::WalkToHatch if matches!(nearby.0, Some((_, InteractionTarget::Inspect))) => {
            keys.press(KeyCode::KeyE);
            *phase = WorldCheck::MarkingsClue;
        }
        WorldCheck::WalkToHatch => {
            walk(
                &mut keys,
                &mut orbit,
                position,
                HATCH + Vec3::new(0.0, 0.0, 2.2),
            );
        }
        WorldCheck::MarkingsClue if dialogue.text().is_some() => {
            *phase = WorldCheck::MarkingsPhoto(capture(&mut commands, "hatch-markings"));
        }
        WorldCheck::MarkingsClue => {
            if press_frames.is_multiple_of(15) {
                keys.press(KeyCode::KeyE);
            }
        }
        WorldCheck::MarkingsPhoto(photo) if !captures.contains(photo) => {
            keys.press(KeyCode::KeyE);
            *phase = WorldCheck::DismissMarkings;
        }
        WorldCheck::DismissMarkings
            if !dialogue.is_open()
                && matches!(
                    nearby.0,
                    Some((
                        _,
                        InteractionTarget::Dungeon(crate::dungeon::DungeonTarget::Hatch)
                    ))
                ) =>
        {
            defeat(&mut hits, entity);
            *phase = WorldCheck::ContinueAfterDeath {
                defeated: entity,
                origin: WorldLayout::Campaign.initial_spawn(),
            };
        }
        WorldCheck::DismissMarkings => {
            if dialogue.is_open() && press_frames.is_multiple_of(15) {
                keys.press(KeyCode::KeyE);
            }
        }
        WorldCheck::ContinueAfterDeath { defeated, origin }
            if entity != defeated && controller.grounded =>
        {
            assert!(
                position.xz().distance(origin.xz()) < 0.1,
                "death must recover at the starting spawn {origin:?}, got {position:?}"
            );
            info!(
                "WORLD SMOKE PASS: walked out of the starting tent, inspected the hatch markings with a learned perk, and continued through the death screen in {:.2}s",
                run.0.elapsed().as_secs_f64()
            );
            exit.write(AppExit::Success);
        }
        _ => {}
    }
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
