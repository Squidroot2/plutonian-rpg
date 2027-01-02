//! Methane Mine slave revolt, garrison defeat tracking, and liberated aftermath.
//!
//! The enslaved frontier mining crew (`doren`, `tessa`, `kerr`, `senna`) stays
//! tucked out of crossfire in the side holding gallery during a solo assault, or
//! rallies onto the extraction floor as [`AlliedFighter`] combatants when a
//! high-Charm player triggers `mine_revolt_started` through Foreman Doren.
//!
//! Once every permanent member of [`METHANE_MINE_GROUP`] is defeated while the
//! Area is resident, [`sync_mine_liberated`] records [`MINE_LIBERATED`] before
//! [`BedSaveSet`] so the bunkhouse checkpoint bed unlocks permanently, active
//! revolting miners stand down, and surviving miners reclaim the extraction
//! floor and bunkhouse threshold.

use crate::{
    GameState,
    allied::{AlliedAction, AlliedFighter},
    clan::METHANE_MINE_GROUP,
    combat::{ActorDefeated, CombatSystems, Dead},
    content::{
        ActorCapability, ActorKind, Areas, MINE_LIBERATED, MINE_REVOLT_STARTED, NpcId, Placements,
        world_point,
    },
    crossing::village::{Homebound, HomeboundSettled, standing_point_near, travel},
    dialogue::{Availability, Speaker},
    enemy::{GroundMovement, ReturnPath},
    hostility::{DefenseGroup, Faction},
    interaction::InteractionSystems,
    navigation::AgentSize,
    npc_flight::FleeState,
    player::{NpcGait, Player},
    quest::QuestJournal,
    save::{BedSaveSet, EncounterId, SleepCommitted},
    statuses::StatusProfile,
    terrain::ground_heading,
    weapon::{WeaponAttack, WeaponStance},
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

/// The frontier mining crew held in the methane mine.
pub const DOREN: NpcId = NpcId::new("doren");
pub const TESSA: NpcId = NpcId::new("tessa");
pub const KERR: NpcId = NpcId::new("kerr");
pub const SENNA: NpcId = NpcId::new("senna");

/// All four enslaved frontier miners in the methane mine.
pub const MINERS: [NpcId; 4] = [DOREN, TESSA, KERR, SENNA];

/// Movement speed for revolting miners advancing onto the extraction floor.
const MINER_COMBAT_SPEED_MPS: f32 = 4.6;
/// Sight radius on the extraction floor so revolting miners spot the cavern
/// Hunters, Caster, and Overseer once they round the flanking passage.
const MINER_SIGHT_M: f32 = 34.0;
/// Leash radius around each miner's extraction-floor rally point, wide enough
/// to pursue onto the work ledge and toward the adit mouth.
const MINER_LEASH_M: f32 = 48.0;

struct MinerPosts {
    id: NpcId,
    rally_local: Vec3,
    rally_facing: Vec3,
    liberated_local: Vec3,
    liberated_facing: Vec3,
    return_delay_s: f32,
}

const MINER_POSTS: [MinerPosts; 4] = [
    MinerPosts {
        id: DOREN,
        rally_local: Vec3::new(53.5, -4.0, 14.0),
        rally_facing: Vec3::new(0.0, 0.0, -1.0),
        liberated_local: Vec3::new(54.5, -4.0, -3.5),
        liberated_facing: Vec3::new(0.0, 0.0, 1.0),
        return_delay_s: 0.2,
    },
    MinerPosts {
        id: TESSA,
        rally_local: Vec3::new(49.5, -4.0, 15.0),
        rally_facing: Vec3::new(0.4, 0.0, -0.9),
        liberated_local: Vec3::new(47.5, -4.0, 9.5),
        liberated_facing: Vec3::new(0.8, 0.0, -0.6),
        return_delay_s: 0.6,
    },
    MinerPosts {
        id: KERR,
        rally_local: Vec3::new(57.5, -4.0, 15.0),
        rally_facing: Vec3::new(-0.4, 0.0, -0.9),
        liberated_local: Vec3::new(57.5, -4.0, 11.0),
        liberated_facing: Vec3::new(-0.8, 0.0, -0.6),
        return_delay_s: 1.0,
    },
    MinerPosts {
        id: SENNA,
        rally_local: Vec3::new(53.5, -4.0, 17.5),
        rally_facing: Vec3::new(0.0, 0.0, -1.0),
        liberated_local: Vec3::new(55.0, -4.0, -11.0),
        liberated_facing: Vec3::new(0.0, 0.0, 1.0),
        return_delay_s: 0.4,
    },
];

/// Whether `id` is one of the methane mine's frontier miners.
pub fn is_miner(id: NpcId) -> bool {
    MINERS.contains(&id)
}

fn posts_for(id: NpcId) -> Option<&'static MinerPosts> {
    MINER_POSTS.iter().find(|entry| entry.id == id)
}

