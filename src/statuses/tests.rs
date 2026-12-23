use super::*;
use crate::{
    GameState,
    combat::{AttackOrigin, CombatPlugin, ConfirmedHit, Dead, Health, Hit},
    content::{
        ActorCapability, ActorKind, ContentId, StatusAttackKind, StatusCombinationPolicy,
        StatusDefinition, StatusDirection, StatusEventCondition, StatusGroupDefinition,
        StatusQuantity, StatusReapplicationPolicy, StatusRecipient, StatusStrength,
        StatusTriggerEvent, StatusUnit, Statuses, test_skills, test_statuses,
    },
    dialogue::Dialogue,
    equipment::WeaponKind,
    inventory::ItemKind,
    skills::{SkillModifiers, SkillRanks},
    weapon::Hand,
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
        origin: crate::combat::AttackOrigin::Other,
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

#[test]
fn advance_skips_uses_only_actors_without_marking_them_changed() {
    // Regression for the change-detection hygiene rule: advancing a
    // uses-only charge changes nothing with time, so the advance system
    // must not deref-mut it every fixed tick; a timed neighbour still ticks.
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
        statuses: vec![
            status(
                "timed_chill",
                "slow",
                StatusDirection::Decrease,
                StatusUnit::Percent,
                20.0,
                Some(4.0),
                None,
                None,
            ),
            status(
                "stored_charge",
                "slow",
                StatusDirection::Decrease,
                StatusUnit::Percent,
                20.0,
                None,
                Some(1),
                None,
            ),
        ],
    };
    let mut app = headless_status_app(catalog.clone());
    let timed_actor = spawn_actor(
        &mut app,
        ActorKind::Npc,
        &[ActorCapability::Movement],
        100.0,
    );
    let stored_actor = spawn_actor(
        &mut app,
        ActorKind::Npc,
        &[ActorCapability::Movement],
        100.0,
    );
    for (actor, effect_id) in [
        (timed_actor, "timed_chill"),
        (stored_actor, "stored_charge"),
    ] {
        let definition = catalog.get(ContentId::new(effect_id)).expect("effect");
        let group = catalog.group(definition.group).expect("group");
        app.world_mut()
            .get_mut::<ActorStatuses>(actor)
            .expect("actor statuses")
            .admit(definition, group, key(effect_id, "g", actor))
            .expect("admitted");
    }
    app.update();
    app.update();
    let tick = |world: &World, actor: Entity| {
        world
            .entity(actor)
            .get_ref::<ActorStatuses>()
            .expect("actor statuses")
            .last_changed()
    };
    let (timed_before, stored_before) = (
        tick(app.world(), timed_actor),
        tick(app.world(), stored_actor),
    );
    app.update();
    assert_eq!(
        tick(app.world(), stored_actor),
        stored_before,
        "uses-only actor must not be marked changed by time advance"
    );
    assert_ne!(
        tick(app.world(), timed_actor),
        timed_before,
        "timed actor still advances"
    );
}

