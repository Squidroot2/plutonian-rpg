use crate::{AttributeId, Catalog, ContentId, Handedness, MAX_RANK, MIN_RANK, WeaponKind};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Largest absolute layout coordinate a node or the centre may use.
/// Layout coordinates are unitless positions in the Orbit graph view.
const MAX_LAYOUT_COORDINATE: f32 = 100.0;
/// Smallest distance between any two drawn nodes, and between a node and
/// the centre. Nodes closer than this would overlap in the graph view.
const MIN_NODE_SEPARATION: f32 = 1.0;
/// A modifier below -100% would invert the value it adjusts.
pub const MIN_MODIFIER_PERCENT: i32 = -100;
const MAX_MODIFIER_PERCENT: i32 = 1_000;

/// Position of a skill node, or of the free centre, in layout units.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SkillPosition {
    pub x: f32,
    pub y: f32,
}

impl SkillPosition {
    fn validate(&self, label: &str) -> Result<(), String> {
        for coordinate in [self.x, self.y] {
            if !coordinate.is_finite() || coordinate.abs() > MAX_LAYOUT_COORDINATE {
                return Err(format!(
                    "{label} position ({}, {}) must be finite and within {MAX_LAYOUT_COORDINATE} layout units",
                    self.x, self.y
                ));
            }
        }
        Ok(())
    }

    fn overlaps(self, other: Self) -> bool {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy < MIN_NODE_SEPARATION * MIN_NODE_SEPARATION
    }
}

/// One explicit undirected connection between two skill IDs.
/// The pair is authored once; both endpoints gain each other as neighbours.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SkillLink {
    pub from: ContentId,
    pub to: ContentId,
}

/// A permanent attribute minimum for one rank.
/// Every rank, including the entry ranks that touch the centre, lists at
/// least one requirement; meeting a minimum never spends the attribute.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AttributeRequirement {
    pub attribute: AttributeId,
    pub minimum: u8,
}

impl AttributeRequirement {
    fn validate(&self, rank: usize) -> Result<(), String> {
        if !(MIN_RANK..=MAX_RANK).contains(&self.minimum) {
            return Err(format!(
                "rank {rank} requires {} at least {}, outside {MIN_RANK}..={MAX_RANK}",
                self.attribute.name(),
                self.minimum
            ));
        }
        Ok(())
    }
}

/// The gameplay value a rank's typed effect adjusts, by a percentage.
/// Negative percents are drawbacks or cheaper costs.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkillModifierTarget {
    MeleeDamage,
    MeleeReach,
    RangedDamage,
    RangedSpread,
    PowerCost,
    MovementSpeed,
    /// Scales the ingredients one crafting batch consumes.
    CraftingCost,
}

/// How active modifiers in the same group combine before the group limit applies.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModifierPolicy {
    /// Sum active percentages before converting to a multiplier.
    Additive,
    /// Multiply active `(1 + percent / 100)` factors.
    Multiplicative,
    /// Keep only the single active modifier with the largest magnitude.
    /// Exact opposite-sign ties resolve to the positive value regardless
    /// of catalog order.
    Strongest,
}

/// Catalog-defined stacking group for passive skill modifiers.
/// Distinct groups targeting the same value compose multiplicatively in
/// stable group-ID order so catalog order never affects the result.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModifierGroupDefinition {
    pub id: ContentId,
    pub target: SkillModifierTarget,
    pub policy: ModifierPolicy,
    #[serde(default)]
    pub min_percent: Option<i32>,
    #[serde(default)]
    pub max_percent: Option<i32>,
}

impl ModifierGroupDefinition {
    fn validate(&self) -> Result<(), String> {
        for (label, value) in [
            ("min_percent", self.min_percent),
            ("max_percent", self.max_percent),
        ] {
            if let Some(percent) = value
                && !(MIN_MODIFIER_PERCENT..=MAX_MODIFIER_PERCENT).contains(&percent)
            {
                return Err(format!(
                    "modifier group {} {label} {percent} must be within {MIN_MODIFIER_PERCENT}..={MAX_MODIFIER_PERCENT}",
                    self.id
                ));
            }
        }
        if let (Some(min), Some(max)) = (self.min_percent, self.max_percent)
            && min > max
        {
            return Err(format!(
                "modifier group {} min_percent {min} exceeds max_percent {max}",
                self.id
            ));
        }
        Ok(())
    }
}

/// Action fact that must hold for a conditional modifier to apply.
/// Adding a new condition means adding its variant here and supplying the
/// corresponding fact on `SkillContext` at the owning action site.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(deny_unknown_fields)]
pub enum SkillCondition {
    /// Applies while the actor is not moving.
    Stationary,
    /// Applies while the actor is aiming a ranged weapon.
    Aiming,
    /// Applies when the action uses a weapon with the named handedness.
    WeaponHandedness(Handedness),
    /// Applies when the action uses a weapon of the named kind.
    WeaponKind(WeaponKind),
}

