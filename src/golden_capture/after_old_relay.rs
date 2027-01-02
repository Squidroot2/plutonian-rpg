//! The `after-old-relay` scenario: the main sequence from a new game to a
//! night at the starting tent after reporting the archive sighting,
//! with the caverns still unvisited.
//! Every quest step comes from the gameplay that advances it in a real run.

use std::path::Path;

use super::{
    campaign::{
        close_dialogue, fresh_guard, report_the_archive_hushcap, require_complete,
        require_occurred, use_hatch,
    },
    golden_capture::wait_for_combat_clear,
};
use crate::{
    campaign_sites,
    content::Areas,
    headless_harness::{SleepMenuChoice, place_player, sleep_through_menu},
    player::{Player, PlayerWorldExt},
    quest::{
        CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, LAST_LIGHT, OLD_RELAY,
        QuestAction, QuestJournal, REST_BEFORE_THE_RELAY,
    },
    save::{RunSave, STARTING_TENT_BED},
    world::AreaId,
};
use bevy::prelude::*;

pub(super) fn capture_after_old_relay(save_dir: &Path) -> Result<(), String> {
    let mut app = fresh_guard("Post Old Relay", save_dir);
    inspect_the_sealed_hatch(&mut app)?;
    report_the_archive_hushcap(&mut app)?;
    require_complete(&app, LAST_LIGHT)?;
    require_complete(&app, OLD_RELAY)?;
    let progress = app
        .world()
        .resource::<QuestJournal>()
        .defeat_progress(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE);
    if !matches!(progress, Some((0, _))) {
        return Err(format!("expected no cavern defeat credit: {progress:?}"));
    }
    sleep_at_the_tent(&mut app)
}

/// Try the hatch before the beacon powers it, noting its markings.
fn inspect_the_sealed_hatch(app: &mut App) -> Result<(), String> {
    use_hatch(app);
    require_occurred(app, QuestAction::InspectedSealedHatch)?;
    close_dialogue(app);
    let area = app.world().actor_data::<Player>().area;
    if area != AreaId::NivalisBasin {
        return Err(format!("the sealed hatch let the player through: {area:?}"));
    }
    Ok(())
}

/// Save at the starting tent, keeping every point unspent (the sleep menu's
/// allocation screen defaults to Spend Later).
fn sleep_at_the_tent(app: &mut App) -> Result<(), String> {
    close_dialogue(app);
    let approach = campaign_sites::tent_approach(app.world().resource::<Areas>());
    place_player(app, approach);
    wait_for_combat_clear(app)?;
    sleep_through_menu(app, approach, "tent cot", SleepMenuChoice::SleepAndSave);
    let bed = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .map(|checkpoint| checkpoint.checkpoint_bed());
    if bed != Some(STARTING_TENT_BED) {
        return Err(format!(
            "bed save did not record the starting tent checkpoint: {bed:?}"
        ));
    }
    require_complete(app, REST_BEFORE_THE_RELAY)
}
