//! Lobbed thrown bombs: arcing projectile flight, AoE detonation through the
//! shared combat hit pipeline, dim-light burst cues, and transient cleanup.

use avian3d::prelude::{Collider, ColliderOf, ShapeCastConfig, SpatialQuery, SpatialQueryFilter};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    GameState,
    combat::{CombatSystems, ConsumableHit, Contact, Dead, Health, Hit, TrainingTarget},
    content::ContentId,
    enemy::no_dialogue,
    interaction::InteractionSystems,
    inventory::ItemKind,
    player::Player,
    save::{BedSaveSet, SaveAtBed, SleepEffectsSet, SleepWithoutSaving},
    world::{AreaId, AreaTerrain, SessionEntity},
};

/// Authored burst scene for Methane Bomb detonations.
pub const METHANE_BOMB_BURST_MODEL: &str = "models/methane_bomb_burst.glb";
/// Authored burst scene for Frost Bomb detonations.
pub const FROST_BOMB_BURST_MODEL: &str = "models/frost_bomb_burst.glb";

/// Every thrown-bomb item paired with its detonation burst scene.
pub const BOMB_BURST_MODELS: [(ItemKind, &str); 2] = [
    (ItemKind::MethaneBomb, METHANE_BOMB_BURST_MODEL),
    (ItemKind::FrostBomb, FROST_BOMB_BURST_MODEL),
];

/// Launch speed in meters per second. Combined with [`BOMB_GRAVITY_MPS2`] and
/// [`BOMB_UPWARD_LIFT`], a level throw lands around 10 m away — clearly shorter
/// than a musket or `Crystal Bolt`.
pub(crate) const BOMB_LAUNCH_SPEED_MPS: f32 = 14.0;
/// Downward gravitational acceleration on a lobbed bomb in meters per second squared.
pub(crate) const BOMB_GRAVITY_MPS2: f32 = 16.0;
/// Upward component added to the aim direction so throws arc cleanly.
pub(crate) const BOMB_UPWARD_LIFT: f32 = 0.28;
/// Crosshair raycast distance used when aiming a thrown bomb.
pub(crate) const BOMB_AIM_PROBE_M: f32 = 14.0;
/// Collision sphere radius of a bomb in flight, in meters.
const BOMB_COLLISION_RADIUS_M: f32 = 0.12;
/// Maximum flight time before a bomb that never hits anything despawns.
const BOMB_MAX_FLIGHT_S: f32 = 4.0;
/// Visual tumble speed of a bomb in flight, in radians per second.
const BOMB_SPIN_RAD_PER_S: f32 = 7.0;
/// Enlarge authored bomb meshes slightly in flight for third-person readability.
const BOMB_PROJECTILE_VISUAL_SCALE: f32 = 1.6;
/// Subtle flight light so lobbed arcs read clearly in dim light.
const FLIGHT_LIGHT_LUMENS: f32 = 18_000.0;
const FLIGHT_LIGHT_RANGE_M: f32 = 5.5;

/// Seconds a detonation burst takes to expand to its blast radius and fade out.
const BURST_DURATION_S: f32 = 0.55;
/// Fraction of the blast radius the burst starts at.
const BURST_START_REACH: f32 = 0.20;
/// Fraction of the burst duration spent rising to peak height before sinking.
const BURST_RISE_FRACTION: f32 = 0.30;
/// Peak detonation flash light in dim scenes.
const BURST_LIGHT_LUMENS: f32 = 280_000.0;
const BURST_LIGHT_RANGE_FACTOR: f32 = 3.0;
/// Offset along the impact normal before casting cover rays, so ground right
/// under a detonation never self-occludes targets standing on the same floor.
const COVER_ORIGIN_OFFSET_M: f32 = 0.15;
/// Stop the cover test short of the struck surface, so ground touching a
/// target's feet never counts as cover.
const COVER_MARGIN_M: f32 = 0.05;

