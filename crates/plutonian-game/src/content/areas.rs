use super::{Catalog, ContentId};
use crate::world::lighting::LightingProfileId;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

super::ids::catalog_id!(
    /// An Area's identity. Membership comes from the Area catalog;
    /// the constants here are only the Areas Rust mechanics single out.
    AreaId
);

#[expect(
    non_upper_case_globals,
    reason = "Story hooks are written as PascalCase constants matching the catalog keys."
)]
impl AreaId {
    pub const NivalisBasin: Self = Self::new("nivalis_basin");
    pub const OldRelay: Self = Self::new("old_relay");
    pub const WormNest: Self = Self::new("worm_nest");
    pub const InnCellar: Self = Self::new("inn_cellar");
    pub const ClaraAbbey: Self = Self::new("clara_abbey");
    pub const TrapperRidge: Self = Self::new("trapper_ridge");
}

impl Default for AreaId {
    fn default() -> Self {
        Self::NivalisBasin
    }
}

impl Serialize for AreaId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.key())
    }
}

impl schemars::JsonSchema for AreaId {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        "AreaId".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "format": "area-id",
        })
    }
}

/// Areas Rust mechanics name, so the catalog has to supply each one.
const HOOKS: [(AreaId, &str); 6] = [
    (AreaId::NivalisBasin, "the starting and default Area"),
    (AreaId::OldRelay, "the archive hatch"),
    (AreaId::WormNest, "the descent burrow"),
    (AreaId::InnCellar, "the inn cellar hatch"),
    (AreaId::ClaraAbbey, "the Clara pass"),
    (AreaId::TrapperRidge, "the Trapper's pass"),
];

/// Whether an Area is a large piece of the outdoor map or an enclosed
/// space entered from another Area.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
pub enum AreaKind {
    #[default]
    Outdoor,
    Interior,
}

/// One aligned visual/collision scene pair making up an Area's terrain.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaScene {
    pub visual: String,
    pub collision: String,
}

/// The facts that make one Area different from another. Shared code reads
/// these instead of matching on the Area; unique behavior stays in Rust
/// and selects Areas by the constants above.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaDefinition {
    pub id: AreaId,
    /// Fallback HUD label when no named Region in this Area matches.
    pub hud_label: String,
    #[serde(default)]
    pub kind: AreaKind,
    /// For an interior, the Area that holds its main entrance.
    #[serde(default)]
    pub entrance_area: Option<AreaId>,
    /// World-space origin the Area's scenes are placed at.
    #[serde(default)]
    pub origin: [f32; 3],
    /// Aligned visual/collision scene pairs, in spawn order. The Crossing
    /// terrain loads with Nivalis Basin's own fixture set, not here.
    pub scenes: Vec<AreaScene>,
    /// Optional visual-only backdrop scene (no collision), suggested from
    /// inside this Area toward a neighbor.
    #[serde(default)]
    pub backdrop: Option<String>,
    /// The lighting profile this Area uses by default.
    pub lighting: LightingProfileId,
    /// The profile under a roof or in shelter, where it differs.
    #[serde(default)]
    pub sheltered_lighting: Option<LightingProfileId>,
    /// Whether this Area has a map sheet. Outdoor Areas always do.
    #[serde(default)]
    pub map_sheet: bool,
}

/// One end of a border or doorway: using `portal`'s mouth while in `area`
/// lands in the other end's Area at `landing`, facing `yaw`.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionEnd {
    pub area: AreaId,
    /// The Rust portal fixture key (`DungeonTarget`) at this end's mouth.
    pub portal: String,
    /// Probe origin in the destination Area, above the landing ground.
    pub landing: [f32; 3],
    /// Arrival camera yaw in the destination Area, radians.
    pub yaw: f32,
}

/// A border or doorway joining two Areas, authored as both ends together
/// so it cannot lead out without leading back.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AreaTransition {
    pub id: ContentId,
    pub ends: Vec<TransitionEnd>,
}

/// Where a way through leaves one Area's map sheet for another's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetBorder {
    pub neighbor: AreaId,
    /// World position on this side of the border.
    pub position: [f32; 3],
}

#[derive(Asset, TypePath, Resource, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Areas {
    pub areas: Vec<AreaDefinition>,
    #[serde(default)]
    pub transitions: Vec<AreaTransition>,
}

impl Catalog for Areas {
    const PATH: &'static str = "data://areas/catalog.area.ron";
    const EXTENSION: &'static str = "area.ron";
}

impl Areas {
    pub fn get(&self, area: AreaId) -> Option<&AreaDefinition> {
        self.areas.iter().find(|definition| definition.id == area)
    }

