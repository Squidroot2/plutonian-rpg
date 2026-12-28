//! Declarative rules that drive persistent world state from validated conditions.
//!
//! A rule in `data/world/catalog.world.ron` names a shared
//! [`QuestPredicate`] and one existing world behavior. The behavior's owner
//! reconciles the desired state whenever the journal changes, the rules are
//! replaced, or the owner is rebuilt (spawn, Area re-entry, checkpoint
//! restore): it starts the behavior only when the predicate holds and the
//! owner is alive, removes only what it started when the predicate stops
//! holding, and leaves an already-correct behavior untouched, so route
//! progress survives repeated evaluation and reconstruction never replays
//! the one-time events that satisfied the predicate.
//!
//! Each behavior has one ownership slot. Validation rejects two rules for
//! the same slot, so simultaneous assignments are diagnosed in the catalog
//! instead of being decided by system execution order; authors merge
//! conditions with `Any`/`All` instead of adding a second writer.

use crate::{
    GameState,
    combat::Dead,
    content::{
        NpcId, Npcs, catalog_id,
        composition::{ModularCatalog, SourcePath, register_modular},
    },
    crossing::{AuditorDoor, auditor_door_closed, auditor_door_open, ilo_rounds, village},
    enemy::GroundMovement,
    npc_route::NpcRoute,
    quest::{FactCatalog, QuestCatalog, QuestJournal, QuestPredicate},
};
use bevy::prelude::*;
use serde::Deserialize;
use std::{collections::BTreeMap, fmt};

catalog_id!(
    /// A world rule's stable identity. Membership comes from the world rule
    /// catalog; rules own behavior slots, never saves or runtime entities.
    WorldRuleId
);

pub struct WorldRulesPlugin;

impl Plugin for WorldRulesPlugin {
    fn build(&self, app: &mut App) {
        register_modular::<WorldRules>(app).add_systems(
            FixedUpdate,
            sync_world_rules
                .before(crate::npc_route::walk_routes)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

/// The closed set of repeating routes a rule may start. A new route through
/// existing terrain is a new variant here plus its construction in Rust;
/// authors choose among variants in data and never describe movement steps.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub enum NpcRouteKind {
    /// Ilo's rounds between his camp and the nearby lit waystones.
    IloRounds,
}

impl NpcRouteKind {
    fn build(self) -> NpcRoute {
        match self {
            Self::IloRounds => ilo_rounds(),
        }
    }

    /// The only NPC the named route is defined for, if the route is
    /// person-specific. Rules for other NPCs need a route defined for them.
    const fn required_npc(self) -> Option<NpcId> {
        match self {
            Self::IloRounds => Some(NpcId::Ilo),
        }
    }
}

/// One existing world behavior a rule can assign. Adding a behavior means
/// adding a variant here, naming its ownership slot, and applying its
/// desired state in [`sync_world_rules`]; authors then select it in RON.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub enum WorldBehavior {
    /// While the rule holds and the NPC lives, the NPC walks the named route.
    NpcRoute { npc: NpcId, route: NpcRouteKind },
    /// While the rule holds, the Crossing Inn auditor-room door stands open.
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

    fn validate_compatibility(self, rule: &WorldRuleDefinition) -> Result<(), String> {
        if let Self::NpcRoute { npc, route } = self
            && let Some(required) = route.required_npc()
            && npc != required
        {
            return Err(format!(
                "{}: World rule {} field applies.route: route {route:?} is defined for {required}, not {npc}",
                rule.source, rule.id
            ));
        }
        Ok(())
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

/// Validated rules linking quest conditions to existing world behaviors,
/// loaded from `data/world/catalog.world.ron`.
#[derive(Asset, TypePath, Resource, Clone, Default, Deserialize)]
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
            rule.applies.validate_compatibility(rule)?;
            let slot = rule.applies.slot();
            if let Some(first) = owners.insert(slot, rule) {
                return Err(format!(
                    "{}: World rule {} conflicts with {} ({}): both assign {slot}; \
                     one rule must own each behavior, so merge their conditions instead",
                    rule.source, rule.id, first.id, first.source
                ));
            }
        }
        // The migrated behaviors must keep an owner: losing a rule would
        // silently freeze its fixture instead of failing validation.
        for slot in [
            BehaviorSlot::NpcRoute(NpcId::Ilo),
            BehaviorSlot::AuditorDoor,
        ] {
            if !owners.contains_key(&slot) {
                return Err(format!(
                    "{}: The world rule catalog is missing a rule assigning {slot}",
                    Self::PATH
                ));
            }
        }
        Ok(())
    }

