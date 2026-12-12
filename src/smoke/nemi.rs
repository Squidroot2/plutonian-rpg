//! Exercise the hostile quest branch with the real spear and interaction input.
use super::{SmokeCommands, capture, input::ui_pointer_location};
use crate::{
    camera::Orbit,
    combat::{Dead, Health},
    combat_feedback::DeathAnimation,
    content::{Items, Locations},
    dialogue::{Dialogue, DialogueCatalog},
    dungeon::{DungeonTarget, HATCH},
    equipment::Equipment,
    experience::test_support::{XpBaseline, assert_xp_award},
    experience::{DiscoveredLocations, Experience, ExperienceReward},
    interaction::{BEACON_RESTORED, CORE_RECOVERED_SOLO, InteractionTarget, Nearby, Target},
    inventory::{Inventory, ItemKind},
    nemi::{FleeState, Nemi, dialogue::PROFILE},
    player::PlayerWrite,
    player::{CharacterProgress, Dodge, Player},
    quest::{Beacon, LAST_LIGHT, OLD_RELAY, QuestJournal, QuestStatus, RELIGHT_BEACON},
    ui::menu_ui::{MenuTab, PlayerMenu},
    ui::quest_ui::{QuestRow, QuestSelection, QuestSubtab, QuestSubtabButton},
    weapon::{GRIP_SIDE, WeaponAttack},
    world::Area,
};
use avian3d::prelude::*;
use bevy::{
    app::AppExit,
    picking::pointer::{PointerAction, PointerButton, PointerId, PointerInput},
    prelude::*,
    window::PrimaryWindow,
};
use std::time::{Duration, Instant};

const RELAY_BACKSTOP: Duration = Duration::from_secs(45);

#[derive(Resource, Clone, Copy, Debug, Default)]
pub(super) enum Check {
    #[default]
    Start,
    Attack(bool),
    Hit {
        before: f64,
        first: bool,
        baseline: XpBaseline,
    },
    Flee,
    Return,
    Talk,
    Refusal,
    ClickRefusalMove,
    ClickRefusalPress,
    ClickRefusalRelease,
    VerifyRefusalDismissed,
    OpenLog,
    MoveToSubtab(QuestSubtab),
    PressSubtab(QuestSubtab),
    ReleaseSubtab(QuestSubtab),
    VerifySubtab(QuestSubtab),
    CaptureFailedSubtab,
    CloseLog,
    FinishRecovering,
    Collapse,
    RecoverCore,
    CoreNotice,
    InstallCore,
    BeaconNotice {
        baseline: XpBaseline,
    },
    EnterRelay,
    WaitRelay {
        requested: Instant,
    },
}

// The world smoke exercises retaliation. This scene isolates Nemi's solo quest route.
pub(super) fn isolate_keeper(
    guards: Query<Entity, With<crate::guard::GuardPost>>,
    mut commands: Commands,
) {
    for guard in &guards {
        commands.entity(guard).despawn();
    }
}

