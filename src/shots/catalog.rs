//! The screenshot suites `plutonian-shots` offers.
//! Parsing and help are both generated from these descriptors.

use super::{arbitrary, shots::ShotSuite};

/// One selectable screenshot suite.
#[derive(Debug, PartialEq)]
pub(super) struct Descriptor {
    /// The exact argument that selects the suite; `None` for the default.
    pub(super) flag: Option<&'static str>,
    pub(super) description: &'static str,
    /// The runner's identifier for the suite.
    pub(super) key: ShotSuite,
}

const fn named(flag: &'static str, key: ShotSuite, description: &'static str) -> Descriptor {
    Descriptor {
        flag: Some(flag),
        description,
        key,
    }
}

/// The run made when no suite is selected.
pub(super) static DOCUMENTATION: Descriptor = Descriptor {
    flag: None,
    description: "Capture the documentation and README screenshots.",
    key: ShotSuite::Documentation,
};

/// Caller-specified views, selected by `--view`.
pub(super) static ARBITRARY: Descriptor =
    named("--view", ShotSuite::Arbitrary, arbitrary::VIEW_USAGE);

/// Every suite selected by a flag of its own, in help order.
pub(super) static NAMED: &[Descriptor] = &[
    named(
        "--map",
        ShotSuite::Map,
        "Capture only the Map tab: map-fresh.png, map-partly-explored.png, map-partly-explored-compact.png, map-two-sheets.png, map-two-sheets-compact.png, map-neighbor-sheet.png, map-neighbor-sheet-compact.png, map-relay-loaded.png, map-relay-loaded-compact.png.",
    ),
    named(
        "--cast",
        ShotSuite::Cast,
        "Capture Crystal Bolt from windup to flight in Nivalis (cast-before-release.png, cast-release.png, cast-in-flight.png), then every outward Power on the unlit Flats (cast-dim-<power>.png).",
    ),
    named(
        "--bombs",
        ShotSuite::Bombs,
        "Capture Methane Bomb and Frost Bomb lobbed arcs, detonation cues in dim light, and HUD slot icons.",
    ),
    named(
        "--crafting",
        ShotSuite::Crafting,
        "Check and capture the crafting station and cooking pot menus.",
    ),
    named(
        "--creation",
        ShotSuite::Creation,
        "Capture the character creation screen at 1280x800 and at ultrawide (1400x600) and narrow (560x800) window shapes.",
    ),
    named(
        "--worm-nest",
        ShotSuite::WormNest,
        "Capture the Worm Nest surface entrance and staged interior rooms.",
    ),
    named(
        "--inn-cellar",
        ShotSuite::InnCellar,
        "Capture the Crossing Inn storeroom and staged cellar infestation sequence.",
    ),
    named(
        "--clara-abbey",
        ShotSuite::ClaraAbbey,
        "Capture the pass, ridge, abbey rooms, Fellow's trail, hunting camp, and map panel.",
    ),
    named(
        "--trapper-ridge",
        ShotSuite::TrapperRidge,
        "Capture the inn crossroads, approach ridge, Trapper's camp, burrow mouth, haul trail, both snare rig states, and map panel.",
    ),
    named(
        "--relay",
        ShotSuite::Relay,
        "Capture the Old Relay vestibule, maintenance wing, and archive.",
    ),
    named(
        "--power-cavern",
        ShotSuite::PowerCavern,
        "Capture the power-core cavern entrance and plinth under game lighting.",
    ),
    named(
        "--roster",
        ShotSuite::Roster,
        "Capture every named Plutonian for the recognition review: named lineups, then shuffled label-free views with their answers in roster-key.csv.",
    ),
    named(
        "--outfits",
        ShotSuite::Outfits,
        "Compare Clan and settlement outfits on every build in both lighting conditions.",
    ),
    named(
        "--swatches",
        ShotSuite::Swatches,
        "Capture every player colour choice, one surface per lineup, front and rear in lit and dark conditions.",
    ),
    named(
        "--quest-hud",
        ShotSuite::QuestHud,
        "Capture the tracked quest HUD and the Rest Before the Relay Quest Log entry.",
    ),
    named(
        "--sleep-allocation",
        ShotSuite::SleepAllocation,
        "Capture normal (1280x800) and compact (640x704) sleep allocation screen layouts.",
    ),
    named(
        "--orbit",
        ShotSuite::Orbit,
        "Verify and capture the native Bevy Orbit graph at desktop, scaled, and compact layouts.",
    ),
    named(
        "--settings",
        ShotSuite::Settings,
        "Capture every Settings page at normal (1280x800) and compact (640x704) panel sizes, plus the last Keybinds row and the Restore defaults confirmation prompt.",
    ),
    named(
        "--dialogue",
        ShotSuite::Dialogue,
        "Capture conversations: Nemi's topics and a reply, after leaving, a large UI scale, and the Innkeeper.",
    ),
];
