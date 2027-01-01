use super::{OutputDir, SETTLE_FRAMES, ShotStep, capture_to, place_player};
use crate::{
    camera::Orbit,
    campaign_sites,
    charger_roach::{ChargerPhase, ChargerPursuit},
    combat::{Health, Hit},
    content::{Areas, ContentId, ItemKind, Items, world_point},
    dungeon::{PortalMouth, UseDungeonTarget},
    enemy::Enemy,
    experience::ExperienceNotice,
    inn_cellar::{CHARGER_ANCHOR_LOCAL, MIXED_FIGHT_CENTER_LOCAL},
    inventory::Inventory,
    player::{Dodge, Player},
    save::EncounterId,
    spitter_roach::{SpitterPhase, SpitterPursuit},
    ui::{
        level_up::LevelBanner,
        quest_banner::{QuestBanner, QuestBannerQueue},
    },
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit,
    ecs::system::SystemParam,
    input::{ButtonInput, keyboard::KeyCode},
    prelude::*,
    render::view::screenshot::Screenshot,
};

const BRACE_CAPTURE_REMAINING_S: f32 = 0.45;
const WINDUP_CAPTURE_REMAINING_S: f32 = 0.20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    WaitDiscoveryNotice,
    SettleStoreroom(u8),
    WaitStoreroomCapture(Entity),
    WaitDescend,
    SettleEntry(u8),
    WaitEntryCapture(Entity),
    WaitBannerBeforeCharger,
    WaitChargerBrace(u8),
    SettleCharger(u8),
    WaitChargerCapture(Entity),
    WaitBannerBeforeSpitter,
    WaitSpitterWindup(u8),
    SettleSpitter(u8),
    WaitSpitterCapture(Entity),
    WaitBannerBeforeVault,
    SettleVault(u8),
    WaitVaultCapture(Entity),
}

#[derive(SystemParam)]
pub(super) struct InnCellarShotDrive<'w, 's> {
    step: ResMut<'w, ShotStep>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, Orbit>,
    spatial: SpatialQuery<'w, 's>,
    areas: Res<'w, Areas>,
    items: Res<'w, Items>,
    notice: Res<'w, ExperienceNotice>,
    banners: Query<'w, 's, (), With<LevelBanner>>,
    quest_banners: Query<'w, 's, (), With<QuestBanner>>,
    quest_banner_queue: Res<'w, QuestBannerQueue>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    targets: Query<'w, 's, (Entity, &'static PortalMouth)>,
    enemies: Query<'w, 's, Entity, With<Enemy>>,
    encounters: Query<'w, 's, (Entity, &'static EncounterId)>,
    chargers: Query<'w, 's, &'static ChargerPursuit>,
    spitters: Query<'w, 's, &'static SpitterPursuit>,
    out_dir: Res<'w, OutputDir>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
            &'static mut Health,
            &'static mut Inventory,
        ),
    >,
    commands: Commands<'w, 's>,
    hits: MessageWriter<'w, Hit>,
    exit: MessageWriter<'w, AppExit>,
}

