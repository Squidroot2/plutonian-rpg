use super::{AreaId, SessionEntity, WorldLayout};
use crate::loading::PendingScene;
use crate::navigation::NavigationReadiness;
use crate::save::LiveRestoreMode;
use avian3d::prelude::*;
use bevy::{
    ecs::{entity::EntityHashSet, schedule::ScheduleLabel},
    prelude::*,
};
use std::time::Duration;

/// Identifies a single build, including entities detached from its scene trees.
///
/// This is a Bevy relationship to the build's `AreaInstance`, kept separate
/// from `ChildOf` so transform parenting can change without losing ownership.
/// Bevy maintains the reverse [`AreaMembers`] collection on the instance,
/// and despawning the instance despawns every member through it.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
#[relationship(relationship_target = AreaMembers)]
pub struct AreaMember(pub Entity);

/// The entities owned by one `AreaInstance` build.
///
/// Populated automatically from each member's [`AreaMember`] relationship;
/// never edited directly. A hash set keeps removal of individual members
/// (collected pickups, spent effects) constant-time in a large Area,
/// instead of scanning the collection on every departure.
#[derive(Component, Default, Debug)]
#[relationship_target(relationship = AreaMember, linked_spawn)]
pub struct AreaMembers(EntityHashSet);

/// How far beyond its terrain colliders a position may stray before it
/// counts as having fallen out of the Area, in metres.
pub(crate) const FALL_MARGIN_M: f32 = 7.0;

/// Whether `position` has fallen outside the terrain bounds `(min, max)`
/// expanded by [`FALL_MARGIN_M`] horizontally and below. There is no
/// upper limit: jumping or standing on a roof stays inside.
pub fn fallen_outside(bounds: (Vec3, Vec3), position: Vec3) -> bool {
    position.x < bounds.0.x - FALL_MARGIN_M
        || position.x > bounds.1.x + FALL_MARGIN_M
        || position.z < bounds.0.z - FALL_MARGIN_M
        || position.z > bounds.1.z + FALL_MARGIN_M
        || position.y < bounds.0.y - FALL_MARGIN_M
}

#[derive(Component)]
pub struct AreaInstance {
    pub area: AreaId,
    startup: bool,
    restore_live: Option<LiveRestoreMode>,
    restored_at: Option<Duration>,
    pub(crate) scenes_ready: bool,
    pub(crate) colliders_ready: bool,
    pub(crate) grounded: bool,
    pub(crate) navigation: NavigationReadiness,
    /// Bounds of this build's terrain colliders, once registered.
    pub(crate) bounds: Option<(Vec3, Vec3)>,
}

impl AreaInstance {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn for_test(area: AreaId) -> Self {
        Self {
            area,
            startup: true,
            restore_live: None,
            restored_at: None,
            scenes_ready: true,
            colliders_ready: true,
            grounded: true,
            navigation: NavigationReadiness::Ready,
            bounds: None,
        }
    }

    pub fn ready(&self) -> bool {
        self.built() && self.navigation == NavigationReadiness::Ready
    }

    /// Whether the scenes, colliders and placement are done,
    /// which leaves nothing for [`prepare_instances`] to look at.
    fn built(&self) -> bool {
        self.scenes_ready && self.colliders_ready && self.grounded
    }

    /// A build that waits only on its meshes, for tests that stage bare geometry.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn awaiting_navigation(area: AreaId) -> Self {
        Self {
            area,
            startup: false,
            restore_live: None,
            restored_at: None,
            scenes_ready: true,
            colliders_ready: true,
            grounded: true,
            navigation: NavigationReadiness::default(),
            bounds: None,
        }
    }

    /// Bounds of this build's terrain colliders, once registered.
    pub fn terrain_bounds(&self) -> Option<(Vec3, Vec3)> {
        self.bounds
    }

    /// Why this build can never become ready.
    pub fn navigation_error(&self) -> Option<&str> {
        match &self.navigation {
            NavigationReadiness::Failed(error) => Some(error),
            NavigationReadiness::Pending | NavigationReadiness::Ready => None,
        }
    }
}

/// Triggered while an Area instance is built:
/// entities spawned by its observers become members of that instance.
#[derive(Event)]
pub struct SpawnAreaContent {
    pub area: AreaId,
    pub seed_pickups: bool,
}

#[derive(Component)]
pub(crate) struct PendingTerrain;

