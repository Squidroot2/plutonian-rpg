//! The screenshot suites `plutonian-shots` offers.
//! Parsing and help are both generated from these descriptors.

use super::{
    arbitrary, bombs, cast, crafting, dialogue, documentation, inn_cellar, legacy, map, orbit,
    outdoor_area, power_cavern, quest_hud, relay, roster,
    runner::{DriverSystems, track_existing},
    settings, sleep_allocation,
    startup::{Entry, Startup},
    worm_nest,
};
use bevy::prelude::*;
use std::path::PathBuf;

/// Which screenshot suite is running; drivers that share an installer
/// (roster, outdoor area) read it to pick their tour.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShotSuite {
    #[default]
    Documentation,
    Map,
    Cast,
    Bombs,
    Crafting,
    WormNest,
    InnCellar,
    ClaraAbbey,
    TrapperRidge,
    Relay,
    PowerCavern,
    Roster,
    Outfits,
    Swatches,
    Creation,
    QuestHud,
    SleepAllocation,
    Orbit,
    Settings,
    Dialogue,
    Arbitrary,
}

/// One selectable screenshot suite.
#[derive(Debug)]
pub(super) struct Descriptor {
    /// The exact argument that selects the suite; `None` for the default.
    pub(super) flag: Option<&'static str>,
    pub(super) description: &'static str,
    /// The suite's identity, which the roster and outdoor drivers also read.
    pub(super) key: ShotSuite,
    /// Adds the suite's own driver; only the selected suite's is called.
    pub(super) install: fn(&mut App),
    pub(super) launch: Launch,
}

