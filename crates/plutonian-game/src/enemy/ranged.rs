use super::{EnemyPose, clear_path, no_dialogue};
use crate::{
    GameState,
    combat::{CombatSystems, Contact, Dead, Hit},
    interaction::InteractionSystems,
    player::Player,
    terrain::ground_heading,
    world::{Area, SessionEntity},
};
use avian3d::prelude::*;
use bevy::prelude::*;

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
/// Configuration for a ranged enemy's spit attack.
///
/// Distances are in meters, durations in seconds, and speed in meters per
/// second. The muzzle offset is relative to the enemy's origin and is rotated
/// with its heading.
pub struct Spit {
    /// Maximum distance at which the enemy can begin aiming.
    pub(crate) sight_m: f32,
    /// Time spent aiming before the projectile is launched.
    pub windup_seconds: f32,
    /// Minimum delay after launching before another attack can begin.
    pub recovery_seconds: f32,
    /// Projectile travel speed.
    pub(crate) speed_mps: f32,
    /// Maximum distance the projectile travels before disappearing.
    pub travel_m: f32,
    /// Projectile collision radius.
    pub radius_m: f32,
    /// Damage dealt if the projectile hits its target.
    pub damage: u16,
    /// Projectile spawn offset from the enemy's origin, in local coordinates.
    #[serde(deserialize_with = "deserialize_muzzle")]
    pub muzzle: Vec3,
}

fn deserialize_muzzle<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec3, D::Error> {
    <[f32; 3] as serde::Deserialize>::deserialize(deserializer).map(Vec3::from)
}

impl Spit {
    pub(crate) fn is_valid(self) -> bool {
        self.damage != 0
            && self.muzzle.is_finite()
            && [
                self.sight_m,
                self.windup_seconds,
                self.recovery_seconds,
                self.speed_mps,
                self.travel_m,
                self.radius_m,
            ]
            .into_iter()
            .all(crate::content::positive)
    }
}

#[derive(Component)]
pub(crate) struct RangedAttack {
    area: Area,
    spit: Spit,
    phase: Phase,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Windup { remaining: f32, aim: Dir3 },
    Recovery(f32),
}

impl RangedAttack {
    pub(crate) fn engaged(&self) -> bool {
        self.phase != Phase::Idle
    }

    pub(crate) const fn new(area: Area, spit: Spit) -> Self {
        Self {
            area,
            spit,
            phase: Phase::Idle,
        }
    }
}

/// Marks a living spit shooter whose projectiles [`advance_spit`] keeps in
/// flight. The rooted Hushcap carries it beside `RangedAttack`; a mobile
/// shooter such as the Spitter roach carries it beside its own pursuit state,
/// so projectile collision, damage, and cleanup stay shared while only the
/// firing decision differs.
#[derive(Component)]
pub(crate) struct SpitSource;

#[derive(Component)]
pub(crate) struct ChargeLight {
    pub(crate) peak_lumens: f32,
}

#[derive(Component)]
pub struct SpitProjectile {
    source: Entity,
    aim: Dir3,
    remaining_m: f32,
    speed_mps: f32,
    damage: u16,
    shape: Collider,
}

impl SpitProjectile {
    /// Swept world segment `(origin, end, radius)` and shooter for eviction retention.
    pub(crate) fn swept_corridor(&self, origin: Vec3) -> (Entity, Vec3, Vec3, f32) {
        let end = origin + self.aim * self.remaining_m.max(0.0);
        let aabb = self.shape.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        let radius = aabb.size().max_element() * 0.5;
        (self.source, origin, end, radius)
    }
}

#[cfg(any(test, feature = "test-support"))]
impl SpitProjectile {
    pub fn source(&self) -> Entity {
        self.source
    }
}

#[derive(Resource)]
pub(crate) struct SpitVisuals {
    pub(crate) mesh: Handle<Mesh>,
    pub(crate) material: Handle<StandardMaterial>,
}

pub struct RangedPlugin;

impl Plugin for RangedPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, prepare_spit_visuals)
            .add_systems(
                Update,
                (advance_spit, plan_shots)
                    .chain()
                    .in_set(CombatSystems::Detect)
                    .after(InteractionSystems)
                    .run_if(in_state(GameState::Playing))
                    .run_if(no_dialogue),
            )
            .add_systems(
                Update,
                (clear_defeated_shots, light_charge)
                    .after(CombatSystems::Resolve)
                    .run_if(in_state(GameState::Playing)),
            );
    }
}

