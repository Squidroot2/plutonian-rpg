use super::*;
use crate::{
    GameState,
    combat::{CombatPlugin, ConfirmedHit, Dead, Health, Hit},
    content::{
        ActorCapability, ActorKind, ContentId, StatusAttackKind, StatusCombinationPolicy,
        StatusDefinition, StatusDirection, StatusEventCondition, StatusGroupDefinition,
        StatusQuantity, StatusReapplicationPolicy, StatusRecipient, StatusStrength,
        StatusTriggerEvent, StatusUnit, Statuses,
    },
    dialogue::Dialogue,
    equipment::WeaponKind,
};
use bevy::{prelude::*, state::app::StatesPlugin, time::TimeUpdateStrategy};
use std::time::Duration;

const FIXED_STEP_MS: u64 = 100;

fn group(
    id: &str,
    quantity: StatusQuantity,
    direction: StatusDirection,
    unit: StatusUnit,
    combination: StatusCombinationPolicy,
    reapplication: StatusReapplicationPolicy,
    max_instances: u32,
    max_magnitude: f32,
) -> StatusGroupDefinition {
    StatusGroupDefinition {
        id: ContentId::new(id),
        quantity,
        direction,
        unit,
        combination,
        reapplication,
        max_instances,
        min_magnitude: None,
        max_magnitude,
    }
}

fn status(
    id: &str,
    group_id: &str,
    direction: StatusDirection,
    unit: StatusUnit,
    amount: f32,
    duration_s: Option<f32>,
    uses: Option<u32>,
    cooldown_s: Option<f32>,
) -> StatusDefinition {
    StatusDefinition {
        id: ContentId::new(id),
        name: id.into(),
        description: format!("Test status {id}."),
        group: ContentId::new(group_id),
        trigger: StatusTriggerEvent::ConfirmedHit,
        conditions: vec![StatusEventCondition::AttackKind(StatusAttackKind::Melee)],
        recipient: StatusRecipient::TargetActor,
        eligible_actors: vec![ActorKind::Player, ActorKind::Npc, ActorKind::Enemy],
        required_capabilities: vec![ActorCapability::Movement],
        strength: StatusStrength {
            direction,
            amount,
            unit,
        },
        duration_s,
        uses,
        cooldown_s,
    }
}

fn melee_hit_facts(weapon_kind: WeaponKind) -> ConfirmedEventFacts {
    ConfirmedEventFacts::Hit {
        attack_kind: StatusAttackKind::Melee,
        weapon_handedness: weapon_kind.handedness(),
        weapon_kind,
    }
}

fn headless_status_app(catalog: Statuses) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin, StatusesPlugin))
        .init_state::<GameState>()
        .init_resource::<Dialogue>()
        .insert_resource(catalog)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            FIXED_STEP_MS,
        )))
        .insert_resource(Time::<Fixed>::from_duration(Duration::from_millis(
            FIXED_STEP_MS,
        )));
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    app.update();
    app
}

fn spawn_actor(
    app: &mut App,
    kind: ActorKind,
    capabilities: &[ActorCapability],
    health: f64,
) -> Entity {
    app.world_mut()
        .spawn((
            StatusProfile::new(kind, capabilities.iter().copied()),
            ActorStatuses::default(),
            Health::new(health),
        ))
        .id()
}

fn key(effect_id: &str, grant_id: &str, source_actor: Entity) -> StatusSourceKey {
    StatusSourceKey {
        effect_id: ContentId::new(effect_id),
        grant_id: ContentId::new(grant_id),
        source_actor,
    }
}

