//! Opt-in equipment playthrough using the live inventory UI and animated player rig.
use super::SmokeCommands;
use super::inventory::{InventorySmoke, click, equip_candidate, pointer_click, walk};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    combat::HitReaction,
    combat_feedback::AttackImpact,
    content::Items,
    equipment::{Equipment, EquipmentSlot, Handedness, WeaponKind, WornEquipment},
    interaction::{InteractionTarget, Nearby},
    inventory::{Inventory, InventoryKey, ItemKind, Pickup},
    loading::PendingScene,
    player::PlayerRead,
    player::{Pace, Player},
    practice_dummy::PracticeDummy,
    ui::inventory_ui::{InventoryAction, InventoryRow, StrengthWarning, StrengthWarningClose},
    ui::menu_ui::PlayerMenuScreen,
    ui::menu_ui::{MenuTab, PlayerMenu},
    weapon::{Hand, WeaponAttack, WeaponStance},
};
use bevy::{
    ecs::system::SystemParam, input::InputSystems, prelude::*, render::view::screenshot::Screenshot,
};
use strum::VariantArray;

pub struct EquipmentSmokePlugin;

#[derive(Resource, Default, Debug, PartialEq)]
pub(super) enum ShortswordStep {
    #[default]
    Collect,
    EquipMain,
    EquipOffHand(Entity),
    CheckWorn,
    Holster,
    HolsteredIdle,
    HolsteredWalk(f32),
    HolsteredRun(f32),
    HolsteredJump(f32),
    Redraw,
    Approach,
    Swing {
        hand: Hand,
        landed: bool,
    },
    DualSwing,
    DualRecovery,
    Unequip,
    SelectDrop,
    OpenActions(InventoryKey),
    HighlightDrop(InventoryKey),
    ActivateDrop(InventoryKey),
    ConfirmDrop(InventoryKey),
    CheckDrop {
        dropped: InventoryKey,
        remaining: u32,
    },
    FistApproach,
    FistPunch {
        hand: Hand,
        landed: bool,
    },
    FistDual,
    FistDualRecovery,
    FistReholstered,
    Done,
}

#[derive(Resource)]
pub(crate) struct EquipmentSmoke {
    stage: u16,
    heavy: bool,
    timer: f32,
    screenshot: Option<Entity>,
    screen_size: Option<(Val, Val)>,
}
#[derive(SystemParam)]
pub(crate) struct View<'w, 's> {
    items: Res<'w, Items>,
    screen: Query<'w, 's, (&'static mut Node, &'static ComputedNode), With<PlayerMenuScreen>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            &'static Player,
            &'static WeaponStance,
        ),
        With<Player>,
    >,
    pickups: Query<'w, 's, (&'static Pickup, &'static Transform)>,
    actions: Query<'w, 's, (Entity, &'static InventoryAction)>,
    tabs: Query<'w, 's, (Entity, &'static MenuTab)>,
    inventory_rows:
        Query<'w, 's, (&'static InventoryAction, &'static Children), Without<PlayerMenuScreen>>,
    text: Query<'w, 's, &'static Text>,
    ranks: Query<'w, 's, &'static AttributeRanks, With<Player>>,
    strength_warning: Query<
        'w,
        's,
        (
            &'static InheritedVisibility,
            &'static ComputedNode,
            &'static Children,
        ),
        With<StrengthWarning>,
    >,
    strength_warning_close: Query<'w, 's, Entity, With<StrengthWarningClose>>,
    worn: Query<
        'w,
        's,
        (
            Entity,
            &'static WornEquipment,
            &'static ChildOf,
            &'static GlobalTransform,
            Option<&'static PendingScene>,
        ),
    >,
    nodes: Query<'w, 's, (&'static Name, &'static GlobalTransform)>,
    parents: Query<'w, 's, &'static ChildOf>,
}
impl View<'_, '_> {
    fn bag_rows(&self, item: ItemKind) -> impl Iterator<Item = (Entity, InventoryAction)> {
        self.actions.iter().filter_map(move |(entity, &action)| {
            matches!(action, InventoryAction::Select(InventoryRow::Bag(kind, _)) if kind == item)
                .then_some((entity, action))
        })
    }
}

impl EquipmentSmoke {
    pub fn stage(&self) -> u16 {
        self.stage
    }

    pub fn done(&self) -> bool {
        self.stage == 60
    }

    fn captured(&self, view: &View) -> bool {
        self.screenshot
            .is_some_and(|entity| view.captures.get(entity).is_err())
    }
}

impl Plugin for EquipmentSmokePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(EquipmentSmoke {
            stage: 0,
            heavy: false,
            timer: 0.0,
            screenshot: None,
            screen_size: None,
        })
        .init_resource::<ShortswordStep>()
        .add_systems(
            PreUpdate,
            (drive_shortswords, drive)
                .chain()
                .after(InputSystems)
                .after(super::inventory::drive)
                .after(super::spear::drive)
                .before(crate::player::input)
                .before(crate::ui::pause)
                .run_if(resource_exists::<Items>),
        );
    }
}
fn collect(
    item: ItemKind,
    bag: &Inventory,
    nearby: &Nearby,
    view: &View,
    keys: &mut ButtonInput<KeyCode>,
    orbit: &mut Orbit,
    position: Vec3,
) -> bool {
    if bag.count(item) > 0 {
        return true;
    }
    approach_pickup(item, nearby, view, keys, orbit, position);
    false
}