const METHANE_LIGHT_COLOR: Color = Color::srgb(1.0, 0.56, 0.18);
const FROST_LIGHT_COLOR: Color = Color::srgb(0.55, 0.88, 1.0);

/// Authored projectile and detonation burst scenes for thrown bombs,
/// prepared before play by the world loader.
#[derive(Resource, Default)]
pub struct BombVisuals {
    projectiles: BTreeMap<ItemKind, Handle<WorldAsset>>,
    bursts: BTreeMap<ItemKind, Handle<WorldAsset>>,
}

impl BombVisuals {
    pub fn new(
        projectiles: BTreeMap<ItemKind, Handle<WorldAsset>>,
        bursts: BTreeMap<ItemKind, Handle<WorldAsset>>,
    ) -> Self {
        Self {
            projectiles,
            bursts,
        }
    }

    pub(crate) fn projectile(&self, item: ItemKind) -> Option<&Handle<WorldAsset>> {
        self.projectiles.get(&item)
    }

    pub(crate) fn burst(&self, item: ItemKind) -> Option<&Handle<WorldAsset>> {
        self.bursts.get(&item)
    }
}

/// An arcing thrown bomb currently in flight. Strictly transient: owned by its
/// Area, cleared on death and sleep, and never persisted in saves.
#[derive(Component, Clone, Copy, Debug)]
pub struct ThrownBomb {
    pub thrower: Entity,
    pub item: ItemKind,
    pub area: AreaId,
    pub velocity: Vec3,
    pub elapsed_s: f32,
    pub damage: u16,
    pub blast_radius_m: f32,
    pub self_damage: u16,
    pub on_hit_status: Option<ContentId>,
}

/// Emitted when a thrown bomb impacts solid terrain or an actor and detonates.
///
/// AoE combat resolution, detonation visuals, detonation audio, and destructible
/// world targets (such as the Clan snare rig) all observe this event.
#[derive(Event, Clone, Copy, Debug)]
pub struct BombDetonated {
    pub thrower: Entity,
    pub item: ItemKind,
    pub area: AreaId,
    pub position: Vec3,
    pub normal: Vec3,
    pub blast_radius_m: f32,
    pub damage: u16,
    pub self_damage: u16,
    pub on_hit_status: Option<ContentId>,
}

/// An expanding detonation burst cue at the bomb's impact site.
#[derive(Component)]
pub struct BombBurst {
    elapsed_s: f32,
    radius_m: f32,
}

#[derive(Component)]
struct BombBurstModel;

/// Compute the initial world velocity for a lobbed bomb thrown along `aim`.
pub(crate) fn bomb_launch_velocity(aim: Dir3) -> Vec3 {
    let lob = (*aim + Vec3::Y * BOMB_UPWARD_LIFT).normalize_or_zero();
    let direction = if lob.length_squared() > f32::EPSILON {
        lob
    } else {
        *aim
    };
    direction * BOMB_LAUNCH_SPEED_MPS
}

fn bomb_light_color(item: ItemKind) -> Color {
    if item == ItemKind::FrostBomb {
        FROST_LIGHT_COLOR
    } else {
        METHANE_LIGHT_COLOR
    }
}

pub(super) fn register(app: &mut App) {
    app.add_observer(resolve_bomb_detonation)
        .add_observer(spawn_bomb_burst)
        .add_systems(
            Update,
            advance_bombs
                .in_set(CombatSystems::Detect)
                .after(InteractionSystems)
                .run_if(in_state(GameState::Playing))
                .run_if(no_dialogue),
        )
        .add_systems(
            Update,
            (
                advance_bomb_bursts.run_if(in_state(GameState::Playing)),
                clear_bombs_on_death
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
                clear_bombs_after_rest
                    .after(BedSaveSet)
                    .after(SleepEffectsSet),
            ),
        )
        .add_systems(OnEnter(GameState::Sleeping), clear_all_bombs);
}

