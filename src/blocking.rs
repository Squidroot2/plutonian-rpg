use crate::{
    GameState,
    attributes::AttributeRanks,
    combat::{CombatSystems, Dead},
    content::Items,
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    equipment::Equipment,
    interaction::InteractionSystems,
    player::{Dodge, Player},
    ui::menu_ui::PlayerMenu,
    weapon::{WeaponAttack, WeaponStance},
};
use bevy::prelude::*;

/// Base duration in seconds to raise a shield from rest to blocking.
pub(crate) const SHIELD_RAISE_SECONDS: f32 = 0.25;
/// Base duration in seconds to lower a shield from blocking back to rest.
pub(crate) const SHIELD_LOWER_SECONDS: f32 = 0.2;
/// Duration in seconds of the stagger forced by a guard break.
pub(crate) const GUARD_BREAK_STAGGER_SECONDS: f32 = 0.8;
/// Maximum horizontal movement speed in meters per second while raising or blocking.
/// Set to 56% of `WALK_SPEED` (2.5 m/s).
pub(crate) const BLOCK_SPEED_MPS: f32 = 1.4;

/// Shared actor blocking stance, independent of player input so enemies can
/// drive the same state machine later.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum BlockStance {
    #[default]
    NotRaised,
    Raising {
        elapsed: f32,
    },
    Blocking,
    Lowering {
        elapsed: f32,
    },
    Staggered {
        remaining: f32,
    },
}

impl BlockStance {
    /// Whether the shield is fully raised and actively contributing defense.
    pub(crate) fn is_blocking(self) -> bool {
        matches!(self, Self::Blocking)
    }

    /// Whether the actor is raising or holding the shield up, which restricts
    /// movement speed and pauses stamina recovery.
    pub(crate) fn is_raising_or_blocking(self) -> bool {
        matches!(self, Self::Raising { .. } | Self::Blocking)
    }

    /// Whether the actor is staggered from a guard break.
    pub(crate) fn is_staggered(self) -> bool {
        matches!(self, Self::Staggered { .. })
    }

    /// Whether the stance currently refuses attacks and dodges.
    pub(crate) fn prevents_action(self) -> bool {
        self.is_raising_or_blocking() || self.is_staggered()
    }

    /// Force the stance down into guard-break stagger.
    pub(crate) fn guard_break(&mut self) {
        *self = Self::Staggered {
            remaining: GUARD_BREAK_STAGGER_SECONDS,
        };
    }

    /// Immediately drop the stance (e.g. when holstering or leaving play).
    pub(crate) fn cancel(&mut self) {
        *self = Self::NotRaised;
    }

    /// Advance the blocking state machine by `scaled_delta` (weapon-speed
    /// scaled for raising/lowering) and `raw_delta` (unscaled for stagger).
    pub(crate) fn step(
        &mut self,
        wants_block: bool,
        can_maintain: bool,
        scaled_delta: f32,
        raw_delta: f32,
    ) {
        if let Self::Staggered { remaining } = *self {
            let next = remaining - raw_delta;
            *self = if next <= 0.0 {
                Self::NotRaised
            } else {
                Self::Staggered { remaining: next }
            };
            return;
        }
        if !can_maintain {
            *self = Self::NotRaised;
            return;
        }
        if wants_block {
            match *self {
                Self::NotRaised | Self::Lowering { .. } => {
                    *self = if scaled_delta >= SHIELD_RAISE_SECONDS {
                        Self::Blocking
                    } else {
                        Self::Raising {
                            elapsed: scaled_delta,
                        }
                    };
                }
                Self::Raising { elapsed } => {
                    let next = elapsed + scaled_delta;
                    *self = if next >= SHIELD_RAISE_SECONDS {
                        Self::Blocking
                    } else {
                        Self::Raising { elapsed: next }
                    };
                }
                Self::Blocking | Self::Staggered { .. } => {}
            }
        } else {
            match *self {
                Self::NotRaised | Self::Staggered { .. } => {}
                Self::Raising { .. } | Self::Blocking => {
                    *self = if scaled_delta >= SHIELD_LOWER_SECONDS {
                        Self::NotRaised
                    } else {
                        Self::Lowering {
                            elapsed: scaled_delta,
                        }
                    };
                }
                Self::Lowering { elapsed } => {
                    let next = elapsed + scaled_delta;
                    *self = if next >= SHIELD_LOWER_SECONDS {
                        Self::NotRaised
                    } else {
                        Self::Lowering { elapsed: next }
                    };
                }
            }
        }
    }
}

