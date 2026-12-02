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
    WaystoneTrail(Vec<[f32; 3]>),
    Escarpment(Vec<[f32; 3]>),
}

impl LandmarkKind {
    pub(crate) fn points(&self) -> &[[f32; 3]] {
        match self {
            Self::Beacon(point) | Self::Hatch(point) => std::slice::from_ref(point),
            Self::WaystoneTrail(points) | Self::Escarpment(points) => points,
        }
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
            if matches!(
                landmark.kind,
                LandmarkKind::WaystoneTrail(_) | LandmarkKind::Escarpment(_)
            ) && points.len() < 2
            {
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
        Ok(())
    }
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
    }
}
