//! Exercise Nemi's hostile branch, quest-log Failed tab, and solo beacon route.
//!
//! Nemi's return home and refusal dialogue are covered headlessly in
//! `headless::crossing::flee_home`; Relay entry is covered in `headless::relay`
//! and `smoke::statuses`.
use super::{
    ClickPhase, SmokeCommands, capture,
    input::{send_click_at, send_ui_click},
};
use crate::{
    camera::Orbit,
    combat::{Dead, Health},
    combat_feedback::DeathAnimation,
    content::Items,
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    equipment::Equipment,
    experience::test_support::{XpBaseline, assert_xp_award},
    experience::{DiscoveredLocations, Experience, ExperienceReward},
    interaction::{InteractionTarget, Nearby, Target},
    inventory::{Inventory, ItemKind},
    nemi::Nemi,
    npc_flight::FleeState,
    player::PlayerWrite,
    player::{CharacterProgress, Dodge, Player},
    player_menu::{MenuTab, PlayerMenu},
    quest::{Beacon, LAST_LIGHT, OLD_RELAY, QuestJournal, QuestStatus, RELIGHT_BEACON},
    ui::quest_ui::{QuestRow, QuestSelection, QuestSubtab, QuestSubtabButton},
    weapon::{GRIP_SIDE, WeaponAttack},
};
use avian3d::prelude::*;
use bevy::{
    app::AppExit, picking::pointer::PointerInput, prelude::*, render::view::screenshot::Screenshot,
    window::PrimaryWindow,
};

