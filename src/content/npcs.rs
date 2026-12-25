use super::{Catalog, Items};
use crate::{
    attributes::{AttributeId, AttributeRanks, DEFAULT_RANK, MAX_RANK},
    equipment::{Equipment, EquipmentSlot},
    inventory::{Inventory, ItemKind, Pickup},
};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use strum::VariantArray;

#[derive(
    Component, Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, VariantArray,
)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NpcId {
    Sella,
    Orren,
    Nemi,
    Isera,
    Vey,
    Tovan,
    Orla,
    Auditor,
    Innkeeper,
}

impl NpcId {
    pub(crate) const CARAVAN: [Self; 4] = [Self::Isera, Self::Vey, Self::Tovan, Self::Orla];

    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Sella => "sella",
            Self::Orren => "orren",
            Self::Nemi => "nemi",
            Self::Isera => "isera",
            Self::Vey => "vey",
            Self::Tovan => "tovan",
            Self::Orla => "orla",
            Self::Auditor => "auditor",
            Self::Innkeeper => "innkeeper",
        }
    }

    pub(crate) const fn display_name(self) -> &'static str {
        match self {
            Self::Sella => "Sella",
            Self::Orren => "Orren",
            Self::Nemi => "Nemi",
            Self::Isera => "Isera",
            Self::Vey => "Vey",
            Self::Tovan => "Tovan",
            Self::Orla => "Orla",
            Self::Auditor => "Auditor",
            Self::Innkeeper => "Innkeeper",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::VARIANTS.iter().copied().find(|id| id.key() == key)
    }

    pub(crate) fn persists_in_checkpoint(self) -> bool {
        matches!(self, Self::Nemi | Self::Auditor | Self::Innkeeper)
            || Self::CARAVAN.contains(&self)
    }

    pub(crate) fn persistent_id(key: &str) -> Option<Self> {
        Self::from_key(key).filter(|id| id.persists_in_checkpoint())
    }
}

#[derive(Asset, TypePath, Resource, Clone, Deserialize)]
#[serde(transparent)]
pub(crate) struct Npcs(Vec<NpcDefinition>);

impl Catalog for Npcs {
    const PATH: &'static str = "data://npcs/catalog.npc.ron";
    const EXTENSION: &'static str = "npc.ron";
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct NpcDefinition {
    id: NpcId,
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
const MIN_APPEARANCE_SCALE: f32 = 0.5;
const MAX_APPEARANCE_SCALE: f32 = 2.0;

/// Canonical exported material name for the primary tintable facets on
/// every crystalline head growth. Catalog entries and saves never name a
/// material directly.
pub const GROWTH_FACET_MATERIAL: &str = "Crystalline growth";

/// Stable semantic key for a reusable crystalline head growth mounted on
/// the shared Plutonian `head` bone. Paths and mesh details stay private
/// to this registry.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, VariantArray)]
#[serde(rename_all = "snake_case")]
pub enum GrowthStyle {
    LowCluster,
    SweptFan,
    TallCrest,
    SplitCrown,
    AsymmetricRidge,
    NarrowFan,
    BroadFan,
}

impl GrowthStyle {
    pub const ALL: &'static [Self] = Self::VARIANTS;

    pub const fn key(self) -> &'static str {
        match self {
            Self::LowCluster => "low_cluster",
            Self::SweptFan => "swept_fan",
            Self::TallCrest => "tall_crest",
            Self::SplitCrown => "split_crown",
            Self::AsymmetricRidge => "asymmetric_ridge",
            Self::NarrowFan => "narrow_fan",
            Self::BroadFan => "broad_fan",
        }
    }

    pub const fn model_path(self) -> &'static str {
        match self {
            Self::LowCluster => "models/growth_low_cluster.glb",
            Self::SweptFan => "models/growth_swept_fan.glb",
            Self::TallCrest => "models/growth_tall_crest.glb",
            Self::SplitCrown => "models/growth_split_crown.glb",
            Self::AsymmetricRidge => "models/growth_asymmetric_ridge.glb",
            Self::NarrowFan => "models/growth_narrow_fan.glb",
            Self::BroadFan => "models/growth_broad_fan.glb",
        }
    }
}

/// Canonical exported material name for the primary tintable surface on
/// every body marking.
pub const MARKING_MATERIAL: &str = "Identity marking";

/// Stable semantic key for a reusable piece of identifying dress on the
/// shared `spine` bone, worn over body armour. It tells people apart when
/// a helmet hides their growth, and has no slot, stats or loot.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, VariantArray)]
#[serde(rename_all = "snake_case")]
pub enum MarkingStyle {
    ShoulderBand,
    CentreStripe,
    HighCollar,
    TorsoWrap,
}