/// World-space liberated post, facing, and departure delay for a methane mine
/// miner once `mine_liberated` is recorded.
pub(crate) fn liberated_post(areas: &Areas, id: NpcId) -> Option<(Vec3, Vec3, f32)> {
    let posts = posts_for(id)?;
    Some((
        world_point(areas, AreaId::MethaneMine, posts.liberated_local),
        posts.liberated_facing,
        posts.return_delay_s,
    ))
}

fn rally_home(areas: &Areas, id: NpcId) -> Option<Transform> {
    let posts = posts_for(id)?;
    let position = world_point(areas, AreaId::MethaneMine, posts.rally_local);
    Some(Transform::from_translation(position).with_rotation(ground_heading(posts.rally_facing)))
}

/// Registers methane mine revolt activation, garrison liberation tracking,
/// stand-down, and settled post behavior.
pub struct MethaneMinePlugin;

impl Plugin for MethaneMinePlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(settle_miners_on_sleep)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                sync_mine_liberated.run_if(mine_not_liberated),
            )
            .add_systems(
                Update,
                (
                    sync_mine_liberated
                        .in_set(CombatSystems::React)
                        .before(BedSaveSet)
                        .run_if(mine_not_liberated),
                    sync_mine_revolt
                        .after(InteractionSystems)
                        .run_if(mine_revolt_active),
                    stand_down_miners_on_liberation
                        .after(sync_mine_liberated)
                        .run_if(mine_is_liberated),
                    begin_miners_return
                        .after(stand_down_miners_on_liberation)
                        .run_if(mine_is_liberated),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn mine_not_liberated(journal: Res<QuestJournal>) -> bool {
    !journal.has_fact(MINE_LIBERATED)
}

fn mine_is_liberated(journal: Res<QuestJournal>) -> bool {
    journal.has_fact(MINE_LIBERATED)
}

fn mine_revolt_active(journal: Res<QuestJournal>) -> bool {
    journal.has_fact(MINE_REVOLT_STARTED) && !journal.has_fact(MINE_LIBERATED)
}

/// Record [`MINE_LIBERATED`] once every permanent member of [`METHANE_MINE_GROUP`]
/// is present in the resident Area and defeated. Never infers victory from an
/// unloaded Area or an empty query.
fn sync_mine_liberated(
    placements: Res<Placements>,
    members: Query<(Entity, &DefenseGroup, Has<Dead>), With<EncounterId>>,
    mut defeats: MessageReader<ActorDefeated>,
    mut commands: Commands,
) {
    let expected = placements
        .encounters()
        .filter(|entry| entry.defense_group() == Some(METHANE_MINE_GROUP))
        .count();
    if expected == 0 {
        return;
    }
    let just_defeated: Vec<Entity> = defeats.read().map(|event| event.0).collect();
    let mut seen = 0usize;
    let mut alive = 0usize;
    for (entity, group, dead) in &members {
        if *group != METHANE_MINE_GROUP {
            continue;
        }
        seen += 1;
        if !dead && !just_defeated.contains(&entity) {
            alive += 1;
        }
    }
    if seen == expected && alive == 0 {
        commands.queue(|world: &mut World| {
            world
                .resource_mut::<QuestJournal>()
                .record_fact(MINE_LIBERATED);
        });
    }
}

/// Promote living frontier miners into allied combatants while the revolt is
/// active and the mine remains occupied.
fn sync_mine_revolt(
    areas: Res<Areas>,
    mut miners: Query<
        (
            Entity,
            &NpcId,
            &mut WeaponStance,
            &mut GroundMovement,
            &mut Speaker,
        ),
        (Without<Dead>, Without<AlliedFighter>),
    >,
    mut commands: Commands,
) {
    for (entity, &id, mut stance, mut movement, mut speaker) in &mut miners {
        let Some(home) = rally_home(&areas, id) else {
            continue;
        };
        stance.set_if_neq(WeaponStance::Drawn);
        movement.speed = MINER_COMBAT_SPEED_MPS;
        movement.destination = None;
        movement.homeward = None;
        if speaker.availability != Availability::Unavailable {
            speaker.availability = Availability::Unavailable;
        }
        commands
            .entity(entity)
            .remove::<(Homebound, HomeboundSettled)>()
            .insert((
                AlliedFighter {
                    home,
                    faction: Faction::Nivalis,
                    speed_mps: MINER_COMBAT_SPEED_MPS,
                    sight_m: MINER_SIGHT_M,
                    leash_m: MINER_LEASH_M,
                },
                AlliedAction::default(),
                ReturnPath::new(AgentSize::Humanoid, AreaId::MethaneMine),
                StatusProfile::new(
                    ActorKind::Npc,
                    [ActorCapability::Movement, ActorCapability::MeleeAttack],
                ),
            ));
    }
}

/// Stand down revolting miners once the Clan garrison is defeated so surviving
/// crew members holster their picks, resume civilian dialogue, and reclaim the
/// mine.
fn stand_down_miners_on_liberation(
    mut miners: Query<
        (
            Entity,
            &NpcId,
            Has<Dead>,
            &mut WeaponStance,
            &mut WeaponAttack,
            &mut GroundMovement,
            &mut NpcGait,
        ),
        With<AlliedFighter>,
    >,
    mut commands: Commands,
) {
    for (entity, &id, dead, mut stance, mut attack, mut movement, mut gait) in &mut miners {
        if !is_miner(id) {
            continue;
        }
        commands
            .entity(entity)
            .remove::<(AlliedFighter, AlliedAction, ReturnPath)>();
        if !dead {
            attack.cancel();
            stance.set_if_neq(WeaponStance::Holstered);
            *movement = travel();
            gait.set_if_neq(NpcGait::Idle);
            commands.entity(entity).insert(StatusProfile::new(
                ActorKind::Npc,
                [ActorCapability::Movement],
            ));
        }
    }
}

/// Send surviving liberated miners from the holding gallery (or their last
/// combat position) to their reclaimed posts on the extraction floor.
fn begin_miners_return(
    areas: Res<Areas>,
    miners: Query<
        (Entity, &NpcId),
        (
            Without<Dead>,
            Without<AlliedFighter>,
            Without<Homebound>,
            Without<HomeboundSettled>,
        ),
    >,
    mut commands: Commands,
) {
    for (entity, &id) in &miners {
        let Some((post, facing, delay)) = liberated_post(&areas, id) else {
            continue;
        };
        commands.entity(entity).insert((
            Homebound::new_at(AreaId::MethaneMine, post, facing, delay),
            travel(),
        ));
    }
}

/// Settle surviving calm miners directly at their liberated posts when a night
/// passes, matching [`crate::clara_abbey`]'s handling of Hollis.
fn settle_miners_on_sleep(
    _event: On<SleepCommitted>,
    journal: Res<QuestJournal>,
    areas: Res<Areas>,
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Player>, With<FleeState>)>>,
    mut miners: Query<
        (
            Entity,
            &NpcId,
            &mut Transform,
            &mut FleeState,
            &mut NpcGait,
            Has<Homebound>,
            Has<HomeboundSettled>,
        ),
        (Without<Dead>, Without<AlliedFighter>),
    >,
    mut commands: Commands,
) {
    if !journal.has_fact(MINE_LIBERATED) {
        return;
    }
    let support = SpatialQueryFilter::from_excluded_entities(actors.iter());
    for (entity, &id, mut pose, mut flee, mut gait, homebound, settled) in &mut miners {
        let Some((post, facing, _)) = liberated_post(&areas, id) else {
            continue;
        };
        if !flee.can_talk() || (settled && !homebound) {
            continue;
        }
        let grounded = standing_point_near(&spatial, &support, post).unwrap_or(post);
        pose.translation = grounded;
        pose.rotation = ground_heading(facing);
        flee.set_residence(grounded);
        gait.set_if_neq(NpcGait::Idle);
        commands
            .entity(entity)
            .remove::<(Homebound, GroundMovement)>()
            .insert(HomeboundSettled);
    }
}
