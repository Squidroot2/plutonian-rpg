//! The Nivalis Basin tour: a polyline followed at sprint speed, ignoring collision.

use bevy::prelude::*;

/// Points visited in order, as `(x, z, floor height)`.
///
/// It covers every outdoor Nivalis Basin location, then doubles back repeatedly
/// across the `x = 0`, `z = 256` and `z = 128` grid lines.
const SURFACE_TOUR: [(f32, f32, f32); 29] = [
    (4.0, 8.0, 0.0),
    (0.0, -55.0, 0.0),
    (-47.0, -66.5, 0.0),
    (0.0, -110.0, 0.0),
    (0.0, -16.0, 0.0),
    (0.0, 40.0, 0.0),
    (0.0, 80.0, 0.0),
    (14.0, 84.0, -1.8),
    (14.0, 150.0, -3.5),
    (14.0, 84.0, -1.8),
    (-40.0, 60.0, -1.5),
    (-111.0, 112.0, -1.5),
    (-111.5, 165.0, -1.5),
    (-60.0, 230.0, -1.5),
    (-110.0, 330.0, -1.5),
    (-50.0, 380.0, -1.5),
    (-100.0, 470.0, -1.5),
    (-109.0, 501.0, -1.5),
    (-100.0, 470.0, -1.5),
    (-50.0, 380.0, -1.5),
    (-60.0, 236.0, -1.5),
    // Reversals straddling grid lines.
    (-40.0, 276.0, -1.5),
    (-40.0, 236.0, -1.5),
    (-40.0, 276.0, -1.5),
    (-40.0, 236.0, -1.5),
    (-20.0, 200.0, -1.5),
    (20.0, 200.0, -1.5),
    (-20.0, 200.0, -1.5),
    (-60.0, 108.0, -1.5),
];

/// Where a traveler is after `distance` metres of the tour, with the
/// horizontal direction of travel. `None` once the tour is over.
pub(super) fn surface_tour(distance: f32) -> Option<(Vec3, Vec2)> {
    along(&SURFACE_TOUR, distance)
}

fn along(points: &[(f32, f32, f32)], distance: f32) -> Option<(Vec3, Vec2)> {
    let mut left = distance.max(0.0);
    for &[(x0, z0, y0), (x1, z1, y1)] in points.array_windows() {
        let step = Vec2::new(x1 - x0, z1 - z0);
        let length = step.length();
        if left < length {
            let position = Vec3::new(x0, y0, z0).lerp(Vec3::new(x1, y1, z1), left / length);
            return Some((position, step / length));
        }
        left -= length;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn following_the_route_crosses_segments_and_ends() {
        let points = [(0.0, 0.0, 0.0), (10.0, 0.0, 2.0), (10.0, 10.0, 2.0)];
        let (position, heading) = along(&points, 15.0).expect("on the second segment");
        assert_eq!(position, Vec3::new(10.0, 2.0, 5.0));
        assert_eq!(heading, Vec2::Y);
        assert!(along(&points, 20.0).is_none());
    }
}