impl MarkingStyle {
    pub const ALL: &'static [Self] = Self::VARIANTS;

    pub const fn key(self) -> &'static str {
        match self {
            Self::ShoulderBand => "shoulder_band",
            Self::CentreStripe => "centre_stripe",
            Self::HighCollar => "high_collar",
            Self::TorsoWrap => "torso_wrap",
        }
    }

    pub const fn model_path(self) -> &'static str {
        match self {
            Self::ShoulderBand => "models/marking_shoulder_band.glb",
            Self::CentreStripe => "models/marking_centre_stripe.glb",
            Self::HighCollar => "models/marking_high_collar.glb",
            Self::TorsoWrap => "models/marking_torso_wrap.glb",
        }
    }
}

/// One rigid model a profile mounts on the shared rig.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum AppearancePiece {
    Growth(GrowthStyle),
    Marking(MarkingStyle),
}

impl AppearancePiece {
    #[cfg(test)]
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        GrowthStyle::ALL
            .iter()
            .copied()
            .map(Self::Growth)
            .chain(MarkingStyle::ALL.iter().copied().map(Self::Marking))
    }

    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Growth(style) => style.key(),
            Self::Marking(style) => style.key(),
        }
    }

    pub(crate) const fn model_path(self) -> &'static str {
        match self {
            Self::Growth(style) => style.model_path(),
            Self::Marking(style) => style.model_path(),
        }
    }

    pub(crate) const fn surface_role(self) -> SurfaceRole {
        match self {
            Self::Growth(_) => SurfaceRole::Growth,
            Self::Marking(_) => SurfaceRole::Marking,
        }
    }
}

/// Stable semantic key for the volume of one person's body. The recipe
/// behind a key is private to the build registry, so replacing morph
/// targets with another method leaves catalog entries alone.
#[derive(
    Clone, Copy, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, VariantArray,
)]
#[serde(rename_all = "snake_case")]
pub enum BodyBuild {
    /// The authored body, worn by the player and by any omitted profile.
    #[default]
    Neutral,
    Broad,
    Slim,
}

impl BodyBuild {
    pub const ALL: &'static [Self] = Self::VARIANTS;

    pub const fn key(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Broad => "broad",
            Self::Slim => "slim",
        }
    }

    /// Exported morph targets on the shared body, with their weights.
    pub const fn morph_recipe(self) -> &'static [(&'static str, f32)] {
        match self {
            Self::Neutral => &[],
            Self::Broad => &[("Broad", 1.0)],
            Self::Slim => &[("Slim", 1.0)],
        }
    }

    /// This build's weight for one exported target; unlisted targets rest.
    pub(crate) fn morph_weight(self, target: &str) -> f32 {
        self.morph_recipe()
            .iter()
            .find(|(name, _)| *name == target)
            .map_or(0.0, |&(_, weight)| weight)
    }
}

/// A stable semantic surface role a profile may tint. The registry mapping
/// from role to exported material name is private to this module; catalog
/// entries and saves never name a material directly.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceRole {
    Cloak,
    /// The primary facets of a head growth.
    Growth,
    /// The primary surface of a body marking.
    Marking,
}

impl SurfaceRole {
    pub const ALL: [Self; 3] = [Self::Cloak, Self::Growth, Self::Marking];

    /// Whether the surface is part of the character export,
    /// rather than of a separately mounted model.
    pub const fn on_character(self) -> bool {
        matches!(self, Self::Cloak)
    }

    pub const fn material_name(self) -> &'static str {
        match self {
            Self::Cloak => "Woven basalt cloak",
            Self::Growth => GROWTH_FACET_MATERIAL,
            Self::Marking => MARKING_MATERIAL,
        }
    }

    pub(crate) fn from_material_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|role| role.material_name() == name)
    }
}

/// One authored tint of a [`SurfaceRole`] surface, as sRGB channels in
/// `0.0..=1.0`.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SurfaceTint {
    role: SurfaceRole,
    color: [f32; 3],
}

/// The authored presentation of one NPC, validated into an
/// [`NpcAppearance`]. An omitted field keeps the neutral default: native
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
    fn build(&self) -> Result<NpcAppearance, String> {
        if !self.scale.is_finite()
            || !(MIN_APPEARANCE_SCALE..=MAX_APPEARANCE_SCALE).contains(&self.scale)
        {
            return Err(format!(
                "appearance scale {} must be finite and in {MIN_APPEARANCE_SCALE}..={MAX_APPEARANCE_SCALE}",
                self.scale
            ));
        }
        let mut tints = BTreeMap::new();
        for tint in &self.tints {
            for channel in tint.color {
                if !channel.is_finite() || !(0.0..=1.0).contains(&channel) {
                    return Err(format!(
                        "appearance tint {:?} colour channel {channel} must be finite and in 0.0..=1.0",
                        tint.role
                    ));
                }
            }
            if tints.insert(tint.role, tint.color).is_some() {
                return Err(format!("duplicate appearance tint for {:?}", tint.role));
            }
        }
        Ok(NpcAppearance {
            scale: self.scale,
            growth: self.growth,
            marking: self.marking,
            build: self.build,
            tints,
        })
    }
}

