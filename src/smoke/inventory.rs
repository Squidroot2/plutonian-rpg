//! Exercises pickup, quantities, and dropping through the live inventory UI.
use super::{
    SmokeCommands,
    input::{ScriptText, ScriptedTextInput},
};
use crate::{
    GameState,
    camera::{FollowCamera, Orbit},
    equipment::EquipmentSlot,
    interaction::{InteractionTarget, Nearby},
    inventory::{Inventory, ItemKind, Pickup},
    player::Player,
    player::PlayerRead,
    ui::inventory_ui::{InventoryAction, InventoryRow, InventoryUiState},
    ui::menu_ui::{MenuTab, PlayerMenu},
};
use bevy::{
    camera::{RenderTarget, visibility::VisibleEntities},
    input::{InputSystems, keyboard::Key},
    prelude::*,
    render::view::screenshot::Screenshot,
};
use std::{any::TypeId, time::Duration};

pub(crate) use crate::interaction::pointer_click;

pub(super) type PreviewViews<'w, 's> =
    Query<'w, 's, (&'static RenderTarget, &'static VisibleEntities), With<Camera3d>>;

pub struct InventorySmokePlugin;
#[derive(Resource)]
pub struct InventorySmoke {
    pub done: bool,
    pub context: Option<(Entity, Entity)>,
    phase: u8,
    collected: usize,
    opened_at: Duration,
    screenshot: Option<Entity>,
    position: Vec3,
    yaw: f32,
}
impl InventorySmoke {
    pub fn phase(&self) -> u8 {
        self.phase
    }
}

impl Plugin for InventorySmokePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(InventorySmoke {
            done: false,
            context: None,
            phase: 1,
            collected: 0,
            opened_at: Duration::ZERO,
            screenshot: None,
            position: Vec3::ZERO,
            yaw: 0.0,
        })
        .add_systems(
            PreUpdate,
            drive
                .after(InputSystems)
                .before(crate::ui::pause)
                .in_set(ScriptText),
        );
    }
}
pub(crate) fn click<T: Component + PartialEq>(
    commands: &mut Commands,
    action: T,
    actions: &Query<(Entity, &T)>,
    window: Entity,
    camera: Entity,
) {
    let entity = actions
        .iter()
        .find(|(_, kind)| **kind == action)
        .expect("missing smoke test UI action")
        .0;
    commands.trigger(pointer_click(entity, window, camera));
}

pub(super) fn bag_action(
    actions: &Query<(Entity, &InventoryAction)>,
    item: ItemKind,
) -> InventoryAction {
    actions
        .iter()
        .find_map(|(_, &action)| {
            matches!(action, InventoryAction::Select(InventoryRow::Bag(kind, _)) if kind == item)
                .then_some(action)
        })
        .expect("item has a backpack row")
}

pub(super) fn equip_candidate(
    actions: &Query<(Entity, &InventoryAction)>,
    slot: EquipmentSlot,
    item: ItemKind,
) -> InventoryAction {
    actions.iter().find_map(|(_, &action)| {
        matches!(action, InventoryAction::EquipFromSlot(candidate, kind, _) if candidate == slot && kind == item)
            .then_some(action)
    }).expect("picker has a candidate for this item and slot")
}

