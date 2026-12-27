use super::{
    AppearanceChoices, AppearancePiece, BodyBuild, Catalog, GrowthStyle, Items, MarkingStyle,
    PlutonianAppearance, SurfaceRole,
};
use crate::{
    attributes::{AttributeId, AttributeRanks, DEFAULT_RANK, MAX_RANK},
    equipment::{Equipment, EquipmentSlot},
    inventory::{Inventory, ItemKind, Pickup},
    world::Area,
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
    pub const Aumer: Self = Self::new("aumer");
    pub const Ysolde: Self = Self::new("ysolde");
    pub const Brannoc: Self = Self::new("brannoc");
    pub const Cael: Self = Self::new("cael");
    pub const Maren: Self = Self::new("maren");
    pub const Hollis: Self = Self::new("hollis");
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

/// People Rust mechanics name, so the catalog has to supply each one
/// with the role and Area the mechanic relies on.
const HOOKS: [(NpcId, NpcRole, Area, &str); 17] = [
    (
        NpcId::Sella,
        NpcRole::Guard,
        Area::Surface,
        "the combat simulator",
    ),
    (
        NpcId::Orren,
        NpcRole::Guard,
        Area::Surface,
        "the footing drill",
    ),
    (
        NpcId::Nemi,
        NpcRole::Civilian,
        Area::Surface,
        "the beacon keeper",
    ),
    (
        NpcId::Isera,
        NpcRole::Civilian,
        Area::Surface,
        "the caravan",
    ),
    (NpcId::Vey, NpcRole::Civilian, Area::Surface, "the caravan"),
    (
        NpcId::Tovan,
        NpcRole::Civilian,
        Area::Surface,
        "the caravan shop",
    ),
    (NpcId::Orla, NpcRole::Civilian, Area::Surface, "the caravan"),
    (
        NpcId::Auditor,
        NpcRole::Civilian,
        Area::Surface,
        "the overlook meeting",
    ),
    (
        NpcId::Innkeeper,
        NpcRole::Civilian,
        Area::Surface,
        "the Crossing inn",
    ),
    (
        NpcId::Ilo,
        NpcRole::Civilian,
        Area::Surface,
        "the waystone road",
    ),
    (
        NpcId::Aumer,
        NpcRole::Civilian,
        Area::ClaraAbbey,
        "the Order's posts",
    ),
    (
        NpcId::Ysolde,
        NpcRole::Civilian,
        Area::ClaraAbbey,
        "the Order's posts",
    ),
    (
        NpcId::Brannoc,
        NpcRole::Civilian,
        Area::ClaraAbbey,
        "the Order's posts",
    ),
    (
        NpcId::Cael,
        NpcRole::Civilian,
        Area::ClaraAbbey,
        "the Order's posts",
    ),
    (
        NpcId::Maren,
        NpcRole::Civilian,
        Area::ClaraAbbey,
        "the Order's posts",
    ),
    (
        NpcId::Hollis,
        NpcRole::Civilian,
        Area::ClaraAbbey,
        "the Order's posts",
    ),
    (
        NpcId::Pim,
        NpcRole::Civilian,
        Area::ClaraAbbey,
        "the Order's posts",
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
    area: Area,
    #[serde(default)]
    role: NpcRole,
    #[serde(default)]
    attributes: Ranks,
    #[serde(default)]
    equipment: Vec<Gear>,
    #[serde(default)]
    inventory: Vec<Pickup>,
    #[serde(default)]
    appearance: Appearance,
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Ranks {
    vitality: u8,
    endurance: u8,
    agility: u8,
    strength: u8,
    marksmanship: u8,
}

impl Default for Ranks {
    fn default() -> Self {
        Self {
            vitality: DEFAULT_RANK,
            endurance: DEFAULT_RANK,
            agility: DEFAULT_RANK,
            strength: DEFAULT_RANK,
            marksmanship: DEFAULT_RANK,
        }
    }
}

impl Ranks {
    fn build(&self) -> Result<AttributeRanks, String> {
        let mut ranks = AttributeRanks::default();
        for (id, rank) in [
            (AttributeId::Vitality, self.vitality),
            (AttributeId::Endurance, self.endurance),
            (AttributeId::Agility, self.agility),
            (AttributeId::Strength, self.strength),
            (AttributeId::Marksmanship, self.marksmanship),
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
struct Gear {
    slot: EquipmentSlot,
    item: ItemKind,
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
    fn build(&self, items: &Items) -> Result<(AttributeRanks, Inventory, Equipment), String> {
        let ranks = self.attributes.build()?;
        let mut bag = Inventory::default();
        let mut slots = BTreeMap::new();
        for gear in &self.equipment {
            items.require(gear.item)?;
            if slots.insert(gear.slot, gear.item).is_some() {
                return Err(format!("Duplicate slot {:?}", gear.slot));
            }
        }
        let mut equipment = Equipment::default();
        // The main hand precedes the off hand so equip_in enforces two-handed reservations.
        for (slot, item) in slots {
            assert!(
                bag.add(item, 1, items),
                "each authored gear copy is equipped in the same pass"
            );
            equipment
                .equip_in(
                    &mut bag,
                    slot,
                    item,
                    ranks.rank(AttributeId::Strength),
                    ranks.rank(AttributeId::Marksmanship),
                    items,
                )
                .map_err(|reason| format!("{item} in {slot:?}: {reason}"))?;
        }
        for &stack in &self.inventory {
            // The keeper's single cellar key is the one ordinary-stack
            // exception: unique quest items otherwise never ride in an
            // authored ordinary stack (placements, backgrounds, loot).
            if stack.item == ItemKind::CellarKey {
                if self.id != NpcId::Innkeeper || stack.quantity != 1 {
                    return Err(format!(
                        "Only the innkeeper may carry one cellar key, not {} x{}",
                        stack.item, stack.quantity
                    ));
                }
            } else {
                items.validate_stack(stack)?;
            }
            if !bag.add(stack.item, stack.quantity, items) {
                return Err(format!("Invalid inventory quantity for {}", stack.item));
            }
        }
        if self.role == NpcRole::Guard
            && equipment
                .get(EquipmentSlot::MainHand)
                .and_then(|item| items[item].attack())
                .is_none()
        {
            return Err("A guard needs a main-hand melee weapon for combat and corpse loot".into());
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
            // The cellar key is guaranteed: exactly one copy starts with
            // the keeper, so handover or corpse loot can never miss it.
            if npc.id == NpcId::Innkeeper
                && npc
                    .inventory
                    .iter()
                    .filter(|stack| stack.item == ItemKind::CellarKey)
                    .map(|stack| stack.quantity)
                    .sum::<u32>()
                    != 1
            {
                return Err(format!(
                    "{} entry {key}: the innkeeper must carry exactly one cellar key",
                    Self::PATH
                ));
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

    pub fn area(&self, id: NpcId) -> Area {
        self.require(id).area
    }

    pub fn role(&self, id: NpcId) -> NpcRole {
        self.require(id).role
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
        assert!(error.contains("innkeeper") && error.contains("cellar key"));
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
}
