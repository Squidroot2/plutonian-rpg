use super::outpost;
use crate::guard::guard_home;
use crate::{headless_harness::campaign_site, world::WorldSite};

pub(crate) use crate::headless_harness::step_until;
use crate::headless_harness::{
    DEFAULT_PLAYER_NAME, SleepMenuChoice, encounter, gather_pickup, load_session, place_player,
    placed_pickups, save_at_checkpoint_bed, sleep_through_menu, tap_key, tent_bed,
};
use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks},
    combat::{Dead, Health, Hit},
    content::{BackgroundId, Items, Locations, PlacedPickup, Placements, Powers, test_backgrounds},
    dungeon::{DungeonProgress, DungeonTarget},
    equipment::Equipment,
    experience::{Experience, ExperienceNotice, LevelGained},
    guard::{GuardPost, OUTPOST_GROUP},
    hostility::Hostility,
    interaction::CorpseLoot,
    inventory::{EquippedConsumable, Inventory, ItemKind, Pickup, SelectConsumable},
    level::Level,
    player::{CharacterProgress, NewBackground, NewPlayerName, Player, PlayerWorldExt},
    quest::{
        CONTAIN_THE_HUSHCAPS, OLD_RELAY, QuestAction, QuestJournal, QuestStatus,
        REST_BEFORE_THE_RELAY,
    },
    save::{EncounterId, RunSave, SaveAtBed},
    storage::{ChestId, ChestStorage, WeaponRackStorage},
    world::{AreaId, WorldLayout},
};
use avian3d::prelude::*;
use bevy::prelude::*;

pub(super) fn game() -> App {
    crate::headless_harness::game()
}

/// Every quest lifecycle message emitted since a test last cleared the list.
#[derive(Resource, Default)]
pub(super) struct RecordedTransitions(pub(super) Vec<crate::quest::QuestTransition>);

/// Collect lifecycle messages after the journal's normal drain.
pub(super) fn record_quest_transitions(app: &mut App) {
    fn record(
        mut reader: MessageReader<crate::quest::QuestTransition>,
        mut recorded: ResMut<RecordedTransitions>,
    ) {
        recorded.0.extend(reader.read().cloned());
    }
    app.init_resource::<RecordedTransitions>().add_systems(
        Update,
        record
            .after(crate::quest::QuestTransitionSystems)
            .run_if(in_state(GameState::Playing)),
    );
}

pub(crate) fn playing_game() -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Title
    });
    load_session(&mut app);
    app
}

/// [`playing_game`] with the Nivalis Basin origin moved by `delta` before
/// loading, so every resolved fixture sits at its translated world position.
pub(crate) fn shifted_playing_game(delta: Vec3) -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Title
    });
    crate::content::shift_area_origin(
        &mut app.world_mut().resource_mut::<crate::content::Areas>(),
        AreaId::NivalisBasin,
        delta,
    );
    load_session(&mut app);
    app
}

/// Resolves a point written in `area`'s local metres against the running
/// world's Area catalog.
pub(crate) fn area_point(world: &World, area: AreaId, local: Vec3) -> Vec3 {
    crate::content::world_point(world.resource::<crate::content::Areas>(), area, local)
}

/// Resolves `area`'s world-space origin from the running world's catalog.
pub(crate) fn area_origin(world: &World, area: AreaId) -> Vec3 {
    area_point(world, area, Vec3::ZERO)
}

/// One catalog site snapshot from a fresh campaign: its stable placement
/// identity, live label and owning Area with its world position and the
/// Area origin it resolved against.
pub(crate) struct CatalogSite {
    pub(crate) key: String,
    pub(crate) position: Vec3,
    pub(crate) origin: Vec3,
    pub(crate) name: String,
    pub(crate) owner_area: AreaId,
}

/// The Area that owns a catalog site entity through its live build.
pub(crate) fn catalog_site_owner_area(world: &World, entity: Entity) -> AreaId {
    let owner = world
        .get::<crate::world::AreaMember>(entity)
        .expect("the site is owned by a live Area build");
    world
        .get::<crate::world::AreaInstance>(owner.0)
        .expect("the owning instance is an Area")
        .area
}

/// Assert one catalog site followed an Area origin shift: same stable
/// identity, label and owner, moved by exactly the shift, with its
/// Area-local offset unchanged.
pub(crate) fn assert_catalog_site_moved(
    before: &CatalogSite,
    after: &CatalogSite,
    shift: Vec3,
    area: AreaId,
    tolerance_m: f32,
) {
    assert_eq!(before.key, after.key, "stable placement identity");
    assert_eq!(
        before.name, after.name,
        "{} label follows its stable placement",
        before.key
    );
    assert_eq!(before.owner_area, area, "{} owner", before.key);
    assert_eq!(after.owner_area, area, "{} owner", after.key);
    let moved = after.position - before.position;
    assert!(
        (moved - shift).length() < tolerance_m,
        "{} moved by {moved:?}, expected the Area shift {shift:?}",
        before.key
    );
    let local_before = before.position - before.origin;
    let local_after = after.position - after.origin;
    assert!(
        (local_after - local_before).length() < tolerance_m,
        "{} local offset changed across the shift: {local_before:?} vs {local_after:?}",
        before.key
    );
}

fn fresh_background_app(background: BackgroundId) -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Title
    });
    app.world_mut().resource_mut::<NewBackground>().0 = Some(background);
    load_session(&mut app);
    step_until(&mut app, 1_000, |world| {
        world.actor_data::<Player>().grounded
    });
    app
}

