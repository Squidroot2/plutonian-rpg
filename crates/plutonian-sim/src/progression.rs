//! The modeled main-quest route: which placed encounters a player can
//! clear in order, and the XP each kill and quest completion awards.
//!
//! Resolution starts from the exact placement on the route, so an enemy
//! definition reports its own name, XP, and level even when another
//! definition shares its archetype, and the placement class picks the
//! reward policy the game spawns for that encounter.

use plutonian_content::{
    CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE, ContentId, EncounterClass,
    Enemies, EnemyDefinition, LAST_LIGHT, Level, OLD_RELAY, PlacedEncounter, Placements,
    QuestCatalog, QuestId,
};
use plutonian_game::{
    experience::{Experience, ExperienceReward},
    player::CharacterProgress,
};

struct RouteStep {
    id: ContentId,
    quest: Option<QuestId>,
    note: String,
}

/// The curated route plus the milestones derived from the *Contain the
/// Hushcaps* defeat requirement: how many listed cavern Hushcaps the
/// objective requires, and the step whose modeled kill stands in for the
/// report to Nemi that completes the quest in play.
struct RoutePlan {
    steps: Vec<RouteStep>,
    required_hushcaps: usize,
    listed_hushcaps: usize,
    /// Zero-based index of the threshold step: the last required cavern
    /// Hushcap, where completion XP is awarded and main-route totals are
    /// captured.
    milestone_step: usize,
}

impl RoutePlan {
    fn optional_hushcaps(&self) -> usize {
        self.listed_hushcaps - self.required_hushcaps
    }

    fn description(&self) -> String {
        let listed = if self.listed_hushcaps == 1 {
            "the cavern Hushcap".to_owned()
        } else {
            format!("all {} cavern Hushcaps", self.listed_hushcaps)
        };
        let required = if self.required_hushcaps == 1 {
            "the first Hushcap completes".to_owned()
        } else {
            format!("the first {} Hushcaps complete", self.required_hushcaps)
        };
        let optional = match self.optional_hushcaps() {
            0 => " and every listed Hushcap is required".to_owned(),
            1 => " and the last one is optional".to_owned(),
            count => format!(" and the last {count} are optional"),
        };
        format!(
            "The route covers the trail, Old Relay, and {listed}; {required} the required \
             defeat objective (the quest's completion XP is added there as shorthand for \
             the report to Nemi that follows it in play){optional}."
        )
    }

    fn main_route_label(&self) -> String {
        let label = format!(
            "Main route through the {}-Hushcap objective",
            self.required_hushcaps
        );
        if self.optional_hushcaps() == 0 {
            format!(
                "{label} (all listed Hushcaps are required, so this matches the all-listed totals below)"
            )
        } else {
            label
        }
    }

    fn all_listed_label(&self) -> String {
        match self.optional_hushcaps() {
            0 => "All listed encounters (no optional cavern Hushcaps, so this matches the \
                 main-route totals above)"
                .to_owned(),
            1 => "All listed encounters (adds one optional cavern Hushcap)".to_owned(),
            count => format!("All listed encounters (adds {count} optional cavern Hushcaps)"),
        }
    }
}

