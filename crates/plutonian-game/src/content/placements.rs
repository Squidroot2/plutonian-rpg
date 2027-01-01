//! Live placement state: spawning, renewal and chest storage built from the
//! placement catalog, whose definitions and checks live in `plutonian-content`.

use super::{Areas, ContentId, Enemies, EnemyDefinition, Items, PlacedEncounter, Placements};
use crate::{
    enemy,
    loading::EnemyVisuals,
    save::EncounterId,
    storage::ChestStorage,
    world::{AreaId, SpawnAreaContent, WorldLayout},
};
use bevy::prelude::*;
use std::collections::BTreeSet;

#[derive(Component, Clone, Copy)]
pub struct PlacedPickup {
    pub id: ContentId,
    pub area: AreaId,
    /// Whether gathering this placement starts its regrowth cooldown.
    pub renews: bool,
}

/// Covers the frame in which a sleeping area's bodies are replaced.
#[derive(Component)]
pub(crate) struct SleepMask;

pub(crate) fn clear_sleep_mask(mut commands: Commands, masks: Query<Entity, With<SleepMask>>) {
    for entity in &masks {
        commands.entity(entity).despawn();
    }
}

#[derive(Resource, Default)]
pub struct CollectedPickups(pub BTreeSet<ContentId>);

/// Fill new chests with the catalog's checked starter stock.
pub(crate) fn starter_stock(
    placements: &Placements,
    items: &Items,
) -> Result<ChestStorage, String> {
    let mut stock = ChestStorage::default();
    for (chest, stacks) in placements.plan_stock(items)? {
        for stack in stacks {
            assert!(
                stock.get_mut(chest).add(stack.item, stack.quantity, items),
                "planned starter stock fits in {:?} chest",
                chest
            );
        }
    }
    Ok(stock)
}

pub(crate) fn renew_encounters(
    mut renewals: MessageReader<crate::save::RenewArea>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    visuals: Res<EnemyVisuals>,
    areas: Res<Areas>,
    existing: Query<(Entity, &EncounterId)>,
    mut commands: Commands,
) {
    for renewal in renewals.read() {
        commands.spawn((
            SleepMask,
            crate::world::SessionEntity,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(i32::MAX),
        ));
        for entry in placements
            .encounters()
            .filter(|entry| entry.area == renewal.0 && entry.class().is_disposable())
        {
            let definition = enemies.get(entry.enemy).expect("validated encounter enemy");
            // Clan camps renew through the Clan plugin's own spawner.
            if definition.archetype().is_clan() {
                continue;
            }
            let id = EncounterId::Added(entry.id);
            for (entity, _) in existing.iter().filter(|(_, found)| **found == id) {
                commands.entity(entity).despawn();
            }
            let entity = spawn_placed(
                &mut commands,
                &visuals,
                definition,
                entry,
                &placements,
                &areas,
            );
            commands.entity(entity).insert(enemy::RenewedEncounter);
        }
    }
}

pub(crate) fn spawn_encounters(
    event: On<SpawnAreaContent>,
    layout: Res<WorldLayout>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    visuals: Res<EnemyVisuals>,
    areas: Res<Areas>,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Campaign {
        return;
    }
    for entry in placements
        .encounters()
        .filter(|entry| entry.area == event.area)
    {
        let definition = enemies
            .get(entry.enemy)
            .expect("placed encounters must reference validated enemies");
        // Clan camps spawn through the Clan plugin's own observer.
        if definition.archetype().is_clan() {
            continue;
        }
        spawn_placed(
            &mut commands,
            &visuals,
            definition,
            entry,
            &placements,
            &areas,
        );
    }
}

/// Where an authored encounter stands in the world, facing its authored yaw.
pub(crate) fn encounter_home(entry: &PlacedEncounter, areas: &Areas) -> Transform {
    let position = entry
        .position_world(areas)
        .expect("validated encounter position must resolve");
    Transform::from_translation(position.into())
        .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()))
}

