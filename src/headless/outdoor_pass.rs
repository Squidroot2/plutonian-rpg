//! Behaviour every outdoor Area behind a Nivalis Basin pass shares, written once
//! and run for each such Area.

use super::{
    crossing::descendants,
    navigation::{ground, instance_of, route},
    *,
};
use crate::{
    camera::Orbit,
    content::{ContentId, NpcId},
    dialogue::{Dialogue, DialogueCatalog, NoticeId},
    headless_harness::{SleepMenuChoice, place_player, sleep_through_menu},
    interaction::{InteractionTarget, Nearby},
    navigation::AgentSize,
    player::PLAYER_GROUND_OFFSET,
    player_menu::{MenuTab, PlayerMenu},
    save::{CheckpointBed, RespawnClock, STARTING_TENT_BED, SaveSlot, checkpoint_origin},
    ui::{
        compass::CompassPin,
        map_ui::{MapSheet, SheetLink, SheetList},
    },
    world::{AreaInstance, AreaMember},
};
use bevy::input::ButtonState;

/// One pass out of Nivalis Basin and the Area it leads to.
pub(super) struct Pass {
    pub(super) area: AreaId,
    pub(super) entrance: &'static str,
    /// Offset from the Nivalis Basin entrance mouth anchor to stand at.
    pub(super) entrance_stand_offset: Vec3,
    /// Player landing in the destination Area's local frame.
    pub(super) arrival_local: Vec3,
    pub(super) arrival_yaw: f32,
    pub(super) exit: &'static str,
    /// Where to stand at the destination Area's return mouth, in its local frame.
    pub(super) exit_stand_local: Vec3,
    pub(super) home_yaw: f32,
    pub(super) obstructed: NoticeId,
    pub(super) bed: ContentId,
}

impl Pass {
    pub(super) fn enter(&self, app: &mut App) {
        let stand = self.entrance_stand(app.world());
        take_pass(app, stand, self.entrance);
        wait_for_transfer(app, self.area);
    }

    fn entrance_stand(&self, world: &World) -> Vec3 {
        let areas = world.resource::<crate::content::Areas>();
        let mouth = areas
            .transition_ends_in(AreaId::NivalisBasin)
            .find(|(end, _)| end.portal.as_str() == self.entrance)
            .map(|(_, anchor)| Vec3::from_array(anchor))
            .unwrap_or_else(|| panic!("Nivalis Basin must resolve a {:?} mouth", self.entrance));
        mouth + self.entrance_stand_offset
    }

    /// Ground the reverse route's `landing_world` while Nivalis Basin is resident.
    fn home(&self, app: &mut App) -> Vec3 {
        let probe = app
            .world()
            .resource::<crate::content::Areas>()
            .transition_from(self.area, self.exit)
            .map(|route| Vec3::from_array(route.landing_world))
            .unwrap_or_else(|| {
                panic!(
                    "{:?} exit {:?} must resolve a return route",
                    self.area, self.exit
                )
            });
        crate::headless_harness::walkable_floor_below(app, probe, self.exit)
    }

    /// Take the way back without waiting for Nivalis Basin.
    pub(super) fn start_leaving(&self, app: &mut App) {
        let stand = self.exit_stand(app.world());
        take_pass(app, stand, self.exit);
    }

    pub(super) fn leave(&self, app: &mut App) {
        self.start_leaving(app);
        wait_for_transfer(app, AreaId::NivalisBasin);
    }

    pub(super) fn sleep(&self, app: &mut App, choice: SleepMenuChoice) {
        let arrival = self.bed_arrival(app.world().resource::<crate::content::Areas>());
        sleep_through_menu(app, arrival, self.bed.as_str(), choice);
    }

    pub(super) fn arrival(&self, world: &World) -> Vec3 {
        area_point(world, self.area, self.arrival_local)
    }

    fn exit_stand(&self, world: &World) -> Vec3 {
        area_point(world, self.area, self.exit_stand_local)
    }

    fn bed_arrival(&self, areas: &crate::content::Areas) -> Vec3 {
        checkpoint_origin(areas, self.bed)
            .expect("the Area's bed is a checkpoint")
            .arrival
    }

    fn assert_beside_bed(&self, app: &App) {
        let world = app.world();
        assert_eq!(world.actor_data::<Player>().area, self.area);
        let position = world.actor_data::<Transform>().translation;
        let arrival = self.bed_arrival(world.resource::<crate::content::Areas>());
        assert!(position.xz().distance(arrival.xz()) < 0.1);
    }

