use super::{
    AppearanceChoices, AppearancePiece, Areas, BodyBuild, Catalog, ContentId, GrowthStyle, Items,
    MarkingStyle, PlutonianAppearance, ShopId, Shops, SurfaceRole,
};
use crate::{
    attributes::{AttributeId, AttributeRanks, DEFAULT_RANK, MAX_RANK},
    dialogue::InterruptDialogueOnPlayerHit,
    equipment::{Equipment, EquipmentSlot},
    hostility::DefenseGroup,
    inventory::{Inventory, ItemKind, Pickup},
    npc_flight::FleeState,
    quest::{HitQuestAction, QuestActionOnPlayerHit},
    trading::Merchant,
    world::AreaId,
};
use bevy::prelude::*;
use serde::Deserialize;
use std::{collections::BTreeMap, ops::RangeInclusive};

super::ids::catalog_id!(
    /// A person's identity. Membership comes from the NPC catalog;
    /// the constants here are only the people Rust mechanics single out.
    #[derive(Component)]
    NpcId
);

#[expect(
    non_upper_case_globals,
    reason = "Story hooks are written as PascalCase constants matching the catalog keys."
)]
impl NpcId {
    pub const Sella: Self = Self::new("sella");
    pub const Orren: Self = Self::new("orren");
    pub const Nemi: Self = Self::new("nemi");
    pub const Isera: Self = Self::new("isera");
    pub const Vey: Self = Self::new("vey");
    pub const Tovan: Self = Self::new("tovan");
    pub const Orla: Self = Self::new("orla");
    pub const Auditor: Self = Self::new("auditor");
    pub const Innkeeper: Self = Self::new("innkeeper");
    pub const Ilo: Self = Self::new("ilo");
    #[cfg(any(test, feature = "test-support"))]
    pub const Aumer: Self = Self::new("aumer");
    #[cfg(any(test, feature = "test-support"))]
    pub const Ysolde: Self = Self::new("ysolde");
    #[cfg(any(test, feature = "test-support"))]
    pub const Brannoc: Self = Self::new("brannoc");
    #[cfg(any(test, feature = "test-support"))]
    pub const Cael: Self = Self::new("cael");
    #[cfg(any(test, feature = "test-support"))]
    pub const Maren: Self = Self::new("maren");
    #[cfg(any(test, feature = "test-support"))]
    pub const Hollis: Self = Self::new("hollis");
    #[cfg(any(test, feature = "test-support"))]
    pub const Pim: Self = Self::new("pim");

    /// The traveling caravan's speakers.
    pub const CARAVAN: [Self; 4] = [Self::Isera, Self::Vey, Self::Tovan, Self::Orla];
}

/// How an NPC behaves mechanically.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum NpcRole {
    /// Persists in checkpoints as an NPC record.
    #[default]
    Civilian,
    /// Holds a guard post, which persists it as an encounter instead,
    /// and needs a melee weapon.
    Guard,
}

/// The flight an NPC shows on a confirmed player hit, as authored in
/// the NPC catalog. Home, path and mood stay dynamic state in gameplay;
/// the profile only picks the spawn-time starting configuration.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum FlightProfile {
    /// Omitted in RON: civilians take [`Self::Civilian`] and guards take
    /// [`Self::None`], so a new person needs no flight field to load.
    #[default]
    Unset,
    /// Stands their ground. The guard profile: guards answer through
    /// their post instead, and validation rejects flight for them.
    None,
    /// Flees, then returns home and talks again.
    Civilian,
    /// Flees like a civilian, then refuses dialogue once home.
    Refusing,
}

impl FlightProfile {
    /// The concrete profile an omitted field resolves to for `role`.
    /// Explicit choices resolve to themselves.
    fn resolved(self, role: NpcRole) -> Self {
        match (self, role) {
            (Self::Unset, NpcRole::Civilian) => Self::Civilian,
            (Self::Unset, NpcRole::Guard) => Self::None,
            (profile, _) => profile,
        }
    }
}

/// People Rust mechanics name, so the catalog has to supply each one
/// with the role and Area the mechanic relies on.
const HOOKS: [(NpcId, NpcRole, AreaId, &str); 10] = [
    (
        NpcId::Sella,
        NpcRole::Guard,
        AreaId::NivalisBasin,
        "the combat simulator",
    ),
    (
        NpcId::Orren,
        NpcRole::Guard,
        AreaId::NivalisBasin,
        "the footing drill",
    ),
    (
        NpcId::Nemi,
        NpcRole::Civilian,
        AreaId::NivalisBasin,
        "the beacon keeper",
    ),
    (
        NpcId::Isera,
        NpcRole::Civilian,
        AreaId::NivalisBasin,
        "the caravan",
    ),
    (
        NpcId::Vey,
        NpcRole::Civilian,
        AreaId::NivalisBasin,
        "the caravan",
    ),
    (
        NpcId::Tovan,
        NpcRole::Civilian,
        AreaId::NivalisBasin,
        "the caravan shop",
    ),
    (
        NpcId::Orla,
        NpcRole::Civilian,
        AreaId::NivalisBasin,
        "the caravan",
    ),
    (
        NpcId::Auditor,
        NpcRole::Civilian,
        AreaId::NivalisBasin,
        "the overlook meeting",
    ),
    (
        NpcId::Innkeeper,
        NpcRole::Civilian,
        AreaId::NivalisBasin,
        "the Crossing inn",
    ),
    (
        NpcId::Ilo,
        NpcRole::Civilian,
        AreaId::NivalisBasin,
        "the waystone road",
    ),
];

#[derive(Asset, TypePath, Resource, Clone, Deserialize)]
#[serde(transparent)]
pub struct Npcs(Vec<NpcDefinition>);

