use crate::{
    Catalog, ContentId, DialogueCatalog, NoticeId,
    catalog::{is_finite_array, is_model_path},
    recipes::RecipeStation,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

crate::catalog_id!(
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
    pub const MethaneMine: Self = Self::new("methane_mine");
    pub const IceVault: Self = Self::new("ice_vault");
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
/// The Nivalis Basin, Old Relay and Worm Nest identities are required by
/// `REQUIRED_STORY_BINDINGS` below.
const HOOKS: [(AreaId, &str); 3] = [
    (AreaId::InnCellar, "the inn cellar hatch"),
    (AreaId::ClaraAbbey, "the Clara pass"),
    (AreaId::TrapperRidge, "the Trapper's pass"),
];

/// The bed a new Campaign starts beside, and where a reset without a
/// checkpoint returns the player.
pub const STARTING_TENT_BED: ContentId = ContentId::new("starting_tent_bed");

/// The crossing inn's bed, which the inn policy refuses until its quest
/// hand-in.
pub const CROSSING_INN_BED: ContentId = ContentId::new("crossing_inn_bed");

/// The methane mine's bunkhouse cot, refused while the Clan holds the mine.
pub const METHANE_MINE_BED: ContentId = ContentId::new("methane_mine_bed");

/// Beds Rust mechanics name, with the Area each one has to stand in.
const BED_HOOKS: [(ContentId, AreaId, &str); 3] = [
    (
        STARTING_TENT_BED,
        AreaId::NivalisBasin,
        "the Campaign start",
    ),
    (CROSSING_INN_BED, AreaId::NivalisBasin, "the inn policy"),
    (
        METHANE_MINE_BED,
        AreaId::MethaneMine,
        "the occupied mine policy",
    ),
];

/// Identity of a lighting profile authored on an Area or resolved at runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LightingProfileId {
    NivalisCourtyard,
    NivalisShelter,
    InnThreshold,
    InnInterior,
    SurfaceTrail,
    SurfaceCavern,
    SawjawCave,
    HushcapCaverns,
    OldRelay,
    WormNest,
    InnCellar,
    HighIce,
    AbbeyInterior,
    FracturedIce,
    SmokeArena,
}

impl LightingProfileId {
    /// Whether this profile represents an enclosed dark cavern, cave, or cellar.
    pub const fn is_dark(self) -> bool {
        matches!(
            self,
            Self::SurfaceCavern
                | Self::SawjawCave
                | Self::HushcapCaverns
                | Self::OldRelay
                | Self::WormNest
                | Self::InnCellar
        )
    }
}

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

/// A checkpoint bed authored on its Area.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BedDefinition {
    /// Stable identity stored in saves, unique across all Areas.
    pub id: ContentId,
    /// Debug name of the bed.
    pub name: String,
    /// Interaction point, in metres relative to the Area's `origin`.
    pub anchor_local: [f32; 3],
    /// Vector from the interaction point to where the player wakes.
    pub arrival_offset: [f32; 3],
}

/// Renderer-independent appearance shared by authored Area point lights.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PointLightProfileDefinition {
    /// Stable key referenced by an Area's light sites.
    pub id: ContentId,
    /// sRGB tint channels in the inclusive range 0–1.
    pub srgb: [f32; 3],
    /// Apparent source radius in metres.
    pub radius_m: f32,
    /// Whether the rendered light enables contact shadows.
    pub contact_shadows: bool,
}

/// One reusable-profile point light placed in an Area's local coordinates.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AreaPointLightDefinition {
    /// Appearance profile defined by [`Areas::point_light_profiles`].
    pub profile: ContentId,
    /// Position in metres relative to the owning Area's origin.
    pub position_local: [f32; 3],
    /// Emitted luminous flux in lumens.
    pub lumens: f32,
    /// Light reach in metres.
    pub range_m: f32,
    /// Optional descriptive scene name.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether standalone exterior art previews include this Nivalis light.
    #[serde(default)]
    pub outpost_preview: bool,
}

