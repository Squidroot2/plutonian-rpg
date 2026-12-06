//! Headless app harnesses for checking gameplay logic without a window or renderer.
//! It also verifies that shipped GLB collision scenes create Avian colliders
//! and that bed-save rollback restores the shipped world's gameplay state.

mod crossing;
mod outpost;
mod relay;

use std::time::Duration;

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::{Dead, Health, Hit},
    content::{BackgroundId, Items, Locations, PlacedPickup, Placements, Powers, test_backgrounds},
    dungeon::{Area, DungeonProgress, DungeonTarget, UseDungeonTarget},
    equipment::Equipment,
    experience::{Experience, ExperienceNotice, LevelGained},
    guard::{GuardPost, OutpostSecurity},
    interaction::CorpseLoot,
    inventory::{Inventory, ItemKind, Pickup},
    level::Level,
    player::{CharacterProgress, NewBackground, NewPlayerName, Player, PlayerWorldExt},
    powers::KnownPowers,
    quest::{CONTAIN_THE_HUSHCAPS, OLD_RELAY, QuestAction, QuestJournal, QuestStatus},
    save::{Bed, EncounterId, RunSave, SaveAtBed},
    storage::{ChestId, ChestStorage, WeaponRackStorage},
    trading::Scrip,
    world::WorldLayout,
};
use avian3d::prelude::*;
use bevy::{
    asset::{AssetApp, AssetPlugin, io::AssetSourceBuilder},
    gltf::GltfPlugin,
    image::ImagePlugin,
    mesh::MeshPlugin,
    prelude::*,
    time::TimeUpdateStrategy,
    transform::TransformPlugin,
    world_serialization::WorldSerializationPlugin,
};

const STEP: Duration = Duration::from_millis(20);

pub(crate) fn app() -> App {
    let mut app = App::new();
    app.register_asset_source("data", AssetSourceBuilder::platform_default("data", None));
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        ImagePlugin::default(),
        MeshPlugin,
        WorldSerializationPlugin,
        GltfPlugin::default(),
        bevy::input::InputPlugin,
        bevy::animation::AnimationPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
    app
}

fn game() -> App {
    let mut app = app();
    app.init_asset::<Font>()
        .init_asset::<StandardMaterial>()
        .init_asset::<bevy::shader::Shader>()
        .init_asset::<AudioSource>()
        .init_asset_loader::<bevy::audio::AudioLoader>()
        .add_plugins(bevy::state::app::StatesPlugin)
        .insert_state(crate::GameState::Boot);
    // Audio playback needs an AudioOutput, which a headless app does not create.
    crate::add_game_plugins(
        &mut app,
        crate::save::SavePlugin {
            smoke: true,
            directory: None,
        },
        None,
        crate::CombatAudio::Disabled,
        false,
    );
    app.finish();
    app.cleanup();
    app
}

#[test]
fn defeat_without_a_checkpoint_starts_the_run_fresh() {
    let mut app = playing_game();
    let world = app.world_mut();
    let player = world.player_entity();
    let initial_scrap = world.actor_data::<Inventory>().count(ItemKind::Scrap);
    assert!(world.actor_data_mut::<Inventory>().add(ItemKind::Scrap, 1));
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::TalkedToNemi);
    world.write_message(Hit {
        source: player,
        target: player,
        damage: u16::MAX,
        contact: None,
    });
    step_until(&mut app, 50, |world| {
        *world.resource::<State<GameState>>().get() == GameState::GameOver
    });
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
            && world.actor_data::<Player>().grounded
    });
    let world = app.world();
    assert_ne!(world.player_entity(), player);
    assert!(world.resource::<RunSave>().checkpoint().is_none());
    assert!(
        world
            .resource::<QuestJournal>()
            .expects(QuestAction::TalkedToNemi)
    );
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::Scrap),
        initial_scrap
    );
    assert!(world.actor_data::<Health>().is_full());
}

pub(crate) fn playing_game() -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Title
    });
    load_session(&mut app);
    app
}

fn load_session(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<crate::GameState>>()
        .set(crate::GameState::Loading);
    step_until(app, 20_000, |world| {
        let state = *world.resource::<State<crate::GameState>>().get();
        assert_ne!(
            state,
            crate::GameState::Failed,
            "loading failed: {:?}",
            world.resource::<crate::loading::LoadStatus>().error
        );
        state == crate::GameState::Playing
    });
}

#[test]
fn chosen_background_spawns_its_cataloged_starting_state() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Title
    });
    {
        let world = app.world_mut();
        world.resource_mut::<NewPlayerName>().0 = "Smoke".into();
        world.resource_mut::<NewBackground>().0 = Some(BackgroundId::Guard);
        world
            .resource_mut::<NextState<crate::GameState>>()
            .set(crate::GameState::Loading);
    }
    step_until(&mut app, 20_000, |world| {
        let state = *world.resource::<State<crate::GameState>>().get();
        assert_ne!(
            state,
            crate::GameState::Failed,
            "loading failed: {:?}",
            world.resource::<crate::loading::LoadStatus>().error
        );
        state == crate::GameState::Playing
    });
    let world = app.world();
    let catalog = test_backgrounds();
    let items = world.resource::<Items>().clone();
    let powers = world.resource::<Powers>().clone();
    let starting = catalog.starting_state(BackgroundId::Guard, &items, &powers);
    assert_eq!(world.actor_data::<BackgroundId>(), &BackgroundId::Guard);
    assert_eq!(world.actor_data::<AttributeRanks>(), &starting.ranks);
    assert_eq!(world.actor_data::<Equipment>(), &starting.equipment);
    assert_eq!(world.actor_data::<KnownPowers>(), &starting.powers);
    assert_eq!(world.actor_data::<Scrip>(), &starting.scrip);
    let inventory = world.actor_data::<Inventory>();
    for id in items.ids() {
        assert_eq!(
            inventory.count(id),
            starting.inventory.count(id),
            "{id} must spawn with its cataloged count"
        );
        assert_eq!(
            inventory.loaded_count(id),
            starting.inventory.loaded_count(id),
            "{id} must spawn with its cataloged loaded count"
        );
    }
}

#[test]
fn drawn_ranged_weapons_preserve_grips_through_directional_walks() {
    use crate::{
        controls::Keybinds,
        equipment::{Equipment, EquipmentSlot},
        ranged::Aiming,
        weapon::WeaponStance,
    };

    let mut app = playing_game();
    app.insert_resource(Keybinds::default());
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);
    let player = app.world().player_entity();
    let bones = player_bones(app.world_mut(), ["leg-1", "arm-1", "arm1"]);
    let rotations = |app: &App| {
        bones.map(|bone| {
            app.world()
                .get::<Transform>(bone)
                .expect("bone has a local transform")
                .rotation
        })
    };
    let [_, free_main, free_off] = rotations(&app);
    for (main, off, key, aiming) in [
        (Some(ItemKind::MethaneMusket), None, KeyCode::KeyW, false),
        (Some(ItemKind::MethaneMusket), None, KeyCode::KeyA, true),
        (Some(ItemKind::ScatterPistol), None, KeyCode::KeyW, false),
        (Some(ItemKind::ScatterPistol), None, KeyCode::KeyA, true),
        (None, Some(ItemKind::ScatterPistol), KeyCode::KeyS, false),
        (
            Some(ItemKind::ScatterPistol),
            Some(ItemKind::ScatterPistol),
            KeyCode::KeyD,
            false,
        ),
    ] {
        let mut equipment = Equipment::default();
        equipment.slots.extend(
            [
                (EquipmentSlot::MainHand, main),
                (EquipmentSlot::OffHand, off),
            ]
            .into_iter()
            .filter_map(|(slot, item)| item.map(|item| (slot, item))),
        );
        app.world_mut()
            .set_player_data((equipment, WeaponStance::Drawn));
        if aiming {
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Right);
        }
        for _ in 0..8 {
            app.update();
        }
        assert_eq!(app.world().get::<Aiming>(player).is_some(), aiming);
        let [idle_leg, ready_main, ready_off] = rotations(&app);
        let main_held = main.is_some();
        let off_held = off.is_some() || main == Some(ItemKind::MethaneMusket) || aiming;
        for (rest, ready, held) in [
            (free_main, ready_main, main_held),
            (free_off, ready_off, off_held),
        ] {
            if held {
                assert!(
                    rest.angle_between(ready) > 0.2,
                    "loaded weapon pose should reach the grip"
                );
            }
        }
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        let mut leg_travel = 0.0_f32;
        for _ in 0..32 {
            app.update();
            assert_eq!(
                app.world().actor_data::<Player>().pace,
                crate::player::Pace::Walk
            );
            let [step, main_pose, off_pose] = rotations(&app);
            leg_travel = leg_travel.max(idle_leg.angle_between(step));
            for (ready, moving, held) in [
                (ready_main, main_pose, main_held),
                (ready_off, off_pose, off_held),
            ] {
                if held {
                    assert!(
                        ready.angle_between(moving) < 0.15,
                        "walking must preserve the weapon grip"
                    );
                }
            }
        }
        assert!(
            leg_travel > 0.15,
            "{main:?}/{off:?} moving with {key:?}: expected a visible stride, got {leg_travel} rad"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(key);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Right);
    }
}

fn player_bones<const N: usize>(world: &mut World, names: [&str; N]) -> [Entity; N] {
    let player = world.player_entity();
    let mut children = world.query::<&Children>();
    names.map(|name| {
        children
            .query(world)
            .iter_descendants(player)
            .find(|&entity| {
                world
                    .get::<Name>(entity)
                    .is_some_and(|node| node.as_str() == name)
            })
            .unwrap_or_else(|| panic!("character rig is missing {name}"))
    })
}

#[test]
fn spear_thrust_then_holster_releases_both_arms() {
    assert_holstered_arms_after_attack(ItemKind::FieldSpear);
}

#[test]
fn musket_shot_then_holster_releases_both_arms() {
    assert_holstered_arms_after_attack(ItemKind::MethaneMusket);
}