impl Catalog for Npcs {
    const PATH: &'static str = "data://npcs/catalog.npc.ron";
    const EXTENSION: &'static str = "npc.ron";
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct NpcDefinition {
    id: NpcId,
    name: String,
    /// The Area this person lives in: where they spawn, speak, flee, and
    /// keep their live record while it is absent.
    #[serde(default)]
    area: AreaId,
    #[serde(default)]
    role: NpcRole,
    /// Optional shop identity from the shop catalog attached to this NPC.
    #[serde(default)]
    shop: Option<ShopId>,
    /// Flight on a confirmed player hit. Omitted, civilians take the
    /// civilian profile and guards none; explicit choices are validated
    /// against the role (see [`Npcs::validate`]).
    #[serde(default)]
    flight: FlightProfile,
    /// Whether a confirmed player hit closes this actor's open conversation.
    #[serde(default)]
    interrupt_dialogue: bool,
    /// The defending group a confirmed player hit provokes, resolved to
    /// its registered [`DefenseGroup`] at spawn. The key is stable content
    /// identity, never a runtime entity.
    #[serde(default)]
    protection: Option<ContentId>,
    /// The supported quest fact a confirmed player hit records, if any.
    #[serde(default)]
    hit_quest_action: Option<HitQuestAction>,
    #[serde(default)]
    attributes: Ranks,
    #[serde(default)]
    equipment: Vec<Gear>,
    #[serde(default)]
    inventory: Vec<Pickup>,
    #[serde(default)]
    appearance: Appearance,
}

/// The components one catalog entry's hit behaviors assemble into.
///
/// This is the one assembly path: initial spawns insert it fresh, and
/// restores ensure the same components around the saved dynamic state
/// (a restored [`FleeState`] keeps its home and behavior, so
/// [`Self::ensure_in_world`] inserts the flee state only when the rebuilt
/// actor has none yet). Absent choices insert nothing.
pub(crate) struct NpcHitBehaviors {
    pub(crate) flee: Option<FleeState>,
    pub(crate) interrupt_dialogue: Option<InterruptDialogueOnPlayerHit>,
    pub(crate) protection: Option<DefenseGroup>,
    pub(crate) hit_quest_action: Option<QuestActionOnPlayerHit>,
}

impl NpcHitBehaviors {
    /// Insert every assembled component into a freshly spawned actor.
    pub(crate) fn insert_into(self, entity: &mut EntityCommands) {
        if let Some(flee) = self.flee {
            entity.insert(flee);
        }
        if let Some(interrupt) = self.interrupt_dialogue {
            entity.insert(interrupt);
        }
        if let Some(protection) = self.protection {
            entity.insert(protection);
        }
        if let Some(quest_action) = self.hit_quest_action {
            entity.insert(quest_action);
        }
    }

    /// Insert every assembled component into a freshly spawned actor
    /// outside the command queue.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn insert_into_world(self, entity: &mut EntityWorldMut) {
        if let Some(flee) = self.flee {
            entity.insert(flee);
        }
        if let Some(interrupt) = self.interrupt_dialogue {
            entity.insert(interrupt);
        }
        if let Some(protection) = self.protection {
            entity.insert(protection);
        }
        if let Some(quest_action) = self.hit_quest_action {
            entity.insert(quest_action);
        }
    }

