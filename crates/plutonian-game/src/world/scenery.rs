use super::{Area, AreaInstance, AreaMember, CellManifest, Coverage, PlacementKey, cell_of};
use crate::{
    GameState,
    content::SurfaceScene,
    loading::{PendingScene, model_error},
    player::Player,
};
use bevy::{
    ecs::schedule::common_conditions::any_with_component,
    gltf::Gltf,
    prelude::*,
    world_serialization::{WorldAssetRoot, WorldInstanceReady},
};
use std::time::Duration;

const CELL_WIDTH_M: f32 = 128.0;
const PRELOAD_MARGIN_M: f32 = 64.0;
const RETAIN_MARGIN_M: f32 = 96.0;
const PREPARE_TIMEOUT: Duration = Duration::from_secs(20);
const RETRY_DELAY: Duration = Duration::from_secs(2);

/// Whole-Area residency is the reference policy for the outdoor scenery pilot.
#[derive(Resource, Clone, Copy, Default, PartialEq, Eq)]
pub enum SceneryResidency {
    #[default]
    WholeArea,
    Stream,
}

pub(super) struct SceneryPlugin;

impl Plugin for SceneryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SceneryResidency>()
            .add_systems(Update, update_scenery.run_if(any_with_component::<Scenery>))
            .add_systems(OnEnter(GameState::Transferring), cancel_preparation);
    }
}

/// Only these authored visual details are eligible. Support, interactions,
/// lighting, actors and the Area-wide navigation mesh stay on the normal path.
pub(super) fn attach(world: &mut World, instance: Entity, manifest: &CellManifest) {
    let whole_area = *world.resource::<SceneryResidency>() == SceneryResidency::WholeArea;
    let coverage = manifest.coverage(CELL_WIDTH_M).unwrap_or_else(|error| {
        warn!("Keeping scenery Area-wide because Cell coverage failed: {error}");
        default()
    });
    for scene in [SurfaceScene::SouthBasinGills, SurfaceScene::SouthBasinRoots] {
        let mut owner = world.spawn((
            AreaMember(instance),
            Scenery {
                model: scene.models()[0],
                coverage: coverage
                    .get(&PlacementKey::Scene(scene))
                    .copied()
                    .unwrap_or(Coverage::AreaWide),
                state: Preparation::Absent,
            },
            Transform::IDENTITY,
            Visibility::Inherited,
        ));
        if whole_area {
            owner.insert(PendingScene);
        }
    }
}

#[derive(Component)]
struct Scenery {
    model: &'static str,
    coverage: Coverage,
    state: Preparation,
}

enum Preparation {
    Absent,
    Loading {
        model: Handle<Gltf>,
        deadline: Duration,
    },
    Instantiating {
        root: Entity,
        deadline: Duration,
    },
    Resident(Entity),
    RetryAt(Duration),
}

#[derive(Component)]
struct PendingScenery;

#[derive(Clone, Copy)]
struct CellWindow {
    min: [i64; 2],
    max: [i64; 2],
}

impl CellWindow {
    fn around(position: Vec3, margin_m: f32) -> Option<Self> {
        Some(Self {
            min: cell_of(position - Vec3::splat(margin_m), CELL_WIDTH_M).ok()?,
            max: cell_of(position + Vec3::splat(margin_m), CELL_WIDTH_M).ok()?,
        })
    }

    fn needs(self, coverage: Coverage) -> bool {
        coverage.intersects(self.min, self.max)
    }
}

