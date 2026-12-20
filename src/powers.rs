//! Player Powers: known/active selection, the shared casting cycle, and
//! Power effects (Heal and Crystal Bolt).
//!
//! Casting follows the ranged firing cycle's architecture: one state machine
//! parameterized by the active Power's definition, cost spent only on
//! completion through an observer, and free cancellation on dodge.

use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;
use std::collections::BTreeSet;

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, MovementCosts, PowerStrengthMultiplier},
    camera::FollowCamera,
    combat::{Dead, Health, Uumma},
    consumables::DrinkCycle,
    content::{ContentId, PowerDefinition, PowerTargeting, Powers, SkillModifierTarget},
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    enemy::no_dialogue,
    player::{Dodge, MovementInput, Player, Stamina},
    ranged::{Aiming, RangedCycle, spawn_power_projectile},
    skills::{SkillContext, SkillModifiers},
    ui::menu_ui::PlayerMenu,
    weapon::WeaponAttack,
};

/// The player's learned Powers and currently selected active Power.
#[derive(
    Component,
    Clone,
    Debug,
    PartialEq,
    Eq,
    bitcode::Encode,
    bitcode::Decode,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[schemars(deny_unknown_fields)]
pub(crate) struct KnownPowers<P: Ord = ContentId> {
    pub(crate) known: BTreeSet<P>,
    pub(crate) active: Option<P>,
}

impl<P: Ord> Default for KnownPowers<P> {
    fn default() -> Self {
        Self {
            known: BTreeSet::new(),
            active: None,
        }
    }
}

impl KnownPowers {
    pub(crate) fn learn(&mut self, id: ContentId) {
        self.known.insert(id);
    }

    pub(crate) fn knows(&self, id: ContentId) -> bool {
        self.known.contains(&id)
    }

    pub(crate) fn active(&self) -> Option<ContentId> {
        self.active
    }

    pub(crate) fn set_active(&mut self, id: Option<ContentId>) -> Result<(), String> {
        if let Some(power) = id
            && !self.knows(power)
        {
            return Err(format!("Power {power} has not been learned"));
        }
        self.active = id;
        Ok(())
    }

    pub(crate) fn is_valid(&self, powers: &Powers) -> bool {
        self.known.iter().all(|&id| powers.get(id).is_ok())
            && self.active.is_none_or(|id| self.knows(id))
    }
}

/// The in-progress Power cast on the player.
///
/// `cost` is the effective price quoted when the cast started (see
/// [`effective_power_cost`]). It is carried unchanged through the cast, so
/// a condition or modifier that changes mid-cast cannot change what a
/// successful completion pays, and a cancelled cast pays nothing.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum CastCycle {
    #[default]
    Idle,
    Casting {
        power: ContentId,
        elapsed: f32,
        duration: f32,
        cost: f64,
    },
}

/// The one effective Uumma price of `definition` under the caster's
/// confirmed passive [`SkillModifiers`] and the action facts in `context`.
///
/// This is the single calculation behind the Powers menu price, HUD
/// affordability, the cast-start check, and the amount charged on
/// completion, so preview and payment can never disagree. Actors without
/// modifiers pay the catalog cost. The computed price never goes negative.
/// A later temporary modifier joins here, at the same quote-and-pay
/// boundary, rather than at each display or payment site.
pub(crate) fn effective_power_cost(
    definition: &PowerDefinition,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
) -> f64 {
    let factor = modifiers.map_or(1.0, |modifiers| {
        modifiers.multiplier(SkillModifierTarget::PowerCost, context)
    });
    (f64::from(definition.cost) * factor).max(0.0)
}

/// The action facts a Power cost is quoted under: whether the caster is
/// moving, judged from horizontal velocity as shots are. A cast is not a
/// weapon action and cannot start while aiming, so no weapon or aiming
/// fact is supplied; unconditional modifiers and stationary-conditional
/// ones are the facts a cast can honestly evaluate, at preview and at
/// cast start alike.
pub(crate) fn power_cast_context(player: &Player) -> SkillContext {
    SkillContext {
        stationary: player.velocity.x == 0.0 && player.velocity.z == 0.0,
        ..SkillContext::default()
    }
}

