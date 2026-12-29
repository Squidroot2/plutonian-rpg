//! Headless integration tests for thrown bombs (`MethaneBomb` and `FrostBomb`):
//! equip, Agility-scaled throw, dodge cancel, arcing projectile impact & AoE
//! resolution (defense, hit reaction, XP contribution, Frost Bomb slow),
//! point-blank self-damage, transient cleanup on Area transfer/death/sleep,
//! and crafting station recipe requirements.

use super::*;
use crate::{
    attributes::{AttributeId, AttributeRanks},
    camera::Orbit,
    combat::{CombatState, Defense, HitReaction, mitigated_damage},
    consumables::{BombBurst, BombDetonated, DrinkCycle, ThrownBomb},
    content::{ConsumableEffect, ContentId, Items, Recipes},
    crafting::{ActiveCraftingStation, CraftAmount, CraftRequest, KnownRecipes},
    enemy::Enemy,
    inventory::{EquippedConsumable, SelectConsumable},
    player::{DODGE_KEY, Dodge, PLAYER_GROUND_OFFSET},
    save::SleepWithoutSaving,
    statuses::ActorStatuses,
    terrain::walkable_height,
    test_app::{spawn_crafting_station, step_until},
};
use bevy::ecs::system::RunSystemOnce;

#[derive(Resource, Default)]
struct RecordedDetonations(Vec<BombDetonated>);

fn record_detonation(detonation: On<BombDetonated>, mut log: ResMut<RecordedDetonations>) {
    log.0.push(*detonation);
}

fn bomb_stats(app: &App, item: ItemKind) -> (u16, f32, u16, Option<ContentId>, f32) {
    let items = app.world().resource::<Items>();
    let duration_s = items[item]
        .use_duration_s()
        .expect("bomb item must define use duration");
    match items[item].consumable_effect() {
        Some(ConsumableEffect::ThrownBomb {
            damage,
            blast_radius_m,
            self_damage,
            on_hit_status,
        }) => (
            damage,
            blast_radius_m,
            self_damage,
            on_hit_status,
            duration_s,
        ),
        other => panic!("expected ThrownBomb effect for {item}, got {other:?}"),
    }
}

fn finish_throw(app: &mut App) {
    step_until(app, 120, |world| {
        !world.actor_data::<DrinkCycle>().is_drinking()
    });
}

fn equip_bombs(app: &mut App, item: ItemKind, count: u32) {
    let items = app.world().resource::<Items>().clone();
    assert!(
        app.world_mut()
            .actor_data_mut::<Inventory>()
            .add(item, count, &items)
    );
    app.world_mut().trigger(SelectConsumable(Some(item)));
    assert_eq!(
        app.world().actor_data::<EquippedConsumable>().kind(),
        Some(item)
    );
}

fn start_throw(app: &mut App, stage: &str) {
    tap_key(app, KeyCode::KeyF, "f");
    let world = app.world();
    assert!(
        world.actor_data::<DrinkCycle>().is_drinking(),
        "[{stage}] pressing UseConsumable must begin the throw cycle (grounded={}, pos={:?}, dialogue_open={}, equipped={:?})",
        world.actor_data::<Player>().grounded,
        world.actor_data::<Transform>().translation,
        world.resource::<crate::dialogue::Dialogue>().is_open(),
        world.actor_data::<EquippedConsumable>().kind(),
    );
}

