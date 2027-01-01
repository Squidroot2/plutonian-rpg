use super::{HUD_TEXT_BACKING, compass_plane, map_ui::PIN, styled_text};
use bevy::prelude::*;
use plutonian_game::{
    GameState,
    camera::{Orbit, orbit_forward},
    content::{Areas, LocationDefinition, LocationId, LocationKind, Locations},
    experience::DiscoveredLocations,
    player::Player,
    world::WorldLayout,
};
use std::cmp::Ordering;

const DIRECTIONS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
const STEP_DEG: i16 = 15;
const SPAN_DEG: f32 = 150.0;
const STRIP_HEIGHT_PX: f32 = 44.0;
/// Band below the direction marks that keeps pins from covering the heading.
const PIN_ROW_HEIGHT_PX: f32 = 18.0;
const PIN_SIZE_PX: f32 = 12.0;
const PIN_BOTTOM_PX: f32 = 6.0;
/// Pins shrink from the near scale to the far scale between these horizontal distances.
const PIN_NEAR_M: f32 = 20.0;
const PIN_FAR_M: f32 = 250.0;
const PIN_NEAR_SCALE: f32 = 1.2;
const PIN_FAR_SCALE: f32 = 0.85;
/// A pin is named while its bearing is this close to the pointer.
const FOCUS_TOLERANCE_DEG: f32 = 5.0;
/// Width of the angular bins focus ranks bearings by;
/// bearings in the same bin count as level, so distance decides between them.
/// Fixed bins, unlike a pairwise tolerance, keep the order total.
const BEARING_TIE_DEG: f32 = 0.5;
const FOCUS_NAME_SIZE_PX: f32 = 14.0;
/// Top offset for HUD panels beside the compass:
/// clears the region label, the strip and the focused name,
/// which narrow windows would otherwise run into.
pub(super) const BELOW_COMPASS_TOP_PX: f32 = 104.0;
const SILVER: Color = Color::srgb(0.92, 0.95, 0.96);
const STEEL: Color = Color::srgb(0.63, 0.75, 0.8);
const GOLD: Color = Color::srgb(1.0, 0.8, 0.46);

/// The strip together with the focused place's name; hidden outside play.
#[derive(Component)]
pub(super) struct CompassRoot;

#[derive(Component)]
pub(super) struct Compass;

/// The name of the focused pin, below the strip.
#[derive(Component)]
pub(crate) struct CompassFocusName;

#[derive(Component)]
pub(super) struct Scale;

/// A discovered location shown on the strip; exists only while its bearing is on the visible arc.
#[derive(Component)]
pub struct CompassPin(pub LocationId);

pub(super) fn spawn(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        CompassRoot,
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(4),
            ..default()
        },
        Visibility::Hidden,
        Pickable::IGNORE,
    ))
    .with_children(|root| {
        spawn_strip(root);
        root.spawn((
            CompassFocusName,
            Text::default(),
            styled_text(FOCUS_NAME_SIZE_PX, SILVER),
            Node {
                padding: UiRect::axes(px(8), px(1)),
                border_radius: BorderRadius::all(px(3)),
                ..default()
            },
            BackgroundColor(HUD_TEXT_BACKING),
            Visibility::Hidden,
            Pickable::IGNORE,
        ));
    });
}

fn spawn_strip(root: &mut ChildSpawnerCommands) {
    root.spawn((
        Compass,
        Node {
            width: percent(40),
            max_width: px(480),
            height: px(STRIP_HEIGHT_PX),
            border: UiRect::vertical(px(1)),
            overflow: Overflow::clip(),
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.018, 0.035, 0.055, 0.65)),
        BorderColor::all(STEEL),
        Pickable::IGNORE,
    ))
    .with_children(|strip| {
        strip
            .spawn((
                Scale,
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    top: px(0),
                    bottom: px(PIN_ROW_HEIGHT_PX),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|scale| {
                // Overdraw both sides of north so wrapping the strip is seamless.
                for degrees in (-90_i16..=450).step_by(STEP_DEG.unsigned_abs().into()) {
                    spawn_mark(scale, degrees);
                }
            });
        for (top, bottom) in [(px(-5), Val::Auto), (Val::Auto, px(-8))] {
            strip.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    width: px(10),
                    height: px(10),
                    top,
                    bottom,
                    ..default()
                },
                UiTransform::from_rotation(Rot2::degrees(45.0)),
                BackgroundColor(GOLD),
                Pickable::IGNORE,
            ));
        }
    });
}