fn approach_pickup(
    item: ItemKind,
    nearby: &Nearby,
    view: &View,
    keys: &mut ButtonInput<KeyCode>,
    orbit: &mut Orbit,
    position: Vec3,
) {
    if matches!(nearby.0, Some((_,InteractionTarget::Pickup(pickup))) if pickup.item == item) {
        keys.press(KeyCode::KeyE);
        return;
    }
    let target = view
        .pickups
        .iter()
        .filter(|(p, _)| p.item == item)
        .min_by(|(_, a), (_, b)| {
            a.translation
                .distance_squared(position)
                .total_cmp(&b.translation.distance_squared(position))
        })
        .expect("each equipment smoke pickup must remain in the world until collected")
        .1
        .translation;
    walk(keys, orbit, position, target);
}
fn check_worn(view: &View, equipment: &Equipment, player: Entity) -> bool {
    let (_, _, _, stance) = view
        .player
        .get(player)
        .expect("equipment smoke requires the player");
    for &slot in EquipmentSlot::VARIANTS {
        let roots = view
            .worn
            .iter()
            .filter(|(_, piece, _, _, _)| piece.slot == slot)
            .collect::<Vec<_>>();
        if let Some(item) = equipment.get(slot) {
            if roots.len() != 1 || roots[0].4.is_some() {
                return false;
            }
            let (_, piece, parent, transform, _) = roots[0];
            assert_eq!(piece.item, item, "worn model does not match its slot");
            let (name, bone_transform) = view
                .nodes
                .get(parent.parent())
                .expect("worn equipment must be parented to a named rig bone");
            let handedness = view.items[item].weapon().map(WeaponKind::handedness);
            if *stance == WeaponStance::Holstered
                && let Some(handedness) = handedness
            {
                let mount = match (slot, handedness, view.items[item].weapon()) {
                    (_, _, Some(WeaponKind::Musket)) => crate::equipment::MUSKET_HOLSTER_BONE,
                    (_, _, Some(WeaponKind::Staff)) => crate::equipment::STAFF_HOLSTER_BONE,
                    (EquipmentSlot::OffHand, _, Some(WeaponKind::Pistol)) => {
                        crate::equipment::PISTOL_HOLSTER_LEFT_BONE
                    }
                    (_, _, Some(WeaponKind::Pistol)) => crate::equipment::PISTOL_HOLSTER_RIGHT_BONE,
                    (_, Handedness::TwoHanded, _) => crate::equipment::POLEARM_HOLSTER_BONE,
                    (EquipmentSlot::OffHand, _, _) => crate::equipment::LEFT_HIP_HOLSTER_BONE,
                    _ => crate::equipment::RIGHT_HIP_HOLSTER_BONE,
                };
                assert_eq!(name.as_str(), mount);
            } else {
                assert!(
                    crate::equipment::EQUIPMENT_SOCKETS
                        .into_iter()
                        .any(|socket| socket.bone == name.as_str()
                            && socket.slot == slot
                            && socket.hands == handedness)
                );
            }
            assert!(
                view.parents
                    .iter_ancestors(parent.parent())
                    .any(|entity| entity == player),
                "equipment was attached to an NPC instead of the player"
            );
            assert!(
                transform
                    .translation()
                    .distance(bone_transform.translation())
                    < 0.001,
                "worn model origin must follow its animated bone"
            );
        } else if !roots.is_empty() {
            return false;
        }
    }
    true
}

fn drive_shortswords(
    spear_smoke: Res<super::spear::SpearSmoke>,
    step: ResMut<ShortswordStep>,
    inventory_smoke: Res<InventorySmoke>,
    (menu, bag, equipment, nearby): (
        Res<PlayerMenu>,
        PlayerRead<Inventory>,
        PlayerRead<Equipment>,
        Res<Nearby>,
    ),
    attacks: Query<&WeaponAttack, With<Player>>,
    dummy: Query<(&HitReaction, &Transform), With<PracticeDummy>>,
    impacts: Query<(), With<AttackImpact>>,
    view: View,
    (time, mut sword_entities): (Res<Time>, Local<[Option<Entity>; 2]>),
    (mut keys, mut buttons, orbit): (
        ResMut<ButtonInput<KeyCode>>,
        ResMut<ButtonInput<MouseButton>>,
        ResMut<Orbit>,
    ),
    commands: SmokeCommands,
) {
    if !spear_smoke.done() || *step == ShortswordStep::Done {
        return;
    }
    let (player, transform, controller, stance) = view.player.single().expect("arena player");
    let attack = attacks.get(player).expect("Player requires WeaponAttack");
    let (dummy, dummy_transform) = dummy.single().expect("arena practice dummy");
    let (window, camera) = inventory_smoke.context.expect("arena UI context");
    keys.reset_all();
    buttons.reset_all();
    let now = time.elapsed_secs();
    let worn_swords = || {
        EquipmentSlot::HANDS.map(|slot| {
            view.worn.iter().find_map(|(entity, piece, _, _, pending)| {
                (piece.slot == slot && piece.item == ItemKind::Shortsword && pending.is_none())
                    .then_some(entity)
            })
        })
    };
    let check_holstered = |expected| {
        assert_eq!(*stance, WeaponStance::Holstered);
        assert!(check_worn(&view, &equipment, player));
        assert_eq!(
            worn_swords(),
            expected,
            "holstering keeps both sword scenes"
        );
        assert!(!attack.active(), "holstered weapons cannot attack");
    };

    match *step {
        ShortswordStep::Collect
        | ShortswordStep::EquipMain
        | ShortswordStep::EquipOffHand(_)
        | ShortswordStep::CheckWorn
        | ShortswordStep::Holster
        | ShortswordStep::HolsteredIdle
        | ShortswordStep::HolsteredWalk(..)
        | ShortswordStep::HolsteredRun(..)
        | ShortswordStep::HolsteredJump(..)
        | ShortswordStep::Redraw => equip_and_holster_swords(
            step,
            menu,
            bag,
            &equipment,
            nearby,
            &view,
            &mut sword_entities,
            keys,
            buttons,
            orbit,
            commands,
            player,
            transform,
            controller,
            window,
            camera,
            now,
            worn_swords,
            check_holstered,
        ),
        ShortswordStep::Approach
        | ShortswordStep::Swing { .. }
        | ShortswordStep::DualSwing
        | ShortswordStep::DualRecovery => check_sword_combat(
            step,
            menu,
            equipment,
            dummy,
            impacts,
            &view,
            sword_entities,
            keys,
            buttons,
            orbit,
            commands,
            player,
            transform,
            controller,
            stance,
            attack,
            dummy_transform,
            worn_swords,
        ),
        ShortswordStep::Unequip
        | ShortswordStep::SelectDrop
        | ShortswordStep::OpenActions(_)
        | ShortswordStep::HighlightDrop(_)
        | ShortswordStep::ActivateDrop(_)
        | ShortswordStep::ConfirmDrop(_)
        | ShortswordStep::CheckDrop { .. } => drop_swords(
            step, menu, bag, equipment, &view, keys, commands, player, window, camera,
        ),
        ShortswordStep::FistApproach
        | ShortswordStep::FistPunch { .. }
        | ShortswordStep::FistDual
        | ShortswordStep::FistDualRecovery
        | ShortswordStep::FistReholstered => check_fist_combat(
            step,
            menu,
            equipment,
            dummy,
            impacts,
            keys,
            buttons,
            orbit,
            commands,
            transform,
            controller,
            stance,
            attack,
            dummy_transform,
        ),
        ShortswordStep::Done => {}
    }
}