#[derive(Component)]
pub struct AreaTerrain;

#[derive(Resource)]
struct BuildingArea(AreaMember);

#[derive(ScheduleLabel, Debug, Hash, PartialEq, Eq, Clone)]
pub(crate) struct GroundArea;

#[derive(Resource)]
pub(crate) struct GroundingArea {
    pub(crate) member: AreaMember,
    pub(crate) player: bool,
    pub(crate) rebuild_basin: bool,
}

impl GroundingArea {
    pub(crate) fn owns(&self, member: &AreaMember) -> bool {
        self.member == *member
    }

    pub(crate) fn exclude_other_colliders<'a>(
        &self,
        colliders: impl IntoIterator<Item = (Entity, Option<&'a AreaMember>)>,
    ) -> impl Iterator<Item = Entity> {
        colliders.into_iter().filter_map(|(entity, owner)| {
            owner
                .is_none_or(|owner| !self.owns(owner))
                .then_some(entity)
        })
    }
}

pub(super) struct AreaInstancesPlugin;

impl Plugin for AreaInstancesPlugin {
    fn build(&self, app: &mut App) {
        app.init_schedule(GroundArea)
            .add_observer(own_build_root)
            .add_observer(inherit_area)
            .add_systems(Update, prepare_instances);
    }
}

pub(super) fn build_startup_area(world: &mut World, area: AreaId) {
    build(world, area, None);
}

/// Begin construction once the Area and its shared dependencies are ready.
pub fn build_area(world: &mut World, area: AreaId, mode: LiveRestoreMode) -> Option<Entity> {
    build(world, area, Some(mode))
}

fn build(world: &mut World, area: AreaId, mode: Option<LiveRestoreMode>) -> Option<Entity> {
    if *world.resource::<WorldLayout>() == WorldLayout::SmokeArena && area != AreaId::default() {
        return None;
    }
    if let Some(instance) = find_instance(world, area) {
        return Some(instance);
    }
    let restore_live = mode.filter(|_| {
        world
            .resource::<crate::save::LiveAreaRecords>()
            .is_absent(area)
    });
    // A startup build makes its Area the resident one; absent records for
    // the other Areas were seeded from the checkpoint at session reset.
    if mode.is_none() {
        world
            .resource_mut::<crate::save::LiveAreaRecords>()
            .set_absent(area, false);
    }
    let instance = world
        .spawn((
            SessionEntity,
            AreaInstance {
                area,
                startup: mode.is_none(),
                restore_live,
                restored_at: None,
                scenes_ready: false,
                colliders_ready: false,
                grounded: false,
                navigation: NavigationReadiness::default(),
                bounds: None,
            },
        ))
        .id();
    world.insert_resource(BuildingArea(AreaMember(instance)));
    world.trigger(SpawnAreaContent {
        area,
        seed_pickups: restore_live.is_none(),
    });
    crate::loading::spawn_area_terrain_world(world, area);
    world.flush();
    world.remove_resource::<BuildingArea>();
    Some(instance)
}

pub(super) fn find_instance(world: &mut World, area: AreaId) -> Option<Entity> {
    world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| (instance.area == area).then_some(entity))
}

/// Tear down a build, including owned entities no longer attached to its trees.
///
/// Despawning the instance cascades through [`AreaMembers`] (`linked_spawn`),
/// so members also reached through `ChildOf` trees are despawned once by
/// whichever path runs first and silently skipped by the other. The flushes
/// apply membership queued by in-flight spawns before teardown and make the
/// cascade observable before the caller starts the next build.
pub fn remove_area(world: &mut World, instance: Entity) {
    world.flush();
    let _ = world.try_despawn(instance);
    world.flush();
}

/// Attach gameplay entities created after the initial build to their Area.
pub fn own_in_area(commands: &mut Commands, entity: Entity, area: AreaId) {
    commands.queue(move |world: &mut World| {
        if let Some(instance) = find_instance(world, area) {
            mark_tree(world, entity, AreaMember(instance));
        }
    });
}

fn own_build_root(
    event: On<Add<SessionEntity>>,
    building: Option<Res<BuildingArea>>,
    mut commands: Commands,
) {
    if let Some(building) = building {
        let owner = building.0;
        let entity = event.entity;
        commands.queue(move |world: &mut World| mark_tree(world, entity, owner));
    }
}

