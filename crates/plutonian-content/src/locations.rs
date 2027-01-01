use crate::{
    Areas, Catalog, ContentId,
    areas::AreaId,
    catalog::{is_finite_array, positive},
};
use serde::Deserialize;
use std::collections::BTreeSet;

pub type LocationId = ContentId;
const MAX_DISCOVERY_XP: u16 = 10_000;

#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locations {
    pub locations: Vec<LocationDefinition>,
    pub landmarks: Vec<Landmark>,
    pub regions: Vec<RegionDefinition>,
}

impl Catalog for Locations {
    const PATH: &'static str = "data://locations/catalog.location.ron";
    const EXTENSION: &'static str = "location.ron";
}

/// What sort of place a location is; the compass draws a distinct silhouette for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum LocationKind {
    Settlement,
    Facility,
    Cave,
    Nest,
    Vista,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocationDefinition {
    pub id: LocationId,
    pub name: String,
    pub kind: LocationKind,
    #[serde(default)]
    pub area: AreaId,
    /// Discovery center in `area`'s local metres; see [`Self::position_world`].
    pub position_local: [f32; 3],
    pub radius_m: f32,
    pub xp: u16,
}

impl LocationDefinition {
    /// The discovery center in world space, translated by `area`'s origin.
    pub fn position_world(&self, areas: &Areas) -> Result<[f32; 3], String> {
        areas.local_to_world(self.area, self.position_local)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landmark {
    pub id: ContentId,
    #[serde(default)]
    pub area: AreaId,
    /// Geometry in `area`'s local metres; see [`Self::points_world`].
    pub geometry_local: LandmarkKind,
}

impl Landmark {
    /// Every geometry vertex in world space, translated by this landmark's
    /// own `area` origin, in authored order. A vertex that does not
    /// translate yields its error in place.
    pub fn points_world<'a>(
        &'a self,
        areas: &'a Areas,
    ) -> impl Iterator<Item = Result<[f32; 3], String>> + 'a {
        let area = self.area;
        self.geometry_local
            .points()
            .iter()
            .map(move |point| areas.local_to_world(area, *point))
    }
}

#[derive(Clone, Deserialize)]
pub enum LandmarkKind {
    Beacon([f32; 3]),
    Hatch([f32; 3]),
    Escarpment(Vec<[f32; 3]>),
}