fn equip_and_holster_swords(
    mut step: ResMut<ShortswordStep>,
    menu: Res<PlayerMenu>,
    bag: PlayerRead<Inventory>,
    equipment: &Equipment,
    nearby: Res<Nearby>,
    view: &View,
    sword_entities: &mut [Option<Entity>; 2],
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    player: Entity,
    transform: &Transform,
    controller: &Player,
    window: Entity,
    camera: Entity,
    now: f32,
    worn_swords: impl Fn() -> [Option<Entity>; 2],
    check_holstered: impl Fn([Option<Entity>; 2]),
) {
    use EquipmentSlot::{MainHand, OffHand};

    match *step {
        ShortswordStep::Collect if bag.count(ItemKind::Shortsword) < 2 => {
            approach_pickup(
                ItemKind::Shortsword,
                &nearby,
                view,
                &mut keys,
                &mut orbit,
                transform.translation,
            );
        }
        ShortswordStep::Collect => {
            keys.press(KeyCode::KeyI);
            *step = ShortswordStep::EquipMain;
        }
        ShortswordStep::EquipMain if menu.accepts(MenuTab::Inventory) => {
            let mut rows = view.bag_rows(ItemKind::Shortsword);
            let (row, _) = rows.next().expect("first Shortsword has a bag row");
            let (other, _) = rows.next().expect("second Shortsword has its own bag row");
            assert!(rows.next().is_none());
            commands.ecs.trigger(PointerClick {
                count: 2,
                ..pointer_click(row, window, camera)
            });
            *step = ShortswordStep::EquipOffHand(other);
        }
        ShortswordStep::EquipOffHand(other) => {
            assert_eq!(equipment.get(MainHand), Some(ItemKind::Shortsword));
            assert_eq!(equipment.get(OffHand), None);
            assert_eq!(bag.count(ItemKind::Shortsword), 1);
            assert!(
                view.bag_rows(ItemKind::Shortsword)
                    .map(|(row, _)| row)
                    .eq([other])
            );
            commands.ecs.trigger(PointerClick {
                count: 2,
                ..pointer_click(other, window, camera)
            });
            *step = ShortswordStep::CheckWorn;
        }
        ShortswordStep::CheckWorn => {
            assert_eq!(equipment.get(MainHand), Some(ItemKind::Shortsword));
            assert_eq!(equipment.get(OffHand), Some(ItemKind::Shortsword));
            assert_eq!(bag.count(ItemKind::Shortsword), 0);
            if check_worn(view, equipment, player) {
                keys.press(KeyCode::Tab);
                *step = ShortswordStep::Holster;
            }
        }
        ShortswordStep::Holster if !menu.is_open() => {
            *sword_entities = worn_swords();
            assert!(sword_entities.iter().all(Option::is_some));
            orbit.yaw = 0.0;
            orbit.pitch = 0.18;
            orbit.distance = 3.7;
            keys.press(KeyCode::KeyX);
            *step = ShortswordStep::HolsteredIdle;
        }
        ShortswordStep::HolsteredIdle => {
            check_holstered(*sword_entities);
            buttons.press(MouseButton::Left);
            buttons.press(MouseButton::Right);
            super::capture(&mut commands, "shortswords-holstered-idle");
            *step = ShortswordStep::HolsteredWalk(now);
        }
        ShortswordStep::HolsteredWalk(started) => {
            check_holstered(*sword_entities);
            keys.press(KeyCode::KeyW);
            if now - started > 0.3 {
                assert!(
                    controller.grounded
                        && controller.pace == Pace::Walk
                        && controller.velocity.xz().length() > 0.1
                );
                super::capture(&mut commands, "shortswords-holstered-walk");
                keys.press(KeyCode::CapsLock);
                *step = ShortswordStep::HolsteredRun(now);
            }
        }
        ShortswordStep::HolsteredRun(started) => {
            check_holstered(*sword_entities);
            keys.press(KeyCode::KeyW);
            if now - started > 0.3 {
                assert!(controller.grounded && controller.pace == Pace::Run);
                super::capture(&mut commands, "shortswords-holstered-run");
                keys.press(KeyCode::CapsLock);
                keys.press(KeyCode::Space);
                *step = ShortswordStep::HolsteredJump(now);
            }
        }
        ShortswordStep::HolsteredJump(started) if now - started > 0.22 => {
            check_holstered(*sword_entities);
            assert!(!controller.grounded);
            super::capture(&mut commands, "shortswords-holstered-jump");
            *step = ShortswordStep::Redraw;
        }
        ShortswordStep::Redraw if controller.grounded => {
            check_holstered(*sword_entities);
            keys.press(KeyCode::KeyX);
            *step = ShortswordStep::Approach;
        }
        _ => {}
    }
}