pub(crate) fn walk(
    keys: &mut ButtonInput<KeyCode>,
    orbit: &mut Orbit,
    position: Vec3,
    destination: Vec3,
) {
    let delta = (destination - position).with_y(0.0);
    orbit.yaw = (-delta.x).atan2(-delta.z);
    keys.press(KeyCode::KeyW);
    keys.press(KeyCode::ShiftLeft);
}
pub(super) fn drive(
    mut smoke: ResMut<InventorySmoke>,
    (state, menu): (Res<State<GameState>>, Res<PlayerMenu>),
    fixed: Res<Time<Fixed>>,
    captures: Query<(), With<Screenshot>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    orbit: ResMut<Orbit>,
    inventory: PlayerRead<Inventory>,
    ui: Res<InventoryUiState>,
    nearby: Res<Nearby>,
    player: Query<(&Transform, &Player)>,
    pickups: Query<(&Pickup, &Transform)>,
    actions: Query<(Entity, &InventoryAction)>,
    windows: Query<Entity, With<Window>>,
    (cameras, views): (Query<Entity, With<FollowCamera>>, PreviewViews),
    keyboard: MessageWriter<ScriptedTextInput>,
    commands: SmokeCommands,
) {
    if smoke.done || matches!(state.get(), GameState::Title | GameState::Loading) {
        return;
    }
    keys.reset_all();
    let Ok((transform, controller)) = player.single() else {
        return;
    };
    let window = windows
        .single()
        .expect("the inventory smoke test requires exactly one game window");
    let camera = cameras
        .single()
        .expect("the inventory smoke test requires exactly one follow camera");
    smoke.context = Some((window, camera));
    match smoke.phase {
        1 | 10 | 11 => collect_materials(
            smoke, keys, orbit, inventory, nearby, pickups, transform, controller,
        ),
        2 | 3 | 4 | 43 | 44 | 41 | 45 | 42 => drop_battery(
            smoke, state, menu, fixed, keys, orbit, inventory, ui, actions, commands, transform,
            controller, window, camera,
        ),
        46..=49 => preview_battery(
            smoke, menu, fixed, captures, keys, ui, views, camera, commands,
        ),
        5..=9 => recollect_battery(
            smoke, state, menu, captures, keys, orbit, inventory, ui, nearby, pickups, actions,
            keyboard, commands, transform, window, camera,
        ),
        _ => {}
    }
}

fn collect_materials(
    mut smoke: ResMut<InventorySmoke>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    inventory: PlayerRead<Inventory>,
    nearby: Res<Nearby>,
    pickups: Query<(&Pickup, &Transform)>,
    transform: &Transform,
    controller: &Player,
) {
    match smoke.phase {
        1 => {
            let order = [
                ItemKind::MethanePouch,
                ItemKind::Scrap,
                ItemKind::Battery,
                ItemKind::Battery,
            ];
            let item = order[smoke.collected];
            let required = if smoke.collected == 3 { 2 } else { 1 };
            if inventory.count(item) >= required {
                smoke.collected += 1;
                if smoke.collected == order.len() {
                    smoke.phase = 10;
                }
                return;
            }
            if let Some((_, InteractionTarget::Pickup(pickup))) = nearby.0 {
                if pickup.item == item {
                    keys.press(KeyCode::KeyE);
                    return;
                }
            }
            let destination = pickups
                .iter()
                .filter(|(p, _)| p.item == item)
                .min_by(|(_, a), (_, b)| {
                    a.translation
                        .distance_squared(transform.translation)
                        .total_cmp(&b.translation.distance_squared(transform.translation))
                })
                .expect("material missing from world")
                .1
                .translation;
            walk(&mut keys, &mut orbit, transform.translation, destination);
        }
        10 if controller.grounded => {
            smoke.position = transform.translation;
            keys.press(KeyCode::Space);
            smoke.phase = 11;
        }
        11 if !controller.grounded && transform.translation.y > smoke.position.y + 0.12 => {
            keys.press(KeyCode::KeyI);
            smoke.phase = 2;
        }
        _ => {}
    }
}

