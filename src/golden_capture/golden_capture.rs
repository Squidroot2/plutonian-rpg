use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    GameState,
    combat::{CombatState, Dead, Hit},
    content::{
        AppearanceChoices, BackgroundId, BodyBuild, ContentId, GrowthStyle, MarkingStyle,
        SurfaceRole,
    },
    headless_harness::{
        encounter, game, gather_pickup, load_session, place_player, save_at_checkpoint_bed,
        step_until, tap_key, wait_for_playable_area,
    },
    interaction::{CorpseLoot, InteractionTarget, Nearby, pointer_click},
    player::{
        NewAppearance, NewBackground, NewPlayerName, PLAYER_GROUND_OFFSET, PlayerAppearance,
        PlayerWorldExt,
    },
    quest::{QuestAction, QuestJournal},
    save::{EncounterId, RespawnClock, RunSave, SaveNotice, SaveSlot},
    ui::loot_ui::LootAction,
    world::{AreaId, WorldLayout},
    worm_nest::{INTERIOR_EXIT_LOCAL, REVEAL_POINT_LOCAL, SURFACE_ENTRANCE, SURFACE_RETURN_LEDGE},
};
use az::CheckedAs;
use bevy::prelude::*;

/// Margin beyond `SEARCH_SECONDS` for losing sight, transitioning phases, and
/// updating `CombatState` after the search timer expires.
const COMBAT_CLEAR_MARGIN_SECONDS: f32 = 2.0;

struct Scenario {
    name: &'static str,
    run: fn(&Path) -> Result<(), String>,
}

const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "after-broodmother",
        run: capture_after_broodmother,
    },
    Scenario {
        name: "after-inn-cellar",
        run: super::after_inn_cellar::capture_after_inn_cellar,
    },
];

/// Return all registered headless capture scenario names.
#[must_use]
pub fn scenario_names() -> Vec<&'static str> {
    SCENARIOS.iter().map(|scenario| scenario.name).collect()
}

/// Default tracked fixture path for a scenario name.
#[must_use]
pub fn default_output_path(scenario: &str) -> PathBuf {
    PathBuf::from("golden-saves")
        .join(scenario)
        .join(format!("{scenario}.json"))
}

