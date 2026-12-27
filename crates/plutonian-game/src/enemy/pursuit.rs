use super::{Bite, ChamberBounds, Enemy};
use crate::{
    combat::Dead,
    player::Player,
    workload::{Counter, count},
};
use avian3d::prelude::*;
use bevy::{ecs::entity::EntityHashMap, prelude::*};

/// One pre-movement snapshot for all planners, including stationary obstacles.
/// Only pursuit sight ignores other enemies. Contact and movement keep their own filters.
#[derive(Resource, Default)]
pub struct PursuitCrowd {
    bodies: EntityHashMap<Body>,
    pub sight: SpatialQueryFilter,
    /// Ground under the player, probed once per tick by [`snapshot_crowd`] so
    /// every planner reuses the same value instead of raycasting per enemy.
    pub(crate) target_ground: Option<Vec3>,
}

struct Body {
    position: Vec3,
    half_width: f32,
    bottom: f32,
    top: f32,
}

pub fn snapshot_crowd(
    mut crowd: ResMut<PursuitCrowd>,
    spatial: SpatialQuery,
    enemies: Query<(Entity, &Transform, &Collider), (With<Enemy>, Without<Dead>)>,
    player: Query<(Entity, &Transform), With<Player>>,
) {
    crowd.bodies.clear();
    crowd.sight.excluded_entities.clear();
    let mut target = None;
    for (entity, transform) in &player {
        crowd.sight.excluded_entities.insert(entity);
        target = Some(transform.translation);
    }
    for (entity, transform, collider) in &enemies {
        // Local X is lateral for every pursuer. Turning must not change passing clearance.
        let bounds = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        let position = transform.translation;
        crowd.bodies.insert(
            entity,
            Body {
                position,
                half_width: bounds.max.x.max(-bounds.min.x),
                bottom: position.y + bounds.min.y,
                top: position.y + bounds.max.y,
            },
        );
        crowd.sight.excluded_entities.insert(entity);
    }
    crowd.target_ground =
        target.map(|position| super::ground_under(&spatial, &crowd.sight, position));
}

/// Player ground for this tick: the value [`snapshot_crowd`] probed once, or a
/// direct probe for harnesses that run a planner without the snapshot.
pub fn target_ground(crowd: &PursuitCrowd, spatial: &SpatialQuery, target: Vec3) -> Vec3 {
    crowd
        .target_ground
        .unwrap_or_else(|| super::ground_under(spatial, &crowd.sight, target))
}

pub enum BiteApproach {
    Windup,
    Advance { waypoint: Option<Vec3> },
}

impl PursuitCrowd {
    /// A clear approach uses the planner's normal movement (direct or weaving).
    /// Finish passing before locking a heading, even inside bite range.
    pub(crate) fn bite_approach(
        &self,
        entity: Entity,
        position: Vec3,
        target: Vec3,
        bite: Bite,
        bounds: Option<ChamberBounds>,
        accessible: impl Fn(Vec3) -> bool,
    ) -> BiteApproach {
        let waypoint = self.passing_waypoint(entity, target, bounds, accessible);
        if waypoint.is_none() && position.distance_squared(target) <= bite.range * bite.range {
            BiteApproach::Windup
        } else {
            BiteApproach::Advance { waypoint }
        }
    }

