use super::conversation::{self, ConversationFraming};
use crate::{
    GameState,
    config::{self, AntiAliasing, BloomQuality},
    dialogue::Dialogue,
    interaction::InteractionSystems,
    player::Player,
    player_menu::PlayerMenu,
};
use avian3d::prelude::*;
use bevy::{
    anti_alias::{
        smaa::{Smaa, SmaaPreset},
        taa::TemporalAntiAliasing,
    },
    core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass},
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    pbr::{
        ContactShadows, ScreenSpaceAmbientOcclusion, ScreenSpaceAmbientOcclusionQualityLevel,
        ScreenSpaceReflections,
    },
    post_process::bloom::Bloom,
    prelude::*,
    render::{
        RenderApp,
        camera::{MipBias, TemporalJitter},
        renderer::RenderDevice,
        view::ColorGrading,
    },
    window::{CursorGrabMode, CursorOptions, PrimaryWindow},
};

const MIN_PITCH_RAD: f32 = -0.15;
const VALLEY_MIN_PITCH_RAD: f32 = -1.5;
const MAX_PITCH_RAD: f32 = 1.15;
/// Orbit rotation per mouse motion unit at unit sensitivity.
const LOOK_RADIANS_PER_MOTION: f32 = 0.003;
pub(super) const CAMERA_CUT_DISTANCE_M: f32 = 2.5;
pub(super) const CAMERA_PROBE_RADIUS_M: f32 = 0.18;
const CAMERA_CUT_ANGLE_RAD: f32 = std::f32::consts::FRAC_PI_4;

/// Minimum `max_storage_textures_per_shader_stage` required by Bevy's SSAO plugin.
const MIN_SSAO_STORAGE_TEXTURES: u32 = 5;

/// Default gameplay SSAO state.
/// Informed by visual comparison and GPU pass timing on the desktop baseline.
pub(crate) const DEFAULT_SSAO_ENABLED: bool = true;

/// Tuned SSAO parameters for the game's stylized scale and polar-night lighting.
pub const GAMEPLAY_SSAO: ScreenSpaceAmbientOcclusion = ScreenSpaceAmbientOcclusion {
    quality_level: ScreenSpaceAmbientOcclusionQualityLevel::Medium,
    radius: 0.5,
    constant_object_thickness: 0.2,
};

/// Tuned gameplay bloom for [`FollowCamera`] at High quality.
/// This is the existing world appearance.
pub const GAMEPLAY_BLOOM: Bloom = Bloom {
    intensity: 0.085,
    ..Bloom::NATURAL
};

/// Maximum mip dimension for the Low bloom quality: half the High
/// (default) resolution, trading glow resolution for cost.
pub const LOW_BLOOM_MAX_MIP_DIMENSION: u32 = 256;

/// Gameplay bloom for the Low quality: the tuned appearance at a
/// reduced maximum mip dimension, with intensity preserved.
pub(crate) const LOW_GAMEPLAY_BLOOM: Bloom = Bloom {
    max_mip_dimension: LOW_BLOOM_MAX_MIP_DIMENSION,
    ..GAMEPLAY_BLOOM
};

/// Saved player bloom quality.
/// `SettingsPlugin` loads this from `config.toml` and updates it when changed.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BloomPreference(pub BloomQuality);

/// The gameplay bloom a saved quality selects, before state suppression.
pub(crate) const fn bloom_for_quality(quality: BloomQuality) -> Option<Bloom> {
    match quality {
        BloomQuality::Off => None,
        BloomQuality::Low => Some(LOW_GAMEPLAY_BLOOM),
        BloomQuality::High => Some(GAMEPLAY_BLOOM),
    }
}

/// States outside gameplay where the bloom pass is skipped entirely,
/// so menu, loading, and failure frames never pay for or show it.
pub(crate) const fn bloom_suppressed(state: GameState) -> bool {
    matches!(
        state,
        GameState::Boot | GameState::Title | GameState::Loading | GameState::Failed
    )
}

/// Location-driven multiplier applied to [`GAMEPLAY_BLOOM`]'s intensity.
/// Updated by `world::lighting` before [`apply_bloom`] runs.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct LocationBloomScale(pub(crate) f32);

impl Default for LocationBloomScale {
    fn default() -> Self {
        Self(1.0)
    }
}

/// Resolve the effective bloom for [`FollowCamera`] in one place.
/// Suppressed states get no bloom component (the pass is skipped);
/// every other state, including `Paused` and `Transferring`, gets the
/// saved quality scaled by `location_scale`, so a state transition
/// alone never re-enables an Off choice, suppression never overrides
/// what the player picked, and neither rule overrides the other.
pub(crate) fn resolve_bloom(
    state: GameState,
    quality: BloomQuality,
    location_scale: f32,
) -> Option<Bloom> {
    if bloom_suppressed(state) {
        None
    } else {
        bloom_for_quality(quality).map(|bloom| Bloom {
            intensity: (bloom.intensity * location_scale).max(0.0),
            ..bloom
        })
    }
}

/// Field-wise equality for [`Bloom`], which derives neither `PartialEq` nor `Debug`.
fn bloom_eq(left: &Bloom, right: &Bloom) -> bool {
    left.intensity == right.intensity
        && left.low_frequency_boost == right.low_frequency_boost
        && left.low_frequency_boost_curvature == right.low_frequency_boost_curvature
        && left.high_pass_frequency == right.high_pass_frequency
        && left.prefilter.threshold == right.prefilter.threshold
        && left.prefilter.threshold_softness == right.prefilter.threshold_softness
        && left.composite_mode == right.composite_mode
        && left.max_mip_dimension == right.max_mip_dimension
        && left.scale == right.scale
}

/// Runtime preference for screen-space ambient occlusion on [`FollowCamera`].
/// Settings loads it from `config.toml`, persists changes at once,
/// and updates this resource through the shared activation path;
/// the developer console (`ssao [on|off]`) toggles it for the session only.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SsaoPreference(pub bool);

impl Default for SsaoPreference {
    fn default() -> Self {
        Self(DEFAULT_SSAO_ENABLED)
    }
}

/// Whether the active render device supports Bevy's SSAO compute passes.
/// Defaults to `false` when no [`RenderApp`] is present (headless harnesses).
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SsaoSupport(pub bool);

