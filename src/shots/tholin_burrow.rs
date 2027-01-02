use super::outdoor_area::{Leg, Shot, Tour};
use crate::world::AreaId;
use bevy::prelude::*;

/// The burrow opens off the Trapper's Ridge, so its tour crosses that Area first.
pub(super) const TOUR: Tour = Tour {
    surface: &[],
    legs: &[
        Leg {
            entrance: "trapper_pass_entrance",
            area: AreaId::TrapperRidge,
            shots: &MOUTH_SHOTS,
        },
        Leg {
            entrance: "tholin_burrow_entrance",
            area: AreaId::new("tholin_burrow"),
            shots: &BURROW_SHOTS,
        },
    ],
    map_file: "burrow-map.png",
};

const MOUTH_SHOTS: [Shot; 1] = [Shot {
    file: "burrow-mouth.png",
    probe: Vec3::new(118.0, 8.4, -46.9),
    look_at: Vec3::new(118.8, 7.2, -50.0),
    pitch: 0.1,
    distance: 4.2,
    player_hidden: true,
    ..Shot::DEFAULT
}];

const BURROW_SHOTS: [Shot; 9] = [
    Shot {
        file: "burrow-entry.png",
        probe: Vec3::new(0.0, 2.0, -2.8),
        look_at: Vec3::new(1.0, -0.6, -13.0),
        pitch: 0.03,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "burrow-ambush.png",
        probe: Vec3::new(0.4, 1.0, -10.6),
        look_at: Vec3::new(-5.0, -0.8, -11.0),
        pitch: 0.12,
        distance: 3.6,
        player_hidden: true,
        telegraph: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "burrow-chamber.png",
        probe: Vec3::new(4.0, 0.6, -14.2),
        look_at: Vec3::new(9.4, -0.6, -21.0),
        pitch: 0.03,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "burrow-resin.png",
        probe: Vec3::new(8.6, 0.6, -23.6),
        look_at: Vec3::new(5.4, -1.4, -25.6),
        pitch: 0.2,
        distance: 2.6,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "burrow-pocket.png",
        probe: Vec3::new(-5.6, 0.6, -23.2),
        look_at: Vec3::new(-12.0, -0.8, -27.0),
        pitch: 0.08,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "burrow-bend.png",
        probe: Vec3::new(14.6, 0.4, -25.4),
        look_at: Vec3::new(22.0, -1.6, -31.0),
        pitch: 0.04,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "burrow-deep.png",
        probe: Vec3::new(17.4, -0.6, -38.6),
        look_at: Vec3::new(9.0, -2.8, -45.6),
        pitch: 0.06,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "burrow-deep-vents.png",
        probe: Vec3::new(11.4, -0.6, -42.4),
        look_at: Vec3::new(12.6, -3.2, -46.6),
        pitch: 0.18,
        distance: 2.8,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "burrow-way-out.png",
        probe: Vec3::new(2.4, 1.0, -11.0),
        look_at: Vec3::new(0.0, 1.2, 1.0),
        pitch: 0.03,
        distance: 3.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
];
