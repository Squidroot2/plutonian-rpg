//! Pure spatial projection and responsive layout calculations for the Orbit
//! graph canvas (#796).

use super::model::{OrbitBranch, OrbitTarget, classify_orbit_node};
use bevy::prelude::*;
use plutonian_game::content::{ContentId, Skills};
use std::collections::BTreeMap;

/// View width below which the Orbit view stacks the detail pane beneath the
/// graph canvas instead of placing them side by side.
pub(crate) const ORBIT_COMPACT_WIDTH_PX: f32 = 720.0;
const MIN_NODE_DIAMETER_PX: f32 = 22.0;
const MAX_NODE_DIAMETER_PX: f32 = 38.0;
/// Node cap on a canvas at least [`LARGE_CANVAS_PX`] on both sides, such as
/// the full-screen skill tree.
const LARGE_NODE_DIAMETER_PX: f32 = 56.0;
const LARGE_CANVAS_PX: f32 = 600.0;
const NODE_GAP_FACTOR: f32 = 0.64;
const HARD_OVERLAP_FACTOR: f32 = 0.88;
const MAX_RANK_PIP_CLEARANCE_PX: f32 = 12.0;
const SIDE_LABEL_WIDTH_PX: f32 = 58.0;
const TOP_BOTTOM_LABEL_WIDTH_PX: f32 = 88.0;
const BRANCH_LABEL_HEIGHT_PX: f32 = 16.0;
const BRANCH_LABEL_MARGIN_PX: f32 = 4.0;

pub(crate) fn is_compact_orbit_width(width_px: f32) -> bool {
    width_px < ORBIT_COMPACT_WIDTH_PX
}

/// Projected canvas coordinates for the free centre, every skill node, guide
/// rings, and the four ordered branch headers.
#[derive(Clone, Debug)]
pub(crate) struct OrbitProjection {
    pub(crate) canvas_size: Vec2,
    pub(crate) centre_px: Vec2,
    pub(crate) node_positions: BTreeMap<ContentId, Vec2>,
    pub(crate) node_diameter_px: f32,
    pub(crate) entry_ring_radius_px: f32,
    pub(crate) hybrid_ring_radius_px: Option<f32>,
    pub(crate) branch_labels: [(OrbitBranch, Vec2); 4],
}