fn validate_conditions(
    skill: ContentId,
    rank: usize,
    conditions: &[SkillCondition],
) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    let mut handedness: Option<Handedness> = None;
    let mut weapon_kind: Option<WeaponKind> = None;
    for &condition in conditions {
        if !seen.insert(condition) {
            return Err(format!(
                "skill {skill} rank {rank} repeats condition {condition:?}"
            ));
        }
        match condition {
            SkillCondition::WeaponHandedness(value) => {
                if let Some(existing) = handedness {
                    return Err(format!(
                        "skill {skill} rank {rank} mixes conflicting weapon handedness conditions {existing:?} and {value:?}"
                    ));
                }
                handedness = Some(value);
            }
            SkillCondition::WeaponKind(value) => {
                if let Some(existing) = weapon_kind {
                    return Err(format!(
                        "skill {skill} rank {rank} mixes conflicting weapon kind conditions {existing:?} and {value:?}"
                    ));
                }
                weapon_kind = Some(value);
            }
            SkillCondition::Stationary | SkillCondition::Aiming => {}
        }
    }
    if let (Some(required_handedness), Some(kind)) = (handedness, weapon_kind)
        && kind.handedness() != required_handedness
    {
        return Err(format!(
            "skill {skill} rank {rank} mixes conflicting weapon conditions {required_handedness:?} and {kind:?}"
        ));
    }
    Ok(())
}

/// Typed effect data for one rank. Effect variants, targets, policies,
/// and conditions are the supported set: naming any other variant in the
/// catalog fails to load, which is how unsupported effects are rejected.
/// Confirmed ranks derive typed passive modifier capabilities through
/// `SkillModifiers`, while each owning mechanic applies them and keeps
/// its own bounds.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub enum SkillEffect {
    Modifier {
        target: SkillModifierTarget,
        group: ContentId,
        percent: i32,
        #[serde(default)]
        conditions: Vec<SkillCondition>,
    },
}

impl SkillEffect {
    pub fn validate(
        &self,
        skill: ContentId,
        rank: usize,
        groups: &BTreeMap<ContentId, &ModifierGroupDefinition>,
    ) -> Result<(), String> {
        let Self::Modifier {
            target,
            group,
            percent,
            conditions,
        } = self;
        if *percent == 0 || !(MIN_MODIFIER_PERCENT..=MAX_MODIFIER_PERCENT).contains(percent) {
            return Err(format!(
                "skill {skill} rank {rank} effect percent {percent} must be within {MIN_MODIFIER_PERCENT}..={MAX_MODIFIER_PERCENT} and non-zero"
            ));
        }
        let Some(definition) = groups.get(group) else {
            return Err(format!(
                "skill {skill} rank {rank} references unknown modifier group {group}"
            ));
        };
        if definition.target != *target {
            return Err(format!(
                "skill {skill} rank {rank} targets {target:?} in modifier group {group}, which targets {:?}",
                definition.target
            ));
        }
        // Crafting evaluates no action facts, so a conditional CraftingCost
        // modifier could never apply; reject it rather than ignore it.
        if *target == SkillModifierTarget::CraftingCost && !conditions.is_empty() {
            return Err(format!(
                "skill {skill} rank {rank} CraftingCost modifiers cannot have conditions"
            ));
        }
        validate_conditions(skill, rank, conditions)
    }
}

/// One purchasable rank: its display text, permanent attribute minimums,
/// and typed effects. Ranks are ordered; rank one is the first purchase.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SkillRank {
    pub description: String,
    pub requirements: Vec<AttributeRequirement>,
    pub effects: Vec<SkillEffect>,
}

impl SkillRank {
    fn validate(
        &self,
        skill: ContentId,
        rank: usize,
        groups: &BTreeMap<ContentId, &ModifierGroupDefinition>,
    ) -> Result<(), String> {
        if self.description.trim().is_empty() {
            return Err(format!("skill {skill} rank {rank} has no description"));
        }
        if self.requirements.is_empty() {
            return Err(format!(
                "skill {skill} rank {rank} must require at least one permanent attribute"
            ));
        }
        let mut attributes: Vec<AttributeId> = Vec::new();
        for requirement in &self.requirements {
            requirement.validate(rank)?;
            if attributes.contains(&requirement.attribute) {
                return Err(format!(
                    "skill {skill} rank {rank} repeats the {} requirement",
                    requirement.attribute.name()
                ));
            }
            attributes.push(requirement.attribute);
        }
        if self.effects.is_empty() {
            return Err(format!("skill {skill} rank {rank} has no effects"));
        }
        for effect in &self.effects {
            effect.validate(skill, rank, groups)?;
        }
        Ok(())
    }
}