#[allow(
    clippy::too_many_arguments,
    reason = "spawning a thrown bomb binds its thrower, item stats, area ownership, and optional authored scene"
)]
pub(super) fn spawn_thrown_bomb(
    commands: &mut Commands,
    visuals: Option<&BombVisuals>,
    thrower: Entity,
    item: ItemKind,
    area: AreaId,
    origin: Vec3,
    aim: Dir3,
    damage: u16,
    blast_radius_m: f32,
    self_damage: u16,
    on_hit_status: Option<ContentId>,
) -> Entity {
    let velocity = bomb_launch_velocity(aim);
    let mut entity = commands.spawn((
        SessionEntity,
        Name::new("Thrown bomb"),
        ThrownBomb {
            thrower,
            item,
            area,
            velocity,
            elapsed_s: 0.0,
            damage,
            blast_radius_m,
            self_damage,
            on_hit_status,
        },
        PointLight {
            color: bomb_light_color(item),
            intensity: FLIGHT_LIGHT_LUMENS,
            range: FLIGHT_LIGHT_RANGE_M,
            ..default()
        },
        Transform::from_translation(origin).with_rotation(Quat::from_rotation_arc(Vec3::Z, *aim)),
        Visibility::default(),
    ));
    if let Some(scene) = visuals.and_then(|scenes| scenes.projectile(item)) {
        entity.with_child((
            WorldAssetRoot(scene.clone()),
            Transform::from_scale(Vec3::splat(BOMB_PROJECTILE_VISUAL_SCALE)),
        ));
    }
    let bomb = entity.id();
    crate::world::own_in_area(commands, bomb, area);
    bomb
}

fn advance_bombs(
    time: Res<Time>,
    spatial: SpatialQuery,
    players: Query<(), (With<Player>, Without<Dead>)>,
    tracked: Query<
        (
            Entity,
            &Transform,
            Option<&Collider>,
            &crate::simulation_level::ActorRelevance,
        ),
        (Without<Dead>, Without<ThrownBomb>),
    >,
    mut wakes: Option<ResMut<Messages<crate::simulation_level::WakeRequest>>>,
    mut bombs: Query<(Entity, &mut ThrownBomb, &mut Transform)>,
    mut commands: Commands,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let shape = Collider::sphere(BOMB_COLLISION_RADIUS_M);
    for (entity, mut bomb, mut transform) in &mut bombs {
        if !players.contains(bomb.thrower) {
            commands.entity(entity).despawn();
            continue;
        }
        let next_velocity = bomb.velocity + Vec3::NEG_Y * BOMB_GRAVITY_MPS2 * dt;
        let displacement = (bomb.velocity + next_velocity) * 0.5 * dt;
        let distance = displacement.length();
        bomb.elapsed_s += dt;
        if bomb.elapsed_s >= BOMB_MAX_FLIGHT_S {
            commands.entity(entity).despawn();
            continue;
        }
        if let Ok(direction) = Dir3::new(displacement) {
            crate::simulation_level::wake_along_segment(
                transform.translation,
                transform.translation + displacement,
                BOMB_COLLISION_RADIUS_M,
                bomb.thrower,
                tracked.iter(),
                &mut wakes,
            );
            let filter = SpatialQueryFilter::from_excluded_entities([bomb.thrower]);
            if let Some(hit) = spatial.cast_shape(
                &shape,
                transform.translation,
                Quat::IDENTITY,
                direction,
                &ShapeCastConfig {
                    compute_contact_on_penetration: true,
                    ..ShapeCastConfig::from_max_distance(distance)
                },
                &filter,
            ) {
                let impact = transform.translation + *direction * hit.distance;
                let normal = hit.normal1.try_normalize().unwrap_or(Vec3::Y);
                commands.trigger(BombDetonated {
                    thrower: bomb.thrower,
                    item: bomb.item,
                    area: bomb.area,
                    position: impact,
                    normal,
                    blast_radius_m: bomb.blast_radius_m,
                    damage: bomb.damage,
                    self_damage: bomb.self_damage,
                    on_hit_status: bomb.on_hit_status,
                });
                commands.entity(entity).despawn();
                continue;
            }
        }
        transform.translation += displacement;
        transform.rotate_local_x(BOMB_SPIN_RAD_PER_S * dt);
        bomb.velocity = next_velocity;
    }
}

