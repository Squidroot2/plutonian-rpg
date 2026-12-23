//! Pure view-model, classification, detail formatting, and graph navigation
//! for the Orbit skill tree UI (#796).
//!
//! All eligibility, balance, and blocker checks delegate directly to
//! [`crate::skills::next_rank_gate`] and [`crate::skills::available_skill_points`]
//! so read-only inspection and draft previews never diverge from the rules.

use crate::{
    attributes::{AttributeAllocationDraft, AttributeId, AttributeRanks},
    content::{
        ContentId, SkillCondition, SkillDefinition, SkillEffect, SkillModifierTarget, SkillRank,
        Skills, Statuses,
    },
    equipment::{Handedness, WeaponKind},
    level::Level,
    skills::{NextRankGate, SkillRanks, SkillViolation, available_skill_points, next_rank_gate},
};
use bevy::prelude::*;
use std::collections::BTreeSet;
use strum::VariantArray;

/// Angular tolerance around the 45-degree diagonals for placing non-entry
/// perks on the hybrid ring between two neighbouring branches.
const HYBRID_DIAGONAL_TOLERANCE_DEG: f32 = 10.0;
/// Minimum dot-product alignment required for an explicit graph edge to be
/// chosen during directional keyboard navigation.
const MIN_EDGE_ALIGNMENT: f32 = 0.15;
/// Near-tie window between candidate edge alignments where shorter distance
/// breaks the tie.
const ALIGNMENT_TIE_EPSILON: f32 = 0.05;
/// Fallback ±45-degree cone alignment (`cos(45°)`) when no explicit edge
/// heads in the requested direction.
const FALLBACK_CONE_ALIGNMENT: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// The four ordered branches radiating clockwise from the free centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, VariantArray)]
pub(crate) enum OrbitBranch {
    Melee,
    Ranged,
    Noncombat,
    Powers,
}

impl OrbitBranch {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Melee => "MELEE",
            Self::Ranged => "RANGED",
            Self::Noncombat => "NONCOMBAT",
            Self::Powers => "POWERS",
        }
    }

    pub(crate) fn display_name(self) -> &'static str {
        match self {
            Self::Melee => "Melee",
            Self::Ranged => "Ranged",
            Self::Noncombat => "Noncombat",
            Self::Powers => "Powers",
        }
    }
}

/// Whether a skill sits inside one cardinal branch or on the hybrid ring
/// joining two adjacent branches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum OrbitCategory {
    Branch(OrbitBranch),
    Hybrid(OrbitBranch, OrbitBranch),
}

impl OrbitCategory {
    pub(crate) fn is_hybrid(self) -> bool {
        matches!(self, Self::Hybrid(..))
    }

    /// Plain-text category label using ASCII punctuation compatible with Exo 2.
    pub(crate) fn label(self) -> String {
        match self {
            Self::Branch(branch) => branch.display_name().to_string(),
            Self::Hybrid(first, second) => {
                format!(
                    "{} / {} Hybrid",
                    first.display_name(),
                    second.display_name()
                )
            }
        }
    }
}

/// Classify a catalog skill into one of the four ordered branches or a
/// neighbouring-branch hybrid using its angle relative to the free centre.
pub(crate) fn classify_orbit_node(catalog: &Skills, skill: &SkillDefinition) -> OrbitCategory {
    let dx = skill.position.x - catalog.centre.x;
    let dy = skill.position.y - catalog.centre.y;
    let deg = dx.atan2(dy).to_degrees().rem_euclid(360.0);
    if !catalog.touches_centre(skill.id)
        && ((deg % 90.0) - 45.0).abs() <= HYBRID_DIAGONAL_TOLERANCE_DEG
    {
        if deg < 90.0 {
            OrbitCategory::Hybrid(OrbitBranch::Melee, OrbitBranch::Ranged)
        } else if deg < 180.0 {
            OrbitCategory::Hybrid(OrbitBranch::Ranged, OrbitBranch::Noncombat)
        } else if deg < 270.0 {
            OrbitCategory::Hybrid(OrbitBranch::Noncombat, OrbitBranch::Powers)
        } else {
            OrbitCategory::Hybrid(OrbitBranch::Powers, OrbitBranch::Melee)
        }
    } else if !(45.0..315.0).contains(&deg) {
        OrbitCategory::Branch(OrbitBranch::Melee)
    } else if deg < 135.0 {
        OrbitCategory::Branch(OrbitBranch::Ranged)
    } else if deg < 225.0 {
        OrbitCategory::Branch(OrbitBranch::Noncombat)
    } else {
        OrbitCategory::Branch(OrbitBranch::Powers)
    }
}

/// A selectable node inside an Orbit graph: the free centre or one catalog perk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum OrbitTarget {
    Centre,
    Skill(ContentId),
}

/// Cardinal keyboard navigation direction in Y-up catalog coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OrbitDirection {
    Up,
    Down,
    Left,
    Right,
}

impl OrbitDirection {
    fn unit_vec(self) -> Vec2 {
        match self {
            Self::Up => Vec2::Y,
            Self::Down => Vec2::NEG_Y,
            Self::Left => Vec2::NEG_X,
            Self::Right => Vec2::X,
        }
    }
}

/// Presentation mode for an Orbit graph view.
/// Purchases and spending always remain owned by the caller (#798).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OrbitViewMode {
    ReadOnly,
    Draft,
}

/// Visual and semantic state of one perk node, distinguished without colour alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OrbitNodeState {
    Locked,
    Available,
    Learned,
    Proposed,
}

impl OrbitNodeState {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Locked => "Locked",
            Self::Available => "Available",
            Self::Learned => "Learned",
            Self::Proposed => "Proposed",
        }
    }
}

/// Visual treatment of an undirected edge between two Orbit nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OrbitLinkState {
    Inactive,
    ConnectingHint,
    Proposed,
    Confirmed,
}

/// Read-only or draft progression snapshot displayed by an Orbit view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OrbitViewData {
    pub(crate) mode: OrbitViewMode,
    pub(crate) confirmed_ranks: SkillRanks,
    pub(crate) proposed_ranks: SkillRanks,
    pub(crate) attributes: AttributeRanks,
    pub(crate) level: Level,
}

#[cfg_attr(
    all(not(test), not(feature = "smoke")),
    allow(
        dead_code,
        reason = "constructors and accessors are consumed by Character (#797), sleep allocation (#798), tests, and desktop capture"
    )
)]
impl OrbitViewData {
    /// Build a read-only view from confirmed ranks, permanent attributes, and level.
    pub(crate) fn read_only(
        confirmed_ranks: SkillRanks,
        attributes: AttributeRanks,
        level: Level,
    ) -> Self {
        let proposed_ranks = confirmed_ranks.clone();
        Self {
            mode: OrbitViewMode::ReadOnly,
            confirmed_ranks,
            proposed_ranks,
            attributes,
            level,
        }
    }

