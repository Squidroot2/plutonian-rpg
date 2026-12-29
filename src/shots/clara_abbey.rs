use super::outdoor_area::{Shot, Tour};
use crate::{
    clara_abbey::{
        CAMP_LOCAL, GUEST_BED_LOCAL, HALL_LOCAL, ORIGIN, PASS_LANDING_LOCAL, PASS_MOUTH,
    },
    dungeon::ShippedMouth,
    world::AreaId,
};
use bevy::prelude::*;

pub(super) const TOUR: Tour = Tour {
    area: AreaId::ClaraAbbey,
    origin: ORIGIN,
    entrance: ShippedMouth::CLARA_PASS_ENTRANCE,
    surface: &[SURFACE_SHOT],
    shots: &HIGH_ICE_SHOTS,
    map_file: "clara-map.png",
};

const SURFACE_SHOT: Shot = Shot {
    file: "clara-surface-pass.png",
    probe: Vec3::new(PASS_MOUTH.x + 1.0, PASS_MOUTH.y + 3.0, PASS_MOUTH.z - 9.0),
    look_at: Vec3::new(PASS_MOUTH.x + 3.5, PASS_MOUTH.y + 1.8, PASS_MOUTH.z),
    pitch: 0.06,
    distance: 4.0,
    ..Shot::DEFAULT
};

const HIGH_ICE_SHOTS: [Shot; 10] = [
    Shot {
        file: "clara-arrival.png",
        probe: Vec3::new(PASS_LANDING_LOCAL.x, 3.0, PASS_LANDING_LOCAL.z + 2.0),
        look_at: Vec3::new(4.0, 2.0, 30.0),
        pitch: 0.08,
        distance: 4.5,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-ridge.png",
        probe: Vec3::new(4.0, 10.0, 73.0),
        look_at: Vec3::new(0.0, 20.0, 170.0),
        pitch: 0.02,
        distance: 5.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-forecourt.png",
        probe: Vec3::new(-3.0, 18.0, 130.0),
        look_at: Vec3::new(0.0, 19.0, 166.0),
        pitch: 0.02,
        distance: 6.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-courtyard.png",
        probe: Vec3::new(-4.0, 17.4, 153.0),
        look_at: Vec3::new(1.0, 17.0, 166.0),
        pitch: 0.10,
        distance: 4.0,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-hall.png",
        probe: Vec3::new(-3.4, HALL_LOCAL.y + 2.4, 170.5),
        look_at: Vec3::new(HALL_LOCAL.x, HALL_LOCAL.y + 1.4, 184.0),
        pitch: 0.14,
        distance: 3.6,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-scriptorium.png",
        probe: Vec3::new(-14.0, 17.4, 161.4),
        look_at: Vec3::new(-20.0, 16.2, 168.0),
        pitch: 0.18,
        distance: 3.2,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-quarters.png",
        probe: Vec3::new(14.0, 17.4, 161.4),
        look_at: Vec3::new(20.0, 16.2, 168.0),
        pitch: 0.18,
        distance: 3.2,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-guest-room.png",
        probe: Vec3::new(17.0, 17.4, 180.0),
        look_at: Vec3::new(
            GUEST_BED_LOCAL.x - 3.0,
            GUEST_BED_LOCAL.y + 0.4,
            GUEST_BED_LOCAL.z,
        ),
        pitch: 0.20,
        distance: 3.2,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-fellow-trail.png",
        probe: Vec3::new(41.0, 17.0, 150.8),
        look_at: Vec3::new(60.0, 11.0, 180.0),
        pitch: 0.10,
        distance: 4.5,
        ..Shot::DEFAULT
    },
    Shot {
        file: "clara-clan-camp.png",
        probe: Vec3::new(CAMP_LOCAL.x + 3.0, CAMP_LOCAL.y + 3.0, CAMP_LOCAL.z - 13.0),
        look_at: Vec3::new(CAMP_LOCAL.x - 1.0, CAMP_LOCAL.y + 1.6, CAMP_LOCAL.z + 4.0),
        pitch: 0.12,
        distance: 5.0,
        ..Shot::DEFAULT
    },
];