    /// Make a rebuilt actor's components match the catalog without
    /// overwriting dynamic state: an existing flee state keeps its home
    /// and behavior, and choices the catalog does not make are removed.
    pub(crate) fn ensure_in_world(self, entity: &mut EntityWorldMut) {
        match self.flee {
            Some(flee) => {
                if entity.get::<FleeState>().is_none() {
                    entity.insert(flee);
                }
            }
            None => {
                entity.remove::<FleeState>();
            }
        }
        match self.interrupt_dialogue {
            Some(interrupt) => {
                entity.insert(interrupt);
            }
            None => {
                entity.remove::<InterruptDialogueOnPlayerHit>();
            }
        }
        match self.protection {
            Some(protection) => {
                entity.insert(protection);
            }
            None => {
                entity.remove::<DefenseGroup>();
            }
        }
        match self.hit_quest_action {
            Some(quest_action) => {
                entity.insert(quest_action);
            }
            None => {
                entity.remove::<QuestActionOnPlayerHit>();
            }
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Ranks {
    vitality: u8,
    endurance: u8,
    agility: u8,
    strength: u8,
    marksmanship: u8,
    focus: u8,
}

impl Default for Ranks {
    fn default() -> Self {
        Self {
            vitality: DEFAULT_RANK,
            endurance: DEFAULT_RANK,
            agility: DEFAULT_RANK,
            strength: DEFAULT_RANK,
            marksmanship: DEFAULT_RANK,
            focus: DEFAULT_RANK,
        }
    }
}

impl Ranks {
    pub(crate) fn build(&self) -> Result<AttributeRanks, String> {
        let mut ranks = AttributeRanks::default();
        for (id, rank) in [
            (AttributeId::Vitality, self.vitality),
            (AttributeId::Endurance, self.endurance),
            (AttributeId::Agility, self.agility),
            (AttributeId::Strength, self.strength),
            (AttributeId::Marksmanship, self.marksmanship),
            (AttributeId::Focus, self.focus),
        ] {
            if !(1..=MAX_RANK).contains(&rank) {
                return Err(format!("{id:?} must be in 1..={MAX_RANK}"));
            }
            ranks = ranks.with_rank(id, rank);
        }
        Ok(ranks)
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Gear {
    pub(crate) slot: EquipmentSlot,
    pub(crate) item: ItemKind,
}

/// Build the inventory and worn equipment for one authored loadout:
/// validate every item exists, reject duplicate slots, and equip each
/// piece under the wearer's own Strength and Marksmanship, so an
/// authored item its wearer cannot wield fails catalog validation.
pub(crate) fn build_equipment(
    ranks: &AttributeRanks,
    equipment: &[Gear],
    items: &Items,
) -> Result<(Inventory, Equipment), String> {
    let mut bag = Inventory::default();
    let mut slots = BTreeMap::new();
    for (index, gear) in equipment.iter().enumerate() {
        items
            .require(gear.item)
            .map_err(|error| format!("field equipment[{index}].item: {error}"))?;
        if slots.insert(gear.slot, gear.item).is_some() {
            return Err(format!(
                "field equipment[{index}].slot: Duplicate slot {:?}",
                gear.slot
            ));
        }
    }
    let mut worn = Equipment::default();
    // The main hand precedes the off hand so equip_in enforces two-handed reservations.
    for (slot, item) in slots {
        assert!(
            bag.add(item, 1, items),
            "each authored gear copy is equipped in the same pass"
        );
        worn.equip_in(
            &mut bag,
            slot,
            item,
            ranks.rank(AttributeId::Strength),
            ranks.rank(AttributeId::Marksmanship),
            items,
        )
        .map_err(|reason| format!("field equipment: {item} in {slot:?}: {reason}"))?;
    }
    Ok((bag, worn))
}

/// Bounds on the uniform visual scale a profile may author. The range is
/// deliberately wider than the current roster so retuning a person stays a
/// catalog change, while absurd values still fail validation at boot.
const APPEARANCE_SCALE: RangeInclusive<f32> = 0.5..=2.0;

/// One authored tint of a [`SurfaceRole`] surface, as sRGB channels in
/// `0.0..=1.0`.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SurfaceTint {
    role: SurfaceRole,
    color: [f32; 3],
}

/// The authored presentation of one NPC, validated into an
/// [`PlutonianAppearance`]. An omitted field keeps the neutral default: native
/// scale, the authored body, no growth or marking, and the original materials.
#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Appearance {
    scale: f32,
    growth: Option<GrowthStyle>,
    marking: Option<MarkingStyle>,
    build: BodyBuild,
    tints: Vec<SurfaceTint>,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            scale: 1.0,
            growth: None,
            marking: None,
            build: BodyBuild::default(),
            tints: Vec::new(),
        }
    }
}

impl Appearance {
    fn build(&self) -> Result<PlutonianAppearance, String> {
        let mut tints = BTreeMap::new();
        for tint in &self.tints {
            if tints.insert(tint.role, tint.color).is_some() {
                return Err(format!("duplicate appearance tint for {:?}", tint.role));
            }
        }
        PlutonianAppearance::new(
            AppearanceChoices {
                scale: self.scale,
                build: self.build,
                growth: self.growth,
                marking: self.marking,
                tints,
            },
            APPEARANCE_SCALE,
        )
    }
}

impl NpcDefinition {
    fn validate_hit_behaviors(&self) -> Result<(), String> {
        let flight = self.flight.resolved(self.role);
        if self.role == NpcRole::Guard && flight != FlightProfile::None {
            return Err("field flight: a guard holds their post instead of fleeing".to_owned());
        }
        if self.role == NpcRole::Civilian && flight == FlightProfile::None {
            return Err(
                "field flight: a civilian needs a flight profile (civilian or refusing)".to_owned(),
            );
        }
        if let Some(group) = self.protection
            && DefenseGroup::by_id(group).is_none()
        {
            return Err(format!("field protection: unknown defense group {group}"));
        }
        Ok(())
    }

    fn build(&self, items: &Items) -> Result<(AttributeRanks, Inventory, Equipment), String> {
        let ranks = self.attributes.build()?;
        let (mut bag, equipment) = build_equipment(&ranks, &self.equipment, items)?;
        for (index, &stack) in self.inventory.iter().enumerate() {
            // A uniquely transferable item's single copy is the one
            // ordinary-stack exception: unique quest items otherwise
            // never ride in an authored ordinary stack (placements,
            // backgrounds, loot). Only its initial holder may carry
            // it, and only the single copy.
            items
                .require(stack.item)
                .map_err(|error| format!("field inventory[{index}].item: {error}"))?;
            if let Some(holder) = items[stack.item].initial_holder() {
                if self.id != holder || stack.quantity != 1 {
                    return Err(format!(
                        "field inventory[{index}].item: Only {holder} may carry one {}, not {} x{}",
                        stack.item, self.id, stack.quantity
                    ));
                }
            } else {
                items
                    .validate_stack(stack)
                    .map_err(|error| format!("field inventory[{index}].item: {error}"))?;
            }
            if !bag.add(stack.item, stack.quantity, items) {
                return Err(format!(
                    "field inventory[{index}].quantity: Invalid inventory quantity {} for {}",
                    stack.quantity, stack.item
                ));
            }
        }
        if self.role == NpcRole::Guard
            && equipment
                .get(EquipmentSlot::MainHand)
                .and_then(|item| items[item].attack())
                .is_none()
        {
            return Err(
                "field equipment: A guard needs a main-hand melee weapon for combat and corpse loot"
                    .into(),
            );
        }
        Ok((ranks, bag, equipment))
    }
}

impl Npcs {
    pub(crate) fn validate(&self, items: &Items) -> Result<(), String> {
        let mut seen = std::collections::BTreeSet::new();
        for npc in &self.0 {
            let key = npc.id.key();
            if !seen.insert(npc.id) {
                return Err(format!("{}: duplicate NPC {key}", Self::PATH));
            }
            if npc.name.trim().is_empty() {
                return Err(format!("{} entry {key}: field name is blank", Self::PATH));
            }
            npc.build(items)
                .map_err(|error| format!("{} entry {key}: {error}", Self::PATH))?;
            npc.appearance
                .build()
                .map_err(|error| format!("{} entry {key}: {error}", Self::PATH))?;
            npc.validate_hit_behaviors()
                .map_err(|error| format!("{} entry {key}: {error}", Self::PATH))?;
            // Every uniquely transferable item is guaranteed: exactly
            // one copy starts with its initial holder, so handover or
            // corpse loot can never miss it. (No other NPC may carry
            // it at all; `build` rejects those stacks above.)
            for item in items.ids() {
                let Some(holder) = items[item].initial_holder() else {
                    continue;
                };
                if npc.id != holder {
                    continue;
                }
                let carried = npc
                    .inventory
                    .iter()
                    .filter(|stack| stack.item == item)
                    .map(|stack| stack.quantity)
                    .sum::<u32>();
                if carried != 1 {
                    return Err(format!(
                        "{} entry {key}: {holder} must carry exactly one {item}",
                        Self::PATH
                    ));
                }
            }
        }
        for item in items.ids() {
            if let Some(holder) = items[item].initial_holder() {
                let Some(definition) = self.definition(holder) else {
                    return Err(format!(
                        "{}: item {item} names initial holder {holder}, who is not catalogued",
                        Self::PATH
                    ));
                };
                // Only stationed-speaker spawn paths attach the
                // holder corpse custody a transferable copy needs:
                // Nemi spawns separately with always-empty recorded
                // corpse loot, caravan villagers ride the convoy
                // without CorpseLoot, and guards persist as
                // encounters whose loot resolution would strand or
                // misrecord the copy. A holder configured on any of
                // those paths could never be looted or saved soundly.
                if definition.role != NpcRole::Civilian
                    || holder == NpcId::Nemi
                    || NpcId::CARAVAN.contains(&holder)
                {
                    return Err(format!(
                        "{}: item {item} names initial holder {holder}, who is not spawned as a stationed speaker with corpse custody",
                        Self::PATH
                    ));
                }
            }
        }
        for (id, role, area, hook) in HOOKS {
            let npc = self
                .definition(id)
                .ok_or_else(|| format!("{}: missing NPC {id}, needed by {hook}", Self::PATH))?;
            if npc.role != role {
                return Err(format!(
                    "{} entry {id}: field role must be {role:?} for {hook}",
                    Self::PATH
                ));
            }
            if npc.area != area {
                return Err(format!(
                    "{} entry {id}: field area must be {area:?} for {hook}",
                    Self::PATH
                ));
            }
        }
        Ok(())
    }

