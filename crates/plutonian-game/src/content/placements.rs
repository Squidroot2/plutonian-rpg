use super::{Catalog, ContentId, Enemies, EnemyArchetype, Items, NpcId, NpcRole, Npcs};
use crate::{
    enemy,
    guard::GuardPost,
    inventory::Pickup,
    loading::EnemyVisuals,
    save::EncounterId,
    storage::{ChestId, ChestStorage},
    terrain::ground_heading,
    world::{Area, SpawnAreaContent, WorldLayout},
};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeSet;
use strum::VariantArray;

#[derive(Asset, TypePath, Resource, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placements {
    #[serde(default)]
    scene_bounds: Vec<SceneBounds>,
    starter_stock: Vec<Stock>,
    pickups: Vec<PickupPlacement>,
    encounters: Vec<PlacedEncounter>,
    #[serde(default)]
    guard_posts: Vec<GuardPostPlacement>,
    #[serde(default)]
    sawjaw_chambers: Vec<SawjawChamber>,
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
    pub area: Area,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickupPlacement {
    pub id: ContentId,
    pub area: Area,
    pub(crate) position: [f32; 3],
    pub(crate) stack: Pickup,
    /// Whether a gathered pickup returns when its area renews.
    /// Plants and material outcrops renew; one-time loot does not.
    #[serde(default)]
    pub(crate) renews: bool,
}

/// Named authored encounter groups in `data/world/catalog.placement.ron`.
///
/// Consumers derive eligible encounter rosters from [`Placements`] instead of
/// duplicating encounter ID lists or counts in quest logic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
pub enum EncounterGroup {
    /// Permanent Crossing Inn infestation spanning the Surface storeroom and `Area::InnCellar`.
    InnInfestation,
}

/// Eligible Crossing Inn infestation encounter IDs derived directly from
/// `data/world/catalog.placement.ron`.
#[allow(
    dead_code,
    reason = "consumed by the inn infestation quest in #674 and verified by placement tests"
)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InnInfestationRoster {
    storeroom: ContentId,
    cellar: BTreeSet<ContentId>,
}

#[allow(
    dead_code,
    reason = "consumed by the inn infestation quest in #674 and verified by placement tests"
)]
impl InnInfestationRoster {
    pub const fn storeroom(&self) -> ContentId {
        self.storeroom
    }

    pub fn cellar(&self) -> &BTreeSet<ContentId> {
        &self.cellar
    }

    pub fn contains(&self, id: ContentId) -> bool {
        self.storeroom == id || self.cellar.contains(&id)
    }

    pub(crate) fn total(&self) -> usize {
        1 + self.cellar.len()
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = ContentId> + '_ {
        std::iter::once(self.storeroom).chain(self.cellar.iter().copied())
    }

    pub(crate) fn cleared_count(&self, defeated: &BTreeSet<ContentId>) -> usize {
        self.all().filter(|id| defeated.contains(id)).count()
    }

    pub(crate) fn cellar_cleared(&self, defeated: &BTreeSet<ContentId>) -> bool {
        self.cellar.iter().all(|id| defeated.contains(id))
    }

    pub(crate) fn is_cleared(&self, defeated: &BTreeSet<ContentId>) -> bool {
        defeated.contains(&self.storeroom) && self.cellar_cleared(defeated)
    }
}

/// Campaign scenes positioned at the Surface origin.
#[derive(
    Component, Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd, VariantArray,
)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceScene {
    Outpost,
    SouthBasin,
    SouthBasinGills,
    SouthBasinRoots,
}