/// Function pointers do not compare reliably, so the key is the identity.
impl PartialEq for Descriptor {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

/// How a suite's app differs from a normal capture run.
#[derive(Debug, Clone, Copy)]
pub(super) struct Launch {
    /// How the run gets past the title screen.
    pub(super) entry: Entry,
    /// Keep updating while the window is unfocused, for timed effects.
    pub(super) continuous_updates: bool,
    pub(super) show_fps: bool,
    /// Let the suite change the window's shape.
    pub(super) resizable_window: bool,
    /// A save staged for the driver to load later.
    pub(super) fixture: Option<fn() -> PathBuf>,
}

impl Launch {
    const NORMAL: Self = Self {
        entry: Entry::NewGame,
        continuous_updates: false,
        show_fps: false,
        resizable_window: false,
        fixture: None,
    };
    const CONTINUOUS: Self = Self {
        continuous_updates: true,
        ..Self::NORMAL
    };
    const SHOW_FPS: Self = Self {
        show_fps: true,
        ..Self::NORMAL
    };
}

const fn named(
    flag: &'static str,
    key: ShotSuite,
    install: fn(&mut App),
    description: &'static str,
) -> Descriptor {
    Descriptor {
        flag: Some(flag),
        description,
        key,
        install,
        launch: Launch::NORMAL,
    }
}

impl Descriptor {
    const fn launched(mut self, launch: Launch) -> Self {
        self.launch = launch;
        self
    }
}

fn install_outdoor_area(app: &mut App) {
    legacy::track(app);
    app.add_systems(
        PreUpdate,
        outdoor_area::drive.in_set(DriverSystems::PlayingInput),
    );
}

fn install_roster(app: &mut App) {
    legacy::track(app);
    app.add_systems(PreUpdate, roster::drive.in_set(DriverSystems::PlayingInput));
}

fn install_creation_only(app: &mut App) {
    track_existing::<Startup>(app);
}

/// The run made when no suite is selected.
pub(super) static DOCUMENTATION: Descriptor = Descriptor {
    flag: None,
    description: "Capture the documentation and README screenshots.",
    key: ShotSuite::Documentation,
    install: documentation::install,
    launch: Launch {
        entry: Entry::Documentation,
        ..Launch::SHOW_FPS
    },
};

/// Caller-specified views, selected by `--view`.
pub(super) static ARBITRARY: Descriptor = named(
    "--view",
    ShotSuite::Arbitrary,
    |app| {
        legacy::track(app);
        app.add_systems(
            PreUpdate,
            arbitrary::drive.in_set(DriverSystems::PlayingInput),
        );
    },
    arbitrary::VIEW_USAGE,
);

/// Every suite selected by a flag of its own, in help order.
pub(super) static NAMED: &[Descriptor] = &[
    named(
        "--map",
        ShotSuite::Map,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, map::drive.in_set(DriverSystems::PlayingInput));
        },
        "Capture only the Map tab: map-fresh.png, map-partly-explored.png, map-partly-explored-compact.png, map-two-sheets.png, map-two-sheets-compact.png, map-neighbor-sheet.png, map-neighbor-sheet-compact.png, map-relay-loaded.png, map-relay-loaded-compact.png.",
    )
    .launched(Launch {
        fixture: Some(map::relay_fixture),
        ..Launch::NORMAL
    }),
    named(
        "--cast",
        ShotSuite::Cast,
        |app| {
            legacy::track(app);
            app.add_systems(
                PreUpdate,
                cast::drive_input.in_set(DriverSystems::PlayingInput),
            )
            .add_systems(
                PostUpdate,
                cast::drive_captures.in_set(DriverSystems::PlayingCapture),
            );
        },
        "Capture Crystal Bolt from windup to flight in Nivalis (cast-before-release.png, cast-release.png, cast-in-flight.png), then every outward Power on the unlit Flats (cast-dim-<power>.png).",
    )
    .launched(Launch {
        entry: Entry::MysticNewGame,
        ..Launch::CONTINUOUS
    }),
    named(
        "--bombs",
        ShotSuite::Bombs,
        |app| {
            legacy::track(app);
            app.add_systems(
                PreUpdate,
                bombs::drive_input.in_set(DriverSystems::PlayingInput),
            )
            .add_systems(
                PostUpdate,
                bombs::drive_captures.in_set(DriverSystems::PlayingCapture),
            );
        },
        "Capture Methane Bomb and Frost Bomb lobbed arcs, detonation cues in dim light, and HUD slot icons.",
    )
    .launched(Launch::CONTINUOUS),
    named(
        "--crafting",
        ShotSuite::Crafting,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, crafting::drive.in_set(DriverSystems::AnyStateInput));
        },
        "Check and capture the crafting station and cooking pot menus.",
    ),
    named(
        "--creation",
        ShotSuite::Creation,
        install_creation_only,
        "Capture the character creation screen at 1280x800 and at ultrawide (1400x600) and narrow (560x800) window shapes.",
    )
    .launched(Launch {
        entry: Entry::CreationOnly,
        resizable_window: true,
        ..Launch::NORMAL
    }),
    named(
        "--worm-nest",
        ShotSuite::WormNest,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, worm_nest::drive.in_set(DriverSystems::PlayingInput));
        },
        "Capture the Worm Nest surface entrance and staged interior rooms.",
    ),
    named(
        "--inn-cellar",
        ShotSuite::InnCellar,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, inn_cellar::drive.in_set(DriverSystems::PlayingInput));
        },
        "Capture the Crossing Inn storeroom and staged cellar infestation sequence.",
    ),
    named(
        "--clara-abbey",
        ShotSuite::ClaraAbbey,
        install_outdoor_area,
        "Capture the pass, ridge, abbey rooms, Fellow's trail, hunting camp, and map panel.",
    ),
    named(
        "--trapper-ridge",
        ShotSuite::TrapperRidge,
        install_outdoor_area,
        "Capture the inn crossroads, approach ridge, Trapper's camp, burrow mouth, haul trail, both snare rig states, and map panel.",
    ),
    named(
        "--relay",
        ShotSuite::Relay,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, relay::drive.in_set(DriverSystems::PlayingInput));
        },
        "Capture the Old Relay vestibule, maintenance wing, and archive.",
    ),
    named(
        "--power-cavern",
        ShotSuite::PowerCavern,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, power_cavern::drive.in_set(DriverSystems::PlayingInput));
        },
        "Capture the power-core cavern entrance and plinth under game lighting.",
    ),
    named(
        "--roster",
        ShotSuite::Roster,
        install_roster,
        "Capture every named Plutonian for the recognition review: named lineups, then shuffled label-free views with their answers in roster-key.csv.",
    ),
    named(
        "--outfits",
        ShotSuite::Outfits,
        install_roster,
        "Compare Clan and settlement outfits on every build in both lighting conditions.",
    ),
    named(
        "--swatches",
        ShotSuite::Swatches,
        install_roster,
        "Capture every player colour choice, one surface per lineup, front and rear in lit and dark conditions.",
    ),
    named(
        "--quest-hud",
        ShotSuite::QuestHud,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, quest_hud::drive.in_set(DriverSystems::PlayingInput));
        },
        "Capture the tracked quest HUD and the Rest Before the Relay Quest Log entry.",
    )
    .launched(Launch::SHOW_FPS),
    named(
        "--sleep-allocation",
        ShotSuite::SleepAllocation,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, sleep_allocation::drive.in_set(DriverSystems::AnyStateInput));
        },
        "Capture normal (1280x800) and compact (640x704) sleep allocation screen layouts.",
    ),
    named(
        "--orbit",
        ShotSuite::Orbit,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, orbit::drive.in_set(DriverSystems::AnyStateInput));
        },
        "Verify and capture the native Bevy Orbit graph at desktop, scaled, and compact layouts.",
    ),
    named(
        "--settings",
        ShotSuite::Settings,
        settings::install,
        "Capture every Settings page at normal (1280x800) and compact (640x704) panel sizes, plus the last Keybinds row and the Restore defaults confirmation prompt.",
    )
    .launched(Launch {
        entry: Entry::SettingsOnly,
        ..Launch::NORMAL
    }),
    named(
        "--dialogue",
        ShotSuite::Dialogue,
        |app| {
            legacy::track(app);
            app.add_systems(PreUpdate, dialogue::drive.in_set(DriverSystems::PlayingInput));
        },
        "Capture conversations: Nemi's topics and a reply, after leaving, a large UI scale, and the Innkeeper.",
    ),
];