fn check_sword_combat(
    mut step: ResMut<ShortswordStep>,
    menu: Res<PlayerMenu>,
    equipment: PlayerRead<Equipment>,
    dummy: &HitReaction,
    impacts: Query<(), With<AttackImpact>>,
    view: &View,
    sword_entities: Local<[Option<Entity>; 2]>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    player: Entity,
    transform: &Transform,
    controller: &Player,
    stance: &WeaponStance,
    attack: &WeaponAttack,
    dummy_transform: &Transform,
    worn_swords: impl Fn() -> [Option<Entity>; 2],
) {
    match *step {
        ShortswordStep::Approach if !menu.is_open() => {
            assert_eq!(*stance, WeaponStance::Drawn);
            assert!(check_worn(view, &equipment, player));
            assert_eq!(
                worn_swords(),
                *sword_entities,
                "drawing keeps both sword scenes"
            );
            let position = dummy_transform.translation - Vec3::Z * 1.2;
            if transform.translation.xz().distance(position.xz()) > 0.17 {
                walk(&mut keys, &mut orbit, transform.translation, position);
            } else if controller.grounded {
                orbit.yaw = std::f32::consts::PI;
                orbit.distance = 3.5;
                buttons.press(MouseButton::Left);
                *step = ShortswordStep::Swing {
                    hand: Hand::Main,
                    landed: false,
                };
            }
        }
        ShortswordStep::Swing {
            hand,
            landed: false,
        } => {
            assert!(
                attack.current(hand).is_some(),
                "mouse click must start a swing"
            );
            if dummy.remaining > 0.0 {
                let side = if hand == Hand::Main { "main" } else { "off" };
                super::capture(&mut commands, &format!("shortsword-{side}-hit"));
                *step = ShortswordStep::Swing { hand, landed: true };
            }
        }
        ShortswordStep::Swing { hand, landed: true }
            if !attack.active() && dummy.remaining == 0.0 =>
        {
            if hand == Hand::Main {
                buttons.press(MouseButton::Right);
                *step = ShortswordStep::Swing {
                    hand: Hand::Off,
                    landed: false,
                };
            } else {
                buttons.press(MouseButton::Left);
                buttons.press(MouseButton::Right);
                *step = ShortswordStep::DualSwing;
            }
        }
        ShortswordStep::DualSwing => {
            assert!(
                Hand::VARIANTS
                    .iter()
                    .all(|&hand| attack.current(hand).is_some())
            );
            if dummy.remaining > 0.0 {
                assert_eq!(impacts.iter().count(), 2, "both swords must hit the dummy");
                for (_, piece, _, worn, _) in &view.worn {
                    assert_eq!(piece.item, ItemKind::Shortsword);
                    assert!(
                        worn.translation().z - transform.translation.z > 0.4,
                        "{:?} sword must extend forward during the dual strike",
                        piece.slot,
                    );
                }
                super::capture(&mut commands, "shortsword-dual-hit");
                *step = ShortswordStep::DualRecovery;
            }
        }
        ShortswordStep::DualRecovery if !attack.active() && dummy.remaining == 0.0 => {
            keys.press(KeyCode::Tab);
            *step = ShortswordStep::Unequip;
        }
        _ => {}
    }
}

fn check_fist_combat(
    mut step: ResMut<ShortswordStep>,
    menu: Res<PlayerMenu>,
    equipment: PlayerRead<Equipment>,
    dummy: &HitReaction,
    impacts: Query<(), With<AttackImpact>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut buttons: ResMut<ButtonInput<MouseButton>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    transform: &Transform,
    controller: &Player,
    stance: &WeaponStance,
    attack: &WeaponAttack,
    dummy_transform: &Transform,
) {
    // Both swords are dropped, so the drawn stance now draws fists.
    assert!(
        crate::weapon::hands_empty(&equipment),
        "the fist phase requires empty hands"
    );
    match *step {
        ShortswordStep::FistApproach if !menu.is_open() => {
            if *stance == WeaponStance::Holstered {
                keys.press(KeyCode::KeyX);
                return;
            }
            assert_eq!(*stance, WeaponStance::Drawn);
            let position = dummy_transform.translation - Vec3::Z * 1.2;
            if transform.translation.xz().distance(position.xz()) > 0.17 {
                walk(&mut keys, &mut orbit, transform.translation, position);
            } else if controller.grounded {
                orbit.yaw = std::f32::consts::PI;
                orbit.distance = 3.5;
                // Retry the click until the swing gate opens (grounded
                // this frame is checked by the attack system later).
                buttons.press(MouseButton::Left);
                if attack
                    .current(Hand::Main)
                    .is_some_and(|swing| swing.is_fist())
                {
                    super::capture(&mut commands, "fist-guard");
                    *step = ShortswordStep::FistPunch {
                        hand: Hand::Main,
                        landed: false,
                    };
                }
            }
        }
        ShortswordStep::FistPunch {
            hand,
            landed: false,
        } => {
            let swing = attack
                .current(hand)
                .expect("mouse click must start a punch");
            assert!(
                swing.is_fist(),
                "empty hands must punch, not swing a weapon"
            );
            if dummy.remaining > 0.0 {
                let side = if hand == Hand::Main { "main" } else { "off" };
                super::capture(&mut commands, &format!("fist-{side}-hit"));
                *step = ShortswordStep::FistPunch { hand, landed: true };
            }
        }
        ShortswordStep::FistPunch { hand, landed: true }
            if !attack.active() && dummy.remaining == 0.0 =>
        {
            if hand == Hand::Main {
                buttons.press(MouseButton::Right);
                *step = ShortswordStep::FistPunch {
                    hand: Hand::Off,
                    landed: false,
                };
            } else {
                buttons.press(MouseButton::Left);
                buttons.press(MouseButton::Right);
                *step = ShortswordStep::FistDual;
            }
        }
        ShortswordStep::FistDual => {
            assert!(
                Hand::VARIANTS
                    .iter()
                    .all(|&hand| attack.current(hand).is_some_and(|swing| swing.is_fist())),
                "both fists must punch together"
            );
            if dummy.remaining > 0.0 {
                assert_eq!(impacts.iter().count(), 2, "both punches must hit the dummy");
                super::capture(&mut commands, "fist-dual-hit");
                *step = ShortswordStep::FistDualRecovery;
            }
        }
        ShortswordStep::FistDualRecovery if !attack.active() && dummy.remaining == 0.0 => {
            keys.press(KeyCode::KeyX);
            *step = ShortswordStep::FistReholstered;
        }
        ShortswordStep::FistReholstered => {
            assert_eq!(*stance, WeaponStance::Holstered);
            assert!(!attack.active(), "holstered fists cannot punch");
            super::capture(&mut commands, "fist-holstered");
            info!(
                "FIST SMOKE PASS: drew fists, guarded, punched solo and together, and reholstered"
            );
            *step = ShortswordStep::Done;
        }
        _ => {}
    }
}