    /// Build a draft preview directly from a shared [`AttributeAllocationDraft`].
    pub(crate) fn from_draft(draft: &AttributeAllocationDraft) -> Self {
        Self {
            mode: OrbitViewMode::Draft,
            confirmed_ranks: draft.starting_skills().clone(),
            proposed_ranks: draft.proposed_skills(),
            attributes: draft.proposed_ranks(),
            level: draft.projected_level(),
        }
    }

    pub(crate) fn effective_ranks(&self) -> &SkillRanks {
        match self.mode {
            OrbitViewMode::ReadOnly => &self.confirmed_ranks,
            OrbitViewMode::Draft => &self.proposed_ranks,
        }
    }

    pub(crate) fn remaining_skill_points(&self) -> u32 {
        available_skill_points(self.level, self.effective_ranks())
    }

    pub(crate) fn draft_spent_points(&self) -> u32 {
        match self.mode {
            OrbitViewMode::ReadOnly => 0,
            OrbitViewMode::Draft => self
                .proposed_ranks
                .spent_points()
                .saturating_sub(self.confirmed_ranks.spent_points()),
        }
    }

    pub(crate) fn confirmed_rank(&self, id: ContentId) -> u8 {
        self.confirmed_ranks.rank(id)
    }

    pub(crate) fn effective_rank(&self, id: ContentId) -> u8 {
        self.effective_ranks().rank(id)
    }

    pub(crate) fn added_draft_ranks(&self, id: ContentId) -> u8 {
        self.effective_rank(id)
            .saturating_sub(self.confirmed_rank(id))
    }
}

/// Evaluate the next-rank eligibility gate for `id` using the shared rules.
pub(crate) fn gate_for_skill(
    catalog: &Skills,
    data: &OrbitViewData,
    id: ContentId,
) -> NextRankGate {
    next_rank_gate(
        catalog,
        data.effective_ranks(),
        &data.attributes,
        data.level,
        id,
    )
}

/// Determine one node's primary state without duplicating purchase eligibility rules.
pub(crate) fn classify_node_state(
    catalog: &Skills,
    data: &OrbitViewData,
    id: ContentId,
) -> OrbitNodeState {
    if data.added_draft_ranks(id) > 0 {
        OrbitNodeState::Proposed
    } else if data.confirmed_rank(id) > 0 {
        OrbitNodeState::Learned
    } else if gate_for_skill(catalog, data, id).is_eligible() {
        OrbitNodeState::Available
    } else {
        OrbitNodeState::Locked
    }
}

/// Return the direct neighbours that could connect `selected` if it is
/// currently disconnected from the free centre.
pub(crate) fn connecting_neighbours_for(
    catalog: &Skills,
    data: &OrbitViewData,
    selected: OrbitTarget,
) -> BTreeSet<ContentId> {
    let OrbitTarget::Skill(id) = selected else {
        return BTreeSet::new();
    };
    let gate = gate_for_skill(catalog, data, id);
    let disconnected = gate
        .blockers
        .iter()
        .any(|blocker| matches!(blocker, SkillViolation::Disconnected { .. }));
    if !disconnected {
        return BTreeSet::new();
    }
    catalog.neighbours(id).into_iter().collect()
}

/// Classify an undirected edge between two targets for visual rendering.
pub(crate) fn classify_link_state(
    data: &OrbitViewData,
    from: OrbitTarget,
    to: OrbitTarget,
    selected: OrbitTarget,
    connecting: &BTreeSet<ContentId>,
) -> OrbitLinkState {
    let confirmed_connected = is_target_confirmed(data, from) && is_target_confirmed(data, to);
    if confirmed_connected {
        return OrbitLinkState::Confirmed;
    }
    let effective_connected = is_target_effective(data, from) && is_target_effective(data, to);
    if effective_connected && data.mode == OrbitViewMode::Draft {
        return OrbitLinkState::Proposed;
    }
    let hint_edge = match (from, to, selected) {
        (OrbitTarget::Skill(a), OrbitTarget::Skill(b), OrbitTarget::Skill(sel)) => {
            (a == sel && connecting.contains(&b)) || (b == sel && connecting.contains(&a))
        }
        _ => false,
    };
    if hint_edge {
        OrbitLinkState::ConnectingHint
    } else {
        OrbitLinkState::Inactive
    }
}

fn is_target_confirmed(data: &OrbitViewData, target: OrbitTarget) -> bool {
    match target {
        OrbitTarget::Centre => true,
        OrbitTarget::Skill(id) => data.confirmed_rank(id) > 0,
    }
}

fn is_target_effective(data: &OrbitViewData, target: OrbitTarget) -> bool {
    match target {
        OrbitTarget::Centre => true,
        OrbitTarget::Skill(id) => data.effective_rank(id) > 0,
    }
}

/// Short two-character uppercase monogram shown inside a node badge.
pub(crate) fn skill_monogram(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.len() >= 2 {
        let mut out = String::new();
        for word in words.iter().take(2) {
            if let Some(ch) = word.chars().find(|ch| ch.is_ascii_alphanumeric()) {
                out.push(ch.to_ascii_uppercase());
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    let chars: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .take(2)
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    if chars.is_empty() {
        "?".to_string()
    } else {
        chars
    }
}

/// Whether a modifier percentage represents a drawback for its target.
/// Lower spread, Power cost, and crafting cost are beneficial, while higher values hurt.
pub(crate) fn is_drawback_effect(target: SkillModifierTarget, percent: i32) -> bool {
    match target {
        SkillModifierTarget::RangedSpread
        | SkillModifierTarget::PowerCost
        | SkillModifierTarget::CraftingCost => percent > 0,
        SkillModifierTarget::MeleeDamage
        | SkillModifierTarget::MeleeReach
        | SkillModifierTarget::RangedDamage
        | SkillModifierTarget::MovementSpeed => percent < 0,
    }
}

/// Human-readable description for one typed effect plus its drawback flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OrbitEffectLine {
    pub(crate) text: String,
    pub(crate) is_drawback: bool,
}

fn format_modifier_target(target: SkillModifierTarget) -> &'static str {
    match target {
        SkillModifierTarget::MeleeDamage => "melee damage",
        SkillModifierTarget::MeleeReach => "melee reach",
        SkillModifierTarget::RangedDamage => "ranged damage",
        SkillModifierTarget::RangedSpread => "ranged spread",
        SkillModifierTarget::PowerCost => "Power Uumma cost",
        SkillModifierTarget::MovementSpeed => "movement speed",
        SkillModifierTarget::CraftingCost => "crafting ingredient cost",
    }
}

fn format_condition(condition: SkillCondition) -> &'static str {
    match condition {
        SkillCondition::Stationary => "while stationary",
        SkillCondition::Aiming => "while aiming",
        SkillCondition::WeaponHandedness(Handedness::OneHanded) => "with one-handed weapons",
        SkillCondition::WeaponHandedness(Handedness::TwoHanded) => "with two-handed weapons",
        SkillCondition::WeaponKind(WeaponKind::Spear) => "with a spear",
        SkillCondition::WeaponKind(WeaponKind::Staff) => "with a staff",
        SkillCondition::WeaponKind(WeaponKind::Shortsword) => "with a shortsword",
        SkillCondition::WeaponKind(WeaponKind::Musket) => "with a musket",
        SkillCondition::WeaponKind(WeaponKind::Pistol) => "with a pistol",
    }
}

