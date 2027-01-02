//! The recognition review: every named Plutonian staged from the NPC catalog
//! through the shipped appearance binder, equipment and gaits, in the lit
//! courtyard and on the unlit Flats.
//!
//! Named lineups teach the roster. The solo views that follow are shuffled
//! and label-free, and their answers go to a separate file.
//!
//! The swatch review stages its own people the same way.
use super::{
    OutputDir, basin_world_point, capture_to, fail, place_player,
    runner::{DriverSystems, track},
    swatches,
};
use crate::{
    appearance::bind_actor_appearance,
    content::{AppearanceChoices, BodyBuild, ItemKind, Items, NpcId, Npcs, PlutonianAppearance},
    equipment::{Equipment, EquipmentSlot, bind_equipment_attachments},
    loading::{GameAssets, PendingScene, scene_ready},
    player::{ActorVisual, Dodge, NpcGait, Player, PlayerAppearance, bind_actor_animation},
    quest::{FactCatalog, QuestJournal},
    terrain::ground_heading,
    weapon::{WeaponAttack, WeaponStance},
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, gltf::Gltf, input::ButtonInput,
    input::keyboard::KeyCode, prelude::*, render::view::screenshot::Screenshot,
};
use std::{collections::hash_map::RandomState, fmt::Write, fs, hash::BuildHasher};

const KEY_FILE: &str = "roster-key.csv";
/// Camera distance to the subjects: the follow camera's reach past the
/// player to somebody a few steps ahead.
const SUBJECT_DISTANCE_M: f32 = 7.5;
/// People per lineup: as many as fit across the frame at that distance.
const LINEUP_SIZE: usize = 5;
const LINEUP_SPACING_M: f32 = 1.3;
const PITCH_RADIANS: f32 = 0.10;
const WALK_SPEED_MPS: f32 = 1.6;
/// Frames for visibility, lighting and the gait blend to settle.
const SETTLE_FRAMES: u8 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Light {
    Lit,
    Dark,
}

impl Light {
    pub(super) const ALL: [Self; 2] = [Self::Lit, Self::Dark];