/// Pure capability check matching Bevy 0.20's `ScreenSpaceAmbientOcclusionPlugin`.
pub(crate) const fn supports_ssao(max_storage_textures_per_shader_stage: u32) -> bool {
    max_storage_textures_per_shader_stage >= MIN_SSAO_STORAGE_TEXTURES
}

/// Saved player anti-aliasing preference.
/// `SettingsPlugin` loads this from `config.toml` and updates it when changed.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AntiAliasingPreference(pub AntiAliasing);

/// Effective anti-aliasing state resolved from the player's saved preference
/// and whether SSAO is currently active on [`FollowCamera`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedAntiAliasing {
    pub effective: AntiAliasing,
    pub ssao_fallback: bool,
}

/// Resolve the effective anti-aliasing mode in one place.
/// When SSAO is active, a saved MSAA 4× preference temporarily falls back to SMAA High.
/// Explicit Off, SMAA, and TAA choices are preserved unchanged.
pub const fn resolve_anti_aliasing(
    preference: AntiAliasing,
    ssao_active: bool,
) -> ResolvedAntiAliasing {
    if ssao_active && matches!(preference, AntiAliasing::Msaa4) {
        ResolvedAntiAliasing {
            effective: AntiAliasing::Smaa,
            ssao_fallback: true,
        }
    } else {
        ResolvedAntiAliasing {
            effective: preference,
            ssao_fallback: false,
        }
    }
}

const fn depth_prepass_required(
    has_ssao: bool,
    has_taa: bool,
    has_contact_shadows: bool,
    has_ssr: bool,
) -> bool {
    has_ssao || has_taa || has_contact_shadows || has_ssr
}

fn is_camera_cut(previous: Transform, current: Transform) -> bool {
    previous.translation.distance_squared(current.translation)
        > CAMERA_CUT_DISTANCE_M * CAMERA_CUT_DISTANCE_M
        || previous.rotation.angle_between(current.rotation) > CAMERA_CUT_ANGLE_RAD
}

/// Mark [`TemporalAntiAliasing::reset`] on [`FollowCamera`] when TAA is active,
/// discarding stale temporal history across teleports, Area transfers, or respawns.
pub(crate) fn reset_temporal_history_in_world(world: &mut World) {
    let mut cameras = world.query_filtered::<&mut TemporalAntiAliasing, With<FollowCamera>>();
    for mut taa in cameras.iter_mut(world) {
        taa.reset = true;
    }
}

/// Player-selected multiplier on mouse look, persisted in `config.toml`.
#[derive(Resource, Clone, Copy, PartialEq)]
pub struct MouseSensitivity(pub f32);

impl Default for MouseSensitivity {
    fn default() -> Self {
        Self(config::DEFAULT_MOUSE_SENSITIVITY)
    }
}

pub struct FollowCameraPlugin;
#[derive(Resource)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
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

/// Whether play may grab and hide the OS cursor.
/// A driver of scripted input turns it off to leave the desktop usable.
#[derive(Resource)]
pub struct CursorGrabAllowed(pub bool);

impl Default for CursorGrabAllowed {
    fn default() -> Self {
        Self(true)
    }
}

/// One camera placement, before collision: an orbit about a pivot.
#[derive(Clone, Copy)]
pub(super) struct Rig {
    pub(super) pivot: Vec3,
    pub(super) yaw: f32,
    pub(super) pitch: f32,
    pub(super) distance: f32,
    /// How far under the pivot the camera looks,
    /// lifting the pivot above the middle of the view.
    pub(super) look_drop: f32,
}

impl Rig {
    /// From the pivot towards the camera.
    pub(super) fn direction(self) -> Dir3 {
        let offset = Vec3::Y * self.pitch.sin() - orbit_forward(self.yaw) * self.pitch.cos();
        Dir3::new(offset)
            .expect("finite orbit yaw and pitch must produce a nonzero camera direction")
    }

    /// Orbit from `self` towards `to`, turning the short way round.
    pub(super) fn blend(self, to: Self, amount: f32) -> Self {
        Self {
            pivot: self.pivot.lerp(to.pivot, amount),
            yaw: self.yaw + angle_between(self.yaw, to.yaw) * amount,
            pitch: self.pitch.lerp(to.pitch, amount),
            distance: self.distance.lerp(to.distance, amount),
            look_drop: self.look_drop.lerp(to.look_drop, amount),
        }
    }
}