#[test]
fn recipients_and_sources_are_independent_and_survive_source_despawn() {
    let catalog = Statuses {
        groups: vec![group(
            "slow",
            StatusQuantity::MovementSpeed,
            StatusDirection::Decrease,
            StatusUnit::Percent,
            StatusCombinationPolicy::Additive,
            StatusReapplicationPolicy::Accumulate,
            3,
            80.0,
        )],
        statuses: vec![status(
            "chill",
            "slow",
            StatusDirection::Decrease,
            StatusUnit::Percent,
            25.0,
            Some(4.0),
            None,
            Some(3.0),
        )],
    };
    let mut app = headless_status_app(catalog.clone());
    let attacker_a = spawn_actor(
        &mut app,
        ActorKind::Player,
        &[ActorCapability::Movement],
        100.0,
    );
    let attacker_b = spawn_actor(
        &mut app,
        ActorKind::Enemy,
        &[ActorCapability::Movement],
        100.0,
    );
    let npc = spawn_actor(
        &mut app,
        ActorKind::Npc,
        &[ActorCapability::Movement],
        100.0,
    );
    let other_enemy = spawn_actor(
        &mut app,
        ActorKind::Enemy,
        &[ActorCapability::Movement],
        100.0,
    );

    for (event_id, source, target) in [
        (1, attacker_a, npc),
        (2, attacker_b, npc),
        (3, attacker_a, other_enemy),
    ] {
        app.world_mut().write_message(ConfirmedStatusEvent {
            event_id: Some(StatusEventId(event_id)),
            source_actor: source,
            target_actor: Some(target),
            facts: melee_hit_facts(WeaponKind::Spear),
            candidates: vec![StatusGrantCandidate {
                effect_id: ContentId::new("chill"),
                grant_id: ContentId::new("frost_blade"),
            }],
        });
    }
    app.update();

    // Despawning attacker_a must not revoke or mutate the snapshot already on npc.
    app.world_mut().despawn(attacker_a);
    app.update();

    let npc_statuses = app
        .world()
        .get::<ActorStatuses>(npc)
        .expect("npc has statuses");
    assert_eq!(npc_statuses.instances().len(), 2);
    let npc_eval = npc_statuses.evaluate_quantity(&catalog, StatusQuantity::MovementSpeed);
    assert!((npc_eval.factor - 0.5).abs() < 1e-9);
    assert_eq!(npc_eval.contributors.len(), 2);
    assert_eq!(npc_eval.cooldowns.len(), 2);

    let enemy_eval = app
        .world()
        .get::<ActorStatuses>(other_enemy)
        .expect("enemy has statuses")
        .evaluate_quantity(&catalog, StatusQuantity::MovementSpeed);
    assert!((enemy_eval.factor - 0.75).abs() < 1e-9);
    assert_eq!(enemy_eval.contributors.len(), 1);
}

