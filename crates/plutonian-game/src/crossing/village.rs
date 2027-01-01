use crate::{
    GameState,
    combat::Dead,
    content::{Areas, NpcId, Npcs, world_point},
    dialogue::{Dialogue, Speaker},
    enemy::{self, GroundMovement},
    navigation::{
        AgentSize, FollowOutcome, PathFollower, PathKey, PathPriority, PathQueue, PathSlot,
    },
    npc_flight::{self, FleeState},
    player::{NpcGait, Player},
    terrain::{ground_heading, walkable_height},
    world::AreaId,
};
use avian3d::prelude::*;
use bevy::{
    ecs::{schedule::ScheduleConfigs, system::ScheduleSystem},
    prelude::*,
};

const WALK_SPEED_MPS: f32 = 1.95;
const ARRIVAL_RADIUS_M: f32 = 0.16;
const ACTOR_PROBE_Y: f32 = 0.6;
const ACTOR_PROBE_RANGE_M: f32 = 3.0;
pub(crate) use plutonian_content::SPEAKER_HEIGHT_M;

pub(super) struct Residence {
    /// Home in Nivalis-Basin-local horizontal metres (`x`, `z`).
    home_local: Vec2,
    delay_seconds: f32,
    pub(super) facing: Vec3,
}

impl Residence {
    /// The home resolved into world space through the Basin definition.
    /// The local height is zero, so the world Y is the Basin origin's Y:
    /// probes cast down from just above it find the shifted floor.
    pub(super) fn world_home(&self, areas: &Areas) -> Vec3 {
        world_point(
            areas,
            AreaId::NivalisBasin,
            Vec3::new(self.home_local.x, 0.0, self.home_local.y),
        )
    }

    /// The standing position on the floor, if there is one.
    fn standing_point(
        &self,
        areas: &Areas,
        spatial: &SpatialQuery,
        filter: &SpatialQueryFilter,
    ) -> Option<Vec3> {
        standing_point_near(spatial, filter, self.world_home(areas))
    }

    pub(super) fn pose(
        &self,
        areas: &Areas,
        pose: Transform,
        spatial: &SpatialQuery,
        player: Option<Entity>,
    ) -> Transform {
        let filter = SpatialQueryFilter::from_excluded_entities(player);
        let point = self
            .standing_point(areas, spatial, &filter)
            .unwrap_or_else(|| self.world_home(areas).with_y(pose.translation.y));
        pose.with_translation(point)
            .with_rotation(ground_heading(self.facing))
    }
}

/// Probe the walkable floor near `home`.
pub(crate) fn standing_point_near(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    home: Vec3,
) -> Option<Vec3> {
    let probe = home + Vec3::Y * ACTOR_PROBE_Y;
    walkable_height(spatial, filter, probe, ACTOR_PROBE_RANGE_M, 0.0).map(|y| probe.with_y(y))
}

const ISERA: Residence = Residence {
    home_local: Vec2::new(-8.15, -1.0),
    delay_seconds: 1.45,
    facing: Vec3::new(1.0, 0.0, 0.4),
};

const VEY: Residence = Residence {
    home_local: Vec2::new(-5.8, -2.65),
    delay_seconds: 0.25,
    facing: Vec3::new(0.7, 0.0, 1.0),
};

const TOVAN: Residence = Residence {
    home_local: Vec2::new(-11.70, 7.22),
    delay_seconds: 1.05,
    facing: Vec3::new(1.0, 0.0, 0.35),
};

const ORLA: Residence = Residence {
    home_local: Vec2::new(8.55, 9.0),
    delay_seconds: 0.65,
    facing: Vec3::new(-1.0, 0.0, 0.25),
};

/// The auditor's walk-in ends at the courtyard post rather than a home.
const AUDITOR: Residence = Residence {
    home_local: Vec2::new(
        super::crossing::COURTYARD_AUDITOR_POST_LOCAL.x,
        super::crossing::COURTYARD_AUDITOR_POST_LOCAL.z,
    ),
    delay_seconds: 0.0,
    facing: super::caravan::COURTYARD_AUDITOR_FACING,
};

pub(super) fn residence(id: NpcId) -> &'static Residence {
    match id {
        NpcId::Isera => &ISERA,
        NpcId::Vey => &VEY,
        NpcId::Tovan => &TOVAN,
        NpcId::Orla => &ORLA,
        NpcId::Auditor => &AUDITOR,
        _ => unreachable!("only caravan villagers and the auditor walk home"),
    }
}