impl OrbitProjection {
    /// Compute a uniform, aspect-preserving projection that maps Y-up catalog
    /// units into Y-down UI pixels inside `canvas_size`.
    pub(crate) fn compute(catalog: &Skills, canvas_size: Vec2) -> Option<Self> {
        if canvas_size.x <= 1.0 || canvas_size.y <= 1.0 {
            return None;
        }
        let centre = Vec2::new(catalog.centre.x, catalog.centre.y);
        let (mut min_pos, mut max_pos) = (centre, centre);
        for skill in &catalog.skills {
            let p = Vec2::new(skill.position.x, skill.position.y);
            min_pos = min_pos.min(p);
            max_pos = max_pos.max(p);
        }
        let max_diameter = if canvas_size.min_element() >= LARGE_CANVAS_PX {
            LARGE_NODE_DIAMETER_PX
        } else {
            MAX_NODE_DIAMETER_PX
        };
        // Keep the larger nodes clear of the branch labels.
        let growth = (max_diameter - MAX_NODE_DIAMETER_PX) * 0.5;
        let span = (max_pos - min_pos).max(Vec2::ONE);
        let bounds_center = (min_pos + max_pos) * 0.5;

        let inset_x = (BRANCH_LABEL_MARGIN_PX + SIDE_LABEL_WIDTH_PX + 28.0 + growth)
            .min(canvas_size.x * 0.24);
        let inset_top = (BRANCH_LABEL_MARGIN_PX + BRANCH_LABEL_HEIGHT_PX + 26.0 + growth)
            .min(canvas_size.y * 0.22);
        let inset_bottom = (BRANCH_LABEL_MARGIN_PX + BRANCH_LABEL_HEIGHT_PX + 34.0 + growth)
            .min(canvas_size.y * 0.26);
        let available = Vec2::new(
            (canvas_size.x - inset_x * 2.0).max(1.0),
            (canvas_size.y - inset_top - inset_bottom).max(1.0),
        );
        let scale = (available.x / span.x).min(available.y / span.y);
        let plot_center = Vec2::new(canvas_size.x * 0.5, inset_top + available.y * 0.5);

        let project = |p: Vec2| -> Vec2 {
            Vec2::new(
                (p.x - bounds_center.x) * scale + plot_center.x,
                -(p.y - bounds_center.y) * scale + plot_center.y,
            )
        };

        let centre_px = project(centre);
        let mut node_positions = BTreeMap::new();
        let mut all_points = Vec::with_capacity(catalog.skills.len() + 1);
        all_points.push(centre_px);
        for skill in &catalog.skills {
            let projected = project(Vec2::new(skill.position.x, skill.position.y));
            node_positions.insert(skill.id, projected);
            all_points.push(projected);
        }

        let min_pair = min_pairwise_distance(&all_points).unwrap_or(max_diameter * 2.0);
        let desired = (min_pair * NODE_GAP_FACTOR).clamp(MIN_NODE_DIAMETER_PX, max_diameter);
        let node_diameter_px = desired.min(min_pair * HARD_OVERLAP_FACTOR).max(6.0);

        let entry_ring_radius_px = mean_radius(
            centre_px,
            catalog
                .centre_links
                .iter()
                .filter_map(|id| node_positions.get(id).copied()),
        )
        .unwrap_or(node_diameter_px * 2.0);

        let hybrid_ring_radius_px = mean_radius(
            centre_px,
            catalog.skills.iter().filter_map(|skill| {
                classify_orbit_node(catalog, skill)
                    .is_hybrid()
                    .then(|| node_positions.get(&skill.id).copied())
                    .flatten()
            }),
        );

        let branch_labels = compute_branch_labels(canvas_size, centre_px);

        Some(Self {
            canvas_size,
            centre_px,
            node_positions,
            node_diameter_px,
            entry_ring_radius_px,
            hybrid_ring_radius_px,
            branch_labels,
        })
    }

    pub(crate) fn position_of(&self, target: OrbitTarget) -> Option<Vec2> {
        match target {
            OrbitTarget::Centre => Some(self.centre_px),
            OrbitTarget::Skill(id) => self.node_positions.get(&id).copied(),
        }
    }

    pub(crate) fn label_rect_top_left(&self, branch: OrbitBranch) -> Vec2 {
        let (_, center) = self
            .branch_labels
            .iter()
            .find(|(candidate, _)| *candidate == branch)
            .copied()
            .expect("every orbit branch has a label anchor");
        let size = self.label_size_for(branch);
        Vec2::new(
            (center.x - size.x * 0.5).clamp(0.0, (self.canvas_size.x - size.x).max(0.0)),
            (center.y - size.y * 0.5).clamp(0.0, (self.canvas_size.y - size.y).max(0.0)),
        )
    }

    pub(crate) fn label_size_for(&self, branch: OrbitBranch) -> Vec2 {
        let width = match branch {
            OrbitBranch::Powers | OrbitBranch::Ranged => SIDE_LABEL_WIDTH_PX,
            OrbitBranch::Melee | OrbitBranch::Noncombat => TOP_BOTTOM_LABEL_WIDTH_PX,
        };
        Vec2::new(width, BRANCH_LABEL_HEIGHT_PX)
    }

    pub(crate) fn rank_pip_offset_y(&self) -> f32 {
        self.node_diameter_px * 0.5 + MAX_RANK_PIP_CLEARANCE_PX * 0.5
    }
}

fn min_pairwise_distance(points: &[Vec2]) -> Option<f32> {
    let mut best: Option<f32> = None;
    for (index, &left) in points.iter().enumerate() {
        for &right in &points[index + 1..] {
            let dist = left.distance(right);
            best = Some(best.map_or(dist, |current| current.min(dist)));
        }
    }
    best
}

