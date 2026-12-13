use crate::{
    GameState,
    combat::Dead,
    content::NpcId,
    dialogue::{Dialogue, Speaker},
    enemy::{self, GroundMovement},
    nemi::{self, FleeState},
    player::NpcGait,
    terrain::{ground_heading, walkable_height},
    world::{Area, SessionEntity},
};
use avian3d::prelude::*;
use bevy::{
    ecs::{schedule::ScheduleConfigs, system::ScheduleSystem},
    prelude::*,
};

const WALK_SPEED_MPS: f32 = 1.95;
const WAYPOINT_RADIUS_M: f32 = 0.16;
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
    route: &'static [Vec2],
    delay_seconds: f32,
    pub(super) facing: Vec3,
    pub(super) entrance: Option<Doorway>,
}

impl Residence {
    pub(super) fn home(&self) -> Vec2 {
        *self
            .route
            .last()
            .expect("a residence has a standing position")
    }

    pub(super) fn pose(
        &self,
        pose: Transform,
        spatial: &SpatialQuery,
        player: Option<Entity>,
    ) -> Transform {
        let point = self.home();
        let probe = Vec3::new(point.x, ACTOR_PROBE_Y, point.y);
        let filter = SpatialQueryFilter::from_excluded_entities(player);
        let y = walkable_height(spatial, &filter, probe, ACTOR_PROBE_RANGE_M, 0.0)
            .unwrap_or(pose.translation.y);
        pose.with_translation(probe.with_y(y))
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
    route: &[
        Vec2::new(-34.8, 22.6),
        Vec2::new(-30.0, 22.6),
        Vec2::new(-29.8, 15.8),
        Vec2::new(-18.0, 15.6),
        Vec2::new(-7.0, 12.6),
        Vec2::new(-5.25, 4.0),
        FAMILY_DOOR.outside,
        FAMILY_DOOR.threshold,
        Vec2::new(-8.15, -1.0),
    ],
    delay_seconds: 1.45,
    facing: Vec3::new(1.0, 0.0, 0.4),
    entrance: Some(FAMILY_DOOR),
};

const VEY: Residence = Residence {
    route: &[
        Vec2::new(-32.7, 15.1),
        Vec2::new(-18.0, 14.9),
        Vec2::new(-7.6, 12.2),
        Vec2::new(-4.65, 3.8),
        Vec2::new(-4.55, -2.65),
        Vec2::new(-5.8, -2.65),
    ],
    delay_seconds: 0.25,
    facing: Vec3::new(0.7, 0.0, 1.0),
    entrance: None,
};

const TOVAN: Residence = Residence {
    route: &[
        Vec2::new(-20.4, 21.8),
        Vec2::new(-17.6, 16.1),
        Vec2::new(-8.6, 13.2),
        WORKSHOP_DOOR.outside,
        WORKSHOP_DOOR.threshold,
        Vec2::new(-11.55, 8.0),
        Vec2::new(-11.70, 7.22),
    ],
    delay_seconds: 1.05,
    facing: Vec3::new(1.0, 0.0, 0.35),
    entrance: Some(WORKSHOP_DOOR),
};

const ORLA: Residence = Residence {
    route: &[
        Vec2::new(-25.5, 14.0),
        Vec2::new(-18.0, 14.1),
        Vec2::new(-8.4, 12.9),
        Vec2::new(0.5, 11.9),
        Vec2::new(6.5, 13.1),
        Vec2::new(7.75, 10.6),
        Vec2::new(8.55, 9.0),
    ],
    delay_seconds: 0.65,
    facing: Vec3::new(-1.0, 0.0, 0.25),
    entrance: None,
};

const AUDITOR_ROAD_START: usize = 5;
const AUDITOR_ROAD_TO_COURTYARD: [Vec2; 17] = [
    Vec2::new(-107.5, 89.0),
    Vec2::new(-103.0, 78.0),
    Vec2::new(-89.0, 73.0),
    Vec2::new(-75.0, 67.0),
    Vec2::new(-61.0, 63.0),
    Vec2::new(-53.0, 59.0),
    Vec2::new(-42.0, 55.0),
    Vec2::new(-34.5, 49.0),
    Vec2::new(-30.0, 43.0),
    Vec2::new(-30.0, 28.0),
    Vec2::new(-30.0, 22.6),
    Vec2::new(-29.8, 15.8),
    Vec2::new(-18.0, 15.6),
    Vec2::new(-7.0, 12.6),
    Vec2::new(0.5, 11.9),
    Vec2::new(3.5, 11.0),
    Vec2::new(
        super::caravan::COURTYARD_AUDITOR_POST.x,
        super::caravan::COURTYARD_AUDITOR_POST.z,
    ),
];
const AUDITOR_ROUTE_LEN: usize = AUDITOR_ROAD_START + AUDITOR_ROAD_TO_COURTYARD.len();

const fn auditor_route(prefix: [Vec2; AUDITOR_ROAD_START]) -> [Vec2; AUDITOR_ROUTE_LEN] {
    let mut route = [Vec2::ZERO; AUDITOR_ROUTE_LEN];
    let mut i = 0;
    while i < AUDITOR_ROAD_START {
        route[i] = prefix[i];
        i += 1;
    }
    let mut j = 0;
    while j < AUDITOR_ROAD_TO_COURTYARD.len() {
        route[AUDITOR_ROAD_START + j] = AUDITOR_ROAD_TO_COURTYARD[j];
        j += 1;
    }
    route
}

const AUDITOR_OVERLOOK_ROUTE: [Vec2; AUDITOR_ROUTE_LEN] = auditor_route([
    Vec2::new(-117.0, 76.0),
    Vec2::new(-116.0, 88.0),
    Vec2::new(-115.0, 100.0),
    Vec2::new(-111.5, 102.0),
    Vec2::new(-109.0, 99.0),
]);

const AUDITOR_VALLEY_ROUTE: [Vec2; AUDITOR_ROUTE_LEN] = auditor_route([
    Vec2::new(-103.0, 58.0),
    Vec2::new(-102.5, 61.5),
    Vec2::new(-103.0, 64.5),
    Vec2::new(-107.8, 67.0),
    Vec2::new(-108.0, 71.0),
]);

const AUDITOR_OVERLOOK: Residence = Residence {
    route: &AUDITOR_OVERLOOK_ROUTE,
    delay_seconds: 0.0,
    facing: super::caravan::COURTYARD_AUDITOR_FACING,
    entrance: None,
};

const AUDITOR_VALLEY: Residence = Residence {
    route: &AUDITOR_VALLEY_ROUTE,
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
        _ => unreachable!("only caravan villagers have homeward routes"),
    }
}

