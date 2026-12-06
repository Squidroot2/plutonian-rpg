use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, place_player};
use crate::{
    camera::Orbit,
    player::{Dodge, Player},
    worm_nest::{
        BROODMOTHER_ANCHOR_LOCAL, GALLERY_CENTER_LOCAL, INTERIOR_LANDING_LOCAL, ORIGIN,
        REVEAL_POINT_LOCAL, SURFACE_ENTRANCE, SURFACE_RETURN_LEDGE, VAULTED_CAVERN_CENTER_LOCAL,
    },
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{app::AppExit, prelude::*, render::view::screenshot::Screenshot};

const SHOTS: [(&str, Vec3, Vec3, f32, f32); 5] = [
    (
        "worm-nest-surface-entrance.png",
        Vec3::new(SURFACE_RETURN_LEDGE.x + 2.5, 4.0, SURFACE_RETURN_LEDGE.z),
        Vec3::new(SURFACE_ENTRANCE.x, 0.8, SURFACE_ENTRANCE.z),
        0.28,
        4.8,
    ),
    (
        "worm-nest-vestibule.png",
        Vec3::new(
            ORIGIN.x + INTERIOR_LANDING_LOCAL.x,
            ORIGIN.y + 3.0,
            ORIGIN.z + INTERIOR_LANDING_LOCAL.z,
        ),
        Vec3::new(ORIGIN.x, ORIGIN.y + 1.4, ORIGIN.z - 12.0),
        0.18,
        3.0,
    ),
    (
        "worm-nest-gallery.png",
        Vec3::new(
            ORIGIN.x + GALLERY_CENTER_LOCAL.x,
            ORIGIN.y + 3.0,
            ORIGIN.z + GALLERY_CENTER_LOCAL.z + 4.0,
        ),
        Vec3::new(ORIGIN.x + 1.2, ORIGIN.y + 1.4, ORIGIN.z - 25.0),
        0.18,
        3.6,
    ),
    (
        "worm-nest-vaulted.png",
        Vec3::new(
            ORIGIN.x + VAULTED_CAVERN_CENTER_LOCAL.x + 4.0,
            ORIGIN.y + 3.0,
            ORIGIN.z + VAULTED_CAVERN_CENTER_LOCAL.z + 4.0,
        ),
        Vec3::new(ORIGIN.x - 5.0, ORIGIN.y + 2.4, ORIGIN.z - 34.0),
        0.16,
        5.5,
    ),
    (
        "worm-nest-brood-reveal.png",
        Vec3::new(
            ORIGIN.x + REVEAL_POINT_LOCAL.x,
            ORIGIN.y + 3.0,
            ORIGIN.z + REVEAL_POINT_LOCAL.z - 2.5,
        ),
        Vec3::new(
            ORIGIN.x + BROODMOTHER_ANCHOR_LOCAL.x,
            ORIGIN.y + 2.4,
            ORIGIN.z + BROODMOTHER_ANCHOR_LOCAL.z,
        ),
        0.18,
        3.2,
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Settle { index: usize, remaining: u8 },
    WaitCapture { index: usize, entity: Entity },
}

pub(super) fn drive(
    mut step: ResMut<ShotStep>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    spatial: SpatialQuery,
    captures: Query<(), With<Screenshot>>,
    out_dir: Res<OutputDir>,
    mut player: Single<(Entity, &mut Player, &mut Dodge, &mut Transform)>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let (entity, player, dodge, transform) = &mut *player;
    let filter = SpatialQueryFilter::from_excluded_entities([*entity]);
    match *step {
        ShotStep::WaitPlaying => {
            keys.release(KeyCode::Enter);
            place_shot(&spatial, &filter, player, dodge, transform, &mut orbit, 0);
            *step = ShotStep::WormNest(Step::Settle {
                index: 0,
                remaining: SETTLE_FRAMES,
            });
        }
        ShotStep::WormNest(Step::Settle { index, remaining }) if remaining > 0 => {
            *step = ShotStep::WormNest(Step::Settle {
                index,
                remaining: remaining - 1,
            });
        }
        ShotStep::WormNest(Step::Settle {
            index,
            remaining: 0,
        }) => {
            let (filename, _, _, _, _) = SHOTS[index];
            let entity = capture_to(&mut commands, &out_dir.0, filename);
            *step = ShotStep::WormNest(Step::WaitCapture { index, entity });
        }
        ShotStep::WormNest(Step::WaitCapture { index, entity })
            if captures.get(entity).is_err() =>
        {
            let next = index + 1;
            if next < SHOTS.len() {
                place_shot(
                    &spatial, &filter, player, dodge, transform, &mut orbit, next,
                );
                *step = ShotStep::WormNest(Step::Settle {
                    index: next,
                    remaining: SETTLE_FRAMES,
                });
            } else {
                exit.write(AppExit::Success);
            }
        }
        _ => {}
    }
}

fn place_shot(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    player: &mut Player,
    dodge: &mut Dodge,
    transform: &mut Transform,
    orbit: &mut Orbit,
    index: usize,
) {
    let (_, spot, target, pitch, distance) = SHOTS[index];
    place_player(
        spatial, filter, player, dodge, transform, orbit, spot, target, pitch, distance,
    );
}