/// Run a named headless scenario, save at a checkpoint bed, and write the inspected JSON fixture.
pub fn capture(scenario_name: &str, output: Option<&Path>) -> Result<PathBuf, String> {
    let scenario = SCENARIOS
        .iter()
        .find(|candidate| candidate.name == scenario_name)
        .ok_or_else(|| {
            format!(
                "unknown scenario {scenario_name:?}; available: {}",
                scenario_names().join(", ")
            )
        })?;
    let temp_dir = TempDirGuard::new("plutonian-golden-capture")?;
    (scenario.run)(temp_dir.path())?;
    let slot = SaveSlot::open(Some(temp_dir.path().to_owned()));
    let latest = slot.entries.first().ok_or("No captured save found")?;
    let data = crate::save::read_document(&latest.path)
        .map_err(|error| format!("Could not inspect captured save: {error}"))?;
    let mut json = serde_json::to_string_pretty(&data).map_err(|error| error.to_string())?;
    json.push('\n');

    let destination = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_output_path(scenario.name));
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create {}: {error}", parent.display()))?;
    let file_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("fixture.json");
    let temp_destination = parent.join(format!(".{file_name}.{}.tmp", std::process::id()));
    if let Err(error) = fs::write(&temp_destination, json) {
        let _ = fs::remove_file(&temp_destination);
        return Err(format!(
            "Could not write {}: {error}",
            temp_destination.display()
        ));
    }
    if let Err(error) = fs::rename(&temp_destination, &destination) {
        let _ = fs::remove_file(&temp_destination);
        return Err(format!(
            "Could not write {}: {error}",
            destination.display()
        ));
    }
    Ok(destination)
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Result<Self, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path)
            .map_err(|error| format!("Could not create {}: {error}", path.display()))?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn capture_after_broodmother(save_dir: &Path) -> Result<(), String> {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    {
        let world = app.world_mut();
        world.resource_mut::<NewPlayerName>().0 = "Nest Aftermath".into();
        world.resource_mut::<NewBackground>().0 = Some(BackgroundId::Guard);
        world.resource_mut::<NewAppearance>().0 = PlayerAppearance::new(AppearanceChoices {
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
        world.insert_resource(SaveSlot::open(Some(save_dir.to_path_buf())));
    }
    load_session(&mut app);

    // Discover the Worm Nest cove and gather its surface-rim pickups.
    place_player(
        &mut app,
        SURFACE_RETURN_LEDGE + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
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
    place_player(&mut app, SURFACE_ENTRANCE + Vec3::Y * PLAYER_GROUND_OFFSET);
    tap_key(&mut app, KeyCode::KeyE, "e");
    wait_for_playable_area(&mut app, AreaId::WormNest);

    let reveal = crate::content::world_point(
        app.world().resource::<crate::content::Areas>(),
        AreaId::WormNest,
        REVEAL_POINT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    place_player(&mut app, reveal);
    step_until(&mut app, 30, |world| {
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::SightedBroodmother)
    });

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
    let nest_exit = crate::content::world_point(
        app.world().resource::<crate::content::Areas>(),
        AreaId::WormNest,
        INTERIOR_EXIT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    place_player(&mut app, nest_exit);
    tap_key(&mut app, KeyCode::KeyE, "e");
    wait_for_playable_area(&mut app, AreaId::NivalisBasin);

    place_player(&mut app, WorldLayout::Campaign.start());
    // Exiting the Worm Nest lands on the surface return ledge inside the burrow
    // worms' aggro range; teleporting away leaves them searching for up to
    // SEARCH_SECONDS, so wait for combat to clear before sleeping.
    wait_for_combat_clear(&mut app)?;
    for night in 1..=crate::save::RESPAWN_DAYS {
        if *app.world().resource::<CombatState>() == CombatState::Engaged {
            return Err(format!(
                "bed save on night {night} refused: player is in combat"
            ));
        }
        let day_before = app.world().resource::<RespawnClock>().day();
        save_at_checkpoint_bed(&mut app);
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
    }
    if app.world().resource::<RunSave>().checkpoint().is_none() {
        return Err("bed save did not record a checkpoint".to_owned());
    }
    Ok(())
}

pub(super) fn wait_for_combat_clear(app: &mut App) -> Result<(), String> {
    let budget_seconds = crate::enemy::SEARCH_SECONDS + COMBAT_CLEAR_MARGIN_SECONDS;
    let max_steps = (budget_seconds / crate::test_app::STEP.as_secs_f32())
        .ceil()
        .checked_as::<usize>()
        .ok_or_else(|| format!("invalid combat-clear step budget for {budget_seconds}s"))?;
    for _ in 0..max_steps {
        app.update();
        if *app.world().resource::<CombatState>() == CombatState::Clear {
            return Ok(());
        }
        std::thread::yield_now();
    }
    Err(format!(
        "combat did not clear within {budget_seconds:.1}s ({max_steps} steps)"
    ))
}

pub(super) fn defeat_with_hit(app: &mut App, target: Entity) {
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(target).is_some());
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
        app.world().resource::<crate::content::Areas>(),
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
    let take_all = app
        .world_mut()
        .query::<(Entity, &LootAction)>()
        .iter(app.world())
        .find(|(_, action)| **action == LootAction::Take(0))
        .expect("corpse loot Take(0) button")
        .0;
    app.world_mut().trigger(pointer_click(take_all));
    tap_key(app, KeyCode::Escape, "");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_capture_scenarios_finish_and_create_valid_saves() {
        let names = scenario_names();
        assert!(!names.is_empty(), "at least one capture scenario expected");
        let temp_dir = TempDirGuard::new("plutonian-golden-capture-test")
            .unwrap_or_else(|error| panic!("could not create temp dir: {error}"));
        for name in names {
            let json_path = temp_dir.path().join(format!("{name}.json"));
            let save_path = temp_dir.path().join(format!("{name}.save"));
            capture(name, Some(&json_path))
                .unwrap_or_else(|error| panic!("capture scenario {name:?} failed: {error}"));
            crate::save::create_from_json(&json_path, &save_path).unwrap_or_else(|error| {
                panic!("create_from_json failed for scenario {name:?}: {error}")
            });
        }
    }
}