pub(crate) fn describe_effect(
    effect: &SkillEffect,
    statuses: Option<&Statuses>,
) -> OrbitEffectLine {
    match effect {
        SkillEffect::Modifier {
            target,
            percent,
            conditions,
            ..
        } => {
            let is_drawback = is_drawback_effect(*target, *percent);
            let sign = if *percent > 0 { "+" } else { "" };
            let mut clause = format!("{sign}{percent}% {}", format_modifier_target(*target));
            if !conditions.is_empty() {
                let joined = conditions
                    .iter()
                    .copied()
                    .map(format_condition)
                    .collect::<Vec<_>>()
                    .join(", ");
                clause.push(' ');
                clause.push_str(&joined);
            }
            let text = if is_drawback {
                format!("Drawback: {clause}")
            } else {
                clause
            };
            OrbitEffectLine { text, is_drawback }
        }
        SkillEffect::TriggeredStatus { status, conditions } => {
            let name = statuses
                .and_then(|catalog| catalog.get(*status))
                .map_or_else(|| status.to_string(), |definition| definition.name.clone());
            let text = if conditions.is_empty() {
                format!("Confirmed hit grants {name}")
            } else {
                let joined = conditions
                    .iter()
                    .copied()
                    .map(format_condition)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("Confirmed hit {joined} grants {name}")
            };
            OrbitEffectLine {
                text,
                is_drawback: false,
            }
        }
    }
}

/// Target position in Y-up catalog layout coordinates.
pub(crate) fn target_position(catalog: &Skills, target: OrbitTarget) -> Vec2 {
    match target {
        OrbitTarget::Centre => Vec2::new(catalog.centre.x, catalog.centre.y),
        OrbitTarget::Skill(id) => catalog
            .get(id)
            .map_or(Vec2::new(catalog.centre.x, catalog.centre.y), |skill| {
                Vec2::new(skill.position.x, skill.position.y)
            }),
    }
}

/// Move selection from `current` in `direction`, preferring explicit graph
/// edges and falling back to a ±45-degree cone only when no edge aligns.
pub(crate) fn step_orbit_navigation(
    catalog: &Skills,
    current: OrbitTarget,
    direction: OrbitDirection,
) -> OrbitTarget {
    let origin = target_position(catalog, current);
    let dir = direction.unit_vec();
    let mut neighbours: Vec<OrbitTarget> = match current {
        OrbitTarget::Centre => catalog
            .centre_links
            .iter()
            .copied()
            .map(OrbitTarget::Skill)
            .collect(),
        OrbitTarget::Skill(id) => {
            let mut list: Vec<OrbitTarget> = catalog
                .neighbours(id)
                .into_iter()
                .map(OrbitTarget::Skill)
                .collect();
            if catalog.touches_centre(id) {
                list.push(OrbitTarget::Centre);
            }
            list
        }
    };
    neighbours.sort();
    neighbours.dedup();

    if let Some(best) = best_edge_candidate(catalog, origin, dir, &neighbours) {
        return best;
    }
    let mut all_targets: Vec<OrbitTarget> = Vec::with_capacity(catalog.skills.len() + 1);
    all_targets.push(OrbitTarget::Centre);
    all_targets.extend(catalog.ids().map(OrbitTarget::Skill));
    all_targets.retain(|&target| target != current);
    all_targets.sort();
    best_cone_candidate(catalog, origin, dir, &all_targets).unwrap_or(current)
}

fn best_edge_candidate(
    catalog: &Skills,
    origin: Vec2,
    dir: Vec2,
    candidates: &[OrbitTarget],
) -> Option<OrbitTarget> {
    let mut best: Option<(OrbitTarget, f32, f32)> = None;
    for &candidate in candidates {
        let delta = target_position(catalog, candidate) - origin;
        let dist = delta.length();
        if dist <= f32::EPSILON {
            continue;
        }
        let alignment = (delta / dist).dot(dir);
        if alignment < MIN_EDGE_ALIGNMENT {
            continue;
        }
        let replace = match best {
            None => true,
            Some((best_target, best_align, best_dist)) => {
                if (alignment - best_align).abs() <= ALIGNMENT_TIE_EPSILON {
                    if (dist - best_dist).abs() <= f32::EPSILON {
                        candidate < best_target
                    } else {
                        dist < best_dist
                    }
                } else {
                    alignment > best_align
                }
            }
        };
        if replace {
            best = Some((candidate, alignment, dist));
        }
    }
    best.map(|(target, _, _)| target)
}

fn best_cone_candidate(
    catalog: &Skills,
    origin: Vec2,
    dir: Vec2,
    candidates: &[OrbitTarget],
) -> Option<OrbitTarget> {
    let mut best: Option<(OrbitTarget, f32)> = None;
    for &candidate in candidates {
        let delta = target_position(catalog, candidate) - origin;
        let dist = delta.length();
        if dist <= f32::EPSILON {
            continue;
        }
        let alignment = (delta / dist).dot(dir);
        if alignment < FALLBACK_CONE_ALIGNMENT {
            continue;
        }
        let score = dist / alignment;
        let replace = match best {
            None => true,
            Some((best_target, best_score)) => {
                if (score - best_score).abs() <= f32::EPSILON {
                    candidate < best_target
                } else {
                    score < best_score
                }
            }
        };
        if replace {
            best = Some((candidate, score));
        }
    }
    best.map(|(target, _)| target)
}

