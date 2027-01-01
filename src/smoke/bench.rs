//! Real-time walk and transfer benchmark across Nivalis Basin and the Worm Nest.

use crate::desktop_automation::{directional_shadows_env_override, percentile};
use crate::{
    GameState,
    camera::{FollowCamera, Orbit},
    campaign_sites,
    config::DirectionalShadowQuality,
    content::{Areas, world_point},
    dungeon::{PortalMouth, UseDungeonTarget},
    player::{Dodge, PLAYER_GROUND_OFFSET, Player},
    terrain::walkable_height,
    ui::{RegionText, transfer_overlay::TransferOverlay},
    world::{
        AreaId, DirectionalShadowPreference, SurfaceKeyLight, cascade_eq, cascade_for_quality,
        directional_shadow_flags,
    },
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{app::AppExit, light::CascadeShadowConfig, prelude::*};
use std::time::{Duration, Instant};

const WARMUP_DURATION: Duration = Duration::from_secs(1);
const TRANSFER_BACKSTOP: Duration = Duration::from_secs(45);

#[derive(Clone, Copy)]
enum BenchPhase {
    Warmup,
    Courtyard,
    NorthWalk,
    LookingSouth,
    SurfaceCove,
    FirstEntry,
    WormNest,
    SurfaceReturn,
    WarmEntry,
    Done,
}

impl BenchPhase {
    const fn name(self) -> &'static str {
        match self {
            Self::Warmup => "warmup",
            Self::Courtyard => "courtyard",
            Self::NorthWalk => "north_walk",
            Self::LookingSouth => "looking_south",
            Self::SurfaceCove => "surface_cove",
            Self::FirstEntry => "first_worm_nest_entry",
            Self::WormNest => "worm_nest_interior",
            Self::SurfaceReturn => "surface_rebuild",
            Self::WarmEntry => "warm_worm_nest_entry",
            Self::Done => "done",
        }
    }

    const fn duration(self) -> Duration {
        match self {
            Self::Warmup => WARMUP_DURATION,
            Self::Courtyard | Self::LookingSouth | Self::SurfaceCove => Duration::from_secs(3),
            Self::NorthWalk | Self::WormNest => Duration::from_secs(4),
            Self::FirstEntry | Self::SurfaceReturn | Self::WarmEntry | Self::Done => Duration::ZERO,
        }
    }

    const fn next(self) -> Self {
        match self {
            Self::Warmup => Self::Courtyard,
            Self::Courtyard => Self::NorthWalk,
            Self::NorthWalk => Self::LookingSouth,
            Self::LookingSouth => Self::SurfaceCove,
            Self::SurfaceCove => Self::FirstEntry,
            Self::FirstEntry => Self::WormNest,
            Self::WormNest => Self::SurfaceReturn,
            Self::SurfaceReturn => Self::WarmEntry,
            Self::WarmEntry | Self::Done => Self::Done,
        }
    }

    /// World-space placement anchors, resolved once from Basin-local staging points.
    fn placement(self, areas: &Areas) -> Option<(Vec3, f32, f32)> {
        match self {
            Self::Courtyard => Some((
                world_point(areas, AreaId::NivalisBasin, Vec3::new(3.8, 2.0, -4.5)),
                0.25,
                0.25,
            )),
            Self::NorthWalk => Some((
                world_point(areas, AreaId::NivalisBasin, Vec3::new(0.0, 2.0, -16.0)),
                0.0,
                0.22,
            )),
            Self::LookingSouth => Some((
                world_point(areas, AreaId::NivalisBasin, Vec3::new(0.0, 2.0, -55.0)),
                std::f32::consts::PI,
                0.22,
            )),
            Self::SurfaceCove => Some((
                campaign_sites::worm_nest_return_probe(areas),
                std::f32::consts::FRAC_PI_2,
                0.22,
            )),
            _ => None,
        }
    }

    const fn portal(self) -> Option<(&'static str, AreaId)> {
        match self {
            Self::FirstEntry | Self::WarmEntry => Some(("worm_nest_entrance", AreaId::WormNest)),
            Self::SurfaceReturn => Some(("worm_nest_exit", AreaId::NivalisBasin)),
            _ => None,
        }
    }
}