fn assert_holstered_arms_after_attack(item: ItemKind) {
    use crate::{
        controls::Keybinds,
        equipment::{Equipment, EquipmentSlot},
        ranged::{RangedCycle, RangedPhase},
        weapon::{Hand, WeaponAttack, WeaponStance},
    };
    use bevy::input::{ButtonState, mouse::MouseButtonInput};

    let mut app = playing_game();
    app.insert_resource(Keybinds::default());
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);
    let mut equipment = Equipment::default();
    equipment.slots.insert(EquipmentSlot::MainHand, item);
    let musket = item == ItemKind::MethaneMusket;
    equipment.set_loaded(EquipmentSlot::MainHand, musket);
    app.world_mut()
        .set_player_data((equipment, WeaponStance::Holstered));
    app.update();

    let bones = player_bones(app.world_mut(), ["arm-1", "forearm-1", "arm1", "forearm1"]);
    let arms = |app: &App| {
        bones.map(|bone| {
            *app.world()
                .get::<Transform>(bone)
                .expect("arm bone has a local transform")
        })
    };
    let holstered = arms(&app);

    toggle_holster(&mut app);
    assert_eq!(
        *app.world().actor_data::<WeaponStance>(),
        WeaponStance::Drawn
    );
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    let attacking = |world: &World| {
        if musket {
            matches!(
                world.actor_data::<RangedCycle>().phase(Hand::Main),
                RangedPhase::Firing { .. }
            )
        } else {
            world.actor_data::<WeaponAttack>().active()
        }
    };
    assert!(attacking(app.world()), "{item:?} must attack");
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Released,
        window: Entity::PLACEHOLDER,
    });
    step_until(&mut app, 60, |world| !attacking(world));
    toggle_holster(&mut app);
    assert_eq!(
        *app.world().actor_data::<WeaponStance>(),
        WeaponStance::Holstered
    );

    // Idle breathes slightly, so use a small angular tolerance around the
    // holstered sample and compare the shoulder offsets and scale as well.
    let assert_holstered = |actual: Transform, expected: Transform| {
        assert!(
            actual.rotation.angle_between(expected.rotation) < 0.15
                && actual.translation.abs_diff_eq(expected.translation, 0.005)
                && actual.scale.abs_diff_eq(expected.scale, 0.005),
            "{item:?} left an arm in the draw pose: {actual:?}, expected {expected:?}"
        );
    };
    for _ in 0..20 {
        app.update();
        for (actual, expected) in arms(&app).into_iter().zip(holstered) {
            assert_holstered(actual, expected);
        }
    }
    let [main, _, off, _] = arms(&app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    let mut arm_travel = [0.0_f32; 2];
    for _ in 0..32 {
        app.update();
        let [main_arm, main_forearm, off_arm, off_forearm] = arms(&app);
        assert_holstered(main_forearm, holstered[1]);
        assert_holstered(off_forearm, holstered[3]);
        arm_travel[0] = arm_travel[0].max(main_arm.rotation.angle_between(main.rotation));
        arm_travel[1] = arm_travel[1].max(off_arm.rotation.angle_between(off.rotation));
    }
    assert!(
        arm_travel.into_iter().all(|angle| angle > 0.15),
        "both arms must swing while walking after holstering {item:?}: {arm_travel:?}"
    );
}

fn toggle_holster(app: &mut App) {
    tap_key(app, KeyCode::KeyX, "x");
}

/// Tap a key through the keyboard events the headless app reads each frame.
fn tap_key(app: &mut App, key_code: KeyCode, character: &str) {
    use bevy::input::ButtonState;

    for state in [ButtonState::Pressed, ButtonState::Released] {
        queue_key(app, key_code, character, state);
        app.update();
    }
}

fn queue_key(app: &mut App, key_code: KeyCode, character: &str, state: bevy::input::ButtonState) {
    use bevy::input::keyboard::{Key, KeyboardInput};

    app.world_mut().write_message(KeyboardInput {
        key_code,
        logical_key: Key::Character(character.into()),
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

#[test]
fn authored_weapon_sockets_follow_equipment_and_stance_in_both_hands() {
    use crate::{
        attributes::{AttributeId, AttributeRanks},
        controls::Keybinds,
        equipment::{EquipRequest, EquipmentSlot},
        ui::menu_ui::{MenuTab, PlayerMenu},
        weapon::WeaponStance,
    };
    let mut app = playing_game();
    app.insert_resource(Keybinds::default());
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);
    for (item, offhand, holsters) in [
        (ItemKind::FieldSpear, false, ["polearm_holster", ""]),
        (
            ItemKind::Shortsword,
            true,
            ["right_hip_holster", "left_hip_holster"],
        ),
        (
            ItemKind::ScatterPistol,
            true,
            ["pistol_holster_right", "pistol_holster_left"],
        ),
    ] {
        app.world_mut().set_player_data((
            Equipment::<ItemKind>::default(),
            WeaponStance::Holstered,
            AttributeRanks::default()
                .with_rank(AttributeId::Strength, 100)
                .with_rank(AttributeId::Marksmanship, 100),
        ));
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(item, if offhand { 2 } else { 1 })
        );
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Equipment);
        app.world_mut()
            .trigger(EquipRequest::InSlot(EquipmentSlot::MainHand, item));
        if offhand {
            app.world_mut()
                .trigger(EquipRequest::InSlot(EquipmentSlot::OffHand, item));
        }
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .shortcuts(true, false, false, false);
        app.update();
        step_until(&mut app, 1000, |world| {
            worn_socket_names(world, item).len() == if offhand { 2 } else { 1 }
        });
        for (stance, expected) in [
            (WeaponStance::Holstered, holsters),
            (
                WeaponStance::Drawn,
                if offhand {
                    ["sword_grip_right", "sword_grip_left"]
                } else {
                    ["spear_grip", ""]
                },
            ),
            (WeaponStance::Holstered, holsters),
        ] {
            if *app.world().actor_data::<WeaponStance>() != stance {
                toggle_holster(&mut app);
            }
            step_until(&mut app, 1000, |world| {
                let names = worn_socket_names(world, item);
                let expected: Vec<_> = expected
                    .into_iter()
                    .filter(|name| !name.is_empty())
                    .collect();
                names.len() == expected.len()
                    && expected.iter().all(|name| {
                        names
                            .iter()
                            .any(|(_, actual, ready)| actual == name && *ready)
                    })
            });
        }
    }
}

fn worn_socket_names(world: &mut World, item: ItemKind) -> Vec<(Entity, String, bool)> {
    let player = world.player_entity();
    let mut children = world.query::<&Children>();
    let children = children.query(world);
    children
        .iter_descendants(player)
        .filter_map(|entity| {
            let piece = world.get::<crate::equipment::WornEquipment>(entity)?;
            if piece.item != item {
                return None;
            }
            let parent = world.get::<ChildOf>(entity)?.parent();
            let name = world.get::<Name>(parent)?.as_str().to_owned();
            Some((
                entity,
                name,
                world.get::<crate::loading::PendingScene>(entity).is_none(),
            ))
        })
        .collect()
}

#[test]
fn holstered_scatter_pistol_follows_spine_and_clears_running_arm() {
    assert_holstered_follows_spine_and_clears_running_arm(
        ItemKind::ScatterPistol,
        crate::equipment::PISTOL_HOLSTER_RIGHT_BONE,
    );
}

#[test]
fn holstered_shortsword_follows_spine_and_clears_running_arm() {
    assert_holstered_follows_spine_and_clears_running_arm(
        ItemKind::Shortsword,
        crate::equipment::RIGHT_HIP_HOLSTER_BONE,
    );
}

fn assert_holstered_follows_spine_and_clears_running_arm(item: ItemKind, holster_bone: &str) {
    use crate::{
        controls::Keybinds,
        equipment::{EquipmentSlot, HOLSTER_ROOT_BONE, RIGHT_SWORD_GRIP, SPINE_BONE},
        weapon::WeaponStance,
    };

    let mut app = playing_game();
    app.insert_resource(Keybinds::default());
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);
    let mut equipment = Equipment::default();
    equipment.slots.insert(EquipmentSlot::MainHand, item);
    app.world_mut()
        .set_player_data((equipment, WeaponStance::Holstered));
    step_until(&mut app, 1000, |world| {
        worn_socket_names(world, item)
            .iter()
            .any(|(_, socket, ready)| socket == holster_bone && *ready)
    });

    let worn = worn_socket_names(app.world_mut(), item)
        .into_iter()
        .find_map(|(entity, socket, _)| (socket == holster_bone).then_some(entity))
        .expect("holstered weapon entity must exist");
    let [root, spine, holster, wrist] = player_bones(
        app.world_mut(),
        [
            HOLSTER_ROOT_BONE,
            SPINE_BONE,
            holster_bone,
            RIGHT_SWORD_GRIP,
        ],
    );
    assert_eq!(
        app.world().get::<ChildOf>(holster).map(ChildOf::parent),
        Some(spine),
        "{holster_bone} must follow spine"
    );

    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::ShiftLeft);
    }
    let mut spine_ys = (f32::INFINITY, f32::NEG_INFINITY);
    let mut worn_ys = (f32::INFINITY, f32::NEG_INFINITY);
    let mut min_wrist_sep = f32::INFINITY;
    let mut min_ground_y = f32::INFINITY;
    for _ in 0..45 {
        app.update();
        assert_eq!(
            app.world().actor_data::<Player>().pace,
            crate::player::Pace::Sprint
        );
        let world_pos = |entity| {
            app.world()
                .get::<GlobalTransform>(entity)
                .expect("entity has global transform")
                .translation()
        };
        let root_y = world_pos(root).y;
        let spine_y = world_pos(spine).y - root_y;
        let worn_pos = world_pos(worn);
        let worn_y = worn_pos.y - root_y;
        spine_ys = (spine_ys.0.min(spine_y), spine_ys.1.max(spine_y));
        worn_ys = (worn_ys.0.min(worn_y), worn_ys.1.max(worn_y));
        min_ground_y = min_ground_y.min(worn_y);
        min_wrist_sep = min_wrist_sep.min(worn_pos.distance(world_pos(wrist)));
    }
    let spine_bob = spine_ys.1 - spine_ys.0;
    let worn_bob = worn_ys.1 - worn_ys.0;
    assert!(
        spine_bob > 0.05,
        "spine should bob during sprint: {spine_ys:?}"
    );
    assert!(
        (worn_bob - spine_bob).abs() < 0.02,
        "{item:?} holstered bob {worn_bob:.4} must match spine bob {spine_bob:.4}"
    );
    assert!(
        min_ground_y > 0.5,
        "{item:?} holstered y={min_ground_y:.3} must clear ground while running"
    );
    assert!(
        min_wrist_sep > 0.2,
        "{item:?} running wrist came within {min_wrist_sep:.3} m of holstered socket"
    );
}

