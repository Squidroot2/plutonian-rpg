use super::{Catalog, ContentId, positive};
use crate::world::Area;
use az::SaturatingAs;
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

/// What sort of place a location is; the compass draws a distinct silhouette for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub(crate) enum LocationKind {
    Settlement,
    Facility,
    Cave,
    Nest,
    Vista,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocationDefinition {
    pub(crate) id: LocationId,
    pub(crate) name: String,
    pub(crate) kind: LocationKind,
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

    fn xz_bounds(&self) -> Option<([f32; 2], [f32; 2])> {
        match &self.bounds {
            RegionBounds::Box { min, max } => Some((*min, *max)),
            RegionBounds::Polygon(points) => {
                let first = *points.first()?;
                let (mut min, mut max) = (first, first);
                for point in &points[1..] {
                    min[0] = min[0].min(point[0]);
                    min[1] = min[1].min(point[1]);
                    max[0] = max[0].max(point[0]);
                    max[1] = max[1].max(point[1]);
                }
                Some((min, max))
            }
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
    #[cfg_attr(
        not(any(test, feature = "headless", feature = "smoke")),
        allow(
            dead_code,
            reason = "used by tests and headless/smoke helpers while per-frame HUD uses RegionCache"
        )
    )]
    pub(crate) fn region_at(&self, area: Area, position: Vec3) -> Option<&RegionDefinition> {
        self.regions
            .iter()
            .find(|region| region.contains(area, position))
    }

    /// Resolves the HUD current-place label from `area` and `position`, falling back to `area.hud_label()`.
    #[cfg_attr(
        not(any(test, feature = "headless", feature = "smoke")),
        allow(
            dead_code,
            reason = "used by tests and headless/smoke helpers while per-frame HUD uses RegionCache"
        )
    )]
    pub(crate) fn hud_label(&self, area: Area, position: Vec3) -> &str {
        self.region_at(area, position)
            .map_or_else(|| area.hud_label(), |region| region.label.as_str())
    }
}

const REGION_GRID_SIDE: u16 = 16;

const fn area_index(area: Area) -> usize {
    match area {
        Area::Surface => 0,
        Area::OldRelay => 1,
        Area::WormNest => 2,
        Area::InnCellar => 3,
    }
}

fn cell_coord(value: f32, min: f32, inv_span: f32) -> usize {
    ((value - min) * inv_span)
        .floor()
        .clamp(0.0, f32::from(REGION_GRID_SIDE) - 1.0)
        .saturating_as::<usize>()
}

struct AreaRegionGrid {
    min: [f32; 2],
    max: [f32; 2],
    inv_span: [f32; 2],
    cells: Vec<Vec<usize>>,
}

impl AreaRegionGrid {
    fn new(min: [f32; 2], max: [f32; 2]) -> Self {
        let side = usize::from(REGION_GRID_SIDE);
        let inv_span = [
            if max[0] > min[0] {
                f32::from(REGION_GRID_SIDE) / (max[0] - min[0])
            } else {
                0.0
            },
            if max[1] > min[1] {
                f32::from(REGION_GRID_SIDE) / (max[1] - min[1])
            } else {
                0.0
            },
        ];
        Self {
            min,
            max,
            inv_span,
            cells: vec![Vec::new(); side * side],
        }
    }

    fn insert(&mut self, region_idx: usize, r_min: [f32; 2], r_max: [f32; 2]) {
        let cx_min = cell_coord(r_min[0], self.min[0], self.inv_span[0]);
        let cx_max = cell_coord(r_max[0], self.min[0], self.inv_span[0]);
        let cz_min = cell_coord(r_min[1], self.min[1], self.inv_span[1]);
        let cz_max = cell_coord(r_max[1], self.min[1], self.inv_span[1]);
        let side = usize::from(REGION_GRID_SIDE);
        for cz in cz_min..=cz_max {
            for cx in cx_min..=cx_max {
                self.cells[cz * side + cx].push(region_idx);
            }
        }
    }