/// One crafting station or cooking pot placed in an Area's local coordinates.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AreaStationDefinition {
    /// Station kind offered at this site.
    pub kind: RecipeStation,
    /// Ground center in metres relative to the owning Area's origin.
    pub ground_local: [f32; 3],
}

/// One readable site placed in an Area's local coordinates, showing a
/// dialogue notice.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ReadableNoticeDefinition {
    /// Identity of the site, unique within its Area.
    pub id: ContentId,
    /// Debug name of the site.
    pub name: String,
    /// The prompt the player reads when the site may be used.
    pub prompt: String,
    /// Exact interaction point, in metres relative to the Area's `origin`.
    pub anchor_local: [f32; 3],
    /// The dialogue notice the site shows.
    pub notice: NoticeId,
}

/// A checkpoint bed with its owning Area and world-space points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedBed<'a> {
    pub area: AreaId,
    pub name: &'a str,
    /// World-space interaction point.
    pub anchor: [f32; 3],
    /// World-space point where the player wakes.
    pub arrival: [f32; 3],
}

/// Visual-only backdrop scene (no collision) supplying a sky panorama and moon
/// centered over an outdoor Area.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AreaBackdropDefinition {
    /// GLB asset path supplying the `Polar night` and `Charon` nodes.
    pub model: String,
    /// Sky center in metres relative to the owning Area's `origin`.
    pub center_local: [f32; 3],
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
    /// Optional visual-only backdrop scene (no collision) supplying sky
    /// geometry centered over an outdoor Area.
    #[serde(default)]
    pub backdrop: Option<AreaBackdropDefinition>,
    /// The lighting profile this Area uses by default.
    pub lighting: LightingProfileId,
    /// The profile under a roof or in shelter, where it differs.
    #[serde(default)]
    pub sheltered_lighting: Option<LightingProfileId>,
    /// Whether this Area has a map sheet. Outdoor Areas always do.
    #[serde(default)]
    pub map_sheet: bool,
    /// Checkpoint beds standing in this Area.
    #[serde(default)]
    pub beds: Vec<BedDefinition>,
    /// Static point lights owned by this Area instance.
    #[serde(default)]
    pub point_lights: Vec<AreaPointLightDefinition>,
    /// Static crafting stations and cooking pots owned by this Area instance.
    #[serde(default)]
    pub stations: Vec<AreaStationDefinition>,
    /// Static readable sites owned by this Area instance.
    #[serde(default)]
    pub readable_notices: Vec<ReadableNoticeDefinition>,
}

/// How a portal mouth selects its obstructed-landing notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum MouthObstruction {
    Passage,
    OldRelayHatch,
    WormNestBurrow,
    InnCellarHatch,
    ClaraPass,
    TrapperPass,
}

/// Visual representation for a transition mouth, independent of access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum MouthVisual {
    /// Geometry already exists in the Area scene.
    Scene,
    /// Procedural hatch lid, ring, and handle children.
    Hatch,
}

/// The permission a gated mouth requires. Gameplay owns each decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum MouthGateKind {
    BeaconPowered,
    CellarKeyHeld,
}

impl MouthGateKind {
    /// The one directed route this gate belongs on.
    pub const fn required_route(self) -> RouteIdentity {
        match self {
            Self::BeaconPowered => RELAY_ENTRANCE,
            Self::CellarKeyHeld => CELLAR_ENTRANCE,
        }
    }
}

/// An access requirement on a mouth and the prompt shown while unmet.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MouthGate {
    pub kind: MouthGateKind,
    pub blocked_label: String,
}

