//! Headless integration tests for thrown-bomb cleanup on Area transfer, death,
//! and sleep, plus crafting station recipe requirements for bombs and traps.

use super::*;
use crate::{
    camera::Orbit,
    combat::CombatState,
    consumables::{BombBurst, DrinkCycle, ThrownBomb},
    content::{ContentId, Items, Recipes},
    crafting::{ActiveCraftingStation, CraftAmount, CraftRequest, KnownRecipes},
    inventory::{EquippedConsumable, SelectConsumable},
    player::{Dodge, PLAYER_GROUND_OFFSET},
    save::SleepWithoutSaving,
    terrain::walkable_height,
    test_app::{spawn_crafting_station, step_until},
};
use bevy::ecs::system::RunSystemOnce;

pub(super) fn finish_use(app: &mut App) {
    step_until(app, 120, |world| {
        !world.actor_data::<DrinkCycle>().is_drinking()
    });
}

pub(super) fn equip_consumable(app: &mut App, item: ItemKind, count: u32) {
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

pub(super) fn start_use(app: &mut App, stage: &str) {
    tap_key(app, KeyCode::KeyF, "f");
    let world = app.world();
    assert!(
        world.actor_data::<DrinkCycle>().is_drinking(),
        "[{stage}] pressing UseConsumable must begin the use cycle (grounded={}, pos={:?}, dialogue_open={}, equipped={:?})",
        world.actor_data::<Player>().grounded,
        world.actor_data::<Transform>().translation,
        world.resource::<crate::dialogue::Dialogue>().is_open(),
        world.actor_data::<EquippedConsumable>().kind(),
    );
}

const THROW_ORIGIN: Vec3 = Vec3::new(-40.0, 4.0, 60.0);

pub(super) fn place_player_on_flats(app: &mut App) {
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

#[test]
fn in_flight_bombs_clear_on_area_transfer_death_and_sleep() {
    let launch_in_flight = |app: &mut App| {
        equip_consumable(app, ItemKind::MethaneBomb, 1);
        start_use(app, "in_flight");
        finish_use(app);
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
        use_portal(&mut app, AreaId::NivalisBasin, "trapper_pass_entrance");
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
fn crafting_bombs_and_traps_requires_learned_recipe_and_ingredients() {
    let cases: [(ContentId, ItemKind, &[ItemKind]); 4] = [
        (
            ContentId::new("methane_bomb"),
            ItemKind::MethaneBomb,
            &[ItemKind::Scrap, ItemKind::MethaneIce, ItemKind::TholinResin],
        ),
        (
            ContentId::new("frost_bomb"),
            ItemKind::FrostBomb,
            &[
                ItemKind::FrostCrystal,
                ItemKind::GulletMembrane,
                ItemKind::MethaneIce,
            ],
        ),
        (
            ContentId::new("jaw_trap"),
            ItemKind::JawTrap,
            &[
                ItemKind::Scrap,
                ItemKind::CentiwormChitin,
                ItemKind::BasaltCord,
            ],
        ),
        (
            ContentId::new("methane_trip_mine"),
            ItemKind::MethaneTripMine,
            &[
                ItemKind::Scrap,
                ItemKind::MethaneIce,
                ItemKind::TholinResin,
                ItemKind::BasaltCord,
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
            .expect("recipe must exist in the shipped catalog")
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
        for &ingredient in ingredients {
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
        for &ingredient in ingredients {
            assert_eq!(
                app.world().actor_data::<Inventory>().count(ingredient),
                0,
                "crafting {recipe_id} must consume {ingredient}"
            );
        }
    }
}