fn stage_blast_targets(app: &mut App, positions: [Vec3; 3]) -> [Entity; 3] {
    let world = app.world_mut();
    let mut entities: Vec<Entity> = world
        .query_filtered::<Entity, (
            With<Enemy>,
            With<crate::enemy::GroundMovement>,
            With<Health>,
            With<HitReaction>,
            With<ActorStatuses>,
            Without<Dead>,
        )>()
        .iter(world)
        .collect();
    entities.sort_unstable();
    entities.truncate(3);
    assert_eq!(
        entities.len(),
        3,
        "Nivalis Basin must have at least 3 living enemies"
    );
    for (&entity, position) in entities.iter().zip(positions) {
        let mut target = world.entity_mut(entity);
        target
            .get_mut::<Transform>()
            .expect("enemy transform")
            .translation = position;
        if let Some(mut pos) = target.get_mut::<Position>() {
            pos.0 = position;
        }
        if let Some(mut vel) = target.get_mut::<LinearVelocity>() {
            vel.0 = Vec3::ZERO;
        }
        target.get_mut::<Health>().expect("enemy health").restore();
        target
            .get_mut::<ActorStatuses>()
            .expect("enemy statuses")
            .clear();
    }
    [entities[0], entities[1], entities[2]]
}

const THROW_ORIGIN: Vec3 = Vec3::new(-40.0, 4.0, 60.0);

fn place_player_on_flats(app: &mut App) {
    let player_entity = app.world().player_entity();
    let spawn_pos = app
        .world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  mut players: Query<(&mut Player, &mut Dodge, &mut Transform)>| {
                let ground_y = walkable_height(
                    &spatial,
                    &SpatialQueryFilter::from_excluded_entities([player_entity]),
                    THROW_ORIGIN,
                    12.0,
                    0.0,
                )
                .expect("walkable ground on Listening Flats");
                let spawn_pos = Vec3::new(
                    THROW_ORIGIN.x,
                    ground_y + PLAYER_GROUND_OFFSET,
                    THROW_ORIGIN.z,
                );
                let (mut player, mut dodge, mut transform) =
                    players.get_mut(player_entity).expect("player components");
                player.respawn(&mut dodge, &mut transform, spawn_pos);
                player.grounded = false;
                transform.rotation = Quat::IDENTITY;
                spawn_pos
            },
        )
        .expect("place player on Listening Flats");
    app.world_mut().actor_data_mut::<Position>().0 = spawn_pos;
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    app.world_mut().resource_mut::<Orbit>().pitch = 0.0;
    step_until(app, 60, |world| world.actor_data::<Player>().grounded);
    *app.world_mut().resource_mut::<crate::dialogue::Dialogue>() =
        crate::dialogue::Dialogue::default();
    app.update();
}

fn assert_point_blank_self_damage(app: &mut App, bomb: ItemKind, self_damage: u16) {
    let player_hp_before = app.world().actor_data::<Health>().current();
    let player_defense = app.world().actor_data::<Defense>().0;
    app.world_mut().resource_mut::<Orbit>().pitch = 1.45;
    app.update();
    start_throw(app, "point_blank");
    finish_throw(app);
    // Start a melee swing while the point-blank bomb is about to detonate to
    // guard against self-damage falling through to weapon-hit status routing.
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .press(MouseButton::Left);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<MouseButton>>()
        .release(MouseButton::Left);
    step_until(app, 100, |world| {
        world.query::<&ThrownBomb>().iter(world).next().is_none()
    });
    app.update();
    let player_hp_after = app.world().actor_data::<Health>().current();
    assert_eq!(
        player_hp_after,
        player_hp_before - f64::from(mitigated_damage(self_damage, player_defense)),
        "point-blank {bomb} detonation must apply modest self-damage"
    );
    assert!(
        app.world()
            .actor_data::<ActorStatuses>()
            .instances()
            .is_empty(),
        "point-blank {bomb} self-damage must not trigger weapon-hit statuses on the thrower"
    );
}