fn encounter(world: &mut World, wanted: EncounterId) -> Entity {
    world
        .query::<(Entity, &EncounterId)>()
        .iter(world)
        .find_map(|(entity, id)| (*id == wanted).then_some(entity))
        .expect("shipped encounter must be spawned")
}

#[test]
fn sleeping_six_days_replaces_killed_and_wounded_encounters_in_only_the_due_area() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut()
        .resource_mut::<crate::player::NewPlayerName>()
        .0 = "Test Player".into();
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    let worm_id = EncounterId::Added(crate::content::ContentId::new("near_trail_worm"));
    let wounded_id = EncounterId::Added(crate::content::ContentId::new("far_trail_worm"));
    let relay_id = EncounterId::Added(crate::content::ContentId::new("relay_roach"));
    let world = app.world_mut();
    let worm = encounter(world, worm_id);
    let wounded = encounter(world, wounded_id);
    let relay = encounter(world, relay_id);
    world
        .get_mut::<Health>(wounded)
        .expect("worm health")
        .set_current(1.0);
    world
        .get_mut::<Transform>(wounded)
        .expect("worm pose")
        .translation
        .x += 3.0;
    world
        .get_mut::<Health>(relay)
        .expect("roach health")
        .set_current(1.0);
    let player = world.player_entity();
    world.write_message(Hit {
        source: player,
        target: worm,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    assert!(app.world().get::<Dead>(worm).is_some());
    let bed = {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<Bed>>()
            .single(world)
            .expect("bed")
    };
    for day in 1..=6 {
        app.world_mut().write_message(SaveAtBed(bed));
        app.update();
        if day < 6 {
            // The disposable corpse is cleared and hidden by the first
            // sleep but stays recorded until area renewal replaces it.
            assert!(app.world().get::<Dead>(worm).is_some());
            assert!(
                app.world()
                    .get::<CorpseLoot>(worm)
                    .expect("cleared corpse")
                    .is_empty()
            );
            assert_eq!(
                app.world().get::<Visibility>(worm),
                Some(&Visibility::Hidden)
            );
            assert_eq!(
                app.world()
                    .get::<Health>(wounded)
                    .expect("wounded worm")
                    .current(),
                1.0
            );
        }
    }
    let world = app.world_mut();
    assert!(world.get_entity(worm).is_err());
    let replacement = encounter(world, worm_id);
    let refreshed = encounter(world, wounded_id);
    assert!(
        (world
            .get::<Transform>(refreshed)
            .expect("renewed pose")
            .translation
            .x
            + 14.0)
            .abs()
            < 0.01
    );
    for entity in [replacement, refreshed] {
        let health = world.get::<Health>(entity).expect("renewed health");
        assert_eq!(health.current(), health.maximum());
        assert!(
            !world
                .get::<crate::enemy::LootTable>(entity)
                .expect("renewed loot table")
                .0
                .is_empty()
        );
    }
    assert_eq!(encounter(world, relay_id), relay);
    assert_eq!(
        world.get::<Health>(relay).expect("roach health").current(),
        1.0
    );
    world.write_message(Hit {
        source: player,
        target: replacement,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    assert_eq!(app.world().actor_data::<CharacterProgress>().level.get(), 2);
}

#[test]
fn tuber_plants_grow_on_the_south_basin_shelf() {
    use bevy::ecs::system::RunSystemOnce;

    let mut app = playing_game();
    let world = app.world_mut();
    let authored: Vec<_> = world
        .resource::<Placements>()
        .pickups()
        .filter(|entry| entry.stack.item == ItemKind::Tuber)
        .map(|entry| (entry.id, entry.renews))
        .collect();
    assert!(!authored.is_empty(), "South Basin must grow tuber plants");
    assert!(
        authored.iter().all(|(_, renews)| *renews),
        "a gathered plant must return when its area renews"
    );
    let plants: Vec<_> = placed_pickups(world)
        .into_iter()
        .filter(|(_, stack, _)| stack.item == ItemKind::Tuber)
        .map(|(placement, _, position)| (placement.id, position))
        .collect();
    assert_eq!(
        plants.len(),
        authored.len(),
        "every authored plant must be spawned"
    );
    world
        .run_system_once(move |spatial: SpatialQuery, locations: Res<Locations>| {
            for (id, position) in &plants {
                assert_eq!(
                    locations.hud_label(Area::Surface, *position),
                    "SOUTH BASIN",
                    "{id} must grow in South Basin"
                );
                let ground = spatial
                    .cast_ray(
                        *position + Vec3::Y,
                        Dir3::NEG_Y,
                        5.0,
                        true,
                        &SpatialQueryFilter::default(),
                    )
                    .unwrap_or_else(|| panic!("{id} must stand on the basin shelf"));
                assert!(
                    (ground.distance - (1.0 + crate::inventory::PICKUP_GROUND_CLEARANCE_M)).abs()
                        < 0.02,
                    "{id} must rest on the shelf instead of floating"
                );
            }
        })
        .expect("the plant grounding probe must run");
}

#[test]
fn gathered_tuber_plants_stay_gathered_across_a_save_and_return_when_the_basin_renews() {
    // The renewal period is a tuning constant, so wait generously instead of pinning it.
    // RESTOCK_DAYS is the same constant RESPAWN_DAYS is built from.
    let max_sleeps =
        usize::try_from(crate::trading::RESTOCK_DAYS).expect("renewal period fits in usize") * 4;

    let directory =
        std::env::temp_dir().join(format!("plutonian-tuber-test-{}", std::process::id()));
    let mut app = playing_game();
    let world = app.world_mut();
    world.insert_resource(crate::save::SaveSlot::open(Some(directory.clone())));
    world.actor_data_mut::<crate::player::PlayerName>().0 = "Tuber Test".into();
    let plants = tuber_plant_ids(world);
    assert!(!plants.is_empty(), "South Basin must grow tuber plants");
    let gathered = u32::try_from(plants.len()).expect("plant counts fit in u32");

    for id in &plants {
        gather_plant(&mut app, *id);
    }
    assert_eq!(
        app.world().actor_data::<Inventory>().count(ItemKind::Tuber),
        gathered
    );

    sleep_at_bed(&mut app);
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save")
        .collected_pickups
        .clone();
    assert!(
        plants.iter().all(|id| checkpoint.contains(id)),
        "the checkpoint must remember gathered plants"
    );

    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    let world = app.world_mut();
    assert!(
        tuber_plant_ids(world).is_empty(),
        "a gathered plant must stay gathered across a save and a load"
    );
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::Tuber),
        gathered
    );

    // Only a disposable kill starts an area's renewal clock.
    let player = world.player_entity();
    let worm = encounter(
        world,
        EncounterId::Added(crate::content::ContentId::new("near_trail_worm")),
    );
    world.write_message(Hit {
        source: player,
        target: worm,
        damage: u16::MAX,
        contact: None,
    });
    app.update();

    let mut sleeps = 0;
    while tuber_plant_ids(app.world_mut()).is_empty() {
        assert!(
            sleeps < max_sleeps,
            "gathered plants must return once the basin renews"
        );
        sleep_at_bed(&mut app);
        sleeps += 1;
    }
    let world = app.world_mut();
    let collected = &world.resource::<crate::content::CollectedPickups>().0;
    assert!(
        plants.iter().all(|id| !collected.contains(id)),
        "a renewed plant is no longer gathered"
    );
    let checkpoint = world
        .resource::<RunSave>()
        .checkpoint()
        .expect("the renewing sleep saved")
        .collected_pickups
        .clone();
    assert!(
        plants.iter().all(|id| !checkpoint.contains(id)),
        "the checkpoint must agree with the renewed world"
    );

    gather_plant(&mut app, plants[0]);
    assert_eq!(
        app.world().actor_data::<Inventory>().count(ItemKind::Tuber),
        gathered + 1,
        "a returned plant must be gatherable again"
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn authored_pickups_rest_on_walkable_ground() {
    let mut app = playing_game();
    assert_authored_pickups_grounded(app.world_mut());
}

/// Assert every authored pickup is spawned, grounded, and resting on
/// walkable terrain for its area.
///
/// This generalizes the South Basin shelf check for tuber plants to the
/// whole placement catalog. Reachability checks can reuse the grounded
/// positions this verifies instead of hand-picking heights.
///
/// Roof placement is not forbidden in general:
/// authoring a Surface pickup above a roof grounds it on that roof,
/// and it passes here when the roof is the first surface below it
/// and is walkable for an actor (see `terrain::walkable_height`).
/// A steep roof whose normal is too sloped for actors fails that check.
/// The cavern and Old Relay checks below are floor bands,
/// so a roof inside those areas fails by design;
/// author such a pickup only after widening its area's band.
/// An interior pickup must instead be authored below any ceiling over it,
/// or its grounding probe starts inside the ceiling slab
/// and rests it on the ceiling's underside.
fn assert_authored_pickups_grounded(world: &mut World) {
    use bevy::ecs::system::RunSystemOnce;

    const REST_TOLERANCE_M: f32 = 0.02;

    let authored: Vec<_> = world
        .resource::<Placements>()
        .pickups()
        .map(|entry| entry.id)
        .collect();
    assert!(
        !authored.is_empty(),
        "the shipped catalog must author pickups"
    );
    let placed = placed_pickups(world);
    assert_eq!(
        placed.len(),
        authored.len(),
        "every authored pickup must be spawned"
    );
    for id in &authored {
        assert!(
            placed.iter().any(|(placement, ..)| &placement.id == id),
            "{id} must be spawned as a placed pickup"
        );
    }
    world
        .run_system_once(move |spatial: SpatialQuery, locations: Res<Locations>| {
            for (placement, _, position) in &placed {
                let id = placement.id;
                let origin = *position + Vec3::Y;
                let ground = spatial
                    .cast_ray(
                        origin,
                        Dir3::NEG_Y,
                        crate::inventory::PICKUP_GROUND_PROBE_RANGE_M,
                        true,
                        &SpatialQueryFilter::default(),
                    )
                    .unwrap_or_else(|| {
                        panic!(
                            "{id} must not float at its provisional height: \
                             no surface within probe range below grounded height {}",
                            position.y
                        )
                    });
                assert!(
                    (ground.distance - (1.0 + crate::inventory::PICKUP_GROUND_CLEARANCE_M)).abs()
                        < REST_TOLERANCE_M,
                    "{id} must rest on the surface below it instead of floating \
                     or being buried: ray distance {} from grounded height {}",
                    ground.distance,
                    position.y
                );
                let walkable = crate::terrain::walkable_height(
                    &spatial,
                    &SpatialQueryFilter::default(),
                    origin,
                    crate::inventory::PICKUP_GROUND_PROBE_RANGE_M,
                    crate::inventory::PICKUP_GROUND_CLEARANCE_M,
                );
                assert!(
                    walkable.is_some_and(|height| (height - position.y).abs() < REST_TOLERANCE_M),
                    "{id} must sit on walkable terrain: walkable height {walkable:?} \
                     at grounded height {}",
                    position.y
                );
                assert_pickup_on_area_ground(id, placement.area, *position, &locations);
            }
        })
        .expect("the authored pickup grounding probe must run");
}

/// The grounded position must match the terrain its area is built from
/// where that terrain has a known elevation or a named locator:
/// the cavern chamber floor, the Old Relay floor, the South Basin shelf,
/// or the worm nest hollow.
/// The remaining Surface ground is the outpost,
/// where floors sit at several elevations (ice, decks, and mattresses),
/// so the resting and walkable checks in the caller are its area check.
fn assert_pickup_on_area_ground(
    id: crate::content::ContentId,
    area: Area,
    position: Vec3,
    locations: &Locations,
) {
    // A grounded pickup outside a known floor band rests on a wall, roof, or fin.
    const FLOOR_TOLERANCE_M: f32 = 1.0;

    match area {
        Area::OldRelay => assert!(
            (crate::dungeon::ORIGIN.y - FLOOR_TOLERANCE_M
                ..=crate::dungeon::ORIGIN.y + FLOOR_TOLERANCE_M)
                .contains(&position.y),
            "{id} must rest on the Old Relay floor: grounded height {}",
            position.y
        ),
        Area::Surface => {
            // The shelf elevation varies along the basin, hollow, and outpost, so the locator is the check.
            if locations.hud_label(Area::Surface, position) == "HUSHCAP CAVERNS" {
                assert!(
                    (crate::cave::CHAMBER_FLOOR_Y - FLOOR_TOLERANCE_M
                        ..=crate::cave::CHAMBER_FLOOR_Y + FLOOR_TOLERANCE_M)
                        .contains(&position.y),
                    "{id} must rest on the cavern floor: grounded height {}",
                    position.y
                );
            }
        }
    }
}

fn shipped_locations() -> Locations {
    ron::from_str(include_str!("../data/locations/catalog.location.ron"))
        .expect("shipped location catalog parses")
}

#[test]
fn area_ground_accepts_each_known_floor() {
    let id = crate::content::ContentId::new("area_ground_probe");
    let clearance = crate::inventory::PICKUP_GROUND_CLEARANCE_M;
    let locations = shipped_locations();
    assert_pickup_on_area_ground(
        id,
        Area::Surface,
        Vec3::new(10.0, crate::cave::CHAMBER_FLOOR_Y + clearance, 110.0),
        &locations,
    );
    assert_pickup_on_area_ground(
        id,
        Area::OldRelay,
        crate::dungeon::ORIGIN + Vec3::new(0.0, clearance, -20.0),
        &locations,
    );
    assert_pickup_on_area_ground(id, Area::Surface, Vec3::new(0.0, -1.9, 60.0), &locations);
    assert_pickup_on_area_ground(id, Area::Surface, Vec3::new(-54.0, 0.02, -66.0), &locations);
    assert_pickup_on_area_ground(id, Area::Surface, Vec3::new(10.5, -0.29, -4.8), &locations);
}

#[test]
#[should_panic(expected = "must rest on the cavern floor")]
fn area_ground_rejects_a_cavern_roof() {
    let locations = shipped_locations();
    assert_pickup_on_area_ground(
        crate::content::ContentId::new("area_ground_probe"),
        Area::Surface,
        Vec3::new(10.0, crate::cave::CHAMBER_FLOOR_Y + 3.0, 110.0),
        &locations,
    );
}

#[test]
#[should_panic(expected = "must rest on the Old Relay floor")]
fn area_ground_rejects_an_old_relay_roof() {
    let locations = shipped_locations();
    assert_pickup_on_area_ground(
        crate::content::ContentId::new("area_ground_probe"),
        Area::OldRelay,
        crate::dungeon::ORIGIN + Vec3::new(0.0, 3.0, -20.0),
        &locations,
    );
}

/// The placed pickups currently in the world, as (placement, stack, position).
fn placed_pickups(world: &mut World) -> Vec<(PlacedPickup, Pickup, Vec3)> {
    let mut query = world.query::<(&PlacedPickup, &Pickup, &Transform)>();
    query
        .iter(world)
        .map(|(placement, stack, pose)| (*placement, *stack, pose.translation))
        .collect()
}

fn tuber_plant_ids(world: &mut World) -> Vec<crate::content::ContentId> {
    placed_pickups(world)
        .into_iter()
        .filter(|(_, stack, _)| stack.item == ItemKind::Tuber)
        .map(|(placement, _, _)| placement.id)
        .collect()
}

/// Stand the player beside a placed pickup and gather it with the interact key.
fn gather_plant(app: &mut App, id: crate::content::ContentId) {
    let world = app.world_mut();
    let (_, _, position) = placed_pickups(world)
        .into_iter()
        .find(|(placement, ..)| placement.id == id)
        .unwrap_or_else(|| panic!("{id} must be placed in the world"));
    let player = world.player_entity();
    world
        .get_mut::<Transform>(player)
        .expect("player transform")
        .translation = position
        + Vec3::new(
            1.2,
            crate::player::PLAYER_GROUND_OFFSET - crate::inventory::PICKUP_GROUND_CLEARANCE_M,
            0.0,
        );
    app.update();
    app.update();
    tap_key(app, KeyCode::KeyE, "e");
    assert!(
        !placed_pickups(app.world_mut())
            .iter()
            .any(|(placement, ..)| placement.id == id),
        "{id} must be gathered"
    );
}

fn sleep_at_bed(app: &mut App) {
    let world = app.world_mut();
    let bed = world
        .query_filtered::<Entity, With<Bed>>()
        .single(world)
        .expect("outpost bed");
    world.write_message(SaveAtBed(bed));
    app.update();
}

#[test]
fn bed_save_death_and_reload_restore_the_world() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut()
        .resource_mut::<crate::player::NewPlayerName>()
        .0 = "Test Player".into();
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    prepare_saved_state(&mut app);
    let world = app.world_mut();
    assert_eq!(
        *world.resource::<State<GameState>>().get(),
        GameState::Playing
    );
    assert!(matches!(
        *world.resource::<NextState<GameState>>(),
        NextState::Unchanged
    ));
    assert_eq!(world.actor_data::<Player>().area, Area::Surface);
    assert!(world.get::<Dead>(world.player_entity()).is_none());
    let bed = world
        .query_filtered::<Entity, With<Bed>>()
        .single(world)
        .expect("outpost has a bed");
    world.write_message(SaveAtBed(bed));
    app.update();
    assert!(
        app.world().resource::<RunSave>().checkpoint().is_some(),
        "save notice: {:?}",
        app.world().resource::<crate::save::SaveNotice>().text
    );
    assert_eq!(app.world().resource::<crate::save::RespawnClock>().day(), 1);
    let old_player = app.world().player_entity();
    let world = app.world_mut();
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(crate::content::ContentId::new("unlearned_recipe"));
    world.set_player_data((
        AttributeRanks::default().with_rank(AttributeId::Vitality, 8),
        Experience(90),
    ));
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .remove(ItemKind::RoachMeat, 1)
    );
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .remove(ItemKind::Mycelium, 1)
    );
    assert!(
        world
            .resource_mut::<ChestStorage>()
            .get_mut(ChestId::Lamp)
            .add(ItemKind::Battery, 1)
    );
    assert_eq!(
        world
            .resource_mut::<WeaponRackStorage>()
            .withdraw(ItemKind::FieldSpear),
        Some(false)
    );
    outpost::provoke_guards_and_wait_for_defeat(&mut app);
    app.add_observer(|gain: On<LevelGained>| {
        panic!(
            "checkpoint reload replayed the celebration for level {}",
            gain.level.get()
        );
    });
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    step_until(&mut app, 1_000, |world| {
        world.actor_data::<Player>().grounded
    });
    let world = app.world_mut();
    assert_eq!(world.resource::<crate::save::RespawnClock>().day(), 1);
    assert_restored_state(world, old_player);
    assert_eq!(
        world.resource::<WeaponRackStorage>().slots,
        [Some(ItemKind::FieldSpear), Some(ItemKind::Trident)]
    );
    assert!(world.resource::<ExperienceNotice>().text.is_none());
    assert!(
        !world
            .query::<&Name>()
            .iter(world)
            .any(|name| matches!(name.as_str(), "Level-up overlay" | "Level-up burst")),
        "the restored player should have no level-up effects"
    );
}