    /// The definition for `area`. Panics naming the missing key when the
    /// catalog has no entry: silently substituting another Area would
    /// hide a broken reference behind the wrong label or lighting.
    pub fn expect(&self, area: AreaId) -> &AreaDefinition {
        self.get(area)
            .unwrap_or_else(|| panic!("Area catalog has no definition for Area {area}"))
    }

    pub fn ids(&self) -> impl Iterator<Item = AreaId> + '_ {
        self.areas.iter().map(|definition| definition.id)
    }

    /// Whether `area` is defined in this catalog.
    pub fn contains(&self, area: AreaId) -> bool {
        self.get(area).is_some()
    }

    /// Whether `area` is under the open sky: an outdoor Area.
    pub fn is_outdoor(&self, area: AreaId) -> bool {
        self.get(area)
            .is_none_or(|definition| definition.kind == AreaKind::Outdoor)
    }

    pub fn has_map_sheet(&self, area: AreaId) -> bool {
        self.get(area)
            .is_some_and(|definition| definition.map_sheet)
    }

    /// The outdoor Area at the end of `area`'s entrance chain,
    /// which is `area` itself when it is outdoors.
    pub fn outdoor_area(&self, area: AreaId) -> AreaId {
        let mut current = area;
        while let Some(entrance) = self.expect(current).entrance_area {
            current = entrance;
        }
        current
    }

    /// The ways from `area` to neighbors that have their own map sheet.
    /// Mouth fixtures live in Rust, so each border sits where the way back
    /// lands, a few steps from the mouth.
    pub fn sheet_borders(&self, area: AreaId) -> impl Iterator<Item = SheetBorder> + '_ {
        self.transitions
            .iter()
            .filter(move |transition| transition.ends.iter().any(|end| end.area == area))
            .flat_map(|transition| &transition.ends)
            .filter(move |end| end.area != area && self.has_map_sheet(end.area))
            .map(|far_end| SheetBorder {
                neighbor: far_end.area,
                position: far_end.landing,
            })
    }

    /// Fallback HUD label for `area`.
    pub fn hud_label(&self, area: AreaId) -> &str {
        self.expect(area).hud_label.as_str()
    }

    /// The transition end reached by using `portal` while in `area`, with
    /// the destination Area it lands in.
    pub fn transition_from(&self, area: AreaId, portal: &str) -> Option<(&TransitionEnd, AreaId)> {
        let transition = self.transitions.iter().find(|transition| {
            transition
                .ends
                .iter()
                .any(|end| end.area == area && end.portal == portal)
        })?;
        let from = transition
            .ends
            .iter()
            .find(|end| end.area == area && end.portal == portal)?;
        let destination = transition
            .ends
            .iter()
            .find(|end| end.area != area)
            .map(|end| end.area)?;
        Some((from, destination))
    }

    pub fn validate(&self) -> Result<(), String> {
        let ids = self.validate_definitions()?;
        self.validate_entrance_chains()?;
        self.validate_transitions(&ids)
    }

    fn validate_definitions(&self) -> Result<BTreeSet<AreaId>, String> {
        let mut ids = BTreeSet::new();
        for definition in &self.areas {
            let area = definition.id;
            if !ids.insert(area) {
                return Err(format!("Area {area}: duplicate definition"));
            }
            if definition.hud_label.trim().is_empty() {
                return Err(format!("Area {area}: missing hud_label"));
            }
            if definition.scenes.is_empty() {
                return Err(format!("Area {area}: missing scenes"));
            }
            for scene in &definition.scenes {
                for (field, path) in [("visual", &scene.visual), ("collision", &scene.collision)] {
                    if !is_model_path(path) {
                        return Err(format!("Area {area}: invalid scenes.{field} {path:?}"));
                    }
                }
            }
            if let Some(backdrop) = &definition.backdrop
                && !is_model_path(backdrop)
            {
                return Err(format!("Area {area}: invalid backdrop {backdrop:?}"));
            }
            if !Vec3::from_array(definition.origin).is_finite() {
                return Err(format!("Area {area}: invalid origin"));
            }
            match definition.kind {
                AreaKind::Outdoor => {
                    if definition.entrance_area.is_some() {
                        return Err(format!(
                            "Area {area}: entrance_area is only for interior Areas"
                        ));
                    }
                    if !definition.map_sheet {
                        return Err(format!(
                            "Area {area}: missing map_sheet (outdoor Areas always have one)"
                        ));
                    }
                }
                AreaKind::Interior => {
                    let Some(entrance) = definition.entrance_area else {
                        return Err(format!(
                            "Area {area}: missing entrance_area (interiors name the Area holding their main entrance)"
                        ));
                    };
                    if entrance == area {
                        return Err(format!("Area {area}: entrance_area names itself"));
                    }
                }
            }
        }
        for definition in &self.areas {
            if let Some(entrance) = definition.entrance_area
                && !ids.contains(&entrance)
            {
                return Err(format!(
                    "Area {}: entrance_area {entrance} is not a defined Area",
                    definition.id
                ));
            }
        }
        for (id, hook) in HOOKS {
            if !ids.contains(&id) {
                return Err(format!("Area {id}: missing definition required by {hook}"));
            }
        }
        Ok(ids)
    }

    /// Every interior's entrance chain must reach an outdoor Area.
    fn validate_entrance_chains(&self) -> Result<(), String> {
        for definition in &self.areas {
            let mut current = definition.id;
            let mut seen = BTreeSet::new();
            while let Some(entry) = self.get(current) {
                match entry.kind {
                    AreaKind::Outdoor => break,
                    AreaKind::Interior => {
                        if !seen.insert(current) {
                            return Err(format!(
                                "Area {}: entrance_area chain cycles at {current} and never reaches an outdoor Area",
                                definition.id
                            ));
                        }
                        current = entry
                            .entrance_area
                            .expect("interior entrance_area validated above");
                    }
                }
            }
        }
        Ok(())
    }

    fn validate_transitions(&self, ids: &BTreeSet<AreaId>) -> Result<(), String> {
        let mut transition_ids = BTreeSet::new();
        let mut portal_ends = BTreeSet::new();
        let mut connected = BTreeSet::new();
        for transition in &self.transitions {
            if !transition_ids.insert(transition.id) {
                return Err(format!(
                    "Transition {}: duplicate transition",
                    transition.id
                ));
            }
            if transition.ends.len() != 2 {
                return Err(format!(
                    "Transition {}: ends must name both Areas (found {})",
                    transition.id,
                    transition.ends.len()
                ));
            }
            let [first, second] = &transition.ends[..] else {
                unreachable!("ends length checked above");
            };
            if first.area == second.area {
                return Err(format!(
                    "Transition {}: both ends are in Area {}",
                    transition.id, first.area
                ));
            }
            for end in &transition.ends {
                if !ids.contains(&end.area) {
                    return Err(format!(
                        "Transition {}: ends.area {} is not a defined Area",
                        transition.id, end.area
                    ));
                }
                if end.portal.trim().is_empty() {
                    return Err(format!(
                        "Transition {} in Area {}: missing ends.portal",
                        transition.id, end.area
                    ));
                }
                if !portal_ends.insert((end.area, end.portal.clone())) {
                    return Err(format!(
                        "Transition {}: duplicate portal {:?} in Area {}",
                        transition.id, end.portal, end.area
                    ));
                }
                if !Vec3::from_array(end.landing).is_finite() || !end.yaw.is_finite() {
                    return Err(format!(
                        "Transition {} in Area {}: invalid ends.landing or ends.yaw",
                        transition.id, end.area
                    ));
                }
                connected.insert(end.area);
            }
        }
        for definition in &self.areas {
            if definition.kind == AreaKind::Outdoor && !connected.contains(&definition.id) {
                return Err(format!(
                    "Area {}: missing transition (outdoor Areas connect to a neighbor)",
                    definition.id
                ));
            }
        }
        Ok(())
    }

    /// Reject a reference to an Area this catalog does not define, naming
    /// the referring record and field.
    pub fn require(&self, area: AreaId, context: &str) -> Result<(), String> {
        if self.contains(area) {
            Ok(())
        } else {
            Err(format!("{context}: unknown area {area}"))
        }
    }
}