fn drop_swords(
    mut step: ResMut<ShortswordStep>,
    menu: Res<PlayerMenu>,
    bag: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    view: &View,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    player: Entity,
    window: Entity,
    camera: Entity,
) {
    macro_rules! click {
        ($action:expr) => {
            click(&mut commands.ecs, $action, &view.actions, window, camera)
        };
    }
    match *step {
        ShortswordStep::Unequip if menu.accepts(MenuTab::Inventory) => {
            click(
                &mut commands.ecs,
                MenuTab::Equipment,
                &view.tabs,
                window,
                camera,
            );
        }
        ShortswordStep::Unequip if menu.accepts(MenuTab::Equipment) => {
            if let Some(slot) = EquipmentSlot::HANDS
                .into_iter()
                .find(|&slot| equipment.get(slot).is_some())
            {
                click!(InventoryAction::ToggleSlot(slot));
            } else if check_worn(view, &equipment, player) {
                assert_eq!(bag.count(ItemKind::Shortsword), 2);
                click(
                    &mut commands.ecs,
                    MenuTab::Inventory,
                    &view.tabs,
                    window,
                    camera,
                );
                *step = ShortswordStep::SelectDrop;
            }
        }
        ShortswordStep::SelectDrop if menu.accepts(MenuTab::Inventory) => {
            if bag.count(ItemKind::Shortsword) == 2 {
                super::capture(&mut commands, "inventory-two-shortswords");
            }
            let (_, action) = view
                .bag_rows(ItemKind::Shortsword)
                .next()
                .expect("a Shortsword remains in the bag");
            let InventoryAction::Select(InventoryRow::Bag(_, key)) = action else {
                panic!("expected a keyed backpack row");
            };
            click!(action);
            *step = ShortswordStep::OpenActions(key);
        }
        ShortswordStep::OpenActions(key) => {
            keys.press(KeyCode::KeyE);
            *step = ShortswordStep::HighlightDrop(key);
        }
        ShortswordStep::HighlightDrop(key) => {
            keys.press(KeyCode::KeyS);
            *step = ShortswordStep::ActivateDrop(key);
        }
        ShortswordStep::ActivateDrop(key) => {
            keys.press(KeyCode::Enter);
            *step = ShortswordStep::ConfirmDrop(key);
        }
        ShortswordStep::ConfirmDrop(key) => {
            click!(InventoryAction::ConfirmDrop);
            *step = ShortswordStep::CheckDrop {
                dropped: key,
                remaining: bag.count(ItemKind::Shortsword) - 1,
            };
        }
        ShortswordStep::CheckDrop { dropped, remaining } => {
            assert!(
                bag.entry(dropped).is_none(),
                "the chosen sword must leave the bag"
            );
            assert_eq!(
                bag.count(ItemKind::Shortsword),
                remaining,
                "drop one sword per confirmation"
            );
            if remaining > 0 {
                *step = ShortswordStep::SelectDrop;
                return;
            }
            keys.press(KeyCode::Tab);
            info!(
                "SHORTSWORD SMOKE PASS: collected, equipped and dropped both swords, and landed solo and simultaneous strikes"
            );
            // Empty hands with the stance still drawn: the fist phase.
            *step = ShortswordStep::FistApproach;
        }
        _ => {}
    }
}

pub(super) fn drive(
    swords: Res<ShortswordStep>,
    smoke: ResMut<EquipmentSmoke>,
    inventory_smoke: Res<InventorySmoke>,
    (state, menu): (Res<State<GameState>>, Res<PlayerMenu>),
    time: Res<Time>,
    bag: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    nearby: Res<Nearby>,
    view: View,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    orbit: ResMut<Orbit>,
    commands: SmokeCommands,
    mut last_log: Local<f32>,
) {
    if *swords != ShortswordStep::Done
        || !inventory_smoke.done
        || smoke.done()
        || keys.just_pressed(KeyCode::Tab)
    {
        return;
    }
    let Ok((player, transform, _, _)) = view.player.single() else {
        return;
    };
    keys.reset_all();
    let now = time.elapsed_secs();
    if now - *last_log > 3.0 {
        info!(
            "EQUIPMENT SMOKE: stage {}, position {:?}, defense {}",
            smoke.stage,
            transform.translation,
            equipment.total_defense(&view.items, false)
        );
        *last_log = now;
    }
    let (window, camera) = inventory_smoke
        .context
        .expect("completed inventory smoke must provide the test window and camera");
    let transform = *transform;
    match smoke.stage {
        0 | 1 | 2 | 3 | 4 | 41 | 5 | 6 => equip_field_armor(
            smoke, menu, bag, equipment, nearby, &view, keys, orbit, commands, player, transform,
            window, camera,
        ),
        61 | 62 | 63 | 7 | 700 | 701 | 702 => {
            check_inventory_layout(smoke, bag, equipment, view, commands, window, camera)
        }
        71 | 8 | 81 | 9 | 10 | 11 | 12 | 13 => check_field_armor_changes(
            smoke, state, menu, bag, equipment, nearby, &view, keys, orbit, commands, player,
            transform, window, camera,
        ),
        100 | 101 | 102 | 103 | 104 | 106 | 161 | 107 | 108 | 109 | 110 | 111 | 112 => {
            equip_reinforced_armor(
                smoke, menu, bag, equipment, nearby, &view, keys, orbit, commands, player,
                transform, window, camera,
            )
        }
        120..=124 => check_strength_warning(
            smoke, &menu, &bag, &equipment, &view, keys, commands, player, window, camera,
        ),
        49..=59 => check_worn_armor_in_motion(
            smoke, state, menu, equipment, &view, keys, orbit, commands, player, window, camera,
            now,
        ),
        _ => {}
    }
}