fn inherit_area(
    event: On<Insert<ChildOf>>,
    parents: Query<&ChildOf>,
    owners: Query<&AreaMember>,
    mut commands: Commands,
) {
    if let Ok(parent) = parents.get(event.entity)
        && let Ok(&owner) = owners.get(parent.parent())
    {
        let entity = event.entity;
        commands.queue(move |world: &mut World| mark_tree(world, entity, owner));
    }
}

fn mark_tree(world: &mut World, entity: Entity, owner: AreaMember) {
    // A mark queued before its instance was torn down has nothing to own;
    // inserting a relationship to a missing target only warns and is dropped.
    if world.get_entity(owner.0).is_err() {
        return;
    }
    let Ok(mut root) = world.get_entity_mut(entity) else {
        return;
    };
    if root.contains::<AreaMember>() {
        return;
    }
    root.insert(owner);
    let children: Vec<_> = root
        .get::<Children>()
        .into_iter()
        .flat_map(|children| children.iter())
        .collect();
    for child in children {
        mark_tree(world, child, owner);
    }
}

fn prepare_instances(
    fixed: Res<Time<Fixed>>,
    mut instances: Query<(Entity, &mut AreaInstance)>,
    members: Query<
        (
            Entity,
            &AreaMember,
            Has<PendingScene>,
            Has<PendingTerrain>,
            Has<Collider>,
            Option<&ColliderAabb>,
        ),
        Or<(With<PendingScene>, With<PendingTerrain>, With<Collider>)>,
    >,
    spatial: SpatialQuery,
    mut commands: Commands,
) {
    for (entity, mut instance) in &mut instances {
        if instance.built() || instance.restored_at == Some(fixed.elapsed()) {
            continue;
        }
        let mut scenes_ready = true;
        let mut colliders_ready = true;
        let mut colliders = 0;
        let mut bounds: Option<(Vec3, Vec3)> = None;
        for (collider_entity, owner, pending_scene, pending_terrain, collider, aabb) in &members {
            if owner.0 != entity {
                continue;
            }
            scenes_ready &= !pending_scene;
            colliders_ready &= !pending_terrain;
            if collider {
                colliders += 1;
                colliders_ready &= aabb.is_some_and(|&aabb| {
                    let mut registered = false;
                    spatial.aabb_intersections_with_aabb_callback(aabb, |candidate| {
                        registered |= candidate == collider_entity;
                        !registered
                    });
                    registered
                });
                // Terrain hierarchy children carry the colliders (the
                // AreaTerrain root does not), so bounds span every
                // member collider; fixtures and actors spawn inside the
                // terrain extent.
                if let Some(aabb) = aabb {
                    let (min, max) = (
                        aabb.center() - aabb.half_size(),
                        aabb.center() + aabb.half_size(),
                    );
                    bounds = Some(match bounds {
                        None => (min, max),
                        Some((lo, hi)) => (lo.min(min), hi.max(max)),
                    });
                }
            }
        }
        instance.scenes_ready = scenes_ready;
        instance.colliders_ready = colliders_ready && colliders > 0;
        if instance.colliders_ready {
            instance.bounds = bounds;
        }
        if instance.scenes_ready && instance.colliders_ready && !instance.grounded {
            commands.queue(move |world: &mut World| finish_build(world, entity));
        }
    }
}

