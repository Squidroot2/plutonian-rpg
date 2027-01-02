//! The early campaign route shared by the golden captures,
//! split at the points where a capture can stop and play on from.
//! Every quest step comes from the gameplay that advances it in a real run.

use crate::{headless_harness::campaign_site, world::WorldSite};
use std::path::Path;

use super::golden_capture::defeat_with_hit;
use crate::{
    GameState, campaign_sites,
    content::{Areas, BackgroundId, ContentId, Locations, NpcId},
    dialogue::Dialogue,
    dungeon::{DungeonProgress, DungeonTarget, PortalMouth},
    experience::DiscoveredLocations,
    headless_harness::{
        encounter, game, load_session, place_player, step_until, tap_key, wait_for_playable_area,
    },
    player::{NewBackground, NewPlayerName, PLAYER_GROUND_OFFSET},
    quest::{
        CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, QuestAction, QuestId,
        QuestJournal,
    },
    save::{EncounterId, SaveSlot},
    world::AreaId,
};
use bevy::prelude::*;

/// Offset from the Basin hatch mouth to a spot beside it.
const HATCH_APPROACH_OFFSET: Vec3 = Vec3::new(0.0, 0.1, 1.35);
/// Offset from Nemi's post to a spot in conversation range.
const NEMI_APPROACH_OFFSET: Vec3 = Vec3::new(0.0, 0.905, 1.65);
/// Upper bound on the menu steps needed to reach any topic.
const MAX_TOPIC_STEPS: usize = 16;

/// A new Guard run named `player_name`, saving under `save_dir`.
pub(super) fn fresh_guard(player_name: &str, save_dir: &Path) -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    {
        let world = app.world_mut();
        world.resource_mut::<NewPlayerName>().0 = player_name.into();
        world.resource_mut::<NewBackground>().0 = Some(BackgroundId::Guard);
        world.insert_resource(SaveSlot::open(Some(save_dir.to_path_buf())));
    }
    load_session(&mut app);
    app
}

/// From a new game to Nemi's first report of the archive Hushcap,
/// leaving the caverns unvisited with their defeat objective active.
pub(super) fn report_the_archive_hushcap(app: &mut App) -> Result<(), String> {
    restore_the_beacon(app)?;
    read_the_relay_log(app)?;
    talk_to_nemi(app, "report_archive_hushcap")?;

    if !app.world().resource::<DungeonProgress>().gate_open() {
        return Err("the Old Relay gate is not open".into());
    }
    require_occurred(app, QuestAction::ReturnedThroughRelayHatch)?;
    let journal = app.world().resource::<QuestJournal>();
    let objective = journal.current_objective(CONTAIN_THE_HUSHCAPS);
    if objective != Some(CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE) {
        return Err(format!(
            "the Hushcap defeat objective is not active: {objective:?}"
        ));
    }
    Ok(())
}

/// Discover the caverns and defeat as many Hushcaps as the quest asks for,
/// in authored order.
/// Returns their placement IDs, so a caller can find the corpses before leaving.
pub(super) fn defeat_the_cavern_hushcaps(app: &mut App) -> Result<Vec<ContentId>, String> {
    // The Hushcaps stand past the cave mouth, so a real run discovers it first.
    enter_hushcap_caverns(app)?;
    let requirement = app
        .world()
        .resource::<QuestJournal>()
        .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
        .ok_or("cavern Hushcap defeat requirement")?;
    let threshold = usize::try_from(requirement.threshold)
        .map_err(|error| format!("cavern Hushcap threshold: {error}"))?;
    let mut defeated = Vec::new();
    for id in requirement.placements {
        if defeated.len() < threshold && !defeated.contains(&id) {
            defeat_placed(app, id);
            defeated.push(id);
        }
    }
    step_until(app, 50, |world| {
        world
            .resource::<QuestJournal>()
            .defeat_satisfied(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
    });
    Ok(defeated)
}

/// Report the cleared caverns to Nemi, completing *Contain the Hushcaps*.
pub(super) fn report_the_cavern_hushcaps(app: &mut App) -> Result<(), String> {
    talk_to_nemi(app, "report_cavern_hushcaps")?;
    require_complete(app, CONTAIN_THE_HUSHCAPS)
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
    use_hatch(app);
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

/// Stand at the Old Relay hatch and use it,
/// which only shows a refusal while the hatch is sealed.
pub(super) fn use_hatch(app: &mut App) {
    let hatch = campaign_sites::relay_hatch_mouth(app.world().resource::<Areas>());
    place_player(app, hatch + HATCH_APPROACH_OFFSET);
    interact(app);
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

pub(super) fn location(app: &App, id: &str) -> Result<Vec3, String> {
    let location = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == ContentId::new(id))
        .ok_or_else(|| format!("no location {id:?}"))?;
    location
        .position_world(app.world().resource::<crate::content::Areas>())
        .map(Vec3::from_array)
}

pub(super) fn defeat_placed(app: &mut App, id: ContentId) {
    let target = encounter(app.world_mut(), EncounterId::Added(id));
    defeat_with_hit(app, target);
}

pub(super) fn interact(app: &mut App) {
    close_dialogue(app);
    tap_key(app, KeyCode::KeyE, "e");
}

pub(super) fn close_dialogue(app: &mut App) {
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
pub(super) fn talk(app: &mut App, npc: NpcId, approach: Vec3, topic: &str) -> Result<(), String> {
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

pub(super) fn choose_selected_topic(app: &mut App) -> Result<(), String> {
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

pub(super) fn require_occurred(app: &App, action: QuestAction) -> Result<(), String> {
    if app.world().resource::<QuestJournal>().has_occurred(action) {
        Ok(())
    } else {
        Err(format!("{action:?} did not happen"))
    }
}

pub(super) fn require_complete(app: &App, quest: QuestId) -> Result<(), String> {
    if app.world().resource::<QuestJournal>().is_complete(quest) {
        Ok(())
    } else {
        Err(format!("quest {quest:?} did not complete"))
    }
}
