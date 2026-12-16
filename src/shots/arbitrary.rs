use super::{FRAME_STEP, OutputDir, SETTLE_FRAMES, ShotStep, capture_to, fail, place_player};
use crate::{
    player::{Dodge, Player},
    world::Area,
};
use avian3d::prelude::{SpatialQuery, SpatialQueryFilter};
use bevy::{
    app::AppExit, ecs::system::SystemParam, input::ButtonInput, input::keyboard::KeyCode,
    prelude::*, render::view::screenshot::Screenshot,
};
use std::time::Duration;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Settle { index: usize, remaining: Duration },
    WaitCapture { index: usize, entity: Entity },
}

pub(super) fn default_settle() -> Duration {
    FRAME_STEP * u32::from(SETTLE_FRAMES)
}

/// Parse one `--view` specification.
///
/// The specification is `;`-separated `key=value` fields: required
/// `file`, `spot=<x,z>`, and exactly one of `look=<x,z>` or
/// `bearing=<degrees>`; optional `pitch` (degrees), `distance`
/// (metres), `probe_y` (the elevation in metres the downward
/// ground probe starts from), and `settle` (seconds), defaulting
/// to [`DEFAULT_PITCH_DEGREES`], [`DEFAULT_DISTANCE_M`],
/// [`DEFAULT_PROBE_Y`], and the current `SETTLE_FRAMES`
/// behaviour respectively. Every error names the offending view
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
            other => {
                return Err(view_error(spec, &format!("unknown field '{other}'")));
            }
        }
    }
    let file = file.ok_or_else(|| view_error(spec, "missing required field 'file'"))?;
    let (spot_x, spot_z) = spot.ok_or_else(|| view_error(spec, "missing required field 'spot'"))?;
    let direction = match (look, bearing) {
        (Some(_), Some(_)) => {
            return Err(view_error(
                spec,
                "give exactly one of 'look' and 'bearing', not both",
            ));
        }
        (Some((x, z)), None) => Direction::Look { x, z },
        (None, Some(degrees)) => Direction::Bearing { degrees },
        (None, None) => {
            return Err(view_error(
                spec,
                "missing camera direction: give 'look' or 'bearing'",
            ));
        }
    };
    Ok(ArbitraryView {
        file,
        spot_x,
        spot_z,
        direction,
        probe_y: probe_y.unwrap_or(DEFAULT_PROBE_Y),
        pitch_degrees: pitch_degrees.unwrap_or(DEFAULT_PITCH_DEGREES),
        distance_m: distance_m.unwrap_or(DEFAULT_DISTANCE_M),
        settle: settle.unwrap_or_else(default_settle),
    })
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

#[derive(SystemParam)]
pub(super) struct ArbitraryShotDrive<'w, 's> {
    step: ResMut<'w, ShotStep>,
    keys: ResMut<'w, ButtonInput<KeyCode>>,
    orbit: ResMut<'w, crate::camera::Orbit>,
    spatial: SpatialQuery<'w, 's>,
    captures: Query<'w, 's, (), With<Screenshot>>,
    out_dir: Res<'w, OutputDir>,
    views: Res<'w, ArbitraryViews>,
    player: Single<
        'w,
        's,
        (
            Entity,
            &'static mut Player,
            &'static mut Dodge,
            &'static mut Transform,
        ),
    >,
    commands: Commands<'w, 's>,
    exit: MessageWriter<'w, AppExit>,
}

