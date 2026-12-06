use super::{Catalog, ContentId, Enemies, EnemyArchetype, Items};
use crate::{
    dungeon::Area,
    enemy,
    inventory::{Inventory, Pickup},
    loading::EnemyVisuals,
    save::EncounterId,
    storage::{ChestId, ChestStorage},
    world::{SpawnWorld, WorldLayout},
};
use bevy::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use strum::VariantArray;

#[derive(Asset, TypePath, Resource, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Placements {
    starter_stock: Vec<Stock>,
    pickups: Vec<PickupPlacement>,
    encounters: Vec<PlacedEncounter>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stock {
    chest: ChestId,
    stacks: Vec<Pickup>,
}

#[derive(Component, Clone, Copy)]
pub(crate) struct PlacedPickup {
    pub(crate) id: ContentId,
    pub(crate) area: Area,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PickupPlacement {
    pub(crate) id: ContentId,
    pub(crate) area: Area,
    pub(crate) position: [f32; 3],
    pub(crate) stack: Pickup,
    /// Whether a gathered pickup returns when its area renews.
    /// Plants and other gathered food sources renew; one-time loot does not.
    #[serde(default)]
    pub(crate) renews: bool,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlacedEncounter {
    pub(crate) id: ContentId,
    pub(crate) enemy: ContentId,
    pub(crate) area: Area,
    pub(crate) position: [f32; 3],
    #[serde(default)]
    pub(crate) yaw_degrees: f32,
    /// Whether this individual persists across area renewal and darkness.
    /// Population creatures are disposable and return when their area renews.
    #[serde(default)]
    pub(crate) consequential: bool,
}

impl PlacedEncounter {
    pub(crate) const fn class(&self) -> enemy::EncounterClass {
        enemy::EncounterClass::from_consequential(self.consequential)
    }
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
pub(crate) struct CollectedPickups(pub(crate) BTreeSet<ContentId>);

impl Catalog for Placements {
    const PATH: &'static str = "data://world/catalog.placement.ron";
    const EXTENSION: &'static str = "placement.ron";
}

impl Placements {
    pub(crate) fn stock(&self) -> ChestStorage {
        ChestStorage(
            self.starter_stock
                .iter()
                .map(|entry| {
                    let contents = entry
                        .stacks
                        .iter()
                        .map(|stack| (stack.item, stack.quantity));
                    (
                        entry.chest,
                        Inventory {
                            stacks: contents.collect(),
                            loaded: BTreeMap::new(),
                        },
                    )
                })
                .collect(),
        )
    }

    pub(crate) fn encounters(&self) -> impl Iterator<Item = &PlacedEncounter> {
        self.encounters.iter()
    }

    pub(crate) fn encounter(&self, id: EncounterId) -> Option<&PlacedEncounter> {
        self.encounters
            .iter()
            .find(|entry| EncounterId::Added(entry.id) == id)
    }

    /// Whether the catalog says this placement is an individual that survives
    /// area renewal, sleep, and checkpoint restore.
    pub(crate) fn is_consequential(&self, id: EncounterId) -> bool {
        self.encounter(id).is_some_and(|entry| entry.consequential)
    }

    pub(crate) fn encounter_ids(&self) -> impl Iterator<Item = EncounterId> + '_ {
        self.encounters
            .iter()
            .map(|entry| EncounterId::Added(entry.id))
    }

    pub(crate) fn pickups(&self) -> impl Iterator<Item = &PickupPlacement> {
        self.pickups.iter()
    }

    /// The pickups that return when `area` renews, such as gathered plants.
    pub(crate) fn renewing_pickups(&self, area: Area) -> impl Iterator<Item = &PickupPlacement> {
        self.pickups
            .iter()
            .filter(move |entry| entry.renews && entry.area == area)
    }

    pub(crate) fn validate(&self, items: &Items, enemies: &Enemies) -> Result<(), String> {
        self.validate_stock(items)
            .and_then(|()| self.validate_placements(items, enemies))
            .map_err(|error| format!("{}: {error}", Self::PATH))
    }

    fn validate_stock(&self, items: &Items) -> Result<(), String> {
        let mut chests = BTreeSet::new();
        for entry in &self.starter_stock {
            if !chests.insert(entry.chest) {
                return Err(format!("Duplicate starter stock for {:?}", entry.chest));
            }
            let mut ids = BTreeSet::new();
            for &stack in &entry.stacks {
                items
                    .validate_stack(stack)
                    .map_err(|error| format!("{:?} chest: {error}", entry.chest))?;
                if !ids.insert(stack.item) {
                    return Err(format!(
                        "Duplicate {} in {:?} chest",
                        stack.item, entry.chest
                    ));
                }
            }
        }
        if chests.len() != ChestId::VARIANTS.len() {
            return Err(
                "Starter stock must list Lamp, Supply, and Gear, with empty lists allowed".into(),
            );
        }
        Ok(())
    }

    fn validate_placements(&self, items: &Items, enemies: &Enemies) -> Result<(), String> {
        let mut ids: BTreeSet<_> = crate::guard::GuardPost::VARIANTS
            .iter()
            .copied()
            .map(|post| EncounterId::Guard(post).key())
            .collect();
        for entry in &self.encounters {
            let id = entry.id;
            let enemy = enemies
                .get(entry.enemy)
                .map_err(|error| format!("Encounter {id}: {error}"))?;
            if !ids.insert(id) {
                return Err(format!("Duplicate or reserved encounter ID {id}"));
            }
            if (crate::quest::CAVERN_HUSHCAP_IDS.contains(&id)
                || id == ContentId::new("relay_archive_hushcap"))
                && (enemy.archetype() != EnemyArchetype::Hushcap
                    || !enemy
                        .loot_table()
                        .iter()
                        .any(|entry| entry.item == crate::inventory::ItemKind::Mycelium))
            {
                return Err(format!(
                    "Quest encounter {id} must be a Hushcap that drops Mycelium"
                ));
            }
            if enemy.archetype() == EnemyArchetype::Guard {
                return Err(format!(
                    "Encounter {id} must use an archetype that can spawn outside a guard post"
                ));
            }
            if !Vec3::from_array(entry.position).is_finite() || !entry.yaw_degrees.is_finite() {
                return Err(format!(
                    "Encounter {id} has a non-finite position or rotation"
                ));
            }
        }
        let mut pickups = BTreeSet::new();
        for entry in &self.pickups {
            let id = entry.id;
            if !pickups.insert(id) || !Vec3::from_array(entry.position).is_finite() {
                return Err(format!(
                    "Pickup {id} has a duplicate ID or non-finite position"
                ));
            }
            items
                .validate_stack(entry.stack)
                .map_err(|error| format!("Pickup {id}: {error}"))?;
        }
        Ok(())
    }
}

pub(crate) fn renew_encounters(
    mut renewals: MessageReader<crate::save::RenewArea>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    visuals: Res<EnemyVisuals>,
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
            let id = EncounterId::Added(entry.id);
            for (entity, _) in existing.iter().filter(|(_, found)| **found == id) {
                commands.entity(entity).despawn();
            }
            let definition = enemies.get(entry.enemy).expect("validated encounter enemy");
            let home = Transform::from_translation(entry.position.into())
                .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()));
            let entity = enemy::spawn_variant(
                &mut commands,
                &visuals,
                definition,
                home,
                entry.area,
                id,
                entry.class(),
            );
            commands.entity(entity).insert(enemy::RenewedEncounter);
        }
    }
}