/// Marker inserted once a [`Homebound`] actor has settled at its destination.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct HomeboundSettled;

/// An NPC walking over the navigation mesh to where it will stand.
#[derive(Component)]
pub struct Homebound {
    area: AreaId,
    home: Vec3,
    facing: Vec3,
    delay_seconds: f32,
    /// The destination on the floor, probed once when the walk first needs it.
    goal: Option<Vec3>,
    path: PathFollower,
    /// Whether this walk has already logged that it has no route.
    warned: bool,
}

impl Homebound {
    /// Start a walk home, resolving the residence through the Basin
    /// definition into the world-space home the walk targets.
    pub fn new(areas: &Areas, id: NpcId) -> Self {
        let residence = residence(id);
        Self::new_at(
            AreaId::NivalisBasin,
            residence.world_home(areas),
            residence.facing,
            residence.delay_seconds,
        )
    }

    pub(crate) fn new_at(area: AreaId, home: Vec3, facing: Vec3, delay_seconds: f32) -> Self {
        Self {
            area,
            home,
            facing,
            delay_seconds,
            goal: None,
            path: PathFollower::new(AgentSize::Humanoid),
            warned: false,
        }
    }

    pub fn snapshot(&self) -> SavedHomebound {
        SavedHomebound {
            delay_seconds: self.delay_seconds,
        }
    }

    /// Resume a captured walk, planning afresh from wherever the NPC now
    /// stands. Only the remaining delay is saved, so the restored walk
    /// resolves its home and cached goal again in current world space.
    pub fn restore(areas: &Areas, id: NpcId, saved: &SavedHomebound) -> Self {
        Self {
            delay_seconds: saved.delay_seconds,
            ..Self::new(areas, id)
        }
    }

    /// Resume a captured walk in `area`, planning afresh from wherever the NPC now stands.
    pub(crate) fn restore_at(
        area: AreaId,
        home: Vec3,
        facing: Vec3,
        saved: &SavedHomebound,
    ) -> Self {
        Self::new_at(area, home, facing, saved.delay_seconds)
    }
}

/// A walker's remaining departure delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedHomebound {
    pub(crate) delay_seconds: f32,
}

pub(super) fn movement_systems() -> ScheduleConfigs<ScheduleSystem> {
    (
        walk_home
            .after(super::caravan::place_auditor)
            .before(enemy::move_ground_enemies)
            .run_if(enemy::no_dialogue),
        animate_homeward
            .after(enemy::move_ground_enemies)
            .before(npc_flight::move_fleeing_actors),
    )
        .run_if(in_state(GameState::Playing))
}