#[derive(Resource)]
pub(super) struct BenchState {
    phase: BenchPhase,
    started_at: Option<Instant>,
    last_frame: Option<Instant>,
    samples_ms: Vec<f64>,
    placed: bool,
    transfer_started: Option<Instant>,
    saw_fade: bool,
}

impl Default for BenchState {
    fn default() -> Self {
        Self {
            phase: BenchPhase::Warmup,
            started_at: None,
            last_frame: None,
            samples_ms: Vec::with_capacity(2048),
            placed: false,
            transfer_started: None,
            saw_fade: false,
        }
    }
}

pub(super) fn drive(
    mut state: ResMut<BenchState>,
    mut players: Query<(Entity, &mut Player, &mut Dodge, &mut Transform), Without<FollowCamera>>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    spatial: SpatialQuery,
    game: Res<State<GameState>>,
    areas: Option<Res<Areas>>,
    targets: Query<(Entity, &PortalMouth)>,
    overlay: Query<&BackgroundColor, With<TransferOverlay>>,
    hud: Query<&Text, With<RegionText>>,
    camera: Query<&Transform, With<FollowCamera>>,
    mut shadows: Option<ResMut<DirectionalShadowPreference>>,
    key_lights: Query<(&DirectionalLight, &CascadeShadowConfig), With<SurfaceKeyLight>>,
    mut commands: Commands,
    #[cfg(feature = "diagnostics")] diagnostics: Option<Res<bevy::diagnostic::DiagnosticsStore>>,
    mut exit: MessageWriter<AppExit>,
) {
    if let Some((target, destination)) = state.phase.portal() {
        let Ok((_, player, _, pose)) = players.single() else {
            return;
        };
        drive_transfer(
            &mut state,
            *game.get(),
            player,
            pose.translation,
            target,
            destination,
            &targets,
            &overlay,
            &hud,
            &camera,
            &mut commands,
            &mut exit,
        );
        return;
    }
    if *game.get() != GameState::Playing {
        return;
    }
    // Catalogs publish `Areas` before `Playing`, but `drive` is scheduled
    // unconditionally from `Boot` so its parameter must be optional.
    let Some(areas) = areas.as_deref() else {
        return;
    };
    let Ok(mut player) = players.single_mut() else {
        return;
    };
    if matches!(state.phase, BenchPhase::Done) {
        keys.release(KeyCode::KeyW);
        return;
    }

    if state.started_at.is_none() {
        info!(
            "BENCH: VSync off (PresentMode::AutoNoVsync); frame stats are uncapped, not player-facing frame pacing"
        );
        select_bench_shadow_preset(shadows.as_deref_mut());
    } else if state.phase.placement(areas).is_some() {
        // Only the placed phases measure the surface. Warmup is left out so
        // the preset has applied before the first check.
        assert_bench_shadow_preset(shadows.as_deref(), &key_lights);
    }
    let now = Instant::now();
    let started_at = *state.started_at.get_or_insert(now);
    let elapsed = now.duration_since(started_at);

    if let Some(prev) = state.last_frame.replace(now)
        && !matches!(state.phase, BenchPhase::Warmup)
    {
        state
            .samples_ms
            .push(now.duration_since(prev).as_secs_f64() * 1000.0);
    }

    if !state.placed
        && let Some((anchor, yaw, pitch)) = state.phase.placement(areas)
    {
        let (entity, ref mut controller, ref mut dodge, ref mut transform) = player;
        let filter = SpatialQueryFilter::from_excluded_entities([entity]);
        let probe = anchor + Vec3::Y * 4.0;
        let ground_y = walkable_height(&spatial, &filter, probe, 15.0, PLAYER_GROUND_OFFSET)
            .unwrap_or(anchor.y);
        controller.respawn(dodge, transform, Vec3::new(anchor.x, ground_y, anchor.z));
        orbit.yaw = yaw;
        orbit.pitch = pitch;
        state.placed = true;
        // Drop the teleport/setup frame sample so phase stats measure steady camera + movement.
        state.samples_ms.clear();
        state.last_frame = None;
        return;
    }

    apply_phase_controls(state.phase, elapsed, &mut orbit, &mut keys);

    if elapsed >= state.phase.duration() {
        if !matches!(state.phase, BenchPhase::Warmup) {
            log_phase_stats(
                state.phase.name(),
                &state.samples_ms,
                #[cfg(feature = "diagnostics")]
                diagnostics.as_deref(),
            );
        }
        advance_phase(&mut state, now);
        keys.release(KeyCode::KeyW);
        if matches!(state.phase, BenchPhase::Done) {
            exit.write(AppExit::Success);
        }
    }
}

