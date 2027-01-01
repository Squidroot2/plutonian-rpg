use super::{
    OutputDir, SETTLE_FRAMES, capture_to,
    checkpoint::CheckpointLoader,
    fail,
    runner::{DriverSystems, track},
};
use crate::{
    content::{LocationId, Locations},
    desktop_automation::{CompactCapture, CompactSize},
    experience::{DiscoveredLocations, LastDiscovery, VisitedAreas},
    interaction::pointer_click,
    player::Player,
    player_menu::{MenuTab, PlayerMenu},
    save::{PlutonianDate, RespawnClock},
    ui::{
        map_ui::{MapSheet, SheetLink},
        menu_ui::PlayerMenuScreen,
    },
    world::AreaId,
};
use bevy::{
    app::AppExit, asset::io::file::FileAssetReader, prelude::*,
    render::view::screenshot::Screenshot,
};
use std::path::PathBuf;

const RELAY_FIXTURE: &str = "golden-saves/after-old-relay/after-old-relay.json";
const NIVALIS: LocationId = LocationId::new("nivalis");
const HUSHCAP_CAVERNS: LocationId = LocationId::new("hushcap_caverns");
const OLD_RELAY: LocationId = LocationId::new("old_relay");
const LAST_DISCOVERED_PREFIX: &str = "Last discovered: ";
const COMPACT_SIZE: CompactSize = CompactSize::new(640.0, Some(704.0));
const PARTLY_EXPLORED_DAY: u32 = 9;

/// The bed save the loaded Map views capture.
pub(super) fn relay_fixture() -> PathBuf {
    FileAssetReader::get_base_path().join(RELAY_FIXTURE)
}

/// Progress through the nine Map views. The checkpoint load at the
/// neighbor sheet leaves `OpenMap` in place across the Loading state,
/// so re-entering Playing reopens the Relay views instead of restarting.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    OpenMap(View),
    SettleMap(View, u8),
    WaitMapCapture(View, Entity),
}

/// Installs the Map driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Fresh,
    PartlyExplored,
    PartlyExploredCompact,
    TwoSheets,
    TwoSheetsCompact,
    NeighborSheet,
    NeighborSheetCompact,
    /// Carries the staged checkpoint's header day.
    RelayLoaded(u32),
    RelayLoadedCompact(u32),
}