#[derive(Resource, Clone, Copy, Debug, Default)]
pub(super) enum Check {
    #[default]
    Start,
    Attack {
        first: bool,
    },
    Hit {
        before: f64,
        first: bool,
        baseline: XpBaseline,
        saw_active: bool,
    },
    Flee,
    WaitFleeCapture(Entity),
    PrepareFinishingBlow,
    Collapse,
    WaitCollapseCapture(Entity),
    OpenLog,
    ClickFailedSubtab(ClickPhase),
    VerifyFailedSubtab,
    WaitFailedSubtabCapture(Entity),
    RecoverCore,
    CoreNotice,
    ClickCoreContinue(ClickPhase),
    VerifyCoreDismissed,
    InstallCore,
    BeaconNotice {
        baseline: XpBaseline,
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
    (items, locations): (Res<Items>, Res<crate::content::Locations>),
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
    mut nemi: Query<
        (
            Entity,
            &FleeState,
            &mut Health,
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
    (lights, animations, rows, captures): (
        Query<&PointLight, With<Beacon>>,
        Query<&AnimationPlayer>,
        Query<&QuestRow>,
        Query<(), With<Screenshot>>,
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
    exit: MessageWriter<AppExit>,
) {
    let Ok((entity, player, dodge, transform, thrust, xp, progress, discovered)) =
        avatar.single_mut()
    else {
        return;
    };
    let (keeper, nemi, mut health, keeper_transform, dead, collider, death, reward) = nemi
        .single_mut()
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
        | Check::Attack { .. }
        | Check::Hit { .. }
        | Check::Flee
        | Check::WaitFleeCapture(_)
        | Check::PrepareFinishingBlow => check_nemi_combat(
            &items,
            stage,
            home,
            nemi,
            quest,
            dialogue,
            bag,
            equipment,
            &captures,
            keys,
            mouse,
            orbit,
            commands,
            player,
            dodge,
            transform,
            thrust,
            &mut health,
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
        ),
        Check::Collapse
        | Check::WaitCollapseCapture(_)
        | Check::OpenLog
        | Check::ClickFailedSubtab(_)
        | Check::VerifyFailedSubtab
        | Check::WaitFailedSubtabCapture(_) => check_collapse_and_log(
            stage, dialogue, log, selection, rows, &captures, animations, window, subtabs, pointer,
            keys, orbit, commands, dead, collider, death,
        ),
        Check::RecoverCore
        | Check::CoreNotice
        | Check::ClickCoreContinue(_)
        | Check::VerifyCoreDismissed
        | Check::InstallCore
        | Check::BeaconNotice { .. } => check_solo_route(
            stage,
            quest,
            dialogue,
            &catalog,
            bag,
            log,
            lights,
            window,
            dialogue_buttons,
            pointer,
            keys,
            exit,
            player,
            dodge,
            transform,
            xp,
            progress,
            discovered,
            &locations,
            near,
            place,
        ),
    }
}

fn check_nemi_combat(
    items: &Items,
    mut stage: ResMut<Check>,
    mut home: Local<Vec3>,
    nemi: &FleeState,
    quest: Res<QuestJournal>,
    dialogue: Res<Dialogue>,
    mut bag: PlayerWrite<Inventory>,
    mut equipment: PlayerWrite<Equipment>,
    captures: &Query<(), With<Screenshot>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    mut player: Mut<Player>,
    mut dodge: Mut<Dodge>,
    mut transform: Mut<Transform>,
    thrust: &WeaponAttack,
    health: &mut Health,
    position: Vec3,
    dead: bool,
    collider: bool,
    reward: &ExperienceReward,
    xp: &Experience,
    progress: &CharacterProgress,
    discovered: &DiscoveredLocations,
    locations: &crate::content::Locations,
    fixture: impl Fn(Vec3, &mut Player, &mut Dodge, &mut Transform),
    aim: impl Fn(&mut Orbit, Vec3, Vec3),
) {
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
            *stage = Check::Attack { first: true };
        }
        Check::Attack { .. } if dialogue.is_open() => {
            // Dismiss Nemi's opening greeting before swinging.
            keys.press(KeyCode::Escape);
        }
        Check::Attack { first } if player.grounded && !thrust.active() => {
            aim(&mut orbit, transform.translation, position);
            mouse.press(MouseButton::Left);
            *stage = Check::Hit {
                before: health.current(),
                first,
                baseline: XpBaseline::capture(xp, progress, discovered, locations),
                saw_active: false,
            };
        }
        Check::Hit {
            before,
            first,
            baseline,
            ..
        } if health.current() < before => {
            assert!(health.current() < before && health.current() >= (before - 10.0).max(0.0));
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
                Check::PrepareFinishingBlow
            };
        }
        Check::Hit {
            first, saw_active, ..
        } if saw_active && !thrust.active() => {
            let behind = (*home - position).with_y(0.0).normalize_or(Vec3::Z);
            fixture(
                position + behind * 1.0,
                &mut player,
                &mut dodge,
                &mut transform,
            );
            *stage = Check::Attack { first };
        }
        Check::Hit {
            before,
            first,
            baseline,
            saw_active,
        } => {
            aim(&mut orbit, transform.translation, position);
            if thrust.active() && !saw_active {
                *stage = Check::Hit {
                    before,
                    first,
                    baseline,
                    saw_active: true,
                };
            }
        }
        Check::Flee if position.xz().distance(home.xz()) >= 2.0 => {
            assert!(!dead && collider);
            *stage = Check::WaitFleeCapture(capture(&mut commands, "nemi-flee"));
        }
        Check::WaitFleeCapture(photo) if !captures.contains(photo) => {
            *stage = Check::PrepareFinishingBlow;
        }
        Check::PrepareFinishingBlow if !thrust.active() => {
            // Lower health so one real lethal spear thrust verifies kill XP and
            // collapse without repeating six identical chip swings.
            health.set_current(1.0);
            let behind = (*home - position).with_y(0.0).normalize_or(Vec3::Z);
            fixture(
                position + behind * 1.0,
                &mut player,
                &mut dodge,
                &mut transform,
            );
            *stage = Check::Attack { first: false };
        }
        _ => {}
    }
}

