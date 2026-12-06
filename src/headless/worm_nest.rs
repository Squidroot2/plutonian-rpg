use super::*;
use crate::{
    camera::Orbit,
    content::ContentId,
    dialogue::{Dialogue, DialogueCatalog},
    enemy::{MeleePhase, MeleePursuit},
    equipment::EquipmentSlot,
    experience::test_support::earned,
    interaction::{CorpseLoot, InteractionTarget, Nearby, pointer_click},
    loading::LoadStatus,
    player::{DODGE_KEY, Dodge, PLAYER_GROUND_OFFSET, Pace, in_recovery_bounds},
    save::{RenewArea, RespawnClock},
    ui::{RegionText, loot_ui::LootAction},
    weapon::{WeaponAttack, WeaponStance},
    worm::{Worm, WormMouth},
    worm_nest::{
        APPROACH_BEND_MID_LOCAL, APPROACH_CORNER_LOCAL, BROODMOTHER_ANCHOR_LOCAL,
        BROODMOTHER_SIGHT_TARGET_LOCAL, BURROW_OBSTRUCTED, DESCENT_BURROW_NAME,
        EAST_SIDE_POCKET_LOCAL, GALLERY_CENTER_LOCAL, INTERIOR_EXIT_LOCAL, INTERIOR_LANDING_LOCAL,
        ORIGIN, REVEAL_POINT_LOCAL, SURFACE_ENTRANCE, SURFACE_RETURN_LEDGE,
        VAULTED_CAVERN_CENTER_LOCAL, VAULTED_CAVERN_CLEAR_MAX_LOCAL,
        VAULTED_CAVERN_CLEAR_MIN_LOCAL, WEST_ALCOVE_LOCAL, WormNestEntranceGate,
    },
};
use bevy::ecs::system::RunSystemOnce;

const PLAYER_EYE_HEIGHT_M: f32 = 1.55;
const GROUND_TOLERANCE_M: f32 = 0.05;
const VAULTED_MIN_CEILING_M: f32 = 7.2;

#[test]
fn worm_nest_interior_collision_route_and_sightline_reveal() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Loading);
    step_until(&mut app, 20_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Playing
    });
    assert!(
        app.world()
            .resource::<LoadStatus>()
            .worm_nest_interior_collision_ready,
        "worm nest interior collision must be ready before Playing"
    );
    let world = app.world_mut();
    assert!(
        !world
            .query::<&DungeonTarget>()
            .iter(world)
            .any(|target| *target == DungeonTarget::WormNestEntrance),
        "surface Worm Nest entrance must stay unpublished in normal runs until #401"
    );
    assert!(
        world
            .query::<&DungeonTarget>()
            .iter(world)
            .any(|target| *target == DungeonTarget::WormNestExit),
        "interior Worm Nest return target must be ready for headless and #401 use"
    );

    app.world_mut()
        .run_system_once(assert_surface_burrow_and_ledge)
        .expect("surface descent burrow check must run");
    app.world_mut()
        .run_system_once(assert_interior_route_and_clearances)
        .expect("interior route and clearance check must run");
    app.world_mut()
        .run_system_once(assert_broodmother_sightline_reveal)
        .expect("broodmother sightline reveal check must run");
}

#[test]
fn worm_nest_transfer_cycle_rejections_and_fall_recovery() {
    let mut app = game();
    step_until(&mut app, 10_000, |world| {
        *world.resource::<State<GameState>>().get() == GameState::Title
    });
    app.world_mut().resource_mut::<WormNestEntranceGate>().0 = true;
    load_session(&mut app);

    assert_surface_pin_and_rejections(&mut app);
    assert_descend_cycle_and_reset(&mut app);
    assert_interior_rejections_and_return(&mut app);
    assert_reentry_failed_probe_and_fall_recovery(&mut app);
}

fn hud_region_label(app: &mut App) -> String {
    let world = app.world_mut();
    world
        .query_filtered::<&Text, With<RegionText>>()
        .single(world)
        .expect("HUD region label")
        .0
        .clone()
}

fn assert_surface_pin_and_rejections(app: &mut App) {
    let worm_nest_id = ContentId::new("worm_nest");
    let before_xp = earned(
        app.world().actor_data::<Experience>(),
        app.world().actor_data::<CharacterProgress>(),
    );
    let pin_xp = app
        .world()
        .resource::<Locations>()
        .locations
        .iter()
        .find(|location| location.id == worm_nest_id)
        .map(|location| {
            assert_eq!(location.area, Area::Surface);
            location.xp
        })
        .expect("shipped worm_nest location");

    super::outpost::place_player(app, SURFACE_RETURN_LEDGE + Vec3::Y * PLAYER_GROUND_OFFSET);
    assert!(
        app.world()
            .actor_data::<crate::experience::DiscoveredLocations>()
            .0
            .contains(&worm_nest_id),
        "surface cove ledge must still discover the surface worm_nest pin"
    );
    assert!(
        earned(
            app.world().actor_data::<Experience>(),
            app.world().actor_data::<CharacterProgress>(),
        ) >= before_xp + u64::from(pin_xp)
    );
    assert_eq!(hud_region_label(app), "WORM NEST");
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::WormNestEntrance))
    );

    // Out of range must not expose the entrance or transfer on Interact.
    super::outpost::place_player(
        app,
        SURFACE_RETURN_LEDGE + Vec3::new(4.5, PLAYER_GROUND_OFFSET, 0.0),
    );
    assert_ne!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::WormNestEntrance))
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);

    // LOS obstruction between return ledge and entrance must block interaction.
    super::outpost::place_player(app, SURFACE_RETURN_LEDGE + Vec3::Y * PLAYER_GROUND_OFFSET);
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(0.3, 3.0, 4.0),
            Transform::from_xyz(-58.35, 0.8, -65.5),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    assert_ne!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::WormNestEntrance))
    );
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);
    app.world_mut().despawn(wall);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::WormNestEntrance))
    );

    // Wrong-area return trigger must fail while on the Surface.
    app.world_mut()
        .trigger(UseDungeonTarget(DungeonTarget::WormNestExit));
    app.update();
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);
}

