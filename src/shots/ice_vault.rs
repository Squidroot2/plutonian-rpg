//! Desktop review tour for The Ice Vault: northeast shelf spur, sheltered entrance,
//! split storage corridor, inner staging room, a live Clan cast telegraph without a
//! lantern, and the Ice Vault map sheet.

use super::{
    OutputDir, SETTLE_FRAMES, capture_to, place_player,
    runner::{DriverSystems, track},
};
use crate::{
    camera::Orbit,
    clan::ClanCaster,
    content::{Areas, ContentId, world_point},
    dungeon::{PortalMouth, UseDungeonTarget},
    experience::ExperienceNotice,
    player::{Dodge, Player},
    player_menu::{MenuTab, PlayerMenu},
    powers::CastCycle,
    ui::level_up::LevelBanner,
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

const ENTRANCE_PORTAL: &str = "ice_vault_entrance";
const TELEGRAPH_PROGRESS: f32 = 0.72;
const TELEGRAPH_WAIT_FRAMES: u16 = 300;

struct Shot {
    file: &'static str,
    probe: Vec3,
    look_at: Vec3,
    pitch: f32,
    distance: f32,
    player_hidden: bool,
}

const SURFACE_SHOTS: [Shot; 2] = [
    Shot {
        file: "ice-vault-spur.png",
        probe: Vec3::new(27.0, 3.5, -125.0),
        look_at: Vec3::new(37.0, 2.5, -152.0),
        pitch: 0.04,
        distance: 5.0,
        player_hidden: true,
    },
    Shot {
        file: "ice-vault-entrance.png",
        probe: Vec3::new(44.5, 4.5, -159.0),
        look_at: Vec3::new(46.0, 4.2, -171.5),
        pitch: 0.03,
        distance: 4.5,
        player_hidden: true,
    },
];

const INTERIOR_SHOTS: [Shot; 2] = [
    Shot {
        file: "ice-vault-corridor.png",
        probe: Vec3::new(0.0, 1.5, -6.5),
        look_at: Vec3::new(0.0, 0.2, -18.5),
        pitch: 0.05,
        distance: 3.5,
        player_hidden: true,
    },
    Shot {
        file: "ice-vault-staging.png",
        probe: Vec3::new(0.0, 1.5, -24.0),
        look_at: Vec3::new(0.0, 0.5, -35.5),
        pitch: 0.04,
        distance: 3.5,
        player_hidden: true,
    },
];

/// Camera framed in the staging room looking over the alloy crate cover right at
/// the Clan Caster's live cast telegraph without a lantern.
const TELEGRAPH_SHOT: Shot = Shot {
    file: "ice-vault-telegraph.png",
    probe: Vec3::new(0.0, 1.5, -27.4),
    look_at: Vec3::new(0.0, 0.9, -35.0),
    pitch: 0.14,
    distance: 2.2,
    player_hidden: true,
};

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    SettleSurface { index: usize, remaining: u8 },
    WaitSurfaceCapture { index: usize, entity: Entity },
    WaitTransfer,
    SettleInterior { index: usize, remaining: u8 },
    WaitInteriorCapture { index: usize, entity: Entity },
    WaitTelegraph { frames: u16 },
    WaitTelegraphCapture(Entity),
    SettleMap(u8),
    WaitMapCapture(Entity),
}

pub(super) fn install(app: &mut App) {
    track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput))
        .add_systems(
            PostUpdate,
            capture_telegraph.in_set(DriverSystems::PlayingCapture),
        );
}

