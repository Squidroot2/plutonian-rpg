use super::{
    CheckpointBed, EncounterId, LiveAreaRecords, RenewArea, RenewPickup, RespawnClock, RestRequest,
    RunSave, STARTING_TENT_BED, SaveAtBed, SaveNotice, SaveSlot, SleepWithoutSaving,
    coordinate_rest,
};
use crate::{
    GameState,
    combat::{Dead, Health},
    content::{
        CollectedPickups, ContentId, Placements, clan_loadout, enemy_body, test_enemies,
        test_items, test_placements, test_powers,
    },
    crossing::WaystoneRepairs,
    dungeon::DungeonProgress,
    experience::{ExperienceNotice, ExperienceReward},
    hostility::Hostility,
    interaction::CorpseLoot,
    inventory::ItemKind,
    nemi::Nemi,
    paths::unique_suffix,
    player::{Player, PlayerName},
    quest::{QuestId, test_journal},
    storage::WeaponRackStorage,
    trading::ShopUnlocks,
    world::{AreaId, AreaInstance, AreaMember},
};
use crate::{content::starter_stock, guard::guard_home};
use avian3d::prelude::Collider;
use bevy::{ecs::system::RunSystemOnce, prelude::*};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, UNIX_EPOCH},
};

static DECODED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

pub(super) fn record_decode(path: &Path) {
    DECODED.lock().expect("decode log").push(path.to_owned());
}

/// Every save under `directory` whose payload has been decoded, in order.
/// Tests own unique directories, so parallel tests do not interfere.
pub fn decoded_saves(directory: &Path) -> Vec<PathBuf> {
    DECODED
        .lock()
        .expect("decode log")
        .iter()
        .filter(|path| path.starts_with(directory))
        .cloned()
        .collect()
}

/// Add a recipe the catalogs may not know, to write a save that fails to load.
pub fn learn_recipe(snapshot: &mut super::Snapshot, recipe: ContentId) {
    snapshot.player.recipes.learn(recipe);
}

/// Record a journal fact the catalog may not declare.
pub fn record_unknown_fact(snapshot: &mut super::Snapshot, key: &str) {
    snapshot.player.journal.insert_fact_key(key);
}

/// Record `quest` as waiting on an objective it may not author.
pub fn record_unknown_objective(snapshot: &mut super::Snapshot, quest: QuestId, objective: &str) {
    snapshot
        .player
        .journal
        .insert_objective_key(quest, objective);
}

/// Write a copy of the save at `source` with `edit` applied, skipping every
/// load check, so tests can stage a structurally valid file that cannot load.
pub fn write_edited_save(
    source: &Path,
    destination: &Path,
    edit: impl FnOnce(&mut super::Snapshot),
) {
    let mut snapshot = super::save_io::read_save(source).expect("read the source save");
    edit(&mut snapshot);
    super::save_io::write_checkpoint(destination, &snapshot.to_stored())
        .expect("write the edited save");
}

/// Record a location as discovered without visiting it.
pub fn discover_location(snapshot: &mut super::Snapshot, location: ContentId) {
    snapshot.player.discovered_locations.0.insert(location);
}

pub struct TestDirectory(pub PathBuf);

impl Default for TestDirectory {
    fn default() -> Self {
        Self::new()
    }
}

impl TestDirectory {
    pub fn new() -> Self {
        let dir =
            Self(std::env::temp_dir().join(format!("plutonian-save-test-{}", unique_suffix())));
        fs::create_dir_all(&dir.0).expect("create the test save directory");
        dir
    }

    pub fn path(&self) -> PathBuf {
        fs::read_dir(&self.0)
            .expect("test directory")
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "save"))
            .max_by_key(|path| {
                (
                    fs::metadata(path).and_then(|m| m.modified()).ok(),
                    path.clone(),
                )
            })
            .unwrap_or_else(|| self.0.join("fixture.save"))
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn bed_world(path: PathBuf) -> (World, Entity, Entity, Entity) {
    bed_world_with_placements(path, test_placements())
}

