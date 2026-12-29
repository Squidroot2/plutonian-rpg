//! Powers: known/active selection, the shared casting cycle, and
//! Power effects (on the caster, as projectiles, and as outward pulses).
//!
//! Casting follows the ranged firing cycle's architecture: one state machine
//! parameterized by the cast Power's definition, cost spent only on
//! completion through an observer, and free cancellation on dodge.
//!
//! The player and every [`PowerCaster`] share that cycle and differ only in
//! how a cast starts: input casts the player's active Power,
//! while an AI controller triggers [`RequestCast`].

use avian3d::prelude::SpatialQuery;
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    GameState,
    attributes::{AttributeId, AttributeRanks, MovementCosts, PowerStrengthMultiplier},
    blocking::BlockStance,
    camera::FollowCamera,
    combat::{Dead, Health, Uumma},
    consumables::DrinkCycle,
    content::{
        ContentId, PowerDefinition, PowerTargeting, Powers, SkillModifierTarget, StatusQuantity,
        Statuses,
    },
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    enemy::{GroundMovement, no_dialogue},
    outward_pulse::PulseReleased,
    player::{Dodge, MovementInput, Player, Stamina},
    player_menu::PlayerMenu,
    ranged::{
        Aiming, PowerShot, RangedCycle, crosshair_release, power_release_point,
        spawn_power_projectile,
    },
    skills::{SkillContext, SkillModifiers},
    statuses::{
        ActorStatuses, ConfirmedStatusCast, StatusInstanceId, StatusProfile,
        StatusQuantityEvaluation,
    },
    weapon::WeaponAttack,
    world::AreaId,
};

/// An actor's learned Powers and, for the player, the selected active Power.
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
pub struct KnownPowers<P: Ord = ContentId> {
    pub known: BTreeSet<P>,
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
    pub fn learn(&mut self, id: ContentId) {
        self.known.insert(id);
    }

    pub fn knows(&self, id: ContentId) -> bool {
        self.known.contains(&id)
    }

    pub fn active(&self) -> Option<ContentId> {
        self.active
    }

    pub fn set_active(&mut self, id: Option<ContentId>) -> Result<(), String> {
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

/// A non-player Plutonian that casts through the shared cycle,
/// under the player's own Focus, Uumma, and Agility rules.
///
/// Spawn one with [`caster_components`].
#[derive(Component, Clone, Copy, Debug)]
#[require(CastCycle, Transform, Stamina)]
pub struct PowerCaster {
    /// The Area that holds the caster, and therefore owns its projectiles.
    pub area: AreaId,
}

/// The components a [`PowerCaster`] needs to cast `known` Powers:
/// the shared actor pools for `ranks`, plus the Focus-derived Uumma pool and
/// Power strength.
///
/// A caster that knows a status-granting Power also needs `ActorStatuses`
/// and a `StatusProfile` with the `Casting` capability;
/// without them the cast is refused.
pub fn caster_components(ranks: AttributeRanks, known: KnownPowers, area: AreaId) -> impl Bundle {
    let (uumma, strength) = ranks.effects().focus_components();
    (
        ranks.actor_components(),
        uumma,
        strength,
        known,
        PowerCaster { area },
    )
}

/// What a cast committed to when it started.
///
/// Presentation reads it to tell an offensive windup from a defensive one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CastAim {
    /// A defensive Power on the caster.
    Caster,
    /// The player's projectile, aimed through the camera at release.
    Crosshair,
    /// A non-player projectile, along a world heading locked at commitment.
    Heading(Dir3),
    /// An offensive burst on everything around the caster.
    Surroundings,
}

/// The in-progress Power cast on one actor.
///
/// `cost` is the effective price quoted when the cast started (see
/// [`quote_power_cost`]). It is carried unchanged through the cast, so
/// a condition or modifier that changes mid-cast cannot change what a
/// successful completion pays, and a cancelled cast pays nothing.
/// `status_uses` are the limited status uses that quote reserved at cast
/// start; they are released on cancellation and committed only together
/// with a successful payment.
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub enum CastCycle {
    #[default]
    Idle,
    Casting {
        power: ContentId,
        aim: CastAim,
        elapsed: f32,
        duration: f32,
        cost: f64,
        status_uses: Vec<StatusInstanceId>,
    },
}

/// One read-only quoted Power price and the limited status uses behind it.
///
/// `status_uses` holds every limited-use contributor the quote depends on,
/// in grant order, each at most once. Timed contributors with no use
/// budget affect `cost` but appear nowhere, because there is nothing to
/// reserve or spend for them.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerCostQuote {
    pub cost: f64,
    pub(crate) status_uses: Vec<StatusInstanceId>,
}

/// Final quoted costs closer than this are the same price.
const POWER_COST_EPSILON: f64 = 1e-12;

/// The one effective Uumma price of `definition` for a caster, as a
/// read-only [`PowerCostQuote`].
///
/// This is the single calculation behind the Powers menu price, HUD
/// affordability, the cast-start check, and the amount charged on
/// completion, so preview and payment can never disagree. Permanent
/// [`SkillModifiers`] price the catalog cost first; temporary status
/// factors for [`StatusQuantity::PowerCost`] then apply to that baseline,
/// and the mechanic's floor of zero is enforced once at the end. Actors
/// without modifiers or statuses pay the catalog cost.
///
/// Contributing limited uses are selected in grant order (strongest-only
/// groups contribute only their winner, never a suppressed runner-up),
/// then pruned in reverse grant order: a use whose removal leaves the
/// final bounded price unchanged stays unspent. Quoting mutates nothing;
/// reserving the returned uses is the caller's separate step at cast
/// start.
pub fn quote_power_cost(
    definition: &PowerDefinition,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
    statuses: Option<&ActorStatuses>,
    catalog: Option<&Statuses>,
) -> PowerCostQuote {
    let factor = modifiers.map_or(1.0, |modifiers| {
        modifiers.multiplier(SkillModifierTarget::PowerCost, context)
    });
    let permanent_cost = f64::from(definition.cost) * factor;
    let (Some(statuses), Some(catalog)) = (statuses, catalog) else {
        return PowerCostQuote {
            cost: permanent_cost.max(0.0),
            status_uses: Vec::new(),
        };
    };
    // Per-frame previews (the HUD) must stay allocation-free when no live
    // instance touches PowerCost: skip the grouped evaluation entirely.
    let affects_power_cost = statuses.instances().iter().any(|instance| {
        catalog
            .group(instance.group_id)
            .is_some_and(|group| group.quantity == StatusQuantity::PowerCost)
    });
    if !affects_power_cost {
        return PowerCostQuote {
            cost: permanent_cost.max(0.0),
            status_uses: Vec::new(),
        };
    }
    let finalize =
        |evaluation: &StatusQuantityEvaluation| evaluation.apply_to(permanent_cost).max(0.0);
    let evaluation = statuses.evaluate_quantity_available(catalog, StatusQuantity::PowerCost);
    let mut retained = evaluation.contributors.clone();
    let mut cost = finalize(&evaluation);

    let mut candidates: Vec<(u64, StatusInstanceId)> = retained
        .iter()
        .filter(|view| view.remaining_uses.is_some())
        .map(|view| (view.accepted_order, view.id))
        .collect();
    candidates.sort_by(|left, right| right.cmp(left));
    for &(_, candidate) in &candidates {
        let trial: Vec<_> = retained
            .iter()
            .filter(|view| view.id != candidate)
            .cloned()
            .collect();
        let trial_ids: Vec<StatusInstanceId> = trial.iter().map(|view| view.id).collect();
        let trial_evaluation =
            statuses.evaluate_quantity_among(catalog, StatusQuantity::PowerCost, &trial_ids);
        let trial_cost = finalize(&trial_evaluation);
        if (trial_cost - cost).abs() <= POWER_COST_EPSILON {
            retained = trial;
            cost = trial_cost;
        }
    }

    retained.sort_by_key(|view| view.accepted_order);
    PowerCostQuote {
        cost,
        status_uses: retained
            .iter()
            .filter(|view| view.remaining_uses.is_some())
            .map(|view| view.id)
            .collect(),
    }
}

/// The action facts a Power cost is quoted under: whether the caster is
/// moving, judged from horizontal velocity as shots are. A cast is not a
/// weapon action and cannot start while aiming, so no weapon or aiming
/// fact is supplied; unconditional modifiers and stationary-conditional
/// ones are the facts a cast can honestly evaluate, at preview and at
/// cast start alike.
pub fn power_cast_context(player: &Player) -> SkillContext {
    SkillContext {
        stationary: player.velocity.x == 0.0 && player.velocity.z == 0.0,
        ..SkillContext::default()
    }
}

impl CastCycle {
    pub fn is_casting(&self) -> bool {
        matches!(self, Self::Casting { .. })
    }

    /// What the active cast committed to, or `None` when idle.
    pub fn aim(&self) -> Option<CastAim> {
        match self {
            Self::Idle => None,
            Self::Casting { aim, .. } => Some(*aim),
        }
    }

    /// Seconds elapsed and total seconds of the active cast, or `None` when idle.
    pub fn progress(&self) -> Option<(f32, f32)> {
        match self {
            Self::Idle => None,
            Self::Casting {
                elapsed, duration, ..
            } => Some((*elapsed, *duration)),
        }
    }