    fn candidates(&self, position: Vec3) -> &[usize] {
        if !position.x.is_finite()
            || !position.z.is_finite()
            || position.x < self.min[0]
            || position.x > self.max[0]
            || position.z < self.min[1]
            || position.z > self.max[1]
        {
            return &[];
        }
        let cx = cell_coord(position.x, self.min[0], self.inv_span[0]);
        let cz = cell_coord(position.z, self.min[1], self.inv_span[1]);
        &self.cells[cz * usize::from(REGION_GRID_SIDE) + cx]
    }
}

struct RegionIndex {
    areas: [Option<AreaRegionGrid>; Area::COUNT],
}

impl RegionIndex {
    fn build(regions: &[RegionDefinition]) -> Self {
        let mut bounds: [Option<([f32; 2], [f32; 2])>; Area::COUNT] = [None; Area::COUNT];
        for region in regions {
            let Some((r_min, r_max)) = region.xz_bounds() else {
                continue;
            };
            let slot = &mut bounds[area_index(region.area)];
            *slot = Some(match *slot {
                None => (r_min, r_max),
                Some((min, max)) => (
                    [min[0].min(r_min[0]), min[1].min(r_min[1])],
                    [max[0].max(r_max[0]), max[1].max(r_max[1])],
                ),
            });
        }
        let mut areas = bounds.map(|entry| entry.map(|(min, max)| AreaRegionGrid::new(min, max)));
        for (region_idx, region) in regions.iter().enumerate() {
            let Some((r_min, r_max)) = region.xz_bounds() else {
                continue;
            };
            if let Some(grid) = &mut areas[area_index(region.area)] {
                grid.insert(region_idx, r_min, r_max);
            }
        }
        Self { areas }
    }

    fn candidates(&self, area: Area, position: Vec3) -> &[usize] {
        self.areas[area_index(area)]
            .as_ref()
            .map_or(&[], |grid| grid.candidates(position))
    }
}

/// Caches the spatial region index and last queried position for per-frame HUD lookups.
///
/// Call `invalidate` before querying after `Locations` is modified or replaced.
#[derive(Default)]
pub(crate) struct RegionCache {
    index: Option<RegionIndex>,
    last_query: Option<(Area, Vec3, Option<usize>)>,
}

impl RegionCache {
    /// Clears the cached index and last query when `Locations` changes.
    pub(crate) fn invalidate(&mut self) {
        self.index = None;
        self.last_query = None;
    }

    /// Returns the first matching region in catalog order using the spatial index and last-query cache.
    pub(crate) fn region_at<'a>(
        &mut self,
        locations: &'a Locations,
        area: Area,
        position: Vec3,
    ) -> Option<&'a RegionDefinition> {
        if let Some((cached_area, cached_pos, cached_idx)) = self.last_query
            && cached_area == area
            && cached_pos == position
        {
            return cached_idx.map(|idx| &locations.regions[idx]);
        }
        let index = self
            .index
            .get_or_insert_with(|| RegionIndex::build(&locations.regions));
        let matched = index
            .candidates(area, position)
            .iter()
            .copied()
            .find(|&idx| locations.regions[idx].contains(area, position));
        self.last_query = Some((area, position, matched));
        matched.map(|idx| &locations.regions[idx])
    }

    /// Resolves the HUD current-place label from `area` and `position`, falling back to `area.hud_label()`.
    pub(crate) fn hud_label<'a>(
        &mut self,
        locations: &'a Locations,
        area: Area,
        position: Vec3,
    ) -> &'a str {
        self.region_at(locations, area, position)
            .map_or_else(|| area.hud_label(), |region| region.label.as_str())
    }
}

