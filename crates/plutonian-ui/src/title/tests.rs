use super::{TitlePlugin, picker::SavePicker, profession::ProfessionPicker};
use crate::settings::SettingsMenu;
use bevy::{asset::AssetPlugin, prelude::*, state::app::StatesPlugin};
use plutonian_game::{
    GameState,
    content::test_items,
    inventory::{Inventory, ItemKind},
    player::PlayerWorldExt as _,
    quest::QuestJournal,
    save::{
        CROSSING_INN_BED, CheckpointBed, RunSave, STARTING_TENT_BED, SaveSlot, Snapshot,
        test_support::{TestDirectory, bed_world, interact_with, set_save_modified},
    },
};
use std::path::Path;

/// Open the save picker on the title or pause screen, optionally step
/// down to the older file, confirm with Menu Action, and return the
/// checkpoint the picker loaded.
fn picker_loaded_checkpoint(dir: &Path, title: bool, older: bool) -> Snapshot {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
        .init_asset::<Image>()
        .insert_state(if title {
            GameState::Title
        } else {
            GameState::Paused
        })
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<plutonian_game::controls::Keybinds>()
        .init_resource::<SettingsMenu>()
        .init_resource::<RunSave>()
        .insert_resource(test_items().clone())
        .insert_resource(plutonian_game::content::test_placements().clone())
        .insert_resource(plutonian_game::content::test_powers().clone())
        .insert_resource(plutonian_game::content::test_recipes().clone())
        .insert_resource(plutonian_game::content::test_skills().clone())
        .insert_resource(SaveSlot::open(Some(dir.to_owned())))
        .add_plugins(TitlePlugin {
            game_version: "0.0.0",
        });
    if title {
        app.world_mut()
            .insert_resource(plutonian_game::content::test_backgrounds().clone());
    }
    app.update();
    app.world_mut().resource_mut::<SavePicker>().open();
    app.update();
    if older {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowDown);
        app.update();
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Loading,
        "the picker must load the selected save"
    );
    app.world()
        .resource::<RunSave>()
        .checkpoint()
        .expect("picker loaded checkpoint")
        .clone()
}

/// Type a name on the title screen, then confirm the profession question.
/// The fresh run starts on confirmation, clearing any loaded checkpoint.
/// Menu Action's Enter secondary is cleared first,
/// as in a stored config from before that default existed,
/// so the name is pinned to plain Enter confirmation,
/// independent of the bindings (E must stay typable);
/// the profession question after it still confirms via Menu Action.
fn submit_name_then_confirm_profession(app: &mut App) {
    app.world_mut()
        .resource_mut::<plutonian_game::controls::Keybinds>()
        .clear_slot(
            plutonian_game::controls::Control::MenuAction,
            plutonian_game::controls::KeybindSlot::Secondary,
        );
    let window = app.world_mut().spawn_empty().id();
    let over_limit = "a".repeat(plutonian_game::player::MAX_PLAYER_NAME_CHARS + 1);
    for (key_code, logical_key, text) in [
        (KeyCode::Enter, bevy::input::keyboard::Key::Enter, None),
        (
            KeyCode::KeyI,
            bevy::input::keyboard::Key::Character("invalid!".into()),
            Some("invalid!".into()),
        ),
        (
            KeyCode::KeyA,
            bevy::input::keyboard::Key::Character(over_limit.clone().into()),
            Some(over_limit.into()),
        ),
        (KeyCode::Enter, bevy::input::keyboard::Key::Enter, None),
    ] {
        app.world_mut()
            .write_message(bevy::input::keyboard::KeyboardInput {
                key_code,
                logical_key,
                state: bevy::input::ButtonState::Pressed,
                text,
                repeat: false,
                window,
            });
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Title
        );
        assert!(
            app.world()
                .resource::<plutonian_game::player::NewPlayerName>()
                .0
                .is_empty()
        );
    }
    for (key_code, logical_key, text) in [
        (
            KeyCode::KeyN,
            bevy::input::keyboard::Key::Character("New Name".into()),
            Some("New Name".into()),
        ),
        (KeyCode::Enter, bevy::input::keyboard::Key::Enter, None),
    ] {
        app.world_mut()
            .write_message(bevy::input::keyboard::KeyboardInput {
                key_code,
                logical_key,
                state: bevy::input::ButtonState::Pressed,
                text,
                repeat: false,
                window,
            });
        app.update();
    }
    assert!(app.world().resource::<ProfessionPicker>().is_open());
    assert!(app.world().resource::<RunSave>().checkpoint().is_some());
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Loading
    );
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());
    assert_eq!(
        app.world()
            .resource::<plutonian_game::player::NewPlayerName>()
            .0,
        "New Name"
    );
    assert!(
        app.world()
            .resource::<plutonian_game::player::NewBackground>()
            .0
            .is_some()
    );
}

