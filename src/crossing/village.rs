use crate::{
    GameState,
    combat::Dead,
    content::NpcId,
    dialogue::{Dialogue, Speaker},
    enemy::{self, GroundMovement},
    navigation::{AgentSize, Navigation, PathFollower},
    nemi::{self, FleeState},
    player::{NpcGait, Player},
    terrain::{ground_heading, walkable_height},
    world::{Area, SessionEntity},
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
const SPEAKER_HEIGHT_M: f32 = 0.95;

#[derive(Clone, Copy)]
pub(crate) struct Doorway {
    pub(crate) outside: Vec2,
    pub(crate) threshold: Vec2,
    width_m: f32,
    depth_m: f32,
}

impl Doorway {
    /// Route a returning resident around the walls and through the opening.
    pub(crate) fn approach(self, from: Vec2, home: Vec2) -> Vec2 {
        const WALL_CLEARANCE_M: f32 = 0.55;
        const DOOR_ALIGNMENT_M: f32 = 0.45;
        let inward = (self.threshold - self.outside).normalize();
        let across = inward.perp();
        let offset = from - self.threshold;
        let depth = offset.dot(inward);
        let side = offset.dot(across);
        let wall = self.width_m * 0.5;
        if depth >= 0.12 && depth < self.depth_m && side.abs() < wall {
            return home;
        }
        let clear_wall = wall + WALL_CLEARANCE_M;
        let around_wall = across * clear_wall.copysign(side);
        if depth >= self.depth_m && side.abs() < clear_wall - 0.05 {
            return self.threshold + inward * depth + around_wall;
        }
        if depth > -WALL_CLEARANCE_M && side.abs() >= wall {
            return self.outside + around_wall;
        }
        if side.abs() > DOOR_ALIGNMENT_M || (from - self.outside).dot(inward) < -0.25 {
            return self.outside;
        }
        home
    }
}

pub(super) struct Residence {
    home: Vec2,
    delay_seconds: f32,
    pub(super) facing: Vec3,
    pub(super) entrance: Option<Doorway>,
}

impl Residence {
    fn at_height(&self, y: f32) -> Vec3 {
        Vec3::new(self.home.x, y, self.home.y)
    }

    /// The standing position on the floor, if there is one.
    fn standing_point(&self, spatial: &SpatialQuery, filter: &SpatialQueryFilter) -> Option<Vec3> {
        let probe = self.at_height(ACTOR_PROBE_Y);
        walkable_height(spatial, filter, probe, ACTOR_PROBE_RANGE_M, 0.0).map(|y| probe.with_y(y))
    }

    pub(super) fn pose(
        &self,
        pose: Transform,
        spatial: &SpatialQuery,
        player: Option<Entity>,
    ) -> Transform {
        let filter = SpatialQueryFilter::from_excluded_entities(player);
        let point = self
            .standing_point(spatial, &filter)
            .unwrap_or_else(|| self.at_height(pose.translation.y));
        pose.with_translation(point)
            .with_rotation(ground_heading(self.facing))
    }
}

const FAMILY_DOOR: Doorway = Doorway {
    outside: Vec2::new(-5.1, -1.0),
    threshold: Vec2::new(-6.4, -1.0),
    width_m: 7.2,
    depth_m: 7.2,
};

const WORKSHOP_DOOR: Doorway = Doorway {
    outside: Vec2::new(-8.3, 8.0),
    threshold: Vec2::new(-9.4, 8.0),
    width_m: 6.6,
    depth_m: 7.2,
};

const ISERA: Residence = Residence {
    home: Vec2::new(-8.15, -1.0),
    delay_seconds: 1.45,
    facing: Vec3::new(1.0, 0.0, 0.4),
    entrance: Some(FAMILY_DOOR),
};

const VEY: Residence = Residence {
    home: Vec2::new(-5.8, -2.65),
    delay_seconds: 0.25,
    facing: Vec3::new(0.7, 0.0, 1.0),
    entrance: None,
};

const TOVAN: Residence = Residence {
    home: Vec2::new(-11.70, 7.22),
    delay_seconds: 1.05,
    facing: Vec3::new(1.0, 0.0, 0.35),
    entrance: Some(WORKSHOP_DOOR),
};

const ORLA: Residence = Residence {
    home: Vec2::new(8.55, 9.0),
    delay_seconds: 0.65,
    facing: Vec3::new(-1.0, 0.0, 0.25),
    entrance: None,
};

/// The auditor's walk-in ends at the courtyard post rather than a home.
const AUDITOR: Residence = Residence {
    home: Vec2::new(
        super::caravan::COURTYARD_AUDITOR_POST.x,
        super::caravan::COURTYARD_AUDITOR_POST.z,
    ),
    delay_seconds: 0.0,
    facing: super::caravan::COURTYARD_AUDITOR_FACING,
    entrance: None,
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

/// An NPC walking over the navigation mesh to where it will stand.
#[derive(Component)]
pub(crate) struct Homebound {
    residence: &'static Residence,
    delay_seconds: f32,
    /// The destination on the floor, probed once when the walk first needs it.
    goal: Option<Vec3>,
    path: PathFollower,
    /// Whether this walk has already logged that it has no route.
    warned: bool,
}

impl Homebound {
    pub(crate) fn new(id: NpcId) -> Self {
        let residence = residence(id);
        Self {
            residence,
            delay_seconds: residence.delay_seconds,
            goal: None,
            path: PathFollower::new(AgentSize::Humanoid),
            warned: false,
        }
    }

    pub(crate) fn snapshot(&self) -> SavedHomebound {
        SavedHomebound {
            delay_seconds: self.delay_seconds,
        }
    }

    /// Resume a captured walk, planning afresh from wherever the NPC now stands.
    pub(crate) fn restore(id: NpcId, saved: &SavedHomebound) -> Self {
        Self {
            delay_seconds: saved.delay_seconds,
            ..Self::new(id)
        }
    }
}

/// A walker's remaining departure delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SavedHomebound {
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
            .before(nemi::move_fleeing_actors),
    )
        .run_if(in_state(GameState::Playing))
}