#[test]
fn thrown_bombs_full_cycle_aoe_status_and_point_blank_self_damage() {
    for bomb in [ItemKind::MethaneBomb, ItemKind::FrostBomb] {
        let mut app = playing_game();
        app.init_resource::<RecordedDetonations>()
            .add_observer(record_detonation);

        let (damage, _radius, self_damage, expected_status, base_duration) = bomb_stats(&app, bomb);

        // Give the player high Agility so we verify Agility-scaled throw duration.
        let ranks = AttributeRanks::default().with_rank(AttributeId::Agility, 60);
        let expected_duration = base_duration / ranks.weapon_speed();
        *app.world_mut().actor_data_mut::<AttributeRanks>() = ranks;
        equip_bombs(&mut app, bomb, 3);
        place_player_on_flats(&mut app);

        // 1. Start throw -> Agility-scaled duration, nothing spent yet.
        start_throw(&mut app, "first");
        match *app.world().actor_data::<DrinkCycle>() {
            DrinkCycle::Drinking { item, duration, .. } => {
                assert_eq!(item, bomb);
                assert!(
                    (duration - expected_duration).abs() < 1e-4,
                    "throw duration must scale with Agility weapon speed"
                );
            }
            DrinkCycle::Idle => panic!("expected active throw cycle"),
        }
        assert_eq!(app.world().actor_data::<Inventory>().count(bomb), 3);

        // 2. Dodge cancels unspent and spawns no projectile.
        tap_key(&mut app, DODGE_KEY, " ");
        app.update();
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        assert_eq!(app.world().actor_data::<Inventory>().count(bomb), 3);
        assert_eq!(
            app.world_mut()
                .query::<&ThrownBomb>()
                .iter(app.world())
                .count(),
            0
        );
        step_until(&mut app, 60, |world| {
            !world.actor_data::<Dodge>().active() && world.actor_data::<Player>().grounded
        });

        // 3. Start and complete throw -> consumes 1 bomb and launches an arcing projectile.
        let throw_pos = app.world().actor_data::<Transform>().translation;
        start_throw(&mut app, "aoe");
        finish_throw(&mut app);
        assert_eq!(app.world().actor_data::<Inventory>().count(bomb), 2);
        let initial_y = app
            .world_mut()
            .query::<(&ThrownBomb, &Transform)>()
            .single(app.world())
            .expect("completing throw must spawn one ThrownBomb")
            .1
            .translation
            .y;

        // Stage two real ground enemies at the landing zone (~10 m along +Z) and
        // one far enemy outside the blast radius.
        let landing_a = throw_pos + Vec3::new(-0.6, 0.0, 10.0);
        let landing_b = throw_pos + Vec3::new(0.6, 0.0, 10.0);
        let far_pos = throw_pos + Vec3::new(0.0, 0.0, 24.0);
        let [enemy_a, enemy_b, far_enemy] =
            stage_blast_targets(&mut app, [landing_a, landing_b, far_pos]);
        app.world_mut().entity_mut(enemy_a).insert(Defense(4));
        app.world_mut()
            .get_mut::<Health>(enemy_b)
            .expect("hp b")
            .set_current(1.0);
        let hp_a_before = app.world().get::<Health>(enemy_a).expect("hp a").current();
        let hp_far_before = app
            .world()
            .get::<Health>(far_enemy)
            .expect("hp far")
            .current();
        let xp_before = app.world().actor_data::<Experience>().0;

        // Track peak height during flight to verify it genuinely arcs upward before falling.
        // Keep the staged targets at the landing zone while the bomb is still airborne
        // so returning-to-home AI cannot sprint them out of the blast radius mid-flight.
        let mut peak_y = initial_y;
        step_until(&mut app, 120, |world| {
            for (entity, pos) in [(enemy_a, landing_a), (enemy_b, landing_b)] {
                if let Some(mut transform) = world.get_mut::<Transform>(entity) {
                    transform.translation = pos;
                }
                if let Some(mut position) = world.get_mut::<Position>(entity) {
                    position.0 = pos;
                }
            }
            if let Ok((_, pose)) = world.query::<(&ThrownBomb, &Transform)>().single(world) {
                peak_y = peak_y.max(pose.translation.y);
                if let Some(mut hp) = world.get_mut::<Health>(enemy_b) {
                    hp.set_current(1.0);
                }
                false
            } else {
                true
            }
        });
        assert!(
            peak_y > initial_y + 0.1,
            "bomb projectile must arc upward before descending ({initial_y} -> {peak_y})"
        );
        // Step one more frame so combat resolution and status routing settle.
        app.update();

        let detonations = &app.world().resource::<RecordedDetonations>().0;
        assert_eq!(
            detonations.len(),
            1,
            "{bomb} impact must emit one BombDetonated event"
        );
        assert_eq!(detonations[0].item, bomb);

        // Surviving enemy takes defense-mitigated AoE damage and reacts;
        // low-HP enemy is defeated and awards player XP; far enemy stays untouched.
        let hp_a_after = app.world().get::<Health>(enemy_a).expect("hp a").current();
        let hp_far_after = app
            .world()
            .get::<Health>(far_enemy)
            .expect("hp far")
            .current();
        assert_eq!(
            hp_a_after,
            hp_a_before - f64::from(mitigated_damage(damage, 4)),
            "enemy_a at {:?} vs detonation at {:?}",
            app.world().get::<Transform>(enemy_a).map(|t| t.translation),
            detonations[0].position,
        );
        assert!(
            app.world().get::<Dead>(enemy_b).is_some(),
            "low-HP grouped enemy must be defeated by the blast"
        );
        assert!(
            app.world().actor_data::<Experience>().0 > xp_before,
            "defeating an enemy with {bomb} must credit player XP"
        );
        assert_eq!(hp_far_after, hp_far_before, "far enemy stays untouched");
        assert!(
            app.world()
                .get::<HitReaction>(enemy_a)
                .expect("hit reaction")
                .remaining
                > 0.0
        );

        // Frost Bomb applies its movement-slow status; Methane Bomb does not.
        let statuses_a = app
            .world()
            .get::<ActorStatuses>(enemy_a)
            .expect("enemy statuses");
        match expected_status {
            Some(status_id) => assert!(
                statuses_a
                    .instances()
                    .iter()
                    .any(|instance| instance.key.effect_id == status_id),
                "{bomb} must apply {status_id} to struck enemies"
            ),
            None => assert!(
                statuses_a.instances().is_empty(),
                "{bomb} must not apply a status effect"
            ),
        }

        // 4. Point-blank detonation applies modest self-damage to the player.
        assert_point_blank_self_damage(&mut app, bomb, self_damage);
    }
}