    /// Every NPC must live in a defined Area.
    pub(crate) fn validate_area_references(&self, areas: &Areas) -> Result<(), String> {
        for npc in &self.0 {
            areas.require(npc.area, &format!("NPC {} field area", npc.id.key()))?;
        }
        Ok(())
    }

    pub(crate) fn validate_references(&self, shops: &Shops) -> Result<(), String> {
        let mut owners = BTreeMap::new();
        for npc in &self.0 {
            let Some(shop) = npc.shop else {
                continue;
            };
            if !shops.contains(shop) {
                return Err(format!(
                    "{} entry {}: field shop names unknown shop {shop}",
                    Self::PATH,
                    npc.id.key()
                ));
            }
            if npc.role != NpcRole::Civilian || npc.id == NpcId::Nemi {
                let reason = if npc.role != NpcRole::Civilian {
                    "guards"
                } else {
                    "Nemi"
                };
                return Err(format!(
                    "{} entry {}: field shop is not supported for {reason} because their spawn path does not attach a Merchant",
                    Self::PATH,
                    npc.id.key()
                ));
            }
            if let Some(first) = owners.insert(shop, npc.id) {
                return Err(format!(
                    "{} entry {}: field shop {shop} is already owned by {}",
                    Self::PATH,
                    npc.id.key(),
                    first.key()
                ));
            }
        }
        Ok(())
    }

    fn definition(&self, id: NpcId) -> Option<&NpcDefinition> {
        self.0.iter().find(|entry| entry.id == id)
    }

    /// Every authored identity, in catalog order.
    pub fn ids(&self) -> impl Iterator<Item = NpcId> + '_ {
        self.0.iter().map(|entry| entry.id)
    }

    pub fn contains(&self, id: NpcId) -> bool {
        self.definition(id).is_some()
    }

    fn require(&self, id: NpcId) -> &NpcDefinition {
        self.definition(id)
            .expect("NPC identities are validated against the catalog")
    }

    pub fn name(&self, id: NpcId) -> &str {
        &self.require(id).name
    }

    pub fn area(&self, id: NpcId) -> AreaId {
        self.require(id).area
    }

    pub fn role(&self, id: NpcId) -> NpcRole {
        self.require(id).role
    }

    pub fn shop(&self, id: NpcId) -> Option<ShopId> {
        self.definition(id).and_then(|npc| npc.shop)
    }

    pub fn shop_owner(&self, shop: ShopId) -> Option<NpcId> {
        self.0
            .iter()
            .find(|npc| npc.shop == Some(shop))
            .map(|npc| npc.id)
    }

    /// Build the authored [`Merchant`] component for `id`, if this NPC runs a shop.
    pub fn merchant(&self, id: NpcId, shops: &Shops) -> Option<Merchant> {
        self.shop(id).map(|shop| shops.merchant(shop))
    }

    /// Whether checkpoints keep an NPC record for `id`. Guards persist as
    /// encounters, and identities outside the catalog not at all.
    pub(crate) fn persists_in_checkpoint(&self, id: NpcId) -> bool {
        self.definition(id)
            .is_some_and(|npc| npc.role == NpcRole::Civilian)
    }

