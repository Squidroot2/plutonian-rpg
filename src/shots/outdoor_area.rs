//! Drives one capture tour: a walk from Nivalis Basin through one Area after
//! another, and the map sheet of the last.

use super::{
    FRAME_STEP, OutputDir, SETTLE_FRAMES, capture_to, clara_abbey, methane_mine, place_player,
    runner::{DriverSystems, track},
    tholin_burrow, trapper_ridge,
};
use crate::{
    camera::Orbit,
    content::Areas,
    dungeon::{PortalMouth, UseDungeonTarget},
    enemy::{MeleePhase, MeleePursuit},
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
use std::time::Duration;

/// How much of a windup is left when a [`Shot::telegraph`] view is taken.
const TELEGRAPH_REMAINING_S: f32 = 0.15;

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
    /// Least virtual time to settle for, where [`SETTLE_FRAMES`] is not enough.
    pub(super) settle_s: f32,
    /// Wait for a creature the view wakes to rear up for its bite.
    pub(super) telegraph: bool,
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
        settle_s: 0.0,
        telegraph: false,
    };
}

/// One Area on a tour: how to get there from the Area before it, and its views.
pub(super) struct Leg {
    pub(super) entrance: &'static str,
    pub(super) area: AreaId,
    pub(super) shots: &'static [Shot],
}

/// Everything that differs between one tour and another.
pub(super) struct Tour {
    /// Views in Nivalis Basin before leaving it, which may be none.
    pub(super) surface: &'static [Shot],
    pub(super) legs: &'static [Leg],
    pub(super) map_file: &'static str,
}

impl Tour {
    /// The Area and views of `stop`, counting Nivalis Basin as the first.
    fn stop(&self, stop: usize) -> (AreaId, &'static [Shot]) {
        match stop.checked_sub(1) {
            None => (AreaId::NivalisBasin, self.surface),
            Some(leg) => (self.legs[leg].area, self.legs[leg].shots),
        }
    }
}

/// The tour the selected installer bound.
#[derive(Resource, Clone, Copy)]
struct SelectedTour(&'static Tour);

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    WaitTransfer {
        stop: usize,
    },
    Settle {
        stop: usize,
        index: usize,
        remaining: u8,
    },
    WaitCapture {
        stop: usize,
        index: usize,
        entity: Entity,
    },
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

/// Installs the methane mine tour and its typed progress.
pub(super) fn install_methane_mine(app: &mut App) {
    install(app, &methane_mine::TOUR);
}

/// Installs the Tholin Burrow tour and its typed progress.
pub(super) fn install_tholin_burrow(app: &mut App) {
    install(app, &tholin_burrow::TOUR);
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
    pursuits: Query<'w, 's, &'static MeleePursuit>,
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
        *drive.step = advance(&mut drive, tour, 0, 0);
        return;
    }
    let step = *drive.step;
    let captured = |entity| drive.captures.get(entity).is_err();
    // Discovery notices would cover the view they announce.
    let clear = drive.banners.is_empty() && drive.notice.text.is_none();
    let rearing = drive.pursuits.iter().any(|pursuit| {
        matches!(pursuit.phase, MeleePhase::Windup(remaining) if remaining <= TELEGRAPH_REMAINING_S)
    });
    let next = match step {
        Step::WaitTransfer { stop } if drive.player.1.area == tour.stop(stop).0 => {
            advance(&mut drive, tour, stop, 0)
        }
        Step::Settle {
            stop,
            index,
            remaining,
        } if remaining > 0 => Step::Settle {
            stop,
            index,
            remaining: remaining - 1,
        },
        Step::Settle { stop, index, .. }
            if clear && (rearing || !tour.stop(stop).1[index].telegraph) =>
        {
            Step::WaitCapture {
                stop,
                index,
                entity: shoot(&mut drive, tour.stop(stop).1[index].file),
            }
        }
        Step::WaitCapture {
            stop,
            index,
            entity,
        } if captured(entity) => advance(&mut drive, tour, stop, index + 1),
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

/// Stage view `index` of `stop`, or move on once that stop has no more.
fn advance(drive: &mut OutdoorAreaDrive, tour: &Tour, stop: usize, index: usize) -> Step {
    let (area, shots) = tour.stop(stop);
    if let Some(shot) = shots.get(index) {
        place(drive, area, shot);
        return Step::Settle {
            stop,
            index,
            remaining: settle_frames(shot.settle_s),
        };
    }
    let Some(next) = tour.legs.get(stop) else {
        drive.menu.show(MenuTab::Map);
        return Step::SettleMap(SETTLE_FRAMES);
    };
    let mouth = drive
        .targets
        .iter()
        .find_map(|(entity, target)| (target.key.as_str() == next.entrance).then_some(entity))
        .expect("the resident Area has the mouth of the next leg");
    drive.commands.trigger(UseDungeonTarget(mouth));
    Step::WaitTransfer { stop: stop + 1 }
}

/// Frames a view settles: enough to cover `settle_s`, and never fewer than
/// [`SETTLE_FRAMES`].
fn settle_frames(settle_s: f32) -> u8 {
    let frames = Duration::from_secs_f32(settle_s)
        .as_millis()
        .div_ceil(FRAME_STEP.as_millis());
    u8::try_from(frames)
        .expect("a view settles within 255 frames")
        .max(SETTLE_FRAMES)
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
