//! Using the equipped consumable: one drink cycle on the player,
//! mirroring the casting cycle in [`crate::powers`].
//!
//! A drink is parameterized by the equipped item's catalog definition,
//! the bag stack and the heal land only on completion through an
//! observer, and dodging cancels the drink freely.
//! Throwing a bomb and arming a trap run the same cycle.

use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;

use crate::{
    GameState,
    attributes::{AttributeRanks, MovementCosts},
    camera::FollowCamera,
    combat::{CombatSystems, Dead, Health},
    content::{ConsumableEffect, Items},
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    enemy::no_dialogue,
    inventory::{EquippedConsumable, Inventory, ItemKind},
    player::{Dodge, MovementInput, Player, Stamina},
    player_menu::PlayerMenu,
    powers::CastCycle,
    ranged::{Aiming, RangedCycle, crosshair_release},
    weapon::WeaponAttack,
};

use super::{
    bombs::{BOMB_AIM_PROBE_M, BombVisuals, spawn_thrown_bomb},
    traps::{ArmedTrap, TrapFooting, TrapVisuals, arm_trap},
};

/// A bomb, trap, or effect cue a consumable left in the world.
///
/// It never outlives the visit that made it:
/// Area transfer, player death, a committed night, and loading all remove it,
/// and no checkpoint or Area record captures it.
#[derive(Component, Default)]
pub struct TransientConsumable;

/// Removes every [`TransientConsumable`].
///
/// Triggered by a committed rest (`apply_sleep_effects`), never by a refused or failed one.
#[derive(Event, Clone, Copy, Debug)]
pub(crate) struct ClearTransientConsumables;

/// The in-progress use of the equipped consumable on the player.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub enum DrinkCycle {
    #[default]
    Idle,
    Drinking {
        item: ItemKind,
        elapsed: f32,
        duration: f32,
    },
}

impl DrinkCycle {
    pub fn is_drinking(&self) -> bool {
        matches!(self, Self::Drinking { .. })
    }

    pub(crate) fn cancel(&mut self) {
        *self = Self::Idle;
    }
}

pub struct ConsumablesPlugin;

impl Plugin for ConsumablesPlugin {
    fn build(&self, app: &mut App) {
        super::bombs::register(app);
        super::traps::register(app);
        app.add_systems(
            PreUpdate,
            drink
                .after(crate::pause::PauseInputSystems)
                .run_if(crate::world::transfer::input_unlocked)
                .run_if(in_state(GameState::Playing))
                .run_if(no_dialogue),
        )
        .add_systems(Last, maintain.run_if(in_state(GameState::Playing)))
        .add_systems(
            Update,
            end_use_on_death
                .after(CombatSystems::Resolve)
                .run_if(in_state(GameState::Playing)),
        )
        .add_observer(finish_drink)
        .add_observer(clear_transient_consumables);
    }
}

fn end_use_on_death(
    mut defeated: Query<&mut DrinkCycle, (With<Player>, Added<Dead>)>,
    mut commands: Commands,
) {
    for mut cycle in &mut defeated {
        cycle.cancel();
        commands.trigger(ClearTransientConsumables);
    }
}

fn clear_transient_consumables(
    _: On<ClearTransientConsumables>,
    transients: Query<Entity, With<TransientConsumable>>,
    mut commands: Commands,
) {
    for entity in &transients {
        commands.entity(entity).despawn();
    }
}

/// Spends one item from the bag stack and applies its effect when a use cycle finishes.
#[derive(Event)]
struct FinishDrink {
    drinker: Entity,
    item: ItemKind,
}

