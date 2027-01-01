//! Scripted headless golden-save capture scenarios for the Worm Nest.

use crate::{headless_harness::campaign_site, world::WorldSite};
use std::path::Path;

use super::golden_capture::{defeat_with_hit, wait_for_combat_clear};
use crate::{
    GameState, campaign_sites,
    combat::{CombatState, Dead},
    content::{
        AppearanceChoices, Areas, BackgroundId, BodyBuild, ContentId, GrowthStyle, MarkingStyle,
        SurfaceRole,
    },
    headless_harness::{
        encounter, game, gather_pickup, load_session, place_player, save_at_checkpoint_bed,
        step_until, take_corpse_stack, tap_key, wait_for_playable_area, worm_nest_return_floor,
    },
    interaction::{CorpseLoot, InteractionTarget, Nearby},
    player::{
        CharacterProgress, NewAppearance, NewBackground, NewPlayerName, PLAYER_GROUND_OFFSET,
        PlayerAppearance, PlayerWorldExt,
    },
    quest::{QuestAction, QuestJournal, WORM_NEST},
    save::{EncounterId, RespawnClock, RunSave, STARTING_TENT_BED, SaveNotice, SaveSlot},
    world::AreaId,
    worm_nest::{INTERIOR_EXIT_LOCAL, REVEAL_POINT_LOCAL},
};
use bevy::prelude::*;
use plutonian_game::level::Level;

const SURFACE_WORM_ID: &str = "worm_nest_8";
const DEFEAT_BROODMOTHER_OBJECTIVE: &str = "defeat_broodmother";

pub(super) fn capture_after_broodmother(save_dir: &Path) -> Result<(), String> {
    let appearance = PlayerAppearance::new(AppearanceChoices {
        scale: 1.0625,
        build: BodyBuild::Slim,
        growth: Some(GrowthStyle::SweptFan),
        marking: Some(MarkingStyle::HighCollar),
        tints: [
            (SurfaceRole::Cloak, [0.25, 0.125, 0.5]),
            (SurfaceRole::Growth, [0.5, 0.75, 0.625]),
            (SurfaceRole::Marking, [0.5, 0.25, 0.125]),
        ]
        .into(),
    })?;
    let mut app = start_worm_nest_run(save_dir, "Nest Aftermath", Some(appearance));

    // Discover the Worm Nest cove and gather its surface-rim pickups.
    place_player_at_return_ledge(&mut app);
    for pickup in [
        "worm_nest_survey_pike",
        "worm_nest_batteries",
        "worm_nest_scrap",
        "worm_nest_methane",
    ] {
        // Use a tight horizontal offset because rim pickups sit ~1.1 m apart.
        gather_pickup(&mut app, ContentId::new(pickup), 0.2);
    }

    // Descend, sight the Broodmother, and defeat her while leaving her corpse unlooted.
    descend_and_sight_broodmother(&mut app);

    let broodmother = encounter(
        app.world_mut(),
        EncounterId::Added(crate::broodmother::ENCOUNTER_ID),
    );
    defeat_with_hit(&mut app, broodmother);

    // Clear and loot one of each disposable family before renewal.
    for disposable in [
        "worm_nest_vestibule_west_worm",
        "worm_nest_west_alcove_centiworm",
        "worm_nest_vaulted_west_moth",
    ] {
        defeat_and_loot_in_nest(&mut app, disposable);
    }

    // Return to the surface and sleep through Worm Nest renewal so disposables respawn.
    exit_worm_nest(&mut app);
    let start = campaign_site(app.world(), WorldSite::Start);
    place_player(&mut app, start);
    wait_for_combat_clear(&mut app)?;
    for night in 1..=crate::save::RESPAWN_DAYS {
        sleep_at_starting_tent(&mut app, night)?;
    }
    if app.world().resource::<RunSave>().checkpoint().is_none() {
        return Err("bed save did not record a checkpoint".to_owned());
    }
    Ok(())
}