#[test]
fn in_flight_bombs_clear_on_area_transfer_death_and_sleep() {
    let launch_in_flight = |app: &mut App| {
        equip_bombs(app, ItemKind::MethaneBomb, 1);
        start_throw(app, "in_flight");
        finish_throw(app);
        assert_eq!(
            app.world_mut()
                .query::<&ThrownBomb>()
                .iter(app.world())
                .count(),
            1
        );
    };

    // 1. Death clears both in-flight bombs and active detonation bursts.
    {
        let mut app = playing_game();
        launch_in_flight(&mut app);
        let player = app.world().player_entity();
        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&ThrownBomb>()
                .iter(app.world())
                .count(),
            0,
            "player death must clear in-flight bombs"
        );
    }
    {
        let mut app = playing_game();
        place_player_on_flats(&mut app);
        app.world_mut().resource_mut::<Orbit>().pitch = 1.45;
        app.update();
        launch_in_flight(&mut app);
        step_until(&mut app, 100, |world| {
            world.query::<&BombBurst>().iter(world).next().is_some()
        });
        let player = app.world().player_entity();
        app.world_mut().entity_mut(player).insert(Dead);
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&BombBurst>()
                .iter(app.world())
                .count(),
            0,
            "player death must clear active detonation bursts"
        );
    }

    // 2. Refused sleep (in combat) keeps in-flight bombs; committed sleep clears them.
    {
        let mut app = playing_game();
        let bed = tent_bed(app.world_mut());
        launch_in_flight(&mut app);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Sleeping);
        app.update();
        *app.world_mut().resource_mut::<CombatState>() = CombatState::Engaged;
        app.world_mut().write_message(SleepWithoutSaving::new(bed));
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&ThrownBomb>()
                .iter(app.world())
                .count(),
            1,
            "refused sleep must not clear in-flight bombs"
        );
        *app.world_mut().resource_mut::<CombatState>() = CombatState::default();
        app.world_mut().write_message(SleepWithoutSaving::new(bed));
        app.update();
        app.update();
        assert_eq!(
            app.world_mut()
                .query::<&ThrownBomb>()
                .iter(app.world())
                .count(),
            0,
            "committed sleep must clear in-flight bombs"
        );
    }

    // 3. Area transfer clears in-flight bombs.
    {
        let mut app = playing_game();
        launch_in_flight(&mut app);
        use_portal(&mut app, ShippedMouth::TRAPPER_PASS_ENTRANCE);
        wait_for_transfer(&mut app, AreaId::TrapperRidge);
        assert_eq!(
            app.world_mut()
                .query::<&ThrownBomb>()
                .iter(app.world())
                .count(),
            0,
            "Area transfer must clear in-flight bombs"
        );
    }
}

