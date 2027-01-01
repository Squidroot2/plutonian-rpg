//! The `after-inn-cellar` scenario: the main sequence from a new game to a
//! night in the Crossing Inn, once its storeroom and cellar are clear.
//! Every quest step comes from the gameplay that advances it in a real run.

use crate::{campaign_sites, headless_harness::campaign_site, world::WorldSite};
use std::path::Path;

use super::{
    campaign::{
        choose_selected_topic, close_dialogue, defeat_placed, defeat_the_cavern_hushcaps,
        fresh_guard, interact, location, report_the_archive_hushcap, report_the_cavern_hushcaps,
        require_complete, talk,
    },
    golden_capture::wait_for_combat_clear,
};
use crate::{
    camera::Orbit,
    content::{Areas, NpcId, Placements},
    crossing::inn_auditor_post,
    dialogue::Dialogue,
    headless_harness::{
        SleepMenuChoice, place_player, sleep_through_menu, step_until, wait_for_playable_area,
    },
    inn_cellar,
    player::PLAYER_GROUND_OFFSET,
    quest::{INN_DEBRIEF, INN_INFESTATION, QuestAction, QuestJournal},
    save::{CROSSING_INN_BED, RunSave, checkpoint_origin},
    world::AreaId,
};
use bevy::prelude::*;

/// Offset from the innkeeper's post, across the counter.
const INNKEEPER_APPROACH_OFFSET: Vec3 = Vec3::new(0.0, 1.22, -1.0);
/// Offset from the auditor's inn post, toward the open door they face.
const AUDITOR_APPROACH_OFFSET: Vec3 = Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.5);
/// Long enough for the second light to move and the auditor to walk up.
const AUDITOR_ARRIVAL_STEPS: usize = 2_000;

pub(super) fn capture_after_inn_cellar(save_dir: &Path) -> Result<(), String> {
    let mut app = fresh_guard("Inn Guest", save_dir);
    report_the_archive_hushcap(&mut app)?;
    // The bed save needs no cavern loot, so the corpses stay where they fell.
    defeat_the_cavern_hushcaps(&mut app)?;
    report_the_cavern_hushcaps(&mut app)?;
    meet_the_auditor(&mut app)?;
    debrief_at_the_inn(&mut app)?;
    clear_the_inn(&mut app)?;
    sleep_at_the_inn(&mut app)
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
    let approach = campaign_sites::tent_approach(app.world().resource::<Areas>());
    sleep_through_menu(app, approach, "tent cot", SleepMenuChoice::Sleep);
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
        inn_auditor_post(app.world().resource::<crate::content::Areas>()) + AUDITOR_APPROACH_OFFSET,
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
        .npc_post(
            NpcId::Innkeeper,
            app.world().resource::<crate::content::Areas>(),
        )
        .ok_or("placements have no innkeeper post")?
        + INNKEEPER_APPROACH_OFFSET;
    talk(app, NpcId::Innkeeper, keeper, "ask_infestation")?;
    talk(app, NpcId::Innkeeper, keeper, "accept_infestation")?;

    defeat_placed(app, storeroom);
    let floor = crate::headless_harness::inn_cellar_return_floor(app);
    place_player(app, floor + Vec3::Y * PLAYER_GROUND_OFFSET);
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
