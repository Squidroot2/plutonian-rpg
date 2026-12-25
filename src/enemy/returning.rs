//! Walking ground enemies and guards home along the navigation mesh.
//!
//! Planners only say where home is, in [`GroundMovement::homeward`].
//! One system turns that into the next corner to walk to
//! and drops the path on any tick without it,
//! so reacquiring, attacking, arriving and dying all clear it.

use super::GroundMovement;
use crate::{
    combat::Dead,
    navigation::{AgentSize, Navigation, PathFollower},
    world::Area,
};
use bevy::prelude::*;

/// The way home of one ground actor.
/// An actor without one heads straight home.
#[derive(Component)]
pub(crate) struct ReturnPath {
    area: Area,
    pub(crate) follower: PathFollower,
}

impl ReturnPath {
    pub(crate) fn new(size: AgentSize, area: Area) -> Self {
        Self {
            area,
            follower: PathFollower::new(size),
        }
    }
}

pub(crate) fn follow_return_paths(
    time: Res<Time<Fixed>>,
    navigation: Navigation,
    mut actors: Query<(
        &Transform,
        &mut GroundMovement,
        Option<&mut ReturnPath>,
        Has<Dead>,
    )>,
) {
    let delta = time.delta_secs();
    for (transform, mut motion, path, dead) in &mut actors {
        let home = motion.homeward.take().filter(|_| !dead);
        let Some(mut path) = path else {
            if let Some(home) = home {
                motion.destination = Some(home);
            }
            continue;
        };
        let Some(home) = home else {
            path.follower.clear();
            continue;
        };
        let area = path.area;
        motion.destination = Some(path.follower.next_point(
            &navigation,
            area,
            transform.translation,
            home,
            motion.ground_offset,
            delta,
        ));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        GameState,
        charger_roach::{self, ChargerPhase, ChargerPursuit},
        combat::{Health, Hit},
        content::{EnemyArchetype, test_enemies},
        enemy::{EncounterClass, MeleePhase, MeleePursuit, tests::test_app_builder},
        headless_harness::step_until,
        loading::EnemyVisuals,
        navigation::NavigationPlugin,
        player::{PLAYER_GROUND_OFFSET, Player},
        roach,
        spitter_roach::{self, SpitterPhase, SpitterPursuit},
        test_app::finish_app,
        world::{AreaInstance, AreaMember, AreaTerrain, WorldLayout},
    };
    use avian3d::prelude::*;

    /// How far from the wall each side of it the actor and its home stand.
    pub(crate) const FROM_WALL_M: f32 = 3.0;
    pub(crate) const RETURN_BUDGET: usize = 2_000;

    /// A navigable floor at the height of `center`,
    /// with a wall across it along x that has to be walked round.
    /// `add` installs the planners under test.
    pub(crate) fn walled_app(center: Vec3, add: impl FnOnce(&mut App)) -> App {
        let mut app = test_app_builder();
        // Keeps these meshes out of the cache that tests share.
        app.insert_resource(WorldLayout::SmokeArena)
            .add_plugins(NavigationPlugin);
        add(&mut app);
        let instance = app.world_mut().spawn_empty().id();
        for (at, size) in [
            (center - Vec3::Y * 0.5, Vec3::new(24.0, 1.0, 24.0)),
            (center + Vec3::Y * 1.5, Vec3::new(10.0, 3.0, 0.3)),
        ] {
            app.world_mut().spawn((
                RigidBody::Static,
                Collider::cuboid(size.x, size.y, size.z),
                Transform::from_translation(at),
                AreaTerrain,
                AreaMember(instance),
            ));
        }
        finish_app(&mut app, 3);
        app.world_mut()
            .entity_mut(instance)
            .insert(AreaInstance::awaiting_navigation(Area::Surface));
        step_until(&mut app, 100_000, |world| {
            world
                .get::<AreaInstance>(instance)
                .is_some_and(AreaInstance::ready)
        });
        app
    }

    pub(crate) fn following(world: &World, actor: Entity) -> bool {
        world
            .get::<ReturnPath>(actor)
            .expect("the actor has a way home")
            .follower
            .is_following()
    }

    pub(crate) fn place(app: &mut App, actor: Entity, at: Vec3) {
        app.world_mut()
            .get_mut::<Transform>(actor)
            .expect("the actor has a pose")
            .translation = at;
    }

    pub(crate) fn flat_distance(app: &App, actor: Entity, to: Vec3) -> f32 {
        app.world()
            .get::<Transform>(actor)
            .expect("the actor has a pose")
            .translation
            .xz()
            .distance(to.xz())
    }

    struct Species {
        name: &'static str,
        spawn: fn(&mut Commands, Transform) -> Entity,
        ground_offset: f32,
        waiting: fn(&World, Entity) -> bool,
        engaged: fn(&World, Entity) -> bool,
    }

    fn spawn_roach(commands: &mut Commands, home: Transform) -> Entity {
        roach::spawn(
            commands,
            &EnemyVisuals::test_stub(&roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::Roach.id())
                .expect("shipped roach"),
            home,
            Area::Surface,
            EncounterClass::Disposable,
        )
    }

    fn spawn_charger(commands: &mut Commands, home: Transform) -> Entity {
        charger_roach::spawn(
            commands,
            &EnemyVisuals::test_stub(&charger_roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::ChargerRoach.id())
                .expect("shipped Charger"),
            home,
            Area::Surface,
            EncounterClass::Disposable,
        )
    }

    fn spawn_spitter(commands: &mut Commands, home: Transform) -> Entity {
        spitter_roach::spawn(
            commands,
            &EnemyVisuals::test_stub(&spitter_roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::SpitterRoach.id())
                .expect("shipped Spitter"),
            home,
            Area::Surface,
            EncounterClass::Disposable,
        )
    }

    fn phase<T: Component>(world: &World, actor: Entity) -> &T {
        world.get::<T>(actor).expect("the actor has its planner")
    }

    const SPECIES: [Species; 3] = [
        Species {
            name: "melee",
            spawn: spawn_roach,
            ground_offset: roach::GROUND_OFFSET,
            waiting: |world, actor| {
                phase::<MeleePursuit>(world, actor).phase == MeleePhase::Waiting
            },
            engaged: |world, actor| {
                !matches!(
                    phase::<MeleePursuit>(world, actor).phase,
                    MeleePhase::Waiting | MeleePhase::Returning
                )
            },
        },
        Species {
            name: "charger",
            spawn: spawn_charger,
            ground_offset: charger_roach::GROUND_OFFSET,
            waiting: |world, actor| {
                phase::<ChargerPursuit>(world, actor).phase == ChargerPhase::Waiting
            },
            engaged: |world, actor| {
                !matches!(
                    phase::<ChargerPursuit>(world, actor).phase,
                    ChargerPhase::Waiting | ChargerPhase::Returning
                )
            },
        },
        Species {
            name: "spitter",
            spawn: spawn_spitter,
            ground_offset: spitter_roach::GROUND_OFFSET,
            waiting: |world, actor| {
                phase::<SpitterPursuit>(world, actor).phase == SpitterPhase::Waiting
            },
            engaged: |world, actor| {
                !matches!(
                    phase::<SpitterPursuit>(world, actor).phase,
                    SpitterPhase::Waiting | SpitterPhase::Returning
                )
            },
        },
    ];

    #[test]
    fn enemies_walk_round_a_wall_to_get_home_and_can_reacquire() {
        for species in SPECIES {
            let name = species.name;
            let mut app = walled_app(Vec3::ZERO, |_| {});
            let home = Vec3::new(0.0, species.ground_offset, -FROM_WALL_M);
            let away = home.with_z(FROM_WALL_M);
            let player = app
                .world_mut()
                .spawn((
                    Player::default(),
                    Health::new(500.0),
                    Transform::from_xyz(0.0, PLAYER_GROUND_OFFSET, 40.0),
                ))
                .id();
            let actor = (species.spawn)(
                &mut app.world_mut().commands(),
                Transform::from_translation(home),
            );
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            app.update();
            place(&mut app, actor, away);
            app.update();
            app.update();
            assert!(following(app.world(), actor), "{name}: takes a path");
            step_until(&mut app, RETURN_BUDGET, |world| {
                (species.waiting)(world, actor)
            });
            assert!(flat_distance(&app, actor, home) < 0.3, "{name}: is home");
            assert!(!following(app.world(), actor), "{name}: drops the path");

            place(
                &mut app,
                player,
                home.with_y(PLAYER_GROUND_OFFSET) + Vec3::X * 3.0,
            );
            step_until(&mut app, 100, |world| (species.engaged)(world, actor));

            // Dying on the way home drops the path too.
            place(&mut app, player, Vec3::new(0.0, PLAYER_GROUND_OFFSET, 40.0));
            step_until(&mut app, RETURN_BUDGET, |world| {
                (species.waiting)(world, actor)
            });
            place(&mut app, actor, away);
            app.update();
            app.update();
            assert!(following(app.world(), actor), "{name}: takes a path again");
            app.world_mut().write_message(Hit {
                source: player,
                target: actor,
                damage: u16::MAX,
                contact: None,
            });
            step_until(&mut app, 100, |world| !following(world, actor));
        }
    }
}