pub(super) fn drive(
    (items, locations): (Res<Items>, Res<Locations>),
    stage: ResMut<Check>,
    home: Local<Vec3>,
    mut avatar: Query<
        (
            Entity,
            &mut Player,
            &mut Dodge,
            &mut Transform,
            &WeaponAttack,
            &Experience,
            &CharacterProgress,
            &DiscoveredLocations,
        ),
        Without<Nemi>,
    >,
    nemi: Query<
        (
            Entity,
            &FleeState,
            &Health,
            &Transform,
            Has<Dead>,
            Has<Collider>,
            &DeathAnimation,
            &ExperienceReward,
        ),
        Without<Player>,
    >,
    targets: Query<(&Target, &Transform), (Without<Player>, Without<Nemi>)>,
    (quest, dialogue, catalog, nearby, log, selection): (
        Res<QuestJournal>,
        Res<Dialogue>,
        Res<DialogueCatalog>,
        Res<Nearby>,
        Res<PlayerMenu>,
        Res<QuestSelection>,
    ),
    (bag, equipment): (PlayerWrite<Inventory>, PlayerWrite<Equipment>),
    (lights, animations, rows): (
        Query<&PointLight, With<Beacon>>,
        Query<&AnimationPlayer>,
        Query<&QuestRow>,
    ),
    (window, subtabs, pointer): (
        Single<(Entity, &Window), With<PrimaryWindow>>,
        Query<(&QuestSubtabButton, &ComputedNode, &UiGlobalTransform)>,
        MessageWriter<PointerInput>,
    ),
    dialogue_buttons: Query<(
        Entity,
        &crate::ui::dialogue_ui::ButtonChoice,
        &ComputedNode,
        &UiGlobalTransform,
    )>,
    (mut keys, mut mouse, orbit): (
        ResMut<ButtonInput<KeyCode>>,
        ResMut<ButtonInput<MouseButton>>,
        ResMut<Orbit>,
    ),
    spatial: SpatialQuery,
    commands: SmokeCommands,
) {
    if matches!(*stage, Check::WaitRelay { .. }) {
        return;
    }
    let Ok((entity, player, dodge, transform, thrust, xp, progress, discovered)) =
        avatar.single_mut()
    else {
        return;
    };
    let (keeper, nemi, health, keeper_transform, dead, collider, death, reward) = nemi
        .single()
        .expect("the shipped outpost must spawn a skinned Nemi");
    let position = keeper_transform.translation;
    keys.reset_all();
    mouse.reset_all();

    let fixture =
        |point: Vec3, player: &mut Player, dodge: &mut Dodge, transform: &mut Transform| {
            let probe = point + Vec3::Y * 1.4;
            let floor = spatial
                .cast_ray(
                    probe,
                    Dir3::NEG_Y,
                    6.0,
                    true,
                    &SpatialQueryFilter::from_excluded_entities([entity, keeper]),
                )
                .expect("smoke fixture needs ground");
            player.respawn(dodge, transform, probe - Vec3::Y * (floor.distance - 0.905));
        };
    let aim = |orbit: &mut Orbit, from: Vec3, target: Vec3| {
        let delta = (target - from).with_y(0.0);
        let offset = (-GRIP_SIDE / delta.length()).clamp(0.0, 1.0).asin();
        orbit.yaw = delta.x.atan2(delta.z) + offset - std::f32::consts::PI;
    };
    let near = |target| nearby.0.is_some_and(|(_, actual)| actual == target);
    let place =
        |target, offset, player: &mut Player, dodge: &mut Dodge, transform: &mut Transform| {
            let (_, anchor) = targets
                .iter()
                .find(|(kind, _)| **kind == target)
                .expect("quest target");
            fixture(anchor.translation + offset, player, dodge, transform);
        };

    match *stage {
        Check::Start
        | Check::Attack(..)
        | Check::Hit { .. }
        | Check::Flee
        | Check::Return
        | Check::Talk
        | Check::Refusal
        | Check::ClickRefusalMove
        | Check::ClickRefusalPress
        | Check::ClickRefusalRelease
        | Check::VerifyRefusalDismissed
        | Check::OpenLog
        | Check::MoveToSubtab(..)
        | Check::PressSubtab(..)
        | Check::ReleaseSubtab(..)
        | Check::VerifySubtab(..)
        | Check::CaptureFailedSubtab
        | Check::CloseLog => check_nemi_reactions(
            &items,
            stage,
            home,
            nemi,
            quest,
            dialogue,
            &catalog,
            log,
            selection,
            bag,
            equipment,
            rows,
            window,
            subtabs,
            pointer,
            keys,
            mouse,
            orbit,
            commands,
            player,
            dodge,
            transform,
            thrust,
            health,
            position,
            dead,
            collider,
            reward,
            xp,
            progress,
            discovered,
            &locations,
            fixture,
            aim,
            near,
            dialogue_buttons,
        ),
        Check::FinishRecovering
        | Check::Collapse
        | Check::RecoverCore
        | Check::CoreNotice
        | Check::InstallCore
        | Check::BeaconNotice { .. }
        | Check::EnterRelay => check_solo_route(
            stage, quest, dialogue, &catalog, bag, lights, animations, keys, orbit, commands,
            player, dodge, transform, thrust, position, dead, collider, death, xp, progress,
            discovered, &locations, fixture, near, place,
        ),
        Check::WaitRelay { .. } => {}
    }
}

pub(super) fn check_relay_landing(
    stage: Res<Check>,
    state: Res<State<crate::GameState>>,
    player: Query<&Player>,
    mut exit: MessageWriter<AppExit>,
) {
    let Check::WaitRelay { requested } = *stage else {
        return;
    };
    assert!(
        requested.elapsed() < RELAY_BACKSTOP,
        "Nemi smoke timed out entering the Relay"
    );
    if *state.get() == crate::GameState::Playing
        && player
            .single()
            .is_ok_and(|player| player.area == Area::OldRelay && player.grounded)
    {
        info!("NEMI SMOKE PASS: fled, returned, awarded kill and beacon XP, and entered the Relay");
        exit.write(AppExit::Success);
    }
}

