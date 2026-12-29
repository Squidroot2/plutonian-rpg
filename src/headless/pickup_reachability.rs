use super::{assert_pickup_grounded, playing_game, tap_key};
use crate::{
    GameState,
    content::{CollectedPickups, ContentId, Locations, PlacedPickup},
    interaction::{INTERACT_HEIGHT, INTERACT_RANGE, InteractionTarget, Nearby, target_sightline},
    inventory::{Inventory, ItemKind, Pickup},
    player::{Dodge, PLAYER_GROUND_OFFSET, Player, PlayerWorldExt},
    terrain::walkable_height,
    world::AreaId,
};
use avian3d::prelude::*;
use bevy::{ecs::system::RunSystemOnce, prelude::*};

struct PickupFixture {
    id: ContentId,
    item: ItemKind,
    /// X/Z offsets in meters from the grounded pickup. At least one must work.
    approaches: &'static [Vec2],
    protected: &'static [ProtectedInteraction],
}

struct ProtectedInteraction {
    name: &'static str,
    target: InteractionTarget,
    opens_menu: Option<GameState>,
    /// X/Z offsets from the interaction point, so the tested aisle stays put
    /// if the nearby pickup moves. Every listed approach must work.
    approaches: &'static [Vec2],
}

const HEAL_MANUAL: PickupFixture = PickupFixture {
    id: ContentId::new("tent_heal_manual"),
    item: ItemKind::HealManual,
    // The aisle beside the cot's east corner, clear of the mattress and bench.
    approaches: &[Vec2::new(0.0, 1.2)],
    protected: &[ProtectedInteraction {
        name: "Starting tent bed",
        target: InteractionTarget::Bed,
        opens_menu: Some(GameState::SleepMenu),
        // Protect the interaction at the initial player spawn.
        // The gear chest is the closest competing target in the shipped tent.
        approaches: &[Vec2::new(0.25, 1.68)],
    }],
};

const FIXTURES: &[PickupFixture] = &[
    HEAL_MANUAL,
    PickupFixture {
        id: ContentId::new("barracks_crystal_bolt_manual"),
        item: ItemKind::CrystalBoltManual,
        // The barracks aisle at the end of the entry corridor.
        approaches: &[Vec2::new(0.5, -0.55)],
        protected: &[],
    },
    PickupFixture {
        id: ContentId::new("core_trail_reinforced_armor"),
        item: ItemKind::ReinforcedArmor,
        // From the core trail east of the armor.
        approaches: &[Vec2::new(1.2, 0.0), Vec2::new(0.0, 1.2)],
        protected: &[],
    },
    PickupFixture {
        id: ContentId::new("core_trail_reinforced_helmet"),
        item: ItemKind::ReinforcedHelmet,
        // From the core trail west of the helmet.
        approaches: &[Vec2::new(-1.2, 0.0), Vec2::new(0.0, 1.2)],
        protected: &[],
    },
    PickupFixture {
        id: ContentId::new("worm_nest_trident"),
        item: ItemKind::Trident,
        // Open nest floor beside the survey pike cache.
        approaches: &[Vec2::new(1.2, 0.0), Vec2::new(0.0, 1.2)],
        protected: &[],
    },
    PickupFixture {
        id: ContentId::new("hushcap_caverns_frost_crystal_first"),
        item: ItemKind::FrostCrystal,
        approaches: &[
            Vec2::new(1.2, 0.0),
            Vec2::new(-1.2, 0.0),
            Vec2::new(0.0, 1.2),
        ],
        protected: &[],
    },
    PickupFixture {
        id: ContentId::new("bat_cave_frost_crystal_north"),
        item: ItemKind::FrostCrystal,
        approaches: &[
            Vec2::new(1.2, 0.0),
            Vec2::new(-1.2, 0.0),
            Vec2::new(0.0, 1.2),
        ],
        protected: &[],
    },
    PickupFixture {
        id: ContentId::new("north_ridge_frost_crystal_west"),
        item: ItemKind::FrostCrystal,
        approaches: &[
            Vec2::new(1.2, 0.0),
            Vec2::new(-1.2, 0.0),
            Vec2::new(0.0, 1.2),
        ],
        protected: &[],
    },
    PickupFixture {
        id: ContentId::new("north_ridge_frost_crystal_east"),
        item: ItemKind::FrostCrystal,
        approaches: &[
            Vec2::new(1.2, 0.0),
            Vec2::new(-1.2, 0.0),
            Vec2::new(0.0, 1.2),
            Vec2::new(0.0, -1.2),
        ],
        protected: &[],
    },
];