fn walk_home(
    time: Res<Time<Fixed>>,
    navigation: Navigation,
    spatial: SpatialQuery,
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
    for (entity, id, pose, mut walk, mut movement, mut flee) in &mut residents {
        movement.destination = None;
        if !flee.can_talk() {
            // A flee can end anywhere, so the walk plans again from there.
            walk.path.clear();
            continue;
        }
        if walk.delay_seconds > 0.0 {
            walk.delay_seconds -= delta;
            continue;
        }

        let home = walk.residence.home;
        if pose.translation.xz().distance(home) > ARRIVAL_RADIUS_M {
            if walk.goal.is_none() {
                let support = SpatialQueryFilter::from_excluded_entities(actors.iter());
                walk.goal = walk.residence.standing_point(&spatial, &support);
            }
            // Without a floor the query reports the walk as off the mesh.
            let goal = walk
                .goal
                .unwrap_or_else(|| walk.residence.at_height(pose.translation.y));
            movement.destination = next_corner(&navigation, *id, &mut walk, pose, goal, delta);
            continue;
        }
        flee.set_residence(pose.translation, walk.residence.entrance);
        commands
            .entity(entity)
            .remove::<(Homebound, GroundMovement)>()
            .insert((
                Transform {
                    rotation: ground_heading(walk.residence.facing),
                    ..*pose
                },
                speaker(*id),
                NpcGait::Idle,
            ));
    }
}

/// Where to step next, or `None` to stand and wait for a route.
fn next_corner(
    navigation: &Navigation,
    id: NpcId,
    walk: &mut Homebound,
    pose: &Transform,
    goal: Vec3,
    delta: f32,
) -> Option<Vec3> {
    match walk
        .path
        .follow(navigation, Area::Surface, pose.translation, goal, delta)
    {
        // The path can end just short of the goal, so close the gap directly.
        Ok(corner) => Some(corner.unwrap_or(goal)),
        Err(error) => {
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

pub(crate) fn travel() -> GroundMovement {
    GroundMovement::new(WALK_SPEED_MPS, 0.0)
}

pub(crate) fn speaker(id: NpcId) -> Speaker {
    Speaker::new(id, Area::Surface, SPEAKER_HEIGHT_M)
}

pub(crate) fn light_homes(commands: &mut Commands) {
    for (name, position, amber) in [
        ("Family hearth", Vec3::new(-12.79, 0.45, -1.62), true),
        ("Workshop bench light", Vec3::new(-13.75, 0.70, 6.30), false),
        ("Orla’s hearth", Vec3::new(14.18, 0.36, 10.62), true),
        ("Keeper’s lens light", Vec3::new(5.80, 0.43, 18.34), false),
        ("Barracks hearth", Vec3::new(-11.75, 0.44, -10.70), true),
    ] {
        commands.spawn((
            SessionEntity,
            Name::new(name),
            Transform::from_translation(position),
            PointLight {
                color: if amber {
                    Color::srgb(1.0, 0.57, 0.28)
                } else {
                    Color::srgb(0.43, 0.69, 0.90)
                },
                intensity: 8_000.0,
                range: 6.5,
                ..default()
            },
        ));
    }
    // Ceiling work lights illuminate the aisle and both bunks from above.
    for (name, position) in [
        ("Barracks watch lamp", Vec3::new(-6.85, 1.99, -7.43)),
        ("Barracks bunk lamp", Vec3::new(-10.52, 1.99, -11.49)),
    ] {
        commands.spawn((
            SessionEntity,
            Name::new(name),
            Transform::from_translation(position),
            PointLight {
                color: Color::srgb(1.0, 0.57, 0.28),
                intensity: 16_000.0,
                range: 6.0,
                ..default()
            },
        ));
    }
    commands.spawn((
        SessionEntity,
        Name::new("Village approach lantern"),
        Transform::from_xyz(-11.7, 0.85, 12.6),
        PointLight {
            color: Color::srgb(0.84, 0.51, 0.28),
            intensity: 8_500.0,
            range: 9.0,
            ..default()
        },
    ));
}
