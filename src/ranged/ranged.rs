use super::handling;

use avian3d::prelude::*;
use az::CheckedAs;
use bevy::prelude::*;
use strum::VariantArray;

use crate::{
    GameState,
    attributes::{AttributeRanks, RangedDamageMultiplier},
    combat::{CombatSystems, Contact, Dead, Hit},
    consumables::DrinkCycle,
    content::{Items, SkillModifierTarget},
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    enemy::no_dialogue,
    equipment::{Equipment, EquipmentSlot, WeaponKind},
    interaction::InteractionSystems,
    inventory::{Inventory, ItemKind},
    player::{Dodge, Player},
    skills::{SkillContext, SkillModifiers},
    ui::{HUD_TEXT_BACKING, menu_ui::PlayerMenu, text_style},
    weapon::{Hand, WeaponStance},
    world::{Area, SessionEntity},
};

pub(crate) use handling::{ChamberAction, ChamberTarget, HandleChamber};

/// Post-fire recovery before another ranged action can begin, at base Agility.
/// Matches the 12-frame fire clips so the animation and timer agree.
pub(crate) const POST_FIRE_RECOVERY_S: f32 = 0.5;
/// Dedicated aim speed in meters per second, slower than the walk.
pub(crate) const AIM_SPEED_MPS: f32 = 1.5;
/// Largest multiplier confirmed perks may apply to the aim speed or a
/// shot's spread. The ranged mechanic keeps this bound itself, whatever
/// catalog group caps allow.
const MAX_RANGED_MULTIPLIER: f64 = 2.0;
/// Muzzle offset from the player origin, rotated with the heading.
/// Shoulder height and a musket length clear of the player's own collider.
const MUZZLE_OFFSET_M: Vec3 = Vec3::new(0.0, 0.50, 1.05);
/// Slug collision radius in meters.
const SLUG_RADIUS_M: f32 = 0.06;
/// Crystal shard collision radius in meters, slimmer than the musket slug.
const SHARD_RADIUS_M: f32 = 0.035;
/// Crystal shard visual length in meters.
const SHARD_LENGTH_M: f32 = 0.14;
/// Release to the caster's right, clear of their silhouette in the follow camera.
const CRYSTAL_BOLT_RELEASE_OFFSET_M: Vec3 = Vec3::new(-0.70, 0.55, 0.80);
/// Enlarge the authored bolt for third-person readability without scaling the hit shape.
const CRYSTAL_BOLT_VISUAL_SCALE: f32 = 1.8;
/// Tightened camera distance in meters while aiming.
pub(crate) const AIM_CAMERA_DISTANCE_M: f32 = 2.6;
/// Field-of-view squeeze in degrees while aiming.
pub(crate) const AIM_FOV_SQUEEZE_DEGREES: f32 = 15.0;
/// Lateral shoulder offset in meters for the over-the-shoulder aim framing.
pub(crate) const AIM_SHOULDER_OFFSET_M: f32 = 0.55;
const CROSSHAIR_SIZE_PX: f32 = 8.0;
const CROSSHAIR_STATUS_GAP_PX: f32 = 12.0;
const CROSSHAIR_STATUS_SIZE_PX: f32 = 16.0;
const CROSSHAIR_STATUS_HORIZONTAL_PADDING_PX: f32 = 10.0;
const CROSSHAIR_STATUS_VERTICAL_PADDING_PX: f32 = 2.0;
const CROSSHAIR_STATUS_RADIUS_PX: f32 = 3.0;

/// Marker while the player holds aim with a ranged weapon drawn and the off
/// hand empty. Aim speed, the aim camera, and aimed spread all read this
/// marker.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct Aiming;

/// The in-progress ranged action for one hand. Firing recovers before that
/// hand can act again, and reloading runs until it completes or a dodge,
/// block, holster, or swap cancels it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum RangedPhase {
    #[default]
    Idle,
    Firing {
        elapsed: f32,
    },
    Reloading {
        elapsed: f32,
        item: ItemKind,
    },
    Handling {
        elapsed: f32,
        item: ItemKind,
        action: ChamberAction,
        stance: WeaponStance,
    },
}

/// The in-progress ranged action for each hand, in main-hand then off-hand
/// order. Dual-wielded pistols fire and reload independently.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct RangedCycle {
    pub(super) phases: [RangedPhase; 2],
    pub(super) bag_handling: Option<handling::BagHandling>,
}

impl RangedCycle {
    pub(crate) fn phase(self, hand: Hand) -> RangedPhase {
        self.phases[usize::from(hand)]
    }

    pub(crate) fn active(self) -> bool {
        self.bag_handling.is_some()
            || self
                .phases
                .iter()
                .any(|phase| !matches!(phase, RangedPhase::Idle))
    }

    pub(crate) fn just_fired(self) -> bool {
        self.phases
            .iter()
            .any(|phase| matches!(phase, RangedPhase::Firing { elapsed } if *elapsed == 0.0))
    }

    pub(crate) fn just_started_reload(self) -> bool {
        self.phases
            .iter()
            .any(|phase| matches!(phase, RangedPhase::Reloading { elapsed, .. } if *elapsed == 0.0))
    }

    pub(crate) fn cancel(&mut self) {
        self.phases = [RangedPhase::Idle; 2];
        self.bag_handling = None;
    }

    pub(crate) fn cancel_hand(&mut self, hand: Hand) {
        self.phases[usize::from(hand)] = RangedPhase::Idle;
    }

    #[cfg(test)]
    pub(crate) fn set_phase_for_test(&mut self, hand: Hand, phase: RangedPhase) {
        self.phases[usize::from(hand)] = phase;
    }
}

#[derive(Component)]
pub(crate) struct RangedShot {
    source: Entity,
    aim: Dir3,
    remaining_m: f32,
    speed_mps: f32,
    damage: u16,
    shape: Collider,
}

/// Shared meshes for spawned projectiles: the musket slug and the pistol's
/// crystal shard. Both stay procedural so the headless tests can fire
/// without the GLB asset pipeline.
#[derive(Resource)]
struct SlugVisuals {
    slug_mesh: Handle<Mesh>,
    slug_material: Handle<StandardMaterial>,
    shard_mesh: Handle<Mesh>,
    shard_material: Handle<StandardMaterial>,
}

/// Deterministic spread seed. Tests pin `spread_direction` directly, so the
/// resource only feeds live play.
#[derive(Resource)]
struct SpreadSeed(u64);

impl SpreadSeed {
    fn next_unit(&mut self) -> (f32, f32) {
        (self.next_24_bits(), self.next_24_bits())
    }

    /// One SplitMix64 step, reduced to a unit float from 24 random bits.
    fn next_24_bits(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let mixed = z ^ (z >> 31);
        let bits = u32::try_from((mixed >> 11) & 0xFF_FFFF).expect("masked to 24 bits");
        // CheckedAs checks range, not precision; 24 bits fit the float range.
        bits.checked_as::<f32>().expect("24 bits fit in f32") / 8_388_608.0
    }
}

/// Spread a shot direction inside a cone of `spread_deg` half-angle.
/// `spin` rotates around the base direction and `tilt` scales the angle, both
/// unit samples, so tests can pin exact deviations without randomness.
pub(crate) fn spread_direction(base: Dir3, spread_deg: f32, spin: f32, tilt: f32) -> Dir3 {
    if spread_deg <= 0.0 {
        return base;
    }
    let angle = spread_deg.to_radians() * tilt.clamp(0.0, 1.0).sqrt();
    if angle <= 0.0 {
        return base;
    }
    let azimuth = spin.clamp(0.0, 1.0) * std::f32::consts::TAU;
    let up = if base.y.abs() < 0.99 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let across = base.cross(up).normalize();
    let risen = base.cross(across);
    let tilted =
        *base * angle.cos() + (across * azimuth.cos() + risen * azimuth.sin()) * angle.sin();
    Dir3::new(tilted).unwrap_or(base)
}

fn bounded_ranged_factor(factor: f64) -> f32 {
    factor
        .clamp(0.0, MAX_RANGED_MULTIPLIER)
        .checked_as::<f32>()
        .expect("a clamped ranged multiplier fits in f32")
}

/// Bounded multiplier for movement speeds under `context`, shared by
/// ordinary travel, the dedicated aim speed, and gait cadence so every
/// gait agrees. Unconditional movement perks apply under any context;
/// conditional benefits and drawbacks apply only while their conditions
/// hold at the evaluating action.
pub(crate) fn movement_factor(modifiers: Option<&SkillModifiers>, context: &SkillContext) -> f32 {
    let factor = modifiers.map_or(1.0, |modifiers| {
        modifiers.multiplier(SkillModifierTarget::MovementSpeed, context)
    });
    bounded_ranged_factor(factor)
}

/// Aim speed after confirmed movement modifiers under `context`, copying
/// the dedicated base speed. Actors without modifiers aim at base speed,
/// and a conditional drawback applies only while its conditions hold.
pub(crate) fn effective_aim_speed_mps(
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
) -> f32 {
    AIM_SPEED_MPS * movement_factor(modifiers, context)
}

/// Copied weapon spread after confirmed spread modifiers under `context`.
/// The catalog weapon definition is never changed, spread never goes
/// negative, and a zero base spread stays zero.
fn effective_spread_deg(
    base_deg: f32,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
) -> f32 {
    let factor = modifiers.map_or(1.0, |modifiers| {
        modifiers.multiplier(SkillModifierTarget::RangedSpread, context)
    });
    (base_deg * bounded_ranged_factor(factor)).max(0.0)
}

/// Effective per-pellet damage after Marksmanship and confirmed ranged
/// damage modifiers under `context`, keeping the shared weapon definition
/// unchanged.
fn effective_ranged_damage(
    base_damage: u16,
    ranged: RangedDamageMultiplier,
    modifiers: Option<&SkillModifiers>,
    context: &SkillContext,
) -> u16 {
    let factor = modifiers.map_or(1.0, |modifiers| {
        modifiers.multiplier(SkillModifierTarget::RangedDamage, context)
    });
    crate::skills::scale_damage_with_skill(
        base_damage,
        ranged.percent(),
        factor,
        MAX_RANGED_MULTIPLIER,
    )
}

/// Facts for evaluating ranged modifiers at the moment a shot leaves:
/// the shooter is stationary when its horizontal velocity is zero, and
/// aiming only counts for the main hand that can actually aim.
fn shot_context(player: &Player, aiming: bool, profile: WeaponKind) -> SkillContext {
    SkillContext {
        stationary: player.velocity.x == 0.0 && player.velocity.z == 0.0,
        aiming,
        weapon_kind: Some(profile),
    }
}

pub(crate) struct RangedPlugin;

impl Plugin for RangedPlugin {
    fn build(&self, app: &mut App) {
        // Aim and the firing cycle read the shared actor state but only change
        // it through observer events, mirroring the equipment observers. They
        // run in PreUpdate so the Update combat readers never see an ambiguous
        // write. Shots still fly in Detect so hits resolve the same frame.
        handling::register(app);
        app.add_systems(Startup, (setup_seed, setup_visuals))
            .add_systems(
                PreUpdate,
                (aim, cycle)
                    .chain()
                    .after(crate::ui::pause)
                    .run_if(crate::world::transfer::input_unlocked)
                    .run_if(in_state(GameState::Playing))
                    .run_if(no_dialogue),
            )
            .add_systems(
                Update,
                advance_shots
                    .in_set(CombatSystems::Detect)
                    .after(InteractionSystems)
                    .run_if(in_state(GameState::Playing))
                    .run_if(no_dialogue),
            )
            .add_systems(
                Update,
                clear_shots
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            )
            .add_systems(Last, maintain.run_if(in_state(GameState::Playing)))
            .add_observer(discharge_chamber);
    }
}

