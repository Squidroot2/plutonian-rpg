use crate::{
    ActorRanks, AppearanceChoices, AppearancePiece, AreaId, Areas, BodyBuild, Catalog, ContentId,
    DefenseGroup, EquipmentSlot, GearEntry, GrowthStyle, Items, LoadoutPlan, MarkingStyle, NpcId,
    Pickup, PlutonianAppearance, ShopId, Shops, StackPolicy, SurfaceRole, plan_loadout,
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
};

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
    pub const fn resolved(self, role: NpcRole) -> Self {
        match (self, role) {
            (Self::Unset, NpcRole::Civilian) => Self::Civilian,
            (Self::Unset, NpcRole::Guard) => Self::None,
            (profile, _) => profile,
        }
    }
}

/// A quest fact an NPC catalog entry may record on a confirmed player hit.
///
/// This is a closed set, not a free choice of `QuestAction`: a variant is
/// added only when a hit-triggered journal effect exists for catalogued
/// actors to reuse, so authoring a hit reaction can never expose arbitrary
/// journal mutation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum HitQuestAction {
    /// Attacking the actor fails the keeper quest, as attacking Nemi does.
    AttackedNemi,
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

/// The authored presentation of one NPC, validated into a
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
    attributes: ActorRanks,
    #[serde(default)]
    equipment: Vec<GearEntry>,
    #[serde(default)]
    inventory: Vec<Pickup>,
    #[serde(default)]
    appearance: Appearance,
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

    fn plan_loadout(&self, items: &Items) -> Result<(ActorRanks, LoadoutPlan), String> {
        self.attributes.validate()?;
        let plan = plan_loadout(
            &self.equipment,
            self.attributes.loadout(),
            &self.inventory,
            items,
            "equipment",
            "inventory",
            StackPolicy::AllowUniqueHolder(self.id),
        )?;
        if self.role == NpcRole::Guard
            && plan
                .get(EquipmentSlot::MainHand)
                .and_then(|item| items[item].attack())
                .is_none()
        {
            return Err(
                "field equipment: A guard needs a main-hand melee weapon for combat and corpse loot"
                    .into(),
            );
        }
        Ok((self.attributes, plan))
    }
}

/// Authored NPC profiles loaded from `data/npcs/catalog.npc.ron`.
#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct Npcs(Vec<NpcDefinition>);

impl Catalog for Npcs {
    const PATH: &'static str = "data://npcs/catalog.npc.ron";
    const EXTENSION: &'static str = "npc.ron";
}

impl Npcs {
    pub fn validate(&self, items: &Items) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for npc in &self.0 {
            let key = npc.id.key();
            if !seen.insert(npc.id) {
                return Err(format!("{}: duplicate NPC {key}", Self::PATH));
            }
            if npc.name.trim().is_empty() {
                return Err(format!("{} entry {key}: field name is blank", Self::PATH));
            }
            npc.plan_loadout(items)
                .map_err(|error| format!("{} entry {key}: {error}", Self::PATH))?;
            npc.appearance
                .build()
                .map_err(|error| format!("{} entry {key}: {error}", Self::PATH))?;
            npc.validate_hit_behaviors()
                .map_err(|error| format!("{} entry {key}: {error}", Self::PATH))?;
            // Every uniquely transferable item is guaranteed: exactly
            // one copy starts with its initial holder, so handover or
            // corpse loot can never miss it. (No other NPC may carry
            // it at all; `plan_loadout` rejects those stacks above.)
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
        self.validate_initial_holders(items)?;
        self.validate_hooks()
    }

    fn validate_initial_holders(&self, items: &Items) -> Result<(), String> {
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
        Ok(())
    }

