//! Play the spear and trident tutorials before the equipment and quest checks.
use super::SmokeCommands;
use bevy::{input::InputSystems, prelude::*};

use super::inventory::{InventorySmoke, click, pointer_click, walk};
use crate::{
    GameState,
    camera::Orbit,
    combat::HitReaction,
    combat_feedback::AttackImpact,
    content::{ContentId, Items, SkillModifierTarget, Skills},
    equipment::{Equipment, EquipmentSlot, WeaponKind, WornEquipment},
    interaction::{InteractionTarget, Nearby},
    inventory::{Inventory, ItemKind, Pickup},
    loading::PendingScene,
    player::Player,
    player::PlayerRead,
    player_menu::{MenuTab, PlayerMenu},
    practice_dummy::{DUMMY_DEPTH_M, PracticeDummy},
    skills::{SkillContext, SkillModifiers, SkillRanks},
    ui::inventory_ui::{InventoryAction, InventoryRow},
    weapon::{GRIP_SIDE, WeaponAttack, WeaponStance},
};

pub struct SpearSmokePlugin;
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub enum SpearSmoke {
    #[default]
    Collect,
    Select,
    Equip,
    Close,
    Holster,
    DrawEquipped,
    HolsterEquipped,
    Draw,
    Approach,
    Chamber,
    Impact,
    Recovery,
    StartMiss,
    Miss,
    WideSweepMiss,
    WideSweepGrant,
    WideSweepHit,
    WormEncounter,
    Unequip,
    SwitchToDrop,
    SelectDrop,
    Drop,
    ConfirmDrop,
    CloseBag,
    Recollect,
    Done,
}

impl SpearSmoke {
    pub fn done(&self) -> bool {
        *self == Self::Done
    }
}
impl Plugin for SpearSmokePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SpearSmoke>()
            .init_resource::<super::worm::Encounter>()
            .add_systems(
                PreUpdate,
                drive
                    .after(InputSystems)
                    .after(super::inventory::drive)
                    .before(super::equipment::drive)
                    .before(crate::pause::PauseInputSystems)
                    .before(crate::player::input),
            )
            .add_systems(
                PreUpdate,
                super::worm::fight
                    .after(drive)
                    .before(crate::player::input)
                    .before(crate::pause::PauseInputSystems),
            );
    }
}