pub(super) fn drive(mut drive: ArbitraryShotDrive) {
    let filter = SpatialQueryFilter::from_excluded_entities([drive.player.0]);
    match *drive.step {
        ShotStep::WaitPlaying => {
            drive.keys.release(KeyCode::Enter);
            if drive.views.0.is_empty() {
                fail(
                    &mut drive.exit,
                    "Arbitrary capture requires at least one --view",
                );
                return;
            }
            place_view(&mut drive, &filter, 0);
            *drive.step = ShotStep::Arbitrary(Step::Settle {
                index: 0,
                remaining: drive.views.0[0].settle,
            });
        }
        ShotStep::Arbitrary(Step::Settle { index, remaining }) if remaining > Duration::ZERO => {
            *drive.step = ShotStep::Arbitrary(Step::Settle {
                index,
                remaining: remaining.saturating_sub(FRAME_STEP),
            });
        }
        ShotStep::Arbitrary(Step::Settle { index, .. }) => {
            let entity = capture_to(
                &mut drive.commands,
                &drive.out_dir.0,
                &drive.views.0[index].file,
            );
            *drive.step = ShotStep::Arbitrary(Step::WaitCapture { index, entity });
        }
        ShotStep::Arbitrary(Step::WaitCapture { index, entity })
            if drive.captures.get(entity).is_err() =>
        {
            if index + 1 < drive.views.0.len() {
                let next = index + 1;
                place_view(&mut drive, &filter, next);
                *drive.step = ShotStep::Arbitrary(Step::Settle {
                    index: next,
                    remaining: drive.views.0[next].settle,
                });
            } else {
                drive.exit.write(AppExit::Success);
            }
        }
        _ => {}
    }
}

fn place_view(drive: &mut ArbitraryShotDrive, filter: &SpatialQueryFilter, index: usize) {
    let view = &drive.views.0[index];
    let (_, player, dodge, transform) = &mut *drive.player;
    place_player(
        &drive.spatial,
        filter,
        player,
        dodge,
        transform,
        &mut drive.orbit,
        Area::Surface,
        view.spot(),
        view.target(),
        view.pitch_degrees.to_radians(),
        view.distance_m,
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
        }
    }

    #[test]
    fn bearing_targets_ten_metres_east_of_the_spot_at_ninety_degrees() {
        // Bearing 90 matches the built-in Bat Cave approach views:
        // looking east (+X) across the chamber from the spot.
        let target = view(Direction::Bearing { degrees: 90.0 }).target();
        let expected_x = -18.0 + BEARING_TARGET_DISTANCE_M;
        assert!((target.x - expected_x).abs() < 0.001, "target was {target}");
        assert!((target.z - 200.0).abs() < 0.001, "target was {target}");
    }

    #[test]
    fn bearing_zero_targets_ten_metres_north_of_the_spot() {
        // NEG_Z forward at bearing 0, mirroring approach_view.
        let target = view(Direction::Bearing { degrees: 0.0 }).target();
        let expected_z = 200.0 - BEARING_TARGET_DISTANCE_M;
        assert!((target.x - -18.0).abs() < 0.001, "target was {target}");
        assert!((target.z - expected_z).abs() < 0.001, "target was {target}");
    }

    #[test]
    fn look_targets_the_given_point() {
        let target = view(Direction::Look { x: -13.0, z: 203.0 }).target();
        assert_eq!(target.x, -13.0);
        assert_eq!(target.z, 203.0);
    }

    #[test]
    fn spot_and_target_carry_the_probe_elevation() {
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

    #[test]
    fn parse_view_defaults_probe_y_when_omitted() {
        let parsed = parse_view("file=a.png;spot=0,0;look=1,1").expect("a valid view parses");
        assert_eq!(parsed.probe_y, DEFAULT_PROBE_Y);
    }

    #[test]
    fn parse_view_accepts_positive_and_negative_probe_y() {
        for (value, expected) in [("0.5", 0.5), ("18", 18.0), ("-1.46", -1.46)] {
            let spec = format!("file=a.png;spot=0,0;look=1,1;probe_y={value}");
            let parsed = parse_view(&spec).expect("a valid view parses");
            assert_eq!(parsed.probe_y, expected);
        }
    }

    #[test]
    fn parse_view_rejects_invalid_probe_y() {
        for (spec, fragment) in [
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=0.5;probe_y=18",
                "duplicate field 'probe_y'",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=",
                "field 'probe_y' requires a value",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=high",
                "field 'probe_y' must be a finite number",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=inf",
                "field 'probe_y' must be a finite number",
            ),
            (
                "file=a.png;spot=0,0;look=1,1;probe_y=NaN",
                "field 'probe_y' must be a finite number",
            ),
        ] {
            let error = parse_view(spec).expect_err("invalid probe_y is rejected");
            assert!(error.contains(spec), "error was {error}");
            assert!(error.contains(fragment), "error was {error}");
        }
    }
}
