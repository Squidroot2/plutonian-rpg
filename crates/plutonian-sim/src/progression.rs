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

const TRAIL_AND_RELAY_STEPS: usize = 6;

struct RouteStep {
    id: ContentId,
    quest: Option<QuestId>,
    note: String,
}

fn route_steps(quests: &QuestCatalog) -> Vec<RouteStep> {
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
    let cavern_requirement = quests
        .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
        .expect("shipped cavern defeat requirement");
    let cavern_goal = usize::try_from(cavern_requirement.threshold).expect("threshold fits usize");
    for (index, &id) in cavern_requirement.placements.iter().enumerate() {
        let required = index < cavern_goal;
        steps.push(RouteStep {
            id,
            quest: (index + 1 == cavern_goal).then_some(CONTAIN_THE_HUSHCAPS),
            note: if required {
                format!(
                    "Cavern Hushcap {index}/{goal}{report}",
                    index = index + 1,
                    goal = cavern_goal,
                    report = if index + 1 == cavern_goal {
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
    steps
}

struct RouteTotals {
    configured_kill_xp: u64,
    awarded_kill_xp: u64,
    quest_xp: u64,
    level: Level,
    progress: String,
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

pub(crate) fn write_route(
    out: &mut String,
    placements: &Placements,
    enemies: &Enemies,
    quests: &QuestCatalog,
) -> Result<(), String> {
    out.push_str(
        "\n### Main quest route XP\n\n\
         The route covers the trail, Old Relay, and all eight cavern Hushcaps; the first five Hushcaps complete the required defeat objective (the quest's completion XP is added there as shorthand for the report to Nemi that follows it in play) and the last three are optional.\n\
         Kills are counted as available along the route, whether or not a player must fight them.\n\
         Kill XP uses the level falloff at the level reached when each encounter dies, and quest completion XP is added at its route step.\n\n\
         | Step | Encounter | Enemy | Configured kill XP | Quest XP | Awarded kill XP | Level after | XP toward next |\n\
         |---:|---|---|---:|---:|---:|---:|---:|\n",
    );
    let mut progress = CharacterProgress::default();
    let mut xp = Experience::default();
    let mut configured_kill_xp = 0_u64;
    let mut awarded_kill_xp = 0_u64;
    let mut quest_xp_total = 0_u64;
    let mut level_ups = Vec::new();
    let mut main_totals = None;
    let steps = route_steps(quests);
    let main_route_steps = TRAIL_AND_RELAY_STEPS
        + usize::try_from(
            quests
                .defeat_requirement(CONTAIN_THE_HUSHCAPS, CONTAIN_THE_HUSHCAPS_DEFEAT_OBJECTIVE)
                .expect("shipped cavern defeat requirement")
                .threshold,
        )
        .expect("threshold fits usize");
    for (index, step) in steps.iter().enumerate() {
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
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            index + 1,
            step.note,
            definition.name(),
            definition.xp(),
            quest_award,
            kill_award,
            progress.level.get(),
            xp_progress(xp, progress.level),
        ));
        if progress.level > previous_level {
            for level in (previous_level.get() + 1)..=progress.level.get() {
                level_ups.push(format!(
                    "level {level} after step {} ({})",
                    index + 1,
                    step.note
                ));
            }
        }
        if index + 1 == main_route_steps {
            main_totals = Some(RouteTotals {
                configured_kill_xp,
                awarded_kill_xp,
                quest_xp: quest_xp_total,
                level: progress.level,
                progress: xp_progress(xp, progress.level),
            });
        }
    }
    let all_totals = RouteTotals {
        configured_kill_xp,
        awarded_kill_xp,
        quest_xp: quest_xp_total,
        level: progress.level,
        progress: xp_progress(xp, progress.level),
    };
    out.push('\n');
    if let Some(main) = main_totals {
        write_route_totals(out, "Main route through the five-Hushcap objective", &main);
    }
    write_route_totals(
        out,
        "All listed encounters (adds three optional cavern Hushcaps)",
        &all_totals,
    );
    out.push_str("**Level-ups:** ");
    if level_ups.is_empty() {
        out.push_str("none on this route.");
    } else {
        out.push_str(&level_ups.join("; "));
        out.push('.');
    }
    out.push('\n');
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
    use plutonian_content::{AreaId, EnemyArchetype, test_support::test_placements};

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
