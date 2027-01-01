use super::{
    FRAME_STEP, OutputDir, SETTLE_FRAMES, capture_to, fail, place_player,
    runner::{DriverSystems, track},
};
use crate::{
    attributes::MAX_RANK,
    content::{ItemKind, Items},
    desktop_automation::percentile,
    equipment::Equipment,
    inventory::Inventory,
    lantern::LanternState,
    player::{Dodge, Player},
    weapon::WeaponStance,
    world::AreaId,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, input::ButtonInput, input::keyboard::KeyCode,
    prelude::*, render::view::screenshot::Screenshot,
};
use std::time::{Duration, Instant};

/// Default camera pitch for an arbitrary view, in degrees.
///
/// The built-in approach views sit near 0.12 rad (about 6 degrees);
/// this is the CLI default when a view omits `pitch`.
pub(super) const DEFAULT_PITCH_DEGREES: f32 = 6.0;
pub(super) const DEFAULT_DISTANCE_M: f32 = 7.5;
/// Default elevation the downward ground probe starts from, in metres.
pub(super) const DEFAULT_PROBE_Y: f32 = 3.0;
const BEARING_TARGET_DISTANCE_M: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Direction {
    Look { x: f32, z: f32 },
    Bearing { degrees: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LanternOption {
    Off,
    On,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct ArbitraryView {
    pub(super) file: String,
    pub(super) spot_x: f32,
    pub(super) spot_z: f32,
    pub(super) direction: Direction,
    pub(super) probe_y: f32,
    pub(super) pitch_degrees: f32,
    pub(super) distance_m: f32,
    pub(super) settle: Duration,
    pub(super) player: PlayerDisplay,
    pub(super) orbit_yaw_offset_degrees: Option<f32>,
    pub(super) lantern: Option<LanternOption>,
    pub(super) equip: Vec<ItemKind>,
    pub(super) measure_frames: u32,
    pub(super) clear_enemies: bool,
}

/// Whether a view shows the player and everything they wear or carry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum PlayerDisplay {
    #[default]
    Shown,
    Hidden,
}

impl ArbitraryView {
    fn spot(&self) -> Vec3 {
        Vec3::new(self.spot_x, self.probe_y, self.spot_z)
    }

    fn target(&self) -> Vec3 {
        let spot = self.spot();
        match self.direction {
            Direction::Look { x, z } => Vec3::new(x, self.probe_y, z),
            Direction::Bearing { degrees } => {
                let forward = Quat::from_rotation_y(-degrees.to_radians()) * Vec3::NEG_Z;
                spot + forward * BEARING_TARGET_DISTANCE_M
            }
        }
    }
}

/// The runtime view table for one `--view` run, in flag order.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub(super) struct ArbitraryViews(pub(super) Vec<ArbitraryView>);

/// Progress through the views of one run, in flag order. The first
/// action places the first view; a saved start reaches it through
/// startup's one checkpoint load, so re-entering Playing never
/// restarts the tour.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    WaitPlaying,
    Settle { index: usize, remaining: Duration },
    Measure { index: usize, remaining: u32 },
    WaitCapture { index: usize, entity: Entity },
}

/// Installs the arbitrary-view driver and its typed progress.
pub(super) fn install(app: &mut App) {
    track(app, Step::WaitPlaying);
    app.add_systems(PreUpdate, drive.in_set(DriverSystems::PlayingInput));
}

pub(super) fn default_settle() -> Duration {
    FRAME_STEP * u32::from(SETTLE_FRAMES)
}

/// Help for `--view`; keep it in step with [`parse_view`].
pub(super) const VIEW_USAGE: &str = "<spec>  Capture one Nivalis Basin spot per flag, e.g. --view \"file=bat-cave.png;spot=-24,200;bearing=90;pitch=0\".\n\
    \x20   spec fields are ';'-separated key=value: file=<name.png> (a plain file name); spot=<x,z> (metres); plus exactly one of look=<x,z> (metres) or bearing=<degrees> (0 looks north, 90 east).\n\
    \x20   Optional: pitch=<degrees> (not negative, default 6), distance=<metres> (positive, default 7.5), settle=<seconds> (not negative, default settled frames), probe_y=<metres> (default 3.0; lower inside roofed interiors, higher on elevated ledges), player=<shown|hidden> (default shown; hidden also hides everything worn or carried),\n\
    \x20   orbit_yaw=<degrees> (added to the camera's yaw), lantern=<on|off> (carry the restored lantern, lit or unlit), equip=<item-id,...> (item catalog ids; replaces the equipment, weapon holstered),\n\
    \x20   measure_frames=<frames> (whole number, default 0; above 0 prints frame times before the capture and uncaps the frame rate), clear_enemies=<true|false|1|0> (default false; despawns every enemy).";

/// Parse one `--view` specification.
///
/// The specification is `;`-separated `key=value` fields: required
/// `file`, `spot=<x,z>`, and exactly one of `look=<x,z>` or
/// `bearing=<degrees>`; optional `pitch` (degrees), `distance`
/// (metres), `probe_y` (the elevation in metres the downward
/// ground probe starts from), `settle` (seconds), and
/// `player=<shown|hidden>`, defaulting
/// to [`DEFAULT_PITCH_DEGREES`], [`DEFAULT_DISTANCE_M`],
/// [`DEFAULT_PROBE_Y`], and the current `SETTLE_FRAMES`
/// behaviour, and shown respectively. Every error names the offending view
/// specification and field.
pub(super) fn parse_view(spec: &str) -> Result<ArbitraryView, String> {
    let mut file: Option<String> = None;
    let mut spot: Option<(f32, f32)> = None;
    let mut look: Option<(f32, f32)> = None;
    let mut bearing: Option<f32> = None;
    let mut pitch_degrees: Option<f32> = None;
    let mut distance_m: Option<f32> = None;
    let mut probe_y: Option<f32> = None;
    let mut settle: Option<Duration> = None;
    let mut player: Option<PlayerDisplay> = None;
    let mut orbit_yaw_offset_degrees: Option<f32> = None;
    let mut lantern: Option<LanternOption> = None;
    let mut equip: Vec<ItemKind> = Vec::new();
    let mut measure_frames: u32 = 0;
    let mut clear_enemies = false;
    for segment in spec.split(';') {
        let segment = segment.trim();
        if segment.is_empty() {
            return Err(view_error(spec, "empty field"));
        }
        let Some((key, value)) = segment.split_once('=') else {
            return Err(view_error(
                spec,
                &format!("field '{segment}' must be key=value"),
            ));
        };
        let (key, value) = (key.trim(), value.trim());
        if value.is_empty() {
            return Err(view_error(spec, &format!("field '{key}' requires a value")));
        }
        match key {
            "file" => {
                if file.is_some() {
                    return Err(view_error(spec, "duplicate field 'file'"));
                }
                file = Some(parse_file(value, spec)?);
            }
            "spot" => {
                if spot.is_some() {
                    return Err(view_error(spec, "duplicate field 'spot'"));
                }
                spot = Some(parse_xy(value, "spot", spec)?);
            }
            "look" => {
                if look.is_some() {
                    return Err(view_error(spec, "duplicate field 'look'"));
                }
                look = Some(parse_xy(value, "look", spec)?);
            }
            "bearing" => {
                if bearing.is_some() {
                    return Err(view_error(spec, "duplicate field 'bearing'"));
                }
                bearing = Some(parse_finite(value, "bearing", spec)?);
            }
            "pitch" => {
                if pitch_degrees.is_some() {
                    return Err(view_error(spec, "duplicate field 'pitch'"));
                }
                let pitch = parse_finite(value, "pitch", spec)?;
                if pitch < 0.0 {
                    return Err(view_error(
                        spec,
                        &format!("field 'pitch' must not be negative (got '{value}')"),
                    ));
                }
                pitch_degrees = Some(pitch);
            }
            "distance" => {
                if distance_m.is_some() {
                    return Err(view_error(spec, "duplicate field 'distance'"));
                }
                let distance = parse_finite(value, "distance", spec)?;
                if distance <= 0.0 {
                    return Err(view_error(
                        spec,
                        &format!("field 'distance' must be positive (got '{value}')"),
                    ));
                }
                distance_m = Some(distance);
            }
            "probe_y" => {
                if probe_y.is_some() {
                    return Err(view_error(spec, "duplicate field 'probe_y'"));
                }
                probe_y = Some(parse_finite(value, "probe_y", spec)?);
            }
            "settle" => {
                if settle.is_some() {
                    return Err(view_error(spec, "duplicate field 'settle'"));
                }
                settle = Some(parse_settle(value, spec)?);
            }
            "player" => {
                if player.is_some() {
                    return Err(view_error(spec, "duplicate field 'player'"));
                }
                player = Some(parse_player(value, spec)?);
            }
            "orbit_yaw" => {
                if orbit_yaw_offset_degrees.is_some() {
                    return Err(view_error(spec, "duplicate field 'orbit_yaw'"));
                }
                orbit_yaw_offset_degrees = Some(parse_finite(value, "orbit_yaw", spec)?);
            }
            "lantern" => {
                if lantern.is_some() {
                    return Err(view_error(spec, "duplicate field 'lantern'"));
                }
                lantern = Some(parse_lantern(value, spec)?);
            }
            "equip" => parse_equip(value, spec, &mut equip)?,
            "measure_frames" => {
                measure_frames = value.parse::<u32>().map_err(|_| {
                    view_error(
                        spec,
                        &format!("field 'measure_frames' must be an integer (got '{value}')"),
                    )
                })?;
            }
            "clear_enemies" => clear_enemies = parse_bool(value, "clear_enemies", spec)?,
            other => {
                return Err(view_error(spec, &format!("unknown field '{other}'")));
            }
        }
    }
    let file = file.ok_or_else(|| view_error(spec, "missing required field 'file'"))?;
    let (spot_x, spot_z) = spot.ok_or_else(|| view_error(spec, "missing required field 'spot'"))?;
    let direction = resolve_direction(look, bearing, spec)?;
    Ok(ArbitraryView {
        file,
        spot_x,
        spot_z,
        direction,
        probe_y: probe_y.unwrap_or(DEFAULT_PROBE_Y),
        pitch_degrees: pitch_degrees.unwrap_or(DEFAULT_PITCH_DEGREES),
        distance_m: distance_m.unwrap_or(DEFAULT_DISTANCE_M),
        settle: settle.unwrap_or_else(default_settle),
        player: player.unwrap_or_default(),
        orbit_yaw_offset_degrees,
        lantern,
        equip,
        measure_frames,
        clear_enemies,
    })
}

fn resolve_direction(
    look: Option<(f32, f32)>,
    bearing: Option<f32>,
    spec: &str,
) -> Result<Direction, String> {
    match (look, bearing) {
        (Some(_), Some(_)) => Err(view_error(
            spec,
            "give exactly one of 'look' and 'bearing', not both",
        )),
        (Some((x, z)), None) => Ok(Direction::Look { x, z }),
        (None, Some(degrees)) => Ok(Direction::Bearing { degrees }),
        (None, None) => Err(view_error(
            spec,
            "missing camera direction: give 'look' or 'bearing'",
        )),
    }
}

fn parse_lantern(value: &str, spec: &str) -> Result<LanternOption, String> {
    match value {
        "on" => Ok(LanternOption::On),
        "off" => Ok(LanternOption::Off),
        other => Err(view_error(
            spec,
            &format!("field 'lantern' must be 'on' or 'off' (got '{other}')"),
        )),
    }
}

fn parse_equip(value: &str, spec: &str, equip: &mut Vec<ItemKind>) -> Result<(), String> {
    for id in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let item = ItemKind::parse(id)
            .map_err(|err| view_error(spec, &format!("field 'equip': {err}")))?;
        equip.push(item);
    }
    Ok(())
}