    /// Fall outside the map, then wait to be set down at `entry` in this Area.
    fn assert_fall_returns_to(&self, app: &mut App, entry: Vec3) {
        app.world_mut().actor_data_mut::<Transform>().translation.y = -60.0;
        step_until(app, 200, |world| {
            let position = world.actor_data::<Transform>().translation;
            world.actor_data::<Player>().area == self.area
                && world.actor_data::<Player>().grounded
                && !world.resource::<crate::world::transfer::Transfer>().busy()
                && position.xz().distance(entry.xz()) < LANDING_TOLERANCE_M
        });
    }

    pub(super) fn assert_crossings_and_rollback(&self) {
        let mut app = playing_game();
        assert_instance_sky_and_lights(app.world_mut(), AreaId::NivalisBasin, "startup");
        let home = self.home(&mut app);
        for visit in 0..2 {
            self.enter(&mut app);
            let arrival = self.arrival(app.world());
            assert_landed(&app, self.area, arrival, self.arrival_yaw);
            assert_instance_sky_and_lights(app.world_mut(), self.area, &format!("enter {visit}"));
            self.leave(&mut app);
            assert_landed(&app, AreaId::NivalisBasin, home, self.home_yaw);
            assert_instance_sky_and_lights(
                app.world_mut(),
                AreaId::NivalisBasin,
                &format!("leave {visit}"),
            );
        }

        // Outward: the destination is torn down and Nivalis Basin comes back.
        let stand = self.entrance_stand(app.world());
        take_pass(&mut app, stand, self.entrance);
        let arrival = self.arrival(app.world());
        self.assert_rolls_back(&mut app, self.area, arrival, AreaId::NivalisBasin);
        assert_instance_sky_and_lights(
            app.world_mut(),
            AreaId::NivalisBasin,
            "after outward rollback",
        );

        // Homeward: the same, from the far side.
        self.enter(&mut app);
        self.start_leaving(&mut app);
        self.assert_rolls_back(&mut app, AreaId::NivalisBasin, home, self.area);
        assert_instance_sky_and_lights(app.world_mut(), self.area, "after homeward rollback");

        // A fall returns to where the player entered this Area, not across
        // the map at Nivalis.
        let arrival = self.arrival(app.world());
        self.assert_fall_returns_to(&mut app, arrival);
    }

    /// Obstruct the transfer already under way and check it ends back at `source`
    /// with the player free to act.
    fn assert_rolls_back(&self, app: &mut App, target: AreaId, landing: Vec3, source: AreaId) {
        let departure = app.world().actor_data::<Transform>().translation;
        let blocker = block_next_landing(app, target, landing);
        wait_for_transfer(app, source);
        assert!(app.world().get_entity(blocker).is_err());
        let returned = app.world().actor_data::<Transform>().translation;
        assert!(returned.distance(departure) < LANDING_TOLERANCE_M);
        assert_notice(app, self.obstructed);
        tap_key(app, KeyCode::KeyE, "e");
        assert!(!app.world().resource::<Dialogue>().is_open());

        let before = app.world().actor_data::<Transform>().translation;
        queue_key(app, KeyCode::KeyS, "s", ButtonState::Pressed);
        step_until(app, 100, |world| {
            let position = world.actor_data::<Transform>().translation;
            position.xz().distance(before.xz()) > 0.3
        });
        queue_key(app, KeyCode::KeyS, "s", ButtonState::Released);
        app.update();
    }

    /// Only visiting charts the Area, and loading an earlier checkpoint unlearns it.
    pub(super) fn assert_charted_by_visiting(&self) {
        let mut app = playing_game();
        let nivalis_only = (AreaId::NivalisBasin, vec![AreaId::NivalisBasin], vec![]);
        assert_eq!(read_map(&mut app), nivalis_only);
        sleep_through_menu(
            &mut app,
            Vec3::new(9.45, 0.08, -3.55),
            STARTING_TENT_BED.as_str(),
            SleepMenuChoice::SleepAndSave,
        );
        self.enter(&mut app);
        let both = vec![AreaId::NivalisBasin, self.area];
        assert_eq!(
            read_map(&mut app),
            (self.area, both.clone(), vec![AreaId::NivalisBasin])
        );
        self.leave(&mut app);
        assert_eq!(
            read_map(&mut app),
            (AreaId::NivalisBasin, both, vec![self.area])
        );
        reload(&mut app);
        assert_eq!(read_map(&mut app), nivalis_only);
    }

