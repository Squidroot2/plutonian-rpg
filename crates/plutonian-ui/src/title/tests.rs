use super::{
    MenuAction, NameButton, NameEntry, TitlePlugin,
    creation::{CharacterCreation, CreationAction, CreationButton, Focus, Row, finished, step},
    picker::SavePicker,
    profession::{ProfessionAction, ProfessionPicker},
};
use crate::settings::SettingsMenu;
use bevy::{app::AppExit, asset::AssetPlugin, prelude::*, state::app::StatesPlugin};
use plutonian_game::content::ContentId;
use plutonian_game::{
    GameState,
    content::{AppearanceChoices, SurfaceRole, test_items},
    controls::{Binding, Control, KeybindSlot, Keybinds},
    inventory::{Inventory, ItemKind},
    player::PlayerWorldExt as _,
    player::{NewAppearance, PlayerAppearance},
    quest::QuestJournal,
    save::{
        CROSSING_INN_BED, RunSave, STARTING_TENT_BED, SaveSlot, Snapshot,
        test_support::{
            TestDirectory, bed_world, decoded_saves, interact_with, learn_recipe,
            record_unknown_fact, record_unknown_objective, set_save_modified, write_edited_save,
        },
    },
};
use std::{fs, path::Path};

/// A title or pause screen whose picker lists the saves in `dir`.
fn picker_app(dir: &Path, title: bool) -> App {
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
        .insert_resource(plutonian_game::content::test_areas())
        .insert_resource(plutonian_game::content::test_shops().clone())
        .insert_resource(plutonian_game::content::test_npcs())
        .insert_resource(plutonian_game::content::test_placements().clone())
        .insert_resource(plutonian_game::content::test_powers().clone())
        .insert_resource(plutonian_game::content::test_recipes().clone())
        .insert_resource(plutonian_game::content::test_skills().clone())
        .insert_resource(plutonian_game::content::test_quests().clone())
        .insert_resource(plutonian_game::content::test_facts().clone())
        .insert_resource(SaveSlot::open(Some(dir.to_owned())))
        .add_plugins(TitlePlugin {
            game_version: "0.0.0",
        });
    if title {
        app.world_mut()
            .insert_resource(plutonian_game::content::test_backgrounds().clone());
    }
    app.update();
    app
}

/// Open the save picker on the title or pause screen, optionally step
/// down to the older file, confirm with Menu Action, and return the
/// checkpoint the picker loaded.
fn picker_loaded_checkpoint(dir: &Path, title: bool, older: bool) -> Snapshot {
    let mut app = picker_app(dir, title);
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

fn type_key(app: &mut App, window: Entity, key_code: KeyCode, text: &str, repeat: bool) {
    app.world_mut()
        .write_message(bevy::input::keyboard::KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Character(text.into()),
            state: bevy::input::ButtonState::Pressed,
            text: Some(text.into()),
            repeat,
            window,
        });
    app.update();
}

