//! Shared damage and death processing. Attack detection and presentation live in their own systems.
use crate::{
    GameState,
    attributes::BlockCostMultiplier,
    blocking::BlockStance,
    content::Items,
    dialogue::Dialogue,
    equipment::{Equipment, WeaponKind},
    inventory::ItemKind,
    player::Stamina,
    pool::Pool,
    weapon::Hand,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;
use std::time::Duration;

/// Hit points on the shared fractional pool. Damage, defense, and Heal
/// amounts stay whole numbers at the point of application. Only passive
/// recovery adds fractions between ticks, so current health can be fractional
/// even though hits and heals land as whole points.
#[derive(Component)]
pub(crate) struct Health {
    pub(crate) god_mode: bool,
    pool: Pool,
}

impl Health {
    pub(crate) fn new(maximum: f64) -> Self {
        Self {
            pool: Pool::new(maximum),
            god_mode: false,
        }
    }

    pub(crate) fn current(&self) -> f64 {
        self.pool.current()
    }

    pub(crate) fn maximum(&self) -> f64 {
        self.pool.maximum()
    }

    pub(crate) fn fraction(&self) -> f64 {
        self.pool.fraction()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.pool.is_empty()
    }

    // Keep zero-HP actors in combat and eligible for recovery while protected.
    fn defeated(&self) -> bool {
        self.is_empty() && !self.god_mode
    }

    pub(crate) fn is_full(&self) -> bool {
        self.pool.is_full()
    }

    pub(crate) fn restore(&mut self) {
        self.pool.restore();
    }

    pub(crate) fn spend(&mut self, damage: f64) {
        self.pool.spend(damage);
    }

    pub(crate) fn recover(&mut self, amount: f64) {
        self.pool.recover(amount);
    }

    pub(crate) fn set_maximum(&mut self, maximum: f64) {
        self.pool.set_maximum(maximum);
    }

    pub(crate) fn set_current(&mut self, health: f64) {
        self.pool.set_current(health);
    }
}

#[derive(Component)]
pub(crate) struct HealthRecovery {
    delay: Duration,
    wait: Duration,
    points_per_second: f64,
}

/// The player's Focus-derived casting pool. Powers spend whole points and
/// recovery lands fractionally, sharing [`HealthRecovery`]'s post-hit wait.
#[derive(Component)]
pub(crate) struct Uumma {
    pool: Pool,
    points_per_second: f64,
}

impl Uumma {
    pub(crate) fn new(maximum: f64, points_per_second: f64) -> Self {
        Self {
            pool: Pool::new(maximum),
            points_per_second,
        }
    }

    pub(crate) fn current(&self) -> f64 {
        self.pool.current()
    }

    pub(crate) fn spend(&mut self, cost: f64) {
        self.pool.spend(cost);
    }

    pub(crate) fn maximum(&self) -> f64 {
        self.pool.maximum()
    }

    pub(crate) fn fraction(&self) -> f64 {
        self.pool.fraction()
    }

    pub(crate) fn rate(&self) -> f64 {
        self.points_per_second
    }

    pub(crate) fn tuning(&self) -> (f64, f64) {
        (self.pool.maximum(), self.points_per_second)
    }

    pub(crate) fn recover(&mut self, amount: f64) {
        self.pool.recover(amount);
    }

    /// Raising the maximum preserves the current amount, as health and
    /// stamina do; lowering it clamps the current amount to the new maximum.
    pub(crate) fn set_maximum(&mut self, maximum: f64) {
        self.pool.set_maximum(maximum);
    }

    pub(crate) fn set_rate(&mut self, points_per_second: f64) {
        self.points_per_second = points_per_second;
    }

    #[cfg(test)]
    pub(crate) fn set_current(&mut self, current: f64) {
        self.pool.set_current(current);
    }
}

impl HealthRecovery {
    pub(crate) fn character(points_per_second: f64) -> Self {
        Self::new(Duration::from_secs(5), points_per_second)
    }

    pub(crate) fn new(delay: Duration, points_per_second: f64) -> Self {
        Self {
            delay,
            wait: Duration::ZERO,
            points_per_second,
        }
    }

    #[cfg(test)]
    pub(crate) fn delay(&self) -> Duration {
        self.delay
    }

    pub(crate) fn rate(&self) -> f64 {
        self.points_per_second
    }

    pub(crate) fn set_rate(&mut self, points_per_second: f64) {
        self.points_per_second = points_per_second;
    }

    fn active_delta(&self, delta: Duration) -> Duration {
        delta.saturating_sub(self.wait)
    }

    fn tick_wait(&mut self, delta: Duration) {
        self.wait = self.wait.saturating_sub(delta);
    }
}

#[derive(Component, Default, PartialEq, Eq)]
pub(crate) struct Defense(pub u16);

/// Whole-point damage after defense for a valid, unprotected hit.
///
/// The resolver and the headless balance simulator share this function so
/// their hits-to-kill arithmetic cannot drift apart.
pub(crate) fn mitigated_damage(damage: u16, defense: u16) -> u16 {
    damage.saturating_sub(defense).max(1)
}

#[derive(Component)]
pub(crate) struct HitProtection {
    duration: f32,
    remaining: f32,
}

impl HitProtection {
    pub(crate) fn new(duration: f32) -> Self {
        Self {
            duration,
            remaining: 0.0,
        }
    }
}

/// A healthless target can accept an impact without taking damage.
#[derive(Component)]
pub(crate) struct TrainingTarget;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Contact {
    pub(crate) position: Vec3,
    pub(crate) normal: Vec3,
}

/// How an impact was delivered, captured by the originating mechanic when
/// the attack was generated and carried through confirmation unchanged.
///
/// A swing records the exact item and weapon kind captured when the swing
/// began, so later equipment changes cannot alter what a confirmed hit
/// proves. Projectiles, bites, charges and authored impacts carry no swing
/// weapon: merely holding a weapon when one of them lands grants nothing a
/// swing-only trigger could claim.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AttackOrigin {
    /// A melee swing from this hand with this weapon.
    Swing {
        hand: Hand,
        item: ItemKind,
        weapon: WeaponKind,
    },
    /// A bare-fist swing from this hand.
    Fist { hand: Hand },
    /// A projectile in flight: a ranged shot, spit or Power bolt.
    Projectile,
    /// Any other delivery: a bite, a charge, contact damage, or an
    /// authored impact with no attack provenance.
    #[default]
    Other,
}

