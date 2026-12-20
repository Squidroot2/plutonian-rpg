use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, fail};
use crate::{
    GameState,
    content::{Items, LocationId, Locations, Placements, Powers},
    experience::{DiscoveredLocations, LastDiscovery},
    player::Player,
    save::{RunSave, SaveSlot},
    save_inspector,
    ui::menu_ui::{MenuTab, PlayerMenu},
};
use bevy::{
    app::AppExit, asset::io::file::FileAssetReader, prelude::*,
    render::view::screenshot::Screenshot,
};
use std::{fs, path::PathBuf};

const RELAY_FIXTURE: &str = "golden-saves/after-old-relay/after-old-relay.json";
const CHECKPOINT_FILE: &str = "map-after-old-relay.save";
const NIVALIS: LocationId = LocationId::new("nivalis");
const HUSHCAP_CAVERNS: LocationId = LocationId::new("hushcap_caverns");
const OLD_RELAY: LocationId = LocationId::new("old_relay");
const LAST_DISCOVERED_PREFIX: &str = "Last discovered: ";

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

pub(super) fn stage_checkpoint(slot: &SaveSlot) -> Result<CheckpointFile, String> {
    let directory = slot
        .directory()
        .ok_or("Missing isolated screenshot save slot")?;
    let checkpoint = CheckpointFile(directory.join(CHECKPOINT_FILE));
    let fixture = FileAssetReader::get_base_path().join(RELAY_FIXTURE);
    save_inspector::create(&fixture, &checkpoint.0)
        .map_err(|error| format!("Could not stage {}: {error}", fixture.display()))?;
    Ok(checkpoint)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    Fresh,
    PartlyExplored,
    RelayLoaded,
}

impl View {
    fn filename(self) -> &'static str {
        match self {
            Self::Fresh => "map-fresh.png",
            Self::PartlyExplored => "map-partly-explored.png",
            Self::RelayLoaded => "map-relay-loaded.png",
        }
    }

    fn discoveries(self) -> &'static [LocationId] {
        match self {
            Self::Fresh => &[NIVALIS],
            Self::PartlyExplored => &[NIVALIS, HUSHCAP_CAVERNS],
            Self::RelayLoaded => &[NIVALIS, OLD_RELAY],
        }
    }

    fn latest(self) -> Option<LocationId> {
        match self {
            Self::PartlyExplored => Some(HUSHCAP_CAVERNS),
            Self::Fresh | Self::RelayLoaded => None,
        }
    }

    fn ui_is_ready(
        self,
        locations: &Locations,
        texts: &Query<(&Text, &InheritedVisibility, &ComputedNode)>,
    ) -> bool {
        let visible_text = || {
            texts
                .iter()
                .filter(|(_, visibility, node)| visibility.get() && !node.is_empty())
                .map(|(text, _, _)| text.as_str())
        };
        if !locations.locations.iter().all(|location| {
            visible_text().any(|text| text == location.name)
                == self.discoveries().contains(&location.id)
        }) {
            return false;
        }
        let latest_name = locations
            .locations
            .iter()
            .find(|location| Some(location.id) == self.latest())
            .map(|location| location.name.as_str());
        visible_text().find_map(|text| text.strip_prefix(LAST_DISCOVERED_PREFIX)) == latest_name
    }
}

pub(super) fn drive(
    mut step: ResMut<ShotStep>,
    player: Single<(Entity, &DiscoveredLocations, &LastDiscovery), With<Player>>,
    mut menu: ResMut<PlayerMenu>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    out_dir: Res<OutputDir>,
    captures: Query<(), With<Screenshot>>,
    texts: Query<(&Text, &InheritedVisibility, &ComputedNode)>,
    (locations, items, placements, powers, recipes, skills): (
        Res<Locations>,
        Res<Items>,
        Res<Placements>,
        Res<Powers>,
        Res<crate::content::Recipes>,
        Res<crate::content::Skills>,
    ),
    mut slot: ResMut<SaveSlot>,
    mut run: ResMut<RunSave>,
    mut next: ResMut<NextState<GameState>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let (entity, discovered, last) = *player;
    match *step {
        ShotStep::WaitPlaying => {
            keys.release(KeyCode::Enter);
            menu.show(MenuTab::Map);
            *step = ShotStep::SettleMap(View::Fresh, SETTLE_FRAMES);
        }
        ShotStep::OpenMap(view) => {
            menu.show(MenuTab::Map);
            *step = ShotStep::SettleMap(view, SETTLE_FRAMES);
        }
        ShotStep::SettleMap(view, remaining)
            if menu.is_on(MenuTab::Map)
                && last.0 == view.latest()
                && discovered.0.len() == view.discoveries().len()
                && view
                    .discoveries()
                    .iter()
                    .all(|id| discovered.0.contains(id))
                && view.ui_is_ready(&locations, &texts) =>
        {
            *step = if remaining > 0 {
                ShotStep::SettleMap(view, remaining - 1)
            } else {
                let capture = capture_to(&mut commands, &out_dir.0, view.filename());
                ShotStep::WaitMapCapture(view, capture)
            };
        }
        ShotStep::WaitMapCapture(view, capture) if captures.get(capture).is_err() => match view {
            View::Fresh => {
                let view = View::PartlyExplored;
                // Set the actor's discovery state without moving the camera or awaiting a HUD notice.
                commands.entity(entity).insert((
                    DiscoveredLocations(view.discoveries().iter().copied().collect()),
                    LastDiscovery(view.latest()),
                ));
                *step = ShotStep::SettleMap(view, SETTLE_FRAMES);
            }
            View::PartlyExplored => {
                slot.refresh();
                let index = slot
                    .entries
                    .iter()
                    .position(|entry| entry.path.ends_with(CHECKPOINT_FILE));
                if index.is_some_and(|index| {
                    slot.load_into(
                        index,
                        &mut run,
                        &items,
                        &placements,
                        &powers,
                        &recipes,
                        &skills,
                    )
                }) {
                    next.set(GameState::Loading);
                    *step = ShotStep::OpenMap(View::RelayLoaded);
                } else {
                    let error = slot
                        .error()
                        .unwrap_or("The isolated save slot has no readable fixture");
                    fail(
                        &mut exit,
                        format_args!("Could not load Map checkpoint: {error}"),
                    );
                }
            }
            View::RelayLoaded => {
                exit.write(AppExit::Success);
            }
        },
        _ => {}
    }
}
