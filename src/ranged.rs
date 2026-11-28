//! Player ranged combat: aiming, the musket firing cycle, and projectiles.
//!
//! The firing cycle follows the ranged-weapons design: firing requires the
//! weapon drawn and loaded, firing empties the weapon, and pressing Attack
//! while empty starts a reload that consumes one methane pouch from the bag
//! on completion. Dodging or holstering cancels a reload and leaves the
//! weapon empty. Reload and post-fire recovery scale with the Agility
//! weapon-speed multiplier, and every shot scales with the shooter's
//! `RangedDamageMultiplier`.

use avian3d::prelude::*;
use az::CheckedAs;
use bevy::prelude::*;

use crate::{
    GameState,
    attributes::{AttributeRanks, RangedDamageMultiplier},
    combat::{CombatSystems, Contact, Dead, Hit},
    content::Items,
    controls::{Control, Keybinds},
    dialogue::Dialogue,
    dungeon::Area,
    enemy::no_dialogue,
    equipment::{Equipment, EquipmentSlot},
    interaction::InteractionSystems,
    inventory::{Inventory, InventoryNotice, ItemKind},
    player::{Dodge, Player},
    ui::menu_ui::PlayerMenu,
    weapon::WeaponStance,
    world::SessionEntity,
};

/// Post-fire recovery before another ranged action can begin, at base Agility.
/// Matches the `MusketFire` clip length so the animation and timer agree.
pub(crate) const POST_FIRE_RECOVERY_S: f32 = 0.5;
/// Dedicated aim speed in meters per second, slower than the walk.
pub(crate) const AIM_SPEED_MPS: f32 = 1.5;
/// Muzzle offset from the player origin, rotated with the heading.
/// Shoulder height and a musket length clear of the player's own collider.
const MUZZLE_OFFSET_M: Vec3 = Vec3::new(0.0, 0.50, 1.05);
/// Slug collision radius in meters.
const SLUG_RADIUS_M: f32 = 0.06;
/// Tightened camera distance in meters while aiming.
pub(crate) const AIM_CAMERA_DISTANCE_M: f32 = 2.6;
/// Field-of-view squeeze in degrees while aiming.
pub(crate) const AIM_FOV_SQUEEZE_DEGREES: f32 = 15.0;
/// Lateral shoulder offset in meters for the over-the-shoulder aim framing.
pub(crate) const AIM_SHOULDER_OFFSET_M: f32 = 0.55;

/// Marker while the player holds aim with a two-handed ranged weapon drawn.
/// Aim speed, the aim camera, and aimed spread all read this marker.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct Aiming;

/// The in-progress ranged action for an actor. Only one runs at a time:
/// firing recovers before anything else can begin, and reloading runs until
/// it completes or a dodge, holster, or swap cancels it.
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
}

#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct RangedCycle {
    phase: RangedPhase,
}

impl RangedCycle {
    pub(crate) fn phase(self) -> RangedPhase {
        self.phase
    }

    pub(crate) fn just_fired(self) -> bool {
        matches!(self.phase, RangedPhase::Firing { elapsed } if elapsed == 0.0)
    }

    pub(crate) fn just_started_reload(self) -> bool {
        matches!(self.phase, RangedPhase::Reloading { elapsed, .. } if elapsed == 0.0)
    }

    /// Elapsed time of the firing or reload animation for clip seeking.
    pub(crate) fn elapsed(self) -> Option<f32> {
        match self.phase {
            RangedPhase::Idle => None,
            RangedPhase::Firing { elapsed } | RangedPhase::Reloading { elapsed, .. } => {
                Some(elapsed)
            }
        }
    }

    fn cancel(&mut self) {
        self.phase = RangedPhase::Idle;
    }
}

#[derive(Component)]
pub(crate) struct RangedShot {
    source: Entity,
    area: Area,
    aim: Dir3,
    remaining_m: f32,
    speed_mps: f32,
    damage: u16,
    shape: Collider,
}

#[derive(Resource)]
struct SlugVisuals {
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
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

pub(crate) struct RangedPlugin;

impl Plugin for RangedPlugin {
    fn build(&self, app: &mut App) {
        // Aim and the firing cycle read the shared actor state but only change
        // it through observer events, mirroring the equipment observers. They
        // run in PreUpdate so the Update combat readers never see an ambiguous
        // write. Shots still fly in Detect so hits resolve the same frame.
        app.add_systems(Startup, (setup_seed, setup_visuals))
            .add_systems(
                PreUpdate,
                (aim, cycle)
                    .chain()
                    .after(crate::ui::pause)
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
            .add_observer(discharge_chamber)
            .add_observer(finish_reload);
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
    commands.insert_resource(SlugVisuals {
        mesh: meshes.add(
            Sphere::new(1.0)
                .mesh()
                .ico(2)
                .expect("two subdivisions fit an icosphere"),
        ),
        material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.55, 0.80, 1.0),
            emissive: LinearRgba::rgb(0.9, 2.2, 3.4),
            perceptual_roughness: 0.32,
            ..default()
        }),
    });
}