/// Authored world-fixture metadata for one end of a transition.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionMouth {
    /// Mouth anchor in the source Area's local metres.
    pub anchor_local: [f32; 3],
    /// Debug entity name for the spawned mouth root.
    pub name: String,
    /// The prompt the player reads when the mouth may be used.
    pub label: String,
    /// Which notice an obstructed landing shows.
    pub obstruction: MouthObstruction,
    pub visual: MouthVisual,
    /// Omitted when anyone may pass.
    #[serde(default)]
    pub gate: Option<MouthGate>,
}

/// One end of a border or doorway: using `portal`'s mouth while in `area`
/// lands in the other end's Area at `landing_local` (relative to that
/// destination Area's `origin`), facing `yaw`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransitionEnd {
    pub area: AreaId,
    /// The portal key at this end's mouth, unique within `area`.
    pub portal: ContentId,
    /// Probe origin in the destination Area's local metres, above the landing ground.
    pub landing_local: [f32; 3],
    /// Arrival camera yaw in the destination Area, radians.
    pub yaw: f32,
    /// Authored mouth fixture spawned in `area`.
    pub mouth: TransitionMouth,
}

/// A resolved one-way transition route with the landing probe translated
/// into world space using the destination Area's `origin`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedTransition<'a> {
    pub transition_id: ContentId,
    pub source_area: AreaId,
    pub source_portal: &'a str,
    pub destination: AreaId,
    /// World-space probe origin above the landing ground in `destination`.
    pub landing_world: [f32; 3],
    /// Arrival camera yaw in `destination`, radians.
    pub yaw: f32,
}

impl AreaDefinition {
    /// Translate an Area-local metre coordinate into world space using this
    /// Area's `origin`. Returns `None` if either input or the sum is non-finite.
    pub fn local_to_world(&self, local: [f32; 3]) -> Option<[f32; 3]> {
        if !is_finite_array(self.origin) || !is_finite_array(local) {
            return None;
        }
        let world = [
            self.origin[0] + local[0],
            self.origin[1] + local[1],
            self.origin[2] + local[2],
        ];
        is_finite_array(world).then_some(world)
    }

    /// Place one of this Area's beds in the world. Returns `None` when any
    /// input or either sum is non-finite.
    fn resolve_bed<'a>(&self, bed: &'a BedDefinition) -> Option<ResolvedBed<'a>> {
        let anchor = self.local_to_world(bed.anchor_local)?;
        let arrival = [
            anchor[0] + bed.arrival_offset[0],
            anchor[1] + bed.arrival_offset[1],
            anchor[2] + bed.arrival_offset[2],
        ];
        is_finite_array(arrival).then_some(ResolvedBed {
            area: self.id,
            name: &bed.name,
            anchor,
            arrival,
        })
    }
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

/// One exact direction of a shipped transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteIdentity {
    pub transition_id: ContentId,
    pub source_area: AreaId,
    pub source_portal: ContentId,
    pub destination: AreaId,
}

impl RouteIdentity {
    pub fn matches(&self, route: &ResolvedTransition<'_>) -> bool {
        route.transition_id == self.transition_id
            && route.source_area == self.source_area
            && route.source_portal == self.source_portal.as_str()
            && route.destination == self.destination
    }
}

impl std::fmt::Display for RouteIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Transition {} source {}/{} -> {}",
            self.transition_id, self.source_area, self.source_portal, self.destination
        )
    }
}

/// The way down into the Old Relay from Nivalis Basin.
pub const RELAY_ENTRANCE: RouteIdentity = RouteIdentity {
    transition_id: ContentId::new("old_relay_hatch"),
    source_area: AreaId::NivalisBasin,
    source_portal: ContentId::new("hatch"),
    destination: AreaId::OldRelay,
};

const CELLAR_ENTRANCE: RouteIdentity = RouteIdentity {
    transition_id: ContentId::new("inn_cellar_hatch"),
    source_area: AreaId::NivalisBasin,
    source_portal: ContentId::new("inn_cellar_entrance"),
    destination: AreaId::InnCellar,
};