fn drop_battery(
    mut smoke: ResMut<InventorySmoke>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    fixed: Res<Time<Fixed>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    orbit: ResMut<Orbit>,
    inventory: PlayerRead<Inventory>,
    ui: Res<InventoryUiState>,
    actions: Query<(Entity, &InventoryAction)>,
    mut commands: SmokeCommands,
    transform: &Transform,
    controller: &Player,
    window: Entity,
    camera: Entity,
) {
    match smoke.phase {
        2 if menu.is_on(MenuTab::Inventory) => {
            smoke.position = transform.translation;
            smoke.yaw = orbit.yaw;
            smoke.opened_at = fixed.elapsed();
            smoke.phase = 3;
        }
        3 => {
            assert_eq!(*state.get(), GameState::Playing);
            assert!(menu.is_on(MenuTab::Inventory));
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::Space);
            assert!(
                smoke.position.xz().distance(transform.translation.xz()) < 0.01,
                "inventory leaked walking input"
            );
            assert_eq!(smoke.yaw, orbit.yaw);
            if controller.grounded && fixed.elapsed() - smoke.opened_at >= fixed.timestep() * 3 {
                assert!(
                    transform.translation.y < smoke.position.y - 0.02,
                    "gravity must land the player while inventory is open"
                );
                click(
                    &mut commands.ecs,
                    bag_action(&actions, ItemKind::Battery),
                    &actions,
                    window,
                    camera,
                );
                smoke.phase = 4;
            }
        }
        4 => {
            assert!(!ui.drop_is_open(), "the quantity prompt must start hidden");
            assert_eq!(ui.selected_item(), Some(ItemKind::Battery));
            keys.press(KeyCode::KeyS);
            smoke.phase = 43;
        }
        43 => {
            assert_eq!(ui.selected_item(), Some(ItemKind::Scrap));
            keys.press(KeyCode::KeyW);
            smoke.phase = 44;
        }
        44 => {
            assert_eq!(ui.selected_item(), Some(ItemKind::Battery));
            keys.press(KeyCode::KeyE);
            smoke.opened_at = fixed.elapsed();
            smoke.phase = 46;
        }
        41 => {
            assert!(ui.drop_is_open(), "Q must open the quantity prompt");
            assert_eq!(inventory.count(ItemKind::Battery), 2);
            keys.press(KeyCode::KeyS);
            smoke.phase = 45;
        }
        45 => {
            assert_eq!(ui.selected_item(), Some(ItemKind::Battery));
            assert!(ui.drop_is_open());
            keys.press(KeyCode::Escape);
            smoke.phase = 42;
        }
        42 => {
            assert!(menu.is_on(MenuTab::Inventory));
            assert!(!ui.drop_is_open());
            click(
                &mut commands.ecs,
                InventoryAction::Drop,
                &actions,
                window,
                camera,
            );
            smoke.phase = 5;
        }
        _ => {}
    }
}

fn preview_battery(
    mut smoke: ResMut<InventorySmoke>,
    menu: Res<PlayerMenu>,
    fixed: Res<Time<Fixed>>,
    captures: Query<(), With<Screenshot>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    ui: Res<InventoryUiState>,
    views: PreviewViews,
    world_camera: Entity,
    mut commands: SmokeCommands,
) {
    match smoke.phase {
        46 => {
            assert!(ui.popup_is_open(), "Menu Action must open the item popup");
            keys.press(KeyCode::KeyS);
            keys.press(KeyCode::KeyQ);
            smoke.phase = 47;
        }
        47 => {
            assert_eq!(ui.selected_item(), Some(ItemKind::Battery));
            assert!(ui.popup_is_open() && !ui.drop_is_open());
            // Give the offscreen view's render pipelines time to specialize
            // after its camera and the pickup scene are spawned.
            if fixed.elapsed() - smoke.opened_at >= Duration::from_secs(1) {
                assert_preview_visible(&views, world_camera);
                smoke.screenshot = Some(super::capture(&mut commands, "inventory-item-popup"));
                smoke.phase = 48;
            }
        }
        48 if smoke
            .screenshot
            .is_some_and(|entity| captures.get(entity).is_err()) =>
        {
            keys.press(KeyCode::Escape);
            smoke.phase = 49;
        }
        49 => {
            assert!(menu.is_on(MenuTab::Inventory));
            assert!(!ui.popup_is_open());
            assert!(
                views.iter().all(|(target, _)| target.as_image().is_none()),
                "closing the popup must remove its camera"
            );
            keys.press(KeyCode::KeyQ);
            smoke.phase = 41;
        }
        _ => (),
    }
}