#[test]
fn batch_reservation_is_atomic_and_release_and_commit_only_touch_live_instances() {
    let discount_group = group(
        "discount",
        StatusQuantity::PowerCost,
        StatusDirection::Decrease,
        StatusUnit::Percent,
        StatusCombinationPolicy::Additive,
        StatusReapplicationPolicy::Accumulate,
        3,
        80.0,
    );
    let charge = status(
        "charge",
        "discount",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        20.0,
        None,
        Some(2),
        Some(6.0),
    );
    let single = status(
        "single_charge",
        "discount",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        20.0,
        None,
        Some(1),
        Some(6.0),
    );
    let actor = Entity::from_bits(1);
    let a_key = key("charge", "a", actor);
    let b_key = key("single_charge", "b", actor);

    // Atomicity: a batch that cannot fully reserve leaves nothing behind.
    let mut state = ActorStatuses::default();
    let a = state
        .admit(&charge, &discount_group, a_key)
        .expect("admit a");
    let b = state
        .admit(&single, &discount_group, b_key)
        .expect("admit b");
    assert!(state.reserve_uses(&[a, b]));
    assert!(!state.reserve_uses(&[a, b]), "b has no unreserved use left");
    assert_eq!(
        state.instance(a).expect("a live").reserved_uses,
        1,
        "failed batch must not add a second reservation to a"
    );
    assert_eq!(state.release_reservations(&[a, b]), 2);
    assert_eq!(state.release_reservations(&[a, b]), 0);
    assert!(
        !state.is_cooling_down(&a_key) && !state.is_cooling_down(&b_key),
        "release starts no cooldown"
    );

    // Commit spends exactly the reserved uses, together: a keeps its spare
    // use, b spends its last one and expires into its cooldown.
    assert!(state.reserve_uses(&[a, b]));
    let outcomes = state.commit_reserved_uses(&[a, b]);
    assert_eq!(outcomes.len(), 2);
    assert!(!outcomes[0].expired);
    assert!(outcomes[1].expired);
    assert_eq!(state.instance(a).expect("a live").remaining_uses, Some(1));
    assert!(state.instance(b).is_none());

    // A replaced predecessor cannot release or debit its successor.
    let replace_group = group(
        "stance_discount",
        StatusQuantity::PowerCost,
        StatusDirection::Decrease,
        StatusUnit::Percent,
        StatusCombinationPolicy::Strongest,
        StatusReapplicationPolicy::Replace,
        1,
        80.0,
    );
    let first_def = status(
        "first_discount",
        "stance_discount",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        30.0,
        None,
        Some(1),
        Some(6.0),
    );
    let second_def = status(
        "second_discount",
        "stance_discount",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        10.0,
        None,
        Some(1),
        Some(6.0),
    );
    let second_key = key("second_discount", "g", actor);
    let mut replaced = ActorStatuses::default();
    let first = replaced
        .admit(
            &first_def,
            &replace_group,
            key("first_discount", "g", actor),
        )
        .expect("admit first");
    assert!(replaced.reserve_use(first));
    let second = replaced
        .admit(&second_def, &replace_group, second_key)
        .expect("replace with second");
    assert_ne!(first, second);
    assert!(replaced.commit_reserved_uses(&[first]).is_empty());
    assert_eq!(replaced.release_reservations(&[first]), 0);
    let successor = replaced.instance(second).expect("successor live");
    assert_eq!(successor.remaining_uses, Some(1));
    assert_eq!(successor.reserved_uses, 0);
    assert!(!replaced.is_cooling_down(&second_key));

    // An expired reservation is simply gone: nothing to release or commit,
    // and no cooldown starts from the unused expiry.
    let timed = status(
        "timed_charge",
        "discount",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        20.0,
        Some(0.5),
        Some(1),
        Some(6.0),
    );
    let timed_key = key("timed_charge", "g", actor);
    let mut expiring = ActorStatuses::default();
    let timed_id = expiring
        .admit(&timed, &discount_group, timed_key)
        .expect("admit timed");
    assert!(expiring.reserve_use(timed_id));
    expiring.advance(0.5);
    assert!(expiring.instances().is_empty());
    assert_eq!(expiring.release_reservations(&[timed_id]), 0);
    assert!(expiring.commit_reserved_uses(&[timed_id]).is_empty());
    assert!(!expiring.is_cooling_down(&timed_key));
}

#[test]
fn available_evaluation_never_promotes_a_suppressed_runner_up() {
    let strong_group = group(
        "discount",
        StatusQuantity::PowerCost,
        StatusDirection::Decrease,
        StatusUnit::Percent,
        StatusCombinationPolicy::Strongest,
        StatusReapplicationPolicy::Accumulate,
        2,
        80.0,
    );
    let winner = status(
        "winner_discount",
        "discount",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        30.0,
        None,
        Some(1),
        Some(6.0),
    );
    let runner = status(
        "runner_discount",
        "discount",
        StatusDirection::Decrease,
        StatusUnit::Percent,
        20.0,
        None,
        Some(1),
        Some(6.0),
    );
    let catalog = Statuses {
        groups: vec![strong_group],
        statuses: vec![winner.clone(), runner.clone()],
    };
    let actor = Entity::from_bits(1);
    let mut state = ActorStatuses::default();
    let winner_id = state
        .admit(
            &winner,
            catalog.group(ContentId::new("discount")).expect("group"),
            key("winner_discount", "g", actor),
        )
        .expect("admit winner");
    state
        .admit(
            &runner,
            catalog.group(ContentId::new("discount")).expect("group"),
            key("runner_discount", "g", actor),
        )
        .expect("admit runner");

    // With the winner reserved for another action, a new evaluation gets no
    // discount from this group instead of spending the runner-up instead.
    assert!(state.reserve_use(winner_id));
    let reserved = state.evaluate_quantity_available(&catalog, StatusQuantity::PowerCost);
    assert!(reserved.contributors.is_empty());
    assert!((reserved.factor - 1.0).abs() < 1e-9);

    assert!(state.release_reservation(winner_id));
    let free = state.evaluate_quantity_available(&catalog, StatusQuantity::PowerCost);
    assert_eq!(free.contributors.len(), 1);
    assert_eq!(free.contributors[0].id, winner_id);
    assert!((free.factor - 0.7).abs() < 1e-9);
}

const BATTLEMAGE: ContentId = ContentId::new("battlemage");
const NEXT_CAST_DISCOUNT_ID: ContentId = ContentId::new("next_cast_discount");