pub(super) fn drive(mut drive: InnCellarShotDrive) {
    let filter = SpatialQueryFilter::from_excluded_entities(
        std::iter::once(drive.player.0).chain(drive.enemies.iter()),
    );
    match *drive.step {
        ShotStep::WaitPlaying => start_common_room_wait(&mut drive, &filter),
        ShotStep::InnCellar(Step::WaitDiscoveryNotice) => {
            if drive.banners.is_empty()
                && drive.notice.text.is_none()
                && drive.quest_banners.is_empty()
                && drive.quest_banner_queue.is_empty()
            {
                start_storeroom_shot(&mut drive, &filter);
            }
        }
        ShotStep::InnCellar(Step::SettleStoreroom(remaining)) if remaining > 0 => {
            *drive.step = ShotStep::InnCellar(Step::SettleStoreroom(remaining - 1));
        }
        ShotStep::InnCellar(Step::SettleStoreroom(0)) => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                "inn-storeroom-roach.png",
            );
            *drive.step = ShotStep::InnCellar(Step::WaitStoreroomCapture(entity));
        }
        ShotStep::InnCellar(Step::WaitStoreroomCapture(entity))
            if drive.captures.get(entity).is_err() =>
        {
            descend_to_cellar(&mut drive, &filter);
        }
        ShotStep::InnCellar(Step::WaitDescend)
            if drive.player.1.area == AreaId::InnCellar && drive.player.1.grounded =>
        {
            place_shot(
                &mut drive,
                &filter,
                AreaId::InnCellar,
                Vec3::new(-1.3, 2.4, -1.5),
                Vec3::new(0.2, -0.8, -7.8),
                0.30,
                3.8,
                0.32,
            );
            *drive.step = ShotStep::InnCellar(Step::SettleEntry(SETTLE_FRAMES));
        }
        ShotStep::InnCellar(Step::SettleEntry(remaining)) if remaining > 0 => {
            *drive.step = ShotStep::InnCellar(Step::SettleEntry(remaining - 1));
        }
        ShotStep::InnCellar(Step::SettleEntry(0)) => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                "inn-cellar-entry.png",
            );
            *drive.step = ShotStep::InnCellar(Step::WaitEntryCapture(entity));
        }
        ShotStep::InnCellar(Step::WaitEntryCapture(entity))
            if drive.captures.get(entity).is_err() =>
        {
            defeat_encounter(&mut drive, "inn_cellar_entry_west_roach");
            defeat_encounter(&mut drive, "inn_cellar_entry_east_roach");
            *drive.step = ShotStep::InnCellar(Step::WaitBannerBeforeCharger);
        }
        _ => drive_combat_stages(&mut drive, &filter),
    }
}

