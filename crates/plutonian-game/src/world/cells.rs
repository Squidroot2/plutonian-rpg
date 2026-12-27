//! Authored coverage and grid projection shared by residency policies.
use super::Area;
use crate::content::{ContentId, Footprint, Placements, SurfaceScene};
use az::CheckedAs;
use bevy::prelude::*;
use std::collections::BTreeMap;
use strum::VariantArray;

/// Stable within each placement namespace, independent of grid width and spawn order.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum PlacementKey {
    Pickup(ContentId),
    Encounter(ContentId),
    Scene(SurfaceScene),
}

/// One instance-local manifest. Point placements use their spawn position.
/// Spanning objects have one record even if many retained Cells need them.
#[derive(Component, Debug)]
pub struct CellManifest {
    pub area: Area,
    owners: BTreeMap<PlacementKey, Option<Footprint>>,
}

impl CellManifest {
    pub(crate) fn new(area: Area, placements: &Placements) -> Self {
        // Catalog validation enforces uniqueness, including guard posts in the encounter namespace.
        let mut owners = BTreeMap::new();
        let point = |[x, _, z]: [f32; 3]| {
            Some(Footprint {
                min: [x, z],
                max: [x, z],
            })
        };
        for entry in placements.pickups().filter(|p| p.area == area) {
            owners.insert(PlacementKey::Pickup(entry.id), point(entry.position));
        }
        for entry in placements.encounters().filter(|p| p.area == area) {
            owners.insert(PlacementKey::Encounter(entry.id), point(entry.position));
        }
        if area == Area::Surface {
            for post in placements.guard_posts() {
                owners.insert(
                    PlacementKey::Encounter(post.id),
                    point(post.home().translation.to_array()),
                );
            }
            for &scene in SurfaceScene::VARIANTS {
                owners.insert(PlacementKey::Scene(scene), placements.scene_bounds(scene));
            }
        }
        Self { area, owners }
    }

    /// Project once per grid configuration. Inclusive ranges avoid expanding a large
    /// scene into a potentially unbounded list of individual Cell references.
    pub fn coverage(&self, width_m: f32) -> Result<BTreeMap<PlacementKey, Coverage>, String> {
        validate_cell_width(width_m)?;
        self.owners
            .iter()
            .map(|(&key, bounds)| {
                let Some(bounds) = bounds else {
                    return Ok((key, Coverage::AreaWide));
                };
                let corner = |[x, z]: [f32; 2]| -> Result<_, String> {
                    Ok([
                        axis_cell(x, width_m).ok_or_else(|| {
                            format!("{key:?} outside Cell coordinate range at width {width_m} m")
                        })?,
                        axis_cell(z, width_m).ok_or_else(|| {
                            format!("{key:?} outside Cell coordinate range at width {width_m} m")
                        })?,
                    ])
                };
                Ok((
                    key,
                    Coverage::Cells {
                        min: corner(bounds.min)?,
                        max: corner(bounds.max)?,
                    },
                ))
            })
            .collect()
    }
}

fn validate_cell_width(width_m: f32) -> Result<(), String> {
    if !width_m.is_finite() || width_m <= 0.0 {
        return Err(format!("Invalid Cell width {width_m} m"));
    }
    Ok(())
}

fn axis_cell(value: f32, width_m: f32) -> Option<i64> {
    (f64::from(value) / f64::from(width_m))
        .floor()
        .checked_as::<i64>()
}

/// Horizontal Cell coordinates for a live world position, using the same
/// lower-edge-inclusive floor division as [`CellManifest::coverage`].
pub fn cell_of(position: Vec3, width_m: f32) -> Result<[i64; 2], String> {
    validate_cell_width(width_m)?;
    Ok([
        axis_cell(position.x, width_m).ok_or_else(|| {
            format!("position {position:?} outside Cell range at width {width_m} m")
        })?,
        axis_cell(position.z, width_m).ok_or_else(|| {
            format!("position {position:?} outside Cell range at width {width_m} m")
        })?,
    ])
}

/// Cell addresses are local to the manifest's Area. An exact boundary point
/// belongs to the higher column, including the closed upper edge of a mesh.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Coverage {
    AreaWide,
    Cells { min: [i64; 2], max: [i64; 2] },
}

impl Coverage {
    pub(super) fn intersects(self, min: [i64; 2], max: [i64; 2]) -> bool {
        match self {
            Self::AreaWide => true,
            Self::Cells {
                min: first,
                max: last,
            } => first[0] <= max[0] && last[0] >= min[0] && first[1] <= max[1] && last[1] >= min[1],
        }
    }

    pub fn needs(self, [x, z]: [i64; 2]) -> bool {
        match self {
            Self::AreaWide => true,
            Self::Cells { min, max } => {
                (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&z)
            }
        }
    }
}
