//! Loading a golden JSON fixture through the screenshot run's isolated save slot.
use super::{ShotStep, fail};
use crate::{
    GameState,
    content::{Items, Npcs, Placements, Powers, Recipes, Skills},
    save::{RunSave, SaveSlot},
};
use bevy::{app::AppExit, ecs::system::SystemParam, prelude::*};
use std::{
    fs,
    path::{Path, PathBuf},
};

const CHECKPOINT_FILE: &str = "shots-checkpoint.save";

/// Owns the generated checkpoint in the screenshot run's isolated save slot.
pub(super) struct CheckpointFile(PathBuf);

impl Drop for CheckpointFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        if let Some(dir) = self.0.parent() {
            let _ = fs::remove_dir(dir);
        }
    }
}

/// Write `fixture` into the isolated slot as the run's checkpoint.
/// The fixture is only read.
pub(super) fn stage(slot: &SaveSlot, fixture: &Path) -> Result<CheckpointFile, String> {
    let directory = slot
        .directory()
        .ok_or("Missing isolated screenshot save slot")?;
    let checkpoint = CheckpointFile(directory.join(CHECKPOINT_FILE));
    crate::save::create_from_json(fixture, &checkpoint.0)
        .map_err(|error| format!("Could not stage {}: {error}", fixture.display()))?;
    Ok(checkpoint)
}

/// Loads the staged checkpoint the way the title screen loads a save.
#[derive(SystemParam)]
pub(super) struct CheckpointLoader<'w> {
    slot: ResMut<'w, SaveSlot>,
    run: ResMut<'w, RunSave>,
    items: Res<'w, Items>,
    shops: Res<'w, plutonian_game::content::Shops>,
    npcs: Res<'w, Npcs>,
    placements: Res<'w, Placements>,
    powers: Res<'w, Powers>,
    recipes: Res<'w, Recipes>,
    skills: Res<'w, Skills>,
    next: ResMut<'w, NextState<GameState>>,
}

impl CheckpointLoader<'_> {
    pub(super) fn load(&mut self) -> Result<(), String> {
        self.slot.refresh();
        let index = self
            .slot
            .entries
            .iter()
            .position(|entry| entry.path.ends_with(CHECKPOINT_FILE));
        let loaded = index.is_some_and(|index| {
            self.slot.load_into(
                index,
                &mut self.run,
                &self.items,
                &self.shops,
                &self.npcs,
                &self.placements,
                &self.powers,
                &self.recipes,
                &self.skills,
            )
        });
        if loaded {
            self.next.set(GameState::Loading);
            Ok(())
        } else {
            Err(self
                .slot
                .error()
                .unwrap_or("The isolated save slot has no readable fixture")
                .to_owned())
        }
    }
}

/// Present when a run starts from this fixture instead of a new game.
#[derive(Resource)]
pub(super) struct StartFromCheckpoint(pub(super) PathBuf);

/// Replaces the title walk-through: loads the staged checkpoint once.
pub(super) fn load_from_title(
    fixture: Res<StartFromCheckpoint>,
    mut loader: CheckpointLoader,
    mut step: ResMut<ShotStep>,
    mut exit: MessageWriter<AppExit>,
) {
    if *step != ShotStep::TitleReady {
        return;
    }
    match loader.load() {
        Ok(()) => *step = ShotStep::WaitPlaying,
        Err(error) => fail(
            &mut exit,
            format_args!("Could not load {}: {error}", fixture.0.display()),
        ),
    }
}
