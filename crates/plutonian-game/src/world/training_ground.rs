//! Authored watch training ground fissure and crossing zones behind the Nivalis Barracks.
//!
//! Coordinates match `scripts/blender/training_ground.py` in Nivalis Basin-local
//! Bevy metres for the `Ice shelf` (`Y(Z) = -0.980 - 0.015 * Z` at Basin-local
//! `Z`). Shared by traversal checks (#730) and Find Your Footing drill
//! crediting (#732), which resolves the player's world position into this
//! frame before comparing. Any other reader holding a world position must
//! resolve into this frame first as well.

#![allow(
    dead_code,
    reason = "Shared authored training fissure boundaries for #730 and #732"
)]

use bevy::prelude::{Vec2, Vec3};

/// Number of restrained amber watch lamp fixtures (`Training trim watch lamp`) in the training yard.
pub const TRAINING_WATCH_LAMP_COUNT: usize = 8;

/// Depth of the flat fissure catch floor below the inclined `Ice shelf` top plane.
pub const FISSURE_DEPTH_M: f32 = 2.55;

/// Nivalis Basin `Ice shelf` elevation `Y(Z)` at Basin-local `z` (level east-to-west).
pub fn shelf_height_at_z(z: f32) -> f32 {
    -0.980 - 0.015 * z
}

/// Axis-aligned horizontal zone on the Nivalis Basin shelf in Basin-local `(X, Z)` metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceRect {
    pub min_x: f32,
    pub max_x: f32,
    pub min_z: f32,
    pub max_z: f32,
}

impl SurfaceRect {
    pub const fn contains_xz(self, point: Vec2) -> bool {
        point.x >= self.min_x
            && point.x <= self.max_x
            && point.y >= self.min_z
            && point.y <= self.max_z
    }

    pub const fn center(self) -> Vec2 {
        Vec2::new(
            (self.min_x + self.max_x) * 0.5,
            (self.min_z + self.max_z) * 0.5,
        )
    }
}

/// Authored crossing boundaries for one practice jump over the widening fissure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FissureCrossing {
    /// Grounded takeoff zone on the approach bank.
    pub takeoff: SurfaceRect,
    /// Clear open fissure span between takeoff and landing lips.
    pub gap: SurfaceRect,
    /// Grounded landing zone on the opposite bank.
    pub landing: SurfaceRect,
    /// Crossing lane centerline in Bevy Z.
    pub centerline_z: f32,
    /// Horizontal travel unit direction (`-1.0` westbound, `+1.0` eastbound).
    pub(crate) travel_dir_x: f32,
}

/// Narrow south crossing (3.0 m clear span, westbound) tuned for a comfortable walking jump.
pub const NARROW_CROSSING: FissureCrossing = FissureCrossing {
    takeoff: SurfaceRect {
        min_x: -24.0,
        max_x: -20.5,
        min_z: -18.5,
        max_z: -14.5,
    },
    gap: SurfaceRect {
        min_x: -27.0,
        max_x: -24.0,
        min_z: -18.5,
        max_z: -14.5,
    },
    landing: SurfaceRect {
        min_x: -36.0,
        max_x: -27.0,
        min_z: -18.5,
        max_z: -14.5,
    },
    centerline_z: -16.5,
    travel_dir_x: -1.0,
};

/// Wide north crossing (10.8 m clear span, eastbound) tuned so ordinary run jumps fall short
/// while forward sprint jumps from near the lip land on the east bank,
/// and earlier misses drop safely to the catch floor.
pub const WIDE_CROSSING: FissureCrossing = FissureCrossing {
    takeoff: SurfaceRect {
        min_x: -38.5,
        max_x: -33.4,
        min_z: -28.5,
        max_z: -24.5,
    },
    gap: SurfaceRect {
        min_x: -33.4,
        max_x: -22.6,
        min_z: -28.5,
        max_z: -24.5,
    },
    landing: SurfaceRect {
        min_x: -22.6,
        max_x: -13.5,
        min_z: -28.5,
        max_z: -24.5,
    },
    centerline_z: -26.5,
    travel_dir_x: 1.0,
};

/// Generous grounded practice zone around the base of the beacon tower
/// (`WorldLayout::beacon`) in the courtyard south of the Barracks,
/// for the run exercise of Orren's drill (#732).
pub const BEACON_PRACTICE_ZONE: SurfaceRect = SurfaceRect {
    min_x: -5.0,
    max_x: 3.0,
    min_z: -1.0,
    max_z: 9.0,
};

/// Generous grounded practice zone around the bullseye practice dummy
/// (`WorldLayout::dummy`) southeast of the beacon,
/// for the sprint and dodge exercises of Orren's drill (#732).
pub const DUMMY_PRACTICE_ZONE: SurfaceRect = SurfaceRect {
    min_x: 3.0,
    max_x: 11.0,
    min_z: 7.0,
    max_z: 15.0,
};

/// Generous arrival zone over the cleared training yard behind the Barracks,
/// including the gear bench, approach slabs, both crossings, and the walkable
/// bypasses, for the reach exercise of Orren's drill (#732). The fissure
/// crossings have their own narrower zones above.
pub const TRAINING_GROUND_ZONE: SurfaceRect = SurfaceRect {
    min_x: -45.5,
    max_x: -12.5,
    min_z: -37.5,
    max_z: -5.5,
};

/// Walkable south return slope rising from the catch floor (`Z = -15.6`) to shelf height (`Z = -10.5`).
pub const FISSURE_RETURN_SLOPE: SurfaceRect = SurfaceRect {
    min_x: -26.8,
    max_x: -24.2,
    min_z: -15.6,
    max_z: -10.5,
};

/// Flat catch floor spanning beneath both crossings (`Z = -30.0` to `-15.6`).
pub(crate) const FISSURE_CATCH_FLOOR_MIN_Z: f32 = -30.0;
pub(crate) const FISSURE_CATCH_FLOOR_MAX_Z: f32 = -15.6;

/// Grounded player foot height below the shelf surface counts as inside the fissure cavity.
pub fn is_below_shelf_rim(foot_position: Vec3) -> bool {
    foot_position.y < shelf_height_at_z(foot_position.z) - 0.6
}