impl CastCycle {
    pub(crate) fn is_casting(&self) -> bool {
        matches!(self, Self::Casting { .. })
    }

    pub(crate) fn progress(&self) -> Option<(f32, f32)> {
        match *self {
            Self::Idle => None,
            Self::Casting {
                elapsed, duration, ..
            } => Some((elapsed, duration)),
        }
    }

    pub(crate) fn cancel(&mut self) {
        *self = Self::Idle;
    }
}

/// The authored projectile scene, prepared before play by the world loader.
#[derive(Resource)]
pub(crate) struct CrystalBoltVisual(pub(crate) Handle<WorldAsset>);

pub(crate) struct PowersPlugin;

impl Plugin for PowersPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PreUpdate,
            cast.after(crate::ui::pause)
                .run_if(crate::world::transfer::input_unlocked)
                .run_if(in_state(GameState::Playing))
                .run_if(no_dialogue),
        )
        .add_systems(Last, maintain.run_if(in_state(GameState::Playing)))
        .add_observer(select_power)
        .add_observer(finish_cast);
    }
}

#[derive(Event)]
pub(crate) struct SelectPower(pub(crate) ContentId);

fn select_power(
    request: On<SelectPower>,
    mut players: Query<&mut KnownPowers, (With<Player>, Without<Dead>)>,
) {
    if let Ok(mut known) = players.single_mut()
        && known.active() != Some(request.0)
    {
        let _ = known.set_active(Some(request.0));
    }
}

/// Spends the quoted Uumma cost and applies its effect when a cast finishes.
///
/// `cost` is the price quoted at cast start, retained through the casting
/// cycle; this observer pays exactly that amount, once, and only here, so
/// cancellation spends nothing and a mid-cast change cannot reprice the
/// cast.
#[derive(Event)]
struct FinishCast {
    caster: Entity,
    power: ContentId,
    cost: f64,
}