fn equip_field_armor(
    mut smoke: ResMut<EquipmentSmoke>,
    menu: Res<PlayerMenu>,
    bag: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    nearby: Res<Nearby>,
    view: &View,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    player: Entity,
    transform: Transform,
    window: Entity,
    camera: Entity,
) {
    macro_rules! click {
        ($action:expr) => {
            click(&mut commands.ecs, $action, &view.actions, window, camera)
        };
    }
    macro_rules! photo {
        ($name:expr) => {
            smoke.screenshot = Some(super::capture(&mut commands, $name));
        };
    }
    match smoke.stage {
        0 => {
            if collect(
                ItemKind::FieldArmor,
                &bag,
                &nearby,
                view,
                &mut keys,
                &mut orbit,
                transform.translation,
            ) {
                smoke.stage = 1;
            }
        }
        1 => {
            if collect(
                ItemKind::FieldHelmet,
                &bag,
                &nearby,
                view,
                &mut keys,
                &mut orbit,
                transform.translation,
            ) {
                keys.press(KeyCode::KeyI);
                smoke.stage = 2;
            }
        }
        2 if menu.is_on(MenuTab::Inventory) => {
            let (_, action) = view
                .bag_rows(ItemKind::FieldArmor)
                .next()
                .expect("field armor bag row");
            click!(action);
            smoke.stage = 3;
        }
        3 => {
            assert_eq!(equipment.get(EquipmentSlot::Body), None);
            let (row, _) = view
                .bag_rows(ItemKind::FieldArmor)
                .next()
                .expect("field armor inventory row");
            commands.ecs.trigger(PointerClick {
                count: 2,
                ..pointer_click(row, window, camera)
            });
            smoke.stage = 4;
        }
        4 => {
            assert_eq!(
                equipment.get(EquipmentSlot::Body),
                Some(ItemKind::FieldArmor)
            );
            click(
                &mut commands.ecs,
                MenuTab::Equipment,
                &view.tabs,
                window,
                camera,
            );
            smoke.stage = 41;
        }
        41 if menu.is_on(MenuTab::Equipment) => {
            click!(InventoryAction::ToggleSlot(EquipmentSlot::Helmet));
            smoke.stage = 5;
        }
        5 => {
            click!(equip_candidate(
                &view.actions,
                EquipmentSlot::Helmet,
                ItemKind::FieldHelmet
            ));
            smoke.stage = 6;
        }
        6 if check_worn(view, &equipment, player) => {
            assert_eq!(equipment.total_defense(&view.items, false), 3);
            assert_eq!(bag.count(ItemKind::FieldArmor), 0);
            let (_, cells) = view
                .inventory_rows
                .iter()
                .find(|(action, _)| {
                    **action
                        == InventoryAction::Select(InventoryRow::Equipped(
                            ItemKind::FieldArmor,
                            EquipmentSlot::Body,
                        ))
                })
                .expect("the inventory table must have a row for worn armor");
            let values: Vec<_> = cells
                .iter()
                .filter_map(|cell| view.text.get(cell).ok())
                .map(|text| text.as_str())
                .collect();
            assert_eq!(
                values,
                ["Field armor", "1", "5 kg", "Equipped (Body armor)"]
            );
            photo!("field-equipment-inventory");
            smoke.stage = 61;
        }
        _ => {}
    }
}

fn check_inventory_layout(
    mut smoke: ResMut<EquipmentSmoke>,
    bag: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    mut view: View,
    mut commands: SmokeCommands,
    window: Entity,
    camera: Entity,
) {
    macro_rules! click {
        ($action:expr) => {
            click(&mut commands.ecs, $action, &view.actions, window, camera)
        };
    }
    macro_rules! photo {
        ($name:expr) => {
            smoke.screenshot = Some(super::capture(&mut commands, $name));
        };
    }
    match smoke.stage {
        61 if smoke.captured(&view) => {
            let (mut screen, _) = view
                .screen
                .single_mut()
                .expect("equipment layout checks require one inventory screen");
            smoke.screen_size = Some((screen.width, screen.height));
            screen.width = px(640);
            screen.height = px(704);
            smoke.stage = 62;
        }
        62 => {
            let (_, computed) = view
                .screen
                .single_mut()
                .expect("the narrow layout check requires one inventory screen");
            let size = computed.size() * computed.inverse_scale_factor();
            assert!(
                (size - Vec2::new(640.0, 704.0)).abs().max_element() <= 1.0,
                "the inventory must lay out at 640x704, got {size}"
            );

            photo!("field-equipment-inventory-narrow");
            smoke.stage = 63;
        }
        63 if smoke.captured(&view) => {
            let (width, height) = smoke
                .screen_size
                .take()
                .expect("the narrow layout check must preserve the original inventory dimensions");
            let (mut screen, _) = view
                .screen
                .single_mut()
                .expect("equipment layout checks require one inventory screen");
            screen.width = width;
            screen.height = height;
            click!(InventoryAction::ToggleSlot(EquipmentSlot::Body));
            smoke.stage = 7;
        }
        7 => {
            assert_eq!(equipment.get(EquipmentSlot::Body), None);
            assert_eq!(bag.count(ItemKind::FieldArmor), 1);
            click!(InventoryAction::ToggleSlot(EquipmentSlot::Body));
            smoke.stage = 700;
        }
        700 => {
            click!(equip_candidate(
                &view.actions,
                EquipmentSlot::Body,
                ItemKind::FieldArmor
            ));
            smoke.stage = 701;
        }
        701 if equipment.get(EquipmentSlot::Body) == Some(ItemKind::FieldArmor) => {
            assert_eq!(bag.count(ItemKind::FieldArmor), 0);
            click!(InventoryAction::ToggleSlot(EquipmentSlot::Body));
            smoke.stage = 702;
        }
        702 if equipment.get(EquipmentSlot::Body).is_none() => {
            assert_eq!(bag.count(ItemKind::FieldArmor), 1);
            click(
                &mut commands.ecs,
                MenuTab::Inventory,
                &view.tabs,
                window,
                camera,
            );
            smoke.stage = 71;
        }
        _ => {}
    }
}