#[test]
fn crafting_thrown_bombs_requires_learned_recipe_and_ingredients() {
    let cases = [
        (
            ContentId::new("methane_bomb"),
            ItemKind::MethaneBomb,
            [ItemKind::Scrap, ItemKind::MethaneIce, ItemKind::TholinResin],
        ),
        (
            ContentId::new("frost_bomb"),
            ItemKind::FrostBomb,
            [
                ItemKind::FrostCrystal,
                ItemKind::GulletMembrane,
                ItemKind::MethaneIce,
            ],
        ),
    ];

    for (recipe_id, output_item, ingredients) in cases {
        let mut app = playing_game();
        let items = app.world().resource::<Items>().clone();
        let recipe = app
            .world()
            .resource::<Recipes>()
            .get(recipe_id)
            .expect("bomb recipe must exist in the shipped catalog")
            .clone();

        let player_position = app.world().actor_data::<Transform>().translation;
        let area = app.world().actor_data::<Player>().area;
        let station = spawn_crafting_station(
            app.world_mut(),
            recipe.station,
            area,
            player_position + Vec3::new(0.0, crate::interaction::INTERACT_HEIGHT, -1.5),
        );
        app.world_mut().resource_mut::<ActiveCraftingStation>().0 = Some(station);
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Crafting);
        app.update();

        // Add all ingredients, but do NOT learn the recipe yet -> crafting is refused.
        for ingredient in ingredients {
            assert!(
                app.world_mut()
                    .actor_data_mut::<Inventory>()
                    .add(ingredient, 1, &items)
            );
        }
        app.world_mut().trigger(CraftRequest {
            recipe: recipe_id,
            amount: CraftAmount::One,
        });
        app.world_mut().flush();
        assert_eq!(
            app.world().actor_data::<Inventory>().count(output_item),
            0,
            "unlearned recipe {recipe_id} must not craft"
        );

        // Learn recipe, remove one required ingredient -> still refused.
        app.world_mut()
            .actor_data_mut::<KnownRecipes>()
            .learn(recipe_id);
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .remove(ingredients[0], 1)
        );
        app.world_mut().trigger(CraftRequest {
            recipe: recipe_id,
            amount: CraftAmount::One,
        });
        app.world_mut().flush();
        assert_eq!(
            app.world().actor_data::<Inventory>().count(output_item),
            0,
            "missing ingredient must refuse {recipe_id}"
        );

        // Restore the missing ingredient -> crafting succeeds and spends all ingredients.
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .add(ingredients[0], 1, &items)
        );
        app.world_mut().trigger(CraftRequest {
            recipe: recipe_id,
            amount: CraftAmount::One,
        });
        app.world_mut().flush();
        assert_eq!(
            app.world().actor_data::<Inventory>().count(output_item),
            1,
            "learned recipe {recipe_id} with all ingredients must craft one {output_item}"
        );
        for ingredient in ingredients {
            assert_eq!(
                app.world().actor_data::<Inventory>().count(ingredient),
                0,
                "crafting {recipe_id} must consume {ingredient}"
            );
        }
    }
}
