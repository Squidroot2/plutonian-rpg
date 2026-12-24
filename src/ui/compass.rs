use super::{compass_plane, styled_text};
use crate::{
    GameState,
    camera::{Orbit, orbit_forward},
};
use bevy::prelude::*;

const DIRECTIONS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
const STEP_DEG: i16 = 15;
const SPAN_DEG: f32 = 150.0;
const SILVER: Color = Color::srgb(0.92, 0.95, 0.96);
const STEEL: Color = Color::srgb(0.63, 0.75, 0.8);
const GOLD: Color = Color::srgb(1.0, 0.8, 0.46);

#[derive(Component)]
pub(super) struct Compass;

#[derive(Component)]
pub(super) struct Scale;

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

fn scale_left(yaw: f32) -> f32 {
    let facing = compass_plane(orbit_forward(yaw));
    let bearing = facing.x.atan2(facing.y).to_degrees().rem_euclid(360.0);
    50.0 - bearing * 100.0 / SPAN_DEG
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