#[test]
fn rejects_ineligible_missing_defeated_condition_failed_and_duplicate_events() {
    let mut restricted = status(
        "npc_only_slow",
        "slow",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        20.0,
        Some(3.0),
        None,
        Some(2.0),
    );
    restricted.eligible_actors = vec![ActorKind::Npc];
    restricted.conditions = vec![
        StatusEventCondition::AttackKind(StatusAttackKind::Melee),
        StatusEventCondition::WeaponKind(WeaponKind::Staff),
    ];

    let catalog = Statuses {
        groups: vec![group(
            "slow",
            StatusQuantity::MovementSpeed,
            StatusDirection::Decrease,
            StatusUnit::Percent,
            StatusCombinationPolicy::Additive,
            StatusReapplicationPolicy::Accumulate,
            2,
            50.0,
        )],
        statuses: vec![restricted],
    };
    let mut app = headless_status_app(catalog.clone());
    let attacker = spawn_actor(
        &mut app,
        ActorKind::Player,
        &[ActorCapability::Movement],
        100.0,
    );
    let eligible_npc = spawn_actor(
        &mut app,
        ActorKind::Npc,
        &[ActorCapability::Movement],
        100.0,
    );
    let incapable_npc = spawn_actor(&mut app, ActorKind::Npc, &[ActorCapability::Casting], 100.0);
    let enemy = spawn_actor(
        &mut app,
        ActorKind::Enemy,
        &[ActorCapability::Movement],
        100.0,
    );
    let dead_npc = spawn_actor(
        &mut app,
        ActorKind::Npc,
        &[ActorCapability::Movement],
        100.0,
    );
    app.world_mut().entity_mut(dead_npc).insert(Dead);

    let cases = [
        (
            "unknown effect",
            Some(eligible_npc),
            "missing",
            melee_hit_facts(WeaponKind::Staff),
        ),
        (
            "wrong weapon",
            Some(eligible_npc),
            "npc_only_slow",
            melee_hit_facts(WeaponKind::Spear),
        ),
        (
            "missing target",
            None,
            "npc_only_slow",
            melee_hit_facts(WeaponKind::Staff),
        ),
        (
            "defeated target",
            Some(dead_npc),
            "npc_only_slow",
            melee_hit_facts(WeaponKind::Staff),
        ),
        (
            "ineligible kind",
            Some(enemy),
            "npc_only_slow",
            melee_hit_facts(WeaponKind::Staff),
        ),
        (
            "missing capability",
            Some(incapable_npc),
            "npc_only_slow",
            melee_hit_facts(WeaponKind::Staff),
        ),
    ];
    for (idx, (label, target, effect_id, facts)) in cases.into_iter().enumerate() {
        let event_id = u64::try_from(idx + 1).expect("index fits");
        app.world_mut().write_message(ConfirmedStatusEvent {
            event_id: Some(StatusEventId(event_id)),
            source_actor: attacker,
            target_actor: target,
            facts,
            candidates: vec![StatusGrantCandidate {
                effect_id: ContentId::new(effect_id),
                grant_id: ContentId::new("src"),
            }],
        });
        let _ = label;
    }

    // One valid event sent twice with the same event_id must grant only once.
    let valid_event = ConfirmedStatusEvent {
        event_id: Some(StatusEventId(99)),
        source_actor: attacker,
        target_actor: Some(eligible_npc),
        facts: melee_hit_facts(WeaponKind::Staff),
        candidates: vec![StatusGrantCandidate {
            effect_id: ContentId::new("npc_only_slow"),
            grant_id: ContentId::new("src"),
        }],
    };
    app.world_mut().write_message(valid_event.clone());
    app.world_mut().write_message(valid_event);
    app.update();

    assert_eq!(
        app.world()
            .get::<ActorStatuses>(eligible_npc)
            .expect("npc")
            .instances()
            .len(),
        1
    );
    for entity in [incapable_npc, enemy, dead_npc] {
        assert!(
            app.world()
                .get::<ActorStatuses>(entity)
                .expect("actor")
                .instances()
                .is_empty(),
            "rejected actor must stay empty"
        );
    }
}

#[test]
fn simultaneous_grants_are_ordered_by_catalog_key() {
    let catalog = Statuses {
        groups: vec![group(
            "slow",
            StatusQuantity::MovementSpeed,
            StatusDirection::Decrease,
            StatusUnit::Percent,
            StatusCombinationPolicy::Strongest,
            StatusReapplicationPolicy::Accumulate,
            3,
            80.0,
        )],
        statuses: vec![
            status(
                "alpha_slow",
                "slow",
                StatusDirection::Decrease,
                StatusUnit::Percent,
                25.0,
                Some(5.0),
                None,
                None,
            ),
            status(
                "zeta_slow",
                "slow",
                StatusDirection::Decrease,
                StatusUnit::Percent,
                25.0,
                Some(5.0),
                None,
                None,
            ),
        ],
    };
    let mut app = headless_status_app(catalog.clone());
    let attacker = spawn_actor(
        &mut app,
        ActorKind::Player,
        &[ActorCapability::Movement],
        100.0,
    );
    let target = spawn_actor(
        &mut app,
        ActorKind::Npc,
        &[ActorCapability::Movement],
        100.0,
    );

    // Submit zeta before alpha; catalog key ordering must admit alpha first so it wins the tie.
    app.world_mut().write_message(ConfirmedStatusEvent {
        event_id: Some(StatusEventId(1)),
        source_actor: attacker,
        target_actor: Some(target),
        facts: melee_hit_facts(WeaponKind::Spear),
        candidates: vec![
            StatusGrantCandidate {
                effect_id: ContentId::new("zeta_slow"),
                grant_id: ContentId::new("g"),
            },
            StatusGrantCandidate {
                effect_id: ContentId::new("alpha_slow"),
                grant_id: ContentId::new("g"),
            },
        ],
    });
    app.update();

    let eval = app
        .world()
        .get::<ActorStatuses>(target)
        .expect("target")
        .evaluate_quantity(&catalog, StatusQuantity::MovementSpeed);
    assert_eq!(eval.contributors.len(), 1);
    assert_eq!(
        eval.contributors[0].key.effect_id,
        ContentId::new("alpha_slow")
    );
    assert_eq!(eval.groups[0].suppressed.len(), 1);
    assert_eq!(
        eval.groups[0].suppressed[0].key.effect_id,
        ContentId::new("zeta_slow")
    );
}