/// Resolve AoE blast damage and attached consumable statuses against every
/// living target within the detonation radius, with modest self-damage when
/// the thrower stands inside a point-blank blast.
fn resolve_bomb_detonation(
    detonation: On<BombDetonated>,
    spatial: SpatialQuery,
    targets: Query<
        (&Collider, &Transform),
        (Or<(With<Health>, With<TrainingTarget>)>, Without<Dead>),
    >,
    terrain: Query<(), With<AreaTerrain>>,
    owners: Query<&ColliderOf>,
    mut hits: MessageWriter<Hit>,
    mut consumable_hits: MessageWriter<ConsumableHit>,
) {
    let cover_origin = detonation.position + detonation.normal * COVER_ORIGIN_OFFSET_M;
    let covered = |point: Vec3| {
        let delta = point - cover_origin;
        Dir3::new(delta).is_ok_and(|direction| {
            spatial
                .cast_ray_predicate(
                    cover_origin,
                    direction,
                    (delta.length() - COVER_MARGIN_M).max(0.0),
                    true,
                    &SpatialQueryFilter::default(),
                    &|entity| terrain.contains(owners.get(entity).map_or(entity, |of| of.body)),
                )
                .is_some()
        })
    };

    let reached = spatial.shape_intersections(
        &Collider::sphere(detonation.blast_radius_m),
        detonation.position,
        Quat::IDENTITY,
        &SpatialQueryFilter::default(),
    );
    let mut visited = BTreeSet::new();
    for hit_entity in reached {
        let target = owners.get(hit_entity).map_or(hit_entity, |of| of.body);
        if !visited.insert(target) {
            continue;
        }
        let Ok((collider, pose)) = targets.get(target) else {
            continue;
        };
        let (position, _) =
            collider.project_point(pose.translation, pose.rotation, cover_origin, true);
        if covered(position) {
            continue;
        }
        let contact = Some(Contact {
            position,
            normal: (cover_origin - position).try_normalize().unwrap_or(Vec3::Y),
        });
        if target == detonation.thrower {
            hits.write(Hit {
                source: detonation.thrower,
                target,
                damage: detonation.self_damage,
                contact,
            });
        } else {
            consumable_hits.write(ConsumableHit {
                hit: Hit {
                    source: detonation.thrower,
                    target,
                    damage: detonation.damage,
                    contact,
                },
                item: detonation.item,
            });
        }
    }
}

fn spawn_bomb_burst(
    detonation: On<BombDetonated>,
    visuals: Option<Res<BombVisuals>>,
    mut commands: Commands,
) {
    let mut burst = commands.spawn((
        SessionEntity,
        Name::new("Bomb detonation burst"),
        BombBurst {
            elapsed_s: 0.0,
            radius_m: detonation.blast_radius_m,
        },
        PointLight {
            color: bomb_light_color(detonation.item),
            intensity: BURST_LIGHT_LUMENS,
            range: detonation.blast_radius_m * BURST_LIGHT_RANGE_FACTOR,
            ..default()
        },
        Transform::from_translation(detonation.position),
        Visibility::default(),
    ));
    if let Some(scene) = visuals
        .as_ref()
        .and_then(|scenes| scenes.burst(detonation.item))
    {
        burst.with_child((
            BombBurstModel,
            WorldAssetRoot(scene.clone()),
            Transform::from_scale(burst_scale(0.0, detonation.blast_radius_m)),
        ));
    }
    let burst = burst.id();
    crate::world::own_in_area(&mut commands, burst, detonation.area);
}