fn parse_bool(value: &str, field: &str, spec: &str) -> Result<bool, String> {
    match value {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        other => Err(view_error(
            spec,
            &format!("field '{field}' must be true or false (got '{other}')"),
        )),
    }
}

fn view_error(spec: &str, message: &str) -> String {
    format!("Invalid --view '{spec}': {message}")
}

fn parse_file(value: &str, spec: &str) -> Result<String, String> {
    if value.contains('/')
        || value.contains('\\')
        || value.contains(':')
        || value == "."
        || value == ".."
    {
        return Err(view_error(
            spec,
            &format!("field 'file' must be a plain file name (got '{value}')"),
        ));
    }
    Ok(value.to_owned())
}

fn parse_xy(value: &str, field: &str, spec: &str) -> Result<(f32, f32), String> {
    let mut parts = value.split(',');
    let (Some(x), Some(z), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(view_error(
            spec,
            &format!("field '{field}' must be '<x,z>' (got '{value}')"),
        ));
    };
    Ok((
        parse_finite(x.trim(), field, spec)?,
        parse_finite(z.trim(), field, spec)?,
    ))
}

fn parse_finite(value: &str, field: &str, spec: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or_else(|| {
            view_error(
                spec,
                &format!("field '{field}' must be a finite number (got '{value}')"),
            )
        })
}