fn prepare_saved_state(app: &mut App) {
    let world = app.world_mut();
    let mut rack = world.resource_mut::<WeaponRackStorage>();
    assert!(rack.deposit(ItemKind::FieldSpear, false));
    assert!(rack.deposit(ItemKind::Trident, false));
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
        QuestAction::EnteredRelay,
    ] {
        world.resource_mut::<QuestJournal>().record(action);
    }
    world.actor_data_mut::<Player>().area = Area::OldRelay;
    world.trigger(UseDungeonTarget(DungeonTarget::Switch));
    step_until(app, 100, |world| {
        world.resource::<DungeonProgress>().gate_open()
    });
    let world = app.world_mut();
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::ReadSurveyLog);
    world.resource_mut::<QuestJournal>().offer_cavern_report();
    world
        .resource_mut::<QuestJournal>()
        .record(QuestAction::ReportedArchiveHushcap);
    world.resource_mut::<QuestJournal>().take_completion_xp();
    world.actor_data_mut::<Player>().area = Area::Surface;
    for id in [
        EncounterId::Added(crate::content::ContentId::new("relay_roach")),
        EncounterId::Added(crate::content::ContentId::new("relay_archive_hushcap")),
    ] {
        let entity = encounter(world, id);
        world
            .get_mut::<Health>(entity)
            .expect("encounter has health")
            .set_current(0.0);
        world
            .get_mut::<CorpseLoot>(entity)
            .expect("encounter has loot")
            .stacks
            .clear();
        world.entity_mut(entity).insert(Dead).remove::<Collider>();
    }
    world.set_player_data((
        AttributeRanks::default().with_rank(AttributeId::Vitality, 7),
        CharacterProgress {
            level: Level::new(3).expect("authored level is valid"),
            unspent: 6,
        },
        Experience(70),
    ));
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(crate::content::ContentId::new("methane_pouch"));
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::RoachMeat, 1)
    );
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Mycelium, 1)
    );
    let chest = world
        .resource_mut::<ChestStorage>()
        .get_mut(ChestId::Lamp)
        .count(ItemKind::Battery);
    if chest == 0 {
        assert!(
            world
                .resource_mut::<ChestStorage>()
                .get_mut(ChestId::Lamp)
                .add(ItemKind::Battery, 1)
        );
    }
    if chest > 1 {
        assert!(
            world
                .resource_mut::<ChestStorage>()
                .get_mut(ChestId::Lamp)
                .remove(ItemKind::Battery, chest - 1)
        );
    }
    app.update();
}