const FLAT_GROUND_MAX_Y: f32 = 1.0;
const VALLEY_GAP_EXIT_Z: f32 = 75.0;

/// Choose the auditor's walk-in route back to Nivalis from the overlook,
/// valley floor, or roadside meeting point.
pub(super) fn auditor_homebound(position: Vec3) -> Homebound {
    const ROADSIDE_WEST_X: f32 = -106.0;
    const ROADSIDE_NORTH_Z: f32 = 92.0;

    let (residence, next) = if position.y < FLAT_GROUND_MAX_Y
        && !super::overlook::in_valley(position)
        && position.x > ROADSIDE_WEST_X
        && position.z < ROADSIDE_NORTH_Z
    {
        let road_next = if position.x < -103.0 {
            6
        } else if position.x < -89.0 {
            7
        } else if position.x < -75.0 {
            8
        } else if position.x < -61.0 {
            9
        } else if position.x < -53.0 {
            10
        } else if position.x < -42.0 {
            11
        } else if position.x < -34.5 {
            12
        } else if position.x < -30.5 {
            13
        } else if position.z > 28.0 {
            14
        } else if position.z > 22.6 {
            15
        } else if position.z > 15.8 && position.x < -29.0 {
            16
        } else if position.x < -18.0 {
            17
        } else if position.x < -7.0 {
            18
        } else if position.x < 0.5 {
            19
        } else if position.z > 11.0 {
            20
        } else {
            21
        };
        (&AUDITOR_OVERLOOK, road_next)
    } else if position.y < FLAT_GROUND_MAX_Y
        && (super::overlook::in_valley(position) || position.z < VALLEY_GAP_EXIT_Z)
    {
        let valley_next = if position.z >= 71.0 {
            5
        } else if position.z >= 67.0 {
            4
        } else if position.z >= 64.5 {
            3
        } else if position.z >= 61.5 {
            2
        } else if position.z >= 58.0 && position.x > ROADSIDE_WEST_X {
            1
        } else {
            0
        };
        (&AUDITOR_VALLEY, valley_next)
    } else {
        let overlook_next = if position.y < FLAT_GROUND_MAX_Y && position.x >= -109.0 {
            5
        } else if position.y < FLAT_GROUND_MAX_Y && position.x >= -111.5 {
            4
        } else if position.y < FLAT_GROUND_MAX_Y && position.x >= -114.5 && position.z > 95.0 {
            3
        } else if position.z > 88.0 {
            2
        } else if position.z > 76.0 {
            1
        } else {
            0
        };
        (&AUDITOR_OVERLOOK, overlook_next)
    };
    Homebound {
        residence,
        next,
        delay_seconds: residence.delay_seconds,
    }
}