#[test]
fn explicit_new_player_name_survives_load_session_and_a_checkpoint_reload_restores_it() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<crate::GameState>>().get() == crate::GameState::Title
    });
    let labels: Vec<String> = app
        .world_mut()
        .query_filtered::<&Text, With<crate::ui::title::VersionLabel>>()
        .iter(app.world())
        .map(|text| text.as_str().to_owned())
        .collect();
    assert_eq!(
        labels.len(),
        1,
        "exactly one title version label: {labels:?}"
    );
    assert!(
        labels[0].contains(env!("CARGO_PKG_VERSION")),
        "title screen shows root package version {}, got: {}",
        env!("CARGO_PKG_VERSION"),
        labels[0]
    );
    app.world_mut().resource_mut::<NewPlayerName>().0 = "Explicit Name".into();
    load_session(&mut app);
    assert_eq!(
        app.world().resource::<NewPlayerName>().0,
        "Explicit Name",
        "load_session must not overwrite an explicitly set name"
    );
    assert_eq!(
        app.world().actor_data::<crate::player::PlayerName>().0,
        "Explicit Name"
    );

    *app.world_mut().actor_data_mut::<crate::order::OrderRank>() = crate::order::OrderRank::Novice;
    save_at_checkpoint_bed(&mut app);
    let saved_name = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save must write a checkpoint")
        .player_name()
        .to_owned();
    assert_eq!(saved_name, "Explicit Name");

    // Diverge the live name without saving; reloading the checkpoint
    // must restore the saved identity, not the live or default name.
    app.world_mut()
        .actor_data_mut::<crate::player::PlayerName>()
        .0 = "Changed Name".into();
    *app.world_mut().actor_data_mut::<crate::order::OrderRank>() = crate::order::OrderRank::Master;
    load_session(&mut app);
    assert_eq!(
        app.world().actor_data::<crate::order::OrderRank>(),
        &crate::order::OrderRank::Novice,
        "an unsaved promotion is dropped with the replaced session"
    );
    assert_eq!(
        app.world().actor_data::<crate::player::PlayerName>().0,
        "Explicit Name",
        "a checkpoint reload must restore the checkpoint's saved name"
    );
    assert_eq!(app.world().resource::<NewPlayerName>().0, "Explicit Name");
}

#[test]
fn chosen_background_spawns_its_cataloged_starting_state() {
    let app = fresh_background_app(BackgroundId::Guard);
    let world = app.world();
    let catalog = test_backgrounds();
    let items = world.resource::<Items>().clone();
    let powers = world.resource::<Powers>().clone();
    let recipes = world.resource::<crate::content::Recipes>().clone();
    let starting = crate::content::build_starting_state(
        catalog,
        BackgroundId::Guard,
        &items,
        &powers,
        &recipes,
    );
    assert_eq!(world.actor_data::<BackgroundId>(), &BackgroundId::Guard);
    assert_eq!(world.actor_data::<AttributeRanks>(), &starting.ranks);
    assert_eq!(world.actor_data::<Equipment>(), &starting.equipment);
    assert_eq!(world.actor_data::<Inventory>(), &starting.inventory);
}

#[test]
fn the_rogue_spawns_knowing_the_pouch_recipe_and_can_craft_pouches() {
    let pouch = crate::crafting::METHANE_POUCH_RECIPE;
    let recipe = crate::content::test_recipes()
        .get(pouch)
        .expect("shipped methane pouch recipe")
        .clone();
    let mut app = fresh_background_app(BackgroundId::Rogue);
    assert!(
        app.world()
            .actor_data::<crate::crafting::KnownRecipes>()
            .knows(pouch),
        "the Rogue spawns knowing the methane pouch recipe"
    );
    save_at_checkpoint_bed(&mut app);
    assert!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("bed checkpoint saves the starting recipe")
            .recipes()
            .knows(pouch),
        "the starting recipe rides the checkpoint state"
    );
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert!(
        app.world()
            .actor_data::<crate::crafting::KnownRecipes>()
            .knows(pouch),
        "the Rogue still knows the recipe after loading its checkpoint"
    );
    craft_one_pouch_at_a_station(&mut app, &recipe);
}

fn craft_one_pouch_at_a_station(app: &mut App, recipe: &crate::content::Recipe) {
    let start = campaign_site(app.world(), WorldSite::Start);
    place_player(app, start);
    let items = app.world().resource::<Items>().clone();
    for ingredient in &recipe.ingredients {
        assert!(
            app.world_mut().actor_data_mut::<Inventory>().add(
                ingredient.item,
                ingredient.quantity,
                &items
            ),
            "fixture ingredient {} must fit in the bag",
            ingredient.item
        );
    }
    let before: Vec<(ItemKind, u32)> = recipe
        .ingredients
        .iter()
        .map(|ingredient| {
            (
                ingredient.item,
                app.world().actor_data::<Inventory>().count(ingredient.item),
            )
        })
        .collect();
    let output_before = app
        .world()
        .actor_data::<Inventory>()
        .count(recipe.output.item);
    let player_position = app.world().actor_data::<Transform>().translation;
    let area = app.world().actor_data::<Player>().area;
    let station = crate::test_app::spawn_crafting_station(
        app.world_mut(),
        recipe.station,
        area,
        player_position + Vec3::new(0.0, crate::interaction::INTERACT_HEIGHT, -1.5),
    );
    app.world_mut()
        .resource_mut::<crate::crafting::ActiveCraftingStation>()
        .0 = Some(station);
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Crafting);
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Crafting
    );
    app.world_mut().trigger(crate::crafting::CraftRequest {
        recipe: recipe.id,
        amount: crate::crafting::CraftAmount::One,
    });
    app.world_mut().flush();
    let bag = app.world().actor_data::<Inventory>();
    for (ingredient, (item, count)) in recipe.ingredients.iter().zip(&before) {
        assert_eq!(*item, ingredient.item);
        assert_eq!(
            bag.count(ingredient.item),
            count - ingredient.quantity,
            "crafting spends {}",
            ingredient.item
        );
    }
    assert_eq!(
        bag.count(recipe.output.item),
        output_before + recipe.output.quantity,
        "crafting adds one pouch run"
    );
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
fn attack_then_holster_releases_both_arms() {
    for item in [ItemKind::FieldSpear, ItemKind::MethaneMusket] {
        assert_holstered_arms_after_attack(item);
    }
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

/// Steer the controller toward one waypoint with forward and sprint already held.
pub(super) fn sprint_to_waypoint(app: &mut App, goal: Vec2, radius_m: f32, min_y: f32) {
    const WAYPOINT_BUDGET: usize = 600;
    let mut position = app.world().actor_data::<Transform>().translation;
    for _ in 0..WAYPOINT_BUDGET {
        let delta = goal - position.xz();
        if delta.length() < radius_m {
            return;
        }
        app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = (-delta.x).atan2(-delta.y);
        app.update();
        position = app.world().actor_data::<Transform>().translation;
        assert!(
            position.y > min_y,
            "player fell below the route at {position} on the way to {goal}"
        );
    }
    panic!("player stopped at {position} before reaching waypoint {goal}");
}

#[test]
fn authored_weapon_sockets_follow_equipment_and_stance_in_both_hands() {
    use crate::{
        attributes::{AttributeId, AttributeRanks},
        controls::Keybinds,
        equipment::{EquipRequest, EquipmentSlot},
        player_menu::{MenuTab, PlayerMenu},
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
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            item,
            if offhand { 2 } else { 1 },
            crate::content::test_items()
        ));
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Equipment);
        for slot in EquipmentSlot::HANDS
            .into_iter()
            .take(if offhand { 2 } else { 1 })
        {
            let world = app.world_mut();
            let key = world
                .actor_data::<Inventory>()
                .entries_of(item)
                .next()
                .expect("bag weapon")
                .key;
            world.trigger(EquipRequest {
                key,
                slot: Some(slot),
            });
        }
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .shortcuts(true, false, false, false, false, false, false, false);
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
fn holstered_sidearms_follow_spine_and_clear_running_arm() {
    for (item, holster_bone) in [
        (
            ItemKind::ScatterPistol,
            crate::equipment::PISTOL_HOLSTER_RIGHT_BONE,
        ),
        (
            ItemKind::Shortsword,
            crate::equipment::RIGHT_HIP_HOLSTER_BONE,
        ),
    ] {
        assert_holstered_follows_spine_and_clears_running_arm(item, holster_bone);
    }
}