fn setup_seed(mut commands: Commands) {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_nanos()).ok())
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    commands.insert_resource(SpreadSeed(seed.max(1)));
}

fn setup_visuals(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let slug_mesh = meshes.add(
        Sphere::new(1.0)
            .mesh()
            .ico(2)
            .expect("two subdivisions fit an icosphere"),
    );
    commands.insert_resource(SlugVisuals {
        slug_mesh: slug_mesh.clone(),
        slug_material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.80, 1.0),
            emissive: LinearRgba::rgb(0.9, 2.2, 3.4),
            perceptual_roughness: 0.32,
            ..default()
        }),
        shard_mesh: slug_mesh,
        shard_material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.85, 0.98, 1.0),
            emissive: LinearRgba::rgb(1.6, 2.4, 2.6),
            perceptual_roughness: 0.12,
            ..default()
        }),
    });
}

/// Dialogue opening drops aim and cancels the cycle.
/// Equipment mutations stay in observers; this only resets cycle state.
fn maintain(
    dialogue: Res<Dialogue>,
    mut players: Query<(Entity, &mut RangedCycle), With<Player>>,
    crosshairs: Query<Entity, With<CrosshairMarker>>,
    mut commands: Commands,
) {
    if !dialogue.is_open() {
        return;
    }
    for (entity, mut cycle) in &mut players {
        cycle.cancel();
        commands.entity(entity).remove::<Aiming>();
    }
    for crosshair in &crosshairs {
        commands.entity(crosshair).despawn();
    }
}

/// Empties the fired hand's chamber when a shot leaves.
#[derive(Event)]
struct DischargeChamber {
    slot: EquipmentSlot,
}

fn discharge_chamber(
    trigger: On<DischargeChamber>,
    mut players: Query<&mut Equipment, With<Player>>,
) {
    let Ok(mut equipment) = players.single_mut() else {
        return;
    };
    equipment.set_loaded(trigger.slot, false);
}

#[derive(Component)]
pub(crate) struct CrosshairMarker;

#[derive(Component)]
pub(crate) struct CrosshairStatusText;

fn spawn_crosshair(commands: &mut Commands) {
    commands
        .spawn((
            Name::new("Ranged crosshair"),
            CrosshairMarker,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|crosshair| {
            crosshair.spawn((
                Node {
                    width: px(CROSSHAIR_SIZE_PX),
                    height: px(CROSSHAIR_SIZE_PX),
                    ..default()
                },
                BackgroundColor(Color::WHITE),
                Pickable::IGNORE,
            ));
            // Only the square participates in the crosshair's centering layout.
            crosshair
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        top: percent(50),
                        left: px(0),
                        right: px(0),
                        padding: UiRect::top(px(CROSSHAIR_SIZE_PX / 2.0 + CROSSHAIR_STATUS_GAP_PX)),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_child((
                    CrosshairStatusText,
                    Text::default(),
                    text_style(CROSSHAIR_STATUS_SIZE_PX),
                    Node {
                        padding: UiRect::axes(
                            px(CROSSHAIR_STATUS_HORIZONTAL_PADDING_PX),
                            px(CROSSHAIR_STATUS_VERTICAL_PADDING_PX),
                        ),
                        border_radius: BorderRadius::all(px(CROSSHAIR_STATUS_RADIUS_PX)),
                        ..default()
                    },
                    BackgroundColor(HUD_TEXT_BACKING),
                    Visibility::Hidden,
                    Pickable::IGNORE,
                ));
        });
}

/// Holding the off-hand attack control aims a drawn ranged weapon while the
/// off hand is empty. A two-handed musket always qualifies; a pistol only
/// while wielded alone. With a weapon in each hand the control fires the
/// off-hand weapon instead, so aiming is unavailable while dual wielding.
/// The crosshair and its status label share the lifetime of the aim hold.
fn aim(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    items: Res<Items>,
    menu: Option<Res<PlayerMenu>>,
    players: Query<
        (
            Entity,
            &WeaponStance,
            &Equipment,
            Has<Aiming>,
            Option<&crate::powers::CastCycle>,
            Option<&DrinkCycle>,
            Option<&crate::player::Petting>,
        ),
        With<Player>,
    >,
    crosshairs: Query<Entity, With<CrosshairMarker>>,
    mut commands: Commands,
) {
    let menu_open = menu.is_some_and(|menu| menu.is_open());
    for (entity, stance, equipment, aiming, cast_cycle, drink_cycle, petting) in &players {
        let casting = cast_cycle.is_some_and(crate::powers::CastCycle::is_casting);
        let drinking = drink_cycle.is_some_and(DrinkCycle::is_drinking);
        let wants = !menu_open
            && !casting
            && !drinking
            && !petting.is_some_and(crate::player::Petting::is_active)
            && *stance == WeaponStance::Drawn
            && bindings.pressed_any(Control::OffHandAttack, &keys, &buttons)
            && equipment
                .get(EquipmentSlot::MainHand)
                .is_some_and(|item| items[item].ranged().is_some())
            && equipment.get(EquipmentSlot::OffHand).is_none();
        if wants && !aiming {
            commands.entity(entity).insert(Aiming);
            spawn_crosshair(&mut commands);
        } else if !wants && aiming {
            commands.entity(entity).remove::<Aiming>();
            for crosshair in &crosshairs {
                commands.entity(crosshair).despawn();
            }
        }
    }
}

/// The firing cycle, one phase per hand: fire when loaded, reload when
/// empty. Firing empties the hand's weapon and recovers; reloading consumes
/// one methane pouch on completion. Dodging, blocking, holstering, or swapping the
/// hand's weapon away cancels its reload with an empty gun.
fn cycle(
    time: Res<Time>,
    mut seed: ResMut<SpreadSeed>,
    items: Res<Items>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    spatial: SpatialQuery,
    cameras: Query<&Transform, With<crate::camera::FollowCamera>>,
    menu: Option<Res<PlayerMenu>>,
    visuals: Option<Res<SlugVisuals>>,
    mut players: Query<
        (
            Entity,
            &Player,
            &Dodge,
            &AttributeRanks,
            &RangedDamageMultiplier,
            &Transform,
            &WeaponStance,
            &Equipment,
            &Inventory,
            &mut RangedCycle,
            (
                Has<Aiming>,
                Option<&SkillModifiers>,
                Option<&crate::powers::CastCycle>,
                Option<&crate::blocking::BlockStance>,
                Option<&DrinkCycle>,
                Option<&crate::player::Petting>,
            ),
        ),
        Without<Dead>,
    >,
    mut commands: Commands,
) {
    let Ok((
        entity,
        player,
        dodge,
        ranks,
        ranged,
        transform,
        stance,
        equipment,
        bag,
        mut cycle,
        (aiming, modifiers, cast_cycle, block, drink_cycle, petting),
    )) = players.single_mut()
    else {
        return;
    };
    let blocking = block.is_some_and(|b| b.prevents_action());
    let casting = cast_cycle.is_some_and(crate::powers::CastCycle::is_casting);
    let drinking = drink_cycle.is_some_and(DrinkCycle::is_drinking);
    let petting = petting.is_some_and(crate::player::Petting::is_active);
    let speed = ranks.weapon_speed();
    let delta = time.delta_secs();
    let reload_pressed = bindings.just_pressed_any(Control::Reload, &keys, &buttons);
    let interrupted = dodge.active() || blocking;
    for &hand in Hand::VARIANTS {
        match cycle.phase(hand) {
            RangedPhase::Firing { elapsed } => {
                let elapsed = elapsed + delta;
                if elapsed >= POST_FIRE_RECOVERY_S / speed {
                    cycle.cancel_hand(hand);
                } else {
                    cycle.phases[usize::from(hand)] = RangedPhase::Firing { elapsed };
                }
            }
            phase @ (RangedPhase::Reloading { .. } | RangedPhase::Handling { .. }) => {
                handling::advance_hand(
                    &items,
                    equipment,
                    &mut cycle,
                    &mut commands,
                    hand,
                    phase,
                    *stance,
                    interrupted,
                    speed,
                    delta,
                );
            }
            RangedPhase::Idle => {
                try_fire(
                    &items,
                    &buttons,
                    &keys,
                    &bindings,
                    &spatial,
                    &cameras,
                    menu.as_deref(),
                    visuals.as_deref(),
                    &mut seed,
                    &mut commands,
                    entity,
                    player,
                    dodge,
                    ranged,
                    modifiers,
                    transform,
                    stance,
                    equipment,
                    bag,
                    &mut cycle,
                    hand,
                    aiming,
                    blocking || casting || drinking || petting,
                    reload_pressed,
                );
            }
        }
    }
    handling::advance_bag(
        &items,
        bag,
        &mut cycle,
        &mut commands,
        interrupted,
        speed,
        delta,
    );
}

/// Start the hand's shot when loaded or its reload when empty. Each hand
/// answers its own attack control, and the shared Reload control starts a
/// reload on every empty ranged hand; only an aiming main hand takes the
/// narrowed spread, since aiming is unavailable while dual wielding.
fn try_fire(
    items: &Items,
    buttons: &ButtonInput<MouseButton>,
    keys: &ButtonInput<KeyCode>,
    bindings: &Keybinds,
    spatial: &SpatialQuery,
    cameras: &Query<&Transform, With<crate::camera::FollowCamera>>,
    menu: Option<&PlayerMenu>,
    visuals: Option<&SlugVisuals>,
    seed: &mut SpreadSeed,
    commands: &mut Commands,
    entity: Entity,
    player: &Player,
    dodge: &Dodge,
    ranged: &RangedDamageMultiplier,
    modifiers: Option<&SkillModifiers>,
    transform: &Transform,
    stance: &WeaponStance,
    equipment: &Equipment,
    bag: &Inventory,
    cycle: &mut RangedCycle,
    hand: Hand,
    aiming: bool,
    blocking: bool,
    reload_pressed: bool,
) {
    let slot = hand.slot();
    if *stance == WeaponStance::Holstered
        || !player.grounded
        || dodge.active()
        || blocking
        || menu.is_some_and(|menu| menu.is_open())
    {
        return;
    }
    let attack_pressed = bindings.just_pressed_any(hand.control(), keys, buttons);
    let Some(item) = equipment.get(slot) else {
        return;
    };
    let Some((profile, details)) = items[item].ranged() else {
        return;
    };
    if !equipment.is_loaded(slot) {
        if !attack_pressed && !reload_pressed {
            return;
        }
        if bag.count(ItemKind::MethanePouch) == 0 {
            return;
        }
        cycle.phases[usize::from(hand)] = RangedPhase::Reloading { elapsed: 0.0, item };
        return;
    }
    if !attack_pressed {
        return;
    }
    let Some(visuals) = visuals else {
        return;
    };
    fire_shot(
        spatial, cameras, visuals, seed, commands, entity, player, ranged, modifiers, transform,
        cycle, hand, profile, details, aiming,
    );
}

/// Spawn one projectile per pellet at the muzzle, each with its own spread
/// roll inside the cone, aimed through the camera. The Marksmanship
/// multiplier applies to every pellet's damage. Confirmed spread perks
/// scale a copy of the weapon's cone at the moment the shot leaves, so
/// the shared weapon definition keeps its base spread.
fn fire_shot(
    spatial: &SpatialQuery,
    cameras: &Query<&Transform, With<crate::camera::FollowCamera>>,
    visuals: &SlugVisuals,
    seed: &mut SpreadSeed,
    commands: &mut Commands,
    entity: Entity,
    player: &Player,
    ranged: &RangedDamageMultiplier,
    modifiers: Option<&SkillModifiers>,
    transform: &Transform,
    cycle: &mut RangedCycle,
    hand: Hand,
    profile: WeaponKind,
    details: crate::content::RangedDetails,
    aiming: bool,
) {
    let muzzle = transform.translation + transform.rotation * MUZZLE_OFFSET_M;
    let base = aim_direction(spatial, cameras, entity, transform, muzzle, details);
    let base_spread = if hand == Hand::Main && aiming {
        details.stats.aimed_spread_deg
    } else {
        details.stats.hip_spread_deg
    };
    let context = shot_context(player, aiming && hand == Hand::Main, profile);
    let spread = effective_spread_deg(base_spread, modifiers, &context);
    let damage = effective_ranged_damage(details.stats.damage, *ranged, modifiers, &context);
    let (name, mesh, material, radius, length) = match profile {
        WeaponKind::Pistol => (
            "Pistol shot",
            visuals.shard_mesh.clone(),
            visuals.shard_material.clone(),
            SHARD_RADIUS_M,
            SHARD_LENGTH_M,
        ),
        _ => (
            "Musket shot",
            visuals.slug_mesh.clone(),
            visuals.slug_material.clone(),
            SLUG_RADIUS_M,
            SLUG_RADIUS_M * 1.55,
        ),
    };
    for _ in 0..details.stats.pellets.max(1) {
        let (spin, tilt) = seed.next_unit();
        let aim = spread_direction(base, spread, spin, tilt);
        let projectile = commands
            .spawn((
                SessionEntity,
                Name::new(name),
                RangedShot {
                    source: entity,
                    aim,
                    remaining_m: details.stats.travel_m,
                    speed_mps: details.stats.speed_mps,
                    damage,
                    shape: Collider::sphere(radius),
                },
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(muzzle)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Z, *aim))
                    .with_scale(Vec3::new(radius, radius, length)),
            ))
            .id();
        crate::world::own_in_area(commands, projectile, player.area);
    }
    commands.trigger(DischargeChamber { slot: hand.slot() });
    cycle.phases[usize::from(hand)] = RangedPhase::Firing { elapsed: 0.0 };
}

