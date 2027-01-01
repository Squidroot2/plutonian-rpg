use crate::ui::console::test_api::{
    Readout, SkillOverrides, Watches, configuration, register_systems,
};
use crate::{GameState, player::MovementTuning, player_menu::PlayerMenu};
use crate::{
    attributes::{AttributeId, AttributeRanks, MAX_RANK, MIN_RANK},
    combat::{Dead, Health, Hit},
    content::{
        ContentId, ItemKind, NpcId, Skills, test_items, test_placements, test_powers, test_recipes,
        test_skills,
    },
    headless::playing_game,
    headless_harness::{load_session, save_at_checkpoint_bed, tap_key},
    inventory::Inventory,
    player::{CharacterProgress, Player, PlayerWorldExt, SavedProgress, Stamina},
    save::{RunSave, SaveSlot},
    skills::{SkillModifiers, SkillRanks},
};
use bevy::prelude::*;
use bevy_console::PrintConsoleLine;
use bevy_console::{ConsoleCommandEntered, ConsoleOpen};
use plutonian_game::travel::TravelCandidate;
use strum::VariantArray;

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

/// Put every attribute at one bound, so requirement outcomes do not depend
/// on the catalog's tuned minimums.
fn set_attributes(app: &mut App, rank: u8) {
    for id in AttributeId::VARIANTS {
        submit(
            app,
            &format!("attribute {} {rank}", id.name().to_ascii_lowercase()),
        );
    }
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

/// Granting a uniquely transferable item requests the gameplay
/// transfer from its current holder instead of creating a copy:
/// the first grant moves the keeper's key and records issuance,
/// a repeated grant changes nothing.
#[test]
fn console_grant_transfers_the_cellar_key_from_its_holder_once() {
    let mut app = paused();
    let keeper = {
        let world = app.world_mut();
        world
            .query::<(Entity, &NpcId)>()
            .iter(world)
            .find_map(|(entity, id)| (*id == NpcId::Innkeeper).then_some(entity))
            .expect("the shipped innkeeper")
    };
    let keeper_count = |app: &App| {
        app.world()
            .get::<Inventory>(keeper)
            .expect("keeper bag")
            .count(ItemKind::CellarKey)
    };
    let player_count = |app: &App| {
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::CellarKey)
    };
    assert_eq!(keeper_count(&app), 1, "the keeper starts with the key");
    assert_eq!(player_count(&app), 0);

    submit(&mut app, "give cellar_key");
    assert_eq!(player_count(&app), 1, "the grant transfers the copy");
    assert_eq!(keeper_count(&app), 0, "the holder's copy moves, not copies");
    assert!(
        app.world()
            .resource::<crate::quest::QuestJournal>()
            .is_unique_item_issued(ItemKind::CellarKey),
        "the grant records the one-time issuance"
    );

    submit(&mut app, "give cellar_key");
    assert_eq!(
        player_count(&app),
        1,
        "a repeated grant issues no second key"
    );
    assert_eq!(keeper_count(&app), 0);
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
        .query_filtered::<&Text, With<Readout>>()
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
    assert!(!app.world().resource::<Watches>().movement);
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

fn ranks_of(app: &App) -> &SkillRanks {
    app.world().actor_data::<SkillRanks>()
}

fn progress_of(app: &App) -> CharacterProgress {
    *app.world().actor_data::<CharacterProgress>()
}

/// The saved form of the live build must satisfy checkpoint validation.
fn assert_checkpointable(app: &App) {
    SavedProgress::capture(
        app.world().actor_data::<AttributeRanks>(),
        progress_of(app),
        ranks_of(app),
    )
    .validate_skills(app.world().resource::<Skills>())
    .expect("console edits keep the skill account balanced");
}

#[test]
fn skill_grants_and_edits_move_the_shared_pool_and_reject_bad_input_whole() {
    let footwork = ContentId::new("footwork");
    let mut app = paused();
    let start = progress_of(&app);
    for line in [
        "skill.grant",
        "skill.grant 0",
        "skill.grant -1",
        "skill.grant bad",
    ] {
        submit(&mut app, line);
    }
    assert_eq!(progress_of(&app), start);

    submit(&mut app, "skill.grant 3");
    let granted = progress_of(&app);
    assert_eq!(granted.level, start.level);
    assert_eq!(granted.unspent, start.unspent);
    assert_eq!(granted.skill_unspent, start.skill_unspent + 3);
    assert_eq!(granted.granted_skill_points, 3);

    set_attributes(&mut app, MIN_RANK);
    submit(&mut app, "skill.set footwork 2");
    assert_eq!(ranks_of(&app).rank(footwork), 0, "requirements are unmet");
    set_attributes(&mut app, MAX_RANK);
    submit(&mut app, "skill.set footwork 2");
    assert_eq!(ranks_of(&app).rank(footwork), 2);
    assert_eq!(progress_of(&app).skill_unspent, granted.skill_unspent - 2);
    assert_checkpointable(&app);

    let build = ranks_of(&app).clone();
    let progress = progress_of(&app);
    let catalog = app.world().resource::<Skills>();
    let over_cap = catalog.get(footwork).expect("catalog perk").max_rank() + 1;
    submit(&mut app, &format!("skill.set footwork {over_cap}"));
    for line in [
        "skill.set missing 1",
        "skill.set footwork -1",
        "skill.set footwork",
        "skill.clear now",
    ] {
        submit(&mut app, line);
    }
    assert_eq!(ranks_of(&app), &build);
    assert_eq!(progress_of(&app), progress);

    submit(&mut app, "skill.set footwork 0");
    assert_eq!(ranks_of(&app), &SkillRanks::default());
    assert_eq!(progress_of(&app).skill_unspent, granted.skill_unspent);
    assert_checkpointable(&app);
}

#[test]
fn each_skill_bypass_lifts_only_its_own_rule_and_stranding_is_refused() {
    let footwork = ContentId::new("footwork");
    let long_reach = ContentId::new("long_reach");
    let mut app = paused();
    set_attributes(&mut app, MIN_RANK);

    for switches in [["on", "off"], ["off", "on"]] {
        submit(
            &mut app,
            &format!("skill.ignore_attributes {}", switches[0]),
        );
        submit(&mut app, &format!("skill.ignore_paths {}", switches[1]));
        submit(&mut app, "skill.set long_reach 1");
        assert_eq!(ranks_of(&app).rank(long_reach), 0, "{switches:?}");
    }
    submit(&mut app, "skill.ignore_attributes on");
    submit(&mut app, "skill.set long_reach 1");
    assert_eq!(ranks_of(&app).rank(long_reach), 1);
    assert_checkpointable(&app);

    // Turning the switches off keeps the build and restores the checks.
    submit(&mut app, "skill.ignore_attributes off");
    submit(&mut app, "skill.ignore_paths off");
    submit(&mut app, "skill.set long_reach 2");
    assert_eq!(ranks_of(&app).rank(long_reach), 1);
    set_attributes(&mut app, MAX_RANK);
    submit(&mut app, "skill.set footwork 1");
    assert_eq!(ranks_of(&app).rank(footwork), 1);

    submit(&mut app, "skill.clear");
    submit(&mut app, "skill.set footwork 1");
    submit(&mut app, "skill.set wide_sweep 1");
    submit(&mut app, "skill.set long_reach 1");
    let connected = ranks_of(&app).clone();
    submit(&mut app, "skill.set wide_sweep 0");
    assert_eq!(
        ranks_of(&app),
        &connected,
        "removal would strand long_reach"
    );
    submit(&mut app, "skill.ignore_paths on");
    submit(&mut app, "skill.set wide_sweep 0");
    assert_eq!(ranks_of(&app).rank(ContentId::new("wide_sweep")), 0);
    assert_eq!(ranks_of(&app).rank(long_reach), 1);
    assert_checkpointable(&app);
}

#[test]
fn max_all_and_clear_balance_the_account_and_apply_when_play_resumes() {
    let mut app = paused();
    let unmodified = app.world().actor_data::<SkillModifiers>().clone();
    let start = progress_of(&app);
    submit(&mut app, "skill.max_all");
    let catalog = app.world().resource::<Skills>();
    let total: u32 = catalog
        .ids()
        .map(|id| {
            let skill = catalog.get(id).expect("listed skill");
            assert_eq!(
                usize::from(ranks_of(&app).rank(id)),
                skill.max_rank(),
                "{id}"
            );
            u32::from(ranks_of(&app).rank(id))
        })
        .sum();
    assert_eq!(progress_of(&app).level, start.level);
    assert_eq!(progress_of(&app).skill_unspent, 0);
    assert_eq!(
        progress_of(&app).granted_skill_points,
        total - start.skill_unspent
    );
    assert_checkpointable(&app);

    tap_key(&mut app, KeyCode::Escape, "");
    app.update();
    let mastered = app.world().actor_data::<SkillModifiers>().clone();
    assert_ne!(mastered, unmodified);

    tap_key(&mut app, KeyCode::Backquote, "`");
    submit(&mut app, "skill.clear");
    assert_eq!(ranks_of(&app), &SkillRanks::default());
    assert_eq!(progress_of(&app).skill_unspent, total);
    assert_checkpointable(&app);
    tap_key(&mut app, KeyCode::Escape, "");
    app.update();
    assert_eq!(app.world().actor_data::<SkillModifiers>(), &unmodified);
}

#[test]
fn skill_bypasses_reset_when_leaving_the_session() {
    let mut app = paused();
    submit(&mut app, "skill.ignore_attributes on");
    submit(&mut app, "skill.ignore_paths on");
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Title);
    app.update();
    assert_eq!(
        *app.world().resource::<SkillOverrides>(),
        SkillOverrides::default()
    );
}

