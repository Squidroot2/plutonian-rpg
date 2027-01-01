//! The `after-inn-cellar` scenario: the main sequence from a new game to a
//! night in the Crossing Inn, once its storeroom and cellar are clear.
//! Every quest step comes from the gameplay that advances it in a real run.

use crate::{headless_harness::campaign_site, world::WorldSite};
use std::path::Path;

use super::golden_capture::{defeat_with_hit, wait_for_combat_clear};
use crate::{
    GameState,
    camera::Orbit,
    content::{BackgroundId, ContentId, Locations, NpcId, Placements},
    crossing::{INN_AUDITOR_POST, INN_CELLAR_HATCH_RETURN},
    dialogue::Dialogue,
    dungeon::{DungeonProgress, DungeonTarget, HATCH, PortalMouth},
    experience::DiscoveredLocations,
    headless_harness::{
        SleepMenuChoice, encounter, game, load_session, place_player, sleep_through_menu,
        step_until, tap_key, wait_for_playable_area,
    },
    inn_cellar,
    player::{NewBackground, NewPlayerName, PLAYER_GROUND_OFFSET},
    quest::{INN_DEBRIEF, INN_INFESTATION, QuestAction, QuestId, QuestJournal},
    save::{CROSSING_INN_BED, EncounterId, RunSave, SaveSlot, checkpoint_origin},
    world::AreaId,
};
use bevy::prelude::*;

/// Where the player stands to use the starting tent's cot.
const TENT_COT_APPROACH: Vec3 = Vec3::new(9.45, 0.08, -3.55);
/// Offset from Nemi's post to a spot in conversation range.
const NEMI_APPROACH_OFFSET: Vec3 = Vec3::new(0.0, 0.905, 1.65);
/// Offset from the innkeeper's post, across the counter.
const INNKEEPER_APPROACH_OFFSET: Vec3 = Vec3::new(0.0, 1.22, -1.0);
/// Offset from the auditor's inn post, toward the open door they face.
const AUDITOR_APPROACH_OFFSET: Vec3 = Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.5);
/// Upper bound on the menu steps needed to reach any topic.
const MAX_TOPIC_STEPS: usize = 16;
/// Long enough for the second light to move and the auditor to walk up.
const AUDITOR_ARRIVAL_STEPS: usize = 2_000;

/// The cavern Hushcaps whose defeat clears the southwest gate.
const CAVERN_HUSHCAPS: [&str; 5] = [
    "cave_first_west_hushcap",
    "cave_first_east_hushcap",
    "cave_split_west_hushcap",
    "cave_split_east_hushcap",
    "cave_split_far_hushcap",
];

pub(super) fn capture_after_inn_cellar(save_dir: &Path) -> Result<(), String> {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    {
        let world = app.world_mut();
        world.resource_mut::<NewPlayerName>().0 = "Inn Guest".into();
        world.resource_mut::<NewBackground>().0 = Some(BackgroundId::Guard);
        world.insert_resource(SaveSlot::open(Some(save_dir.to_path_buf())));
    }
    load_session(&mut app);

    restore_the_beacon(&mut app)?;
    read_the_relay_log(&mut app)?;
    contain_the_hushcaps(&mut app)?;
    meet_the_auditor(&mut app)?;
    debrief_at_the_inn(&mut app)?;
    clear_the_inn(&mut app)?;
    sleep_at_the_inn(&mut app)
}

/// *The Last Light*: take the job from Nemi, fetch the core, and return it.
fn restore_the_beacon(app: &mut App) -> Result<(), String> {
    talk_to_nemi(app, "last_light")?;
    let core = campaign_site(app.world(), WorldSite::Core);
    place_player(app, core + Vec3::Z * 1.8);
    interact(app);
    require_occurred(app, QuestAction::RecoveredCore)?;
    talk_to_nemi(app, "return_beacon_core")
}

/// *Old Relay*: descend, open the archive gate, read the log, and climb out.
fn read_the_relay_log(app: &mut App) -> Result<(), String> {
    place_player(app, HATCH + Vec3::new(0.0, 0.1, 1.35));
    interact(app);
    wait_for_playable_area(app, AreaId::OldRelay);

    use_relay_fixture(app, DungeonTarget::Switch, Vec3::new(-1.2, 0.9, 0.0))?;
    step_until(app, 100, |world| {
        world.resource::<DungeonProgress>().gate_open()
    });
    use_relay_fixture(app, DungeonTarget::SurveyLog, Vec3::new(0.0, 0.9, 1.2))?;
    require_occurred(app, QuestAction::ReadSurveyLog)?;

    use_relay_portal(app, "exit", Vec3::new(0.0, 0.9, -1.2))?;
    wait_for_playable_area(app, AreaId::NivalisBasin);
    require_occurred(app, QuestAction::ReturnedThroughRelayHatch)
}