fn check_nemi_reactions(
    items: &Items,
    mut stage: ResMut<Check>,
    mut home: Local<Vec3>,
    nemi: &FleeState,
    quest: Res<QuestJournal>,
    dialogue: Res<Dialogue>,
    catalog: &DialogueCatalog,
    log: Res<PlayerMenu>,
    selection: Res<QuestSelection>,
    mut bag: PlayerWrite<Inventory>,
    mut equipment: PlayerWrite<Equipment>,
    rows: Query<&QuestRow>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    subtabs: Query<(&QuestSubtabButton, &ComputedNode, &UiGlobalTransform)>,
    mut pointer: MessageWriter<PointerInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    mut player: Mut<Player>,
    mut dodge: Mut<Dodge>,
    mut transform: Mut<Transform>,
    thrust: &WeaponAttack,
    health: &Health,
    position: Vec3,
    dead: bool,
    collider: bool,
    reward: &ExperienceReward,
    xp: &Experience,
    progress: &CharacterProgress,
    discovered: &DiscoveredLocations,
    locations: &Locations,
    fixture: impl Fn(Vec3, &mut Player, &mut Dodge, &mut Transform),
    aim: impl Fn(&mut Orbit, Vec3, Vec3),
    near: impl Fn(InteractionTarget) -> bool,
    dialogue_buttons: Query<(
        Entity,
        &crate::ui::dialogue_ui::ButtonChoice,
        &ComputedNode,
        &UiGlobalTransform,
    )>,
) {
    if matches!(
        *stage,
        Check::ClickRefusalMove | Check::ClickRefusalPress | Check::ClickRefusalRelease
    ) {
        *stage = advance_refusal_click(*stage, &dialogue_buttons, *window, &mut pointer);
        return;
    }
    match *stage {
        Check::Start if player.grounded => {
            assert!(bag.add(ItemKind::FieldSpear, 1, items));
            equipment
                .equip(&mut bag, ItemKind::FieldSpear, 10, 5, items)
                .expect("equip smoke spear");
            *home = position;
            fixture(
                position + Vec3::Z * 1.5,
                &mut player,
                &mut dodge,
                &mut transform,
            );
            *stage = Check::Attack(true);
        }
        Check::Attack(first) if player.grounded && !thrust.active() => {
            aim(&mut orbit, transform.translation, position);
            mouse.press(MouseButton::Left);
            *stage = Check::Hit {
                before: health.current(),
                first,
                baseline: XpBaseline::capture(xp, progress, discovered, locations),
            };
        }
        Check::Hit {
            before,
            first,
            baseline,
        } if health.current() < before => {
            assert_eq!(health.current(), (before - 10.0).max(0.0));
            assert_eq!(quest.status(LAST_LIGHT), Some(QuestStatus::Failed));
            assert!(!quest.beacon_powered());
            assert!(!nemi.can_talk());
            let reward_xp = if dead {
                reward.amount_at(baseline.level())
            } else {
                0
            };
            assert_xp_award(
                "hitting Nemi",
                baseline,
                reward_xp,
                xp,
                progress,
                discovered,
                locations,
            );
            *stage = if dead {
                Check::Collapse
            } else if first {
                Check::Flee
            } else {
                Check::FinishRecovering
            };
        }
        Check::Hit { .. } => aim(&mut orbit, transform.translation, position),
        Check::Flee if position.xz().distance(home.xz()) >= 2.0 => {
            assert!(!dead && collider);
            capture(&mut commands, "nemi-flee");
            fixture(
                Vec3::new(0.0, 1.0, 17.0),
                &mut player,
                &mut dodge,
                &mut transform,
            );
            *stage = Check::Return;
        }
        Check::Return if nemi.refuses() => {
            assert!(position.xz().distance(home.xz()) < 0.2);
            fixture(
                position + Vec3::Z * 1.5,
                &mut player,
                &mut dodge,
                &mut transform,
            );
            *stage = Check::Talk;
        }
        Check::Talk if near(InteractionTarget::Talk) => {
            keys.press(KeyCode::KeyE);
            *stage = Check::Refusal;
        }
        Check::Refusal => {
            assert_eq!(
                dialogue.text(),
                catalog
                    .profile(PROFILE)
                    .and_then(|profile| profile.refusal())
            );
            // Dismiss the refusal with a real pointer click on Continue,
            // so the dialogue's mouse input is exercised end to end.
            *stage = Check::ClickRefusalMove;
        }
        Check::VerifyRefusalDismissed => {
            assert!(
                !dialogue.is_open(),
                "clicking the refusal's Continue button must dismiss it"
            );
            *stage = Check::OpenLog;
        }
        Check::OpenLog if !dialogue.is_open() => {
            keys.press(KeyCode::Tab);
            *stage = Check::MoveToSubtab(QuestSubtab::Completed);
        }
        Check::MoveToSubtab(tab) => {
            assert!(log.is_on(MenuTab::Quest));
            pointer.write(subtab_input(
                &subtabs,
                *window,
                tab,
                PointerAction::Move { delta: Vec2::ZERO },
            ));
            *stage = Check::PressSubtab(tab);
        }
        Check::PressSubtab(tab) => {
            pointer.write(subtab_input(
                &subtabs,
                *window,
                tab,
                PointerAction::Press(PointerButton::Primary),
            ));
            *stage = Check::ReleaseSubtab(tab);
        }
        Check::ReleaseSubtab(tab) => {
            pointer.write(subtab_input(
                &subtabs,
                *window,
                tab,
                PointerAction::Release(PointerButton::Primary),
            ));
            *stage = Check::VerifySubtab(tab);
        }
        Check::VerifySubtab(tab) => {
            *stage = check_clicked_subtab(tab, &rows, &selection);
        }
        Check::CaptureFailedSubtab => {
            capture(&mut commands, "nemi-quest-failed");
            *stage = Check::CloseLog;
        }
        Check::CloseLog => {
            keys.press(KeyCode::Tab);
            *stage = Check::Attack(false);
        }
        _ => {}
    }
}