    /// End any cast and hand back the status uses it reserved, so the
    /// caller can release or commit exactly those uses. Empty when idle.
    pub(crate) fn take_status_uses(&mut self) -> Vec<StatusInstanceId> {
        match std::mem::take(self) {
            Self::Idle => Vec::new(),
            Self::Casting { status_uses, .. } => status_uses,
        }
    }
}

/// Fired once the player completes casting a Power and its cost has been paid.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerCast {
    pub power: ContentId,
}

/// The authored scene each outward Power throws into the world,
/// prepared before play by the world loader.
#[derive(Resource)]
pub(crate) struct PowerVisuals(pub(crate) BTreeMap<ContentId, Handle<WorldAsset>>);

impl PowerVisuals {
    pub(crate) fn get(&self, power: ContentId) -> Option<&Handle<WorldAsset>> {
        self.0.get(&power)
    }
}

pub struct PowersPlugin;

impl Plugin for PowersPlugin {
    fn build(&self, app: &mut App) {
        crate::outward_pulse::register(app);
        app.add_systems(
            PreUpdate,
            (advance_casts, start_player_cast)
                .chain()
                .after(crate::pause::PauseInputSystems)
                .run_if(crate::world::transfer::input_unlocked)
                .run_if(in_state(GameState::Playing))
                .run_if(no_dialogue),
        )
        .add_systems(Last, maintain.run_if(in_state(GameState::Playing)))
        .add_observer(select_power)
        .add_observer(request_cast)
        .add_observer(cancel_cast_on_death)
        .add_observer(finish_cast);
    }
}

/// An AI controller's request that a [`PowerCaster`] start casting `power`.
///
/// The request is refused without effect under the player's own rules:
/// the caster is dead, already casting or swinging,
/// has not learned the Power, lacks its minimum Focus, or cannot afford it.
/// A controller reads [`CastCycle`] to see whether the cast began.
#[derive(Event)]
pub struct RequestCast {
    pub caster: Entity,
    pub power: ContentId,
    /// World direction a projectile flies from [`power_release_point`].
    /// It is locked now, so a sidestep during the cast evades the shot.
    /// Self-targeted and outward-pulse Powers ignore it.
    pub heading: Dir3,
}

fn request_cast(
    request: On<RequestCast>,
    powers: Res<Powers>,
    catalog: Option<Res<Statuses>>,
    mut casters: Query<
        (
            &AttributeRanks,
            &Uumma,
            &KnownPowers,
            &mut CastCycle,
            Option<&SkillModifiers>,
            (Option<&StatusProfile>, Option<&mut ActorStatuses>),
            Option<&GroundMovement>,
            Option<&WeaponAttack>,
        ),
        (With<PowerCaster>, Without<Dead>),
    >,
) {
    let Ok((ranks, uumma, known, mut cycle, modifiers, (profile, statuses), movement, attack)) =
        casters.get_mut(request.caster)
    else {
        return;
    };
    if cycle.is_casting() || attack.is_some_and(WeaponAttack::active) || !known.knows(request.power)
    {
        return;
    }
    let context = SkillContext {
        stationary: movement.is_none_or(|movement| !movement.moving),
        ..SkillContext::default()
    };
    try_start_cast(
        &powers,
        ranks,
        uumma,
        request.power,
        CastAim::Heading(request.heading),
        modifiers,
        &context,
        catalog.as_deref(),
        profile,
        statuses,
        &mut cycle,
    );
}

/// Death ends a cast with nothing spent, so no corpse keeps a windup showing.
fn cancel_cast_on_death(
    death: On<Add<Dead>>,
    mut casters: Query<(&mut CastCycle, Option<&mut ActorStatuses>)>,
) {
    let Ok((mut cycle, statuses)) = casters.get_mut(death.entity) else {
        return;
    };
    if cycle.is_casting() {
        let released = cycle.take_status_uses();
        if let Some(mut statuses) = statuses {
            statuses.release_reservations(&released);
        }
    }
}

#[derive(Event)]
pub struct SelectPower(pub ContentId);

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
/// cast. A successful payment commits the reserved status uses together
/// with the spend and the effect; a failed payment releases them unspent.
#[derive(Event)]
struct FinishCast {
    caster: Entity,
    power: ContentId,
    aim: CastAim,
    cost: f64,
    status_uses: Vec<StatusInstanceId>,
}

fn finish_cast(
    trigger: On<FinishCast>,
    powers: Res<Powers>,
    spatial: SpatialQuery,
    cameras: Query<&Transform, With<FollowCamera>>,
    visuals: Option<Res<PowerVisuals>>,
    mut actors: Query<
        (
            Option<&Player>,
            Option<&PowerCaster>,
            &Transform,
            &mut Uumma,
            &mut Health,
            &mut Stamina,
            &PowerStrengthMultiplier,
            Option<&mut ActorStatuses>,
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    let Ok((
        player,
        caster,
        transform,
        mut uumma,
        mut health,
        mut stamina,
        multiplier,
        mut statuses,
    )) = actors.get_mut(trigger.caster)
    else {
        return;
    };
    let release = |statuses: &mut Option<Mut<'_, ActorStatuses>>| {
        if let Some(statuses) = statuses.as_deref_mut() {
            statuses.release_reservations(&trigger.status_uses);
        }
    };
    let Some(area) = player
        .map(|player| player.area)
        .or_else(|| caster.map(|caster| caster.area))
    else {
        release(&mut statuses);
        return;
    };
    let Ok(definition) = powers.get(trigger.power) else {
        release(&mut statuses);
        return;
    };
    if uumma.current() < trigger.cost {
        release(&mut statuses);
        return;
    }
    uumma.spend(trigger.cost);
    match definition.targeting {
        PowerTargeting::SelfHeal { strength } => {
            health.recover(f64::from(multiplier.scale(strength)));
        }
        PowerTargeting::SelfStamina { strength } => {
            stamina.recover(f64::from(multiplier.scale(strength)));
        }
        PowerTargeting::SelfStatus { status } => {
            // Granted once this observer has settled the cast's own costs.
            commands.trigger(ConfirmedStatusCast {
                caster: trigger.caster,
                power: trigger.power,
                status,
                strength: *multiplier,
            });
        }
        PowerTargeting::Projectile {
            damage,
            speed_mps,
            travel_m,
            ..
        } => {
            let (origin, direction) = match trigger.aim {
                CastAim::Heading(heading) => {
                    (power_release_point(transform.translation, heading), heading)
                }
                CastAim::Crosshair | CastAim::Caster | CastAim::Surroundings => {
                    crosshair_release(&spatial, &cameras, trigger.caster, transform, travel_m)
                }
            };
            spawn_power_projectile(
                &mut commands,
                visuals
                    .as_ref()
                    .and_then(|scenes| scenes.get(trigger.power)),
                trigger.caster,
                area,
                origin,
                direction,
                PowerShot {
                    power: trigger.power,
                    damage: multiplier.scale(damage),
                    speed_mps,
                    travel_m,
                },
            );
        }
        PowerTargeting::OutwardPulse {
            damage, radius_m, ..
        } => {
            commands.trigger(PulseReleased {
                caster: trigger.caster,
                power: trigger.power,
                area,
                origin: transform.translation,
                damage: multiplier.scale(damage),
                radius_m,
            });
        }
    }
    if let Some(statuses) = statuses.as_deref_mut() {
        statuses.commit_reserved_uses(&trigger.status_uses);
    }
    if player.is_some() {
        commands.trigger(PowerCast {
            power: trigger.power,
        });
    }
}

fn maintain(
    dialogue: Res<Dialogue>,
    mut players: Query<(&mut CastCycle, Option<&mut ActorStatuses>), With<Player>>,
) {
    if !dialogue.is_open() {
        return;
    }
    for (mut cycle, mut statuses) in &mut players {
        if cycle.is_casting() {
            let released = cycle.take_status_uses();
            if let Some(statuses) = statuses.as_deref_mut() {
                statuses.release_reservations(&released);
            }
        }
    }
}

