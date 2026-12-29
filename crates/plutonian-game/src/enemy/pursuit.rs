use super::{Bite, ChamberBounds, Enemy};
use crate::{
    combat::Dead,
    player::Player,
    spatial::{SpatialBounds, SpatialGrid},
    workload::{Counter, count},
};
use avian3d::prelude::*;
use bevy::{ecs::entity::EntityHashMap, prelude::*};
use std::cmp::Ordering;

/// How far ahead of a pursuer (in multiples of combined half-widths) a blocker
/// can sit and still divert it. `passing_waypoint` derives its nearby-query
/// reach from this, so the two cannot drift apart.
const PASS_LOOKAHEAD_MULTIPLIER: f32 = 2.0;

/// One pre-movement snapshot for all planners, including stationary obstacles.
/// Only pursuit sight ignores other enemies. Contact and movement keep their own filters.
/// Passing decisions query the nearby `grid` instead of scanning every body;
/// see [`crate::spatial`] for snapshot validity.
#[derive(Resource, Default)]
pub struct PursuitCrowd {
    bodies: EntityHashMap<Body>,
    grid: SpatialGrid<Body>,
    /// Widest indexed body, bounding every passing query (see `passing_waypoint`).
    max_half_width: f32,
    pub sight: SpatialQueryFilter,
    /// Ground under the player, probed once per tick by [`snapshot_crowd`] so
    /// every planner reuses the same value instead of raycasting per enemy.
    pub(crate) target_ground: Option<Vec3>,
    /// Ground under living enemies and allied fighters, populated once per tick
    /// in [`snapshot_crowd`] when any [`AlliedFighter`](crate::allied::AlliedFighter)
    /// is present so faction target selection avoids O(enemies × allies) raycasts.
    actor_grounds: EntityHashMap<Vec3>,
}

#[derive(Clone, Copy, Debug)]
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
    allies: Query<
        (Entity, &Transform, &Collider),
        (
            With<crate::allied::AlliedFighter>,
            Without<Enemy>,
            Without<Dead>,
        ),
    >,
    player: Query<(Entity, &Transform), With<Player>>,
) {
    crowd.clear();
    let mut target = None;
    for (entity, transform) in &player {
        crowd.sight.excluded_entities.insert(entity);
        target = Some(transform.translation);
    }
    let has_allies = !allies.is_empty();
    for (entity, transform, collider) in enemies.iter().chain(allies.iter()) {
        // Local X is lateral for every pursuer. Turning must not change passing clearance.
        let bounds = collider.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
        let position = transform.translation;
        crowd.insert_body(
            entity,
            Body {
                position,
                half_width: bounds.max.x.max(-bounds.min.x),
                bottom: position.y + bounds.min.y,
                top: position.y + bounds.max.y,
            },
        );
        crowd.sight.excluded_entities.insert(entity);
        if has_allies {
            let ground = super::ground_under(&spatial, &crowd.sight, position);
            crowd.actor_grounds.insert(entity, ground);
        }
    }
    crowd.target_ground =
        target.map(|position| super::ground_under(&spatial, &crowd.sight, position));
}

/// Drop the pre-movement snapshot so no stale bodies survive a session
/// reset or an Area transfer (see [`crate::spatial`] snapshot validity).
pub(crate) fn clear_crowd_on_reset(
    _: On<crate::save::SessionReset>,
    mut crowd: ResMut<PursuitCrowd>,
) {
    crowd.clear();
}

