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

use crate::npc_route::build_npc_route;
use crate::{
    GameState,
    combat::Dead,
    content::{
        Areas, NpcId, NpcRouteId, Placements, WorldRuleId, WorldRules,
        composition::register_modular,
    },
    crossing::village,
    enemy::GroundMovement,
    npc_route::NpcRoute,
    quest::{QuestJournal, predicate},
};
use bevy::prelude::*;
use std::collections::BTreeMap;

pub struct WorldRulesPlugin;

impl Plugin for WorldRulesPlugin {
    fn build(&self, app: &mut App) {
        register_modular::<WorldRules>(app).add_systems(
            FixedUpdate,
            sync_route_rules
                .before(crate::npc_route::walk_routes)
                .run_if(in_state(GameState::Playing)),
        );
    }
}

/// Marks a route a world rule started, with the rule that currently owns
/// its slot and the route definition it assigned. Reconciliation removes
/// only routes carrying this marker, so a route another mechanic started
/// is never treated as a rule's to stop; a renamed rule takes over by
/// refreshing the marker in place, while an assignment change to a
/// different route rebuilds the marked route from the new definition.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RuleRoute {
    pub(crate) rule: WorldRuleId,
    pub(crate) route: NpcRouteId,
}

/// Stop a route a world rule started and clear its walking orders, so a
/// corpse or a rolled-back actor never keeps moving.
fn remove_owned_route(entity: Entity, commands: &mut Commands) {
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
}

