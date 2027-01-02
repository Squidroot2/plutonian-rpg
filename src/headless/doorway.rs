//! Crossing an authored doorway between an Area and the interior behind it.

use super::{outdoor_pass::*, *};
use crate::{
    content::Areas,
    dialogue::{Dialogue, NoticeId},
    headless_harness::walkable_floor_below,
};

/// One doorway: its mouth out in the open and its mouth in the interior.
#[derive(Clone, Copy)]
pub(super) struct Doorway {
    pub(super) outside: &'static str,
    pub(super) inside: &'static str,
}

/// Stand just inside reach of `portal`, on the side its arrivals come out.
pub(super) fn stand_at(world: &World, area: AreaId, portal: &str) -> Vec3 {
    let areas = world.resource::<Areas>();
    let (_, anchor) = areas
        .transition_ends_in(area)
        .find(|(end, _)| end.portal.as_str() == portal)
        .expect("the doorway is authored");
    let way_out = areas
        .transition_from(area, portal)
        .expect("the doorway is authored");
    let way_back = areas
        .resolved_transitions()
        .find(|route| route.transition_id == way_out.transition_id && route.destination == area)
        .expect("a doorway leads both ways");
    let anchor = Vec3::from_array(anchor);
    let toward_arrivals = (Vec3::from_array(way_back.landing_world) - anchor).with_y(0.0);
    anchor + toward_arrivals.normalize() * 1.4
}

/// Where taking `portal` out of `area` sets the player down, and facing where.
pub(super) fn landing(world: &World, area: AreaId, portal: &str) -> (Vec3, f32) {
    let route = world
        .resource::<Areas>()
        .transition_from(area, portal)
        .expect("the doorway is authored");
    (Vec3::from_array(route.landing_world), route.yaw)
}

fn take(app: &mut App, area: AreaId, portal: &'static str) {
    let stand = stand_at(app.world(), area, portal);
    take_pass(app, stand, portal);
}

/// Take `portal` and check the player lands on the floor under its probe.
pub(super) fn cross(app: &mut App, from: AreaId, portal: &'static str, to: AreaId) {
    let (probe, yaw) = landing(app.world(), from, portal);
    take(app, from, portal);
    wait_for_transfer(app, to);
    let floor = walkable_floor_below(app, probe, portal);
    assert_landed(app, to, floor, yaw);
}

/// Take `portal` with its landing blocked and check the player stays put,
/// is told why, and can still walk away.
fn cross_blocked(app: &mut App, from: AreaId, portal: &'static str, to: AreaId) {
    let (probe, _) = landing(app.world(), from, portal);
    take(app, from, portal);
    let departure = app.world().actor_data::<Transform>().translation;
    block_next_landing(app, to, probe.with_y(probe.y - 2.6));
    wait_for_transfer(app, from);
    let returned = app.world().actor_data::<Transform>().translation;
    assert!(
        returned.distance(departure) < LANDING_TOLERANCE_M,
        "{portal}"
    );
    assert_notice(app, NoticeId::PassageObstructed);
    tap_key(app, KeyCode::KeyE, "e");
    assert!(!app.world().resource::<Dialogue>().is_open());
}

impl Doorway {
    /// From `outer`, go in and out, blocked and clear each way, falling once inside.
    pub(super) fn assert_crossings_and_rollback(self, app: &mut App, outer: AreaId, inner: AreaId) {
        cross_blocked(app, outer, self.outside, inner);
        cross(app, outer, self.outside, inner);

        // A fall sets the player back down at the doorway they came in by.
        let entered = app.world().actor_data::<Transform>().translation;
        app.world_mut().actor_data_mut::<Transform>().translation.y -= 60.0;
        step_until(app, 200, |world| {
            let position = world.actor_data::<Transform>().translation;
            world.actor_data::<Player>().grounded
                && !world.resource::<crate::world::transfer::Transfer>().busy()
                && position.distance(entered) < LANDING_TOLERANCE_M
        });

        cross_blocked(app, inner, self.inside, outer);
        cross(app, inner, self.inside, outer);
    }
}

/// Sprint to the mouth at `portal` in the resident Area.
pub(super) fn sprint_to_mouth(app: &mut App, area: AreaId, portal: &str) {
    let stand = stand_at(app.world(), area, portal);
    sprint_route(app, stand + Vec3::Y * 2.0);
}