    /// Route around the nearest body before committing to a melee attack.
    /// Only the trailing actor yields, so adjacent pursuers cannot keep diverting each other.
    pub(crate) fn passing_waypoint(
        &self,
        entity: Entity,
        target: Vec3,
        bounds: Option<ChamberBounds>,
        accessible: impl Fn(Vec3) -> bool,
    ) -> Option<Vec3> {
        let actor = self.bodies.get(&entity)?;
        let toward = target.xz() - actor.position.xz();
        let forward = toward.try_normalize()?;
        let right = forward.perp();
        let distance_squared = toward.length_squared();
        let distance = distance_squared.sqrt();
        let (_, blocker) = self
            .bodies
            .iter()
            .filter(|&(other, body)| {
                count(Counter::PursuitCandidates);
                if *other == entity || body.bottom >= actor.top || body.top <= actor.bottom {
                    return false;
                }
                let offset = body.position.xz() - actor.position.xz();
                let clearance = actor.half_width + body.half_width;
                let ahead = offset.dot(forward);
                let remaining = body.position.xz().distance_squared(target.xz());
                ahead >= 0.0
                    && ahead < 2.0 * clearance
                    && ahead < distance
                    && offset.dot(right).abs() < clearance
                    && (remaining < distance_squared
                        || (remaining == distance_squared && *other < entity))
            })
            .min_by(|(a, first), (b, second)| {
                let distance =
                    |body: &Body| body.position.xz().distance_squared(actor.position.xz());
                distance(first).total_cmp(&distance(second)).then(a.cmp(b))
            })?;

        let offset = blocker.position.xz() - actor.position.xz();
        let side = if offset.dot(right) > 0.0 {
            -right
        } else {
            right
        };
        let flank = actor.position.xz() + offset * 0.5;
        let pass = side * (actor.half_width + blocker.half_width);
        let preferred = flank + pass;
        let point = Vec3::new(preferred.x, target.y, preferred.y);
        if bounds.is_none_or(|bounds| bounds.contains(preferred)) && accessible(point) {
            return Some(point);
        }
        let mut alternate = flank - pass;
        if let Some(bounds) = bounds {
            alternate = alternate.clamp(bounds.min_xz, bounds.max_xz);
        }
        let point = Vec3::new(alternate.x, target.y, alternate.y);
        accessible(point).then_some(point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GameState, centiworm,
        combat::{ConfirmedHit, Health},
        content::{EnemyArchetype, test_enemies},
        enemy::{EncounterClass, tests::test_app},
        gullet_moth,
        loading::EnemyVisuals,
        player::PLAYER_GROUND_OFFSET,
        roach,
        world::Area,
        worm_nest::ORIGIN,
    };

    fn arena(floor: Vec3) -> (App, Entity) {
        arena_with_floor_offset(floor, 0.0)
    }

    fn arena_with_floor_offset(floor: Vec3, offset_x: f32) -> (App, Entity) {
        let mut app = test_app();
        let world = app.world_mut();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(20.0, 1.0, 20.0),
            Transform::from_translation(floor + Vec3::new(offset_x, -0.5, 0.0)),
        ));
        let player = world
            .spawn((
                Player::default(),
                Health::new(500.0),
                Transform::from_translation(floor + Vec3::Y * PLAYER_GROUND_OFFSET),
            ))
            .id();
        (app, player)
    }

    fn assert_trailing_hit(app: &mut App, player: Entity, follower: Entity) {
        let mut hits = app
            .world()
            .resource::<Messages<ConfirmedHit>>()
            .get_cursor_current();
        for _ in 0..250 {
            app.update();
            if hits
                .read(app.world().resource::<Messages<ConfirmedHit>>())
                .any(|hit| hit.source == follower && hit.target == player)
            {
                return;
            }
        }
        panic!(
            "trailing attacker never landed a hit at {:?}",
            app.world().get::<Transform>(follower)
        );
    }

    #[test]
    fn new_enemy_colliders_participate_without_species_registration() {
        let mut app = crate::test_app::base_app(std::time::Duration::from_millis(20));
        app.init_resource::<PursuitCrowd>()
            .add_systems(Update, snapshot_crowd);
        let actor = app
            .world_mut()
            .spawn((Enemy, Transform::IDENTITY, Collider::sphere(0.4)))
            .id();
        let obstacle = app
            .world_mut()
            .spawn((
                Enemy,
                Transform::from_xyz(0.0, 0.0, 1.4),
                Collider::sphere(0.6),
            ))
            .id();
        let target = Vec3::Z * 4.0;
        let bounds = ChamberBounds {
            min_xz: Vec2::ZERO,
            max_xz: Vec2::splat(5.0),
        };
        app.finish();
        app.cleanup();
        let pass = |app: &mut App| {
            app.update();
            app.world().resource::<PursuitCrowd>().passing_waypoint(
                actor,
                target,
                Some(bounds),
                |_| true,
            )
        };
        let waypoint = pass(&mut app).expect("stationary body blocks pursuit");
        assert!(bounds.contains(waypoint.xz()) && waypoint.x > 0.0);
        app.world_mut()
            .get_mut::<Transform>(obstacle)
            .expect("obstacle")
            .translation
            .y = 3.0;
        assert!(pass(&mut app).is_none(), "room to pass underneath");
        app.world_mut()
            .entity_mut(obstacle)
            .insert((Transform::from_xyz(0.0, 0.0, 1.4), Dead));
        assert!(
            pass(&mut app).is_none(),
            "dead enemies do not divert pursuit"
        );
    }

    #[test]
    fn ground_pursuer_uses_the_supported_flank_beside_a_ledge() {
        // The preferred pass is toward negative X. Only the opposite side has support.
        let (mut app, player) = arena_with_floor_offset(Vec3::ZERO, 9.9);
        let follower = spawn_ground_pair(&mut app);
        assert_trailing_hit(&mut app, player, follower);
        assert!(
            app.world()
                .get::<Transform>(follower)
                .expect("follower")
                .translation
                .x
                > 0.0
        );
    }

    fn spawn_ground_pair(app: &mut App) -> Entity {
        let mut commands = app.world_mut().commands();
        roach::spawn(
            &mut commands,
            &EnemyVisuals::test_stub(&roach::MODEL),
            test_enemies()
                .get(EnemyArchetype::Roach.id())
                .expect("roach"),
            Transform::from_xyz(0.0, roach::GROUND_OFFSET, -1.2),
            Area::NivalisBasin,
            EncounterClass::Disposable,
        );
        centiworm::spawn(
            &mut commands,
            &EnemyVisuals::test_stub(&centiworm::MODEL),
            test_enemies()
                .get(EnemyArchetype::Centiworm.id())
                .expect("centiworm"),
            Transform::from_xyz(0.0, centiworm::GROUND_OFFSET, -3.0),
            Area::NivalisBasin,
            EncounterClass::Disposable,
        )
    }

    #[test]
    fn trailing_moth_flanks_another_moth_and_lands_its_swoop() {
        let floor = ORIGIN + Vec3::new(0.0, 0.0, -34.0);
        let (mut app, player) = arena(floor);
        let mut spawn = |z| {
            gullet_moth::spawn(
                &mut app.world_mut().commands(),
                &EnemyVisuals::test_stub(&gullet_moth::MODEL),
                test_enemies()
                    .get(EnemyArchetype::GulletMoth.id())
                    .expect("moth"),
                Transform::from_translation(floor + Vec3::new(0.0, gullet_moth::HOVER_OFFSET, z)),
                Area::WormNest,
                EncounterClass::Disposable,
            )
        };
        spawn(-1.5);
        let follower = spawn(-3.2);
        assert_trailing_hit(&mut app, player, follower);

        // A moth can also bite in a chamber corner beyond its patrol box.
        let corner = gullet_moth::chamber_bounds().max_xz - Vec2::splat(0.01);
        let floor = Vec3::new(corner.x, ORIGIN.y, corner.y);
        let (mut app, player) = arena(floor);
        let moth = gullet_moth::spawn(
            &mut app.world_mut().commands(),
            &EnemyVisuals::test_stub(&gullet_moth::MODEL),
            test_enemies()
                .get(EnemyArchetype::GulletMoth.id())
                .expect("moth"),
            Transform::from_translation(floor + Vec3::new(-3.0, gullet_moth::HOVER_OFFSET, -3.0)),
            Area::WormNest,
            EncounterClass::Disposable,
        );
        assert_trailing_hit(&mut app, player, moth);
    }
}
