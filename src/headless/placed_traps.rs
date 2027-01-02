//! Headless scenarios for placed traps: who sets them off, what they strike,
//! and which endings of a visit clear them.

use super::{
    thrown_bombs::{equip_consumable, finish_use, place_player_on_flats, start_use},
    *,
};
use crate::{
    combat::CombatState,
    consumables::ArmedTrap,
    content::{ConsumableEffect, ContentId, Items},
    guard::GuardPost,
    save::{SaveSlot, SleepWithoutSaving},
    statuses::ActorStatuses,
    test_app::step_until,
};

/// Sturdy enough to survive any trap, so every strike reads as lost health.
const TARGET_HEALTH: f64 = 500.0;

fn arm(app: &mut App, item: ItemKind) -> Vec3 {
    place_player_on_flats(app);
    equip_consumable(app, item, 1);
    start_use(app, "placing a trap");
    finish_use(app);
    assert_eq!(app.world().actor_data::<Inventory>().count(item), 0);
    let world = app.world_mut();
    world
        .query_filtered::<&Transform, With<ArmedTrap>>()
        .single(world)
        .expect("one armed trap")
        .translation
}

fn armed(app: &mut App) -> usize {
    app.world_mut()
        .query::<&ArmedTrap>()
        .iter(app.world())
        .count()
}

fn stand_at(app: &mut App, actor: Entity, point: Vec3) {
    let mut actor = app.world_mut().entity_mut(actor);
    actor
        .get_mut::<Transform>()
        .expect("actors have a pose")
        .translation = point;
    actor.insert(Position(point));
}

fn health(app: &App, actor: Entity) -> f64 {
    app.world()
        .get::<Health>(actor)
        .expect("living actor")
        .current()
}

#[test]
fn traps_ignore_the_player_and_calm_guards_and_strike_only_hostile_enemies() {
    let mut app = playing_game();
    let player = app.world().player_entity();
    let guard = encounter(app.world_mut(), EncounterId::Guard(GuardPost::West));
    let [crossing, bystander] = ["near_trail_worm", "far_trail_worm"]
        .map(|id| encounter(app.world_mut(), EncounterId::Added(ContentId::new(id))));

    for item in [ItemKind::JawTrap, ItemKind::MethaneTripMine] {
        let Some(ConsumableEffect::PlacedTrap {
            blast_radius_m,
            on_hit_status,
            ..
        }) = app.world().resource::<Items>()[item].consumable_effect()
        else {
            panic!("{item} must be a placed trap");
        };
        let trap = arm(&mut app, item);
        let on_trap = trap + Vec3::Y * crate::player::PLAYER_GROUND_OFFSET;
        for actor in [guard, crossing, bystander] {
            app.world_mut()
                .entity_mut(actor)
                .insert(Health::new(TARGET_HEALTH));
        }

        let beside = app.world().actor_data::<Transform>().translation;
        for friendly in [player, guard] {
            stand_at(&mut app, friendly, on_trap);
            for _ in 0..5 {
                app.update();
            }
            assert_eq!(armed(&mut app), 1, "{item} must ignore a peaceful actor");
            stand_at(&mut app, friendly, beside);
        }

        // Everyone is inside the mine's blast, but only one worm is on the trap.
        let unhurt = health(&app, player);
        stand_at(&mut app, guard, on_trap + Vec3::X * 1.6);
        stand_at(&mut app, bystander, trap + Vec3::NEG_X * 2.4);
        stand_at(&mut app, crossing, trap);
        step_until(&mut app, 10, |world| {
            world.query::<&ArmedTrap>().iter(world).next().is_none()
        });

        assert!(health(&app, crossing) < TARGET_HEALTH, "{item}");
        assert_eq!(
            health(&app, bystander) < TARGET_HEALTH,
            blast_radius_m.is_some(),
            "only a blast reaches past the triggering enemy ({item})"
        );
        assert_eq!(
            health(&app, guard),
            TARGET_HEALTH,
            "{item} spares a calm guard"
        );
        assert_eq!(health(&app, player), unhurt, "{item} spares its owner");

        app.update();
        let slow = app
            .world()
            .get::<ActorStatuses>(crossing)
            .expect("worms carry statuses")
            .instances()
            .iter()
            .any(|instance| Some(instance.key.effect_id) == on_hit_status);
        assert_eq!(slow, on_hit_status.is_some(), "{item}");

        for worm in [crossing, bystander] {
            stand_at(&mut app, worm, trap + Vec3::new(0.0, 0.0, -60.0));
        }
    }
}

#[test]
fn armed_traps_outlast_a_failed_night_but_not_a_committed_one_or_a_transfer() {
    let mut app = playing_game();
    arm(&mut app, ItemKind::JawTrap);
    let bed = tent_bed(app.world_mut());

    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Sleeping);
    app.update();
    *app.world_mut().resource_mut::<CombatState>() = CombatState::Engaged;
    app.world_mut().write_message(SleepWithoutSaving::new(bed));
    app.update();
    assert_eq!(armed(&mut app), 1, "a refused rest keeps the trap");

    *app.world_mut().resource_mut::<CombatState>() = CombatState::default();
    app.world_mut().insert_resource(SaveSlot::open(None));
    app.world_mut().write_message(SaveAtBed::new(bed));
    app.update();
    assert!(app.world().resource::<RunSave>().checkpoint().is_none());
    assert_eq!(armed(&mut app), 1, "a failed save keeps the trap");

    app.world_mut().write_message(SleepWithoutSaving::new(bed));
    app.update();
    app.update();
    assert_eq!(armed(&mut app), 0, "a committed night clears the trap");

    step_until(&mut app, 200, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    arm(&mut app, ItemKind::JawTrap);
    use_portal(&mut app, AreaId::NivalisBasin, "trapper_pass_entrance");
    wait_for_transfer(&mut app, AreaId::TrapperRidge);
    assert_eq!(armed(&mut app), 0, "leaving the Area clears the trap");
}