fn spawn_mark(scale: &mut ChildSpawnerCommands, degrees: i16) {
    let mut mark = scale.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: percent(f32::from(degrees) * 100.0 / SPAN_DEG),
            width: px(0),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        Pickable::IGNORE,
    ));
    mark.with_children(|anchor| {
        if degrees % 45 == 0 {
            let index = usize::from(degrees.rem_euclid(360).unsigned_abs() / 45);
            let (size, color) = if degrees % 90 == 0 {
                (17.0, SILVER)
            } else {
                (12.0, STEEL)
            };
            anchor.spawn((
                Text::new(DIRECTIONS[index]),
                styled_text(size, color),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                Pickable::IGNORE,
            ));
        } else {
            anchor.spawn((
                Node {
                    width: px(1),
                    height: px(6),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(STEEL),
                Pickable::IGNORE,
            ));
        }
    });
}

pub(super) fn refresh(
    state: Res<State<GameState>>,
    orbit: Res<Orbit>,
    mut compass: Query<&mut Visibility, With<CompassRoot>>,
    mut scale: Query<&mut Node, With<Scale>>,
) {
    let Ok(mut visibility) = compass.single_mut() else {
        return;
    };
    let visible = matches!(
        state.get(),
        GameState::Playing
            | GameState::Transferring
            | GameState::Paused
            | GameState::Looting
            | GameState::Storage
            | GameState::Trading
            | GameState::Crafting
    );
    visibility.set_if_neq(if visible {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !visible {
        return;
    }
    if let Ok(mut node) = scale.single_mut() {
        let left = percent(scale_left(orbit.yaw));
        if node.left != left {
            node.left = left;
        }
    }
}

/// A discovered location on the visible arc, as seen from the player.
pub(super) struct Sighting {
    id: LocationId,
    /// Position in [`Locations::locations`], valid for the frame that built it.
    index: usize,
    bearing: Bearing,
    /// Whether a pin entity for it already exists.
    pinned: bool,
}

/// Where a target lies relative to the camera.
#[derive(Clone, Copy, Debug)]
struct Bearing {
    /// Clockwise angle from the pointer.
    turn_deg: f32,
    distance_m: f32,
}

/// Pin placement and drawing order for one frame.
struct PinLayout {
    kind: LocationKind,
    left: Val,
    transform: UiTransform,
    order: ZIndex,
}

/// Reconcile the pins and the focused name with the live discovery set.
///
/// Only discovered locations in the player's Area reach layout and focus,
/// so an undiscovered location leaves no trace on the HUD.
/// The smoke arena has no campaign locations, so it gets no pins.
/// Pins join the strip as its last children, drawing over the marks and pointers,
/// and overlapping pins stack in focus priority.
pub(super) fn refresh_pins(
    orbit: Res<Orbit>,
    layout: Res<WorldLayout>,
    locations: Option<Res<Locations>>,
    areas: Option<Res<Areas>>,
    player: Query<(&Player, &Transform, &DiscoveredLocations)>,
    compass: Query<Entity, With<Compass>>,
    mut pins: Query<(
        Entity,
        &CompassPin,
        &mut Node,
        &mut UiTransform,
        &mut ZIndex,
    )>,
    mut name: Query<(&mut Text, &mut Visibility), With<CompassFocusName>>,
    mut commands: Commands,
    // Reused between frames to keep the frame path free of allocations.
    mut sightings: Local<Vec<Sighting>>,
) {
    let Ok(compass) = compass.single() else {
        return;
    };
    sightings.clear();
    let locations = locations
        .as_deref()
        .map_or(&[][..], |catalog| catalog.locations.as_slice());
    if *layout != WorldLayout::SmokeArena
        && let Some(areas) = areas.as_deref()
        && let Ok((player, pose, discovered)) = player.single()
    {
        sightings.extend(
            locations
                .iter()
                .enumerate()
                .filter(|(_, location)| {
                    location.area == player.area && discovered.0.contains(&location.id)
                })
                .filter_map(|(index, location)| {
                    let center = location.position_world(areas).ok()?;
                    let offset = Vec3::from_array(center) - pose.translation;
                    Some(Sighting {
                        id: location.id,
                        index,
                        bearing: bearing_to(orbit.yaw, offset)?,
                        pinned: false,
                    })
                }),
        );
    }
    // IDs are unique, so an unstable sort is deterministic and needs no scratch space.
    sightings.sort_unstable_by(focus_order);
    if let Ok((mut text, mut visibility)) = name.single_mut() {
        let focused = sightings
            .first()
            .filter(|sighting| sighting.bearing.turn_deg.abs() <= FOCUS_TOLERANCE_DEG);
        let wanted = focused.map_or("", |sighting| locations[sighting.index].name.as_str());
        if text.0 != wanted {
            wanted.clone_into(&mut text.0);
        }
        visibility.set_if_neq(if focused.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (entity, pin, mut node, mut transform, mut order) in &mut pins {
        let Some(rank) = sightings.iter().position(|sighting| sighting.id == pin.0) else {
            commands.entity(entity).despawn();
            continue;
        };
        let layout = pin_layout(&sightings, rank, locations);
        sightings[rank].pinned = true;
        if node.left != layout.left {
            node.left = layout.left;
        }
        transform.set_if_neq(layout.transform);
        order.set_if_neq(layout.order);
    }
    for (rank, sighting) in sightings.iter().enumerate() {
        if sighting.pinned {
            continue;
        }
        let layout = pin_layout(&sightings, rank, locations);
        commands
            .entity(compass)
            .with_children(|strip| spawn_pin(strip, sighting.id, &layout));
    }
}

/// Layout of the sighting at `rank` in focus order; the winner stacks on top.
fn pin_layout(sightings: &[Sighting], rank: usize, locations: &[LocationDefinition]) -> PinLayout {
    let sighting = &sightings[rank];
    let order = i32::try_from(sightings.len() - rank).expect("pins fit in the location catalog");
    PinLayout {
        kind: locations[sighting.index].kind,
        left: percent(strip_left(sighting.bearing.turn_deg)),
        transform: UiTransform::from_scale(Vec2::splat(pin_scale(sighting.bearing.distance_m))),
        order: ZIndex(order),
    }
}

/// Closest bearing to the pointer first, then the nearer place, then the location ID.
fn focus_order(a: &Sighting, b: &Sighting) -> Ordering {
    let step = |sighting: &Sighting| (sighting.bearing.turn_deg.abs() / BEARING_TIE_DEG).round();
    step(a)
        .total_cmp(&step(b))
        .then_with(|| a.bearing.distance_m.total_cmp(&b.bearing.distance_m))
        .then_with(|| a.id.cmp(&b.id))
}

fn pin_scale(distance_m: f32) -> f32 {
    let far = ((distance_m - PIN_NEAR_M) / (PIN_FAR_M - PIN_NEAR_M)).clamp(0.0, 1.0);
    PIN_NEAR_SCALE.lerp(PIN_FAR_SCALE, far)
}

fn spawn_pin(strip: &mut ChildSpawnerCommands, id: LocationId, layout: &PinLayout) {
    strip
        .spawn((
            CompassPin(id),
            Node {
                position_type: PositionType::Absolute,
                left: layout.left,
                bottom: px(PIN_BOTTOM_PX),
                margin: UiRect::left(px(-PIN_SIZE_PX / 2.0)),
                width: px(PIN_SIZE_PX),
                height: px(PIN_SIZE_PX),
                ..default()
            },
            layout.transform,
            layout.order,
            Pickable::IGNORE,
        ))
        .with_children(|pin| spawn_silhouette(pin, layout.kind));
}

/// Draw a kind's silhouette inside a `PIN_SIZE_PX` square.
fn spawn_silhouette(pin: &mut ChildSpawnerCommands, kind: LocationKind) {
    let block = |left: f32, top: f32, width: f32, height: f32| Node {
        position_type: PositionType::Absolute,
        left: px(left),
        top: px(top),
        width: px(width),
        height: px(height),
        ..default()
    };
    let solid = |pin: &mut ChildSpawnerCommands, node: Node| {
        pin.spawn((node, BackgroundColor(PIN), Pickable::IGNORE));
    };
    let outline = |pin: &mut ChildSpawnerCommands, node: Node, turn: Rot2| {
        pin.spawn((
            node,
            BorderColor::all(PIN),
            UiTransform::from_rotation(turn),
            Pickable::IGNORE,
        ));
    };
    match kind {
        // A house: a gabled roof over a block.
        LocationKind::Settlement => {
            pin.spawn((
                block(2.5, 2.5, 7.0, 7.0),
                UiTransform::from_rotation(Rot2::degrees(45.0)),
                BackgroundColor(PIN),
                Pickable::IGNORE,
            ));
            solid(pin, block(2.0, 6.0, 8.0, 6.0));
        }
        // A radio mast.
        LocationKind::Facility => {
            solid(pin, block(5.0, 0.0, 2.0, 12.0));
            solid(pin, block(1.0, 2.0, 10.0, 2.0));
            solid(pin, block(2.0, 10.0, 8.0, 2.0));
        }
        // An open-bottomed arch.
        LocationKind::Cave => outline(
            pin,
            Node {
                border: UiRect::new(px(3), px(3), px(3), px(0)),
                border_radius: BorderRadius::top(px(6)),
                ..block(0.0, 1.0, 12.0, 11.0)
            },
            Rot2::IDENTITY,
        ),
        // A hollow ring.
        LocationKind::Nest => outline(
            pin,
            Node {
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::MAX,
                ..block(1.0, 1.0, 10.0, 10.0)
            },
            Rot2::IDENTITY,
        ),
        // A peak: the top corner of a turned square.
        LocationKind::Vista => outline(
            pin,
            Node {
                border: UiRect::new(px(3), px(0), px(3), px(0)),
                ..block(1.5, 3.5, 9.0, 9.0)
            },
            Rot2::degrees(45.0),
        ),
    }
}

/// Clockwise angle from north of a horizontal vector, in degrees.
fn bearing_deg(vector: Vec3) -> f32 {
    let plane = compass_plane(vector);
    plane.x.atan2(plane.y).to_degrees().rem_euclid(360.0)
}

fn scale_left(yaw: f32) -> f32 {
    50.0 - bearing_deg(orbit_forward(yaw)) * 100.0 / SPAN_DEG
}

/// Strip position, in percent from the left, of a bearing `turn_deg` from the pointer.
fn strip_left(turn_deg: f32) -> f32 {
    50.0 + turn_deg * 100.0 / SPAN_DEG
}

/// Bearing of a target `offset` from the player.
///
/// `None` when the target is off the visible arc,
/// or has no bearing because it is at zero horizontal distance.
fn bearing_to(yaw: f32, offset: Vec3) -> Option<Bearing> {
    let plane = compass_plane(offset);
    plane.try_normalize()?;
    let turn_deg =
        (bearing_deg(offset) - bearing_deg(orbit_forward(yaw)) + 180.0).rem_euclid(360.0) - 180.0;
    (turn_deg.abs() <= SPAN_DEG / 2.0).then(|| Bearing {
        turn_deg,
        distance_m: plane.length(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::content::{shift_area_origin, test_areas};
    use plutonian_game::world::AreaId;

    #[test]
    fn camera_facing_centers_the_matching_mark_across_north() {
        for (yaw, mark) in [
            (0_f32, 0.),
            (90., 270.),
            (-45., 45.),
            (180., 180.),
            (360.2, 359.8),
            (-0.2, 0.2),
        ] {
            let position = scale_left(yaw.to_radians()) + mark * 100.0 / SPAN_DEG;
            assert!((position - 50.).abs() < 0.001);
        }
    }

    /// An offset toward the compass bearing `degrees`, 10 m away.
    fn toward(degrees: f32) -> Vec3 {
        orbit_forward(-degrees.to_radians()) * 10.0
    }

    #[test]
    fn pins_follow_bearing_across_north_and_clip_behind_the_camera() {
        for (facing, target, turn) in [
            (0_f32, 0_f32, Some(0.0_f32)),
            (350., 10., Some(20.)),
            (10., 350., Some(-20.)),
            (90., 20., Some(-70.)),
            (90., 160., Some(70.)),
            (0., 80., None),
            (0., 180., None),
            (0., 280., None),
        ] {
            // Camera yaw turns counterclockwise, opposite to compass bearings.
            let left = bearing_to(-facing.to_radians(), toward(target))
                .map(|bearing| strip_left(bearing.turn_deg));
            match turn {
                Some(turn) => {
                    let expected = 50. + turn * 100. / SPAN_DEG;
                    assert!(
                        left.is_some_and(|left| (left - expected).abs() < 0.001),
                        "facing {facing}, target {target}: {left:?}"
                    );
                }
                None => assert_eq!(left, None, "facing {facing}, target {target}"),
            }
        }
        // Height alone gives no bearing.
        assert!(bearing_to(0.0, Vec3::Y * 10.0).is_none());
    }

    fn pins(app: &mut App) -> Vec<(LocationId, Val)> {
        let world = app.world_mut();
        let mut query = world.query::<(&CompassPin, &Node)>();
        let mut pins: Vec<_> = query
            .iter(world)
            .map(|(pin, node)| (pin.0, node.left))
            .collect();
        pins.sort_unstable_by_key(|(id, _)| *id);
        pins
    }

    #[test]
    fn pins_track_movement_rotation_and_area_transitions() {
        let locations = plutonian_game::content::test_locations().clone();
        let surface = locations
            .locations
            .iter()
            .find(|location| location.area == AreaId::NivalisBasin)
            .expect("a surface location")
            .clone();
        let interior = locations
            .locations
            .iter()
            .find(|location| location.area == AreaId::OldRelay)
            .expect("an interior location")
            .clone();
        let discovered = DiscoveredLocations([surface.id, interior.id].into());
        let mut areas = test_areas();
        let shift = Vec3::new(500.0, 20.0, -300.0);
        shift_area_origin(&mut areas, AreaId::NivalisBasin, shift);
        shift_area_origin(&mut areas, AreaId::OldRelay, -shift);
        let center = |location: &LocationDefinition| {
            Vec3::from_array(location.position_world(&areas).expect("center"))
        };
        let target = center(&surface);
        let interior_target = center(&interior);
        let mut app = App::new();
        app.insert_resource(locations)
            .insert_resource(areas)
            .insert_resource(WorldLayout::Campaign)
            .insert_resource(Orbit {
                yaw: 0.0,
                ..default()
            })
            .add_systems(Update, refresh_pins);
        app.world_mut().spawn(Compass);
        // Start due south of the surface target, facing north at it.
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Transform::from_translation(target - toward(0.)),
                discovered,
            ))
            .id();
        app.update();
        let ahead = vec![(surface.id, percent(50))];
        assert_eq!(pins(&mut app), ahead);

        // Walking past the target puts it behind the camera.
        let place = |app: &mut App, position: Vec3| {
            app.world_mut()
                .get_mut::<Transform>(player)
                .expect("player transform")
                .translation = position;
            app.update();
        };
        place(&mut app, target + toward(0.));
        assert_eq!(pins(&mut app), []);
        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        app.update();
        assert_eq!(pins(&mut app).len(), 1);

        app.world_mut()
            .get_mut::<Player>(player)
            .expect("player")
            .area = AreaId::OldRelay;
        place(&mut app, interior_target + toward(0.));
        assert_eq!(
            pins(&mut app)
                .into_iter()
                .map(|(id, _)| id)
                .collect::<Vec<_>>(),
            [interior.id]
        );

        app.insert_resource(WorldLayout::SmokeArena);
        app.update();
        assert_eq!(pins(&mut app), []);
    }

    fn focus_name(app: &mut App) -> Option<String> {
        let world = app.world_mut();
        let (text, visibility) = world
            .query_filtered::<(&Text, &Visibility), With<CompassFocusName>>()
            .single(world)
            .expect("focus name");
        (*visibility != Visibility::Hidden).then(|| text.0.clone())
    }

    #[test]
    fn focus_prefers_bearing_then_distance_then_id_among_discovered_pins() {
        let mut locations = plutonian_game::content::test_locations().clone();
        let template = locations.locations[0].clone();
        // Name, compass bearing, and distance from the player at the origin.
        // "hidden" sits dead ahead and nearest, but is never discovered.
        let places = [
            ("hidden", 0.0_f32, 1.0_f32),
            ("far", 0.0, 3.0),
            ("near", 0.0, 2.0),
            ("aside", 8.0, 1.5),
            ("twin_b", 90.0, 2.0),
            ("twin_a", 90.0, 2.0),
        ];
        locations.locations = places
            .map(|(id, degrees, tens_of_m)| {
                let mut place = template.clone();
                place.id = LocationId::new(id);
                id.clone_into(&mut place.name);
                place.position_local = (toward(degrees) * tens_of_m).to_array();
                place
            })
            .to_vec();
        let discovered = DiscoveredLocations(
            places[1..]
                .iter()
                .map(|(id, ..)| LocationId::new(id))
                .collect(),
        );
        // Translate the places and the player together.
        let shift = Vec3::new(500.0, 20.0, -300.0);
        let mut areas = test_areas();
        shift_area_origin(&mut areas, template.area, shift);
        let mut app = App::new();
        app.insert_resource(locations)
            .insert_resource(areas)
            .insert_resource(WorldLayout::Campaign)
            .insert_resource(Orbit {
                yaw: 0.0,
                ..default()
            })
            .add_systems(Update, refresh_pins);
        app.world_mut().spawn(Compass);
        app.world_mut()
            .spawn((CompassFocusName, Text::default(), Visibility::Hidden));
        app.world_mut().spawn((
            Player::default(),
            Transform::from_translation(shift),
            discovered,
        ));
        for (facing, winner) in [
            (0.0_f32, Some("near")),
            (3.0, Some("near")),
            (5.0, Some("aside")),
            (12.0, Some("aside")),
            (30.0, None),
            (90.0, Some("twin_a")),
            (0.0, Some("near")),
            (180.0, None),
        ] {
            app.world_mut().resource_mut::<Orbit>().yaw = -facing.to_radians();
            app.update();
            assert_eq!(focus_name(&mut app).as_deref(), winner, "facing {facing}");
        }

        app.world_mut().resource_mut::<Orbit>().yaw = 0.0;
        app.update();
        let world = app.world_mut();
        let top = world
            .query::<(&CompassPin, &ZIndex)>()
            .iter(world)
            .max_by_key(|(_, order)| order.0)
            .map(|(pin, _)| pin.0);
        assert_eq!(top, Some(LocationId::new("near")));
    }
}