pub(crate) struct BlockingPlugin;

impl Plugin for BlockingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnExit(GameState::Playing), cancel_blocking)
            .add_systems(
                Update,
                player_blocking
                    .after(InteractionSystems)
                    .before(CombatSystems::Detect)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn cancel_blocking(mut stances: Query<&mut BlockStance, With<Player>>) {
    for mut stance in &mut stances {
        stance.cancel();
    }
}

#[allow(clippy::too_many_arguments)]
fn player_blocking(
    time: Res<Time>,
    items: Res<Items>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    dialogue: Res<Dialogue>,
    menu: Option<Res<PlayerMenu>>,
    mut players: Query<
        (
            &Equipment,
            &WeaponStance,
            &WeaponAttack,
            &Dodge,
            Option<&AttributeRanks>,
            &mut BlockStance,
        ),
        (With<Player>, Without<Dead>),
    >,
) {
    let menu_open = menu.is_some_and(|menu| menu.is_open());
    let delta = time.delta_secs();
    for (equipment, weapon_stance, attack, dodge, ranks, mut block) in &mut players {
        let can_maintain = !dialogue.is_open()
            && *weapon_stance == WeaponStance::Drawn
            && equipment.has_shield(&items);
        let wants_block = can_maintain
            && !menu_open
            && !dodge.active()
            && !attack.active()
            && bindings.pressed_any(Control::OffHandAttack, &keys, &buttons);
        let speed = ranks.map_or(1.0, AttributeRanks::weapon_speed);
        let mut next = *block;
        next.step(wants_block, can_maintain, delta * speed, delta);
        block.set_if_neq(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::AttributeId,
        combat::{CombatPlugin, Defense},
        content::test_items,
        equipment::EquipmentSlot,
        inventory::{Inventory, ItemKind},
        player::{
            MovementInput, Pace, Player, PlayerWorldExt as _, Stamina, input, movement,
            sync_defense,
        },
        ranged::{Aiming, RangedCycle, RangedPhase, RangedPlugin},
        weapon::{Hand, WeaponPlugin},
    };
    use avian3d::prelude::*;
    use bevy::{
        asset::{AssetApp, AssetPlugin},
        mesh::MeshPlugin,
        state::app::StatesPlugin,
        time::TimeUpdateStrategy,
        transform::TransformPlugin,
        window::PrimaryWindow,
    };
    use std::time::Duration;

    const STEP: Duration = Duration::from_micros(15_625);

    fn blocking_test_app() -> (App, Entity) {
        let mut app = App::new();
        app.insert_resource(test_items().clone());
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            TransformPlugin,
            AssetPlugin::default(),
            MeshPlugin,
            PhysicsPlugins::default(),
        ))
        .init_asset::<AudioSource>()
        .init_resource::<Assets<StandardMaterial>>()
        .insert_state(GameState::Playing)
        .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
        .insert_resource(crate::world::WorldLayout::SmokeArena)
        .init_resource::<Dialogue>()
        .init_resource::<crate::inventory::InventoryNotice>()
        .init_resource::<crate::camera::Orbit>()
        .init_resource::<MovementInput>()
        .init_resource::<Keybinds>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .add_plugins((CombatPlugin, WeaponPlugin, BlockingPlugin, RangedPlugin))
        .add_systems(PreUpdate, input.run_if(in_state(GameState::Playing)))
        .add_systems(FixedUpdate, movement.run_if(in_state(GameState::Playing)))
        .add_systems(
            Update,
            sync_defense
                .after(CombatSystems::Detect)
                .before(CombatSystems::Resolve)
                .run_if(resource_exists::<Items>),
        );
        let world = app.world_mut();
        world.spawn((
            Window {
                focused: true,
                ..default()
            },
            PrimaryWindow,
        ));
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(20.0, 0.2, 20.0),
            Transform::from_xyz(0.0, -0.1, 0.0),
        ));
        let player = world
            .spawn((
                Player::default(),
                RigidBody::Kinematic,
                CustomPositionIntegration,
                Transform::from_xyz(0.0, 0.905, 0.0),
                Collider::capsule(0.32, 1.15),
            ))
            .id();
        app.finish();
        app.cleanup();
        for _ in 0..3 {
            app.update();
        }
        (app, player)
    }

    fn equip_gear(app: &mut App, main: Option<ItemKind>, off: Option<ItemKind>, armor: bool) {
        let items = test_items();
        let mut equipment = Equipment::default();
        let mut bag = Inventory::default();
        if armor {
            assert!(bag.add(ItemKind::FieldArmor, 1));
            assert_eq!(
                equipment.equip(&mut bag, ItemKind::FieldArmor, 10, 10, items),
                Ok(true)
            );
        }
        if let Some(item) = main {
            let loaded = u32::from(items[item].ranged().is_some());
            assert!(bag.deposit(item, 1, loaded));
            assert_eq!(
                equipment.equip_in(&mut bag, EquipmentSlot::MainHand, item, 10, 10, items),
                Ok(true)
            );
        }
        if let Some(item) = off {
            let loaded = u32::from(items[item].ranged().is_some());
            assert!(bag.deposit(item, 1, loaded));
            assert_eq!(
                equipment.equip_in(&mut bag, EquipmentSlot::OffHand, item, 10, 10, items),
                Ok(true)
            );
        }
        app.world_mut()
            .set_player_data((equipment, WeaponStance::Drawn, bag));
    }

    fn hold_off_hand(app: &mut App, held: bool) {
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        if held {
            buttons.press(MouseButton::Right);
        } else {
            buttons.release(MouseButton::Right);
        }
    }

    #[test]
    fn stance_transitions_scale_with_agility_and_holster_cancels() {
        let mut stance = BlockStance::NotRaised;
        stance.step(true, true, 0.10, 0.10);
        assert!(matches!(stance, BlockStance::Raising { .. }));
        assert!(!stance.is_blocking());
        assert!(stance.is_raising_or_blocking());

        stance.step(true, true, 0.16, 0.16);
        assert_eq!(stance, BlockStance::Blocking);
        assert!(stance.is_blocking());

        stance.step(false, true, 0.10, 0.10);
        assert!(matches!(stance, BlockStance::Lowering { .. }));
        assert!(!stance.is_blocking());
        assert!(!stance.is_raising_or_blocking());

        stance.step(false, true, 0.11, 0.11);
        assert_eq!(stance, BlockStance::NotRaised);

        // Holstering or losing the shield cancels immediately.
        stance.step(true, true, SHIELD_RAISE_SECONDS, SHIELD_RAISE_SECONDS);
        assert_eq!(stance, BlockStance::Blocking);
        stance.step(true, false, 0.01, 0.01);
        assert_eq!(stance, BlockStance::NotRaised);
    }

    #[test]
    fn off_hand_input_precedence_and_conditional_defense_sync() {
        let (mut app, player) = blocking_test_app();
        equip_gear(
            &mut app,
            Some(ItemKind::ScatterPistol),
            Some(ItemKind::CarapaceShield),
            true,
        );
        app.update();
        assert_eq!(app.world().actor_data::<Defense>().0, 2);

        // Raising does not grant shield defense yet.
        hold_off_hand(&mut app, true);
        app.update();
        assert!(matches!(
            app.world().actor_data::<BlockStance>(),
            BlockStance::Raising { .. }
        ));
        assert_eq!(app.world().actor_data::<Defense>().0, 2);
        assert!(app.world().get::<Aiming>(player).is_none());

        // Reaching full block adds the shield's 8 defense on top of Field armor's 2.
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(
            *app.world().actor_data::<BlockStance>(),
            BlockStance::Blocking
        );
        assert_eq!(app.world().actor_data::<Defense>().0, 10);
        assert!(app.world().get::<Aiming>(player).is_none());

        // Releasing lowers the shield and removes its defense immediately.
        hold_off_hand(&mut app, false);
        app.update();
        assert!(matches!(
            app.world().actor_data::<BlockStance>(),
            BlockStance::Lowering { .. }
        ));
        assert_eq!(app.world().actor_data::<Defense>().0, 2);

        // With an off-hand weapon instead of a shield, off-hand input attacks, not blocks.
        equip_gear(
            &mut app,
            Some(ItemKind::Shortsword),
            Some(ItemKind::Shortsword),
            false,
        );
        app.update();
        hold_off_hand(&mut app, true);
        app.update();
        assert_eq!(
            *app.world().actor_data::<BlockStance>(),
            BlockStance::NotRaised
        );
        assert!(app.world().actor_data::<WeaponAttack>().active());
        assert!(app.world().get::<Aiming>(player).is_none());
    }

    #[test]
    fn agility_accelerates_shield_raise_and_lower() {
        let (mut app, _) = blocking_test_app();
        equip_gear(&mut app, None, Some(ItemKind::CarapaceShield), false);
        let ranks = AttributeRanks::default().with_rank(AttributeId::Agility, 100);
        let speed = ranks.weapon_speed();
        assert!(speed > 1.2);
        app.world_mut().set_player_data(ranks);
        app.update();

        hold_off_hand(&mut app, true);
        let mut steps = 0_u32;
        while *app.world().actor_data::<BlockStance>() != BlockStance::Blocking {
            app.update();
            steps += 1;
            assert!(steps < 30, "shield raise must complete");
        }
        let expected_steps = (SHIELD_RAISE_SECONDS / (STEP.as_secs_f32() * speed)).ceil();
        assert!(f64::from(steps) <= f64::from(expected_steps) + 1.0);
    }

    #[test]
    fn blocking_refuses_dodge_jump_attack_sprint_and_caps_speed() {
        let (mut app, player) = blocking_test_app();
        equip_gear(
            &mut app,
            Some(ItemKind::Shortsword),
            Some(ItemKind::CarapaceShield),
            false,
        );
        app.update();

        // Enter blocking stance.
        hold_off_hand(&mut app, true);
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(
            *app.world().actor_data::<BlockStance>(),
            BlockStance::Blocking
        );

        // Press forward, sprint, dodge, jump, and main-hand attack while blocking.
        let stamina_before = app.world().actor_data::<Stamina>().current();
        let start = app
            .world()
            .get::<Transform>(player)
            .expect("player transform")
            .translation;
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
            keys.press(KeyCode::Space);
            keys.press(KeyCode::ControlLeft);
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);

        for _ in 0..4 {
            app.update();
        }

        let controller = app.world().actor_data::<Player>();
        assert_eq!(controller.pace, Pace::Walk);
        assert!(controller.grounded);
        assert!(!app.world().actor_data::<Dodge>().active());
        assert!(!app.world().actor_data::<WeaponAttack>().active());
        assert_eq!(
            app.world().actor_data::<RangedCycle>().phase(Hand::Main),
            RangedPhase::Idle
        );
        assert_eq!(
            app.world().actor_data::<Stamina>().current(),
            stamina_before
        );

        let end = app
            .world()
            .get::<Transform>(player)
            .expect("player transform")
            .translation;
        let moved = (end - start).xz().length();
        let expected = BLOCK_SPEED_MPS * STEP.as_secs_f32() * 4.0;
        assert!(
            (moved - expected).abs() < 0.02,
            "expected ~{expected} m at blocking speed, got {moved} m"
        );
    }

    fn raise_shield(app: &mut App) {
        hold_off_hand(app, true);
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(
            *app.world().actor_data::<BlockStance>(),
            BlockStance::Blocking
        );
    }

    fn spawn_attacker(app: &mut App, position: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                Transform::from_translation(position),
                crate::combat::Health::new(50.0),
            ))
            .id()
    }

    #[test]
    fn block_cost_math_and_strength_endpoints() {
        use crate::attributes::BlockCostMultiplier;

        let base = BlockCostMultiplier::for_rank(5);
        assert!((base.cost(24) - 12.0).abs() < 1e-9);

        let maxed = BlockCostMultiplier::for_rank(100);
        let expected_maxed = 24.0 * 0.5 * (100.0 / 195.0);
        assert!((maxed.cost(24) - expected_maxed).abs() < 1e-9);

        // Armor + shield defense (10 total) reduces HP damage to 14, but stamina
        // cost is still measured on the incoming 24 damage before defense (12.0).
        let (mut app, player) = blocking_test_app();
        equip_gear(&mut app, None, Some(ItemKind::CarapaceShield), true);
        app.update();
        raise_shield(&mut app);

        let attacker = spawn_attacker(&mut app, Vec3::new(0.0, 0.905, 2.0));
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .rotation = Quat::IDENTITY;
        let hp_before = app.world().actor_data::<crate::combat::Health>().current();
        let stam_before = app.world().actor_data::<Stamina>().current();

        app.world_mut().write_message(crate::combat::Hit {
            source: attacker,
            target: player,
            damage: 24,
            contact: None,
        });
        app.update();

        let hp_after = app.world().actor_data::<crate::combat::Health>().current();
        let stam_after = app.world().actor_data::<Stamina>().current();
        assert!((hp_before - hp_after - 14.0).abs() < 1e-6);
        assert!((stam_before - stam_after - 12.0).abs() < 1e-6);
    }

    #[test]
    fn frontal_arc_blocks_front_hits_and_ignores_rear_hits() {
        let (mut app, player) = blocking_test_app();
        equip_gear(&mut app, None, Some(ItemKind::CarapaceShield), true);
        app.update();
        raise_shield(&mut app);

        let rear_attacker = spawn_attacker(&mut app, Vec3::new(0.0, 0.905, -2.0));
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .rotation = Quat::IDENTITY;

        // Rear hit: unblocked defense (2), no stamina spent.
        let hp_before = app.world().actor_data::<crate::combat::Health>().current();
        let stam_before = app.world().actor_data::<Stamina>().current();
        app.world_mut().write_message(crate::combat::Hit {
            source: rear_attacker,
            target: player,
            damage: 24,
            contact: None,
        });
        app.update();
        assert!(
            (hp_before - app.world().actor_data::<crate::combat::Health>().current() - 22.0).abs()
                < 1e-6
        );
        assert!((app.world().actor_data::<Stamina>().current() - stam_before).abs() < 1e-6);

        // Clear hit protection and strike from front: shield defense (10), 12 stamina spent.
        let (mut app, player) = blocking_test_app();
        equip_gear(&mut app, None, Some(ItemKind::CarapaceShield), true);
        app.update();
        raise_shield(&mut app);
        let front_attacker = spawn_attacker(&mut app, Vec3::new(0.0, 0.905, 2.0));
        let _ = front_attacker;
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .rotation = Quat::IDENTITY;
        let hp_before = app.world().actor_data::<crate::combat::Health>().current();
        let stam_before = app.world().actor_data::<Stamina>().current();
        app.world_mut().write_message(crate::combat::Hit {
            source: front_attacker,
            target: player,
            damage: 24,
            contact: None,
        });
        app.update();
        assert!(
            (hp_before - app.world().actor_data::<crate::combat::Health>().current() - 14.0).abs()
                < 1e-6
        );
        assert!((stam_before - app.world().actor_data::<Stamina>().current() - 12.0).abs() < 1e-6);
    }

    #[test]
    fn projectile_hit_from_front_is_blocked_like_melee() {
        let (mut app, player) = blocking_test_app();
        equip_gear(&mut app, None, Some(ItemKind::CarapaceShield), true);
        app.update();
        raise_shield(&mut app);

        let spitter = spawn_attacker(&mut app, Vec3::new(0.0, 0.905, 6.0));
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .rotation = Quat::IDENTITY;

        let hp_before = app.world().actor_data::<crate::combat::Health>().current();
        let stam_before = app.world().actor_data::<Stamina>().current();
        app.world_mut().write_message(crate::combat::Hit {
            source: spitter,
            target: player,
            damage: 16,
            contact: Some(crate::combat::Contact {
                position: Vec3::new(0.0, 0.905, 0.32),
                normal: Vec3::Z,
            }),
        });
        app.update();

        // 16 damage - 10 defense = 6 HP damage; 16 * 0.5 = 8 stamina spent.
        assert!(
            (hp_before - app.world().actor_data::<crate::combat::Health>().current() - 6.0).abs()
                < 1e-6
        );
        assert!((stam_before - app.world().actor_data::<Stamina>().current() - 8.0).abs() < 1e-6);
    }

    #[test]
    fn guard_break_empties_stamina_drops_stance_uses_unblocked_defense_and_staggers() {
        let (mut app, player) = blocking_test_app();
        equip_gear(
            &mut app,
            Some(ItemKind::Shortsword),
            Some(ItemKind::CarapaceShield),
            true,
        );
        app.update();
        raise_shield(&mut app);

        // Leave only 5 stamina (< 12 cost of a 24-damage hit).
        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_current(5.0);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player transform")
            .rotation = Quat::IDENTITY;
        let attacker = spawn_attacker(&mut app, Vec3::new(0.0, 0.905, 2.0));
        let hp_before = app.world().actor_data::<crate::combat::Health>().current();

        app.world_mut().write_message(crate::combat::Hit {
            source: attacker,
            target: player,
            damage: 24,
            contact: None,
        });
        app.update();

        // Stamina emptied, guard broken into Staggered, unblocked defense (2) used -> 22 damage.
        assert_eq!(app.world().actor_data::<Stamina>().current(), 0.0);
        assert!(app.world().actor_data::<BlockStance>().is_staggered());
        assert_eq!(app.world().actor_data::<Defense>().0, 2);
        assert!(
            (hp_before - app.world().actor_data::<crate::combat::Health>().current() - 22.0).abs()
                < 1e-6
        );

        // During stagger, block, attack, and dodge are all refused.
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert!(app.world().actor_data::<BlockStance>().is_staggered());
        assert!(!app.world().actor_data::<Dodge>().active());
        assert!(!app.world().actor_data::<WeaponAttack>().active());

        // Release inputs and advance past GUARD_BREAK_STAGGER_SECONDS (0.8s).
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        for _ in 0..55 {
            app.update();
        }
        assert_eq!(
            *app.world().actor_data::<BlockStance>(),
            BlockStance::NotRaised
        );
    }

    #[test]
    fn stamina_does_not_recover_while_blocking_and_resumes_after() {
        let (mut app, player) = blocking_test_app();
        equip_gear(&mut app, None, Some(ItemKind::CarapaceShield), false);
        app.update();
        raise_shield(&mut app);

        app.world_mut()
            .get_mut::<Stamina>(player)
            .expect("player stamina")
            .set_current(40.0);
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(app.world().actor_data::<Stamina>().current(), 40.0);

        // Release block and advance past lowering: stamina resumes recovering.
        hold_off_hand(&mut app, false);
        for _ in 0..20 {
            app.update();
        }
        assert!(app.world().actor_data::<Stamina>().current() > 40.0);
    }
}