fn finish_cast(
    trigger: On<FinishCast>,
    powers: Res<Powers>,
    spatial: SpatialQuery,
    cameras: Query<&Transform, With<FollowCamera>>,
    bolt: Option<Res<CrystalBoltVisual>>,
    mut actors: Query<
        (
            &Player,
            &Transform,
            &mut Uumma,
            &mut Health,
            &PowerStrengthMultiplier,
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    let Ok(definition) = powers.get(trigger.power) else {
        return;
    };
    let Ok((player, transform, mut uumma, mut health, multiplier)) = actors.get_mut(trigger.caster)
    else {
        return;
    };
    if uumma.current() < trigger.cost {
        return;
    }
    uumma.spend(trigger.cost);
    match definition.targeting {
        PowerTargeting::SelfHeal { strength } => {
            health.recover(f64::from(multiplier.scale(strength)));
        }
        PowerTargeting::Projectile {
            damage,
            speed_mps,
            travel_m,
        } => {
            spawn_power_projectile(
                &mut commands,
                &spatial,
                &cameras,
                bolt.as_deref().map(|visual| &visual.0),
                trigger.caster,
                player.area,
                transform,
                multiplier.scale(damage),
                speed_mps,
                travel_m,
            );
        }
    }
}

fn maintain(dialogue: Res<Dialogue>, mut players: Query<&mut CastCycle, With<Player>>) {
    if !dialogue.is_open() {
        return;
    }
    for mut cycle in &mut players {
        cycle.cancel();
    }
}

fn cast(
    time: Res<Time>,
    powers: Res<Powers>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    movement: Res<MovementInput>,
    menu: Option<Res<PlayerMenu>>,
    mut players: Query<
        (
            Entity,
            &Player,
            &Dodge,
            &Stamina,
            &MovementCosts,
            &AttributeRanks,
            &Uumma,
            (&KnownPowers, Option<&SkillModifiers>),
            &mut CastCycle,
            Has<Aiming>,
            Option<&RangedCycle>,
            Option<&WeaponAttack>,
            Option<&crate::blocking::BlockStance>,
            Option<&DrinkCycle>,
            Option<&crate::player::Petting>,
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    let Ok((
        entity,
        player,
        dodge,
        stamina,
        costs,
        ranks,
        uumma,
        (known, modifiers),
        mut cycle,
        aiming,
        ranged_cycle,
        weapon_attack,
        block,
        drink_cycle,
        petting,
    )) = players.single_mut()
    else {
        return;
    };
    let blocking = block.is_some_and(|b| b.prevents_action());
    match *cycle {
        CastCycle::Casting {
            power,
            elapsed,
            duration,
            cost,
        } => {
            advance_cast(
                &powers,
                &mut cycle,
                &mut commands,
                entity,
                power,
                elapsed,
                duration,
                cost,
                dodge.active() || blocking,
                time.delta_secs(),
            );
        }
        CastCycle::Idle => {
            let busy = aiming
                || blocking
                || drink_cycle.is_some_and(DrinkCycle::is_drinking)
                || petting.is_some_and(crate::player::Petting::is_active)
                || dodge.active()
                || movement.dodge_pending(player.grounded, dodge, stamina, costs.dodge)
                || ranged_cycle.is_some_and(|ranged| ranged.active())
                || weapon_attack.is_some_and(WeaponAttack::active);
            if menu.is_some_and(|menu| menu.is_open())
                || !player.grounded
                || busy
                || !bindings.just_pressed_any(Control::Cast, &keys, &buttons)
            {
                return;
            }
            try_start_cast(
                &powers,
                ranks,
                uumma,
                known,
                modifiers,
                &power_cast_context(player),
                &mut cycle,
            );
        }
    }
}

fn advance_cast(
    powers: &Powers,
    cycle: &mut CastCycle,
    commands: &mut Commands,
    entity: Entity,
    power: ContentId,
    elapsed: f32,
    duration: f32,
    cost: f64,
    cancelled: bool,
    delta: f32,
) {
    if cancelled || powers.get(power).is_err() {
        cycle.cancel();
        return;
    }
    let next = elapsed + delta;
    if next < duration {
        *cycle = CastCycle::Casting {
            power,
            elapsed: next,
            duration,
            cost,
        };
        return;
    }
    commands.trigger(FinishCast {
        caster: entity,
        power,
        cost,
    });
    cycle.cancel();
}

fn try_start_cast(
    powers: &Powers,
    ranks: &AttributeRanks,
    uumma: &Uumma,
    known: &KnownPowers,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
    cycle: &mut CastCycle,
) {
    let Some(power_id) = known.active() else {
        return;
    };
    let Ok(definition) = powers.get(power_id) else {
        return;
    };
    // A discount never waives the minimum Focus.
    if ranks.rank(AttributeId::Focus) < definition.min_focus {
        return;
    }
    let cost = effective_power_cost(definition, modifiers, context);
    if uumma.current() < cost {
        return;
    }
    *cycle = CastCycle::Casting {
        power: power_id,
        elapsed: 0.0,
        duration: definition.cast_s / ranks.weapon_speed(),
        cost,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        attributes::AttributesPlugin,
        blocking::BlockingPlugin,
        combat::{CombatPlugin, CombatSystems, Defense, HealthRecovery, Hit, HitProtection},
        content::{
            ItemKind, Items, ModifierPolicy, SkillBuilder, SkillCondition, SkillModifierTarget,
            SkillsBuilder, test_conditional_modifier, test_requirement,
        },
        equipment::{Equipment, EquipmentSlot},
        headless::step_until,
        inventory::{Inventory, InventoryNotice},
        player::{DODGE_KEY, Dodge, Pace, PlayerWorldExt as _, input, movement, sync_defense},
        ranged::{RangedPhase, RangedPlugin, RangedShot},
        skills::{SkillContext, SkillModifiers, SkillRanks},
        test_app::{base_app, finish_app, spawn_player, spawn_primary_window, spawn_static_floor},
        weapon::{Hand, WeaponPlugin, WeaponStance},
    };
    use avian3d::prelude::{Collider, RigidBody};
    use std::time::Duration;

    const STEP: Duration = Duration::from_millis(50);
    const HEAL: ContentId = ContentId::new("heal");
    const CRYSTAL_BOLT: ContentId = ContentId::new("crystal_bolt");

    fn powers_test_app() -> (App, Entity) {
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
            ))
            .add_systems(PreUpdate, input.run_if(in_state(GameState::Playing)))
            .add_systems(FixedUpdate, movement.run_if(in_state(GameState::Playing)))
            .add_systems(
                Update,
                sync_defense
                    .after(CombatSystems::Detect)
                    .before(CombatSystems::Resolve)
                    .run_if(resource_exists::<Items>),
            );
        spawn_primary_window(&mut app);
        spawn_static_floor(&mut app);
        let player = spawn_player(&mut app);
        app.world_mut().spawn((
            FollowCamera,
            Transform::from_xyz(0.0, 1.5, -3.0).looking_at(Vec3::new(0.0, 1.0, 10.0), Vec3::Y),
        ));
        finish_app(&mut app, 3);
        (app, player)
    }

    fn set_active_power(app: &mut App, power: Option<ContentId>) {
        let mut known = app.world_mut().actor_data_mut::<KnownPowers>();
        if let Some(id) = power {
            known.learn(id);
        }
        known.set_active(power).expect("power is learned");
    }

    fn press_key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear_just_pressed(key);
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

    /// Modifiers granting half price while stationary, from a synthetic
    /// catalog: the condition a cast can gain or lose while it runs.
    fn stationary_discount_modifiers() -> SkillModifiers {
        let catalog = SkillsBuilder::new()
            .centre_link("discount")
            .modifier_group(
                "power_cost",
                SkillModifierTarget::PowerCost,
                ModifierPolicy::Additive,
            )
            .skill(SkillBuilder::new("discount").rank(
                vec![test_requirement(AttributeId::Focus, 1)],
                vec![test_conditional_modifier(
                    SkillModifierTarget::PowerCost,
                    "power_cost",
                    -50,
                    vec![SkillCondition::Stationary],
                )],
            ))
            .build_validated();
        let ranks = SkillRanks::default().with_rank(ContentId::new("discount"), 1);
        SkillModifiers::derive(&catalog, &ranks).expect("stationary discount derives")
    }

    fn quoted_cost(app: &App) -> f64 {
        match *app.world().actor_data::<CastCycle>() {
            CastCycle::Casting { cost, .. } => cost,
            CastCycle::Idle => panic!("expected an active cast"),
        }
    }

    fn set_uumma(app: &mut App, player: Entity, amount: f64) {
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Uumma>()
            .expect("uumma")
            .set_current(amount);
    }

    fn uumma_current(app: &App, player: Entity) -> f64 {
        app.world().get::<Uumma>(player).expect("uumma").current()
    }

    #[test]
    fn cast_spends_uumma_only_on_completion() {
        let (mut app, player) = powers_test_app();
        set_active_power(&mut app, Some(CRYSTAL_BOLT));
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Uumma>()
            .expect("uumma")
            .set_current(100.0);

        press_key(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(
            app.world().get::<Uumma>(player).expect("uumma").current(),
            100.0,
            "Uumma must not be spent when starting a cast"
        );

        // Crystal Bolt takes 0.8 s at base Agility (16 ticks of 50 ms).
        for _ in 0..14 {
            app.update();
        }
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(
            app.world().get::<Uumma>(player).expect("uumma").current(),
            100.0,
            "Uumma must not be spent mid-cast"
        );

        // Next ticks complete the cast and spend 25 Uumma (a FixedUpdate tick
        // of recovery may land after completion).
        app.update();
        app.update();
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        let after = app.world().get::<Uumma>(player).expect("uumma").current();
        assert!((75.0..75.5).contains(&after), "expected ~75.0, got {after}");
    }

    #[test]
    fn quoted_effective_cost_is_charged_once_on_completion_and_never_on_cancellation() {
        for power in [HEAL, CRYSTAL_BOLT] {
            let (mut app, player) = powers_test_app();
            set_active_power(&mut app, Some(power));
            let modifiers = stationary_discount_modifiers();
            let stationary = SkillContext {
                stationary: true,
                ..SkillContext::default()
            };
            let factor = modifiers.multiplier(SkillModifierTarget::PowerCost, &stationary);
            assert!(
                (0.0..1.0).contains(&factor),
                "fixture must discount the {power} quote"
            );
            *app.world_mut().actor_data_mut::<SkillModifiers>() = modifiers;
            // Freeze recovery so balances read payments exactly; recovery
            // itself is pinned by the pool and status-bar tests.
            app.world_mut()
                .entity_mut(player)
                .get_mut::<Uumma>()
                .expect("uumma")
                .set_rate(0.0);
            let base = f64::from(
                app.world()
                    .resource::<Powers>()
                    .get(power)
                    .expect("power")
                    .cost,
            );
            let quoted = base * factor;
            // Enough for the effective price, less than the catalog cost.
            let between = (quoted + base) / 2.0;

            // Starting agrees with the quote, and nothing is spent yet.
            set_uumma(&mut app, player, between);
            press_key(&mut app, KeyCode::KeyQ);
            assert!(app.world().actor_data::<CastCycle>().is_casting());
            assert_eq!(quoted_cost(&app), quoted, "quote retained for {power}");
            let at_start = uumma_current(&app, player);
            assert_eq!(at_start, between, "no charge at cast start for {power}");

            // The stationary condition is lost mid-cast by walking.
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyW);
            app.update();
            let velocity = app.world().actor_data::<Player>().velocity;
            assert!(
                velocity.x != 0.0 || velocity.z != 0.0,
                "walking must change the condition during the {power} cast"
            );
            step_until(&mut app, 60, |world| {
                !world.actor_data::<CastCycle>().is_casting()
            });
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(KeyCode::KeyW);
            let after = uumma_current(&app, player);
            assert_eq!(
                after,
                at_start - quoted,
                "quoted price charged once on completion for {power}"
            );
            // A cancelled cast is free, and the retry pays the quote once.
            *app.world_mut().actor_data_mut::<SkillModifiers>() = stationary_discount_modifiers();
            set_uumma(&mut app, player, between);
            app.world_mut().actor_data_mut::<Player>().velocity = Vec3::ZERO;
            press_key(&mut app, KeyCode::KeyQ);
            assert!(app.world().actor_data::<CastCycle>().is_casting());
            assert_eq!(quoted_cost(&app), quoted, "retry quote for {power}");
            press_key(&mut app, DODGE_KEY);
            app.update();
            assert!(!app.world().actor_data::<CastCycle>().is_casting());
            let after_cancel = uumma_current(&app, player);
            assert_eq!(
                after_cancel, between,
                "cancellation spends nothing for {power}"
            );

            // The dodge that cancelled the cast must end (and motion settle
            // back to stationary) before the retry can start.
            step_until(&mut app, 60, |world| {
                !world.actor_data::<Dodge>().active()
                    && world.actor_data::<Player>().velocity.x == 0.0
                    && world.actor_data::<Player>().velocity.z == 0.0
            });
            press_key(&mut app, KeyCode::KeyQ);
            assert!(
                app.world().actor_data::<CastCycle>().is_casting(),
                "retry starts for {power}"
            );
            step_until(&mut app, 60, |world| {
                !world.actor_data::<CastCycle>().is_casting()
            });
            let after_retry = uumma_current(&app, player);
            assert_eq!(
                after_retry,
                after_cancel - quoted,
                "retry charges the quote once for {power}"
            );
        }
    }

    #[test]
    fn dodge_cancels_cast_without_spending_uumma() {
        let (mut app, player) = powers_test_app();
        set_active_power(&mut app, Some(HEAL));
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Uumma>()
            .expect("uumma")
            .set_current(100.0);

        press_key(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());

        press_key(&mut app, DODGE_KEY);
        app.update();
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(
            app.world().get::<Uumma>(player).expect("uumma").current(),
            100.0
        );
    }

    #[test]
    fn taking_damage_does_not_interrupt_cast() {
        let (mut app, player) = powers_test_app();
        set_active_power(&mut app, Some(CRYSTAL_BOLT));
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Uumma>()
            .expect("uumma")
            .set_current(100.0);

        press_key(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());

        app.world_mut().write_message(Hit {
            source: player,
            target: player,
            damage: 5,
            contact: None,
        });
        app.update();
        assert!(app.world().actor_data::<CastCycle>().is_casting());
    }

    #[test]
    fn walking_is_allowed_while_casting_but_sprinting_is_not() {
        let (mut app, _) = powers_test_app();
        set_active_power(&mut app, Some(HEAL));

        press_key(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        app.update();

        let player = app.world().actor_data::<Player>();
        assert_eq!(player.pace, Pace::Walk);
    }

    #[test]
    fn casting_is_mutually_exclusive_with_aiming_reloading_and_attacking() {
        let (mut app, _) = powers_test_app();
        set_active_power(&mut app, Some(HEAL));

        // Equip a musket with an empty chamber and a methane pouch for reload testing.
        let mut equipment = Equipment::default();
        equipment
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::MethaneMusket);
        equipment.set_loaded(EquipmentSlot::MainHand, false);
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 1, crate::content::test_items()));
        app.world_mut()
            .set_player_data((equipment, bag, WeaponStance::Drawn));

        // Refused while aiming.
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        assert!(
            app.world()
                .get::<Aiming>(app.world().player_entity())
                .is_some()
        );
        press_key(&mut app, KeyCode::KeyQ);
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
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
        press_key(&mut app, KeyCode::KeyQ);
        assert!(!app.world().actor_data::<CastCycle>().is_casting());

        // Cancel reload and test melee attack mutual exclusion.
        app.world_mut().actor_data_mut::<RangedCycle>().cancel();
        let mut sword_equip = Equipment::default();
        sword_equip
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::Shortsword);
        app.world_mut().set_player_data(sword_equip);

        press_mouse(&mut app, MouseButton::Left);
        assert!(app.world().actor_data::<WeaponAttack>().active());
        press_key(&mut app, KeyCode::KeyQ);
        assert!(!app.world().actor_data::<CastCycle>().is_casting());

        // Wait for swing recovery, start cast, and verify aiming, reloading, and attacking are refused.
        for _ in 0..20 {
            app.update();
        }
        assert!(!app.world().actor_data::<WeaponAttack>().active());
        press_key(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());

        press_mouse(&mut app, MouseButton::Left);
        assert!(!app.world().actor_data::<WeaponAttack>().active());

        // Swap to empty musket while casting: aim and reload are refused.
        let mut musket_equip = Equipment::default();
        musket_equip
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::MethaneMusket);
        musket_equip.set_loaded(EquipmentSlot::MainHand, false);
        app.world_mut().set_player_data(musket_equip);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert!(
            app.world()
                .get::<Aiming>(app.world().player_entity())
                .is_none()
        );
        assert_eq!(
            app.world().actor_data::<RangedCycle>().phase(Hand::Main),
            RangedPhase::Idle
        );
    }

    #[test]
    fn insufficient_uumma_and_unmet_focus_refuse_silently_and_no_active_power_is_noop() {
        let (mut app, player) = powers_test_app();

        // No active power: pressing Cast does nothing and leaves notice empty.
        press_key(&mut app, KeyCode::KeyQ);
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        assert!(app.world().resource::<InventoryNotice>().0.is_empty());

        // Insufficient Uumma: refuses silently.
        set_active_power(&mut app, Some(HEAL));
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Uumma>()
            .expect("uumma")
            .set_current(10.0);
        press_key(&mut app, KeyCode::KeyQ);
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        assert!(app.world().resource::<InventoryNotice>().0.is_empty());

        // Unmet minimum Focus: refuses silently.
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Uumma>()
            .expect("uumma")
            .set_current(100.0);
        let custom_power = ContentId::new("high_focus_test");
        let custom_powers: Powers = ron::from_str(
            r#"[
                (
                    id: "high_focus_test",
                    name: "High Focus Test",
                    targeting: SelfHeal(strength: 10),
                    cost: 10,
                    cast_s: 0.5,
                    min_focus: 20,
                ),
            ]"#,
        )
        .expect("custom power RON");
        app.insert_resource(custom_powers);
        set_active_power(&mut app, Some(custom_power));
        press_key(&mut app, KeyCode::KeyQ);
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        assert!(app.world().resource::<InventoryNotice>().0.is_empty());

        // A discount never waives minimum Focus: with half price the pool
        // covers the quote but not the catalog cost, and casting still
        // refuses until Focus is met, then starts at the quote.
        *app.world_mut().actor_data_mut::<SkillModifiers>() = stationary_discount_modifiers();
        set_uumma(&mut app, player, 7.5);
        press_key(&mut app, KeyCode::KeyQ);
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        *app.world_mut().actor_data_mut::<AttributeRanks>() =
            AttributeRanks::default().with_rank(AttributeId::Focus, 30);
        app.update();
        press_key(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(quoted_cost(&app), 5.0);
    }

    #[test]
    fn heal_restores_multiplied_amount_clamped_to_max_and_ignores_defense_and_hit_protection() {
        let (mut app, player) = powers_test_app();
        set_active_power(&mut app, Some(HEAL));
        *app.world_mut().actor_data_mut::<AttributeRanks>() =
            AttributeRanks::default().with_rank(AttributeId::Focus, 30);
        // Focus 30 -> multiplier 120% -> 30 * 1.2 = 36.
        app.update();

        {
            let mut entity = app.world_mut().entity_mut(player);
            let mut health = entity.get_mut::<Health>().expect("health");
            let max = health.maximum();
            health.set_current(max - 50.0);
            *entity.get_mut::<Defense>().expect("defense") = Defense(50);
            *entity.get_mut::<HitProtection>().expect("protection") = HitProtection::new(10.0);
        }
        // Trigger hit protection by taking a hit first.
        app.world_mut().write_message(Hit {
            source: player,
            target: player,
            damage: 5,
            contact: None,
        });
        app.update();
        let before = app.world().get::<Health>(player).expect("health").current();

        press_key(&mut app, KeyCode::KeyQ);
        for _ in 0..22 {
            app.update();
        }
        let after = app.world().get::<Health>(player).expect("health").current();
        assert!(
            after - before >= 36.0,
            "expected at least 36 healed (got {})",
            after - before
        );

        // Verify clamping at maximum health.
        let max = app.world().get::<Health>(player).expect("health").maximum();
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Health>()
            .expect("health")
            .set_current(max - 5.0);
        app.world_mut()
            .entity_mut(player)
            .get_mut::<Uumma>()
            .expect("uumma")
            .set_current(100.0);
        press_key(&mut app, KeyCode::KeyQ);
        for _ in 0..22 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Health>(player).expect("health").current(),
            max
        );
    }

    #[test]
    fn completed_crystal_bolt_cast_attaches_the_visual_to_the_flying_shot() {
        let (mut app, _) = powers_test_app();
        let scene = Handle::default();
        app.insert_resource(CrystalBoltVisual(scene.clone()));
        set_active_power(&mut app, Some(CRYSTAL_BOLT));

        press_key(&mut app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        step_until(&mut app, 40, |world| {
            !world.actor_data::<CastCycle>().is_casting()
        });

        let world = app.world_mut();
        let (visual, parent) = world
            .query::<(&WorldAssetRoot, &ChildOf)>()
            .single(world)
            .expect("the released bolt has a visual scene");
        assert_eq!(visual.0, scene);
        assert!(world.get::<RangedShot>(parent.parent()).is_some());
    }

    #[test]
    fn crystal_bolt_applies_flat_defense_and_restarts_target_recovery_wait() {
        let (mut app, _) = powers_test_app();
        set_active_power(&mut app, Some(CRYSTAL_BOLT));

        // Spawn a target directly in front of the camera/player.
        let target = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::capsule(0.4, 1.2),
                Transform::from_xyz(0.0, 1.0, 5.0),
                Health::new(100.0),
                Defense(8),
                HealthRecovery::character(10.0),
            ))
            .id();

        press_key(&mut app, KeyCode::KeyQ);
        step_until(&mut app, 40, |world| {
            world
                .get::<Health>(target)
                .is_some_and(|health| health.current() < health.maximum())
        });

        let health = app.world().get::<Health>(target).expect("target health");
        // Focus rank 5 = 100% -> 30 damage - 8 defense = 22 applied -> 78 remaining.
        assert_eq!(health.current(), 78.0);
        // Recovery wait restarted to 5 s, so health does not immediately recover on the next tick.
        app.update();
        assert_eq!(
            app.world()
                .get::<Health>(target)
                .expect("target health")
                .current(),
            78.0
        );
    }
}
