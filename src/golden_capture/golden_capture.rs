use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::{
    combat::{CombatState, Dead, Hit},
    headless_harness::step_until,
    player::PlayerWorldExt,
    save::SaveSlot,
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
        run: super::worm_nest::capture_after_broodmother,
    },
    Scenario {
        name: "after-inn-cellar",
        run: super::after_inn_cellar::capture_after_inn_cellar,
    },
    Scenario {
        name: "after-old-relay",
        run: super::after_old_relay::capture_after_old_relay,
    },
    Scenario {
        name: "before-broodmother",
        run: super::worm_nest::capture_before_broodmother,
    },
    Scenario {
        name: "caravan-arrived",
        run: super::caravan_arrived::capture_caravan_arrived,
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