#[derive(Component)]
pub(crate) struct Homebound {
    residence: &'static Residence,
    next: usize,
    delay_seconds: f32,
}

impl Homebound {
    pub(super) fn new(residence: &'static Residence) -> Self {
        Self {
            residence,
            next: 0,
            delay_seconds: residence.delay_seconds,
        }
    }

    pub(crate) fn snapshot(&self) -> SavedHomebound {
        SavedHomebound {
            next: self.next,
            delay_seconds: self.delay_seconds,
        }
    }

    /// Rebuild a resident's remaining homeward walk from captured progress.
    pub(crate) fn for_npc(id: NpcId, saved: &SavedHomebound) -> Self {
        Self::for_npc_at(id, Vec3::ZERO, saved)
    }

    /// Rebuild an NPC's remaining homeward walk from captured progress and pose.
    pub(crate) fn for_npc_at(id: NpcId, position: Vec3, saved: &SavedHomebound) -> Self {
        let residence = if id == NpcId::Auditor {
            if saved.next < AUDITOR_ROAD_START
                && position.y < FLAT_GROUND_MAX_Y
                && position.z < VALLEY_GAP_EXIT_Z
            {
                &AUDITOR_VALLEY
            } else {
                &AUDITOR_OVERLOOK
            }
        } else {
            residence(id)
        };
        Self {
            residence,
            next: saved.next,
            delay_seconds: saved.delay_seconds,
        }
    }
}

/// A resident's captured waypoint index and remaining delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SavedHomebound {
    pub(crate) next: usize,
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
    for (entity, id, pose, mut walk, mut movement, mut flee) in &mut residents {
        movement.destination = None;
        if !flee.can_talk() {
            continue;
        }
        if walk.delay_seconds > 0.0 {
            walk.delay_seconds -= time.delta_secs();
            continue;
        }

        let route = walk.residence.route;
        while let Some(next) = route.get(walk.next) {
            if pose.translation.xz().distance(*next) > WAYPOINT_RADIUS_M {
                movement.destination = Some(Vec3::new(next.x, 0.0, next.y));
                break;
            }
            walk.next += 1;
        }
        if walk.next == route.len() {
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
    Speaker::new(id.key(), Area::Surface, SPEAKER_HEIGHT_M)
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
