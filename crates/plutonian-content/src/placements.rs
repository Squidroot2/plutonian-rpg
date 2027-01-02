//! The world placement catalog: pickups, encounters, guard posts, NPCs,
//! patrol routes, Sawjaw chambers and starter chest stock, with every check
//! that needs no live world.
//!
//! Spawning, renewal, route progress and live chest storage stay in gameplay.

use crate::{
    AlarmLifetime, AreaId, Areas, Catalog, ChestId, ContentId, DefenseGroup, EncounterClass,
    EncounterId, Enemies, EnemyArchetype, Faction, GuardPost, ItemKind, Items, LootReward, NpcId,
    NpcRole, Npcs, Pickup, alarm_lifetime, catalog_relative_path, plan_stock_stacks,
};
use glam::Vec3;
use serde::Deserialize;
use std::collections::BTreeSet;
use strum::VariantArray;

/// How high above their feet a standing villager's speech anchors.
pub const SPEAKER_HEIGHT_M: f32 = 0.95;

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
pub struct Placements {
    starter_stock: Vec<Stock>,
    pickups: Vec<PickupPlacement>,
    encounters: Vec<PlacedEncounter>,
    #[serde(default)]
    guard_posts: Vec<GuardPostPlacement>,
    #[serde(default)]
    npc_placements: Vec<NpcPlacement>,
    #[serde(default)]
    npc_routes: Vec<NpcRouteDefinition>,
    #[serde(default)]
    sawjaw_chambers: Vec<SawjawChamber>,
}

crate::catalog_id!(
    /// A reusable patrol route's stable identity. Membership comes from
    /// the placement catalog's `npc_routes`; a world rule assigns the
    /// route to an NPC, never the definition itself.
    NpcRouteId
);

/// One stop of a reusable patrol route, as authored in the placement
/// catalog. Movement between stops stays in Rust navigation.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum NpcRouteStopDefinition {
    /// The assigned NPC's own placement, resolved when the route is
    /// built for them, so moving their placement moves the return stop.
    Home {
        /// Seconds to wait at home before walking on.
        pause_seconds: f32,
    },
    /// An authored standing point in the route's Area.
    Point {
        /// Horizontal ground point, in metres relative to the route
        /// Area's origin.
        position_local: [f32; 2],
        /// Horizontal direction faced while paused here.
        facing_xz: [f32; 2],
        /// Seconds to wait here before walking to the next stop.
        pause_seconds: f32,
    },
}

/// A reusable patrol definition: ordered stops in one Area, assigned to
/// an NPC by a world rule. The definition names no person, so the same
/// route can carry any placed civilian whose home the route builds from.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NpcRouteDefinition {
    pub id: NpcRouteId,
    pub area: AreaId,
    /// Index of the first stop targeted when the route starts.
    #[serde(default)]
    pub start_stop: usize,
    pub stops: Vec<NpcRouteStopDefinition>,
}