    /// Check every ID a rule borrows from the quest, NPC, and fact catalogs.
    pub(crate) fn validate_references(
        &self,
        quests: &QuestCatalog,
        npcs: &Npcs,
        facts: &FactCatalog,
    ) -> Result<(), String> {
        for rule in &self.0 {
            rule.when.validate(quests, npcs, facts).map_err(|error| {
                format!(
                    "{}: World rule {} field when: {error}",
                    rule.source, rule.id
                )
            })?;
            if let WorldBehavior::NpcRoute { npc, .. } = rule.applies
                && !npcs.contains(npc)
            {
                return Err(format!(
                    "{}: World rule {} field applies.npc names unknown NPC {npc}",
                    rule.source, rule.id
                ));
            }
        }
        Ok(())
    }
}

/// Marks a route a world rule started, with the rule that owns it.
/// Reconciliation removes only routes carrying this marker, so a route
/// another mechanic started is never treated as the rule's to stop.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RuleRoute(pub WorldRuleId);

/// Reconcile every rule's desired state against the live world.
///
/// Runs when the journal or the rule catalog changes, when an NPC or the
/// auditor door is (re)built, or when an NPC dies; otherwise it returns
/// without touching components. It never records journal facts, so
/// evaluating a rule cannot replay rewards, journal changes, or spawns.
pub(crate) fn sync_world_rules(
    journal: Res<QuestJournal>,
    rules: Option<Res<WorldRules>>,
    added_speakers: Query<(), Added<NpcId>>,
    added_doors: Query<(), Added<AuditorDoor>>,
    new_deaths: Query<(), (With<NpcId>, Added<Dead>)>,
    speakers: Query<(
        Entity,
        &NpcId,
        Has<NpcRoute>,
        Has<GroundMovement>,
        Has<Dead>,
        Option<&RuleRoute>,
    )>,
    mut doors: Query<&mut Transform, With<AuditorDoor>>,
    mut commands: Commands,
) {
    let Some(rules) = rules else {
        return;
    };
    if !journal.is_changed()
        && !rules.is_changed()
        && added_speakers.is_empty()
        && added_doors.is_empty()
        && new_deaths.is_empty()
    {
        return;
    }
    for rule in &rules.0 {
        match rule.applies {
            WorldBehavior::NpcRoute { npc, route } => {
                let holds = rule.when.holds(&journal);
                for (entity, &id, has_route, has_movement, dead, owned) in &speakers {
                    if id != npc {
                        continue;
                    }
                    let owned = owned.is_some_and(|marker| marker.0 == rule.id);
                    if owned && (dead || !holds) {
                        commands
                            .entity(entity)
                            .remove::<(NpcRoute, RuleRoute)>()
                            .queue(|mut entity: EntityWorldMut| {
                                if let Some(mut movement) = entity.get_mut::<GroundMovement>() {
                                    movement.destination = None;
                                    movement.face_target = None;
                                    movement.moving = false;
                                }
                            });
                    } else if holds && !dead && !has_route {
                        if !has_movement {
                            commands.entity(entity).insert(village::travel());
                        }
                        commands
                            .entity(entity)
                            .insert((route.build(), RuleRoute(rule.id)));
                    }
                }
            }
            WorldBehavior::AuditorDoorOpen => {
                let desired = if rule.when.holds(&journal) {
                    auditor_door_open()
                } else {
                    auditor_door_closed()
                };
                for mut door in &mut doors {
                    if door.translation != desired {
                        door.translation = desired;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Dead,
        content::{composition, test_npcs},
        crossing::{auditor_door_closed, auditor_door_open, ilo_rounds},
        npc_route::NpcRoute,
        quest::{QuestAction, test_journal},
        test_app::{STEP, base_app, finish_app},
        world::Area,
    };

    fn parse(rules: &str) -> WorldRules {
        ron::from_str(rules).expect("fixture world rules parse")
    }

    const ILO_RULE: &str = r#"(id: "ilo_rounds", when: QuestCompleted("waystone_repair"), applies: NpcRoute(npc: "ilo", route: IloRounds))"#;
    const DOOR_RULE: &str =
        r#"(id: "auditor_door", when: Occurred(AuditorAtInn), applies: AuditorDoorOpen)"#;

    #[test]
    fn shipped_rules_validate_and_track_the_report_not_the_lighting() {
        let rules: WorldRules = composition::shipped();
        rules
            .validate_references(
                &composition::shipped(),
                &test_npcs(),
                &composition::shipped(),
            )
            .expect("shipped world rules reference shipped catalogs");
        let ilo = rules
            .0
            .iter()
            .find(|rule| rule.applies.slot() == BehaviorSlot::NpcRoute(NpcId::Ilo))
            .expect("the shipped catalog assigns Ilo's route");
        let door = rules
            .0
            .iter()
            .find(|rule| rule.applies.slot() == BehaviorSlot::AuditorDoor)
            .expect("the shipped catalog assigns the auditor door");

        let mut journal = test_journal();
        for action in [
            QuestAction::AcceptedWaystoneRepair,
            QuestAction::LitRoadWaystones,
        ] {
            journal.record(action);
        }
        assert!(
            !ilo.when.holds(&journal),
            "lighting the last waystone satisfies its objective before the report completes the quest"
        );
        assert!(!door.when.holds(&journal));
        journal.record(QuestAction::ReportedWaystoneRepair);
        assert!(ilo.when.holds(&journal), "the report activates the rounds");
        journal.record(QuestAction::AuditorAtInn);
        assert!(door.when.holds(&journal));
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
                    "[{ILO_RULE}, (id: \"ilo_again\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"ilo\", route: IloRounds)), {DOOR_RULE}]"
                ),
                &["ilo_rounds", "ilo_again", "conflicts", "route of ilo"],
            ),
            (
                "Ilo's route assigned to another NPC",
                format!(
                    "[(id: \"sella_rounds\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"sella\", route: IloRounds)), {DOOR_RULE}]"
                ),
                &["sella_rounds", "applies.route", "IloRounds", "sella"],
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
                "an unknown route NPC",
                format!(
                    "[(id: \"ghost_rounds\", when: Occurred(LitRoadWaystones), applies: NpcRoute(npc: \"nobody\", route: IloRounds)), {DOOR_RULE}]"
                ),
                &["ghost_rounds", "applies.npc", "nobody"],
            ),
            (
                "an unknown predicate quest",
                format!(
                    "[(id: \"ilo_rounds\", when: QuestCompleted(\"missing_quest\"), applies: NpcRoute(npc: \"ilo\", route: IloRounds)), {DOOR_RULE}]"
                ),
                &["ilo_rounds", "field when", "missing_quest"],
            ),
        ];
        for (label, fixture, needles) in cases {
            let error = parse(&fixture)
                .validate_references(
                    &composition::shipped(),
                    &test_npcs(),
                    &composition::shipped(),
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

    fn journal_revision(app: &App) -> u64 {
        app.world().resource::<QuestJournal>().revision()
    }

    fn record(app: &mut App, action: QuestAction) {
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .record(action);
    }

    /// One canonical reconciliation pass: a catalog written in data alone
    /// drives Ilo's existing route and the auditor door fixture through
    /// quest progress, repeated evaluation, rollback, death, and rebuild.
    #[test]
    fn rules_reconcile_routes_and_fixtures_without_replaying_state() {
        let rules = parse(
            r#"[
                (id: "fixture_ilo_rounds", when: QuestCompleted("waystone_repair"), applies: NpcRoute(npc: "ilo", route: IloRounds)),
                (id: "fixture_door", when: QuestActive("waystone_repair"), applies: AuditorDoorOpen),
            ]"#,
        );
        rules.validate().expect("the fixture catalog validates");

        let mut app = base_app(STEP);
        app.insert_resource(rules);
        app.insert_resource(test_journal());
        app.add_systems(Update, sync_world_rules);
        let ilo = app
            .world_mut()
            .spawn((NpcId::Ilo, Transform::default()))
            .id();
        let door = app
            .world_mut()
            .spawn((
                AuditorDoor,
                Transform::from_translation(auditor_door_closed()),
            ))
            .id();
        finish_app(&mut app, 1);

        let door_is_open = |app: &App| {
            app.world()
                .get::<Transform>(door)
                .expect("door transform")
                .translation
                == auditor_door_open()
        };
        let route_stop = |app: &App, entity: Entity| {
            app.world()
                .get::<NpcRoute>(entity)
                .map(NpcRoute::current_stop)
        };

        // Accepting opens the door (quest active) but starts no rounds.
        record(&mut app, QuestAction::AcceptedWaystoneRepair);
        app.update();
        app.update();
        assert!(
            door_is_open(&app),
            "the active-quest fixture rule opens the door"
        );
        assert_eq!(route_stop(&app, ilo), None);
        let settled = journal_revision(&app);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            journal_revision(&app),
            settled,
            "evaluation records nothing"
        );

        // Lighting the road is not the report: still no rounds.
        record(&mut app, QuestAction::LitRoadWaystones);
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            None,
            "the rounds wait for the report"
        );

        // Reporting completes the quest: the owned route starts and the
        // door closes again because its own predicate no longer holds.
        record(&mut app, QuestAction::ReportedWaystoneRepair);
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            Some(1),
            "the rounds start at their first leg"
        );
        assert!(
            app.world()
                .get::<RuleRoute>(ilo)
                .is_some_and(|marker| marker.0 == WorldRuleId::new("fixture_ilo_rounds")),
            "the started route is marked as the rule's"
        );
        assert!(app.world().get::<GroundMovement>(ilo).is_some());
        assert!(!door_is_open(&app));

        // A route already in progress is the rule's and is left alone:
        // repeated evaluation must not restart it at the first leg.
        let progressed =
            NpcRoute::starting_at(Area::NivalisBasin, ilo_rounds().stops().to_vec(), 2);
        app.world_mut().entity_mut(ilo).insert(progressed);
        app.update();
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            Some(2),
            "progress survives evaluation"
        );

        // Rolling back to an earlier journal stops the owned route and
        // reopens the door, without touching the journal itself.
        app.world_mut()
            .entity_mut(ilo)
            .get_mut::<GroundMovement>()
            .expect("travel movement")
            .destination = Some(Vec3::ZERO);
        let mut rolled_back = test_journal();
        rolled_back.record(QuestAction::AcceptedWaystoneRepair);
        app.world_mut().insert_resource(rolled_back);
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            None,
            "rollback removes the owned route"
        );
        assert!(app.world().get::<RuleRoute>(ilo).is_none());
        let movement = app
            .world()
            .get::<GroundMovement>(ilo)
            .expect("travel movement");
        assert_eq!(movement.destination, None);
        assert!(!movement.moving);
        assert!(
            door_is_open(&app),
            "rollback restores the door's desired state"
        );

        // Death stops the owned route even while its predicate holds.
        record(&mut app, QuestAction::LitRoadWaystones);
        record(&mut app, QuestAction::ReportedWaystoneRepair);
        app.update();
        assert!(route_stop(&app, ilo).is_some());
        app.world_mut().entity_mut(ilo).insert(Dead);
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            None,
            "a corpse never walks a rule's route"
        );
        assert!(app.world().get::<RuleRoute>(ilo).is_none());

        // A rebuilt owner reconciles from the current journal alone:
        // fresh entities with no route and a closed door gain exactly the
        // desired state, and evaluation still records nothing.
        assert!(app.world_mut().despawn(ilo));
        assert!(app.world_mut().despawn(door));
        let rebuilt_ilo = app
            .world_mut()
            .spawn((NpcId::Ilo, Transform::default()))
            .id();
        let rebuilt_door = app
            .world_mut()
            .spawn((
                AuditorDoor,
                Transform::from_translation(auditor_door_closed()),
            ))
            .id();
        let settled = journal_revision(&app);
        app.update();
        app.update();
        assert_eq!(route_stop(&app, rebuilt_ilo), Some(1));
        assert!(
            app.world()
                .get::<Transform>(rebuilt_door)
                .expect("rebuilt door transform")
                .translation
                == auditor_door_closed(),
            "the rebuilt door takes its desired closed state"
        );
        assert_eq!(journal_revision(&app), settled);
    }
}