fn assert_restored_state(world: &mut World, old_player: Entity) {
    assert_ne!(world.player_entity(), old_player);
    assert!(
        world
            .actor_data::<crate::crafting::KnownRecipes>()
            .knows(crate::content::ContentId::new("methane_pouch"))
    );
    assert!(
        !world
            .actor_data::<crate::crafting::KnownRecipes>()
            .knows(crate::content::ContentId::new("unlearned_recipe"))
    );
    assert!(
        world
            .actor_data::<Position>()
            .0
            .distance(WorldLayout::Outpost.initial_spawn())
            < 0.04
    );
    assert_eq!(
        world
            .actor_data::<AttributeRanks>()
            .rank(AttributeId::Vitality),
        7
    );
    assert_eq!(*world.actor_data::<Experience>(), Experience(70));
    assert_eq!(
        *world.actor_data::<CharacterProgress>(),
        CharacterProgress {
            level: Level::new(3).expect("authored level is valid"),
            unspent: 6
        }
    );
    assert_eq!(
        (
            world.actor_data::<Health>().current(),
            world.actor_data::<Health>().maximum()
        ),
        (88.0, 88.0)
    );
    assert_eq!(
        world.actor_data::<Inventory>().count(ItemKind::RoachMeat),
        1
    );
    assert_eq!(world.actor_data::<Inventory>().count(ItemKind::Mycelium), 1);
    assert_eq!(
        world
            .resource::<ChestStorage>()
            .get(ChestId::Lamp)
            .count(ItemKind::Battery),
        1
    );
    assert!(!world.resource::<OutpostSecurity>().hostile);
    let quest = world.resource::<QuestJournal>();
    assert!(quest.is_complete(OLD_RELAY));
    assert_eq!(
        quest.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );
    assert!(quest.has_occurred(QuestAction::ReportedArchiveHushcap));
    assert!(!quest.has_occurred(QuestAction::AttackedNemi));
    assert!(world.resource::<DungeonProgress>().gate_open());
    for id in [
        EncounterId::Added(crate::content::ContentId::new("relay_roach")),
        EncounterId::Added(crate::content::ContentId::new("relay_archive_hushcap")),
    ] {
        let entity = encounter(world, id);
        assert_eq!(
            world
                .get::<Health>(entity)
                .expect("encounter has health")
                .current(),
            0.0
        );
        assert!(world.get::<Dead>(entity).is_some());
        assert!(world.get::<Collider>(entity).is_none());
        assert!(
            world
                .get::<CorpseLoot>(entity)
                .expect("encounter has loot")
                .is_empty()
        );
    }
    let guards: Vec<_> = world
        .query::<(Entity, &GuardPost, &Transform, &Health)>()
        .iter(world)
        .map(|(entity, post, pose, health)| (entity, *post, *pose, health.current()))
        .collect();
    assert_eq!(guards.len(), 2);
    let placements = world.resource::<Placements>();
    for (_, post, pose, health) in &guards {
        let home = placements.guard_post(*post).home();
        assert_eq!(*health, 120.0);
        assert!(pose.translation.xz().distance(home.translation.xz()) < 0.05);
        assert!(
            pose.translation
                .xz()
                .distance(WorldLayout::Outpost.keeper().xz())
                >= 7.0
        );
        assert!(pose.rotation.angle_between(home.rotation).abs() < 0.01);
    }
    use bevy::ecs::system::RunSystemOnce;
    world
        .run_system_once(
            move |spatial: SpatialQuery,
                  player: Single<(Entity, &Collider), With<Player>>,
                  children: Query<&Children>,
                  worn: Query<&crate::equipment::WornEquipment>| {
                let (entity, capsule) = *player;
                assert!(
                    spatial
                        .cast_shape(
                            capsule,
                            crate::dungeon::ORIGIN + Vec3::new(0.0, 0.91, -16.1),
                            Quat::IDENTITY,
                            Dir3::NEG_Z,
                            &ShapeCastConfig::from_max_distance(3.4),
                            &SpatialQueryFilter::from_excluded_entities([entity])
                        )
                        .is_none(),
                    "restored gate must be clear"
                );
                for (entity, _, pose, _) in &guards {
                    let floor = spatial
                        .cast_ray(
                            pose.translation,
                            Dir3::NEG_Y,
                            2.0,
                            true,
                            &SpatialQueryFilter::from_excluded_entities([*entity]),
                        )
                        .expect("guard post has ice below it");
                    assert!((floor.distance - crate::player::PLAYER_GROUND_OFFSET).abs() < 0.05);
                    let items: Vec<_> = children
                        .iter_descendants(*entity)
                        .filter_map(|child| worn.get(child).ok().map(|piece| piece.item))
                        .collect();
                    assert_eq!(items.len(), 3);
                    assert!(items.contains(&ItemKind::ReinforcedArmor));
                    assert!(items.contains(&ItemKind::ReinforcedHelmet));
                    assert!(items.iter().any(|id| id.as_str() == "guard_polearm"));
                }
            },
        )
        .expect("gate probe system must run");
}

pub(crate) fn step_until(
    app: &mut App,
    budget: usize,
    mut condition: impl FnMut(&mut World) -> bool,
) {
    for _ in 0..budget {
        app.update();
        if condition(app.world_mut()) {
            return;
        }
        std::thread::yield_now();
    }
    panic!("condition did not hold within {budget} steps");
}

#[test]
fn south_basin_guide_mushroom_is_visible_from_village_and_leads_to_cave_mouth() {
    use bevy::ecs::system::RunSystemOnce;

    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    app.world_mut()
        .run_system_once(
            |spatial: SpatialQuery,
             actors: Query<Entity, Or<(With<crate::enemy::Enemy>, With<Player>, With<crate::nemi::Nemi>)>>,
             names: Query<&Name>,
             parents: Query<&ChildOf>| {
                let filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
                let cap = crate::cave::GUIDE_MUSHROOM_CAP_POS;
                let cave_mouth = Vec3::new(14.0, 0.0, 84.0);
                let village_views = [
                    ("Old Relay hatch", crate::dungeon::HATCH + Vec3::Y * 1.2),
                    ("Nemi", WorldLayout::Outpost.keeper() + Vec3::Y * 2.0),
                    ("Outpost start", WorldLayout::Outpost.start() + Vec3::Y * 0.8),
                    ("South courtyard", Vec3::new(0.0, 1.0, 16.0)),
                ];
                for (label, origin) in village_views {
                    let to_cap = cap - origin;
                    assert!(
                        spatial
                            .cast_ray(
                                origin,
                                Dir3::new(to_cap).expect("mushroom is away from village"),
                                to_cap.length(),
                                true,
                                &filter,
                            )
                            .is_none(),
                        "guide mushroom must be visible from {label} ({origin})"
                    );
                    let to_mouth = cave_mouth - origin;
                    assert!(
                        spatial
                            .cast_ray(
                                origin,
                                Dir3::new(to_mouth).expect("cave mouth is away from village"),
                                to_mouth.length(),
                                true,
                                &filter,
                            )
                            .is_some(),
                        "cave mouth must stay concealed behind the ridge from {label} ({origin})"
                    );
                }

                // Confirm the mushroom stalk has a matching static collider at its base.
                let stalk_probe = Vec3::new(-13.2, -1.0, 72.5);
                let hit = spatial
                    .cast_ray(stalk_probe, Dir3::X, 2.5, true, &filter)
                    .expect("guide mushroom stalk must have a collider");
                assert!(
                    std::iter::once(hit.entity)
                        .chain(parents.iter_ancestors(hit.entity))
                        .any(|entity| {
                            names
                                .get(entity)
                                .is_ok_and(|name| name.as_str() == crate::cave::GUIDE_MUSHROOM_STALK_NAME)
                        }),
                    "probe into mushroom trunk must hit the guide mushroom stalk collider"
                );

                // Rounding the bend past the guide mushroom reveals the cave mouth.
                let bend_view = Vec3::new(-13.0, 0.0, 76.0);
                let to_mouth = cave_mouth - bend_view;
                assert!(
                    spatial
                        .cast_ray(
                            bend_view,
                            Dir3::new(to_mouth).expect("cave mouth is across the bend"),
                            to_mouth.length(),
                            true,
                            &filter,
                        )
                        .is_none(),
                    "cave mouth must be visible once the player rounds the bend past the guide mushroom"
                );
            },
        )
        .expect("guide mushroom sightline check must run");
}