pub fn bed_world_with_placements(
    path: PathBuf,
    placements: &Placements,
) -> (World, Entity, Entity, Entity) {
    let mut world = World::new();
    world.insert_resource(SaveSlot::open(path.parent().map(Path::to_path_buf)));
    world.insert_resource(test_journal());
    world.init_resource::<RunSave>();
    world.init_resource::<LiveAreaRecords>();
    world.init_resource::<Hostility>();
    world.init_resource::<ShopUnlocks>();
    world.init_resource::<SaveNotice>();
    world.init_resource::<ExperienceNotice>();
    world.init_resource::<NextState<GameState>>();
    world.init_resource::<Messages<RestRequest>>();
    world.init_resource::<Messages<SaveAtBed>>();
    world.init_resource::<Messages<SleepWithoutSaving>>();
    world.init_resource::<Messages<RenewArea>>();
    world.init_resource::<Messages<RenewPickup>>();
    world.init_resource::<RespawnClock>();

    world.insert_resource(starter_stock(placements, test_items()).expect("starter stock"));
    world.init_resource::<WeaponRackStorage>();
    world.init_resource::<CollectedPickups>();
    world.insert_resource(placements.clone());
    world.insert_resource(test_items().clone());
    world.insert_resource(crate::content::test_areas());
    world.insert_resource(crate::content::test_npcs());
    // The shipped dialogue catalog carries the inn bed's authored
    // refusals, so bed enforcement here reads the same decision the
    // game enforces instead of a fixture-only policy.
    world.insert_resource(crate::dialogue::test_catalog());
    world.insert_resource(crate::content::test_skills().clone());
    world.insert_resource(crate::content::test_areas());
    world.insert_resource(crate::content::test_shops().clone());
    world.insert_resource(test_powers().clone());
    world.insert_resource(crate::content::test_recipes().clone());
    world.insert_resource(crate::content::test_quests().clone());
    world.insert_resource(crate::content::test_facts().clone());
    world.init_resource::<DungeonProgress>();
    world.init_resource::<WaystoneRepairs>();

    let bed = spawn_owned_checkpoint_bed(&mut world, AreaId::NivalisBasin, STARTING_TENT_BED);
    let player = world
        .spawn((Player::default(), PlayerName("Test Player".into())))
        .id();
    world
        .get_mut::<Health>(player)
        .expect("player health")
        .set_current(21.0);
    let mut nemi = world.spawn((
        Nemi,
        Health::new(30.0),
        Transform::default(),
        Collider::sphere(0.5),
    ));
    crate::content::npc_hit_behaviors(&crate::content::test_npcs(), crate::content::NpcId::Nemi)
        .insert_into_world(&mut nemi);
    let mut corpse = Entity::PLACEHOLDER;
    use EncounterId::*;
    let enemies = test_enemies();
    let authored = placements.encounters().map(|entry| {
        let definition = enemies.get(entry.enemy).expect("fixture enemy exists");
        let health = if definition.archetype().is_clan() {
            let (ranks, ..) =
                clan_loadout(definition, test_items()).expect("fixture clan loadout builds");
            ranks.effects().health
        } else {
            f64::from(enemy_body(definition).health)
        };
        (
            Added(entry.id),
            entry.area,
            entry.class(),
            Transform::from_translation(
                entry
                    .position_world(&crate::content::test_areas())
                    .expect("fixture position")
                    .into(),
            ),
            health,
            definition
                .loot_table()
                .iter()
                .find_map(|entry| match entry.reward {
                    crate::enemy::LootReward::Item(item) => Some(item),
                    crate::enemy::LootReward::Scrip => None,
                })
                .unwrap_or(ItemKind::Scrap),
            entry.defense_group(),
        )
    });
    let guards = placements.guard_posts().map(|entry| {
        (
            Guard(entry.post()),
            AreaId::NivalisBasin,
            entry.class(),
            guard_home(entry),
            140.0,
            ItemKind::Scrap,
            None,
        )
    });
    for (id, area, class, home, health, item, group) in authored.chain(guards) {
        let mut entity = world.spawn((
            id,
            class,
            home,
            Health::new(health),
            CorpseLoot::new(item, area),
            ExperienceReward::new(10),
            Collider::sphere(0.5),
        ));
        if let Some(group) = group {
            entity.insert(group);
        }
        if id == Added(ContentId::new("relay_roach")) {
            entity.insert(Dead);
            entity
                .get_mut::<Health>()
                .expect("roach health")
                .set_current(0.0);
            entity
                .get_mut::<CorpseLoot>()
                .expect("roach loot")
                .stacks
                .clear();
            corpse = entity.id();
        }
    }
    (world, bed, player, corpse)
}

/// Spawn a checkpoint bed with the live Area owner required by bed eligibility.
pub fn spawn_owned_checkpoint_bed(world: &mut World, area: AreaId, id: ContentId) -> Entity {
    let instance = world
        .query::<(Entity, &AreaInstance)>()
        .iter(world)
        .find_map(|(entity, instance)| {
            (instance.area == area && instance.ready()).then_some(entity)
        })
        .unwrap_or_else(|| world.spawn(AreaInstance::for_test(area)).id());
    world.spawn((CheckpointBed(id), AreaMember(instance))).id()
}

pub fn interact_with(world: &mut World, entity: Entity) {
    world.write_message(SaveAtBed::new(entity));
    world
        .run_system_once(coordinate_rest)
        .expect("bed save system");
    world.resource_mut::<Messages<RestRequest>>().clear();
    world.resource_mut::<Messages<SaveAtBed>>().clear();
    world.resource_mut::<Messages<SleepWithoutSaving>>().clear();
}

pub fn set_save_modified(path: &Path, seconds: u64) {
    File::options()
        .write(true)
        .open(path)
        .expect("open save to set its time")
        .set_times(fs::FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(seconds)))
        .expect("set save modified time");
}