#[test]
fn bypassed_builds_and_grants_reload_from_a_checkpoint_with_bypasses_off() {
    let mut app = paused();
    set_attributes(&mut app, MIN_RANK);
    for line in [
        "skill.grant 2",
        "skill.ignore_attributes on",
        "skill.ignore_paths on",
        "skill.set long_reach 1",
    ] {
        submit(&mut app, line);
    }
    let saved_ranks = ranks_of(&app).clone();
    let saved_progress = progress_of(&app);
    assert_eq!(saved_ranks.rank(ContentId::new("long_reach")), 1);
    tap_key(&mut app, KeyCode::Escape, "");
    save_at_checkpoint_bed(&mut app);

    tap_key(&mut app, KeyCode::Backquote, "`");
    submit(&mut app, "skill.clear");
    submit(&mut app, "skill.grant 4");
    tap_key(&mut app, KeyCode::Escape, "");
    reload_checkpoint_from_disk(&mut app);

    assert_eq!(ranks_of(&app), &saved_ranks);
    assert_eq!(progress_of(&app), saved_progress);
    assert_eq!(
        *app.world().resource::<SkillOverrides>(),
        SkillOverrides::default()
    );
}

/// Read the checkpoint back from disk and load it as **Load Game** does.
fn reload_checkpoint_from_disk(app: &mut App) {
    let directory = app
        .world()
        .resource::<SaveSlot>()
        .directory()
        .expect("test save directory")
        .to_owned();
    let mut slot = SaveSlot::open(Some(directory));
    let mut run = std::mem::take(&mut *app.world_mut().resource_mut::<RunSave>());
    assert!(
        slot.load_into(
            0,
            &mut run,
            crate::content::SaveCatalogs {
                areas: &crate::content::test_areas(),
                items: test_items(),
                shops: plutonian_game::content::test_shops(),
                npcs: &crate::content::test_npcs(),
                placements: test_placements(),
                powers: test_powers(),
                recipes: test_recipes(),
                skills: test_skills(),
                quests: crate::content::test_quests(),
                facts: crate::content::test_facts(),
            },
        ),
        "the bypassed checkpoint must load: {:?}",
        slot.error()
    );
    *app.world_mut().resource_mut::<RunSave>() = run;
    load_session(app);
}