#[test]
fn shipped_collision_scene_builds_colliders_without_a_renderer() {
    let mut app = app();
    app.add_plugins(PhysicsPlugins::default());
    app.finish();
    app.cleanup();
    let scene: Handle<WorldAsset> = app
        .world()
        .resource::<AssetServer>()
        .load("models/collision.glb#Scene0");
    app.world_mut().spawn((
        WorldAssetRoot(scene.clone()),
        RigidBody::Static,
        ColliderConstructorHierarchy::new(ColliderConstructor::TrimeshFromMesh),
    ));
    step_until(&mut app, 10_000, |world| {
        if let bevy::asset::LoadState::Failed(error) =
            world.resource::<AssetServer>().load_state(&scene)
        {
            panic!("scene load failed: {error}");
        }
        world.query::<&Collider>().iter(world).next().is_some()
    });
}

#[test]
fn worm_nest_is_hidden_accessible_grounded_and_swarming() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    step_until(&mut app, 1_000, |world| {
        world.actor_data::<Player>().grounded
    });

    assert_worm_nest_layout(app.world_mut());
    assert_worm_nest_swarm_and_reward(&mut app);
}

fn assert_worm_nest_layout(world: &mut World) {
    use bevy::ecs::system::RunSystemOnce;

    const NEST_WORM_COUNT: usize = 10;
    const NEST_PICKUP_COUNT: usize = 4;
    const MIN_TRAIL_DISTANCE_M: f32 = 25.0;
    const TRAIL_HALFWAY_X: f32 = -4.0;
    const TRAIL_WEST_WAYSTONE_X: f32 = -7.9;
    const GROUND_TOLERANCE_M: f32 = 0.03;

    world
        .run_system_once(
            |spatial: SpatialQuery,
             actors: Query<
                Entity,
                Or<(
                    With<crate::enemy::Enemy>,
                    With<Player>,
                    With<crate::nemi::Nemi>,
                )>,
            >,
             player: Single<(Entity, &Collider), With<Player>>,
             worms: Query<
                (Entity, &Transform, &Collider, &EncounterId),
                With<crate::worm::Worm>,
            >,
             pickups: Query<(&Transform, &crate::content::PlacedPickup)>,
             locations: Res<Locations>| {
                let static_filter = SpatialQueryFilter::from_excluded_entities(actors.iter());
                let nest_worms: Vec<_> = worms
                    .iter()
                    .filter(|(_, _, _, id)| id.key().as_str().starts_with("worm_nest_"))
                    .collect();
                assert_eq!(nest_worms.len(), NEST_WORM_COUNT);
                for &(entity, transform, collider, id) in &nest_worms {
                    assert!(
                        (transform.translation.x - TRAIL_HALFWAY_X).abs() >= MIN_TRAIL_DISTANCE_M,
                        "nest worm at {:?} is too close to the core trail",
                        transform.translation
                    );
                    let origin = transform.translation + Vec3::Y;
                    let support = spatial
                        .cast_ray(origin, Dir3::NEG_Y, 2.0, true, &static_filter)
                        .expect("nest worm must rest on walkable shelf");
                    let offset = support.distance - 1.0;
                    assert!(
                        (offset - crate::worm::GROUND_OFFSET).abs() < GROUND_TOLERANCE_M,
                        "nest worm not grounded at {:?}",
                        transform.translation
                    );
                    let obstacles = spatial.shape_intersections(
                        collider,
                        transform.translation,
                        transform.rotation,
                        &SpatialQueryFilter::from_excluded_entities([entity, support.entity]),
                    );
                    assert!(
                        obstacles.is_empty(),
                        "nest worm overlaps collider at {:?}",
                        transform.translation
                    );
                    // Probe above the head as well as at mouth height: the rear-up and
                    // bloom make even a small gap in the terrain visible from a distance.
                    let mouth = transform.transform_point(Vec3::new(0.0, 0.05, 0.78));
                    assert_nest_hidden_from_nivalis(&spatial, &static_filter, mouth, id.key());
                    assert_nest_hidden_from_nivalis(
                        &spatial,
                        &static_filter,
                        mouth + Vec3::Y * 0.5,
                        id.key(),
                    );
                }

                let nest_pickups: Vec<_> = pickups
                    .iter()
                    .filter(|(_, placed)| placed.id.as_str().starts_with("worm_nest_"))
                    .collect();
                assert_eq!(nest_pickups.len(), NEST_PICKUP_COUNT);
                for (transform, placed) in nest_pickups {
                    assert_eq!(
                        locations.hud_label(Area::Surface, transform.translation),
                        "WORM NEST",
                        "pickup {} must sit inside the worm nest",
                        placed.id
                    );
                    let support = spatial
                        .cast_ray(
                            transform.translation + Vec3::Y,
                            Dir3::NEG_Y,
                            3.0,
                            true,
                            &static_filter,
                        )
                        .expect("nest pickup must rest on the shelf");
                    assert!(support.distance < 1.5);
                    assert_nest_hidden_from_nivalis(
                        &spatial,
                        &static_filter,
                        transform.translation + Vec3::Y * 0.6,
                        placed.id,
                    );
                }

                for trail_x in [TRAIL_HALFWAY_X, TRAIL_WEST_WAYSTONE_X] {
                    let origin = Vec3::new(trail_x, 0.5, -62.0);
                    assert_eq!(locations.hud_label(Area::Surface, origin), "SURFACE");
                    for nest_target in [Vec3::new(-48.0, 0.5, -67.0), Vec3::new(-54.0, 0.5, -66.5)]
                    {
                        let delta = nest_target - origin;
                        let direction = Dir3::new(delta).expect("nonzero sightline");
                        assert!(
                            spatial
                                .cast_ray(origin, direction, delta.length(), true, &static_filter)
                                .is_some(),
                            "nest interior must be screened from the core trail at {origin}"
                        );
                    }
                }

                assert_nest_approach(
                    &spatial,
                    &static_filter,
                    player.1,
                    nest_worms.iter().map(|(_, pose, _, _)| pose.translation),
                );
            },
        )
        .expect("worm nest layout probe must run");
}

fn assert_nest_approach(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    capsule: &Collider,
    worms: impl Iterator<Item = Vec3>,
) {
    let bend = Vec3::new(-35.5, 0.9, -55.5);
    let approach = [
        Vec3::new(-4.0, 1.35, -52.0),
        Vec3::new(-14.0, 0.9, -52.0),
        Vec3::new(-28.0, 0.9, -52.5),
        bend,
        Vec3::new(-39.0, 0.9, -61.0),
        Vec3::new(-45.0, 0.9, -64.5),
    ];
    for segment in approach.windows(2) {
        let delta = segment[1] - segment[0];
        let direction = Dir3::new(delta).expect("nonzero approach segment");
        assert!(
            spatial
                .cast_shape(
                    capsule,
                    segment[0],
                    Quat::IDENTITY,
                    direction,
                    &ShapeCastConfig::from_max_distance(delta.length()),
                    filter,
                )
                .is_none(),
            "approach segment {:?} -> {:?} must remain passable",
            segment[0],
            segment[1]
        );
    }

    let bend_view = bend + Vec3::Y * 1.6;
    let visible_worms = worms
        .filter(|&position| {
            let delta = position - bend_view;
            spatial
                .cast_ray(
                    bend_view,
                    Dir3::new(delta).expect("the bend is outside the nest"),
                    delta.length(),
                    true,
                    filter,
                )
                .is_none()
        })
        .count();
    assert!(
        visible_worms >= 3,
        "rounding the bend should reveal the pack"
    );
}

fn assert_nest_hidden_from_nivalis(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    target: Vec3,
    id: crate::content::ContentId,
) {
    // Sample views across the settlement, including its north exit.
    for ground in [
        Vec3::new(-14.0, -1.0, -5.0),
        Vec3::new(0.0, -1.0, -2.0),
        Vec3::new(16.0, -1.0, -8.0),
        Vec3::new(0.0, -0.8, -18.0),
        Vec3::new(20.0, -0.8, -18.0),
        Vec3::new(-16.0, -1.2, 10.0),
    ] {
        let player = ground + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET;
        let behind = (player - target).with_y(0.0).normalize();
        for (distance, pitch) in [(5.5, 0.22_f32), (8.0, 1.15)] {
            let camera =
                player + Vec3::Y * 0.65 + distance * (behind * pitch.cos() + Vec3::Y * pitch.sin());
            let delta = target - camera;
            assert!(
                spatial
                    .cast_ray(
                        camera,
                        Dir3::new(delta).expect("nest is away from Nivalis"),
                        delta.length(),
                        true,
                        filter,
                    )
                    .is_some(),
                "{id} must be screened from the camera at {camera} looking from {ground}"
            );
        }
    }
}

fn assert_worm_nest_swarm_and_reward(app: &mut App) {
    const MIN_SIMULTANEOUS_PURSUERS: usize = 4;

    let world = app.world_mut();
    let nest_center = Vec3::new(-45.5, 0.9, -65.5);
    let player = world.player_entity();
    world
        .get_mut::<Transform>(player)
        .expect("player transform")
        .translation = nest_center;

    for _ in 0..10 {
        app.update();
    }

    let world = app.world_mut();
    let pursuing = world
        .query::<(&crate::enemy::MeleePursuit, &EncounterId)>()
        .iter(world)
        .filter(|(pursuit, id)| {
            id.key().as_str().starts_with("worm_nest_")
                && matches!(
                    pursuit.phase,
                    crate::enemy::MeleePhase::Pursuing | crate::enemy::MeleePhase::Windup(_)
                )
        })
        .count();
    assert!(
        pursuing >= MIN_SIMULTANEOUS_PURSUERS,
        "entering the nest must pull a pack of worms (only {pursuing} pursuing)"
    );

    let pike = ItemKind::parse("survey_pike").expect("authored survey pike");
    let items = world.resource::<crate::content::Items>().clone();
    let mut bag = Inventory::default();
    assert!(bag.add(pike, 1));
    let mut gear = crate::equipment::Equipment::default();
    assert!(gear.equip(&mut bag, pike, 5, 5, &items).is_err());
    assert_eq!(gear.equip(&mut bag, pike, 10, 5, &items), Ok(true));
}