fn is_model_path(path: &str) -> bool {
    path.starts_with("models/") && path.ends_with(".glb") && !path.contains('\\')
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_areas() -> Areas {
    let areas: Areas = ron::from_str(include_str!("../../../../data/areas/catalog.area.ron"))
        .expect("Area catalog parses");
    areas.validate().expect("Area catalog validates");
    areas
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped() -> Areas {
        ron::from_str(include_str!("../../../../data/areas/catalog.area.ron"))
            .expect("shipped Area catalog parses")
    }

    #[test]
    fn shipped_areas_validate_and_resolve_transitions_both_ways() {
        let areas = shipped();
        areas.validate().expect("shipped Areas validate");
        crate::dungeon::validate_transition_portals(&areas, &crate::dungeon::ShippedMouth::ALL)
            .expect("shipped portals pass the boot validation path");
        for (id, _) in HOOKS {
            assert!(areas.contains(id), "{id} hook supplied");
        }
        let (end, destination) = areas
            .transition_from(AreaId::NivalisBasin, "hatch")
            .expect("hatch leaves Nivalis Basin");
        assert_eq!(destination, AreaId::OldRelay);
        assert!(Vec3::from_array(end.landing).is_finite());
        let (_, back) = areas
            .transition_from(AreaId::OldRelay, "exit")
            .expect("exit leaves the Old Relay");
        assert_eq!(back, AreaId::NivalisBasin);
        assert!(areas.is_outdoor(AreaId::ClaraAbbey));
        assert!(!areas.is_outdoor(AreaId::WormNest));
        // The HUD fallback comes from the catalog definition itself.
        let mut relabeled = areas.clone();
        relabeled
            .areas
            .iter_mut()
            .find(|definition| definition.id == AreaId::InnCellar)
            .expect("inn cellar definition")
            .hud_label = "RELABELED CELLAR".to_owned();
        assert_eq!(relabeled.hud_label(AreaId::InnCellar), "RELABELED CELLAR");
        assert_ne!(
            relabeled.hud_label(AreaId::InnCellar),
            areas.hud_label(AreaId::OldRelay)
        );
    }

    #[test]
    fn validation_names_the_area_and_missing_fact() {
        let mut areas = shipped();

        let mut broken = areas.clone();
        broken.areas[0].hud_label.clear();
        let error = broken.validate().expect_err("empty label rejected");
        assert!(error.contains("hud_label"), "{error}");

        let mut broken = areas.clone();
        broken.areas[0].scenes.clear();
        let error = broken.validate().expect_err("missing scenes rejected");
        assert!(error.contains("scenes"), "{error}");

        let mut broken = areas.clone();
        broken
            .areas
            .iter_mut()
            .find(|definition| definition.kind == AreaKind::Interior)
            .expect("an interior")
            .entrance_area = None;
        let error = broken.validate().expect_err("missing entrance rejected");
        assert!(error.contains("entrance_area"), "{error}");

        let mut broken = areas.clone();
        broken.areas[0].map_sheet = false;
        let error = broken
            .validate()
            .expect_err("outdoor without map sheet rejected");
        assert!(error.contains("map_sheet"), "{error}");

        let mut broken = areas.clone();
        broken.transitions.retain(|transition| {
            transition
                .ends
                .iter()
                .all(|end| end.area != AreaId::ClaraAbbey)
        });
        let error = broken
            .validate()
            .expect_err("disconnected outdoor rejected");
        assert!(
            error.contains("clara_abbey") && error.contains("transition"),
            "{error}"
        );

        areas.areas[0].hud_label = "X".to_owned();
        assert!(areas.validate().is_ok());
    }

    #[test]
    fn a_small_test_area_needs_only_a_definition() {
        // A new Area joins by adding one definition (reusing shipped scenes
        // here) and its transitions; shared lookups read it with no new
        // per-Area branch.
        let mut areas = shipped();
        let mut definition = areas.expect(AreaId::ClaraAbbey).clone();
        definition.id = AreaId::new("test_area");
        definition.hud_label = "TEST AREA".to_owned();
        definition.entrance_area = None;
        areas.areas.push(definition);
        areas.transitions.push(AreaTransition {
            id: ContentId::new("test_area_border"),
            ends: vec![
                TransitionEnd {
                    area: AreaId::NivalisBasin,
                    portal: "test_border".to_owned(),
                    landing: [0.0, 3.0, 0.0],
                    yaw: 0.0,
                },
                TransitionEnd {
                    area: AreaId::new("test_area"),
                    portal: "test_border_return".to_owned(),
                    landing: [0.0, 3.0, 0.0],
                    yaw: std::f32::consts::PI,
                },
            ],
        });
        areas.validate().expect("test Area validates");
        // The extra Area runs through the same portal validation as
        // shipped content: ordinary catalog keys need no Rust fixture
        // enum entry, only the hook portals must resolve on their side.
        let mut fixtures = crate::dungeon::ShippedMouth::ALL.to_vec();
        fixtures.push(crate::dungeon::ShippedMouth {
            key: "test_border",
            area: AreaId::NivalisBasin,
            hook: None,
        });
        fixtures.push(crate::dungeon::ShippedMouth {
            key: "test_border_return",
            area: AreaId::new("test_area"),
            hook: None,
        });
        crate::dungeon::validate_transition_portals(&areas, &fixtures)
            .expect("test Area passes the boot validation path");
        let test_area = AreaId::new("test_area");
        assert!(areas.is_outdoor(test_area));
        assert_eq!(areas.hud_label(test_area), "TEST AREA");
        let (_, destination) = areas
            .transition_from(AreaId::NivalisBasin, "test_border")
            .expect("test border resolves");
        assert_eq!(destination, test_area);
    }
}