fn check_field_armor_changes(
    mut smoke: ResMut<EquipmentSmoke>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    bag: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    nearby: Res<Nearby>,
    view: &View,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    player: Entity,
    transform: Transform,
    window: Entity,
    camera: Entity,
) {
    macro_rules! click {
        ($action:expr) => {
            click(&mut commands.ecs, $action, &view.actions, window, camera)
        };
    }
    match smoke.stage {
        71 if menu.is_on(MenuTab::Inventory) => {
            let (_, action) = view
                .bag_rows(ItemKind::FieldArmor)
                .next()
                .expect("unequipped field armor bag row");
            click!(action);
            smoke.stage = 8;
        }
        8 => {
            click!(InventoryAction::Drop);
            smoke.stage = 81;
        }
        81 => {
            click!(InventoryAction::ConfirmDrop);
            smoke.stage = 9;
        }
        9 => {
            assert_eq!(
                bag.count(ItemKind::FieldArmor),
                0,
                "unequipped armor was not dropped"
            );
            assert_eq!(equipment.total_defense(&view.items, false), 1);
            keys.press(KeyCode::KeyI);
            smoke.stage = 10;
        }
        10 if *state.get() == GameState::Playing && !menu.is_open() => {
            if collect(
                ItemKind::FieldArmor,
                &bag,
                &nearby,
                view,
                &mut keys,
                &mut orbit,
                transform.translation,
            ) {
                keys.press(KeyCode::KeyI);
                smoke.stage = 11;
            }
        }
        11 if menu.is_on(MenuTab::Inventory) => {
            click(
                &mut commands.ecs,
                MenuTab::Equipment,
                &view.tabs,
                window,
                camera,
            );
        }
        11 if menu.is_on(MenuTab::Equipment) => {
            click!(InventoryAction::ToggleSlot(EquipmentSlot::Body));
            smoke.stage = 12;
        }
        12 => {
            click!(equip_candidate(
                &view.actions,
                EquipmentSlot::Body,
                ItemKind::FieldArmor
            ));
            smoke.stage = 13;
        }
        13 if check_worn(view, &equipment, player) => {
            assert_eq!(equipment.total_defense(&view.items, false), 3);
            keys.press(KeyCode::Tab);
            smoke.stage = 49;
        }
        _ => {}
    }
}

fn equip_reinforced_armor(
    mut smoke: ResMut<EquipmentSmoke>,
    menu: Res<PlayerMenu>,
    bag: PlayerRead<Inventory>,
    equipment: PlayerRead<Equipment>,
    nearby: Res<Nearby>,
    view: &View,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    player: Entity,
    transform: Transform,
    window: Entity,
    camera: Entity,
) {
    macro_rules! click {
        ($action:expr) => {
            click(&mut commands.ecs, $action, &view.actions, window, camera)
        };
    }
    macro_rules! photo {
        ($name:expr) => {
            smoke.screenshot = Some(super::capture(&mut commands, $name));
        };
    }
    let double_click = |commands: &mut Commands, item| {
        let (row, _) = view
            .bag_rows(item)
            .next()
            .expect("reinforced gear has a backpack row");
        commands.trigger(PointerClick {
            count: 2,
            ..pointer_click(row, window, camera)
        });
    };
    match smoke.stage {
        100 => {
            if collect(
                ItemKind::ReinforcedArmor,
                &bag,
                &nearby,
                view,
                &mut keys,
                &mut orbit,
                transform.translation,
            ) {
                keys.press(KeyCode::KeyI);
                smoke.stage = 120;
            }
        }
        101 => {
            if collect(
                ItemKind::ReinforcedHelmet,
                &bag,
                &nearby,
                view,
                &mut keys,
                &mut orbit,
                transform.translation,
            ) {
                keys.press(KeyCode::KeyI);
                smoke.stage = 102;
            }
        }
        102 if menu.is_on(MenuTab::Inventory) => {
            double_click(&mut commands.ecs, ItemKind::ReinforcedArmor);
            smoke.stage = 103;
        }
        103 => {
            assert_eq!(bag.count(ItemKind::FieldArmor), 1);
            assert_eq!(equipment.total_defense(&view.items, false), 6);
            double_click(&mut commands.ecs, ItemKind::ReinforcedHelmet);
            smoke.stage = 104;
        }
        104 => {
            assert_eq!(bag.count(ItemKind::FieldHelmet), 1);
            assert_eq!(equipment.total_defense(&view.items, false), 8);
            click(
                &mut commands.ecs,
                MenuTab::Equipment,
                &view.tabs,
                window,
                camera,
            );
            smoke.stage = 106;
        }
        106 if menu.is_on(MenuTab::Equipment) && check_worn(view, &equipment, player) => {
            photo!("reinforced-equipment-inventory");
            smoke.stage = 161;
        }
        161 if smoke.captured(view) => {
            click!(InventoryAction::ToggleSlot(EquipmentSlot::Helmet));
            smoke.stage = 107;
        }
        107 => {
            assert_eq!(equipment.get(EquipmentSlot::Helmet), None);
            assert_eq!(bag.count(ItemKind::ReinforcedHelmet), 1);
            click!(InventoryAction::ToggleSlot(EquipmentSlot::Helmet));
            smoke.stage = 108;
        }
        108 => {
            click!(equip_candidate(
                &view.actions,
                EquipmentSlot::Helmet,
                ItemKind::ReinforcedHelmet
            ));
            smoke.stage = 109;
        }
        109 if check_worn(view, &equipment, player) => {
            assert_eq!(equipment.total_defense(&view.items, false), 8);
            click!(InventoryAction::ToggleSlot(EquipmentSlot::MainHand));
            smoke.stage = 110;
        }
        110 => {
            click!(equip_candidate(
                &view.actions,
                EquipmentSlot::MainHand,
                ItemKind::Trident
            ));
            smoke.stage = 111;
        }
        111 if check_worn(view, &equipment, player) => {
            assert_eq!(
                equipment.get(EquipmentSlot::MainHand),
                Some(ItemKind::Trident)
            );
            keys.press(KeyCode::Tab);
            smoke.stage = 112;
        }
        112 if !menu.is_open() => {
            keys.press(KeyCode::KeyX);
            smoke.stage = 49;
        }
        _ => {}
    }
}

