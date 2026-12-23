#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use avian3d::prelude::*;
use az::CheckedAs;
use bevy::prelude::*;
use strum::VariantArray;

use crate::{
    GameState,
    attributes::{AttributeRanks, CarryLimits, MeleeDamageMultiplier, MovementCosts},
    combat::{AttackOrigin, CombatSystems, Contact, Hit},
    consumables::DrinkCycle,
    content::{Items, SkillModifierTarget, WeaponStats},
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    equipment::{Equipment, EquipmentSlot, WeaponKind},
    interaction::InteractionSystems,
    inventory::{Inventory, ItemKind},
    player::PlayerRead,
    player::{Dodge, MovementInput, Player, Stamina},
    skills::{SkillContext, SkillModifiers},
    ui::menu_ui::PlayerMenu,
};

const GRIP_HEIGHT: f32 = -0.05;
pub(crate) const GRIP_SIDE: f32 = -0.40;
pub(crate) const ATTACK_CLIP_FPS: f32 = 24.0;
const SPEAR_IMPACT_FRAME: f32 = 6.0;
const SPEAR_RECOVERY_FRAME: f32 = 16.0;
const STAFF_IMPACT_FRAME: f32 = 8.0;
const STAFF_RECOVERY_FRAME: f32 = 20.0;
const SWORD_IMPACT_FRAME: f32 = 5.0;
const SWORD_RECOVERY_FRAME: f32 = 12.0;
const SWORD_GRIP_OFFSET: f32 = 0.36;
const SWORD_INWARD_SWEEP: f32 = 0.40;
/// Punch timing follows the fist clip contract in
/// `src/asset_check/rig/fists.rs`: impact frame 5, recovery frame 12.
const FIST_IMPACT_FRAME: f32 = 5.0;
const FIST_RECOVERY_FRAME: f32 = 12.0;
/// Base damage of one punch before Strength scaling.
/// Fists are a fallback, so this stays at the smallest useful value.
pub(crate) const FIST_BASE_DAMAGE: u16 = 1;
const FIST_REACH_M: f32 = 0.9;
const FIST_CONTACT_RADIUS_M: f32 = 0.18;
const FIST_STATS: WeaponStats = WeaponStats {
    damage: FIST_BASE_DAMAGE,
    reach_m: FIST_REACH_M,
    contact_radius_m: FIST_CONTACT_RADIUS_M,
};
/// Upper bound on the reach multiplier one swing may capture when it
/// starts. Catalog modifier groups set the tuning limits; this mechanic
/// bound keeps any combination of groups from extending a weapon past
/// twice its authored reach.
const MAX_REACH_MULTIPLIER: f64 = 2.0;
/// Upper bound on the damage multiplier one swing may capture when it
/// starts. Keeps any combination of modifier groups bounded independently
/// of catalog tuning.
const MAX_MELEE_DAMAGE_MULTIPLIER: f64 = 2.0;

impl WeaponKind {
    pub(crate) const fn timing(self) -> (f32, f32) {
        let (impact, recovery) = match self {
            // Ranged weapons never swing: `WeaponAttack::begin` only starts
            // melee forms, so these arms are unreachable in game.
            Self::Spear | Self::Musket | Self::Pistol => (SPEAR_IMPACT_FRAME, SPEAR_RECOVERY_FRAME),
            Self::Staff => (STAFF_IMPACT_FRAME, STAFF_RECOVERY_FRAME),
            Self::Shortsword => (SWORD_IMPACT_FRAME, SWORD_RECOVERY_FRAME),
        };
        (impact / ATTACK_CLIP_FPS, recovery / ATTACK_CLIP_FPS)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, VariantArray)]
pub(crate) enum Hand {
    Main,
    Off,
}

impl From<Hand> for usize {
    fn from(hand: Hand) -> Self {
        match hand {
            Hand::Main => 0,
            Hand::Off => 1,
        }
    }
}

impl Hand {
    pub(crate) fn each<T>(mut f: impl FnMut(Self) -> T) -> [T; Self::VARIANTS.len()] {
        std::array::from_fn(|i| f(Self::VARIANTS[i]))
    }

    pub(crate) fn slot(self) -> EquipmentSlot {
        match self {
            Self::Main => EquipmentSlot::MainHand,
            Self::Off => EquipmentSlot::OffHand,
        }
    }

    pub(crate) fn control(self) -> Control {
        match self {
            Self::Main => Control::Attack,
            Self::Off => Control::OffHandAttack,
        }
    }
}

/// The form one swing takes: an equipped weapon, or a bare fist.
/// Fists carry no item, so they never appear as a [`WeaponKind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SwingKind {
    Weapon(WeaponKind),
    Fist,
}