fn parse_settle(value: &str, spec: &str) -> Result<Duration, String> {
    let seconds = parse_finite(value, "settle", spec)?;
    if seconds < 0.0 {
        return Err(view_error(
            spec,
            &format!("field 'settle' must not be negative (got '{value}')"),
        ));
    }
    Duration::try_from_secs_f32(seconds).map_err(|_| {
        view_error(
            spec,
            &format!("field 'settle' is out of range (got '{value}')"),
        )
    })
}

fn parse_player(value: &str, spec: &str) -> Result<PlayerDisplay, String> {
    match value {
        "shown" => Ok(PlayerDisplay::Shown),
        "hidden" => Ok(PlayerDisplay::Hidden),
        _ => Err(view_error(
            spec,
            &format!("field 'player' must be 'shown' or 'hidden' (got '{value}')"),
        )),
    }
}

#[derive(SystemParam)]
struct ArbitraryShotDrive<'w, 's> {
    step: ResMut<'w, Step>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, crate::camera::Orbit>,
    spatial: SpatialQuery<'w, 's>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    out_dir: Res<'w, OutputDir>,
    views: Res<'w, ArbitraryViews>,
    items: Res<'w, Items>,
    enemies: Query<'w, 's, Entity, With<crate::enemy::Enemy>>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
            &'static mut Inventory,
            &'static mut Equipment,
            &'static mut WeaponStance,
            &'static mut LanternState,
        ),
    >,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