impl Locations {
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
        let mut catalog = Locations {
            locations: vec![LocationDefinition {
                id: ContentId::new("nivalis"),
                name: "Nivalis".to_owned(),
                kind: LocationKind::Settlement,
                area: Area::Surface,
                position: [0.0, 0.0, 0.0],
                radius_m: 10.0,
                xp: 0,
            }],
            landmarks: Vec::new(),
            regions: vec![
                RegionDefinition {
                    id: ContentId::new("cavern"),
                    label: "CAVERN".to_owned(),
                    area: Area::Surface,
                    min_y: None,
                    max_y: Some(5.0),
                    bounds: RegionBounds::Box {
                        min: [0.0, 20.0],
                        max: [20.0, 40.0],
                    },
                },
                RegionDefinition {
                    id: ContentId::new("flats"),
                    label: "FLATS".to_owned(),
                    area: Area::Surface,
                    min_y: None,
                    max_y: None,
                    bounds: RegionBounds::Polygon(vec![
                        [-30.0, 10.0],
                        [-10.0, 10.0],
                        [-10.0, 30.0],
                        [-30.0, 30.0],
                    ]),
                },
                RegionDefinition {
                    id: ContentId::new("settlement"),
                    label: "SETTLEMENT".to_owned(),
                    area: Area::Surface,
                    min_y: None,
                    max_y: None,
                    bounds: RegionBounds::Box {
                        min: [-12.0, -10.0],
                        max: [12.0, 15.0],
                    },
                },
            ],
        };

        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(0.0, 0.0, 0.0)),
            "SETTLEMENT"
        );
        // Outside every Region falls back to Area::Surface's display name.
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(0.0, 0.0, -25.0)),
            "SURFACE"
        );
        // Overlapping Regions pick the first matching catalog entry, and reverse crossings restore it.
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(-11.0, 0.0, 12.0)),
            "FLATS"
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(0.0, 0.0, 12.0)),
            "SETTLEMENT"
        );
        // Vertical ceiling separates an underground Region from terrain above.
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(10.0, 0.0, 30.0)),
            "CAVERN"
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(10.0, 10.0, 30.0)),
            "SURFACE"
        );
        // Area without Regions uses its own fallback display name regardless of coordinates.
        assert_eq!(
            catalog.hud_label(Area::OldRelay, Vec3::new(0.0, 0.0, 0.0)),
            "THE OLD RELAY"
        );

        catalog.regions.insert(
            0,
            RegionDefinition {
                id: ContentId::new("inner"),
                label: "INNER".to_owned(),
                area: Area::Surface,
                min_y: None,
                max_y: None,
                bounds: RegionBounds::Box {
                    min: [-2.0, -2.0],
                    max: [2.0, 2.0],
                },
            },
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(0.0, 0.0, 0.0)),
            "INNER"
        );
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(5.0, 0.0, 0.0)),
            "SETTLEMENT"
        );
    }

    #[test]
    fn shipped_catalog_regions_resolve_from_their_authored_bounds() {
        let catalog: Locations =
            ron::from_str(include_str!("../../data/locations/catalog.location.ron"))
                .expect("shipped location catalog parses");

        for region in &catalog.regions {
            let xz = match &region.bounds {
                RegionBounds::Box { min, max } => {
                    Vec2::new(f32::midpoint(min[0], max[0]), f32::midpoint(min[1], max[1]))
                }
                RegionBounds::Polygon(points) => {
                    let count = f32::from(u16::try_from(points.len()).expect("small polygon"));
                    points
                        .iter()
                        .fold(Vec2::ZERO, |sum, p| sum + Vec2::from_array(*p))
                        / count
                }
            };
            let y = match (region.min_y, region.max_y) {
                (Some(min_y), Some(max_y)) => f32::midpoint(min_y, max_y),
                (Some(min_y), None) => min_y + 1.0,
                (None, Some(max_y)) => max_y - 1.0,
                (None, None) => 0.0,
            };
            let inside = Vec3::new(xz.x, y, xz.y);
            assert!(
                region.contains(region.area, inside),
                "sample point {inside} should lie inside {}",
                region.id
            );
            if let Some(max_y) = region.max_y {
                assert!(
                    !region.contains(region.area, inside.with_y(max_y + 1.0)),
                    "region {} must exclude points above max_y",
                    region.id
                );
            }
        }
        assert_eq!(
            catalog.hud_label(Area::Surface, Vec3::new(10_000.0, 0.0, 10_000.0)),
            Area::Surface.hud_label()
        );
        assert_eq!(
            catalog.hud_label(Area::OldRelay, Vec3::ZERO),
            Area::OldRelay.hud_label()
        );
    }

    #[test]
    fn region_cache_matches_linear_scan_across_shipped_regions_and_boundaries() {
        let catalog: Locations =
            ron::from_str(include_str!("../../data/locations/catalog.location.ron"))
                .expect("shipped location catalog parses");
        let mut cache = RegionCache::default();

        for area in [Area::Surface, Area::OldRelay, Area::WormNest] {
            for y in [-5.0_f32, 0.0, 8.0, 8.5, 15.0] {
                for x_step in -15..=4 {
                    let x = f32::from(i16::try_from(x_step).expect("small step")) * 10.0;
                    for z_step in -9..=17 {
                        let z = f32::from(i16::try_from(z_step).expect("small step")) * 10.0;
                        let pos = Vec3::new(x, y, z);
                        assert_eq!(
                            cache.hud_label(&catalog, area, pos),
                            catalog.hud_label(area, pos),
                            "mismatch at {area:?} {pos}"
                        );
                        // Repeat same query to exercise stationary cache hit.
                        assert_eq!(
                            cache.region_at(&catalog, area, pos).map(|r| r.id),
                            catalog.region_at(area, pos).map(|r| r.id),
                            "stationary hit mismatch at {area:?} {pos}"
                        );
                    }
                }
            }
        }

        for pos in [
            Vec3::new(0.0, 8.0, 84.0),
            Vec3::new(29.0, 8.0, 161.0),
            Vec3::new(-25.0, 0.0, 27.21),
            Vec3::new(-30.0, 0.0, 27.3),
            Vec3::new(f32::NAN, 0.0, 0.0),
        ] {
            assert_eq!(
                cache.hud_label(&catalog, Area::Surface, pos),
                catalog.hud_label(Area::Surface, pos),
                "boundary mismatch at {pos}"
            );
        }
    }

    #[test]
    fn region_cache_avoids_full_scan_and_refreshes_on_invalidate() {
        let mut catalog = Locations {
            locations: Vec::new(),
            landmarks: Vec::new(),
            regions: vec![
                RegionDefinition {
                    id: ContentId::new("distant"),
                    label: "DISTANT".to_owned(),
                    area: Area::Surface,
                    min_y: None,
                    max_y: None,
                    bounds: RegionBounds::Box {
                        min: [99.0, 99.0],
                        max: [101.0, 101.0],
                    },
                },
                RegionDefinition {
                    id: ContentId::new("center"),
                    label: "CENTER".to_owned(),
                    area: Area::Surface,
                    min_y: None,
                    max_y: None,
                    bounds: RegionBounds::Box {
                        min: [-1.0, -1.0],
                        max: [1.0, 1.0],
                    },
                },
            ],
        };
        let index = RegionIndex::build(&catalog.regions);
        let position = Vec3::ZERO;

        assert_eq!(index.candidates(Area::Surface, position), &[1]);
        assert!(
            index
                .candidates(Area::Surface, Vec3::new(-10.0, 0.0, -10.0))
                .is_empty()
        );
        assert!(index.candidates(Area::OldRelay, Vec3::ZERO).is_empty());

        let mut cache = RegionCache::default();
        assert_eq!(
            cache.hud_label(&catalog, Area::Surface, position),
            catalog.hud_label(Area::Surface, position)
        );
        // Shift the cached index onto the distant region so a stale lookup can't pass.
        catalog.regions.insert(
            0,
            RegionDefinition {
                id: ContentId::new("override_center"),
                label: "OVERRIDE".to_owned(),
                area: Area::Surface,
                min_y: None,
                max_y: None,
                bounds: RegionBounds::Box {
                    min: [-2.0, -2.0],
                    max: [2.0, 2.0],
                },
            },
        );
        cache.invalidate();
        assert_eq!(
            cache.hud_label(&catalog, Area::Surface, position),
            catalog.hud_label(Area::Surface, position)
        );
    }
}
