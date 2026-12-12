use crate::{
    GameState, dialogue::Dialogue, interaction::InteractionSystems, player::Player,
    ui::menu_ui::PlayerMenu,
};
use avian3d::prelude::*;
use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    post_process::bloom::Bloom,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

const MIN_PITCH_RAD: f32 = -0.15;
const VALLEY_MIN_PITCH_RAD: f32 = -1.5;
const MAX_PITCH_RAD: f32 = 1.15;

pub struct FollowCameraPlugin;
#[derive(Resource)]
pub struct Orbit {
    pub yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) distance: f32,
}
impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: 0.22,
            distance: 5.5,
        }
    }
}
#[derive(Component)]
pub struct FollowCamera;

/// Horizontal direction the orbit camera faces at this yaw.
pub(crate) fn orbit_forward(yaw: f32) -> Vec3 {
    let (sin, cos) = yaw.sin_cos();
    Vec3::new(-sin, 0.0, -cos)
}

impl Plugin for FollowCameraPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "smoke")]
        let cursor = cursor.run_if(not(resource_exists::<crate::smoke::IgnoreDesktopInput>));

        app.init_resource::<Orbit>()
            .add_systems(Startup, setup)
            .add_systems(
                PreUpdate,
                look.after(crate::ui::pause)
                    .run_if(crate::world::transfer::input_unlocked)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Update, cursor.after(InteractionSystems))
            .add_systems(
                PostUpdate,
                follow.before(TransformSystems::Propagate).run_if(
                    |state: Res<State<GameState>>,
                     transfer: Option<Res<crate::world::transfer::Transfer>>| {
                        *state.get() == GameState::Playing
                            || transfer.is_some_and(|transfer| transfer.revealing())
                    },
                ),
            );
    }
}
fn setup(mut commands: Commands) {
    commands.spawn((
        FollowCamera,
        bevy::audio::SpatialListener::default(),
        world_camera(),
        Transform::from_xyz(0.0, 2.5, 10.5).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

pub(crate) fn world_camera() -> (Camera3d, Bloom, DistanceFog) {
    (
        Camera3d::default(),
        Bloom {
            intensity: 0.085,
            ..Bloom::NATURAL
        },
        DistanceFog {
            color: Color::srgb(0.092, 0.078, 0.126),
            falloff: FogFalloff::Linear {
                start: 14.0,
                end: 142.0,
            },
            ..default()
        },
    )
}
fn look(
    player: Query<(&Player, &Transform)>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    dialogue: Res<Dialogue>,
    keys: Res<ButtonInput<KeyCode>>,
    mut orbit: ResMut<Orbit>,
    log: Option<Res<PlayerMenu>>,
) {
    if dialogue.is_open()
        || log.is_some_and(|log| log.is_open())
        || keys.just_pressed(KeyCode::Escape)
    {
        return;
    }
    orbit.yaw -= motion.delta.x * 0.003;
    let in_valley = player.single().is_ok_and(|(player, pose)| {
        player.area == crate::world::Area::Surface && crate::crossing::in_valley(pose.translation)
    });
    orbit.pitch = adjusted_pitch(orbit.pitch, motion.delta.y * 0.003, in_valley);
    orbit.distance = (orbit.distance - scroll.delta.y * 0.4).clamp(2.0, 8.0);
}

/// Leaving the valley limits further upward input without moving the view.
/// As the player looks down, the usual limit takes over again.
fn adjusted_pitch(current: f32, delta: f32, in_valley: bool) -> f32 {
    let minimum = if in_valley {
        VALLEY_MIN_PITCH_RAD
    } else {
        MIN_PITCH_RAD.min(current)
    };
    (current + delta).clamp(minimum, MAX_PITCH_RAD)
}

fn cursor(
    state: Res<State<GameState>>,
    dialogue: Res<Dialogue>,
    mut windows: Query<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    log: Option<Res<PlayerMenu>>,
) {
    for (window, mut options) in &mut windows {
        let grab = *state.get() == GameState::Playing
            && !dialogue.is_open()
            && window.focused
            && !log.as_ref().is_some_and(|log| log.is_open());
        let mode = if grab {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        if options.grab_mode != mode {
            options.grab_mode = mode;
        }
        options.visible = !grab;
    }
}
pub(crate) fn follow(
    orbit: Res<Orbit>,
    spatial: SpatialQuery,
    player: Query<(Entity, &Transform, Has<crate::ranged::Aiming>), With<Player>>,
    mut camera: Query<(&mut Transform, &mut Projection), (With<FollowCamera>, Without<Player>)>,
    mut base_fov: Local<Option<f32>>,
) {
    let Ok((entity, player, aiming)) = player.single() else {
        return;
    };
    let Ok((mut camera, mut projection)) = camera.single_mut() else {
        return;
    };
    let right = Vec3::new(orbit.yaw.cos(), 0.0, -orbit.yaw.sin());
    let pivot = player.translation
        + Vec3::Y * 0.65
        + if aiming {
            right * crate::ranged::AIM_SHOULDER_OFFSET_M
        } else {
            Vec3::ZERO
        };
    let distance = if aiming {
        crate::ranged::AIM_CAMERA_DISTANCE_M
    } else {
        orbit.distance
    };
    let offset = Vec3::Y * orbit.pitch.sin() - orbit_forward(orbit.yaw) * orbit.pitch.cos();
    let direction = Dir3::new(offset)
        .expect("finite orbit yaw and pitch must produce a nonzero camera direction");
    let hit = spatial.cast_shape(
        &Collider::sphere(0.18),
        pivot,
        Quat::IDENTITY,
        direction,
        &ShapeCastConfig::from_max_distance(distance),
        &SpatialQueryFilter::from_excluded_entities([entity]),
    );
    let distance = hit.map_or(distance, |h| (h.distance - 0.1).clamp(0.25, distance));
    *camera = Transform::from_translation(pivot + offset * distance).looking_at(pivot, Vec3::Y);
    if let Projection::Perspective(perspective) = projection.as_mut() {
        if aiming {
            let base = *base_fov.get_or_insert(perspective.fov);
            let squeezed = (base - crate::ranged::AIM_FOV_SQUEEZE_DEGREES.to_radians())
                .max(10.0f32.to_radians());
            if perspective.fov != squeezed {
                perspective.fov = squeezed;
            }
        } else if let Some(base) = base_fov.take() {
            perspective.fov = base;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_the_valley_preserves_the_view_until_the_player_looks_down() {
        let high = adjusted_pitch(0.0, -std::f32::consts::PI, true);
        assert!(high < MIN_PITCH_RAD);
        assert_eq!(adjusted_pitch(high, 0.0, false), high);
        assert_eq!(adjusted_pitch(high, -0.1, false), high);
        let midway = (MIN_PITCH_RAD + high) / 2.0;
        let lower = adjusted_pitch(high, midway - high, false);
        assert!(lower > high && lower < MIN_PITCH_RAD);
        assert_eq!(adjusted_pitch(lower, -0.1, false), lower);
        let level = adjusted_pitch(lower, -lower, false);
        assert_eq!(adjusted_pitch(level, high, false), MIN_PITCH_RAD);
    }
}
