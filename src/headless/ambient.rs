use super::*;
use crate::world::ambient::{AmbientClock, AuroraShimmer, GrowthPulse, MoteEffect};
use std::collections::BTreeMap;

fn effects(world: &mut World) -> BTreeMap<&'static str, usize> {
    let mut counts = BTreeMap::new();
    for effect in world.query::<&MoteEffect>().iter(world) {
        let name = match effect {
            MoteEffect::WindIce => "wind",
            MoteEffect::Spores => "spores",
            MoteEffect::Exhaust => "exhaust",
            MoteEffect::LampDust => "dust",
        };
        *counts.entry(name).or_default() += 1;
    }
    for (name, count) in [
        (
            "aurora",
            world
                .query_filtered::<(), With<AuroraShimmer>>()
                .iter(world)
                .count(),
        ),
        (
            "growth",
            world
                .query_filtered::<(), With<GrowthPulse>>()
                .iter(world)
                .count(),
        ),
    ] {
        if count > 0 {
            counts.insert(name, count);
        }
    }
    counts
}

fn wind_blows(world: &mut World) -> bool {
    world
        .query::<(&MoteEffect, &Visibility)>()
        .iter(world)
        .any(|(effect, visibility)| {
            *effect == MoteEffect::WindIce && *visibility != Visibility::Hidden
        })
}

/// Steps of play that comfortably outlast the wind's rise and fall.
const WIND_SETTLE_STEPS: usize = 400;

/// Ambient sources stay with the Area they decorate: the wind stops at a
/// roof, outdoor effects never follow the player inside, a pause freezes
/// all of it, and repeated visits rebuild the same bounded set without
/// leaking entities or the growths' material copies.
#[test]
fn ambient_motion_stays_in_its_area_and_never_accumulates() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    load_session(&mut app);
    let surface = effects(app.world_mut());
    assert_eq!(surface.get("wind"), Some(&1));
    assert_eq!(surface.get("aurora"), Some(&1));
    assert!(surface.contains_key("spores") && surface.contains_key("exhaust"));
    assert!(!surface.contains_key("growth"));

    // A new run wakes inside the tent.
    for _ in 0..50 {
        app.update();
        assert!(!wind_blows(app.world_mut()), "no ice blows under a roof");
    }
    let tent = app.world_mut().actor_data::<Transform>().translation;
    let trail = Vec3::new(0.0, 2.0, -30.0);
    crate::headless_harness::place_player(&mut app, trail);
    step_until(&mut app, WIND_SETTLE_STEPS, wind_blows);

    let running = app.world().resource::<AmbientClock>().0;
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Paused);
    app.update();
    let paused = app.world().resource::<AmbientClock>().0;
    for _ in 0..20 {
        app.update();
    }
    assert_eq!(app.world().resource::<AmbientClock>().0, paused);
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    app.update();
    app.update();
    assert!(app.world().resource::<AmbientClock>().0 > running.max(paused));

    crate::headless_harness::place_player(&mut app, tent);
    step_until(&mut app, WIND_SETTLE_STEPS, |world| !wind_blows(world));

    power_relay(app.world_mut());
    for (entrance_portal, exit_portal, area, representative) in [
        ("hatch", "exit", AreaId::OldRelay, "dust"),
        (
            "worm_nest_entrance",
            "worm_nest_exit",
            AreaId::WormNest,
            "growth",
        ),
    ] {
        let mut first_visit = None;
        for _ in 0..3 {
            use_portal(&mut app, AreaId::NivalisBasin, entrance_portal);
            wait_for_transfer(&mut app, area);
            let inside = effects(app.world_mut());
            // Local sources may mix freely inside an Area; only the outdoor
            // effects the design keeps outside are refused, and each Area
            // must still exercise its own signature effect.
            assert!(
                inside.contains_key(representative),
                "{area:?} must exercise its {representative} effect"
            );
            assert!(
                !inside.contains_key("wind") && !inside.contains_key("aurora"),
                "{area:?} keeps the outdoor wind and the surface aurora outside"
            );
            use_portal(&mut app, area, exit_portal);
            wait_for_transfer(&mut app, AreaId::NivalisBasin);
            assert_eq!(effects(app.world_mut()), surface);
            app.update();
            let materials = app.world().resource::<Assets<StandardMaterial>>().len();
            let visit = (inside, materials);
            assert_eq!(first_visit.get_or_insert_with(|| visit.clone()), &visit);
        }
    }
}