pub(super) fn assert_preview_visible(views: &PreviewViews, world_camera: Entity) {
    let mut previews = views
        .iter()
        .filter(|(target, _)| target.as_image().is_some());
    let (_, preview) = previews.next().expect("popup needs a preview camera");
    assert!(
        previews.next().is_none(),
        "the popup uses only one preview camera"
    );
    let meshes = preview.get(TypeId::of::<Mesh3d>());
    assert!(!meshes.is_empty(), "the preview camera must see the pickup");
    let (_, world) = views
        .get(world_camera)
        .expect("the world camera is available");
    assert!(
        meshes
            .iter()
            .all(|mesh| !world.get(TypeId::of::<Mesh3d>()).contains(mesh)),
        "the preview meshes must stay out of the world camera"
    );
}

fn recollect_battery(
    mut smoke: ResMut<InventorySmoke>,
    state: Res<State<GameState>>,
    menu: Res<PlayerMenu>,
    captures: Query<(), With<Screenshot>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    inventory: PlayerRead<Inventory>,
    ui: Res<InventoryUiState>,
    nearby: Res<Nearby>,
    pickups: Query<(&Pickup, &Transform)>,
    actions: Query<(Entity, &InventoryAction)>,
    mut keyboard: MessageWriter<ScriptedTextInput>,
    mut commands: SmokeCommands,
    transform: &Transform,
    window: Entity,
    camera: Entity,
) {
    match smoke.phase {
        5 => {
            assert!(ui.drop_is_open(), "the footer button must open the prompt");
            keyboard.write(ScriptedTextInput::press(
                window,
                KeyCode::Digit2,
                Key::Character("2".into()),
                Some("2"),
            ));
            smoke.phase = 6;
        }
        6 => {
            assert_eq!(ui.quantity, "2", "quantity field did not accept typing");
            click(
                &mut commands.ecs,
                InventoryAction::Minus,
                &actions,
                window,
                camera,
            );
            smoke.phase = 7;
        }
        7 => {
            assert_eq!(ui.amount(&inventory), Some(1));
            smoke.screenshot = Some(super::capture(&mut commands, "inventory"));
            click(
                &mut commands.ecs,
                InventoryAction::ConfirmDrop,
                &actions,
                window,
                camera,
            );
            smoke.phase = 8;
        }
        8 => {
            if smoke
                .screenshot
                .is_some_and(|entity| captures.get(entity).is_err())
            {
                assert_eq!(
                    inventory.count(ItemKind::Battery),
                    1,
                    "drop did not remove exactly one battery"
                );
                keys.press(KeyCode::KeyI);
                smoke.phase = 9;
            }
        }
        9 if *state.get() == GameState::Playing && !menu.is_open() => {
            if inventory.count(ItemKind::Battery) == 2 {
                info!(
                    "INVENTORY SMOKE PASS: collected all materials, navigated with W/S, typed quantity, dropped one battery through UI, recollected it, verified live physics and captured input"
                );
                smoke.done = true;
                return;
            }
            if let Some((_, InteractionTarget::Pickup(pickup))) = nearby.0 {
                if pickup.item == ItemKind::Battery {
                    keys.press(KeyCode::KeyE);
                    return;
                }
            }
            let destination = pickups
                .iter()
                .filter(|(p, _)| p.item == ItemKind::Battery)
                .min_by(|(_, a), (_, b)| {
                    a.translation
                        .distance_squared(transform.translation)
                        .total_cmp(&b.translation.distance_squared(transform.translation))
                })
                .expect("dropped stack missing")
                .1
                .translation;
            walk(&mut keys, &mut orbit, transform.translation, destination);
        }
        _ => {}
    }
}
