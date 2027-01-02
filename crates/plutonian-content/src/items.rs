use crate::{
    Catalog, ContentId, EquipmentSlot, Handedness, MAX_RANK, MealEffects, NpcId, Pickup, Powers,
    StatusRecipient, StatusTriggerEvent, Statuses, WeaponKind, is_model_path, positive,
};
use serde::Deserialize;
use std::{collections::BTreeMap, fmt, ops::Index};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(transparent)]
pub struct ItemKind(ContentId);

#[expect(
    non_upper_case_globals,
    reason = "Item kinds are written as PascalCase constants matching the catalog content ids."
)]
impl ItemKind {
    pub const Battery: Self = Self(ContentId::new("battery"));
    pub const Scrap: Self = Self(ContentId::new("scrap"));
    pub const MethanePouch: Self = Self(ContentId::new("methane_pouch"));
    pub const BeaconCore: Self = Self(ContentId::new("beacon_core"));
    pub const CellarKey: Self = Self(ContentId::new("cellar_key"));
    pub const IlosLantern: Self = Self(ContentId::new("ilos_lantern"));
    pub const FieldArmor: Self = Self(ContentId::new("field_armor"));
    pub const ReinforcedArmor: Self = Self(ContentId::new("reinforced_armor"));
    pub const FieldHelmet: Self = Self(ContentId::new("field_helmet"));
    pub const ReinforcedHelmet: Self = Self(ContentId::new("reinforced_helmet"));
    pub const FieldSpear: Self = Self(ContentId::new("field_spear"));
    pub const Trident: Self = Self(ContentId::new("trident"));
    pub const MethaneMusket: Self = Self(ContentId::new("methane_musket"));
    pub const ScatterPistol: Self = Self(ContentId::new("scatter_pistol"));
    pub const LargeBoulder: Self = Self(ContentId::new("large_boulder"));
    pub const BraisedWorm: Self = Self(ContentId::new("braised_worm"));
    pub const WormMeat: Self = Self(ContentId::new("worm_meat"));
    pub const CentiwormChitin: Self = Self(ContentId::new("centiworm_chitin"));
    pub const GulletMembrane: Self = Self(ContentId::new("gullet_membrane"));
    pub const FrostPuffEye: Self = Self(ContentId::new("frost_puff_eye"));
    pub const RoachMeat: Self = Self(ContentId::new("roach_meat"));
    pub const Shortsword: Self = Self(ContentId::new("shortsword"));
    pub const Mycelium: Self = Self(ContentId::new("mycelium"));
    pub const Tuber: Self = Self(ContentId::new("tuber"));
    pub const MethaneIce: Self = Self(ContentId::new("methane_ice"));
    pub const CarapaceShield: Self = Self(ContentId::new("carapace_shield"));
    pub const HushcapStaff: Self = Self(ContentId::new("hushcap_staff"));
    pub const HealManual: Self = Self(ContentId::new("heal_manual"));
    pub const CrystalBoltManual: Self = Self(ContentId::new("crystal_bolt_manual"));
    pub const HealingPotion: Self = Self(ContentId::new("healing_potion"));
    pub const MethaneBomb: Self = Self(ContentId::new("methane_bomb"));
    pub const FrostBomb: Self = Self(ContentId::new("frost_bomb"));
    pub const JawTrap: Self = Self(ContentId::new("jaw_trap"));
    pub const MethaneTripMine: Self = Self(ContentId::new("methane_trip_mine"));
    pub const TholinResin: Self = Self(ContentId::new("tholin_resin"));
    pub const FrostCrystal: Self = Self(ContentId::new("frost_crystal"));
    pub const BasaltCord: Self = Self(ContentId::new("basalt_cord"));

    const REQUIRED: [Self; 33] = [
        Self::Battery,
        Self::Scrap,
        Self::MethanePouch,
        Self::BeaconCore,
        Self::CellarKey,
        Self::IlosLantern,
        Self::FieldArmor,
        Self::ReinforcedArmor,
        Self::FieldHelmet,
        Self::ReinforcedHelmet,
        Self::FieldSpear,
        Self::Trident,
        Self::MethaneMusket,
        Self::ScatterPistol,
        Self::LargeBoulder,
        Self::WormMeat,
        Self::RoachMeat,
        Self::Shortsword,
        Self::Mycelium,
        Self::Tuber,
        Self::MethaneIce,
        Self::CarapaceShield,
        Self::HushcapStaff,
        Self::HealManual,
        Self::CrystalBoltManual,
        Self::HealingPotion,
        Self::MethaneBomb,
        Self::FrostBomb,
        Self::JawTrap,
        Self::MethaneTripMine,
        Self::TholinResin,
        Self::FrostCrystal,
        Self::BasaltCord,
    ];