/// The resolved presentation bound to one actor's visual child. Visual
/// scale is applied once, to that child, at spawn; the build and tints are
/// applied by the shared appearance binder when the scene becomes ready.
/// None are saved: restoration respawns the visual from the catalog profile.
#[derive(Component, Clone, Debug, PartialEq)]
pub(crate) struct NpcAppearance {
    scale: f32,
    growth: Option<GrowthStyle>,
    marking: Option<MarkingStyle>,
    build: BodyBuild,
    tints: BTreeMap<SurfaceRole, [f32; 3]>,
}

impl Default for NpcAppearance {
    /// The neutral profile: native scale, body, and materials. The player,
    /// and any NPC whose catalog entry omits an appearance, wears
    /// this.
    fn default() -> Self {
        Self {
            scale: 1.0,
            growth: None,
            marking: None,
            build: BodyBuild::default(),
            tints: BTreeMap::new(),
        }
    }
}

impl NpcAppearance {
    pub(crate) fn scale(&self) -> f32 {
        self.scale
    }

    pub(crate) fn growth(&self) -> Option<AppearancePiece> {
        self.growth.map(AppearancePiece::Growth)
    }

    pub(crate) fn marking(&self) -> Option<AppearancePiece> {
        self.marking.map(AppearancePiece::Marking)
    }

    #[cfg(test)]
    pub(crate) fn set_tint(&mut self, role: SurfaceRole, color: [f32; 3]) {
        self.tints.insert(role, color);
    }

    pub(crate) fn build(&self) -> BodyBuild {
        self.build
    }

    #[cfg(test)]
    pub(crate) fn with_build(build: BodyBuild) -> Self {
        Self {
            build,
            ..Self::default()
        }
    }

    pub(crate) fn tint(&self, role: SurfaceRole) -> Option<[f32; 3]> {
        self.tints.get(&role).copied()
    }

    pub(crate) fn has_tints(&self) -> bool {
        !self.tints.is_empty()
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
        if matches!(self.id, NpcId::Sella | NpcId::Orren)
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
        for id in [
            NpcId::Sella,
            NpcId::Orren,
            NpcId::Nemi,
            NpcId::Auditor,
            NpcId::Innkeeper,
        ]
        .into_iter()
        .chain(NpcId::CARAVAN)
        {
            if !seen.contains(&id) {
                return Err(format!("{}: missing NPC {}", Self::PATH, id.key()));
            }
        }
        Ok(())
    }

    /// The validated presentation profile for `id`, or the neutral
    /// profile when the catalog has no entry for them. Profiles are keyed
    /// by [`NpcId`] alone: spawn order, area, and restoration never alter
    /// the result.
    pub(crate) fn appearance(&self, id: NpcId) -> NpcAppearance {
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

    pub(crate) fn loadout(
        &self,
        id: NpcId,
        items: &Items,
    ) -> (AttributeRanks, Inventory, Equipment) {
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

#[cfg(test)]
pub(crate) fn test_npcs() -> Npcs {
    let npcs: Npcs =
        ron::from_str(include_str!("../../data/npcs/catalog.npc.ron")).expect("NPC catalog parses");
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
        let file = include_str!("../../data/npcs/catalog.npc.ron");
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
        for id in [NpcId::Sella, NpcId::Orren, NpcId::Nemi, NpcId::Auditor]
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
                Box::new(|a| a.scale = MAX_APPEARANCE_SCALE + 1.0),
            ),
            (
                "a scale below the supported range",
                Box::new(|a| a.scale = MIN_APPEARANCE_SCALE / 2.0),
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
            "[(id: nemi, appearance: (tints: [(role: bogus, color: (0.0, 0.0, 0.0))]))]",
            "[(id: nemi, appearance: (build: bogus))]",
            "[(id: nemi, appearance: (bogus: 1.0))]",
            "[(id: nemi, appearance: (growth: Some(bogus)))]",
            "[(id: nemi, appearance: (marking: Some(bogus)))]",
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
        assert_eq!(neutral, NpcAppearance::default());
        assert_eq!(neutral.scale(), 1.0);
        assert!(!neutral.has_tints());
    }
}