/// Dialogue opening drops aim and freezes the cycle through an empty reload.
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

/// Empties the equipped main-hand chamber when a shot leaves.
#[derive(Event)]
struct DischargeChamber;

fn discharge_chamber(
    _trigger: On<DischargeChamber>,
    mut players: Query<&mut Equipment, With<Player>>,
) {
    let Ok(mut equipment) = players.single_mut() else {
        return;
    };
    equipment.set_loaded(EquipmentSlot::MainHand, false);
}

/// Consumes one pouch to load the equipped weapon when a reload completes.
#[derive(Event)]
struct FinishReload {
    item: ItemKind,
}

fn finish_reload(
    trigger: On<FinishReload>,
    mut players: Query<(&mut Equipment, &mut Inventory), With<Player>>,
    mut notice: ResMut<InventoryNotice>,
) {
    let item = trigger.item;
    let Ok((mut equipment, mut bag)) = players.single_mut() else {
        return;
    };
    if equipment.get(EquipmentSlot::MainHand) != Some(item) {
        return;
    }
    if bag.remove(ItemKind::MethanePouch, 1) {
        equipment.set_loaded(EquipmentSlot::MainHand, true);
    } else {
        notice.0 = "No methane pouches left. Find more to reload.".into();
    }
}

#[derive(Component)]
struct CrosshairMarker;

fn spawn_crosshair(commands: &mut Commands) {
    commands
        .spawn((
            Name::new("Musket crosshair"),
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
        .with_child((
            Node {
                width: Val::Px(8.0),
                height: Val::Px(8.0),
                ..default()
            },
            BackgroundColor(Color::WHITE),
            Pickable::IGNORE,
        ));
}

/// Holding the off-hand attack control aims a drawn two-handed ranged weapon,
/// which has no off-hand attack to displace. The crosshair spawns with aim
/// instead of toggling visibility, so no system writes shared UI state.
fn aim(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    bindings: Res<Keybinds>,
    items: Res<Items>,
    menu: Option<Res<PlayerMenu>>,
    players: Query<(Entity, &WeaponStance, &Equipment, Has<Aiming>), With<Player>>,
    crosshairs: Query<Entity, With<CrosshairMarker>>,
    mut commands: Commands,
) {
    let menu_open = menu.is_some_and(|menu| menu.is_open());
    for (entity, stance, equipment, aiming) in &players {
        let wants = !menu_open
            && *stance == WeaponStance::Drawn
            && bindings.pressed_any(Control::OffHandAttack, &keys, &buttons)
            && equipment
                .get(EquipmentSlot::MainHand)
                .is_some_and(|item| items[item].ranged().is_some());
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

/// The firing cycle: fire when loaded, reload when empty. Firing empties the
/// weapon and recovers; reloading consumes one methane pouch on completion.
/// Dodging, holstering, or swapping away cancels a reload with an empty gun.
#[allow(clippy::too_many_arguments)]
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
            Has<Aiming>,
        ),
        Without<Dead>,
    >,
    mut notice: ResMut<InventoryNotice>,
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
        aiming,
    )) = players.single_mut()
    else {
        return;
    };
    let speed = ranks.weapon_speed();
    let delta = time.delta_secs();
    match cycle.phase {
        RangedPhase::Firing { elapsed } => {
            let elapsed = elapsed + delta;
            if elapsed >= POST_FIRE_RECOVERY_S / speed {
                cycle.phase = RangedPhase::Idle;
            } else {
                cycle.phase = RangedPhase::Firing { elapsed };
            }
        }
        RangedPhase::Reloading { item, .. } => {
            update_reload(
                &items,
                equipment,
                &mut cycle,
                &mut commands,
                item,
                *stance,
                dodge.active(),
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
                transform,
                stance,
                equipment,
                bag,
                &mut cycle,
                &mut notice,
                aiming,
            );
        }
    }
}