fn prepare_spit_visuals(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(SpitVisuals {
        mesh: meshes.add(
            Sphere::new(1.0)
                .mesh()
                .ico(2)
                .expect("two subdivisions fit an icosphere"),
        ),
        material: materials.add(StandardMaterial {
            base_color: Color::srgb(0.67, 0.97, 0.76),
            emissive: LinearRgba::rgb(0.48, 2.8, 1.36),
            perceptual_roughness: 0.32,
            ..default()
        }),
    });
}

fn plan_shots(
    time: Res<Time>,
    spatial: SpatialQuery,
    player: Query<(Entity, &Transform), (With<Player>, Without<Dead>)>,
    mut enemies: Query<
        (Entity, &mut RangedAttack, &mut Transform, &mut EnemyPose),
        (Without<Player>, Without<Dead>),
    >,
    visuals: Res<SpitVisuals>,
    mut commands: Commands,
) {
    let delta = time.delta_secs();
    let player = player.single().ok();
    for (source, mut attack, mut transform, mut pose) in &mut enemies {
        let Some((target, player_pose)) = player else {
            if attack.phase != Phase::Idle {
                attack.phase = Phase::Idle;
            }
            pose.set_if_neq(EnemyPose::Idle);
            continue;
        };
        let spit = attack.spit;
        let phase = match attack.phase {
            Phase::Idle => aim_shot(&spatial, source, target, &mut transform, player_pose, spit),
            Phase::Windup { remaining, aim } if remaining <= delta => {
                spawn_spit(
                    &mut commands,
                    &visuals,
                    source,
                    attack.area,
                    &transform,
                    aim,
                    spit,
                );
                Phase::Recovery((spit.recovery_seconds + remaining - delta).max(0.0))
            }
            Phase::Windup { remaining, aim } => Phase::Windup {
                remaining: remaining - delta,
                aim,
            },
            Phase::Recovery(remaining) if remaining <= delta => Phase::Idle,
            Phase::Recovery(remaining) => Phase::Recovery(remaining - delta),
        };
        if attack.phase != phase {
            attack.phase = phase;
        }
        pose.set_if_neq(match phase {
            Phase::Idle => EnemyPose::Idle,
            _ => EnemyPose::Attacking,
        });
    }
}

fn aim_shot(
    spatial: &SpatialQuery,
    source: Entity,
    target: Entity,
    transform: &mut Transform,
    player: &Transform,
    spit: Spit,
) -> Phase {
    let toward = player.translation - transform.translation;
    if toward.length_squared() > spit.sight_m * spit.sight_m {
        return Phase::Idle;
    }
    let heading = ground_heading(toward);
    let muzzle = transform.translation + heading * spit.muzzle;
    let Ok(aim) = Dir3::new(player.translation - muzzle) else {
        return Phase::Idle;
    };
    let filter = SpatialQueryFilter::from_excluded_entities([source, target]);
    if !clear_path(spatial, &filter, muzzle, player.translation) {
        return Phase::Idle;
    }
    if transform.rotation != heading {
        transform.rotation = heading;
    }
    Phase::Windup {
        remaining: spit.windup_seconds,
        aim,
    }
}

pub(crate) fn spawn_spit(
    commands: &mut Commands,
    visuals: &SpitVisuals,
    source: Entity,
    area: Area,
    transform: &Transform,
    aim: Dir3,
    spit: Spit,
) {
    let projectile = commands
        .spawn((
            SessionEntity,
            Name::new("Spit projectile"),
            SpitProjectile {
                source,
                aim,
                remaining_m: spit.travel_m,
                speed_mps: spit.speed_mps,
                damage: spit.damage,
                shape: Collider::sphere(spit.radius_m),
            },
            Mesh3d(visuals.mesh.clone()),
            MeshMaterial3d(visuals.material.clone()),
            Transform::from_translation(transform.translation + transform.rotation * spit.muzzle)
                .with_rotation(ground_heading(*aim))
                .with_scale(Vec3::new(
                    spit.radius_m,
                    spit.radius_m,
                    spit.radius_m * 1.55,
                )),
        ))
        .id();
    crate::world::own_in_area(commands, projectile, area);
}