fn finish_drink(
    trigger: On<FinishDrink>,
    items: Res<Items>,
    spatial: SpatialQuery,
    cameras: Query<&Transform, With<FollowCamera>>,
    visuals: Option<Res<BombVisuals>>,
    trap_visuals: Option<Res<TrapVisuals>>,
    footing: TrapFooting,
    armed: Query<(Entity, &ArmedTrap)>,
    mut actors: Query<
        (&Player, &Transform, &mut Inventory, &mut Health),
        (With<Player>, Without<Dead>),
    >,
    mut commands: Commands,
) {
    if items.require(trigger.item).is_err() {
        return;
    }
    let Some(effect) = items[trigger.item].consumable_effect() else {
        return;
    };
    let Ok((player, transform, mut bag, mut health)) = actors.get_mut(trigger.drinker) else {
        return;
    };
    // The ground ahead may have changed since the cycle began,
    // so a trap settles its footing before anything is spent.
    let footing = match effect {
        ConsumableEffect::PlacedTrap { .. } => {
            let Some(found) = footing.ahead_of(trigger.drinker, transform) else {
                return;
            };
            Some(found)
        }
        ConsumableEffect::Heal { .. } | ConsumableEffect::ThrownBomb { .. } => None,
    };
    if !bag.remove(trigger.item, 1) {
        return;
    }
    match effect {
        ConsumableEffect::Heal { strength } => {
            health.recover(f64::from(strength));
        }
        ConsumableEffect::ThrownBomb {
            damage,
            blast_radius_m,
            self_damage,
            on_hit_status,
        } => {
            let (origin, aim) = crosshair_release(
                &spatial,
                &cameras,
                trigger.drinker,
                transform,
                BOMB_AIM_PROBE_M,
            );
            spawn_thrown_bomb(
                &mut commands,
                visuals.as_deref(),
                trigger.drinker,
                trigger.item,
                player.area,
                origin,
                aim,
                damage,
                blast_radius_m,
                self_damage,
                on_hit_status,
            );
        }
        ConsumableEffect::PlacedTrap {
            damage,
            trigger_radius_m,
            blast_radius_m,
            ..
        } => {
            arm_trap(
                &mut commands,
                trap_visuals.as_deref(),
                &armed,
                footing.expect("a placed trap resolved its footing before it was spent"),
                trigger.drinker,
                trigger.item,
                player.area,
                damage,
                trigger_radius_m,
                blast_radius_m,
            );
        }
    }
}

fn maintain(dialogue: Res<Dialogue>, mut players: Query<&mut DrinkCycle, With<Player>>) {
    if !dialogue.is_open() {
        return;
    }
    for mut cycle in &mut players {
        cycle.cancel();
    }
}

