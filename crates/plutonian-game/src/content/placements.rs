use super::{Areas, Catalog, ContentId, Enemies, EnemyArchetype, Items, NpcId, NpcRole, Npcs};
use crate::{
    enemy,
    guard::GuardPost,
    hostility::{DefenseGroup, Faction},
    inventory::Pickup,
    loading::EnemyVisuals,
    npc_route::{NpcRoute, RouteStop},
    save::EncounterId,
    storage::{ChestId, ChestStorage},
    terrain::ground_heading,
    world::{AreaId, SpawnAreaContent, WorldLayout},
};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeSet;
use strum::VariantArray;

#[derive(Asset, TypePath, Resource, Clone, Default, Deserialize)]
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

super::catalog_id!(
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
        /// Horizontal ground point in world XZ coordinates.
        position: [f32; 2],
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
    /// Build the route for `placement`'s NPC: the home stop (if any)
    /// resolves to that placement's pose, every other stop stands as
    /// authored.
    pub fn build(&self, placement: &NpcPlacement) -> NpcRoute {
        let stops = self
            .stops
            .iter()
            .map(|stop| match *stop {
                NpcRouteStopDefinition::Home { pause_seconds } => RouteStop::new(
                    Vec3::from(placement.position).xz(),
                    Vec3::new(placement.facing_xz[0], 0.0, placement.facing_xz[1]),
                    pause_seconds,
                ),
                NpcRouteStopDefinition::Point {
                    position,
                    facing_xz,
                    pause_seconds,
                } => RouteStop::new(
                    Vec2::from_array(position),
                    Vec3::new(facing_xz[0], 0.0, facing_xz[1]),
                    pause_seconds,
                ),
            })
            .collect();
        NpcRoute::starting_at(self.area, stops, self.start_stop)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stock {
    chest: ChestId,
    stacks: Vec<Pickup>,
}

#[derive(Component, Clone, Copy)]
pub struct PlacedPickup {
    pub id: ContentId,
    pub area: AreaId,
    /// Whether gathering this placement starts its regrowth cooldown.
    pub renews: bool,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickupPlacement {
    pub id: ContentId,
    pub area: AreaId,
    pub(crate) position: [f32; 3],
    pub(crate) stack: Pickup,
    /// Whether a gathered pickup regrows on its own cooldown a fixed
    /// number of days after it was gathered, independent of enemy kills.
    /// Plants and material outcrops renew; one-time loot does not.
    #[serde(default)]
    pub(crate) renews: bool,
}

/// Closed horizontal bounds in world XZ coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Footprint {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Footprint {
    pub fn to_bounds(self) -> enemy::ChamberBounds {
        enemy::ChamberBounds {
            min_xz: Vec2::from_array(self.min),
            max_xz: Vec2::from_array(self.max),
        }
    }

    fn is_finite(self) -> bool {
        Vec2::from_array(self.min).is_finite() && Vec2::from_array(self.max).is_finite()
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
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SawjawChamber {
    pub id: ContentId,
    pub chamber: Footprint,
    pub flight_xz: Footprint,
    pub min_y: f32,
    pub max_y: f32,
    pub floor_y: f32,
}

impl SawjawChamber {
    pub fn bounds(&self) -> crate::sawjaw::SawjawBounds {
        crate::sawjaw::SawjawBounds {
            chamber: self.chamber.to_bounds(),
            flight_xz: self.flight_xz.to_bounds(),
            min_y: self.min_y,
            max_y: self.max_y,
        }
    }

    pub const fn floor_y(&self) -> f32 {
        self.floor_y
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedEncounter {
    pub id: ContentId,
    pub enemy: ContentId,
    pub area: AreaId,
    pub position: [f32; 3],
    #[serde(default)]
    pub(crate) yaw_degrees: f32,
    /// Whether this individual persists across area renewal and darkness.
    /// Population creatures are disposable and return when their area renews.
    #[serde(default)]
    pub(crate) consequential: bool,
    /// Named Sawjaw chamber from `sawjaw_chambers`; required for Sawjaw
    /// placements and disallowed for other archetypes.
    #[serde(default)]
    pub chamber: Option<ContentId>,
    /// The defending camp a hit on this encounter provokes, resolved to
    /// its registered group at spawn. Required for Clan encounters,
    /// whose engagement is camp-scoped; omitted for wildlife, who
    /// engage on sight.
    #[serde(default)]
    pub(crate) defense_group: Option<ContentId>,
    /// Dialogue speaker profile attached to a story-camp Clan encounter
    /// so approaching opens a confrontation instead of immediate combat.
    #[serde(default)]
    pub(crate) speaker: Option<NpcId>,
}

impl PlacedEncounter {
    pub(crate) const fn class(&self) -> enemy::EncounterClass {
        enemy::EncounterClass::from_consequential(self.consequential)
    }

    pub(crate) fn defense_group(&self) -> Option<crate::hostility::DefenseGroup> {
        let id = self.defense_group?;
        crate::hostility::DefenseGroup::by_id(id)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardPostPlacement {
    id: ContentId,
    npc: NpcId,
    position: [f32; 3],
    facing_xz: [f32; 2],
    pub interaction_height_m: f32,
    #[serde(default)]
    consequential: bool,
}

impl GuardPostPlacement {
    pub(crate) fn post(&self) -> GuardPost {
        GuardPost::from_key(self.id).expect("guard post ID must be validated at boot")
    }

    pub fn npc(&self) -> NpcId {
        self.npc
    }

    pub fn home(&self) -> Transform {
        let [x, z] = self.facing_xz;
        Transform::from_translation(self.position.into())
            .with_rotation(ground_heading(Vec3::new(x, 0.0, z)))
    }

    pub(crate) const fn class(&self) -> enemy::EncounterClass {
        enemy::EncounterClass::from_consequential(self.consequential)
    }
}

fn default_speaker_height() -> f32 {
    crate::crossing::village::SPEAKER_HEIGHT_M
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
    pub position: [f32; 3],
    pub facing_xz: [f32; 2],
    #[serde(default = "default_speaker_height")]
    pub interaction_height_m: f32,
}

/// Covers the frame in which a sleeping area's bodies are replaced.
#[derive(Component)]
pub(crate) struct SleepMask;

pub(crate) fn clear_sleep_mask(mut commands: Commands, masks: Query<Entity, With<SleepMask>>) {
    for entity in &masks {
        commands.entity(entity).despawn();
    }
}

#[derive(Resource, Default)]
pub struct CollectedPickups(pub BTreeSet<ContentId>);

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
    if entry.defense_group().is_some_and(|group| {
        group.engage_on_sight || group.lifetime != crate::hostility::AlarmLifetime::Permanent
    }) {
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

    #[cfg(test)]
    pub(crate) fn encounters_mut(&mut self) -> &mut Vec<PlacedEncounter> {
        &mut self.encounters
    }

    #[cfg(test)]
    pub(super) fn sawjaw_chambers_mut(&mut self) -> &mut Vec<SawjawChamber> {
        &mut self.sawjaw_chambers
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn encounter(&self, id: EncounterId) -> Option<&PlacedEncounter> {
        self.encounters()
            .find(|entry| EncounterId::Added(entry.id) == id)
    }

    pub(crate) fn encounter_speakers(&self) -> impl Iterator<Item = NpcId> + '_ {
        self.encounters.iter().filter_map(|entry| entry.speaker)
    }

    pub(crate) fn guard_posts(&self) -> impl Iterator<Item = &GuardPostPlacement> {
        self.guard_posts.iter()
    }

    pub fn npc_placements(&self) -> impl Iterator<Item = &NpcPlacement> {
        self.npc_placements.iter()
    }

    pub fn npc_placement(&self, npc: NpcId) -> Option<&NpcPlacement> {
        self.npc_placements().find(|entry| entry.npc == npc)
    }

    /// Where the placed NPC stands.
    pub fn npc_post(&self, npc: NpcId) -> Option<Vec3> {
        self.npc_placement(npc).map(|entry| entry.position.into())
    }

    /// The reusable patrol definition named `id`, if the catalog has one.
    pub fn npc_route(&self, id: NpcRouteId) -> Option<&NpcRouteDefinition> {
        self.npc_routes.iter().find(|entry| entry.id == id)
    }

    #[cfg(test)]
    pub(crate) fn npc_placements_mut(&mut self) -> &mut Vec<NpcPlacement> {
        &mut self.npc_placements
    }

    #[cfg(test)]
    pub(crate) fn npc_routes_mut(&mut self) -> &mut Vec<NpcRouteDefinition> {
        &mut self.npc_routes
    }

    pub fn guard_post(&self, post: GuardPost) -> &GuardPostPlacement {
        self.guard_posts()
            .find(|entry| entry.id == post.key())
            .expect("both shipped guard posts must be validated at boot")
    }

    pub(crate) fn encounter_classes(
        &self,
    ) -> impl Iterator<Item = (EncounterId, enemy::EncounterClass)> + '_ {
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
    pub(crate) fn validate_area_references(&self, areas: &Areas) -> Result<(), String> {
        for entry in &self.pickups {
            areas.require(entry.area, &format!("Pickup {} field area", entry.id))?;
        }
        for entry in &self.encounters {
            areas.require(entry.area, &format!("Encounter {} field area", entry.id))?;
        }
        for entry in &self.npc_placements {
            areas.require(
                entry.area,
                &format!("NPC placement {} field area", entry.id),
            )?;
        }
        for entry in &self.npc_routes {
            areas.require(entry.area, &format!("Patrol route {} field area", entry.id))?;
        }
        Ok(())
    }

    pub(crate) fn validate(
        &self,
        items: &Items,
        enemies: &Enemies,
        npcs: &Npcs,
    ) -> Result<(), String> {
        let mut encounter_ids = BTreeSet::new();
        self.stock(items)
            .and_then(|_| self.validate_sawjaw_chambers())
            .and_then(|()| self.validate_npc_routes())
            .and_then(|()| self.validate_guard_posts(items, npcs, &mut encounter_ids))
            .and_then(|()| self.validate_npc_placements(npcs))
            .and_then(|()| self.validate_placements(items, enemies, npcs, &mut encounter_ids))
            .map_err(|error| format!("{}: {error}", Self::PATH))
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
                return Err(format!("Duplicate patrol route ID {id}"));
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
                        position,
                        facing_xz,
                        pause_seconds,
                    } => {
                        let facing = Vec2::from_array(facing_xz);
                        if !Vec2::from_array(position).is_finite()
                            || !facing.is_finite()
                            || facing == Vec2::ZERO
                        {
                            return Err(format!(
                                "Patrol route {id} field stops[{index}] requires a finite position and a nonzero finite facing_xz"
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
                return Err(format!("Duplicate Sawjaw chamber ID {}", entry.id));
            }
            if !entry.chamber.is_finite()
                || !entry.flight_xz.is_finite()
                || !entry.min_y.is_finite()
                || !entry.max_y.is_finite()
                || !entry.floor_y.is_finite()
            {
                return Err(format!("Sawjaw chamber {} has non-finite bounds", entry.id));
            }
            if !entry.chamber.is_ordered() {
                return Err(format!(
                    "Sawjaw chamber {} must have chamber.min < chamber.max",
                    entry.id
                ));
            }
            if !entry.flight_xz.is_ordered() {
                return Err(format!(
                    "Sawjaw chamber {} must have flight_xz.min < flight_xz.max",
                    entry.id
                ));
            }
            if !entry.chamber.contains_footprint(entry.flight_xz) {
                return Err(format!(
                    "Sawjaw chamber {} flight_xz must lie within chamber",
                    entry.id
                ));
            }
            if entry.floor_y >= entry.min_y || entry.min_y >= entry.max_y {
                return Err(format!(
                    "Sawjaw chamber {} must satisfy floor_y < min_y < max_y",
                    entry.id
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn stock(&self, items: &Items) -> Result<ChestStorage, String> {
        let mut stock = ChestStorage::default();
        let mut chests = BTreeSet::new();
        for entry in &self.starter_stock {
            if !chests.insert(entry.chest) {
                return Err(format!("Duplicate starter stock for {:?}", entry.chest));
            }
            let mut ids = BTreeSet::new();
            for (index, &stack) in entry.stacks.iter().enumerate() {
                items.validate_stack(stack).map_err(|error| {
                    format!(
                        "{:?} chest field stacks[{index}].item: {error}",
                        entry.chest
                    )
                })?;
                if !ids.insert(stack.item) {
                    return Err(format!(
                        "field stacks[{index}].item: Duplicate {} in {:?} chest",
                        stack.item, entry.chest
                    ));
                }
                if !stock
                    .get_mut(entry.chest)
                    .add(stack.item, stack.quantity, items)
                {
                    return Err(format!(
                        "Invalid quantity of {} in {:?} chest",
                        stack.item, entry.chest
                    ));
                }
            }
        }
        if chests.len() != ChestId::VARIANTS.len() {
            return Err(
                "Starter stock must list Lamp, Supply, and Gear, with empty lists allowed".into(),
            );
        }
        Ok(stock)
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
                return Err(format!("Duplicate encounter ID {id}"));
            }
            if GuardPost::from_key(id).is_none() {
                return Err(format!("Unknown guard post {id}"));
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
            let facing = Vec2::from_array(entry.facing_xz);
            if !Vec3::from_array(entry.position).is_finite()
                || !facing.is_finite()
                || facing == Vec2::ZERO
                || !entry.interaction_height_m.is_finite()
            {
                return Err(format!(
                    "Guard post {id} requires a finite position, nonzero finite facing, and finite interaction height"
                ));
            }
            npcs.try_loadout(npc, items).map_err(|error| {
                format!(
                    "Guard post {id} ({npc}) loadout in {}: {error}",
                    super::catalog_relative_path::<super::Npcs>()
                )
            })?;
        }
        for post in GuardPost::VARIANTS {
            if !ids.contains(&post.key()) {
                return Err(format!("Missing guard post {}", post.key()));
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
                return Err(format!("Duplicate NPC placement ID {id}"));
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
            let facing = Vec2::from_array(entry.facing_xz);
            if !Vec3::from_array(entry.position).is_finite()
                || !facing.is_finite()
                || facing == Vec2::ZERO
                || !entry.interaction_height_m.is_finite()
            {
                return Err(format!(
                    "NPC placement {id} requires a finite position, nonzero finite facing, and finite interaction height"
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
                return Err(format!("Duplicate encounter ID {id}"));
            }
            let enemy = enemies
                .get(entry.enemy)
                .map_err(|error| format!("Encounter {id} field enemy: {error}"))?;
            if enemy.archetype() == EnemyArchetype::Hushcap
                && !enemy.loot_table().iter().any(|entry| {
                    entry.reward
                        == crate::enemy::LootReward::Item(crate::inventory::ItemKind::Mycelium)
                })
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
                    let expected = DefenseGroup::new(
                        group.id,
                        group.faction,
                        entry.area,
                        entry.class(),
                        group.engage_on_sight,
                    );
                    if expected.lifetime != group.lifetime {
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
            if !Vec3::from_array(entry.position).is_finite() || !entry.yaw_degrees.is_finite() {
                return Err(format!(
                    "Encounter {id} has a non-finite position or rotation"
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
                let position_xz = Vec2::new(entry.position[0], entry.position[2]);
                if !chamber.bounds().chamber.contains(position_xz) {
                    return Err(format!(
                        "Sawjaw encounter {id} position {position_xz} lies outside chamber {chamber_id}"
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
            if !pickups.insert(id) || !Vec3::from_array(entry.position).is_finite() {
                return Err(format!(
                    "Pickup {id} has a duplicate ID or non-finite position"
                ));
            }
            if entry.stack.item == super::ItemKind::IlosLantern {
                items
                    .require(super::ItemKind::IlosLantern)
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

pub(crate) fn renew_encounters(
    mut renewals: MessageReader<crate::save::RenewArea>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    visuals: Res<EnemyVisuals>,
    areas: Res<crate::content::Areas>,
    existing: Query<(Entity, &EncounterId)>,
    mut commands: Commands,
) {
    for renewal in renewals.read() {
        commands.spawn((
            SleepMask,
            crate::world::SessionEntity,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(i32::MAX),
        ));
        for entry in placements
            .encounters()
            .filter(|entry| entry.area == renewal.0 && entry.class().is_disposable())
        {
            let definition = enemies.get(entry.enemy).expect("validated encounter enemy");
            // Clan camps renew through the Clan plugin's own spawner.
            if definition.archetype().is_clan() {
                continue;
            }
            let id = EncounterId::Added(entry.id);
            for (entity, _) in existing.iter().filter(|(_, found)| **found == id) {
                commands.entity(entity).despawn();
            }
            let sawjaw_chamber = entry.chamber.map(|id| {
                placements
                    .sawjaw_chamber(id)
                    .expect("validated Sawjaw encounter must reference an authored chamber")
            });
            let home = Transform::from_translation(entry.position.into())
                .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()));
            let entity = enemy::spawn_variant(
                &mut commands,
                &visuals,
                definition,
                home,
                entry.area,
                id,
                entry.class(),
                sawjaw_chamber,
                &areas,
            );
            commands.entity(entity).insert(enemy::RenewedEncounter);
        }
    }
}

pub(crate) fn spawn_encounters(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    visuals: Res<EnemyVisuals>,
    areas: Res<crate::content::Areas>,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    for entry in placements
        .encounters
        .iter()
        .filter(|entry| entry.area == event.area)
    {
        let home = Transform::from_translation(entry.position.into())
            .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()));
        let definition = enemies
            .get(entry.enemy)
            .expect("placed encounters must reference validated enemies");
        // Clan camps spawn through the Clan plugin's own observer.
        if definition.archetype().is_clan() {
            continue;
        }
        let sawjaw_chamber = entry.chamber.map(|id| {
            placements
                .sawjaw_chamber(id)
                .expect("validated Sawjaw encounter must reference an authored chamber")
        });
        enemy::spawn_variant(
            &mut commands,
            &visuals,
            definition,
            home,
            entry.area,
            EncounterId::Added(entry.id),
            entry.class(),
            sawjaw_chamber,
            &areas,
        );
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_placements() -> &'static Placements {
    static PLACEMENTS: std::sync::OnceLock<Placements> = std::sync::OnceLock::new();
    PLACEMENTS.get_or_init(|| {
        let placements: Placements = plutonian_content::test_support::read_shipped();
        placements
            .validate(
                super::test_items(),
                super::test_enemies(),
                &super::test_npcs(),
            )
            .expect("shipped placements must validate");
        placements
    })
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_relocated_guard_post() -> Placements {
    let mut placements = test_placements().clone();
    let west = placements
        .guard_posts
        .iter_mut()
        .find(|entry| entry.id == GuardPost::West.key())
        .expect("the west post exists");
    west.position[0] += 0.75;
    west.facing_xz = [-1.0, 0.0];
    placements
}

/// The shipped placements with one existing encounter marked consequential.
#[cfg(any(test, feature = "test-support"))]
pub fn test_consequential_placements() -> &'static Placements {
    static PLACEMENTS: std::sync::OnceLock<Placements> = std::sync::OnceLock::new();
    PLACEMENTS.get_or_init(|| {
        let mut placements = test_placements().clone();
        placements
            .encounters
            .iter_mut()
            .find(|entry| entry.id == ContentId::new("near_trail_worm"))
            .expect("the test encounter exists")
            .consequential = true;
        placements
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GameState,
        combat::{Dead, Health, Hit},
        content::{
            test_support::append_entry,
            tests::{variant_enemies, variant_items, variant_placements},
        },
        enemy::tests::test_app_builder,
        experience::{ExperienceNotice, ExperiencePlugin},
        interaction::CorpseLoot,
        inventory::ItemKind,
        player::Player,
        quest::test_journal,
        roach,
    };
    use bevy::ecs::system::RunSystemOnce;

    fn route_with(stops: Vec<NpcRouteStopDefinition>, start_stop: usize) -> NpcRouteDefinition {
        NpcRouteDefinition {
            id: NpcRouteId::new("test_rounds"),
            area: AreaId::NivalisBasin,
            start_stop,
            stops,
        }
    }

    fn point(
        position: [f32; 2],
        facing_xz: [f32; 2],
        pause_seconds: f32,
    ) -> NpcRouteStopDefinition {
        NpcRouteStopDefinition::Point {
            position,
            facing_xz,
            pause_seconds,
        }
    }

    /// The full validation a catalog load runs over placements.
    fn rejection(placements: &Placements, npcs: &Npcs) -> String {
        placements
            .validate(
                crate::content::test_items(),
                crate::content::test_enemies(),
                npcs,
            )
            .and_then(|()| placements.validate_area_references(&crate::content::test_areas()))
            .expect_err("invalid placements must fail validation")
    }

    #[test]
    fn broken_placement_references_name_the_record_and_field() {
        fn npc_placement(id: &str, npc: NpcId, area: AreaId) -> NpcPlacement {
            NpcPlacement {
                id: ContentId::new(id),
                npc,
                area,
                position: [0.0, 0.0, 0.0],
                facing_xz: [0.0, 1.0],
                interaction_height_m: default_speaker_height(),
            }
        }
        let cases: [(fn(&mut Placements), &[&str]); 6] = [
            (
                |placements| {
                    placements.pickups.push(PickupPlacement {
                        id: ContentId::new("extra_cache"),
                        area: AreaId::NivalisBasin,
                        position: [0.0, 0.0, 0.0],
                        stack: Pickup {
                            item: crate::inventory::ItemKind::parse("missing_pike")
                                .expect("a valid key"),
                            quantity: 1,
                        },
                        renews: false,
                    });
                },
                &["missing_pike"],
            ),
            (
                |placements| {
                    let mut entry = placements.encounters[0].clone();
                    entry.id = ContentId::new("extra_bad");
                    entry.enemy = ContentId::new("no_such_enemy");
                    placements.encounters.push(entry);
                },
                &["extra_bad", "field enemy", "no_such_enemy"],
            ),
            (
                |placements| {
                    placements.npc_placements.push(npc_placement(
                        "qm_post",
                        NpcId::new("ghost"),
                        AreaId::NivalisBasin,
                    ));
                },
                &["qm_post", "unknown NPC ghost"],
            ),
            (
                |placements| {
                    placements.npc_placements.push(npc_placement(
                        "sella_dup",
                        NpcId::new("sella"),
                        AreaId::NivalisBasin,
                    ));
                },
                &["sella_dup", "civilian", "sella"],
            ),
            (
                |placements| {
                    placements.npc_placements.push(npc_placement(
                        "ilo_dup",
                        NpcId::Ilo,
                        AreaId::OldRelay,
                    ));
                },
                &["ilo_dup", "field area", "ilo"],
            ),
            (
                |placements| {
                    placements.npc_placements.push(npc_placement(
                        "nemi_dup",
                        NpcId::Nemi,
                        AreaId::NivalisBasin,
                    ));
                },
                &["nemi_dup", "dedicated mechanic", "nemi"],
            ),
        ];
        for (mutate, expected) in cases {
            let mut placements = test_placements().clone();
            mutate(&mut placements);
            let error = rejection(&placements, &crate::content::test_npcs());
            for needle in [Placements::PATH].iter().chain(expected) {
                assert!(error.contains(needle), "{needle}: {error}");
            }
        }
    }

    #[test]
    fn invalid_guard_posts_are_rejected_naming_the_post() {
        fn post(placements: &mut Placements, post: GuardPost) -> &mut GuardPostPlacement {
            placements
                .guard_posts
                .iter_mut()
                .find(|entry| entry.id == post.key())
                .expect("both posts ship")
        }
        let cases: [(fn(&mut Placements), &str, &str); 7] = [
            (
                |placements| {
                    placements
                        .guard_posts
                        .retain(|entry| entry.id != GuardPost::East.key());
                },
                "guard_east",
                "Missing",
            ),
            (
                |placements| {
                    let duplicate = post(placements, GuardPost::West).clone();
                    placements.guard_posts.push(duplicate);
                },
                "guard_west",
                "Duplicate encounter",
            ),
            (
                |placements| {
                    let mut entry = placements.encounters[0].clone();
                    entry.id = GuardPost::West.key();
                    placements.encounters.push(entry);
                },
                "guard_west",
                "Duplicate encounter",
            ),
            (
                |placements| {
                    let west = post(placements, GuardPost::West).npc;
                    post(placements, GuardPost::East).npc = west;
                },
                "guard_east",
                "repeats guard assignment",
            ),
            (
                |placements| post(placements, GuardPost::East).npc = NpcId::new("missing_guard"),
                "guard_east",
                "missing_guard",
            ),
            (
                |placements| post(placements, GuardPost::West).facing_xz = [f32::INFINITY, 0.0],
                "guard_west",
                "finite facing",
            ),
            (
                |placements| post(placements, GuardPost::East).consequential = false,
                "guard_east",
                "must set consequential: true",
            ),
        ];
        for (mutate, entry, reason) in cases {
            let mut placements = test_placements().clone();
            mutate(&mut placements);
            let error = rejection(&placements, &crate::content::test_npcs());
            assert!(error.contains(entry) && error.contains(reason), "{error}");
        }

        // A guard is spawned only by a post, so an unposted one never appears.
        let npcs: Npcs = ron::from_str(&append_entry(
            &plutonian_content::test_support::read_shipped_text::<Npcs>(),
            r#"(id: "relief", name: "Relief", role: guard, attributes: (vitality: 15, strength: 98),
                equipment: [(slot: MainHand, item: "guard_polearm")]),"#,
        ))
        .expect("an extra guard parses");
        let error = rejection(test_placements(), &npcs);
        for needle in ["relief", "no guard post"] {
            assert!(error.contains(needle), "{needle}: {error}");
        }
    }

    #[test]
    fn encounter_speaker_validation_rejects_invalid_configurations() {
        let mut placements = test_placements().clone();
        let valid_camp = |id: &str, speaker: &str| PlacedEncounter {
            id: ContentId::new(id),
            enemy: EnemyArchetype::ClanCaster.id(),
            area: AreaId::ClaraAbbey,
            position: [0.0, 0.0, 0.0],
            yaw_degrees: 0.0,
            consequential: true,
            chamber: None,
            defense_group: Some(crate::clan::HUNTING_CAMP_GROUP.id),
            speaker: Some(NpcId::new(speaker)),
        };
        let cases = [
            (
                "non_clan",
                PlacedEncounter {
                    id: ContentId::new("test_speaker_worm"),
                    enemy: EnemyArchetype::Worm.id(),
                    area: AreaId::NivalisBasin,
                    position: [0.0, 0.0, 0.0],
                    yaw_degrees: 0.0,
                    consequential: true,
                    chamber: None,
                    defense_group: None,
                    speaker: Some(NpcId::new("test_worm_speaker")),
                },
                "only Clan encounters",
            ),
            (
                "disposable_clan",
                PlacedEncounter {
                    consequential: false,
                    ..valid_camp("test_speaker_disposable", "test_disposable_speaker")
                },
                "does not match this placement's Disposable classification",
            ),
            (
                "engage_on_sight_patrol",
                PlacedEncounter {
                    area: AreaId::NivalisBasin,
                    consequential: false,
                    defense_group: Some(crate::clan::BASIN_PATROL_GROUP.id),
                    ..valid_camp("test_speaker_patrol", "test_patrol_speaker")
                },
                "only consequential story camps",
            ),
            (
                "npc_collision",
                valid_camp("test_speaker_collision", NpcId::Nemi.key()),
                "collides with an NPC catalog entry",
            ),
            (
                "duplicate_speaker",
                valid_camp("test_speaker_duplicate", "clara_camp_leader"),
                "repeats speaker profile",
            ),
        ];
        let items = crate::content::test_items();
        let enemies = crate::content::test_enemies();
        let npcs = crate::content::test_npcs();
        for (name, entry, expected) in cases {
            let mut candidate = placements.clone();
            candidate.encounters_mut().push(entry);
            let error = candidate
                .validate(items, enemies, &npcs)
                .expect_err(&format!("{name} must fail validation"));
            assert!(
                error.contains(expected),
                "{name}: expected {expected:?} in {error:?}"
            );
        }
        placements.encounters_mut().push(PlacedEncounter {
            id: ContentId::new("test_speaker_aggro_consequential"),
            enemy: EnemyArchetype::ClanCaster.id(),
            area: AreaId::NivalisBasin,
            position: [0.0, 0.0, 0.0],
            yaw_degrees: 0.0,
            consequential: true,
            chamber: None,
            defense_group: Some(crate::clan::BASIN_PATROL_GROUP.id),
            speaker: Some(NpcId::new("test_aggro_speaker")),
        });
        assert!(placements.validate(items, enemies, &npcs).is_err());
    }

    #[test]
    fn a_patrol_starts_at_its_authored_stop_and_takes_home_from_the_placement() {
        let placement = test_placements()
            .npc_placement(NpcId::Ilo)
            .expect("Ilo is placed");
        let home = NpcRouteStopDefinition::Home { pause_seconds: 1.0 };
        let route = route_with(vec![point([1.0, 2.0], [1.0, 0.0], 1.0), home], 1).build(placement);
        assert_eq!(route.current_stop(), 1);
        assert_eq!(
            route.stops()[1].position,
            Vec3::from(placement.position).xz()
        );
    }

    #[test]
    fn unusable_patrol_definitions_are_rejected_naming_the_route_and_field() {
        let home = NpcRouteStopDefinition::Home { pause_seconds: 1.0 };
        let good_point = point([1.0, 2.0], [1.0, 0.0], 1.0);
        let cases: Vec<(&str, Vec<NpcRouteDefinition>, &[&str])> = vec![
            (
                "a duplicate route ID",
                vec![route_with(vec![home], 0), route_with(vec![home], 0)],
                &["Duplicate patrol route ID test_rounds"],
            ),
            (
                "no stops",
                vec![route_with(vec![], 0)],
                &["test_rounds", "field stops"],
            ),
            (
                "a start stop outside the list",
                vec![route_with(vec![good_point], 1)],
                &["test_rounds", "field start_stop"],
            ),
            (
                "two home stops",
                vec![route_with(vec![home, home], 0)],
                &["test_rounds", "home stops"],
            ),
            (
                "a zero facing",
                vec![route_with(vec![point([1.0, 2.0], [0.0, 0.0], 1.0)], 0)],
                &["test_rounds", "stops[0]", "facing"],
            ),
            (
                "a non-finite position",
                vec![route_with(
                    vec![point([f32::INFINITY, 2.0], [1.0, 0.0], 1.0)],
                    0,
                )],
                &["test_rounds", "stops[0]", "finite"],
            ),
            (
                "a negative pause",
                vec![route_with(
                    vec![NpcRouteStopDefinition::Home {
                        pause_seconds: -1.0,
                    }],
                    0,
                )],
                &["test_rounds", "pause_seconds"],
            ),
            (
                "a NaN pause",
                vec![route_with(vec![point([1.0, 2.0], [1.0, 0.0], f32::NAN)], 0)],
                &["test_rounds", "pause_seconds"],
            ),
        ];
        for (label, routes, needles) in cases {
            let mut placements = test_placements().clone();
            *placements.npc_routes_mut() = routes;
            let error = placements
                .validate(
                    super::super::test_items(),
                    super::super::test_enemies(),
                    &super::super::test_npcs(),
                )
                .expect_err("an unusable patrol definition must be rejected");
            for needle in needles {
                assert!(
                    error.contains(needle),
                    "{label} must name {needle}: {error}"
                );
            }
        }
    }

    #[test]
    fn a_patrol_route_in_an_unknown_area_is_rejected() {
        let mut placements = test_placements().clone();
        placements.npc_routes_mut()[0].area = AreaId::new("no_such_area");
        let error = placements
            .validate_area_references(&crate::content::test_areas())
            .expect_err("an unknown route Area must be rejected");
        assert!(
            error.contains("ilo_waystone_rounds") && error.contains("field area"),
            "{error}"
        );
    }

    #[test]
    fn ron_enemy_spawns_attacks_and_awards_its_configured_loot_and_experience() {
        let mut app = test_app_builder();
        let items = variant_items();
        let enemies = variant_enemies(&items);
        let placements = variant_placements(&items, &enemies);
        let (id, _) = placements
            .encounter_classes()
            .next()
            .expect("authored roach encounter");
        let loot = Pickup {
            item: ItemKind::parse("relay_pike").expect("authored item"),
            quantity: 2,
        };
        app.insert_resource(placements)
            .insert_resource(enemies)
            .insert_resource(EnemyVisuals::test_stub(&roach::MODEL))
            .insert_resource(test_journal())
            .add_observer(spawn_encounters)
            .add_plugins(ExperiencePlugin);
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.trigger(SpawnAreaContent {
            area: crate::world::AreaId::NivalisBasin,
            seed_pickups: true,
        });
        world.flush();

        let (actor, home) = world
            .query::<(Entity, &EncounterId, &Transform)>()
            .iter(world)
            .find_map(|(entity, key, transform)| {
                (*key == id).then_some((entity, transform.translation))
            })
            .expect("the placement observer spawns the authored roach");
        assert_eq!(
            world.get::<Health>(actor).expect("roach health").maximum(),
            51.0
        );
        let player = world
            .spawn((
                Player::default(),
                Transform::from_translation(home + Vec3::Z * 1.2),
            ))
            .id();
        let initial = world
            .get::<Health>(player)
            .expect("player health")
            .current();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..36 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Health>(player)
                .expect("player health")
                .current(),
            initial - 18.0
        );

        app.world_mut().write_message(Hit {
            source: player,
            target: actor,
            damage: 51,
            contact: None,
        });
        app.update();
        let world = app.world();
        assert_eq!(
            world.get::<Health>(actor).expect("dead roach").current(),
            0.0
        );
        assert_eq!(
            world.get::<CorpseLoot>(actor).expect("corpse loot").stacks,
            vec![loot]
        );
        assert!(
            world
                .resource::<ExperienceNotice>()
                .text
                .as_deref()
                .is_some_and(|notice| notice.starts_with("+82 XP"))
        );
    }

    fn encounter_entity(world: &mut World, id: EncounterId) -> Entity {
        world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .find_map(|(entity, found)| (*found == id).then_some(entity))
            .expect("authored encounter is alive")
    }

    #[test]
    fn renewal_replaces_disposable_placements_and_preserves_consequential_ones() {
        let items = variant_items();
        let enemies = variant_enemies(&items);
        let placements = variant_placements(&items, &enemies);
        let disposable = EncounterId::Added(ContentId::new("basin_roach_site"));
        let consequential = EncounterId::Added(ContentId::new("basin_roach_queen"));
        let post = GuardPost::West;
        let guard_id = EncounterId::Guard(post);
        let guard_class = placements.guard_post(post).class();
        let expected_health = enemies
            .get(ContentId::new("basin_roach"))
            .expect("test roach definition")
            .body()
            .health;

        let mut app = test_app_builder();
        app.insert_resource(placements)
            .insert_resource(enemies)
            .insert_resource(EnemyVisuals::test_stub(&roach::MODEL))
            .insert_resource(test_journal())
            .add_observer(spawn_encounters);
        app.init_resource::<Messages<crate::save::RenewArea>>();
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.trigger(SpawnAreaContent {
            area: crate::world::AreaId::NivalisBasin,
            seed_pickups: true,
        });
        world.flush();

        let old_disposable = encounter_entity(world, disposable);
        let individual = encounter_entity(world, consequential);
        let looted_guard = world
            .spawn((
                guard_id,
                guard_class,
                Dead,
                CorpseLoot::empty(AreaId::NivalisBasin),
            ))
            .id();
        world
            .get_mut::<Health>(old_disposable)
            .expect("disposable health")
            .set_current(0.0);
        world
            .get_mut::<Health>(individual)
            .expect("consequential health")
            .set_current(12.0);
        let pose = Vec3::new(0.5, 2.0, 0.25);
        world
            .get_mut::<Transform>(individual)
            .expect("consequential pose")
            .translation = pose;

        world.write_message(crate::save::RenewArea(AreaId::NivalisBasin));
        world
            .run_system_once(renew_encounters)
            .expect("renewal system");

        let rebuilt = encounter_entity(world, disposable);
        assert_ne!(rebuilt, old_disposable, "the population member is replaced");
        assert_eq!(
            world
                .get::<Health>(rebuilt)
                .expect("rebuilt health")
                .current(),
            f64::from(expected_health)
        );
        assert_eq!(encounter_entity(world, consequential), individual);
        assert_eq!(encounter_entity(world, guard_id), looted_guard);
        assert!(world.get::<Dead>(looted_guard).is_some());
        assert_eq!(
            world
                .get::<Health>(individual)
                .expect("individual health")
                .current(),
            12.0
        );
        assert_eq!(
            world
                .get::<Transform>(individual)
                .expect("individual pose")
                .translation,
            pose
        );
    }
}
