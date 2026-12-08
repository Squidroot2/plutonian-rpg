//! Desktop coverage for the shipped outpost and the rendered death screen.
use super::{SmokeCommands, SmokeRun, capture};
use crate::{
    camera::Orbit,
    combat::{Dead, Hit},
    combat_feedback::DeathAnimation,
    player::Player,
    ui::death_screen::ContinueAfterDeath,
    world::WorldLayout,
};
use bevy::{
    app::AppExit,
    camera::NormalizedRenderTarget,
    picking::pointer::{Location, PointerAction, PointerButton, PointerId, PointerInput},
    prelude::*,
    render::view::screenshot::Screenshot,
    window::{PrimaryWindow, WindowRef},
};
use std::time::Duration;

const CONTINUE_RESPONSE_DEADLINE: Duration = Duration::from_millis(500);

#[derive(Resource, Debug, Default)]
pub(super) enum WorldCheck {
    #[default]
    StartingTent,
    TentPhoto(Entity),
    WalkOutside,
    OutpostPhoto(Entity),
    ContinueAfterDeath(Entity),
}

pub(super) fn drive(
    mut phase: ResMut<WorldCheck>,
    player: Single<(Entity, &Player, &Transform), Without<Dead>>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    captures: Query<(), With<Screenshot>>,
    mut commands: SmokeCommands,
    mut hits: MessageWriter<Hit>,
    run: Res<SmokeRun>,
    mut exit: MessageWriter<AppExit>,
) {
    let (entity, controller, transform) = *player;
    let position = transform.translation;
    match *phase {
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
            hits.write(Hit {
                source: entity,
                target: entity,
                damage: u16::MAX,
                contact: None,
            });
            *phase = WorldCheck::ContinueAfterDeath(entity);
        }
        WorldCheck::ContinueAfterDeath(defeated) if entity != defeated && controller.grounded => {
            assert!(position.distance(WorldLayout::Campaign.initial_spawn()) < 0.04);
            info!(
                "WORLD SMOKE PASS: walked out of the starting tent and continued through the death screen in {:.2}s",
                run.0.elapsed().as_secs_f64()
            );
            exit.write(AppExit::Success);
        }
        _ => {}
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
    player: Single<(Entity, &DeathAnimation), (With<Player>, With<Dead>)>,
    animations: Query<&AnimationPlayer>,
    button: Single<(&Visibility, &ComputedNode, &UiGlobalTransform), With<ContinueAfterDeath>>,
    captures: Query<(), With<Screenshot>>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut pointer: MessageWriter<PointerInput>,
    mut commands: SmokeCommands,
    time: Res<Time<Virtual>>,
) {
    let WorldCheck::ContinueAfterDeath(defeated) = *phase else {
        panic!("world smoke entered GameOver from {phase:?}");
    };
    let (entity, death) = *player;
    assert_eq!(entity, defeated, "Continue must precede world reset");
    let animation = animations
        .get(death.players[0])
        .expect("player animation must remain bound during GameOver")
        .animation(death.clip)
        .expect("the collapse must be the active death clip");
    let (visibility, layout, transform) = *button;
    let (window, settings) = *window;
    let location = || {
        assert!(
            layout.size().min_element() > 0.0,
            "Continue must have a clickable layout"
        );
        Location {
            target: NormalizedRenderTarget::Window(
                WindowRef::Primary
                    .normalize(Some(window))
                    .expect("the smoke run has a primary window"),
            ),
            position: transform.translation / settings.scale_factor(),
        }
    };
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