impl View {
    fn filename(self) -> &'static str {
        match self {
            Self::Fresh => "map-fresh.png",
            Self::PartlyExplored => "map-partly-explored.png",
            Self::PartlyExploredCompact => "map-partly-explored-compact.png",
            Self::TwoSheets => "map-two-sheets.png",
            Self::TwoSheetsCompact => "map-two-sheets-compact.png",
            Self::NeighborSheet => "map-neighbor-sheet.png",
            Self::NeighborSheetCompact => "map-neighbor-sheet-compact.png",
            Self::RelayLoaded(_) => "map-relay-loaded.png",
            Self::RelayLoadedCompact(_) => "map-relay-loaded-compact.png",
        }
    }

    fn is_compact(self) -> bool {
        matches!(
            self,
            Self::PartlyExploredCompact
                | Self::TwoSheetsCompact
                | Self::NeighborSheetCompact
                | Self::RelayLoadedCompact(_)
        )
    }

    fn expected_day(self) -> u32 {
        match self {
            Self::Fresh => 0,
            Self::RelayLoaded(day) | Self::RelayLoadedCompact(day) => day,
            _ => PARTLY_EXPLORED_DAY,
        }
    }

    fn discoveries(self) -> &'static [LocationId] {
        match self {
            Self::Fresh => &[NIVALIS],
            Self::RelayLoaded(_) | Self::RelayLoadedCompact(_) => &[NIVALIS, OLD_RELAY],
            _ => &[NIVALIS, HUSHCAP_CAVERNS],
        }
    }

    fn sheet(self) -> AreaId {
        match self {
            Self::NeighborSheet | Self::NeighborSheetCompact => AreaId::ClaraAbbey,
            _ => AreaId::NivalisBasin,
        }
    }

    /// The discoveries named on the page: none lie on the neighbor's sheet.
    fn named(self) -> &'static [LocationId] {
        match self.sheet() {
            AreaId::NivalisBasin => self.discoveries(),
            _ => &[],
        }
    }

    fn latest(self) -> Option<LocationId> {
        match self {
            Self::Fresh | Self::RelayLoaded(_) | Self::RelayLoadedCompact(_) => None,
            _ => Some(HUSHCAP_CAVERNS),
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
            visible_text().any(|text| text == location.name) == self.named().contains(&location.id)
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

fn drive(
    mut step: ResMut<Step>,
    mut player: Single<
        (
            Entity,
            &DiscoveredLocations,
            &LastDiscovery,
            &mut VisitedAreas,
        ),
        With<Player>,
    >,
    (sheet, links): (Single<&MapSheet>, Query<(Entity, &SheetLink)>),
    (mut menu, mut menu_screen, mut clock, mut keys): (
        ResMut<PlayerMenu>,
        Query<(&mut Node, &ComputedNode), With<PlayerMenuScreen>>,
        ResMut<RespawnClock>,
        ResMut<ButtonInput<KeyCode>>,
    ),
    out_dir: Res<OutputDir>,
    captures: Query<(), With<Screenshot>>,
    texts: Query<(&Text, &InheritedVisibility, &ComputedNode)>,
    locations: Res<Locations>,
    mut loader: CheckpointLoader,
    (mut saved_screen_size, mut compact): (
        Local<Option<(Val, Val)>>,
        Local<Option<CompactCapture>>,
    ),
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let (entity, discovered, last, visited) = &mut *player;
    let entity = *entity;
    match *step {
        Step::WaitPlaying => {
            keys.release(KeyCode::Enter);
            menu.show(MenuTab::Map);
            *step = Step::SettleMap(View::Fresh, SETTLE_FRAMES);
        }
        Step::OpenMap(view) => {
            menu.show(MenuTab::Map);
            *step = Step::SettleMap(view, SETTLE_FRAMES);
        }
        Step::SettleMap(view, remaining)
            if menu.is_on(MenuTab::Map)
                && clock.day() == view.expected_day()
                && last.0 == view.latest()
                && sheet.0 == view.sheet()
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
                    *step = Step::WaitMapCapture(view, capture);
                }
            } else {
                *step = if remaining > 0 {
                    Step::SettleMap(view, remaining - 1)
                } else {
                    let capture = capture_to(&mut commands, &out_dir.0, view.filename());
                    Step::WaitMapCapture(view, capture)
                };
            }
        }
        Step::WaitMapCapture(view, capture) if captures.get(capture).is_err() => match view {
            View::Fresh => {
                let view = View::PartlyExplored;
                // Stage discovery and day 10 without moving the camera or sleeping.
                clock.set_day(PARTLY_EXPLORED_DAY);
                commands.entity(entity).insert((
                    DiscoveredLocations(view.discoveries().iter().copied().collect()),
                    LastDiscovery(view.latest()),
                ));
                *step = Step::SettleMap(view, SETTLE_FRAMES);
            }
            View::PartlyExplored => {
                *step = Step::SettleMap(View::PartlyExploredCompact, SETTLE_FRAMES);
            }
            View::PartlyExploredCompact => {
                restore_menu_screen(&mut menu_screen, &mut saved_screen_size);
                visited.0.insert(AreaId::ClaraAbbey);
                *step = Step::SettleMap(View::TwoSheets, SETTLE_FRAMES);
            }
            View::TwoSheets => {
                *step = Step::SettleMap(View::TwoSheetsCompact, SETTLE_FRAMES);
            }
            View::TwoSheetsCompact => {
                restore_menu_screen(&mut menu_screen, &mut saved_screen_size);
                let (link, _) = links
                    .iter()
                    .find(|(_, link)| link.0 == AreaId::ClaraAbbey)
                    .expect("a known neighbor is linked from the map");
                commands.trigger(pointer_click(link));
                *step = Step::SettleMap(View::NeighborSheet, SETTLE_FRAMES);
            }
            View::NeighborSheet => {
                *step = Step::SettleMap(View::NeighborSheetCompact, SETTLE_FRAMES);
            }
            View::NeighborSheetCompact => {
                restore_menu_screen(&mut menu_screen, &mut saved_screen_size);
                match loader.load() {
                    Ok(Some(day)) => *step = Step::OpenMap(View::RelayLoaded(day)),
                    Ok(None) => fail(
                        &mut exit,
                        "Could not read the Map checkpoint's day from its header",
                    ),
                    Err(error) => fail(
                        &mut exit,
                        format_args!("Could not load Map checkpoint: {error}"),
                    ),
                }
            }
            View::RelayLoaded(day) => {
                *step = Step::SettleMap(View::RelayLoadedCompact(day), SETTLE_FRAMES);
            }
            View::RelayLoadedCompact(_) => {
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