fn check_clicked_subtab(
    tab: QuestSubtab,
    rows: &Query<&QuestRow>,
    selection: &QuestSelection,
) -> Check {
    let (expected, next) = match tab {
        QuestSubtab::Completed => (None, Check::MoveToSubtab(QuestSubtab::Active)),
        QuestSubtab::Active => (
            Some((RELIGHT_BEACON, QuestStatus::Active)),
            Check::MoveToSubtab(QuestSubtab::Failed),
        ),
        QuestSubtab::Failed => (
            Some((LAST_LIGHT, QuestStatus::Failed)),
            Check::CaptureFailedSubtab,
        ),
    };
    assert_eq!(
        selection.selected(),
        expected.map(|(id, _)| id),
        "selection after clicking {tab:?}"
    );
    assert!(
        match expected {
            Some((id, status)) => rows.iter().any(|row| row.id == id && row.status == status),
            None => rows.is_empty(),
        },
        "unexpected quest rows after clicking {tab:?}"
    );
    next
}

fn advance_refusal_click(
    stage: Check,
    buttons: &Query<(
        Entity,
        &crate::ui::dialogue_ui::ButtonChoice,
        &ComputedNode,
        &UiGlobalTransform,
    )>,
    window: (Entity, &Window),
    pointer: &mut MessageWriter<PointerInput>,
) -> Check {
    let (action, next) = match stage {
        Check::ClickRefusalMove => (
            PointerAction::Move { delta: Vec2::ZERO },
            Check::ClickRefusalPress,
        ),
        Check::ClickRefusalPress => (
            PointerAction::Press(PointerButton::Primary),
            Check::ClickRefusalRelease,
        ),
        Check::ClickRefusalRelease => (
            PointerAction::Release(PointerButton::Primary),
            Check::VerifyRefusalDismissed,
        ),
        other => return other,
    };
    pointer.write(dialogue_button_input(buttons, window, action));
    next
}

fn dialogue_button_input(
    buttons: &Query<(
        Entity,
        &crate::ui::dialogue_ui::ButtonChoice,
        &ComputedNode,
        &UiGlobalTransform,
    )>,
    window: (Entity, &Window),
    action: PointerAction,
) -> PointerInput {
    let (_, _, layout, transform) = buttons
        .single()
        .expect("the showing dialogue must have exactly one button");
    PointerInput::new(
        PointerId::Mouse,
        ui_pointer_location(window, layout, transform),
        action,
    )
}