pub(super) fn spawn_encounters(
    _: On<SpawnWorld>,
    layout: Res<WorldLayout>,
    placements: Res<Placements>,
    enemies: Res<Enemies>,
    visuals: Res<EnemyVisuals>,
    mut commands: Commands,
) {
    if *layout != WorldLayout::Outpost {
        return;
    }
    for entry in &placements.encounters {
        let home = Transform::from_translation(entry.position.into())
            .with_rotation(Quat::from_rotation_y(entry.yaw_degrees.to_radians()));
        let definition = enemies
            .get(entry.enemy)
            .expect("placed encounters must reference validated enemies");
        enemy::spawn_variant(
            &mut commands,
            &visuals,
            definition,
            home,
            entry.area,
            EncounterId::Added(entry.id),
            entry.class(),
        );
    }
}

#[cfg(test)]
pub(crate) fn test_placements() -> &'static Placements {
    static PLACEMENTS: std::sync::OnceLock<Placements> = std::sync::OnceLock::new();
    PLACEMENTS.get_or_init(|| {
        let placements: Placements =
            ron::from_str(include_str!("../../data/world/catalog.placement.ron"))
                .expect("shipped placement catalog must parse");
        placements
            .validate(super::test_items(), super::test_enemies())
            .expect("shipped placements must validate");
        placements
    })
}

/// The shipped placements with one existing encounter marked consequential.
#[cfg(test)]
pub(crate) fn test_consequential_placements() -> &'static Placements {
    static PLACEMENTS: std::sync::OnceLock<Placements> = std::sync::OnceLock::new();
    PLACEMENTS.get_or_init(|| {
        let mut placements = test_placements().clone();
        placements
            .encounters
            .iter_mut()
            .find(|entry| entry.id == ContentId::new("near_trail_worm"))
            .expect("the test encounter exists")
            .consequential = true;
        placements
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        GameState,
        combat::{Health, Hit},
        content::tests::{variant_enemies, variant_items, variant_placements},
        enemy::tests::test_app_builder,
        experience::{ExperienceNotice, ExperiencePlugin},
        interaction::CorpseLoot,
        inventory::ItemKind,
        player::Player,
        quest::test_journal,
        roach,
    };
    use bevy::ecs::system::RunSystemOnce;

    #[test]
    fn ron_enemy_spawns_attacks_and_awards_its_configured_loot_and_experience() {
        let mut app = test_app_builder();
        let items = variant_items();
        let enemies = variant_enemies(&items);
        let placements = variant_placements(&items, &enemies);
        let id = placements
            .encounter_ids()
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
        world.trigger(SpawnWorld);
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
        let expected_health = enemies
            .get(ContentId::new("basin_roach"))
            .expect("test roach definition")
            .body()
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
        world.trigger(SpawnWorld);
        world.flush();

        let old_disposable = encounter_entity(world, disposable);
        let individual = encounter_entity(world, consequential);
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

        world.write_message(crate::save::RenewArea(Area::Surface));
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
}
