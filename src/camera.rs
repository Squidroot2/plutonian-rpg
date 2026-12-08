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
                Update,
                sync_bloom_for_state.run_if(resource_exists::<State<crate::GameState>>),
            )
            .add_systems(
                PreUpdate,
                look.after(crate::ui::pause)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Update, cursor.after(InteractionSystems))
            .add_systems(
                PostUpdate,
                follow
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}
fn setup(mut commands: Commands) {
    commands.spawn((
        FollowCamera,
        world_camera(),
        Transform::from_xyz(0.0, 2.5, 10.5).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

const WORLD_BLOOM_INTENSITY: f32 = 0.12;

fn sync_bloom_for_state(
    state: Res<State<crate::GameState>>,
    mut blooms: ParamSet<(Query<&mut Bloom>, Query<&mut Bloom, Added<Bloom>>)>,
) {
    let target = match state.get() {
        crate::GameState::Boot
        | crate::GameState::Title
        | crate::GameState::Loading
        | crate::GameState::Failed => 0.0,
        _ => WORLD_BLOOM_INTENSITY,
    };
    if state.is_changed() {
        for mut bloom in &mut blooms.p0() {
            bloom.intensity = target;
        }
    } else {
        for mut bloom in &mut blooms.p1() {
            bloom.intensity = target;
        }
    }
}

pub(crate) fn world_camera() -> (Camera3d, Bloom, DistanceFog) {
    (
        Camera3d::default(),
        Bloom {
            intensity: WORLD_BLOOM_INTENSITY,
            max_mip_dimension: 256,
            ..Bloom::NATURAL
        },
        DistanceFog {
            color: Color::srgb(0.025, 0.055, 0.085),
            falloff: FogFalloff::Linear {
                start: 35.0,
                end: 160.0,
            },
            ..default()
        },
    )
}
fn look(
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
    orbit.pitch = (orbit.pitch + motion.delta.y * 0.003).clamp(-0.15, 1.15);
    orbit.distance = (orbit.distance - scroll.delta.y * 0.4).clamp(2.0, 8.0);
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