/// Build the route plan from the catalog's one defeat requirement for
/// *Contain the Hushcaps*. The requirement already carries the effective
/// threshold (an omitted count requires every listed placement), so the
/// raw condition syntax is never interpreted here.
fn route_plan(quests: &QuestCatalog) -> Result<RoutePlan, String> {
    let (cavern_placements, threshold, _window) = quests
        .defeat_requirement_ref(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
        .ok_or_else(|| {
            format!(
                "quest {CONTAIN_THE_HUSHCAPS} objective \
                 {CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE} has no defeat requirement in the \
                 quest catalog"
            )
        })?;
    if cavern_placements.is_empty() {
        return Err(format!(
            "quest {CONTAIN_THE_HUSHCAPS} objective \
             {CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE} names no cavern Hushcap placements"
        ));
    }
    let required = usize::try_from(threshold).map_err(|_| {
        format!(
            "quest {CONTAIN_THE_HUSHCAPS} objective \
             {CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE} defeat threshold {threshold} does not fit"
        )
    })?;
    if required == 0 || required > cavern_placements.len() {
        return Err(format!(
            "quest {CONTAIN_THE_HUSHCAPS} objective \
             {CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE} requires {threshold} of {} listed \
             cavern Hushcap placements",
            cavern_placements.len()
        ));
    }
    let mut steps = vec![
        RouteStep {
            id: ContentId::new("near_trail_worm"),
            quest: None,
            note: "Trail".to_owned(),
        },
        RouteStep {
            id: ContentId::new("far_trail_worm"),
            quest: None,
            note: "Trail".to_owned(),
        },
        RouteStep {
            id: ContentId::new("cavern_worm"),
            quest: Some(LAST_LIGHT),
            note: "Core cavern, then return to Nemi".to_owned(),
        },
        RouteStep {
            id: ContentId::new("relay_roach"),
            quest: None,
            note: "Old Relay".to_owned(),
        },
        RouteStep {
            id: ContentId::new("relay_junction_worm"),
            quest: None,
            note: "Old Relay".to_owned(),
        },
        RouteStep {
            id: ContentId::new("relay_archive_hushcap"),
            quest: Some(OLD_RELAY),
            note: "Old Relay archive (optional kill)".to_owned(),
        },
    ];
    let milestone_step = steps.len() + required - 1;
    for (index, &id) in cavern_placements.iter().enumerate() {
        let threshold_step = index + 1 == required;
        steps.push(RouteStep {
            id,
            quest: threshold_step.then_some(CONTAIN_THE_HUSHCAPS),
            note: if index < required {
                format!(
                    "Cavern Hushcap {index}/{required}{report}",
                    index = index + 1,
                    report = if threshold_step {
                        // The quest completes at the report to Nemi that
                        // follows this defeat, not at the defeat itself.
                        ", then report to Nemi"
                    } else {
                        ""
                    },
                )
            } else {
                format!("Optional cavern Hushcap {}", index + 1)
            },
        });
    }
    Ok(RoutePlan {
        steps,
        required_hushcaps: required,
        listed_hushcaps: cavern_placements.len(),
        milestone_step,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RouteTotals {
    configured_kill_xp: u64,
    awarded_kill_xp: u64,
    quest_xp: u64,
    level: Level,
    progress: String,
}

struct RouteRow {
    #[allow(
        dead_code,
        reason = "row identity and hand-in are read by simulator tests"
    )]
    id: ContentId,
    #[allow(
        dead_code,
        reason = "row identity and hand-in are read by simulator tests"
    )]
    quest: Option<QuestId>,
    note: String,
    enemy_name: String,
    configured_xp: u16,
    quest_xp: u64,
    awarded_xp: u64,
    level_after: Level,
    progress: String,
}

struct RouteRun {
    rows: Vec<RouteRow>,
    main_totals: RouteTotals,
    all_totals: RouteTotals,
    level_ups: Vec<String>,
}

/// The placed encounter and enemy definition a route step names, resolved
/// through the placements catalog (never the archetype representative) and
/// the placed definition ID.
fn route_encounter<'a>(
    placements: &'a Placements,
    enemies: &'a Enemies,
    id: ContentId,
) -> Result<(&'a PlacedEncounter, &'a EnemyDefinition), String> {
    let placement = placements
        .encounters()
        .find(|entry| entry.id == id)
        .ok_or_else(|| {
            format!("main route encounter {id} is missing from the placements catalog")
        })?;
    let definition = enemies.get(placement.enemy).map_err(|error| {
        format!(
            "main route encounter {id} names missing enemy definition {}: {error}",
            placement.enemy
        )
    })?;
    Ok((placement, definition))
}

/// The reward policy the game spawns for this placement's class, at the
/// placed definition's own XP and level.
fn route_reward(placement: &PlacedEncounter, definition: &EnemyDefinition) -> ExperienceReward {
    match placement.class() {
        EncounterClass::Disposable => {
            ExperienceReward::disposable(definition.xp(), definition.level())
        }
        EncounterClass::Consequential => ExperienceReward::new(definition.xp()),
    }
}