    pub(super) const fn key(self) -> &'static str {
        match self {
            Self::Lit => "lit",
            Self::Dark => "dark",
        }
    }

    /// Where the subject stands, and a point the camera looks toward.
    const fn stage(self) -> (Vec3, Vec3) {
        match self {
            Self::Lit => (Vec3::new(2.8, 4.0, -4.5), Vec3::new(-1.0, 4.0, 5.0)),
            Self::Dark => (Vec3::new(-40.0, 3.0, 60.0), Vec3::new(-40.0, 3.0, 50.0)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Subject {
    id: NpcId,
    /// Leave off the catalog helmet, which hides the head.
    bareheaded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Shot {
    pub(super) file: String,
    /// Indices into the staged subjects, left to right.
    pub(super) subjects: Vec<usize>,
    pub(super) light: Light,
    pub(super) rear: bool,
    pub(super) walking: bool,
}

/// Which review the selected installer bound.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Residents,
    Outfits,
    Swatches,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    AwaitScenes,
    Settle { index: usize, remaining: u8 },
    WaitCapture { index: usize, entity: Entity },
}

/// Installs the resident recognition review and its typed progress.
pub(super) fn install_residents(app: &mut App) {
    install(app, Mode::Residents);
}

/// Installs the outfit comparison and its typed progress.
pub(super) fn install_outfits(app: &mut App) {
    install(app, Mode::Outfits);
}

/// Installs the swatch review and its typed progress.
pub(super) fn install_swatches(app: &mut App) {
    install(app, Mode::Swatches);
}

fn install(app: &mut App, mode: Mode) {
    track(app, Step::WaitPlaying);
    app.insert_resource(mode);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput));
}

#[derive(Default)]
pub(super) struct Roster {
    actors: Vec<Entity>,
    shots: Vec<Shot>,
}

/// Everybody in their usual kit, then the helmeted again without it.
fn subjects(everyone: &[NpcId], helmeted: impl Fn(NpcId) -> bool) -> Vec<Subject> {
    let usual = everyone.iter().map(|&id| Subject {
        id,
        bareheaded: false,
    });
    let bareheaded = everyone
        .iter()
        .filter(|&&id| helmeted(id))
        .map(|&id| Subject {
            id,
            bareheaded: true,
        });
    usual.chain(bareheaded).collect()
}

/// The named lineups in catalog order, then one solo view of each subject in
/// every condition, ordered by `rank`.
fn plan(subjects: &[Subject], rank: impl Fn(usize) -> u64) -> Vec<Shot> {
    let everyone: Vec<usize> = (0..subjects.iter().filter(|s| !s.bareheaded).count()).collect();
    let rows: Vec<_> = everyone.chunks(LINEUP_SIZE).collect();
    let mut lineups = Vec::new();
    let mut solos = Vec::new();
    for light in Light::ALL {
        for rear in [false, true] {
            let facing = if rear { "rear" } else { "front" };
            lineups.extend(rows.iter().enumerate().map(|(row, people)| Shot {
                file: format!("roster-lineup-{}-{facing}-{}.png", light.key(), row + 1),
                subjects: people.to_vec(),
                light,
                rear,
                walking: false,
            }));
            for walking in [false, true] {
                solos.extend((0..subjects.len()).map(|subject| Shot {
                    file: String::new(),
                    subjects: vec![subject],
                    light,
                    rear,
                    walking,
                }));
            }
        }
    }
    let mut order: Vec<usize> = (0..solos.len()).collect();
    order.sort_by_key(|&index| rank(index));
    let shuffled = order.into_iter().enumerate().map(|(position, index)| Shot {
        file: format!("roster-view-{:02}.png", position + 1),
        ..solos[index].clone()
    });
    lineups.into_iter().chain(shuffled).collect()
}

fn answer_key(subjects: &[Subject], shots: &[Shot]) -> String {
    let mut key = String::from("file,person,helmet,light,facing,motion\n");
    for shot in shots {
        let people: Vec<_> = shot
            .subjects
            .iter()
            .map(|&index| subjects[index].id.key())
            .collect();
        let bareheaded = shot
            .subjects
            .iter()
            .any(|&index| subjects[index].bareheaded);
        writeln!(
            key,
            "{},{},{},{},{},{}",
            shot.file,
            people.join(" "),
            if bareheaded { "removed" } else { "usual" },
            shot.light.key(),
            if shot.rear { "rear" } else { "front" },
            if shot.walking { "walking" } else { "standing" },
        )
        .expect("writing to a string cannot fail");
    }
    key
}

#[derive(SystemParam)]
struct RosterShotDrive<'w, 's> {
    step: ResMut<'w, Step>,
    mode: Res<'w, Mode>,
    journal: ResMut<'w, QuestJournal>,
    facts: Res<'w, FactCatalog>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, crate::camera::Orbit>,
    spatial: SpatialQuery<'w, 's>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    pending: Query<'w, 's, (), With<PendingScene>>,
    out_dir: Res<'w, OutputDir>,
    npcs: Res<'w, Npcs>,
    areas: Res<'w, crate::content::Areas>,
    items: Res<'w, Items>,
    assets: Res<'w, GameAssets>,
    models: Res<'w, Assets<Gltf>>,
    residents: Query<'w, 's, Entity, With<NpcId>>,
    hud: Query<'w, 's, Entity, (With<Node>, Without<ChildOf>)>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
        ),
    >,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive(mut drive: RosterShotDrive, mut roster: Local<Roster>) {
    match *drive.step {
        Step::WaitPlaying => {
            drive.keys.release(KeyCode::Enter);
            if let Err(error) = stage(&mut drive, &mut roster) {
                fail(&mut drive.exit, error);
                return;
            }
            *drive.step = Step::AwaitScenes;
        }
        Step::AwaitScenes if drive.pending.is_empty() => {
            show(&mut drive, &roster, 0);
        }
        Step::Settle { index, remaining } if remaining > 0 => {
            *drive.step = Step::Settle {
                index,
                remaining: remaining - 1,
            };
        }
        Step::Settle { index, .. } => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                &roster.shots[index].file,
            );
            *drive.step = Step::WaitCapture { index, entity };
        }
        Step::WaitCapture { index, entity } if drive.captures.get(entity).is_err() => {
            if index + 1 < roster.shots.len() {
                show(&mut drive, &roster, index + 1);
            } else {
                drive.exit.write(AppExit::Success);
            }
        }
        _ => {}
    }
}

