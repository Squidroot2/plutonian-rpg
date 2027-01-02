use super::outdoor_area::{Leg, Shot, Tour};
use crate::world::AreaId;
use bevy::prelude::*;

/// The mine lies beyond Clara Abbey, so its tour crosses that Area first.
pub(super) const TOUR: Tour = Tour {
    surface: &[],
    legs: &[
        Leg {
            entrance: "clara_pass_entrance",
            area: AreaId::ClaraAbbey,
            shots: &APPROACH_SHOTS,
        },
        Leg {
            entrance: "methane_mine_adit_entrance",
            area: AreaId::MethaneMine,
            shots: &WORKINGS_SHOTS,
        },
    ],
    map_file: "mine-map.png",
};

const APPROACH_SHOTS: [Shot; 6] = [
    Shot {
        file: "mine-trailhead.png",
        probe: Vec3::new(72.0, 10.5, 209.0),
        look_at: Vec3::new(100.0, 8.0, 200.0),
        pitch: 0.05,
        distance: 5.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-far-shelf.png",
        probe: Vec3::new(150.0, 8.5, 173.0),
        look_at: Vec3::new(178.0, 6.5, 186.0),
        pitch: 0.04,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-work-lamps.png",
        probe: Vec3::new(232.0, 6.6, 235.0),
        look_at: Vec3::new(324.0, 10.0, 212.0),
        pitch: 0.01,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-adit.png",
        probe: Vec3::new(300.0, 5.0, 212.5),
        look_at: Vec3::new(324.0, 6.0, 212.0),
        pitch: 0.02,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-gully.png",
        probe: Vec3::new(268.0, 7.5, 264.0),
        look_at: Vec3::new(300.0, 8.0, 269.0),
        pitch: 0.04,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-side-shaft.png",
        probe: Vec3::new(305.0, 9.0, 268.0),
        look_at: Vec3::new(316.0, 7.5, 268.0),
        pitch: 0.04,
        distance: 4.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
];

const WORKINGS_SHOTS: [Shot; 8] = [
    Shot {
        file: "mine-haulage.png",
        probe: Vec3::new(5.0, 2.5, 0.0),
        look_at: Vec3::new(30.0, -2.0, -1.0),
        pitch: 0.03,
        distance: 4.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-cavern.png",
        probe: Vec3::new(42.0, -1.4, 5.0),
        look_at: Vec3::new(66.0, -2.0, 10.0),
        pitch: 0.02,
        distance: 4.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-seams.png",
        probe: Vec3::new(64.0, -1.4, 14.0),
        look_at: Vec3::new(75.0, -1.0, 15.0),
        pitch: 0.02,
        distance: 3.5,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-from-ledge.png",
        probe: Vec3::new(72.0, 0.0, 8.0),
        look_at: Vec3::new(45.0, -3.0, 5.0),
        pitch: 0.08,
        distance: 4.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-bunkhouse.png",
        probe: Vec3::new(54.8, -1.5, -17.4),
        look_at: Vec3::new(57.5, -3.2, -24.0),
        pitch: 0.06,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-passage.png",
        probe: Vec3::new(56.0, -1.6, 44.0),
        look_at: Vec3::new(56.0, -3.0, 30.0),
        pitch: 0.04,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-holding-gallery.png",
        probe: Vec3::new(16.0, -1.6, 51.0),
        look_at: Vec3::new(36.0, -3.0, 50.0),
        pitch: 0.04,
        distance: 3.5,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "mine-old-drift.png",
        probe: Vec3::new(-9.0, 4.6, 53.8),
        look_at: Vec3::new(10.0, -2.0, 51.4),
        pitch: 0.03,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
];