fn drive_transfer(
    state: &mut BenchState,
    game: GameState,
    player: &Player,
    position: Vec3,
    target: &str,
    destination: AreaId,
    targets: &Query<(Entity, &PortalMouth)>,
    overlay: &Query<&BackgroundColor, With<TransferOverlay>>,
    hud: &Query<&Text, With<RegionText>>,
    camera: &Query<&Transform, With<FollowCamera>>,
    commands: &mut Commands,
    exit: &mut MessageWriter<AppExit>,
) {
    let now = Instant::now();
    let Some(started) = state.transfer_started else {
        let entity = targets
            .iter()
            .find_map(|(entity, mouth)| (mouth.key.as_str() == target).then_some(entity))
            .expect("the benchmark starts each transfer in its source Area");
        commands.trigger(UseDungeonTarget(entity));
        state.transfer_started = Some(now);
        return;
    };
    let elapsed = now.duration_since(started);
    assert!(
        elapsed < TRANSFER_BACKSTOP,
        "benchmark transfer {} timed out",
        state.phase.name()
    );
    state.saw_fade |= overlay
        .single()
        .is_ok_and(|background| background.0.alpha() >= 0.99);
    if game != GameState::Playing || player.area != destination || !player.grounded {
        return;
    }
    assert!(
        state.saw_fade,
        "destination build must be covered by the fade"
    );
    let label = if destination == AreaId::NivalisBasin {
        "WORM NEST"
    } else {
        "THE WORM NEST"
    };
    assert_eq!(hud.single().expect("world HUD").as_str(), label);
    let camera = camera.single().expect("follow camera");
    assert!(
        camera.translation.distance(position) < 9.0,
        "camera must follow the new landing"
    );
    info!(
        "BENCH TRANSFER {}: {:.1} ms to first playable frame",
        state.phase.name(),
        elapsed.as_secs_f64() * 1000.0
    );
    advance_phase(state, now);
    if matches!(state.phase, BenchPhase::Done) {
        exit.write(AppExit::Success);
    }
}

fn advance_phase(state: &mut BenchState, now: Instant) {
    state.phase = state.phase.next();
    state.started_at = Some(now);
    state.last_frame = None;
    state.samples_ms.clear();
    state.placed = false;
    state.transfer_started = None;
    state.saw_fade = false;
}

fn apply_phase_controls(
    phase: BenchPhase,
    elapsed: Duration,
    orbit: &mut Orbit,
    keys: &mut ButtonInput<KeyCode>,
) {
    let seconds = elapsed.as_secs_f32();
    match phase {
        BenchPhase::Courtyard => {
            keys.release(KeyCode::KeyW);
            orbit.yaw = 0.25 + (seconds * 0.9).sin() * 0.7;
        }
        BenchPhase::NorthWalk | BenchPhase::LookingSouth => {
            keys.press(KeyCode::KeyW);
        }
        BenchPhase::SurfaceCove => {
            keys.release(KeyCode::KeyW);
            orbit.yaw = std::f32::consts::FRAC_PI_2 + (seconds * 0.85).sin() * 0.3;
        }
        BenchPhase::WormNest => {
            keys.release(KeyCode::KeyW);
            orbit.yaw = (seconds * 0.85).sin() * 0.3;
        }
        _ => {
            keys.release(KeyCode::KeyW);
        }
    }
}