pub(super) fn capture_before_broodmother(save_dir: &Path) -> Result<(), String> {
    let mut app = start_worm_nest_run(save_dir, "Broodmother Hunt", None);

    // Discover the Worm Nest cove at the return ledge without touching rim pickups.
    place_player_at_return_ledge(&mut app);

    // Earn the extra XP needed to reach level 2 by defeating the surface ice worm.
    let surface_worm = encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new(SURFACE_WORM_ID)),
    );
    defeat_with_hit(&mut app, surface_worm);

    // Descend, sight the Broodmother, and confirm she is still alive before leaving.
    descend_and_sight_broodmother(&mut app);
    let broodmother = encounter(
        app.world_mut(),
        EncounterId::Added(crate::broodmother::ENCOUNTER_ID),
    );
    if app.world().get::<Dead>(broodmother).is_some() {
        return Err("Broodmother must remain alive before leaving the Worm Nest".to_owned());
    }

    // Exit back to the surface, return to the tent, and make one real bed save with points banked.
    exit_worm_nest(&mut app);
    let start = campaign_site(app.world(), WorldSite::Start);
    place_player(&mut app, start);
    wait_for_combat_clear(&mut app)?;
    sleep_at_starting_tent(&mut app, 1)?;

    let checkpoint_bed = app
        .world()
        .resource::<RunSave>()
        .checkpoint()
        .map(|checkpoint| checkpoint.checkpoint_bed());
    if checkpoint_bed != Some(STARTING_TENT_BED) {
        return Err(format!(
            "bed save did not record the starting tent checkpoint: {checkpoint_bed:?}"
        ));
    }

    let progress = *app.world().actor_data::<CharacterProgress>();
    if progress.level <= Level::FIRST || progress.unspent == 0 {
        return Err(format!(
            "expected a gained level with unspent points, got {progress:?}"
        ));
    }

    let objective = app
        .world()
        .resource::<QuestJournal>()
        .current_objective(WORM_NEST);
    if objective != Some(DEFEAT_BROODMOTHER_OBJECTIVE) {
        return Err(format!(
            "expected active Worm Nest objective {DEFEAT_BROODMOTHER_OBJECTIVE:?}, got {objective:?}"
        ));
    }

    Ok(())
}

fn start_worm_nest_run(
    save_dir: &Path,
    player_name: &str,
    appearance: Option<PlayerAppearance>,
) -> App {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    {
        let world = app.world_mut();
        world.resource_mut::<NewPlayerName>().0 = player_name.into();
        world.resource_mut::<NewBackground>().0 = Some(BackgroundId::Guard);
        if let Some(appearance) = appearance {
            world.resource_mut::<NewAppearance>().0 = appearance;
        }
        world.insert_resource(SaveSlot::open(Some(save_dir.to_path_buf())));
    }
    load_session(&mut app);
    app
}

fn place_player_at_return_ledge(app: &mut App) {
    let floor = worm_nest_return_floor(app);
    place_player(app, floor + Vec3::Y * PLAYER_GROUND_OFFSET);
}

fn descend_and_sight_broodmother(app: &mut App) {
    let entrance = campaign_sites::worm_nest_entrance(app.world().resource::<Areas>());
    place_player(app, entrance + Vec3::Y * PLAYER_GROUND_OFFSET);
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_playable_area(app, AreaId::WormNest);

    let reveal = crate::content::world_point(
        app.world().resource::<Areas>(),
        AreaId::WormNest,
        REVEAL_POINT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    place_player(app, reveal);
    step_until(app, 30, |world| {
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::SightedBroodmother)
    });
}

fn exit_worm_nest(app: &mut App) {
    let nest_exit = crate::content::world_point(
        app.world().resource::<Areas>(),
        AreaId::WormNest,
        INTERIOR_EXIT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    place_player(app, nest_exit);
    tap_key(app, KeyCode::KeyE, "e");
    wait_for_playable_area(app, AreaId::NivalisBasin);
}

fn sleep_at_starting_tent(app: &mut App, night: u32) -> Result<(), String> {
    if *app.world().resource::<CombatState>() == CombatState::Engaged {
        return Err(format!(
            "bed save on night {night} refused: player is in combat"
        ));
    }
    let day_before = app.world().resource::<RespawnClock>().day();
    save_at_checkpoint_bed(app);
    let day_after = app.world().resource::<RespawnClock>().day();
    if day_after != day_before + 1 {
        if *app.world().resource::<CombatState>() == CombatState::Engaged {
            return Err(format!(
                "bed save on night {night} refused: player is in combat"
            ));
        }
        let notice = app.world().resource::<SaveNotice>().text;
        return Err(format!(
            "bed save on night {night} did not advance day ({day_before} -> {day_after}, notice: {notice:?})"
        ));
    }
    Ok(())
}

fn defeat_and_loot_in_nest(app: &mut App, encounter_id: &str) {
    let target = encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new(encounter_id)),
    );
    defeat_with_hit(app, target);
    step_until(app, 60, |world| {
        world
            .get::<CorpseLoot>(target)
            .is_some_and(|loot| !loot.is_empty())
    });
    for _ in 0..20 {
        app.update();
    }
    let corpse_pos = app
        .world()
        .get::<Transform>(target)
        .expect("settled corpse pose")
        .translation;
    let nest_origin = crate::content::world_point(
        app.world().resource::<Areas>(),
        AreaId::WormNest,
        Vec3::ZERO,
    );
    place_player(
        app,
        corpse_pos.with_y(nest_origin.y + PLAYER_GROUND_OFFSET) + Vec3::Z * 1.4,
    );
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((target, InteractionTarget::Corpse))
    );
    tap_key(app, KeyCode::KeyE, "e");
    take_corpse_stack(app, target, 0);
    tap_key(app, KeyCode::Escape, "");
}