    pub fn parse(value: &str) -> Result<Self, String> {
        ContentId::parse(value).map(Self)
    }

    pub fn id(self) -> ContentId {
        self.0
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Singular quest items exist at most once in any one inventory and
    /// can neither be dropped or sold, nor left as ordinary loot stacks.
    /// Chest storage still counts as carrying the copy.
    pub const fn is_unique_quest_item(self) -> bool {
        matches!(self, Self::BeaconCore | Self::CellarKey | Self::IlosLantern)
    }
}

impl fmt::Display for ItemKind {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(output)
    }
}

/// Authored item definitions loaded from `data://items/catalog.item.ron`.
#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone)]
pub struct Items {
    ordered: Vec<ItemKind>,
    definitions: BTreeMap<ItemKind, ItemDefinition>,
}

impl<'de> Deserialize<'de> for Items {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error as _;
        let entries = Vec::<ItemDefinition>::deserialize(deserializer)?;
        let mut definitions = BTreeMap::new();
        let mut ordered = Vec::with_capacity(entries.len());
        for entry in entries {
            let id = entry.id;
            if definitions.insert(id, entry).is_some() {
                return Err(D::Error::custom(format!("Duplicate item ID {id}")));
            }
            ordered.push(id);
        }
        Ok(Self {
            ordered,
            definitions,
        })
    }
}

impl Catalog for Items {
    const PATH: &'static str = "data://items/catalog.item.ron";
    const EXTENSION: &'static str = "item.ron";
}

impl Index<ItemKind> for Items {
    type Output = ItemDefinition;
    fn index(&self, id: ItemKind) -> &ItemDefinition {
        self.definitions
            .get(&id)
            .expect("item ID must come from a validated catalog or checkpoint")
    }
}