fn drive(
    mut drive: ArbitraryShotDrive,
    mut last_sample: Local<Option<Instant>>,
    mut samples_ms: Local<Vec<f64>>,
) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    match *drive.step {
        Step::WaitPlaying => {
            drive.keys.release(KeyCode::Enter);
            if drive.views.0.is_empty() {
                fail(
                    &mut drive.exit,
                    "Arbitrary capture requires at least one --view",
                );
                return;
            }
            place_view(&mut drive, &filter, 0);
            *drive.step = Step::Settle {
                index: 0,
                remaining: drive.views.0[0].settle,
            };
        }
        Step::Settle { index, remaining } if remaining > Duration::ZERO => {
            *drive.step = Step::Settle {
                index,
                remaining: remaining.saturating_sub(FRAME_STEP),
            };
        }
        Step::Settle { index, .. } => {
            let frames = drive.views.0[index].measure_frames;
            if frames > 0 {
                samples_ms.clear();
                *last_sample = Some(Instant::now());
                *drive.step = Step::Measure {
                    index,
                    remaining: frames,
                };
            } else {
                let entity = capture_to(
                    &mut drive.commands,
                    &drive.out_dir.0,
                    &drive.views.0[index].file,
                );
                *drive.step = Step::WaitCapture { index, entity };
            }
        }
        Step::Measure { index, remaining } => {
            let now = Instant::now();
            if let Some(previous) = last_sample.replace(now) {
                samples_ms.push(now.duration_since(previous).as_secs_f64() * 1_000.0);
            }
            if remaining > 1 {
                *drive.step = Step::Measure {
                    index,
                    remaining: remaining - 1,
                };
            } else {
                log_frame_stats(&drive.views.0[index].file, &samples_ms);
                samples_ms.clear();
                *last_sample = None;
                let entity = capture_to(
                    &mut drive.commands,
                    &drive.out_dir.0,
                    &drive.views.0[index].file,
                );
                *drive.step = Step::WaitCapture { index, entity };
            }
        }
        Step::WaitCapture { index, entity } if drive.captures.get(entity).is_err() => {
            if index + 1 < drive.views.0.len() {
                let next = index + 1;
                place_view(&mut drive, &filter, next);
                *drive.step = Step::Settle {
                    index: next,
                    remaining: drive.views.0[next].settle,
                };
            } else {
                drive.exit.write(AppExit::Success);
            }
        }
        _ => {}
    }
}