fn walk_home(
    time: Res<Time<Fixed>>,
    mut queue: ResMut<PathQueue>,
    layout: Option<Res<crate::world::WorldLayout>>,
    spatial: SpatialQuery,
    npcs: Res<Npcs>,
    actors: Query<Entity, Or<(With<Player>, With<FleeState>)>>,
    mut residents: Query<
        (
            Entity,
            &NpcId,
            &Transform,
            &mut Homebound,
            &mut GroundMovement,
            &mut FleeState,
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    let delta = time.delta_secs();
    let layout = layout.as_deref().copied();
    for (entity, id, pose, mut walk, mut movement, mut flee) in &mut residents {
        movement.destination = None;
        if !flee.can_talk() {
            // A flee can end anywhere, so the walk plans again from there.
            walk.path.clear_in(&mut queue);
            continue;
        }
        if walk.delay_seconds > 0.0 {
            walk.delay_seconds -= delta;
            continue;
        }

        let home = walk.home;
        if pose.translation.xz().distance(home.xz()) > ARRIVAL_RADIUS_M {
            if walk.goal.is_none() {
                let support = SpatialQueryFilter::from_excluded_entities(actors.iter());
                walk.goal = standing_point_near(&spatial, &support, home);
            }
            // Without a floor the query reports the walk as off the mesh.
            let goal = walk.goal.unwrap_or_else(|| home.with_y(pose.translation.y));
            movement.destination = next_corner(
                entity, &mut queue, layout, *id, &mut walk, pose, goal, delta,
            );
            continue;
        }
        walk.path.clear_in(&mut queue);
        flee.set_residence(pose.translation);
        // Hit behaviors were assembled when the resident settled or was
        // restored; arrival only grants the speaker.
        commands
            .entity(entity)
            .remove::<(Homebound, GroundMovement)>()
            .insert((
                Transform {
                    rotation: ground_heading(walk.facing),
                    ..*pose
                },
                speaker(&npcs, *id),
                NpcGait::Idle,
                HomeboundSettled,
            ));
    }
}

/// Where to step next, or `None` to stand and wait for a route.
fn next_corner(
    entity: Entity,
    queue: &mut PathQueue,
    layout: Option<crate::world::WorldLayout>,
    id: NpcId,
    walk: &mut Homebound,
    pose: &Transform,
    goal: Vec3,
    delta: f32,
) -> Option<Vec3> {
    match walk.path.follow(
        queue,
        PathKey::new(entity, PathSlot::Homebound),
        walk.area,
        PathPriority::Observable,
        pose.translation,
        goal,
        delta,
        layout,
    ) {
        // The path can end just short of the goal, so close the gap directly.
        FollowOutcome::Corner(corner) => Some(corner),
        FollowOutcome::Arrived => Some(goal),
        FollowOutcome::Pending => None,
        FollowOutcome::Failed(error) => {
            if !walk.warned {
                warn!(
                    "{id:?} has no route home from {}: {error:?}",
                    pose.translation
                );
                walk.warned = true;
            }
            None
        }
    }
}

fn animate_homeward(
    dialogue: Res<Dialogue>,
    mut actors: Query<(&GroundMovement, &FleeState, &mut NpcGait), With<Homebound>>,
) {
    for (movement, flee, mut gait) in &mut actors {
        if flee.can_talk() {
            gait.set_if_neq(if !dialogue.is_open() && movement.moving {
                NpcGait::Walk(movement.speed)
            } else {
                NpcGait::Idle
            });
        }
    }
}

pub fn travel() -> GroundMovement {
    GroundMovement::new(WALK_SPEED_MPS, 0.0)
}

pub(crate) fn speaker(npcs: &Npcs, id: NpcId) -> Speaker {
    Speaker::new(id, npcs.area(id), SPEAKER_HEIGHT_M)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn shifted_areas(delta: Vec3) -> Areas {
        let mut areas = crate::content::test_areas();
        crate::content::shift_area_origin(&mut areas, AreaId::NivalisBasin, delta);
        areas
    }

    #[test]
    fn shifted_basin_moves_residence_homes_and_restored_walks() {
        let delta = Vec3::new(120.0, 35.0, -240.0);
        let shifted = shifted_areas(delta);
        let base = crate::content::test_areas();
        for id in [
            NpcId::Isera,
            NpcId::Vey,
            NpcId::Tovan,
            NpcId::Orla,
            NpcId::Auditor,
        ] {
            let expected = residence(id).world_home(&base) + delta;
            assert_eq!(residence(id).world_home(&shifted), expected, "{id:?}");
            let saved = SavedHomebound { delay_seconds: 2.0 };
            let restored = Homebound::restore(&shifted, id, &saved);
            assert_eq!(restored.home, expected, "{id:?}");
            assert_eq!(restored.delay_seconds, saved.delay_seconds, "{id:?}");
            assert!(
                restored.goal.is_none(),
                "{id:?}: a restored walk recomputes its goal in world space"
            );
            assert_eq!(
                Homebound::new(&shifted, id).home,
                expected,
                "{id:?}: a fresh walk and a restored walk share the home"
            );
        }
    }

    #[test]
    fn settled_pose_fallback_keeps_the_grounded_world_y() {
        let delta = Vec3::new(120.0, 35.0, -240.0);
        let shifted = shifted_areas(delta);
        let grounded_y = 7.0;
        let expected = residence(NpcId::Vey)
            .world_home(&shifted)
            .with_y(grounded_y);
        let mut app = crate::enemy::tests::test_app();
        let pose = app
            .world_mut()
            .run_system_once(move |spatial: SpatialQuery| {
                residence(NpcId::Vey).pose(
                    &shifted,
                    Transform::from_translation(Vec3::new(1.0, grounded_y, 2.0)),
                    &spatial,
                    None,
                )
            })
            .expect("settled pose query runs");
        assert_eq!(pose.translation, expected);
    }
}