/// Spawn a Power projectile along the shared ranged projectile path, aimed at
/// the camera's centre with no spread.
pub(crate) fn spawn_power_projectile(
    commands: &mut Commands,
    spatial: &SpatialQuery,
    cameras: &Query<&Transform, With<crate::camera::FollowCamera>>,
    scene: Option<&Handle<WorldAsset>>,
    source: Entity,
    area: Area,
    transform: &Transform,
    damage: u16,
    speed_mps: f32,
    travel_m: f32,
) {
    let release = transform.translation + transform.rotation * CRYSTAL_BOLT_RELEASE_OFFSET_M;
    let aim = aim_direction_to(spatial, cameras, source, transform, release, travel_m);
    let mut entity = commands.spawn((
        SessionEntity,
        Name::new("Crystal bolt"),
        RangedShot {
            source,
            aim,
            remaining_m: travel_m,
            speed_mps,
            damage,
            shape: Collider::sphere(SHARD_RADIUS_M),
        },
        Transform::from_translation(release).with_rotation(Quat::from_rotation_arc(Vec3::Z, *aim)),
    ));
    if let Some(scene) = scene {
        entity.with_child((
            WorldAssetRoot(scene.clone()),
            Transform::from_scale(Vec3::splat(CRYSTAL_BOLT_VISUAL_SCALE)),
        ));
    }
    let projectile = entity.id();
    crate::world::own_in_area(commands, projectile, area);
}

/// Aim through the camera crosshair: cast from the camera, then shoot from
/// the muzzle toward the first surface or the maximum travel. Hip fire takes
/// the same path with no crosshair or camera change, only wider spread.
fn aim_direction(
    spatial: &SpatialQuery,
    cameras: &Query<&Transform, With<crate::camera::FollowCamera>>,
    shooter: Entity,
    transform: &Transform,
    muzzle: Vec3,
    details: crate::content::RangedDetails,
) -> Dir3 {
    aim_direction_to(
        spatial,
        cameras,
        shooter,
        transform,
        muzzle,
        details.stats.travel_m,
    )
}

fn aim_direction_to(
    spatial: &SpatialQuery,
    cameras: &Query<&Transform, With<crate::camera::FollowCamera>>,
    shooter: Entity,
    transform: &Transform,
    muzzle: Vec3,
    travel_m: f32,
) -> Dir3 {
    let fallback = Dir3::new(transform.rotation * Vec3::Z).expect("facing is finite");
    let Ok(camera) = cameras.single() else {
        return fallback;
    };
    let forward = camera.forward();
    let point = spatial
        .cast_ray(
            camera.translation,
            forward,
            travel_m,
            false,
            &SpatialQueryFilter::from_excluded_entities([shooter]),
        )
        .map(|hit| camera.translation + *forward * hit.distance)
        .unwrap_or(camera.translation + *forward * travel_m);
    Dir3::new(point - muzzle).unwrap_or(fallback)
}

/// Fly player shots into the first body or world surface, like enemy spit.
/// The shared resolver turns a hit on a healthless target into feedback.
fn advance_shots(
    time: Res<Time>,
    spatial: SpatialQuery,
    players: Query<(), (With<Player>, Without<Dead>)>,
    mut shots: Query<(Entity, &mut RangedShot, &mut Transform)>,
    mut hits: MessageWriter<Hit>,
    mut commands: Commands,
) {
    for (entity, mut shot, mut transform) in &mut shots {
        if !players.contains(shot.source) {
            commands.entity(entity).despawn();
            continue;
        }
        let distance = shot.remaining_m.min(shot.speed_mps * time.delta_secs());
        if distance == 0.0 {
            continue;
        }
        let filter = SpatialQueryFilter::from_excluded_entities([shot.source]);
        if let Some(hit) = spatial.cast_shape(
            &shot.shape,
            transform.translation,
            Quat::IDENTITY,
            shot.aim,
            &ShapeCastConfig {
                compute_contact_on_penetration: true,
                ..ShapeCastConfig::from_max_distance(distance)
            },
            &filter,
        ) {
            if hit.entity != shot.source {
                hits.write(Hit {
                    source: shot.source,
                    target: hit.entity,
                    damage: shot.damage,
                    contact: Some(Contact {
                        position: hit.point1,
                        normal: hit.normal1,
                    }),
                    origin: crate::combat::AttackOrigin::Projectile,
                });
            }
            commands.entity(entity).despawn();
        } else if distance >= shot.remaining_m {
            commands.entity(entity).despawn();
        } else {
            transform.translation += *shot.aim * distance;
            shot.remaining_m -= distance;
        }
    }
}