fn place_view(drive: &mut ArbitraryShotDrive, filter: &SpatialQueryFilter, index: usize) {
    let view = &drive.views.0[index];
    if view.clear_enemies {
        for enemy in &drive.enemies {
            drive.commands.entity(enemy).despawn();
        }
    }
    let (entity, player, dodge, transform, inventory, equipment, stance, lantern) =
        &mut *drive.player;
    // Descendants inherit this, which covers worn and carried models.
    drive.commands.entity(*entity).insert(match view.player {
        PlayerDisplay::Shown => Visibility::Inherited,
        PlayerDisplay::Hidden => Visibility::Hidden,
    });
    place_player(
        &drive.spatial,
        filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        AreaId::NivalisBasin,
        view.spot(),
        view.target(),
        view.pitch_degrees.to_radians(),
        view.distance_m,
    );
    if let Some(offset) = view.orbit_yaw_offset_degrees {
        drive.orbit.yaw += offset.to_radians();
    }
    if let Some(option) = view.lantern {
        let lit = option == LanternOption::On;
        **lantern = LanternState {
            owned: true,
            restored: true,
            ever_lit: lit,
            lit,
        };
    }
    if !view.equip.is_empty() {
        **equipment = Equipment::default();
        for &item in &view.equip {
            let _ = inventory.add(item, 1, &drive.items);
            let _ = equipment.equip(inventory, item, MAX_RANK, MAX_RANK, &drive.items);
        }
        **stance = WeaponStance::Holstered;
    }
}

fn log_frame_stats(file: &str, samples_ms: &[f64]) {
    if samples_ms.is_empty() {
        return;
    }
    let mut sorted = samples_ms.to_vec();
    sorted.sort_by(f64::total_cmp);
    let count = sorted.len();
    let count_f64 = f64::from(u32::try_from(count).expect("sample count fits in u32"));
    let mean = sorted.iter().sum::<f64>() / count_f64;
    let fps = if mean > 0.0 { 1_000.0 / mean } else { 0.0 };
    let p50 = percentile(&sorted, 0.50);
    let p95 = percentile(&sorted, 0.95);
    let p99 = percentile(&sorted, 0.99);
    println!(
        "FRAME_TIME {file} count={count} mean={mean:.3}ms ({fps:.1} fps) p50={p50:.3}ms p95={p95:.3}ms p99={p99:.3}ms"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(direction: Direction) -> ArbitraryView {
        ArbitraryView {
            file: "bat-cave.png".into(),
            spot_x: -18.0,
            spot_z: 200.0,
            direction,
            probe_y: DEFAULT_PROBE_Y,
            pitch_degrees: DEFAULT_PITCH_DEGREES,
            distance_m: DEFAULT_DISTANCE_M,
            settle: default_settle(),
            player: PlayerDisplay::default(),
            orbit_yaw_offset_degrees: None,
            lantern: None,
            equip: Vec::new(),
            measure_frames: 0,
            clear_enemies: false,
        }
    }

    #[test]
    fn parse_view_rejects_malformed_values() {
        for spec in [
            "file=a.png;spot=0,0;bearing=0;player=",
            "file=a.png;spot=0,0;bearing=0;player=gone",
            "file=a.png;spot=0,0;bearing=0;player=hidden;player=shown",
            "file=a.png;spot=0,0;bearing=0;lantern=maybe",
            "file=a.png;spot=0,0;bearing=0;clear_enemies=yes",
            "file=a.png;spot=0,0;bearing=0;measure_frames=abc",
        ] {
            let error = parse_view(spec).expect_err(spec);
            assert!(error.contains(spec), "{error}");
        }
    }

    #[test]
    fn view_target_resolves_bearing_look_and_probe_elevation() {
        // Bearing 90 targets east (+X) across the chamber; bearing 0 north (-Z).
        let east = view(Direction::Bearing { degrees: 90.0 }).target();
        assert!((east.x - (-18.0 + BEARING_TARGET_DISTANCE_M)).abs() < 0.001);
        assert!((east.z - 200.0).abs() < 0.001);
        let north = view(Direction::Bearing { degrees: 0.0 }).target();
        assert!((north.x - -18.0).abs() < 0.001);
        assert!((north.z - (200.0 - BEARING_TARGET_DISTANCE_M)).abs() < 0.001);
        let look = view(Direction::Look { x: -13.0, z: 203.0 }).target();
        assert_eq!((look.x, look.z), (-13.0, 203.0));
        for probe_y in [0.5, 18.0, -1.46] {
            for direction in [
                Direction::Look { x: -13.0, z: 203.0 },
                Direction::Bearing { degrees: 90.0 },
            ] {
                let mut candidate = view(direction);
                candidate.probe_y = probe_y;
                assert_eq!(candidate.spot().y, probe_y);
                assert_eq!(candidate.target().y, probe_y);
            }
        }
    }
}