/// Smoke runs load an isolated config, so a saved shadow quality never
/// reaches the benchmark. The environment variable selects the preset for
/// this run instead; unset keeps the High default. Logs the preset in effect.
fn select_bench_shadow_preset(mut preference: Option<&mut DirectionalShadowPreference>) {
    if let Some(quality) = directional_shadows_env_override()
        && let Some(preference) = preference.as_deref_mut()
    {
        preference.0 = quality;
    }
    let quality = preference.map_or(DirectionalShadowQuality::default(), |preference| {
        preference.0
    });
    info!(
        "BENCH: directional shadows = {} (override with PLUTONIAN_DIRECTIONAL_SHADOWS)",
        quality.config_value()
    );
}

/// Fails unless exactly one surface key light is live and carries the selected
/// preset, so a benchmark run can never silently measure the wrong quality.
/// Call only during surface phases; interiors have no key light.
fn assert_bench_shadow_preset(
    preference: Option<&DirectionalShadowPreference>,
    key_lights: &Query<(&DirectionalLight, &CascadeShadowConfig), With<SurfaceKeyLight>>,
) {
    let (light, cascade) = key_lights
        .single()
        .expect("a surface phase has exactly one surface key light");
    let quality = preference.map_or(DirectionalShadowQuality::default(), |preference| {
        preference.0
    });
    let (shadow_maps_enabled, contact_shadows_enabled) = directional_shadow_flags(quality);
    assert_eq!(
        (light.shadow_maps_enabled, light.contact_shadows_enabled),
        (shadow_maps_enabled, contact_shadows_enabled),
        "bench key light shadow flags must match the selected preset"
    );
    assert!(
        cascade_eq(cascade, &cascade_for_quality(quality)),
        "bench key light cascades must match the selected preset"
    );
}

fn log_phase_stats(
    name: &str,
    samples_ms: &[f64],
    #[cfg(feature = "diagnostics")] diagnostics: Option<&bevy::diagnostic::DiagnosticsStore>,
) {
    if !samples_ms.is_empty() {
        let mut sorted = samples_ms.to_vec();
        sorted.sort_by(f64::total_cmp);
        let count = sorted.len();
        let count_f64 = u32::try_from(count)
            .map(f64::from)
            .expect("bench frame count fits in u32");
        let mean = sorted.iter().sum::<f64>() / count_f64;
        let fps = if mean > 0.0 { 1000.0 / mean } else { 0.0 };
        info!(
            "BENCH PHASE {name}: count={}, mean={:.3}ms ({:.1} fps), p50={:.3}ms, p95={:.3}ms, p99={:.3}ms, max={:.3}ms",
            count,
            mean,
            fps,
            percentile(&sorted, 0.50),
            percentile(&sorted, 0.95),
            percentile(&sorted, 0.99),
            sorted[count - 1],
        );
    }
    #[cfg(feature = "diagnostics")]
    if let Some(diagnostics) = diagnostics {
        let summary = super::collect_gpu_passes(diagnostics)
            .into_iter()
            .take(6)
            .map(|(path, smoothed, _)| {
                let short = path
                    .strip_prefix("render/")
                    .and_then(|rest| rest.strip_suffix("/elapsed_gpu"))
                    .unwrap_or(&path);
                format!("{short}={smoothed:.3}ms")
            })
            .collect::<Vec<_>>()
            .join(", ");
        if !summary.is_empty() {
            info!("BENCH PHASE {name} GPU: {summary}");
        }
    }
}
