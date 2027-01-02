//! Authored export requirements without a gameplay counterpart.

use plutonian_asset_contracts::crossing::FLATS_MODEL;
use plutonian_asset_contracts::models::{
    CLARA_ABBEY_MODEL, CLARA_PASS_MODEL, ICE_VAULT_MODEL, INN_CELLAR_MODEL, JAW_TRAP_ARMED_MODEL,
    JAW_TRAP_SPRUNG_MODEL, METHANE_MINE_MODEL, METHANE_TRIP_MINE_ARMED_MODEL, OUTPOST_MODEL,
    RELAY_MODEL, SOUTH_BASIN_MODEL, THOLIN_BURROW_MODEL, TRAPPER_PASS_MODEL, TRAPPER_RIDGE_MODEL,
    WORM_NEST_INTERIOR_MODEL,
};
use plutonian_content::ItemKind;

pub(super) const DURATION_TOLERANCE_S: f32 = 0.001;
pub(super) const POSITION_TOLERANCE_M: f32 = 0.001;
pub(super) const ACTOR_DEATH_DURATION_S: f32 = 1.0;

pub(super) struct AreaRequirements {
    pub visual: &'static str,
    pub bodies: &'static [&'static str],
    pub homes: &'static [Home],
}

pub(super) struct Home {
    pub name: &'static str,
    pub beds: usize,
}

pub(super) const VILLAGE_PREFIX: &str = "Village solid ";
pub(super) const SOLID_NAME_MARKER: &str = " solid ";
pub(super) const WAYSTONE_PREFIX: &str = "Waystone";
pub(super) const WAYSTONE_LAMP_PREFIX: &str = "Waystone lamp";
pub(super) const RETIRED_OUTPOST_PREFIXES: &[&str] = &["Habitat ", "Lit doorway"];