pub(super) fn drive(
    materials: Res<InventorySmoke>,
    smoke: ResMut<SpearSmoke>,
    (state, menu): (Res<State<GameState>>, Res<PlayerMenu>),
    time: Res<Time>,
    (captured_at, testing_trident, holstered_weapon, turn_armed): (
        Local<f32>,
        Local<bool>,
        Local<Option<Entity>>,
        Local<bool>,
    ),
    (wide_stand, wide_thrusted, wide_wait, items, skills): (
        Local<Option<Vec3>>,
        Local<bool>,
        Local<u32>,
        Option<Res<Items>>,
        Option<Res<Skills>>,
    ),
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    nearby: Res<Nearby>,
    mut player: Query<(
        Entity,
        &Transform,
        &Player,
        &WeaponStance,
        &WeaponAttack,
        &mut SkillRanks,
        Option<&SkillModifiers>,
    )>,
    (dummy, impacts): (
        Query<(&HitReaction, &Transform), With<PracticeDummy>>,
        Query<&Transform, With<AttackImpact>>,
    ),
    pickups: Query<(&Pickup, &Transform)>,
    (worn, names): (
        Query<(Entity, &WornEquipment, &ChildOf), Without<PendingScene>>,
        Query<&Name>,
    ),
    (actions, tabs): (Query<(Entity, &InventoryAction)>, Query<(Entity, &MenuTab)>),
    (mut keys, mut buttons, orbit): (
        ResMut<ButtonInput<KeyCode>>,
        ResMut<ButtonInput<MouseButton>>,
        ResMut<Orbit>,
    ),
    mut commands: SmokeCommands,
) {
    if !materials.done || smoke.done() {
        return;
    }
    let (weapon, screenshot_name) = if *testing_trident {
        (ItemKind::Trident, "trident")
    } else {
        (ItemKind::FieldSpear, "spear")
    };
    let capture = |commands: &mut SmokeCommands, stage: &str| {
        super::capture(commands, &format!("{screenshot_name}-{stage}"))
    };
    let now = time.elapsed_secs();
    let (player_entity, transform, controller, stance, thrust, mut ranks, modifiers) = player
        .single_mut()
        .expect("spear smoke requires one loaded player");
    let (dummy, dummy_transform) = dummy
        .single()
        .expect("spear smoke requires one loaded practice dummy");
    keys.reset_all();
    buttons.reset_all();
    let (items, skills) = (items.as_deref(), skills.as_deref());

    match *smoke {
        SpearSmoke::Collect
        | SpearSmoke::Recollect
        | SpearSmoke::Select
        | SpearSmoke::Equip
        | SpearSmoke::Close
        | SpearSmoke::Holster
        | SpearSmoke::DrawEquipped
        | SpearSmoke::HolsterEquipped
        | SpearSmoke::Draw => check_spear_equipment(
            smoke,
            state,
            menu,
            testing_trident,
            holstered_weapon,
            inventory,
            equipment,
            nearby,
            pickups,
            worn,
            names,
            actions,
            tabs,
            keys,
            orbit,
            commands,
            weapon,
            transform,
            stance,
        ),
        SpearSmoke::Approach
        | SpearSmoke::Chamber
        | SpearSmoke::Impact
        | SpearSmoke::Recovery
        | SpearSmoke::StartMiss
        | SpearSmoke::Miss => check_spear_combat(
            smoke,
            state,
            menu,
            captured_at,
            turn_armed,
            testing_trident,
            holstered_weapon,
            equipment,
            dummy,
            impacts,
            worn,
            names,
            keys,
            buttons,
            orbit,
            commands,
            capture,
            now,
            transform,
            controller,
            stance,
            thrust,
            dummy_transform,
        ),
        SpearSmoke::WideSweepMiss | SpearSmoke::WideSweepGrant | SpearSmoke::WideSweepHit => {
            if let (Some(items), Some(skills)) = (items, skills) {
                check_wide_sweep_reach(
                    smoke,
                    items,
                    skills,
                    wide_stand,
                    wide_thrusted,
                    wide_wait,
                    &mut ranks,
                    modifiers,
                    dummy,
                    impacts,
                    &mut keys,
                    &mut buttons,
                    orbit,
                    &mut commands,
                    capture,
                    player_entity,
                    transform,
                    thrust,
                    dummy_transform,
                )
            }
        }
        SpearSmoke::Unequip
        | SpearSmoke::SwitchToDrop
        | SpearSmoke::SelectDrop
        | SpearSmoke::Drop
        | SpearSmoke::ConfirmDrop
        | SpearSmoke::CloseBag => check_spear_drop(
            smoke, menu, inventory, worn, actions, tabs, keys, orbit, commands, weapon,
        ),
        SpearSmoke::WormEncounter | SpearSmoke::Done => {}
    }
}