/// Clear the stage of residents, player and HUD, and spawn the suite's
/// hidden stand-ins.
fn stage(drive: &mut RosterShotDrive, roster: &mut Roster) -> Result<(), String> {
    for entity in drive
        .residents
        .iter()
        .chain(drive.hud.iter())
        .chain([drive.player.0])
    {
        drive.commands.entity(entity).insert(Visibility::Hidden);
    }
    // Nemi greets a new arrival who leaves the tent, over the first lineups.
    drive
        .journal
        .record_declared_fact(&drive.facts, crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    match *drive.mode {
        Mode::Outfits => stage_outfits(drive, roster),
        Mode::Swatches => {
            let (looks, shots) = swatches::plan();
            roster.shots = shots;
            roster.actors = looks
                .into_iter()
                .map(|look| spawn_stand_in(drive, Equipment::default(), look))
                .collect();
            Ok(())
        }
        Mode::Residents => stage_residents(drive, roster),
    }
}

pub(super) fn lineup(shots: &mut Vec<Shot>, label: &str, subjects: std::ops::Range<usize>) {
    for light in Light::ALL {
        for rear in [false, true] {
            let facing = if rear { "rear" } else { "front" };
            shots.push(Shot {
                file: format!("{label}-{}-{facing}.png", light.key()),
                subjects: subjects.clone().collect(),
                light,
                rear,
                walking: false,
            });
        }
    }
}

/// Keep the body and head identical within each row to isolate the cut of the clothing.
fn stage_outfits(drive: &mut RosterShotDrive, roster: &mut Roster) -> Result<(), String> {
    const OUTFITS: [&str; LINEUP_SIZE] = [
        "robes",
        "clan_caster_robes",
        "clan_hunter_armor",
        "common_clothes",
        "guard_armor",
    ];
    for &build in BodyBuild::ALL {
        let appearance = PlayerAppearance::new(AppearanceChoices { build, ..default() })?;
        let first = roster.actors.len();
        for id in OUTFITS {
            let item = ItemKind::parse(id)?;
            drive.items.require(item)?;
            let mut kit = Equipment::default();
            kit.slots.insert(EquipmentSlot::Body, item);
            roster
                .actors
                .push(spawn_stand_in(drive, kit, appearance.profile().clone()));
        }
        lineup(
            &mut roster.shots,
            &format!("outfits-{}", build.key()),
            first..roster.actors.len(),
        );
    }
    Ok(())
}

/// Everybody in the NPC catalog, with the answers written beside the views.
fn stage_residents(drive: &mut RosterShotDrive, roster: &mut Roster) -> Result<(), String> {
    let everyone: Vec<NpcId> = drive.npcs.ids().collect();
    let subjects = subjects(&everyone, |id| {
        let (_, _, kit) = plutonian_game::content::npc_loadout(&drive.npcs, id, &drive.items);
        kit.get(EquipmentSlot::Helmet).is_some()
    });
    roster.actors = subjects
        .iter()
        .map(|&subject| {
            let (_, _, mut equipment) =
                plutonian_game::content::npc_loadout(&drive.npcs, subject.id, &drive.items);
            if subject.bareheaded {
                equipment.slots.remove(&EquipmentSlot::Helmet);
            }
            let appearance = drive.npcs.appearance(subject.id);
            spawn_stand_in(drive, equipment, appearance)
        })
        .collect();
    let shuffle = RandomState::new();
    roster.shots = plan(&subjects, |index| shuffle.hash_one(index));
    let path = drive.out_dir.0.join(KEY_FILE);
    fs::write(&path, answer_key(&subjects, &roster.shots))
        .map_err(|error| format!("Could not write {}: {error}", path.display()))
}

/// A presentation-only person in this kit and profile, without collision, health, dialogue or an identity other systems would act on.
fn spawn_stand_in(
    drive: &mut RosterShotDrive,
    equipment: Equipment,
    appearance: PlutonianAppearance,
) -> Entity {
    let scene = drive
        .models
        .get(&drive.assets.character)
        .expect("the loaded character rig must remain available")
        .scenes[0]
        .clone();
    let stance = if equipment.get(EquipmentSlot::MainHand).is_some() {
        WeaponStance::Drawn
    } else {
        WeaponStance::Holstered
    };
    drive
        .commands
        .spawn((
            equipment,
            stance,
            WeaponAttack::default(),
            NpcGait::default(),
            Transform::default(),
            Visibility::Hidden,
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    ActorVisual::Npc,
                    PendingScene,
                    WorldAssetRoot(scene),
                    Transform::from_scale(Vec3::splat(appearance.scale())),
                    appearance,
                ))
                .observe(scene_ready)
                .observe(bind_actor_animation)
                .observe(bind_equipment_attachments)
                .observe(bind_actor_appearance);
        })
        .id()
}