impl Items {
    pub fn ids(&self) -> impl Iterator<Item = ItemKind> + '_ {
        self.ordered.iter().copied()
    }

    pub fn gear_ids(&self) -> impl Iterator<Item = ItemKind> + '_ {
        self.ids().filter(|&id| self[id].gear().is_some())
    }

    pub fn require(&self, id: ItemKind) -> Result<(), String> {
        self.definitions
            .contains_key(&id)
            .then_some(())
            .ok_or_else(|| format!("Missing item definition {id}"))
    }

    pub fn validate_stack(&self, stack: Pickup) -> Result<(), String> {
        self.require(stack.item)?;
        if stack.quantity == 0
            || stack.item.is_unique_quest_item()
            || self[stack.item].is_unique_transferable()
        {
            return Err(format!("Invalid ordinary item stack {}", stack.item));
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        for id in ItemKind::REQUIRED {
            self.require(id)?;
        }
        for id in self.ids() {
            self[id]
                .validate()
                .map_err(|error| format!("entry {id}: {error}"))?;
        }
        Ok(())
    }

    /// A copy of this catalog with one more uniquely transferable
    /// item configured by cloning the cellar key's definition
    /// under a new id and holder. Test fixtures mutate the parsed
    /// catalog through this helper instead of editing catalog text.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_test_unique_item(&self, id: ItemKind, holder: NpcId, quest_item: bool) -> Self {
        let mut items = self.clone();
        let mut definition = items.definitions[&ItemKind::CellarKey].clone();
        definition.id = id;
        definition.initial_holder = Some(holder);
        if !quest_item {
            definition.kind = ItemType::Material;
        }
        items.ordered.push(id);
        items.definitions.insert(id, definition);
        items
    }

    /// A copy of this catalog with one armor piece's Strength requirement
    /// replaced, for fixtures that rebalance gear under an existing save.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_test_minimum_strength(&self, id: ItemKind, strength: u8) -> Self {
        let mut items = self.clone();
        let Some(ItemType::Armor {
            minimum_strength, ..
        }) = items.definitions.get_mut(&id).map(|entry| &mut entry.kind)
        else {
            panic!("{id} is not armor");
        };
        *minimum_strength = strength;
        items
    }

    /// A copy of this catalog with one ranged weapon's Marksmanship requirement
    /// replaced, for fixtures that gate ranged gear above rank 1.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_test_minimum_marksmanship(&self, id: ItemKind, marksmanship: u8) -> Self {
        let mut items = self.clone();
        let Some(ItemType::Weapon {
            ranged: Some(details),
            ..
        }) = items.definitions.get_mut(&id).map(|entry| &mut entry.kind)
        else {
            panic!("{id} is not a ranged weapon");
        };
        details.minimum_marksmanship = marksmanship;
        items
    }

    /// A copy of this catalog with `id` priced for trade fixtures.
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_test_base_value(&self, id: ItemKind, base_value: u32) -> Self {
        let mut items = self.clone();
        items
            .definitions
            .get_mut(&id)
            .expect("fixture item is catalogued")
            .base_value = Some(base_value);
        items
    }

    pub fn validate_powers(&self, powers: &Powers) -> Result<(), String> {
        for item in self.ids() {
            if let Some(power) = self[item].taught_power() {
                powers
                    .get(power)
                    .map_err(|error| format!("Manual {item} field kind.power: {error}"))?;
            }
        }
        Ok(())
    }

    pub fn validate_statuses(&self, statuses: &Statuses) -> Result<(), String> {
        for item in self.ids() {
            let Some(status_id) = self[item]
                .consumable_effect()
                .and_then(|effect| effect.on_hit_status())
            else {
                continue;
            };
            let Some(definition) = statuses.get(status_id) else {
                return Err(format!(
                    "Consumable {item} references unknown status {status_id}"
                ));
            };
            if definition.trigger != StatusTriggerEvent::ConfirmedConsumableHit {
                return Err(format!(
                    "Consumable {item} status {status_id} must trigger on ConfirmedConsumableHit"
                ));
            }
            if definition.recipient != StatusRecipient::TargetActor {
                return Err(format!(
                    "Consumable {item} status {status_id} must target TargetActor"
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDefinition {
    id: ItemKind,
    name: String,
    description: String,
    weight_hg: u64,
    pub pickup_model: String,
    #[serde(default)]
    outcrop_model: Option<String>,
    pickup_size_m: [f32; 3],
    #[serde(default)]
    base_value: Option<u32>,
    /// The NPC who starts holding this item's single copy, when the
    /// game transfers it to the player exactly once (cellar key):
    /// a uniquely transferable quest item. `None` for every other item.
    #[serde(default)]
    initial_holder: Option<NpcId>,
    kind: ItemType,
}

#[derive(Clone, Copy, Debug)]
pub struct GearDefinition {
    pub slot: EquipmentSlot,
    pub defense: u16,
    pub minimum_strength: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponStats {
    pub damage: u16,
    pub reach_m: f32,
    pub contact_radius_m: f32,
}

/// Melee gating and contact stats for a close-combat weapon form.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct MeleeDetails {
    minimum_strength: u8,
    stats: WeaponStats,
}

/// Catalog stats for one ranged shot: damage and pellets per trigger pull,
/// the Agility-scaled reload, projectile flight, and spreads in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangedStats {
    pub damage: u16,
    pub pellets: u8,
    pub reload_s: f32,
    pub speed_mps: f32,
    pub travel_m: f32,
    pub hip_spread_deg: f32,
    pub aimed_spread_deg: f32,
}

/// Equip gating and firing stats for a ranged weapon form.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangedDetails {
    pub minimum_marksmanship: u8,
    pub stats: RangedStats,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
enum ItemType {
    Material,
    Bulky,
    QuestItem,
    Food {
        effects: MealEffects,
    },
    Manual {
        power: ContentId,
    },
    Consumable {
        effect: ConsumableEffect,
        duration_s: f32,
    },
    Armor {
        slot: ArmorSlot,
        defense: u16,
        minimum_strength: u8,
        worn_model: String,
    },
    Weapon {
        profile: WeaponKind,
        worn_model: String,
        melee: Option<MeleeDetails>,
        ranged: Option<RangedDetails>,
    },
}

#[derive(Clone, Copy, Deserialize)]
enum ArmorSlot {
    Body,
    Helmet,
    OffHand,
}

/// What a consumable does when it is spent.
/// Later consumables arrive as new variants here and new catalog entries,
/// never as a second item system.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ConsumableEffect {
    Heal {
        strength: u16,
    },
    ThrownBomb {
        damage: u16,
        blast_radius_m: f32,
        self_damage: u16,
        #[serde(default)]
        on_hit_status: Option<ContentId>,
    },
    /// A floor fixture armed in front of the player,
    /// spent by the first hostile enemy inside `trigger_radius_m`.
    PlacedTrap {
        damage: u16,
        trigger_radius_m: f32,
        /// Strikes every hostile enemy in this radius,
        /// or only the triggering enemy when absent.
        #[serde(default)]
        blast_radius_m: Option<f32>,
        #[serde(default)]
        on_hit_status: Option<ContentId>,
    },
}

impl ConsumableEffect {
    /// The status each confirmed hit from this consumable grants its target.
    pub fn on_hit_status(self) -> Option<ContentId> {
        match self {
            Self::Heal { .. } => None,
            Self::ThrownBomb { on_hit_status, .. } | Self::PlacedTrap { on_hit_status, .. } => {
                on_hit_status
            }
        }
    }
}

impl ItemDefinition {
    pub fn is_quest_item(&self) -> bool {
        matches!(self.kind, ItemType::QuestItem)
    }

    /// The NPC holding this unique item's only copy at run start, when
    /// gameplay transfers it to the player exactly once. The NPC
    /// catalog must give that holder exactly that copy
    /// (see `Npcs::validate`); custody rules in the save layer keep
    /// the one copy accounted for from there.
    pub fn initial_holder(&self) -> Option<NpcId> {
        self.initial_holder
    }

    /// Whether gameplay can transfer this item's single copy from
    /// its [`Self::initial_holder`] to the player exactly once.
    pub fn is_unique_transferable(&self) -> bool {
        self.initial_holder.is_some()
    }

    pub fn stacks(&self) -> bool {
        match self.kind {
            ItemType::Material
            | ItemType::Food { .. }
            | ItemType::Bulky
            | ItemType::Consumable { .. } => true,
            ItemType::QuestItem
            | ItemType::Manual { .. }
            | ItemType::Armor { .. }
            | ItemType::Weapon { .. } => false,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn description(&self) -> &str {
        &self.description
    }
    pub fn weight_hg(&self) -> u64 {
        self.weight_hg
    }

    pub fn stack_weight_hg(&self, quantity: u32) -> u64 {
        self.weight_hg.saturating_mul(u64::from(quantity))
    }
    /// Base scrip value for tradable items, or `None` when not tradable.
    pub fn base_value(&self) -> Option<u32> {
        self.base_value
    }
    pub fn pickup_size_m(&self) -> [f32; 3] {
        self.pickup_size_m
    }

    /// World outcrop model displayed for renewing authored placements of this item.
    pub fn outcrop_model(&self) -> Option<&str> {
        self.outcrop_model.as_deref()
    }

    pub fn worn_model(&self) -> Option<&str> {
        match &self.kind {
            ItemType::Armor { worn_model, .. } | ItemType::Weapon { worn_model, .. } => {
                Some(worn_model)
            }
            _ => None,
        }
    }

    pub fn weapon(&self) -> Option<WeaponKind> {
        match self.kind {
            ItemType::Weapon { profile, .. } => Some(profile),
            _ => None,
        }
    }

    pub fn taught_power(&self) -> Option<ContentId> {
        match self.kind {
            ItemType::Manual { power } => Some(power),
            _ => None,
        }
    }

    pub fn food_effects(&self) -> Option<MealEffects> {
        match self.kind {
            ItemType::Food { effects } => Some(effects),
            _ => None,
        }
    }

    /// The consumable effect when this item is spent from an equipped stack.
    pub fn consumable_effect(&self) -> Option<ConsumableEffect> {
        match self.kind {
            ItemType::Consumable { effect, .. } => Some(effect),
            _ => None,
        }
    }

    /// Seconds to use this consumable, before Agility weapon-speed scaling.
    pub fn use_duration_s(&self) -> Option<f32> {
        match self.kind {
            ItemType::Consumable { duration_s, .. } => Some(duration_s),
            _ => None,
        }
    }

    pub fn attack(&self) -> Option<(WeaponKind, WeaponStats)> {
        match self.kind {
            ItemType::Weapon {
                profile,
                melee: Some(ref form),
                ..
            } => Some((profile, form.stats)),
            _ => None,
        }
    }

    /// Ranged gating and firing stats when this item is a ranged weapon.
    pub fn ranged(&self) -> Option<(WeaponKind, RangedDetails)> {
        match self.kind {
            ItemType::Weapon {
                profile,
                ranged: Some(details),
                ..
            } => Some((profile, details)),
            _ => None,
        }
    }

    pub fn gear(&self) -> Option<GearDefinition> {
        let (slot, defense, minimum_strength) = match self.kind {
            ItemType::Material
            | ItemType::Bulky
            | ItemType::QuestItem
            | ItemType::Food { .. }
            | ItemType::Manual { .. }
            | ItemType::Consumable { .. } => return None,
            ItemType::Armor {
                slot,
                defense,
                minimum_strength,
                ..
            } => {
                let slot = match slot {
                    ArmorSlot::Body => EquipmentSlot::Body,
                    ArmorSlot::Helmet => EquipmentSlot::Helmet,
                    ArmorSlot::OffHand => EquipmentSlot::OffHand,
                };
                (slot, defense, minimum_strength)
            }
            ItemType::Weapon {
                melee: Some(ref form),
                ..
            } => (EquipmentSlot::MainHand, 0, form.minimum_strength),
            // Ranged-only weapons carry no Strength gate; their Marksmanship
            // gate lives beside this definition in `meets_requirements`.
            ItemType::Weapon { .. } => (EquipmentSlot::MainHand, 0, 1),
        };
        Some(GearDefinition {
            slot,
            defense,
            minimum_strength,
        })
    }

    /// Whether holding this in the main hand leaves no room for an off-hand item.
    pub fn reserves_off_hand(&self) -> bool {
        self.weapon()
            .is_some_and(|weapon| weapon.handedness() == Handedness::TwoHanded)
    }

    pub fn fits_slot(&self, slot: EquipmentSlot) -> bool {
        self.gear().is_some_and(|gear| gear.slot == slot)
            || (slot == EquipmentSlot::OffHand
                && self
                    .weapon()
                    .is_some_and(|weapon| weapon.handedness() == Handedness::OneHanded))
    }

    pub fn meets_strength(&self, strength: u8) -> bool {
        self.gear()
            .is_some_and(|gear| strength >= gear.minimum_strength)
    }

    /// Minimum Marksmanship for ranged weapons; armor and melee return `None`.
    pub fn ranged_minimum(&self) -> Option<u8> {
        self.ranged()
            .map(|(_, details)| details.minimum_marksmanship)
    }

    /// Equip gating across both attributes: Strength for melee and armor,
    /// Marksmanship for ranged weapons.
    pub fn meets_requirements(&self, strength: u8, marksmanship: u8) -> bool {
        self.meets_strength(strength)
            && self
                .ranged_minimum()
                .is_none_or(|minimum| marksmanship >= minimum)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if self.name.trim().is_empty() || self.description.trim().is_empty() {
            return Err("Name and description are required");
        }
        if !is_model_path(&self.pickup_model)
            || self
                .outcrop_model()
                .is_some_and(|path| !is_model_path(path))
            || self.worn_model().is_some_and(|path| !is_model_path(path))
        {
            return Err("Model paths must be GLBs relative to assets/models");
        }
        if !self.pickup_size_m.into_iter().all(positive) {
            return Err("Pickup dimensions must be finite and positive");
        }
        if self
            .gear()
            .is_some_and(|gear| !(1..=MAX_RANK).contains(&gear.minimum_strength))
        {
            return Err("Minimum Strength is outside the supported rank range");
        }
        if let Some((_, stats)) = self.attack()
            && (stats.damage == 0 || !positive(stats.reach_m) || !positive(stats.contact_radius_m))
        {
            return Err("Weapon damage, reach, and contact radius must be positive");
        }
        if let Some((profile, details)) = self.ranged() {
            let stats = details.stats;
            let form_matches = matches!(
                (profile, self.attack().is_some()),
                (WeaponKind::Musket, false) | (WeaponKind::Pistol, false)
            );
            if !form_matches
                || !(1..=MAX_RANK).contains(&details.minimum_marksmanship)
                || stats.damage == 0
                || stats.pellets == 0
                || !positive(stats.reload_s)
                || !positive(stats.speed_mps)
                || !positive(stats.travel_m)
                || !stats.hip_spread_deg.is_finite()
                || !stats.aimed_spread_deg.is_finite()
                || stats.hip_spread_deg < 0.0
                || stats.aimed_spread_deg < 0.0
            {
                return Err(
                    "Ranged weapons need a musket or pistol profile with a valid minimum, damage, pellets, reload, flight, and spreads",
                );
            }
        }
        if (self.id.is_unique_quest_item() || self.is_unique_transferable())
            && !matches!(self.kind, ItemType::QuestItem)
        {
            return Err("A unique quest item must be a quest item");
        }
        if let Some(effects) = self.food_effects()
            && !effects.is_valid()
        {
            return Err("Food needs at least one positive, finite pool bonus");
        }
        match self.consumable_effect() {
            Some(ConsumableEffect::Heal { strength: 0 }) => {
                return Err("Consumable heal strength must be positive");
            }
            Some(ConsumableEffect::ThrownBomb {
                damage,
                blast_radius_m,
                self_damage,
                ..
            }) if damage == 0
                || !positive(blast_radius_m)
                || self_damage == 0
                || self_damage > damage =>
            {
                return Err(
                    "Thrown bomb requires positive damage, positive blast radius, and modest self-damage within damage",
                );
            }
            Some(ConsumableEffect::PlacedTrap {
                damage,
                trigger_radius_m,
                blast_radius_m,
                ..
            }) if damage == 0
                || !positive(trigger_radius_m)
                || blast_radius_m
                    .is_some_and(|blast_m| !positive(blast_m) || blast_m < trigger_radius_m) =>
            {
                return Err(
                    "Placed trap requires positive damage, a positive trigger radius, and any blast to cover the trigger radius",
                );
            }
            _ => {}
        }
        if let Some(duration_s) = self.use_duration_s()
            && !positive(duration_s)
        {
            return Err("Consumable use duration must be positive");
        }
        if self.base_value == Some(0) {
            return Err("Tradable items must have a positive base value");
        }
        if self.is_quest_item() && self.base_value.is_some() {
            return Err("Quest items cannot have a base value");
        }
        if self.weapon().is_some() && self.attack().is_none() && self.ranged().is_none() {
            return Err("Weapons need exactly one melee or ranged form");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{RELAY_PIKE, test_items, test_powers};

    #[test]
    fn invalid_item_definitions_are_rejected_naming_the_entry() {
        let duplicated = format!("[{RELAY_PIKE}{RELAY_PIKE}]");
        let Err(error) = ron::from_str::<Items>(&duplicated) else {
            panic!("duplicate item IDs must be rejected");
        };
        assert!(error.to_string().contains("Duplicate item ID relay_pike"));

        let cases: [(ItemKind, fn(&mut ItemDefinition)); 8] = [
            (ItemKind::Scrap, |item| item.base_value = Some(0)),
            (ItemKind::BeaconCore, |item| item.base_value = Some(1)),
            (ItemKind::Trident, |item| {
                let ItemType::Weapon {
                    melee: Some(form), ..
                } = &mut item.kind
                else {
                    panic!("the trident is a melee weapon");
                };
                form.stats.reach_m = -1.0;
            }),
            (ItemKind::HealingPotion, |item| {
                item.kind = ItemType::Consumable {
                    effect: ConsumableEffect::Heal { strength: 0 },
                    duration_s: 1.0,
                };
            }),
            (ItemKind::HealingPotion, |item| {
                item.kind = ItemType::Consumable {
                    effect: ConsumableEffect::Heal { strength: 1 },
                    duration_s: 0.0,
                };
            }),
            (ItemKind::JawTrap, |item| {
                item.kind = ItemType::Consumable {
                    effect: ConsumableEffect::PlacedTrap {
                        damage: 1,
                        trigger_radius_m: 0.0,
                        blast_radius_m: None,
                        on_hit_status: None,
                    },
                    duration_s: 1.0,
                };
            }),
            (ItemKind::MethaneTripMine, |item| {
                item.kind = ItemType::Consumable {
                    effect: ConsumableEffect::PlacedTrap {
                        damage: 1,
                        trigger_radius_m: 2.0,
                        blast_radius_m: Some(1.0),
                        on_hit_status: None,
                    },
                    duration_s: 1.0,
                };
            }),
            (ItemKind::FrostCrystal, |item| {
                item.outcrop_model = Some("textures/not_a_model.png".into());
            }),
        ];
        for (id, mutate) in cases {
            let mut items = test_items().clone();
            mutate(items.definitions.get_mut(&id).expect("a required item"));
            let error = items.validate().expect_err("an invalid item must fail");
            assert!(error.contains(id.as_str()), "{error}");
        }
    }

    #[test]
    fn a_manual_teaching_an_unknown_power_is_rejected() {
        let mut items = test_items().clone();
        items
            .definitions
            .get_mut(&ItemKind::HealManual)
            .expect("a required item")
            .kind = ItemType::Manual {
            power: ContentId::new("missing_power"),
        };
        let error = items
            .validate_powers(test_powers())
            .expect_err("an unknown taught Power must fail");
        assert!(
            error.contains("heal_manual") && error.contains("missing_power"),
            "{error}"
        );
    }
}