fn check_spear_equipment(
    mut smoke: ResMut<SpearSmoke>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    mut testing_trident: Local<bool>,
    mut holstered_weapon: Local<Option<Entity>>,
    inventory: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    nearby: Res<Nearby>,
    pickups: Query<(&Pickup, &Transform)>,
    worn: Query<(Entity, &WornEquipment, &ChildOf), Without<PendingScene>>,
    names: Query<&Name>,
    actions: Query<(Entity, &InventoryAction)>,
    tabs: Query<(Entity, &MenuTab)>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    weapon: ItemKind,
    transform: &Transform,
    stance: &WeaponStance,
) {
    match *smoke {
        SpearSmoke::Collect | SpearSmoke::Recollect
            if *state.get() == GameState::Playing && !menu.is_open() =>
        {
            // A fresh arena spawn is empty-handed and starts holstered
            // (fists undrawn); the trident cycle legitimately re-enters
            // Collect drawn, so only the first cycle asserts this.
            if *smoke == SpearSmoke::Collect && !*testing_trident {
                assert_eq!(
                    *stance,
                    WeaponStance::Holstered,
                    "empty-handed spawn must start holstered"
                );
            }
            if inventory.count(weapon) == 1 {
                if *smoke == SpearSmoke::Recollect {
                    assert_eq!(equipment.get(EquipmentSlot::MainHand), None);
                    info!(
                        "SPEAR SMOKE PASS: collected, equipped, hit, missed, unequipped, dropped and recollected {}",
                        weapon
                    );
                    if *testing_trident {
                        *smoke = SpearSmoke::Done;
                    } else {
                        *testing_trident = true;
                        *smoke = SpearSmoke::Collect;
                    }
                } else {
                    keys.press(KeyCode::KeyI);
                    *smoke = SpearSmoke::Select;
                }
            } else if matches!(nearby.0, Some((_, InteractionTarget::Pickup(p))) if p.item == weapon)
            {
                keys.press(KeyCode::KeyE);
            } else {
                let (_, target) = pickups
                    .iter()
                    .find(|(p, _)| p.item == weapon)
                    .expect("the uncollected weapon must have a world pickup");
                walk(
                    &mut keys,
                    &mut orbit,
                    transform.translation,
                    target.translation,
                );
            }
        }
        SpearSmoke::Select if menu.is_on(MenuTab::Inventory) => {
            click(&mut commands.ecs, MenuTab::Equipment, &tabs);
        }
        SpearSmoke::Select if menu.is_on(MenuTab::Equipment) => {
            click(
                &mut commands.ecs,
                InventoryAction::ToggleSlot(EquipmentSlot::MainHand),
                &actions,
            );
            *smoke = SpearSmoke::Equip;
        }
        SpearSmoke::Equip => {
            click(
                &mut commands.ecs,
                super::inventory::equip_candidate(&actions, EquipmentSlot::MainHand, weapon),
                &actions,
            );
            *smoke = SpearSmoke::Close;
        }
        SpearSmoke::Close if worn.iter().any(|(_, piece, _)| piece.item == weapon) => {
            assert_eq!(equipment.get(EquipmentSlot::MainHand), Some(weapon));
            assert_eq!(inventory.count(weapon), 0);
            keys.press(KeyCode::Tab);
            *smoke = SpearSmoke::Holster;
        }
        SpearSmoke::Holster if !menu.is_open() => {
            *holstered_weapon = worn
                .iter()
                .find_map(|(entity, piece, _)| (piece.item == weapon).then_some(entity));
            assert!(holstered_weapon.is_some());
            if *stance == WeaponStance::Holstered {
                // An empty-handed spawn starts holstered, so the freshly
                // equipped weapon must be drawn before it can holster.
                keys.press(KeyCode::KeyX);
                *smoke = SpearSmoke::DrawEquipped;
            } else {
                keys.press(KeyCode::KeyX);
                *smoke = SpearSmoke::HolsterEquipped;
            }
        }
        SpearSmoke::DrawEquipped => {
            assert_eq!(*stance, WeaponStance::Drawn);
            keys.press(KeyCode::KeyX);
            *smoke = SpearSmoke::HolsterEquipped;
        }
        SpearSmoke::HolsterEquipped => {
            assert_eq!(*stance, WeaponStance::Holstered);
            let (_, _, parent) = worn
                .get(holstered_weapon.unwrap())
                .expect("holstering keeps the worn polearm scene");
            assert_eq!(
                names
                    .get(parent.parent())
                    .expect("the holstered polearm must be parented to a named socket")
                    .as_str(),
                crate::equipment::POLEARM_HOLSTER_BONE
            );
            keys.press(KeyCode::KeyX);
            *smoke = SpearSmoke::Draw;
        }
        SpearSmoke::Draw => {
            *smoke = SpearSmoke::Approach;
        }
        _ => {}
    }
}

