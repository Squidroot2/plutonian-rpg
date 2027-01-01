//! Authored layout contract and residency wiring for Clara Abbey's high ice
//! (`clara_abbey.glb`) and the Nivalis Basin side of its pass (`clara_pass.glb`).
//!
//! All `*_LOCAL` coordinates are in Bevy-local meters relative to the Area
//! definition's origin and match `scripts/blender/clara_abbey.py`. The pass faces south
//! (`+Z`), so the whole Area continues the way the player was already walking.

use crate::{
    GameState,
    clan::HUNTING_CAMP_GROUP,
    combat::{ActorDefeated, CombatSystems, Dead},
    content::{Areas, NpcId, Placements},
    crossing::village::{Homebound, HomeboundSettled, standing_point_near, travel},
    enemy::GroundMovement,
    hostility::DefenseGroup,
    interaction::InteractionSystems,
    loading::GameAssets,
    npc_flight::FleeState,
    player::{NpcGait, Player},
    quest::{FactId, QuestJournal},
    save::{BedSaveSet, EncounterId, SleepCommitted},
    terrain::ground_heading,
    world::{AreaId, SessionEntity, SpawnAreaContent, WorldLayout},
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;

pub use plutonian_asset_contracts::models::{CLARA_ABBEY_MODEL, CLARA_PASS_MODEL};

/// Authored facts recording the Clan hunting camp's resolution and Hollis's release.
pub const CLARA_CAMP_PERSUADED: FactId = FactId::new("clara_camp_persuaded");
pub const CLARA_CAMP_DEFEATED: FactId = FactId::new("clara_camp_defeated");
pub const HOLLIS_FREED: FactId = FactId::new("hollis_freed");

/// Foot of the cleft in the Nivalis Basin pass, south of the Crossing Inn.
pub const PASS_MOUTH: Vec3 = Vec3::new(-110.0, -1.46, 529.2);
/// Safe Nivalis Basin landing north of [`PASS_MOUTH`], facing back over the Flats.
pub const PASS_RETURN: Vec3 = Vec3::new(-110.0, -1.46, 524.6);

/// Player landing between the arrival cairns, facing south up the ridge.
pub const PASS_LANDING_LOCAL: Vec3 = Vec3::ZERO;
/// Return-prompt anchor at the foot of the arrival cleft.
pub const PASS_EXIT_LOCAL: Vec3 = Vec3::new(0.0, 0.0, -5.4);
/// Middle of the abbey's central hall, between the hearth and the dais.
pub const HALL_LOCAL: Vec3 = Vec3::new(0.0, 15.04, 178.0);
/// Middle of the Clan hunting camp on the outer shelf.
pub const CAMP_LOCAL: Vec3 = Vec3::new(50.0, 7.5, 238.0);
/// Readable Clan hunting note beside the northern lit focus rig.
pub const CAMP_NOTE_LOCAL: Vec3 = Vec3::new(52.4, 7.5, 230.0);
/// Readable field notes on the three stone stands along Fellow Hollis's trail,
/// matching `fellow_trail` in `scripts/blender/clara_abbey.py`.
pub const FELLOW_FIELD_NOTES: &[(Vec3, &str, crate::dialogue::NoticeId)] = &[
    (
        Vec3::new(36.5, 15.25, 151.8),
        "Read the first field note",
        crate::dialogue::NoticeId::FellowFirstNote,
    ),
    (
        Vec3::new(60.6, 11.24, 180.0),
        "Read the second field note",
        crate::dialogue::NoticeId::FellowShelfNote,
    ),
    (
        Vec3::new(66.0, 9.43, 201.5),
        "Read the third field note",
        crate::dialogue::NoticeId::FellowLastNote,
    ),
];
/// Hollis's home post on the east side of the abbey courtyard, mirroring Cael.
pub const HOLLIS_ABBEY_LOCAL: Vec3 = Vec3::new(5.2, 15.04, 158.5);
/// Facing direction for Hollis at his courtyard post.
pub const HOLLIS_ABBEY_FACING: Vec3 = Vec3::new(-1.0, 0.0, 0.0);

/// World position of Hollis's Clara Abbey home post.
pub(crate) fn hollis_abbey_post(areas: &Areas) -> Vec3 {
    crate::content::world_point(areas, AreaId::ClaraAbbey, HOLLIS_ABBEY_LOCAL)
}

pub struct ClaraAbbeyPlugin;

impl Plugin for ClaraAbbeyPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(spawn_high_ice)
            .add_observer(settle_hollis_on_sleep)
            .add_systems(
                OnTransition {
                    exited: GameState::Loading,
                    entered: GameState::Playing,
                },
                sync_hunting_camp_defeated.run_if(hunting_camp_not_defeated),
            )
            .add_systems(
                Update,
                (
                    sync_hunting_camp_defeated
                        .in_set(CombatSystems::React)
                        .before(BedSaveSet)
                        .run_if(hunting_camp_not_defeated),
                    begin_hollis_return
                        .after(InteractionSystems)
                        .run_if(hollis_is_freed),
                )
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn hunting_camp_not_defeated(journal: Res<QuestJournal>) -> bool {
    !journal.has_fact(CLARA_CAMP_DEFEATED)
}

fn hollis_is_freed(journal: Res<QuestJournal>) -> bool {
    journal.has_fact(HOLLIS_FREED)
}

fn sync_hunting_camp_defeated(
    placements: Res<Placements>,
    members: Query<(Entity, &DefenseGroup, Has<Dead>), With<EncounterId>>,
    mut defeats: MessageReader<ActorDefeated>,
    mut commands: Commands,
) {
    let expected = placements
        .encounters()
        .filter(|entry| entry.defense_group() == Some(HUNTING_CAMP_GROUP))
        .count();
    if expected == 0 {
        return;
    }
    let just_defeated: Vec<Entity> = defeats.read().map(|event| event.0).collect();
    let mut seen = 0usize;
    let mut alive = 0usize;
    for (entity, group, dead) in &members {
        if *group != HUNTING_CAMP_GROUP {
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
                .record_fact(CLARA_CAMP_DEFEATED);
        });
    }
}

fn begin_hollis_return(
    areas: Res<Areas>,
    hollis: Query<(Entity, &NpcId), (Without<Dead>, Without<Homebound>, Without<HomeboundSettled>)>,
    mut commands: Commands,
) {
    for (entity, &id) in &hollis {
        if id != NpcId::Hollis {
            continue;
        }
        commands.entity(entity).insert((
            Homebound::new_at(
                AreaId::ClaraAbbey,
                hollis_abbey_post(&areas),
                HOLLIS_ABBEY_FACING,
                0.0,
            ),
            travel(),
        ));
    }
}

fn settle_hollis_on_sleep(
    _event: On<SleepCommitted>,
    journal: Res<QuestJournal>,
    areas: Res<Areas>,
    spatial: SpatialQuery,
    actors: Query<Entity, Or<(With<Player>, With<FleeState>)>>,
    mut hollis: Query<
        (
            Entity,
            &NpcId,
            &mut Transform,
            &mut FleeState,
            &mut NpcGait,
            Has<Homebound>,
            Has<HomeboundSettled>,
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    if !journal.has_fact(HOLLIS_FREED) {
        return;
    }
    let home = hollis_abbey_post(&areas);
    for (entity, &id, mut pose, mut flee, mut gait, homebound, settled) in &mut hollis {
        if id != NpcId::Hollis || !flee.can_talk() || (settled && !homebound) {
            continue;
        }
        let support = SpatialQueryFilter::from_excluded_entities(actors.iter());
        let grounded = standing_point_near(&spatial, &support, home).unwrap_or(home);
        pose.translation = grounded;
        pose.rotation = ground_heading(HOLLIS_ABBEY_FACING);
        flee.set_residence(grounded);
        gait.set_if_neq(NpcGait::Idle);
        commands
            .entity(entity)
            .remove::<(Homebound, GroundMovement)>()
            .insert(HomeboundSettled);
    }
}

fn spawn_high_ice(
    event: On<SpawnAreaContent>,
    assets: Res<GameAssets>,
    (layout, areas): (Res<WorldLayout>, Res<Areas>),
    mut commands: Commands,
) {
    if event.area != AreaId::ClaraAbbey || *layout != WorldLayout::Campaign {
        return;
    }
    if assets.area_scenes(AreaId::ClaraAbbey).is_none() {
        return;
    }
    for &(local, label, notice) in FELLOW_FIELD_NOTES {
        commands.spawn((
            SessionEntity,
            Name::new("Fellow Hollis field note"),
            crate::interaction::ReadableNotice {
                id: notice.id(),
                area: AreaId::ClaraAbbey,
                label: label.into(),
                notice,
            },
            Transform::from_translation(crate::content::world_point(
                &areas,
                AreaId::ClaraAbbey,
                local,
            )),
        ));
    }
    commands.spawn((
        SessionEntity,
        Name::new("Clan hunting note"),
        crate::interaction::ReadableNotice {
            id: crate::dialogue::NoticeId::ClanHuntingNote.id(),
            area: AreaId::ClaraAbbey,
            label: "Read the hunting note".into(),
            notice: crate::dialogue::NoticeId::ClanHuntingNote,
        },
        Transform::from_translation(crate::content::world_point(
            &areas,
            AreaId::ClaraAbbey,
            CAMP_NOTE_LOCAL,
        )),
    ));
}