#[test]
fn title_mouse_and_keyboard_load_a_saved_run_and_start_leaves_the_slot_intact() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 3, test_items())
    );
    interact_with(&mut world, bed);

    let mut app_to_start = None;
    for control in [Some(KeyCode::KeyS), None] {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Image>()
            .init_state::<GameState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<plutonian_game::controls::Keybinds>()
            .init_resource::<SettingsMenu>()
            .init_resource::<RunSave>()
            .insert_resource(test_items().clone())
            .insert_resource(plutonian_game::content::test_placements().clone())
            .insert_resource(plutonian_game::content::test_powers().clone())
            .insert_resource(plutonian_game::content::test_recipes().clone())
            .insert_resource(plutonian_game::content::test_skills().clone())
            .insert_resource(plutonian_game::content::test_backgrounds().clone())
            .insert_resource(SaveSlot::open(Some(dir.0.clone())))
            .add_plugins(TitlePlugin {
                game_version: "0.0.0",
            });
        app.update();

        let world = app.world_mut();
        if let Some(key) = control {
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.press(key);
            keys.press(KeyCode::Enter);
        } else {
            let mut query = world.query::<(&Text, &ChildOf)>();
            let load = query
                .iter(world)
                .find_map(|(text, parent)| {
                    (text.as_str() == "Load Game").then_some(parent.parent())
                })
                .expect("load button exists");
            world.trigger(plutonian_game::interaction::pointer_click(load));
        }
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<GameState>>().get(),
            GameState::Loading
        );
        let save = app
            .world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("loaded checkpoint");
        assert_eq!(save.inventory.count(ItemKind::Battery), 3);

        let world = app.world_mut();
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        assert!(app.world().resource::<RunSave>().checkpoint().is_some());
        assert!(app.world().resource::<SaveSlot>().available());
        app_to_start = Some(app);
    }
    submit_name_then_confirm_profession(
        app_to_start
            .as_mut()
            .expect("a title app from the load loop"),
    );
}

#[test]
fn title_and_pause_pickers_load_older_and_newer_files_at_their_own_beds() {
    let dir = TestDirectory::new();
    let (mut world, tent_bed, _, _) = bed_world(dir.path());
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Battery, 3, test_items())
    );
    interact_with(&mut world, tent_bed);
    let tent_path = dir.path();
    set_save_modified(&tent_path, 100);

    let inn_bed = world.spawn(CheckpointBed(CROSSING_INN_BED)).id();
    // The inn bed refuses sleep until the stores hand-in completes;
    // stage that completion so this picker test saves at the inn.
    world
        .resource_mut::<QuestJournal>()
        .complete_inn_infestation();
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .remove(ItemKind::Battery, 3)
    );
    assert!(
        world
            .actor_data_mut::<Inventory>()
            .add(ItemKind::Scrap, 2, test_items())
    );
    interact_with(&mut world, inn_bed);
    let inn_path = dir.path();
    set_save_modified(&inn_path, 200);
    assert_ne!(tent_path, inn_path);

    // The pause picker opens on the newest file: the inn checkpoint.
    let newer = picker_loaded_checkpoint(&dir.0, false, false);
    assert_eq!(newer.checkpoint_bed, CROSSING_INN_BED);
    assert_eq!(newer.inventory.count(ItemKind::Battery), 0);
    assert!(newer.inventory.count(ItemKind::Scrap) >= 2);

    // The title picker steps down to the older file: the tent checkpoint.
    let older = picker_loaded_checkpoint(&dir.0, true, true);
    assert_eq!(older.checkpoint_bed, STARTING_TENT_BED);
    assert_eq!(older.inventory.count(ItemKind::Battery), 3);
    assert_eq!(older.inventory.count(ItemKind::Scrap), 0);
}
