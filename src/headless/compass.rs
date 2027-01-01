use super::*;
use crate::{
    content::ContentId,
    experience::DiscoveredLocations,
    headless_harness::{game, save_at_checkpoint_bed, step_until},
    ui::compass::CompassPin,
};

const WORM_NEST: &str = "worm_nest";

fn pinned(world: &mut World) -> Vec<ContentId> {
    world
        .query::<&CompassPin>()
        .iter(world)
        .map(|pin| pin.0)
        .collect()
}

/// Stand `south_m` due south of `target`, facing north toward it.
fn look_north_at(app: &mut App, target: Vec3, south_m: f32) {
    app.world_mut().resource_mut::<crate::camera::Orbit>().yaw = 0.0;
    app.world_mut().actor_data_mut::<Transform>().translation = target
        + Vec3::new(
            0.0,
            crate::player::PLAYER_GROUND_OFFSET,
            -crate::camera::orbit_forward(0.0).z * south_m,
        );
    app.update();
}

#[test]
fn compass_pin_lasts_only_while_the_discovery_is_retained() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    load_session(&mut app);
    save_at_checkpoint_bed(&mut app);
    let id = ContentId::new(WORM_NEST);
    let nest = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == id)
        .expect("shipped worm nest")
        .clone();
    let target = Vec3::from_array(
        nest.position_world(app.world().resource::<crate::content::Areas>())
            .expect("nest center"),
    );

    look_north_at(&mut app, target, nest.radius_m * 2.0);
    assert!(!pinned(app.world_mut()).contains(&id));
    look_north_at(&mut app, target, nest.radius_m / 2.0);
    assert!(pinned(app.world_mut()).contains(&id));
    look_north_at(&mut app, target, nest.radius_m * 2.0);
    assert!(pinned(app.world_mut()).contains(&id));

    // Tracking choices never change what the compass shows.
    let before = pinned(app.world_mut());
    let tracked = app
        .world()
        .resource::<QuestJournal>()
        .tracked_quests()
        .to_vec();
    assert!(!tracked.is_empty());
    for quest in &tracked {
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .toggle_tracked(*quest);
        app.update();
        assert_eq!(pinned(app.world_mut()), before);
    }

    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
            && world.actor_data::<Player>().grounded
    });
    assert!(
        !app.world()
            .actor_data::<DiscoveredLocations>()
            .0
            .contains(&id)
    );
    look_north_at(&mut app, target, nest.radius_m * 2.0);
    assert!(!pinned(app.world_mut()).contains(&id));
}