/// Spawn one non-Clan encounter at its authored home, for first builds and
/// renewals alike.
fn spawn_placed(
    commands: &mut Commands,
    visuals: &EnemyVisuals,
    definition: &EnemyDefinition,
    entry: &PlacedEncounter,
    placements: &Placements,
    areas: &Areas,
) -> Entity {
    let sawjaw_chamber = entry.chamber.map(|id| {
        placements
            .sawjaw_chamber(id)
            .expect("validated Sawjaw encounter must reference an authored chamber")
    });
    enemy::spawn_variant(
        commands,
        visuals,
        definition,
        encounter_home(entry, areas),
        entry.area,
        EncounterId::Added(entry.id),
        entry.class(),
        sawjaw_chamber,
        areas,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Pickup;
    use crate::{
        GameState,
        combat::{Dead, Health, Hit},
        content::{
            NpcId, NpcRouteDefinition, NpcRouteId, NpcRouteStopDefinition, enemy_body,
            test_placements,
            tests::{variant_enemies, variant_items, variant_placements},
        },
        enemy::tests::test_app_builder,
        experience::{ExperienceNotice, ExperiencePlugin},
        guard::GuardPost,
        interaction::CorpseLoot,
        inventory::ItemKind,
        npc_route::build_npc_route,
        player::Player,
        quest::test_journal,
        roach,
    };
    use bevy::ecs::system::RunSystemOnce;

    fn route_with(stops: Vec<NpcRouteStopDefinition>, start_stop: usize) -> NpcRouteDefinition {
        NpcRouteDefinition {
            id: NpcRouteId::new("test_rounds"),
            area: AreaId::NivalisBasin,
            start_stop,
            stops,
        }
    }

    fn point(
        position_local: [f32; 2],
        facing_xz: [f32; 2],
        pause_seconds: f32,
    ) -> NpcRouteStopDefinition {
        NpcRouteStopDefinition::Point {
            position_local,
            facing_xz,
            pause_seconds,
        }
    }

    #[test]
    fn a_patrol_starts_at_its_authored_stop_and_takes_home_from_the_placement() {
        let placement = test_placements()
            .npc_placement(NpcId::Ilo)
            .expect("Ilo is placed");
        let home = NpcRouteStopDefinition::Home { pause_seconds: 1.0 };
        let areas = crate::content::test_areas();
        let route = build_npc_route(
            &route_with(vec![point([1.0, 2.0], [1.0, 0.0], 1.0), home], 1),
            placement,
            &areas,
        );
        assert_eq!(route.current_stop(), 1);
        assert_eq!(
            route.stops()[1].position,
            Vec3::from(
                placement
                    .position_world(&areas)
                    .expect("Ilo's home resolves")
            )
            .xz()
        );
    }

    #[test]
    fn ron_enemy_spawns_attacks_and_awards_its_configured_loot_and_experience() {
        let mut app = test_app_builder();
        let items = variant_items();
        let enemies = variant_enemies(&items);
        let placements = variant_placements(&items, &enemies);
        let (id, _) = placements
            .encounter_classes()
            .next()
            .expect("authored roach encounter");
        let loot = Pickup {
            item: ItemKind::parse("relay_pike").expect("authored item"),
            quantity: 2,
        };
        app.insert_resource(placements)
            .insert_resource(enemies)
            .insert_resource(EnemyVisuals::test_stub(&roach::MODEL))
            .insert_resource(test_journal())
            .add_observer(spawn_encounters)
            .add_plugins(ExperiencePlugin);
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.trigger(SpawnAreaContent {
            area: crate::world::AreaId::NivalisBasin,
            seed_pickups: true,
        });
        world.flush();

        let (actor, home) = world
            .query::<(Entity, &EncounterId, &Transform)>()
            .iter(world)
            .find_map(|(entity, key, transform)| {
                (*key == id).then_some((entity, transform.translation))
            })
            .expect("the placement observer spawns the authored roach");
        assert_eq!(
            world.get::<Health>(actor).expect("roach health").maximum(),
            51.0
        );
        let player = world
            .spawn((
                Player::default(),
                Transform::from_translation(home + Vec3::Z * 1.2),
            ))
            .id();
        let initial = world
            .get::<Health>(player)
            .expect("player health")
            .current();
        world
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        for _ in 0..36 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Health>(player)
                .expect("player health")
                .current(),
            initial - 18.0
        );

        app.world_mut().write_message(Hit {
            source: player,
            target: actor,
            damage: 51,
            contact: None,
        });
        app.update();
        let world = app.world();
        assert_eq!(
            world.get::<Health>(actor).expect("dead roach").current(),
            0.0
        );
        assert_eq!(
            world.get::<CorpseLoot>(actor).expect("corpse loot").stacks,
            vec![loot]
        );
        assert!(
            world
                .resource::<ExperienceNotice>()
                .text
                .as_deref()
                .is_some_and(|notice| notice.starts_with("+82 XP"))
        );
    }

    fn encounter_entity(world: &mut World, id: EncounterId) -> Entity {
        world
            .query::<(Entity, &EncounterId)>()
            .iter(world)
            .find_map(|(entity, found)| (*found == id).then_some(entity))
            .expect("authored encounter is alive")
    }

    #[test]
    fn renewal_replaces_disposable_placements_and_preserves_consequential_ones() {
        let items = variant_items();
        let enemies = variant_enemies(&items);
        let placements = variant_placements(&items, &enemies);
        let disposable = EncounterId::Added(ContentId::new("basin_roach_site"));
        let consequential = EncounterId::Added(ContentId::new("basin_roach_queen"));
        let post = GuardPost::West;
        let guard_id = EncounterId::Guard(post);
        let guard_class = placements.guard_post(post).class();
        let expected_health = enemy_body(
            enemies
                .get(ContentId::new("basin_roach"))
                .expect("test roach definition"),
        )
        .health;

        let mut app = test_app_builder();
        app.insert_resource(placements)
            .insert_resource(enemies)
            .insert_resource(EnemyVisuals::test_stub(&roach::MODEL))
            .insert_resource(test_journal())
            .add_observer(spawn_encounters);
        app.init_resource::<Messages<crate::save::RenewArea>>();
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        world.trigger(SpawnAreaContent {
            area: crate::world::AreaId::NivalisBasin,
            seed_pickups: true,
        });
        world.flush();

        let old_disposable = encounter_entity(world, disposable);
        let individual = encounter_entity(world, consequential);
        let looted_guard = world
            .spawn((
                guard_id,
                guard_class,
                Dead,
                CorpseLoot::empty(AreaId::NivalisBasin),
            ))
            .id();
        world
            .get_mut::<Health>(old_disposable)
            .expect("disposable health")
            .set_current(0.0);
        world
            .get_mut::<Health>(individual)
            .expect("consequential health")
            .set_current(12.0);
        let pose = Vec3::new(0.5, 2.0, 0.25);
        world
            .get_mut::<Transform>(individual)
            .expect("consequential pose")
            .translation = pose;

        world.write_message(crate::save::RenewArea(AreaId::NivalisBasin));
        world
            .run_system_once(renew_encounters)
            .expect("renewal system");

        let rebuilt = encounter_entity(world, disposable);
        assert_ne!(rebuilt, old_disposable, "the population member is replaced");
        assert_eq!(
            world
                .get::<Health>(rebuilt)
                .expect("rebuilt health")
                .current(),
            f64::from(expected_health)
        );
        assert_eq!(encounter_entity(world, consequential), individual);
        assert_eq!(encounter_entity(world, guard_id), looted_guard);
        assert!(world.get::<Dead>(looted_guard).is_some());
        assert_eq!(
            world
                .get::<Health>(individual)
                .expect("individual health")
                .current(),
            12.0
        );
        assert_eq!(
            world
                .get::<Transform>(individual)
                .expect("individual pose")
                .translation,
            pose
        );
    }

    #[test]
    fn shifting_an_origin_moves_fresh_and_renewed_homes_alike() {
        let items = variant_items();
        let enemies = variant_enemies(&items);
        let placements = variant_placements(&items, &enemies);
        let id = ContentId::new("basin_roach_site");
        let delta = Vec3::new(40.0, 3.0, -25.0);
        let authored = Vec3::from(
            placements
                .encounters()
                .find(|entry| entry.id == id)
                .expect("authored roach")
                .position_local,
        );

        let mut app = test_app_builder();
        app.insert_resource(placements)
            .insert_resource(enemies)
            .insert_resource(EnemyVisuals::test_stub(&roach::MODEL))
            .insert_resource(test_journal())
            .add_observer(spawn_encounters);
        app.init_resource::<Messages<crate::save::RenewArea>>();
        app.finish();
        app.cleanup();
        let world = app.world_mut();
        crate::content::shift_area_origin(
            &mut world.resource_mut::<Areas>(),
            AreaId::NivalisBasin,
            delta,
        );
        world.trigger(SpawnAreaContent {
            area: AreaId::NivalisBasin,
            seed_pickups: true,
        });
        world.flush();

        let id = EncounterId::Added(id);
        let fresh = encounter_entity(world, id);
        let home = |world: &World, actor| {
            world
                .get::<Transform>(actor)
                .expect("encounter pose")
                .translation
        };
        assert_eq!(home(world, fresh), authored + delta);

        world.write_message(crate::save::RenewArea(AreaId::NivalisBasin));
        world
            .run_system_once(renew_encounters)
            .expect("renewal system");
        let renewed = encounter_entity(world, id);
        assert_ne!(renewed, fresh);
        assert_eq!(home(world, renewed), authored + delta);
    }
}