fn assert_holstered_follows_spine_and_clears_running_arm(item: ItemKind, holster_bone: &str) {
    use crate::{
        controls::Keybinds,
        equipment::{EquipmentSlot, HOLSTER_ROOT_BONE, RIGHT_SWORD_GRIP, SPINE_BONE},
        weapon::WeaponStance,
    };

    let mut app = playing_game();
    app.insert_resource(Keybinds::default());
    // Skip Nemi's opening greeting so sprinting out of the tent is uninterrupted.
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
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

#[test]
fn sleeping_heals_in_place_until_disposable_encounters_are_due_for_renewal() {
    let mut app = playing_game();
    let worm_id = EncounterId::Added(crate::content::ContentId::new("near_trail_worm"));
    let wounded_id = EncounterId::Added(crate::content::ContentId::new("far_trail_worm"));
    let relay_id = EncounterId::Added(crate::content::ContentId::new("relay_roach"));
    super::power_relay(app.world_mut());
    super::use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(&mut app, AreaId::OldRelay);
    let relay = encounter(app.world_mut(), relay_id);
    app.world_mut()
        .get_mut::<Health>(relay)
        .expect("roach health")
        .set_current(1.0);
    super::use_portal(&mut app, AreaId::OldRelay, "exit");
    super::wait_for_transfer(&mut app, AreaId::NivalisBasin);
    let start = campaign_site(app.world(), WorldSite::Start);
    outpost::place_player(&mut app, start);
    let world = app.world_mut();
    let worm = encounter(world, worm_id);
    let wounded = encounter(world, wounded_id);
    let wounded_home_x = world
        .get::<Transform>(wounded)
        .expect("worm pose")
        .translation
        .x;
    world
        .get_mut::<Transform>(wounded)
        .expect("worm pose")
        .translation
        .x += 3.0;
    let player = world.player_entity();
    world.write_message(Hit {
        source: player,
        target: worm,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    assert!(app.world().get::<Dead>(worm).is_some());
    let bed = tent_bed(app.world_mut());
    for day in 1..=6 {
        let world = app.world_mut();
        world
            .get_mut::<Health>(wounded)
            .expect("worm health")
            .set_current(1.0);
        world.write_message(SaveAtBed::new(bed));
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
            let health = app.world().get::<Health>(wounded).expect("same worm");
            assert_eq!(health.current(), health.maximum());
        }
    }
    let world = app.world_mut();
    assert!(world.get_entity(worm).is_err());
    assert!(world.get_entity(wounded).is_err());
    let replacement = encounter(world, worm_id);
    let refreshed = encounter(world, wounded_id);
    assert!(
        (world
            .get::<Transform>(refreshed)
            .expect("renewed pose")
            .translation
            .x
            - wounded_home_x)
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
    world.write_message(Hit {
        source: player,
        target: replacement,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    super::assert_resident(app.world_mut(), AreaId::NivalisBasin);
    super::use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(&mut app, AreaId::OldRelay);
    let restored = encounter(app.world_mut(), relay_id);
    assert_ne!(restored, relay);
    let health = app.world().get::<Health>(restored).expect("roach health");
    assert_eq!(health.current(), health.maximum());
}

#[test]
fn gathered_tuber_plants_stay_gathered_across_a_save_and_return_on_their_own_schedule() {
    // The regrowth period is a tuning constant, so wait generously instead of pinning it.
    let max_sleeps =
        usize::try_from(crate::save::RESPAWN_DAYS).expect("renewal period fits in usize") * 4;

    let directory =
        std::env::temp_dir().join(format!("plutonian-tuber-test-{}", std::process::id()));
    let mut app = playing_game();
    app.world_mut()
        .insert_resource(crate::save::SaveSlot::open(Some(directory.clone())));
    let plants = tuber_plant_ids(app.world_mut());
    assert!(
        plants.len() >= 2,
        "South Basin must grow several tuber plants"
    );
    let (first, second) = (plants[0], plants[1]);
    let seam = placed_pickups(app.world_mut())
        .into_iter()
        .find(|(_, stack, _)| stack.item == ItemKind::FrostCrystal)
        .map(|(placement, ..)| placement.id)
        .expect("a renewable frost crystal seam in the shipped world");
    let clock_day = |app: &App| app.world().resource::<crate::save::RespawnClock>().day();
    let gathered_day = gathered_day_of;
    let present = placed_count;

    // Gather one tuber and sleep at the tent bed, away from the source.
    // No enemy is killed at any point in this test.
    let first_day = clock_day(&app);
    gather_plant(&mut app, first);
    assert_eq!(gathered_day(&app, first), Some(first_day));
    save_at_checkpoint_bed(&mut app);
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("bed save")
        .collected_pickups()
        .clone();
    assert!(
        checkpoint.contains(&first),
        "the checkpoint must remember the gathered plant"
    );

    // Gather a second tuber and a renewable material seam the next day.
    let second_day = clock_day(&app);
    assert!(second_day > first_day, "the bed save must advance the day");
    gather_plant(&mut app, second);
    gather_pickup(&mut app, seam, 1.2);
    assert_eq!(gathered_day(&app, second), Some(second_day));
    assert_eq!(gathered_day(&app, seam), Some(second_day));
    assert_eq!(
        gathered_day(&app, first),
        Some(first_day),
        "gathering other sources must not move the first cooldown"
    );
    place_player(&mut app, Vec3::new(9.45, 0.08, -3.55));
    step_until(&mut app, 600, |world| {
        *world.resource::<crate::combat::CombatState>() == crate::combat::CombatState::Clear
    });
    save_at_checkpoint_bed(&mut app);

    // Save, reload, then leave and revisit before either deadline: every
    // gathered source stays absent and the gathered items stay carried.
    load_session(&mut app);
    for id in [first, second, seam] {
        assert_eq!(present(&mut app, id), 0, "{id} must stay gathered");
    }
    assert_eq!(
        app.world().actor_data::<Inventory>().count(ItemKind::Tuber),
        2
    );
    super::use_portal(&mut app, AreaId::NivalisBasin, "worm_nest_entrance");
    super::wait_for_transfer(&mut app, AreaId::WormNest);
    super::use_portal(&mut app, AreaId::WormNest, "worm_nest_exit");
    super::wait_for_transfer(&mut app, AreaId::NivalisBasin);
    for id in [first, second, seam] {
        assert_eq!(
            present(&mut app, id),
            0,
            "{id} must stay gathered after leaving and revisiting"
        );
    }
    // Sleep away in Clara Abbey, with Nivalis Basin unloaded, using
    // plain Sleep until the first tuber's deadline passes. The prior
    // checkpoint is preserved; coming back, the first tuber returns
    // exactly once on the visit while the later sources stay absent.
    let mut renewals = app
        .world()
        .resource::<Messages<crate::save::RenewArea>>()
        .get_cursor_current();
    let first_deadline = first_day + crate::save::RESPAWN_DAYS;
    sleep_away_in_clara_abbey(&mut app, first_deadline);
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("plain sleep preserved the checkpoint")
        .collected_pickups()
        .clone();
    assert!(
        checkpoint.contains(&first) && checkpoint.contains(&second) && checkpoint.contains(&seam),
        "the prior checkpoint still records every gathered source"
    );
    assert_eq!(
        present(&mut app, first),
        1,
        "the first tuber returns exactly once when its Area is next visited"
    );
    assert_eq!(
        present(&mut app, second),
        0,
        "the later-gathered tuber must wait for its own later deadline"
    );
    assert_eq!(present(&mut app, seam), 0, "the seam is not due yet");
    place_player(&mut app, Vec3::new(9.45, 0.08, -3.55));
    step_until(&mut app, 600, |world| {
        *world.resource::<crate::combat::CombatState>() == crate::combat::CombatState::Clear
    });

    let mut sleeps = 0;
    while present(&mut app, second) == 0 || present(&mut app, seam) == 0 {
        assert!(
            sleeps < max_sleeps,
            "later sources must regrow on their deadline"
        );
        save_at_checkpoint_bed(&mut app);
        sleeps += 1;
    }
    let checkpoint = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("the renewing sleep saved")
        .collected_pickups()
        .clone();
    assert!(
        !checkpoint.contains(&first)
            && !checkpoint.contains(&second)
            && !checkpoint.contains(&seam),
        "the checkpoint agrees every source renewed"
    );
    let emitted: Vec<_> = renewals
        .read(app.world().resource::<Messages<crate::save::RenewArea>>())
        .map(|renewal| renewal.0)
        .collect();
    assert!(
        emitted.is_empty(),
        "pickup regrowth alone must never renew encounters: {emitted:?}"
    );

    // Loading the checkpoint taken on the renewal day shows each source
    // exactly once, and another sleep does not duplicate any of them.
    load_session(&mut app);
    for id in [first, second, seam] {
        assert_eq!(present(&mut app, id), 1, "{id} must return exactly once");
        assert_eq!(gathered_day(&app, id), None, "{id} cooldown is spent");
    }
    save_at_checkpoint_bed(&mut app);
    for id in [first, second, seam] {
        assert_eq!(present(&mut app, id), 1, "{id} must not duplicate");
    }

    // A returned plant can be gathered again and starts a fresh cooldown.
    let regather_day = clock_day(&app);
    gather_plant(&mut app, first);
    assert_eq!(gathered_day(&app, first), Some(regather_day));
    assert_eq!(
        app.world().actor_data::<Inventory>().count(ItemKind::Tuber),
        3
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn renewing_frost_crystal_seams_render_as_outcrops_and_renew_without_resetting_one_time_loot() {
    use bevy::gltf::Gltf;

    // The generic gather/save/reload/renewal lifecycle is owned by
    // `gathered_tuber_plants_stay_gathered_across_a_save_and_return_on_their_own_schedule`;
    // this test keeps only the outcrop-scene and one-time-loot checks.
    let max_sleeps =
        usize::try_from(crate::trading::RESTOCK_DAYS).expect("renewal period fits in usize") * 4;
    let directory = std::env::temp_dir().join(format!(
        "plutonian-frost-crystal-test-{}",
        std::process::id()
    ));
    let mut app = playing_game();
    let world = app.world_mut();
    world.insert_resource(crate::save::SaveSlot::open(Some(directory.clone())));

    let seams: Vec<_> = placed_pickups(world)
        .into_iter()
        .filter(|(_, stack, _)| stack.item == ItemKind::FrostCrystal)
        .map(|(placement, _, _)| placement.id)
        .collect();
    assert!(
        !seams.is_empty(),
        "shipped world must place frost crystal seams"
    );
    let expected_seam_count = u32::try_from(seams.len()).expect("seam counts fit in u32");
    let one_time_id = crate::content::ContentId::new("core_trail_reinforced_helmet");

    let assert_seam_scenes = |world: &mut World| {
        let (pickup_scene, outcrop_scene) = {
            let assets = world.resource::<crate::loading::GameAssets>();
            let gltfs = world.resource::<Assets<Gltf>>();
            (
                crate::inventory::pickup_scene(assets, gltfs, ItemKind::FrostCrystal),
                gltfs
                    .get(&assets.outcrops[&ItemKind::FrostCrystal])
                    .expect("frost crystal outcrop glTF loaded")
                    .scenes[0]
                    .clone(),
            )
        };
        assert_ne!(
            pickup_scene, outcrop_scene,
            "frost crystal outcrop scene must differ from loose pickup scene"
        );
        let mut query =
            world.query::<(&PlacedPickup, &bevy::world_serialization::WorldAssetRoot)>();
        for id in &seams {
            let (_, root) = query
                .iter(world)
                .find(|(placed, _)| placed.id == *id)
                .unwrap_or_else(|| panic!("{id} must be spawned"));
            assert_eq!(
                root.0, outcrop_scene,
                "{id} must render with its outcrop scene"
            );
        }
    };
    assert_seam_scenes(world);

    for id in &seams {
        gather_pickup(&mut app, *id, 1.2);
    }
    gather_pickup(&mut app, one_time_id, 1.2);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::FrostCrystal),
        expected_seam_count
    );
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::ReinforcedHelmet),
        1
    );

    // Return to the tent bed and let alerted cave enemies drop combat so the
    // bed sleep can advance the day. (The checkpoint/reload persistence
    // phases are owned by the tuber renewal test.)
    place_player(&mut app, Vec3::new(9.45, 0.08, -3.55));
    step_until(&mut app, 300, |world| {
        *world.resource::<crate::combat::CombatState>() == crate::combat::CombatState::Clear
    });

    // Sleep once before the kill, so the seams come due a day before the
    // area's encounter renewal would: their return must leave the dead
    // worm dead and the one-time loot collected.
    save_at_checkpoint_bed(&mut app);
    let world = app.world_mut();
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
    while placed_pickups(app.world_mut())
        .into_iter()
        .all(|(placement, ..)| !seams.contains(&placement.id))
    {
        assert!(sleeps < max_sleeps, "frost crystal seams must renew");
        save_at_checkpoint_bed(&mut app);
        sleeps += 1;
    }
    assert_seam_scenes(app.world_mut());
    assert!(
        app.world().get::<Dead>(worm).is_some(),
        "pickup regrowth must not renew the disposable encounter"
    );
    let collected = &app.world().resource::<crate::content::CollectedPickups>().0;
    assert!(seams.iter().all(|id| !collected.contains(id)) && collected.contains(&one_time_id));
    assert!(
        placed_pickups(app.world_mut())
            .into_iter()
            .all(|(placement, ..)| placement.id != one_time_id)
    );
    gather_pickup(&mut app, seams[0], 1.2);
    assert_eq!(
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::FrostCrystal),
        expected_seam_count + 1
    );
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn authored_pickups_rest_on_walkable_ground() {
    let mut app = playing_game();
    // Only a fresh campaign can prove no loose loot is scattered: later frames may hold dropped items.
    let world = app.world_mut();
    let mut loose = world.query_filtered::<&Pickup, Without<PlacedPickup>>();
    let scattered: Vec<_> = loose.iter(world).copied().collect();
    assert!(
        scattered.is_empty(),
        "a fresh campaign must not scatter loose ground loot; \
         starting gear comes from the background and world pickups are authored, found {scattered:?}"
    );
    assert_authored_pickups_grounded(app.world_mut());
    super::use_portal(&mut app, AreaId::NivalisBasin, "trapper_pass_entrance");
    super::wait_for_transfer(&mut app, AreaId::TrapperRidge);
    assert_authored_pickups_grounded(app.world_mut());
}

/// Assert every pickup authored for the player's Area is spawned, grounded, and resting on
/// walkable terrain for its area.
///
/// This generalizes the South Basin shelf check for tuber plants to the
/// whole placement catalog. Reachability checks can reuse the grounded
/// positions this verifies instead of hand-picking heights.
///
/// Roof placement is not forbidden in general:
/// authoring a Nivalis Basin pickup above a roof grounds it on that roof,
/// and it passes here when the roof is the first surface below it
/// and is walkable for an actor (see `terrain::walkable_height`).
/// A steep roof whose normal is too sloped for actors fails that check.
/// The cavern, cellar, nest, abbey, and ridge checks below are floor bands,
/// so a roof inside those areas fails by design;
/// author such a pickup only after widening its area's band.
/// An interior pickup must instead be authored below any ceiling over it,
/// or its grounding probe starts inside the ceiling slab
/// and rests it on the ceiling's underside.
pub(super) fn assert_authored_pickups_grounded(world: &mut World) {
    use bevy::ecs::system::RunSystemOnce;

    let area = world.actor_data::<Player>().area;
    let authored: Vec<_> = world
        .resource::<Placements>()
        .pickups()
        .filter(|entry| entry.area == area)
        .map(|entry| entry.id)
        .collect();
    assert!(
        !authored.is_empty(),
        "the shipped catalog must author pickups in {area:?}"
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
        .run_system_once(
            move |spatial: SpatialQuery,
                  locations: Res<Locations>,
                  areas: Res<crate::content::Areas>| {
                for (placement, _, position) in &placed {
                    assert_pickup_grounded(&spatial, &locations, &areas, *placement, *position);
                }
            },
        )
        .expect("the authored pickup grounding probe must run");
}

pub(super) fn assert_pickup_grounded(
    spatial: &SpatialQuery,
    locations: &Locations,
    areas: &crate::content::Areas,
    placement: PlacedPickup,
    position: Vec3,
) {
    use crate::inventory::{PICKUP_GROUND_CLEARANCE_M, PICKUP_GROUND_PROBE_RANGE_M};

    const REST_TOLERANCE_M: f32 = 0.02;
    let id = placement.id;
    let origin = position + Vec3::Y;
    let filter = SpatialQueryFilter::default();
    let ground = spatial
        .cast_ray(
            origin,
            Dir3::NEG_Y,
            PICKUP_GROUND_PROBE_RANGE_M,
            true,
            &filter,
        )
        .unwrap_or_else(|| {
            panic!(
                "{id} must not float at its provisional height: \
                 no surface within probe range below grounded height {}",
                position.y
            )
        });
    assert!(
        (ground.distance - (1.0 + PICKUP_GROUND_CLEARANCE_M)).abs() < REST_TOLERANCE_M,
        "{id} must rest on the surface below it instead of floating \
         or being buried: ray distance {} from grounded height {}",
        ground.distance,
        position.y
    );
    let walkable = crate::terrain::walkable_height(
        spatial,
        &filter,
        origin,
        PICKUP_GROUND_PROBE_RANGE_M,
        PICKUP_GROUND_CLEARANCE_M,
    );
    assert!(
        walkable.is_some_and(|height| (height - position.y).abs() < REST_TOLERANCE_M),
        "{id} must sit on walkable terrain: walkable height {walkable:?} at grounded height {}",
        position.y
    );
    assert_pickup_on_area_ground(id, placement.area, position, locations, areas);
}

/// The grounded position must match the terrain its area is built from
/// where that terrain has a known elevation or a named locator:
/// the cavern chamber floor, the worm nest hollow, the Inn Cellar floors,
/// the abbey's pass-to-hall range, or the Trapper's camp floor.
/// The Old Relay's walkable levels and the rest of Nivalis Basin — the
/// outpost, where floors sit at several elevations (ice, decks, and
/// mattresses) — carry no band here, so the resting and walkable checks
/// in the caller are their area check.
fn assert_pickup_on_area_ground(
    id: crate::content::ContentId,
    area: AreaId,
    position: Vec3,
    locations: &Locations,
    areas: &crate::content::Areas,
) {
    // A grounded pickup outside a known floor band rests on a wall, roof, or fin.
    const FLOOR_TOLERANCE_M: f32 = 1.0;

    if area == AreaId::WormNest {
        let floor = crate::content::world_point(areas, AreaId::WormNest, Vec3::ZERO).y;
        assert!(
            (floor - FLOOR_TOLERANCE_M..=floor + FLOOR_TOLERANCE_M).contains(&position.y),
            "{id} must rest on the Worm Nest floor: grounded height {}",
            position.y
        );
    } else if area == AreaId::InnCellar {
        let origin = crate::content::world_point(areas, AreaId::InnCellar, Vec3::ZERO);
        assert!(
            (origin.y + crate::inn_cellar::LOWER_FLOOR_Y_LOCAL - FLOOR_TOLERANCE_M
                ..=origin.y + crate::inn_cellar::UPPER_FLOOR_Y_LOCAL + FLOOR_TOLERANCE_M)
                .contains(&position.y),
            "{id} must rest on an Inn Cellar floor: grounded height {}",
            position.y
        );
    } else if area == AreaId::ClaraAbbey {
        let pass_floor = crate::content::world_point(areas, AreaId::ClaraAbbey, Vec3::ZERO).y;
        let abbey_floor =
            crate::content::world_point(areas, AreaId::ClaraAbbey, crate::clara_abbey::HALL_LOCAL)
                .y;
        assert!(
            (pass_floor - FLOOR_TOLERANCE_M..=abbey_floor + FLOOR_TOLERANCE_M)
                .contains(&position.y),
            "{id} must rest between the pass and the abbey floor: grounded height {}",
            position.y
        );
    } else if area == AreaId::TrapperRidge {
        let camp_floor = crate::content::world_point(
            areas,
            AreaId::TrapperRidge,
            crate::trapper_ridge::CAMP_LOCAL,
        )
        .y;
        assert!(
            (camp_floor - FLOOR_TOLERANCE_M..=camp_floor + FLOOR_TOLERANCE_M).contains(&position.y),
            "{id} must rest on the Trapper's camp floor: grounded height {}",
            position.y
        );
    } else if area == AreaId::NivalisBasin {
        // The shelf elevation varies along the basin, hollow, and outpost, so the locator is the check.
        if locations.hud_label(areas, AreaId::NivalisBasin, position.to_array())
            == "HUSHCAP CAVERNS"
        {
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

fn gathered_day_of(app: &App, id: crate::content::ContentId) -> Option<u32> {
    app.world()
        .resource::<crate::save::RespawnClock>()
        .gathered_pickup_day(id)
}

pub(super) fn placed_count(app: &mut App, id: crate::content::ContentId) -> usize {
    placed_pickups(app.world_mut())
        .iter()
        .filter(|(placement, ..)| placement.id == id)
        .count()
}

/// Take the Clara pass to the abbey, plain-sleep at the guest bed until
/// `deadline`, and take the pass back to Nivalis Basin.
fn sleep_away_in_clara_abbey(app: &mut App, deadline: u32) {
    super::use_portal(app, AreaId::NivalisBasin, "clara_pass_entrance");
    super::wait_for_transfer(app, AreaId::ClaraAbbey);
    let arrival = crate::save::checkpoint_origin(
        app.world().resource::<crate::content::Areas>(),
        crate::content::ContentId::new("clara_abbey_bed"),
    )
    .expect("the guest bed is a checkpoint")
    .arrival;
    while app.world().resource::<crate::save::RespawnClock>().day() < deadline {
        sleep_through_menu(
            app,
            arrival,
            "Clara Abbey guest bed",
            SleepMenuChoice::Sleep,
        );
    }
    super::use_portal(app, AreaId::ClaraAbbey, "clara_pass_exit");
    super::wait_for_transfer(app, AreaId::NivalisBasin);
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
    gather_pickup(app, id, 1.2);
}

#[test]
fn bed_save_death_and_reload_restore_the_world() {
    let mut app = playing_game();
    let spawned_name = app
        .world()
        .actor_data::<crate::player::PlayerName>()
        .0
        .clone();
    assert!(
        crate::player::PlayerName::valid(&spawned_name),
        "a fresh playing_game session must spawn a valid player name"
    );
    assert_eq!(spawned_name, DEFAULT_PLAYER_NAME);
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
    assert_eq!(world.actor_data::<Player>().area, AreaId::NivalisBasin);
    assert!(world.get::<Dead>(world.player_entity()).is_none());
    let bed = tent_bed(world);
    world.write_message(SaveAtBed::new(bed));
    app.update();
    assert!(
        app.world().resource::<RunSave>().checkpoint().is_some(),
        "save notice: {:?}",
        app.world().resource::<crate::save::SaveNotice>().text
    );
    assert_eq!(
        app.world().resource::<crate::save::SaveNotice>().text,
        Some("Game saved.")
    );
    assert_eq!(app.world().resource::<crate::save::RespawnClock>().day(), 1);
    let old_player = app.world().player_entity();
    let world = app.world_mut();
    world.trigger(SelectConsumable(None));
    assert_eq!(world.actor_data::<EquippedConsumable>().kind(), None);
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(crate::content::ContentId::new("unlearned_recipe"));
    // Diverge from the checkpoint XP by a margin derived from the catalog
    // reward, so the restored assertion below stays meaningful under tuning.
    let rest_reward = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    world.set_player_data((
        AttributeRanks::default().with_rank(AttributeId::Vitality, 8),
        Experience(70 + rest_reward + 5),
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
            .add(ItemKind::Battery, 1, crate::content::test_items())
    );
    assert_eq!(
        world.resource_mut::<WeaponRackStorage>().withdraw(0),
        Some((ItemKind::FieldSpear, false))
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
        world.actor_data::<EquippedConsumable>().kind(),
        Some(ItemKind::HealingPotion)
    );
    assert_eq!(
        world
            .actor_data::<Inventory>()
            .count(ItemKind::HealingPotion),
        0
    );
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
    super::assert_resident(app.world_mut(), AreaId::NivalisBasin);
    super::use_portal(&mut app, AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(&mut app, AreaId::OldRelay);
    assert_reloaded_relay(app.world_mut());
    assert_eq!(
        super::relay::gate_passage(app.world_mut()),
        None,
        "restored gate must be clear"
    );
}

fn prepare_saved_state(app: &mut App) {
    let world = app.world_mut();
    let mut rack = world.resource_mut::<WeaponRackStorage>();
    assert!(rack.deposit(ItemKind::FieldSpear, false));
    assert!(rack.deposit(ItemKind::Trident, false));
    super::power_relay(world);
    super::use_portal(app, AreaId::NivalisBasin, "hatch");
    super::wait_for_transfer(app, AreaId::OldRelay);
    super::use_dungeon(app, DungeonTarget::Switch);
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
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("reported_archive_hushcap"),
        )
        .expect("shipped fact");
    world.resource_mut::<QuestJournal>().take_completion_xp();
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
    super::use_portal(app, AreaId::OldRelay, "exit");
    super::wait_for_transfer(app, AreaId::NivalisBasin);
    let start = campaign_site(app.world(), WorldSite::Start);
    outpost::place_player(app, start);
    let world = app.world_mut();
    world.set_player_data((
        AttributeRanks::default().with_rank(AttributeId::Vitality, 7),
        CharacterProgress {
            level: Level::new(3).expect("authored level is valid"),
            unspent: 6,
            skill_unspent: 1,
            granted_skill_points: 0,
        },
        Experience(70),
    ));
    world
        .actor_data_mut::<crate::crafting::KnownRecipes>()
        .learn(crate::content::ContentId::new("methane_pouch"));
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::RoachMeat,
        1,
        crate::content::test_items()
    ));
    assert!(world.actor_data_mut::<Inventory>().add(
        ItemKind::Mycelium,
        1,
        crate::content::test_items()
    ));
    let potion = ItemKind::HealingPotion;
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(potion, 1, crate::content::test_items())
    );
    world.trigger(SelectConsumable(Some(potion)));
    assert_eq!(
        world.actor_data::<EquippedConsumable>().kind(),
        Some(potion)
    );
    assert!(world.actor_data_mut::<Inventory>().remove(potion, 1));
    let chest = world
        .resource_mut::<ChestStorage>()
        .get_mut(ChestId::Lamp)
        .count(ItemKind::Battery);
    if chest == 0 {
        assert!(
            world
                .resource_mut::<ChestStorage>()
                .get_mut(ChestId::Lamp)
                .add(ItemKind::Battery, 1, crate::content::test_items())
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
            .distance(WorldLayout::Campaign.initial_spawn(&crate::content::test_areas()))
            < 0.04
    );
    assert_eq!(
        world
            .actor_data::<AttributeRanks>()
            .rank(AttributeId::Vitality),
        7
    );
    // Staged at 70 XP; the Sleep and Save checkpoint also records the
    // Rest Before the Relay completion XP staged by that bed save.
    let rest_reward = world
        .resource::<QuestJournal>()
        .completion_reward(REST_BEFORE_THE_RELAY)
        .expect("rest quest reward");
    assert_eq!(
        *world.actor_data::<Experience>(),
        Experience(70 + rest_reward)
    );
    assert_eq!(
        *world.actor_data::<CharacterProgress>(),
        CharacterProgress {
            level: Level::new(3).expect("authored level is valid"),
            unspent: 6,
            skill_unspent: 1,
            granted_skill_points: 0,
        }
    );
    let expected_health = world.actor_data::<AttributeRanks>().effects().health;
    assert_eq!(
        (
            world.actor_data::<Health>().current(),
            world.actor_data::<Health>().maximum()
        ),
        (expected_health, expected_health)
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
    assert!(!world.resource::<Hostility>().is_hostile(OUTPOST_GROUP));
    let quest = world.resource::<QuestJournal>();
    assert!(quest.is_complete(OLD_RELAY));
    assert!(quest.is_complete(REST_BEFORE_THE_RELAY));
    assert_eq!(
        quest.status(CONTAIN_THE_HUSHCAPS),
        Some(QuestStatus::Active)
    );
    assert!(quest.has_fact(crate::quest::FactId::new("reported_archive_hushcap")));
    assert!(!quest.has_occurred(QuestAction::AttackedNemi));
    assert!(world.resource::<DungeonProgress>().gate_open());
    assert_restored_encounters(world);
}

fn assert_restored_encounters(world: &mut World) {
    let guards: Vec<_> = world
        .query::<(Entity, &GuardPost, &Transform, &Health)>()
        .iter(world)
        .map(|(entity, post, pose, health)| (entity, *post, *pose, health.is_full()))
        .collect();
    assert_eq!(
        guards.len(),
        <GuardPost as strum::VariantArray>::VARIANTS.len()
    );
    let placements = world.resource::<Placements>();
    for (_, post, pose, is_full) in &guards {
        let home = guard_home(
            world.resource::<plutonian_game::content::Areas>(),
            placements.guard_post(*post),
        );
        assert!(*is_full, "restored guard must be at full health");
        assert!(pose.translation.xz().distance(home.translation.xz()) < 0.05);
        assert!(
            pose.translation
                .xz()
                .distance(campaign_site(world, WorldSite::Keeper).xz())
                >= 7.0
        );
        assert!(pose.rotation.angle_between(home.rotation).abs() < 0.01);
    }
    use bevy::ecs::system::RunSystemOnce;
    world
        .run_system_once(
            move |spatial: SpatialQuery,
                  children: Query<&Children>,
                  worn: Query<&crate::equipment::WornEquipment>| {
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
        .expect("restored guard posts and equipment must be ready to inspect");
}

fn assert_reloaded_relay(world: &mut World) {
    for id in ["relay_roach", "relay_archive_hushcap"] {
        let entity = encounter(
            world,
            EncounterId::Added(crate::content::ContentId::new(id)),
        );
        assert_eq!(
            world
                .get::<Health>(entity)
                .expect("encounter health")
                .current(),
            0.0
        );
        assert!(world.get::<Dead>(entity).is_some());
        assert!(world.get::<Collider>(entity).is_none());
        assert!(
            world
                .get::<CorpseLoot>(entity)
                .expect("encounter loot")
                .is_empty()
        );
    }
    assert!(world.resource::<DungeonProgress>().gate_open());
}

pub(super) fn assert_nest_hidden_from_nivalis(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    target: Vec3,
    id: crate::content::ContentId,
) {
    // Sample views across the settlement, including its north exit.
    let views = [
        Vec3::new(-14.0, -1.0, -5.0),
        Vec3::new(0.0, -1.0, -2.0),
        Vec3::new(16.0, -1.0, -8.0),
        Vec3::new(0.0, -0.8, -18.0),
        Vec3::new(20.0, -0.8, -18.0),
        Vec3::new(-16.0, -1.2, 10.0),
    ];
    assert_hidden_from(spatial, filter, &views, target, id);
}

/// Assert terrain screens `target` from the follow camera of a player standing at each view.
pub(super) fn assert_hidden_from(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    views: &[Vec3],
    target: Vec3,
    id: crate::content::ContentId,
) {
    for &ground in views {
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
        ranged::{Aiming, RangedCycle, RangedPhase},
        weapon::{Hand, WeaponStance},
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
    assert!(app.world_mut().actor_data_mut::<Inventory>().add(
        ItemKind::MethanePouch,
        4,
        crate::content::test_items()
    ));
    for _ in 0..4 {
        app.update();
    }

    let player = app.world().player_entity();
    let rig = PistolRigNodes::new(app.world_mut());
    let nodes = PistolNodes::from_world(app.world());

    // Hip-fire stays one-handed outside aim.
    trigger_mouse_click(&mut app, MouseButton::Left);
    assert!(app.world().get::<Aiming>(player).is_none());
    assert!(matches!(
        app.world().actor_data::<RangedCycle>().phase(Hand::Main),
        RangedPhase::Firing { .. }
    ));
    assert!(rig.is_playing(app.world(), nodes.main_fire));
    assert!(!rig.is_playing(app.world(), nodes.aimed_fire_main));
    assert!(rig.is_playing(app.world(), nodes.one_arm_idle));
    step_until(&mut app, 60, |world| {
        world.actor_data::<RangedCycle>().phase(Hand::Main) == RangedPhase::Idle
    });

    // Aiming switches a lone pistol to its two-handed aimed-fire node.
    app.world_mut()
        .actor_data_mut::<Equipment>()
        .set_loaded(EquipmentSlot::MainHand, true);
    hold_aim(&mut app, true);
    for _ in 0..4 {
        app.update();
    }
    assert!(app.world().get::<Aiming>(player).is_some());
    assert!(rig.is_playing(app.world(), nodes.main_aim));
    assert!(rig.is_playing(app.world(), nodes.both_arm_idle));
    trigger_mouse_click(&mut app, MouseButton::Left);
    assert!(rig.is_playing(app.world(), nodes.aimed_fire_main));
    assert!(!rig.is_playing(app.world(), nodes.main_fire));
    hold_aim(&mut app, false);
}

#[derive(Clone, Copy)]
struct PistolNodes {
    main_aim: AnimationNodeIndex,
    main_fire: AnimationNodeIndex,
    aimed_fire_main: AnimationNodeIndex,
    one_arm_idle: AnimationNodeIndex,
    both_arm_idle: AnimationNodeIndex,
}

impl PistolNodes {
    fn from_world(world: &World) -> Self {
        use crate::{
            player::{AnimationLibrary, Gait, PISTOL_MAIN_AIM_CLIP, PISTOL_MAIN_FIRE_CLIP},
            weapon::Hand,
        };
        let library = world.resource::<AnimationLibrary>();
        Self {
            main_aim: library.nodes[PISTOL_MAIN_AIM_CLIP],
            main_fire: library.nodes[PISTOL_MAIN_FIRE_CLIP],
            aimed_fire_main: library.pistol_aimed_fire_node(Hand::Main),
            one_arm_idle: library.pistol_gait_node(Hand::Main, Gait::Idle),
            both_arm_idle: library.both_arm_pistol_gait_node(Gait::Idle),
        }
    }
}

struct PistolRigNodes {
    anim_entity: Entity,
}

impl PistolRigNodes {
    fn new(world: &mut World) -> Self {
        let player = world.player_entity();
        let mut children = world.query::<&Children>();
        let anim_entity = children
            .query(world)
            .iter_descendants(player)
            .find(|&entity| world.get::<AnimationPlayer>(entity).is_some())
            .expect("player rig has an animation player");
        Self { anim_entity }
    }

    fn is_playing(&self, world: &World, node: AnimationNodeIndex) -> bool {
        world
            .get::<AnimationPlayer>(self.anim_entity)
            .expect("animation player")
            .is_playing_animation(node)
    }
}

pub(super) fn trigger_mouse_click(app: &mut App, button: MouseButton) {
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

pub(super) fn hold_aim(app: &mut App, pressed: bool) {
    let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
    if pressed {
        buttons.press(MouseButton::Right);
    } else {
        buttons.release(MouseButton::Right);
        buttons.clear_just_pressed(MouseButton::Right);
    }
}