/// Shots vanish with a defeated shooter, matching enemy spit.
fn clear_shots(
    defeated: Query<(), (With<Player>, Added<Dead>)>,
    shots: Query<(Entity, &RangedShot)>,
    mut commands: Commands,
) {
    for (entity, shot) in &shots {
        if defeated.contains(shot.source) {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{
        menu_ui::MenuTab,
        ranged_hud::{
            RangedHudPlugin, RangedSlotKind, displayed_pouch_label, displayed_slot_label,
        },
    };
    use crate::{
        attributes::AttributeId,
        content::{ContentId, test_items, test_skills},
        dialogue::Dialogue,
        inventory::InventoryNotice,
        skills::SkillRanks,
        test_app::{base_app, finish_app},
    };
    use std::time::Duration;

    fn test_app() -> App {
        test_app_with(|_| {})
    }

    fn test_app_with(configure: impl FnOnce(&mut App)) -> App {
        let mut app = base_app(Duration::from_millis(20));
        app.init_resource::<Dialogue>()
            .init_resource::<Keybinds>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins((
                crate::combat::CombatPlugin,
                crate::equipment::EquipmentPlugin,
                RangedPlugin,
            ));
        configure(&mut app);
        finish_app(&mut app, 0);
        app
    }

    fn musket_details() -> crate::content::RangedDetails {
        test_items()[ItemKind::MethaneMusket]
            .ranged()
            .expect("shipped musket is a ranged weapon")
            .1
    }

    fn pistol_details() -> crate::content::RangedDetails {
        test_items()[ItemKind::ScatterPistol]
            .ranged()
            .expect("shipped pistol is a ranged weapon")
            .1
    }

    #[test]
    fn full_tilt_reaches_but_never_passes_the_cone_edge() {
        let base = Dir3::Z;
        for spin in [0.0, 0.25, 0.5, 0.75] {
            let shot = spread_direction(base, 4.0, spin, 1.0);
            let deviation = (*base).angle_between(*shot).to_degrees();
            assert!(
                (deviation - 4.0).abs() < 0.01,
                "spin {spin} must sit on the cone edge, got {deviation}"
            );
        }
    }

    fn spawn_shooter(app: &mut App, ranks: AttributeRanks, item: ItemKind, loaded: u32) -> Entity {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 3, test_items()));
        assert!(bag.deposit(item, loaded.max(1), loaded, test_items()));
        let mut equipment = Equipment::default();
        equipment
            .equip(
                &mut bag,
                item,
                ranks.rank(AttributeId::Strength),
                ranks.rank(AttributeId::Marksmanship),
                test_items(),
            )
            .expect("test ranged weapon equips");
        let mut player = Player::default();
        player.area = Area::Surface;
        player.grounded = true;
        // The rank-derived bundle carries the Marksmanship-scaled multiplier.
        let bundle = ranks.actor_components();
        app.world_mut()
            .spawn((
                player,
                Transform::from_xyz(0.0, 0.91, 0.0),
                RangedCycle::default(),
                bundle,
                Dodge::default(),
                WeaponStance::Drawn,
                equipment,
                bag,
            ))
            .id()
    }

    /// Spawn a shooter carrying an explicit confirmed-modifier capability,
    /// as skill synchronisation would derive it for a learned perk rank.
    fn spawn_shooter_with_modifiers(
        app: &mut App,
        ranks: AttributeRanks,
        item: ItemKind,
        loaded: u32,
        modifiers: Option<SkillModifiers>,
    ) -> Entity {
        let player = spawn_shooter(app, ranks, item, loaded);
        if let Some(modifiers) = modifiers {
            app.world_mut().entity_mut(player).insert(modifiers);
        }
        player
    }

    /// Modifiers derived from the shipped catalog for `steady_aim`, so the
    /// cases read magnitudes from authored data instead of restating them.
    fn steady_aim_modifiers(rank: u8) -> SkillModifiers {
        let ranks = SkillRanks::default().with_rank(ContentId::new("steady_aim"), rank);
        SkillModifiers::derive(test_skills(), &ranks).expect("steady aim derives from the catalog")
    }

    fn spawn_target(app: &mut App, position: Vec3, health: f64) -> Entity {
        app.world_mut()
            .spawn((
                Transform::from_translation(position),
                RigidBody::Static,
                Collider::cuboid(0.5, 1.0, 0.5),
                crate::combat::Health::new(health),
            ))
            .id()
    }

    fn press_attack(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
    }

    fn clear_attack(app: &mut App) {
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.release(MouseButton::Left);
        buttons.clear_just_pressed(MouseButton::Left);
    }

    fn press_aim(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
    }

    fn clear_aim(app: &mut App) {
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.release(MouseButton::Right);
        buttons.clear_just_pressed(MouseButton::Right);
    }

    /// Spawn a shooter with an explicit main-hand weapon and an optional
    /// off-hand weapon. Each tuple carries the item, the stack quantity, and
    /// the loaded count drawn from it.
    fn spawn_pair(
        app: &mut App,
        ranks: AttributeRanks,
        main: Option<(ItemKind, u32, u32)>,
        off: Option<(ItemKind, u32, u32)>,
    ) -> Entity {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 3, test_items()));
        let ranks_of = || {
            (
                ranks.rank(AttributeId::Strength),
                ranks.rank(AttributeId::Marksmanship),
            )
        };
        if let Some((item, quantity, loaded)) = main {
            assert!(bag.deposit(item, quantity, loaded, test_items()));
        }
        if let Some((item, quantity, loaded)) = off {
            assert!(bag.deposit(item, quantity, loaded, test_items()));
        }
        let mut equipment = Equipment::default();
        if let Some((item, _, _)) = main {
            let (strength, marksmanship) = ranks_of();
            equipment
                .equip(&mut bag, item, strength, marksmanship, test_items())
                .expect("test main-hand weapon equips");
        }
        if let Some((item, _, _)) = off {
            let (strength, marksmanship) = ranks_of();
            equipment
                .equip(&mut bag, item, strength, marksmanship, test_items())
                .expect("test off-hand weapon equips");
        }
        let mut player = Player::default();
        player.area = Area::Surface;
        player.grounded = true;
        // The rank-derived bundle carries the Marksmanship-scaled multiplier.
        let bundle = ranks.actor_components();
        app.world_mut()
            .spawn((
                player,
                Transform::from_xyz(0.0, 0.91, 0.0),
                RangedCycle::default(),
                bundle,
                Dodge::default(),
                WeaponStance::Drawn,
                equipment,
                bag,
            ))
            .id()
    }

    /// Spawn two pistols, one per hand. The second equip routes to the off
    /// hand because the main hand already holds a one-handed weapon.
    /// Loaded copies are drawn first, so a (1, 0) split loads the main hand.
    fn spawn_dual_pistols(
        app: &mut App,
        ranks: AttributeRanks,
        main_loaded: u32,
        off_loaded: u32,
    ) -> Entity {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 3, test_items()));
        assert!(bag.deposit(
            ItemKind::ScatterPistol,
            2,
            main_loaded + off_loaded,
            test_items()
        ));
        let mut equipment = Equipment::default();
        for _ in 0..2 {
            equipment
                .equip(
                    &mut bag,
                    ItemKind::ScatterPistol,
                    ranks.rank(AttributeId::Strength),
                    ranks.rank(AttributeId::Marksmanship),
                    test_items(),
                )
                .expect("test pistol equips");
        }
        assert_eq!(
            equipment.get(EquipmentSlot::OffHand),
            Some(ItemKind::ScatterPistol),
            "the second pistol routes to the off hand"
        );
        let mut player = Player::default();
        player.area = Area::Surface;
        player.grounded = true;
        // The rank-derived bundle carries the Marksmanship-scaled multiplier.
        let bundle = ranks.actor_components();
        app.world_mut()
            .spawn((
                player,
                Transform::from_xyz(0.0, 0.91, 0.0),
                RangedCycle::default(),
                bundle,
                Dodge::default(),
                WeaponStance::Drawn,
                equipment,
                bag,
            ))
            .id()
    }

    /// Fixed spread seed reset before a case shot, so paired cases fire
    /// the same spin and tilt samples and deviations scale exactly with
    /// the effective cone.
    const STEADY_SPREAD_SEED: u64 = 0x5eed_7910;

    /// Fire one lone-pistol shot in a fresh app at the given perk rank,
    /// stationary state, and aim state, returning the widest pellet
    /// deviation. A moving case carries a nonzero horizontal velocity,
    /// which is the fact the firing action reads for stationarity.
    fn fired_pistol_max_deviation(rank: u8, stationary: bool, aiming: bool) -> f32 {
        let mut app = playing_app();
        let modifiers = (rank > 0).then(|| steady_aim_modifiers(rank));
        let player = spawn_shooter_with_modifiers(
            &mut app,
            AttributeRanks::default(),
            ItemKind::ScatterPistol,
            1,
            modifiers,
        );
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .insert_resource(SpreadSeed(STEADY_SPREAD_SEED));
        if !stationary {
            app.world_mut()
                .get_mut::<Player>(player)
                .expect("shooter body")
                .velocity = Vec3::X;
        }
        if aiming {
            press_aim(&mut app);
            app.update();
            app.update();
            assert!(
                app.world().get::<Aiming>(player).is_some(),
                "the case shot is aimed"
            );
        }
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(shots(&mut app), 6, "one case shot fires every pellet");
        let deviation = max_deviation_deg(&mut app);
        if aiming {
            clear_aim(&mut app);
            app.update();
            assert!(
                app.world().get::<Aiming>(player).is_none(),
                "leaving aim ends the aim hold after the shot"
            );
            assert_eq!(crosshair_count(&mut app), 0);
        }
        deviation
    }

    /// Widest pellet deviation from straight ahead, in degrees.
    fn max_deviation_deg(app: &mut App) -> f32 {
        let mut query = app.world_mut().query::<&RangedShot>();
        query
            .iter(app.world())
            .map(|shot| (*Dir3::Z).angle_between(*shot.aim).to_degrees())
            .fold(0.0, f32::max)
    }

    fn is_loaded(app: &App, player: Entity, slot: EquipmentSlot) -> bool {
        app.world()
            .get::<Equipment>(player)
            .expect("player gear")
            .is_loaded(slot)
    }

    fn health_of(app: &App, entity: Entity) -> f64 {
        app.world()
            .get::<crate::combat::Health>(entity)
            .expect("target health")
            .current()
    }

    fn shots(app: &mut App) -> usize {
        let mut query = app.world_mut().query::<&RangedShot>();
        query.iter(app.world()).count()
    }

    fn pouch_count(app: &App, player: Entity) -> u32 {
        app.world()
            .get::<Inventory>(player)
            .expect("player bag")
            .count(ItemKind::MethanePouch)
    }

    #[test]
    fn menu_chamber_actions_take_time_and_conserve_pouches_for_the_selected_hand() {
        let mut app = test_app_with(|app| {
            let mut menu = PlayerMenu::default();
            menu.show(MenuTab::Inventory);
            app.insert_resource(menu).add_plugins(RangedHudPlugin);
        });
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::ScatterPistol,
            0,
        );
        let mut bag = app.world().get::<Inventory>(player).expect("bag").clone();
        assert!(bag.deposit(ItemKind::ScatterPistol, 1, 1, test_items()));
        let mut equipment = app
            .world()
            .get::<Equipment>(player)
            .expect("equipment")
            .clone();
        assert_eq!(
            equipment.equip_in(
                &mut bag,
                EquipmentSlot::OffHand,
                ItemKind::ScatterPistol,
                5,
                5,
                test_items(),
            ),
            Ok(true)
        );
        app.world_mut().entity_mut(player).insert((bag, equipment));
        let target = ChamberTarget::Equipped(ItemKind::ScatterPistol, EquipmentSlot::MainHand);
        for stance in [WeaponStance::Drawn, WeaponStance::Holstered] {
            app.world_mut().entity_mut(player).insert(stance);
            for (action, loaded, remaining) in [
                (ChamberAction::Load, true, 2),
                (ChamberAction::Unload, false, 3),
            ] {
                let before = pouch_count(&app, player);
                app.world_mut().trigger(HandleChamber { target, action });
                app.world_mut().trigger(HandleChamber { target, action });
                app.update();
                assert_ne!(phase_of(&app, player, Hand::Main), RangedPhase::Idle);
                assert_eq!(pouch_count(&app, player), before);
                assert_eq!(is_loaded(&app, player, EquipmentSlot::MainHand), !loaded);
                advance_until_idle(&mut app, player, Hand::Main);
                assert_eq!(pouch_count(&app, player), remaining);
                assert_eq!(is_loaded(&app, player, EquipmentSlot::MainHand), loaded);
                assert!(is_loaded(&app, player, EquipmentSlot::OffHand));
                app.insert_resource(PlayerMenu::default());
                app.update();
                assert_eq!(
                    displayed_pouch_label(app.world_mut()),
                    Some(format!("Pouches: {remaining}"))
                );
                assert_eq!(
                    displayed_slot_label(app.world_mut(), RangedSlotKind::OneHand(Hand::Main)),
                    Some(if loaded { "Loaded" } else { "Empty" })
                );
                app.world_mut()
                    .resource_mut::<PlayerMenu>()
                    .show(MenuTab::Inventory);
            }
        }
    }

    #[test]
    fn menu_chamber_actions_affect_one_bag_copy_and_unload_is_atomic_when_full() {
        let mut app = test_app();
        let item = ItemKind::ScatterPistol;
        let player = spawn_shooter(&mut app, AttributeRanks::default(), item, 0);
        let world = app.world_mut();
        assert!(
            world
                .get_mut::<Inventory>(player)
                .expect("bag")
                .deposit(item, 3, 1, test_items())
        );
        let (neighbor, key) = {
            let bag = world.get::<Inventory>(player).expect("bag");
            let mut empty_pistols = bag.entries_of(item).filter(|entry| !entry.loaded());
            let neighbor = empty_pistols.next().expect("other empty pistol").key;
            let key = empty_pistols.next().expect("selected empty pistol").key;
            (neighbor, key)
        };
        let target = ChamberTarget::Bag { item, key };
        for (action, loaded, pouches) in
            [(ChamberAction::Load, 2, 2), (ChamberAction::Unload, 1, 3)]
        {
            app.world_mut().trigger(HandleChamber { target, action });
            app.update();
            assert!(
                app.world()
                    .get::<RangedCycle>(player)
                    .expect("cycle")
                    .chamber_busy(target)
            );
            assert_ne!(
                app.world()
                    .get::<Inventory>(player)
                    .expect("bag")
                    .loaded_count(item),
                loaded
            );
            if action == ChamberAction::Load {
                assert!(
                    app.world_mut()
                        .get_mut::<Inventory>(player)
                        .expect("bag")
                        .take_entry(neighbor, 1)
                        .is_some(),
                    "moving a different pistol must not cancel this load"
                );
            }
            finish_bag_handling(&mut app, player, target);
            let bag = app.world().get::<Inventory>(player).expect("bag");
            assert_eq!(
                bag.entry(key).expect("selected pistol").loaded(),
                action == ChamberAction::Load
            );
            assert_eq!(
                (
                    bag.count(item),
                    bag.loaded_count(item),
                    pouch_count(&app, player)
                ),
                (2, loaded, pouches)
            );
        }
        let world = app.world_mut();
        assert!(world.get_mut::<Inventory>(player).expect("bag").add(
            ItemKind::MethanePouch,
            u32::MAX - 3,
            test_items()
        ));
        let key = world
            .get::<Inventory>(player)
            .expect("bag")
            .entries_of(item)
            .find(|entry| entry.loaded())
            .expect("loaded pistol")
            .key;
        let target = ChamberTarget::Bag { item, key };
        world.init_resource::<PlayerMenu>();
        world.resource_mut::<PlayerMenu>().show(MenuTab::Inventory);
        world.trigger(HandleChamber {
            target,
            action: ChamberAction::Unload,
        });
        finish_bag_handling(&mut app, player, target);
        let bag = app.world().get::<Inventory>(player).expect("bag");
        assert_eq!(bag.loaded_count(item), 1);
        assert_eq!(pouch_count(&app, player), u32::MAX);
        assert!(
            app.world()
                .resource::<InventoryNotice>()
                .0
                .contains("cannot accept")
        );
    }

    #[test]
    fn bag_handling_cancels_when_the_selected_entry_leaves_even_if_it_returns() {
        let item = ItemKind::ScatterPistol;
        for (action, loaded) in [(ChamberAction::Load, false), (ChamberAction::Unload, true)] {
            let mut app = test_app();
            let player = spawn_shooter(&mut app, AttributeRanks::default(), item, 0);
            let world = app.world_mut();
            let mut bag = world.get_mut::<Inventory>(player).expect("bag");
            assert!(bag.deposit(item, 2, u32::from(loaded) * 2, test_items()));
            let key = bag
                .entries_of(item)
                .last()
                .expect("one of two identical pistols")
                .key;
            let target = ChamberTarget::Bag { item, key };
            world.trigger(HandleChamber { target, action });
            app.update();
            assert!(
                app.world()
                    .get::<RangedCycle>(player)
                    .expect("cycle")
                    .chamber_busy(target)
            );
            let before = pouch_count(&app, player);

            let mut bag = app.world_mut().get_mut::<Inventory>(player).expect("bag");
            let mut chest = Inventory::default();
            assert!(bag.transfer_entry(&mut chest, key, 1));
            let chest_key = chest.entries().next().expect("stored pistol").key;
            assert!(chest.transfer_entry(&mut bag, chest_key, 1));
            finish_bag_handling(&mut app, player, target);

            let bag = app.world().get::<Inventory>(player).expect("bag");
            assert!(bag.entry(key).is_none());
            assert_eq!(bag.count(item), 2);
            assert_eq!(bag.loaded_count(item), u32::from(loaded) * 2);
            assert_eq!(pouch_count(&app, player), before);
        }
    }

    fn finish_bag_handling(app: &mut App, player: Entity, target: ChamberTarget) {
        let elapsed = app.world().resource::<Time>().elapsed();
        while app
            .world()
            .get::<RangedCycle>(player)
            .expect("cycle")
            .chamber_busy(target)
        {
            assert!(app.world().resource::<Time>().elapsed() - elapsed < Duration::from_secs(10));
            app.update();
        }
    }

    fn crosshair_count(app: &mut App) -> usize {
        let mut query = app.world_mut().query::<&CrosshairMarker>();
        query.iter(app.world()).count()
    }

    fn aimed_hud_app(item: ItemKind, loaded: u32) -> (App, Entity, Entity) {
        let mut app = test_app_with(|app| {
            app.init_resource::<PlayerMenu>()
                .add_plugins(RangedHudPlugin);
        });
        let player = spawn_shooter(&mut app, AttributeRanks::default(), item, loaded);
        press_aim(&mut app);
        app.update();
        assert!(app.world().get::<Aiming>(player).is_some());
        let world = app.world_mut();
        let label = world
            .query_filtered::<Entity, With<CrosshairStatusText>>()
            .single(world)
            .expect("aiming spawns a status label");
        (app, player, label)
    }

    fn assert_crosshair_status(app: &App, label: Entity, expected: Option<&str>) {
        let label = app.world().entity(label);
        let visibility = *label.get::<Visibility>().expect("status visibility");
        if let Some(expected) = expected {
            assert_eq!(visibility, Visibility::Inherited);
            assert_eq!(label.get::<Text>().expect("status text").0, expected);
            let color = label.get::<TextColor>().expect("status color").0.to_srgba();
            assert!(color.red > color.green);
            if expected == "Reloading" {
                assert!(color.green > color.blue, "reloading is amber");
            } else {
                assert!(color.green == color.blue, "empty is red");
            }
        } else {
            assert_eq!(visibility, Visibility::Hidden);
        }
    }

    #[test]
    fn aimed_crosshair_follows_fire_and_reload_for_musket_and_lone_pistol() {
        for item in [ItemKind::MethaneMusket, ItemKind::ScatterPistol] {
            let (mut app, player, label) = aimed_hud_app(item, 1);
            assert_crosshair_status(&app, label, None);

            press_attack(&mut app);
            app.update();
            clear_attack(&mut app);
            assert_crosshair_status(&app, label, Some("Empty!"));
            assert!(!is_loaded(&app, player, EquipmentSlot::MainHand));

            advance_until_idle(&mut app, player, Hand::Main);
            if item == ItemKind::MethaneMusket {
                press_attack(&mut app);
                app.update();
                clear_attack(&mut app);
            } else {
                tap_reload(&mut app);
            }
            assert!(is_reloading(&app, player, Hand::Main));
            assert_crosshair_status(&app, label, Some("Reloading"));

            let changed_ticks = |app: &App| {
                let label = app.world().entity(label);
                (
                    label.get_ref::<Text>().expect("status text").last_changed(),
                    label
                        .get_ref::<TextColor>()
                        .expect("status color")
                        .last_changed(),
                    label
                        .get_ref::<Visibility>()
                        .expect("status visibility")
                        .last_changed(),
                )
            };
            let ticks = changed_ticks(&app);
            app.update();
            assert!(is_reloading(&app, player, Hand::Main));
            assert_eq!(changed_ticks(&app), ticks);

            finish_reloads(&mut app, player, &[Hand::Main]);
            assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
            assert!(app.world().get::<Aiming>(player).is_some());
            assert_crosshair_status(&app, label, None);

            clear_aim(&mut app);
            app.update();
            assert_eq!(crosshair_count(&mut app), 0);
            assert!(app.world().get_entity(label).is_err());
        }
    }

    #[test]
    fn empty_aim_shows_a_warning_below_the_square_even_without_pouches() {
        for item in [ItemKind::MethaneMusket, ItemKind::ScatterPistol] {
            let (mut app, player, label) = aimed_hud_app(item, 0);
            assert_crosshair_status(&app, label, Some("Empty!"));

            let world = app.world();
            let row = world.get::<ChildOf>(label).expect("label row").parent();
            let crosshair = world.get::<ChildOf>(row).expect("crosshair root").parent();
            assert!(world.get::<CrosshairMarker>(crosshair).is_some());
            let row_node = world.get::<Node>(row).expect("status row layout");
            assert_eq!(row_node.position_type, PositionType::Absolute);
            assert_eq!(row_node.top, percent(50));
            assert_eq!(row_node.justify_content, JustifyContent::Center);
            assert_eq!(
                world
                    .get::<BackgroundColor>(label)
                    .expect("label backing")
                    .0,
                HUD_TEXT_BACKING
            );

            let pouches = pouch_count(&app, player);
            assert!(
                app.world_mut()
                    .get_mut::<Inventory>(player)
                    .expect("player bag")
                    .remove(ItemKind::MethanePouch, pouches)
            );
            tap_reload(&mut app);
            assert_crosshair_status(&app, label, Some("Empty!"));
            assert!(
                app.world().resource::<InventoryNotice>().0.is_empty(),
                "an in-play reload refusal writes no notice"
            );

            app.world_mut()
                .resource_mut::<Dialogue>()
                .show_notice_text("Dialogue");
            app.update();
            assert_eq!(crosshair_count(&mut app), 0);
            assert!(app.world().get_entity(label).is_err());
        }
    }

    #[test]
    fn crosshair_status_hides_when_gameplay_cannot_display_it() {
        let (mut app, player, label) = aimed_hud_app(ItemKind::MethaneMusket, 0);
        assert_crosshair_status(&app, label, Some("Empty!"));

        // Run the UI refresh without aim cleanup to exercise a surviving crosshair.
        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Equipment);
        app.world_mut().run_schedule(Update);
        assert_crosshair_status(&app, label, None);

        app.world_mut().insert_resource(PlayerMenu::default());
        app.world_mut().run_schedule(Update);
        assert_crosshair_status(&app, label, Some("Empty!"));

        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Dialogue");
        app.world_mut().run_schedule(Update);
        assert_crosshair_status(&app, label, None);

        app.world_mut().resource_mut::<Dialogue>().clear();
        app.world_mut().run_schedule(Update);
        assert_crosshair_status(&app, label, Some("Empty!"));

        app.world_mut().entity_mut(player).remove::<Aiming>();
        app.world_mut().run_schedule(Update);
        assert_crosshair_status(&app, label, None);

        app.world_mut().entity_mut(player).insert(Aiming);
        app.world_mut().run_schedule(Update);
        assert_crosshair_status(&app, label, Some("Empty!"));

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        app.update();
        assert_crosshair_status(&app, label, None);

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app.update();
        assert_crosshair_status(&app, label, Some("Empty!"));

        app.world_mut().entity_mut(player).insert(Dead);
        app.world_mut().run_schedule(Update);
        assert_crosshair_status(&app, label, None);
        assert_eq!(crosshair_count(&mut app), 1);
    }

    #[test]
    fn fired_projectile_hits_and_damages_for_catalog_damage() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let target = spawn_target(&mut app, Vec3::new(0.0, 1.41, 10.0), 50.0);
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            1,
        );
        for _ in 0..3 {
            app.update();
        }
        // Aim first: the aimed shot takes zero spread and must hit dead on.
        press_aim(&mut app);
        app.update();
        app.update();
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(shots(&mut app), 1, "firing spawns one slug");
        assert!(
            !app.world()
                .get::<Equipment>(player)
                .expect("player gear")
                .is_loaded(EquipmentSlot::MainHand),
            "firing empties the weapon"
        );
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(shots(&mut app), 0, "the slug despawns on impact");
        assert_eq!(
            health_of(&app, target),
            20.0,
            "default Marksmanship deals catalog damage"
        );
    }

    #[test]
    fn miss_travels_and_expires_at_maximum_travel() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            1,
        );
        for _ in 0..3 {
            app.update();
        }
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(shots(&mut app), 1);
        // 45 m at 60 m/s needs 750 ms; the 20 ms harness covers it in 40 ticks.
        for _ in 0..40 {
            app.update();
            assert!(shots(&mut app) <= 1);
        }
        assert_eq!(
            shots(&mut app),
            0,
            "the slug expires at maximum travel with nothing hit"
        );
    }

    #[test]
    fn holstering_cancels_a_reload_and_leaves_the_weapon_empty() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            0,
        );
        for _ in 0..3 {
            app.update();
        }
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert!(matches!(
            app.world()
                .get::<RangedCycle>(player)
                .expect("ranged cycle")
                .phase(Hand::Main),
            RangedPhase::Reloading { .. }
        ));
        *app.world_mut()
            .get_mut::<WeaponStance>(player)
            .expect("player stance") = WeaponStance::Holstered;
        app.update();
        assert_eq!(
            app.world()
                .get::<RangedCycle>(player)
                .expect("ranged cycle")
                .phase(Hand::Main),
            RangedPhase::Idle,
            "holstering cancels the reload"
        );
        assert!(
            !app.world()
                .get::<Equipment>(player)
                .expect("player gear")
                .is_loaded(EquipmentSlot::MainHand)
        );
        assert_eq!(
            app.world()
                .get::<Inventory>(player)
                .expect("player bag")
                .count(ItemKind::MethanePouch),
            3,
            "a cancelled reload consumes no pouch"
        );
    }

    #[test]
    fn dodging_cancels_a_reload_without_spending_a_pouch() {
        use bevy::ecs::world::CommandQueue;

        let items = test_items().clone();
        let mut equipment = Equipment::default();
        equipment
            .slots
            .insert(EquipmentSlot::MainHand, ItemKind::MethaneMusket);
        let mut cycle = RangedCycle {
            phases: [
                RangedPhase::Reloading {
                    elapsed: 1.0,
                    item: ItemKind::MethaneMusket,
                },
                RangedPhase::Idle,
            ],
            ..default()
        };
        let world = World::new();
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        // The weapon stays equipped; only the dodge flag is set.
        let phase = cycle.phase(Hand::Main);
        handling::advance_hand(
            &items,
            &equipment,
            &mut cycle,
            &mut commands,
            Hand::Main,
            phase,
            WeaponStance::Drawn,
            true,
            1.0,
            0.02,
        );
        assert_eq!(cycle.phase(Hand::Main), RangedPhase::Idle);
    }

    #[test]
    fn swapping_away_cancels_a_reload_before_any_trigger() {
        use bevy::ecs::world::CommandQueue;

        let items = test_items().clone();
        let equipment = Equipment::default();
        let mut cycle = RangedCycle {
            phases: [
                RangedPhase::Reloading {
                    elapsed: 1.0,
                    item: ItemKind::MethaneMusket,
                },
                RangedPhase::Idle,
            ],
            ..default()
        };
        let world = World::new();
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        let phase = cycle.phase(Hand::Main);
        handling::advance_hand(
            &items,
            &equipment,
            &mut cycle,
            &mut commands,
            Hand::Main,
            phase,
            WeaponStance::Drawn,
            false,
            1.0,
            0.02,
        );
        assert_eq!(cycle.phase(Hand::Main), RangedPhase::Idle);
    }

    #[test]
    fn off_hand_hold_aims_and_release_drops_aim_with_crosshair() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            1,
        );
        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().get::<Aiming>(player).is_none());
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        assert!(
            app.world().get::<Aiming>(player).is_some(),
            "holding off-hand aims the two-handed musket"
        );
        assert_eq!(
            crosshair_count(&mut app),
            1,
            "the crosshair shows while aiming"
        );
        let mut buttons = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        buttons.release(MouseButton::Right);
        buttons.clear_just_pressed(MouseButton::Right);
        app.update();
        assert!(app.world().get::<Aiming>(player).is_none());
        assert_eq!(
            crosshair_count(&mut app),
            0,
            "the crosshair despawns with aim"
        );
    }

    #[test]
    fn aimed_shots_take_zero_spread_while_hip_fire_spreads() {
        let details = musket_details();
        assert_eq!(details.stats.aimed_spread_deg, 0.0);
        let base = Dir3::Z;
        assert_eq!(
            spread_direction(base, details.stats.aimed_spread_deg, 0.9, 0.9),
            base
        );
        let hip = spread_direction(base, details.stats.hip_spread_deg, 0.9, 1.0);
        assert!((*base).angle_between(*hip) > 0.0);
        assert!((*base).angle_between(*hip).to_degrees() <= details.stats.hip_spread_deg + 0.01);
    }

    #[test]
    fn lone_pistol_aims_with_a_crosshair_and_fires_a_narrowed_cone() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::ScatterPistol,
            1,
        );
        for _ in 0..3 {
            app.update();
        }
        press_aim(&mut app);
        app.update();
        app.update();
        assert!(
            app.world().get::<Aiming>(player).is_some(),
            "holding off-hand aims a lone pistol"
        );
        assert_eq!(crosshair_count(&mut app), 1);
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(shots(&mut app), 6, "one shot fires every pellet");
        assert!(
            max_deviation_deg(&mut app) <= 4.01,
            "every aimed pellet stays inside the narrowed cone"
        );
        assert!(
            !is_loaded(&app, player, EquipmentSlot::MainHand),
            "firing empties the pistol"
        );
        clear_aim(&mut app);
        app.update();
        assert!(app.world().get::<Aiming>(player).is_none());
        assert_eq!(crosshair_count(&mut app), 0);
    }

    #[test]
    fn stationary_perk_spread_applies_only_while_stationary_aimed_or_hip_fired() {
        use az::CheckedAs as _;

        let hip_baseline = fired_pistol_max_deviation(0, true, false);
        let aimed_baseline = fired_pistol_max_deviation(0, true, true);
        assert!(
            hip_baseline > 0.0 && aimed_baseline > 0.0,
            "paired baselines must deviate for a ratio"
        );
        let details = pistol_details();
        // Each row fires the same seeded samples as its baseline, so the
        // deviation scales by exactly the catalog multiplier evaluated
        // under the row's own stationary and aiming facts. Rank two
        // replaces rank one instead of compounding it.
        for (rank, stationary, aiming, baseline, base_cone_deg) in [
            (
                1_u8,
                false,
                false,
                hip_baseline,
                details.stats.hip_spread_deg,
            ),
            (1, true, false, hip_baseline, details.stats.hip_spread_deg),
            (
                1,
                false,
                true,
                aimed_baseline,
                details.stats.aimed_spread_deg,
            ),
            (
                1,
                true,
                true,
                aimed_baseline,
                details.stats.aimed_spread_deg,
            ),
            (2, true, false, hip_baseline, details.stats.hip_spread_deg),
        ] {
            let factor = steady_aim_modifiers(rank).multiplier(
                SkillModifierTarget::RangedSpread,
                &SkillContext {
                    stationary,
                    aiming,
                    weapon_kind: Some(WeaponKind::Pistol),
                },
            );
            let factor = factor
                .checked_as::<f32>()
                .expect("catalog spread multiplier fits in f32");
            let deviation = fired_pistol_max_deviation(rank, stationary, aiming);
            let expected = baseline * factor;
            assert!(
                (deviation - expected).abs() < 0.05,
                "rank {rank} stationary {stationary} aiming {aiming}: \
                 deviation {deviation} must scale to {expected}"
            );
            assert!(
                deviation <= base_cone_deg * factor + 0.01,
                "rank {rank} stationary {stationary} aiming {aiming}: \
                 deviation {deviation} must stay in the effective cone"
            );
        }
    }

    #[test]
    fn stationary_perk_repeat_shot_after_reload_keeps_one_cone_and_one_pouch() {
        use az::CheckedAs as _;

        let mut app = playing_app();
        let player = spawn_shooter_with_modifiers(
            &mut app,
            AttributeRanks::default(),
            ItemKind::ScatterPistol,
            1,
            Some(steady_aim_modifiers(1)),
        );
        for _ in 0..3 {
            app.update();
        }
        let factor = steady_aim_modifiers(1)
            .multiplier(
                SkillModifierTarget::RangedSpread,
                &SkillContext {
                    stationary: true,
                    aiming: false,
                    weapon_kind: Some(WeaponKind::Pistol),
                },
            )
            .checked_as::<f32>()
            .expect("catalog spread multiplier fits in f32");
        let hip_cone_deg = pistol_details().stats.hip_spread_deg * factor;

        app.world_mut()
            .insert_resource(SpreadSeed(STEADY_SPREAD_SEED));
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(shots(&mut app), 6);
        let first_deviation = max_deviation_deg(&mut app);
        assert!(first_deviation > 0.0);
        assert!(
            first_deviation <= hip_cone_deg + 0.01,
            "the first shot stays in the tightened cone"
        );
        assert_eq!(pouch_count(&app, player), 3, "firing spends no pouch");

        advance_until_idle(&mut app, player, Hand::Main);
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        finish_reloads(&mut app, player, &[Hand::Main]);
        assert_eq!(
            pouch_count(&app, player),
            2,
            "the reload between shots spends exactly one pouch"
        );
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));

        // Resetting the seed replays the first shot's samples exactly:
        // a repeat shot that compounded the perk would shrink again.
        app.world_mut()
            .insert_resource(SpreadSeed(STEADY_SPREAD_SEED));
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(shots(&mut app), 6, "only the repeat shot is in flight");
        let second_deviation = max_deviation_deg(&mut app);
        assert!(
            (second_deviation - first_deviation).abs() < 0.05,
            "the repeat shot reuses one tightened cone: {second_deviation} vs {first_deviation}"
        );
        assert_eq!(pouch_count(&app, player), 2, "firing spends no pouch");
        assert!(
            !is_loaded(&app, player, EquipmentSlot::MainHand),
            "the repeat shot empties the pistol"
        );
    }

    /// One continuous flow per rank: aim, move, stop, fire, leave aim,
    /// then move and fire again. Each shot replays the same seeded
    /// samples, so stopping must shrink the cone by exactly the catalog
    /// stationary factor and moving (or losing the perk) must not.
    #[test]
    fn steady_aim_sequence_aim_move_stop_fire_leave_aim_toggles_spread_benefit() {
        use az::CheckedAs as _;

        let details = pistol_details();
        for rank in [0_u8, 1] {
            let spread_factor = |stationary: bool, aiming: bool| -> f32 {
                if rank == 0 {
                    return 1.0;
                }
                steady_aim_modifiers(rank)
                    .multiplier(
                        SkillModifierTarget::RangedSpread,
                        &SkillContext {
                            stationary,
                            aiming,
                            weapon_kind: Some(WeaponKind::Pistol),
                        },
                    )
                    .checked_as::<f32>()
                    .expect("catalog spread multiplier fits in f32")
            };
            let mut app = playing_app();
            let modifiers = (rank > 0).then(|| steady_aim_modifiers(rank));
            let player = spawn_shooter_with_modifiers(
                &mut app,
                AttributeRanks::default(),
                ItemKind::ScatterPistol,
                1,
                modifiers,
            );
            for _ in 0..3 {
                app.update();
            }
            let set_velocity = |app: &mut App, velocity: Vec3| {
                app.world_mut()
                    .get_mut::<Player>(player)
                    .expect("shooter body")
                    .velocity = velocity;
            };
            let fire_seeded = |app: &mut App| -> f32 {
                app.world_mut()
                    .insert_resource(SpreadSeed(STEADY_SPREAD_SEED));
                press_attack(app);
                app.update();
                clear_attack(app);
                assert_eq!(shots(app), 6, "each sequence shot fires every pellet");
                max_deviation_deg(app)
            };
            let reload = |app: &mut App| {
                advance_until_idle(app, player, Hand::Main);
                press_attack(app);
                app.update();
                clear_attack(app);
                finish_reloads(app, player, &[Hand::Main]);
                assert!(
                    is_loaded(app, player, EquipmentSlot::MainHand),
                    "each sequence reload completes"
                );
            };

            press_aim(&mut app);
            app.update();
            app.update();
            assert!(
                app.world().get::<Aiming>(player).is_some(),
                "rank {rank}: the sequence starts aimed"
            );
            set_velocity(&mut app, Vec3::X);
            let moving_aimed = fire_seeded(&mut app);
            assert!(
                moving_aimed <= details.stats.aimed_spread_deg * spread_factor(false, true) + 0.01,
                "rank {rank}: moving aimed shot stays in its effective cone"
            );

            set_velocity(&mut app, Vec3::ZERO);
            reload(&mut app);
            assert_eq!(pouch_count(&app, player), 2, "rank {rank}: first reload");
            let stopped_aimed = fire_seeded(&mut app);
            let expected_stopped =
                moving_aimed * spread_factor(true, true) / spread_factor(false, true);
            assert!(
                (stopped_aimed - expected_stopped).abs() < 0.05,
                "rank {rank}: stopping restores the benefit, got {stopped_aimed} want {expected_stopped}"
            );

            clear_aim(&mut app);
            app.update();
            assert!(
                app.world().get::<Aiming>(player).is_none(),
                "rank {rank}: leaving aim drops the aim hold"
            );
            assert_eq!(
                crosshair_count(&mut app),
                0,
                "rank {rank}: crosshair leaves with aim"
            );

            reload(&mut app);
            assert_eq!(pouch_count(&app, player), 1, "rank {rank}: second reload");
            let stopped_hip = fire_seeded(&mut app);

            set_velocity(&mut app, Vec3::X);
            reload(&mut app);
            assert_eq!(pouch_count(&app, player), 0, "rank {rank}: third reload");
            let moving_hip = fire_seeded(&mut app);
            let expected_moving =
                moving_hip * spread_factor(true, false) / spread_factor(false, false);
            assert!(
                (stopped_hip - expected_moving).abs() < 0.05,
                "rank {rank}: benefit survives leaving aim while stopped, ends on moving, got {stopped_hip} want {expected_moving}"
            );
            assert!(
                moving_hip <= details.stats.hip_spread_deg * spread_factor(false, false) + 0.01,
                "rank {rank}: moving hip shot stays in its effective cone"
            );
        }
    }

    #[test]
    fn pistol_shot_expires_at_twelve_meters_and_reload_takes_one_pouch() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::ScatterPistol,
            1,
        );
        for _ in 0..3 {
            app.update();
        }
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(shots(&mut app), 6);
        // 12 m at 60 m/s needs 200 ms; the 20 ms harness covers it in 10 ticks.
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(shots(&mut app), 0, "the pellets expire at maximum travel");
        assert_eq!(pouch_count(&app, player), 3);
        // The firing hand recovers before the next trigger pull reloads it.
        for _ in 0..20 {
            app.update();
        }
        // The empty pistol reloads on the next trigger pull.
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert!(
            matches!(
                app.world()
                    .get::<RangedCycle>(player)
                    .expect("ranged cycle")
                    .phase(Hand::Main),
                RangedPhase::Reloading { .. }
            ),
            "attacking empty starts the pistol reload"
        );
        // 1.5 s at base Agility needs 75 ticks; the reload must not finish early.
        for _ in 0..74 {
            app.update();
        }
        assert_eq!(pouch_count(&app, player), 3);
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(
            pouch_count(&app, player),
            2,
            "one shot consumes exactly one pouch"
        );
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
    }

    #[test]
    fn dual_wielding_disables_aim_and_fires_each_hand() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_dual_pistols(&mut app, AttributeRanks::default(), 1, 1);
        for _ in 0..3 {
            app.update();
        }
        // Both attack controls fire at once while the off-hand hold cannot aim.
        press_aim(&mut app);
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        clear_aim(&mut app);
        assert!(
            app.world().get::<Aiming>(player).is_none(),
            "aiming is unavailable while dual wielding"
        );
        assert_eq!(crosshair_count(&mut app), 0);
        assert_eq!(shots(&mut app), 12, "each hand fires its own six pellets");
        assert!(!is_loaded(&app, player, EquipmentSlot::MainHand));
        assert!(!is_loaded(&app, player, EquipmentSlot::OffHand));
        // Shots expire and both hands recover before the next trigger pull.
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(shots(&mut app), 0);
        // The empty main hand reloads while the empty off hand stays idle.
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        let cycle = *app
            .world()
            .get::<RangedCycle>(player)
            .expect("ranged cycle");
        assert!(
            matches!(cycle.phase(Hand::Main), RangedPhase::Reloading { .. }),
            "the main hand reloads on its own control"
        );
        assert_eq!(
            cycle.phase(Hand::Off),
            RangedPhase::Idle,
            "the off hand reloads only on its own control"
        );
        for _ in 0..85 {
            app.update();
        }
        assert_eq!(
            pouch_count(&app, player),
            2,
            "the main-hand reload consumes one pouch"
        );
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
        assert!(!is_loaded(&app, player, EquipmentSlot::OffHand));
    }

    #[test]
    fn ranged_hud_tracks_each_hand_through_fire_reload_and_unequip() {
        let mut app = test_app_with(|app| {
            app.init_asset::<AudioSource>()
                .init_resource::<PlayerMenu>()
                .add_plugins(RangedHudPlugin);
        });
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_dual_pistols(&mut app, AttributeRanks::default(), 1, 0);
        app.update();
        assert_hud_status(&mut app, Hand::Main, Some("Loaded"));
        assert_hud_status(&mut app, Hand::Off, Some("Empty"));

        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_hud_status(&mut app, Hand::Main, Some("Empty"));

        press_aim(&mut app);
        app.update();
        clear_aim(&mut app);
        assert_hud_status(&mut app, Hand::Main, Some("Empty"));
        assert_hud_status(&mut app, Hand::Off, Some("Reloading"));

        *app.world_mut()
            .get_mut::<WeaponStance>(player)
            .expect("player stance") = WeaponStance::Holstered;
        app.update();
        assert_hud_status(&mut app, Hand::Off, Some("Empty"));
        *app.world_mut()
            .get_mut::<WeaponStance>(player)
            .expect("player stance") = WeaponStance::Drawn;
        press_aim(&mut app);
        app.update();
        clear_aim(&mut app);
        for _ in 0..85 {
            app.update();
        }
        assert_hud_status(&mut app, Hand::Main, Some("Empty"));
        assert_hud_status(&mut app, Hand::Off, Some("Loaded"));

        app.world_mut()
            .resource_mut::<PlayerMenu>()
            .show(MenuTab::Equipment);
        app.update();
        assert_hud_status(&mut app, Hand::Main, None);
        assert_hud_status(&mut app, Hand::Off, None);
        app.world_mut()
            .trigger(crate::equipment::UnequipRequest(EquipmentSlot::MainHand));
        app.insert_resource(PlayerMenu::default());
        app.update();
        assert_hud_status(&mut app, Hand::Main, None);
        assert_hud_status(&mut app, Hand::Off, Some("Loaded"));
    }

    fn assert_hud_status(app: &mut App, hand: Hand, expected: Option<&str>) {
        let state = displayed_slot_label(app.world_mut(), RangedSlotKind::OneHand(hand));
        assert_eq!(state, expected, "{hand:?} HUD state");
    }

    #[test]
    fn pistol_paired_with_melee_hip_fires_without_aim() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_pair(
            &mut app,
            AttributeRanks::default(),
            Some((ItemKind::ScatterPistol, 1, 1)),
            Some((ItemKind::Shortsword, 1, 0)),
        );
        for _ in 0..3 {
            app.update();
        }
        press_aim(&mut app);
        app.update();
        app.update();
        assert!(
            app.world().get::<Aiming>(player).is_none(),
            "a pistol paired with a melee weapon cannot aim"
        );
        assert_eq!(crosshair_count(&mut app), 0);
        clear_aim(&mut app);
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(
            shots(&mut app),
            6,
            "the main-hand pistol hip-fires from its own control"
        );
        assert!(!is_loaded(&app, player, EquipmentSlot::MainHand));
    }

    #[test]
    fn off_hand_pistol_hip_fires_from_the_off_hand_control() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_pair(
            &mut app,
            AttributeRanks::default(),
            Some((ItemKind::Shortsword, 1, 0)),
            Some((ItemKind::ScatterPistol, 1, 1)),
        );
        for _ in 0..3 {
            app.update();
        }
        press_aim(&mut app);
        app.update();
        app.update();
        assert!(
            app.world().get::<Aiming>(player).is_none(),
            "a pistol paired with a melee weapon cannot aim"
        );
        assert_eq!(
            shots(&mut app),
            6,
            "holding the off-hand control fires the off-hand pistol"
        );
        clear_aim(&mut app);
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(shots(&mut app), 0);
        assert!(!is_loaded(&app, player, EquipmentSlot::OffHand));
    }

    #[test]
    fn stowed_pistol_keeps_its_load_for_an_immediate_second_shot() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 3, test_items()));
        assert!(bag.deposit(ItemKind::ScatterPistol, 2, 2, test_items()));
        let mut equipment = Equipment::default();
        equipment
            .equip(
                &mut bag,
                ItemKind::ScatterPistol,
                AttributeRanks::default().rank(AttributeId::Strength),
                AttributeRanks::default().rank(AttributeId::Marksmanship),
                test_items(),
            )
            .expect("first pistol equips loaded");
        let mut player_bundle = Player::default();
        player_bundle.area = Area::Surface;
        player_bundle.grounded = true;
        let player = app
            .world_mut()
            .spawn((
                player_bundle,
                Transform::from_xyz(0.0, 0.91, 0.0),
                RangedCycle::default(),
                AttributeRanks::default().actor_components(),
                Dodge::default(),
                WeaponStance::Drawn,
                equipment,
                bag,
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        // Fire the loaded pistol, then let it recover before swapping.
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(shots(&mut app), 6);
        for _ in 0..30 {
            app.update();
        }
        // Stow the empty pistol and draw the second, still loaded, pistol.
        let mut gear_query = app.world_mut().query::<(&mut Equipment, &mut Inventory)>();
        let (mut equipment, mut bag) = gear_query
            .get_mut(app.world_mut(), player)
            .expect("player gear and bag");
        equipment
            .unequip(&mut bag, EquipmentSlot::MainHand, test_items())
            .expect("stowing succeeds");
        equipment
            .equip(
                &mut bag,
                ItemKind::ScatterPistol,
                AttributeRanks::default().rank(AttributeId::Strength),
                AttributeRanks::default().rank(AttributeId::Marksmanship),
                test_items(),
            )
            .expect("second pistol equips loaded");
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(
            shots(&mut app),
            6,
            "the freshly drawn pistol fires immediately"
        );
    }

    fn press_reload(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyR);
    }

    fn clear_reload(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyR);
        keys.clear_just_pressed(KeyCode::KeyR);
    }

    fn tap_reload(app: &mut App) {
        press_reload(app);
        app.update();
        clear_reload(app);
    }

    fn phase_of(app: &App, player: Entity, hand: Hand) -> RangedPhase {
        app.world()
            .get::<RangedCycle>(player)
            .expect("ranged cycle")
            .phase(hand)
    }

    fn is_reloading(app: &App, player: Entity, hand: Hand) -> bool {
        matches!(phase_of(app, player, hand), RangedPhase::Reloading { .. })
    }

    fn playing_app() -> App {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        app
    }

    /// Fixed harness step, matching the 20 ms `base_app` timestep.
    const TEST_TICK_S: f32 = 0.02;

    /// Catalog reload duration at the default Agility rank.
    fn reload_seconds(details: crate::content::RangedDetails) -> f32 {
        details.stats.reload_s / AttributeRanks::default().weapon_speed()
    }

    /// Advance until none of `hands` is reloading and return the elapsed seconds.
    fn finish_reloads(app: &mut App, player: Entity, hands: &[Hand]) -> f32 {
        let mut elapsed = 0.0;
        let mut ticks = 0;
        while hands.iter().any(|&hand| is_reloading(app, player, hand)) {
            app.update();
            elapsed += TEST_TICK_S;
            ticks += 1;
            assert!(ticks < 10_000, "the reload never completes");
        }
        elapsed
    }

    fn advance_seconds(app: &mut App, seconds: f32) {
        let mut elapsed = 0.0;
        while elapsed + TEST_TICK_S / 2.0 < seconds {
            app.update();
            elapsed += TEST_TICK_S;
        }
    }

    fn advance_until_idle(app: &mut App, player: Entity, hand: Hand) {
        let mut ticks = 0;
        while phase_of(app, player, hand) != RangedPhase::Idle {
            app.update();
            ticks += 1;
            assert!(ticks < 10_000, "the hand never returns to idle");
        }
    }

    /// A reload finishes within one tick of its catalog duration on either side.
    fn assert_finishes_on_schedule(elapsed: f32, duration: f32) {
        assert!(
            elapsed + TEST_TICK_S >= duration,
            "finished early: {elapsed}s of {duration}s"
        );
        assert!(
            elapsed <= duration + 2.0 * TEST_TICK_S,
            "finished late: {elapsed}s of {duration}s"
        );
    }

    #[test]
    fn reload_press_starts_one_reload_and_consumes_one_pouch() {
        let mut app = playing_app();
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            0,
        );
        for _ in 0..3 {
            app.update();
        }
        tap_reload(&mut app);
        assert!(
            is_reloading(&app, player, Hand::Main),
            "Reload starts the empty musket's reload"
        );
        app.update();
        assert_eq!(
            pouch_count(&app, player),
            3,
            "the pouch waits for completion"
        );
        let elapsed = finish_reloads(&mut app, player, &[Hand::Main]);
        assert_finishes_on_schedule(elapsed, reload_seconds(musket_details()));
        assert_eq!(
            pouch_count(&app, player),
            2,
            "completion consumes one pouch"
        );
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
        assert_eq!(phase_of(&app, player, Hand::Main), RangedPhase::Idle);
    }

    #[test]
    fn reload_press_leaves_a_loaded_weapon_alone() {
        let mut app = playing_app();
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            1,
        );
        for _ in 0..3 {
            app.update();
        }
        tap_reload(&mut app);
        app.update();
        assert_eq!(phase_of(&app, player, Hand::Main), RangedPhase::Idle);
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
        assert_eq!(pouch_count(&app, player), 3);
        assert!(app.world().resource::<InventoryNotice>().0.is_empty());
    }

    #[test]
    fn reload_press_reloads_both_empty_pistols_at_once() {
        let mut app = playing_app();
        let player = spawn_dual_pistols(&mut app, AttributeRanks::default(), 0, 0);
        for _ in 0..3 {
            app.update();
        }
        tap_reload(&mut app);
        assert!(is_reloading(&app, player, Hand::Main));
        assert!(is_reloading(&app, player, Hand::Off));
        assert_eq!(pouch_count(&app, player), 3);
        let elapsed = finish_reloads(&mut app, player, &[Hand::Main, Hand::Off]);
        assert_finishes_on_schedule(elapsed, reload_seconds(pistol_details()));
        assert_eq!(pouch_count(&app, player), 1, "each hand consumes one pouch");
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
        assert!(is_loaded(&app, player, EquipmentSlot::OffHand));
    }

    #[test]
    fn reload_press_starts_only_the_empty_ranged_hand_of_a_mixed_pair() {
        let mut app = playing_app();
        let player = spawn_dual_pistols(&mut app, AttributeRanks::default(), 0, 0);
        app.world_mut()
            .get_mut::<Equipment>(player)
            .expect("player gear")
            .set_loaded(EquipmentSlot::OffHand, true);
        for _ in 0..3 {
            app.update();
        }
        tap_reload(&mut app);
        assert!(is_reloading(&app, player, Hand::Main));
        assert_eq!(phase_of(&app, player, Hand::Off), RangedPhase::Idle);
        finish_reloads(&mut app, player, &[Hand::Main]);
        assert_eq!(pouch_count(&app, player), 2);
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
        assert!(is_loaded(&app, player, EquipmentSlot::OffHand));
    }

    #[test]
    fn reload_press_leaves_a_melee_off_hand_alone() {
        let mut app = playing_app();
        let player = spawn_pair(
            &mut app,
            AttributeRanks::default(),
            Some((ItemKind::ScatterPistol, 1, 0)),
            Some((ItemKind::Shortsword, 1, 0)),
        );
        for _ in 0..3 {
            app.update();
        }
        tap_reload(&mut app);
        assert!(is_reloading(&app, player, Hand::Main));
        assert_eq!(phase_of(&app, player, Hand::Off), RangedPhase::Idle);
    }

    #[test]
    fn reload_press_during_a_reload_neither_restarts_it_nor_spends_a_pouch() {
        let mut app = playing_app();
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            0,
        );
        for _ in 0..3 {
            app.update();
        }
        let duration = reload_seconds(musket_details());
        tap_reload(&mut app);
        advance_seconds(&mut app, duration / 2.0);
        tap_reload(&mut app);
        let remaining = finish_reloads(&mut app, player, &[Hand::Main]);
        assert!(
            remaining <= duration / 2.0 + 3.0 * TEST_TICK_S,
            "a restart would run the full {duration}s again, but {remaining}s remained"
        );
        assert!(is_loaded(&app, player, EquipmentSlot::MainHand));
        assert_eq!(pouch_count(&app, player), 2, "one pouch for the one reload");
    }

    #[test]
    fn reload_press_during_post_fire_recovery_is_ignored() {
        let mut app = playing_app();
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            1,
        );
        for _ in 0..3 {
            app.update();
        }
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert!(matches!(
            phase_of(&app, player, Hand::Main),
            RangedPhase::Firing { .. }
        ));
        tap_reload(&mut app);
        assert!(!is_reloading(&app, player, Hand::Main));
        advance_until_idle(&mut app, player, Hand::Main);
        assert_eq!(
            pouch_count(&app, player),
            3,
            "recovery ends without starting the ignored reload"
        );
        tap_reload(&mut app);
        assert!(
            is_reloading(&app, player, Hand::Main),
            "a press after recovery starts the reload"
        );
    }

    #[test]
    fn reload_press_without_pouches_fails_silently() {
        let mut app = playing_app();
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            0,
        );
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .get_mut::<Inventory>(player)
            .expect("player bag")
            .remove(ItemKind::MethanePouch, 3);
        tap_reload(&mut app);
        assert_eq!(phase_of(&app, player, Hand::Main), RangedPhase::Idle);
        assert!(app.world().resource::<InventoryNotice>().0.is_empty());
        assert!(!is_loaded(&app, player, EquipmentSlot::MainHand));
    }

    fn assert_reload_refused(configure: impl FnOnce(&mut App, Entity), reason: &str) {
        let mut app = playing_app();
        let player = spawn_shooter(
            &mut app,
            AttributeRanks::default(),
            ItemKind::MethaneMusket,
            0,
        );
        for _ in 0..3 {
            app.update();
        }
        configure(&mut app, player);
        tap_reload(&mut app);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            phase_of(&app, player, Hand::Main),
            RangedPhase::Idle,
            "{reason}"
        );
        assert_eq!(pouch_count(&app, player), 3, "{reason}");
    }

    #[test]
    fn reload_press_is_refused_in_each_busy_state() {
        for (state, reason) in [
            (0, "a holstered weapon cannot reload"),
            (1, "an airborne player cannot reload"),
            (2, "an active dodge blocks manual reloads"),
            (3, "a raised shield blocks manual reloads"),
            (4, "a cast in progress blocks manual reloads"),
            (5, "the open menu blocks manual reloads"),
        ] {
            assert_reload_refused(
                |app, player| match state {
                    0 => {
                        *app.world_mut()
                            .get_mut::<WeaponStance>(player)
                            .expect("player stance") = WeaponStance::Holstered;
                    }
                    1 => {
                        app.world_mut()
                            .get_mut::<Player>(player)
                            .expect("player body")
                            .grounded = false;
                    }
                    2 => {
                        app.world_mut()
                            .get_mut::<Dodge>(player)
                            .expect("player dodge")
                            .start_for_test();
                    }
                    3 => {
                        app.world_mut()
                            .entity_mut(player)
                            .insert(crate::blocking::BlockStance::Blocking);
                    }
                    4 => {
                        app.world_mut().entity_mut(player).insert(
                            crate::powers::CastCycle::Casting {
                                power: crate::content::ContentId::new("crystal_bolt"),
                                elapsed: 0.0,
                                duration: 1.0,
                                cost: 0.0,
                                status_uses: Vec::new(),
                            },
                        );
                    }
                    _ => {
                        app.insert_resource(PlayerMenu::default());
                        app.world_mut()
                            .resource_mut::<PlayerMenu>()
                            .show(MenuTab::Equipment);
                    }
                },
                reason,
            );
        }
    }

    fn fired_shot_damage(
        item: ItemKind,
        modifiers: Option<SkillModifiers>,
        stationary: bool,
        aiming: bool,
    ) -> u16 {
        let mut app = playing_app();
        let ranks = AttributeRanks::default();
        let player = spawn_shooter_with_modifiers(&mut app, ranks, item, 1, modifiers);
        if aiming {
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .press(MouseButton::Right);
        }
        if !stationary {
            app.world_mut()
                .get_mut::<Player>(player)
                .expect("player exists")
                .velocity = Vec3::new(2.0, 0.0, 0.0);
        }
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Aiming>(player).is_some(),
            aiming,
            "aiming marker must match the test's input state before firing"
        );
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        if aiming {
            app.world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .release(MouseButton::Right);
        }
        let mut query = app.world_mut().query::<&RangedShot>();
        query
            .iter(app.world())
            .next()
            .expect("trigger pull spawns at least one projectile")
            .damage
    }

    struct RangedDamageCase {
        label: &'static str,
        perk: &'static str,
        rank: u8,
        item: ItemKind,
        stationary: bool,
        aiming: bool,
        should_boost: bool,
    }

    fn ranged_damage_cases() -> [RangedDamageCase; 9] {
        let case = |label, perk, rank, item, stationary, aiming, should_boost| RangedDamageCase {
            label,
            perk,
            rank,
            item,
            stationary,
            aiming,
            should_boost,
        };
        [
            case(
                "take_aim boosts musket",
                "take_aim",
                1,
                ItemKind::MethaneMusket,
                false,
                false,
                true,
            ),
            case(
                "take_aim boosts pistol",
                "take_aim",
                1,
                ItemKind::ScatterPistol,
                false,
                false,
                true,
            ),
            case(
                "skirmisher boosts pistol",
                "skirmisher",
                1,
                ItemKind::ScatterPistol,
                false,
                false,
                true,
            ),
            case(
                "skirmisher skips musket",
                "skirmisher",
                1,
                ItemKind::MethaneMusket,
                false,
                false,
                false,
            ),
            case(
                "hunter boosts stationary",
                "hunter",
                1,
                ItemKind::MethaneMusket,
                true,
                false,
                true,
            ),
            case(
                "hunter skips moving",
                "hunter",
                1,
                ItemKind::MethaneMusket,
                false,
                false,
                false,
            ),
            case(
                "sniper boosts aimed musket",
                "sniper",
                1,
                ItemKind::MethaneMusket,
                false,
                true,
                true,
            ),
            case(
                "sniper skips hip musket",
                "sniper",
                1,
                ItemKind::MethaneMusket,
                false,
                false,
                false,
            ),
            case(
                "sniper skips aimed pistol",
                "sniper",
                1,
                ItemKind::ScatterPistol,
                false,
                true,
                false,
            ),
        ]
    }

    #[test]
    fn ranged_damage_perks_scale_only_qualifying_shots_and_preserve_catalog() {
        let catalog = test_skills();
        let items = test_items();
        let ranged = RangedDamageMultiplier::default();
        let derive = |id: &str, rank: u8| {
            SkillModifiers::derive(
                catalog,
                &SkillRanks::default().with_rank(ContentId::new(id), rank),
            )
            .expect("shipped ranged perk derives")
        };
        let musket_base = items[ItemKind::MethaneMusket]
            .ranged()
            .expect("musket ranged stats")
            .1
            .stats
            .damage;
        let pistol_base = items[ItemKind::ScatterPistol]
            .ranged()
            .expect("pistol ranged stats")
            .1
            .stats
            .damage;

        for case in ranged_damage_cases() {
            let mods = derive(case.perk, case.rank);
            let (profile, details) = items[case.item].ranged().expect("ranged weapon");
            let ctx = SkillContext {
                stationary: case.stationary,
                aiming: case.aiming,
                weapon_kind: Some(profile),
            };
            let expected = effective_ranged_damage(details.stats.damage, ranged, Some(&mods), &ctx);
            let base = fired_shot_damage(case.item, None, case.stationary, case.aiming);
            let got = fired_shot_damage(case.item, Some(mods), case.stationary, case.aiming);
            assert_eq!(got, expected, "{}", case.label);
            if case.should_boost {
                assert!(got > base, "{}: expected {got} > base {base}", case.label);
            } else {
                assert_eq!(got, base, "{}: must stay at base {base}", case.label);
            }
        }

        // Rank 2 strictly beats rank 1 without stacking both ranks, and the
        // shared catalog weapon definitions remain unchanged.
        let r1 = fired_shot_damage(
            ItemKind::MethaneMusket,
            Some(derive("take_aim", 1)),
            false,
            false,
        );
        let r2 = fired_shot_damage(
            ItemKind::MethaneMusket,
            Some(derive("take_aim", 2)),
            false,
            false,
        );
        assert!(r2 > r1, "rank 2 ({r2}) must exceed rank 1 ({r1})");
        assert_eq!(
            items[ItemKind::MethaneMusket]
                .ranged()
                .expect("musket")
                .1
                .stats
                .damage,
            musket_base
        );
        assert_eq!(
            items[ItemKind::ScatterPistol]
                .ranged()
                .expect("pistol")
                .1
                .stats
                .damage,
            pistol_base
        );
    }
}