/// One Orbit perk: stable ID, display text, layout position, and ranks.
/// Connections live in the catalog's link list, not on the node, so
/// neighbours never depend on positions or catalog order.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SkillDefinition {
    pub id: ContentId,
    pub name: String,
    pub description: String,
    pub position: SkillPosition,
    pub ranks: Vec<SkillRank>,
}

impl SkillDefinition {
    pub fn max_rank(&self) -> usize {
        self.ranks.len()
    }

    fn validate(
        &self,
        groups: &BTreeMap<ContentId, &ModifierGroupDefinition>,
    ) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err(format!(
                "{} entry {}: name must not be empty",
                Skills::PATH,
                self.id
            ));
        }
        if self.description.trim().is_empty() {
            return Err(format!(
                "{} entry {}: description must not be empty",
                Skills::PATH,
                self.id
            ));
        }
        self.position
            .validate(&format!("skill {}", self.id))
            .map_err(|error| format!("{} entry {}: {error}", Skills::PATH, self.id))?;
        if self.ranks.is_empty() {
            return Err(format!(
                "{} entry {}: must define at least one rank",
                Skills::PATH,
                self.id
            ));
        }
        for (index, rank) in self.ranks.iter().enumerate() {
            rank.validate(self.id, index + 1, groups)
                .map_err(|error| format!("{} entry {}: {error}", Skills::PATH, self.id))?;
        }
        Ok(())
    }
}

/// The Orbit skill graph authored in `data://skills/catalog.skill.ron`.
/// The centre is free to enter; `centre_links` names the entry perks that
/// touch it. Every other perk is reached through learned neighbours.
#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Skills {
    pub centre: SkillPosition,
    pub centre_links: Vec<ContentId>,
    pub modifier_groups: Vec<ModifierGroupDefinition>,
    pub skills: Vec<SkillDefinition>,
    pub links: Vec<SkillLink>,
}

impl Catalog for Skills {
    const PATH: &'static str = "data://skills/catalog.skill.ron";
    const EXTENSION: &'static str = "skill.ron";
}

impl Skills {
    pub fn get(&self, id: ContentId) -> Option<&SkillDefinition> {
        self.skills.iter().find(|skill| skill.id == id)
    }