fn update_scenery(
    time: Res<Time<Real>>,
    game: Res<State<GameState>>,
    policy: Res<SceneryResidency>,
    server: Res<AssetServer>,
    models: Res<Assets<Gltf>>,
    player: Query<(&Player, &Transform)>,
    areas: Query<&AreaInstance>,
    mut scenery: Query<(Entity, &AreaMember, &mut Scenery)>,
    roots: Query<Has<PendingScenery>>,
    mut commands: Commands,
) {
    let streaming = *policy == SceneryResidency::Stream;
    let windows = if streaming {
        let Ok((player, pose)) = player.single() else {
            return;
        };
        if player.area != Area::Surface || *game.get() != GameState::Playing {
            return;
        }
        let (Some(preload), Some(retain)) = (
            CellWindow::around(pose.translation, PRELOAD_MARGIN_M),
            CellWindow::around(pose.translation, RETAIN_MARGIN_M),
        ) else {
            return;
        };
        Some((preload, retain))
    } else {
        None
    };
    let now = time.elapsed();
    // The scene spawner instantiates each asset synchronously. Queue at most
    // one detail scene per frame even if several asset loads finish together.
    let mut can_instantiate = true;
    for (entity, owner, mut scenery) in &mut scenery {
        let Ok(area) = areas.get(owner.0) else {
            continue;
        };
        if streaming && !area.ready() {
            continue;
        }
        let requested = windows.is_none_or(|(preload, _)| preload.needs(scenery.coverage));
        let retained = windows.is_none_or(|(_, retain)| retain.needs(scenery.coverage));
        if let Some(state) = scenery.advance(
            entity,
            requested,
            retained,
            now,
            &server,
            &models,
            &roots,
            &mut can_instantiate,
            &mut commands,
        ) {
            if !streaming && matches!(state, Preparation::Resident(_) | Preparation::RetryAt(_)) {
                commands.entity(entity).try_remove::<PendingScene>();
            }
            scenery.state = state;
        }
    }
}

impl Scenery {
    fn advance(
        &self,
        owner: Entity,
        requested: bool,
        retained: bool,
        now: Duration,
        server: &AssetServer,
        models: &Assets<Gltf>,
        roots: &Query<Has<PendingScenery>>,
        can_instantiate: &mut bool,
        commands: &mut Commands,
    ) -> Option<Preparation> {
        match &self.state {
            Preparation::Absent if requested => Some(Preparation::Loading {
                model: server.load(self.model),
                deadline: now + PREPARE_TIMEOUT,
            }),
            Preparation::Absent => None,
            _ if !retained => {
                self.remove_root(commands);
                Some(Preparation::Absent)
            }
            Preparation::RetryAt(retry) if now >= *retry => Some(Preparation::Absent),
            Preparation::Loading { model, deadline } => {
                if let Some(error) = model_error(server, model) {
                    return Some(self.retry(now, &error));
                }
                if !server.is_loaded_with_dependencies(model.id()) {
                    return (*deadline <= now).then(|| self.retry(now, "asset load timed out"));
                }
                let Some(scene) = models.get(model).and_then(|model| model.scenes.first()) else {
                    return Some(self.retry(now, "missing visual scene"));
                };
                if !*can_instantiate {
                    return None;
                }
                *can_instantiate = false;
                let root = commands
                    .spawn((
                        Name::new(self.model),
                        ChildOf(owner),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                        WorldAssetRoot(scene.clone()),
                        PendingScenery,
                    ))
                    .observe(|ready: On<WorldInstanceReady>, mut commands: Commands| {
                        commands.entity(ready.entity).try_remove::<PendingScenery>();
                    })
                    .id();
                Some(Preparation::Instantiating {
                    root,
                    deadline: now + PREPARE_TIMEOUT,
                })
            }
            Preparation::Instantiating { root, deadline } => match roots.get(*root) {
                Ok(false) => {
                    commands.entity(*root).insert(Visibility::Inherited);
                    Some(Preparation::Resident(*root))
                }
                Ok(true) if now < *deadline => None,
                _ => {
                    self.remove_root(commands);
                    Some(self.retry(now, "visual scene did not finish instantiating"))
                }
            },
            Preparation::Resident(_) | Preparation::RetryAt(_) => None,
        }
    }

    fn remove_root(&self, commands: &mut Commands) {
        if let Preparation::Instantiating { root, .. } | Preparation::Resident(root) = self.state {
            commands.entity(root).try_despawn();
        }
    }

    fn retry(&self, now: Duration, error: &str) -> Preparation {
        warn!("Scenery {} will retry: {error}", self.model);
        Preparation::RetryAt(now + RETRY_DELAY)
    }
}