#[test]
fn refresh_resets_timer_and_uses_without_banking_or_dropping_reservations() {
    let refresh_group = group(
        "discount",
        StatusQuantity::PowerCost,
        StatusDirection::Decrease,
        StatusUnit::Percent,
        StatusCombinationPolicy::Strongest,
        StatusReapplicationPolicy::Refresh,
        1,
        50.0,
    );
    let mut discount = status(
        "focus_discount",
        "discount",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        25.0,
        Some(4.0),
        Some(1),
        Some(6.0),
    );
    discount.required_capabilities = vec![ActorCapability::Casting];

    let mut state = ActorStatuses::default();
    let actor = Entity::from_bits(1);
    let src = key("focus_discount", "staff_perk", actor);

    let id = state
        .admit(&discount, &refresh_group, src)
        .expect("initial admit");
    assert!(
        !state.is_cooling_down(&src),
        "limited-use effect must not start cooldown on admission"
    );
    state.advance(3.0);
    assert!(state.reserve_use(id));
    assert_eq!(state.instance(id).expect("live").available_uses(), Some(0));

    // Refresh resets timer and restores max uses without banking spares or clearing reservation.
    let refreshed_id = state
        .admit(&discount, &refresh_group, src)
        .expect("refresh admit");
    assert_eq!(id, refreshed_id);
    let inst = state.instance(id).expect("live");
    assert_eq!(state.instances().len(), 1);
    assert_eq!(inst.remaining_s, Some(4.0));
    assert_eq!(inst.remaining_uses, Some(1));
    assert_eq!(inst.reserved_uses, 1);
    assert_eq!(inst.available_uses(), Some(0));
    assert!(!state.is_cooling_down(&src));
    let catalog = Statuses {
        groups: vec![refresh_group],
        statuses: vec![discount.clone()],
    };
    let available = state.evaluate_quantity_available(&catalog, StatusQuantity::PowerCost);
    assert!(available.contributors.is_empty());
    assert!((available.apply_to(20.0) - 20.0).abs() < 1e-9);

    // Releasing without spending starts no cooldown.
    assert!(state.release_reservation(id));
    assert!(!state.is_cooling_down(&src));

    // Committing the last reserved use removes the instance and starts cooldown.
    assert!(state.reserve_use(id));
    let outcome = state.commit_reserved_use(id).expect("commit succeeds");
    assert!(outcome.expired);
    assert!(outcome.cooldown_started);
    assert!(state.instances().is_empty());
    assert_eq!(state.cooldown_remaining(&src), Some(6.0));
    assert_eq!(
        state.admit(&discount, &refresh_group, src),
        Err(StatusRejection::SourceCoolingDown)
    );
}

