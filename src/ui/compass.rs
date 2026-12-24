use super::{compass_plane, map_ui::PIN, styled_text};
use crate::{
    GameState,
    camera::{Orbit, orbit_forward},
    content::{LocationId, Locations},
    experience::DiscoveredLocations,
    player::Player,
    world::WorldLayout,
};
use bevy::prelude::*;
use std::collections::BTreeMap;

const DIRECTIONS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
const STEP_DEG: i16 = 15;
const SPAN_DEG: f32 = 150.0;
const PIN_SIZE_PX: f32 = 6.0;
const PIN_BOTTOM_PX: f32 = 1.0;
const SILVER: Color = Color::srgb(0.92, 0.95, 0.96);
const STEEL: Color = Color::srgb(0.63, 0.75, 0.8);
const GOLD: Color = Color::srgb(1.0, 0.8, 0.46);

#[derive(Component)]
pub(super) struct Compass;

#[derive(Component)]
pub(super) struct Scale;

/// A discovered location shown on the strip; exists only while its bearing is on the visible arc.
#[derive(Component)]
pub(crate) struct CompassPin(pub(crate) LocationId);

pub(super) fn spawn(hud: &mut ChildSpawnerCommands) {
    hud.spawn((
        Compass,
        Node {
            width: percent(40),
            max_width: px(480),
            height: px(26),
            border: UiRect::vertical(px(1)),
            overflow: Overflow::clip(),
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.018, 0.035, 0.055, 0.65)),
        BorderColor::all(STEEL),
        Visibility::Hidden,
        Pickable::IGNORE,
    ))
    .with_children(|strip| {
        strip
            .spawn((
                Scale,
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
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
        for (top, bottom) in [(px(-5), Val::Auto), (Val::Auto, px(-5))] {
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
    mut compass: Query<&mut Visibility, With<Compass>>,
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

/// Reconcile the pins with the live discovery set.
///
/// Only discovered locations in the player's Area reach layout,
/// so an undiscovered location leaves no trace on the HUD.
/// The smoke arena has no campaign locations, so it gets no pins.
/// Pins join the strip as its last children, drawing over the marks and pointers.
pub(super) fn refresh_pins(
    orbit: Res<Orbit>,
    layout: Res<WorldLayout>,
    locations: Option<Res<Locations>>,
    player: Query<(&Player, &Transform, &DiscoveredLocations)>,
    compass: Query<Entity, With<Compass>>,
    mut pins: Query<(Entity, &CompassPin, &mut Node)>,
    mut commands: Commands,
) {
    let Ok(compass) = compass.single() else {
        return;
    };
    let mut wanted = BTreeMap::new();
    if *layout != WorldLayout::SmokeArena
        && let (Some(locations), Ok((player, pose, discovered))) = (locations, player.single())
    {
        wanted.extend(
            locations
                .locations
                .iter()
                .filter(|location| {
                    location.area == player.area && discovered.0.contains(&location.id)
                })
                .filter_map(|location| {
                    let offset = Vec3::from_array(location.position) - pose.translation;
                    Some((location.id, pin_left(orbit.yaw, offset)?))
                }),
        );
    }
    for (entity, pin, mut node) in &mut pins {
        if let Some(position) = wanted.remove(&pin.0) {
            let left = percent(position);
            if node.left != left {
                node.left = left;
            }
        } else {
            commands.entity(entity).despawn();
        }
    }
    for (id, left) in wanted {
        commands.entity(compass).with_child((
            CompassPin(id),
            Node {
                position_type: PositionType::Absolute,
                left: percent(left),
                bottom: px(PIN_BOTTOM_PX),
                margin: UiRect::left(px(-PIN_SIZE_PX / 2.0)),
                width: px(PIN_SIZE_PX),
                height: px(PIN_SIZE_PX),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(PIN),
            Pickable::IGNORE,
        ));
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

/// Strip position, in percent from the left, of a target `offset` from the player.
///
/// `None` when the target is off the visible arc,
/// or has no bearing because it is at zero horizontal distance.
fn pin_left(yaw: f32, offset: Vec3) -> Option<f32> {
    compass_plane(offset).try_normalize()?;
    let turn =
        (bearing_deg(offset) - bearing_deg(orbit_forward(yaw)) + 180.0).rem_euclid(360.0) - 180.0;
    (turn.abs() <= SPAN_DEG / 2.0).then(|| 50.0 + turn * 100.0 / SPAN_DEG)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Area;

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
            let left = pin_left(-facing.to_radians(), toward(target));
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
        assert_eq!(pin_left(0.0, Vec3::Y * 10.0), None);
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
        let locations: Locations =
            ron::from_str(include_str!("../../data/locations/catalog.location.ron"))
                .expect("shipped locations parse");
        let surface = locations
            .locations
            .iter()
            .find(|location| location.area == Area::Surface)
            .expect("a surface location")
            .clone();
        let interior = locations
            .locations
            .iter()
            .find(|location| location.area == Area::OldRelay)
            .expect("an interior location")
            .clone();
        let discovered = DiscoveredLocations([surface.id, interior.id].into());
        let target = Vec3::from_array(surface.position);
        let mut app = App::new();
        app.insert_resource(locations)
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
            .area = Area::OldRelay;
        place(&mut app, Vec3::from_array(interior.position) + toward(0.));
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
}