pub(super) const AREAS: &[AreaRequirements] = &[
    AreaRequirements {
        visual: OUTPOST_MODEL,
        bodies: &[
            "Perimeter solid Shelf cliffs",
            "Perimeter solid Basin west cliffs",
            "Perimeter solid Cavern headwall",
            "Perimeter solid Gate lift housing",
            "Perimeter solid Gate header",
            "Perimeter solid Gate east buttress",
            "Perimeter solid Gate west buttress",
            "Perimeter solid Gate east infill",
            "Perimeter solid Gate west infill",
            "Perimeter solid Gate east jamb",
            "Perimeter solid Gate west jamb",
            "Worm nest solid descent burrow",
            "Ice vault spur solid High ice",
            "Ice vault spur solid vault mouth",
            "Beacon trail solid High ice",
            "Beacon trail solid crags",
            "Training solid fissure walls",
            "Training solid fissure floor",
            "Training solid fissure ramp",
            "Training solid approach entry pylon",
            "Training solid narrow takeoff pylon",
            "Training solid narrow landing pylon",
            "Training solid far bank turn pylon",
            "Training solid wide takeoff pylon",
            "Training solid wide landing pylon",
            "Training solid return slope exit pylon",
            "Training solid return landing pylon",
            "Training solid narrow takeoff north post",
            "Training solid narrow landing south post",
            "Training solid wide takeoff north post",
            "Training solid wide landing south post",
            "Training solid return slope east post",
            "Training solid gear bench",
        ],
        homes: &[
            Home {
                name: "Family",
                beds: 2,
            },
            Home {
                name: "Workshop",
                beds: 1,
            },
            Home {
                name: "Orla",
                beds: 1,
            },
            Home {
                name: "Keeper",
                beds: 1,
            },
            Home {
                name: "Barracks",
                beds: 2,
            },
        ],
    },
    AreaRequirements {
        visual: FLATS_MODEL,
        bodies: &[
            "Flats solid Floor",
            "Flats solid Charon overlook",
            "Flats solid Inn roof",
            "Flats solid Inn bed frame",
            "Flats solid Inn bed frame.001",
            "Flats solid Inn bed frame.002",
            "Flats solid Inn partition",
            "Flats solid Inn room wall",
            "Flats solid Inn storeroom roof",
            "Flats solid Inn cellar hatch",
            "Flats solid Ilo tent west wall",
            "Flats solid Ilo tent east wall",
            "Flats solid Ilo tent south wall",
            "Flats solid Ilo tent west roof",
            "Flats solid Ilo tent east roof",
            "Flats solid Ilo cot frame",
            "Flats solid Ilo ledger stand",
            "Flats solid Methane seam bank 0",
            "Perimeter solid Listening Flats cliffs",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: RELAY_MODEL,
        bodies: &[
            "Old relay solid Vestibule floor",
            "Old relay solid Vestibule ceiling",
            "Old relay solid Grand descent ramp",
            "Old relay solid Concourse floor",
            "Old relay solid Concourse ceiling",
            "Old relay solid Concourse pylon 1",
            "Old relay solid Concourse pylon 2",
            "Old relay solid Concourse pylon 3",
            "Old relay solid Concourse pylon 4",
            "Old relay solid Conduit corridor floor",
            "Old relay solid Conduit corridor ceiling",
            "Old relay solid East descent ramp",
            "Old relay solid Generator vault floor",
            "Old relay solid Generator vault ceiling",
            "Old relay solid Generator turbine south",
            "Old relay solid Generator turbine north",
            "Old relay solid North ascent ramp",
            "Old relay solid Maintenance deck floor",
            "Old relay solid Maintenance balcony floor",
            "Old relay solid Maintenance deck ceiling",
            "Old relay solid Service return floor",
            "Old relay solid Service return ceiling",
            "Old relay solid Crew quarters floor",
            "Old relay solid Crew quarters ceiling",
            "Old relay solid Ice breach floor",
            "Old relay solid Ice breach ceiling",
            "Old relay solid Observation alcove floor",
            "Old relay solid Observation alcove ceiling",
            "Old relay solid Observation window sill",
            "Old relay solid Observation window lintel",
            "Old relay solid Observation mullion 1",
            "Old relay solid Observation mullion 2",
            "Old relay solid Observation mullion 3",
            "Old relay solid Observation mullion 4",
            "Old relay solid Observation mullion 5",
            "Old relay solid Gate passage floor",
            "Old relay solid Gate passage ceiling",
            "Old relay solid Archive floor",
            "Old relay solid Archive ceiling",
            "Old relay solid Archive dais",
            "Old relay solid Archive dais ramp",
            "Old relay solid Archive service console",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: SOUTH_BASIN_MODEL,
        bodies: &[
            "South Basin shelf",
            "South Basin blind ridge",
            "South Basin solid Guide mushroom stalk",
            "Hushcap Caverns shell",
            "Entrance cover",
            "First chamber buttress",
            "Split chamber column",
            "West passage cover",
            "Gallery screen",
            "Gallery low cover",
            "Gallery vault pillar",
            "South Basin ice fin",
            "South Basin ice fin.001",
            "South Basin ice fin.002",
            "South Basin ice fin.003",
            "South Basin ice fin.004",
            "South Basin ice fin.005",
            "South Basin ice fin.006",
            "South Basin ice fin.007",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: WORM_NEST_INTERIOR_MODEL,
        bodies: &[
            "Worm nest interior solid Vestibule floor",
            "Worm nest interior solid Vestibule ceiling",
            "Worm nest interior solid Burrow gallery floor",
            "Worm nest interior solid Burrow gallery ceiling",
            "Worm nest interior solid West alcove floor",
            "Worm nest interior solid Side pocket floor",
            "Worm nest interior solid Vaulted cavern floor",
            "Worm nest interior solid Vaulted cavern ceiling",
            "Worm nest interior solid Approach bend floor",
            "Worm nest interior solid Reveal throat floor",
            "Worm nest interior solid Approach bastion",
            "Worm nest interior solid Brood chamber floor",
            "Worm nest interior solid Brood chamber ceiling",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: INN_CELLAR_MODEL,
        bodies: &[
            "Inn cellar solid Vestibule floor",
            "Inn cellar solid Vestibule ceiling",
            "Inn cellar solid Descent ramp",
            "Inn cellar solid Charge lane floor",
            "Inn cellar solid Charge lane ceiling",
            "Inn cellar solid Fin gallery floor",
            "Inn cellar solid Fin gallery ceiling",
            "Inn cellar solid Cold fin west-south",
            "Inn cellar solid Cold fin east-mid",
            "Inn cellar solid Cold fin west-north",
            "Inn cellar solid Infestation vault floor",
            "Inn cellar solid Infestation vault ceiling",
            "Inn cellar solid Vault cover west",
            "Inn cellar solid Vault cover east",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: CLARA_ABBEY_MODEL,
        bodies: &[
            "Abbey solid High ice",
            "Abbey solid Pass fins",
            "Abbey solid Order cairns",
            "Abbey solid House walls",
            "Abbey solid House floors",
            "Abbey solid House roofs",
            "Abbey solid Furnishings",
            "Abbey solid Guest bed",
            "Abbey solid Fellow cairns",
            "Abbey solid Field note stands",
            "Abbey solid Clan rigs",
            "Abbey solid Mine tailings",
            "Abbey solid Mine adit",
            "Abbey solid Mine side shaft",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: METHANE_MINE_MODEL,
        bodies: &[
            "Mine solid Rock floor",
            "Mine solid Rock roof",
            "Mine solid Rock walls",
            "Mine solid Haulage frames",
            "Mine solid Adit mouth",
            "Mine solid Cavern pillars",
            "Mine solid Methane seams",
            "Mine solid Cavern cover",
            "Mine solid Bunkhouse",
            "Mine solid Bunkhouse cot",
            "Mine solid Holding gallery",
            "Mine solid Side shaft",
            "Mine solid Shaft mouth",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: ICE_VAULT_MODEL,
        bodies: &[
            "Ice vault solid Ice floor",
            "Ice vault solid Ice roof",
            "Ice vault solid Ice walls",
            "Ice vault solid Vault mouth",
            "Ice vault solid Ice piers",
            "Ice vault solid Supply crates",
            "Ice vault solid Cargo sleds",
            "Ice vault solid Staging racks",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: THOLIN_BURROW_MODEL,
        bodies: &[
            "Burrow solid Rock floor",
            "Burrow solid Rock roof",
            "Burrow solid Rock walls",
            "Burrow solid Mouth stones",
            "Burrow solid Chamber column",
            "Burrow solid Vent craters",
            "Burrow solid Crystal footings",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: CLARA_PASS_MODEL,
        bodies: &["Pass solid Pass fins"],
        homes: &[],
    },
    AreaRequirements {
        visual: TRAPPER_RIDGE_MODEL,
        bodies: &[
            "Ridge solid Fractured ice",
            "Ridge solid Pass slabs",
            "Ridge solid Ice fins",
            "Ridge solid Trapper camp",
            "Ridge solid Trapper cot",
            "Ridge solid Methane seam",
            "Ridge solid Salvage sled",
            "Ridge solid Burrow mouth",
            "Ridge solid Haul pylons",
            "Ridge solid Flanking ledges",
            "Ridge solid Basin cover",
            "Ridge solid Basin pylons",
            "Ridge solid Snare rig base",
        ],
        homes: &[],
    },
    AreaRequirements {
        visual: TRAPPER_PASS_MODEL,
        bodies: &[
            "Trapper pass solid Pass slabs",
            "Trapper pass solid Turnoff mast",
        ],
        homes: &[],
    },
];

pub(super) const HOME_BODY_SUFFIXES: &[&str] = &[
    "deck",
    "left jamb",
    "right jamb",
    "lintel",
    "threshold ramp",
    "crown",
];

pub(super) const GATE_LEAF: &str = "Nivalis gate leaf";
pub(super) const GATE_CHILDREN: usize = 7;
/// Gate trim protrudes behind the runtime cuboid.
pub(super) const GATE_BACK_Z_M: f32 = -0.74;
pub(super) const VELLIK_LEG_PREFIX: &str = "Vellik Leg ";
pub(super) const WAGON_WHEELS: usize = 4;
pub(super) const OUTCROP_MAX_SIZE_M: glam::Vec3 = glam::Vec3::new(1.5, 1.2, 1.5);

pub(super) const LOOSE_PICKUP_CENTER_TOLERANCES: &[(ItemKind, f32)] = &[
    (ItemKind::WormMeat, POSITION_TOLERANCE_M),
    (ItemKind::CentiwormChitin, POSITION_TOLERANCE_M),
    (ItemKind::GulletMembrane, POSITION_TOLERANCE_M),
    (ItemKind::FrostPuffEye, POSITION_TOLERANCE_M),
    (ItemKind::RoachMeat, POSITION_TOLERANCE_M),
    (ItemKind::Mycelium, 0.08),
    (ItemKind::Tuber, POSITION_TOLERANCE_M),
    (ItemKind::TholinResin, POSITION_TOLERANCE_M),
    (ItemKind::FrostCrystal, POSITION_TOLERANCE_M),
    (ItemKind::BasaltCord, POSITION_TOLERANCE_M),
    (ItemKind::MethaneIce, POSITION_TOLERANCE_M),
    (ItemKind::JawTrap, POSITION_TOLERANCE_M),
    (ItemKind::MethaneTripMine, POSITION_TOLERANCE_M),
];

/// Floor space a trap fixture may fill around its base origin,
/// inside the 1.1 m it is set down from the player.
pub(super) const TRAP_FIXTURE_MAX_SIZE_M: glam::Vec3 = glam::Vec3::new(1.1, 0.6, 1.1);
pub(super) const TRAP_FIXTURE_MODELS: [&str; 3] = [
    JAW_TRAP_ARMED_MODEL,
    JAW_TRAP_SPRUNG_MODEL,
    METHANE_TRIP_MINE_ARMED_MODEL,
];

pub(super) const LEGS: [&str; 2] = ["leg-1", "leg1"];
pub(super) const SPEAR_HANDS: [SpearHand; 2] = [
    SpearHand {
        wrap: "Rear hand wrap",
        rest_center: [-0.42, -0.05, 0.02],
    },
    SpearHand {
        wrap: "Forward hand wrap",
        rest_center: [0.42, -0.05, 0.02],
    },
];
pub(super) struct SpearHand {
    pub wrap: &'static str,
    pub rest_center: [f32; 3],
}

pub(super) const SWORD_HILT_WRAP: &str = "Hand wrap";
pub(super) const GRIP_HEIGHT_M: std::ops::RangeInclusive<f32> = 0.70..=0.95;
pub(super) const SHAFT_SIDE_LIMIT_M: f32 = -0.2;
pub(super) const SHAFT_OUTWARD_LIMIT: f32 = -0.2;
pub(super) const LEAD_SHOE_REST_M: [f32; 3] = [0.15, 0.10, 0.09];
pub(super) const LEAD_SHOE_ADVANCE_M: f32 = 0.22;
pub(super) const LEAD_SHOE_VERTICAL_TOLERANCE_M: f32 = 0.06;
pub(super) const ELBOW_FRONT_CLEARANCE_M: f32 = 0.38;
pub(super) const ELBOW_SIDE_CLEARANCE_M: f32 = 0.42;
pub(super) const HAND_WRAP_TOLERANCE_M: f32 = 0.015;
pub(super) const SPEAR_WINDUP_FRAME: u32 = 3;
pub(super) const SPEAR_WINDUP_TRAVEL_M: f32 = 0.25;
pub(super) const SPEAR_IMPACT_TRAVEL_M: f32 = 0.45;
pub(super) const SWORD_CHAMBER_FRAME: u32 = 2;
pub(super) const SWORD_IMPACT_TRAVEL_M: f32 = 0.4;
