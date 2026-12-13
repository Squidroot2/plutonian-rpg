#[cfg(test)]
use crate::player::PlayerWorldExt as _;
use avian3d::prelude::*;
use bevy::prelude::*;
use strum::VariantArray;

use crate::{
    GameState,
    attributes::{AttributeRanks, CarryLimits, MeleeDamageMultiplier, MovementCosts},
    combat::{CombatSystems, Contact, Hit},
    consumables::DrinkCycle,
    content::{Items, WeaponStats},
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    equipment::{Equipment, EquipmentSlot, WeaponKind},
    interaction::InteractionSystems,
    inventory::{Inventory, ItemKind},
    player::PlayerRead,
    player::{Dodge, MovementInput, Player, Stamina},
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

    pub(crate) fn begin(&mut self, hand: Hand, equipment: &Equipment, items: &Items) -> bool {
        if self.current(hand).is_some() {
            return false;
        }
        let Some(item) = equipment.get(hand.slot()) else {
            return false;
        };
        let Some((weapon, stats)) = items[item].attack() else {
            return false;
        };
        self.swings[usize::from(hand)] = Some(Swing {
            kind: SwingKind::Weapon(weapon),
            item: Some(item),
            stats,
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
        let (kind, stats) = self.advance(hand, delta)?;
        let mut hit = contact_for(
            kind,
            stats,
            hand,
            spatial,
            entity,
            pose.translation,
            pose.rotation,
        )?;
        hit.damage = melee.scale(hit.damage);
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
        &MeleeDamageMultiplier,
        Option<&AttributeRanks>,
        &Transform,
        &mut WeaponStance,
        &mut WeaponAttack,
        Option<&mut crate::blocking::BlockStance>,
        Option<&crate::powers::CastCycle>,
        Option<&DrinkCycle>,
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
        melee,
        ranks,
        transform,
        mut stance,
        mut swing,
        mut block,
        cast_cycle,
        drink_cycle,
    )) = player.single_mut()
    else {
        for (.., mut swing, mut block, _, _) in &mut player {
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
    // The toggle always applies to the player: an occupied loadout draws
    // its weapons, and a wholly empty loadout draws fists instead.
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
            if !swing.begin(hand, &equipment, &items) {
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
    spatial: &SpatialQuery,
    player: Entity,
    position: Vec3,
    facing: Quat,
) -> Option<Hit> {
    contact_for(
        SwingKind::Weapon(weapon),
        stats,
        hand,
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
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::TrainingTarget;
    use crate::content::test_items;
    use crate::equipment::{EquipmentPlugin, UnequipRequest};
    use crate::practice_dummy::PracticeDummy;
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
            spatial,
            player,
            position,
            facing,
        )
    }

    #[test]
    fn agility_accelerates_impact_and_recovery_for_every_melee_profile() {
        use crate::attributes::{AttributeId, AttributeRanks};
        for (weapon, item) in [
            (WeaponKind::Spear, ItemKind::FieldSpear),
            (WeaponKind::Staff, ItemKind::HushcapStaff),
            (WeaponKind::Shortsword, ItemKind::Shortsword),
        ] {
            let speed = AttributeRanks::default()
                .with_rank(AttributeId::Agility, 100)
                .weapon_speed();
            let mut attack = WeaponAttack::default();
            attack.swings[0] = Some(Swing {
                kind: SwingKind::Weapon(weapon),
                item: Some(item),
                stats: test_stats(item),
                elapsed: 0.0,
            });
            let (impact, recovery) = weapon.timing();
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
        let profile = SavedProgress::capture(&ranks, CharacterProgress::default());
        world.spawn((
            controller,
            Transform::default(),
            profile.player_components(crate::food::Meal::default()),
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
    fn agility_advances_punch_impact_and_recovery() {
        use crate::{
            attributes::{AttributeId, AttributeRanks},
            combat::Health,
            player::{CharacterProgress, SavedProgress},
        };

        // Drive the real attack system: it scales the frame delta by
        // `weapon_speed`, so a high-Agility player's punch must land and
        // finish recovering in fewer frames than a default player's.
        // Removing that scaling would make the two runs identical.
        fn frames_to_hit_and_recover(agility: u8) -> (usize, usize) {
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
            let ranks = AttributeRanks::default().with_rank(AttributeId::Agility, agility);
            let profile = SavedProgress::capture(&ranks, CharacterProgress::default());
            let player = world
                .spawn((
                    controller,
                    Transform::default(),
                    profile.player_components(crate::food::Meal::default()),
                ))
                .id();
            let target = world
                .spawn((
                    Health::new(60.0),
                    RigidBody::Static,
                    Collider::cuboid(0.7, 1.5, 0.3),
                    Transform::from_xyz(0.0, 0.0, 1.1),
                ))
                .id();
            world.resource_mut::<Orbit>().yaw = std::f32::consts::PI;
            world
                .resource_mut::<NextState<GameState>>()
                .set(GameState::Playing);
            for _ in 0..3 {
                app.update();
            }
            let health = |app: &App| {
                app.world()
                    .get::<Health>(target)
                    .expect("the punch target must have health")
                    .current()
            };
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Left);
            app.update();
            assert!(
                player_attack(&app, player)
                    .current(Hand::Main)
                    .is_some_and(|swing| swing.is_fist()),
                "the click must start a punch"
            );
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .reset_all();
            let mut hit_frame = None;
            let mut recovery_frame = None;
            for frame in 1..=120 {
                app.update();
                if hit_frame.is_none() && health(&app) < 60.0 {
                    hit_frame = Some(frame);
                }
                if !player_attack(&app, player).active() {
                    recovery_frame = Some(frame);
                    break;
                }
            }
            (
                hit_frame.expect("the punch must land within the frame budget"),
                recovery_frame.expect("the punch must recover within the frame budget"),
            )
        }

        let (base_hit, base_recovery) =
            frames_to_hit_and_recover(AttributeRanks::default().rank(AttributeId::Agility));
        let (fast_hit, fast_recovery) = frames_to_hit_and_recover(100);
        assert!(
            fast_hit < base_hit,
            "higher Agility must reach punch impact sooner ({fast_hit} < {base_hit} frames)"
        );
        assert!(
            fast_recovery < base_recovery,
            "higher Agility must finish punch recovery sooner ({fast_recovery} < {base_recovery} frames)"
        );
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
}