fn finish_build(world: &mut World, entity: Entity) {
    let Some(instance) = world.get::<AreaInstance>(entity) else {
        return;
    };
    let (area, startup, restore) = (instance.area, instance.startup, instance.restore_live);
    world.insert_resource(GroundingArea {
        member: AreaMember(entity),
        player: startup,
        rebuild_basin: restore.is_some() && area == AreaId::NivalisBasin,
    });
    world.run_schedule(GroundArea);
    world.remove_resource::<GroundingArea>();
    if let Some(mode) = restore {
        crate::save::restore_area_records(world, area, mode);
        world.flush();
    }
    let fixed_elapsed = world.resource::<Time<Fixed>>().elapsed();
    let mut instance = world
        .get_mut::<AreaInstance>(entity)
        .expect("grounding keeps the area instance alive");
    instance.grounded = true;
    // Reconstruction can enqueue additional pickup scenes and caravan colliders.
    if restore.is_some() {
        // Even existing colliders must register their restored transforms.
        instance.restored_at = Some(fixed_elapsed);
        instance.scenes_ready = false;
        instance.colliders_ready = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{area_point_lights::spawn_area_point_lights, world::spawn_area_readables};

    #[test]
    fn area_point_lights_are_removed_and_rebuilt_once_with_their_area() {
        let mut app = App::new();
        app.insert_resource(crate::content::test_areas())
            .insert_resource(WorldLayout::Campaign)
            .add_observer(own_build_root)
            .add_observer(spawn_area_point_lights);

        let area = AreaId::OldRelay;
        let expected = app
            .world()
            .resource::<crate::content::Areas>()
            .expect(area)
            .point_lights
            .len();
        let first_instance = app
            .world_mut()
            .spawn((AreaInstance::for_test(area), AreaMembers::default()))
            .id();
        app.world_mut()
            .insert_resource(BuildingArea(AreaMember(first_instance)));
        app.world_mut().trigger(SpawnAreaContent {
            area,
            seed_pickups: true,
        });
        app.world_mut().flush();
        app.world_mut().remove_resource::<BuildingArea>();
        assert_eq!(owned_light_count(app.world_mut(), first_instance), expected);

        remove_area(app.world_mut(), first_instance);
        assert_eq!(point_light_count(app.world_mut()), 0);

        let restored_instance = app
            .world_mut()
            .spawn((AreaInstance::for_test(area), AreaMembers::default()))
            .id();
        app.world_mut()
            .insert_resource(BuildingArea(AreaMember(restored_instance)));
        app.world_mut().trigger(SpawnAreaContent {
            area,
            seed_pickups: true,
        });
        app.world_mut().flush();
        app.world_mut().remove_resource::<BuildingArea>();
        assert_eq!(
            owned_light_count(app.world_mut(), restored_instance),
            expected
        );
        assert_eq!(point_light_count(app.world_mut()), expected);
    }

    #[test]
    fn area_readables_follow_their_translated_area_through_rebuilds() {
        use crate::interaction::ReadableNotice;

        let area = AreaId::OldRelay;
        let id = crate::content::ContentId::new("test_site");
        let mut areas = crate::content::test_areas();
        let definition = areas
            .areas
            .iter_mut()
            .find(|definition| definition.id == area)
            .expect("Old Relay definition");
        definition.origin = [10.0, 20.0, 30.0];
        definition.readable_notices = vec![crate::content::ReadableNoticeDefinition {
            id,
            name: "Test site".to_owned(),
            prompt: "Read the test site".to_owned(),
            anchor_local: [1.0, 2.0, 3.0],
            notice: crate::dialogue::NoticeId::OldRelaySurveyLog,
        }];
        let mut app = App::new();
        app.insert_resource(areas)
            .insert_resource(WorldLayout::Campaign)
            .add_observer(own_build_root)
            .add_observer(spawn_area_readables);

        let build = |world: &mut World, seed_pickups| {
            let instance = world
                .spawn((AreaInstance::for_test(area), AreaMembers::default()))
                .id();
            world.insert_resource(BuildingArea(AreaMember(instance)));
            world.trigger(SpawnAreaContent { area, seed_pickups });
            world.flush();
            world.remove_resource::<BuildingArea>();
            instance
        };
        let sites = |world: &mut World| {
            world
                .query::<(&ReadableNotice, &AreaMember, &Transform)>()
                .iter(world)
                .map(|(site, owner, pose)| (site.id, owner.0, pose.translation))
                .collect::<Vec<_>>()
        };
        let point = Vec3::new(11.0, 22.0, 33.0);

        let first = build(app.world_mut(), true);
        assert_eq!(sites(app.world_mut()), [(id, first, point)]);

        remove_area(app.world_mut(), first);
        assert_eq!(sites(app.world_mut()), []);

        let restored = build(app.world_mut(), false);
        assert_eq!(sites(app.world_mut()), [(id, restored, point)]);

        remove_area(app.world_mut(), restored);
        app.insert_resource(WorldLayout::SmokeArena);
        build(app.world_mut(), true);
        assert_eq!(sites(app.world_mut()), []);
    }

    fn owned_light_count(world: &mut World, instance: Entity) -> usize {
        let mut lights = world.query::<(&AreaMember, &PointLight)>();
        lights
            .iter(world)
            .filter(|(owner, _)| owner.0 == instance)
            .count()
    }

    fn point_light_count(world: &mut World) -> usize {
        let mut lights = world.query::<&PointLight>();
        lights.iter(world).count()
    }
}
