//! Drives one capture tour: the border mouth in Nivalis Basin, the walk through the
//! outdoor Area beyond it, and that Area's map sheet.

use super::{
    OutputDir, SETTLE_FRAMES, capture_to, clara_abbey, place_player,
    runner::{DriverSystems, track},
    trapper_ridge,
};
use crate::{
    camera::Orbit,
    content::Areas,
    dungeon::{PortalMouth, UseDungeonTarget},
    experience::ExperienceNotice,
    player::{Dodge, Player},
    player_menu::{MenuTab, PlayerMenu},
    trapper_ridge::SnareRig,
    ui::level_up::LevelBanner,
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, prelude::*, render::view::screenshot::Screenshot,
};

/// One staged view: probe and look target are local to the Area catalog.
pub(super) struct Shot {
    pub(super) file: &'static str,
    pub(super) probe: Vec3,
    pub(super) look_at: Vec3,
    pub(super) pitch: f32,
    pub(super) distance: f32,
    /// Snare rig state to show for this view, where the Area has the rig.
    pub(super) rig: SnareRig,
    /// Hide the player, for views they would stand in the way of.
    pub(super) player_hidden: bool,
}

impl Shot {
    pub(super) const DEFAULT: Self = Self {
        file: "",
        probe: Vec3::ZERO,
        look_at: Vec3::ZERO,
        pitch: 0.0,
        distance: 0.0,
        rig: SnareRig::Intact,
        player_hidden: false,
    };
}

/// Everything that differs between one outdoor Area's captures and another's.
pub(super) struct Tour {
    pub(super) area: AreaId,
    pub(super) entrance: &'static str,
    /// Views in Nivalis Basin before crossing, in that Area's local coordinates.
    pub(super) surface: &'static [Shot],
    pub(super) shots: &'static [Shot],
    pub(super) map_file: &'static str,
}

/// The tour the selected installer bound: Clara Abbey or Trapper Ridge.
#[derive(Resource, Clone, Copy)]
struct SelectedTour(&'static Tour);

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    SettleSurface { index: usize, remaining: u8 },
    WaitSurfaceCapture { index: usize, entity: Entity },
    WaitTransfer,
    Settle { index: usize, remaining: u8 },
    WaitCapture { index: usize, entity: Entity },
    SettleMap(u8),
    WaitMapCapture(Entity),
}

/// Installs the Clara Abbey tour and its typed progress.
pub(super) fn install_clara_abbey(app: &mut App) {
    install(app, &clara_abbey::TOUR);
}

/// Installs the Trapper Ridge tour and its typed progress.
pub(super) fn install_trapper_ridge(app: &mut App) {
    install(app, &trapper_ridge::TOUR);
}

fn install(app: &mut App, tour: &'static Tour) {
    track(app, Step::WaitPlaying);
    app.insert_resource(SelectedTour(tour));
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput));
}

#[derive(SystemParam)]
struct OutdoorAreaDrive<'w, 's> {
    step: ResMut<'w, Step>,
    tour: Res<'w, SelectedTour>,
    areas: Res<'w, Areas>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    spatial: SpatialQuery<'w, 's>,
    menu: ResMut<'w, PlayerMenu>,
    notice: Res<'w, ExperienceNotice>,
    banners: Query<'w, 's, (), With<LevelBanner>>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    targets: Query<'w, 's, (Entity, &'static PortalMouth)>,
    rigs: Query<'w, 's, &'static mut SnareRig>,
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

fn drive(mut drive: OutdoorAreaDrive) {
    let tour = drive.tour.0;
    if *drive.step == Step::WaitPlaying {
        drive.keys.release(KeyCode::Enter);
        *drive.step = stage_surface(&mut drive, tour, 0);
        return;
    }
    let step = *drive.step;
    let captured = |entity| drive.captures.get(entity).is_err();
    // Discovery notices would cover the view they announce.
    let clear = drive.banners.is_empty() && drive.notice.text.is_none();
    let next = match step {
        Step::SettleSurface { index, remaining } if remaining > 0 => Step::SettleSurface {
            index,
            remaining: remaining - 1,
        },
        Step::SettleSurface { index, .. } if clear => Step::WaitSurfaceCapture {
            index,
            entity: shoot(&mut drive, tour.surface[index].file),
        },
        Step::WaitSurfaceCapture { index, entity } if captured(entity) => {
            if index + 1 < tour.surface.len() {
                stage_surface(&mut drive, tour, index + 1)
            } else {
                let pass = drive
                    .targets
                    .iter()
                    .find_map(|(entity, target)| {
                        (target.key.as_str() == tour.entrance).then_some(entity)
                    })
                    .expect("Nivalis Basin has the mouth of this border");
                drive.commands.trigger(UseDungeonTarget(pass));
                Step::WaitTransfer
            }
        }
        Step::WaitTransfer if drive.player.1.area == tour.area => stage(&mut drive, tour, 0),
        Step::Settle { index, remaining } if remaining > 0 => Step::Settle {
            index,
            remaining: remaining - 1,
        },
        Step::Settle { index, .. } if clear => Step::WaitCapture {
            index,
            entity: shoot(&mut drive, tour.shots[index].file),
        },
        Step::WaitCapture { index, entity } if captured(entity) => {
            if index + 1 < tour.shots.len() {
                stage(&mut drive, tour, index + 1)
            } else {
                drive.menu.show(MenuTab::Map);
                Step::SettleMap(SETTLE_FRAMES)
            }
        }
        Step::SettleMap(remaining) if remaining > 0 => Step::SettleMap(remaining - 1),
        Step::SettleMap(_) => Step::WaitMapCapture(shoot(&mut drive, tour.map_file)),
        Step::WaitMapCapture(entity) if captured(entity) => {
            drive.exit.write(AppExit::Success);
            return;
        }
        waiting => waiting,
    };
    *drive.step = next;
}

fn shoot(drive: &mut OutdoorAreaDrive, file: &str) -> Entity {
    capture_to(&mut drive.commands, &drive.out_dir.0, file)
}

fn stage_surface(drive: &mut OutdoorAreaDrive, tour: &Tour, index: usize) -> Step {
    place(drive, AreaId::NivalisBasin, &tour.surface[index]);
    Step::SettleSurface {
        index,
        remaining: SETTLE_FRAMES,
    }
}

fn stage(drive: &mut OutdoorAreaDrive, tour: &Tour, index: usize) -> Step {
    place(drive, tour.area, &tour.shots[index]);
    Step::Settle {
        index,
        remaining: SETTLE_FRAMES,
    }
}

fn place(drive: &mut OutdoorAreaDrive, area: AreaId, shot: &Shot) {
    for mut rig in &mut drive.rigs {
        rig.set_if_neq(shot.rig);
    }
    let probe = crate::content::world_point(&drive.areas, area, shot.probe);
    let look_at = crate::content::world_point(&drive.areas, area, shot.look_at);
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