/// *Contain the Hushcaps*: report the sighting, clear the caverns, report back.
fn contain_the_hushcaps(app: &mut App) -> Result<(), String> {
    talk_to_nemi(app, "report_archive_hushcap")?;
    // The Hushcaps stand past the cave mouth, so a real run discovers it first.
    enter_hushcap_caverns(app)?;
    for id in CAVERN_HUSHCAPS {
        defeat_placed(app, ContentId::new(id));
    }
    step_until(app, 50, |world| {
        world.resource::<QuestJournal>().defeat_satisfied(
            crate::quest::CONTAIN_THE_HUSHCAPS,
            crate::quest::CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE,
        )
    });
    talk_to_nemi(app, "report_cavern_hushcaps")
}

fn enter_hushcap_caverns(app: &mut App) -> Result<(), String> {
    let mouth = location(app, "hushcap_caverns")?;
    place_player(app, mouth + Vec3::Y * PLAYER_GROUND_OFFSET);
    let discovered = app
        .world_mut()
        .query::<&DiscoveredLocations>()
        .single(app.world())
        .map_err(|error| format!("no player discoveries: {error}"))?;
    if discovered.0.contains(&ContentId::new("hushcap_caverns")) {
        Ok(())
    } else {
        Err("the Hushcap Caverns were not discovered".into())
    }
}

/// *The Traveler on the Overlook*, then a night at the tent, which moves the
/// auditor to the inn.
fn meet_the_auditor(app: &mut App) -> Result<(), String> {
    let overlook = location(app, "overlook")?;
    close_dialogue(app);
    app.world_mut().resource_mut::<Orbit>().yaw = 0.0;
    place_player(app, overlook + Vec3::Y * PLAYER_GROUND_OFFSET);
    step_until(app, AUDITOR_ARRIVAL_STEPS, |world| {
        world.resource::<Dialogue>().selected_topic() == Some("auditor_meeting")
    });
    choose_selected_topic(app)?;
    if !app
        .world()
        .resource::<QuestJournal>()
        .has_fact(crate::quest::SPOKE_TO_AUDITOR)
    {
        return Err("spoke_to_auditor fact was not recorded".into());
    }

    // Plain sleep, so the inn bed save is the only save file.
    let start = campaign_site(app.world(), WorldSite::Start);
    place_player(app, start);
    wait_for_combat_clear(app)?;
    close_dialogue(app);
    sleep_through_menu(app, TENT_COT_APPROACH, "tent cot", SleepMenuChoice::Sleep);
    Ok(())
}

/// *Debrief at the Inn*: find the inn and give the auditor the full account.
fn debrief_at_the_inn(app: &mut App) -> Result<(), String> {
    let inn = location(app, "inn")?;
    place_player(app, inn + Vec3::Y * PLAYER_GROUND_OFFSET);
    step_until(app, 100, |world| {
        let journal = world.resource::<QuestJournal>();
        journal.is_location_discovered(crate::content::ContentId::new("inn"))
            && journal.has_occurred(QuestAction::AuditorAtInn)
    });
    talk(
        app,
        NpcId::Auditor,
        INN_AUDITOR_POST + AUDITOR_APPROACH_OFFSET,
        "inn_debrief",
    )?;
    require_complete(app, INN_DEBRIEF)
}