    /// The bed saves on a first visit whoever has died, and brings the player back
    /// to it from disk, after a fall, and after dying.
    pub(super) fn assert_bed_saves_and_recovers(&self) {
        let mut app = playing_game();
        let world = app.world_mut();
        let keeper = world
            .query::<(Entity, &NpcId)>()
            .iter(world)
            .find_map(|(entity, id)| (*id == NpcId::Innkeeper).then_some(entity))
            .expect("shipped innkeeper");
        strike_down(&mut app, keeper);
        self.enter(&mut app);
        self.sleep(&mut app, SleepMenuChoice::SleepAndSave);
        let day = app.world().resource::<RespawnClock>().day();
        let directory = app
            .world()
            .resource::<SaveSlot>()
            .directory()
            .expect("test save directory")
            .to_owned();
        let mut slot = SaveSlot::open(Some(directory.clone()));
        let areas = app.world().resource::<crate::content::Areas>().clone();
        assert!(slot.load_into(
            0,
            &mut app.world_mut().resource_mut::<RunSave>(),
            crate::content::SaveCatalogs {
                areas: &areas,
                items: crate::content::test_items(),
                shops: crate::content::test_shops(),
                npcs: &crate::content::test_npcs(),
                placements: crate::content::test_placements(),
                powers: crate::content::test_powers(),
                recipes: crate::content::test_recipes(),
                skills: crate::content::test_skills(),
                quests: crate::content::test_quests(),
                facts: crate::content::test_facts(),
            },
        ));

        reload(&mut app);
        assert_resident(app.world_mut(), self.area);
        let assets = app.world().resource::<crate::loading::GameAssets>();
        assert!(assets.area_scenes(self.area).is_some());
        assert_eq!(
            assets.surface_terrain().count(),
            0,
            "reload releases the previous Nivalis Basin"
        );
        self.assert_beside_bed(&app);

        // The bed is this Area's entry point for a loaded run, so a fall
        // outside the map returns there without a transfer.
        let bed_arrival = self.bed_arrival(app.world().resource::<crate::content::Areas>());
        self.assert_fall_returns_to(&mut app, bed_arrival);
        self.assert_beside_bed(&app);

        let player = app.world().player_entity();
        strike_down(&mut app, player);
        step_until(&mut app, 50, |world| {
            *world.resource::<State<GameState>>().get() == GameState::GameOver
        });
        reload(&mut app);
        self.assert_beside_bed(&app);
        assert_eq!(app.world().resource::<RespawnClock>().day(), day);

        // The bed takes a second night, and the way out still works from a run
        // that never built the Nivalis Basin.
        self.sleep(&mut app, SleepMenuChoice::SleepAndSave);
        self.leave(&mut app);
        std::fs::remove_dir_all(directory).expect("remove test saves");
    }
}

pub(super) const LANDING_TOLERANCE_M: f32 = 0.15;

pub(super) fn assert_landed(app: &App, area: AreaId, expected: Vec3, yaw: f32) {
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, area);
    assert_eq!(world.resource::<Orbit>().yaw, yaw);
    let landing = world.actor_data::<Transform>().translation;
    assert!(
        landing.distance(expected + Vec3::Y * PLAYER_GROUND_OFFSET) < LANDING_TOLERANCE_M,
        "{area:?} landing {landing} must match {expected}"
    );
}

/// Stand at a pass mouth and take it with the interact key.
pub(super) fn take_pass(app: &mut App, stand: Vec3, expected: &str) {
    place_player(app, stand + Vec3::Y * (PLAYER_GROUND_OFFSET + 0.05));
    let world = app.world_mut();
    let area = world.actor_data::<Player>().area;
    let entity = portal_entity(world, area, expected);
    assert!(
        world.get::<PortalMouth>(entity).is_some(),
        "the pass mouth is a generic PortalMouth fixture"
    );
    assert_eq!(
        world.resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Portal(crate::content::ContentId::new(
            expected
        )))
    );
    tap_key(app, KeyCode::KeyE, "e");
}

pub(super) fn assert_notice(app: &App, notice: NoticeId) {
    let world = app.world();
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(world.resource::<DialogueCatalog>().notice_text(notice))
    );
}