impl SurfaceScene {
    pub fn models(self) -> &'static [&'static str] {
        use crate::loading::*;
        match self {
            Self::Outpost => &[OUTPOST_MODEL, OUTPOST_COLLISION_MODEL],
            Self::SouthBasin => &[SOUTH_BASIN_MODEL, SOUTH_BASIN_COLLISION_MODEL],
            Self::SouthBasinGills => &["models/south_basin_gills.glb"],
            Self::SouthBasinRoots => &["models/south_basin_roots.glb"],
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneBounds {
    scene: SurfaceScene,
    bounds: Footprint,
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
    pub area: Area,
    pub position: [f32; 3],
    #[serde(default)]
    pub(crate) yaw_degrees: f32,
    /// Whether this individual persists across area renewal and darkness.
    /// Population creatures are disposable and return when their area renews.
    #[serde(default)]
    pub(crate) consequential: bool,
    /// Optional encounter-group tag used to expose eligible quest rosters
    /// directly from the placement catalog.
    #[serde(default)]
    pub(crate) group: Option<EncounterGroup>,
    /// Named Sawjaw chamber from `sawjaw_chambers`; required for Sawjaw
    /// placements and disallowed for other archetypes.
    #[serde(default)]
    pub chamber: Option<ContentId>,
}

impl PlacedEncounter {
    pub(crate) const fn class(&self) -> enemy::EncounterClass {
        enemy::EncounterClass::from_consequential(self.consequential)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuardPostPlacement {
    pub(crate) id: ContentId,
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

impl Placements {
    /// Omitted footprints retain the whole scene for the Area lifetime.
    pub fn scene_bounds(&self, scene: SurfaceScene) -> Option<Footprint> {
        self.scene_bounds
            .iter()
            .find(|entry| entry.scene == scene)
            .map(|entry| entry.bounds)
    }

    pub fn bounded_scenes(&self) -> impl Iterator<Item = (SurfaceScene, Footprint)> {
        self.scene_bounds
            .iter()
            .map(|entry| (entry.scene, entry.bounds))
    }

    fn validate_scene_bounds(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for entry in &self.scene_bounds {
            let model = entry.scene.models()[0];
            if !seen.insert(entry.scene) {
                return Err(format!("Duplicate scene_bounds owner for {model}"));
            }
            if !entry.bounds.is_finite() || !entry.bounds.is_ordered() {
                return Err(format!(
                    "Invalid scene_bounds for {model}: expected finite min < max on X and Z"
                ));
            }
        }
        Ok(())
    }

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
    pub(super) fn encounters_mut(&mut self) -> &mut Vec<PlacedEncounter> {
        &mut self.encounters
    }

    #[cfg(test)]
    pub(super) fn sawjaw_chambers_mut(&mut self) -> &mut Vec<SawjawChamber> {
        &mut self.sawjaw_chambers
    }

    #[allow(
        dead_code,
        reason = "consumed by the inn infestation quest in #674 and verified by placement tests"
    )]
    pub fn group(&self, group: EncounterGroup) -> impl Iterator<Item = &PlacedEncounter> {
        self.encounters
            .iter()
            .filter(move |entry| entry.group == Some(group))
    }

    #[allow(
        dead_code,
        reason = "consumed by the inn infestation quest in #674 and verified by placement tests"
    )]
    pub fn inn_infestation_roster(&self) -> Option<InnInfestationRoster> {
        let mut storeroom = None;
        let mut cellar = BTreeSet::new();
        for entry in self.group(EncounterGroup::InnInfestation) {
            match entry.area {
                Area::Surface => {
                    if storeroom.is_some() {
                        return None;
                    }
                    storeroom = Some(entry.id);
                }
                Area::InnCellar => {
                    cellar.insert(entry.id);
                }
                Area::OldRelay | Area::WormNest | Area::ClaraAbbey => return None,
            }
        }
        let storeroom = storeroom?;
        (!cellar.is_empty()).then_some(InnInfestationRoster { storeroom, cellar })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn encounter(&self, id: EncounterId) -> Option<&PlacedEncounter> {
        self.encounters()
            .find(|entry| EncounterId::Added(entry.id) == id)
    }

    pub(crate) fn guard_posts(&self) -> impl Iterator<Item = &GuardPostPlacement> {
        self.guard_posts.iter()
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

    /// The pickups that return when `area` renews, such as gathered plants and outcrops.
    pub fn renewing_pickups(&self, area: Area) -> impl Iterator<Item = &PickupPlacement> {
        self.pickups
            .iter()
            .filter(move |entry| entry.renews && entry.area == area)
    }

    pub(crate) fn validate(
        &self,
        items: &Items,
        enemies: &Enemies,
        npcs: &Npcs,
    ) -> Result<(), String> {
        let mut encounter_ids = BTreeSet::new();
        self.validate_scene_bounds()
            .and_then(|()| self.stock(items))
            .and_then(|_| self.validate_sawjaw_chambers())
            .and_then(|()| self.validate_guard_posts(items, npcs, &mut encounter_ids))
            .and_then(|()| self.validate_placements(items, enemies, &mut encounter_ids))
            .map_err(|error| format!("{}: {error}", Self::PATH))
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
            for &stack in &entry.stacks {
                items
                    .validate_stack(stack)
                    .map_err(|error| format!("{:?} chest: {error}", entry.chest))?;
                if !ids.insert(stack.item) {
                    return Err(format!(
                        "Duplicate {} in {:?} chest",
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
            npcs.try_loadout(npc, items)
                .map_err(|error| format!("Guard post {id} ({npc}): {error}"))?;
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

    fn validate_placements(
        &self,
        items: &Items,
        enemies: &Enemies,
        ids: &mut BTreeSet<ContentId>,
    ) -> Result<(), String> {
        for entry in &self.encounters {
            let id = entry.id;
            if !ids.insert(id) {
                return Err(format!("Duplicate encounter ID {id}"));
            }
            let enemy = enemies
                .get(entry.enemy)
                .map_err(|error| format!("Encounter {id}: {error}"))?;
            if (crate::quest::CAVERN_HUSHCAP_IDS.contains(&id)
                || id == ContentId::new("relay_archive_hushcap"))
                && (enemy.archetype() != EnemyArchetype::Hushcap
                    || !enemy
                        .loot_table()
                        .iter()
                        .any(|entry| entry.item == crate::inventory::ItemKind::Mycelium))
            {
                return Err(format!(
                    "Quest encounter {id} must be a Hushcap that drops Mycelium"
                ));
            }
            if enemy.archetype() == EnemyArchetype::Guard {
                return Err(format!(
                    "Encounter {id} must use an archetype that can spawn outside a guard post"
                ));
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
        self.validate_inn_infestation(enemies)?;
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
                    .map_err(|error| format!("Pickup {id}: {error}"))?;
                if entry.stack.quantity != 1 || entry.renews || lantern_pickups > 0 {
                    return Err(format!(
                        "Pickup {id}: Ilo's lantern must appear at most once as a non-renewing pickup of quantity 1"
                    ));
                }
                lantern_pickups += 1;
            } else {
                items
                    .validate_stack(entry.stack)
                    .map_err(|error| format!("Pickup {id}: {error}"))?;
            }
        }
        Ok(())
    }

    fn validate_inn_infestation(&self, enemies: &Enemies) -> Result<(), String> {
        let mut surface_count = 0_usize;
        let mut cellar_count = 0_usize;
        for entry in &self.encounters {
            let id = entry.id;
            if entry.area == Area::InnCellar && entry.group != Some(EncounterGroup::InnInfestation)
            {
                return Err(format!(
                    "Encounter {id} in Area::InnCellar must set group: Some(InnInfestation)"
                ));
            }
            if entry.group != Some(EncounterGroup::InnInfestation) {
                continue;
            }
            if !entry.consequential {
                return Err(format!(
                    "Inn infestation encounter {id} must set consequential: true"
                ));
            }
            let enemy = enemies
                .get(entry.enemy)
                .map_err(|error| format!("Encounter {id}: {error}"))?;
            match entry.area {
                Area::Surface => {
                    if enemy.archetype() != EnemyArchetype::Roach {
                        return Err(format!(
                            "Surface inn infestation encounter {id} must use Roach"
                        ));
                    }
                    if surface_count > 0 {
                        return Err(format!("Duplicate Surface inn infestation encounter {id}"));
                    }
                    surface_count += 1;
                }
                Area::InnCellar => {
                    if !matches!(
                        enemy.archetype(),
                        EnemyArchetype::Roach
                            | EnemyArchetype::ChargerRoach
                            | EnemyArchetype::SpitterRoach
                    ) {
                        return Err(format!(
                            "Cellar inn infestation encounter {id} must use a roach archetype"
                        ));
                    }
                    cellar_count += 1;
                }
                Area::OldRelay | Area::WormNest | Area::ClaraAbbey => {
                    return Err(format!(
                        "Inn infestation encounter {id} cannot belong to {:?}",
                        entry.area
                    ));
                }
            }
        }
        if surface_count > 0 && cellar_count == 0 {
            return Err(
                "Inn infestation requires at least one Area::InnCellar encounter alongside the Surface storeroom roach"
                    .into(),
            );
        }
        if surface_count == 0 && cellar_count > 0 {
            return Err(
                "Inn infestation requires one Surface storeroom roach alongside Area::InnCellar encounters"
                    .into(),
            );
        }
        Ok(())
    }
}

pub(crate) fn renew_encounters(
    mut renewals: MessageReader<crate::save::RenewArea>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    visuals: Res<EnemyVisuals>,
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
            let id = EncounterId::Added(entry.id);
            for (entity, _) in existing.iter().filter(|(_, found)| **found == id) {
                commands.entity(entity).despawn();
            }
            let definition = enemies.get(entry.enemy).expect("validated encounter enemy");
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
            );
            commands.entity(entity).insert(enemy::RenewedEncounter);
        }
    }
}

pub(super) fn spawn_encounters(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    visuals: Res<EnemyVisuals>,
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
        );
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_placements() -> &'static Placements {
    static PLACEMENTS: std::sync::OnceLock<Placements> = std::sync::OnceLock::new();
    PLACEMENTS.get_or_init(|| {
        let placements: Placements =
            ron::from_str(include_str!("../../../../data/world/catalog.placement.ron"))
                .expect("shipped placement catalog must parse");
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
        content::tests::{variant_enemies, variant_items, variant_placements},
        enemy::tests::test_app_builder,
        experience::{ExperienceNotice, ExperiencePlugin},
        interaction::CorpseLoot,
        inventory::ItemKind,
        player::Player,
        quest::test_journal,
        roach,
    };
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn scene_bounds_reject_invalid_and_duplicate_owners() {
        let mut placements = test_placements().clone();
        let scene = SurfaceScene::SouthBasin;
        for min in [[f32::NAN, 0.0], [1.0, 0.0], [0.0, 2.0]] {
            placements.scene_bounds = vec![SceneBounds {
                scene,
                bounds: Footprint { min, max: [1.0; 2] },
            }];
            let error = placements
                .validate_scene_bounds()
                .expect_err("invalid footprint");
            assert!(error.contains("south_basin"), "{error}");
        }
        let valid = SceneBounds {
            scene,
            bounds: Footprint {
                min: [0.0; 2],
                max: [1.0; 2],
            },
        };
        placements.scene_bounds = vec![valid.clone(), valid];
        let error = placements
            .validate_scene_bounds()
            .expect_err("duplicate owner");
        assert!(
            error.contains("Duplicate") && error.contains("south_basin"),
            "{error}"
        );
        let error = ron::from_str::<SurfaceScene>("missing_scene").expect_err("unknown scene");
        assert!(error.to_string().contains("missing_scene"), "{error}");
    }

    #[test]
    fn cell_coverage_keeps_one_owner_per_placement_across_grid_sizes() {
        use crate::world::{CellManifest, Coverage, PlacementKey};
        let mut placements = test_placements().clone();
        let mut pickup = placements.pickups[0].clone();
        pickup.area = Area::Surface;
        pickup.position = [-10.0, -5.0, -0.5];
        let mut upper = pickup.clone();
        upper.id = ContentId::new("upper");
        upper.position[1] = 50.0;
        let mut remote = pickup.clone();
        remote.id = ContentId::new("remote");
        remote.position = [1000.0, 0.0, 1000.0];
        let mut interior = pickup.clone();
        interior.area = Area::OldRelay;
        interior.id = ContentId::new("interior");
        placements.pickups = vec![
            pickup.clone(),
            upper.clone(),
            remote.clone(),
            interior.clone(),
        ];
        placements.scene_bounds = vec![
            SceneBounds {
                scene: SurfaceScene::Outpost,
                bounds: Footprint {
                    min: [-10.0, -1.0],
                    max: [10.0, 1.0],
                },
            },
            SceneBounds {
                scene: SurfaceScene::SouthBasin,
                bounds: Footprint {
                    min: [-1.0, -1.0],
                    max: [11.0, 11.0],
                },
            },
        ];
        let manifest = CellManifest::new(Area::Surface, &placements);
        let cells = manifest.coverage(10.0).expect("grid");
        let small = manifest.coverage(5.0).expect("smaller grid");
        assert!(cells.keys().eq(small.keys()));
        assert_eq!(
            cells.len(),
            3 + SurfaceScene::VARIANTS.len()
                + placements.guard_posts.len()
                + placements
                    .encounters()
                    .filter(|p| p.area == Area::Surface)
                    .count()
        );
        assert!(!cells.contains_key(&PlacementKey::Pickup(interior.id)));
        for id in [pickup.id, upper.id] {
            assert_eq!(
                cells[&PlacementKey::Pickup(id)],
                Coverage::Cells {
                    min: [-1, -1],
                    max: [-1, -1]
                }
            );
            assert!(small[&PlacementKey::Pickup(id)].needs([-2, -1]));
        }
        assert!(cells[&PlacementKey::Pickup(remote.id)].needs([100, 100]));
        for scene in [SurfaceScene::Outpost, SurfaceScene::SouthBasin] {
            let span = cells[&PlacementKey::Scene(scene)];
            assert!(span.needs([0, 0]) && span.needs([1, 0]));
            assert!(!span.needs([2, 0]));
        }
        for width in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::MIN_POSITIVE] {
            assert!(manifest.coverage(width).is_err());
        }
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
            area: crate::world::Area::Surface,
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
            area: crate::world::Area::Surface,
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
                CorpseLoot::empty(Area::Surface),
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

        world.write_message(crate::save::RenewArea(Area::Surface));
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