#[test]
fn holstered_hushcap_staff_mounts_on_staff_holster_above_ground() {
    use crate::{
        controls::Keybinds,
        equipment::{EquipmentSlot, STAFF_HOLSTER_BONE, WornEquipment},
        loading::PendingScene,
        weapon::WeaponStance,
    };

    let mut app = playing_game();
    app.insert_resource(Keybinds::default());
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);

    let equip = |app: &mut App, item: ItemKind, stance: WeaponStance| {
        let mut equipment = Equipment::default();
        equipment.slots.insert(EquipmentSlot::MainHand, item);
        app.world_mut().set_player_data((equipment, stance));
        step_until(app, 1_000, |world| {
            let player = world.player_entity();
            let mut children = world.query::<&Children>();
            let children = children.query(world);
            children.iter_descendants(player).any(|entity| {
                world
                    .get::<WornEquipment>(entity)
                    .is_some_and(|worn| worn.item == item)
                    && world.get::<PendingScene>(entity).is_none()
            })
        });
        app.update();
    };

    let worn_parent = |world: &mut World, item: ItemKind| -> (Entity, String) {
        let player = world.player_entity();
        let mut children = world.query::<&Children>();
        let children = children.query(world);
        let worn = children
            .iter_descendants(player)
            .find(|&entity| {
                world
                    .get::<WornEquipment>(entity)
                    .is_some_and(|piece| piece.item == item)
            })
            .expect("player must wear the equipped weapon");
        let parent = world
            .get::<ChildOf>(worn)
            .expect("worn weapon must be parented to a socket")
            .parent();
        let name = world
            .get::<Name>(parent)
            .expect("weapon socket must be named")
            .as_str()
            .to_owned();
        (worn, name)
    };

    equip(&mut app, ItemKind::HushcapStaff, WeaponStance::Holstered);
    let (staff, socket) = worn_parent(app.world_mut(), ItemKind::HushcapStaff);
    assert_eq!(socket, STAFF_HOLSTER_BONE);

    let [root] = player_bones(app.world_mut(), ["root"]);
    let heel = {
        let world = app.world_mut();
        let mut children = world.query::<&Children>();
        children
            .query(world)
            .iter_descendants(staff)
            .find(|&entity| {
                world
                    .get::<Name>(entity)
                    .is_some_and(|name| name.as_str() == "Cut heel")
            })
            .expect("hushcap staff scene must contain Cut heel")
    };
    let heel_y = app
        .world()
        .get::<GlobalTransform>(heel)
        .expect("Cut heel must have a global transform")
        .translation()
        .y;
    let root_y = app
        .world()
        .get::<GlobalTransform>(root)
        .expect("root bone must have a global transform")
        .translation()
        .y;
    assert!(
        heel_y - root_y > 0.25,
        "holstered staff heel ({heel_y}) must clear root ({root_y}) by > 0.25 m"
    );

    toggle_holster(&mut app);
    assert_eq!(
        *app.world().actor_data::<WeaponStance>(),
        WeaponStance::Drawn
    );
    app.update();
    let (_, drawn_socket) = worn_parent(app.world_mut(), ItemKind::HushcapStaff);
    assert_eq!(drawn_socket, "spear_grip");

    equip(&mut app, ItemKind::FieldSpear, WeaponStance::Holstered);
    let (_, spear_socket) = worn_parent(app.world_mut(), ItemKind::FieldSpear);
    assert_eq!(spear_socket, crate::equipment::POLEARM_HOLSTER_BONE);
}

#[test]
fn lone_pistol_uses_two_handed_aim_and_stays_one_handed_outside_aim() {
    use crate::{
        controls::Keybinds,
        equipment::{Equipment, EquipmentSlot},
        inventory::Inventory,
        weapon::WeaponStance,
    };

    let mut app = playing_game();
    app.insert_resource(Keybinds::default());
    step_until(&mut app, 100, |world| world.actor_data::<Player>().grounded);

    let mut equipment = Equipment::default();
    equipment
        .slots
        .insert(EquipmentSlot::MainHand, ItemKind::ScatterPistol);
    equipment.set_loaded(EquipmentSlot::MainHand, true);
    app.world_mut()
        .set_player_data((equipment, WeaponStance::Drawn));
    assert!(
        app.world_mut()
            .actor_data_mut::<Inventory>()
            .add(ItemKind::MethanePouch, 10)
    );
    for _ in 0..4 {
        app.update();
    }

    let rig = PistolRigNodes::new(app.world_mut());
    let nodes = PistolNodes::from_world(app.world());
    assert_hip_fire_and_unaimed_reload(&mut app, &rig, nodes);
    assert_aim_hold_and_aimed_fire(&mut app, &rig, nodes);
    assert_aimed_reload_and_return_to_aim(&mut app, &rig, nodes);
    assert_releasing_aim_mid_action_hands_off_arm_to_locomotion(&mut app, &rig, nodes);
    assert_paired_pistol_loadouts_stay_one_handed(&mut app, &rig, nodes);
}

#[derive(Clone, Copy)]
struct PistolNodes {
    main_aim: AnimationNodeIndex,
    main_fire: AnimationNodeIndex,
    off_fire: AnimationNodeIndex,
    main_reload: AnimationNodeIndex,
    aimed_fire_main: AnimationNodeIndex,
    aimed_fire_off: AnimationNodeIndex,
    aimed_reload_main: AnimationNodeIndex,
    one_arm_idle: AnimationNodeIndex,
    one_arm_walk: AnimationNodeIndex,
    both_arm_idle: AnimationNodeIndex,
    both_arm_walk: AnimationNodeIndex,
}

impl PistolNodes {
    fn from_world(world: &World) -> Self {
        use crate::{
            player::{
                AnimationLibrary, Gait, PISTOL_MAIN_AIM_CLIP, PISTOL_MAIN_FIRE_CLIP,
                PISTOL_MAIN_RELOAD_CLIP, PISTOL_OFF_FIRE_CLIP,
            },
            weapon::Hand,
        };
        let library = world.resource::<AnimationLibrary>();
        Self {
            main_aim: library.nodes[PISTOL_MAIN_AIM_CLIP],
            main_fire: library.nodes[PISTOL_MAIN_FIRE_CLIP],
            off_fire: library.nodes[PISTOL_OFF_FIRE_CLIP],
            main_reload: library.nodes[PISTOL_MAIN_RELOAD_CLIP],
            aimed_fire_main: library.pistol_aimed_fire_node(Hand::Main),
            aimed_fire_off: library.pistol_aimed_fire_node(Hand::Off),
            aimed_reload_main: library.pistol_aimed_reload_node(Hand::Main),
            one_arm_idle: library.pistol_gait_node(Hand::Main, Gait::Idle),
            one_arm_walk: library.pistol_gait_node(Hand::Main, Gait::Walk),
            both_arm_idle: library.both_arm_pistol_gait_node(Gait::Idle),
            both_arm_walk: library.both_arm_pistol_gait_node(Gait::Walk),
        }
    }
}

struct PistolRigNodes {
    grips: [Entity; 2],
    arms: [Entity; 2],
    anim_entity: Entity,
}

impl PistolRigNodes {
    fn new(world: &mut World) -> Self {
        let grips = player_bones(world, ["sword_grip_right", "sword_grip_left"]);
        let arms = player_bones(world, ["arm-1", "arm1"]);
        let player = world.player_entity();
        let mut children = world.query::<&Children>();
        let anim_entity = children
            .query(world)
            .iter_descendants(player)
            .find(|&entity| world.get::<AnimationPlayer>(entity).is_some())
            .expect("player rig has an animation player");
        Self {
            grips,
            arms,
            anim_entity,
        }
    }

    fn is_playing(&self, world: &World, node: AnimationNodeIndex) -> bool {
        world
            .get::<AnimationPlayer>(self.anim_entity)
            .expect("animation player")
            .is_playing_animation(node)
    }

    fn grip_distance(&self, world: &World) -> f32 {
        let main = world
            .get::<GlobalTransform>(self.grips[0])
            .expect("main grip transform")
            .translation();
        let off = world
            .get::<GlobalTransform>(self.grips[1])
            .expect("off grip transform")
            .translation();
        main.distance(off)
    }

    fn arm_rotations(&self, world: &World) -> [Quat; 2] {
        self.arms.map(|bone| {
            world
                .get::<Transform>(bone)
                .expect("arm bone has a local transform")
                .rotation
        })
    }
}

fn trigger_mouse_click(app: &mut App, button: MouseButton) {
    use bevy::input::{ButtonState, mouse::MouseButtonInput};
    app.world_mut().write_message(MouseButtonInput {
        button,
        state: ButtonState::Pressed,
        window: Entity::PLACEHOLDER,
    });
    app.update();
    app.world_mut().write_message(MouseButtonInput {
        button,
        state: ButtonState::Released,
        window: Entity::PLACEHOLDER,
    });
}

fn hold_aim(app: &mut App, pressed: bool) {
    let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    if pressed {
        buttons.press(MouseButton::Right);
    } else {
        buttons.release(MouseButton::Right);
        buttons.clear_just_pressed(MouseButton::Right);
    }
}