/// Advance one reload step, cancelling on dodge, holster, or weapon swap.
/// Completion only triggers the pouch consumption; the observer applies it.
#[allow(clippy::too_many_arguments)]
fn update_reload(
    items: &Items,
    equipment: &Equipment,
    cycle: &mut RangedCycle,
    commands: &mut Commands,
    item: ItemKind,
    stance: WeaponStance,
    dodging: bool,
    speed: f32,
    delta: f32,
) {
    let duration = equipment
        .get(EquipmentSlot::MainHand)
        .filter(|equipped| *equipped == item)
        .and_then(|equipped| items[equipped].ranged())
        .map(|(_, details)| details.stats.reload_s / speed);
    let Some(duration) = duration else {
        cycle.cancel();
        return;
    };
    if stance == WeaponStance::Holstered || dodging {
        cycle.cancel();
        return;
    }
    let RangedPhase::Reloading { elapsed, .. } = cycle.phase else {
        return;
    };
    if elapsed + delta < duration {
        cycle.phase = RangedPhase::Reloading {
            elapsed: elapsed + delta,
            item,
        };
        return;
    }
    commands.trigger(FinishReload { item });
    cycle.cancel();
}

/// Start a shot when loaded or a reload when empty.
#[allow(clippy::too_many_arguments)]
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
    transform: &Transform,
    stance: &WeaponStance,
    equipment: &Equipment,
    bag: &Inventory,
    cycle: &mut RangedCycle,
    notice: &mut InventoryNotice,
    aiming: bool,
) {
    if *stance == WeaponStance::Holstered
        || !player.grounded
        || dodge.active()
        || menu.is_some_and(|menu| menu.is_open())
        || !bindings.just_pressed_any(Control::Attack, keys, buttons)
    {
        return;
    }
    let Some(item) = equipment.get(EquipmentSlot::MainHand) else {
        return;
    };
    let Some((_, details)) = items[item].ranged() else {
        return;
    };
    if !equipment.is_loaded(EquipmentSlot::MainHand) {
        if bag.count(ItemKind::MethanePouch) == 0 {
            notice.0 = "No methane pouches left. Find more to reload.".into();
            return;
        }
        cycle.phase = RangedPhase::Reloading { elapsed: 0.0, item };
        return;
    }
    let Some(visuals) = visuals else {
        return;
    };
    fire_shot(
        spatial, cameras, visuals, seed, commands, entity, player, ranged, transform, cycle,
        details, aiming,
    );
}

/// Spawn one spread pellet per shot at the muzzle, aimed through the camera.
#[allow(clippy::too_many_arguments)]
fn fire_shot(
    spatial: &SpatialQuery,
    cameras: &Query<&Transform, With<crate::camera::FollowCamera>>,
    visuals: &SlugVisuals,
    seed: &mut SpreadSeed,
    commands: &mut Commands,
    entity: Entity,
    player: &Player,
    ranged: &RangedDamageMultiplier,
    transform: &Transform,
    cycle: &mut RangedCycle,
    details: crate::content::RangedDetails,
    aiming: bool,
) {
    let muzzle = transform.translation + transform.rotation * MUZZLE_OFFSET_M;
    let base = aim_direction(spatial, cameras, entity, transform, muzzle, details);
    let spread = if aiming {
        details.stats.aimed_spread_deg
    } else {
        details.stats.hip_spread_deg
    };
    let damage = ranged.scale(details.stats.damage);
    for _ in 0..details.stats.pellets.max(1) {
        let (spin, tilt) = seed.next_unit();
        let aim = spread_direction(base, spread, spin, tilt);
        commands.spawn((
            SessionEntity,
            Name::new("Musket shot"),
            RangedShot {
                source: entity,
                area: player.area,
                aim,
                remaining_m: details.stats.travel_m,
                speed_mps: details.stats.speed_mps,
                damage,
                shape: Collider::sphere(SLUG_RADIUS_M),
            },
            Mesh3d(visuals.mesh.clone()),
            MeshMaterial3d(visuals.material.clone()),
            Transform::from_translation(muzzle)
                .with_rotation(Quat::from_rotation_arc(Vec3::Z, *aim))
                .with_scale(Vec3::new(
                    SLUG_RADIUS_M,
                    SLUG_RADIUS_M,
                    SLUG_RADIUS_M * 1.55,
                )),
        ));
    }
    commands.trigger(DischargeChamber);
    cycle.phase = RangedPhase::Firing { elapsed: 0.0 };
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
    let fallback = Dir3::new(transform.rotation * Vec3::Z).expect("facing is finite");
    let Ok(camera) = cameras.single() else {
        return fallback;
    };
    let forward = camera.forward();
    let point = spatial
        .cast_ray(
            camera.translation,
            forward,
            details.stats.travel_m,
            false,
            &SpatialQueryFilter::from_excluded_entities([shooter]),
        )
        .map(|hit| camera.translation + *forward * hit.distance)
        .unwrap_or(camera.translation + *forward * details.stats.travel_m);
    Dir3::new(point - muzzle).unwrap_or(fallback)
}