fn check_strength_warning(
    mut smoke: ResMut<EquipmentSmoke>,
    menu: &PlayerMenu,
    bag: &Inventory,
    equipment: &Equipment,
    view: &View,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut commands: SmokeCommands,
    player: Entity,
    window: Entity,
    camera: Entity,
) {
    let armor = ItemKind::ReinforcedArmor;
    let minimum = view.items[armor]
        .gear()
        .expect("reinforced armor must have gear stats")
        .minimum_strength;
    let ranks = view
        .ranks
        .get(player)
        .expect("arena player must have attribute ranks");
    match smoke.stage {
        120 if menu.is_on(MenuTab::Inventory) => {
            assert_eq!(ranks.rank(AttributeId::Strength), minimum);
            commands
                .ecs
                .entity(player)
                .insert(ranks.clone().with_rank(AttributeId::Strength, minimum - 1));
            smoke.stage = 121;
        }
        121 => {
            assert_eq!(ranks.rank(AttributeId::Strength), minimum - 1);
            let (row, _) = view
                .bag_rows(armor)
                .next()
                .expect("reinforced armor bag row");
            commands.ecs.trigger(PointerClick {
                count: 2,
                ..pointer_click(row, window, camera)
            });
            smoke.stage = 122;
        }
        122 => {
            let (visibility, layout, children) = view
                .strength_warning
                .single()
                .expect("the Strength warning must still exist after earlier state changes");
            assert!(
                visibility.get(),
                "the Strength warning must be visible after the double-click"
            );
            assert!(
                layout.size().cmpgt(Vec2::ZERO).all(),
                "the visible warning needs a layout"
            );
            assert!(
                children
                    .iter()
                    .any(|entity| view.text.get(entity).is_ok_and(|text| {
                        text.as_str() == "You don't have enough Strength to use this item."
                    }))
            );
            assert_eq!(
                equipment.get(EquipmentSlot::Body),
                Some(ItemKind::FieldArmor)
            );
            assert_eq!(bag.count(armor), 1);
            smoke.screenshot = Some(super::capture(&mut commands, "strength-warning"));
            smoke.stage = 123;
        }
        123 if smoke.captured(view) => {
            let close = view
                .strength_warning_close
                .single()
                .expect("Strength warning Close button");
            commands.ecs.trigger(pointer_click(close, window, camera));
            smoke.stage = 124;
        }
        124 => {
            let (visibility, ..) = view
                .strength_warning
                .single()
                .expect("closing keeps the warning available");
            assert!(!visibility.get(), "Close must hide the Strength warning");
            commands
                .ecs
                .entity(player)
                .insert(ranks.clone().with_rank(AttributeId::Strength, minimum));
            keys.press(KeyCode::Tab);
            info!(
                "STRENGTH WARNING SMOKE PASS: rejected the equip and showed and dismissed the warning"
            );
            smoke.stage = 101;
        }
        _ => {}
    }
}

fn check_worn_armor_in_motion(
    mut smoke: ResMut<EquipmentSmoke>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    equipment: PlayerRead<Equipment>,
    view: &View,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    mut commands: SmokeCommands,
    player: Entity,
    window: Entity,
    camera: Entity,
    now: f32,
) {
    let (_, _, controller, stance) = view.player.get(player).expect("arena player");
    macro_rules! click {
        ($action:expr) => {
            click(&mut commands.ecs, $action, &view.actions, window, camera)
        };
    }
    macro_rules! photo {
        ($name:expr) => {
            smoke.screenshot = Some(super::capture(&mut commands, $name));
        };
    }
    match smoke.stage {
        49 if *state.get() == GameState::Playing && !menu.is_open() => {
            if smoke.heavy && *stance == WeaponStance::Drawn {
                // The holster press from the equip stage may have drawn
                // instead (the fist phase ends holstered); holster now.
                keys.press(KeyCode::KeyX);
                return;
            }
            if smoke.heavy {
                assert_eq!(*stance, WeaponStance::Holstered);
            }
            // Both equipment rows face a clear strip of floor to the north.
            orbit.yaw = 0.0;
            orbit.pitch = 0.18;
            orbit.distance = 3.7;
            smoke.timer = now;
            smoke.stage = 50;
        }
        50 if now - smoke.timer > 0.3 => {
            assert!(check_worn(view, &equipment, player));
            photo!(if smoke.heavy {
                "reinforced-gear-idle"
            } else {
                "field-gear-idle"
            });
            smoke.timer = now;
            smoke.stage = 51;
        }
        51 => {
            keys.press(KeyCode::KeyW);
            if now - smoke.timer > 0.5 {
                assert!(
                    controller.grounded
                        && controller.pace == Pace::Walk
                        && controller.velocity.xz().length() > 0.1,
                    "the walk capture requires grounded walking"
                );
                assert!(check_worn(view, &equipment, player));
                photo!(if smoke.heavy {
                    "reinforced-gear-walk"
                } else {
                    "field-gear-walk"
                });
                smoke.timer = now;
                smoke.stage = 52;
            }
        }
        52 => {
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
            if now - smoke.timer > 0.5 {
                assert!(
                    controller.grounded
                        && controller.pace == Pace::Sprint
                        && controller.velocity.xz().length() > 0.1,
                    "the sprint capture requires grounded sprinting"
                );
                assert!(check_worn(view, &equipment, player));
                photo!(if smoke.heavy {
                    "reinforced-gear-run"
                } else {
                    "field-gear-run"
                });
                smoke.stage = 53;
            }
        }
        53 if controller.grounded => {
            keys.press(KeyCode::Space);
            smoke.timer = now;
            smoke.stage = 54;
        }
        54 if now - smoke.timer > 0.3 => {
            assert!(
                !controller.grounded,
                "equipment jump check did not leave the ground"
            );
            assert!(check_worn(view, &equipment, player));
            photo!(if smoke.heavy {
                "reinforced-gear-jump"
            } else {
                "field-gear-jump"
            });
            smoke.stage = 55;
        }
        55 if controller.grounded => {
            assert!(check_worn(view, &equipment, player));
            orbit.yaw = 0.0;
            orbit.pitch = 0.22;
            orbit.distance = 5.5;
            if smoke.heavy {
                keys.press(KeyCode::KeyX);
                smoke.stage = 56;
            } else {
                smoke.heavy = true;
                smoke.stage = 100;
            }
        }
        56 => {
            assert_eq!(*stance, WeaponStance::Drawn);
            assert!(check_worn(view, &equipment, player));
            keys.press(KeyCode::Tab);
            smoke.stage = 57;
        }
        57 if menu.accepts(MenuTab::Equipment) => {
            click!(InventoryAction::ToggleSlot(EquipmentSlot::MainHand));
            smoke.stage = 58;
        }
        58 if check_worn(view, &equipment, player) => {
            assert_eq!(equipment.get(EquipmentSlot::MainHand), None);
            keys.press(KeyCode::Tab);
            smoke.stage = 59;
        }
        59 if !menu.is_open() => {
            info!(
                "EQUIPMENT SMOKE PASS: checked armor and holstered trident during idle, walk, sprint, and jump"
            );
            smoke.stage = 60;
        }
        _ => {}
    }
}