fn check_spear_combat(
    mut smoke: ResMut<SpearSmoke>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    mut captured_at: Local<f32>,
    mut turn_armed: Local<bool>,
    testing_trident: Local<bool>,
    holstered_weapon: Local<Option<Entity>>,
    equipment: PlayerRead<Equipment>,
    dummy: &HitReaction,
    impacts: Query<&Transform, With<AttackImpact>>,
    worn: Query<(Entity, &WornEquipment, &ChildOf), Without<PendingScene>>,
    names: Query<&Name>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    capture: impl Fn(&mut SmokeCommands, &str) -> Entity,
    now: f32,
    transform: &Transform,
    controller: &Player,
    stance: &WeaponStance,
    thrust: &WeaponAttack,
    dummy_transform: &Transform,
) {
    let mut turn_checked = false;
    if matches!(*smoke, SpearSmoke::Chamber | SpearSmoke::Impact)
        && (thrust.active() || dummy.remaining > 0.0)
    {
        orbit.yaw = std::f32::consts::PI;
        if *turn_armed {
            assert!(
                (transform.rotation * Vec3::Z).z > 0.99,
                "the player must turn toward the dummy during the thrust"
            );
            turn_checked = true;
        } else {
            *turn_armed = true;
        }
    }
    match *smoke {
        SpearSmoke::Approach if *state.get() == GameState::Playing && !menu.is_open() => {
            assert_eq!(*stance, WeaponStance::Drawn);
            let (_, _, parent) = worn
                .get(holstered_weapon.unwrap())
                .expect("drawing keeps the worn polearm scene");
            assert_eq!(
                names
                    .get(parent.parent())
                    .expect("the drawn polearm must be parented to a named socket")
                    .as_str(),
                "spear_grip"
            );
            let position = dummy_transform.translation + Vec3::new(-GRIP_SIDE, 0.0, -2.0);
            if transform
                .translation
                .with_y(0.0)
                .distance(position.with_y(0.0))
                > 0.22
            {
                walk(&mut keys, &mut orbit, transform.translation, position);
            } else if controller.grounded {
                orbit.yaw = std::f32::consts::PI + 0.95;
                orbit.distance = 4.5;
                buttons.press(MouseButton::Left);
                *captured_at = now;
                *turn_armed = false;
                *smoke = SpearSmoke::Chamber;
            }
        }
        SpearSmoke::Chamber | SpearSmoke::Impact if dummy.remaining > 0.0 && turn_checked => {
            assert!(thrust.active());
            let impact = impacts
                .single()
                .expect("each landed dummy hit must spawn one impact");
            assert!(impact.translation.distance(dummy_transform.translation) < 0.85);
            capture(&mut commands, "hit");
            *smoke = SpearSmoke::Recovery;
        }
        SpearSmoke::Chamber | SpearSmoke::Impact if thrust.active() => {
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
            keys.press(KeyCode::Space);
            assert!(controller.grounded);
            if now - *captured_at > 0.07 {
                assert_eq!(controller.velocity.xz(), Vec2::ZERO);
            }
            if *smoke == SpearSmoke::Chamber && now - *captured_at >= 3.0 / 24.0 {
                capture(&mut commands, "chamber");
                *smoke = SpearSmoke::Impact;
            }
        }
        SpearSmoke::Chamber | SpearSmoke::Impact if now - *captured_at > 0.3 => {
            panic!(
                "the smoke thrust did not reach the dummy: grounded {}, weapon {:?}",
                controller.grounded,
                equipment.get(EquipmentSlot::MainHand)
            );
        }
        SpearSmoke::Recovery if !thrust.active() && dummy.remaining == 0.0 => {
            assert!(
                impacts.is_empty(),
                "the impact must expire after its brief flash"
            );
            orbit.yaw = 0.0;
            buttons.press(MouseButton::Left);
            *smoke = SpearSmoke::StartMiss;
        }
        SpearSmoke::StartMiss => {
            assert!(thrust.active(), "aiming away must start a real thrust");
            *smoke = SpearSmoke::Miss;
        }
        SpearSmoke::Miss => {
            assert_eq!(dummy.remaining, 0.0, "aiming away must miss the dummy");
            assert!(
                impacts.is_empty(),
                "a missed thrust must not spawn an impact"
            );
            if !thrust.active() {
                if *testing_trident {
                    *smoke = SpearSmoke::WormEncounter;
                } else {
                    *smoke = SpearSmoke::WideSweepMiss;
                }
            }
        }
        _ => {}
    }
}

const WIDE_SWEEP: ContentId = ContentId::new("wide_sweep");