#[test]
fn authored_pickups_can_be_selected_and_collected() {
    for fixture in FIXTURES {
        let mut app = playing_game();
        let id = fixture.id;
        let (entity, area, stack, position) = grounded_pickup(app.world_mut(), fixture);
        let target = (entity, InteractionTarget::Pickup(stack));
        let before = app.world().actor_data::<Inventory>().count(fixture.item);
        let mut failures = Vec::new();
        let approach = fixture.approaches.iter().find_map(|&offset| {
            match select_from_approach(&mut app, target, area, position, offset) {
                Ok(approach) => Some(approach),
                Err(failure) => {
                    failures.push(failure);
                    None
                }
            }
        });
        let approach = approach.unwrap_or_else(|| {
            panic!(
                "{id} at {position} has no selectable approach among {:?}:\n{}",
                fixture.approaches,
                failures.join("\n")
            )
        });

        tap_key(&mut app, KeyCode::KeyE, "e");
        let world = app.world();
        assert_eq!(
            world.actor_data::<Inventory>().count(fixture.item),
            before + stack.quantity,
            "{id} selected from {approach} must add {} to inventory",
            fixture.item
        );
        assert!(
            world.get_entity(entity).is_err(),
            "{id} selected from {approach} must despawn after collection"
        );
        assert!(
            world.resource::<CollectedPickups>().0.contains(&id),
            "{id} selected from {approach} must be recorded for the next checkpoint"
        );
    }
}

#[test]
fn rejected_pickup_approaches_name_the_competing_target_or_blocker() {
    const COMPETITOR: &str = "Closer test pickup";

    let mut app = playing_game();
    let (entity, area, stack, position) = grounded_pickup(app.world_mut(), &HEAL_MANUAL);
    let target = (entity, InteractionTarget::Pickup(stack));
    let offset = HEAL_MANUAL.approaches[0];
    let approach = select_from_approach(&mut app, target, area, position, offset)
        .expect("the shipped Heal manual approach must work before adding obstacles");

    let competitor = app
        .world_mut()
        .spawn((
            Name::new(COMPETITOR),
            stack,
            Transform::from_translation(approach + Vec3::Y * INTERACT_HEIGHT),
        ))
        .id();
    let failure = select_from_approach(&mut app, target, area, position, offset)
        .expect_err("the modified approach must be rejected");
    assert!(
        failure.contains("selected competing Pickup") && failure.contains(COMPETITOR),
        "{failure}"
    );
    assert!(app.world_mut().despawn(competitor));
}

#[test]
fn authored_pickups_do_not_intercept_protected_interactions() {
    for fixture in FIXTURES {
        for protected in fixture.protected {
            for &offset in protected.approaches {
                assert_protected_interaction(fixture, protected, offset);
            }
        }
    }
}

fn assert_protected_interaction(
    fixture: &PickupFixture,
    protected: &ProtectedInteraction,
    offset: Vec2,
) {
    let mut app = playing_game();
    let world = app.world_mut();
    let id = fixture.id;
    let (pickup, area, _, pickup_position) = grounded_pickup(world, fixture);
    let name = protected.name;
    let mut named = world.query::<(Entity, &Name, &Transform)>();
    let mut matches = named
        .iter(world)
        .filter(|(_, entity_name, _)| entity_name.as_str() == name);
    let (entity, _, pose) = matches
        .next()
        .unwrap_or_else(|| panic!("protected interaction {name} near {id} must be spawned"));
    assert!(matches.next().is_none(), "{name} must identify one entity");
    let anchor = pose.translation.with_y(pickup_position.y);
    let approach = select_from_approach(&mut app, (entity, protected.target), area, anchor, offset)
        .unwrap_or_else(|failure| panic!("{name} with {id} at {pickup_position}: {failure}"));

    if let Some(menu) = protected.opens_menu {
        tap_key(&mut app, KeyCode::KeyE, "e");
        let world = app.world_mut();
        assert_eq!(
            *world.resource::<State<GameState>>().get(),
            menu,
            "{name} selected from {approach} must open its menu with {id} still present"
        );
        assert!(
            world
                .query_filtered::<&DespawnOnExit<GameState>, With<Node>>()
                .iter(world)
                .any(|lifetime| lifetime.0 == menu),
            "{name} selected from {approach} must spawn its menu"
        );
    }
    assert!(
        app.world().get::<PlacedPickup>(pickup).is_some(),
        "{id} must still be present after using {name}"
    );
}