/// *Something in the Stores*: take the key, clear the storeroom and the
/// cellar, and report to the innkeeper.
fn clear_the_inn(app: &mut App) -> Result<(), String> {
    let (storeroom, cellar) = {
        let journal = app.world().resource::<QuestJournal>();
        (
            journal
                .defeat_requirement(
                    crate::quest::INN_INFESTATION,
                    crate::quest::INN_INFESTATION_STOREROOM_OBJECTIVE,
                )
                .ok_or("inn storeroom defeat requirement")?
                .placements[0],
            journal
                .defeat_requirement(
                    crate::quest::INN_INFESTATION,
                    crate::quest::INN_INFESTATION_CELLAR_OBJECTIVE,
                )
                .ok_or("inn cellar defeat requirement")?
                .placements,
        )
    };
    let keeper = app
        .world()
        .resource::<Placements>()
        .npc_post(NpcId::Innkeeper)
        .ok_or("placements have no innkeeper post")?
        + INNKEEPER_APPROACH_OFFSET;
    talk(app, NpcId::Innkeeper, keeper, "ask_infestation")?;
    talk(app, NpcId::Innkeeper, keeper, "accept_infestation")?;

    defeat_placed(app, storeroom);
    place_player(
        app,
        INN_CELLAR_HATCH_RETURN + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    interact(app);
    wait_for_playable_area(app, AreaId::InnCellar);
    for id in cellar {
        defeat_placed(app, id);
    }
    let cellar_exit = crate::content::world_point(
        app.world().resource::<crate::content::Areas>(),
        AreaId::InnCellar,
        inn_cellar::HATCH_EXIT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    place_player(app, cellar_exit);
    interact(app);
    wait_for_playable_area(app, AreaId::NivalisBasin);
    step_until(app, 50, |world| {
        world.resource::<QuestJournal>().defeat_satisfied(
            crate::quest::INN_INFESTATION,
            crate::quest::INN_INFESTATION_CELLAR_OBJECTIVE,
        )
    });

    talk(app, NpcId::Innkeeper, keeper, "report_infestation")?;
    require_complete(app, INN_INFESTATION)
}

/// Save at the inn bed, keeping every point unspent (the sleep menu's
/// allocation screen defaults to Spend Later).
fn sleep_at_the_inn(app: &mut App) -> Result<(), String> {
    wait_for_combat_clear(app)?;
    close_dialogue(app);
    let approach = checkpoint_origin(
        app.world().resource::<crate::content::Areas>(),
        CROSSING_INN_BED,
    )
    .ok_or("the inn bed has no checkpoint origin")?
    .arrival;
    sleep_through_menu(app, approach, "inn bed", SleepMenuChoice::SleepAndSave);
    let bed = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .map(|checkpoint| checkpoint.checkpoint_bed());
    if bed != Some(CROSSING_INN_BED) {
        return Err(format!(
            "bed save did not record the inn checkpoint: {bed:?}"
        ));
    }
    Ok(())
}

fn location(app: &App, id: &str) -> Result<Vec3, String> {
    app.world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == ContentId::new(id))
        .map(|location| Vec3::from_array(location.position))
        .ok_or_else(|| format!("no location {id:?}"))
}

fn defeat_placed(app: &mut App, id: ContentId) {
    let target = encounter(app.world_mut(), EncounterId::Added(id));
    defeat_with_hit(app, target);
}

fn interact(app: &mut App) {
    close_dialogue(app);
    tap_key(app, KeyCode::KeyE, "e");
}

fn close_dialogue(app: &mut App) {
    // Queued notices each need their own dismissal.
    for _ in 0..MAX_TOPIC_STEPS {
        if !app.world().resource::<Dialogue>().is_open() {
            return;
        }
        tap_key(app, KeyCode::Escape, "");
        app.update();
    }
}

/// Stand beside an Old Relay mouth and use it.
fn use_relay_portal(app: &mut App, wanted: &str, offset: Vec3) -> Result<(), String> {
    let world = app.world_mut();
    let anchor = world
        .query::<(&PortalMouth, &Transform)>()
        .iter(world)
        .find_map(|(mouth, pose)| (mouth.key.as_str() == wanted).then_some(pose.translation))
        .ok_or_else(|| format!("no portal {wanted:?} in the Old Relay"))?;
    place_player(app, anchor + offset);
    interact(app);
    Ok(())
}

/// Stand beside an Old Relay fixture and use it.
fn use_relay_fixture(app: &mut App, wanted: DungeonTarget, offset: Vec3) -> Result<(), String> {
    let world = app.world_mut();
    let anchor = world
        .query::<(&DungeonTarget, &Transform)>()
        .iter(world)
        .find_map(|(target, pose)| (*target == wanted).then_some(pose.translation))
        .ok_or_else(|| format!("no {wanted:?} in the Old Relay"))?;
    place_player(app, anchor + offset);
    interact(app);
    Ok(())
}

fn talk_to_nemi(app: &mut App, topic: &str) -> Result<(), String> {
    let approach = campaign_site(app.world(), WorldSite::Keeper) + NEMI_APPROACH_OFFSET;
    talk(app, NpcId::Nemi, approach, topic)
}

/// Open a conversation from `approach` and choose `topic` from its menu.
fn talk(app: &mut App, npc: NpcId, approach: Vec3, topic: &str) -> Result<(), String> {
    close_dialogue(app);
    place_player(app, approach);
    interact(app);
    for _ in 0..MAX_TOPIC_STEPS {
        if app.world().resource::<Dialogue>().selected_topic() == Some(topic) {
            return choose_selected_topic(app);
        }
        tap_key(app, KeyCode::ArrowDown, "");
    }
    Err(format!("{npc:?} did not offer {topic:?}"))
}

fn choose_selected_topic(app: &mut App) -> Result<(), String> {
    tap_key(app, KeyCode::Enter, "");
    let dialogue = app.world().resource::<Dialogue>();
    if dialogue.text().is_none() {
        return Err(format!(
            "topic {:?} gave no reply",
            dialogue.selected_topic()
        ));
    }
    close_dialogue(app);
    Ok(())
}

fn require_occurred(app: &App, action: QuestAction) -> Result<(), String> {
    if app.world().resource::<QuestJournal>().has_occurred(action) {
        Ok(())
    } else {
        Err(format!("{action:?} did not happen"))
    }
}

fn require_complete(app: &App, quest: QuestId) -> Result<(), String> {
    if app.world().resource::<QuestJournal>().is_complete(quest) {
        Ok(())
    } else {
        Err(format!("quest {quest:?} did not complete"))
    }
}
