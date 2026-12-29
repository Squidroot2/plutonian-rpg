use super::{Areas, Locations, RegionDefinition};
use crate::world::AreaId;
use az::SaturatingAs;
use bevy::prelude::*;
use std::collections::BTreeMap;

const REGION_GRID_SIDE: u16 = 16;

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
    areas: BTreeMap<AreaId, AreaRegionGrid>,
}

impl RegionIndex {
    fn build(regions: &[RegionDefinition]) -> Self {
        let mut bounds: BTreeMap<AreaId, ([f32; 2], [f32; 2])> = BTreeMap::new();
        for region in regions {
            let Some((r_min, r_max)) = region.xz_bounds() else {
                continue;
            };
            let slot = bounds.entry(region.area).or_insert((r_min, r_max));
            slot.0[0] = slot.0[0].min(r_min[0]);
            slot.0[1] = slot.0[1].min(r_min[1]);
            slot.1[0] = slot.1[0].max(r_max[0]);
            slot.1[1] = slot.1[1].max(r_max[1]);
        }
        let mut areas: BTreeMap<AreaId, AreaRegionGrid> = bounds
            .into_iter()
            .map(|(area, (min, max))| (area, AreaRegionGrid::new(min, max)))
            .collect();
        for (region_idx, region) in regions.iter().enumerate() {
            let Some((r_min, r_max)) = region.xz_bounds() else {
                continue;
            };
            if let Some(grid) = areas.get_mut(&region.area) {
                grid.insert(region_idx, r_min, r_max);
            }
        }
        Self { areas }
    }

    fn candidates(&self, area: AreaId, position: Vec3) -> &[usize] {
        self.areas
            .get(&area)
            .map_or(&[], |grid| grid.candidates(position))
    }
}

/// Caches the spatial region index and last queried position for per-frame HUD lookups.
///
/// Call `invalidate` before querying after `Locations` is modified or replaced.
#[derive(Default)]
pub struct RegionCache {
    index: Option<RegionIndex>,
    last_query: Option<(AreaId, Vec3, Option<usize>)>,
}

impl RegionCache {
    /// Clears the cached index and last query when `Locations` changes.
    pub fn invalidate(&mut self) {
        self.index = None;
        self.last_query = None;
    }

    /// Returns the first matching region in catalog order using the spatial index and last-query cache.
    pub fn region_at<'a>(
        &mut self,
        locations: &'a Locations,
        area: AreaId,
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
        let coords = position.to_array();
        let matched = index
            .candidates(area, position)
            .iter()
            .copied()
            .find(|&idx| locations.regions[idx].contains(area, coords));
        self.last_query = Some((area, position, matched));
        matched.map(|idx| &locations.regions[idx])
    }

    /// Resolves the HUD current-place label from `area` and `position`, falling back to the
    /// Area catalog's label for `area`.
    pub fn hud_label<'a>(
        &mut self,
        areas: &'a Areas,
        locations: &'a Locations,
        area: AreaId,
        position: Vec3,
    ) -> &'a str {
        self.region_at(locations, area, position)
            .map_or_else(|| areas.hud_label(area), |region| region.label.as_str())
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_locations() -> &'static Locations {
    static LOCATIONS: std::sync::OnceLock<Locations> = std::sync::OnceLock::new();
    LOCATIONS.get_or_init(|| {
        let locations: Locations = ron::from_str(include_str!(
            "../../../../data/locations/catalog.location.ron"
        ))
        .expect("shipped location catalog parses");
        locations.validate().expect("shipped locations validate");
        locations
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::{ContentId, RegionBounds};

    #[test]
    fn region_cache_matches_linear_scan_across_shipped_regions_and_boundaries() {
        let areas = crate::content::test_areas();
        let catalog: Locations = ron::from_str(include_str!(
            "../../../../data/locations/catalog.location.ron"
        ))
        .expect("shipped location catalog parses");
        let mut cache = RegionCache::default();

        for area in [AreaId::NivalisBasin, AreaId::OldRelay, AreaId::WormNest] {
            for y in [-5.0_f32, 0.0, 8.0, 8.5, 15.0] {
                for x_step in -15..=4 {
                    let x = f32::from(i16::try_from(x_step).expect("small step")) * 10.0;
                    for z_step in -9..=17 {
                        let z = f32::from(i16::try_from(z_step).expect("small step")) * 10.0;
                        let pos = Vec3::new(x, y, z);
                        assert_eq!(
                            cache.hud_label(&areas, &catalog, area, pos),
                            catalog.hud_label(&areas, area, pos.to_array()),
                            "mismatch at {area:?} {pos}"
                        );
                        // Repeat same query to exercise stationary cache hit.
                        assert_eq!(
                            cache.region_at(&catalog, area, pos).map(|r| r.id),
                            catalog.region_at(area, pos.to_array()).map(|r| r.id),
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
                cache.hud_label(&areas, &catalog, AreaId::NivalisBasin, pos),
                catalog.hud_label(&areas, AreaId::NivalisBasin, pos.to_array()),
                "boundary mismatch at {pos}"
            );
        }
    }

    #[test]
    fn region_cache_avoids_full_scan_and_refreshes_on_invalidate() {
        let areas = crate::content::test_areas();
        let mut catalog = Locations {
            locations: Vec::new(),
            landmarks: Vec::new(),
            regions: vec![
                RegionDefinition {
                    id: ContentId::new("distant"),
                    label: "DISTANT".to_owned(),
                    area: AreaId::NivalisBasin,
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
                    area: AreaId::NivalisBasin,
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

        assert_eq!(index.candidates(AreaId::NivalisBasin, position), &[1]);
        assert!(
            index
                .candidates(AreaId::NivalisBasin, Vec3::new(-10.0, 0.0, -10.0))
                .is_empty()
        );
        assert!(index.candidates(AreaId::OldRelay, Vec3::ZERO).is_empty());

        let mut cache = RegionCache::default();
        assert_eq!(
            cache.hud_label(&areas, &catalog, AreaId::NivalisBasin, position),
            catalog.hud_label(&areas, AreaId::NivalisBasin, position.to_array())
        );
        // Shift the cached index onto the distant region so a stale lookup can't pass.
        catalog.regions.insert(
            0,
            RegionDefinition {
                id: ContentId::new("override_center"),
                label: "OVERRIDE".to_owned(),
                area: AreaId::NivalisBasin,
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
            cache.hud_label(&areas, &catalog, AreaId::NivalisBasin, position),
            catalog.hud_label(&areas, AreaId::NivalisBasin, position.to_array())
        );
    }
}
