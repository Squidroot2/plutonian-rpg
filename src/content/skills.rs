use super::{Catalog, ContentId};
use crate::attributes::{AttributeId, MAX_RANK, MIN_RANK};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// Largest absolute layout coordinate a node or the centre may use.
/// Layout coordinates are unitless positions in the Orbit graph view.
const MAX_LAYOUT_COORDINATE: f32 = 100.0;
/// Smallest distance between any two drawn nodes, and between a node and
/// the centre. Nodes closer than this would overlap in the graph view.
const MIN_NODE_SEPARATION: f32 = 1.0;
/// A modifier below -100% would invert the value it adjusts.
const MIN_MODIFIER_PERCENT: i32 = -100;
const MAX_MODIFIER_PERCENT: i32 = 1_000;

/// Position of a skill node, or of the free centre, in layout units.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillPosition {
    pub(crate) x: f32,
    pub(crate) y: f32,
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
pub(crate) struct SkillLink {
    pub(crate) from: ContentId,
    pub(crate) to: ContentId,
}

/// A permanent attribute minimum for one rank.
/// Every rank, including the entry ranks that touch the centre, lists at
/// least one requirement; meeting a minimum never spends the attribute.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct AttributeRequirement {
    pub(crate) attribute: AttributeId,
    pub(crate) minimum: u8,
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
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub(crate) enum SkillModifierTarget {
    MeleeDamage,
    RangedDamage,
    PowerCost,
    MovementSpeed,
}

/// Typed effect data for one rank. Effect variants and targets are the
/// supported set: naming any other variant in the catalog fails to load,
/// which is how unsupported effects are rejected. No mechanic applies
/// these effects yet; perks cannot be bought until the progression rules
/// land, so unfinished effects stay out of player purchases.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) enum SkillEffect {
    Modifier {
        target: SkillModifierTarget,
        percent: i32,
    },
}

impl SkillEffect {
    fn validate(&self, skill: ContentId, rank: usize) -> Result<(), String> {
        let Self::Modifier { percent, .. } = self;
        if *percent == 0 || !(MIN_MODIFIER_PERCENT..=MAX_MODIFIER_PERCENT).contains(percent) {
            return Err(format!(
                "skill {skill} rank {rank} effect percent {percent} must be within {MIN_MODIFIER_PERCENT}..={MAX_MODIFIER_PERCENT} and non-zero"
            ));
        }
        Ok(())
    }
}

/// One purchasable rank: its display text, permanent attribute minimums,
/// and typed effects. Ranks are ordered; rank one is the first purchase.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillRank {
    pub(crate) description: String,
    pub(crate) requirements: Vec<AttributeRequirement>,
    pub(crate) effects: Vec<SkillEffect>,
}

impl SkillRank {
    fn validate(&self, skill: ContentId, rank: usize) -> Result<(), String> {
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
            effect.validate(skill, rank)?;
        }
        Ok(())
    }
}

/// One Orbit perk: stable ID, display text, layout position, and ranks.
/// Connections live in the catalog's link list, not on the node, so
/// neighbours never depend on positions or catalog order.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SkillDefinition {
    pub(crate) id: ContentId,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) position: SkillPosition,
    pub(crate) ranks: Vec<SkillRank>,
}

impl SkillDefinition {
    #[allow(
        dead_code,
        reason = "rank caps are checked by skill progression in #786"
    )]
    pub(crate) fn max_rank(&self) -> usize {
        self.ranks.len()
    }

    fn validate(&self) -> Result<(), String> {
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
            rank.validate(self.id, index + 1)
                .map_err(|error| format!("{} entry {}: {error}", Skills::PATH, self.id))?;
        }
        Ok(())
    }
}

/// The Orbit skill graph authored in `data://skills/catalog.skill.ron`.
/// The centre is free to enter; `centre_links` names the entry perks that
/// touch it. Every other perk is reached through learned neighbours.
#[derive(Asset, TypePath, Resource, Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Skills {
    pub(crate) centre: SkillPosition,
    pub(crate) centre_links: Vec<ContentId>,
    pub(crate) skills: Vec<SkillDefinition>,
    pub(crate) links: Vec<SkillLink>,
}

impl Catalog for Skills {
    const PATH: &'static str = "data://skills/catalog.skill.ron";
    const EXTENSION: &'static str = "skill.ron";
}

#[allow(
    dead_code,
    reason = "graph accessors are consumed by skill progression (#786), saved ranks (#788), and the Orbit view (#796)"
)]
impl Skills {
    pub(crate) fn get(&self, id: ContentId) -> Option<&SkillDefinition> {
        self.skills.iter().find(|skill| skill.id == id)
    }

