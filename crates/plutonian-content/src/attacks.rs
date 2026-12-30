//! Authored tuning for enemy attacks, with its static checks.

use crate::positive;

/// The authored release point of the Spitter roach's spit clip, in seconds.
pub const SPIT_RELEASE_SECONDS: f32 = 0.8;

/// The Spitter roach model's mouth, relative to its origin (Y-up, `+Z` forward).
pub const SPIT_MUZZLE_OFFSET: [f32; 3] = [0.0, 0.01, 0.71];

/// Every `(field, value)` pair must be positive and finite.
pub(crate) fn require_positive<const N: usize>(fields: [(&str, f32); N]) -> Result<(), String> {
    for (field, value) in fields {
        if !positive(value) {
            return Err(format!("field {field}: must be positive, not {value}"));
        }
    }
    Ok(())
}

fn require_damage(field: &str, damage: u16) -> Result<(), String> {
    if damage == 0 {
        return Err(format!("field {field}: must be positive"));
    }
    Ok(())
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bite {
    #[serde(rename = "range_m")]
    pub range: f32,
    #[serde(rename = "windup_seconds")]
    pub windup: f32,
    #[serde(rename = "recovery_seconds")]
    pub recovery: f32,
    pub damage: u16,
}

impl Bite {
    pub(crate) fn validate(self) -> Result<(), String> {
        require_damage("bite.damage", self.damage)?;
        require_positive([
            ("bite.range_m", self.range),
            ("bite.windup_seconds", self.windup),
            ("bite.recovery_seconds", self.recovery),
        ])
    }
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
/// Configuration for a ranged enemy's spit attack.
///
/// Distances are in meters, durations in seconds, and speed in meters per
/// second. The muzzle offset is relative to the enemy's origin and is rotated
/// with its heading.
pub struct Spit {
    /// Maximum distance at which the enemy can begin aiming.
    pub sight_m: f32,
    /// Time spent aiming before the projectile is launched.
    pub windup_seconds: f32,
    /// Minimum delay after launching before another attack can begin.
    pub recovery_seconds: f32,
    /// Projectile travel speed.
    pub speed_mps: f32,
    /// Maximum distance the projectile travels before disappearing.
    pub travel_m: f32,
    /// Projectile collision radius.
    pub radius_m: f32,
    /// Damage dealt if the projectile hits its target.
    pub damage: u16,
    /// Projectile spawn offset from the enemy's origin, in local coordinates.
    pub muzzle: [f32; 3],
}

impl Spit {
    pub(crate) fn validate(self) -> Result<(), String> {
        require_damage("spit.damage", self.damage)?;
        if !self.muzzle.into_iter().all(f32::is_finite) {
            return Err("field spit.muzzle: must be finite".into());
        }
        require_positive([
            ("spit.sight_m", self.sight_m),
            ("spit.windup_seconds", self.windup_seconds),
            ("spit.recovery_seconds", self.recovery_seconds),
            ("spit.speed_mps", self.speed_mps),
            ("spit.travel_m", self.travel_m),
            ("spit.radius_m", self.radius_m),
        ])
    }
}

/// Configuration for a Charger roach's brace-and-rush attack.
///
/// Distances are in meters, durations in seconds, and speeds in meters per
/// second. `range` is both the pursuit distance at which the Charger braces
/// and the maximum distance one rush travels before it runs out of momentum.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    /// Ground pursuit speed before the Charger braces.
    #[serde(rename = "speed_mps")]
    pub speed: f32,
    /// Committed straight-rush speed once the brace launches.
    #[serde(rename = "rush_speed_mps")]
    pub rush_speed: f32,
    /// Brace trigger distance and maximum rush travel distance.
    #[serde(rename = "range_m")]
    pub range: f32,
    /// Visible brace (telegraph) duration before the rush launches.
    #[serde(rename = "windup_seconds")]
    pub windup: f32,
    /// Vulnerable recovery after a hit or a missed rush.
    #[serde(rename = "recovery_seconds")]
    pub recovery: f32,
    /// Longer vulnerable recovery after the rush impacts solid cover.
    #[serde(rename = "wall_recovery_seconds")]
    pub wall_recovery: f32,
    /// Damage dealt by the single contact of one rush.
    pub damage: u16,
}

impl Charge {
    pub(crate) fn validate(self) -> Result<(), String> {
        require_damage("charge.damage", self.damage)?;
        require_positive([
            ("charge.speed_mps", self.speed),
            ("charge.rush_speed_mps", self.rush_speed),
            ("charge.range_m", self.range),
            ("charge.windup_seconds", self.windup),
            ("charge.recovery_seconds", self.recovery),
            ("charge.wall_recovery_seconds", self.wall_recovery),
        ])
    }
}

/// Configuration for a Spitter roach's repositioning and spit attack.
///
/// Distances are in meters, durations in seconds, and speeds in meters per
/// second. `preferred_range` is the horizontal distance from the player at
/// which the Spitter plants and begins its windup; between volleys it
/// repositions toward that firing distance. `spit.sight` is the widest
/// distance at which it can see the player well enough to engage at all.
#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpitterConfig {
    /// Ground repositioning speed between volleys.
    #[serde(rename = "speed_mps")]
    pub speed: f32,
    /// Horizontal firing distance the Spitter repositions to.
    #[serde(rename = "preferred_range_m")]
    pub preferred_range: f32,
    /// Projectile, windup, and recovery tuning shared with the Hushcap spit.
    pub spit: Spit,
}

impl SpitterConfig {
    pub(crate) fn validate(self) -> Result<(), String> {
        require_positive([
            ("speed_mps", self.speed),
            ("preferred_range_m", self.preferred_range),
        ])?;
        self.spit.validate()?;
        if self.preferred_range > self.spit.sight_m {
            return Err("field preferred_range_m: must not exceed spit.sight_m".into());
        }
        // The projectile must leave on the clip's release frame, from the mouth.
        if self.spit.windup_seconds != SPIT_RELEASE_SECONDS {
            return Err(format!(
                "field spit.windup_seconds: must be {SPIT_RELEASE_SECONDS} to match the spit clip"
            ));
        }
        if self.spit.muzzle != SPIT_MUZZLE_OFFSET {
            return Err(format!(
                "field spit.muzzle: must be {SPIT_MUZZLE_OFFSET:?} to match the model"
            ));
        }
        Ok(())
    }
}