    pub fn ids(&self) -> impl Iterator<Item = ContentId> + '_ {
        self.skills.iter().map(|skill| skill.id)
    }

    pub fn centre_position(&self) -> SkillPosition {
        self.centre
    }

    pub fn touches_centre(&self, id: ContentId) -> bool {
        self.centre_links.contains(&id)
    }

    /// Neighbours through undirected links, sorted by ID so the result is
    /// independent of node positions and catalog order. The centre is not
    /// a neighbour; use [`Self::touches_centre`] for entry perks.
    pub fn neighbours(&self, id: ContentId) -> Vec<ContentId> {
        let mut neighbours = BTreeSet::new();
        for link in &self.links {
            if link.from == id {
                neighbours.insert(link.to);
            } else if link.to == id {
                neighbours.insert(link.from);
            }
        }
        neighbours.into_iter().collect()
    }

    fn adjacency(&self) -> BTreeMap<ContentId, BTreeSet<ContentId>> {
        let mut adjacency: BTreeMap<ContentId, BTreeSet<ContentId>> = self
            .skills
            .iter()
            .map(|skill| (skill.id, BTreeSet::new()))
            .collect();
        for link in &self.links {
            if let Some(neighbours) = adjacency.get_mut(&link.from) {
                neighbours.insert(link.to);
            }
            if let Some(neighbours) = adjacency.get_mut(&link.to) {
                neighbours.insert(link.from);
            }
        }
        adjacency
    }

    fn reachable_from_centre(&self) -> BTreeSet<ContentId> {
        let adjacency = self.adjacency();
        let mut reached: BTreeSet<ContentId> = BTreeSet::new();
        let mut pending: Vec<ContentId> = self.centre_links.clone();
        while let Some(id) = pending.pop() {
            if !reached.insert(id) {
                continue;
            }
            if let Some(neighbours) = adjacency.get(&id) {
                pending.extend(neighbours.iter().copied());
            }
        }
        reached
    }

    /// Index and validate modifier groups by ID, rejecting duplicates and
    /// out-of-range limits. Shared by catalog validation and runtime
    /// capability derivation so unvalidated catalogs cannot combine with
    /// conflicting policies.
    pub fn modifier_group_map(
        &self,
    ) -> Result<BTreeMap<ContentId, &ModifierGroupDefinition>, String> {
        let mut groups: BTreeMap<ContentId, &ModifierGroupDefinition> = BTreeMap::new();
        for group in &self.modifier_groups {
            group.validate()?;
            if let Some(existing) = groups.insert(group.id, group) {
                return Err(format!(
                    "duplicate modifier group {} conflicts between ({:?}, {:?}, {:?}..={:?}) and ({:?}, {:?}, {:?}..={:?})",
                    group.id,
                    existing.target,
                    existing.policy,
                    existing.min_percent,
                    existing.max_percent,
                    group.target,
                    group.policy,
                    group.min_percent,
                    group.max_percent,
                ));
            }
        }
        Ok(groups)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.skills.is_empty() {
            return Err(format!("{}: must define at least one skill", Self::PATH));
        }
        self.centre
            .validate("centre")
            .map_err(|error| format!("{}: {error}", Self::PATH))?;
        let groups = self
            .modifier_group_map()
            .map_err(|error| format!("{}: {error}", Self::PATH))?;
        let mut seen = BTreeSet::new();
        for skill in &self.skills {
            if !seen.insert(skill.id) {
                return Err(format!(
                    "{} entry {}: duplicate skill ID",
                    Self::PATH,
                    skill.id
                ));
            }
            skill.validate(&groups)?;
            if skill.position.overlaps(self.centre) {
                return Err(format!(
                    "{} entry {}: position overlaps the centre",
                    Self::PATH,
                    skill.id
                ));
            }
        }
        for (index, left) in self.skills.iter().enumerate() {
            for right in &self.skills[index + 1..] {
                if left.position.overlaps(right.position) {
                    return Err(format!(
                        "{} entry {}: position overlaps skill {}",
                        Self::PATH,
                        left.id,
                        right.id
                    ));
                }
            }
        }
        self.validate_centre_links(&seen)?;
        self.validate_links(&seen)?;
        let reached = self.reachable_from_centre();
        let unreachable: Vec<String> = seen.difference(&reached).map(|id| id.to_string()).collect();
        if !unreachable.is_empty() {
            return Err(format!(
                "{}: skills unreachable from the centre: {}",
                Self::PATH,
                unreachable.join(", ")
            ));
        }
        Ok(())
    }

    fn validate_centre_links(&self, known: &BTreeSet<ContentId>) -> Result<(), String> {
        if self.centre_links.is_empty() {
            return Err(format!(
                "{}: at least one skill must touch the centre",
                Self::PATH
            ));
        }
        let mut seen = BTreeSet::new();
        for id in &self.centre_links {
            if !seen.insert(*id) {
                return Err(format!("{}: centre links repeat skill {id}", Self::PATH));
            }
            if !known.contains(id) {
                return Err(format!(
                    "{} field centre_links: centre link names missing skill {id}",
                    Self::PATH
                ));
            }
        }
        Ok(())
    }

    fn validate_links(&self, known: &BTreeSet<ContentId>) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for link in &self.links {
            if link.from == link.to {
                return Err(format!(
                    "{}: link from {} to itself is not a connection between skills",
                    Self::PATH,
                    link.from
                ));
            }
            for endpoint in [link.from, link.to] {
                if !known.contains(&endpoint) {
                    return Err(format!(
                        "{} field links: link {}-{} names missing skill {endpoint}",
                        Self::PATH,
                        link.from,
                        link.to
                    ));
                }
            }
            let pair = (link.from.min(link.to), link.from.max(link.to));
            if !seen.insert(pair) {
                return Err(format!(
                    "{}: links repeat the connection {}-{}",
                    Self::PATH,
                    link.from,
                    link.to
                ));
            }
        }
        Ok(())
    }
}

/// A requirement for a confirmed rank, as authored by content consumers
/// such as dialogue topics (#793), recipes (#794) and world interactions (#795).
/// The check reads confirmed ranks only — never a draft proposal — and an
/// absent skill counts as rank zero, so it satisfies no positive minimum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HasSkill {
    pub id: ContentId,
    pub minimum_rank: u8,
}

impl HasSkill {
    /// The shared minimum predicate: whether a confirmed `rank` of
    /// [`Self::id`] is high enough.
    pub fn met_by(self, rank: u8) -> bool {
        rank >= self.minimum_rank
    }

    /// Check this requirement against a catalog, so a consumer can reject
    /// an authored reference to a missing skill or an impossible rank
    /// before it ever gates content.
    pub fn validate(self, catalog: &Skills) -> Result<(), String> {
        let skill = catalog
            .get(self.id)
            .ok_or_else(|| format!("unknown skill {}", self.id))?;
        if self.minimum_rank == 0 || usize::from(self.minimum_rank) > skill.max_rank() {
            return Err(format!(
                "skill {} minimum_rank {} is outside 1..={}",
                self.id,
                self.minimum_rank,
                skill.max_rank()
            ));
        }
        Ok(())
    }
}