/// The signed short turn from one yaw to another.
pub(super) fn angle_between(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

/// Horizontal direction the orbit camera faces at this yaw.
pub fn orbit_forward(yaw: f32) -> Vec3 {
    let (sin, cos) = yaw.sin_cos();
    Vec3::new(-sin, 0.0, -cos)
}

impl Plugin for FollowCameraPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Orbit>()
            .init_resource::<CursorGrabAllowed>()
            .init_resource::<MouseSensitivity>()
            .init_resource::<BloomPreference>()
            .init_resource::<AntiAliasingPreference>()
            .init_resource::<SsaoPreference>()
            .init_resource::<SsaoSupport>()
            .init_resource::<ConversationFraming>()
            .add_systems(
                Startup,
                (
                    setup,
                    apply_ssao,
                    ApplyDeferred,
                    apply_bloom,
                    apply_anti_aliasing,
                )
                    .chain(),
            )
            .add_systems(
                PreUpdate,
                look.after(crate::pause::PauseInputSystems)
                    .run_if(crate::world::transfer::input_unlocked)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(
                Update,
                cursor
                    .after(InteractionSystems)
                    .run_if(|grab: Res<CursorGrabAllowed>| grab.0),
            )
            .add_systems(
                PostUpdate,
                (
                    apply_ssao,
                    ApplyDeferred,
                    apply_bloom,
                    apply_anti_aliasing,
                    reset_temporal_history_on_state_transition,
                )
                    .chain()
                    .before(TransformSystems::Propagate),
            )
            .add_systems(
                PostUpdate,
                (conversation::frame_conversation, follow)
                    .chain()
                    .before(TransformSystems::Propagate)
                    .run_if(
                        |state: Res<State<GameState>>,
                         transfer: Option<Res<crate::world::transfer::Transfer>>| {
                            *state.get() == GameState::Playing
                                || transfer.is_some_and(|transfer| transfer.revealing())
                        },
                    ),
            );
    }

    fn finish(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app(RenderApp) else {
            return;
        };
        let Some(device) = render_app.world().get_resource::<RenderDevice>() else {
            return;
        };
        let limit = device.limits().max_storage_textures_per_shader_stage;
        let supported = supports_ssao(limit);
        if !supported {
            warn!(
                "Gameplay SSAO disabled: max_storage_textures_per_shader_stage ({limit}) < {MIN_SSAO_STORAGE_TEXTURES}."
            );
        }
        app.insert_resource(SsaoSupport(supported));
    }
}
fn setup(mut commands: Commands) {
    commands.spawn((
        FollowCamera,
        bevy::audio::SpatialListener::default(),
        world_camera(),
        ColorGrading::default(),
        Transform::from_xyz(0.0, 2.5, 10.5).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

// Short rays keep contacts near the support surface even at wall silhouettes.
const GROUND_CONTACTS: ContactShadows = ContactShadows {
    linear_steps: 8,
    thickness: 0.04,
    length: 0.16,
};

pub fn world_camera() -> (Camera3d, Bloom, DistanceFog, ContactShadows) {
    (
        Camera3d::default(),
        GAMEPLAY_BLOOM,
        DistanceFog {
            color: Color::srgb(0.092, 0.078, 0.126),
            falloff: FogFalloff::Linear {
                start: 14.0,
                end: 142.0,
            },
            ..default()
        },
        GROUND_CONTACTS,
    )
}
fn look(
    player: Query<(&Player, &Transform)>,
    areas: Option<Res<crate::content::Areas>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    sensitivity: Res<MouseSensitivity>,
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
    let turn = motion.delta * LOOK_RADIANS_PER_MOTION * sensitivity.0;
    orbit.yaw -= turn.x;
    // The valley limits are Basin-local; resolve the player's world
    // position once at this boundary before testing them.
    let in_valley = player.single().is_ok_and(|(player, pose)| {
        player.area == crate::world::AreaId::NivalisBasin
            && areas
                .as_deref()
                .and_then(|areas| {
                    areas
                        .world_to_local(
                            crate::world::AreaId::NivalisBasin,
                            pose.translation.to_array(),
                        )
                        .ok()
                })
                .is_some_and(|local| crate::crossing::in_valley_local(Vec3::from_array(local)))
    });
    orbit.pitch = adjusted_pitch(orbit.pitch, turn.y, in_valley);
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
/// Applies or removes [`ScreenSpaceAmbientOcclusion`] on [`FollowCamera`] only.
///
/// When disabled or unsupported, removes `ScreenSpaceAmbientOcclusion` and `NormalPrepass`
/// while preserving `DepthPrepass` whenever another effect still requires it.
/// Preview cameras (inventory turntable, art preview, dialogue) are never touched.
pub fn apply_ssao(
    mut commands: Commands,
    preference: Res<SsaoPreference>,
    support: Res<SsaoSupport>,
    cameras: Query<
        (
            Entity,
            Option<&ScreenSpaceAmbientOcclusion>,
            Has<NormalPrepass>,
            Has<DepthPrepass>,
            Has<ContactShadows>,
            Has<ScreenSpaceReflections>,
            Has<TemporalAntiAliasing>,
        ),
        With<FollowCamera>,
    >,
) {
    let want_ssao = preference.0 && support.0;
    for (
        entity,
        current_ssao,
        has_normal_prepass,
        has_depth_prepass,
        has_contact_shadows,
        has_ssr,
        has_taa,
    ) in &cameras
    {
        let mut camera = commands.entity(entity);
        if want_ssao {
            if current_ssao != Some(&GAMEPLAY_SSAO) {
                camera.insert(GAMEPLAY_SSAO);
            }
        } else {
            if current_ssao.is_some() {
                camera.remove::<ScreenSpaceAmbientOcclusion>();
            }
            if has_normal_prepass {
                camera.remove::<NormalPrepass>();
            }
            if has_depth_prepass
                && !depth_prepass_required(false, has_taa, has_contact_shadows, has_ssr)
            {
                camera.remove::<DepthPrepass>();
            }
        }
    }
}

pub fn apply_anti_aliasing(
    mut commands: Commands,
    preference: Res<AntiAliasingPreference>,
    cameras: Query<
        (
            Entity,
            Option<&Msaa>,
            Option<&Smaa>,
            Has<TemporalAntiAliasing>,
            Has<TemporalJitter>,
            Has<MipBias>,
            Has<DepthPrepass>,
            Has<MotionVectorPrepass>,
            Has<ScreenSpaceAmbientOcclusion>,
            Has<ContactShadows>,
            Has<ScreenSpaceReflections>,
        ),
        With<FollowCamera>,
    >,
) {
    for (
        entity,
        msaa,
        smaa,
        has_taa,
        has_jitter,
        has_mip_bias,
        has_depth_prepass,
        has_motion_vectors,
        has_ssao,
        has_contact_shadows,
        has_ssr,
    ) in &cameras
    {
        let resolved = resolve_anti_aliasing(preference.0, has_ssao);
        let desired_msaa = match resolved.effective {
            AntiAliasing::Msaa4 => Msaa::Sample4,
            AntiAliasing::Off | AntiAliasing::Smaa | AntiAliasing::Taa => Msaa::Off,
        };
        let mut camera = commands.entity(entity);
        if msaa != Some(&desired_msaa) {
            camera.insert(desired_msaa);
        }

        if resolved.effective == AntiAliasing::Smaa {
            let desired_smaa = Smaa {
                preset: SmaaPreset::High,
            };
            if smaa.is_none_or(|current| current.preset != desired_smaa.preset) {
                camera.insert(desired_smaa);
            }
        } else if smaa.is_some() {
            camera.remove::<Smaa>();
        }

        if resolved.effective == AntiAliasing::Taa {
            if !has_taa {
                camera.insert(TemporalAntiAliasing::default());
            }
        } else {
            if has_taa {
                camera.remove::<TemporalAntiAliasing>();
            }
            if has_jitter {
                camera.remove::<TemporalJitter>();
            }
            if has_mip_bias {
                camera.remove::<MipBias>();
            }
            if has_motion_vectors {
                camera.remove::<MotionVectorPrepass>();
            }
            if has_depth_prepass
                && !depth_prepass_required(has_ssao, false, has_contact_shadows, has_ssr)
            {
                camera.remove::<DepthPrepass>();
            }
        }
    }
}

/// Applies or removes [`Bloom`] on [`FollowCamera`] only, from [`resolve_bloom`].
///
/// Removing the component skips the bloom pass in suppressed states and
/// when the saved quality is Off; a state transition alone never
/// re-enables an Off choice. Preview and auxiliary cameras are
/// never touched.
pub fn apply_bloom(
    mut commands: Commands,
    state: Res<State<GameState>>,
    preference: Option<Res<BloomPreference>>,
    bloom_scale: Option<Res<LocationBloomScale>>,
    cameras: Query<(Entity, Option<&Bloom>), With<FollowCamera>>,
) {
    let quality = preference.map_or(BloomQuality::default(), |preference| preference.0);
    let scale = bloom_scale.map_or(1.0, |scale| scale.0);
    let desired = resolve_bloom(*state.get(), quality, scale);
    for (entity, current) in &cameras {
        let mut camera = commands.entity(entity);
        match &desired {
            Some(bloom) if !current.is_some_and(|current| bloom_eq(current, bloom)) => {
                camera.insert(bloom.clone());
            }
            None if current.is_some() => {
                camera.remove::<Bloom>();
            }
            _ => {}
        }
    }
}

fn reset_temporal_history_on_state_transition(
    mut transitions: MessageReader<StateTransitionEvent<GameState>>,
    mut cameras: Query<&mut TemporalAntiAliasing, With<FollowCamera>>,
) {
    let should_reset = transitions.read().any(|transition| {
        transition.entered == Some(GameState::Transferring)
            || (transition.entered == Some(GameState::Playing)
                && matches!(
                    transition.exited,
                    Some(
                        GameState::Title
                            | GameState::Boot
                            | GameState::Loading
                            | GameState::Transferring
                            | GameState::GameOver
                            | GameState::Sleeping
                    )
                ))
    });
    if !should_reset {
        return;
    }
    for mut taa in &mut cameras {
        taa.reset = true;
    }
}

pub(crate) fn follow(
    orbit: Res<Orbit>,
    framing: Res<ConversationFraming>,
    spatial: SpatialQuery,
    player: Query<(Entity, &Transform, Has<crate::ranged::Aiming>), With<Player>>,
    mut camera: Query<
        (
            &mut Transform,
            &mut Projection,
            Option<&mut TemporalAntiAliasing>,
        ),
        (With<FollowCamera>, Without<Player>),
    >,
    mut base_fov: Local<Option<f32>>,
    mut last_pose: Local<Option<Transform>>,
) {
    let Ok((entity, player, aiming)) = player.single() else {
        return;
    };
    let Ok((mut camera, mut projection, taa)) = camera.single_mut() else {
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
    let rig = framing.apply(Rig {
        pivot,
        yaw: orbit.yaw,
        pitch: orbit.pitch,
        distance,
        look_drop: 0.0,
    });
    let (pivot, direction) = (rig.pivot, rig.direction());
    let hit = spatial.cast_shape(
        &Collider::sphere(CAMERA_PROBE_RADIUS_M),
        pivot,
        Quat::IDENTITY,
        direction,
        &ShapeCastConfig::from_max_distance(rig.distance),
        &SpatialQueryFilter::from_excluded_entities(
            std::iter::once(entity).chain(framing.speaker()),
        ),
    );
    let distance = hit.map_or(rig.distance, |h| {
        (h.distance - 0.1).clamp(0.25, rig.distance)
    });
    let next_pose = Transform::from_translation(pivot + direction * distance)
        .looking_at(pivot - Vec3::Y * rig.look_drop, Vec3::Y);
    if let Some(previous) = *last_pose
        && is_camera_cut(previous, next_pose)
        && let Some(mut taa) = taa
    {
        taa.reset = true;
    }
    *camera = next_pose;
    *last_pose = Some(next_pose);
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
    use bevy::state::app::StatesPlugin;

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

    #[test]
    fn valley_pitch_eligibility_uses_basin_local_frame() {
        let delta = Vec3::new(500.0, 20.0, -300.0);
        let mut areas = crate::content::test_areas();
        crate::content::shift_area_origin(&mut areas, crate::world::AreaId::NivalisBasin, delta);
        let pitch_at = |areas: crate::content::Areas, world: Vec3| {
            let mut app = App::new();
            app.insert_resource(AccumulatedMouseMotion {
                delta: Vec2::new(0.0, -10_000.0),
            })
            .insert_resource(AccumulatedMouseScroll {
                delta: Vec2::ZERO,
                ..default()
            })
            .insert_resource(MouseSensitivity(1.0))
            .insert_resource(Dialogue::default())
            .insert_resource(ButtonInput::<KeyCode>::default())
            .insert_resource(areas)
            .init_resource::<Orbit>()
            .add_systems(Update, look);
            let mut player = Player::default();
            player.area = crate::world::AreaId::NivalisBasin;
            app.world_mut()
                .spawn((player, Transform::from_translation(world)));
            app.update();
            app.world().resource::<Orbit>().pitch
        };
        // Basin-local valley point, carried to world by the shifted origin.
        let valley_local = Vec3::new(-100.0, 0.0, 0.0);
        assert_eq!(
            pitch_at(areas.clone(), valley_local + delta),
            VALLEY_MIN_PITCH_RAD,
            "the shifted valley point keeps valley pitch eligibility"
        );
        assert_eq!(
            pitch_at(areas, valley_local),
            MIN_PITCH_RAD,
            "the unshifted coordinates are outside the valley once shifted"
        );
    }

    /// Run one frame of `look` with the same raw motion and scroll.
    fn looked(
        sensitivity: f32,
        motion: Vec2,
        dialogue: Dialogue,
        menu: PlayerMenu,
        keys: &[KeyCode],
    ) -> Orbit {
        let mut input = ButtonInput::default();
        for &key in keys {
            input.press(key);
        }
        let mut app = App::new();
        app.insert_resource(AccumulatedMouseMotion { delta: motion })
            .insert_resource(AccumulatedMouseScroll {
                delta: Vec2::Y,
                ..default()
            })
            .insert_resource(MouseSensitivity(sensitivity))
            .insert_resource(dialogue)
            .insert_resource(menu)
            .insert_resource(input)
            .init_resource::<Orbit>()
            .add_systems(Update, look);
        app.update();
        app.world_mut()
            .remove_resource::<Orbit>()
            .expect("the orbit under test")
    }

    #[test]
    fn mouse_sensitivity_scales_both_look_axes_only() {
        let start = Orbit::default();
        let motion = Vec2::new(40.0, 20.0);
        let turn = |sensitivity: f32| {
            let orbit = looked(
                sensitivity,
                motion,
                Dialogue::default(),
                PlayerMenu::default(),
                &[],
            );
            (
                Vec2::new(orbit.yaw - start.yaw, orbit.pitch - start.pitch),
                orbit.distance,
            )
        };
        let (unity, distance) = turn(config::DEFAULT_MOUSE_SENSITIVITY);
        assert_eq!(unity.x, -motion.x * LOOK_RADIANS_PER_MOTION);
        assert!(distance < start.distance, "scrolling zooms");
        for sensitivity in [0.5, 2.0] {
            let (scaled, scaled_distance) = turn(sensitivity);
            assert!(
                scaled.abs_diff_eq(unity * sensitivity, 1e-6),
                "{sensitivity}"
            );
            assert_eq!(scaled_distance, distance, "zoom ignores sensitivity");
        }

        // The limits apply after the multiplier, so it cannot move them.
        for (direction, limit) in [(1.0, MAX_PITCH_RAD), (-1.0, MIN_PITCH_RAD)] {
            let orbit = looked(
                config::MAX_MOUSE_SENSITIVITY,
                Vec2::new(0.0, direction * 10_000.0),
                Dialogue::default(),
                PlayerMenu::default(),
                &[],
            );
            assert_eq!(orbit.pitch, limit);
        }

        // `PlayerMenu` shares the dialogue guard.
        let mut menu = PlayerMenu::default();
        menu.show(crate::player_menu::MenuTab::Inventory);
        let mut talking = Dialogue::default();
        talking.show_notice_text("Talking");
        for (dialogue, menu, keys) in [
            (talking, PlayerMenu::default(), &[][..]),
            (Dialogue::default(), menu, &[][..]),
            (
                Dialogue::default(),
                PlayerMenu::default(),
                &[KeyCode::Escape][..],
            ),
        ] {
            let orbit = looked(config::MAX_MOUSE_SENSITIVITY, motion, dialogue, menu, keys);
            assert_eq!(
                (orbit.yaw, orbit.pitch, orbit.distance),
                (start.yaw, start.pitch, start.distance)
            );
        }
    }

    #[test]
    fn resolve_anti_aliasing_and_cycle_table() {
        for (preference, ssao_active, expected_effective, expected_fallback) in [
            (AntiAliasing::Off, false, AntiAliasing::Off, false),
            (AntiAliasing::Msaa4, false, AntiAliasing::Msaa4, false),
            (AntiAliasing::Smaa, false, AntiAliasing::Smaa, false),
            (AntiAliasing::Taa, false, AntiAliasing::Taa, false),
            (AntiAliasing::Off, true, AntiAliasing::Off, false),
            (AntiAliasing::Msaa4, true, AntiAliasing::Smaa, true),
            (AntiAliasing::Smaa, true, AntiAliasing::Smaa, false),
            (AntiAliasing::Taa, true, AntiAliasing::Taa, false),
        ] {
            let resolved = resolve_anti_aliasing(preference, ssao_active);
            assert_eq!(resolved.effective, expected_effective);
            assert_eq!(resolved.ssao_fallback, expected_fallback);
        }

        // Normal cycle includes MSAA 4x; SSAO-active cycle skips MSAA 4x.
        assert_eq!(AntiAliasing::Off.next(true), AntiAliasing::Msaa4);
        assert_eq!(AntiAliasing::Msaa4.next(true), AntiAliasing::Smaa);
        assert_eq!(AntiAliasing::Smaa.next(true), AntiAliasing::Taa);
        assert_eq!(AntiAliasing::Taa.next(true), AntiAliasing::Off);

        assert_eq!(AntiAliasing::Off.next(false), AntiAliasing::Smaa);
        assert_eq!(AntiAliasing::Msaa4.next(false), AntiAliasing::Smaa);
        assert_eq!(AntiAliasing::Smaa.next(false), AntiAliasing::Taa);
        assert_eq!(AntiAliasing::Taa.next(false), AntiAliasing::Off);

        // Camera cut detection triggers on teleports or sharp angle cuts, not normal motion.
        let origin = Transform::from_xyz(0.0, 2.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y);
        let small_step = Transform::from_xyz(0.2, 2.0, 5.1).looking_at(Vec3::ZERO, Vec3::Y);
        let teleport = Transform::from_xyz(12.0, 2.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y);
        let turned =
            Transform::from_xyz(0.0, 2.0, 5.0).looking_at(Vec3::new(0.0, 2.0, 10.0), Vec3::Y);
        assert!(!is_camera_cut(origin, small_step));
        assert!(is_camera_cut(origin, teleport));
        assert!(is_camera_cut(origin, turned));
    }

    #[test]
    fn apply_anti_aliasing_switches_modes_preserves_shared_prepasses_and_resets_taa() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<AntiAliasingPreference>()
            .add_systems(Startup, (setup, apply_anti_aliasing).chain())
            .add_systems(
                PostUpdate,
                (
                    apply_anti_aliasing,
                    reset_temporal_history_on_state_transition,
                )
                    .chain(),
            );

        // Spawn a separate preview camera to verify it is never altered.
        let preview = app
            .world_mut()
            .spawn((Camera3d::default(), Msaa::Sample4))
            .id();
        app.update();

        let follow = app
            .world_mut()
            .query_filtered::<Entity, With<FollowCamera>>()
            .single(app.world())
            .expect("FollowCamera is spawned at startup");

        // Default is MSAA 4x with Bloom and DistanceFog intact.
        assert_eq!(app.world().get::<Msaa>(follow), Some(&Msaa::Sample4));
        assert!(app.world().get::<Bloom>(follow).is_some());
        assert!(app.world().get::<DistanceFog>(follow).is_some());
        assert!(app.world().get::<Smaa>(follow).is_none());
        assert!(app.world().get::<TemporalAntiAliasing>(follow).is_none());

        // Switch repeatedly: SMAA -> TAA -> Off -> TAA -> MSAA 4x.
        app.world_mut().resource_mut::<AntiAliasingPreference>().0 = AntiAliasing::Smaa;
        app.update();
        assert_eq!(app.world().get::<Msaa>(follow), Some(&Msaa::Off));
        assert!(matches!(
            app.world().get::<Smaa>(follow),
            Some(Smaa {
                preset: SmaaPreset::High
            })
        ));
        assert!(app.world().get::<TemporalAntiAliasing>(follow).is_none());
        assert!(app.world().get::<ContactShadows>(follow).is_some());
        assert!(app.world().get::<DepthPrepass>(follow).is_some());
        assert!(app.world().get::<ContactShadows>(preview).is_none());
        assert!(app.world().get::<DepthPrepass>(preview).is_none());

        app.world_mut().resource_mut::<AntiAliasingPreference>().0 = AntiAliasing::Taa;
        app.update();
        assert_eq!(app.world().get::<Msaa>(follow), Some(&Msaa::Off));
        assert!(app.world().get::<Smaa>(follow).is_none());
        assert!(
            app.world()
                .get::<TemporalAntiAliasing>(follow)
                .is_some_and(|taa| taa.reset),
            "entering TAA starts with a history reset"
        );
        assert!(app.world().get::<TemporalJitter>(follow).is_some());
        assert!(app.world().get::<MipBias>(follow).is_some());
        assert!(app.world().get::<DepthPrepass>(follow).is_some());
        assert!(app.world().get::<MotionVectorPrepass>(follow).is_some());

        verify_taa_history_resets(&mut app, follow);

        // Shared DepthPrepass ownership: ContactShadows keeps DepthPrepass when leaving TAA.
        app.world_mut().resource_mut::<AntiAliasingPreference>().0 = AntiAliasing::Off;
        app.update();
        assert_eq!(app.world().get::<Msaa>(follow), Some(&Msaa::Off));
        assert!(app.world().get::<TemporalAntiAliasing>(follow).is_none());
        assert!(app.world().get::<TemporalJitter>(follow).is_none());
        assert!(app.world().get::<MipBias>(follow).is_none());
        assert!(app.world().get::<MotionVectorPrepass>(follow).is_none());
        assert!(
            app.world().get::<DepthPrepass>(follow).is_some(),
            "DepthPrepass stays while ContactShadows requires it"
        );

        // Removing ContactShadows lets DepthPrepass be cleaned up.
        app.world_mut()
            .entity_mut(follow)
            .remove::<ContactShadows>();
        app.update();
        assert!(app.world().get::<DepthPrepass>(follow).is_none());

        // Back to MSAA 4x to close the mode cycle. (The SSAO fallback that
        // substitutes SMAA for MSAA 4x is owned by the SSAO capability test.)
        app.world_mut().resource_mut::<AntiAliasingPreference>().0 = AntiAliasing::Msaa4;
        app.update();
        assert_eq!(app.world().get::<Msaa>(follow), Some(&Msaa::Sample4));
        assert!(app.world().get::<Smaa>(follow).is_none());

        // Bloom, DistanceFog, and the separate preview camera remained intact throughout.
        assert!(app.world().get::<Bloom>(follow).is_some());
        assert!(app.world().get::<DistanceFog>(follow).is_some());
        assert_eq!(app.world().get::<Msaa>(preview), Some(&Msaa::Sample4));
        assert!(app.world().get::<Smaa>(preview).is_none());
        assert!(app.world().get::<TemporalAntiAliasing>(preview).is_none());
    }

    fn verify_taa_history_resets(app: &mut App, follow: Entity) {
        // Returning from pause or a frozen modal preserves TAA history, while
        // transitions across loading or Area transfers reset it.
        for modal in [GameState::Paused, GameState::Looting] {
            app.world_mut()
                .get_mut::<TemporalAntiAliasing>(follow)
                .expect("TAA active")
                .reset = false;
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(modal);
            app.update();
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            app.update();
            assert!(
                !app.world()
                    .get::<TemporalAntiAliasing>(follow)
                    .expect("TAA active")
                    .reset,
                "closing {modal:?} preserves valid TAA history"
            );
        }

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Loading);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        assert!(
            app.world()
                .get::<TemporalAntiAliasing>(follow)
                .expect("TAA active")
                .reset,
            "entering Playing from Loading resets TAA history"
        );

        app.world_mut()
            .get_mut::<TemporalAntiAliasing>(follow)
            .expect("TAA active")
            .reset = false;
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Transferring);
        app.update();
        assert!(
            app.world()
                .get::<TemporalAntiAliasing>(follow)
                .expect("TAA active")
                .reset,
            "entering Transferring resets TAA history"
        );

        app.world_mut()
            .get_mut::<TemporalAntiAliasing>(follow)
            .expect("TAA active")
            .reset = false;
        reset_temporal_history_in_world(app.world_mut());
        assert!(
            app.world()
                .get::<TemporalAntiAliasing>(follow)
                .expect("TAA active")
                .reset,
            "explicit world helper resets TAA history"
        );
    }

    #[test]
    fn apply_ssao_handles_capability_fallback_repeated_toggles_and_shared_prepasses() {
        assert!(!supports_ssao(MIN_SSAO_STORAGE_TEXTURES - 1));
        assert!(supports_ssao(MIN_SSAO_STORAGE_TEXTURES));
        assert!(supports_ssao(8));

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(GameState::Playing)
            .init_resource::<AntiAliasingPreference>()
            .insert_resource(SsaoPreference(false))
            .insert_resource(SsaoSupport(false))
            .add_systems(
                Startup,
                (setup, apply_ssao, ApplyDeferred, apply_anti_aliasing).chain(),
            )
            .add_systems(
                PostUpdate,
                (apply_ssao, ApplyDeferred, apply_anti_aliasing).chain(),
            );

        let preview = app
            .world_mut()
            .spawn((Camera3d::default(), Msaa::Sample4))
            .id();
        app.update();

        let follow = app
            .world_mut()
            .query_filtered::<Entity, With<FollowCamera>>()
            .single(app.world())
            .expect("FollowCamera is spawned at startup");

        // Unsupported GPU never attaches SSAO, NormalPrepass, or SMAA fallback.
        app.world_mut().resource_mut::<SsaoPreference>().0 = true;
        app.update();
        assert!(
            app.world()
                .get::<ScreenSpaceAmbientOcclusion>(follow)
                .is_none()
        );
        assert!(app.world().get::<NormalPrepass>(follow).is_none());
        assert_eq!(app.world().get::<Msaa>(follow), Some(&Msaa::Sample4));
        assert!(app.world().get::<Smaa>(follow).is_none());
        assert!(app.world().get::<DepthPrepass>(follow).is_some());

        // Enable GPU support: repeated toggles attach/remove SSAO and restore AA cleanly.
        app.world_mut().resource_mut::<SsaoSupport>().0 = true;
        for _ in 0..2 {
            app.world_mut().resource_mut::<SsaoPreference>().0 = true;
            app.update();
            assert_eq!(
                app.world().get::<ScreenSpaceAmbientOcclusion>(follow),
                Some(&GAMEPLAY_SSAO)
            );
            assert!(app.world().get::<DepthPrepass>(follow).is_some());
            assert!(app.world().get::<NormalPrepass>(follow).is_some());
            assert_eq!(app.world().get::<Msaa>(follow), Some(&Msaa::Off));
            assert!(matches!(
                app.world().get::<Smaa>(follow),
                Some(Smaa {
                    preset: SmaaPreset::High
                })
            ));

            app.world_mut().resource_mut::<SsaoPreference>().0 = false;
            app.update();
            assert!(
                app.world()
                    .get::<ScreenSpaceAmbientOcclusion>(follow)
                    .is_none()
            );
            assert!(app.world().get::<NormalPrepass>(follow).is_none());
            assert_eq!(app.world().get::<Msaa>(follow), Some(&Msaa::Sample4));
            assert!(app.world().get::<Smaa>(follow).is_none());
            assert!(
                app.world().get::<DepthPrepass>(follow).is_some(),
                "DepthPrepass stays while ContactShadows requires it"
            );
        }

        // With TAA active, toggling SSAO leaves TAA and its prepasses intact.
        app.world_mut().resource_mut::<AntiAliasingPreference>().0 = AntiAliasing::Taa;
        app.world_mut().resource_mut::<SsaoPreference>().0 = true;
        app.update();
        assert!(app.world().get::<TemporalAntiAliasing>(follow).is_some());
        assert!(
            app.world()
                .get::<ScreenSpaceAmbientOcclusion>(follow)
                .is_some()
        );
        app.world_mut().resource_mut::<SsaoPreference>().0 = false;
        app.update();
        assert!(app.world().get::<TemporalAntiAliasing>(follow).is_some());
        assert!(app.world().get::<DepthPrepass>(follow).is_some());
        assert!(app.world().get::<MotionVectorPrepass>(follow).is_some());
        assert!(app.world().get::<NormalPrepass>(follow).is_none());

        // When no remaining effect needs DepthPrepass, disabling SSAO removes it.
        app.world_mut().resource_mut::<AntiAliasingPreference>().0 = AntiAliasing::Off;
        app.world_mut()
            .entity_mut(follow)
            .remove::<ContactShadows>();
        app.update();
        assert!(app.world().get::<DepthPrepass>(follow).is_none());
        assert!(app.world().get::<NormalPrepass>(follow).is_none());

        // Preview camera is never touched.
        assert_eq!(app.world().get::<Msaa>(preview), Some(&Msaa::Sample4));
        assert!(
            app.world()
                .get::<ScreenSpaceAmbientOcclusion>(preview)
                .is_none()
        );
        assert!(app.world().get::<NormalPrepass>(preview).is_none());
        assert!(app.world().get::<DepthPrepass>(preview).is_none());
    }

    fn bloom_app(initial: GameState) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(initial)
            .init_resource::<BloomPreference>()
            .init_resource::<AntiAliasingPreference>()
            .add_systems(Startup, (setup, ApplyDeferred, apply_bloom).chain())
            .add_systems(PostUpdate, (apply_bloom, apply_anti_aliasing).chain());
        let preview = app
            .world_mut()
            .spawn((Camera3d::default(), GAMEPLAY_BLOOM))
            .id();
        app.update();
        let follow = app
            .world_mut()
            .query_filtered::<Entity, With<FollowCamera>>()
            .single(app.world())
            .expect("FollowCamera is spawned at startup");
        (app, follow, preview)
    }

    fn assert_effective_bloom(app: &App, follow: Entity, preview: Entity, present: bool) {
        assert_effective_bloom_quality(app, follow, preview, present.then_some(&GAMEPLAY_BLOOM));
    }

    fn assert_effective_bloom_quality(
        app: &App,
        follow: Entity,
        preview: Entity,
        expected: Option<&Bloom>,
    ) {
        if let Some(expected) = expected {
            assert!(
                app.world()
                    .get::<Bloom>(follow)
                    .is_some_and(|bloom| bloom_eq(bloom, expected)),
                "gameplay states keep the selected bloom quality"
            );
        } else {
            assert!(
                app.world().get::<Bloom>(follow).is_none(),
                "Boot, Title, Loading and Failed skip the bloom pass"
            );
        }
        // Other camera effects survive every transition.
        assert!(app.world().get::<DistanceFog>(follow).is_some());
        assert!(app.world().get::<ContactShadows>(follow).is_some());
        // Auxiliary cameras are never touched.
        assert!(
            app.world()
                .get::<Bloom>(preview)
                .is_some_and(|bloom| bloom_eq(bloom, &GAMEPLAY_BLOOM))
        );
    }

    #[test]
    fn bloom_is_suppressed_from_the_first_frame_in_each_excluded_initial_state() {
        // One row per GameState variant: direct startup (including Title)
        // must already be bloom-free after the startup systems run.
        for (initial, present) in [
            (GameState::Boot, false),
            (GameState::Title, false),
            (GameState::Loading, false),
            (GameState::Failed, false),
            (GameState::Playing, true),
            (GameState::Transferring, true),
            (GameState::GameOver, true),
            (GameState::Paused, true),
            (GameState::Console, true),
            (GameState::Looting, true),
            (GameState::Storage, true),
            (GameState::Trading, true),
            (GameState::Crafting, true),
            (GameState::SleepMenu, true),
            (GameState::Sleeping, true),
        ] {
            let (app, follow, preview) = bloom_app(initial);
            assert_effective_bloom(&app, follow, preview, present);
        }
    }

    #[test]
    fn bloom_follows_title_loading_playing_paused_and_failed_recovery_sequence() {
        let (mut app, follow, preview) = bloom_app(GameState::Title);
        assert_effective_bloom(&app, follow, preview, false);

        // Title -> Loading -> Playing -> Paused -> Playing -> Title ->
        // Loading -> Playing, then a failed load (Loading -> Failed)
        // and its recovery (Loading -> Playing).
        for (next, present) in [
            (GameState::Loading, false),
            (GameState::Playing, true),
            (GameState::Paused, true),
            (GameState::Playing, true),
            (GameState::Title, false),
            (GameState::Loading, false),
            (GameState::Playing, true),
            (GameState::Loading, false),
            (GameState::Failed, false),
            (GameState::Loading, false),
            (GameState::Playing, true),
        ] {
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(next);
            app.update();
            assert_effective_bloom(&app, follow, preview, present);
        }

        // Location bloom scaling adjusts gameplay bloom intensity while leaving
        // suppressed states bloom-free and preview cameras unchanged.
        app.world_mut().insert_resource(LocationBloomScale(1.18));
        app.update();
        let scaled = Bloom {
            intensity: GAMEPLAY_BLOOM.intensity * 1.18,
            ..GAMEPLAY_BLOOM
        };
        assert!(
            app.world()
                .get::<Bloom>(follow)
                .is_some_and(|bloom| bloom_eq(bloom, &scaled)),
            "gameplay states apply the active LocationBloomScale"
        );
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Title);
        app.update();
        assert!(
            app.world().get::<Bloom>(follow).is_none(),
            "suppressed states skip bloom regardless of LocationBloomScale"
        );
        assert!(
            app.world()
                .get::<Bloom>(preview)
                .is_some_and(|bloom| bloom_eq(bloom, &GAMEPLAY_BLOOM))
        );
    }

    #[test]
    fn resolve_bloom_combines_the_saved_quality_with_state_suppression() {
        for quality in [BloomQuality::Off, BloomQuality::Low, BloomQuality::High] {
            for state in [
                GameState::Boot,
                GameState::Title,
                GameState::Loading,
                GameState::Failed,
            ] {
                assert!(
                    resolve_bloom(state, quality, 1.18).is_none(),
                    "suppressed states skip bloom for every quality: {state:?} {quality:?}"
                );
            }
        }
        assert!(resolve_bloom(GameState::Playing, BloomQuality::Off, 1.18).is_none());
        for state in [GameState::Playing, GameState::Paused] {
            let low = resolve_bloom(state, BloomQuality::Low, 1.0)
                .expect("Low renders bloom during gameplay");
            assert!(bloom_eq(&low, &LOW_GAMEPLAY_BLOOM), "{state:?} keeps Low");
            assert_eq!(low.intensity, GAMEPLAY_BLOOM.intensity);
            assert!(low.max_mip_dimension < GAMEPLAY_BLOOM.max_mip_dimension);
            let high = resolve_bloom(state, BloomQuality::High, 1.0)
                .expect("High renders bloom during gameplay");
            assert!(bloom_eq(&high, &GAMEPLAY_BLOOM), "{state:?} keeps High");

            // Location scaling multiplies the chosen quality's intensity
            // without changing its mip limit or resurrecting Off.
            let scaled_low = resolve_bloom(state, BloomQuality::Low, 1.18)
                .expect("scaled Low renders bloom during gameplay");
            assert_eq!(scaled_low.intensity, LOW_GAMEPLAY_BLOOM.intensity * 1.18);
            assert_eq!(scaled_low.max_mip_dimension, LOW_BLOOM_MAX_MIP_DIMENSION);
            let scaled_high = resolve_bloom(state, BloomQuality::High, 1.18)
                .expect("scaled High renders bloom during gameplay");
            assert_eq!(scaled_high.intensity, GAMEPLAY_BLOOM.intensity * 1.18);
            assert_eq!(
                scaled_high.max_mip_dimension,
                GAMEPLAY_BLOOM.max_mip_dimension
            );
        }
    }

    #[test]
    fn bloom_quality_applies_live_and_survives_transitions_and_anti_aliasing_changes() {
        let (mut app, follow, preview) = bloom_app(GameState::Title);
        assert_effective_bloom_quality(&app, follow, preview, None);

        // Choosing Low at Title is shown by the preference while rendering
        // stays suppressed; entering play renders Low live.
        app.world_mut().resource_mut::<BloomPreference>().0 = BloomQuality::Low;
        app.update();
        assert_eq!(
            app.world().resource::<BloomPreference>().0,
            BloomQuality::Low,
            "the chosen quality is retained while suppressed"
        );
        assert_effective_bloom_quality(&app, follow, preview, None);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        assert_effective_bloom_quality(&app, follow, preview, Some(&LOW_GAMEPLAY_BLOOM));

        // Off removes the pass during play and a Title round trip,
        // an Area-transfer-shaped transition, or an anti-aliasing
        // change never re-enables it.
        app.world_mut().resource_mut::<BloomPreference>().0 = BloomQuality::Off;
        app.update();
        assert_effective_bloom_quality(&app, follow, preview, None);
        app.world_mut().resource_mut::<AntiAliasingPreference>().0 = AntiAliasing::Smaa;
        app.update();
        assert!(app.world().get::<Smaa>(follow).is_some());
        assert_effective_bloom_quality(&app, follow, preview, None);
        for next in [
            GameState::Paused,
            GameState::Playing,
            GameState::Transferring,
            GameState::Playing,
            GameState::Title,
            GameState::Loading,
            GameState::Playing,
        ] {
            app.world_mut()
                .resource_mut::<NextState<GameState>>()
                .set(next);
            app.update();
            assert_effective_bloom_quality(&app, follow, preview, None);
            assert_eq!(
                app.world().resource::<BloomPreference>().0,
                BloomQuality::Off,
                "transitions never rewrite the saved choice"
            );
        }

        // High restores the original gameplay appearance live.
        app.world_mut().resource_mut::<BloomPreference>().0 = BloomQuality::High;
        app.update();
        assert_effective_bloom_quality(&app, follow, preview, Some(&GAMEPLAY_BLOOM));
    }
}
