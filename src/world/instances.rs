use super::{Area, SessionEntity, WorldLayout};
use crate::loading::PendingScene;
use avian3d::prelude::*;
use bevy::{ecs::schedule::ScheduleLabel, prelude::*};

/// Identifies a single build, including entities detached from its scene trees.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct AreaMember(pub(crate) Entity);

#[derive(Component)]
pub(crate) struct AreaInstance {
    pub(crate) area: Area,
    startup: bool,
    restore_live: bool,
    pub(crate) scenes_ready: bool,
    pub(crate) colliders_ready: bool,
    pub(crate) grounded: bool,
}

impl AreaInstance {
    pub(crate) fn ready(&self) -> bool {
        self.scenes_ready && self.colliders_ready && self.grounded
    }
}

#[derive(Event)]
pub(crate) struct SpawnAreaContent {
    pub(crate) area: Area,
    pub(crate) seed_pickups: bool,
}

#[derive(Component)]
pub(crate) struct PendingTerrain;

#[derive(Resource)]
struct BuildingArea(AreaMember);

#[derive(ScheduleLabel, Debug, Hash, PartialEq, Eq, Clone)]
pub(crate) struct GroundArea;

#[derive(Resource)]
pub(crate) struct GroundingArea {
    pub(crate) member: AreaMember,
    pub(crate) player: bool,
    pub(crate) rebuild_surface: bool,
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
            (owner.is_some_and(|owner| !self.owns(owner))).then_some(entity)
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

pub(super) fn build_startup_area(world: &mut World, area: Area) {
    build(world, area, true);
}

/// Begin construction after the shared model handles are warm.
#[allow(dead_code, reason = "The transfer caller lands in #537")]
pub(crate) fn build_area(world: &mut World, area: Area) -> Option<Entity> {
    build(world, area, false)
}

fn build(world: &mut World, area: Area, startup: bool) -> Option<Entity> {
    if *world.resource::<WorldLayout>() == WorldLayout::SmokeArena && area != Area::Surface {
        return None;
    }
    if let Some(instance) = find_instance(world, area) {
        return Some(instance);
    }
    let restore_live = !startup
        && world
            .resource::<crate::save::LiveAreaRecords>()
            .is_absent(area);
    let instance = world
        .spawn((
            SessionEntity,
            AreaInstance {
                area,
                startup,
                restore_live,
                scenes_ready: false,
                colliders_ready: false,
                grounded: false,
            },
        ))
        .id();
    world.insert_resource(BuildingArea(AreaMember(instance)));
    world.trigger(SpawnAreaContent {
        area,
        seed_pickups: !restore_live,
    });
    world.flush();
    world.remove_resource::<BuildingArea>();
    Some(instance)
}

fn find_instance(world: &mut World, area: Area) -> Option<Entity> {
    world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| (instance.area == area).then_some(entity))
}

/// Capture a playable instance before removing its entities. A partial build
/// has no new gameplay state to capture.
#[allow(dead_code, reason = "The transfer caller lands in #537")]
pub(crate) fn remove_area(world: &mut World, instance: Entity) {
    let Some(area) = world.get::<AreaInstance>(instance) else {
        return;
    };
    if area.ready() {
        crate::save::capture_area_records(world, area.area);
    }
    let members: Vec<_> = world
        .query::<(Entity, &AreaMember)>()
        .iter(world)
        .filter_map(|(entity, owner)| (owner.0 == instance).then_some(entity))
        .collect();
    for entity in members {
        let _ = world.try_despawn(entity);
    }
    let _ = world.try_despawn(instance);
}

/// Attach gameplay entities created after the initial build to their Area.
pub(crate) fn own_in_area(commands: &mut Commands, entity: Entity, area: Area) {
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
        if instance.ready() {
            continue;
        }
        let mut scenes_ready = true;
        let mut colliders_ready = true;
        let mut colliders = 0;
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
            }
        }
        instance.scenes_ready = scenes_ready;
        instance.colliders_ready = colliders_ready && colliders > 0;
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
        player: startup && area == Area::Surface,
        rebuild_surface: restore && area == Area::Surface,
    });
    world.run_schedule(GroundArea);
    world.remove_resource::<GroundingArea>();
    if restore {
        crate::save::restore_area_records(world, area, crate::save::LiveRestoreMode::Reentry);
        world.flush();
    }
    let mut instance = world
        .get_mut::<AreaInstance>(entity)
        .expect("grounding keeps the Area instance alive");
    instance.grounded = true;
    // Reconstruction can enqueue additional pickup scenes and caravan colliders.
    if restore {
        instance.scenes_ready = false;
        instance.colliders_ready = false;
    }
}