impl NpcRouteDefinition {
    /// A `Point` stop's authored `position_local` translated into world XZ
    /// by this route's Area.
    pub fn point_world_xz(
        &self,
        areas: &Areas,
        position_local: [f32; 2],
    ) -> Result<[f32; 2], String> {
        areas.local_xz_to_world(self.area, position_local)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stock {
    chest: ChestId,
    stacks: Vec<Pickup>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickupPlacement {
    pub id: ContentId,
    pub area: AreaId,
    /// Metres relative to the Area's origin.
    /// The height is a provisional ground probe start.
    pub position_local: [f32; 3],
    pub stack: Pickup,
    /// Whether a gathered pickup regrows on its own cooldown a fixed
    /// number of days after it was gathered, independent of enemy kills.
    /// Plants and material outcrops renew; one-time loot does not.
    #[serde(default)]
    pub renews: bool,
}

impl PickupPlacement {
    /// The authored position translated into world space.
    pub fn position_world(&self, areas: &Areas) -> Result<[f32; 3], String> {
        areas.local_to_world(self.area, self.position_local)
    }
}

/// Closed horizontal bounds in world XZ coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Footprint {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Footprint {
    /// Whether the XZ `point` lies inside or on the edge.
    pub fn contains(self, point: [f32; 2]) -> bool {
        point[0] >= self.min[0]
            && point[0] <= self.max[0]
            && point[1] >= self.min[1]
            && point[1] <= self.max[1]
    }

    fn is_ordered(self) -> bool {
        self.min[0] < self.max[0] && self.min[1] < self.max[1]
    }

    fn contains_footprint(self, inner: Self) -> bool {
        inner.min[0] >= self.min[0]
            && inner.max[0] <= self.max[0]
            && inner.min[1] >= self.min[1]
            && inner.max[1] <= self.max[1]
    }
}

/// Named Sawjaw encounter chamber authored in `data/world/catalog.placement.ron`.
/// Footprints and heights are metres relative to the owning Area's origin.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SawjawChamber {
    pub id: ContentId,
    /// The Area that owns this chamber; only its Sawjaws may roost here.
    pub area: AreaId,
    pub chamber_local: Footprint,
    pub flight_xz_local: Footprint,
    pub min_y_local: f32,
    pub max_y_local: f32,
    pub floor_y_local: f32,
}

impl SawjawChamber {
    /// The world bounds this authored chamber gives its bats.
    pub fn resolve(&self, areas: &Areas) -> Result<ResolvedSawjawChamber, String> {
        let footprint = |field: &str, local: Footprint| -> Result<Footprint, String> {
            Ok(Footprint {
                min: areas
                    .local_xz_to_world(self.area, local.min)
                    .map_err(|error| {
                        format!(
                            "Sawjaw chamber {} field {field}.min found {:?}: {error}",
                            self.id, local.min
                        )
                    })?,
                max: areas
                    .local_xz_to_world(self.area, local.max)
                    .map_err(|error| {
                        format!(
                            "Sawjaw chamber {} field {field}.max found {:?}: {error}",
                            self.id, local.max
                        )
                    })?,
            })
        };
        let height = |field: &str, local: f32| {
            areas.local_y_to_world(self.area, local).map_err(|error| {
                format!(
                    "Sawjaw chamber {} field {field} found {local:?}: {error}",
                    self.id
                )
            })
        };
        Ok(ResolvedSawjawChamber {
            chamber: footprint("chamber_local", self.chamber_local)?,
            flight_xz: footprint("flight_xz_local", self.flight_xz_local)?,
            min_y: height("min_y_local", self.min_y_local)?,
            max_y: height("max_y_local", self.max_y_local)?,
            floor_y: height("floor_y_local", self.floor_y_local)?,
        })
    }
}

/// A [`SawjawChamber`]'s bounds in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedSawjawChamber {
    /// Footprint in which the player can wake and hold pursuit.
    pub chamber: Footprint,
    /// Open space under the roosts where a bat can fly at full height.
    pub flight_xz: Footprint,
    pub min_y: f32,
    pub max_y: f32,
    pub floor_y: f32,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedEncounter {
    pub id: ContentId,
    pub enemy: ContentId,
    pub area: AreaId,
    /// Metres relative to the Area's origin.
    pub position_local: [f32; 3],
    #[serde(default)]
    pub yaw_degrees: f32,
    /// Whether this individual persists across area renewal and darkness.
    /// Population creatures are disposable and return when their area renews.
    #[serde(default)]
    pub consequential: bool,
    /// Named Sawjaw chamber from `sawjaw_chambers`; required for Sawjaw
    /// placements and disallowed for other archetypes.
    #[serde(default)]
    pub chamber: Option<ContentId>,
    /// The defending camp a hit on this encounter provokes, resolved to
    /// its registered group at spawn. Required for Clan encounters,
    /// whose engagement is camp-scoped; omitted for wildlife, who
    /// engage on sight.
    #[serde(default)]
    pub defense_group: Option<ContentId>,
    /// Dialogue speaker profile attached to a story-camp Clan encounter
    /// so approaching opens a confrontation instead of immediate combat.
    #[serde(default)]
    pub speaker: Option<NpcId>,
}

impl PlacedEncounter {
    /// The authored position translated into world space.
    pub fn position_world(&self, areas: &Areas) -> Result<[f32; 3], String> {
        areas.local_to_world(self.area, self.position_local)
    }

    pub const fn class(&self) -> EncounterClass {
        EncounterClass::from_consequential(self.consequential)
    }