/// Stand point south of the dummy whose front face sits midway between
/// the field spear's base and Wide Sweep reach bounds, measured from the
/// thrust origin at the player's side.
fn wide_sweep_stand(items: &Items, skills: &Skills, dummy: &Transform) -> Vec3 {
    use az::CheckedAs as _;
    let (_, stats) = items[ItemKind::FieldSpear]
        .attack()
        .expect("the field spear has melee stats");
    let ranks = SkillRanks::default().with_rank(WIDE_SWEEP, 1);
    let modifiers = SkillModifiers::derive(skills, &ranks).expect("wide sweep derives in smoke");
    let context = SkillContext {
        weapon_kind: Some(WeaponKind::Spear),
        ..SkillContext::default()
    };
    let multiplier = modifiers.multiplier(SkillModifierTarget::MeleeReach, &context);
    assert!(
        multiplier > 1.0,
        "wide sweep must extend spear reach in smoke"
    );
    let bound = |factor: f64| {
        (f64::from(stats.reach_m) * factor + f64::from(stats.contact_radius_m))
            .checked_as::<f32>()
            .expect("stand distances fit in f32")
    };
    let front_m = (bound(1.0) + bound(multiplier)) / 2.0;
    dummy.translation + Vec3::new(-GRIP_SIDE, 0.0, -(front_m + DUMMY_DEPTH_M / 2.0))
}

/// Move the player to the wide sweep stand point's ground position,
/// keeping height and facing. Deferred commands keep the driver queries
/// read-only and disjoint.
fn stand_at(commands: &mut SmokeCommands, entity: Entity, transform: &Transform, stand: Vec3) {
    let mut next = *transform;
    next.translation.x = stand.x;
    next.translation.z = stand.z;
    commands.ecs.entity(entity).insert(next);
}

/// Verify Wide Sweep reach against the practice dummy: after the ordinary
/// spear miss, thrust from midway between base and modified reach without
/// the perk, then grant rank one and thrust again from the same spot.
fn check_wide_sweep_reach(
    mut smoke: ResMut<SpearSmoke>,
    items: &Items,
    skills: &Skills,
    mut wide_stand: Local<Option<Vec3>>,
    mut wide_thrusted: Local<bool>,
    mut wide_wait: Local<u32>,
    ranks: &mut SkillRanks,
    modifiers: Option<&SkillModifiers>,
    dummy: &HitReaction,
    impacts: Query<&Transform, With<AttackImpact>>,
    keys: &mut ButtonInput<KeyCode>,
    buttons: &mut ButtonInput<MouseButton>,
    mut orbit: ResMut<Orbit>,
    commands: &mut SmokeCommands,
    capture: impl Fn(&mut SmokeCommands, &str) -> Entity,
    player_entity: Entity,
    transform: &Transform,
    thrust: &WeaponAttack,
    dummy_transform: &Transform,
) {
    let context = SkillContext {
        weapon_kind: Some(WeaponKind::Spear),
        ..SkillContext::default()
    };
    let stand = *wide_stand.get_or_insert_with(|| wide_sweep_stand(items, skills, dummy_transform));
    match *smoke {
        SpearSmoke::WideSweepMiss => {
            if thrust.active() {
                // Assert while the swing is active: the dummy's hit
                // reaction and the impact flash both expire before spear
                // recovery ends, so post-recovery signals alone cannot
                // distinguish a hit from a miss.
                assert_eq!(
                    dummy.remaining, 0.0,
                    "without wide sweep the midway thrust must miss"
                );
                assert!(
                    impacts.is_empty(),
                    "a missed midway thrust must not spawn an impact"
                );
                return;
            }
            if *wide_thrusted {
                assert_eq!(
                    dummy.remaining, 0.0,
                    "without wide sweep the midway thrust must miss"
                );
                assert!(
                    impacts.is_empty(),
                    "a missed midway thrust must not spawn an impact"
                );
                ranks.set_rank(WIDE_SWEEP, 1);
                *wide_thrusted = false;
                *wide_wait = 0;
                *smoke = SpearSmoke::WideSweepGrant;
                return;
            }
            assert_eq!(
                ranks.rank(WIDE_SWEEP),
                0,
                "wide sweep starts unlearned in smoke"
            );
            stand_at(commands, player_entity, transform, stand);
            orbit.yaw = std::f32::consts::PI;
            orbit.distance = 4.5;
            buttons.press(MouseButton::Left);
            *wide_thrusted = true;
        }
        SpearSmoke::WideSweepGrant => {
            stand_at(commands, player_entity, transform, stand);
            let ready = modifiers.is_some_and(|modifiers| {
                modifiers.multiplier(SkillModifierTarget::MeleeReach, &context) > 1.0
            });
            if ready {
                orbit.yaw = std::f32::consts::PI;
                orbit.distance = 4.5;
                buttons.press(MouseButton::Left);
                *wide_thrusted = true;
                *wide_wait = 0;
                *smoke = SpearSmoke::WideSweepHit;
            } else {
                *wide_wait += 1;
                assert!(
                    *wide_wait <= 300,
                    "wide sweep modifiers never synced after granting rank one"
                );
            }
        }
        SpearSmoke::WideSweepHit if dummy.remaining > 0.0 => {
            let impact = impacts
                .single()
                .expect("the wide sweep hit must spawn one impact");
            assert!(impact.translation.distance(dummy_transform.translation) < 0.85);
            capture(commands, "wide-sweep");
            info!("WIDE SWEEP SMOKE PASS: rank one reaches the dummy beyond base spear reach");
            ranks.set_rank(WIDE_SWEEP, 0);
            *wide_stand = None;
            *wide_thrusted = false;
            keys.press(KeyCode::KeyI);
            *smoke = SpearSmoke::Unequip;
        }
        SpearSmoke::WideSweepHit if thrust.active() => {
            orbit.yaw = std::f32::consts::PI;
            *wide_wait += 1;
            assert!(
                *wide_wait <= 90,
                "the wide sweep thrust did not reach the dummy beyond base reach"
            );
        }
        SpearSmoke::WideSweepHit if *wide_thrusted && !thrust.active() => {
            panic!("the wide sweep thrust ended without reaching the dummy beyond base reach");
        }
        _ => {}
    }
}