fn mean_radius(centre: Vec2, points: impl Iterator<Item = Vec2>) -> Option<f32> {
    let mut sum = 0.0f32;
    let mut count = 0u32;
    for point in points {
        sum += point.distance(centre);
        count += 1;
    }
    if count == 0 {
        None
    } else {
        Some(sum / f32::from(u16::try_from(count).expect("node count fits in u16")))
    }
}

fn compute_branch_labels(canvas_size: Vec2, centre_px: Vec2) -> [(OrbitBranch, Vec2); 4] {
    let top_y = BRANCH_LABEL_MARGIN_PX + BRANCH_LABEL_HEIGHT_PX * 0.5;
    let bottom_y =
        (canvas_size.y - BRANCH_LABEL_MARGIN_PX - BRANCH_LABEL_HEIGHT_PX * 0.5).max(top_y);
    let left_x = BRANCH_LABEL_MARGIN_PX + SIDE_LABEL_WIDTH_PX * 0.5;
    let right_x = (canvas_size.x - BRANCH_LABEL_MARGIN_PX - SIDE_LABEL_WIDTH_PX * 0.5).max(left_x);
    [
        (OrbitBranch::Melee, Vec2::new(centre_px.x, top_y)),
        (OrbitBranch::Ranged, Vec2::new(right_x, centre_px.y)),
        (OrbitBranch::Noncombat, Vec2::new(centre_px.x, bottom_y)),
        (OrbitBranch::Powers, Vec2::new(left_x, centre_px.y)),
    ]
}