fn check_collapse_and_log(
    mut stage: ResMut<Check>,
    dialogue: Res<Dialogue>,
    log: Res<PlayerMenu>,
    selection: Res<QuestSelection>,
    rows: Query<&QuestRow>,
    captures: &Query<(), With<Screenshot>>,
    animations: Query<&AnimationPlayer>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    subtabs: Query<(&QuestSubtabButton, &ComputedNode, &UiGlobalTransform)>,
    mut pointer: MessageWriter<PointerInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    dead: bool,
    collider: bool,
    death: &DeathAnimation,
) {
    match *stage {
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
                *stage = Check::WaitCollapseCapture(capture(&mut commands, "nemi-collapse"));
            }
        }
        Check::WaitCollapseCapture(photo) if !captures.contains(photo) => {
            *stage = Check::OpenLog;
        }
        Check::OpenLog if !dialogue.is_open() => {
            keys.press(KeyCode::Tab);
            *stage = Check::ClickFailedSubtab(ClickPhase::Move);
        }
        Check::ClickFailedSubtab(phase) => {
            if phase == ClickPhase::Move {
                assert!(log.is_on(MenuTab::Quest));
                assert!(
                    rows.iter()
                        .any(|row| row.id == RELIGHT_BEACON && row.status == QuestStatus::Active),
                    "the Active tab must list Relight the Beacon"
                );
            }
            assert!(
                send_ui_click(subtabs, *window, &mut pointer, phase, |button| {
                    button.0 == QuestSubtab::Failed
                }),
                "the quest log has a laid-out button for the Failed subtab"
            );
            *stage = match phase.next() {
                Some(next) => Check::ClickFailedSubtab(next),
                None => Check::VerifyFailedSubtab,
            };
        }
        Check::VerifyFailedSubtab => {
            assert_eq!(selection.selected(), Some(LAST_LIGHT));
            assert!(
                rows.iter()
                    .any(|row| row.id == LAST_LIGHT && row.status == QuestStatus::Failed),
                "the Failed tab must list The Last Light"
            );
            *stage = Check::WaitFailedSubtabCapture(capture(&mut commands, "nemi-quest-failed"));
        }
        Check::WaitFailedSubtabCapture(photo) if !captures.contains(photo) => {
            keys.press(KeyCode::Tab);
            *stage = Check::RecoverCore;
        }
        _ => {}
    }
}

fn check_solo_route(
    mut stage: ResMut<Check>,
    quest: Res<QuestJournal>,
    dialogue: Res<Dialogue>,
    catalog: &DialogueCatalog,
    bag: PlayerWrite<Inventory>,
    log: Res<PlayerMenu>,
    lights: Query<&PointLight, With<Beacon>>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    dialogue_buttons: Query<(
        Entity,
        &crate::ui::dialogue_ui::ButtonChoice,
        &ComputedNode,
        &UiGlobalTransform,
    )>,
    mut pointer: MessageWriter<PointerInput>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut exit: MessageWriter<AppExit>,
    mut player: Mut<Player>,
    mut dodge: Mut<Dodge>,
    mut transform: Mut<Transform>,
    xp: &Experience,
    progress: &CharacterProgress,
    discovered: &DiscoveredLocations,
    locations: &crate::content::Locations,
    near: impl Fn(InteractionTarget) -> bool,
    place: impl Fn(Target, Vec3, &mut Player, &mut Dodge, &mut Transform),
) {
    match *stage {
        Check::RecoverCore if log.is_open() => {}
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
                Some(catalog.notice_text(NoticeId::BeaconCoreRecoveredSolo))
            );
            // Dismiss the notice with a real pointer click on Continue so
            // dialogue mouse input is exercised end to end.
            *stage = Check::ClickCoreContinue(ClickPhase::Move);
        }
        Check::ClickCoreContinue(phase) => {
            let (_, _, layout, button_transform) = dialogue_buttons
                .single()
                .expect("the showing notice must have exactly one button");
            assert!(
                send_click_at(*window, &mut pointer, layout, button_transform, phase),
                "the showing notice button must have a clickable layout"
            );
            *stage = match phase.next() {
                Some(next) => Check::ClickCoreContinue(next),
                None => Check::VerifyCoreDismissed,
            };
        }
        Check::VerifyCoreDismissed => {
            assert!(
                !dialogue.is_open(),
                "clicking the notice's Continue button must dismiss it"
            );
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
            assert_eq!(
                dialogue.text(),
                Some(catalog.notice_text(NoticeId::BeaconRestored))
            );
            assert_eq!(bag.count(ItemKind::BeaconCore), 0);
            assert!(quest.is_complete(RELIGHT_BEACON));
            assert_eq!(quest.status(LAST_LIGHT), Some(QuestStatus::Failed));
            assert_eq!(quest.status(OLD_RELAY), Some(QuestStatus::Active));
            assert!(quest.beacon_powered());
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
            info!(
                "NEMI SMOKE PASS: fled, awarded kill and beacon XP, failed Last Light, and relit the beacon solo"
            );
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}