/// Reconcile route assignments against the live world.
///
/// Validated assignments are indexed by NPC, so each pass walks resident
/// NPCs once. Runs when the journal or the rule catalog changes, when an
/// NPC is (re)built, or when an NPC dies; otherwise it returns without
/// touching components. It never records journal facts, so evaluating a
/// rule cannot replay rewards, journal changes, or spawns.
///
/// Ownership follows the slot, not the rule that happened to start the
/// route: a marked route whose slot the current catalog no longer assigns,
/// whose predicate stops holding, or whose NPC dies is removed; a marked
/// route still assigned the same definition keeps its progress and is
/// re-marked with the current rule's ID, which is how a renamed rule takes
/// over; a marked route whose assignment switched definitions is rebuilt
/// from the new one. A route with no marker belongs to another mechanic
/// and is left alone.
pub(crate) fn sync_route_rules(
    journal: Res<QuestJournal>,
    (rules, placements, areas): (
        Option<Res<WorldRules>>,
        Option<Res<Placements>>,
        Option<Res<Areas>>,
    ),
    added_speakers: Query<(), Added<NpcId>>,
    new_deaths: Query<(), (With<NpcId>, Added<Dead>)>,
    speakers: Query<(
        Entity,
        &NpcId,
        Has<NpcRoute>,
        Has<GroundMovement>,
        Has<Dead>,
        Option<&RuleRoute>,
    )>,
    mut commands: Commands,
) {
    let (Some(rules), Some(placements), Some(areas)) = (rules, placements, areas) else {
        return;
    };
    if !journal.is_changed()
        && !rules.is_changed()
        && added_speakers.is_empty()
        && new_deaths.is_empty()
    {
        return;
    }
    let assignments: BTreeMap<_, _> = rules
        .route_assignments()
        .map(|(npc, route, rule)| (npc, (route, rule)))
        .collect();
    for (entity, &id, has_route, has_movement, dead, marker) in &speakers {
        let Some(&(route, rule)) = assignments.get(&id) else {
            if marker.is_some() {
                remove_owned_route(entity, &mut commands);
            }
            continue;
        };
        if dead || !predicate::holds(rule.when(), &journal) {
            if marker.is_some() {
                remove_owned_route(entity, &mut commands);
            }
        } else if has_route && let Some(marker) = marker {
            if marker.route != route {
                // The assignment switched definitions: rebuild the
                // marked route from the new definition rather than
                // leaving the NPC walking the old one.
                let definition = placements
                    .npc_route(route)
                    .expect("reference validation keeps assigned routes defined");
                let placement = placements
                    .npc_placement(id)
                    .expect("reference validation keeps patrollers placed");
                if !has_movement {
                    commands.entity(entity).insert(village::travel());
                }
                commands.entity(entity).insert((
                    build_npc_route(definition, placement, &areas),
                    RuleRoute {
                        rule: rule.id(),
                        route,
                    },
                ));
            } else if marker.rule != rule.id() {
                // The route still matches the desired state; only the
                // owning rule changed (e.g. a catalog rename).
                // Replacing just the marker preserves route progress.
                commands.entity(entity).insert(RuleRoute {
                    rule: rule.id(),
                    route,
                });
            }
        } else if !has_route {
            let definition = placements
                .npc_route(route)
                .expect("reference validation keeps assigned routes defined");
            let placement = placements
                .npc_placement(id)
                .expect("reference validation keeps patrollers placed");
            if !has_movement {
                commands.entity(entity).insert(village::travel());
            }
            commands.entity(entity).insert((
                build_npc_route(definition, placement, &areas),
                RuleRoute {
                    rule: rule.id(),
                    route,
                },
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Dead,
        content::{
            composition::{self, ModularCatalog},
            test_locations, test_npcs, test_placements,
        },
        crossing::{AuditorDoor, sync_auditor_door},
        npc_route::{NpcRoute, RouteStop},
        quest::{FactId, QuestAction, test_journal},
        test_app::{STEP, base_app, finish_app},
        world::{AreaId, SpawnAreaContent, WorldLayout},
    };

    fn test_door() -> AuditorDoor {
        AuditorDoor::new(&crate::content::test_areas())
    }

    fn parse(rules: &str) -> WorldRules {
        ron::from_str(rules).expect("fixture world rules parse")
    }

    #[test]
    fn shipped_rules_track_the_report_not_the_lighting() {
        let rules: WorldRules = composition::shipped();
        let (.., ilo) = rules
            .route_assignments()
            .find(|(npc, ..)| *npc == NpcId::Ilo)
            .expect("the shipped catalog assigns Ilo's route");
        let door = rules
            .auditor_door_rule()
            .expect("the shipped catalog assigns the auditor door");

        let mut journal = test_journal();
        journal.record_fact(FactId::new("accepted_waystone_repair"));
        journal.record(QuestAction::LitRoadWaystones);
        assert!(
            !predicate::holds(ilo.when(), &journal),
            "lighting the last waystone satisfies its objective before the report completes the quest"
        );
        assert!(!predicate::holds(door.when(), &journal));
        journal.record_fact(FactId::new("reported_waystone_repair"));
        assert!(
            predicate::holds(ilo.when(), &journal),
            "the report activates the rounds"
        );
        journal.record(QuestAction::AuditorAtInn);
        assert!(predicate::holds(door.when(), &journal));
    }

    fn journal_revision(app: &App) -> u64 {
        app.world().resource::<QuestJournal>().revision()
    }

    fn record(app: &mut App, action: QuestAction) {
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .record(action);
    }

    fn record_fact(app: &mut App, fact: FactId) {
        app.world_mut()
            .resource_mut::<QuestJournal>()
            .record_fact(fact);
    }

    /// A data-only catalog with the shipped slots, parameterised over
    /// Ilo's rule so tests can reinsert equivalent catalogs, rename the
    /// owning rule, or swap its predicate without touching Rust.
    fn fixture_catalog(ilo_id: &str, ilo_when: &str) -> WorldRules {
        let rules = parse(&format!(
            r#"[
                (id: "{ilo_id}", when: {ilo_when}, applies: NpcRoute(npc: "ilo", route: "ilo_waystone_rounds")),
                (id: "fixture_door", when: QuestActive("waystone_repair"), applies: AuditorDoorOpen),
            ]"#
        ));
        rules
            .validate_assembled()
            .expect("the fixture catalog validates");
        rules
    }

    fn marker_id(app: &App, entity: Entity) -> Option<WorldRuleId> {
        app.world()
            .get::<RuleRoute>(entity)
            .map(|marker| marker.rule)
    }

    fn reconcile_app(ilo_id: &str, ilo_when: &str) -> (App, Entity, Entity) {
        let mut app = base_app(STEP);
        app.insert_resource(fixture_catalog(ilo_id, ilo_when));
        app.insert_resource(test_journal());
        app.insert_resource(test_placements().clone());
        app.insert_resource(crate::content::test_areas());
        app.add_systems(Update, (sync_route_rules, sync_auditor_door));
        let ilo = app
            .world_mut()
            .spawn((NpcId::Ilo, Transform::default()))
            .id();
        let door = app
            .world_mut()
            .spawn((
                test_door(),
                Transform::from_translation(test_door().closed_position()),
            ))
            .id();
        finish_app(&mut app, 1);
        (app, ilo, door)
    }

    fn route_stop(app: &App, entity: Entity) -> Option<usize> {
        app.world()
            .get::<NpcRoute>(entity)
            .map(NpcRoute::current_stop)
    }

    fn door_is_open(app: &App, door: Entity) -> bool {
        app.world()
            .get::<Transform>(door)
            .expect("door transform")
            .translation
            == test_door().open_position()
    }

    fn replace_catalog(app: &mut App, ilo_id: &str, ilo_when: &str) {
        app.world_mut()
            .insert_resource(fixture_catalog(ilo_id, ilo_when));
    }

    const COMPLETED_WAYSTONE: &str = r#"QuestCompleted("waystone_repair")"#;

    #[test]
    fn rounds_return_to_wherever_the_placement_puts_ilos_camp() {
        let (mut app, ilo, _) = reconcile_app("fixture_ilo_rounds", COMPLETED_WAYSTONE);
        let mut placements = test_placements().clone();
        let camp = placements
            .npc_placements_mut()
            .iter_mut()
            .find(|entry| entry.npc == NpcId::Ilo)
            .expect("Ilo is placed");
        camp.position_local = [-100.0, -1.46, 150.0];
        camp.facing_xz = [1.0, 0.0];
        app.insert_resource(placements);

        record_fact(&mut app, FactId::new("accepted_waystone_repair"));
        record(&mut app, QuestAction::LitRoadWaystones);
        record_fact(&mut app, FactId::new("reported_waystone_repair"));
        app.update();

        let camp_stop = app
            .world()
            .get::<NpcRoute>(ilo)
            .expect("rounds under way")
            .stops()[0];
        assert_eq!(camp_stop.position, Vec2::new(-100.0, 150.0));
        assert_eq!(camp_stop.facing, Vec3::X);
        assert_eq!(
            app.world()
                .get::<NpcRoute>(ilo)
                .expect("rounds under way")
                .stops()[1..],
            shipped_ilo_stops(&crate::content::test_areas())[1..],
            "moving the placement leaves the authored points alone"
        );
    }

    fn shipped_ilo_stops(areas: &Areas) -> Vec<RouteStop> {
        let placements = test_placements();
        build_npc_route(
            placements
                .npc_route(NpcRouteId::new("ilo_waystone_rounds"))
                .expect("the shipped route definition"),
            placements.npc_placement(NpcId::Ilo).expect("Ilo is placed"),
            areas,
        )
        .stops()
        .to_vec()
    }

    /// The standing speaker, Home and every Point resolve through the
    /// supplied catalog once, however often the route is rebuilt.
    #[test]
    fn a_moved_area_carries_the_speaker_and_the_whole_patrol_together() {
        let delta = Vec3::new(30.0, 2.0, -40.0);
        let authored = crate::content::test_areas();
        let mut shifted = authored.clone();
        crate::content::shift_area_origin(&mut shifted, AreaId::NivalisBasin, delta);

        let items = crate::content::test_items();
        let mut models = Assets::<bevy::gltf::Gltf>::default();
        let character = models.add(crate::loading::test_gltf());
        let mut app = base_app(STEP);
        app.insert_resource(crate::loading::GameAssets::test_stub(items, character))
            .insert_resource(models)
            .insert_resource(items.clone())
            .insert_resource(test_npcs().clone())
            .insert_resource(crate::content::test_shops().clone())
            .insert_resource(WorldLayout::Campaign)
            .insert_resource(fixture_catalog("fixture_rounds", COMPLETED_WAYSTONE))
            .insert_resource(test_journal())
            .insert_resource(test_placements().clone())
            .insert_resource(shifted)
            .add_observer(crate::crossing::spawn_npc_placements)
            .add_systems(Update, sync_route_rules);
        finish_app(&mut app, 1);
        app.world_mut().trigger(SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: false,
        });
        record_fact(&mut app, FactId::new("accepted_waystone_repair"));
        record(&mut app, QuestAction::LitRoadWaystones);
        record_fact(&mut app, FactId::new("reported_waystone_repair"));
        app.update();

        let (ilo, standing) = app
            .world_mut()
            .query::<(Entity, &NpcId, &Transform)>()
            .iter(app.world())
            .find_map(|(entity, &id, transform)| {
                (id == NpcId::Ilo).then_some((entity, transform.translation))
            })
            .expect("Ilo's placement spawns");
        let expected: Vec<_> = shipped_ilo_stops(&authored)
            .into_iter()
            .map(|stop| RouteStop {
                position: stop.position + delta.xz(),
                ..stop
            })
            .collect();
        let stops = |app: &App| {
            app.world()
                .get::<NpcRoute>(ilo)
                .expect("rounds under way")
                .stops()
                .to_vec()
        };
        assert_eq!(standing.xz(), expected[0].position, "speaker and Home");
        assert_eq!(stops(&app), expected);

        // Take the route away and assign it again: the rebuild starts from
        // the authored points, not the previously resolved ones.
        app.world_mut()
            .entity_mut(ilo)
            .remove::<(NpcRoute, RuleRoute)>();
        replace_catalog(&mut app, "fixture_rounds", COMPLETED_WAYSTONE);
        app.update();
        assert_eq!(stops(&app), expected);
    }

    /// The shipped route definition is reusable data: a second rule
    /// assigning it to a second placed civilian starts that NPC's patrol
    /// with the home stop resolved from their own placement, no Rust
    /// naming either person.
    #[test]
    fn second_placed_npc_patrols_the_reusable_route_from_data_alone() {
        let mut placements = test_placements().clone();
        let innkeeper = placements
            .npc_placements_mut()
            .iter_mut()
            .find(|entry| entry.npc == NpcId::Innkeeper)
            .expect("the innkeeper is placed");
        innkeeper.position_local = [-100.0, -1.46, 150.0];
        innkeeper.facing_xz = [1.0, 0.0];

        let rules = parse(
            r#"[
                (id: "fixture_ilo_rounds", when: QuestCompleted("waystone_repair"), applies: NpcRoute(npc: "ilo", route: "ilo_waystone_rounds")),
                (id: "fixture_innkeeper_rounds", when: QuestCompleted("waystone_repair"), applies: NpcRoute(npc: "innkeeper", route: "ilo_waystone_rounds")),
                (id: "fixture_door", when: QuestActive("waystone_repair"), applies: AuditorDoorOpen),
            ]"#,
        );
        rules
            .validate_assembled()
            .expect("the fixture catalog validates");
        rules
            .validate_references(
                &composition::shipped(),
                &test_npcs(),
                &composition::shipped(),
                test_locations(),
                &placements,
            )
            .expect("assigning the reusable route to the innkeeper validates");

        let mut app = base_app(STEP);
        app.insert_resource(rules);
        app.insert_resource(test_journal());
        app.insert_resource(placements);
        app.insert_resource(crate::content::test_areas());
        app.add_systems(Update, sync_route_rules);
        let innkeeper_entity = app
            .world_mut()
            .spawn((NpcId::Innkeeper, Transform::default()))
            .id();
        let ilo = app
            .world_mut()
            .spawn((NpcId::Ilo, Transform::default()))
            .id();
        finish_app(&mut app, 1);

        record_fact(&mut app, FactId::new("accepted_waystone_repair"));
        record(&mut app, QuestAction::LitRoadWaystones);
        record_fact(&mut app, FactId::new("reported_waystone_repair"));
        app.update();

        let route = app
            .world()
            .get::<NpcRoute>(innkeeper_entity)
            .expect("the second placed NPC patrols from data alone");
        assert_eq!(route.current_stop(), 1, "the definition's start stop");
        assert_eq!(
            route.stops()[0].position,
            Vec2::new(-100.0, 150.0),
            "home resolves from the assigned NPC's placement"
        );
        assert_eq!(route.stops()[0].facing, Vec3::X);
        assert_eq!(route.stops()[1].position, Vec2::new(-105.3, 132.5));
        assert_eq!(
            marker_id(&app, innkeeper_entity),
            Some(WorldRuleId::new("fixture_innkeeper_rounds"))
        );
        let ilo_route = app
            .world()
            .get::<NpcRoute>(ilo)
            .expect("Ilo patrols the same definition");
        assert_eq!(
            ilo_route.stops()[0].position,
            Vec2::new(-109.2, 161.2),
            "each assignee's home is their own placement"
        );
    }

    /// Switching an assignment to a different route definition rebuilds
    /// the marked route; renaming its rule preserves progress; an
    /// unmarked route is left alone throughout.
    #[test]
    fn switching_the_assigned_route_rebuilds_and_renaming_preserves_progress() {
        use crate::content::{NpcRouteDefinition, NpcRouteStopDefinition};

        let mut placements = test_placements().clone();
        placements.npc_routes_mut().push(NpcRouteDefinition {
            id: NpcRouteId::new("gate_rounds"),
            area: AreaId::NivalisBasin,
            start_stop: 0,
            stops: vec![
                NpcRouteStopDefinition::Home { pause_seconds: 3.0 },
                NpcRouteStopDefinition::Point {
                    position_local: [0.0, 5.0],
                    facing_xz: [0.0, 1.0],
                    pause_seconds: 7.0,
                },
            ],
        });
        let catalog = |id: &str, route: &str| {
            parse(&format!(
                r#"[
                    (id: "{id}", when: QuestCompleted("waystone_repair"), applies: NpcRoute(npc: "ilo", route: "{route}")),
                    (id: "fixture_door", when: QuestActive("waystone_repair"), applies: AuditorDoorOpen),
                ]"#
            ))
        };

        let mut app = base_app(STEP);
        app.insert_resource(catalog("fixture_rounds", "ilo_waystone_rounds"));
        app.insert_resource(test_journal());
        app.insert_resource(placements);
        app.insert_resource(crate::content::test_areas());
        app.add_systems(Update, sync_route_rules);
        let ilo = app
            .world_mut()
            .spawn((NpcId::Ilo, Transform::default()))
            .id();
        finish_app(&mut app, 1);
        record_fact(&mut app, FactId::new("accepted_waystone_repair"));
        record(&mut app, QuestAction::LitRoadWaystones);
        record_fact(&mut app, FactId::new("reported_waystone_repair"));
        app.update();
        assert_eq!(route_stop(&app, ilo), Some(1));
        assert_eq!(
            app.world().get::<RuleRoute>(ilo).expect("marked").route,
            NpcRouteId::new("ilo_waystone_rounds")
        );

        // Progress to the last stop, then switch the same rule to the
        // other definition: the route rebuilds from it.
        let stops = app
            .world()
            .get::<NpcRoute>(ilo)
            .expect("rounds under way")
            .stops()
            .to_vec();
        app.world_mut()
            .entity_mut(ilo)
            .insert(NpcRoute::starting_at(AreaId::NivalisBasin, stops, 2));
        app.world_mut()
            .insert_resource(catalog("fixture_rounds", "gate_rounds"));
        app.update();
        let route = app.world().get::<NpcRoute>(ilo).expect("rebuilt route");
        assert_eq!(route.stops().len(), 2, "the new definition's stops");
        assert_eq!(route.current_stop(), 0, "the new definition's start stop");
        assert_eq!(route.stops()[0].position, Vec2::new(-109.2, 161.2));
        assert_eq!(route.stops()[1].position, Vec2::new(0.0, 5.0));
        assert_eq!(
            app.world().get::<RuleRoute>(ilo).expect("marked").route,
            NpcRouteId::new("gate_rounds")
        );

        // Renaming the rule (same definition) preserves progress.
        let rebuilt_stops = route.stops().to_vec();
        app.world_mut()
            .entity_mut(ilo)
            .insert(NpcRoute::starting_at(
                AreaId::NivalisBasin,
                rebuilt_stops,
                1,
            ));
        app.world_mut()
            .insert_resource(catalog("renamed_rounds", "gate_rounds"));
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            Some(1),
            "a pure rename preserves progress"
        );
        assert_eq!(
            marker_id(&app, ilo),
            Some(WorldRuleId::new("renamed_rounds"))
        );

        // An unmarked route belongs to another mechanic: switching the
        // assignment leaves it alone and does not adopt it.
        let placements = app.world().resource::<Placements>().clone();
        let unowned = build_npc_route(
            placements
                .npc_route(NpcRouteId::new("ilo_waystone_rounds"))
                .expect("the shipped route definition"),
            placements.npc_placement(NpcId::Ilo).expect("Ilo is placed"),
            &crate::content::test_areas(),
        );
        app.world_mut().entity_mut(ilo).remove::<RuleRoute>();
        app.world_mut().entity_mut(ilo).insert(unowned);
        app.world_mut()
            .insert_resource(catalog("renamed_rounds", "gate_rounds"));
        app.update();
        app.update();
        let route = app.world().get::<NpcRoute>(ilo).expect("unowned route");
        assert_eq!(route.stops().len(), 3, "the unmarked route is untouched");
        assert!(app.world().get::<RuleRoute>(ilo).is_none());
    }

    /// A catalog written in data alone starts Ilo's existing route only
    /// when its predicate holds, and forced re-evaluation (including a
    /// rename of the owning rule) preserves route progress untouched.
    #[test]
    fn rules_start_routes_only_on_their_predicate_and_preserve_progress() {
        let (mut app, ilo, door) = reconcile_app("fixture_ilo_rounds", COMPLETED_WAYSTONE);

        // Accepting opens the door (quest active) but starts no rounds.
        record_fact(&mut app, FactId::new("accepted_waystone_repair"));
        app.update();
        app.update();
        assert!(
            door_is_open(&app, door),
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
        record_fact(&mut app, FactId::new("reported_waystone_repair"));
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            Some(1),
            "the rounds start at their first leg"
        );
        assert_eq!(
            marker_id(&app, ilo),
            Some(WorldRuleId::new("fixture_ilo_rounds")),
            "the started route is marked as the rule's"
        );
        assert!(app.world().get::<GroundMovement>(ilo).is_some());
        assert!(!door_is_open(&app, door));

        // Force a real re-evaluation pass with the route at stop 2 by
        // reinserting an equivalent catalog: replacing the route component
        // alone triggers no guard, but the catalog change does. Progress
        // and the journal must survive untouched; a reconciler that
        // restarts eligible routes resets to the first leg and fails here.
        let stops = app
            .world()
            .get::<NpcRoute>(ilo)
            .expect("rounds under way")
            .stops()
            .to_vec();
        let progressed = NpcRoute::starting_at(AreaId::NivalisBasin, stops, 2);
        app.world_mut().entity_mut(ilo).insert(progressed);
        let settled = journal_revision(&app);
        replace_catalog(&mut app, "fixture_ilo_rounds", COMPLETED_WAYSTONE);
        app.update();
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            Some(2),
            "progress survives forced re-evaluation"
        );
        assert_eq!(
            marker_id(&app, ilo),
            Some(WorldRuleId::new("fixture_ilo_rounds"))
        );
        assert_eq!(
            journal_revision(&app),
            settled,
            "re-evaluation records nothing"
        );

        // Renaming the owning rule (same slot, predicate still true) takes
        // over the marked route in place: progress preserved, marker
        // refreshed to the new rule.
        replace_catalog(&mut app, "renamed_ilo_rounds", COMPLETED_WAYSTONE);
        app.update();
        assert_eq!(route_stop(&app, ilo), Some(2), "rename preserves progress");
        assert_eq!(
            marker_id(&app, ilo),
            Some(WorldRuleId::new("renamed_ilo_rounds"))
        );
    }

    /// Ownership follows the slot across catalog replacement: a false
    /// replacement removes the previous catalog's route, unmarked routes
    /// are left alone, and rollback, death, and rebuild each reconcile
    /// to the current assignment without recording journal facts.
    #[test]
    fn replacement_rollback_death_and_rebuild_reconcile_by_slot() {
        let (mut app, ilo, door) = reconcile_app("renamed_ilo_rounds", COMPLETED_WAYSTONE);
        record_fact(&mut app, FactId::new("accepted_waystone_repair"));
        record(&mut app, QuestAction::LitRoadWaystones);
        record_fact(&mut app, FactId::new("reported_waystone_repair"));
        app.update();
        assert_eq!(
            marker_id(&app, ilo),
            Some(WorldRuleId::new("renamed_ilo_rounds"))
        );

        // A same-slot rule whose predicate is false removes the route the
        // previous catalog started instead of orphaning it behind a
        // stale marker.
        replace_catalog(
            &mut app,
            "retired_ilo_rounds",
            r#"QuestCompleted("last_light")"#,
        );
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            None,
            "false replacement removes the owned route"
        );
        assert_eq!(marker_id(&app, ilo), None);

        // A route with no marker belongs to another mechanic: a true
        // assignment leaves it alone and does not adopt it.
        let placements = app.world().resource::<Placements>().clone();
        let unowned = build_npc_route(
            placements
                .npc_route(NpcRouteId::new("ilo_waystone_rounds"))
                .expect("the shipped route definition"),
            placements.npc_placement(NpcId::Ilo).expect("Ilo is placed"),
            &crate::content::test_areas(),
        );
        app.world_mut().entity_mut(ilo).insert(unowned);
        replace_catalog(&mut app, "renamed_ilo_rounds", COMPLETED_WAYSTONE);
        app.update();
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            Some(1),
            "the unmarked route is left alone"
        );
        assert_eq!(marker_id(&app, ilo), None);

        // With the unmarked route gone, the true assignment starts an
        // owned route again. Removing the component triggers no guard,
        // so reinsert the catalog to force the observing pass.
        app.world_mut().entity_mut(ilo).remove::<NpcRoute>();
        replace_catalog(&mut app, "renamed_ilo_rounds", COMPLETED_WAYSTONE);
        app.update();
        assert_eq!(
            marker_id(&app, ilo),
            Some(WorldRuleId::new("renamed_ilo_rounds"))
        );

        // Rolling back to an earlier journal stops the owned route and
        // reopens the door, without touching the journal itself.
        app.world_mut()
            .entity_mut(ilo)
            .get_mut::<GroundMovement>()
            .expect("travel movement")
            .destination = Some(Vec3::ZERO);
        let mut rolled_back = test_journal();
        rolled_back.record_fact(FactId::new("accepted_waystone_repair"));
        app.world_mut().insert_resource(rolled_back);
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            None,
            "rollback removes the owned route"
        );
        assert_eq!(marker_id(&app, ilo), None);
        let movement = app
            .world()
            .get::<GroundMovement>(ilo)
            .expect("travel movement");
        assert_eq!(movement.destination, None);
        assert!(!movement.moving);
        assert!(
            door_is_open(&app, door),
            "rollback restores the door's desired state"
        );

        // Death stops the owned route even while its predicate holds.
        record(&mut app, QuestAction::LitRoadWaystones);
        record_fact(&mut app, FactId::new("reported_waystone_repair"));
        app.update();
        assert!(route_stop(&app, ilo).is_some());
        app.world_mut().entity_mut(ilo).insert(Dead);
        app.update();
        assert_eq!(
            route_stop(&app, ilo),
            None,
            "a corpse never walks a rule's route"
        );
        assert_eq!(marker_id(&app, ilo), None);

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
                test_door(),
                Transform::from_translation(test_door().closed_position()),
            ))
            .id();
        let settled = journal_revision(&app);
        app.update();
        app.update();
        assert_eq!(route_stop(&app, rebuilt_ilo), Some(1));
        assert_eq!(
            marker_id(&app, rebuilt_ilo),
            Some(WorldRuleId::new("renamed_ilo_rounds"))
        );
        assert!(
            app.world()
                .get::<Transform>(rebuilt_door)
                .expect("rebuilt door transform")
                .translation
                == test_door().closed_position(),
            "the rebuilt door takes its desired closed state"
        );
        assert_eq!(journal_revision(&app), settled);
    }
}