/// Gates that must each appear exactly once, on their required route.
const REQUIRED_MOUTH_GATES: [MouthGateKind; 2] =
    [MouthGateKind::BeaconPowered, MouthGateKind::CellarKeyHeld];

/// A gameplay response selected by one exact directed Area route.
/// The content crate names the response; gameplay owns its mutation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryEffect {
    EnteredRelay,
    OfferCavernReport,
    EnteredWormNest,
}

/// A required story binding between a shipped transition and its gameplay
/// response. These declarations are shared by catalog validation and route
/// selection so authored identities cannot drift apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequiredStoryBinding {
    pub route: RouteIdentity,
    pub effect: StoryEffect,
}

/// Story responses that require an exact, validated directed route.
pub const REQUIRED_STORY_BINDINGS: [RequiredStoryBinding; 3] = [
    RequiredStoryBinding {
        route: RELAY_ENTRANCE,
        effect: StoryEffect::EnteredRelay,
    },
    RequiredStoryBinding {
        route: RouteIdentity {
            transition_id: ContentId::new("old_relay_hatch"),
            source_area: AreaId::OldRelay,
            source_portal: ContentId::new("exit"),
            destination: AreaId::NivalisBasin,
        },
        effect: StoryEffect::OfferCavernReport,
    },
    RequiredStoryBinding {
        route: RouteIdentity {
            transition_id: ContentId::new("worm_nest_burrow"),
            source_area: AreaId::NivalisBasin,
            source_portal: ContentId::new("worm_nest_entrance"),
            destination: AreaId::WormNest,
        },
        effect: StoryEffect::EnteredWormNest,
    },
];