fn advance_spit(
    time: Res<Time>,
    spatial: SpatialQuery,
    player: Query<Entity, (With<Player>, Without<Dead>)>,
    sources: Query<(), (With<SpitSource>, Without<Dead>)>,
    tracked: Query<
        (
            Entity,
            &Transform,
            Option<&Collider>,
            &crate::simulation_level::ActorRelevance,
        ),
        (Without<Dead>, Without<SpitProjectile>),
    >,
    mut wakes: Option<ResMut<Messages<crate::simulation_level::WakeRequest>>>,
    mut projectiles: Query<(Entity, &mut SpitProjectile, &mut Transform)>,
    mut hits: MessageWriter<Hit>,
    mut commands: Commands,
) {
    let target = player.single().ok();
    for (entity, mut shot, mut transform) in &mut projectiles {
        let Some(target) = target else {
            commands.entity(entity).despawn();
            continue;
        };
        if !sources.contains(shot.source) {
            commands.entity(entity).despawn();
            continue;
        }
        let distance = shot.remaining_m.min(shot.speed_mps * time.delta_secs());
        if distance == 0.0 {
            continue;
        }
        let shot_radius = crate::simulation_level::collider_radius(&shot.shape);
        crate::simulation_level::wake_along_segment(
            transform.translation,
            transform.translation + *shot.aim * distance,
            shot_radius,
            shot.source,
            tracked.iter(),
            &mut wakes,
        );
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
            if hit.entity == target {
                hits.write(Hit {
                    source: shot.source,
                    target,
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

fn clear_defeated_shots(
    defeated: Query<(), (With<SpitSource>, Added<Dead>)>,
    projectiles: Query<(Entity, &SpitProjectile)>,
    mut commands: Commands,
) {
    for (entity, shot) in &projectiles {
        if defeated.contains(shot.source) {
            commands.entity(entity).despawn();
        }
    }
}

fn light_charge(
    enemies: Query<(&RangedAttack, &Children, Has<Dead>)>,
    mut lights: Query<(&ChargeLight, &mut PointLight, &mut Visibility)>,
) {
    for (attack, children, dead) in &enemies {
        let charge = match attack.phase {
            Phase::Windup { remaining, .. } if !dead => {
                1.0 - remaining / attack.spit.windup_seconds
            }
            _ => 0.0,
        };
        for child in children.iter() {
            if let Ok((light, mut lamp, mut visibility)) = lights.get_mut(child) {
                let intensity = light.peak_lumens * charge;
                if lamp.intensity != intensity {
                    lamp.intensity = intensity;
                }
                let next_visibility = if intensity > 0.0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if *visibility != next_visibility {
                    *visibility = next_visibility;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::Health,
        content::{EnemyArchetype, test_enemies},
        dialogue::Dialogue,
        enemy::tests::test_app,
        player::{PLAYER_COLLIDER_LENGTH, PLUTONIAN_COLLIDER_RADIUS_M},
    };
    use bevy::ecs::system::RunSystemOnce;

    fn spit() -> Spit {
        test_enemies()
            .get(EnemyArchetype::Hushcap.id())
            .expect("shipped Hushcap definition")
            .spit()
    }

    fn encounter() -> (App, Entity, Entity) {
        let mut app = test_app();
        let world = app.world_mut();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        let mut player = Player::default();
        player.area = Area::OldRelay;
        let player = world
            .spawn((
                player,
                Transform::from_xyz(0.0, 0.91, 5.0),
                RigidBody::Static,
                Collider::capsule(PLUTONIAN_COLLIDER_RADIUS_M, PLAYER_COLLIDER_LENGTH),
            ))
            .id();
        let enemy = world
            .spawn((
                RangedAttack::new(Area::OldRelay, spit()),
                SpitSource,
                EnemyPose::Idle,
                Transform::IDENTITY,
                Health::new(42.0),
                RigidBody::Static,
                Collider::cuboid(0.8, 1.2, 0.8),
            ))
            .id();
        (app, player, enemy)
    }

    fn tick(app: &mut App, frames: usize) -> usize {
        let mut shots = 0;
        let mut projectiles = app
            .world_mut()
            .query_filtered::<Entity, With<SpitProjectile>>();
        let mut previous = projectiles.single(app.world()).ok();
        for _ in 0..frames {
            app.update();
            let current = projectiles.single(app.world()).ok();
            shots += usize::from(current.is_some() && current != previous);
            previous = current;
        }
        shots
    }

    fn health(app: &App, entity: Entity) -> f64 {
        app.world()
            .get::<Health>(entity)
            .expect("actor health")
            .current()
    }

    fn cover(app: &mut App) -> Entity {
        app.world_mut()
            .spawn((
                Transform::from_xyz(0.0, 1.0, 2.6),
                RigidBody::Static,
                Collider::cuboid(1.1, 2.0, 0.2),
            ))
            .id()
    }

    #[test]
    fn an_unobstructed_shot_fires_once_and_damages_the_player_once() {
        let (mut app, player, enemy) = encounter();
        let initial_health = health(&app, player);
        assert_eq!(tick(&mut app, 38), 0);
        assert_eq!(health(&app, player), initial_health);
        assert_eq!(tick(&mut app, 58), 1);
        assert_eq!(
            health(&app, player),
            initial_health - f64::from(spit().damage)
        );
        assert_eq!(
            app.world()
                .get::<Transform>(enemy)
                .expect("rooted enemy")
                .translation,
            Vec3::ZERO
        );
    }

    #[test]
    fn a_sidestep_during_windup_escapes_the_locked_shot() {
        let (mut app, player, _) = encounter();
        let initial_health = health(&app, player);
        assert_eq!(tick(&mut app, 12), 0);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player pose")
            .translation
            .x = 1.6;
        assert_eq!(tick(&mut app, 84), 1);
        assert_eq!(health(&app, player), initial_health);
    }

    #[test]
    fn cover_prevents_aiming_and_intercepts_a_committed_shot() {
        let (mut app, player, _) = encounter();
        let initial_health = health(&app, player);
        let barrier = cover(&mut app);
        assert_eq!(tick(&mut app, 70), 0);
        app.world_mut().despawn(barrier);
        assert_eq!(tick(&mut app, 17), 0);
        cover(&mut app);
        assert_eq!(tick(&mut app, 55), 1);
        assert_eq!(health(&app, player), initial_health);
        let mut shots = app.world_mut().query::<&SpitProjectile>();
        assert_eq!(shots.iter(app.world()).count(), 0);
    }

    #[test]
    fn dialogue_pauses_shots_and_death_clears_them() {
        let (mut app, player, enemy) = encounter();
        let initial_health = health(&app, player);
        assert_eq!(tick(&mut app, 48), 1);
        app.world_mut()
            .resource_mut::<Dialogue>()
            .show_notice_text("Survey log");
        assert_eq!(tick(&mut app, 60), 0);
        assert_eq!(health(&app, player), initial_health);
        let mut shots = app.world_mut().query::<&SpitProjectile>();
        assert_eq!(shots.iter(app.world()).count(), 1);
        app.world_mut().write_message(Hit {
            source: player,
            target: enemy,
            damage: 42,
            contact: None,
        });
        app.update();
        assert!(app.world().get::<Dead>(enemy).is_some());
        assert_eq!(shots.iter(app.world()).count(), 0);
    }

    #[test]
    fn paused_flight_resumes_and_removing_the_source_discards_the_shot() {
        let (mut app, player, enemy) = encounter();
        let initial_health = health(&app, player);
        assert_eq!(tick(&mut app, 48), 1);
        let mut shots = app
            .world_mut()
            .query_filtered::<&Transform, With<SpitProjectile>>();
        let before_pause = *shots.single(app.world()).expect("the shot is in flight");
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Paused);
        assert_eq!(tick(&mut app, 60), 0);
        assert_eq!(
            *shots.single(app.world()).expect("the shot is paused"),
            before_pause
        );

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        assert_eq!(tick(&mut app, 3), 0);
        assert_ne!(
            *shots.single(app.world()).expect("the shot has resumed"),
            before_pause
        );
        app.world_mut().despawn(enemy);
        assert_eq!(tick(&mut app, 60), 0);
        assert!(shots.iter(app.world()).next().is_none());
        assert_eq!(health(&app, player), initial_health);
    }

    #[test]
    fn charge_light_visibility_follows_the_charge() {
        let mut world = World::new();
        let spit = spit();
        let attack = RangedAttack {
            area: Area::Surface,
            spit,
            phase: Phase::Windup {
                remaining: spit.windup_seconds * 0.5,
                aim: Dir3::NEG_Z,
            },
        };
        let enemy = world.spawn(attack).id();
        let lamp = world
            .spawn((
                ChildOf(enemy),
                ChargeLight { peak_lumens: 100.0 },
                PointLight {
                    intensity: 0.0,
                    ..default()
                },
                Visibility::Hidden,
                Transform::default(),
            ))
            .id();

        world
            .run_system_once(light_charge)
            .expect("light a charging enemy");
        assert!(
            world
                .get::<PointLight>(lamp)
                .expect("charge light")
                .intensity
                > 0.0,
            "a charging enemy's light must be lit"
        );

        world
            .get_mut::<RangedAttack>(enemy)
            .expect("ranged attack")
            .phase = Phase::Idle;
        world
            .run_system_once(light_charge)
            .expect("hide a released charge light");
        assert_eq!(
            world
                .get::<PointLight>(lamp)
                .expect("charge light")
                .intensity,
            0.0,
            "a released charge light must be dark"
        );
    }
}