fn check_spear_drop(
    mut smoke: ResMut<SpearSmoke>,
    menu: Res<PlayerMenu>,
    inventory: PlayerRead<Inventory>,
    worn: Query<(Entity, &WornEquipment, &ChildOf), Without<PendingScene>>,
    actions: Query<(Entity, &InventoryAction)>,
    tabs: Query<(Entity, &MenuTab)>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    weapon: ItemKind,
) {
    match *smoke {
        SpearSmoke::Unequip if menu.is_on(MenuTab::Inventory) => {
            click(&mut commands.ecs, MenuTab::Equipment, &tabs);
        }
        SpearSmoke::Unequip if menu.is_on(MenuTab::Equipment) => {
            click(
                &mut commands.ecs,
                InventoryAction::ToggleSlot(EquipmentSlot::MainHand),
                &actions,
            );
            *smoke = SpearSmoke::SwitchToDrop;
        }
        SpearSmoke::SwitchToDrop => {
            click(&mut commands.ecs, MenuTab::Inventory, &tabs);
            *smoke = SpearSmoke::SelectDrop;
        }
        SpearSmoke::SelectDrop if menu.is_on(MenuTab::Inventory) => {
            assert_eq!(inventory.count(weapon), 1);
            let (row, _) = actions.iter().find(|(_, action)| {
                matches!(action, InventoryAction::Select(InventoryRow::Bag(item, _)) if *item == weapon)
            }).expect("unequipped spear has a bag row");
            commands.ecs.trigger(pointer_click(row));
            *smoke = SpearSmoke::Drop;
        }
        SpearSmoke::Drop => {
            click(&mut commands.ecs, InventoryAction::Drop, &actions);
            *smoke = SpearSmoke::ConfirmDrop;
        }
        SpearSmoke::ConfirmDrop => {
            click(&mut commands.ecs, InventoryAction::ConfirmDrop, &actions);
            *smoke = SpearSmoke::CloseBag;
        }
        SpearSmoke::CloseBag => {
            assert_eq!(
                inventory.count(weapon),
                0,
                "unequipped weapon must fit the drop clearance"
            );
            assert!(!worn.iter().any(|(_, piece, _)| piece.item == weapon));
            keys.press(KeyCode::KeyI);
            orbit.distance = 5.5;
            *smoke = SpearSmoke::Recollect;
        }
        _ => {}
    }
}
