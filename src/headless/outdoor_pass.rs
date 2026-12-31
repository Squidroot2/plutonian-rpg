//! Behaviour every outdoor Area behind a Nivalis Basin pass shares, written once
//! and run for each such Area.

use super::{
    crossing::descendants,
    navigation::{ground, instance_of, route},
    *,
};
use crate::{
    camera::Orbit,
    content::{ContentId, NpcId, ResolvedTransition},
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
use std::borrow::Cow;

/// One pass out of Nivalis Basin and the Area it leads to.
pub(super) struct Pass {
    pub(super) area: AreaId,
    pub(super) entrance: Cow<'static, str>,
    /// Where to stand to take the entrance.
    pub(super) entrance_stand: Vec3,
    /// Player landing in the destination Area's local frame.
    pub(super) arrival_local: Vec3,
    pub(super) arrival_yaw: f32,
    pub(super) exit: Cow<'static, str>,
    /// Where to stand at the destination Area's return mouth, in its local frame.
    pub(super) exit_stand_local: Vec3,
    pub(super) home: Vec3,
    pub(super) home_yaw: f32,
    pub(super) obstructed: NoticeId,
    pub(super) bed: ContentId,
}

impl Pass {
    /// Build a pass from both resolved directions in the Area catalog.
    /// Stands are offsets from each authored mouth anchor in that mouth's
    /// local Area frame; the bed remains a catalog identity.
    pub(super) fn from_resolved(
        areas: &crate::content::Areas,
        entrance: ResolvedTransition<'_>,
        exit: ResolvedTransition<'_>,
        bed: ContentId,
        entrance_stand_offset: Vec3,
        exit_stand_offset: Vec3,
    ) -> Self {
        assert_eq!(entrance.source_area, AreaId::NivalisBasin);
        assert_eq!(exit.source_area, entrance.destination);
        assert_eq!(exit.destination, entrance.source_area);

        let entrance_end = transition_end(areas, &entrance);
        let exit_end = transition_end(areas, &exit);
        let entrance_mouth = Vec3::from_array(entrance_end.mouth.anchor_local);
        let exit_mouth = Vec3::from_array(exit_end.mouth.anchor_local);
        let destination_origin = Vec3::from_array(areas.expect(entrance.destination).origin);
        let arrival_local = Vec3::from_array(entrance.landing_world) - destination_origin;

        Self {
            area: entrance.destination,
            entrance: Cow::Owned(entrance.source_portal.to_owned()),
            entrance_stand: crate::content::world_point(
                areas,
                entrance.source_area,
                entrance_mouth + entrance_stand_offset,
            ),
            arrival_local,
            arrival_yaw: entrance.yaw,
            exit: Cow::Owned(exit.source_portal.to_owned()),
            exit_stand_local: exit_mouth + exit_stand_offset,
            home: Vec3::from_array(exit.landing_world),
            home_yaw: exit.yaw,
            obstructed: crate::dungeon::obstruction_notice(entrance_end.mouth.obstruction),
            bed,
        }
    }

    pub(super) fn enter(&self, app: &mut App) {
        take_pass(app, self.entrance_stand, self.entrance.as_ref());
        wait_for_transfer(app, self.area);
    }

    /// Take the way back without waiting for Nivalis Basin.
    pub(super) fn start_leaving(&self, app: &mut App) {
        let stand = self.exit_stand(app.world());
        take_pass(app, stand, self.exit.as_ref());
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
        for visit in 0..2 {
            self.enter(&mut app);
            let arrival = self.arrival(app.world());
            assert_landed(&app, self.area, arrival, self.arrival_yaw);
            assert_instance_sky_and_lights(app.world_mut(), self.area, &format!("enter {visit}"));
            self.leave(&mut app);
            assert_landed(&app, AreaId::NivalisBasin, self.home, self.home_yaw);
            assert_instance_sky_and_lights(
                app.world_mut(),
                AreaId::NivalisBasin,
                &format!("leave {visit}"),
            );
        }

        // Outward: the destination is torn down and Nivalis Basin comes back.
        take_pass(&mut app, self.entrance_stand, self.entrance.as_ref());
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
        self.assert_rolls_back(&mut app, AreaId::NivalisBasin, self.home, self.area);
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

fn transition_end<'a>(
    areas: &'a crate::content::Areas,
    route: &ResolvedTransition<'_>,
) -> &'a crate::content::TransitionEnd {
    areas
        .transitions
        .iter()
        .find(|transition| transition.id == route.transition_id)
        .and_then(|transition| {
            transition.ends.iter().find(|end| {
                end.area == route.source_area && end.portal.as_str() == route.source_portal
            })
        })
        .expect("resolved route has its authored transition end")
}

fn data_only_catalog() -> (
    crate::content::test_support::TempDataRoot,
    crate::content::Areas,
) {
    use crate::content::test_support::TempDataRoot;
    use crate::content::{CatalogSelection, catalog_relative_path, load_catalogs};

    let example_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/headless/fixtures/data_only_area.ron");
    let example_text =
        std::fs::read_to_string(&example_path).expect("read the test-only Area example");
    let example: crate::content::Areas =
        ron::from_str(&example_text).expect("test-only Area example parses through RON");
    assert_eq!(example.areas.len(), 1, "the example adds one Area");
    assert_eq!(example.transitions.len(), 1, "the example adds one pass");

    let root = TempDataRoot::copy_shipped("data-only-area-authoring");
    let relative = catalog_relative_path::<crate::content::Areas>();
    let catalog_path = root.path().join(relative);
    let mut catalog_text =
        std::fs::read_to_string(&catalog_path).expect("copied Area catalog reads");
    catalog_text = append_list_entry(&catalog_text, &example_text, "areas");
    catalog_text = append_list_entry(&catalog_text, &example_text, "transitions");
    std::fs::write(&catalog_path, catalog_text).expect("write the test-only Area catalog");

    let loaded = load_catalogs(root.path(), CatalogSelection::ALL)
        .expect("the normal content loader validates the copied catalog plus example");
    assert!(
        loaded
            .areas
            .contains(AreaId::new("authoring_example_reach"))
    );
    (root, loaded.areas)
}

fn append_list_entry(catalog: &str, example: &str, field: &str) -> String {
    let (catalog_open, catalog_close) = ron_list_bounds(catalog, field);
    let (example_open, example_close) = ron_list_bounds(example, field);
    let existing = catalog[catalog_open + 1..catalog_close].trim_end();
    let entry = example[example_open + 1..example_close]
        .trim()
        .trim_end_matches(',')
        .trim();
    let separator = if existing.trim().is_empty() || existing.trim_end().ends_with(',') {
        ""
    } else {
        ","
    };
    format!(
        "{}{separator}\n        {entry},\n    {}",
        &catalog[..catalog_close],
        &catalog[catalog_close..]
    )
}

fn ron_list_bounds(text: &str, field: &str) -> (usize, usize) {
    let marker = format!("{field}:");
    let field_start = text
        .find(&marker)
        .unwrap_or_else(|| panic!("RON record has {field} list"));
    let open = text[field_start + marker.len()..]
        .find('[')
        .map(|offset| field_start + marker.len() + offset)
        .expect("RON list opens");
    let bytes = text.as_bytes();
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut line_comment = false;
    let mut block_comment = false;
    let mut index = open;
    while index < bytes.len() {
        let byte = bytes[index];
        let next = bytes.get(index + 1).copied();
        if line_comment {
            line_comment = byte != b'\n';
        } else if block_comment {
            if byte == b'*' && next == Some(b'/') {
                block_comment = false;
                index += 1;
            }
        } else if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else if byte == b'/' && next == Some(b'/') {
            line_comment = true;
            index += 1;
        } else if byte == b'/' && next == Some(b'*') {
            block_comment = true;
            index += 1;
        } else if byte == b'"' {
            quoted = true;
        } else if byte == b'[' {
            depth += 1;
        } else if byte == b']' {
            depth -= 1;
            if depth == 0 {
                return (open, index);
            }
        }
        index += 1;
    }
    panic!("RON {field} list closes");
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
    step_until(app, 20_000, |world| {
        building = world
            .query::<(Entity, &AreaInstance)>()
            .iter(world)
            .find_map(|(entity, instance)| (instance.area == area).then_some(entity));
        building.is_some()
    });
    let blocker = app
        .world_mut()
        .spawn((
            AreaMember(building.expect("the destination build started")),
            RigidBody::Static,
            Collider::cuboid(1.0, 3.0, 1.0),
            Transform::from_translation(landing + Vec3::Y * 1.5),
        ))
        .id();
    if app.world().contains_resource::<ExampleNavigationPolicy>() {
        app.world_mut()
            .entity_mut(blocker)
            .insert(LandingBlockerForTest);
    }
    blocker
}

#[derive(Resource, Default)]
struct ExampleNavigationPolicy {
    allow_unblocked: bool,
}

#[derive(Component)]
struct LandingBlockerForTest;

fn ready_data_only_area_navigation(
    mut instances: Query<(Entity, &mut AreaInstance)>,
    blockers: Query<(Entity, &AreaMember), With<LandingBlockerForTest>>,
    policy: Res<ExampleNavigationPolicy>,
) {
    const AREA: AreaId = AreaId::new("authoring_example_reach");
    for (entity, mut instance) in &mut instances {
        if instance.area == AREA
            && (policy.allow_unblocked || blockers.iter().any(|(_, owner)| owner.0 == entity))
        {
            instance.mark_test_navigation_ready_if_built();
        }
    }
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
        },
        ShiftFixture {
            pass: &super::trapper_ridge::RIDGE,
            return_name: "Trapper pass return",
            landmarks: &TRAPPER_LANDMARKS,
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
}

const CLARA_LANDMARKS: [&str; 1] = ["Clan hunting note"];
const TRAPPER_LANDMARKS: [&str; 2] = ["Snare rig", "Crafting station"];

fn assert_shifted_pass(fixture: ShiftFixture, shift: Vec3) {
    let pass = fixture.pass;
    let mut app = playing_game();
    let entrance_position = portal_position(app.world_mut(), &pass.entrance);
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
    pass.enter(&mut app);
    let original_arrival = pass.arrival(app.world());
    assert_landed(&app, pass.area, original_arrival, pass.arrival_yaw);
    let original_spawns = spawned_positions(&mut app, fixture);
    pass.leave(&mut app);
    assert_landed(&app, AreaId::NivalisBasin, pass.home, pass.home_yaw);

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
        portal_position(app.world_mut(), &pass.entrance),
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
    assert_landed(&app, AreaId::NivalisBasin, pass.home, pass.home_yaw);
    assert_eq!(
        portal_position(app.world_mut(), &pass.entrance),
        entrance_position,
        "the Nivalis Basin mouth is restored at its authored anchor"
    );
}

fn spawned_positions(app: &mut App, fixture: ShiftFixture) -> Vec<(&'static str, Vec3)> {
    let pass = fixture.pass;
    let mut positions = vec![(
        fixture.return_name,
        portal_position(app.world_mut(), &pass.exit),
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

#[derive(Resource, Default)]
struct AreaBuildModes(Vec<(AreaId, bool)>);

const DATA_ONLY_AREA: AreaId = AreaId::new("authoring_example_reach");
const DATA_ONLY_BED: ContentId = ContentId::new("authoring_example_bed");
const DATA_ONLY_ENTRANCE: &str = "authoring_example_entrance";
const DATA_ONLY_RETURN: &str = "authoring_example_return";

#[derive(Clone)]
struct ExampleSnapshot {
    instance: Entity,
    bed: Entity,
    stations: Vec<Entity>,
    light: Entity,
    return_mouth: Entity,
    polar: Vec3,
    charon: Vec3,
}

#[test]
fn a_data_only_area_uses_the_catalog_for_pass_fixtures_crafting_sleep_and_reentry() {
    use crate::{content::Areas, world::SpawnAreaContent};

    let (data_root, areas) = data_only_catalog();
    assert_data_only_catalog(&data_root, &areas);
    let pass = data_only_pass(&areas);

    let mut app = playing_game_with_data(data_root.path());
    // This scenario exercises the normal Area build and physics path with the
    // large Ridge collision asset, while keeping navigation generation out of
    // this data-authoring integration test.
    app.init_resource::<ExampleNavigationPolicy>()
        .add_systems(PreUpdate, ready_data_only_area_navigation);
    super::area_instances::prepare_area(&mut app, DATA_ONLY_AREA);
    assert_eq!(
        app.world()
            .resource::<Areas>()
            .expect(DATA_ONLY_AREA)
            .origin,
        areas.expect(DATA_ONLY_AREA).origin,
        "the headless game boots the same test-only data the validator read"
    );
    app.init_resource::<AreaBuildModes>().add_observer(
        |event: On<SpawnAreaContent>, mut modes: ResMut<AreaBuildModes>| {
            modes.0.push((event.area, event.seed_pickups));
        },
    );

    let story_before = assert_nivalis_startup(&mut app);
    let first = assert_first_data_only_entry(&mut app, &pass, story_before);
    use_example_stations(&mut app, DATA_ONLY_AREA);
    let restored = sleep_return_and_reload(&mut app, &pass, &first);
    assert_origin_shift_reentry(&mut app, &pass, &restored, story_before);
}

fn assert_data_only_catalog(
    root: &crate::content::test_support::TempDataRoot,
    areas: &crate::content::Areas,
) {
    use crate::content::{Areas, CatalogSelection, catalog_relative_path, load_catalogs};
    use crate::world::WorldLayout;

    let shipped_areas = crate::content::test_areas();
    assert!(
        !shipped_areas.contains(DATA_ONLY_AREA),
        "the shipped campaign stays unchanged"
    );
    assert_eq!(areas.areas.len(), shipped_areas.areas.len() + 1);
    assert_eq!(areas.transitions.len(), shipped_areas.transitions.len() + 1);
    assert_eq!(
        WorldLayout::Campaign.initial_spawn(areas),
        WorldLayout::Campaign.initial_spawn(&shipped_areas),
        "the data-only Area does not move the campaign start"
    );
    assert_eq!(
        WorldLayout::SmokeArena.initial_spawn(areas),
        WorldLayout::SmokeArena.initial_spawn(&shipped_areas),
        "the data-only Area does not move SmokeArena's start"
    );

    let mut invalid = areas.clone();
    invalid
        .areas
        .iter_mut()
        .find(|definition| definition.id == DATA_ONLY_AREA)
        .expect("test Area definition")
        .stations[0]
        .ground_local[1] = f32::NAN;
    let error = invalid.validate().expect_err("invalid station is rejected");
    assert!(
        error.contains("Area authoring_example_reach: stations[0].ground_local"),
        "validator names the record owner and field: {error}"
    );
    assert!(load_catalogs(root.path(), CatalogSelection::ALL).is_ok());
    assert!(root.path().join(catalog_relative_path::<Areas>()).is_file());
}

fn data_only_pass(areas: &crate::content::Areas) -> Pass {
    let entrance = areas
        .transition_from(AreaId::NivalisBasin, DATA_ONLY_ENTRANCE)
        .expect("the authored Nivalis mouth resolves");
    let exit = areas
        .transition_from(DATA_ONLY_AREA, DATA_ONLY_RETURN)
        .expect("the authored return hatch resolves");
    assert!(areas.story_effect_for(&entrance).is_none());
    assert!(areas.story_effect_for(&exit).is_none());
    Pass::from_resolved(
        areas,
        entrance,
        exit,
        DATA_ONLY_BED,
        Vec3::NEG_X * 1.2,
        Vec3::X * 1.2,
    )
}

fn assert_nivalis_startup(app: &mut App) -> [bool; 2] {
    use crate::{
        dialogue::NoticeId,
        dungeon::PortalMouth,
        quest::{QuestAction, QuestJournal},
    };

    let story_before = [QuestAction::EnteredRelay, QuestAction::EnteredWormNest]
        .map(|action| app.world().resource::<QuestJournal>().has_occurred(action));
    assert_eq!(
        read_map(app),
        (AreaId::NivalisBasin, vec![AreaId::NivalisBasin], vec![])
    );
    let mouth_entity = portal_entity(app.world_mut(), AreaId::NivalisBasin, DATA_ONLY_ENTRANCE);
    let mouth = app
        .world()
        .get::<PortalMouth>(mouth_entity)
        .expect("the catalog creates a generic Nivalis mouth");
    assert_eq!(mouth.label, "Take the ridge path");
    assert_eq!(mouth.notice, NoticeId::PassageObstructed);
    assert!(mouth.gate.is_none());
    story_before
}

fn assert_first_data_only_entry(
    app: &mut App,
    pass: &Pass,
    story_before: [bool; 2],
) -> ExampleSnapshot {
    use crate::{
        content::Areas,
        dialogue::NoticeId,
        dungeon::PortalMouth,
        quest::{QuestAction, QuestJournal},
    };

    let arrival = pass.arrival(app.world());
    take_pass(app, pass.entrance_stand, pass.entrance.as_ref());
    pass.assert_rolls_back(app, DATA_ONLY_AREA, arrival, AreaId::NivalisBasin);
    app.world_mut()
        .resource_mut::<ExampleNavigationPolicy>()
        .allow_unblocked = true;
    assert_eq!(
        app.world()
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::EnteredRelay),
        story_before[0],
        "an unrelated route does not trigger the Relay story hook"
    );

    pass.enter(app);
    assert_landed(
        app,
        DATA_ONLY_AREA,
        pass.arrival(app.world()),
        pass.arrival_yaw,
    );
    let modes: Vec<bool> = app
        .world()
        .resource::<AreaBuildModes>()
        .0
        .iter()
        .filter_map(|(area, seed_pickups)| (*area == DATA_ONLY_AREA).then_some(*seed_pickups))
        .collect();
    assert_eq!(modes, [false, false]);
    assert_eq!(
        read_map(app),
        (
            DATA_ONLY_AREA,
            vec![AreaId::NivalisBasin, DATA_ONLY_AREA],
            vec![AreaId::NivalisBasin]
        )
    );
    let nivalis_borders = app
        .world()
        .resource::<Areas>()
        .sheet_borders(AreaId::NivalisBasin)
        .collect::<Vec<_>>();
    let area_borders = app
        .world()
        .resource::<Areas>()
        .sheet_borders(DATA_ONLY_AREA)
        .collect::<Vec<_>>();
    assert!(
        nivalis_borders
            .iter()
            .any(|border| border.neighbor == DATA_ONLY_AREA)
    );
    assert!(
        area_borders
            .iter()
            .any(|border| border.neighbor == AreaId::NivalisBasin)
    );

    let snapshot = assert_example_instance(app, DATA_ONLY_AREA);
    let return_mouth = app
        .world()
        .get::<PortalMouth>(snapshot.return_mouth)
        .expect("the Area return mouth is generic");
    assert_eq!(return_mouth.label, "Return to Nivalis Basin");
    assert_eq!(return_mouth.notice, NoticeId::PassageObstructed);
    assert!(
        return_mouth.gate.is_none(),
        "the hatch appearance has no access gate"
    );
    assert_eq!(
        [QuestAction::EnteredRelay, QuestAction::EnteredWormNest]
            .map(|action| app.world().resource::<QuestJournal>().has_occurred(action)),
        story_before,
        "the ordinary route does not advance an unrelated story hook"
    );
    snapshot
}

fn sleep_return_and_reload(app: &mut App, pass: &Pass, first: &ExampleSnapshot) -> ExampleSnapshot {
    use crate::{
        headless_harness::SleepMenuChoice,
        quest::{QuestAction, QuestJournal},
        save::{ActiveBed, CheckpointBed, RunSave, checkpoint_origin},
    };

    pass.sleep(app, SleepMenuChoice::SleepAndSave);
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("sleep and save writes a checkpoint")
            .checkpoint_bed(),
        DATA_ONLY_BED
    );
    pass.assert_fall_returns_to(app, pass.arrival(app.world()));

    pass.leave(app);
    assert_landed(app, AreaId::NivalisBasin, pass.home, pass.home_yaw);
    assert_area_unloaded(app, DATA_ONLY_AREA, first);
    reload(app);
    assert_eq!(app.world().actor_data::<Player>().area, DATA_ONLY_AREA);
    let restored = assert_example_instance(app, DATA_ONLY_AREA);
    pass.assert_beside_bed(app);
    assert_eq!(
        app.world()
            .resource::<RunSave>()
            .checkpoint()
            .expect("the checkpoint survives reload")
            .checkpoint_bed(),
        DATA_ONLY_BED
    );
    let bed_arrival = checkpoint_origin(
        app.world().resource::<crate::content::Areas>(),
        DATA_ONLY_BED,
    )
    .expect("the checkpoint bed resolves after reload")
    .arrival;
    crate::headless_harness::open_sleep_menu(app, bed_arrival, "Example camp bed");
    let bed = app
        .world()
        .resource::<ActiveBed>()
        .0
        .expect("interacting with the restored bed selects it");
    assert_eq!(
        app.world().get::<CheckpointBed>(bed).map(|bed| bed.0),
        Some(DATA_ONLY_BED)
    );
    assert_eq!(
        app.world().get::<AreaMember>(bed),
        Some(&AreaMember(restored.instance)),
        "the selected checkpoint bed belongs to the Area that owns it"
    );
    tap_key(app, KeyCode::Escape, "");
    step_until(app, 60, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert_eq!(
        [QuestAction::EnteredRelay, QuestAction::EnteredWormNest]
            .map(|action| app.world().resource::<QuestJournal>().has_occurred(action)),
        [false, false],
        "checkpoint restoration does not activate unrelated story hooks"
    );
    restored
}

#[derive(Clone)]
struct ExamplePositions {
    arrival: Vec3,
    bed: Vec3,
    stations: Vec<Vec3>,
    light: Vec3,
    polar: Vec3,
    charon: Vec3,
}

fn example_positions(app: &App, pass: &Pass, snapshot: &ExampleSnapshot) -> ExamplePositions {
    let world = app.world();
    let position = |entity| {
        world
            .get::<Transform>(entity)
            .expect("authored fixture has a transform")
            .translation
    };
    let mut stations = snapshot
        .stations
        .iter()
        .map(|entity| position(*entity))
        .collect::<Vec<_>>();
    stations.sort_by(|left, right| left.x.total_cmp(&right.x));
    ExamplePositions {
        arrival: pass.arrival(world),
        bed: position(snapshot.bed),
        stations,
        light: position(snapshot.light),
        polar: snapshot.polar,
        charon: snapshot.charon,
    }
}

fn assert_origin_shift_reentry(
    app: &mut App,
    pass: &Pass,
    previous: &ExampleSnapshot,
    story_before: [bool; 2],
) {
    use crate::{
        content::Areas,
        quest::{QuestAction, QuestJournal},
    };

    let original = example_positions(app, pass, previous);
    pass.leave(app);
    assert_area_unloaded(app, DATA_ONLY_AREA, previous);

    let shift = Vec3::new(13.0, 2.5, -17.0);
    let mut shifted_areas = app.world().resource::<Areas>().clone();
    crate::content::shift_area_origin(&mut shifted_areas, DATA_ONLY_AREA, shift);
    app.world_mut().insert_resource(shifted_areas);
    pass.enter(app);
    assert_landed(
        app,
        DATA_ONLY_AREA,
        original.arrival + shift,
        pass.arrival_yaw,
    );
    let shifted = assert_example_instance(app, DATA_ONLY_AREA);
    let actual = example_positions(app, pass, &shifted);
    assert_eq!(actual.bed, original.bed + shift);
    assert_eq!(
        actual.stations,
        original
            .stations
            .iter()
            .map(|position| *position + shift)
            .collect::<Vec<_>>()
    );
    assert_eq!(actual.light, original.light + shift);
    assert_eq!(actual.polar, original.polar + shift);
    assert_eq!(actual.charon, original.charon + shift);

    let reentry_modes: Vec<bool> = app
        .world()
        .resource::<AreaBuildModes>()
        .0
        .iter()
        .filter_map(|(area, seed_pickups)| (*area == DATA_ONLY_AREA).then_some(*seed_pickups))
        .collect();
    assert_eq!(reentry_modes.last(), Some(&false));
    assert_eq!(
        [QuestAction::EnteredRelay, QuestAction::EnteredWormNest]
            .map(|action| app.world().resource::<QuestJournal>().has_occurred(action)),
        story_before,
        "neither direction of the ordinary transition advances an unrelated story hook"
    );
    pass.leave(app);
    assert_area_unloaded(app, DATA_ONLY_AREA, &shifted);
}

fn assert_example_instance(app: &mut App, area: AreaId) -> ExampleSnapshot {
    use crate::{dialogue::NoticeId, dungeon::PortalMouth, world::AreaInstance};

    let world = app.world_mut();
    let instances: Vec<Entity> = world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .filter_map(|(entity, instance)| (instance.area == area).then_some(entity))
        .collect();
    assert_eq!(instances.len(), 1, "one live build owns the Area");
    let instance = instances[0];
    let bed = assert_example_bed(world, instance);
    let stations = assert_example_stations(world, instance);
    let light_entity = assert_example_point_light(world, area, instance);

    let return_mouth = portal_entity(world, area, DATA_ONLY_RETURN);
    let mouth = world
        .get::<PortalMouth>(return_mouth)
        .expect("authored return mouth is a generic PortalMouth");
    assert_eq!(mouth.notice, NoticeId::PassageObstructed);
    assert!(mouth.gate.is_none());

    assert_instance_sky_and_lights(world, area, "catalog fixture instance");
    ExampleSnapshot {
        instance,
        bed,
        stations,
        light: light_entity,
        return_mouth,
        polar: owned_named_position(world, instance, "Polar night"),
        charon: owned_named_position(world, instance, "Charon"),
    }
}

fn assert_example_bed(world: &mut World, instance: Entity) -> Entity {
    use crate::{save::CheckpointBed, world::AreaMember};

    let beds: Vec<Entity> = world
        .query::<(Entity, &CheckpointBed, &AreaMember)>()
        .iter(world)
        .filter_map(|(entity, bed, member)| {
            (bed.0 == DATA_ONLY_BED && member.0 == instance).then_some(entity)
        })
        .collect();
    assert_eq!(
        beds.len(),
        1,
        "one authored checkpoint bed belongs to the Area"
    );
    beds[0]
}

fn assert_example_stations(world: &mut World, instance: Entity) -> Vec<Entity> {
    use crate::{content::RecipeStation, world::AreaMember};

    let stations: Vec<Entity> = world
        .query::<(Entity, &RecipeStation, &AreaMember, &Collider, &Children)>()
        .iter(world)
        .filter_map(|(entity, _, member, _, _)| (member.0 == instance).then_some(entity))
        .collect();
    assert_eq!(
        stations.len(),
        2,
        "one bench and one pot belong to the Area"
    );
    for station in &stations {
        let children = world
            .get::<Children>(*station)
            .expect("station has visual children");
        assert!(
            !children.is_empty(),
            "station spawned its authored fixture parts"
        );
        for child in children.iter() {
            assert_eq!(
                world.get::<AreaMember>(child),
                Some(&AreaMember(instance)),
                "station child has the same Area owner"
            );
        }
    }
    for kind in [RecipeStation::CraftingStation, RecipeStation::CookingPot] {
        assert_eq!(
            stations
                .iter()
                .filter(|entity| world.get::<RecipeStation>(**entity) == Some(&kind))
                .count(),
            1,
            "one authored site for {kind:?}"
        );
    }
    stations
}

fn assert_example_point_light(world: &mut World, area: AreaId, instance: Entity) -> Entity {
    use crate::content::Areas;

    const LIGHT: &str = "Example camp lantern";
    let lights: Vec<(Entity, PointLight, Vec3)> = world
        .query::<(
            Entity,
            &Name,
            &PointLight,
            &Transform,
            &crate::world::AreaMember,
        )>()
        .iter(world)
        .filter_map(|(entity, name, light, transform, member)| {
            (name.as_str() == LIGHT && member.0 == instance).then_some((
                entity,
                *light,
                transform.translation,
            ))
        })
        .collect();
    assert_eq!(
        lights.len(),
        1,
        "one authored point light belongs to the Area"
    );
    let (entity, light, position) = lights[0];
    let areas = world.resource::<Areas>();
    let definition = areas.expect(area);
    let site = definition
        .point_lights
        .iter()
        .find(|site| site.name.as_deref() == Some(LIGHT))
        .expect("light site is in the Area catalog");
    let profile = areas
        .point_light_profiles
        .iter()
        .find(|profile| profile.id == site.profile)
        .expect("light profile is in the shared catalog");
    assert_eq!(
        position,
        area_point(world, area, Vec3::from_array(site.position_local))
    );
    assert_eq!(
        light.color,
        Color::srgb(profile.srgb[0], profile.srgb[1], profile.srgb[2])
    );
    assert_eq!(light.intensity, site.lumens);
    assert_eq!(light.range, site.range_m);
    assert_eq!(light.radius, profile.radius_m);
    assert_eq!(light.contact_shadows_enabled, profile.contact_shadows);
    entity
}

fn owned_named_position(world: &mut World, instance: Entity, expected: &str) -> Vec3 {
    use crate::world::AreaMember;

    let positions: Vec<Vec3> = world
        .query::<(&Name, &Transform, &AreaMember)>()
        .iter(world)
        .filter_map(|(name, transform, member)| {
            (name.as_str() == expected && member.0 == instance).then_some(transform.translation)
        })
        .collect();
    assert_eq!(positions.len(), 1, "one owned {expected} sky node");
    positions[0]
}

fn assert_area_unloaded(app: &mut App, area: AreaId, snapshot: &ExampleSnapshot) {
    use crate::{
        dungeon::PortalMouth,
        interaction::Nearby,
        world::{AreaInstance, AreaMember},
    };

    let world = app.world_mut();
    assert!(
        world
            .query::<&AreaInstance>()
            .iter(world)
            .all(|instance| instance.area != area),
        "the Area build is unloaded"
    );
    for entity in [
        snapshot.instance,
        snapshot.bed,
        snapshot.light,
        snapshot.return_mouth,
    ]
    .into_iter()
    .chain(snapshot.stations.iter().copied())
    {
        assert!(
            world.get_entity(entity).is_err(),
            "old fixture {entity:?} is gone"
        );
    }
    assert!(
        world
            .query::<&AreaMember>()
            .iter(world)
            .all(|member| member.0 != snapshot.instance),
        "no Area-owned entity survives removal"
    );
    assert!(
        world
            .query::<(&PortalMouth, &AreaMember)>()
            .iter(world)
            .all(|(mouth, _)| mouth.key.as_str() != "authoring_example_return"),
        "no old return target survives"
    );
    assert!(
        world
            .resource::<Nearby>()
            .0
            .is_none_or(|(entity, _)| entity != snapshot.return_mouth
                && !snapshot.stations.contains(&entity)),
        "Nearby does not retain a stale interaction target"
    );
}

fn use_example_stations(app: &mut App, area: AreaId) {
    use crate::{
        content::{Items, RecipeStation, Recipes},
        crafting::{
            ActiveCraftingStation, BRAISED_WORM_RECIPE, CraftAmount, CraftRequest, KnownRecipes,
            METHANE_POUCH_RECIPE,
        },
        headless_harness::place_player,
        interaction::{InteractionTarget, Nearby},
        inventory::Inventory,
        player::PLAYER_GROUND_OFFSET,
    };

    let recipes = app.world().resource::<Recipes>().clone();
    let items = app.world().resource::<Items>().clone();
    for recipe_id in [METHANE_POUCH_RECIPE, BRAISED_WORM_RECIPE] {
        let recipe = recipes
            .get(recipe_id)
            .expect("shipped station recipe")
            .clone();
        app.world_mut()
            .actor_data_mut::<KnownRecipes>()
            .learn(recipe_id);
        for ingredient in &recipe.ingredients {
            assert!(app.world_mut().actor_data_mut::<Inventory>().add(
                ingredient.item,
                ingredient.quantity,
                &items,
            ));
        }
    }

    for (kind, recipe_id) in [
        (RecipeStation::CraftingStation, METHANE_POUCH_RECIPE),
        (RecipeStation::CookingPot, BRAISED_WORM_RECIPE),
    ] {
        let (site, station) = {
            let world = app.world_mut();
            let definition = world.resource::<crate::content::Areas>().expect(area);
            let site = definition
                .stations
                .iter()
                .find(|site| site.kind == kind)
                .expect("the Area authors this station");
            let ground = area_point(world, area, Vec3::from_array(site.ground_local));
            let instance = instance_of(world, area);
            let station = world
                .query::<(Entity, &RecipeStation, &AreaMember)>()
                .iter(world)
                .find_map(|(entity, found, member)| {
                    (*found == kind && member.0 == instance).then_some(entity)
                })
                .expect("the normal Area build spawned this station");
            (ground, station)
        };
        place_player(app, site + Vec3::Y * PLAYER_GROUND_OFFSET + Vec3::Z * 1.3);
        assert_eq!(
            app.world().resource::<Nearby>().0,
            Some((station, InteractionTarget::Craft(kind))),
            "the actual interaction target selects {kind:?}"
        );
        tap_key(app, KeyCode::KeyE, "e");
        step_until(app, 60, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Crafting
        });
        assert_eq!(
            app.world().resource::<ActiveCraftingStation>().0,
            Some(station)
        );
        let recipe = recipes.get(recipe_id).expect("station recipe");
        let before = app
            .world()
            .actor_data::<Inventory>()
            .count(recipe.output.item);
        app.world_mut().trigger(CraftRequest {
            recipe: recipe_id,
            amount: CraftAmount::One,
        });
        app.world_mut().flush();
        assert_eq!(
            app.world()
                .actor_data::<Inventory>()
                .count(recipe.output.item),
            before + recipe.output.quantity,
            "the authored {kind:?} completes a craft"
        );
        tap_key(app, KeyCode::Escape, "");
        step_until(app, 60, |world| {
            *world.resource::<State<GameState>>().get() == GameState::Playing
        });
        assert_eq!(app.world().resource::<ActiveCraftingStation>().0, None);
    }
}
