use super::{Catalog, ContentId, positive};
use crate::dungeon::Area;
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeSet;

pub(crate) type LocationId = ContentId;
const MAX_DISCOVERY_XP: u16 = 10_000;

#[derive(Asset, TypePath, Resource, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Locations {
    pub(crate) locations: Vec<LocationDefinition>,
    pub(crate) landmarks: Vec<Landmark>,
    pub(crate) regions: Vec<RegionDefinition>,
}

impl Catalog for Locations {
    const PATH: &'static str = "data://locations/catalog.location.ron";
    const EXTENSION: &'static str = "location.ron";
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocationDefinition {
    pub(crate) id: LocationId,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) area: Area,
    pub(crate) position: [f32; 3],
    pub(crate) radius_m: f32,
    pub(crate) xp: u16,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Landmark {
    pub(crate) id: ContentId,
    pub(crate) kind: LandmarkKind,
}

#[derive(Clone, Deserialize)]
pub(crate) enum LandmarkKind {
    Beacon([f32; 3]),
    Hatch([f32; 3]),
    Escarpment(Vec<[f32; 3]>),
}

impl LandmarkKind {
    pub(crate) fn points(&self) -> &[[f32; 3]] {
        match self {
            Self::Beacon(point) | Self::Hatch(point) => std::slice::from_ref(point),
            Self::Escarpment(points) => points,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegionDefinition {
    pub(crate) id: ContentId,
    pub(crate) label: String,
    #[serde(default)]
    pub(crate) area: Area,
    #[serde(default)]
    pub(crate) min_y: Option<f32>,
    #[serde(default)]
    pub(crate) max_y: Option<f32>,
    pub(crate) bounds: RegionBounds,
}

#[derive(Clone, Deserialize)]
pub(crate) enum RegionBounds {
    Box { min: [f32; 2], max: [f32; 2] },
    Polygon(Vec<[f32; 2]>),
}

impl RegionDefinition {
    pub(crate) fn contains(&self, area: Area, position: Vec3) -> bool {
        if self.area != area {
            return false;
        }
        if self.min_y.is_some_and(|min_y| position.y < min_y)
            || self.max_y.is_some_and(|max_y| position.y > max_y)
        {
            return false;
        }
        match &self.bounds {
            RegionBounds::Box { min, max } => {
                (min[0]..=max[0]).contains(&position.x) && (min[1]..=max[1]).contains(&position.z)
            }
            RegionBounds::Polygon(points) => point_in_polygon(position.xz(), points),
        }
    }
}

fn point_in_polygon(point: Vec2, polygon: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let mut prev = polygon.last().copied().unwrap_or([0.0, 0.0]);
    for &curr in polygon {
        let crosses_y = (curr[1] > point.y) != (prev[1] > point.y);
        if crosses_y {
            let slope_x = (prev[0] - curr[0]) * (point.y - curr[1]) / (prev[1] - curr[1]) + curr[0];
            if point.x < slope_x {
                inside = !inside;
            }
        }
        prev = curr;
    }
    inside
}

impl Locations {
    /// Returns the first Region matching `area` and `position` in catalog order.
    pub(crate) fn region_at(&self, area: Area, position: Vec3) -> Option<&RegionDefinition> {
        self.regions
            .iter()
            .find(|region| region.contains(area, position))
    }

    /// Resolves the HUD current-place label from `area` and `position`, falling back to `area.hud_label()`.
    pub(crate) fn hud_label(&self, area: Area, position: Vec3) -> &str {
        self.region_at(area, position)
            .map_or_else(|| area.hud_label(), |region| region.label.as_str())
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for location in &self.locations {
            if !ids.insert(location.id) {
                return Err(format!("Duplicate location ID {}", location.id));
            }
            if location.name.trim().is_empty()
                || !positive(location.radius_m)
                || location.xp > MAX_DISCOVERY_XP
                || !Vec3::from_array(location.position).is_finite()
            {
                return Err(format!("Invalid location {}", location.id));
            }
        }
        if !ids.contains(&ContentId::new("nivalis")) {
            return Err("Missing starting location nivalis".into());
        }
        ids.clear();
        for landmark in &self.landmarks {
            if !ids.insert(landmark.id) {
                return Err(format!("Duplicate landmark ID {}", landmark.id));
            }
            let points = landmark.kind.points();
            if matches!(landmark.kind, LandmarkKind::Escarpment(_)) && points.len() < 2 {
                return Err(format!(
                    "Landmark {} needs at least two points",
                    landmark.id
                ));
            }
            if points
                .iter()
                .any(|point| !Vec3::from_array(*point).is_finite())
            {
                return Err(format!("Invalid landmark {}", landmark.id));
            }
        }
        validate_regions(&self.regions)
    }
}

fn validate_regions(regions: &[RegionDefinition]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for region in regions {
        if !ids.insert(region.id) {
            return Err(format!("Duplicate region ID {}", region.id));
        }
        if region.label.trim().is_empty()
            || region.min_y.is_some_and(|y| !y.is_finite())
            || region.max_y.is_some_and(|y| !y.is_finite())
            || matches!((region.min_y, region.max_y), (Some(min), Some(max)) if min > max)
        {
            return Err(format!("Invalid region {}", region.id));
        }
        let valid_bounds = match &region.bounds {
            RegionBounds::Box { min, max } => {
                Vec2::from_array(*min).is_finite()
                    && Vec2::from_array(*max).is_finite()
                    && min[0] < max[0]
                    && min[1] < max[1]
            }
            RegionBounds::Polygon(points) => {
                points.len() >= 3
                    && points
                        .iter()
                        .all(|point| Vec2::from_array(*point).is_finite())
            }
        };
        if !valid_bounds {
            return Err(format!("Invalid bounds for region {}", region.id));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_locations_validate_and_reject_duplicates_and_invalid_radius() {
        let mut catalog: Locations =
            ron::from_str(include_str!("../../data/locations/catalog.location.ron"))
                .expect("shipped location catalog parses");
        catalog
            .validate()
            .expect("shipped location catalog validates");
        assert_eq!(catalog.locations.len(), 6);
        let duplicate = catalog.locations[0].clone();
        catalog.locations.push(duplicate);
        assert!(catalog.validate().is_err());
        catalog.locations.pop();
        catalog.locations[0].radius_m = 0.0;
        assert!(catalog.validate().is_err());
        catalog.locations[0].radius_m = 1.0;
        let duplicate = catalog.landmarks[0].clone();
        catalog.landmarks.push(duplicate);
        assert!(catalog.validate().is_err());
        catalog.landmarks.pop();
        catalog.locations[0].xp = MAX_DISCOVERY_XP + 1;
        assert!(catalog.validate().is_err());
        catalog.locations[0].xp = 0;
        let duplicate = catalog.regions[0].clone();
        catalog.regions.push(duplicate);
        assert!(catalog.validate().is_err());
    }

    #[test]
    fn hud_label_resolves_regions_vertical_cave_overlaps_and_area_fallbacks() {
        let catalog: Locations =
            ron::from_str(include_str!("../../data/locations/catalog.location.ron"))
                .expect("shipped location catalog parses");

        // Inhabited Nivalis ground and immediate approaches use OUTPOST / NIVALIS.
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(0.0, 0.0, 5.0)),
            "OUTPOST / NIVALIS"
        );
        // Outer shelf and northern waystone trail fall back to SURFACE.
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(3.9, 1.15, -17.0)),
            "SURFACE"
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(-4.0, 0.0, -62.0)),
            "SURFACE"
        );
        // Crossing into South Basin and back again updates deterministically.
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(0.0, 0.0, 60.0)),
            "SOUTH BASIN"
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(0.0, 0.0, 5.0)),
            "OUTPOST / NIVALIS"
        );
        // Hushcap Caverns distinguishes the cave interior from terrain above its vault ceiling.
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(14.0, -5.5, 110.0)),
            "HUSHCAP CAVERNS"
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(14.0, 12.0, 110.0)),
            "SURFACE"
        );
        // Listening Flats sloped east edge and Worm Nest resolve cleanly.
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(-30.0, -1.46, 30.0)),
            "THE LISTENING FLATS"
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(-47.0, 0.0, -66.5)),
            "WORM NEST"
        );
        // Area without Regions uses its own fallback display name regardless of coordinates.
        assert_eq!(
            catalog.hud_label(Area::OldRelay, Vec3::new(0.0, 0.0, 5.0)),
            "THE OLD RELAY"
        );
    }

    #[test]
    fn overlapping_regions_pick_first_matching_catalog_entry() {
        let mut catalog: Locations =
            ron::from_str(include_str!("../../data/locations/catalog.location.ron"))
                .expect("shipped location catalog parses");
        catalog.regions.insert(
            0,
            RegionDefinition {
                id: ContentId::new("inner_sanctum"),
                label: "INNER SANCTUM".to_owned(),
                area: Area::Surface,
                min_y: None,
                max_y: None,
                bounds: RegionBounds::Box {
                    min: [-5.0, 0.0],
                    max: [5.0, 10.0],
                },
            },
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(0.0, 0.0, 5.0)),
            "INNER SANCTUM"
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(10.0, 0.0, 5.0)),
            "OUTPOST / NIVALIS"
        );
    }
}