fn advance_bomb_bursts(
    time: Res<Time>,
    mut bursts: Query<(Entity, &mut BombBurst, &mut PointLight, Option<&Children>)>,
    mut models: Query<&mut Transform, With<BombBurstModel>>,
    mut commands: Commands,
) {
    for (entity, mut burst, mut light, children) in &mut bursts {
        burst.elapsed_s += time.delta_secs();
        let progress = burst.elapsed_s / BURST_DURATION_S;
        if progress >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        light.intensity = BURST_LIGHT_LUMENS * (1.0 - progress).powi(2);
        for &child in children.into_iter().flatten() {
            if let Ok(mut model) = models.get_mut(child) {
                model.scale = burst_scale(progress, burst.radius_m);
            }
        }
    }
}

fn burst_scale(progress: f32, radius_m: f32) -> Vec3 {
    let progress = progress.clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - progress).powi(3);
    let reach = radius_m * BURST_START_REACH.lerp(1.0, eased);
    let height = if progress < BURST_RISE_FRACTION {
        progress / BURST_RISE_FRACTION
    } else {
        1.0 - ((progress - BURST_RISE_FRACTION) / (1.0 - BURST_RISE_FRACTION)).powi(2)
    };
    Vec3::new(reach, radius_m * height, reach)
}

fn clear_bombs_on_death(
    defeated: Query<(), (With<Player>, Added<Dead>)>,
    bombs: Query<(Entity, &ThrownBomb)>,
    mut cycles: Query<&mut super::DrinkCycle, (With<Player>, Added<Dead>)>,
    mut commands: Commands,
) {
    for mut cycle in &mut cycles {
        cycle.cancel();
    }
    for (entity, bomb) in &bombs {
        if defeated.contains(bomb.thrower) {
            commands.entity(entity).despawn();
        }
    }
}

fn clear_bombs_after_rest(
    save_requests: Option<MessageReader<SaveAtBed>>,
    sleep_requests: Option<MessageReader<SleepWithoutSaving>>,
    bombs: Query<Entity, With<ThrownBomb>>,
    bursts: Query<Entity, With<BombBurst>>,
    mut commands: Commands,
) {
    let slept = save_requests.is_some_and(|mut reader| reader.read().next().is_some())
        || sleep_requests.is_some_and(|mut reader| reader.read().next().is_some());
    if !slept {
        return;
    }
    for entity in bombs.iter().chain(bursts.iter()) {
        commands.entity(entity).despawn();
    }
}

fn clear_all_bombs(
    bombs: Query<Entity, With<ThrownBomb>>,
    bursts: Query<Entity, With<BombBurst>>,
    mut commands: Commands,
) {
    for entity in bombs.iter().chain(bursts.iter()) {
        commands.entity(entity).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_velocity_adds_upward_lob_and_keeps_level_range_short() {
        let velocity = bomb_launch_velocity(Dir3::Z);
        assert!(
            velocity.y > 0.0,
            "a level throw arcs upward before falling: {velocity:?}"
        );
        assert!(
            (velocity.length() - BOMB_LAUNCH_SPEED_MPS).abs() < 1e-4,
            "launch speed stays normalized to BOMB_LAUNCH_SPEED_MPS"
        );
        // Flight time from shoulder height (~1.46 m) back to ground (y = 0).
        let release_height = 1.46_f32;
        let flight_s = (velocity.y
            + (velocity.y * velocity.y + 2.0 * BOMB_GRAVITY_MPS2 * release_height).sqrt())
            / BOMB_GRAVITY_MPS2;
        let range_m = velocity.z * flight_s;
        assert!(
            (6.0..18.0).contains(&range_m),
            "level bomb throw range ({range_m:.1} m) must be short-to-mid range"
        );
    }

    #[test]
    fn burst_expands_monotonically_to_blast_radius_and_fades() {
        const RADIUS_M: f32 = 3.5;
        let mut reach = 0.0;
        for progress in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let scale = burst_scale(progress, RADIUS_M);
            assert_eq!(scale.x, scale.z);
            assert!(scale.x > reach);
            reach = scale.x;
        }
        assert_eq!(reach, RADIUS_M);
        assert_eq!(burst_scale(1.0, RADIUS_M).y, 0.0);
    }
}