    /// The validated presentation profile for `id`, or the neutral
    /// profile when the catalog has no entry for them. Profiles are keyed
    /// by [`NpcId`] alone: spawn order, area, and restoration never alter
    /// the result.
    pub fn appearance(&self, id: NpcId) -> PlutonianAppearance {
        self.0
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| {
                entry
                    .appearance
                    .build()
                    .expect("NPC appearances must be validated during boot")
            })
            .unwrap_or_default()
    }

    /// Every growth and marking a profile references, with the person wearing it.
    pub(crate) fn appearance_pieces(&self) -> impl Iterator<Item = (NpcId, AppearancePiece)> {
        self.0.iter().flat_map(|entry| {
            let growth = entry.appearance.growth.map(AppearancePiece::Growth);
            let marking = entry.appearance.marking.map(AppearancePiece::Marking);
            growth
                .into_iter()
                .chain(marking)
                .map(|piece| (entry.id, piece))
        })
    }

    /// Give everybody the neutral profile, so no growth or marking is referenced.
    #[cfg(any(test, feature = "test-support"))]
    pub fn clear_appearances(&mut self) {
        for entry in &mut self.0 {
            entry.appearance = Appearance::default();
        }
    }

    /// Assemble `id`'s authored hit behaviors into gameplay components.
    /// Placement-specific protection resolves here, from the stable group
    /// key the catalog names to the registered [`DefenseGroup`].
    pub(crate) fn hit_behaviors(&self, id: NpcId) -> NpcHitBehaviors {
        let npc = self.require(id);
        NpcHitBehaviors {
            flee: match npc.flight.resolved(npc.role) {
                FlightProfile::None => None,
                FlightProfile::Civilian => Some(FleeState::new(false)),
                FlightProfile::Refusing => Some(FleeState::new(true)),
                FlightProfile::Unset => {
                    unreachable!("resolved flight profiles are concrete")
                }
            },
            interrupt_dialogue: npc
                .interrupt_dialogue
                .then_some(InterruptDialogueOnPlayerHit),
            protection: npc.protection.map(|group| {
                DefenseGroup::by_id(group)
                    .expect("NPC protection groups must be validated during boot")
            }),
            hit_quest_action: npc
                .hit_quest_action
                .map(|action| QuestActionOnPlayerHit(action.quest_action())),
        }
    }

    pub fn loadout(&self, id: NpcId, items: &Items) -> (AttributeRanks, Inventory, Equipment) {
        self.try_loadout(id, items)
            .expect("NPC loadouts must be validated during boot")
    }

    pub(super) fn try_loadout(
        &self,
        id: NpcId,
        items: &Items,
    ) -> Result<(AttributeRanks, Inventory, Equipment), String> {
        self.0
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| format!("{}: missing NPC {}", Self::PATH, id.key()))?
            .build(items)
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn test_npcs() -> Npcs {
    let npcs: Npcs = ron::from_str(include_str!("../../../../data/npcs/catalog.npc.ron"))
        .expect("NPC catalog parses");
    npcs.validate(super::test_items())
        .expect("NPC loadouts validate");
    npcs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn npc_loadouts_validate_minimum_strength_and_two_handed_slots() {
        let items = crate::content::test_items();
        let file = include_str!("../../../../data/npcs/catalog.npc.ron");
        let weak: Npcs = ron::from_str(&file.replacen("strength: 98", "strength: 5", 1))
            .expect("an out-of-range loadout still parses");
        let error = weak
            .validate(items)
            .expect_err("a guard cannot equip above their Strength");
        assert!(error.contains("sella") && error.contains("Strength"));

        let occupied = file.replacen(
            r#"(slot: MainHand, item: "guard_polearm"),"#,
            r#"(slot: MainHand, item: "guard_polearm"), (slot: OffHand, item: "shortsword"),"#,
            1,
        );
        let occupied: Npcs = ron::from_str(&occupied).expect("off-hand entries parse");
        let error = occupied
            .validate(items)
            .expect_err("a polearm reserves the off hand");
        assert!(error.contains("sella") && error.contains("both hands"));

        let unknown = file.replacen(
            r#"(slot: MainHand, item: "guard_polearm")"#,
            r#"(slot: MainHand, item: "missing_loadout_item")"#,
            1,
        );
        let unknown: Npcs = ron::from_str(&unknown).expect("an unknown gear item still parses");
        let error = unknown
            .validate(items)
            .expect_err("an unknown loadout item is rejected");
        assert!(error.contains("sella"), "{error}");
        assert!(error.contains("field equipment["), "{error}");
        assert!(error.contains("].item"), "{error}");
        assert!(error.contains("missing_loadout_item"), "{error}");
    }

    #[test]
    fn only_the_innkeeper_carries_the_guaranteed_cellar_key() {
        let items = crate::content::test_items();
        let npcs = test_npcs();
        for id in [
            NpcId::Sella,
            NpcId::Orren,
            NpcId::Nemi,
            NpcId::Auditor,
            NpcId::Ilo,
        ]
        .into_iter()
        .chain(NpcId::CARAVAN)
        {
            assert_eq!(
                npcs.loadout(id, items).1.count(ItemKind::CellarKey),
                0,
                "{id:?} must not carry the cellar key"
            );
        }
        assert_eq!(
            npcs.loadout(NpcId::Innkeeper, items)
                .1
                .count(ItemKind::CellarKey),
            1,
            "the keeper starts with the single cellar key"
        );

        let mut keyless = test_npcs();
        keyless
            .0
            .iter_mut()
            .find(|entry| entry.id == NpcId::Innkeeper)
            .expect("the innkeeper is catalogued")
            .inventory
            .clear();
        let error = keyless
            .validate(items)
            .expect_err("the keeper's cellar key is guaranteed");
        assert!(error.contains("innkeeper") && error.contains("cellar_key"));
    }

    /// A second uniquely transferable item is configuration, not code:
    /// declaring its initial holder in the item catalog and giving
    /// that NPC the single copy validates, while a missing holder,
    /// an ineligible holder, a missing or doubled copy, and a
    /// non-quest kind all fail. Fixtures mutate the parsed catalog.
    #[test]
    fn a_second_unique_key_configures_in_data_and_conflicts_fail() {
        let vault_key = ItemKind::parse("vault_key").expect("vault key id parses");
        let items = crate::content::test_items().with_test_unique_item(vault_key, NpcId::Ilo, true);
        items.validate().expect("vault key catalog validates");
        assert_eq!(items[vault_key].initial_holder(), Some(NpcId::Ilo));
        assert!(items[vault_key].is_unique_transferable());

        let give = |npcs: &mut Npcs, holder: NpcId, quantity: u32| {
            npcs.0
                .iter_mut()
                .find(|entry| entry.id == holder)
                .expect("holder is catalogued")
                .inventory
                .push(crate::inventory::Pickup {
                    item: vault_key,
                    quantity,
                });
        };

        // The configured happy path: exactly one copy with the holder.
        let mut configured = test_npcs();
        give(&mut configured, NpcId::Ilo, 1);
        configured
            .validate(&items)
            .expect("a second unique key held by its holder validates");
        assert_eq!(
            configured.loadout(NpcId::Ilo, &items).1.count(vault_key),
            1,
            "the holder's loadout carries the second key"
        );

        // The holder carries none.
        let error = test_npcs()
            .validate(&items)
            .expect_err("the holder must carry the single copy");
        assert!(
            error.contains("vault_key") && error.contains("ilo"),
            "{error}"
        );

        // The holder carries two.
        let mut doubled = test_npcs();
        give(&mut doubled, NpcId::Ilo, 2);
        let error = doubled
            .validate(&items)
            .expect_err("a doubled unique key must fail");
        assert!(error.contains("vault_key"), "{error}");

        // Someone else carries it.
        let mut wrong_holder = test_npcs();
        give(&mut wrong_holder, NpcId::Innkeeper, 1);
        give(&mut wrong_holder, NpcId::Ilo, 1);
        let error = wrong_holder
            .validate(&items)
            .expect_err("only the initial holder may carry the key");
        assert!(
            error.contains("vault_key") && error.contains("ilo"),
            "{error}"
        );

        // The named holder is not catalogued.
        let orphaned = crate::content::test_items().with_test_unique_item(
            vault_key,
            NpcId::new("nobody"),
            true,
        );
        let error = test_npcs()
            .validate(&orphaned)
            .expect_err("an uncatalogued initial holder must fail");
        assert!(
            error.contains("vault_key") && error.contains("nobody"),
            "{error}"
        );

        // Holders whose spawn paths have no corpse custody: Nemi's
        // separate keeper spawn, a caravan villager's convoy spawn,
        // and a guard's encounter spawn.
        for holder in [NpcId::Nemi, NpcId::Orla, NpcId::Sella] {
            let ineligible =
                crate::content::test_items().with_test_unique_item(vault_key, holder, true);
            let mut npcs = test_npcs();
            give(&mut npcs, holder, 1);
            let error = npcs
                .validate(&ineligible)
                .expect_err("an ineligible initial holder must fail");
            assert!(
                error.contains("vault_key") && error.contains("stationed speaker"),
                "{holder}: {error}"
            );
        }

        // A transferable item that is not a quest item.
        let material =
            crate::content::test_items().with_test_unique_item(vault_key, NpcId::Ilo, false);
        let error = material
            .validate()
            .expect_err("a transferable item must be a quest item");
        assert!(error.contains("vault_key"), "{error}");
    }

    #[test]
    fn invalid_appearance_profiles_are_rejected() {
        let items = crate::content::test_items();
        // Cases mutate a tint this test inserts into a fixture entry, never
        // the shipped catalog's own tint composition, so retuning a
        // person's authored tint cannot break validation coverage.
        fn colour(appearance: &mut Appearance) -> &mut [f32; 3] {
            &mut appearance
                .tints
                .first_mut()
                .expect("the fixture authors a tint")
                .color
        }
        let cases: Vec<(&str, Box<dyn Fn(&mut Appearance)>)> = vec![
            ("a zero scale", Box::new(|a| a.scale = 0.0)),
            ("a negative scale", Box::new(|a| a.scale = -0.5)),
            ("a NaN scale", Box::new(|a| a.scale = f32::NAN)),
            ("an infinite scale", Box::new(|a| a.scale = f32::INFINITY)),
            (
                "a scale above the supported range",
                Box::new(|a| a.scale = APPEARANCE_SCALE.end() + 1.0),
            ),
            (
                "a scale below the supported range",
                Box::new(|a| a.scale = APPEARANCE_SCALE.start() / 2.0),
            ),
            (
                "a colour channel below zero",
                Box::new(move |a| colour(a)[0] = -0.1),
            ),
            (
                "a colour channel above one",
                Box::new(move |a| colour(a)[1] = 1.1),
            ),
            (
                "a NaN colour channel",
                Box::new(move |a| colour(a)[2] = f32::NAN),
            ),
            (
                "a duplicate tint role",
                Box::new(|a| {
                    a.tints.push(SurfaceTint {
                        role: SurfaceRole::Cloak,
                        color: [0.0, 0.0, 0.0],
                    })
                }),
            ),
        ];
        for (label, mutate) in cases {
            let mut npcs = test_npcs();
            let entry = npcs
                .0
                .iter_mut()
                .find(|entry| entry.id == NpcId::Sella)
                .expect("Sella is catalogued");
            entry.appearance = Appearance {
                growth: None,
                marking: None,
                scale: 1.0,
                build: BodyBuild::default(),
                tints: vec![SurfaceTint {
                    role: SurfaceRole::Cloak,
                    color: [0.2, 0.3, 0.4],
                }],
            };
            mutate(&mut entry.appearance);
            let error = npcs
                .validate(items)
                .expect_err("an invalid profile must be rejected");
            assert!(
                error.contains("sella"),
                "{label} must name the offending NPC: {error}"
            );
        }

        // Unknown keys are broken references, unlike omitted fields which
        // keep the neutral defaults: an unknown role, an unknown
        // build, and an unknown appearance field fail to parse at all.
        for snippet in [
            r#"[(id: "nemi", name: "Nemi", appearance: (tints: [(role: bogus, color: (0.0, 0.0, 0.0))]))]"#,
            r#"[(id: "nemi", name: "Nemi", appearance: (build: bogus))]"#,
            r#"[(id: "nemi", name: "Nemi", appearance: (bogus: 1.0))]"#,
            r#"[(id: "nemi", name: "Nemi", appearance: (growth: Some(bogus)))]"#,
            r#"[(id: "nemi", name: "Nemi", appearance: (marking: Some(bogus)))]"#,
        ] {
            let parsed: Result<Npcs, _> = ron::from_str(snippet);
            assert!(parsed.is_err(), "unknown appearance keys must not parse");
        }
    }

    #[test]
    fn catalog_appearances_resolve_by_id_with_neutral_defaults() {
        let npcs = test_npcs();
        for id in [
            NpcId::Sella,
            NpcId::Orren,
            NpcId::Nemi,
            NpcId::Auditor,
            NpcId::Innkeeper,
            NpcId::Ilo,
        ]
        .into_iter()
        .chain(NpcId::CARAVAN)
        {
            let authored = npcs
                .0
                .iter()
                .find(|entry| entry.id == id)
                .expect("every roster id is catalogued")
                .appearance
                .build()
                .expect("the shipped catalog validates");
            assert_eq!(
                npcs.appearance(id),
                authored,
                "{id:?} resolves its authored profile by id"
            );
        }
        // An omitted appearance is the neutral profile the player wears:
        // native scale and the original materials. Checked against an
        // empty fixture catalog so retuning the shipped entries cannot
        // break the default contract.
        let neutral = Npcs(Vec::new()).appearance(NpcId::Sella);
        assert_eq!(neutral, PlutonianAppearance::default());
        assert_eq!(neutral.scale(), 1.0);
        assert!(neutral.choices().tints.is_empty());
    }

    #[test]
    fn declaration_order_does_not_change_who_an_id_names() {
        let items = crate::content::test_items();
        let npcs = test_npcs();
        let mut reversed = test_npcs();
        reversed.0.reverse();
        reversed.validate(items).expect("order carries no meaning");
        for id in npcs.ids() {
            assert_eq!(reversed.name(id), npcs.name(id));
            assert_eq!(reversed.area(id), npcs.area(id));
            assert_eq!(reversed.role(id), npcs.role(id));
            assert_eq!(reversed.appearance(id), npcs.appearance(id));
            assert_eq!(
                reversed.loadout(id, items).1.entries().count(),
                npcs.loadout(id, items).1.entries().count()
            );
        }
    }

    #[test]
    fn invalid_hit_behavior_combinations_are_rejected() {
        let items = crate::content::test_items();
        let cases: Vec<(&str, NpcId, Box<dyn Fn(&mut NpcDefinition)>, &[&str])> = vec![
            (
                "a guard with civilian flight",
                NpcId::Sella,
                Box::new(|entry| entry.flight = FlightProfile::Civilian),
                &["sella", "flight"],
            ),
            (
                "a guard with refusing flight",
                NpcId::Orren,
                Box::new(|entry| entry.flight = FlightProfile::Refusing),
                &["orren", "flight"],
            ),
            (
                "a civilian with no flight profile",
                NpcId::Ilo,
                Box::new(|entry| entry.flight = FlightProfile::None),
                &["ilo", "flight"],
            ),
            (
                "an unknown protection group",
                NpcId::Ilo,
                Box::new(|entry| {
                    entry.protection = Some(ContentId::new("bogus_group"));
                }),
                &["ilo", "protection", "bogus_group"],
            ),
        ];
        for (label, id, mutate, expected) in cases {
            let mut npcs = test_npcs();
            let entry = npcs
                .0
                .iter_mut()
                .find(|entry| entry.id == id)
                .expect("the fixture NPC is catalogued");
            mutate(entry);
            let error = npcs
                .validate(items)
                .expect_err("an incompatible combination must be rejected");
            for needle in expected {
                assert!(
                    error.contains(needle),
                    "{label} must name {needle}: {error}"
                );
            }
        }

        // Unknown typed choices and duplicate declarations are broken
        // references, so they fail to parse at all, like unknown
        // appearance keys above.
        for snippet in [
            r#"[(id: "ilo", name: "Ilo", flight: bogus)]"#,
            r#"[(id: "ilo", name: "Ilo", hit_quest_action: Some(bogus))]"#,
            r#"[(id: "ilo", name: "Ilo", protection: Some("nivalis_outpost"), protection: Some("nivalis_outpost"))]"#,
        ] {
            let parsed: Result<Npcs, _> = ron::from_str(snippet);
            assert!(
                parsed.is_err(),
                "unknown or duplicate hit behavior declarations must not parse"
            );
        }
    }

    fn catalog_hit_app(npcs: &Npcs, items: &Items) -> (App, Entity, Entity) {
        use crate::{
            combat::{CombatPlugin, CombatSystems},
            dialogue::{Dialogue, interrupt_on_player_hit},
            hostility::HostilityPlugin,
            navigation::{NavigationMeshes, PathQueuePlugin},
            npc_flight::NpcFlightPlugin,
            player::Player,
            quest::{self, test_journal},
            save::LiveAreaRecords,
            test_app::{STEP, base_app, finish_app, spawn_static_floor},
            world::WorldLayout,
        };
        let mut app = base_app(STEP);
        app.add_plugins((
            CombatPlugin,
            HostilityPlugin,
            NpcFlightPlugin,
            PathQueuePlugin,
        ))
        .insert_resource(npcs.clone())
        .insert_resource(Time::<Fixed>::from_duration(STEP))
        .insert_resource(WorldLayout::SmokeArena)
        .init_resource::<NavigationMeshes>()
        .init_resource::<LiveAreaRecords>()
        .insert_resource(test_journal())
        .init_resource::<Dialogue>()
        .add_systems(
            Update,
            (interrupt_on_player_hit, quest::react_to_player_hits).in_set(CombatSystems::React),
        );
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_translation(-Vec3::Z)))
            .id();
        spawn_static_floor(&mut app);
        let target = spawn_catalog_hit_target(app.world_mut(), npcs, items);
        finish_app(&mut app, 1);
        (app, player, target)
    }

    fn spawn_catalog_hit_target(world: &mut World, npcs: &Npcs, items: &Items) -> Entity {
        let mut commands = world.commands();
        let target = crate::crossing::spawn_stationed_speaker(
            &mut commands,
            npcs,
            items,
            crate::content::test_shops(),
            &Handle::default(),
            NpcId::Ilo,
            Vec3::ZERO,
            Vec3::Z,
            &crate::quest::QuestJournal::default(),
        );
        world.flush();
        target
    }

    #[test]
    fn catalog_hit_behaviors_fire_only_as_configured() {
        use crate::guard::OUTPOST_GROUP;
        let items = crate::content::test_items();
        // (label, flight, interrupt dialogue, quest credit, protection):
        // each row is the shipped Ilo combination or a recombination of
        // it a catalog author could write in RON alone.
        let cases = [
            ("shipped", FlightProfile::Civilian, true, false, false),
            ("recombined", FlightProfile::Refusing, true, true, true),
            ("flight only", FlightProfile::Civilian, false, false, false),
        ];
        for (label, flight, interrupt, quest, protection) in cases {
            let mut npcs = test_npcs();
            let entry = npcs
                .0
                .iter_mut()
                .find(|entry| entry.id == NpcId::Ilo)
                .expect("Ilo is catalogued");
            entry.flight = flight;
            entry.interrupt_dialogue = interrupt;
            entry.hit_quest_action = quest.then_some(HitQuestAction::AttackedNemi);
            entry.protection = protection.then_some(ContentId::new(OUTPOST_GROUP.id.as_str()));
            npcs.validate(items)
                .expect("the fixture combination must validate");
            let (mut app, player, target) = catalog_hit_app(&npcs, items);
            assert_catalog_hit(
                &mut app, player, target, label, interrupt, quest, protection,
            );

            let wait_for_motion = |world: &mut World| {
                world
                    .get::<Transform>(target)
                    .expect("Ilo pose")
                    .translation
                    .xz()
                    .length()
                    > 0.1
            };
            crate::test_app::step_until(&mut app, 60, wait_for_motion);

            let world = app.world_mut();
            let saved_flight = world
                .get::<FleeState>(target)
                .expect("Ilo flight")
                .snapshot();
            crate::save::capture_area_records(world, AreaId::NivalisBasin);
            assert!(world.despawn(target));
            let rebuilt = spawn_catalog_hit_target(world, &npcs, items);
            // Exercise a rebuild that relies on restore to supply every hit component.
            world.entity_mut(rebuilt).remove::<(
                FleeState,
                InterruptDialogueOnPlayerHit,
                DefenseGroup,
                QuestActionOnPlayerHit,
            )>();
            crate::save::restore_area_records(
                world,
                AreaId::NivalisBasin,
                crate::save::LiveRestoreMode::Reentry,
            );
            assert_eq!(
                world
                    .get::<FleeState>(rebuilt)
                    .expect("restored Ilo flight")
                    .snapshot(),
                saved_flight,
                "{label}: Area re-entry must preserve flight in progress"
            );

            // Clear the first hit's effects so the second hit must produce them again.
            world.insert_resource(crate::quest::test_journal());
            world.insert_resource(crate::hostility::Hostility::default());
            world.insert_resource(crate::dialogue::Dialogue::default());
            assert_catalog_hit(
                &mut app, player, rebuilt, label, interrupt, quest, protection,
            );
        }
    }

    fn assert_catalog_hit(
        app: &mut App,
        player: Entity,
        target: Entity,
        label: &str,
        interrupt: bool,
        quest: bool,
        protection: bool,
    ) {
        use crate::{
            combat::Hit,
            dialogue::{Dialogue, Speaker, test_catalog},
            guard::OUTPOST_GROUP,
            hostility::Hostility,
            quest::{QuestAction, QuestJournal},
        };
        let catalog = test_catalog();
        let profile = catalog
            .profile(NpcId::Nemi)
            .expect("the shipped Nemi profile");
        let talker = Speaker::new(NpcId::Ilo, AreaId::NivalisBasin, 0.35);
        app.world_mut()
            .resource_mut::<Dialogue>()
            .start(target, &talker, profile, None);
        app.world_mut().write_message(Hit {
            source: player,
            target,
            damage: 1,
            contact: None,
        });
        app.update();
        assert!(
            !app.world()
                .get::<FleeState>(target)
                .expect("Ilo flee state")
                .can_talk(),
            "{label}: the configured flight must fire"
        );
        assert_eq!(
            app.world().resource::<Dialogue>().is_closing(),
            interrupt,
            "{label}: dialogue interruption mismatch"
        );
        assert_eq!(
            app.world()
                .resource::<QuestJournal>()
                .has_occurred(QuestAction::AttackedNemi),
            quest,
            "{label}: quest credit mismatch"
        );
        assert_eq!(
            app.world()
                .resource::<Hostility>()
                .is_hostile(OUTPOST_GROUP),
            protection,
            "{label}: protection alarm mismatch"
        );
    }
}