/// Pure check confirming that no two projected nodes (including centre) overlap.
#[cfg(test)]
pub(crate) fn check_no_node_overlap(projection: &OrbitProjection) -> Result<(), String> {
    let mut entries: Vec<(OrbitTarget, Vec2)> =
        Vec::with_capacity(projection.node_positions.len() + 1);
    entries.push((OrbitTarget::Centre, projection.centre_px));
    entries.extend(
        projection
            .node_positions
            .iter()
            .map(|(&id, &pos)| (OrbitTarget::Skill(id), pos)),
    );
    for (index, &(left_target, left_pos)) in entries.iter().enumerate() {
        for &(right_target, right_pos) in &entries[index + 1..] {
            let dist = left_pos.distance(right_pos);
            if dist + 0.01 < projection.node_diameter_px {
                return Err(format!(
                    "{left_target:?} at {left_pos} overlaps {right_target:?} at {right_pos} (dist {dist:.2} < diameter {:.2})",
                    projection.node_diameter_px
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_game::attributes::AttributeId;
    use plutonian_game::content::{
        ModifierPolicy, SkillBuilder, SkillModifierTarget, SkillsBuilder, test_modifier,
        test_requirement, test_skills,
    };

    fn dense_catalog() -> Skills {
        SkillsBuilder::new()
            .centre(0.0, 0.0)
            .centre_links(&["m1", "r1", "n1", "p1"])
            .modifier_group(
                "dmg",
                SkillModifierTarget::MeleeDamage,
                ModifierPolicy::Additive,
            )
            .skill(SkillBuilder::new("m1").position(0.0, 5.0).rank(
                vec![test_requirement(AttributeId::Strength, 5)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("m2").position(-2.0, 8.5).rank(
                vec![test_requirement(AttributeId::Strength, 8)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("m3").position(2.0, 8.5).rank(
                vec![test_requirement(AttributeId::Strength, 8)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("mr").position(5.0, 5.0).rank(
                vec![test_requirement(AttributeId::Strength, 8)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("r1").position(5.0, 0.0).rank(
                vec![test_requirement(AttributeId::Marksmanship, 5)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("rn").position(5.0, -5.0).rank(
                vec![test_requirement(AttributeId::Marksmanship, 8)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("n1").position(0.0, -5.0).rank(
                vec![test_requirement(AttributeId::Endurance, 5)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("np").position(-5.0, -5.0).rank(
                vec![test_requirement(AttributeId::Endurance, 8)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("p1").position(-5.0, 0.0).rank(
                vec![test_requirement(AttributeId::Focus, 5)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .skill(SkillBuilder::new("pm").position(-5.0, 5.0).rank(
                vec![test_requirement(AttributeId::Focus, 8)],
                vec![test_modifier(SkillModifierTarget::MeleeDamage, "dmg", 5)],
            ))
            .link("m1", "m2")
            .link("m1", "m3")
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
    fn projection_keeps_nodes_in_bounds_non_overlapping_and_branches_ordered() {
        let dense = dense_catalog();
        let cases = [
            (Vec2::new(1280.0, 800.0), 1.0_f32),
            (Vec2::new(1920.0, 1080.0), 1.0),
            (Vec2::new(1280.0, 800.0), 1.25),
            (Vec2::new(1280.0, 800.0), 1.5),
            (Vec2::new(640.0, 704.0), 1.0),
            (Vec2::new(640.0, 704.0), 1.25),
        ];
        for (catalog_name, catalog) in [("shipped", test_skills()), ("dense", &dense)] {
            for (window_size, ui_scale) in cases {
                let logical_size = window_size / ui_scale;
                let compact = is_compact_orbit_width(logical_size.x);
                let canvas_size = if compact {
                    Vec2::new(logical_size.x - 24.0, (logical_size.y - 180.0) * 0.55)
                } else {
                    Vec2::new((logical_size.x - 40.0) * 0.58, logical_size.y - 140.0)
                };
                let projection = OrbitProjection::compute(catalog, canvas_size)
                    .expect("valid canvas computes a projection");
                let radius = projection.node_diameter_px * 0.5;
                for target in std::iter::once(OrbitTarget::Centre)
                    .chain(catalog.ids().map(OrbitTarget::Skill))
                {
                    let pos = projection
                        .position_of(target)
                        .expect("every target has a projected position");
                    assert!(
                        pos.x - radius >= -0.5
                            && pos.x + radius <= canvas_size.x + 0.5
                            && pos.y - radius >= -0.5
                            && pos.y + radius <= canvas_size.y + 0.5,
                        "{catalog_name} at {window_size} scale {ui_scale}: {target:?} at {pos} (r={radius}) escaped {canvas_size}"
                    );
                }
                check_no_node_overlap(&projection).unwrap_or_else(|error| {
                    panic!(
                        "{catalog_name} at {window_size} scale {ui_scale} must not overlap: {error}"
                    )
                });
                let melee = projection.label_rect_top_left(OrbitBranch::Melee);
                let ranged = projection.label_rect_top_left(OrbitBranch::Ranged);
                let noncombat = projection.label_rect_top_left(OrbitBranch::Noncombat);
                let powers = projection.label_rect_top_left(OrbitBranch::Powers);
                assert!(melee.y < noncombat.y, "Melee above Noncombat");
                assert!(powers.x < ranged.x, "Powers left of Ranged");
                let pip_clearance = projection.rank_pip_offset_y() + 6.0;
                for target in std::iter::once(OrbitTarget::Centre)
                    .chain(catalog.ids().map(OrbitTarget::Skill))
                {
                    let pos = projection
                        .position_of(target)
                        .expect("every target has a projected position");
                    let node_min = Vec2::new(pos.x - radius, pos.y - radius);
                    let node_max = Vec2::new(
                        pos.x + radius,
                        pos.y
                            + if target == OrbitTarget::Centre {
                                radius
                            } else {
                                pip_clearance
                            },
                    );
                    for &(branch, _) in &projection.branch_labels {
                        let label_min = projection.label_rect_top_left(branch);
                        let label_max = label_min + projection.label_size_for(branch);
                        let overlaps = node_min.x < label_max.x
                            && node_max.x > label_min.x
                            && node_min.y < label_max.y
                            && node_max.y > label_min.y;
                        assert!(
                            !overlaps,
                            "{catalog_name} at {window_size} scale {ui_scale}: {target:?} ({node_min}..{node_max}) overlaps {branch:?} ({label_min}..{label_max})"
                        );
                    }
                }
                if window_size.x < ORBIT_COMPACT_WIDTH_PX
                    || ui_scale >= 1.5 && window_size.x <= 1080.0
                {
                    assert!(compact, "narrow width must select compact stacked mode");
                }
            }
        }
    }
}