impl AttackOrigin {
    /// The weapon kind this origin proves, for weapon swings only.
    pub(crate) fn weapon(self) -> Option<WeaponKind> {
        match self {
            Self::Swing { weapon, .. } => Some(weapon),
            Self::Fist { .. } | Self::Projectile | Self::Other => None,
        }
    }

    /// The item definition this origin proves, for weapon swings only.
    pub(crate) fn item(self) -> Option<ItemKind> {
        match self {
            Self::Swing { item, .. } => Some(item),
            Self::Fist { .. } | Self::Projectile | Self::Other => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) struct Hit {
    pub(crate) source: Entity,
    pub(crate) target: Entity,
    pub(crate) damage: u16,
    pub(crate) contact: Option<Contact>,
    pub(crate) origin: AttackOrigin,
}

#[derive(Clone, Copy, Debug, Message, PartialEq)]
pub(crate) struct ConfirmedHit {
    pub(crate) source: Entity,
    pub(crate) target: Entity,
    pub(crate) contact: Option<Contact>,
    pub(crate) origin: AttackOrigin,
}

#[derive(Component)]
pub(crate) struct Dead;

/// A corpse rebuilt by restoration rather than a fresh defeat.
///
/// Death presentation (animation and audio) keys on `Added<Dead>`,
/// so restored bodies carry this marker to keep from replaying it.
#[derive(Component)]
pub(crate) struct RestoredCorpse;

/// A new death in combat resolution. Loading a corpse only restores its marker.
#[derive(Message)]
pub(crate) struct ActorDefeated(pub(crate) Entity);

#[derive(Component)]
pub(crate) struct RemoveColliderOnDeath;

/// Optional corpse lifetime, advanced only while the entity is dead.
#[derive(Component)]
pub(crate) struct DeathLifetime(pub(crate) f32);

/// A corpse whose visuals are fading after its loot was taken.
#[derive(Component)]
pub(crate) struct LootedCorpseFade(pub(crate) f32);

#[derive(Component)]
pub(crate) struct HitReaction {
    duration: f32,
    pub(crate) remaining: f32,
}

impl HitReaction {
    pub(crate) fn new(duration: f32) -> Self {
        Self {
            duration,
            remaining: 0.0,
        }
    }

    pub(crate) fn strength(&self) -> f32 {
        (self.remaining / self.duration).clamp(0.0, 1.0)
    }
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CombatSystems {
    Detect,
    Resolve,
}

pub(crate) struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Hit>()
            .add_message::<ConfirmedHit>()
            .add_message::<ActorDefeated>()
            .configure_sets(
                Update,
                (CombatSystems::Detect, CombatSystems::Resolve).chain(),
            )
            .add_systems(
                FixedUpdate,
                (
                    tick_protection,
                    (recover_health, recover_uumma, tick_recovery_wait).chain(),
                    expire_corpses,
                )
                    .run_if(in_state(GameState::Playing))
                    .run_if(|dialogue: Res<Dialogue>| !dialogue.is_open()),
            )
            .add_systems(
                Update,
                (
                    resolve_hits,
                    delay_recovery_on_hit,
                    mark_deaths,
                    release_dead_colliders,
                    update_hit_reactions,
                    fade_looted_corpses,
                )
                    .chain()
                    .in_set(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn resolve_hits(
    mut hits: MessageReader<Hit>,
    mut confirmed: MessageWriter<ConfirmedHit>,
    items: Option<Res<Items>>,
    transforms: Query<&Transform>,
    mut health: Query<(
        &mut Health,
        Option<&mut Defense>,
        Option<&mut HitProtection>,
        Option<&Equipment>,
        Option<&mut BlockStance>,
        Option<&mut Stamina>,
        Option<&BlockCostMultiplier>,
    )>,
    training: Query<(), (With<TrainingTarget>, Without<Health>)>,
) {
    for &hit in hits.read() {
        // Fixed-step attacks arrive before frame-step thrusts. A lethal hit cancels
        // any later attack from that actor, even before the death marker is applied.
        if health
            .get(hit.source)
            .is_ok_and(|(source, ..)| source.defeated())
        {
            continue;
        }
        if let Ok((
            mut target,
            mut defense,
            protection,
            equipment,
            mut block,
            mut stamina,
            block_cost,
        )) = health.get_mut(hit.target)
        {
            if hit.damage == 0
                || target.defeated()
                || protection
                    .as_ref()
                    .is_some_and(|window| window.remaining > 0.0)
            {
                continue;
            }
            let effective_defense = resolve_block_defense(
                hit,
                &items,
                &transforms,
                defense.as_deref_mut(),
                equipment,
                block.as_deref_mut(),
                stamina.as_deref_mut(),
                block_cost,
            );
            target.spend(f64::from(mitigated_damage(hit.damage, effective_defense)));
            if let Some(mut protection) = protection {
                protection.remaining = protection.duration;
            }
        } else if !training.contains(hit.target) {
            continue;
        }

        confirmed.write(ConfirmedHit {
            source: hit.source,
            target: hit.target,
            contact: hit.contact,
            origin: hit.origin,
        });
    }
}

fn hit_from_front(
    target_transform: Option<&Transform>,
    source_transform: Option<&Transform>,
    contact: Option<Contact>,
) -> bool {
    let Some(target) = target_transform else {
        return false;
    };
    let forward = (target.rotation * Vec3::Z).xz();
    let to_source = source_transform
        .map(|source| (source.translation - target.translation).xz())
        .filter(|delta| delta.length_squared() > f32::EPSILON)
        .or_else(|| {
            contact
                .map(|hit| hit.normal.xz())
                .filter(|normal| normal.length_squared() > f32::EPSILON)
        });
    to_source.is_some_and(|dir| forward.dot(dir) > 0.0)
}

fn resolve_block_defense(
    hit: Hit,
    items: &Option<Res<Items>>,
    transforms: &Query<&Transform>,
    defense: Option<&mut Defense>,
    equipment: Option<&Equipment>,
    block: Option<&mut BlockStance>,
    stamina: Option<&mut Stamina>,
    block_cost: Option<&BlockCostMultiplier>,
) -> u16 {
    let current_defense = defense.as_ref().map_or(0, |armor| armor.0);
    let Some(block) = block.filter(|b| b.is_blocking()) else {
        return current_defense;
    };
    let unblocked = match (items.as_deref(), equipment) {
        (Some(items), Some(equipment)) => equipment.total_defense(items, false),
        _ => current_defense,
    };
    let from_front = hit_from_front(
        transforms.get(hit.target).ok(),
        transforms.get(hit.source).ok(),
        hit.contact,
    );
    if !from_front {
        return unblocked;
    }
    let cost = block_cost.copied().unwrap_or_default().cost(hit.damage);
    let can_hold = stamina.is_none_or(|pool| pool.spend_or_empty(cost));
    if can_hold {
        current_defense
    } else {
        block.guard_break();
        if let Some(defense) = defense {
            defense.0 = unblocked;
        }
        unblocked
    }
}

fn delay_recovery_on_hit(
    mut hits: MessageReader<ConfirmedHit>,
    mut recovery: Query<&mut HealthRecovery>,
) {
    for hit in hits.read() {
        if let Ok(mut recovery) = recovery.get_mut(hit.target) {
            recovery.wait = recovery.delay;
        }
    }
}

fn recover_health(
    time: Res<Time<Fixed>>,
    mut actors: Query<(&mut Health, &HealthRecovery), Without<Dead>>,
) {
    let delta = time.delta();
    for (mut health, recovery) in &mut actors {
        if health.defeated() || health.is_full() {
            continue;
        }
        let active = recovery.active_delta(delta);
        health.recover(active.as_secs_f64() * recovery.points_per_second);
    }
}

fn recover_uumma(
    time: Res<Time<Fixed>>,
    mut actors: Query<(&mut Uumma, &HealthRecovery), Without<Dead>>,
) {
    let delta = time.delta();
    for (mut pool, recovery) in &mut actors {
        let active = recovery.active_delta(delta);
        let gain = active.as_secs_f64() * pool.rate();
        pool.recover(gain);
    }
}

fn tick_recovery_wait(
    time: Res<Time<Fixed>>,
    mut actors: Query<&mut HealthRecovery, Without<Dead>>,
) {
    let delta = time.delta();
    for mut recovery in &mut actors {
        recovery.tick_wait(delta);
    }
}

fn tick_protection(time: Res<Time<Fixed>>, mut windows: Query<&mut HitProtection>) {
    for mut window in &mut windows {
        if window.remaining > 0.0 {
            window.remaining = (window.remaining - time.delta_secs()).max(0.0);
        }
    }
}

fn mark_deaths(
    mut commands: Commands,
    health: Query<(Entity, &Health), (Changed<Health>, Without<Dead>)>,
    mut defeats: MessageWriter<ActorDefeated>,
) {
    for (entity, health) in &health {
        if health.defeated() {
            commands.entity(entity).insert(Dead);
            defeats.write(ActorDefeated(entity));
        }
    }
}

fn release_dead_colliders(
    mut commands: Commands,
    bodies: Query<Entity, (Added<Dead>, With<RemoveColliderOnDeath>, With<Collider>)>,
) {
    for entity in &bodies {
        commands.entity(entity).remove::<Collider>();
    }
}

fn expire_corpses(
    time: Res<Time<Fixed>>,
    mut commands: Commands,
    mut corpses: Query<(Entity, &mut DeathLifetime), With<Dead>>,
) {
    for (entity, mut lifetime) in &mut corpses {
        lifetime.0 -= time.delta_secs();
        if lifetime.0 <= 0.0 {
            commands.entity(entity).despawn();
        }
    }
}

fn update_hit_reactions(
    time: Res<Time>,
    mut hits: MessageReader<ConfirmedHit>,
    mut reactions: Query<&mut HitReaction>,
) {
    for mut reaction in &mut reactions {
        if reaction.remaining > 0.0 {
            reaction.remaining = (reaction.remaining - time.delta_secs()).max(0.0);
        }
    }
    for hit in hits.read() {
        if let Ok(mut reaction) = reactions.get_mut(hit.target) {
            reaction.remaining = reaction.duration;
        }
    }
}

fn fade_looted_corpses(
    time: Res<Time>,
    mut commands: Commands,
    mut corpses: Query<(Entity, &mut LootedCorpseFade, Option<&Children>)>,
    mut visuals: Query<&mut Transform>,
) {
    const FADE_SECONDS: f32 = 0.65;
    for (entity, mut fade, children) in &mut corpses {
        fade.0 = (fade.0 + time.delta_secs() / FADE_SECONDS).clamp(0.0, 1.0);
        let scale = 1.0 - fade.0;
        for &child in children.into_iter().flatten() {
            if let Ok(mut transform) = visuals.get_mut(child) {
                transform.scale = Vec3::splat(scale);
            }
        }
        if fade.0 >= 1.0 {
            // Keep the defeated encounter available to the bed snapshot.
            commands
                .entity(entity)
                .insert(Visibility::Hidden)
                .remove::<LootedCorpseFade>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};
    use std::time::Duration;

    #[test]
    fn generic_health_targets_die_once_and_expire_with_their_own_policy() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin))
            .init_state::<GameState>()
            .init_resource::<Dialogue>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                20,
            )));
        let world = app.world_mut();
        let attacker = world.spawn(Health::new(100.0)).id();
        let target = world
            .spawn((
                Health::new(10.0),
                Defense(2),
                RemoveColliderOnDeath,
                Collider::sphere(0.5),
                DeathLifetime(0.1),
            ))
            .id();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let mut confirmed = world
            .resource::<Messages<ConfirmedHit>>()
            .get_cursor_current();
        let strike = Hit {
            source: attacker,
            target,
            damage: 12,
            contact: None,
            origin: crate::combat::AttackOrigin::Other,
        };
        world.write_message(strike);
        world.write_message(strike);
        world.write_message(Hit {
            source: target,
            target: attacker,
            ..strike
        });
        app.update();

        let world = app.world();
        assert_eq!(
            world
                .get::<Health>(target)
                .expect("corpse still has health data")
                .current(),
            0.0
        );
        assert!(world.get::<Dead>(target).is_some());
        assert!(world.get::<Collider>(target).is_none());
        assert_eq!(
            world
                .get::<Health>(attacker)
                .expect("attacker survives")
                .current(),
            100.0
        );
        assert_eq!(
            confirmed
                .read(world.resource::<Messages<ConfirmedHit>>())
                .copied()
                .collect::<Vec<_>>(),
            [ConfirmedHit {
                source: attacker,
                target,
                contact: None,
                origin: AttackOrigin::Other,
            }],
        );

        for _ in 0..8 {
            app.update();
        }
        assert!(app.world().get_entity(target).is_err());
    }