/// One permanent attribute requirement line for a perk rank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OrbitRequirementLine {
    pub(crate) attribute: AttributeId,
    pub(crate) current: u8,
    pub(crate) required: u8,
    pub(crate) met: bool,
}

impl OrbitRequirementLine {
    pub(crate) fn label(&self) -> String {
        let status = if self.met { "Met" } else { "Missing" };
        format!(
            "{} {} / {} ({status})",
            self.attribute.name(),
            self.current,
            self.required
        )
    }
}

/// One rank entry in the detail pane's ordered rank ladder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OrbitRankDetail {
    pub(crate) rank: u8,
    pub(crate) status_label: &'static str,
    pub(crate) description: String,
    pub(crate) effects: Vec<OrbitEffectLine>,
    pub(crate) requirements: Vec<OrbitRequirementLine>,
}

/// Complete detail-pane snapshot for either the free centre or one catalog perk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OrbitDetailSnapshot {
    pub(crate) mode_banner: String,
    pub(crate) selected_callout: String,
    pub(crate) category_line: String,
    pub(crate) title: String,
    pub(crate) state: Option<OrbitNodeState>,
    pub(crate) state_badge: String,
    pub(crate) rank_headline: String,
    pub(crate) description: String,
    pub(crate) current_heading: String,
    pub(crate) current_description: String,
    pub(crate) current_effects: Vec<OrbitEffectLine>,
    pub(crate) proposed_heading: Option<String>,
    pub(crate) proposed_description: Option<String>,
    pub(crate) proposed_effects: Vec<OrbitEffectLine>,
    pub(crate) next_heading: String,
    pub(crate) next_description: String,
    pub(crate) next_effects: Vec<OrbitEffectLine>,
    pub(crate) skill_point_line: String,
    pub(crate) skill_point_met: bool,
    pub(crate) attribute_lines: Vec<OrbitRequirementLine>,
    pub(crate) connection_line: String,
    pub(crate) connection_met: bool,
    pub(crate) blocker_heading: &'static str,
    pub(crate) blocker_lines: Vec<String>,
    pub(crate) rank_ladder: Vec<OrbitRankDetail>,
    pub(crate) centre_entries: Vec<String>,
    pub(crate) owner_note: &'static str,
}

pub(crate) fn format_mode_banner(data: &OrbitViewData) -> String {
    let remaining = data.remaining_skill_points();
    let points_word = if remaining == 1 { "pt" } else { "pts" };
    let learned = data.confirmed_ranks.spent_points();
    match data.mode {
        OrbitViewMode::ReadOnly => format!(
            "Read-only  ·  Level {}  ·  {remaining} skill {points_word} banked  ·  {learned} confirmed",
            data.level.get()
        ),
        OrbitViewMode::Draft => {
            let proposed = data.draft_spent_points();
            format!(
                "Draft preview  ·  Level {}  ·  {remaining} skill {points_word} left  ·  {proposed} proposed",
                data.level.get()
            )
        }
    }
}

fn owner_note_for(mode: OrbitViewMode) -> &'static str {
    match mode {
        OrbitViewMode::ReadOnly => "Read-only inspection — rest at a bed to spend banked points.",
        OrbitViewMode::Draft => {
            "Draft preview — staged data only; purchases are applied by the rest screen."
        }
    }
}

fn rank_requirements(rank: &SkillRank, attributes: &AttributeRanks) -> Vec<OrbitRequirementLine> {
    rank.requirements
        .iter()
        .map(|req| {
            let current = attributes.rank(req.attribute);
            OrbitRequirementLine {
                attribute: req.attribute,
                current,
                required: req.minimum,
                met: current >= req.minimum,
            }
        })
        .collect()
}

fn rank_effects(rank: &SkillRank, statuses: Option<&Statuses>) -> Vec<OrbitEffectLine> {
    rank.effects
        .iter()
        .map(|effect| describe_effect(effect, statuses))
        .collect()
}

fn skill_display_name(catalog: &Skills, id: ContentId) -> String {
    catalog
        .get(id)
        .map_or_else(|| id.to_string(), |skill| skill.name.clone())
}

fn format_name_list(names: &[String]) -> String {
    names.join(", ")
}

fn build_blocker_lines(catalog: &Skills, gate: &NextRankGate) -> Vec<String> {
    let mut lines = Vec::new();
    for blocker in &gate.blockers {
        match blocker {
            SkillViolation::UnknownSkill(id) => lines.push(format!("Unknown perk: {id}.")),
            SkillViolation::RankAboveCap { max_rank, .. } => {
                lines.push(format!("Already at maximum rank ({max_rank})."));
            }
            SkillViolation::Overspent { spent, earned } => {
                lines.push(format!(
                    "Build overspent: {spent} spent with only {earned} earned."
                ));
            }
            SkillViolation::NoSkillPointsRemaining => {
                lines.push("Missing skill point: 0 remaining (need 1).".to_string());
            }
            SkillViolation::MissingAttribute {
                attribute,
                required,
                current,
                ..
            } => {
                lines.push(format!(
                    "Requires {} {required} (current permanent rank {current}).",
                    attribute.name()
                ));
            }
            SkillViolation::Disconnected { skill } => {
                let neighbours: Vec<String> = catalog
                    .neighbours(*skill)
                    .into_iter()
                    .map(|id| skill_display_name(catalog, id))
                    .collect();
                if neighbours.is_empty() {
                    lines.push("Not connected to the free centre.".to_string());
                } else {
                    lines.push(format!(
                        "Not connected to the centre — learn a connecting neighbour: {}.",
                        format_name_list(&neighbours)
                    ));
                }
            }
        }
    }
    lines
}

fn connection_summary(
    catalog: &Skills,
    data: &OrbitViewData,
    id: ContentId,
    gate: &NextRankGate,
) -> (String, bool) {
    if catalog.touches_centre(id) {
        return ("Connected directly to the free centre.".to_string(), true);
    }
    let neighbours = catalog.neighbours(id);
    let active_neighbours: Vec<String> = neighbours
        .iter()
        .copied()
        .filter(|&neighbour| data.effective_rank(neighbour) > 0)
        .map(|neighbour| skill_display_name(catalog, neighbour))
        .collect();
    let disconnected = gate
        .blockers
        .iter()
        .any(|blocker| matches!(blocker, SkillViolation::Disconnected { .. }));
    if !disconnected && !active_neighbours.is_empty() {
        (
            format!("Connected via: {}", format_name_list(&active_neighbours)),
            true,
        )
    } else if !disconnected {
        ("Connected to the free centre.".to_string(), true)
    } else {
        let names: Vec<String> = neighbours
            .into_iter()
            .map(|neighbour| skill_display_name(catalog, neighbour))
            .collect();
        (
            format!(
                "Disconnected — learn one neighbour to connect: {}",
                format_name_list(&names)
            ),
            false,
        )
    }
}