/// Confirm character creation with Menu Action's E primary and keep E
/// held as the name prompt opens: neither that press nor its auto-repeat
/// may type into the prompt or submit it.
fn confirm_creation_holding_e(app: &mut App, window: Entity) {
    assert!(app.world().resource::<CharacterCreation>().is_open());
    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
    keys.reset_all();
    // Menu Up from the first row lands on Confirm.
    keys.press(KeyCode::ArrowUp);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    type_key(app, window, KeyCode::KeyE, "e", false);
    for _ in 0..3 {
        type_key(app, window, KeyCode::KeyE, "e", true);
    }
    let entry = app.world().resource::<NameEntry>();
    assert!(!app.world().resource::<CharacterCreation>().is_open());
    assert!(entry.is_open(), "confirming creation asks the name");
    assert_eq!(entry.text(), "", "the confirming key types nothing");
    assert!(
        app.world()
            .resource::<plutonian_game::player::NewPlayerName>()
            .0
            .is_empty()
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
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
    confirm_creation_holding_e(app, window);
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
fn a_save_with_unresolved_journal_keys_is_rejected_without_replacing_the_run() {
    type Edit = fn(&mut Snapshot);
    let cases: [(&str, Edit); 2] = [
        ("retired_fact", |save| {
            record_unknown_fact(save, "retired_fact");
        }),
        ("retired_step", |save| {
            record_unknown_objective(save, plutonian_game::quest::LAST_LIGHT, "retired_step");
        }),
    ];
    for (key, edit) in cases {
        for title in [true, false] {
            let screen = if title {
                GameState::Title
            } else {
                GameState::Paused
            };
            let dir = TestDirectory::new();
            let (mut world, bed, _, _) = bed_world(dir.path());
            interact_with(&mut world, bed);
            let good = dir.path();
            let bad = dir.0.join("unresolved.save");
            write_edited_save(&good, &bad, edit);
            set_save_modified(&good, 200);
            set_save_modified(&bad, 100);

            let mut app = picker_app(&dir.0, title);
            if !title {
                // A paused run is playing checkpoint A.
                choose_save(&mut app, 0);
                app.world_mut()
                    .resource_mut::<NextState<GameState>>()
                    .set(screen);
                app.update();
            }
            let before = app
                .world()
                .resource::<RunSave>()
                .checkpoint()
                .map(std::ptr::from_ref);
            assert_eq!(before.is_some(), !title);

            choose_save(&mut app, 1);
            app.update();

            let world = app.world();
            assert_eq!(*world.resource::<State<GameState>>().get(), screen);
            assert!(world.resource::<SavePicker>().is_open(), "{key}");
            let slot = world.resource::<SaveSlot>();
            let error = slot.error().expect("the picker explains the rejection");
            assert!(error.contains(key), "{key}: {error}");
            assert_eq!(slot.active_path(), (!title).then_some(good.as_path()));
            assert_eq!(
                world
                    .resource::<RunSave>()
                    .checkpoint()
                    .map(std::ptr::from_ref),
                before,
                "{key}: death still restores the checkpoint it did before"
            );
        }
    }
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

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
        .init_asset::<Image>()
        .init_state::<GameState>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<plutonian_game::controls::Keybinds>()
        .init_resource::<SettingsMenu>()
        .init_resource::<RunSave>()
        .insert_resource(test_items().clone())
        .insert_resource(plutonian_game::content::test_areas())
        .insert_resource(plutonian_game::content::test_shops().clone())
        .insert_resource(plutonian_game::content::test_npcs())
        .insert_resource(plutonian_game::content::test_placements().clone())
        .insert_resource(plutonian_game::content::test_powers().clone())
        .insert_resource(plutonian_game::content::test_recipes().clone())
        .insert_resource(plutonian_game::content::test_skills().clone())
        .insert_resource(plutonian_game::content::test_quests().clone())
        .insert_resource(plutonian_game::content::test_facts().clone())
        .insert_resource(plutonian_game::content::test_backgrounds().clone())
        .insert_resource(SaveSlot::open(Some(dir.0.clone())))
        .add_plugins(TitlePlugin {
            game_version: "0.0.0",
        });
    app.update();

    // Each way of choosing Load Game opens the same picker.
    for control in [Some(KeyCode::KeyS), None] {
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
        assert_eq!(save.inventory().count(ItemKind::Battery), 3);

        let world = app.world_mut();
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.update();
    assert!(app.world().resource::<RunSave>().checkpoint().is_some());
    assert!(app.world().resource::<SaveSlot>().available());
    submit_name_then_confirm_profession(&mut app);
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

    let inn_bed = plutonian_game::save::test_support::spawn_owned_checkpoint_bed(
        &mut world,
        plutonian_game::world::AreaId::NivalisBasin,
        CROSSING_INN_BED,
    );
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
    assert_eq!(newer.checkpoint_bed(), CROSSING_INN_BED);
    assert_eq!(newer.inventory().count(ItemKind::Battery), 0);
    assert!(newer.inventory().count(ItemKind::Scrap) >= 2);

    // The title picker steps down to the older file: the tent checkpoint.
    let older = picker_loaded_checkpoint(&dir.0, true, true);
    assert_eq!(older.checkpoint_bed(), STARTING_TENT_BED);
    assert_eq!(older.inventory().count(ItemKind::Battery), 3);
    assert_eq!(older.inventory().count(ItemKind::Scrap), 0);
}

/// Open the picker, highlight the row `index`, and press Menu Action.
fn choose_save(app: &mut App, index: usize) {
    app.world_mut().resource_mut::<SavePicker>().open();
    app.update();
    for _ in 0..index {
        tap(app, KeyCode::ArrowDown);
        app.update();
    }
    tap(app, KeyCode::Enter);
    app.update();
}

#[test]
fn pickers_decode_only_the_chosen_save_and_keep_the_active_one_on_failure() {
    for title in [true, false] {
        let screen = if title {
            GameState::Title
        } else {
            GameState::Paused
        };
        let dir = TestDirectory::new();
        let (mut world, bed, _, _) = bed_world(dir.path());
        interact_with(&mut world, bed);
        let second = dir.path();
        set_save_modified(&second, 100);
        interact_with(&mut world, bed);
        let first = dir.path();
        set_save_modified(&first, 200);
        let valid = fs::read(&second).expect("read a bed save");

        let mut app = picker_app(&dir.0, title);
        assert!(decoded_saves(&dir.0).is_empty(), "listing decodes nothing");
        choose_save(&mut app, 0);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(screen);
        app.update();
        choose_save(&mut app, 1);
        assert_eq!(decoded_saves(&dir.0), [first.clone(), second.clone()]);

        // Make `first` the active save again, then fail on a third one.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(screen);
        app.update();
        choose_save(&mut app, 0);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(screen);
        app.update();
        let staged = dir.0.join("unresolved.staged");
        write_edited_save(&first, &staged, |snapshot| {
            learn_recipe(snapshot, ContentId::new("removed_recipe"));
        });
        let unresolved = fs::read(&staged).expect("read the unresolved save");

        // Byte 8 starts the header day and byte 20 the header name.
        let edited = |at: usize| {
            let mut bytes = valid.clone();
            bytes[at] ^= 1;
            bytes
        };
        let mut garbled = valid.clone();
        garbled[128..].fill(0xFF);
        let third = dir.0.join("third.save");
        // (label, bytes when listed, bytes when chosen, expected error)
        let cases = [
            ("missing file", valid.clone(), None, "missing"),
            (
                "changed preview",
                valid.clone(),
                Some(edited(10)),
                "changed",
            ),
            ("malformed body", garbled.clone(), Some(garbled), ""),
            (
                "day mismatch",
                edited(10),
                Some(edited(10)),
                "does not match",
            ),
            (
                "name mismatch",
                edited(22),
                Some(edited(22)),
                "does not match",
            ),
            (
                "rejected reference",
                unresolved.clone(),
                Some(unresolved),
                "removed_recipe",
            ),
        ];
        for (label, listed, chosen, expected) in cases {
            fs::write(&third, listed).expect("write the third save");
            set_save_modified(&third, 300);
            app.world_mut().resource_mut::<SaveSlot>().refresh();
            match chosen {
                Some(bytes) => fs::write(&third, bytes).expect("rewrite the third save"),
                None => fs::remove_file(&third).expect("remove the third save"),
            }
            let before: *const Snapshot = app
                .world()
                .resource::<RunSave>()
                .checkpoint()
                .expect("active checkpoint");
            choose_save(&mut app, 0);
            let world = app.world();
            let slot = world.resource::<SaveSlot>();
            let error = slot.error().expect("load error");
            assert!(error.contains(expected), "{label}: {error}");
            assert_eq!(slot.active_path(), Some(first.as_path()), "{label}");
            let after = world.resource::<RunSave>().checkpoint().expect("retained");
            assert!(std::ptr::eq(before, after), "{label}");
            assert_eq!(
                *world.resource::<State<GameState>>().get(),
                screen,
                "{label}"
            );
            assert!(world.resource::<SavePicker>().is_open(), "{label}");
        }
    }
}

/// The button on the highlighted picker row.
fn highlighted_row(app: &mut App) -> Entity {
    let world = app.world_mut();
    world
        .query::<(&Text, &Visibility, &ChildOf)>()
        .iter(world)
        .find_map(|(text, visibility, parent)| {
            (text.0 == "›" && *visibility != Visibility::Hidden).then_some(parent.parent())
        })
        .expect("a highlighted save")
}

#[test]
fn a_load_follows_the_highlighted_file_not_its_row() {
    let dir = TestDirectory::new();
    let (mut world, bed, _, _) = bed_world(dir.path());
    // Two saves whose rows read the same.
    for _ in 0..2 {
        interact_with(&mut world, bed);
        set_save_modified(&dir.path(), 100);
    }
    let mut app = picker_app(&dir.0, true);
    app.world_mut().resource_mut::<SavePicker>().open();
    app.update();
    tap(&mut app, KeyCode::ArrowDown);
    let target = app.world().resource::<SaveSlot>().entries[1].path.clone();

    // The file leaves the list while its load is queued.
    let row = highlighted_row(&mut app);
    app.world_mut()
        .trigger(plutonian_game::interaction::pointer_click(row));
    app.world_mut()
        .resource_mut::<SaveSlot>()
        .entries
        .retain(|entry| entry.path != target);
    app.update();
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());
    assert!(decoded_saves(&dir.0).is_empty());

    app.world_mut().resource_mut::<SaveSlot>().refresh();
    app.update();
    let highlighted = app.world().resource::<SaveSlot>().entries[0].path.clone();
    app.world_mut().resource_mut::<SaveSlot>().entries.reverse();
    app.update();
    tap(&mut app, KeyCode::Enter);
    assert_eq!(
        app.world().resource::<SaveSlot>().active_path(),
        Some(highlighted.as_path())
    );
}

/// A title screen with the catalogs the whole new-game flow reads.
fn new_game_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
        .init_asset::<Image>()
        .insert_state(GameState::Title)
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<plutonian_game::controls::Keybinds>()
        .init_resource::<SettingsMenu>()
        .init_resource::<RunSave>()
        .insert_resource(test_items().clone())
        .insert_resource(plutonian_game::content::test_areas())
        .insert_resource(plutonian_game::content::test_shops().clone())
        .insert_resource(plutonian_game::content::test_npcs())
        .insert_resource(plutonian_game::content::test_powers().clone())
        .insert_resource(plutonian_game::content::test_backgrounds().clone())
        .insert_resource(SaveSlot::open(None))
        .add_plugins(TitlePlugin {
            game_version: "0.0.0",
        });
    app.update();
    app
}

/// Press and release one key between frames, as the menus read it.
fn tap(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
}

fn send_text(app: &mut App, key_code: KeyCode, logical_key: bevy::input::keyboard::Key) {
    let text = match &logical_key {
        bevy::input::keyboard::Key::Character(text) => Some(text.clone()),
        _ => None,
    };
    app.world_mut()
        .write_message(bevy::input::keyboard::KeyboardInput {
            key_code,
            logical_key,
            state: bevy::input::ButtonState::Pressed,
            text,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    app.update();
}

fn type_name(app: &mut App, name: &str) {
    send_text(
        app,
        KeyCode::KeyR,
        bevy::input::keyboard::Key::Character(name.into()),
    );
}

fn new_appearance(app: &App) -> PlayerAppearance {
    app.world().resource::<NewAppearance>().0.clone()
}

fn creation(app: &App) -> &CharacterCreation {
    app.world().resource::<CharacterCreation>()
}

/// Every step back keeps what its own step chose; only the title menu
/// forgets, so the next Start Game begins neutral and nameless.
#[test]
fn backing_out_from_profession_keeps_each_step_until_the_title_resets_them() {
    let mut app = new_game_app();
    tap(&mut app, KeyCode::Enter);
    assert!(
        creation(&app).is_open(),
        "Start Game opens character creation"
    );
    // Taller, then the next build, then the next skin colour.
    tap(&mut app, KeyCode::ArrowRight);
    tap(&mut app, KeyCode::ArrowDown);
    tap(&mut app, KeyCode::ArrowRight);
    tap(&mut app, KeyCode::ArrowDown);
    tap(&mut app, KeyCode::ArrowRight);
    let draft = creation(&app).draft().clone();
    let mut expected = AppearanceChoices::default();
    for row in [Row::Height, Row::Build, Row::Colour(SurfaceRole::Skin)] {
        step(&mut expected, row, 1);
    }
    assert_eq!(draft, expected, "each change lands on its own row");
    for _ in 0..3 {
        tap(&mut app, KeyCode::ArrowUp);
    }
    assert_eq!(
        creation(&app).focus(),
        Focus::Button(CreationButton::Confirm)
    );
    tap(&mut app, KeyCode::Enter);
    let chosen = PlayerAppearance::new(finished(&draft)).expect("a valid look");
    assert_eq!(new_appearance(&app), chosen, "confirming writes the look");
    type_name(&mut app, "Rowan");
    send_text(&mut app, KeyCode::Enter, bevy::input::keyboard::Key::Enter);
    assert!(app.world().resource::<ProfessionPicker>().is_open());

    // Profession → name: the typed name is still there,
    // and the held Escape does not also leave the prompt it opened.
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    send_text(
        &mut app,
        KeyCode::Escape,
        bevy::input::keyboard::Key::Escape,
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    let entry = app.world().resource::<NameEntry>();
    assert!(entry.is_open() && entry.text() == "Rowan");
    // Name → appearance: the look is still there, and so is the name.
    send_text(
        &mut app,
        KeyCode::Escape,
        bevy::input::keyboard::Key::Escape,
    );
    assert!(creation(&app).is_open());
    assert_eq!(creation(&app).draft(), &draft);
    assert_eq!(app.world().resource::<NameEntry>().text(), "Rowan");
    // Forward again keeps both.
    tap(&mut app, KeyCode::ArrowUp);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(app.world().resource::<NameEntry>().text(), "Rowan");
    send_text(
        &mut app,
        KeyCode::Escape,
        bevy::input::keyboard::Key::Escape,
    );
    // Appearance → title menu, then Start Game begins anew.
    tap(&mut app, KeyCode::Escape);
    assert!(!creation(&app).is_open());
    assert!(!app.world().resource::<NameEntry>().is_open());
    tap(&mut app, KeyCode::Enter);
    assert!(creation(&app).is_open());
    assert_eq!(creation(&app).draft(), &AppearanceChoices::default());
    tap(&mut app, KeyCode::ArrowUp);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(app.world().resource::<NameEntry>().text(), "");
    assert_eq!(
        new_appearance(&app),
        PlayerAppearance::default(),
        "accepting the defaults gives the neutral player"
    );
}

fn control(app: &mut App, wanted: CreationAction) -> Entity {
    let world = app.world_mut();
    world
        .query::<(Entity, &CreationAction)>()
        .iter(world)
        .find_map(|(entity, action)| (*action == wanted).then_some(entity))
        .unwrap_or_else(|| panic!("the screen offers {wanted:?}"))
}

fn click(app: &mut App, entity: Entity) {
    app.world_mut()
        .trigger(plutonian_game::interaction::pointer_click(entity));
    app.update();
}

fn click_action(app: &mut App, action: CreationAction) {
    let entity = control(app, action);
    click(app, entity);
}

fn find<C: Component + PartialEq>(app: &mut App, wanted: &C) -> Entity {
    let world = app.world_mut();
    world
        .query::<(Entity, &C)>()
        .iter(world)
        .find_map(|(entity, component)| (component == wanted).then_some(entity))
        .expect("the control exists")
}

/// The title buttons stay under the new-game screens; a click that still
/// reaches one must not restart, open a sibling, or quit.
fn assert_covered_title_buttons_do_nothing(app: &mut App) {
    let name_open = app.world().resource::<NameEntry>().is_open();
    for action in [MenuAction::Start, MenuAction::Settings, MenuAction::Quit] {
        let button = find(app, &action);
        click(app, button);
    }
    assert_eq!(app.world().resource::<NameEntry>().is_open(), name_open);
    assert!(!creation(app).is_open());
    assert!(!app.world().resource::<SettingsMenu>().is_open());
    assert!(app.world().resource::<Messages<AppExit>>().is_empty());
}

#[test]
fn a_new_game_completes_with_the_mouse_apart_from_typing_the_name() {
    let mut app = new_game_app();
    // A letter bound to Menu Action must still type into the name.
    app.world_mut()
        .resource_mut::<Keybinds>()
        .assign(
            Control::MenuAction,
            KeybindSlot::Primary,
            Binding::Key(KeyCode::KeyR),
        )
        .expect("unused menu key");
    let start = find(&mut app, &MenuAction::Start);
    // Settings and the save picker each cover the title, then give it back.
    app.world_mut().resource_mut::<SettingsMenu>().open();
    click(&mut app, start);
    assert!(!creation(&app).is_open());
    app.insert_resource(SettingsMenu::default());
    app.world_mut().resource_mut::<SavePicker>().open();
    click(&mut app, start);
    assert!(!creation(&app).is_open());
    app.insert_resource(SavePicker::default());
    click(&mut app, start);
    assert!(creation(&app).is_open(), "the title is usable again");
    // A covered screen ignores its own controls too.
    app.world_mut().resource_mut::<SettingsMenu>().open();
    click_action(&mut app, CreationAction::Step(Row::Height, 1));
    assert_eq!(creation(&app).draft(), &AppearanceChoices::default());
    app.insert_resource(SettingsMenu::default());
    let growth_colour = CreationAction::Paint(SurfaceRole::Growth, 1);
    click_action(&mut app, growth_colour);
    assert_eq!(
        creation(&app).draft(),
        &AppearanceChoices::default(),
        "a growth colour is unavailable without a growth"
    );
    let mut expected = AppearanceChoices::default();
    for (action, apply) in [
        (CreationAction::Step(Row::Height, -1), Row::Height),
        (CreationAction::Step(Row::Growth, 1), Row::Growth),
        (CreationAction::Step(Row::Marking, -1), Row::Marking),
    ] {
        click_action(&mut app, action);
        let CreationAction::Step(_, direction) = action else {
            unreachable!("only steps are listed")
        };
        step(&mut expected, apply, direction);
    }
    for (role, index) in [(SurfaceRole::Cloak, 3), (SurfaceRole::Growth, 1)] {
        click_action(&mut app, CreationAction::Paint(role, index));
        expected.paint(role, &role.swatches()[index]);
    }
    assert_eq!(creation(&app).draft(), &expected);
    click_action(&mut app, CreationAction::Press(CreationButton::Confirm));
    assert_covered_title_buttons_do_nothing(&mut app);
    type_name(&mut app, "Rowan");
    let next = find(&mut app, &NameButton::Continue);
    click(&mut app, next);
    assert!(app.world().resource::<ProfessionPicker>().is_open());
    // The hidden name prompt's button is stale here.
    let back = find(&mut app, &NameButton::Back);
    click(&mut app, back);
    assert!(!creation(&app).is_open());
    assert_covered_title_buttons_do_nothing(&mut app);
    let card = {
        let world = app.world_mut();
        world
            .query::<(Entity, &ProfessionAction)>()
            .iter(world)
            .find_map(|(entity, action)| {
                matches!(action, ProfessionAction::Confirm(0)).then_some(entity)
            })
            .expect("a profession card")
    };
    click(&mut app, card);
    assert!(matches!(
        *app.world().resource::<NextState<GameState>>(),
        NextState::Pending(GameState::Loading)
    ));
    assert_eq!(
        new_appearance(&app),
        PlayerAppearance::new(expected).expect("a valid look")
    );
    assert_eq!(
        app.world()
            .resource::<plutonian_game::player::NewPlayerName>()
            .0,
        "Rowan"
    );
}