impl LandmarkKind {
    /// The authored points in the owning Area's local metres.
    pub fn points(&self) -> &[[f32; 3]] {
        match self {
            Self::Beacon(point) | Self::Hatch(point) => std::slice::from_ref(point),
            Self::Escarpment(points) => points,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegionDefinition {
    pub id: ContentId,
    pub label: String,
    #[serde(default)]
    pub area: AreaId,
    /// Inclusive height floor in `area`'s local metres.
    #[serde(default)]
    pub min_y_local: Option<f32>,
    /// Inclusive height ceiling in `area`'s local metres.
    #[serde(default)]
    pub max_y_local: Option<f32>,
    /// Horizontal footprint in `area`'s local metres.
    pub bounds_local: RegionBounds,
}

#[derive(Clone, Deserialize)]
pub enum RegionBounds {
    Box { min: [f32; 2], max: [f32; 2] },
    Polygon(Vec<[f32; 2]>),
}

impl RegionDefinition {
    /// Whether this region of `area` holds a position in `area`'s local metres.
    pub fn contains_local(&self, area: AreaId, position: [f32; 3]) -> bool {
        if self.area != area {
            return false;
        }
        if self.min_y_local.is_some_and(|min_y| position[1] < min_y)
            || self.max_y_local.is_some_and(|max_y| position[1] > max_y)
        {
            return false;
        }
        match &self.bounds_local {
            RegionBounds::Box { min, max } => {
                (min[0]..=max[0]).contains(&position[0]) && (min[1]..=max[1]).contains(&position[2])
            }
            RegionBounds::Polygon(points) => point_in_polygon([position[0], position[2]], points),
        }
    }

    /// Axis-aligned local XZ bounding box covering this region's bounds.
    pub fn xz_bounds_local(&self) -> Option<([f32; 2], [f32; 2])> {
        match &self.bounds_local {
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

fn point_in_polygon(point: [f32; 2], polygon: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let mut prev = polygon.last().copied().unwrap_or([0.0, 0.0]);
    for &curr in polygon {
        let crosses_y = (curr[1] > point[1]) != (prev[1] > point[1]);
        if crosses_y {
            let slope_x =
                (prev[0] - curr[0]) * (point[1] - curr[1]) / (prev[1] - curr[1]) + curr[0];
            if point[0] < slope_x {
                inside = !inside;
            }
        }
        prev = curr;
    }
    inside
}

impl Locations {
    /// Whether the catalog defines this location.
    pub fn contains(&self, id: LocationId) -> bool {
        self.locations.iter().any(|location| location.id == id)
    }

    /// Returns the first Region of `area` holding the world-space `position`, in
    /// catalog order. A position that does not translate into `area`'s local
    /// space matches nothing.
    pub fn region_at(
        &self,
        areas: &Areas,
        area: AreaId,
        position: [f32; 3],
    ) -> Option<&RegionDefinition> {
        let local = areas.world_to_local(area, position).ok()?;
        self.regions
            .iter()
            .find(|region| region.contains_local(area, local))
    }

    /// Resolves the HUD current-place label from `area` and the world-space `position`,
    /// falling back to the Area catalog's label for `area`.
    pub fn hud_label<'a>(&'a self, areas: &'a Areas, area: AreaId, position: [f32; 3]) -> &'a str {
        self.region_at(areas, area, position)
            .map_or_else(|| areas.hud_label(area), |region| region.label.as_str())
    }

    /// Every location, landmark and region must name a defined Area,
    /// and every location center, landmark vertex and region bound must
    /// translate into world space.
    pub fn validate_area_references(&self, areas: &Areas) -> Result<(), String> {
        for location in &self.locations {
            areas.require(
                location.area,
                &format!("Location {} field area", location.id),
            )?;
            location.position_world(areas).map_err(|error| {
                format!(
                    "Location {} field position_local found {:?}: {error}",
                    location.id, location.position_local
                )
            })?;
        }
        for landmark in &self.landmarks {
            areas.require(
                landmark.area,
                &format!("Landmark {} field area", landmark.id),
            )?;
            let translated = landmark.points_world(areas);
            let authored = landmark.geometry_local.points().iter();
            for (index, (local, point)) in authored.zip(translated).enumerate() {
                point.map_err(|error| {
                    format!(
                        "Landmark {} vertex {index} field geometry_local found {local:?}: {error}",
                        landmark.id
                    )
                })?;
            }
        }
        for region in &self.regions {
            areas.require(region.area, &format!("Region {} field area", region.id))?;
            validate_region_translation(areas, region)?;
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for location in &self.locations {
            if !ids.insert(location.id) {
                return Err(format!("Duplicate location ID {}", location.id));
            }
            if !is_finite_array(location.position_local) {
                return Err(format!(
                    "Location {} field position_local must be finite, found {:?}",
                    location.id, location.position_local
                ));
            }
            if location.name.trim().is_empty()
                || !positive(location.radius_m)
                || location.xp > MAX_DISCOVERY_XP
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
            let points = landmark.geometry_local.points();
            if matches!(landmark.geometry_local, LandmarkKind::Escarpment(_)) && points.len() < 2 {
                return Err(format!(
                    "Landmark {} needs at least two points",
                    landmark.id
                ));
            }
            for (index, point) in points.iter().enumerate() {
                if !is_finite_array(*point) {
                    return Err(format!(
                        "Landmark {} vertex {index} field geometry_local must be finite, found {point:?}",
                        landmark.id
                    ));
                }
            }
        }
        validate_regions(&self.regions)
    }
}

fn validate_region_translation(areas: &Areas, region: &RegionDefinition) -> Result<(), String> {
    let heights = [
        ("min_y_local", region.min_y_local),
        ("max_y_local", region.max_y_local),
    ];
    for (field, height) in heights {
        if let Some(height) = height {
            areas
                .local_y_to_world(region.area, height)
                .map_err(|error| {
                    format!(
                        "Region {} field {field} found {height:?}: {error}",
                        region.id
                    )
                })?;
        }
    }
    match &region.bounds_local {
        RegionBounds::Box { min, max } => {
            for (corner, point) in [("min", min), ("max", max)] {
                areas
                    .local_xz_to_world(region.area, *point)
                    .map_err(|error| {
                        format!(
                            "Region {} field bounds_local.{corner} found {point:?}: {error}",
                            region.id
                        )
                    })?;
            }
        }
        RegionBounds::Polygon(points) => {
            for (index, point) in points.iter().enumerate() {
                areas
                    .local_xz_to_world(region.area, *point)
                    .map_err(|error| {
                        format!(
                            "Region {} vertex {index} field bounds_local found {point:?}: {error}",
                            region.id
                        )
                    })?;
            }
        }
    }
    Ok(())
}

fn validate_regions(regions: &[RegionDefinition]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for region in regions {
        if !ids.insert(region.id) {
            return Err(format!("Duplicate region ID {}", region.id));
        }
        for (field, height) in [
            ("min_y_local", region.min_y_local),
            ("max_y_local", region.max_y_local),
        ] {
            if let Some(y) = height
                && !y.is_finite()
            {
                return Err(format!(
                    "Region {} field {field} must be finite, found {y:?}",
                    region.id
                ));
            }
        }
        if region.label.trim().is_empty() {
            return Err(format!(
                "Region {} field label must not be blank",
                region.id
            ));
        }
        if let (Some(min), Some(max)) = (region.min_y_local, region.max_y_local)
            && min > max
        {
            return Err(format!(
                "Region {} fields min_y_local and max_y_local must be ordered, found {min:?} and {max:?}",
                region.id
            ));
        }
        match &region.bounds_local {
            RegionBounds::Box { min, max } => {
                if !is_finite_array(*min) {
                    return Err(format!(
                        "Region {} field bounds_local.min must be finite, found {min:?}",
                        region.id
                    ));
                }
                if !is_finite_array(*max) {
                    return Err(format!(
                        "Region {} field bounds_local.max must be finite, found {max:?}",
                        region.id
                    ));
                }
                if !(min[0] < max[0] && min[1] < max[1]) {
                    return Err(format!(
                        "Region {} fields bounds_local.min and bounds_local.max must be ordered, found {min:?} and {max:?}",
                        region.id
                    ));
                }
            }
            RegionBounds::Polygon(points) => {
                if points.len() < 3 {
                    return Err(format!(
                        "Region {} field bounds_local must name at least three vertices, found {}",
                        region.id,
                        points.len()
                    ));
                }
                for (index, point) in points.iter().enumerate() {
                    if !is_finite_array(*point) {
                        return Err(format!(
                            "Region {} vertex {index} field bounds_local must be finite, found {point:?}",
                            region.id
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped_areas() -> Areas {
        crate::test_support::read_shipped()
    }

    fn shipped_locations() -> Locations {
        crate::test_support::read_shipped()
    }

    #[test]
    fn shipped_locations_parse_and_validate_without_bevy() {
        let areas = shipped_areas();
        let locations = shipped_locations();
        locations.validate().expect("shipped locations validate");
        locations
            .validate_area_references(&areas)
            .expect("shipped location area references validate");
    }

    #[test]
    fn location_validation_rejects_invalid_and_unknown_area_cases() {
        let areas = shipped_areas();
        let base = shipped_locations();

        let cases: Vec<(&str, Box<dyn Fn(&mut Locations)>, bool, &[&str])> = vec![
            (
                "duplicate location",
                Box::new(|catalog| {
                    let duplicate = catalog.locations[0].clone();
                    catalog.locations.push(duplicate);
                }),
                false,
                &[],
            ),
            (
                "non-positive radius",
                Box::new(|catalog| catalog.locations[0].radius_m = 0.0),
                false,
                &[],
            ),
            (
                "duplicate landmark",
                Box::new(|catalog| {
                    let duplicate = catalog.landmarks[0].clone();
                    catalog.landmarks.push(duplicate);
                }),
                false,
                &[],
            ),
            (
                "excessive discovery xp",
                Box::new(|catalog| catalog.locations[0].xp = MAX_DISCOVERY_XP + 1),
                false,
                &[],
            ),
            (
                "duplicate region",
                Box::new(|catalog| {
                    let duplicate = catalog.regions[0].clone();
                    catalog.regions.push(duplicate);
                }),
                false,
                &[],
            ),
            (
                "unknown region area",
                Box::new(|catalog| catalog.regions[0].area = AreaId::new("missing_area")),
                true,
                &["missing_area", "unknown area"],
            ),
            (
                "non-finite region vertex",
                Box::new(|catalog| {
                    let region = &mut catalog.regions[0];
                    region.bounds_local =
                        RegionBounds::Polygon(vec![[0.0, 0.0], [1.0, f32::INFINITY], [1.0, 1.0]]);
                }),
                true,
                &["hushcap_caverns", "vertex 1", "bounds_local"],
            ),
            (
                "non-finite region height",
                Box::new(|catalog| catalog.regions[0].max_y_local = Some(f32::INFINITY)),
                true,
                &["hushcap_caverns", "max_y_local"],
            ),
            (
                "non-finite landmark vertex",
                Box::new(|catalog| {
                    let landmark = catalog
                        .landmarks
                        .iter_mut()
                        .find(|landmark| landmark.id == ContentId::new("trapper_ridge_escarpment"))
                        .expect("shipped Ridge landmark");
                    let LandmarkKind::Escarpment(points) = &mut landmark.geometry_local else {
                        panic!("shipped Ridge landmark is an escarpment");
                    };
                    points[1][2] = f32::INFINITY;
                }),
                true,
                &["trapper_ridge_escarpment", "vertex 1"],
            ),
            (
                "non-finite location position standalone",
                Box::new(|catalog| catalog.locations[0].position_local[1] = f32::NAN),
                false,
                &["nivalis", "position_local"],
            ),
            (
                "non-finite landmark second vertex standalone",
                Box::new(|catalog| {
                    let landmark = catalog
                        .landmarks
                        .iter_mut()
                        .find(|landmark| landmark.id == ContentId::new("shelf_escarpment"))
                        .expect("shipped shelf landmark");
                    let LandmarkKind::Escarpment(points) = &mut landmark.geometry_local else {
                        panic!("shipped shelf landmark is an escarpment");
                    };
                    points[1][0] = f32::NAN;
                }),
                false,
                &["shelf_escarpment", "geometry_local", "vertex 1", "NaN"],
            ),
            (
                "non-finite region min height standalone",
                Box::new(|catalog| catalog.regions[0].min_y_local = Some(f32::NAN)),
                false,
                &["hushcap_caverns", "min_y_local", "NaN"],
            ),
            (
                "non-finite region box max standalone",
                Box::new(|catalog| {
                    catalog.regions[0].bounds_local = RegionBounds::Box {
                        min: [0.0, 0.0],
                        max: [f32::INFINITY, 1.0],
                    };
                }),
                false,
                &["hushcap_caverns", "bounds_local.max"],
            ),
            (
                "non-finite region polygon third vertex standalone",
                Box::new(|catalog| {
                    catalog.regions[0].bounds_local =
                        RegionBounds::Polygon(vec![[0.0, 0.0], [1.0, 0.0], [f32::INFINITY, 1.0]]);
                }),
                false,
                &["hushcap_caverns", "vertex 2", "bounds_local"],
            ),
        ];

        for (label, mutate, check_area_refs, expected) in cases {
            let mut catalog = base.clone();
            mutate(&mut catalog);
            let result = if check_area_refs {
                catalog.validate_area_references(&areas)
            } else {
                catalog.validate()
            };
            let error = result.expect_err(label);
            for expected in expected {
                assert!(error.contains(expected), "{label}: {error}");
            }
        }
    }

    #[test]
    fn translation_overflow_names_the_field_and_vertex() {
        let mut areas = shipped_areas();
        let clara = areas
            .areas
            .iter_mut()
            .find(|area| area.id == AreaId::ClaraAbbey)
            .expect("shipped Clara Abbey area");
        clara.origin[0] = 3.2e38;
        let base = shipped_locations();
        let mut landmark = base
            .landmarks
            .iter()
            .find(|landmark| landmark.id == ContentId::new("clara_abbey_escarpment"))
            .expect("shipped Clara landmark")
            .clone();
        let LandmarkKind::Escarpment(points) = &mut landmark.geometry_local else {
            panic!("shipped Clara landmark is an escarpment");
        };
        points[0][0] = 3.2e38;
        // Finite local and origin values whose sum overflows in translation.
        let catalog = Locations {
            locations: Vec::new(),
            landmarks: vec![landmark],
            regions: Vec::new(),
        };
        let error = catalog
            .validate_area_references(&areas)
            .expect_err("overflowing landmark vertex must be rejected");
        for needle in ["clara_abbey_escarpment", "geometry_local", "vertex 0"] {
            assert!(error.contains(needle), "{needle}: {error}");
        }

        let region = RegionDefinition {
            id: ContentId::new("overflow_region"),
            label: "OVERFLOW".to_owned(),
            area: AreaId::ClaraAbbey,
            min_y_local: None,
            max_y_local: None,
            bounds_local: RegionBounds::Box {
                min: [3.2e38, 0.0],
                max: [3.2e38, 1.0],
            },
        };
        let catalog = Locations {
            locations: Vec::new(),
            landmarks: Vec::new(),
            regions: vec![region],
        };
        let error = catalog
            .validate_area_references(&areas)
            .expect_err("overflowing region corner must be rejected");
        for needle in ["overflow_region", "bounds_local.min"] {
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }

    #[test]
    fn hud_label_resolves_regions_vertical_cave_overlaps_and_area_fallbacks() {
        let areas = shipped_areas();
        let mut catalog = Locations {
            locations: vec![LocationDefinition {
                id: ContentId::new("nivalis"),
                name: "Nivalis".to_owned(),
                kind: LocationKind::Settlement,
                area: AreaId::NivalisBasin,
                position_local: [0.0, 0.0, 0.0],
                radius_m: 10.0,
                xp: 0,
            }],
            landmarks: Vec::new(),
            regions: vec![
                RegionDefinition {
                    id: ContentId::new("cavern"),
                    label: "CAVERN".to_owned(),
                    area: AreaId::NivalisBasin,
                    min_y_local: None,
                    max_y_local: Some(5.0),
                    bounds_local: RegionBounds::Box {
                        min: [0.0, 20.0],
                        max: [20.0, 40.0],
                    },
                },
                RegionDefinition {
                    id: ContentId::new("flats"),
                    label: "FLATS".to_owned(),
                    area: AreaId::NivalisBasin,
                    min_y_local: None,
                    max_y_local: None,
                    bounds_local: RegionBounds::Polygon(vec![
                        [-30.0, 10.0],
                        [-10.0, 10.0],
                        [-10.0, 30.0],
                        [-30.0, 30.0],
                    ]),
                },
                RegionDefinition {
                    id: ContentId::new("settlement"),
                    label: "SETTLEMENT".to_owned(),
                    area: AreaId::NivalisBasin,
                    min_y_local: None,
                    max_y_local: None,
                    bounds_local: RegionBounds::Box {
                        min: [-12.0, -10.0],
                        max: [12.0, 15.0],
                    },
                },
            ],
        };

        assert_eq!(
            catalog.hud_label(&areas, AreaId::NivalisBasin, [0.0, 0.0, 0.0]),
            "SETTLEMENT"
        );
        // Outside every Region falls back to Area::NivalisBasin's display name.
        assert_eq!(
            catalog.hud_label(&areas, AreaId::NivalisBasin, [0.0, 0.0, -25.0]),
            "NIVALIS BASIN"
        );
        // Overlapping Regions pick the first matching catalog entry, and reverse crossings restore it.
        assert_eq!(
            catalog.hud_label(&areas, AreaId::NivalisBasin, [-11.0, 0.0, 12.0]),
            "FLATS"
        );
        assert_eq!(
            catalog.hud_label(&areas, AreaId::NivalisBasin, [0.0, 0.0, 12.0]),
            "SETTLEMENT"
        );
        // Vertical ceiling separates an underground Region from terrain above.
        assert_eq!(
            catalog.hud_label(&areas, AreaId::NivalisBasin, [10.0, 0.0, 30.0]),
            "CAVERN"
        );
        assert_eq!(
            catalog.hud_label(&areas, AreaId::NivalisBasin, [10.0, 10.0, 30.0]),
            "NIVALIS BASIN"
        );
        // Area without Regions uses its own fallback display name regardless of coordinates.
        assert_eq!(
            catalog.hud_label(&areas, AreaId::OldRelay, [0.0, 0.0, 0.0]),
            "THE OLD RELAY"
        );

        catalog.regions.insert(
            0,
            RegionDefinition {
                id: ContentId::new("inner"),
                label: "INNER".to_owned(),
                area: AreaId::NivalisBasin,
                min_y_local: None,
                max_y_local: None,
                bounds_local: RegionBounds::Box {
                    min: [-2.0, -2.0],
                    max: [2.0, 2.0],
                },
            },
        );
        assert_eq!(
            catalog.hud_label(&areas, AreaId::NivalisBasin, [0.0, 0.0, 0.0]),
            "INNER"
        );
        assert_eq!(
            catalog.hud_label(&areas, AreaId::NivalisBasin, [5.0, 0.0, 0.0]),
            "SETTLEMENT"
        );
    }
}