/// Build the full detail-pane snapshot for `selected`. Never mutates state or spends points.
pub(crate) fn build_orbit_detail(
    catalog: &Skills,
    statuses: Option<&Statuses>,
    data: &OrbitViewData,
    selected: OrbitTarget,
) -> OrbitDetailSnapshot {
    let mode_banner = format_mode_banner(data);
    let owner_note = owner_note_for(data.mode);
    match selected {
        OrbitTarget::Centre => build_centre_detail(catalog, data, mode_banner, owner_note),
        OrbitTarget::Skill(id) => {
            if let Some(skill) = catalog.get(id) {
                build_skill_detail(catalog, statuses, data, skill, mode_banner, owner_note)
            } else {
                build_centre_detail(catalog, data, mode_banner, owner_note)
            }
        }
    }
}

fn build_centre_detail(
    catalog: &Skills,
    data: &OrbitViewData,
    mode_banner: String,
    owner_note: &'static str,
) -> OrbitDetailSnapshot {
    let entry_names: Vec<String> = catalog
        .centre_links
        .iter()
        .copied()
        .map(|id| {
            let name = skill_display_name(catalog, id);
            let state = classify_node_state(catalog, data, id);
            let rank = data.effective_rank(id);
            let max_rank = catalog.get(id).map_or(0, SkillDefinition::max_rank);
            format!(
                "{name}  ({state_label}, {rank}/{max_rank})",
                state_label = state.label()
            )
        })
        .collect();
    let remaining = data.remaining_skill_points();
    OrbitDetailSnapshot {
        mode_banner,
        selected_callout: "Centre".to_string(),
        category_line: "Origin".to_string(),
        title: "Free Centre".to_string(),
        state: None,
        state_badge: "Free Entry".to_string(),
        rank_headline: "Costs 0 skill points".to_string(),
        description: "Starting hub for Melee, Ranged, Noncombat, and Powers. Every branch connects outward, and the hybrid ring links neighbouring branches in both directions.".to_string(),
        current_heading: "Branch Order".to_string(),
        current_description: "Melee (top), Ranged (right), Noncombat (bottom), Powers (left).".to_string(),
        current_effects: Vec::new(),
        proposed_heading: None,
        proposed_description: None,
        proposed_effects: Vec::new(),
        next_heading: "Available Budget".to_string(),
        next_description: format!(
            "{remaining} skill {} available. Each perk rank costs 1 skill point and checks permanent attribute minimums.",
            if remaining == 1 { "point" } else { "points" }
        ),
        next_effects: Vec::new(),
        skill_point_line: format!("{remaining} skill points remaining"),
        skill_point_met: remaining > 0,
        attribute_lines: Vec::new(),
        connection_line: "Always unlocked — choose any entry perk below.".to_string(),
        connection_met: true,
        blocker_heading: "Locked — missing requirements",
        blocker_lines: Vec::new(),
        rank_ladder: Vec::new(),
        centre_entries: entry_names,
        owner_note,
    }
}