fn cancel_preparation(mut scenery: Query<&mut Scenery>, mut commands: Commands) {
    for mut scenery in &mut scenery {
        if matches!(
            scenery.state,
            Preparation::Absent | Preparation::Resident(_)
        ) {
            continue;
        }
        scenery.remove_root(&mut commands);
        scenery.state = Preparation::Absent;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_app::{app, step_until};
    use bevy::{state::app::StatesPlugin, world_serialization::WorldInstance};

    fn owners(world: &mut World) -> Vec<Entity> {
        world
            .query_filtered::<Entity, With<Scenery>>()
            .iter(world)
            .collect()
    }

    fn visible_count(world: &mut World) -> usize {
        world
            .query::<&Scenery>()
            .iter(world)
            .filter(|scenery| matches!(scenery.state, Preparation::Resident(_)))
            .count()
    }

    fn scenery_mut(world: &mut World, owner: Entity) -> Mut<'_, Scenery> {
        world.get_mut::<Scenery>(owner).expect("scenery owner")
    }

    #[test]
    fn scenery_retries_and_cancels_without_publishing_incomplete_scenes() {
        let mut app = app();
        app.add_plugins((StatesPlugin, SceneryPlugin))
            .insert_state(GameState::Playing)
            .insert_resource(SceneryResidency::Stream);
        let world = app.world_mut();
        let mut instance = AreaInstance::awaiting_navigation(Area::Surface);
        instance.navigation = crate::navigation::NavigationReadiness::Ready;
        let area = world.spawn(instance).id();
        let manifest = CellManifest::new(Area::Surface, crate::content::test_placements());
        attach(world, area, &manifest);
        let owners = owners(world);
        let near = Vec3::new(-CELL_WIDTH_M / 2.0, 0.0, CELL_WIDTH_M / 2.0);
        for &owner in &owners {
            let cell = cell_of(near, CELL_WIDTH_M).expect("fixture position");
            scenery_mut(world, owner).coverage = Coverage::Cells {
                min: cell,
                max: cell,
            };
        }
        let player = world
            .spawn((Player::default(), Transform::from_translation(near)))
            .id();
        let [failed, slow] = owners[..] else {
            panic!("the pilot has two independently prepared scenes");
        };
        let model = scenery_mut(world, failed).model;
        scenery_mut(world, failed).model = "missing scenery";
        // A scene whose instance callback has not arrived must remain hidden.
        let pending = world
            .spawn((ChildOf(slow), PendingScenery, Visibility::Hidden))
            .id();
        let child = world.spawn(ChildOf(pending)).id();
        scenery_mut(world, slow).state = Preparation::Instantiating {
            root: pending,
            deadline: PREPARE_TIMEOUT,
        };
        app.finish();
        app.cleanup();

        step_until(&mut app, 5_000, |world| {
            matches!(scenery_mut(world, failed).state, Preparation::RetryAt(_))
        });
        assert_eq!(visible_count(app.world_mut()), 0);
        assert_eq!(
            app.world().get::<Visibility>(pending),
            Some(&Visibility::Hidden)
        );
        assert!(
            app.world()
                .get::<AreaInstance>(area)
                .is_some_and(AreaInstance::ready)
        );

        let world = app.world_mut();
        scenery_mut(world, failed).model = model;
        step_until(&mut app, 5_000, |world| visible_count(world) == 1);
        assert_eq!(
            app.world().get::<Visibility>(pending),
            Some(&Visibility::Hidden)
        );
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Transferring);
        app.update();
        assert!(app.world().get_entity(pending).is_err());
        assert!(app.world().get_entity(child).is_err());
        assert_eq!(visible_count(app.world_mut()), 1);
        let world = app.world_mut();
        let Preparation::Resident(root) = scenery_mut(world, failed).state else {
            panic!("the recovered scene stays resident during the transfer fade");
        };
        let instance_id = **world
            .get::<WorldInstance>(root)
            .expect("resident scene instance");
        world.trigger(WorldInstanceReady {
            entity: pending,
            instance_id,
        });
        assert!(world.get_entity(pending).is_err());

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        step_until(&mut app, 5_000, |world| {
            visible_count(world) == owners.len()
        });

        // Reverse outside the preload window while the scene still has a
        // retained Cell, then leave the retention window entirely.
        let boundary = near.with_z(-f32::midpoint(PRELOAD_MARGIN_M, RETAIN_MARGIN_M));
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = boundary;
        app.update();
        assert_eq!(visible_count(app.world_mut()), owners.len());
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation
            .z = -CELL_WIDTH_M - RETAIN_MARGIN_M;
        app.update();
        assert_eq!(visible_count(app.world_mut()), 0);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = near;
        step_until(&mut app, 5_000, |world| {
            let visible = visible_count(world);
            assert!(visible <= 1, "scene instantiation must be staggered");
            visible != 0
        });

        super::super::remove_area(app.world_mut(), area);
        app.update();
        assert!(
            owners
                .iter()
                .all(|owner| app.world().get_entity(*owner).is_err())
        );
    }
}