fn drink(
    time: Res<Time>,
    items: Res<Items>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    movement: Res<MovementInput>,
    menu: Option<Res<PlayerMenu>>,
    footing: TrapFooting,
    mut players: Query<
        (
            (Entity, &Transform),
            &Player,
            &Dodge,
            &Stamina,
            &MovementCosts,
            &AttributeRanks,
            &Inventory,
            &EquippedConsumable,
            &mut DrinkCycle,
            Has<Aiming>,
            Option<&RangedCycle>,
            Option<&WeaponAttack>,
            Option<&crate::blocking::BlockStance>,
            Option<&CastCycle>,
            Option<&crate::player::Petting>,
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    let Ok((
        (entity, transform),
        player,
        dodge,
        stamina,
        costs,
        ranks,
        bag,
        equipped,
        mut cycle,
        aiming,
        ranged_cycle,
        weapon_attack,
        block,
        cast_cycle,
        petting,
    )) = players.single_mut()
    else {
        return;
    };
    let blocking = block.is_some_and(|b| b.prevents_action());
    match *cycle {
        DrinkCycle::Drinking {
            item,
            elapsed,
            duration,
        } => {
            advance_drink(
                &items,
                &mut cycle,
                &mut commands,
                entity,
                item,
                elapsed,
                duration,
                dodge.active() || blocking || (!player.grounded && is_trap(&items, item)),
                time.delta_secs(),
            );
        }
        DrinkCycle::Idle => {
            let casting = cast_cycle.is_some_and(CastCycle::is_casting);
            let busy = aiming
                || blocking
                || casting
                || petting.is_some_and(crate::player::Petting::is_active)
                || dodge.active()
                || movement.dodge_pending(player.grounded, dodge, stamina, costs.dodge)
                || ranged_cycle.is_some_and(|ranged| ranged.active())
                || weapon_attack.is_some_and(WeaponAttack::active);
            if menu.is_some_and(|menu| menu.is_open())
                || !player.grounded
                || busy
                || !bindings.just_pressed_any(Control::UseConsumable, &keys, &buttons)
            {
                return;
            }
            if equipped.kind().is_some_and(|item| is_trap(&items, item))
                && footing.ahead_of(entity, transform).is_none()
            {
                return;
            }
            try_start_drink(&items, ranks, bag, equipped, &mut cycle);
        }
    }
}

fn advance_drink(
    items: &Items,
    cycle: &mut DrinkCycle,
    commands: &mut Commands,
    entity: Entity,
    item: ItemKind,
    elapsed: f32,
    duration: f32,
    cancelled: bool,
    delta: f32,
) {
    if cancelled || drink_duration(items, item).is_none() {
        cycle.cancel();
        return;
    }
    let next = elapsed + delta;
    if next < duration {
        *cycle = DrinkCycle::Drinking {
            item,
            elapsed: next,
            duration,
        };
        return;
    }
    commands.trigger(FinishDrink {
        drinker: entity,
        item,
    });
    cycle.cancel();
}

fn is_trap(items: &Items, item: ItemKind) -> bool {
    items.require(item).is_ok()
        && matches!(
            items[item].consumable_effect(),
            Some(ConsumableEffect::PlacedTrap { .. })
        )
}

fn drink_duration(items: &Items, item: ItemKind) -> Option<f32> {
    items.require(item).ok()?;
    items[item].use_duration_s()
}

fn try_start_drink(
    items: &Items,
    ranks: &AttributeRanks,
    bag: &Inventory,
    equipped: &EquippedConsumable,
    cycle: &mut DrinkCycle,
) {
    let Some(item) = equipped.kind() else {
        return;
    };
    let Some(duration_s) = drink_duration(items, item) else {
        return;
    };
    if bag.count(item) == 0 {
        return;
    }
    *cycle = DrinkCycle::Drinking {
        item,
        elapsed: 0.0,
        duration: duration_s / ranks.weapon_speed(),
    };
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use super::*;
    use crate::{
        attributes::AttributesPlugin,
        blocking::BlockingPlugin,
        combat::CombatPlugin,
        content::test_items,
        inventory::SelectConsumable,
        player::{PlayerWorldExt as _, input, movement, sync_defense},
        powers::PowersPlugin,
        ranged::RangedPlugin,
        test_app::{
            base_app, finish_app, spawn_player, spawn_primary_window, spawn_static_floor,
            step_until,
        },
        weapon::WeaponPlugin,
    };
    use std::time::Duration;

    const STEP: Duration = Duration::from_millis(50);

    pub fn consumables_test_app_with(configure: impl FnOnce(&mut App)) -> (App, Entity) {
        let mut app = base_app(STEP);
        app.insert_resource(crate::world::WorldLayout::SmokeArena)
            .init_resource::<Dialogue>()
            .init_resource::<PlayerMenu>()
            .init_resource::<crate::camera::Orbit>()
            .init_resource::<MovementInput>()
            .init_resource::<Keybinds>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins((
                AttributesPlugin,
                CombatPlugin,
                WeaponPlugin,
                BlockingPlugin,
                RangedPlugin,
                PowersPlugin,
                ConsumablesPlugin,
            ))
            .add_observer(crate::inventory::select_consumable)
            .add_systems(PreUpdate, input.run_if(in_state(GameState::Playing)))
            .add_systems(FixedUpdate, movement.run_if(in_state(GameState::Playing)))
            .add_systems(
                Update,
                sync_defense
                    .after(crate::combat::CombatSystems::Detect)
                    .before(crate::combat::CombatSystems::Resolve)
                    .run_if(resource_exists::<Items>),
            );
        configure(&mut app);
        spawn_primary_window(&mut app);
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app);
        finish_app(&mut app, 3);
        (app, player)
    }

    pub fn equip_potion(app: &mut App, count: u32) {
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::HealingPotion,
            count,
            test_items()
        ));
        app.world_mut()
            .trigger(SelectConsumable(Some(ItemKind::HealingPotion)));
        assert_eq!(
            app.world().actor_data::<EquippedConsumable>().kind(),
            Some(ItemKind::HealingPotion)
        );
    }

    pub fn potion_count(app: &App) -> u32 {
        app.world()
            .actor_data::<Inventory>()
            .count(ItemKind::HealingPotion)
    }

    pub(crate) fn press_key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear_just_pressed(key);
    }

    pub fn start_drink(app: &mut App) {
        press_key(app, KeyCode::KeyF);
        assert!(app.world().actor_data::<DrinkCycle>().is_drinking());
    }

    pub fn finish_drink(app: &mut App) {
        step_until(app, 60, |world| {
            !world.actor_data::<DrinkCycle>().is_drinking()
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::test_support::{
        consumables_test_app_with, equip_potion, finish_drink, potion_count, press_key, start_drink,
    };
    use super::*;
    use crate::{
        attributes::AttributeId,
        blocking::BlockStance,
        combat::{HealthRecovery, Hit},
        content::{ContentId, test_items},
        equipment::{Equipment, EquipmentSlot},
        inventory::{InventoryNotice, SelectConsumable},
        player::{DODGE_KEY, Dodge, Pace, PlayerWorldExt as _},
        player_menu::MenuTab,
        powers::{CastCycle, KnownPowers},
        ranged::RangedPhase,
        test_app::step_until,
        weapon::{Hand, WeaponStance},
    };
    use std::time::Duration;

    const HEAL: ContentId = ContentId::new("heal");

    fn consumables_test_app() -> (App, Entity) {
        consumables_test_app_with(|_| {})
    }

    fn potion_heal(app: &App) -> f64 {
        match app.world().resource::<Items>()[ItemKind::HealingPotion].consumable_effect() {
            Some(ConsumableEffect::Heal { strength }) => f64::from(strength),
            _ => panic!("the healing potion must carry a heal effect"),
        }
    }

    fn potion_duration(app: &App) -> f32 {
        app.world().resource::<Items>()[ItemKind::HealingPotion]
            .use_duration_s()
            .expect("the healing potion must carry a use duration")
    }

    fn set_active_heal(app: &mut App) {
        let mut known = app.world_mut().actor_data_mut::<KnownPowers>();
        known.learn(HEAL);
        known.set_active(Some(HEAL)).expect("power is learned");
    }

    fn health(app: &App) -> f64 {
        app.world().actor_data::<Health>().current()
    }

    fn set_health(app: &mut App, value: f64) {
        app.world_mut()
            .actor_data_mut::<Health>()
            .set_current(value);
    }

    /// Hold health still so a drink's heal reads exactly, with no
    /// passive recovery mixed into the balance.
    fn stop_health_recovery(app: &mut App) {
        app.world_mut()
            .set_player_data(HealthRecovery::character(0.0));
    }

    fn press_mouse(app: &mut App, button: MouseButton) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(button);
        app.update();
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.release(button);
        buttons.clear_just_pressed(button);
    }

    fn drinking_progress(app: &App) -> (f32, f32) {
        match *app.world().actor_data::<DrinkCycle>() {
            DrinkCycle::Drinking {
                elapsed, duration, ..
            } => (elapsed, duration),
            DrinkCycle::Idle => panic!("expected the player to be drinking"),
        }
    }

    #[test]
    fn drink_consumes_one_potion_and_heals_only_on_completion() {
        let (mut app, _) = consumables_test_app();
        equip_potion(&mut app, 3);
        stop_health_recovery(&mut app);
        let strength = potion_heal(&app);
        let maximum = app.world().actor_data::<Health>().maximum();
        set_health(&mut app, maximum - strength - 10.0);
        let wounded = health(&app);

        start_drink(&mut app);
        assert_eq!(potion_count(&app), 3, "starting a drink spends nothing");
        assert_eq!(health(&app), wounded, "starting a drink heals nothing");

        // A second press while drinking neither restarts nor stacks the drink.
        let (elapsed, _) = drinking_progress(&app);
        press_key(&mut app, KeyCode::KeyF);
        let (later, _) = drinking_progress(&app);
        assert!(later > elapsed, "the drink advances past a re-press");

        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().actor_data::<DrinkCycle>().is_drinking());
        assert_eq!(potion_count(&app), 3, "mid-drink spends nothing");
        assert_eq!(health(&app), wounded, "mid-drink heals nothing");

        finish_drink(&mut app);
        assert_eq!(potion_count(&app), 2, "exactly one potion is consumed");
        assert_eq!(
            health(&app),
            wounded + strength,
            "health rises by the catalog heal on completion"
        );
    }

    #[test]
    fn drink_at_full_health_still_consumes_the_potion() {
        let (mut app, _) = consumables_test_app();
        equip_potion(&mut app, 2);
        let maximum = app.world().actor_data::<Health>().maximum();
        assert_eq!(health(&app), maximum);

        start_drink(&mut app);
        finish_drink(&mut app);

        assert_eq!(potion_count(&app), 1);
        assert_eq!(health(&app), maximum);
    }

    #[test]
    fn dodging_cancels_drink_without_consuming_or_healing() {
        let (mut app, _) = consumables_test_app();
        equip_potion(&mut app, 2);
        stop_health_recovery(&mut app);
        let strength = potion_heal(&app);
        let maximum = app.world().actor_data::<Health>().maximum();
        set_health(&mut app, maximum - strength - 10.0);
        let wounded = health(&app);

        start_drink(&mut app);
        press_key(&mut app, DODGE_KEY);
        app.update();
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());

        for _ in 0..30 {
            app.update();
        }
        assert_eq!(potion_count(&app), 2, "a cancelled drink spends nothing");
        assert_eq!(health(&app), wounded, "a cancelled drink heals nothing");
    }

    #[test]
    fn taking_damage_does_not_interrupt_drink() {
        let (mut app, player) = consumables_test_app();
        equip_potion(&mut app, 2);
        stop_health_recovery(&mut app);
        let strength = potion_heal(&app);
        let maximum = app.world().actor_data::<Health>().maximum();
        set_health(&mut app, maximum - strength - 10.0);
        let wounded = health(&app);

        start_drink(&mut app);
        app.world_mut().write_message(Hit {
            source: player,
            target: player,
            damage: 5,
            contact: None,
        });
        app.update();
        assert!(
            app.world().actor_data::<DrinkCycle>().is_drinking(),
            "a hit must not cancel the drink"
        );
        assert_eq!(health(&app), wounded - 5.0);

        finish_drink(&mut app);
        assert_eq!(potion_count(&app), 1);
        assert_eq!(health(&app), wounded - 5.0 + strength);
    }

    #[test]
    fn dialogue_opening_cancels_drink_without_consuming() {
        let (mut app, _) = consumables_test_app();
        equip_potion(&mut app, 2);
        stop_health_recovery(&mut app);
        let strength = potion_heal(&app);
        let maximum = app.world().actor_data::<Health>().maximum();
        set_health(&mut app, maximum - strength - 10.0);
        let wounded = health(&app);

        start_drink(&mut app);
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Talking");
        app.update();
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        assert_eq!(potion_count(&app), 2);
        assert_eq!(health(&app), wounded);
    }

    #[test]
    fn use_without_an_equipped_potion_or_with_an_empty_stack_starts_no_drink() {
        let (mut app, _) = consumables_test_app();
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::HealingPotion,
            2,
            test_items()
        ));

        press_key(&mut app, KeyCode::KeyF);
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        assert!(app.world().resource::<InventoryNotice>().0.is_empty());
        assert_eq!(potion_count(&app), 2);

        app.world_mut()
            .trigger(SelectConsumable(Some(ItemKind::HealingPotion)));
        assert!(
            app.world_mut()
                .actor_data_mut::<Inventory>()
                .remove(ItemKind::HealingPotion, 2)
        );
        press_key(&mut app, KeyCode::KeyF);
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        assert!(app.world().resource::<InventoryNotice>().0.is_empty());
        assert_eq!(potion_count(&app), 0);
    }

    #[test]
    fn drink_start_is_refused_with_menu_open_or_airborne() {
        let (mut app, _) = consumables_test_app();
        equip_potion(&mut app, 2);

        app.world_mut().actor_data_mut::<Player>().grounded = false;
        press_key(&mut app, KeyCode::KeyF);
        assert!(
            !app.world().actor_data::<DrinkCycle>().is_drinking(),
            "an airborne player cannot start a drink"
        );

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Inventory);
        press_key(&mut app, KeyCode::KeyF);
        assert!(
            !app.world().actor_data::<DrinkCycle>().is_drinking(),
            "an open menu cannot start a drink"
        );
        assert_eq!(potion_count(&app), 2);
    }

    #[test]
    fn walking_is_allowed_while_drinking_but_sprinting_is_not() {
        let (mut app, _) = consumables_test_app();
        equip_potion(&mut app, 1);

        start_drink(&mut app);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        app.update();

        assert_eq!(app.world().actor_data::<Player>().pace, Pace::Walk);
    }

    #[test]
    fn drink_duration_scales_with_agility_weapon_speed() {
        let (mut app, _) = consumables_test_app();
        equip_potion(&mut app, 1);
        *app.world_mut().actor_data_mut::<AttributeRanks>() =
            AttributeRanks::default().with_rank(AttributeId::Agility, 100);
        let expected_duration = potion_duration(&app)
            / AttributeRanks::default()
                .with_rank(AttributeId::Agility, 100)
                .weapon_speed();

        start_drink(&mut app);
        let (_, duration) = drinking_progress(&app);
        assert!((duration - expected_duration).abs() < 1e-5);
    }

    #[test]
    fn drink_start_is_refused_while_other_actions_are_busy() {
        let (mut app, player) = consumables_test_app();
        equip_potion(&mut app, 3);
        set_active_heal(&mut app);

        // Refused while dodging.
        press_key(&mut app, DODGE_KEY);
        press_key(&mut app, KeyCode::KeyF);
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        for _ in 0..10 {
            app.update();
        }

        // Refused while aiming at an empty musket.
        let mut musket = Equipment::default();
        musket
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::MethaneMusket);
        musket.set_loaded(EquipmentSlot::MainHand, false);
        app.world_mut()
            .set_player_data((musket, WeaponStance::Drawn));
        assert!(app.world_mut().actor_data_mut::<Inventory>().add(
            ItemKind::MethanePouch,
            1,
            test_items()
        ));
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        assert!(app.world().get::<Aiming>(player).is_some());
        press_key(&mut app, KeyCode::KeyF);
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .release(MouseButton::Right);
        app.update();

        // Refused while reloading.
        press_mouse(&mut app, MouseButton::Left);
        assert!(matches!(
            app.world().actor_data::<RangedCycle>().phase(Hand::Main),
            RangedPhase::Reloading { .. }
        ));
        press_key(&mut app, KeyCode::KeyF);
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        app.world_mut().actor_data_mut::<RangedCycle>().cancel();

        // Refused while attacking with a sword.
        let mut sword = Equipment::default();
        sword
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::Shortsword);
        app.world_mut().set_player_data(sword);
        press_mouse(&mut app, MouseButton::Left);
        assert!(app.world().actor_data::<WeaponAttack>().active());
        press_key(&mut app, KeyCode::KeyF);
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        for _ in 0..20 {
            app.update();
        }

        // Refused while casting.
        press_key(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        press_key(&mut app, KeyCode::KeyF);
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        press_key(&mut app, DODGE_KEY);
        app.update();
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        step_until(&mut app, 30, |world| !world.actor_data::<Dodge>().active());

        // Refused while blocking.
        let mut guarded = Equipment::default();
        guarded
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::Shortsword);
        guarded
            .slots
            .insert(EquipmentSlot::OffHand, ItemKind::CarapaceShield);
        app.world_mut()
            .set_player_data((guarded, WeaponStance::Drawn));
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        for _ in 0..8 {
            app.update();
        }
        assert!(app.world().actor_data::<BlockStance>().prevents_action());
        press_key(&mut app, KeyCode::KeyF);
        assert!(!app.world().actor_data::<DrinkCycle>().is_drinking());
        assert_eq!(potion_count(&app), 3);
    }

    #[test]
    fn drinking_refuses_casting_attacking_aiming_and_blocking() {
        let (mut app, player) = consumables_test_app();
        equip_potion(&mut app, 2);
        set_active_heal(&mut app);
        let mut sword = Equipment::default();
        sword
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::Shortsword);
        app.world_mut()
            .set_player_data((sword, WeaponStance::Drawn));

        start_drink(&mut app);

        press_key(&mut app, KeyCode::KeyQ);
        assert!(
            !app.world().actor_data::<CastCycle>().is_casting(),
            "casting is refused while drinking"
        );
        press_mouse(&mut app, MouseButton::Left);
        assert!(
            !app.world().actor_data::<WeaponAttack>().active(),
            "attacking is refused while drinking"
        );

        let mut musket = Equipment::default();
        musket
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::MethaneMusket);
        app.world_mut().set_player_data(musket);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        assert!(
            app.world().get::<Aiming>(player).is_none(),
            "aiming is refused while drinking"
        );

        // The still-held right mouse would raise this shield, but blocking
        // is refused while drinking rather than cancelling the drink.
        let mut guarded = Equipment::default();
        guarded
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::Shortsword);
        guarded
            .slots
            .insert(EquipmentSlot::OffHand, ItemKind::CarapaceShield);
        app.world_mut()
            .set_player_data((guarded, WeaponStance::Drawn));
        for _ in 0..8 {
            app.update();
        }
        assert_eq!(
            *app.world().actor_data::<BlockStance>(),
            BlockStance::NotRaised,
            "blocking is refused while drinking"
        );
        assert!(app.world().actor_data::<DrinkCycle>().is_drinking());
    }

    #[test]
    fn drinking_does_not_restart_the_health_recovery_wait() {
        let (mut app, player) = consumables_test_app();
        equip_potion(&mut app, 2);
        // Two seconds of post-hit wait at a fast recovery rate, so the
        // moment recovery resumes is easy to observe.
        app.world_mut()
            .set_player_data(HealthRecovery::new(Duration::from_secs(2), 100.0));
        set_health(&mut app, 10.0);
        app.world_mut().write_message(Hit {
            source: player,
            target: player,
            damage: 5,
            contact: None,
        });
        app.update();
        let wounded = health(&app);
        assert!(wounded < 10.0, "the hit lands before recovery pauses");

        start_drink(&mut app);
        finish_drink(&mut app);
        let healed = health(&app);
        assert_eq!(healed, wounded + potion_heal(&app));

        // Past the hit's two-second wait, but well inside two seconds
        // from the drink's completion: recovery has resumed only if the
        // drink left the hit's wait alone.
        for _ in 0..30 {
            app.update();
        }
        assert!(
            health(&app) > healed,
            "recovery resumes on the hit's wait, not the drink's: {} -> {}",
            healed,
            health(&app)
        );
    }
}