impl SwingKind {
    pub(crate) fn timing(self) -> (f32, f32) {
        match self {
            Self::Weapon(weapon) => weapon.timing(),
            Self::Fist => (
                FIST_IMPACT_FRAME / ATTACK_CLIP_FPS,
                FIST_RECOVERY_FRAME / ATTACK_CLIP_FPS,
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Swing {
    pub(crate) kind: SwingKind,
    item: Option<ItemKind>,
    stats: WeaponStats,
    damage_multiplier: f64,
    pub(crate) elapsed: f32,
}

impl Swing {
    pub(crate) fn weapon(self) -> Option<WeaponKind> {
        match self.kind {
            SwingKind::Weapon(weapon) => Some(weapon),
            SwingKind::Fist => None,
        }
    }

    pub(crate) fn is_fist(self) -> bool {
        self.kind == SwingKind::Fist
    }
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WeaponStance {
    #[default]
    Drawn,
    Holstered,
}

pub struct WeaponPlugin;
impl Plugin for WeaponPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnExit(GameState::Playing), cancel_attacks)
            .add_systems(
                Update,
                attack
                    .after(InteractionSystems)
                    .in_set(CombatSystems::Detect)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn cancel_attacks(mut attacks: Query<&mut WeaponAttack, With<Player>>) {
    for mut attack in &mut attacks {
        attack.cancel();
    }
}

/// The in-progress swings for an actor, tracked independently for each hand.
#[derive(Component, Default)]
pub struct WeaponAttack {
    swings: [Option<Swing>; 2],
}
impl WeaponAttack {
    pub fn active(&self) -> bool {
        self.swings.iter().any(Option::is_some)
    }

    pub(crate) fn current(&self, hand: Hand) -> Option<Swing> {
        self.swings[usize::from(hand)]
    }

    pub(crate) fn just_started(&self) -> bool {
        self.swings
            .iter()
            .flatten()
            .any(|swing| swing.elapsed == 0.0)
    }

    pub(crate) fn cancel(&mut self) {
        *self = Self::default();
    }

    /// Start a swing, capturing the weapon's stats scaled by the actor's
    /// confirmed reach and damage modifiers for this weapon kind and
    /// stance. Later capability changes do not alter the captured swing,
    /// and the shared weapon definition is never modified. Actors without
    /// modifiers, such as guards, swing at base reach and damage.
    pub(crate) fn begin(
        &mut self,
        hand: Hand,
        equipment: &Equipment,
        items: &Items,
        modifiers: Option<&SkillModifiers>,
        stationary: bool,
    ) -> bool {
        if self.current(hand).is_some() {
            return false;
        }
        let Some(item) = equipment.get(hand.slot()) else {
            return false;
        };
        let Some((weapon, stats)) = items[item].attack() else {
            return false;
        };
        let context = SkillContext {
            stationary,
            weapon_kind: Some(weapon),
            ..SkillContext::default()
        };
        let damage_multiplier = modifiers.map_or(1.0, |modifiers| {
            modifiers
                .multiplier(SkillModifierTarget::MeleeDamage, &context)
                .clamp(0.0, MAX_MELEE_DAMAGE_MULTIPLIER)
        });
        self.swings[usize::from(hand)] = Some(Swing {
            kind: SwingKind::Weapon(weapon),
            item: Some(item),
            stats: swing_stats(stats, modifiers, &context),
            damage_multiplier,
            elapsed: 0.0,
        });
        true
    }

    /// Start a punch on `hand`.
    /// Fists are a player-only fallback for a wholly empty hand loadout:
    /// any occupied hand slot, including a shield, disqualifies both hands.
    pub(crate) fn begin_fist(&mut self, hand: Hand, equipment: &Equipment) -> bool {
        if self.current(hand).is_some() || !hands_empty(equipment) {
            return false;
        }
        self.swings[usize::from(hand)] = Some(Swing {
            kind: SwingKind::Fist,
            item: None,
            stats: FIST_STATS,
            damage_multiplier: 1.0,
            elapsed: 0.0,
        });
        true
    }

    pub(crate) fn strike(
        &mut self,
        hand: Hand,
        equipment: &Equipment,
        delta: f32,
        melee: MeleeDamageMultiplier,
        spatial: &SpatialQuery,
        entity: Entity,
        pose: &Transform,
    ) -> Option<Hit> {
        let swing = self.current(hand)?;
        let still_valid = match swing.item {
            Some(item) => equipment.get(hand.slot()) == Some(item),
            // A punch survives only while the loadout still qualifies for fists.
            None => hands_empty(equipment),
        };
        if !still_valid {
            self.swings[usize::from(hand)] = None;
            return None;
        }
        let damage_multiplier = swing.damage_multiplier;
        // The origin is the swing captured at `begin`, in this hand, with
        // the item still validated above: equipment changes after the hit
        // is generated cannot rewrite what the swing proves.
        let origin = match swing.item {
            Some(item) => AttackOrigin::Swing {
                hand,
                item,
                weapon: swing
                    .weapon()
                    .expect("a swing carrying an item carries its weapon kind"),
            },
            None => AttackOrigin::Fist { hand },
        };
        let (kind, stats) = self.advance(hand, delta)?;
        let mut hit = contact_for(
            kind,
            stats,
            hand,
            origin,
            spatial,
            entity,
            pose.translation,
            pose.rotation,
        )?;
        hit.damage = crate::skills::scale_damage_with_skill(
            hit.damage,
            melee.percent(),
            damage_multiplier,
            MAX_MELEE_DAMAGE_MULTIPLIER,
        );
        Some(hit)
    }

    fn advance(&mut self, hand: Hand, delta: f32) -> Option<(SwingKind, WeaponStats)> {
        let slot = &mut self.swings[usize::from(hand)];
        let swing = slot.as_mut()?;
        let (kind, stats) = (swing.kind, swing.stats);
        let (impact_at, recovery_at) = kind.timing();
        let previous = swing.elapsed;
        swing.elapsed += delta;
        let impact = previous < impact_at && swing.elapsed >= impact_at;
        if swing.elapsed >= recovery_at {
            *slot = None;
        }
        impact.then_some((kind, stats))
    }
}

/// Weapon stats for one new swing: the authored stats with reach scaled
/// by the actor's confirmed passive reach modifiers under `context`.
/// Fists never pass through here, so they keep their base reach.
fn swing_stats(
    stats: WeaponStats,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
) -> WeaponStats {
    let Some(modifiers) = modifiers else {
        return stats;
    };
    let multiplier = modifiers
        .multiplier(SkillModifierTarget::MeleeReach, context)
        .clamp(0.0, MAX_REACH_MULTIPLIER);
    let factor = multiplier
        .checked_as::<f32>()
        .expect("the clamped reach multiplier fits in f32");
    WeaponStats {
        reach_m: stats.reach_m * factor,
        ..stats
    }
}

/// Whether both hand slots are empty, so the loadout qualifies for fists.
pub(crate) fn hands_empty(equipment: &Equipment) -> bool {
    EquipmentSlot::HANDS
        .into_iter()
        .all(|hand| equipment.get(hand).is_none())
}

fn attack(
    items: Res<Items>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    equipment: PlayerRead<Equipment>,
    inventory: PlayerRead<Inventory>,
    dialogue: Res<Dialogue>,
    time: Res<Time>,
    spatial: SpatialQuery,
    movement: Res<MovementInput>,
    mut player: Query<(
        Entity,
        &Player,
        &Dodge,
        &Stamina,
        &MovementCosts,
        &CarryLimits,
        (
            &MeleeDamageMultiplier,
            Option<&SkillModifiers>,
            Option<&AttributeRanks>,
        ),
        &Transform,
        &mut WeaponStance,
        &mut WeaponAttack,
        Option<&mut crate::blocking::BlockStance>,
        Option<&crate::powers::CastCycle>,
        Option<&DrinkCycle>,
        Option<&crate::player::Petting>,
    )>,
    mut hits: MessageWriter<Hit>,
    log: Option<Res<PlayerMenu>>,
    next: Res<NextState<GameState>>,
) {
    let Ok((
        entity,
        controller,
        dodge,
        stamina,
        costs,
        limits,
        (melee, modifiers, ranks),
        transform,
        mut stance,
        mut swing,
        mut block,
        cast_cycle,
        drink_cycle,
        petting,
    )) = player.single_mut()
    else {
        for (.., mut swing, mut block, _, _, _) in &mut player {
            swing.cancel();
            if let Some(ref mut block) = block {
                block.cancel();
            }
        }
        return;
    };
    if dialogue.is_open() {
        swing.cancel();
        if let Some(ref mut block) = block {
            block.cancel();
        }
        return;
    }
    let menu_open = log.is_some_and(|log| log.is_open());
    if petting.is_some_and(crate::player::Petting::is_active) {
        return;
    }
    // Outside an active pet, the toggle applies to the player: an occupied
    // loadout draws its weapons, and a wholly empty loadout draws fists instead.
    if bindings.just_pressed_any(Control::Holster, &keys, &buttons)
        && !menu_open
        && matches!(*next, NextState::Unchanged)
        && !swing.active()
    {
        *stance = match *stance {
            WeaponStance::Drawn => {
                if let Some(ref mut block) = block {
                    block.cancel();
                }
                WeaponStance::Holstered
            }
            WeaponStance::Holstered => WeaponStance::Drawn,
        };
        return;
    }
    if *stance == WeaponStance::Holstered {
        return;
    }

    let blocking = block.as_deref().is_some_and(|b| b.prevents_action());
    let casting = cast_cycle.is_some_and(crate::powers::CastCycle::is_casting);
    let drinking = drink_cycle.is_some_and(DrinkCycle::is_drinking);
    let can_start = controller.grounded
        && !menu_open
        && !dodge.active()
        && !blocking
        && !casting
        && !drinking
        && !(limits.within_capacity(inventory.carried_weight_hg(&equipment, &items))
            && movement.dodge_pending(controller.grounded, dodge, stamina, costs.dodge));

    for &hand in Hand::VARIANTS {
        if swing.current(hand).is_some() {
            if let Some(hit) = swing.strike(
                hand,
                &equipment,
                time.delta_secs() * ranks.map_or(1.0, AttributeRanks::weapon_speed),
                *melee,
                &spatial,
                entity,
                transform,
            ) {
                hits.write(hit);
            }
        } else if can_start && bindings.just_pressed_any(hand.control(), &keys, &buttons) {
            let stationary = controller.velocity.x == 0.0 && controller.velocity.z == 0.0;
            if !swing.begin(hand, &equipment, &items, modifiers, stationary) {
                swing.begin_fist(hand, &equipment);
            }
        }
    }
}

/// Aim the hand's offset contact cast toward a horizontal target.
pub(crate) fn weapon_heading(profile: WeaponKind, hand: Hand, delta: Vec3) -> Quat {
    let (side, direction) = contact_geometry(profile, hand);
    let local_origin = Vec2::new(side, 0.0);
    let ray = direction.xz().normalize();
    let along = local_origin.dot(ray);
    let distance_squared = delta
        .xz()
        .length_squared()
        .max(local_origin.length_squared());
    let travel = (along * along + distance_squared - local_origin.length_squared())
        .max(0.0)
        .sqrt()
        - along;
    let contact = local_origin + ray * travel;
    crate::terrain::ground_heading(delta) * Quat::from_rotation_y(-contact.x.atan2(contact.y))
}

fn contact_geometry_for(kind: SwingKind, hand: Hand) -> (f32, Vec3) {
    match kind {
        SwingKind::Weapon(weapon) => contact_geometry(weapon, hand),
        // A punch drives straight forward from the striking hand's side.
        SwingKind::Fist => {
            let sign = if hand == Hand::Main { -1.0 } else { 1.0 };
            (SWORD_GRIP_OFFSET * sign, Vec3::Z)
        }
    }
}

fn contact_geometry(weapon: WeaponKind, hand: Hand) -> (f32, Vec3) {
    match weapon {
        // Ranged weapons never take the melee contact path.
        WeaponKind::Spear | WeaponKind::Staff | WeaponKind::Musket | WeaponKind::Pistol => {
            (GRIP_SIDE, Vec3::Z)
        }
        WeaponKind::Shortsword => {
            let sign = if hand == Hand::Main { -1.0 } else { 1.0 };
            (
                SWORD_GRIP_OFFSET * sign,
                Vec3::new(-SWORD_INWARD_SWEEP * sign, 0.0, 1.0),
            )
        }
    }
}

pub(crate) fn weapon_contact(
    weapon: WeaponKind,
    stats: WeaponStats,
    hand: Hand,
    item: ItemKind,
    spatial: &SpatialQuery,
    player: Entity,
    position: Vec3,
    facing: Quat,
) -> Option<Hit> {
    contact_for(
        SwingKind::Weapon(weapon),
        stats,
        hand,
        AttackOrigin::Swing { hand, item, weapon },
        spatial,
        player,
        position,
        facing,
    )
}

fn contact_for(
    kind: SwingKind,
    stats: WeaponStats,
    hand: Hand,
    attack_origin: AttackOrigin,
    spatial: &SpatialQuery,
    player: Entity,
    position: Vec3,
    facing: Quat,
) -> Option<Hit> {
    let (side, local_direction) = contact_geometry_for(kind, hand);
    let direction = Dir3::new(facing * local_direction).ok()?;
    let origin = position + facing * Vec3::new(side, GRIP_HEIGHT, 0.0);
    spatial
        .cast_shape(
            &Collider::sphere(stats.contact_radius_m),
            origin,
            Quat::IDENTITY,
            direction,
            &ShapeCastConfig {
                compute_contact_on_penetration: true,
                ..ShapeCastConfig::from_max_distance(stats.reach_m)
            },
            &SpatialQueryFilter::from_excluded_entities([player]),
        )
        .map(|hit| Hit {
            source: player,
            target: hit.entity,
            damage: stats.damage,
            contact: Some(Contact {
                position: hit.point1,
                normal: hit.normal1,
            }),
            origin: attack_origin,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::TrainingTarget;
    use crate::content::{ContentId, test_items, test_skills};
    use crate::equipment::{EquipmentPlugin, UnequipRequest};
    use crate::practice_dummy::PracticeDummy;
    use crate::skills::SkillRanks;
    use crate::{camera::Orbit, inventory::ItemKind, player::face_camera};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::window::PrimaryWindow;
    use std::time::Duration;

    fn test_stats(item: ItemKind) -> WeaponStats {
        test_items()[item]
            .attack()
            .expect("test item is a weapon")
            .1
    }

    fn thrust_contact(
        spatial: &SpatialQuery,
        player: Entity,
        position: Vec3,
        facing: Quat,
    ) -> Option<Hit> {
        weapon_contact(
            WeaponKind::Spear,
            test_stats(ItemKind::FieldSpear),
            Hand::Main,
            ItemKind::FieldSpear,
            spatial,
            player,
            position,
            facing,
        )
    }

    #[test]
    fn agility_accelerates_impact_and_recovery_for_every_melee_profile() {
        use crate::attributes::{AttributeId, AttributeRanks};
        for (kind, item, stats) in [
            (
                SwingKind::Weapon(WeaponKind::Spear),
                Some(ItemKind::FieldSpear),
                test_stats(ItemKind::FieldSpear),
            ),
            (
                SwingKind::Weapon(WeaponKind::Staff),
                Some(ItemKind::HushcapStaff),
                test_stats(ItemKind::HushcapStaff),
            ),
            (
                SwingKind::Weapon(WeaponKind::Shortsword),
                Some(ItemKind::Shortsword),
                test_stats(ItemKind::Shortsword),
            ),
            (SwingKind::Fist, None, FIST_STATS),
        ] {
            let speed = AttributeRanks::default()
                .with_rank(AttributeId::Agility, 100)
                .weapon_speed();
            let mut attack = WeaponAttack::default();
            attack.swings[0] = Some(Swing {
                kind,
                item,
                stats,
                damage_multiplier: 1.0,
                elapsed: 0.0,
            });
            let (impact, recovery) = kind.timing();
            let impact_seconds = impact / speed;
            let recovery_seconds = recovery / speed;
            assert!(
                attack
                    .advance(Hand::Main, impact_seconds * 0.99 * speed)
                    .is_none()
            );
            assert!(
                attack
                    .advance(Hand::Main, impact_seconds * 0.02 * speed)
                    .is_some()
            );
            assert!(attack.active());
            assert!(
                attack
                    .advance(
                        Hand::Main,
                        (recovery_seconds - impact_seconds) * 0.98 * speed
                    )
                    .is_none()
            );
            assert!(attack.active());
            assert!(
                attack
                    .advance(Hand::Main, recovery_seconds * 0.02 * speed)
                    .is_none()
            );
            assert!(!attack.active());
            assert!(speed > 1.0);
            assert!(impact_seconds < impact);
            assert!(recovery_seconds < recovery);
        }
    }

    #[test]
    fn thrust_has_one_impact_and_ends_after_recovery() {
        let mut thrust = WeaponAttack::default();
        thrust.swings[usize::from(Hand::Main)] = Some(Swing {
            kind: SwingKind::Weapon(WeaponKind::Spear),
            item: Some(ItemKind::FieldSpear),
            stats: test_stats(ItemKind::FieldSpear),
            damage_multiplier: 1.0,
            elapsed: 0.0,
        });
        assert_eq!(thrust.advance(Hand::Main, 0.2), None);
        assert_eq!(
            thrust.advance(Hand::Main, 0.06),
            Some((
                SwingKind::Weapon(WeaponKind::Spear),
                test_stats(ItemKind::FieldSpear)
            )),
            "crossing full extension must report an impact"
        );
        assert_eq!(thrust.advance(Hand::Main, 0.2), None);
        assert_eq!(thrust.advance(Hand::Main, 0.3), None);
        assert!(!thrust.active());
    }

    fn player_attack(app: &App, player: Entity) -> &WeaponAttack {
        app.world()
            .get::<WeaponAttack>(player)
            .expect("the test player must have its required attack component")
    }

    fn test_app() -> App {
        let mut app = crate::test_app::base_app(Duration::from_millis(20));
        app.init_resource::<Dialogue>()
            .init_resource::<Orbit>()
            .init_resource::<MovementInput>()
            .init_resource::<Keybinds>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins((crate::combat::CombatPlugin, EquipmentPlugin, WeaponPlugin))
            .add_systems(Update, face_camera.before(CombatSystems::Detect));
        crate::test_app::finish_app(&mut app, 0);
        app
    }

    #[test]
    fn thrust_respects_aim_reach_and_world_occlusion() {
        let mut app = test_app();
        let player = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::sphere(0.5),
                Transform::default(),
            ))
            .id();
        let dummy = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(0.72, 1.5, 0.55),
                Transform::from_xyz(GRIP_SIDE, 0.0, 2.4),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let hit = app
            .world_mut()
            .run_system_once(move |spatial: SpatialQuery| {
                thrust_contact(&spatial, player, Vec3::ZERO, Quat::IDENTITY)
            })
            .expect("physics resources must be initialized for the thrust cast");
        let hit = hit.expect("the cast must ignore the player collider and reach the dummy");
        assert_eq!(hit.target, dummy);
        let contact = hit.contact.expect("thrust must include a world contact");
        assert!(
            (contact.position.z - 2.125).abs() < 0.02,
            "impact must lie on the dummy's front face"
        );
        assert!(contact.normal.dot(Vec3::NEG_Z) > 0.98);
        let misses = app
            .world_mut()
            .run_system_once(move |spatial: SpatialQuery| {
                [
                    thrust_contact(
                        &spatial,
                        player,
                        Vec3::ZERO,
                        Quat::from_rotation_y(std::f32::consts::PI),
                    ),
                    thrust_contact(&spatial, player, Vec3::NEG_Z, Quat::IDENTITY),
                ]
            })
            .expect("physics resources must be initialized for both miss cases");
        assert_eq!(misses, [None, None]);
        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(2.0, 2.0, 0.2),
                Transform::from_xyz(0.0, 0.0, 1.4),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let hit = app
            .world_mut()
            .run_system_once(move |spatial: SpatialQuery| {
                thrust_contact(&spatial, player, Vec3::ZERO, Quat::IDENTITY)
            })
            .expect("the thrust must query the updated world collision tree");
        assert_eq!(
            hit.map(|contact| contact.target),
            Some(wall),
            "the caster must stop at the wall before the dummy"
        );
    }

    #[test]
    fn grounded_thrust_reaches_the_roach_hitbox() {
        let mut app = test_app();
        let player_position = Vec3::Y * 0.905;
        let player = app
            .world_mut()
            .spawn(Transform::from_translation(player_position))
            .id();
        let roach = app
            .world_mut()
            .spawn((
                RigidBody::Kinematic,
                crate::roach::collider(),
                Transform::from_xyz(0.0, crate::roach::GROUND_OFFSET, 2.4),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }

        let hit = app
            .world_mut()
            .run_system_once(move |spatial: SpatialQuery| {
                thrust_contact(&spatial, player, player_position, Quat::IDENTITY)
            })
            .expect("physics resources must be initialized for the thrust cast");
        assert_eq!(hit.map(|hit| hit.target), Some(roach));
    }

    #[test]
    fn only_a_landed_thrust_emits_one_impact() {
        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        world.spawn((
            PracticeDummy,
            TrainingTarget,
            RigidBody::Static,
            Collider::cuboid(0.72, 1.5, 0.55),
            Transform::from_xyz(GRIP_SIDE, 0.0, 2.4),
        ));
        let mut bag = crate::inventory::Inventory::default();
        assert!(bag.add(ItemKind::FieldSpear, 1, test_items()));
        assert_eq!(
            world.actor_data_mut::<Equipment>().equip(
                &mut bag,
                ItemKind::FieldSpear,
                10,
                5,
                test_items()
            ),
            Ok(true)
        );
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..3 {
            app.update();
        }

        fn swing(
            app: &mut App,
            player: Entity,
            camera_yaw: f32,
            turn_to: Option<f32>,
        ) -> Vec<crate::combat::ConfirmedHit> {
            app.world_mut().resource_mut::<Orbit>().yaw = camera_yaw;
            let mut hits = app
                .world()
                .resource::<Messages<crate::combat::ConfirmedHit>>()
                .get_cursor_current();
            let mut feedback = Vec::new();
            let mut input = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            input.reset_all();
            input.press(MouseButton::Left);
            for frame in 0..40 {
                if frame == 5
                    && let Some(yaw) = turn_to
                {
                    assert!(player_attack(app, player).active());
                    app.world_mut().resource_mut::<Orbit>().yaw = yaw;
                }
                app.update();
                app.world_mut()
                    .resource_mut::<ButtonInput<MouseButton>>()
                    .clear_just_pressed(MouseButton::Left);
                feedback.extend(
                    hits.read(
                        app.world()
                            .resource::<Messages<crate::combat::ConfirmedHit>>(),
                    )
                    .copied(),
                );
            }
            feedback
        }

        let forward_yaw = -std::f32::consts::PI;
        assert!(matches!(
            swing(&mut app, player, 0.0, Some(forward_yaw)).as_slice(),
            [crate::combat::ConfirmedHit {
                contact: Some(_),
                ..
            }]
        ));
        assert!(swing(&mut app, player, 0.0, None).is_empty());

        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(2.0, 2.0, 0.2),
            Transform::from_xyz(0.0, 0.0, 1.4),
        ));
        for _ in 0..3 {
            app.update();
        }
        assert!(
            swing(&mut app, player, forward_yaw, None).is_empty(),
            "terrain must stop feedback along with the thrust"
        );
    }

    #[test]
    fn live_menu_preserves_a_thrust_in_progress_and_blocks_new_attacks() {
        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        // An empty-handed player spawns holstered, so its click cannot
        // punch until fists are drawn with the Holster binding.
        world.entity_mut(player).insert(WeaponStance::Holstered);
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        world
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        assert!(!player_attack(&app, player).active());

        let world = app.world_mut();
        let mut bag = crate::inventory::Inventory::default();
        assert!(bag.add(ItemKind::FieldSpear, 1, test_items()));
        assert_eq!(
            world.actor_data_mut::<Equipment>().equip(
                &mut bag,
                ItemKind::FieldSpear,
                10,
                5,
                test_items()
            ),
            Ok(true)
        );
        world.entity_mut(player).insert(WeaponStance::Drawn);
        world.resource_mut::<Dialogue>().show_notice_text("Talking");
        app.update();
        assert!(!player_attack(&app, player).active());
        app.world_mut().resource_mut::<Dialogue>().clear();
        app.update();
        assert!(player_attack(&app, player).active());
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Talking");
        app.update();
        assert!(!player_attack(&app, player).active());

        app.world_mut().resource_mut::<Dialogue>().clear();
        app.update();
        assert!(player_attack(&app, player).active());
        let mut menu = PlayerMenu::default();
        menu.show(crate::ui::menu_ui::MenuTab::Inventory);
        app.insert_resource(menu);
        app.update();
        assert!(player_attack(&app, player).active());
        for _ in 0..60 {
            app.update();
        }
        assert!(!player_attack(&app, player).active());
    }

    #[test]
    fn hands_hit_together_and_recover_independently() {
        use crate::combat::Health;
        use EquipmentSlot::{MainHand, OffHand};

        use MouseButton::{Left, Right};

        fn click(app: &mut App, buttons: &[MouseButton]) {
            let mut input = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            for &button in buttons {
                input.press(button);
            }
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
        }

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        let target = world
            .spawn((
                Health::new(60.0),
                RigidBody::Static,
                Collider::cuboid(0.7, 1.5, 0.3),
                Transform::from_xyz(0.0, 0.0, 1.1),
            ))
            .id();
        let health = |app: &App| {
            app.world()
                .get::<Health>(target)
                .expect("the melee target must have health to take damage")
                .current()
        };
        world.resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);

        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Shortsword, 2, test_items()));
        assert!(bag.add(ItemKind::FieldSpear, 1, test_items()));
        let mut equipment = Equipment::default();
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::FieldSpear, 10, 5, test_items()),
            Ok(true)
        );
        app.world_mut().set_player_data(equipment.clone());
        for _ in 0..3 {
            app.update();
        }
        click(&mut app, &[Right]);
        assert!(!player_attack(&app, player).active());