#[test]
fn replace_retires_stronger_entry_and_accumulate_enforces_capacity_and_reentry() {
    let replace_group = group(
        "stance",
        StatusQuantity::MeleeDamage,
        StatusDirection::Increase,
        StatusUnit::Percent,
        StatusCombinationPolicy::Strongest,
        StatusReapplicationPolicy::Replace,
        1,
        100.0,
    );
    let strong = status(
        "strong",
        "stance",
        StatusDirection::Increase,
        StatusUnit::Percent,
        40.0,
        Some(5.0),
        None,
        None,
    );
    let weak = status(
        "weak",
        "stance",
        StatusDirection::Increase,
        StatusUnit::Percent,
        10.0,
        Some(2.0),
        None,
        None,
    );

    let mut replace_state = ActorStatuses::default();
    let src_a = key("strong", "g", Entity::from_bits(1));
    let src_b = key("weak", "g", Entity::from_bits(2));
    replace_state
        .admit(&strong, &replace_group, src_a)
        .expect("admit strong");
    replace_state
        .admit(&weak, &replace_group, src_b)
        .expect("replace with weak");
    assert_eq!(replace_state.instances().len(), 1);
    assert_eq!(replace_state.instances()[0].key, src_b);
    assert_eq!(replace_state.instances()[0].strength.amount, 10.0);

    let acc_group = group(
        "slow",
        StatusQuantity::MovementSpeed,
        StatusDirection::Decrease,
        StatusUnit::Percent,
        StatusCombinationPolicy::Additive,
        StatusReapplicationPolicy::Accumulate,
        2,
        50.0,
    );
    let slow = status(
        "slow",
        "slow",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        30.0,
        Some(4.0),
        None,
        Some(5.0),
    );
    let mut acc_state = ActorStatuses::default();
    let s1 = key("slow", "g", Entity::from_bits(1));
    let s2 = key("slow", "g", Entity::from_bits(2));
    let s3 = key("slow", "g", Entity::from_bits(3));
    acc_state.admit(&slow, &acc_group, s1).expect("first");
    acc_state.advance(1.5);
    acc_state.admit(&slow, &acc_group, s2).expect("second");

    // At capacity: third source rejected without extending timers or starting its cooldown.
    assert_eq!(
        acc_state.admit(&slow, &acc_group, s3),
        Err(StatusRejection::GroupAtCapacity)
    );
    assert!(!acc_state.is_cooling_down(&s3));
    assert!((acc_state.instances()[0].remaining_s.expect("timed") - 2.5).abs() < 1e-9);

    // At exact expiry of first slot, s3 can re-enter.
    acc_state.advance(2.5);
    assert_eq!(acc_state.instances().len(), 1);
    assert!(acc_state.admit(&slow, &acc_group, s3).is_ok());
    assert_eq!(acc_state.instances().len(), 2);
}

