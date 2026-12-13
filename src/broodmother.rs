use crate::{
    content::{ContentId, EnemyDefinition},
    enemy::{self, ChamberBounds, EnemyClip, EnemyModel, MeleeProfile},
    loading::EnemyVisuals,
    world::Area,
    worm_nest::ORIGIN,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;

pub(crate) const ENCOUNTER_ID: ContentId = ContentId::new("worm_nest_broodmother");

pub(crate) const MODEL: EnemyModel = EnemyModel {
    path: "models/broodmother.glb",
    clips: [
        EnemyClip::new("BroodmotherIdle", 2.4),
        EnemyClip::new("BroodmotherSlam", 3.3),
        EnemyClip::new("BroodmotherDeath", 1.5),
    ],
    visual_offset: Vec3::ZERO,
    locomotion: Some(EnemyClip::new("BroodmotherShift", 1.2)),
    extra_clips: &[],
};
pub(crate) const GROUND_OFFSET: f32 = 1.45;
const SIGHT_TARGET_OFFSET: Vec3 = Vec3::new(0.0, 1.15, 0.0);
pub(crate) const ATTACK_ORIGIN: Vec3 = Vec3::new(0.0, 0.40, 2.10);
const WINDUP_EMISSIVE_BOOST: f32 = 2.8;
const CHAMBER_POST_RADIUS_M: f32 = 5.0;
const CHAMBER_SIGHT_RANGE_M: f32 = 17.0;
const CHAMBER_TURN_SPEED: f32 = 2.8;

const CHAMBER_MIN_LOCAL_XZ: Vec2 = Vec2::new(-27.0, -65.0);
const CHAMBER_MAX_LOCAL_XZ: Vec2 = Vec2::new(-5.0, -45.0);

#[derive(Component)]
#[require(crate::worm::WarmThroat)]
pub(crate) struct Broodmother;

/// Stable world-space sight target point on the Broodmother for chamber sightline checks (#401).
pub(crate) fn sight_target(transform: &Transform) -> Vec3 {
    transform.translation + SIGHT_TARGET_OFFSET
}

pub(crate) const fn chamber_bounds() -> ChamberBounds {
    ChamberBounds {
        min_xz: Vec2::new(
            ORIGIN.x + CHAMBER_MIN_LOCAL_XZ.x,
            ORIGIN.z + CHAMBER_MIN_LOCAL_XZ.y,
        ),
        max_xz: Vec2::new(
            ORIGIN.x + CHAMBER_MAX_LOCAL_XZ.x,
            ORIGIN.z + CHAMBER_MAX_LOCAL_XZ.y,
        ),
    }
}

pub(crate) fn spawn(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    home: Transform,
    area: Area,
    class: enemy::EncounterClass,
) -> Entity {
    let entity = enemy::spawn_ground_melee_with_profile(
        commands,
        Broodmother,
        visuals.get(&MODEL),
        home,
        area,
        class,
        definition.melee(GROUND_OFFSET),
        collider(),
        MeleeProfile {
            sight_range: CHAMBER_SIGHT_RANGE_M,
            leash_radius: CHAMBER_POST_RADIUS_M,
            attack_origin: ATTACK_ORIGIN,
            chamber: Some(chamber_bounds()),
            turn_speed: CHAMBER_TURN_SPEED,
        },
    );
    commands
        .entity(entity)
        .insert(crate::worm::WindupThroatFlare::new(WINDUP_EMISSIVE_BOOST));
    if let Some(regeneration) = definition.natural_regeneration() {
        commands.entity(entity).insert(regeneration);
    }
    entity
}

pub(crate) fn collider() -> Collider {
    Collider::compound(vec![
        (
            Vec3::new(0.0, -0.35, 1.55),
            Quat::IDENTITY,
            Collider::sphere(1.05),
        ),
        (
            Vec3::new(0.0, -0.25, 0.25),
            Quat::IDENTITY,
            Collider::sphere(1.15),
        ),
        (
            Vec3::new(0.0, -0.45, -1.15),
            Quat::IDENTITY,
            Collider::sphere(0.95),
        ),
        (
            Vec3::new(0.0, -0.75, -2.35),
            Quat::IDENTITY,
            Collider::sphere(0.68),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        combat::{ActorDefeated, Dead, Health, HealthRecovery, Hit},
        content::{EnemyArchetype, test_enemies},
        interaction::CorpseLoot,
        test_app::finish_app,
    };
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    /// One fixed tick. The test app configures `Time<Fixed>` to this step and
    /// advances virtual time by it per update, so each `App::update` below
    /// runs exactly one recovery tick regardless of Bevy's default timestep.
    const RECOVERY_STEP: Duration = Duration::from_micros(15_625);

    fn recovery_test_app() -> App {
        // The shared enemy test app, so the lethal phase also exercises the
        // real corpse-loot roll instead of only an empty loot component.
        let mut app = crate::enemy::tests::test_app_builder();
        app.insert_resource(Time::<Fixed>::from_duration(RECOVERY_STEP))
            .insert_resource(TimeUpdateStrategy::ManualDuration(RECOVERY_STEP));
        finish_app(&mut app, 0);
        app
    }

    fn ticks_for(duration: Duration) -> usize {
        usize::try_from(duration.as_micros() / RECOVERY_STEP.as_micros())
            .expect("tick count fits in usize")
    }

    fn advance(app: &mut App, ticks: usize) {
        for _ in 0..ticks {
            app.update();
        }
    }

    fn strike(app: &mut App, source: Entity, target: Entity, damage: u16) {
        app.world_mut().write_message(Hit {
            source,
            target,
            damage,
            contact: None,
        });
        app.update();
    }

    fn current_health(app: &App, entity: Entity) -> f64 {
        app.world()
            .get::<Health>(entity)
            .expect("target must have health")
            .current()
    }

    #[test]
    fn chamber_bounds_cover_wall_hugging_player_positions_and_exclude_reveal_throat() {
        let bounds = chamber_bounds();
        for inside_local in [
            Vec2::new(-26.7, -55.0),
            Vec2::new(-5.3, -55.0),
            Vec2::new(-16.0, -64.7),
            Vec2::new(-22.0, -45.3),
            Vec2::new(-10.0, -45.3),
        ] {
            let world_xz = ORIGIN.xz() + inside_local;
            assert!(
                bounds.contains(world_xz),
                "wall-hugging chamber point {inside_local} ({world_xz}) must stay inside bounds"
            );
        }
        for throat_local in [Vec2::new(-16.0, -44.9), Vec2::new(-16.0, -39.0)] {
            let world_xz = ORIGIN.xz() + throat_local;
            assert!(
                !bounds.contains(world_xz),
                "reveal throat point {throat_local} ({world_xz}) must sit outside chamber bounds"
            );
        }
    }

    #[test]
    fn broodmother_regenerates_after_the_post_hit_delay_and_stops_on_death() {
        let mut app = recovery_test_app();
        let attacker = app.world_mut().spawn(Health::new(100.0)).id();
        let definition = test_enemies()
            .get(EnemyArchetype::Broodmother.id())
            .expect("shipped broodmother definition");
        let visuals = EnemyVisuals::test_stub(&MODEL);
        let queen = {
            let world = app.world_mut();
            let mut commands = world.commands();
            let queen = spawn(
                &mut commands,
                &visuals,
                definition,
                Transform::default(),
                Area::WormNest,
                enemy::EncounterClass::Consequential,
            );
            world.flush();
            queen
        };
        let (delay, rate, maximum) = {
            let world = app.world();
            let recovery = world
                .get::<HealthRecovery>(queen)
                .expect("the living broodmother carries natural regeneration");
            let maximum = world
                .get::<Health>(queen)
                .expect("the broodmother has health")
                .maximum();
            (recovery.delay(), recovery.rate(), maximum)
        };
        // The delay must outlast one full jaw-slam cycle (windup plus the
        // grounded recovery pause) so engaged dodge-and-retaliate play
        // still makes lasting progress.
        let bite = definition.melee(GROUND_OFFSET).bite;
        let slam_cycle = Duration::try_from_secs_f32(bite.windup + bite.recovery)
            .expect("catalog bite timings are positive and finite");
        assert!(
            delay > slam_cycle,
            "regeneration delay {delay:?} must exceed one slam cycle {slam_cycle:?}"
        );
        let delay_ticks = ticks_for(delay);
        let margin = 4;

        strike(&mut app, attacker, queen, 10);
        let wounded = maximum - 10.0;
        assert_eq!(current_health(&app, queen), wounded);
        // No health returns during the post-hit delay.
        advance(&mut app, delay_ticks / 2);
        assert_eq!(current_health(&app, queen), wounded);

        // A hit during the delay restarts the full delay.
        strike(&mut app, attacker, queen, 10);
        let wounded_again = wounded - 10.0;
        assert_eq!(current_health(&app, queen), wounded_again);
        advance(&mut app, delay_ticks - margin);
        assert_eq!(current_health(&app, queen), wounded_again);

        // Once the delay expires she heals gradually, without passing max.
        advance(&mut app, ticks_for(Duration::from_secs(2)) + margin);
        let healing = current_health(&app, queen);
        assert!(
            healing > wounded_again + 1.0,
            "broodmother should regain health after the delay, got {healing} from {wounded_again}"
        );
        assert!(healing <= maximum);

        // A hit during active healing restarts the full delay again.
        strike(&mut app, attacker, queen, 10);
        let interrupted = current_health(&app, queen);
        assert!(
            interrupted < healing - 5.0,
            "a damaging hit should outweigh one tick of healing, got {interrupted} from {healing}"
        );
        advance(&mut app, delay_ticks - margin);
        assert_eq!(current_health(&app, queen), interrupted);

        // Left alone long enough, recovery caps at maximum health.
        let missing_seconds = (maximum - interrupted) / rate;
        let missing = Duration::try_from_secs_f64(missing_seconds)
            .expect("missing health divided by a positive rate is finite");
        advance(
            &mut app,
            delay_ticks + ticks_for(missing) + ticks_for(Duration::from_secs(1)),
        );
        assert_eq!(current_health(&app, queen), maximum);

        // Lethal damage defeats her once; recovery never revives her.
        let mut defeated = app
            .world()
            .resource::<Messages<ActorDefeated>>()
            .get_cursor_current();
        strike(&mut app, attacker, queen, u16::MAX);
        assert_eq!(current_health(&app, queen), 0.0);
        assert!(app.world().get::<Dead>(queen).is_some());
        assert_eq!(
            defeated
                .read(app.world().resource::<Messages<ActorDefeated>>())
                .filter(|defeat| defeat.0 == queen)
                .count(),
            1,
            "lethal damage must emit exactly one defeat"
        );
        // The lethal defeat rolls her corpse loot exactly once (through the
        // real enemy loot system); recovery afterwards must not touch it.
        let loot_after_death = app
            .world()
            .get::<CorpseLoot>(queen)
            .expect("corpse loot data")
            .stacks
            .clone();
        assert!(
            !loot_after_death.is_empty(),
            "the lethal defeat must roll the broodmother's corpse loot"
        );
        let mut later_defeats = app
            .world()
            .resource::<Messages<ActorDefeated>>()
            .get_cursor_current();
        advance(&mut app, delay_ticks);
        strike(&mut app, attacker, queen, u16::MAX);
        advance(&mut app, delay_ticks / 2);
        assert_eq!(current_health(&app, queen), 0.0);
        assert!(app.world().get::<Dead>(queen).is_some());
        assert_eq!(
            later_defeats
                .read(app.world().resource::<Messages<ActorDefeated>>())
                .filter(|defeat| defeat.0 == queen)
                .count(),
            0,
            "recovery must not defeat (or revive) the broodmother twice"
        );
        assert_eq!(
            app.world()
                .get::<CorpseLoot>(queen)
                .expect("corpse loot data")
                .stacks,
            loot_after_death,
            "recovery must not recreate loot for a defeated broodmother"
        );
    }

    #[test]
    fn ordinary_worm_keeps_no_natural_regeneration() {
        let mut app = recovery_test_app();
        let definition = test_enemies()
            .get(EnemyArchetype::Worm.id())
            .expect("shipped worm definition");
        let visuals = EnemyVisuals::test_stub(&crate::worm::MODEL);
        let worm = {
            let world = app.world_mut();
            let mut commands = world.commands();
            let worm = crate::worm::spawn(
                &mut commands,
                &visuals,
                definition,
                Transform::default(),
                Area::Surface,
                enemy::EncounterClass::Disposable,
            );
            world.flush();
            worm
        };
        assert!(
            app.world().get::<HealthRecovery>(worm).is_none(),
            "only the broodmother gains natural regeneration"
        );
    }
}
