use super::*;
use crate::{
    interaction::Nearby,
    world::{AreaInstance, AreaMember, SessionEntity},
};

pub(super) fn dungeon_entity(world: &mut World, expected: DungeonTarget) -> Entity {
    world
        .query::<(Entity, &DungeonTarget)>()
        .iter(world)
        .find_map(|(entity, target)| (*target == expected).then_some(entity))
        .expect("target must exist in the resident Area")
}

pub(super) fn use_dungeon(app: &mut App, target: DungeonTarget) {
    let world = app.world_mut();
    let entity = dungeon_entity(world, target);
    world.trigger(UseDungeonTarget(entity));
}

/// The mouth `portal` owned by `area`: portal keys are only unique within
/// their source Area.
pub(super) fn portal_entity(world: &mut World, area: AreaId, portal: &str) -> Entity {
    let mut mouths = world.query::<(Entity, &PortalMouth, &AreaMember)>();
    mouths
        .iter(world)
        .find_map(|(entity, mouth, owner)| {
            (mouth.key.as_str() == portal
                && world
                    .get::<AreaInstance>(owner.0)
                    .is_some_and(|instance| instance.area == area))
            .then_some(entity)
        })
        .unwrap_or_else(|| panic!("portal mouth {portal:?} must exist in the resident {area}"))
}

pub(super) fn use_portal(app: &mut App, area: AreaId, portal: &str) {
    let world = app.world_mut();
    let entity = portal_entity(world, area, portal);
    world.trigger(UseDungeonTarget(entity));
}

/// The prompt shows the mouth's authored normal or blocked label.
pub(super) fn assert_portal_prompt(app: &mut App, area: AreaId, portal: &str, blocked: bool) {
    let world = app.world_mut();
    let entity = portal_entity(world, area, portal);
    assert_eq!(
        world.resource::<Nearby>().0.map(|(target, _)| target),
        Some(entity),
        "the player must stand at the {portal:?} mouth"
    );
    let mouth = world
        .get::<PortalMouth>(entity)
        .expect("portal mouth component");
    let expected = if blocked {
        let gate = mouth.gate.as_ref().expect("gated mouth");
        gate.blocked_label.clone()
    } else {
        mouth.label.clone()
    };
    let prompt = world
        .query_filtered::<&Text, With<crate::ui::StatusText>>()
        .single(world)
        .expect("HUD prompt")
        .0
        .clone();
    assert!(
        prompt.ends_with(&expected),
        "prompt {prompt:?} must offer {expected:?}"
    );
}

pub(super) fn power_relay(world: &mut World) {
    let mut journal = world.resource_mut::<QuestJournal>();
    journal
        .record_declared_fact(&crate::quest::test_facts(), crate::quest::TALKED_TO_NEMI)
        .expect("shipped fact");
    journal.record(QuestAction::RecoveredCore);
    journal
        .record_declared_fact(
            &crate::quest::test_facts(),
            crate::quest::FactId::new("returned_beacon_core"),
        )
        .expect("shipped fact");
}

pub(super) fn wait_for_transfer(app: &mut App, area: AreaId) {
    crate::headless_harness::wait_for_playable_area(app, area);
    assert_resident(app.world_mut(), area);
}

pub(super) fn assert_resident(world: &mut World, area: AreaId) {
    let (instance, active) = world
        .query::<(Entity, &AreaInstance)>()
        .single(world)
        .expect("play has exactly one built Area");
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