#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Areas {
    pub areas: Vec<AreaDefinition>,
    /// Reusable appearance profiles for static Area point lights.
    #[serde(default)]
    pub point_light_profiles: Vec<PointLightProfileDefinition>,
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

    /// The checkpoint bed `id` names, placed in the world from the catalog
    /// alone, whether or not its Area is loaded.
    pub fn bed(&self, id: ContentId) -> Option<ResolvedBed<'_>> {
        self.areas.iter().find_map(|definition| {
            let bed = definition.beds.iter().find(|bed| bed.id == id)?;
            definition.resolve_bed(bed)
        })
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

    /// Translate an Area-local metre coordinate into world space using `area`'s
    /// `origin`.
    pub fn local_to_world(&self, area: AreaId, local: [f32; 3]) -> Result<[f32; 3], String> {
        let definition = self
            .get(area)
            .ok_or_else(|| format!("Area {area}: not defined"))?;
        if !is_finite_array(definition.origin) {
            return Err(format!("Area {area}: invalid origin"));
        }
        if !is_finite_array(local) {
            return Err(format!("Area {area}: invalid local coordinate"));
        }
        definition
            .local_to_world(local)
            .ok_or_else(|| format!("Area {area}: local-to-world translation overflowed"))
    }

    /// Translate a world-space metre coordinate into `area`'s local space by
    /// subtracting its `origin` on all three axes (X, Y and Z).
    pub fn world_to_local(&self, area: AreaId, world: [f32; 3]) -> Result<[f32; 3], String> {
        let definition = self
            .get(area)
            .ok_or_else(|| format!("Area {area}: not defined"))?;
        if !is_finite_array(definition.origin) {
            return Err(format!("Area {area}: invalid origin"));
        }
        if !is_finite_array(world) {
            return Err(format!("Area {area}: invalid world coordinate"));
        }
        let local = [
            world[0] - definition.origin[0],
            world[1] - definition.origin[1],
            world[2] - definition.origin[2],
        ];
        is_finite_array(local)
            .then_some(local)
            .ok_or_else(|| format!("Area {area}: world-to-local translation overflowed"))
    }

    /// Translate an Area-local horizontal coordinate into world space.
    /// Only X and Z are translated, by `area`'s `origin[0]` and `origin[2]`
    /// respectively; the second component is Z. Y is not translated: it is
    /// projected to zero for the checked XYZ conversion and not returned.
    pub fn local_xz_to_world(&self, area: AreaId, local_xz: [f32; 2]) -> Result<[f32; 2], String> {
        let world = self.local_to_world(area, [local_xz[0], 0.0, local_xz[1]])?;
        Ok([world[0], world[2]])
    }

    /// Translate an Area-local height into world space. Only Y is translated,
    /// by `area`'s `origin[1]`; X and Z are projected to zero for the checked
    /// XYZ conversion and not returned.
    pub fn local_y_to_world(&self, area: AreaId, local_y: f32) -> Result<f32, String> {
        let world = self.local_to_world(area, [0.0, local_y, 0.0])?;
        Ok(world[1])
    }

    /// The ways from `area` to neighbors that have their own map sheet.
    /// Mouth fixtures live in Rust, so each border sits where the way back
    /// lands, a few steps from the mouth.
    pub fn sheet_borders(&self, area: AreaId) -> impl Iterator<Item = SheetBorder> + '_ {
        self.resolved_transitions()
            .filter(move |route| route.destination == area && self.has_map_sheet(route.source_area))
            .map(|route| SheetBorder {
                neighbor: route.source_area,
                position: route.landing_world,
            })
    }

    /// Fallback HUD label for `area`.
    pub fn hud_label(&self, area: AreaId) -> &str {
        self.expect(area).hud_label.as_str()
    }

    /// Resolve the route reached by using `portal` while in `area`.
    pub fn transition_from(&self, area: AreaId, portal: &str) -> Option<ResolvedTransition<'_>> {
        let transition = self.transitions.iter().find(|transition| {
            transition
                .ends
                .iter()
                .any(|end| end.area == area && end.portal.as_str() == portal)
        })?;
        let end = transition
            .ends
            .iter()
            .find(|end| end.area == area && end.portal.as_str() == portal)?;
        self.resolve_end(transition, end).ok()
    }

    /// Iterate every transition end authored in `area` with its world-space
    /// mouth anchor resolved from `area`'s `origin`.
    pub fn transition_ends_in(
        &self,
        area: AreaId,
    ) -> impl Iterator<Item = (&TransitionEnd, [f32; 3])> + '_ {
        self.transitions.iter().flat_map(move |transition| {
            transition.ends.iter().filter_map(move |end| {
                if end.area != area {
                    return None;
                }
                let anchor = self.local_to_world(area, end.mouth.anchor_local).ok()?;
                Some((end, anchor))
            })
        })
    }

    /// Select the gameplay response for a resolved directed route, if the
    /// route matches one of the required story bindings exactly.
    pub fn story_effect_for(&self, route: &ResolvedTransition<'_>) -> Option<StoryEffect> {
        REQUIRED_STORY_BINDINGS
            .iter()
            .find(|binding| binding.route.matches(route))
            .map(|binding| binding.effect)
    }

    /// Resolve every transition direction in catalog order.
    pub fn resolved_transitions(&self) -> impl Iterator<Item = ResolvedTransition<'_>> + '_ {
        self.transitions.iter().flat_map(|transition| {
            transition
                .ends
                .iter()
                .filter_map(|end| self.resolve_end(transition, end).ok())
        })
    }

    fn resolve_end<'a>(
        &self,
        transition: &'a AreaTransition,
        end: &'a TransitionEnd,
    ) -> Result<ResolvedTransition<'a>, String> {
        let destination = transition
            .ends
            .iter()
            .find(|other| other.area != end.area)
            .map(|other| other.area)
            .ok_or_else(|| {
                format!(
                    "Transition {} in Area {} portal {:?}: missing destination end",
                    transition.id, end.area, end.portal
                )
            })?;
        if !is_finite_array(end.landing_local) {
            return Err(format!(
                "Transition {} in Area {} portal {:?}: invalid ends.landing_local",
                transition.id, end.area, end.portal
            ));
        }
        if !end.yaw.is_finite() {
            return Err(format!(
                "Transition {} in Area {} portal {:?}: invalid ends.yaw",
                transition.id, end.area, end.portal
            ));
        }
        let landing_world = self
            .local_to_world(destination, end.landing_local)
            .map_err(|err| {
                format!(
                    "Transition {} in Area {} portal {:?}: invalid ends.landing_local ({err})",
                    transition.id, end.area, end.portal
                )
            })?;
        Ok(ResolvedTransition {
            transition_id: transition.id,
            source_area: end.area,
            source_portal: end.portal.as_str(),
            destination,
            landing_world,
            yaw: end.yaw,
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        let ids = self.validate_definitions()?;
        self.validate_point_light_profiles()?;
        self.validate_point_lights()?;
        self.validate_stations()?;
        self.validate_readable_notices()?;
        self.validate_entrance_chains()?;
        self.validate_beds()?;
        self.validate_transitions(&ids)?;
        self.validate_mouth_gates()?;
        self.validate_story_bindings()
    }

    /// Ensure every required gate appears exactly once on its directed
    /// route, and on no other.
    pub fn validate_mouth_gates(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for transition in &self.transitions {
            for end in &transition.ends {
                let Some(gate) = &end.mouth.gate else {
                    continue;
                };
                let kind = gate.kind;
                if !seen.insert(kind) {
                    return Err(format!(
                        "Transition {} source {}/{}: duplicate mouth gate {kind:?}",
                        transition.id, end.area, end.portal
                    ));
                }
                let required = kind.required_route();
                let route = self.resolve_end(transition, end)?;
                if !required.matches(&route) {
                    return Err(format!(
                        "Mouth gate {kind:?}: placed at Transition {} source {}/{} -> {}, expected {required}",
                        transition.id, end.area, end.portal, route.destination
                    ));
                }
            }
        }
        for kind in REQUIRED_MOUTH_GATES {
            if !seen.contains(&kind) {
                return Err(format!(
                    "Required mouth gate {kind:?} is missing from {}",
                    kind.required_route()
                ));
            }
        }
        Ok(())
    }

    fn validate_point_light_profiles(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for profile in &self.point_light_profiles {
            if !ids.insert(profile.id) {
                return Err(format!("Point-light profile {}: duplicate id", profile.id));
            }
            if !is_finite_array(profile.srgb)
                || profile
                    .srgb
                    .iter()
                    .any(|channel| !(0.0..=1.0).contains(channel))
            {
                return Err(format!("Point-light profile {}: invalid srgb", profile.id));
            }
            if !profile.radius_m.is_finite() || profile.radius_m < 0.0 {
                return Err(format!(
                    "Point-light profile {}: invalid radius_m",
                    profile.id
                ));
            }
        }
        Ok(())
    }

    fn validate_point_lights(&self) -> Result<(), String> {
        let profile_ids: BTreeSet<_> = self
            .point_light_profiles
            .iter()
            .map(|profile| profile.id)
            .collect();
        for definition in &self.areas {
            let area = definition.id;
            for (index, point_light) in definition.point_lights.iter().enumerate() {
                let context = format!("Area {area}: point_lights[{index}]");
                if definition.point_lights[..index].contains(point_light) {
                    return Err(format!("{context}.record: duplicate record"));
                }
                if !profile_ids.contains(&point_light.profile) {
                    return Err(format!(
                        "{context}.profile: unknown point-light profile {}",
                        point_light.profile
                    ));
                }
                if !is_finite_array(point_light.position_local) {
                    return Err(format!("{context}.position_local: must be finite"));
                }
                if !point_light.lumens.is_finite() || point_light.lumens <= 0.0 {
                    return Err(format!("{context}.lumens: must be finite and positive"));
                }
                if !point_light.range_m.is_finite() || point_light.range_m <= 0.0 {
                    return Err(format!("{context}.range_m: must be finite and positive"));
                }
                if point_light
                    .name
                    .as_ref()
                    .is_some_and(|name| name.trim().is_empty())
                {
                    return Err(format!("{context}.name: must not be blank"));
                }
                if definition
                    .local_to_world(point_light.position_local)
                    .is_none()
                {
                    return Err(format!(
                        "{context}.position_local: world position overflowed"
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_stations(&self) -> Result<(), String> {
        for definition in &self.areas {
            let area = definition.id;
            for (index, station) in definition.stations.iter().enumerate() {
                let context = format!("Area {area}: stations[{index}]");
                if !is_finite_array(station.ground_local) {
                    return Err(format!("{context}.ground_local: must be finite"));
                }
                if definition.local_to_world(station.ground_local).is_none() {
                    return Err(format!("{context}.ground_local: world position overflowed"));
                }
                if definition.stations[..index]
                    .iter()
                    .any(|earlier| earlier.ground_local == station.ground_local)
                {
                    return Err(format!("{context}.ground_local: duplicate site"));
                }
            }
        }
        Ok(())
    }

    fn validate_readable_notices(&self) -> Result<(), String> {
        for definition in &self.areas {
            let mut ids = BTreeSet::new();
            for site in &definition.readable_notices {
                let context = format!("Area {}: readable_notices {}", definition.id, site.id);
                if !ids.insert(site.id) {
                    return Err(format!("{context}: id: duplicate site"));
                }
                for (field, text) in [("name", &site.name), ("prompt", &site.prompt)] {
                    if text.trim().is_empty() {
                        return Err(format!("{context}: {field}: must not be blank"));
                    }
                }
                if !is_finite_array(site.anchor_local) {
                    return Err(format!("{context}: anchor_local: must be finite"));
                }
                if definition.local_to_world(site.anchor_local).is_none() {
                    return Err(format!(
                        "{context}: anchor_local: world position overflowed"
                    ));
                }
            }
        }
        Ok(())
    }

    /// Ensure every readable site names a notice the assembled dialogue defines.
    pub fn validate_notice_references(&self, dialogue: &DialogueCatalog) -> Result<(), String> {
        for definition in &self.areas {
            for site in &definition.readable_notices {
                if !dialogue.contains_notice(site.notice) {
                    return Err(format!(
                        "Area {}: readable_notices {}: notice: unknown notice {}",
                        definition.id, site.id, site.notice
                    ));
                }
            }
        }
        Ok(())
    }

    /// Ensure every required story response still names its transition,
    /// source mouth and destination in the authored Area catalog.
    pub fn validate_story_bindings(&self) -> Result<(), String> {
        for binding in REQUIRED_STORY_BINDINGS {
            let transition = self
                .transitions
                .iter()
                .find(|transition| transition.id == binding.route.transition_id)
                .ok_or_else(|| {
                    format!(
                        "Transition {}: required source end {}/{} -> {} is missing",
                        binding.route.transition_id,
                        binding.route.source_area,
                        binding.route.source_portal,
                        binding.route.destination
                    )
                })?;
            let end = transition
                .ends
                .iter()
                .find(|end| {
                    end.area == binding.route.source_area
                        && end.portal == binding.route.source_portal
                })
                .ok_or_else(|| {
                    format!(
                        "Transition {}: required source end {}/{} -> {} is missing",
                        binding.route.transition_id,
                        binding.route.source_area,
                        binding.route.source_portal,
                        binding.route.destination
                    )
                })?;
            let route = self.resolve_end(transition, end)?;
            if route.destination != binding.route.destination {
                return Err(format!(
                    "Transition {} source {}/{}: destination {} does not match required destination {}",
                    binding.route.transition_id,
                    binding.route.source_area,
                    binding.route.source_portal,
                    route.destination,
                    binding.route.destination
                ));
            }
        }
        Ok(())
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
            if let Some(backdrop) = &definition.backdrop {
                if definition.kind != AreaKind::Outdoor {
                    return Err(format!(
                        "Area {area}: backdrop is only allowed on outdoor Areas"
                    ));
                }
                if !is_model_path(&backdrop.model) {
                    return Err(format!(
                        "Area {area}: invalid backdrop.model {:?}",
                        backdrop.model
                    ));
                }
                if !is_finite_array(backdrop.center_local) {
                    return Err(format!("Area {area}: invalid backdrop.center_local"));
                }
                if definition.local_to_world(backdrop.center_local).is_none() {
                    return Err(format!(
                        "Area {area}: backdrop.center_local world position overflowed"
                    ));
                }
            }
            if !is_finite_array(definition.origin) {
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
        for binding in REQUIRED_STORY_BINDINGS {
            for area in [binding.route.source_area, binding.route.destination] {
                if !ids.contains(&area) {
                    return Err(format!(
                        "Area {area}: missing definition required by Transition {} source {}/{}",
                        binding.route.transition_id,
                        binding.route.source_area,
                        binding.route.source_portal
                    ));
                }
            }
        }
        Ok(ids)
    }

    fn validate_beds(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for definition in &self.areas {
            let area = definition.id;
            for bed in &definition.beds {
                let id = bed.id;
                if !ids.insert(id) {
                    return Err(format!("Area {area}: duplicate bed {id}"));
                }
                if bed.name.trim().is_empty() {
                    return Err(format!("Area {area}: bed {id}: missing name"));
                }
                for (field, value) in [
                    ("anchor_local", bed.anchor_local),
                    ("arrival_offset", bed.arrival_offset),
                ] {
                    if !is_finite_array(value) {
                        return Err(format!("Area {area}: bed {id}: invalid {field}"));
                    }
                }
                if definition.resolve_bed(bed).is_none() {
                    return Err(format!("Area {area}: bed {id}: world position overflowed"));
                }
            }
        }
        for (id, owner, hook) in BED_HOOKS {
            if self.bed(id).is_none_or(|bed| bed.area != owner) {
                return Err(format!("Area {owner}: missing bed {id} required by {hook}"));
            }
        }
        Ok(())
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
                if let Err(err) = ContentId::parse(end.portal.as_str()) {
                    return Err(format!(
                        "Transition {} in Area {}: invalid ends.portal ({err})",
                        transition.id, end.area
                    ));
                }
                if !portal_ends.insert((end.area, end.portal)) {
                    return Err(format!(
                        "Transition {}: duplicate portal {:?} in Area {}",
                        transition.id, end.portal, end.area
                    ));
                }
                if end.mouth.name.trim().is_empty() {
                    return Err(format!(
                        "Transition {} in Area {} portal {:?}: missing mouth.name",
                        transition.id, end.area, end.portal
                    ));
                }
                if !is_finite_array(end.mouth.anchor_local) {
                    return Err(format!(
                        "Transition {} in Area {} portal {:?}: invalid mouth.anchor_local",
                        transition.id, end.area, end.portal
                    ));
                }
                self.local_to_world(end.area, end.mouth.anchor_local)
                    .map_err(|err| {
                        format!(
                            "Transition {} in Area {} portal {:?}: invalid mouth.anchor_local ({err})",
                            transition.id, end.area, end.portal
                        )
                    })?;
                if end.mouth.label.trim().is_empty() {
                    return Err(format!(
                        "Transition {} in Area {} portal {:?}: missing mouth.label",
                        transition.id, end.area, end.portal
                    ));
                }
                if end
                    .mouth
                    .gate
                    .as_ref()
                    .is_some_and(|gate| gate.blocked_label.trim().is_empty())
                {
                    return Err(format!(
                        "Transition {} in Area {} portal {:?}: missing mouth.gate.blocked_label",
                        transition.id, end.area, end.portal
                    ));
                }
                self.resolve_end(transition, end)?;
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

#[cfg(test)]
#[path = "areas_tests.rs"]
mod tests;