#[test]
fn combination_policies_caps_ties_and_suppressed_expiry() {
    let add_group = group(
        "add_dec",
        StatusQuantity::MovementSpeed,
        StatusDirection::Decrease,
        StatusUnit::Percent,
        StatusCombinationPolicy::Additive,
        StatusReapplicationPolicy::Accumulate,
        3,
        50.0,
    );
    let mult_group = group(
        "mult_dec",
        StatusQuantity::MovementSpeed,
        StatusDirection::Decrease,
        StatusUnit::Percent,
        StatusCombinationPolicy::Multiplicative,
        StatusReapplicationPolicy::Accumulate,
        3,
        40.0,
    );
    let strong_group = group(
        "strong_inc",
        StatusQuantity::MeleeDamage,
        StatusDirection::Increase,
        StatusUnit::Percent,
        StatusCombinationPolicy::Strongest,
        StatusReapplicationPolicy::Accumulate,
        3,
        100.0,
    );
    let catalog = Statuses {
        groups: vec![add_group, mult_group, strong_group],
        statuses: vec![
            status(
                "add_30",
                "add_dec",
                StatusDirection::Decrease,
                StatusUnit::Percent,
                30.0,
                Some(4.0),
                None,
                None,
            ),
            status(
                "mult_20",
                "mult_dec",
                StatusDirection::Decrease,
                StatusUnit::Percent,
                20.0,
                Some(4.0),
                None,
                None,
            ),
            status(
                "str_30",
                "strong_inc",
                StatusDirection::Increase,
                StatusUnit::Percent,
                30.0,
                Some(2.0),
                None,
                None,
            ),
            status(
                "str_20",
                "strong_inc",
                StatusDirection::Increase,
                StatusUnit::Percent,
                20.0,
                Some(5.0),
                None,
                None,
            ),
        ],
    };

    let mut state = ActorStatuses::default();
    let actor = Entity::from_bits(1);
    // Additive: 30% + 30% = 60% clamped to 50% -> factor 0.5.
    // Multiplicative: 20% + 20% => 0.8 * 0.8 = 0.64 (36% reduction, under 40% cap).
    // Combined MovementSpeed factor: 0.5 * 0.64 = 0.32.
    state
        .admit(
            catalog.get(ContentId::new("add_30")).expect("def"),
            catalog.group(ContentId::new("add_dec")).expect("g"),
            key("add_30", "a", actor),
        )
        .expect("admit");
    state
        .admit(
            catalog.get(ContentId::new("add_30")).expect("def"),
            catalog.group(ContentId::new("add_dec")).expect("g"),
            key("add_30", "b", actor),
        )
        .expect("admit");
    state
        .admit(
            catalog.get(ContentId::new("mult_20")).expect("def"),
            catalog.group(ContentId::new("mult_dec")).expect("g"),
            key("mult_20", "a", actor),
        )
        .expect("admit");
    state
        .admit(
            catalog.get(ContentId::new("mult_20")).expect("def"),
            catalog.group(ContentId::new("mult_dec")).expect("g"),
            key("mult_20", "b", actor),
        )
        .expect("admit");

    let speed_eval = state.evaluate_quantity(&catalog, StatusQuantity::MovementSpeed);
    assert!((speed_eval.factor - 0.32).abs() < 1e-9);
    assert!((speed_eval.apply_to(10.0) - 3.2).abs() < 1e-9);
    // Repeated read-only evaluation returns the same result without mutating state.
    assert_eq!(
        speed_eval,
        state.evaluate_quantity(&catalog, StatusQuantity::MovementSpeed)
    );

    // Adding a third 30% slow in the 50%-capped additive group must not mark it as contributing.
    assert_capped_additive_contributors(&mut state, &catalog, actor);

    // Strongest-only: winner is 30% (2s); runner-up 20% (5s) is suppressed and keeps aging.
    let s_group = catalog.group(ContentId::new("strong_inc")).expect("g");
    state
        .admit(
            catalog.get(ContentId::new("str_30")).expect("def"),
            s_group,
            key("str_30", "a", actor),
        )
        .expect("admit");
    state
        .admit(
            catalog.get(ContentId::new("str_20")).expect("def"),
            s_group,
            key("str_20", "b", actor),
        )
        .expect("admit");
    let before = state.evaluate_quantity(&catalog, StatusQuantity::MeleeDamage);
    assert!((before.factor - 1.3).abs() < 1e-9);
    assert_eq!(before.groups[0].suppressed.len(), 1);
    assert!(before.groups[0].suppressed[0].suppressed);

    state.advance(2.0);
    let after = state.evaluate_quantity(&catalog, StatusQuantity::MeleeDamage);
    assert!((after.factor - 1.2).abs() < 1e-9);
    assert_eq!(after.contributors.len(), 1);
    assert!((after.contributors[0].remaining_s.expect("timed") - 3.0).abs() < 1e-9);
    assert!(after.groups[0].suppressed.is_empty());
}