        let removed = equipment.unequip(&mut bag, MainHand, test_items());
        assert_eq!(removed, Ok(true));
        assert_eq!(
            equipment.equip_in(&mut bag, OffHand, ItemKind::Shortsword, 10, 5, test_items()),
            Ok(true)
        );
        app.world_mut().set_player_data(equipment.clone());
        click(&mut app, &[Left]);
        assert!(!player_attack(&app, player).active());
        click(&mut app, &[Right]);
        assert!(player_attack(&app, player).current(Hand::Off).is_some());
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(health(&app), 53.0);

        assert_eq!(
            equipment.equip_in(
                &mut bag,
                MainHand,
                ItemKind::Shortsword,
                10,
                5,
                test_items()
            ),
            Ok(true)
        );
        app.world_mut().set_player_data(equipment);
        click(&mut app, &[Right, Left]);
        let attack = player_attack(&app, player);
        assert!(
            Hand::VARIANTS
                .iter()
                .all(|&hand| attack.current(hand).is_some())
        );
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyX);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear_just_pressed(KeyCode::KeyX);
        for _ in 0..11 {
            app.update();
        }
        assert_eq!(health(&app), 39.0);
        click(&mut app, &[Left, Right]);
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(health(&app), 39.0);
        assert!(!player_attack(&app, player).active());
        assert_eq!(
            app.world().get::<WeaponStance>(player),
            Some(&WeaponStance::Drawn)
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();

        click(&mut app, &[Left]);
        for _ in 0..4 {
            app.update();
        }
        click(&mut app, &[Right]);
        let attack = player_attack(&app, player);
        let main = attack
            .current(Hand::Main)
            .expect("the earlier main-hand swing must still be active");
        let off = attack
            .current(Hand::Off)
            .expect("the off-hand click must start a swing");
        assert!(main.elapsed > 0.0);
        assert_eq!(off.elapsed, 0.0);
        for _ in 0..7 {
            app.update();
        }
        assert_eq!(health(&app), 32.0);
        for _ in 0..14 {
            app.update();
        }
        assert_eq!(health(&app), 25.0);
        let attack = player_attack(&app, player);
        assert!(attack.current(Hand::Main).is_none());
        assert!(attack.current(Hand::Off).is_some());
        click(&mut app, &[Left]);
        assert!(player_attack(&app, player).current(Hand::Main).is_some());

        let mut menu = PlayerMenu::default();
        menu.show(crate::ui::menu_ui::MenuTab::Equipment);
        app.insert_resource(menu);
        app.world_mut().trigger(UnequipRequest(MainHand));
        assert!(!player_attack(&app, player).active());
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(health(&app), 25.0);
    }

    #[test]
    fn ron_weapon_uses_its_own_damage_and_reach_with_the_spear_profile() {
        use crate::{combat::Health, content::tests::variant_items};

        let mut app = test_app();
        let items = variant_items();
        let pike = ItemKind::parse("relay_pike").expect("valid authored item ID");
        let mut bag = Inventory::default();
        assert!(bag.add(pike, 1, &items));
        let mut equipment = Equipment::default();
        assert_eq!(equipment.equip(&mut bag, pike, 10, 5, &items), Ok(true));
        let world = app.world_mut();
        world.insert_resource(items);
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default(), equipment)).id();
        let target = world
            .spawn((
                Health::new(60.0),
                RigidBody::Static,
                Collider::cuboid(0.3, 1.5, 0.2),
                Transform::from_xyz(GRIP_SIDE, 0.0, 3.1),
            ))
            .id();
        world.resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        let swing = player_attack(&app, player)
            .current(Hand::Main)
            .expect("pike swing starts");
        assert_eq!(
            (swing.weapon(), swing.item),
            (Some(WeaponKind::Spear), Some(pike))
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Health>(target)
                .expect("target health")
                .current(),
            33.0
        );
    }

    #[test]
    fn hushcap_staff_equips_two_handed_and_sweeps_through_the_shared_resolver() {
        use crate::combat::Health;
        use EquipmentSlot::{MainHand, OffHand};

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        let target = world
            .spawn((
                Health::new(60.0),
                RigidBody::Static,
                Collider::cuboid(0.3, 1.5, 0.2),
                Transform::from_xyz(GRIP_SIDE, 0.0, 1.8),
            ))
            .id();
        world.resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);

        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Shortsword, 2, test_items()));
        assert!(bag.add(ItemKind::HushcapStaff, 1, test_items()));
        let mut equipment = Equipment::default();
        for _ in 0..2 {
            assert_eq!(
                equipment.equip(&mut bag, ItemKind::Shortsword, 10, 5, test_items()),
                Ok(true)
            );
        }
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::HushcapStaff, 1, 1, test_items()),
            Ok(true),
            "the staff needs only the minimum Strength of 1"
        );
        assert_eq!(equipment.get(MainHand), Some(ItemKind::HushcapStaff));
        assert_eq!(equipment.get(OffHand), None, "a staff takes both hands");
        assert_eq!(bag.count(ItemKind::Shortsword), 2);
        app.world_mut().set_player_data(equipment);
        for _ in 0..3 {
            app.update();
        }

        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        let swing = player_attack(&app, player)
            .current(Hand::Main)
            .expect("the staff swing starts");
        assert_eq!(
            (swing.weapon(), swing.item),
            (Some(WeaponKind::Staff), Some(ItemKind::HushcapStaff))
        );
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        for _ in 0..50 {
            app.update();
        }
        assert!(!player_attack(&app, player).active());
        assert_eq!(
            app.world()
                .get::<Health>(target)
                .expect("the dummy must have health")
                .current(),
            50.0,
            "the staff lands its catalog damage once"
        );
    }

    #[test]
    fn strength_scales_both_hands_before_target_defense() {
        use crate::{
            attributes::{AttributeId, AttributeRanks},
            combat::{Defense, Health},
            player::{CharacterProgress, SavedProgress},
        };

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut controller = Player::default();
        controller.grounded = true;
        let ranks = AttributeRanks::default().with_rank(AttributeId::Strength, 100);
        let profile = SavedProgress::capture(
            &ranks,
            CharacterProgress::default(),
            &crate::skills::SkillRanks::default(),
        );
        world.spawn((
            controller,
            Transform::default(),
            profile.player_components(crate::food::Meal::default(), test_skills()),
        ));
        let target = world
            .spawn((
                Health::new(60.0),
                Defense(3),
                RigidBody::Static,
                Collider::cuboid(0.7, 1.5, 0.3),
                Transform::from_xyz(0.0, 0.0, 1.1),
            ))
            .id();
        world.resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Shortsword, 2, test_items()));
        let mut equipment = Equipment::default();
        for _ in 0..2 {
            assert_eq!(
                equipment.equip(&mut bag, ItemKind::Shortsword, 100, 5, test_items()),
                Ok(true)
            );
        }
        app.world_mut().set_player_data(equipment);
        for _ in 0..3 {
            app.update();
        }
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.press(MouseButton::Left);
        buttons.press(MouseButton::Right);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Health>(target)
                .expect("target has health")
                .current(),
            40.0
        );
    }

    #[test]
    fn holster_uses_the_current_binding_and_blocks_attacks_until_drawn() {
        use crate::controls::Binding;
        use KeyCode::{KeyV, KeyX};
        use MouseButton::{Left, Right};
        use WeaponStance::{Drawn, Holstered};

        fn frame(app: &mut App, key: Option<KeyCode>, clicks: &[MouseButton]) {
            let world = app.world_mut();
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            if let Some(key) = key {
                keys.press(key);
            }
            let mut buttons = world.resource_mut::<ButtonInput<MouseButton>>();
            buttons.reset_all();
            for &button in clicks {
                buttons.press(button);
            }
            app.update();
        }

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();

        let stance = |app: &App| {
            *app.world()
                .get::<WeaponStance>(player)
                .expect("the player must have a weapon stance even with empty hands")
        };
        assert!(matches!(
            app.world().resource::<Keybinds>().get(Control::Holster),
            Some(Binding::Key(KeyX))
        ));
        frame(&mut app, Some(KeyX), &[]);
        assert_eq!(stance(&app), Holstered, "empty hands holster their fists");
        frame(&mut app, Some(KeyX), &[]);
        assert_eq!(stance(&app), Drawn, "empty hands draw their fists");

        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Shortsword, 1, test_items()));
        assert_eq!(
            app.world_mut().actor_data_mut::<Equipment>().equip_in(
                &mut bag,
                EquipmentSlot::OffHand,
                ItemKind::Shortsword,
                5,
                5,
                test_items(),
            ),
            Ok(true)
        );
        let mut menu = PlayerMenu::default();
        menu.show(crate::ui::menu_ui::MenuTab::Inventory);
        app.insert_resource(menu);
        frame(&mut app, Some(KeyX), &[]);
        assert_eq!(stance(&app), Drawn, "the inventory takes precedence");
        app.world_mut().remove_resource::<PlayerMenu>();
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Talking");
        frame(&mut app, Some(KeyX), &[]);
        assert_eq!(stance(&app), Drawn, "dialogue takes precedence");
        app.world_mut().resource_mut::<Dialogue>().clear();

        frame(&mut app, Some(KeyX), &[Right]);
        assert_eq!(stance(&app), Holstered);
        assert!(!player_attack(&app, player).active());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear_just_pressed(KeyX);
        app.update();
        assert_eq!(stance(&app), Holstered, "a held key toggles only once");
        frame(&mut app, None, &[Left, Right]);
        assert_eq!(stance(&app), Holstered);
        assert!(!player_attack(&app, player).active());

        app.world_mut()
            .resource_mut::<Keybinds>()
            .assign(
                Control::Holster,
                crate::controls::KeybindSlot::Primary,
                Binding::Key(KeyV),
            )
            .expect("V must be available to bind as the holster key");
        frame(&mut app, Some(KeyX), &[]);
        assert_eq!(stance(&app), Holstered);
        frame(&mut app, Some(KeyV), &[Right]);
        assert_eq!(stance(&app), Drawn);
        assert!(
            !player_attack(&app, player).active(),
            "drawing suppresses same-frame attacks"
        );
        frame(&mut app, None, &[Right]);
        assert!(player_attack(&app, player).current(Hand::Off).is_some());
    }

    #[test]
    fn drawn_fists_punch_independently_hit_once_and_reholster() {
        use crate::combat::Health;
        use KeyCode::KeyX;
        use MouseButton::{Left, Right};
        use WeaponStance::{Drawn, Holstered};

        fn click(app: &mut App, buttons: &[MouseButton]) {
            // Release any key a previous frame pressed: without the real
            // input plugin clearing it, a stale just-pressed holster key
            // would toggle again on this click.
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            let mut input = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            input.reset_all();
            for &button in buttons {
                input.press(button);
            }
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
        }

        fn frame(app: &mut App, key: Option<KeyCode>, buttons: &[MouseButton]) {
            let world = app.world_mut();
            let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            if let Some(key) = key {
                keys.press(key);
            }
            let mut input = world.resource_mut::<ButtonInput<MouseButton>>();
            input.reset_all();
            for &button in buttons {
                input.press(button);
            }
            app.update();
        }

        fn run(app: &mut App, frames: usize) {
            for _ in 0..frames {
                app.update();
            }
        }

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        // Empty-handed players spawn holstered with fists undrawn.
        world.entity_mut(player).insert(Holstered);
        let target = world
            .spawn((
                Health::new(60.0),
                RigidBody::Static,
                Collider::cuboid(0.7, 1.5, 0.3),
                Transform::from_xyz(0.0, 0.0, 1.1),
            ))
            .id();
        let health = |app: &App| {
            app.world()
                .get::<Health>(target)
                .expect("the punch target must have health to take damage")
                .current()
        };
        world.resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let stance = |app: &App| {
            *app.world()
                .get::<WeaponStance>(player)
                .expect("the player must have a weapon stance")
        };
        // One punch deals the shared Strength rounding of the fist base.
        let punch_damage =
            f64::from(crate::attributes::MeleeDamageMultiplier::default().scale(FIST_BASE_DAMAGE));
        assert!(punch_damage > 0.0, "a punch must deal its base damage");

        click(&mut app, &[Left, Right]);
        assert!(
            !player_attack(&app, player).active(),
            "holstered clicks never punch"
        );
        frame(&mut app, Some(KeyX), &[Left]);
        assert_eq!(stance(&app), Drawn, "X draws fists for empty hands");
        assert!(
            !player_attack(&app, player).active(),
            "the drawing tick cannot start a punch"
        );

        let before = health(&app);
        click(&mut app, &[Left]);
        let swing = player_attack(&app, player)
            .current(Hand::Main)
            .expect("a drawn fist starts a main-hand punch");
        assert!(swing.is_fist());
        assert_eq!(swing.weapon(), None);
        run(&mut app, 40);
        assert_eq!(health(&app), before - punch_damage);
        assert!(!player_attack(&app, player).active(), "the punch recovers");

        click(&mut app, &[Left, Right]);
        let attack = player_attack(&app, player);
        assert!(
            Hand::each(|hand| attack.current(hand).is_some_and(|swing| swing.is_fist()))
                .iter()
                .all(|fist| *fist),
            "both fists can punch at once"
        );
        run(&mut app, 15);
        assert_eq!(
            health(&app),
            before - 3.0 * punch_damage,
            "each hand hits once at its impact frame"
        );
        run(&mut app, 40);
        assert_eq!(
            health(&app),
            before - 3.0 * punch_damage,
            "recovery must not hit a second time"
        );
        assert!(!player_attack(&app, player).active());

        frame(&mut app, Some(KeyX), &[]);
        assert_eq!(stance(&app), Holstered, "X holsters drawn fists");
        click(&mut app, &[Left, Right]);
        run(&mut app, 40);
        assert_eq!(health(&app), before - 3.0 * punch_damage);

        frame(&mut app, Some(KeyX), &[]);
        assert_eq!(stance(&app), Drawn);
        let mut menu = PlayerMenu::default();
        menu.show(crate::ui::menu_ui::MenuTab::Inventory);
        app.insert_resource(menu);
        click(&mut app, &[Left]);
        assert!(
            !player_attack(&app, player).active(),
            "an open menu blocks new punches"
        );
        app.world_mut().remove_resource::<PlayerMenu>();
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Talking");
        click(&mut app, &[Left]);
        assert!(
            !player_attack(&app, player).active(),
            "dialogue blocks new punches"
        );
        app.world_mut().resource_mut::<Dialogue>().clear();
        app.world_mut().actor_data_mut::<Dodge>().start_for_test();
        click(&mut app, &[Left]);
        assert!(
            !player_attack(&app, player).active(),
            "an active dodge blocks new punches"
        );
    }

    #[test]
    fn punch_misses_out_of_range_and_cancels_when_the_loadout_fills() {
        use crate::combat::Health;
        use MouseButton::Left;

        fn click(app: &mut App) {
            let mut input = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            input.reset_all();
            input.press(Left);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
        }

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        let target = world
            .spawn((
                Health::new(60.0),
                RigidBody::Static,
                Collider::cuboid(0.7, 1.5, 0.3),
                Transform::from_xyz(0.0, 0.0, 3.0),
            ))
            .id();
        let health = |app: &App| {
            app.world()
                .get::<Health>(target)
                .expect("the punch target must have health")
                .current()
        };
        world.resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..3 {
            app.update();
        }

        click(&mut app);
        assert!(
            player_attack(&app, player)
                .current(Hand::Main)
                .is_some_and(|swing| swing.is_fist()),
            "drawn empty hands punch"
        );
        for _ in 0..40 {
            app.update();
        }
        assert_eq!(health(&app), 60.0, "an out-of-range punch misses");
        assert!(!player_attack(&app, player).active());

        app.world_mut()
            .entity_mut(target)
            .insert(Transform::from_xyz(0.0, 0.0, 1.1));
        for _ in 0..3 {
            app.update();
        }
        click(&mut app);
        assert!(player_attack(&app, player).active());
        for _ in 0..2 {
            app.update();
        }
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::FieldSpear, 1, test_items()));
        let mut equipment = Equipment::default();
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::FieldSpear, 10, 5, test_items()),
            Ok(true)
        );
        app.world_mut().set_player_data(equipment);
        for _ in 0..40 {
            app.update();
        }
        assert_eq!(
            health(&app),
            60.0,
            "filling a hand slot cancels the punch before impact"
        );
        assert!(!player_attack(&app, player).active());

        click(&mut app);
        let swing = player_attack(&app, player)
            .current(Hand::Main)
            .expect("the equipped spear starts a weapon swing");
        assert_eq!(swing.weapon(), Some(WeaponKind::Spear));
        assert!(!swing.is_fist(), "occupied hands never punch");
    }

    #[test]
    fn fists_require_a_wholly_empty_hand_loadout() {
        let items = test_items();
        let empty = Equipment::default();
        assert!(hands_empty(&empty));
        let mut attack = WeaponAttack::default();
        assert!(attack.begin_fist(Hand::Main, &empty));
        assert!(!attack.begin_fist(Hand::Main, &empty), "one swing per hand");
        assert!(
            attack.begin_fist(Hand::Off, &empty),
            "hands punch independently"
        );

        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::Shortsword, 1, items));
        let mut armed = Equipment::default();
        assert_eq!(
            armed.equip(&mut bag, ItemKind::Shortsword, 10, 5, items),
            Ok(true)
        );
        assert!(!hands_empty(&armed));
        let mut attack = WeaponAttack::default();
        assert!(!attack.begin_fist(Hand::Main, &armed));
        assert!(
            !attack.begin_fist(Hand::Off, &armed),
            "the empty slot never punches around a weapon"
        );

        let shield = ItemKind::parse("carapace_shield").expect("the shield is authored");
        let mut bag = Inventory::default();
        assert!(bag.add(shield, 1, items));
        let mut shielded = Equipment::default();
        assert_eq!(
            shielded.equip_in(&mut bag, EquipmentSlot::OffHand, shield, 10, 5, items),
            Ok(true)
        );
        let mut attack = WeaponAttack::default();
        assert!(
            !attack.begin_fist(Hand::Main, &shielded),
            "a shield disqualifies fists in both hands"
        );
        assert!(!attack.begin_fist(Hand::Off, &shielded));
    }

    #[test]
    fn a_sword_uses_the_correct_side_and_stops_at_walls_and_short_reach() {
        let mut app = test_app();
        let player = app.world_mut().spawn(Transform::default()).id();
        let close = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::sphere(0.11),
                Transform::from_xyz(0.4, 0.0, 0.45),
            ))
            .id();
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::cuboid(1.0, 1.0, 0.2),
            Transform::from_xyz(0.0, 0.0, 1.9),
        ));
        let close_hits = |app: &mut App| {
            for _ in 0..3 {
                app.update();
            }
            app.world_mut()
                .run_system_once(move |spatial: SpatialQuery| {
                    Hand::each(|hand| {
                        weapon_contact(
                            WeaponKind::Shortsword,
                            test_stats(ItemKind::Shortsword),
                            hand,
                            ItemKind::Shortsword,
                            &spatial,
                            player,
                            Vec3::ZERO,
                            Quat::IDENTITY,
                        )
                        .map(|hit| hit.target)
                    })
                })
                .expect("run the contact queries")
        };
        assert_eq!(close_hits(&mut app), [None, Some(close)]);
        let wall = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(2.0, 2.0, 0.1),
                Transform::from_xyz(0.0, 0.0, 0.2),
            ))
            .id();
        assert_eq!(close_hits(&mut app), [Some(wall), Some(wall)]);
    }

    const WIDE_SWEEP: ContentId = ContentId::new("wide_sweep");

    fn wide_sweep_modifiers(rank: u8) -> SkillModifiers {
        let ranks = SkillRanks::default().with_rank(WIDE_SWEEP, rank);
        SkillModifiers::derive(test_skills(), &ranks)
            .expect("wide sweep ranks must derive from the shipped catalog")
    }

    fn wide_sweep_multiplier(rank: u8, weapon: WeaponKind) -> f64 {
        wide_sweep_modifiers(rank).multiplier(
            SkillModifierTarget::MeleeReach,
            &SkillContext {
                weapon_kind: Some(weapon),
                ..SkillContext::default()
            },
        )
    }

    /// Centre distance at which a sphere caster's reach bound equals
    /// `multiplier`: the cast touches a sphere target whose centre is at
    /// most reach + contact radius + target radius along the ray.
    fn centre_bound(stats: WeaponStats, target_radius_m: f32, multiplier: f64) -> f32 {
        use az::CheckedAs as _;
        (f64::from(stats.reach_m) * multiplier
            + f64::from(stats.contact_radius_m + target_radius_m))
        .checked_as::<f32>()
        .expect("test distances fit in f32")
    }

    struct ReachCase {
        name: &'static str,
        item: Option<ItemKind>,
        slot: EquipmentSlot,
        button: MouseButton,
        origin: Vec3,
        direction: Vec3,
        confirmed_rank: u8,
        draft_rank: u8,
        strip_modifiers: bool,
        window_low: f64,
        window_high: f64,
        expect_hit: bool,
    }

    fn run_reach_case(case: &ReachCase) -> bool {
        use crate::combat::Health;

        let stats = case.item.map_or(FIST_STATS, test_stats);
        let target_radius_m = 0.15;
        let low = centre_bound(stats, target_radius_m, case.window_low);
        let high = centre_bound(stats, target_radius_m, case.window_high);
        let centre = case.origin + case.direction * ((low + high) / 2.0);

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        let target = world
            .spawn((
                Health::new(60.0),
                RigidBody::Static,
                Collider::sphere(target_radius_m),
                Transform::from_translation(centre),
            ))
            .id();
        if let Some(item) = case.item {
            let mut bag = Inventory::default();
            assert!(bag.add(item, 1, test_items()));
            let mut equipment = Equipment::default();
            assert_eq!(
                equipment.equip_in(&mut bag, case.slot, item, 10, 5, test_items()),
                Ok(true)
            );
            app.world_mut().set_player_data(equipment);
        }
        if case.strip_modifiers {
            app.world_mut()
                .entity_mut(player)
                .remove::<SkillModifiers>();
        } else {
            app.world_mut()
                .entity_mut(player)
                .insert(wide_sweep_modifiers(case.confirmed_rank));
        }
        if case.draft_rank > 0 {
            // Mechanism: `test_app` deliberately omits `SkillsPlugin`, so
            // replacing `SkillRanks` here simulates a proposal that has not
            // been committed. Real drafts hold proposals off the player
            // entirely (see `AttributeAllocationDraft`); only a commit
            // writes confirmed ranks for the sync to derive from. If
            // `SkillsPlugin` joins `test_app`, the precondition assert
            // below fails and this row must hold its proposal off-entity.
            app.world_mut()
                .entity_mut(player)
                .insert(SkillRanks::default().with_rank(WIDE_SWEEP, case.draft_rank));
            if let Some(item) = case.item {
                let kind = test_items()[item]
                    .attack()
                    .expect("the case weapon has melee stats")
                    .0;
                let derived = app
                    .world()
                    .get::<SkillModifiers>(player)
                    .expect("the player carries derived modifiers");
                assert_eq!(
                    derived.multiplier(
                        SkillModifierTarget::MeleeReach,
                        &SkillContext {
                            weapon_kind: Some(kind),
                            ..SkillContext::default()
                        },
                    ),
                    wide_sweep_multiplier(case.confirmed_rank, kind),
                    "draft precondition: uncommitted ranks must not sync into modifiers"
                );
            }
        }
        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..3 {
            app.update();
        }

        let authored_reach = case.item.map(|item| {
            app.world().resource::<Items>()[item]
                .attack()
                .expect("the case weapon has melee stats")
                .1
                .reach_m
        });
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.press(case.button);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        for _ in 0..40 {
            app.update();
        }

        if let (Some(item), Some(reach)) = (case.item, authored_reach) {
            assert_eq!(
                app.world().resource::<Items>()[item]
                    .attack()
                    .expect("the case weapon has melee stats")
                    .1
                    .reach_m,
                reach,
                "{}: the shared weapon definition must not change",
                case.name
            );
        }
        app.world()
            .get::<Health>(target)
            .expect("the reach target has health")
            .current()
            < 60.0
    }

    #[test]
    fn wide_sweep_reaches_only_qualifying_confirmed_swings() {
        let rank_one_spear = wide_sweep_multiplier(1, WeaponKind::Spear);
        let rank_two_spear = wide_sweep_multiplier(2, WeaponKind::Spear);
        let rank_one_staff = wide_sweep_multiplier(1, WeaponKind::Staff);
        assert!(
            rank_one_spear > 1.0 && rank_two_spear > rank_one_spear && rank_one_staff > 1.0,
            "wide sweep windows must be wide enough to place targets between \
             base and modified reach: spear {rank_one_spear}, {rank_two_spear}; \
             staff {rank_one_staff}"
        );
        // What stacking both ranks would give an additive group.
        let stacked_spear = rank_one_spear + rank_two_spear - 1.0;

        let spear_origin = Vec3::new(GRIP_SIDE, GRIP_HEIGHT, 0.0);
        let sword_origin = Vec3::new(SWORD_GRIP_OFFSET, GRIP_HEIGHT, 0.0);
        let sword_direction = Vec3::new(-SWORD_INWARD_SWEEP, 0.0, 1.0).normalize();
        let base = |name, item, slot, button, origin, direction, expect_hit| ReachCase {
            name,
            item,
            slot,
            button,
            origin,
            direction,
            confirmed_rank: 0,
            draft_rank: 0,
            strip_modifiers: false,
            window_low: 1.0,
            window_high: rank_one_spear,
            expect_hit,
        };

        let cases = [
            ReachCase {
                confirmed_rank: 1,
                ..base(
                    "spear rank one hits beyond base reach",
                    Some(ItemKind::FieldSpear),
                    EquipmentSlot::MainHand,
                    MouseButton::Left,
                    spear_origin,
                    Vec3::Z,
                    true,
                )
            },
            base(
                "spear without the perk misses at the same distance",
                Some(ItemKind::FieldSpear),
                EquipmentSlot::MainHand,
                MouseButton::Left,
                spear_origin,
                Vec3::Z,
                false,
            ),
            ReachCase {
                confirmed_rank: 1,
                window_high: rank_one_staff,
                ..base(
                    "staff rank one hits beyond base reach",
                    Some(ItemKind::HushcapStaff),
                    EquipmentSlot::MainHand,
                    MouseButton::Left,
                    spear_origin,
                    Vec3::Z,
                    true,
                )
            },
            ReachCase {
                confirmed_rank: 2,
                window_high: rank_two_spear,
                ..base(
                    "spear rank two hits beyond base reach",
                    Some(ItemKind::FieldSpear),
                    EquipmentSlot::MainHand,
                    MouseButton::Left,
                    spear_origin,
                    Vec3::Z,
                    true,
                )
            },
            ReachCase {
                confirmed_rank: 2,
                window_low: rank_two_spear,
                window_high: stacked_spear,
                ..base(
                    "spear rank two uses only the new rank beyond its reach",
                    Some(ItemKind::FieldSpear),
                    EquipmentSlot::MainHand,
                    MouseButton::Left,
                    spear_origin,
                    Vec3::Z,
                    false,
                )
            },
            ReachCase {
                confirmed_rank: 1,
                ..base(
                    "one-handed sword gains no reach from the perk",
                    Some(ItemKind::Shortsword),
                    EquipmentSlot::OffHand,
                    MouseButton::Right,
                    sword_origin,
                    sword_direction,
                    false,
                )
            },
            ReachCase {
                confirmed_rank: 1,
                ..base(
                    "fists gain no reach from the perk",
                    None,
                    EquipmentSlot::MainHand,
                    MouseButton::Left,
                    Vec3::new(-SWORD_GRIP_OFFSET, GRIP_HEIGHT, 0.0),
                    Vec3::Z,
                    false,
                )
            },
            ReachCase {
                strip_modifiers: true,
                ..base(
                    "an actor without modifiers gains no reach",
                    Some(ItemKind::FieldSpear),
                    EquipmentSlot::MainHand,
                    MouseButton::Left,
                    spear_origin,
                    Vec3::Z,
                    false,
                )
            },
            ReachCase {
                draft_rank: 2,
                ..base(
                    "a draft rank gains no reach",
                    Some(ItemKind::FieldSpear),
                    EquipmentSlot::MainHand,
                    MouseButton::Left,
                    spear_origin,
                    Vec3::Z,
                    false,
                )
            },
        ];
        for case in &cases {
            assert_eq!(
                run_reach_case(case),
                case.expect_hit,
                "{}: confirmed rank {}, draft rank {}",
                case.name,
                case.confirmed_rank,
                case.draft_rank
            );
        }
    }

    #[derive(Clone, Copy)]
    enum MidSwing {
        SwapModifiers(u8),
        CancelViaDialogue,
    }

    fn swing_with_mid_swing_change(start_rank: u8, mid: MidSwing) -> bool {
        use crate::combat::Health;

        let stats = test_stats(ItemKind::FieldSpear);
        let rank_one = wide_sweep_multiplier(1, WeaponKind::Spear);
        let target_radius_m = 0.15;
        let low = centre_bound(stats, target_radius_m, 1.0);
        let high = centre_bound(stats, target_radius_m, rank_one);
        let centre = Vec3::new(GRIP_SIDE, GRIP_HEIGHT, 0.0) + Vec3::Z * ((low + high) / 2.0);

        let mut app = test_app();
        let world = app.world_mut();
        world.spawn((
            PrimaryWindow,
            Window {
                focused: true,
                ..default()
            },
        ));
        let mut player = Player::default();
        player.grounded = true;
        let player = world.spawn((player, Transform::default())).id();
        let target = world
            .spawn((
                Health::new(60.0),
                RigidBody::Static,
                Collider::sphere(target_radius_m),
                Transform::from_translation(centre),
            ))
            .id();
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::FieldSpear, 1, test_items()));
        let mut equipment = Equipment::default();
        assert_eq!(
            equipment.equip(&mut bag, ItemKind::FieldSpear, 10, 5, test_items()),
            Ok(true)
        );
        app.world_mut().set_player_data(equipment);
        app.world_mut()
            .entity_mut(player)
            .insert(wide_sweep_modifiers(start_rank));
        app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..3 {
            app.update();
        }

        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .reset_all();
        assert!(
            player_attack(&app, player).current(Hand::Main).is_some(),
            "the spear swing must start before the mid-swing change"
        );
        match mid {
            MidSwing::SwapModifiers(rank) => {
                app.world_mut()
                    .entity_mut(player)
                    .insert(wide_sweep_modifiers(rank));
            }
            MidSwing::CancelViaDialogue => {
                app.world_mut()
                    .resource_mut::<Dialogue>()
                    .show_notice_text("Talking");
                app.update();
                assert!(
                    !player_attack(&app, player).active(),
                    "opening dialogue cancels the swing"
                );
                app.world_mut().resource_mut::<Dialogue>().clear();
            }
        }
        for _ in 0..40 {
            app.update();
        }
        app.world()
            .get::<Health>(target)
            .expect("the reach target has health")
            .current()
            < 60.0
    }

    #[test]
    fn swing_keeps_the_reach_captured_when_it_started() {
        assert!(
            swing_with_mid_swing_change(1, MidSwing::SwapModifiers(0)),
            "removing the perk mid-swing must not shorten the captured reach"
        );
        assert!(
            !swing_with_mid_swing_change(0, MidSwing::SwapModifiers(2)),
            "gaining the perk mid-swing must not lengthen the captured reach"
        );
        assert!(
            !swing_with_mid_swing_change(1, MidSwing::CancelViaDialogue),
            "a cancelled swing cannot hit"
        );
    }

    fn swing_damage_with(
        item: Option<ItemKind>,
        modifiers: Option<&SkillModifiers>,
        stationary: bool,
    ) -> u16 {
        let items = test_items();
        let mut equipment = Equipment::default();
        if let Some(kind) = item {
            let mut bag = Inventory::default();
            assert!(bag.add(kind, 1, items));
            assert_eq!(equipment.equip(&mut bag, kind, 10, 5, items), Ok(true));
        }
        let mut app = test_app();
        let player = app.world_mut().spawn(Transform::default()).id();
        let target_radius_m = 0.25;
        let origin = match item {
            Some(ItemKind::Shortsword) => Vec3::new(SWORD_GRIP_OFFSET, GRIP_HEIGHT, 0.0),
            _ => Vec3::new(GRIP_SIDE, GRIP_HEIGHT, 0.0),
        };
        let direction = match item {
            Some(ItemKind::Shortsword) => Vec3::new(-SWORD_INWARD_SWEEP, 0.0, 1.0).normalize(),
            _ => Vec3::Z,
        };
        app.world_mut().spawn((
            RigidBody::Static,
            Collider::sphere(target_radius_m),
            Transform::from_translation(origin + direction * 0.75),
        ));
        app.update();

        let mut attack = WeaponAttack::default();
        let started = if item.is_some() {
            attack.begin(Hand::Main, &equipment, items, modifiers, stationary)
        } else {
            attack.begin_fist(Hand::Main, &equipment)
        };
        assert!(started, "test swing must start");
        let melee = MeleeDamageMultiplier::default();
        let kind = attack.current(Hand::Main).expect("active swing").kind;
        let (_, recovery) = kind.timing();
        app.world_mut()
            .run_system_once(move |spatial: SpatialQuery| {
                attack
                    .strike(
                        Hand::Main,
                        &equipment,
                        recovery * 0.6,
                        melee,
                        &spatial,
                        player,
                        &Transform::default(),
                    )
                    .expect("test target stands inside every weapon reach")
                    .damage
            })
            .expect("strike runs")
    }

    #[test]
    fn melee_damage_perks_scale_only_qualifying_swings_and_lock_at_swing_start() {
        let catalog = test_skills();
        let melee = MeleeDamageMultiplier::default();
        let derive = |id: &str, rank: u8| {
            SkillModifiers::derive(
                catalog,
                &SkillRanks::default().with_rank(ContentId::new(id), rank),
            )
            .expect("shipped melee perk derives")
        };
        let expected_damage = |item: ItemKind, mods: &SkillModifiers, stationary: bool| {
            let (weapon, stats) = test_items()[item].attack().expect("weapon stats");
            let ctx = SkillContext {
                stationary,
                weapon_kind: Some(weapon),
                ..SkillContext::default()
            };
            let factor = mods.multiplier(SkillModifierTarget::MeleeDamage, &ctx);
            crate::skills::scale_damage_with_skill(
                stats.damage,
                melee.percent(),
                factor,
                MAX_MELEE_DAMAGE_MULTIPLIER,
            )
        };

        // Table: (label, perk_id, rank, item, stationary, should_boost)
        let cases = [
            (
                "close_quarters boosts shortsword",
                "close_quarters",
                1,
                ItemKind::Shortsword,
                false,
                true,
            ),
            (
                "close_quarters rank 2 replaces rank 1",
                "close_quarters",
                2,
                ItemKind::Shortsword,
                false,
                true,
            ),
            (
                "close_quarters skips spear",
                "close_quarters",
                1,
                ItemKind::FieldSpear,
                false,
                false,
            ),
            (
                "long_reach boosts spear",
                "long_reach",
                1,
                ItemKind::FieldSpear,
                false,
                true,
            ),
            (
                "long_reach skips staff",
                "long_reach",
                1,
                ItemKind::HushcapStaff,
                false,
                false,
            ),
            (
                "battlemage boosts staff",
                "battlemage",
                1,
                ItemKind::HushcapStaff,
                false,
                true,
            ),
            (
                "battlemage skips spear",
                "battlemage",
                1,
                ItemKind::FieldSpear,
                false,
                false,
            ),
            (
                "heavy_swing boosts stationary",
                "heavy_swing",
                1,
                ItemKind::FieldSpear,
                true,
                true,
            ),
            (
                "heavy_swing skips moving",
                "heavy_swing",
                1,
                ItemKind::FieldSpear,
                false,
                false,
            ),
        ];
        for (label, perk, rank, item, stationary, should_boost) in cases {
            let mods = derive(perk, rank);
            let base = swing_damage_with(Some(item), None, stationary);
            let got = swing_damage_with(Some(item), Some(&mods), stationary);
            assert_eq!(got, expected_damage(item, &mods, stationary), "{label}");
            if should_boost {
                assert!(got > base, "{label}: expected {got} > base {base}");
            } else {
                assert_eq!(got, base, "{label}: must stay at base {base}");
            }
        }

        // Higher ranks strictly improve damage without stacking prior ranks:
        // long_reach ranks 1 vs 2 on FieldSpear (base 10) and close_quarters
        // ranks 1 vs 3 on Shortsword (base 7, where ranks 1 and 2 both round to 8).
        let spear_r1 = derive("long_reach", 1);
        let spear_r2 = derive("long_reach", 2);
        let sd1 = swing_damage_with(Some(ItemKind::FieldSpear), Some(&spear_r1), false);
        let sd2 = swing_damage_with(Some(ItemKind::FieldSpear), Some(&spear_r2), false);
        assert_eq!(sd1, expected_damage(ItemKind::FieldSpear, &spear_r1, false));
        assert_eq!(sd2, expected_damage(ItemKind::FieldSpear, &spear_r2, false));
        assert!(
            sd2 > sd1,
            "long_reach rank 2 ({sd2}) must exceed rank 1 ({sd1})"
        );

        let sword_r1 = derive("close_quarters", 1);
        let sword_r3 = derive("close_quarters", 3);
        let cd1 = swing_damage_with(Some(ItemKind::Shortsword), Some(&sword_r1), false);
        let cd3 = swing_damage_with(Some(ItemKind::Shortsword), Some(&sword_r3), false);
        assert!(
            cd3 > cd1,
            "close_quarters rank 3 ({cd3}) must exceed rank 1 ({cd1})"
        );

        let heavy = derive("heavy_swing", 1);
        let (_, base_stats) = test_items()[ItemKind::FieldSpear]
            .attack()
            .expect("spear stats");
        let moving_ctx = SkillContext {
            stationary: false,
            weapon_kind: Some(WeaponKind::Spear),
            ..SkillContext::default()
        };
        assert!(
            swing_stats(base_stats, Some(&heavy), &moving_ctx).reach_m < base_stats.reach_m,
            "heavy_swing shortens reach even while moving"
        );

        // Fists ignore weapon perks and remain at base fist damage.
        assert_eq!(
            swing_damage_with(None, Some(&sword_r3), true),
            melee.scale(FIST_BASE_DAMAGE)
        );
    }
}
