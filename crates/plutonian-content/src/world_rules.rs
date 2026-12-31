//! Declarative rules that drive persistent world state from validated conditions.
//!
//! A rule in `data/world/catalog.world.ron` names a shared
//! [`QuestPredicate`] and one existing world behavior.
//! Gameplay reconciles the desired state against its live journal.
//!
//! Each behavior has one ownership slot. Validation rejects two rules for
//! the same slot, so simultaneous assignments are diagnosed in the catalog
//! instead of being decided by system execution order; authors merge
//! conditions with `Any`/`All` instead of adding a second writer.

use crate::{
    FactCatalog, Locations, ModularCatalog, NpcId, NpcRole, NpcRouteId, Npcs, Placements,
    QuestCatalog, QuestPredicate, SourcePath,
};
use serde::Deserialize;
use std::{collections::BTreeMap, fmt};

crate::catalog_id!(
    /// A world rule's stable identity. Membership comes from the world rule
    /// catalog; rules own behavior slots, never saves or runtime entities.
    WorldRuleId
);

/// One existing world behavior a rule can assign. Adding a behavior means
/// adding a variant here, naming its ownership slot, and applying its
/// desired state in the owning feature's reconciler (route rules in
/// `sync_route_rules`, fixture rules in their feature's systems);
/// authors then select it in RON.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub enum WorldBehavior {
    /// While the rule holds and the NPC lives, the NPC walks the named
    /// patrol route from the placement catalog.
    NpcRoute { npc: NpcId, route: NpcRouteId },
    /// While the rule holds, the Crossing Inn auditor-room door stands open.
    // When a second door shares this behavior, generalize to DoorOpen { door: DoorId }
    // with one ownership slot per door. Keep open and closed poses on the fixture
    // so adding another door needs no new behavior variant or match arm.
    AuditorDoorOpen,
}

/// The single slot a behavior assignment occupies. Two rules naming the
/// same slot are a conflicting assignment, whatever their conditions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum BehaviorSlot {
    NpcRoute(NpcId),
    AuditorDoor,
}

impl fmt::Display for BehaviorSlot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NpcRoute(npc) => write!(formatter, "the route of {npc}"),
            Self::AuditorDoor => write!(formatter, "the auditor door at the Crossing Inn"),
        }
    }
}

impl WorldBehavior {
    const fn slot(self) -> BehaviorSlot {
        match self {
            Self::NpcRoute { npc, .. } => BehaviorSlot::NpcRoute(npc),
            Self::AuditorDoorOpen => BehaviorSlot::AuditorDoor,
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldRuleDefinition {
    id: WorldRuleId,
    when: QuestPredicate,
    applies: WorldBehavior,
    #[serde(skip)]
    source: SourcePath,
}

impl WorldRuleDefinition {
    pub fn id(&self) -> WorldRuleId {
        self.id
    }

    /// The condition under which the behavior applies.
    pub fn when(&self) -> &QuestPredicate {
        &self.when
    }
}

/// Validated rules linking quest conditions to existing world behaviors,
/// loaded from `data/world/catalog.world.ron`.
#[cfg_attr(
    feature = "bevy",
    derive(
        bevy_asset::Asset,
        bevy_reflect::TypePath,
        bevy_ecs::resource::Resource
    )
)]
#[derive(Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct WorldRules(Vec<WorldRuleDefinition>);

impl ModularCatalog for WorldRules {
    const PATH: &'static str = "world/catalog.world.ron";
    const EXTENSION: &'static str = "world.ron";

    fn set_source(&mut self, source: &SourcePath) {
        for rule in &mut self.0 {
            rule.source = source.clone();
        }
    }

    fn append(&mut self, later: Self) {
        self.0.extend(later.0);
    }

