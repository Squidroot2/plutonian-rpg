use super::{
    hud,
    plugin::{configuration, register_systems},
};
use crate::{GameState, player::MovementTuning, ui::menu_ui::PlayerMenu};
use crate::{
    attributes::{AttributeId, AttributeRanks, MAX_RANK},
    combat::{Dead, Health, Hit},
    content::ItemKind,
    headless::playing_game,
    headless_harness::tap_key,
    inventory::Inventory,
    player::{CharacterProgress, Player, PlayerWorldExt, Stamina},
    travel::TravelCandidate,
};
use bevy::prelude::*;
use bevy_console::PrintConsoleLine;
use bevy_console::{ConsoleCommandEntered, ConsoleOpen};

fn paused() -> App {
    let mut app = playing_game();
    app.insert_resource(configuration())
        .init_resource::<ConsoleOpen>()
        .add_message::<ConsoleCommandEntered>()
        .add_message::<PrintConsoleLine>();
    register_systems(&mut app);
    tap_key(&mut app, KeyCode::Backquote, "`");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Console
    );
    app
}

fn submit(app: &mut App, line: &str) {
    let mut words = line.split_whitespace();
    app.world_mut().write_message(ConsoleCommandEntered {
        command_name: words.next().expect("command").into(),
        args: words.map(String::from).collect(),
    });
    app.update();
}

#[test]
fn console_isolates_shortcuts_and_only_grants_valid_items_while_paused() {
    let mut app = paused();
    let count = |app: &App, id| app.world().actor_data::<Inventory>().count(id);
    let before = count(&app, ItemKind::Scrap);
    let position = app.world().actor_data::<Transform>().translation;
    tap_key(&mut app, KeyCode::KeyW, "w");
    tap_key(&mut app, KeyCode::Tab, "\t");
    assert!(!app.world().resource::<PlayerMenu>().is_open());
    assert_eq!(app.world().actor_data::<Transform>().translation, position);

    for line in [
        "give",
        "give unknown_item",
        "give scrap 2",
        "give scrap",
        "give beacon_core",
        "give beacon_core",
    ] {
        submit(&mut app, line);
    }
    assert_eq!(count(&app, ItemKind::BeaconCore), 1);
    tap_key(&mut app, KeyCode::Escape, "");
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
    assert_eq!(count(&app, ItemKind::Scrap), before + 1);
}

#[test]
fn direct_ranks_respect_save_bounds_and_do_not_spend_progress() {
    let mut app = paused();
    let progress = *app.world().actor_data::<CharacterProgress>();
    submit(&mut app, &format!("attribute strength {MAX_RANK}"));
    for value in ["0", "101", "256", "bad"] {
        submit(&mut app, &format!("attribute strength {value}"));
    }
    assert_eq!(
        app.world()
            .actor_data::<AttributeRanks>()
            .rank(AttributeId::Strength),
        MAX_RANK
    );
    assert_eq!(app.world().actor_data::<CharacterProgress>(), &progress);
}

#[test]
fn trial_changes_preserve_balance_and_watches_survive_resuming() {
    let mut app = paused();
    submit(&mut app, "attribute endurance 50");
    let before = app.world().actor_data::<Stamina>().current();
    submit(&mut app, "movement.preset efficiency");
    let stamina = app.world().actor_data::<Stamina>();
    let preset = TravelCandidate::reference_endurance_efficiency();
    assert_eq!(stamina.maximum(), preset.stamina_pool(50));
    assert_eq!(stamina.current(), before);
    submit(&mut app, "movement.set run +");
    submit(&mut app, "movement.set drain 0");
    submit(&mut app, "movement.gait run");
    let tuning = *app.world().resource::<MovementTuning>();
    assert!(tuning.candidate().run_speed_mps > preset.run_speed_mps);
    assert!(app.world().actor_data::<Player>().run_enabled);
    for value in ["NaN", "inf", "0", "-1", "9999", "bad"] {
        submit(&mut app, &format!("movement.set run {value}"));
        assert_eq!(*app.world().resource::<MovementTuning>(), tuning);
    }
    submit(&mut app, "hud.position on");
    submit(&mut app, "hud.movement on");
    tap_key(&mut app, KeyCode::Backquote, "`");
    let world = app.world_mut();
    let text = world
        .query_filtered::<&Text, With<hud::Readout>>()
        .single(world)
        .expect("live watches");
    assert!(text.contains("FREE") && text.contains("Custom"));
    assert!(text.contains(&format!(
        "X {:.3}",
        world.actor_data::<Transform>().translation.x
    )));
    tap_key(&mut app, KeyCode::Backquote, "`");
    submit(&mut app, "movement.reset");
    assert_eq!(
        *app.world().resource::<MovementTuning>(),
        MovementTuning::default()
    );
    assert!(!app.world().actor_data::<Player>().run_enabled);
    assert_eq!(
        app.world().actor_data::<Stamina>().maximum(),
        TravelCandidate::shipped().stamina_pool(50)
    );
    submit(&mut app, "movement.preset flat");
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Title);
    app.update();
    assert!(!app.world().resource::<MovementTuning>().is_active());
    assert!(!app.world().resource::<hud::Watches>().movement);
}

#[test]
fn god_mode_allows_zero_health_and_retaliation_until_disabled() {
    let mut app = paused();
    submit(&mut app, "god on");
    tap_key(&mut app, KeyCode::Escape, "");
    let player = app.world().player_entity();
    let world = app.world_mut();
    let enemy = world.spawn(Health::new(1.)).id();
    let hit = Hit {
        source: enemy,
        target: player,
        damage: u16::MAX,
        contact: None,
        origin: crate::combat::AttackOrigin::Other,
    };
    world.write_message(hit);
    world.write_message(Hit {
        source: player,
        target: enemy,
        ..hit
    });
    app.update();
    assert!(
        app.world()
            .get::<Health>(player)
            .expect("health")
            .is_empty()
    );
    assert!(app.world().get::<Dead>(player).is_none());
    assert!(app.world().get::<Dead>(enemy).is_some());
    tap_key(&mut app, KeyCode::Backquote, "`");
    submit(&mut app, "god off");
    tap_key(&mut app, KeyCode::Escape, "");
    assert!(app.world().get::<Dead>(player).is_some());
}

#[test]
fn ssao_command_respects_gpu_support_and_toggles_preference() {
    use crate::camera::{SsaoPreference, SsaoSupport};

    let mut app = paused();
    app.world_mut().resource_mut::<SsaoPreference>().0 = false;
    app.world_mut().resource_mut::<SsaoSupport>().0 = false;

    submit(&mut app, "ssao on");
    assert!(!app.world().resource::<SsaoPreference>().0);

    app.world_mut().resource_mut::<SsaoSupport>().0 = true;
    submit(&mut app, "ssao on");
    assert!(app.world().resource::<SsaoPreference>().0);
    submit(&mut app, "ssao");
    assert!(!app.world().resource::<SsaoPreference>().0);
    submit(&mut app, "ssao off");
    assert!(!app.world().resource::<SsaoPreference>().0);
}