fn route_totals(
    configured_kill_xp: u64,
    awarded_kill_xp: u64,
    quest_xp: u64,
    xp: Experience,
    level: Level,
) -> RouteTotals {
    RouteTotals {
        configured_kill_xp,
        awarded_kill_xp,
        quest_xp,
        level,
        progress: xp_progress(xp, level),
    }
}

/// Play the plan through one progression, capturing the main totals right
/// after the milestone award and the all-listed totals at the end, so the
/// optional kills after the milestone extend the same progression.
fn simulate_route(
    plan: &RoutePlan,
    placements: &Placements,
    enemies: &Enemies,
    quests: &QuestCatalog,
) -> Result<RouteRun, String> {
    let mut progress = CharacterProgress::default();
    let mut xp = Experience::default();
    let mut configured_kill_xp = 0_u64;
    let mut awarded_kill_xp = 0_u64;
    let mut quest_xp_total = 0_u64;
    let mut level_ups = Vec::new();
    let mut rows = Vec::with_capacity(plan.steps.len());
    let mut main_totals = None;
    for (index, step) in plan.steps.iter().enumerate() {
        let (placement, definition) = route_encounter(placements, enemies, step.id)?;
        // The modeled kill credits the player, so the reward is evaluated
        // at the pre-kill level exactly as a player-caused defeat awards it.
        let kill_award = route_reward(placement, definition).amount_at(progress.level);
        let quest_award = step
            .quest
            .map(|id| quest_xp(quests, id))
            .transpose()?
            .unwrap_or(0);
        let previous_level = progress.level;
        xp.gain(kill_award + quest_award, &mut progress);
        configured_kill_xp += u64::from(definition.xp());
        awarded_kill_xp += kill_award;
        quest_xp_total += quest_award;
        let progress_after = xp_progress(xp, progress.level);
        rows.push(RouteRow {
            id: step.id,
            quest: step.quest,
            note: step.note.clone(),
            enemy_name: definition.name().to_owned(),
            configured_xp: definition.xp(),
            quest_xp: quest_award,
            awarded_xp: kill_award,
            level_after: progress.level,
            progress: progress_after,
        });
        if progress.level > previous_level {
            for level in (previous_level.get() + 1)..=progress.level.get() {
                level_ups.push(format!(
                    "level {level} after step {} ({})",
                    index + 1,
                    step.note
                ));
            }
        }
        if index == plan.milestone_step {
            main_totals = Some(route_totals(
                configured_kill_xp,
                awarded_kill_xp,
                quest_xp_total,
                xp,
                progress.level,
            ));
        }
    }
    let all_totals = route_totals(
        configured_kill_xp,
        awarded_kill_xp,
        quest_xp_total,
        xp,
        progress.level,
    );
    // The plan's milestone is always a step, so the snapshot was captured.
    let main_totals = main_totals.expect("milestone step is part of the route");
    Ok(RouteRun {
        rows,
        main_totals,
        all_totals,
        level_ups,
    })
}

pub(crate) fn write_route(
    out: &mut String,
    placements: &Placements,
    enemies: &Enemies,
    quests: &QuestCatalog,
) -> Result<(), String> {
    // Render into a local buffer first: a failed route leaves `out`
    // untouched instead of trailing a partial table behind the error.
    let plan = route_plan(quests)?;
    let run = simulate_route(&plan, placements, enemies, quests)?;
    let mut rendered = format!(
        "\n### Main quest route XP\n\n{}\n\
         Kills are counted as available along the route, whether or not a player must fight them.\n\
         Kill XP uses the level falloff at the level reached when each encounter dies, and quest completion XP is added at its route step.\n\n\
         | Step | Encounter | Enemy | Configured kill XP | Quest XP | Awarded kill XP | Level after | XP toward next |\n\
         |---:|---|---|---:|---:|---:|---:|---:|\n",
        plan.description()
    );
    for (index, row) in run.rows.iter().enumerate() {
        rendered.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            index + 1,
            row.note,
            row.enemy_name,
            row.configured_xp,
            row.quest_xp,
            row.awarded_xp,
            row.level_after.get(),
            row.progress,
        ));
    }
    rendered.push('\n');
    write_route_totals(&mut rendered, &plan.main_route_label(), &run.main_totals);
    write_route_totals(&mut rendered, &plan.all_listed_label(), &run.all_totals);
    rendered.push_str("**Level-ups:** ");
    if run.level_ups.is_empty() {
        rendered.push_str("none on this route.");
    } else {
        rendered.push_str(&run.level_ups.join("; "));
        rendered.push('.');
    }
    rendered.push('\n');
    out.push_str(&rendered);
    Ok(())
}