/// Fly player shots into the first body or world surface, like enemy spit.
/// The shared resolver turns a hit on a healthless target into feedback.
fn advance_shots(
    time: Res<Time>,
    spatial: SpatialQuery,
    players: Query<(Entity, &Player), Without<Dead>>,
    mut shots: Query<(Entity, &mut RangedShot, &mut Transform)>,
    mut hits: MessageWriter<Hit>,
    mut commands: Commands,
) {
    for (entity, mut shot, mut transform) in &mut shots {
        let source_area = players.get(shot.source).map(|(_, player)| player.area).ok();
        if source_area != Some(shot.area) {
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
    use crate::{attributes::AttributeId, content::test_items, dialogue::Dialogue};
    use bevy::{
        asset::AssetPlugin, mesh::MeshPlugin, state::app::StatesPlugin, time::TimeUpdateStrategy,
        transform::TransformPlugin,
    };
    use std::time::Duration;

    fn test_app() -> App {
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
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            20,
        )))
        .init_state::<GameState>()
        .init_resource::<Dialogue>()
        .init_resource::<InventoryNotice>()
        .init_resource::<Keybinds>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_plugins((
            crate::combat::CombatPlugin,
            crate::equipment::EquipmentPlugin,
            RangedPlugin,
        ));
        app.finish();
        app.cleanup();
        app
    }

    fn musket_details() -> crate::content::RangedDetails {
        test_items()[ItemKind::MethaneMusket]
            .ranged()
            .expect("shipped musket is a ranged weapon")
            .1
    }

    #[test]
    fn musket_catalog_matches_the_design_starting_values() {
        let details = musket_details();
        assert_eq!(details.minimum_marksmanship, 1);
        assert_eq!(details.stats.damage, 30);
        assert_eq!(details.stats.pellets, 1);
        assert_eq!(details.stats.reload_s, 2.5);
        assert_eq!(details.stats.speed_mps, 60.0);
        assert_eq!(details.stats.travel_m, 45.0);
        assert_eq!(details.stats.hip_spread_deg, 4.0);
        assert_eq!(details.stats.aimed_spread_deg, 0.0);
    }

    #[test]
    fn zero_spread_keeps_the_base_direction() {
        let base = Dir3::Z;
        assert_eq!(spread_direction(base, 0.0, 0.7, 0.9), base);
        assert_eq!(spread_direction(base, 4.0, 0.7, 0.0), base);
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
        assert_eq!(
            spread_direction(base, 4.0, 0.3, 1.0),
            spread_direction(base, 4.0, 0.3, 1.0)
        );
    }

    fn spawn_shooter(app: &mut App, ranks: AttributeRanks, loaded_muskets: u32) -> Entity {
        let mut bag = Inventory::default();
        assert!(bag.add(ItemKind::MethanePouch, 3));
        assert!(bag.deposit(
            ItemKind::MethaneMusket,
            loaded_muskets.max(1),
            loaded_muskets
        ));
        let mut equipment = Equipment::default();
        equipment
            .equip(
                &mut bag,
                ItemKind::MethaneMusket,
                ranks.rank(AttributeId::Strength),
                ranks.rank(AttributeId::Marksmanship),
                test_items(),
            )
            .expect("test musket equips");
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

    fn spawn_target(app: &mut App, position: Vec3, health: u16) -> Entity {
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

    fn health_of(app: &App, entity: Entity) -> u16 {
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

    fn crosshair_count(app: &mut App) -> usize {
        let mut query = app.world_mut().query::<&CrosshairMarker>();
        query.iter(app.world()).count()
    }

    #[test]
    fn fired_projectile_hits_and_damages_for_catalog_damage() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let target = spawn_target(&mut app, Vec3::new(0.0, 1.41, 10.0), 50);
        let player = spawn_shooter(&mut app, AttributeRanks::default(), 1);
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
            20,
            "default Marksmanship deals catalog damage"
        );
    }

    #[test]
    fn marksmanship_scales_shot_damage_per_pellet() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let target = spawn_target(&mut app, Vec3::new(0.0, 1.41, 10.0), 100);
        let ranks = AttributeRanks::default().with_rank(AttributeId::Marksmanship, 45);
        spawn_shooter(&mut app, ranks, 1);
        for _ in 0..3 {
            app.update();
        }
        press_aim(&mut app);
        app.update();
        app.update();
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(
            health_of(&app, target),
            58,
            "rank 45 reaches the 140% multiplier: 30 damage becomes 42"
        );
    }

    #[test]
    fn miss_travels_and_expires_at_maximum_travel() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        spawn_shooter(&mut app, AttributeRanks::default(), 1);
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
    fn reload_consumes_exactly_one_pouch_on_completion() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_shooter(&mut app, AttributeRanks::default(), 0);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(pouch_count(&app, player), 3);
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert!(
            matches!(
                app.world()
                    .get::<RangedCycle>(player)
                    .expect("ranged cycle")
                    .phase(),
                RangedPhase::Reloading { .. }
            ),
            "attacking empty starts the reload"
        );
        assert_eq!(
            pouch_count(&app, player),
            3,
            "the pouch is consumed on completion, not on start"
        );
        // 2.5 s at base Agility needs 125 ticks; the reload must not finish early.
        for _ in 0..124 {
            app.update();
        }
        assert_eq!(pouch_count(&app, player), 3);
        // A few extra ticks absorb float accumulation in the clock.
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(
            pouch_count(&app, player),
            2,
            "completion consumes exactly one pouch"
        );
        assert!(
            app.world()
                .get::<Equipment>(player)
                .expect("player gear")
                .is_loaded(EquipmentSlot::MainHand),
            "completion loads the weapon"
        );
        assert_eq!(
            app.world()
                .get::<RangedCycle>(player)
                .expect("ranged cycle")
                .phase(),
            RangedPhase::Idle
        );
    }

    #[test]
    fn agility_shortens_the_reload() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let ranks = AttributeRanks::default().with_rank(AttributeId::Agility, 100);
        let player = spawn_shooter(&mut app, ranks, 0);
        for _ in 0..3 {
            app.update();
        }
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        // 2.5 s / 1.95 ≈ 1.28 s, or 65 ticks instead of 125.
        for _ in 0..65 {
            app.update();
        }
        assert!(
            app.world()
                .get::<Equipment>(player)
                .expect("player gear")
                .is_loaded(EquipmentSlot::MainHand),
            "rank 100 Agility nearly halves the reload"
        );
    }

    #[test]
    fn reload_without_pouches_fails_with_feedback_and_stays_empty() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_shooter(&mut app, AttributeRanks::default(), 0);
        for _ in 0..3 {
            app.update();
        }
        app.world_mut()
            .get_mut::<Inventory>(player)
            .expect("player bag")
            .remove(ItemKind::MethanePouch, 3);
        press_attack(&mut app);
        app.update();
        clear_attack(&mut app);
        assert_eq!(
            app.world()
                .get::<RangedCycle>(player)
                .expect("ranged cycle")
                .phase(),
            RangedPhase::Idle,
            "no reload starts without pouches"
        );
        assert_eq!(
            app.world().resource::<InventoryNotice>().0,
            "No methane pouches left. Find more to reload.",
            "the bag notice reports the failure like other impossible actions"
        );
        assert!(
            !app.world()
                .get::<Equipment>(player)
                .expect("player gear")
                .is_loaded(EquipmentSlot::MainHand)
        );
    }

    #[test]
    fn holstering_cancels_a_reload_and_leaves_the_weapon_empty() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_shooter(&mut app, AttributeRanks::default(), 0);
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
                .phase(),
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
                .phase(),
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
            phase: RangedPhase::Reloading {
                elapsed: 1.0,
                item: ItemKind::MethaneMusket,
            },
        };
        let world = World::new();
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        // The weapon stays equipped; only the dodge flag is set.
        update_reload(
            &items,
            &equipment,
            &mut cycle,
            &mut commands,
            ItemKind::MethaneMusket,
            WeaponStance::Drawn,
            true,
            1.0,
            0.02,
        );
        assert_eq!(cycle.phase(), RangedPhase::Idle);
    }

    #[test]
    fn swapping_away_cancels_a_reload_before_any_trigger() {
        use bevy::ecs::world::CommandQueue;

        let items = test_items().clone();
        let equipment = Equipment::default();
        let mut cycle = RangedCycle {
            phase: RangedPhase::Reloading {
                elapsed: 1.0,
                item: ItemKind::MethaneMusket,
            },
        };
        let world = World::new();
        let mut queue = CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        update_reload(
            &items,
            &equipment,
            &mut cycle,
            &mut commands,
            ItemKind::MethaneMusket,
            WeaponStance::Drawn,
            false,
            1.0,
            0.02,
        );
        assert_eq!(cycle.phase(), RangedPhase::Idle);
    }

    #[test]
    fn off_hand_hold_aims_and_release_drops_aim_with_crosshair() {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let player = spawn_shooter(&mut app, AttributeRanks::default(), 1);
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
}