/// Block `landing` in `area` as soon as its next build starts.
pub(super) fn block_next_landing(app: &mut App, area: AreaId, landing: Vec3) -> Entity {
    let mut building = None;
    // The build waits on asset loading, which takes wall-clock time rather
    // than a fixed number of frames.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    step_until(app, 100_000, |world| {
        assert!(
            std::time::Instant::now() < deadline,
            "building {area:?} never started"
        );
        building = world
            .query::<(Entity, &AreaInstance)>()
            .iter(world)
            .find_map(|(entity, instance)| (instance.area == area).then_some(entity));
        building.is_some()
    });
    app.world_mut()
        .spawn((
            AreaMember(building.expect("the destination build started")),
            RigidBody::Static,
            Collider::cuboid(1.0, 3.0, 1.0),
            Transform::from_translation(landing + Vec3::Y * 1.5),
        ))
        .id()
}

/// Sprint a navigation route the way a player would, so a snag on any
/// threshold, slope, or prop along it fails the walk.
pub(super) fn sprint_route(app: &mut App, goal: Vec3) {
    let world = app.world_mut();
    let area = world.actor_data::<Player>().area;
    let floor_y = world
        .resource::<crate::content::Areas>()
        .expect(area)
        .origin[1];
    let instance = instance_of(world, area);
    let from = world.actor_data::<Transform>().translation;
    let start = ground(world, instance, from);
    let goal = ground(world, instance, goal);
    let walk = route(world, area, AgentSize::Humanoid, start, goal);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        queue_key(app, KeyCode::KeyW, "w", state);
        queue_key(app, KeyCode::ShiftLeft, "", state);
        if state == ButtonState::Pressed {
            for leg in walk.windows(2) {
                // Long legs are split so each stays inside the waypoint budget.
                let steps = (leg[0].distance(leg[1]) / 20.0).ceil().max(1.0);
                let mut step = 1.0;
                while step <= steps {
                    let waypoint = leg[0].lerp(leg[1], step / steps);
                    sprint_to_waypoint(app, waypoint.xz(), 0.5, floor_y);
                    step += 1.0;
                }
            }
        }
    }
    step_until(app, 100, |world| world.actor_data::<Player>().grounded);
}

pub(super) fn pins(world: &mut World) -> Vec<ContentId> {
    world
        .query::<&CompassPin>()
        .iter(world)
        .map(|pin| pin.0)
        .collect()
}

pub(super) fn reload(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
            && world.actor_data::<Player>().grounded
    });
}

/// Open the map with room to draw, as headless apps run no UI layout.
fn open_map(app: &mut App) -> (Entity, AreaId) {
    let world = app.world_mut();
    world
        .query_filtered::<&mut ComputedNode, With<MapSheet>>()
        .single_mut(world)
        .expect("one map sheet")
        .set_if_neq(ComputedNode {
            size: Vec2::new(640.0, 400.0),
            inverse_scale_factor: 1.0,
            ..default()
        });
    world.resource_mut::<PlayerMenu>().show(MenuTab::Map);
    app.update();
    let world = app.world_mut();
    world
        .query::<(Entity, &MapSheet)>()
        .single(world)
        .map(|(entity, sheet)| (entity, sheet.0))
        .expect("one map sheet")
}

fn close_map(app: &mut App) {
    app.world_mut().resource_mut::<PlayerMenu>().hide();
    app.update();
}

/// The names written on the current Area's sheet.
pub(super) fn sheet_names(app: &mut App) -> Vec<String> {
    let (sheet, _) = open_map(app);
    let world = app.world();
    let names = descendants(world, sheet)
        .into_iter()
        .filter_map(|entity| world.get::<Text>(entity).map(|text| text.0.clone()))
        .collect();
    close_map(app);
    names
}

/// Open the map and read the sheet on show, the sheets listed,
/// and the neighbors marked on the sheet.
fn read_map(app: &mut App) -> (AreaId, Vec<AreaId>, Vec<AreaId>) {
    let (sheet, shown) = open_map(app);
    let world = app.world_mut();
    let list = world
        .query_filtered::<Entity, With<SheetList>>()
        .single(world)
        .expect("one sheet list");
    let [listed, marked] = [list, sheet].map(|root| {
        descendants(world, root)
            .into_iter()
            .filter_map(|entity| world.get::<SheetLink>(entity).map(|link| link.0))
            .collect()
    });
    close_map(app);
    (shown, listed, marked)
}

pub(super) fn strike_down(app: &mut App, target: Entity) {
    let world = app.world_mut();
    let source = world.player_entity();
    world.write_message(Hit {
        source,
        target,
        damage: u16::MAX,
        contact: None,
    });
    app.update();
    assert!(app.world().get::<Dead>(target).is_some());
}