fn quest_xp(quests: &QuestCatalog, id: QuestId) -> Result<u64, String> {
    quests
        .completion_xp(id)
        .map(u64::from)
        .ok_or_else(|| format!("quest {id} is missing from the quest catalog"))
}

fn xp_progress(xp: Experience, level: Level) -> String {
    Experience::required(level).map_or_else(
        || "max level".to_owned(),
        |required| format!("{} / {required}", xp.0),
    )
}

fn write_route_totals(out: &mut String, label: &str, totals: &RouteTotals) {
    out.push_str(&format!(
        "**{label}:** {} configured kill XP, {} awarded kill XP after falloff, {} quest XP; reaches level {} with {} toward the next level.\n\n",
        totals.configured_kill_xp, totals.awarded_kill_xp, totals.quest_xp, totals.level.get(), totals.progress,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use plutonian_content::{
        AreaId, EnemyArchetype, QuestDefinition,
        test_support::{defeat_fixture_quest, test_placements},
    };

    fn fixture_enemies() -> Enemies {
        ron::from_str(
            r#"[(
                id: "ice_worm",
                level: 1,
                name: "Canonical Fixture Worm",
                health: 10,
                xp: 35,
                loot: [],
                behavior: Worm(
                    speed_mps: 1.0,
                    bite: (range_m: 1.0, windup_seconds: 0.5, recovery_seconds: 0.5, damage: 10),
                ),
            ), (
                id: "fixture_worm",
                level: 2,
                name: "Alternate Fixture Worm",
                health: 10,
                xp: 80,
                loot: [],
                behavior: Worm(
                    speed_mps: 1.0,
                    bite: (range_m: 1.0, windup_seconds: 0.5, recovery_seconds: 0.5, damage: 10),
                ),
            )]"#,
        )
        .expect("fixture worms parse")
    }

    fn simple_fixture_quest(id: &str) -> QuestDefinition {
        defeat_fixture_quest(
            id,
            "SessionStart",
            r#"(id: "prep", title: "Prep", directions: "Go.",
                transitions: [(when: SessionStart, to: Complete)])"#,
        )
    }

    /// A small quest catalog whose *Contain the Hushcaps* defeat goal
    /// names `cavern` with the authored `count` (zero omits the count, so
    /// every listed placement is required).
    fn fixture_quests(cavern: &[&str], count: u32) -> QuestCatalog {
        let placements = cavern
            .iter()
            .map(|id| format!("\"{id}\""))
            .collect::<Vec<_>>()
            .join(", ");
        let contain = defeat_fixture_quest(
            "contain_the_hushcaps",
            "SessionStart",
            &format!(
                r#"(id: "{CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE}", title: "Defeat Hushcaps",
                    directions: "Defeat the cavern Hushcaps.",
                    transitions: [(when: Defeated(placements: [{placements}], count: {count}, window: FromQuestStart), to: Complete)])"#
            ),
        );
        let mut quests = QuestCatalog::default();
        quests.quests_mut().push(simple_fixture_quest("last_light"));
        quests.quests_mut().push(simple_fixture_quest("old_relay"));
        quests.quests_mut().push(contain);
        quests
    }

    fn fixture_placements(ids: &[ContentId]) -> Placements {
        let mut placements = Placements::default();
        for &id in ids {
            placements.encounters_mut().push(PlacedEncounter {
                id,
                enemy: ContentId::new("fixture_worm"),
                area: AreaId::NivalisBasin,
                position_local: [0.0, 0.0, 0.0],
                yaw_degrees: 0.0,
                consequential: false,
                chamber: None,
                defense_group: None,
                speaker: None,
            });
        }
        placements
    }

    #[test]
    fn route_plan_derives_order_milestone_and_counts_from_the_catalog() {
        let cavern = ["fixture_cavern_a", "fixture_cavern_b", "fixture_cavern_c"];
        let prefix = [
            "near_trail_worm",
            "far_trail_worm",
            "cavern_worm",
            "relay_roach",
            "relay_junction_worm",
            "relay_archive_hushcap",
        ];
        // (authored count, effective required); the listed count is
        // `cavern.len()` in every row.
        for (count, required) in [(2, 2), (0, 3), (1, 1)] {
            let quests = fixture_quests(&cavern, count);
            let plan = route_plan(&quests).expect("fixture defeat requirement builds a plan");
            assert_eq!(plan.required_hushcaps, required, "count {count}");
            assert_eq!(plan.listed_hushcaps, cavern.len(), "count {count}");
            assert_eq!(
                plan.optional_hushcaps(),
                cavern.len() - required,
                "count {count}"
            );

            let ids: Vec<ContentId> = plan.steps.iter().map(|step| step.id).collect();
            let expected: Vec<ContentId> = prefix
                .iter()
                .chain(cavern.iter())
                .map(|id| ContentId::new(id))
                .collect();
            assert_eq!(ids, expected, "authored order, count {count}");
            assert_eq!(
                plan.milestone_step,
                prefix.len() + required - 1,
                "count {count}"
            );
            let milestone = &plan.steps[plan.milestone_step];
            assert_eq!(milestone.id, ContentId::new(cavern[required - 1]));
            assert_eq!(milestone.quest, Some(CONTAIN_THE_HUSHCAPS));
            // The milestone carries the final required numbering
            // (`required/required`), and no other step does.
            let final_numbering = format!("{required}/{required}");
            assert_eq!(
                plan.steps
                    .iter()
                    .filter(|step| step.note.contains(&final_numbering))
                    .count(),
                1,
                "count {count}: {}",
                milestone.note
            );
            assert_eq!(
                plan.steps
                    .iter()
                    .filter(|step| step.quest == Some(CONTAIN_THE_HUSHCAPS))
                    .count(),
                1,
                "exactly one completion step, count {count}"
            );

            // The generated text carries the counts; assert those and
            // the branch structure, not the exact wording.
            let main_label = plan.main_route_label();
            assert!(
                main_label.contains(&required.to_string()),
                "count {count}: {main_label}"
            );
            let all_label = plan.all_listed_label();
            if plan.optional_hushcaps() > 1 {
                assert!(
                    all_label.contains(&plan.optional_hushcaps().to_string()),
                    "count {count}: {all_label}"
                );
            }
            if plan.optional_hushcaps() == 0 {
                assert!(
                    !all_label
                        .chars()
                        .any(|character| character.is_ascii_digit()),
                    "count {count}: {all_label}"
                );
            }
            let description = plan.description();
            assert!(
                description.contains(&cavern.len().to_string()),
                "count {count}: {description}"
            );
            if required > 1 {
                assert!(
                    description.contains(&required.to_string()),
                    "count {count}: {description}"
                );
            }
        }

        // With nothing optional, the main label gains a qualifier beyond
        // the plain objective label for the same required count, so the
        // totals' equality is visible; the one-optional all-listed label
        // is a third, distinct shape from both.
        let zero_optional =
            route_plan(&fixture_quests(&cavern, 0)).expect("all-required fixture builds a plan");
        let one_optional = route_plan(&fixture_quests(
            &[
                "fixture_cavern_a",
                "fixture_cavern_b",
                "fixture_cavern_c",
                "fixture_cavern_d",
            ],
            3,
        ))
        .expect("one-optional fixture builds a plan");
        assert_eq!(
            one_optional.required_hushcaps,
            zero_optional.required_hushcaps
        );
        assert_eq!(one_optional.optional_hushcaps(), 1);
        assert!(
            zero_optional
                .main_route_label()
                .starts_with(&one_optional.main_route_label())
        );
        assert!(zero_optional.main_route_label().len() > one_optional.main_route_label().len());
        assert_ne!(
            zero_optional.all_listed_label(),
            one_optional.all_listed_label()
        );
    }

    #[test]
    fn route_plan_rejects_missing_or_unusable_defeat_requirements() {
        let mut without_defeat = QuestCatalog::default();
        without_defeat
            .quests_mut()
            .push(simple_fixture_quest("contain_the_hushcaps"));
        for (label, quests) in [
            ("empty catalog", QuestCatalog::default()),
            ("objective without a defeat goal", without_defeat),
            (
                "threshold beyond the listed placements",
                fixture_quests(&["fixture_cavern_a"], 2),
            ),
        ] {
            let error = match route_plan(&quests) {
                Ok(_) => panic!("{label}: unusable requirement must fail"),
                Err(error) => error,
            };
            assert!(error.contains("contain_the_hushcaps"), "{label}: {error}");
            assert!(
                error.contains(CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
                "{label}: {error}"
            );
        }
    }

    #[test]
    fn simulate_route_awards_completion_once_at_the_milestone_and_bounds_main_totals() {
        let cavern = ["fixture_cavern_a", "fixture_cavern_b", "fixture_cavern_c"];
        for (count, required) in [(2, 2), (0, 3)] {
            let quests = fixture_quests(&cavern, count);
            let plan = route_plan(&quests).expect("fixture defeat requirement builds a plan");
            assert_eq!(plan.required_hushcaps, required, "count {count}");
            let ids: Vec<ContentId> = plan.steps.iter().map(|step| step.id).collect();
            let placements = fixture_placements(&ids);
            let run = simulate_route(&plan, &placements, &fixture_enemies(), &quests)
                .expect("fixture route simulates");

            assert_eq!(
                run.rows.iter().map(|row| row.id).collect::<Vec<_>>(),
                ids,
                "count {count}"
            );
            let contain_awards: Vec<&RouteRow> = run
                .rows
                .iter()
                .filter(|row| row.quest == Some(CONTAIN_THE_HUSHCAPS))
                .collect();
            assert_eq!(contain_awards.len(), 1, "count {count}");
            assert_eq!(
                run.rows[plan.milestone_step].quest,
                Some(CONTAIN_THE_HUSHCAPS)
            );
            let contain_xp = u64::from(
                quests
                    .completion_xp(CONTAIN_THE_HUSHCAPS)
                    .expect("fixture completion XP"),
            );
            assert_eq!(contain_awards[0].quest_xp, contain_xp, "count {count}");

            // Every quest hand-in on the route awards its catalog XP once,
            // and the optional tail after the milestone adds no quest XP.
            let expected_quest_xp: u64 = [LAST_LIGHT, OLD_RELAY, CONTAIN_THE_HUSHCAPS]
                .iter()
                .map(|id| {
                    u64::from(
                        quests
                            .completion_xp(*id)
                            .expect("fixture quest completion XP"),
                    )
                })
                .sum();
            assert_eq!(run.main_totals.quest_xp, expected_quest_xp, "count {count}");
            assert_eq!(run.all_totals.quest_xp, expected_quest_xp, "count {count}");

            // The main totals stop at the milestone; only the optional
            // rows after it separate them from the all-listed totals.
            let tail = &run.rows[plan.milestone_step + 1..];
            let tail_configured: u64 = tail.iter().map(|row| u64::from(row.configured_xp)).sum();
            let tail_awarded: u64 = tail.iter().map(|row| row.awarded_xp).sum();
            assert_eq!(
                run.main_totals.configured_kill_xp + tail_configured,
                run.all_totals.configured_kill_xp,
                "count {count}"
            );
            assert_eq!(
                run.main_totals.awarded_kill_xp + tail_awarded,
                run.all_totals.awarded_kill_xp,
                "count {count}"
            );
            if plan.optional_hushcaps() == 0 {
                assert_eq!(run.main_totals, run.all_totals, "count {count}");
            } else {
                assert!(
                    run.main_totals.configured_kill_xp < run.all_totals.configured_kill_xp,
                    "count {count}"
                );
            }
        }
    }

    #[test]
    fn write_route_leaves_output_unchanged_when_the_requirement_is_missing() {
        let mut out = "before".to_owned();
        let error = write_route(
            &mut out,
            &Placements::default(),
            &fixture_enemies(),
            &QuestCatalog::default(),
        )
        .expect_err("missing requirement must fail");
        assert_eq!(out, "before");
        assert!(error.contains("contain_the_hushcaps"), "{error}");
        assert!(
            error.contains(CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE),
            "{error}"
        );
    }

    #[test]
    fn route_lookup_uses_the_placed_definition_and_its_class_policy() {
        let enemies = fixture_enemies();
        let alternate = enemies
            .get(ContentId::new("fixture_worm"))
            .expect("alternate fixture worm exists");
        let canonical = enemies
            .get(EnemyArchetype::Worm.id())
            .expect("canonical fixture worm exists");
        assert_ne!(alternate.name(), canonical.name());
        assert_ne!(alternate.xp(), canonical.xp());
        assert_ne!(alternate.level(), canonical.level());

        let placed = |id: &str, enemy: ContentId, consequential: bool| PlacedEncounter {
            id: ContentId::new(id),
            enemy,
            area: AreaId::NivalisBasin,
            position_local: [0.0, 0.0, 0.0],
            yaw_degrees: 0.0,
            consequential,
            chamber: None,
            defense_group: None,
            speaker: None,
        };
        let alternate_id = ContentId::new("fixture_worm");
        let mut placements = test_placements().clone();
        placements
            .encounters_mut()
            .push(placed("fixture_route_disposable", alternate_id, false));
        placements
            .encounters_mut()
            .push(placed("fixture_route_consequential", alternate_id, true));
        placements.encounters_mut().push(placed(
            "fixture_route_missing_enemy",
            ContentId::new("missing_fixture_worm"),
            false,
        ));

        // Two levels above the alternate definition, so disposable falloff
        // applies and the two class policies must award differently.
        let player_level =
            Level::new(alternate.level().get() + 2).expect("falloff test level is valid");
        let mut awards = Vec::new();
        for (encounter, expected) in [
            (
                "fixture_route_disposable",
                ExperienceReward::disposable(alternate.xp(), alternate.level()),
            ),
            (
                "fixture_route_consequential",
                ExperienceReward::new(alternate.xp()),
            ),
        ] {
            let (placement, definition) =
                route_encounter(&placements, &enemies, ContentId::new(encounter))
                    .expect("fixture route encounter resolves");
            assert_eq!(definition.name(), alternate.name(), "{encounter}");
            assert_eq!(definition.xp(), alternate.xp(), "{encounter}");
            assert_eq!(definition.level(), alternate.level(), "{encounter}");
            let award = route_reward(placement, definition).amount_at(player_level);
            assert_eq!(
                award,
                expected.amount_at(player_level),
                "{encounter} at player level {}",
                player_level.get()
            );
            awards.push(award);
        }
        assert_ne!(awards[0], awards[1], "falloff must separate the policies");

        for (encounter, needles) in [
            (
                "fixture_route_missing_enemy",
                &["fixture_route_missing_enemy", "missing_fixture_worm"][..],
            ),
            ("missing_route_encounter", &["missing_route_encounter"][..]),
        ] {
            let error = match route_encounter(&placements, &enemies, ContentId::new(encounter)) {
                Ok(_) => panic!("unresolvable route encounter must fail"),
                Err(error) => error,
            };
            for needle in needles {
                assert!(error.contains(needle), "{needle}: {error}");
            }
        }
    }
}