fn assert_descend_cycle_and_reset(app: &mut App) {
    use bevy::input::ButtonState;

    let mut renewals = app
        .world()
        .resource::<Messages<RenewArea>>()
        .get_cursor_current();
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    app.update();
    tap_key(app, DODGE_KEY, "");
    assert!(app.world().actor_data::<Dodge>().active());

    tap_key(app, KeyCode::KeyE, "e");
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    app.update();

    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, Area::WormNest);
    assert!(!world.actor_data::<Dodge>().active());
    assert_eq!(world.actor_data::<Player>().velocity, Vec3::ZERO);
    assert_eq!(world.actor_data::<Player>().pace, Pace::Walk);
    assert_eq!(world.resource::<Orbit>().yaw, 0.0);
    assert_eq!(
        world.resource::<Orbit>().pitch,
        crate::dungeon::LANDING_CAMERA_PITCH
    );
    assert_eq!(world.resource::<RespawnClock>().day(), 0);
    assert_eq!(
        renewals
            .read(world.resource::<Messages<RenewArea>>())
            .count(),
        0
    );
    let journal = world.resource::<QuestJournal>();
    assert!(!journal.has_occurred(QuestAction::EnteredRelay));
    assert!(!journal.has_occurred(QuestAction::ReportedArchiveHushcap));
    assert!(!journal.has_occurred(QuestAction::InspectedSealedHatch));

    step_until(app, 60, |world| world.actor_data::<Player>().grounded);
    app.update();
    let landing = app.world().actor_data::<Transform>().translation;
    let expected = ORIGIN + INTERIOR_LANDING_LOCAL;
    assert!(
        landing.xz().distance(expected.xz()) < 0.15,
        "descend landing {landing} must match interior landing {expected}"
    );
    assert!((landing.y - (expected.y + PLAYER_GROUND_OFFSET)).abs() < 0.15);
    assert_eq!(hud_region_label(app), "THE WORM NEST");
}

fn assert_interior_rejections_and_return(app: &mut App) {
    // Out of range at interior landing (distance 4.5 m from return shaft).
    assert_eq!(app.world().resource::<Nearby>().0, None);
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(app.world().actor_data::<Player>().area, Area::WormNest);

    // Wrong-area entrance trigger must fail while inside Area::WormNest.
    app.world_mut()
        .trigger(UseDungeonTarget(DungeonTarget::WormNestEntrance));
    app.update();
    assert_eq!(app.world().actor_data::<Player>().area, Area::WormNest);

    let approach = ORIGIN + INTERIOR_EXIT_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.8);
    super::outpost::place_player(app, approach);
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::WormNestExit))
    );

    // Obstructed return target blocks interaction without changing area.
    let wall = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 3.0, 0.3),
            Transform::from_translation(ORIGIN + INTERIOR_EXIT_LOCAL + Vec3::new(0.0, 0.8, -0.9)),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(app.world().resource::<Nearby>().0, None);
    tap_key(app, KeyCode::KeyE, "e");
    assert_eq!(app.world().actor_data::<Player>().area, Area::WormNest);
    app.world_mut().despawn(wall);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::WormNestExit))
    );

    // Start a weapon attack and cancel it cleanly during return transfer.
    let mut equipment = Equipment::default();
    equipment.slots.insert(
        EquipmentSlot::MainHand,
        ItemKind::parse("survey_pike").expect("survey pike item"),
    );
    app.world_mut()
        .set_player_data((equipment, WeaponStance::Drawn));
    app.update();
    super::trigger_mouse_click(app, MouseButton::Left);
    assert!(app.world().actor_data::<WeaponAttack>().active());

    let mut renewals = app
        .world()
        .resource::<Messages<RenewArea>>()
        .get_cursor_current();
    tap_key(app, KeyCode::KeyE, "e");

    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, Area::Surface);
    assert!(!world.actor_data::<WeaponAttack>().active());
    assert!(
        (world.resource::<Orbit>().yaw - (-std::f32::consts::FRAC_PI_2)).abs() < 0.001,
        "return must turn the camera east across the shelf"
    );
    assert_eq!(
        world.resource::<Orbit>().pitch,
        crate::dungeon::LANDING_CAMERA_PITCH
    );
    assert_eq!(world.resource::<RespawnClock>().day(), 0);
    assert_eq!(
        renewals
            .read(world.resource::<Messages<RenewArea>>())
            .count(),
        0
    );
    assert!(
        !world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::ReportedArchiveHushcap)
    );

    step_until(app, 60, |world| world.actor_data::<Player>().grounded);
    app.update();
    let landing = app.world().actor_data::<Transform>().translation;
    assert!(
        landing.xz().distance(SURFACE_RETURN_LEDGE.xz()) < 0.15,
        "return landing {landing} must sit on surface return ledge {SURFACE_RETURN_LEDGE}"
    );
    assert_eq!(hud_region_label(app), "WORM NEST");
}

fn assert_reentry_failed_probe_and_fall_recovery(app: &mut App) {
    // Reenter via KeyE and verify second interior landing is also stable.
    assert_eq!(
        app.world().resource::<Nearby>().0.map(|(_, target)| target),
        Some(InteractionTarget::Dungeon(DungeonTarget::WormNestEntrance))
    );
    tap_key(app, KeyCode::KeyE, "e");
    step_until(app, 60, |world| world.actor_data::<Player>().grounded);
    assert_eq!(app.world().actor_data::<Player>().area, Area::WormNest);
    assert!(
        app.world()
            .actor_data::<Transform>()
            .translation
            .xz()
            .distance((ORIGIN + INTERIOR_LANDING_LOCAL).xz())
            < 0.15
    );

    // Return to surface before removing interior floor collision.
    super::outpost::place_player(
        app,
        ORIGIN + INTERIOR_EXIT_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, -1.8),
    );
    tap_key(app, KeyCode::KeyE, "e");
    step_until(app, 60, |world| world.actor_data::<Player>().grounded);
    assert_eq!(app.world().actor_data::<Player>().area, Area::Surface);

    // Failed ground probe keeps the player at the surface ledge with BURROW_OBSTRUCTED feedback.
    let collision_root = {
        let world = app.world_mut();
        world
            .query::<(Entity, &Name)>()
            .iter(world)
            .find(|(_, name)| name.as_str() == "Worm Nest interior collision")
            .expect("interior collision root")
            .0
    };
    app.world_mut().despawn(collision_root);
    for _ in 0..3 {
        app.update();
    }
    let before = app.world().actor_data::<Transform>().translation;
    tap_key(app, KeyCode::KeyE, "e");
    let world = app.world();
    assert_eq!(world.actor_data::<Player>().area, Area::Surface);
    let after = world.actor_data::<Transform>().translation;
    assert!(
        after.distance(before) < 0.02,
        "failed ground probe must leave player near source {before}, got {after}"
    );
    assert_eq!(
        world.resource::<Dialogue>().text(),
        Some(
            world
                .resource::<DialogueCatalog>()
                .notice_text(BURROW_OBSTRUCTED)
        )
    );
    tap_key(app, KeyCode::KeyE, "e");

    // Ordinary interior route coordinates remain within Outpost fall recovery bounds.
    for local in [
        INTERIOR_LANDING_LOCAL,
        GALLERY_CENTER_LOCAL,
        VAULTED_CAVERN_CENTER_LOCAL,
        APPROACH_CORNER_LOCAL,
        REVEAL_POINT_LOCAL,
        BROODMOTHER_ANCHOR_LOCAL,
    ] {
        assert!(
            in_recovery_bounds(WorldLayout::Outpost, ORIGIN + local + Vec3::Y),
            "interior point {local} must sit inside Outpost recovery bounds"
        );
    }

    // Fall recovery returns to Outpost.start() without rolling back quest or encounter progress.
    app.world_mut()
        .resource_mut::<QuestJournal>()
        .record(QuestAction::TalkedToNemi);
    let worm = super::encounter(
        app.world_mut(),
        EncounterId::Added(ContentId::new("near_trail_worm")),
    );
    app.world_mut().entity_mut(worm).insert(Dead);
    app.world_mut().actor_data_mut::<Player>().area = Area::WormNest;
    app.world_mut().actor_data_mut::<Transform>().translation.y = -20.0;
    step_until(app, 60, |world| {
        let player = world.actor_data::<Player>();
        player.area == Area::Surface && player.grounded
    });
    let world = app.world();
    assert!(
        world
            .actor_data::<Transform>()
            .translation
            .xz()
            .distance(WorldLayout::Outpost.start().xz())
            < 0.1
    );
    assert!(
        world
            .actor_data::<crate::experience::DiscoveredLocations>()
            .0
            .contains(&ContentId::new("worm_nest"))
    );
    assert!(
        world
            .resource::<QuestJournal>()
            .has_occurred(QuestAction::TalkedToNemi)
    );
    assert!(world.get::<Dead>(worm).is_some());
}