#[derive(SystemParam)]
struct IceVaultDrive<'w, 's> {
    step: ResMut<'w, Step>,
    areas: Res<'w, Areas>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    spatial: SpatialQuery<'w, 's>,
    menu: ResMut<'w, PlayerMenu>,
    notice: Res<'w, ExperienceNotice>,
    banners: Query<'w, 's, (), With<LevelBanner>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    targets: Query<'w, 's, (Entity, &'static PortalMouth)>,
    out_dir: Res<'w, OutputDir>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
            &'static mut Visibility,
        ),
    >,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn place(drive: &mut IceVaultDrive, area: AreaId, shot: &Shot) {
    let probe = world_point(&drive.areas, area, shot.probe);
    let look_at = world_point(&drive.areas, area, shot.look_at);
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    let (_, player, dodge, transform, visibility) = &mut *drive.player;
    visibility.set_if_neq(if shot.player_hidden {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    place_player(
        &drive.spatial,
        &filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        area,
        probe,
        look_at,
        shot.pitch,
        shot.distance,
    );
}

fn shoot(drive: &mut IceVaultDrive, file: &str) -> Entity {
    capture_to(&mut drive.commands, &drive.out_dir.0, file)
}

fn drive(mut drive: IceVaultDrive) {
    if *drive.step == Step::WaitPlaying {
        drive.keys.release(KeyCode::Enter);
        place(&mut drive, AreaId::NivalisBasin, &SURFACE_SHOTS[0]);
        *drive.step = Step::SettleSurface {
            index: 0,
            remaining: SETTLE_FRAMES,
        };
        return;
    }
    let step = *drive.step;
    let captured = |entity| drive.captures.get(entity).is_err();
    let clear = drive.banners.is_empty() && drive.notice.text.is_none();
    let next = match step {
        Step::SettleSurface { index, remaining } if remaining > 0 => Step::SettleSurface {
            index,
            remaining: remaining - 1,
        },
        Step::SettleSurface { index, .. } if clear => Step::WaitSurfaceCapture {
            index,
            entity: shoot(&mut drive, SURFACE_SHOTS[index].file),
        },
        Step::WaitSurfaceCapture { index, entity } if captured(entity) => {
            if let Some(next_shot) = SURFACE_SHOTS.get(index + 1) {
                place(&mut drive, AreaId::NivalisBasin, next_shot);
                Step::SettleSurface {
                    index: index + 1,
                    remaining: SETTLE_FRAMES,
                }
            } else {
                let mouth = drive
                    .targets
                    .iter()
                    .find_map(|(entity, target)| {
                        (target.key.as_str() == ENTRANCE_PORTAL).then_some(entity)
                    })
                    .expect("Nivalis Basin has the Ice Vault entrance mouth");
                drive.commands.trigger(UseDungeonTarget(mouth));
                Step::WaitTransfer
            }
        }
        Step::WaitTransfer if drive.player.1.area == AreaId::IceVault => {
            place(&mut drive, AreaId::IceVault, &INTERIOR_SHOTS[0]);
            Step::SettleInterior {
                index: 0,
                remaining: SETTLE_FRAMES,
            }
        }
        Step::SettleInterior { index, remaining } if remaining > 0 => Step::SettleInterior {
            index,
            remaining: remaining - 1,
        },
        Step::SettleInterior { index, .. } if clear => Step::WaitInteriorCapture {
            index,
            entity: shoot(&mut drive, INTERIOR_SHOTS[index].file),
        },
        Step::WaitInteriorCapture { index, entity } if captured(entity) => {
            if let Some(next_shot) = INTERIOR_SHOTS.get(index + 1) {
                place(&mut drive, AreaId::IceVault, next_shot);
                Step::SettleInterior {
                    index: index + 1,
                    remaining: SETTLE_FRAMES,
                }
            } else {
                place(&mut drive, AreaId::IceVault, &TELEGRAPH_SHOT);
                Step::WaitTelegraph { frames: 0 }
            }
        }
        Step::WaitTelegraphCapture(entity) if captured(entity) => {
            drive.menu.show(MenuTab::Map);
            Step::SettleMap(SETTLE_FRAMES)
        }
        Step::SettleMap(remaining) if remaining > 0 => Step::SettleMap(remaining - 1),
        Step::SettleMap(_) => Step::WaitMapCapture(shoot(&mut drive, "ice-vault-map.png")),
        Step::WaitMapCapture(entity) if captured(entity) => {
            drive.exit.write(AppExit::Success);
            return;
        }
        waiting => waiting,
    };
    *drive.step = next;
}

fn capture_telegraph(
    mut commands: Commands,
    output: Res<OutputDir>,
    mut step: ResMut<Step>,
    casters: Query<&CastCycle, With<ClanCaster>>,
) {
    let Step::WaitTelegraph { frames } = *step else {
        return;
    };
    let bolt = ContentId::new("crystal_bolt");
    let pulse = ContentId::new("frost_pulse");
    let casting_telegraph = casters.iter().any(|cycle| {
        matches!(
            cycle,
            CastCycle::Casting {
                power,
                elapsed,
                duration,
                ..
            } if (*power == bolt || *power == pulse)
                && *duration > 0.0
                && (*elapsed / *duration) >= TELEGRAPH_PROGRESS
        )
    });
    if casting_telegraph || frames >= TELEGRAPH_WAIT_FRAMES {
        let entity = capture_to(&mut commands, &output.0, TELEGRAPH_SHOT.file);
        *step = Step::WaitTelegraphCapture(entity);
    } else {
        *step = Step::WaitTelegraph { frames: frames + 1 };
    }
}