fn start_player_cast(
    powers: Res<Powers>,
    catalog: Option<Res<Statuses>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    movement: Res<MovementInput>,
    menu: Option<Res<PlayerMenu>>,
    mut players: Query<
        (
            &Player,
            &Dodge,
            &Stamina,
            &MovementCosts,
            &AttributeRanks,
            &Uumma,
            (&KnownPowers, Option<&SkillModifiers>),
            &mut CastCycle,
            (Option<&StatusProfile>, Option<&mut ActorStatuses>),
            Has<Aiming>,
            Option<&RangedCycle>,
            Option<&WeaponAttack>,
            Option<&BlockStance>,
            Option<&DrinkCycle>,
            Option<&crate::player::Petting>,
        ),
        Without<Dead>,
    >,
) {
    let Ok((
        player,
        dodge,
        stamina,
        costs,
        ranks,
        uumma,
        (known, modifiers),
        mut cycle,
        (profile, statuses),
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
    let busy = cycle.is_casting()
        || aiming
        || block.is_some_and(|block| block.prevents_action())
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
    let Some(power) = known.active() else {
        return;
    };
    try_start_cast(
        &powers,
        ranks,
        uumma,
        power,
        CastAim::Crosshair,
        modifiers,
        &power_cast_context(player),
        catalog.as_deref(),
        profile,
        statuses,
        &mut cycle,
    );
}

/// Run every cast underway, the player's and each [`PowerCaster`]'s alike.
/// A dodge or raised guard cancels one for free; damage never does.
fn advance_casts(
    time: Res<Time>,
    powers: Res<Powers>,
    mut casters: Query<
        (
            Entity,
            &mut CastCycle,
            Option<&Dodge>,
            Option<&BlockStance>,
            Option<&mut ActorStatuses>,
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    for (caster, mut cycle, dodge, block, statuses) in &mut casters {
        // Read before taking, so an idle cycle is never marked changed.
        if !cycle.is_casting() {
            continue;
        }
        let CastCycle::Casting {
            power,
            aim,
            elapsed,
            duration,
            cost,
            status_uses,
        } = std::mem::take(&mut *cycle)
        else {
            continue;
        };
        let cancelled =
            dodge.is_some_and(Dodge::active) || block.is_some_and(|block| block.prevents_action());
        if cancelled || powers.get(power).is_err() {
            // Only a cancellation derefs the statuses mutably, so casting
            // frames alone never mark them changed.
            if let Some(mut statuses) = statuses {
                statuses.release_reservations(&status_uses);
            }
            continue;
        }
        let elapsed = elapsed + time.delta_secs();
        if elapsed < duration {
            *cycle = CastCycle::Casting {
                power,
                aim,
                elapsed,
                duration,
                cost,
                status_uses,
            };
            continue;
        }
        commands.trigger(FinishCast {
            caster,
            power,
            aim,
            cost,
            status_uses,
        });
    }
}

/// Start `power_id` if the caster meets its minimum Focus and can pay for it.
/// `projectile_aim` is what a projectile commits to; other Powers target the caster.
fn try_start_cast(
    powers: &Powers,
    ranks: &AttributeRanks,
    uumma: &Uumma,
    power_id: ContentId,
    projectile_aim: CastAim,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
    catalog: Option<&Statuses>,
    profile: Option<&StatusProfile>,
    statuses: Option<Mut<'_, ActorStatuses>>,
    cycle: &mut CastCycle,
) {
    let Ok(definition) = powers.get(power_id) else {
        return;
    };
    // Never charge an actor for a status it cannot carry.
    if let PowerTargeting::SelfStatus { status } = definition.targeting {
        let granted = catalog.and_then(|catalog| catalog.get(status));
        let carries = statuses.is_some()
            && granted
                .zip(profile)
                .is_some_and(|(granted, profile)| profile.ineligibility(granted).is_none());
        if !carries {
            return;
        }
    }
    // A discount never waives the minimum Focus.
    if ranks.rank(AttributeId::Focus) < definition.min_focus {
        return;
    }
    let quote = quote_power_cost(definition, modifiers, context, statuses.as_deref(), catalog);
    if uumma.current() < quote.cost {
        return;
    }
    // Reserve together or not at all: a failed reservation starts no cast
    // and spends nothing. This is the first mutable touch of the statuses,
    // after the Focus and affordability refusals above.
    if let Some(mut statuses) = statuses
        && !statuses.reserve_uses(&quote.status_uses)
    {
        return;
    }
    *cycle = CastCycle::Casting {
        power: power_id,
        aim: match definition.targeting {
            PowerTargeting::SelfHeal { .. }
            | PowerTargeting::SelfStamina { .. }
            | PowerTargeting::SelfStatus { .. } => CastAim::Caster,
            PowerTargeting::Projectile { .. } => projectile_aim,
            PowerTargeting::OutwardPulse { .. } => CastAim::Surroundings,
        },
        elapsed: 0.0,
        duration: definition.cast_s / ranks.weapon_speed(),
        cost: quote.cost,
        status_uses: quote.status_uses,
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
            ActorCapability, ActorKind, ItemKind, Items, ModifierPolicy, SkillBuilder,
            SkillCondition, SkillModifierTarget, SkillsBuilder, StatusCombinationPolicy,
            StatusDefinition, StatusDirection, StatusGroupDefinition, StatusQuantity,
            StatusReapplicationPolicy, StatusRecipient, StatusStrength, StatusTriggerEvent,
            StatusUnit, test_conditional_modifier, test_powers, test_requirement, test_statuses,
        },
        equipment::{Equipment, EquipmentSlot},
        inventory::{Inventory, InventoryNotice},
        player::{DODGE_KEY, Dodge, Pace, PlayerWorldExt as _, input, movement, sync_defense},
        ranged::{RangedPhase, RangedPlugin, RangedShot},
        skills::{SkillContext, SkillModifiers, SkillRanks},
        statuses::{StatusProfile, StatusRejection, StatusSourceKey, StatusesPlugin},
        test_app::{
            base_app, finish_app, spawn_player, spawn_primary_window, spawn_static_floor,
            step_until,
        },
        weapon::{Hand, WeaponPlugin, WeaponStance},
    };
    use avian3d::prelude::{Collider, RigidBody};
    use std::time::Duration;

    const STEP: Duration = Duration::from_millis(50);
    const HEAL: ContentId = ContentId::new("heal");
    const CRYSTAL_BOLT: ContentId = ContentId::new("crystal_bolt");
    const CRYSTALLINE_WARD: ContentId = ContentId::new("crystalline_ward");
    const SECOND_WIND: ContentId = ContentId::new("second_wind");
    const MENDING: ContentId = ContentId::new("mending");
    const FROST_PULSE: ContentId = ContentId::new("frost_pulse");
    const RIME_BOLT: ContentId = ContentId::new("rime_bolt");
    const CRYSTAL_LANCE: ContentId = ContentId::new("crystal_lance");
    const NEXT_CAST_DISCOUNT: ContentId = ContentId::new("next_cast_discount");

    fn powers_test_app() -> (App, Entity) {
        let mut app = base_app(STEP);
        app.insert_resource(test_statuses().clone())
            .insert_resource(crate::world::WorldLayout::SmokeArena)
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
                StatusesPlugin,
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
        match app.world().actor_data::<CastCycle>() {
            CastCycle::Casting { cost, .. } => *cost,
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

    fn test_source_key(player: Entity, effect_id: ContentId) -> StatusSourceKey {
        StatusSourceKey {
            effect_id,
            grant_id: ContentId::new("test_grant"),
            source_actor: player,
        }
    }

    /// Admit one test grant directly, independent of any learned perk.
    fn admit_grant(
        app: &mut App,
        player: Entity,
        catalog: &Statuses,
        effect_id: ContentId,
    ) -> StatusInstanceId {
        let definition = catalog.get(effect_id).expect("test effect exists");
        let group = catalog.group(definition.group).expect("test group exists");
        app.world_mut()
            .get_mut::<ActorStatuses>(player)
            .expect("player statuses")
            .admit(definition, group, test_source_key(player, effect_id))
            .expect("test grant admitted")
    }

    fn grant_shipped_discount(app: &mut App, player: Entity) -> StatusInstanceId {
        let catalog = app.world().resource::<Statuses>().clone();
        admit_grant(app, player, &catalog, NEXT_CAST_DISCOUNT)
    }

    fn actor_statuses(app: &App, player: Entity) -> &ActorStatuses {
        app.world()
            .get::<ActorStatuses>(player)
            .expect("player statuses")
    }

    fn use_state(
        app: &App,
        player: Entity,
        instance: StatusInstanceId,
    ) -> Option<(Option<u32>, u32)> {
        actor_statuses(app, player)
            .instance(instance)
            .map(|live| (live.remaining_uses, live.reserved_uses))
    }

    /// Catalog base Heal cost and its price under a percent-decrease effect.
    fn heal_prices(app: &App, catalog: &Statuses, effect_id: ContentId) -> (f64, f64) {
        let base = f64::from(
            app.world()
                .resource::<Powers>()
                .get(HEAL)
                .expect("heal definition")
                .cost,
        );
        let amount = f64::from(
            catalog
                .get(effect_id)
                .expect("discount effect")
                .strength
                .amount,
        );
        (base, base * (1.0 - amount / 100.0))
    }

    fn player_quote(app: &App) -> PowerCostQuote {
        let world = app.world();
        let context = power_cast_context(world.actor_data::<Player>());
        let definition = world
            .resource::<Powers>()
            .get(
                world
                    .actor_data::<KnownPowers>()
                    .active()
                    .expect("active power"),
            )
            .expect("active power definition");
        quote_power_cost(
            definition,
            Some(world.actor_data::<SkillModifiers>()),
            &context,
            Some(world.actor_data::<ActorStatuses>()),
            Some(world.resource::<Statuses>()),
        )
    }

    fn preview_quote_repeatedly(
        app: &App,
        player: Entity,
        expected_cost: f64,
        instance: StatusInstanceId,
    ) {
        let before = uumma_current(app, player);
        let state_before = use_state(app, player, instance);
        for _ in 0..3 {
            let quote = player_quote(app);
            assert_eq!(quote.cost, expected_cost, "preview price");
            assert_eq!(quote.status_uses, [instance], "preview contributors");
        }
        assert_eq!(
            use_state(app, player, instance),
            state_before,
            "previews reserve and spend nothing"
        );
        assert_eq!(uumma_current(app, player), before);
    }

    fn freeze_uumma_pool(app: &mut App, player: Entity, amount: f64) {
        let mut entity = app.world_mut().entity_mut(player);
        let mut uumma = entity.get_mut::<Uumma>().expect("uumma");
        uumma.set_rate(0.0);
        uumma.set_current(amount);
    }

    fn set_focus_rank(app: &mut App, rank: u8) {
        *app.world_mut().actor_data_mut::<AttributeRanks>() =
            AttributeRanks::default().with_rank(AttributeId::Focus, rank);
        app.update();
    }

    fn start_cast_at_quote(app: &mut App, player: Entity, amount: f64, expected_cost: f64) {
        set_uumma(app, player, amount);
        press_key(app, KeyCode::KeyQ);
        assert!(
            app.world().actor_data::<CastCycle>().is_casting(),
            "cast starts at the quote"
        );
        assert_eq!(quoted_cost(app), expected_cost, "retained quote");
        assert_eq!(
            uumma_current(app, player),
            amount,
            "no Uumma is spent at cast start"
        );
    }

    fn settle_after_dodge(app: &mut App) {
        step_until(app, 60, |world| {
            !world.actor_data::<Dodge>().active()
                && world.actor_data::<Player>().velocity.x == 0.0
                && world.actor_data::<Player>().velocity.z == 0.0
        });
    }

    fn test_discount_group(
        id: &str,
        unit: StatusUnit,
        combination: StatusCombinationPolicy,
        reapplication: StatusReapplicationPolicy,
        max_instances: u32,
        max_magnitude: f32,
    ) -> StatusGroupDefinition {
        StatusGroupDefinition {
            id: ContentId::new(id),
            quantity: StatusQuantity::PowerCost,
            direction: StatusDirection::Decrease,
            unit,
            combination,
            reapplication,
            max_instances,
            min_magnitude: None,
            max_magnitude,
        }
    }

    fn test_discount_status(
        id: &str,
        group_id: &str,
        unit: StatusUnit,
        amount: f32,
        duration_s: Option<f32>,
        cooldown_s: Option<f32>,
    ) -> StatusDefinition {
        StatusDefinition {
            id: ContentId::new(id),
            name: id.into(),
            description: format!("Test discount {id}."),
            group: ContentId::new(group_id),
            trigger: StatusTriggerEvent::ConfirmedHit,
            conditions: Vec::new(),
            recipient: StatusRecipient::SourceActor,
            eligible_actors: vec![ActorKind::Player],
            required_capabilities: vec![ActorCapability::Casting],
            strength: StatusStrength {
                direction: StatusDirection::Decrease,
                amount,
                unit,
            },
            duration_s,
            uses: Some(1),
            cooldown_s,
        }
    }

    fn admit_local(
        statuses: &mut ActorStatuses,
        catalog: &Statuses,
        effect_id: &str,
        grant_id: &str,
        source: u64,
    ) -> StatusInstanceId {
        let effect = ContentId::new(effect_id);
        let definition = catalog.get(effect).expect("test effect exists");
        let group = catalog.group(definition.group).expect("test group exists");
        statuses
            .admit(
                definition,
                group,
                StatusSourceKey {
                    effect_id: effect,
                    grant_id: ContentId::new(grant_id),
                    source_actor: Entity::from_bits(source),
                },
            )
            .expect("test grant admitted")
    }

    #[test]
    fn status_discount_survives_refresh_dodge_and_cooldown_into_a_full_price_cast() {
        let (mut app, player) = powers_test_app();
        // Heal at a minimum Focus a valid lower rank can fall short of, so
        // the Focus gate can be exercised around the discount.
        let gated_heal: Powers = ron::from_str(
            r#"[
                (
                    id: "heal",
                    name: "Heal",
                    targeting: SelfHeal(strength: 30),
                    cost: 40,
                    cast_s: 1.0,
                    min_focus: 20,
                ),
            ]"#,
        )
        .expect("gated Heal catalog");
        app.insert_resource(gated_heal);
        set_active_power(&mut app, Some(HEAL));
        let catalog = app.world().resource::<Statuses>().clone();
        let (base, discounted) = heal_prices(&app, &catalog, NEXT_CAST_DISCOUNT);
        let definition = catalog.get(NEXT_CAST_DISCOUNT).expect("discount effect");
        let uses = definition.uses.expect("limited discount");
        let cooldown_s = f64::from(definition.cooldown_s.expect("discount cooldown"));
        let min_focus = app
            .world()
            .resource::<Powers>()
            .get(HEAL)
            .expect("heal definition")
            .min_focus;
        freeze_uumma_pool(&mut app, player, discounted);

        // Grant, then refresh the same charge: still one instance, full budget.
        let instance = grant_shipped_discount(&mut app, player);
        assert_eq!(use_state(&app, player, instance), Some((Some(uses), 0)));
        let refreshed = grant_shipped_discount(&mut app, player);
        assert_eq!(refreshed, instance, "refresh reuses the live instance");
        assert_eq!(use_state(&app, player, instance), Some((Some(uses), 0)));
        preview_quote_repeatedly(&app, player, discounted, instance);

        // A discount never waives minimum Focus, and the failed start is free.
        // Changing ranks re-derives pool recovery, so re-freeze the pool to
        // keep later balances exact payments.
        set_focus_rank(&mut app, min_focus - 1);
        freeze_uumma_pool(&mut app, player, discounted);
        press_key(&mut app, KeyCode::KeyQ);
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(use_state(&app, player, instance), Some((Some(uses), 0)));
        assert_eq!(uumma_current(&app, player), discounted);
        set_focus_rank(&mut app, min_focus);
        freeze_uumma_pool(&mut app, player, discounted);

        // Start reserves without spending; a concurrent quote sees full price.
        start_cast_at_quote(&mut app, player, discounted, discounted);
        assert_eq!(use_state(&app, player, instance), Some((Some(uses), 1)));
        let concurrent = player_quote(&app);
        assert_eq!(concurrent.cost, base, "reserved discount cannot be reused");
        assert!(concurrent.status_uses.is_empty());

        // Dodge cancels: reservation released, nothing spent.
        press_key(&mut app, DODGE_KEY);
        app.update();
        assert!(!app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(use_state(&app, player, instance), Some((Some(uses), 0)));
        assert_eq!(uumma_current(&app, player), discounted);
        settle_after_dodge(&mut app);

        // Retry pays the quoted price and commits the charge into cooldown.
        start_cast_at_quote(&mut app, player, discounted, discounted);
        step_until(&mut app, 80, |world| {
            !world.actor_data::<CastCycle>().is_casting()
        });
        assert_eq!(uumma_current(&app, player), 0.0, "exact discounted payment");
        assert!(actor_statuses(&app, player).instances().is_empty());
        let key = test_source_key(player, NEXT_CAST_DISCOUNT);
        let cooling = actor_statuses(&app, player)
            .cooldown_remaining(&key)
            .expect("cooldown started on last use");
        assert!(
            (cooldown_s - 0.11..=cooldown_s).contains(&cooling),
            "cooldown {cooling} starts at the catalog {cooldown_s}"
        );
        let denied = {
            let definition = catalog.get(NEXT_CAST_DISCOUNT).expect("discount effect");
            let group = catalog.group(definition.group).expect("discount group");
            app.world_mut()
                .get_mut::<ActorStatuses>(player)
                .expect("player statuses")
                .admit(definition, group, key)
        };
        assert_eq!(denied, Err(StatusRejection::SourceCoolingDown));

        // Once the cooldown lapses the next cast is ordinary full price.
        step_until(&mut app, 240, |world| {
            world
                .get::<ActorStatuses>(world.player_entity())
                .expect("player statuses")
                .cooldown_remaining(&key)
                .is_none()
        });
        start_cast_at_quote(&mut app, player, base, base);
        assert!(
            matches!(
                app.world().actor_data::<CastCycle>(),
                CastCycle::Casting {
                    status_uses,
                    ..
                } if status_uses.is_empty()
            ),
            "full-price cast reserves no status use"
        );
        step_until(&mut app, 80, |world| {
            !world.actor_data::<CastCycle>().is_casting()
        });
        assert_eq!(uumma_current(&app, player), 0.0, "exact catalog payment");
        assert!(actor_statuses(&app, player).instances().is_empty());
        assert_eq!(actor_statuses(&app, player).cooldown_remaining(&key), None);
    }

    #[test]
    fn failed_payment_releases_the_status_reservation_without_spending() {
        let (mut app, player) = powers_test_app();
        set_active_power(&mut app, Some(HEAL));
        let catalog = app.world().resource::<Statuses>().clone();
        let (_, discounted) = heal_prices(&app, &catalog, NEXT_CAST_DISCOUNT);
        freeze_uumma_pool(&mut app, player, discounted);
        let instance = grant_shipped_discount(&mut app, player);
        start_cast_at_quote(&mut app, player, discounted, discounted);
        assert_eq!(
            use_state(&app, player, instance).map(|(_, reserved)| reserved),
            Some(1)
        );

        // The pool drops below the quote mid-cast: completion must fail
        // without spending Uumma or the charge.
        let short = discounted - 1.0;
        set_uumma(&mut app, player, short);
        step_until(&mut app, 80, |world| {
            !world.actor_data::<CastCycle>().is_casting()
        });
        assert_eq!(uumma_current(&app, player), short);
        assert_eq!(
            use_state(&app, player, instance).map(|(_, reserved)| reserved),
            Some(0),
            "failed payment releases the reservation"
        );
        let key = test_source_key(player, NEXT_CAST_DISCOUNT);
        assert_eq!(actor_statuses(&app, player).cooldown_remaining(&key), None);
    }

    #[test]
    fn expiry_during_a_cast_preserves_the_quoted_price_without_a_cooldown() {
        let (mut app, player) = powers_test_app();
        set_active_power(&mut app, Some(HEAL));
        let effect = ContentId::new("timed_discount");
        let catalog = Statuses {
            groups: vec![test_discount_group(
                "timed_discount_group",
                StatusUnit::Percent,
                StatusCombinationPolicy::Strongest,
                StatusReapplicationPolicy::Refresh,
                1,
                50.0,
            )],
            statuses: vec![test_discount_status(
                "timed_discount",
                "timed_discount_group",
                StatusUnit::Percent,
                25.0,
                Some(0.3),
                Some(6.0),
            )],
        };
        app.insert_resource(catalog.clone());
        let (_, discounted) = heal_prices(&app, &catalog, effect);
        freeze_uumma_pool(&mut app, player, discounted);
        let instance = admit_grant(&mut app, player, &catalog, effect);
        start_cast_at_quote(&mut app, player, discounted, discounted);

        step_until(&mut app, 60, |world| {
            world
                .get::<ActorStatuses>(world.player_entity())
                .expect("player statuses")
                .instance(instance)
                .is_none()
                && world.actor_data::<CastCycle>().is_casting()
        });
        assert_eq!(quoted_cost(&app), discounted, "quote survives expiry");
        assert_eq!(uumma_current(&app, player), discounted);

        step_until(&mut app, 80, |world| {
            !world.actor_data::<CastCycle>().is_casting()
        });
        assert_eq!(uumma_current(&app, player), 0.0, "quoted price still paid");
        let key = test_source_key(player, effect);
        assert_eq!(
            actor_statuses(&app, player).cooldown_remaining(&key),
            None,
            "unused expiry starts no cooldown"
        );
    }

    #[test]
    fn replacement_during_a_cast_preserves_the_quote_and_never_debits_the_successor() {
        let (mut app, player) = powers_test_app();
        set_active_power(&mut app, Some(HEAL));
        let first_effect = ContentId::new("first_discount");
        let second_effect = ContentId::new("second_discount");
        let catalog = Statuses {
            groups: vec![test_discount_group(
                "replaceable_discount",
                StatusUnit::Percent,
                StatusCombinationPolicy::Strongest,
                StatusReapplicationPolicy::Replace,
                1,
                80.0,
            )],
            statuses: vec![
                test_discount_status(
                    "first_discount",
                    "replaceable_discount",
                    StatusUnit::Percent,
                    25.0,
                    None,
                    Some(6.0),
                ),
                test_discount_status(
                    "second_discount",
                    "replaceable_discount",
                    StatusUnit::Percent,
                    10.0,
                    None,
                    Some(6.0),
                ),
            ],
        };
        app.insert_resource(catalog.clone());
        let (_, first_price) = heal_prices(&app, &catalog, first_effect);
        let (_, second_price) = heal_prices(&app, &catalog, second_effect);
        freeze_uumma_pool(&mut app, player, first_price);
        let first = admit_grant(&mut app, player, &catalog, first_effect);
        start_cast_at_quote(&mut app, player, first_price, first_price);

        let second = admit_grant(&mut app, player, &catalog, second_effect);
        assert_ne!(first, second);
        assert_eq!(use_state(&app, player, first), None, "predecessor retired");
        assert_eq!(
            use_state(&app, player, second),
            Some((Some(1), 0)),
            "successor live and unreserved"
        );

        step_until(&mut app, 80, |world| {
            !world.actor_data::<CastCycle>().is_casting()
        });
        assert_eq!(uumma_current(&app, player), 0.0, "first quote still paid");
        assert_eq!(
            use_state(&app, player, second),
            Some((Some(1), 0)),
            "successor neither debited nor cooled down by the cast"
        );
        assert_eq!(
            actor_statuses(&app, player)
                .cooldown_remaining(&test_source_key(player, second_effect)),
            None
        );
        let next = player_quote(&app);
        assert_eq!(next.cost, second_price);
        assert_eq!(next.status_uses, [second]);
    }

    #[test]
    fn quote_reserves_only_the_strongest_winner_not_the_suppressed_runner_up() {
        let catalog = Statuses {
            groups: vec![test_discount_group(
                "strongest_discount",
                StatusUnit::Percent,
                StatusCombinationPolicy::Strongest,
                StatusReapplicationPolicy::Accumulate,
                2,
                80.0,
            )],
            statuses: vec![
                test_discount_status(
                    "strong_discount",
                    "strongest_discount",
                    StatusUnit::Percent,
                    30.0,
                    None,
                    Some(6.0),
                ),
                test_discount_status(
                    "weak_discount",
                    "strongest_discount",
                    StatusUnit::Percent,
                    20.0,
                    None,
                    Some(6.0),
                ),
            ],
        };
        let mut statuses = ActorStatuses::default();
        let winner = admit_local(&mut statuses, &catalog, "strong_discount", "g", 1);
        let runner_up = admit_local(&mut statuses, &catalog, "weak_discount", "g", 2);
        let powers = test_powers();
        let heal = powers.get(HEAL).expect("heal definition");
        let base = f64::from(heal.cost);

        let quote = quote_power_cost(
            heal,
            None,
            &SkillContext::default(),
            Some(&statuses),
            Some(&catalog),
        );
        assert!((quote.cost - base * 0.7).abs() < 1e-9);
        assert_eq!(quote.status_uses, [winner]);

        assert!(statuses.reserve_uses(&quote.status_uses));
        statuses.commit_reserved_uses(&quote.status_uses);
        assert!(statuses.instance(winner).is_none());
        let runner = statuses.instance(runner_up).expect("runner-up live");
        assert_eq!(runner.remaining_uses, Some(1));
        assert_eq!(runner.reserved_uses, 0, "suppressed use remains unspent");
    }

    #[test]
    fn quote_prunes_a_use_made_redundant_by_the_zero_floor() {
        let catalog = Statuses {
            groups: vec![
                test_discount_group(
                    "free_cast",
                    StatusUnit::Percent,
                    StatusCombinationPolicy::Strongest,
                    StatusReapplicationPolicy::Accumulate,
                    1,
                    100.0,
                ),
                test_discount_group(
                    "flat_cut",
                    StatusUnit::Flat,
                    StatusCombinationPolicy::Additive,
                    StatusReapplicationPolicy::Accumulate,
                    1,
                    10.0,
                ),
            ],
            statuses: vec![
                test_discount_status(
                    "free_cast_effect",
                    "free_cast",
                    StatusUnit::Percent,
                    100.0,
                    None,
                    None,
                ),
                test_discount_status(
                    "flat_cut_effect",
                    "flat_cut",
                    StatusUnit::Flat,
                    5.0,
                    None,
                    None,
                ),
            ],
        };
        let mut statuses = ActorStatuses::default();
        let free = admit_local(&mut statuses, &catalog, "free_cast_effect", "g", 1);
        let flat = admit_local(&mut statuses, &catalog, "flat_cut_effect", "g", 2);
        let powers = test_powers();
        let heal = powers.get(HEAL).expect("heal definition");

        let quote = quote_power_cost(
            heal,
            None,
            &SkillContext::default(),
            Some(&statuses),
            Some(&catalog),
        );
        assert_eq!(quote.cost, 0.0);
        assert_eq!(
            quote.status_uses,
            [free],
            "the flat cut cannot change a floored price, so it stays unspent"
        );

        assert!(statuses.reserve_uses(&quote.status_uses));
        statuses.commit_reserved_uses(&quote.status_uses);
        assert!(statuses.instance(free).is_none());
        let redundant = statuses.instance(flat).expect("redundant use live");
        assert_eq!(redundant.remaining_uses, Some(1));
        assert_eq!(redundant.reserved_uses, 0);
    }

    #[test]
    fn quote_ignores_statuses_for_other_quantities() {
        // The per-frame HUD quote takes the no-PowerCost fast path here:
        // a movement slow must price the Power at its catalog cost and
        // reserve nothing.
        let mut slow_group = test_discount_group(
            "movement_slow",
            StatusUnit::Percent,
            StatusCombinationPolicy::Additive,
            StatusReapplicationPolicy::Accumulate,
            2,
            50.0,
        );
        slow_group.quantity = StatusQuantity::MovementSpeed;
        let mut slow = test_discount_status(
            "movement_slow_effect",
            "movement_slow",
            StatusUnit::Percent,
            30.0,
            Some(4.0),
            None,
        );
        slow.uses = None;
        slow.required_capabilities = vec![ActorCapability::Movement];
        let catalog = Statuses {
            groups: vec![slow_group],
            statuses: vec![slow],
        };
        let mut statuses = ActorStatuses::default();
        admit_local(&mut statuses, &catalog, "movement_slow_effect", "g", 1);
        let powers = test_powers();
        let heal = powers.get(HEAL).expect("heal definition");

        let quote = quote_power_cost(
            heal,
            None,
            &SkillContext::default(),
            Some(&statuses),
            Some(&catalog),
        );
        assert_eq!(quote.cost, f64::from(heal.cost));
        assert!(quote.status_uses.is_empty());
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
        for power in [HEAL, CRYSTAL_BOLT, FROST_PULSE] {
            let (mut app, player) = powers_test_app();
            let min_focus = definition(&app, power).min_focus;
            set_focus_rank(&mut app, min_focus);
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
        app.insert_resource(PowerVisuals([(CRYSTAL_BOLT, scene.clone())].into()));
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

    /// A living foe the player's Powers can hurt and slow, `distance_m` in front.
    fn spawn_foe(app: &mut App, distance_m: f32) -> Entity {
        app.world_mut()
            .spawn((
                crate::enemy::Enemy,
                RigidBody::Static,
                Collider::capsule(0.4, 1.2),
                Transform::from_xyz(0.0, 1.0, distance_m),
                Health::new(500.0),
                Defense(8),
                HealthRecovery::character(10.0),
                StatusProfile::new(ActorKind::Enemy, [ActorCapability::Movement]),
                ActorStatuses::default(),
            ))
            .id()
    }

    /// Select `power` at its minimum Focus with a full, unrecovering pool.
    fn ready_power(app: &mut App, player: Entity, power: ContentId) -> PowerDefinition {
        let power = definition(app, power);
        set_focus_rank(app, power.min_focus);
        set_active_power(app, Some(power.id));
        freeze_uumma_pool(app, player, f64::from(power.cost) * 10.0);
        power
    }

    /// Cast the active Power to completion and let anything it threw land.
    fn cast_and_land(app: &mut App) {
        press_key(app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        step_until(app, 80, |world| {
            !world.actor_data::<CastCycle>().is_casting()
        });
        step_until(app, 80, |world| {
            world.query::<&RangedShot>().iter(world).next().is_none()
        });
    }

    fn missing_health(app: &App, actor: Entity) -> f64 {
        let health = app.world().get::<Health>(actor).expect("health");
        health.maximum() - health.current()
    }

    /// Fraction of ordinary speed `actor` moves at under its active statuses.
    fn speed_factor(app: &App, actor: Entity) -> f64 {
        actor_statuses(app, actor)
            .movement_adjustment(app.world().resource::<Statuses>())
            .0
    }

    fn slow_of(app: &App, power: &PowerDefinition) -> StatusDefinition {
        let status = power
            .targeting
            .on_hit_status()
            .expect("the Power slows on hit");
        app.world()
            .resource::<Statuses>()
            .get(status)
            .expect("shipped status")
            .clone()
    }

    /// Damage `power` deals the harness foe at the player's current Focus.
    fn expected_damage(app: &App, power: &PowerDefinition) -> f64 {
        let (PowerTargeting::Projectile { damage, .. }
        | PowerTargeting::OutwardPulse { damage, .. }) = power.targeting
        else {
            panic!("{} deals no damage", power.name);
        };
        let strength = *app.world().actor_data::<PowerStrengthMultiplier>();
        f64::from(crate::combat::mitigated_damage(strength.scale(damage), 8))
    }

    #[test]
    fn frost_pulse_strikes_and_slows_everyone_it_reaches() {
        let (mut app, player) = powers_test_app();
        let pulse = ready_power(&mut app, player, FROST_PULSE);
        let PowerTargeting::OutwardPulse { radius_m, .. } = pulse.targeting else {
            panic!("Frost Pulse is an outward pulse");
        };
        let ahead = spawn_foe(&mut app, radius_m * 0.6);
        let behind = spawn_foe(&mut app, -radius_m * 0.6);
        let distant = spawn_foe(&mut app, radius_m + 1.0);
        // Friends in reach are struck like anyone else.
        let civilian = spawn_foe(&mut app, 0.0);
        app.world_mut()
            .entity_mut(civilian)
            .remove::<crate::enemy::Enemy>()
            .insert(Transform::from_xyz(radius_m * 0.6, 1.0, 0.0));
        let guard = spawn_foe(&mut app, 0.0);
        app.world_mut().entity_mut(guard).insert((
            crate::guard::GuardPost::West,
            Transform::from_xyz(-radius_m * 0.6, 1.0, 0.0),
        ));
        // Within reach, but behind a wall.
        let sheltered = spawn_foe(&mut app, 0.0);
        let corner = Vec3::new(1.0, 0.0, 1.0).normalize() * radius_m;
        app.world_mut()
            .entity_mut(sheltered)
            .insert(Transform::from_translation(corner * 0.9 + Vec3::Y));
        app.world_mut().spawn((
            crate::world::AreaTerrain,
            RigidBody::Static,
            Collider::cuboid(1.6, 4.0, 0.1),
            Transform::from_translation(corner * 0.6 + Vec3::Y)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4)),
        ));
        app.update();

        cast_and_land(&mut app);

        let expected = expected_damage(&app, &pulse);
        let slowed = 1.0 - f64::from(slow_of(&app, &pulse).strength.amount) / 100.0;
        for (struck, who) in [
            (ahead, "a foe ahead"),
            (behind, "a foe behind"),
            (civilian, "a civilian"),
            (guard, "a peaceful guard"),
        ] {
            assert_eq!(missing_health(&app, struck), expected, "{who}");
            assert!((speed_factor(&app, struck) - slowed).abs() < 1e-6, "{who}");
        }
        for (spared, why) in [
            (player, "the caster"),
            (distant, "out of range"),
            (sheltered, "behind cover"),
        ] {
            assert_eq!(missing_health(&app, spared), 0.0, "{why}");
            assert!(actor_statuses(&app, spared).is_empty(), "{why}");
        }
        app.update();
        assert_eq!(
            missing_health(&app, ahead),
            expected,
            "recovery wait restarted"
        );
    }

    #[test]
    fn caster_pulse_harms_the_player_and_its_allies_but_not_itself() {
        let (mut app, player, caster, target) = duel(FROST_PULSE);
        let pulse = definition(&app, FROST_PULSE);
        let ranks = AttributeRanks::default().with_rank(AttributeId::Focus, pulse.min_focus);
        app.world_mut()
            .entity_mut(caster)
            .insert((ranks, Transform::from_translation(target + Vec3::Z * 2.0)));
        app.update();
        let ally = spawn_foe(&mut app, 0.0);
        app.world_mut()
            .entity_mut(ally)
            .insert(Transform::from_translation(target + Vec3::Z * 4.0));
        app.update();
        let before = health_of(&app, player);

        request(&mut app, caster, FROST_PULSE, Dir3::Z);
        assert_eq!(
            app.world()
                .get::<CastCycle>(caster)
                .and_then(CastCycle::aim),
            Some(CastAim::Surroundings)
        );
        step_until(&mut app, 40, |world| !is_casting(world, caster));

        assert!(health_of(&app, player) < before);
        assert!(speed_factor(&app, player) < 1.0);
        assert!(missing_health(&app, ally) > 0.0);
        assert_eq!(missing_health(&app, caster), 0.0);
    }

    #[test]
    fn rime_bolt_slow_accumulates_to_its_group_cap_and_expires() {
        let (mut app, player) = powers_test_app();
        let rime = ready_power(&mut app, player, RIME_BOLT);
        let slow = slow_of(&app, &rime);
        let foe = spawn_foe(&mut app, 5.0);
        let group = *app
            .world()
            .resource::<Statuses>()
            .group(slow.group)
            .expect("shipped slow group");
        app.update();

        cast_and_land(&mut app);
        assert_eq!(missing_health(&app, foe), expected_damage(&app, &rime));
        let single = f64::from(slow.strength.amount) / 100.0;
        assert!((speed_factor(&app, foe) - (1.0 - single)).abs() < 1e-6);
        assert_eq!(
            actor_statuses(&app, foe).instances()[0].key,
            StatusSourceKey {
                effect_id: slow.id,
                grant_id: RIME_BOLT,
                source_actor: player,
            }
        );

        cast_and_land(&mut app);
        let cap = f64::from(group.max_magnitude) / 100.0;
        assert_eq!(actor_statuses(&app, foe).instances().len(), 2);
        assert!((speed_factor(&app, foe) - (1.0 - (2.0 * single).min(cap))).abs() < 1e-6);

        let duration = Duration::from_secs_f32(slow.duration_s.expect("timed slow"));
        let ticks = u32::try_from(duration.as_millis() / STEP.as_millis()).expect("few ticks");
        for _ in 0..=ticks {
            app.update();
        }
        assert!(actor_statuses(&app, foe).is_empty(), "the slow wears off");
    }

    #[test]
    fn crystal_lance_outpaces_and_outhits_crystal_bolt() {
        let mut results = Vec::new();
        for power in [CRYSTAL_BOLT, CRYSTAL_LANCE] {
            let (mut app, player) = powers_test_app();
            ready_power(&mut app, player, power);
            // Compare both at one Focus, so only the Powers differ.
            let focus = definition(&app, CRYSTAL_LANCE).min_focus;
            set_focus_rank(&mut app, focus);
            let foe = spawn_foe(&mut app, 9.0);
            app.update();
            press_key(&mut app, KeyCode::KeyQ);
            step_until(&mut app, 80, |world| {
                world.query::<&RangedShot>().iter(world).next().is_some()
            });
            let mut flight_ticks = 0;
            while live_shots(&mut app) > 0 {
                flight_ticks += 1;
                assert!(flight_ticks < 80, "{power} never landed");
                app.update();
            }
            let power = definition(&app, power);
            assert_eq!(missing_health(&app, foe), expected_damage(&app, &power));
            results.push((flight_ticks, missing_health(&app, foe)));
        }
        let [(bolt_ticks, bolt_damage), (lance_ticks, lance_damage)] = results[..] else {
            panic!("two Powers were cast");
        };
        assert!(lance_ticks < bolt_ticks, "the lance flies faster");
        assert!(lance_damage > bolt_damage, "the lance hits harder");
    }

    /// [`ready_power`] at a Focus high enough that scaling strengthens the Power,
    /// whatever its minimum is tuned to. The caller sets the pool.
    fn ready_scaled_power(app: &mut App, player: Entity, power: ContentId) -> PowerDefinition {
        const STRENGTHENING_FOCUS: u8 = 60;
        let power = ready_power(app, player, power);
        set_focus_rank(app, power.min_focus.max(STRENGTHENING_FOCUS));
        power
    }

    /// Leave only hits and Powers able to move the player's health,
    /// with no protection window between hits.
    fn steady_health(app: &mut App, player: Entity) {
        app.world_mut()
            .entity_mut(player)
            .insert((HitProtection::new(0.0), HealthRecovery::character(0.0)));
    }

    fn set_health(app: &mut App, player: Entity, amount: f64) {
        app.world_mut()
            .get_mut::<Health>(player)
            .expect("health")
            .set_current(amount);
    }

    /// Cast the active Power, checking that only completion pays for it.
    fn cast_to_completion(app: &mut App, player: Entity, cost: f64) {
        let before = uumma_current(app, player);
        press_key(app, KeyCode::KeyQ);
        assert!(app.world().actor_data::<CastCycle>().is_casting());
        assert_eq!(uumma_current(app, player), before, "nothing spent mid-cast");
        step_until(app, 80, |world| {
            !world.actor_data::<CastCycle>().is_casting()
        });
        assert_eq!(uumma_current(app, player), before - cost);
    }

    /// The status `power` grants, scaled by the player's current Focus.
    fn scaled_self_status(app: &App, power: &PowerDefinition) -> StatusDefinition {
        let PowerTargeting::SelfStatus { status } = power.targeting else {
            panic!("{} grants a status", power.name);
        };
        let strength = *app.world().actor_data::<PowerStrengthMultiplier>();
        let authored = app
            .world()
            .resource::<Statuses>()
            .get(status)
            .expect("shipped status");
        let scaled = authored.scaled_by(strength);
        assert!(
            scaled.strength.amount > authored.strength.amount,
            "Focus scales the status"
        );
        scaled
    }

    fn duration_ticks(status: &StatusDefinition) -> u32 {
        let duration = Duration::from_secs_f32(status.duration_s.expect("timed status"));
        u32::try_from(duration.as_millis() / STEP.as_millis()).expect("few ticks")
    }

    fn kill(app: &mut App, player: Entity) {
        app.world_mut().write_message(Hit {
            source: player,
            target: player,
            damage: u16::MAX,
            contact: None,
        });
        app.update();
    }

    #[test]
    fn crystalline_ward_absorbs_part_of_each_hit_until_it_ends() {
        let (mut app, player) = powers_test_app();
        let ward = ready_scaled_power(&mut app, player, CRYSTALLINE_WARD);
        let cost = f64::from(ward.cost);
        freeze_uumma_pool(&mut app, player, cost * 2.0);
        steady_health(&mut app, player);
        let status = scaled_self_status(&app, &ward);
        let absorbed = f64::from(status.strength.amount).round();
        let loss = |app: &mut App| {
            let full = app.world().get::<Health>(player).expect("health").maximum();
            set_health(app, player, full);
            app.world_mut().write_message(Hit {
                source: player,
                target: player,
                damage: 30,
                contact: None,
            });
            app.update();
            full - health_of(app, player)
        };

        let bare = loss(&mut app);
        cast_to_completion(&mut app, player, cost);
        assert_eq!(loss(&mut app), bare - absorbed);
        assert_eq!(loss(&mut app), bare - absorbed, "a hit does not spend it");

        // A recast renews the ward instead of stacking a second one.
        for _ in 0..duration_ticks(&status) / 2 {
            app.update();
        }
        cast_to_completion(&mut app, player, cost);
        assert_eq!(actor_statuses(&app, player).instances().len(), 1);
        assert_eq!(loss(&mut app), bare - absorbed);
        for _ in 0..duration_ticks(&status) * 3 / 4 {
            app.update();
        }
        assert_eq!(loss(&mut app), bare - absorbed, "renewed for its full time");
        for _ in 0..=duration_ticks(&status) / 4 {
            app.update();
        }
        assert!(actor_statuses(&app, player).is_empty());
        assert_eq!(loss(&mut app), bare, "the ward wore off");

        freeze_uumma_pool(&mut app, player, cost);
        cast_to_completion(&mut app, player, cost);
        kill(&mut app, player);
        assert!(actor_statuses(&app, player).is_empty(), "death ends it");
    }

    #[test]
    fn second_wind_restores_focus_scaled_stamina_up_to_the_maximum_at_the_orbit_price() {
        let (mut app, player) = powers_test_app();
        let wind = ready_scaled_power(&mut app, player, SECOND_WIND);
        let PowerTargeting::SelfStamina { strength } = wind.targeting else {
            panic!("Second Wind restores stamina");
        };
        let restored = app
            .world()
            .actor_data::<PowerStrengthMultiplier>()
            .scale(strength);
        assert!(restored > strength, "Focus scales it");
        *app.world_mut().actor_data_mut::<SkillModifiers>() = stationary_discount_modifiers();
        let price = player_quote(&app).cost;
        assert!(
            price < f64::from(wind.cost),
            "the fixture perk discounts it"
        );
        freeze_uumma_pool(&mut app, player, price * 2.0);
        let maximum = app.world().actor_data::<Stamina>().maximum();

        for (before, expected) in [
            (0.0, f64::from(restored)),
            (maximum - f64::from(restored) / 2.0, maximum),
        ] {
            let mut stamina = app.world_mut().actor_data_mut::<Stamina>();
            stamina.set_tuning(maximum, 0.0);
            stamina.set_current(before);
            cast_to_completion(&mut app, player, price);
            assert_eq!(app.world().actor_data::<Stamina>().current(), expected);
        }
    }

    #[test]
    fn mending_heals_over_gameplay_time_through_hits_and_stops_with_it() {
        let (mut app, player) = powers_test_app();
        let mending = ready_scaled_power(&mut app, player, MENDING);
        let cost = f64::from(mending.cost);
        freeze_uumma_pool(&mut app, player, cost * 2.0);
        steady_health(&mut app, player);
        let status = scaled_self_status(&app, &mending);
        let per_tick = f64::from(status.strength.amount) * STEP.as_secs_f64();
        // The frame that completes a cast, or ends a status, may heal once more or less.
        let slack = per_tick * 2.0;
        let ticks = duration_ticks(&status);
        let low = 20.0;
        set_health(&mut app, player, low);

        cast_to_completion(&mut app, player, cost);
        for _ in 0..ticks / 2 {
            app.update();
        }
        let halfway = health_of(&app, player);
        let expected = low + per_tick * f64::from(ticks / 2);
        assert!(
            (halfway - expected).abs() <= slack,
            "{halfway} vs {expected}"
        );

        // A hit costs its damage and no healing time.
        strike(&mut app, player, player);
        let struck = health_of(&app, player);
        app.update();
        assert!(health_of(&app, player) > struck);

        // A pause freezes both the healing and its clock.
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        let paused = health_of(&app, player);
        let remaining = actor_statuses(&app, player).instances()[0].remaining_s;
        for _ in 0..ticks {
            app.update();
        }
        assert_eq!(health_of(&app, player), paused);
        assert_eq!(
            actor_statuses(&app, player).instances()[0].remaining_s,
            remaining
        );
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);

        for _ in 0..=ticks / 2 {
            app.update();
        }
        assert!(actor_statuses(&app, player).is_empty());
        let healed = health_of(&app, player);
        let expected = low + per_tick * f64::from(ticks) - 5.0;
        assert!((healed - expected).abs() <= slack, "{healed} vs {expected}");
        app.update();
        assert_eq!(health_of(&app, player), healed, "expired");

        cast_to_completion(&mut app, player, cost);
        kill(&mut app, player);
        app.update();
        assert!(actor_statuses(&app, player).is_empty());
        assert_eq!(health_of(&app, player), 0.0, "never revives");
    }

    /// A rank-default caster at `position` that knows `power`, with Focus `focus`.
    fn spawn_caster(app: &mut App, position: Vec3, power: ContentId, focus: u8) -> Entity {
        let mut known = KnownPowers::default();
        known.learn(power);
        let ranks = AttributeRanks::default().with_rank(AttributeId::Focus, focus);
        let caster = app
            .world_mut()
            .spawn((
                caster_components(ranks, known, AreaId::NivalisBasin),
                Transform::from_translation(position),
            ))
            .id();
        app.update();
        caster
    }

    fn request(app: &mut App, caster: Entity, power: ContentId, heading: Dir3) {
        app.world_mut().trigger(RequestCast {
            caster,
            power,
            heading,
        });
    }

    fn is_casting(world: &World, actor: Entity) -> bool {
        world
            .get::<CastCycle>(actor)
            .is_some_and(CastCycle::is_casting)
    }

    fn health_of(app: &App, actor: Entity) -> f64 {
        app.world().get::<Health>(actor).expect("health").current()
    }

    fn definition(app: &App, power: ContentId) -> PowerDefinition {
        app.world()
            .resource::<Powers>()
            .get(power)
            .expect("shipped power")
            .clone()
    }

    fn live_shots(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&RangedShot>().iter(world).count()
    }

    fn strike(app: &mut App, source: Entity, target: Entity) {
        app.world_mut().write_message(Hit {
            source,
            target,
            damage: 5,
            contact: None,
        });
        app.update();
    }

    /// The player's position and a caster 6 m in front of them.
    fn duel(power: ContentId) -> (App, Entity, Entity, Vec3) {
        let (mut app, player) = powers_test_app();
        let target = app
            .world()
            .get::<Transform>(player)
            .expect("player pose")
            .translation;
        let caster = spawn_caster(&mut app, target + Vec3::Z * 6.0, power, 10);
        (app, player, caster, target)
    }

    #[test]
    fn caster_bolt_follows_the_locked_heading_and_a_sidestep_evades_it() {
        for sidestep in [false, true] {
            let (mut app, player, caster, target) = duel(CRYSTAL_BOLT);
            app.world_mut()
                .get_mut::<Defense>(player)
                .expect("defense")
                .0 = 8;
            let origin = app
                .world()
                .get::<Transform>(caster)
                .expect("caster pose")
                .translation;
            let muzzle = power_release_point(origin, Dir3::NEG_Z);
            let heading = Dir3::new(target - muzzle).expect("separated actors");
            let bolt = definition(&app, CRYSTAL_BOLT);
            let PowerTargeting::Projectile { damage, .. } = bolt.targeting else {
                panic!("Crystal Bolt is a projectile");
            };
            let strength = *app
                .world()
                .get::<PowerStrengthMultiplier>(caster)
                .expect("caster strength");
            let before = health_of(&app, player);

            request(&mut app, caster, CRYSTAL_BOLT, heading);
            assert_eq!(
                app.world()
                    .get::<CastCycle>(caster)
                    .and_then(CastCycle::aim),
                Some(CastAim::Heading(heading))
            );
            if sidestep {
                app.world_mut()
                    .get_mut::<Transform>(player)
                    .expect("player pose")
                    .translation
                    .x += 1.6;
            }
            step_until(&mut app, 40, |world| !is_casting(world, caster));
            step_until(&mut app, 80, |world| {
                world.query::<&RangedShot>().iter(world).next().is_none()
            });

            let lost = before - health_of(&app, player);
            if sidestep {
                assert_eq!(lost, 0.0, "a locked heading does not follow");
            } else {
                let expected = crate::combat::mitigated_damage(strength.scale(damage), 8);
                assert_eq!(lost, f64::from(expected));
                let wounded = health_of(&app, player);
                app.update();
                assert_eq!(health_of(&app, player), wounded, "recovery wait restarted");
            }
        }
    }

    #[test]
    fn caster_bolt_passes_no_damage_to_other_bodies() {
        let (mut app, player, caster, target) = duel(CRYSTAL_BOLT);
        let bystander = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::capsule(0.4, 1.2),
                Transform::from_translation(target + Vec3::Z * 3.0),
                Health::new(100.0),
            ))
            .id();
        let before = health_of(&app, player);
        app.update();

        request(&mut app, caster, CRYSTAL_BOLT, Dir3::NEG_Z);
        step_until(&mut app, 40, |world| !is_casting(world, caster));
        step_until(&mut app, 80, |world| {
            world.query::<&RangedShot>().iter(world).next().is_none()
        });

        assert_eq!(health_of(&app, bystander), 100.0);
        assert_eq!(health_of(&app, player), before, "the bystander is cover");
    }

    #[test]
    fn caster_heal_scales_with_its_focus_and_spends_only_on_completion() {
        let (mut app, _) = powers_test_app();
        let caster = spawn_caster(&mut app, Vec3::new(8.0, 1.0, 8.0), HEAL, 60);
        let heal = definition(&app, HEAL);
        let PowerTargeting::SelfHeal { strength } = heal.targeting else {
            panic!("Heal is self-targeted");
        };
        let multiplier = *app
            .world()
            .get::<PowerStrengthMultiplier>(caster)
            .expect("caster strength");
        assert!(multiplier.scale(strength) > strength, "Focus scales Heal");
        let mut entity = app.world_mut().entity_mut(caster);
        entity
            .get_mut::<HealthRecovery>()
            .expect("recovery")
            .set_rate(0.0);
        entity.get_mut::<Health>().expect("health").set_current(1.0);
        entity.get_mut::<Uumma>().expect("uumma").set_rate(0.0);
        let full = uumma_current(&app, caster);

        request(&mut app, caster, HEAL, Dir3::Z);
        assert_eq!(
            app.world()
                .get::<CastCycle>(caster)
                .and_then(CastCycle::aim),
            Some(CastAim::Caster)
        );
        app.update();
        assert!(is_casting(app.world(), caster));
        assert_eq!(uumma_current(&app, caster), full, "nothing spent mid-cast");
        assert_eq!(health_of(&app, caster), 1.0);
        step_until(&mut app, 40, |world| !is_casting(world, caster));

        assert_eq!(uumma_current(&app, caster), full - f64::from(heal.cost));
        assert_eq!(
            health_of(&app, caster),
            1.0 + f64::from(multiplier.scale(strength))
        );
    }

    #[test]
    fn caster_requests_are_refused_without_the_power_the_focus_or_the_uumma() {
        let (mut app, _) = powers_test_app();
        let caster = spawn_caster(&mut app, Vec3::new(8.0, 1.0, 8.0), HEAL, 10);

        request(&mut app, caster, CRYSTAL_BOLT, Dir3::Z);
        assert!(!is_casting(app.world(), caster), "unlearned Power");

        set_uumma(&mut app, caster, 1.0);
        request(&mut app, caster, HEAL, Dir3::Z);
        assert!(!is_casting(app.world(), caster), "unaffordable");

        set_uumma(&mut app, caster, 100.0);
        let gated: Powers = ron::from_str(
            r#"[(
                id: "heal",
                name: "Heal",
                targeting: SelfHeal(strength: 30),
                cost: 40,
                cast_s: 1.0,
                min_focus: 11,
            )]"#,
        )
        .expect("gated Heal catalog");
        app.insert_resource(gated);
        request(&mut app, caster, HEAL, Dir3::Z);
        assert!(!is_casting(app.world(), caster), "unmet Focus");
    }

    #[test]
    fn a_caster_pays_for_a_ward_only_when_it_can_carry_one() {
        let casting = StatusProfile::new(ActorKind::Enemy, [ActorCapability::Casting]);
        let moving = StatusProfile::new(ActorKind::Enemy, [ActorCapability::Movement]);
        for (case, profile, statuses, carries) in [
            ("bare", None, None, false),
            ("no profile", None, Some(ActorStatuses::default()), false),
            ("no statuses", Some(casting.clone()), None, false),
            (
                "no Casting capability",
                Some(moving),
                Some(ActorStatuses::default()),
                false,
            ),
            (
                "complete",
                Some(casting),
                Some(ActorStatuses::default()),
                true,
            ),
        ] {
            let (mut app, player) = powers_test_app();
            let focus = definition(&app, CRYSTALLINE_WARD).min_focus;
            let caster = spawn_caster(&mut app, Vec3::new(8.0, 1.0, 8.0), CRYSTALLINE_WARD, focus);
            let mut entity = app.world_mut().entity_mut(caster);
            if let Some(profile) = profile {
                entity.insert(profile);
            }
            if let Some(statuses) = statuses {
                entity.insert(statuses);
            }
            request(&mut app, caster, CRYSTALLINE_WARD, Dir3::Z);
            assert_eq!(is_casting(app.world(), caster), carries, "{case}");
            if carries {
                step_until(&mut app, 40, |world| !is_casting(world, caster));
                assert_eq!(actor_statuses(&app, caster).instances().len(), 1);
                assert!(actor_statuses(&app, player).is_empty());
            }
        }
    }

    #[test]
    fn damage_restarts_a_casters_uumma_wait_without_interrupting_the_cast() {
        let (mut app, player) = powers_test_app();
        let caster = spawn_caster(&mut app, Vec3::new(8.0, 1.0, 8.0), HEAL, 10);
        set_uumma(&mut app, caster, 90.0);
        request(&mut app, caster, HEAL, Dir3::Z);

        let delay = app
            .world()
            .get::<HealthRecovery>(caster)
            .expect("recovery")
            .delay();
        // Most of the post-hit wait: long enough to finish the cast,
        // and two of them outlast a wait that did not restart.
        let most_of_wait = (delay * 4 / 5).as_millis() / STEP.as_millis();

        strike(&mut app, player, caster);
        assert!(is_casting(app.world(), caster), "damage does not interrupt");
        let paused = uumma_current(&app, caster);
        for _ in 0..most_of_wait {
            app.update();
        }
        assert!(!is_casting(app.world(), caster));
        let spent = uumma_current(&app, caster);
        assert_eq!(spent, paused - f64::from(definition(&app, HEAL).cost));

        strike(&mut app, player, caster);
        for _ in 0..most_of_wait {
            app.update();
        }
        assert_eq!(
            uumma_current(&app, caster),
            spent,
            "the second hit restarted the wait"
        );
        step_until(&mut app, 80, |world| {
            world
                .get::<Uumma>(caster)
                .is_some_and(|uumma| uumma.current() > spent)
        });
    }

    #[test]
    fn caster_death_ends_its_cast_and_clears_its_bolts() {
        let (mut app, player, caster, _) = duel(CRYSTAL_BOLT);
        request(&mut app, caster, CRYSTAL_BOLT, Dir3::Z);
        step_until(&mut app, 40, |world| !is_casting(world, caster));
        assert_eq!(live_shots(&mut app), 1);
        set_uumma(&mut app, caster, 100.0);
        request(&mut app, caster, CRYSTAL_BOLT, Dir3::Z);
        assert!(is_casting(app.world(), caster));

        app.world_mut().write_message(Hit {
            source: player,
            target: caster,
            damage: u16::MAX,
            contact: None,
        });
        app.update();

        assert!(app.world().get::<Dead>(caster).is_some());
        assert!(!is_casting(app.world(), caster));
        assert_eq!(live_shots(&mut app), 0);
    }
}
