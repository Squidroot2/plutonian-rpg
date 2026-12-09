//! Real-time 4-phase walk benchmark covering Nivalis, the northern trail, and the worm nest.

use super::percentile;
use crate::{
    camera::Orbit,
    player::{Dodge, PLAYER_GROUND_OFFSET, Player},
    terrain::walkable_height,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{app::AppExit, prelude::*};
use std::time::{Duration, Instant};

const WARMUP_DURATION: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
enum BenchPhase {
    Warmup,
    Courtyard,
    NorthWalk,
    WormNest,
    LookingSouth,
    Done,
}

impl BenchPhase {
    const fn name(self) -> &'static str {
        match self {
            Self::Warmup => "warmup",
            Self::Courtyard => "courtyard",
            Self::NorthWalk => "north_walk",
            Self::WormNest => "worm_nest",
            Self::LookingSouth => "looking_south",
            Self::Done => "done",
        }
    }

    const fn duration(self) -> Duration {
        match self {
            Self::Warmup => WARMUP_DURATION,
            Self::Courtyard | Self::LookingSouth => Duration::from_secs(3),
            Self::NorthWalk | Self::WormNest => Duration::from_secs(4),
            Self::Done => Duration::ZERO,
        }
    }

    const fn next(self) -> Self {
        match self {
            Self::Warmup => Self::Courtyard,
            Self::Courtyard => Self::NorthWalk,
            Self::NorthWalk => Self::WormNest,
            Self::WormNest => Self::LookingSouth,
            Self::LookingSouth | Self::Done => Self::Done,
        }
    }

    const fn placement(self) -> Option<(Vec3, f32, f32)> {
        match self {
            Self::Courtyard => Some((Vec3::new(3.8, 2.0, -4.5), 0.25, 0.25)),
            Self::NorthWalk => Some((Vec3::new(0.0, 2.0, -16.0), 0.0, 0.22)),
            Self::WormNest => Some((Vec3::new(-23.0, 2.0, -50.0), 0.7, 0.25)),
            Self::LookingSouth => Some((Vec3::new(0.0, 2.0, -55.0), std::f32::consts::PI, 0.22)),
            Self::Warmup | Self::Done => None,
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
}

impl Default for BenchState {
    fn default() -> Self {
        Self {
            phase: BenchPhase::Warmup,
            started_at: None,
            last_frame: None,
            samples_ms: Vec::with_capacity(2048),
            placed: false,
        }
    }
}

pub(super) fn drive(
    mut state: ResMut<BenchState>,
    mut player: Single<(Entity, &mut Player, &mut Dodge, &mut Transform)>,
    mut orbit: ResMut<Orbit>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    spatial: SpatialQuery,
    #[cfg(feature = "diagnostics")] diagnostics: Option<Res<bevy::diagnostic::DiagnosticsStore>>,
    mut exit: MessageWriter<AppExit>,
) {
    if matches!(state.phase, BenchPhase::Done) {
        keys.release(KeyCode::KeyW);
        return;
    }

    if state.started_at.is_none() {
        info!(
            "BENCH: VSync off (PresentMode::AutoNoVsync); frame stats are uncapped, not player-facing frame pacing"
        );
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
        && let Some((anchor, yaw, pitch)) = state.phase.placement()
    {
        let (entity, ref mut controller, ref mut dodge, ref mut transform) = *player;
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
        state.phase = state.phase.next();
        state.started_at = Some(now);
        state.last_frame = Some(now);
        state.samples_ms.clear();
        state.placed = false;
        keys.release(KeyCode::KeyW);
        if matches!(state.phase, BenchPhase::Done) {
            exit.write(AppExit::Success);
        }
    }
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
        BenchPhase::WormNest => {
            if elapsed < Duration::from_secs(2) {
                keys.press(KeyCode::KeyW);
                orbit.yaw = 0.7;
            } else {
                keys.release(KeyCode::KeyW);
                let pan = (seconds - 2.0) / 2.0;
                orbit.yaw = 0.7 + pan * 0.5;
            }
        }
        BenchPhase::Warmup | BenchPhase::Done => {
            keys.release(KeyCode::KeyW);
        }
    }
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