/// The skill gate of one code-authored world inspection.
/// The interaction that offers it and catalog validation both read this
/// declaration, so the gate that is checked is the gate that is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkillInspectRequirement {
    /// The interaction prompt, which also names the gate in diagnostics.
    pub label: &'static str,
    pub requires: HasSkill,
}

impl SkillInspectRequirement {
    /// Reject an unknown perk or a rank it cannot reach.
    pub fn validate(self, catalog: &Skills) -> Result<(), String> {
        self.requires
            .validate(catalog)
            .map_err(|error| format!("skill inspect {}: {error}", self.label))
    }
}

/// The survey markings on the sealed Old Relay hatch.
pub const HATCH_INSPECT_REQUIREMENT: SkillInspectRequirement = SkillInspectRequirement {
    label: "Inspect hatch markings",
    requires: HasSkill {
        id: ContentId::new("gatherer"),
        minimum_rank: 1,
    },
};

/// Check every code-authored skill inspection against the Orbit catalog.
pub fn validate_skill_inspects(catalog: &Skills) -> Result<(), String> {
    HATCH_INSPECT_REQUIREMENT.validate(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        SkillBuilder, SkillsBuilder, test_modifier, test_requirement, test_skill_mut, test_skills,
    };
    use std::collections::BTreeMap;

    /// A small ring owned by these tests, so retuning the shipped
    /// catalog (see #799) cannot break graph or rank assertions here.
    /// The shipped catalog's own validity is pinned by `test_skills`.
    /// Positions are explicit because the ring test moves and reorders
    /// the nodes; every other fixture can take the builder's defaults.
    fn synthetic() -> Skills {
        SkillsBuilder::new()
            .centre(0.0, 0.0)
            .centre_link("alpha")
            .modifier_group(
                "movement_speed",
                SkillModifierTarget::MovementSpeed,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "melee_damage",
                SkillModifierTarget::MeleeDamage,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "ranged_damage",
                SkillModifierTarget::RangedDamage,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "power_cost",
                SkillModifierTarget::PowerCost,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "crafting_cost",
                SkillModifierTarget::CraftingCost,
                ModifierPolicy::Additive,
            )
            .skill(
                SkillBuilder::new("alpha")
                    .position(0.0, 3.0)
                    .rank(
                        vec![test_requirement(AttributeId::Strength, 5)],
                        vec![test_modifier(
                            SkillModifierTarget::MovementSpeed,
                            "movement_speed",
                            5,
                        )],
                    )
                    .rank(
                        vec![test_requirement(AttributeId::Strength, 10)],
                        vec![test_modifier(
                            SkillModifierTarget::MovementSpeed,
                            "movement_speed",
                            10,
                        )],
                    ),
            )
            .skill(SkillBuilder::new("beta").position(3.0, 0.0).rank(
                vec![
                    test_requirement(AttributeId::Strength, 8),
                    test_requirement(AttributeId::Focus, 8),
                ],
                vec![test_modifier(
                    SkillModifierTarget::MeleeDamage,
                    "melee_damage",
                    5,
                )],
            ))
            .skill(SkillBuilder::new("gamma").position(0.0, -3.0).rank(
                vec![test_requirement(AttributeId::Marksmanship, 5)],
                vec![test_modifier(
                    SkillModifierTarget::RangedDamage,
                    "ranged_damage",
                    5,
                )],
            ))
            .skill(SkillBuilder::new("delta").position(-3.0, 0.0).rank(
                vec![test_requirement(AttributeId::Focus, 5)],
                vec![test_modifier(
                    SkillModifierTarget::PowerCost,
                    "power_cost",
                    -5,
                )],
            ))
            .link("alpha", "beta")
            .link("beta", "gamma")
            .link("gamma", "delta")
            .link("delta", "alpha")
            .build_validated()
    }

    #[test]
    fn valid_ring_delivers_the_same_neighbours_after_moving_and_reordering_nodes() {
        let fixture = synthetic();
        let before: BTreeMap<ContentId, Vec<ContentId>> = fixture
            .ids()
            .map(|id| (id, fixture.neighbours(id)))
            .collect();
        // Undirected: a link authored once makes each endpoint the other's neighbour.
        let alpha = ContentId::new("alpha");
        assert!(before[&alpha].contains(&ContentId::new("beta")));
        assert!(fixture.neighbours(ContentId::new("beta")).contains(&alpha));

        let mut moved = synthetic();
        moved.modifier_groups.reverse();
        moved.skills.reverse();
        moved.links.reverse();
        moved.centre_links.reverse();
        for skill in &mut moved.skills {
            skill.position = SkillPosition {
                x: skill.position.y * 3.0 + 11.0,
                y: -skill.position.x * 3.0 - 7.0,
            };
        }
        moved.centre = SkillPosition { x: 5.0, y: -5.0 };
        moved.validate().expect("reordered, moved ring stays valid");
        for (id, expected) in &before {
            assert_eq!(&moved.neighbours(*id), expected, "neighbours of {id}");
            assert_eq!(
                moved.touches_centre(*id),
                fixture.touches_centre(*id),
                "centre entry for {id}"
            );
        }

        // Alternative paths: with the short ring side cut, beta is still
        // reached the long way around through delta and gamma.
        let mut rerouted = synthetic();
        let beta = ContentId::new("beta");
        rerouted.links.retain(|link| {
            !((link.from == alpha && link.to == beta) || (link.from == beta && link.to == alpha))
        });
        rerouted
            .validate()
            .expect("the long way around the ring reaches every skill");
    }

    fn assert_malformed(case: &str, mutate: fn(&mut Skills), expected: &[&str]) {
        let mut invalid = synthetic();
        mutate(&mut invalid);
        let error = invalid.validate().expect_err(case);
        for needle in expected {
            assert!(
                error.contains(needle),
                "{case}: expected {needle:?} in {error}"
            );
        }
    }

    #[test]
    fn malformed_skill_graphs_are_rejected_with_diagnostics() {
        type Mutate = fn(&mut Skills);
        let cases: &[(&str, Mutate, &[&str])] = &[
            (
                "duplicate skill IDs",
                |skills| {
                    let duplicate = skills.skills[0].clone();
                    skills.skills.push(duplicate);
                },
                &["alpha", "duplicate"],
            ),
            (
                "a centre link to a missing skill",
                |skills| skills.centre_links.push(ContentId::new("missing_perk")),
                &["missing_perk"],
            ),
            (
                "a repeated centre link",
                |skills| {
                    let entry = skills.centre_links[0];
                    skills.centre_links.push(entry);
                },
                &["centre links repeat"],
            ),
            (
                "no centre entry",
                |skills| skills.centre_links.clear(),
                &["touch the centre"],
            ),
            (
                "a link to a missing endpoint",
                |skills| {
                    skills.links.push(SkillLink {
                        from: ContentId::new("alpha"),
                        to: ContentId::new("missing_perk"),
                    });
                },
                &["alpha", "missing_perk"],
            ),
            (
                "a self link",
                |skills| {
                    skills.links.push(SkillLink {
                        from: ContentId::new("alpha"),
                        to: ContentId::new("alpha"),
                    });
                },
                &["alpha", "itself"],
            ),
            (
                "a reversed duplicate link",
                |skills| {
                    skills.links.push(SkillLink {
                        from: ContentId::new("beta"),
                        to: ContentId::new("alpha"),
                    });
                },
                &["repeat", "beta"],
            ),
            (
                "an unreachable skill",
                |skills| {
                    skills.links.retain(|link| {
                        link.from != ContentId::new("delta") && link.to != ContentId::new("delta")
                    });
                },
                &["unreachable", "delta"],
            ),
            (
                "overlapping positions",
                |skills| {
                    let place = skills.skills[0].position;
                    skills.skills[1].position = place;
                },
                &["overlaps"],
            ),
            (
                "a node on the centre",
                |skills| {
                    let centre = skills.centre;
                    skills.skills[0].position = centre;
                },
                &["alpha", "centre"],
            ),
            (
                "a non-finite position",
                |skills| skills.skills[0].position.x = f32::NAN,
                &["alpha", "finite"],
            ),
            (
                "an out-of-bounds position",
                |skills| skills.skills[0].position.x = MAX_LAYOUT_COORDINATE + 1.0,
                &["alpha", "within"],
            ),
        ];
        for (case, mutate, expected) in cases {
            assert_malformed(case, *mutate, expected);
        }

        let mut empty = synthetic();
        empty.skills.clear();
        let error = empty
            .validate()
            .expect_err("an empty graph must be rejected");
        assert!(error.contains("at least one skill"), "{error}");
    }

    #[test]
    fn malformed_skill_ranks_are_rejected_with_diagnostics() {
        type Mutate = fn(&mut Skills);
        let cases: &[(&str, Mutate, &[&str])] = &[
            (
                "an empty name",
                |skills| test_skill_mut(skills, "alpha").name.clear(),
                &["alpha", "name"],
            ),
            (
                "no ranks",
                |skills| test_skill_mut(skills, "alpha").ranks.clear(),
                &["alpha", "at least one rank"],
            ),
            (
                "a rank without requirements",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0]
                        .requirements
                        .clear()
                },
                &["alpha", "rank 1", "permanent attribute"],
            ),
            (
                "a rank repeating an attribute",
                |skills| {
                    let rank = &mut test_skill_mut(skills, "alpha").ranks[0];
                    let again = rank.requirements[0];
                    rank.requirements.push(again);
                },
                &["alpha", "repeats"],
            ),
            (
                "a requirement below the minimum rank",
                |skills| test_skill_mut(skills, "alpha").ranks[0].requirements[0].minimum = 0,
                &["alpha", "outside"],
            ),
            (
                "a requirement above the maximum rank",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].requirements[0].minimum = MAX_RANK + 1;
                },
                &["alpha", "outside"],
            ),
            (
                "a rank without effects",
                |skills| test_skill_mut(skills, "alpha").ranks[0].effects.clear(),
                &["alpha", "rank 1", "no effects"],
            ),
            (
                "a zero-percent effect",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        group: ContentId::new("movement_speed"),
                        percent: 0,
                        conditions: Vec::new(),
                    };
                },
                &["alpha", "percent 0"],
            ),
            (
                "an effect percent below the floor",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        group: ContentId::new("movement_speed"),
                        percent: MIN_MODIFIER_PERCENT - 1,
                        conditions: Vec::new(),
                    };
                },
                &["alpha", "percent"],
            ),
            (
                "an empty rank description",
                |skills| test_skill_mut(skills, "alpha").ranks[0].description.clear(),
                &["alpha", "rank 1", "description"],
            ),
        ];
        for (case, mutate, expected) in cases {
            assert_malformed(case, *mutate, expected);
        }
    }

    #[test]
    fn malformed_modifier_groups_and_conditions_are_rejected_with_diagnostics() {
        type Mutate = fn(&mut Skills);
        let cases: &[(&str, Mutate, &[&str])] = &[
            (
                "duplicate modifier group with conflicting policy",
                |skills| {
                    skills.modifier_groups.push(ModifierGroupDefinition {
                        id: ContentId::new("movement_speed"),
                        target: SkillModifierTarget::MovementSpeed,
                        policy: ModifierPolicy::Multiplicative,
                        min_percent: None,
                        max_percent: None,
                    });
                },
                &[
                    "duplicate modifier group",
                    "movement_speed",
                    "Multiplicative",
                ],
            ),
            (
                "modifier group min_percent below floor",
                |skills| skills.modifier_groups[0].min_percent = Some(MIN_MODIFIER_PERCENT - 1),
                &["movement_speed", "min_percent"],
            ),
            (
                "modifier group max_percent above ceiling",
                |skills| skills.modifier_groups[0].max_percent = Some(MAX_MODIFIER_PERCENT + 1),
                &["movement_speed", "max_percent"],
            ),
            (
                "modifier group min_percent above max_percent",
                |skills| {
                    skills.modifier_groups[0].min_percent = Some(20);
                    skills.modifier_groups[0].max_percent = Some(10);
                },
                &["movement_speed", "min_percent 20", "max_percent 10"],
            ),
            (
                "modifier referencing an unknown group",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        group: ContentId::new("missing_group"),
                        percent: 5,
                        conditions: Vec::new(),
                    };
                },
                &["alpha", "rank 1", "missing_group"],
            ),
            (
                "modifier target disagreeing with its group target",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MeleeDamage,
                        group: ContentId::new("movement_speed"),
                        percent: 5,
                        conditions: Vec::new(),
                    };
                },
                &["alpha", "movement_speed", "MeleeDamage", "MovementSpeed"],
            ),
            (
                "a conditional CraftingCost modifier",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::CraftingCost,
                        group: ContentId::new("crafting_cost"),
                        percent: -10,
                        conditions: vec![SkillCondition::Stationary],
                    };
                },
                &["alpha", "rank 1", "CraftingCost", "cannot have conditions"],
            ),
            (
                "repeated condition on one modifier",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        group: ContentId::new("movement_speed"),
                        percent: 5,
                        conditions: vec![SkillCondition::Aiming, SkillCondition::Aiming],
                    };
                },
                &["alpha", "repeats condition", "Aiming"],
            ),
            (
                "conflicting weapon handedness conditions",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        group: ContentId::new("movement_speed"),
                        percent: 5,
                        conditions: vec![
                            SkillCondition::WeaponHandedness(Handedness::OneHanded),
                            SkillCondition::WeaponHandedness(Handedness::TwoHanded),
                        ],
                    };
                },
                &["alpha", "conflicting weapon handedness"],
            ),
            (
                "conflicting weapon kind conditions",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        group: ContentId::new("movement_speed"),
                        percent: 5,
                        conditions: vec![
                            SkillCondition::WeaponKind(WeaponKind::Spear),
                            SkillCondition::WeaponKind(WeaponKind::Staff),
                        ],
                    };
                },
                &["alpha", "conflicting weapon kind"],
            ),
            (
                "conflicting weapon handedness and kind conditions",
                |skills| {
                    test_skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        group: ContentId::new("movement_speed"),
                        percent: 5,
                        conditions: vec![
                            SkillCondition::WeaponHandedness(Handedness::OneHanded),
                            SkillCondition::WeaponKind(WeaponKind::Spear),
                        ],
                    };
                },
                &["alpha", "conflicting weapon conditions"],
            ),
        ];
        for (case, mutate, expected) in cases {
            assert_malformed(case, *mutate, expected);
        }
    }

    #[test]
    fn unsupported_effects_and_unknown_fields_fail_to_load() {
        // Unknown variants cannot be built by mutating parsed Rust data, so
        // this case authors the smallest RON text that names one.
        for (ron, expected) in [
            (
                r#"(
                    centre: (x: 0.0, y: 0.0),
                    centre_links: ["alpha"],
                    modifier_groups: [(id: "movement_speed", target: MovementSpeed, policy: Additive)],
                    skills: [(
                        id: "alpha",
                        name: "Footwork",
                        description: "Entry perk.",
                        position: (x: 0.0, y: 3.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Teleport(percent: 5)],
                        )],
                    )],
                    links: [],
                )"#,
                "Teleport",
            ),
            (
                r#"(
                    centre: (x: 0.0, y: 0.0),
                    centre_links: ["alpha"],
                    modifier_groups: [(id: "movement_speed", target: MovementSpeed, policy: Additive)],
                    skills: [(
                        id: "alpha",
                        name: "Footwork",
                        description: "Entry perk.",
                        position: (x: 0.0, y: 3.0),
                        typo_field: 1,
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 5)],
                        )],
                    )],
                    links: [],
                )"#,
                "typo_field",
            ),
            (
                r#"(
                    centre: (x: 0.0, y: 0.0),
                    centre_links: ["alpha"],
                    modifier_groups: [(id: "movement_speed", target: MovementSpeed, policy: Additive)],
                    skills: [(
                        id: "alpha",
                        name: "Footwork",
                        description: "Entry perk.",
                        position: (x: 0.0, y: 3.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 5, condition: Always)],
                        )],
                    )],
                    links: [],
                )"#,
                "condition",
            ),
            (
                r#"(
                    centre: (x: 0.0, y: 0.0),
                    centre_links: ["alpha"],
                    modifier_groups: [(id: "movement_speed", target: MovementSpeed, policy: Additive)],
                    skills: [(
                        id: "alpha",
                        name: "Footwork",
                        description: "Entry perk.",
                        position: (x: 0.0, y: 3.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 5, conditions: [Flying])],
                        )],
                    )],
                    links: [],
                )"#,
                "Flying",
            ),
            (
                r#"(
                    centre: (x: 0.0, y: 0.0),
                    centre_links: ["alpha"],
                    modifier_groups: [(id: "movement_speed", target: MovementSpeed, policy: Median)],
                    skills: [(
                        id: "alpha",
                        name: "Footwork",
                        description: "Entry perk.",
                        position: (x: 0.0, y: 3.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: MovementSpeed, group: "movement_speed", percent: 5)],
                        )],
                    )],
                    links: [],
                )"#,
                "Median",
            ),
        ] {
            let error = ron::from_str::<Skills>(ron).expect_err("unsupported authoring must fail");
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn rejects_skill_requirements_and_inspections_the_catalog_cannot_meet() {
        let catalog = test_skills();
        let definition = catalog
            .get(HATCH_INSPECT_REQUIREMENT.requires.id)
            .expect("the hatch inspection names a shipped perk");
        let max_rank = u8::try_from(definition.max_rank()).expect("shipped rank counts fit in u8");
        assert_eq!(validate_skill_inspects(catalog), Ok(()));
        for (case, id, minimum_rank, expected) in [
            (
                "an unknown perk",
                ContentId::new("missing_perk"),
                1,
                "unknown skill missing_perk",
            ),
            ("a zero minimum", definition.id, 0, "minimum_rank 0"),
            (
                "a minimum above the cap",
                definition.id,
                max_rank.saturating_add(1),
                "is outside 1..=",
            ),
        ] {
            let inspect = SkillInspectRequirement {
                requires: HasSkill { id, minimum_rank },
                ..HATCH_INSPECT_REQUIREMENT
            };
            let error = inspect.validate(catalog).expect_err(case);
            assert!(
                error.contains(inspect.label) && error.contains(expected),
                "{case}: {error}"
            );
        }
        // The shipped declaration against a graph without its perk.
        let error = validate_skill_inspects(&synthetic()).expect_err("the perk is absent");
        assert!(
            error.contains(HATCH_INSPECT_REQUIREMENT.label)
                && error.contains(HATCH_INSPECT_REQUIREMENT.requires.id.as_str()),
            "{error}"
        );
    }
}