fn assert_capped_additive_contributors(
    state: &mut ActorStatuses,
    catalog: &Statuses,
    actor: Entity,
) {
    state
        .admit(
            catalog.get(ContentId::new("add_30")).expect("def"),
            catalog.group(ContentId::new("add_dec")).expect("g"),
            key("add_30", "c", actor),
        )
        .expect("admit");
    let capped_eval = state.evaluate_quantity(catalog, StatusQuantity::MovementSpeed);
    let add_group_eval = capped_eval
        .groups
        .iter()
        .find(|g| g.group_id == ContentId::new("add_dec"))
        .expect("additive group evaluated");
    assert_eq!(add_group_eval.raw_magnitude, 90.0);
    assert_eq!(add_group_eval.clamped_magnitude, 50.0);
    assert_eq!(add_group_eval.contributors.len(), 2);
    assert_eq!(
        add_group_eval.contributors[0].key,
        key("add_30", "a", actor)
    );
    assert_eq!(
        add_group_eval.contributors[1].key,
        key("add_30", "b", actor)
    );
}

#[test]
fn pause_and_loading_freeze_timers_without_catchup_and_deadlines_clear_cleanly() {
    let catalog = Statuses {
        groups: vec![group(
            "slow",
            StatusQuantity::MovementSpeed,
            StatusDirection::Decrease,
            StatusUnit::Percent,
            StatusCombinationPolicy::Additive,
            StatusReapplicationPolicy::Accumulate,
            2,
            50.0,
        )],
        statuses: vec![status(
            "chill",
            "slow",
            StatusDirection::Decrease,
            StatusUnit::Percent,
            20.0,
            Some(0.5),
            None,
            Some(1.0),
        )],
    };
    let mut app = headless_status_app(catalog);
    let actor = spawn_actor(
        &mut app,
        ActorKind::Player,
        &[ActorCapability::Movement],
        100.0,
    );
    let src = key("chill", "g", actor);
    app.world_mut().write_message(ConfirmedStatusEvent {
        event_id: Some(StatusEventId(1)),
        source_actor: actor,
        target_actor: Some(actor),
        facts: melee_hit_facts(WeaponKind::Spear),
        candidates: vec![StatusGrantCandidate {
            effect_id: ContentId::new("chill"),
            grant_id: ContentId::new("g"),
        }],
    });
    app.update();
    let initial_rem = app
        .world()
        .get::<ActorStatuses>(actor)
        .expect("actor")
        .instances()[0]
        .remaining_s
        .expect("timed");

    // Pause and Loading must not advance duration or cooldown, with no catch-up on resume.
    for frozen_state in [GameState::Paused, GameState::Loading] {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(frozen_state);
        for _ in 0..5 {
            app.update();
        }
        let rem = app
            .world()
            .get::<ActorStatuses>(actor)
            .expect("actor")
            .instances()[0]
            .remaining_s
            .expect("timed");
        assert!((rem - initial_rem).abs() < 1e-9);
    }

    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    app.update();
    let after_one = app
        .world()
        .get::<ActorStatuses>(actor)
        .expect("actor")
        .instances()[0]
        .remaining_s
        .expect("timed");
    assert!((initial_rem - after_one - 0.1).abs() < 1e-6);

    // Unused timed expiry clears the instance without starting a new cooldown.
    let mut unused_limited = ActorStatuses::default();
    let limited_def = status(
        "charge",
        "slow",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        20.0,
        Some(0.5),
        Some(1),
        Some(3.0),
    );
    let slow_group = group(
        "slow",
        StatusQuantity::MovementSpeed,
        StatusDirection::Decrease,
        StatusUnit::Percent,
        StatusCombinationPolicy::Additive,
        StatusReapplicationPolicy::Accumulate,
        2,
        50.0,
    );
    let limited_src = key("charge", "g", actor);
    unused_limited
        .admit(&limited_def, &slow_group, limited_src)
        .expect("admit");
    unused_limited.advance(0.5);
    assert!(unused_limited.instances().is_empty());
    assert!(!unused_limited.is_cooling_down(&limited_src));
    let _ = src;
}