#[test]
fn centiworm_ambush_combat_death_fade_loot_and_renewal() {
    let mut app = playing_game();
    assert_centiworms_spawn_grounded_and_route_clear(&mut app);

    let centiworm = app
        .world()
        .resource::<crate::content::Enemies>()
        .get(crate::content::EnemyArchetype::Centiworm.id())
        .expect("shipped centiworm catalog definition")
        .melee(crate::centiworm::GROUND_OFFSET);
    let west_id = EncounterId::Added(ContentId::new("worm_nest_west_alcove_centiworm"));
    let west = super::encounter(app.world_mut(), west_id);
    let home = app
        .world()
        .get::<Transform>(west)
        .expect("west centiworm home")
        .translation;
    assert_centiworm_pursuit_hit_miss_and_return(&mut app, west, &centiworm);
    assert_centiworm_death_fade_loot_and_renewal(&mut app, west_id, west, home, &centiworm);
}

fn assert_centiworms_spawn_grounded_and_route_clear(app: &mut App) {
    let placements = [
        "worm_nest_west_alcove_centiworm",
        "worm_nest_east_pocket_centiworm",
        "worm_nest_bend_centiworm",
    ];
    for id in placements {
        let entity = super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id)));
        let world = app.world();
        assert!(world.get::<crate::centiworm::Centiworm>(entity).is_some());
        assert!(world.get::<Worm>(entity).is_none());
        assert!(world.get::<Collider>(entity).is_some());
        assert!(world.get::<WormMouth>(entity).is_some());
        let y = world
            .get::<Transform>(entity)
            .expect("centiworm transform")
            .translation
            .y;
        assert!(
            (y - (ORIGIN.y + crate::centiworm::GROUND_OFFSET)).abs() < 0.1,
            "centiworm {id} at y={y} must rest cleanly on the Worm Nest floor"
        );
    }

    let centiworm_body = crate::centiworm::collider();
    let step_y = Vec3::Y * crate::centiworm::GROUND_OFFSET;
    let route = [
        (
            "west alcove -> gallery",
            WEST_ALCOVE_LOCAL,
            Vec3::new(0.0, 0.0, -16.0),
        ),
        (
            "gallery -> east side pocket",
            Vec3::new(0.0, 0.0, -20.0),
            EAST_SIDE_POCKET_LOCAL,
        ),
        (
            "gallery -> vaulted cavern",
            Vec3::new(0.0, 0.0, -16.0),
            VAULTED_CAVERN_CENTER_LOCAL,
        ),
        (
            "vaulted cavern -> approach bend",
            VAULTED_CAVERN_CENTER_LOCAL,
            APPROACH_BEND_MID_LOCAL,
        ),
        (
            "approach bend -> corner",
            APPROACH_BEND_MID_LOCAL,
            APPROACH_CORNER_LOCAL,
        ),
    ];
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  actors: Query<
                Entity,
                Or<(
                    With<crate::enemy::Enemy>,
                    With<Player>,
                    With<crate::nemi::Nemi>,
                )>,
            >| {
                let filter = static_filter_query(&actors);
                assert!(
                    spatial
                        .cast_shape(
                            &centiworm_body,
                            ORIGIN + WEST_ALCOVE_LOCAL + step_y,
                            Quat::IDENTITY,
                            Dir3::NEG_X,
                            &ShapeCastConfig::from_max_distance(4.0),
                            &filter,
                        )
                        .is_some(),
                    "compound centiworm collider positive control must hit the west alcove wall"
                );
                for (name, from, to) in route {
                    assert_capsule_segment(
                        &spatial,
                        &filter,
                        &centiworm_body,
                        ORIGIN + from + step_y,
                        ORIGIN + to + step_y,
                        name,
                    );
                }
            },
        )
        .expect("centiworm route clearance probe must run");
}