fn assert_hip_fire_and_unaimed_reload(app: &mut App, rig: &PistolRigNodes, nodes: PistolNodes) {
    use crate::{
        equipment::{Equipment, EquipmentSlot},
        ranged::{Aiming, RangedCycle, RangedPhase},
        weapon::Hand,
    };

    let player = app.world().player_entity();

    trigger_mouse_click(app, MouseButton::Left);
    assert!(app.world().get::<Aiming>(player).is_none());
    assert!(matches!(
        app.world().actor_data::<RangedCycle>().phase(Hand::Main),
        RangedPhase::Firing { .. }
    ));
    assert!(rig.is_playing(app.world(), nodes.main_fire));
    assert!(!rig.is_playing(app.world(), nodes.aimed_fire_main));
    assert!(rig.is_playing(app.world(), nodes.one_arm_idle));

    step_until(app, 60, |world| {
        world.actor_data::<RangedCycle>().phase(Hand::Main) == RangedPhase::Idle
    });

    let [_, off_idle] = rig.arm_rotations(app.world());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    let mut off_travel = 0.0_f32;
    for _ in 0..24 {
        app.update();
        let [_, off_rot] = rig.arm_rotations(app.world());
        off_travel = off_travel.max(off_idle.angle_between(off_rot));
    }
    assert!(
        rig.is_playing(app.world(), nodes.one_arm_walk),
        "hip movement with a lone pistol uses the one-arm pistol walk gait"
    );
    assert!(
        off_travel > 0.15,
        "empty off arm swings with locomotion outside aim: {off_travel}"
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyW);
    for _ in 0..4 {
        app.update();
    }

    trigger_mouse_click(app, MouseButton::Left);
    assert!(matches!(
        app.world().actor_data::<RangedCycle>().phase(Hand::Main),
        RangedPhase::Reloading { .. }
    ));
    assert!(rig.is_playing(app.world(), nodes.main_reload));
    assert!(!rig.is_playing(app.world(), nodes.aimed_reload_main));

    step_until(app, 150, |world| {
        world
            .actor_data::<Equipment>()
            .is_loaded(EquipmentSlot::MainHand)
    });
}

fn assert_aim_hold_and_aimed_fire(app: &mut App, rig: &PistolRigNodes, nodes: PistolNodes) {
    use crate::{
        ranged::{Aiming, RangedCycle, RangedPhase},
        weapon::Hand,
    };

    const SUPPORT_WRIST_LIMIT_M: f32 = 0.18;
    let player = app.world().player_entity();

    hold_aim(app, true);
    for _ in 0..4 {
        app.update();
    }
    assert!(app.world().get::<Aiming>(player).is_some());
    assert!(rig.is_playing(app.world(), nodes.main_aim));
    assert!(rig.is_playing(app.world(), nodes.both_arm_idle));
    let aim_distance = rig.grip_distance(app.world());
    assert!(
        aim_distance <= SUPPORT_WRIST_LIMIT_M,
        "support wrist should brace the pistol during aim ({aim_distance:.3} m)"
    );

    let [main_aim, off_aim] = rig.arm_rotations(app.world());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    for _ in 0..12 {
        app.update();
        let [main_walk, off_walk] = rig.arm_rotations(app.world());
        assert!(main_aim.angle_between(main_walk) < 0.15);
        assert!(off_aim.angle_between(off_walk) < 0.15);
    }
    assert!(rig.is_playing(app.world(), nodes.both_arm_walk));
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyW);
    for _ in 0..4 {
        app.update();
    }

    trigger_mouse_click(app, MouseButton::Left);
    assert!(matches!(
        app.world().actor_data::<RangedCycle>().phase(Hand::Main),
        RangedPhase::Firing { .. }
    ));
    assert!(rig.is_playing(app.world(), nodes.aimed_fire_main));
    assert!(!rig.is_playing(app.world(), nodes.main_fire));

    for _ in 0..60 {
        if app.world().actor_data::<RangedCycle>().phase(Hand::Main) == RangedPhase::Idle {
            break;
        }
        assert!(rig.is_playing(app.world(), nodes.aimed_fire_main));
        let fire_distance = rig.grip_distance(app.world());
        assert!(
            fire_distance <= SUPPORT_WRIST_LIMIT_M,
            "support wrist must stay on the pistol through recoil ({fire_distance:.3} m)"
        );
        app.update();
    }
    assert_eq!(
        app.world().actor_data::<RangedCycle>().phase(Hand::Main),
        RangedPhase::Idle
    );
    assert!(rig.is_playing(app.world(), nodes.main_aim));
    assert!(rig.grip_distance(app.world()) <= SUPPORT_WRIST_LIMIT_M);
}

fn assert_aimed_reload_and_return_to_aim(app: &mut App, rig: &PistolRigNodes, nodes: PistolNodes) {
    use crate::{
        equipment::{Equipment, EquipmentSlot},
        ranged::{RangedCycle, RangedPhase},
        weapon::Hand,
    };

    const SUPPORT_WRIST_LIMIT_M: f32 = 0.18;

    trigger_mouse_click(app, MouseButton::Left);
    assert!(matches!(
        app.world().actor_data::<RangedCycle>().phase(Hand::Main),
        RangedPhase::Reloading { .. }
    ));
    assert!(rig.is_playing(app.world(), nodes.aimed_reload_main));
    assert!(!rig.is_playing(app.world(), nodes.main_reload));

    let [_, start_off] = rig.arm_rotations(app.world());
    let mut off_reload_travel = 0.0_f32;
    for _ in 0..150 {
        if app
            .world()
            .actor_data::<Equipment>()
            .is_loaded(EquipmentSlot::MainHand)
        {
            break;
        }
        let [_, off_rot] = rig.arm_rotations(app.world());
        off_reload_travel = off_reload_travel.max(start_off.angle_between(off_rot));
        app.update();
    }
    assert!(
        app.world()
            .actor_data::<Equipment>()
            .is_loaded(EquipmentSlot::MainHand)
    );
    assert!(
        off_reload_travel > 0.10,
        "support arm should animate deliberately through aimed reload ({off_reload_travel} rad)"
    );
    assert!(rig.is_playing(app.world(), nodes.main_aim));
    assert!(rig.is_playing(app.world(), nodes.both_arm_idle));
    assert!(rig.grip_distance(app.world()) <= SUPPORT_WRIST_LIMIT_M);
}

fn assert_releasing_aim_mid_action_hands_off_arm_to_locomotion(
    app: &mut App,
    rig: &PistolRigNodes,
    nodes: PistolNodes,
) {
    use crate::{
        equipment::{Equipment, EquipmentSlot},
        ranged::{Aiming, RangedCycle, RangedPhase},
        weapon::Hand,
    };

    let player = app.world().player_entity();

    trigger_mouse_click(app, MouseButton::Left);
    assert!(rig.is_playing(app.world(), nodes.aimed_fire_main));
    hold_aim(app, false);
    app.update();
    assert!(app.world().get::<Aiming>(player).is_none());
    assert!(matches!(
        app.world().actor_data::<RangedCycle>().phase(Hand::Main),
        RangedPhase::Firing { .. }
    ));
    assert!(rig.is_playing(app.world(), nodes.main_fire));
    assert!(!rig.is_playing(app.world(), nodes.aimed_fire_main));
    assert!(!rig.is_playing(app.world(), nodes.both_arm_idle));

    step_until(app, 60, |world| {
        world.actor_data::<RangedCycle>().phase(Hand::Main) == RangedPhase::Idle
    });

    hold_aim(app, true);
    for _ in 0..4 {
        app.update();
    }
    trigger_mouse_click(app, MouseButton::Left);
    assert!(matches!(
        app.world().actor_data::<RangedCycle>().phase(Hand::Main),
        RangedPhase::Reloading { .. }
    ));
    assert!(rig.is_playing(app.world(), nodes.aimed_reload_main));

    hold_aim(app, false);
    app.update();
    assert!(app.world().get::<Aiming>(player).is_none());
    assert!(rig.is_playing(app.world(), nodes.main_reload));
    assert!(!rig.is_playing(app.world(), nodes.aimed_reload_main));

    let [_, off_start] = rig.arm_rotations(app.world());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    let mut off_travel = 0.0_f32;
    for _ in 0..24 {
        app.update();
        let [_, off_rot] = rig.arm_rotations(app.world());
        off_travel = off_travel.max(off_start.angle_between(off_rot));
    }
    assert!(
        off_travel > 0.15,
        "releasing aim mid-reload must return the support arm to locomotion: {off_travel}"
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyW);
    step_until(app, 150, |world| {
        world
            .actor_data::<Equipment>()
            .is_loaded(EquipmentSlot::MainHand)
    });
}

fn assert_paired_pistol_loadouts_stay_one_handed(
    app: &mut App,
    rig: &PistolRigNodes,
    nodes: PistolNodes,
) {
    use crate::{
        equipment::{Equipment, EquipmentSlot},
        ranged::{Aiming, RangedCycle, RangedPhase},
        weapon::{Hand, WeaponStance},
    };

    let player = app.world().player_entity();

    let mut dual = Equipment::default();
    dual.slots
        .insert(EquipmentSlot::MainHand, ItemKind::ScatterPistol);
    dual.slots
        .insert(EquipmentSlot::OffHand, ItemKind::ScatterPistol);
    dual.set_loaded(EquipmentSlot::MainHand, true);
    dual.set_loaded(EquipmentSlot::OffHand, true);
    app.world_mut().set_player_data((dual, WeaponStance::Drawn));
    app.update();

    trigger_mouse_click(app, MouseButton::Right);
    assert!(app.world().get::<Aiming>(player).is_none());
    assert!(rig.is_playing(app.world(), nodes.off_fire));
    assert!(!rig.is_playing(app.world(), nodes.aimed_fire_off));
    step_until(app, 60, |world| {
        world.actor_data::<RangedCycle>().phase(Hand::Off) == RangedPhase::Idle
    });

    let mut mixed = Equipment::default();
    mixed
        .slots
        .insert(EquipmentSlot::MainHand, ItemKind::ScatterPistol);
    mixed
        .slots
        .insert(EquipmentSlot::OffHand, ItemKind::Shortsword);
    mixed.set_loaded(EquipmentSlot::MainHand, true);
    app.world_mut()
        .set_player_data((mixed, WeaponStance::Drawn));
    app.update();

    hold_aim(app, true);
    trigger_mouse_click(app, MouseButton::Left);
    assert!(app.world().get::<Aiming>(player).is_none());
    assert!(rig.is_playing(app.world(), nodes.main_fire));
    assert!(!rig.is_playing(app.world(), nodes.aimed_fire_main));
    hold_aim(app, false);
}
