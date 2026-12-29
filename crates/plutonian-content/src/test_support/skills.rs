//! The shipped Orbit graph and typed builders for synthetic ones.

use crate::{
    AttributeId, AttributeRequirement, ContentId, ModifierGroupDefinition, ModifierPolicy,
    SkillCondition, SkillDefinition, SkillEffect, SkillLink, SkillModifierTarget, SkillPosition,
    SkillRank, Skills,
};

pub fn test_skills() -> &'static Skills {
    static SKILLS: std::sync::OnceLock<Skills> = std::sync::OnceLock::new();
    SKILLS.get_or_init(|| {
        let skills: Skills =
            ron::from_str(include_str!("../../../../data/skills/catalog.skill.ron"))
                .expect("bundled skill catalog parses");
        skills.validate().expect("bundled skill catalog is valid");
        skills
    })
}

/// Spacing between auto-placed synthetic nodes, in layout units.
/// Exceeds the minimum node separation so default placement never overlaps.
const TEST_AUTO_SPACING: f32 = 3.0;

/// One attribute minimum for a synthetic rank.
pub fn test_requirement(attribute: AttributeId, minimum: u8) -> AttributeRequirement {
    AttributeRequirement { attribute, minimum }
}

/// One unconditional percentage modifier for a synthetic rank.
pub fn test_modifier(target: SkillModifierTarget, group: &str, percent: i32) -> SkillEffect {
    SkillEffect::Modifier {
        target,
        group: ContentId::new(group),
        percent,
        conditions: Vec::new(),
    }
}

/// One conditional percentage modifier for a synthetic rank.
pub fn test_conditional_modifier(
    target: SkillModifierTarget,
    group: &str,
    percent: i32,
    conditions: Vec<SkillCondition>,
) -> SkillEffect {
    SkillEffect::Modifier {
        target,
        group: ContentId::new(group),
        percent,
        conditions,
    }
}

/// Mutably borrow one synthetic skill by ID, for negative validation tests
/// that mutate constructed data instead of editing fixture text.
pub fn test_skill_mut<'a>(skills: &'a mut Skills, id: &str) -> &'a mut SkillDefinition {
    let wanted = ContentId::new(id);
    skills
        .skills
        .iter_mut()
        .find(|skill| skill.id == wanted)
        .expect("synthetic skill exists")
}

/// Builder for one synthetic skill definition. The name defaults to the ID
/// and the description to a generic sentence, so a caller specifies only
/// the position (when layout matters) and the ranks it cares about.
pub struct SkillBuilder {
    id: ContentId,
    name: String,
    description: String,
    position: Option<SkillPosition>,
    ranks: Vec<SkillRank>,
}

impl SkillBuilder {
    pub fn new(id: &str) -> Self {
        Self {
            id: ContentId::new(id),
            name: id.to_string(),
            description: "Synthetic test perk.".to_string(),
            position: None,
            ranks: Vec::new(),
        }
    }

    /// Place this node explicitly, for layout and overlap tests.
    /// Skills without a position get the catalog builder's auto-placement.
    pub fn position(mut self, x: f32, y: f32) -> Self {
        self.position = Some(SkillPosition { x, y });
        self
    }

    /// Append one rank with the given requirements and effects.
    pub fn rank(
        mut self,
        requirements: Vec<AttributeRequirement>,
        effects: Vec<SkillEffect>,
    ) -> Self {
        let description = format!("Rank {}.", self.ranks.len() + 1);
        self.ranks.push(SkillRank {
            description,
            requirements,
            effects,
        });
        self
    }

    pub fn build(self, fallback_position: SkillPosition) -> SkillDefinition {
        SkillDefinition {
            id: self.id,
            name: self.name,
            description: self.description,
            position: self.position.unwrap_or(fallback_position),
            ranks: self.ranks,
        }
    }
}

/// Builder for a synthetic [`Skills`] catalog. Defaults to a valid centre
/// at the origin and auto-places skills without an explicit position on a
/// spaced row clear of the centre, so callers specify only the groups,
/// skills, centre links, and links their test cares about.
pub struct SkillsBuilder {
    centre: SkillPosition,
    centre_links: Vec<ContentId>,
    modifier_groups: Vec<ModifierGroupDefinition>,
    skills: Vec<SkillDefinition>,
    links: Vec<SkillLink>,
    next_auto_x: f32,
    next_auto_y: f32,
}

impl SkillsBuilder {
    pub fn new() -> Self {
        Self {
            centre: SkillPosition { x: 0.0, y: 0.0 },
            centre_links: Vec::new(),
            modifier_groups: Vec::new(),
            skills: Vec::new(),
            links: Vec::new(),
            next_auto_x: TEST_AUTO_SPACING,
            next_auto_y: TEST_AUTO_SPACING,
        }
    }

    pub fn centre(mut self, x: f32, y: f32) -> Self {
        self.centre = SkillPosition { x, y };
        self
    }

    /// Declare an uncapped modifier group.
    pub fn modifier_group(
        mut self,
        id: &str,
        target: SkillModifierTarget,
        policy: ModifierPolicy,
    ) -> Self {
        self.modifier_groups.push(ModifierGroupDefinition {
            id: ContentId::new(id),
            target,
            policy,
            min_percent: None,
            max_percent: None,
        });
        self
    }

    /// Declare a modifier group clamped to `min_percent..=max_percent`.
    pub fn capped_modifier_group(
        mut self,
        id: &str,
        target: SkillModifierTarget,
        policy: ModifierPolicy,
        min_percent: i32,
        max_percent: i32,
    ) -> Self {
        self.modifier_groups.push(ModifierGroupDefinition {
            id: ContentId::new(id),
            target,
            policy,
            min_percent: Some(min_percent),
            max_percent: Some(max_percent),
        });
        self
    }

    pub fn centre_link(mut self, id: &str) -> Self {
        self.centre_links.push(ContentId::new(id));
        self
    }

    pub fn centre_links(mut self, ids: &[&str]) -> Self {
        for id in ids {
            self.centre_links.push(ContentId::new(id));
        }
        self
    }

    pub fn link(mut self, from: &str, to: &str) -> Self {
        self.links.push(SkillLink {
            from: ContentId::new(from),
            to: ContentId::new(to),
        });
        self
    }

    /// Add one skill, auto-placing it when it carries no explicit position.
    pub fn skill(mut self, skill: SkillBuilder) -> Self {
        let definition = if let Some(position) = skill.position {
            skill.build(position)
        } else {
            let fallback = SkillPosition {
                x: self.next_auto_x,
                y: self.next_auto_y,
            };
            self.next_auto_x += TEST_AUTO_SPACING;
            skill.build(fallback)
        };
        self.skills.push(definition);
        self
    }

    /// Assemble the catalog without validating it, for malformed-fixture
    /// tests that assert on [`Skills::validate`] or
    /// `SkillModifiers::derive` errors themselves.
    pub fn build(self) -> Skills {
        Skills {
            centre: self.centre,
            centre_links: self.centre_links,
            modifier_groups: self.modifier_groups,
            skills: self.skills,
            links: self.links,
        }
    }

    /// Assemble the catalog and fail loudly unless it validates.
    pub fn build_validated(self) -> Skills {
        let skills = self.build();
        skills
            .validate()
            .expect("synthetic skill catalog built by test builder is valid");
        skills
    }
}

impl Default for SkillsBuilder {
    fn default() -> Self {
        Self::new()
    }
}
