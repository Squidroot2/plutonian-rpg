use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, fail};
use crate::{
    GameState,
    content::{Items, LocationId, Locations, Placements, Powers},
    experience::{DiscoveredLocations, LastDiscovery},
    player::Player,
    player_menu::{MenuTab, PlayerMenu},
    save::{PlutonianDate, RespawnClock, RunSave, SaveSlot},
    smoke::compact_capture::{CompactCapture, CompactSize},
    ui::menu_ui::PlayerMenuScreen,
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
const COMPACT_SIZE: CompactSize = CompactSize::new(640.0, Some(704.0));
const PARTLY_EXPLORED_DAY: u32 = 9;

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
    crate::save::create_from_json(&fixture, &checkpoint.0)
        .map_err(|error| format!("Could not stage {}: {error}", fixture.display()))?;
    Ok(checkpoint)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    Fresh,
    PartlyExplored,
    PartlyExploredCompact,
    RelayLoaded,
    RelayLoadedCompact,
}

impl View {
    fn filename(self) -> &'static str {
        match self {
            Self::Fresh => "map-fresh.png",
            Self::PartlyExplored => "map-partly-explored.png",
            Self::PartlyExploredCompact => "map-partly-explored-compact.png",
            Self::RelayLoaded => "map-relay-loaded.png",
            Self::RelayLoadedCompact => "map-relay-loaded-compact.png",
        }
    }

    fn is_compact(self) -> bool {
        matches!(self, Self::PartlyExploredCompact | Self::RelayLoadedCompact)
    }

    fn expected_day(self) -> u32 {
        match self {
            Self::PartlyExplored | Self::PartlyExploredCompact => PARTLY_EXPLORED_DAY,
            Self::Fresh | Self::RelayLoaded | Self::RelayLoadedCompact => 0,
        }
    }

    fn discoveries(self) -> &'static [LocationId] {
        match self {
            Self::Fresh => &[NIVALIS],
            Self::PartlyExplored | Self::PartlyExploredCompact => &[NIVALIS, HUSHCAP_CAVERNS],
            Self::RelayLoaded | Self::RelayLoadedCompact => &[NIVALIS, OLD_RELAY],
        }
    }

    fn latest(self) -> Option<LocationId> {
        match self {
            Self::PartlyExplored | Self::PartlyExploredCompact => Some(HUSHCAP_CAVERNS),
            Self::Fresh | Self::RelayLoaded | Self::RelayLoadedCompact => None,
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
        let expected_date = PlutonianDate::from_day(self.expected_day()).to_string();
        if !visible_text().any(|text| text == expected_date) {
            return false;
        }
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
    (mut menu, mut menu_screen, mut clock, mut keys): (
        ResMut<PlayerMenu>,
        Query<(&mut Node, &ComputedNode), With<PlayerMenuScreen>>,
        ResMut<RespawnClock>,
        ResMut<ButtonInput<KeyCode>>,
    ),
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
    (mut saved_screen_size, mut compact): (
        Local<Option<(Val, Val)>>,
        Local<Option<CompactCapture>>,
    ),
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
                && clock.day() == view.expected_day()
                && last.0 == view.latest()
                && discovered.0.len() == view.discoveries().len()
                && view
                    .discoveries()
                    .iter()
                    .all(|id| discovered.0.contains(id))
                && view.ui_is_ready(&locations, &texts) =>
        {
            if view.is_compact() {
                let Ok((mut screen, computed)) = menu_screen.single_mut() else {
                    return;
                };
                let gate = compact.get_or_insert_with(|| {
                    *saved_screen_size = Some((screen.width, screen.height));
                    let gate = CompactCapture::new(COMPACT_SIZE, SETTLE_FRAMES);
                    gate.resize_node(&mut screen);
                    gate
                });
                if gate.tick_settle() {
                    gate.assert_layout(computed, "the map menu screen");
                    *compact = None;
                    let capture = capture_to(&mut commands, &out_dir.0, view.filename());
                    *step = ShotStep::WaitMapCapture(view, capture);
                }
            } else {
                *step = if remaining > 0 {
                    ShotStep::SettleMap(view, remaining - 1)
                } else {
                    let capture = capture_to(&mut commands, &out_dir.0, view.filename());
                    ShotStep::WaitMapCapture(view, capture)
                };
            }
        }
        ShotStep::WaitMapCapture(view, capture) if captures.get(capture).is_err() => match view {
            View::Fresh => {
                let view = View::PartlyExplored;
                // Stage discovery and day 10 without moving the camera or sleeping.
                clock.set_day(PARTLY_EXPLORED_DAY);
                commands.entity(entity).insert((
                    DiscoveredLocations(view.discoveries().iter().copied().collect()),
                    LastDiscovery(view.latest()),
                ));
                *step = ShotStep::SettleMap(view, SETTLE_FRAMES);
            }
            View::PartlyExplored => {
                *step = ShotStep::SettleMap(View::PartlyExploredCompact, SETTLE_FRAMES);
            }
            View::PartlyExploredCompact => {
                restore_menu_screen(&mut menu_screen, &mut saved_screen_size);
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
                *step = ShotStep::SettleMap(View::RelayLoadedCompact, SETTLE_FRAMES);
            }
            View::RelayLoadedCompact => {
                restore_menu_screen(&mut menu_screen, &mut saved_screen_size);
                exit.write(AppExit::Success);
            }
        },
        _ => {}
    }
}

fn restore_menu_screen(
    menu_screen: &mut Query<(&mut Node, &ComputedNode), With<PlayerMenuScreen>>,
    saved: &mut Option<(Val, Val)>,
) {
    if let (Some((width, height)), Ok((mut screen, _))) = (saved.take(), menu_screen.single_mut()) {
        screen.width = width;
        screen.height = height;
    }
}
