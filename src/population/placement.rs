//! Where a workload's actors stand: a pure function of the workload and the seed.

use super::workload::Scenario;
use az::{CheckedAs, SaturatingAs};
use bevy::prelude::*;
use strum::{IntoStaticStr, VariantArray};

/// How far a seed may move an actor, as a fraction of the grid spacing.
/// Small enough that neighbours cannot swap places or overlap.
const JITTER: f32 = 0.1;
/// Each walker's two stops, relative to where it starts:
/// an aisle midway between grid columns.
const WALK_STOPS_M: [Vec2; 2] = [Vec2::new(2.0, 2.0), Vec2::new(2.0, -2.0)];
/// Lanes are this far apart, which leaves a gap beside each wall.
const LANE_WIDTH_M: f32 = 4.0;
const LANE_START_Z: f32 = -16.0;
const LANE_END_Z: f32 = -24.0;
/// The wall halfway along each lane: half its width and half its thickness.
pub(super) const LANE_WALL_HALF_M: Vec2 = Vec2::new(1.0, 0.2);

#[derive(Clone, Copy, Debug, PartialEq, Eq, IntoStaticStr, VariantArray)]
#[strum(serialize_all = "snake_case")]
pub(super) enum Kind {
    Idle,
    Walker,
    Pursuer,
    Waiting,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Placement {
    pub(super) kind: Kind,
    pub(super) at: Vec2,
    pub(super) yaw: f32,
    /// The stops of a walker's route, starting with where it stands.
    pub(super) stops: Vec<Vec2>,
}

/// SplitMix64, so placements depend on nothing but the seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `-1.0..1.0`.
    fn signed(&mut self) -> f32 {
        let bits = u32::try_from(self.next() >> 40).expect("24 bits fit in u32");
        bits.checked_as::<f32>().expect("24 bits fit in f32") / 8_388_608.0 - 1.0
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for last in (1..items.len()).rev() {
            let bound = u64::try_from(last).expect("an index fits in u64") + 1;
            let other = usize::try_from(self.next() % bound).expect("below the length");
            items.swap(last, other);
        }
    }
}

/// Grid points at least `inner_m` from the player, nearest first.
fn grid_outward(count: usize, inner_m: f32, spacing_m: f32) -> Vec<Vec2> {
    let needed = count.checked_as::<f32>().expect("a small population");
    // The radius of the disk that holds them all, with a margin for the grid's edge.
    let reach = (needed * spacing_m * spacing_m / std::f32::consts::PI + inner_m * inner_m).sqrt()
        + 2.0 * spacing_m;
    let steps = (reach / spacing_m).ceil().saturating_as::<i16>();
    let mut points: Vec<Vec2> = (-steps..=steps)
        .flat_map(|x| (-steps..=steps).map(move |z| Vec2::new(f32::from(x), f32::from(z))))
        .map(|cell| cell * spacing_m)
        .filter(|point| point.length() >= inner_m)
        .collect();
    points.sort_by(|a, b| {
        a.length_squared()
            .total_cmp(&b.length_squared())
            .then(a.to_angle().total_cmp(&b.to_angle()))
    });
    assert!(points.len() >= count, "the grid holds the population");
    points.truncate(count);
    points
}

pub(super) fn place(scenario: Scenario, seed: u64) -> Vec<Placement> {
    let mut rng = Rng(seed);
    match scenario {
        Scenario::Normal | Scenario::Unavailable(_) => Vec::new(),
        Scenario::Lanes { walkers } => {
            let first = -LANE_WIDTH_M * (f32::from(walkers) - 1.0) * 0.5;
            (0..walkers)
                .map(|lane| {
                    let x = first + LANE_WIDTH_M * f32::from(lane);
                    let at = Vec2::new(x, LANE_START_Z);
                    Placement {
                        kind: Kind::Walker,
                        at,
                        yaw: std::f32::consts::PI,
                        stops: vec![at, Vec2::new(x, LANE_END_Z)],
                    }
                })
                .collect()
        }
        Scenario::Crowd(crowd) => {
            let mut placements = Vec::new();
            let mut add = |kind: Kind, point: Vec2, spacing_m: f32, rng: &mut Rng| {
                let at = point + Vec2::new(rng.signed(), rng.signed()) * spacing_m * JITTER;
                placements.push(Placement {
                    kind,
                    at,
                    yaw: rng.signed() * std::f32::consts::PI,
                    stops: if kind == Kind::Walker {
                        vec![at, at + WALK_STOPS_M[0], at + WALK_STOPS_M[1]]
                    } else {
                        Vec::new()
                    },
                });
            };
            if let Some(near) = crowd.near {
                for (kind, count) in [(Kind::Pursuer, crowd.pursuers), (Kind::Idle, crowd.packed)] {
                    for point in grid_outward(usize::from(count), near.inner_m, near.spacing_m) {
                        add(kind, point, near.spacing_m, &mut rng);
                    }
                }
            }
            let mut kinds: Vec<Kind> = [
                (Kind::Idle, crowd.idle),
                (Kind::Walker, crowd.walkers),
                (Kind::Waiting, crowd.waiting),
            ]
            .into_iter()
            .flat_map(|(kind, count)| std::iter::repeat_n(kind, usize::from(count)))
            .collect();
            rng.shuffle(&mut kinds);
            let points = grid_outward(kinds.len(), crowd.from_m, super::workload::SPACING_M);
            for (kind, point) in kinds.into_iter().zip(points) {
                add(kind, point, super::workload::SPACING_M, &mut rng);
            }
            placements
        }
    }
}