    #[test]
    fn defense_has_a_minimum_damage_and_protection_rejects_the_next_hit() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin))
            .init_state::<GameState>()
            .init_resource::<Dialogue>();
        let world = app.world_mut();
        let source = world.spawn_empty().id();
        let target = world
            .spawn((
                Health::new(5.0),
                Defense(u16::MAX),
                HitProtection::new(0.75),
            ))
            .id();
        let strike = Hit {
            source,
            target,
            damage: 20,
            contact: None,
            origin: crate::combat::AttackOrigin::Other,
        };
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        world.write_message(strike);
        world.write_message(strike);
        app.update();
        let health = app
            .world()
            .get::<Health>(target)
            .expect("target must have health");
        assert_eq!(health.current(), 4.0);
    }

    #[test]
    fn uumma_pauses_after_hits_and_resumes_fractionally_up_to_maximum() {
        const STEP: Duration = Duration::from_micros(15_625);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, CombatPlugin))
            .init_state::<GameState>()
            .init_resource::<Dialogue>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(STEP));
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        // The first update applies the state transition before the fixed
        // schedule sees `Playing`, so establish it before counting ticks.
        app.update();
        let pool = app
            .world_mut()
            .spawn((Uumma::new(100.0, 5.0), HealthRecovery::character(10.0)))
            .id();
        app.world_mut()
            .get_mut::<Uumma>(pool)
            .expect("spawned pool")
            .set_current(90.0);
        // Five points per second recover 0.078125 per tick, straight into
        // the fractional balance.
        for _ in 0..12 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Uumma>(pool).expect("pool").current(),
            90.9375
        );
        // A confirmed hit in `Update` starts the five-second wait after that
        // frame's `FixedUpdate` tick has run.
        app.world_mut().write_message(ConfirmedHit {
            source: pool,
            target: pool,
            contact: None,
            origin: crate::combat::AttackOrigin::Other,
        });
        app.update();
        let paused = app.world().get::<Uumma>(pool).expect("pool").current();
        assert_eq!(paused, 91.015625);
        // No recovery accrues during the first half of the wait.
        for _ in 0..160 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Uumma>(pool).expect("pool").current(),
            paused
        );
        // A further hit restarts the five-second wait from the beginning.
        app.world_mut().write_message(ConfirmedHit {
            source: pool,
            target: pool,
            contact: None,
            origin: crate::combat::AttackOrigin::Other,
        });
        app.update();
        for _ in 0..320 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Uumma>(pool).expect("pool").current(),
            paused
        );
        // Once the five-second wait expires, recovery resumes at 5.0/s.
        for _ in 0..12 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Uumma>(pool).expect("pool").current(),
            paused + 0.9375
        );
        // Recovery caps at the maximum instead of overflowing it.
        app.world_mut()
            .get_mut::<Uumma>(pool)
            .expect("spawned pool")
            .set_current(99.0);
        for _ in 0..64 {
            app.update();
        }
        let pool = app.world().get::<Uumma>(pool).expect("pool");
        assert_eq!(pool.current(), 100.0);
        assert_eq!(pool.maximum(), 100.0);
    }
}