fn grounded_pickup(world: &mut World, fixture: &PickupFixture) -> (Entity, AreaId, Pickup, Vec3) {
    let id = fixture.id;
    let mut placed = world.query::<(Entity, &PlacedPickup, &Pickup, &Transform)>();
    let mut matches = placed
        .iter(world)
        .filter(|(_, placement, _, _)| placement.id == id);
    let (entity, &placement, &stack, pose) = matches
        .next()
        .unwrap_or_else(|| panic!("authored pickup {id} must be spawned"));
    assert!(matches.next().is_none(), "{id} must be placed once");
    assert_eq!(
        stack.item, fixture.item,
        "{id} must contain the expected item"
    );
    let position = pose.translation;
    world
        .run_system_once(
            move |spatial: SpatialQuery,
                  locations: Res<Locations>,
                  areas: Res<crate::content::Areas>| {
                assert_pickup_grounded(&spatial, &locations, &areas, placement, position);
            },
        )
        .expect("the pickup grounding probe must run");
    (entity, placement.area, stack, position)
}

/// Place the actual player capsule on local walkable ground, then let the
/// controller and the normal interaction systems run before inspecting `Nearby`.
fn select_from_approach(
    app: &mut App,
    target: (Entity, InteractionTarget),
    area: AreaId,
    anchor: Vec3,
    offset: Vec2,
) -> Result<Vec3, String> {
    const SETTLE_FRAMES: usize = 3;
    const POSITION_TOLERANCE_M: f32 = 0.10;

    let spot = anchor + Vec3::new(offset.x, 0.0, offset.y);
    let describe = |reason| format!("approach offset {offset} at {spot}: {reason}");
    let center = approach_position(app.world_mut(), spot).map_err(describe)?;
    let world = app.world_mut();
    let entity = world.player_entity();
    let mut query = world.query::<(&mut Player, &mut Dodge, &mut Transform)>();
    let (mut player, mut dodge, mut pose) =
        query.get_mut(world, entity).expect("player controller");
    player.respawn(&mut dodge, &mut pose, center);
    player.area = area;
    for _ in 0..SETTLE_FRAMES {
        app.update();
    }
    let world = app.world_mut();
    let actual = world.actor_data::<Transform>().translation;
    if !world.actor_data::<Player>().grounded || actual.distance(center) > POSITION_TOLERANCE_M {
        return Err(describe(format!(
            "player did not settle at {center}, ended up at {actual}"
        )));
    }
    if world.resource::<Nearby>().0 != Some(target) {
        return Err(describe(selection_failure(world, target.0)));
    }
    Ok(actual)
}

fn approach_position(world: &mut World, spot: Vec3) -> Result<Vec3, String> {
    // Search only the local floor band around the grounded pickup's base.
    const PROBE_ABOVE_PICKUP_M: f32 = 1.0;
    const PROBE_DEPTH_M: f32 = 2.0;

    world
        .run_system_once(
            move |spatial: SpatialQuery,
                  player: Single<(Entity, &Collider), With<Player>>,
                  names: Query<&Name>| {
                let (entity, capsule) = *player;
                let filter = SpatialQueryFilter::from_excluded_entities([entity]);
                let origin = spot + Vec3::Y * PROBE_ABOVE_PICKUP_M;
                let height = walkable_height(
                    &spatial,
                    &filter,
                    origin,
                    PROBE_DEPTH_M,
                    PLAYER_GROUND_OFFSET,
                )
                .ok_or_else(|| format!("no walkable support below {origin}"))?;
                let center = spot.with_y(height);
                let blockers =
                    spatial.shape_intersections(capsule, center, Quat::IDENTITY, &filter);
                if let Some(&blocker) = blockers.first() {
                    let name = entity_label(blocker, names.get(blocker).ok());
                    return Err(format!("player capsule at {center} overlaps {name}"));
                }
                Ok(center)
            },
        )
        .expect("the approach probe needs the player capsule and shipped collision")
}

fn selection_failure(world: &mut World, target: Entity) -> String {
    let selected = match world.resource::<Nearby>().0 {
        Some((entity, interaction)) => {
            let name = entity_label(entity, world.get::<Name>(entity));
            format!("selected competing {interaction:?} on {name}")
        }
        None => "no interaction selected".into(),
    };
    let sightline = match target_sightline(world, target) {
        Ok((distance, Some(blocker))) => {
            let name = entity_label(blocker, world.get::<Name>(blocker));
            format!("target is {distance:.2} m away, sightline blocked by {name}")
        }
        Ok((distance, None)) => {
            format!("clear sightline to target {distance:.2} m away (range {INTERACT_RANGE} m)")
        }
        Err(reason) => reason.into(),
    };
    format!("{selected}; {sightline}")
}

fn entity_label(entity: Entity, name: Option<&Name>) -> String {
    name.map_or_else(|| entity.to_string(), |name| format!("{name} ({entity})"))
}
