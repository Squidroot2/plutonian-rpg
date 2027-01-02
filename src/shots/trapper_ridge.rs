use super::outdoor_area::{Leg, Shot, Tour};
use crate::{
    trapper_ridge::{CAMP_LIGHT_ESCAPE_DURATION_S, SnareRig},
    world::AreaId,
};
use bevy::prelude::*;

/// Settle time that catches the startled light partway along its escape.
const LIGHT_MID_FLIGHT_S: f32 = CAMP_LIGHT_ESCAPE_DURATION_S * 0.4;
/// Settle time that outlasts the whole escape.
const LIGHT_GONE_S: f32 = CAMP_LIGHT_ESCAPE_DURATION_S;

pub(super) const TOUR: Tour = Tour {
    surface: &SURFACE_SHOTS,
    legs: &[Leg {
        entrance: "trapper_pass_entrance",
        area: AreaId::TrapperRidge,
        shots: &RIDGE_SHOTS,
    }],
    map_file: "ridge-map.png",
};

const SURFACE_SHOTS: [Shot; 2] = [
    Shot {
        file: "ridge-crossroads.png",
        probe: Vec3::new(-100.0, 1.5, 488.0),
        look_at: Vec3::new(-80.0, 3.0, 478.0),
        pitch: 0.06,
        distance: 5.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-surface-pass.png",
        probe: Vec3::new(-74.0, 1.5, 481.0),
        look_at: Vec3::new(-64.4, 1.0, 481.0),
        pitch: 0.04,
        distance: 5.0,
        ..Shot::DEFAULT
    },
];

const RIDGE_SHOTS: [Shot; 20] = [
    Shot {
        file: "ridge-arrival.png",
        probe: Vec3::new(3.0, 3.0, 0.0),
        look_at: Vec3::new(40.0, 4.0, -6.0),
        pitch: 0.06,
        distance: 5.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-sightline.png",
        probe: Vec3::new(24.0, 5.0, -3.5),
        look_at: Vec3::new(98.0, 10.0, -14.0),
        pitch: 0.02,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-approach.png",
        probe: Vec3::new(62.0, 9.0, -10.0),
        look_at: Vec3::new(98.0, 9.0, -16.0),
        pitch: 0.03,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-light-dart.png",
        probe: Vec3::new(71.0, 9.0, -11.0),
        look_at: Vec3::new(98.0, 10.0, -21.0),
        pitch: 0.03,
        distance: 5.0,
        player_hidden: true,
        settle_s: LIGHT_MID_FLIGHT_S,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-light-gone.png",
        probe: Vec3::new(71.0, 9.0, -11.0),
        look_at: Vec3::new(98.0, 10.0, -21.0),
        pitch: 0.03,
        distance: 5.0,
        player_hidden: true,
        settle_s: LIGHT_GONE_S,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-camp.png",
        probe: Vec3::new(98.0, 9.4, -7.0),
        look_at: Vec3::new(97.0, 8.5, -24.0),
        pitch: 0.1,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-cot.png",
        probe: Vec3::new(92.0, 9.2, -22.5),
        look_at: Vec3::new(88.4, 7.6, -26.4),
        pitch: 0.22,
        distance: 3.4,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-shop.png",
        probe: Vec3::new(101.5, 9.4, -19.4),
        look_at: Vec3::new(106.0, 8.0, -19.4),
        pitch: 0.12,
        distance: 3.8,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-methane.png",
        probe: Vec3::new(97.6, 9.4, -25.8),
        look_at: Vec3::new(97.6, 8.0, -30.0),
        pitch: 0.16,
        distance: 3.8,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-salvage.png",
        probe: Vec3::new(105.8, 9.4, -6.6),
        look_at: Vec3::new(110.0, 7.8, -6.6),
        pitch: 0.16,
        distance: 3.8,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-burrow-spur.png",
        probe: Vec3::new(105.0, 9.4, -24.0),
        look_at: Vec3::new(118.0, 7.5, -48.0),
        pitch: 0.06,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-burrow-mouth.png",
        probe: Vec3::new(116.8, 8.4, -41.5),
        look_at: Vec3::new(118.8, 7.2, -50.0),
        pitch: 0.1,
        distance: 4.2,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-haul-trail.png",
        probe: Vec3::new(102.0, 9.4, 1.0),
        look_at: Vec3::new(134.0, 6.0, 36.0),
        pitch: 0.05,
        distance: 5.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-haul-bend.png",
        probe: Vec3::new(121.0, 7.0, 26.0),
        look_at: Vec3::new(190.0, 8.0, 46.0),
        pitch: 0.03,
        distance: 5.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-gate.png",
        probe: Vec3::new(149.0, 4.0, 43.0),
        look_at: Vec3::new(190.0, 6.0, 46.0),
        pitch: 0.05,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-snare-intact.png",
        probe: Vec3::new(175.5, 3.4, 52.0),
        look_at: Vec3::new(190.0, 6.5, 46.0),
        pitch: 0.02,
        distance: 6.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-snare-core.png",
        probe: Vec3::new(185.2, 3.4, 46.0),
        look_at: Vec3::new(190.0, 3.0, 46.0),
        pitch: 0.1,
        distance: 3.6,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-ledge.png",
        probe: Vec3::new(180.0, 6.0, 23.0),
        look_at: Vec3::new(190.0, 3.0, 46.0),
        pitch: 0.14,
        distance: 5.0,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-snare-shattered.png",
        probe: Vec3::new(175.5, 3.4, 52.0),
        look_at: Vec3::new(190.0, 6.5, 46.0),
        pitch: 0.02,
        distance: 6.0,
        rig: SnareRig::Shattered,
        player_hidden: true,
        ..Shot::DEFAULT
    },
    Shot {
        file: "ridge-snare-ruin-core.png",
        probe: Vec3::new(185.2, 3.4, 46.0),
        look_at: Vec3::new(190.0, 3.0, 46.0),
        pitch: 0.1,
        distance: 3.6,
        rig: SnareRig::Shattered,
        player_hidden: true,
        ..Shot::DEFAULT
    },
];