/// Drop the pre-movement snapshot on Area transfer; see [`clear_crowd_on_reset`].
pub(crate) fn clear_crowd(mut crowd: ResMut<PursuitCrowd>) {
    crowd.clear();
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
    fn clear(&mut self) {
        self.bodies.clear();
        self.grid.clear();
        self.max_half_width = 0.0;
        self.sight.excluded_entities.clear();
        self.target_ground = None;
        self.actor_grounds.clear();
    }

    /// Cached ground position for `entity` from this tick's [`snapshot_crowd`],
    /// falling back to `fallback` when absent (e.g. direct unit-test calls).
    pub(crate) fn actor_ground(&self, entity: Entity, fallback: impl FnOnce() -> Vec3) -> Vec3 {
        self.actor_grounds
            .get(&entity)
            .copied()
            .unwrap_or_else(fallback)
    }

    fn insert_body(&mut self, entity: Entity, body: Body) {
        let bounds =
            SpatialBounds::cylinder_xz(body.position.xz(), body.half_width, body.bottom, body.top);
        self.max_half_width = self.max_half_width.max(body.half_width);
        self.grid.insert(entity, bounds, body);
        self.bodies.insert(entity, body);
    }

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
        let actor = *self.bodies.get(&entity)?;
        let toward = target.xz() - actor.position.xz();
        let forward = toward.try_normalize()?;
        let right = forward.perp();
        let distance_squared = toward.length_squared();
        let distance = distance_squared.sqrt();
        // An eligible blocker sits ahead < PASS_LOOKAHEAD_MULTIPLIER * clearance
        // with |lateral| < clearance, where clearance <= actor + widest body,
        // so its centre lies within sqrt(lookahead^2 + 1^2) * (actor + widest).
        // The centre is inside its stored bounds, so the box below yields
        // every eligible blocker; the exact tests then decide.
        let reach = (actor.half_width + self.max_half_width)
            * (PASS_LOOKAHEAD_MULTIPLIER * PASS_LOOKAHEAD_MULTIPLIER + 1.0).sqrt();
        let query = SpatialBounds::new(
            Vec3::new(
                actor.position.x - reach,
                actor.bottom,
                actor.position.z - reach,
            ),
            Vec3::new(
                actor.position.x + reach,
                actor.top,
                actor.position.z + reach,
            ),
        );
        let mut best: Option<(Entity, Body, f32)> = None;
        self.grid.query_aabb(query, |other, _, body| {
            count(Counter::PursuitCandidates);
            if other == entity || body.bottom >= actor.top || body.top <= actor.bottom {
                return;
            }
            let offset = body.position.xz() - actor.position.xz();
            let clearance = actor.half_width + body.half_width;
            let ahead = offset.dot(forward);
            let remaining = body.position.xz().distance_squared(target.xz());
            if !(ahead >= 0.0
                && ahead < PASS_LOOKAHEAD_MULTIPLIER * clearance
                && ahead < distance
                && offset.dot(right).abs() < clearance
                && (remaining < distance_squared
                    || (remaining == distance_squared && other < entity)))
            {
                return;
            }
            let blocker_distance = body.position.xz().distance_squared(actor.position.xz());
            let wins = match best {
                None => true,
                Some((best_entity, _, best_distance)) => {
                    blocker_distance
                        .total_cmp(&best_distance)
                        .then_with(|| other.cmp(&best_entity))
                        == Ordering::Less
                }
            };
            if wins {
                best = Some((other, *body, blocker_distance));
            }
        });
        let (_, blocker, _) = best?;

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
        world::AreaId,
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
            AreaId::NivalisBasin,
            EncounterClass::Disposable,
        );
        centiworm::spawn(
            &mut commands,
            &EnemyVisuals::test_stub(&centiworm::MODEL),
            test_enemies()
                .get(EnemyArchetype::Centiworm.id())
                .expect("centiworm"),
            Transform::from_xyz(0.0, centiworm::GROUND_OFFSET, -3.0),
            AreaId::NivalisBasin,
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
                AreaId::WormNest,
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
            AreaId::WormNest,
            EncounterClass::Disposable,
        );
        assert_trailing_hit(&mut app, player, moth);
    }

    #[test]
    fn trailing_attacker_still_lands_hit_with_distant_crowd_present() {
        let (mut app, player) = arena(Vec3::ZERO);
        // Stationary bodies the snapshot indexes far from the pursuit:
        // passing must ignore them exactly as with a sparse crowd.
        for i in 0..40_i32 {
            use az::CheckedAs as _;
            let x = 60.0 + (i % 8).checked_as::<f32>().expect("small") * 3.0;
            let z = 60.0 + (i / 8).checked_as::<f32>().expect("small") * 3.0;
            app.world_mut()
                .spawn((Enemy, Transform::from_xyz(x, 0.0, z), Collider::sphere(0.4)));
        }
        let follower = spawn_ground_pair(&mut app);
        assert_trailing_hit(&mut app, player, follower);
    }

    /// Entities in ascending order, so `pool[i] < pool[j]` for `i < j`:
    /// Entity ordering is not spawn order in this Bevy version.
    fn entities(count: usize) -> Vec<Entity> {
        let mut world = World::new();
        let mut entities: Vec<Entity> = (0..count).map(|_| world.spawn_empty().id()).collect();
        entities.sort_unstable();
        entities
    }

    fn body_at(position: Vec3, half_width: f32, height: f32) -> Body {
        Body {
            position,
            half_width,
            bottom: position.y,
            top: position.y + height,
        }
    }

    fn crowd_of(bodies: &[(Entity, Body)]) -> PursuitCrowd {
        let mut crowd = PursuitCrowd::default();
        for &(entity, body) in bodies {
            crowd.insert_body(entity, body);
        }
        crowd
    }

    #[derive(Clone, Copy)]
    enum AccessibleMode {
        All,
        PositiveX,
        NegativeX,
        RejectsAll,
    }

    fn accessible(mode: AccessibleMode, point: Vec3) -> bool {
        match mode {
            AccessibleMode::All => true,
            AccessibleMode::PositiveX => point.x > 0.0,
            AccessibleMode::NegativeX => point.x <= 0.0,
            AccessibleMode::RejectsAll => false,
        }
    }

    /// The original full-scan passing choice, kept as the oracle the nearby
    /// query must reproduce exactly (#1169).
    /// If this ever needs modifying, delete it and its callers instead:
    /// a changed oracle no longer proves anything.
    fn oracle_passing_waypoint(
        bodies: &[(Entity, Body)],
        entity: Entity,
        target: Vec3,
        bounds: Option<ChamberBounds>,
        accessible: impl Fn(Vec3) -> bool,
    ) -> Option<Vec3> {
        let actor = bodies
            .iter()
            .find(|&&(e, _)| e == entity)
            .map(|&(_, b)| b)?;
        let toward = target.xz() - actor.position.xz();
        let forward = toward.try_normalize()?;
        let right = forward.perp();
        let distance_squared = toward.length_squared();
        let distance = distance_squared.sqrt();
        let (_, blocker) = bodies
            .iter()
            .filter(|&&(other, body)| {
                if other == entity || body.bottom >= actor.top || body.top <= actor.bottom {
                    return false;
                }
                let offset = body.position.xz() - actor.position.xz();
                let clearance = actor.half_width + body.half_width;
                let ahead = offset.dot(forward);
                let remaining = body.position.xz().distance_squared(target.xz());
                ahead >= 0.0
                    && ahead < PASS_LOOKAHEAD_MULTIPLIER * clearance
                    && ahead < distance
                    && offset.dot(right).abs() < clearance
                    && (remaining < distance_squared
                        || (remaining == distance_squared && other < entity))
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

    fn assert_matches_oracle(
        name: &str,
        bodies: &[(Entity, Body)],
        actor: Entity,
        target: Vec3,
        bounds: Option<ChamberBounds>,
        mode: AccessibleMode,
        expect_some: bool,
    ) {
        let expected = oracle_passing_waypoint(bodies, actor, target, bounds, |point| {
            accessible(mode, point)
        });
        let actual = crowd_of(bodies)
            .passing_waypoint(actor, target, bounds, |point| accessible(mode, point));
        assert_eq!(actual, expected, "{name}");
        assert_eq!(actual.is_some(), expect_some, "{name}");
    }

    type PassingCase = (
        &'static str,
        Vec<(Entity, Body)>,
        Entity,
        Vec3,
        Option<ChamberBounds>,
        AccessibleMode,
        bool,
    );

    fn passing_case(
        name: &'static str,
        bodies: Vec<(Entity, Body)>,
        target: Vec3,
        bounds: Option<ChamberBounds>,
        mode: AccessibleMode,
        expect_some: bool,
    ) -> PassingCase {
        let actor = bodies[0].0;
        (name, bodies, actor, target, bounds, mode, expect_some)
    }

    fn basic_passing_cases(pool: &[Entity]) -> Vec<PassingCase> {
        let (a0, a1) = (pool[0], pool[1]);
        let actor = body_at(Vec3::ZERO, 0.4, 1.0);
        let wide_actor = body_at(Vec3::ZERO, 0.5, 1.0);
        let target = Vec3::new(0.0, 0.0, 10.0);
        let all = AccessibleMode::All;
        let ahead = |body: Body| vec![(a0, actor), (a1, body)];
        vec![
            passing_case("clear", vec![(a0, actor)], target, None, all, false),
            passing_case(
                "blocker ahead",
                ahead(body_at(Vec3::new(0.0, 0.0, 1.0), 0.5, 1.0)),
                target,
                None,
                all,
                true,
            ),
            passing_case(
                "blocker behind",
                ahead(body_at(Vec3::new(0.0, 0.0, -1.0), 0.5, 1.0)),
                target,
                None,
                all,
                false,
            ),
            passing_case(
                "beyond lookahead for its width",
                ahead(body_at(Vec3::new(0.0, 0.0, 2.5), 0.5, 1.0)),
                target,
                None,
                all,
                false,
            ),
            passing_case(
                "wide blocker within its own lookahead",
                ahead(body_at(Vec3::new(0.0, 0.0, 4.5), 2.0, 1.0)),
                target,
                None,
                all,
                true,
            ),
            passing_case(
                "stacked floor touching overhead",
                ahead(body_at(Vec3::new(0.0, 1.0, 1.0), 0.5, 1.0)),
                target,
                None,
                all,
                false,
            ),
            passing_case(
                "stacked floor clear overhead",
                ahead(body_at(Vec3::new(0.0, 2.0, 1.0), 0.5, 1.0)),
                target,
                None,
                all,
                false,
            ),
            passing_case(
                "overlapping step overhead",
                ahead(body_at(Vec3::new(0.0, 0.5, 1.0), 0.5, 1.0)),
                target,
                None,
                all,
                true,
            ),
            passing_case(
                "lateral beyond clearance",
                ahead(body_at(Vec3::new(1.6, 0.0, 1.0), 0.5, 1.0)),
                target,
                None,
                all,
                false,
            ),
            passing_case(
                "lateral just inside clearance",
                ahead(body_at(Vec3::new(0.8, 0.0, 1.0), 0.5, 1.0)),
                target,
                None,
                all,
                true,
            ),
            passing_case(
                "blocker beyond target",
                ahead(body_at(Vec3::new(0.0, 0.0, 3.5), 2.0, 1.0)),
                Vec3::new(0.0, 0.0, 3.0),
                None,
                all,
                false,
            ),
            passing_case(
                "side blocker farther from target does not take priority",
                vec![
                    (a0, wide_actor),
                    (a1, body_at(Vec3::new(0.95, 0.0, 0.2), 0.5, 1.0)),
                ],
                Vec3::new(0.0, 0.0, 1.2),
                None,
                all,
                false,
            ),
            passing_case(
                "target at actor",
                ahead(body_at(Vec3::new(0.0, 0.0, 1.0), 0.5, 1.0)),
                Vec3::ZERO,
                None,
                all,
                false,
            ),
        ]
    }

    fn chamber_and_tie_passing_cases(pool: &[Entity]) -> Vec<PassingCase> {
        let (a0, a1, a2) = (pool[0], pool[1], pool[2]);
        let wide_actor = body_at(Vec3::ZERO, 0.5, 1.0);
        let blocker = body_at(Vec3::new(0.3, 0.0, 1.0), 0.5, 1.0);
        let chamber_bodies = || vec![(a0, wide_actor), (a1, blocker)];
        let target = Vec3::new(0.0, 0.0, 6.0);
        let tie_target = Vec3::new(0.0, 0.0, 5.0);
        let tie_blocker = body_at(Vec3::new(4.0, 0.0, 2.0), 4.0, 1.0);
        vec![
            passing_case(
                "chamber preferred inside",
                chamber_bodies(),
                target,
                Some(ChamberBounds {
                    min_xz: Vec2::new(-1.0, -1.0),
                    max_xz: Vec2::new(2.0, 6.0),
                }),
                AccessibleMode::All,
                true,
            ),
            passing_case(
                "chamber preferred outside falls back clamped",
                chamber_bodies(),
                target,
                Some(ChamberBounds {
                    min_xz: Vec2::new(0.0, -1.0),
                    max_xz: Vec2::new(2.0, 6.0),
                }),
                AccessibleMode::All,
                true,
            ),
            passing_case(
                "inaccessible preferred uses alternate",
                chamber_bodies(),
                target,
                None,
                AccessibleMode::PositiveX,
                true,
            ),
            passing_case(
                "inaccessible both flanks",
                chamber_bodies(),
                target,
                None,
                AccessibleMode::RejectsAll,
                false,
            ),
            passing_case(
                "nearest tie picks the lower entity",
                vec![
                    (a0, wide_actor),
                    (a1, body_at(Vec3::new(0.8, 0.0, 1.0), 0.5, 1.0)),
                    (a2, body_at(Vec3::new(-0.8, 0.0, 1.0), 0.5, 1.0)),
                ],
                target,
                None,
                AccessibleMode::All,
                true,
            ),
            // Exactly as far from the target as the actor: only the lower
            // entity yields, so the pair cannot keep diverting each other.
            passing_case(
                "equal target distance yields for the lower entity",
                vec![(a1, wide_actor), (a0, tie_blocker)],
                tie_target,
                None,
                AccessibleMode::All,
                true,
            ),
            passing_case(
                "equal target distance does not yield for the higher entity",
                vec![(a0, wide_actor), (a1, tie_blocker)],
                tie_target,
                None,
                AccessibleMode::All,
                false,
            ),
        ]
    }

    #[test]
    fn nearby_query_matches_full_scan_on_edge_cases() {
        let pool = entities(6);
        for (name, bodies, actor, target, bounds, mode, expect_some) in basic_passing_cases(&pool)
            .into_iter()
            .chain(chamber_and_tie_passing_cases(&pool))
        {
            assert_matches_oracle(name, &bodies, actor, target, bounds, mode, expect_some);
        }
    }

    fn lcg_unit(state: &mut u64) -> f32 {
        use az::CheckedAs as _;
        *state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let bits = (*state >> 40) & 0x00ff_ffff;
        let raw = u32::try_from(bits).expect("24-bit mask fits in u32");
        (f64::from(raw) / 16_777_216.0)
            .checked_as::<f32>()
            .expect("normalized value fits in f32")
    }

    fn lcg_range(state: &mut u64, min: f32, max: f32) -> f32 {
        min + lcg_unit(state) * (max - min)
    }

    #[test]
    fn nearby_query_matches_full_scan_across_random_crowds() {
        let pool = entities(13);
        let mut seed = 0x1169_1169_1169_1169_u64;
        for case in 0..600_u32 {
            let actor = body_at(
                Vec3::new(
                    lcg_range(&mut seed, -3.0, 3.0),
                    [0.0, 2.0][usize::try_from(case % 2).expect("small")],
                    lcg_range(&mut seed, -3.0, 3.0),
                ),
                lcg_range(&mut seed, 0.2, 0.9),
                lcg_range(&mut seed, 0.8, 1.6),
            );
            let mut bodies = vec![(pool[0], actor)];
            let blocker_count = usize::try_from(case % 13).expect("small");
            for (index, &entity) in pool[1..=blocker_count].iter().enumerate() {
                let half_width = if index % 7 == 3 {
                    lcg_range(&mut seed, 1.5, 3.5)
                } else {
                    lcg_range(&mut seed, 0.2, 0.9)
                };
                bodies.push((
                    entity,
                    body_at(
                        Vec3::new(
                            actor.position.x + lcg_range(&mut seed, -7.0, 7.0),
                            [
                                actor.bottom - 1.0,
                                actor.bottom,
                                actor.bottom + 1.0,
                                actor.bottom + 3.0,
                            ][usize::try_from((case + u32::try_from(index).expect("small")) % 4)
                                .expect("small")],
                            actor.position.z + lcg_range(&mut seed, -7.0, 7.0),
                        ),
                        half_width,
                        lcg_range(&mut seed, 0.8, 1.6),
                    ),
                ));
            }
            let target = actor.position
                + Vec3::new(
                    lcg_range(&mut seed, -1.0, 1.0),
                    0.0,
                    lcg_range(&mut seed, -1.0, 1.0),
                )
                .try_normalize()
                .expect("random direction is nonzero")
                    * lcg_range(&mut seed, 0.5, 8.0);
            let bounds = (case % 3 == 0).then(|| ChamberBounds {
                min_xz: Vec2::new(
                    actor.position.x + lcg_range(&mut seed, -2.0, 0.5),
                    actor.position.z + lcg_range(&mut seed, -2.0, 0.5),
                ),
                max_xz: Vec2::new(
                    actor.position.x + lcg_range(&mut seed, 0.5, 2.0),
                    actor.position.z + lcg_range(&mut seed, 0.5, 2.0),
                ),
            });
            let mode = match case % 4 {
                0 => AccessibleMode::All,
                1 => AccessibleMode::PositiveX,
                2 => AccessibleMode::NegativeX,
                _ => AccessibleMode::RejectsAll,
            };
            let expected = oracle_passing_waypoint(&bodies, pool[0], target, bounds, |point| {
                accessible(mode, point)
            });
            let actual = crowd_of(&bodies)
                .passing_waypoint(pool[0], target, bounds, |point| accessible(mode, point));
            assert_eq!(actual, expected, "random case {case}");
        }
    }

    #[cfg(feature = "workload-counters")]
    #[test]
    fn distant_bodies_do_not_add_pursuit_visits() {
        use crate::workload::{Counter, record, take};
        use strum::VariantArray as _;

        let pool = entities(600);
        let actor = body_at(Vec3::ZERO, 0.4, 1.0);
        let target = Vec3::new(0.0, 0.0, 10.0);
        let local = vec![
            (pool[0], actor),
            (pool[1], body_at(Vec3::new(0.0, 0.0, 1.0), 0.5, 1.0)),
            (pool[2], body_at(Vec3::new(1.5, 0.0, 0.5), 0.5, 1.0)),
            (pool[3], body_at(Vec3::new(-1.5, 0.0, -1.0), 0.5, 1.0)),
        ];
        let mut dense = local.clone();
        for (index, &entity) in pool[4..].iter().enumerate() {
            let i = f32::from(u8::try_from(index % 256).expect("small"));
            let row = f32::from(u16::try_from(index / 25).expect("small"));
            dense.push((
                entity,
                body_at(Vec3::new(80.0 + i * 3.0, 0.0, 80.0 + row * 3.0), 0.5, 1.0),
            ));
        }
        let visits = |bodies: &[(Entity, Body)]| {
            let crowd = crowd_of(bodies);
            record(true);
            let waypoint = crowd.passing_waypoint(pool[0], target, None, |_| true);
            record(false);
            let counts = take();
            let index = Counter::VARIANTS
                .iter()
                .position(|counter| *counter == Counter::PursuitCandidates)
                .expect("pursuit counter exists");
            (waypoint, counts[index])
        };

        let (local_waypoint, local_visits) = visits(&local);
        let (dense_waypoint, dense_visits) = visits(&dense);
        eprintln!(
            "pursuit blocker visits: local={local_visits} with {} distant={dense_visits}",
            dense.len() - local.len()
        );
        assert_eq!(dense_waypoint, local_waypoint, "choice unchanged");
        assert_eq!(
            dense_visits, local_visits,
            "distant bodies must not add visits"
        );
        assert!(
            local_visits > 0 && local_visits <= u64::try_from(local.len()).expect("small"),
            "visits stay within the local crowd"
        );
    }
}