fn drive_combat_stages(drive: &mut InnCellarShotDrive, filter: &SpatialQueryFilter) {
    match *drive.step {
        ShotStep::InnCellar(Step::WaitBannerBeforeCharger) => {
            if drive.banners.is_empty()
                && drive.notice.text.is_none()
                && drive.quest_banners.is_empty()
                && drive.quest_banner_queue.is_empty()
            {
                start_charger_stage(drive, filter);
            }
        }
        ShotStep::InnCellar(Step::WaitChargerBrace(remaining)) => {
            let bracing = encounter_entity(drive, "inn_cellar_lane_charger")
                .and_then(|entity| drive.chargers.get(entity).ok())
                .is_some_and(|pursuit| {
                    matches!(pursuit.phase, ChargerPhase::Brace(rem) if rem <= BRACE_CAPTURE_REMAINING_S)
                });
            if bracing || remaining == 0 {
                *drive.step = ShotStep::InnCellar(Step::SettleCharger(2));
            } else {
                *drive.step = ShotStep::InnCellar(Step::WaitChargerBrace(remaining - 1));
            }
        }
        ShotStep::InnCellar(Step::SettleCharger(remaining)) if remaining > 0 => {
            *drive.step = ShotStep::InnCellar(Step::SettleCharger(remaining - 1));
        }
        ShotStep::InnCellar(Step::SettleCharger(0)) => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                "inn-cellar-charger-lane.png",
            );
            *drive.step = ShotStep::InnCellar(Step::WaitChargerCapture(entity));
        }
        ShotStep::InnCellar(Step::WaitChargerCapture(entity))
            if drive.captures.get(entity).is_err() =>
        {
            defeat_encounter(drive, "inn_cellar_lane_charger");
            *drive.step = ShotStep::InnCellar(Step::WaitBannerBeforeSpitter);
        }
        ShotStep::InnCellar(Step::WaitBannerBeforeSpitter) => {
            if drive.banners.is_empty()
                && drive.notice.text.is_none()
                && drive.quest_banners.is_empty()
                && drive.quest_banner_queue.is_empty()
            {
                start_spitter_stage(drive, filter);
            }
        }
        ShotStep::InnCellar(Step::WaitSpitterWindup(remaining)) => {
            let winding = encounter_entity(drive, "inn_cellar_fin_east_spitter")
                .and_then(|entity| drive.spitters.get(entity).ok())
                .is_some_and(|pursuit| {
                    matches!(
                        pursuit.phase,
                        SpitterPhase::Windup { remaining, .. } if remaining <= WINDUP_CAPTURE_REMAINING_S
                    )
                });
            if winding || remaining == 0 {
                *drive.step = ShotStep::InnCellar(Step::SettleSpitter(1));
            } else {
                *drive.step = ShotStep::InnCellar(Step::WaitSpitterWindup(remaining - 1));
            }
        }
        ShotStep::InnCellar(Step::SettleSpitter(remaining)) if remaining > 0 => {
            *drive.step = ShotStep::InnCellar(Step::SettleSpitter(remaining - 1));
        }
        ShotStep::InnCellar(Step::SettleSpitter(0)) => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                "inn-cellar-fin-spitters.png",
            );
            *drive.step = ShotStep::InnCellar(Step::WaitSpitterCapture(entity));
        }
        ShotStep::InnCellar(Step::WaitSpitterCapture(entity))
            if drive.captures.get(entity).is_err() =>
        {
            defeat_encounter(drive, "inn_cellar_fin_east_spitter");
            defeat_encounter(drive, "inn_cellar_fin_west_spitter");
            *drive.step = ShotStep::InnCellar(Step::WaitBannerBeforeVault);
        }
        ShotStep::InnCellar(Step::WaitBannerBeforeVault) => {
            if drive.banners.is_empty()
                && drive.notice.text.is_none()
                && drive.quest_banners.is_empty()
                && drive.quest_banner_queue.is_empty()
            {
                start_vault_stage(drive, filter);
            }
        }
        ShotStep::InnCellar(Step::SettleVault(remaining)) if remaining > 0 => {
            *drive.step = ShotStep::InnCellar(Step::SettleVault(remaining - 1));
        }
        ShotStep::InnCellar(Step::SettleVault(0)) => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                "inn-cellar-vault-mixed.png",
            );
            *drive.step = ShotStep::InnCellar(Step::WaitVaultCapture(entity));
        }
        ShotStep::InnCellar(Step::WaitVaultCapture(entity))
            if drive.captures.get(entity).is_err() =>
        {
            drive.exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn start_common_room_wait(drive: &mut InnCellarShotDrive, filter: &SpatialQueryFilter) {
    drive.keys.release(KeyCode::Enter);
    drive.player.4.god_mode = true;
    let items = drive.items.clone();
    let _ = drive.player.5.add(ItemKind::CellarKey, 1, &items);
    // Park just outside the storeroom doorway so the inn discovery notice
    // expires before entering aggro range of the storeroom roach.
    let (probe, look_target) = basin_points(
        drive,
        Vec3::new(-102.0, 0.5, 502.6),
        Vec3::new(-95.0, -0.8, 504.0),
    );
    place_shot(
        drive,
        filter,
        AreaId::NivalisBasin,
        probe,
        look_target,
        0.20,
        3.2,
        0.0,
    );
    *drive.step = ShotStep::InnCellar(Step::WaitDiscoveryNotice);
}

fn start_storeroom_shot(drive: &mut InnCellarShotDrive, filter: &SpatialQueryFilter) {
    let (probe, look_target) = basin_points(
        drive,
        Vec3::new(-95.6, 0.5, 503.6),
        Vec3::new(-92.0, -1.0, 508.5),
    );
    place_shot(
        drive,
        filter,
        AreaId::NivalisBasin,
        probe,
        look_target,
        0.30,
        3.6,
        0.0,
    );
    *drive.step = ShotStep::InnCellar(Step::SettleStoreroom(SETTLE_FRAMES));
}

/// Resolve a Basin-local camera probe and aim point to world space once.
fn basin_points(drive: &InnCellarShotDrive, probe: Vec3, look_at: Vec3) -> (Vec3, Vec3) {
    (
        world_point(&drive.areas, AreaId::NivalisBasin, probe),
        world_point(&drive.areas, AreaId::NivalisBasin, look_at),
    )
}

fn descend_to_cellar(drive: &mut InnCellarShotDrive, filter: &SpatialQueryFilter) {
    // The resolved return landing is the downward probe origin itself:
    // `place_shot` grounds the player on the floor below it.
    let probe = campaign_sites::inn_cellar_return_probe(&drive.areas);
    let hatch = campaign_sites::inn_cellar_hatch_anchor(&drive.areas);
    place_shot(
        drive,
        filter,
        AreaId::NivalisBasin,
        probe,
        hatch,
        0.16,
        3.0,
        0.0,
    );
    let entrance = drive
        .targets
        .iter()
        .find_map(|(entity, mouth)| (mouth.key.as_str() == "inn_cellar_entrance").then_some(entity))
        .expect("the crossing storeroom has its cellar hatch");
    drive.commands.trigger(UseDungeonTarget(entrance));
    *drive.step = ShotStep::InnCellar(Step::WaitDescend);
}

fn start_charger_stage(drive: &mut InnCellarShotDrive, filter: &SpatialQueryFilter) {
    place_shot(
        drive,
        filter,
        AreaId::InnCellar,
        Vec3::new(-1.2, 1.4, -10.5),
        CHARGER_ANCHOR_LOCAL + Vec3::Y * 0.4,
        0.28,
        4.0,
        0.38,
    );
    *drive.step = ShotStep::InnCellar(Step::WaitChargerBrace(120));
}

fn start_spitter_stage(drive: &mut InnCellarShotDrive, filter: &SpatialQueryFilter) {
    place_shot(
        drive,
        filter,
        AreaId::InnCellar,
        Vec3::new(-1.6, 1.4, -23.0),
        Vec3::new(2.4, -0.5, -24.4),
        0.26,
        3.8,
        0.24,
    );
    *drive.step = ShotStep::InnCellar(Step::WaitSpitterWindup(150));
}

fn start_vault_stage(drive: &mut InnCellarShotDrive, filter: &SpatialQueryFilter) {
    place_shot(
        drive,
        filter,
        AreaId::InnCellar,
        Vec3::new(-2.1, 1.4, -29.6),
        MIXED_FIGHT_CENTER_LOCAL + Vec3::new(-0.5, 0.7, -2.9),
        0.28,
        4.1,
        0.11,
    );
    *drive.step = ShotStep::InnCellar(Step::SettleVault(6));
}

fn encounter_entity(drive: &InnCellarShotDrive, id: &str) -> Option<Entity> {
    let wanted = EncounterId::Added(ContentId::new(id));
    drive
        .encounters
        .iter()
        .find_map(|(entity, found)| (*found == wanted).then_some(entity))
}

fn defeat_encounter(drive: &mut InnCellarShotDrive, id: &str) {
    let source = drive.player.0;
    if let Some(target) = encounter_entity(drive, id) {
        drive.hits.write(Hit {
            source,
            target,
            damage: u16::MAX,
            contact: None,
        });
    }
}

fn place_shot(
    drive: &mut InnCellarShotDrive,
    filter: &SpatialQueryFilter,
    area: AreaId,
    probe: Vec3,
    look_target: Vec3,
    pitch: f32,
    distance: f32,
    yaw_offset: f32,
) {
    // Surface shots arrive already resolved in world coordinates; cellar shots
    // are authored in Inn Cellar local metres and resolve through the Area catalog.
    let (probe, look_target) = if area == AreaId::NivalisBasin {
        (probe, look_target)
    } else {
        (
            world_point(&drive.areas, area, probe),
            world_point(&drive.areas, area, look_target),
        )
    };
    let (_, player, dodge, transform, _, _) = &mut *drive.player;
    place_player(
        &drive.spatial,
        filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        area,
        probe,
        look_target,
        pitch,
        distance,
    );
    drive.orbit.yaw += yaw_offset;
}