fn assert_centiworm_pursuit_hit_miss_and_return(
    app: &mut App,
    west: Entity,
    centiworm: &crate::enemy::GroundMelee,
) {
    use bevy::input::ButtonState;

    let throat_material = app
        .world()
        .get::<WormMouth>(west)
        .expect("west centiworm mouth material")
        .material
        .clone();
    let baseline_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("baseline throat material")
        .emissive;
    let home = app
        .world()
        .get::<Transform>(west)
        .expect("west centiworm home")
        .translation;
    app.world_mut().actor_data_mut::<Player>().area = Area::WormNest;
    super::outpost::place_player(app, ORIGIN + Vec3::new(-0.5, PLAYER_GROUND_OFFSET, -16.0));
    app.world_mut().resource_mut::<Orbit>().yaw = 0.0;

    step_until(app, 200, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Pursuing | MeleePhase::Windup(_))
        )
    });
    step_until(app, 200, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });

    // Windup brightens the Centiworm's throat glow before strike contact.
    let before_hit = app.world().actor_data::<Health>().current();
    for _ in 0..2 {
        app.update();
    }
    let windup_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("windup throat material")
        .emissive;
    assert!(
        windup_emissive.red > baseline_emissive.red,
        "windup must brighten the Centiworm throat glow: baseline={baseline_emissive:?}, windup={windup_emissive:?}"
    );

    // Standing inside bite range lands the cataloged bite damage and resets throat brightness.
    step_until(app, 60, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    let recovery_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("recovery throat material")
        .emissive;
    assert_eq!(recovery_emissive, baseline_emissive);
    assert!(
        (before_hit
            - app.world().actor_data::<Health>().current()
            - f64::from(centiworm.bite.damage))
        .abs()
            < 0.001
    );

    // Dodging out of range during windup misses cleanly.
    step_until(app, 120, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    let after_first = app.world().actor_data::<Health>().current();
    // Retreat north along the gallery (+Z) so east-pocket flankers stay out of sight.
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    app.update();
    tap_key(app, DODGE_KEY, "");
    step_until(app, 60, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    app.update();
    assert_eq!(app.world().actor_data::<Health>().current(), after_first);

    // A blocking collider interposed during windup also prevents contact.
    step_until(app, 150, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    let player_pos = app.world().actor_data::<Transform>().translation;
    let worm_pos = app
        .world()
        .get::<Transform>(west)
        .expect("worm pose")
        .translation;
    let delta_xz = (player_pos - worm_pos).with_y(0.0);
    let wall_rotation =
        Dir3::new(delta_xz).map_or(Quat::IDENTITY, |dir| Quat::from_rotation_arc(Vec3::Z, *dir));
    let midpoint = (player_pos + worm_pos) * 0.5;
    let barrier = app
        .world_mut()
        .spawn((
            RigidBody::Static,
            Collider::cuboid(3.0, 2.5, 0.2),
            Transform::from_translation(midpoint.with_y(ORIGIN.y + 1.0))
                .with_rotation(wall_rotation),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    step_until(app, 60, |world| {
        matches!(
            world.get::<MeleePursuit>(west).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    assert_eq!(app.world().actor_data::<Health>().current(), after_first);
    app.world_mut().despawn(barrier);
    app.update();

    // Disengaging beyond leash returns the Centiworm home to Waiting.
    super::outpost::place_player(
        app,
        ORIGIN + INTERIOR_LANDING_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    step_until(app, 300, |world| {
        world.get::<MeleePursuit>(west).map(|p| p.phase) == Some(MeleePhase::Waiting)
    });
    let settled = app
        .world()
        .get::<Transform>(west)
        .expect("returned centiworm pose")
        .translation;
    assert!(settled.xz().distance(home.xz()) < 0.35);
}

fn assert_centiworm_death_fade_loot_and_renewal(
    app: &mut App,
    west_id: EncounterId,
    west: Entity,
    home: Vec3,
    centiworm: &crate::enemy::GroundMelee,
) {
    let throat_material = app
        .world()
        .get::<WormMouth>(west)
        .expect("centiworm warm throat bound")
        .material
        .clone();
    let attacker = app.world().player_entity();
    app.world_mut().write_message(Hit {
        source: attacker,
        target: west,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(west).is_some());

    let world = app.world();
    assert!(world.get::<Collider>(west).is_none());
    let stacks = &world
        .get::<CorpseLoot>(west)
        .expect("centiworm corpse loot")
        .stacks;
    assert!(
        !centiworm.body.loot.is_empty()
            && stacks
                .iter()
                .any(|stack| stack.item == ItemKind::CentiwormChitin),
        "centiworm must drop cataloged centiworm_chitin loot"
    );
    assert_eq!(stacks.len(), centiworm.body.loot.len());
    for (stack, expected) in stacks.iter().zip(&centiworm.body.loot) {
        assert_eq!(stack.item, expected.item);
        assert!((expected.min..=expected.max).contains(&stack.quantity));
    }
    assert_eq!(
        world.resource::<RespawnClock>().last_kill(Area::WormNest),
        Some(0)
    );

    step_until(app, 120, |world| world.get::<WormMouth>(west).is_none());
    let faded = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("faded throat material");
    assert_eq!(faded.emissive, LinearRgba::BLACK);

    // Move back to the surface bed to trigger due sleep renewal for Area::WormNest.
    app.world_mut()
        .actor_data_mut::<crate::player::PlayerName>()
        .0 = "Worm Nest Test".into();
    app.world_mut().actor_data_mut::<Player>().area = Area::Surface;
    super::outpost::place_player(app, WorldLayout::Outpost.start());
    for _ in 0..crate::save::RESPAWN_DAYS {
        let bed = app
            .world_mut()
            .query_filtered::<Entity, With<Bed>>()
            .single(app.world())
            .expect("outpost bed");
        app.world_mut().write_message(SaveAtBed(bed));
        app.update();
    }
    step_until(app, 60, |world| {
        world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .any(|(entity, id)| {
                *id == west_id
                    && entity != west
                    && world.get::<WormMouth>(entity).is_some()
                    && world
                        .get::<crate::enemy::RenewedEncounter>(entity)
                        .is_none()
            })
    });
    let renewed = super::encounter(app.world_mut(), west_id);
    assert_ne!(renewed, west);
    let world = app.world();
    assert!(world.get::<Dead>(renewed).is_none());
    assert!(world.get::<Collider>(renewed).is_some());
    assert!(world.get::<WormMouth>(renewed).is_some());
    let renewed_pos = world
        .get::<Transform>(renewed)
        .expect("renewed centiworm transform")
        .translation;
    assert!(renewed_pos.xz().distance(home.xz()) < 0.35);
    assert!((renewed_pos.y - (ORIGIN.y + crate::centiworm::GROUND_OFFSET)).abs() < 0.1);
    assert_eq!(
        world
            .get::<Health>(renewed)
            .expect("renewed centiworm health")
            .current(),
        f64::from(centiworm.body.health)
    );
}

#[test]
fn broodmother_single_chamber_combat_drones_consequential_save_and_renewal() {
    let mut app = playing_game();
    let broodmother_def = app
        .world()
        .resource::<crate::content::Enemies>()
        .get(crate::content::EnemyArchetype::Broodmother.id())
        .expect("shipped broodmother catalog definition")
        .melee(crate::broodmother::GROUND_OFFSET);
    let broodmother_id = EncounterId::Added(crate::broodmother::ENCOUNTER_ID);
    let broodmother = super::encounter(app.world_mut(), broodmother_id);
    let drones = [
        "worm_nest_brood_west_drone",
        "worm_nest_brood_east_drone",
        "worm_nest_brood_south_drone",
    ]
    .map(|id| super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id))));

    assert_broodmother_and_drones_spawn_grounded(&mut app, broodmother, &drones);
    assert_broodmother_chamber_combat(&mut app, broodmother, &broodmother_def);
    assert_broodmother_disengage_and_surface_reset(&mut app, broodmother);
    assert_broodmother_defeat_loot_drones_renewal_and_checkpoint_reload(
        &mut app,
        broodmother_id,
        broodmother,
        &drones,
        &broodmother_def,
    );
}

fn assert_broodmother_and_drones_spawn_grounded(
    app: &mut App,
    broodmother: Entity,
    drones: &[Entity; 3],
) {
    let world = app.world();
    assert!(
        world
            .get::<crate::broodmother::Broodmother>(broodmother)
            .is_some()
    );
    assert_eq!(
        world.get::<crate::enemy::EncounterClass>(broodmother),
        Some(&crate::enemy::EncounterClass::Consequential)
    );
    assert!(world.get::<Collider>(broodmother).is_some());
    assert!(world.get::<WormMouth>(broodmother).is_some());
    let queen_pose = *world
        .get::<Transform>(broodmother)
        .expect("broodmother transform");
    assert!(
        (queen_pose.translation.y - (ORIGIN.y + crate::broodmother::GROUND_OFFSET)).abs() < 0.1
    );
    assert!(
        crate::broodmother::sight_target(&queen_pose)
            .distance(ORIGIN + BROODMOTHER_SIGHT_TARGET_LOCAL)
            < 0.1
    );

    let vestibule = [
        "worm_nest_vestibule_west_worm",
        "worm_nest_vestibule_east_worm",
    ]
    .map(|id| super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id))));
    for &entity in drones.iter().chain(vestibule.iter()) {
        let world = app.world();
        assert!(world.get::<Worm>(entity).is_some());
        assert_eq!(
            world.get::<crate::enemy::EncounterClass>(entity),
            Some(&crate::enemy::EncounterClass::Disposable)
        );
        let y = world
            .get::<Transform>(entity)
            .expect("drone worm transform")
            .translation
            .y;
        assert!((y - (ORIGIN.y + crate::worm::GROUND_OFFSET)).abs() < 0.1);
    }

    let spawned = [
        (broodmother, crate::broodmother::GROUND_OFFSET),
        (drones[0], crate::worm::GROUND_OFFSET),
        (drones[1], crate::worm::GROUND_OFFSET),
        (drones[2], crate::worm::GROUND_OFFSET),
        (vestibule[0], crate::worm::GROUND_OFFSET),
        (vestibule[1], crate::worm::GROUND_OFFSET),
    ];
    let sight_point = crate::broodmother::sight_target(&queen_pose);
    app.world_mut()
        .run_system_once(
            move |spatial: SpatialQuery,
                  bodies: Query<(&Transform, &Collider)>,
                  actors: Query<
                Entity,
                Or<(
                    With<crate::enemy::Enemy>,
                    With<Player>,
                    With<crate::nemi::Nemi>,
                )>,
            >| {
                let filter = static_filter_query(&actors);
                for (entity, expected_offset) in spawned {
                    let (pose, body) = bodies.get(entity).expect("spawned encounter body");
                    let origin = pose.translation + Vec3::Y;
                    let support = spatial
                        .cast_ray(origin, Dir3::NEG_Y, 3.0, true, &filter)
                        .expect("encounter must rest on walkable floor");
                    let offset = support.distance - 1.0;
                    assert!(
                        (offset - expected_offset).abs() < GROUND_TOLERANCE_M,
                        "encounter at {:?} ground offset {offset} must match {expected_offset}",
                        pose.translation
                    );
                    let obstacles = spatial.shape_intersections(
                        body,
                        pose.translation,
                        pose.rotation,
                        &SpatialQueryFilter::from_excluded_entities([entity, support.entity]),
                    );
                    assert!(
                        obstacles.is_empty(),
                        "encounter overlaps collider at {:?}: {obstacles:?}",
                        pose.translation
                    );
                }
                let occluded = ORIGIN + APPROACH_BEND_MID_LOCAL + Vec3::Y * PLAYER_EYE_HEIGHT_M;
                let occluded_dir = Dir3::new(sight_point - occluded).expect("nonzero occluded ray");
                assert!(
                    spatial
                        .cast_ray(
                            occluded,
                            occluded_dir,
                            (sight_point - occluded).length(),
                            true,
                            &filter,
                        )
                        .is_some(),
                    "broodmother sight_target must remain occluded from the bend"
                );
                let visible = ORIGIN + REVEAL_POINT_LOCAL + Vec3::Y * PLAYER_EYE_HEIGHT_M;
                let visible_dir = Dir3::new(sight_point - visible).expect("nonzero reveal ray");
                assert!(
                    spatial
                        .cast_ray(
                            visible,
                            visible_dir,
                            (sight_point - visible).length(),
                            true,
                            &filter,
                        )
                        .is_none(),
                    "broodmother sight_target must be visible from the reveal throat"
                );
            },
        )
        .expect("broodmother sight target ray probe must run");
}

fn assert_broodmother_chamber_combat(
    app: &mut App,
    broodmother: Entity,
    broodmother_def: &crate::enemy::GroundMelee,
) {
    use bevy::input::ButtonState;

    // Equip field spear to verify real shared melee retaliation during recovery.
    let items = app.world().resource::<crate::content::Items>().clone();
    {
        let world = app.world_mut();
        let (mut bag, mut equipment) = world
            .query_filtered::<(&mut Inventory, &mut Equipment), With<Player>>()
            .single_mut(world)
            .expect("one player with equipment");
        let spear = ItemKind::FieldSpear;
        assert!(bag.add(spear, 1));
        assert_eq!(equipment.equip(&mut bag, spear, 5, 5, &items), Ok(true));
    }
    app.world_mut().set_player_data(WeaponStance::Drawn);

    let throat_material = app
        .world()
        .get::<WormMouth>(broodmother)
        .expect("broodmother mouth material")
        .material
        .clone();
    let baseline_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("baseline throat")
        .emissive;

    app.world_mut().actor_data_mut::<Player>().area = Area::WormNest;
    super::outpost::place_player(
        app,
        ORIGIN + BROODMOTHER_ANCHOR_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
    );
    app.world_mut().resource_mut::<Orbit>().yaw = 0.0;

    step_until(app, 200, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    for _ in 0..3 {
        app.update();
    }
    let windup_emissive = app
        .world()
        .resource::<Assets<StandardMaterial>>()
        .get(&throat_material)
        .expect("windup throat")
        .emissive;
    assert!(windup_emissive.red > baseline_emissive.red);

    // Standing in front inside slam range takes cataloged slam damage and resets glow on Recovery.
    let before_hit = app.world().actor_data::<Health>().current();
    let defense = app.world().actor_data::<crate::combat::Defense>().0;
    let expected_slam = f64::from(crate::combat::mitigated_damage(
        broodmother_def.bite.damage,
        defense,
    ));
    step_until(app, 100, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    assert!(
        (before_hit - app.world().actor_data::<Health>().current() - expected_slam).abs() < 0.001
    );
    assert_eq!(
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(&throat_material)
            .expect("recovery throat")
            .emissive,
        baseline_emissive
    );

    // Strike the Broodmother with the drawn Survey Pike during her grounded recovery window.
    let queen_hp_before = app
        .world()
        .get::<Health>(broodmother)
        .expect("broodmother health")
        .current();
    super::trigger_mouse_click(app, MouseButton::Left);
    step_until(app, 80, |world| {
        !world.actor_data::<WeaponAttack>().active()
    });
    assert!(
        app.world()
            .get::<Health>(broodmother)
            .expect("broodmother health after strike")
            .current()
            < queen_hp_before
    );

    // Stepping backward with a dodge during windup avoids slam contact cleanly.
    step_until(app, 180, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    let after_slam = app.world().actor_data::<Health>().current();
    app.world_mut().resource_mut::<Orbit>().yaw = std::f32::consts::PI;
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Pressed);
    app.update();
    tap_key(app, DODGE_KEY, "");
    step_until(app, 100, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Recovery(_))
        )
    });
    queue_key(app, KeyCode::KeyW, "w", ButtonState::Released);
    app.update();
    assert!(app.world().actor_data::<Health>().current() >= after_slam);
}

fn assert_broodmother_disengage_and_surface_reset(app: &mut App, broodmother: Entity) {
    // Retreating into the reveal throat cancels an active windup and resets to her chamber post.
    super::outpost::place_player(
        app,
        ORIGIN + BROODMOTHER_ANCHOR_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
    );
    app.world_mut().resource_mut::<Orbit>().yaw = 0.0;
    step_until(app, 180, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    // Hugging the chamber's south-west shoulder wall during windup must not count as leaving.
    super::outpost::place_player(app, ORIGIN + Vec3::new(-20.0, PLAYER_GROUND_OFFSET, -45.35));
    for _ in 0..2 {
        app.update();
    }
    assert!(matches!(
        app.world()
            .get::<MeleePursuit>(broodmother)
            .map(|p| p.phase),
        Some(MeleePhase::Windup(_))
    ));
    let health_before_reveal_retreat = app.world().actor_data::<Health>().current();
    super::outpost::place_player(
        app,
        ORIGIN + REVEAL_POINT_LOCAL + Vec3::Y * PLAYER_GROUND_OFFSET,
    );
    assert!(!matches!(
        app.world()
            .get::<MeleePursuit>(broodmother)
            .map(|p| p.phase),
        Some(MeleePhase::Windup(_))
    ));
    assert!(app.world().actor_data::<Health>().current() >= health_before_reveal_retreat);
    step_until(app, 300, |world| {
        world.get::<MeleePursuit>(broodmother).map(|p| p.phase) == Some(MeleePhase::Waiting)
    });
    let queen_pos = app
        .world()
        .get::<Transform>(broodmother)
        .expect("returned broodmother")
        .translation;
    assert!(
        queen_pos
            .xz()
            .distance((ORIGIN + BROODMOTHER_ANCHOR_LOCAL).xz())
            < 0.35
    );

    // Retreating to Area::Surface mid-windup also cancels and resets cleanly.
    super::outpost::place_player(
        app,
        ORIGIN + BROODMOTHER_ANCHOR_LOCAL + Vec3::new(0.0, PLAYER_GROUND_OFFSET, 4.0),
    );
    step_until(app, 180, |world| {
        matches!(
            world.get::<MeleePursuit>(broodmother).map(|p| p.phase),
            Some(MeleePhase::Windup(_))
        )
    });
    let health_before_surface_retreat = app.world().actor_data::<Health>().current();
    app.world_mut().actor_data_mut::<Player>().area = Area::Surface;
    super::outpost::place_player(app, WorldLayout::Outpost.start());
    step_until(app, 300, |world| {
        world.get::<MeleePursuit>(broodmother).map(|p| p.phase) == Some(MeleePhase::Waiting)
    });
    assert!(app.world().actor_data::<Health>().current() >= health_before_surface_retreat);
    app.world_mut().actor_data_mut::<Player>().area = Area::WormNest;
}

fn earned_xp(world: &World) -> u64 {
    earned(
        world.actor_data::<Experience>(),
        world.actor_data::<CharacterProgress>(),
    )
}

fn assert_broodmother_defeat_loot_drones_renewal_and_checkpoint_reload(
    app: &mut App,
    broodmother_id: EncounterId,
    broodmother: Entity,
    drones: &[Entity; 3],
    broodmother_def: &crate::enemy::GroundMelee,
) {
    let throat_material = app
        .world()
        .get::<WormMouth>(broodmother)
        .expect("broodmother warm throat")
        .material
        .clone();
    let xp_before = earned_xp(app.world());
    let expected_xp = u64::from(broodmother_def.body.experience);
    let attacker = app.world().player_entity();

    // Defeat the Broodmother while all 3 perimeter drones remain alive.
    app.world_mut().write_message(Hit {
        source: attacker,
        target: broodmother,
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(broodmother).is_some());
    for &drone in drones {
        assert!(app.world().get::<Dead>(drone).is_none());
    }
    let world = app.world();
    assert!(world.get::<Collider>(broodmother).is_none());
    assert_eq!(earned_xp(world), xp_before + expected_xp);
    assert_eq!(
        world.resource::<RespawnClock>().last_kill(Area::WormNest),
        None
    );

    step_until(app, 120, |world| {
        world.get::<WormMouth>(broodmother).is_none()
    });
    assert_eq!(
        app.world()
            .resource::<Assets<StandardMaterial>>()
            .get(&throat_material)
            .expect("faded broodmother throat")
            .emissive,
        LinearRgba::BLACK
    );

    // Loot the Broodmother's cataloged stacks via the shared corpse interaction flow.
    let corpse_pos = app
        .world()
        .get::<Transform>(broodmother)
        .expect("broodmother corpse pose")
        .translation;
    super::outpost::place_player(
        app,
        corpse_pos.with_y(ORIGIN.y + PLAYER_GROUND_OFFSET) + Vec3::Z * 1.5,
    );
    assert_eq!(
        app.world().resource::<Nearby>().0,
        Some((broodmother, InteractionTarget::Corpse))
    );
    let expected_counts: Vec<_> = broodmother_def
        .body
        .loot
        .iter()
        .map(|entry| {
            let before = app.world().actor_data::<Inventory>().count(entry.item);
            (entry.item, before, entry.min..=entry.max)
        })
        .collect();
    tap_key(app, KeyCode::KeyE, "e");
    for _ in 0..expected_counts.len() {
        let world = app.world_mut();
        let button = world
            .query::<(Entity, &LootAction)>()
            .iter(world)
            .find(|(_, action)| **action == LootAction::Take(0))
            .expect("corpse loot take button")
            .0;
        world.trigger(pointer_click(
            button,
            Entity::PLACEHOLDER,
            Entity::PLACEHOLDER,
        ));
    }
    tap_key(app, KeyCode::Escape, "");
    assert!(
        app.world()
            .get::<CorpseLoot>(broodmother)
            .expect("looted broodmother corpse")
            .is_empty()
    );
    let saved_counts: Vec<_> = expected_counts
        .iter()
        .map(|(item, before, range)| {
            let after = app.world().actor_data::<Inventory>().count(*item);
            assert!(range.contains(&(after - before)));
            (*item, after)
        })
        .collect();

    // Kill one perimeter drone, sleep through renewal on a named save, and reload checkpoint.
    app.world_mut().write_message(Hit {
        source: attacker,
        target: drones[2],
        damage: u16::MAX,
        contact: None,
    });
    step_until(app, 10, |world| world.get::<Dead>(drones[2]).is_some());
    assert_eq!(
        app.world()
            .resource::<RespawnClock>()
            .last_kill(Area::WormNest),
        Some(0)
    );
    let xp_before_save = earned_xp(app.world());
    assert!(xp_before_save > xp_before + expected_xp);

    app.world_mut()
        .actor_data_mut::<crate::player::PlayerName>()
        .0 = "Broodmother Test".into();
    app.world_mut().actor_data_mut::<Player>().area = Area::Surface;
    super::outpost::place_player(app, WorldLayout::Outpost.start());
    for _ in 0..crate::save::RESPAWN_DAYS {
        let bed = app
            .world_mut()
            .query_filtered::<Entity, With<Bed>>()
            .single(app.world())
            .expect("outpost bed");
        app.world_mut().write_message(SaveAtBed(bed));
        app.update();
    }
    assert!(app.world().resource::<RunSave>().checkpoint().is_some());
    load_session(app);

    let reloaded_queen = super::encounter(app.world_mut(), broodmother_id);
    let world = app.world();
    assert!(world.get::<Dead>(reloaded_queen).is_some());
    assert!(world.get::<Collider>(reloaded_queen).is_none());
    assert!(
        world
            .get::<CorpseLoot>(reloaded_queen)
            .expect("reloaded broodmother corpse")
            .is_empty()
    );
    assert_eq!(earned_xp(world), xp_before_save);
    for (item, expected) in saved_counts {
        assert_eq!(world.actor_data::<Inventory>().count(item), expected);
    }

    for id in [
        "worm_nest_vestibule_west_worm",
        "worm_nest_vestibule_east_worm",
        "worm_nest_brood_west_drone",
        "worm_nest_brood_east_drone",
        "worm_nest_brood_south_drone",
    ] {
        let drone = super::encounter(app.world_mut(), EncounterId::Added(ContentId::new(id)));
        let world = app.world();
        assert!(world.get::<Dead>(drone).is_none());
        assert!(world.get::<Collider>(drone).is_some());
    }
}

fn static_filter_query(
    actors: &Query<
        Entity,
        Or<(
            With<crate::enemy::Enemy>,
            With<Player>,
            With<crate::nemi::Nemi>,
        )>,
    >,
) -> SpatialQueryFilter {
    SpatialQueryFilter::from_excluded_entities(actors.iter())
}

fn assert_surface_burrow_and_ledge(
    spatial: SpatialQuery,
    actors: Query<
        Entity,
        Or<(
            With<crate::enemy::Enemy>,
            With<Player>,
            With<crate::nemi::Nemi>,
        )>,
    >,
    names: Query<&Name>,
    parents: Query<&ChildOf>,
    player_capsule: Single<&Collider, With<Player>>,
    locations: Res<Locations>,
) {
    let filter = static_filter_query(&actors);
    let ledge = Vec3::new(SURFACE_RETURN_LEDGE.x, 4.0, SURFACE_RETURN_LEDGE.z);
    let ledge_ground = spatial
        .cast_ray(ledge, Dir3::NEG_Y, 8.0, true, &filter)
        .expect("surface return ledge must sit on solid walkable ground");
    let ledge_feet_y = ledge.y - ledge_ground.distance;
    assert_eq!(
        locations.hud_label(Area::Surface, SURFACE_RETURN_LEDGE),
        "WORM NEST",
        "surface return ledge must belong to the WORM NEST region"
    );

    // Approach from the cove center to the return ledge must be unobstructed.
    let approach_start = Vec3::new(-52.0, ledge_feet_y + PLAYER_GROUND_OFFSET, -65.5);
    let approach_end = Vec3::new(
        SURFACE_RETURN_LEDGE.x,
        ledge_feet_y + PLAYER_GROUND_OFFSET,
        SURFACE_RETURN_LEDGE.z,
    );
    assert_capsule_segment(
        &spatial,
        &filter,
        *player_capsule,
        approach_start,
        approach_end,
        "cove -> return ledge",
    );

    // The descent burrow must have its own solid capped floor sitting slightly above
    // shelf level so it is not an accidental fall trap, and must stay screened from Nivalis.
    let burrow_top = Vec3::new(SURFACE_ENTRANCE.x, 6.0, SURFACE_ENTRANCE.z);
    let burrow_hit = spatial
        .cast_ray(burrow_top, Dir3::NEG_Y, 10.0, true, &filter)
        .expect("descent burrow interior must have solid support floor");
    assert!(
        super::cave::has_named_ancestor(burrow_hit.entity, &names, &parents, DESCENT_BURROW_NAME),
        "descent burrow center must hit {DESCENT_BURROW_NAME} rather than falling through to the shelf"
    );
    let burrow_cap_y = burrow_top.y - burrow_hit.distance;
    assert!(
        burrow_cap_y >= ledge_feet_y - 0.05 && burrow_cap_y <= ledge_feet_y + 0.35,
        "descent burrow cap y={burrow_cap_y} must sit cleanly near shelf height y={ledge_feet_y}"
    );
    assert_nest_hidden_from_nivalis(
        &spatial,
        &filter,
        Vec3::new(SURFACE_ENTRANCE.x, ledge_feet_y + 1.8, SURFACE_ENTRANCE.z),
        crate::content::ContentId::new("worm_nest_descent_burrow"),
    );
}

fn assert_interior_route_and_clearances(
    spatial: SpatialQuery,
    actors: Query<
        Entity,
        Or<(
            With<crate::enemy::Enemy>,
            With<Player>,
            With<crate::nemi::Nemi>,
        )>,
    >,
    player_capsule: Single<&Collider, With<Player>>,
) {
    let filter = static_filter_query(&actors);
    let layout = WorldLayout::Outpost;
    let anchors = [
        ("exit", INTERIOR_EXIT_LOCAL),
        ("landing", INTERIOR_LANDING_LOCAL),
        ("gallery", GALLERY_CENTER_LOCAL),
        ("west alcove", WEST_ALCOVE_LOCAL),
        ("east side pocket", EAST_SIDE_POCKET_LOCAL),
        ("vaulted cavern", VAULTED_CAVERN_CENTER_LOCAL),
        ("approach bend mid", APPROACH_BEND_MID_LOCAL),
        ("approach corner", APPROACH_CORNER_LOCAL),
        ("reveal point", REVEAL_POINT_LOCAL),
        ("broodmother chamber", BROODMOTHER_ANCHOR_LOCAL),
        ("brood perimeter west", Vec3::new(-22.5, 0.0, -54.0)),
        ("brood perimeter east", Vec3::new(-9.5, 0.0, -54.0)),
    ];
    for (label, local) in anchors {
        let world_pos = ORIGIN + local;
        assert!(
            in_recovery_bounds(layout, world_pos),
            "{label} at {world_pos} must remain within Outpost fall recovery bounds"
        );
        let probe = world_pos + Vec3::Y * 2.0;
        let hit = spatial
            .cast_ray(probe, Dir3::NEG_Y, 4.0, true, &filter)
            .unwrap_or_else(|| panic!("{label} must have a solid floor"));
        let floor_y = probe.y - hit.distance;
        assert!(
            (floor_y - ORIGIN.y).abs() < GROUND_TOLERANCE_M,
            "{label} floor y={floor_y} deviated from ORIGIN.y={}",
            ORIGIN.y
        );
        let capsule_center = Vec3::new(world_pos.x, floor_y + PLAYER_GROUND_OFFSET, world_pos.z);
        assert!(
            spatial
                .shape_intersections(*player_capsule, capsule_center, Quat::IDENTITY, &filter)
                .is_empty(),
            "{label} at {capsule_center} overlaps interior geometry"
        );
    }

    let step_y = Vec3::Y * PLAYER_GROUND_OFFSET;
    let route = [
        (
            "exit -> landing",
            INTERIOR_EXIT_LOCAL,
            INTERIOR_LANDING_LOCAL,
        ),
        (
            "landing -> gallery south",
            INTERIOR_LANDING_LOCAL,
            Vec3::new(0.0, 0.0, -10.0),
        ),
        (
            "gallery south -> mid",
            Vec3::new(0.0, 0.0, -10.0),
            Vec3::new(0.0, 0.0, -16.0),
        ),
        (
            "gallery -> west alcove",
            Vec3::new(0.0, 0.0, -16.0),
            WEST_ALCOVE_LOCAL,
        ),
        (
            "gallery -> east side pocket",
            Vec3::new(0.0, 0.0, -20.0),
            EAST_SIDE_POCKET_LOCAL,
        ),
        (
            "gallery mid -> vaulted cavern",
            Vec3::new(0.0, 0.0, -16.0),
            VAULTED_CAVERN_CENTER_LOCAL,
        ),
        (
            "vaulted cavern -> approach mid",
            VAULTED_CAVERN_CENTER_LOCAL,
            APPROACH_BEND_MID_LOCAL,
        ),
        (
            "approach mid -> corner",
            APPROACH_BEND_MID_LOCAL,
            APPROACH_CORNER_LOCAL,
        ),
        (
            "corner -> reveal",
            APPROACH_CORNER_LOCAL,
            REVEAL_POINT_LOCAL,
        ),
        (
            "reveal -> chamber entry",
            REVEAL_POINT_LOCAL,
            Vec3::new(-16.0, 0.0, -49.0),
        ),
        (
            "chamber entry -> west flank",
            Vec3::new(-16.0, 0.0, -49.0),
            Vec3::new(-22.5, 0.0, -54.0),
        ),
        (
            "chamber entry -> east flank",
            Vec3::new(-16.0, 0.0, -49.0),
            Vec3::new(-9.5, 0.0, -54.0),
        ),
        (
            "chamber entry -> brood anchor",
            Vec3::new(-16.0, 0.0, -49.0),
            BROODMOTHER_ANCHOR_LOCAL,
        ),
    ];
    for (name, from, to) in route {
        assert_capsule_segment(
            &spatial,
            &filter,
            *player_capsule,
            ORIGIN + from + step_y,
            ORIGIN + to + step_y,
            name,
        );
    }

    // Verify vaulted cavern vertical ceiling clearance and obstacle-free Gullet Moth flight box.
    let vault_floor = ORIGIN + VAULTED_CAVERN_CENTER_LOCAL + Vec3::Y * 0.5;
    let ceiling_hit = spatial
        .cast_ray(vault_floor, Dir3::Y, 10.0, true, &filter)
        .expect("vaulted cavern must have a ceiling");
    assert!(
        0.5 + ceiling_hit.distance >= VAULTED_MIN_CEILING_M,
        "vaulted cavern ceiling clearance {} is too low for Gullet Moths",
        0.5 + ceiling_hit.distance
    );
    let flight_size = VAULTED_CAVERN_CLEAR_MAX_LOCAL - VAULTED_CAVERN_CLEAR_MIN_LOCAL;
    let flight_center = ORIGIN
        + (VAULTED_CAVERN_CLEAR_MIN_LOCAL + VAULTED_CAVERN_CLEAR_MAX_LOCAL) * 0.5
        + Vec3::Y * 0.1;
    let flight_box = Collider::cuboid(flight_size.x, flight_size.y - 0.2, flight_size.z);
    assert!(
        spatial
            .shape_intersections(&flight_box, flight_center, Quat::IDENTITY, &filter)
            .is_empty(),
        "vaulted cavern flight envelope must be free of interior obstacles"
    );
}

fn assert_broodmother_sightline_reveal(
    spatial: SpatialQuery,
    actors: Query<
        Entity,
        Or<(
            With<crate::enemy::Enemy>,
            With<Player>,
            With<crate::nemi::Nemi>,
        )>,
    >,
) {
    let filter = static_filter_query(&actors);
    let target = ORIGIN + BROODMOTHER_SIGHT_TARGET_LOCAL;

    for occluded in [
        VAULTED_CAVERN_CENTER_LOCAL,
        Vec3::new(-6.0, 0.0, -34.0),
        Vec3::new(-7.5, 0.0, -34.0),
        APPROACH_BEND_MID_LOCAL,
    ] {
        let eye = ORIGIN + occluded + Vec3::Y * PLAYER_EYE_HEIGHT_M;
        let delta = target - eye;
        let dir = Dir3::new(delta).expect("nonzero occluded sight ray");
        assert!(
            spatial
                .cast_ray(eye, dir, delta.length(), true, &filter)
                .is_some(),
            "Broodmother must be occluded before rounding the bend at local {occluded}"
        );
    }

    for visible in [REVEAL_POINT_LOCAL, Vec3::new(-16.0, 0.0, -48.0)] {
        let eye = ORIGIN + visible + Vec3::Y * PLAYER_EYE_HEIGHT_M;
        let delta = target - eye;
        let dir = Dir3::new(delta).expect("nonzero reveal sight ray");
        assert!(
            spatial
                .cast_ray(eye, dir, delta.length(), true, &filter)
                .is_none(),
            "Broodmother must be clearly visible from reveal position {visible}"
        );
    }
}

fn assert_capsule_segment(
    spatial: &SpatialQuery,
    filter: &SpatialQueryFilter,
    capsule: &Collider,
    from: Vec3,
    to: Vec3,
    label: &str,
) {
    let delta = to - from;
    let direction = Dir3::new(delta).expect("nonzero route segment");
    assert!(
        spatial
            .cast_shape(
                capsule,
                from,
                Quat::IDENTITY,
                direction,
                &ShapeCastConfig::from_max_distance(delta.length()),
                filter,
            )
            .is_none(),
        "segment {label} ({from:?} -> {to:?}) must be passable"
    );
}