    fn validate_assembled(&self) -> Result<(), String> {
        self.validate()
    }
}

impl WorldRules {
    fn validate(&self) -> Result<(), String> {
        let mut ids: BTreeMap<WorldRuleId, &SourcePath> = BTreeMap::new();
        let mut owners: BTreeMap<BehaviorSlot, &WorldRuleDefinition> = BTreeMap::new();
        for rule in &self.0 {
            if let Some(first) = ids.insert(rule.id, &rule.source) {
                return Err(format!(
                    "{}: Duplicate world rule {} in {first} and {}",
                    rule.source, rule.id, rule.source
                ));
            }
            rule.when.validate_shape().map_err(|error| {
                format!(
                    "{}: World rule {} field when: {error}",
                    rule.source, rule.id
                )
            })?;
            let slot = rule.applies.slot();
            if let Some(first) = owners.insert(slot, rule) {
                return Err(format!(
                    "{}: World rule {} conflicts with {} ({}): both assign {slot}; \
                     one rule must own each behavior, so merge their conditions instead",
                    rule.source, rule.id, first.id, first.source
                ));
            }
        }
        // The auditor-door fixture must keep an owner: losing its rule
        // would silently freeze it instead of failing validation.
        // Route slots need no named owner — any placed civilian may
        // patrol, and having no route rule is a valid catalog.
        let slot = BehaviorSlot::AuditorDoor;
        if !owners.contains_key(&slot) {
            return Err(format!(
                "{}: The world rule catalog is missing a rule assigning {slot}",
                Self::PATH
            ));
        }
        Ok(())
    }

    /// The rule assigning the Crossing Inn auditor-room door, if the
    /// catalog makes one. Crossing's door reconciler owns applying it.
    pub fn auditor_door_rule(&self) -> Option<&WorldRuleDefinition> {
        self.0
            .iter()
            .find(|rule| rule.applies == WorldBehavior::AuditorDoorOpen)
    }

    /// Every patrol route assignment, in catalog order, with the rule
    /// making it. Validation allows at most one per NPC.
    pub fn route_assignments(
        &self,
    ) -> impl Iterator<Item = (NpcId, NpcRouteId, &WorldRuleDefinition)> {
        self.0.iter().filter_map(|rule| match rule.applies {
            WorldBehavior::NpcRoute { npc, route } => Some((npc, route, rule)),
            WorldBehavior::AuditorDoorOpen => None,
        })
    }

    /// Whether any rule assigns a patrol route to `npc`. Checkpoint
    /// restore reads this to restart calm patrollers at their authored
    /// post; it says nothing about whether the assigning rule's
    /// predicate currently holds.
    pub fn assigns_route_to(&self, npc: NpcId) -> bool {
        self.route_assignments()
            .any(|(assigned, ..)| assigned == npc)
    }