#[test]
fn each_outdoor_pass_resolves_shifted_geometry_from_its_injected_catalog() {
    let fixtures = [
        ShiftFixture {
            pass: &super::clara_abbey::CLARA,
            return_name: "Clara pass return",
            landmarks: &CLARA_LANDMARKS,
            // The dais civilian and the camp confrontation leader are
            // Clara's placed actor and encounter sites.
            civilian: Some(ContentId::new("abbey_dais")),
            encounter: Some(ContentId::new("clara_camp_leader")),
            pickup: None,
            settlement: ContentId::new("clara_abbey"),
        },
        ShiftFixture {
            pass: &super::trapper_ridge::RIDGE,
            return_name: "Trapper pass return",
            landmarks: &TRAPPER_LANDMARKS,
            civilian: None,
            encounter: None,
            // The west methane-ice seam is the Ridge's renewing pickup.
            pickup: Some(ContentId::new("trapper_camp_methane_ice_west")),
            settlement: ContentId::new("trapper_camp"),
        },
    ];
    let shift = Vec3::new(13.0, 2.5, -17.0);

    for fixture in fixtures {
        assert_shifted_pass(fixture, shift);
    }
}

#[derive(Clone, Copy)]
struct ShiftFixture {
    pass: &'static Pass,
    return_name: &'static str,
    landmarks: &'static [&'static str],
    civilian: Option<ContentId>,
    encounter: Option<ContentId>,
    pickup: Option<ContentId>,
    settlement: ContentId,
}

const CLARA_LANDMARKS: [&str; 1] = ["Clan hunting note"];
const TRAPPER_LANDMARKS: [&str; 2] = ["Snare rig", "Crafting station"];

fn assert_shifted_pass(fixture: ShiftFixture, shift: Vec3) {
    let pass = fixture.pass;
    let mut app = playing_game();
    let entrance_position = portal_position(app.world_mut(), pass.entrance);
    let other_area = if pass.area == AreaId::ClaraAbbey {
        AreaId::TrapperRidge
    } else {
        AreaId::ClaraAbbey
    };
    let areas = app.world().resource::<crate::content::Areas>().clone();
    let original_area_origin = area_point(app.world(), pass.area, Vec3::ZERO);
    let other_area_origin = area_point(app.world(), other_area, Vec3::ZERO);
    let target_borders = areas.sheet_borders(pass.area).collect::<Vec<_>>();
    let surface_borders = areas
        .sheet_borders(AreaId::NivalisBasin)
        .collect::<Vec<_>>();
    let other_borders = areas.sheet_borders(other_area).collect::<Vec<_>>();
    let home = pass.home(&mut app);
    pass.enter(&mut app);
    let original_arrival = pass.arrival(app.world());
    assert_landed(&app, pass.area, original_arrival, pass.arrival_yaw);
    let original_spawns = spawned_positions(&mut app, fixture);
    let baseline_sites = catalog_sites(&mut app, fixture);
    let baseline_region = region_at_site(app.world(), pass.area, original_arrival);
    discover_settlement(&mut app, fixture.settlement);
    pass.leave(&mut app);
    assert_landed(&app, AreaId::NivalisBasin, home, pass.home_yaw);

    let mut shifted_areas = areas;
    crate::content::shift_area_origin(&mut shifted_areas, pass.area, shift);
    app.world_mut().insert_resource(shifted_areas);

    assert_eq!(
        area_point(app.world(), other_area, Vec3::ZERO),
        other_area_origin
    );
    assert_eq!(
        area_point(app.world(), pass.area, Vec3::ZERO),
        original_area_origin + shift,
        "the injected catalog moves {:?} once",
        pass.area
    );
    assert_eq!(
        portal_position(app.world_mut(), pass.entrance),
        entrance_position,
        "the Nivalis Basin mouth stays in its own frame"
    );
    let active_areas = app.world().resource::<crate::content::Areas>();
    assert_eq!(
        active_areas
            .sheet_borders(AreaId::NivalisBasin)
            .collect::<Vec<_>>(),
        surface_borders,
        "Nivalis Basin map borders stay in its own frame"
    );
    assert_eq!(
        active_areas.sheet_borders(other_area).collect::<Vec<_>>(),
        other_borders,
        "the other outdoor Area keeps its shipped map border"
    );
    assert_borders_shifted(
        &target_borders,
        &active_areas.sheet_borders(pass.area).collect::<Vec<_>>(),
        shift,
    );

    pass.enter(&mut app);
    assert_landed(&app, pass.area, pass.arrival(app.world()), pass.arrival_yaw);
    let shifted_spawns = spawned_positions(&mut app, fixture);
    assert_geometry_moved_by(&original_spawns, &shifted_spawns, shift);

    pass.sleep(&mut app, SleepMenuChoice::SleepAndSave);
    reload(&mut app);
    pass.assert_beside_bed(&app);
    pass.leave(&mut app);
    assert_landed(&app, AreaId::NivalisBasin, home, pass.home_yaw);
    assert_eq!(
        portal_position(app.world_mut(), pass.entrance),
        entrance_position,
        "the Nivalis Basin mouth is restored at its authored anchor"
    );

    assert_fresh_shifted_pass_sites(
        fixture,
        &baseline_sites,
        &baseline_region,
        original_arrival,
        entrance_position,
        other_area_origin,
    );
}