    pub fn defense_group(&self) -> Option<DefenseGroup> {
        let id = self.defense_group?;
        DefenseGroup::by_id(id)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardPostPlacement {
    pub id: ContentId,
    pub npc: NpcId,
    /// Metres relative to the Nivalis Basin's origin.
    pub position_local: [f32; 3],
    pub facing_xz: [f32; 2],
    pub interaction_height_m: f32,
    #[serde(default)]
    pub consequential: bool,
}

impl GuardPostPlacement {
    /// The Area every guard post stands in.
    pub const AREA: AreaId = AreaId::NivalisBasin;

    /// The authored position translated into world space.
    pub fn position_world(&self, areas: &Areas) -> Result<[f32; 3], String> {
        areas.local_to_world(Self::AREA, self.position_local)
    }

    pub fn post(&self) -> GuardPost {
        GuardPost::from_key(self.id).expect("guard post ID must be validated at boot")
    }

    pub fn npc(&self) -> NpcId {
        self.npc
    }

    pub const fn class(&self) -> EncounterClass {
        EncounterClass::from_consequential(self.consequential)
    }
}

fn default_speaker_height() -> f32 {
    SPEAKER_HEIGHT_M
}

/// Authored world placement for a civilian (and optionally merchant) NPC.
///
/// The NPC's role, area, loadout, appearance, hit behaviors, and optional shop
/// come from the NPC and shop catalogs; this record supplies only placement.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NpcPlacement {
    pub id: ContentId,
    pub npc: NpcId,
    pub area: AreaId,
    /// Metres relative to the Area's origin.
    pub position_local: [f32; 3],
    pub facing_xz: [f32; 2],
    #[serde(default = "default_speaker_height")]
    pub interaction_height_m: f32,
}

impl NpcPlacement {
    /// The authored position translated into world space.
    pub fn position_world(&self, areas: &Areas) -> Result<[f32; 3], String> {
        areas.local_to_world(self.area, self.position_local)
    }
}

impl Catalog for Placements {
    const PATH: &'static str = "data://world/catalog.placement.ron";
    const EXTENSION: &'static str = "placement.ron";
}

fn validate_encounter_speaker(
    entry: &PlacedEncounter,
    speaker: NpcId,
    archetype: EnemyArchetype,
    npcs: &Npcs,
    speakers: &mut BTreeSet<NpcId>,
) -> Result<(), String> {
    let id = entry.id;
    if !archetype.is_clan() {
        return Err(format!(
            "Encounter {id} field speaker {speaker}: only Clan encounters \
             can open a confrontation dialogue"
        ));
    }
    if !entry.consequential {
        return Err(format!(
            "Encounter {id} field speaker {speaker}: only consequential story camps \
             can attach a confrontation speaker"
        ));
    }
    if entry
        .defense_group()
        .is_some_and(|group| group.engage_on_sight || group.lifetime != AlarmLifetime::Permanent)
    {
        return Err(format!(
            "Encounter {id} field speaker {speaker}: only non-aggro story camps \
             can attach a confrontation speaker"
        ));
    }
    if npcs.contains(speaker) {
        return Err(format!(
            "Encounter {id} field speaker {speaker} collides with an NPC catalog entry"
        ));
    }
    if !speakers.insert(speaker) {
        return Err(format!("Encounter {id} repeats speaker profile {speaker}"));
    }
    Ok(())
}

impl Placements {
    pub fn encounters(&self) -> impl Iterator<Item = &PlacedEncounter> {
        self.encounters.iter()
    }

    pub fn sawjaw_chambers(&self) -> &[SawjawChamber] {
        &self.sawjaw_chambers
    }