    /// Check every ID a rule borrows from the quest, NPC, fact, and
    /// placement catalogs. A route assignment must name a defined
    /// patrol route in the route's Area and a placed civilian who can
    /// walk it: guards hold posts instead, and people spawned by a
    /// dedicated mechanic have no placement to patrol from.
    pub fn validate_references(
        &self,
        quests: &QuestCatalog,
        npcs: &Npcs,
        facts: &FactCatalog,
        locations: &Locations,
        placements: &Placements,
    ) -> Result<(), String> {
        for rule in &self.0 {
            rule.when
                .validate(quests, npcs, facts, locations)
                .map_err(|error| {
                    format!(
                        "{}: World rule {} field when: {error}",
                        rule.source, rule.id
                    )
                })?;
            if let WorldBehavior::NpcRoute { npc, route } = rule.applies {
                if !npcs.contains(npc) {
                    return Err(format!(
                        "{}: World rule {} field applies.npc names unknown NPC {npc}",
                        rule.source, rule.id
                    ));
                }
                let Some(definition) = placements.npc_route(route) else {
                    return Err(format!(
                        "{}: World rule {} field applies.route names unknown patrol route {route}",
                        rule.source, rule.id
                    ));
                };
                if npcs.role(npc) != NpcRole::Civilian {
                    return Err(format!(
                        "{}: World rule {} field applies.npc: {npc} is a guard and cannot walk a patrol route; guards hold their posts",
                        rule.source, rule.id
                    ));
                }
                let Some(placement) = placements.npc_placement(npc) else {
                    return Err(format!(
                        "{}: World rule {} field applies.npc: {npc} has no placement to patrol from",
                        rule.source, rule.id
                    ));
                };
                if definition.area != npcs.area(npc) || definition.area != placement.area {
                    return Err(format!(
                        "{}: World rule {} field applies.route: patrol route {route} walks in {:?}, but {npc} lives and is placed in {:?}",
                        rule.source, rule.id, definition.area, placement.area
                    ));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        assemble, compose_from_root, parse_module,
        test_support::{read_shipped, shipped_data_root, test_npcs, test_placements},
    };

    fn parse(rules: &str) -> WorldRules {
        ron::from_str(rules).expect("fixture world rules parse")
    }

    fn shipped<T: ModularCatalog>() -> T {
        compose_from_root(&shipped_data_root()).expect("shipped catalog composes")
    }

    const ILO_RULE: &str = r#"(id: "ilo_rounds", when: QuestCompleted("waystone_repair"), applies: NpcRoute(npc: "ilo", route: "ilo_waystone_rounds"))"#;
    const DOOR_RULE: &str =
        r#"(id: "auditor_door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen)"#;

    #[test]
    fn shipped_rules_validate() {
        let rules: WorldRules = shipped();
        rules
            .validate_references(
                &shipped(),
                &test_npcs(),
                &shipped(),
                &read_shipped(),
                test_placements(),
            )
            .expect("shipped world rules reference shipped catalogs");
    }

    #[test]
    fn invalid_rules_are_rejected_naming_the_rule_and_field() {
        let cases: Vec<(&str, String, &[&str])> = vec![
            (
                "a duplicate rule ID",
                format!("[{ILO_RULE}, {ILO_RULE}]"),
                &["Duplicate world rule ilo_rounds"],
            ),
            (
                "two rules assigning Ilo's route",
                format!(
                    "[{ILO_RULE}, (id: \"ilo_again\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"ilo\", route: \"ilo_waystone_rounds\")), {DOOR_RULE}]"
                ),
                &["ilo_rounds", "ilo_again", "conflicts", "route of ilo"],
            ),
            (
                "an empty predicate",
                format!(
                    "[{ILO_RULE}, (id: \"auditor_door\", when: Any([]), applies: AuditorDoorOpen)]"
                ),
                &["auditor_door", "field when", "empty"],
            ),
            (
                "no rule owning the auditor door",
                format!("[{ILO_RULE}]"),
                &["missing a rule", "auditor door"],
            ),
        ];
        for (label, fixture, needles) in cases {
            let error = parse(&fixture)
                .validate()
                .expect_err("an invalid rule catalog must be rejected");
            for needle in needles {
                assert!(
                    error.contains(needle),
                    "{label} must name {needle}: {error}"
                );
            }
        }
    }

    #[test]
    fn rules_naming_unknown_targets_are_rejected_with_their_source() {
        let cases: Vec<(&str, String, &[&str])> = vec![
            (
                "an unknown fact",
                format!(
                    "[(id: \"ilo_rounds\", when: HasFact(\"missing_fact\"), applies: NpcRoute(npc: \"ilo\", route: \"ilo_waystone_rounds\")), {DOOR_RULE}]"
                ),
                &["ilo_rounds", "field when", "missing_fact"],
            ),
            (
                "an unknown route NPC",
                format!(
                    "[(id: \"ghost_rounds\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"nobody\", route: \"ilo_waystone_rounds\")), {DOOR_RULE}]"
                ),
                &["ghost_rounds", "applies.npc", "nobody"],
            ),
            (
                "an unknown predicate quest",
                format!(
                    "[(id: \"ilo_rounds\", when: QuestCompleted(\"missing_quest\"), applies: NpcRoute(npc: \"ilo\", route: \"ilo_waystone_rounds\")), {DOOR_RULE}]"
                ),
                &["ilo_rounds", "field when", "missing_quest"],
            ),
            (
                "an unknown patrol route",
                format!(
                    "[(id: \"ilo_rounds\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"ilo\", route: \"no_such_rounds\")), {DOOR_RULE}]"
                ),
                &["ilo_rounds", "applies.route", "no_such_rounds"],
            ),
            (
                "a route in another Area than its walker's",
                format!(
                    "[(id: \"aumer_rounds\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"aumer\", route: \"ilo_waystone_rounds\")), {DOOR_RULE}]"
                ),
                &[
                    "aumer_rounds",
                    "applies.route",
                    "ilo_waystone_rounds",
                    "aumer",
                ],
            ),
            (
                "a guard assigned to walk a patrol",
                format!(
                    "[(id: \"sella_rounds\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"sella\", route: \"ilo_waystone_rounds\")), {DOOR_RULE}]"
                ),
                &["sella_rounds", "applies.npc", "sella", "guard"],
            ),
            (
                "a civilian with no placement assigned to patrol",
                format!(
                    "[(id: \"nemi_rounds\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"nemi\", route: \"ilo_waystone_rounds\")), {DOOR_RULE}]"
                ),
                &["nemi_rounds", "applies.npc", "nemi", "no placement"],
            ),
        ];
        for (label, fixture, needles) in cases {
            let error = parse(&fixture)
                .validate_references(
                    &shipped(),
                    &test_npcs(),
                    &shipped(),
                    &read_shipped(),
                    test_placements(),
                )
                .expect_err("a rule with a dangling reference must be rejected");
            for needle in needles {
                assert!(
                    error.contains(needle),
                    "{label} must name {needle}: {error}"
                );
            }
        }
    }

    /// No route slot is mandatory: a catalog patrolling only another
    /// placed civilian (plus the auditor door) validates and assigns.
    #[test]
    fn a_catalog_patrolling_only_another_civilian_validates() {
        let rules = parse(
            r#"[
                (id: "innkeeper_rounds", when: QuestCompleted("waystone_repair"), applies: NpcRoute(npc: "innkeeper", route: "ilo_waystone_rounds")),
                (id: "auditor_door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen),
            ]"#,
        );
        rules.validate().expect("no Ilo route slot is required");
        rules
            .validate_references(
                &shipped(),
                &test_npcs(),
                &shipped(),
                &read_shipped(),
                test_placements(),
            )
            .expect("the innkeeper assignment references validate");
        assert!(rules.assigns_route_to(NpcId::Innkeeper));
        assert!(!rules.assigns_route_to(NpcId::Ilo));
    }

    /// A rule may name what a later module declares, and its own faults
    /// are reported against the module that authored it.
    #[test]
    fn module_references_resolve_forward_and_name_their_module() {
        let facts: FactCatalog = assemble(vec![
            parse_module("facts/first.fact.ron", br#"[]"#).expect("first facts parse"),
            parse_module(
                "facts/later.fact.ron",
                br#"[(id: "declared_later", description: "Declared later.")]"#,
            )
            .expect("later facts parse"),
        ])
        .expect("facts assemble");
        let rules = |route: &str| -> WorldRules {
            let walker = format!(
                r#"[(id: "ilo_rounds", when: HasFact("declared_later"), applies: NpcRoute(npc: "ilo", route: "{route}"))]"#
            );
            assemble(vec![
                parse_module("world/walkers.world.ron", walker.as_bytes())
                    .expect("walker rules parse"),
                parse_module("world/doors.world.ron", format!("[{DOOR_RULE}]").as_bytes())
                    .expect("door rules parse"),
            ])
            .expect("the door owner may come from a later module")
        };
        let validate = |rules: WorldRules| {
            rules.validate_references(
                &shipped(),
                &test_npcs(),
                &facts,
                &read_shipped(),
                test_placements(),
            )
        };
        validate(rules("ilo_waystone_rounds")).expect("the later module's fact resolves");
        let error = validate(rules("no_such_rounds")).expect_err("a missing route");
        for needle in ["world/walkers.world.ron", "ilo_rounds", "no_such_rounds"] {
            assert!(error.contains(needle), "must name {needle}: {error}");
        }
    }
}
