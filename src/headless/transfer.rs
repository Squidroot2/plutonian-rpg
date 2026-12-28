use super::*;
use crate::world::{AreaInstance, AreaMember, SessionEntity};

pub(super) fn dungeon_entity(world: &mut World, expected: DungeonTarget) -> Entity {
    world
        .query::<(Entity, &DungeonTarget)>()
        .iter(world)
        .find_map(|(entity, target)| (*target == expected).then_some(entity))
        .expect("target must exist in the resident AreaId")
}

pub(super) fn use_dungeon(app: &mut App, target: DungeonTarget) {
    let world = app.world_mut();
    let entity = dungeon_entity(world, target);
    world.trigger(UseDungeonTarget(entity));
}

pub(super) fn power_relay(world: &mut World) {
    let mut journal = world.resource_mut::<QuestJournal>();
    for action in [
        QuestAction::TalkedToNemi,
        QuestAction::RecoveredCore,
        QuestAction::ReturnedCore,
    ] {
        journal.record(action);
    }
}

pub(super) fn wait_for_transfer(app: &mut App, area: AreaId) {
    crate::headless_harness::wait_for_playable_area(app, area);
    assert_resident(app.world_mut(), area);
}

pub(super) fn assert_resident(world: &mut World, area: AreaId) {
    let (instance, active) = world
        .query::<(Entity, &AreaInstance)>()
        .single(world)
        .expect("play has exactly one built AreaId");
    assert_eq!(active.area, area);
    assert!(active.ready());
    assert!(
        world
            .query::<&AreaMember>()
            .iter(world)
            .all(|owner| owner.0 == instance)
    );
    assert!(
        world
            .query_filtered::<Entity, (
                With<SessionEntity>,
                Without<AreaInstance>,
                Without<AreaMember>,
                Without<Player>,
            )>()
            .iter(world)
            .next()
            .is_none(),
        "local scene roots, actors, lights and projectiles must have resident ownership",
    );
}