fn perk_trigger_app(learned: bool) -> (App, Entity, Entity) {
    let mut app = headless_status_app(test_statuses().clone());
    let modifiers = if learned {
        SkillModifiers::derive(
            test_skills(),
            &SkillRanks::default().with_rank(BATTLEMAGE, 1),
        )
        .expect("shipped battlemage rank derives")
    } else {
        SkillModifiers::default()
    };
    let player = app
        .world_mut()
        .spawn((
            StatusProfile::new(
                ActorKind::Player,
                [
                    ActorCapability::Movement,
                    ActorCapability::Casting,
                    ActorCapability::MeleeAttack,
                ],
            ),
            ActorStatuses::default(),
            Health::new(100.0),
            modifiers,
        ))
        .id();
    let target = spawn_actor(
        &mut app,
        ActorKind::Enemy,
        &[ActorCapability::Movement],
        100.0,
    );
    (app, player, target)
}

fn discount_instances(statuses: &ActorStatuses) -> Vec<&StatusInstance> {
    statuses
        .instances()
        .iter()
        .filter(|instance| instance.key.effect_id == NEXT_CAST_DISCOUNT_ID)
        .collect()
}

#[test]
fn only_a_confirmed_staff_swing_from_the_learned_perk_grants_the_discount() {
    let staff = AttackOrigin::Swing {
        hand: Hand::Main,
        item: ItemKind::HushcapStaff,
        weapon: WeaponKind::Staff,
    };
    let cases = [
        ("staff swing with the perk", staff, true, 1, true),
        ("staff swing without the perk", staff, false, 1, false),
        (
            "sword swing with the perk",
            AttackOrigin::Swing {
                hand: Hand::Main,
                item: ItemKind::Shortsword,
                weapon: WeaponKind::Shortsword,
            },
            true,
            1,
            false,
        ),
        (
            "projectile with the perk",
            AttackOrigin::Projectile,
            true,
            1,
            false,
        ),
        (
            "fist with the perk",
            AttackOrigin::Fist { hand: Hand::Main },
            true,
            1,
            false,
        ),
        (
            "other delivery with the perk",
            AttackOrigin::Other,
            true,
            1,
            false,
        ),
        ("unconfirmed staff touch", staff, true, 0, false),
    ];
    for (label, origin, learned, damage, expect_discount) in cases {
        let (mut app, player, target) = perk_trigger_app(learned);
        // The attacker deliberately carries no WeaponAttack or equipment
        // here: the grant can only come from the origin captured on the
        // hit, never from whatever the source holds at confirmation time.
        app.world_mut().write_message(Hit {
            source: player,
            target,
            damage,
            contact: None,
            origin,
        });
        app.update();
        let statuses = app
            .world()
            .get::<ActorStatuses>(player)
            .expect("attacker statuses");
        let discounts = discount_instances(statuses);
        assert_eq!(
            discounts.len(),
            usize::from(expect_discount),
            "{label} must grant the discount {expect_discount} times"
        );
        if expect_discount {
            let definition = test_statuses()
                .get(NEXT_CAST_DISCOUNT_ID)
                .expect("shipped discount status");
            assert_eq!(discounts[0].key.grant_id, BATTLEMAGE, "{label}");
            assert_eq!(discounts[0].key.source_actor, player, "{label}");
            assert_eq!(
                discounts[0].remaining_uses, definition.uses,
                "{label} grants the catalog use budget"
            );
            assert_eq!(discounts[0].reserved_uses, 0, "{label}");
        }
    }
}

#[test]
fn repeated_staff_hits_refresh_one_discount_without_spare_uses_or_cooldown() {
    let (mut app, player, target) = perk_trigger_app(true);
    let staff = AttackOrigin::Swing {
        hand: Hand::Main,
        item: ItemKind::HushcapStaff,
        weapon: WeaponKind::Staff,
    };
    for _ in 0..2 {
        app.world_mut().write_message(Hit {
            source: player,
            target,
            damage: 1,
            contact: None,
            origin: staff,
        });
        app.update();
    }
    let statuses = app
        .world()
        .get::<ActorStatuses>(player)
        .expect("attacker statuses");
    let discounts = discount_instances(statuses);
    assert_eq!(discounts.len(), 1, "refresh keeps a single charge");
    let definition = test_statuses()
        .get(NEXT_CAST_DISCOUNT_ID)
        .expect("shipped discount status");
    assert_eq!(discounts[0].remaining_uses, definition.uses);
    assert_eq!(discounts[0].reserved_uses, 0);
    assert!(
        !statuses.is_cooling_down(&discounts[0].key),
        "refresh must not start the post-use cooldown"
    );
}
