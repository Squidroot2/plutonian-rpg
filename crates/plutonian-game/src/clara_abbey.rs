//! Authored layout contract and residency wiring for Clara Abbey's high ice
//! (`clara_abbey.glb`) and the Nivalis Basin side of its pass (`clara_pass.glb`).
//!
//! All `*_LOCAL` coordinates are in Bevy-local meters relative to [`ORIGIN`]
//! and match `scripts/blender/clara_abbey.py`. The arrival pass faces south
//! (`+Z`), so the whole Area continues the way the player was already walking.

use crate::{
    content::{Items, NpcId, Npcs, Shops},
    crossing::spawn_stationed_speaker,
    loading::GameAssets,
    save::{CLARA_ABBEY_BED, CheckpointBed},
    world::{AreaId, SessionEntity, SpawnAreaContent, WorldLayout, sky::NightSky},
};
use bevy::{gltf::Gltf, prelude::*};

/// Visual scene for the pass, ridge, abbey, Fellow's trail, and hunting camp.
pub const CLARA_ABBEY_MODEL: &str = "models/clara_abbey.glb";
/// Visual scene for the pass mouth behind the Crossing Inn, in world coordinates.
pub const CLARA_PASS_MODEL: &str = "models/clara_pass.glb";

/// Foot of the cleft in the Nivalis Basin pass, south of the Crossing Inn.
pub const PASS_MOUTH: Vec3 = Vec3::new(-110.0, -1.46, 529.2);
/// Safe Nivalis Basin landing north of [`PASS_MOUTH`], facing back over the Flats.
pub const PASS_RETURN: Vec3 = Vec3::new(-110.0, -1.46, 524.6);

/// World-space origin of the Area. It lies south of the Nivalis Basin pass, where the
/// high ice would stand if the terrain ran on.
pub const ORIGIN: Vec3 = Vec3::new(-110.0, 0.0, 545.0);

/// Player landing between the arrival cairns, facing south up the ridge.
pub const PASS_LANDING_LOCAL: Vec3 = Vec3::ZERO;
/// Return-prompt anchor at the foot of the arrival cleft.
pub const PASS_EXIT_LOCAL: Vec3 = Vec3::new(0.0, 0.0, -5.4);
/// Middle of the abbey's central hall, between the hearth and the dais.
pub const HALL_LOCAL: Vec3 = Vec3::new(0.0, 15.04, 178.0);
/// Interaction anchor over the travelers' guest bed.
pub const GUEST_BED_LOCAL: Vec3 = Vec3::new(20.4, 15.64, 185.4);
/// Middle of the Clan hunting camp on the outer shelf.
pub const CAMP_LOCAL: Vec3 = Vec3::new(50.0, 7.5, 238.0);

/// Where each member of The Order stands, and the way they face. Hollis is
/// held at the hunting camp; everyone else keeps a post in the house.
pub(crate) const ORDER_POSTS: [(NpcId, Vec3, Vec3); 7] = [
    // On the hall dais, facing the doors.
    (NpcId::Aumer, Vec3::new(0.0, 15.22, 184.2), Vec3::NEG_Z),
    // Among the scriptorium desks.
    (NpcId::Ysolde, Vec3::new(-17.6, 15.04, 163.4), Vec3::X),
    // At the back of the quiet study.
    (NpcId::Brannoc, Vec3::new(-17.4, 15.04, 185.9), Vec3::NEG_Z),
    // Beside the courtyard cairn.
    (NpcId::Cael, Vec3::new(-5.2, 15.04, 158.5), Vec3::X),
    // Among the stores.
    (NpcId::Maren, Vec3::new(16.4, 15.04, 170.0), Vec3::NEG_X),
    // By the Clan's dead fire.
    (NpcId::Hollis, Vec3::new(45.8, 7.5, 244.0), Vec3::NEG_Z),
    // Tending the guest room.
    (NpcId::Pim, Vec3::new(15.4, 15.04, 183.2), Vec3::X),
];

/// Where the player wakes: the clear floor on the bed's west side.
const GUEST_BED_ARRIVAL_OFFSET: Vec3 = Vec3::new(-1.3, 0.6, -0.4);
/// The horizon follows the middle of the walkable ground.
const SKY_CENTER_LOCAL: Vec3 = Vec3::new(20.0, 0.0, 120.0);

/// Where a checkpoint at the guest bed returns the player.
pub(crate) fn guest_bed_arrival() -> Vec3 {
    ORIGIN + GUEST_BED_LOCAL + GUEST_BED_ARRIVAL_OFFSET
}

pub struct ClaraAbbeyPlugin;

impl Plugin for ClaraAbbeyPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_surface_pass)
            .add_observer(spawn_high_ice)
            .add_observer(spawn_the_order);
    }
}

fn spawn_surface_pass(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    mut commands: Commands,
) {
    if event.area != AreaId::NivalisBasin {
        return;
    }
    if assets.area_scenes(AreaId::NivalisBasin).is_none() {
        return;
    }
    commands.spawn((
        SessionEntity,
        crate::dungeon::PortalMouth::new(
            crate::dungeon::ShippedMouth::CLARA_PASS_ENTRANCE,
            crate::dialogue::NoticeId::ClaraPassObstructed,
            "Take the high pass",
        ),
        Name::new("Clara pass"),
        Transform::from_translation(PASS_MOUTH),
    ));
}

fn spawn_high_ice(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    sky: NightSky,
    layout: Res<WorldLayout>,
    mut commands: Commands,
) {
    if event.area != AreaId::ClaraAbbey || *layout != WorldLayout::Campaign {
        return;
    }
    let (Some(_scenes), Some(outpost)) = (
        assets.area_scenes(AreaId::ClaraAbbey),
        assets.backdrop(AreaId::ClaraAbbey),
    ) else {
        return;
    };
    sky.spawn(&mut commands, &models, outpost, ORIGIN + SKY_CENTER_LOCAL);
    crate::world::spawn_sky_lights(&mut commands);
    commands.spawn((
        SessionEntity,
        crate::dungeon::PortalMouth::new(
            crate::dungeon::ShippedMouth::CLARA_PASS_EXIT,
            crate::dialogue::NoticeId::ClaraPassObstructed,
            "Return to the Flats",
        ),
        Name::new("Clara pass return"),
        Transform::from_translation(ORIGIN + PASS_EXIT_LOCAL),
    ));
    commands.spawn((
        SessionEntity,
        CheckpointBed(CLARA_ABBEY_BED),
        Name::new("Clara Abbey guest bed"),
        Transform::from_translation(ORIGIN + GUEST_BED_LOCAL),
    ));
}

fn spawn_the_order(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    assets: Res<GameAssets>,
    models: Res<Assets<Gltf>>,
    (npcs, items, shops): (Res<Npcs>, Res<Items>, Res<Shops>),
    mut commands: Commands,
) {
    if event.area != AreaId::ClaraAbbey || *layout != WorldLayout::Campaign {
        return;
    }
    let character = models
        .get(&assets.character)
        .expect("the validated character rig must remain loaded")
        .scenes[0]
        .clone();
    for (id, post, facing) in ORDER_POSTS {
        spawn_stationed_speaker(
            &mut commands,
            &npcs,
            &items,
            &shops,
            &character,
            id,
            ORIGIN + post,
            facing,
            false,
        );
    }
}