fn subtab_input(
    subtabs: &Query<(&QuestSubtabButton, &ComputedNode, &UiGlobalTransform)>,
    window: (Entity, &Window),
    tab: QuestSubtab,
    action: PointerAction,
) -> PointerInput {
    let (_, layout, transform) = subtabs
        .iter()
        .find(|(button, _, _)| button.0 == tab)
        .expect("the quest log has a button for every subtab");
    PointerInput::new(
        PointerId::Mouse,
        ui_pointer_location(window, layout, transform),
        action,
    )
}

fn check_solo_route(
    mut stage: ResMut<Check>,
    quest: Res<QuestJournal>,
    dialogue: Res<Dialogue>,
    catalog: &DialogueCatalog,
    bag: PlayerWrite<Inventory>,
    lights: Query<&PointLight, With<Beacon>>,
    animations: Query<&AnimationPlayer>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    mut player: Mut<Player>,
    mut dodge: Mut<Dodge>,
    mut transform: Mut<Transform>,
    thrust: &WeaponAttack,
    position: Vec3,
    dead: bool,
    collider: bool,
    death: &DeathAnimation,
    xp: &Experience,
    progress: &CharacterProgress,
    discovered: &DiscoveredLocations,
    locations: &Locations,
    fixture: impl Fn(Vec3, &mut Player, &mut Dodge, &mut Transform),
    near: impl Fn(InteractionTarget) -> bool,
    place: impl Fn(Target, Vec3, &mut Player, &mut Dodge, &mut Transform),
) {
    match *stage {
        Check::FinishRecovering if !thrust.active() => {
            fixture(
                position + Vec3::Z * 1.0,
                &mut player,
                &mut dodge,
                &mut transform,
            );
            *stage = Check::Attack(false);
        }
        Check::Collapse => {
            assert!(dead && !collider);
            let animation = animations
                .get(death.players[0])
                .expect("Nemi's animation player");
            if animation
                .animation(death.clip)
                .is_some_and(|clip| clip.is_finished())
            {
                orbit.yaw = -0.85;
                capture(&mut commands, "nemi-collapse");
                *stage = Check::RecoverCore;
            }
        }
        Check::RecoverCore if near(InteractionTarget::Quest(Target::Core)) => {
            keys.press(KeyCode::KeyE);
            *stage = Check::CoreNotice;
        }
        Check::RecoverCore => {
            place(
                Target::Core,
                Vec3::Z * 1.65,
                &mut player,
                &mut dodge,
                &mut transform,
            );
        }
        Check::CoreNotice => {
            assert_eq!(bag.count(ItemKind::BeaconCore), 1);
            assert_eq!(
                dialogue.text(),
                Some(catalog.notice_text(CORE_RECOVERED_SOLO))
            );
            keys.press(KeyCode::KeyE);
            place(
                Target::BeaconSocket,
                Vec3::Z * 1.25,
                &mut player,
                &mut dodge,
                &mut transform,
            );
            *stage = Check::InstallCore;
        }
        Check::InstallCore
            if !dialogue.is_open() && near(InteractionTarget::Quest(Target::BeaconSocket)) =>
        {
            keys.press(KeyCode::KeyE);
            *stage = Check::BeaconNotice {
                baseline: XpBaseline::capture(xp, progress, discovered, locations),
            };
        }
        Check::BeaconNotice { baseline } => {
            let reward = quest
                .completion_reward(RELIGHT_BEACON)
                .expect("the solo beacon quest has an authored reward");
            assert_eq!(dialogue.text(), Some(catalog.notice_text(BEACON_RESTORED)));
            assert_eq!(bag.count(ItemKind::BeaconCore), 0);
            assert!(quest.is_complete(RELIGHT_BEACON));
            assert_eq!(quest.status(LAST_LIGHT), Some(QuestStatus::Failed));
            assert_eq!(quest.status(OLD_RELAY), Some(QuestStatus::Active));
            assert_xp_award(
                "relighting the beacon alone",
                baseline,
                reward,
                xp,
                progress,
                discovered,
                locations,
            );
            assert!(lights.single().expect("the beacon light").intensity > 0.0);
            keys.press(KeyCode::KeyE);
            fixture(
                HATCH + Vec3::Z * 1.35,
                &mut player,
                &mut dodge,
                &mut transform,
            );
            *stage = Check::EnterRelay;
        }
        Check::EnterRelay
            if !dialogue.is_open() && near(InteractionTarget::Dungeon(DungeonTarget::Hatch)) =>
        {
            keys.press(KeyCode::KeyE);
            *stage = Check::WaitRelay {
                requested: Instant::now(),
            };
        }
        _ => {}
    }
}