    fn validate_hooks(&self) -> Result<(), String> {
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
    pub fn validate_area_references(&self, areas: &Areas) -> Result<(), String> {
        for npc in &self.0 {
            areas.require(npc.area, &format!("NPC {} field area", npc.id.key()))?;
        }
        Ok(())
    }

    pub fn validate_references(&self, shops: &Shops) -> Result<(), String> {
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

    /// Whether checkpoints keep an NPC record for `id`. Guards persist as
    /// encounters, and identities outside the catalog not at all.
    pub fn persists_in_checkpoint(&self, id: NpcId) -> bool {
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
    pub fn appearance_pieces(&self) -> impl Iterator<Item = (NpcId, AppearancePiece)> {
        self.0.iter().flat_map(|entry| {
            let growth = entry.appearance.growth.map(AppearancePiece::Growth);
            let marking = entry.appearance.marking.map(AppearancePiece::Marking);
            growth
                .into_iter()
                .chain(marking)
                .map(|piece| (entry.id, piece))
        })
    }

    /// The concrete flight profile resolved against `id`'s role.
    pub fn flight(&self, id: NpcId) -> FlightProfile {
        let npc = self.require(id);
        npc.flight.resolved(npc.role)
    }

    /// Whether a confirmed player hit interrupts `id`'s open conversation.
    pub fn interrupts_dialogue(&self, id: NpcId) -> bool {
        self.require(id).interrupt_dialogue
    }

    /// The defending group provoked by a confirmed player hit on `id`, if any.
    pub fn protection(&self, id: NpcId) -> Option<DefenseGroup> {
        self.require(id).protection.map(|group| {
            DefenseGroup::by_id(group).expect("NPC protection groups must be validated during boot")
        })
    }

    /// The closed quest action recorded on a confirmed player hit on `id`, if any.
    pub fn hit_quest_action(&self, id: NpcId) -> Option<HitQuestAction> {
        self.require(id).hit_quest_action
    }

    /// Validate and plan `id`'s authored attributes, gear, and starting inventory.
    pub fn plan_loadout(
        &self,
        id: NpcId,
        items: &Items,
    ) -> Result<(ActorRanks, LoadoutPlan), String> {
        self.0
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| format!("{}: missing NPC {}", Self::PATH, id.key()))?
            .plan_loadout(items)
    }

    pub fn validate_loadout(&self, id: NpcId, items: &Items) -> Result<(), String> {
        self.plan_loadout(id, items).map(|_| ())
    }

    /// Give `id` the test shop `shop`, failing clearly when the fixture
    /// catalog names no such NPC.
    #[cfg(any(test, feature = "test-support"))]
    pub fn assign_test_shop(&mut self, id: NpcId, shop: ShopId) {
        let npc = self
            .0
            .iter_mut()
            .find(|entry| entry.id == id)
            .unwrap_or_else(|| panic!("test shop assignment names unknown NPC {id}"));
        npc.shop = Some(shop);
    }

    /// Give everybody the neutral profile, so no growth or marking is referenced.
    #[cfg(any(test, feature = "test-support"))]
    pub fn clear_appearances(&mut self) {
        for entry in &mut self.0 {
            entry.appearance = Appearance::default();
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn authored_gear(&self, id: NpcId) -> &[GearEntry] {
        &self.require(id).equipment
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn authored_inventory(&self, id: NpcId) -> &[Pickup] {
        &self.require(id).inventory
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_test_loadout(
        &mut self,
        id: NpcId,
        strength: u8,
        marksmanship: u8,
        gear: Vec<GearEntry>,
        inventory: Vec<Pickup>,
    ) {
        let entry = self
            .0
            .iter_mut()
            .find(|entry| entry.id == id)
            .expect("NPC identities are validated against the catalog");
        entry.attributes.set_loadout_ranks(strength, marksmanship);
        entry.equipment = gear;
        entry.inventory = inventory;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn set_test_hit_behaviors(
        &mut self,
        id: NpcId,
        flight: FlightProfile,
        interrupt_dialogue: bool,
        hit_quest_action: Option<HitQuestAction>,
        protection: Option<ContentId>,
    ) {
        let entry = self
            .0
            .iter_mut()
            .find(|entry| entry.id == id)
            .expect("NPC identities are validated against the catalog");
        entry.flight = flight;
        entry.interrupt_dialogue = interrupt_dialogue;
        entry.hit_quest_action = hit_quest_action;
        entry.protection = protection;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AttributeId, ItemKind, OUTPOST_GROUP,
        test_support::{read_shipped, test_items, test_npcs, test_shops},
    };

    fn definition<'a>(npcs: &'a mut Npcs, id: &str) -> &'a mut NpcDefinition {
        let id = NpcId::new(id);
        npcs.0
            .iter_mut()
            .find(|entry| entry.id == id)
            .expect("a shipped NPC")
    }

    #[test]
    fn ordinary_npc_requires_no_rust_registration() {
        let items = test_items();
        let mut npcs = test_npcs();
        let extra = NpcId::new("ordinary_traveler");
        npcs.0.push(NpcDefinition {
            id: extra,
            name: "Ordinary Traveler".to_owned(),
            area: AreaId::NivalisBasin,
            role: NpcRole::Civilian,
            shop: None,
            flight: FlightProfile::Unset,
            interrupt_dialogue: false,
            protection: None,
            hit_quest_action: None,
            attributes: ActorRanks::default(),
            equipment: Vec::new(),
            inventory: Vec::new(),
            appearance: Appearance::default(),
        });
        npcs.validate(items)
            .expect("ordinary NPC validates without Rust registration");
        assert_eq!(npcs.flight(extra), FlightProfile::Civilian);
        assert_eq!(npcs.protection(extra), None);
        assert_eq!(npcs.hit_quest_action(extra), None);
        assert!(npcs.persists_in_checkpoint(extra));
    }

    #[test]
    fn missing_or_mismatched_required_hooks_and_invalid_area_references_fail() {
        let items = test_items();
        let mut missing = test_npcs();
        missing.0.retain(|entry| entry.id != NpcId::Nemi);
        let error = missing
            .validate(items)
            .expect_err("missing required NPC must fail");
        assert!(
            error.contains("nemi") && error.contains("missing NPC"),
            "{error}"
        );

        let mut wrong_role = test_npcs();
        definition(&mut wrong_role, "sella").role = NpcRole::Civilian;
        let error = wrong_role
            .validate(items)
            .expect_err("required NPC with wrong role must fail");
        assert!(
            error.contains("sella") && error.contains("field role"),
            "{error}"
        );

        let mut wrong_area = test_npcs();
        definition(&mut wrong_area, "nemi").area = AreaId::ClaraAbbey;
        let error = wrong_area
            .validate(items)
            .expect_err("required NPC in wrong Area must fail");
        assert!(
            error.contains("nemi") && error.contains("field area"),
            "{error}"
        );

        let mut areas: Areas = read_shipped();
        areas.areas.retain(|area| area.id != AreaId::ClaraAbbey);
        let error = test_npcs()
            .validate_area_references(&areas)
            .expect_err("NPC referencing an undefined Area must fail");
        assert!(
            error.contains("field area") && error.contains("clara_abbey"),
            "{error}"
        );
    }

    #[test]
    fn invalid_npc_loadouts_are_rejected_naming_the_npc() {
        let cases: [(fn(&mut NpcDefinition), &[&str]); 4] = [
            (
                |sella| sella.attributes.set_rank(AttributeId::Strength, 1),
                &["Strength"],
            ),
            (
                |sella| {
                    sella.equipment.push(GearEntry {
                        slot: EquipmentSlot::OffHand,
                        item: ItemKind::Shortsword,
                    });
                },
                &["both hands"],
            ),
            (
                |sella| {
                    sella.equipment.push(GearEntry {
                        slot: EquipmentSlot::Helmet,
                        item: ItemKind::parse("missing_loadout_item").expect("a valid key"),
                    });
                },
                &["field equipment[", "].item", "missing_loadout_item"],
            ),
            (|sella| sella.equipment.clear(), &["main-hand melee weapon"]),
        ];
        for (mutate, expected) in cases {
            let mut npcs = test_npcs();
            mutate(definition(&mut npcs, "sella"));
            let error = npcs
                .validate(test_items())
                .expect_err("an invalid loadout is rejected");
            assert!(error.contains("sella"), "{error}");
            for needle in expected {
                assert!(error.contains(needle), "{needle}: {error}");
            }
        }
    }

    #[test]
    fn invalid_shop_assignments_are_rejected_naming_the_npc_and_field() {
        for (id, shop, expected) in [
            ("ilo", "missing_shop", "missing_shop"),
            ("sella", "tovan", "guards"),
            ("nemi", "tovan", "Nemi"),
            ("ilo", "tovan", "already owned"),
        ] {
            let mut npcs = test_npcs();
            definition(&mut npcs, id).shop = Some(ShopId::new(shop));
            let error = npcs
                .validate_references(test_shops())
                .expect_err("an invalid shop assignment is rejected");
            for needle in [id, "field shop", expected] {
                assert!(error.contains(needle), "{needle}: {error}");
            }
        }
    }

    /// A second uniquely transferable item is configuration, not code:
    /// declaring its initial holder in the item catalog and giving
    /// that NPC the single copy validates, while a missing holder,
    /// an ineligible holder, a missing or doubled copy, and a
    /// non-quest kind all fail. Fixtures mutate the parsed catalog.
    #[test]
    fn a_second_unique_key_configures_in_data_and_conflicts_fail() {
        let vault_key = ItemKind::parse("vault_key").expect("vault key id parses");
        let items = test_items().with_test_unique_item(vault_key, NpcId::Ilo, true);
        items.validate().expect("vault key catalog validates");
        assert_eq!(items[vault_key].initial_holder(), Some(NpcId::Ilo));
        assert!(items[vault_key].is_unique_transferable());

        let give = |npcs: &mut Npcs, holder: NpcId, quantity: u32| {
            npcs.0
                .iter_mut()
                .find(|entry| entry.id == holder)
                .expect("holder is catalogued")
                .inventory
                .push(Pickup {
                    item: vault_key,
                    quantity,
                });
        };

        let mut configured = test_npcs();
        give(&mut configured, NpcId::Ilo, 1);
        configured
            .validate(&items)
            .expect("a second unique key held by its holder validates");
        let carried: u32 = configured
            .plan_loadout(NpcId::Ilo, &items)
            .expect("holder loadout plans")
            .1
            .stacks()
            .iter()
            .filter(|stack| stack.item == vault_key)
            .map(|stack| stack.quantity)
            .sum();
        assert_eq!(carried, 1, "the holder's loadout carries the second key");

        let error = test_npcs()
            .validate(&items)
            .expect_err("the holder must carry the single copy");
        assert!(
            error.contains("vault_key") && error.contains("ilo"),
            "{error}"
        );

        let mut doubled = test_npcs();
        give(&mut doubled, NpcId::Ilo, 2);
        let error = doubled
            .validate(&items)
            .expect_err("a doubled unique key must fail");
        assert!(error.contains("vault_key"), "{error}");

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

        let orphaned = test_items().with_test_unique_item(vault_key, NpcId::new("nobody"), true);
        let error = test_npcs()
            .validate(&orphaned)
            .expect_err("an uncatalogued initial holder must fail");
        assert!(
            error.contains("vault_key") && error.contains("nobody"),
            "{error}"
        );

        for holder in [NpcId::Nemi, NpcId::Orla, NpcId::Sella] {
            let ineligible = test_items().with_test_unique_item(vault_key, holder, true);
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

        let material = test_items().with_test_unique_item(vault_key, NpcId::Ilo, false);
        let error = material
            .validate()
            .expect_err("a transferable item must be a quest item");
        assert!(error.contains("vault_key"), "{error}");
    }

    #[test]
    fn invalid_appearance_profiles_are_rejected() {
        let items = test_items();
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
            let entry = definition(&mut npcs, "sella");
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
    fn an_unlisted_npc_resolves_the_neutral_appearance() {
        let neutral = Npcs(Vec::new()).appearance(NpcId::Sella);
        assert_eq!(neutral, PlutonianAppearance::default());
        assert_eq!(neutral.scale(), 1.0);
        assert!(neutral.choices().tints.is_empty());
    }

    #[test]
    fn declaration_order_does_not_change_who_an_id_names() {
        let items = test_items();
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
                reversed
                    .plan_loadout(id, items)
                    .expect("loadout plans")
                    .1
                    .stacks()
                    .len(),
                npcs.plan_loadout(id, items)
                    .expect("loadout plans")
                    .1
                    .stacks()
                    .len()
            );
        }
    }

    #[test]
    fn invalid_hit_behavior_combinations_are_rejected() {
        let items = test_items();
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
            mutate(definition(&mut npcs, id.key()));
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

        // A valid protection key resolves through the static registry.
        let mut protected = test_npcs();
        definition(&mut protected, "ilo").protection = Some(OUTPOST_GROUP.id);
        protected
            .validate(items)
            .expect("registered protection group validates");
        assert_eq!(protected.protection(NpcId::Ilo), Some(OUTPOST_GROUP));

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
}