fn spawned_positions(app: &mut App, fixture: ShiftFixture) -> Vec<(&'static str, Vec3)> {
    let pass = fixture.pass;
    let mut positions = vec![(
        fixture.return_name,
        portal_position(app.world_mut(), pass.exit),
    )];
    let beds: Vec<Vec3> = {
        let world = app.world_mut();
        let mut query = world.query::<(&CheckpointBed, &Transform)>();
        query
            .iter(world)
            .filter_map(|(bed, transform)| (bed.0 == pass.bed).then_some(transform.translation))
            .collect()
    };
    assert_eq!(beds.len(), 1, "the checkpoint bed spawns once");
    positions.push(("checkpoint bed", beds[0]));
    positions.push((
        "Polar night",
        named_position(app.world_mut(), "Polar night"),
    ));
    positions.extend(
        fixture
            .landmarks
            .iter()
            .map(|name| (*name, named_position(app.world_mut(), name))),
    );
    positions
}

fn assert_geometry_moved_by(
    before: &[(&'static str, Vec3)],
    after: &[(&'static str, Vec3)],
    shift: Vec3,
) {
    assert_eq!(before.len(), after.len());
    for ((before_name, before), (after_name, after)) in before.iter().zip(after) {
        assert_eq!(before_name, after_name);
        let moved = *after - *before;
        assert!(
            (moved - shift).length() < 0.0001,
            "{after_name} moved by {moved}, expected catalog shift {shift}"
        );
    }
}

fn assert_borders_shifted(
    before: &[crate::content::SheetBorder],
    after: &[crate::content::SheetBorder],
    shift: Vec3,
) {
    assert!(
        !before.is_empty(),
        "the outdoor Area has its shipped map border"
    );
    assert_eq!(before.len(), after.len());
    for (before, after) in before.iter().zip(after) {
        assert_eq!(before.neighbor, after.neighbor);
        let before = Vec3::from_array(before.position);
        let after = Vec3::from_array(after.position);
        assert!((after - before).distance(shift) < 0.0001);
    }
}

fn catalog_sites(app: &mut App, fixture: ShiftFixture) -> Vec<CatalogSite> {
    use bevy::ecs::system::RunSystemOnce;

    let pass = fixture.pass;
    let world = app.world_mut();
    let origin = area_origin(world, pass.area);
    let placements = world.resource::<crate::content::Placements>().clone();
    let mut sites = Vec::new();

    if let Some(placement_id) = fixture.civilian {
        let npc = {
            let entry = placements
                .npc_placements()
                .find(|entry| entry.id == placement_id)
                .unwrap_or_else(|| panic!("{placement_id} resolves in the placements catalog"));
            assert_eq!(
                entry.area, pass.area,
                "the civilian stands in the pass Area"
            );
            entry.npc
        };
        let mut query = world.query::<(Entity, &NpcId, &Transform, Option<&Name>)>();
        let (entity, position, name) = query
            .iter(world)
            .find_map(|(entity, found, transform, name)| {
                (*found == npc).then_some((
                    entity,
                    transform.translation,
                    name.expect("civilian label").as_str().to_owned(),
                ))
            })
            .unwrap_or_else(|| panic!("placed civilian {npc} must spawn"));
        sites.push(CatalogSite {
            key: format!("civilian:{placement_id}"),
            position,
            origin,
            name,
            owner_area: catalog_site_owner_area(world, entity),
        });
    }

    if let Some(encounter_id) = fixture.encounter {
        let entry = placements
            .encounters()
            .find(|entry| entry.id == encounter_id)
            .unwrap_or_else(|| panic!("{encounter_id} resolves in the placements catalog"));
        assert_eq!(
            entry.area, pass.area,
            "the encounter stands in the pass Area"
        );
        assert!(
            entry.speaker.is_some(),
            "the fixture encounter is the camp confrontation leader"
        );
        let wanted = crate::save::EncounterId::Added(encounter_id);
        let mut query =
            world.query::<(Entity, &crate::save::EncounterId, &Transform, Option<&Name>)>();
        let (entity, position, name) = query
            .iter(world)
            .find_map(|(entity, found, transform, name)| {
                (*found == wanted).then_some((
                    entity,
                    transform.translation,
                    name.expect("encounter label").as_str().to_owned(),
                ))
            })
            .unwrap_or_else(|| panic!("placed encounter {encounter_id} must spawn"));
        sites.push(CatalogSite {
            key: format!("encounter:{encounter_id}"),
            position,
            origin,
            name,
            owner_area: catalog_site_owner_area(world, entity),
        });
    }

    if let Some(pickup_id) = fixture.pickup {
        let entry = placements
            .pickups()
            .find(|entry| entry.id == pickup_id)
            .unwrap_or_else(|| panic!("{pickup_id} resolves in the placements catalog"));
        assert_eq!(entry.area, pass.area, "the pickup stands in the pass Area");
        assert!(
            entry.renews,
            "the fixture pickup is a renewing material source"
        );
        let (entity, placement, position, name) = {
            let mut query = world.query::<(
                Entity,
                &crate::content::PlacedPickup,
                &Transform,
                Option<&Name>,
            )>();
            query
                .iter(world)
                .find_map(|(entity, placed, transform, name)| {
                    (placed.id == pickup_id).then_some((
                        entity,
                        *placed,
                        transform.translation,
                        name.expect("placed pickup label").as_str().to_owned(),
                    ))
                })
                .unwrap_or_else(|| panic!("placed pickup {pickup_id} must spawn"))
        };
        world
            .run_system_once(
                move |spatial: SpatialQuery,
                      locations: Res<Locations>,
                      areas: Res<crate::content::Areas>| {
                    assert_pickup_grounded(&spatial, &locations, &areas, placement, position);
                },
            )
            .expect("the pickup grounding probe must run");
        sites.push(CatalogSite {
            key: format!("pickup:{pickup_id}"),
            position,
            origin,
            name,
            owner_area: catalog_site_owner_area(world, entity),
        });
    }

    sites
}

fn assert_sites_moved(before: &[CatalogSite], after: &[CatalogSite], shift: Vec3, area: AreaId) {
    assert_eq!(
        before.len(),
        after.len(),
        "{area:?} sampled catalog sites changed across the shift"
    );
    for (before_site, after_site) in before.iter().zip(after) {
        assert_catalog_site_moved(before_site, after_site, shift, area, LANDING_TOLERANCE_M);
    }
}

fn region_at_site(world: &World, area: AreaId, position: Vec3) -> (ContentId, String) {
    let areas = world.resource::<crate::content::Areas>();
    let locations = world.resource::<Locations>();
    locations
        .region_at(areas, area, position.to_array())
        .map(|region| (region.id, region.label.clone()))
        .unwrap_or_else(|| panic!("{area:?} landing {position} stands in a named region"))
}

/// The settlement-kind discovery location with the stable ID the pass
/// fixture names, checked against its cataloged purpose.
fn settlement_location(world: &World, id: ContentId) -> crate::content::LocationDefinition {
    let location = world
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == id)
        .unwrap_or_else(|| panic!("{id} resolves in the locations catalog"))
        .clone();
    assert_eq!(
        location.kind,
        crate::content::LocationKind::Settlement,
        "the chosen discovery is the settlement location"
    );
    location
}

/// Stand at the settlement center and let the real discovery system
/// reward it once, naming the cataloged place. The settlement must
/// still be undiscovered, so a landing moved inside its radius fails
/// naming this precondition instead of the notice check below.
fn discover_settlement(app: &mut App, settlement_id: ContentId) {
    let settlement = settlement_location(app.world(), settlement_id);
    assert!(
        !app.world()
            .resource::<QuestJournal>()
            .is_location_discovered(settlement.id),
        "the settlement starts undiscovered in this campaign"
    );
    let center = Vec3::from_array(
        settlement
            .position_world(app.world().resource::<crate::content::Areas>())
            .expect("the settlement center resolves against the Areas"),
    );
    place_player(app, center + Vec3::Y * 2.0);
    step_until(app, 200, |world| {
        world
            .resource::<QuestJournal>()
            .is_location_discovered(settlement.id)
    });
    app.update();
    let notice = app
        .world()
        .resource::<crate::experience::ExperienceNotice>()
        .text
        .clone()
        .expect("discovery publishes a notice");
    assert!(
        notice.contains(&settlement.name),
        "discovery notice {notice:?} must name the cataloged settlement"
    );
}

/// A fresh campaign whose catalog shifts only the pass Area before
/// loading: its actor and pickup sites, landing region and settlement
/// discovery all follow the shift, while the Nivalis mouth and the
/// other outdoor neighbor stay put.
fn assert_fresh_shifted_pass_sites(
    fixture: ShiftFixture,
    baseline_sites: &[CatalogSite],
    baseline_region: &(ContentId, String),
    baseline_landing: Vec3,
    entrance_position: Vec3,
    other_area_origin: Vec3,
) {
    let pass = fixture.pass;
    let other_area = if pass.area == AreaId::ClaraAbbey {
        AreaId::TrapperRidge
    } else {
        AreaId::ClaraAbbey
    };
    let shift = Vec3::new(150.0, 11.0, -230.0);

    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    crate::content::shift_area_origin(
        &mut app.world_mut().resource_mut::<crate::content::Areas>(),
        pass.area,
        shift,
    );
    load_session(&mut app);

    assert_eq!(
        portal_position(app.world_mut(), pass.entrance),
        entrance_position,
        "the Nivalis Basin mouth stays in its own frame in the fresh shifted campaign"
    );
    assert_eq!(
        area_origin(app.world(), other_area),
        other_area_origin,
        "the neighboring outdoor Area keeps its shipped origin"
    );

    pass.enter(&mut app);
    assert_landed(&app, pass.area, pass.arrival(app.world()), pass.arrival_yaw);
    let sites = catalog_sites(&mut app, fixture);
    assert_sites_moved(baseline_sites, &sites, shift, pass.area);

    assert_eq!(
        region_at_site(app.world(), pass.area, pass.arrival(app.world())),
        *baseline_region,
        "the shifted landing resolves to the same named region"
    );
    let old_region = {
        let world = app.world();
        world
            .resource::<Locations>()
            .region_at(
                world.resource::<crate::content::Areas>(),
                pass.area,
                baseline_landing.to_array(),
            )
            .map(|region| region.id)
    };
    assert_ne!(
        old_region,
        Some(baseline_region.0),
        "the unshifted landing no longer resolves to the shifted region"
    );

    discover_settlement(&mut app, fixture.settlement);
}

fn portal_position(world: &mut World, expected: &str) -> Vec3 {
    let mut query = world.query::<(&PortalMouth, &Transform)>();
    let positions: Vec<Vec3> = query
        .iter(world)
        .filter_map(|(mouth, transform)| {
            (mouth.key.as_str() == expected).then_some(transform.translation)
        })
        .collect();
    assert_eq!(positions.len(), 1, "{expected} spawns once");
    positions[0]
}

fn named_position(world: &mut World, name: &str) -> Vec3 {
    let mut query = world.query::<(&Name, &Transform)>();
    let positions: Vec<Vec3> = query
        .iter(world)
        .filter_map(|(found, transform)| (found.as_str() == name).then_some(transform.translation))
        .collect();
    assert_eq!(positions.len(), 1, "{name} spawns once");
    positions[0]
}

fn assert_instance_sky_and_lights(world: &mut World, area: AreaId, phase: &str) {
    let instance = instance_of(world, area);
    let key_lights = world
        .query_filtered::<&AreaMember, With<crate::world::SurfaceKeyLight>>()
        .iter(world)
        .filter(|owner| owner.0 == instance)
        .count();
    assert_eq!(
        key_lights, 1,
        "{area:?} {phase}: expected one SurfaceKeyLight owned by the instance"
    );
    let mut named = world.query::<(&AreaMember, &Name)>();
    let mut fills = 0;
    let mut polar = 0;
    let mut charon = 0;
    for (owner, name) in named.iter(world) {
        if owner.0 != instance {
            continue;
        }
        match name.as_str() {
            "Aurora fill" => fills += 1,
            "Polar night" => polar += 1,
            "Charon" => charon += 1,
            _ => {}
        }
    }
    assert_eq!(
        fills, 1,
        "{area:?} {phase}: expected one Aurora fill owned by the instance"
    );
    assert_eq!(
        polar, 1,
        "{area:?} {phase}: expected one Polar night root owned by the instance"
    );
    assert_eq!(
        charon, 1,
        "{area:?} {phase}: expected one Charon root owned by the instance"
    );
}