/// Move the camera to one shot's stage and reveal only its subjects.
fn show(drive: &mut RosterShotDrive, roster: &Roster, index: usize) {
    let shot = &roster.shots[index];
    let (local_spot, local_target) = shot.light.stage();
    let spot = basin_world_point(&drive.areas, local_spot);
    let target = basin_world_point(&drive.areas, local_target);
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    let (_, player, dodge, transform) = &mut *drive.player;
    place_player(
        &drive.spatial,
        &filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        spot,
        target,
        PITCH_RADIANS,
        SUBJECT_DISTANCE_M,
    );
    let ground = transform.translation - Vec3::Y * crate::player::PLAYER_GROUND_OFFSET;
    let away = Vec3::new(target.x - spot.x, 0.0, target.z - spot.z).normalize();
    let facing = if shot.rear { away } else { -away };
    let right = away.cross(Vec3::Y);
    let gait = if shot.walking {
        NpcGait::Walk(WALK_SPEED_MPS)
    } else {
        NpcGait::Idle
    };
    for &actor in &roster.actors {
        drive.commands.entity(actor).insert(Visibility::Hidden);
    }
    let mut offset = -right * LINEUP_SPACING_M * half_span(shot.subjects.len());
    for &subject in &shot.subjects {
        drive.commands.entity(roster.actors[subject]).insert((
            Transform::from_translation(ground + offset).with_rotation(ground_heading(facing)),
            gait,
            Visibility::Inherited,
        ));
        offset += right * LINEUP_SPACING_M;
    }
    *drive.step = Step::Settle {
        index,
        remaining: SETTLE_FRAMES,
    };
}

/// Steps from the middle of a row of `count` to its first place.
fn half_span(count: usize) -> f32 {
    let steps = u16::try_from(count.saturating_sub(1)).expect("a lineup is a handful of people");
    f32::from(steps) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_review_shows_each_subject_once_per_condition_and_keys_every_view() {
        let guards = [NpcId::Sella, NpcId::Orren];
        let everyone: Vec<NpcId> = plutonian_game::content::test_npcs().ids().collect();
        let subjects = subjects(&everyone, |id| guards.contains(&id));
        assert_eq!(subjects.len(), everyone.len() + guards.len());

        // Any ranking is a permutation; reversing proves the order follows it.
        let shots = plan(&subjects, |index| {
            u64::MAX - u64::try_from(index).expect("small")
        });
        let solos: Vec<_> = shots
            .iter()
            .filter(|shot| shot.file.starts_with("roster-view-"))
            .collect();
        assert_eq!(solos[0].subjects, [subjects.len() - 1]);
        let conditions: BTreeSet<_> = solos
            .iter()
            .map(|shot| (shot.subjects[0], shot.light.key(), shot.rear, shot.walking))
            .collect();
        assert_eq!(conditions.len(), solos.len(), "no view repeats");
        assert_eq!(solos.len(), subjects.len() * 8, "no condition is missing");

        let key = answer_key(&subjects, &shots);
        for shot in &shots {
            assert_eq!(
                key.lines()
                    .filter(|line| line.split(',').next() == Some(shot.file.as_str()))
                    .count(),
                1,
                "{} has one answer",
                shot.file
            );
        }
        for shot in solos {
            assert!(
                !shot.file.contains(subjects[shot.subjects[0]].id.key()),
                "a file name must not give the answer away"
            );
        }
    }
}