    pub(crate) fn ids(&self) -> impl Iterator<Item = ContentId> + '_ {
        self.skills.iter().map(|skill| skill.id)
    }

    pub(crate) fn centre_position(&self) -> SkillPosition {
        self.centre
    }

    pub(crate) fn touches_centre(&self, id: ContentId) -> bool {
        self.centre_links.contains(&id)
    }

    /// Neighbours through undirected links, sorted by ID so the result is
    /// independent of node positions and catalog order. The centre is not
    /// a neighbour; use [`Self::touches_centre`] for entry perks.
    pub(crate) fn neighbours(&self, id: ContentId) -> Vec<ContentId> {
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

    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.skills.is_empty() {
            return Err(format!("{}: must define at least one skill", Self::PATH));
        }
        self.centre
            .validate("centre")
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
            skill.validate()?;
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
                    "{}: centre link names missing skill {id}",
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
                        "{}: link {}-{} names missing skill {endpoint}",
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

#[cfg(test)]
pub(crate) fn test_skills() -> &'static Skills {
    static SKILLS: std::sync::OnceLock<Skills> = std::sync::OnceLock::new();
    SKILLS.get_or_init(|| {
        let skills: Skills = ron::from_str(include_str!("../../data/skills/catalog.skill.ron"))
            .expect("bundled skill catalog parses");
        skills.validate().expect("bundled skill catalog is valid");
        skills
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small ring owned by these tests, so retuning the shipped
    /// catalog (see #799) cannot break graph or rank assertions here.
    /// The shipped catalog's own validity is pinned by `test_skills`.
    fn synthetic() -> Skills {
        let skills: Skills = ron::from_str(
            r#"(
                centre: (x: 0.0, y: 0.0),
                centre_links: ["alpha"],
                skills: [
                    (
                        id: "alpha",
                        name: "Alpha",
                        description: "Centre entry perk.",
                        position: (x: 0.0, y: 3.0),
                        ranks: [
                            (
                                description: "Rank one.",
                                requirements: [(attribute: Strength, minimum: 5)],
                                effects: [Modifier(target: MovementSpeed, percent: 5)],
                            ),
                            (
                                description: "Rank two.",
                                requirements: [(attribute: Strength, minimum: 10)],
                                effects: [Modifier(target: MovementSpeed, percent: 10)],
                            ),
                        ],
                    ),
                    (
                        id: "beta",
                        name: "Beta",
                        description: "Hybrid perk.",
                        position: (x: 3.0, y: 0.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [
                                (attribute: Strength, minimum: 8),
                                (attribute: Focus, minimum: 8),
                            ],
                            effects: [Modifier(target: MeleeDamage, percent: 5)],
                        )],
                    ),
                    (
                        id: "gamma",
                        name: "Gamma",
                        description: "Far perk.",
                        position: (x: 0.0, y: -3.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Marksmanship, minimum: 5)],
                            effects: [Modifier(target: RangedDamage, percent: 5)],
                        )],
                    ),
                    (
                        id: "delta",
                        name: "Delta",
                        description: "Hybrid perk.",
                        position: (x: -3.0, y: 0.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Focus, minimum: 5)],
                            effects: [Modifier(target: PowerCost, percent: -5)],
                        )],
                    ),
                ],
                links: [
                    (from: "alpha", to: "beta"),
                    (from: "beta", to: "gamma"),
                    (from: "gamma", to: "delta"),
                    (from: "delta", to: "alpha"),
                ],
            )"#,
        )
        .expect("synthetic skill graph parses");
        skills.validate().expect("synthetic skill graph is valid");
        skills
    }

    fn skill_mut<'a>(skills: &'a mut Skills, id: &str) -> &'a mut SkillDefinition {
        let wanted = ContentId::new(id);
        skills
            .skills
            .iter_mut()
            .find(|skill| skill.id == wanted)
            .expect("synthetic skill exists")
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
                |skills| skill_mut(skills, "alpha").name.clear(),
                &["alpha", "name"],
            ),
            (
                "no ranks",
                |skills| skill_mut(skills, "alpha").ranks.clear(),
                &["alpha", "at least one rank"],
            ),
            (
                "a rank without requirements",
                |skills| skill_mut(skills, "alpha").ranks[0].requirements.clear(),
                &["alpha", "rank 1", "permanent attribute"],
            ),
            (
                "a rank repeating an attribute",
                |skills| {
                    let rank = &mut skill_mut(skills, "alpha").ranks[0];
                    let again = rank.requirements[0];
                    rank.requirements.push(again);
                },
                &["alpha", "repeats"],
            ),
            (
                "a requirement below the minimum rank",
                |skills| skill_mut(skills, "alpha").ranks[0].requirements[0].minimum = 0,
                &["alpha", "outside"],
            ),
            (
                "a requirement above the maximum rank",
                |skills| {
                    skill_mut(skills, "alpha").ranks[0].requirements[0].minimum = MAX_RANK + 1;
                },
                &["alpha", "outside"],
            ),
            (
                "a rank without effects",
                |skills| skill_mut(skills, "alpha").ranks[0].effects.clear(),
                &["alpha", "rank 1", "no effects"],
            ),
            (
                "a zero-percent effect",
                |skills| {
                    skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        percent: 0,
                    };
                },
                &["alpha", "percent 0"],
            ),
            (
                "an effect percent below the floor",
                |skills| {
                    skill_mut(skills, "alpha").ranks[0].effects[0] = SkillEffect::Modifier {
                        target: SkillModifierTarget::MovementSpeed,
                        percent: MIN_MODIFIER_PERCENT - 1,
                    };
                },
                &["alpha", "percent"],
            ),
            (
                "an empty rank description",
                |skills| skill_mut(skills, "alpha").ranks[0].description.clear(),
                &["alpha", "rank 1", "description"],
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
                    skills: [(
                        id: "alpha",
                        name: "Footwork",
                        description: "Entry perk.",
                        position: (x: 0.0, y: 3.0),
                        typo_field: 1,
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: MovementSpeed, percent: 5)],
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
                    skills: [(
                        id: "alpha",
                        name: "Footwork",
                        description: "Entry perk.",
                        position: (x: 0.0, y: 3.0),
                        ranks: [(
                            description: "Rank one.",
                            requirements: [(attribute: Strength, minimum: 5)],
                            effects: [Modifier(target: MovementSpeed, percent: 5, condition: Always)],
                        )],
                    )],
                    links: [],
                )"#,
                "condition",
            ),
        ] {
            let error = ron::from_str::<Skills>(ron).expect_err("unsupported authoring must fail");
            assert!(error.to_string().contains(expected), "{error}");
        }
    }
}