#[test]
fn death_clears_defeated_actor_without_revoking_grants_and_never_recurses() {
    let catalog = Statuses {
        groups: vec![group(
            "slow",
            StatusQuantity::MovementSpeed,
            StatusDirection::Decrease,
            StatusUnit::Percent,
            StatusCombinationPolicy::Additive,
            StatusReapplicationPolicy::Accumulate,
            2,
            50.0,
        )],
        statuses: vec![status(
            "chill",
            "slow",
            StatusDirection::Decrease,
            StatusUnit::Percent,
            20.0,
            Some(4.0),
            None,
            Some(5.0),
        )],
    };
    let mut app = headless_status_app(catalog);
    let attacker = spawn_actor(
        &mut app,
        ActorKind::Player,
        &[ActorCapability::Movement],
        5.0,
    );
    let victim = spawn_actor(
        &mut app,
        ActorKind::Enemy,
        &[ActorCapability::Movement],
        100.0,
    );

    // Attacker slows victim, then attacker also receives a slow.
    for (id, source, target) in [(1, attacker, victim), (2, victim, attacker)] {
        app.world_mut().write_message(ConfirmedStatusEvent {
            event_id: Some(StatusEventId(id)),
            source_actor: source,
            target_actor: Some(target),
            facts: melee_hit_facts(WeaponKind::Spear),
            candidates: vec![StatusGrantCandidate {
                effect_id: ContentId::new("chill"),
                grant_id: ContentId::new("g"),
            }],
        });
    }
    let mut hit_cursor = app.world().resource::<Messages<Hit>>().get_cursor_current();
    let mut confirmed_cursor = app
        .world()
        .resource::<Messages<ConfirmedHit>>()
        .get_cursor_current();
    app.update();

    assert_eq!(
        hit_cursor
            .read(app.world().resource::<Messages<Hit>>())
            .count(),
        0
    );
    assert_eq!(
        confirmed_cursor
            .read(app.world().resource::<Messages<ConfirmedHit>>())
            .count(),
        0
    );
    let pre_death = app
        .world()
        .get::<ActorStatuses>(attacker)
        .expect("attacker");
    assert_eq!(pre_death.instances().len(), 1);
    assert_eq!(pre_death.cooldowns().len(), 1);

    // Defeating attacker clears attacker's state without removing the grant on victim.
    app.world_mut().write_message(Hit {
        source: victim,
        target: attacker,
        damage: 10,
        contact: None,
    });
    app.update();

    let attacker_statuses = app
        .world()
        .get::<ActorStatuses>(attacker)
        .expect("attacker");
    assert!(attacker_statuses.instances().is_empty());
    assert!(attacker_statuses.cooldowns().is_empty());
    assert_eq!(
        app.world()
            .get::<ActorStatuses>(victim)
            .expect("victim")
            .instances()
            .len(),
        1
    );
}

#[test]
fn advance_statuses_does_not_mark_idle_actors_changed() {
    let catalog = Statuses {
        groups: vec![group(
            "slow",
            StatusQuantity::MovementSpeed,
            StatusDirection::Decrease,
            StatusUnit::Percent,
            StatusCombinationPolicy::Additive,
            StatusReapplicationPolicy::Accumulate,
            2,
            50.0,
        )],
        statuses: vec![status(
            "chill",
            "slow",
            StatusDirection::Decrease,
            StatusUnit::Percent,
            20.0,
            Some(1.0),
            None,
            None,
        )],
    };
    let mut app = headless_status_app(catalog);
    let idle = spawn_actor(
        &mut app,
        ActorKind::Npc,
        &[ActorCapability::Movement],
        100.0,
    );
    app.update();
    let changed_before = app
        .world()
        .entity(idle)
        .get_ref::<ActorStatuses>()
        .expect("idle actor has statuses")
        .last_changed();

    app.update();
    let changed_after = app
        .world()
        .entity(idle)
        .get_ref::<ActorStatuses>()
        .expect("idle actor has statuses")
        .last_changed();
    assert_eq!(
        changed_before, changed_after,
        "idle ActorStatuses must not trigger Changed<ActorStatuses> on empty fixed ticks"
    );
}