fn build_skill_detail(
    catalog: &Skills,
    statuses: Option<&Statuses>,
    data: &OrbitViewData,
    skill: &SkillDefinition,
    mode_banner: String,
    owner_note: &'static str,
) -> OrbitDetailSnapshot {
    let category = classify_orbit_node(catalog, skill);
    let node_state = classify_node_state(catalog, data, skill.id);
    let gate = gate_for_skill(catalog, data, skill.id);
    let confirmed = data.confirmed_rank(skill.id);
    let effective = data.effective_rank(skill.id);
    let added = data.added_draft_ranks(skill.id);
    let max_rank = skill.max_rank();

    let rank_headline = if added > 0 {
        format!("Rank {confirmed} → {effective} / {max_rank}  (+{added} draft)")
    } else {
        format!("Rank {effective} / {max_rank}")
    };
    let state_badge = if usize::from(effective) >= max_rank {
        format!("{} (Max)", node_state.label())
    } else {
        node_state.label().to_string()
    };

    let (current_heading, current_description, current_effects) = if confirmed > 0 {
        let rank_def = &skill.ranks[usize::from(confirmed - 1).min(max_rank - 1)];
        let heading = if added > 0 {
            format!("Current Confirmed (Rank {confirmed})")
        } else {
            format!("Current Effect (Rank {confirmed})")
        };
        (
            heading,
            rank_def.description.clone(),
            rank_effects(rank_def, statuses),
        )
    } else {
        (
            "Current Effect".to_string(),
            "Not yet learned.".to_string(),
            Vec::new(),
        )
    };

    let (proposed_heading, proposed_description, proposed_effects) = if added > 0 {
        let rank_def = &skill.ranks[usize::from(effective - 1).min(max_rank - 1)];
        (
            Some(format!("Proposed in Draft (Rank {effective}, +{added})")),
            Some(rank_def.description.clone()),
            rank_effects(rank_def, statuses),
        )
    } else {
        (None, None, Vec::new())
    };

    let next_index = usize::from(effective);
    let (next_heading, next_description, next_effects, attribute_lines) =
        if let Some(next_rank_def) = skill.ranks.get(next_index) {
            (
                format!("Next Rank Effect (Rank {})", next_index + 1),
                next_rank_def.description.clone(),
                rank_effects(next_rank_def, statuses),
                rank_requirements(next_rank_def, &data.attributes),
            )
        } else {
            let max_rank_def = &skill.ranks[max_rank - 1];
            (
                "Next Rank Effect".to_string(),
                "Maximum rank reached.".to_string(),
                Vec::new(),
                rank_requirements(max_rank_def, &data.attributes),
            )
        };

    let remaining = data.remaining_skill_points();
    let (skill_point_line, skill_point_met) = if next_index >= max_rank {
        ("No further ranks to unlock.".to_string(), true)
    } else if remaining > 0 {
        (
            format!("Skill point: 1 needed ({remaining} remaining — Met)"),
            true,
        )
    } else {
        (
            "Skill point: 1 needed (0 remaining — Missing)".to_string(),
            false,
        )
    };

    let (connection_line, connection_met) = connection_summary(catalog, data, skill.id, &gate);
    let blocker_heading = if effective > 0 {
        "Next rank locked — missing requirements"
    } else {
        "Locked — missing requirements"
    };
    let blocker_lines = if next_index >= max_rank {
        Vec::new()
    } else {
        build_blocker_lines(catalog, &gate)
    };

    let rank_ladder = skill
        .ranks
        .iter()
        .enumerate()
        .map(|(index, rank_def)| {
            let rank_num = u8::try_from(index + 1).expect("rank index fits in u8");
            let status_label = if rank_num <= confirmed {
                "Confirmed"
            } else if rank_num <= effective {
                "Proposed"
            } else if index == next_index {
                if gate.is_eligible() {
                    "Next (Available)"
                } else {
                    "Next (Locked)"
                }
            } else {
                "Locked"
            };
            OrbitRankDetail {
                rank: rank_num,
                status_label,
                description: rank_def.description.clone(),
                effects: rank_effects(rank_def, statuses),
                requirements: rank_requirements(rank_def, &data.attributes),
            }
        })
        .collect();

    OrbitDetailSnapshot {
        mode_banner,
        selected_callout: skill.name.clone(),
        category_line: category.label(),
        title: skill.name.clone(),
        state: Some(node_state),
        state_badge,
        rank_headline,
        description: skill.description.clone(),
        current_heading,
        current_description,
        current_effects,
        proposed_heading,
        proposed_description,
        proposed_effects,
        next_heading,
        next_description,
        next_effects,
        skill_point_line,
        skill_point_met,
        attribute_lines,
        connection_line,
        connection_met,
        blocker_heading,
        blocker_lines,
        rank_ladder,
        centre_entries: Vec::new(),
        owner_note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::AttributeAllocationDraft,
        content::{
            ModifierPolicy, SkillBuilder, SkillsBuilder, test_conditional_modifier, test_modifier,
            test_requirement, test_skills,
        },
        skills::SkillRanks,
    };
    use std::collections::VecDeque;

    fn level(value: u32) -> Level {
        Level::new(value).expect("valid test level")
    }

    fn skill<'a>(catalog: &'a Skills, id: &str) -> &'a SkillDefinition {
        catalog
            .get(ContentId::new(id))
            .expect("catalog skill exists")
    }

    fn meeting_all(catalog: &Skills, id: &str, rank: u8) -> AttributeRanks {
        let mut attrs = AttributeRanks::default();
        let def = skill(catalog, id);
        for req in def
            .ranks
            .iter()
            .take(usize::from(rank))
            .flat_map(|r| &r.requirements)
        {
            if attrs.rank(req.attribute) < req.minimum {
                attrs = attrs.with_rank(req.attribute, req.minimum);
            }
        }
        attrs
    }

    fn below_all(def: &SkillDefinition, rank_index: usize) -> AttributeRanks {
        let mut attrs = AttributeRanks::default();
        for req in &def.ranks[rank_index].requirements {
            attrs = attrs.with_rank(req.attribute, req.minimum.saturating_sub(1).max(1));
        }
        attrs
    }

    fn dense_ring_catalog() -> Skills {
        SkillsBuilder::new()
            .centre(0.0, 0.0)
            .centre_links(&["m1", "r1", "n1", "p1"])
            .modifier_group(
                "dmg",
                SkillModifierTarget::MeleeDamage,
                ModifierPolicy::Additive,
            )
            .modifier_group(
                "spd",
                SkillModifierTarget::MovementSpeed,
                ModifierPolicy::Additive,
            )
            .skill(SkillBuilder::new("m1").position(0.0, 5.0).rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("m2").position(0.0, 10.0).rank(
                vec![test_requirement(AttributeId::Strength, 8)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 10)],
            ))
            .skill(SkillBuilder::new("mr").position(4.5, 4.5).rank(
                vec![
                    test_requirement(AttributeId::Strength, 8),
                    test_requirement(AttributeId::Marksmanship, 8),
                ],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("r1").position(5.0, 0.0).rank(
                vec![test_requirement(AttributeId::Marksmanship, 5)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("rn").position(4.5, -4.5).rank(
                vec![test_requirement(AttributeId::Marksmanship, 8)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("n1").position(0.0, -5.0).rank(
                vec![test_requirement(AttributeId::Endurance, 5)],
                vec![test_modifier(SkillModifierTarget::MovementSpeed, "spd", 5)],
            ))
            .skill(SkillBuilder::new("np").position(-4.5, -4.5).rank(
                vec![test_requirement(AttributeId::Endurance, 8)],
                vec![test_modifier(SkillModifierTarget::MovementSpeed, "spd", 5)],
            ))
            .skill(SkillBuilder::new("p1").position(-5.0, 0.0).rank(
                vec![test_requirement(AttributeId::Focus, 5)],
                vec![test_modifier(SkillModifierTarget::MovementSpeed, "spd", 5)],
            ))
            .skill(SkillBuilder::new("pm").position(-4.5, 4.5).rank(
                vec![test_requirement(AttributeId::Focus, 8)],
                vec![test_modifier(SkillModifierTarget::MovementSpeed, "spd", 5)],
            ))
            .link("m1", "m2")
            .link("m1", "mr")
            .link("mr", "r1")
            .link("r1", "rn")
            .link("rn", "n1")
            .link("n1", "np")
            .link("np", "p1")
            .link("p1", "pm")
            .link("pm", "m1")
            .build_validated()
    }

    #[test]
    fn classification_orders_all_four_branches_and_adjacent_hybrids() {
        let catalog = test_skills();
        let branches: BTreeSet<OrbitBranch> = catalog
            .skills
            .iter()
            .filter_map(|skill| match classify_orbit_node(catalog, skill) {
                OrbitCategory::Branch(branch) => Some(branch),
                OrbitCategory::Hybrid(..) => None,
            })
            .collect();
        assert_eq!(
            branches,
            OrbitBranch::VARIANTS.iter().copied().collect(),
            "all four branches must appear in the shipped Orbit graph"
        );
        let hybrids: Vec<_> = catalog
            .skills
            .iter()
            .filter_map(|skill| match classify_orbit_node(catalog, skill) {
                OrbitCategory::Hybrid(first, second) => Some((skill.id, first, second)),
                OrbitCategory::Branch(..) => None,
            })
            .collect();
        assert!(!hybrids.is_empty(), "shipped ring must expose hybrid perks");
        for (id, first, second) in hybrids {
            let first_index = OrbitBranch::VARIANTS
                .iter()
                .position(|&branch| branch == first)
                .expect("branch exists");
            let second_index = OrbitBranch::VARIANTS
                .iter()
                .position(|&branch| branch == second)
                .expect("branch exists");
            assert_eq!(
                (first_index + 1) % OrbitBranch::VARIANTS.len(),
                second_index,
                "hybrid {id} must connect clockwise neighbouring branches"
            );
            assert!(
                catalog.neighbours(id).len() >= 2,
                "hybrid {id} connects at least two neighbours"
            );
        }
    }

    /// Typed gate outcome expected for one case, independent of detail prose.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum ExpectedBlocker {
        NoPoints,
        MissingAttribute(AttributeId),
        Disconnected,
    }

    fn blocker_matches(blocker: &SkillViolation, expected: ExpectedBlocker) -> bool {
        match (blocker, expected) {
            (SkillViolation::NoSkillPointsRemaining, ExpectedBlocker::NoPoints) => true,
            (
                SkillViolation::MissingAttribute { attribute, .. },
                ExpectedBlocker::MissingAttribute(wanted),
            ) => *attribute == wanted,
            (SkillViolation::Disconnected { .. }, ExpectedBlocker::Disconnected) => true,
            _ => false,
        }
    }

    /// Pin one case's typed gate blockers, the 1:1 rendered blocker lines,
    /// and, when disconnected, the connecting neighbours named from the
    /// catalog.
    fn assert_typed_blockers(
        catalog: &Skills,
        data: &OrbitViewData,
        id: ContentId,
        expected_blockers: &[ExpectedBlocker],
        label: &str,
    ) {
        let gate = gate_for_skill(catalog, data, id);
        assert_eq!(
            gate.blockers.len(),
            expected_blockers.len(),
            "{label}: gate blockers {:?}",
            gate.blockers
        );
        for expected in expected_blockers {
            assert!(
                gate.blockers
                    .iter()
                    .any(|blocker| blocker_matches(blocker, *expected)),
                "{label}: expected {expected:?} blocker, gate: {:?}",
                gate.blockers
            );
        }
        let detail = build_orbit_detail(catalog, None, data, OrbitTarget::Skill(id));
        assert_eq!(
            detail.blocker_lines.len(),
            gate.blockers.len(),
            "{label}: one rendered blocker line per typed blocker"
        );
        if expected_blockers.contains(&ExpectedBlocker::Disconnected) {
            let neighbours: BTreeSet<ContentId> = catalog.neighbours(id).into_iter().collect();
            assert_eq!(
                connecting_neighbours_for(catalog, data, OrbitTarget::Skill(id)),
                neighbours,
                "{label}: connecting neighbours"
            );
            let blockers_joined = detail.blocker_lines.join("\n");
            for neighbour in &neighbours {
                let name = &catalog
                    .get(*neighbour)
                    .expect("neighbour exists in catalog")
                    .name;
                assert!(
                    blockers_joined.contains(name),
                    "{label}: blockers must name connecting neighbour '{name}', got:\n{blockers_joined}"
                );
            }
        }
    }

    #[test]
    fn node_states_and_blockers_cover_readonly_and_draft_cases() {
        let catalog = test_skills();
        let footwork = ContentId::new("footwork");
        let wide_sweep = ContentId::new("wide_sweep");
        let battlemage = ContentId::new("battlemage");
        let battlemage_def = skill(catalog, "battlemage");

        let attrs_for_entry = meeting_all(catalog, "footwork", 1);
        let attrs_low_hybrid = below_all(battlemage_def, 0);
        let mut combined_attrs = attrs_for_entry.clone();
        for req in &battlemage_def.ranks[0].requirements {
            combined_attrs =
                combined_attrs.with_rank(req.attribute, req.minimum.saturating_sub(1).max(1));
        }

        // Expected blockers are typed gate outcomes, not detail prose;
        // attribute and neighbour identities are read from the catalog so
        // display-name or copy tuning cannot break this test.
        let battlemage_attrs: Vec<AttributeId> = battlemage_def.ranks[0]
            .requirements
            .iter()
            .map(|req| req.attribute)
            .collect();
        let missing_battlemage_attrs: Vec<ExpectedBlocker> = battlemage_attrs
            .iter()
            .map(|&attribute| ExpectedBlocker::MissingAttribute(attribute))
            .collect();
        let mut low_hybrid_blockers = missing_battlemage_attrs.clone();
        low_hybrid_blockers.push(ExpectedBlocker::Disconnected);
        let mut combined_blockers = vec![ExpectedBlocker::NoPoints];
        combined_blockers.extend(missing_battlemage_attrs.iter().copied());
        combined_blockers.push(ExpectedBlocker::Disconnected);

        let cases = [
            (
                "missing skill point only",
                OrbitViewData::read_only(SkillRanks::default(), attrs_for_entry.clone(), level(1)),
                footwork,
                OrbitNodeState::Locked,
                Some(vec![ExpectedBlocker::NoPoints]),
            ),
            (
                "entry available when point and attrs met",
                OrbitViewData::read_only(SkillRanks::default(), attrs_for_entry.clone(), level(2)),
                footwork,
                OrbitNodeState::Available,
                Some(vec![]),
            ),
            (
                "confirmed rank reads learned",
                OrbitViewData::read_only(
                    SkillRanks::default().with_rank(footwork, 1),
                    attrs_for_entry.clone(),
                    level(4),
                ),
                footwork,
                OrbitNodeState::Learned,
                None,
            ),
            (
                "disconnected hybrid with met attributes names neighbours",
                OrbitViewData::read_only(
                    SkillRanks::default(),
                    meeting_all(catalog, "battlemage", 1),
                    level(2),
                ),
                battlemage,
                OrbitNodeState::Locked,
                Some(vec![ExpectedBlocker::Disconnected]),
            ),
            (
                "hybrid missing attributes and disconnected reports both",
                OrbitViewData::read_only(SkillRanks::default(), attrs_low_hybrid, level(2)),
                battlemage,
                OrbitNodeState::Locked,
                Some(low_hybrid_blockers),
            ),
            (
                "combined no point and low attributes",
                OrbitViewData::read_only(SkillRanks::default(), combined_attrs, level(1)),
                battlemage,
                OrbitNodeState::Locked,
                Some(combined_blockers),
            ),
        ];

        for (label, data, id, expected_state, expected_blockers) in cases {
            assert_eq!(
                classify_node_state(catalog, &data, id),
                expected_state,
                "{label}"
            );
            if let Some(expected_blockers) = expected_blockers {
                assert_typed_blockers(catalog, &data, id, &expected_blockers, label);
            }
        }

        // Draft mode distinguishes Proposed from Learned without altering confirmed ranks.
        let mut draft = AttributeAllocationDraft::new_with_skills(
            meeting_all(catalog, "wide_sweep", 1),
            1,
            SkillRanks::default().with_rank(footwork, 1),
            level(6),
            catalog,
        )
        .expect("draft setup valid");
        draft
            .buy_skill(catalog, wide_sweep)
            .expect("wide_sweep purchase valid");
        let draft_data = OrbitViewData::from_draft(&draft);
        assert_eq!(
            classify_node_state(catalog, &draft_data, footwork),
            OrbitNodeState::Learned
        );
        assert_eq!(
            classify_node_state(catalog, &draft_data, wide_sweep),
            OrbitNodeState::Proposed
        );
        let detail = build_orbit_detail(catalog, None, &draft_data, OrbitTarget::Skill(wide_sweep));
        assert!(detail.proposed_heading.is_some());
        assert_eq!(draft_data.added_draft_ranks(wide_sweep), 1);
        assert_eq!(draft_data.confirmed_rank(wide_sweep), 0);
        assert_eq!(draft_data.effective_rank(wide_sweep), 1);

        // Learned rank 1 with locked rank 2 exposes the next-rank blocker.
        let footwork_def = skill(catalog, "footwork");
        let r2_req = footwork_def.ranks[1].requirements[0];
        let capped_low = AttributeRanks::default().with_rank(r2_req.attribute, r2_req.minimum - 1);
        let learned_data = OrbitViewData::read_only(
            SkillRanks::default().with_rank(footwork, 1),
            capped_low,
            level(4),
        );
        let detail = build_orbit_detail(catalog, None, &learned_data, OrbitTarget::Skill(footwork));
        assert_eq!(
            classify_node_state(catalog, &learned_data, footwork),
            OrbitNodeState::Learned
        );
        assert!(
            detail
                .blocker_lines
                .iter()
                .any(|line| line.contains(&format!(
                    "{} {}",
                    r2_req.attribute.name(),
                    r2_req.minimum
                ))),
            "locked rank 2 must report its requirement: {:?}",
            detail.blocker_lines
        );
    }

    #[test]
    fn drawback_detection_covers_all_targets() {
        for (target, positive_is_drawback) in [
            (SkillModifierTarget::MeleeDamage, false),
            (SkillModifierTarget::MeleeReach, false),
            (SkillModifierTarget::RangedDamage, false),
            (SkillModifierTarget::MovementSpeed, false),
            (SkillModifierTarget::RangedSpread, true),
            (SkillModifierTarget::PowerCost, true),
            (SkillModifierTarget::CraftingCost, true),
        ] {
            assert_eq!(
                is_drawback_effect(target, 10),
                positive_is_drawback,
                "{target:?} +10%"
            );
            assert_eq!(
                is_drawback_effect(target, -10),
                !positive_is_drawback,
                "{target:?} -10%"
            );
        }

        // Synthetic effects pin the drawback flag `describe_effect` carries;
        // the rendered prefix is presentation and intentionally unasserted,
        // and no shipped perk's tuning is assumed.
        let conditional_drawback = describe_effect(
            &test_conditional_modifier(
                SkillModifierTarget::MovementSpeed,
                "movement_speed",
                -15,
                vec![SkillCondition::Aiming],
            ),
            None,
        );
        assert!(conditional_drawback.is_drawback);
        let conditional_benefit = describe_effect(
            &test_conditional_modifier(
                SkillModifierTarget::MeleeDamage,
                "melee_damage",
                15,
                vec![SkillCondition::Aiming],
            ),
            None,
        );
        assert!(!conditional_benefit.is_drawback);
    }

    #[test]
    fn directional_navigation_reaches_every_node_and_loops_the_hybrid_ring() {
        for (label, catalog) in [
            ("shipped", test_skills().clone()),
            ("dense", dense_ring_catalog()),
        ] {
            let mut visited = BTreeSet::new();
            let mut queue = VecDeque::new();
            visited.insert(OrbitTarget::Centre);
            queue.push_back(OrbitTarget::Centre);
            while let Some(current) = queue.pop_front() {
                for direction in [
                    OrbitDirection::Up,
                    OrbitDirection::Down,
                    OrbitDirection::Left,
                    OrbitDirection::Right,
                ] {
                    let next = step_orbit_navigation(&catalog, current, direction);
                    if visited.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
            let expected_count = catalog.skills.len() + 1;
            assert_eq!(
                visited.len(),
                expected_count,
                "{label}: BFS from centre via cardinal navigation must reach every node"
            );
        }

        // Explicitly traverse from centre around the shipped hybrid ring and back.
        let catalog = test_skills();
        let sequence = [
            (
                OrbitDirection::Up,
                OrbitTarget::Skill(ContentId::new("footwork")),
            ),
            (
                OrbitDirection::Right,
                OrbitTarget::Skill(ContentId::new("close_quarters")),
            ),
            (
                OrbitDirection::Right,
                OrbitTarget::Skill(ContentId::new("skirmisher")),
            ),
            (
                OrbitDirection::Down,
                OrbitTarget::Skill(ContentId::new("split_shot")),
            ),
            (
                OrbitDirection::Down,
                OrbitTarget::Skill(ContentId::new("take_aim")),
            ),
            (
                OrbitDirection::Down,
                OrbitTarget::Skill(ContentId::new("on_the_move")),
            ),
            (
                OrbitDirection::Down,
                OrbitTarget::Skill(ContentId::new("hunter")),
            ),
            (
                OrbitDirection::Left,
                OrbitTarget::Skill(ContentId::new("batch_work")),
            ),
            (
                OrbitDirection::Left,
                OrbitTarget::Skill(ContentId::new("gatherer")),
            ),
            (
                OrbitDirection::Left,
                OrbitTarget::Skill(ContentId::new("surveyor")),
            ),
            (
                OrbitDirection::Left,
                OrbitTarget::Skill(ContentId::new("alchemist")),
            ),
            (
                OrbitDirection::Up,
                OrbitTarget::Skill(ContentId::new("composure")),
            ),
            (
                OrbitDirection::Up,
                OrbitTarget::Skill(ContentId::new("concentration")),
            ),
            (
                OrbitDirection::Up,
                OrbitTarget::Skill(ContentId::new("still_focus")),
            ),
            (
                OrbitDirection::Up,
                OrbitTarget::Skill(ContentId::new("battlemage")),
            ),
            (
                OrbitDirection::Right,
                OrbitTarget::Skill(ContentId::new("wide_sweep")),
            ),
            (
                OrbitDirection::Right,
                OrbitTarget::Skill(ContentId::new("footwork")),
            ),
            (OrbitDirection::Down, OrbitTarget::Centre),
        ];
        let mut current = OrbitTarget::Centre;
        for (direction, expected) in sequence {
            current = step_orbit_navigation(catalog, current, direction);
            assert_eq!(current, expected, "stepping {direction:?}");
        }
    }
}