    pub fn sawjaw_chamber(&self, id: ContentId) -> Option<&SawjawChamber> {
        self.sawjaw_chambers.iter().find(|entry| entry.id == id)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn encounters_mut(&mut self) -> &mut Vec<PlacedEncounter> {
        &mut self.encounters
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn sawjaw_chambers_mut(&mut self) -> &mut Vec<SawjawChamber> {
        &mut self.sawjaw_chambers
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn encounter(&self, id: EncounterId) -> Option<&PlacedEncounter> {
        self.encounters()
            .find(|entry| EncounterId::Added(entry.id) == id)
    }

    pub fn encounter_speakers(&self) -> impl Iterator<Item = NpcId> + '_ {
        self.encounters.iter().filter_map(|entry| entry.speaker)
    }

    pub fn guard_posts(&self) -> impl Iterator<Item = &GuardPostPlacement> {
        self.guard_posts.iter()
    }

    pub fn npc_placements(&self) -> impl Iterator<Item = &NpcPlacement> {
        self.npc_placements.iter()
    }

    pub fn npc_placement(&self, npc: NpcId) -> Option<&NpcPlacement> {
        self.npc_placements().find(|entry| entry.npc == npc)
    }

    /// The world point where the placed NPC stands, resolved against
    /// `areas`.
    ///
    /// # Panics
    ///
    /// If `areas` cannot translate the placement, which
    /// [`Self::validate_area_references`] rejects.
    pub fn npc_post(&self, npc: NpcId, areas: &Areas) -> Option<Vec3> {
        self.npc_placement(npc).map(|entry| {
            entry
                .position_world(areas)
                .expect("NPC placements are validated against the Areas")
                .into()
        })
    }

    /// The reusable patrol definition named `id`, if the catalog has one.
    pub fn npc_route(&self, id: NpcRouteId) -> Option<&NpcRouteDefinition> {
        self.npc_routes.iter().find(|entry| entry.id == id)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn npc_placements_mut(&mut self) -> &mut Vec<NpcPlacement> {
        &mut self.npc_placements
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn npc_routes_mut(&mut self) -> &mut Vec<NpcRouteDefinition> {
        &mut self.npc_routes
    }

    /// Test access for fixtures that move or break a post.
    #[cfg(any(test, feature = "test-support"))]
    pub fn guard_posts_mut(&mut self) -> &mut Vec<GuardPostPlacement> {
        &mut self.guard_posts
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn pickups_mut(&mut self) -> &mut Vec<PickupPlacement> {
        &mut self.pickups
    }

    /// Replace the starter stock for a test fixture, keeping the private
    /// `Stock` storage behind `(chest, stacks)` pairs.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_starter_stock(&mut self, stock: Vec<(ChestId, Vec<Pickup>)>) {
        self.starter_stock = stock
            .into_iter()
            .map(|(chest, stacks)| Stock { chest, stacks })
            .collect();
    }

    pub fn guard_post(&self, post: GuardPost) -> &GuardPostPlacement {
        self.guard_posts()
            .find(|entry| entry.id == post.key())
            .expect("both shipped guard posts must be validated at boot")
    }

    pub fn encounter_classes(&self) -> impl Iterator<Item = (EncounterId, EncounterClass)> + '_ {
        self.encounters()
            .map(|entry| (EncounterId::Added(entry.id), entry.class()))
            .chain(
                self.guard_posts()
                    .map(|entry| (EncounterId::Guard(entry.post()), entry.class())),
            )
    }

    pub fn pickups(&self) -> impl Iterator<Item = &PickupPlacement> {
        self.pickups.iter()
    }

    pub fn pickup(&self, id: ContentId) -> Option<&PickupPlacement> {
        self.pickups.iter().find(|entry| entry.id == id)
    }

    /// The pickups in `area` that regrow after gathering, such as plants
    /// and outcrops.
    pub fn renewing_pickups(&self, area: AreaId) -> impl Iterator<Item = &PickupPlacement> {
        self.pickups
            .iter()
            .filter(move |entry| entry.renews && entry.area == area)
    }

    /// Every placement must name a defined Area.
    pub fn validate_area_references(&self, areas: &Areas) -> Result<(), String> {
        for entry in &self.pickups {
            areas.require(entry.area, &format!("Pickup {} field area", entry.id))?;
            entry.position_world(areas).map_err(|error| {
                format!(
                    "Pickup {} field position_local found {:?}: {error}",
                    entry.id, entry.position_local
                )
            })?;
        }
        for entry in &self.encounters {
            areas.require(entry.area, &format!("Encounter {} field area", entry.id))?;
            entry.position_world(areas).map_err(|error| {
                format!(
                    "Encounter {} field position_local found {:?}: {error}",
                    entry.id, entry.position_local
                )
            })?;
        }
        for entry in &self.guard_posts {
            entry.position_world(areas).map_err(|error| {
                format!(
                    "Guard post {} field position_local found {:?}: {error}",
                    entry.id, entry.position_local
                )
            })?;
        }
        for entry in &self.npc_placements {
            areas.require(
                entry.area,
                &format!("NPC placement {} field area", entry.id),
            )?;
            entry.position_world(areas).map_err(|error| {
                format!(
                    "NPC placement {} field position_local found {:?}: {error}",
                    entry.id, entry.position_local
                )
            })?;
        }
        for entry in &self.npc_routes {
            areas.require(entry.area, &format!("Patrol route {} field area", entry.id))?;
            for (index, stop) in entry.stops.iter().enumerate() {
                if let NpcRouteStopDefinition::Point { position_local, .. } = *stop {
                    entry
                        .point_world_xz(areas, position_local)
                        .map_err(|error| {
                            format!(
                                "Patrol route {} field stops[{index}].position_local found {position_local:?}: {error}",
                                entry.id
                            )
                        })?;
                }
            }
        }
        for entry in &self.sawjaw_chambers {
            areas.require(
                entry.area,
                &format!("Sawjaw chamber {} field area", entry.id),
            )?;
            let resolved = entry.resolve(areas)?;
            // Translation rounds, so ordered local limits can still collapse.
            let collapsed = [
                (
                    "chamber_local.min and chamber_local.max",
                    !resolved.chamber.is_ordered(),
                    format!("{:?} and {:?}", resolved.chamber.min, resolved.chamber.max),
                ),
                (
                    "flight_xz_local.min and flight_xz_local.max",
                    !resolved.flight_xz.is_ordered(),
                    format!(
                        "{:?} and {:?}",
                        resolved.flight_xz.min, resolved.flight_xz.max
                    ),
                ),
                (
                    "floor_y_local and min_y_local",
                    resolved.floor_y >= resolved.min_y,
                    format!("{:?} and {:?}", resolved.floor_y, resolved.min_y),
                ),
                (
                    "min_y_local and max_y_local",
                    resolved.min_y >= resolved.max_y,
                    format!("{:?} and {:?}", resolved.min_y, resolved.max_y),
                ),
            ];
            for (fields, is_collapsed, found) in collapsed {
                if is_collapsed {
                    return Err(format!(
                        "Sawjaw chamber {} fields {fields} have collapsed or reversed world bounds, found {found}",
                        entry.id
                    ));
                }
            }
        }
        Ok(())
    }

    pub fn validate(&self, items: &Items, enemies: &Enemies, npcs: &Npcs) -> Result<(), String> {
        let mut encounter_ids = BTreeSet::new();
        self.plan_stock(items)
            .and_then(|_| self.validate_sawjaw_chambers())
            .and_then(|()| self.validate_npc_routes())
            .and_then(|()| self.validate_guard_posts(items, npcs, &mut encounter_ids))
            .and_then(|()| self.validate_npc_placements(npcs))
            .and_then(|()| self.validate_placements(items, enemies, npcs, &mut encounter_ids))
    }

    /// A patrol definition must be buildable for any assignee: at least
    /// one usable stop, at most one home stop, finite coordinates,
    /// nonzero finite facings, finite nonnegative pauses, and a start
    /// stop inside the list. Whether a route's stops are actually
    /// reachable in the world is a navigation question validation
    /// cannot answer; see `content_authoring.md`.
    fn validate_npc_routes(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for entry in &self.npc_routes {
            let id = entry.id;
            if !ids.insert(id) {
                return Err(format!("Duplicate patrol route ID {id} in field id"));
            }
            if entry.stops.is_empty() {
                return Err(format!(
                    "Patrol route {id} field stops must name at least one stop"
                ));
            }
            if entry.start_stop >= entry.stops.len() {
                return Err(format!(
                    "Patrol route {id} field start_stop {} is outside its {} stops",
                    entry.start_stop,
                    entry.stops.len()
                ));
            }
            let mut homes = 0_usize;
            for (index, stop) in entry.stops.iter().enumerate() {
                let pause = match *stop {
                    NpcRouteStopDefinition::Home { pause_seconds } => {
                        homes += 1;
                        pause_seconds
                    }
                    NpcRouteStopDefinition::Point {
                        position_local,
                        facing_xz,
                        pause_seconds,
                    } => {
                        if !all_finite(&position_local) {
                            return Err(format!(
                                "Patrol route {id} field stops[{index}].position_local must be finite, found {position_local:?}"
                            ));
                        }
                        if !is_facing(facing_xz) {
                            return Err(format!(
                                "Patrol route {id} field stops[{index}].facing_xz must be nonzero and finite, found {facing_xz:?}"
                            ));
                        }
                        pause_seconds
                    }
                };
                if !pause.is_finite() || pause < 0.0 {
                    return Err(format!(
                        "Patrol route {id} field stops[{index}].pause_seconds must be finite and nonnegative, found {pause}"
                    ));
                }
            }
            if homes > 1 {
                return Err(format!(
                    "Patrol route {id} field stops names {homes} home stops; a patrol returns to one home"
                ));
            }
        }
        Ok(())
    }

    fn validate_sawjaw_chambers(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for entry in &self.sawjaw_chambers {
            if !ids.insert(entry.id) {
                return Err(format!(
                    "Duplicate Sawjaw chamber ID {} in field id",
                    entry.id
                ));
            }
            for (field, footprint) in [
                ("chamber_local", entry.chamber_local),
                ("flight_xz_local", entry.flight_xz_local),
            ] {
                if !all_finite(&footprint.min) {
                    return Err(format!(
                        "Sawjaw chamber {} field {field}.min must be finite, found {:?}",
                        entry.id, footprint.min
                    ));
                }
                if !all_finite(&footprint.max) {
                    return Err(format!(
                        "Sawjaw chamber {} field {field}.max must be finite, found {:?}",
                        entry.id, footprint.max
                    ));
                }
            }
            for (field, height) in [
                ("floor_y_local", entry.floor_y_local),
                ("min_y_local", entry.min_y_local),
                ("max_y_local", entry.max_y_local),
            ] {
                if !height.is_finite() {
                    return Err(format!(
                        "Sawjaw chamber {} field {field} must be finite, found {height:?}",
                        entry.id
                    ));
                }
            }
            if !entry.chamber_local.is_ordered() {
                return Err(format!(
                    "Sawjaw chamber {} must have chamber_local.min < chamber_local.max",
                    entry.id
                ));
            }
            if !entry.flight_xz_local.is_ordered() {
                return Err(format!(
                    "Sawjaw chamber {} must have flight_xz_local.min < flight_xz_local.max",
                    entry.id
                ));
            }
            if !entry
                .chamber_local
                .contains_footprint(entry.flight_xz_local)
            {
                return Err(format!(
                    "Sawjaw chamber {} flight_xz_local must lie within chamber_local",
                    entry.id
                ));
            }
            if entry.floor_y_local >= entry.min_y_local {
                return Err(format!(
                    "Sawjaw chamber {} fields floor_y_local and min_y_local must be ordered, found {:?} and {:?}",
                    entry.id, entry.floor_y_local, entry.min_y_local
                ));
            }
            if entry.min_y_local >= entry.max_y_local {
                return Err(format!(
                    "Sawjaw chamber {} fields min_y_local and max_y_local must be ordered, found {:?} and {:?}",
                    entry.id, entry.min_y_local, entry.max_y_local
                ));
            }
        }
        Ok(())
    }

    /// The checked stacks each starter chest opens with.
    pub fn plan_stock(&self, items: &Items) -> Result<Vec<(ChestId, Vec<Pickup>)>, String> {
        let mut chests = BTreeSet::new();
        let mut planned = Vec::with_capacity(self.starter_stock.len());
        for entry in &self.starter_stock {
            if !chests.insert(entry.chest) {
                return Err(format!(
                    "Duplicate starter stock for {:?} in field starter_stock.chest",
                    entry.chest
                ));
            }
            let stacks = plan_stock_stacks(&entry.stacks, items, "stacks")
                .map_err(|error| format!("Starter stock {:?} chest {error}", entry.chest))?;
            planned.push((entry.chest, stacks));
        }
        if chests.len() != ChestId::VARIANTS.len() {
            return Err(
                "Starter stock must list Lamp, Supply, and Gear, with empty lists allowed".into(),
            );
        }
        Ok(planned)
    }

    fn validate_guard_posts(
        &self,
        items: &Items,
        npcs: &Npcs,
        ids: &mut BTreeSet<ContentId>,
    ) -> Result<(), String> {
        let mut guards = BTreeSet::new();
        for entry in self.guard_posts() {
            let id = entry.id;
            if !ids.insert(id) {
                return Err(format!("Duplicate encounter ID {id} in field id"));
            }
            if GuardPost::from_key(id).is_none() {
                return Err(format!("Unknown guard post {id} in field id"));
            }
            if entry.class().is_disposable() {
                return Err(format!(
                    "Guard post {id} must set consequential: true; dedicated NPC posts do not renew"
                ));
            }
            let npc = entry.npc;
            if !npcs.contains(npc) {
                return Err(format!("Guard post {id} field npc names unknown NPC {npc}"));
            }
            if npcs.role(npc) != NpcRole::Guard {
                return Err(format!(
                    "Guard post {id} field npc must name a guard, found {npc}"
                ));
            }
            if !guards.insert(npc) {
                return Err(format!("Guard post {id} repeats guard assignment {npc}"));
            }
            if !all_finite(&entry.position_local) {
                return Err(format!(
                    "Guard post {id} field position_local must be finite, found {:?}",
                    entry.position_local
                ));
            }
            if !is_facing(entry.facing_xz) {
                return Err(format!(
                    "Guard post {id} field facing_xz must be nonzero and finite, found {:?}",
                    entry.facing_xz
                ));
            }
            if !entry.interaction_height_m.is_finite() {
                return Err(format!(
                    "Guard post {id} field interaction_height_m must be finite, found {:?}",
                    entry.interaction_height_m
                ));
            }
            npcs.validate_loadout(npc, items).map_err(|error| {
                format!(
                    "Guard post {id} ({npc}) loadout in {}: {error}",
                    catalog_relative_path::<Npcs>()
                )
            })?;
        }
        for post in GuardPost::VARIANTS {
            if !ids.contains(&post.key()) {
                return Err(format!(
                    "Missing guard post {} in field guard_posts",
                    post.key()
                ));
            }
        }
        // A guard is spawned only by its post, so an unposted one never appears.
        if let Some(npc) = npcs
            .ids()
            .find(|&npc| npcs.role(npc) == NpcRole::Guard && !guards.contains(&npc))
        {
            return Err(format!(
                "NPC {npc} field role is guard but no guard post names it"
            ));
        }
        Ok(())
    }

    fn validate_npc_placements(&self, npcs: &Npcs) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        let mut placed_npcs = BTreeSet::new();
        for entry in &self.npc_placements {
            let id = entry.id;
            if !ids.insert(id) {
                return Err(format!("Duplicate NPC placement ID {id} in field id"));
            }
            let npc = entry.npc;
            if !npcs.contains(npc) {
                return Err(format!(
                    "NPC placement {id} field npc names unknown NPC {npc}"
                ));
            }
            if npcs.role(npc) != NpcRole::Civilian {
                return Err(format!(
                    "NPC placement {id} field npc must name a civilian, found {npc}"
                ));
            }
            if npcs.area(npc) != entry.area {
                return Err(format!(
                    "NPC placement {id} field area {:?} does not match NPC {npc} area {:?}",
                    entry.area,
                    npcs.area(npc)
                ));
            }
            if NpcId::CARAVAN.contains(&npc) || matches!(npc, NpcId::Nemi | NpcId::Auditor) {
                return Err(format!(
                    "NPC placement {id} field npc {npc} is already spawned by a dedicated mechanic"
                ));
            }
            if !placed_npcs.insert(npc) {
                return Err(format!("NPC placement {id} repeats NPC {npc}"));
            }
            if !all_finite(&entry.position_local) {
                return Err(format!(
                    "NPC placement {id} field position_local must be finite, found {:?}",
                    entry.position_local
                ));
            }
            if !is_facing(entry.facing_xz) {
                return Err(format!(
                    "NPC placement {id} field facing_xz must be nonzero and finite, found {:?}",
                    entry.facing_xz
                ));
            }
            if !entry.interaction_height_m.is_finite() {
                return Err(format!(
                    "NPC placement {id} field interaction_height_m must be finite, found {:?}",
                    entry.interaction_height_m
                ));
            }
        }
        // The inn hunt and the waystone road need these people to exist.
        for npc in [NpcId::Innkeeper, NpcId::Ilo] {
            if !placed_npcs.contains(&npc) {
                return Err(format!("Missing NPC placement for {npc}"));
            }
        }
        Ok(())
    }

    fn validate_placements(
        &self,
        items: &Items,
        enemies: &Enemies,
        npcs: &Npcs,
        ids: &mut BTreeSet<ContentId>,
    ) -> Result<(), String> {
        let mut speakers = BTreeSet::new();
        for entry in &self.encounters {
            let id = entry.id;
            if !ids.insert(id) {
                return Err(format!("Duplicate encounter ID {id} in field id"));
            }
            let enemy = enemies
                .get(entry.enemy)
                .map_err(|error| format!("Encounter {id} field enemy: {error}"))?;
            if enemy.archetype() == EnemyArchetype::Hushcap
                && !enemy
                    .loot_table()
                    .iter()
                    .any(|entry| entry.reward == LootReward::Item(ItemKind::Mycelium))
            {
                return Err(format!(
                    "Hushcap encounter {id} field enemy must drop Mycelium"
                ));
            }
            if enemy.archetype() == EnemyArchetype::Guard {
                return Err(format!(
                    "Encounter {id} must use an archetype that can spawn outside a guard post"
                ));
            }
            match (enemy.archetype().is_clan(), entry.defense_group) {
                (true, None) => {
                    return Err(format!(
                        "Clan encounter {id} field defense_group is required: a camp must \
                         name the group a hit on its members provokes"
                    ));
                }
                (false, Some(group_id)) => {
                    return Err(format!(
                        "Encounter {id} field defense_group {group_id}: only Clan encounters \
                         name a defending camp; other archetypes would silently ignore it"
                    ));
                }
                (_, Some(group_id)) => {
                    let Some(group) = DefenseGroup::by_id(group_id) else {
                        return Err(format!(
                            "Encounter {id} field defense_group: unknown defense group {group_id}"
                        ));
                    };
                    if group.faction != Faction::Clan {
                        return Err(format!(
                            "Clan encounter {id} field defense_group {group_id}: the group \
                             belongs to {:?}, not the Clan",
                            group.faction
                        ));
                    }
                    if group.area != entry.area {
                        return Err(format!(
                            "Encounter {id} field defense_group {group_id}: the group is \
                             stationed in {:?}, not {:?}",
                            group.area, entry.area
                        ));
                    }
                    let expected_lifetime = alarm_lifetime(entry.area, entry.class());
                    if expected_lifetime != group.lifetime {
                        return Err(format!(
                            "Encounter {id} field defense_group {group_id}: its alarm lifetime \
                             {:?} does not match this placement's {:?} classification in {:?}",
                            group.lifetime,
                            entry.class(),
                            entry.area
                        ));
                    }
                }
                (false, None) => {}
            }
            if let Some(speaker) = entry.speaker {
                validate_encounter_speaker(entry, speaker, enemy.archetype(), npcs, &mut speakers)?;
            }
            if !all_finite(&entry.position_local) {
                return Err(format!(
                    "Encounter {id} field position_local must be finite, found {:?}",
                    entry.position_local
                ));
            }
            if !entry.yaw_degrees.is_finite() {
                return Err(format!(
                    "Encounter {id} field yaw_degrees must be finite, found {:?}",
                    entry.yaw_degrees
                ));
            }
            if enemy.archetype() == EnemyArchetype::Sawjaw {
                let Some(chamber_id) = entry.chamber else {
                    return Err(format!("Sawjaw encounter {id} is missing a chamber"));
                };
                let Some(chamber) = self.sawjaw_chamber(chamber_id) else {
                    return Err(format!(
                        "Sawjaw encounter {id} references unknown chamber {chamber_id}"
                    ));
                };
                if chamber.area != entry.area {
                    return Err(format!(
                        "Sawjaw encounter {id} in {:?} references chamber {chamber_id} owned by {:?}",
                        entry.area, chamber.area
                    ));
                }
                // Both are local to the Area the owner check just matched.
                let position_xz = [entry.position_local[0], entry.position_local[2]];
                if !chamber.chamber_local.contains(position_xz) {
                    return Err(format!(
                        "Sawjaw encounter {id} position {position_xz:?} lies outside chamber {chamber_id}"
                    ));
                }
            } else if let Some(chamber_id) = entry.chamber {
                return Err(format!(
                    "Encounter {id} sets chamber {chamber_id}, which is only valid for Sawjaw encounters"
                ));
            }
        }
        let mut pickups = BTreeSet::new();
        let mut lantern_pickups = 0_usize;
        for entry in &self.pickups {
            let id = entry.id;
            if !pickups.insert(id) {
                return Err(format!("Pickup {id} has a duplicate ID in field id"));
            }
            if !all_finite(&entry.position_local) {
                return Err(format!(
                    "Pickup {id} field position_local must be finite, found {:?}",
                    entry.position_local
                ));
            }
            if entry.stack.item == ItemKind::IlosLantern {
                items
                    .require(ItemKind::IlosLantern)
                    .map_err(|error| format!("Pickup {id} field stack.item: {error}"))?;
                if entry.stack.quantity != 1 || entry.renews || lantern_pickups > 0 {
                    return Err(format!(
                        "Pickup {id}: Ilo's lantern must appear at most once as a non-renewing pickup of quantity 1"
                    ));
                }
                lantern_pickups += 1;
            } else {
                items
                    .validate_stack(entry.stack)
                    .map_err(|error| format!("Pickup {id} field stack.item: {error}"))?;
            }
        }
        Ok(())
    }
}

fn all_finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

/// A horizontal direction an actor can turn to.
fn is_facing(facing_xz: [f32; 2]) -> bool {
    all_finite(&facing_xz) && facing_xz != [0.0, 0.0]
}

#[cfg(test)]
#[path = "placements_tests.rs"]
mod tests;
